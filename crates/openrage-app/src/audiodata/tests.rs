use rage_core::hash::joaat;
use rage_formats::audio::rel::Rel;

use super::*;

fn le(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A sound file built here: `zz_boom` (a simple sound of the pack `RESIDENT\EXPLOSIONS`) and
/// `zz_boom_envelope` (a sound type that is not decoded, referring to `zz_boom`).
pub(crate) fn sound_file() -> Vec<u8> {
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

fn sample() -> Rel {
    Rel::parse(&sound_file()).unwrap()
}

#[test]
fn recognises_the_files_by_name() {
    assert!(is_audio_data("sounds.dat54.rel"));
    assert!(is_audio_data("GAME.DAT151.REL"));
    assert!(!is_audio_data("sounds.dat54.rel.bak"));
    assert!(!is_audio_data("vehicles.awc"));
    for name in ["a.dat4", "a.dat10", "a.dat54", "A.DAT149", "a.dat150", "a.dat151"] {
        assert!(is_audio_data(name) && in_gta5(name), "{name}");
    }
    assert!(!in_gta5("a.dat") && !in_gta5("a.dat16"));
}

/// GTA IV and GTA V have `.dat15` files of different formats.
#[test]
fn the_game_tells_what_a_dat15_file_is() {
    use rage_core::game::{Game, Gta5Edition};

    use crate::gta4::TextForm;
    use crate::textfile::TextFile;
    let gta5 = Game::Gta5(Gta5Edition::Enhanced);
    assert!(!is_audio_data("mix.dat15") && in_gta5("mix.dat15"));
    assert!(crate::metadata::in_game(gta5, "mix.dat15") && !crate::metadata::in_game(Game::Gta4, "mix.dat15"));
    assert_eq!(TextFile::in_game(gta5, "mix.dat15"), None);
    assert_eq!(TextFile::in_game(Game::Gta4, "mix.dat15"), Some(TextFile::Form(TextForm::AudioConfig)));
    // A loose file says it itself.
    let path = std::env::temp_dir().join(format!("openrage-mix-{}.dat15", std::process::id()));
    std::fs::write(&path, sound_file()).unwrap();
    let ours = is_audio_file(&path);
    std::fs::write(&path, b"\x01\0\0\0 another format").unwrap();
    let other = is_audio_file(&path);
    std::fs::remove_file(&path).unwrap();
    assert!(ours && !other);
}

#[test]
fn the_summary_says_what_the_file_is() {
    let rows = summary(&sample());
    let get = |label: &str| rows.iter().find(|(l, _)| l == label).map(|(_, v)| v.as_str());
    assert_eq!(get("Content"), Some("Sound definitions (type 54)"));
    assert_eq!(get("Entries"), Some("2"));
    assert_eq!(get("Wave packs"), Some("1"));
    assert_eq!(get("Entry types"), Some("1 EnvelopeSound, 1 SimpleSound"));
}

#[test]
fn the_summary_text_lists_every_type() {
    let text = summary_text(&sample());
    assert!(text.contains("Content:     Sound definitions (type 54)"), "{text}");
    assert!(text.contains("Entry types:\n        1  EnvelopeSound\n        1  SimpleSound\n"), "{text}");
}

#[test]
fn rows_name_type_and_size() {
    let rel = sample();
    let rows = rows(&rel);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name, format!("hash_{:08X}", joaat("zz_boom")));
    assert_eq!(rows[0].info, "SimpleSound · 14 bytes");
    assert_eq!(rows[1].info, "EnvelopeSound · 29 bytes");
}

#[test]
fn a_search_finds_by_text_type_hash_and_real_name() {
    let rel = sample();
    let rows = rows(&rel);
    let found = |q: &str| -> Vec<usize> {
        let query = Query::new(q);
        rows.iter().filter(|r| query.matches(&rel, r)).map(|r| r.index).collect()
    };
    assert_eq!(found(""), [0, 1]);
    assert_eq!(found("  "), [0, 1]);
    assert_eq!(found("envelope"), [1]);
    assert_eq!(found("SIMPLEsound"), [0]);
    // The index only has the hash of a name; typing the name finds it all the same.
    assert_eq!(found("ZZ_Boom"), [0]);
    assert_eq!(found("zz_boom_envelope"), [1]);
    assert_eq!(found(&format!("0x{:08x}", joaat("zz_boom"))), [0]);
    assert_eq!(found(&format!("hash_{:08X}", joaat("zz_boom"))), [0]);
    assert!(found("nothing like it").is_empty());
}

#[test]
fn a_decoded_entry_shows_its_fields_and_no_bytes() {
    let text = entry_text(&sample(), 0);
    assert!(text.starts_with(&format!("hash_{:08X}\nSimpleSound · 14 bytes · hash 0x", joaat("zz_boom"))), "{text}");
    assert!(text.contains("Header flags  0xAAAAAAAA\n"), "{text}");
    assert!(text.contains("Wave pack     RESIDENT\\EXPLOSIONS\n"), "{text}");
    assert!(!text.contains("bytes:"), "{text}");
    assert!(!text.contains("References"), "{text}");
}

#[test]
fn an_undecoded_entry_shows_its_references_and_bytes() {
    let text = entry_text(&sample(), 1);
    assert!(text.contains("Only the header is decoded; all 29 bytes:"), "{text}");
    assert!(text.contains(&format!("+0005  entry      hash_{:08X}", joaat("zz_boom"))), "{text}");
    assert!(text.contains("0000  02 AA AA AA AA"), "{text}");
    assert!(text.contains("AAAAAAA"), "{text}");
    assert_eq!(entry_text(&sample(), 99), "");
}

#[test]
fn a_long_entry_is_cut_in_the_dump() {
    let mut data = le(&[1]);
    data.extend([200u8; 5000]);
    let mut file = le(&[151, data.len() as u32]);
    file.extend(&data);
    file.extend(le(&[4, 0, 1, 7, 4, 5000, 0, 0]));
    let rel = Rel::parse(&file).unwrap();
    let text = entry_text(&rel, 0);
    assert!(text.contains("type 200 · 5000 bytes"), "{text}");
    assert!(text.contains("Not decoded; all 5000 bytes:"), "{text}");
    assert!(text.ends_with("…\n"));
    assert!(text.lines().count() < 300);
}

#[test]
fn the_xml_is_that_of_metadata_files() {
    use crate::metadata::{Encoding, from_bytes, is_metadata, is_writable, with_xml};

    let file = sound_file();
    assert!(is_metadata("sounds.dat54.rel") && is_writable(&file));
    let xml = from_bytes(&file).unwrap();
    assert_eq!((xml.encoding, xml.root.as_deref()), (Encoding::Audio, Some("AudioData")));
    assert_eq!(with_xml(&file, &xml.text).unwrap(), file);
    let changed = with_xml(&file, &xml.text.replace("<WaveSlot value=\"0\" />", "<WaveSlot value=\"7\" />")).unwrap();
    assert!(entry_text(&Rel::parse(&changed).unwrap(), 0).contains("Wave slot     7"));
}

#[test]
fn names_come_from_the_table_next_to_the_file() {
    let dir = std::env::temp_dir().join(format!("openrage-audiodata-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // (Names stay known for the other tests: one that they do not use.)
    let mut file = sound_file();
    let at = file.windows(4).rposition(|w| w == joaat("zz_boom_envelope").to_le_bytes()).unwrap();
    file[at..at + 4].copy_from_slice(&joaat("zz_named_beside").to_le_bytes());
    std::fs::write(dir.join("sounds.dat54.rel"), &file).unwrap();
    std::fs::write(dir.join("sounds.dat54.nametable"), b"other\0zz_named_beside\0").unwrap();
    let xml = crate::metadata::load(&dir, None, "sounds.dat54.rel").unwrap().text;
    assert!(xml.contains("<Item name=\"zz_named_beside\" type=\"EnvelopeSound\">"), "{xml}");
    // The same table belongs to `sounds.dat54`.
    file[at..at + 4].copy_from_slice(&joaat("zz_named_beside_too").to_le_bytes());
    std::fs::write(dir.join("sounds.dat54"), file).unwrap();
    std::fs::write(dir.join("sounds.dat54.nametable"), b"zz_named_beside_too\0").unwrap();
    let xml = crate::metadata::load(&dir, None, "sounds.dat54").unwrap().text;
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(xml.contains("<Item name=\"zz_named_beside_too\" type=\"EnvelopeSound\">"), "{xml}");
}
