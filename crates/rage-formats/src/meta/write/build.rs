//! XML to data blocks, using the structures of the file the XML came from.

use roxmltree::{Document, Node};

use super::super::*;
use super::scalar::*;

/// The block of the characters of strings; the game's files name it after the data type.
const CHARS: u32 = ty::SBYTE as u32;
/// Pointer offsets have 20 bits: a block is at most this long.
pub(super) const MAX_BLOCK: usize = 1 << 20;
const MAX_DEPTH: usize = 64;

pub(super) struct Builder<'a> {
    pub(super) meta: &'a Meta,
    pub(super) blocks: Vec<Block>,
    /// The block (index) new items of a name go to.
    open: HashMap<u32, usize>,
    struct_names: HashMap<String, u32>,
    /// A data type the writer does not know was met.
    unsupported: bool,
}

pub(super) fn element_children<'a, 'i>(node: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(Node::is_element)
}

pub(super) fn text(node: Node<'_, '_>) -> String {
    node.children().filter(Node::is_text).filter_map(|t| t.text()).collect()
}

fn attr<'a>(node: Node<'a, '_>, name: &str) -> R<&'a str> {
    node.attribute(name).ok_or_else(|| format!("<{}> has no {name}", node.tag_name().name()))
}

/// Where the items of an array are.
#[derive(Clone, Copy)]
pub(super) struct Items {
    id: usize,
    off: usize,
    size: usize,
    per: usize,
}

impl Items {
    /// The block (1-based) and offset of item `i`.
    pub(super) fn at(&self, i: usize) -> (usize, usize) {
        (self.id + i / self.per, self.off + (i % self.per) * self.size)
    }
}

impl<'a> Builder<'a> {
    fn new(meta: &'a Meta) -> Self {
        Builder {
            meta,
            blocks: Vec::new(),
            open: HashMap::new(),
            struct_names: meta.structs.keys().map(|h| (names::field(*h), *h)).collect(),
            unsupported: false,
        }
    }

    #[cfg(test)]
    pub(super) fn for_test(meta: &'a Meta) -> Self {
        Self::new(meta)
    }

    fn pack(&self, id: usize, off: usize) -> u64 {
        id as u64 | (off as u64) << self.meta.offset_shift
    }

    fn new_block(&mut self, name: u32, len: usize) -> R<usize> {
        if self.blocks.len() >= 0xFFF {
            return Err("more than 4095 data blocks".into());
        }
        self.blocks.push(Block { name, data: vec![0; len] });
        Ok(self.blocks.len())
    }

    /// Reserves `size` zero bytes in the open block of `name` (a new one when it would grow too long);
    /// returns (block, offset), the block 1-based.
    pub(super) fn alloc(&mut self, name: u32, size: usize, align: usize) -> R<(usize, usize)> {
        let found = self.open.get(&name).copied();
        let fits = |b: &Block| b.data.len().next_multiple_of(align.max(1)) + size <= MAX_BLOCK;
        let index = match found {
            Some(i) if fits(&self.blocks[i]) => i,
            _ => {
                let id = self.new_block(name, 0)?;
                self.open.insert(name, id - 1);
                id - 1
            }
        };
        let data = &mut self.blocks[index].data;
        let off = data.len().next_multiple_of(align.max(1));
        if off + size > MAX_BLOCK {
            return Err(format!("an item of {size} bytes does not fit a block"));
        }
        data.resize(off + size, 0);
        Ok((index + 1, off))
    }

    /// Reserves room for `count` items next to each other; very long arrays go in
    /// consecutive blocks, which is where a reader looks for the rest.
    pub(super) fn alloc_items(&mut self, name: u32, count: usize, size: usize, align: usize) -> R<Items> {
        if count.saturating_mul(size) <= MAX_BLOCK {
            let (id, off) = self.alloc(name, count * size, align)?;
            return Ok(Items { id, off, size, per: count.max(1) });
        }
        let per = MAX_BLOCK / size.max(1);
        if per == 0 {
            return Err(format!("an item of {size} bytes does not fit a block"));
        }
        let first = self.blocks.len() + 1;
        for start in (0..count).step_by(per) {
            self.new_block(name, (count - start).min(per) * size)?;
        }
        Ok(Items { id: first, off: 0, size, per })
    }

    pub(super) fn put(&mut self, id: usize, at: usize, bytes: &[u8]) -> R<()> {
        let data = &mut self.blocks[id - 1].data;
        let dst = data.get_mut(at..at + bytes.len()).ok_or_else(|| format!("write at {at:#x} beyond its block"))?;
        dst.copy_from_slice(bytes);
        Ok(())
    }

    pub(super) fn put_pointer(&mut self, id: usize, at: usize, target: (usize, usize)) -> R<()> {
        let ptr = self.pack(target.0, target.1);
        self.put(id, at, &ptr.to_le_bytes())
    }

