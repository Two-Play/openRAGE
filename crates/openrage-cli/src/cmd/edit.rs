//! Changing files through the mods folder: textures, models, loose files, history and undo.

use crate::*;

pub(crate) fn cmd_repack(
    game_dir: &Path,
    archive: &str,
    out: &Path,
    sets: &[String],
    removes: &[String],
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    use openrage_app::repack::{Edit, repack_into};
    openrage_app::gta6::install::refuse_archive(game_dir, archive)?;
    let rpf = match vfs::resolve(game_dir, archive, keys)? {
        Node::ArchiveDir(rpf, id) if id == Rpf7::ROOT => rpf,
        _ => bail!("{archive} is not an archive"),
    };
    let mut edits = std::collections::BTreeMap::new();
    for s in sets {
        let (inner, file) = s.split_once('=').context("--set expects inner/path=local_file")?;
        edits.insert(inner.to_owned(), Edit::Set(fs::read(file).with_context(|| format!("reading {file}"))?));
    }
    for r in removes {
        edits.insert(r.clone(), Edit::Remove);
    }
    let mut file =
        std::io::BufWriter::new(fs::File::create(out).with_context(|| format!("creating {}", out.display()))?);
    let written = repack_into(&rpf, &edits, &mut file)?;
    std::io::Write::flush(&mut file)?;
    outln!("Wrote {} ({}) with {} edits.", out.display(), human(written), edits.len());
    Ok(())
}

pub(crate) fn cmd_defragment(game_dir: &Path, archives: &[String], keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    for archive in archives {
        let done = openrage_app::defragment::defragment(game_dir, keys.clone(), archive, None)?;
        if done.saved() == 0 {
            outln!("{}: nothing to save ({}).", done.rel, human(done.old_len));
        } else {
            outln!("{}: {} instead of {}.", done.rel, human(done.new_len), human(done.old_len));
        }
    }
    Ok(())
}

