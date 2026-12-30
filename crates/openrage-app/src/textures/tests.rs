use super::*;
use rage_formats::texture::{Dimension, Format, Texture};
use rage_resource::{Resource, ResourceError};
use std::path::PathBuf;

fn texture(name: &str, w: u32, h: u32, levels: u32, format: Format) -> Texture {
    let t = Texture {
        name: name.into(),
        width: w,
        height: h,
        depth: 1,
        levels,
        format,
        dimension: Dimension::Texture2D,
        usage: 0,
        data: Vec::new(),
    };
    let size = t.expected_size().unwrap();
    Texture { data: vec![0xAB; size], ..t }
}

fn empty_resource() -> Resource {
    Resource { version: 0, system: Vec::new(), graphics: Vec::new() }
}

#[test]
fn gta5_models_are_told_by_their_last_extension() {
    assert_eq!(gta5_model_ext("x64a.rpf/vehicles/adder.ydr"), Some("ydr"));
    assert_eq!(gta5_model_ext("adder.YFT"), Some("yft"));
    assert_eq!(gta5_model_ext("a/b.c/peds.Ydd"), Some("ydd"));
    assert_eq!(gta5_model_ext("adder.ytd"), None);
    assert_eq!(gta5_model_ext("ydr"), Some("ydr"));
    assert_eq!(gta5_model_ext("adder.ydr.bak"), None);
}

#[test]
fn gta4_models_are_wdr_files() {
    assert!(is_gta4_model("pc/models/x.wdr"));
    assert!(is_gta4_model("X.WDR"));
    assert!(!is_gta4_model("x.wtd"));
    assert!(!is_gta4_model("x.wdr.bak"));
}

#[test]
fn a_model_is_a_wdr_or_a_gta5_drawable() {
    for model in ["a.wdr", "a.ydr", "a.yft", "a.ydd"] {
        assert!(is_model(model), "{model}");
    }
    for other in ["a.ytd", "a.wtd", "a.rpf", "a"] {
        assert!(!is_model(other), "{other}");
    }
}

#[test]
fn the_journal_text_names_the_file_and_the_edit() {
    let set = |n: &str| Edit::Set(texture(n, 4, 4, 1, Format::B8G8R8A8_UNORM));
    assert_eq!(describe("x64a.rpf/adder.ytd", &[set("body")]), "Put texture body into adder.ytd");
    assert_eq!(describe("x64a.rpf/adder.ytd", &[Edit::Remove("body".into())]), "Removed texture body from adder.ytd");
    assert_eq!(
        describe("adder.ytd", &[set("a"), set("b"), Edit::Remove("c".into())]),
        "Changed 3 textures in adder.ytd"
    );
    assert_eq!(describe("adder.ytd", &[]), "Changed 0 textures in adder.ytd");
}

#[test]
fn the_error_for_a_file_outside_archives_names_it() {
    assert_eq!(not_in_archive("a/b.ytd"), "a/b.ytd is not a file inside an archive");
}

#[test]
fn a_loose_file_that_is_no_resource_cannot_be_edited() {
    let folder = Folder::new("no-resource");
    let file = folder.0.join("x.ytd");
    let edit = || edit_node(Node::PlainFile(file.clone()), "lml/x.ytd", &[]).unwrap_err().to_string();
    assert!(edit().starts_with("reading "));
    std::fs::write(&file, "not a resource").unwrap();
    assert!(edit().contains("lml/x.ytd"), "{}", edit());
}

#[test]
fn folders_cannot_be_edited() {
    let err = edit_node(Node::Dir(PathBuf::from(".")), "somewhere", &[]).unwrap_err();
    assert_eq!(err.to_string(), "somewhere is not a file inside an archive");
}

#[test]
fn only_missing_room_is_a_reason_to_skip_a_check() {
    let format = |m: &str| ResourceError::Format(m.into());
    assert!(no_room(&format("the texture does not fit")));
    assert!(no_room(&format("there is no room left")));
    assert!(no_room(&format("all pages are used")));
    assert!(!no_room(&format("bad magic")));
}

#[test]
fn texture_keys_ignore_the_case_of_the_name_only() {
    let a = texture("Body", 4, 4, 1, Format::B8G8R8A8_UNORM);
    let mut b = a.clone();
    b.name = "bODY".into();
    assert_eq!(texture_key(&a), texture_key(&b));
    b.data[0] ^= 1;
    assert_ne!(texture_key(&a), texture_key(&b));
    let (name, w, h, levels, format, _) = texture_key(&a);
    assert_eq!((name.as_str(), w, h, levels, format), ("body", 4, 4, 1, Format::B8G8R8A8_UNORM.0));
}

