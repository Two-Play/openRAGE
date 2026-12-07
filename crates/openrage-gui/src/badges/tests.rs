use super::*;

fn color(hex: u32) -> Color {
    rgb(hex)
}

#[test]
fn rgb_splits_the_hex_value_into_channels() {
    let c = rgb(0xC7962C);
    assert_eq!((c.red(), c.green(), c.blue()), (0xC7, 0x96, 0x2C));
}

#[test]
fn the_extension_is_lowercase_and_after_the_last_dot() {
    assert_eq!(extension("Adder.YDR"), "ydr");
    assert_eq!(extension("a.b.c.Txt"), "txt");
    assert_eq!(extension("noextension"), "");
    assert_eq!(extension(""), "");
}

#[test]
fn a_gta_six_hash_extension_maps_to_its_gta_five_one() {
    assert_eq!(extension("adder.#dr"), "ydr");
    assert_eq!(extension("pack.#td"), "ytd");
}

#[test]
fn containers_get_their_own_icons_whatever_the_name() {
    assert_eq!(icon("x.ydr", ItemKind::Dir), ("folder", color(0xC7962C)));
    assert_eq!(icon("x.txt", ItemKind::Archive), ("archive", color(0xD9822B)));
    assert_eq!(icon("alpha", ItemKind::Texture), ("texture", color(0x9061D8)));
    assert_eq!(icon("0000abcd", ItemKind::Sound), ("audio", color(0xDB4F8A)));
}

#[test]
fn folders_the_games_use_for_one_kind_of_thing_get_their_own_icon() {
    let folder = |name| icon(name, ItemKind::Dir);
    assert_eq!(folder("Models"), ("folder-models", color(0xC7962C)));
    assert_eq!(folder("levels"), ("folder-maps", color(0xC7962C)));
    assert_eq!(folder("AUDIO").0, "folder-sounds");
    assert_eq!(folder("movies").0, "folder-movies");
    assert_eq!(folder("lang").0, "folder-text");
    assert_eq!(folder("data").0, "folder-data");
    assert_eq!(folder("config").0, "folder-config");
    assert_eq!(folder("textures").0, "folder-images");
    assert_eq!(folder("dlcpacks"), ("folder-update", color(0x3B82F6)));
    assert_eq!(folder("cache").0, "folder-temp");
    assert_eq!(folder("profiles").0, "folder-user");
    assert_eq!(folder("mods"), ("folder-mods", color(0x8B5CD6)));
    assert_eq!(folder("X64"), ("folder-x64", color(0x2F9A5E)));
    assert_eq!(folder("x64a").0, "folder");
    assert_eq!(folder("data.old").0, "folder", "only the whole name counts");
}

#[test]
fn every_icon_has_a_line_drawing_and_a_colourful_one() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../openrage-ui/ui/icons");
    let theme = std::fs::read_to_string(dir.join("../theme.slint")).expect("theme.slint");
    let mut names: Vec<&str> = SPECIAL_FOLDERS.iter().map(|&(_, icon)| icon).collect();
    names.extend(CORE_ICONS.iter().map(|&(_, icon, _)| icon));
    names.extend(["folder", "archive", "file"]);
    for name in names {
        assert!(dir.join(format!("{name}.svg")).is_file(), "line drawing of {name}");
        assert!(dir.join(format!("color/{name}.svg")).is_file(), "colourful {name}");
        if name != "file" {
            assert!(theme.contains(&format!("\"icons/{name}.svg\"")), "{name} in Icons.line");
            assert!(theme.contains(&format!("\"icons/color/{name}.svg\"")), "{name} in Icons.colour");
        }
    }
}

#[test]
fn pictures_fragments_and_other_types_have_icons_of_their_own() {
    assert_eq!(icon("logo.png", ItemKind::File), ("image", color(0x9061D8)));
    assert_eq!(icon("pack.ytd", ItemKind::Resource), ("texture", color(0x9061D8)));
    assert_eq!(icon("adder.yft", ItemKind::Resource), ("fragment", color(0x3B82F6)));
    assert_eq!(icon("adder.#ft", ItemKind::Resource), ("fragment", color(0x3B82F6)));
    assert_eq!(icon("tile.yhdat", ItemKind::File), ("terrain", color(0x2FA866)));
    assert_eq!(icon("handling.meta", ItemKind::File), ("xml", color(0x3B82F6)));
    assert_eq!(icon("list.csv", ItemKind::File), ("table", color(0x2FA866)));
    assert_eq!(icon("intro.bik", ItemKind::File), ("video", color(0xDB4F8A)));
    assert_eq!(icon("commandline.ini", ItemKind::File), ("settings", color(0x7C8592)));
}

