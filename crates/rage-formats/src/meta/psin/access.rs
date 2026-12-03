//! Direct access to the values of a container, for readers that know which
//! structs and members they want.

use rage_core::bytes::LeRead;

use super::{ELEMENT, Psin};

/// The pairs of a map: per pair its key (a number or a name hash) and the
/// bytes of its value.
#[derive(Debug, Default)]
pub struct Pairs<'a> {
    /// The struct the values are, if they are structs.
    pub value_type: Option<u32>,
    pub pairs: Vec<(u64, &'a [u8])>,
}

impl<'a> Psin<'a> {
    /// The blocks that are arrays of this struct.
    pub fn blocks_of(&self, kind: u32) -> Vec<&'a [u8]> {
        let blocks = self.blocks.iter().filter(|block| block.0 == kind);
        blocks.filter_map(|&(_, at, size)| self.data.get(at..at + size)).collect()
    }

    pub fn struct_size(&self, kind: u32) -> Option<usize> {
        self.structs.get(&kind).map(|s| s.size)
    }

    /// Where a member is in its struct.
    pub fn member_offset(&self, kind: u32, name: u32) -> Option<usize> {
        self.structs.get(&kind)?.members.iter().find(|m| m.name == name).map(|m| m.offset)
    }

    /// What a pointer leads to: the bytes from there to the end of its block.
    pub fn target(&self, pointer: u64) -> Option<&'a [u8]> {
        let (_, at, end) = self.resolve(pointer)?;
        self.data.get(at..end)
    }

    /// The pairs of a map that is a member of the root struct; `None` if the
    /// root has no such map or it cannot be read.
    pub fn root_map(&self, name: u32) -> Option<Pairs<'a>> {
        let (kind, at, _) = *self.blocks.get(self.root.checked_sub(1)?)?;
        let members = &self.structs.get(&kind)?.members;
        let map = members.iter().find(|m| m.name == name && matches!(m.kind, 0x71 | 0x73 | 0x75))?;
        let part = |i: u32| members.get(i as usize).filter(|e| e.name == ELEMENT);
        let (key, value) = (part(map.reference & 0xFFFF)?, part(map.reference >> 16)?);
        let (key_size, value_size) = (self.size_of(key)?, self.size_of(value)?);
        let (value_at, pair) = self.map_layout(key, value, key_size, value_size);
        let places = self.map_pairs(map.kind, at + map.offset, pair, key_size)?;
        let pairs = places.into_iter().filter_map(|p| {
            let key = if key_size == 8 { self.data.u64_at(p)? } else { u64::from(self.data.u32_at(p)?) };
            Some((key, self.data.get(p + value_at..p + pair)?))
        });
        Some(Pairs { value_type: (value.kind == 0x05).then_some(value.reference), pairs: pairs.collect() })
    }
}
