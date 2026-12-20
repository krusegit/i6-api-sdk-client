//! Typed operation errors: the core's classification of non-200 responses
//! ([`Error::from_response`]) into the generated per-operation error enums
//! (`src/apis/`). Tests of the generated enums, unions and maps are in `shapes`.

#[path = "typed_errors/shapes.rs"]
mod shapes;

use i6_api_sdk_client::apis::echo_alpha::{
    EchoError, ForbiddenWord, OutputTooLarge, QuotaExceeded,
};
use i6_api_sdk_client::apis::i6::{ServiceUnavailable, ValidationError};
use i6_api_sdk_client::{ApiError, Error, OperationError};
use std::time::Duration;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// A non-panicking assertion.
fn ensure(ok: bool, what: &str) -> TestResult {
    if ok { Ok(()) } else { Err(what.into()) }
}

const FORBIDDEN: &[u8] = br#"{"code":"ForbiddenWord","message":"no secrets","word":"secret"}"#;

fn classify(status: u16, header: Option<&str>, body: &[u8]) -> Error<EchoError> {
    Error::from_response(status, header, body)
}

fn forbidden() -> EchoError {
    EchoError::ForbiddenWord(ForbiddenWord {
        message: "no secrets".to_owned(),
        word: "secret".to_owned(),
    })
}

#[test]
fn decodes_by_header() -> TestResult {
    let err = classify(422, Some("ForbiddenWord"), FORBIDDEN);
    ensure(
        matches!(&err, Error::Operation(e) if *e == forbidden()),
        "typed",
    )?;
    ensure(err.status() == Some(422), "status")?;
    ensure(
        err.to_string() == "operation error: ForbiddenWord: no secrets",
        "display",
    )
}

#[test]
fn decodes_by_body_code_without_header() -> TestResult {
    let err = classify(422, None, FORBIDDEN);
    ensure(
        matches!(&err, Error::Operation(e) if *e == forbidden()),
        "typed",
    )
}

#[test]
fn sanitizes_the_header() -> TestResult {
    let body = br#"{"code":"QuotaExceeded","message":"later","retry_after_ms":1000}"#;
    let err = classify(
        429,
        Some("aws.protocols#QuotaExceeded:http://x.example/"),
        body,
    );
    let Error::Operation(EchoError::QuotaExceeded(quota)) = &err else {
        return Err(format!("expected QuotaExceeded, got {err:?}").into());
    };
    ensure(quota.retry_after_ms == 1000, "field decoded")?;
    ensure(
        QuotaExceeded::RETRYABLE && QuotaExceeded::STATUS == 429,
        "consts",
    )?;
    ensure(err.status() == Some(429), "status")
}

#[test]
fn retry_after_comes_from_the_hint_field() -> TestResult {
    let body = br#"{"code":"QuotaExceeded","message":"later","retry_after_ms":1500}"#;
    let quota = classify(429, Some("QuotaExceeded"), body);
    let wait = Some(Duration::from_millis(1500));
    ensure(quota.retry_after() == wait, "Error::retry_after")?;
    let Error::Operation(error) = &quota else {
        return Err(format!("expected an operation error, got {quota:?}").into());
    };
    ensure(error.retry_after() == wait, "OperationError::retry_after")?;
    let unavailable = br#"{"code":"ServiceUnavailable","message":"busy"}"#;
    let other = classify(503, Some("ServiceUnavailable"), unavailable);
    ensure(other.retry_after().is_none(), "no hint field")?;
    let forbidden = classify(422, Some("ForbiddenWord"), FORBIDDEN);
    ensure(forbidden.retry_after().is_none(), "not retryable")
}

