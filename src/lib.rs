//! Typed async Rust client for the i6 API platform.
//!
//! The platform exposes many upstream REST APIs behind one proxy that speaks
//! cleartext HTTP/2 with prior knowledge (no TLS, no HTTP/1.1). This crate
//! provides a hand-written core ([`I6Client`], [`Error`], [`ApiError`],
//! [`OperationError`]) plus one generated module per API in [`apis`],
//! produced by `i6-api-codegen` from the `OpenAPI` documents stored in
//! `specs/`.
//!
//! Every operation returns `Result<T, Error<E>>`, where `E` is the
//! operation's error set: a generated enum with one variant per error type
//! the operation can return (its own and the platform's), plus
//! `Unknown(ApiError)` for error types added after this SDK was generated.
//! Errors are identified by the `x-amzn-errortype` response header, falling
//! back to the `code` member of the JSON error body.
//!
//! ```no_run
//! use i6_api_sdk_client::{I6Client, apis::echo_alpha::EchoRequest};
//!
//! # async fn demo() -> Result<(), Box<dyn std::error::Error>> {
//! let client = I6Client::new("http://127.0.0.1:8080")?;
//! let request = EchoRequest { message: "hi".to_owned(), repeat: Some(2), style: None };
//! let response = client.echo_alpha().echo(&request).await?;
//! assert_eq!(response.message, "hihi", "echo repeats the message");
//! # Ok(())
//! # }
//! ```
#![forbid(unsafe_code)]

pub mod apis;
mod client;
pub mod de;
mod error;
mod operation;

pub use client::{I6Client, I6ClientBuilder};
pub use error::Error;
pub use operation::{ApiError, OperationError};
pub use reqwest::header;
