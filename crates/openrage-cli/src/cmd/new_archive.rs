//! `openrage archive`: new archives, empty or packed from a folder.

use openrage_app::new_archive::{self, Created};

use crate::*;

pub(crate) fn cmd_archive(game_dir: Option<&Path>, cmd: &ArchiveCommand) -> Result<()> {
    let started = Instant::now();
    let created = match cmd {
        ArchiveCommand::New { file, force } => {
            let name = display_name(file);
            new_archive::create(game_dir, file, None, *force, &format!("Created archive {name}"))?
        }
        ArchiveCommand::Pack { dir, out, force } => {
            let out = match out {
                Some(out) => out.clone(),
                None => default_pack_target(dir)?,
            };
            let description = format!("Packed {} into {}", display_name(dir), display_name(&out));
            new_archive::create(game_dir, &out, Some(dir), *force, &description)?
        }
    };
    report(&created, started.elapsed().as_secs_f32());
    Ok(())
}

/// `<folder>.rpf` next to the folder.
fn default_pack_target(dir: &Path) -> Result<PathBuf> {
    let dir = std::path::absolute(dir)?;
    let name = dir.file_name().and_then(|n| n.to_str()).context("the folder has no name")?;
    if name.to_ascii_lowercase().ends_with(".rpf") {
        bail!("{name} already ends in .rpf; give the archive's name with --out");
    }
    Ok(dir.with_file_name(format!("{name}.rpf")))
}

fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn report(created: &Created, seconds: f32) {
    let contents = if created.files + created.folders == 0 {
        "empty".to_owned()
    } else {
        format!("{} files, {} folders", created.files, created.folders)
    };
    let size = human(created.bytes);
    outln!("Written to {} ({contents}, {size}, {seconds:.1}s).", created.path.display());
    if let Some(rel) = created.mods_path() {
        outln!("It is in the mods folder as {rel}. Undo with `openrage undo`.");
        if new_archive::is_img(&created.path) {
            outln!("GTA IV opens it once a line in common/data/images.txt names it, as it does its own.");
        }
    }
}
