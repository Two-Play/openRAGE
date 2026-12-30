use super::*;
use crate::util::test_support::*;

#[test]
fn models_and_collisions_of_three_games_can_be_replaced() {
    for name in ["a.ydr", "a.yft", "a.ydd", "a.ybn", "a.wdr", "a.wft", "a.wdd", "a.wbn", "a.wbd"] {
        assert!(applies(&item(name, ItemKind::Resource)), "{name}");
        assert!(!applies(&Item { mark: Some(Mark::Removed), ..item(name, ItemKind::Resource) }), "{name}");
    }
    for name in ["a.ytd", "a.ymap", "a.#dr", "a.ypt", "a.ynv"] {
        assert!(!applies(&item(name, ItemKind::Resource)), "{name}");
    }
}

#[test]
fn the_options_are_those_the_file_has() {
    let of = |name: &str, rdr2| view(&Choice::new(format!("x.rpf/{name}"), rdr2));
    let v = of("a.ydr", false);
    assert!(v.can_collision && v.can_textures && v.textures && !v.can_donor && !v.is_collision && !v.can_replace);
    let v = of("a.ydr", true);
    assert!(!v.can_collision && !v.can_textures && !v.can_donor);
    let v = of("a.YBN", true);
    assert!(v.is_collision && v.can_donor && !v.can_textures && !v.can_collision);
    assert!(!of("a.yft", false).can_collision && of("a.wft", false).can_collision);
    for (name, rdr2) in [("a.ybn", false), ("a.ybn", true), ("a.ydr", true)] {
        assert!(of(name, rdr2).takes_xml, "{name}");
    }
    assert!(!of("a.ydr", false).takes_xml && !of("a.wbn", false).takes_xml);
}

#[test]
fn a_description_is_the_whole_dictionary() {
    let mut c = Choice::new("x.rpf/a.ydd".into(), true);
    (c.drawables, c.drawable) = (vec!["a".into(), "b".into()], 1);
    assert_eq!(c.one_drawable(Path::new("a.glb")), Some("b"));
    assert_eq!(c.one_drawable(Path::new("a.ydd.xml")), None);
    c.drawables.truncate(1);
    c.drawable = 0;
    assert_eq!(c.one_drawable(Path::new("a.glb")), None);
}

#[test]
fn an_export_brings_its_levels_and_collision() {
    let dir = Scratch::new("replace-model-siblings");
    for name in ["a.obj", "a_lod1.obj", "a_lod2.obj", "a_collision.obj"] {
        dir.write(name, b"");
    }
    let file = dir.write("a.obj", b"");
    let mut c = Choice::new("x.rpf/a.ydr".into(), false);
    c.set_file(file.clone());
    assert_eq!((c.levels.len(), c.collision.is_some(), view(&c).can_replace), (2, true, true));
    c.add_levels(vec![file.clone(), file.clone(), file.clone()]);
    assert_eq!(c.levels.len(), MAX_FURTHER_LODS);
    assert!(!view(&c).can_add_level);
    let mut c = Choice::new("x.rpf/a.ybn".into(), true);
    c.set_file(file);
    assert!(c.levels.is_empty() && c.collision.is_none());
}

#[test]
fn a_file_that_cannot_be_read_changes_nothing() {
    let s = game_folder();
    let game = game_path(&s);
    let mut c = Choice::new("common.rpf/nothing.ydr".into(), false);
    c.set_file(PathBuf::from("/nowhere/a.obj"));
    assert!(c.run(&game, None, "").is_err());
    assert!(openrage_app::install::undo_last(&game).unwrap().is_none());
}

#[test]
fn the_outcome_comes_before_what_went_where() {
    let lines = ["material a     → shader 0", "part door   → bone door", "closest level: 2 meshes"].map(String::from);
    assert_eq!(summary(&lines), "closest level: 2 meshes\nmaterial a → shader 0\npart door → bone door");
}