pub(crate) fn load_ytd(
    game_dir: &Path,
    path: &str,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<rage_formats::ytd::TextureDictionary> {
    if openrage_app::gta6::pool::pool_of(path).is_some() {
        return openrage_app::gta6::pool::page(game_dir, path);
    }
    match shown(game_dir, path, keys)? {
        Node::ArchiveFile(rpf, id) => gta5_ytd(&rpf, id, path),
        Node::Rpf8File(rpf, i) => rdr2_ytd(&rpf, i, path),
        Node::Gta4File(a, id) => gta4_ytd(&a, id, path),
        Node::PlainFile(p) => openrage_app::textures::loose_dictionary(&p),
        Node::Rpf9File(rpf, i) => openrage_app::textures::gta6_dictionary(&rpf, i),
        _ => bail!("{path} is not a file inside an archive"),
    }
}

fn rdr2_ytd(rpf: &rage_rpf::rpf8::Rpf8, i: usize, path: &str) -> Result<rage_formats::ytd::TextureDictionary> {
    let entry = &rpf.entries().context("no entries")?[i];
    rdr2_dictionary(&rpf.read_resource(entry)?, path)
}

/// A dictionary of Red Dead Redemption 2, or the textures of a model of its own.
fn rdr2_dictionary(res: &rage_resource::Resource, path: &str) -> Result<rage_formats::ytd::TextureDictionary> {
    if openrage_app::textures::gta5_model_ext(path).is_some() {
        return openrage_app::textures::rdr2_textures(res, path)
            .with_context(|| format!("{path} has no textures of its own"));
    }
    Ok(rage_formats::ytd::parse_rdr2(res)?)
}

/// A `.ytd`, or the textures of a GTA V model of its own.
fn gta5_ytd(rpf: &Rpf7, id: EntryId, path: &str) -> Result<rage_formats::ytd::TextureDictionary> {
    if openrage_app::textures::is_particles(path) {
        return rage_formats::ypt::parse(&rpf.read_resource(id)?)?
            .textures
            .with_context(|| format!("{path} has no textures"));
    }
    if openrage_app::textures::gta5_model_ext(path).is_some() {
        return openrage_app::textures::gta5_model_textures(&rpf.read_resource(id)?, path)
            .with_context(|| format!("{path} has no textures of its own"));
    }
    Ok(rage_formats::ytd::parse(&rpf.read_resource(id)?)?)
}

/// A GTA IV texture dictionary, or the textures of a model of its own.
fn gta4_ytd(
    a: &rage_rpf::Gta4Archive,
    id: rage_rpf::Gta4EntryId,
    path: &str,
) -> Result<rage_formats::ytd::TextureDictionary> {
    if openrage_app::textures::is_gta4_model(path) {
        return openrage_app::textures::gta4_model_textures(&a.read_resource(id)?)
            .with_context(|| format!("{path} has no textures of its own"));
    }
    Ok(rage_formats::ytd::parse_gta4(&a.read_resource(id)?)?)
}

pub(crate) fn cmd_textures(
    game_dir: &Path,
    path: &str,
    export: Option<&Path>,
    png: bool,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    list_and_export(&load_ytd(game_dir, path, keys)?, export, png)
}

fn list_and_export(dict: &rage_formats::ytd::TextureDictionary, export: Option<&Path>, png: bool) -> Result<()> {
    for t in &dict.textures {
        outln!(
            "{:<32} {:>5}x{:<5} {:<14} mips {:>2}  {:>8}  {}",
            t.name,
            t.width,
            t.height,
            t.format.name(),
            t.levels,
            human(t.data.len() as u64),
            t.usage_name()
        );
    }
    for e in &dict.errors {
        eprintln!("warning: {e}");
    }
    let Some(dir) = export else { return Ok(()) };
    fs::create_dir_all(dir)?;
    let mut written = 0;
    for t in &dict.textures {
        let (extension, bytes) = if png {
            let Some(rgba) = t.to_rgba() else {
                eprintln!("warning: {}: no PNG decoder for {}", t.name, t.format.name());
                continue;
            };
            ("png", rage_formats::png(t.width, t.height, &rgba)?)
        } else {
            ("dds", rage_formats::dds::to_dds(t))
        };
        let target = dir.join(openrage_app::textures::export_name(&t.name, extension));
        fs::write(&target, bytes).with_context(|| format!("writing {}", target.display()))?;
        written += 1;
    }
    outln!("Exported {written} textures to {}", dir.display());
    Ok(())
}

/// `openrage new-ytd`: writes a new dictionary, empty or made from the pictures of `folder`, to `out`.
pub(crate) fn cmd_new_ytd(
    game: DictionaryChoice,
    folder: Option<&Path>,
    out: &Path,
    pictures: &PictureOptions,
) -> Result<()> {
    use rage_formats::ytd::Layout;
    let layout = match game {
        DictionaryChoice::Gta4 => Layout::Gta4,
        DictionaryChoice::Gta5 => Layout::Legacy,
        DictionaryChoice::Gta5e => Layout::Enhanced,
        DictionaryChoice::Rdr2 => Layout::Rdr2,
    };
    let Some(folder) = folder else {
        openrage_app::textures::loose::write_new(out, &openrage_app::textures::new_dictionary(layout, &[])?)?;
        outln!("Saved {}, an empty dictionary.", out.display());
        return Ok(());
    };
    let made = openrage_app::textures::dictionary_from_folder(layout, folder, &pictures.import_options()?)?;
    for t in &made.textures {
        outln!(
            "{}: {}×{} {} with {} mip levels ({})",
            t.name,
            t.width,
            t.height,
            t.format.name(),
            t.levels,
            human(t.data.len() as u64)
        );
    }
    fs::write(out, &made.file).with_context(|| format!("writing {}", out.display()))?;
    outln!("Saved {} ({}) with {} textures.", out.display(), human(made.file.len() as u64), made.textures.len());
    Ok(())
}

/// The arguments of `openrage textures` that change something.
pub(crate) struct TextureEdits<'a> {
    pub(crate) sets: &'a [String],
    pub(crate) set_all: &'a [PathBuf],
    pub(crate) renames: &'a [String],
    pub(crate) removes: &'a [String],
}

