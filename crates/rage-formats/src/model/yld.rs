//! Cloth of characters (`.yld`) of GTA V and Red Dead Redemption 2 as XML in which the numbers can be changed.
//!
//! The file is a dictionary: names `0x20`, addresses `0x30`. A cloth: controller `0x20`, bounds `0x28` (not shown),
//! tags of the bones of the bounds `0x30`. The controller has a name `0x58`, the bridge between the model and the
//! simulation `0x10` and the simulated cloth (GTA V `0x20`, Red Dead Redemption 2 `0x18`). Every list is an address
//! with a count behind; [`GTA5`] and [`RDR2`] say which there are.
//!
//! The lists have an entry for every vertex or edge of the same mesh, so nothing can be added. What some of the
//! numbers do is not known; those have the place of their list as their name.

use rage_resource::{Resource, ResourceError};

use crate::sheet::{Number, Sheet, Table};
use crate::world::path_xml::bad;

/// Resource version of Red Dead Redemption 2's files.
const RDR2_VERSION: u32 = 11;
/// Room for the name of a controller.
const NAME: usize = 32;
/// Numbers in an element.
const ROW: u64 = 8;

/// How the entries of a list are stored.
#[derive(Debug, Clone, Copy)]
enum Entries {
    /// A number each.
    Numbers(Number),
    /// Numbers that belong to the structure.
    Fixed(Number),
    /// `x`, `y`, `z` in 16 bytes.
    Vectors,
    /// Weights (floats), then as many numbers of bones (u32).
    Bindings(u64),
    /// Two vertices (u16), then this many floats, in so many bytes.
    Edges(u64, u64),
}

