//! `cargo testimony build` and `check`, run as the real binary on recordings in a temporary
//! folder.

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use testimony::{RecordedRequest, RecordedResponse, Recording};

fn record(directory: &Path, body: Value) {
    Recording {
        method: "GET".to_owned(),
        uri: "/api/books/{book}".to_owned(),
        handler: "app::books::show_book".to_owned(),
        request: RecordedRequest {
            path: "/api/books/7".to_owned(),
            query: None,
            headers: vec![("accept".to_owned(), "application/json".to_owned())],
            body: None,
        },
        response: RecordedResponse {
            status: 200,
            headers: vec![("content-type".to_owned(), "application/json".to_owned())],
            body,
        },
    }
    .save(directory)
    .unwrap();
}

/// Run the binary as cargo does, with `testimony` first, in `directory`.
fn cargo_testimony(directory: &Path, arguments: &[&str]) -> (i32, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-testimony"))
        .arg("testimony")
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.code().unwrap(), text)
}

fn recordings(project: &Path) -> std::path::PathBuf {
    let directory = project.join("target/testimony");
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

#[test]
fn renaming_a_response_field_fails_the_check() {
    let project = tempfile::tempdir().unwrap();
    let project = project.path();
    record(
        &recordings(project),
        json!({ "data": { "id": 7, "title": "Dune" } }),
    );

    let (code, output) = cargo_testimony(project, &["build", "--title", "Bookshelf API"]);
    assert_eq!(
        (code, output.as_str()),
        (0, "Built the docs for 1 endpoint in docs/api.\n")
    );
    assert!(project.join("docs/api/index.html").is_file());
    assert!(project.join("docs/api/testimony.json").is_file());

    let (code, output) = cargo_testimony(project, &["check"]);
    assert_eq!(
        (code, output.as_str()),
        (0, "The docs in docs/api are up to date.\n")
    );

    // The API renames `title` to `name`; the next test run records the new response.
    std::fs::remove_dir_all(project.join("target/testimony")).unwrap();
    record(
        &recordings(project),
        json!({ "data": { "id": 7, "name": "Dune" } }),
    );

    let (code, output) = cargo_testimony(project, &["check"]);
    assert_eq!(code, 1, "{output}");
    assert_eq!(
        output,
        "The docs in docs/api are out of date. Since they were built:\n\
         \n  - GET /api/books/{book} (200): the response field `data.title` was renamed to `data.name`\n\
         \nIf the API changed on purpose, run `cargo testimony build` and commit docs/api.\n"
    );

    // Building again brings the docs up to date, and keeps the title.
    let (code, _) = cargo_testimony(project, &["build"]);
    assert_eq!(code, 0);
    let (code, output) = cargo_testimony(project, &["check"]);
    assert_eq!(
        (code, output.as_str()),
        (0, "The docs in docs/api are up to date.\n")
    );
    let page = std::fs::read_to_string(project.join("docs/api/index.html")).unwrap();
    assert!(page.contains("<title>Bookshelf API</title>"));
}

#[test]
fn a_page_checked_out_with_crlf_is_still_up_to_date() {
    let project = tempfile::tempdir().unwrap();
    let project = project.path();
    record(&recordings(project), json!({ "id": 7 }));
    assert_eq!(cargo_testimony(project, &["build"]).0, 0);

    let page = project.join("docs/api/index.html");
    let crlf = std::fs::read_to_string(&page)
        .unwrap()
        .replace('\n', "\r\n");
    std::fs::write(&page, crlf).unwrap();
    assert_eq!(cargo_testimony(project, &["check"]).0, 0);
}

#[test]
fn a_page_edited_by_hand_fails_the_check() {
    let project = tempfile::tempdir().unwrap();
    let project = project.path();
    record(&recordings(project), json!({ "id": 7 }));
    assert_eq!(cargo_testimony(project, &["build"]).0, 0);
    std::fs::write(project.join("docs/api/index.html"), "<p>Hello</p>").unwrap();

    let (code, output) = cargo_testimony(project, &["check"]);
    assert_eq!(code, 1);
    assert!(output.contains("was edited by hand"), "{output}");
}

#[test]
fn says_what_to_do_first() {
    let project = tempfile::tempdir().unwrap();
    let project = project.path();

    let (code, output) = cargo_testimony(project, &["build"]);
    assert_eq!(code, 2);
    assert!(
        output.contains("Run `TESTIMONY_RECORD=1 cargo test` first"),
        "{output}"
    );

    record(&recordings(project), json!({ "id": 7 }));
    let (code, output) = cargo_testimony(project, &["check"]);
    assert_eq!(code, 1);
    assert!(
        output.contains("There are no docs in docs/api yet"),
        "{output}"
    );

    let (code, output) = cargo_testimony(project, &["check", "--output", "x"]);
    assert_eq!(code, 2);
    assert!(output.contains("there's no option --output"), "{output}");

    let (code, output) = cargo_testimony(project, &[]);
    assert_eq!(code, 2);
    assert!(output.starts_with("Usage: cargo testimony"), "{output}");
}

#[test]
fn builds_with_an_openapi_document() {
    let project = tempfile::tempdir().unwrap();
    let project = project.path();
    record(&recordings(project), json!({ "id": 7 }));
    std::fs::write(
        project.join("openapi.json"),
        r#"{ "paths": { "/api/books/{id}": { "get": {} }, "/api/books": { "get": {} } } }"#,
    )
    .unwrap();

    let (code, output) = cargo_testimony(project, &["build", "--openapi=openapi.json"]);
    assert_eq!(
        (code, output.as_str()),
        (
            0,
            "Built the docs for 2 endpoints in docs/api, 1 with no example yet.\n"
        )
    );
    assert_eq!(
        cargo_testimony(project, &["check", "--openapi", "openapi.json"]).0,
        0
    );

    // Checking without the document loses the untested endpoint.
    let (code, output) = cargo_testimony(project, &["check"]);
    assert_eq!(code, 1);
    assert!(
        output.contains("GET /api/books: no longer in the docs"),
        "{output}"
    );
}
