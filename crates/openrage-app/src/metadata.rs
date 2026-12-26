//! Metadata files (`.ymap`, `.ytyp`, `.ymt`, `.ymf`, `.cut`, `.pso`, …) as XML.
//!
//! The same extension can hold different encodings: RSC meta resources, PSO
//! (`PSIN`), or plain XML text. All are shown as XML, like CodeWalker exports them.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_crypto::GtaVKeys;
pub use rage_formats::meta::edit::{Change, Checked};
use rage_resource::Resource;
use rage_rpf::vfs::Node;

/// Extensions of files that hold metadata.
pub const EXTENSIONS: &[&str] = &[
    "ymap", "ytyp", "ymt", "ymf", "cut", "pso", "psin", "rbf0", "#mt", "#map", "#typ", "#ldb", "#ldbmt", "#as",
    "#ascd", "#cov", "#kit", "#fc", "#lfc",
];

pub fn is_metadata(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.rsplit_once('.').is_some_and(|(_, ext)| EXTENSIONS.contains(&ext))
}

/// How a metadata file is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// RSC resource with embedded structure descriptions (resource version 2).
    Meta,
    /// Big-endian PSO sections (`PSIN`, `PMAP`, `PSCH`, …).
    Pso,
    /// Binary XML (`RBF0`).
    Rbf,
    /// Already XML text.
    Text,
}

impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Self::Meta => "RSC meta",
            Self::Pso => "PSO",
            Self::Rbf => "RBF",
            Self::Text => "XML text",
        }
    }
}

/// A metadata file converted to XML.
#[derive(Debug, Clone)]
pub struct Xml {
    pub text: String,
    pub encoding: Encoding,
    /// The root structure, e.g. `CMapData`.
    pub root: Option<String>,
    /// Parts that could not be read (also marked with `<error>` in the text).
    pub errors: Vec<String>,
}

/// Converts the bytes of a metadata file (as stored in the archive: RSC7, PSO or text; RDR2: RSC8).
pub fn from_bytes(data: &[u8]) -> Result<Xml> {
    from_bytes_for(data, false)
}

/// Like [`from_bytes`] for a file from Red Dead Redemption 2 (its PSO pointers differ).
pub fn from_bytes_rdr2(data: &[u8]) -> Result<Xml> {
    from_bytes_for(data, true)
}

fn from_bytes_for(data: &[u8], rdr2: bool) -> Result<Xml> {
    if data.starts_with(b"RSC7") {
        return from_meta_resource(&Resource::from_rsc7(data)?);
    }
    // Red Dead Redemption 2's resources as files of their own (in `lml/replace` or a `stream` folder).
    if let Some(res) = rage_rpf::rpf8::parse_stream_file(data) {
        return from_meta_resource(&res);
    }
    // GTA VI's layout. RDR2's files are read as PSO, which is what can be written back.
    if !rdr2 && rage_formats::psin::is_psin(data) {
        return from_psin(data);
    }
    if rage_formats::pso::is_pso(data) {
        // A loose file of a game not known says by its layout whether it is Red Dead's.
        return from_pso(data, rdr2 || rage_formats::pso::is_rdr2(data));
    }
    if rage_formats::rbf::is_rbf(data) {
        let (text, errors, root) = rage_formats::rbf::to_xml(data)?;
        return Ok(Xml { text, encoding: Encoding::Rbf, root: Some(root), errors });
    }
    if is_xml_text(data) {
        let text = String::from_utf8_lossy(data).into_owned();
        return Ok(Xml { text, encoding: Encoding::Text, root: None, errors: Vec::new() });
    }
    bail!("unknown metadata encoding")
}

fn from_psin(data: &[u8]) -> Result<Xml> {
    let psin = rage_formats::psin::parse(data)?;
    let (text, errors) = psin.to_xml();
    Ok(Xml { text, encoding: Encoding::Pso, root: Some(psin.root_type()), errors })
}

fn from_pso(data: &[u8], rdr2: bool) -> Result<Xml> {
    let pso = if rdr2 { rage_formats::pso::parse_rdr2(data)? } else { rage_formats::pso::parse(data)? };
    let (text, errors) = pso.to_xml();
    Ok(Xml { text, encoding: Encoding::Pso, root: pso.root_type(), errors })
}

/// Whether the data starts with `<`, after white space and a byte order mark.
fn is_xml_text(data: &[u8]) -> bool {
    let start = data.iter().position(|b| !b.is_ascii_whitespace() && *b != 0xEF && *b != 0xBB && *b != 0xBF);
    start.is_some_and(|s| data[s] == b'<')
}

/// Converts a resource that must be a meta resource.
fn from_meta_resource(res: &Resource) -> Result<Xml> {
    if !rage_formats::meta::is_meta(res.version) {
        bail!("resource version {} is not a meta file", res.version);
    }
    from_resource(res)
}

