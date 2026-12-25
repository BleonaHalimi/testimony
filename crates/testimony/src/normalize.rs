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
/// Fractions of a second, whatever their length: microseconds, as Laravel Rust sends them.
const FRACTION: &str = ".000000";
/// The same moment as a Unix timestamp in seconds.
const TIMESTAMP: u64 = 1_767_268_800;
/// The same moment as the first 10 characters of a ULID: milliseconds in Crockford base32.
const ULID_TIME: &str = "01KDWPVNG0";
/// The 32 characters of Crockford base32, which ULIDs are written in.
const CROCKFORD: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Headers whose values change on every run. They tell a reader nothing about the API. The
/// requests left in a rate limit depend on what other tests sent at the same moment, as tests
/// run in parallel; the limit itself is kept.
const VOLATILE_HEADERS: [&str; 11] = [
    "date",
    "etag",
    "last-modified",
    "expires",
    "content-length",
    "x-request-id",
    "request-id",
    "x-runtime",
    "server-timing",
    "x-ratelimit-remaining",
    "ratelimit-remaining",
];

/// A stable copy of a recording.
#[must_use]
pub fn recording(recording: &Recording) -> Recording {
    let mut stable = recording.clone();
    let mut ids = Ids::default();

    stable.request.path = path(&stable.request.path, &stable.uri, &mut ids);
    if let Some(query) = &mut stable.request.query {
        *query = self::query(query, &mut ids);
    }
    if let Some(body) = &mut stable.request.body {
        value(body, None, &mut ids);
    }
    value(&mut stable.response.body, None, &mut ids);
    stable.request.headers = headers(&stable.request.headers, &mut ids);
    stable.response.headers = headers(&stable.response.headers, &mut ids);
    stable
}

/// The stable numbers, UUIDs and ULIDs given to the IDs of one recording.
#[derive(Default)]
struct Ids {
    numbers: HashMap<u64, u64>,
    uuids: HashMap<String, String>,
    ulids: HashMap<String, usize>,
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

    /// A stable ULID, in the same case: Laravel Rust writes them in lowercase.
    fn ulid(&mut self, ulid: &str) -> String {
        let next = self.ulids.len() + 1;
        let number = *self.ulids.entry(ulid.to_ascii_lowercase()).or_insert(next);
        let stable = format!("{ULID_TIME}{number:016}");
        if ulid.bytes().any(|byte| byte.is_ascii_lowercase()) {
            stable.to_ascii_lowercase()
        } else {
            stable
        }
    }

    /// The stable form of a UUID or ULID, wherever it appears, or `None` when the text is neither.
    fn key(&mut self, text: &str) -> Option<String> {
        if is_uuid(text) {
            Some(self.uuid(text))
        } else if is_ulid(text) {
            Some(self.ulid(text))
        } else {
            None
        }
    }

    /// The text with every UUID and ULID in it made stable, such as the ULID in a slug like
    /// `event-01kdwpvng0…`, or `None` when it holds none. Each must stand apart from letters and
    /// digits on both sides, so part of a longer word isn't taken for one.
    fn keys_in(&mut self, text: &str) -> Option<String> {
        let bytes = text.as_bytes();
        let apart = |at: usize| at >= bytes.len() || !bytes[at].is_ascii_alphanumeric();
        let mut stable = String::with_capacity(text.len());
        let (mut copied, mut at) = (0, 0);
        while at < bytes.len() {
            let starts_apart = at == 0 || !bytes[at - 1].is_ascii_alphanumeric();
            let found = starts_apart
                .then(|| {
                    [36, 26].into_iter().find_map(|length| {
                        let candidate = text.get(at..at + length)?;
                        let is_key = if length == 36 {
                            is_uuid(candidate)
                        } else {
                            is_ulid(candidate)
                        };
                        (is_key && apart(at + length)).then_some((length, candidate))
                    })
                })
                .flatten();
            match found {
                Some((length, candidate)) => {
                    stable.push_str(&text[copied..at]);
                    stable.push_str(&self.key(candidate).unwrap_or_default());
                    at += length;
                    copied = at;
                }
                None => at += 1,
            }
        }
        (copied > 0).then(|| {
            stable.push_str(&text[copied..]);
            stable
        })
    }

