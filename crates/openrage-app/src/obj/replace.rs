//! Replacing a model or collision of the game with one from a model file (OBJ, glTF) or an XML description:
//! what the command line and the window share. Nothing is written here: a [`Replacement`] has the new files.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_crypto::GtaVKeys;
use rage_formats::drawable::MaskDecal;
use rage_formats::math::{self, Mat4};
use rage_formats::texture::Texture;
use rage_formats::ydr_write as w;
use rage_formats::ytd_write::Edit;
use rage_formats::{wdr_write, ybn_write};
use rage_resource::Resource;
use rage_rpf::vfs::{self, Node};

use super::files::{self, ModelFile};
use super::{Bones, ImportOptions, Known, ObjMesh, Target, gta4, rdr2, texture_name};
use crate::install::{self, Op};
use crate::models::{self, LoadedModel};

mod guests;
mod rdr2_xml;
mod report;

pub use rdr2_xml::is_drawable_xml;

/// Most detail levels besides the closest one.
pub const MAX_FURTHER_LODS: usize = 3;

/// What is to be replaced, and with what.
pub struct Request<'a> {
    pub game_dir: &'a Path,
    pub keys: Option<Arc<GtaVKeys>>,
    /// The model or collision in the game.
    pub vpath: &'a str,
    /// The model file, or an XML description (Red Dead Redemption 2; collisions of GTA V too).
    pub file: &'a Path,
    /// Model files of the further detail levels.
    pub lods: &'a [PathBuf],
    /// Use the pictures of the file's materials.
    pub textures: bool,
    /// Put everything on this shader.
    pub shader: Option<u16>,
    /// The drawable (dictionaries) parts named after none go to.
    pub drawable: Option<&'a str>,
    /// A model file the collision is made from (GTA V `.ydr`, GTA IV `.wft`).
    pub collision: Option<&'a Path>,
    /// A collision to copy the structure from (Red Dead Redemption 2 `.ybn`).
    pub donor: Option<&'a str>,
    /// Start from the game's own file, not from one changed before.
    pub from_original: bool,
    /// The file the result is saved as, if it is not put into the game.
    pub out_name: Option<&'a str>,
}

/// The new files, and what was done, in words.
#[derive(Default)]
pub struct Replacement {
    pub file: Vec<u8>,
    /// Textures that go into a dictionary beside the model, and which (GTA IV).
    pub textures: Option<(String, Vec<Texture>)>,
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
}

impl Replacement {
    /// The changes to the game's files: the model, and the dictionary its new textures go into.
    pub fn changes(&self, game_dir: &Path, vpath: &str) -> Result<Vec<(String, Vec<u8>)>> {
        let mut out = vec![(vpath.to_owned(), self.file.clone())];
        if let Some((dictionary, textures)) = &self.textures {
            let edits: Vec<Edit> = textures.iter().cloned().map(Edit::Set).collect();
            out.push((dictionary.clone(), crate::textures::edited(game_dir, None, dictionary, &edits)?.file));
        }
        Ok(out)
    }

    /// Puts the files into the game (the overlay, or where the user chose), as one step to undo. Gives the
    /// files written and whether an archive was copied for it.
    pub fn install(
        &self,
        game_dir: &Path,
        keys: Option<Arc<GtaVKeys>>,
        vpath: &str,
        from: &Path,
    ) -> Result<(Vec<PathBuf>, bool)> {
        let description = description(vpath, from);
        if install::split(game_dir, vpath).is_none() && self.textures.is_none() {
            return Ok((vec![install::put_loose(game_dir, vpath, &self.file, &description)?], false));
        }
        let changes = self.changes(game_dir, vpath)?.into_iter().map(|(path, data)| (path, Op::Set(data))).collect();
        let done = install::apply_step(game_dir, keys, changes, &description, install::Dest::chosen(game_dir))?;
        let created = done.iter().any(|a| a.created);
        Ok((done.into_iter().map(|a| a.path).collect(), created))
    }
}

/// What the history says about the change.
pub fn description(vpath: &str, from: &Path) -> String {
    let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    format!("Replaced the meshes of {vpath} with {name}")
}

/// Whether the model or collision at `vpath` can be replaced, by its name. GTA V's collision dictionaries and
/// GTA VI's collisions are only exported.
pub fn can_replace(vpath: &str) -> bool {
    super::export::can_export(vpath) && !matches!(ext_of(vpath).as_str(), "ybd" | "#bn")
}

