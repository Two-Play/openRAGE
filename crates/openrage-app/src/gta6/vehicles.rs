//! GTA VI: vehicles as the asset explorer shows them.
//!
//! **Surfaces.** The materials of a vehicle name no colours: one shader draws
//! paint, plastic, rubber and seats, and the picture of its base colour is in
//! no texture pool. What tells them apart is one of the shader's pictures
//! (parameter `CC155F4B`): paint has the same one of 4 × 4 pixels everywhere,
//! all else has a plain one. Looked at in the finest models of all vehicles.
//! The colours of the paint are not in the model but in the metadata of the
//! vehicle (`crate::assets::gta6::vehicles`).
//!
//! **Models.** A vehicle has a coarse model (`akane.#ft`), which the
//! metadata names, and two finer ones beside it (`akane_mid`, `akane_hi`).
//! Only the coarse one has wheels, as simple discs: the game puts a rim and a
//! tyre from its lists on the finer ones. They are in `vehicles_wheels.rpf`,
//! the axle along X, rims with a radius of 0.5. How large the wheels of a
//! vehicle are is measured on those of its coarse model.
//!
//! The last value of a vertex's shading (its alpha) is the number of the
//! vehicle's part it belongs to, the same for all vehicles: 0 the body, 1 the
//! bonnet, 4 the roof, 35 the wheels, 255 glass and lights.
//!
//! **Fitted parts.** Pickups and trucks end behind the cab: their bed or body is a model of its own
//! (`rebel_pickup`), which the metadata puts on a bone of the vehicle, like the engines of boats ([`fit`]).
//!
//! **Liveries** are stickers laid on that surface: see [`stickers`].

use std::path::Path;

use anyhow::Result;
use rage_formats::drawable::{Drawable, Mesh, Shader, Skeleton, param};
use rage_formats::math::{self, Mat4};
use rayon::prelude::*;

pub(crate) mod stickers;

use super::surfaces::with_triangles;
use crate::models::{LoadedModel, Part};

/// Whether the file at `path` is a vehicle's or a part of one.
pub(crate) fn is_vehicle(path: &str) -> bool {
    path.to_ascii_lowercase().contains("/americas/vehicles/")
}

/// Whether a model that is no vehicle was one: wrecks among the props have the surfaces of vehicles. Ships
/// and trains that only stand there have those of buildings.
pub(crate) fn is_wreck(path: &str, drawables: &[(String, Drawable)]) -> bool {
    let shaders = || drawables.iter().flat_map(|(_, d)| &d.shaders);
    let finished = shaders().filter(|shader| shader.sampler(FINISH).is_some()).count();
    path.to_ascii_lowercase().contains("/props/vehicles_static") && finished * 2 > shaders().count()
}

/// The shading of vehicles says other things than that of the world: how
/// dirt gathers (green and blue) and the number of the part (alpha). Drawn as
/// the world's, a door would be dark and half covered by its normal map.
/// Leaves the number in the blue, where nothing is drawn from it. What stands
/// in the place of colours without being any is taken out as well.
pub(crate) fn settle(drawables: &mut [(String, Drawable)]) {
    for (_, drawable) in drawables {
        for shader in drawable.shaders.iter_mut().filter(|shader| BODY.contains(&shader.name_hash)) {
            let base = shader.samplers.iter_mut().filter(|(param, _)| *param == param::DIFFUSE_TEX);
            base.filter(|(_, name)| !PICTURES.contains(&name.as_str()))
                .for_each(|(_, name)| NO_COLOUR.clone_into(name));
        }
        for shader in drawable.shaders.iter_mut().filter(|shader| names_its_normals(shader)) {
            let base = shader.samplers.iter_mut().filter(|(param, _)| *param == param::DIFFUSE_TEX);
            base.for_each(|(_, name)| NO_COLOUR.clone_into(name));
        }
        let named = drawable.shaders.iter_mut().flat_map(|shader| &mut shader.samplers);
        for (_, name) in named.filter(|(param, name)| COLOURED.contains(param) && NORMALS.contains(&name.as_str())) {
            NO_COLOUR.clone_into(name);
        }
        for mesh in &mut drawable.meshes {
            let shader = drawable.shaders.get(usize::from(mesh.shader));
            // Nothing lies over paint; glass is laid over what is behind it.
            let glass = matches!(shader.and_then(Surface::of), Some(Surface::Glass | Surface::Lens));
            let over = if glass { 255 } else { 0 };
            if mesh.shading.is_empty() {
                // Belongs to no part.
                mesh.shading = vec![[255, 0, 255, over]; mesh.positions.len()];
                continue;
            }
            for shading in &mut mesh.shading {
                *shading = [255, 0, shading[3], over];
            }
        }
    }
}

