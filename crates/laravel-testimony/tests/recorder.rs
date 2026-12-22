mod common;

use common::{demo, recording_to, recordings};
use laravel::testing::prelude::*;
use serde_json::json;

/// Reads its settings from the real environment, as an app's own tests do, so
/// `TESTIMONY_RECORD=1 cargo test` records it.
#[laravel::test]
async fn shows_a_book() {
    demo()
        .create()
        .get("/api/books/7")
        .await
        .assert_ok()
        .assert_json(json!({ "title": "Dune" }));
}

#[laravel::test]
async fn saves_a_json_response_with_its_route_pattern() {
    let directory = tempfile::tempdir().unwrap();
    let response = recording_to(directory.path())
        .get("/api/books/7?page=2")
        .await;

    // The client still gets the whole response.
    response.assert_ok();
    let book = json!({ "id": 7, "title": "Dune", "author": "Frank Herbert" });
    assert_eq!(response.json(), book);

    let saved = recordings(directory.path());
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].method, "GET");
    assert_eq!(saved[0].uri, "/api/books/{book}");
    assert!(
        saved[0].handler.ends_with("show_book"),
        "{}",
        saved[0].handler
    );
    assert_eq!(saved[0].request.path, "/api/books/7");
    assert_eq!(saved[0].request.query.as_deref(), Some("page=2"));
    assert_eq!(saved[0].response.status, 200);
    assert_eq!(saved[0].response.body, book);
}

#[laravel::test]
async fn saves_the_request_body_and_still_passes_it_on() {
    let directory = tempfile::tempdir().unwrap();
    let response = recording_to(directory.path())
        .post("/api/books")
        .json(json!({ "title": "Emma" }))
        .await;

    // The handler read the body after the recorder did.
    response.assert_created();
    assert_eq!(response.json(), json!({ "id": 8, "title": "Emma" }));

    let saved = recordings(directory.path());
    assert_eq!(saved[0].request.body, Some(json!({ "title": "Emma" })));
}

#[laravel::test]
async fn saves_rendered_errors() {
    let directory = tempfile::tempdir().unwrap();
    let response = recording_to(directory.path())
        .get("/api/books/404")
        .header("accept", "application/json")
        .await;
    response.assert_status(404);

    let saved = recordings(directory.path());
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].response.status, 404);
    assert_eq!(saved[0].response.body, response.json());
    assert!(saved[0].response.body.is_object());
}

#[laravel::test]
async fn gives_every_recording_its_own_file() {
    let directory = tempfile::tempdir().unwrap();
    let app = recording_to(directory.path());
    for _ in 0..20 {
        app.post("/api/books")
            .json(json!({ "title": "Emma" }))
            .await
            .assert_created();
    }
    assert_eq!(recordings(directory.path()).len(), 20);
}

#[laravel::test]
async fn skips_other_content_types() {
    let directory = tempfile::tempdir().unwrap();
    recording_to(directory.path())
        .get("/api/plain")
        .await
        .assert_ok();
    assert_eq!(recordings(directory.path()).len(), 0);
}

#[laravel::test]
async fn passes_streams_through_unrecorded() {
    let directory = tempfile::tempdir().unwrap();
    let response = recording_to(directory.path()).get("/api/streamed").await;
    assert_eq!(response.json(), json!([1, 2]));
    assert_eq!(recordings(directory.path()).len(), 0);
}

#[laravel::test]
async fn records_nothing_when_off() {
    let directory = tempfile::tempdir().unwrap();
    demo()
        .with_envs([
            ("TESTIMONY_RECORD", "false"),
            ("TESTIMONY_PATH", directory.path().to_str().unwrap()),
        ])
        .create()
        .get("/api/books/7")
        .await
        .assert_ok();
    assert_eq!(recordings(directory.path()).len(), 0);
}
