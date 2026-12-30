//! Files with a text form that turns back into the file. GTA IV: placement files (`.wpl`), animation
//! dictionaries (`.wad`), effect lists (`.wpfl`), path nodes (`.nod`), navigation meshes (`.wnv`), vehicle
//! recordings (`.rrr`), web pages (`.whm`), vehicle scripts (`.rbs`), facial shapes (`.wbs`), streaming lists
//! (`.srl`), audio configurations (`.dat11` to `.dat16`) and control maps (`default0.cfg`). GTA V: path nodes
//! (`.ynd`), as XML, and streaming lists. GTA V and Red Dead Redemption 2: navigation meshes (`.ynv`) and the resources of
//! [`rage_formats::forms`], as XML too.

use std::path::Path;

use anyhow::{Context, Result, bail};
use rage_formats::forms::{Kind, root_element};
use rage_formats::{carrec, controls, ivconf, nod, srl, wad_write, wbs, whm, wnv, wpfl, ynd, ynv};
use rage_resource::Resource;

/// Kinds of files with a text form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextForm {
    Placements,
    Animations,
    Effects,
    Paths,
    NavMesh,
    /// Vehicle recordings.
    Recording,
    /// Pages of the in-game internet, as HTML.
    WebPage,
    /// What is done to vehicle models when they are loaded: text with zeros at its end.
    VehicleScript,
    /// How heads of cutscenes move for every expression.
    Faces,
    /// What cutscenes load and when.
    Streaming,
    /// Sounds, curves and other entries of the audio configuration.
    AudioConfig,
    /// What the game's actions are bound to.
    Controls,
    /// GTA V's path nodes.
    PathsV,
    /// Navigation meshes of GTA V and Red Dead Redemption 2.
    NavMeshV,
    /// A resource of GTA V or Red Dead Redemption 2.
    Resource(Kind),
}

impl TextForm {
    /// The kind of the file called `name`, if it has a text form.
    pub fn of(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        match lower.rsplit_once('.')?.1 {
            "wpl" => Some(Self::Placements),
            "wpfl" => Some(Self::Effects),
            "nod" => Some(Self::Paths),
            "ynd" => Some(Self::PathsV),
            "ynv" => Some(Self::NavMeshV),
            "wnv" => Some(Self::NavMesh),
            "wad" => Some(Self::Animations),
            "rrr" => Some(Self::Recording),
            "whm" => Some(Self::WebPage),
            "rbs" => Some(Self::VehicleScript),
            "wbs" => Some(Self::Faces),
            "srl" => Some(Self::Streaming),
            "dat11" | "dat12" | "dat15" | "dat16" => Some(Self::AudioConfig),
            "cfg" if is_control_map(&lower) => Some(Self::Controls),
            _ => Kind::of(name).map(Self::Resource),
        }
    }

    /// The kind an XML is of, by its root element.
    pub fn of_xml(xml: &str) -> Option<Self> {
        match root_element(xml)? {
            "PathNodes" => Some(Self::PathsV),
            "NavMesh" => Some(Self::NavMeshV),
            _ => Kind::of_xml(xml).map(Self::Resource),
        }
    }

    /// Whether the window shows and edits the text. Those of the others are
    /// several megabytes long.
    pub fn in_window(self) -> bool {
        !matches!(self, Self::Animations | Self::Effects | Self::Faces | Self::AudioConfig | Self::NavMeshV)
    }

    /// Whether GTA V has files of this kind.
    pub fn in_gta5(self) -> bool {
        self.is_gta5() || self == Self::Streaming
    }

    /// Whether these are files of GTA V, which are resources and open as models too.
    pub fn is_gta5(self) -> bool {
        matches!(self, Self::PathsV | Self::NavMeshV | Self::Resource(_)) && self != Self::Resource(Kind::PoseMatchers)
    }

    /// Whether these are files of Red Dead Redemption 2.
    pub fn is_rdr2(self) -> bool {
        matches!(self, Self::NavMeshV | Self::Resource(_))
            && !matches!(self, Self::Resource(Kind::PoseMatcher | Kind::Collisions))
    }

    /// Whether the text is XML, as for all but GTA IV's files.
    pub fn is_xml(self) -> bool {
        self.is_gta5() || self.is_rdr2()
    }

    /// The text of a file whose text [is XML](Self::is_xml).
    pub fn to_xml(self, data: &[u8]) -> Result<crate::metadata::Xml> {
        let (text, _) = self.to_text(None, data)?;
        Ok(crate::metadata::Xml { text, encoding: crate::metadata::Encoding::Meta, root: None, errors: Vec::new() })
    }

