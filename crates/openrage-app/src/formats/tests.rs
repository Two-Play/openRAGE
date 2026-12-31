use super::*;
use crate::gta4::TextForm;
use crate::textfile::TextFile;
use crate::{audio, audiodata, gta6, metadata, models, obj, openformats, pictures, reimport};

/// `(game, extension)` of every file type found in the real games.
fn census() -> Vec<(Game, &'static str)> {
    let lines = include_str!("census.txt").lines().filter(|l| !l.starts_with('#'));
    lines
        .flat_map(|line| {
            let (id, extensions) = line.split_once(": ").expect("game: extensions");
            let game = game(id).expect("a known game");
            extensions.split(' ').map(move |e| (game, if e == "-" { "" } else { e }))
        })
        .collect()
}

/// Every extension of every game in the table, with a file name that has it.
fn all() -> Vec<(Game, String, &'static Row)> {
    let name = |e: &str| match e {
        "" => "file".to_owned(),
        // (GTA IV's control maps are told by their whole name.)
        "cfg" => "default0.cfg".to_owned(),
        _ => format!("file.{e}"),
    };
    let of_game = |game: Game| TABLE.iter().filter(move |r| r.games.has(game)).map(move |r| (game, r));
    GAMES
        .iter()
        .flat_map(|(_, game)| of_game(*game))
        .flat_map(|(game, row)| row.extensions.iter().map(move |e| (game, name(e), row)))
        .collect()
}

fn is_gta5(game: Game) -> bool {
    matches!(game, Game::Gta5(_))
}

/// Fails with every name for which the table says something else than the code does.
#[track_caller]
fn agree(what: &str, table: impl Fn(Game, &Row) -> bool, code: impl Fn(Game, &str) -> bool) {
    let wrong: Vec<String> = all()
        .into_iter()
        .filter(|(game, name, row)| table(*game, row) != code(*game, name))
        .map(|(game, name, row)| format!("{} {name}: the table says {}", game.name(), table(game, row)))
        .collect();
    assert!(wrong.is_empty(), "{what}:\n{}", wrong.join("\n"));
}

#[test]
fn every_file_type_of_the_games_has_a_row() {
    let census = census();
    assert!(census.len() > 280, "the list is complete");
    let missing: Vec<String> = census
        .into_iter()
        .filter(|(game, e)| of(*game, format!("x.{e}").trim_end_matches('.')).is_none())
        .map(|(game, e)| format!("{} .{e}", game.name()))
        .collect();
    assert!(missing.is_empty(), "no row: {}", missing.join(", "));
}

#[test]
fn an_extension_has_one_row_in_a_game() {
    for (game, name, row) in all() {
        assert!(std::ptr::eq(of(game, &name).expect("a row"), row), "{} {name} has two rows", game.name());
        assert_eq!(name, name.to_ascii_lowercase());
    }
}

#[test]
fn names_are_looked_up_as_the_games_write_them() {
    let gta5 = Game::Gta5(Gta5Edition::Legacy);
    assert_eq!(of(gta5, "x64/a.b/ADDER.YFT").map(|r| r.kind.name), Some("Fragment"));
    assert_eq!(of(Game::Gta4, "sfx/radio.x/solo_06").map(|r| r.kind.name), Some("Audio container"));
    // The same letters stand for different layouts: a file is only what it is in its own game.
    assert!(of(Game::Rdr2, "a.yad").is_some() && of(Game::Gta6, "a.#ad").is_some());
    assert!(of(Game::Gta6, "a.yad").is_none() && of(gta5, "a.#dr").is_none());
}

