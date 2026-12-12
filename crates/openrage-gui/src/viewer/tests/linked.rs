use slint::Model;

use super::super::linked::{rows, status};
use super::super::*;
use super::support::*;
use openrage_app::model_anims::{Link, Linked};

fn link(dictionary: &str, vpath: Option<&str>, source: &str) -> Link {
    Link { dictionary: dictionary.into(), clip: None, source: source.into(), vpath: vpath.map(Into::into) }
}

fn hipster() -> Linked {
    Linked {
        links: vec![
            link("move_m@generic", Some("x64c.rpf/anim/move_m@generic.ycd"), "peds.ymt · ClipDictionaryName"),
            link("move_m@gone", None, "peds.ymt · MovementClipSet move_m@gone"),
        ],
        note: "Clip sets not found: move_m@confident.".into(),
    }
}

#[test]
fn linked_rows_mark_the_default_their_source_and_what_is_missing() {
    let (rows, results, sources) = rows(&hipster().links);
    let shown: Vec<(&str, &str)> = rows.iter().map(|r| (r.name.as_str(), r.info.as_str())).collect();
    assert_eq!(
        shown,
        [
            ("move_m@generic.ycd", "Default · from peds.ymt · ClipDictionaryName"),
            ("move_m@gone", "from peds.ymt · MovementClipSet move_m@gone · not in the game's files"),
        ]
    );
    assert_eq!(results, ["x64c.rpf/anim/move_m@generic.ycd", "move_m@gone"]);
    assert_eq!(sources[1], "peds.ymt · MovementClipSet move_m@gone");
}

#[test]
fn the_status_counts_the_links_or_says_why_there_are_none() {
    assert_eq!(
        status(&hipster()),
        "2 clip dictionaries are linked to this model by the game's data. Clip sets not found: move_m@confident. \
         Search above for others; an empty search lists these again."
    );
    let none = Linked { links: Vec::new(), note: "vehicles.meta links no animation to this vehicle.".into() };
    assert_eq!(status(&none), "vehicles.meta links no animation to this vehicle. Search above for others.");
}

#[test]
fn an_empty_search_lists_the_linked_dictionaries_again() {
    let h = image_harness();
    wire_animation(&h.win, &h.state);
    h.state.borrow_mut().links = Some(hipster());
    h.win.invoke_anim_search("walk".into());
    assert!(h.state.borrow().results.is_empty() && h.state.borrow().sources.is_empty());
    h.win.invoke_anim_search("  ".into());
    assert_eq!(h.state.borrow().results.len(), 2);
    assert_eq!(h.win.get_anim_results().row_count(), 2);
    assert!(h.win.get_anim_status().starts_with("2 clip dictionaries"));
}

#[test]
fn a_linked_dictionary_missing_from_the_game_is_reported_when_opened() {
    let h = image_harness();
    wire_animation(&h.win, &h.state);
    h.state.borrow_mut().links = Some(hipster());
    h.win.invoke_anim_search("".into());
    h.win.invoke_anim_open(1);
    assert_eq!(
        h.win.get_anim_status().as_str(),
        "move_m@gone is linked to this model, but it is not in the game's files."
    );
    assert!(h.state.borrow().anim.is_none());
}

#[test]
fn opening_a_linked_dictionary_names_where_it_comes_from() {
    let h = image_harness();
    wire_animation(&h.win, &h.state);
    h.state.borrow_mut().links = Some(hipster());
    h.win.invoke_anim_search("".into());
    show_clip_dictionary(&h.win, &h.state, "a.ycd", dictionary(vec![turning(10, 1.0)]), "From peds.ymt · ");
    assert!(h.win.get_anim_status().starts_with("From peds.ymt · 1 clips · a.ycd"));
}

#[test]
fn a_playing_linked_clip_still_names_where_it_comes_from() {
    let h = harness(Content::Model(model(&[("body", "")], Vec::new(), Some(skeleton()))));
    wire_animation(&h.win, &h.state);
    show_clip_dictionary(&h.win, &h.state, "a.ycd", dictionary(vec![turning(10, 1.0)]), "From v_industrial.ytyp · ");
    h.win.invoke_anim_select(0);
    assert!(h.win.get_anim_status().starts_with("From v_industrial.ytyp · "), "{}", h.win.get_anim_status());
}
