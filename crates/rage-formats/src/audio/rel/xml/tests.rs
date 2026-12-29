use rage_core::hash::joaat;

use super::super::Kind;
use super::super::tests::{Builder, plain_sound, simple_sound, sound_file};
use super::*;

fn xml_of(file: &[u8]) -> String {
    Rel::parse(file).unwrap().to_xml()
}

fn written(file: &[u8], from: &str, to: &str) -> Result<Vec<u8>, RelError> {
    let xml = xml_of(file);
    assert_eq!(xml.matches(from).count(), 1, "{from} in {xml}");
    Rel::from_xml(file, &xml.replace(from, to))
}

/// The entry called `name`: its bytes and references.
fn item(file: &[u8], name: &str) -> Item {
    let rel = Rel::parse(file).unwrap();
    rel.item(rel.entries.iter().find(|e| e.hash == joaat(name)).unwrap())
}

fn le(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Game data whose entries start at multiples of 16, in the order of the game's index, with the
/// place of a name in each: a list with references, a zone too short to be read, another list.
fn game_file() -> Vec<u8> {
    let list = |names: &[&str]| {
        let mut out = vec![39, 1, 2, 3];
        out.extend(le(&[names.len() as u32]));
        names.iter().for_each(|n| out.extend(joaat(n).to_le_bytes()));
        out
    };
    let mut entries = [("zz_list_a", list(&["null_sound"])), ("zz_zone", vec![37; 21]), ("zz_list_b", list(&[]))];
    entries.sort_by_key(|(name, _)| (joaat(name) as u8, joaat(name)));
    let mut b = Builder::new(151).gap(12);
    for (name, bytes) in &entries {
        b = b.entry(name, bytes).gap(bytes.len().next_multiple_of(16) - bytes.len());
    }
    b.build()
}

#[test]
fn sounds_read_as_xml() {
    let xml = xml_of(&sound_file());
    let hash = |name: &str| format!("hash_{:08X}", joaat(name));
    let expected = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<AudioData type=\"54\">\n <WavePacks>\n  \
         <Item>RESIDENT\\EXPLOSIONS</Item>\n </WavePacks>\n <Items>\n  <Item name=\"{}\" type=\"SimpleSound\">\n   \
         <WavePack>RESIDENT\\EXPLOSIONS</WavePack>\n   <Wave>{}</Wave>\n   <WaveSlot value=\"2\" />\n  </Item>\n  \
         <Item name=\"{}\" type=\"WrapperSound\">\n   <Sound>{}</Sound>\n   <LastPlayTime value=\"0\" />\n   \
         <FallbackSound>null_sound</FallbackSound>\n   <MinRepeatTime value=\"0\" />\n   <Variables />\n  </Item>\n",
        hash("zz_boom"),
        hash("zz_boom_wave"),
        hash("zz_boom_wrapper"),
        hash("zz_boom")
    );
    assert!(xml.starts_with(&expected), "{xml}");
    // The last one does not fit its type, so it is there as its bytes.
    assert!(xml.contains("type=\"EnvelopeSound\">\n   <Bytes>02 AA AA AA AA 07 07"), "{xml}");
}

#[test]
fn an_unchanged_xml_gives_the_same_bytes() {
    for file in [sound_file(), game_file()] {
        assert_eq!(Rel::from_xml(&file, &xml_of(&file)).unwrap(), file);
        // Also when everything is written anew.
        let rel = Rel::parse(&file).unwrap();
        assert_eq!(rel.rebuilt(None, &HashMap::new(), &[]).unwrap(), file);
        assert_eq!(rel.rebuilt(Some(&rel.pack_names), &HashMap::new(), &[]).unwrap(), file);
    }
}

#[test]
fn a_changed_number_changes_only_its_bytes() {
    let file = sound_file();
    let new = written(&file, "<WaveSlot value=\"2\" />", "<WaveSlot value=\"200\" />").unwrap();
    let differ: Vec<usize> = (0..file.len()).filter(|&i| file[i] != new[i]).collect();
    // The last byte of the first entry, which is 14 bytes long and starts at 4 in the data.
    assert_eq!((new.len(), differ), (file.len(), vec![8 + 4 + 13]));
    assert_eq!(new[25], 200);
}

