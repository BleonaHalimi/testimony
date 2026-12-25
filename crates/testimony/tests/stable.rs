//! Normalising makes two runs of the same tests give the same docs, and must change nothing
//! else: a price that happens to look like an ID stays a price.

mod common;

use common::{book, get, header};
use serde_json::{Value, json};
use testimony::normalize;

fn stable_body(body: Value) -> Value {
    normalize::recording(&get("/api/things", "/api/things", body))
        .response
        .body
}

#[test]
fn values_that_arent_ids_or_times_are_kept() {
    let body = json!({
        "user_id": 123,
        "order_number": 123,
        "price": 123,
        "quantity": 123,
        "total": "123",
        "discount": -5,
        "rating": 4.5,
        "balance": -123,
        "name": "",
        "nickname": null,
        "active": true,
        "paid": 7,
        "valid": 7,
        "video": 7,
        "width": 1_798_000_000,
        "code": "01234567890123456789012345",
        "emoji": "café 日本語 🎉",
        "encoded": "a%20b%2Fc",
        "html": "<b>bold</b>",
    });
    let mut expected = body.clone();
    expected["user_id"] = json!(1);
    assert_eq!(stable_body(body), expected);
}

/// Each field on its own, so the numbering doesn't depend on the order of an object's keys.
#[test]
fn ids_in_every_naming_style() {
    for (name, value, stable) in [
        ("id", json!(40), json!(1)),
        ("ID", json!(40), json!(1)),
        ("user_id", json!(40), json!(1)),
        ("userId", json!(40), json!(1)),
        ("author_ids", json!([44, 45, 44]), json!([1, 2, 1])),
        ("tagIds", json!([46]), json!([1])),
        ("parent_id", json!("47"), json!("1")),
        (
            "uuid",
            json!("b4a7e3c2-3d1f-4c3e-9a1b-2c3d4e5f6a7b"),
            json!("00000000-0000-4000-8000-000000000001"),
        ),
        (
            "post_uuid",
            json!("B4A7E3C2-3D1F-4C3E-9A1B-2C3D4E5F6A7C"),
            json!("00000000-0000-4000-8000-000000000001"),
        ),
        ("negative_id", json!(-1), json!(-1)),
        ("float_id", json!(1.5), json!(1.5)),
        ("empty_id", json!(""), json!("")),
        ("text_id", json!("abc"), json!("abc")),
        (
            "big_id",
            json!("99999999999999999999"),
            json!("99999999999999999999"),
        ),
    ] {
        assert_eq!(
            stable_body(json!({ name: value })),
            json!({ name: stable }),
            "{name}"
        );
    }
}

#[test]
fn the_same_id_gets_the_same_number_everywhere() {
    let mut recording = get(
        "/api/users/{user}/posts/{post}",
        "/api/users/7/posts/99",
        json!({
            "id": 99,
            "user_id": 7,
            "author": { "id": 7 },
            "related_ids": [99, 7, 12],
        }),
    );
    recording.request.query = Some("user_id=7&after_id=12".to_owned());
    recording
        .response
        .headers
        .push(("location".to_owned(), "/api/users/7/posts/99".to_owned()));

    let stable = normalize::recording(&recording);
    assert_eq!(stable.request.path, "/api/users/1/posts/2");
    assert_eq!(
        stable.request.query.as_deref(),
        Some("user_id=1&after_id=3")
    );
    assert_eq!(
        stable.response.body,
        json!({ "id": 2, "user_id": 1, "author": { "id": 1 }, "related_ids": [2, 1, 3] })
    );
    assert_eq!(
        header(&stable, "location").as_deref(),
        Some("/api/users/1/posts/2")
    );
}

#[test]
fn ids_in_another_order_give_the_same_docs() {
    let first = get(
        "/api/books",
        "/api/books",
        json!({ "data": [{ "id": 7, "author_id": 3 }, { "id": 3, "author_id": 7 }] }),
    );
    let second = get(
        "/api/books",
        "/api/books",
        json!({ "data": [{ "id": 3, "author_id": 7 }, { "id": 7, "author_id": 3 }] }),
    );
    assert_eq!(normalize::recording(&first), normalize::recording(&second));
}

