//! Records the demo's 10 endpoints and builds the docs page from them, at
//! `crates/laravel-testimony/target/docs/index.html`.

mod common;

use common::recording_to;
use laravel::testing::prelude::*;
use serde_json::json;
use testimony::{Examples, PageOptions};

#[laravel::test]
async fn builds_the_docs_page_for_ten_endpoints() {
    let directory = tempfile::tempdir().unwrap();
    let app = recording_to(directory.path());

    app.get("/api/books?page=1").await.assert_ok();
    app.get("/api/books/7").await.assert_ok();
    app.get("/api/books/404")
        .header("accept", "application/json")
        .await
        .assert_status(404);
    app.post("/api/books")
        .header("accept", "application/json")
        .json(json!({ "title": "Emma" }))
        .await
        .assert_created();
    app.post("/api/books")
        .header("accept", "application/json")
        .json(json!({}))
        .await
        .assert_status(422);
    app.put("/api/books/7")
        .json(json!({ "title": "Dune Messiah" }))
        .await
        .assert_ok();
    app.delete("/api/books/7").await.assert_no_content();
    app.post("/api/authors")
        .json(json!({ "name": "Ada" }))
        .await
        .assert_created();
    app.get("/api/authors/3").await.assert_ok();
    app.post("/api/login")
        .json(json!({ "email": "reader@example.com", "password": "correct horse" }))
        .await
        .assert_ok();
    app.post("/api/reset-password/a1b2c3d4").await.assert_ok();
    app.get("/api/me")
        .header("authorization", "Bearer 1|plain-text-token")
        .await
        .assert_ok();
    app.get("/api/me").await.assert_status(401);

    let examples = Examples::load(directory.path()).unwrap();
    assert_eq!(examples.endpoints.len(), 10);

    let page = testimony::render(
        &examples,
        &PageOptions {
            title: "Bookshelf API".to_owned(),
            base_url: "https://bookshelf.test".to_owned(),
        },
    );
    for expected in [
        "<title>Bookshelf API</title>",
        "Show book",
        "404 Not Found",
        "422 Unprocessable Content",
        "204 No Content",
        "curl -X POST &#39;https://bookshelf.test/api/books&#39;",
        "Http::withToken(&#39;YOUR_TOKEN&#39;)",
        "/api/reset-password/{token}",
    ] {
        assert!(
            page.contains(expected),
            "the page should contain {expected}"
        );
    }
    for secret in ["correct horse", "plain-text-token", "a1b2c3d4", "SECRET"] {
        assert!(!page.contains(secret), "{secret} reached the page");
    }

    let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/docs");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("index.html"), page).unwrap();
}