#[test]
fn an_item_that_grows_moves_the_ones_behind_it_with_their_references() {
    let file = sound_file();
    let list = "<Variables>\n<Item><Variable>zz_var</Variable><Value value=\"3\" /></Item>\n</Variables>";
    let new = written(&file, "<Variables />", list).unwrap();
    let wrapper = item(&new, "zz_boom_wrapper");
    assert_eq!(wrapper.bytes[19..], [&[1][..], &joaat("zz_var").to_le_bytes(), &[3]].concat());
    assert_eq!(wrapper.entries, [5, 13]);
    for name in ["zz_boom", "zz_boom_envelope"] {
        assert_eq!(item(&new, name), item(&file, name), "{name}");
    }

    // Game data stays at multiples of 16.
    let file = game_file();
    let from = "<Item>null_sound</Item>\n";
    let new = written(&file, from, &from.repeat(5)).unwrap();
    let rel = Rel::parse(&new).unwrap();
    assert!(rel.entries.iter().all(|e| e.offset % 16 == 0), "{:?}", rel.entries);
    assert_eq!(item(&new, "zz_list_a").bytes.len(), 8 + 5 * 4);
    assert_eq!(item(&new, "zz_list_a").bytes[..4], [39, 1, 2, 3], "the place of the name stays");
    for name in ["zz_zone", "zz_list_b"] {
        assert_eq!(item(&new, name), item(&file, name), "{name}");
    }
}

#[test]
fn sounds_have_an_optional_header() {
    let file = sound_file();
    let header = "<Header><Pan value=\"307\" /><Volume value=\"-600\" /></Header><Sound>";
    let new = written(&file, "<Sound>", header).unwrap();
    let bytes = item(&new, "zz_boom_wrapper").bytes;
    assert_eq!(bytes[1..9], [&(1u32 << 2 | 1 << 6).to_le_bytes()[..], &(-600i16).to_le_bytes(), &[51, 1]].concat());
    assert!(xml_of(&new).contains("<Header>\n    <Volume value=\"-600\" />\n    <Pan value=\"307\" />\n   </Header>"));
    // No field is not the same as no header.
    let empty = written(&file, "<Sound>", "<Header /><Sound>").unwrap();
    assert_eq!(item(&empty, "zz_boom_wrapper").bytes[1..5], [0; 4]);
    assert!(xml_of(&empty).contains("<Header />"));
}

