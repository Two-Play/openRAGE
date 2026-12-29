//! Converting an extracted file in place, with the converters the previews and exports use.

use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use rage_formats::texture::Texture;
use rage_formats::ytd::TextureDictionary;
use rage_resource::Resource;
use rage_rpf::vfs::Node;

use super::files::free_path;
use super::{Conversion, Game, Source, TextureFormat};
use crate::metadata::{self, Xml};
use crate::rdr2::model_xml::ModelKind;

pub(super) struct Context<'a> {
    pub(super) source: &'a Source,
    pub(super) game: Game,
}

/// Replaces the extracted file `path` (the game's `vpath`) by its converted
/// form. Returns what could not be converted inside it (single textures).
/// On an error the file is left as it is. `left_out` gets what the new form
/// of the file does not have.
pub(super) fn convert(
    ctx: &Context,
    conversion: Conversion,
    path: &Path,
    vpath: &str,
    left_out: &mut Vec<String>,
) -> Result<Vec<String>> {
    match conversion {
        Conversion::Xml => convert_xml(ctx, path, vpath).map(|()| Vec::new()),
        Conversion::Textures(format) => convert_textures(ctx, format, path, vpath),
        Conversion::Glb => convert_model(ctx, path, vpath).map(|()| Vec::new()),
        Conversion::Obj => convert_obj(ctx, path, vpath).map(|()| Vec::new()),
        Conversion::ModelXml => convert_model_xml(path, left_out),
        Conversion::Wav => convert_audio(ctx, path),
        Conversion::OpenFormats => convert_openformats(ctx, path).map(|()| Vec::new()),
    }
}

