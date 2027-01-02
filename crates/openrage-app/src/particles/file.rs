//! A particle file of any game as its editor shows it: effects, their parts and the curves of each part. What can
//! be changed is changed at once, and read again from the changed file.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use rage_formats::particles::{EffectList, Key, Keyframes, ParticleKind, prop};
use rage_formats::ypt_edit::{Kind, Ypt};
use rage_formats::ypt_model::{self, Effect, KeyframeList, ParticleModel};
use rage_formats::ypt_script;
use rage_formats::ytd::TextureDictionary;
use rage_formats::{pt6, wpfl};
use rage_resource::{Resource, ResourceError};

use super::{Image, Library};
use crate::gta6::forms;

/// Which of a part's two rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// What the particles look like and how they move.
    Particle,
    /// How they are made.
    Emitter,
}

impl Side {
    /// The word for it in the text forms.
    fn word(self) -> &'static str {
        match self {
            Side::Particle => "particle",
            Side::Emitter => "emitter",
        }
    }
}

/// A curve of a rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    pub name: String,
    /// Which of the rule's curves of this name.
    pub index: usize,
    pub keys: Vec<Key>,
}

/// A part of an effect: the names of what it shows and of what makes that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub particle: Option<String>,
    pub emitter: Option<String>,
}

/// An effect to be played: the first of the first list.
pub struct Preview {
    pub library: Library,
    /// Some of its emitters make as many particles as the game tells them, by speed or the like: here just a few.
    pub guessed: bool,
}

/// An opened particle file.
pub struct ParticleFile {
    game: Contents,
    /// Those of the file, then those of the file it borrows from.
    textures: Vec<TextureDictionary>,
    /// Textures already decoded; `None` for those that are not in the file.
    decoded: HashMap<String, Option<Arc<Image>>>,
    stand_in: Arc<Image>,
}

enum Contents {
    /// GTA IV's `.wpfl`: resource, page flags, what it holds.
    Gta4 { res: Resource, flags: u32, list: EffectList },
    /// GTA V's `.ypt`.
    Gta5 { res: Resource, flags: (u32, u32), model: ParticleModel },
    /// Red Dead Redemption 2's `.ypt`, with the file it was.
    Rdr2 { original: Vec<u8>, ypt: Box<Ypt>, model: ParticleModel },
    /// GTA VI's `.#pt`, with the file it was.
    Gta6 { original: Vec<u8>, res: Resource, model: ParticleModel },
}

impl ParticleFile {
    /// Opens the whole resource file `data` (GTA VI's as Extract saves it, see [`crate::gta6::install::read_file`]).
    pub fn open(data: Vec<u8>) -> Result<Self> {
        let (game, textures) = match data.get(..4) {
            Some(b"RSC\x05") => open_gta4(&data)?,
            Some(b"RSC7") => open_gta5(&data)?,
            Some(b"RSC8") => (open_rdr2(data)?, None),
            _ => (open_gta6(data)?, None),
        };
        let textures = textures.into_iter().collect();
        Ok(Self { game, textures, decoded: HashMap::new(), stand_in: Arc::new(Image::spot()) })
    }

    /// The file beside this one, called `path`, whose textures its particles use as well: GTA V's small files show
    /// those of `core.ypt`.
    pub fn borrows_from(&self, path: &str) -> Option<String> {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let other = matches!(self.game, Contents::Gta5 { .. }) && !name.eq_ignore_ascii_case(CORE);
        other.then(|| if folder.is_empty() { CORE.to_owned() } else { format!("{folder}/{CORE}") })
    }

    /// Takes the textures of another particle file of GTA V for those that are not in this one.
    pub fn borrow_textures(&mut self, data: &[u8]) -> Result<()> {
        let (res, _) = crate::textfile::gta5_particles(data)?;
        self.textures.extend(rage_formats::ypt::parse(&res)?.textures);
        self.decoded.clear();
        Ok(())
    }

    /// The effects: names and numbers of parts.
    pub fn effects(&self) -> Vec<(&str, usize)> {
        match &self.game {
            Contents::Gta4 { list, .. } => list.effects.iter().map(|e| (e.name.as_str(), e.events.len())).collect(),
            Contents::Gta5 { model, .. } | Contents::Rdr2 { model, .. } | Contents::Gta6 { model, .. } => {
                model.effects.iter().map(|e| (e.name.as_str(), e.events.len())).collect()
            }
        }
    }

