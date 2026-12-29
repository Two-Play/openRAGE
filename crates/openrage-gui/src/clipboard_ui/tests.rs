//! Copy, cut and paste in the window, with a clipboard of the tests' own.

use super::*;
use crate::util::test_support::*;

/// A clipboard that holds a text or a list of files.
#[derive(Default)]
pub(super) struct Memory {
    files: Vec<PathBuf>,
    text: Option<String>,
}

impl Board for Memory {
    fn files(&mut self) -> Vec<PathBuf> {
        self.files.clone()
    }

    fn text(&mut self) -> Option<String> {
        self.text.clone()
    }

    fn set_files(&mut self, files: &[PathBuf]) -> Result<(), String> {
        *self = Self { files: files.to_vec(), text: None };
        Ok(())
    }

    fn set_text(&mut self, text: &str) -> Result<(), String> {
        *self = Self { files: Vec::new(), text: Some(text.to_owned()) };
        Ok(())
    }
}

thread_local! {
    pub(super) static BOARD: RefCell<Memory> = RefCell::default();
}

fn window_at(s: &Scratch, vpath: &str) -> AppWindow {
    install_app(Some(&game_path(s)));
    let ui = headless();
    crate::callbacks::wire_archive(&ui);
    ui.set_edit_mode(true);
    navigate_now(&ui, vpath, true);
    ui
}

fn mark(names: &[&str]) {
    let rows: Vec<usize> = names.iter().map(|n| index_of(n)).collect();
    with_app(|a| {
        a.marks.clear();
        let listing = a.listing.as_ref().unwrap();
        a.visible = (0..listing.items.len()).collect();
        for row in rows {
            a.marks.toggle(listing, &a.visible, row, None);
        }
    });
}

fn held() -> Option<(String, bool)> {
    HELD.with(|h| h.borrow().as_ref().map(|h| (h.text.clone(), h.cut)))
}

fn status(ui: &AppWindow) -> String {
    ui.get_status().to_string()
}

#[test]
fn copying_keeps_the_paths_and_marks_the_clipboard() {
    let s = game_folder();
    let ui = window_at(&s, "common.rpf/data");
    mark(&["hello.txt", "config.xml"]);
    folder_action(&ui, "copy");
    let text = "common.rpf/data/config.xml\ncommon.rpf/data/hello.txt";
    let mut paths: Vec<String> = held().unwrap().0.lines().map(str::to_owned).collect();
    paths.sort();
    assert_eq!(paths.join("\n"), text);
    assert_eq!(status(&ui), "Copied 2 items");
    let marker = held().unwrap().0;
    BOARD.with(|b| assert_eq!(b.borrow().text.as_deref(), Some(marker.as_str())));
    // The extracted files take the marker's place, but nothing another program put there since.
    offer_files(&marker, vec![s.path().join("out/hello.txt")]);
    BOARD.with(|b| assert_eq!(b.borrow().files, [s.path().join("out/hello.txt")]));
    assert!(matches!(clip_to_paste(), Some((Clip::Game { .. }, false, _))), "still the files of the game");
    BOARD.with(|b| b.borrow_mut().set_text("something else").unwrap());
    offer_files(&marker, vec![s.path().join("later")]);
    BOARD.with(|b| assert_eq!(b.borrow().text.as_deref(), Some("something else")));
}

#[test]
fn files_on_disk_are_offered_as_they_are_and_newer_ones_from_outside_win() {
    let s = game_folder();
    let ui = window_at(&s, "");
    mark(&["readme.txt"]);
    take(&ui, false);
    BOARD.with(|b| assert_eq!(b.borrow().files, [game_path(&s).join("readme.txt")]));
    assert!(matches!(clip_to_paste(), Some((Clip::Game { .. }, false, what)) if what == "readme.txt"));
    let outside = s.write("outside.txt", b"x");
    BOARD.with(|b| b.borrow_mut().set_files(std::slice::from_ref(&outside)).unwrap());
    assert!(matches!(clip_to_paste(), Some((Clip::Files(f), false, what)) if f == [outside] && what == "outside.txt"));
}

#[test]
fn nothing_is_pasted_without_a_copy_a_folder_or_edit_mode() {
    let s = game_folder();
    let ui = window_at(&s, "common.rpf/data");
    with_app(|a| a.selected = None);
    take(&ui, false);
    assert_eq!(status(&ui), "Select files or folders first.");
    paste(&ui);
    assert_eq!(status(&ui), "There are no copied files to paste.");
    ui.set_edit_mode(false);
    paste(&ui);
    assert_eq!(status(&ui), "Unlock editing to paste files.");
}

