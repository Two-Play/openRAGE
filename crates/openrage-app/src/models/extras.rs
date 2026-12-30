//! The extras of GTA IV's and V's vehicles: signs, spoilers, roofs and the like,
//! which lie in the body's meshes on bones of their own (`extra_1` to
//! `extra_10`), several at the same place. GTA IV draws a choice of them,
//! by the `ext_` flags of `vehicles.ide`. Each becomes a part to switch on and
//! off; the body's drawable keeps all their triangles, for replacements. A
//! glTF export has every shown extra as an object of its own.

use std::borrow::Cow;

use rage_formats::drawable::{Drawable, Mesh, Skeleton};
use rage_formats::math;

use super::{LoadedModel, Look, Part};

/// The group of the parts that are extras.
const GROUP: &str = "Extras";

/// A set of extras: bit `n` stands for `extra_n`.
type Set = u32;

/// The last extra of GTA IV.
const LAST: u32 = 10;
/// The last number looked for where no rule says which are drawn (GTA V has 12, mods some more).
const MOST: u32 = 16;
const ALL: Set = !0;
const FIRST_FOUR: Set = 0x1e;
const NEXT_FOUR: Set = 0x1e0;
const NINTH: Set = 0x200;

/// What the game may draw of a vehicle's extras.
#[derive(Debug, Default, PartialEq, Eq)]
struct Rule {
    /// Always.
    all: Set,
    /// Exactly one of each.
    one: [Set; 3],
    /// One or none.
    maybe: Set,
    /// Mostly none of `maybe`.
    rare: bool,
}

/// The rule for a vehicle by its type and flags in `vehicles.ide`; `None` for types whose extras are all
/// drawn. A vehicle on the street, in dry weather and without a gang in it (the game then picks other ones).
fn rule(kind: &str, flags: &str) -> Option<Rule> {
    let has = |flag: &str| flags.split('+').any(|f| f.trim().eq_ignore_ascii_case(flag));
    let kind = kind.to_ascii_lowercase();
    if kind == "bike" {
        return Some(Rule { one: [0xe, 0x30, 0x1c0], maybe: 0x600, rare: has("ext_rare"), all: 0 });
    }
    if !matches!(kind.as_str(), "car" | "boat") {
        return None;
    }
    let every = has("ext_all");
    let (mut all, mut one, mut maybe) = match () {
        _ if has("ext_gang") && every => (!NEXT_FOUR, 0, 0),
        _ if has("ext_gang") && has("ext_requi") => (0, FIRST_FOUR, 0),
        _ if has("ext_gang") => (0, 0, FIRST_FOUR),
        _ if (has("ext_conv") || has("ext_sunroof")) && every => (!FIRST_FOUR, FIRST_FOUR, 0),
        _ if has("ext_conv") || has("ext_sunroof") => (0, FIRST_FOUR, !FIRST_FOUR),
        _ if has("ext_taxi") && every => (NEXT_FOUR, 0, 0),
        _ if has("ext_taxi") => (0, NEXT_FOUR, !NEXT_FOUR),
        _ if has("ext_requi") => (0, ALL, 0),
        _ if every => (ALL, 0, 0),
        _ => (0, 0, ALL),
    };
    // Those a script switches on.
    if has("ext_script") {
        one &= !NEXT_FOUR;
        maybe &= !NEXT_FOUR;
    }
    if kind == "car" {
        [&mut all, &mut one, &mut maybe].into_iter().for_each(|set| *set &= !NINTH);
    }
    Some(Rule { all, one: [one, 0, 0], maybe, rare: has("ext_rare") })
}

impl Rule {
    /// The extras to draw of those `there`. Of several the first that is one of the `preferred`, else the first.
    fn choose(&self, there: Set, preferred: Set) -> Set {
        let pick = |set: Set| match set & there & preferred {
            0 => (set & there).isolate_lowest_one(),
            liked => liked.isolate_lowest_one(),
        };
        let maybe = if self.rare { 0 } else { pick(self.maybe) };
        self.one.iter().fold(self.all & there | maybe, |set, one| set | pick(*one))
    }
}

/// The number of an extra's bone (`extra_3`: 3; GTA V has an `extra_ten`).
fn number(bone: &str) -> Option<u32> {
    let bone = bone.to_ascii_lowercase();
    match bone.strip_prefix("extra_")? {
        "ten" => Some(10),
        n => n.parse().ok().filter(|n| (1..=MOST).contains(n)),
    }
}

/// The bone a vertex hangs on most.
fn bone_of(mesh: &Mesh, vertex: u32) -> Option<usize> {
    let (bones, weights) = (mesh.bone_indices.get(vertex as usize)?, mesh.bone_weights.get(vertex as usize)?);
    let strongest = (0..4).max_by(|&a, &b| weights[a].total_cmp(&weights[b]))?;
    Some(usize::from(bones[strongest]))
}

