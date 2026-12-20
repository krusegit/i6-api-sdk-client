//! Serde behaviour of the generated string enums, unions and maps.

use std::collections::BTreeMap;

use i6_api_sdk_client::apis::echo_alpha::EchoStyle;
use i6_api_sdk_client::apis::echo_beta::{
    AppliedStep, Case, CaseStyle, Replace, Reverse, StepKind, Transform, TransformResponse,
    Truncate,
};
use serde_json::{Value, json};

use super::{TestResult, ensure};

#[test]
fn enum_round_trips_known_values() -> TestResult {
    for (style, wire) in [
        (CaseStyle::Upper, "upper"),
        (CaseStyle::Lower, "lower"),
        (CaseStyle::Title, "title"),
    ] {
        ensure(serde_json::to_value(style)? == json!(wire), "serialize")?;
        ensure(
            serde_json::from_value::<CaseStyle>(json!(wire))? == style,
            "decode",
        )?;
    }
    for (kind, wire) in [
        (StepKind::Reverse, "reverse"),
        (StepKind::Case, "case"),
        (StepKind::Replace, "replace"),
        (StepKind::Truncate, "truncate"),
    ] {
        ensure(serde_json::to_value(kind)? == json!(wire), "serialize kind")?;
    }
    for (style, wire) in [
        (EchoStyle::Plain, "plain"),
        (EchoStyle::Shout, "shout"),
        (EchoStyle::Whisper, "whisper"),
    ] {
        ensure(
            serde_json::from_value::<EchoStyle>(json!(wire))? == style,
            "decode style",
        )?;
    }
    Ok(())
}

#[test]
fn unknown_enum_value_decodes_to_unknown() -> TestResult {
    let style: CaseStyle = serde_json::from_value(json!("sponge_case"))?;
    ensure(style == CaseStyle::Unknown, "unknown value")?;
    let nested: Case = serde_json::from_value(json!({"style": "sponge_case"}))?;
    ensure(
        nested.style == CaseStyle::Unknown,
        "unknown value in a field",
    )?;
    let kind: StepKind = serde_json::from_value(json!("rot13"))?;
    ensure(kind == StepKind::Unknown, "unknown step kind")?;
    ensure(
        serde_json::from_value::<CaseStyle>(json!(1)).is_err(),
        "non-string",
    )?;
    for unknown in [
        serde_json::to_value(CaseStyle::Unknown),
        serde_json::to_value(StepKind::Unknown),
        serde_json::to_value(EchoStyle::Unknown),
    ] {
        ensure(unknown.is_err(), "Unknown cannot be serialized")?;
    }
    Ok(())
}

fn transforms() -> Vec<(Transform, Value)> {
    vec![
        (Transform::Reverse(Reverse {}), json!({"reverse": {}})),
        (
            Transform::Case(Case {
                style: CaseStyle::Title,
            }),
            json!({"case": {"style": "title"}}),
        ),
        (
            Transform::Replace(Replace {
                from: "a".to_owned(),
                to: "b".to_owned(),
            }),
            json!({"replace": {"from": "a", "to": "b"}}),
        ),
        (
            Transform::Truncate(Truncate { max_chars: 3 }),
            json!({"truncate": {"max_chars": 3}}),
        ),
    ]
}

#[test]
fn union_round_trips_known_variants() -> TestResult {
    for (transform, wire) in transforms() {
        ensure(serde_json::to_value(&transform)? == wire, "serialize")?;
        ensure(
            serde_json::from_value::<Transform>(wire)? == transform,
            "decode",
        )?;
    }
    let text = r#"[{"truncate":{"max_chars":3,"added_later":true}},{"reverse":{}}]"#;
    let steps: Vec<Transform> = serde_json::from_str(text)?;
    ensure(
        steps.len() == 2,
        "decodes from a string and ignores unknown fields",
    )
}

#[test]
fn unknown_union_key_decodes_to_unknown() -> TestResult {
    let step: Transform = serde_json::from_value(json!({"rot13": {"n": 13}}))?;
    ensure(step == Transform::Unknown, "unknown key")?;
    ensure(
        serde_json::to_value(Transform::Unknown).is_err(),
        "Unknown cannot be serialized",
    )
}

#[test]
fn union_needs_exactly_one_key() -> TestResult {
    for wire in [
        json!({}),
        json!({"reverse": {}, "truncate": {"max_chars": 1}}),
        json!("reverse"),
        json!(["reverse"]),
    ] {
        ensure(
            serde_json::from_value::<Transform>(wire).is_err(),
            "rejected",
        )?;
    }
    let err = serde_json::from_str::<Transform>(r#"{"reverse":{},"reverse":{}}"#);
    let message = err.err().map(|e| e.to_string()).unwrap_or_default();
    ensure(
        message.starts_with("a union value must have exactly one key"),
        "duplicate keys count",
    )
}

#[test]
fn union_variant_errors_name_the_key() -> TestResult {
    let err = serde_json::from_value::<Transform>(json!({"replace": {"from": "a"}}));
    let message = err.err().map(|e| e.to_string()).unwrap_or_default();
    ensure(
        message == "replace: missing field `to`",
        "error names the key",
    )
}

fn transform_response() -> TransformResponse {
    TransformResponse {
        result: "cba".to_owned(),
        applied: vec![AppliedStep {
            step_index: 0,
            kind: StepKind::Reverse,
            step: Transform::Reverse(Reverse {}),
            output: "cba".to_owned(),
        }],
        stats: BTreeMap::from([
            ("chars_in".to_owned(), 3),
            ("chars_out".to_owned(), u64::MAX),
            ("steps".to_owned(), 1),
        ]),
        served_by: "echo-beta".to_owned(),
        instance: "b1".to_owned(),
    }
}

#[test]
fn map_round_trips() -> TestResult {
    let response = transform_response();
    let wire = json!({
        "result": "cba",
        "applied": [{"step_index": 0, "kind": "reverse", "step": {"reverse": {}}, "output": "cba"}],
        "stats": {"chars_in": 3, "chars_out": u64::MAX, "steps": 1},
        "served_by": "echo-beta",
        "instance": "b1"
    });
    ensure(serde_json::to_value(&response)? == wire, "serialize")?;
    let back: TransformResponse = serde_json::from_value(wire.clone())?;
    ensure(back == response, "round trip")?;
    ensure(back.stats.get("chars_out") == Some(&u64::MAX), "u64 values")?;
    let mut negative = wire;
    if let Some(stats) = negative.get_mut("stats") {
        *stats = json!({"a": -1});
    }
    ensure(
        serde_json::from_value::<TransformResponse>(negative).is_err(),
        "values keep their type",
    )
}

#[test]
fn response_with_unknown_step_and_kind_decodes() -> TestResult {
    let wire = json!({
        "result": "x",
        "applied": [{"step_index": 0, "kind": "rot13", "step": {"rot13": {"n": 13}}, "output": "x"}],
        "stats": {},
        "served_by": "echo-beta",
        "instance": "b1"
    });
    let response: TransformResponse = serde_json::from_value(wire)?;
    let step = response.applied.first();
    ensure(
        step.is_some_and(|s| s.kind == StepKind::Unknown && s.step == Transform::Unknown),
        "unknown variant and value inside a response",
    )?;
    ensure(
        serde_json::to_value(&response).is_err(),
        "a response holding Unknown cannot be re-serialized",
    )
}
