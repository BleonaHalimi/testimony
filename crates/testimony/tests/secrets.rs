//! No secret may reach the docs. Every secret here contains `CANARY`, so a leak anywhere in a
//! saved file, the snapshot or the page is found by searching for it.

mod common;

use serde_json::{Value, json};
use testimony::redact::{self, HIDDEN};
use testimony::{Examples, PageOptions, RecordedRequest, RecordedResponse, Recording, samples};

const JWT: &str = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJDQU5BUlkifQ.CANARY-JWT-SIGNATURE";

/// Keys in well-known formats, each with `CANARY` in it.
fn keys() -> Vec<String> {
    let body = |length: usize| format!("CANARY{}", "a1".repeat(length.div_ceil(2)));
    vec![
        format!("sk_live_{}", body(24)),
        format!("sk_test_{}", body(24)),
        format!("whsec_{}", body(32)),
        format!("ghp_{}", body(36)),
        format!("github_pat_{}", body(82)),
        format!("glpat-{}", body(20)),
        format!("xoxb-{}", body(40)),
        format!("sk-ant-api03-{}", body(93)),
        format!("sk-proj-{}", body(74)),
        format!("npm_{}", body(36)),
        format!("AIza{}", body(35)),
        "AKIACANARY0123456789".to_owned(),
        format!("1|{}", body(40)),
        "-----BEGIN PRIVATE KEY-----\nCANARY\n-----END PRIVATE KEY-----".to_owned(),
    ]
}

