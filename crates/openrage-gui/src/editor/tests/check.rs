use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};

use crate::editor::check::with_lights;
use crate::editor::*;
use crate::test_env::main_window;
use crate::{AppWindow, EditorWindow};

fn window(ui: &AppWindow, doc: Document) -> EditorWindow {
    ui.set_edit_mode(true);
    open(ui, doc);
    newest().expect("an editor window")
}

fn text_file(ui: &AppWindow, vpath: &str, text: &str) -> EditorWindow {
    window(ui, Document::from_bytes(vpath.into(), text.as_bytes()).expect("text"))
}

fn metadata(ui: &AppWindow, vpath: &str, text: &str, original: &[u8]) -> EditorWindow {
    let original = Original::File(openrage_app::metadata::Original { data: original.to_vec(), rdr2: true });
    window(ui, Document::metadata(vpath.into(), text.into(), "PSO", original))
}

/// Types: the text of the window is `text` afterwards, and the pause after the last key is over.
fn type_text(win: &EditorWindow, text: &str) {
    win.set_text(text.into());
    win.set_modified(true);
    win.invoke_text_edited(text.into());
    mock_elapsed_time(Duration::from_millis(500));
}

/// Kind, line, column and text of the bar.
fn note(win: &EditorWindow) -> (i32, i32, i32, String) {
    (win.get_note_kind(), win.get_note_line(), win.get_note_column(), win.get_note_text().into())
}

#[test]
fn a_fault_in_the_xml_is_named_while_typing_and_goes_when_it_is_mended() {
    let ui = main_window();
    let win = text_file(&ui, "a.meta", "<a>\n  <b/>\n</a>");
    assert_eq!(win.get_note_kind(), 0);
    type_text(&win, "<a>\n  <b>\n</a>");
    let (kind, line, _, what) = note(&win);
    assert_eq!((kind, line), (1, 3));
    assert_eq!(what, "</a> closes nothing here; <b> of line 2 is still open");
    let button = || ElementHandle::find_by_accessible_label(&win, "Go to line").next().is_some();
    assert!(button());
    type_text(&win, "<a>\n  <b></b>\n</a>");
    assert_eq!(win.get_note_kind(), 0);
    assert!(!button());
}

#[test]
fn the_text_is_not_checked_with_every_key() {
    let ui = main_window();
    let win = text_file(&ui, "b.meta", "<a/>");
    win.set_text("<a".into());
    win.invoke_text_edited("<a".into());
    mock_elapsed_time(Duration::from_millis(200));
    assert_eq!(win.get_note_kind(), 0);
    mock_elapsed_time(Duration::from_millis(300));
    assert_eq!(win.get_note_kind(), 1);
}

#[test]
fn a_file_with_a_fault_shows_it_when_it_is_opened() {
    let ui = main_window();
    assert_eq!(text_file(&ui, "c.meta", "<a>\n<b x='1' x='2'/></a>").get_note_line(), 2);
}

#[test]
fn text_that_is_no_xml_is_not_checked() {
    let ui = main_window();
    for (name, text) in [("d.txt", "one < two"), ("d.dat", "< 1 2 3"), ("d.html", "<p>one<br>two"), ("d.ide", "")] {
        assert_eq!(text_file(&ui, name, text).get_note_kind(), 0, "{name}");
    }
}

#[test]
fn tabs_shown_as_another_character_are_no_fault() {
    let ui = main_window();
    let win = text_file(&ui, "e.meta", "<a\tb=\"1\">\n\t<c\td=\"2\"/>\n</a>");
    assert!(win.get_has_tabs());
    assert_eq!(win.get_note_kind(), 0);
    win.invoke_toggle_tabs();
    mock_elapsed_time(Duration::from_millis(500));
    assert_eq!(win.get_note_kind(), 0);
}

#[test]
fn the_place_of_a_fault_is_selected_behind_letters_of_several_bytes() {
    use slint::platform::{Key, WindowEvent};
    let ui = main_window();
    let win = text_file(&ui, "f.meta", "<a>\n\t<ä/>→\n</a>");
    let text = win.get_text().replace("</a>", "\u{a0}<ü></a>");
    type_text(&win, &text);
    assert_eq!(note(&win).1, 3);
    win.invoke_go_to_note();
    // What is typed now takes the place of what is selected.
    for e in [
        WindowEvent::KeyPressed { text: Key::Backspace.into() },
        WindowEvent::KeyReleased { text: Key::Backspace.into() },
    ] {
        win.window().dispatch_event(e);
    }
    let left = win.get_text().to_string();
    assert!(text.starts_with(&left) && left.ends_with("<ü>"), "{left:?}");
}