/// How `--set` pictures become textures.
pub(crate) struct PictureOptions {
    pub(crate) format: Option<String>,
    pub(crate) size: Option<String>,
    pub(crate) mips: Option<u32>,
    pub(crate) srgb: Option<bool>,
}

impl PictureOptions {
    fn import_options(&self) -> Result<openrage_app::textures::ImportOptions> {
        use openrage_app::textures::{ImportOptions, ImportSize};
        let codec = match &self.format {
            None => None,
            Some(f) => Some(
                rage_formats::texture::encode::Codec::from_name(f)
                    .with_context(|| format!("--format {f}: use auto, bc1, bc3 (dxt5), bc4, bc5, bc7 or rgba"))?,
            ),
        };
        let size = match &self.size {
            None => None,
            Some(s) => Some(ImportSize::parse(s).with_context(|| format!("--size {s}: write it as 256x128 or same"))?),
        };
        Ok(ImportOptions { codec, size, levels: self.mips, srgb: self.srgb })
    }
}

pub(crate) fn cmd_edit_textures(
    game_dir: &Path,
    path: &str,
    edits: TextureEdits<'_>,
    pictures: &PictureOptions,
    save: Option<&Path>,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    let import = pictures.import_options()?;
    let gta6 = openrage_app::gta6::install::is_gta6(game_dir);
    if gta6 && save.is_none() {
        eprintln!("note: {}", openrage_app::gta6::install::NOT_LOADED);
    }
    let existing = if edits.sets.is_empty() && edits.set_all.is_empty() {
        None
    } else if openrage_app::gta6::pool::pool_of(path).is_some() && edits.set_all.is_empty() {
        let names: Vec<&str> = edits.sets.iter().filter_map(|s| Some(s.split_once('=')?.0)).collect();
        Some(openrage_app::gta6::pool::dictionary(game_dir, path, &names)?)
    } else {
        load_ytd(game_dir, path, keys.clone())
            .inspect_err(|e| {
                eprintln!("warning: cannot read {path} ({e:#}); format and colour space come from the options only");
            })
            .ok()
    };
    let list = texture_edits(existing.as_ref(), &edits, &import, gta6)?;
    let started = Instant::now();
    let (result, written) = match save {
        Some(file) => {
            let result = openrage_app::textures::edited(game_dir, keys, path, &list)?;
            fs::write(file, &result.file).with_context(|| format!("writing {}", file.display()))?;
            (result, file.to_path_buf())
        }
        None => openrage_app::textures::edit_textures(game_dir, keys, path, &list)?,
    };
    outln!(
        "{}: {} replaced/added ({} new), {} removed — {}",
        path,
        result.replaced + result.added,
        result.added,
        result.removed,
        match (keeps_layout(path), result.in_place) {
            (true, true) => "written where the file had it",
            (true, false) => "written into pages added to the file",
            (false, true) => "pixel data replaced in place",
            (false, false) => "dictionary rebuilt",
        }
    );
    if save.is_some() {
        outln!("Saved {} ({}); the game was not changed.", written.display(), human(result.file.len() as u64));
    } else if !written.is_file() {
        outln!("The changed copy is gone; the game's own texture is shown again. Undo with `openrage undo`.");
    } else {
        outln!("Written to {} ({:.1}s)", written.display(), started.elapsed().as_secs_f32());
    }
    Ok(())
}

