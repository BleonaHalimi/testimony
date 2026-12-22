use std::convert::Infallible;
use std::path::Path;

use laravel::axum::body::{Body, Bytes};
use laravel::foundation::ApplicationBuilder;
use laravel::http::{Json, Response, StatusCode};
use laravel::routing::Params;
use laravel::testing::prelude::*;
use laravel_testimony::{Recording, TestimonyServiceProvider};
use serde_json::{Value, json};

async fn show_book(Params(book): Params<u64>) -> laravel::Result<Json<Value>> {
    if book == 404 {
        laravel::abort!(404);
    }
    Ok(Json(json!({ "id": book, "title": "Dune" })))
}

async fn store_book() -> (StatusCode, Json<Value>) {
    (StatusCode::CREATED, Json(json!({ "id": 8 })))
}

async fn plain() -> &'static str {
    "not JSON"
}

/// JSON sent in pieces, whose length isn't known up front.
async fn streamed() -> Response {
    let pieces = ["[1,", "2]"].map(|piece| Ok::<_, Infallible>(Bytes::from(piece)));
    Response::new(Body::from_stream(laravel::stream::iter(pieces)))
        .with_header("content-type", "application/json")
}

fn demo() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(TestimonyServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.get("/books/{book}", show_book);
                route.post("/books", store_book);
                route.get("/plain", plain);
                route.get("/streamed", streamed);
            });
        })
}

fn recording_to(directory: &Path) -> Application {
    demo()
        .with_envs([
            ("TESTIMONY_RECORD", "1"),
            ("TESTIMONY_PATH", directory.to_str().unwrap()),
        ])
        .create()
}

fn recordings(directory: &Path) -> Vec<Recording> {
    std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| {
            serde_json::from_slice(&std::fs::read(entry.unwrap().path()).unwrap()).unwrap()
        })
        .collect()
}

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
    let response = recording_to(directory.path()).get("/api/books/7").await;

    // The client still gets the whole response.
    response.assert_ok();
    assert_eq!(response.json(), json!({ "id": 7, "title": "Dune" }));

    let saved = recordings(directory.path());
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].method, "GET");
    assert_eq!(saved[0].uri, "/api/books/{book}");
    assert!(
        saved[0].handler.ends_with("show_book"),
        "{}",
        saved[0].handler
    );
    assert_eq!(saved[0].status, 200);
    assert_eq!(saved[0].body, json!({ "id": 7, "title": "Dune" }));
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
    assert_eq!(saved[0].status, 404);
    assert_eq!(saved[0].body, response.json());
    assert!(saved[0].body.is_object());
}

#[laravel::test]
async fn gives_every_recording_its_own_file() {
    let directory = tempfile::tempdir().unwrap();
    let app = recording_to(directory.path());
    for _ in 0..20 {
        app.post("/api/books").await.assert_created();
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
