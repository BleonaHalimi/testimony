//! What changed between two versions of the examples, in words a reviewer can act on.

use std::collections::BTreeMap;
use std::fmt;

use serde_json::Value;

use crate::examples::{Endpoint, Examples, Fields};
use crate::recording::{BodyFormat, Recording};

/// One difference between the old examples and the new.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Change {
    pub method: String,
    pub uri: String,
    /// The status of the example that changed; `None` when the whole endpoint did.
    pub status: Option<u16>,
    pub kind: ChangeKind,
}

/// What changed. New kinds may be added in a minor release.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChangeKind {
    EndpointAdded,
    EndpointRemoved,
    ExampleAdded,
    ExampleRemoved,
    /// A field, by its path such as `data[0].title`.
    FieldAdded(Part, String),
    FieldRemoved(Part, String),
    FieldRenamed(Part, String, String),
    /// A field the example doesn't have but another recording of the same status did, by its
    /// path such as `data[].title`.
    OtherFieldAdded(Part, String),
    OtherFieldRemoved(Part, String),
    ValueChanged(Part, String),
    HeaderAdded(Part, String),
    HeaderRemoved(Part, String),
    HeaderChanged(Part, String),
    /// The example requested another path, such as `/api/books/dune` for `/api/books/emma`.
    PathChanged,
    QueryChanged,
    /// The request body is sent another way, such as a form where it was JSON.
    BodyFormatChanged(BodyFormat, BodyFormat),
    /// The summary, description, group or handler.
    DetailsChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Request,
    Response,
}

impl Part {
    fn word(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::Response => "response",
        }
    }
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.method, self.uri)?;
        if let Some(status) = self.status {
            write!(f, " ({status})")?;
        }
        f.write_str(": ")?;
        match &self.kind {
            ChangeKind::EndpointAdded => f.write_str("new endpoint"),
            ChangeKind::EndpointRemoved => f.write_str("no longer in the docs"),
            ChangeKind::ExampleAdded => f.write_str("new example"),
            ChangeKind::ExampleRemoved => f.write_str("this response is no longer recorded"),
            ChangeKind::FieldAdded(part, path) => {
                write!(f, "the {} has a new field `{path}`", part.word())
            }
            ChangeKind::FieldRemoved(part, path) => {
                write!(f, "the {} field `{path}` is gone", part.word())
            }
            ChangeKind::FieldRenamed(part, old, new) => {
                write!(
                    f,
                    "the {} field `{old}` was renamed to `{new}`",
                    part.word()
                )
            }
            ChangeKind::OtherFieldAdded(part, path) => {
                write!(
                    f,
                    "the {} in another test has a new field `{path}`",
                    part.word()
                )
            }
            ChangeKind::OtherFieldRemoved(part, path) => {
                write!(
                    f,
                    "the {} field `{path}`, seen in another test, is gone",
                    part.word()
                )
            }
            ChangeKind::ValueChanged(part, path) if path.is_empty() => {
                write!(f, "the {} body changed", part.word())
            }
            ChangeKind::ValueChanged(part, path) => {
                write!(
                    f,
                    "the {} field `{path}` has a different value",
                    part.word()
                )
            }
            ChangeKind::HeaderAdded(part, name) => {
                write!(f, "the {} has a new header `{name}`", part.word())
            }
            ChangeKind::HeaderRemoved(part, name) => {
                write!(f, "the {} header `{name}` is gone", part.word())
            }
            ChangeKind::HeaderChanged(part, name) => {
                write!(
                    f,
                    "the {} header `{name}` has a different value",
                    part.word()
                )
            }
            ChangeKind::PathChanged => f.write_str("the request path changed"),
            ChangeKind::QueryChanged => f.write_str("the query string changed"),
            ChangeKind::BodyFormatChanged(old, new) => write!(
                f,
                "the request body is sent as {} where it was sent as {}",
                format_words(*new),
                format_words(*old)
            ),
            ChangeKind::DetailsChanged => {
                f.write_str("its summary, description, group or handler changed")
            }
        }
    }
}

