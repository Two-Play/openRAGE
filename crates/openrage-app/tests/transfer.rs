//! Copy, cut and paste of files and folders (`openrage_app::transfer`): between archives, nested archives and
//! folders, from game to game, each paste one step to undo.

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use common::{Scratch, plain_img_bytes};
use openrage_app::batch::Source;
use openrage_app::install::{self, Dest, LooseRoot, Op, undo_last};
use openrage_app::transfer::{Clip, PasteInto, Pasted, Place, clashes, contents, paste};
use rage_rpf::vfs::Node;
use rage_rpf::{ArchiveWriter, rpf8_editor};

fn nested() -> Vec<u8> {
    let mut w = ArchiveWriter::new();
    w.add_file("inner.txt", b"inner".to_vec()).unwrap();
    w.add_file("sub/deep.txt", b"deep".to_vec()).unwrap();
    w.build().unwrap()
}

fn archive() -> Vec<u8> {
    let mut w = ArchiveWriter::new();
    w.add_file("data/a.txt", b"a".to_vec()).unwrap();
    w.add_file("data/sub/b.txt", b"b".to_vec()).unwrap();
    w.add_file("one.rpf", nested()).unwrap();
    w.add_file("two.rpf", nested()).unwrap();
    w.build().unwrap()
}

fn gta5(name: &str) -> Scratch {
    let game = Scratch::new(name);
    game.write("GTA5.exe", b"");
    game.write("common.rpf", &archive());
    game.write("x64a.rpf", &archive());
    game.write("x64/readme.txt", b"readme");
    game
}

fn rpf8(files: &[(&str, Vec<u8>)], at: &Path) {
    std::fs::write(at, rpf8_editor::empty_archive()).unwrap();
    let mut ed = rpf8_editor::Rpf8Editor::open(at, None, None).unwrap();
    for (path, data) in files {
        ed.set(path, data.clone()).unwrap();
    }
    ed.commit(&mut |_| Ok(())).unwrap();
}

fn rdr2(name: &str) -> Scratch {
    let game = Scratch::new(name);
    game.write("RDR2.exe", b"");
    let inner = game.join("inner.tmp");
    rpf8(&[("set/x.ymt", b"x".to_vec())], &inner);
    let bytes = std::fs::read(&inner).unwrap();
    std::fs::remove_file(inner).unwrap();
    let files = [("x64/data/top.ymt", b"top".to_vec()), ("x64/more/m.ymt", b"m".to_vec()), ("x64/ui/in.rpf", bytes)];
    rpf8(&files, &game.join("update_9.rpf"));
    game
}

fn read(game: &Scratch, vpath: &str) -> Option<Vec<u8>> {
    match rage_mods::resolve(game.path(), vpath, None).ok()?.0 {
        Node::ArchiveFile(rpf, id) => rpf.read(id).ok(),
        Node::Rpf8File(rpf, i) => rpf.read(&rpf.entries()?[i]).ok(),
        Node::Gta4File(a, id) => a.read(id).ok(),
        Node::PlainFile(p) => std::fs::read(p).ok(),
        _ => None,
    }
}

/// Every file and folder of the game, apart from OpenRAGE's own folder.
fn tree(dir: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let rel = e.path().strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
            if rel.ends_with(".openrage") {
                continue;
            }
            if e.path().is_dir() {
                stack.push(e.path());
                out.insert(rel, None);
            } else {
                out.insert(rel, Some(std::fs::read(e.path()).unwrap()));
            }
        }
    }
    out
}

/// The files alone: undo leaves the folders above a file it removes.
fn files(dir: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    tree(dir).into_iter().filter(|(_, data)| data.is_some()).collect()
}

fn clip(game: &Scratch, vpaths: &[&str]) -> Clip {
    let source = Source { game_dir: game.path().to_owned(), keys: None, overlay: true };
    Clip::Game { source, vpaths: vpaths.iter().map(|v| (*v).to_owned()).collect() }
}

fn place(game: &Scratch, dir: &str, into: PasteInto) -> Place {
    Place { game_dir: game.path().to_owned(), keys: None, dir: dir.to_owned(), into }
}

const OVERLAY: PasteInto = PasteInto::Archive(Dest::Overlay);
const MODS: PasteInto = PasteInto::Folder(LooseRoot::Overlay);
const GAME: PasteInto = PasteInto::Folder(LooseRoot::Game);

fn copy(clip: &Clip, place: &Place) -> anyhow::Result<Pasted> {
    paste(clip, place, false, false, "Pasted")
}

