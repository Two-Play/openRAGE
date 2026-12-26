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
    let game = s.join("game");
    s.write("folder/nodes7.ynd", &nodes());
    std::fs::create_dir_all(&game).unwrap();
    let archive = game.join("x.rpf");
    new_archive::create(None, &archive, Some(&s.join("folder")), false, "x").unwrap();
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