/// A file of the game, read.
pub struct Source {
    pub vpath: String,
    pub resource: Resource,
    /// The page flags of a GTA IV file.
    pub flags: Option<u32>,
    /// A Red Dead Redemption 2 file as it is stored.
    pub rsc8: Option<Vec<u8>>,
}

/// Reads the file at `vpath`; `original`: the game's own if there is one, not a changed one.
pub fn source(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str, original: bool) -> Result<Source> {
    let own = || vfs::resolve(game_dir, vpath, keys.clone()).ok().filter(is_file);
    let node = match original.then(own).flatten() {
        Some(node) => node,
        None => rage_mods::resolve(game_dir, vpath, keys.clone())?.0,
    };
    let vpath = vpath.to_owned();
    match node {
        Node::ArchiveFile(rpf, id) => Ok(Source { vpath, resource: rpf.read_resource(id)?, flags: None, rsc8: None }),
        Node::Gta4File(archive, id) => gta4_source(vpath, &archive.read(id)?),
        Node::Rpf8File(rpf, i) => {
            let entry = rpf.entries().and_then(|e| e.get(i)).with_context(|| format!("{vpath} not found"))?;
            let (file, resource) = (rpf.resource_file(entry)?, rpf.read_resource(entry)?);
            Ok(Source { vpath, resource, flags: None, rsc8: Some(file) })
        }
        Node::PlainFile(path) => loose_source(vpath, &path),
        _ => bail!("{vpath} is not a file inside an archive"),
    }
}

/// Like [`source`], but a file outside the game too, if there is one at `path`.
pub fn source_or_loose(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, path: &str, original: bool) -> Result<Source> {
    if Path::new(path).is_file() {
        return loose_source(path.to_owned(), Path::new(path));
    }
    source(game_dir, keys, path, original)
}

fn is_file(node: &Node) -> bool {
    matches!(node, Node::ArchiveFile(..) | Node::Gta4File(..) | Node::Rpf8File(..) | Node::PlainFile(_))
}

fn gta4_source(vpath: String, raw: &[u8]) -> Result<Source> {
    let (_, flags) = rage_resource::rsc5_header(raw).with_context(|| format!("{vpath} is not a resource"))?;
    Ok(Source { vpath, resource: Resource::from_rsc5(raw)?, flags: Some(flags), rsc8: None })
}

fn loose_source(vpath: String, path: &Path) -> Result<Source> {
    if crate::textures::is_loose_resource(path) {
        return Ok(Source { vpath, resource: crate::textures::loose_resource(path)?, flags: None, rsc8: None });
    }
    let file = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    if file.starts_with(b"RSC\x05") {
        return gta4_source(vpath, &file);
    }
    let resource =
        rage_rpf::rpf8::parse_stream_file(&file).with_context(|| format!("{vpath} is not an RSC8 resource file"))?;
    Ok(Source { vpath, resource, flags: None, rsc8: Some(file) })
}

fn ext_of(path: &str) -> String {
    path.rsplit('.').next().unwrap_or("").to_ascii_lowercase()
}

/// Makes the new file. Nothing is written.
pub fn build(r: &Request) -> Result<Replacement> {
    if is_drawable_xml(r.file) {
        return rdr2_xml::build(r);
    }
    if r.out_name.is_none() && rage_mods::overlay::is_rdr2(r.game_dir) && install::split(r.game_dir, r.vpath).is_none()
    {
        bail!("only a file inside the game's archives can be replaced; save the result as a file of its own instead");
    }
    let source = source(r.game_dir, r.keys.clone(), r.vpath, r.from_original)?;
    let collision = matches!(ext_of(r.vpath).as_str(), "ybn" | "wbn" | "wbd");
    check(r, &source, collision)?;
    match (&source.rsc8, source.flags, collision) {
        (Some(file), _, true) => rdr2_collision(r, &source.resource, file),
        (Some(file), _, false) => rdr2_model(r, &source, file),
        (None, Some(flags), true) => gta4_collision(r, &source.resource, flags),
        (None, Some(flags), false) => gta4_model(r, &source, flags),
        (None, None, true) => {
            let mut out = Replacement::default();
            out.file = match is_xml(r.file) {
                true => collision_from_xml(r, &source.resource, &mut out)?,
                false => with_collision(r, &source.resource, false, r.file, &mut out)?,
            };
            Ok(out)
        }
        (None, None, false) => gta5_model(r, &source),
    }
}

