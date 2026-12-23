//! Turns a directory of recordings into the examples the docs show.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::normalize;
use crate::openapi::{self, Spec};
use crate::recording::Recording;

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

    /// Make each recording stable, and keep one example per endpoint and status code.
    ///
    /// The same test suite can run in any order, so the example kept is chosen by content, not
    /// by when it was recorded: the stable recording that is first when written as JSON with
    /// its strings left out, and then, between those, when written in full.
    ///
    /// Leaving the strings out first means a value the app makes up at random, such as a slug
    /// or an order number, changes only its own field between runs. Compared in full, it would
    /// decide which of two examples is kept, and every other field would change with it.
    #[must_use]
    pub fn from_recordings(recordings: &[Recording]) -> Self {
        type Key = (String, String);
        let mut chosen: BTreeMap<(String, String), BTreeMap<u16, (Key, Recording)>> =
            BTreeMap::new();

        for recording in recordings {
            let stable = normalize::recording(&recording.without_secrets());
            let full = serde_json::to_value(&stable).unwrap_or_default();
            let key = (without_strings(&full).to_string(), full.to_string());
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
                Endpoint {
                    method,
                    uri,
                    handler,
                    summary: None,
                    description: None,
                    group: None,
                    examples,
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