/// A model is a "Model" in every game, and so on.
#[test]
fn one_kind_has_one_name_in_every_game() {
    for group in [
        &["wdr", "ydr", "#dr"][..],
        &["wdd", "ydd", "#dd"],
        &["wft", "yft", "#ft"],
        &["wtd", "ytd", "#td"],
        &["wbn", "ybn", "#bn"],
        &["wnv", "ynv", "#nv"],
        &["wpl", "ymap", "#map"],
        &["ide", "ytyp", "#typ"],
        &["ymt", "#mt"],
        &["ycd", "#cd"],
        &["wad", "yad", "#ad"],
        &["gxt", "gxt2", "yldb", "#ldb"],
        &["sco", "ysc", "#script"],
        &["wpfl", "ypt", "#pt"],
        &["bik", "bk2"],
        &["", "awc"],
        &["yas", "#as"],
        &["ypm", "#pm"],
        &["nod", "ynd"],
        &["rrr", "yvr"],
    ] {
        let rows = all().into_iter().filter(|(game, name, _)| {
            let extension = extension(name);
            // (Names without an extension are sounds in GTA IV only.)
            group.contains(&extension.as_str()) && (!extension.is_empty() || *game == Game::Gta4)
        });
        let names: std::collections::BTreeSet<&str> = rows.map(|(.., row)| row.kind.name).collect();
        assert_eq!(names.len(), 1, "{group:?}: {names:?}");
    }
    let kinds: Vec<&Kind> = TABLE.iter().map(|r| r.kind).collect();
    for (a, b) in kinds.iter().zip(kinds.iter().skip(1)) {
        assert!(a.name != b.name || std::ptr::eq(*a, *b), "two kinds are called {}", a.name);
    }
}

#[test]
fn what_is_not_possible_has_its_reason() {
    for (game, name, row) in all() {
        let place = format!("{} {name}", game.name());
        assert!(!row.kind.name.is_empty() && !row.kind.meaning.is_empty(), "{place}");
        if !row.can_change() || row.preview == Preview::Bytes {
            assert!(row.limit.ends_with('.'), "{place}: says neither how it is changed nor why it is not");
        }
        if !row.exports.is_empty() && row.imports.is_empty() {
            assert!(!row.limit.is_empty(), "{place}: exported, but no word on the way back");
        }
        assert!(row.imports.iter().all(|f| row.exports.contains(f)), "{place}: an import nothing can be made for");
    }
}

#[test]
fn models_are_exported_and_replaced_where_the_converters_say() {
    let gta6_model = |game, name: &str| game == Game::Gta6 && gta6::geometry::is_model(name);
    agree(
        "OBJ export",
        |_, r| r.exports.contains(&Format::Obj),
        |game, name| gta6_model(game, name) || obj::export::can_export(name),
    );
    agree(
        "OBJ import",
        |_, r| r.imports.contains(&Format::Obj),
        |game, name| gta6_model(game, name) || obj::replace::can_replace(name),
    );
    agree("glTF import", |_, r| r.imports.contains(&Format::Gltf), |_, name| obj::replace::can_replace(name));
    // (Red Dead Redemption 2's particles are listed, not drawn.)
    let listed = |game, name: &str| game == Game::Rdr2 && textures_only(name);
    agree("3D view", |_, r| r.preview == Preview::Model, |game, name| models::is_model(name) && !listed(game, name));
    agree(
        "glTF export",
        |_, r| r.exports.contains(&Format::Gltf),
        |game, name| models::is_model(name) && !listed(game, name) && models::gta6_bvh_model(name).is_none(),
    );
}

#[test]
fn the_materials_of_every_model_can_be_changed() {
    agree(
        "materials",
        |_, r| r.edit == Edit::Parts && matches!(r.kind.category, Category::Model | Category::Fragment),
        |_, name| crate::materials::is_model(name),
    );
}

fn textures_only(name: &str) -> bool {
    crate::textures::is_particles(name)
}

