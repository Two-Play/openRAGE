use slint::Model;

use super::*;
use crate::util::test_support::*;

#[test]
fn a_program_shows_its_icon_once_read_and_other_files_keep_theirs() {
    let s = Scratch::new("program-icons");
    let game = s.path().join("game");
    install_app(Some(&game));
    let ui = headless();
    let items = vec![item("GTA5.exe", ItemKind::File), item("readme.txt", ItemKind::File)];
    show_items("", Location::Disk(game.clone()), items);
    let key =
        with_app(|a| key(a.game_dir.as_deref(), a.listing.as_ref().unwrap(), &a.listing.as_ref().unwrap().items[0]));
    assert!(key.ends_with("|GTA5.exe"), "{key}");
    let (known, wanted) = with_app(|a| programs(a));
    assert!(known.is_empty());
    assert_eq!(wanted.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), [key.as_str()], "only the program");

    CACHE.with(|c| c.borrow_mut().insert(key.clone(), Some(Picture::new(2, 2))));
    refresh_files(&ui, None);
    let files = ui.get_files();
    assert!(files.row_data(0).unwrap().has_picture);
    assert!(!files.row_data(1).unwrap().has_picture);

    CACHE.with(|c| c.borrow_mut().insert(key, None));
    refresh_files(&ui, None);
    assert!(!ui.get_files().row_data(0).unwrap().has_picture, "a program without an icon keeps the type's");
}

#[test]
fn a_program_without_an_icon_reads_as_none() {
    let s = Scratch::new("program-icons-none");
    let path = s.write("tool.exe", b"MZ but nothing more");
    assert!(read(&preview::PreviewSource::DiskFile(path)).is_none());
}