#[test]
fn uuids_and_ulids_in_either_case() {
    assert_eq!(
        stable_body(json!({
            "a": "67e55044-10b1-426f-9247-bb680e5fe0c8",
            "b": "67E55044-10B1-426F-9247-BB680E5FE0C8",
            "c": "01mafgbh2f39276rn2pxr66dvz",
            "d": "01MAFGBH2F39276RN2PXR66DVZ",
            // Another ULID made at another time.
            "e": "01KQZ8Y3R2M4N5P6Q7R8S9T0VW",
            "f": "7ZZZZZZZZZZZZZZZZZZZZZZZZZ",
        })),
        json!({
            "a": "00000000-0000-4000-8000-000000000001",
            "b": "00000000-0000-4000-8000-000000000001",
            "c": "01kdwpvng00000000000000001",
            "d": "01KDWPVNG00000000000000001",
            "e": "01KDWPVNG00000000000000002",
            "f": "01KDWPVNG00000000000000003",
        })
    );
}

#[test]
fn malformed_uuids_and_ulids_are_kept() {
    let body = json!({
        "a": "67e55044-10b1-426f-9247-bb680e5fe0c",
        "b": "67e55044-10b1-426f-9247-bb680e5fe0cg",
        "c": "67e5504410b1426f9247bb680e5fe0c8",
        "e": "01MAFGBH2F39276RN2PXR66DV",
        "f": "01MAFGBH2F39276RN2PXR66DVZZ",
        "g": "81MAFGBH2F39276RN2PXR66DVZ",
        "h": "01MAFGBH2F39276RN2PXR66DVI",
        "i": "01mafgbh2f39276RN2PXR66DVZ",
    });
    assert_eq!(stable_body(body.clone()), body);
}

/// A key inside a longer string is as random as the key alone: a slug such as `event-01…`, a
/// prefixed reference such as `ord_…`, a GUID in braces, or a URL that holds one.
#[test]
fn keys_inside_strings_are_made_stable() {
    let body = json!({
        "slug": "event-01mafgbh2f39276rn2pxr66dvz",
        "reference": "ord_67e55044-10b1-426f-9247-bb680e5fe0c8",
        "guid": "{67E55044-10B1-426F-9247-BB680E5FE0C8}",
        "order_url": "https://tickets.test/events/event-01mafgbh2f39276rn2pxr66dvz/orders",
        "word": "x01mafgbh2f39276rn2pxr66dvz",
    });
    assert_eq!(
        stable_body(body),
        json!({
            "slug": "event-01kdwpvng00000000000000001",
            "reference": "ord_00000000-0000-4000-8000-000000000001",
            "guid": "{00000000-0000-4000-8000-000000000001}",
            "order_url": "https://tickets.test/events/event-01kdwpvng00000000000000001/orders",
            "word": "x01mafgbh2f39276rn2pxr66dvz",
        })
    );
}

#[test]
fn dates_of_every_shape_and_age() {
    assert_eq!(
        stable_body(json!({
            "a": "2026-12-22",
            "b": "2026-12-22T09:41:07Z",
            "c": "2026-12-22T09:41:07.5Z",
            "d": "2026-12-22T09:41:07.123456789+02:00",
            "e": "1970-01-01T00:00:00Z",
            "f": "9999-12-31T23:59:59Z",
            "g": "0001-01-01",
            "nested": { "deeper": [{ "at": "2026-12-22 09:41:07" }] },
        })),
        json!({
            "a": "2026-01-01",
            "b": "2026-01-01T12:00:00Z",
            "c": "2026-01-01T12:00:00.000000Z",
            "d": "2026-01-01T12:00:00.000000+00:00",
            "e": "2026-01-01T12:00:00Z",
            "f": "2026-01-01T12:00:00Z",
            "g": "2026-01-01",
            "nested": { "deeper": [{ "at": "2026-01-01 12:00:00" }] },
        })
    );
    let not_dates = json!({
        "a": "22/12/2026",
        "b": "Dec 22, 2026",
        "c": "2026-12-22T",
        "d": "2026-12-22T09:41:07.Z",
        "e": "2026-12-22T09:41:07+2",
        "f": "20261222",
    });
    assert_eq!(stable_body(not_dates.clone()), not_dates);
}