/// The edits the arguments ask for, in the order: renames, pictures, removals.
fn texture_edits(
    existing: Option<&rage_formats::ytd::TextureDictionary>,
    edits: &TextureEdits<'_>,
    import: &openrage_app::textures::ImportOptions,
    gta6: bool,
) -> Result<Vec<rage_formats::ytd_write::Edit>> {
    use rage_formats::ytd_write::Edit;
    let mut list = Vec::new();
    for r in edits.renames {
        let (from, to) = r.split_once('=').context("--rename expects old=new")?;
        eprintln!("note: {}", openrage_app::textures::rename_note(from));
        list.push(Edit::Rename { from: from.to_owned(), to: to.to_owned() });
    }
    for s in edits.sets {
        let (name, file) = s.split_once('=').context("--set expects name=file")?;
        let texture = if gta6 {
            let old = existing.and_then(|d| d.textures.iter().find(|t| t.name.eq_ignore_ascii_case(name)));
            openrage_app::gta6::dictionary::texture_from_file(old, name, Path::new(file), import)?
        } else {
            openrage_app::textures::texture_for_dictionary(existing, name, Path::new(file), import)?
        };
        if !file.to_ascii_lowercase().ends_with(".dds") {
            print_made(&texture);
        }
        list.push(Edit::Set(texture));
    }
    if !edits.set_all.is_empty() {
        let several = openrage_app::textures::edits_from_files(existing, edits.set_all, import, gta6)?;
        for e in &several.edits {
            if let Edit::Set(texture) = e {
                print_made(texture);
            }
        }
        list.extend(several.edits);
    }
    list.extend(edits.removes.iter().map(|r| Edit::Remove(r.clone())));
    Ok(list)
}

fn print_made(t: &rage_formats::texture::Texture) {
    outln!(
        "{}: {}×{} {} with {} mip levels ({})",
        t.name,
        t.width,
        t.height,
        t.format.name(),
        t.levels,
        human(t.data.len() as u64)
    );
}

/// Whether the path given to `openrage textures` is one on disk, not one in the game.
pub(crate) fn is_disk_path(path: &str) -> bool {
    Path::new(path).is_absolute() || ["./", "../", ".\\", "..\\"].iter().any(|start| path.starts_with(start))
}

/// `openrage textures` on a file on disk that belongs to no game folder.
pub(crate) fn cmd_disk_textures(command: Command) -> Result<()> {
    use openrage_app::textures::{loose, loose_dictionary};
    let Command::Textures {
        path,
        export,
        png,
        sets,
        set_all,
        renames,
        removes,
        save,
        format,
        size,
        mips,
        srgb,
        linear,
    } = command
    else {
        bail!("not the textures command");
    };
    let path = Path::new(&path);
    let dict = loose_dictionary(path)?;
    let edits = TextureEdits { sets: &sets, set_all: &set_all, renames: &renames, removes: &removes };
    if sets.is_empty() && set_all.is_empty() && renames.is_empty() && removes.is_empty() {
        return list_and_export(&dict, export.as_deref(), png);
    }
    let pictures = PictureOptions { format, size, mips, srgb: srgb.then_some(true).or(linear.then_some(false)) };
    let gta6 = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("#td"));
    let list = texture_edits(Some(&dict), &edits, &pictures.import_options()?, gta6)?;
    let (result, written) = match &save {
        Some(file) => {
            let result = loose::edited(fs::read(path)?, &path.to_string_lossy(), &list)?;
            fs::write(file, &result.file).with_context(|| format!("writing {}", file.display()))?;
            (result, file.as_path())
        }
        None => (loose::edit_on_disk(path, &list)?, path),
    };
    outln!(
        "{} replaced, {} added, {} removed, {} renamed. Saved {} ({}).",
        result.replaced,
        result.added,
        result.removed,
        list.iter().filter(|e| matches!(e, rage_formats::ytd_write::Edit::Rename { .. })).count(),
        written.display(),
        human(result.file.len() as u64)
    );
    Ok(())
}

/// Whether the textures of this file are changed without laying the file out anew.
fn keeps_layout(path: &str) -> bool {
    openrage_app::textures::gta5_model_ext(path).is_some() || openrage_app::textures::is_particles(path)
}

pub(crate) fn report(applied: &install::Applied, started: Instant) {
    if applied.created {
        outln!("Copied the archive into the overlay folder first (mods; GTA IV: update; RDR2: lml/replace).");
    }
    outln!(
        "Written to {} ({} appended{}, {:.2}s). Undo with `openrage undo`.",
        applied.path.display(),
        human(applied.stats.appended),
        if applied.stats.relocated > 0 {
            format!(", {} entries relocated", applied.stats.relocated)
        } else {
            String::new()
        },
        started.elapsed().as_secs_f32()
    );
}

