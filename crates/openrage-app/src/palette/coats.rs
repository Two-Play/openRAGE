//! The coats of a vehicle: its paint and its liveries.

use rage_core::hash::joaat;

use super::*;

/// Opens the texture dictionary of a livery by its name.
pub type Open = Arc<dyn Fn(&str) -> Option<TextureDictionary> + Send + Sync>;

/// What the pictures of the coat a vehicle has on are called together.
const BAKED: &str = "palettes (baked)";

/// A shader that has its colours from the vehicle palette.
struct Painted {
    drawable: usize,
    shader: usize,
    control: String,
    palette: String,
    slot: u8,
    /// The pictures of its surface, where it is painted and where that is worn, and the texture they belong to.
    surface: Option<(u32, [String; 2])>,
}

/// The coats a vehicle can have on.
pub struct Coats {
    vehicle: Vehicle,
    finishes: Arc<Vec<Finish>>,
    painted: Vec<Painted>,
    open: Open,
}

impl std::fmt::Debug for Coats {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("Coats").field("vehicle", &self.vehicle).finish_non_exhaustive()
    }
}

impl PartialEq for Coats {
    fn eq(&self, other: &Self) -> bool {
        self.vehicle == other.vehicle
    }
}

/// See [`super::apply`].
pub(super) fn apply(
    vehicle: Vehicle,
    finishes: Arc<Vec<Finish>>,
    drawables: &mut [(String, Drawable)],
    external: &mut Vec<(String, TextureDictionary)>,
    open: Open,
) -> Option<Coats> {
    let is_painted = |s: &Shader| control_and_palette(s).is_some();
    if !drawables.iter().any(|(_, d)| d.shaders.iter().any(is_painted)) {
        return None;
    }
    let mut coats = Coats { vehicle, finishes, painted: Vec::new(), open };
    for (i, (_, d)) in drawables.iter_mut().enumerate() {
        coats.take(i, d, external);
    }
    coats.wear(0, drawables, external);
    Some(coats)
}

/// The control map and the palette of a vehicle's shader.
fn control_and_palette(shader: &Shader) -> Option<(&str, &str)> {
    let control = shader.sampler(param::LYR0_DIFFUSE_TEX).or_else(|| shader.sampler(param::DIFFUSE_TEX));
    control.zip(shader.sampler(param::VEH_TINT_PALETTE_TEX))
}

/// The pictures of the surface of a painted shader, of the paint and of what is worn, and the texture they belong to.
fn surfaces(shader: &Shader) -> Option<(u32, [String; 2])> {
    let parameter = param::MATERIAL.into_iter().find(|p| shader.sampler(*p).is_some())?;
    let paint = shader.sampler(parameter)?;
    let worn = shader.sampler(param::LYR1_MATERIAL).unwrap_or(paint);
    Some((parameter, [paint.to_owned(), worn.to_owned()]))
}

impl Coats {
    /// What the vehicle's coats are called: after their livery, or numbered.
    pub fn names(&self) -> Vec<String> {
        let livery = |c: &Coat| c.livery.and_then(|l| self.vehicle.liveries.get(l));
        let name = |(i, coat): (usize, &Coat)| match livery(coat) {
            Some(l) => format!("Colour {} ({})", i + 1, l.dictionary),
            None => format!("Colour {}", i + 1),
        };
        self.vehicle.coats.iter().enumerate().map(name).collect()
    }