/// Refuses what does not apply to the file.
fn check(r: &Request, source: &Source, collision: bool) -> Result<()> {
    let (ext, vpath) = (ext_of(r.vpath), r.vpath);
    let rdr2 = source.rsc8.is_some();
    if collision {
        if !r.lods.is_empty() || r.collision.is_some() || r.shader.is_some() {
            bail!("a collision has no detail levels, shaders or collision of its own");
        }
        if r.drawable.is_some() && ext != "wbd" {
            bail!("only a dictionary (.wbd) has several collisions to pick one from");
        }
    } else if ext == "ybd" {
        bail!("the shapes of a collision dictionary (.ybd) cannot be replaced; its materials can be changed as XML");
    } else if !matches!(ext.as_str(), "ydr" | "yft" | "ydd" | "wdr" | "wft" | "wdd") {
        bail!("{vpath} is not a model (.ydr, .yft, .ydd, .wdr, .wft, .wdd) or collision (.ybn, .wbn, .wbd)");
    }
    if r.donor.is_some() && !(rdr2 && collision) {
        bail!("a donor (--donor) is only for a collision file (.ybn) of Red Dead Redemption 2");
    }
    if r.lods.len() > MAX_FURTHER_LODS {
        bail!("at most three further detail levels are possible (--lod)");
    }
    if r.drawable.is_some() && !matches!(ext.as_str(), "ydd" | "wdd" | "wbd") {
        bail!("only a dictionary (.ydd, .wdd, .wbd) has several drawables to pick one from (--drawable)");
    }
    if r.collision.is_some() {
        match ext.as_str() {
            _ if rdr2 => bail!("the collision inside Red Dead Redemption 2 models cannot be replaced yet"),
            "ydr" | "wft" => {}
            _ if source.flags.is_some() => {
                bail!("of GTA IV's models only a fragment (.wft) has a collision; that of others is in a .wbd or .wbn")
            }
            _ => bail!("of GTA V's models only a drawable's collision (.ydr) can be replaced; fragments keep theirs"),
        }
    }
    Ok(())
}

/// The model files, read, and what is known of the model that is replaced.
struct Input {
    levels: Vec<Vec<ObjMesh>>,
    textures: HashMap<String, Texture>,
    known: Known,
    loaded: Option<LoadedModel>,
}

impl Input {
    fn options<'a>(&'a self, r: &'a Request) -> ImportOptions<'a> {
        let skeleton = self.loaded.as_ref().and_then(|m| m.skeleton.as_ref());
        ImportOptions { shader: r.shader, drawable: r.drawable, skeleton, known: Some(&self.known) }
    }
}

/// Reads every detail level's file. `encode`: the pictures are wanted as textures of the game.
fn read_input(r: &Request, original: &Resource, encode: bool, out: &mut Replacement) -> Result<Input> {
    let loaded = models::load(r.game_dir, r.keys.clone(), r.vpath).ok();
    let placed = loaded.as_ref().map(|m| placed(m, r.vpath)).unwrap_or_default();
    let mut input = Input { levels: Vec::new(), textures: HashMap::new(), known: Known::default(), loaded };
    let mut pictures = HashMap::new();
    for file in std::iter::once(r.file).chain(r.lods.iter().map(PathBuf::as_path)) {
        let ModelFile { meshes, pictures: more, notes } = files::read(file, r.textures, &placed)?;
        out.warnings.extend(notes);
        input.levels.push(meshes);
        more.into_iter().for_each(|(material, p)| {
            pictures.entry(material).or_insert(p);
        });
    }
    if let Err(e) = super::palette::keep_alpha(&mut input.levels, original, r.vpath) {
        out.warnings.push(format!("the file's colours have no alpha, and the original's cannot be read: {e:#}"));
    }
    let Some(model) = &input.loaded else {
        return encode_all(input, pictures, encode);
    };
    guests::leave_out(&mut input.levels, model, original, r.vpath, out)?;
    for (name, d) in &model.drawables {
        let names = d.shaders.iter().enumerate().map(|(i, s)| s.material_name(i)).collect();
        input.known.shown.insert(name.clone(), names);
    }
    let own = own_textures(model);
    let dirt = own_dirt(model);
    for p in pictures.values().filter(|p| is_edited_dirt(p, &dirt)) {
        let what = "the game mixes dirt from its own texture, change that one";
        out.warnings.push(format!("the changed picture {} is not used: {what}", p.name));
    }
    let same = |p: &files::Picture| {
        if dirt.iter().any(|(d, ..)| p.is_dirt_of(d)) {
            return true;
        }
        let of_name = own.get(&p.name).into_iter().flatten();
        of_name.filter(|t| (t.width, t.height) == (p.width, p.height)).any(|t| t.to_rgba().as_ref() == Some(&p.rgba))
    };
    let unchanged = pictures.iter().filter(|(_, p)| same(p)).map(|(m, p)| (m.clone(), Arc::new(p.clone())));
    input.known.unchanged = unchanged.collect();
    encode_all(input, pictures, encode)
}

