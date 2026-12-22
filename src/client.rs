//! The hand-written HTTP core shared by all generated API modules.

use std::ffi::OsString;
use std::time::Duration;

use reqwest::header::{ACCEPT, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Method, StatusCode, Url};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{Error, OperationError};

/// Response header carrying the error type name (AWS restJson1 convention).
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// Environment variable with the base URL for [`I6Client::from_env`].
const BASE_URL_VAR: &str = "I6_BASE_URL";

/// Base URL of a local platform, used by [`I6Client::from_env`] by default.
const DEFAULT_BASE_URL: &str = "https://localhost:8443";

/// Client for the i6 proxy.
///
/// Uses a default [`reqwest::Client`]: `https://` base URLs use TLS (rustls,
/// verified against the operating system's trust store; ALPN negotiates
/// HTTP/2 or HTTP/1.1), `http://` base URLs use cleartext HTTP/1.1.
///
/// Cheap to clone (the underlying [`reqwest::Client`] is reference counted).
/// Typed per-API views are obtained through the generated accessors, e.g.
/// [`I6Client::echo_alpha`].
#[derive(Debug, Clone)]
pub struct I6Client {
    http: reqwest::Client,
    base_url: String,
    headers: HeaderMap,
    timeout: Option<Duration>,
}

impl I6Client {
    /// Creates a client for the proxy at `base_url` (e.g. `https://localhost:8443`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidBaseUrl`] if `base_url` is not an `https://` or `http://`
    /// URL with a host and without credentials, query or fragment, or
    /// [`Error::Transport`] if the HTTP client cannot be built.
    pub fn new(base_url: &str) -> Result<Self, Error> {
        Self::builder(base_url).build()
    }

    /// Creates a client for the proxy at the URL in the environment variable
    /// `I6_BASE_URL`, or at `https://localhost:8443` if it is unset or empty.
    ///
    /// # Errors
    ///
    /// The same as [`I6Client::new`].
    pub fn from_env() -> Result<Self, Error> {
        Self::new(&base_url_or_default(std::env::var_os(BASE_URL_VAR)))
    }

    /// Starts building a client for the proxy at `base_url`.
    #[must_use]
    pub fn builder(base_url: &str) -> I6ClientBuilder {
        I6ClientBuilder {
            base_url: base_url.to_owned(),
            http: None,
            headers: HeaderMap::new(),
            timeout: None,
        }
    }

    /// The normalized base URL (no trailing slash).
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Sends `method <base>/<api><path>` with an optional JSON body and decodes
    /// the JSON `200` response; any other status is classified by
    /// [`Error::from_response`] into the operation's error set `E`.
    pub(crate) async fn call<Req, Resp, E>(
        &self,
        method: Method,
        api: &str,
        path: &str,
        body: Option<&Req>,
    ) -> Result<Resp, Error<E>>
    where
        Req: Serialize + Sync + ?Sized,
        Resp: DeserializeOwned,
        E: OperationError,
    {
        let url = format!("{}/{api}{path}", self.base_url);
        let mut request = self
            .http
            .request(method, url)
            .headers(self.headers.clone())
            .header(ACCEPT, HeaderValue::from_static("application/json"));
        if let Some(timeout) = self.timeout {
            request = request.timeout(timeout);
        }
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await.map_err(Error::Transport)?;
        let status = response.status();
        let error_type = response
            .headers()
            .get(ERROR_TYPE_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let bytes = response.bytes().await.map_err(Error::Transport)?;
        if status == StatusCode::OK {
            serde_json::from_slice(&bytes).map_err(Error::Decode)
        } else {
            Err(Error::from_response(
                status.as_u16(),
                error_type.as_deref(),
                &bytes,
            ))
        }
    }
}

/// Builder for [`I6Client`].
#[derive(Debug)]
pub struct I6ClientBuilder {
    base_url: String,
    http: Option<reqwest::Client>,
    headers: HeaderMap,
    timeout: Option<Duration>,
}

impl I6ClientBuilder {
    /// Uses a caller-provided [`reqwest::Client`] instead of the default one,
    /// e.g. to trust extra root certificates
    /// ([`reqwest::ClientBuilder::tls_certs_merge`]) or to set a proxy.
    #[must_use]
    pub fn http_client(mut self, http: reqwest::Client) -> Self {
        self.http = Some(http);
        self
    }

    /// Sets a per-request timeout (whole request, including the body).
    #[must_use]
    pub const fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Adds a header sent with every request (e.g. `x-request-id`).
    ///
    /// The proxy only forwards `content-type`, `accept` and `x-request-id`.
    #[must_use]
    pub fn default_header(mut self, name: HeaderName, value: HeaderValue) -> Self {
        self.headers.append(name, value);
        self
    }