/// Converts a meta resource (already decompressed).
pub fn from_resource(res: &Resource) -> Result<Xml> {
    let meta = rage_formats::meta::parse(res)?;
    let (text, errors) = meta.to_xml();
    Ok(Xml { text, encoding: Encoding::Meta, root: meta.root_type(), errors })
}

/// Converts a metadata file in an RDR2 archive (resource or PSO/RBF) to XML.
pub fn from_rpf8(rpf: &rage_rpf::Rpf8, i: usize) -> Result<Xml> {
    let entry = rpf.entries().and_then(|e| e.get(i)).ok_or_else(|| anyhow::anyhow!("archive table not readable"))?;
    if entry.is_resource {
        return from_meta_resource(&rpf.read_resource(entry)?);
    }
    from_bytes_rdr2(&rpf.read(entry)?)
}

/// Converts a metadata file in a GTA VI archive (resource or PSO) to XML.
pub fn from_rpf9(rpf: &rage_rpf::Rpf9, i: usize) -> Result<Xml> {
    match crate::rpf9::resource(rpf, i) {
        Ok((system, graphics)) if rage_formats::meta::is_gta6(&system) => {
            from_resource(&Resource { version: rage_formats::meta::VERSION_RDR2, system, graphics })
        }
        _ => from_bytes(&rpf.read_at(i)?),
    }
}

/// Whether the values of a GTA VI metadata file can be changed through its
/// XML: meta resources, `PSIN` with an `LSCH` schema, and RBF. The few files
/// in GTA V's PSO layout and XML text are not.
pub fn can_edit(rpf: &rage_rpf::Rpf9, i: usize) -> Result<bool> {
    let entries = rpf.entries()?;
    let entry = entries.get(i).ok_or_else(|| anyhow::anyhow!("no such entry"))?;
    if rpf.resource_parts(entry).is_some() {
        return Ok(rage_formats::meta::is_gta6(&rpf.read_start(entry, 0x20)?));
    }
    let data = rpf.read(entry)?;
    Ok(rage_formats::psin::is_psin(&data) || rage_formats::rbf::is_rbf(&data))
}

/// A GTA VI metadata file as Extract saves it (see [`crate::rpf9::file`]) with
/// the values of an edited XML of it, and what was changed. What can be changed
/// says [`rage_formats::meta::edit_xml`].
pub fn edit_gta6(data: &[u8], xml: &str) -> Result<(Vec<u8>, Vec<Change>)> {
    if let Some((content, trailer)) = rage_rpf::rpf9::loose::split(data) {
        let (res, changes) = rage_formats::meta::edit_xml(gta6_meta(content, &trailer)?, xml)?;
        let trailer = trailer.with_system_len(res.system.len()).context("the file got too large")?;
        return Ok(([&res.system, &res.graphics, &trailer.encode()[..]].concat(), changes));
    }
    if rage_formats::psin::is_psin(data) {
        return Ok(rage_formats::psin::edit_xml(data, xml)?);
    }
    if rage_formats::rbf::is_rbf(data) {
        return Ok(rage_formats::rbf::edit_xml(data, xml)?);
    }
    bail!("only meta resources, PSIN and RBF files can be changed through their XML")
}

/// Checks that every value of a GTA VI metadata file would be written the way it is stored.
pub fn check_rpf9(rpf: &rage_rpf::Rpf9, i: usize) -> Result<Checked> {
    let entries = rpf.entries()?;
    let entry = entries.get(i).ok_or_else(|| anyhow::anyhow!("no such entry"))?;
    if rpf.resource_parts(entry).is_some() {
        let (system, graphics) = crate::rpf9::resource(rpf, i)?;
        return Ok(rage_formats::meta::check_values(gta6_resource(system, graphics)?)?);
    }
    let data = rpf.read(entry)?;
    if rage_formats::psin::is_psin(&data) {
        return Ok(rage_formats::psin::check_values(&data)?);
    }
    Ok(rage_formats::rbf::check_values(&data)?)
}

fn gta6_meta(content: &[u8], trailer: &rage_rpf::rpf9::loose::Trailer) -> Result<Resource> {
    let split = content.split_at_checked(trailer.parts().0 as usize);
    let (system, graphics) = split.context("the file is cut off")?;
    gta6_resource(system.to_vec(), graphics.to_vec())
}

fn gta6_resource(system: Vec<u8>, graphics: Vec<u8>) -> Result<Resource> {
    if !rage_formats::meta::is_gta6(&system) {
        bail!("not a meta file");
    }
    Ok(Resource { version: rage_formats::meta::VERSION_RDR2, system, graphics })
}

