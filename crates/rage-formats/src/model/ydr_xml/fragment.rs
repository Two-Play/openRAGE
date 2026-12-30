//! The main drawable of a fragment (`.yft`) from the `RDR2Fragment` XML.
//!
//! A fragment is more than its drawable: physics, breakable parts and cloth are
//! in the game's file only. So the drawable the XML describes goes into a
//! fragment that exists, the template, which keeps the rest and its skeleton.

use std::collections::HashMap;

use rage_resource::{Resource, ResourceError};
use roxmltree::Document;

use super::Drawable;
use super::build::{Dictionary, Out, bad, write_drawable_for};
use super::parse::{child, parse_drawable, refuse_lights};
use crate::drawable::{fragment_skeleton_rdr2, parse_fragment_rdr2};
use crate::ydr_write::{VERSION_YFT_RDR2, set_page_count, writable_fragment_drawable};

/// What the new drawable replaces in the template's: the shader group, then
/// the bounds, detail levels, switch distances and render flags.
const REPLACED: [std::ops::Range<usize>; 2] = [0x10..0x18, 0x20..0x90];

/// The drawable an `RDR2Fragment` document describes. Everything else it has
/// is listed in [`Drawable::ignored`].
pub fn parse_yft_xml(xml: &str) -> Result<Drawable, String> {
    let options = roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() };
    let document = Document::parse_with_options(xml, options).map_err(|e| format!("not an XML document: {e}"))?;
    let root = document.root_element();
    if !root.has_tag_name("RDR2Fragment") {
        return Err(format!("the root element is <{}>, not <RDR2Fragment>", root.tag_name().name()));
    }
    refuse_lights(root)?;
    let mut drawable = parse_drawable(child(root, "Drawable").ok_or("the fragment has no <Drawable>")?)?;
    let others = root.children().filter(|n| n.is_element()).map(|n| n.tag_name().name());
    let left_out = others.filter(|n| !["Name", "Drawable", "Lights"].contains(n)).map(str::to_string);
    drawable.ignored.extend(left_out);
    // The template's embedded textures stay.
    if !drawable.embedded.is_empty() {
        drawable.ignored.push("ShaderGroup/TextureDictionary".into());
    }
    // So does its collision.
    if drawable.collision.take().is_some() {
        drawable.ignored.push("Bounds".into());
    }
    Ok(drawable)
}

/// Where the template's main drawable is and how many bones it has, if
/// `drawable` can take its place.
fn check_template(template: &Resource, drawable: &Drawable) -> Result<(u64, usize), ResourceError> {
    if template.version != VERSION_YFT_RDR2 {
        return Err(bad(format!("the template has version {}, not {VERSION_YFT_RDR2} (a .yft)", template.version)));
    }
    let at = writable_fragment_drawable(template)?;
    let fragment = parse_fragment_rdr2(template)?;
    if !fragment.children.is_empty() || !fragment.cloths.is_empty() {
        return Err(bad("this fragment has cloth or parts with meshes, which use the shaders that would be replaced"));
    }
    if drawable.lods.iter().flatten().any(|m| !m.bones.is_empty()) {
        return Err(bad("skinned models cannot be written into a fragment"));
    }
    let skeleton = fragment_skeleton_rdr2(template)?;
    let tags: Vec<u16> = skeleton.map_or_else(Vec::new, |s| s.bones.iter().map(|b| b.tag).collect());
    if let Some(own) = &drawable.skeleton
        && !own.bones.iter().map(|b| b.tag).eq(tags.iter().copied())
    {
        return Err(bad("the skeleton of the XML is not the template's, which is the one that stays"));
    }
    Ok((at, tags.len().max(1)))
}

/// Where each texture of the dictionary at `dictionary` is, by its name in
/// lower case.
fn texture_addresses(template: &Resource, dictionary: u64) -> Result<HashMap<String, u64>, ResourceError> {
    let list = template.u64(dictionary + 0x30)?;
    let count = u64::from(template.u16(dictionary + 0x38)?);
    (0..count)
        .map(|i| {
            let texture = template.u64(list + i * 8)?;
            let name = template.string(template.u64(texture + 0x28)?)?;
            Ok((name.to_lowercase(), texture))
        })
        .collect()
}

/// The textures embedded in the template's drawable at `at`, which stay.
fn embedded_dictionary(template: &Resource, at: u64) -> Result<Dictionary, ResourceError> {
    let group = template.u64(at + 0x10)?;
    let dictionary = if group == 0 { 0 } else { template.u64(group + 0x08)? };
    let textures = if dictionary == 0 { HashMap::new() } else { texture_addresses(template, dictionary)? };
    Ok(Dictionary { at: dictionary, textures })
}

/// `template`, a Red Dead Redemption 2 `.yft`, with `drawable` as the shaders
/// and meshes of its main drawable. The skeleton, the physics, the collision
/// and the embedded textures stay the template's: a shader that names one of
/// those textures uses it.
/// Refused are fragments whose other parts would lose their shaders (cloth,
/// children with meshes) and skinned models.
pub fn replace_yft_rdr2(template: &Resource, drawable: &Drawable) -> Result<Resource, ResourceError> {
    let (at, bones) = check_template(template, drawable)?;
    let drawable = Drawable { skeleton: None, collision: None, ..drawable.clone() };
    let mut out = Out::after(template.system.clone());
    let textures = embedded_dictionary(template, at)?;
    let new = write_drawable_for(&mut out, &drawable, bones, Some(&textures))?;
    for range in REPLACED {
        let bytes = out.from(new)[range.clone()].to_vec();
        out.patch(at + range.start as u64, &bytes);
    }
    let mut system = out.into_system();
    set_page_count(&mut system);
    Ok(Resource { version: template.version, system, graphics: template.graphics.clone() })
}
