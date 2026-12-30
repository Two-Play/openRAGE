//! Direct access to the values of a container, for readers that know which
//! structs and members they want.

use rage_core::bytes::LeRead;

use super::{ELEMENT, Member, Psin};

/// The pairs of a map: per pair its key (a number or a name hash) and the
/// bytes of its value.
#[derive(Debug, Default)]
pub struct Pairs<'a> {
    /// The struct the values are, if they are structs.
    pub value_type: Option<u32>,
    pub pairs: Vec<(u64, &'a [u8])>,
}

/// The elements of an array: the bytes of each.
#[derive(Debug, Default)]
pub struct Items<'a> {
    /// The struct they are, if they are structs.
    pub item_type: Option<u32>,
    pub items: Vec<&'a [u8]>,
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
        let (at, map, key, value) = self.root_map_members(name)?;
        let (key_size, value_size) = (self.size_of(key)?, self.size_of(value)?);
        let (value_at, pair) = self.map_layout(key, value, key_size, value_size);
        let places = self.map_pairs(map.kind, at + map.offset, pair, key_size)?;
        let pairs = places
            .into_iter()
            .filter_map(|p| Some((self.key_at(p, key_size)?, self.data.get(p + value_at..p + pair)?)));
        Some(Pairs { value_type: (value.kind == 0x05).then_some(value.reference), pairs: pairs.collect() })
    }

    /// The array `name` of a struct of the type `kind`, whose bytes `of`
    /// starts with; `None` if there is none that can be read.
    pub fn items_of(&self, kind: u32, name: u32, of: &'a [u8]) -> Option<Items<'a>> {
        let members = &self.structs.get(&kind)?.members;
        let array = members.iter().find(|m| m.name == name)?;
        let element = members.get(array.index).filter(|e| e.name == ELEMENT)?;
        let size = self.size_of(element).filter(|size| *size > 0)?;
        let header = of.get(array.offset..)?;
        let (count, pointer) = match array.kind {
            // In the struct itself.
            0x50 | 0x53 => ((array.reference & 0xFFFF) as usize, None),
            0x5C => (header.u32_at(0)? as usize, Some(header.u64_at(8)?)),
            0x52 => (usize::from(header.u16_at(8)?), Some(header.u64_at(0)?)),
            _ => return None,
        };
        let elements = match pointer {
            _ if count == 0 => &[][..],
            Some(pointer) => self.target(pointer)?,
            None => header,
        };
        let items = elements.get(..count.checked_mul(size)?)?.chunks_exact(size).collect();
        Some(Items { item_type: (element.kind == 0x05).then_some(element.reference), items })
    }

    /// Where the root struct is, its map member `name`, and the members
    /// that describe the map's keys and values.
    fn root_map_members(&self, name: u32) -> Option<(usize, &Member, &Member, &Member)> {
        let (kind, at, _) = *self.blocks.get(self.root.checked_sub(1)?)?;
        let members = &self.structs.get(&kind)?.members;
        let map = members.iter().find(|m| m.name == name && matches!(m.kind, 0x71 | 0x73 | 0x75))?;
        let part = |i: u32| members.get(i as usize).filter(|e| e.name == ELEMENT);
        Some((at, map, part(map.reference & 0xFFFF)?, part(map.reference >> 16)?))
    }

    /// A map's key of 8 bytes, or else of 4.
    fn key_at(&self, at: usize, size: usize) -> Option<u64> {
        if size == 8 { self.data.u64_at(at) } else { self.data.u32_at(at).map(u64::from) }
    }
}