#[test]
fn texts_and_xml_are_what_the_converters_read_and_write() {
    let text = |game, name: &str| TextFile::in_game(game, name);
    let is_xml = |t: TextFile| t.text_extension() == "xml";
    agree(
        "text export",
        |_, r| r.exports.contains(&Format::Text),
        |game, name| text(game, name).is_some_and(|t| !is_xml(t)),
    );
    agree(
        "text import",
        |_, r| r.imports.contains(&Format::Text),
        |game, name| text(game, name).is_some_and(|t| !is_xml(t) && t.can_import()),
    );
    let collision = |game, name: &str| (is_gta5(game) || game == Game::Rdr2) && extension(name) == "ybn";
    let model_xml = |game, name: &str| (game == Game::Rdr2 && obj::rdr2::is_model(name)) || collision(game, name);
    let xml = |game, name: &str| {
        // (Audio data of the other games is laid out in another way.)
        let read = is_gta5(game) || !audiodata::is_audio_data(name);
        let audio = is_gta5(game) && extension(name) == "dat15";
        let metadata = audio || (game != Game::Gta4 && read && metadata::is_metadata(name));
        let rdr2 = game == Game::Rdr2;
        let clips = ((is_gta5(game) || rdr2) && extension(name) == "ycd") || (rdr2 && extension(name) == "yad");
        metadata || clips || model_xml(game, name) || text(game, name).is_some_and(is_xml)
    };
    agree("XML export", |_, r| r.exports.contains(&Format::Xml), xml);
    agree("XML import", |_, r| r.imports.contains(&Format::Xml), xml);
}

/// "Replace" with an export: either it is converted, or it is refused with the way it goes.
#[test]
fn every_import_is_taken_back() {
    for (game, name, row) in all().into_iter().filter(|(game, ..)| *game != Game::Gta6) {
        for format in Format::ALL {
            let converted = reimport::takes(game, &name, format);
            let elsewhere = match format {
                // (The picture of a recorded clip is replaced as a whole file.)
                Format::Png | Format::Dds => {
                    // (The textures of Red Dead Redemption 2's particles are not read.)
                    let read = extension(&name) != "tag" && !(game == Game::Rdr2 && extension(&name) == "ypt");
                    crate::batch::Kind::of(&name) == Some(crate::batch::Kind::Textures) && read
                }
                Format::Gltf | Format::Obj => obj::replace::can_replace(&name),
                Format::Xml => {
                    (game == Game::Rdr2 && obj::replace::can_replace(&name))
                        || (is_gta5(game) && extension(&name) == "ybn")
                }
                Format::Wav => (game == Game::Gta4 && extension(&name).is_empty()) || audio::is_audio(&name),
                Format::OpenFormats => has_openformats(game, &name),
                Format::Text | Format::Swf => false,
            };
            // Particles and single textures are exported only.
            let one_way = row.imports.is_empty();
            let claimed = row.imports.contains(&format);
            assert_eq!(claimed, (converted || elsewhere) && !one_way, "{} {name} from {}", game.name(), format.name());
        }
    }
}

fn has_openformats(game: Game, name: &str) -> bool {
    let model = openformats::Kind::of_game_file(name).is_some();
    (is_gta5(game) && (model || audio::is_audio(name))) || (game == Game::Gta4 && model)
}

#[test]
fn openformats_and_sounds_are_what_the_converters_know() {
    agree("openFormats", |_, r| r.exports.contains(&Format::OpenFormats), has_openformats);
    agree(
        "WAV",
        |_, r| r.exports.contains(&Format::Wav),
        |game, name| audio::is_audio(name) || (game == Game::Gta4 && extension(name).is_empty()),
    );
}

#[test]
fn previews_are_what_the_readers_know() {
    agree(
        "lists",
        |game, r| game == Game::Gta6 && r.preview == Preview::Contents && r.exports == [Format::Text],
        // (The interface's height map is drawn, too.)
        |game, name| game == Game::Gta6 && gta6::facts::is_listed(name) && extension(name) != "mhiu",
    );
    // GTA VI's tiles are drawn, too, and of a program its icon is shown.
    let tile = |name: &str| ["#hdat", "#msk", "mhiu", "dds", "tag"].contains(&extension(name).as_str());
    agree(
        "pictures",
        |_, r| r.preview == Preview::Picture,
        |_, name| tile(name) || pictures::is_picture(name) || pictures::is_program(name),
    );
    // What can be edited in the window as text has one, and the other way round.
    agree(
        "text forms in the editor",
        |game, r| matches!(game, Game::Gta4 | Game::Gta6) && r.edit == Edit::Text && r.exports == [Format::Text],
        |game, name| match game {
            Game::Gta4 => TextForm::of(name).is_some_and(|f| f.in_window() && !f.is_xml()) || extension(name) == "gxt",
            // (Those with an XML are only exported and imported.)
            Game::Gta6 => gta6::forms::Form::of(name).is_some_and(|f| f.can_import() && f.extension() == "txt"),
            _ => false,
        },
    );
}

