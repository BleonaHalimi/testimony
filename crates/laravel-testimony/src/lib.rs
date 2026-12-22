//! Records a Laravel Rust app's real API traffic while its tests run.
//!
//! Recording is off unless `TESTIMONY_RECORD` is on. Nothing hides secrets in response bodies
//! yet, so only record demo data.

mod recording;

use std::path::PathBuf;

use laravel::axum::body::{Body, HttpBody, to_bytes};
use laravel::config::{Config, Env, Section};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::http::{Middleware, Next, Request, Response};

pub use recording::Recording;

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

/// Saves each JSON response, with the route that produced it.
pub struct RecordTestimony {
    directory: PathBuf,
}

impl Middleware for RecordTestimony {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        // The next middleware takes the request, so read the route first.
        let route = request
            .current_route()
            .map(|route| (route.uri().to_owned(), route.handler().to_owned()));
        let method = request.method().to_string();

        let response = next.run(request).await;

        let Some((uri, handler)) = route else {
            return Ok(response);
        };
        if !is_recordable(&response) {
            return Ok(response);
        }

        let (parts, body) = response.into_http().into_parts();
        let bytes = to_bytes(body, usize::MAX).await?;

        // A body that claims to be JSON but isn't is the app's business, so pass it on.
        if let Ok(body) = serde_json::from_slice(&bytes) {
            Recording {
                method,
                uri,
                handler,
                status: parts.status.as_u16(),
                body,
            }
            .save(&self.directory)?;
        }

        Ok(Response::from_http(
            laravel::axum::http::Response::from_parts(parts, Body::from(bytes)),
        ))
    }
}

/// Whether the response is JSON that is already in memory. Reading a stream could wait forever.
fn is_recordable(response: &Response) -> bool {
    let is_json = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase())
        .is_some_and(|value| value == "application/json" || value.ends_with("+json"));

    is_json && response.body().size_hint().exact().is_some()
}
