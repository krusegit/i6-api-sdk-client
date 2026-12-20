//! Typed operation errors: the [`OperationError`] contract implemented by the
//! generated per-operation error enums, and the [`ApiError`] fallback.

use std::fmt;
use std::time::Duration;

/// An i6 error whose type this SDK version does not know (e.g. an error type
/// added to the operation after the SDK was generated).
///
/// Built from the flat error body `{"code":"...","message":"..."}`; any other
/// body members are ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    /// HTTP status code of the response.
    pub status: u16,
    /// Error type name, e.g. `NotFound` (the `x-amzn-errortype` header,
    /// else the body `code`).
    pub code: String,
    /// Human-readable error message.
    pub message: String,
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ApiError {}

/// The set of error types one operation can return, decoded by type name.
///
/// Implemented by the generated `<Operation>Error` enums: one variant per
/// declared and platform error type plus `Unknown(ApiError)`.
pub trait OperationError: Sized {
    /// Decodes `body` as the error type named `error_type`.
    ///
    /// Returns `None` if the type is not part of this set; `Some(Err(_))` if
    /// it is but the body does not match its structure.
    fn decode(error_type: &str, body: &[u8]) -> Option<Result<Self, serde_json::Error>>;

    /// Wraps an error of a type that is not part of this set.
    fn unknown(error: ApiError) -> Self;

    /// HTTP status code of the error.
    fn status(&self) -> u16;

    /// How long the server asks the client to wait before retrying: the retry
    /// hint of error types that carry one (e.g. `QuotaExceeded.retry_after_ms`,
    /// which the response also sends as `Retry-After` in whole seconds).
    ///
    /// The default (every error set without such a type) is `None`.
    fn retry_after(&self) -> Option<Duration> {
        None
    }
}

/// The untyped error set: every error becomes an [`ApiError`].
impl OperationError for ApiError {
    fn decode(_error_type: &str, _body: &[u8]) -> Option<Result<Self, serde_json::Error>> {
        None
    }

    fn unknown(error: ApiError) -> Self {
        error
    }

    fn status(&self) -> u16 {
        self.status
    }
}
