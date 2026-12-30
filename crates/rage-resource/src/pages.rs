//! The pages of an RSC7 segment, and adding pages to one without moving
//! anything that is already there.
//!
//! A segment's flag word holds a base size (`0x200 << shift`, bits 0..3) and
//! how many pages of each of nine sizes it has (`base × 256` down to
//! `base × 1`); the pages follow each other in that order, largest first.
//! Pages can therefore be appended without changing any existing address, as
//! long as each new page is no larger than the segment's smallest page and
//! the per-size limits hold. Data that does not fit into existing memory (new
//! texture data, structures, lists) goes into such appended pages.

use crate::ResourceError;

/// Page size multipliers, largest first, with the flag bits holding each count.
const CLASSES: [(u64, u32, u32); 9] =
    [(256, 4, 1), (128, 5, 2), (64, 7, 4), (32, 11, 6), (16, 17, 7), (8, 24, 1), (4, 25, 1), (2, 26, 1), (1, 27, 1)];

/// Most pages a resource may have (system and graphics together).
pub const MAX_PAGES: u32 = 128;

/// The pages of one segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pages {
    pub shift: u32,
    /// Page counts per class, largest first (see [`CLASSES`]).
    pub counts: [u32; 9],
    /// The top four bits of the flag word (part of the resource version).
    pub version_bits: u32,
}

impl Pages {
    pub fn from_flags(flags: u32) -> Self {
        let mut counts = [0; 9];
        for (i, &(_, bit, width)) in CLASSES.iter().enumerate() {
            counts[i] = (flags >> bit) & ((1 << width) - 1);
        }
        Self { shift: flags & 0xF, counts, version_bits: flags & 0xF000_0000 }
    }

    pub fn flags(&self) -> u32 {
        let mut f = self.shift | self.version_bits;
        for (i, &(_, bit, _)) in CLASSES.iter().enumerate() {
            f |= self.counts[i] << bit;
        }
        f
    }

    fn base(&self) -> u64 {
        0x200 << self.shift
    }

    fn class_size(&self, class: usize) -> u64 {
        self.base() * CLASSES[class].0
    }

    fn class_max(class: usize) -> u32 {
        (1 << CLASSES[class].2) - 1
    }

    /// Total size in bytes.
    pub fn len(&self) -> u64 {
        (0..9).map(|c| self.class_size(c) * self.counts[c] as u64).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }

    /// Number of pages.
    pub fn count(&self) -> u32 {
        self.counts.iter().sum()
    }

    /// Index of the smallest class in use (pages after it must be no larger).
    fn smallest_class(&self) -> usize {
        (0..9).rev().find(|&c| self.counts[c] > 0).unwrap_or(0)
    }
}

/// The largest page that could still be appended to the segment described
/// by `flags` (0 if none), given the other segment's page count.
pub fn largest_new_page(flags: u32, other_pages: u32) -> u64 {
    let pages = Pages::from_flags(flags);
    if pages.count() + other_pages >= MAX_PAGES {
        return 0;
    }
    let lowest = if pages.is_empty() { 0 } else { pages.smallest_class() };
    (lowest..9).find(|&c| pages.counts[c] < Pages::class_max(c)).map_or(0, |c| pages.class_size(c))
}

/// Where appended blocks went.
#[derive(Debug, Clone)]
pub struct Appended {
    /// The segment's new flag word.
    pub flags: u32,
    /// Offset of each block from the start of the segment.
    pub offsets: Vec<u64>,
    /// The segment's new size.
    pub len: u64,
    /// Pages added.
    pub added: u32,
}

/// Places `blocks` (length, alignment) in new pages appended to the segment
/// described by `flags`. `other_pages` is the page count of the other
/// segment (both share [`MAX_PAGES`]). Fails when no allowed page is big
/// enough or the page limits are reached.
pub fn append(flags: u32, other_pages: u32, blocks: &[(u64, u64)]) -> Result<Appended, ResourceError> {
    let pages = Pages::from_flags(flags);
    if blocks.is_empty() {
        return Ok(Appended { flags, offsets: Vec::new(), len: pages.len(), added: 0 });
    }
    append_after(pages, None, other_pages, blocks)
}

