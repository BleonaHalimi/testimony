mod common;

use common::{demo, files, not_recording, recording_to, recordings};
use laravel::http::client::Attachment;
use laravel::testing::prelude::*;
use laravel_testimony::BodyFormat;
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
async fn saves_a_forms_fields_and_still_passes_the_form_on() {
    let directory = tempfile::tempdir().unwrap();
    let response = recording_to(directory.path())
        .post("/api/echo")
        .form([
            ("title", "It's Emma"),
            ("password", "s3cret"),
            ("tags[]", "a"),
            ("tags[]", "b"),
        ])
        .await;
    assert_eq!(
        response.json()["received"],
        "title=It%27s+Emma&password=s3cret&tags%5B%5D=a&tags%5B%5D=b"
    );

    let saved = recordings(directory.path());
    assert_eq!(saved[0].request.body_format, BodyFormat::Form);
    assert_eq!(
        saved[0].request.body,
        Some(json!({ "title": "It's Emma", "password": "[hidden]", "tags[]": ["a", "b"] }))
    );
}

#[laravel::test]
async fn saves_an_uploads_fields_and_files_but_not_the_files_contents() {
    let directory = tempfile::tempdir().unwrap();
    let upload = |app: Application| async move {
        app.post("/api/echo")
            .attach(
                "cover",
                Attachment::from_data(b"SECRET-FILE-CONTENTS".to_vec(), "cover.png"),
            )
            .form([("title", "Dune")])
            .await
            .json()
    };
    // The handler gets what it would get unrecorded.
    assert_eq!(
        upload(recording_to(directory.path())).await,
        upload(not_recording()).await
    );

    let saved = recordings(directory.path());
    assert_eq!(saved[0].request.body_format, BodyFormat::Multipart);
    assert_eq!(
        saved[0].request.body,
        Some(json!({
            "title": "Dune",
            "cover": { "filename": "cover.png", "content_type": "image/png", "size": 20 },
        }))
    );
    for file in files(directory.path()) {
        assert!(!file.contains("SECRET-FILE-CONTENTS"), "{file}");
    }
}

#[laravel::test]
async fn notes_a_body_it_doesnt_record_and_still_passes_it_on() {
    let directory = tempfile::tempdir().unwrap();
    let send = |app: Application, content_type: &'static str, body: &'static str| async move {
        let response = app
            .post("/api/echo")
            .header("content-type", content_type)
            .body(body)
            .await;
        (response.status(), response.text())
    };
    // Invalid JSON is turned away before the handler, recorded or not.
    for (content_type, body) in [
        ("text/csv", "title\nDune"),
        ("application/json", "{not json"),
    ] {
        assert_eq!(
            send(recording_to(directory.path()), content_type, body).await,
            send(not_recording(), content_type, body).await
        );
    }

    let saved = recordings(directory.path());
    assert_eq!(saved.len(), 2);
    for recording in saved {
        assert_eq!(recording.request.body_format, BodyFormat::Unrecorded);
        assert_eq!(recording.request.body, None);
    }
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