/// Says what to know about where changes go; gives whether that is the game's own files.
fn note_write_target(game_dir: &Path) -> bool {
    let in_game = install::write_target(game_dir) == install::WriteTarget::Game;
    if in_game {
        eprintln!("note: writing into the game folder itself (`openrage write-target update` to change that).");
    } else if let Some(note) = openrage_app::gta4::update_folder_note(game_dir) {
        eprintln!("note: {note}");
    }
    in_game
}

pub(crate) fn cmd_edit(
    game_dir: &Path,
    path: &str,
    op: Op,
    description: &str,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    let started = Instant::now();
    let gta6 = openrage_app::gta6::install::is_gta6(game_dir);
    if gta6 {
        eprintln!("note: {}", openrage_app::gta6::install::NOT_LOADED);
    }
    let in_game = note_write_target(game_dir);
    // Loose files (not inside an archive) go into the overlay folder.
    if install::split(game_dir, path).is_none() {
        let folder = if in_game { "game" } else { rage_mods::overlay::folder_name(game_dir) };
        match op {
            Op::Set(data) => {
                let written = install::put_loose(game_dir, path, &data, description)?;
                outln!("Written to {} (into the {folder} folder). Undo with `openrage undo`.", written.display());
                return Ok(());
            }
            Op::Remove => {
                install::remove_loose(game_dir, path, description)?;
                outln!("Removed {path} from the {folder} folder. Undo with `openrage undo`.");
                return Ok(());
            }
            _ => bail!("{path} is not inside an archive"),
        }
    }
    let applied = install::apply_at(game_dir, keys, path, op, description)?;
    if gta6 {
        outln!("{description}: {}. Undo with `openrage undo`.", applied.path.display());
    } else {
        report(&applied, started);
    }
    Ok(())
}

pub(crate) struct ReplaceOptions<'a> {
    pub(crate) out: Option<&'a Path>,
    pub(crate) mods: bool,
    pub(crate) shader: Option<u16>,
    pub(crate) lods: &'a [PathBuf],
    pub(crate) textures: bool,
    pub(crate) drawable: Option<&'a str>,
    /// An OBJ model to build the collision from (`.ydr`); for a `.ybn` the OBJ itself is.
    pub(crate) collision: Option<&'a Path>,
    /// A Red Dead Redemption 2 collision file to copy the structure from (a `.ybn` without a triangle mesh).
    pub(crate) donor: Option<&'a str>,
}

pub(crate) fn cmd_replace_model(
    game_dir: &Path,
    vpath: &str,
    file: &Path,
    o: ReplaceOptions,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    use openrage_app::obj::replace;
    if openrage_app::gta6::geometry::is_model(vpath) {
        let node = rage_mods::resolve(game_dir, vpath, keys)?.0;
        return super::gta6::cmd_replace_vertices(game_dir, node, vpath, file, &o);
    }
    let out_name = o.out.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
    let request = replace::Request {
        game_dir,
        keys: keys.clone(),
        vpath,
        file,
        lods: o.lods,
        textures: o.textures,
        shader: o.shader,
        drawable: o.drawable,
        collision: o.collision,
        donor: o.donor,
        // Red Dead Redemption 2: an earlier run neither limits the shaders nor leaves its meshes in the file.
        from_original: o.mods && rage_mods::overlay::is_rdr2(game_dir),
        out_name: out_name.as_deref(),
    };
    let done = replace::build(&request)?;
    done.warnings.iter().for_each(|w| eprintln!("warning: {w}"));
    done.lines.iter().for_each(|l| outln!("{l}"));
    if let Some(out) = o.out {
        save_files(game_dir, &done, vpath, out)?;
    }
    if o.mods {
        let started = Instant::now();
        note_write_target(game_dir);
        let (written, created) = done.install(game_dir, keys, vpath, file)?;
        if created {
            outln!("Copied the archive into the overlay folder first (mods; GTA IV: update; RDR2: lml/replace).");
        }
        let paths = written.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(" and ");
        outln!("Written to {paths} ({:.2}s). Undo with `openrage undo`.", started.elapsed().as_secs_f32());
    }
    Ok(())
}

