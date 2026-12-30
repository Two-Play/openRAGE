//! Resources with an XML form that turns back into the file, in the same form for every game that has the
//! format: the records of vehicles ([`yvr`]) and of ways walked ([`ywr`]), frame
//! filters ([`yfd`]) and pose matchers ([`pose_matcher`]) of GTA V and Red Dead Redemption 2. Some are no
//! resources ([`Kind::is_plain`]): their reader gets the file as the system part of one ([`plain_file`]).
//!
//! Expressions ([`yed`]) and cloth ([`yld`]) hold more than what is known, so in their XML only numbers can be changed (see
//! [`Table`]).
//!
//! A [`Form`] says how one format is read, shown and laid out anew. [`Kind`] picks it by the extension of a
//! file, as the versions of resources are not unique (`.yvr`, `.ywr` and `.ynd` all have version 1), or by the
//! root element of an XML. Which header the file gets, and with it the layout of its pages, is up to the caller:
//! [`Builder::build`] for GTA V, [`Builder::build_one_page`] for Red Dead Redemption 2.

use rage_resource::builder::Builder;
use rage_resource::{Resource, ResourceError};
use roxmltree::{Document, Node, ParsingOptions};

use crate::anim::{mrf, pose_matcher, yed, yfd};
use crate::model::yld;
use crate::sheet::{self, Table};
use crate::world::path_xml::bad;
use crate::world::{yvr, ywr};
use crate::xml::Writer;

/// What a file of one format holds, besides where it lies.
pub trait Form: Sized + PartialEq {
    /// The root element of the XML.
    const ELEMENT: &'static str;

    /// Reads a file. One that holds anything not known is an error, so that nothing gets lost.
    fn read(res: &Resource) -> Result<Self, ResourceError>;

    /// Writes the root element with all in it.
    fn write(&self, w: &mut Writer);

    /// Reads the root element [`Self::write`] wrote.
    fn parse(root: Node) -> Result<Self, ResourceError>;

    /// The file laid out anew; `template` gives the class of the root.
    fn build(&self, template: &Resource) -> Result<Builder, ResourceError>;

    /// How many records it holds.
    fn count(&self) -> usize;

    /// Something else to write, for [`Kind::check`]: with changed, added and removed records.
    fn variants(&self) -> Vec<Self>;
}

fn to_xml<F: Form>(form: &F) -> String {
    let mut w = Writer::with_limit(usize::MAX);
    form.write(&mut w);
    w.finish().0
}

fn from_xml<F: Form>(xml: &str) -> Result<F, ResourceError> {
    let doc = parse(xml)?;
    let root = doc.root_element();
    if root.tag_name().name() != F::ELEMENT {
        return Err(bad(format!("the root element has to be <{}>", F::ELEMENT)));
    }
    F::parse(root)
}

pub(crate) fn parse(xml: &str) -> Result<Document<'_>, ResourceError> {
    let options = ParsingOptions { nodes_limit: u32::MAX, ..Default::default() };
    Document::parse_with_options(xml, options).map_err(|e| bad(format!("XML: {e}")))
}

fn edit<F: Form>(original: &Resource, xml: &str) -> Result<Option<Builder>, ResourceError> {
    let new: F = from_xml(xml)?;
    if new == F::read(original)? { Ok(None) } else { new.build(original).map(Some) }
}

/// A file with the content of an XML.
pub enum Change {
    /// To be laid out.
    New(Builder),
    /// The same file with other numbers, all in their place.
    Numbers(Resource),
}

/// Lays out the file for a game: gives the resource its reader gets.
pub type Layout = fn(Builder, &Resource) -> Result<Resource, ResourceError>;

/// The file of a format that [has no resources](Kind::is_plain), for its reader.
pub fn plain_file(file: &[u8]) -> Resource {
    Resource { version: 0, system: file.to_vec(), graphics: Vec::new() }
}

/// The [`Layout`] of these files: the only block.
pub fn plain(new: Builder, original: &Resource) -> Result<Resource, ResourceError> {
    let system = new.into_only_block().ok_or_else(|| bad("a file in more than one part"))?;
    Ok(Resource { system, ..original.clone() })
}

