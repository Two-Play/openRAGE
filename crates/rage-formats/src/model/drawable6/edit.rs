//! Moving the vertices of a GTA VI model, and changing its texture
//! coordinates, with the same triangles as before.
//!
//! The new numbers take the place of the old ones in the vertex buffers of
//! the most detailed level. What encloses the vertices grows with them: the
//! spheres of the index buffer's clusters, the boxes of the geometries and
//! the drawable's own sphere and box get larger by the way the vertices went,
//! at most. So nothing has to be known about the space they are in, and no
//! vertex ends up outside.
//!
//! What stays as it was, and may no longer fit: normals and tangents (their
//! encoding is not known), the other levels of detail, and the shape for ray
//! tracing, which is another file.

use super::*;

/// The vertices of one geometry of the most detailed level, as stored.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Geometry {
    /// Which drawable of the resource it belongs to, and its number in it.
    pub drawable: usize,
    pub number: usize,
    pub shader: u16,
    pub positions: Vec<[f32; 3]>,
    /// The first texture coordinates; empty when it has none that are read.
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

/// Where a geometry is in the system part.
#[derive(Debug, Clone, Copy)]
struct Place {
    drawable: usize,
    number: usize,
    /// The drawable's, the model's and the geometry's own place.
    at: usize,
    model: usize,
    geometry: usize,
    shader: u16,
}

impl Reader<'_> {
    fn drawables(&self) -> Result<Vec<usize>, ModelError> {
        match root(self.sys).ok_or(ModelError::NotAModel)? {
            Root::Drawable => Ok(vec![0]),
            Root::Fragment => Ok(vec![self.s(24, 176)?]),
            Root::Dictionary => {
                let count = self.u16(56)?;
                let list = self.s(48, count * 8)?;
                (0..count).map(|i| self.s(list + i * 8, 176)).collect()
            }
        }
    }

    fn places(&self) -> Result<Vec<Place>, ModelError> {
        let mut out = Vec::new();
        for (drawable, at) in self.drawables()?.into_iter().enumerate() {
            let (list, models) = self.first_level(at)?;
            let mut number = 0;
            for m in 0..models {
                let model = self.s(list + m * 8, 56)?;
                let count = self.u16(model + 16)?;
                if !(1..=MAX_MESHES).contains(&count) {
                    return Err(bad("an impossible number of geometries"));
                }
                let geometries = self.s(model + 8, count * 8)?;
                let shaders = self.s(model + 32, count * 2).ok();
                for g in 0..count {
                    let geometry = self.s(geometries + g * 8, 160)?;
                    let shader = shaders.and_then(|s| self.sys.u16_at(s + g * 2)).unwrap_or(0);
                    out.push(Place { drawable, number, at, model, geometry, shader });
                    number += 1;
                }
            }
        }
        Ok(out)
    }

    /// The most detailed level that has models.
    fn first_level(&self, at: usize) -> Result<(usize, usize), ModelError> {
        (0..4).find_map(|lod| self.level(at + 80 + lod * 8).ok()).ok_or_else(|| bad("no level of detail"))
    }

    /// Where the vertex data of a geometry starts in the graphics part, and
    /// what it is.
    fn vertex_data(&self, geometry: usize) -> Result<(usize, VertexData<'_>), ModelError> {
        let vb = self.s(geometry + 8, 80)?;
        let format = self.s(vb + 64, 320)?;
        let flags = self.u32(format + 0x138)?;
        let count = (flags >> 10) as usize;
        if flags & 1 == 0 || !(1..=MAX_VERTICES).contains(&count) {
            return Err(bad("an impossible vertex count"));
        }
        let (data, _) = self.buffer(vb)?;
        Ok((self.graphics_offset(vb + 24)?, VertexData { sys: self.sys, format, data, count }))
    }

    fn graphics_offset(&self, at: usize) -> Result<usize, ModelError> {
        let pointer = self.sys.u64_at(at).and_then(|p| p.checked_sub(GRAPHICS));
        pointer.map(|p| p as usize).ok_or_else(|| bad("a buffer that leads nowhere"))
    }

    /// The index buffer of a geometry and where it is in the graphics part.
    fn index_data(&self, geometry: usize) -> Result<(usize, &[u8]), ModelError> {
        let buffer = self.s(self.s(geometry + 64, 16)?, 64)?;
        Ok((self.graphics_offset(buffer + 24)?, self.buffer(buffer)?.0))
    }

    fn geometry_at(&self, place: &Place) -> Result<Geometry, ModelError> {
        let (_, vertices) = self.vertex_data(place.geometry)?;
        Ok(Geometry {
            drawable: place.drawable,
            number: place.number,
            shader: place.shader,
            positions: vertices.positions()?,
            uvs: vertices.coordinates(TEXCOORD),
            indices: self.indices(place.geometry, vertices.count)?,
        })
    }
}