/// Whether a shader of a vehicle names one of its normal maps as its colour, which would be yellow. Grilles need
/// theirs for its holes.
fn names_its_normals(shader: &Shader) -> bool {
    if shader.name_hash == GRILLE {
        return false;
    }
    let base = shader.base_texture().filter(|name| !PICTURES.contains(name));
    shader.sampler(FINISH).is_some() && base.is_some() && NORMAL_MAPS.iter().any(|p| shader.sampler(*p) == base)
}

/// Whether nothing is to be seen of the surfaces of a shader for vehicles.
pub(crate) fn is_unseen(shader: u32) -> bool {
    matches!(shader, WIPED | HOLD)
}

/// The shader parameter whose picture tells paint from the rest, and that picture.
const FINISH: u32 = 0xCC15_5F4B;
const PAINTED: &str = "eec71c7e36e5f055";
/// What the shaders of vehicles name as their base colour when they have none: a picture
/// that is nowhere.
const NO_COLOUR: &str = "5d7a3a87cc19967d";
/// What some name instead: normal maps (two flat ones and that of a grip), which would be yellow; the last two are
/// the ribs of the covers of lights.
const NORMALS: [&str; 5] =
    ["791610a0630895eb", "ad54f974b44dd962", "6661cc66c740ad81", "70fdc96dc6b44b63", "dfd1daf8b106d06a"];
/// The shader of grilles and cages, whose normal map has the holes in its alpha.
const GRILLE: u32 = 0x4D2B_05E7;
/// The parameters of the normal maps of shaders with several layers.
const NORMAL_MAPS: [u32; 2] = [0x3463_94EA, 0x7D4F_12E2];
/// The parameters of the base colour and of what lies over it.
const COLOURED: [u32; 2] = [param::DIFFUSE_TEX, param::LAYER_1_TEX];
/// The shaders of the body: paint, plastic, rubber, seats (fine and coarse models). They have no
/// picture of a colour: what stands in its place (normal maps, plain white, the table of
/// another shader) is not drawn by the game.
const BODY: [u32; 2] = [0x4AA3_8282, 0x476A_C73A];
/// The only ones that are colours: the wood of a boat's deck and of a camper's furniture, and the letters of
/// a taxi's sign.
const PICTURES: [&str; 3] = ["afc23547e8e6e016", "8d2c2586f486293e", "8797b37e5cbbfa2e"];
/// The shader of the rims.
const RIM: u32 = 0xC5CD_BDD2;
/// Where wipers clear the glass: an effect, nothing to see.
const WIPED: u32 = 0xBD71_BDBF;
/// The closed body that fills a loading bed or the inside of a boat, without any picture: for
/// the game's rain and water, nothing to see.
const HOLD: u32 = 0xFC34_F08B;
/// The number of the wheels among a vehicle's parts, and that of its trim.
const WHEELS: u8 = 35;
const TRIM: u8 = 124;
const BONNET: u8 = 1;
const WINGS_AND_DOORS: std::ops::RangeInclusive<u8> = 59..=64;

