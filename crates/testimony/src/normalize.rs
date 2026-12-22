//! Makes recordings stable, so running the same tests twice gives the same docs.
//!
//! Auto-increment IDs keep counting from one test to the next, UUIDs are random, and dates are
//! whenever the test ran. Each is replaced with a stable value of the same shape, so the docs still
//! show what a real response looks like.
//!
//! IDs are numbered in the order they first appear in a recording, starting at 1, and the same
//! ID always gets the same number within one recording. So `/books/7` that returns
//! `{"id": 7}` becomes `/books/1` returning `{"id": 1}`, whatever 7 was.

use std::collections::HashMap;

use serde_json::{Number, Value};

use crate::recording::Recording;

/// The stable date and time: noon on 1 January 2026, UTC.
const DATE: &str = "2026-01-01";
const TIME: &str = "12:00";
/// The same moment as a Unix timestamp in seconds.
const TIMESTAMP: u64 = 1_767_268_800;

/// Headers whose values change on every run. They tell a reader nothing about the API.
const VOLATILE_HEADERS: [&str; 9] = [
    "date",
    "etag",
    "last-modified",
    "expires",
    "content-length",
    "x-request-id",
    "request-id",
    "x-runtime",
    "server-timing",
];

/// A stable copy of a recording.
#[must_use]
pub fn recording(recording: &Recording) -> Recording {
    let mut stable = recording.clone();
    let mut ids = Ids::default();

    stable.request.path = path(&stable.request.path, &stable.uri, &mut ids);
    if let Some(body) = &mut stable.request.body {
        value(body, None, &mut ids);
    }
    value(&mut stable.response.body, None, &mut ids);
    stable.request.headers = headers(&stable.request.headers, &mut ids);
    stable.response.headers = headers(&stable.response.headers, &mut ids);
    stable
}

/// The stable numbers and UUIDs given to the IDs of one recording.
#[derive(Default)]
struct Ids {
    numbers: HashMap<u64, u64>,
    uuids: HashMap<String, String>,
}

impl Ids {
    fn number(&mut self, id: u64) -> u64 {
        let next = self.numbers.len() as u64 + 1;
        *self.numbers.entry(id).or_insert(next)
    }

    fn uuid(&mut self, uuid: &str) -> String {
        let next = self.uuids.len() + 1;
        self.uuids
            .entry(uuid.to_ascii_lowercase())
            .or_insert_with(|| format!("00000000-0000-4000-8000-{next:012}"))
            .clone()
    }
}

/// Whether a field with this name holds an ID: `id`, `user_id`, `userId`, `ids` or `user_ids`.
fn is_id_name(name: &str) -> bool {
    let lowercase = name.to_ascii_lowercase();
    lowercase == "id"
        || lowercase == "ids"
        || lowercase == "uuid"
        || lowercase.ends_with("_id")
        || lowercase.ends_with("_ids")
        || lowercase.ends_with("_uuid")
        || camel_suffix(name, "Id")
        || camel_suffix(name, "Ids")
}

/// Whether a camelCase name ends with this word, as `userId` ends with `Id` and `paid` doesn't.
fn camel_suffix(name: &str, word: &str) -> bool {
    name.strip_suffix(word)
        .and_then(|rest| rest.chars().last())
        .is_some_and(char::is_lowercase)
}

/// Whether a field with this name holds a Unix timestamp: `created_at`, `updatedAt`, `exp`.
fn is_time_name(name: &str) -> bool {
    let lowercase = name.to_ascii_lowercase();
    lowercase.ends_with("_at")
        || camel_suffix(name, "At")
        || ["timestamp", "time", "exp", "iat", "nbf", "expires"].contains(&lowercase.as_str())
}

fn value(value: &mut Value, name: Option<&str>, ids: &mut Ids) {
    let is_id = name.is_some_and(is_id_name);
    let is_time = name.is_some_and(is_time_name);
    match value {
        Value::Object(fields) => {
            for (field_name, field) in fields.iter_mut() {
                self::value(field, Some(field_name), ids);
            }
        }
        // `"ids": [1, 2]` holds IDs too, so items keep the array's name.
        Value::Array(items) => {
            for item in items {
                self::value(item, name.filter(|_| !item.is_object()), ids);
            }
        }
        Value::Number(number) => {
            if let Some(integer) = number.as_u64() {
                if is_id {
                    *number = Number::from(ids.number(integer));
                } else if is_time {
                    *number = Number::from(stable_timestamp(integer));
                }
            }
        }
        Value::String(text) => {
            if let Some(stable) = string(text, is_id, ids) {
                *text = stable;
            }
        }
        Value::Null | Value::Bool(_) => {}
    }
}

