//! `openrage dlc`: DLC packs of your own.

use openrage_app::dlc_pack::{self, CreatedPack, Destination, Kind, Spec};

use crate::*;

pub(crate) fn cmd_dlc(game_dir: Option<&Path>, keys: Option<Arc<GtaVKeys>>, cmd: &DlcCommand) -> Result<()> {
    let DlcCommand::New { name, kind, from, out, oiv, package, no_list, order, dry_run } = cmd;
    let kind = parse_kind(kind)?;
    let spec = Spec { name: name.clone(), kind, source: from.clone(), order: *order, add_to_list: !no_list };
    let dest = destination(out.as_deref(), oiv.as_deref(), package, name)?;
    if *dry_run {
        return dry_run_report(game_dir, keys, &spec, &dest);
    }
    let started = Instant::now();
    let created = dlc_pack::create(game_dir, keys, &spec, &dest)?;
    report(&created, started);
    outln!("{}", next_step(&dest, created.listed, name));
    Ok(())
}

fn parse_kind(kind: &str) -> Result<Kind> {
    Kind::from_id(kind).with_context(|| {
        let ids: Vec<&str> = Kind::ALL.iter().map(|k| k.id()).collect();
        format!("unknown kind {kind}; one of: {}", ids.join(", "))
    })
}

/// `--out` wins over `--oiv`; without either the pack goes into the game.
fn destination(out: Option<&Path>, oiv: Option<&Path>, package: &PackageArgs, name: &str) -> Result<Destination> {
    Ok(match (out, oiv) {
        (Some(dir), _) => Destination::Folder(dir.to_owned()),
        (None, Some(file)) => Destination::Package { path: file.to_owned(), info: package_info(package, name)? },
        (None, None) => Destination::Game,
    })
}

fn report(created: &CreatedPack, started: Instant) {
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
}

/// What is left to do for the pack to load.
fn next_step(dest: &Destination, listed: bool, name: &str) -> String {
    match dest {
        Destination::Game if listed => {
            format!("Added dlcpacks:/{name}/ to dlclist.xml. Undo both with `openrage undo`.")
        }
        Destination::Game => format!(
            "Not added to dlclist.xml: the game loads the pack once the list has {}. Undo with `openrage undo`.",
            dlc_pack::list_item(name)
        ),
        Destination::Package { .. } if listed => {
            "Installing the package puts the pack into the game and adds it to dlclist.xml.".to_owned()
        }
        Destination::Package { .. } => {
            "Installing the package puts the pack into the game (not into dlclist.xml).".to_owned()
        }
        Destination::Folder(_) => format!(
            "To load it, put the {name} folder into update/x64/dlcpacks and add {} to dlclist.xml.",
            dlc_pack::list_item(name)
        ),
    }
}

fn dry_run_report(game_dir: Option<&Path>, keys: Option<Arc<GtaVKeys>>, spec: &Spec, dest: &Destination) -> Result<()> {
    let plan = dlc_pack::plan(spec)?;
    outln!("{}:", dry_run_target(spec, dest));
    outln!("  setup2.xml");
    outln!("  content.xml");
    for (src, inner) in &plan.files {
        outln!("  {inner}  <- {}", src.display());
    }
    for w in &plan.warnings {
        outln!("warning: {w}");
    }
    if *dest == Destination::Game && spec.add_to_list {
        dry_run_list(game_dir, keys, spec)?;
    }
    outln!("Nothing was written (--dry-run).");
    Ok(())
}

/// Where the pack would be written.
fn dry_run_target(spec: &Spec, dest: &Destination) -> String {
    match dest {
        Destination::Game => format!("mods/{}/{}/dlc.rpf", dlc_pack::DLCPACKS, spec.name),
        Destination::Folder(dir) => dir.join(&spec.name).join("dlc.rpf").display().to_string(),
        Destination::Package { path, .. } => format!("{} (update/x64/dlcpacks/{}/dlc.rpf)", path.display(), spec.name),
    }
}

/// What would happen to `dlclist.xml`.
fn dry_run_list(game_dir: Option<&Path>, keys: Option<Arc<GtaVKeys>>, spec: &Spec) -> Result<()> {
    let game_dir = game_dir.context("no game folder")?;
    let list = dlc_pack::read_list(game_dir, keys)?;
    match dlc_pack::add_to_list(&list, &spec.name)? {
        Some(_) => outln!("dlclist.xml: {} would be added.", dlc_pack::list_item(&spec.name)),
        None => outln!("dlclist.xml: already lists the pack."),
    }
    Ok(())
}
