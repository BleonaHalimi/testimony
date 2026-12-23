//! Records a Laravel Rust app's real API traffic while its tests run.
//!
//! Recording is off unless `TESTIMONY_RECORD` is on. Passwords, tokens, cookies and other
//! secrets are hidden before anything is saved: see [`redact`].

pub use testimony::redact;

use std::path::PathBuf;

use laravel::axum::body::{Body, HttpBody, to_bytes};
use laravel::axum::http::{self, HeaderMap};
use laravel::config::{Config, Env, Section};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::http::{Middleware, Next, Request, Response};

pub use testimony::{BodyFormat, RecordedRequest, RecordedResponse, Recording};

/// Testimony's settings, read from the environment.
#[derive(Debug, Clone, Section)]
pub struct TestimonyConfig {
    /// Whether to record.
    #[env("TESTIMONY_RECORD", default = false)]
    pub record: bool,
    /// The directory for recordings. A relative path starts at the directory the tests run in.
    #[env("TESTIMONY_PATH", default = "target/testimony")]
    pub path: String,
}

/// Adds the recorder to the `api` middleware group when recording is on.
pub struct TestimonyServiceProvider;

impl ServiceProvider for TestimonyServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        let config = app.config().section::<TestimonyConfig>();
        if config.record {
            let directory = PathBuf::from(&config.path);
            app.middleware().api(|api| {
                api.prepend(RecordTestimony { directory });
            });
        }
    }
}

/// Saves each JSON response, the request that produced it, and its route. A request's body is
/// saved when it's JSON, a form or an upload; of an upload, only each file's name, type and size.
pub struct RecordTestimony {
    directory: PathBuf,
}

impl Middleware for RecordTestimony {
    async fn handle(&self, mut request: Request, next: Next) -> laravel::Result<Response> {
        let Some((uri, handler)) = request
            .current_route()
            .map(|route| (route.uri().to_owned(), route.handler().to_owned()))
        else {
            return Ok(next.run(request).await);
        };

        let method = request.method().to_string();
        // Route parameters are only known here, so secret ones are hidden now.
        let path = redact::path(request.path(), &uri, |name| {
            request.route(name).map(str::to_owned)
        });
        let query = request.uri().query().map(str::to_owned);
        let headers = header_pairs(request.headers());

        // The raw bytes are read, not the input, so the recorder never rejects a body: an
        // invalid or oversized one reaches the handler, which answers as it would unrecorded.
        // Input that middleware before this one already read comes along in the parts.
        // JSON, forms and uploads are kept; of an upload, only each file's name, type and size.
        let (parts, raw) = request.into_http().into_parts();
        let bytes = to_bytes(raw, usize::MAX).await?;
        let content_type = parts
            .headers
            .get("content-type")
            .and_then(|value| value.to_str().ok());
        let (body_format, body) = testimony::body::read(content_type, &bytes);
        request = Request::from_http(http::Request::from_parts(parts, Body::from(bytes)));

        let response = next.run(request).await;
        if !is_recordable(&response) {
            return Ok(response);
        }

        let (parts, response_body) = response.into_http().into_parts();
        let bytes = to_bytes(response_body, usize::MAX).await?;

        // An empty body, as a `204` has, is recorded as `null`. A body that claims to be JSON
        // but isn't is the app's business, so it's passed on unrecorded.
        let response_body = if bytes.is_empty() {
            Ok(serde_json::Value::Null)
        } else {
            serde_json::from_slice(&bytes)
        };
        if let Ok(response_body) = response_body {
            Recording {
                method,
                uri,
                handler,
                request: RecordedRequest {
                    path,
                    query,
                    headers,
                    body,
                    body_format,
                },
                response: RecordedResponse {
                    status: parts.status.as_u16(),
                    headers: header_pairs(&parts.headers),
                    body: response_body,
                },
            }
            .save(&self.directory)?;
        }

        Ok(Response::from_http(http::Response::from_parts(
            parts,
            Body::from(bytes),
        )))
    }
}

/// The headers as name and value pairs. A value that isn't text is hidden.
fn header_pairs(headers: &HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(name, value)| {
            let value = value.to_str().unwrap_or(redact::HIDDEN);
            (
                name.as_str().to_owned(),
                redact::header(name.as_str(), value),
            )
        })
        .collect()
}

fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase())
        .is_some_and(|value| value == "application/json" || value.ends_with("+json"))
}

/// Whether the response is JSON, or empty, and already in memory. Reading a stream could wait
/// forever.
fn is_recordable(response: &Response) -> bool {
    let size = response.body().size_hint().exact();
    size == Some(0) || (is_json(response.headers()) && size.is_some())
}
