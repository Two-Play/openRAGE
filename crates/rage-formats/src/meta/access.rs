//! Direct access to the values of a meta file, for readers that know which
//! structures and entries they want.

use super::{Meta, array_header, is_array};

impl Meta {
    /// The blocks that are arrays of this structure.
    pub fn blocks_of(&self, kind: u32) -> Vec<&[u8]> {
        self.blocks.iter().filter(|block| block.name == kind).map(|block| block.data.as_slice()).collect()
    }

    pub fn struct_size(&self, kind: u32) -> Option<usize> {
        self.structs.get(&kind).map(|s| s.size)
    }

    /// Where an entry is in its structure.
    pub fn member_offset(&self, kind: u32, name: u32) -> Option<usize> {
        self.structs.get(&kind)?.entries.iter().find(|e| e.name == name).map(|e| e.offset)
    }

    /// The items of the array `entry` of `item` (a structure of the type `kind`), each of `size`
    /// bytes, one after the other; empty when it is no array or they are not all there.
    pub fn array_of(&self, kind: u32, item: &[u8], entry: u32, size: usize) -> Vec<u8> {
        let entry = self.structs.get(&kind).and_then(|s| s.entries.iter().find(|e| e.name == entry));
        let header = entry.filter(|e| is_array(e.kind)).and_then(|e| array_header(item, e.offset, e.kind).ok());
        header.and_then(|(pointer, count)| self.array(pointer, count, size).ok()).unwrap_or_default()
    }

    /// What a pointer leads to: the bytes from there to the end of its block.
    pub fn target(&self, pointer: u64) -> Option<&[u8]> {
        let (id, offset) = self.unpack(pointer);
        self.block(id).filter(|_| pointer != 0)?.data.get(offset..)
    }
}
