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

/// Only one example is kept per status, but the fields every other recording had are kept too,
/// so a field that goes from any response is noticed.
#[test]
fn the_fields_of_every_recording_are_kept() {
    let short = get(
        "/api/books",
        "/api/books",
        json!({ "data": [{ "id": 1 }], "next": null }),
    );
    let long = get(
        "/api/books",
        "/api/books",
        json!({ "data": [{ "id": 1, "author": { "name": "Frank" } }, { "id": 2, "isbn": "1" }] }),
    );
    let examples = Examples::from_recordings(&[short.clone(), long.clone()]);
    let endpoint = &examples.endpoints[0];
    assert_eq!(endpoint.examples.len(), 1);
    let other = &endpoint.other_fields[&200];
    let own = testimony::Fields::of(&endpoint.examples[0]);
    let all: std::collections::BTreeSet<&str> = own
        .response
        .iter()
        .chain(&other.response)
        .map(String::as_str)
        .collect();
    assert_eq!(
        all,
        [
            "data",
            "data[].author",
            "data[].author.name",
            "data[].id",
            "data[].isbn",
            "next"
        ]
        .into()
    );
    assert!(other.response.is_disjoint(&own.response));

    // The fields come through the snapshot, also inside a `#[serde(flatten)]`, as
    // `cargo testimony` writes it. Serde can't read a number from a key there.
    let json = examples.to_json();
    let read: Examples = serde_json::from_str(&json).unwrap();
    assert_eq!(read, examples);
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Snapshot {
        title: String,
        #[serde(flatten)]
        examples: Examples,
    }
    let snapshot = serde_json::to_string(&Snapshot {
        title: "API".to_owned(),
        examples: examples.clone(),
    })
    .unwrap();
    assert!(snapshot.contains("\"200\""), "{snapshot}");
    let read: Snapshot = serde_json::from_str(&snapshot).unwrap();
    assert_eq!(read.examples, examples);

    // The longer recording is the example, so `next` is only in the other. When it goes from
    // there, the check says so.
    assert!(other.response.contains("next"));
    let mut shorter = short;
    shorter.response.body = json!({ "data": [{ "id": 1 }] });
    let after = Examples::from_recordings(&[shorter, long]);
    let changes: Vec<String> = testimony::compare(&examples, &after)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        changes,
        ["GET /api/books (200): the response field `next`, seen in another test, is gone"]
    );
}

#[test]
fn an_endpoint_with_one_recording_has_no_other_fields() {
    let examples = Examples::from_recordings(&[book(1)]);
    assert!(examples.endpoints[0].other_fields.is_empty());
    assert!(!examples.to_json().contains("other_fields"));
}

/// Two tests that send the same request with a random reference, such as `TK-30VRKCB4`, and
/// differ in a fixed field: the fixed field decides which is kept, not the random one.
#[test]
fn a_random_word_doesnt_choose_between_examples_of_the_same_shape() {
    let webhook = |id: &str, reference: &str| {
        let mut recording = get(
            "/api/webhooks",
            "/api/webhooks",
            json!({ "message": "Invalid signature" }),
        );
        recording.method = "POST".to_owned();
        recording.response.status = 401;
        recording.request.body = Some(json!({ "client_reference": reference, "id": id }));
        recording
    };
    let kept = |first: &str, second: &str| {
        let examples = Examples::from_recordings(&[
            webhook("evt_tenant", first),
            webhook("evt_forged", second),
        ]);
        examples.endpoints[0].examples[0]
            .request
            .body
            .as_ref()
            .unwrap()["id"]
            .clone()
    };
    // Whichever test got the larger random reference, the same one is kept.
    assert_eq!(kept("TK-30VRKCB4", "TK-ZZZZZZZ9"), json!("evt_forged"));
    assert_eq!(kept("TK-ZZZZZZZ9", "TK-30VRKCB4"), json!("evt_forged"));
}
