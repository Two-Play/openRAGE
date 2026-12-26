//! Replace… on a GTA IV sound file (a bank or a streamed sound): WAV files are converted into it, instead of taking
//! its place as they are, which the game could not play.

use openrage_app::audio::replace::is_wav;
use openrage_app::gta4::sounds::{self, NewSounds};
use rage_formats::ivaud::SoundFile;

use crate::*;

/// Whether the entry at `vpath` is a GTA IV sound file. They have no extension to tell them by.
fn is_sound_file(ui: &AppWindow, vpath: &str) -> bool {
    game_label() == "GTA IV" && read_file(ui, vpath).is_ok_and(|d| SoundFile::parse(&d).is_ok())
}

/// Asks for the files that replace the sounds of the entry; `false` if it is no GTA IV sound file.
pub(crate) fn replace(ui: &AppWindow, vpath: &str, name: &str) -> bool {
    if !is_sound_file(ui, vpath) {
        return false;
    }
    let (weak, vpath, name) = (ui.as_weak(), vpath.to_owned(), name.to_owned());
    std::thread::spawn(move || {
        // All files: a sound file exported before can be put back as it is.
        let title = format!("Replace sounds of {name} (WAV files named after its sounds)");
        let Some(files) = rfd::FileDialog::new().set_title(title).pick_files() else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| replace_with(&ui, vpath, name, files));
    });
    true
}

/// Converts the WAV files into the sound file and writes it, or puts the one other file in its place.
fn replace_with(ui: &AppWindow, vpath: String, name: String, files: Vec<PathBuf>) {
    // Also before the read: the file may be half rewritten.
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    match read_file(ui, &vpath).and_then(|original| converted(&name, &original, &files)) {
        Ok((data, description)) => {
            run_archive_ops(ui, vec![(vpath, OpTarget::Op(Op::Set(data)))], description, Some(name))
        }
        Err(e) => show_error(ui, format!("Cannot replace sounds of {name}: {e:#}")),
    }
}

/// The new content of the sound file `name` and what the change is called.
fn converted(name: &str, original: &[u8], files: &[PathBuf]) -> anyhow::Result<(Vec<u8>, String)> {
    let mut read = Vec::with_capacity(files.len());
    for path in files {
        let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let data = std::fs::read(path).map_err(|e| anyhow::anyhow!("cannot read {file}: {e}"))?;
        read.push((file, data));
    }
    if let [(file, data)] = read.as_slice()
        && !is_wav(file)
    {
        anyhow::ensure!(SoundFile::parse(data).is_ok(), "{file} is neither a WAV file nor a GTA IV sound file");
        return Ok((data.clone(), format!("Replaced {name}")));
    }
    if let Some((file, _)) = read.iter().find(|(f, _)| !is_wav(f)) {
        anyhow::bail!("{file} is not a WAV file");
    }
    let new = sounds::replace(name, original, &read)?;
    let description = describe(name, &new);
    Ok((new.data, description))
}

/// What changed, and what to know about it, for the status line and the history.
fn describe(name: &str, new: &NewSounds) -> String {
    let changes = match new.changes.as_slice() {
        [one] => one.clone(),
        many => format!("{} sounds", many.len()),
    };
    let notes: String = new.notes.iter().map(|n| format!(" — {n}")).collect();
    format!("New audio for {name}: {changes}{notes}")
}

#[cfg(test)]
mod tests;
