//! Reading OpenAPI documents of every common shape, and merging them with the recordings.

mod common;

use common::{book, with_method};
use serde_json::json;
use testimony::{Examples, Spec};

fn spec(document: serde_json::Value) -> Spec {
    Spec::from_json(&document.to_string()).unwrap()
}

fn routes(spec: &Spec) -> Vec<String> {
    spec.operations
        .iter()
        .map(|operation| format!("{} {}", operation.method, operation.path))
        .collect()
}

#[test]
fn openapi_3_0_and_3_1() {
    for version in ["3.0.3", "3.1.0", "3.1.1"] {
        let spec = spec(json!({
            "openapi": version,
            "info": { "title": "Books", "version": "1" },
            "paths": { "/books/{id}": { "get": { "summary": "Show a book" } } },
        }));
        assert_eq!(routes(&spec), ["GET /books/{id}"], "{version}");
    }
}

#[test]
fn every_method_in_a_stable_order() {
    let spec = spec(json!({
        "paths": {
            "/b": { "trace": {}, "head": {}, "options": {}, "patch": {}, "delete": {}, "post": {}, "put": {}, "get": {} },
            "/a": { "get": {}, "parameters": [], "summary": "Not an operation", "x-internal": {} },
        },
    }));
    assert_eq!(
        routes(&spec),
        [
            "GET /a",
            "GET /b",
            "PUT /b",
            "POST /b",
            "DELETE /b",
            "OPTIONS /b",
            "HEAD /b",
            "PATCH /b",
            "TRACE /b",
        ]
    );
}

#[test]
fn the_first_servers_path_is_joined() {
    let paths = |servers: serde_json::Value| {
        routes(&spec(json!({
            "servers": servers,
            "paths": { "/books": { "get": {} }, "/api/me": { "get": {} }, "health": { "get": {} } },
        })))
    };
    assert_eq!(
        paths(
            json!([{ "url": "https://example.com/api" }, { "url": "https://staging.example.com/v2" }])
        ),
        ["GET /api/books", "GET /api/health", "GET /api/me"]
    );
    assert_eq!(
        paths(json!([{ "url": "https://example.com" }])),
        ["GET /api/me", "GET /books", "GET /health"]
    );
    assert_eq!(
        paths(json!([])),
        ["GET /api/me", "GET /books", "GET /health"]
    );
    assert_eq!(
        paths(json!([{ "url": "/" }])),
        ["GET /api/me", "GET /books", "GET /health"]
    );
}

#[test]
fn missing_and_empty_text_falls_back_to_none() {
    let spec = spec(json!({
        "paths": { "/books": {
            "get": { "summary": "  ", "description": "" },
            "post": { "summary": 7, "operationId": "storeBook" },
        } },
    }));
    let get = &spec.operations[0];
    assert_eq!(
        (get.summary.as_deref(), get.description.as_deref()),
        (None, None)
    );
    let post = &spec.operations[1];
    assert_eq!(post.summary, None);
    assert_eq!(post.operation_id.as_deref(), Some("storeBook"));
}

#[test]
fn refs_and_schemas_dont_get_in_the_way() {
    let spec = spec(json!({
        "openapi": "3.1.0",
        "paths": {
            "/books/{id}": {
                "$ref": "#/components/pathItems/Book",
                "get": {
                    "parameters": [{ "$ref": "#/components/parameters/Id" }],
                    "responses": { "200": { "$ref": "#/components/responses/Book" } },
                },
            },
            "/authors": { "$ref": "#/components/pathItems/Authors" },
        },
        "components": { "schemas": { "Book": { "type": "object" } } },
    }));
    // A path item that is only a `$ref` isn't followed: its operations aren't listed.
    assert_eq!(routes(&spec), ["GET /books/{id}"]);
}

#[test]
fn an_empty_document_has_no_operations() {
    assert!(spec(json!({ "paths": {} })).operations.is_empty());
}

#[test]
fn clear_errors_for_what_isnt_openapi_3_json() {
    let error = |text: &str| Spec::from_json(text).unwrap_err();
    assert!(error("{}").contains("no `paths` object"), "{}", error("{}"));
    assert!(error(r#"{"paths": []}"#).contains("no `paths` object"));
    assert!(error("{ broken").contains("line 1"));

    let yaml = "openapi: 3.1.0\npaths:\n  /books:\n    get: {}\n";
    assert!(error(yaml).contains("YAML"), "{}", error(yaml));

    let swagger = r#"{"swagger": "2.0", "basePath": "/api", "paths": {}}"#;
    assert!(error(swagger).contains("Swagger 2.0"), "{}", error(swagger));
}

#[test]
fn a_file_that_cant_be_read_names_the_file() {
    let error = Spec::load(std::path::Path::new("no/such/openapi.json"))
        .unwrap_err()
        .to_string();
    assert!(error.contains("openapi.json"), "{error}");
}

#[test]
fn merged_with_recordings() {
    let spec = spec(json!({
        "servers": [{ "url": "https://bookshelf.test/api" }],
        "paths": {
            "/books/{id}": {
                "get": { "summary": "Show a book", "description": "One book, by its ID." },
                "delete": { "operationId": "destroyBook", "summary": "Delete a book" },
            },
            "/books": { "get": { "summary": "List books", "parameters": [{ "name": "page", "in": "query" }] } },
        },
    }));
    let mut list = book(7);
    list.uri = "/api/books".to_owned();
    list.request.path = "/api/books".to_owned();
    list.request.query = Some("page=2".to_owned());
    let examples =
        Examples::from_recordings(&[book(7), list, with_method(book(7), "PUT")]).with_spec(&spec);

    let summary: Vec<(String, Option<String>, usize)> = examples
        .endpoints
        .iter()
        .map(|endpoint| {
            (
                format!("{} {}", endpoint.method, endpoint.uri),
                endpoint.summary.clone(),
                endpoint.examples.len(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                "GET /api/books".to_owned(),
                Some("List books".to_owned()),
                1
            ),
            (
                "GET /api/books/{book}".to_owned(),
                Some("Show a book".to_owned()),
                1
            ),
            // Only the recordings know this one; it stays, with no summary.
            ("PUT /api/books/{book}".to_owned(), None, 1),
            // Only the document knows this one; it keeps the document's parameter name.
            (
                "DELETE /api/books/{id}".to_owned(),
                Some("Delete a book".to_owned()),
                0
            ),
        ]
    );
    let untested = &examples.endpoints[3];
    assert_eq!(untested.handler, "destroyBook");
    let show = &examples.endpoints[1];
    assert_eq!(show.description.as_deref(), Some("One book, by its ID."));
}

/// Two paths that are the same route after joining: the first one, by path, wins. Here that's
/// `/books/{book}`, joined as `/api/books/{book}`, which sorts before `/api/books/{id}`.
#[test]
fn duplicate_operations_keep_the_first() {
    let spec = spec(json!({
        "servers": [{ "url": "/api" }],
        "paths": {
            "/books/{book}": { "get": { "summary": "First" } },
            "/api/books/{id}": { "get": { "summary": "Second" } },
        },
    }));
    let examples = Examples::from_recordings(&[book(7)]).with_spec(&spec);
    assert_eq!(examples.endpoints.len(), 1);
    assert_eq!(examples.endpoints[0].summary.as_deref(), Some("First"));

    let untested = Examples::from_recordings(&[]).with_spec(&spec);
    assert_eq!(untested.endpoints.len(), 1);
}
