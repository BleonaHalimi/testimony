use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One response, and the route that produced it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recording {
    pub method: String,
    /// The route pattern, such as `/api/users/{user}`.
    pub uri: String,
    /// The path of the route's handler.
    pub handler: String,
    pub status: u16,
    pub body: Value,
}

impl Recording {
    /// Save to a new file in `directory`. Tests run in parallel, so recordings never share one.
    pub(crate) fn save(&self, directory: &Path) -> io::Result<PathBuf> {
        static NEXT: AtomicU64 = AtomicU64::new(0);

        fs::create_dir_all(directory)?;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let path = directory.join(format!(
            "{nanos}-{}-{}.json",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));

        let mut json = serde_json::to_vec_pretty(self)?;
        json.push(b'\n');
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?
            .write_all(&json)?;
        Ok(path)
    }
}
