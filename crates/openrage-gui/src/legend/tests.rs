use std::collections::HashSet;

use rage_index::HitReason;

use super::*;
use crate::util::test_support::item;

fn marked(name: &str, kind: ItemKind, mark: Mark, info: &str) -> Item {
    Item { mark: Some(mark), info: info.into(), ..item(name, kind) }
}

/// The marks, listed so that a new one fails to compile here until the legend knows it.
fn every_mark_by_match(m: Mark) -> usize {
    match m {
        Mark::Replaced => 0,
        Mark::New => 1,
        Mark::ContainsMods => 2,
        Mark::Added => 3,
        Mark::Changed => 4,
        Mark::Removed => 5,
    }
}

#[test]
fn the_list_of_all_marks_is_complete_and_in_order() {
    let indices: Vec<usize> = Mark::ALL.iter().map(|m| every_mark_by_match(*m)).collect();
    assert_eq!(indices, [0, 1, 2, 3, 4, 5]);
}

#[test]
fn every_mark_has_a_legend_line_with_its_label_colour_and_meaning() {
    let lines = lines("");
    for mark in Mark::ALL {
        let line = lines
            .iter()
            .find(|l| l.level == 0 && l.mark != 0 && l.word == mark.label())
            .unwrap_or_else(|| panic!("{mark:?} is not in the legend"));
        assert_eq!(line.mark, navigate::mark_index(Some(mark)));
        assert_eq!(line.meaning, mark_meaning(mark));
        assert!(!line.meaning.is_empty());
    }
}

#[test]
fn every_word_of_the_info_column_the_code_produces_is_explained() {
    let mut produced: Vec<String> =
        [DEFLATE, ENCRYPTED, OODLE, ZLIB, PED, VIDEO, SOUNDS, HIT_NAME, HIT_HASH, HIT_TEXT, IN_THE_GAME]
            .into_iter()
            .map(str::to_owned)
            .collect();
    produced.extend([version(171), version(2), chunks(3), textures(64), channels(2)]);
    produced.extend([picture(512, 256, "BC1"), picture(4, 4, &rage_formats::texture::Format(77).name())]);
    produced.extend([browser::seconds(0.0), browser::seconds(83.4), browser::seconds(3599.9)]);
    produced.extend(ChangeKind::ALL.iter().map(|k| k.label().to_owned()));
    // The words of GTA IV resources: every type number the game can have.
    produced.extend((0..2000).chain([u32::MAX]).map(|t| openrage_app::gta4::resource_type_name(t).to_owned()));
    for word in produced {
        assert!(explain_word(&word).is_some(), "{word:?} is not explained in the legend");
    }
}

#[test]
fn the_reasons_of_a_search_hit_are_all_explained() {
    for reason in [HitReason::Name, HitReason::NameHash, HitReason::Content] {
        let word = match reason {
            HitReason::Name => HIT_NAME,
            HitReason::NameHash => HIT_HASH,
            HitReason::Content => HIT_TEXT,
        };
        assert!(explain_word(word).is_some(), "{word}");
    }
}

#[test]
fn words_that_the_code_does_not_produce_are_not_explained() {
    for word in ["", "v", "vx", "v1.2", "12 chunks!", "banana", "1:2", "4x4 BC1", "512×512"] {
        assert!(explain_word(word).is_none(), "{word:?}");
    }
}

#[test]
fn the_info_words_have_no_duplicates_and_every_group_has_a_title_and_meanings() {
    let mut seen = HashSet::new();
    for group in info_groups() {
        assert!(!group.title.is_empty());
        assert!(!group.entries.is_empty(), "{}", group.title);
        for e in &group.entries {
            assert!(seen.insert(e.word), "{} is listed twice", e.word);
            assert!(!e.meaning.is_empty(), "{} has no meaning", e.word);
            assert!(!e.meaning.ends_with('.'), "{} ends with a full stop", e.word);
        }
    }
}

#[test]
fn the_legend_has_no_duplicate_lines_in_a_section() {
    let mut section = String::new();
    let mut seen = HashSet::new();
    for line in lines("") {
        if line.level == 1 {
            section = line.word;
            seen.clear();
        } else if line.level == 0 {
            assert!(seen.insert((line.word.clone(), line.detail.clone())), "{} twice in {section}", line.word);
            assert!(!line.meaning.is_empty(), "{} has no meaning", line.word);
        }
    }
}

#[test]
fn the_legend_has_its_four_sections_in_order() {
    let sections: Vec<String> = lines("").into_iter().filter(|l| l.level == 1).map(|l| l.word).collect();
    assert_eq!(sections, ["File types", "Folders", "Marks", "Info column"]);
}

