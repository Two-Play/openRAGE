//! New `.ymap` and `.ytyp` files in the archives and folders of a game: made, edited as XML, saved and read again.

use std::fs;
use std::path::{Path, PathBuf};

use openrage_app::install::{self, Op};
use openrage_app::metadata::{self, Original};
use openrage_app::new_map::{empty, possible};
use rage_rpf::rpf8_editor::{Rpf8Editor, empty_archive};
use rage_rpf::vfs::Node;

fn game(name: &str, exe: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openrage-new-map-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("x64")).unwrap();
    fs::write(dir.join(exe), b"").unwrap();
    dir
}

/// The file at `vpath` as an editor gets it.
fn original(game: &Path, vpath: &str) -> Original {
    match rage_mods::resolve(game, vpath, None).unwrap().0 {
        Node::Rpf8File(rpf, i) => Original { data: rpf.read(&rpf.entries().unwrap()[i]).unwrap(), rdr2: true },
        Node::ArchiveFile(archive, i) => Original { data: archive.read(i).unwrap(), rdr2: false },
        Node::PlainFile(path) => Original { data: fs::read(path).unwrap(), rdr2: rage_mods::overlay::is_rdr2(game) },
        _ => panic!("{vpath} is no file"),
    }
}

/// Puts `data` at `vpath`, in an archive or on disk.
fn put(game: &Path, vpath: &str, data: Vec<u8>) {
    if install::split(game, vpath).is_some() {
        install::apply_at(game, None, vpath, Op::Set(data), "Test").unwrap();
    } else {
        install::put_loose(game, vpath, &data, "Test").unwrap();
    }
}

/// Makes `vpath`, puts an item into its list `list` as XML, saves it, and does so again.
fn round_trip(game: &Path, vpath: &str, list: &str, item: &str) {
    put(game, vpath, empty(game, vpath, None).unwrap());
    let again = empty(game, vpath, None).unwrap_err().to_string();
    assert!(again.contains("is there already"), "{again}");
    let empty_list = format!("<{list} />");
    for count in 1..3 {
        let xml = metadata::load(game, None, vpath).unwrap();
        assert!(xml.errors.is_empty(), "{:?}", xml.errors);
        let filled = match count {
            1 => xml.text.replace(&empty_list, &format!("<{list}><Item type=\"{item}\" /></{list}>")),
            _ => xml.text.replace(&format!("</{list}>"), &format!("<Item type=\"{item}\" /></{list}>")),
        };
        assert_ne!(filled, xml.text, "{vpath}");
        let file = original(game, vpath);
        assert!(file.is_writable());
        put(game, vpath, file.with_xml(&filled).unwrap());
        let back = metadata::load(game, None, vpath).unwrap().text;
        assert_eq!(back.matches(&format!("<Item type=\"{item}\">")).count(), count, "{vpath}: {back}");
    }
}

#[test]
fn new_maps_and_object_types_of_gta5_can_be_edited() {
    for (name, exe) in [("gta5", "GTA5.exe"), ("gta5e", "GTA5_Enhanced.exe")] {
        let game = game(name, exe);
        let mut w = rage_rpf::ArchiveWriter::new();
        w.add_file("data/x.txt", b"x".to_vec()).unwrap();
        fs::write(game.join("common.rpf"), w.build().unwrap()).unwrap();
        for dir in ["common.rpf/data", "x64"] {
            round_trip(&game, &format!("{dir}/mine.ymap"), "entities", "CEntityDef");
            round_trip(&game, &format!("{dir}/Mine.YTYP"), "archetypes", "CBaseArchetypeDef");
        }
        assert!(game.join("mods/x64/mine.ymap").is_file());
        assert!(!game.join("x64/mine.ymap").exists());
        fs::remove_dir_all(&game).unwrap();
    }
}

#[test]
fn new_maps_and_object_types_of_rdr2_can_be_edited() {
    let game = game("rdr2", "RDR2.exe");
    fs::write(game.join("update_1.rpf"), empty_archive()).unwrap();
    let mut ed = Rpf8Editor::open(&game.join("update_1.rpf"), None, None).unwrap();
    ed.set("x64/data/a.ymt", b"a".to_vec()).unwrap();
    ed.commit(&mut |_| Ok(())).unwrap();
    round_trip(&game, "update_1.rpf/x64/data/mine.ymap", "entities", "CEntityDef");
    round_trip(&game, "update_1.rpf/x64/data/mine.ytyp", "archetypes", "CBaseArchetypeDef");
    let beside = empty(&game, "x64/mine.ymap", None).unwrap_err().to_string();
    assert!(beside.contains("inside one of them"), "{beside}");
    fs::remove_dir_all(&game).unwrap();
}

#[test]
fn other_games_and_names_are_refused() {
    for exe in ["GTAIV.exe", "game_scarlett_master.exe"] {
        let game = game("other", exe);
        let err = empty(&game, "x64/mine.ymap", None).unwrap_err().to_string();
        assert!(err.contains("only be created for"), "{err}");
        assert!(!possible(openrage_app::batch::game_of(&game), true));
        fs::remove_dir_all(&game).unwrap();
    }
    let game = game("names", "GTA5.exe");
    for (name, part) in [("x64/a.ymt", "has to end in"), ("x64/.ymap", "needs a name"), ("x64/a", "has to end in")] {
        let err = empty(&game, name, None).unwrap_err().to_string();
        assert!(err.contains(part), "{err}");
    }
    fs::remove_dir_all(&game).unwrap();
}
