use super::*;
use crate::texture::{Dimension, Format};

fn texture(name: &str, side: u32, format: Format, fill: u8) -> Texture {
    let dimension = Dimension::Texture2D;
    let data = Vec::new();
    let t = Texture {
        name: name.into(),
        width: side,
        height: side,
        depth: 1,
        levels: 1,
        format,
        dimension,
        usage: 0,
        data,
    };
    Texture { data: vec![fill; t.expected_size().unwrap()], ..t }
}

/// A dictionary standing in for a model: its own root is the list of textures.
fn model() -> Resource {
    let textures = [texture("wood", 64, Format::BC1_UNORM, 1), texture("iron", 256, Format::BC1_UNORM, 2)];
    crate::ytd_rdr2::create(&textures).unwrap()
}

fn read_back(res: &Resource) -> Vec<(String, u32, Format, u8)> {
    let dict = read(res, Resource::ROOT).unwrap();
    let mut list: Vec<_> =
        dict.textures.iter().map(|t| (t.name.clone(), t.width, t.format, *t.data.last().unwrap())).collect();
    list.sort_by(|a, b| a.0.cmp(&b.0));
    list
}

fn set(res: &Resource, t: Texture) -> Result<Edited, ResourceError> {
    apply(res, &[Resource::ROOT], &[Edit::Set(t)])
}

#[test]
fn a_texture_written_over_itself_changes_nothing() {
    let res = model();
    let out = set(&res, texture("wood", 64, Format::BC1_UNORM, 1)).unwrap();
    assert!(out.in_place && out.resource.system == res.system && out.resource.graphics == res.graphics);
}

#[test]
fn a_smaller_texture_goes_where_the_old_one_was() {
    let res = model();
    let out = set(&res, texture("IRON", 128, Format::BC7_UNORM, 9)).unwrap();
    assert!(out.in_place);
    assert_eq!(out.resource.graphics.len(), res.graphics.len());
    assert_eq!(
        read_back(&out.resource),
        [("iron".into(), 128, Format::BC7_UNORM, 9), ("wood".into(), 64, Format::BC1_UNORM, 1)]
    );
}

#[test]
fn a_larger_texture_goes_behind_the_others_and_moves_nothing() {
    let res = model();
    let out = set(&res, texture("wood", 512, Format::BC7_UNORM, 9)).unwrap();
    assert!(!out.in_place);
    let new = &out.resource;
    assert_eq!((new.system.len(), new.graphics.len() % PAGE), (res.system.len(), 0));
    assert_eq!(new.graphics[..res.graphics.len()], res.graphics);
    assert_eq!(
        read_back(new),
        [("iron".into(), 256, Format::BC1_UNORM, 2), ("wood".into(), 512, Format::BC7_UNORM, 9)]
    );
    let info = new.u64(Resource::ROOT + 8).unwrap();
    assert_eq!((new.u8(info + 8).unwrap(), new.u8(info + 9).unwrap()), (1, 1));
}

#[test]
fn what_the_model_cannot_take_is_refused() {
    let res = model();
    let error = |r: Result<Edited, ResourceError>| r.map(|_| ()).unwrap_err().to_string();
    assert!(error(set(&res, texture("clay", 64, Format::BC1_UNORM, 1))).contains("not added"));
    assert!(error(apply(&res, &[Resource::ROOT], &[Edit::Remove("wood".into())])).contains("not removed"));
    assert!(error(set(&res, texture("wood", 62, Format::BC1_UNORM, 1))).contains("multiples of 4"));
    // Without a graphics page there is nowhere to put more pixels.
    let mut full = model();
    let info = full.u64(Resource::ROOT + 8).unwrap();
    full.bytes_mut(info + 9, 1).unwrap()[0] = 0;
    assert!(error(set(&full, texture("wood", 512, Format::BC1_UNORM, 1))).contains("no room"));
}
