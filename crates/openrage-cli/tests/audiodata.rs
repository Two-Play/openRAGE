//! `openrage audio` on GTA V audio data files (`.rel`), with a file built here.
//!
//! The `dirs` crate ignores the environment on Windows, so the config and cache folders cannot be
//! redirected there; these tests run where they can.
#![cfg(unix)]

mod common;

use common::{Sandbox, write};
use rage_core::hash::joaat;

fn le(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A sound file: `zz_boom` (a simple sound of the pack `RESIDENT\EXPLOSIONS`) and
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

fn sandbox() -> Sandbox {
    let s = Sandbox::with_game();
    write(&s.game.join("sounds.dat54.rel"), &sound_file());
    s
}

#[test]
fn audio_describes_an_audio_data_file() {
    let s = sandbox();
    let out = s.run(&["audio", "sounds.dat54.rel"]).success();
    assert_eq!(
        out.lines()[..6],
        [
            "Content:     Sound definitions (type 54)",
            "Entries:     2",
            "Wave packs:  1",
            "Entry types:",
            "        1  EnvelopeSound",
            "        1  SimpleSound",
        ]
    );
    assert!(out.stdout.contains("--entries lists the entries"), "{}", out.stdout);
}

#[test]
fn audio_lists_all_entries() {
    let s = sandbox();
    let out = s.run(&["audio", "sounds.dat54.rel", "--entries"]).success();
    let lines = out.lines();
    assert_eq!(lines.len(), 3, "{}", out.stdout);
    assert!(lines[0].starts_with(&format!("hash_{:08X}", joaat("zz_boom"))), "{}", lines[0]);
    assert!(lines[0].ends_with("SimpleSound · 14 bytes"), "{}", lines[0]);
    assert!(lines[1].ends_with("EnvelopeSound · 29 bytes"), "{}", lines[1]);
    assert_eq!(lines[2], "2 of 2 entries");
}

#[test]
fn audio_finds_entries_by_type_and_by_the_name_behind_a_hash() {
    let s = sandbox();
    let out = s.run(&["audio", "sounds.dat54.rel", "--find", "envelope"]).success();
    assert_eq!(out.lines().len(), 2, "{}", out.stdout);
    assert_eq!(out.lines()[1], "1 of 2 entries");
    let out = s.run(&["audio", "sounds.dat54.rel", "--find", "ZZ_BOOM"]).success();
    assert!(out.lines()[0].ends_with("SimpleSound · 14 bytes"), "{}", out.stdout);
    let out = s.run(&["audio", "sounds.dat54.rel", "--find", "nothing"]).success();
    assert_eq!(out.lines(), ["0 of 2 entries"]);
}

#[test]
fn audio_shows_the_fields_of_a_decoded_entry() {
    let s = sandbox();
    let out = s.run(&["audio", "sounds.dat54.rel", "--entry", "zz_boom"]).success();
    assert!(out.stdout.contains("SimpleSound · 14 bytes · hash 0x"), "{}", out.stdout);
    assert!(out.stdout.contains("Wave pack     RESIDENT\\EXPLOSIONS\n"), "{}", out.stdout);
    assert!(out.stdout.contains("Wave slot     0\n"), "{}", out.stdout);
    assert!(!out.stdout.contains("bytes:"), "{}", out.stdout);
}

#[test]
fn audio_shows_references_and_bytes_of_an_undecoded_entry() {
    let s = sandbox();
    let name = format!("0x{:08X}", joaat("zz_boom_envelope"));
    let out = s.run(&["audio", "sounds.dat54.rel", "--entry", &name]).success();
    assert!(out.stdout.contains("EnvelopeSound · 29 bytes"), "{}", out.stdout);
    assert!(out.stdout.contains("References marked by the file:\n+0005  entry"), "{}", out.stdout);
    assert!(out.stdout.contains("Only the header is decoded; all 29 bytes:\n0000  02 AA AA AA AA"), "{}", out.stdout);
}

#[test]
fn audio_of_an_unknown_entry_fails() {
    let s = sandbox();
    let out = s.run(&["audio", "sounds.dat54.rel", "--entry", "siren"]);
    assert!(!out.ok);
    assert!(out.stderr.contains("no entry called siren"), "{}", out.stderr);
}

#[test]
fn audio_of_a_damaged_audio_data_file_fails_with_the_reason() {
    let s = Sandbox::with_game();
    let mut cut = sound_file();
    cut.truncate(40);
    write(&s.game.join("cut.dat54.rel"), &cut);
    write(&s.game.join("other.rel"), b"\x99\x00\x00\x00 something else");
    let out = s.run(&["audio", "cut.dat54.rel"]);
    assert!(!out.ok);
    assert!(out.stderr.contains("not a GTA V audio data file: the data block ends after the file"), "{}", out.stderr);
    let out = s.run(&["audio", "other.rel", "--entries"]);
    assert!(!out.ok);
    assert!(out.stderr.contains("unknown type number 153"), "{}", out.stderr);
}

#[test]
fn audio_export_does_not_go_with_the_entry_options() {
    let s = sandbox();
    let out = s.run(&["audio", "sounds.dat54.rel", "--entries", "--export", "out"]);
    assert!(!out.ok);
    assert!(out.stderr.contains("cannot be used with"), "{}", out.stderr);
}