#[test]
fn every_known_file_type_is_in_the_legend_with_its_extension() {
    let lines = lines("");
    for row in openrage_app::formats::TABLE.iter().filter(|r| r.kind.name != "Archive") {
        let name = row.kind.name;
        let line = lines.iter().find(|l| l.level == 0 && l.word == name && l.meaning == row.kind.meaning);
        let line = line.unwrap_or_else(|| panic!("{name} is not in the legend"));
        for ext in row.extensions.iter().filter(|e| !e.is_empty()) {
            let listed = line.detail.split(", ").any(|e| e == format!(".{ext}"));
            assert!(listed, "{ext} is not in the extensions of {name}: {}", line.detail);
        }
    }
}

#[test]
fn types_with_several_extensions_share_one_line() {
    let lines = lines("texture dictionary");
    let dict: Vec<&Line> = lines.iter().filter(|l| l.level == 0 && l.word == "Texture dictionary").collect();
    assert_eq!(dict.len(), 1);
    assert_eq!(dict[0].detail, ".wtd, .ytd, .#td");
}

#[test]
fn the_icons_and_badges_show_the_container_badge_and_the_icons_the_list_uses() {
    let lines = lines("");
    let badge = lines.iter().find(|l| l.container).expect("the container badge");
    assert_eq!(badge.word, "Stacked lines");
    for (icon, ..) in ICON_GROUPS {
        assert!(lines.iter().any(|l| l.icon == *icon && !l.container), "{icon}");
    }
    // The tints are the ones the list uses.
    let model = lines.iter().find(|l| l.word == "Model").expect("model icon");
    assert_eq!(model.tint, badges::icon("x.ydr", ItemKind::Resource).1);
}

#[test]
fn filtering_keeps_matching_entries_and_the_headings_above_them() {
    let found = lines("Oodle");
    let kinds: Vec<(i32, &str)> = found.iter().map(|l| (l.level, l.word.as_str())).collect();
    assert_eq!(kinds, [(1, "Info column"), (2, "Archives (GTA V, Red Dead Redemption 2)"), (0, "oodle")]);
    assert!(lines("no entry is like this ~~").is_empty());
    assert_eq!(lines("  MARKS ").len(), lines("marks").len());
}

#[test]
fn filtering_matches_the_extension_and_the_meaning() {
    assert!(lines(".gxt2").iter().any(|l| l.word == "Text table"));
    assert!(lines("replaces this file").iter().any(|l| l.word == "mod"));
}

#[test]
fn the_mark_tooltip_names_the_mark_and_says_what_it_means() {
    assert_eq!(mark_tip(None), "");
    assert_eq!(mark_tip(Some(Mark::Replaced)), "mod — A file in the mods folder replaces this file of the game");
    for mark in Mark::ALL {
        assert!(mark_tip(Some(mark)).starts_with(mark.label()));
    }
}

#[test]
fn the_info_tooltip_of_a_mod_file_explains_the_mark_the_version_and_encryption() {
    let it = marked("a.ydr", ItemKind::Resource, Mark::Replaced, "v171, enc");
    assert_eq!(
        info_tip(&it),
        "mod — A file in the mods folder replaces this file of the game · v171 — Resource version, the version of \
         the file's format · enc — Encrypted"
    );
}

#[test]
fn the_info_tooltip_of_an_archive_entry_explains_each_word() {
    let it = Item { info: "v13, oodle, enc".into(), ..item("a.ydr", ItemKind::Resource) };
    let tip = info_tip(&it);
    assert_eq!(tip.matches(" · ").count(), 2, "{tip}");
    assert!(tip.starts_with("v13 — "), "{tip}");
    assert!(tip.contains("oodle — Compressed with Oodle"), "{tip}");
    assert!(tip.ends_with("enc — Encrypted"), "{tip}");
}

#[test]
fn the_info_tooltip_of_a_texture_names_the_size_and_the_format() {
    let it = Item { info: picture(512, 256, "BC3"), ..item("tex", ItemKind::Texture) };
    assert_eq!(info_tip(&it), "512×256 BC3 — Size of a texture in pixels and its pixel format");
}

#[test]
fn the_info_tooltip_of_a_sound_explains_the_duration_and_the_channels() {
    let single = Item { info: browser::seconds(83.4), ..item("0000abcd", ItemKind::Sound) };
    assert!(info_tip(&single).starts_with("1:23.4 — Length of a sound"));
    let stream = Item { info: format!("{} · {}", browser::seconds(5.0), channels(2)), ..single };
    let tip = info_tip(&stream);
    assert!(tip.starts_with("0:05.0 — Length of a sound"), "{tip}");
    assert!(tip.contains(" · 2 ch — Number of channels"), "{tip}");
}

#[test]
fn the_info_tooltip_of_a_search_hit_says_why_it_matched() {
    let hit = Item { info: HIT_HASH.into(), vpath: Some("x.rpf/a.ydr".into()), ..item("a.ydr", ItemKind::Resource) };
    assert!(info_tip(&hit).starts_with("hash — The hash of the name"));
    // A hit's mark word is not in its cell, so the tooltip does not explain it either.
    let marked_hit = Item { mark: Some(Mark::Added), ..hit };
    assert!(!info_tip(&marked_hit).contains("added"));
}