fn check<F: Form>(res: &Resource, layout: Layout) -> Result<usize, ResourceError> {
    let form = F::read(res)?;
    if from_xml::<F>(&to_xml(&form))? != form {
        return Err(bad("the XML does not hold everything"));
    }
    if F::read(&layout(form.build(res)?, res)?)? != form {
        return Err(bad("the file laid out anew reads back differently"));
    }
    check_variants(&form, res, layout)?;
    Ok(form.count())
}

/// Whether changed records, and more or fewer, read back as written.
fn check_variants<F: Form>(form: &F, res: &Resource, layout: Layout) -> Result<(), ResourceError> {
    for variant in form.variants() {
        let new = edit::<F>(res, &to_xml(&variant))?.ok_or_else(|| bad("a change went unnoticed"))?;
        if F::read(&layout(new, res)?)? != variant {
            return Err(bad("a changed file reads back differently"));
        }
    }
    Ok(())
}

/// The formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    VehicleRecord,
    Waypoints,
    FrameFilters,
    /// GTA V.
    PoseMatcher,
    /// Red Dead Redemption 2.
    PoseMatchers,
    Expressions,
    Cloths,
    /// GTA V.
    MoveNetwork,
}

/// The name of an XML's root element. The rest of the XML, which can be long, is not looked at.
pub fn root_element(xml: &str) -> Option<&str> {
    let mut rest = xml.trim_start_matches('\u{FEFF}').trim_start();
    while rest.starts_with("<?") || rest.starts_with("<!--") {
        let end = if rest.starts_with("<?") { "?>" } else { "-->" };
        rest = rest.split_once(end)?.1.trim_start();
    }
    rest.strip_prefix('<')?.split(|c: char| c.is_whitespace() || matches!(c, '>' | '/')).next()
}

/// What there is to know of a [`Kind`].
struct Format {
    extension: &'static str,
    name: &'static str,
    counts: &'static str,
    element: &'static str,
    show: fn(&Resource) -> Result<(String, usize), ResourceError>,
    edit: fn(&Resource, &str) -> Result<Option<Change>, ResourceError>,
    check: fn(&Resource, Layout) -> Result<usize, ResourceError>,
}

impl Format {
    /// A format in which numbers can be changed.
    const fn table<T: Table>(extension: &'static str, name: &'static str, counts: &'static str) -> Self {
        let edit = |res: &Resource, xml: &str| Ok(sheet::edit::<T>(res, xml)?.map(Change::Numbers));
        let check = |res: &Resource, _: Layout| sheet::check::<T>(res);
        Self { extension, name, counts, element: T::ELEMENT, show: sheet::show::<T>, edit, check }
    }

    /// A format written anew from its XML.
    const fn form<F: Form>(extension: &'static str, name: &'static str, counts: &'static str) -> Self {
        let show = |res: &Resource| F::read(res).map(|form| (to_xml(&form), form.count()));
        let edit = |res: &Resource, xml: &str| Ok(edit::<F>(res, xml)?.map(Change::New));
        Self { extension, name, counts, element: F::ELEMENT, show, edit, check: check::<F> }
    }
}

/// The name of an XML's root element. The rest of the XML, which can be long, is not looked at.
pub fn root_element(xml: &str) -> Option<&str> {
    let mut rest = xml.trim_start_matches('\u{FEFF}').trim_start();
    while rest.starts_with("<?") || rest.starts_with("<!--") {
        let end = if rest.starts_with("<?") { "?>" } else { "-->" };
        rest = rest.split_once(end)?.1.trim_start();
    }
    rest.strip_prefix('<')?.split(|c: char| c.is_whitespace() || matches!(c, '>' | '/')).next()
}

impl Kind {
    pub const ALL: [Self; 8] = [
        Self::VehicleRecord,
        Self::Waypoints,
        Self::FrameFilters,
        Self::PoseMatcher,
        Self::PoseMatchers,
        Self::Expressions,
        Self::Cloths,
        Self::MoveNetwork,
    ];

    const fn format(self) -> Format {
        match self {
            Self::VehicleRecord => Format::form::<yvr::VehicleRecord>("yvr", "vehicle record", "points"),
            Self::Waypoints => Format::form::<ywr::Waypoints>("ywr", "waypoint record", "points"),
            Self::FrameFilters => Format::form::<yfd::FrameFilters>("yfd", "frame filters", "tracks"),
            Self::PoseMatcher => Format::form::<pose_matcher::PoseMatcher>("ypdb", "pose matcher", "samples"),
            Self::PoseMatchers => Format::form::<pose_matcher::PoseMatchers>("ypmd", "pose matchers", "samples"),
            Self::Expressions => Format::table::<yed::Expressions>("yed", "expressions", "steps"),
            Self::Cloths => Format::table::<yld::Cloths>("yld", "character cloth", "numbers and vertices"),
            Self::MoveNetwork => Format::table::<mrf::MoveNetwork>("mrf", "move network", "nodes"),
        }
    }