#[test]
fn files_get_the_icon_of_their_extension() {
    assert_eq!(icon("adder.ydr", ItemKind::Resource), ("model", color(0x3B82F6)));
    assert_eq!(icon("adder.#dr", ItemKind::Resource), ("model", color(0x3B82F6)));
    assert_eq!(icon("readme.TXT", ItemKind::File), ("text", color(0x7C8592)));
    assert_eq!(icon("scene.ymap", ItemKind::File), ("map", color(0x2FA866)));
    assert_eq!(icon("main.ysc", ItemKind::Resource), ("script", color(0xE05252)));
    assert_eq!(icon("american.gxt2", ItemKind::File), ("lang", color(0x5B76DE)));
    assert_eq!(icon("pack.zip", ItemKind::File), ("package", color(0xD9822B)));
    assert_eq!(icon("sounds.awc", ItemKind::File), ("audio", color(0xDB4F8A)));
    assert_eq!(icon("walk.ycd", ItemKind::Resource), ("anim", color(0xDB4F8A)));
    assert_eq!(icon("hit.ybn", ItemKind::Resource), ("collision", color(0x14A08F)));
    assert_eq!(icon("fx.ypt", ItemKind::Resource), ("particles", color(0xE0679B)));
    assert_eq!(icon("nodes.ynd", ItemKind::Resource), ("path", color(0x14A08F)));
    assert_eq!(icon("meta.pso", ItemKind::File), ("data", color(0x2FA866)));
}

#[test]
fn an_unknown_file_gets_the_neutral_icon() {
    assert_eq!(icon("mystery.zzz", ItemKind::File), ("file", NEUTRAL));
    assert_eq!(icon("noextension", ItemKind::File), ("file", NEUTRAL));
}

#[test]
fn plugin_categories_map_to_icons_and_unknown_ones_to_the_file_icon() {
    assert_eq!(category_icon("texture"), ("texture", color(0x9061D8)));
    assert_eq!(category_icon("model"), ("model", color(0x3B82F6)));
    assert_eq!(category_icon("map"), ("map", color(0x2FA866)));
    assert_eq!(category_icon("data"), ("data", color(0x2FA866)));
    assert_eq!(category_icon("text"), ("text", color(0x7C8592)));
    assert_eq!(category_icon("lang"), ("lang", color(0x5B76DE)));
    assert_eq!(category_icon("audio"), ("audio", color(0xDB4F8A)));
    assert_eq!(category_icon("anim"), ("anim", color(0xDB4F8A)));
    assert_eq!(category_icon("script"), ("script", color(0xE05252)));
    assert_eq!(category_icon("package"), ("package", color(0xD9822B)));
    assert_eq!(category_icon("other"), ("file", NEUTRAL));
}

#[test]
fn known_names_are_looked_up_by_extension() {
    assert_eq!(known_name("ytd"), "Texture dictionary");
    assert_eq!(known_name("wtd"), "Texture dictionary");
    assert_eq!(known_name("gxt2"), "Text table");
    assert_eq!(known_name("orp"), "OpenRAGE plugin");
    assert_eq!(known_name("zzz"), "");
    assert_eq!(known_name(""), "");
}

#[test]
fn every_known_name_is_listed_once_in_lowercase() {
    let mut seen = std::collections::HashSet::new();
    for (ext, name, meaning) in KNOWN_NAMES {
        assert_eq!(*ext, ext.to_ascii_lowercase(), "{ext} is not lowercase");
        assert!(!name.is_empty(), "{ext} has no name");
        assert!(!meaning.is_empty(), "{ext} has no meaning");
        assert!(seen.insert(*ext), "{ext} is listed twice");
    }
}

#[test]
fn the_type_column_names_containers_by_kind() {
    assert_eq!(type_name("x.ydr", ItemKind::Dir), "Folder");
    assert_eq!(type_name("common.rpf", ItemKind::Archive), "Archive");
    assert_eq!(type_name("alpha", ItemKind::Texture), "Texture");
    assert_eq!(type_name("0000abcd", ItemKind::Sound), "Sound");
}

#[test]
fn the_type_column_names_known_extensions() {
    assert_eq!(type_name("adder.ydr", ItemKind::Resource), "Drawable");
    assert_eq!(type_name("adder.#dr", ItemKind::Resource), "Drawable");
    assert_eq!(type_name("ADDER.YFT", ItemKind::Resource), "Fragment");
    assert_eq!(type_name("a.xml", ItemKind::File), "XML");
}

#[test]
fn the_type_column_falls_back_to_the_uppercase_extension() {
    assert_eq!(type_name("mystery.zzz", ItemKind::File), "ZZZ file");
    assert_eq!(type_name("mystery.Abc", ItemKind::File), "ABC file");
    assert_eq!(type_name("noextension", ItemKind::File), "File");
    assert_eq!(type_name("trailing.", ItemKind::File), "File");
}

#[test]
fn the_type_column_keeps_the_hash_in_an_unknown_gta_six_extension() {
    assert_eq!(type_name("thing.#zz", ItemKind::File), "#ZZ file");
}

#[test]
fn only_the_types_openrage_itself_knows_are_known() {
    assert!(is_known("adder.ydr"));
    assert!(is_known("pack.#td"));
    assert!(is_known("data.bik"));
    assert!(is_known("ui.gfx"));
    assert!(is_known("a.rar"));
    assert!(!is_known("mystery.zzz"));
    assert!(!is_known("noextension"));
}
