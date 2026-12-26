//! `replace-model` for Red Dead Redemption 2 drawables (`.ydr`), drawable dictionaries (`.ydd`: ped
//! parts, clothing) and fragments (`.yft`).

use crate::*;

use rage_formats::ydr_write::Place;

use super::edit::ReplaceOptions;

/// The drawable at `node` as a resource, and its file (`RSC8` header and pages).
pub(super) fn read_template(node: Node, vpath: &str) -> Result<(Vec<u8>, rage_resource::Resource)> {
    match node {
        Node::Rpf8File(rpf, i) => {
            let entry = rpf.entries().and_then(|e| e.get(i)).with_context(|| format!("{vpath} not found"))?;
            Ok((rpf.resource_file(entry)?, rpf.read_resource(entry)?))
        }
        Node::PlainFile(path) => {
            let file = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
            let res = rage_rpf::rpf8::parse_resource_file(&file)
                .with_context(|| format!("{vpath} is not an RSC8 resource file"))?;
            Ok((file, res))
        }
        _ => bail!("{vpath} is not a file inside an archive"),
    }
}

/// The place of `material` among `materials`, added at the end if new.
fn material_index(materials: &mut Vec<String>, material: &str) -> usize {
    materials.iter().position(|m| m == material).unwrap_or_else(|| {
        materials.push(material.to_owned());
        materials.len() - 1
    })
}

/// One mesh per OBJ material: the `i`-th material seen goes to the `i`-th
/// shader the template's geometries use (the last one for further materials),
/// or to `--shader` when given. `materials` holds those seen in the levels
/// before, so that a material keeps its shader in every level.
fn meshes_of(
    obj: &[openrage_app::obj::ObjMesh],
    usable: &[u16],
    shader: Option<u16>,
    materials: &mut Vec<String>,
) -> Vec<(String, rage_formats::ydr_write::NewMesh)> {
    obj.iter()
        .map(|m| {
            let i = material_index(materials, &m.material);
            let shader = shader.unwrap_or_else(|| usable[i.min(usable.len() - 1)]);
            let mesh = rage_formats::ydr_write::NewMesh {
                shader,
                positions: m.positions.clone(),
                normals: m.normals.clone(),
                uvs: m.uvs.clone(),
                indices: m.indices.clone(),
                ..Default::default()
            };
            (m.material.clone(), mesh)
        })
        .collect()
}

/// Refuses what the Red Dead Redemption 2 writer cannot do yet.
fn check_options(vpath: &str, o: &ReplaceOptions) -> Result<()> {
    let lower = vpath.to_ascii_lowercase();
    if ![".ydr", ".ydd", ".yft"].iter().any(|e| lower.ends_with(e)) {
        bail!("{vpath}: only drawables (.ydr, .ydd) and fragments (.yft) can be replaced for Red Dead Redemption 2");
    }
    if o.lods.len() > 3 {
        bail!("at most three further detail levels (--lod)");
    }
    if o.collision.is_some() {
        bail!("--collision is not available for Red Dead Redemption 2 models yet");
    }
    if o.drawable.is_some() && !lower.ends_with(".ydd") {
        bail!("--drawable applies only to a drawable dictionary (.ydd)");
    }
    if o.donor.is_some() {
        bail!("--donor applies only to a collision file (.ybn)");
    }
    if o.out.is_none() && !o.mods {
        bail!("--out or --mods is needed");
    }
    Ok(())
}

/// `--mods` replaces files of the game's archives. Such a file may already be a
/// loose one in `lml/replace`, from an earlier run.
fn check_destination(game_dir: &Path, vpath: &str, o: &ReplaceOptions) -> Result<()> {
    if o.mods && openrage_app::mods::install::split(game_dir, vpath).is_none() {
        bail!("--mods needs a file inside the game's archives; use --out for a loose file");
    }
    Ok(())
}

/// Which drawable of the template is written: the only one, or for a `.ydd` the one `--drawable`
/// names (by name, `0x` hash or index).
fn choose_place(template: &rage_resource::Resource, vpath: &str, drawable: Option<&str>) -> Result<Place> {
    if !vpath.to_ascii_lowercase().ends_with(".ydd") {
        return Ok(Place::Main);
    }
    let hashes = rage_formats::ydr_write::entry_hashes_rdr2(template)?;
    let Some(wanted) = drawable else {
        if hashes.len() == 1 {
            return Ok(Place::Entry(0));
        }
        let names: Vec<String> = hashes.iter().map(|&h| rage_formats::names::value(h)).collect();
        bail!("{vpath} has {} drawables, pick one with --drawable: {}", hashes.len(), names.join(", "));
    };
    let hash = wanted.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok());
    let hash = hash.unwrap_or_else(|| rage_core::hash::joaat(wanted));
    hashes
        .iter()
        .position(|&h| h == hash)
        .or_else(|| wanted.parse().ok().filter(|&i| i < hashes.len()))
        .map(Place::Entry)
        .with_context(|| format!("{vpath} has no drawable {wanted}"))
}

