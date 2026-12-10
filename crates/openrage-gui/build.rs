use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn main() {
    // The logo as the program icon in Explorer and the taskbar.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        winresource::WindowsResource::new()
            .set_icon("../../packaging/openrage.ico")
            .compile()
            .expect("Windows resources must compile");
    }
    embed_thumbs();
}

/// The asset explorer's preview pictures (`thumbs/<game>/<category>/<name>.webp`,
/// made with `openrage-gui --thumbs`) go into the program.
fn embed_thumbs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("thumbs");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files = Vec::new();
    collect_png(&root, &mut files);
    files.sort();
    let mut out = String::from("&[\n");
    for file in files {
        let rel = file.strip_prefix(&root).expect("below thumbs").to_string_lossy().replace('\\', "/");
        println!("cargo:rerun-if-changed={}", file.display());
        writeln!(out, "    ({rel:?}, include_bytes!({:?})),", file.display().to_string()).expect("string");
    }
    out.push(']');
    let dest = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("thumbs.rs");
    std::fs::write(dest, out).expect("thumbs.rs must be written");
}

fn collect_png(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            println!("cargo:rerun-if-changed={}", path.display());
            collect_png(&path, out);
        } else if path.extension().is_some_and(|e| e == "webp") {
            out.push(path);
        }
    }
}
