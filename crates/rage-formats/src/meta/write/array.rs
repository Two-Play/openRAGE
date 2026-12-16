//! XML to arrays: of structures, pointers, numbers and arrays, and the arrays kept in the structure itself.

use roxmltree::Node;

use super::super::*;
use super::build::*;
use super::scalar::*;

/// Block of the pointers of an array, named after the data type as the game's files do.
const POINTERS: u32 = ty::STRUCTURE_POINTER as u32;

/// How many items the XML of an array holds.
fn item_count(items: Option<&ArrayItems>, node: Node<'_, '_>) -> usize {
    match items {
        Some(i) if i.columns.is_some() => tokens(&text(node)).len(),
        _ => element_children(node).count(),
    }
}

fn is_enum_item(kind: u8) -> bool {
    matches!(kind, ty::INT_ENUM | ty::INT_FLAGS1 | ty::INT_FLAGS2)
}

impl Builder<'_> {
    /// An array (16 bytes: pointer, count, capacity) and its items; nothing when it is empty.
    pub(super) fn array(&mut self, ctx: &Context, node: Node<'_, '_>) -> R<()> {
        let (item, inner) = split_infos(ctx.infos);
        let items = array_items(item.kind);
        let count =
            if is_enum_item(item.kind) { element_children(node).count() } else { item_count(items.as_ref(), node) };
        if count == 0 {
            return Ok(());
        }
        let count16 = u16::try_from(count).map_err(|_| format!("{count} items in an array (at most 65535)"))?;
        let first = self.array_items_of(&item, inner, items, node, ctx.depth)?;
        self.put_pointer(ctx.id, ctx.at, first)?;
        self.put(ctx.id, ctx.at + 8, &count16.to_le_bytes())?;
        self.put(ctx.id, ctx.at + 10, &count16.to_le_bytes())
    }

    /// Writes the items of an array by what they are; where the first one is.
    fn array_items_of(
        &mut self,
        item: &Entry,
        inner: &[Entry],
        items: Option<ArrayItems>,
        node: Node<'_, '_>,
        depth: usize,
    ) -> R<(usize, usize)> {
        match item.kind {
            ty::STRUCTURE => self.structure_items(item, node, depth),
            ty::STRUCTURE_POINTER => self.pointer_items(node, depth),
            ty::ARRAY => self.array_items(inner, node, depth),
            ty::ARRAY32 => Err(self.refuse(item.kind)),
            kind if is_enum_item(kind) => self.enum_items(item, node),
            kind => self.number_items(kind, items, node),
        }
    }

    fn structure_items(&mut self, item: &Entry, node: Node<'_, '_>, depth: usize) -> R<(usize, usize)> {
        let info = self.struct_info(item.key)?;
        let children: Vec<_> = element_children(node).collect();
        let items = self.alloc_items(item.key, children.len(), info.size, info.align)?;
        for (i, child) in children.into_iter().enumerate() {
            let (id, off) = items.at(i);
            self.structure(id, off, item.key, child, depth + 1).map_err(|e| format!("item {i}: {e}"))?;
        }
        Ok(items.at(0))
    }

    fn pointer_items(&mut self, node: Node<'_, '_>, depth: usize) -> R<(usize, usize)> {
        let children: Vec<_> = element_children(node).collect();
        let items = self.alloc_items(POINTERS, children.len(), 8, 8)?;
        for (i, child) in children.into_iter().enumerate() {
            let (id, off) = items.at(i);
            self.structure_pointer(id, off, child, depth).map_err(|e| format!("item {i}: {e}"))?;
        }
        Ok(items.at(0))
    }

    /// An array of arrays: each `Item` is an array of its own.
    fn array_items(&mut self, inner: &[Entry], node: Node<'_, '_>, depth: usize) -> R<(usize, usize)> {
        let children: Vec<_> = element_children(node).collect();
        let items = self.alloc_items(ty::ARRAY as u32, children.len(), 16, 8)?;
        for (i, child) in children.into_iter().enumerate() {
            let (id, off) = items.at(i);
            let ctx = Context { id, at: off, infos: inner, depth: depth + 1 };
            self.array(&ctx, child).map_err(|e| format!("item {i}: {e}"))?;
        }
        Ok(items.at(0))
    }

    fn enum_items(&mut self, item: &Entry, node: Node<'_, '_>) -> R<(usize, usize)> {
        let children: Vec<_> = element_children(node).collect();
        let items = self.alloc_items(u32::from(item.kind), children.len(), 4, 4)?;
        for (i, child) in children.into_iter().enumerate() {
            let (id, off) = items.at(i);
            let value = self.flags_value_or_enum(item, &text(child))?;
            self.put(id, off, &value.to_le_bytes())?;
        }
        Ok(items.at(0))
    }

    fn flags_value_or_enum(&self, item: &Entry, content: &str) -> R<i32> {
        if item.kind == ty::INT_ENUM { self.enum_value(item.key, content) } else { self.flags_value(item.key, content) }
    }

    /// An array of plain numbers, hashes or vectors.
    fn number_items(&mut self, kind: u8, items: Option<ArrayItems>, node: Node<'_, '_>) -> R<(usize, usize)> {
        let items = items.ok_or_else(|| format!("unexpected array item type {kind:#04x}"))?;
        let texts: Vec<String> = match items.columns {
            Some(_) => tokens(&text(node)).into_iter().map(str::to_owned).collect(),
            None => element_children(node).map(text).collect(),
        };
        let at = self.alloc_items(u32::from(kind), texts.len(), items.size, items.size.min(16))?;
        for (i, t) in texts.iter().enumerate() {
            let (id, off) = at.at(i);
            self.put(id, off, &item_bytes(kind, items.size, t)?)?;
        }
        Ok(at.at(0))
    }

    /// Arrays kept in the structure itself: bytes, characters, or a fixed array.
    pub(super) fn inline_array(&mut self, ctx: &Context, e: &Entry, node: Node<'_, '_>) -> R<()> {
        let len = e.key as usize;
        let bytes = match e.kind {
            ty::ARRAY_OF_CHARS => char_bytes(&text(node), len)?,
            ty::ARRAY_OF_BYTES => byte_items(ctx.infos.last().map_or(0, |i| i.kind), len, &text(node))?,
            _ => fixed_items(ctx.infos.last(), len, &text(node))?,
        };
        self.put(ctx.id, ctx.at, &bytes)
    }
}