/// A ped part is found by its file's name: a dictionary whose single drawable is named like the
/// template file takes the name of the output file.
fn follow_file_name(written: &mut rage_resource::Resource, vpath: &str, out: &Path) -> Result<()> {
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let (old, new) = (stem(Path::new(vpath)), stem(out));
    let hashes = rage_formats::ydr_write::entry_hashes_rdr2(written)?;
    if old != new && hashes == [rage_core::hash::joaat(&old)] {
        rage_formats::ydr_write::rename_entry_rdr2(written, rage_core::hash::joaat(&new))?;
        outln!("drawable renamed from {old} to {new}, like the file");
    }
    Ok(())
}

/// The new resource file, read back the way the game's files are read.
fn build_file(file: &[u8], written: &rage_resource::Resource, place: Place) -> Result<Vec<u8>> {
    let bytes = rage_rpf::rpf8::resource_file_with_pages(file, written).context("building the resource file")?;
    let back = rage_rpf::rpf8::parse_resource_file(&bytes).context("the written file does not read back")?;
    let drawable = match place {
        Place::Entry(i) => rage_formats::drawable::parse_ydd_rdr2(&back)?
            .into_iter()
            .nth(i)
            .map(|(_, d)| d)
            .context("the written drawable does not read back")?,
        _ if back.version == rage_formats::ydr_write::VERSION_YFT_RDR2 => {
            rage_formats::drawable::parse_fragment_rdr2(&back)?.drawable
        }
        _ => rage_formats::drawable::parse_ydr_rdr2(&back)?,
    };
    outln!(
        "{} mesh(es), {} vertices, {} triangles after reading back",
        drawable.meshes.len(),
        drawable.vertex_count(),
        drawable.triangle_count()
    );
    Ok(bytes)
}

/// The OBJ file's meshes, one per material, and a warning for each thing of
/// the OBJ the writer does not use.
fn read_obj(obj: &Path, o: &ReplaceOptions) -> Result<Vec<openrage_app::obj::ObjMesh>> {
    let text = fs::read_to_string(obj).with_context(|| format!("reading {}", obj.display()))?;
    let meshes = openrage_app::obj::read(&text).with_context(|| format!("reading {}", obj.display()))?;
    let dir = obj.parent().unwrap_or(Path::new("."));
    let has_textures = openrage_app::obj::materials(&text, dir).values().any(|m| m.texture.is_some());
    if o.textures && has_textures {
        eprintln!(
            "warning: the textures of the OBJ's materials are not used for Red Dead Redemption 2 drawables; \
             the drawable keeps its own"
        );
    }
    Ok(meshes)
}

/// The meshes of one detail level, listed with their materials.
fn level_meshes(
    obj: &Path,
    usable: &[u16],
    o: &ReplaceOptions,
    materials: &mut Vec<String>,
) -> Result<Vec<rage_formats::ydr_write::NewMesh>> {
    let meshes = meshes_of(&read_obj(obj, o)?, usable, o.shader, materials);
    for (material, mesh) in &meshes {
        outln!(
            "{} material {material:<24} → shader {} ({} vertices, {} triangles)",
            obj.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            mesh.shader,
            mesh.positions.len(),
            mesh.indices.len() / 3
        );
    }
    Ok(meshes.into_iter().map(|(_, m)| m).collect())
}

/// The meshes of the main OBJ and of the `--lod` ones, one list per detail level.
fn read_levels(obj: &Path, usable: &[u16], o: &ReplaceOptions) -> Result<Vec<Vec<rage_formats::ydr_write::NewMesh>>> {
    let mut materials = Vec::new();
    std::iter::once(obj)
        .chain(o.lods.iter().map(PathBuf::as_path))
        .map(|f| level_meshes(f, usable, o, &mut materials))
        .collect()
}

/// Says that the new vertices of a skinned template take the bones of the nearest vertex.
fn warn_if_skinned(template: &rage_resource::Resource, place: Place) -> Result<()> {
    if rage_formats::ydr_write::is_skinned_rdr2_at(template, place)? {
        eprintln!(
            "warning: the drawable is skinned; the new vertices take the bones and weights of the nearest vertex of the \
             original, as an OBJ has none of its own"
        );
    }
    Ok(())
}

