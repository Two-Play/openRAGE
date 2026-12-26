//! Whether a model of the game survives the trip through XML: read, written
//! as XML, built from that XML and read once more.

mod collision;

use rage_resource::Resource;

use crate::texture::Texture;

use super::parse::parse_drawable;
use super::{build_ydd_rdr2, build_ydr_rdr2, parse_ydd_xml, parse_ydr_xml, read_dictionary, read_drawable};
use super::{dictionary_drawables, read_textures};
use super::{read_fragment, ydd_xml, ydr_xml, yft_xml};
use collision::same_collision;

/// The XML without its collision, and the collision.
fn split(xml: &str) -> (String, &str) {
    let Some(from) = xml.find("<Bounds type=") else { return (xml.to_owned(), "") };
    let to = xml.rfind("</Bounds>").map_or(from, |at| at + "</Bounds>".len());
    // A collision of one bound ends with its own closing tag, the last `</Bounds>` of the text.
    (format!("{}{}", &xml[..from], &xml[to..]), &xml[from..to])
}

fn same_lines(before: &str, after: &str) -> Result<(), String> {
    match before.lines().zip(after.lines()).position(|(a, b)| a != b) {
        Some(n) => {
            let line = |t: &str| t.lines().nth(n).unwrap_or("").chars().take(120).collect::<String>();
            Err(format!("comes back different at line {}: {:?} instead of {:?}", n + 1, line(after), line(before)))
        }
        None if before.len() != after.len() => Err("comes back with another length".into()),
        None => Ok(()),
    }
}

/// Compares two XML of a drawable, dictionary or fragment: line by line, but their collisions by what they hold.
fn same(before: &str, after: &str) -> Result<(), String> {
    let ((before, old), (after, new)) = (split(before), split(after));
    same_lines(&before, &after)?;
    if old == new {
        return Ok(());
    }
    same_collision(old, new).map_err(|e| format!("its collision comes back different: {e}"))
}

/// Reads the textures of the drawable at `at`, and gives it their pictures
/// when it was parsed from XML.
fn textures_of(res: &Resource, at: u64) -> Result<(Vec<String>, Vec<Texture>), String> {
    let found = read_textures(res, at).map_err(|e| e.to_string())?;
    let textures = found.map(|d| d.textures).unwrap_or_default();
    Ok((textures.iter().map(|t| t.name.clone()).collect(), textures))
}

/// Checks a `.ydr`; gives the bytes of its XML.
pub fn check_ydr_xml(res: &Resource) -> Result<usize, String> {
    let text = |e: rage_resource::ResourceError| e.to_string();
    let (names, textures) = textures_of(res, Resource::ROOT)?;
    let xml = ydr_xml(&read_drawable(res, Resource::ROOT).map_err(text)?, &names);
    let mut drawable = parse_ydr_xml(&xml)?;
    drawable.textures = textures;
    let built = build_ydr_rdr2(&drawable).map_err(|e| format!("not written: {e}"))?;
    let (names, _) = textures_of(&built, Resource::ROOT)?;
    same(&xml, &ydr_xml(&read_drawable(&built, Resource::ROOT).map_err(text)?, &names))?;
    Ok(xml.len())
}

type DictionaryTextures = (Vec<Vec<String>>, Vec<Vec<Texture>>);

/// [`textures_of`] for each drawable of a dictionary.
fn dictionary_textures(res: &Resource) -> Result<DictionaryTextures, String> {
    let drawables = dictionary_drawables(res).map_err(|e| e.to_string())?;
    let found: Vec<_> = drawables.into_iter().map(|at| textures_of(res, at)).collect::<Result<_, _>>()?;
    Ok(found.into_iter().unzip())
}

/// Checks a `.ydd`; gives the bytes of its XML.
pub fn check_ydd_xml(res: &Resource) -> Result<usize, String> {
    let text = |e: rage_resource::ResourceError| e.to_string();
    let (names, textures) = dictionary_textures(res)?;
    let xml = ydd_xml(&read_dictionary(res).map_err(text)?, &names);
    let mut entries = parse_ydd_xml(&xml)?;
    for (entry, textures) in entries.iter_mut().zip(textures) {
        entry.drawable.textures = textures;
    }
    let built = build_ydd_rdr2(&entries).map_err(|e| format!("not written: {e}"))?;
    let (names, _) = dictionary_textures(&built)?;
    same(&xml, &ydd_xml(&read_dictionary(&built).map_err(text)?, &names))?;
    Ok(xml.len())
}

/// Checks the main drawable of a `.yft`: the drawable its XML describes is
/// built on its own, read again and compared; gives the bytes of the XML.
pub fn check_yft_xml(res: &Resource) -> Result<usize, String> {
    let text = |e: rage_resource::ResourceError| e.to_string();
    let (drawable, at) = read_fragment(res).map_err(text)?;
    let (names, textures) = textures_of(res, at)?;
    let xml = yft_xml(&drawable, &names);
    let options = roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() };
    let document = roxmltree::Document::parse_with_options(&xml, options).map_err(|e| e.to_string())?;
    let inner = document.root_element().children().find(|n| n.has_tag_name("Drawable")).ok_or("no <Drawable>")?;
    let mut drawable = parse_drawable(inner)?;
    drawable.textures = textures;
    let built = build_ydr_rdr2(&drawable).map_err(|e| format!("not written: {e}"))?;
    let again = read_drawable(&built, Resource::ROOT).map_err(text)?;
    same(&xml, &yft_xml(&again, &textures_of(&built, Resource::ROOT)?.0))?;
    Ok(xml.len())
}