/// Saves the model as `out`, and the dictionary with its new textures (GTA IV) next to it.
fn save_files(game_dir: &Path, done: &openrage_app::obj::replace::Replacement, vpath: &str, out: &Path) -> Result<()> {
    for (i, (path, data)) in done.changes(game_dir, vpath)?.into_iter().enumerate() {
        let name = path.rsplit('/').next().unwrap_or(&path);
        let to = if i == 0 { out.to_path_buf() } else { out.with_file_name(name) };
        fs::write(&to, &data).with_context(|| format!("writing {}", to.display()))?;
        let what = if i == 0 { "" } else { ": the texture dictionary with the new textures, which the model needs" };
        outln!("Saved {} ({}){what}", to.display(), human(data.len() as u64));
    }
    Ok(())
}

pub(crate) fn cmd_put(game_dir: &Path, file: &Path, target: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let name = file.file_name().context("file has no name")?.to_string_lossy();
    let target = if target.ends_with('/') { format!("{target}{name}") } else { target.to_owned() };
    let (target, data) = openrage_app::reimport::read_file(game_dir, keys.clone(), &target, file)?;
    cmd_edit(game_dir, &target, Op::Set(data), &format!("Imported {name} into {target}"), keys)?;
    let game = openrage_app::batch::game_of(game_dir);
    for warning in openrage_app::rdr2::light_check::of_file(game, &target, file) {
        eprintln!("warning: {warning}");
    }
    Ok(())
}

pub(crate) fn cmd_mv(game_dir: &Path, from: &str, to: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let a = install::split(game_dir, from).context("source is not inside an archive")?;
    // `to` may be a full virtual path or a path inside the same archive.
    let to_inner = match install::split(game_dir, to) {
        Some(b) if b.archive.eq_ignore_ascii_case(&a.archive) => b.inner,
        Some(_) => bail!("cannot move between archives"),
        None => to.trim_start_matches('/').to_owned(),
    };
    let started = Instant::now();
    let applied = install::apply(
        game_dir,
        keys,
        &a.archive,
        &[(a.inner.clone(), Op::Rename(to_inner.clone()))],
        &format!("Moved {} to {to_inner}", a.inner),
    )?;
    report(&applied, started);
    Ok(())
}

pub(crate) fn cmd_history(game_dir: &Path) -> Result<()> {
    let entries = match rage_mods::mods_dir(game_dir) {
        Some(mods) => openrage_app::journal::Journal::new(&mods).entries()?,
        None if json() => Vec::new(),
        None => {
            outln!("No mods folder.");
            return Ok(());
        }
    };
    if entries.is_empty() && !json() {
        outln!("No recorded changes.");
    }
    let mut out = Rows::start();
    for e in entries {
        let in_game = e.kind.in_game();
        let place = if in_game { " (game folder)" } else { "" };
        out.row(
            || format!("#{:<4} {}{place}  {}", e.id, e.archive, e.description),
            serde_json::json!({
                "id": e.id,
                "time": e.time,
                "path": e.archive,
                "in_game_folder": in_game,
                "description": e.description,
                "group": e.group,
            }),
        );
    }
    out.finish();
    Ok(())
}

pub(crate) fn cmd_write_target(game_dir: &Path, target: Option<&str>) -> Result<()> {
    let folder = rage_mods::overlay::folder_name(game_dir);
    let target = match target {
        None => install::write_target(game_dir),
        Some(t) if t.eq_ignore_ascii_case("game") => {
            install::set_write_target(game_dir, install::WriteTarget::Game)?;
            install::WriteTarget::Game
        }
        Some(t) if t.eq_ignore_ascii_case(folder) || t.eq_ignore_ascii_case("update") => {
            install::set_write_target(game_dir, install::WriteTarget::Overlay)?;
            install::WriteTarget::Overlay
        }
        Some(t) => bail!("unknown write target {t:?}: use `{folder}` or `game`"),
    };
    match target {
        install::WriteTarget::Overlay => {
            outln!("Changes go into the {folder} folder; the game folder stays untouched.")
        }
        install::WriteTarget::Game => outln!(
            "Changes go into the game's own files. The original of every changed file is kept first \
             (`openrage originals` lists them, `--restore` puts one back)."
        ),
    }
    Ok(())
}