/// The drawable to take the shaders, bones and size from. With `--mods` that is
/// the original in the game's archive, so that an earlier run (whose loose file
/// `node` is) neither limits the shaders nor leaves its meshes in the file; the
/// loose file is only used when the game's archive has nothing of that name.
fn template_node(game_dir: &Path, node: Node, vpath: &str, o: &ReplaceOptions, keys: Option<Arc<GtaVKeys>>) -> Node {
    if !o.mods {
        return node;
    }
    match vfs::resolve(game_dir, vpath, keys) {
        Ok(original @ Node::Rpf8File(..)) => original,
        _ => node,
    }
}

/// Writes the new file to `--out` and installs it with `--mods`.
fn save(
    game_dir: &Path,
    vpath: &str,
    obj: &Path,
    o: &ReplaceOptions,
    bytes: Vec<u8>,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    if let Some(out) = o.out {
        fs::write(out, &bytes).with_context(|| format!("writing {}", out.display()))?;
        outln!("Saved {} ({})", out.display(), human(bytes.len() as u64));
    }
    if o.mods {
        let name = obj.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let description = format!("Replaced the meshes of {vpath} with {name}");
        super::edit::cmd_edit(game_dir, vpath, Op::Set(bytes), &description, keys)?;
    }
    Ok(())
}

/// The template's file with the drawable's meshes replaced by those of the OBJ files.
fn replaced_file(node: Node, vpath: &str, obj: &Path, o: &ReplaceOptions) -> Result<Vec<u8>> {
    let (file, template) = read_template(node, vpath)?;
    let place = choose_place(&template, vpath, o.drawable)?;
    let usable = rage_formats::ydr_write::usable_shaders_rdr2_at(&template, place)?;
    warn_if_skinned(&template, place)?;
    let levels = read_levels(obj, &usable, o)?;
    let levels: Vec<&[_]> = levels.iter().map(Vec::as_slice).collect();
    let mut written = rage_formats::ydr_write::replace_lods_rdr2_at(&template, place, &levels)?;
    // With --mods the file keeps the name it has in the game, so only --out can rename.
    if let (Place::Entry(_), Some(out)) = (place, o.out) {
        follow_file_name(&mut written, vpath, out)?;
    }
    build_file(&file, &written, place)
}

