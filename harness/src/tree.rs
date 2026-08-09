//! A small repository, for the tests that need one to look at.
//!
//! Several things this harness does are decisions about a directory tree --
//! which programs a suite has, whether the two event tables agree, whether a
//! liberty file is present -- and the honest way to test those is to build a
//! tree and point the function at it.

use std::path::{Path, PathBuf};

pub struct Tree(tempfile::TempDir);

impl Tree {
    pub fn new() -> Tree {
        Tree(tempfile::TempDir::new().unwrap())
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }

    /// Write a file, creating the directories above it. Returns the full path.
    pub fn write(&self, rel: &str, contents: &str) -> PathBuf {
        let path = self.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
        path
    }

    pub fn dir(&self, rel: &str) -> PathBuf {
        let path = self.path().join(rel);
        std::fs::create_dir_all(&path).unwrap();
        path
    }
}
