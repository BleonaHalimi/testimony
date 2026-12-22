//! Running the same tests twice must give identical docs, even though IDs keep counting, UUIDs
//! are random, dates move on and tests run in any order.

mod common;

use std::path::Path;

use common::{recording_to, recordings};
use laravel::testing::prelude::*;
use serde_json::json;
use testimony::Examples;

/// The demo's whole suite, in the given order.
async fn run(directory: &Path, reversed: bool) {
    let app = recording_to(directory);
    let mut steps = vec![0, 1, 2, 3];
    if reversed {
        steps.reverse();
    }
    for step in steps {
        match step {
            0 => {
                app.post("/api/authors")
                    .json(json!({ "name": "Ada" }))
                    .await
                    .assert_created();
            }
            1 => {
                app.get("/api/books/7").await.assert_ok();
            }
            2 => {
                app.get("/api/books/404")
                    .header("accept", "application/json")
                    .await
                    .assert_status(404);
            }
            _ => {
                app.post("/api/books")
                    .json(json!({ "title": "Emma" }))
                    .await
                    .assert_created();
            }
        }
    }
}

#[laravel::test]
async fn two_runs_in_a_row_give_identical_docs() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    run(first.path(), false).await;
    std::thread::sleep(std::time::Duration::from_millis(5));
    run(second.path(), true).await;

    // The raw recordings really do differ, or this test would prove nothing.
    let author = |directory: &Path| {
        recordings(directory)
            .into_iter()
            .find(|recording| recording.uri == "/api/authors")
            .unwrap()
            .response
            .body
    };
    let (first_author, second_author) = (author(first.path()), author(second.path()));
    assert_ne!(first_author["id"], second_author["id"]);
    assert_ne!(first_author["uuid"], second_author["uuid"]);
    assert_ne!(first_author["created_at"], second_author["created_at"]);

    let first_docs = Examples::load(first.path()).unwrap().to_json();
    let second_docs = Examples::load(second.path()).unwrap().to_json();
    assert_eq!(first_docs, second_docs);

    // And the stable docs still read like a real API.
    let examples = Examples::load(first.path()).unwrap();
    let authors = examples
        .endpoints
        .iter()
        .find(|endpoint| endpoint.uri == "/api/authors")
        .unwrap();
    let example = &authors.examples[0];
    assert_eq!(
        example.response.body,
        json!({
            "id": 1,
            "uuid": "00000000-0000-4000-8000-000000000001",
            "name": "Ada",
            "created_at": "2026-01-01T12:00:00.000000000Z",
            "books": [{ "id": 2, "author_id": 1 }],
        })
    );
    assert!(
        example
            .response
            .headers
            .contains(&("location".to_owned(), "/api/authors/1".to_owned()))
    );
    let books = examples
        .endpoints
        .iter()
        .find(|endpoint| endpoint.uri == "/api/books/{book}")
        .unwrap();
    let statuses: Vec<u16> = books
        .examples
        .iter()
        .map(|example| example.response.status)
        .collect();
    assert_eq!(statuses, [200, 404]);
}
