//! GTA IV cutscenes: `openrage verify --cutscenes` and `openrage cutscene`.

use super::*;

struct Checked {
    sections: usize,
    actors: usize,
    no_model: Vec<String>,
    problems: Vec<String>,
    seconds: f32,
    /// Seconds of sound decoded.
    sound: f32,
    /// Accessories named, and found.
    props: (usize, usize),
    /// Subtitles, and those whose text was found.
    subtitles: (usize, usize),
    /// Effects named, and found in the effect lists.
    effects: (usize, usize),
    unknown_effects: Vec<String>,
}

type EffectLibraries = std::collections::HashMap<String, openrage_app::gta4_effects::Library>;

/// The virtual paths of all cutscenes in the archives.
fn cutscene_paths(starts: &[Gta4Start]) -> Vec<String> {
    let mut cuts: Vec<String> = Vec::new();
    for (prefix, a, dir) in starts {
        vfs::walk_gta4(a, *dir, prefix, &mut |id, p| {
            if !a.entry(id).is_dir() && a.entry(id).name.to_ascii_lowercase().ends_with(".cut") {
                cuts.push(p.to_owned());
            }
        });
    }
    cuts
}

/// The effect lists, once per episode.
fn load_effect_libraries(game_dir: &Path, cuts: &[String]) -> EffectLibraries {
    use openrage_app::gta4_cutscene;
    let mut libraries: EffectLibraries = Default::default();
    for vpath in cuts {
        let episode = gta4_cutscene::episode(vpath).to_owned();
        if let std::collections::hash_map::Entry::Vacant(slot) = libraries.entry(episode) {
            let (lib, problems) = openrage_app::gta4_effects::Library::load(game_dir, slot.key());
            for p in problems {
                outln!("effect list: {p}");
            }
            slot.insert(lib);
        }
    }
    libraries
}

fn check_cutscene(game_dir: &Path, vpath: &str, libraries: &EffectLibraries) -> Result<Checked> {
    use openrage_app::gta4_cutscene;
    let (node, _) = rage_mods::resolve(game_dir, vpath, None)?;
    let Node::Gta4File(a, id) = node else { bail!("not inside a GTA IV archive") };
    let cut = gta4_cutscene::parse(&a.read(id)?)?;
    let animated = gta4_cutscene::animation(game_dir, vpath, &cut)?;
    let actors = cut.actors();
    let no_model = actors
        .iter()
        .filter(|(_, m)| gta4_cutscene::find_model(game_dir, vpath, m).is_none())
        .map(|(_, m)| m.clone())
        .collect();
    let (sound, missing_sound) = gta4_cutscene::audio(game_dir, vpath, &cut);
    let mut props = (0, 0);
    for (key, model) in &actors {
        let chosen = cut.props(key);
        props.0 += chosen.len();
        props.1 += gta4_cutscene::load_props(game_dir, vpath, model, &chosen).len();
    }
    let mut problems = animated.problems;
    problems.extend(missing_sound.into_iter().map(|n| format!("no sound {n}")));
    let library = &libraries[gta4_cutscene::episode(vpath)];
    let placed = cut.effects();
    let unknown_effects: Vec<String> =
        placed.iter().filter(|e| library.find(&e.effect.name).is_none()).map(|e| e.effect.name.clone()).collect();
    Ok(Checked {
        effects: (placed.len(), placed.len() - unknown_effects.len()),
        unknown_effects,
        sections: cut.sections.len(),
        actors: actors.len(),
        no_model,
        problems,
        seconds: cut.duration(),
        sound: sound.map_or(0.0, |p| p.duration_secs()),
        props,
        subtitles: (cut.subtitles.len(), gta4_cutscene::subtitles(game_dir, vpath, &cut).len()),
    })
}

#[derive(Default)]
struct CutTotals {
    ok: usize,
    sections: usize,
    actors: usize,
    seconds: f32,
    no_model: usize,
    problems: usize,
    sound: f32,
    subtitles: (usize, usize),
    silent: Vec<String>,
    props: (usize, usize),
    effects: (usize, usize),
}

impl CutTotals {
    /// Adds one cutscene and prints what is wrong with it.
    fn add(&mut self, vpath: &str, c: &Checked) {
        self.ok += 1;
        self.sections += c.sections;
        self.actors += c.actors;
        self.seconds += c.seconds;
        self.sound += c.sound;
        if c.sound == 0.0 {
            self.silent.push(vpath.rsplit('/').next().unwrap_or(vpath).to_owned());
        }
        self.props = (self.props.0 + c.props.0, self.props.1 + c.props.1);
        self.effects = (self.effects.0 + c.effects.0, self.effects.1 + c.effects.1);
        let mut unknown = c.unknown_effects.clone();
        unknown.dedup();
        if !unknown.is_empty() {
            outln!("{vpath}: effects not in the effect lists: {}", unknown.join(", "));
        }
        self.subtitles = (self.subtitles.0 + c.subtitles.0, self.subtitles.1 + c.subtitles.1);
        self.no_model += c.no_model.len();
        self.problems += c.problems.len();
        if !c.no_model.is_empty() {
            outln!("{vpath}: no model for {}", c.no_model.join(", "));
        }
        for p in &c.problems {
            outln!("{vpath}: {p}");
        }
    }
}