#[test]
fn a_new_item_goes_where_the_index_has_its_place() {
    let file = game_file();
    let new = written(&file, "\n </Items>", "<Item name=\"zz_new\" type=\"AmbientZoneList\"><Items /></Item></Items>");
    let new = new.unwrap();
    let rel = Rel::parse(&new).unwrap();
    assert_eq!(rel.entries.len(), 4);
    assert!(rel.entries.is_sorted_by_key(|e| (e.hash as u8, e.hash)), "{:?}", rel.entries);
    assert_eq!(item(&new, "zz_new").bytes, [39, 0, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn a_new_wave_pack_joins_the_table() {
    let file = sound_file();
    let new = written(&file, " </WavePacks>", "<Item>DLC_ZZ\\NEW</Item></WavePacks>").unwrap();
    let rel = Rel::parse(&new).unwrap();
    assert_eq!(rel.pack_names, ["RESIDENT\\EXPLOSIONS", "DLC_ZZ\\NEW"]);
    let text = xml_of(&file).replace("<WavePack>RESIDENT\\EXPLOSIONS<", "<WavePack>DLC_ZZ\\NEW<");
    assert_eq!(item(&Rel::from_xml(&file, &text).unwrap(), "zz_boom").bytes[5..9], joaat("dlc_zz/new").to_le_bytes());
}

#[test]
fn what_is_missing_or_does_not_fit_is_refused() {
    let file = sound_file();
    let refused = |from: &str, to: &str| written(&file, from, to).unwrap_err().to_string();
    assert!(refused("   <WaveSlot value=\"2\" />\n", "").contains("<WaveSlot> is missing"));
    assert!(refused("value=\"2\"", "value=\"256\"").contains("no number that <WaveSlot> can hold"));
    assert!(refused("value=\"2\"", "value=\"-1\"").contains("line 10"));
    assert!(refused("<WaveSlot", "<Loud value=\"1\" /><WaveSlot").contains("<Loud> is not a field here"));
    assert!(refused("\"SimpleSound\"", "\"NoSound\"").contains("no known type"));
    assert!(refused("type=\"54\"", "type=\"151\"").contains("type 54"));
    let xml = xml_of(&file);
    let start = xml.find("  <Item name=").unwrap();
    let end = start + xml[start..].find("  </Item>").unwrap() + "  </Item>\n".len();
    let without = format!("{}{}", &xml[..start], &xml[end..]);
    assert!(Rel::from_xml(&file, &without).unwrap_err().to_string().contains("1 items of the file are missing"));
    let twice = xml.replace("\n </Items>", &format!("\n{} </Items>", &xml[start..end]));
    assert!(Rel::from_xml(&file, &twice).unwrap_err().to_string().contains("more often"));
}

#[test]
fn bytes_with_references_keep_their_length() {
    // A sound a byte too long, whose reference the file lists.
    let odd = plain_sound(13, &[1, 1, 2, 3, 4, 9]);
    let file = Builder::new(54).entry("zz_odd", &odd).hash_ref(6).build();
    assert!(xml_of(&file).contains("<Bytes>0D AA AA AA AA 01 01 02 03 04 09</Bytes>"));
    let new = written(&file, "04 09", "05 09").unwrap();
    assert_eq!(item(&new, "zz_odd").entries, [6]);
    assert!(written(&file, "04 09", "04").unwrap_err().to_string().contains("keep their length"));
    // References the layout does not expect: the bytes, too.
    let file = Builder::new(54).entry("zz_boom", &simple_sound("zz_w")).pack_ref(5).hash_ref(9).build();
    assert!(xml_of(&file).contains("<Bytes>"));
}

#[test]
fn settings_have_names_and_any_text() {
    let mut text = vec![3, 0, 0, 0, 0xAA, 0xAA, 0xAA, 0xAA];
    text.extend(b"a\\b\n<\xE9");
    text.resize(72, 0);
    let mut number = vec![2, 0, 0, 0, 0xAA, 0xAA, 0xAA, 0xAA];
    number.extend(f32::NAN.to_le_bytes());
    let file = Builder::new(4).named("PATH", &text).named("NUMBER", &number).build();
    assert_eq!(Rel::parse(&file).unwrap().kind, Kind::Config);
    let xml = xml_of(&file);
    assert!(xml.contains("<Item name=\"PATH\" type=\"String\">"), "{xml}");
    assert!(xml.contains("<Value>a\\\\b\\x0A&lt;\\xE9</Value>"), "{xml}");
    assert!(xml.contains("<Value value=\"0x7FC00000\" />"), "{xml}");
    assert!(!xml.contains("<Bytes>"), "{xml}");
    let new = written(&file, "0x7FC00000", "0.1").unwrap();
    assert_eq!(item(&new, "NUMBER").bytes[8..], 0.1f32.to_le_bytes());
    assert!(xml_of(&new).contains("<Value value=\"0.1\" />"));
}

#[test]
fn garbage_reads_as_bytes_and_comes_back() {
    for type_number in [4u32, 10, 15, 16, 22, 54, 149, 151] {
        for type_byte in 0..=255u8 {
            for len in [1usize, 4, 9, 40, 200] {
                let mut bytes = vec![type_byte];
                bytes.extend((1..len).map(|i| (i as u8).wrapping_mul(type_byte) % 5));
                let file = Builder::new(type_number).entry("x", &bytes).build();
                assert_eq!(Rel::from_xml(&file, &xml_of(&file)).unwrap(), file, "{type_number} {type_byte} {len}");
            }
        }
    }
}