fn cut(clip: &Clip, place: &Place) -> anyhow::Result<Pasted> {
    paste(clip, place, true, false, "Moved")
}

/// Undoes one step and checks that every file is as before.
fn undone(game: &Scratch, before: &BTreeMap<String, Option<Vec<u8>>>) {
    undo_last(game.path()).unwrap().unwrap();
    assert_eq!(&files(game.path()), before);
}

#[test]
fn files_and_folders_go_from_archive_to_archive_in_one_step() {
    let game = gta5("paste-archives");
    let before = files(game.path());
    let items = clip(&game, &["common.rpf/data", "common.rpf/one.rpf"]);
    assert_eq!(contents(&items).unwrap().files(), 3);
    let done = copy(&items, &place(&game, "x64a.rpf/new", OVERLAY)).unwrap();
    assert_eq!(done, Pasted { files: 3, left_out: 0, copied_archive: true });
    assert_eq!(read(&game, "x64a.rpf/new/data/sub/b.txt").unwrap(), b"b");
    assert_eq!(read(&game, "x64a.rpf/new/one.rpf/inner.txt").unwrap(), b"inner", "a nested archive stays one");
    assert!(!game.join("mods/common.rpf").exists(), "copying does not touch the source");
    undone(&game, &before);
}

#[test]
fn a_file_moves_between_two_nested_archives_of_one_archive() {
    let game = gta5("paste-nested");
    let before = files(game.path());
    let items = clip(&game, &["common.rpf/one.rpf/sub", "common.rpf/one.rpf/inner.txt"]);
    cut(&items, &place(&game, "common.rpf/two.rpf/moved", OVERLAY)).unwrap();
    assert_eq!(read(&game, "common.rpf/two.rpf/moved/sub/deep.txt").unwrap(), b"deep");
    assert_eq!(read(&game, "common.rpf/two.rpf/moved/inner.txt").unwrap(), b"inner");
    assert!(read(&game, "common.rpf/one.rpf/inner.txt").is_none());
    assert!(read(&game, "common.rpf/one.rpf/sub/deep.txt").is_none());
    assert_eq!(read(&game, "common.rpf/two.rpf/inner.txt").unwrap(), b"inner", "what was there stays");
    undone(&game, &before);
}

#[test]
fn clashes_are_found_in_subfolders_and_replaced_only_when_asked() {
    let game = gta5("paste-clash");
    let items = clip(&game, &["common.rpf/data"]);
    let target = place(&game, "x64a.rpf", OVERLAY);
    let found = clashes(&contents(&items).unwrap(), &target).unwrap();
    assert_eq!(found.files, ["data/a.txt", "data/sub/b.txt"]);
    assert!(copy(&items, &target).unwrap_err().to_string().contains("is there already"));
    assert!(!game.join("mods/x64a.rpf").exists(), "nothing was written");
    paste(&items, &target, false, true, "Pasted").unwrap();

    // A file cannot take the place of a folder.
    game.write("other/data", b"a file");
    let file = clip(&game, &["other/data"]);
    let error = paste(&file, &target, false, true, "Pasted").unwrap_err().to_string();
    assert_eq!(error, "data is a folder there");
}

#[test]
fn a_move_that_fails_half_way_is_taken_back() {
    let game = gta5("paste-half");
    // The copy of the archive the file is taken from cannot be made.
    std::fs::create_dir_all(game.join("mods/x64a.rpf")).unwrap();
    install::apply_at(game.path(), None, "common.rpf/data/a.txt", Op::Set(b"earlier".to_vec()), "earlier").unwrap();
    let before = files(game.path());
    let items = clip(&game, &["x64a.rpf/one.rpf"]);
    cut(&items, &place(&game, "common.rpf/new", OVERLAY)).unwrap_err();
    let after: Vec<String> = files(game.path()).into_keys().filter(|k| !k.contains("openrage-tmp")).collect();
    assert_eq!(after, before.keys().cloned().collect::<Vec<_>>());
    assert!(read(&game, "common.rpf/new/one.rpf/inner.txt").is_none());
    assert_eq!(read(&game, "common.rpf/data/a.txt").unwrap(), b"earlier", "the change before stays");
    assert_eq!(undo_last(game.path()).unwrap().unwrap().description, "earlier");
}

