//! The groups of "Load as well": a heading and the rows below it.

use super::super::group_of;

fn row(head: &str) -> crate::ViewExtra {
    crate::ViewExtra { head: head.into(), ..Default::default() }
}

#[test]
fn a_group_runs_from_its_heading_to_the_next() {
    let rows = [row(""), row(""), row("Interiors"), row(""), row(""), row("More"), row("")];
    assert_eq!(group_of(&rows, 2), 2..5);
    assert_eq!(group_of(&rows, 5), 5..7);
}

#[test]
fn the_last_row_alone_is_a_group_of_one() {
    let rows = [row(""), row("Interiors")];
    assert_eq!(group_of(&rows, 1), 1..2);
}
