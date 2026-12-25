//! Properties that must hold for any recording, checked on generated ones. The generator leans
//! towards names and values the rules care about: IDs, times, secrets, UUIDs, ULIDs and dates.

mod common;

use proptest::prelude::*;
use serde_json::{Map, Value};
use testimony::normalize;
use testimony::{Examples, RecordedRequest, RecordedResponse, Recording, redact};

fn name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("id".to_owned()),
        Just("user_id".to_owned()),
        Just("userIds".to_owned()),
        Just("uuid".to_owned()),
        Just("created_at".to_owned()),
        Just("expires".to_owned()),
        Just("password".to_owned()),
        Just("access_token".to_owned()),
        Just("token_expires_at".to_owned()),
        Just("price".to_owned()),
        Just("title".to_owned()),
        "[a-zA-Z_]{1,12}",
    ]
}

fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("67e55044-10b1-426f-9247-bb680e5fe0c8".to_owned()),
        Just("01MAFGBH2F39276RN2PXR66DVZ".to_owned()),
        Just("01mafgc23fjajfez086n74jbkn".to_owned()),
        Just("2026-12-22T09:41:07.123Z".to_owned()),
        Just("2026-12-22".to_owned()),
        Just("Bearer abc".to_owned()),
        Just("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl".to_owned()),
        Just("[hidden]".to_owned()),
        "[0-9]{1,20}",
        "[0-9a-fA-F-]{30,40}",
        "[0-9A-Za-z]{24,28}",
        "[0-9]{4}-[0-9]{2}-[0-9]{2}[T ][0-9:.+Z-]{0,20}",
        any::<String>(),
    ]
}

fn json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<u64>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        (0u64..2_000_000_000_000).prop_map(Value::from),
        any::<f64>()
            .prop_filter("finite", |number| number.is_finite())
            .prop_map(Value::from),
        text().prop_map(Value::String),
    ];
    leaf.prop_recursive(4, 48, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
            prop::collection::vec((name(), inner), 0..6)
                .prop_map(|fields| Value::Object(fields.into_iter().collect::<Map<_, _>>())),
        ]
    })
}

fn segment() -> impl Strategy<Value = String> {
    prop_oneof![
        "[0-9]{1,6}",
        text().prop_map(|text| text.replace(['/', '?', '#'], "")),
        Just("{book}".to_owned()),
    ]
}

/// Text made of the pieces of URLs and queries, so nested and encoded URLs with secrets in
/// them come up often.
fn url_text() -> impl Strategy<Value = String> {
    let pieces = vec![
        "?",
        "#",
        "&",
        "=",
        "/",
        "%3F",
        "%3D",
        "%26",
        "%23",
        "%25",
        "%2",
        "%5B",
        "%5D",
        "[",
        "]",
        "token",
        "pin",
        "page",
        "https://a.test",
        " ",
        "\"",
        "<",
        ">",
        "x",
        "1",
        "+",
        "é",
    ];
    prop::collection::vec(prop::sample::select(pieces), 0..24).prop_map(|parts| parts.concat())
}

fn recording() -> impl Strategy<Value = Recording> {
    (
        prop::collection::vec(segment(), 1..5),
        proptest::option::of(text()),
        prop::collection::vec((name(), text()), 0..4),
        proptest::option::of(json()),
        json(),
        prop::sample::select(vec![200u16, 201, 204, 404, 422]),
        prop::sample::select(vec!["GET", "POST", "DELETE"]),
    )
        .prop_map(
            |(segments, query, headers, request_body, response_body, status, method)| {
                let uri = format!(
                    "/api/{}",
                    segments
                        .iter()
                        .enumerate()
                        .map(|(index, _)| format!("{{p{index}}}"))
                        .collect::<Vec<_>>()
                        .join("/")
                );
                Recording {
                    method: method.to_owned(),
                    uri,
                    handler: "app::handler".to_owned(),
                    request: RecordedRequest {
                        path: format!("/api/{}", segments.join("/")),
                        query,
                        headers: headers.clone(),
                        body: request_body,
                        body_format: Default::default(),
                    },
                    response: RecordedResponse {
                        status,
                        headers,
                        body: response_body,
                    },
                }
            },
        )
}

