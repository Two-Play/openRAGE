use std::path::PathBuf;

use rage_core::hash::joaat;
use slint::Model;

use super::*;
use crate::browser::{Item, ItemKind, Listing, Location};
use crate::test_env::{Scratch, main_window};

fn le(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A sound file built here: `zz_boom` (a simple sound of the pack `RESIDENT\EXPLOSIONS`) and
/// `zz_boom_envelope` (a sound type that is not decoded, referring to `zz_boom`).
fn sound_file() -> Vec<u8> {
    let mut data = le(&[0x029B_86D9]);
    data.extend([12, 0xAA, 0xAA, 0xAA, 0xAA]);
    data.extend(le(&[joaat("resident/explosions"), joaat("zz_boom_wave")]));
    data.push(0);
    let envelope_at = data.len() as u32;
    data.extend([2, 0xAA, 0xAA, 0xAA, 0xAA]);
    data.extend(le(&[joaat("zz_boom")]));
    data.extend([b'A'; 20]);
    let pack = b"RESIDENT\\EXPLOSIONS\0";
    let mut file = le(&[54, data.len() as u32]);
    file.extend(&data);
    file.extend(le(&[8 + pack.len() as u32, 1, 0]));
    file.extend(pack);
    file.extend(le(&[2, joaat("zz_boom"), 4, 14, joaat("zz_boom_envelope"), envelope_at, 29]));
    file.extend(le(&[1, 8 + envelope_at + 5]));
    file.extend(le(&[1, 8 + 4 + 5]));
    file
}

fn file_item(name: &str) -> Item {
    Item {
        name: name.into(),
        kind: ItemKind::File,
        size: 0,
        info: String::new(),
        entry: None,
        vpath: None,
        mark: None,
        detail: None,
    }
}

/// A window on a game folder holding `files`, listed in order.
fn window_with(dir: &Scratch, files: &[(&str, &[u8])]) -> AppWindow {
    let ui = main_window();
    let items = files.iter().map(|(name, _)| file_item(name)).collect();
    for (name, data) in files {
        dir.write(name, data);
    }
    let game: PathBuf = dir.path().to_path_buf();
    with_app(|a| {
        a.game_dir = Some(game.clone());
        a.listing = Some(Listing { vpath: String::new(), origin: Origin::Base, location: Location::Disk(game), items });
        a.visible = (0..files.len()).collect();
    });
    ui
}

fn list(ui: &AppWindow) -> Vec<(String, String)> {
    let model = ui.get_audio_data_rows();
    (0..model.row_count()).filter_map(|i| model.row_data(i)).map(|r| (r.name.to_string(), r.info.to_string())).collect()
}

fn info(ui: &AppWindow, key: &str) -> Option<String> {
    let model = ui.get_info_rows();
    (0..model.row_count()).filter_map(|i| model.row_data(i)).find(|r| r.key == key).map(|r| r.value.to_string())
}

#[test]
fn selecting_a_file_shows_its_summary_and_lists_its_entries() {
    let dir = Scratch::new("audiodata-select");
    let ui = window_with(&dir, &[("sounds.dat54.rel", &sound_file())]);
    select_row(&ui, 0);
    assert!(ui.get_audio_data_mode());
    assert_eq!(ui.get_preview_text(), "");
    assert_eq!(info(&ui, "Content").as_deref(), Some("Sound definitions (type 54)"));
    assert_eq!(info(&ui, "Entries").as_deref(), Some("2"));
    assert_eq!(info(&ui, "Wave packs").as_deref(), Some("1"));
    assert_eq!(info(&ui, "Entry types").as_deref(), Some("1 EnvelopeSound, 1 SimpleSound"));
    assert_eq!(ui.get_audio_data_title(), "2 entries");
    let rows = list(&ui);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0], (format!("hash_{:08X}", joaat("zz_boom")), "SimpleSound · 14 bytes".to_owned()));
    assert_eq!(ui.get_audio_data_selected(), -1);
    assert_eq!(ui.get_audio_data_detail(), "");
}