    /// The name of the format.
    pub fn name(self) -> &'static str {
        match self {
            Self::Placements => "GTA IV placement file",
            Self::Animations => "GTA IV animations",
            Self::Effects => "GTA IV effect list",
            Self::Paths => "GTA IV path nodes",
            Self::NavMesh => "GTA IV navigation mesh",
            Self::Recording => "GTA IV vehicle recording",
            Self::WebPage => "GTA IV web page",
            Self::VehicleScript => "GTA IV vehicle script",
            Self::Faces => "GTA IV facial shapes",
            Self::Streaming => "streaming list",
            Self::AudioConfig => "GTA IV audio configuration",
            Self::Controls => "GTA IV control maps",
            Self::PathsV => "GTA V path nodes",
            Self::NavMeshV => "navigation mesh",
            Self::Resource(kind) => kind.name(),
        }
    }

    /// What the number of [`TextForm::to_text`] counts.
    pub fn counts(self) -> &'static str {
        match self {
            Self::Placements => "records",
            Self::Animations => "animations",
            Self::Effects => "effects and rules",
            Self::Paths | Self::PathsV => "nodes",
            Self::NavMesh | Self::NavMeshV => "polygons",
            Self::Recording => "moments",
            Self::WebPage => "nodes",
            Self::VehicleScript => "lines",
            Self::Faces => "expressions",
            Self::Streaming => "steps",
            Self::AudioConfig => "entries",
            Self::Controls => "actions",
            Self::Resource(kind) => kind.counts(),
        }
    }

    /// The file as text, and how much it holds. `game` is for names of models.
    pub fn to_text(self, game: Option<&Path>, data: &[u8]) -> Result<(String, usize)> {
        match self {
            Self::Placements => super::wpl_to_text(game, data),
            Self::Animations => {
                let dictionary = wad_write::read(&Resource::from_rsc5(data)?)?;
                Ok((dictionary.to_text()?, dictionary.names().len()))
            }
            Self::Effects => Ok(wpfl::text::to_text(&Resource::from_rsc5(data)?)?),
            Self::Paths => {
                let nodes = nod::parse(data)?;
                Ok((nodes.to_text(), nodes.vehicles.len() + nodes.peds.len()))
            }
            Self::NavMesh => {
                let mesh = wnv::parse(&Resource::from_rsc5(data)?)?;
                Ok((mesh.to_text(), mesh.polygons.len()))
            }
            Self::Recording => {
                let moments = carrec::parse(data)?;
                Ok((carrec::to_text(&moments), moments.len()))
            }
            Self::WebPage => {
                let page = whm::parse(&Resource::from_rsc5(data)?)?;
                Ok((page.to_html(), page.len()))
            }
            Self::Faces => {
                let faces = wbs::parse(&Resource::from_rsc5(data)?)?;
                Ok((faces.to_text(), faces.expressions()))
            }
            Self::Streaming => {
                // One of GTA V's three is the XML the game's tools made the others from.
                if crate::metadata::is_xml_text(data) {
                    let text = padded_text(data)?.replace("\r\n", "\n");
                    let steps = streaming_steps(&text)?;
                    return Ok((text, steps));
                }
                let (steps, order) = srl::parse(data)?;
                let index = game.filter(|_| order == srl::Order::Little).map(super::texture_index);
                // (The names in GTA V's lists are those of its models.)
                if let Some(game) = game.filter(|_| order == srl::Order::Big) {
                    crate::world::register_names(game);
                }
                let text = srl::to_text(&steps, |h| match order {
                    srl::Order::Little => index.as_ref().and_then(|i| i.model_name(h)),
                    srl::Order::Big => Some(rage_formats::names::value(h)).filter(|n| is_one_name(n, h)),
                });
                Ok((text, steps.len()))
            }
            Self::AudioConfig => {
                let config = ivconf::parse(data)?;
                Ok((config.to_text(), config.len()))
            }
            Self::Controls => {
                let maps = controls::parse(data)?;
                Ok((controls::to_text(&maps), maps.iter().map(Vec::len).sum()))
            }
            Self::VehicleScript => {
                let text = padded_text(data)?.replace("\r\n", "\n");
                let lines = text.lines().count();
                Ok((text, lines))
            }
            Self::Resource(kind) => Ok(kind.to_xml(&crate::forms::resource_of(kind, data)?)?),
            Self::PathsV | Self::NavMeshV => self.resource_to_xml(&crate::forms::resource(data)?),
        }
    }

    /// A resource whose text [is XML](Self::is_xml), and how much it holds.
    pub fn resource_to_xml(self, res: &Resource) -> Result<(String, usize)> {
        match self {
            Self::PathsV => {
                let nodes = ynd::read(res)?;
                Ok((nodes.to_xml(), nodes.len()))
            }
            Self::NavMeshV => Ok(ynv::to_xml(res)?),
            Self::Resource(kind) => Ok(kind.to_xml(res)?),
            _ => bail!("the text of a {} is no XML", self.name()),
        }
    }

    /// The file an edited text stands for; `None` if the text changes
    /// nothing. What the text does not say is taken from `original`.
    pub fn from_text(self, text: &str, original: &[u8]) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Placements => {
                let data = super::wpl_from_text(text, Some(original))?;
                Ok((data != original).then_some(data))
            }
            Self::Animations => {
                let (_, flags) = rage_resource::rsc5_header(original).context("no RSC5 header")?;
                let mut dictionary = wad_write::read(&Resource::from_rsc5(original)?)?;
                let changes = dictionary.apply_text(text)?;
                if !changes.any() {
                    return Ok(None);
                }
                let file = dictionary.write(flags)?;
                // What was written must say what the text says.
                let back = wad_write::read(&Resource::from_rsc5(&file)?)?;
                anyhow::ensure!(back.same_as(&dictionary), "the written animations do not read back the same");
                Ok(Some(file))
            }
            Self::Effects => {
                let (_, flags) = rage_resource::rsc5_header(original).context("no RSC5 header")?;
                Ok(wpfl::text::from_text(&Resource::from_rsc5(original)?, flags, text)?)
            }
            Self::Paths => {
                let data = nod::from_text(text, &nod::parse(original)?)?.write()?;
                Ok((data != original).then_some(data))
            }
            Self::NavMesh => {
                let (_, flags) = rage_resource::rsc5_header(original).context("no RSC5 header")?;
                Ok(wnv::from_text(&Resource::from_rsc5(original)?, flags, text)?)
            }
            Self::Recording => {
                let data = carrec::write(&carrec::from_text(text)?);
                Ok((data != original).then_some(data))
            }
            Self::WebPage => {
                let (_, flags) = rage_resource::rsc5_header(original).context("no RSC5 header")?;
                Ok(whm::from_html(&Resource::from_rsc5(original)?, flags, text)?)
            }
            Self::Faces => {
                let (_, flags) = rage_resource::rsc5_header(original).context("no RSC5 header")?;
                Ok(wbs::from_text(&Resource::from_rsc5(original)?, flags, text)?)
            }
            Self::Streaming => {
                let data = if crate::metadata::is_xml_text(original) {
                    streaming_steps(text)?;
                    with_padding(text, original)?
                } else {
                    srl::write(&srl::from_text(text, rage_core::hash::joaat)?, srl::parse(original)?.1)
                };
                Ok((data != original).then_some(data))
            }
            Self::AudioConfig => {
                let data = ivconf::from_text(text)?.write()?;
                Ok((data != original).then_some(data))
            }
            Self::Controls => {
                let data = controls::write(&controls::from_text(text, &controls::parse(original)?)?);
                Ok((data != original).then_some(data))
            }
            Self::VehicleScript => {
                let data = with_padding(text, original)?;
                Ok((data != original).then_some(data))
            }
            Self::PathsV => Ok(ynd::from_xml(&Resource::from_rsc7(original)?, text)?),
            Self::NavMeshV => crate::forms::nav_mesh_from_xml(original, text),
            Self::Resource(kind) => crate::forms::from_xml(kind, original, text),
        }
    }
}

