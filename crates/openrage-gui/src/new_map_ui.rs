//! New map… and New object types…: an empty `.ymap` or `.ytyp` in the open folder or archive, to be edited as XML.

use openrage_app::new_map;

use crate::*;

/// Asks for the name of an empty file with this `extension` in the open folder.
pub(crate) fn ask(ui: &AppWindow, extension: &'static str) {
    let Some(dir) = with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone())) else { return };
    let title = if extension == "ymap" { "Name of the new map" } else { "Name of the new object types" };
    archive_ops::open_prompt(
        ui,
        archive_ops::Prompt::NewMap { dir, extension },
        &text(title),
        &format!("new.{extension}"),
    );
}

/// Creates the file `name` (`extension` is added if missing) in the open folder `dir`, then shows it selected.
pub(crate) fn create(ui: &AppWindow, dir: &str, name: &str, extension: &str) {
    if !ui.get_edit_mode() {
        return ui.set_status(told("Unlock editing first.").into());
    }
    // The name may be typed after another task started.
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let has_extension = openrage_app::formats::extension(name) == extension;
    let name = if has_extension { name.to_owned() } else { format!("{name}.{extension}") };
    let Some((game, keys)) = with_app(|a| Some((a.game_dir.clone()?, a.keys.clone()))) else { return };
    let vpath = browser::join(dir, &name);
    let description = format!("Created {name}");
    let bytes = match new_map::empty(&game, &vpath, keys) {
        Ok(bytes) => bytes,
        Err(e) => return show_error(ui, format!("{e:#}")),
    };
    if install::split(&game, &vpath).is_some() {
        let ops = vec![(vpath, archive_ops::OpTarget::Op(Op::Set(bytes)))];
        return archive_ops::run_archive_ops(ui, ops, description, Some(name));
    }
    match install::put_loose(&game, &vpath, &bytes, &description) {
        Ok(path) => {
            new_archive_ui::show_in_list(ui, &vpath);
            ui.set_status(text_with("Created {}", &path.display().to_string()).into());
        }
        Err(e) => show_error(ui, format!("{e:#}")),
    }
}

#[cfg(test)]
mod tests;
