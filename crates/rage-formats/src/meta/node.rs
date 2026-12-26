//! Writing a structure of a meta file as XML: its tag and its entries.

use super::*;

/// How a structure is tagged in the XML.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tag {
    None,
    Structure,
    Item,
    ItemAndType,
}

impl Tag {
    /// The opening tag of a structure named `name`; `None` for no tag.
    pub(super) fn text(self, name: &str) -> Option<String> {
        match self {
            Tag::None => None,
            Tag::Structure => Some(name.to_owned()),
            Tag::Item => Some("Item".to_owned()),
            Tag::ItemAndType => Some(format!("Item type=\"{name}\"")),
        }
    }
}

impl Meta {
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
        let tag_name = self.node_tag(tag, &name, depth);
        if let Some(t) = &tag_name {
            w.open(level, t);
        }
        self.node_entries(w, level + 1, &Place { block_id, block, offset, depth }, info);
        if let Some(t) = tag_name {
            w.close(level, if tag == Tag::Structure { t.split(' ').next().unwrap_or(&t) } else { "Item" });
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
    ) -> Option<(&Block, &StructInfo, String)> {
        if w.full() {
            return None;
        }
        let Some(block) = self.block(block_id) else {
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

    /// The opening tag of a node: the root structure carries the file's name.
    fn node_tag(&self, tag: Tag, name: &str, depth: usize) -> Option<String> {
        match tag {
            Tag::Structure if !self.name.is_empty() && depth == 0 => {
                Some(format!("{name} name=\"{}\"", xml::escape(&self.name)))
            }
            _ => tag.text(name),
        }
    }

    /// The entries of the structure `info` at `offset` of a block, at `inner`.
    fn node_entries(&self, w: &mut Writer, inner: usize, place: &Place, info: &StructInfo) {
        let &Place { block_id, block, offset, depth } = place;
        // The array infos right before the current entry.
        let mut infos: Vec<Entry> = Vec::new();
        for entry in &info.entries {
            if entry.name == ARRAYINFO {
                infos.push(*entry);
                continue;
            }
            let ename = names::field(entry.name);
            let site =
                Site { base: block.at, level: inner, block_id, data: &block.data, at: offset + entry.offset, depth };
            let ctx = EntryCtx { entry, array_infos: &infos, owner: info };
            if let Err(e) = self.entry(w, &site, &ctx, &ename) {
                w.error(inner, format!("{ename}: {e}"));
            }
            infos.clear();
        }
    }
}

/// Where a structure lies: its block, the offset in it and how deep it is nested.
struct Place<'a> {
    block_id: usize,
    block: &'a Block,
    offset: usize,
    depth: usize,
}
