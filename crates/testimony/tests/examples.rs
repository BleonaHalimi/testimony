//! One example per endpoint and status, chosen by content, so the tests' order never matters.

mod common;

use common::{book, get, with_method, with_status};
use serde_json::json;
use testimony::{Examples, Recording};

fn suite() -> Vec<Recording> {
    vec![
        book(7),
        book(19),
        with_status(
            get(
                "/api/books/{book}",
                "/api/books/404",
                json!({ "message": "Not Found." }),
            ),
            404,
        ),
        with_status(
            with_method(
                get(
                    "/api/books",
                    "/api/books",
                    json!({ "id": 8, "title": "Emma" }),
                ),
                "POST",
            ),
            201,
        ),
        with_status(
            with_method(
                get(
                    "/api/books",
                    "/api/books",
                    json!({ "errors": { "title": ["The title field is required."] } }),
                ),
                "POST",
            ),
            422,
        ),
        get("/api/books", "/api/books", json!({ "data": [] })),
        get("/api/book", "/api/book", json!({ "data": [] })),
        get(
            "/api/books/{book}/reviews",
            "/api/books/7/reviews",
            json!({ "data": [] }),
        ),
        with_method(book(7), "DELETE"),
    ]
}

fn routes(examples: &Examples) -> Vec<(String, String, Vec<u16>)> {
    examples
        .endpoints
        .iter()
        .map(|endpoint| {
            (
                endpoint.method.clone(),
                endpoint.uri.clone(),
                endpoint
                    .examples
                    .iter()
                    .map(|example| example.response.status)
                    .collect(),
            )
        })
        .collect()
}

#[test]
fn one_example_per_endpoint_and_status() {
    let examples = Examples::from_recordings(&suite());
    let routes = routes(&examples);
    let expected = [
        ("GET", "/api/book", vec![200]),
        ("GET", "/api/books", vec![200]),
        ("POST", "/api/books", vec![201, 422]),
        ("DELETE", "/api/books/{book}", vec![200]),
        ("GET", "/api/books/{book}", vec![200, 404]),
        ("GET", "/api/books/{book}/reviews", vec![200]),
    ]
    .map(|(method, uri, statuses)| (method.to_owned(), uri.to_owned(), statuses));
    assert_eq!(routes, expected);
}

/// Every order of the same recordings gives the same examples.
#[test]
fn the_order_tests_ran_in_doesnt_matter() {
    let suite = suite();
    let expected = Examples::from_recordings(&suite);
    let mut order: Vec<usize> = (0..suite.len()).collect();
    // A deterministic shuffle: every rotation, reversed and not.
    for rotation in 0..suite.len() {
        order.rotate_left(1);
        for reversed in [false, true] {
            let mut shuffled: Vec<Recording> =
                order.iter().map(|&index| suite[index].clone()).collect();
            if reversed {
                shuffled.reverse();
            }
            assert_eq!(
                Examples::from_recordings(&shuffled),
                expected,
                "rotation {rotation}, reversed {reversed}"
            );
        }
    }
}

#[test]
fn the_example_kept_is_the_first_by_content() {
    let short = get(
        "/api/books/{book}",
        "/api/books/1",
        json!({ "id": 1, "a": "short" }),
    );
    let long = get(
        "/api/books/{book}",
        "/api/books/1",
        json!({ "id": 1, "z": "long" }),
    );
    for recordings in [vec![short.clone(), long.clone()], vec![long, short]] {
        let examples = Examples::from_recordings(&recordings);
        assert_eq!(
            examples.endpoints[0].examples[0].response.body["a"],
            "short"
        );
    }
}

#[test]
fn identical_recordings_make_one_example() {
    let examples = Examples::from_recordings(&vec![book(7); 50]);
    assert_eq!(examples.endpoints.len(), 1);
    assert_eq!(examples.endpoints[0].examples.len(), 1);
}

#[test]
fn loading_from_disk_gives_the_same_examples() {
    let directory = tempfile::tempdir().unwrap();
    for recording in suite() {
        recording.save(directory.path()).unwrap();
    }
    // Files that aren't recordings, such as a half-written one, are left alone.
    std::fs::write(directory.path().join("notes.txt"), "not a recording").unwrap();
    std::fs::write(directory.path().join("1-1-1.partial"), "{\"meth").unwrap();
    assert_eq!(
        Examples::load(directory.path()).unwrap(),
        Examples::from_recordings(&suite())
    );
}

#[test]
fn a_broken_recording_says_which_file() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("broken.json"), "{\"method\": ").unwrap();
    let error = Examples::load(directory.path()).unwrap_err().to_string();
    assert!(
        error.contains("broken.json") && error.contains("isn't a Testimony recording"),
        "{error}"
    );
}

#[test]
fn recordings_saved_from_many_threads_are_all_whole() {
    let directory = tempfile::tempdir().unwrap();
    std::thread::scope(|scope| {
        for thread in 0..8 {
            let directory = directory.path();
            scope.spawn(move || {
                for index in 0..50 {
                    let mut recording = book(thread * 100 + index);
                    recording.response.body["padding"] = json!("x".repeat(8192));
                    recording.save(directory).unwrap();
                }
            });
        }
    });
    let files: Vec<_> = std::fs::read_dir(directory.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(files.len(), 400);
    for file in files {
        assert_eq!(file.extension().unwrap(), "json");
        let text = std::fs::read_to_string(&file).unwrap();
        serde_json::from_str::<Recording>(&text).unwrap();
    }
}

/// Three tests get a `200` from the same endpoint, each with an order number made up at
/// random. The example kept must be the same on every run, so only `number` changes.
#[test]
fn a_random_value_doesnt_choose_the_example() {
    let order = |status: &str, total: u64, number: &str| {
        get(
            "/api/orders/{order}",
            "/api/orders/1",
            json!({ "data": { "status": status, "total": total, "number": number } }),
        )
    };
    let run = |numbers: [&str; 3]| {
        let examples = Examples::from_recordings(&[
            order("expired", 438_000, numbers[0]),
            order("pending", 447_000, numbers[1]),
            order("pending", 233_000, numbers[2]),
        ]);
        examples.endpoints[0].examples[0].response.body["data"].clone()
    };
    let first = run(["ORD-ZZZ", "ORD-AAA", "ORD-MMM"]);
    let second = run(["ORD-AAA", "ORD-MMM", "ORD-ZZZ"]);
    assert_eq!(first["total"], 233_000);
    assert_eq!(second["total"], 233_000);
    assert_eq!(first["status"], second["status"]);
}