    /// Splits the painted meshes of drawable `number` by slot and gives each slot a shader of its own; slots that
    /// look the same in every coat share one.
    fn take(&mut self, number: usize, d: &mut Drawable, external: &[(String, TextureDictionary)]) {
        let there = |name: &str| find_texture(d.textures.as_ref(), external, name).is_some();
        let kinds: Vec<Option<(String, String)>> = d
            .shaders
            .iter()
            .map(|s| control_and_palette(s).filter(|(c, p)| there(c) && there(p)))
            .map(|found| found.map(|(c, p)| (c.to_owned(), p.to_owned())))
            .collect();
        if kinds.iter().all(Option::is_none) {
            return;
        }
        keep_numbers(d);
        let mut made: HashMap<(u16, Vec<VehicleSlot>), u16> = HashMap::new();
        let mut meshes = Vec::with_capacity(d.meshes.len());
        for mesh in std::mem::take(&mut d.meshes) {
            let Some((control, palette)) = kinds.get(usize::from(mesh.shader)).and_then(Option::as_ref) else {
                meshes.push(mesh);
                continue;
            };
            for (slot, mut part) in by_slot(mesh) {
                let look = self.vehicle.coats.iter().map(|c| slot_of(c, slot)).collect();
                let copy = *made.entry((part.shader, look)).or_insert_with(|| {
                    let shader = d.shaders[usize::from(part.shader)].clone();
                    let surface = surfaces(&shader);
                    d.shaders.push(shader);
                    let shader = d.shaders.len() - 1;
                    let (control, palette) = (control.clone(), palette.clone());
                    self.painted.push(Painted { drawable: number, shader, control, palette, slot, surface });
                    shader as u16
                });
                part.shader = copy;
                if let Some(origin) = d.shaders[usize::from(copy)].origin.as_mut()
                    && !origin.slots.contains(&slot)
                {
                    origin.slots.push(slot);
                }
                paint(&mut part, rage_formats::shaders::is_decal(d.shaders[usize::from(copy)].name_hash));
                meshes.push(part);
            }
        }
        d.meshes = meshes;
        let replaced: Vec<bool> = kinds.iter().map(Option::is_some).collect();
        let before: Vec<usize> = (0..d.shaders.len()).filter(|i| !replaced.get(*i).is_some_and(|r| *r)).collect();
        drop_replaced(d, &replaced);
        for painted in self.painted.iter_mut().filter(|p| p.drawable == number) {
            painted.shader = before.iter().position(|i| *i == painted.shader).unwrap_or(painted.shader);
        }
    }

    /// Puts coat `number` on: makes its pictures, names them in the shaders and lets go of those of the coat before.
    pub(crate) fn wear(
        &self,
        number: usize,
        drawables: &mut [(String, Drawable)],
        external: &mut Vec<(String, TextureDictionary)>,
    ) {
        let Some(coat) = self.vehicle.coats.get(number) else { return };
        external.retain(|(name, _)| name != BAKED);
        let mut baked: Vec<Texture> = Vec::new();
        let mut livery: Option<Option<String>> = None;
        for p in &self.painted {
            let Some((_, d)) = drawables.get_mut(p.drawable) else { continue };
            let slot = slot_of(coat, p.slot);
            let name = format!("{}+{}#{}_{}", p.control, p.palette, slot.paint, slot.worn);
            let find = |name: &str| find_texture(d.textures.as_ref(), external, name);
            if !baked.iter().any(|t| t.name == name) {
                let Some(picture) = bake(find(&p.control), find(&p.palette), &name, slot) else { continue };
                baked.push(picture);
            }
            let surface = p.surface.as_ref().and_then(|(parameter, [paint, worn])| {
                let finish = |number: u8| self.finishes.get(usize::from(number)).copied().unwrap_or_default();
                let name = format!("{paint}+{}#{}_{}", p.control, slot.paint_finish, slot.worn_finish);
                if !baked.iter().any(|t| t.name == name) {
                    let paint = find(paint)?;
                    let pictures = [paint, find(worn).unwrap_or(paint), find(&p.control)?];
                    let [Some(own), Some(bare), Some(control)] = pictures.map(Texture::to_rgba) else { return None };
                    let [w, bare_w, control_w] = pictures.map(|t| t.width as usize);
                    let of = [finish(slot.paint_finish), finish(slot.worn_finish)];
                    baked.push(picture(
                        name.clone(),
                        paint,
                        bake_finish((&own, w), (&bare, bare_w), (&control, control_w), of),
                    ));
                }
                Some((*parameter, name))
            });
            let livery = livery.get_or_insert_with(|| {
                let of = self.vehicle.liveries.get(coat.livery?)?;
                let picture = self.livery(of, find(&p.palette)?, coat.livery?)?;
                let name = picture.name.clone();
                baked.push(picture);
                Some(name)
            });
            let Some(shader) = d.shaders.get_mut(p.shader) else { continue };
            let control = if shader.sampler(param::LYR0_DIFFUSE_TEX).is_some() {
                param::LYR0_DIFFUSE_TEX
            } else {
                param::DIFFUSE_TEX
            };
            let shown = shader.sampler(control).unwrap_or_default().to_owned();
            shader.textures.retain(|t| *t != shown || *t == p.control);
            shader.samplers.iter_mut().filter(|(param, _)| *param == control).for_each(|(_, t)| t.clone_from(&name));
            shader.textures.push(name);
            if let (Some((parameter, name)), Some((_, pictures))) = (surface, &p.surface) {
                let shown = shader.sampler(parameter).unwrap_or_default().to_owned();
                shader.textures.retain(|t| *t != shown || pictures.contains(t));
                shader.samplers.iter_mut().filter(|(p, _)| *p == parameter).for_each(|(_, t)| t.clone_from(&name));
                shader.textures.push(name);
            }
            shader.samplers.retain(|(param, _)| *param != param::DIFFUSE_TEX2);
            if let Some(name) = livery {
                shader.samplers.push((param::DIFFUSE_TEX2, name.clone()));
            }
        }
        if !baked.is_empty() {
            external.push((BAKED.to_owned(), dictionary(baked)));
        }
    }