/// The vertices and triangles of the most detailed level of every drawable.
pub fn geometries(system: &[u8], graphics: &[u8]) -> Result<Vec<Geometry>, ModelError> {
    let reader = Reader { sys: system, gfx: graphics };
    reader.check_pages()?;
    reader.places()?.iter().map(|p| reader.geometry_at(p)).collect()
}

/// The addresses of the model's drawables.
pub(crate) fn addresses(system: &[u8]) -> Result<Vec<u64>, ModelError> {
    Ok(Reader { sys: system, gfx: &[] }.drawables()?.into_iter().map(|d| SYSTEM + d as u64).collect())
}

/// Whether two numbers are the same but for the digits a text format cuts off.
fn same(old: f32, new: f32) -> bool {
    (old - new).abs() <= (old.abs() * 2.5e-7).max(1e-6)
}

/// How far the vertices of a geometry went.
fn ways(old: &[[f32; 3]], new: &[[f32; 3]]) -> Vec<f32> {
    let way = |a: &[f32; 3], b: &[f32; 3]| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt();
    old.iter().zip(new).map(|(a, b)| if (0..3).all(|k| same(a[k], b[k])) { 0.0 } else { way(a, b) }).collect()
}

/// Puts the positions and texture coordinates of `new`, geometries as
/// [`geometries`] gives them, into the model. How many vertices changed.
pub fn put(system: &mut [u8], graphics: &mut [u8], new: &[Geometry]) -> Result<usize, ModelError> {
    let (sys, gfx) = (system.to_vec(), graphics.to_vec());
    let reader = Reader { sys: &sys, gfx: &gfx };
    let places = reader.places()?;
    let old = geometries(&sys, &gfx)?;
    let mut changed = 0;
    for geometry in new {
        let found = old.iter().position(|o| (o.drawable, o.number) == (geometry.drawable, geometry.number));
        let at = found.ok_or_else(|| bad("a geometry the model does not have"))?;
        let (place, old) = (&places[at], &old[at]);
        if (old.positions.len(), old.uvs.len()) != (geometry.positions.len(), geometry.uvs.len())
            || old.indices != geometry.indices
        {
            return Err(bad("other vertices or triangles than the model has: only moving them is possible"));
        }
        let (start, vertices) = reader.vertex_data(place.geometry)?;
        let data = graphics.get_mut(start..start + vertices.data.len()).ok_or_else(|| bad("truncated"))?;
        let ways = ways(&old.positions, &geometry.positions);
        if ways.iter().any(|w| *w > 0.0) {
            vertices.put_positions(data, &old.positions, &geometry.positions)?;
            let (index_at, index) = reader.index_data(place.geometry)?;
            grow_clusters(&mut graphics[index_at..index_at + index.len()], vertices.count, &ways)?;
            grow_bounds(&reader, system, place, ways.iter().copied().fold(0.0, f32::max))?;
        }
        let data = &mut graphics[start..start + vertices.data.len()];
        let uvs = vertices.put_coordinates(data, &old.uvs, &geometry.uvs)?;
        changed += ways.iter().zip(uvs).filter(|(way, uv)| **way > 0.0 || *uv).count();
    }
    check(system, graphics, new)?;
    Ok(changed)
}

/// How exactly each axis of these positions can be stored: a step of the 16
/// bits that the axis with the fewest has, over the width of the geometry.
fn steps(positions: &[[f32; 3]]) -> [f32; 3] {
    [0, 1, 2].map(|axis| {
        let range = positions.iter().map(|p| p[axis]);
        let (low, high) = (range.clone().fold(f32::MAX, f32::min), range.fold(f32::MIN, f32::max));
        (high - low).max(0.0) / 65535.0
    })
}