/// Asks before a change; `yes` (from `--yes`) skips the question. Without a
/// terminal to ask on, the command fails instead of guessing, and declining
/// is an error too, so scripts see that nothing was done.
pub(crate) fn confirm(question: &str, yes: bool) -> Result<()> {
    use std::io::IsTerminal;
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        bail!("{question} needs confirmation: pass --yes to run without asking");
    }
    eprint!("{question} [y/N] ");
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if !answer.trim().eq_ignore_ascii_case("y") {
        bail!("cancelled; nothing was changed");
    }
    Ok(())
}

pub(crate) fn cmd_originals(game_dir: &Path, restore: Option<&str>, restore_all: bool, yes: bool) -> Result<()> {
    let kept = install::originals(game_dir)?;
    if let Some(rel) = restore {
        confirm(&format!("Put the original of {rel} back? Its changes leave the history."), yes)?;
        let path = install::restore_original(game_dir, rel)?;
        outln!("Restored {} (its changes are no longer in the history).", path.display());
        return Ok(());
    }
    if restore_all {
        if kept.is_empty() {
            outln!("No game files were changed in place.");
            return Ok(());
        }
        confirm(&format!("Put {} original(s) back? Their changes leave the history.", kept.len()), yes)?;
        for rel in &kept {
            install::restore_original(game_dir, rel)?;
            outln!("Restored {rel}");
        }
        return Ok(());
    }
    if kept.is_empty() {
        outln!("No game files were changed in place.");
    }
    for rel in kept {
        let changed = install::differs_from_original(game_dir, &rel);
        outln!("{rel}  {}", if changed { "changed" } else { "same as the original" });
    }
    Ok(())
}

pub(crate) fn cmd_undo(game_dir: &Path, discard_damaged: bool) -> Result<()> {
    if discard_damaged {
        match install::discard_newest(game_dir)? {
            Some(e) => {
                outln!("Discarded without undoing: {} ({}). Nothing in the game was changed.", e.description, e.archive)
            }
            None => outln!("Nothing to discard."),
        }
        return Ok(());
    }
    match install::undo_last(game_dir)? {
        Some(e) => outln!("Undone: {} ({})", e.description, e.archive),
        None => outln!("Nothing to undo."),
    }
    Ok(())
}

/// Puts an edited text back into the file it came from, or writes the file to `out`.
pub(crate) fn cmd_import_text(
    game_dir: &Path,
    path: &str,
    file: &Path,
    out: Option<&Path>,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    let kind = openrage_app::textfile::TextFile::of(path, true).context(
        "--import works for text tables (.gxt, .gxt2, .nametable), GTA IV placement files (.wpl), \
         animations (.wad), effect lists (.wpfl), path nodes (.nod) and navigation meshes (.wnv), \
         GTA V path nodes (.ynd) and navigation meshes (.ynv), and GTA VI height map and mask tiles (.#hdat, .#msk), \
         animation filters (.#fd) and joint limits (.#jd)",
    )?;
    let text = fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    let original = match rage_mods::resolve(game_dir, path, keys.clone())?.0 {
        Node::ArchiveFile(rpf, id) => rpf.read(id)?,
        Node::Gta4File(a, id) => a.read(id)?,
        Node::Rpf9File(rpf, i) => {
            super::view::register_names(game_dir);
            openrage_app::rpf9::file(&rpf, i)?
        }
        Node::PlainFile(p) => fs::read(p)?,
        _ => bail!("{path} is not a file"),
    };
    let changed = kind.from_text(&text, &original).with_context(|| format!("reading {}", file.display()))?;
    let Some(data) = changed else {
        outln!("No changes.");
        return Ok(());
    };
    if let Some(out) = out {
        fs::write(out, &data)?;
        outln!("Saved {}", out.display());
        return Ok(());
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    cmd_edit(game_dir, path, Op::Set(data), &format!("Edited {name}"), keys)
}
