//! The steps of changing a texture of the open dictionary: what is open, the change the user picks, and the
//! window after the dictionary was written.

use super::TextureAction;
use crate::*;
use openrage_app::textures::{ImportOptions, ImportSize};
use rage_formats::texture::encode::Codec;
use rage_formats::ytd_write::{Edit, EditResult};

/// Whether the open texture list can only be viewed (particle dictionaries).
pub(super) fn read_only_textures() -> bool {
    with_app(|a| matches!(a.listing.as_ref().map(|l| &l.location), Some(Location::Textures { read_only: true, .. })))
}

/// The open dictionary: the game folder, the keys, its path and the name of the selected texture.
pub(super) type OpenDictionary = (PathBuf, Option<Arc<GtaVKeys>>, String, Option<String>);

/// The dictionary on show, if a texture list of a game is open.
pub(super) fn open_dictionary() -> Option<OpenDictionary> {
    with_app(|a| {
        let l = a.listing.as_ref()?;
        if !matches!(l.location, Location::Textures { .. }) {
            return None;
        }
        let selected = a.selected.map(|s| l.items[s].name.clone());
        Some((a.game_dir.clone()?, a.keys.clone(), l.vpath.clone(), selected))
    })
}

/// How pictures are to be stored, from the two lists of the texture bar.
pub(super) fn import_options(ui: &AppWindow) -> ImportOptions {
    options_for(ui.get_texture_import_format(), ui.get_texture_import_size())
}

pub(crate) fn options_for(format: i32, size: i32) -> ImportOptions {
    const CODECS: [Codec; 7] = [Codec::Auto, Codec::Bc1, Codec::Bc3, Codec::Bc4, Codec::Bc5, Codec::Bc7, Codec::Rgba8];
    let square = |side: u32| Some(ImportSize::Pixels(side, side));
    let size = match size {
        1 => Some(ImportSize::Same),
        2 => square(128),
        3 => square(256),
        4 => square(512),
        5 => square(1024),
        6 => square(2048),
        _ => None,
    };
    let codec = usize::try_from(format - 1).ok().and_then(|i| CODECS.get(i).copied());
    ImportOptions { codec, size, ..Default::default() }
}

/// What the user wants changed, before anything is converted or written.
pub(super) enum Picked {
    Remove(String),
    /// A picture or DDS file that becomes the texture `name`.
    File {
        name: String,
        file: PathBuf,
    },
}

/// Removal of the selected texture, or a picture or DDS file the user picks; `None` when the pick is cancelled.
pub(super) fn pick(action: TextureAction, (_, _, _, selected): &OpenDictionary) -> Option<Picked> {
    if action == TextureAction::Remove {
        return Some(Picked::Remove(selected.clone().unwrap_or_default()));
    }
    let title = if action == TextureAction::Replace { "Replace texture" } else { "Add texture" };
    let file = rfd::FileDialog::new()
        .set_title(title)
        .add_filter("Pictures and DDS textures", &["png", "jpg", "jpeg", "tga", "bmp", "webp", "dds"])
        .add_filter("DDS texture", &["dds"])
        .pick_file()?;
    let name = match action {
        TextureAction::Replace => selected.clone().unwrap_or_default(),
        _ => file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
    };
    Some(Picked::File { name, file })
}

/// Makes the change and writes the dictionary, in the background.
pub(super) fn write(ui: &AppWindow, (game_dir, keys, ytd, _): OpenDictionary, picked: Picked, options: ImportOptions) {
    // Another task may have started while the file dialog was open.
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let writing = format!("Writing the changed dictionary into the {} folder…", write_folder());
    // A large picture takes a while to encode: say so before it starts.
    let status = match picked {
        Picked::File { .. } => "Converting the picture…".into(),
        Picked::Remove(_) => writing.clone(),
    };
    set_busy(ui, true, status);
    let owner = browser::texture_owner(&ytd).to_owned();
    copy_notice::show(ui, copy_notice::first_copies(&game_dir, [owner.as_str()], install::Dest::chosen(&game_dir)));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let edit = match picked {
            Picked::Remove(name) => Ok(Edit::Remove(name)),
            Picked::File { name, file } => edit_from_file(&game_dir, keys.clone(), &owner, &name, &file, &options),
        };
        let edit = match edit {
            Ok(edit) => edit,
            Err(e) => {
                let msg = format!("{e:#}");
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    set_busy(&ui, false, String::new());
                    ui.set_status(msg.into());
                });
                return;
            }
        };
        let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(writing.into()));
        let started = Instant::now();
        let result = openrage_app::textures::edit_textures(&game_dir, keys, &owner, &[edit]);
        let _ = weak.upgrade_in_event_loop(move |ui| show_written(&ui, &result, started, &ytd));
    });
}

/// The edit that puts `file` into the dictionary at `ytd` as `name`.
pub(super) fn edit_from_file(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    ytd: &str,
    name: &str,
    file: &Path,
    options: &ImportOptions,
) -> anyhow::Result<Edit> {
    let existing = openrage_app::textures::existing_texture(game_dir, keys, ytd, name);
    if openrage_app::gta6::install::is_gta6(game_dir) {
        let texture = openrage_app::gta6::dictionary::texture_from_file(existing.as_ref(), name, file, options)?;
        return Ok(Edit::Set(texture));
    }
    Ok(Edit::Set(openrage_app::textures::texture_from_file(name, file, options, existing.as_ref())?))
}

/// The status line after writing the dictionary.
pub(crate) fn written_message(result: &anyhow::Result<(EditResult, PathBuf)>, started: Instant) -> String {
    match result {
        Ok((r, path)) if r.replaced + r.added + r.removed > 1 => format!(
            "{} replaced, {} added, {} removed — written to {} in {:.1}s",
            r.replaced,
            r.added,
            r.removed,
            path.display(),
            started.elapsed().as_secs_f32()
        ),
        Ok((r, path)) => format!(
            "{} — written to {} in {:.1}s",
            if r.in_place { "Texture replaced in place" } else { "Dictionary rebuilt" },
            path.display(),
            started.elapsed().as_secs_f32()
        ),
        Err(e) => format!("Could not change the dictionary: {e:#}"),
    }
}

/// Ends the busy state and, when the dictionary was written, shows the game with its mods at the dictionary.
pub(super) fn show_written(
    ui: &AppWindow,
    result: &anyhow::Result<(EditResult, PathBuf)>,
    started: Instant,
    ytd: &str,
) {
    let mut msg = written_message(result, started);
    set_busy(ui, false, String::new());
    if result.is_ok() {
        // The change lives in the mods folder: show the game as it sees itself.
        with_app(|a| a.overlay = true);
        ui.set_mods_available(true);
        ui.set_mods_overlay(true);
        rebuild_tree(ui);
        // At once: a list that is shown later clears the message below.
        navigate_nearest(ui, ytd);
        refresh_undo(ui);
        msg = noted(msg);
    }
    ui.set_status(msg.into());
}