/// Reads the model again: its vertices must be where they were put.
fn check(system: &[u8], graphics: &[u8], new: &[Geometry]) -> Result<(), ModelError> {
    let now = geometries(system, graphics)?;
    for wanted in new {
        let found = now.iter().find(|g| (g.drawable, g.number) == (wanted.drawable, wanted.number));
        let close = |a: f32, b: f32| (a - b).abs() <= (b.abs() * 1e-4).max(2e-3);
        let steps = steps(&wanted.positions);
        let there = |a: &[f32; 3], b: &[f32; 3]| (0..3).all(|k| close(a[k], b[k]) || (a[k] - b[k]).abs() <= steps[k]);
        let fits = found.is_some_and(|g| {
            g.indices == wanted.indices
                && g.positions.iter().zip(&wanted.positions).all(|(a, b)| there(a, b))
                && g.uvs.as_flattened().iter().zip(wanted.uvs.as_flattened()).all(|(a, b)| close(*a, *b))
        });
        if !fits {
            return Err(bad("the changed model does not read back as it was given"));
        }
    }
    Ok(())
}

/// The bits of each stored number of a fixed-point position.
const BITS: [u32; 3] = [24, 24, 16];

fn fixed(q: u64) -> [u64; 3] {
    [q >> 8 & 0xFF_FFFF, (q >> 32 & 0xFFFF) << 8 | q & 0xFF, q >> 48]
}

fn packed(parts: [u64; 3]) -> u64 {
    parts[0] << 8 | (parts[1] >> 8) << 32 | parts[1] & 0xFF | parts[2] << 48
}

/// Which stored number holds the x, y and z of a position (see
/// `VertexData::fixed_point_positions`).
fn stored_axes(axes: u32) -> [usize; 3] {
    match axes {
        0 => [2, 1, 0],
        1 => [1, 2, 0],
        _ => [0, 1, 2],
    }
}