/// Like [`append`], but where the segment's page sizes leave no room, its last pages (as few as possible) become
/// one larger page of at most `largest_page` bytes. Nothing moves, and nothing comes to lie across the end of a
/// page: the data of the old pages is in one new page.
pub fn append_merging(
    flags: u32,
    other_pages: u32,
    blocks: &[(u64, u64)],
    largest_page: u64,
) -> Result<Appended, ResourceError> {
    let full = match append(flags, other_pages, blocks) {
        Ok(done) => return Ok(done),
        Err(e) => e,
    };
    let old = Pages::from_flags(flags);
    let largest = blocks.iter().map(|b| b.0).max().unwrap_or(0);
    let mut kept = old;
    while !kept.is_empty() {
        kept.counts[kept.smallest_class()] -= 1;
        let tail = old.len() - kept.len();
        // The base size may only change when no page keeps its size.
        let last_shift = if kept.is_empty() { 0xF } else { old.shift };
        for shift in old.shift..=last_shift {
            let kept = Pages { shift, ..kept };
            let lowest = if kept.is_empty() { 0 } else { kept.smallest_class() };
            let sizes = tail.max(largest)..=largest_page;
            let fits = |&c: &usize| sizes.contains(&kept.class_size(c)) && kept.counts[c] < Pages::class_max(c);
            for class in (lowest..9).rev().filter(fits) {
                if let Ok(done) = append_after(kept, Some((class, tail)), other_pages, blocks) {
                    return Ok(done);
                }
            }
        }
    }
    Err(full)
}

/// Places blocks of which one lists every page of the resource, so its size depends on the result: `place` gets
/// the page count the list must have room for. `pages` is the count before and `other_pages` that of the other
/// segment. Gives the count the list was made for too, which can be more than there are pages: a larger list can
/// come to lie so that fewer pages are needed, and taking only an exact match would then never end.
pub fn append_listing(
    pages: u32,
    other_pages: u32,
    place: impl Fn(u32) -> Result<Appended, ResourceError>,
) -> Result<(Appended, u32), ResourceError> {
    let mut room = pages + other_pages + 1;
    loop {
        let placed = place(room)?;
        let total = Pages::from_flags(placed.flags).count() + other_pages;
        if total <= room {
            return Ok((placed, room));
        }
        room = total;
    }
}

