//! `openrage verify` of single formats: each file read, counted and checked on its own.

use super::*;

check_stats! {
    MediaCounts {
        movies: usize,
        videos: usize,
        seconds: f32,
        exports: usize,
    }
}

/// A Bink video decodes its first second; a Scaleform movie lists its exports.
fn check_media(a: &Rpf7, id: EntryId, p: &str, c: &mut MediaCounts) {
    use rage_formats::media;
    let name = a.entry(id).name.to_ascii_lowercase();
    if !media::is_media(&name) {
        return;
    }
    if let Err(e) = a.read(id).map_err(anyhow::Error::from).and_then(|d| decode_media(&d, c)) {
        c.errors.push(format!("{p}: {e:#}"));
    }
}

fn decode_media(d: &[u8], c: &mut MediaCounts) -> Result<()> {
    if rage_formats::bink::is_bink(d) {
        let mut player = rage_formats::bink::Player::new(d)?;
        let first_second = player.video.frames_per_second().ceil() as usize;
        for _ in 0..player.video.frames().min(first_second) {
            player.advance()?;
        }
        c.videos += 1;
        c.seconds += player.video.duration() as f32;
    } else {
        let g = rage_formats::media::gfx(d)?;
        // The Flash file it is exported as must give the same movie again.
        let swf = rage_formats::media::gfx_to_swf(d)?;
        if rage_formats::media::swf_to_gfx(&swf, d)? != d {
            bail!("its .swf does not give the movie back");
        }
        c.movies += 1;
        c.exports += g.exports.len();
    }
    Ok(())
}

pub(crate) fn cmd_verify_media(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let starts = archive_roots(game_dir, within, keys)?;
    let started = Instant::now();
    let (t, errors) =
        check_entries(&starts, |e| rage_formats::media::is_media(&e.name.to_ascii_lowercase()), check_media);
    print_failures(&errors, 30);
    outln!(
        "{} Scaleform movies ({} exported symbols), each the same after .swf and back, {} Bink videos ({:.1} min); {} errors ({:.1}s)",
        t.movies,
        t.exports,
        t.videos,
        t.seconds / 60.0,
        errors.len(),
        started.elapsed().as_secs_f32()
    );
    fail_on_errors(&errors)
}

check_stats! {
    ScriptCounts {
        files: usize,
        current: usize,
        classic: usize,
        instructions: usize,
        code: usize,
    }
}

fn check_script(a: &Rpf7, id: EntryId, p: &str, c: &mut ScriptCounts) {
    use rage_formats::ysc;
    if !a.entry(id).name.to_ascii_lowercase().ends_with(".ysc") {
        return;
    }
    c.files += 1;
    let s = match parse_resource(a, id, ysc::parse) {
        Ok(s) => s,
        Err(e) => return c.errors.push(format!("{p}: {e:#}")),
    };
    let Some(t) = s.table else {
        let why = s.check().err().map(|e| e.to_string()).unwrap_or_default();
        return c.errors.push(format!("{p}: no opcode table fits ({why})"));
    };
    if t == ysc::Table::Current {
        c.current += 1;
    } else {
        c.classic += 1;
    }
    c.instructions += s.check().unwrap_or(0);
    c.code += s.code.len();
}

pub(crate) fn cmd_verify_scripts(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let starts = archive_roots(game_dir, within, keys)?;
    let started = Instant::now();
    let (t, errors) = check_entries(&starts, |e| has_extension(&e.name, &[".ysc"]), check_script);
    print_failures(&errors, 30);
    outln!(
        "{} scripts ({} current opcode table, {} classic), {} instructions, {} of code; {} errors ({:.1}s)",
        t.files,
        t.current,
        t.classic,
        t.instructions,
        human(t.code as u64),
        errors.len(),
        started.elapsed().as_secs_f32()
    );
    fail_on_errors(&errors)
}

check_stats! {
    PathCounts {
        files: usize,
        nodes: usize,
        links: usize,
        points: usize,
        duration: f32,
        skipped: usize,
        written: usize,
        older: usize,
    }
}

fn check_path_file(a: &Rpf7, id: EntryId, p: &str, c: &mut PathCounts) {
    use rage_formats::paths;
    let name = a.entry(id).name.to_ascii_lowercase();
    if !has_xml_form(&name) {
        return;
    }
    c.files += 1;
    match check_xml_form(a, id, &name) {
        Ok(_) => c.written += 1,
        // A leftover of an older version of the game, which says so when it is opened.
        Err(_) if a.read(id).ok().and_then(|file| rage_resource::old_form(&file)).is_some() => c.older += 1,
        Err(e) => c.errors.push(format!("{p}: writing: {e:#}")),
    }
    if !paths::is_path_file(&name) {
        return;
    }
    let ext = name.rsplit('.').next().unwrap_or_default().to_owned();
    let (d, s) = match parse_resource(a, id, |r| paths::parse(r, &ext)) {
        Ok(parsed) => parsed,
        Err(e) => return c.errors.push(format!("{p}: {e:#}")),
    };
    c.nodes += s.nodes + s.polygons;
    c.links += s.links;
    c.points += s.points;
    c.duration += s.duration;
    c.skipped += s.skipped;
    if out_of_the_map(&d) {
        c.errors.push(format!("{p}: positions out of the map"));
    }
}

