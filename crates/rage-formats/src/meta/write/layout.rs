//! Blocks to resource: the schema of the template and the new data blocks laid out in one system segment.

use super::super::*;

/// The size of the block at root + 0x40, as the game's own files have it.
const SIGNATURE_LEN: usize = 0x50;
/// The root structure (`rage::Meta`) is 0x60 bytes in RDR2.
const ROOT_LEN: usize = 0x60;
/// The page map the root points to: 32 bytes, then 16 bytes that stay the same in every file.
const PAGES_LEN: usize = 48;
const ALIGN: usize = 16;
/// Where the virtual pages start in memory.
const BASE: u64 = Resource::ROOT;
/// Largest virtual size written as it is; larger files are padded to whole 64 KiB pages.
const SMALL: usize = 0x10000;
/// Pages that hold at most this much are counted as one.
const ONE_PAGE: usize = 0x30000;

/// An info (a structure's or an enum's) with the entries it points to, as the file had them.
#[derive(Debug, Clone)]
pub(super) struct Raw {
    pub(super) info: Vec<u8>,
    pub(super) entries: Vec<u8>,
}

/// The parts of a meta file that are not data: they are written back unchanged.
#[derive(Debug, Clone)]
pub(in crate::meta) struct Template {
    pub(super) root: Vec<u8>,
    pub(super) structs: Vec<Raw>,
    pub(super) enums: Vec<Raw>,
    pub(super) pages: Vec<u8>,
}

impl Template {
    /// What to keep of a RDR2 meta file; `None` for the other games' files.
    pub(in crate::meta) fn read(res: &Resource, counts: (usize, usize, usize)) -> Option<Template> {
        if res.version != VERSION_RDR2 || is_gta6(&res.system) {
            return None;
        }
        let root = Resource::ROOT;
        let structs = raw_infos(res, root + 0x28, STRUCT_INFO_SIZE, counts.0, struct_entries)?;
        let enums = raw_infos(res, root + 0x30, ENUM_INFO_SIZE, counts.1, enum_entries)?;
        let pages = res.bytes(res.u64(root + 8).ok()?, PAGES_LEN).ok()?.to_vec();
        Some(Template { root: res.bytes(root, ROOT_LEN).ok()?.to_vec(), structs, enums, pages })
    }
}

/// Where the entries of the info at an address are, and how many.
type EntriesOf = fn(&Resource, u64) -> Option<(u64, usize)>;

fn struct_entries(res: &Resource, at: u64) -> Option<(u64, usize)> {
    Some((res.u64(at + 0x10).ok()?, usize::from(res.u16(at + 0x1E).ok()?)))
}

fn enum_entries(res: &Resource, at: u64) -> Option<(u64, usize)> {
    Some((res.u64(at + 8).ok()?, res.u32(at + 0x10).ok()? as usize))
}

/// The `count` infos of `size` bytes in the list the root points to at `field`.
fn raw_infos(res: &Resource, field: u64, size: u64, count: usize, entries: EntriesOf) -> Option<Vec<Raw>> {
    let ptr = res.u64(field).ok()?;
    (0..count as u64).map(|i| raw_info(res, ptr + i * size, size, entries)).collect()
}

fn raw_info(res: &Resource, at: u64, size: u64, entries: EntriesOf) -> Option<Raw> {
    let (ptr, n) = entries(res, at)?;
    let entries = if n == 0 { Vec::new() } else { res.bytes(ptr, n * 16).ok()?.to_vec() };
    Some(Raw { info: res.bytes(at, size as usize).ok()?.to_vec(), entries })
}

impl Meta {
    /// Adds the structures and enums of `other` that this file does not have, so XML can use them:
    /// a file of one kind (a `.ytyp` for rooms and portals, say) can lend its structures to another's.
    pub fn add_schema_of(&mut self, other: &Meta) -> Result<(), MetaError> {
        let (Some(mine), Some(theirs)) = (self.template.as_mut(), other.template.as_ref()) else {
            return Err(MetaError::Invalid("only meta files read from Red Dead Redemption 2 can be combined".into()));
        };
        let name = |raw: &Raw| u32::from_le_bytes(raw.info[..4].try_into().unwrap_or_default());
        for raw in &theirs.structs {
            if !mine.structs.iter().any(|m| name(m) == name(raw)) {
                mine.structs.push(raw.clone());
                self.structs.extend(other.structs.get_key_value(&name(raw)).map(|(k, v)| (*k, v.clone())));
            }
        }
        for raw in &theirs.enums {
            if !mine.enums.iter().any(|m| name(m) == name(raw)) {
                mine.enums.push(raw.clone());
                self.enums.extend(other.enums.get_key_value(&name(raw)).map(|(k, v)| (*k, v.clone())));
            }
        }
        Ok(())
    }
}

/// The system segment being laid out.
struct Segment(Vec<u8>);

