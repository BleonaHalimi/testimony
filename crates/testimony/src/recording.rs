use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::redact;

/// One request, the response to it, and the route that handled it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recording {
    pub method: String,
    /// The route pattern, such as `/api/users/{user}`.
    pub uri: String,
    /// The path of the route's handler.
    pub handler: String,
    pub request: RecordedRequest,
    pub response: RecordedResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedRequest {
    /// The path that was requested, such as `/api/users/7`.
    pub path: String,
    pub query: Option<String>,
    pub headers: Vec<(String, String)>,
    /// The JSON body, if the request sent one.
    pub body: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

impl Recording {
    /// A copy with every secret hidden.
    #[must_use]
    pub fn without_secrets(&self) -> Self {
        let mut safe = self.clone();
        let hide_headers = |headers: &mut Vec<(String, String)>| {
            for (name, value) in headers {
                *value = redact::header(name, value);
            }
        };

        safe.request.path = redact::path(&safe.request.path, &safe.uri, |_| None);
        safe.request.query = safe.request.query.as_deref().map(redact::query);
        hide_headers(&mut safe.request.headers);
        if let Some(body) = &mut safe.request.body {
            redact::json(body);
        }
        hide_headers(&mut safe.response.headers);
        redact::json(&mut safe.response.body);
        safe
    }

    /// Save to a new file in `directory`, with every secret hidden. Tests run in parallel, so
    /// recordings never share a file.
    ///
    /// The file is written under a temporary name and then renamed, so a test process that
    /// stops halfway never leaves a half-written recording for `load` to trip on.
    pub fn save(&self, directory: &Path) -> io::Result<PathBuf> {
        static NEXT: AtomicU64 = AtomicU64::new(0);

        let mut json = serde_json::to_vec_pretty(&self.without_secrets())?;
        json.push(b'\n');

        fs::create_dir_all(directory)?;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let name = format!(
            "{nanos}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        );
        // Only `.json` files are loaded, so the temporary file is never read.
        let partial = directory.join(format!("{name}.partial"));
        let path = directory.join(format!("{name}.json"));
        let written = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)
            .and_then(|mut file| file.write_all(&json));
        if let Err(error) = written.and_then(|()| fs::rename(&partial, &path)) {
            let _ = fs::remove_file(&partial);
            return Err(error);
        }
        Ok(path)
    }
}