/// The body's extras: their bones by number.
fn bones(skeleton: &Skeleton) -> Vec<(u32, usize)> {
    let numbered = skeleton.bones.iter().enumerate().filter_map(|(bone, b)| Some((number(&b.name)?, bone)));
    let mut found: Vec<(u32, usize)> = numbered.collect();
    found.sort_unstable();
    found
}

/// The extra a bone belongs to: its own or that of a bone above it.
fn extra_above(skeleton: &Skeleton, extras: &[(u32, usize)], mut bone: usize) -> Option<u32> {
    // Never deeper than there are bones: a file could make a ring of them.
    for _ in 0..skeleton.bones.len() {
        if let Some((n, _)) = extras.iter().find(|(_, b)| *b == bone) {
            return Some(*n);
        }
        bone = usize::try_from(skeleton.bones.get(bone)?.parent).ok()?;
    }
    None
}

/// The extras drawn in the body, and those of them that carry a company's sign.
fn drawn(body: &Drawable, extras: &[(u32, usize)]) -> (Set, Set) {
    let (mut there, mut signed) = (0, 0);
    for mesh in &body.meshes {
        let shader = body.shaders.get(usize::from(mesh.shader));
        // A picture of several (`mule_signs`), not the one of the whole vehicle (`mule_sign_1`).
        let is_sign = |name: Option<&str>| name.is_some_and(|t| t.to_ascii_lowercase().contains("_signs"));
        let sign = shader.is_some_and(|s| is_sign(s.base_texture()) || is_sign(s.overlay_texture()));
        for corners in mesh.indices.as_chunks::<3>().0 {
            let Some((n, _)) = bone_of(mesh, corners[0]).and_then(|b| extras.iter().find(|(_, e)| *e == b)) else {
                continue;
            };
            there |= 1 << n;
            signed |= u32::from(sign) << n;
        }
    }
    (there, signed)
}

/// Makes a part of every extra in the body (the first drawable) and shows a choice of them the game could make
/// for a vehicle of this `kind` and these `flags`; all of them for an unknown kind. Returns
/// the bones the body's triangles are told apart by.
pub(super) fn add_parts(
    drawables: &[(String, Drawable)],
    parts: &mut Vec<Part>,
    kind: &str,
    flags: &str,
) -> Vec<usize> {
    let Some((_, body)) = drawables.first() else { return Vec::new() };
    let Some(skeleton) = &body.skeleton else { return Vec::new() };
    let rule = rule(kind, flags);
    let mut extras = bones(skeleton);
    extras.retain(|(n, _)| rule.is_none() || *n <= LAST);
    let (in_body, signed) = drawn(body, &extras);
    // Those that are pieces of their own.
    let mut pieces: Vec<(usize, u32)> = Vec::new();
    for (i, part) in parts.iter().enumerate().filter(|(_, p)| p.visible) {
        let triangles = drawables.get(part.drawable).map_or(0, |(_, d)| d.triangle_count());
        if let Some(n) = part.bone.and_then(|b| extra_above(skeleton, &extras, b)).filter(|_| triangles > 0) {
            pieces.push((i, n));
        }
    }
    let there = pieces.iter().fold(in_body, |set, (_, n)| set | 1 << n);
    let mut shown = rule.map_or(there, |rule| rule.choose(there, signed));
    // What an extra hangs on is drawn with it.
    for &(n, bone) in &extras {
        let above = usize::try_from(skeleton.bones[bone].parent).ok().and_then(|p| extra_above(skeleton, &extras, p));
        if shown >> n & 1 == 1 {
            shown |= above.map_or(0, |a| 1 << a);
        }
    }
    let is_shown = |n: u32| shown >> n & 1 == 1;
    pieces.into_iter().for_each(|(i, n)| parts[i].visible = is_shown(n));
    let mut split = Vec::new();
    for (n, bone) in extras.into_iter().filter(|(n, _)| in_body >> n & 1 == 1) {
        parts.push(Part {
            name: skeleton.bones[bone].name.clone(),
            group: GROUP.into(),
            drawable: 0,
            transform: math::IDENTITY,
            visible: is_shown(n),
            bone: Some(bone),
        });
        split.push(bone);
    }
    split
}

/// A drawable as it goes into a file: one of the model's (`of`), or a piece of it.
pub(super) struct Placed<'a> {
    pub name: &'a str,
    pub drawable: Cow<'a, Drawable>,
    pub of: usize,
}

impl LoadedModel {
    /// The extras by name, those that are drawables of their own as well.
    pub fn extras(&self) -> impl Iterator<Item = (usize, &str)> {
        let is_one = |p: &Part| self.is_extra(p) || p.group != "Damaged" && number(&p.name).is_some();
        self.parts.iter().enumerate().filter(move |(_, p)| is_one(p)).map(|(i, p)| (i, p.name.as_str()))
    }

    /// Shows in `look` the extras `wanted` picks by name, and hides the others.
    pub fn choose_extras(&self, look: &mut Look, wanted: impl Fn(&str) -> bool) {
        for (i, name) in self.extras() {
            if let Some(shown) = look.parts.get_mut(i) {
                *shown = wanted(name);
            }
        }
    }