/// A list: its name, where its address is and what is in it.
type List = (&'static str, u64, Entries);

/// Where things are in the files of a game.
struct Layout {
    /// Where a controller has the address of the simulated cloth.
    cloth: u64,
    controller: &'static [List],
    bridge: &'static [List],
    simulated: &'static [List],
}

const FLOATS: Entries = Entries::Numbers(Number::F32);

const GTA5: Layout = Layout {
    cloth: 0x20,
    controller: &[
        ("Triangles", 0x80, Entries::Fixed(Number::U16)),
        ("Vertex", 0x90, Entries::Vectors),
        ("BoneIndices", 0xB0, Entries::Fixed(Number::U32)),
        ("Binding", 0xC0, Entries::Bindings(4)),
        ("BoneTags", 0xE0, Entries::Fixed(Number::Hash)),
    ],
    bridge: &[
        ("PinRadius", 0x20, FLOATS),
        ("Weight", 0x60, FLOATS),
        ("Inflation", 0xA0, FLOATS),
        ("ModelVertices", 0xE0, Entries::Fixed(Number::U16)),
    ],
    simulated: &[
        ("Normal", 0x70, Entries::Vectors),
        ("Position", 0x80, Entries::Vectors),
        ("CustomEdge", 0x100, Entries::Edges(3, 16)),
        ("Edge", 0x110, Entries::Edges(3, 16)),
    ],
};

const RDR2: Layout = Layout {
    cloth: 0x18,
    controller: &[
        ("Triangles", 0xA0, Entries::Fixed(Number::U16)),
        ("Vertex", 0xB0, Entries::Vectors),
        ("BoneIndices", 0xD0, Entries::Fixed(Number::U32)),
        ("Binding", 0xE0, Entries::Bindings(8)),
        ("BoneTags", 0x100, Entries::Fixed(Number::Hash)),
    ],
    bridge: &[
        ("PinRadius", 0x20, FLOATS),
        ("ListAt0x60", 0x60, FLOATS),
        ("ListAt0xA0", 0xA0, FLOATS),
        ("ListAt0xE0", 0xE0, FLOATS),
        ("ListAt0x120", 0x120, FLOATS),
        ("ModelVertices", 0x160, Entries::Fixed(Number::U16)),
        ("Bones", 0x1A0, Entries::Fixed(Number::Hash)),
        ("ListAt0x1E0", 0x1E0, FLOATS),
    ],
    simulated: &[
        ("ListAt0x60", 0x60, Entries::Vectors),
        ("Position", 0x80, Entries::Vectors),
        ("CustomEdge", 0x100, Entries::Edges(4, 32)),
        ("Edge", 0x110, Entries::Edges(4, 32)),
    ],
};

fn width(kind: Number) -> u64 {
    match kind {
        Number::U8 => 1,
        Number::U16 | Number::I16 => 2,
        Number::F32 | Number::U32 | Number::Hash => 4,
    }
}

/// Numbers in rows of [`ROW`].
fn numbers(
    sheet: &mut Sheet,
    name: &'static str,
    kind: Number,
    at: u64,
    count: u64,
    fixed: bool,
) -> Result<(), ResourceError> {
    for first in (0..count).step_by(ROW as usize) {
        let (at, len) = (at + first * width(kind), ROW.min(count - first) as usize);
        let mut item = sheet.item(name);
        item.fixed("from", first);
        if fixed {
            item.shown("values", kind, at, len)?
        } else {
            item.numbers("values", kind, at, len)?
        };
    }
    Ok(())
}

impl Entries {
    fn show(self, sheet: &mut Sheet, name: &'static str, at: u64, count: u64) -> Result<(), ResourceError> {
        match self {
            Self::Numbers(kind) => return numbers(sheet, name, kind, at, count, false),
            Self::Fixed(kind) => return numbers(sheet, name, kind, at, count, true),
            Self::Vectors => {
                for at in (0..count).map(|i| at + i * 16) {
                    sheet.item(name).float("x", at)?.float("y", at + 4)?.float("z", at + 8)?;
                }
            }
            Self::Bindings(bones) => {
                for at in (0..count).map(|i| at + i * bones * 8) {
                    sheet.item(name).numbers("weights", Number::F32, at, bones as usize)?.shown(
                        "bones",
                        Number::U32,
                        at + bones * 4,
                        bones as usize,
                    )?;
                }
            }
            Self::Edges(floats, size) => {
                for at in (0..count).map(|i| at + i * size) {
                    sheet.item(name).shown("vertices", Number::U16, at, 2)?.float("squaredLength", at + 4)?.numbers(
                        "values",
                        Number::F32,
                        at + 8,
                        floats as usize - 1,
                    )?;
                }
            }
        }
        Ok(())
    }
}

/// Shows the lists of the object at `object`; gives the number of their entries.
fn lists(res: &Resource, sheet: &mut Sheet, object: u64, lists: &[List]) -> Result<u64, ResourceError> {
    let mut total = 0;
    for &(name, at, entries) in lists {
        let address = res.u64(object + at)?;
        let count = u64::from(res.u16(object + at + 8)?);
        if address == 0 || count == 0 {
            continue;
        }
        entries.show(sheet, name, address, count)?;
        total += count;
    }
    Ok(total)
}

fn cloth<'a>(res: &'a Resource, sheet: &mut Sheet<'a>, name: u32, at: u64) -> Result<u64, ResourceError> {
    let layout = if res.version == RDR2_VERSION { RDR2 } else { GTA5 };
    let controller = res.u64(at + 0x20)?;
    let bytes = res.bytes(controller + 0x58, NAME)?;
    let source = bytes.split(|b| *b == 0).next().unwrap_or_default();
    sheet.item("Cloth").fixed("name", format!("0x{name:08X}")).fixed("source", String::from_utf8_lossy(source));
    sheet.inside(|sheet| {
        let (tags, count) = (res.u64(at + 0x30)?, u64::from(res.u16(at + 0x38)?));
        numbers(sheet, "BoundTags", Number::Hash, tags, count, true)?;
        let mut total = 0;
        let parts = [
            ("Controller", controller, layout.controller),
            ("Bridge", res.u64(controller + 0x10)?, layout.bridge),
            ("Simulated", res.u64(controller + layout.cloth)?, layout.simulated),
        ];
        for (name, object, fields) in parts {
            sheet.item(name);
            total += sheet.inside(|sheet| lists(res, sheet, object, fields))?;
        }
        Ok(total)
    })
}

