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
use i6_api_sdk_client::{Error, I6Client};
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
    let (status, reply) = match path.as_str() {
        "/echo-alpha/echo" => (
            StatusCode::OK,
            r#"{"message":"hihihi","repeated":3,"served_by":"echo-alpha","instance":"a1"}"#,
        ),
        "/echo-beta/info" => (
            StatusCode::OK,
            r#"{"name":"echo-beta","version":"0.1.0","instance":"b1","uptime_ms":42}"#,
        ),
        "/echo-beta/reverse" => (
            StatusCode::BAD_REQUEST,
            r#"{"error":{"code":"invalid_body","message":"tags must be strings"}}"#,
        ),
        "/echo-alpha/info" => (
            StatusCode::OK,
            r#"{"name":"echo-alpha","version":"0.1.0","instance":"a1","uptime_ms":1,"x":1}"#,
        ),
        _ => (StatusCode::BAD_GATEWAY, "upstream down"),
    };
    let mut response = Response::new(Full::new(Bytes::from_static(reply.as_bytes())));
    *response.status_mut() = status;
    Ok(response)
}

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
    };
    let response = client.echo_alpha().echo(&request).await.unwrap();
    assert_eq!(response.message, "hihihi");
    assert_eq!(response.repeated, 3);
    assert_eq!(response.served_by, "echo-alpha");

    let seen = log.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "exactly one request");
    let first = &seen[0];
    assert_eq!(first.method, "POST");
    assert_eq!(first.path, "/echo-alpha/echo");
    assert_eq!(first.version, hyper::Version::HTTP_2, "prior-knowledge h2");
    assert_eq!(first.request_id.as_deref(), Some("req-1"));
    assert_eq!(first.body, r#"{"message":"hi","repeat":3}"#);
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
    match err {
        Error::Api {
            status,
            code,
            message,
        } => {
            assert_eq!(status, 400);
            assert_eq!(code, "invalid_body");
            assert_eq!(message, "tags must be strings");
        }
        other => panic!("expected Api error, got {other:?}"),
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
