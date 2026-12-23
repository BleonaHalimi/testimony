//! No secret may reach the docs. Every secret here contains `CANARY`, so a leak anywhere in a
//! saved file, the snapshot or the page is found by searching for it.

mod common;

use serde_json::{Value, json};
use testimony::redact::{self, HIDDEN};
use testimony::{Examples, PageOptions, RecordedRequest, RecordedResponse, Recording, samples};

const JWT: &str = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJDQU5BUlkifQ.CANARY-JWT-SIGNATURE";

/// A login with a secret in every place one can be.
fn login() -> Recording {
    Recording {
        method: "POST".to_owned(),
        uri: "/api/reset/{token}".to_owned(),
        handler: "app::auth::reset".to_owned(),
        request: RecordedRequest {
            path: format!("/api/reset/{JWT}"),
            query: Some(
                "page=2&api_token=CANARY-QUERY&client_secret=CANARY-QUERY-SECRET&q=Bearer%20CANARY-QUERY-BEARER"
                    .to_owned(),
            ),
            headers: [
                ("authorization", "Bearer CANARY-AUTHORIZATION"),
                ("proxy-authorization", "Basic Q0FOQVJZ"),
                ("cookie", "laravel_session=CANARY-COOKIE"),
                ("x-api-key", "CANARY-API-KEY"),
                ("x-auth-token", "CANARY-AUTH-TOKEN"),
                ("x-xsrf-token", "CANARY-XSRF"),
                ("stripe-signature", "t=1,v1=CANARY-STRIPE"),
                ("x-hub-signature-256", "sha256=CANARY-HUB"),
                ("x-trace", JWT),
                ("x-forwarded-for", "Token CANARY-TOKEN-SCHEME"),
                ("accept", "application/json"),
            ]
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .to_vec(),
            body: Some(json!({
                "email": "reader@example.com",
                "password": "CANARY-PASSWORD",
                "user_password": "CANARY-USER-PASSWORD",
                "password_confirmation": "CANARY-CONFIRMATION",
                "refresh_token": "CANARY-REFRESH",
                "client_secret": "CANARY-CLIENT-SECRET",
                "otp": "CANARY-OTP",
                "pin": 4242,
                "card": { "number": "4242", "cvc": "CANARY-CVC" },
                "devices": [{ "name": "phone", "push": { "apiKey": "CANARY-NESTED" } }],
                "deep": { "a": { "b": { "c": { "d": { "privateKey": "CANARY-DEEP" } } } } },
                "value": "Bearer CANARY-BEARER-VALUE",
                "data": JWT,
                "list": ["ok", "Basic Q0FOQVJZ", JWT],
            })),
            body_format: Default::default(),
        },
        response: RecordedResponse {
            status: 200,
            headers: [
                ("content-type", "application/json"),
                ("set-cookie", "laravel_session=CANARY-SET-COOKIE; HttpOnly"),
                ("x-auth-token", "CANARY-RESPONSE-HEADER"),
                ("www-authenticate", "Bearer realm=\"CANARY-REALM\""),
            ]
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .to_vec(),
            body: json!({
                "access_token": "CANARY-ACCESS",
                "token_type": "Bearer",
                "expires_in": 3600,
                "access_token_expires_at": "2026-12-22T10:00:00Z",
                "tokenExpiresAt": 1_798_000_000,
                "has_password": true,
                "remember_token": null,
                "session": { "id": "CANARY-SESSION" },
                "credentials": [{ "id": 1, "secret": "CANARY-CREDENTIAL" }],
                "user": { "id": 1, "email": "reader@example.com", "otp_enabled": false },
            }),
        },
    }
}

fn assert_no_canary(text: &str, place: &str) {
    for leak in ["CANARY", "Q0FOQVJZ", "eyJ"] {
        assert!(!text.contains(leak), "{leak} reached {place}:\n{text}");
    }
}

#[test]
fn no_secret_reaches_the_file_the_snapshot_or_the_page() {
    let directory = tempfile::tempdir().unwrap();
    let path = login().save(directory.path()).unwrap();
    assert_no_canary(&std::fs::read_to_string(path).unwrap(), "the saved file");

    let examples = Examples::load(directory.path()).unwrap();
    assert_no_canary(&examples.to_json(), "the snapshot");
    let page = testimony::render(&examples, &PageOptions::default());
    assert_no_canary(&page, "the page");

    let example = &examples.endpoints[0].examples[0];
    for sample in [
        samples::curl(example, "https://api.test"),
        samples::javascript(example, "https://api.test"),
        samples::php(example, "https://api.test"),
    ] {
        assert_no_canary(&sample, "a code sample");
    }
}

