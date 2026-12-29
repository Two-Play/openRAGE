//! `openrage materials`: the shaders of a model with their textures and numbers, and changing them.

use anyhow::ensure;
use openrage_app::materials::{self, Materials, Presets, bucket, change, show};
use rage_formats::materials::{Change, Edit, Material, Value};

use crate::*;

/// What to change, as written on the command line.
pub(crate) struct MaterialEdits<'a> {
    pub(crate) sets: &'a [String],
    pub(crate) presets: &'a [String],
    pub(crate) buckets: &'a [String],
}

impl MaterialEdits<'_> {
    fn is_empty(&self) -> bool {
        self.sets.is_empty() && self.presets.is_empty() && self.buckets.is_empty()
    }
}

pub(crate) fn cmd_materials(
    game_dir: Option<&Path>,
    path: &str,
    drawable: Option<usize>,
    wanted: &MaterialEdits<'_>,
    save: Option<&Path>,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    let on_disk = is_disk_path(path);
    let game = || game_dir.context("no game directory configured; run `openrage --game <DIR> keys` first");
    let read = || match on_disk {
        true => materials::read_on_disk(Path::new(path)),
        false => materials::read(game()?, keys.clone(), path),
    };
    let found = read()?;
    let of_game = || game_dir.map(|g| Presets::of_game(g, keys.clone(), found.layout)).unwrap_or_default();
    if wanted.is_empty() {
        ensure!(save.is_none(), "--save needs something to change: --set, --preset or --bucket");
        list(&found, drawable, &of_game());
        return Ok(());
    }
    let presets = if wanted.presets.is_empty() { Presets::default() } else { of_game() };
    let edits = edits(&found, drawable, wanted, &presets)?;
    let gta6 = found.layout == rage_formats::materials::Layout::Gta6;
    if gta6 && !on_disk && save.is_none() {
        eprintln!("note: {}", openrage_app::gta6::install::NOT_LOADED);
    }
    let written = match (save, on_disk) {
        (Some(file), _) => {
            let data = match on_disk {
                true => materials::edited_on_disk(Path::new(path), &presets, &edits)?,
                false => materials::edited(game()?, keys.clone(), path, &presets, &edits)?,
            };
            fs::write(file, data).with_context(|| format!("writing {}", file.display()))?;
            file.to_path_buf()
        }
        (None, true) => {
            materials::apply_on_disk(Path::new(path), &presets, &edits)?;
            Path::new(path).to_path_buf()
        }
        (None, false) => materials::apply(game()?, keys.clone(), path, &presets, &edits)?,
    };
    let undo = if save.is_none() && !on_disk { ". Undo with `openrage undo`." } else { "." };
    outln!("{} change(s) written to {}{undo}", edits.len(), written.display());
    Ok(())
}

/// Lists the materials of one drawable, or of all.
fn list(found: &Materials, drawable: Option<usize>, presets: &Presets) {
    for (d, group) in found.groups.iter().enumerate().filter(|(d, _)| drawable.is_none_or(|only| only == *d)) {
        if found.groups.len() > 1 {
            outln!("Drawable {d}:");
        }
        for (i, m) in group.materials.iter().enumerate() {
            let preset = m.preset.as_ref().map(|p| format!(", preset {p}")).unwrap_or_default();
            let drawn = materials::BUCKETS.get(usize::from(m.bucket)).map(|b| format!(" ({b})")).unwrap_or_default();
            outln!("{i:>3} {}{preset}, bucket {}{drawn}", m.shader, m.bucket);
            let others: Vec<&str> = presets.of(m).iter().map(|p| p.name.as_str()).collect();
            if others.len() > 1 {
                outln!("      presets it can have: {}", others.join(", "));
            }
            let shared: Vec<String> = group.sharing(i).iter().map(usize::to_string).collect();
            if !shared.is_empty() {
                outln!("      shares its parameters with material {}: they change together", shared.join(", "));
            }
            for p in &m.params {
                let inside = matches!(p.value, Value::Texture { inside: true, .. });
                outln!("      {} = {}{}", p.name, show(&p.value), if inside { "  (in the model)" } else { "" });
            }
        }
    }
}

/// The materials `which` names, by their number or by the name of their shader.
fn named<'a>(materials: &'a [Material], which: &str) -> Result<Vec<(usize, &'a Material)>> {
    let number: Option<usize> = which.trim().parse().ok();
    let fits = |i: usize, m: &Material| number == Some(i) || m.shader.eq_ignore_ascii_case(which.trim());
    let found: Vec<_> = materials.iter().enumerate().filter(|(i, m)| fits(*i, m)).collect();
    ensure!(!found.is_empty(), "the model has no material {which}: list them with `openrage materials PATH`");
    Ok(found)
}

fn edits(
    found: &Materials,
    drawable: Option<usize>,
    wanted: &MaterialEdits<'_>,
    presets: &Presets,
) -> Result<Vec<Edit>> {
    let count = found.groups.len();
    let group = match drawable {
        None if count > 1 => {
            bail!("the model has {count} drawables: say which one with --drawable (0 to {})", count - 1)
        }
        chosen => chosen.unwrap_or(0),
    };
    let materials = &found.groups.get(group).with_context(|| format!("the model has no drawable {group}"))?.materials;
    let mut out = Vec::new();
    for preset in wanted.presets {
        let (which, name) = preset.split_once('=').context("--preset expects MATERIAL=PRESET")?;
        for (material, m) in named(materials, which)? {
            let preset = presets.fitting(m, name.trim())?;
            out.push(Edit { group, material, change: Change::Preset(preset.name.clone(), preset.bucket) });
        }
    }
    for text in wanted.buckets {
        let (which, value) = text.split_once('=').context("--bucket expects MATERIAL=BUCKET")?;
        let bucket = bucket(value)?;
        out.extend(named(materials, which)?.iter().map(|(material, _)| Edit {
            group,
            material: *material,
            change: Change::Bucket(bucket),
        }));
    }
    for set in wanted.sets {
        let (target, value) = set.split_once('=').context("--set expects MATERIAL:PARAMETER=VALUE")?;
        let (which, name) = target.split_once(':').context("--set expects MATERIAL:PARAMETER=VALUE")?;
        for (material, m) in named(materials, which)? {
            let param = m.params.iter().position(|p| p.name.eq_ignore_ascii_case(name.trim()));
            let i = param.with_context(|| format!("material {material} ({}) has no parameter {name}", m.shader))?;
            out.push(Edit { group, material, change: change(i, &m.params[i], value)? });
        }
    }
    Ok(out)
}
