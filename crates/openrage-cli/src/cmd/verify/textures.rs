//! `openrage verify --textures`: texture dictionaries and models with textures of their own.

use super::*;

#[derive(Default)]
struct TextureStats {
    dicts: usize,
    textures: usize,
    decoded: usize,
    undecodable: std::collections::BTreeMap<String, usize>,
    errors: Vec<String>,
    models: usize,
    particles: usize,
    particle_textures: usize,
    particle_textures_used: usize,
    particles_grown: usize,
    grown: usize,
    unreadable: Vec<String>,
}

impl CheckStats for TextureStats {
    fn merge(&mut self, other: TextureStats) {
        self.dicts += other.dicts;
        self.textures += other.textures;
        self.decoded += other.decoded;
        self.models += other.models;
        self.particles += other.particles;
        self.particle_textures += other.particle_textures;
        self.particle_textures_used += other.particle_textures_used;
        self.particles_grown += other.particles_grown;
        self.grown += other.grown;
        self.unreadable.extend(other.unreadable);
        self.errors.extend(other.errors);
        for (k, v) in other.undecodable {
            *self.undecodable.entry(k).or_default() += v;
        }
    }

    fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.errors)
    }
}

pub(crate) fn cmd_verify_textures(
    game_dir: &Path,
    within: &str,
    rebuild: bool,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    let starts = archive_roots(game_dir, within, keys)?;
    let started = Instant::now();
    let (mut total, errors) = check_entries(
        &starts,
        |e| e.resource_version().is_some(),
        |a, id, p, s| check_texture_entry(a, id, p, rebuild, s),
    );
    total.unreadable.sort();
    print_texture_stats(&total, &errors, rebuild, started);
    fail_on_errors(&errors)
}

fn check_texture_entry(a: &Rpf7, id: EntryId, p: &str, rebuild: bool, s: &mut TextureStats) {
    // Models and particles with textures of their own: check the writer in memory.
    if rebuild
        && openrage_app::textures::is_particles(p)
        && let rage_rpf::EntryKind::Resource { system_flags, graphics_flags, .. } = a.entry(id).kind
    {
        check_particles_entry(a, id, p, (system_flags, graphics_flags), s);
        return;
    }
    if rebuild
        && openrage_app::textures::gta5_model_ext(p).is_some()
        && let rage_rpf::EntryKind::Resource { system_flags, graphics_flags, .. } = a.entry(id).kind
    {
        check_model_textures_entry(a, id, p, (system_flags, graphics_flags), s);
        return;
    }
    if !a.entry(id).name.to_ascii_lowercase().ends_with(".ytd") || a.entry(id).resource_version().is_none() {
        return;
    }
    s.dicts += 1;
    check_ytd_entry(a, id, p, rebuild, s);
}

fn print_texture_stats(total: &TextureStats, errors: &[String], rebuild: bool, started: Instant) {
    print_failures(errors, 50);
    for (format, n) in &total.undecodable {
        outln!("no preview decoder: {n} textures in {format}");
    }
    if rebuild {
        outln!(
            "{} models with textures of their own checked; a texture twice the size fitted into {} of them",
            total.models,
            total.grown
        );
        outln!(
            "{} particle dictionaries checked ({} textures, {} of them in use); a texture twice the size fitted into {}",
            total.particles,
            total.particle_textures,
            total.particle_textures_used,
            total.particles_grown
        );
        for u in &total.unreadable {
            outln!("skipped (a texture cannot be read, so it cannot be changed): {u}");
        }
    }
    outln!(
        "{} texture dictionaries, {} textures, {} decoded, {} errors ({:.1}s)",
        total.dicts,
        total.textures,
        total.decoded,
        errors.len(),
        started.elapsed().as_secs_f32()
    );
}

/// A particle dictionary: the writer is checked in memory.
fn check_particles_entry(a: &Rpf7, id: EntryId, p: &str, flags: (u32, u32), s: &mut TextureStats) {
    let check = a
        .read_resource(id)
        .map_err(anyhow::Error::from)
        .and_then(|res| openrage_app::textures::particles::check_writer(&res, flags));
    match check {
        Ok(Some(c)) => {
            s.particles += 1;
            s.particle_textures += c.textures;
            s.particle_textures_used += c.in_use;
            s.particles_grown += usize::from(c.grown);
        }
        Ok(None) => {}
        Err(e) => s.errors.push(format!("{p}: particle textures: {e:#}")),
    }
}

