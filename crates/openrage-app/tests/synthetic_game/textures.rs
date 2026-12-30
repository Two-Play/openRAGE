use std::io::Write;

use openrage_app::gta6::textures::{catalog, for_drawables, shared_for};
use rage_formats::drawable::param::{BUMP_TEX, DIFFUSE_TEX};
use rage_formats::drawable::{Drawable, Shader};

use crate::support::Game;

const KEY: u64 = 0x1122_3344_5566_7788;

/// A pool of two textures: one of 64 by 64 pixels (RGBA, one level, one zlib chunk) under `KEY`, one without data.
fn pool_file() -> Vec<u8> {
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    packed.write_all(&vec![0u8; 64 * 64 * 4]).unwrap();
    let mut packed = packed.finish().unwrap();
    let padding = packed.len().next_multiple_of(256) - packed.len();
    packed.resize(packed.len() + padding, 0);
    let data_at = 1024u64;
    let word =
        |offset: u64, codec: u64, page: u64, padding: u64| (offset / 256) | (codec << 26) | page << 30 | padding << 52;
    let mut file = b"RDS5".to_vec();
    file.extend_from_slice(&3u32.to_le_bytes());
    file.extend_from_slice(&(((1 + 4) * 4096u64) | (22 << 56)).to_le_bytes());
    file.extend_from_slice(&[0; 8]);
    file.extend_from_slice(&word(data_at, 8, 1, padding as u64).to_le_bytes());
    file.extend_from_slice(&word(data_at + packed.len() as u64, 0, 5, 0).to_le_bytes());
    file.resize(256, 0);
    file.extend_from_slice(b"ETPF");
    // The version of the texture list, then the number of textures and the size of their records.
    file.extend_from_slice(&634u32.to_le_bytes());
    file.extend_from_slice(&2u32.to_le_bytes());
    file.extend_from_slice(&48u32.to_le_bytes());
    let record = |page: u32| {
        let mut r = Vec::new();
        r.extend_from_slice(&(63u32 | 63 << 14 | 1 << 28).to_le_bytes());
        r.extend_from_slice(&(28u32 << 3 | 1 << 21 | 2 << 23).to_le_bytes());
        r.extend_from_slice(&page.to_le_bytes());
        r.extend_from_slice(&[0; 4]);
        r
    };
    file.extend(record(1));
    file.extend(record(0));
    file.extend_from_slice(&KEY.to_le_bytes());
    file.extend_from_slice(&[0; 8]);
    file.resize(data_at as usize, 0);
    file.extend_from_slice(&packed);
    file
}

fn model_using(parameter: u32, texture: &str) -> Vec<(String, Drawable)> {
    let shader = Shader {
        name_hash: 0,
        textures: vec![texture.into()],
        samplers: vec![(parameter, texture.into())],
        ..Default::default()
    };
    vec![("m".to_owned(), Drawable { shaders: vec![shader], ..Default::default() })]
}

#[test]
fn the_catalog_lists_the_textures_that_have_a_key() {
    let game = Game::new();
    game.put("pools/a.ttpf", &pool_file());
    let catalog = catalog(&game.root);
    assert_eq!((catalog.len(), catalog.is_empty()), (1, false));
    let texture = catalog.texture(KEY).unwrap();
    assert_eq!((texture.name.as_str(), texture.width, texture.height), ("1122334455667788", 64, 64));
    assert!(catalog.texture(KEY + 1).is_none());
    assert!(catalog.shared(KEY + 1, 256).is_none());
}

#[test]
fn a_shared_texture_is_the_same_while_somebody_holds_it() {
    let game = Game::new();
    game.put("a.ttpf", &pool_file());
    let catalog = catalog(&game.root);
    let first = catalog.shared(KEY, 256).unwrap();
    let again = catalog.shared(KEY, 256).unwrap();
    assert!(std::sync::Arc::ptr_eq(&first, &again));
    assert_eq!(first.name, "1122334455667788");
}

#[test]
fn a_game_without_pools_has_an_empty_catalog() {
    let game = Game::new();
    game.put("broken.ttpf", b"not a pool");
    let catalog = catalog(&game.root);
    assert!(catalog.is_empty());
    assert_eq!(catalog.len(), 0);
}