/// A login with a secret in every place one can be.
fn login() -> Recording {
    Recording {
        method: "POST".to_owned(),
        uri: "/api/reset/{token}".to_owned(),
        handler: "app::auth::reset".to_owned(),
        request: RecordedRequest {
            path: format!("/api/reset/{JWT}"),
            query: Some(
                [
                    "page=2",
                    "api_token=CANARY-QUERY",
                    "client_secret=CANARY-QUERY-SECRET",
                    "q=Bearer%20CANARY-QUERY-BEARER",
                    "redirect=https%3A%2F%2Fa.test%2F%3Ftoken%3DCANARY-QUERY-URL",
                    "user%5Bpin%5D=CANARY-ENCODED-BRACKETS",
                    "to%6ben=CANARY-ENCODED-NAME",
                    "card[cvc]=CANARY-BRACKETS",
                ]
                .join("&"),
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
                ("referer", "https://a.test/reset?token=CANARY-REFERER"),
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
                "pwd": "CANARY-PWD",
                "pass": "CANARY-PASS",
                "jwt": "CANARY-JWT-NAME",
                "auth": "CANARY-AUTH",
                "Authorization": "CANARY-AUTHORIZATION-FIELD",
                "bearer": "CANARY-BEARER-NAME",
                "card_number": "CANARY-CARD-NUMBER",
                "twoFactorCode": "CANARY-2FA",
                "recovery_code": "CANARY-RECOVERY-CODE",
                "recovery_codes": ["CANARY-RECOVERY-1", "CANARY-RECOVERY-2"],
                "verification_code": "CANARY-VERIFICATION",
                "user[pin]": "CANARY-FORM-PIN",
                "card[cvc]": "CANARY-FORM-CVC",
                "PHPSESSID": "CANARY-PHP-SESSION",
                "keys": keys(),
                "message": format!("Your key is {}.", keys()[0]),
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
                ("location", "https://a.test/cb?code=1&token=CANARY-LOCATION"),
                (
                    "link",
                    "<https://a.test/books?page=2&api_token=CANARY-LINK>; rel=\"next\"",
                ),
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
                "reset_url": "https://a.test/reset?token=CANARY-URL&signature=CANARY-URL-SIGNATURE",
                "next": "/x?api_token=CANARY-RELATIVE",
                "callback": "https://a.test/cb#access_token=CANARY-FRAGMENT&token_type=bearer",
                "login": "https://a.test/login?redirect=https%3A%2F%2Fa.test%2F%3Ftoken%3DCANARY-NESTED",
                "docs": "See https://a.test/help?page=2#tokens for more.",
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
        Some(
            [
                "page=2",
                "api_token=[hidden]",
                "client_secret=[hidden]",
                "q=[hidden]",
                "redirect=https%3A%2F%2Fa.test%2F%3Ftoken%3D[hidden]",
                "user%5Bpin%5D=[hidden]",
                "to%6ben=[hidden]",
                "card[cvc]=[hidden]",
            ]
            .join("&")
            .as_str()
        )
    );

    // A URL keeps its address and its other parameters: only the secrets go.
    assert_eq!(
        body["reset_url"],
        "https://a.test/reset?token=[hidden]&signature=[hidden]"
    );
    assert_eq!(body["next"], "/x?api_token=[hidden]");
    assert_eq!(
        body["callback"],
        "https://a.test/cb#access_token=[hidden]&token_type=[hidden]"
    );
    assert_eq!(
        body["login"],
        "https://a.test/login?redirect=https%3A%2F%2Fa.test%2F%3Ftoken%3D[hidden]"
    );
    assert_eq!(
        body["docs"],
        "See https://a.test/help?page=2#tokens for more."
    );
    let header = |name: &str| {
        safe.response
            .headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(
        header("location"),
        Some("https://a.test/cb?code=1&token=[hidden]")
    );
    assert_eq!(
        header("link"),
        Some("<https://a.test/books?page=2&api_token=[hidden]>; rel=\"next\"")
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
        "pwd",
        "pass",
        "jwt",
        "auth",
        "Authorization",
        "bearer",
        "card_number",
        "cardNumber",
        "two_factor_code",
        "recovery_code",
        "recovery_codes",
        "verificationCode",
        "user[pin]",
        "card[cvc]",
        "user.pin",
        "user[keys][key]",
        "PHPSESSID",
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
        "code",
        "country_code",
        "error_code",
        "passenger",
        "bypass",
        "author",
        "auth_provider",
        "user[name]",
        "pins[]",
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
        &format!("token: {JWT}"),
    ] {
        assert!(redact::looks_secret(value), "{value} should look secret");
    }
    for key in keys() {
        assert!(redact::looks_secret(&key), "{key} should look secret");
        let sentence = format!("Use \"{key}\", then retry.");
        assert!(
            redact::looks_secret(&sentence),
            "{sentence} should look secret"
        );
    }
    for value in [
        "Bearer",
        "Dune",
        "eyJ",
        "a.b.c",
        "Basically fine",
        "tokens are counted",
        "",
        "sk_test_",
        "sk-a_long_setting_name_that_is_only_lowercase",
        "ghp_short1",
        "AKIA",
        "AKIAlowercase0123456",
        "1|2",
        "order 12|34",
        "skip_this_step",
        "SG.example",
        "https://a.test/?page=2",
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
        ("user%5Bpin%5D=1234", "user%5Bpin%5D=[hidden]"),
        (
            "user[pin]=1234&user[name]=Ann",
            "user[pin]=[hidden]&user[name]=Ann",
        ),
        ("to%6ben=abc", "to%6ben=[hidden]"),
        ("pwd=x&code=404", "pwd=[hidden]&code=404"),
        (
            "redirect=https%3A%2F%2Fa.test%2F%3Ftoken%3Dabc%26page%3D2",
            "redirect=https%3A%2F%2Fa.test%2F%3Ftoken%3D[hidden]%26page%3D2",
        ),
        (
            "redirect=%2Fbooks%3Fpage%3D2",
            "redirect=%2Fbooks%3Fpage%3D2",
        ),
        ("next=/x?api_token=abc", "next=/x?api_token=[hidden]"),
    ] {
        assert_eq!(redact::query(query), hidden, "{query}");
    }
}