#[test]
fn unix_timestamps_in_seconds_and_milliseconds() {
    assert_eq!(
        stable_body(json!({
            "created_at": 1_798_000_000,
            "updatedAt": 1_798_000_000_123_u64,
            "token": { "exp": 1_798_000_000, "iat": 1_797_000_000, "nbf": 1_797_000_000 },
            "expires": 3600,
            "time": 250,
            "retry_at": 0,
            "count": 1_798_000_000,
        })),
        json!({
            "created_at": 1_767_268_800,
            "updatedAt": 1_767_268_800_000_u64,
            "token": { "exp": 1_767_268_800, "iat": 1_767_268_800, "nbf": 1_767_268_800 },
            "expires": 3600,
            "time": 250,
            "retry_at": 0,
            "count": 1_798_000_000,
        })
    );
}

#[test]
fn dates_and_ids_in_query_strings_and_paths() {
    let mut recording = get(
        "/api/orders/{order}/items/{item}",
        "/api/orders/01MAFGBH2F39276RN2PXR66DVZ/items/67e55044-10b1-426f-9247-bb680e5fe0c8",
        Value::Null,
    );
    recording.request.query = Some(
        "since=2026-12-22T09:41:07Z&page=3&sort=-created_at&q=caf%C3%A9&tag_ids[]=9".to_owned(),
    );
    let stable = normalize::recording(&recording);
    assert_eq!(
        stable.request.path,
        "/api/orders/01KDWPVNG00000000000000001/items/00000000-0000-4000-8000-000000000001"
    );
    assert_eq!(
        stable.request.query.as_deref(),
        Some("since=2026-01-01T12:00:00Z&page=3&sort=-created_at&q=caf%C3%A9&tag_ids[]=1")
    );
}

#[test]
fn a_literal_number_in_a_route_is_kept() {
    let stable = normalize::recording(&get("/api/v2/books/{book}", "/api/v2/books/7", Value::Null));
    assert_eq!(stable.request.path, "/api/v2/books/1");
    let stable = normalize::recording(&get("/api/reports/2026", "/api/reports/2026", Value::Null));
    assert_eq!(stable.request.path, "/api/reports/2026");
}

#[test]
fn volatile_headers_are_dropped() {
    let mut recording = book(7);
    for (name, value) in [
        ("Date", "Tue, 22 Dec 2026 09:41:07 GMT"),
        ("ETag", "\"abc\""),
        ("Last-Modified", "Tue, 22 Dec 2026 09:41:07 GMT"),
        ("Content-Length", "42"),
        ("X-Request-Id", "abc"),
        ("Cache-Control", "no-cache"),
    ] {
        recording
            .response
            .headers
            .push((name.to_owned(), value.to_owned()));
    }
    let names: Vec<String> = normalize::recording(&recording)
        .response
        .headers
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["content-type", "Cache-Control"]);
}

#[test]
fn normalising_twice_is_normalising_once() {
    let mut recording = get(
        "/api/users/{user}",
        "/api/users/7",
        json!({
            "id": 7,
            "uuid": "67e55044-10b1-426f-9247-bb680e5fe0c8",
            "team": { "id": "01MAFGBH2F39276RN2PXR66DVZ", "owner_id": 3 },
            "created_at": "2026-12-22T09:41:07.123Z",
            "seen_at": 1_798_000_000,
        }),
    );
    recording.request.query = Some("team_id=01MAFGBH2F39276RN2PXR66DVZ".to_owned());
    let once = normalize::recording(&recording);
    assert_eq!(normalize::recording(&once), once);
}