    /// Validates the base URL and builds the client.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidBaseUrl`] if the base URL is not an `https://` or
    /// `http://` URL with a host and without credentials, query or fragment,
    /// or [`Error::Transport`] if the default HTTP client cannot be built.
    pub fn build(self) -> Result<I6Client, Error> {
        let base_url = normalize_base_url(&self.base_url)?;
        let http = match self.http {
            Some(http) => http,
            None => reqwest::Client::builder()
                .build()
                .map_err(Error::Transport)?,
        };
        Ok(I6Client {
            http,
            base_url,
            headers: self.headers,
            timeout: self.timeout,
        })
    }
}

/// `value` (of [`BASE_URL_VAR`]), or [`DEFAULT_BASE_URL`] if unset or empty.
fn base_url_or_default(value: Option<OsString>) -> String {
    value.filter(|url| !url.is_empty()).map_or_else(
        || DEFAULT_BASE_URL.to_owned(),
        |url| url.to_string_lossy().into_owned(),
    )
}

/// Checks that `raw` is an `https://` or `http://` URL with a host and no credentials,
/// query or fragment, and returns it without a trailing slash.
fn normalize_base_url(raw: &str) -> Result<String, Error> {
    let invalid = |reason: &str| Error::InvalidBaseUrl(format!("{raw:?}: {reason}"));
    let url = Url::parse(raw).map_err(|err| invalid(&err.to_string()))?;
    if !matches!(url.scheme(), "https" | "http") {
        return Err(invalid("scheme must be https or http"));
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err(invalid("missing host"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid("credentials are not allowed"));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(invalid("query and fragment are not allowed"));
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

#[cfg(test)]
mod tests {
    use super::{I6Client, base_url_or_default, normalize_base_url};
    use crate::Error;
    use crate::header::{HeaderName, HeaderValue};
    use std::time::Duration;

    #[test]
    fn accepts_https_and_http_urls() {
        let ok = |raw: &str| normalize_base_url(raw).unwrap();
        assert_eq!(ok("https://localhost:8443"), "https://localhost:8443");
        assert_eq!(ok("https://api.example.com/"), "https://api.example.com");
        assert_eq!(
            ok("https://localhost:8443/gw/"),
            "https://localhost:8443/gw"
        );
        assert_eq!(ok("http://127.0.0.1:8080"), "http://127.0.0.1:8080");
        assert_eq!(ok("http://127.0.0.1:8080/"), "http://127.0.0.1:8080");
        assert_eq!(ok("http://localhost:8080/gw/"), "http://localhost:8080/gw");
        assert_eq!(ok("http://[::1]:9000"), "http://[::1]:9000");
    }

    #[test]
    fn rejects_invalid_urls() {
        for raw in [
            "ftp://host",
            "ws://host",
            "https://",
            "https://user@host",
            "127.0.0.1:8080",
            "",
            "http://user:pw@host",
            "http://host/?q=1",
            "http://host/#frag",
        ] {
            assert!(
                matches!(normalize_base_url(raw), Err(Error::InvalidBaseUrl(_))),
                "{raw:?} must be rejected"
            );
        }
    }

    #[test]
    fn base_url_comes_from_the_environment_or_is_local() {
        let chosen = |value: Option<&str>| base_url_or_default(value.map(Into::into));
        assert_eq!(chosen(None), "https://localhost:8443", "unset");
        assert_eq!(chosen(Some("")), "https://localhost:8443", "empty");
        assert_eq!(chosen(Some("http://host:1/gw")), "http://host:1/gw", "set");
        let client = I6Client::new(&chosen(None)).unwrap();
        assert_eq!(client.base_url(), "https://localhost:8443", "valid default");
        assert!(
            I6Client::new(&chosen(Some("localhost:8443"))).is_err(),
            "a bad value is an error, not the default"
        );
    }

    #[test]
    fn builder_applies_options() {
        let client = I6Client::builder("http://127.0.0.1:1/")
            .timeout(Duration::from_secs(3))
            .default_header(
                HeaderName::from_static("x-request-id"),
                HeaderValue::from_static("abc"),
            )
            .build()
            .unwrap();
        assert_eq!(client.base_url(), "http://127.0.0.1:1");
        assert_eq!(client.timeout, Some(Duration::from_secs(3)));
        assert_eq!(client.headers.len(), 1, "one default header");
        assert!(
            I6Client::new("https://example.com").is_ok(),
            "https accepted"
        );
        assert!(I6Client::new("ftp://example.com").is_err(), "ftp rejected");
    }
}
