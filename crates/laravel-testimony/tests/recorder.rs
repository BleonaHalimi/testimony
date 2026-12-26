mod common;

use common::{demo, files, not_recording, recording_to, recordings};
use laravel::http::client::Attachment;
use laravel::testing::prelude::*;
use laravel_testimony::{BodyFormat, MAX_BODY};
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

/// A deployed app never records, even with `TESTIMONY_RECORD` set by mistake: its traffic holds
/// its users' real data.
#[laravel::test]
async fn records_nothing_outside_testing_and_local() {
    for env in ["production", "staging", "preview"] {
        let directory = tempfile::tempdir().unwrap();
        demo()
            .with_envs([
                ("APP_ENV", env),
                ("TESTIMONY_RECORD", "1"),
                ("TESTIMONY_PATH", directory.path().to_str().unwrap()),
            ])
            .create()
            .get("/api/books/7")
            .await
            .assert_ok();
        assert_eq!(recordings(directory.path()).len(), 0, "{env}");
    }

    let directory = tempfile::tempdir().unwrap();
    demo()
        .with_envs([
            ("APP_ENV", "local"),
            ("TESTIMONY_RECORD", "1"),
            ("TESTIMONY_PATH", directory.path().to_str().unwrap()),
        ])
        .create()
        .get("/api/books/7")
        .await
        .assert_ok();
    assert_eq!(recordings(directory.path()).len(), 1);
}

/// A body over `MAX_BODY` isn't read into memory to be recorded: it reaches the handler as it
/// was sent, and only the fact that there was one is saved.
#[laravel::test]
async fn passes_a_body_too_large_to_record_on_untouched() {
    let directory = tempfile::tempdir().unwrap();
    // A JSON string, so Laravel takes it as valid JSON.
    let large = format!("\"{}\"", "a".repeat(MAX_BODY));
    let send = |app: Application, path: &'static str, body: String| async move {
        let response = app
            .post(path)
            .header("content-type", "application/json")
            .body(body)
            .await;
        (response.status(), response.text())
    };

    let received = send(recording_to(directory.path()), "/api/ping", large.clone()).await;
    assert_eq!(
        received,
        send(not_recording(), "/api/ping", large.clone()).await
    );
    let saved = recordings(directory.path());
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].request.body_format, BodyFormat::Unrecorded);
    assert_eq!(saved[0].request.body, None);

    // The handler gets every byte. Its answer is larger than `MAX_BODY` too, so it isn't saved.
    let length = large.len();
    let (status, text) = send(recording_to(directory.path()), "/api/echo", large).await;
    assert_eq!(status, 200);
    let answer: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(answer["length"], length);
    assert_eq!(recordings(directory.path()).len(), 1);
}

/// An upload is sent as a stream whose size isn't known up front. One larger than `MAX_BODY` is
/// read only that far, and then handed on whole: the part already read, then the rest.
#[laravel::test]
async fn passes_a_large_upload_of_unknown_size_on_whole() {
    let directory = tempfile::tempdir().unwrap();
    let upload = |app: Application, path: &'static str| async move {
        app.post(path)
            .attach(
                "video",
                Attachment::from_data(vec![7; MAX_BODY + 1], "video.mp4"),
            )
            .form([("title", "Dune")])
            .await
    };

    let response = upload(recording_to(directory.path()), "/api/ping").await;
    response.assert_ok();
    let saved = recordings(directory.path());
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].request.body_format, BodyFormat::Unrecorded);
    assert_eq!(saved[0].request.body, None);

    // The handler gets what it would get unrecorded. That every byte is put back is checked
    // in the recorder's own tests, as Laravel reads an upload before the handler sees it.
    let answer = |response: laravel::testing::TestResponse| (response.status(), response.text());
    assert_eq!(
        answer(upload(recording_to(directory.path()), "/api/echo").await),
        answer(upload(not_recording(), "/api/echo").await)
    );
}