fn print_cutscene_summary(t: &CutTotals, cutscenes: usize, errors: usize, started: Instant) {
    if !t.silent.is_empty() {
        outln!("{} cutscenes without sound: {}", t.silent.len(), t.silent.join(", "));
    }
    let CutTotals { ok, sections, actors, no_model, problems, .. } = t;
    outln!(
        "{cutscenes} cutscenes ({ok} read, {:.0} minutes, {:.0} minutes of sound), {sections} sections, {actors} actors, \
         {no_model} without a model, {} of {} accessories found, {} of {} effects found, \
         {} subtitles shown ({} named), {problems} clips, dictionaries or sounds missing, \
         {errors} errors ({:.1}s)",
        t.seconds / 60.0,
        t.sound / 60.0,
        t.props.1,
        t.props.0,
        t.effects.1,
        t.effects.0,
        t.subtitles.1,
        t.subtitles.0,
        started.elapsed().as_secs_f32()
    );
}

/// Reads every GTA IV cutscene (`.cut`): parses it, puts its animation
/// together from the dictionaries next to it and looks for its models.
pub(crate) fn cmd_verify_gta4_cutscenes(game_dir: &Path, within: &str) -> Result<()> {
    let (starts, mut errors) = gta4_starts(game_dir, within)?;
    let started = Instant::now();
    let cuts = cutscene_paths(&starts);
    let libraries = load_effect_libraries(game_dir, &cuts);
    let results: Vec<(String, Result<Checked>)> =
        cuts.par_iter().map(|vpath| (vpath.clone(), check_cutscene(game_dir, vpath, &libraries))).collect();
    let mut totals = CutTotals::default();
    for (vpath, r) in results {
        match r {
            Ok(c) => totals.add(&vpath, &c),
            Err(e) => errors.push(format!("{vpath}: {e:#}")),
        }
    }
    print_failures(&errors, 50);
    print_cutscene_summary(&totals, cuts.len(), errors.len(), started);
    if !errors.is_empty() {
        bail!("{} cutscenes could not be read", errors.len());
    }
    Ok(())
}

/// Shows a GTA IV cutscene: sections, cast with models and clips, subtitles.
pub(crate) fn cmd_gta4_cutscene(game_dir: &Path, vpath: &str, load_models: bool, map: Option<f32>) -> Result<()> {
    use openrage_app::gta4_cutscene;
    let started = Instant::now();
    let scene = gta4_cutscene::load(game_dir, vpath)?;
    print_cutscene_overview(&scene);
    print_cutscene_cast(&scene);
    print_cutscene_wardrobe(game_dir, vpath, &scene);
    print_cutscene_sound_and_subtitles(&scene);
    print_cutscene_effects(&scene);
    outln!("({:.2}s)", started.elapsed().as_secs_f32());
    if load_models {
        load_cutscene_models(game_dir, &scene);
    }
    if let Some(radius) = map {
        print_cutscene_map(game_dir, vpath, &scene, radius)?;
    }
    Ok(())
}

type Scene = openrage_app::gta4_cutscene::Scene;

fn print_cutscene_overview(scene: &Scene) {
    let cut = &scene.cut;
    outln!(
        "{:.1} seconds in {} sections, {} actors, {} subtitles ({} with text, table {})",
        cut.duration(),
        cut.sections.len(),
        scene.cutscene.actors.len(),
        cut.subtitles.len(),
        scene.subtitles.len(),
        cut.text_table.as_deref().unwrap_or("-")
    );
    for (n, s) in cut.sections.iter().enumerate() {
        outln!(
            "section {n}: {}.wad, {:.1}s, camera {}, at ({:.1}, {:.1}, {:.1}) turned {:.0}°, {} models",
            s.anim.to_ascii_lowercase(),
            s.duration,
            s.camera.as_deref().unwrap_or("-"),
            s.offset[0],
            s.offset[1],
            s.offset[2],
            s.orient,
            s.models.len()
        );
    }
}

/// The cast with the model and the clip of each, then what is missing.
fn print_cutscene_cast(scene: &Scene) {
    let dict = &scene.animated.dict;
    for ((actor, location), clip) in scene.cutscene.actors.iter().zip(&scene.models).zip(&dict.clips) {
        let shown = clip.parts.iter().filter(|p| !dict.animations[p.animation].tracks.is_empty()).count();
        let model = match location {
            Some(l) => match &l.source {
                openrage_app::gta4::ModelSource::File(v) => v.clone(),
                openrage_app::gta4::ModelSource::Member { dictionary, hash } => format!("{dictionary} #{hash:08x}"),
            },
            None => "(no model found)".into(),
        };
        outln!("  {:<8} {:<24} in {shown}/{} sections  {model}", actor.kind.label(), actor.name, clip.parts.len());
    }
    for p in &scene.animated.problems {
        outln!("missing: {p}");
    }
}

