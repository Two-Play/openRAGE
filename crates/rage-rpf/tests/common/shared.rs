//! A scratch folder and synthetic RPF7 archives. Shared by the integration
//! tests of rage-rpf, rage-mods and rage-index (the others include this file
//! with `#[path]`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use rage_rpf::ArchiveWriter;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A unique folder below the build's temp directory, removed on drop.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let name = format!("{}-{}-{n}", env!("CARGO_PKG_NAME"), std::process::id());
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Writes `data` at `rel` (parts split at `/`), creating folders.
    pub fn write(&self, rel: &str, data: &[u8]) -> PathBuf {
        let mut path = self.0.clone();
        rel.split('/').for_each(|p| path.push(p));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, data).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// An RPF7 archive holding the given files (paths may contain `/`).
pub fn rpf7(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = ArchiveWriter::new();
    for (path, data) in files {
        w.add_file(path, data.to_vec()).unwrap();
    }
    w.build().unwrap()
}