#[test]
fn how_a_file_is_edited_follows_its_form_and_not_the_game() {
    for (game, name, row) in all() {
        let Some(TextFile::Form(form)) = TextFile::in_game(game, &name) else { continue };
        let other = if form.is_xml() { Edit::Text } else { Edit::Xml };
        assert_ne!(row.edit, other, "{} {name}", game.name());
    }
    let gta5 = Game::Gta5(Gta5Edition::Legacy);
    let edit = |game, name: &str| of(game, name).map(|r| r.edit);
    for name in ["a.yvr", "a.ywr", "a.ymap"] {
        assert_eq!(edit(gta5, name), Some(Edit::Xml), "{name}");
        assert_eq!(edit(Game::Rdr2, name), Some(Edit::Xml), "{name}");
    }
    assert_eq!((edit(gta5, "a.ynd"), edit(Game::Gta4, "a.nod")), (Some(Edit::Xml), Some(Edit::Text)));
}

#[test]
fn what_goes_out_and_in_as_xml_is_edited_as_xml() {
    for (game, name, row) in all() {
        // (The XML of a model or a collision goes back through the window that replaces it.)
        let shape = matches!(row.kind.category, Category::Model | Category::Fragment | Category::Collision);
        if !shape && row.exports.contains(&Format::Xml) && row.imports.contains(&Format::Xml) {
            assert_eq!(row.edit, Edit::Xml, "{} {name}", game.name());
        }
    }
}

#[test]
fn an_export_gets_the_converter_of_its_game() {
    use crate::batch::Conversions;
    let of = |key: &str, game, name: &str| Conversions::parse(key).expect("a format").for_file(game, name);
    let gta5 = Game::Gta5(Gta5Edition::Enhanced);
    assert_eq!(of("png", gta5, "core.ypt"), Some(Format::Png));
    assert_eq!(of("png", Game::Rdr2, "core.ypt"), None, "its textures are not read");
    assert_eq!((of("xml", Game::Gta4, "a.cut"), of("xml", gta5, "a.cut")), (None, Some(Format::Xml)));
    assert_eq!((of("xml", Game::Rdr2, "a.ydr"), of("xml", gta5, "a.ydr")), (Some(Format::Xml), None));
    // Every format of every row is asked for by the name the command line has for it.
    for (game, name, row) in all() {
        for format in row.exports {
            assert_eq!(of(format.key(), game, &name), Some(*format), "{} {name}", game.name());
        }
    }
}

#[test]
fn the_page_in_docs_is_up_to_date() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/formats.md");
    let page = std::fs::read_to_string(&file).expect("docs/formats.md").replace("\r\n", "\n");
    assert!(page == markdown(), "docs/formats.md is out of date: run `openrage formats --markdown > docs/formats.md`");
}

/// The formats that files of the same kind have in any game: each is offered, or there is a reason why not.
#[test]
fn a_format_that_is_not_offered_has_a_reason() {
    for (game, name, row) in all() {
        let of_kind = || TABLE.iter().filter(|r| r.kind.name == row.kind.name);
        // As the window offers them: pictures and sounds are replaced in the opened file.
        let offered: Vec<Format> =
            row.imports.iter().copied().filter(|f| !matches!(f, Format::Png | Format::Dds | Format::Wav)).collect();
        for imports in [&offered[..], &[]] {
            let missing = row.missing(imports);
            for m in &missing {
                assert!(REASONS.contains(&m.why), "{} {name}: no reason for {:?}", game.name(), m.format);
            }
            for format in Format::ALL {
                let exported = of_kind().any(|r| r.exports.contains(&format));
                let imported = of_kind().any(|r| r.imports.contains(&format));
                let gap = exported && !row.exports.contains(&format) || imported && !imports.contains(&format);
                let told = missing.iter().any(|m| m.format == format) || !row.limit.is_empty() && !row.can_change();
                assert!(!gap || told, "{} {name}: nothing says why there is no {format:?}", game.name());
            }
        }
    }
}