fn char_bytes(content: &str, len: usize) -> R<Vec<u8>> {
    if content.len() > len {
        return Err(format!("\"{content}\" is longer than {len} bytes"));
    }
    let mut out = content.as_bytes().to_vec();
    out.resize(len, 0);
    Ok(out)
}

/// The items of an `ARRAY_OF_BYTES` entry: vectors, numbers, or bytes in hex.
fn byte_items(kind: u8, len: usize, content: &str) -> R<Vec<u8>> {
    let words = tokens(content);
    if let Some(n) = vector_len(kind) {
        let items = other_items(kind).ok_or("array item type unknown")?;
        let floats: Vec<f32> = words.iter().map(|t| float(t)).collect::<R<_>>()?;
        let rows: Vec<Vec<u8>> = floats.chunks(n).map(|row| float_bytes(row, items.size)).collect::<R<_>>()?;
        return fitting(rows.concat(), len * items.size);
    }
    match number_size(kind) {
        Some(size) => fitting(number_row(kind, size, &words)?, len * size),
        None => hex_bytes(content, len),
    }
}

/// The size of one number in an `ARRAY_OF_BYTES` entry; `None` for bytes in hex.
fn number_size(kind: u8) -> Option<usize> {
    match kind {
        ty::SBYTE | ty::UBYTE => Some(1),
        ty::SSHORT | ty::USHORT => Some(2),
        ty::SINT | ty::UINT | ty::FLOAT => Some(4),
        _ => None,
    }
}

fn number_row(kind: u8, size: usize, words: &[&str]) -> R<Vec<u8>> {
    let one = |t: &&str| if kind == ty::FLOAT { Ok(float(t)?.to_le_bytes().to_vec()) } else { int_of_size(t, size) };
    Ok(words.iter().map(one).collect::<R<Vec<_>>>()?.concat())
}

/// The bytes of an inline array, which must not reach the entries after it.
fn fitting(bytes: Vec<u8>, room: usize) -> R<Vec<u8>> {
    if bytes.len() > room {
        return Err(format!("{} bytes in an array of {room}", bytes.len()));
    }
    Ok(bytes)
}

fn hex_bytes(content: &str, len: usize) -> R<Vec<u8>> {
    let hex: String = content.split_whitespace().collect();
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) || !hex.len().is_multiple_of(2) {
        return Err(format!("\"{hex}\" is not hex"));
    }
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| format!("\"{hex}\" is not hex")))
        .collect::<R<_>>()?;
    if bytes.len() != len {
        return Err(format!("{len} bytes needed, {} given", bytes.len()));
    }
    Ok(bytes)
}

/// A fixed array: `len` items, then the count in use; without a plain number type, 32 bytes.
fn fixed_items(info: Option<&Entry>, len: usize, content: &str) -> R<Vec<u8>> {
    let Some(items) = info.and_then(|i| array_items(i.kind)).filter(|_| len > 0) else {
        return hex_bytes(content, 32);
    };
    let kind = info.map_or(0, |i| i.kind);
    let texts = tokens(content);
    if texts.len() > len {
        return Err(format!("{} items in an array of {len}", texts.len()));
    }
    let mut out = vec![0u8; len * items.size + 4];
    for (i, t) in texts.iter().enumerate() {
        out[i * items.size..(i + 1) * items.size].copy_from_slice(&item_bytes(kind, items.size, t)?);
    }
    out[len * items.size..].copy_from_slice(&(texts.len() as u32).to_le_bytes());
    Ok(out)
}
