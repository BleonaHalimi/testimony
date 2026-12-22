//! Recording must not change what the app does. Each request here is sent with recording on and
//! off, and the client must get the same answer both times.

mod common;

use std::collections::HashSet;

use common::{files, not_recording, recording_to, recordings};
use laravel::testing::TestRequest;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// What a client sees of a response, without the headers that change on every request.
fn seen(response: &laravel::testing::TestResponse) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let mut headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .filter(|(name, _)| !matches!(name.as_str(), "date" | "x-request-id"))
        .map(|(name, value)| {
            (
                name.as_str().to_owned(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect();
    headers.sort();
    (
        response.status().as_u16(),
        headers,
        response.bytes().to_vec(),
    )
}

/// Send the same request with recording on and off, and check the client can't tell.
async fn same_with_and_without(send: impl Fn(&Application) -> TestRequest) -> Vec<String> {
    let directory = tempfile::tempdir().unwrap();
    let recorded = send(&recording_to(directory.path())).await;
    let plain = send(&not_recording()).await;
    assert_eq!(
        seen(&recorded),
        seen(&plain),
        "recording changed the response"
    );
    files(directory.path())
}

#[laravel::test]
async fn an_invalid_json_body_reaches_a_route_that_ignores_it() {
    let saved = same_with_and_without(|app| {
        app.post("/api/ping")
            .header("content-type", "application/json")
            .body("{not json")
    })
    .await;
    // The exchange is still recorded, with no request body.
    assert_eq!(saved.len(), 1);
    let recording: testimony::Recording = serde_json::from_str(&saved[0]).unwrap();
    assert_eq!(recording.response.status, 200);
    assert_eq!(recording.request.body, None);
}

#[laravel::test]
async fn an_invalid_json_body_gets_the_handlers_own_error() {
    let directory = tempfile::tempdir().unwrap();
    let send = |app: &Application| {
        app.post("/api/books")
            .header("content-type", "application/json")
            .header("accept", "application/json")
            .body(r#"{"title": "Emma""#)
    };
    let recorded = send(&recording_to(directory.path())).await;
    let plain = send(&not_recording()).await;
    assert_eq!(recorded.status(), plain.status());
    assert_eq!(recorded.status().as_u16(), 400);
    assert_eq!(recorded.json(), plain.json());
}

#[laravel::test]
async fn the_handler_gets_the_exact_bytes() {
    let big = format!(r#"{{"items": [{}]}}"#, vec!["\"x\""; 100_000].join(","));
    for body in [
        String::new(),
        "  {\n\t\"title\" :  \"Emma\"  }\n\n".to_owned(),
        r#"{"title": "Ëmma — 日本語 🎉", "escaped": "\u00e9\n"}"#.to_owned(),
        r#"{"a": {"b": {"c": [1, {"d": null}]}}}"#.to_owned(),
        "[1, 2, 3]".to_owned(),
        big,
    ] {
        let directory = tempfile::tempdir().unwrap();
        let response = recording_to(directory.path())
            .post("/api/echo")
            .header("content-type", "application/json")
            .body(body.clone())
            .await;
        response.assert_ok();
        assert_eq!(response.json()["received"], Value::String(body.clone()));
        assert_eq!(response.json()["length"], body.len());

        // A body that is JSON is recorded as that JSON.
        let saved = recordings(directory.path());
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].request.body, serde_json::from_str(&body).ok());
    }
}

#[laravel::test]
async fn responses_are_the_same_recorded_or_not() {
    same_with_and_without(|app| app.get("/api/books/7")).await;
    same_with_and_without(|app| app.get("/api/books?page=2&sort=title")).await;
    same_with_and_without(|app| {
        app.get("/api/books/404")
            .header("accept", "application/json")
    })
    .await;
    same_with_and_without(|app| app.post("/api/books").json(json!({ "title": "Emma" }))).await;
    same_with_and_without(|app| app.post("/api/books").json(json!({ "author": "Austen" }))).await;
    same_with_and_without(|app| app.put("/api/books/7").json(json!({ "title": "Emma" }))).await;
    same_with_and_without(|app| app.delete("/api/books/7")).await;
    same_with_and_without(|app| app.get("/api/moved")).await;
    same_with_and_without(|app| app.get("/api/broken")).await;
    same_with_and_without(|app| app.get("/api/plain")).await;
    same_with_and_without(|app| app.get("/api/streamed")).await;
    same_with_and_without(|app| {
        app.post("/api/login")
            .json(json!({ "email": "reader@example.com", "password": "x" }))
    })
    .await;
}

#[laravel::test]
async fn records_every_status_it_answers_with() {
    let directory = tempfile::tempdir().unwrap();
    let app = recording_to(directory.path());
    app.get("/api/books/7").await.assert_ok();
    app.post("/api/books")
        .json(json!({ "title": "Emma" }))
        .await
        .assert_created();
    app.delete("/api/books/7").await.assert_no_content();
    app.post("/api/books")
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body("{")
        .await
        .assert_status(400);
    app.get("/api/books/404")
        .header("accept", "application/json")
        .await
        .assert_status(404);
    app.post("/api/books")
        .json(json!({}))
        .await
        .assert_status(422);
    app.get("/api/broken").await.assert_status(500);
    app.get("/api/moved").await.assert_status(302);

    let mut statuses: Vec<u16> = recordings(directory.path())
        .iter()
        .map(|recording| recording.response.status)
        .collect();
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 201, 204, 302, 400, 404, 422, 500]);
}

#[laravel::test]
async fn concurrent_requests_each_get_a_whole_file() {
    let directory = tempfile::tempdir().unwrap();
    let app = recording_to(directory.path());
    let requests = (0..200).map(|index| {
        app.post("/api/echo")
            .json(json!({ "index": index, "padding": "x".repeat(4096) }))
            .into_future()
    });
    for response in futures_util::future::join_all(requests).await {
        response.assert_ok();
    }

    // Every file is a whole recording, none was overwritten, and none is left half-written.
    let entries: Vec<_> = std::fs::read_dir(directory.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert!(
        entries.iter().all(|path| path
            .extension()
            .is_some_and(|extension| extension == "json")),
        "{entries:?}"
    );
    let indexes: HashSet<u64> = recordings(directory.path())
        .iter()
        .map(|recording| {
            recording.request.body.as_ref().unwrap()["index"]
                .as_u64()
                .unwrap()
        })
        .collect();
    assert_eq!(indexes.len(), 200);
}

#[laravel::test]
async fn records_into_a_directory_that_doesnt_exist_yet() {
    let directory = tempfile::tempdir().unwrap();
    let nested = directory.path().join("a/b/c");
    recording_to(&nested).get("/api/books/7").await.assert_ok();
    assert_eq!(recordings(&nested).len(), 1);
}