/// The JSON's shape: every key, array length and type, without the values.
fn shape(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, field)| (name.clone(), shape(field)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(shape).collect()),
        Value::String(_) => Value::from("string"),
        Value::Number(number) if number.is_f64() => Value::from("float"),
        Value::Number(_) => Value::from("integer"),
        Value::Bool(_) => Value::from("bool"),
        Value::Null => Value::Null,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn normalising_is_idempotent(recording in recording()) {
        let once = normalize::recording(&recording);
        prop_assert_eq!(normalize::recording(&once), once);
    }

    #[test]
    fn normalising_is_deterministic(recording in recording()) {
        prop_assert_eq!(normalize::recording(&recording), normalize::recording(&recording));
    }

    #[test]
    fn normalising_keeps_the_shape(recording in recording()) {
        let stable = normalize::recording(&recording);
        prop_assert_eq!(shape(&stable.response.body), shape(&recording.response.body));
        prop_assert_eq!(
            stable.request.body.as_ref().map(shape),
            recording.request.body.as_ref().map(shape)
        );
        prop_assert_eq!(
            stable.request.path.split('/').count(),
            recording.request.path.split('/').count()
        );
        prop_assert_eq!(stable.request.query.is_some(), recording.request.query.is_some());
    }

    /// Fields that are neither IDs nor times nor hold a UUID, ULID or date keep their value.
    #[test]
    fn unrelated_numbers_are_kept(price in any::<u64>(), quantity in any::<i64>(), rating in -1e9f64..1e9) {
        let body = serde_json::json!({ "price": price, "quantity": quantity, "rating": rating, "order_number": price });
        let mut recording = common::book(7);
        recording.response.body = body.clone();
        prop_assert_eq!(normalize::recording(&recording).response.body, body);
    }

    #[test]
    fn hiding_is_idempotent(recording in recording()) {
        let once = recording.without_secrets();
        prop_assert_eq!(once.without_secrets(), once);
    }

    /// Any body, under any type, is read or set aside, never a panic.
    #[test]
    fn reading_a_body_never_panics(
        parameters in "[a-z*=; \"\\\\'%0-9A-F-]{0,40}",
        bytes in prop::collection::vec(any::<u8>(), 0..200),
        text in "(--b|\r\n|Content-Disposition: form-data; |name=\"a\"|filename=\"x;y\"|filename\\*=UTF-8''%C3|:|\"|;|\\\\|x){0,30}",
    ) {
        for content_type in ["multipart/form-data; boundary=b", "application/x-www-form-urlencoded", "application/json"] {
            let _ = testimony::body::read(Some(&format!("{content_type}; {parameters}")), &bytes);
            let _ = testimony::body::read(Some(content_type), text.as_bytes());
        }
        let _ = testimony::body::read(Some(&parameters), &bytes);
    }

    /// Hiding the secrets in a URL, or in a URL inside a URL, twice is hiding them once.
    #[test]
    fn hiding_urls_is_idempotent(text in url_text()) {
        let once = redact::query(&text);
        prop_assert_eq!(redact::query(&once), once);
        let once = redact::header("location", &text);
        prop_assert_eq!(redact::header("location", &once), once);
        let mut value = Value::String(text);
        redact::json(&mut value);
        let once = value.clone();
        redact::json(&mut value);
        prop_assert_eq!(value, once);
    }

    #[test]
    fn hiding_and_normalising_never_panic(text in any::<String>(), pattern in any::<String>()) {
        let _ = redact::query(&text);
        let _ = redact::header(&pattern, &text);
        let _ = redact::path(&text, &pattern, |_| Some(text.clone()));
        let _ = redact::looks_secret(&text);
        let mut recording = common::book(7);
        recording.uri = pattern;
        recording.request.path = text.clone();
        recording.request.query = Some(text.clone());
        recording.response.headers.push(("location".to_owned(), text.clone()));
        recording.response.headers.push(("x-ratelimit-reset".to_owned(), text));
        let _ = normalize::recording(&recording);
    }

    /// The examples don't depend on the order the recordings were made in.
    #[test]
    fn examples_dont_depend_on_order(recordings in prop::collection::vec(recording(), 1..12), seed in any::<u64>()) {
        let mut shuffled = recordings.clone();
        // A Fisher-Yates shuffle driven by the seed, so a failure can be reproduced.
        let mut state = seed | 1;
        for index in (1..shuffled.len()).rev() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let other = usize::try_from(state % (index as u64 + 1)).unwrap();
            shuffled.swap(index, other);
        }
        prop_assert_eq!(Examples::from_recordings(&recordings), Examples::from_recordings(&shuffled));
    }

    /// What `check` compares is what `build` saved: the snapshot survives a round trip.
    #[test]
    fn examples_survive_json(recordings in prop::collection::vec(recording(), 1..6)) {
        let examples = Examples::from_recordings(&recordings);
        let back: Examples = serde_json::from_str(&examples.to_json()).unwrap();
        prop_assert!(testimony::compare(&examples, &back).is_empty());
        prop_assert_eq!(back.to_json(), examples.to_json());
    }
}