fn dictionary(textures: Vec<Texture>) -> rage_formats::ytd::TextureDictionary {
    rage_formats::ytd::TextureDictionary {
        textures,
        errors: Vec::new(),
        layout: rage_formats::ytd::Layout::Legacy,
        version: 13,
        root: Vec::new(),
        stored: Vec::new(),
    }
}

#[test]
fn textures_match_in_any_order_and_only_when_all_agree() {
    let a = texture("a", 4, 4, 1, Format::B8G8R8A8_UNORM);
    let b = texture("b", 8, 8, 1, Format::B8G8R8A8_UNORM);
    let dict = dictionary(vec![a.clone(), b.clone()]);
    assert!(textures_match(vec![texture_key(&b), texture_key(&a)], &dict));
    assert!(!textures_match(vec![texture_key(&a)], &dict));
    let mut changed = b.clone();
    changed.data[3] = 0;
    assert!(!textures_match(vec![texture_key(&a), texture_key(&changed)], &dict));
}

#[test]
fn a_file_that_is_no_model_has_nothing_to_check() {
    let verdict = check_model_textures(&empty_resource(), "x64a.rpf/adder.ytd", 0, 0).unwrap();
    assert_eq!(verdict, ModelCheck::NoTextures);
}

#[test]
fn a_model_that_cannot_be_read_is_an_error_not_a_verdict() {
    assert!(check_model_textures(&empty_resource(), "adder.ydr", 0, 0).is_err());
}

#[test]
fn the_textures_of_a_model_that_cannot_be_read_are_none() {
    assert!(gta5_model_textures(&empty_resource(), "adder.ydr").is_none());
    assert!(gta5_model_textures(&empty_resource(), "adder.ytd").is_none());
    assert!(gta4_model_textures(&empty_resource()).is_none());
}

fn picture_file(name: &str, w: u32, h: u32) -> PathBuf {
    let rgba: Vec<u8> = (0..w * h).flat_map(|i| [(i % w * 255 / w) as u8, (i / w * 255 / h) as u8, 80, 255]).collect();
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-pictures").join(std::process::id().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, rage_formats::png(w, h, &rgba).unwrap()).unwrap();
    path
}

fn stored(format: Format) -> Texture {
    Texture {
        name: "old".into(),
        width: 64,
        height: 32,
        depth: 1,
        levels: 1,
        format,
        dimension: Dimension::Texture2D,
        usage: 20,
        data: Vec::new(),
    }
}

#[test]
fn a_picture_becomes_a_texture_like_the_one_it_replaces() {
    let path = picture_file("like.png", 20, 12);
    let old = stored(Format::BC3_UNORM_SRGB);
    let t = texture_from_file("old", &path, &ImportOptions::default(), Some(&old)).unwrap();
    assert_eq!((t.width, t.height, t.format), (20, 12, Format::BC3_UNORM_SRGB));
    assert_eq!(t.data.len(), t.expected_size().unwrap());
    // Nothing to follow: BC1 for an opaque picture, colour unless the name says it holds data.
    let new = texture_from_file("new_ab", &path, &ImportOptions::default(), None).unwrap();
    assert_eq!(new.format, Format::BC1_UNORM_SRGB);
    let normals = texture_from_file("new_nm", &path, &ImportOptions::default(), None).unwrap();
    assert_eq!(normals.format, Format::BC1_UNORM);
}

#[test]
fn only_maps_of_data_are_linear_by_name() {
    for data in ["rock_nm", "ROCK_N", "rock_ma", "rock_mb"] {
        assert!(!srgb_by_name(data), "{data}");
    }
    for colour in ["rock_ab", "rock_abal", "rock", "enamel", "name"] {
        assert!(srgb_by_name(colour), "{colour}");
    }
}

#[test]
fn import_options_override_the_old_texture() {
    use rage_formats::texture::encode::Codec;
    let path = picture_file("opts.png", 20, 12);
    let old = stored(Format::BC1_UNORM_SRGB);
    let options =
        ImportOptions { codec: Some(Codec::Bc7), size: Some(ImportSize::Same), levels: Some(3), srgb: Some(false) };
    let t = texture_from_file("old", &path, &options, Some(&old)).unwrap();
    assert_eq!((t.width, t.height, t.levels, t.format), (64, 32, 3, Format::BC7_UNORM));
    let options = ImportOptions { size: Some(ImportSize::Same), ..Default::default() };
    assert!(texture_from_file("new", &path, &options, None).is_err());
}

#[test]
fn import_sizes_are_parsed() {
    assert_eq!(ImportSize::parse("256x128"), Some(ImportSize::Pixels(256, 128)));
    assert_eq!(ImportSize::parse("SAME"), Some(ImportSize::Same));
    assert_eq!(ImportSize::parse("big"), None);
    assert_eq!(ImportSize::parse("12x"), None);
}

