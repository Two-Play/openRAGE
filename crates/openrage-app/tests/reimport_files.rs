//! "Replace" with an exported file: turned back into the entry's format, written, read again and undone.

mod common;

use common::Scratch;
use openrage_app::install::{self, Op};
use openrage_app::{new_archive, reimport};
use rage_formats::ynd;
use rage_resource::Resource;
use rage_resource::builder::{Builder, Segment};

const VPATH: &str = "x.rpf/nodes7.ynd";

/// Made-up path nodes of one area with two linked nodes.
fn nodes() -> Vec<u8> {
    let node = |x: &str, to: u8| {
        format!(
            r#"<Node x="{x}" y="2.5" z="1" street="0x00000001" flags="0 0 0 0 0 0"><Link area="7" node="{to}" flags="0 0 0" length="9" /></Node>"#
        )
    };
    let xml = format!(
        r#"<PathNodes area="7"><VehicleNodes>{}{}</VehicleNodes><PedestrianNodes /><Junctions /><JunctionNodes /></PathNodes>"#,
        node("1", 1),
        node("4", 0)
    );
    let mut root = vec![0u8; 0x70];
    root[0x48] = 1;
    let mut b = Builder::new();
    let root = b.add(Segment::System, root);
    b.add_pages_info(root, 0x08);
    let template = Resource::from_rsc7(&b.build(1).unwrap()).unwrap();
    ynd::PathNodes::from_xml(&xml).unwrap().build(&template).unwrap()
}

#[test]
fn an_edited_export_replaces_its_entry_and_can_be_undone() {
    let s = Scratch::new("reimport");
    let game = game_with(&s, &[("nodes7.ynd", &nodes())]);
    let archive = game.join("x.rpf");
    let before = std::fs::read(&archive).unwrap();

    let xml = || {
        let (node, _) = rage_mods::resolve(&game, VPATH, None).unwrap();
        let rage_rpf::vfs::Node::ArchiveFile(rpf, id) = node else { panic!("not in the archive") };
        ynd::read(&Resource::from_rsc7(&rpf.read(id).unwrap()).unwrap()).unwrap().to_xml()
    };
    let exported = xml();
    let edited = exported.replace("x=\"4\"", "x=\"8\"");
    assert_ne!(edited, exported);

    let content = |text: &str| reimport::content(&game, None, VPATH, "nodes7.ynd.xml", text.as_bytes().to_vec());
    let new = content(&edited).unwrap();
    assert!(new.starts_with(b"RSC7"), "the game's format, not the XML");
    install::apply(&game, None, "x.rpf", &[("nodes7.ynd".into(), Op::Set(new))], "Replace").unwrap();
    assert_eq!(xml(), edited, "the change and nothing else");
    assert!(content("<Other />").is_err());

    install::undo_last(&game).unwrap();
    assert_eq!(xml(), exported);
    assert_eq!(std::fs::read(&archive).unwrap(), before, "the game's archive is untouched");
}

/// `x.rpf` with `files` in a game folder of its own.
fn game_with(s: &Scratch, files: &[(&str, &[u8])]) -> std::path::PathBuf {
    let game = s.join("game");
    for (name, data) in files {
        s.write(&format!("folder/{name}"), data);
    }
    std::fs::create_dir_all(&game).unwrap();
    new_archive::create(None, &game.join("x.rpf"), Some(&s.join("folder")), false, "x").unwrap();
    game
}

#[test]
fn an_export_without_its_original_is_refused() {
    let s = Scratch::new("reimport_new");
    let game = game_with(&s, &[("nodes7.ynd", &nodes())]);
    let content = |vpath: &str, name: &str, data: &[u8]| reimport::content(&game, None, vpath, name, data.to_vec());
    for new in ["new.ynd", "new.ynv", "new.ymt", "new.ymap", "new.ycd"] {
        let error = content(&format!("x.rpf/{new}"), &format!("{new}.xml"), b"<a/>").unwrap_err();
        assert!(format!("{error:#}").contains(&format!("there is no x.rpf/{new} yet")), "{error:#}");
    }
    // Files that are no exports go in as they are.
    assert_eq!(content("x.rpf/new.xml", "new.xml", b"<a/>").unwrap(), b"<a/>");
    assert_eq!(content("x.rpf/new.ynd", "new.ynd", b"RSC7").unwrap(), b"RSC7");
}

#[test]
fn a_new_movie_is_made_from_an_exported_one_only() {
    let s = Scratch::new("reimport_movie");
    let game = game_with(&s, &[("a.txt", b"a")]);
    let content = |data: &[u8]| reimport::content(&game, None, "x.rpf/new.gfx", "new.swf", data.to_vec());
    // An empty stage, no frames, a tag (1000 is Scaleform's exporter), and the one that ends the movie.
    let movie = |signature: &[u8; 3], code: u16| {
        let tag = (code << 6).to_le_bytes();
        [&signature[..], &[8, 17, 0, 0, 0, 0, 0, 0, 0, 0], &tag, &[0, 0]].concat()
    };
    assert_eq!(content(&movie(b"FWS", 1000)).unwrap(), movie(b"GFX", 1000));
    assert!(content(&movie(b"FWS", 9)).is_err());
}

#[test]
fn an_entry_that_cannot_be_read_is_an_error() {
    let s = Scratch::new("reimport_damaged");
    // Not an archive, though its name says so; and a folder where the file should be.
    let game = game_with(&s, &[("nodes7.ynd", &nodes()), ("folder.ynd/a.txt", b"a")]);
    std::fs::write(game.join("broken.rpf"), b"no archive at all").unwrap();
    for (vpath, name) in
        [("broken.rpf/a.ynd", "a.ynd.xml"), ("broken.rpf/a.gfx", "a.swf"), ("x.rpf/folder.ynd", "folder.ynd.xml")]
    {
        let error = reimport::content(&game, None, vpath, name, b"<a/>".to_vec()).unwrap_err();
        assert!(format!("{error:#}").contains(&format!("{vpath} cannot be read")), "{error:#}");
    }
}