#[test]
fn no_file_is_told_that_a_format_is_for_its_own_game() {
    for (game, name, row) in all().into_iter().filter(|(game, ..)| *game == Game::Gta4 || is_gta5(*game)) {
        for m in row.missing(row.imports) {
            assert_ne!(m.why, "This format describes files of GTA IV and GTA V only.", "{} {name}", game.name());
        }
    }
    let sounds = of(Game::Gta4, "sfx/radio.x/solo_06").expect("a row").missing(&[]);
    let open = sounds.iter().find(|m| m.format == Format::OpenFormats).expect("not offered");
    assert_eq!(open.why, "This format describes sounds of GTA V only.");
}

#[test]
fn the_reason_fits_the_file() {
    let why = |game: Game, name: &str, imports: &[Format], format: Format| {
        let missing = of(game, name).expect("a row").missing(imports);
        missing
            .iter()
            .find(|m| m.format == format)
            .map(|m| (m.import_only, m.why.split_once('.').map_or(m.why, |w| w.0)))
    };
    use Format::{Dds, Gltf, Obj, OpenFormats, Wav, Xml};
    let gta5 = Game::Gta5(Gta5Edition::Legacy);
    let not_here = Some((false, "This format describes files of GTA IV and GTA V only"));
    assert_eq!(why(Game::Rdr2, "a.ytd", &[], OpenFormats), not_here);
    assert_eq!(why(Game::Gta4, "a.wdr", &[Gltf, Obj, OpenFormats], OpenFormats), None);
    assert_eq!(why(gta5, "a.ydr", &[Gltf, Obj, OpenFormats], OpenFormats), None);
    let opened = Some((true, "Open the file and replace the picture there"));
    let loose = Some((true, "This is only written into a file of an archive that is open in the list"));
    assert_eq!((why(gta5, "a.awc", &[], Wav), why(gta5, "a.ytd", &[], Dds)), (loose, opened));
    let order = "An import for GTA VI needs the vertices in the order of the file, which only OBJ keeps";
    assert_eq!(why(Game::Gta6, "a.#dr", &[Obj], Gltf), Some((true, order)));
    let kinds = |ext: &str| [Game::Gta4, Game::Rdr2].map(|game| super::of(game, ext).map(|r| r.kind.name));
    assert_eq!((kinds("a.sps")[0], kinds("a.bik")[0]), (kinds("a.sps")[1], kinds("a.bik")[1]));
    let shapes = "New shapes cannot be written into the collision dictionaries of this game";
    assert_eq!([Gltf, Obj].map(|f| why(gta5, "a.ybd", &[Xml], f)), [Some((true, shapes)); 2]);
    let back = "Collisions of this game are changed as XML, which keeps their bounds, materials and flags; the other formats \
                have only the triangles";
    assert_eq!([Gltf, Obj].map(|f| why(Game::Gta6, "a.#bn", &[Xml], f)), [Some((true, back)); 2]);
    let plain = "The file is text already: edit it, or extract it as it is";
    assert_eq!(why(Game::Gta4, "a.ide", &[], Xml), Some((false, plain)));
    assert_eq!(why(gta5, "a.ydr", &[], Obj).map(|w| w.0), Some(true), "a model outside an archive");
    // The limit says that the file is not read; there is nothing to add for each format.
    assert_eq!(of(Game::Rdr2, "a.ypm").expect("a row").missing(&[]), []);
}