/// What a surface of a vehicle is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Paint,
    Rim,
    Glass,
    /// See-through glass with a colour of its own: the covers of lights, bottles.
    Lens,
    Light,
    /// What gives off light: bulbs, screens, neon.
    Glow,
    /// Plastic, rubber, seats, the underbody.
    Trim,
}

impl Surface {
    /// The surface a shader draws, for the shaders of vehicles.
    pub(crate) fn of(shader: &Shader) -> Option<Surface> {
        match shader.name_hash {
            // What is not glass of one: reflectors, sockets, frames.
            _ if shader.glass.is_some() => return Some(Surface::Lens),
            _ if shader.glow.is_some() => return Some(Surface::Glow),
            rage_formats::shaders::GTA6_LIGHTS => return Some(Surface::Light),
            RIM => return Some(Surface::Rim),
            rage_formats::shaders::GTA6_VEHICLE_GLASS => return Some(Surface::Glass),
            _ => (),
        }
        let finish = shader.sampler(FINISH).filter(|_| shader.base_texture() == Some(NO_COLOUR))?;
        Some(if finish == PAINTED { Surface::Paint } else { Surface::Trim })
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Surface::Paint => "Paint",
            Surface::Rim => "Rims",
            Surface::Glass => "Glass",
            Surface::Lens => "Coloured glass",
            Surface::Light => "Lights",
            Surface::Glow => "Glowing",
            Surface::Trim => "Plastic and rubber",
        }
    }

    /// Its colour where it has no picture and no paint is chosen.
    pub(crate) fn colour(self) -> [f32; 4] {
        match self {
            Surface::Paint => crate::models::PLAIN,
            Surface::Rim => [0.62, 0.63, 0.65, 1.0],
            Surface::Glass => [0.08, 0.09, 0.1, 1.0],
            Surface::Lens | Surface::Glow => [1.0; 4],
            Surface::Light => [0.55, 0.55, 0.57, 1.0],
            Surface::Trim => [0.09, 0.09, 0.095, 1.0],
        }
    }
}

/// The rims and tyres of a kind of vehicle: files of `vehicles_wheels.rpf`,
/// one of the rims for each vehicle.
struct Fitting {
    rims: &'static [&'static str],
    tyre: &'static str,
}

/// What to put on the vehicles of an archive. The game rolls them from
/// lists; these are the plain ones of each kind. `None` where the wheels of
/// the coarse model have to do.
fn fitting(archive: &str) -> Option<Fitting> {
    let kind = archive.strip_prefix("vehicles_")?.strip_suffix(".rpf")?;
    let (rims, tyre): (&[&str], &str) = match kind {
        "motorbikes" => (&["rim_motorbike_sports_002", "rim_motorbike_street_001"], "tyre_motorbike_001"),
        "quads" => (&["rim_quad_001", "rim_quad_003"], "tyre_quad_offroad_001"),
        "trucks" | "bus" | "industrial" | "military" | "utility" | "fire" => (&["rim_truck_012"], "tyre_truck_001"),
        "construction" | "farm" => (&["rim_truck_012"], "tyre_tractor_001"),
        "cars_muscle" | "cars_classic" | "cars_sport-classic" => {
            (&["rim_muscle_005", "rim_muscle_012", "rim_muscle_017"], "tyre_car_001")
        }
        "cars_pickup" | "cars_suv" | "cars_off-road" => (&["rim_uni_10_suv_004", "rim_uni_10_suv_011"], "tyre_car_001"),
        "vans" | "ambulance" | "police" | "security" => (&["rim_uni_steel_005"], "tyre_car_001"),
        cars if cars.starts_with("cars_") => {
            (&["rim_uni_10_alloy_001", "rim_uni_10_alloy_004", "rim_uni_10_sports_017"], "tyre_car_001")
        }
        _ => return None,
    };
    Some(Fitting { rims, tyre })
}

/// A wheel of a vehicle: the bone it turns on and its size.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Wheel {
    bone: usize,
    radius: f32,
    /// Half its width.
    half: f32,
}

