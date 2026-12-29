//! Tests on files built here; no game file is needed.

use rage_core::hash::joaat;

use super::*;

/// Builds a file of the container layout around the given entries.
#[derive(Default)]
pub(crate) struct Builder {
    type_number: u32,
    data: Vec<u8>,
    packs: Vec<&'static str>,
    /// Name or hash, offset, length.
    index: Vec<(Result<&'static str, u32>, u32, u32)>,
    hash_refs: Vec<u32>,
    pack_refs: Vec<u32>,
}

impl Builder {
    pub(crate) fn new(type_number: u32) -> Self {
        Builder { type_number, data: 0x029B_86D9u32.to_le_bytes().to_vec(), ..Default::default() }
    }

    /// Adds an entry indexed by the hash of `name`.
    pub(crate) fn entry(mut self, name: &str, bytes: &[u8]) -> Self {
        self.index.push((Err(joaat(name)), self.data.len() as u32, bytes.len() as u32));
        self.data.extend_from_slice(bytes);
        self
    }

    /// Adds an entry indexed by its name (the settings file).
    pub(crate) fn named(mut self, name: &'static str, bytes: &[u8]) -> Self {
        self.index.push((Ok(name), self.data.len() as u32, bytes.len() as u32));
        self.data.extend_from_slice(bytes);
        self
    }

    pub(crate) fn pack(mut self, name: &'static str) -> Self {
        self.packs.push(name);
        self
    }

    /// Adds zeros that belong to no entry.
    pub(crate) fn gap(mut self, len: usize) -> Self {
        self.data.resize(self.data.len() + len, 0);
        self
    }

    /// Marks the last entry's bytes at `at` as the hash of another entry.
    pub(crate) fn hash_ref(mut self, at: u32) -> Self {
        self.hash_refs.push(self.index.last().map_or(0, |e| e.1) + at + 8);
        self
    }

    /// Marks the last entry's bytes at `at` as the hash of a wave pack.
    pub(crate) fn pack_ref(mut self, at: u32) -> Self {
        self.pack_refs.push(self.index.last().map_or(0, |e| e.1) + at + 8);
        self
    }

    fn name_table(&self) -> Vec<u8> {
        let mut strings = Vec::new();
        let mut table = (self.packs.len() as u32).to_le_bytes().to_vec();
        for name in &self.packs {
            table.extend((strings.len() as u32).to_le_bytes());
            strings.extend(name.bytes().chain([0]));
        }
        table.extend(strings);
        table
    }

    fn index_bytes(&self) -> Vec<u8> {
        let mut out = (self.index.len() as u32).to_le_bytes().to_vec();
        if self.index.iter().any(|e| e.0.is_ok()) {
            let size: usize = self.index.iter().map(|e| 1 + e.0.map_or(0, str::len)).sum();
            out.extend((size as u32).to_le_bytes());
        }
        for (key, offset, len) in &self.index {
            match key {
                Ok(name) => out.extend([name.len() as u8].into_iter().chain(name.bytes())),
                Err(hash) => out.extend(hash.to_le_bytes()),
            }
            out.extend(offset.to_le_bytes());
            out.extend(len.to_le_bytes());
        }
        out
    }

    pub(crate) fn build(&self) -> Vec<u8> {
        let mut out = self.type_number.to_le_bytes().to_vec();
        out.extend((self.data.len() as u32).to_le_bytes());
        out.extend(&self.data);
        let names = self.name_table();
        out.extend((names.len() as u32).to_le_bytes());
        out.extend(names);
        out.extend(self.index_bytes());
        for table in [&self.hash_refs, &self.pack_refs] {
            out.extend((table.len() as u32).to_le_bytes());
            out.extend(table.iter().flat_map(|o| o.to_le_bytes()));
        }
        out
    }
}

/// A sound with no optional header field, then `body`.
pub(crate) fn plain_sound(type_byte: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![type_byte, 0xAA, 0xAA, 0xAA, 0xAA];
    out.extend_from_slice(body);
    out
}

fn le(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A simple sound playing `wave` of `RESIDENT\EXPLOSIONS`.
pub(crate) fn simple_sound(wave: &str) -> Vec<u8> {
    let mut body = le(&[joaat("resident/explosions"), joaat(wave)]);
    body.push(2);
    plain_sound(12, &body)
}

/// A sound file: a simple sound, a wrapper around it and a sound that is a byte short for its type.
pub(crate) fn sound_file() -> Vec<u8> {
    let mut wrapper = le(&[joaat("zz_boom"), 0, joaat("null_sound")]);
    wrapper.extend([0, 0, 0]);
    Builder::new(54)
        .pack("RESIDENT\\EXPLOSIONS")
        .entry("zz_boom", &simple_sound("zz_boom_wave"))
        .pack_ref(5)
        .entry("zz_boom_wrapper", &plain_sound(6, &wrapper))
        .hash_ref(5)
        .hash_ref(13)
        .entry("zz_boom_envelope", &plain_sound(2, &[7; 75]))
        .build()
}

fn value<'a>(d: &'a Description, name: &str) -> &'a str {
    d.fields.iter().find(|f| f.name == name).map_or("", |f| f.value.as_str())
}

