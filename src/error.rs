//! Error type returned by every client call.

use std::convert::Infallible;
use std::fmt;
use std::time::Duration;

use serde::Deserialize;

use crate::operation::{ApiError, OperationError};

/// Errors produced by [`I6Client`](crate::I6Client) calls.
///
/// `E` is the operation's error set (a generated `<Operation>Error` enum);
/// constructing a client cannot produce one, so it uses the default
/// [`Infallible`].
#[derive(Debug)]
pub enum Error<E = Infallible> {
    /// The platform answered with an error of the operation's error set,
    /// including `Unknown(ApiError)` for error types this SDK does not know.
    Operation(E),
    /// The HTTP request could not be sent or the response could not be read.
    Transport(reqwest::Error),
    /// A `200` body, or the body of a known error type, did not match its
    /// expected structure.
    Decode(serde_json::Error),
    /// A non-200 response without a usable error type and error body.
    UnexpectedStatus {
        /// HTTP status code of the response.
        status: u16,
        /// Response body (lossily decoded as UTF-8).
        body: String,
    },
    /// The base URL is not a valid `https://` or `http://` URL.
    InvalidBaseUrl(String),
}

impl<E: OperationError> Error<E> {
    /// Classifies a non-200 response.
    ///
    /// The error type name is `error_type` (the `x-amzn-errortype` header
    /// value), else the body `code`, both reduced to the bare name (see the
    /// restJson1 rules: `ns#Name:uri` becomes `Name`). A name known to `E`
    /// decodes the body as that type ([`Error::Decode`] if it does not
    /// match). Otherwise a body with `code` and `message` becomes
    /// `E::unknown(ApiError)`, and anything else [`Error::UnexpectedStatus`].
    pub fn from_response(status: u16, error_type: Option<&str>, body: &[u8]) -> Self {
        let envelope = Envelope::parse(body);
        let name = error_type
            .and_then(sanitize_error_type)
            .or_else(|| envelope.as_ref().and_then(|e| sanitize_error_type(&e.code)));
        if let Some(decoded) = name.and_then(|name| E::decode(name, body)) {
            return decoded.map_or_else(Self::Decode, Self::Operation);
        }
        match (name, &envelope) {
            (Some(name), Some(envelope)) => Self::Operation(E::unknown(ApiError {
                status,
                code: name.to_owned(),
                message: envelope.message.clone(),
            })),
            _ => Self::UnexpectedStatus {
                status,
                body: String::from_utf8_lossy(body).into_owned(),
            },
        }
    }

    /// HTTP status code, if the error carries one.
    #[must_use]
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Operation(error) => Some(error.status()),
            Self::UnexpectedStatus { status, .. } => Some(*status),
            Self::Transport(_) | Self::Decode(_) | Self::InvalidBaseUrl(_) => None,
        }
    }

    /// How long to wait before retrying, if the error carries a retry hint
    /// ([`OperationError::retry_after`]; e.g. `QuotaExceeded.retry_after_ms`).
    ///
    /// Read from the typed body, in milliseconds. The `Retry-After` header of
    /// the same response carries it rounded up to whole seconds; a hint sent
    /// only as a header (the proxy's `503 ServiceUnavailable`) is not exposed.
    #[must_use]
    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::Operation(error) => error.retry_after(),
            Self::Transport(_)
            | Self::Decode(_)
            | Self::UnexpectedStatus { .. }
            | Self::InvalidBaseUrl(_) => None,
        }
    }
}

impl Error {
    /// HTTP status code, if the error carries one (only
    /// [`Error::UnexpectedStatus`] can: `Operation` is uninhabited here).
    #[must_use]
    pub const fn status(&self) -> Option<u16> {
        match self {
            Self::UnexpectedStatus { status, .. } => Some(*status),
            Self::Operation(_) | Self::Transport(_) | Self::Decode(_) | Self::InvalidBaseUrl(_) => {
                None
            }
        }
    }
}

impl<E: fmt::Display> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Operation(error) => write!(f, "operation error: {error}"),
            Self::Transport(err) => write!(f, "transport error: {err}"),
            Self::Decode(err) => write!(f, "invalid response body: {err}"),
            Self::UnexpectedStatus { status, body } => {
                write!(f, "unexpected status {status}: {body}")
            }
            Self::InvalidBaseUrl(reason) => write!(f, "invalid base url: {reason}"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for Error<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Operation(error) => Some(error),
            Self::Transport(err) => Some(err),
            Self::Decode(err) => Some(err),
            Self::UnexpectedStatus { .. } | Self::InvalidBaseUrl(_) => None,
        }
    }
}

/// The `code` and `message` of an i6 error body: flat (current) or nested
/// in `error` (older platforms). Other members are ignored.
#[derive(Deserialize)]
struct Envelope {
    code: String,
    message: String,
}

/// The accepted error body layouts.
#[derive(Deserialize)]
#[serde(untagged)]
enum Layout {
    /// `{"code","message"}`.
    Flat(Envelope),
    /// `{"error":{"code","message"}}`.
    Nested { error: Envelope },
}

impl Envelope {
    /// Parses `body`, or `None` if it is not an i6 error body.
    fn parse(body: &[u8]) -> Option<Self> {
        match serde_json::from_slice(body).ok()? {
            Layout::Flat(envelope) | Layout::Nested { error: envelope } => Some(envelope),
        }
    }
}

/// Reduces an error type value to its bare type name, following the AWS
/// restJson1 rules: keep the part before the first `:`, then the part after
/// the first `#` (`aws.protocols#Foo:http://...` becomes `Foo`).
///
/// Returns `None` if nothing is left.
fn sanitize_error_type(raw: &str) -> Option<&str> {
    let before_colon = raw.split(':').next().unwrap_or(raw);
    let name = before_colon
        .split_once('#')
        .map_or(before_colon, |(_, name)| name)
        .trim();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::sanitize_error_type;

    #[test]
    fn sanitizes_error_types() {
        for (raw, expected) in [
            ("NotFound", Some("NotFound")),
            (
                "aws.protocols#Foo:http://internal.example.com/",
                Some("Foo"),
            ),
            ("ns#Bar", Some("Bar")),
            ("Baz:http://x", Some("Baz")),
            (" Qux ", Some("Qux")),
            ("", None),
            ("ns#", None),
            (":x", None),
        ] {
            assert_eq!(sanitize_error_type(raw), expected, "{raw:?}");
        }
    }
}
