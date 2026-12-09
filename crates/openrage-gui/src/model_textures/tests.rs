use openrage_app::models::LoadedModel;
use rage_formats::drawable::{Drawable, Shader, param};
use rage_formats::texture::{Dimension, Format, Texture};
use rage_formats::ytd::{Layout, TextureDictionary};
use slint::Model;

use super::*;
use crate::util::test_support::*;

const MODEL: &str = "x64e.rpf/levels/gta5/vehicles.rpf/adder.yft";
const BESIDE: &str = "x64e.rpf/levels/gta5/vehicles.rpf";

fn texture(name: &str) -> Texture {
    Texture {
        name: name.into(),
        width: 2,
        height: 2,
        depth: 1,
        levels: 1,
        format: Format::R8G8B8A8_UNORM,
        dimension: Dimension::Texture2D,
        usage: 0,
        data: vec![200; 16],
    }
}

fn dictionary(names: &[&str]) -> TextureDictionary {
    TextureDictionary {
        textures: names.iter().map(|n| texture(n)).collect(),
        errors: Vec::new(),
        layout: Layout::Rdr2,
        version: 0,
        root: Vec::new(),
        stored: Vec::new(),
    }
}

/// A car using `badges` (embedded), `adder_body` (beside it) and `lost` (nowhere).
fn car() -> Arc<ModelPreview> {
    let names = ["adder_body", "badges", "lost"];
    let shader = Shader {
        name_hash: 0,
        textures: names.iter().map(|n| (*n).to_owned()).collect(),
        samplers: names.iter().map(|n| (param::DIFFUSE_TEX, (*n).to_owned())).collect(),
    };
    let d = Drawable { shaders: vec![shader], textures: Some(dictionary(&["badges"])), ..Default::default() };
    let mut loaded = LoadedModel::from_drawables(vec![("adder".into(), d)]);
    loaded.external.push(("adder.ytd".into(), dictionary(&["Adder_Body"])));
    Arc::new(model_ui::model_preview(loaded))
}

fn dict(name: &str) -> TextureOrigin {
    TextureOrigin::Dictionary(name.into())
}

#[test]
fn origins_become_row_kinds_with_their_source() {
    assert_eq!(kind(Some(&TextureOrigin::Embedded)), (EMBEDDED, ""));
    assert_eq!(kind(Some(&dict("adder.ytd"))), (DICTIONARY, "adder.ytd"));
    assert_eq!(kind(Some(&TextureOrigin::Added("mine.dds".into()))), (ADDED, "mine.dds"));
    assert_eq!(kind(Some(&TextureOrigin::Shared)), (SHARED, ""));
    assert_eq!(kind(None), (MISSING, ""));
}

#[test]
fn only_dictionary_names_that_are_files_name_a_file() {
    assert_eq!(file_of("adder.ytd"), Some("adder.ytd"));
    assert_eq!(file_of("cs_taxi.wtd"), Some("cs_taxi.wtd"));
    assert_eq!(file_of("core.ypt textures"), Some("core.ypt"));
    assert_eq!(file_of("palettes (baked)"), None);
    assert_eq!(file_of("body_d (shared)"), None);
    assert_eq!(file_of("noextension"), None);
    assert_eq!(file_of(".ytd"), None);
    assert_eq!(file_of("odd.verylong"), None);
}

#[test]
fn each_origin_has_its_place() {
    let embedded = Place::Path(format!("{MODEL}/{}", browser::MODEL_TEXTURES));
    assert_eq!(place(Some(MODEL), Some(&TextureOrigin::Embedded)), embedded);
    let beside = Place::File { name: "vehshare.ytd".into(), beside: BESIDE.into() };
    assert_eq!(place(Some(MODEL), Some(&dict("vehshare.ytd"))), beside);
    assert_eq!(place(Some(MODEL), Some(&dict("palettes (baked)"))), Place::Nowhere);
    assert_eq!(place(Some(MODEL), Some(&TextureOrigin::Shared)), Place::Nowhere);
    assert_eq!(place(Some(MODEL), Some(&TextureOrigin::Added("a.ytd".into()))), Place::Nowhere);
    assert_eq!(place(Some(MODEL), None), Place::Nowhere);
    // Without a path (a model a plugin made) or embedded in a file with no texture listing.
    assert_eq!(place(None, Some(&dict("adder.ytd"))), Place::Nowhere);
    assert_eq!(place(Some("a.rpf/tree.ydr.xml"), Some(&TextureOrigin::Embedded)), Place::Nowhere);
}