#[test]
fn an_item_is_not_put_into_or_over_itself() {
    let game = gta5("paste-self");
    let error = |items: &[&str], place: &Place| copy(&clip(&game, items), place).unwrap_err().to_string();
    let data = place(&game, "common.rpf/data", OVERLAY);
    assert_eq!(error(&["common.rpf/data"], &data), "data cannot be put into itself");
    assert_eq!(error(&["common.rpf/data/a.txt"], &data), "a.txt is in this folder already");
    assert_eq!(error(&["common.rpf"], &data), "common.rpf cannot be put into itself");
    game.write("mods/x/y/z.txt", b"z");
    assert_eq!(error(&["x"], &place(&game, "x/y", MODS)), "x cannot be put into itself");
    assert_eq!(error(&["mods/x/y/z.txt"], &place(&game, "x/y", MODS)), "z.txt is in this folder already");
    let twice = clip(&game, &["common.rpf/data/a.txt", "x64a.rpf/data/a.txt"]);
    assert!(copy(&twice, &place(&game, "", MODS)).unwrap_err().to_string().contains("are called a.txt"));
}

#[test]
fn files_go_from_archives_to_folders_and_back() {
    let game = gta5("paste-disk");
    let before = files(game.path());
    copy(&clip(&game, &["common.rpf/data", "common.rpf/one.rpf"]), &place(&game, "out", MODS)).unwrap();
    assert_eq!(std::fs::read(game.join("mods/out/data/sub/b.txt")).unwrap(), b"b");
    assert_eq!(std::fs::read(game.join("mods/out/one.rpf")).unwrap(), nested());

    // Back into an archive, taken away from the mods folder.
    let middle = files(game.path());
    cut(&clip(&game, &["out/data"]), &place(&game, "x64a.rpf/new", OVERLAY)).unwrap();
    assert!(!game.join("mods/out/data").exists());
    assert_eq!(read(&game, "x64a.rpf/new/data/a.txt").unwrap(), b"a");
    undone(&game, &middle);
    undone(&game, &before);
    let own = cut(&clip(&game, &["x64/readme.txt"]), &place(&game, "x64a.rpf", OVERLAY)).unwrap_err();
    assert!(own.to_string().contains("not deleted: copy it instead"));
}

#[test]
fn moving_on_disk_keeps_the_files_themselves() {
    let game = gta5("paste-move");
    game.write("mods/from/a.txt", b"a");
    std::fs::create_dir_all(game.join("mods/from/empty")).unwrap();
    let before = tree(game.path());
    cut(&clip(&game, &["from"]), &place(&game, "x64", GAME)).unwrap();
    assert_eq!(std::fs::read(game.join("x64/from/a.txt")).unwrap(), b"a");
    assert!(game.join("x64/from/empty").is_dir());
    assert!(!game.join("mods/from").exists());
    undo_last(game.path()).unwrap().unwrap();
    assert_eq!(tree(game.path()), before);

    let archive = cut(&clip(&game, &["common.rpf"]), &place(&game, "x64", GAME)).unwrap_err();
    assert!(archive.to_string().contains("one of the game's archives"));
    // Onto a file of the same name: written over it, then taken away.
    game.write("mods/to/a.txt", b"old");
    let before = tree(game.path());
    paste(&clip(&game, &["from/a.txt"]), &place(&game, "to", MODS), true, true, "Moved").unwrap();
    assert_eq!(std::fs::read(game.join("mods/to/a.txt")).unwrap(), b"a");
    assert!(!game.join("mods/from/a.txt").exists());
    undo_last(game.path()).unwrap().unwrap();
    assert_eq!(tree(game.path()), before);
}

#[test]
fn files_from_outside_and_empty_folders_are_pasted() {
    let game = gta5("paste-outside");
    let outside = Scratch::new("outside");
    outside.write("pack/x/a.txt", b"a");
    std::fs::create_dir_all(outside.join("pack/empty")).unwrap();
    let items = Clip::Files(vec![outside.join("pack"), outside.write("b.txt", b"b")]);
    copy(&items, &place(&game, "common.rpf/data", OVERLAY)).unwrap();
    assert_eq!(read(&game, "common.rpf/data/pack/x/a.txt").unwrap(), b"a");
    assert_eq!(read(&game, "common.rpf/data/b.txt").unwrap(), b"b");
    assert!(matches!(
        rage_mods::resolve(game.path(), "common.rpf/data/pack/empty", None).unwrap().0,
        Node::ArchiveDir(..)
    ));
    assert!(cut(&items, &place(&game, "x64", MODS)).is_err(), "outside nothing is taken away");
    // Out again, as another program gets them.
    let out = Scratch::new("outside-out");
    let paths = contents(&clip(&game, &["common.rpf/data/pack"])).unwrap().write_to(out.path()).unwrap();
    assert_eq!(paths, [out.join("pack")]);
    assert_eq!(tree(&outside.join("pack")), tree(&out.join("pack")));
}

