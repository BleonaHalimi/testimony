//! Turns a directory of recordings into the examples the docs show.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::normalize;
use crate::openapi::{self, Spec};
use crate::recording::Recording;
use crate::redact;

/// The examples for every recorded endpoint, in a stable order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Examples {
    pub endpoints: Vec<Endpoint>,
}

/// One route, with one example for each status code it answered with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Endpoint {
    pub method: String,
    /// The route pattern, such as `/api/users/{user}`.
    pub uri: String,
    pub handler: String,
    /// From an OpenAPI document, when one was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The group the docs show the endpoint in: the first tag of its OpenAPI operation. Without
    /// one, the docs group endpoints by their path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Ordered by status code. Empty for an endpoint only the OpenAPI document knows.
    pub examples: Vec<Recording>,
    /// For each status code, the fields that other recordings had and its example doesn't.
    /// Only one example is kept, so these let `check` see a field go from any response.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        with = "by_status"
    )]
    pub other_fields: BTreeMap<u16, Fields>,
}

/// A map by status code, with the codes written as strings, as JSON keys are. Serde can't read
/// a number from a key when the map is inside a `#[serde(flatten)]`, as it is in the docs
/// folder's `testimony.json`, so the keys are read as strings and then parsed.
mod by_status {
    use std::collections::BTreeMap;

    use serde::de::Error as _;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Fields;

    pub fn serialize<S: Serializer>(
        map: &BTreeMap<u16, Fields>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        map.iter()
            .map(|(status, fields)| (status.to_string(), fields))
            .collect::<BTreeMap<_, _>>()
            .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<u16, Fields>, D::Error> {
        BTreeMap::<String, Fields>::deserialize(deserializer)?
            .into_iter()
            .map(|(status, fields)| {
                let code = status
                    .parse()
                    .map_err(|_| D::Error::custom(format!("{status} isn't a status code")))?;
                Ok((code, fields))
            })
            .collect()
    }
}

/// Fields by their path, such as `data[].title`: a `.` before each name, and `[]` for any item
/// of an array.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fields {
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub request: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub response: BTreeSet<String>,
}

impl Fields {
    /// The fields of a recording's request and response bodies.
    #[must_use]
    pub fn of(recording: &Recording) -> Self {
        let mut fields = Self::default();
        if let Some(body) = &recording.request.body {
            add_paths(body, "", &mut fields.request);
        }
        add_paths(&recording.response.body, "", &mut fields.response);
        fields
    }

    fn is_empty(&self) -> bool {
        self.request.is_empty() && self.response.is_empty()
    }

    fn extend(&mut self, other: Self) {
        self.request.extend(other.request);
        self.response.extend(other.response);
    }

    fn without(&self, other: &Self) -> Self {
        Self {
            request: self.request.difference(&other.request).cloned().collect(),
            response: self.response.difference(&other.response).cloned().collect(),
        }
    }
}

fn add_paths(value: &Value, path: &str, paths: &mut BTreeSet<String>) {
    match value {
        Value::Object(fields) => {
            for (name, field) in fields {
                // A map keyed by its values could have a key for a name.
                let name = if redact::looks_secret(name) {
                    redact::HIDDEN
                } else {
                    name
                };
                let path = if path.is_empty() {
                    name.to_owned()
                } else {
                    format!("{path}.{name}")
                };
                add_paths(field, &path, paths);
                paths.insert(path);
            }
        }
        Value::Array(items) => {
            let path = format!("{path}[]");
            for item in items {
                add_paths(item, &path, paths);
            }
        }
        _ => {}
    }
}

