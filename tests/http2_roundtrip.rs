//! End-to-end test against a tiny local HTTP/2 prior-knowledge server.

use std::convert::Infallible;
use std::sync::{Arc, Mutex};

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::http2;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioExecutor, TokioIo};
use i6_api_sdk_client::apis::{echo_alpha, echo_beta};
use i6_api_sdk_client::header::{HeaderName, HeaderValue};
use i6_api_sdk_client::{ApiError, Error, I6Client};
use tokio::net::TcpListener;

/// One request as seen by the test server.
#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    version: hyper::Version,
    request_id: Option<String>,
    body: String,
}

type Log = Arc<Mutex<Vec<Seen>>>;

async fn handle(log: Log, req: Request<Incoming>) -> Result<Response<Full<Bytes>>, Infallible> {
    let method = req.method().to_string();
    let path = req.uri().path().to_owned();
    let version = req.version();
    let request_id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let bytes = req.into_body().collect().await.unwrap().to_bytes();
    let body = String::from_utf8(bytes.to_vec()).unwrap();
    log.lock().unwrap().push(Seen {
        method,
        path: path.clone(),
        version,
        request_id,
        body,
    });
    let (status, error_type, reply) = route(&path);
    let mut response = Response::new(Full::new(Bytes::from_static(reply.as_bytes())));
    *response.status_mut() = status;
    if let Some(error_type) = error_type {
        response
            .headers_mut()
            .insert("x-amzn-errortype", HeaderValue::from_static(error_type));
    }
    Ok(response)
}

/// Status, `x-amzn-errortype` header and body of the canned reply to `path`.
fn route(path: &str) -> (StatusCode, Option<&'static str>, &'static str) {
    match path {
        "/echo-alpha/echo" => (
            StatusCode::OK,
            None,
            r#"{"message":"HIHIHI","repeated":3,"style":"shout","served_by":"echo-alpha","instance":"a1"}"#,
        ),
        "/forbidden/echo-alpha/echo" => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("ForbiddenWord"),
            r#"{"code":"ForbiddenWord","message":"the message contains `secret`","word":"secret"}"#,
        ),
        "/echo-beta/info" => (
            StatusCode::OK,
            None,
            r#"{"name":"echo-beta","version":"0.1.0","instance":"b1","uptime_ms":42}"#,
        ),
        "/echo-beta/reverse" => (
            StatusCode::BAD_REQUEST,
            None,
            r#"{"error":{"code":"invalid_body","message":"tags must be strings"}}"#,
        ),
        "/echo-beta/transform" => (StatusCode::OK, None, TRANSFORM_REPLY),
        "/echo-alpha/info" => (
            StatusCode::OK,
            None,
            r#"{"name":"echo-alpha","version":"0.1.0","instance":"a1","uptime_ms":1,"x":1}"#,
        ),
        "/typed/echo-alpha/info" => (
            StatusCode::NOT_FOUND,
            Some("aws.protocols#NotFound:http://example.com/"),
            r#"{"code":"legacy_code","message":"no such route"}"#,
        ),
        _ => (StatusCode::BAD_GATEWAY, None, "upstream down"),
    }
}

/// A transform reply from a newer server: the second step is a union variant
/// (`rot13`) and a `StepKind` this SDK does not know.
const TRANSFORM_REPLY: &str = r#"{"result":"nop","applied":[
  {"step_index":0,"kind":"reverse","step":{"reverse":{}},"output":"pon"},
  {"step_index":1,"kind":"rot13","step":{"rot13":{"n":13}},"output":"nop"}],
  "stats":{"chars_in":3,"chars_out":3,"steps":2},"served_by":"echo-beta","instance":"b1"}"#;

/// Starts an h2c-only server on an ephemeral loopback port.
async fn start_server() -> (String, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log: Log = Arc::default();
    let server_log = Arc::clone(&log);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let log = Arc::clone(&server_log);
            tokio::spawn(async move {
                let service = service_fn(move |req| handle(Arc::clone(&log), req));
                let conn = http2::Builder::new(TokioExecutor::new())
                    .serve_connection(TokioIo::new(stream), service);
                drop(conn.await);
            });
        }
    });
    (format!("http://{addr}"), log)
}

#[tokio::test]
async fn post_sends_path_method_body_and_headers() {
    let (base, log) = start_server().await;
    let client = I6Client::builder(&base)
        .default_header(
            HeaderName::from_static("x-request-id"),
            HeaderValue::from_static("req-1"),
        )
        .build()
        .unwrap();
    let request = echo_alpha::EchoRequest {
        message: "hi".to_owned(),
        repeat: Some(3),
        style: Some(echo_alpha::EchoStyle::Shout),
    };
    let response = client.echo_alpha().echo(&request).await.unwrap();
    assert_eq!(response.message, "HIHIHI");
    assert_eq!(response.repeated, 3);
    assert_eq!(response.style, echo_alpha::EchoStyle::Shout);
    assert_eq!(response.served_by, "echo-alpha");

    let seen = log.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "exactly one request");
    let first = &seen[0];
    assert_eq!(first.method, "POST");
    assert_eq!(first.path, "/echo-alpha/echo");
    assert_eq!(first.version, hyper::Version::HTTP_2, "prior-knowledge h2");
    assert_eq!(first.request_id.as_deref(), Some("req-1"));
    assert_eq!(first.body, r#"{"message":"hi","repeat":3,"style":"shout"}"#);
}

