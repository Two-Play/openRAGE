use std::fs;
use std::path::PathBuf;

use super::*;

/// A zlib stream that stores its data.
fn stored(data: &[u8]) -> Vec<u8> {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    let len = data.len() as u16;
    let head = [&[0x78, 0x01, 0x01][..], &len.to_le_bytes(), &(!len).to_le_bytes()].concat();
    [&head, data, &(b << 16 | a).to_be_bytes()].concat()
}

/// A made-up archive without a readable table: its files are listed by their places.
pub(crate) fn archive(files: &[&[u8]]) -> Vec<u8> {
    let mut out = vec![0u8; 0x100];
    out[..4].copy_from_slice(b"9FPR");
    out[4..8].copy_from_slice(&0x100u32.to_le_bytes());
    for file in files {
        out.extend(stored(file));
        out.resize(out.len().next_multiple_of(16), 0);
    }
    out
}

struct Game(PathBuf);

impl Game {
    fn new(name: &str) -> Game {
        let dir = std::env::temp_dir().join(format!("openrage-gta6-install-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("data.rpf"), archive(&[b"the first text", b"PSIN\x01\x02\x03\x04"])).unwrap();
        Game(dir)
    }

    fn apply(&self, path: &str, op: Op) -> Result<Applied> {
        let mods = self.0.join("mods");
        let steps = plan(&self.0, &mods, "data.rpf", &[(path.to_owned(), op)], false)?;
        run(&mods, &steps, "test", &Journal::new(&mods))
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        match rage_mods::resolve(&self.0, &format!("data.rpf/{path}"), None).ok()?.0 {
            vfs::Node::Rpf9File(rpf, i) => rpf.read_at(i).ok(),
            _ => None,
        }
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const TEXT: &str = "txt/000000000100.txt";

#[test]
fn a_changed_file_is_shown_in_place_of_the_archives_and_undone() {
    let game = Game::new("replace");
    let before = fs::read(game.0.join("data.rpf")).unwrap();
    assert_eq!(game.read(TEXT).unwrap(), b"the first text");
    game.apply(&TEXT.to_uppercase(), Op::Set(b"another".to_vec())).unwrap();
    // The archive's own spelling, whatever was asked for.
    assert_eq!(fs::read(game.0.join("mods/data.rpf").join(TEXT)).unwrap(), b"another");
    assert_eq!(game.read(TEXT).unwrap(), b"another");
    assert_eq!(read_file(&game.0, &format!("data.rpf/{TEXT}")).unwrap(), b"another", "XML goes back into this one");
    game.apply(TEXT, Op::Set(b"a third".to_vec())).unwrap();
    game.apply(TEXT, Op::Remove).unwrap();
    assert_eq!(game.read(TEXT).unwrap(), b"the first text");
    assert!(game.apply(TEXT, Op::Remove).unwrap_err().to_string().contains("never removed"));
    crate::install::undo_last(&game.0).unwrap();
    assert_eq!(game.read(TEXT).unwrap(), b"a third");
    while crate::install::undo_last(&game.0).unwrap().is_some() {}
    assert_eq!(game.read(TEXT).unwrap(), b"the first text");
    assert_eq!(fs::read(game.0.join("data.rpf")).unwrap(), before);
}

#[test]
fn new_files_are_listed_renamed_and_removed_with_their_folder() {
    let game = Game::new("new");
    game.apply("data/new/a.txt", Op::Set(b"new".to_vec())).unwrap();
    assert_eq!(game.read("data/new/a.txt").unwrap(), b"new");
    game.apply("data/new/a.txt", Op::Rename("data/new/b.txt".into())).unwrap();
    assert_eq!((game.read("data/new/a.txt"), game.read("DATA/new/b.txt")), (None, Some(b"new".to_vec())));
    let scanned = rage_mods::scan(&game.0);
    assert_eq!(scanned[0].rel, "data.rpf/data/new/b.txt");
    assert_eq!(scanned[0].kind, rage_mods::ModFileKind::New);
    // One undo takes both halves of the rename back.
    crate::install::undo_last(&game.0).unwrap();
    assert_eq!(game.read("data/new/a.txt").unwrap(), b"new");
    game.apply("data", Op::Remove).unwrap();
    assert!(rage_mods::scan(&game.0).is_empty());
}

#[test]
fn what_cannot_be_done_is_refused_and_leaves_nothing_behind() {
    let game = Game::new("refuse");
    let trailer = loose::Trailer {
        prefix: [0; 16],
        system_flags: 16,
        graphics_flags: 0,
        type_id: names::extension_type("#mt").unwrap(),
        name_hash64: Some(1),
        name_hash32: None,
    };
    let resource = [&[7u8; 16][..], &trailer.encode()].concat();
    let psin = fs::read(game.0.join("data.rpf")).unwrap();
    let at = psin.windows(4).position(|w| w == b"PSIN").unwrap() - 7;
    let psin = format!("psin/{at:012x}.psin");
    let refused = [
        (TEXT, Op::Set(resource.clone())),
        (TEXT, Op::Rename("b.txt".into())),
        (&psin, Op::Set(b"<?xml version=\"1.0\"?><a/>".to_vec())),
        ("new", Op::CreateDir),
        ("new.rpf", Op::Set(b"x".to_vec())),
        ("txt", Op::Set(b"x".to_vec())),
        ("../x", Op::Set(b"x".to_vec())),
        ("new.#dr", Op::Set(resource.clone())),
    ];
    for (path, op) in refused {
        assert!(game.apply(path, op).is_err(), "{path}");
    }
    // Through the public way: files only listed by their place, and the game folder itself.
    assert!(crate::install::apply_at(&game.0, None, &format!("data.rpf/{TEXT}"), Op::Remove, "x").is_err());
    let in_game = Dest::Game { keep_original: false };
    assert!(crate::install::apply_to(&game.0, None, "data.rpf", &[], "x", in_game).is_err());
    assert!(!game.0.join("mods").exists(), "nothing was created");

    // A new resource gets the hashes of the name it has now.
    game.apply("data/new.#mt", Op::Set(resource)).unwrap();
    let written = fs::read(game.0.join("mods/data.rpf/data/new.#mt")).unwrap();
    let (data, now) = loose::split(&written).unwrap();
    assert_eq!((data, now.name_hash64), (&[7u8; 16][..], Some(names::hash64(b"data/new"))));
}
