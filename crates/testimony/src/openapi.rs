//! Reads the operations of an OpenAPI 3 document, such as the `openapi.json` another crate
//! generates, so endpoints no test has called still appear in the docs.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

const METHODS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];

/// The operations an OpenAPI document describes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Spec {
    pub operations: Vec<Operation>,
}

/// One method on one path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    /// Upper case, such as `GET`.
    pub method: String,
    /// The full path, including the path of the first server, such as `/api/books/{id}`.
    pub path: String,
    pub operation_id: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    /// The operation's tags, in order. The docs group an endpoint under its first.
    pub tags: Vec<String>,
}

impl Spec {
    /// Read an OpenAPI document from a JSON file.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be read or isn't an OpenAPI document.
    pub fn load(path: &Path) -> Result<Self, SpecError> {
        let text =
            std::fs::read_to_string(path).map_err(|error| SpecError::Io(path.to_owned(), error))?;
        Self::from_json(&text).map_err(|reason| SpecError::NotOpenApi(path.to_owned(), reason))
    }

    /// Read an OpenAPI document from JSON text.
    ///
    /// # Errors
    ///
    /// Fails, with the reason, when the text isn't JSON, is a Swagger 2.0 document, or has no
    /// `paths` object.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let document: Value = serde_json::from_str(text).map_err(|error| {
            let first = text.trim_start().chars().next();
            if first.is_some_and(|first| first != '{' && first != '[') {
                format!(
                    "{error}. Only JSON documents are read; a YAML one needs converting to JSON first"
                )
            } else {
                error.to_string()
            }
        })?;
        if document.get("swagger").is_some() {
            return Err(
                "it's a Swagger 2.0 document, and only OpenAPI 3 documents are read".to_owned(),
            );
        }
        let paths = document
            .get("paths")
            .and_then(Value::as_object)
            .ok_or("it has no `paths` object")?;
        let prefix = server_path(&document);

        let mut operations = Vec::new();
        for (path, item) in paths {
            let Some(item) = item.as_object() else {
                continue;
            };
            let path = join(&prefix, path);
            for method in METHODS {
                let Some(operation) = item.get(method) else {
                    continue;
                };
                let text = |name: &str| {
                    operation
                        .get(name)
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                        .map(str::to_owned)
                };
                operations.push(Operation {
                    method: method.to_ascii_uppercase(),
                    path: path.clone(),
                    operation_id: text("operationId"),
                    summary: text("summary"),
                    description: text("description"),
                    tags: operation
                        .get("tags")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|tag| !tag.is_empty())
                        .map(str::to_owned)
                        .collect(),
                });
            }
        }
        // By path, then method, so the order doesn't depend on how serde_json keeps keys.
        operations.sort_by_cached_key(|operation| {
            let method = operation.method.to_ascii_lowercase();
            (
                operation.path.clone(),
                METHODS.iter().position(|known| *known == method),
            )
        });
        Ok(Self { operations })
    }
}

/// The path part of the first server's URL, such as `/api` for `https://example.com/api/`.
/// Empty when there's no server or its URL has no path.
fn server_path(document: &Value) -> String {
    let Some(url) = document.pointer("/servers/0/url").and_then(Value::as_str) else {
        return String::new();
    };
    let path = match url.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("", |start| &rest[start..]),
        None => url,
    };
    path.trim_end_matches('/').to_owned()
}

/// The server path and the operation path, unless the operation path already starts with it.
fn join(prefix: &str, path: &str) -> String {
    let path = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    if prefix.is_empty() || path == prefix || path.starts_with(&format!("{prefix}/")) {
        path
    } else {
        format!("{prefix}{path}")
    }
}

/// The key two routes share when they're the same route: the method and the path with every
/// parameter written as `{}`, since an OpenAPI document may name `{book}` as `{id}`.
#[must_use]
pub fn route_key(method: &str, path: &str) -> (String, String) {
    let mut shape = String::new();
    for segment in path.trim_end_matches('/').split('/') {
        if !shape.is_empty() || !segment.is_empty() {
            shape.push('/');
        }
        if segment.starts_with('{') && segment.ends_with('}') {
            shape.push_str("{}");
        } else {
            shape.push_str(segment);
        }
    }
    if shape.is_empty() {
        shape.push('/');
    }
    (method.to_ascii_uppercase(), shape)
}

/// Why an OpenAPI document couldn't be read.
#[derive(Debug)]
pub enum SpecError {
    Io(PathBuf, io::Error),
    NotOpenApi(PathBuf, String),
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(path, error) => write!(f, "can't read {}: {error}", path.display()),
            Self::NotOpenApi(path, reason) => {
                write!(f, "{} isn't an OpenAPI document: {reason}", path.display())
            }
        }
    }
}

impl std::error::Error for SpecError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(_, error) => Some(error),
            Self::NotOpenApi(..) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_operations() {
        let spec = Spec::from_json(
            r#"{
                "openapi": "3.1.0",
                "servers": [{ "url": "https://bookshelf.test/api/" }],
                "paths": {
                    "/books/{id}": {
                        "parameters": [],
                        "get": { "operationId": "showBook", "summary": " Show a book ", "tags": ["Library", " ", "Books"] },
                        "delete": { "description": "Removes it." }
                    },
                    "/api/me": { "get": {} }
                }
            }"#,
        )
        .unwrap();
        assert_eq!(
            spec.operations,
            vec![
                Operation {
                    method: "GET".to_owned(),
                    path: "/api/books/{id}".to_owned(),
                    operation_id: Some("showBook".to_owned()),
                    summary: Some("Show a book".to_owned()),
                    description: None,
                    tags: vec!["Library".to_owned(), "Books".to_owned()],
                },
                Operation {
                    method: "DELETE".to_owned(),
                    path: "/api/books/{id}".to_owned(),
                    operation_id: None,
                    summary: None,
                    description: Some("Removes it.".to_owned()),
                    tags: vec![],
                },
                Operation {
                    method: "GET".to_owned(),
                    path: "/api/me".to_owned(),
                    operation_id: None,
                    summary: None,
                    description: None,
                    tags: vec![],
                },
            ]
        );
    }

    #[test]
    fn server_paths() {
        let path = |url: &str| server_path(&serde_json::json!({ "servers": [{ "url": url }] }));
        assert_eq!(path("https://example.com"), "");
        assert_eq!(path("https://example.com/"), "");
        assert_eq!(path("https://example.com/api/v1"), "/api/v1");
        assert_eq!(path("/api"), "/api");
        assert_eq!(server_path(&serde_json::json!({})), "");
    }

    #[test]
    fn route_keys_ignore_parameter_names() {
        assert_eq!(
            route_key("get", "/api/books/{book}"),
            route_key("GET", "/api/books/{id}/")
        );
        assert_ne!(
            route_key("GET", "/api/books/{book}"),
            route_key("GET", "/api/books/new")
        );
        assert_eq!(route_key("GET", "/").1, "/");
    }

    #[test]
    fn rejects_other_json() {
        assert!(Spec::from_json("{}").is_err());
        assert!(Spec::from_json("not json").is_err());
    }
}