    pub fn parts(&self, effect: usize) -> Vec<Part> {
        match &self.game {
            Contents::Gta4 { list, .. } => {
                let events = list.effects.get(effect).map(|e| e.events.as_slice()).unwrap_or_default();
                let part = |e: &wpfl::EffectEvent| Part {
                    particle: list.particles.get(e.particle).map(|p| p.name.clone()),
                    emitter: list.emitters.get(e.emitter).map(|m| m.name.clone()),
                };
                events.iter().map(part).collect()
            }
            Contents::Gta5 { model, .. } | Contents::Rdr2 { model, .. } | Contents::Gta6 { model, .. } => {
                let events = model.effects.get(effect).map(|e| e.events.as_slice()).unwrap_or_default();
                let part = |e: &ypt_model::Event| Part {
                    particle: e.particle.and_then(|p| model.particles.get(p)).map(|p| p.name.clone()),
                    emitter: e.emitter.and_then(|m| model.emitters.get(m)).map(|m| m.name.clone()),
                };
                events.iter().map(part).collect()
            }
        }
    }

    /// The name of a part's rule.
    pub fn rule(&self, effect: usize, part: usize, side: Side) -> Option<String> {
        let part = self.parts(effect).into_iter().nth(part)?;
        match side {
            Side::Particle => part.particle,
            Side::Emitter => part.emitter,
        }
    }

    /// The curves of a part's rule that have points.
    pub fn curves(&self, effect: usize, part: usize, side: Side) -> Vec<Curve> {
        let named: Vec<(String, Vec<Key>)> = match &self.game {
            Contents::Gta4 { res, .. } => {
                let rule = self.rule(effect, part, side).unwrap_or_default();
                let curves = wpfl::text::curves(res, side.word(), &rule).unwrap_or_default();
                curves.into_iter().map(|(name, curve)| (name, curve.0)).collect()
            }
            Contents::Gta5 { model, .. } | Contents::Rdr2 { model, .. } | Contents::Gta6 { model, .. } => {
                let lists = rule_lists(model, effect, part, side);
                lists.into_iter().map(|l| (l.name.clone(), l.keys.clone())).collect()
            }
        };
        let mut seen: HashMap<String, usize> = HashMap::new();
        let curves = named.into_iter().filter(|(_, keys)| !keys.is_empty()).map(|(name, keys)| {
            let next = seen.entry(name.clone()).or_default();
            *next += 1;
            Curve { name, index: *next - 1, keys }
        });
        curves.collect()
    }

    /// The rule a changed curve is of, if the curve can be changed like that.
    fn changed_rule(&self, effect: usize, part: usize, side: Side, curve: &Curve) -> Result<String> {
        ensure!(self.curves(effect, part, side).iter().any(|c| c.is_like(curve)), "the list changed");
        ensure!(curve.keys.is_sorted_by(|a, b| a.time <= b.time), "the times of a curve have to rise");
        self.rule(effect, part, side).context("nothing is selected")
    }

    /// Changes a curve of a part's rule.
    pub fn set(&mut self, effect: usize, part: usize, side: Side, curve: &Curve) -> Result<()> {
        let rule = self.changed_rule(effect, part, side, curve)?;
        match &mut self.game {
            Contents::Gta4 { res, flags, list } => {
                let file = wpfl::text::from_text(res, *flags, &gta4_text(side, &rule, curve))?;
                file.map(|file| read_gta4(&file).map(|read| (*res, *flags, *list) = read)).transpose()?;
            }
            Contents::Gta5 { res, model, .. } => {
                set_points(res, model, &set_line(side, &rule, curve), ypt_model::parse)?;
            }
            Contents::Rdr2 { ypt, model, .. } => {
                let line = set_line(side, &rule, curve);
                ypt_script::run_line(ypt, &line).context(line)?;
                *model = ypt_model::parse(&ypt.to_resource())?;
            }
            Contents::Gta6 { res, model, .. } => {
                set_points(res, model, &set_line(side, &rule, curve), pt6::model)?;
            }
        }
        Ok(())
    }

    /// Whether effects can be copied under a new name.
    pub fn copies(&self) -> bool {
        matches!(self.game, Contents::Rdr2 { .. })
    }

    /// Copies an effect with all its parts, and gives the number of the copy.
    pub fn copy(&mut self, effect: usize, new: &str) -> Result<usize> {
        ensure!(!new.is_empty() && !new.contains(char::is_whitespace), "give a name without spaces");
        let Contents::Rdr2 { ypt, model, .. } = &mut self.game else { bail!("effects of this game cannot be copied") };
        let effect = model.effects.get(effect).context("no effect selected")?;
        let repoint = copy_parts(ypt, model, effect, new)?;
        ypt.clone_effect(&effect.name, new, &repoint)?;
        *model = ypt_model::parse(&ypt.to_resource())?;
        model.effects.iter().position(|e| e.name == new).context("the copy is not in the file")
    }