fn format_words(format: BodyFormat) -> &'static str {
    match format {
        BodyFormat::Json => "JSON",
        BodyFormat::Form => "a form",
        BodyFormat::Multipart => "a multipart upload",
        BodyFormat::Unrecorded => "a body Testimony doesn't record",
    }
}

/// Every difference from `old` to `new`, ordered by endpoint and status.
#[must_use]
pub fn compare(old: &Examples, new: &Examples) -> Vec<Change> {
    let index = |examples: &Examples| -> BTreeMap<(String, String), Endpoint> {
        examples
            .endpoints
            .iter()
            .map(|endpoint| {
                (
                    (endpoint.uri.clone(), endpoint.method.clone()),
                    endpoint.clone(),
                )
            })
            .collect()
    };
    let (old, new) = (index(old), index(new));
    let mut changes = Vec::new();

    let keys: std::collections::BTreeSet<_> = old.keys().chain(new.keys()).cloned().collect();
    for key in keys {
        let (uri, method) = key.clone();
        let change = |status, kind| Change {
            method: method.clone(),
            uri: uri.clone(),
            status,
            kind,
        };
        match (old.get(&key), new.get(&key)) {
            (Some(_), None) => changes.push(change(None, ChangeKind::EndpointRemoved)),
            (None, Some(_)) => changes.push(change(None, ChangeKind::EndpointAdded)),
            (Some(before), Some(after)) => {
                let details = |endpoint: &Endpoint| {
                    (
                        endpoint.summary.clone(),
                        endpoint.description.clone(),
                        endpoint.group.clone(),
                        endpoint.handler.clone(),
                    )
                };
                if details(before) != details(after) {
                    changes.push(change(None, ChangeKind::DetailsChanged));
                }
                let (before_fields, after_fields) = (&before.other_fields, &after.other_fields);
                let by_status = |endpoint: &Endpoint| -> BTreeMap<u16, Recording> {
                    endpoint
                        .examples
                        .iter()
                        .map(|example| (example.response.status, example.clone()))
                        .collect()
                };
                let (before, after) = (by_status(before), by_status(after));
                let statuses: std::collections::BTreeSet<u16> =
                    before.keys().chain(after.keys()).copied().collect();
                for status in statuses {
                    match (before.get(&status), after.get(&status)) {
                        (Some(_), None) => {
                            changes.push(change(Some(status), ChangeKind::ExampleRemoved));
                        }
                        (None, Some(_)) => {
                            changes.push(change(Some(status), ChangeKind::ExampleAdded));
                        }
                        (Some(before), Some(after)) => {
                            let other = other_field_changes(
                                (before, before_fields.get(&status)),
                                (after, after_fields.get(&status)),
                            );
                            for kind in example_changes(before, after).into_iter().chain(other) {
                                changes.push(change(Some(status), kind));
                            }
                        }
                        (None, None) => {}
                    }
                }
            }
            (None, None) => {}
        }
    }
    changes
}

fn example_changes(before: &Recording, after: &Recording) -> Vec<ChangeKind> {
    let mut changes = Vec::new();
    if before.request.path != after.request.path {
        changes.push(ChangeKind::PathChanged);
    }
    if before.request.query != after.request.query {
        changes.push(ChangeKind::QueryChanged);
    }
    if before.request.body_format != after.request.body_format {
        changes.push(ChangeKind::BodyFormatChanged(
            before.request.body_format,
            after.request.body_format,
        ));
    }
    header_changes(
        Part::Request,
        &before.request.headers,
        &after.request.headers,
        &mut changes,
    );
    let null = Value::Null;
    json_changes(
        Part::Request,
        "",
        before.request.body.as_ref().unwrap_or(&null),
        after.request.body.as_ref().unwrap_or(&null),
        &mut changes,
    );
    header_changes(
        Part::Response,
        &before.response.headers,
        &after.response.headers,
        &mut changes,
    );
    json_changes(
        Part::Response,
        "",
        &before.response.body,
        &after.response.body,
        &mut changes,
    );
    changes
}

