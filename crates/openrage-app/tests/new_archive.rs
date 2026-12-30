//! New archives: empty ones and folders packed into one, in the mods folder or standalone.

mod common;

use common::Scratch;
use openrage_app::journal::Journal;
use openrage_app::new_archive::{Placement, create, placement};
use rage_rpf::{EntryKind, Rpf7};

fn names(rpf: &Rpf7) -> Vec<String> {
    let mut out: Vec<String> = (1..rpf.entries().len()).map(|id| rpf.path_of(id)).collect();
    out.sort();
    out
}

#[test]
fn outside_a_game_the_archive_is_a_standalone_file() {
    let s = Scratch::new("new-standalone");
    let dest = s.join("out/new.rpf");
    assert_eq!(placement(None, &dest).unwrap(), Placement::File(dest.clone()));
    let created = create(None, &dest, None, false, "x").unwrap();
    assert_eq!((created.files, created.folders, created.mods_path()), (0, 0, None));
    assert_eq!(created.bytes, std::fs::metadata(&dest).unwrap().len());
    let rpf = Rpf7::open(&dest, None).unwrap();
    assert_eq!(rpf.entries().len(), 1, "only the root");
    assert!(create(None, &dest, None, false, "x").unwrap_err().to_string().contains("already exists"));
    create(None, &dest, None, true, "x").expect("replaced on request");
    assert!(!s.join("out/new.rpf.part").exists());
}

#[test]
fn names_must_end_in_rpf() {
    let s = Scratch::new("new-name");
    let err = create(None, &s.join("new.zip"), None, false, "x").unwrap_err();
    assert_eq!(err.to_string(), "new.zip: an archive's name has to end in .rpf (GTA IV: .img)");
}