#[test]
fn stored_files_go_to_another_game_if_it_can_read_them() {
    let (five, four, two) = (gta5("cross-5"), Scratch::new("cross-4"), rdr2("cross-r"));
    four.write("GTAIV.exe", b"");
    four.write("pc/data.img", &plain_img_bytes());
    let text = clip(&five, &["common.rpf/data/a.txt"]);
    let before = files(four.path());
    assert!(copy(&text, &place(&four, "pc/data.img", OVERLAY)).is_err(), "a.txt is there");
    paste(&text, &place(&four, "pc/data.img", OVERLAY), false, true, "Pasted").unwrap();
    assert_eq!(read(&four, "pc/data.img/a.txt").unwrap(), b"a");
    undone(&four, &before);
    let folder = copy(&clip(&five, &["common.rpf/data"]), &place(&four, "pc/data.img", OVERLAY)).unwrap_err();
    assert!(folder.to_string().contains("no folders"));
    assert_eq!(files(four.path()), before);

    let before = files(two.path());
    copy(&text, &place(&two, "update_9.rpf/x64", OVERLAY)).unwrap();
    assert_eq!(read(&two, "update_9.rpf/x64/a.txt").unwrap(), b"a");
    undone(&two, &before);
    let error = copy(&clip(&five, &["common.rpf/one.rpf"]), &place(&two, "update_9.rpf/x64", OVERLAY)).unwrap_err();
    assert_eq!(error.to_string(), "one.rpf is a file of GTA V, which Red Dead Redemption 2 cannot read");
    let error = cut(&text, &place(&two, "update_9.rpf/x64", OVERLAY)).unwrap_err().to_string();
    assert!(error.contains("only inside one game"));
    assert_eq!(files(two.path()), before);
}

#[test]
fn exported_files_are_pasted_beside_their_originals() {
    let game = gta5("paste-exports");
    let mut w = ArchiveWriter::new();
    w.add_file("hud.gfx", b"GFX".to_vec()).unwrap();
    w.add_file("a.ymt", b"meta".to_vec()).unwrap();
    game.write("x64b.rpf", &w.build().unwrap());
    let exports = Scratch::new("paste-exports-out");
    exports.write("hud.swf", b"FWS");
    exports.write("a.ymt.xml", b"<a/>");
    let items = Clip::Files(vec![exports.join("hud.swf"), exports.join("a.ymt.xml")]);
    copy(&items, &place(&game, "x64b.rpf", OVERLAY)).unwrap();
    let files = ["hud.gfx", "hud.swf", "a.ymt", "a.ymt.xml"].map(|n| read(&game, &format!("x64b.rpf/{n}")).unwrap());
    assert_eq!(files, [&b"GFX"[..], b"FWS", b"meta", b"<a/>"]);
}

/// An archive with a nested one that has a texture dictionary of GTA V Legacy (resource version 13).
fn legacy_textures() -> Vec<u8> {
    let mut ytd = b"RSC7".to_vec();
    for word in [13u32, 0, 0xD000_0000] {
        ytd.extend(word.to_le_bytes());
    }
    let mut inner = ArchiveWriter::new();
    inner.add_resource_file("a.ytd", ytd).unwrap();
    let mut outer = ArchiveWriter::new();
    outer.add_file("deep/inner.rpf", inner.build().unwrap()).unwrap();
    outer.build().unwrap()
}