impl Segment {
    /// Reserves `len` zero bytes at the next 16-byte boundary.
    fn alloc(&mut self, len: usize) -> usize {
        let at = self.0.len().next_multiple_of(ALIGN);
        self.0.resize(at + len, 0);
        at
    }

    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.0[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn put_u64(&mut self, at: usize, v: u64) {
        self.put(at, &v.to_le_bytes());
    }

    /// Copies `bytes` to a place of its own; the address in memory.
    fn add(&mut self, bytes: &[u8]) -> u64 {
        let at = self.alloc(bytes.len());
        self.put(at, bytes);
        BASE + at as u64
    }

    /// Writes the infos of a list with their entries; the address of the list (0 when empty).
    fn infos(&mut self, list: &[Raw], entries_at: usize) -> u64 {
        if list.is_empty() {
            return 0;
        }
        let size = list[0].info.len();
        let start = self.alloc(size * list.len());
        for (i, raw) in list.iter().enumerate() {
            let ptr = if raw.entries.is_empty() { 0 } else { self.add(&raw.entries) };
            self.put(start + i * size, &raw.info);
            self.put_u64(start + i * size + entries_at, ptr);
        }
        BASE + start as u64
    }
}

/// The virtual size of a file with this much data, and the number of pages it is said to have.
pub(super) fn page_size(len: usize) -> (usize, u8) {
    if len <= SMALL {
        return (len.next_multiple_of(ALIGN), 1);
    }
    let padded = len.next_multiple_of(SMALL);
    (padded, padded.div_ceil(ONE_PAGE) as u8)
}

impl Meta {
    /// The file as a resource of Red Dead Redemption 2. Needs the structures of
    /// a file that was read ([`parse`]); a file that was not made by [`Meta::from_xml`] of one.
    pub fn to_resource(&self) -> Result<Resource, MetaError> {
        let t = self.template.as_ref().ok_or_else(|| {
            MetaError::Unsupported("only meta files read from Red Dead Redemption 2 can be written".into())
        })?;
        if self.blocks.is_empty() || self.blocks.len() > 0xFFF {
            return Err(MetaError::Invalid(format!("{} data blocks", self.blocks.len())));
        }
        let mut s = Segment(Vec::new());
        let root = s.alloc(ROOT_LEN);
        let pages = s.alloc(PAGES_LEN);
        s.put(pages, &t.pages);
        let structs = s.infos(&t.structs, 0x10);
        let enums = s.infos(&t.enums, 8);
        let blocks = self.block_infos(&mut s);
        self.put_root(&mut s, t, root, [structs, enums, blocks]);
        s.put_u64(root + 8, BASE + pages as u64);
        let (size, page_count) = page_size(s.0.len());
        s.0.resize(size, 0);
        s.0[pages + 8] = page_count;
        Ok(Resource { version: VERSION_RDR2, system: s.0, graphics: Vec::new() })
    }

    /// The root structure: the template's, with the block, the lists and their counts.
    fn put_root(&self, s: &mut Segment, t: &Template, root: usize, lists: [u64; 3]) {
        s.put(root, &t.root);
        s.put(root + 0x20, &(self.root_block as u32).to_le_bytes());
        for (at, ptr) in [0x28, 0x30, 0x38].into_iter().zip(lists) {
            s.put_u64(root + at, ptr);
        }
        // The game follows this pointer: it has to lead to a block (of zeros: no signature).
        let signature = s.add(&[0; SIGNATURE_LEN]);
        s.put_u64(root + 0x40, signature);
        for (at, n) in [(0x48, t.structs.len()), (0x4A, t.enums.len()), (0x4C, self.blocks.len())] {
            s.put(root + at, &(n as u16).to_le_bytes());
        }
    }

    /// The data blocks, each with its info (name, length, address); the address of the infos.
    fn block_infos(&self, s: &mut Segment) -> u64 {
        let infos = s.alloc(self.blocks.len() * BLOCK_INFO_SIZE as usize);
        for (i, block) in self.blocks.iter().enumerate() {
            let ptr = if block.data.is_empty() { 0 } else { s.add(&block.data) };
            let at = infos + i * BLOCK_INFO_SIZE as usize;
            s.put(at, &block.name.to_le_bytes());
            s.put(at + 4, &(block.data.len() as u32).to_le_bytes());
            s.put_u64(at + 8, ptr);
        }
        BASE + infos as u64
    }

    /// The file as a file of its own, with the `RSC8` header (magic, the version, the
    /// page flags). With `deflate` the pages are compressed, as the game's streaming
    /// folders have them; without, they are stored as they are (what an archive editor stores).
    pub fn to_rsc8(&self, deflate: bool) -> Result<Vec<u8>, MetaError> {
        let res = self.to_resource()?;
        let flags =
            res.system.len() as u64 | (u64::from(res.version >> 4) & 0xF) | (u64::from(res.version & 0xF) << 32);
        let info = if deflate { res.version } else { res.version | 0x1F << 8 };
        let mut out = Vec::with_capacity(16 + res.system.len());
        out.extend(0x3843_5352u32.to_le_bytes());
        out.extend(info.to_le_bytes());
        out.extend(flags.to_le_bytes());
        if !deflate {
            out.extend(&res.system);
            return Ok(out);
        }
        let mut z = flate2::write::DeflateEncoder::new(out, flate2::Compression::default());
        std::io::Write::write_all(&mut z, &res.system).map_err(|e| MetaError::Invalid(e.to_string()))?;
        z.finish().map_err(|e| MetaError::Invalid(e.to_string()))
    }
}
