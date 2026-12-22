//! Hides secrets before a recording is saved.
//!
//! A value is hidden when its name sounds secret (a JSON field, header, query parameter or route
//! parameter), or when the value itself looks like a credential, whatever its name. Hiding too
//! much costs an example; hiding too little leaks a secret, so the rules lean towards hiding.

use serde_json::Value;

/// What a hidden value is replaced with.
pub const HIDDEN: &str = "[hidden]";

/// Parts of a name that make it secret, compared after lowercasing and removing `-` and `_`.
const SECRET_PARTS: [&str; 13] = [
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
    "csrf",
    "xsrf",
];

/// Short names that are secret only as a whole, because as a part they'd match ordinary names
/// (`otp` is in `footprint`).
const SECRET_NAMES: [&str; 7] = ["key", "otp", "pin", "cvc", "cvv", "ssn", "signature"];

/// Headers that are always secret. `Authorization` isn't in `SECRET_PARTS`, because as a JSON
/// field `auth` would also match `author`.
const SECRET_HEADERS: [&str; 3] = ["authorization", "proxy-authorization", "x-api-key"];

fn normalize(name: &str) -> String {
    name.chars()
        .filter(|character| *character != '-' && *character != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether a JSON field, query parameter or route parameter with this name holds a secret.
pub fn is_secret_name(name: &str) -> bool {
    let name = normalize(name);
    SECRET_NAMES.contains(&name.as_str()) || SECRET_PARTS.iter().any(|part| name.contains(part))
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

/// Whether a value looks like a credential, whatever it's called.
pub fn looks_secret(value: &str) -> bool {
    let value = value.trim();
    let lowercase = value.to_ascii_lowercase();
    if ["bearer ", "basic ", "token ", "digest "]
        .iter()
        .any(|scheme| lowercase.starts_with(scheme))
    {
        return true;
    }
    looks_like_jwt(value)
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
        _ => {}
    }
}

/// The value to save for a header.
pub fn header(name: &str, value: &str) -> String {
    if is_secret_header(name) || looks_secret(value) {
        HIDDEN.to_owned()
    } else {
        value.to_owned()
    }
}

/// The query string with secret parameters hidden.
pub fn query(query: &str) -> String {
    query
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((name, value)) if is_secret_name(name) || looks_secret(&decode(value)) => {
                format!("{name}={HIDDEN}")
            }
            _ => pair.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("&")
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