#[test]
fn the_info_tooltip_of_a_mark_without_other_words_is_just_the_mark() {
    let it = marked("dir", ItemKind::Dir, Mark::ContainsMods, "");
    assert_eq!(info_tip(&it), mark_tip(Some(Mark::ContainsMods)));
}

#[test]
fn nothing_to_explain_gives_no_tooltip() {
    assert_eq!(info_tip(&item("a.txt", ItemKind::File)), "");
    let unknown = Item { info: "something else".into(), ..item("a.txt", ItemKind::File) };
    assert_eq!(info_tip(&unknown), "");
}

#[test]
fn a_history_entry_explains_its_package() {
    let entry = Item {
        info: "Cool Mod 1.0".into(),
        detail: Some("mods/x.rpf".into()),
        vpath: Some("x.rpf".into()),
        ..item("Replaced a.ydr", ItemKind::Archive)
    };
    assert!(info_tip(&entry).starts_with("Cool Mod 1.0 — History: the package"));
    assert_eq!(kind_tip(&entry, "Archive"), "Archive — An archive that holds files; opens like a folder · mods/x.rpf");
}

#[test]
fn the_type_tooltip_gives_the_meaning_of_the_file_type() {
    let it = item("adder.ytd", ItemKind::Resource);
    assert_eq!(kind_tip(&it, "Texture dictionary"), "Texture dictionary — A set of textures that models and maps use");
    assert!(kind_tip(&item("x", ItemKind::Dir), "Folder").starts_with("Folder — "));
    assert_eq!(kind_tip(&item("a.zzz", ItemKind::File), "ZZZ file"), "");
}

#[test]
fn the_type_tooltip_of_a_search_hit_adds_where_it_is() {
    let hit = Item { vpath: Some("x.rpf/y/adder.ytd".into()), ..item("adder.ytd", ItemKind::Resource) };
    let tip = kind_tip(&hit, "Texture dictionary");
    assert!(tip.ends_with(" · x.rpf/y"), "{tip}");
    let unknown = Item { vpath: Some("x.rpf/a.zzz".into()), ..item("a.zzz", ItemKind::File) };
    assert_eq!(kind_tip(&unknown, "ZZZ file"), "x.rpf");
}

#[test]
fn file_rows_carry_the_tooltips() {
    let it = marked("adder.ytd", ItemKind::Resource, Mark::New, "v13");
    let row = navigate::file_row(&it);
    assert_eq!(row.mark_tip, mark_tip(Some(Mark::New)));
    assert_eq!(row.info_tip, info_tip(&it));
    assert_eq!(row.kind_tip, kind_tip(&it, "Texture dictionary"));
    assert_eq!(row.info, "new · v13");
    let plain = navigate::file_row(&item("a.zzz", ItemKind::File));
    assert_eq!((plain.mark_tip.as_str(), plain.info_tip.as_str(), plain.kind_tip.as_str()), ("", "", ""));
}

#[test]
fn every_file_type_stands_under_the_icon_it_is_shown_with() {
    let types = pages("").types;
    let mut heading: Option<&Line> = None;
    let mut counted = 0;
    for line in &types {
        if line.level == 2 {
            assert!(!line.icon.is_empty() && !line.meaning.is_empty(), "{}", line.word);
            heading = Some(line);
        } else {
            let group = heading.expect("a type before the first heading");
            // The last group takes the types whose icon has no group of its own.
            assert!(line.icon == group.icon || group.icon == "file", "{} under {}", line.word, group.word);
            assert!(!line.icon.is_empty(), "{} has no icon", line.word);
            counted += 1;
        }
    }
    let kinds = openrage_app::formats::TABLE.iter().map(|r| r.kind.name);
    let names: HashSet<&str> = kinds.filter(|name| *name != "Archive").collect();
    assert_eq!(counted, names.len());
    let dict = types.iter().find(|l| l.word == "Texture dictionary").expect("texture dictionary");
    assert_eq!((dict.icon, dict.tint), badges::icon("a.ytd", ItemKind::File));
}

#[test]
fn the_pages_hold_folders_marks_and_info_words_apart() {
    let pages = pages("");
    assert!(pages.folders.iter().all(|l| l.level == 0 && !l.icon.is_empty()));
    assert!(pages.folders.iter().any(|l| l.word == "Archive") && pages.folders.iter().any(|l| l.container));
    assert!(!pages.types.iter().any(|l| l.icon.starts_with("folder") || l.icon == "archive"));
    assert_eq!(pages.marks.len(), Mark::ALL.len());
    assert!(pages.info.iter().any(|l| l.word == "oodle"));
    // A filter narrows every page on its own.
    let found = super::pages("oodle");
    assert!(found.types.is_empty() && found.folders.is_empty() && found.marks.is_empty());
    assert_eq!(found.info.iter().filter(|l| l.level == 0).count(), 1);
}
