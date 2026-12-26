//! Records a Laravel Rust app's real API traffic while its tests run.
//!
//! Recording is off unless `TESTIMONY_RECORD` is on, and even then it only happens when
//! `APP_ENV` is `testing`, as it is in tests, or `local`. So a deployed app never records, even
//! with `TESTIMONY_RECORD` set by mistake. Passwords, tokens, cookies and other secrets are
//! hidden before anything is saved: see [`redact`].

pub use testimony::redact;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::pin::Pin;
use std::task::{Context, Poll};

use http_body::{Frame, SizeHint};
use laravel::axum::body::{Body, Bytes, HttpBody, to_bytes};
use laravel::axum::http::{self, HeaderMap};
use laravel::config::app::Environment;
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

/// The largest body, of a request or a response, that's read to be recorded. A larger one passes
/// through untouched and isn't recorded. So recording never holds more than this in memory for a
/// request, whatever a client sends.
pub const MAX_BODY: usize = 10 * 1024 * 1024;

/// Adds the recorder to the `api` middleware group when recording is on and `APP_ENV` is
/// `testing` or `local`.
pub struct TestimonyServiceProvider;

impl ServiceProvider for TestimonyServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        let config = app.config().section::<TestimonyConfig>();
        if config.record {
            let env = &app.config().app.env;
            if !matches!(env, Environment::Testing | Environment::Local) {
                // A deployed app's real traffic, with its users' data, must never be saved.
                eprintln!(
                    "Testimony isn't recording: TESTIMONY_RECORD is on, but APP_ENV is `{}`. \
                     It only records when APP_ENV is `testing`, as it is in tests, or `local`.",
                    env.as_str()
                );
                return;
            }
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
        // invalid one reaches the handler, which answers as it would unrecorded. Input that
        // middleware before this one already read comes along in the parts. JSON, forms and
        // uploads are kept; of an upload, only each file's name, type and size.
        //
        // At most `MAX_BODY` is read. A larger body passes on as it was sent, so the app's own
        // limits still apply to it, and only the fact that there was one is recorded.
        let (parts, raw) = request.into_http().into_parts();
        let (body_format, body, raw) = match read_up_to(raw, MAX_BODY).await? {
            Read::Whole(bytes) => {
                let content_type = parts
                    .headers
                    .get("content-type")
                    .and_then(|value| value.to_str().ok());
                let (body_format, body) = testimony::body::read(content_type, &bytes);
                (body_format, body, Body::from(bytes))
            }
            Read::TooLarge(body) => (BodyFormat::Unrecorded, None, body),
        };
        request = Request::from_http(http::Request::from_parts(parts, raw));

        let response = next.run(request).await;
        if !is_recordable(&response) {
            return Ok(response);
        }

        let (parts, response_body) = response.into_http().into_parts();
        let bytes = to_bytes(response_body, MAX_BODY).await?;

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

/// A request body, read whole, or passed on as it came because it was larger than the limit.
enum Read {
    Whole(Bytes),
    TooLarge(Body),
}

/// The body, read whole when it's at most `limit` bytes. A body that says it's larger isn't read
/// at all. One whose size isn't known, as an upload's often isn't, is read until it passes
/// `limit`; then what was read is put back in front of the rest, so the handler still gets every
/// byte and trailer, and no more than `limit` is ever held.
async fn read_up_to(mut body: Body, limit: usize) -> laravel::Result<Read> {
    match body.size_hint().exact().map(usize::try_from) {
        Some(Ok(size)) if size <= limit => return Ok(Read::Whole(to_bytes(body, limit).await?)),
        Some(_) => return Ok(Read::TooLarge(body)),
        None => {}
    }
    let mut read = VecDeque::new();
    let mut size = 0;
    loop {
        let frame = std::future::poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await;
        let Some(frame) = frame else {
            let mut bytes = Vec::with_capacity(size);
            for frame in read {
                if let Ok(data) = Frame::<Bytes>::into_data(frame) {
                    bytes.extend_from_slice(&data);
                }
            }
            return Ok(Read::Whole(bytes.into()));
        };
        let frame = frame?;
        // Trailers can't be kept in a body made from bytes, so a body that sends them is passed
        // on as it came.
        let is_data = frame.is_data();
        size += frame.data_ref().map_or(0, Bytes::len);
        read.push_back(frame);
        if !is_data || size > limit {
            return Ok(Read::TooLarge(Body::new(Replay { read, rest: body })));
        }
    }
}

/// A body whose first frames were already read: those, and then the rest.
struct Replay {
    read: VecDeque<Frame<Bytes>>,
    rest: Body,
}

impl HttpBody for Replay {
    type Data = Bytes;
    type Error = laravel::axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        if let Some(frame) = self.read.pop_front() {
            return Poll::Ready(Some(Ok(frame)));
        }
        Pin::new(&mut self.rest).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.read.is_empty() && self.rest.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        let read: usize = self
            .read
            .iter()
            .filter_map(Frame::data_ref)
            .map(Bytes::len)
            .sum();
        let read = u64::try_from(read).unwrap_or(u64::MAX);
        let rest = self.rest.size_hint();
        let mut hint = SizeHint::new();
        hint.set_lower(rest.lower().saturating_add(read));
        if let Some(upper) = rest.upper() {
            hint.set_upper(upper.saturating_add(read));
        }
        hint
    }
}

