//! GTA VI files with a text form. Of some the changed text turns back into the file; of the others, the lists of
//! [`super::facts`], it is only to read.
//!
//! The files are taken and given as [`super::rpf9::file`] has them: a resource with the trailer that says how to
//! read it.

use anyhow::{Context, Result, bail};
use rage_formats::anim::{filter6, limits6, ycd_write};
use rage_formats::ybn_write::gta6 as collision;
use rage_formats::ycd_write::gta6::Kind as Motions;
use rage_formats::{hmap, msk, pt6, ypt_script};
use rage_resource::Resource;
use rage_rpf::rpf9::loose;

use super::facts;

/// A kind of GTA VI file with a text form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// A height map tile (`.#hdat`).
    HeightTile,
    /// A mask tile (`.#msk`).
    MaskTile,
    /// Animation filters (`.#fd`).
    Filters,
    /// Joint limits (`.#jd`).
    JointLimits,
    /// Collisions (`.#bn`), as XML.
    Collision,
    /// Clip dictionaries (`.#cd`) and animation dictionaries (`.#ad`), as XML.
    Motions(Motions),
    /// Particle effects (`.#pt`): the values of their curves.
    Particles,
    /// A list of what the file holds, which cannot be put back.
    List,
}

impl Form {
    /// The kind of the GTA VI file called `name`.
    pub fn of(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        Some(match lower.rsplit_once('.')?.1 {
            "#hdat" => Self::HeightTile,
            "#msk" => Self::MaskTile,
            "#fd" => Self::Filters,
            "#jd" => Self::JointLimits,
            "#bn" => Self::Collision,
            "#pt" => Self::Particles,
            "#cd" => Self::Motions(Motions::Clips),
            "#ad" => Self::Motions(Motions::Animations),
            _ if facts::is_listed(&lower) => Self::List,
            _ => return None,
        })
    }

    /// The form of the file called `name` if its text is an XML.
    pub fn xml_of(name: &str) -> Option<Self> {
        Self::of(name).filter(|form| form.extension() == "xml")
    }

    /// What such a file is called, for messages and file dialogs.
    pub fn name(self) -> &'static str {
        match self {
            Self::HeightTile => "GTA VI height map tile",
            Self::MaskTile => "GTA VI mask tile",
            Self::Filters => "GTA VI animation filters",
            Self::JointLimits => "GTA VI joint limits",
            Self::Collision => "GTA VI collision",
            Self::Motions(Motions::Clips) => "GTA VI clip dictionary",
            Self::Motions(Motions::Animations) => "GTA VI animation dictionary",
            Self::Particles => "GTA VI particle effects",
            Self::List => "GTA VI list of contents",
        }
    }

    /// Whether a changed text can be turned back into the file.
    pub fn can_import(self) -> bool {
        self != Self::List
    }

    /// The extension of the text file.
    pub fn extension(self) -> &'static str {
        if matches!(self, Self::Collision | Self::Motions(_)) { "xml" } else { "txt" }
    }

    /// The file called `name` as text.
    pub fn to_text(self, name: &str, data: &[u8]) -> Result<String> {
        match self {
            Self::HeightTile => Ok(hmap::parse(data)?.to_text()),
            Self::MaskTile => Ok(msk::parse(data)?.to_text()),
            Self::List => facts::list_text(&name.to_ascii_lowercase(), data),
            _ => self.resource_text(&resource(data)?.0),
        }
    }

    /// A resource as text.
    fn resource_text(self, res: &Resource) -> Result<String> {
        match self {
            Self::Filters => Ok(filter6::parse(res)?.to_text()),
            Self::JointLimits => Ok(limits6::parse(res)?.to_text()),
            Self::Collision => collision::to_xml(res).map_err(Into::into),
            Self::Motions(kind) => ycd_write::gta6::to_xml(res, kind).map_err(Into::into),
            Self::Particles => Ok(ypt_script::export_values(&pt6::model(res)?)),
            Self::HeightTile | Self::MaskTile | Self::List => bail!("files of this kind are no resources"),
        }
    }

    /// The file an edited text stands for; `None` if the text changes nothing.
    pub fn from_text(self, text: &str, original: &[u8]) -> Result<Option<Vec<u8>>> {
        let edit = match self {
            Self::HeightTile => return Ok(hmap::from_text(text, original)?),
            Self::MaskTile => return Ok(msk::from_text(text, original)?),
            Self::Filters => filter6::from_text,
            Self::JointLimits => limits6::from_text,
            Self::Collision => return with_resource(original, |old| Ok(collision::from_xml(text, old)?)),
            Self::Motions(kind) => {
                return with_resource(original, |old| Ok(ycd_write::gta6::from_xml(text, old, kind)?));
            }
            Self::Particles => {
                return with_resource(original, |old| Ok(ypt_script::apply_values(old, &pt6::model(old)?, text)?));
            }
            Self::List => bail!("this list is only to read: files of this kind cannot be written yet"),
        };
        with_resource(original, |old| Ok(edit(text, old)?))
    }
}

