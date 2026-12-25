//! Hides secrets before a recording is saved.
//!
//! A value is hidden when its name sounds secret (a JSON field, header, query parameter or route
//! parameter), or when the value itself looks like a credential, whatever its name. A URL's query
//! and fragment are checked wherever the URL appears: in a string, a header or another query.
//! Hiding too much costs an example; hiding too little leaks a secret, so the rules lean towards
//! hiding.

use serde_json::Value;

/// What a hidden value is replaced with.
pub const HIDDEN: &str = "[hidden]";

/// Parts of a name that make it secret, compared after lowercasing and removing `-` and `_`.
const SECRET_PARTS: [&str; 14] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "apikey",
    "accesskey",
    "privatekey",
    "credential",
    "cookie",
    "session",
    // PHP's session cookie is `PHPSESSID`.
    "sessid",
    "csrf",
    "xsrf",
];

/// Short names that are secret only as a whole, because as a part they'd match ordinary names
/// (`otp` is in `footprint`, `auth` in `author`). Plain `code` isn't here: it would also hide
/// error and country codes.
const SECRET_NAMES: [&str; 18] = [
    "key",
    "otp",
    "pin",
    "cvc",
    "cvv",
    "ssn",
    "signature",
    "pwd",
    "pass",
    "jwt",
    "auth",
    "authorization",
    "bearer",
    "cardnumber",
    "twofactorcode",
    "recoverycode",
    "recoverycodes",
    "verificationcode",
];

/// Prefixes of well-known keys, each with the fewest characters that follow it in a real key,
/// as the default rules of the gitleaks secret scanner have them.
const KEY_PREFIXES: [(&str, usize); 44] = [
    // Stripe
    ("sk_live_", 10),
    ("sk_test_", 10),
    ("rk_live_", 10),
    ("rk_test_", 10),
    ("whsec_", 20),
    // GitHub
    ("ghp_", 36),
    ("gho_", 36),
    ("ghu_", 36),
    ("ghs_", 36),
    ("ghr_", 36),
    ("github_pat_", 40),
    // GitLab
    ("glpat-", 20),
    ("gldt-", 20),
    ("glrt-", 20),
    // Slack
    ("xoxb-", 10),
    ("xoxp-", 10),
    ("xoxa-", 10),
    ("xoxr-", 10),
    ("xoxs-", 10),
    ("xoxe-", 10),
    ("xapp-", 10),
    // Anthropic and OpenAI
    ("sk-ant-", 20),
    ("sk-proj-", 20),
    ("sk-svcacct-", 20),
    ("sk-admin-", 20),
    ("sk-", 40),
    // Package registries
    ("npm_", 36),
    ("pypi-", 50),
    // Others
    ("hf_", 34),
    ("SG.", 40),
    ("AIza", 35),
    ("shpat_", 32),
    ("shpss_", 32),
    ("shpca_", 32),
    ("shppa_", 32),
    ("dop_v1_", 64),
    ("doo_v1_", 64),
    ("dor_v1_", 64),
    ("lin_api_", 40),
    ("sntrys_", 40),
    ("sntryu_", 64),
    ("PMAK-", 24),
    ("sq0atp-", 22),
    ("glsa_", 32),
];

/// Headers that are always secret. `Authorization` isn't in `SECRET_PARTS`, because as a JSON
/// field `auth` would also match `author`.
const SECRET_HEADERS: [&str; 3] = ["authorization", "proxy-authorization", "x-api-key"];

