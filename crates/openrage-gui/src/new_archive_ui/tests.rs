use super::*;
use crate::util::test_support::*;
use openrage_app::new_archive::Placement;

#[test]
fn a_packed_folder_is_named_after_it() {
    assert_eq!(packed_name(Path::new("/tmp/my mod"), "rpf"), "my mod.rpf");
    assert_eq!(packed_name(Path::new("/tmp/dlc.RPF"), "rpf"), "dlc.RPF");
    assert_eq!(packed_name(Path::new("/tmp/x.ydr"), "rpf"), "x.ydr.rpf");
    assert_eq!(packed_name(Path::new("/"), "rpf"), "new.rpf");
}

#[test]
fn a_name_without_extension_gets_rpf_unless_that_file_exists() {
    let s = Scratch::new("rpfext");
    assert_eq!(with_extension(s.path().join("a.rpf"), "rpf"), s.path().join("a.rpf"));
    assert_eq!(with_extension(s.path().join("a.txt"), "rpf"), s.path().join("a.txt"));
    assert_eq!(with_extension(s.path().join("a"), "rpf"), s.path().join("a.rpf"));
    s.write("b.rpf", b"");
    assert_eq!(with_extension(s.path().join("b"), "rpf"), s.path().join("b"));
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

#[test]
fn new_and_packed_archives_wait_for_a_running_task() {
    let s = game_folder();
    let game = game_path(&s);
    s.write("source/a.txt", b"a");
    install_app(Some(&game));
    let ui = headless();
    set_busy(&ui, true, "Installing…".into());
    create_empty(&ui, Some(game.clone()), game.join("new.rpf"));
    assert_eq!(ui.get_status(), mods_ui::WAIT_FOR_TASK);
    ui.set_status("".into());
    pack(&ui, Some(game.clone()), s.path().join("source"), game.join("packed.rpf"));
    assert_eq!(ui.get_status(), mods_ui::WAIT_FOR_TASK);
    for rel in ["new.rpf", "packed.rpf", "mods/new.rpf", "mods/packed.rpf"] {
        assert!(!game.join(rel).exists(), "{rel}");
    }
}

#[test]
fn an_empty_and_a_packed_archive_are_written_in_the_background() {
    let s = game_folder();
    s.write("source/a.txt", b"a");
    install_app(Some(&game_path(&s)));
    let ui = headless();
    let wait_for = |path: PathBuf| {
        let start = Instant::now();
        while !path.is_file() {
            assert!(start.elapsed() < std::time::Duration::from_secs(10), "no {}", path.display());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    let empty = s.path().join("empty.rpf");
    create_empty(&ui, Some(game_path(&s)), empty.clone());
    assert!(ui.get_busy());
    wait_for(empty);
    // Without an event loop the finished task cannot report back: end its busy state by hand.
    set_busy(&ui, false, String::new());
    let packed = s.path().join("packed.rpf");
    pack(&ui, Some(game_path(&s)), s.path().join("source"), packed.clone());
    assert!(ui.get_busy());
    wait_for(packed);
}

#[test]
fn gta4_gets_an_image_archive_in_the_open_folder() {
    let s = Scratch::new("new-img");
    s.write("game/GTAIV.exe", b"");
    s.write("game/pc/data/a.txt", b"");
    install_app(Some(&game_path(&s)));
    let ui = headless();
    crate::callbacks::wire_archive(&ui);
    ui.set_edit_mode(true);
    navigate_now(&ui, "pc/data", true);
    folder_action(&ui, "new-archive");
    assert_eq!(ui.get_prompt_value(), "new.img");
    archive_ops::prompt_accepted(&ui, "mine");
    assert!(game_path(&s).join("update/pc/data/mine.img").is_file());
    assert!(ui.get_status().contains("images.txt"), "{}", ui.get_status());
    with_app(|a| assert_eq!(a.listing.as_ref().unwrap().items[a.selected.unwrap()].name, "mine.img"));
    folder_action(&ui, "new-archive");
    archive_ops::prompt_accepted(&ui, "other.rpf");
    assert!(ui.get_status_error().contains("only as .img"), "{}", ui.get_status_error());
}

#[test]
fn an_archive_is_created_in_the_open_folder_and_selected() {
    let s = game_folder();
    s.write("game/x64/a.txt", b"");
    install_app(Some(&game_path(&s)));
    let ui = headless();
    crate::callbacks::wire_archive(&ui);
    navigate_now(&ui, "x64", true);
    folder_action(&ui, "new-archive");
    assert!(ui.get_prompt_visible());
    assert_eq!(ui.get_prompt_value(), "new.rpf");
    archive_ops::prompt_accepted(&ui, "mine");
    assert_eq!(ui.get_status(), "Unlock editing first.");
    ui.set_edit_mode(true);
    folder_action(&ui, "new-archive");
    archive_ops::prompt_accepted(&ui, "mine");
    assert!(game_path(&s).join("mods/x64/mine.rpf").is_file());
    assert!(!game_path(&s).join("x64/mine.rpf").exists());
    with_app(|a| assert_eq!(a.listing.as_ref().unwrap().items[a.selected.unwrap()].name, "mine.rpf"));
}
