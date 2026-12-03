//! GTA VI tangent space tables (`.#tsl`, `face_engine/tangent_space_lut.rpf`):
//! four vertex numbers for each vertex of a head.
//!
//! The root has zero in its first eight bytes and at 16 a pointer to a
//! buffer as the models have them ([`crate::drawable6`]): at 8 the number of
//! elements, at 12 the bytes of one (4), at 24 the pointer to the data in the
//! graphics part. The data is 16-bit numbers, four for each vertex (so a
//! vertex takes two elements); each is the number of a vertex.
//!
//! Found by looking at the files (all 5; 6686 vertices, one has 1707). Not
//! known: what the four vertices are to the one they stand at (by the
//! archive's name, what its tangent space is worked out from) and which head
//! model a table belongs to.

use rage_resource::{Resource, ResourceError};

/// Most vertices a table may have: their numbers have 16 bits.
const MAX_VERTICES: usize = 1 << 16;

fn bad(msg: impl Into<String>) -> ResourceError {
    ResourceError::Format(msg.into())
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TangentLut {
    /// For each vertex, the numbers of four vertices.
    pub vertices: Vec<[u16; 4]>,
}

/// Whether a buffer of that many elements of `stride` bytes can be a table.
fn is_table(elements: usize, stride: u16) -> bool {
    stride == 4 && elements.is_multiple_of(2) && (1..=MAX_VERTICES).contains(&(elements / 2))
}

/// Where the buffer of a table is and how many vertices it has.
fn layout(res: &Resource) -> Result<(u64, usize), ResourceError> {
    let root = Resource::ROOT;
    if res.u64(root)? != 0 {
        return Err(bad("not a GTA VI tangent space table"));
    }
    let buffer = res.u64(root + 16)?;
    let (elements, stride) = (res.u32(buffer + 8)? as usize, res.u16(buffer + 12)?);
    if !is_table(elements, stride) {
        return Err(bad("not a GTA VI tangent space table"));
    }
    Ok((buffer, elements / 2))
}

/// Reads a tangent space table.
pub fn parse(res: &Resource) -> Result<TangentLut, ResourceError> {
    let (buffer, count) = layout(res)?;
    let data = res.bytes(res.u64(buffer + 24)?, count * 8)?;
    let vertices: Vec<[u16; 4]> = data
        .as_chunks::<8>()
        .0
        .iter()
        .map(|c| std::array::from_fn(|k| u16::from_le_bytes([c[k * 2], c[k * 2 + 1]])))
        .collect();
    if vertices.iter().flatten().any(|n| usize::from(*n) >= count) {
        return Err(bad("a tangent space table that names a vertex it does not have"));
    }
    Ok(TangentLut { vertices })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(numbers: &[[u16; 4]]) -> Resource {
        let mut s = vec![0u8; 0x60];
        s[16..24].copy_from_slice(&0x5000_0020u64.to_le_bytes());
        s[0x28..0x2C].copy_from_slice(&(numbers.len() as u32 * 2).to_le_bytes());
        s[0x2C] = 4;
        s[0x38..0x40].copy_from_slice(&0x6000_0000u64.to_le_bytes());
        let graphics = numbers.iter().flatten().flat_map(|n| n.to_le_bytes()).collect();
        Resource { version: 0, system: s, graphics }
    }

    #[test]
    fn every_vertex_has_four_numbers() {
        let lut = parse(&table(&[[1, 2, 2, 0], [0, 2, 1, 1], [1, 0, 0, 2]])).unwrap();
        assert_eq!(lut.vertices, [[1, 2, 2, 0], [0, 2, 1, 1], [1, 0, 0, 2]]);
    }

    #[test]
    fn damaged_tables_are_refused() {
        let message = |res: &Resource| parse(res).unwrap_err().to_string();
        assert_eq!(
            message(&table(&[[0, 1, 2, 0], [0, 0, 0, 0]])),
            "a tangent space table that names a vertex it does not have"
        );
        let mut odd = table(&[[0; 4]]);
        odd.system[0x28] = 3;
        assert_eq!(message(&odd), "not a GTA VI tangent space table");
        let mut stride = table(&[[0; 4]]);
        stride.system[0x2C] = 8;
        assert_eq!(message(&stride), "not a GTA VI tangent space table");
        assert_eq!(message(&table(&[])), "not a GTA VI tangent space table");
        let mut short = table(&[[0; 4], [1; 4]]);
        short.graphics.truncate(12);
        assert!(parse(&short).is_err());
        let mut root = table(&[[0; 4]]);
        root.system[0] = 1;
        assert_eq!(message(&root), "not a GTA VI tangent space table");
    }
}
