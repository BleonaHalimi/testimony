//! Builds recordings for the core's tests, without any framework.
#![allow(dead_code)]

use serde_json::{Value, json};
use testimony::{RecordedRequest, RecordedResponse, Recording};

/// A `GET` that answered `200` with `body`. Change fields to build other recordings.
pub fn get(uri: &str, path: &str, body: Value) -> Recording {
    Recording {
        method: "GET".to_owned(),
        uri: uri.to_owned(),
        handler: "app::handlers::show".to_owned(),
        request: RecordedRequest {
            path: path.to_owned(),
            query: None,
            headers: vec![("accept".to_owned(), "application/json".to_owned())],
            body: None,
            body_format: Default::default(),
        },
        response: RecordedResponse {
            status: 200,
            headers: vec![("content-type".to_owned(), "application/json".to_owned())],
            body,
        },
    }
}

pub fn book(id: u64) -> Recording {
    get(
        "/api/books/{book}",
        &format!("/api/books/{id}"),
        json!({ "id": id, "title": "Dune" }),
    )
}

pub fn with_status(mut recording: Recording, status: u16) -> Recording {
    recording.response.status = status;
    recording
}

pub fn with_method(mut recording: Recording, method: &str) -> Recording {
    recording.method = method.to_owned();
    recording
}

pub fn header(recording: &Recording, name: &str) -> Option<String> {
    recording
        .response
        .headers
        .iter()
        .find(|(header, _)| header.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
}
