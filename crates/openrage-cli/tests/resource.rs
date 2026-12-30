//! `openrage resource unpack` and `pack` on a file made for the test.

use std::path::Path;
use std::process::{Command, Output};

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_openrage")).current_dir(dir).args(args).output().unwrap()
}

#[test]
fn a_resource_is_unpacked_changed_and_packed_again() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("resource-cli");
    std::fs::create_dir_all(&dir).unwrap();
    // RSC8, version 0x51 with pages stored as they are, 32 virtual and 16 physical bytes.
    let mut file = b"RSC8".to_vec();
    file.extend(0x1F51_u32.to_le_bytes());
    file.extend(0x25_u32.to_le_bytes());
    file.extend(0x11_u32.to_le_bytes());
    file.extend([7u8; 48]);
    std::fs::write(dir.join("a.ypt"), &file).unwrap();

    assert!(run(&dir, &["resource", "unpack", "a.ypt", "--out", "a.raw"]).status.success());
    let mut pages = std::fs::read(dir.join("a.raw")).unwrap();
    assert_eq!(pages, [7u8; 48]);
    pages[0] = 9;
    std::fs::write(dir.join("a.raw"), &pages).unwrap();
    assert!(run(&dir, &["resource", "pack", "a.raw", "--out", "b.ypt"]).status.success());

    assert!(run(&dir, &["resource", "unpack", "b.ypt", "--out", "b.raw"]).status.success());
    assert_eq!(std::fs::read(dir.join("b.raw")).unwrap(), pages);
    assert!(!run(&dir, &["resource", "unpack", "b.ypt", "--out", "b.ypt"]).status.success(), "input kept");

    std::fs::write(dir.join("a.raw"), &pages[..32]).unwrap();
    let short = run(&dir, &["resource", "pack", "a.raw", "--out", "c.ypt"]);
    assert!(String::from_utf8_lossy(&short.stderr).contains("the flags ask for 48"));
}