#[test]
fn a_model_gets_a_dictionary_of_the_textures_its_shaders_name() {
    let game = Game::new();
    game.put("a.ttpf", &pool_file());
    let dict = for_drawables(&game.root, &model_using(DIFFUSE_TEX, "1122334455667788")).unwrap();
    assert_eq!(dict.textures.len(), 1);
    assert_eq!(dict.textures[0].name, "1122334455667788");
    assert!(dict.errors.is_empty());
}

#[test]
fn no_dictionary_is_made_without_names_keys_or_pool_textures() {
    let game = Game::new();
    game.put("a.ttpf", &pool_file());
    assert!(for_drawables(&game.root, &[]).is_none());
    assert!(for_drawables(&game.root, &model_using(0x1234, "1122334455667788")).is_none());
    assert!(for_drawables(&game.root, &model_using(DIFFUSE_TEX, "not a key")).is_none());
    assert!(for_drawables(&game.root, &model_using(DIFFUSE_TEX, "0000000000000001")).is_none());
}

#[test]
fn shared_textures_depend_on_the_kind_and_the_size_asked_for() {
    let game = Game::new();
    game.put("a.ttpf", &pool_file());
    let colour = model_using(DIFFUSE_TEX, "1122334455667788");
    assert_eq!(shared_for(&game.root, &colour, 256, false).len(), 1);
    assert_eq!(shared_for(&game.root, &colour, 512, false).len(), 1);
    let bump = model_using(BUMP_TEX, "1122334455667788");
    assert!(shared_for(&game.root, &bump, 512, false).is_empty());
    assert_eq!(shared_for(&game.root, &bump, 512, true).len(), 1);
    assert!(shared_for(&game.root, &[], 512, true).is_empty());
}

#[test]
fn a_changed_pool_texture_is_kept_beside_the_pool_and_shown_in_its_place() {
    use openrage_app::textures::{edit_textures, existing_texture};
    use rage_formats::ytd_write::Edit;
    let game = Game::new();
    // What makes the folder one of GTA VI.
    game.put("data.rpf", b"9FPR\0\0\0\0\0\0\0\0\0\0\0\0");
    game.put("pools/a.ttpf", &pool_file());
    let page = "pools/a.ttpf/000000-000063";
    let red = |name: &str| {
        let mut texture = existing_texture(&game.root, None, page, name).unwrap();
        texture.data.as_chunks_mut::<4>().0.fill([255, 0, 0, 255]);
        texture
    };
    let shown = || catalog(&game.root).shared(KEY, 256).unwrap().data[0];
    assert_eq!((shown(), catalog(&game.root).texture(KEY).unwrap().data[0]), (0, 0));

    let (_, path) = edit_textures(&game.root, None, page, &[Edit::Set(red("000000"))]).unwrap();
    assert_eq!(path, game.root.join("mods/pool_textures/1122334455667788.dds"));
    assert_eq!((shown(), catalog(&game.root).texture(KEY).unwrap().data[0]), (255, 255));
    // The texture can be called by its key too, and is the changed one now.
    assert_eq!(existing_texture(&game.root, None, "pools/a.ttpf", "1122334455667788").unwrap().data[0], 255);
    assert_eq!(std::fs::read(game.root.join("pools/a.ttpf")).unwrap(), pool_file());

    // Undo and removing the changed texture both bring the pool's back.
    openrage_app::install::undo_last(&game.root).unwrap();
    assert_eq!(shown(), 0);
    edit_textures(&game.root, None, page, &[Edit::Set(red("000000"))]).unwrap();
    edit_textures(&game.root, None, page, &[Edit::Remove("000000".into())]).unwrap();
    assert_eq!(shown(), 0);

    // Refused: one without data, one that is not there, the pool's own and the pool as a file.
    let without_data = rage_formats::texture::Texture { name: "000001".into(), ..red("000000") };
    for edit in [Edit::Remove("000000".into()), Edit::Set(without_data), Edit::Remove("000007".into())] {
        assert!(edit_textures(&game.root, None, page, &[edit]).is_err());
    }
    assert!(openrage_app::install::put_loose(&game.root, "pools/a.ttpf", b"x", "").is_err());
}