/// How many steps a streaming list has that is XML; an error if it is none.
fn streaming_steps(xml: &str) -> Result<usize> {
    let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{FEFF}')).context("not well-formed XML")?;
    let root = doc.root_element();
    anyhow::ensure!(root.has_tag_name("CStreamingRequestRecord"), "not the XML of a streaming list");
    let frames = root.children().find(|n| n.has_tag_name("Frames")).context("the list has no <Frames>")?;
    Ok(frames.children().filter(|n| n.has_tag_name("Item")).count())
}

/// Whether `name` is the name of `hash` and one word, which a line of a streaming list can hold.
fn is_one_name(name: &str, hash: u32) -> bool {
    let word = !name.is_empty() && !name.starts_with("0x") && !name.contains(char::is_whitespace);
    word && rage_core::hash::joaat(name) == hash
}

/// `default0.cfg` and the like: other files with this extension are plain text.
fn is_control_map(lower: &str) -> bool {
    let name = lower.rsplit('/').next().unwrap_or(lower);
    let number = name.strip_prefix("default").and_then(|n| n.strip_suffix(".cfg"));
    number.is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
}

/// Files in the game's older archives are padded with zeros to whole sectors.
const SECTOR: usize = 2048;

/// The text of a file padded with zeros.
fn padded_text(data: &[u8]) -> Result<&str> {
    let end = data.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
    let text = std::str::from_utf8(&data[..end]).context("not a text")?;
    anyhow::ensure!(!text.contains('\0'), "not a text");
    Ok(text)
}

