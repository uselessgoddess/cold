//! `std::fs`, with the path kept in the error, plus the two questions this
//! harness actually asks a directory: what is in it, and is it out of date.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::de::DeserializeOwned;

use crate::{Error, Result};

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error {
    let path = path.to_path_buf();
    move |source| Error::Io { path, source }
}

pub fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(io(path))
}

pub fn write(path: &Path, contents: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        create_dir(parent)?;
    }
    std::fs::write(path, contents).map_err(io(path))
}

pub fn create_dir(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path).map_err(io(path))
}

pub fn read_toml<T: DeserializeOwned>(path: &Path) -> Result<T> {
    toml::from_str(&read(path)?).map_err(|source| Error::Toml { path: path.to_path_buf(), source })
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    json::from_str(&read(path)?).map_err(|source| Error::Json { path: path.to_path_buf(), source })
}

pub fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = json::to_string_pretty(value)
        .map_err(|source| Error::Json { path: path.to_path_buf(), source })?;
    write(path, &format!("{text}\n"))
}

/// What is in a directory, sorted, because two machines that disagree on the
/// order of a core's sources are two machines that build different things.
pub fn entries(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> =
        std::fs::read_dir(dir).map_err(io(dir))?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    out.sort();
    Ok(out)
}

pub fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().and_then(|m| m.modified()).ok()
}

/// Is `target` out of date: missing, or older than something it was made from?
/// An input that is not there counts as newer, because a build whose source
/// vanished is not something to keep trusting.
pub fn stale(target: &Path, inputs: impl IntoIterator<Item = PathBuf>) -> bool {
    let Some(built) = modified(target) else { return true };
    inputs.into_iter().any(|i| modified(&i).is_none_or(|m| m > built))
}

/// The newest modification time anywhere under a directory, used as a stamp for
/// the headers a compile depends on but does not name.
pub fn newest(dir: &Path) -> Option<SystemTime> {
    let mut stack = vec![dir.to_path_buf()];
    let mut newest = None;
    while let Some(d) = stack.pop() {
        for path in entries(&d).unwrap_or_default() {
            if path.is_dir() {
                stack.push(path);
            } else if let Some(t) = modified(&path) {
                newest = newest.max(Some(t));
            }
        }
    }
    newest
}
