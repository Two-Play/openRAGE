use std::fs;

use super::*;
use crate::util::test_support::*;

/// A window on a new dictionary on disk, read into it, with editing unlocked.
fn disk_window(s: &Scratch) -> (AppWindow, TextureWindow, Shared, PathBuf) {
    install_app(None);
    let path = create(Layout::Legacy, &s.path().join("new"), "ytd").expect("made");
    assert_eq!(path, s.path().join("new.ytd"));
    let ui = headless();
    ui.set_edit_mode(true);
    open_file(&ui, &path);
    let (id, win, state) =
        OPEN.with(|o| o.borrow().last().map(|(i, w, s)| (*i, w.clone_strong(), Rc::clone(s)))).expect("a window");
    load(&win, id, &path);
    (ui, win, state, path)
}

fn load(win: &TextureWindow, id: u64, path: &Path) {
    loaded(win, id, textures::loose_dictionary(path).map(|d| (Arc::new(d), false)).map_err(|e| format!("{e:#}")));
}

/// Makes the change like the window does and waits for it.
fn change(ui: &AppWindow, win: &TextureWindow, state: &Shared, path: &Path, change: Change) {
    let id = state.borrow().id;
    write(ui, win, target(state).expect("changeable"), change).expect("started").join().expect("no panic");
    // The event loop does not run in tests.
    with_app(|a| a.busy = false);
    load(win, id, path);
}

fn names(state: &Shared) -> Vec<String> {
    let s = state.borrow();
    let mut names: Vec<String> = s.dict.iter().flat_map(|d| &d.textures).map(|t| t.name.clone()).collect();
    names.sort();
    names
}

#[test]
fn a_new_dictionary_on_disk_is_filled_renamed_and_emptied_in_its_window() {
    let s = Scratch::new("texture-edit");
    let (ui, win, state, path) = disk_window(&s);
    assert!(win.get_can_change() && win.get_edit_mode() && win.get_on_disk());
    assert_eq!((win.get_total(), win.get_picked()), (0, -1));

    let pictures = s.path().join("pictures");
    fs::create_dir_all(&pictures).unwrap();
    for name in ["one.png", "two.png"] {
        fs::write(pictures.join(name), rage_formats::png(8, 8, &[200; 8 * 8 * 4]).unwrap()).unwrap();
    }
    win.set_import_format(2);
    win.set_import_mips(1);
    change(&ui, &win, &state, &path, Change::Files(vec![pictures.clone()]));
    assert_eq!(names(&state), ["one", "two"]);
    let format = |i: usize| state.borrow().dict.as_ref().map(|d| (d.textures[i].format.name(), d.textures[i].levels));
    assert_eq!(format(0), Some(("BC1".into(), 1)));

    change(&ui, &win, &state, &path, Change::Rename("one".into(), "three".into()));
    assert_eq!(names(&state), ["three", "two"]);
    win.set_import_mips(0);
    change(&ui, &win, &state, &path, Change::Replace("three".into(), pictures.join("two.png")));
    let levels: Vec<u32> = state.borrow().dict.iter().flat_map(|d| &d.textures).map(|t| t.levels).collect();
    assert!(levels.contains(&1) && levels.iter().any(|l| *l > 1), "{levels:?}");
    change(&ui, &win, &state, &path, Change::Remove("two".into()));
    assert_eq!(names(&state), ["three"]);
    assert!(loose::backup_of(&path).is_file());
}

#[test]
fn nothing_is_changed_while_editing_is_locked_or_another_task_writes() {
    let s = Scratch::new("texture-edit-locked");
    let (ui, win, state, path) = disk_window(&s);
    let before = fs::read(&path).unwrap();
    let remove = || Change::Remove("x".into());
    ui.set_edit_mode(false);
    assert!(write(&ui, &win, target(&state).unwrap(), remove()).is_none());
    ui.set_edit_mode(true);
    with_app(|a| a.busy = true);
    assert!(write(&ui, &win, target(&state).unwrap(), remove()).is_none());
    assert_eq!(win.get_status(), mods_ui::WAIT_FOR_TASK);
    with_app(|a| a.busy = false);
    state.borrow_mut().read_only = true;
    assert!(target(&state).is_none());
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn a_new_dictionary_is_made_for_the_open_game() {
    let kind = |exe: &str| {
        let s = Scratch::new("texture-layout");
        s.write(exe, b"MZ");
        layout_of(Some(s.path()))
    };
    assert_eq!(kind("GTAIV.exe"), Some((Layout::Gta4, "wtd")));
    assert_eq!(kind("GTA5.exe"), Some((Layout::Legacy, "ytd")));
    assert_eq!(kind("GTA5_Enhanced.exe"), Some((Layout::Enhanced, "ytd")));
    assert_eq!(kind("RDR2.exe"), Some((Layout::Rdr2, "ytd")));
    assert_eq!(layout_of(None), Some((Layout::Legacy, "ytd")));
}
