//! Direct access to the values of a meta file, for readers that know which
//! structures and entries they want.

use super::Meta;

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

    /// What a pointer leads to: the bytes from there to the end of its block.
    pub fn target(&self, pointer: u64) -> Option<&[u8]> {
        let (id, offset) = self.unpack(pointer);
        self.block(id).filter(|_| pointer != 0)?.data.get(offset..)
    }
}