    /// The effect alone with its textures.
    pub fn preview(&mut self, effect: usize) -> Preview {
        let mut shown = match &self.game {
            Contents::Gta4 { list, .. } => EffectList {
                effects: list.effects.get(effect).cloned().into_iter().collect(),
                emitters: list.emitters.clone(),
                particles: list.particles.clone(),
                ..Default::default()
            },
            Contents::Gta5 { model, .. } | Contents::Rdr2 { model, .. } | Contents::Gta6 { model, .. } => {
                model.effect_list(effect)
            }
        };
        let guessed = with_rates(&mut shown);
        with_sizes(&mut shown);
        let mut library = Library { stand_in: Some(Arc::clone(&self.stand_in)), ..Default::default() };
        for event in shown.effects.iter().flat_map(|e| &e.events) {
            let Some(name) = &shown.particles[event.particle].texture else { continue };
            if let Some(image) = self.texture(name) {
                library.add_texture(name, image);
            }
        }
        library.lists.push(shown);
        Preview { library, guessed }
    }

    fn texture(&mut self, name: &str) -> Option<Arc<Image>> {
        let mut all = self.textures.iter().flat_map(|d| &d.textures);
        let decode = || {
            let texture = all.find(|t| t.name.eq_ignore_ascii_case(name))?;
            let rgba = texture.to_rgba()?;
            Some(Arc::new(Image { width: texture.width.max(1), height: texture.height.max(1), rgba }))
        };
        self.decoded.entry(name.to_ascii_lowercase()).or_insert_with(decode).clone()
    }

    /// The file as it is now.
    pub fn bytes(&self) -> Result<Vec<u8>> {
        match &self.game {
            Contents::Gta4 { res, flags, .. } => Ok(rage_resource::rsc5::Rsc5Editor::new(res, *flags)?.build()?),
            Contents::Gta5 { res, flags, .. } => Ok(rage_resource::builder::repack(res, flags.0, flags.1)?),
            Contents::Rdr2 { original, ypt, .. } => crate::textfile::rdr2_particle_file(original, &ypt.to_resource()),
            Contents::Gta6 { original, res, .. } => {
                let file = forms::with_resource(original, |_| Ok(Some(res.clone())))?;
                file.context("the file could not be written")
            }
        }
    }
}

impl Curve {
    /// Whether the other is this curve with other values.
    fn is_like(&self, other: &Self) -> bool {
        (&self.name, self.index, self.keys.len()) == (&other.name, other.index, other.keys.len())
    }
}

/// GTA V's file with the textures most particles use.
const CORE: &str = "core.ypt";

/// How fast what makes particles by the metre (wheels, boats) is taken to move, metres a second.
const MOVING: f32 = 5.0;
/// Particles a second where only the game says how many, and in a burst.
const SOME: [f32; 2] = [10.0, 3.0];

/// Gives emitters that make nothing by themselves a rate for the preview: by the metre as if they moved, otherwise
/// a few. Whether there were any of the latter.
fn with_rates(list: &mut EffectList) -> bool {
    let nothing = |k: &Keyframes| k.0.iter().all(|k| k.value[0] <= 0.0 && k.value[1] <= 0.0);
    let mut guessed = false;
    let used: Vec<usize> = list.effects.iter().flat_map(|e| &e.events).map(|e| e.emitter).collect();
    for (_, emitter) in list.emitters.iter_mut().enumerate().filter(|(i, _)| used.contains(i)) {
        if !nothing(&emitter.spawn_rate) {
            continue;
        }
        emitter.spawn_rate = emitter.spawn_per_metre.clone();
        emitter.spawn_rate.0.iter_mut().for_each(|k| k.value = k.value.map(|v| v * MOVING));
        if nothing(&emitter.spawn_rate) {
            guessed = true;
            emitter.spawn_rate = Keyframes(vec![Key { time: 0.0, value: [SOME[usize::from(emitter.one_shot)]; 4] }]);
        }
    }
    guessed
}

/// Gives particles a size where the file says none, so that they can be seen: models have that of the model, and GTA
/// VI does not say which particles are models.
fn with_sizes(list: &mut EffectList) {
    for rule in list.particles.iter_mut().filter(|p| p.kind != ParticleKind::Trail) {
        if rule.property(prop::SIZE).0.is_empty() {
            rule.properties.push((prop::SIZE, Keyframes(vec![Key { time: 0.0, value: [0.1; 4] }])));
        }
    }
}

