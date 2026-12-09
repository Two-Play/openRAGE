//! `openrage dlc`: DLC packs of your own.

use openrage_app::dlc_pack::{self, Destination, Kind, Spec};

use crate::*;

pub(crate) fn cmd_dlc(game_dir: Option<&Path>, keys: Option<Arc<GtaVKeys>>, cmd: &DlcCommand) -> Result<()> {
    let DlcCommand::New { name, kind, from, out, oiv, package, no_list, order, dry_run } = cmd;
    let kind = Kind::from_id(kind).with_context(|| {
        let ids: Vec<&str> = Kind::ALL.iter().map(|k| k.id()).collect();
        format!("unknown kind {kind}; one of: {}", ids.join(", "))
    })?;
    let spec = Spec { name: name.clone(), kind, source: from.clone(), order: *order, add_to_list: !no_list };
    let dest = match (out, oiv) {
        (Some(dir), _) => Destination::Folder(dir.clone()),
        (None, Some(file)) => Destination::Package { path: file.clone(), info: package_info(package, name)? },
        (None, None) => Destination::Game,
    };
    if *dry_run {
        return dry_run_report(game_dir, keys, &spec, &dest);
    }
    let started = Instant::now();
    let created = dlc_pack::create(game_dir, keys, &spec, &dest)?;
    for w in &created.warnings {
        eprintln!("warning: {w}");
    }
    outln!(
        "Written to {} ({} files, {}, {:.1}s).",
        created.path.display(),
        created.files,
        human(created.bytes),
        started.elapsed().as_secs_f32()
    );
    match dest {
        Destination::Game if created.listed => {
            outln!("Added dlcpacks:/{name}/ to dlclist.xml. Undo both with `openrage undo`.")
        }
        Destination::Game => outln!(
            "Not added to dlclist.xml: the game loads the pack once the list has {}. Undo with `openrage undo`.",
            dlc_pack::list_item(name)
        ),
        Destination::Package { .. } if created.listed => {
            outln!("Installing the package puts the pack into the game and adds it to dlclist.xml.")
        }
        Destination::Package { .. } => {
            outln!("Installing the package puts the pack into the game (not into dlclist.xml).")
        }
        Destination::Folder(_) => outln!(
            "To load it, put the {name} folder into update/x64/dlcpacks and add {} to dlclist.xml.",
            dlc_pack::list_item(name)
        ),
    }
    Ok(())
}

fn dry_run_report(game_dir: Option<&Path>, keys: Option<Arc<GtaVKeys>>, spec: &Spec, dest: &Destination) -> Result<()> {
    let plan = dlc_pack::plan(spec)?;
    let target = match dest {
        Destination::Game => format!("mods/{}/{}/dlc.rpf", dlc_pack::DLCPACKS, spec.name),
        Destination::Folder(dir) => dir.join(&spec.name).join("dlc.rpf").display().to_string(),
        Destination::Package { path, .. } => format!("{} (update/x64/dlcpacks/{}/dlc.rpf)", path.display(), spec.name),
    };
    outln!("{target}:");
    outln!("  setup2.xml");
    outln!("  content.xml");
    for (src, inner) in &plan.files {
        outln!("  {inner}  <- {}", src.display());
    }
    for w in &plan.warnings {
        outln!("warning: {w}");
    }
    if *dest == Destination::Game && spec.add_to_list {
        let game_dir = game_dir.context("no game folder")?;
        let list = dlc_pack::read_list(game_dir, keys)?;
        match dlc_pack::add_to_list(&list, &spec.name)? {
            Some(_) => outln!("dlclist.xml: {} would be added.", dlc_pack::list_item(&spec.name)),
            None => outln!("dlclist.xml: already lists the pack."),
        }
    }
    outln!("Nothing was written (--dry-run).");
    Ok(())
}
