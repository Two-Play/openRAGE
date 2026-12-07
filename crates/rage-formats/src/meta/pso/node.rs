//! Writing a structure of a PSO file as XML: its tag and its entries.

use super::*;

impl Pso {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn node(
        &self,
        w: &mut Writer,
        level: usize,
        block_id: usize,
        offset: usize,
        tag: Tag,
        struct_name: u32,
        depth: usize,
    ) {
        let Some((block, info, name)) = self.node_struct(w, level, block_id, struct_name, depth) else { return };
        // Some offsets are stored shifted by 8 bits.
        let offset = if offset >= block.length { offset >> 8 } else { offset };
        let tag_name = tag.text(&name);
        if let Some(t) = &tag_name {
            w.open(level, t);
        }
        self.node_entries(w, level + 1, &Place { block_id, block, offset, depth }, info);
        if let Some(t) = tag_name {
            w.close(level, if tag == Tag::Structure { &t } else { "Item" });
        }
    }

    /// The block and the structure info of a node, and the structure's name;
    /// `None` (with the error written) when they cannot be found or the
    /// output is full.
    fn node_struct(
        &self,
        w: &mut Writer,
        level: usize,
        block_id: usize,
        struct_name: u32,
        depth: usize,
    ) -> Option<(Block, &StructInfo, String)> {
        if w.full() {
            return None;
        }
        let Some(block) = self.block(block_id).copied() else {
            w.error(level, format!("block {block_id} not found"));
            return None;
        };
        if depth > 64 {
            w.error(level, "structures nested too deeply".into());
            return None;
        }
        let struct_name = if struct_name == 0 { block.name } else { struct_name };
        let name = names::field(struct_name);
        let Some(info) = self.structs.get(&struct_name) else {
            w.error(level, format!("structure info {name} not found"));
            return None;
        };
        Some((block, info, name))
    }

    /// The entries of the structure `info` at `offset` of a block, at `inner`.
    fn node_entries(&self, w: &mut Writer, inner: usize, place: &Place, info: &StructInfo) {
        let &Place { block_id, block, offset, depth } = place;
        for entry in &info.entries {
            if entry.name == ARRAYINFO {
                continue;
            }
            let ename = names::field(entry.name);
            let site = Site { level: inner, block_id, block, offset, depth };
            if let Err(e) = self.entry(w, &site, entry, info, &ename) {
                w.error(inner, format!("{ename}: {e}"));
            }
        }
    }
}

/// Where a structure lies: its block, the offset in it and how deep it is nested.
struct Place {
    block_id: usize,
    block: Block,
    offset: usize,
    depth: usize,
}