/// `text` with the line ends and the padding of `original`.
fn with_padding(text: &str, original: &[u8]) -> Result<Vec<u8>> {
    anyhow::ensure!(!text.contains('\0'), "a zero character cannot be in the text");
    let mut text = text.replace("\r\n", "\n");
    if padded_text(original)?.contains("\r\n") {
        text = text.replace('\n', "\r\n");
    }
    let mut data = text.into_bytes();
    if original.last() == Some(&0) {
        data.resize(data.len().next_multiple_of(SECTOR), 0);
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_maps_go_by_their_whole_name() {
        assert_eq!(TextForm::of("common/data/Controls/Default2.cfg"), Some(TextForm::Controls));
        assert_eq!((TextForm::of("settings.cfg"), TextForm::of("default.cfg")), (None, None));
        let file = b"CMAP\x01\0\0\0\x01\0\0\0\x06\0\0\0\0\x01\0\0\0\0\0\0";
        let (text, actions) = TextForm::Controls.to_text(None, file).unwrap();
        assert_eq!((actions, TextForm::Controls.from_text(&text, file).unwrap()), (1, None));
        let changed = TextForm::Controls.from_text(&text.replace("0x100\n", "0x200\n"), file).unwrap().unwrap();
        assert_eq!((changed[17], changed.len()), (2, file.len()));
    }

    #[test]
    fn a_streaming_list_keeps_the_layout_of_its_game() {
        let form = TextForm::Streaming;
        let steps = [srl::Step { load: vec![7], release: vec![] }, srl::Step { load: vec![], release: vec![7] }];
        for order in [srl::Order::Little, srl::Order::Big] {
            let file = srl::write(&steps, order);
            let (text, count) = form.to_text(None, &file).unwrap();
            assert_eq!((count, form.from_text(&text, &file).unwrap()), (2, None));
            let new =
                form.from_text(&text.replace("release 0x00000007", "release 0x00000008"), &file).unwrap().unwrap();
            let (back, kept) = srl::parse(&new).unwrap();
            assert_eq!((back[1].release.as_slice(), kept), (&[8][..], order));
        }
    }

    #[test]
    fn a_streaming_list_that_is_xml_stays_xml() {
        let form = TextForm::Streaming;
        let file = b"<?xml version=\"1.0\"?>\r\n<CStreamingRequestRecord>\r\n<Frames>\r\n<Item>\r\n<AddList>\r\n\
                     <Item>a</Item>\r\n</AddList>\r\n</Item>\r\n</Frames>\r\n</CStreamingRequestRecord>";
        let (text, steps) = form.to_text(None, file).unwrap();
        assert_eq!((steps, form.from_text(&text, file).unwrap()), (1, None));
        assert!(!text.contains('\r'), "{text}");
        let new = form.from_text(&text.replace(">a<", ">b<"), file).unwrap().unwrap();
        let changed: Vec<usize> = (0..file.len()).filter(|i| new[*i] != file[*i]).collect();
        assert_eq!((changed.len(), new.len()), (1, file.len()));
        for broken in [text.replace("</Frames>", ""), text.replace("CStreamingRequestRecord", "Other"), String::new()] {
            assert!(form.from_text(&broken, file).is_err(), "{broken}");
        }
    }

    #[test]
    fn a_vehicle_script_keeps_its_padding() {
        let mut file = b"first(0)\r\nsecond(1)\r\n".to_vec();
        file.resize(SECTOR, 0);
        let form = TextForm::of("vehicles.img/custom.RBS").unwrap();
        let (text, lines) = form.to_text(None, &file).unwrap();
        assert_eq!((text.as_str(), lines), ("first(0)\nsecond(1)\n", 2));
        assert_eq!(form.from_text(&text, &file).unwrap(), None);
        let changed = form.from_text("first(2)\n", &file).unwrap().unwrap();
        assert_eq!((&changed[..11], changed.len()), (&b"first(2)\r\n\0"[..], SECTOR));
        assert!(form.to_text(None, b"a\0b").is_err());
    }
}