#[test]
fn in_the_game_folder_it_goes_into_the_mods_folder_and_can_be_undone() {
    let s = Scratch::new("new-in-game");
    let game = s.join("game");
    std::fs::create_dir_all(game.join("update/x64/dlcpacks")).unwrap();
    let asked = game.join("update/x64/dlcpacks/mypack/dlc.rpf");
    assert_eq!(placement(Some(&game), &asked).unwrap(), Placement::Mods("update/x64/dlcpacks/mypack/dlc.rpf".into()));
    let in_mods = game.join("mods/update/x64/dlcpacks/mypack/dlc.rpf");
    assert_eq!(placement(Some(&game), &in_mods).unwrap(), Placement::Mods("update/x64/dlcpacks/mypack/dlc.rpf".into()));

    let created = create(Some(&game), &asked, None, false, "New archive dlc.rpf").unwrap();
    assert!(created.path.ends_with("mods/update/x64/dlcpacks/mypack/dlc.rpf") && created.path.is_file());
    assert!(!created.path.to_string_lossy().starts_with(r"\\?\"), "a plain path: {}", created.path.display());
    assert!(!asked.exists(), "the game's own folder is not touched");
    assert!(create(Some(&game), &in_mods, None, true, "x").unwrap_err().to_string().contains("already exists"));

    let journal = Journal::new(&game.join("mods"));
    assert_eq!(journal.entries().unwrap()[0].description, "New archive dlc.rpf");
    journal.undo_last().unwrap();
    assert!(!created.path.exists());
}

#[test]
fn games_that_would_not_open_an_archive_get_none() {
    let s = Scratch::new("new-refused");
    s.write("gta4/GTAIV.exe", b"");
    s.write("rdr2/RDR2.exe", b"");
    s.write("gta5/GTA5.exe", b"");
    let refused = |game: &str, name: &str| {
        let game = s.join(game);
        placement(Some(&game), &game.join(name)).unwrap_err().to_string()
    };
    assert!(refused("gta4", "pc/x.rpf").contains("only as .img"));
    assert!(refused("gta5", "x64/x.img").contains("has to end in .rpf"));
    let err = refused("rdr2", "x.rpf");
    assert!(err.contains("only be created for GTA V and GTA IV") && err.contains("RDR2"), "{err}");
}

#[test]
fn a_folder_becomes_an_image_archive_of_gta4_that_can_be_undone() {
    let s = Scratch::new("new-img");
    let game = s.join("gta4");
    s.write("gta4/GTAIV.exe", b"");
    s.write("src/a.txt", b"first");
    s.write("src/B.dat", &[7; 5000]);
    let asked = game.join("pc/data/maps/new.img");
    let created = create(Some(&game), &asked, Some(&s.join("src")), false, "Packed src").unwrap();
    assert_eq!((created.files, created.mods_path()), (2, Some("pc/data/maps/new.img")));
    assert!(!asked.exists(), "the game's own folder is not touched");
    let img = rage_rpf::gta4::Gta4Archive::open(&created.path, None).unwrap();
    let read = |name: &str| img.read(img.find_child(rage_rpf::gta4::Gta4Archive::ROOT, name).unwrap()).unwrap();
    assert_eq!((read("a.txt"), read("b.dat")), (b"first".to_vec(), vec![7; 5000]));
    Journal::new(created.path.ancestors().nth(4).unwrap()).undo_last().unwrap();
    assert!(!created.path.exists());

    s.write("src/sub/c.txt", b"");
    let err = create(Some(&game), &asked, Some(&s.join("src")), false, "x").unwrap_err().to_string();
    assert!(err.contains("only holds files"), "{err}");
    let empty = create(None, &s.join("empty.img"), None, false, "x").unwrap();
    assert_eq!(empty.bytes, 2048);
}

#[test]
fn a_folder_is_packed_with_empty_folders_nested_archives_and_resources() {
    let s = Scratch::new("new-pack");
    s.write("src/content.xml", b"<CDataFileMgr__ContentsOfDataFileXml />");
    s.write("src/data/a.meta", b"meta".repeat(100).as_slice());
    std::fs::create_dir_all(s.join("src/empty")).unwrap();
    s.write("src/x64/models.rpf/m.txt", b"inner");
    s.write("src/Thumbs.db", b"skip me");
    let mut rsc = b"RSC7".to_vec();
    rsc.extend([0u8; 12]);
    rsc.extend([1u8; 32]);
    s.write("src/r.ydr", &rsc);

    let created = create(None, &s.join("out.rpf"), Some(&s.join("src")), false, "x").unwrap();
    assert_eq!((created.files, created.folders), (5, 3));
    let rpf = Rpf7::open(&s.join("out.rpf"), None).unwrap();
    assert_eq!(
        names(&rpf),
        ["content.xml", "data", "data/a.meta", "empty", "r.ydr", "x64", "x64/models.rpf"].map(String::from)
    );
    let meta = rpf.find_child(rpf.find_child(0, "data").unwrap(), "a.meta").unwrap();
    assert_eq!(rpf.read(meta).unwrap(), b"meta".repeat(100));
    let ydr = rpf.find_child(0, "r.ydr").unwrap();
    assert!(matches!(rpf.entry(ydr).kind, EntryKind::Resource { .. }));
    let nested = rpf.open_child(rpf.find_child(rpf.find_child(0, "x64").unwrap(), "models.rpf").unwrap()).unwrap();
    assert_eq!(nested.read(nested.find_child(0, "m.txt").unwrap()).unwrap(), b"inner");
}

#[test]
fn an_archive_is_not_written_into_the_folder_it_packs() {
    let s = Scratch::new("new-pack-self");
    s.write("src/a.txt", b"a");
    let err = create(None, &s.join("src/out.rpf"), Some(&s.join("src")), false, "x").unwrap_err();
    assert!(err.to_string().contains("into the folder that is packed"), "{err}");
    assert!(create(None, &s.join("o.rpf"), Some(&s.join("missing")), false, "x").is_err());
}
