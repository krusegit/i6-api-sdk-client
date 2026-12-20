//! Typed async Rust client for the i6 API platform.
//!
//! The platform exposes many upstream REST APIs behind one proxy that speaks
//! cleartext HTTP/2 with prior knowledge (no TLS, no HTTP/1.1). This crate
//! provides a hand-written core ([`I6Client`], [`Error`]) plus one generated
//! module per API in [`apis`], produced by `i6-api-codegen` from the `OpenAPI`
//! documents stored in `specs/`.
//!
//! ```no_run
//! use i6_api_sdk_client::{I6Client, apis::echo_alpha::EchoRequest};
//!
//! # async fn demo() -> Result<(), i6_api_sdk_client::Error> {
//! let client = I6Client::new("http://127.0.0.1:8080")?;
//! let request = EchoRequest { message: "hi".to_owned(), repeat: Some(2) };
//! let response = client.echo_alpha().echo(&request).await?;
//! assert_eq!(response.message, "hihi", "echo repeats the message");
//! # Ok(())
//! # }
//! ```
#![forbid(unsafe_code)]

pub mod apis;
mod client;
mod error;

pub use client::{I6Client, I6ClientBuilder};
pub use error::Error;
pub use reqwest::header;
