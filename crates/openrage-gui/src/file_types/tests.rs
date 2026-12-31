use std::collections::HashSet;

use super::*;
use crate::util::test_support::*;

fn is_test(path: &std::path::Path) -> bool {
    let path = path.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap();
    path.components().any(|c| ["tests", "tests.rs", "debug.rs", "debug"].iter().any(|t| c.as_os_str() == *t))
}

/// Every text of the table of file types.
fn table_texts() -> Vec<&'static str> {
    formats::TABLE
        .iter()
        .flat_map(|r| [r.kind.name, r.kind.meaning, r.limit])
        .filter(|t| !t.is_empty())
        .chain(formats::REASONS)
        .collect()
}

/// The texts that `text("…")` and `text_with("…")` ask for in the program, and the keys and notes of the info panel.
fn asked_for() -> Vec<String> {
    let mut dirs = vec![std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut found = Vec::new();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") && !is_test(&path) {
                // (Long texts stand on lines of their own.)
                let code = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
                let code: String = code.split("\\\n").map(str::trim_start).collect();
                let code = code.split("(\n").map(str::trim_start).collect::<Vec<_>>().join("(");
                let english = |title: &str| !title.starts_with('"') && !title.starts_with("format!(\"");
                let titled = code.split(".set_title(").skip(1).all(english);
                assert!(titled, "a file dialog's title is not translated in {}", path.display());
                for call in ["(text(\"", " text(\"", "::text(\"", "text_with(\"", "kv(\"", "note(\""] {
                    found.extend(code.split(call).skip(1).filter_map(|c| Some(c.split_once('"')?.0.to_owned())));
                }
            }
        }
    }
    found
}

#[test]
fn every_text_can_be_translated() {
    let ui = headless();
    let listed: HashSet<String> = ui.global::<FileTexts>().get_all().iter().map(|t| t.en.to_string()).collect();
    let asked = asked_for();
    assert!(asked.iter().any(|t| t == "Import into {}"), "the search finds the texts");
    use openrage_app::xmltree::explain::LinkKind::*;
    let links =
        [Model, TextureDictionary, ClipDictionary, DrawableDictionary, PhysicsDictionary, Map, Archetypes, Audio];
    let ours = table_texts().into_iter().chain(crate::told::sentences()).chain(links.map(|l| l.label()));
    let wanted = ours.map(str::to_owned).chain(asked);
    let missing: HashSet<String> = wanted.filter(|t| !listed.contains(t)).collect();
    assert!(missing.is_empty(), "not in file_texts.slint: {missing:#?}");
}

#[test]
fn texts_follow_the_language_and_keep_their_place_for_a_name() {
    install_app(None);
    let ui = headless();
    crate::i18n::apply(&ui, Some("de"));
    assert_eq!(text("Texture dictionary"), "Textur-Dictionary");
    assert_eq!(crate::badges::type_name("a.ytd", ItemKind::Resource), "Textur-Dictionary");
    assert_eq!(text_with("Import into {}", "a.ymt"), "In a.ymt importieren");
    assert_eq!(text("never heard of"), "never heard of");
    for t in ui.global::<FileTexts>().get_all().iter() {
        assert_eq!(t.en.contains("{}"), t.here.contains("{}"), "{}", t.en);
    }
    crate::i18n::apply(&ui, Some("en"));
    assert_eq!(text("Texture dictionary"), "Texture dictionary");
}

#[test]
fn a_thread_can_take_the_words_along() {
    install_app(None);
    let ui = headless();
    crate::i18n::apply(&ui, Some("es"));
    navigate::set_game_label("RDR2");
    let words = Words::here();
    let there = std::thread::spawn(move || {
        words.enter();
        (text("Model"), open_game())
    });
    assert_eq!(there.join().unwrap(), ("Modelo".to_owned(), Some(Game::Rdr2)));
    crate::i18n::apply(&ui, Some("en"));
}

#[test]
fn the_label_of_every_game_is_known() {
    for (_, game) in formats::GAMES {
        // (As `start_browsing` sets it.)
        navigate::set_game_label(game.name());
        assert_eq!(open_game(), Some(game));
    }
    navigate::set_game_label("Game");
    assert_eq!(open_game(), None);
}

#[test]
fn what_cannot_be_done_is_told_in_the_info_panel() {
    navigate::set_game_label("GTA V");
    let script = item("main.ysc", ItemKind::Resource);
    assert_eq!((exports(&script).len(), imports(&script).len(), edit(&script)), (0, 0, Edit::No));
    assert!(limit(&script).contains("not compiled again"), "{}", limit(&script));
    let removed = Item { mark: Some(Mark::Removed), ..script };
    assert_eq!(limit(&removed), "", "there is no such file any more");
    assert_eq!(limit(&item("a.txt", ItemKind::File)), "");
}

#[test]
fn what_other_games_offer_for_such_a_file_is_explained() {
    navigate::set_game_label("GTA IV");
    let model = item("a.wdr", ItemKind::Resource);
    let told = not_offered(&model, &crate::exports::imports_in(true, &model));
    assert_eq!(told, "XML: Models have an XML form for Red Dead Redemption 2 only.");
    let collision = item("a.wbn", ItemKind::Resource);
    let told = not_offered(&collision, &crate::exports::imports_in(true, &collision));
    assert_eq!(told, "XML: Collisions have an XML form in every game but GTA IV.");
    navigate::set_game_label("RDR2");
    let model = item("a.ydr", ItemKind::Resource);
    let told = not_offered(&model, &crate::exports::imports_in(true, &model));
    assert_eq!(told, "openFormats: This format describes files of GTA IV and GTA V only.");
    navigate::set_game_label("GTA V");
    let sounds = item("a.awc", ItemKind::File);
    assert_eq!(not_offered(&sounds, &crate::exports::imports_in(true, &sounds)), "");
    let told = not_offered(&sounds, &crate::exports::imports_in(false, &sounds));
    let loose = "This is only written into a file of an archive that is open in the list.";
    assert_eq!(told, format!("Import openFormats, Import WAV: {loose}"));
    let textures = item("a.ytd", ItemKind::Resource);
    let told = not_offered(&textures, &crate::exports::imports_in(true, &textures));
    assert_eq!(told, "Import PNG, Import DDS: Open the file and replace the picture there.");
    assert_eq!(not_offered(&item("a.ytd", ItemKind::Dir), &[]), "");
}
