//! GTA IV facial shapes (`.wbs`): how the vertices of a cutscene character's head move for every expression, such as
//! `jaw_wide_open` or `left_blink`. An RSC5 resource of type 1. Read as text, and changed text is put back.
//!
//! * root: `0x04` names of the meshes (pointer list with u16 count at `0x08`), `0x0C` hash table of the expressions
//!   (list heads, u16 number of them at `0x10`, u16 number of expressions at `0x12`);
//! * entry of the table: `0x00` u16 hash, `0x04` expression, `0x08` next entry;
//! * expression: `0x04` name (64 bytes), `0x44` its number, `0x48` its meshes (pointer list with u16 count);
//! * mesh, from `0x40`: `0x04` a shape per expression number (pointer list with u16 count), `0x0C` name, `0x10` three
//!   empty vertex buffers the game mixes the head in, `0x20` u32 number of vertices;
//! * shape: `0x00` u32 number of vertices of the mesh, lists with u16 count and room of the offsets of the position at
//!   `0x2C` (four i16), of the tangent at `0x34` and of the normal at `0x3C` (four i8 each), `0x4C` the numbers of the
//!   vertices they are for (u32, growing).
//!
//! An offset is stored as zero, z, y, x. That the third list is the normals was measured: they are at right angles to
//! the normals of the head's model. What the unit of the positions is, is not known, so they are shown as stored.

use std::fmt::Write;

use rage_resource::rsc5::{At, Rsc5Editor};
use rage_resource::{Resource, ResourceError};

/// Of an RSC5 resource (web pages and texture dictionaries of other kinds use small numbers too).
pub const TYPE_FACES: u32 = 1;

const SYSTEM_BASE: u64 = Resource::ROOT;
const NAME_SIZE: usize = 64;
const POSITIONS: u64 = 0x2C;
const TANGENTS: u64 = 0x34;
const NORMALS: u64 = 0x3C;
const VERTICES: u64 = 0x4C;
/// More than any file has, against damaged ones.
const MAX_CHAIN: usize = 10_000;

fn bad(msg: impl Into<String>) -> ResourceError {
    ResourceError::Format(msg.into())
}

/// How one vertex moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offset {
    pub vertex: u32,
    pub position: [i16; 3],
    pub normal: [i8; 3],
    pub tangent: [i8; 3],
}

/// What an expression does to a mesh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    pub name: String,
    pub offsets: Vec<Offset>,
    at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mesh {
    pub name: String,
    pub vertices: u32,
    pub shapes: Vec<Shape>,
}

/// The meshes of a file; a head without expressions has none.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Faces {
    pub meshes: Vec<Mesh>,
}

fn pointer(res: &Resource, at: u64) -> Result<u64, ResourceError> {
    Ok(res.u32(at)?.into())
}

fn name(res: &Resource, at: u64) -> Result<String, ResourceError> {
    let mut bytes = Vec::new();
    while bytes.len() < NAME_SIZE {
        match res.u8(at + bytes.len() as u64)? {
            0 => break,
            b => bytes.push(b),
        }
    }
    match String::from_utf8(bytes) {
        Ok(name) if !name.is_empty() && name.bytes().all(|b| b.is_ascii_graphic()) => Ok(name),
        _ => Err(bad("a name is damaged")),
    }
}

/// The expressions of the hash table, by their numbers.
fn expressions(res: &Resource) -> Result<Vec<u64>, ResourceError> {
    let (table, buckets, count) =
        (pointer(res, SYSTEM_BASE + 0x0C)?, res.u16(SYSTEM_BASE + 0x10)?, res.u16(SYSTEM_BASE + 0x12)?);
    let mut found = Vec::new();
    for bucket in 0..u64::from(buckets) {
        let mut entry = pointer(res, table + bucket * 4)?;
        while entry != 0 {
            let expression = pointer(res, entry + 0x04)?;
            found.push((res.u32(expression + 0x44)?, expression));
            if found.len() > MAX_CHAIN {
                return Err(bad("the table of expressions does not end"));
            }
            entry = pointer(res, entry + 0x08)?;
        }
    }
    found.sort_unstable();
    let in_order = found.iter().zip(0..).all(|((number, _), i)| *number == i);
    if !in_order || found.len() != usize::from(count) {
        return Err(bad("the expressions are not numbered one by one"));
    }
    Ok(found.into_iter().map(|(_, at)| at).collect())
}

/// Reads the facial shapes of a head.
pub fn parse(res: &Resource) -> Result<Faces, ResourceError> {
    let expressions = expressions(res)?;
    let mut names = Vec::with_capacity(expressions.len());
    let mut meshes: Vec<u64> = Vec::new();
    for &at in &expressions {
        names.push(name(res, at + 0x04)?);
        let list = pointer(res, at + 0x48)?;
        for i in 0..u64::from(res.u16(at + 0x4C)?) {
            let mesh = pointer(res, list + i * 4)?;
            if !meshes.contains(&mesh) {
                meshes.push(mesh);
            }
        }
    }
    let meshes = meshes.into_iter().map(|at| read_mesh(res, at + 0x40, &names)).collect::<Result<_, _>>()?;
    Ok(Faces { meshes })
}