fn normalize(name: &str) -> String {
    name.chars()
        .filter(|character| *character != '-' && *character != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether a JSON field, query parameter or route parameter with this name holds a secret. A
/// name such as `user[pin]` or `user.pin` is checked part by part, so `pin` is found in it.
pub fn is_secret_name(name: &str) -> bool {
    let whole = normalize(name);
    SECRET_PARTS.iter().any(|part| whole.contains(part))
        || name
            .split(['[', ']', '.'])
            .map(normalize)
            .any(|part| SECRET_NAMES.contains(&part.as_str()))
}

/// Whether a header with this name holds a secret. Webhooks sign requests in headers such as
/// `X-Signature`, `Stripe-Signature` and `X-Hub-Signature-256`.
pub fn is_secret_header(name: &str) -> bool {
    let lowercase = name.to_ascii_lowercase();
    let normalized = normalize(name);
    SECRET_HEADERS.contains(&lowercase.as_str())
        || normalized.contains("auth")
        || normalized.contains("signature")
        || is_secret_name(name)
}

/// Whether a field holds when something happens rather than a secret, such as
/// `access_token_expires_at` or `tokenExpiresAt`.
fn is_time_name(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with("_at")
        || name
            .strip_suffix("At")
            .and_then(|rest| rest.chars().last())
            .is_some_and(char::is_lowercase)
}

/// Whether a value looks like a credential, whatever it's called: it starts with an
/// authorization scheme, holds a private key, or has a word that's a token or a known key.
pub fn looks_secret(value: &str) -> bool {
    let value = value.trim();
    let lowercase = value.to_ascii_lowercase();
    if ["bearer ", "basic ", "token ", "digest "]
        .iter()
        .any(|scheme| lowercase.starts_with(scheme))
    {
        return true;
    }
    if value.contains("-----BEGIN") && value.contains("PRIVATE KEY") {
        return true;
    }
    value
        .split(|character: char| {
            character.is_whitespace() || "\"'`<>,;()[]{}=&?/:".contains(character)
        })
        .any(|word| looks_like_jwt(word) || looks_like_key(word))
}

/// A key in a well-known format, such as `sk_live_…` or `ghp_…`, or a Laravel Sanctum token,
/// which is its id, a `|` and 40 or more random characters.
fn looks_like_key(word: &str) -> bool {
    let is_key_character =
        |character: char| character.is_ascii_alphanumeric() || "_-.".contains(character);
    let prefixed = KEY_PREFIXES.iter().any(|(prefix, length)| {
        word.strip_prefix(prefix).is_some_and(|rest| {
            rest.len() >= *length
                && rest.chars().all(is_key_character)
                // A name such as `sk-a_long_setting_name` isn't a key: real keys mix in
                // capitals or digits.
                && rest
                    .chars()
                    .any(|character| character.is_ascii_uppercase() || character.is_ascii_digit())
        })
    });
    // AWS access key ids are `AKIA` or `ASIA` and 16 capitals and digits.
    let aws = word.len() == 20
        && (word.starts_with("AKIA") || word.starts_with("ASIA"))
        && word
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit());
    let sanctum = word.split_once('|').is_some_and(|(id, token)| {
        !id.is_empty()
            && id.bytes().all(|byte| byte.is_ascii_digit())
            && token.len() >= 40
            && token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    });
    prefixed || aws || sanctum
}

/// A JSON Web Token: three base64url parts, the first an encoded JSON object.
fn looks_like_jwt(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    parts.len() == 3
        && value.starts_with("eyJ")
        && value.len() > 20
        && parts.iter().take(2).all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        })
}