/// Whether a bone carries a wheel: `wheel_lf`, `wheel_rm1`, `wheel_lr_inr`;
/// not `wheel_turn_lf` or `wheel_lf_drive`.
fn is_wheel_bone(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let Some(place) = name.strip_prefix("wheel_") else { return false };
    let place = place.strip_suffix("_inr").unwrap_or(place);
    let mut letters = place.chars();
    matches!(letters.next(), Some('l' | 'r'))
        && matches!(letters.next(), Some('f' | 'm' | 'r'))
        && letters.all(|c| c.is_ascii_digit())
}

fn part_of(mesh: &Mesh, vertex: u32) -> Option<u8> {
    mesh.shading.get(vertex as usize).map(|shading| shading[2])
}

/// The wheels of a coarse model, measured on its simple ones. A spare wheel has
/// the same number, but does not reach the ground: how far a wheel reaches down from its axle
/// is its radius, and only what lies within that counts for its width.
fn wheels(coarse: &Drawable, skeleton: &Skeleton) -> Vec<Wheel> {
    let world = skeleton.world_transforms();
    let bones: Vec<usize> = (0..skeleton.bones.len()).filter(|b| is_wheel_bone(&skeleton.bones[*b].name)).collect();
    // For each wheel, its points: beside the bone, away from the axle, below it.
    let mut points: Vec<Vec<[f32; 3]>> = vec![Vec::new(); bones.len()];
    for mesh in &coarse.meshes {
        for (p, _) in mesh.positions.iter().zip(&mesh.shading).filter(|(_, shading)| shading[2] == WHEELS) {
            let from = |bone: &usize| {
                let at = &world[*bone];
                [(p[0] - at[12]).abs(), (p[1] - at[13]).hypot(p[2] - at[14]), at[14] - p[2]]
            };
            let nearest = (bones.iter().map(from).enumerate())
                .min_by(|(_, a), (_, b)| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])));
            if let Some((wheel, point)) = nearest {
                points[wheel].push(point);
            }
        }
    }
    let measured = bones.into_iter().zip(points).map(|(bone, points)| {
        let radius = points.iter().fold(0.0, |r: f32, p| r.max(p[2]));
        let within = points.iter().filter(|p| p[1] <= radius * 1.05);
        Wheel { bone, radius, half: within.fold(0.0, |half: f32, p| half.max(p[0])) }
    });
    measured.filter(|w| w.radius > 0.05 && w.half > 0.005).collect()
}

/// The largest distance from the axle (X) and along it.
fn reach(drawable: &Drawable) -> (f32, f32) {
    let points = drawable.meshes.iter().flat_map(|m| &m.positions);
    points.fold((0.0, 0.0), |(r, x): (f32, f32), p| (r.max(p[1].hypot(p[2])), x.max(p[0].abs())))
}

/// Meshes that hang on a wheel's bone as a whole.
fn stiff(mut drawable: Drawable) -> Drawable {
    drawable.skeleton = None;
    for mesh in &mut drawable.meshes {
        mesh.bone_indices.clear();
        mesh.bone_weights.clear();
        mesh.bone_hashes.clear();
    }
    drawable
}

/// Takes the triangles of the wheels and of the trim of a coarse model out of its
/// paint: there one shader draws them all.
fn unpaint(drawable: &mut Drawable) {
    split(drawable, Surface::Paint, |part| matches!(part, WHEELS | TRIM), "");
}