/// Accessories and outfit changes of the cast.
fn print_cutscene_wardrobe(game_dir: &Path, vpath: &str, scene: &Scene) {
    for (actor, props) in scene.cutscene.actors.iter().zip(&scene.props) {
        if !props.is_empty() {
            let loaded = openrage_app::gta4_cutscene::load_props(game_dir, vpath, &actor.name, props);
            let names: Vec<String> = props.iter().filter_map(|p| p.name()).collect();
            outln!("  {} wears {} ({} of {} found)", actor.name, names.join(", "), loaded.len(), props.len());
        }
    }
    for (actor, changes) in scene.cutscene.actors.iter().zip(&scene.outfit_changes) {
        if !changes.is_empty() {
            let at: Vec<String> = changes.iter().map(|(t, _)| format!("{t:.1}s")).collect();
            outln!("  {} changes outfit at {}", actor.name, at.join(", "));
        }
    }
}

fn print_cutscene_sound_and_subtitles(scene: &Scene) {
    match &scene.audio {
        Some(pcm) => outln!("sound: {:.1}s, {} Hz", pcm.duration_secs(), pcm.sample_rate),
        None => outln!("sound: none"),
    }
    for name in &scene.missing_audio {
        outln!("missing: sound {name}");
    }
    for (start, end, text) in scene.subtitles.iter().take(5) {
        outln!("  {start:7.2}–{end:7.2}s  {}", text.replace('\n', " / "));
    }
    if scene.subtitles.len() > 5 {
        outln!("  … {} more subtitles", scene.subtitles.len() - 5);
    }
}

fn print_cutscene_effects(scene: &Scene) {
    if scene.effects.is_empty() {
        return;
    }
    let found = scene.effects.iter().filter(|e| scene.effect_library.find(&e.effect.name).is_some()).count();
    outln!("{} effects, {found} found in the effect lists", scene.effects.len());
    let mut seen = std::collections::BTreeMap::<String, usize>::new();
    for e in &scene.effects {
        *seen.entry(e.effect.name.clone()).or_default() += 1;
    }
    for (name, n) in &seen {
        let state = if scene.effect_library.find(name).is_some() { "" } else { "  (not found)" };
        outln!("  {n:4}× {name}{state}");
    }
    for p in &scene.effect_problems {
        outln!("problem: effect list {p}");
    }
}

/// Loads the model of every actor and reports what the people with an outfit wear.
fn load_cutscene_models(game_dir: &Path, scene: &Scene) {
    use openrage_app::gta4_cutscene;
    let started = Instant::now();
    let loaded: Vec<Result<openrage_app::models::LoadedModel>> = scene
        .models
        .par_iter()
        .zip(&scene.cutscene.actors)
        .zip(&scene.outfits)
        .filter_map(|((l, a), outfit)| Some(gta4_cutscene::load_model(game_dir, &a.name, l.as_ref()?, outfit)))
        .collect();
    // What the people with an outfit wear.
    let dressed = scene.models.iter().zip(&scene.cutscene.actors).zip(&scene.outfits).filter(|((l, _), _)| l.is_some());
    for (((_, actor), outfit), model) in dressed.zip(&loaded) {
        let Ok(model) = model else { continue };
        if outfit.is_empty() {
            continue;
        }
        let shown: Vec<String> = model
            .parts
            .iter()
            .filter(|p| p.visible)
            .map(|p| {
                let d = &model.drawables[p.drawable].1;
                let diffuse =
                    d.shaders.iter().flat_map(|s| &s.textures).find(|t| t.to_ascii_lowercase().contains("_diff_"));
                format!("{} ({})", p.name, diffuse.map_or("-", |t| t.as_str()))
            })
            .collect();
        outln!("  {} wears {}", actor.name, shown.join(", "));
    }
    let textures: usize =
        loaded.iter().flatten().map(|m| m.external.iter().map(|(_, d)| d.textures.len()).sum::<usize>()).sum();
    for e in loaded.iter().filter_map(|r| r.as_ref().err()) {
        outln!("FAIL {e:#}");
    }
    outln!(
        "{} of {} models loaded, {textures} textures ({:.2}s)",
        loaded.iter().filter(|r| r.is_ok()).count(),
        loaded.len(),
        started.elapsed().as_secs_f32()
    );
}

/// The map objects around the sections of the cutscene.
fn print_cutscene_map(game_dir: &Path, vpath: &str, scene: &Scene, radius: f32) -> Result<()> {
    let started = Instant::now();
    let cut = &scene.cut;
    let centres: Vec<[f32; 3]> = cut.sections.iter().map(|s| s.offset).collect();
    let remove: Vec<([f32; 3], String)> = cut.sections.iter().flat_map(|s| s.remove.iter().cloned()).collect();
    let episode = openrage_app::gta4_cutscene::episode(vpath);
    let around = openrage_app::gta4::load_objects_near(game_dir, episode, &centres, radius, &remove, &|_, _| {})?;
    outln!(
        "map: {} objects, {} models, {} without a model, {} removed by the cutscene ({:.2}s)",
        around.objects,
        around.models.len(),
        around.missing.iter().map(|(_, n)| n).sum::<usize>(),
        remove.len(),
        started.elapsed().as_secs_f32()
    );
    Ok(())
}