impl VertexData<'_> {
    /// Puts positions in the place of the old ones; numbers that did not
    /// change keep their bytes.
    fn put_positions(&self, data: &mut [u8], old: &[[f32; 3]], new: &[[f32; 3]]) -> Result<(), ModelError> {
        if new.as_flattened().iter().any(|v| !v.is_finite() || v.abs() >= 1e7) {
            return Err(bad("positions that are no numbers"));
        }
        let (at, size, encoding) = self.part(POSITION);
        match (size, encoding) {
            (12, 6) => {
                for (i, (a, b)) in old.as_flattened().iter().zip(new.as_flattened()).enumerate() {
                    if !same(*a, *b) {
                        data[at + i * 4..at + i * 4 + 4].copy_from_slice(&b.to_le_bytes());
                    }
                }
                Ok(())
            }
            (8, 16) => self.put_fixed_point(data, at, old, new),
            _ => Err(bad("positions of an unknown kind")),
        }
    }

    fn put_fixed_point(
        &self,
        data: &mut [u8],
        at: usize,
        old: &[[f32; 3]],
        new: &[[f32; 3]],
    ) -> Result<(), ModelError> {
        let header = |o| vec3(self.data, o).ok_or_else(|| bad("positions that are no numbers"));
        let (mut bias, mut scale) = (header(96)?, header(112)?);
        let axes = stored_axes(self.data.u32_at(108).unwrap_or_default());
        let numbers = self.data[at..at + self.count * 8].as_chunks::<8>().0;
        let mut parts: Vec<[u64; 3]> = numbers.iter().map(|c| fixed(u64::from_le_bytes(*c))).collect();
        for (axis, k) in axes.into_iter().enumerate() {
            let most = ((1u64 << BITS[k]) - 1) as f64;
            let moved = |i: usize| !same(old[i][axis], new[i][axis]);
            let place = |v: f32, bias: f32, scale: f32| ((f64::from(v) - f64::from(bias)) / f64::from(scale)).round();
            let fits = |i: usize| scale[k] > 0.0 && (0.0..=most).contains(&place(new[i][axis], bias[k], scale[k]));
            if (0..self.count).filter(|i| moved(*i)).all(fits) {
                for i in (0..self.count).filter(|i| moved(*i)) {
                    parts[i][k] = place(new[i][axis], bias[k], scale[k]) as u64;
                }
                continue;
            }
            // Further out than the numbers reach: another scale, for all.
            let range = new.iter().map(|p| p[axis]);
            let (low, high) = (range.clone().fold(f32::MAX, f32::min), range.fold(f32::MIN, f32::max));
            bias[k] = low;
            scale[k] = ((f64::from(high) - f64::from(low)) / most) as f32 * (1.0 + 2.0 * f32::EPSILON);
            for (part, p) in parts.iter_mut().zip(new) {
                part[k] = if scale[k] > 0.0 { place(p[axis], bias[k], scale[k]).clamp(0.0, most) as u64 } else { 0 };
            }
        }
        for k in 0..3 {
            data[96 + k * 4..100 + k * 4].copy_from_slice(&bias[k].to_le_bytes());
            data[112 + k * 4..116 + k * 4].copy_from_slice(&scale[k].to_le_bytes());
        }
        for (i, part) in parts.into_iter().enumerate() {
            data[at + i * 8..at + i * 8 + 8].copy_from_slice(&packed(part).to_le_bytes());
        }
        Ok(())
    }

    /// Puts the first texture coordinates in the place of the old ones; which
    /// vertices got others.
    fn put_coordinates(&self, data: &mut [u8], old: &[[f32; 2]], new: &[[f32; 2]]) -> Result<Vec<bool>, ModelError> {
        let differs = |a: &[f32; 2], b: &[f32; 2], within: f32| (0..2).any(|k| (a[k] - b[k]).abs() > within);
        let (at, _, encoding) = self.part(TEXCOORD);
        let scale = self.data.u32_at(124).map(f32::from_bits).filter(|s| s.is_finite()).unwrap_or(1.0);
        // The step of 16-bit numbers is larger than what text formats cut off.
        let within = if encoding == 38 { (scale / 32767.0 * 0.5).max(1e-6) } else { 1e-6 };
        let changed: Vec<bool> = if new.is_empty() {
            vec![false; self.count]
        } else {
            old.iter().zip(new).map(|(a, b)| differs(a, b, within)).collect()
        };
        for i in (0..new.len()).filter(|i| changed[*i]) {
            for (k, v) in new[i].iter().enumerate() {
                if encoding == 38 {
                    let number = (v / scale * 32767.0).round();
                    if !(-32767.0..=32767.0).contains(&number) {
                        return Err(bad(format!("texture coordinates beyond {scale}, the most this model can store")));
                    }
                    let to = at + i * 4 + k * 2;
                    data[to..to + 2].copy_from_slice(&(number as i16).to_le_bytes());
                } else {
                    let to = at + i * 8 + k * 4;
                    data[to..to + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
        }
        Ok(changed)
    }
}

/// The smallest half float that is not below `v`.
fn half_above(v: f32) -> Option<u16> {
    let bits = (0..0x7C00u16).collect::<Vec<_>>().partition_point(|b| f16_to_f32(*b) < v);
    (bits < 0x7C00).then_some(bits as u16)
}

/// Makes the spheres of the clusters larger by the way their vertices went,
/// and switches off culling them by where their triangles look.
fn grow_clusters(index: &mut [u8], vertices: usize, ways: &[f32]) -> Result<(), ModelError> {
    let copy = index.to_vec();
    let buffer = ClusterBuffer::parse(&copy, vertices)?;
    let mut next = (0, 0);
    for cluster in 0..buffer.cluster_count {
        let at = 12 + cluster * 16;
        let refs = (buffer.word(at)? & 127) as usize + 1;
        let first = unwrap_16(buffer.word(at + 4)? & 0xFFFF, next.0);
        next.0 = first + refs;
        let mut way = 0f32;
        for i in first..first + refs {
            way = way.max(ways[buffer.reference(i)? as usize]);
        }
        if way > 0.0 {
            let radius = f16_to_f32(copy.u16_at(at + 2).unwrap_or_default());
            let radius = half_above(radius + way).ok_or_else(|| bad("vertices moved too far"))?;
            index[at + 2..at + 4].copy_from_slice(&radius.to_le_bytes());
            index[at + 11] = 0;
            let last = buffer.word(at + 12)? & 0xFFF;
            index[at + 12..at + 16].copy_from_slice(&last.to_le_bytes());
        }
    }
    Ok(())
}

/// Makes the boxes of the model's geometries and the drawable's sphere and
/// box larger by `way` on all sides.
fn grow_bounds(reader: &Reader, system: &mut [u8], place: &Place, way: f32) -> Result<(), ModelError> {
    let mut add = |at: usize, by: f32| {
        let old = system.u32_at(at).map(f32::from_bits).unwrap_or_default();
        system[at..at + 4].copy_from_slice(&(old + by).to_le_bytes());
    };
    let mut grow_box = |low: usize, high: usize| {
        for k in 0..3 {
            add(low + k * 4, -way);
            add(high + k * 4, way);
        }
    };
    grow_box(place.at + 48, place.at + 64);
    let count = reader.u16(place.model + 16)?;
    let boxes = if count > 1 { count + 1 } else { 1 };
    let list = reader.s(place.model + 24, boxes * 32)?;
    (0..boxes).for_each(|i| grow_box(list + i * 32, list + i * 32 + 16));
    add(place.at + 44, way);
    Ok(())
}

#[cfg(test)]
mod tests;