/// Gives the triangles of some parts (`of`, by their numbers) among those
/// with `surface` a shader of their own, whose finish is `finish`.
fn split(drawable: &mut Drawable, surface: Surface, of: impl Fn(u8) -> bool, finish: &str) {
    let mut own: Vec<(u16, u16)> = Vec::new();
    for mesh in std::mem::take(&mut drawable.meshes) {
        let has = drawable.shaders.get(usize::from(mesh.shader)).and_then(Surface::of) == Some(surface);
        let n = mesh.positions.len();
        if !has || mesh.shading.len() != n || mesh.indices.iter().any(|i| *i as usize >= n) {
            drawable.meshes.push(mesh);
            continue;
        }
        let (theirs, rest): (Vec<[u32; 3]>, Vec<[u32; 3]>) = (mesh.indices.as_chunks::<3>().0.iter().copied())
            .partition(|t| t.iter().all(|i| part_of(&mesh, *i).is_some_and(&of)));
        if !rest.is_empty() {
            drawable.meshes.push(with_triangles(&mesh, &rest.concat()));
        }
        if !theirs.is_empty() {
            let known = own.iter().find(|(from, _)| *from == mesh.shader).map(|(_, to)| *to);
            let shader = known.unwrap_or_else(|| {
                let mut shader = drawable.shaders[usize::from(mesh.shader)].clone();
                shader.samplers.iter_mut().filter(|(p, _)| *p == FINISH).for_each(|(_, name)| finish.clone_into(name));
                drawable.shaders.push(shader);
                let to = (drawable.shaders.len() - 1) as u16;
                own.push((mesh.shader, to));
                to
            });
            drawable.meshes.push(Mesh { shader, ..with_triangles(&mesh, &theirs.concat()) });
        }
    }
}

/// Whether a part's number is that of a panel of the body: bumpers, bonnet,
/// roof, boot, doors, wings, the hull of a boat. Those that are painted on more than half of the
/// vehicles with paint that have them.
fn is_panel(part: u8) -> bool {
    matches!(part, 0..=5 | 59..=64 | 78 | 79 | 86 | 90 | 105 | 110 | 119 | 135)
}

