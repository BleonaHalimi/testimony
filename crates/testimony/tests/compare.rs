//! Every kind of change `check` reports, each on its own and all at once.

mod common;

use common::{book, with_method, with_status};
use serde_json::json;
use testimony::{BodyFormat, Endpoint, Examples, Recording, compare};

fn examples(recordings: &[Recording]) -> Examples {
    Examples::from_recordings(recordings)
}

/// The messages for the change from `old` to the same recordings after `change`.
fn after(old: &[Recording], change: impl FnOnce(&mut Vec<Recording>)) -> Vec<String> {
    let mut new = old.to_vec();
    change(&mut new);
    compare(&examples(old), &examples(&new))
        .iter()
        .map(ToString::to_string)
        .collect()
}

fn one(change: impl FnOnce(&mut Recording)) -> Vec<String> {
    after(&[book(7)], |recordings| change(&mut recordings[0]))
}

const AT: &str = "GET /api/books/{book} (200): ";

#[test]
fn nothing_changed() {
    assert!(one(|_| {}).is_empty());
    // A rerun of the same tests has new IDs, and that isn't a change.
    assert!(after(&[book(7)], |recordings| recordings[0] = book(8)).is_empty());
}

#[test]
fn endpoints_and_methods() {
    assert_eq!(
        after(&[book(7)], |recordings| recordings
            .push(with_method(book(7), "PUT"))),
        ["PUT /api/books/{book}: new endpoint"]
    );
    assert_eq!(
        after(&[book(7), with_method(book(7), "PUT")], |recordings| {
            recordings.pop();
        }),
        ["PUT /api/books/{book}: no longer in the docs"]
    );
    assert_eq!(
        after(&[book(7)], |recordings| recordings[0].uri =
            "/api/novels/{book}".to_owned()),
        [
            "GET /api/books/{book}: no longer in the docs",
            "GET /api/novels/{book}: new endpoint",
        ]
    );
}

#[test]
fn status_codes() {
    assert_eq!(
        after(&[book(7)], |recordings| recordings
            .push(with_status(book(7), 404))),
        ["GET /api/books/{book} (404): new example"]
    );
    assert_eq!(
        after(&[book(7), with_status(book(7), 404)], |recordings| {
            recordings.pop();
        }),
        ["GET /api/books/{book} (404): this response is no longer recorded"]
    );
}

#[test]
fn response_fields() {
    assert_eq!(
        one(|recording| recording.response.body["year"] = json!(1965)),
        [format!("{AT}the response has a new field `year`")]
    );
    assert_eq!(
        one(|recording| {
            recording
                .response
                .body
                .as_object_mut()
                .unwrap()
                .remove("title");
        }),
        [format!("{AT}the response field `title` is gone")]
    );
    assert_eq!(
        one(|recording| {
            let body = recording.response.body.as_object_mut().unwrap();
            let title = body.remove("title").unwrap();
            body.insert("name".to_owned(), title);
        }),
        [format!(
            "{AT}the response field `title` was renamed to `name`"
        )]
    );
    assert_eq!(
        one(|recording| recording.response.body["title"] = json!("Emma")),
        [format!(
            "{AT}the response field `title` has a different value"
        )]
    );
    assert_eq!(
        one(|recording| recording.response.body["title"] = json!({ "en": "Dune" })),
        [format!(
            "{AT}the response field `title` has a different value"
        )]
    );
    assert_eq!(
        one(|recording| recording.response.body = json!([1])),
        [format!("{AT}the response body changed")]
    );
}

#[test]
fn nested_fields_and_arrays() {
    let mut list = book(7);
    list.response.body = json!({ "data": [{ "id": 7, "tags": ["a"] }] });
    assert_eq!(
        after(&[list], |recordings| {
            recordings[0].response.body =
                json!({ "data": [{ "id": 7, "tags": ["a", "b"] }, { "id": 8 }] });
        }),
        [
            format!("{AT}the response has a new field `data[0].tags[1]`"),
            format!("{AT}the response has a new field `data[1]`"),
        ]
    );
}