/// A GTA VI meta file as XML without the items of the arrays with these names,
/// and the bytes of those items (see [`rage_formats::meta::Meta::to_xml_folding`]).
pub fn folded_from_rpf9(rpf: &rage_rpf::Rpf9, i: usize, names: &[&str]) -> Result<(String, Vec<Vec<u8>>)> {
    let (system, graphics) = crate::rpf9::resource(rpf, i)?;
    if !rage_formats::meta::is_gta6(&system) {
        bail!("not a meta file");
    }
    let res = Resource { version: rage_formats::meta::VERSION_RDR2, system, graphics };
    let (text, _, folded) = rage_formats::meta::parse(&res)?.to_xml_folding(names);
    Ok((text, folded))
}

/// Writes a GTA V metadata file anew with the data of `xml`: the file's own
/// XML ([`from_bytes`]) with changes. `original` gives the encoding and the
/// structures; what cannot be written back without loss is refused.
pub fn with_xml(original: &[u8], xml: &str) -> Result<Vec<u8>> {
    if original.starts_with(b"RSC7") {
        return Ok(rage_formats::meta::from_xml(&Resource::from_rsc7(original)?, xml)?);
    }
    if rage_formats::psin::is_psin(original) || rage_formats::rbf::is_rbf(original) {
        bail!("files of this encoding can be read but not written yet");
    }
    if rage_formats::pso::is_pso(original) {
        return pso_with_xml(original, xml);
    }
    if is_xml_text(original) {
        roxmltree::Document::parse(xml)?;
        return Ok(xml.as_bytes().to_vec());
    }
    bail!("unknown metadata encoding")
}

/// A PSO file written anew with the data of `xml`, if all of it can be read.
fn pso_with_xml(original: &[u8], xml: &str) -> Result<Vec<u8>> {
    let file = rage_formats::pso::parse(original)?;
    if let Some(p) = file.to_xml_with_limit(1 << 30).1.first() {
        bail!("parts of the file cannot be read ({p}), so it cannot be written back safely");
    }
    Ok(file.from_xml(xml)?)
}

/// Reads a metadata file (mods included) and converts it to XML.
pub fn load(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str) -> Result<Xml> {
    let (node, _) = rage_mods::resolve(game_dir, vpath, keys)?;
    let data = match node {
        Node::ArchiveFile(rpf, id) => rpf.read(id)?,
        Node::PlainFile(p) if rage_mods::overlay::is_rdr2(game_dir) => return from_bytes_rdr2(&std::fs::read(p)?),
        Node::PlainFile(p) => std::fs::read(p)?,
        Node::Rpf8File(rpf, i) => return from_rpf8(&rpf, i),
        Node::Rpf9File(rpf, i) => return from_rpf9(&rpf, i),
        _ => bail!("{vpath} is not a file"),
    };
    from_bytes(&data)
}

#[cfg(test)]
mod tests {
    use rage_formats::texture::{Dimension, Format, Texture};
    use rage_formats::ytd::{Layout, Stored, TextureDictionary};

    use super::*;

    fn ytd_file() -> Vec<u8> {
        let mut texture = Texture {
            name: "t".into(),
            width: 4,
            height: 4,
            depth: 1,
            levels: 1,
            format: Format::B8G8R8A8_UNORM,
            dimension: Dimension::Texture2D,
            usage: 20,
            data: Vec::new(),
        };
        texture.data = vec![0; texture.expected_size().unwrap()];
        let mut root = vec![0u8; 64];
        root[8] = 1;
        let dict = TextureDictionary {
            stored: vec![Stored { template: vec![0; Layout::Legacy.texture_size()], data_ptr: 0 }],
            textures: vec![texture],
            errors: Vec::new(),
            layout: Layout::Legacy,
            version: 13,
            root,
        };
        rage_formats::ytd_write::rebuild(&dict).unwrap()
    }

    #[test]
    fn xml_goes_back_only_into_files_that_can_take_it() {
        assert_eq!(with_xml(b"<a/>", "<a><b/></a>").unwrap(), b"<a><b/></a>");
        assert!(with_xml(b"<a/>", "<a>").is_err(), "broken XML is refused");
        assert!(with_xml(b"RBF0....", "<a/>").unwrap_err().to_string().contains("not written yet"));
        assert!(with_xml(&ytd_file(), "<a/>").unwrap_err().to_string().contains("only GTA V's meta files"));
        assert!(with_xml(b"\x01\x02", "<a/>").is_err());
    }

