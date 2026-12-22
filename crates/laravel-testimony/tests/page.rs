//! Records the demo's 10 endpoints and builds the docs page from them and the demo's
//! `openapi.json`, which lists two more endpoints no test calls. The page is written to
//! `crates/laravel-testimony/target/docs/index.html`.

mod common;

use common::recording_to;
use laravel::testing::prelude::*;
use serde_json::json;
use testimony::{Examples, PageOptions, Spec};

#[laravel::test]
async fn builds_the_docs_page_for_ten_endpoints_and_two_untested_ones() {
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

    let spec =
        Spec::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/openapi.json"))
            .unwrap();
    let examples = examples.with_spec(&spec);
    assert_eq!(
        examples.endpoints.len(),
        12,
        "the spec's `{{id}}` routes should match the recorded `{{book}}` and `{{author}}` ones"
    );
    let untested: Vec<String> = examples
        .endpoints
        .iter()
        .filter(|endpoint| endpoint.examples.is_empty())
        .map(|endpoint| format!("{} {}", endpoint.method, endpoint.uri))
        .collect();
    assert_eq!(untested, ["GET /api/authors", "DELETE /api/authors/{id}"]);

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
        "Sign in",
        "Trades an email and password",
        "List authors",
        "Delete author",
        "12 endpoints. 10 are shown",
    ] {
        assert!(
            page.contains(expected),
            "the page should contain {expected}"
        );
    }
    assert_eq!(page.matches("No example yet.").count(), 2);
    for secret in ["correct horse", "plain-text-token", "a1b2c3d4", "SECRET"] {
        assert!(!page.contains(secret), "{secret} reached the page");
    }

    let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/docs");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("index.html"), page).unwrap();
}
