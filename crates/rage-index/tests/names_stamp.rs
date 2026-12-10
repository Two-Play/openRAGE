//! New file names make the next update read every archive again.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use rage_index::Index;
use rage_rpf::rpf8_editor::empty_archive;

#[test]
fn a_new_list_of_names_reads_the_archives_again() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("names-stamp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let game = dir.join("game");
    std::fs::create_dir_all(&game).unwrap();
    std::fs::write(game.join("a.rpf"), empty_archive()).unwrap();
    let mut index = Index::open(&dir.join("index.sqlite")).unwrap();
    let update = |index: &mut Index| index.update(&game, None, &Arc::new(AtomicBool::new(false)), &mut |_| {}).unwrap();
    assert_eq!(update(&mut index).archives_indexed, 1);
    assert_eq!(update(&mut index).archives_indexed, 0);

    assert!(index.set_names_stamp("1").unwrap());
    assert_eq!(update(&mut index).archives_indexed, 1);
    assert!(!index.set_names_stamp("1").unwrap());
    assert_eq!(update(&mut index).archives_indexed, 0);

    drop(index);
    let _ = std::fs::remove_dir_all(&dir);
}