/// Whether the file called `name` turns into XML and back: paths, and the resources of [`rage_formats::forms`].
fn has_xml_form(name: &str) -> bool {
    rage_formats::paths::is_path_file(name) || rage_formats::forms::Kind::of(name).is_some()
}

/// Writes a file anew from its XML, unchanged and edited; gives how much it holds.
fn check_xml_form(a: &Rpf7, id: EntryId, name: &str) -> Result<usize> {
    use openrage_app::forms;
    match rage_formats::forms::Kind::of(name) {
        Some(kind) if kind.is_plain() => forms::check(kind, &rage_formats::forms::plain_file(&a.read(id)?), false),
        Some(kind) => forms::check(kind, &a.read_resource(id)?, false),
        None if name.ends_with(".ynd") => parse_resource(a, id, rage_formats::ynd::check),
        None => parse_resource(a, id, rage_formats::ynv::check),
    }
}

/// Whether a position of the meshes is not finite or far outside the map.
fn out_of_the_map(d: &rage_formats::drawable::Drawable) -> bool {
    d.meshes.iter().flat_map(|m| &m.positions).any(|p| p.iter().any(|v| !v.is_finite() || v.abs() > 20000.0))
}

pub(crate) fn cmd_verify_paths(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let starts = archive_roots(game_dir, within, keys)?;
    let started = Instant::now();
    let (t, errors) = check_entries(&starts, |e| has_xml_form(&e.name.to_ascii_lowercase()), check_path_file);
    print_failures(&errors, 30);
    outln!(
        "{} path and nav mesh files, {} nodes and polygons, {} links, {} recorded points ({:.1} h of vehicle recordings, {} implausible points skipped); {} files converted to XML and back, {} of an older form not read; {} errors ({:.1}s)",
        t.files,
        t.nodes,
        t.links,
        t.points,
        t.duration / 3600.0,
        t.skipped,
        t.written,
        t.older,
        errors.len(),
        started.elapsed().as_secs_f32()
    );
    fail_on_errors(&errors)
}

check_stats! {
    CollisionFileCounts {
        files: usize,
        dictionaries: usize,
        older: usize,
        bounds: usize,
        triangles: usize,
        primitives: usize,
    }
}

fn check_collision_file(a: &Rpf7, id: EntryId, p: &str, c: &mut CollisionFileCounts) {
    let name = a.entry(id).name.to_ascii_lowercase();
    if name.ends_with(".ybd") {
        return check_collision_dictionary(a, id, p, c);
    }
    if !name.ends_with(".ybn") {
        return;
    }
    c.files += 1;
    match parse_resource(a, id, rage_formats::ybn::parse) {
        Ok((_, s)) => {
            c.bounds += s.bounds;
            c.triangles += s.triangles;
            c.primitives += s.primitives;
        }
        Err(e) => c.errors.push(format!("{p}: {e:#}")),
    }
}

fn check_collision_dictionary(a: &Rpf7, id: EntryId, p: &str, c: &mut CollisionFileCounts) {
    match parse_resource(a, id, rage_formats::ybd::parse) {
        Ok(bounds) => {
            c.dictionaries += 1;
            for (_, _, s) in bounds {
                c.bounds += s.bounds;
                c.triangles += s.triangles;
                c.primitives += s.primitives;
            }
        }
        Err(_) if a.read(id).ok().and_then(|file| rage_resource::old_form(&file)).is_some() => c.older += 1,
        Err(e) => c.errors.push(format!("{p}: {e:#}")),
    }
}

pub(crate) fn cmd_verify_collisions(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let starts = archive_roots(game_dir, within, keys)?;
    let started = Instant::now();
    let (t, errors) = check_entries(&starts, |e| has_extension(&e.name, &[".ybn", ".ybd"]), check_collision_file);
    print_failures(&errors, 30);
    outln!(
        "{} collision files and {} dictionaries ({} more of an older form not read), {} bounds, {} triangles, {} primitives; {} errors ({:.1}s)",
        t.files,
        t.dictionaries,
        t.older,
        t.bounds,
        t.triangles,
        t.primitives,
        errors.len(),
        started.elapsed().as_secs_f32()
    );
    fail_on_errors(&errors)
}

