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
        OivCommand::Info { file, content } => oiv_info(game_dir, &file, content.as_deref(), keys),
        OivCommand::Install { file, content, yes } => oiv_install(game_dir, &file, content.as_deref(), yes, keys),
        OivCommand::List => oiv_list(game_dir),
        OivCommand::Export { out, only, list, package_format, package } => {
            oiv_export(game_dir, &out, (&only, list), package_format, &package, keys)
        }
        OivCommand::Pack { dir, target, package_format, out, package } => {
            cmd_oiv_pack(Some(game_dir), &dir, out.as_deref(), (target, package_format), &package)
        }
        OivCommand::Uninstall { name, yes } => {
            confirm(&format!("Undo everything \"{name}\" installed?"), yes)?;
            let undone = openrage_app::oiv::install::uninstall(game_dir, &name)?;
            outln!("Uninstalled \"{name}\" ({} changes undone).", undone.len());
            Ok(())
        }
    }
}

/// The package in `file` with the content to install chosen: the one `wanted` names (by number or name), or the only
/// one for this game.
fn open_package(game_dir: &Path, file: &Path, wanted: Option<&str>) -> Result<openrage_app::oiv::Package> {
    let mut pkg = openrage_app::oiv::Package::open(file)?;
    let Some(wanted) = wanted else {
        pkg.choose_only(game_dir);
        return Ok(pkg);
    };
    let named = |full: bool| {
        let name = |i: &usize| if full { pkg.contents[*i].label() } else { pkg.contents[*i].name.clone() };
        let of_game = pkg.choices(game_dir);
        of_game.into_iter().filter(|i| name(i).eq_ignore_ascii_case(wanted)).collect::<Vec<_>>()
    };
    let number = wanted.parse::<usize>().ok().filter(|n| (1..=pkg.contents.len()).contains(n)).map(|n| n - 1);
    // The names of one game may be the same, or the same as those of the other: then only a number tells them apart.
    let found = match (&number, &named(true)[..], &named(false)[..]) {
        (Some(i), _, _) | (None, [i], _) | (None, [], [i]) => *i,
        (None, [], []) => bail!("the package has no content \"{wanted}\" for this game (see `openrage oiv info`)"),
        _ => bail!("the package has several contents \"{wanted}\": give the number that `openrage oiv info` lists"),
    };
    pkg.choose(found)?;
    Ok(pkg)
}

/// The contents of a package that has more than one, with the numbers and names `--content` takes.
fn print_contents(game_dir: &Path, pkg: &openrage_app::oiv::Package) {
    if pkg.contents.len() < 2 {
        return;
    }
    let of_game = pkg.choices(game_dir);
    outln!("\nContents (choose one with --content):");
    for (i, c) in pkg.contents.iter().enumerate() {
        let other = if of_game.contains(&i) { "" } else { "  [not for this game]" };
        outln!("  {}  {}  {}{other}", i + 1, c.label(), c.description);
    }
}

/// A package and what installing it would change.
fn oiv_info(game_dir: &Path, file: &Path, content: Option<&str>, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    use openrage_app::oiv::install;
    let pkg = open_package(game_dir, file, content)?;
    let m = &pkg.metadata;
    // (Format 1.x has no version.)
    let title = format!("{} {}", m.name, m.version);
    outln!("{} by {} (format {})", title.trim(), m.author, pkg.format_version);
    if !m.description.is_empty() {
        outln!("{}", m.description);
    }
    print_contents(game_dir, &pkg);
    outln!("\nChanges:");
    print_report(&install::preview(game_dir, keys, &pkg)?);
    Ok(())
}

fn oiv_install(
    game_dir: &Path,
    file: &Path,
    content: Option<&str>,
    yes: bool,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    use openrage_app::oiv::install;
    let pkg = open_package(game_dir, file, content)?;
    let report = install::preview(game_dir, keys.clone(), &pkg)?;
    outln!("{}:", install::group_name(&pkg));
    print_report(&report);
    if !report.blockers.is_empty() {
        bail!("the package cannot be installed");
    }
    confirm(&format!("Install into the {} folder?", rage_mods::overlay::folder_name(game_dir)), yes)?;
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

fn package_format(arg: PackageFormatArg) -> openrage_app::oiv::PackageFormat {
    match arg {
        PackageFormatArg::New => openrage_app::oiv::PackageFormat::New,
        PackageFormatArg::Old => openrage_app::oiv::PackageFormat::Old,
    }
}

fn oiv_export(
    game_dir: &Path,
    out: &Path,
    (only, list): (&[String], bool),
    format: PackageFormatArg,
    args: &PackageArgs,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    use openrage_app::oiv::{PackageBuilder, PackageGame, export};
    let started = Instant::now();
    let changes = export::mod_changes(game_dir, keys.clone(), &mut |i, n, p| {
        eprintln!("  [{}/{n}] comparing {p}", i + 1);
        true
    })?;
    let changes = select_changes(changes, only, rage_mods::overlay::folder_name(game_dir))?;
    for c in &changes {
        let slash = if c.is_dir { "/" } else { "" };
        outln!("{:<15} {:>8}  {}{slash}", c.kind.label(), human(c.size), c.vpath);
    }
    if list {
        return Ok(());
    }
    let name = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let game = export::package_game(game_dir).unwrap_or(PackageGame::Five);
    let mut builder = PackageBuilder::for_game(package_info(args, &name)?, game, package_format(format));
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
fn select_changes(
    mut changes: Vec<rage_mods::Change>,
    only: &[String],
    folder: &str,
) -> Result<Vec<rage_mods::Change>> {
    let starts = |v: &str, p: &str| v.to_ascii_lowercase().starts_with(&p.replace('\\', "/").to_ascii_lowercase());
    if !only.is_empty() {
        changes.retain(|c| only.iter().any(|p| starts(&c.vpath, p)));
    }
    if changes.is_empty() {
        bail!(
            "there are no changes in the {folder} folder{}",
            if only.is_empty() { "" } else { " under the paths given" }
        );
    }
    Ok(changes)
}

pub(crate) fn cmd_oiv_pack(
    game_dir: Option<&Path>,
    dir: &Path,
    out: Option<&Path>,
    (target, format): (Option<PackageTargetArg>, PackageFormatArg),
    args: &PackageArgs,
) -> Result<()> {
    use openrage_app::oiv::{PackageBuilder, PackageGame, export};
    let started = Instant::now();
    let dir_abs = std::path::absolute(dir)?;
    let name = dir_abs.file_name().map(|n| n.to_string_lossy().into_owned()).context("the folder has no name")?;
    let out = match out {
        Some(o) => o.to_owned(),
        None => dir_abs.with_file_name(format!("{name}.oiv")),
    };
    let game = match target {
        Some(PackageTargetArg::Gta5) => PackageGame::Five,
        Some(PackageTargetArg::Gta4) => PackageGame::Iv,
        None => export::folder_game(dir, game_dir),
    };
    let mut builder = PackageBuilder::for_game(package_info(args, &name)?, game, package_format(format));
    // The archives of another game say nothing about this one.
    let game_dir = game_dir.filter(|g| export::package_game(g) == Some(game));
    let files = export::add_folder(&mut builder, dir, game_dir)?;
    let bytes = builder.write(&out)?;
    outln!("Written to {} ({files} files, {}, {:.1}s).", out.display(), human(bytes), started.elapsed().as_secs_f32());
    Ok(())
}
