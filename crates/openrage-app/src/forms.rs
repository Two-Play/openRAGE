//! The resources with an XML form ([`rage_formats::forms`]) as files of GTA V (`RSC7`) and Red Dead Redemption 2
//! (`RSC8`).

use anyhow::{Context, Result, bail};
use rage_core::bytes::LeRead;
use rage_formats::forms::{self, Change, Kind, Layout};
use rage_formats::ynv;
use rage_resource::Resource;
use rage_resource::builder::{Builder, repack};
use rage_rpf::rpf8::parse_resource_file;

use crate::rdr2::textures::with_pages;

fn is_gta5(file: &[u8]) -> bool {
    file.starts_with(b"RSC7")
}

/// The resource a file of either game holds.
pub fn resource(file: &[u8]) -> Result<Resource> {
    if is_gta5(file) {
        return Ok(Resource::from_rsc7(file)?);
    }
    parse_resource_file(file).context("the file is no resource of GTA V or Red Dead Redemption 2")
}

/// What the reader of `kind` gets of a file.
pub fn resource_of(kind: Kind, file: &[u8]) -> Result<Resource> {
    if kind.is_plain() { Ok(forms::plain_file(file)) } else { resource(file) }
}

/// The file `original` with the content of `xml`; `None` if the XML changes nothing.
pub fn from_xml(kind: Kind, original: &[u8], xml: &str) -> Result<Option<Vec<u8>>> {
    let res = resource_of(kind, original)?;
    let Some(change) = kind.from_xml(&res, xml)? else { return Ok(None) };
    let file = match change {
        Change::New(new) if kind.is_plain() => forms::plain(new, &res)?.system,
        Change::New(new) => laid_out(new, original, &res)?,
        Change::Numbers(new) if kind.is_plain() => new.system,
        Change::Numbers(new) => in_place(original, &new)?,
    };
    if kind.from_xml(&resource_of(kind, &file)?, xml)?.is_some() {
        bail!("the written file does not read back as written");
    }
    Ok(Some(file))
}

/// The file of `new` for the game `original` is of.
fn laid_out(new: Builder, original: &[u8], res: &Resource) -> Result<Vec<u8>> {
    if is_gta5(original) {
        return Ok(new.build(res.version)?);
    }
    Ok(with_pages(original, &new.build_one_page(res.version)?))
}

/// The navigation mesh `original` with the values of `xml`; `None` if they are the same.
pub fn nav_mesh_from_xml(original: &[u8], xml: &str) -> Result<Option<Vec<u8>>> {
    ynv::edited(&resource(original)?, xml)?.map(|new| in_place(original, &new)).transpose()
}

/// The file `original` with the pages of `new`, which has the same ones.
fn in_place(original: &[u8], new: &Resource) -> Result<Vec<u8>> {
    let flags = original.u32_at(8).zip(original.u32_at(12)).filter(|_| is_gta5(original));
    let file = match flags {
        Some((system, graphics)) => repack(new, system, graphics)?,
        None => with_pages(original, new),
    };
    let back = resource(&file)?;
    if back.system != new.system || back.graphics != new.graphics {
        bail!("the written file does not read back as written");
    }
    Ok(file)
}

/// How the files of GTA V are laid out.
const GTA5: Layout = |new, original| Resource::from_rsc7(&new.build(original.version)?);

/// How those of Red Dead Redemption 2 are.
const RDR2: Layout = |new, original| new.build_one_page(original.version);

/// [`Kind::check`] on what the reader gets of a file of GTA V, or of Red Dead Redemption 2.
pub fn check(kind: Kind, res: &Resource, rdr2: bool) -> Result<usize> {
    let layout = if kind.is_plain() {
        forms::plain
    } else if rdr2 {
        RDR2
    } else {
        GTA5
    };
    Ok(kind.check(res, layout)?)
}

#[cfg(test)]
pub(crate) mod tests {
    use rage_resource::builder::{Builder, Segment};

    use super::*;

    /// A waypoint record without points, for GTA V and for Red Dead Redemption 2.
    pub fn empty_routes() -> [Vec<u8>; 2] {
        let empty = || {
            let mut b = Builder::new();
            let root = b.add(Segment::System, vec![0; 0x30]);
            b.add_pages_info(root, 8);
            b
        };
        let rdr2 = rage_rpf::rpf8::stream_file(&empty().build_one_page(1).unwrap(), true).unwrap();
        [empty().build(1).unwrap(), rdr2]
    }

    pub const ROUTE: &str = "<Waypoints>\n <Point x=\"1.5\" y=\"-2\" z=\"30.25\" heading=\"90.4\" speed=\"128\" \
                             flags=\"0\" sides=\"95 95\" extra=\"0\" />\n</Waypoints>";

    #[test]
    fn a_file_of_either_game_takes_its_xml() {
        for original in empty_routes() {
            let xml = |file: &[u8]| Kind::Waypoints.to_xml(&resource(file).unwrap()).unwrap();
            assert_eq!(from_xml(Kind::Waypoints, &original, &xml(&original).0).unwrap(), None);
            let file = from_xml(Kind::Waypoints, &original, ROUTE).unwrap().unwrap();
            assert_eq!(file[..4], original[..4]);
            let (text, count) = xml(&file);
            assert!(count == 1 && text.contains(ROUTE.lines().nth(1).unwrap()), "{text}");
        }
        assert!(from_xml(Kind::Waypoints, b"RSC9", ROUTE).is_err());
    }
}