fn read_mesh(res: &Resource, at: u64, names: &[String]) -> Result<Mesh, ResourceError> {
    let (list, count) = (pointer(res, at + 0x04)?, usize::from(res.u16(at + 0x08)?));
    let vertices = res.u32(at + 0x20)?;
    if count != names.len() {
        return Err(bad(format!("a mesh has {count} shapes for {} expressions", names.len())));
    }
    let mut shapes = Vec::with_capacity(count);
    for (name, i) in names.iter().zip(0..) {
        let shape = pointer(res, list + i * 4)?;
        if res.u32(shape)? != vertices {
            return Err(bad(format!("{name} is for another number of vertices")));
        }
        let offsets = read_offsets(res, shape, vertices).map_err(|e| bad(format!("{name}: {e}")))?;
        shapes.push(Shape { name: name.clone(), offsets, at: shape });
    }
    Ok(Mesh { name: name(res, pointer(res, at + 0x0C)?)?, vertices, shapes })
}

fn read_offsets(res: &Resource, shape: u64, vertices: u32) -> Result<Vec<Offset>, ResourceError> {
    let count = res.u16(shape + VERTICES + 4)?;
    if [POSITIONS, TANGENTS, NORMALS].iter().any(|list| res.u16(shape + list + 4).ok() != Some(count)) {
        return Err(bad("the lists are not equally long"));
    }
    // The list between the normals and the vertices is empty in all files of the game.
    if res.u32(shape + 0x44)? != 0 {
        return Err(bad("a list that is not known"));
    }
    let count = usize::from(count);
    let list = |at: u64, size: usize| match count {
        0 => Ok(&[][..]),
        _ => res.bytes(pointer(res, shape + at)?, count * size),
    };
    let positions = list(POSITIONS, 8)?.as_chunks::<8>().0;
    let tangents = list(TANGENTS, 4)?.as_chunks::<4>().0;
    let normals = list(NORMALS, 4)?.as_chunks::<4>().0;
    let numbers = list(VERTICES, 4)?.as_chunks::<4>().0;
    let mut out: Vec<Offset> = Vec::with_capacity(count);
    for i in 0..count {
        let (p, t, n) = (positions[i], tangents[i], normals[i]);
        if p[..2] != [0, 0] || t[0] != 0 || n[0] != 0 {
            return Err(bad("an offset with a fourth value"));
        }
        out.push(Offset {
            vertex: u32::from_le_bytes(numbers[i]),
            position: [6, 4, 2].map(|k| i16::from_le_bytes([p[k], p[k + 1]])),
            normal: [n[3] as i8, n[2] as i8, n[1] as i8],
            tangent: [t[3] as i8, t[2] as i8, t[1] as i8],
        });
    }
    check(&out, vertices).map_err(bad)?;
    Ok(out)
}

fn check(offsets: &[Offset], vertices: u32) -> Result<(), String> {
    if let Some(w) = offsets.windows(2).find(|w| w[1].vertex <= w[0].vertex) {
        return Err(format!("vertex {} comes after vertex {}: the numbers have to grow", w[1].vertex, w[0].vertex));
    }
    match offsets.last().filter(|o| o.vertex >= vertices) {
        Some(o) => Err(format!("vertex {} of a mesh with {vertices}", o.vertex)),
        None if offsets.len() > usize::from(u16::MAX) => Err("too many vertices".to_owned()),
        None => Ok(()),
    }
}

const TEXT_HEADER: &str = "\
# GTA IV facial shapes (.wbs). Put them back with `openrage text FILE --import`.
# A line per vertex an expression moves: VERTEX  POSITION (x y z)  NORMAL (x y z)  TANGENT (x y z)
# All are offsets in whole numbers as stored (normals and tangents -128 to 127); the unit of positions is not known.
# x is sideways, y to the front, z up. Vertices are those of the head's model and have to grow.
# Expressions cannot be added or renamed; one that is left out here stays as it is.
";

impl Faces {
    /// Number of expressions.
    pub fn expressions(&self) -> usize {
        self.meshes.first().map_or(0, |m| m.shapes.len())
    }

    /// The shapes as text ([`from_text`] reads it).
    pub fn to_text(&self) -> String {
        let mut out = String::from(TEXT_HEADER);
        // Writing to a string does not fail.
        for (i, mesh) in self.meshes.iter().enumerate() {
            let _ = writeln!(out, "\nmesh {i}  # {}, {} vertices", mesh.name, mesh.vertices);
            for shape in &mesh.shapes {
                let _ = writeln!(out, "\nexpression {}", shape.name);
                for o in &shape.offsets {
                    let ([x, y, z], [a, b, c], [d, e, f]) = (o.position, o.normal, o.tangent);
                    let _ = writeln!(out, "  {}  {x} {y} {z}  {a} {b} {c}  {d} {e} {f}", o.vertex);
                }
            }
        }
        out
    }

