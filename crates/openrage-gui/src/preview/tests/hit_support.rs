//! A synthetic game folder and the two ways to look at one file: selected in its folder, and selected as a search hit.

use std::path::{Path, PathBuf};

use rage_rpf::ArchiveWriter;

use super::support::listing;
use crate::browser::{self, Item, ItemKind, Location};
use crate::preview::*;
use crate::test_env::Scratch;
use crate::util::Meta;
use crate::util::test_support::{awc_bytes, ytd_bytes};

/// A GTA V archive with one of everything the preview tells apart; `hello` is what `data/hello.txt` holds.
pub(super) fn archive(hello: &str) -> Vec<u8> {
    let mut inner = ArchiveWriter::new();
    inner.add_file("deep/note.txt", b"nested needle note\n".to_vec()).expect("inner file");
    inner.add_resource_file("deep/tex.ytd", ytd_bytes()).expect("inner dictionary");
    let mut w = ArchiveWriter::new();
    w.add_file("data/hello.txt", hello.as_bytes().to_vec()).expect("file");
    w.add_file("data/config.xml", b"<root><a/></root>".to_vec()).expect("xml");
    w.add_file("data/names.nametable", b"alpha\0beta\0".to_vec()).expect("text table");
    w.add_file("data/blob.bin", vec![0, 1, 2, 3, 255, 254]).expect("binary");
    w.add_resource_file("textures/test.ytd", ytd_bytes()).expect("dictionary");
    w.add_file("inner.rpf", inner.build().expect("inner archive")).expect("nested");
    w.add_file("sounds.awc", awc_bytes()).expect("sound container");
    w.build().expect("archive")
}

/// A game folder: `common.rpf`, a loose file, a sub folder and a `mods` folder that replaces the loose file and the
/// archive.
pub(super) fn game() -> (Scratch, PathBuf) {
    let scratch = Scratch::new("hits");
    scratch.write("game/common.rpf", &archive("hello needle\n"));
    scratch.write("game/readme.txt", b"loose readme needle\n");
    scratch.write("game/sub/loose.txt", b"in a folder\n");
    scratch.write("game/GTA5.exe", b"");
    scratch.write("game/mods/readme.txt", b"modded readme needle\n");
    scratch.write("game/mods/common.rpf", &archive("modded hello needle\n"));
    let path = scratch.path().join("game");
    (scratch, path)
}

/// What is shown for one file: the info panel, the preview and which large view it opens.
#[derive(Debug, PartialEq)]
pub(super) struct Shown {
    pub kind: ItemKind,
    pub panel: Meta,
    pub meta: Meta,
    pub body: String,
    pub image: Option<(u32, u32, Vec<u8>)>,
    pub special: Option<std::mem::Discriminant<SpecialPreview>>,
}

fn split(vpath: &str) -> (String, &str) {
    (browser::parent(vpath).unwrap_or_default(), vpath.rsplit('/').next().unwrap_or(vpath))
}

/// The file selected in its folder.
pub(super) fn in_folder(game: &Path, vpath: &str, overlay: bool) -> Shown {
    let (folder, name) = split(vpath);
    let (l, _) = browser::list(game, &folder, None, overlay).unwrap_or_else(|e| panic!("{folder}: {e}"));
    let idx = l.items.iter().position(|i| i.name == name).unwrap_or_else(|| panic!("{vpath} is not in its folder"));
    let it = &l.items[idx];
    let (meta, body, image) = match preview_source(&l, it, idx, &Some(game.to_path_buf()), overlay) {
        Some(source) => load_preview(source, None),
        None => (Meta::new(), String::new(), None),
    };
    Shown {
        kind: it.kind,
        panel: selection_info(it, false),
        meta,
        body,
        image,
        special: special_preview(it, None).map(|s| std::mem::discriminant(&s)),
    }
}

/// The index's item for a file: what it knows of it (kind by tag, size, why it matched), not what the folder shows.
pub(super) fn tagged(game: &Path, vpath: &str, info: &str) -> Item {
    let (folder, name) = split(vpath);
    let (l, _) = browser::list(game, &folder, None, true).unwrap_or_else(|e| panic!("{folder}: {e}"));
    let found = l.items.into_iter().find(|i| i.name == name).unwrap_or_else(|| panic!("{vpath} is not in its folder"));
    let kind = if found.kind == ItemKind::Ped { ItemKind::Resource } else { found.kind };
    Item { kind, info: info.into(), vpath: Some(vpath.into()), mark: None, entry: None, ..found }
}

/// The same file selected as a hit of a search for `query`.
pub(super) fn as_hit(game: &Path, vpath: &str, overlay: bool, info: &str, query: &str) -> Shown {
    let hit = tagged(game, vpath, info);
    let l = listing("?q", Location::Search { query: query.into(), summary: String::new() }, vec![hit.clone()]);
    let source = preview_source(&l, &hit, 0, &Some(game.to_path_buf()), overlay).expect("a source");
    let found = resolve_job_source(source, &None);
    let shown = HitJob { item: hit, search: true }.panel_item(found.item.clone());
    let (mut meta, body, image) = load_found(found, None);
    meta.retain(|(k, _)| k != "Match");
    Shown {
        kind: shown.kind,
        panel: selection_info(&shown, false),
        meta,
        body,
        image,
        special: special_preview(&shown, None).map(|s| std::mem::discriminant(&s)),
    }
}