#[test]
fn a_missing_picture_names_the_file() {
    let err =
        texture_from_file("x", &PathBuf::from("no-such-picture.png"), &ImportOptions::default(), None).unwrap_err();
    assert!(err.to_string().starts_with("reading no-such-picture.png"), "{err}");
}

/// A folder of its own below the scratch pictures, empty.
fn scratch_folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-pictures")
        .join(std::process::id().to_string())
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn read_back(file: &[u8]) -> rage_formats::ytd::TextureDictionary {
    let res = rage_rpf::rpf8::parse_resource_file(file).unwrap();
    rage_formats::ytd::parse_rdr2(&res).unwrap()
}

#[test]
fn a_folder_of_pictures_becomes_a_dictionary_that_reads_back() {
    let dir = scratch_folder("new-dictionary");
    for (name, w, h) in [("rock_ab.png", 20, 12), ("rock_nm.png", 16, 16)] {
        std::fs::copy(picture_file(name, w, h), dir.join(name)).unwrap();
    }
    let flat = texture("flat", 8, 8, 1, Format::BC1_UNORM);
    std::fs::write(dir.join("flat.DDS"), rage_formats::dds::to_dds(&flat)).unwrap();
    // What is no picture, and what lies in a subfolder, is left out.
    std::fs::write(dir.join("notes.txt"), b"not a picture").unwrap();
    std::fs::create_dir_all(dir.join("more")).unwrap();
    std::fs::copy(picture_file("deep.png", 8, 8), dir.join("more/deep.png")).unwrap();

    let made = dictionary_from_folder(rage_formats::ytd::Layout::Rdr2, &dir, &ImportOptions::default()).unwrap();
    let names: Vec<&str> = made.textures.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["flat", "rock_ab", "rock_nm"]);
    // Colour by default, data for a normal map by its name; a DDS file as it is.
    let formats: Vec<Format> = made.textures.iter().map(|t| t.format).collect();
    assert_eq!(formats, [Format::BC1_UNORM, Format::BC1_UNORM_SRGB, Format::BC1_UNORM]);

    let dict = read_back(&made.file);
    assert!(dict.errors.is_empty(), "{:?}", dict.errors);
    let mut read: Vec<_> =
        dict.textures.iter().map(|t| (t.name.clone(), t.width, t.height, t.levels, t.format)).collect();
    read.sort_by(|a, b| a.0.cmp(&b.0));
    let mut want: Vec<_> =
        made.textures.iter().map(|t| (t.name.clone(), t.width, t.height, t.levels, t.format)).collect();
    want.sort_by(|a, b| a.0.cmp(&b.0));
    // BC1 is made of 4x4 blocks: 20x12 stays, 16x16 stays.
    assert_eq!(read, want);
    for t in &dict.textures {
        let made = made.textures.iter().find(|m| m.name == t.name).unwrap();
        assert!(t.data == made.data, "{}: other pixels", t.name);
    }
}

#[test]
fn a_folder_without_pictures_or_with_a_name_twice_makes_no_dictionary() {
    let empty = scratch_folder("new-dictionary-empty");
    std::fs::write(empty.join("readme.txt"), b"x").unwrap();
    let err = dictionary_from_folder(rage_formats::ytd::Layout::Rdr2, &empty, &ImportOptions::default()).err().unwrap();
    assert!(err.to_string().contains("holds no pictures"), "{err}");

    let twice = scratch_folder("new-dictionary-twice");
    std::fs::copy(picture_file("same.png", 8, 8), twice.join("same.png")).unwrap();
    std::fs::write(twice.join("SAME.dds"), rage_formats::dds::to_dds(&texture("same", 8, 8, 1, Format::BC1_UNORM)))
        .unwrap();
    let err = dictionary_from_folder(rage_formats::ytd::Layout::Rdr2, &twice, &ImportOptions::default()).err().unwrap();
    assert!(err.to_string().contains("already made from another file"), "{err}");

    let err =
        dictionary_from_folder(rage_formats::ytd::Layout::Rdr2, &twice.join("missing"), &ImportOptions::default())
            .err()
            .unwrap();
    assert!(err.to_string().starts_with("reading "), "{err}");
}

/// A folder that is gone again after the test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("openrage-textures-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const LAYOUTS: [(rage_formats::ytd::Layout, &str); 4] = [
    (rage_formats::ytd::Layout::Gta4, "x.wtd"),
    (rage_formats::ytd::Layout::Legacy, "x.ytd"),
    (rage_formats::ytd::Layout::Enhanced, "x.ytd"),
    (rage_formats::ytd::Layout::Rdr2, "x.ytd"),
];

