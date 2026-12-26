//! Red Dead Redemption 2 drawables, drawable dictionaries and fragments as XML,
//! with the textures they carry.

use std::collections::HashSet;

use anyhow::Result;
use rage_formats::texture::Texture;
use rage_formats::ydr_xml::{self, dictionary_drawables, read_dictionary, read_drawable, read_fragment, read_textures};
use rage_resource::Resource;

/// A model as XML and what belongs to it.
pub struct ModelXml {
    pub xml: String,
    /// The textures of the model, once each.
    pub textures: Vec<Texture>,
    /// The textures that could not be read.
    pub problems: Vec<String>,
    /// The parts of the model that are not in the XML.
    pub left_out: Vec<String>,
}

#[derive(Default)]
struct Collected {
    textures: Vec<Texture>,
    names: HashSet<String>,
    problems: Vec<String>,
    left_out: Vec<String>,
}

impl Collected {
    /// Adds the textures of the drawable at `at` and returns their names.
    fn add(&mut self, res: &Resource, at: u64) -> Result<Vec<String>> {
        let Some(dictionary) = read_textures(res, at)? else { return Ok(Vec::new()) };
        self.problems.extend(dictionary.errors);
        let names = dictionary.textures.iter().map(|t| t.name.clone()).collect();
        let new = dictionary.textures.into_iter().filter(|t| self.names.insert(t.name.clone()));
        self.textures.extend(new);
        Ok(names)
    }

    fn left_out(&mut self, ignored: &[String]) {
        for element in ignored {
            let note = format!("{element} is not in the XML yet");
            if !self.left_out.contains(&note) {
                self.left_out.push(note);
            }
        }
    }

    fn finish(self, xml: String) -> ModelXml {
        ModelXml { xml, textures: self.textures, problems: self.problems, left_out: self.left_out }
    }
}

fn export_drawable(res: &Resource) -> Result<ModelXml> {
    let mut collected = Collected::default();
    let drawable = read_drawable(res, Resource::ROOT)?;
    collected.left_out(&drawable.ignored);
    let names = collected.add(res, Resource::ROOT)?;
    let xml = ydr_xml::ydr_xml(&drawable, &names);
    Ok(collected.finish(xml))
}

fn export_dictionary(res: &Resource) -> Result<ModelXml> {
    let mut collected = Collected::default();
    let entries = read_dictionary(res)?;
    let mut names = Vec::new();
    for (entry, at) in entries.iter().zip(dictionary_drawables(res)?) {
        collected.left_out(&entry.drawable.ignored);
        names.push(collected.add(res, at)?);
    }
    let xml = ydr_xml::ydd_xml(&entries, &names);
    Ok(collected.finish(xml))
}

fn export_fragment(res: &Resource) -> Result<ModelXml> {
    let mut collected = Collected::default();
    let (drawable, at) = read_fragment(res)?;
    collected.left_out(&drawable.ignored);
    let names = collected.add(res, at)?;
    let xml = ydr_xml::yft_xml(&drawable, &names);
    Ok(collected.finish(xml))
}

/// The kinds of model files that have an XML form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelKind {
    Drawable,
    Dictionary,
    Fragment,
}

/// The XML of a `.ydr`, `.ydd` or `.yft`.
pub fn export(res: &Resource, kind: ModelKind) -> Result<ModelXml> {
    match kind {
        ModelKind::Drawable => export_drawable(res),
        ModelKind::Dictionary => export_dictionary(res),
        ModelKind::Fragment => export_fragment(res),
    }
}