    /// Whether these files are no resources.
    pub fn is_plain(self) -> bool {
        matches!(self, Self::PoseMatcher | Self::MoveNetwork)
    }

    /// The kind of the file called `name`.
    pub fn of(name: &str) -> Option<Self> {
        let extension = name.rsplit_once('.')?.1;
        Self::ALL.into_iter().find(|k| k.extension().eq_ignore_ascii_case(extension))
    }

    /// The kind an XML is of, by its root element.
    pub fn of_xml(xml: &str) -> Option<Self> {
        let name = root_element(xml)?;
        Self::ALL.into_iter().find(|k| k.element() == name)
    }

    pub fn extension(self) -> &'static str {
        self.format().extension
    }

    /// The name of the format.
    pub fn name(self) -> &'static str {
        self.format().name
    }

    /// What the number of [`Self::to_xml`] counts.
    pub fn counts(self) -> &'static str {
        self.format().counts
    }

    /// The root element of the XML.
    pub fn element(self) -> &'static str {
        self.format().element
    }

    /// The file as XML, and how much it holds.
    pub fn to_xml(self, res: &Resource) -> Result<(String, usize), ResourceError> {
        (self.format().show)(res)
    }

    /// The file `original` with the content of `xml`; `None` if the XML changes nothing.
    pub fn from_xml(self, original: &Resource, xml: &str) -> Result<Option<Change>, ResourceError> {
        (self.format().edit)(original, xml)
    }

    /// Checks the writer on a file, in memory: its XML must say everything, the file laid out anew must read back
    /// the same, and so must one with records changed, added and removed. Where only numbers can be changed, all of
    /// them are, and must read back too. Gives the number of records.
    pub fn check(self, res: &Resource, layout: Layout) -> Result<usize, ResourceError> {
        (self.format().check)(res, layout)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The layout of GTA V, read again.
    pub fn gta5(new: Builder, original: &Resource) -> Result<Resource, ResourceError> {
        Resource::from_rsc7(&new.build(original.version)?)
    }

    /// The layout of Red Dead Redemption 2.
    pub fn rdr2(new: Builder, original: &Resource) -> Result<Resource, ResourceError> {
        new.build_one_page(original.version)
    }

    /// What the reader gets of a file written anew.
    pub fn laid_out(change: Option<Change>, layout: Layout, original: &Resource) -> Resource {
        let Some(Change::New(new)) = change else { panic!("no new file") };
        layout(new, original).unwrap()
    }

    /// Both layouts of `form`, laid out over a file whose root is `root`.
    pub fn both<F: Form>(form: &F, root: usize) -> [Resource; 2] {
        let template = Resource { version: 1, system: vec![0; root], graphics: Vec::new() };
        [gta5, rdr2].map(|layout: Layout| layout(form.build(&template).unwrap(), &template).unwrap())
    }

    #[test]
    fn kinds_are_told_by_extension_and_root_element() {
        for kind in Kind::ALL {
            assert_eq!(Kind::of(&format!("a/b.{}", kind.extension().to_uppercase())), Some(kind));
            let xml = format!("\u{FEFF}<?xml version=\"1.0\"?>\n<!-- <x> --><{}/>", kind.element());
            assert_eq!(Kind::of_xml(&xml), Some(kind));
        }
        assert_eq!(Kind::of("yvr"), None);
        for xml in ["", "<", "<?xml", "<CMapData/>", "VehicleRecord", "<VehicleRecords>"] {
            assert_eq!(Kind::of_xml(xml), None, "{xml}");
        }
    }

    #[test]
    fn an_xml_of_another_kind_is_refused() {
        let res = Resource { version: 1, system: vec![0; 0x40], graphics: Vec::new() };
        let error = Kind::Waypoints.from_xml(&res, "<VehicleRecord/>").err().unwrap().to_string();
        assert!(error.contains("<Waypoints>"), "{error}");
        assert!(Kind::Waypoints.from_xml(&res, "<Waypoints>").is_err());
    }
}