#[test]
fn response_headers() {
    assert_eq!(
        one(|recording| recording
            .response
            .headers
            .push(("cache-control".to_owned(), "no-cache".to_owned()))),
        [format!("{AT}the response has a new header `cache-control`")]
    );
    assert_eq!(
        one(|recording| recording.response.headers.clear()),
        [format!("{AT}the response header `content-type` is gone")]
    );
    assert_eq!(
        one(|recording| recording.response.headers[0].1 = "application/problem+json".to_owned()),
        [format!(
            "{AT}the response header `content-type` has a different value"
        )]
    );
    // Header names aren't case sensitive.
    assert!(
        one(|recording| recording.response.headers[0].0 = "Content-Type".to_owned()).is_empty()
    );
}

#[test]
fn the_request() {
    assert_eq!(
        one(|recording| recording.request.body = Some(json!({ "title": "Dune" }))),
        [format!("{AT}the request body changed")]
    );
    assert_eq!(
        one(|recording| recording.request.query = Some("page=2".to_owned())),
        [format!("{AT}the query string changed")]
    );
    assert_eq!(
        one(|recording| recording
            .request
            .headers
            .push(("accept-language".to_owned(), "de".to_owned()))),
        [format!(
            "{AT}the request has a new header `accept-language`"
        )]
    );
    assert_eq!(
        one(|recording| recording.request.headers[0].1 = "text/html".to_owned()),
        [format!(
            "{AT}the request header `accept` has a different value"
        )]
    );
    assert_eq!(
        one(|recording| recording.request.path = "/api/books/dune".to_owned()),
        [format!("{AT}the request path changed")]
    );

    let mut post = with_method(book(7), "POST");
    post.request.body = Some(json!({ "title": "Dune" }));
    assert_eq!(
        after(&[post], |recordings| {
            recordings[0].request.body = Some(json!({ "name": "Dune" }));
        }),
        ["POST /api/books/{book} (200): the request field `title` was renamed to `name`"]
    );
}

#[test]
fn the_way_the_request_body_is_sent() {
    let mut post = with_method(book(7), "POST");
    post.request.body = Some(json!({ "title": "Dune" }));
    assert_eq!(
        after(&[post], |recordings| {
            recordings[0].request.body_format = BodyFormat::Form;
        }),
        [
            "POST /api/books/{book} (200): the request body is sent as a form where it was sent as JSON"
        ]
    );
}

#[test]
fn summary_description_group_and_handler() {
    let old = examples(&[book(7)]);
    let changed = |change: fn(&mut Endpoint)| {
        let mut new = old.clone();
        change(&mut new.endpoints[0]);
        compare(&old, &new)
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    let expected = ["GET /api/books/{book}: its summary, description, group or handler changed"];
    assert_eq!(
        changed(|endpoint| endpoint.summary = Some("Show a book".to_owned())),
        expected
    );
    assert_eq!(
        changed(|endpoint| endpoint.description = Some("By ID.".to_owned())),
        expected
    );
    assert_eq!(
        changed(|endpoint| endpoint.handler = "app::other".to_owned()),
        expected
    );
    assert_eq!(
        changed(|endpoint| endpoint.group = Some("Library".to_owned())),
        expected
    );
}

/// A check lists every change, not only the first.
#[test]
fn every_change_is_reported() {
    let old = [
        book(7),
        with_status(book(7), 404),
        with_method(book(7), "DELETE"),
    ];
    let changes = after(&old, |recordings| {
        recordings[0].response.body["year"] = json!(1965);
        recordings[0].response.body["title"] = json!("Emma");
        recordings[0].request.query = Some("include=author".to_owned());
        recordings.remove(1);
        recordings.push(with_method(book(7), "PATCH"));
    });
    assert_eq!(
        changes,
        [
            "GET /api/books/{book} (200): the query string changed",
            "GET /api/books/{book} (200): the response field `title` has a different value",
            "GET /api/books/{book} (200): the response has a new field `year`",
            "GET /api/books/{book} (404): this response is no longer recorded",
            "PATCH /api/books/{book}: new endpoint",
        ]
    );
}
