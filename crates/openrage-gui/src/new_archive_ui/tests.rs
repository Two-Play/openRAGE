use super::*;
use crate::util::test_support::*;
use openrage_app::new_archive::Placement;

#[test]
fn a_packed_folder_is_named_after_it() {
    assert_eq!(packed_name(Path::new("/tmp/my mod")), "my mod.rpf");
    assert_eq!(packed_name(Path::new("/tmp/dlc.RPF")), "dlc.RPF");
    assert_eq!(packed_name(Path::new("/tmp/x.ydr")), "x.ydr.rpf");
    assert_eq!(packed_name(Path::new("/")), "new.rpf");
}

#[test]
fn a_name_without_extension_gets_rpf_unless_that_file_exists() {
    let s = Scratch::new("rpfext");
    assert_eq!(with_rpf_extension(s.path().join("a.rpf")), s.path().join("a.rpf"));
    assert_eq!(with_rpf_extension(s.path().join("a.txt")), s.path().join("a.txt"));
    assert_eq!(with_rpf_extension(s.path().join("a")), s.path().join("a.rpf"));
    s.write("b.rpf", b"");
    assert_eq!(with_rpf_extension(s.path().join("b")), s.path().join("b"));
}

#[test]
fn the_dialogs_start_in_the_listed_folder_preferring_the_mods_folder() {
    let s = game_folder();
    let game = game_path(&s);
    s.write("game/update/x.txt", b"");
    s.write("game/x64/a.txt", b"");
    assert_eq!(start_dir(&game, ""), game);
    assert_eq!(start_dir(&game, "update"), game.join("update"));
    // Only the mods folder has it, or both have it: the mods folder.
    assert_eq!(start_dir(&game, "x64"), game.join("mods/x64"));
    assert_eq!(start_dir(&game, "X64"), game.join("mods/x64"));
    assert_eq!(start_dir(&game, "mods/x64"), game.join("mods/x64"));
    assert_eq!(start_dir(&game, "mods"), game.join("mods"));
}

#[test]
fn inside_an_archive_the_dialogs_start_next_to_it() {
    let s = game_folder();
    let game = game_path(&s);
    s.write("game/update/update.rpf", &sample_archive());
    assert_eq!(start_dir(&game, "common.rpf/data"), game);
    assert_eq!(start_dir(&game, "update/update.rpf/x64/data"), game.join("update"));
    assert_eq!(start_dir(&game, "x64/dlc.rpf/a/b.ytd"), game.join("mods/x64"));
    // Search results, history and the like: the game folder.
    assert_eq!(start_dir(&game, browser::HISTORY_PATH), game);
}

#[test]
fn the_status_says_where_a_standalone_archive_went() {
    let created = Created {
        path: PathBuf::from("/tmp/out/a.rpf"),
        placement: Placement::File(PathBuf::from("/tmp/out/a.rpf")),
        files: 3,
        folders: 2,
        bytes: 4096,
    };
    let msg = created_message(&created, None);
    assert!(msg.starts_with("Created /tmp/out/a.rpf"), "{msg}");
    assert!(msg.contains("outside the game folder"), "{msg}");
    let msg = created_message(&created, Some(Instant::now()));
    assert!(msg.starts_with("Packed 3 file(s) and 2 folder(s) into /tmp/out/a.rpf"), "{msg}");
}

#[test]
fn a_new_archive_in_the_mods_folder_is_shown_and_selected() {
    let s = game_folder();
    let game = game_path(&s);
    install_app(Some(&game));
    let ui = headless();
    open_listing(&game, "");
    let result = new_archive::create(Some(&game), &game.join("x64/new.rpf"), None, true, "Created archive new.rpf");
    show_created(&ui, result, None);
    assert!(game.join("mods/x64/new.rpf").is_file());
    assert_eq!(with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone())).as_deref(), Some("x64"));
    assert_eq!(with_app(|a| a.selected), Some(index_of("new.rpf")));
    assert!(ui.get_mods_overlay());
    assert!(ui.get_can_undo());
    let status = ui.get_status().to_string();
    assert!(status.starts_with("Created ") && !status.contains("outside"), "{status}");
}

#[test]
fn a_failure_shows_as_an_error() {
    let s = game_folder();
    let game = game_path(&s);
    install_app(Some(&game));
    let ui = headless();
    let result = new_archive::create(Some(&game), &game.join("x64/new.txt"), None, true, "x");
    show_created(&ui, result, None);
    let err = ui.get_status_error().to_string();
    assert!(err.starts_with("Creating the archive failed"), "{err}");
}