/// The fields other recordings had that came or went. A field the example itself has, or had,
/// is left to [`example_changes`], so no change is reported twice.
fn other_field_changes(
    (before, before_other): (&Recording, Option<&Fields>),
    (after, after_other): (&Recording, Option<&Fields>),
) -> Vec<ChangeKind> {
    let (before_own, after_own) = (Fields::of(before), Fields::of(after));
    let all = |own: &Fields, other: Option<&Fields>| {
        let mut all = own.clone();
        if let Some(other) = other {
            all.request.extend(other.request.iter().cloned());
            all.response.extend(other.response.iter().cloned());
        }
        all
    };
    let (before_all, after_all) = (all(&before_own, before_other), all(&after_own, after_other));

    let mut changes = Vec::new();
    for (part, old, new, old_own, new_own) in [
        (
            Part::Request,
            &before_all.request,
            &after_all.request,
            &before_own.request,
            &after_own.request,
        ),
        (
            Part::Response,
            &before_all.response,
            &after_all.response,
            &before_own.response,
            &after_own.response,
        ),
    ] {
        for path in old.difference(new).filter(|path| !old_own.contains(*path)) {
            changes.push(ChangeKind::OtherFieldRemoved(part, path.clone()));
        }
        for path in new.difference(old).filter(|path| !new_own.contains(*path)) {
            changes.push(ChangeKind::OtherFieldAdded(part, path.clone()));
        }
    }
    changes
}

fn header_changes(
    part: Part,
    before: &[(String, String)],
    after: &[(String, String)],
    changes: &mut Vec<ChangeKind>,
) {
    let collect = |headers: &[(String, String)]| -> BTreeMap<String, Vec<String>> {
        let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (name, value) in headers {
            map.entry(name.to_ascii_lowercase())
                .or_default()
                .push(value.clone());
        }
        map
    };
    let (before, after) = (collect(before), collect(after));
    for name in before
        .keys()
        .chain(after.keys())
        .collect::<std::collections::BTreeSet<_>>()
    {
        match (before.get(name), after.get(name)) {
            (Some(_), None) => changes.push(ChangeKind::HeaderRemoved(part, name.clone())),
            (None, Some(_)) => changes.push(ChangeKind::HeaderAdded(part, name.clone())),
            (Some(old), Some(new)) if old != new => {
                changes.push(ChangeKind::HeaderChanged(part, name.clone()));
            }
            _ => {}
        }
    }
}

fn json_changes(
    part: Part,
    path: &str,
    before: &Value,
    after: &Value,
    changes: &mut Vec<ChangeKind>,
) {
    match (before, after) {
        (Value::Object(old), Value::Object(new)) => {
            // Sorted, so the order doesn't depend on how serde_json keeps keys.
            let (old_keys, new_keys) = (sorted_keys(old), sorted_keys(new));
            let removed: Vec<&String> = old_keys
                .iter()
                .copied()
                .filter(|key| !new.contains_key(*key))
                .collect();
            let mut added: Vec<&String> = new_keys
                .into_iter()
                .filter(|key| !old.contains_key(*key))
                .collect();

            for key in old_keys.into_iter().filter(|key| new.contains_key(*key)) {
                json_changes(part, &field(path, key), &old[key], &new[key], changes);
            }
            for key in removed {
                // A field that's gone while a new one holds the same value was renamed.
                let renamed = added.iter().position(|new_key| new[*new_key] == old[key]);
                match renamed {
                    Some(position) => {
                        let new_key = added.remove(position);
                        changes.push(ChangeKind::FieldRenamed(
                            part,
                            field(path, key),
                            field(path, new_key),
                        ));
                    }
                    None => changes.push(ChangeKind::FieldRemoved(part, field(path, key))),
                }
            }
            for key in added {
                changes.push(ChangeKind::FieldAdded(part, field(path, key)));
            }
        }
        (Value::Array(old), Value::Array(new)) => {
            for (index, (old, new)) in old.iter().zip(new).enumerate() {
                json_changes(part, &format!("{path}[{index}]"), old, new, changes);
            }
            for index in new.len()..old.len() {
                changes.push(ChangeKind::FieldRemoved(part, format!("{path}[{index}]")));
            }
            for index in old.len()..new.len() {
                changes.push(ChangeKind::FieldAdded(part, format!("{path}[{index}]")));
            }
        }
        (old, new) if old != new => changes.push(ChangeKind::ValueChanged(part, path.to_owned())),
        _ => {}
    }
}