    /// The mesh and expression a line starts, or adds an offset to it.
    fn line(&mut self, words: &[&str], place: &mut (usize, Option<usize>)) -> Result<(), String> {
        match words {
            ["mesh", number] => {
                let mesh = number.parse().ok().filter(|i| *i < self.meshes.len());
                *place = (mesh.ok_or_else(|| format!("there is no mesh {number}"))?, None);
            }
            ["expression", name] => {
                let mesh = self.meshes.get_mut(place.0).ok_or("this file has no expressions")?;
                let shape = mesh.shapes.iter().position(|s| s.name == *name);
                let shape = shape.ok_or_else(|| format!("there is no expression {name}"))?;
                mesh.shapes[shape].offsets.clear();
                place.1 = Some(shape);
            }
            _ => {
                let shape = place.1.ok_or("this is not in an expression")?;
                self.meshes[place.0].shapes[shape].offsets.push(offset(words)?);
            }
        }
        Ok(())
    }
}

fn offset(words: &[&str]) -> Result<Offset, String> {
    fn numbers<T: std::str::FromStr + Copy>(words: &[&str]) -> Result<[T; 3], String> {
        let one = |w: &str| w.parse::<T>().map_err(|_| format!("{w:?} does not fit here"));
        Ok([one(words[0])?, one(words[1])?, one(words[2])?])
    }
    if words.len() != 10 {
        return Err(format!("expected a vertex and nine numbers, found {} words", words.len()));
    }
    Ok(Offset {
        vertex: words[0].parse().map_err(|_| format!("{:?} is not a vertex", words[0]))?,
        position: numbers(&words[1..4])?,
        normal: numbers(&words[4..7])?,
        tangent: numbers(&words[7..])?,
    })
}

/// The file `text` stands for (`flags` are those of the RSC5 header); `None` if it changes nothing.
pub fn from_text(res: &Resource, flags: u32, text: &str) -> Result<Option<Vec<u8>>, ResourceError> {
    let old = parse(res)?;
    let mut new = old.clone();
    let mut place = (0, None);
    for (i, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default();
        let words: Vec<&str> = line.split_whitespace().collect();
        if !words.is_empty() {
            new.line(&words, &mut place).map_err(|what| bad(format!("line {}: {what}", i + 1)))?;
        }
    }
    for mesh in &new.meshes {
        for shape in &mesh.shapes {
            check(&shape.offsets, mesh.vertices).map_err(|what| bad(format!("{}: {what}", shape.name)))?;
        }
    }
    if new == old {
        return Ok(None);
    }
    let mut e = Rsc5Editor::new(res, flags)?;
    let shapes = |f: &Faces| f.meshes.iter().flat_map(|m| m.shapes.clone()).collect::<Vec<_>>();
    for (before, after) in shapes(&old).iter().zip(&shapes(&new)).filter(|(b, a)| b != a) {
        write_shape(&mut e, before, after)?;
    }
    let file = e.build()?;
    if parse(&Resource::from_rsc5(&file)?)? != new {
        return Err(bad("the written shapes do not read back the same"));
    }
    Ok(Some(file))
}

/// Writes the lists of a shape, in their old place if they fit there.
fn write_shape(e: &mut Rsc5Editor, old: &Shape, new: &Shape) -> Result<(), ResourceError> {
    let bytes = |f: &dyn Fn(&Offset) -> Vec<u8>| new.offsets.iter().flat_map(f).collect::<Vec<u8>>();
    let small = |[x, y, z]: [i8; 3]| vec![0, z as u8, y as u8, x as u8];
    let lists = [
        (POSITIONS, bytes(&|o| [0, o.position[2], o.position[1], o.position[0]].map(i16::to_le_bytes).concat())),
        (TANGENTS, bytes(&|o| small(o.tangent))),
        (NORMALS, bytes(&|o| small(o.normal))),
        (VERTICES, bytes(&|o| o.vertex.to_le_bytes().to_vec())),
    ];
    let count = (new.offsets.len() as u16).to_le_bytes();
    let fits = new.offsets.len() <= old.offsets.len();
    for (list, data) in lists {
        let at = old.at + list;
        if fits {
            let place = pointer(&e.resource, at)?;
            if !data.is_empty() {
                e.resource.bytes_mut(place, data.len())?.copy_from_slice(&data);
            }
        } else {
            let block = e.add_system(data);
            e.point(At::Kept(at), block);
            e.resource.bytes_mut(at + 6, 2)?.copy_from_slice(&count);
        }
        e.resource.bytes_mut(at + 4, 2)?.copy_from_slice(&count);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