#[test]
fn reads_the_container() {
    let rel = Rel::parse(&sound_file()).unwrap();
    assert_eq!((rel.type_number, rel.kind, rel.tag), (54, Kind::Sounds, 0x029B_86D9));
    assert_eq!(rel.kind.name(), "Sound definitions");
    assert_eq!(rel.pack_names, ["RESIDENT\\EXPLOSIONS"]);
    assert_eq!(rel.entries.len(), 3);
    assert_eq!(rel.entries[0].hash, joaat("zz_boom"));
    assert_eq!((rel.entries[0].offset, rel.entries[0].len), (4, 14));
    assert_eq!(rel.bytes(&rel.entries[0])[0], 12);
}

#[test]
fn counts_and_names_the_types() {
    let rel = Rel::parse(&sound_file()).unwrap();
    let counts = rel.type_counts();
    assert_eq!(counts, [(2, Some("EnvelopeSound"), 1), (6, Some("WrapperSound"), 1), (12, Some("SimpleSound"), 1)]);
    assert_eq!(rel.type_label(&rel.entries[0]), "SimpleSound");
    let unknown = Builder::new(151).entry("x", &[200, 0, 0, 0]).build();
    let rel = Rel::parse(&unknown).unwrap();
    assert_eq!(rel.kind, Kind::Game);
    assert_eq!(rel.type_label(&rel.entries[0]), "type 200");
}

#[test]
fn decodes_a_simple_sound_and_resolves_its_pack() {
    let rel = Rel::parse(&sound_file()).unwrap();
    let d = rel.describe(&rel.entries[0]);
    assert!(d.complete);
    assert_eq!(value(&d, "Header flags"), "0xAAAAAAAA");
    assert_eq!(value(&d, "Wave pack"), "RESIDENT\\EXPLOSIONS");
    assert_eq!(value(&d, "Wave"), format!("hash_{:08X}", joaat("zz_boom_wave")));
    assert_eq!(value(&d, "Wave slot"), "2");
    assert_eq!(d.references.len(), 1);
    assert!(d.references[0].pack);
    assert_eq!((d.references[0].offset, d.references[0].name.as_str()), (5, "RESIDENT\\EXPLOSIONS"));
}

#[test]
fn decodes_a_wrapper_and_its_references() {
    let rel = Rel::parse(&sound_file()).unwrap();
    let d = rel.describe(&rel.entries[1]);
    assert!(d.complete);
    assert_eq!(value(&d, "Fallback sound"), "null_sound");
    assert_eq!(value(&d, "Variables"), "0");
    let offsets: Vec<usize> = d.references.iter().map(|r| r.offset).collect();
    assert_eq!(offsets, [5, 13]);
    assert_eq!(d.references[0].hash, joaat("zz_boom"));
    assert!(!d.references[0].pack);
}

#[test]
fn a_sound_that_is_not_decoded_keeps_its_header_only() {
    let rel = Rel::parse(&sound_file()).unwrap();
    let d = rel.describe(&rel.entries[2]);
    assert!(!d.complete);
    assert_eq!(d.fields.len(), 1);
    assert_eq!(d.fields[0].name, "Header flags");
}

#[test]
fn reads_the_optional_header_fields_in_bit_order() {
    // Bits 2 (volume), 6 (pan), 15 (category) and 22 (a byte).
    let flags: u32 = 1 << 2 | 1 << 6 | 1 << 15 | 1 << 22;
    let mut sound = vec![13];
    sound.extend(flags.to_le_bytes());
    sound.extend((-600i16).to_le_bytes());
    sound.extend(307u16.to_le_bytes());
    sound.extend(joaat("zz_category").to_le_bytes());
    sound.push(9);
    sound.push(1);
    sound.extend(joaat("null_sound").to_le_bytes());
    let rel = Rel::parse(&Builder::new(54).entry("multi", &sound).build()).unwrap();
    let d = rel.describe(&rel.entries[0]);
    assert!(d.complete, "{d:?}");
    assert_eq!(value(&d, "Volume"), "-600");
    assert_eq!(value(&d, "Pan"), "307");
    assert_eq!(value(&d, "Category"), format!("hash_{:08X}", joaat("zz_category")));
    assert_eq!(value(&d, "Volume curve plateau"), "9");
    assert_eq!(value(&d, "Sounds"), "1");
    assert_eq!(value(&d, "Sound 1"), "null_sound");
}