#[test]
fn archives_with_files_of_the_other_edition_stay_out() {
    let (legacy, enhanced) = (gta5("paste-legacy"), Scratch::new("paste-enhanced"));
    enhanced.write("GTA5_Enhanced.exe", b"");
    enhanced.write("common.rpf", &archive());
    legacy.write("x64/textures.rpf", &legacy_textures());
    let mut w = ArchiveWriter::new();
    w.add_file("textures.rpf", legacy_textures()).unwrap();
    legacy.write("x64b.rpf", &w.build().unwrap());
    let before = files(enhanced.path());
    let from_outside = Clip::Files(vec![legacy.join("x64/textures.rpf")]);
    for items in [clip(&legacy, &["x64/textures.rpf"]), clip(&legacy, &["x64b.rpf/textures.rpf"]), from_outside] {
        for (dir, into) in [("common.rpf", OVERLAY), ("x64", MODS)] {
            let error = copy(&items, &place(&enhanced, dir, into)).unwrap_err().to_string();
            assert!(error.contains("a.ytd is a file of GTA V Legacy"), "{error}");
        }
        copy(&items, &place(&legacy, "common.rpf/new", OVERLAY)).unwrap();
        undo_last(legacy.path()).unwrap().unwrap();
    }
    assert_eq!(files(enhanced.path()), before);
    copy(&clip(&legacy, &["common.rpf/one.rpf"]), &place(&enhanced, "common.rpf/new", OVERLAY)).unwrap();
}

#[test]
fn rdr2_takes_folders_and_nested_archives_into_lml_replace() {
    let game = rdr2("paste-rdr2");
    let outside = Scratch::new("outside-rdr2");
    outside.write("pack/a.ymt", b"a");
    std::fs::create_dir_all(outside.join("pack/empty")).unwrap();
    let before = files(game.path());
    let items = Clip::Files(vec![outside.join("pack")]);
    copy(&items, &place(&game, "update_9.rpf/x64/new", OVERLAY)).unwrap();
    assert_eq!(read(&game, "update_9.rpf/x64/new/pack/a.ymt").unwrap(), b"a");
    let (node, _) = rage_mods::resolve(game.path(), "update_9.rpf/x64/new/pack/empty", None).unwrap();
    assert!(matches!(node, Node::Rpf8Dir(_, dir) if dir == "x64/new/pack/empty"), "a folder of lml/replace opens");

    // From the archive and lml/replace together.
    let middle = files(game.path());
    copy(&clip(&game, &["update_9.rpf/x64"]), &place(&game, "update_9.rpf/copy", OVERLAY)).unwrap();
    for (path, data) in [("data/top.ymt", &b"top"[..]), ("new/pack/a.ymt", b"a"), ("ui/in.rpf/set/x.ymt", b"x")] {
        assert_eq!(read(&game, &format!("update_9.rpf/copy/x64/{path}")).unwrap(), data, "{path}");
    }
    // The pasted archive is one of lml/replace only, and can be changed like the game's own.
    let inside = "update_9.rpf/copy/x64/ui/in.rpf/set";
    let edited = files(game.path());
    copy(&clip(&game, &["update_9.rpf/x64/more"]), &place(&game, inside, OVERLAY)).unwrap();
    assert_eq!(read(&game, &format!("{inside}/more/m.ymt")).unwrap(), b"m");
    undone(&game, &edited);
    // Also when it is opened in the lml/replace folder itself.
    let direct = "lml/replace/update_9/copy/x64/ui/in.rpf/set";
    copy(&clip(&game, &["update_9.rpf/x64/more"]), &place(&game, direct, OVERLAY)).unwrap();
    assert_eq!(read(&game, &format!("{inside}/more/m.ymt")).unwrap(), b"m");
    undone(&game, &edited);
    undone(&game, &middle);
    undone(&game, &before);
}

#[test]
fn rdr2_moves_only_what_the_game_does_not_have() {
    let game = rdr2("cut-rdr2");
    let to = place(&game, "update_9.rpf/x64/moved", OVERLAY);
    let own = cut(&clip(&game, &["update_9.rpf/x64/data"]), &to).unwrap_err();
    assert!(own.to_string().contains("the game's own files cannot be taken out of its archives"));
    assert!(files(game.path()).keys().all(|k| !k.starts_with("lml/")));
    game.write("lml/replace/update_9/x64/added/a.ymt", b"a");
    let before = files(game.path());
    cut(&clip(&game, &["update_9.rpf/x64/added"]), &to).unwrap();
    assert_eq!(read(&game, "update_9.rpf/x64/moved/added/a.ymt").unwrap(), b"a");
    assert!(read(&game, "update_9.rpf/x64/added/a.ymt").is_none());
    undone(&game, &before);
    // Out of a nested archive, whose copy in lml/replace is changed.
    cut(&clip(&game, &["update_9.rpf/x64/ui/in.rpf/set"]), &to).unwrap();
    assert_eq!(read(&game, "update_9.rpf/x64/moved/set/x.ymt").unwrap(), b"x");
    assert!(read(&game, "update_9.rpf/x64/ui/in.rpf/set/x.ymt").is_none());
    undone(&game, &before);
}