check_stats! {
    ParticleCounts {
        files: usize,
        effects: usize,
        textures: usize,
        models: usize,
        triangles: usize,
    }
}

fn check_particles(a: &Rpf7, id: EntryId, p: &str, c: &mut ParticleCounts) {
    if !a.entry(id).name.to_ascii_lowercase().ends_with(".ypt") {
        return;
    }
    c.files += 1;
    match parse_resource(a, id, rage_formats::ypt::parse) {
        Ok(d) => c.add(p, &d),
        Err(e) => c.errors.push(format!("{p}: {e:#}")),
    }
}

impl ParticleCounts {
    /// Counts a dictionary read; its problems and those of its textures make an error.
    fn add(&mut self, p: &str, d: &rage_formats::ypt::ParticleDictionary) {
        self.effects += d.effects.len();
        self.textures += d.textures.as_ref().map_or(0, |t| t.textures.len());
        self.models += d.drawables.len();
        self.triangles += d.drawables.iter().map(|(_, m)| m.triangle_count()).sum::<usize>();
        let bad_tex = d.textures.as_ref().map_or(0, |t| t.errors.len());
        if !d.errors.is_empty() || bad_tex > 0 {
            self.errors.push(format!("{p}: {} {bad_tex} texture errors", d.errors.join("; ")));
        }
    }
}

pub(crate) fn cmd_verify_particles(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let starts = archive_roots(game_dir, within, keys)?;
    let started = Instant::now();
    let (t, errors) = check_entries(&starts, |e| has_extension(&e.name, &[".ypt"]), check_particles);
    print_failures(&errors, 30);
    outln!(
        "{} particle dictionaries, {} effects, {} textures, {} models ({} triangles); {} errors ({:.1}s)",
        t.files,
        t.effects,
        t.textures,
        t.models,
        t.triangles,
        errors.len(),
        started.elapsed().as_secs_f32()
    );
    fail_on_errors(&errors)
}

check_stats! {
    TextCounts {
        files: usize,
        entries: usize,
        relaid: usize,
        lists: usize,
        steps: usize,
    }
}

/// A text table converts to text and back to the same bytes, or at least says the same.
fn check_text_table(a: &Rpf7, id: EntryId, p: &str, c: &mut TextCounts) {
    use openrage_app::texttable::{self, Kind};
    let name = &a.entry(id).name;
    if is_streaming_list(name) {
        return match a.read(id).map_err(anyhow::Error::from).and_then(|data| check_streaming_list(&data)) {
            Ok(steps) => {
                c.lists += 1;
                c.steps += steps;
            }
            Err(e) => c.errors.push(format!("{p}: {e:#}")),
        };
    }
    let Some(kind) = Kind::of(name) else { return };
    c.files += 1;
    let result = a.read(id).map_err(anyhow::Error::from).and_then(|data| {
        let (text, n) = texttable::to_text(kind, &data)?;
        let back = texttable::from_text(kind, &text)?;
        // (A table of a mod may have its labels in another order; written anew they are sorted.)
        if back != data {
            anyhow::ensure!(texttable::same_content(kind, &data, &back)?, "converting back changes what the file says");
            c.relaid += 1;
        }
        Ok(n)
    });
    match result {
        Ok(n) => c.entries += n,
        Err(e) => c.errors.push(format!("{p}: {e:#}")),
    }
}

fn is_streaming_list(name: &str) -> bool {
    has_extension(name, &[".srl"])
}

/// A streaming list converts to text and back to the same bytes, and a text with one step more gives a file that
/// says just that. Gives the steps.
fn check_streaming_list(data: &[u8]) -> Result<usize> {
    let form = openrage_app::gta4::TextForm::Streaming;
    let (text, steps) = form.to_text(None, data)?;
    if form.from_text(&text, data)?.is_some() {
        bail!("converting back changes the file");
    }
    let longer = match text.contains("</Frames>") {
        true => text.replacen("</Frames>", "<Item/></Frames>", 1),
        false => {
            let count = format!("\nsteps {steps}\n");
            text.replacen(&count, &format!("\nsteps {}\n", steps + 1), 1)
                + &format!("\nstep {steps}\n  load 0x0000abcd\n")
        }
    };
    let new = form.from_text(&longer, data)?.context("a step more went unnoticed")?;
    let (back, more) = form.to_text(None, &new)?;
    if back != longer || more != steps + 1 {
        bail!("a step more does not read back");
    }
    Ok(steps)
}

