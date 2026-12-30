use super::*;
use crate::util::test_support::*;

#[test]
fn a_message_about_a_change_is_said_in_the_windows_language() {
    install_app(None);
    let ui = headless();
    crate::i18n::apply(&ui, Some("de"));
    assert_eq!(told("Replaced a.ytd"), "a.ytd ersetzt");
    assert_eq!(told("Imported a.xml into b.ymap"), "a.xml in b.ymap importiert");
    assert_eq!(told("Undone: Deleted 3 items"), "Rückgängig gemacht: 3 Elemente gelöscht");
    assert_eq!(told("Deleted old items"), "old items gelöscht", "a file of that name, not a count");
    assert_eq!(told("Deleted a.txt failed: disk full"), "Fehlgeschlagen: a.txt gelöscht: disk full");
    assert_eq!(told("My Mod: wrote x64/a.dat"), "My Mod: wrote x64/a.dat", "not a known sentence");
    crate::i18n::apply(&ui, Some("en"));
    assert_eq!(told("Undone: Deleted 3 items"), "Undone: Deleted 3 items");
}

#[test]
fn no_sentence_hides_one_with_more_words() {
    for sentence in sentences() {
        let message = sentence.replace("{}", "7");
        let first = sentences().find(|s| values(s, &message).is_some());
        assert_eq!(first, Some(sentence), "stands too late in the list");
    }
}