#[test]
fn the_dictionary_beside_the_model_wins_then_the_first_hit() {
    let hits = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let found = hits(&["x64e.rpf/vehshare.ytd", &format!("{BESIDE}/VEHSHARE.ytd"), "update/vehshare_old.ytd"]);
    assert_eq!(pick_location("vehshare.ytd", BESIDE, &found), format!("{BESIDE}/VEHSHARE.ytd"));
    let found = hits(&["update/vehshare_old.ytd", "x64e.rpf/vehshare.ytd", "update/x/vehshare.ytd"]);
    assert_eq!(pick_location("vehshare.ytd", BESIDE, &found), "x64e.rpf/vehshare.ytd");
    assert_eq!(pick_location("adder.ytd", BESIDE, &[]), format!("{BESIDE}/adder.ytd"));
    assert_eq!(pick_location("adder.ytd", "", &[]), "adder.ytd");
}

#[test]
fn rows_mark_missing_textures_and_what_can_be_found() {
    let used = car().loaded.used_textures();
    let thumb = Some(texture_window::image(&(1, 1, vec![0, 0, 0, 255])));
    let rows = rows(Some(MODEL), &used, &[None, thumb]);
    let seen: Vec<(&str, i32, &str, bool, bool)> =
        rows.iter().map(|r| (r.name.as_str(), r.kind, r.source.as_str(), r.has_thumb, r.located)).collect();
    assert_eq!(
        seen,
        [
            ("lost", MISSING, "", false, false),
            ("Adder_Body", DICTIONARY, "adder.ytd", true, true),
            ("badges", EMBEDDED, "", false, true),
        ]
    );
}

#[test]
fn showing_a_model_lists_its_textures_and_clearing_empties_the_list() {
    let ui = headless();
    install_app(None);
    show(&ui, &car(), Some(MODEL.into()));
    let rows = ui.get_model_texture_rows();
    assert_eq!(rows.row_count(), 3);
    assert_eq!(ui.get_model_textures_missing(), 1);
    assert_eq!(rows.row_data(1).map(|r| r.name.to_string()).as_deref(), Some("Adder_Body"));
    assert_eq!(picked(2), Some(("badges".into(), Place::Path(format!("{MODEL}/textures")))));
    assert_eq!(picked(0), Some(("lost".into(), Place::Nowhere)));
    assert_eq!(picked(3), None);
    assert_eq!(picked(-1), None);
    clear(&ui);
    assert_eq!((ui.get_model_texture_rows().row_count(), ui.get_model_textures_missing()), (0, 0));
    assert_eq!(picked(0), None);
}

#[test]
fn thumbnails_follow_the_list() {
    let thumbs = thumbnails(&car());
    assert_eq!(thumbs.len(), 3);
    assert!(thumbs[0].is_none());
    assert_eq!(thumbs[1].as_ref().map(|(w, h, _)| (*w, *h)), Some((2, 2)));
}

#[test]
fn finding_a_place_needs_no_index_for_paths_and_nothing_for_nowhere() {
    assert_eq!(locate(Place::Path("a.ytd".into())), Some("a.ytd".into()));
    assert_eq!(locate(Place::Nowhere), None);
    install_app(None);
    let beside = Place::File { name: "adder.ytd".into(), beside: BESIDE.into() };
    assert_eq!(locate(beside), Some(format!("{BESIDE}/adder.ytd")));
}

#[test]
fn rows_out_of_range_do_nothing() {
    let ui = headless();
    install_app(None);
    clear(&ui);
    open(&ui, 0);
    reveal(&ui, 5);
    assert_eq!(ui.get_model_texture_rows().row_count(), 0);
}