#[test]
fn a_sound_whose_length_does_not_fit_is_not_decoded() {
    // A simple sound one byte short, one with a flag bit nobody knows, and a list claiming more than it has.
    let short = plain_sound(12, &[1, 2, 3, 4, 5, 6, 7, 8]);
    let odd_flags = [12u8, 0, 0, 0, 0x40, 1, 2, 3, 4, 5, 6, 7, 8, 9];
    let greedy = plain_sound(13, &[200, 1, 2, 3, 4]);
    let file = Builder::new(54).entry("a", &short).entry("b", &odd_flags).entry("c", &greedy).build();
    let rel = Rel::parse(&file).unwrap();
    for e in &rel.entries {
        assert!(!rel.describe(e).complete);
    }
    assert!(rel.describe(&rel.entries[1]).fields.is_empty());
}

#[test]
fn decodes_lists_sets_and_random_sounds() {
    let mut random = vec![0, 2, 0xFF, 0xFF, 1];
    random.extend(joaat("null_sound").to_le_bytes());
    random.extend(1.0f32.to_le_bytes());
    let set = le(&[1, joaat("zz_fire"), joaat("null_sound")]);
    let mut streaming = le(&[1500]);
    streaming.push(0);
    let file = Builder::new(54)
        .entry("r", &plain_sound(14, &random))
        .entry("s", &plain_sound(32, &set))
        .entry("t", &plain_sound(8, &streaming))
        .build();
    let rel = Rel::parse(&file).unwrap();
    let d = rel.describe(&rel.entries[0]);
    assert!(d.complete);
    assert_eq!(value(&d, "History"), "255 255");
    assert_eq!(value(&d, "Sound 1"), "null_sound (weight 1)");
    let d = rel.describe(&rel.entries[1]);
    assert!(d.complete);
    assert_eq!(value(&d, "Sound 1"), format!("hash_{:08X} (sound null_sound)", joaat("zz_fire")));
    let d = rel.describe(&rel.entries[2]);
    assert!(d.complete);
    assert_eq!(value(&d, "Duration"), "1500");
}

#[test]
fn reads_the_settings_file_with_its_names() {
    let mut text = vec![3, 0, 0, 0, 0xAA, 0xAA, 0xAA, 0xAA];
    text.extend(b"audio:/sfx/");
    text.resize(72, 0);
    let mut number = vec![0, 1, 0, 0, 0xAA, 0xAA, 0xAA, 0xAA];
    number.extend((-5i32).to_le_bytes());
    let file = Builder::new(4).named("ROOT_PATH", &text).named("VOICES", &number).named("BLOB", &[10; 20]).build();
    let rel = Rel::parse(&file).unwrap();
    assert_eq!(rel.kind, Kind::Config);
    assert_eq!(rel.entry_name(&rel.entries[0]), "ROOT_PATH");
    assert_eq!(rel.entries[1].hash, joaat("VOICES"));
    assert_eq!(value(&rel.describe(&rel.entries[0]), "Value"), "audio:/sfx/");
    assert_eq!(value(&rel.describe(&rel.entries[1]), "Value"), "-5");
    assert_eq!(rel.type_label(&rel.entries[0]), "String");
    assert!(!rel.describe(&rel.entries[2]).complete);
}

#[test]
fn speech_entries_have_no_type() {
    let file = Builder::new(4).pack("S_FULL\\VOICE").entry("zz_line", &[1, 5, 0]).build();
    let rel = Rel::parse(&file).unwrap();
    assert_eq!(rel.kind, Kind::Speech);
    assert_eq!(rel.entry_type(&rel.entries[0]), None);
    assert_eq!(rel.type_label(&rel.entries[0]), "");
    assert!(rel.type_counts().is_empty());
    assert_eq!(rel.entry_name(&rel.entries[0]), format!("hash_{:08X}", joaat("zz_line")));
}