/// The pictures as textures. One the game has already, or that is not going to be written, only has to be
/// there: a blank one stands for it. (The fitter makes the real one if a shader needs it that does not show it.)
fn encode_all(mut input: Input, pictures: HashMap<String, files::Picture>, encode: bool) -> Result<Input> {
    for (material, picture) in pictures {
        let same = input.known.unchanged.contains_key(&material);
        if picture.colour_only {
            input.known.colour_only.insert(material.clone());
        }
        if !encode && (same || picture.colour_only) {
            continue;
        }
        let picture = if same || !encode { picture.blank() } else { picture };
        let texture = picture.texture().with_context(|| format!("texture of material {material}"))?;
        input.textures.insert(material, texture);
    }
    Ok(input)
}

/// The textures the model shows, by [`texture_name`].
fn own_textures(model: &LoadedModel) -> HashMap<String, Vec<&Texture>> {
    let mut out: HashMap<String, Vec<&Texture>> = HashMap::new();
    for (_, d) in &model.drawables {
        for name in d.shaders.iter().filter_map(|s| s.base_texture()) {
            if let Some(t) = model.texture(d, name) {
                let list = out.entry(texture_name(name)).or_default();
                if !list.iter().any(|o| std::ptr::eq(*o, t)) {
                    list.push(t);
                }
            }
        }
    }
    out
}

/// The textures of dirt, by [`texture_name`], with their masks: an export has pictures of its own of them.
fn own_dirt(model: &LoadedModel) -> Vec<(String, [f32; 3], &Texture)> {
    let mut out = Vec::new();
    for (_, d) in &model.drawables {
        for s in &d.shaders {
            if let (Some(MaskDecal::Dirt(mask)), Some(name)) = (s.decal, s.base_texture())
                && let Some(t) = model.texture(d, name)
            {
                out.push((texture_name(name), mask, t));
            }
        }
    }
    out
}

/// Whether `p` is an export's picture of dirt that was changed since. Only its opacity says something, and
/// programs may round it.
fn is_edited_dirt(p: &files::Picture, dirt: &[(String, [f32; 3], &Texture)]) -> bool {
    let as_exported = |mask: [f32; 3], t: &Texture| {
        (t.width, t.height) == (p.width, p.height)
            && t.to_rgba().is_some_and(|own| {
                own.as_chunks::<4>().0.iter().zip(p.rgba.as_chunks::<4>().0).all(|(o, new)| {
                    let opacity = MaskDecal::dirt_opacity(mask, [o[0], o[1], o[2]].map(|v| f32::from(v) / 255.0));
                    ((opacity * 255.0).round() as u8).abs_diff(new[3]) <= 2
                })
            })
    };
    let mut of_name = dirt.iter().filter(|(name, ..)| p.is_dirt_of(name)).peekable();
    of_name.peek().is_some() && !of_name.any(|(_, mask, t)| as_exported(*mask, t))
}

/// Where the viewer puts the drawables of a dictionary to show them side by side, by name.
fn placed(model: &LoadedModel, vpath: &str) -> HashMap<String, Mat4> {
    if !matches!(ext_of(vpath).as_str(), "ydd" | "wdd" | "wbd") {
        return HashMap::new();
    }
    let moved = model.parts.iter().filter(|p| p.transform != math::IDENTITY);
    moved.map(|p| (p.name.clone(), p.transform)).collect()
}