type Opened = (Contents, Option<TextureDictionary>);

fn read_gta4(data: &[u8]) -> Result<(Resource, u32, EffectList)> {
    let res = Resource::from_rsc5(data)?;
    let (_, flags) = rage_resource::rsc5_header(data).context("not a file of GTA IV")?;
    let list = wpfl::parse(&res)?;
    if let Some(e) = list.errors.first() {
        bail!("the effect list cannot be changed: {e}");
    }
    Ok((res, flags, list))
}

fn open_gta4(data: &[u8]) -> Result<Opened> {
    let (res, flags, mut list) = read_gta4(data)?;
    let textures = list.textures.take();
    Ok((Contents::Gta4 { res, flags, list }, textures))
}

fn open_gta5(data: &[u8]) -> Result<Opened> {
    let (res, flags) = crate::textfile::gta5_particles(data)?;
    let model = ypt_model::parse(&res)?;
    let textures = rage_formats::ypt::parse(&res)?.textures;
    Ok((Contents::Gta5 { res, flags, model }, textures))
}

fn open_rdr2(original: Vec<u8>) -> Result<Contents> {
    let res = crate::textfile::particles(&original)?;
    let model = ypt_model::parse(&res)?;
    let ypt = Box::new(Ypt::new(&res)?);
    Ok(Contents::Rdr2 { original, ypt, model })
}

fn open_gta6(original: Vec<u8>) -> Result<Contents> {
    let (res, _) = forms::resource(&original)?;
    let model = pt6::model(&res)?;
    Ok(Contents::Gta6 { original, res, model })
}

fn rule_lists(model: &ParticleModel, effect: usize, part: usize, side: Side) -> Vec<&KeyframeList> {
    let Some(event) = model.effects.get(effect).and_then(|e| e.events.get(part)) else { return Vec::new() };
    match side {
        Side::Emitter => {
            let rule = event.emitter.and_then(|e| model.emitters.get(e));
            rule.into_iter().flat_map(|r| &r.keyframes).collect()
        }
        Side::Particle => {
            let rule = event.particle.and_then(|p| model.particles.get(p));
            rule.into_iter().flat_map(|r| &r.behaviours).flat_map(|b| &b.keyframes).collect()
        }
    }
}

/// Changes the points of a curve where they are, as a `set` line says, and reads the file again with `read`.
fn set_points(
    res: &mut Resource,
    model: &mut ParticleModel,
    line: &str,
    read: fn(&Resource) -> Result<ParticleModel, ResourceError>,
) -> Result<()> {
    ypt_script::set_values(res, model, line).with_context(|| line.to_owned())?;
    *model = read(res)?;
    Ok(())
}

/// The curve as the text form of a `.ypt` has it.
fn set_line(side: Side, rule: &str, curve: &Curve) -> String {
    let keys = ypt_script::keys_text(&curve.keys);
    format!("set {} {rule} {}#{}={keys}", side.word(), curve.name, curve.index)
}

/// The curve as the text form of an effect list has it.
fn gta4_text(side: Side, rule: &str, curve: &Curve) -> String {
    let mut text = format!("{} {rule}\n  {}\n", side.word(), curve.name);
    for key in &curve.keys {
        let [a, b, c, d] = key.value;
        text.push_str(&format!("    {} {a} {b} {c} {d}\n", key.time));
    }
    text
}

/// An event of a copied effect: its index and the names of its new emitter and particle rules.
type Repoint = (usize, Option<String>, Option<String>);

/// Copies the rules of every part of `effect` under `new`, and says which event gets which.
fn copy_parts(ypt: &mut Ypt, model: &ParticleModel, effect: &Effect, new: &str) -> Result<Vec<Repoint>> {
    let mut copy = |kind: Kind, source: &str, name: &str| -> Result<String> {
        ypt.clone_rule(kind, source, name).with_context(|| source.to_owned())?;
        Ok(name.to_owned())
    };
    let mut repoint = Vec::new();
    for (i, event) in effect.events.iter().enumerate() {
        let name = if effect.events.len() > 1 { format!("{new}_{}", i + 1) } else { new.to_owned() };
        let emitter = event.emitter.map(|e| copy(Kind::Emitters, &model.emitters[e].name, &name)).transpose()?;
        let particle = event.particle.map(|p| copy(Kind::Particles, &model.particles[p].name, &name)).transpose()?;
        repoint.push((i, emitter, particle));
    }
    Ok(repoint)
}

#[cfg(test)]
mod tests;