/// A stable timestamp in the same unit: seconds, or milliseconds for a 13-digit timestamp.
fn stable_timestamp(timestamp: u64) -> u64 {
    if timestamp >= 1_000_000_000_000 {
        TIMESTAMP * 1000
    } else {
        TIMESTAMP
    }
}

/// The stable form of a string, or `None` when it's already stable.
fn string(text: &str, is_id: bool, ids: &mut Ids) -> Option<String> {
    if is_uuid(text) {
        return Some(ids.uuid(text));
    }
    if let Some(date) = date(text) {
        return Some(date);
    }
    if is_id && is_number(text) {
        return text.parse().ok().map(|id| ids.number(id).to_string());
    }
    None
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.len() <= 19 && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// A UUID, such as `67e55044-10b1-426f-9247-bb680e5fe0c8`.
fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups.iter().zip([8, 4, 4, 4, 12]).all(|(group, length)| {
            group.len() == length && group.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

/// The stable date for an ISO 8601 date or date and time, in the same format, or `None` when
/// the text isn't one. `2026-12-22T09:41:07.123+02:00` becomes `2026-01-01T12:00:00.000+00:00`.
fn date(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let digits = |from: usize, count: usize| {
        bytes
            .get(from..from + count)
            .is_some_and(|part| part.iter().all(u8::is_ascii_digit))
    };
    let at = |index: usize, byte: u8| bytes.get(index) == Some(&byte);

    if !(digits(0, 4) && at(4, b'-') && digits(5, 2) && at(7, b'-') && digits(8, 2)) {
        return None;
    }
    let mut stable = DATE.to_owned();
    let mut index = 10;
    if index == bytes.len() {
        return Some(stable);
    }

    // The time: `T09:41` or ` 09:41`, then optional seconds and fraction.
    let separator = *bytes.get(index)?;
    if !(separator == b'T' || separator == b' ')
        || !(digits(11, 2) && at(13, b':') && digits(14, 2))
    {
        return None;
    }
    stable.push(char::from(separator));
    stable.push_str(TIME);
    index = 16;
    if at(index, b':') && digits(index + 1, 2) {
        stable.push_str(":00");
        index += 3;
        if at(index, b'.') {
            let fraction = bytes[index + 1..]
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            if fraction == 0 {
                return None;
            }
            stable.push('.');
            stable.push_str(&"0".repeat(fraction));
            index += 1 + fraction;
        }
    }

    // The zone: `Z`, `+02:00` or `+0200`. Machines differ in theirs, so it becomes UTC.
    let zone = &text[index..];
    match zone.as_bytes() {
        [] => {}
        [b'Z' | b'z'] => stable.push_str(zone),
        [b'+' | b'-', ..] if zone.len() == 6 && at(index + 3, b':') => {
            if !(digits(index + 1, 2) && digits(index + 4, 2)) {
                return None;
            }
            stable.push_str("+00:00");
        }
        [b'+' | b'-', ..] if zone.len() == 5 && digits(index + 1, 4) => stable.push_str("+0000"),
        _ => return None,
    }
    Some(stable)
}

/// The request path, with IDs in route parameters made stable. `/books/7` for `/books/{book}`
/// becomes `/books/1`.
fn path(path: &str, pattern: &str, ids: &mut Ids) -> String {
    let pattern: Vec<&str> = pattern.split('/').collect();
    let segments: Vec<&str> = path.split('/').collect();
    let aligned = pattern.len() == segments.len();

    segments
        .iter()
        .enumerate()
        .map(|(index, segment)| {
            let is_param = aligned && pattern[index].starts_with('{');
            if is_uuid(segment) {
                ids.uuid(segment)
            } else if is_param && is_number(segment) {
                segment
                    .parse()
                    .map_or_else(|_| (*segment).to_owned(), |id| ids.number(id).to_string())
            } else {
                (*segment).to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The headers without volatile ones, and with IDs in a `Location` made stable.
fn headers(headers: &[(String, String)], ids: &mut Ids) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| !VOLATILE_HEADERS.contains(&name.to_ascii_lowercase().as_str()))
        .map(|(name, value)| {
            let value = if name.eq_ignore_ascii_case("location") {
                location(value, ids)
            } else {
                value.clone()
            };
            (name.clone(), value)
        })
        .collect()
}

/// A `Location` URL with numeric and UUID path segments made stable.
fn location(url: &str, ids: &mut Ids) -> String {
    url.split('/')
        .map(|segment| {
            if is_uuid(segment) {
                ids.uuid(segment)
            } else if is_number(segment) {
                segment
                    .parse()
                    .map_or_else(|_| segment.to_owned(), |id| ids.number(id).to_string())
            } else {
                segment.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::recording::{RecordedRequest, RecordedResponse};

    fn book(id: u64, author_id: u64, created_at: &str) -> Recording {
        Recording {
            method: "GET".to_owned(),
            uri: "/api/books/{book}".to_owned(),
            handler: "app::books::show".to_owned(),
            request: RecordedRequest {
                path: format!("/api/books/{id}"),
                query: None,
                headers: vec![("accept".to_owned(), "application/json".to_owned())],
                body: None,
            },
            response: RecordedResponse {
                status: 200,
                headers: vec![
                    ("content-type".to_owned(), "application/json".to_owned()),
                    (
                        "date".to_owned(),
                        "Tue, 22 Dec 2026 09:41:07 GMT".to_owned(),
                    ),
                    ("location".to_owned(), format!("/api/books/{id}")),
                ],
                body: json!({
                    "id": id,
                    "author_id": author_id,
                    "title": "Dune",
                    "pages": 412,
                    "created_at": created_at,
                    "related": { "ids": [author_id, id] },
                }),
            },
        }
    }

    #[test]
    fn different_runs_become_the_same() {
        let first = recording(&book(7, 3, "2026-12-22T09:41:07.123456Z"));
        let second = recording(&book(19, 44, "2026-12-23T18:02:55.000001Z"));
        assert_eq!(first, second);

        assert_eq!(first.request.path, "/api/books/1");
        assert_eq!(
            first.response.body,
            json!({
                "id": 1,
                "author_id": 2,
                "title": "Dune",
                "pages": 412,
                "created_at": "2026-01-01T12:00:00.000000Z",
                "related": { "ids": [2, 1] },
            })
        );
        assert_eq!(
            first.response.headers,
            vec![
                ("content-type".to_owned(), "application/json".to_owned()),
                ("location".to_owned(), "/api/books/1".to_owned()),
            ]
        );
    }

    #[test]
    fn id_names() {
        for name in [
            "id", "ID", "user_id", "userId", "ids", "tag_ids", "tagIds", "uuid",
        ] {
            assert!(is_id_name(name), "{name} should be an ID");
        }
        for name in ["paid", "valid", "idle", "width", "video"] {
            assert!(!is_id_name(name), "{name} shouldn't be an ID");
        }
    }

    #[test]
    fn dates_keep_their_format() {
        for (date, stable) in [
            ("2026-12-22", "2026-01-01"),
            ("2026-12-22T09:41", "2026-01-01T12:00"),
            ("2026-12-22T09:41:07Z", "2026-01-01T12:00:00Z"),
            ("2026-12-22 09:41:07", "2026-01-01 12:00:00"),
            (
                "2026-12-22T09:41:07.123+02:00",
                "2026-01-01T12:00:00.000+00:00",
            ),
            ("2026-12-22T09:41:07-0500", "2026-01-01T12:00:00+0000"),
        ] {
            assert_eq!(super::date(date).as_deref(), Some(stable), "{date}");
        }
        for text in [
            "Dune",
            "2026",
            "2026-12-22T",
            "2026-12-22 and more",
            "12-22-2026",
        ] {
            assert_eq!(super::date(text), None, "{text}");
        }
    }

    #[test]
    fn uuids_and_timestamps() {
        let mut body = json!({
            "id": "67E55044-10B1-426F-9247-BB680E5FE0C8",
            "owner": "67e55044-10b1-426f-9247-bb680e5fe0c8",
            "expires": 1_798_000_000,
            "updatedAt": 1_798_000_000_123_u64,
            "count": 1_798_000_000,
        });
        value(&mut body, None, &mut Ids::default());
        assert_eq!(
            body,
            json!({
                "id": "00000000-0000-4000-8000-000000000001",
                "owner": "00000000-0000-4000-8000-000000000001",
                "expires": 1_767_268_800,
                "updatedAt": 1_767_268_800_000_u64,
                "count": 1_798_000_000,
            })
        );
    }
}
