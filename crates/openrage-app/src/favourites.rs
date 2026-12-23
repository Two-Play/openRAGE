//! Favourites: places of a game the user saved to open them again with a click (the settings' `favourite`
//! lines). A place is a path as the address bar shows it, so it may lie inside nested archives; it can name a
//! file there, which is selected when the place opens. OpenIV's `Favorites.xml` can be imported.

use std::path::{Path, PathBuf};

/// A saved place.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Favourite {
    /// The game folder it belongs to.
    pub game: PathBuf,
    /// The group it is listed under ("" for none).
    pub group: String,
    pub name: String,
    /// The place, e.g. `x64e.rpf/levels/gta5/vehicles.rpf`.
    pub path: String,
    /// The file to select there ("" for none).
    pub file: String,
}

impl Favourite {
    /// Reads a `favourite` line of the settings: game, group, name, path and file, separated by tabs. The
    /// path is empty for the game folder itself, the file mostly (the settings drop tabs at the end of a line).
    pub fn parse(value: &str) -> Option<Self> {
        let mut parts = value.splitn(5, '\t');
        let game = PathBuf::from(parts.next()?);
        let group = parts.next()?.trim().to_owned();
        let name = parts.next()?.trim().to_owned();
        let path = parts.next().unwrap_or("").trim().to_owned();
        let file = parts.next().unwrap_or("").trim().to_owned();
        (!name.is_empty()).then_some(Self { game, group, name, path, file })
    }

    /// Whether both are one place of one game, as [`add`] and the merge of the settings tell them apart; the
    /// name and the group may differ.
    pub fn same_place(&self, other: &Self) -> bool {
        self.game == other.game
            && self.path.eq_ignore_ascii_case(&other.path)
            && self.file.eq_ignore_ascii_case(&other.file)
    }

    /// The value of its line in the settings.
    pub fn to_value(&self) -> String {
        let (group, name) = (clean(&self.group), clean(&self.name));
        format!("{}\t{group}\t{name}\t{}\t{}", self.game.display(), clean(&self.path), clean(&self.file))
            .trim_end_matches('\t')
            .to_owned()
    }
}

/// A name or group as it can stand in a line of the settings: on one line, without tabs.
pub fn clean(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ").trim().to_owned()
}

/// How the folders of a nested group are joined, outermost first: `Cars / Sports`.
pub const FOLDER_SEPARATOR: &str = " / ";

/// A group as it is kept: its folders cleaned and joined with `FOLDER_SEPARATOR`; `/` separates them when typed.
pub fn clean_group(group: &str) -> String {
    folders(&clean(group)).join(FOLDER_SEPARATOR)
}

/// The folders of a group, outermost first (none for the top).
pub fn folders(group: &str) -> Vec<&str> {
    group.split('/').map(str::trim).filter(|f| !f.is_empty()).collect()
}

/// The name a place gets when it is saved: its last part, or the game's name for the game folder itself.
pub fn default_name(path: &str, game: &str) -> String {
    match path.trim_end_matches('/').rsplit('/').next() {
        Some(last) if !last.is_empty() => last.to_owned(),
        _ => game.to_owned(),
    }
}

/// The favourites of `game` as positions in `all`, in the order they are listed.
pub fn of_game(all: &[Favourite], game: &Path) -> Vec<usize> {
    all.iter().enumerate().filter(|(_, f)| f.game == game).map(|(i, _)| i).collect()
}

/// A place to save: where it is, the file to select there, and the group and name it gets ("" for the name:
/// the file's, or the place's last part).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Place {
    pub group: String,
    pub name: String,
    pub path: String,
    pub file: String,
}

impl Place {
    /// A folder or an archive.
    pub fn at(path: &str) -> Self {
        Self { path: path.to_owned(), ..Self::default() }
    }

    /// A file in a folder or an archive.
    pub fn file(path: &str, file: &str) -> Self {
        Self { path: path.to_owned(), file: file.to_owned(), ..Self::default() }
    }
}

