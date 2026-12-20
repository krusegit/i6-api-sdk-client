//! Serde contract tests for the generated DTOs.

use i6_api_sdk_client::apis::{echo_alpha, echo_beta};
use serde_json::json;

#[test]
fn optional_fields_are_omitted_when_none() {
    let request = echo_alpha::EchoRequest {
        message: "hi".to_owned(),
        repeat: None,
        style: None,
    };
    assert_eq!(
        serde_json::to_value(&request).unwrap(),
        json!({"message": "hi"})
    );

    let request = echo_beta::ReverseRequest {
        text: "abc".to_owned(),
        tags: vec![],
        uppercase: None,
    };
    assert_eq!(
        serde_json::to_value(&request).unwrap(),
        json!({"text": "abc", "tags": []})
    );
}

#[test]
fn optional_fields_are_serialized_when_some() {
    let request = echo_beta::ReverseRequest {
        text: "abc".to_owned(),
        tags: vec!["x".to_owned()],
        uppercase: Some(true),
    };
    assert_eq!(
        serde_json::to_value(&request).unwrap(),
        json!({"text": "abc", "tags": ["x"], "uppercase": true})
    );
}

#[test]
fn round_trips() {
    let response = echo_beta::ReverseResponse {
        reversed: "CBA".to_owned(),
        tags: vec!["a".to_owned(), "b".to_owned()],
        char_count: 3,
        served_by: "echo-beta".to_owned(),
        instance: "0123456789abcdef0123456789abcdef".to_owned(),
    };
    let text = serde_json::to_string(&response).unwrap();
    let back: echo_beta::ReverseResponse = serde_json::from_str(&text).unwrap();
    assert_eq!(back, response);

    let info: echo_alpha::InfoResponse = serde_json::from_value(json!({
        "name": "echo-alpha", "version": "0.1.0", "instance": "i", "uptime_ms": u64::MAX
    }))
    .unwrap();
    assert_eq!(info.uptime_ms, u64::MAX, "uint64 maps to u64");
}

#[test]
fn optional_fields_default_when_missing() {
    let request: echo_alpha::EchoRequest = serde_json::from_value(json!({"message": "m"})).unwrap();
    assert_eq!(request.repeat, None);
    assert_eq!(request.style, None, "enum with a default is optional");
}

#[test]
fn enum_fields_use_snake_case_values() {
    let request = echo_alpha::EchoRequest {
        message: "hi".to_owned(),
        repeat: Some(2),
        style: Some(echo_alpha::EchoStyle::Shout),
    };
    assert_eq!(
        serde_json::to_value(&request).unwrap(),
        json!({"message": "hi", "repeat": 2, "style": "shout"})
    );
}

#[test]
fn missing_required_fields_are_rejected() {
    let err =
        serde_json::from_value::<echo_beta::ReverseRequest>(json!({"text": "t"})).unwrap_err();
    assert!(err.to_string().contains("missing field `tags`"), "{err}");
}

#[test]
fn wrong_integer_range_is_rejected() {
    let too_big = json!({"message": "m", "repeat": u64::from(u32::MAX) + 1});
    assert!(serde_json::from_value::<echo_alpha::EchoRequest>(too_big).is_err());
    let negative = json!({"message": "m", "repeat": -1});
    assert!(serde_json::from_value::<echo_alpha::EchoRequest>(negative).is_err());
}