    /// The colours of a livery, number `number` of the vehicle's. The same picture can be there twice in other colours.
    fn livery(&self, livery: &Livery, palette: &Texture, number: usize) -> Option<Texture> {
        let dictionary = (self.open)(&livery.dictionary)?;
        let texture = dictionary.textures.iter().find(|t| joaat(&t.name) == livery.texture)?;
        let (width, height) = (palette.width as usize, palette.height as usize);
        let data = bake_livery(&texture.to_rgba()?, &palette.to_rgba()?, width, height, &livery.rows)?;
        Some(picture(format!("{}+{}", texture.name, number + 1), texture, data))
    }
}

/// The colours of a slot in a coat; one beyond the list has the palette's first rows.
fn slot_of(coat: &Coat, slot: u8) -> VehicleSlot {
    coat.slots.get(usize::from(slot)).copied().unwrap_or_default()
}

fn bake(control: Option<&Texture>, palette: Option<&Texture>, name: &str, slot: VehicleSlot) -> Option<Texture> {
    let (control, palette) = (control?, palette?);
    let (width, height) = (palette.width.max(1) as usize, palette.height.max(1) as usize);
    let data = bake_vehicle(&control.to_rgba()?, &palette.to_rgba()?, width, height, slot);
    Some(picture(name.to_owned(), control, data))
}

/// Colours the picture of a livery: green picks the column, the upper half of blue which of `rows`; red says how
/// opaque it is, from a quarter of its reach (0.15) to the whole of it (0.6).
pub fn bake_livery(picture: &[u8], palette: &[u8], width: usize, height: usize, rows: &[u8]) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || rows.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(picture.len());
    for [r, g, b, _] in picture.as_chunks::<4>().0 {
        let row = rows.get(usize::from(*b >> 4)).copied().unwrap_or(0);
        let x = f32::from(*g) / 255.0 * (width - 1) as f32;
        out.extend(palette_at(palette, width, height, usize::from(row), x).map(|c| c.round() as u8));
        let reach = (f32::from(*r) / 255.0 / 0.6).min(1.0);
        out.push((((reach - 0.25) / 0.75).max(0.0) * 255.0).round() as u8);
    }
    Some(out)
}

/// A mesh in one part for each slot of its triangles' first vertices.
fn by_slot(mesh: Mesh) -> Vec<(u8, Mesh)> {
    if mesh.colors.len() != mesh.positions.len() {
        return vec![(0, mesh)];
    }
    let mut slots: BTreeMap<u8, Vec<u32>> = BTreeMap::new();
    for triangle in mesh.indices.chunks(3) {
        slots.entry(super::slot_of(&mesh, triangle[0])).or_default().extend_from_slice(triangle);
    }
    match slots.len() {
        0 | 1 => vec![(slots.keys().next().copied().unwrap_or(0), mesh)],
        _ => slots.iter().map(|(slot, triangles)| (*slot, submesh(&mesh, triangles))).collect(),
    }
}

/// The vertex colours of a painted mesh held its slot, not a colour; a decal fades by their alpha. The livery lies on
/// the third UV set.
fn paint(mesh: &mut Mesh, decal: bool) {
    if decal {
        mesh.colors.iter_mut().for_each(|c| *c = [1.0, 1.0, 1.0, c[3]]);
    } else {
        mesh.colors.clear();
    }
    mesh.uvs1 = std::mem::take(&mut mesh.uvs2);
}
