//! The resources with an XML form ([`rage_formats::forms`]) as files of GTA V (`RSC7`) and Red Dead Redemption 2
//! (`RSC8`).

use anyhow::{Context, Result, bail};
use rage_formats::forms::{Kind, Layout};
use rage_resource::Resource;
use rage_resource::builder::Builder;
use rage_rpf::rpf8::parse_resource_file;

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

/// The file `original` with the content of `xml`; `None` if the XML changes nothing.
pub fn from_xml(kind: Kind, original: &[u8], xml: &str) -> Result<Option<Vec<u8>>> {
    let res = resource(original)?;
    let Some(new) = kind.from_xml(&res, xml)? else { return Ok(None) };
    let file = write(new, original, &res)?;
    if kind.from_xml(&resource(&file)?, xml)?.is_some() {
        bail!("the written file does not read back as written");
    }
    Ok(Some(file))
}

fn write(new: Builder, original: &[u8], res: &Resource) -> Result<Vec<u8>> {
    if is_gta5(original) {
        return Ok(new.build(res.version)?);
    }
    Ok(crate::rdr2::textures::with_pages(original, &new.build_one_page(res.version)?))
}

/// How the files of GTA V are laid out, for [`Kind::check`].
pub const GTA5: Layout = |new, original| Resource::from_rsc7(&new.build(original.version)?);

/// How those of Red Dead Redemption 2 are.
pub const RDR2: Layout = |new, original| new.build_one_page(original.version);

#[cfg(test)]
pub(crate) mod tests {
    use rage_resource::builder::Segment;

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