/// Saves a place as a favourite of `game`. `false` if that place is saved already.
pub fn add(all: &mut Vec<Favourite>, game: &Path, place: Place, game_name: &str) -> bool {
    let path = place.path.trim_matches('/');
    let same = |f: &Favourite| f.path.eq_ignore_ascii_case(path) && f.file.eq_ignore_ascii_case(&place.file);
    if all.iter().any(|f| f.game == game && same(f)) {
        return false;
    }
    let name = match (place.name.is_empty(), place.file.is_empty()) {
        (false, _) => place.name,
        (true, false) => place.file.clone(),
        (true, true) => default_name(path, game_name),
    };
    all.push(Favourite { game: game.to_path_buf(), group: place.group, name, path: path.to_owned(), file: place.file });
    true
}

/// Whether `group` is `folder` or a folder inside it.
pub fn in_folder(group: &str, folder: &str) -> bool {
    group == folder || group.strip_prefix(folder).is_some_and(|rest| rest.starts_with(FOLDER_SEPARATOR))
}

/// Gives folder `from` of `game`, with the folders in it, the path `to` (typed: cleaned first): renames it, moves
/// it into another folder, or merges it with one that is there already; "" moves what is in it to the top.
/// `false` if nothing changed or it would go into itself.
pub fn move_folder(all: &mut [Favourite], game: &Path, from: &str, to: &str) -> bool {
    let to = clean_group(to);
    if from.is_empty() || to == from || in_folder(&to, from) {
        return false;
    }
    let mut changed = false;
    for f in all.iter_mut().filter(|f| f.game == game && in_folder(&f.group, from)) {
        let rest = &f.group[from.len()..];
        f.group =
            if to.is_empty() { rest.trim_start_matches(FOLDER_SEPARATOR).to_owned() } else { format!("{to}{rest}") };
        changed = true;
    }
    changed
}

/// Removes folder `folder` of `game` with everything in it; how many favourites went.
pub fn remove_folder(all: &mut Vec<Favourite>, game: &Path, folder: &str) -> usize {
    let before = all.len();
    all.retain(|f| f.game != game || folder.is_empty() || !in_folder(&f.group, folder));
    before - all.len()
}

/// The folder that holds `folder` ("" for the top).
pub fn parent_folder(folder: &str) -> String {
    let parts = folders(folder);
    parts[..parts.len().saturating_sub(1)].join(FOLDER_SEPARATOR)
}

/// Moves the game's favourite number `index` one place up (`delta` -1) or down (1) among those of its folder.
/// Its new number, `None` at either end of the folder.
pub fn shift(all: &mut [Favourite], game: &Path, index: usize, delta: i32) -> Option<usize> {
    let own = of_game(all, game);
    let &from = own.get(index)?;
    let same = |n: &usize| all[own[*n]].group == all[from].group;
    let target = if delta < 0 { (0..index).rev().find(same) } else { (index + 1..own.len()).find(same) }?;
    all.swap(from, own[target]);
    Some(target)
}

/// The parts of a Windows or Unix path.
fn parts(path: &str) -> Vec<&str> {
    path.split(['\\', '/']).filter(|p| !p.is_empty()).collect()
}

/// How many leading parts all of `paths` share: the game folder OpenIV had open, if they tell it.
fn shared_parts(paths: &[Vec<&str>]) -> usize {
    let Some(first) = paths.first() else { return 0 };
    let shared = |n: usize| paths.iter().all(|p| p.len() > n && p[n].eq_ignore_ascii_case(first[n]));
    (0..first.len()).take_while(|&n| shared(n)).count()
}

/// A path on the disk OpenIV saved, as a path inside the game: the longest end of it that `exists` in the
/// open game, or else what follows the first `shared` parts.
fn inside_game(disk: &[&str], shared: usize, exists: &impl Fn(&str) -> bool) -> String {
    (0..disk.len())
        .map(|from| disk[from..].join("/"))
        .find(|rest| exists(rest))
        .unwrap_or_else(|| disk[shared.min(disk.len())..].join("/"))
}

/// One `<item>` of OpenIV's favourites: its name, the folders it is in, and its `<archive>`, `<locationItem>`
/// and `<filter>`.
struct OpenIvItem<'a> {
    group: String,
    name: &'a str,
    archive: &'a str,
    location: &'a str,
    filter: &'a str,
}

fn child_text<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> &'a str {
    node.children().find(|c| c.has_tag_name(name)).and_then(|c| c.text()).unwrap_or("").trim()
}

