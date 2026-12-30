//! Replace… on a GTA IV sound file (a bank or a streamed sound): WAV files are converted into it, instead of taking
//! its place as they are, which the game could not play.

use openrage_app::audio::replace::is_wav;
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

/// Shows the dialog for the WAV files as new sounds, or puts the one other file in the place of the sound file.
fn replace_with(ui: &AppWindow, vpath: String, name: String, files: Vec<PathBuf>) {
    // Also before the read: the file may be half rewritten.
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    match other_file(&files) {
        Ok(None) => audio_replace_ui::offer_entry(ui, &vpath, &name, audio_replace_ui::Source::Wavs(files)),
        Ok(Some(data)) => {
            let ops = vec![(vpath, OpTarget::Op(Op::Set(data)))];
            run_archive_ops(ui, ops, format!("Replaced {name}"), Some(name))
        }
        Err(e) => show_error(ui, format!("Cannot replace sounds of {name}: {e:#}")),
    }
}

/// The one file that takes the place of a sound file as it is; `None` if all are WAV files.
fn other_file(files: &[PathBuf]) -> anyhow::Result<Option<Vec<u8>>> {
    let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let Some(other) = files.iter().find(|f| !is_wav(&name(f))) else { return Ok(None) };
    let file = name(other);
    anyhow::ensure!(files.len() == 1, "{file} is not a WAV file");
    let data = std::fs::read(other).map_err(|e| anyhow::anyhow!("cannot read {file}: {e}"))?;
    anyhow::ensure!(SoundFile::parse(&data).is_ok(), "{file} is neither a WAV file nor a GTA IV sound file");
    Ok(Some(data))
}

#[cfg(test)]
mod tests;
