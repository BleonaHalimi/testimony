//! The core of Testimony: the recording format, hiding secrets, turning recordings into stable
//! examples, merging in an OpenAPI document, and the docs page built from them. It doesn't
//! depend on any framework; `laravel-testimony` records a Laravel Rust app.

mod examples;
pub mod normalize;
pub mod openapi;
pub mod page;
mod recording;
pub mod redact;
pub mod samples;

pub use examples::{Endpoint, Examples, LoadError};
pub use openapi::{Spec, SpecError};
pub use page::{PageOptions, render};
pub use recording::{RecordedRequest, RecordedResponse, Recording};