fn gta5_model(r: &Request, source: &Source) -> Result<Replacement> {
    let mut out = Replacement::default();
    let mut input = read_input(r, &source.resource, true, &mut out)?;
    let levels = std::mem::take(&mut input.levels);
    let donor = || super::find_texture_donor(r.game_dir, r.vpath, r.keys.clone());
    let imported = super::import(&source.resource, r.vpath, levels, &input.textures, input.options(r), donor)?;
    let several = imported.targets.len() > 1;
    out.imported(&imported.targets, &imported.unplaced, several);
    out.unused_shaders(&imported.targets);
    let back = Resource::from_rsc7(&imported.file)?;
    for t in written(&imported.targets) {
        out.closest_level(t, several, &w::read_at(&back, t.place)?);
        if w::mixes_skinned_and_fixed(&source.resource, t.place)? {
            out.warnings.push(
                "the original draws parts that bend with several bones and parts that stand on one with the same \
                 material: the new ones with it stand on one"
                    .to_owned(),
            );
        }
    }
    out.file = match r.collision {
        Some(collision) => with_collision(r, &back, true, collision, &mut out)?,
        None => imported.file,
    };
    out.summary(imported.levels);
    Ok(out)
}

/// The targets that got meshes.
fn written(targets: &[Target]) -> impl Iterator<Item = &Target> {
    targets.iter().filter(|t| !t.materials.is_empty())
}

/// The meshes of a model file, for a collision.
fn read_meshes(file: &Path, placed: &HashMap<String, Mat4>, out: &mut Replacement) -> Result<Vec<ObjMesh>> {
    let read = files::read(file, false, placed)?;
    out.warnings.extend(read.notes);
    Ok(read.meshes)
}

/// A GTA V file (`ydr`: a drawable, else a `.ybn`) with its collision made from `file`.
fn with_collision(r: &Request, res: &Resource, ydr: bool, file: &Path, out: &mut Replacement) -> Result<Vec<u8>> {
    let names = models::collision_material_names(r.game_dir, r.keys.clone());
    let (mesh, matched) = super::collision_mesh(&read_meshes(file, &HashMap::new(), out)?, names);
    out.collision_materials(&matched, "the original's first (no such collision material)");
    let donor = (!ybn_write::can_donate(res, ydr))
        .then(|| super::find_collision_donor(r.game_dir, r.vpath, r.keys.clone()))
        .flatten();
    let file = ybn_write::replace_collision(res, ydr, &mesh, donor.as_ref().map(|(r, y)| (r, *y)))?;
    written_collision(&file, ydr, out)?;
    Ok(file)
}

fn is_xml(file: &Path) -> bool {
    file.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml"))
}

/// A GTA V `.ybn` with the bounds of a `.ybn.xml`.
fn collision_from_xml(r: &Request, res: &Resource, out: &mut Replacement) -> Result<Vec<u8>> {
    let xml = r.file.display();
    let text = std::fs::read_to_string(r.file).with_context(|| format!("reading {xml}"))?;
    let bounds = ybn_write::bounds_from_xml(&text).with_context(|| format!("reading {xml}"))?;
    let donor = (!ybn_write::can_donate(res, false))
        .then(|| super::find_collision_donor(r.game_dir, r.vpath, r.keys.clone()))
        .flatten();
    let file = ybn_write::replace_collision_bounds(res, &bounds, donor.as_ref().map(|(r, y)| (r, *y)))?;
    written_collision(&file, false, out)?;
    Ok(file)
}

/// Reads the written GTA V collision back, checks it and says what it holds.
fn written_collision(file: &[u8], ydr: bool, out: &mut Replacement) -> Result<()> {
    let back = Resource::from_rsc7(file)?;
    let at = ybn_write::collision_of(&back, ydr)?;
    for b in ybn_write::bvh_bounds(&back, at) {
        ybn_write::check_bvh(&back, b).context("the written collision")?;
    }
    let (_, stats) = rage_formats::ybn::parse_at(&back, at).context("the written collision does not read back")?;
    let shapes = match stats.primitives {
        0 => String::new(),
        n => format!(", {n} boxes, spheres, capsules and cylinders"),
    };
    out.lines.push(format!("collision: {} triangles, {} vertices{shapes}", stats.triangles, stats.vertices));
    Ok(())
}