#[test]
fn metadata_that_is_no_xml_is_not_saved() {
    let ui = main_window();
    let win = metadata(&ui, "g.ymt", "<a>\n<b/>\n</a>", b"<a/>");
    type_text(&win, "<a>\n<b>\n");
    win.invoke_save();
    assert_eq!(win.get_status(), "Not saved: the text is not valid XML.");
    assert_eq!(note(&win), (1, 2, 1, "<b> is not closed".into()));
    assert!(!win.get_saving());
    // The status stays as long as the fault.
    type_text(&win, "<a>\n<b>\n</a>");
    assert_eq!(win.get_status(), "Not saved: the text is not valid XML.");
    type_text(&win, "<a>\n<b/>\n</a>");
    assert!(win.get_status().starts_with("PSO as XML"), "{}", win.get_status());
}

#[test]
fn a_text_file_is_saved_with_its_fault() {
    let ui = main_window();
    let win = text_file(&ui, "h.meta", "<a>");
    win.invoke_save();
    assert_eq!(win.get_note_kind(), 1);
    assert!(!win.get_status().contains("Not saved"), "{}", win.get_status());
}

#[test]
fn a_value_the_format_does_not_take_is_pointed_at() {
    let ui = main_window();
    let original = crate::test_env::pso();
    let xml = openrage_app::metadata::from_bytes(&original).unwrap().text;
    let wrong = xml.replacen("value=\"", "value=\"wrong", 1);
    assert_ne!(wrong, xml);
    let line = wrong.lines().position(|l| l.contains("wrong")).unwrap() + 1;
    let file = openrage_app::metadata::Original { data: original, rdr2: false };
    let win = window(&ui, Document::metadata("i.ymt".into(), wrong, "PSO", Original::File(file)));
    assert_eq!(win.get_note_kind(), 0, "it is XML");
    win.invoke_save();
    assert_eq!((win.get_note_kind(), win.get_note_line()), (1, line as i32), "{}", win.get_status());
    assert!(win.get_status().starts_with("Cannot save: "));
}

const LAMP: &str = "<CMapTypes>\n<Item type=\"CExtensionDefLightEffect\"><name>lamp</name>\n<offsetPosition x=\"1\" y=\"0\" z=\"0\"/>\
                    <instances>\n<Item><posn>3 0 1</posn><boneTag value=\"0\"/><hash_30ECA388 x=\"0\" y=\"0\" z=\"0\"/></Item>\
                    </instances></Item></CMapTypes>";

#[test]
fn lights_the_game_puts_elsewhere_are_named_after_saving() {
    let ui = main_window();
    let win = metadata(&ui, "j.ytyp", LAMP, b"<a/>");
    let doc = |rdr2| {
        let original = Original::File(openrage_app::metadata::Original { data: Vec::new(), rdr2 });
        Rc::new(RefCell::new(Document::metadata("j.ytyp".into(), LAMP.into(), "PSO", original)))
    };
    let lights = check::wire(&win, &doc(true)).lights(LAMP);
    assert_eq!(lights.len(), 2);
    assert!(check::wire(&win, &doc(false)).lights(LAMP).is_empty(), "GTA V adds the offset");
    check::show_lights(&win, &lights);
    let (kind, line, _, what) = note(&win);
    assert_eq!((kind, line, win.get_note_more()), (2, 4, 1));
    assert!(what.starts_with("Light 0 of “lamp”: the game places it at hash_30ECA388 (0 0 0)"), "{what}");
    type_text(&win, "<a/>");
    assert_eq!(win.get_note_kind(), 0);
    let message = with_lights("Imported a", &lights).unwrap();
    assert!(message.starts_with("Imported a — Line 4: Light 0") && message.ends_with(" (1 more like it)"), "{message}");
    assert_eq!(with_lights("Imported a", &[]), None);
}