    pub(super) fn struct_info(&self, hash: u32) -> R<&'a StructInfo> {
        self.meta.structs.get(&hash).ok_or_else(|| format!("structure info {} not found", names::field(hash)))
    }

    fn struct_named(&self, name: &str) -> R<u32> {
        self.struct_names.get(name).copied().ok_or_else(|| format!("unknown structure type \"{name}\""))
    }

    /// A structure of type `hash` at `off` of block `id`, its entries from the children of `node`.
    pub(super) fn structure(&mut self, id: usize, off: usize, hash: u32, node: Node<'_, '_>, depth: usize) -> R<()> {
        if depth > MAX_DEPTH {
            return Err("structures nested too deeply".into());
        }
        let info = self.struct_info(hash)?;
        let mut fields: Vec<(String, Node<'_, '_>)> =
            element_children(node).map(|c| (c.tag_name().name().to_owned(), c)).collect();
        if let Some((_, e)) = fields.iter().find(|(n, _)| n == "error") {
            return Err(format!("the XML holds an error from reading the original: {}", text(*e)));
        }
        let mut infos: Vec<Entry> = Vec::new();
        for entry in &info.entries {
            if entry.name == ARRAYINFO {
                infos.push(*entry);
                continue;
            }
            let name = names::field(entry.name);
            if let Some(i) = fields.iter().position(|(n, _)| *n == name) {
                let (_, child) = fields.remove(i);
                let ctx = Context { id, at: off + entry.offset, infos: &infos, depth };
                self.entry(&ctx, entry, child).map_err(|e| format!("{name}: {e}"))?;
            }
            infos.clear();
        }
        match fields.first() {
            Some((n, _)) => Err(format!("{} has no entry {n}", names::field(hash))),
            None => Ok(()),
        }
    }

    fn entry(&mut self, ctx: &Context, e: &Entry, node: Node<'_, '_>) -> R<()> {
        let &Context { id, at, depth, .. } = ctx;
        match e.kind {
            ty::ARRAY => self.array(ctx, node),
            ty::ARRAY_OF_BYTES | ty::ARRAY_OF_CHARS | ty::FIXED_ARRAY => self.inline_array(ctx, e, node),
            ty::CHAR_POINTER => self.string(id, at, &text(node)),
            ty::DATA_BLOCK_POINTER => self.data_block(id, at, &text(node)),
            ty::STRUCTURE => self.structure(id, at, e.key, node, depth + 1),
            ty::STRUCTURE_POINTER => self.structure_pointer(id, at, node, depth),
            kind if is_unsupported(kind) => Err(self.refuse(kind)),
            _ => self.scalar(id, at, e, node),
        }
    }

    pub(super) fn refuse(&mut self, kind: u8) -> String {
        self.unsupported = true;
        format!("data type {kind:#04x} cannot be written")
    }

    /// A string: its characters in the block of characters, then pointer, length and capacity.
    fn string(&mut self, id: usize, at: usize, text: &str) -> R<()> {
        if text.is_empty() {
            return Ok(());
        }
        let len = u16::try_from(text.len() + 1).map_err(|_| "a string longer than 65534 bytes".to_owned())?;
        let (cid, coff) = self.alloc(CHARS, text.len() + 1, 1)?;
        self.put(cid, coff, text.as_bytes())?;
        self.put_pointer(id, at, (cid, coff))?;
        self.put(id, at + 8, &(len - 1).to_le_bytes())?;
        self.put(id, at + 10, &len.to_le_bytes())
    }

    /// A block of bytes of its own (written as hex), which the entry points to.
    fn data_block(&mut self, id: usize, at: usize, content: &str) -> R<()> {
        let bytes: Vec<u8> = tokens(content)
            .into_iter()
            .map(|t| u8::from_str_radix(t, 16).map_err(|_| format!("\"{t}\" is not a byte in hex")))
            .collect::<R<_>>()?;
        if bytes.is_empty() {
            return Ok(());
        }
        let block = self.new_block(u32::from(ty::UBYTE), bytes.len())?;
        self.blocks[block - 1].data = bytes;
        self.put_pointer(id, at, (block, 0))
    }

    /// A pointer to a structure of the type the element names; nothing for an empty element.
    pub(super) fn structure_pointer(&mut self, id: usize, at: usize, node: Node<'_, '_>, depth: usize) -> R<()> {
        let Some(name) = node.attribute("type") else { return Ok(()) };
        let hash = self.struct_named(name)?;
        let info = self.struct_info(hash)?;
        let (nid, noff) = self.alloc(hash, info.size, info.align)?;
        self.put_pointer(id, at, (nid, noff))?;
        self.structure(nid, noff, hash, node, depth + 1)
    }

    /// Numbers, booleans, vectors, enums, flags, hashes and matrices.
    fn scalar(&mut self, id: usize, at: usize, e: &Entry, node: Node<'_, '_>) -> R<()> {
        let bytes = match (vector_len(e.kind), self.enum_bytes(e, &text(node))?) {
            (Some(n), _) => vector_bytes(node, n)?,
            (None, Some(bytes)) => bytes,
            (None, None) => plain_bytes(e.kind, node)?,
        };
        self.put(id, at, &bytes)
    }

    pub(super) fn enum_value(&self, key: u32, name: &str) -> R<i32> {
        let name = name.trim();
        let named = self.meta.enums.get(&key).and_then(|v| v.iter().find(|(n, _)| names::field(*n) == name));
        match named {
            Some((_, v)) => Ok(*v),
            None if name.is_empty() => Ok(0),
            None => int(name).map(|v| v as i32),
        }
    }

    /// The bytes of an enum or flags entry; `None` for other kinds.
    fn enum_bytes(&self, e: &Entry, content: &str) -> R<Option<Vec<u8>>> {
        let size = match e.kind {
            ty::INT_FLAGS1 if self.meta.offset_shift == 20 => 1,
            ty::INT_ENUM | ty::INT_FLAGS1 | ty::INT_FLAGS2 => 4,
            ty::SHORT_FLAGS => 2,
            _ => return Ok(None),
        };
        let value =
            if e.kind == ty::INT_ENUM { self.enum_value(e.key, content)? } else { self.flags_value(e.key, content)? };
        Ok(Some(value.to_le_bytes()[..size].to_vec()))
    }

    /// Flags written as the names of the bits that are set, or as a number.
    pub(super) fn flags_value(&self, key: u32, content: &str) -> R<i32> {
        let mut value = 0i32;
        for token in content.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            let bit = self.meta.enums.get(&key).and_then(|v| v.iter().find(|(n, _)| names::field(*n) == token));
            match bit {
                Some((_, b)) if (0..32).contains(b) => value |= 1 << b,
                _ => value |= int(token)? as i32,
            }
        }
        Ok(value)
    }
}

