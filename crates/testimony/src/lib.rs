//! The core of Testimony: the recording format, reading request bodies, hiding secrets, turning
//! recordings into stable examples, merging in an OpenAPI document, the docs page built from
//! them, and what changed between two versions. It doesn't depend on any framework; `laravel-testimony` records a
//! Laravel Rust app.

pub mod body;
pub mod compare;
mod examples;
pub mod normalize;
pub mod openapi;
pub mod page;
mod recording;
pub mod redact;
pub mod samples;

pub use compare::{Change, compare};
pub use examples::{Endpoint, Examples, Fields, LoadError};
pub use openapi::{Spec, SpecError};
pub use page::{PageOptions, render};
pub use recording::{BodyFormat, RecordedRequest, RecordedResponse, Recording};