#[test]
fn hiding_keeps_what_cant_be_secret() {
    let safe = login().without_secrets();
    let body = &safe.response.body;
    assert_eq!(body["expires_in"], 3600);
    assert_eq!(body["access_token_expires_at"], "2026-12-22T10:00:00Z");
    assert_eq!(body["tokenExpiresAt"], 1_798_000_000);
    assert_eq!(body["has_password"], true);
    assert_eq!(body["remember_token"], Value::Null);
    assert_eq!(body["user"]["email"], "reader@example.com");
    assert_eq!(body["user"]["otp_enabled"], false);
    assert_eq!(body["credentials"], HIDDEN);

    let request = safe.request.body.as_ref().unwrap();
    assert_eq!(request["email"], "reader@example.com");
    assert_eq!(request["card"]["number"], "4242");
    assert_eq!(request["devices"][0]["name"], "phone");
    assert_eq!(request["list"], json!(["ok", HIDDEN, HIDDEN]));
    assert_eq!(
        safe.request.query.as_deref(),
        Some("page=2&api_token=[hidden]&client_secret=[hidden]&q=[hidden]")
    );
    assert_eq!(safe.request.path, "/api/reset/[hidden]");
    let accept = safe
        .request
        .headers
        .iter()
        .find(|(name, _)| name == "accept");
    assert_eq!(accept.unwrap().1, "application/json");
}

#[test]
fn hiding_twice_is_hiding_once() {
    let once = login().without_secrets();
    assert_eq!(once.without_secrets(), once);
}

/// A file saved by an older version, which hid less, is hidden again when it's loaded.
#[test]
fn recordings_from_older_versions_are_hidden_on_load() {
    let directory = tempfile::tempdir().unwrap();
    let old = serde_json::to_string_pretty(&login()).unwrap();
    assert!(old.contains("CANARY"));
    std::fs::write(directory.path().join("1-1-0.json"), old).unwrap();

    let examples = Examples::load(directory.path()).unwrap();
    assert_no_canary(&examples.to_json(), "the snapshot");
    assert_no_canary(
        &testimony::render(&examples, &PageOptions::default()),
        "the page",
    );
}

#[test]
fn names_that_are_secret() {
    for name in [
        "password",
        "user_password",
        "Password",
        "PASSWORD",
        "newPassword",
        "passwd",
        "passphrase",
        "refresh_token",
        "refreshToken",
        "access-token",
        "client_secret",
        "clientSecret",
        "api_key",
        "apiKey",
        "x_api_key",
        "aws_access_key_id",
        "private_key",
        "credentials",
        "session",
        "session_id",
        "csrf_token",
        "_xsrf",
        "key",
        "KEY",
        "otp",
        "pin",
        "cvc",
        "cvv",
        "ssn",
        "signature",
        "user[password]",
    ] {
        assert!(redact::is_secret_name(name), "{name} should be secret");
    }
    for name in [
        "id",
        "email",
        "author",
        "keyboard",
        "monkey",
        "footprint",
        "spinner",
        "pinned",
        "opinion",
        "keys_count",
        "signature_required_by",
        "description",
    ] {
        assert!(!redact::is_secret_name(name), "{name} shouldn't be secret");
    }
}

#[test]
fn headers_that_are_secret() {
    for name in [
        "Authorization",
        "AUTHORIZATION",
        "Proxy-Authorization",
        "X-Api-Key",
        "X-Auth-Token",
        "X-Authentication",
        "Cookie",
        "Set-Cookie",
        "X-CSRF-Token",
        "X-Signature",
        "Stripe-Signature",
        "X-Hub-Signature-256",
        "X-Session-Id",
    ] {
        assert!(redact::is_secret_header(name), "{name} should be secret");
    }
    for name in [
        "Accept",
        "Content-Type",
        "Location",
        "X-Request-Id",
        "X-RateLimit-Remaining",
        "Cache-Control",
    ] {
        assert!(
            !redact::is_secret_header(name),
            "{name} shouldn't be secret"
        );
    }
}

#[test]
fn values_that_look_secret_whatever_their_name() {
    for value in [
        "Bearer abc",
        "bearer abc",
        "  Bearer abc",
        "Basic dXNlcjpwYXNz",
        "Token abc",
        "Digest username=\"a\"",
        JWT,
    ] {
        assert!(redact::looks_secret(value), "{value} should look secret");
    }
    for value in [
        "Bearer",
        "Dune",
        "eyJ",
        "a.b.c",
        "Basically fine",
        "tokens are counted",
        "",
    ] {
        assert!(
            !redact::looks_secret(value),
            "{value} shouldn't look secret"
        );
    }
}

#[test]
fn query_parameters() {
    for (query, hidden) in [
        ("token=abc", "token=[hidden]"),
        ("a=1&password=x&b=2", "a=1&password=[hidden]&b=2"),
        ("user%5Bpassword%5D=x", "user%5Bpassword%5D=[hidden]"),
        ("user[password]=x", "user[password]=[hidden]"),
        ("auth=Bearer+abc", "auth=[hidden]"),
        ("key", "key"),
        ("", ""),
        ("q=a=b", "q=a=b"),
    ] {
        assert_eq!(redact::query(query), hidden, "{query}");
    }
}