/// Places `blocks` in pages behind `pages`; the first of them may be given with the bytes already in it.
fn append_after(
    mut pages: Pages,
    first: Option<(usize, u64)>,
    other_pages: u32,
    blocks: &[(u64, u64)],
) -> Result<Appended, ResourceError> {
    let start = pages.len();
    // Pages may only get smaller from here on.
    let mut lowest = if pages.is_empty() { 0 } else { pages.smallest_class() };
    // New pages: (class, bytes used).
    let mut new_pages: Vec<(usize, u64)> = Vec::new();
    if let Some((class, used)) = first {
        pages.counts[class] += 1;
        lowest = class;
        new_pages.push((class, used));
    }
    let mut placed = vec![(0usize, 0u64); blocks.len()];
    let mut order: Vec<usize> = (0..blocks.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(blocks[i].0));
    for i in order {
        let (len, align) = (blocks[i].0.max(1), blocks[i].1.max(1));
        let fits = new_pages.iter().position(|&(c, used)| used.next_multiple_of(align) + len <= pages.class_size(c));
        let page = match fits {
            Some(p) => p,
            None => {
                // The smallest allowed page that holds the block and has room left.
                let class = (lowest..9)
                    .rev()
                    .filter(|&c| pages.class_size(c) >= len)
                    .find(|&c| pages.counts[c] < Pages::class_max(c))
                    .ok_or_else(|| {
                        ResourceError::Format(format!(
                            "no room for {len} more bytes: the resource's pages are full or too small \
                             (its smallest page holds {} bytes)",
                            pages.class_size(lowest)
                        ))
                    })?;
                if pages.count() + other_pages >= MAX_PAGES {
                    return Err(ResourceError::Format(format!("the resource already has {MAX_PAGES} pages")));
                }
                pages.counts[class] += 1;
                lowest = class;
                new_pages.push((class, 0));
                new_pages.len() - 1
            }
        };
        let at = new_pages[page].1.next_multiple_of(align);
        new_pages[page].1 = at + len;
        placed[i] = (page, at);
    }
    let mut page_start = Vec::with_capacity(new_pages.len());
    let mut offset = start;
    for &(class, _) in &new_pages {
        page_start.push(offset);
        offset += pages.class_size(class);
    }
    let offsets = placed.iter().map(|&(p, at)| page_start[p] + at).collect();
    Ok(Appended { flags: pages.flags(), offsets, len: offset, added: new_pages.len() as u32 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_size_from_flags;

    /// No limit for the size of a joined page.
    const ANY: u64 = u64::MAX;

    #[test]
    fn flags_round_trip_and_sizes_match() {
        for flags in [0x0000_0010u32, 0x6002_8114, 0x7F00_0091, 0x1000_0002] {
            let p = Pages::from_flags(flags);
            assert_eq!(p.flags(), flags);
            assert_eq!(p.len(), page_size_from_flags(flags) as u64);
        }
    }

    #[test]
    fn an_empty_segment_has_no_pages() {
        let p = Pages::from_flags(0);
        assert!(p.is_empty());
        assert_eq!(p.count(), 0);
        assert_eq!(p.len(), 0);
    }

    #[test]
    fn counts_come_from_the_flag_bit_fields() {
        let p = Pages::from_flags(
            1 | 1 << 4 | 3 << 5 | 9 << 7 | 33 << 11 | 100 << 17 | 1 << 24 | 1 << 25 | 1 << 26 | 1 << 27,
        );
        assert_eq!(p.shift, 1);
        assert_eq!(p.counts, [1, 3, 9, 33, 100, 1, 1, 1, 1]);
        assert_eq!(p.count(), 150);
        assert!(!p.is_empty());
    }

    #[test]
    fn the_version_bits_are_kept() {
        let p = Pages::from_flags(0xA000_0000 | 1 << 27);
        assert_eq!(p.version_bits, 0xA000_0000);
        assert_eq!(p.flags(), 0xA000_0000 | 1 << 27);
    }

    #[test]
    fn the_largest_new_page_follows_the_smallest_page_in_use() {
        // Only a page of the biggest class (x256, base 0x200): another may be added only if the class has room.
        let one_big = 1 << 4;
        assert_eq!(largest_new_page(one_big, 0), 0x200 * 128);
        // Smallest class in use is x1: nothing but x1 pages may follow, and it is full (max 1).
        assert_eq!(largest_new_page(1 << 27, 0), 0);
        // x16 pages in use (7 bits, max 127): room for another x16.
        assert_eq!(largest_new_page(1 << 17, 0), 0x200 * 16);
    }

    #[test]
    fn the_largest_new_page_of_an_empty_segment_is_the_biggest_class() {
        assert_eq!(largest_new_page(0, 0), 0x200 * 256);
        assert_eq!(largest_new_page(2, 0), (0x200 << 2) * 256);
    }

    #[test]
    fn no_page_can_be_added_at_the_page_limit() {
        assert_eq!(largest_new_page(1 << 4, MAX_PAGES - 1), 0);
        assert_eq!(largest_new_page(1 << 4, MAX_PAGES - 2), 0x200 * 128);
    }

    #[test]
    fn appending_nothing_changes_nothing() {
        let a = append(1 << 4, 0, &[]).unwrap();
        assert_eq!(a.flags, 1 << 4);
        assert!(a.offsets.is_empty());
        assert_eq!(a.len, 0x200 * 256);
        assert_eq!(a.added, 0);
    }

    #[test]
    fn small_blocks_share_one_new_page() {
        let a = append(1 << 4, 0, &[(100, 16), (100, 16)]).unwrap();
        assert_eq!(a.added, 1);
        let start = 0x200 * 256;
        assert!(a.offsets.iter().all(|&o| o >= start));
        let mut sorted = a.offsets.clone();
        sorted.sort();
        assert!(sorted[1] - sorted[0] >= 100);
        assert_eq!(sorted[1] % 16, 0);
    }

    #[test]
    fn a_block_larger_than_every_allowed_page_is_an_error() {
        let err = append(1 << 27, 0, &[(0x1000, 16)]).unwrap_err();
        assert!(err.to_string().contains("no room for 4096 more bytes"), "{err}");
    }

    #[test]
    fn the_last_pages_become_one_where_no_page_could_be_added() {
        // Pages of 0x800 (x4), 0x400 (x2) and 0x200 (x1) bytes, each class full.
        let flags = 1 << 25 | 1 << 26 | 1 << 27;
        assert!(append(flags, 0, &[(0x300, 16)]).is_err());
        let a = append_merging(flags, 0, &[(0x300, 16)], ANY).unwrap();
        // All three pages, of 0xE00 bytes, are in one of the next size (x8); the block gets one of 0x400.
        assert_eq!((a.flags, a.len), (1 << 24 | 1 << 26, 0x1400));
        assert!(a.offsets[0] >= 0xE00);
        // Where there is room it is the same as `append`.
        assert_eq!(
            append_merging(1 << 4, 0, &[(100, 16)], ANY).unwrap().flags,
            append(1 << 4, 0, &[(100, 16)]).unwrap().flags
        );
        // The first pages keep their size while only the last ones are joined.
        let a = append_merging(1 << 17 | 1 << 27, 0, &[(0x300, 16)], ANY).unwrap();
        assert_eq!((a.offsets[0] - 0x2000) % 16, 0);
        assert_eq!(Pages::from_flags(a.flags).counts[4], 1);
        assert!(a.offsets[0] >= 0x2200);
    }

    #[test]
    fn a_joined_page_keeps_to_the_largest_size_allowed() {
        let block = [(0x3000, 16)];
        let a = append_merging(1 << 27, 0, &block, 0x4000).unwrap();
        let pages = Pages::from_flags(a.flags);
        assert!((0..9).all(|c| pages.counts[c] == 0 || pages.class_size(c) <= 0x4000));
        let err = append_merging(1 << 27, 0, &block, 0x2000).unwrap_err();
        assert!(err.to_string().contains("no room for"), "{err}");
    }

    #[test]
    fn a_much_larger_block_gets_a_larger_base_size() {
        let a = append_merging(1 << 27, 0, &[(0x200 * 1000, 16)], ANY).unwrap();
        assert!(Pages::from_flags(a.flags).shift > 0);
        assert!(a.offsets[0] >= 0x200 && a.offsets[0] + 0x200 * 1000 <= a.len);
    }

    #[test]
    fn a_page_list_that_saves_a_page_by_growing_ends() {
        // Room for 4 pages takes 5, room for 5 takes 4: there is no exact match.
        let pages = |n: u32| Appended { flags: n << 17, offsets: Vec::new(), len: 0, added: 0 };
        let (placed, room) = append_listing(2, 1, |room| Ok(pages(if room == 4 { 4 } else { 3 }))).unwrap();
        assert_eq!((Pages::from_flags(placed.flags).count(), room), (3, 5));
        // An exact match and an error come back as they are.
        assert_eq!(append_listing(2, 1, |_| Ok(pages(3))).unwrap().1, 4);
        assert!(append_listing(2, 1, |_| append(0, MAX_PAGES, &[(16, 16)])).is_err());
    }

    #[test]
    fn appending_at_the_page_limit_is_an_error() {
        let err = append(0, MAX_PAGES, &[(16, 16)]).unwrap_err();
        assert!(err.to_string().contains("already has 128 pages"), "{err}");
    }

    #[test]
    fn a_block_too_big_for_the_next_class_goes_into_the_smallest_class_that_holds_it() {
        let a = append(1 << 4, 0, &[(0x200 * 100, 1)]).unwrap();
        let p = Pages::from_flags(a.flags);
        assert_eq!(p.counts[0], 1);
        assert_eq!(p.counts[1], 1);
        assert_eq!(a.offsets[0], 0x200 * 256);
        assert_eq!(a.len, 0x200 * 256 + 0x200 * 128);
    }

    #[test]
    fn appends_smaller_pages_only() {
        // One page of base × 256 (base 0x2000): 2 MiB.
        let flags = 0x0000_0010 | 4;
        let a = append(flags, 1, &[(0x30000, 256), (0x100, 16), (0x8_0000, 256)]).unwrap();
        let p = Pages::from_flags(a.flags);
        assert_eq!(p.counts[0], 1, "existing page kept");
        assert_eq!(a.len, p.len());
        assert_eq!(page_size_from_flags(a.flags) as u64, a.len);
        // All new blocks after the old 2 MiB, in non-overlapping places.
        assert!(a.offsets.iter().all(|&o| o >= 0x20_0000));
        assert_eq!(a.offsets[1] % 16, 0);
        assert_eq!(a.offsets[0] % 256, 0);
        // Pages never grow after a smaller one.
        let sizes: Vec<u64> = (0..9).flat_map(|c| std::iter::repeat_n(p.class_size(c), p.counts[c] as usize)).collect();
        assert!(sizes.windows(2).all(|w| w[0] >= w[1]));
        // Too big for anything allowed after the last page.
        let small = 0x0800_0000 | 4; // one page of base × 1
        assert!(append(small, 1, &[(0x4000, 16)]).is_err());
    }
}
