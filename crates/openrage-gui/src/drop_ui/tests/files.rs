//! The dropped files: folders walked, the words the dialog uses for them, and the files they replace.

use super::super::*;
use crate::util::test_support::*;

fn file(rel: &str, source: &Path) -> LooseFile {
    LooseFile { rel: rel.into(), source: source.to_path_buf() }
}

fn dropped(top: &[&str], folders: usize, files: usize) -> Dropped {
    Dropped {
        files: (0..files).map(|i| file(&format!("f{i}"), Path::new("x"))).collect(),
        top: top.iter().map(|t| (*t).to_owned()).collect(),
        folders,
        skipped: Vec::new(),
    }
}

#[test]
fn dropped_folders_bring_everything_in_them() {
    let s = Scratch::new("drop-collect");
    let a = s.write("drop/a.txt", b"a");
    s.write("drop/pack/z.txt", b"z");
    s.write("drop/pack/sub/y.txt", b"y");
    std::fs::create_dir_all(s.path().join("drop/pack/empty")).unwrap();
    let d = collect(&[a.clone(), s.path().join("drop/pack"), s.path().join("drop/missing.txt")]);
    let rels: Vec<&str> = d.files.iter().map(|f| f.rel.as_str()).collect();
    assert_eq!(rels, ["a.txt", "pack/sub/y.txt", "pack/z.txt"]);
    assert_eq!(d.files[0].source, a);
    assert_eq!(
        (d.top.clone(), d.folders, d.skipped.clone()),
        (vec!["a.txt".into(), "pack".into()], 1, vec!["missing.txt".into()])
    );
    assert_eq!(what(&d), "1 file and 1 folder (3 files)");
    assert_eq!(names(&d), "a.txt, pack — left out (not a file or folder): missing.txt");
}

#[test]
fn a_drop_is_named_by_what_it_holds() {
    assert_eq!(what(&dropped(&["a.txt"], 0, 1)), "a.txt");
    assert_eq!(what(&dropped(&["a", "b", "c"], 0, 3)), "3 files");
    assert_eq!(what(&dropped(&["pack"], 1, 1)), "1 folder (1 file)");
    assert_eq!(what(&dropped(&["p", "q"], 2, 5)), "2 folders (5 files)");
    assert_eq!(what(&dropped(&["a", "b", "p"], 1, 9)), "2 files and 1 folder (9 files)");
    assert_eq!(names(&dropped(&["a", "b", "c", "d", "e", "f"], 0, 6)), "a, b, c, d and 2 more");
}

#[test]
fn files_already_in_a_folder_are_counted_and_game_archives_named() {
    let s = game_folder();
    let game = game_path(&s);
    let src = s.write("drop/x", b"x");
    let files = [file("README.TXT", &src), file("new.txt", &src), file("common.rpf", &src), file("x64/n.txt", &src)];
    assert_eq!(existing_in_folder(&game, &files), (2, vec!["common.rpf".to_owned()]));
    assert_eq!(existing_in_folder(&game.join("nowhere"), &files), (0, Vec::new()));
}

#[test]
fn files_already_in_an_archive_folder_are_counted_by_name() {
    let src = Path::new("x");
    let items = vec![
        item("hello.txt", ItemKind::File),
        item("sub", ItemKind::Dir),
        Item { mark: Some(Mark::Removed), ..item("gone.txt", ItemKind::File) },
    ];
    let files = [file("Hello.txt", src), file("sub", src), file("gone.txt", src), file("sub/hello.txt", src)];
    assert_eq!(existing_in_listing(&items, &files), 1);
}

#[test]
fn the_note_under_a_choice_says_what_is_replaced_or_why_not() {
    let s = game_folder();
    let game = game_path(&s);
    let src = s.write("drop/x", b"x");
    let mut here =
        Choice { shown: String::new(), target: Ok(Target::Folder { root: LooseRoot::Game, rel: String::new() }) };
    assert_eq!(note(&game, &mut here.clone(), &[file("readme.txt", &src)], &[]), "1 existing file is replaced.");
    assert_eq!(note(&game, &mut here.clone(), &[file("new.txt", &src)], &[]), "");
    let both = [file("readme.txt", &src), file("common.rpf", &src)];
    let refused = "It would replace the game archive common.rpf; game archives are never replaced.";
    assert_eq!(note(&game, &mut here, &both, &[]), refused);
    assert_eq!(here.target, Err(refused.to_owned()), "the choice is refused");
    let mut mods =
        Choice { shown: String::new(), target: Ok(Target::Folder { root: LooseRoot::Overlay, rel: String::new() }) };
    assert_eq!(note(&game, &mut mods, &both, &[]), "", "the mods folder has neither");
    assert!(mods.target.is_ok(), "an archive in the mods folder is what mods are made of");
    let mut inside =
        Choice { shown: String::new(), target: Ok(Target::Archive { vpath: "common.rpf/data".into(), in_game: true }) };
    let items = [item("a.txt", ItemKind::File), item("b.txt", ItemKind::File)];
    assert_eq!(
        note(&game, &mut inside, &[file("a.txt", &src), file("b.txt", &src)], &items),
        "2 existing files are replaced."
    );
    let mut no = Choice { shown: String::new(), target: Err("Not here.".into()) };
    assert_eq!(note(&game, &mut no, &both, &[]), "Not here.");
}
