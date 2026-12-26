//! A tiny demo API, and helpers to record it.
#![allow(dead_code)]

use std::convert::Infallible;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use laravel::axum::body::{Body, Bytes};
use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::LimitBody;
use laravel::http::{Json, Response, StatusCode};
use laravel::routing::Params;
use laravel::testing::prelude::*;
use laravel_testimony::{Recording, TestimonyServiceProvider};
use serde_json::{Value, json};

async fn show_book(Params(book): Params<u64>) -> laravel::Result<Json<Value>> {
    if book == 404 {
        laravel::abort!(404);
    }
    Ok(Json(
        json!({ "id": book, "title": "Dune", "author": "Frank Herbert" }),
    ))
}

async fn index_books() -> Json<Value> {
    Json(json!({
        "data": [
            { "id": 7, "title": "Dune", "author_id": 3 },
            { "id": 9, "title": "Emma", "author_id": 4 },
        ],
        "meta": { "page": 1, "per_page": 2, "total": 2 },
    }))
}

async fn store_book(Json(input): Json<Value>) -> (StatusCode, Json<Value>) {
    if input["title"].is_null() {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "message": "The title field is required.",
                "errors": { "title": ["The title field is required."] },
            })),
        );
    }
    (
        StatusCode::CREATED,
        Json(json!({ "id": 8, "title": input["title"] })),
    )
}

async fn update_book(Params(book): Params<u64>, Json(input): Json<Value>) -> Json<Value> {
    Json(json!({ "id": book, "title": input["title"], "author": "Frank Herbert" }))
}

async fn destroy_book(Params(_book): Params<u64>) -> StatusCode {
    StatusCode::NO_CONTENT
}

/// Takes a book's cover as an upload. The framework reads the upload, so the handler only answers.
async fn store_cover(Params(book): Params<u64>) -> (StatusCode, Json<Value>) {
    (
        StatusCode::CREATED,
        Json(json!({ "id": book, "has_cover": true })),
    )
}

async fn show_author(Params(author): Params<u64>) -> Json<Value> {
    Json(json!({ "id": author, "name": "Ada", "books": [{ "id": 7, "title": "Dune" }] }))
}

/// The user a bearer token belongs to.
async fn show_me(request: laravel::http::Request) -> (StatusCode, Json<Value>) {
    match request.bearer_token() {
        Some(_) => (
            StatusCode::OK,
            Json(json!({ "id": 1, "email": "reader@example.com" })),
        ),
        None => (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "message": "Unauthenticated." })),
        ),
    }
}

/// Answers with secrets of every kind, and echoes the email it was sent.
async fn login(Json(input): Json<Value>) -> Response {
    Response::new(Json(json!({
        "access_token": "SECRET-RESPONSE-ACCESS",
        "refresh_token": "SECRET-RESPONSE-REFRESH",
        "user": { "id": 1, "email": input["email"], "password": "SECRET-RESPONSE-PASSWORD" },
        "debug": "Bearer SECRET-RESPONSE-BEARER",
    })))
    .with_header(
        "set-cookie",
        "laravel_session=SECRET-RESPONSE-COOKIE; HttpOnly",
    )
    .with_header("x-auth-token", "SECRET-RESPONSE-HEADER")
}

async fn reset_password(Params(token): Params<String>) -> Json<Value> {
    Json(json!({ "reset": token.len() }))
}

/// Creates an author with a new ID, UUID and date every time, as a real database would.
async fn store_author(Json(input): Json<Value>) -> Response {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(7, Ordering::Relaxed);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let nanos = now.subsec_nanos();
    Response::new((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "uuid": format!("{:08x}-0000-4000-8000-{:012x}", nanos, now.as_secs()),
            "name": input["name"],
            "created_at": format!("2026-12-22T09:{:02}:{:02}.{nanos:09}Z", now.as_secs() / 60 % 60, now.as_secs() % 60),
            "books": [{ "id": id + 1, "author_id": id }],
        })),
    ))
    .with_header("location", format!("/api/authors/{id}"))
}

/// Answers with the exact bytes it was sent, as a JSON string, so a test can see whether the
/// recorder changed the body on its way to the handler.
async fn echo(request: laravel::http::Request) -> laravel::Result<Json<Value>> {
    let body = request.into_http().into_body();
    let bytes = laravel::axum::body::to_bytes(body, usize::MAX).await?;
    Ok(Json(
        json!({ "received": String::from_utf8_lossy(&bytes), "length": bytes.len() }),
    ))
}

/// Ignores its body, as a route that takes no input does.
async fn ping() -> Json<Value> {
    Json(json!({ "pong": true }))
}

/// A redirect with a cookie, to check that both reach the client unchanged.
async fn moved() -> Response {
    Response::new((StatusCode::FOUND, Json(json!({ "moved": "/api/books" }))))
        .with_header("location", "/api/books")
        .with_header("set-cookie", "theme=dark; Path=/")
}

async fn broken() -> (StatusCode, Json<Value>) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "message": "Server Error" })),
    )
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

pub fn demo() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(TestimonyServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.get("/books", index_books);
                route.get("/books/{book}", show_book);
                route.put("/books/{book}", update_book);
                route.delete("/books/{book}", destroy_book);
                route.post("/books/{book}/cover", store_cover);
                route.get("/authors/{author}", show_author);
                route.get("/me", show_me);
                route.post("/books", store_book);
                route.post("/login", login);
                route.post("/authors", store_author);
                route.post("/reset-password/{token}", reset_password);
                route
                    .post("/echo", echo)
                    .middleware(LimitBody::megabytes(64));
                route
                    .post("/ping", ping)
                    .middleware(LimitBody::megabytes(64));
                route.get("/moved", moved);
                route.get("/broken", broken);
                route.get("/plain", plain);
                route.get("/streamed", streamed);
            });
        })
}

pub fn recording_to(directory: &Path) -> Application {
    demo()
        .with_envs([
            ("TESTIMONY_RECORD", "1"),
            ("TESTIMONY_PATH", directory.to_str().unwrap()),
        ])
        .create()
}

/// The demo with recording off, for comparing what a client gets with and without it.
pub fn not_recording() -> Application {
    demo().with_envs([("TESTIMONY_RECORD", "false")]).create()
}

/// Every file saved in `directory`, as it is on disk.
pub fn files(directory: &Path) -> Vec<String> {
    std::fs::read_dir(directory)
        .map(|entries| {
            entries
                .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
                .collect()
        })
        .unwrap_or_default()
}

pub fn recordings(directory: &Path) -> Vec<Recording> {
    files(directory)
        .iter()
        .map(|file| serde_json::from_str(file).unwrap())
        .collect()
}