fn gta4_model(r: &Request, source: &Source, flags: u32) -> Result<Replacement> {
    let mut out = Replacement::default();
    let mut input = read_input(r, &source.resource, true, &mut out)?;
    let levels = std::mem::take(&mut input.levels);
    let template = &source.resource;
    let mut imported = gta4::import((template, flags), r.vpath, levels, &input.textures, input.options(r))?;
    let several = imported.targets.len() > 1;
    out.imported(&imported.targets, &imported.unplaced, several);
    out.unused_shaders(&imported.targets);
    if !imported.fewer_levels.is_empty() {
        let names = imported.fewer_levels.join(", ");
        out.lines.push(format!("fewer detail levels than given (the original has no more): {names}"));
    }
    let back = Resource::from_rsc5(&imported.file)?;
    for t in written(&imported.targets) {
        out.closest_level(t, several, &wdr_write::read_at(&back, t.place)?);
    }
    if let Some(collision) = r.collision {
        let (_, flags) = rage_resource::rsc5_header(&imported.file).context("the written model is not a resource")?;
        let names = models::gta4_collision_material_names(r.game_dir);
        let meshes = read_meshes(collision, &HashMap::new(), &mut out)?;
        let done = gta4::import_fragment_collision((&back, flags), &meshes, &names)?;
        out.gta4_collision(&done);
        imported.file = done.file;
    }
    if !imported.outside.is_empty() {
        // Without it the model would show no texture.
        let drawables = match ext_of(r.vpath) == "wdd" {
            true => gta4::changed_drawables(template, &imported.targets),
            false => Vec::new(),
        };
        let dictionary = gta4::texture_dictionary(r.game_dir, r.vpath, &drawables).with_context(|| {
            format!(
                "{}: found no single texture dictionary (.wtd) for the new textures; without them (command line: \
                 --no-textures) the model keeps its old ones",
                r.vpath
            )
        })?;
        let names = imported.outside.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ");
        out.lines.push(format!("textures for {dictionary}: {names}"));
        out.textures = Some((dictionary, imported.outside));
    }
    out.file = imported.file;
    out.summary(imported.levels);
    Ok(out)
}

fn gta4_collision(r: &Request, template: &Resource, flags: u32) -> Result<Replacement> {
    let mut out = Replacement::default();
    let loaded = models::load(r.game_dir, None, r.vpath).ok();
    let placed = loaded.map(|m| placed(&m, r.vpath)).unwrap_or_default();
    let meshes = read_meshes(r.file, &placed, &mut out)?;
    let names = models::gta4_collision_material_names(r.game_dir);
    let done = gta4::import_collision((template, flags), r.vpath, &meshes, &names, r.drawable)?;
    out.gta4_collision(&done);
    out.file = done.file;
    Ok(out)
}

/// The new Red Dead Redemption 2 file: `file` with the pages of `written`, read back the way the game's files are.
fn rsc8_file(file: &[u8], written: &Resource) -> Result<(Vec<u8>, Resource)> {
    let bytes = rage_rpf::rpf8::resource_file_with_pages(file, written).context("building the resource file")?;
    let back = rage_rpf::rpf8::parse_resource_file(&bytes).context("the written file does not read back")?;
    Ok((bytes, back))
}

fn rdr2_model(r: &Request, source: &Source, file: &[u8]) -> Result<Replacement> {
    let mut out = Replacement::default();
    let mut input = read_input(r, &source.resource, false, &mut out)?;
    if !input.textures.is_empty() {
        let what = "the new pictures of the file's materials are not used: a Red Dead Redemption 2 model keeps its own";
        out.warnings.push(what.to_owned());
    }
    let mut levels = std::mem::take(&mut input.levels);
    if let Some(model) = &input.loaded {
        super::palette::restore(&mut levels, &model.drawables, &source.resource, r.vpath)?;
    }
    let named = levels.iter().flatten().flat_map(|m| &m.skin.joints).map(String::as_str);
    if let Some(sk) = input.loaded.as_mut().and_then(|m| m.skeleton.as_mut())
        && let Some(with_face) = models::with_named_face_bones(r.game_dir, sk, named)
    {
        *sk = with_face;
    }
    let mut imported = rdr2::import(&source.resource, r.vpath, levels, input.options(r))?;
    let several = imported.targets.len() > 1;
    out.imported(&imported.targets, &imported.unplaced, several);
    out.unused_shaders(&imported.targets);
    // In the game the file keeps its name.
    if let Some(name) = r.out_name.filter(|_| ext_of(r.vpath) == "ydd") {
        let stem =
            |p: &str| Path::new(p).file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let (old, new) = (stem(r.vpath), stem(name));
        if rdr2::follow_file_name(&mut imported.resource, &old, &new)? {
            out.lines.push(format!("drawable renamed from {old} to {new}, like the file"));
        }
    }
    let (bytes, back) = rsc8_file(file, &imported.resource)?;
    for t in written(&imported.targets) {
        out.closest_level(t, several, &rdr2::read_at(&back, t.place)?);
    }
    out.file = bytes;
    out.summary(imported.levels);
    Ok(out)
}

