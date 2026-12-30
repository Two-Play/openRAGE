//! GTA V collisions as XML: the text [`super::bounds_from_xml`] reads back, in the form other tools for the game
//! use for a `.ybn.xml` (`<BoundsFile>`, one `<Item type="GeometryBVH">` per bound).

use std::fmt::{Display, Write};

use rage_resource::{Resource, ResourceError};

use super::super::layers::{Primitive, PrimitiveKind};
use super::xml::{MATERIAL_FLAGS, TYPE_FLAGS};
use super::{CollisionBound, CollisionMaterial, SYS, float, read_bounds, vec3};

/// Lines with an indentation of one space per level.
struct Out {
    text: String,
    depth: usize,
}

impl Out {
    fn line(&mut self, line: impl Display) {
        let _ = writeln!(self.text, "{:1$}{line}", "", self.depth);
    }

    fn value(&mut self, name: &str, v: impl Display) {
        self.line(format_args!("<{name} value=\"{v}\" />"));
    }

    fn point(&mut self, name: &str, [x, y, z]: [f32; 3]) {
        self.line(format_args!("<{name} x=\"{x}\" y=\"{y}\" z=\"{z}\" />"));
    }

    fn element(&mut self, tag: &str, inside: impl FnOnce(&mut Self)) {
        self.line(format_args!("<{tag}>"));
        self.depth += 1;
        inside(self);
        self.depth -= 1;
        self.line(format_args!("</{}>", tag.split(' ').next().unwrap_or(tag)));
    }

    /// A list with a line for each of `lines`, left out if there are none.
    fn list<T: Display>(&mut self, name: &str, lines: impl ExactSizeIterator<Item = T>) {
        if lines.len() > 0 {
            self.element(name, |out| lines.for_each(|l| out.line(l)));
        }
    }
}

/// The names of the bits set in `value`; each of the `names` is one bit, from the lowest.
fn flags(value: u32, names: &[&str]) -> String {
    let set: Vec<&str> = names.iter().enumerate().filter(|(bit, _)| value >> bit & 1 == 1).map(|(_, n)| *n).collect();
    if set.is_empty() { "NONE".to_owned() } else { set.join(", ") }
}

/// The values every bound starts with; `at` is the bound in the file.
fn base(out: &mut Out, res: &Resource, at: u64) -> Result<(), ResourceError> {
    for (name, o) in [("BoxMin", 0x30), ("BoxMax", 0x20), ("BoxCenter", 0x40), ("SphereCenter", 0x50)] {
        out.point(name, vec3(res, at + o)?);
    }
    for (name, o) in [("SphereRadius", 0x14), ("Margin", 0x2C), ("Volume", 0x6C)] {
        out.value(name, float(res, at + o)?);
    }
    out.point("Inertia", vec3(res, at + 0x60)?);
    // The material of a bound that is a single shape.
    let room = res.u8(at + 0x4E)?;
    out.value("MaterialIndex", res.u8(at + 0x4C)?);
    out.value("MaterialColourIndex", res.u8(at + 0x5D)?);
    out.value("ProceduralID", res.u8(at + 0x4D)?);
    out.value("RoomID", room & 0x1F);
    out.value("PedDensity", room >> 5);
    out.value("UnkFlags", res.u8(at + 0x4F)?);
    out.value("PolyFlags", res.u8(at + 0x5C)?);
    out.value("UnkType", res.u32(at + 0x3C)?);
    Ok(())
}

fn material(out: &mut Out, m: &CollisionMaterial) {
    out.element("Item", |out| {
        out.value("Type", m.kind);
        out.value("ProceduralID", m.procedural);
        out.value("RoomID", m.room);
        out.value("PedDensity", m.ped_density);
        out.line(format_args!("<Flags>{}</Flags>", flags(u32::from(m.flags), &MATERIAL_FLAGS)));
        out.value("MaterialColourIndex", m.colour);
        out.value("Unk", m.unknown);
    });
}

fn colour([r, g, b, a]: &[u8; 4]) -> String {
    format!("{r}, {g}, {b}, {a}")
}

fn primitive(p: &Primitive) -> String {
    let mut line = format!("<{:?} m=\"{}\"", p.kind, p.material);
    for (k, v) in p.points().iter().enumerate() {
        // A sphere has one vertex, `v`.
        let number = if p.kind == PrimitiveKind::Sphere { String::new() } else { (k + 1).to_string() };
        let _ = write!(line, " v{number}=\"{v}\"");
    }
    if p.kind != PrimitiveKind::Box {
        let _ = write!(line, " radius=\"{}\"", p.radius);
    }
    line + " />"
}

fn polygons(out: &mut Out, b: &CollisionBound) {
    for (i, t) in b.mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let material = b.mesh.materials.get(i).copied().flatten().unwrap_or(0);
        let f = b.corner_flags.get(i).copied().unwrap_or_default().map(u8::from);
        out.line(format_args!(
            "<Triangle m=\"{material}\" v1=\"{}\" v2=\"{}\" v3=\"{}\" f1=\"{}\" f2=\"{}\" f3=\"{}\" />",
            t[0], t[1], t[2], f[0], f[1], f[2]
        ));
    }
    b.primitives.iter().for_each(|p| out.line(primitive(p)));
}

/// The bound at `at` of the file, which is `b`.
fn bound(out: &mut Out, res: &Resource, at: u64, b: &CollisionBound) -> Result<(), ResourceError> {
    base(out, res, at)?;
    out.list(
        "CompositeTransform",
        ["1, 0, 0, 0", "0, 1, 0, 0", "0, 0, 1, 0", "0, 0, 0, 1"].map(|r| r.replace(',', "")).iter(),
    );
    out.line(format_args!("<CompositeFlags1>{}</CompositeFlags1>", flags(b.type_flags, &TYPE_FLAGS)));
    out.line(format_args!("<CompositeFlags2>{}</CompositeFlags2>", flags(b.include_flags, &TYPE_FLAGS)));
    // The vertices are written from here.
    let centre = vec3(res, at + 0xA0)?;
    out.point("GeometryCenter", centre);
    out.value("UnkFloat1", float(res, at + 0x9C)?);
    out.value("UnkFloat2", float(res, at + 0xAC)?);
    out.element("Materials", |out| b.materials.iter().for_each(|m| material(out, m)));
    out.list("MaterialColours", b.material_colours.iter().map(colour));
    let vertex = |p: &[f32; 3]| format!("{}, {}, {}", p[0] - centre[0], p[1] - centre[1], p[2] - centre[2]);
    out.list("Vertices", b.mesh.positions.iter().map(vertex));
    out.list("VertexColours", b.vertex_colours.iter().map(colour));
    out.element("Polygons", |out| polygons(out, b));
    Ok(())
}

/// A GTA V collision file (`.ybn`) as XML. Fails for one [`read_bounds`] does not read.
pub fn bounds_xml(res: &Resource) -> Result<String, ResourceError> {
    let bounds = read_bounds(res)?;
    let list = res.u64(SYS + 0x70)?;
    let mut out = Out { text: "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n".to_owned(), depth: 0 };
    let mut done = Ok(());
    out.element("BoundsFile", |out| {
        out.element("Bounds type=\"Composite\"", |out| {
            done = base(out, res, SYS);
            out.element("Children", |out| {
                for (i, b) in (0u64..).zip(&bounds) {
                    out.element("Item type=\"GeometryBVH\"", |out| {
                        let written = res.u64(list + i * 8).and_then(|at| bound(out, res, at, b));
                        if done.is_ok() {
                            done = written;
                        }
                    });
                }
            });
        });
    });
    done.map(|()| out.text)
}