#[tokio::test]
async fn get_has_no_body() {
    let (base, log) = start_server().await;
    let client = I6Client::new(&base).unwrap();
    let info = client.echo_beta().info().await.unwrap();
    assert_eq!(info.name, "echo-beta");
    assert_eq!(info.uptime_ms, 42);
    let seen = log.lock().unwrap().clone();
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[0].path, "/echo-beta/info");
    assert!(seen[0].body.is_empty(), "GET carries no body");
}

/// An error type the operation does not declare (here: the nested envelope of
/// older platforms) becomes `Unknown(ApiError)`.
#[tokio::test]
async fn decodes_error_envelope() {
    let (base, _log) = start_server().await;
    let client = I6Client::new(&base).unwrap();
    let request = echo_beta::ReverseRequest {
        text: "abc".to_owned(),
        tags: vec!["t".to_owned()],
        uppercase: None,
    };
    let err = client.echo_beta().reverse(&request).await.unwrap_err();
    let expected = ApiError {
        status: 400,
        code: "invalid_body".to_owned(),
        message: "tags must be strings".to_owned(),
    };
    assert_eq!(err.status(), Some(400), "status of Unknown");
    match err {
        Error::Operation(echo_beta::ReverseError::Unknown(error)) => assert_eq!(error, expected),
        other => panic!("expected an Unknown operation error, got {other:?}"),
    }
}

/// A declared error type arrives as its variant of the operation's error enum.
#[tokio::test]
async fn declared_error_is_typed() {
    let (base, _log) = start_server().await;
    let client = I6Client::new(&format!("{base}/forbidden")).unwrap();
    let request = echo_alpha::EchoRequest {
        message: "a secret".to_owned(),
        repeat: None,
        style: None,
    };
    let err = client.echo_alpha().echo(&request).await.unwrap_err();
    assert_eq!(err.status(), Some(echo_alpha::ForbiddenWord::STATUS));
    assert_eq!(
        err.to_string(),
        "operation error: ForbiddenWord: the message contains `secret`"
    );
    match err {
        Error::Operation(echo_alpha::EchoError::ForbiddenWord(error)) => {
            assert_eq!(error.word, "secret");
            assert_eq!(error.message, "the message contains `secret`");
        }
        other => panic!("expected ForbiddenWord, got {other:?}"),
    }
}

/// Unknown union variants and enum values in a response decode as `Unknown`.
#[tokio::test]
async fn unknown_union_variant_and_enum_value_decode() {
    let (base, log) = start_server().await;
    let client = I6Client::new(&base).unwrap();
    let request = echo_beta::TransformRequest {
        text: "nop".to_owned(),
        steps: vec![
            echo_beta::Transform::Reverse(echo_beta::Reverse {}),
            echo_beta::Transform::Case(echo_beta::Case {
                style: echo_beta::CaseStyle::Title,
            }),
        ],
    };
    let response = client.echo_beta().transform(&request).await.unwrap();
    assert_eq!(response.result, "nop");
    assert_eq!(response.stats.get("steps"), Some(&2));
    let kinds: Vec<_> = response.applied.iter().map(|a| a.kind).collect();
    assert_eq!(
        kinds,
        [echo_beta::StepKind::Reverse, echo_beta::StepKind::Unknown]
    );
    let steps: Vec<_> = response.applied.iter().map(|a| &a.step).collect();
    assert_eq!(
        steps,
        [
            &echo_beta::Transform::Reverse(echo_beta::Reverse {}),
            &echo_beta::Transform::Unknown
        ]
    );
    let seen = log.lock().unwrap().clone();
    assert_eq!(
        seen[0].body,
        r#"{"text":"nop","steps":[{"reverse":{}},{"case":{"style":"title"}}]}"#
    );
}

/// The `x-amzn-errortype` header names the error type (sanitized) and takes
/// precedence over the body `code`.
#[tokio::test]
async fn error_type_header_names_the_error() {
    let (base, _log) = start_server().await;
    let client = I6Client::new(&format!("{base}/typed")).unwrap();
    let err = client.echo_alpha().info().await.unwrap_err();
    assert_eq!(err.status(), Some(404), "status of the operation error");
    match err {
        Error::Operation(echo_alpha::InfoError::NotFound(error)) => {
            assert_eq!(error.message, "no such route");
        }
        other => panic!("expected NotFound, got {other:?}"),
    }
}

/// A newer server may add response fields: the client ignores them.
#[tokio::test]
async fn unknown_response_field_is_ignored() -> Result<(), Box<dyn std::error::Error>> {
    let (base, _log) = start_server().await;
    let client = I6Client::new(&base)?;
    let info = client.echo_alpha().info().await?;
    let expected = echo_alpha::InfoResponse {
        name: "echo-alpha".to_owned(),
        version: "0.1.0".to_owned(),
        instance: "a1".to_owned(),
        uptime_ms: 1,
    };
    if info == expected {
        Ok(())
    } else {
        Err(format!("got {info:?}").into())
    }
}

#[tokio::test]
async fn non_envelope_error_is_unexpected_status() {
    let (base, _log) = start_server().await;
    let client = I6Client::new(&format!("{base}/gateway/")).unwrap();
    let err = client.echo_alpha().info().await.unwrap_err();
    match err {
        Error::UnexpectedStatus { status, body } => {
            assert_eq!(status, 502);
            assert_eq!(body, "upstream down");
        }
        other => panic!("expected UnexpectedStatus, got {other:?}"),
    }
}
