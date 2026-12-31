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
fn a_message_of_several_parts_is_said_part_by_part() {
    install_app(None);
    let ui = headless();
    crate::i18n::apply(&ui, Some("de"));
    let parts = [told("Nothing was changed."), told("3 structures"), told("Select a texture first.")];
    assert_eq!(told("Nothing was changed.\nSelect a texture first."), format!("{}\n{}", parts[0], parts[2]));
    assert_ne!(parts[0], "Nothing was changed.");
    assert!(!told("4 structures · 12 lines of XML").contains("lines"), "both parts are said");
    assert_eq!(told("Cannot read a.ycd: no such file"), "a.ycd kann nicht gelesen werden: no such file");
    crate::i18n::apply(&ui, Some("en"));
}

#[test]
fn a_message_is_the_sentence_with_the_most_words() {
    for sentence in CHANGES.iter().chain(MESSAGES) {
        let message = sentence.replace("{}", "7");
        assert_eq!(fitting(&message).map(|(s, _)| s), Some(*sentence), "another sentence takes its place");
    }
    for sentence in AROUND {
        let message = sentence.replace("{}", "7");
        let first = AROUND.iter().find(|s| values(s, &message).is_some());
        assert_eq!(first, Some(sentence), "stands too late in the list");
    }
}

/// Whether `told` knows every part of `message`.
fn known(message: &str) -> bool {
    if let Some(values) = AROUND.iter().find_map(|s| values(s, message)) {
        return values.into_iter().all(known);
    }
    match BETWEEN.iter().find_map(|b| message.split_once(b)) {
        Some((one, others)) => known(one) && known(others),
        // (A command to type, or only a value.)
        None => {
            message.starts_with("  ") || matches!(message.trim_matches('"'), "7" | "") || fitting(message).is_some()
        }
    }
}

/// The program's own code by file below `dir` (from this crate), long texts joined to one line.
fn sources(dir: &str) -> Vec<(String, String)> {
    let mut dirs = vec![std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(dir)];
    let mut found = Vec::new();
    while let Some(dir) = dirs.pop() {
        for path in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
            let name = path.to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                dirs.push(path);
            } else if name.ends_with(".rs") && !["tests", "test_support", "debug.rs"].iter().any(|t| name.contains(t)) {
                let code = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
                let code = code.split("\\\n").map(str::trim_start).collect::<String>();
                let code = code.split("(\n").map(str::trim_start).collect::<Vec<_>>().join("(");
                found.push((name, code));
            }
        }
    }
    found
}

/// The literal at the start of `code` (also in `format!`), with 7 for each value; `None` if there is none. A value
/// right after a word or another value may be empty.
fn literal(code: &str) -> Option<String> {
    let code = code.strip_prefix("format!(").unwrap_or(code).strip_prefix('"')?;
    let quote = "\u{1}";
    let code = code.replace("\\\"", quote);
    let text = code.split_once('"')?.0.replace(quote, "\"").replace("\\n", "\n");
    let mut parts = text.split('{');
    let mut said = parts.next()?.to_owned();
    for part in parts {
        if !said.ends_with(char::is_alphanumeric) {
            said.push('7');
        }
        said.push_str(part.split_once('}')?.1);
    }
    Some(said)
}

#[test]
fn every_message_the_window_shows_can_be_said_in_its_language() {
    let mut seen = 0;
    let mut unknown = Vec::new();
    for (file, code) in sources("src") {
        for call in ["told(", "show_error(ui, ", "show_error(&ui, ", "show_warning(ui, ", "show_warning(&ui, "] {
            for message in code.split(call).skip(1).filter_map(literal) {
                seen += 1;
                if !known(&message) {
                    unknown.push(format!("{file}: {message}"));
                }
            }
        }
        for status in ["set_status(\"", "set_status(format!(", "set_anim_status(format!(", "set_error(format!("] {
            assert!(!code.replace("set_status(\"\"", "").contains(status), "{file} shows a message without `told`");
        }
    }
    assert!(seen > 150, "the search finds the messages: {seen}");
    assert!(unknown.is_empty(), "not in the lists of sentences: {unknown:#?}");
}

#[test]
fn every_reason_against_a_paste_can_be_said_in_the_windows_language() {
    let mut seen = 0;
    for (file, code) in sources("../openrage-app/src/mods") {
        if !file.contains("/transfer") {
            continue;
        }
        for reason in ["bail!(", "Some("].iter().flat_map(|call| code.split(call).skip(1)).filter_map(literal) {
            // (The dialog ends it like a sentence; "7: 7" passes on another reason.)
            seen += 1;
            assert!(reason == "7: 7" || known(&format!("{reason}.")), "{file}: {reason}");
        }
    }
    assert!(seen > 15, "the search finds the reasons: {seen}");
}