/// The file with what `edit` makes of its resource; `None` if that is nothing new.
pub(crate) fn with_resource(
    original: &[u8],
    edit: impl FnOnce(&Resource) -> Result<Option<Resource>>,
) -> Result<Option<Vec<u8>>> {
    let (old, trailer) = resource(original)?;
    let Some(new) = edit(&old)? else { return Ok(None) };
    let trailer = trailer.with_system_len(new.system.len()).context("the file got too large")?;
    Ok(Some([&new.system, &new.graphics, &trailer.encode()[..]].concat()))
}

/// A resource as Extract saves it, and its trailer.
pub(crate) fn resource(data: &[u8]) -> Result<(Resource, loose::Trailer)> {
    let (content, trailer) = loose::split(data).context("not a resource as Extract saves it")?;
    let (system, graphics) = content.split_at_checked(trailer.parts().0 as usize).context("the file is cut off")?;
    Ok((Resource { version: 0, system: system.to_vec(), graphics: graphics.to_vec() }, trailer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_go_by_the_extension() {
        assert_eq!(Form::of("a/tile_1_2.#HDAT"), Some(Form::HeightTile));
        assert_eq!(Form::of("tile_1_2.#msk"), Some(Form::MaskTile));
        assert_eq!(Form::of("Player.#fd"), Some(Form::Filters));
        assert_eq!(Form::of("ik_biped.#jd"), Some(Form::JointLimits));
        assert_eq!(Form::of("n12_w14_31.#bn"), Some(Form::Collision));
        assert_eq!((Form::xml_of("a.#bn"), Form::xml_of("a.#fd")), (Some(Form::Collision), None));
        assert_eq!((Form::Collision.extension(), Form::Filters.extension()), ("xml", "txt"));
        assert_eq!(Form::of("sit.#cd"), Some(Form::Motions(Motions::Clips)));
        assert_eq!(Form::of("sit-0.#ad").map(Form::extension), Some("xml"));
        assert_eq!(Form::of("a.#cps"), Some(Form::List));
        assert!(!Form::List.can_import() && Form::Filters.can_import());
        assert_eq!((Form::of("a.#map"), Form::of("noextension")), (None, None));
    }

    /// Joint limits without a set, as Extract saves them.
    fn limits() -> Vec<u8> {
        let mut system = vec![0; 0x40];
        system[0x18] = 1;
        let trailer = loose::Trailer {
            prefix: [7; 16],
            system_flags: 0x40,
            graphics_flags: 0,
            type_id: 1,
            name_hash64: Some(5),
            name_hash32: None,
        };
        [&system, &trailer.encode()[..]].concat()
    }

    #[test]
    fn resources_come_with_their_trailer() {
        let file = limits();
        let text = Form::JointLimits.to_text("a.#jd", &file).unwrap();
        assert_eq!(Form::JointLimits.from_text(&text, &file).unwrap(), None);
        let error = Form::JointLimits.to_text("a.#jd", &file[..0x40]).unwrap_err().to_string();
        assert!(error.contains("not a resource as Extract saves it"), "{error}");
    }

    #[test]
    fn a_list_is_only_to_read() {
        assert!(Form::List.from_text("", &limits()).unwrap_err().to_string().contains("only to read"));
        let text = Form::List.to_text("a.mrf", b"no network").unwrap_err().to_string();
        assert!(!text.is_empty());
    }
}