fn openiv_items<'a>(node: roxmltree::Node<'a, '_>, group: &str, out: &mut Vec<OpenIvItem<'a>>) {
    for child in node.children().filter(roxmltree::Node::is_element) {
        let name = child.attribute("name").unwrap_or("").trim();
        if child.has_tag_name("folder") {
            let inner = if group.is_empty() { name.to_owned() } else { format!("{group} / {name}") };
            openiv_items(child, &inner, out);
        } else if child.has_tag_name("item") {
            out.push(OpenIvItem {
                group: group.to_owned(),
                name,
                archive: child_text(child, "archive"),
                location: child_text(child, "locationItem"),
                filter: child_text(child, "filter"),
            });
        }
    }
}

/// Reads OpenIV's `Favorites.xml`. Its folders become groups (nested ones joined with " / "). An item names
/// an archive on the disk, archives nested in it after `|`, a folder in there and the file to select;
/// `exists` tells whether a path is in the open game, to find where the game folder ends in the disk path.
pub fn import_openiv(xml: &str, exists: impl Fn(&str) -> bool) -> Result<Vec<Place>, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("not a favourites file: {e}"))?;
    if !doc.root_element().has_tag_name("favorites") {
        return Err("not a favourites file of OpenIV".to_owned());
    }
    let mut items = Vec::new();
    openiv_items(doc.root_element(), "", &mut items);
    let disks: Vec<Vec<&str>> = items.iter().map(|i| parts(i.archive.split('|').next().unwrap_or(""))).collect();
    let shared = shared_parts(&disks);
    let places = items.iter().zip(&disks).map(|(item, disk)| {
        let mut path = vec![inside_game(disk, shared, &exists)];
        path.extend(item.archive.split('|').skip(1).map(|nested| parts(nested).join("/")));
        path.push(parts(item.location).join("/"));
        path.retain(|p| !p.is_empty());
        Place {
            group: item.group.clone(),
            name: item.name.to_owned(),
            path: path.join("/"),
            file: item.filter.to_owned(),
        }
    });
    Ok(places.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fav(game: &str, group: &str, name: &str, path: &str) -> Favourite {
        Favourite { game: game.into(), group: group.into(), name: name.into(), path: path.into(), file: String::new() }
    }

    #[test]
    fn a_favourite_is_written_as_a_line_and_read_back() {
        let f = fav("/g/GTA V", "Cars", "Vehicles", "x64e.rpf/levels/gta5/vehicles.rpf");
        assert_eq!(f.to_value(), "/g/GTA V\tCars\tVehicles\tx64e.rpf/levels/gta5/vehicles.rpf");
        assert_eq!(Favourite::parse(&f.to_value()), Some(f));
        let root = fav("/g", "", "GTA V", "");
        assert_eq!(root.to_value(), "/g\t\tGTA V");
        assert_eq!(Favourite::parse(&root.to_value()), Some(root), "no group, and the game folder itself");
        let file = Favourite { file: "adder.yft".into(), ..fav("/g", "", "adder.yft", "") };
        assert_eq!(file.to_value(), "/g\t\tadder.yft\t\tadder.yft");
        assert_eq!(Favourite::parse(&file.to_value()), Some(file), "a file in the game folder");
    }

    #[test]
    fn lines_with_missing_parts_or_no_name_are_dropped() {
        assert_eq!(Favourite::parse("/g\tgroup"), None);
        assert_eq!(Favourite::parse("/g\tgroup\t \tpath"), None);
        assert_eq!(Favourite::parse("/g\t\tGTA V"), Some(fav("/g", "", "GTA V", "")), "the game folder");
        assert_eq!(Favourite::parse(""), None);
    }

    #[test]
    fn tabs_and_line_breaks_in_a_name_become_spaces() {
        let f = fav("/g", "a\tb", " new\nname ", "p");
        assert_eq!(f.to_value(), "/g\ta b\tnew name\tp");
        assert_eq!(clean("  x  "), "x");
    }

    #[test]
    fn a_place_is_named_after_its_last_part() {
        assert_eq!(default_name("x64e.rpf/levels/gta5/vehicles.rpf", "GTA V"), "vehicles.rpf");
        assert_eq!(default_name("update/", "GTA V"), "update");
        assert_eq!(default_name("", "GTA V"), "GTA V");
    }

    #[test]
    fn a_place_is_saved_once_per_game() {
        let mut all = Vec::new();
        let (five, four) = (Path::new("/g/five"), Path::new("/g/four"));
        assert!(add(&mut all, five, Place::at("common.rpf/data/"), "GTA V"));
        assert!(!add(&mut all, five, Place::at("COMMON.RPF/data"), "GTA V"), "the same place in other letters");
        assert!(add(&mut all, four, Place::at("common.rpf/data"), "GTA IV"));
        assert!(add(&mut all, five, Place::at(""), "GTA V"));
        assert_eq!(all[0], fav("/g/five", "", "data", "common.rpf/data"));
        assert_eq!(all[2].name, "GTA V");
        assert_eq!(of_game(&all, five), [0, 2]);
        assert_eq!(of_game(&all, four), [1]);
        assert!(of_game(&all, Path::new("/g/other")).is_empty());
    }

    #[test]
    fn a_file_in_a_place_is_a_favourite_of_its_own_named_after_the_file() {
        let mut all = Vec::new();
        let game = Path::new("/g");
        assert!(add(&mut all, game, Place::file("common.rpf/data", "handling.meta"), "GTA V"));
        assert!(add(&mut all, game, Place::at("common.rpf/data"), "GTA V"), "the folder itself is another one");
        assert!(!add(&mut all, game, Place::file("common.rpf/data", "HANDLING.meta"), "GTA V"));
        let named = Place { name: "My cars".into(), group: "Cars".into(), ..Place::file("x", "y.yft") };
        assert!(add(&mut all, game, named, "GTA V"));
        let got: Vec<(&str, &str, &str)> =
            all.iter().map(|f| (f.name.as_str(), f.group.as_str(), f.file.as_str())).collect();
        assert_eq!(got, [("handling.meta", "", "handling.meta"), ("data", "", ""), ("My cars", "Cars", "y.yft")]);
    }

    const OPENIV: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<favorites>
  <folder name="test">
    <item name="zentorno_hi.yft in vehicles.rpf">
      <archive>Z:\update\x64\dlcpacks\patchday2ng\dlc.rpf|x64\levels\gta5\vehicles.rpf</archive>
      <locationItem/>
      <filter>zentorno_hi.yft</filter>
    </item>
  </folder>
  <folder name="dir2">
    <folder name="di3">
      <item name="chinese.txt in errorcodes">
        <archive>Z:\</archive>
        <locationItem>x64\data\errorcodes</locationItem>
        <filter>chinese.txt</filter>
      </item>
    </folder>
  </folder>
  <item name="d3dcompiler_46.dll in GTA V">
    <archive>Z:\</archive>
    <locationItem/>
    <filter>d3dcompiler_46.dll</filter>
  </item>
</favorites>"#;

    fn place(group: &str, name: &str, path: &str, file: &str) -> Place {
        Place { group: group.into(), name: name.into(), path: path.into(), file: file.into() }
    }

    #[test]
    fn the_favourites_of_openiv_become_places_with_their_folders_as_groups() {
        let in_game = |path: &str| path == "update/x64/dlcpacks/patchday2ng/dlc.rpf";
        let places = import_openiv(OPENIV, in_game).expect("favourites");
        assert_eq!(
            places,
            [
                place(
                    "test",
                    "zentorno_hi.yft in vehicles.rpf",
                    "update/x64/dlcpacks/patchday2ng/dlc.rpf/x64/levels/gta5/vehicles.rpf",
                    "zentorno_hi.yft"
                ),
                place("dir2 / di3", "chinese.txt in errorcodes", "x64/data/errorcodes", "chinese.txt"),
                place("", "d3dcompiler_46.dll in GTA V", "", "d3dcompiler_46.dll"),
            ]
        );
    }

    #[test]
    fn the_game_folder_of_openiv_is_found_from_the_paths_when_the_files_are_not_here() {
        let places = import_openiv(OPENIV, |_| false).expect("favourites");
        assert_eq!(places[0].path, "update/x64/dlcpacks/patchday2ng/dlc.rpf/x64/levels/gta5/vehicles.rpf");
        let deep = r#"<favorites><item name="a"><archive>D:\Games\GTA V\x64n.rpf|levels</archive></item>
            <item name="b"><archive>D:\Games\GTA V\</archive><locationItem>x64</locationItem></item></favorites>"#;
        let places = import_openiv(deep, |_| false).expect("favourites");
        assert_eq!((places[0].path.as_str(), places[1].path.as_str()), ("x64n.rpf/levels", "x64"));
        assert_eq!(places[0].file, "", "no filter");
    }

    #[test]
    fn something_that_is_no_favourites_file_is_an_error() {
        assert!(import_openiv("<favorites", |_| false).unwrap_err().starts_with("not a favourites file: "));
        assert_eq!(import_openiv("<other/>", |_| false).unwrap_err(), "not a favourites file of OpenIV");
        assert_eq!(import_openiv("<favorites/>", |_| false), Ok(Vec::new()));
    }

    #[test]
    fn moving_a_favourite_swaps_it_with_its_neighbour_of_the_same_game_and_folder() {
        let mut all = vec![fav("/a", "", "one", "1"), fav("/b", "", "other", "x"), fav("/a", "", "two", "2")];
        assert_eq!(parts("C:\\a/b\\"), ["C:", "a", "b"]);
        let game = Path::new("/a");
        assert_eq!(shift(&mut all, game, 0, 1), Some(1));
        assert_eq!((all[0].name.as_str(), all[1].name.as_str(), all[2].name.as_str()), ("two", "other", "one"));
        assert_eq!(shift(&mut all, game, 1, -1), Some(0));
        assert_eq!(all[0].name, "one");
        assert_eq!(shift(&mut all, game, 0, -1), None, "already the first");
        assert_eq!(shift(&mut all, game, 1, 1), None, "already the last");
        assert_eq!(shift(&mut all, game, 5, 1), None, "no such favourite");

        let mut all = vec![fav("/a", "Cars", "c1", "1"), fav("/a", "", "top", "2"), fav("/a", "Cars", "c2", "3")];
        assert_eq!(shift(&mut all, game, 0, 1), Some(2), "over the one of another folder");
        assert_eq!((all[0].name.as_str(), all[1].name.as_str(), all[2].name.as_str()), ("c2", "top", "c1"));
        assert_eq!(shift(&mut all, game, 1, 1), None, "the only one at the top");
    }

    #[test]
    fn nested_folders_are_kept_joined_with_a_slash() {
        assert_eq!(clean_group(" Cars/ Sports /\tFast "), "Cars / Sports / Fast");
        assert_eq!(clean_group("Cars / Sports"), "Cars / Sports");
        assert_eq!(clean_group(" / "), "");
        assert_eq!(folders("Cars / Sports"), ["Cars", "Sports"]);
        assert!(folders("").is_empty());
    }

    #[test]
    fn a_folder_is_renamed_moved_and_removed_with_what_is_in_it() {
        let game = Path::new("/a");
        let mut all = vec![
            fav("/a", "Cars", "c", "1"),
            fav("/a", "Cars / Sports", "s", "2"),
            fav("/a", "Carsten", "other", "3"),
            fav("/b", "Cars", "elsewhere", "4"),
            fav("/a", "", "top", "5"),
        ];
        let groups = |all: &[Favourite]| all.iter().map(|f| f.group.clone()).collect::<Vec<_>>();
        assert!(move_folder(&mut all, game, "Cars", "Autos"));
        assert_eq!(groups(&all), ["Autos", "Autos / Sports", "Carsten", "Cars", ""], "only that folder of that game");
        assert!(move_folder(&mut all, game, "Autos / Sports", "Fast/Sports"));
        assert_eq!(groups(&all)[1], "Fast / Sports");
        assert!(!move_folder(&mut all, game, "Fast", "Fast / Sports / Inner"), "not into itself");
        assert!(!move_folder(&mut all, game, "Autos", "Autos"));
        assert!(!move_folder(&mut all, game, "", "Somewhere"), "the top is no folder");
        assert!(move_folder(&mut all, game, "Fast", ""));
        assert_eq!(groups(&all)[1], "Sports", "what was in it moves to the top");

        assert_eq!(remove_folder(&mut all, game, "Autos"), 1);
        assert_eq!(remove_folder(&mut all, game, "Cars"), 0, "the other game's");
        assert_eq!(remove_folder(&mut all, game, ""), 0);
        assert_eq!(groups(&all), ["Sports", "Carsten", "Cars", ""]);
        assert_eq!(
            (parent_folder("A / B / C"), parent_folder("A"), parent_folder("")),
            ("A / B".into(), "".into(), "".into())
        );
        assert!(in_folder("A / B", "A") && in_folder("A", "A") && !in_folder("AB", "A"));
    }
}
