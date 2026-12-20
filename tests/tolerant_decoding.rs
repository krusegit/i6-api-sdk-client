//! Tolerant response decoding: a newer server may add fields this SDK version
//! does not know; they are ignored instead of failing the call. Missing required
//! fields and wrong types of known fields are still errors.

use std::error::Error;

use i6_api_sdk_client::apis::{echo_alpha, echo_beta};
use serde_json::json;

type TestResult = Result<(), Box<dyn Error>>;

/// A non-panicking assertion.
fn ensure(ok: bool, what: &str) -> TestResult {
    if ok { Ok(()) } else { Err(what.into()) }
}

fn echo_response() -> echo_alpha::EchoResponse {
    echo_alpha::EchoResponse {
        message: "hihi".to_owned(),
        repeated: 2,
        style: echo_alpha::EchoStyle::Plain,
        served_by: "echo-alpha".to_owned(),
        instance: "a1".to_owned(),
    }
}

#[test]
fn unknown_response_fields_are_ignored() -> TestResult {
    let decoded: echo_alpha::EchoResponse = serde_json::from_value(json!({
        "message": "hihi",
        "repeated": 2,
        "style": "plain",
        "served_by": "echo-alpha",
        "instance": "a1",
        "added_later": "x",
        "nested_new": {"list": [1, 2, {"deep": null}]}
    }))?;
    ensure(
        decoded == echo_response(),
        "known fields decode, unknown ones are dropped",
    )?;
    let reencoded = serde_json::to_value(&decoded)?;
    ensure(
        reencoded.get("added_later").is_none(),
        "unknown fields are not re-emitted",
    )
}

#[test]
fn every_response_type_tolerates_unknown_fields() -> TestResult {
    let info = json!({
        "name": "n", "version": "1", "instance": "i", "uptime_ms": 7, "region": "eu"
    });
    let alpha: echo_alpha::InfoResponse = serde_json::from_value(info.clone())?;
    let beta: echo_beta::InfoResponse = serde_json::from_value(info)?;
    ensure(
        alpha.uptime_ms == 7 && beta.uptime_ms == 7,
        "info responses",
    )?;
    let reversed: echo_beta::ReverseResponse = serde_json::from_value(json!({
        "reversed": "cba", "tags": [], "char_count": 3, "served_by": "echo-beta",
        "instance": "b1", "word_count": 1
    }))?;
    ensure(reversed.char_count == 3, "reverse response")
}

#[test]
fn optional_fields_may_be_missing_or_null() -> TestResult {
    let missing: echo_alpha::EchoRequest = serde_json::from_value(json!({"message": "m"}))?;
    let null: echo_alpha::EchoRequest =
        serde_json::from_value(json!({"message": "m", "repeat": null}))?;
    ensure(missing.repeat.is_none() && null.repeat.is_none(), "None")
}

#[test]
fn request_types_follow_the_same_policy() -> TestResult {
    // Requests are only serialized by the client (the server validates them
    // strictly); decoding them is as tolerant as decoding responses.
    let request: echo_alpha::EchoRequest =
        serde_json::from_value(json!({"message": "m", "extra": 1}))?;
    ensure(request.message == "m", "extra request field ignored")
}

#[test]
fn known_fields_stay_strict() -> TestResult {
    let wrong_type = json!({
        "message": "hihi", "repeated": "two", "style": "plain", "served_by": "s", "instance": "i"
    });
    let missing = json!({
        "message": "hihi", "style": "plain", "served_by": "s", "instance": "i", "extra": 1
    });
    ensure(
        serde_json::from_value::<echo_alpha::EchoResponse>(wrong_type).is_err(),
        "wrong type of a known field",
    )?;
    ensure(
        serde_json::from_value::<echo_alpha::EchoResponse>(missing).is_err(),
        "missing required field",
    )
}
