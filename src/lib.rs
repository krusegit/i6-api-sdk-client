//! Typed async Rust client for the i6 API platform.
//!
//! The platform exposes many upstream REST APIs behind one proxy on one port.
//! The client uses a default [`reqwest::Client`]: `https://` base URLs use TLS
//! (rustls, the operating system's trust store, HTTP/2 or HTTP/1.1 by ALPN)
//! and `http://` base URLs use cleartext HTTP/1.1. This crate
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
//! [`I6Client::from_env`] reads the base URL from `I6_BASE_URL` (default
//! `https://localhost:8443`); [`I6Client::new`] and [`I6Client::builder`] take it
//! as an argument. Request types have a `new` with the required fields and a
//! setter per optional field, unions a constructor per variant
//! (`Transform::replace("a", "b")`); their fields are public too.
//!
//! ```no_run
//! use i6_api_sdk_client::{I6Client, apis::echo_alpha::EchoRequest};
//!
//! # async fn demo() -> Result<(), Box<dyn std::error::Error>> {
//! let client = I6Client::from_env()?;
//! let request = EchoRequest::new("hi").repeat(2);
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
/// The `reqwest` version this crate is built on, for
/// [`I6ClientBuilder::http_client`].
pub use reqwest;
pub use reqwest::header;