/// `name.ydr` becomes `name.odr` and a folder `name` with its meshes and textures, as OpenIV exports it (the
/// same for `.yft`, `.ydd` and `.ytd`, and for GTA IV's `.wdr`, `.wft`, `.wdd` and `.wtd`); `name.awc` becomes
/// `name.oac` and a folder with its sounds.
fn convert_openformats(ctx: &Context, path: &Path) -> Result<()> {
    if !matches!(ctx.game, Game::Gta5(_) | Game::Gta4) {
        bail!("openFormats are written for files of GTA V and GTA IV only");
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let data = fs::read(path)?;
    let files = if crate::audio::is_audio(&name) {
        crate::audio::export_oac(&crate::audio::parse(data, ctx.source.keys.as_deref())?, &name)?
    } else if matches!(ctx.game, Game::Gta4) {
        crate::openformats::export(&Resource::from_rsc5(&data)?, &name)?
    } else {
        crate::openformats::export(&Resource::from_rsc7(&data)?, &name)?
    };
    fs::remove_file(path)?;
    crate::openformats::write_files(path.parent().unwrap_or(Path::new(".")), &files)?;
    Ok(())
}

/// An audio container becomes WAV files: a stream (music, speech) one `name.wav` of all its channels, a
/// container of sounds a folder `name` with one `0x<id>.wav` per sound, named as OpenIV names them. Returns the
/// sounds that could not be decoded.
fn convert_audio(ctx: &Context, path: &Path) -> Result<Vec<String>> {
    let data = fs::read(path)?;
    let awc = match ctx.game {
        Game::Rdr2 => rage_formats::awc::Awc::parse_rdr2(data)?,
        _ => crate::audio::parse(data, ctx.source.keys.as_deref())?,
    };
    if awc.stream_format.is_some() {
        return write_stream(&awc, path).map(|()| Vec::new());
    }
    let sounds = decode_sounds(&awc)?;
    fs::remove_file(path)?;
    let folder = free_path(path.with_extension(""));
    fs::create_dir_all(&folder)?;
    Ok(sounds.into_iter().filter_map(|(file, pcm)| write_sound(&folder, &file, pcm).err()).collect())
}

/// A streamed container (all channels in one) as `name.wav` in place of `path`.
fn write_stream(awc: &rage_formats::awc::Awc, path: &Path) -> Result<()> {
    let wav = awc.decode_stream()?.to_wav();
    let target = free_path(path.with_extension("wav"));
    fs::write(&target, wav).with_context(|| format!("writing {}", target.display()))?;
    Ok(fs::remove_file(path)?)
}

type Decoded = Result<rage_formats::awc::Pcm, rage_formats::awc::AwcError>;

/// Every sound of a container with its file name; an error when there is none or none can be decoded.
fn decode_sounds(awc: &rage_formats::awc::Awc) -> Result<Vec<(String, Decoded)>> {
    let sounds: Vec<(String, Decoded)> =
        awc.sounds.iter().enumerate().map(|(i, s)| (format!("0x{:08X}.wav", s.id), awc.decode_sound(i))).collect();
    match sounds.first() {
        None => bail!("the container has no sounds"),
        Some((file, Err(e))) if sounds.iter().all(|(_, pcm)| pcm.is_err()) => {
            bail!("no sound could be decoded ({file}: {e})")
        }
        _ => Ok(sounds),
    }
}

/// Writes one decoded sound into `folder`; the error names the file.
fn write_sound(folder: &Path, file: &str, pcm: Decoded) -> Result<(), String> {
    let pcm = pcm.map_err(|e| format!("{file}: {e}"))?;
    fs::write(folder.join(file), pcm.to_wav()).map_err(|e| format!("{file}: {e}"))
}

/// `name.yft` becomes `name.glb`. The model is loaded from the game, as the viewer loads it: with the
/// textures of the dictionaries it uses, which the extracted file alone does not have.
fn convert_model(ctx: &Context, path: &Path, vpath: &str) -> Result<()> {
    let model = crate::models::load(&ctx.source.game_dir, ctx.source.keys.clone(), vpath)?;
    let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let glb = crate::models::to_glb(&model, &stem, &model.default_look()).context("the model has nothing to export")?;
    let target = free_path(path.with_extension("glb"));
    fs::write(&target, glb).with_context(|| format!("writing {}", target.display()))?;
    Ok(fs::remove_file(path)?)
}

/// `name.#dr` becomes `name.#dr.obj`, which can be changed and imported again.
fn convert_obj(ctx: &Context, path: &Path, vpath: &str) -> Result<()> {
    if ctx.game != Game::Gta6 {
        bail!("OBJ files are written for GTA VI models only; glTF is written for all");
    }
    let rpf = rage_rpf::Rpf9::open_loose(path).with_context(|| format!("{vpath} cannot be read"))?;
    let obj = crate::gta6::geometry::to_obj(&rpf, 0)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let target = free_path(path.with_file_name(format!("{name}.obj")));
    fs::write(&target, obj).with_context(|| format!("writing {}", target.display()))?;
    Ok(fs::remove_file(path)?)
}

/// `name.ydr` becomes `name.ydr.xml` and, for one with textures of its own, a folder `name` with them as DDS
/// files, where the XML's importers look for them. Returns the textures that could not be read.
fn convert_model_xml(path: &Path, left_out: &mut Vec<String>) -> Result<Vec<String>> {
    let res =
        rage_rpf::rpf8::parse_resource_file(&fs::read(path)?).context("not a resource of Red Dead Redemption 2")?;
    let kind = if has_extension(path, "ydd") {
        ModelKind::Dictionary
    } else if has_extension(path, "yft") {
        ModelKind::Fragment
    } else {
        ModelKind::Drawable
    };
    let export = crate::rdr2::model_xml::export(&res, kind)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let target = free_path(path.with_file_name(format!("{name}.xml")));
    let problems = export.save(&target, &path.with_extension(""))?;
    fs::remove_file(path)?;
    left_out.extend(export.left_out);
    Ok(problems)
}

/// `name.ymap` becomes `name.ymap.xml`, as the XML export names it.
fn convert_xml(ctx: &Context, path: &Path, vpath: &str) -> Result<()> {
    let xml = load_xml(ctx, path, vpath)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let target = free_path(path.with_file_name(format!("{name}.xml")));
    fs::write(&target, xml.text).with_context(|| format!("writing {}", target.display()))?;
    Ok(fs::remove_file(path)?)
}

/// A dictionary becomes a folder named after it, like OpenIV's export; a loose `.dds` stays a single file.
fn convert_textures(ctx: &Context, format: TextureFormat, path: &Path, vpath: &str) -> Result<Vec<String>> {
    if has_extension(path, "dds") {
        return convert_dds(format, path).map(|()| Vec::new());
    }
    if has_extension(path, "tag") {
        return convert_thumbnail(format, path).map(|()| Vec::new());
    }
    let dict = load_dictionary(ctx, path, vpath)?;
    fs::remove_file(path)?;
    let folder = free_path(path.with_extension(""));
    fs::create_dir_all(&folder)?;
    Ok(dict.textures.iter().filter_map(|t| write_texture(&folder, t, format).err()).collect())
}

/// A loose `.dds` becomes a `.png`; as DDS it is already what is asked for.
fn convert_dds(format: TextureFormat, path: &Path) -> Result<()> {
    let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let texture = rage_formats::dds::from_dds(&name, &fs::read(path)?)?;
    if format == TextureFormat::Dds {
        return Ok(());
    }
    let png = png_of(&texture).map_err(anyhow::Error::msg)?;
    let target = free_path(path.with_extension("png"));
    fs::write(&target, png).with_context(|| format!("writing {}", target.display()))?;
    Ok(fs::remove_file(path)?)
}

/// The picture of a clip recorded in GTA IV becomes a `.png`; it has no DDS form and stays as it is then.
fn convert_thumbnail(format: TextureFormat, path: &Path) -> Result<()> {
    if format == TextureFormat::Dds {
        return Ok(());
    }
    let picture = crate::pictures::decode("clip.tag", &fs::read(path)?)?;
    let target = free_path(path.with_extension("png"));
    fs::write(&target, rage_formats::png(picture.width, picture.height, &picture.rgba)?)?;
    Ok(fs::remove_file(path)?)
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

/// The metadata file as XML. GTA VI resources lose their layout when
/// extracted, so they are read from the archive again.
fn load_xml(ctx: &Context, path: &Path, vpath: &str) -> Result<Xml> {
    match ctx.game {
        Game::Gta6 => metadata::load(&ctx.source.game_dir, ctx.source.keys.clone(), vpath),
        Game::Rdr2 => rdr2_xml(&fs::read(path)?),
        _ => {
            crate::audiodata::register_names(&ctx.source.game_dir, ctx.source.keys.clone(), vpath);
            metadata::from_bytes(&fs::read(path)?)
        }
    }
}

/// A Red Dead Redemption 2 metadata file as extracted: an RSC8 resource, or PSO, RBF or text.
fn rdr2_xml(data: &[u8]) -> Result<Xml> {
    match rage_rpf::rpf8::parse_resource_file(data) {
        Some(res) if rage_formats::meta::is_meta(res.version) => metadata::from_resource(&res),
        Some(res) => bail!("resource version {} is not a meta file", res.version),
        None => metadata::from_bytes_rdr2(data),
    }
}

/// The texture dictionary in the extracted file (GTA VI: read from the archive again, see [`load_xml`]).
fn load_dictionary(ctx: &Context, path: &Path, vpath: &str) -> Result<TextureDictionary> {
    match ctx.game {
        Game::Gta6 => gta6_dictionary(ctx, vpath),
        Game::Gta4 => gta4_dictionary(path),
        Game::Rdr2 => rdr2_dictionary(&fs::read(path)?),
        Game::Gta5(_) => gta5_dictionary(path),
    }
}

fn gta4_dictionary(path: &Path) -> Result<TextureDictionary> {
    let res = Resource::from_rsc5(&fs::read(path)?)?;
    Ok(rage_formats::ytd::parse_gta4(&res)?)
}

fn gta5_dictionary(path: &Path) -> Result<TextureDictionary> {
    let res = Resource::from_rsc7(&fs::read(path)?)?;
    if has_extension(path, "ypt") {
        return rage_formats::ypt::parse(&res)?.textures.context("the particle dictionary has no textures");
    }
    Ok(rage_formats::ytd::parse(&res)?)
}

fn gta6_dictionary(ctx: &Context, vpath: &str) -> Result<TextureDictionary> {
    match ctx.source.resolve(vpath)? {
        Node::Rpf9File(rpf, i) => crate::textures::gta6_dictionary(&rpf, i),
        _ => bail!("not a file inside an archive"),
    }
}

fn rdr2_dictionary(data: &[u8]) -> Result<TextureDictionary> {
    let res = rage_rpf::rpf8::parse_resource_file(data).context("not an RSC8 resource")?;
    Ok(rage_formats::ytd::parse_rdr2(&res)?)
}

/// The texture's largest level as a PNG file; the error names the texture.
fn png_of(t: &Texture) -> Result<Vec<u8>, String> {
    let rgba = t.to_rgba().ok_or_else(|| format!("{}: no PNG decoder for {}", t.name, t.format.name()))?;
    rage_formats::png(t.width, t.height, &rgba).map_err(|e| format!("{}: {e}", t.name))
}

/// Writes one texture into `folder`; the error names the texture.
pub(super) fn write_texture(folder: &Path, t: &Texture, format: TextureFormat) -> Result<(), String> {
    let (ext, data) = match format {
        TextureFormat::Dds => ("dds", rage_formats::dds::to_dds(t)),
        TextureFormat::Png => ("png", png_of(t)?),
    };
    fs::write(folder.join(crate::textures::export_name(&t.name, ext)), data).map_err(|e| format!("{}: {e}", t.name))
}