    /// The model's drawables for a file, and the shown parts with the one each places: the body without its
    /// extras, and behind the model's own drawables (which keep their numbers) one for every shown extra.
    pub(super) fn placed<'a>(&'a self, visible: &'a [bool]) -> (Vec<Placed<'a>>, Vec<(&'a Part, usize)>) {
        let whole = |(of, (name, d)): (usize, &'a (String, Drawable))| Placed { name, drawable: Cow::Borrowed(d), of };
        let mut drawables: Vec<Placed> = self.drawables.iter().enumerate().map(whole).collect();
        let mut parts = Vec::new();
        for (part, d) in self.shown(visible) {
            if self.extras.is_empty() || part.drawable != 0 {
                parts.push((part, part.drawable));
                continue;
            }
            let piece = |mesh: &Mesh| match self.triangles(part, mesh) {
                Cow::Borrowed(_) => mesh.clone(),
                Cow::Owned(triangles) => mesh.piece(&triangles),
            };
            let mut meshes: Vec<Mesh> = d.meshes.iter().map(piece).collect();
            meshes.retain(|m| !m.indices.is_empty());
            // All shaders, as the numbers of the meshes' and the names of the materials go by them.
            let drawable = Drawable { meshes, shaders: d.shaders.clone(), ..Default::default() };
            parts.push((part, drawables.len()));
            let name = if self.is_extra(part) { &part.name } else { &self.drawables[0].0 };
            drawables.push(Placed { name, drawable: Cow::Owned(drawable), of: 0 });
        }
        (drawables, parts)
    }

    /// Whether a part is an extra: a piece of the body, whose drawable holds it as well.
    pub fn is_extra(&self, part: &Part) -> bool {
        part.drawable == 0 && part.group == GROUP && part.bone.is_some_and(|b| self.extras.contains(&b))
    }

    /// The triangles of a mesh of `part`'s drawable that belong to the part: of the body all but the extras',
    /// of an extra its own.
    pub fn triangles<'a>(&self, part: &Part, mesh: &'a Mesh) -> Cow<'a, [u32]> {
        if self.extras.is_empty() || part.drawable != 0 {
            return Cow::Borrowed(&mesh.indices);
        }
        let own = part.bone.filter(|_| self.is_extra(part));
        let extra = |corner: u32| bone_of(mesh, corner).filter(|b| self.extras.contains(b));
        let triangles = mesh.indices.as_chunks::<3>().0;
        if triangles.iter().all(|t| extra(t[0]) == own) {
            return Cow::Borrowed(&mesh.indices);
        }
        Cow::Owned(triangles.iter().filter(|t| extra(t[0]) == own).flatten().copied().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(kind: &str, flags: &str, there: &[u32]) -> Vec<u32> {
        let there = there.iter().fold(0, |set, n| set | 1 << n);
        let shown = rule(kind, flags).unwrap().choose(there, 0);
        (1..=LAST).filter(|n| shown >> n & 1 == 1).collect()
    }

    const EVERY: [u32; 10] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];

    #[test]
    fn the_flags_say_which_extras_go_together() {
        for (flags, shown) in [
            ("noboot", vec![1]),
            ("ext_requi", vec![1]),
            ("ext_rare", vec![]),
            ("ext_all", vec![1, 2, 3, 4, 5, 6, 7, 8, 10]),
            ("ext_all+ext_script", vec![1, 2, 3, 4, 5, 6, 7, 8, 10]),
            // The roofs, and one of the others.
            ("ext_conv", vec![1, 5]),
            ("ext_sunroof+ext_strong", vec![1, 5]),
            ("ext_conv+ext_script", vec![1, 10]),
            ("ext_conv+ext_all", vec![1, 5, 6, 7, 8, 10]),
            // The signs on the roof, and one of the others.
            ("ext_taxi+ext_requi", vec![1, 5]),
            // Those of a gang only when it drives.
            ("ext_gang", vec![1]),
            ("ext_gang+ext_all+ext_strong", vec![1, 2, 3, 4, 10]),
            ("ext_gang+ext_requi", vec![1]),
        ] {
            assert_eq!(choice("car", flags, &EVERY), shown, "{flags}");
        }
        assert_eq!(choice("bike", "", &EVERY), [1, 4, 6, 9]);
        assert_eq!(choice("boat", "ext_all", &EVERY), EVERY);
    }

    #[test]
    fn only_extras_that_are_there_are_chosen() {
        assert_eq!(choice("car", "ext_conv", &[3, 4, 7]), [3, 7]);
        assert_eq!(choice("car", "", &[9]), [0; 0]);
        assert_eq!(
            [number("extra_10"), number("Extra_2"), number("extra_ten"), number("extra_17"), number("extra_x")],
            [Some(10), Some(2), Some(10), None, None]
        );
    }
}