/// Whether the body's size is known, so reading it can't wait forever, and at most `MAX_BODY`.
fn fits(body: &impl HttpBody) -> bool {
    body.size_hint()
        .exact()
        .and_then(|size| usize::try_from(size).ok())
        .is_some_and(|size| size <= MAX_BODY)
}

/// Whether the response is JSON, or empty, and of a known size up to `MAX_BODY`.
fn is_recordable(response: &Response) -> bool {
    fits(response.body())
        && (response.body().size_hint().exact() == Some(0) || is_json(response.headers()))
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use super::*;

    /// A body sent in pieces, whose size isn't known up front.
    fn streamed(pieces: &[&'static str]) -> Body {
        let pieces: Vec<_> = pieces
            .iter()
            .map(|piece| Ok::<_, Infallible>(Bytes::from(*piece)))
            .collect();
        Body::from_stream(laravel::stream::iter(pieces))
    }

    #[laravel::test]
    async fn reads_a_body_up_to_the_limit_whole() {
        let Read::Whole(bytes) = read_up_to(streamed(&["ab", "cd"]), 4).await.unwrap() else {
            panic!("a body of 4 bytes fits a limit of 4");
        };
        assert_eq!(&bytes[..], b"abcd");
        let Read::Whole(bytes) = read_up_to(Body::from("abcd"), 4).await.unwrap() else {
            panic!("a body of 4 bytes fits a limit of 4");
        };
        assert_eq!(&bytes[..], b"abcd");
    }

    /// No more than the limit is held, and the handler still gets every byte, in order.
    #[laravel::test]
    async fn puts_back_what_it_read_of_a_body_over_the_limit() {
        let Read::TooLarge(body) = read_up_to(streamed(&["ab", "cd", "ef", "g"]), 3)
            .await
            .unwrap()
        else {
            panic!("a body of 7 bytes is over a limit of 3");
        };
        assert_eq!(&to_bytes(body, usize::MAX).await.unwrap()[..], b"abcdefg");

        // A body that says it's over the limit isn't read at all.
        let Read::TooLarge(body) = read_up_to(Body::from("abcdefg"), 3).await.unwrap() else {
            panic!("a body of 7 bytes is over a limit of 3");
        };
        assert_eq!(body.size_hint().exact(), Some(7));
        assert_eq!(&to_bytes(body, usize::MAX).await.unwrap()[..], b"abcdefg");
    }
}