#[test]
fn header_takes_precedence_over_body_code() -> TestResult {
    let body = br#"{"code":"Other","message":"m","max_chars":1,"requested_chars":2}"#;
    let err = classify(422, Some("OutputTooLarge"), body);
    let Error::Operation(EchoError::OutputTooLarge(e)) = &err else {
        return Err(format!("expected OutputTooLarge, got {err:?}").into());
    };
    ensure(e.max_chars == 1 && e.requested_chars == 2, "fields")?;
    ensure(
        OutputTooLarge::STATUS == 422 && !OutputTooLarge::RETRYABLE,
        "consts",
    )
}

#[test]
fn decodes_platform_errors() -> TestResult {
    let body = br#"{"code":"ValidationError","message":"bad","field":"repeat","reason":"too big"}"#;
    let err = classify(400, Some("ValidationError"), body);
    let Error::Operation(EchoError::ValidationError(e)) = &err else {
        return Err(format!("expected ValidationError, got {err:?}").into());
    };
    ensure(e.field == "repeat" && e.reason == "too big", "fields")?;
    ensure(ValidationError::STATUS == 400, "status const")?;
    let busy = classify(
        503,
        None,
        br#"{"code":"ServiceUnavailable","message":"busy"}"#,
    );
    ensure(
        matches!(&busy, Error::Operation(EchoError::ServiceUnavailable(e)) if e.message == "busy"),
        "body code",
    )?;
    ensure(ServiceUnavailable::RETRYABLE, "retryable")
}

#[test]
fn unknown_type_becomes_unknown_api_error() -> TestResult {
    let body = br#"{"code":"NewError","message":"added later","extra":[1]}"#;
    let expected = ApiError {
        status: 418,
        code: "NewError".to_owned(),
        message: "added later".to_owned(),
    };
    for header in [None, Some("NewError"), Some("ns#NewError:uri")] {
        let err = classify(418, header, body);
        ensure(
            matches!(&err, Error::Operation(EchoError::Unknown(e)) if *e == expected),
            "unknown",
        )?;
        ensure(err.status() == Some(418), "status of Unknown")?;
        ensure(
            err.to_string() == "operation error: NewError: added later",
            "display",
        )?;
    }
    Ok(())
}

#[test]
fn known_type_with_wrong_body_is_decode_error() -> TestResult {
    let body = br#"{"code":"ForbiddenWord","message":"no word field"}"#;
    let err = classify(422, Some("ForbiddenWord"), body);
    ensure(matches!(err, Error::Decode(_)), "decode error")?;
    ensure(err.status().is_none(), "no status")
}

#[test]
fn unusable_bodies_are_unexpected_status() -> TestResult {
    for (header, body) in [
        (None, &b"upstream down"[..]),
        (Some("NewError"), b"upstream down"),
        (Some("NewError"), br#"{"code":"NewError"}"#),
        (None, br#"{"message":"no code"}"#),
        (Some(""), b""),
    ] {
        let err = classify(502, header, body);
        ensure(
            matches!(&err, Error::UnexpectedStatus { status: 502, body: b } if b.as_bytes() == body),
            "unexpected status",
        )?;
        ensure(err.status() == Some(502), "status")?;
    }
    Ok(())
}

#[test]
fn api_error_is_the_untyped_error_set() -> TestResult {
    for body in [
        &br#"{"code":"NotFound","message":"no route","x":1}"#[..],
        br#"{"error":{"code":"NotFound","message":"no route"}}"#,
    ] {
        let err: Error<ApiError> = Error::from_response(404, None, body);
        ensure(
            matches!(&err, Error::Operation(e) if e.code == "NotFound" && e.message == "no route"),
            "fallback",
        )?;
        ensure(err.status() == Some(404), "status")?;
    }
    Ok(())
}

#[test]
fn source_chain_reaches_the_operation_error() -> TestResult {
    let err = classify(422, Some("ForbiddenWord"), FORBIDDEN);
    let source = std::error::Error::source(&err).map(ToString::to_string);
    ensure(
        source.as_deref() == Some("ForbiddenWord: no secrets"),
        "source",
    )
}
