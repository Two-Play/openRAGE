//! What a replacement did, in words.

use rage_formats::drawable::Drawable;
use rage_formats::ybn_write::{self, FlagSet, flag_names};
use rage_formats::ydr_write::Place;
use rage_resource::Resource;

use super::{Bones, Replacement, Target, gta4};

/// Most names listed in a line.
const LISTED: usize = 20;

fn listed(names: &[String]) -> String {
    match names.len().checked_sub(LISTED).filter(|&more| more > 0) {
        Some(more) => format!("{} and {more} more", names[..LISTED].join(", ")),
        None => names.join(", "),
    }
}

/// What lines about a target begin with, when there are several.
fn place_of(t: &Target, several: bool) -> String {
    match t.place {
        _ if !several => String::new(),
        Place::Main => "body: ".to_owned(),
        Place::Child(_) => format!("{} (own model): ", t.names.join(", ")),
        Place::Entry(_) => format!("{}: ", t.names.first().map_or("", String::as_str)),
    }
}

impl Replacement {
    pub(super) fn imported(&mut self, targets: &[Target], unplaced: &[String], several: bool) {
        for t in targets {
            self.target(t, several);
        }
        if !unplaced.is_empty() {
            let names = listed(unplaced);
            self.warnings.push(format!(
                "left out, as they are named after none of the file's drawables (pick one for them; command line: \
                 --drawable): {names}"
            ));
        }
    }

    fn target(&mut self, t: &Target, several: bool) {
        if !t.left_out.is_empty() {
            let names = listed(&t.left_out);
            self.warnings.push(format!("left out, as the original's cannot be written and stay as they are: {names}"));
        }
        if t.materials.is_empty() {
            return;
        }
        let place = place_of(t, several);
        for (material, m) in &t.materials {
            let texture = m.texture.as_ref().map(|t| format!(", texture {} ({}×{})", t.name, t.width, t.height));
            self.lines.push(format!(
                "{place}material {material:<24} → shader {}{}",
                m.shader,
                texture.unwrap_or_default()
            ));
        }
        if !t.textures_kept.is_empty() {
            let names = listed(&t.textures_kept);
            self.lines.push(format!("{place}kept the shader's own texture (it takes no other): {names}"));
        }
        if let Some(bones) = t.bones() {
            self.bones(bones);
        }
        if matches!(t.place, Place::Child(_)) {
            self.lines.push(format!("parts {} → the model of {}", t.parts.join(", "), t.names.join(", ")));
        }
        if !t.unknown_joints.is_empty() {
            let names = listed(&t.unknown_joints.iter().cloned().collect::<Vec<_>>());
            self.warnings.push(format!(
                "{place}the skeleton has no bones with these names, so what the file binds to them takes the bones of \
                 the original's nearest vertex: {names}"
            ));
        }
        if t.uses_own_weights() {
            self.lines.push(format!("{place}bones and weights from the file"));
        } else if t.is_skinned() {
            self.lines.push(format!("{place}bone weights from the nearest vertex of the original mesh"));
        }
    }

    fn bones(&mut self, bones: &Bones) {
        for (part, bone) in &bones.matched {
            self.lines.push(format!("part {part:<28} → bone {bone}"));
        }
        if !bones.unmatched.is_empty() {
            self.lines.push(format!("parts on the body ({}): {}", bones.body_name(), listed(&bones.unmatched)));
        }
        if !bones.left_out.is_empty() {
            let names = listed(&bones.left_out);
            self.lines.push(format!("left out (the game draws the wheel's own model there): {names}"));
        }
    }

    /// Says which shaders of the original nothing is drawn with any more: often a sign of a material that was
    /// renamed.
    pub(super) fn unused_shaders(&mut self, targets: &[Target]) {
        for t in super::written(targets) {
            let unused: Vec<String> = t
                .usable()
                .filter(|(shader, _)| !t.materials.iter().any(|(_, m)| m.shader == *shader))
                .map(|(_, name)| name)
                .collect();
            if !unused.is_empty() {
                let place = place_of(t, targets.len() > 1);
                self.lines
                    .push(format!("{place}materials of the original that are no longer used: {}", listed(&unused)));
            }
        }
    }

    pub(super) fn closest_level(&mut self, t: &Target, several: bool, read: &Drawable) {
        let place =
            if several { format!("{}: ", t.names.first().map_or("body", String::as_str)) } else { String::new() };
        self.lines.push(format!(
            "{place}closest level: {} meshes, {} vertices, {} triangles",
            read.meshes.len(),
            read.vertex_count(),
            read.triangle_count()
        ));
    }

    pub(super) fn summary(&mut self, levels: usize) {
        self.lines.push(format!("{levels} detail level(s) written, file of {} KB", self.file.len().div_ceil(1024)));
    }

    pub(super) fn collision_materials(&mut self, matched: &[(String, Option<String>)], else_: &str) {
        for (material, name) in matched {
            self.lines.push(format!("collision material {material:<20} → {}", name.as_deref().unwrap_or(else_)));
        }
    }

    pub(super) fn gta4_collision(&mut self, done: &gta4::ImportedCollision) {
        self.collision_materials(&done.materials, "that of the original's nearest surface");
        self.lines.push(format!("collision: {} triangles in {} bounds", done.triangles, done.bounds));
    }

    /// What each written layer of a Red Dead Redemption 2 collision is, one line each.
    pub(super) fn layers(&mut self, res: &Resource) {
        for (i, (type_flags, include)) in ybn_write::layer_flags_rdr2(res).into_iter().enumerate() {
            self.lines.push(format!(
                "layer {i}: {} | collides with {}",
                flag_names(type_flags, FlagSet::Type),
                flag_names(include, FlagSet::Include)
            ));
        }
    }
}
