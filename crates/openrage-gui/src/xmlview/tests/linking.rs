use openrage_app::xmltree::explain::LinkKind;

use super::support::*;
use crate::test_env::{Scratch, main_window};
use crate::xmlview::links::{Found, decide, find, is_named};
use crate::xmlview::{LinkAction, Services};

#[test]
fn link_actions_have_names() {
    assert_eq!(LinkAction::parse("open"), Some(LinkAction::Open));
    assert_eq!(LinkAction::parse("show-in-folder"), Some(LinkAction::ShowInFolder));
    assert_eq!(LinkAction::parse("search"), Some(LinkAction::Search));
    assert_eq!(LinkAction::parse("copy"), None);
}

#[test]
fn a_file_is_named_by_its_name_or_hash_with_a_wanted_extension() {
    let models = LinkKind::Model.extensions();
    assert!(is_named("Prop_Tree.YDR", "prop_tree", models));
    assert!(is_named("prop_tree.yft", "prop_tree", models));
    assert!(!is_named("prop_tree.ytd", "prop_tree", models));
    assert!(!is_named("prop_tree2.ydr", "prop_tree", models));
    let hash = format!("0x{:08X}", rage_core::hash::joaat("prop_tree"));
    assert!(is_named("prop_tree.ydr", &hash, models));
    assert!(!is_named("other.ydr", &hash, models));
    assert!(is_named("dt1_txd.#td", "dt1_txd", LinkKind::TextureDictionary.extensions()));
}

#[test]
fn copies_of_one_file_count_once_and_different_files_are_several() {
    let v = |paths: &[&str]| paths.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>();
    assert_eq!(decide(&[]), Found::None);
    assert_eq!(decide(&v(&["a/x.ydr", "update/b/X.ydr"])), Found::One("a/x.ydr".into()));
    assert_eq!(decide(&v(&["a/x.ydr", "a/x.yft", "b/x.ydr"])), Found::Several(2));
}

#[test]
fn finding_without_a_search_index_says_so() {
    let dir = Scratch::new("xmlview-no-index");
    let err = find(&dir.path().join("index.db"), "prop_tree", LinkKind::Model.extensions());
    assert_eq!(err, Err("the search index has not been built yet".to_owned()));
}

#[test]
fn without_a_game_folder_a_link_cannot_be_looked_for_and_the_status_says_so() {
    let ui = main_window();
    let (stubbed, _) = stubs();
    let real = Services::of(&ui);
    let win = opened_with(&ui, "x/test.ymap", HASHED_MAP, Services { names: stubbed.names, opener: real.opener });
    win.invoke_select(3);
    win.invoke_field_action(0, "open".into());
    assert_eq!(win.get_status(), "Cannot look for the model alpha_tree: no game folder is open.");
    win.invoke_field_action(0, "search".into());
    assert_eq!(win.get_status(), "Searching for alpha_tree in the main window …");
}

#[test]
fn the_real_name_lookup_knows_built_in_names_and_not_unknown_hashes() {
    let ui = main_window();
    let names = Services::of(&ui).names;
    let hash = rage_core::hash::jenkins_bytes(b"CMapData");
    assert_eq!(names.name(hash).as_deref(), Some("CMapData"));
    assert_eq!(names.name(0x0BAD_F00D), None);
}
