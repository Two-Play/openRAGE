//! `replace-model` for Red Dead Redemption 2 drawables (`.ydr`).

use crate::*;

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

/// One mesh per OBJ material: material `i` goes to the `i`-th shader the
/// template's geometries use (the last one for further materials), or to
/// `--shader` when given.
fn meshes_of(
    obj: &[openrage_app::obj::ObjMesh],
    usable: &[u16],
    shader: Option<u16>,
) -> Vec<(String, rage_formats::ydr_write::NewMesh)> {
    obj.iter()
        .enumerate()
        .map(|(i, m)| {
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
    if !vpath.to_ascii_lowercase().ends_with(".ydr") {
        bail!("{vpath}: only drawables (.ydr) can be replaced for Red Dead Redemption 2");
    }
    if !o.lods.is_empty() || o.collision.is_some() || o.drawable.is_some() {
        bail!("--lod, --collision and --drawable are not available for Red Dead Redemption 2 drawables yet");
    }
    if o.donor.is_some() {
        bail!("--donor applies only to a collision file (.ybn)");
    }
    if o.mods {
        bail!(
            "--mods is not available for Red Dead Redemption 2 yet: write the file with --out and put it in lml/replace"
        );
    }
    Ok(())
}

/// The new resource file, read back the way the game's files are read.
fn build_file(file: &[u8], written: &rage_resource::Resource) -> Result<Vec<u8>> {
    let bytes = rage_rpf::rpf8::resource_file_with_pages(file, written).context("building the resource file")?;
    let back = rage_rpf::rpf8::parse_resource_file(&bytes).context("the written file does not read back")?;
    let drawable = rage_formats::drawable::parse_ydr_rdr2(&back)?;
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

/// Lists the meshes with the shader each material goes to.
fn print_meshes(meshes: &[(String, rage_formats::ydr_write::NewMesh)]) {
    for (material, mesh) in meshes {
        outln!(
            "material {material:<24} → shader {} ({} vertices, {} triangles)",
            mesh.shader,
            mesh.positions.len(),
            mesh.indices.len() / 3
        );
    }
}

/// Says that the new vertices of a skinned template are bound like its first vertex.
fn warn_if_skinned(template: &rage_resource::Resource) -> Result<()> {
    if rage_formats::ydr_write::is_skinned_rdr2(template)? {
        eprintln!(
            "warning: the drawable is skinned; every vertex of the new meshes is bound to the bones like the \
             first vertex of the original, so it moves as one piece"
        );
    }
    Ok(())
}

pub(crate) fn replace_rdr2_drawable(node: Node, vpath: &str, obj: &Path, o: &ReplaceOptions) -> Result<()> {
    check_options(vpath, o)?;
    let Some(out) = o.out else { bail!("--out is needed") };
    let (file, template) = read_template(node, vpath)?;
    let usable = rage_formats::ydr_write::usable_shaders_rdr2(&template)?;
    let meshes = meshes_of(&read_obj(obj, o)?, &usable, o.shader);
    warn_if_skinned(&template)?;
    print_meshes(&meshes);
    let new: Vec<_> = meshes.into_iter().map(|(_, m)| m).collect();
    let bytes = build_file(&file, &rage_formats::ydr_write::replace_meshes_rdr2(&template, &new)?)?;
    fs::write(out, &bytes).with_context(|| format!("writing {}", out.display()))?;
    outln!("Saved {} ({})", out.display(), human(bytes.len() as u64));
    Ok(())
}