#[test]
fn searching_narrows_the_list_and_finds_a_name_by_its_hash() {
    let dir = Scratch::new("audiodata-search");
    let ui = window_with(&dir, &[("sounds.dat54.rel", &sound_file())]);
    select_row(&ui, 0);
    search(&ui, "envelope");
    assert_eq!(ui.get_audio_data_title(), "1 of 2 entries match");
    assert_eq!(list(&ui)[0].1, "EnvelopeSound · 29 bytes");
    search(&ui, "zz_boom");
    assert_eq!(list(&ui), [(format!("hash_{:08X}", joaat("zz_boom")), "SimpleSound · 14 bytes".to_owned())]);
    search(&ui, "no such thing");
    assert_eq!(ui.get_audio_data_title(), "0 of 2 entries match");
    assert!(list(&ui).is_empty());
    search(&ui, " ");
    assert_eq!(ui.get_audio_data_title(), "2 entries");
}

#[test]
fn picking_an_entry_shows_its_fields_or_its_bytes() {
    let dir = Scratch::new("audiodata-pick");
    let ui = window_with(&dir, &[("sounds.dat54.rel", &sound_file())]);
    select_row(&ui, 0);
    pick(&ui, 0);
    assert_eq!(ui.get_audio_data_selected(), 0);
    let detail = ui.get_audio_data_detail().to_string();
    assert!(detail.contains("Wave pack     RESIDENT\\EXPLOSIONS"), "{detail}");
    // The row picked is the one in the narrowed list, not the entry of that number.
    search(&ui, "envelope");
    assert_eq!(ui.get_audio_data_detail(), "");
    pick(&ui, 0);
    let detail = ui.get_audio_data_detail().to_string();
    assert!(detail.contains("Only the header is decoded; all 29 bytes:"), "{detail}");
    assert!(detail.contains("0000  02 AA AA AA AA"), "{detail}");
    // A row that is not there changes nothing.
    pick(&ui, 7);
    pick(&ui, -1);
    assert_eq!(ui.get_audio_data_selected(), 0);
    assert_eq!(ui.get_audio_data_detail().to_string(), detail);
}

#[test]
fn the_view_goes_away_with_the_selection() {
    let dir = Scratch::new("audiodata-reset");
    let ui = window_with(&dir, &[("sounds.dat54.rel", &sound_file()), ("notes.txt", b"hello")]);
    select_row(&ui, 0);
    pick(&ui, 0);
    assert!(with_app(|a| a.audio_data.is_some()));
    select_row(&ui, 1);
    assert!(!ui.get_audio_data_mode());
    assert_eq!(ui.get_audio_data_detail(), "");
    assert!(list(&ui).is_empty());
    assert!(with_app(|a| a.audio_data.is_none()));
    // Without a file shown, searching and picking do nothing.
    search(&ui, "zz_boom");
    pick(&ui, 0);
    assert_eq!(ui.get_audio_data_title(), "");
}

#[test]
fn a_file_of_another_game_is_shown_as_bytes_with_the_reason() {
    let dir = Scratch::new("audiodata-foreign");
    let ui = window_with(&dir, &[("sounds.dat.rel", b"\x99\x00\x00\x00 not this format")]);
    select_row(&ui, 0);
    assert!(!ui.get_audio_data_mode());
    let reason = info(&ui, "Audio data").unwrap_or_default();
    assert!(reason.contains("unknown type number 153"), "{reason}");
    assert!(ui.get_preview_text().contains("99 00 00 00"));
}

#[test]
fn a_missing_file_reports_the_error() {
    let dir = Scratch::new("audiodata-missing");
    let ui = window_with(&dir, &[("sounds.dat54.rel", &sound_file())]);
    std::fs::remove_file(dir.path().join("sounds.dat54.rel")).expect("file removed");
    select_row(&ui, 0);
    assert!(!ui.get_audio_data_mode());
    assert!(info(&ui, "Error").is_some());
}

#[test]
fn a_long_list_is_cut_and_says_so() {
    assert_eq!(title(5000, 5000, false), "5000 entries · showing the first 2000, search to narrow them down");
    assert_eq!(
        title(3000, 5000, true),
        "3000 of 5000 entries match · showing the first 2000, search to narrow them down"
    );
    assert_eq!(title(2000, 5000, true), "2000 of 5000 entries match");
}