    /// The stable form of a whole key, or of the keys inside the text.
    fn key_or_keys_in(&mut self, text: &str) -> Option<String> {
        self.key(text).or_else(|| self.keys_in(text))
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
                } else if is_time && is_timestamp(integer) {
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

/// Whether a number is a Unix timestamp rather than a duration: `"expires": 3600` is the seconds
/// left, which don't change between runs. Anything from September 2001 on is a timestamp.
fn is_timestamp(number: u64) -> bool {
    number >= 1_000_000_000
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
    if let Some(key) = ids.key(text) {
        return Some(key);
    }
    if let Some(date) = date(text) {
        return Some(date);
    }
    if is_id && is_number(text) {
        return text.parse().ok().map(|id| ids.number(id).to_string());
    }
    let keyed = ids.keys_in(text);
    let current = keyed.as_deref().unwrap_or(text);
    url_query(current, ids).or(keyed)
}

/// A URL with its query made stable as a request's query is, such as a signed URL's `expires`,
/// or `None` when it has no query or nothing in it changes.
fn url_query(text: &str, ids: &mut Ids) -> Option<String> {
    let (address, rest) = text.split_once('?')?;
    let (part, fragment) = rest
        .split_once('#')
        .map_or((rest, None), |(part, fragment)| (part, Some(fragment)));
    if !part.contains('=') {
        return None;
    }
    let stable = query(part, ids);
    (stable != part).then(|| match fragment {
        Some(fragment) => format!("{address}?{stable}#{fragment}"),
        None => format!("{address}?{stable}"),
    })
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

/// A ULID, such as `01kdwpvng0a1b2c3d4e5f6g7h8`: 26 characters of Crockford base32, in one
/// case, starting with 0 to 7. One with no letter is more likely a long number, so it isn't one.
fn is_ulid(text: &str) -> bool {
    let bytes = text.as_bytes();
    let one_case =
        !(bytes.iter().any(u8::is_ascii_lowercase) && bytes.iter().any(u8::is_ascii_uppercase));
    bytes.len() == 26
        && one_case
        && (b'0'..=b'7').contains(&bytes[0])
        && bytes.iter().any(u8::is_ascii_alphabetic)
        && bytes
            .iter()
            .all(|byte| CROCKFORD.contains(&byte.to_ascii_uppercase()))
}

/// The stable date for an ISO 8601 date or date and time, in the same format, or `None` when
/// the text isn't one. `2026-12-22T09:41:07.123+02:00` becomes `2026-01-01T12:00:00.000000+00:00`.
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
            // Serialisers often drop trailing zeros, so `.42591` and `.425910` are the same
            // precision. The fraction gets one width, or the docs would change between runs.
            stable.push_str(FRACTION);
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
            if let Some(key) = ids.key_or_keys_in(segment) {
                key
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

/// The query string with IDs and dates in its values made stable, as they are in a JSON body:
/// `category_id=01mafh…&page=2` becomes `category_id=01kdwpvng0…01&page=2`.
fn query(query: &str, ids: &mut Ids) -> String {
    query
        .split('&')
        .map(|pair| {
            let Some((name, value)) = pair.split_once('=') else {
                return pair.to_owned();
            };
            // `tag_ids[]=7` names its IDs the way a JSON array does.
            let is_id = is_id_name(name.trim_end_matches("[]"));
            // A signed URL's `expires` is a Unix timestamp.
            if is_time_name(name)
                && is_number(value)
                && let Some(timestamp) = value.parse().ok().filter(|time| is_timestamp(*time))
            {
                return format!("{name}={}", stable_timestamp(timestamp));
            }
            match string(value, is_id, ids) {
                Some(stable) => format!("{name}={stable}"),
                None => pair.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join("&")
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
                header_value(name, value)
            };
            (name.clone(), value)
        })
        .collect()
}

/// A header value with a date or reset time made stable, such as `X-Timestamp` on a signed
/// webhook or `X-RateLimit-Reset`.
fn header_value(name: &str, value: &str) -> String {
    if let Some(date) = date(value) {
        return date;
    }
    let is_reset = name.to_ascii_lowercase().ends_with("reset");
    match value.parse::<u64>() {
        // A Unix timestamp, not the seconds left: those are small and don't change between runs.
        Ok(timestamp) if is_reset && is_timestamp(timestamp) => {
            stable_timestamp(timestamp).to_string()
        }
        _ => value.to_owned(),
    }
}

/// A `Location` URL with numeric, UUID and ULID path segments made stable, and its query made
/// stable as a request's query is.
fn location(url: &str, ids: &mut Ids) -> String {
    let url = url_query(url, ids).unwrap_or_else(|| url.to_owned());
    let (path, rest) = match url.find(['?', '#']) {
        Some(at) => url.split_at(at),
        None => (url.as_str(), ""),
    };
    let path = path
        .split('/')
        .map(|segment| {
            if let Some(key) = ids.key_or_keys_in(segment) {
                key
            } else if is_number(segment) {
                segment
                    .parse()
                    .map_or_else(|_| segment.to_owned(), |id| ids.number(id).to_string())
            } else {
                segment.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("/");
    format!("{path}{rest}")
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
                body_format: Default::default(),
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
                "2026-01-01T12:00:00.000000+00:00",
            ),
            ("2026-12-22T09:41:07-0500", "2026-01-01T12:00:00+0000"),
        ] {
            assert_eq!(super::date(date).as_deref(), Some(stable), "{date}");
        }

        // Serialisers drop trailing zeros, so one field's fraction changes length between runs.
        for date in [
            "2026-12-22T18:17:12.42591Z",
            "2026-12-22T18:17:08.061925Z",
            "2026-12-22T18:17:08.5Z",
            "2026-12-22T18:17:08.061925300Z",
        ] {
            assert_eq!(
                super::date(date).as_deref(),
                Some("2026-01-01T12:00:00.000000Z"),
                "{date}"
            );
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
            "token": { "expires": 3600, "time": 250 },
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
                // Durations aren't timestamps, and don't change between runs.
                "token": { "expires": 3600, "time": 250 },
            })
        );
    }

    #[test]
    fn ulids_in_bodies_paths_and_locations() {
        let mut ids = Ids::default();
        let mut body = json!({
            "id": "01mafgbh2f39276rn2pxr66dvz",
            "user": { "id": "01mafgc23fjajfez086n74jbkn" },
            "owner_id": "01MAFGBH2F39276RN2PXR66DVZ",
        });
        value(&mut body, None, &mut ids);
        assert_eq!(
            body,
            json!({
                "id": "01kdwpvng00000000000000001",
                "user": { "id": "01kdwpvng00000000000000002" },
                "owner_id": "01KDWPVNG00000000000000001",
            })
        );
        assert_eq!(
            path(
                "/api/orders/01mafgc23fjajfez086n74jbkn",
                "/api/orders/{order}",
                &mut ids
            ),
            "/api/orders/01kdwpvng00000000000000002"
        );
        assert_eq!(
            location(
                "https://shop.test/api/orders/01mafgbt7azxe61z52dawg9495",
                &mut ids
            ),
            "https://shop.test/api/orders/01kdwpvng00000000000000003"
        );
    }

    #[test]
    fn ids_and_dates_in_query_strings() {
        let mut ids = Ids::default();
        assert_eq!(
            query(
                "category_id=01MAFH3Q0QJMADQ0CG9HDT9N1P&page=2&author_id=88&tag_ids[]=7&since=2026-12-22&q",
                &mut ids
            ),
            "category_id=01KDWPVNG00000000000000001&page=2&author_id=1&tag_ids[]=2&since=2026-01-01&q"
        );
    }

    #[test]
    fn dates_and_reset_times_in_headers() {
        let headers = [
            ("X-Timestamp", "2026-12-22T18:31:42+00:00"),
            ("X-RateLimit-Reset", "1797964290"),
            ("RateLimit-Reset", "30"),
            ("X-RateLimit-Limit", "60"),
            ("X-RateLimit-Remaining", "57"),
            ("RateLimit-Remaining", "57"),
            ("Retry-After", "6"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()));
        let stable: Vec<String> = super::headers(&headers, &mut Ids::default())
            .into_iter()
            .map(|(_, value)| value)
            .collect();
        assert_eq!(
            stable,
            ["2026-01-01T12:00:00+00:00", "1767268800", "30", "60", "6"]
        );
    }

    /// Laravel's signed URLs carry an `expires` timestamp, in the request's query and in URLs
    /// the API returns.
    #[test]
    fn signed_url_expiry_times() {
        let mut ids = Ids::default();
        assert_eq!(
            query("expires=1798319748&signature=[hidden]&page=2", &mut ids),
            format!("expires={TIMESTAMP}&signature=[hidden]&page=2")
        );
        assert_eq!(query("expires=3600", &mut ids), "expires=3600");
        assert_eq!(
            string(
                "https://a.test/orders/7?expires=1798319748&user_id=42#top",
                false,
                &mut ids
            ),
            Some(format!(
                "https://a.test/orders/7?expires={TIMESTAMP}&user_id=1#top"
            ))
        );
        assert_eq!(
            string("https://a.test/orders?page=2", false, &mut ids),
            None
        );
        assert_eq!(
            location("/orders/9?expires=1798319748", &mut ids),
            format!("/orders/2?expires={TIMESTAMP}")
        );
    }

    /// A slug or reference with a ULID or UUID inside is as random as the key itself.
    #[test]
    fn keys_inside_strings() {
        let ulid = "01kdwpvng0a1b2c3d4e5f6g7h8";
        let uuid = "67e55044-10b1-426f-9247-bb680e5fe0c8";
        let mut ids = Ids::default();
        let slug = ids.keys_in(&format!("event-{ulid}")).unwrap();
        assert_eq!(
            slug,
            format!(
                "event-{}",
                ULID_TIME.to_ascii_lowercase() + "0000000000000001"
            )
        );
        // The same key is given the same stable value wherever it is.
        assert_eq!(ids.key(ulid).unwrap(), slug["event-".len()..]);
        assert_eq!(
            ids.keys_in(&format!(
                "https://a.test/e/event-{ulid}/orders?o=ord_{uuid}"
            ))
            .unwrap(),
            format!("https://a.test/e/{slug}/orders?o=ord_00000000-0000-4000-8000-000000000001")
        );
        for text in [
            format!("x{ulid}"),
            format!("{ulid}9"),
            "plain words".to_owned(),
            "café-01kdwpvng0".to_owned(),
            String::new(),
        ] {
            assert_eq!(ids.keys_in(&text), None, "{text}");
        }
        assert_eq!(
            ids.keys_in(&format!("é-{ulid}-é")).unwrap(),
            format!("é-{slug}-é").replace("event-", "")
        );
    }

    #[test]
    fn ulid_shapes() {
        assert!(is_ulid("01mafgbh2f39276rn2pxr66dvz"));
        assert!(is_ulid("01ARZ3NDEKTSV4RRFFQ69G5FAV"));
        assert!(is_ulid(&format!("{ULID_TIME}0000000000000001")));
        for text in [
            // Mixed case, a first character past 7, letters outside Crockford base32, the
            // wrong length and no letters at all.
            "01ARZ3NDEKTSV4rrffq69g5fav",
            "81ARZ3NDEKTSV4RRFFQ69G5FAV",
            "01ARZ3NDEKTSV4RRFFQ69G5FAU",
            "01ARZ3NDEKTSV4RRFFQ69G5FA",
            "01234567890123456789012345",
            "voluptatem-ut-aut-q1hcko",
        ] {
            assert!(!is_ulid(text), "{text}");
        }
    }
}