pub(crate) fn cmd_verify_text(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let starts = archive_roots(game_dir, within, keys)?;
    let started = Instant::now();
    let wanted =
        |e: &rage_rpf::Entry| openrage_app::texttable::Kind::of(&e.name).is_some() || is_streaming_list(&e.name);
    let (t, errors) = check_entries(&starts, wanted, check_text_table);
    print_failures(&errors, 30);
    outln!(
        "{} text tables ({} with the labels in another order), {} strings and names; {} streaming lists, {} steps; {} errors ({:.1}s)",
        t.files,
        t.relaid,
        t.entries,
        t.lists,
        t.steps,
        errors.len(),
        started.elapsed().as_secs_f32()
    );
    fail_on_errors(&errors)
}

check_stats! {
    AudioCounts {
        files: usize,
        sounds: usize,
        secs: f64,
        encrypted: usize,
        not_audio: usize,
    }
}

/// Decodes every sound of an audio container (or its one multi-channel stream).
fn decode_awc(d: Vec<u8>, keys: Option<&GtaVKeys>, c: &mut AudioCounts) -> Result<Vec<rage_formats::awc::Pcm>> {
    let awc = openrage_app::audio::parse(d, keys)?;
    if awc.encrypted || awc.flags & 0xA != 0 {
        c.encrypted += 1;
    }
    let pcms = if awc.stream_format.is_some() {
        vec![awc.decode_stream()?]
    } else {
        (0..awc.sounds.len()).map(|i| awc.decode_sound(i)).collect::<Result<Vec<_>, _>>()?
    };
    Ok(pcms)
}

fn check_audio(a: &Rpf7, id: EntryId, p: &str, keys: Option<&GtaVKeys>, c: &mut AudioCounts) {
    c.files += 1;
    match a.read(id).map_err(anyhow::Error::from).and_then(|d| decode_awc(d, keys, c)) {
        Ok(pcms) => {
            c.sounds += pcms.len();
            c.secs += pcms.iter().map(|p| p.duration_secs() as f64).sum::<f64>();
        }
        // A few files only share the extension (e.g. shader caches).
        Err(e)
            if matches!(e.downcast_ref::<rage_formats::awc::AwcError>(), Some(rage_formats::awc::AwcError::NotAwc)) =>
        {
            c.files -= 1;
            c.not_audio += 1;
        }
        Err(e) => c.errors.push(format!("{p}: {e:#}")),
    }
}

pub(crate) fn cmd_verify_audio(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let starts = archive_roots(game_dir, within, keys.clone())?;
    let started = Instant::now();
    let (t, errors) = check_entries(
        &starts,
        |e| openrage_app::audio::is_audio(&e.name),
        |a, id, p, c| check_audio(a, id, p, keys.as_deref(), c),
    );
    print_failures(&errors, 40);
    outln!(
        "{} audio containers ({} encrypted, {} other .awc files skipped), {} sounds, {:.1} hours of audio, {} errors ({:.1}s)",
        t.files,
        t.encrypted,
        t.not_audio,
        t.sounds,
        t.secs / 3600.0,
        errors.len(),
        started.elapsed().as_secs_f32()
    );
    fail_on_errors(&errors)
}

check_stats! {
    ModelCounts {
        models: usize,
        triangles: usize,
    }
}

/// The drawables of a model file: a dictionary's, a fragment's with its children's, or the one.
fn parse_drawables(r: &rage_resource::Resource, name: &str) -> Result<Vec<rage_formats::drawable::Drawable>, String> {
    use rage_formats::drawable;
    let r = if name.ends_with(".ydd") {
        drawable::parse_ydd(r).map(|v| v.into_iter().map(|(_, d)| d).collect::<Vec<_>>())
    } else if name.ends_with(".yft") {
        drawable::parse_fragment(r)
            .map(|f| std::iter::once(f.drawable).chain(f.children.into_iter().map(|c| c.drawable)).collect())
    } else {
        drawable::parse_ydr(r).map(|d| vec![d])
    };
    r.map_err(|e| e.to_string())
}

pub(crate) fn cmd_verify_models(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let starts = archive_roots(game_dir, within, keys)?;
    let started = Instant::now();
    let (t, errors) = check_entries(
        &starts,
        |e| has_extension(&e.name, &MODEL_EXTENSIONS) && e.resource_version().is_some(),
        |a, id, p, c: &mut ModelCounts| {
            let n = a.entry(id).name.to_ascii_lowercase();
            c.models += 1;
            match a.read_resource(id).map_err(|e| e.to_string()).and_then(|r| parse_drawables(&r, &n)) {
                Ok(ds) => c.triangles += ds.iter().map(|d| d.triangle_count()).sum::<usize>(),
                Err(e) => c.errors.push(format!("{p}: {e}")),
            }
        },
    );
    print_failures(&errors, 40);
    outln!(
        "{} models, {} triangles, {} errors ({:.1}s)",
        t.models,
        t.triangles,
        errors.len(),
        started.elapsed().as_secs_f32()
    );
    fail_on_errors(&errors)
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ")
}