impl Examples {
    /// Load every recording in `directory`, make it stable, and keep one example per endpoint
    /// and status code.
    ///
    /// # Errors
    ///
    /// Fails when the directory can't be read, or a file in it isn't a recording.
    pub fn load(directory: &Path) -> Result<Self, LoadError> {
        let read = |error| LoadError::Io(directory.to_owned(), error);
        let mut recordings = Vec::new();
        for entry in std::fs::read_dir(directory).map_err(read)? {
            let path = entry.map_err(read)?.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                let bytes =
                    std::fs::read(&path).map_err(|error| LoadError::Io(path.clone(), error))?;
                let recording = serde_json::from_slice(&bytes)
                    .map_err(|error| LoadError::NotARecording(path, error))?;
                recordings.push(recording);
            }
        }
        Ok(Self::from_recordings(&recordings))
    }

    /// Make each recording stable, and keep one example per endpoint and status code. The
    /// fields the other recordings had are kept too, in [`Endpoint::other_fields`].
    ///
    /// The same test suite can run in any order, so the example kept is chosen by content, not
    /// by when it was recorded: the stable recording that is first when written as JSON with
    /// its strings left out, and then, between those, when written in full.
    ///
    /// Leaving the strings out first means a value the app makes up at random, such as a slug
    /// or an order number, changes only its own field between runs. Compared in full, it would
    /// decide which of two examples is kept, and every other field would change with it. When
    /// two are the same without their strings, they're compared with their random-looking
    /// words left out, such as `TK-30VRKCB4`, and only then in full.
    #[must_use]
    pub fn from_recordings(recordings: &[Recording]) -> Self {
        type Key = (String, String, String);
        let mut chosen: BTreeMap<(String, String), BTreeMap<u16, (Key, Recording)>> =
            BTreeMap::new();
        let mut seen: BTreeMap<(String, String, u16), Fields> = BTreeMap::new();

        for recording in recordings {
            let stable = normalize::recording(&recording.without_secrets());
            let full = serde_json::to_value(&stable).unwrap_or_default();
            let key = (
                without_strings(&full).to_string(),
                without_random_words(&full).to_string(),
                full.to_string(),
            );
            seen.entry((
                stable.uri.clone(),
                stable.method.clone(),
                stable.response.status,
            ))
            .or_default()
            .extend(Fields::of(&stable));
            let examples = chosen
                .entry((stable.uri.clone(), stable.method.clone()))
                .or_default();
            let keep = examples
                .get(&stable.response.status)
                .is_none_or(|(kept, _)| key < *kept);
            if keep {
                examples.insert(stable.response.status, (key, stable));
            }
        }

        let endpoints = chosen
            .into_iter()
            .map(|((uri, method), examples)| {
                let examples: Vec<Recording> = examples
                    .into_values()
                    .map(|(_, recording)| recording)
                    .collect();
                // Handlers are the same for a route; take the one of the first example.
                let handler = examples[0].handler.clone();
                let other_fields = examples
                    .iter()
                    .filter_map(|example| {
                        let status = example.response.status;
                        let all = seen.get(&(uri.clone(), method.clone(), status))?;
                        let other = all.without(&Fields::of(example));
                        (!other.is_empty()).then_some((status, other))
                    })
                    .collect();
                Endpoint {
                    method,
                    uri,
                    handler,
                    summary: None,
                    description: None,
                    group: None,
                    examples,
                    other_fields,
                }
            })
            .collect();
        Self { endpoints }
    }

    /// Add what an OpenAPI document says. A recorded endpoint takes the summary, description and
    /// first tag of its operation; an operation no test called is added with no examples, so the docs can
    /// say it has none yet. Parameter names don't need to match: `{id}` is `{book}`.
    #[must_use]
    pub fn with_spec(mut self, spec: &Spec) -> Self {
        for operation in &spec.operations {
            let key = openapi::route_key(&operation.method, &operation.path);
            let recorded = self
                .endpoints
                .iter_mut()
                .find(|endpoint| openapi::route_key(&endpoint.method, &endpoint.uri) == key);
            match recorded {
                Some(endpoint) => {
                    endpoint.summary = endpoint.summary.take().or(operation.summary.clone());
                    endpoint.description = endpoint
                        .description
                        .take()
                        .or(operation.description.clone());
                    endpoint.group = endpoint.group.take().or(operation.tags.first().cloned());
                }
                None => self.endpoints.push(Endpoint {
                    method: operation.method.clone(),
                    uri: operation.path.clone(),
                    handler: operation.operation_id.clone().unwrap_or_default(),
                    summary: operation.summary.clone(),
                    description: operation.description.clone(),
                    group: operation.tags.first().cloned(),
                    examples: Vec::new(),
                    other_fields: BTreeMap::new(),
                }),
            }
        }
        self.endpoints
            .sort_by(|a, b| (&a.uri, &a.method).cmp(&(&b.uri, &b.method)));
        self
    }

    /// The examples as pretty JSON, ending with a newline.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut json = serde_json::to_string_pretty(self).unwrap_or_default();
        json.push('\n');
        json
    }
}

/// The JSON with every string emptied, keeping its keys, numbers, booleans and shape.
fn without_strings(value: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::String(_) => Value::String(String::new()),
        Value::Array(items) => Value::Array(items.iter().map(without_strings).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, field)| (name.clone(), without_strings(field)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The JSON with each random-looking word in its strings replaced by `*`.
fn without_random_words(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(mask_random_words(text)),
        Value::Array(items) => Value::Array(items.iter().map(without_random_words).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, field)| (name.clone(), without_random_words(field)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The text with each run of letters and digits that looks made up at random replaced by `*`:
/// six or more that mix letters and digits, as `30VRKCB4` and hashes do, or eight or more
/// capitals, as `QXWKWHCBSK` is. Words such as `Dune` or `admitted` are kept.
fn mask_random_words(text: &str) -> String {
    let looks_random = |word: &str| {
        let letters = word.bytes().filter(u8::is_ascii_alphabetic).count();
        let digits = word.bytes().filter(u8::is_ascii_digit).count();
        (word.len() >= 6 && letters > 0 && digits > 0)
            || (word.len() >= 8 && word.bytes().all(|byte| byte.is_ascii_uppercase()))
    };
    let mut masked = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, masked: &mut String| {
        if looks_random(word) {
            masked.push('*');
        } else {
            masked.push_str(word);
        }
        word.clear();
    };
    for character in text.chars() {
        if character.is_ascii_alphanumeric() {
            word.push(character);
        } else {
            flush(&mut word, &mut masked);
            masked.push(character);
        }
    }
    flush(&mut word, &mut masked);
    masked
}

/// Why recordings couldn't be loaded.
#[derive(Debug)]
pub enum LoadError {
    Io(PathBuf, io::Error),
    NotARecording(PathBuf, serde_json::Error),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(path, error) => write!(f, "can't read {}: {error}", path.display()),
            Self::NotARecording(path, error) => {
                write!(f, "{} isn't a Testimony recording: {error}", path.display())
            }
        }
    }
}

impl std::error::Error for LoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(_, error) => Some(error),
            Self::NotARecording(_, error) => Some(error),
        }
    }
}