fn sorted_keys(map: &serde_json::Map<String, Value>) -> Vec<&String> {
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    keys
}

fn field(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::recording::{RecordedRequest, RecordedResponse};

    fn examples(body: Value) -> Examples {
        Examples {
            endpoints: vec![Endpoint {
                method: "GET".to_owned(),
                uri: "/api/books/{book}".to_owned(),
                handler: "show_book".to_owned(),
                summary: None,
                description: None,
                group: None,
                other_fields: Default::default(),
                examples: vec![Recording {
                    method: "GET".to_owned(),
                    uri: "/api/books/{book}".to_owned(),
                    handler: "show_book".to_owned(),
                    request: RecordedRequest {
                        path: "/api/books/1".to_owned(),
                        query: None,
                        headers: vec![],
                        body: None,
                        body_format: Default::default(),
                    },
                    response: RecordedResponse {
                        status: 200,
                        headers: vec![("content-type".to_owned(), "application/json".to_owned())],
                        body,
                    },
                }],
            }],
        }
    }

    fn messages(old: Value, new: Value) -> Vec<String> {
        compare(&examples(old), &examples(new))
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn same_examples_have_no_changes() {
        assert!(messages(json!({ "id": 1 }), json!({ "id": 1 })).is_empty());
    }

    #[test]
    fn a_renamed_field() {
        assert_eq!(
            messages(
                json!({ "data": { "id": 1, "title": "Dune" } }),
                json!({ "data": { "id": 1, "name": "Dune" } })
            ),
            [
                "GET /api/books/{book} (200): the response field `data.title` was renamed to `data.name`"
            ]
        );
    }

    #[test]
    fn added_removed_and_changed_fields() {
        assert_eq!(
            messages(
                json!({ "id": 1, "title": "Dune", "tags": ["a"] }),
                json!({ "id": "1", "year": 1965, "tags": ["a", "b"] })
            ),
            [
                "GET /api/books/{book} (200): the response field `id` has a different value",
                "GET /api/books/{book} (200): the response has a new field `tags[1]`",
                "GET /api/books/{book} (200): the response field `title` is gone",
                "GET /api/books/{book} (200): the response has a new field `year`",
            ]
        );
    }

    /// Only one example is kept, so a field another test saw is compared by its path.
    #[test]
    fn fields_other_tests_saw() {
        let fields = |paths: &[&str]| Fields {
            request: std::collections::BTreeSet::new(),
            response: paths.iter().map(|path| (*path).to_owned()).collect(),
        };
        let mut old = examples(json!({ "id": 1 }));
        old.endpoints[0]
            .other_fields
            .insert(200, fields(&["author", "author.name", "tags"]));
        let mut new = examples(json!({ "id": 1, "tags": [] }));
        new.endpoints[0]
            .other_fields
            .insert(200, fields(&["author", "author.full_name"]));
        let found: Vec<String> = compare(&old, &new)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            found,
            [
                "GET /api/books/{book} (200): the response has a new field `tags`",
                "GET /api/books/{book} (200): the response field `author.name`, seen in another test, is gone",
                "GET /api/books/{book} (200): the response in another test has a new field `author.full_name`",
            ]
        );
        assert!(compare(&new, &new).is_empty());
    }

    #[test]
    fn endpoints_and_examples() {
        let old = examples(json!({}));
        let mut new = old.clone();
        new.endpoints[0].examples[0].response.status = 404;
        new.endpoints[0].examples[0]
            .response
            .headers
            .push(("location".to_owned(), "/x".to_owned()));
        let mut moved = new.endpoints[0].clone();
        moved.uri = "/api/books".to_owned();
        new.endpoints.push(moved);
        let found: Vec<String> = compare(&old, &new)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            found,
            [
                "GET /api/books: new endpoint",
                "GET /api/books/{book} (200): this response is no longer recorded",
                "GET /api/books/{book} (404): new example",
            ]
        );
    }
}
