use std::fs;

use rage_rpf::rpf8_editor::{Rpf8Editor, empty_archive};

use super::*;
use crate::assets::modded::Mods;
use crate::assets::{self, Asset};
use crate::install::{self, Op};

const GUNS: &str = "packs_1.rpf/packs/base/guns.rpf";

fn archive(at: &Path, files: &[(&str, &[u8])]) -> Vec<u8> {
    fs::write(at, empty_archive()).unwrap();
    let mut editor = Rpf8Editor::open(at, None, None).unwrap();
    for (path, data) in files {
        editor.set(path, data.to_vec()).unwrap();
    }
    editor.commit(&mut |_| Ok(())).unwrap();
    fs::read(at).unwrap()
}

/// A made-up game with two models in an archive inside an archive.
struct Game(PathBuf);

impl Game {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("openrage-rdr2-files-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("RDR2.exe"), b"").unwrap();
        let inner = archive(&dir.join("inner.tmp"), &[("w_a.yft", b"gun a"), ("w_b.yft", b"gun b")]);
        fs::remove_file(dir.join("inner.tmp")).unwrap();
        archive(&dir.join("packs_1.rpf"), &[("packs/base/guns.rpf", &inner), ("packs/base/x.meta", b"x")]);
        Game(dir)
    }

    fn change(&self, path: &str, data: &[u8]) {
        install::apply_at(&self.0, None, path, Op::Set(data.to_vec()), "test").unwrap();
    }

    /// The models with what is in them.
    fn models(&self) -> Vec<(String, Vec<u8>)> {
        let found = find(&self.0, &|path| path.ends_with("guns.rpf"), &|path| path.ends_with(".yft"));
        let mut found: Vec<_> = found.iter().map(|file| (file.path.clone(), file.read().unwrap())).collect();
        found.sort();
        found
    }

    /// When the mod that changes each of the models was written.
    fn marks(&self) -> Vec<Option<SystemTime>> {
        let mods = Mods::read(&self.0, None);
        let asset = |path| Asset { game: assets::Game::Rdr2, model_path: Some(path), ..Asset::default() };
        self.models().into_iter().map(|(path, _)| mods.changed(&asset(path))).collect()
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_replaced_archive_is_read_under_its_path_in_the_game() {
    let game = Game::new("find");
    let path = |name: &str| format!("{GUNS}/{name}.yft");
    let own = [(path("w_a"), b"gun a".to_vec()), (path("w_b"), b"gun b".to_vec())];
    assert_eq!(game.models(), own);

    game.change(&path("w_a"), b"another gun");
    assert!(game.0.join("lml/replace/packs_1/packs/base/guns.rpf").is_file());
    assert_eq!(game.models(), [(path("w_a"), b"another gun".to_vec()), own[1].clone()]);

    // An archive only the mod has.
    let added = game.0.join("lml/replace/packs_1/packs/more/guns.rpf");
    fs::create_dir_all(added.parent().unwrap()).unwrap();
    archive(&added, &[("w_c.yft", b"gun c")]);
    assert_eq!(game.models()[2], ("packs_1.rpf/packs/more/guns.rpf/w_c.yft".to_owned(), b"gun c".to_vec()));
}

#[test]
fn only_the_model_a_mod_changes_is_marked_until_it_is_undone() {
    let game = Game::new("marks");
    assert_eq!(game.marks(), [None, None]);

    game.change(&format!("{GUNS}/w_a.yft"), b"another gun");
    let written = fs::metadata(game.0.join("lml/replace/packs_1/packs/base/guns.rpf")).unwrap().modified().unwrap();
    assert_eq!(game.marks(), [Some(written), None]);

    while install::undo_last(&game.0).unwrap().is_some() {}
    assert_eq!(game.marks(), [None, None]);
    assert_eq!(game.models()[0].1, b"gun a");
}

#[test]
fn an_indexed_file_is_the_mod_s_while_there_is_one() {
    let game = Game::new("indexed");
    let hash = |path| rage_rpf::rpf8::path_hash(path, 'y').0;
    let place = Location { archive: "packs_1.rpf".into(), chain: vec![hash("packs/base/guns.rpf"), hash("w_a.yft")] };
    let read = || {
        let (rpf, file) = archive_of(&game.0, &place).unwrap();
        rpf.read(rpf.entries().unwrap().iter().find(|e| e.hash == file).unwrap()).unwrap()
    };
    let before = key(&game.0, &place);
    assert_eq!(read(), b"gun a");
    game.change(&format!("{GUNS}/w_a.yft"), b"another gun");
    assert_eq!(read(), b"another gun");
    assert_ne!(key(&game.0, &place), before);
    while install::undo_last(&game.0).unwrap().is_some() {}
    assert_eq!(read(), b"gun a");

    // The indexes are made of the game's own archives.
    game.change(&format!("{GUNS}/w_b.yft"), b"another gun");
    assert_eq!(of_the_game(&game.0), [game.0.join("packs_1.rpf")]);
}
