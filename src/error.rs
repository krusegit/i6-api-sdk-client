//! Error type returned by every client call.

use std::fmt;

use serde::Deserialize;

/// Errors produced by [`I6Client`](crate::I6Client) calls.
#[derive(Debug)]
pub enum Error {
    /// The HTTP request could not be sent or the response could not be read.
    Transport(reqwest::Error),
    /// The platform answered with an i6 error envelope
    /// (`{"error":{"code":"...","message":"..."}}`).
    Api {
        /// HTTP status code of the response.
        status: u16,
        /// Machine-readable `snake_case` error code.
        code: String,
        /// Human-readable error message.
        message: String,
    },
    /// A non-200 response whose body is not an i6 error envelope.
    UnexpectedStatus {
        /// HTTP status code of the response.
        status: u16,
        /// Response body (lossily decoded as UTF-8).
        body: String,
    },
    /// A 200 response body did not match the expected DTO.
    Decode(serde_json::Error),
    /// The base URL is not a valid `http://` URL.
    InvalidBaseUrl(String),
}

impl Error {
    /// Builds the error for a non-200 response from its status and body.
    pub(crate) fn from_response(status: u16, body: &[u8]) -> Self {
        match serde_json::from_slice::<Envelope>(body) {
            Ok(envelope) => Self::Api {
                status,
                code: envelope.error.code,
                message: envelope.error.message,
            },
            Err(_) => Self::UnexpectedStatus {
                status,
                body: String::from_utf8_lossy(body).into_owned(),
            },
        }
    }

    /// HTTP status code, if the error carries one.
    #[must_use]
    pub const fn status(&self) -> Option<u16> {
        match self {
            Self::Api { status, .. } | Self::UnexpectedStatus { status, .. } => Some(*status),
            Self::Transport(_) | Self::Decode(_) | Self::InvalidBaseUrl(_) => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(err) => write!(f, "transport error: {err}"),
            Self::Api {
                status,
                code,
                message,
            } => write!(f, "api error {status} ({code}): {message}"),
            Self::UnexpectedStatus { status, body } => {
                write!(f, "unexpected status {status}: {body}")
            }
            Self::Decode(err) => write!(f, "invalid response body: {err}"),
            Self::InvalidBaseUrl(reason) => write!(f, "invalid base url: {reason}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Transport(err) => Some(err),
            Self::Decode(err) => Some(err),
            Self::Api { .. } | Self::UnexpectedStatus { .. } | Self::InvalidBaseUrl(_) => None,
        }
    }
}

/// The i6 error envelope (extra fields are tolerated for forward compatibility).
#[derive(Deserialize)]
struct Envelope {
    error: EnvelopeError,
}

/// Body of the i6 error envelope.
#[derive(Deserialize)]
struct EnvelopeError {
    code: String,
    message: String,
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn decodes_envelope() {
        let body = br#"{"error":{"code":"not_found","message":"no such route"}}"#;
        let err = Error::from_response(404, body);
        assert!(
            matches!(&err, Error::Api { status: 404, code, message }
                if code == "not_found" && message == "no such route"),
            "unexpected {err:?}"
        );
        assert_eq!(err.status(), Some(404), "status is exposed");
        assert_eq!(err.to_string(), "api error 404 (not_found): no such route");
    }

    #[test]
    fn falls_back_to_unexpected_status() {
        let err = Error::from_response(502, b"bad gateway");
        assert!(
            matches!(&err, Error::UnexpectedStatus { status: 502, body } if body == "bad gateway"),
            "unexpected {err:?}"
        );
    }

    #[test]
    fn tolerates_extra_envelope_fields() {
        let body = br#"{"error":{"code":"x","message":"y","extra":1},"trace":"t"}"#;
        let err = Error::from_response(400, body);
        assert!(matches!(err, Error::Api { status: 400, .. }), "{err:?}");
    }

    #[test]
    fn envelope_without_message_is_unexpected() {
        let err = Error::from_response(400, br#"{"error":{"code":"x"}}"#);
        assert!(
            matches!(err, Error::UnexpectedStatus { status: 400, .. }),
            "{err:?}"
        );
    }
}