/// The donor: a loose RSC8 file, else a path in the game.
fn donor(r: &Request, donor: &str) -> Result<Resource> {
    let loose = Path::new(donor);
    let res = match loose.is_file() {
        true => loose_source(donor.to_owned(), loose)?.resource,
        false => source(r.game_dir, r.keys.clone(), donor, false)?.resource,
    };
    if !ybn_write::can_donate_rdr2(&res) {
        bail!("{donor} has no triangle mesh collision to copy the structure from");
    }
    Ok(res)
}

fn rdr2_collision(r: &Request, template: &Resource, file: &[u8]) -> Result<Replacement> {
    let mut out = Replacement::default();
    let donor = r.donor.map(|d| donor(r, d)).transpose()?;
    let written = if is_xml(r.file) {
        let xml = r.file.display();
        let text = std::fs::read_to_string(r.file).with_context(|| format!("reading {xml}"))?;
        let layers = ybn_write::layers_from_xml(&text).with_context(|| format!("reading {xml}"))?;
        ybn_write::replace_collision_layers_rdr2(template, &layers, donor.as_ref())?
    } else {
        // The names of the materials are not known for all types: the number counts.
        let (mesh, matched) = super::collision_mesh(&read_meshes(r.file, &HashMap::new(), &mut out)?, &[]);
        out.collision_materials(&matched, "the original's first (name it by its number, like 12)");
        ybn_write::replace_collision_rdr2(template, &mesh, donor.as_ref())?
    };
    let (bytes, back) = rsc8_file(file, &written)?;
    let stats = rdr2::verify_collision(&back)?;
    out.lines.push(format!("collision: {} triangles, {} vertices", stats.triangles, stats.vertices));
    out.layers(&back);
    out.file = bytes;
    Ok(out)
}

/// The names of a dictionary's drawables (or collisions) to pick one from; empty for other files.
pub fn entries(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str) -> Result<Vec<String>> {
    let ext = ext_of(vpath);
    if !matches!(ext.as_str(), "ydd" | "wdd" | "wbd") {
        return Ok(Vec::new());
    }
    let source = source(game_dir, keys, vpath, false)?;
    let stem = vpath.rsplit('/').next().unwrap_or(vpath).split('.').next().unwrap_or("");
    if source.rsc8.is_some() {
        return rdr2::entry_names(&source.resource, vpath);
    }
    if ext == "wbd" {
        let hashes = rage_formats::wbn_write::entry_hashes(&source.resource)?;
        let index = crate::gta4::texture_index(game_dir);
        return Ok(hashes.iter().map(|&h| index.model_name(h).unwrap_or_else(|| format!("0x{h:08x}"))).collect());
    }
    let hashes =
        if ext == "wdd" { wdr_write::entry_hashes(&source.resource)? } else { w::entry_hashes(&source.resource)? };
    Ok(models::dictionary_names(stem, &hashes))
}

/// The files of further detail levels an export wrote beside `file` (`name_lod1.obj` …).
pub fn sibling_levels(file: &Path) -> Vec<PathBuf> {
    let (Some(stem), Some(ext)) = (file.file_stem(), file.extension()) else { return Vec::new() };
    let of = |n| file.with_file_name(format!("{}_lod{n}.{}", stem.to_string_lossy(), ext.to_string_lossy()));
    (1..=MAX_FURTHER_LODS).map(of).take_while(|p| p.is_file()).collect()
}

/// The collision an export wrote beside `file` (`name_collision.obj`).
pub fn sibling_collision(file: &Path) -> Option<PathBuf> {
    let name = format!("{}_collision.{}", file.file_stem()?.to_string_lossy(), file.extension()?.to_string_lossy());
    Some(file.with_file_name(name)).filter(|p| p.is_file())
}

#[cfg(test)]
mod tests;