pub(crate) fn replace_rdr2_drawable(
    game_dir: &Path,
    node: Node,
    vpath: &str,
    obj: &Path,
    o: &ReplaceOptions,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    check_options(vpath, o)?;
    check_destination(game_dir, vpath, o)?;
    let template = template_node(game_dir, node, vpath, o, keys.clone());
    let bytes = replaced_file(template, vpath, obj, o)?;
    save(game_dir, vpath, obj, o, bytes, keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An RPF8 archive (RDR2) with a plain entry table and one resource (a [`resource`] file).
    fn archive(name: &str, bytes: &[u8]) -> Vec<u8> {
        let mut out = 0x5250_4638u32.to_le_bytes().to_vec();
        out.extend(1u32.to_le_bytes());
        out.extend((name.len() as u32 + 1).to_le_bytes());
        out.extend(rage_rpf::rpf8::PLAINTEXT.to_le_bytes());
        out.extend([b'y', 0]);
        out.extend([0u8; 256]);
        let (hash, ext) = rage_rpf::rpf8::path_hash(name, 'y');
        let on_disk = (bytes.len() as u64).next_multiple_of(16);
        let first = u64::from(hash) | 0xFF << 40 | u64::from(ext) << 48 | 1 << 56;
        let second = on_disk >> 4 | (0x200u64 >> 4) << 28;
        // The last word of a resource holds its page flags: one system page of 16 bytes.
        for word in [first, second, 16] {
            out.extend(word.to_le_bytes());
        }
        out.resize(0x200, 0);
        out.extend(bytes);
        out.resize(0x200 + on_disk as usize, 0);
        out.extend(name.bytes().chain([0]));
        out
    }

    /// A resource file of one 16-byte system page filled with `fill`.
    fn resource(fill: u8) -> Vec<u8> {
        let mut out = b"RSC8".to_vec();
        out.extend(162u32.to_le_bytes());
        out.extend(16u64.to_le_bytes());
        out.extend([fill; 16]);
        out
    }

    #[test]
    fn mods_replaces_its_own_file_and_starts_from_the_original() {
        for ext in ["ydr", "ydd", "yft"] {
            check_mods(ext);
        }
    }

    fn check_mods(ext: &str) {
        let name = format!("x.{ext}");
        // Under the build folder, like the scratch folders of other tests.
        let game = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp/openrage-cli-rdr2-model")
            .join(format!("{}-{ext}", std::process::id()));
        let _ = fs::remove_dir_all(&game);
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("RDR2.exe"), b"").unwrap();
        fs::write(game.join("levels.rpf"), archive(&name, &resource(0))).unwrap();
        let vpath = format!("levels.rpf/{name}");
        let vpath = vpath.as_str();
        let o = ReplaceOptions {
            out: None,
            mods: true,
            donor: None,
            shader: None,
            lods: &[],
            textures: false,
            drawable: None,
            collision: None,
        };
        for fill in [1, 2] {
            check_destination(&game, vpath, &o).unwrap();
            save(&game, vpath, Path::new("new.obj"), &o, resource(fill), None).unwrap();
            let node = rage_mods::resolve(&game, vpath, None).unwrap().0;
            assert!(matches!(node, Node::PlainFile(_)), "a loose file of lml/replace");
            let (file, template) = read_template(node, vpath).unwrap();
            assert_eq!((file, template.system), (resource(fill), vec![fill; 16]));
            // The next run starts from the original in the archive, not from this file.
            let node = rage_mods::resolve(&game, vpath, None).unwrap().0;
            let (_, template) = read_template(template_node(&game, node, vpath, &o, None), vpath).unwrap();
            assert_eq!(template.system, vec![0; 16]);
        }
        // A file that only exists loose is its own template.
        let loose = game.join(format!("loose.{ext}"));
        fs::write(&loose, resource(7)).unwrap();
        let node = template_node(&game, Node::PlainFile(loose), &format!("levels.rpf/none.{ext}"), &o, None);
        assert_eq!(read_template(node, "none").unwrap().1.system, vec![7; 16]);
        assert!(check_destination(&game, &format!("loose.{ext}"), &o).is_err());
        fs::remove_dir_all(&game).unwrap();
    }

    #[test]
    fn a_material_keeps_its_shader_in_every_level() {
        let mesh = |material: &str| openrage_app::obj::ObjMesh { material: material.into(), ..Default::default() };
        let mut materials = Vec::new();
        let shaders = |obj: &[openrage_app::obj::ObjMesh], materials: &mut Vec<String>| {
            meshes_of(obj, &[3, 5, 7], None, materials).iter().map(|(_, m)| m.shader).collect::<Vec<_>>()
        };
        assert_eq!(shaders(&[mesh("wood"), mesh("iron")], &mut materials), [3, 5]);
        // A level without the first material: the second stays on its shader.
        assert_eq!(shaders(&[mesh("iron"), mesh("glass")], &mut materials), [5, 7]);
    }

    /// A dictionary of `hashes.len()` drawables: only the header and lists, enough to pick one.
    fn dictionary(hashes: &[u32]) -> rage_resource::Resource {
        let mut s = vec![0u8; 0x100];
        let sys = rage_resource::Resource::ROOT;
        s[0x20..0x28].copy_from_slice(&(sys + 0x40).to_le_bytes());
        s[0x30..0x38].copy_from_slice(&(sys + 0x80).to_le_bytes());
        s[0x38..0x3A].copy_from_slice(&(hashes.len() as u16).to_le_bytes());
        for (i, hash) in hashes.iter().enumerate() {
            s[0x40 + i * 4..0x44 + i * 4].copy_from_slice(&hash.to_le_bytes());
            s[0x80 + i * 8..0x88 + i * 8].copy_from_slice(&(sys + 0xC0).to_le_bytes());
        }
        let version = rage_formats::ydr_write::VERSION_YDR_RDR2;
        rage_resource::Resource { version, system: s, graphics: Vec::new() }
    }

    #[test]
    fn the_drawable_of_a_dictionary_is_picked_by_name_hash_or_index() {
        let two = dictionary(&[rage_core::hash::joaat("head_000"), 7]);
        let pick = |wanted| choose_place(&two, "a.ydd", wanted);
        assert_eq!(pick(Some("Head_000")).unwrap(), Place::Entry(0));
        assert_eq!(pick(Some("0x7")).unwrap(), Place::Entry(1));
        assert_eq!(pick(Some("1")).unwrap(), Place::Entry(1));
        assert!(pick(Some("2")).is_err());
        assert!(pick(None).is_err());
        assert_eq!(choose_place(&dictionary(&[7]), "a.ydd", None).unwrap(), Place::Entry(0));
        assert_eq!(choose_place(&two, "a.yft", None).unwrap(), Place::Main);
    }

    #[test]
    fn a_drawable_named_like_its_file_follows_the_new_file_name() {
        let hashes = |r: &rage_resource::Resource| rage_formats::ydr_write::entry_hashes_rdr2(r).unwrap();
        let mut named = dictionary(&[rage_core::hash::joaat("vest_000")]);
        follow_file_name(&mut named, "x/vest_000.ydd", Path::new("y/hair_000.ydd")).unwrap();
        assert_eq!(hashes(&named), [rage_core::hash::joaat("hair_000")]);
        let mut other = dictionary(&[7]);
        follow_file_name(&mut other, "x/vest_000.ydd", Path::new("y/hair_000.ydd")).unwrap();
        assert_eq!(hashes(&other), [7]);
    }
}