/// Looks the paste up as [`paste`] does and answers in this thread; the dialog's notes if it asks.
fn look_up(ui: &AppWindow) -> (Looked, Option<bool>, Job) {
    let open = open_game().unwrap();
    let game = drop_ui::game_kind(&open.game_dir);
    let place = with_app(|a| drop_ui::place_of(a.listing.as_ref().unwrap(), game.overlay)).unwrap();
    let offer = drop_ui::offer(&game, &place, &drop_ui::mods_shown(&open.game_dir, &place, game.overlay));
    let (clip, cut, what) = clip_to_paste().unwrap();
    let looked = Looked::up((&clip, cut), &transfer::contents(&clip).unwrap(), offer, &open);
    let job = Job { clip, cut, what, select: looked.select.clone(), sounds: looked.sounds };
    assert!(!ui.get_drop_visible());
    (looked, unasked(&place, false), job)
}

#[test]
fn a_paste_over_files_asks_first_with_the_number_replaced() {
    let s = game_folder();
    let ui = window_at(&s, "common.rpf");
    mark(&["data"]);
    take(&ui, true);
    s.write("game/other.rpf", &sample_archive());
    navigate_now(&ui, "other.rpf", true);
    let (looked, unasked, job) = look_up(&ui);
    assert_eq!((looked.replaced, unasked), ([2, 2], Some(true)));
    looked_up(&ui, looked, unasked, job);
    assert!(ui.get_drop_visible() && ui.get_drop_moves());
    assert_eq!(ui.get_drop_title(), "Move data");
    assert_eq!(ui.get_drop_mods_note(), "2 existing files are replaced.");
    assert!(ui.get_drop_here_note().contains("Changes the game's own archive"));
}

#[test]
fn a_folder_of_the_game_is_always_asked_about() {
    let s = game_folder();
    let ui = window_at(&s, "common.rpf/data");
    mark(&["hello.txt"]);
    take(&ui, false);
    navigate_now(&ui, "", true);
    let (looked, unasked, job) = look_up(&ui);
    assert_eq!((looked.replaced, unasked), ([0, 0], None));
    looked_up(&ui, looked, unasked, job);
    assert!(ui.get_drop_visible() && !ui.get_drop_moves());
    assert_eq!(ui.get_drop_here_note(), "");
}

#[test]
fn the_folder_the_files_are_in_is_not_offered() {
    let s = game_folder();
    let ui = window_at(&s, "");
    mark(&["readme.txt"]);
    take(&ui, false);
    let (looked, unasked, job) = look_up(&ui);
    looked_up(&ui, looked, unasked, job);
    assert!(ui.get_drop_visible() && !ui.get_drop_here_ok() && ui.get_drop_mods_ok());
    assert_eq!(ui.get_drop_here_note(), "readme.txt is in this folder already.");
}

#[test]
fn moved_files_are_shown_and_cannot_be_pasted_twice() {
    let s = game_folder();
    let ui = window_at(&s, "common.rpf/data");
    mark(&["hello.txt"]);
    take(&ui, true);
    navigate_now(&ui, "common.rpf/textures", true);
    let (looked, _, job) = look_up(&ui);
    let open = open_game().unwrap();
    let target = looked.offer.mods.target.as_ref().unwrap();
    let place = place_at(target, &open.game_dir, None, true);
    let done = transfer::paste(&job.clip, &place, true, false, "Moved hello.txt").unwrap();
    let text = message("Moved hello.txt", Instant::now(), &done);
    pasted(&ui, &place, &job, "common.rpf/textures", &text);
    assert!(status(&ui).starts_with("Moved hello.txt — "), "{}", status(&ui));
    assert!(status(&ui).contains("copied into the mods folder first"));
    with_app(|a| assert_eq!(a.listing.as_ref().unwrap().items[a.selected.unwrap()].name, "hello.txt"));
    assert!(held().is_none());
    assert_eq!(ui.get_undo_label(), "Moved hello.txt");
}

#[test]
fn copied_files_of_an_archive_are_extracted_for_other_programs() {
    let s = game_folder();
    let _ui = window_at(&s, "common.rpf");
    let source = Source { game_dir: game_path(&s), keys: None, overlay: true };
    let clip = Clip::Game { source, vpaths: vec!["common.rpf/data".to_owned()] };
    let files = extracted(&clip, &s.path().join("cache")).unwrap();
    let [folder] = files.as_slice() else { panic!("{files:?}") };
    assert_eq!(fs::read(folder.join("hello.txt")).unwrap(), b"hello");
}