/// Hide every secret in a JSON value, at any depth.
pub fn json(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (name, field) in fields.iter_mut() {
                // `null`, `true` and `false` can't give a secret away, so `has_password` stays.
                let can_hold_secret = !(field.is_null() || field.is_boolean());
                if is_secret_name(name) && can_hold_secret && !is_time_name(name) {
                    *field = Value::String(HIDDEN.to_owned());
                } else {
                    json(field);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(json),
        Value::String(text) if looks_secret(text) => *text = HIDDEN.to_owned(),
        Value::String(text) if text.contains(['?', '#']) => *text = urls(text),
        _ => {}
    }
}

/// The value to save for a header. `Authorization` keeps its scheme, as `Basic [hidden]`, so
/// the docs can say how to log in. A URL in a header, as `Location` and `Link` have, keeps its
/// address but has the secrets in its query hidden.
pub fn header(name: &str, value: &str) -> String {
    let lowercase = name.to_ascii_lowercase();
    if lowercase == "authorization" || lowercase == "proxy-authorization" {
        return match scheme(value) {
            Some(scheme) => format!("{scheme} {HIDDEN}"),
            None => HIDDEN.to_owned(),
        };
    }
    if is_secret_header(name) || looks_secret(value) {
        HIDDEN.to_owned()
    } else {
        urls(value)
    }
}

/// The scheme of an `Authorization` value, such as `Basic` in `Basic dXNlcjpwYXNz`. A value
/// with no credentials after a scheme has none: it might be a bare token.
pub fn scheme(value: &str) -> Option<&str> {
    let (scheme, credentials) = value.trim().split_once(' ')?;
    let is_scheme = !scheme.is_empty()
        && scheme.len() <= 32
        && scheme.starts_with(|character: char| character.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-');
    (is_scheme && !credentials.trim().is_empty()).then_some(scheme)
}

/// The query string with secret parameters hidden. A name is decoded before it's checked, so
/// `user%5Bpin%5D` is found. A value that is itself a URL, such as a `redirect`, has the
/// secrets in its own query hidden.
pub fn query(query: &str) -> String {
    query
        .split('&')
        .map(|pair| {
            let Some((name, value)) = pair.split_once('=') else {
                return pair.to_owned();
            };
            let decoded = decode(value);
            if is_secret_name(&decode(name)) || looks_secret(&decoded) {
                return format!("{name}={HIDDEN}");
            }
            // A URL written as it is keeps its spelling; an encoded one is encoded again.
            if value.contains(['?', '#']) {
                return format!("{name}={}", urls(value));
            }
            let hidden = urls(&decoded);
            if hidden == decoded {
                pair.to_owned()
            } else {
                format!("{name}={}", encode(&hidden))
            }
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// The text with the query and fragment of every URL in it passed through [`query`]. A query
/// starts at `?`, a fragment at `#` (OAuth puts tokens there), and either ends at a space, a
/// quote or an angle bracket. Only a part with a `=` in it is checked.
fn urls(text: &str) -> String {
    if !text.contains(['?', '#']) {
        return text.to_owned();
    }
    let ends_part = |character: char| character.is_whitespace() || "\"'`<>".contains(character);
    let mut hidden = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(['?', '#']) {
        let (before, part) = rest.split_at(start + 1);
        hidden.push_str(before);
        let is_query = before.ends_with('?');
        let end = part
            .find(|character: char| ends_part(character) || (is_query && character == '#'))
            .unwrap_or(part.len());
        let (part, after) = part.split_at(end);
        if part.contains('=') {
            hidden.push_str(&query(part));
        } else {
            hidden.push_str(part);
        }
        rest = after;
    }
    hidden.push_str(rest);
    hidden
}

/// Percent-encode a query value. `[` and `]` are kept, so a hidden value still reads `[hidden]`.
fn encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~[]".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The request path, with the value of every secret route parameter put back as its
/// `{name}`. `pattern` is the route's URI, such as `/reset-password/{token}`.
pub fn path(path: &str, pattern: &str, param: impl Fn(&str) -> Option<String>) -> String {
    let secrets: Vec<(String, String)> = pattern
        .split('/')
        .filter_map(|segment| segment.strip_prefix('{')?.strip_suffix('}'))
        .map(|name| name.trim_end_matches('?'))
        .filter(|name| is_secret_name(name))
        .filter_map(|name| Some((name.to_owned(), param(name)?)))
        .filter(|(_, value)| !value.is_empty())
        .collect();

    path.split('/')
        .map(|segment| {
            let decoded = decode(segment);
            secrets
                .iter()
                .find(|(_, value)| *value == decoded || *value == segment)
                .map_or_else(
                    || {
                        if looks_secret(&decoded) {
                            HIDDEN.to_owned()
                        } else {
                            segment.to_owned()
                        }
                    },
                    |(name, _)| format!("{{{name}}}"),
                )
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Percent-decode, so an encoded secret is still recognised. Invalid input is left as it is.
fn decode(text: &str) -> String {
    fn hex(byte: u8) -> Option<u8> {
        char::from(byte)
            .to_digit(16)
            .and_then(|digit| u8::try_from(digit).ok())
    }

    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = match bytes.get(index..index + 3) {
            Some([b'%', high, low]) => hex(*high).zip(hex(*low)),
            _ => None,
        };
        match (escaped, bytes[index]) {
            (Some((high, low)), _) => {
                decoded.push(high * 16 + low);
                index += 3;
                continue;
            }
            (None, b'+') => decoded.push(b' '),
            (None, byte) => decoded.push(byte),
        }
        index += 1;
    }
    String::from_utf8(decoded).unwrap_or_else(|_| text.to_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn secret_names() {
        for name in [
            "password",
            "password_confirmation",
            "currentPassword",
            "access_token",
            "refreshToken",
            "api_key",
            "API-KEY",
            "client_secret",
            "private_key",
            "session_id",
            "_csrf",
            "otp",
            "pin",
        ] {
            assert!(is_secret_name(name), "{name} should be secret");
        }
        for name in [
            "id",
            "title",
            "author",
            "footprint",
            "email",
            "keyboard",
            "spinner",
        ] {
            assert!(!is_secret_name(name), "{name} shouldn't be secret");
        }
    }

    #[test]
    fn secret_headers() {
        for name in [
            "Authorization",
            "proxy-authorization",
            "Cookie",
            "Set-Cookie",
            "X-Api-Key",
            "X-Auth-Token",
            "X-XSRF-TOKEN",
            "X-Signature",
            "Stripe-Signature",
            "X-Hub-Signature-256",
        ] {
            assert!(is_secret_header(name), "{name} should be secret");
        }
        for name in ["content-type", "accept", "location", "x-request-id"] {
            assert!(!is_secret_header(name), "{name} shouldn't be secret");
        }
    }

    #[test]
    fn hides_json_at_any_depth() {
        let mut value = json!({
            "id": 1,
            "author": "Herbert",
            "password": "hunter2",
            "user": { "api_token": "abc", "profile": { "secret": ["x", "y"] } },
            "tokens": [{ "value": "Bearer abc" }],
            "note": "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl",
            "remember_token": null,
            "has_password": true,
            "access_token_expires_at": "2026-12-22T10:00:00Z",
            "tokenExpiresAt": 1_798_000_000,
            "token_type": "Bearer",
            "pin": 1234,
        });
        json(&mut value);
        assert_eq!(
            value,
            json!({
                "id": 1,
                "author": "Herbert",
                "password": "[hidden]",
                "user": { "api_token": "[hidden]", "profile": { "secret": "[hidden]" } },
                "tokens": "[hidden]",
                "note": "[hidden]",
                "remember_token": null,
                "has_password": true,
                "access_token_expires_at": "2026-12-22T10:00:00Z",
                "tokenExpiresAt": 1_798_000_000,
                "token_type": "[hidden]",
                "pin": "[hidden]",
            })
        );
    }

    #[test]
    fn authorization_keeps_its_scheme() {
        for (value, saved) in [
            ("Bearer abc", "Bearer [hidden]"),
            ("Basic dXNlcjpwYXNz", "Basic [hidden]"),
            ("Digest username=\"a\", nonce=\"b\"", "Digest [hidden]"),
            ("AWS4-HMAC-SHA256 Credential=a", "AWS4-HMAC-SHA256 [hidden]"),
            ("Basic [hidden]", "Basic [hidden]"),
            ("sk_live_abc", "[hidden]"),
            ("[hidden]", "[hidden]"),
            ("Bearer", "[hidden]"),
            ("Bearer ", "[hidden]"),
            ("token=abc, other=1", "[hidden]"),
            ("", "[hidden]"),
        ] {
            assert_eq!(header("Authorization", value), saved, "{value}");
            assert_eq!(header("proxy-authorization", value), saved, "{value}");
        }
        assert_eq!(header("x-auth-token", "Basic abc"), "[hidden]");
    }

    #[test]
    fn hides_query_parameters() {
        assert_eq!(
            query("page=2&api_token=abc&q=dune&auth=Bearer%20xyz"),
            "page=2&api_token=[hidden]&q=dune&auth=[hidden]"
        );
    }

    #[test]
    fn hides_secret_route_parameters() {
        let param = |name: &str| (name == "token").then(|| "s3cr3t".to_owned());
        assert_eq!(
            path("/api/reset/s3cr3t", "/api/reset/{token}", param),
            "/api/reset/{token}"
        );
        let param = |name: &str| (name == "book").then(|| "7".to_owned());
        assert_eq!(
            path("/api/books/7", "/api/books/{book}", param),
            "/api/books/7"
        );
    }

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(decode("Bearer%20abc"), "Bearer abc");
        assert_eq!(decode("100%"), "100%");
        assert_eq!(decode("%zz"), "%zz");
        assert_eq!(decode("caf%C3%A9-%é"), "café-%é");
    }
}
