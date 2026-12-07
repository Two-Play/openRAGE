use super::*;
use crate::util::test_support::*;

#[test]
fn only_the_side_buttons_of_a_mouse_step_through_the_history() {
    assert_eq!(step_of(MouseButton::Back), Some(Step::Back));
    assert_eq!(step_of(MouseButton::Forward), Some(Step::Forward));
    for other in [MouseButton::Left, MouseButton::Right, MouseButton::Middle, MouseButton::Other(9)] {
        assert_eq!(step_of(other), None, "{other:?}");
    }
}

#[test]
fn the_side_buttons_go_back_and_forward() {
    install_app(None);
    let ui = headless();
    crate::callbacks::wire_callbacks(&ui);
    let results = || rage_index::SearchResults::default();
    show_search_results(&ui, "a".into(), results(), true, 1, true);
    show_search_results(&ui, "b".into(), results(), true, 1, true);
    // Without a game the searches are not run again: the history shows where it went.
    let place = || with_app(|a| (a.history.can_back(), a.history.can_forward()));
    assert_eq!(place(), (true, false));
    go(&ui, Step::Back);
    assert_eq!(place(), (false, true), "back at the first search");
    go(&ui, Step::Forward);
    assert_eq!(place(), (true, false), "forward at the second search");
}