/// The area of the triangles that belong to some parts.
fn area_of(mesh: &Mesh, of: impl Fn(u8) -> bool) -> f32 {
    let corner = |i: u32| mesh.positions.get(i as usize).copied();
    let theirs =
        mesh.indices.as_chunks::<3>().0.iter().filter(|t| t.iter().all(|i| part_of(mesh, *i).is_some_and(&of)));
    let area = |t: &[u32; 3]| {
        let [a, b, c] = [corner(t[0])?, corner(t[1])?, corner(t[2])?];
        let [u, v] = [b, c].map(|p| [p[0] - a[0], p[1] - a[1], p[2] - a[2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        Some(n.iter().map(|x| x * x).sum::<f32>().sqrt() / 2.0)
    };
    theirs.filter_map(area).sum()
}

/// Some models have no paint of their own on their panels, or hardly any: aircraft,
/// trailers, fire engines, armour. The game colours them all the same, so the panels take it.
/// On a few cars (`car`) only a bonnet, wing or door lacks it as a whole.
fn paint_panels(drawable: &mut Drawable, car: bool) {
    /// The share of the panels that is painted on all other vehicles at least.
    const PAINTED_SHARE: f32 = 0.2;
    let area = |surface: Surface, of: &dyn Fn(u8) -> bool| -> f32 {
        let meshes = drawable
            .meshes
            .iter()
            .filter(|m| drawable.shaders.get(usize::from(m.shader)).and_then(Surface::of) == Some(surface));
        meshes.map(|m| area_of(m, of)).sum()
    };
    let bare = |of: &dyn Fn(u8) -> bool| {
        let (painted, plain) = (area(Surface::Paint, of), area(Surface::Trim, of));
        painted <= (painted + plain) * PAINTED_SHARE
    };
    if bare(&is_panel) {
        return split(drawable, Surface::Trim, is_panel, PAINTED);
    }
    // Bumpers can be of plastic, roofs of cloth.
    let single = [BONNET].into_iter().chain(WINGS_AND_DOORS).filter(|_| car);
    let lacking: Vec<u8> = single.filter(|part| bare(&|p| p == *part)).collect();
    if !lacking.is_empty() {
        split(drawable, Surface::Trim, |part| lacking.contains(&part), PAINTED);
    }
}

/// Whether the vehicle with this model is a car or van.
fn is_car(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.contains("/vehicles_cars_") || path.contains("/vehicles_vans.rpf/")
}

/// Only the triangles of the wheels, for vehicles no rims are known for.
fn only_wheels(mut drawable: Drawable) -> Option<Drawable> {
    unpaint(&mut drawable);
    let of_wheels = |mesh: &Mesh| {
        let triangles: Vec<u32> = (mesh.indices.as_chunks::<3>().0.iter())
            .filter(|t| t.iter().all(|i| part_of(mesh, *i) == Some(WHEELS)))
            .flatten()
            .copied()
            .collect();
        (!triangles.is_empty()).then(|| with_triangles(mesh, &triangles))
    };
    drawable.meshes = drawable.meshes.iter().filter_map(of_wheels).collect();
    (!drawable.meshes.is_empty()).then_some(drawable)
}

/// `akane_hi.#ft` for `akane.#ft`.
fn finest(path: &str) -> Option<String> {
    Some(format!("{}_hi.#ft", path.strip_suffix(".#ft")?))
}

/// Loads a rim and a tyre and puts them on the bones of `wheels`.
fn put_wheels(game: &Path, path: &str, model: &mut LoadedModel, wheels: &[Wheel]) -> bool {
    let mut folders = path.rsplit('/').skip(1);
    let Some(archive) = folders.next() else { return false };
    let Some(fitting) = fitting(archive).filter(|_| !wheels.is_empty()) else { return false };
    let Some(skeleton) = model.skeleton.clone() else { return false };
    let base = path.strip_suffix(path.rsplit_once(archive).map_or("", |(_, rest)| rest)).unwrap_or(path);
    let base = base.strip_suffix(archive).unwrap_or(base);
    let seed = rage_core::hash::joaat(&path.to_ascii_lowercase()) as usize;
    let load = |name: &str| crate::models::load(game, None, &format!("{base}vehicles_wheels.rpf/{name}_hi.#dr"));
    let (Ok(rim), Ok(tyre)) = (load(fitting.rims[seed % fitting.rims.len()]), load(fitting.tyre)) else { return false };
    let world = skeleton.world_transforms();
    let mut taken = Vec::new();
    for wheel in [rim, tyre] {
        let external = wheel.external;
        let Some((_, drawable)) = wheel.drawables.into_iter().next() else { return false };
        taken.push((stiff(drawable), external));
    }
    let (outer, half) = reach(&taken[1].0);
    if outer <= 0.0 || half <= 0.0 {
        return false;
    }
    for (kind, (drawable, external)) in ["wheel_rim", "wheel_tyre"].into_iter().zip(taken) {
        let index = model.drawables.len();
        model.drawables.push((kind.to_owned(), drawable));
        for (name, dictionary) in external {
            model.add_textures(format!("{name} ({kind})"), dictionary);
        }
        for wheel in wheels {
            let bone = &skeleton.bones[wheel.bone];
            model.parts.push(Part {
                name: format!("{kind} {}", bone.name),
                group: "Wheels".to_owned(),
                drawable: index,
                transform: placed(&world[wheel.bone], &bone.name, wheel, (outer, half)),
                visible: true,
                bone: Some(wheel.bone),
            });
        }
    }
    true
}

/// Where a rim or tyre goes: made as large as the wheel (`outer` and `half`
/// are the tyre's own size), turned around on the right side.
fn placed(bone: &Mat4, name: &str, wheel: &Wheel, (outer, half): (f32, f32)) -> Mat4 {
    let (round, wide) = (wheel.radius / outer, wheel.half / half);
    let right = name.to_ascii_lowercase().starts_with("wheel_r");
    let turned = if right { math::mul(bone, &math::rotation_z(std::f32::consts::PI)) } else { *bone };
    math::mul(&turned, &math::from_trs([0.0; 3], [0.0, 0.0, 0.0, 1.0], [wide, round, round]))
}

/// The vehicle whose coarse model is at `path`: its finest model, with
/// wheels. The coarse one where there is no finer.
pub(crate) fn load(game: &Path, path: &str) -> Result<LoadedModel> {
    let fine = finest(path).filter(|fine| rage_mods::resolve(game, fine, None).is_ok());
    let (coarse, fine) = rayon::join(
        || crate::models::load(game, None, path),
        || fine.and_then(|fine| crate::models::load(game, None, &fine).ok()),
    );
    let mut coarse = coarse?;
    let Some(mut model) = fine else {
        coarse.drawables.iter_mut().for_each(|(_, drawable)| unpaint(drawable));
        coarse.sort_materials();
        return Ok(coarse);
    };
    model.drawables.iter_mut().for_each(|(_, drawable)| paint_panels(drawable, is_car(path)));
    let simple = coarse.drawables.into_iter().next().map(|(_, drawable)| drawable);
    let found = match (&simple, &model.skeleton) {
        (Some(simple), Some(skeleton)) => wheels(simple, skeleton),
        _ => Vec::new(),
    };
    if !put_wheels(game, path, &mut model, &found)
        && let Some(mut wheels) = simple.and_then(only_wheels)
    {
        wheels.skeleton = None;
        let index = model.drawables.len();
        model.drawables.push(("wheels".to_owned(), wheels));
        model.parts.push(Part {
            name: "wheels".to_owned(),
            group: "Wheels".to_owned(),
            drawable: index,
            transform: math::IDENTITY,
            visible: true,
            bone: None,
        });
    }
    model.sort_materials();
    Ok(model)
}

/// Puts on a vehicle what its own model lacks: the bed of a pickup, the body of a truck (`parts`: the bone
/// each goes on and the path of its coarse model).
pub(crate) fn fit(game: &Path, model: &mut LoadedModel, parts: &[(u32, String)]) {
    let Some(skeleton) = model.skeleton.clone() else { return };
    let world = skeleton.world_transforms();
    let bone_of = |hash: u32| skeleton.bones.iter().position(|b| rage_core::hash::joaat(&b.name) == hash);
    // A bone the vehicle lacks is one of another part.
    let wanted: Vec<(usize, &String)> = parts.iter().filter_map(|(bone, path)| Some((bone_of(*bone)?, path))).collect();
    let load = |path: &str| {
        let fine = finest(path).and_then(|fine| crate::models::load(game, None, &fine).ok());
        fine.or_else(|| crate::models::load(game, None, path).ok())
    };
    let loaded: Vec<_> = wanted.par_iter().map(|(bone, path)| (*bone, *path, load(path))).collect();
    for (bone, path, part) in loaded {
        let Some(part) = part else { continue };
        let name = path.rsplit('/').next().and_then(|file| file.split('.').next()).unwrap_or(path);
        for (_, drawable) in part.drawables {
            model.parts.push(Part {
                name: name.to_owned(),
                group: "Fitted parts".to_owned(),
                drawable: model.drawables.len(),
                transform: math::IDENTITY,
                visible: true,
                bone: Some(bone),
            });
            model.drawables.push((name.to_owned(), seated(drawable, &world[bone])));
        }
        for (textures, dictionary) in part.external {
            model.add_textures(format!("{textures} ({name})"), dictionary);
        }
    }
    model.sort_materials();
}

/// A part in the space of the vehicle, as its liveries need it. It moves as a whole.
fn seated(drawable: Drawable, bone: &Mat4) -> Drawable {
    let mut drawable = stiff(drawable);
    for mesh in &mut drawable.meshes {
        mesh.positions.iter_mut().for_each(|p| *p = math::transform_point(bone, *p));
        mesh.normals.iter_mut().for_each(|n| *n = math::transform_dir(bone, *n));
    }
    drawable
}

#[cfg(test)]
mod tests;