/// A model with textures of its own: the writer is checked in memory.
fn check_model_textures_entry(
    a: &Rpf7,
    id: EntryId,
    p: &str,
    (system_flags, graphics_flags): (u32, u32),
    s: &mut TextureStats,
) {
    let check = a
        .read_resource(id)
        .map_err(anyhow::Error::from)
        .and_then(|res| openrage_app::textures::check_model_textures(&res, p, system_flags, graphics_flags));
    match check {
        Ok(openrage_app::textures::ModelCheck::Ok { grown }) => {
            s.models += 1;
            s.grown += grown as usize;
        }
        Ok(openrage_app::textures::ModelCheck::NoTextures) => {}
        Ok(openrage_app::textures::ModelCheck::Unreadable(why)) => s.unreadable.push(format!("{p}: {why}")),
        Err(e) => s.errors.push(format!("{p}: model textures: {e:#}")),
    }
}

/// Parses a texture dictionary (and with `rebuild`, writes it anew) and counts its textures.
fn check_ytd_entry(a: &Rpf7, id: EntryId, p: &str, rebuild: bool, s: &mut TextureStats) {
    let dict = match a.read_resource(id).map_err(anyhow::Error::from).and_then(|r| Ok(rage_formats::ytd::parse(&r)?)) {
        Ok(d) => d,
        Err(e) => return s.errors.push(format!("{p}: {e:#}")),
    };
    s.errors.extend(dict.errors.iter().map(|e| format!("{p}: {e}")));
    if rebuild && dict.errors.is_empty() {
        check_ytd_rebuild(&dict, p, s);
    }
    for t in &dict.textures {
        s.textures += 1;
        match t.to_rgba() {
            Some(_) => s.decoded += 1,
            None => *s.undecodable.entry(t.format.name()).or_default() += 1,
        }
    }
}

fn check_ytd_rebuild(dict: &rage_formats::ytd::TextureDictionary, p: &str, s: &mut TextureStats) {
    let check = rage_formats::ytd_write::rebuild(dict)
        .and_then(|file| rage_resource::Resource::from_rsc7(&file))
        .and_then(|res| rage_formats::ytd::parse(&res));
    match check {
        Ok(back) => {
            if textures_differ(dict, &back) || !back.errors.is_empty() {
                s.errors.push(format!("{p}: rebuilt dictionary differs from the original"));
            }
            check_rebuilt_structures(dict, &back, p, s);
        }
        Err(e) => s.errors.push(format!("{p}: rebuild failed: {e}")),
    }
}

/// Whether two dictionaries hold different textures, by name regardless of order.
fn textures_differ(a: &rage_formats::ytd::TextureDictionary, b: &rage_formats::ytd::TextureDictionary) -> bool {
    let mut a: Vec<_> = a.textures.iter().map(|t| (&t.name, t.width, t.height, t.levels, t.format, &t.data)).collect();
    let mut b: Vec<_> = b.textures.iter().map(|t| (&t.name, t.width, t.height, t.levels, t.format, &t.data)).collect();
    a.sort_by(|x, y| x.0.cmp(y.0));
    b.sort_by(|x, y| x.0.cmp(y.0));
    a != b
}

/// Where a texture's structure holds pointers, which differ between a file and its rebuild.
fn pointer_ranges(layout: rage_formats::ytd::Layout) -> &'static [(usize, usize)] {
    match layout {
        rage_formats::ytd::Layout::Legacy => &[(0x28, 0x30), (0x70, 0x78)],
        rage_formats::ytd::Layout::Enhanced | rage_formats::ytd::Layout::Rdr2 => &[(0x28, 0x40)],
        rage_formats::ytd::Layout::Gta4 => &[(0x14, 0x18), (0x48, 0x4C)],
    }
}

fn masked(t: &[u8], pointers: &[(usize, usize)]) -> Vec<u8> {
    let mut t = t.to_vec();
    for &(from, to) in pointers {
        t[from..to].fill(0);
    }
    t
}

/// Structures must match byte for byte, apart from pointers.
fn check_rebuilt_structures(
    dict: &rage_formats::ytd::TextureDictionary,
    back: &rage_formats::ytd::TextureDictionary,
    p: &str,
    s: &mut TextureStats,
) {
    let pointers = pointer_ranges(dict.layout);
    for (t, st) in dict.textures.iter().zip(&dict.stored) {
        let Some(j) = back.textures.iter().position(|x| x.name == t.name) else { continue };
        let (x, y) = (masked(&st.template, pointers), masked(&back.stored[j].template, pointers));
        if x != y {
            let diffs: Vec<String> =
                (0..x.len()).filter(|&i| x[i] != y[i]).map(|i| format!("{i:#x}: {:02x}→{:02x}", x[i], y[i])).collect();
            s.errors.push(format!(
                "{p}/{}: rebuilt texture structure differs ({}x{} {} mips {}; {})",
                t.name,
                t.width,
                t.height,
                t.format.name(),
                t.levels,
                diffs.join(", ")
            ));
            break;
        }
    }
}