pub struct Cloths;

impl Table for Cloths {
    const ELEMENT: &'static str = "Cloths";

    fn describe<'a>(res: &'a Resource, sheet: &mut Sheet<'a>) -> Result<usize, ResourceError> {
        let root = Resource::ROOT;
        let list = |at: u64| Ok::<_, ResourceError>((res.u64(root + at)?, u64::from(res.u16(root + at + 8)?)));
        let ((names, count), (addresses, others)) = (list(0x20)?, list(0x30)?);
        if count != others {
            return Err(bad("the cloths and their names differ in number"));
        }
        sheet.item(Self::ELEMENT);
        sheet.inside(|sheet| {
            let mut total = 0;
            for i in 0..count {
                total += cloth(res, sheet, res.u32(names + i * 4)?, res.u64(addresses + i * 8)?)?;
            }
            Ok(total as usize)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{Change, Kind, plain};

    /// A file of one cloth: 3 vertices, 1 edge.
    fn file(version: u32, layout: &Layout) -> Resource {
        let mut system = vec![0; 0x2000];
        let mut put = |at: usize, bytes: &[u8]| system[at..at + bytes.len()].copy_from_slice(bytes);
        let address = |at: usize| (Resource::ROOT + at as u64).to_le_bytes();
        for (at, to) in [(0x20, 0x80), (0x30, 0x90), (0x90, 0x100), (0x120, 0x200), (0x130, 0xA0), (0x210, 0x400)] {
            put(at, &address(to));
        }
        put(0x200 + layout.cloth as usize, &address(0x700));
        for (at, count) in [(0x28, 1u16), (0x38, 1), (0x138, 2)] {
            put(at, &count.to_le_bytes());
        }
        put(0x80, &7u32.to_le_bytes());
        put(0xA0, &[1, 2, 0, 0, 3]);
        put(0x258, b"accs");
        let mut next = 0xA00;
        for (object, lists) in [(0x200, layout.controller), (0x400, layout.bridge), (0x700, layout.simulated)] {
            for (_, at, _) in lists {
                put(object + *at as usize, &address(next));
                put(object + *at as usize + 8, &[3]);
                put(next, &0.5f32.to_le_bytes());
                next += 0x100;
            }
        }
        Resource { version, system, graphics: Vec::new() }
    }

    #[test]
    fn cloth_of_both_games_shows_its_numbers_and_takes_others() {
        for (version, layout) in [(8, &GTA5), (RDR2_VERSION, &RDR2)] {
            let res = file(version, layout);
            assert!(Kind::Cloths.check(&res, plain).unwrap() > 30);
            let (xml, _) = Kind::Cloths.to_xml(&res).unwrap();
            assert!(xml.contains("<Cloth name=\"0x00000007\" source=\"accs\">"), "{xml}");
            assert!(xml.contains("<BoundTags from=\"0\" values=\"0x00000201 0x00000003\" />"), "{xml}");
            let moved = xml.replacen("<Vertex x=\"0.5\"", "<Vertex x=\"0.75\"", 1);
            let Some(Change::Numbers(new)) = Kind::Cloths.from_xml(&res, &moved).unwrap() else { panic!("{xml}") };
            assert_eq!(new.system.iter().zip(&res.system).filter(|(a, b)| a != b).count(), 1);
            assert!(
                Kind::Cloths.from_xml(&res, &xml.replacen("values=\"0x00000201", "values=\"0x00000202", 1)).is_err()
            );
        }
    }
}
