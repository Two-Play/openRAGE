//! A scratch folder, synthetic game folders and helpers shared by the integration tests.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use rage_index::{Index, UpdateStats};

#[path = "../../../rage-rpf/tests/common/shared.rs"]
mod shared;

pub use shared::rpf7;

/// A scratch folder with the game below `game` and the index in `cache`.
pub struct Scratch(shared::Scratch);

impl Scratch {
    pub fn new() -> Self {
        Self(shared::Scratch::new())
    }

    pub fn game(&self) -> PathBuf {
        let dir = self.0.path().join("game");
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub fn index_path(&self) -> PathBuf {
        self.0.path().join("cache").join("index.sqlite")
    }

    pub fn open(&self) -> Index {
        Index::open(&self.index_path()).unwrap()
    }

    /// Writes `data` at `rel` inside the game folder.
    pub fn write(&self, rel: &str, data: &[u8]) -> PathBuf {
        self.0.write(&format!("game/{rel}"), data)
    }
}

pub fn update(index: &mut Index, game: &Path) -> UpdateStats {
    index.update(game, None, &AtomicBool::new(false), &mut |_| {}).unwrap()
}

pub fn gxt2(entries: &[(u32, &str)]) -> Vec<u8> {
    let mut out = b"2TXG".to_vec();
    out.extend((entries.len() as u32).to_le_bytes());
    let mut strings = Vec::new();
    let base = 8 + entries.len() * 8;
    for (hash, text) in entries {
        out.extend(hash.to_le_bytes());
        out.extend(((base + strings.len()) as u32).to_le_bytes());
        strings.extend(text.as_bytes());
        strings.push(0);
    }
    out.extend(strings);
    out
}

pub fn vpaths(index: &Index, query: &str) -> Vec<String> {
    index.search(query, 50, None).unwrap().hits.into_iter().map(|h| h.vpath).collect()
}