/// The data types that need more than an entry and its array infos (maps and tables).
fn is_unsupported(kind: u8) -> bool {
    matches!(kind, ty::MAP | ty::HASH_TABLE | ty::SLOT_MAP | ty::ARRAY32 | ty::STRING_POINTER)
}

/// The floats of a vector entry, from the `x`, `y`, `z` and `w` attributes.
fn vector_bytes(node: Node<'_, '_>, n: usize) -> R<Vec<u8>> {
    let v: Vec<f32> = ["x", "y", "z", "w"][..n].iter().map(|a| attr(node, a).and_then(float)).collect::<R<_>>()?;
    float_bytes(&v, n * 4)
}

/// Hashes, matrices and plain numbers.
fn plain_bytes(kind: u8, node: Node<'_, '_>) -> R<Vec<u8>> {
    Ok(match kind {
        ty::HASH | ty::HASH2 => names::parse_value(text(node).trim()).to_le_bytes().to_vec(),
        ty::HASH64 => hash64(&text(node))?.to_le_bytes().to_vec(),
        ty::MATRIX | ty::MATRIX34 => matrix_bytes(kind, &text(node))?,
        _ => number_bytes(kind, attr(node, "value")?)?
            .ok_or_else(|| format!("data type {kind:#04x} cannot be written"))?,
    })
}

fn matrix_bytes(kind: u8, content: &str) -> R<Vec<u8>> {
    let n = if kind == ty::MATRIX { 16 } else { 12 };
    let v: Vec<f32> = tokens(content).into_iter().map(float).collect::<R<_>>()?;
    if v.len() != n {
        return Err(format!("a matrix needs {n} numbers, not {}", v.len()));
    }
    float_bytes(&v, n * 4)
}

/// Where an entry is: its block, offset, the array infos before it and how deep it is nested.
pub(super) struct Context<'i> {
    pub(super) id: usize,
    pub(super) at: usize,
    pub(super) infos: &'i [Entry],
    pub(super) depth: usize,
}

impl Meta {
    /// Builds a file from XML as [`Meta::to_xml`] writes it, keeping this
    /// file's structures and enums: the way to write back an edited copy of this file.
    pub fn from_xml(&self, xml: &str) -> Result<Meta, MetaError> {
        let invalid = |m: String| MetaError::Invalid(m);
        if self.template.is_none() || self.gta6 {
            return Err(MetaError::Unsupported(
                "only meta files read from Red Dead Redemption 2 can be written".into(),
            ));
        }
        let doc = Document::parse(xml).map_err(|e| invalid(format!("the XML cannot be read: {e}")))?;
        let root = doc.root_element();
        let mut b = Builder::new(self);
        let tag = root.tag_name().name();
        let root_hash = b
            .struct_named(tag)
            .map_err(|_| invalid(format!("the root element <{tag}> is not a structure of the file")))?;
        let info = b.struct_info(root_hash).map_err(invalid)?;
        let (id, off) = b.alloc(root_hash, info.size, info.align).map_err(invalid)?;
        if let Err(e) = b.structure(id, off, root_hash, root, 0) {
            return Err(if b.unsupported { MetaError::Unsupported(e) } else { invalid(e) });
        }
        Ok(Meta { root_block: id, blocks: b.blocks, ..self.clone() })
    }
}