#[test]
fn a_speech_file_may_be_empty() {
    let file = Builder::new(4).build();
    let rel = Rel::parse(&file).unwrap();
    assert_eq!((rel.kind, rel.entries.len()), (Kind::Speech, 0));
    assert_eq!(Rel::from_xml(&file, &rel.to_xml()).unwrap(), file);
}

#[test]
fn decodes_the_lists_of_game_data() {
    let mut list = vec![39, 0, 0, 0];
    list.extend(le(&[2, joaat("zz_zone_a"), joaat("zz_zone_b")]));
    let file = Builder::new(151).entry("zones", &list).hash_ref(8).hash_ref(12).entry("zz_zone_a", &[37; 40]).build();
    let rel = Rel::parse(&file).unwrap();
    let d = rel.describe(&rel.entries[0]);
    assert!(d.complete);
    assert_eq!(rel.type_label(&rel.entries[0]), "AmbientZoneList");
    assert_eq!(value(&d, "Items"), "2");
    assert_eq!(d.references.len(), 2);
    let other = rel.describe(&rel.entries[1]);
    assert!(!other.complete && other.fields.is_empty());
}

#[test]
fn every_truncation_fails_cleanly() {
    let file = sound_file();
    for cut in 0..file.len() {
        assert!(Rel::parse(&file[..cut]).is_err(), "cut at {cut}");
    }
    assert!(Rel::parse(&file).is_ok());
    let settings = Builder::new(4).named("A", &[0; 12]).build();
    for cut in 0..settings.len() {
        assert!(Rel::parse(&settings[..cut]).is_err(), "cut at {cut}");
    }
}

#[test]
fn nonsense_fails_with_a_clear_error() {
    let message = |d: &[u8]| Rel::parse(d).unwrap_err().to_string();
    assert!(message(b"RPF7 is something else").contains("unknown type number"));
    assert!(message(&[]).contains("header"));
    // A data block longer than the file.
    let mut huge = le(&[54, u32::MAX]);
    huge.extend([0; 64]);
    assert!(message(&huge).contains("data block"));
    // Counts no file could hold.
    let mut counts = le(&[54, 4, 0, 4, 0, u32::MAX]);
    assert!(message(&counts).contains("more than the file holds"));
    counts.truncate(20);
    counts.extend(le(&[0, u32::MAX]));
    assert!(message(&counts).contains("more than the file holds"));
}

#[test]
fn an_entry_outside_the_data_is_an_error() {
    let mut file = Builder::new(54).entry("a", &plain_sound(12, &[0; 9])).build();
    // The entry's length is the last four bytes of the index, before the two empty tables.
    let at = file.len() - 12;
    file[at..at + 4].copy_from_slice(&1000u32.to_le_bytes());
    let message = Rel::parse(&file).unwrap_err().to_string();
    assert!(message.contains("lies outside the data block"), "{message}");
}

#[test]
fn references_outside_the_data_are_dropped() {
    let mut b = Builder::new(54).entry("a", &simple_sound("zz_w")).pack_ref(5);
    b.hash_refs = vec![0, 3, 9000, u32::MAX];
    let rel = Rel::parse(&b.build()).unwrap();
    let d = rel.describe(&rel.entries[0]);
    assert_eq!(d.references.len(), 1);
    assert!(d.references[0].pack);
}

#[test]
fn random_bytes_never_panic() {
    // A fixed pseudo-random stream behind each known type number.
    let mut state = 0x1234_5678u32;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    for type_number in [4u32, 10, 15, 16, 22, 54, 151] {
        for round in 0..200 {
            let mut file = le(&[type_number, next() % 64]);
            file.extend((0..round + 16).map(|_| (next() % 7) as u8));
            if let Ok(rel) = Rel::parse(&file) {
                for e in &rel.entries {
                    let _ = (rel.describe(e), rel.type_label(e), rel.entry_name(e));
                }
            }
        }
    }
}

#[test]
fn garbage_in_a_valid_container_never_panics() {
    for type_byte in 0..=255u8 {
        for len in [0usize, 1, 4, 5, 8, 12, 13, 40] {
            let mut bytes = vec![type_byte];
            bytes.extend((1..len).map(|i| (i as u8).wrapping_mul(type_byte)));
            bytes.truncate(len);
            for type_number in [4u32, 54, 151] {
                let rel = Rel::parse(&Builder::new(type_number).entry("x", &bytes).hash_ref(1).build()).unwrap();
                let _ = rel.describe(&rel.entries[0]);
            }
        }
    }
}