#[test]
fn a_file_on_disk_is_changed_the_same_way_for_every_game() {
    for (layout, name) in LAYOUTS {
        let dir = Folder::new(&format!("disk-{layout:?}"));
        let path = dir.0.join(name);
        loose::write_new(&path, &new_dictionary(layout, &[]).unwrap()).unwrap();
        assert!(loose::write_new(&path, b"other").is_err(), "never over another file");
        assert!(loose::is_resource(&path));
        let first = std::fs::read(&path).unwrap();
        assert!(loose_dictionary(&path).unwrap().textures.is_empty());

        let set = |n: &str| Edit::Set(texture(n, 8, 8, 1, Format::BC1_UNORM));
        let r = loose::edit_on_disk(&path, &[set("one"), set("two")]).unwrap();
        assert_eq!((r.added, r.replaced, r.removed), (2, 0, 0), "{layout:?}");
        let edits = [Edit::Rename { from: "one".into(), to: "three".into() }, Edit::Remove("two".into())];
        loose::edit_on_disk(&path, &edits).unwrap();
        let dict = loose_dictionary(&path).unwrap();
        assert_eq!(dict.layout, layout);
        assert_eq!(dict.textures.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["three"]);
        // The file as it was before the first change, not before the last.
        assert_eq!(std::fs::read(loose::backup_of(&path)).unwrap(), first);
        // An edit that fails leaves the file alone.
        let before = std::fs::read(&path).unwrap();
        assert!(loose::edit_on_disk(&path, &[Edit::Remove("nothing".into())]).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
}

#[test]
fn an_exported_folder_goes_back_into_its_dictionary() {
    // Names with a dot in them share what is before it; some have characters no file name can have.
    let names = ["a.1", "a.2", "dir/tex", "50%", "Plain"];
    for (layout, name) in LAYOUTS {
        let dir = Folder::new(&format!("folder-{layout:?}"));
        let textures: Vec<Texture> = names
            .iter()
            .zip(1u8..)
            .map(|(n, fill)| {
                let t = texture(n, 8, 8, 1, Format::BC1_UNORM);
                Texture { data: vec![fill; t.data.len()], ..t }
            })
            .collect();
        let file = new_dictionary(layout, &textures).unwrap();
        let dict = loose::read(&file, name).unwrap();
        assert_eq!(dict.textures.len(), names.len(), "{:?}", dict.errors);
        for t in &dict.textures {
            std::fs::write(dir.0.join(export_name(&t.name, "dds")), rage_formats::dds::to_dds(t)).unwrap();
        }
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), names.len(), "each its own file");
        let paths = [dir.0.clone()];
        let made = edits_from_files(Some(&dict), &paths, &ImportOptions::default(), false).unwrap();
        assert_eq!((made.replaced.len(), made.added.len()), (names.len(), 0), "{:?}", made.added);
        let result = loose::edited(file, name, &made.edits).unwrap();
        assert!(result.in_place, "{layout:?}");
        let after = loose::read(&result.file, name).unwrap();
        for t in &textures {
            let same = after.textures.iter().find(|a| a.name.eq_ignore_ascii_case(&t.name)).unwrap();
            assert_eq!(same.data, t.data, "{}", t.name);
        }
    }
}

#[test]
fn pictures_without_a_texture_of_their_name_are_added() {
    let dir = Folder::new("several");
    let dds = |n: &str| rage_formats::dds::to_dds(&texture(n, 8, 8, 1, Format::BC1_UNORM));
    std::fs::write(dir.0.join("ONE.dds"), dds("one")).unwrap();
    std::fs::write(dir.0.join("new%2fname.dds"), dds("new")).unwrap();
    std::fs::write(dir.0.join("readme.txt"), b"no picture").unwrap();
    let old = new_dictionary(rage_formats::ytd::Layout::Legacy, &[texture("one", 8, 8, 1, Format::BC1_UNORM)]).unwrap();
    let dict = loose::read(&old, "x.ytd").unwrap();
    let paths = [dir.0.clone()];
    let made = edits_from_files(Some(&dict), &paths, &ImportOptions::default(), false).unwrap();
    assert_eq!((made.replaced, made.added), (vec!["one".to_owned()], vec!["new/name".to_owned()]));

    let twice = [dir.0.clone(), dir.0.join("ONE.dds")];
    let err = edits_from_files(Some(&dict), &twice, &ImportOptions::default(), false).unwrap_err();
    assert!(err.to_string().ends_with("are both for the texture one"), "{err}");
    let empty = Folder::new("several-empty");
    assert!(edits_from_files(Some(&dict), std::slice::from_ref(&empty.0), &ImportOptions::default(), false).is_err());
}

#[test]
fn what_is_no_dictionary_says_so() {
    for data in [&b""[..], b"RSC7", b"RSC\x05", b"something else entirely"] {
        assert!(loose::read(data, "x.ytd").is_err());
        assert!(loose::edited(data.to_vec(), "x.ytd", &[]).is_err());
    }
}
