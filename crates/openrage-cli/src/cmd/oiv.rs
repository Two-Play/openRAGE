//! `openrage oiv`: OpenIV packages.

use crate::*;

pub(crate) fn print_report(report: &openrage_app::oiv::install::Report) {
    for s in &report.steps {
        let detail = if s.detail.is_empty() { String::new() } else { format!("  ({})", s.detail) };
        outln!("  {:<8} {}{detail}", s.action, s.target);
    }
    for w in &report.warnings {
        outln!("  warning: {w}");
    }
    for b in &report.blockers {
        outln!("  BLOCKED: {b}");
    }
}

pub(crate) fn cmd_oiv(game_dir: &Path, cmd: OivCommand, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    match cmd {
        OivCommand::Info { file } => oiv_info(game_dir, &file, keys),
        OivCommand::Install { file, yes } => oiv_install(game_dir, &file, yes, keys),
        OivCommand::List => oiv_list(game_dir),
        OivCommand::Export { out, only, list, package } => oiv_export(game_dir, &out, &only, list, &package, keys),
        OivCommand::Pack { dir, out, package } => cmd_oiv_pack(Some(game_dir), &dir, out.as_deref(), &package),
        OivCommand::Uninstall { name, yes } => {
            confirm(&format!("Undo everything \"{name}\" installed?"), yes)?;
            let undone = openrage_app::oiv::install::uninstall(game_dir, &name)?;
            outln!("Uninstalled \"{name}\" ({} changes undone).", undone.len());
            Ok(())
        }
    }
}

/// A package and what installing it would change.
fn oiv_info(game_dir: &Path, file: &Path, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    use openrage_app::oiv::{Package, install};
    let pkg = Package::open(file)?;
    let m = &pkg.metadata;
    outln!("{} {} by {} (format {})", m.name, m.version, m.author, pkg.format_version);
    if !m.description.is_empty() {
        outln!("{}", m.description);
    }
    outln!("\nChanges:");
    print_report(&install::preview(game_dir, keys, &pkg)?);
    Ok(())
}

fn oiv_install(game_dir: &Path, file: &Path, yes: bool, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    use openrage_app::oiv::{Package, install};
    let pkg = Package::open(file)?;
    let report = install::preview(game_dir, keys.clone(), &pkg)?;
    outln!("{} {}:", pkg.metadata.name, pkg.metadata.version);
    print_report(&report);
    if !report.blockers.is_empty() {
        bail!("the package cannot be installed");
    }
    confirm("Install into the mods folder?", yes)?;
    let started = Instant::now();
    install::install(game_dir, keys, &pkg)?;
    outln!(
        "Installed \"{}\" in {:.1}s. Remove it with `openrage oiv uninstall \"{}\"`.",
        install::group_name(&pkg),
        started.elapsed().as_secs_f32(),
        install::group_name(&pkg)
    );
    Ok(())
}

/// The packages installed, with how many changes each recorded.
fn oiv_list(game_dir: &Path) -> Result<()> {
    let groups = rage_mods::mods_dir(game_dir)
        .map(|m| openrage_app::journal::Journal::new(&m).groups())
        .transpose()?
        .unwrap_or_default();
    if groups.is_empty() {
        outln!("No packages installed with OpenRAGE.");
    }
    for (name, n) in groups {
        outln!("{name}  ({n} recorded changes)");
    }
    Ok(())
}

/// The package's details from the command line; `name` when none is given.
pub(crate) fn package_info(args: &PackageArgs, name: &str) -> Result<openrage_app::oiv::PackageInfo> {
    let large_description = match &args.description_file {
        Some(f) => fs::read_to_string(f).with_context(|| format!("reading {}", f.display()))?,
        None => String::new(),
    };
    let icon = match &args.icon {
        Some(f) => Some(fs::read(f).with_context(|| format!("reading {}", f.display()))?),
        None => None,
    };
    let info = openrage_app::oiv::PackageInfo {
        name: args.name.clone().unwrap_or_else(|| name.to_owned()),
        version: args.version.clone(),
        author: args.author.clone().unwrap_or_default(),
        web: args.web.clone().unwrap_or_default(),
        description: args.description.clone().unwrap_or_default(),
        large_description,
        licence: String::new(),
        icon,
    };
    openrage_app::oiv::build::check_info(&info)
        .map_err(|e| anyhow::anyhow!("{e} (see `--help` for the package options)"))?;
    Ok(info)
}

fn oiv_export(
    game_dir: &Path,
    out: &Path,
    only: &[String],
    list: bool,
    args: &PackageArgs,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    use openrage_app::oiv::export;
    let started = Instant::now();
    let changes =
        export::mod_changes(game_dir, keys.clone(), &mut |i, n, p| eprintln!("  [{}/{n}] comparing {p}", i + 1))?;
    let changes = select_changes(changes, only)?;
    for c in &changes {
        let slash = if c.is_dir { "/" } else { "" };
        outln!("{:<15} {:>8}  {}{slash}", c.kind.label(), human(c.size), c.vpath);
    }
    if list {
        return Ok(());
    }
    let name = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut builder = openrage_app::oiv::PackageBuilder::new(package_info(args, &name)?);
    for w in export::add_changes(&mut builder, game_dir, keys, &changes)? {
        eprintln!("warning: {w}");
    }
    let bytes = builder.write(out)?;
    outln!(
        "Written to {} ({} changes, {}, {:.1}s).",
        out.display(),
        changes.len(),
        human(bytes),
        started.elapsed().as_secs_f32()
    );
    Ok(())
}

/// The changes under one of the paths `only` (all without any); fails if none are left.
fn select_changes(mut changes: Vec<rage_mods::Change>, only: &[String]) -> Result<Vec<rage_mods::Change>> {
    let starts = |v: &str, p: &str| v.to_ascii_lowercase().starts_with(&p.replace('\\', "/").to_ascii_lowercase());
    if !only.is_empty() {
        changes.retain(|c| only.iter().any(|p| starts(&c.vpath, p)));
    }
    if changes.is_empty() {
        bail!("there are no changes in the mods folder{}", if only.is_empty() { "" } else { " under the paths given" });
    }
    Ok(changes)
}

pub(crate) fn cmd_oiv_pack(game_dir: Option<&Path>, dir: &Path, out: Option<&Path>, args: &PackageArgs) -> Result<()> {
    let started = Instant::now();
    let dir_abs = std::path::absolute(dir)?;
    let name = dir_abs.file_name().map(|n| n.to_string_lossy().into_owned()).context("the folder has no name")?;
    let out = match out {
        Some(o) => o.to_owned(),
        None => dir_abs.with_file_name(format!("{name}.oiv")),
    };
    let mut builder = openrage_app::oiv::PackageBuilder::new(package_info(args, &name)?);
    let files = openrage_app::oiv::export::add_folder(&mut builder, dir, game_dir)?;
    let bytes = builder.write(&out)?;
    outln!("Written to {} ({files} files, {}, {:.1}s).", out.display(), human(bytes), started.elapsed().as_secs_f32());
    Ok(())
}