    /// A Red Dead Redemption 2 PSO file: a list with one number, not at the start of its block,
    /// so that the pointer to it reads differently with the GTA V layout.
    fn rdr2_list() -> Vec<u8> {
        let be = |values: &[u32]| values.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
        let word = |text: &[u8; 4]| u32::from_be_bytes(*text);
        let hash = rage_core::hash::joaat;
        let (root, item) = (hash("CList"), hash("CItem"));
        // Block 1 (the items) from 16: 16 bytes of something else, then the item. Block 2 is the
        // root: a pointer to offset 16 of block 1, one item.
        let data = be(&[word(b"PSIN"), 64, 0, 0, 0, 0, 0, 0, 2.5f32.to_bits(), 0, 0, 0]);
        let root_data = be(&[1 | 16 << 20, 0, 0x0001_0001, 0]);
        let map = be(&[word(b"PMAP"), 56, 2, 0, 0x0002_7070, word(b"pppp")]);
        let blocks = be(&[item, 16, 0, 32, root, 48, 0, 16]);
        let schema = be(&[
            word(b"PSCH"),
            88,
            2,
            root,
            28,
            item,
            64,
            // The root: an array (kind 0x0d) of the item its entry 0 describes.
            2,
            16,
            0,
            0x100,
            0x0c00_0000,
            item,
            hash("Items"),
            0x0d00_0000,
            0,
            // The item: a float (kind 7).
            1,
            8,
            0,
            hash("Radius"),
            0x0700_0000,
            0,
        ]);
        [data, root_data, map, blocks, schema].concat()
    }

    #[test]
    fn a_red_dead_pso_file_is_read_without_knowing_its_game() {
        let xml = from_bytes(&rdr2_list()).unwrap();
        assert!(xml.errors.is_empty(), "{:?}", xml.errors);
        assert!(xml.text.contains("value=\"2.5\""), "{}", xml.text);
        assert_eq!(xml.text, from_bytes_rdr2(&rdr2_list()).unwrap().text);
    }

    #[test]
    fn metadata_files_are_recognised_by_extension_in_any_case() {
        for name in ["a.ymap", "A.YTYP", "x/y.ymt", "c.cut", "d.pso", "e.#mt", "f.#typ", "g.rbf0"] {
            assert!(is_metadata(name), "{name}");
        }
        for name in ["a.ydr", "ymap", "a.ymap.bak", ""] {
            assert!(!is_metadata(name), "{name}");
        }
    }

    #[test]
    fn encodings_have_readable_names() {
        let all = [Encoding::Meta, Encoding::Pso, Encoding::Rbf, Encoding::Text];
        assert_eq!(all.map(Encoding::name), ["RSC meta", "PSO", "RBF", "XML text"]);
    }

    #[test]
    fn xml_text_is_passed_through() {
        let xml = from_bytes(b"<CMapData><entities /></CMapData>").unwrap();
        assert_eq!(xml.encoding, Encoding::Text);
        assert_eq!(xml.text, "<CMapData><entities /></CMapData>");
        assert_eq!(xml.root, None);
        assert!(xml.errors.is_empty());
    }

    #[test]
    fn xml_text_may_start_with_a_byte_order_mark_and_white_space() {
        let xml = from_bytes(b"\xEF\xBB\xBF \r\n\t<a/>").unwrap();
        assert_eq!(xml.encoding, Encoding::Text);
        assert!(xml.text.ends_with("<a/>"));
    }

    #[test]
    fn binary_xml_is_converted_with_its_root_name() {
        let mut d = b"RBF0".to_vec();
        d.extend([0, 0, 4, 0, b'r', b'o', b'o', b't', 0, 0, 0, 0, 1, 0]);
        d.extend([1, 0x60, 1, 0, b'a', 1, 0, b'x']);
        d.extend([0xFF, 0xFF]);
        let xml = from_bytes(&d).unwrap();
        assert_eq!((xml.encoding, xml.root.as_deref()), (Encoding::Rbf, Some("root")));
        assert!(xml.text.contains("<root a=\"x\" />"), "{}", xml.text);
        assert!(xml.errors.is_empty());
    }

    #[test]
    fn unknown_content_is_not_metadata() {
        for data in [&b""[..], b"   ", b"\x00\x01\x02", b"plain text", b"PSIN"] {
            assert!(from_bytes(data).is_err(), "{data:?}");
        }
        assert_eq!(from_bytes(b"hello").unwrap_err().to_string(), "unknown metadata encoding");
    }

    #[test]
    fn a_damaged_binary_xml_file_is_an_error() {
        assert!(from_bytes(b"RBF0\x00").is_err());
    }

    #[test]
    fn a_resource_that_is_not_a_meta_file_is_named_by_its_version() {
        let e = from_bytes(&ytd_file()).unwrap_err();
        assert_eq!(e.to_string(), "resource version 13 is not a meta file");
        assert!(from_bytes(b"RSC7short").is_err());
    }

    #[test]
    fn rdr2_files_are_read_like_the_others_when_they_are_text() {
        let xml = from_bytes_rdr2(b"<x/>").unwrap();
        assert_eq!((xml.encoding, xml.text.as_str()), (Encoding::Text, "<x/>"));
        assert!(from_bytes_rdr2(b"nothing").is_err());
    }
}
