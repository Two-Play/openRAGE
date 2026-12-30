//! Writing Red Dead Redemption 2's audio containers: new audio for sounds a container already has.
//!
//! The game stores nearly all sounds as Vorbis, which OpenRAGE cannot encode, but it has sounds in formats that can be
//! written too, and a new sound is stored like those: as plain PCM with the format chunk of the game's own PCM sounds
//! (`0x76`, codec 0), or, in the containers whose chunks are packed sound by sound (flag bit 1), as IMA ADPCM with the
//! older format chunk (`0xFA`), the only other kind the game has there.
//!
//! Everything else stays: the other sounds, unknown chunks, the order of the chunks in the file and how each is
//! aligned. Written again with its own samples, a PCM sound of the game gives its container byte for byte.

use super::write::{MAX_CHUNK_END, PEAK_WINDOW, data_chunk, peak, peak_chunk};
use super::*;

/// The flag of containers whose chunks are packed, sound by sound.
const PACKED: u16 = 2;

/// Most bytes between two chunks: they are aligned to at most 16.
const ALIGN: usize = 16;

/// Size of the format chunk of a sound without Vorbis headers.
const FORMAT_SIZE: usize = 32;

/// A chunk to write: its stream, its kind, its content and where it was.
struct ChunkOut {
    stream: usize,
    kind: u8,
    bytes: Vec<u8>,
    was: usize,
}

/// How a sound loops after getting new audio: the sample it loops back to (`u32::MAX`: it does not) and the lower
/// halves of that and of the loop's last sample, as the format chunks have them.
struct Loop {
    start: u32,
    ends: [u16; 2],
}

/// The loop of the old sound (its `start` and the lower halves in `ends`) in one of `count` samples; dropped when it
/// starts outside.
fn loop_in(old_count: u32, start: u32, ends: [u16; 2], count: u32) -> Loop {
    if start >= count {
        return Loop { start: u32::MAX, ends: [u16::MAX; 2] };
    }
    // The last sample, unless the old sound says otherwise and still can.
    let end = if old_count == count { ends[1] } else { (count - 1) as u16 };
    Loop { start, ends: [start as u16, end] }
}

fn first_peak(pcm: &Pcm) -> [u8; 2] {
    peak(&pcm.samples[..pcm.samples.len().min(PEAK_WINDOW)]).to_le_bytes()
}

/// The format chunk (`0x76`) of a PCM sound. Loop point and headroom are the old sound's.
pub(super) fn pcm_format(old: &[u8], pcm: &Pcm) -> Option<Vec<u8>> {
    let count = pcm.samples.len() as u32;
    let l = loop_in(old.u32_at(0)?, old.u32_at(4)?, [old.u16_at(22)?, old.u16_at(24)?], count);
    let mut f = Vec::with_capacity(FORMAT_SIZE);
    f.extend(count.to_le_bytes());
    f.extend(l.start.to_le_bytes());
    f.extend((pcm.sample_rate as u16).to_le_bytes());
    f.extend(old.u16_at(10)?.to_le_bytes());
    f.extend(count.to_le_bytes());
    f.extend([0; 6]);
    f.extend(l.ends.iter().flat_map(|e| e.to_le_bytes()));
    f.extend(first_peak(pcm));
    f.resize(FORMAT_SIZE, 0);
    Some(f)
}

/// The older format chunk (`0xFA`), from the one the sound had (`kind`). Most leave the ends of the loop zero.
fn older_format(kind: u8, old: &[u8], pcm: &Pcm, codec: Codec) -> Option<Vec<u8>> {
    let count = pcm.samples.len() as u32;
    let (ends, size) = match kind {
        CHUNK_FORMAT => ([old.u16_at(12)?, old.u16_at(14)?], old.len()),
        _ => ([0; 2], 24),
    };
    let mut l = loop_in(old.u32_at(0)?, old.u32_at(4)?, ends, count);
    if ends == [0; 2] {
        l.ends = ends;
    }
    let mut f = Vec::with_capacity(size);
    f.extend(count.to_le_bytes());
    f.extend(l.start.to_le_bytes());
    f.extend((pcm.sample_rate as u16).to_le_bytes());
    f.extend(old.u16_at(10)?.to_le_bytes());
    f.extend(l.ends.iter().flat_map(|e| e.to_le_bytes()));
    f.extend([0, 0, 0, if codec == Codec::Pcm16 { 0 } else { 4 }]);
    if size >= 24 {
        f.extend(first_peak(pcm));
    }
    f.resize(size, 0);
    Some(f)
}

impl Awc {
    /// Whether sounds of the container, one of Red Dead Redemption 2 or GTA VI, can be given new audio, or why not.
    pub fn writable_rdr2(&self) -> Result<(), WriteError> {
        if self.stream_format.is_some() {
            return Err(WriteError::Stream);
        }
        let gta6 = !matches!(chunk_table_start(&self.data, self.flags, self.streams.len()), Ok((_, false)));
        if gta6 {
            return Err(WriteError::UnknownTable);
        }
        if self.has_opus() {
            return self.writable_opus();
        }
        self.gaps_are_known()
    }

    /// Every byte belongs to the tables, a chunk or the zeros that align one: nothing unknown gets lost.
    fn gaps_are_known(&self) -> Result<(), WriteError> {
        let mut chunks: Vec<(usize, usize)> =
            self.streams.iter().flat_map(|(_, c)| c).map(|c| (c.offset, c.size)).collect();
        chunks.sort_unstable();
        let mut end = self.tables_end();
        if self.data.u32_at(12) != Some(end as u32) {
            return Err(WriteError::UnknownLayout);
        }
        for (offset, size) in chunks {
            let gap = self.data.get(end..offset).ok_or(WriteError::UnknownLayout)?;
            if gap.len() >= ALIGN || gap.iter().any(|&b| b != 0) {
                return Err(WriteError::UnknownLayout);
            }
            end = offset + size;
        }
        if end == self.data.len() { Ok(()) } else { Err(WriteError::UnknownLayout) }
    }

    /// Bytes of the header, the index table and the tables of streams and chunks.
    pub(super) fn tables_end(&self) -> usize {
        let chunks: usize = self.streams.iter().map(|(_, c)| c.len()).sum();
        self.words_start() + self.streams.len() * 4 + chunks * 8
    }

    /// Where the words of the streams start: after the header and the index table (flag bit 0).
    pub(super) fn words_start(&self) -> usize {
        16 + if self.flags & 1 != 0 { self.streams.len() * 2 } else { 0 }
    }

    /// How new audio for a sound is stored: like the plain sounds the game has in such containers.
    pub fn codec_for_rdr2(&self, id: u32) -> Codec {
        let old = self.sounds.iter().find(|s| s.id == id).map(|s| s.codec);
        match old {
            Some(codec @ (Codec::Pcm16 | Codec::Adpcm | Codec::Opus)) => codec,
            _ if self.flags & PACKED != 0 => Codec::Adpcm,
            _ => Codec::Pcm16,
        }
    }

    /// The container, one of Red Dead Redemption 2 or GTA VI, with new audio for sounds it has, as a file. A sound given the
    /// samples and rate it already has stays as it is.
    pub fn with_sounds_rdr2(&self, new: &[NewSound]) -> Result<Vec<u8>, WriteError> {
        self.writable_rdr2()?;
        let mut changed = Vec::with_capacity(new.len());
        for n in new {
            super::write::check_new_sound(n)?;
            let at = self.sounds.iter().position(|s| s.id == n.id).ok_or(WriteError::NoSound(n.id))?;
            let same = self.decode_sound(at).is_ok_and(|old| old == *n.pcm);
            if !same {
                changed.push(*n);
            }
        }
        if changed.is_empty() {
            return Ok(self.data.clone());
        }
        let file = if self.has_opus() { self.with_opus_sounds(&changed) } else { self.write_rdr2(&changed) }?;
        self.check_written(&file, &changed)?;
        Ok(file)
    }

    /// Writes every PCM sound anew from its own samples, for checking the writer: the result must be the container,
    /// but for peak values, some of which the game rounded differently. Gives the number of sounds, and whether the
    /// peaks are the same too.
    pub fn check_rewrite_rdr2(&self) -> Result<(usize, bool), WriteError> {
        self.writable_rdr2()?;
        let pcms: Vec<(u32, Pcm)> = (0..self.sounds.len())
            .filter(|&i| self.sounds[i].codec == Codec::Pcm16)
            .filter_map(|i| Some((self.sounds[i].id, self.decode_sound(i).ok()?)))
            .collect();
        let new: Vec<NewSound> = pcms.iter().map(|(id, pcm)| NewSound::new(*id, pcm)).collect();
        let written = self.write_rdr2(&new)?;
        let mut like_old = written.clone();
        for c in self.streams.iter().flat_map(|(_, c)| c) {
            let peaks = match c.kind {
                CHUNK_PEAK => c.offset..c.offset + c.size,
                CHUNK_FORMAT_RDR2 => c.offset + 26..c.offset + 28,
                CHUNK_FORMAT if c.size >= 22 => c.offset + 20..c.offset + 22,
                _ => continue,
            };
            for at in peaks.step_by(2) {
                if let (Some(a), Some(b)) = (self.data.u16_at(at), written.u16_at(at))
                    && a.abs_diff(b) <= 2
                {
                    like_old[at..at + 2].copy_from_slice(&a.to_le_bytes());
                }
            }
        }
        if like_old != self.data {
            return Err(WriteError::Damaged("written with its own samples, it differs".into()));
        }
        Ok((new.len(), written == self.data))
    }

    /// The chunks of all streams in the order of the file, those of the sounds in `new` with their audio.
    fn chunks_rdr2(&self, new: &[NewSound]) -> Result<Vec<ChunkOut>, WriteError> {
        let mut out = Vec::new();
        for (stream, (id, chunks)) in self.streams.iter().enumerate() {
            let sound = new.iter().find(|n| n.id == *id);
            // Some sounds have both format chunks; ADPCM has the older one only.
            let has_older = chunks.iter().any(|c| c.kind == CHUNK_FORMAT);
            for c in chunks {
                let old = &self.data[c.offset..c.offset + c.size];
                let (kind, bytes) = match sound {
                    None => (c.kind, old.to_vec()),
                    // These belong to the old, compressed data.
                    Some(_) if matches!(c.kind, CHUNK_SEEK_TABLE | CHUNK_VORBIS_HEADERS) => continue,
                    Some(n)
                        if c.kind == CHUNK_FORMAT_RDR2 && has_older && self.codec_for_rdr2(n.id) == Codec::Adpcm =>
                    {
                        continue;
                    }
                    Some(n) => self.replaced_rdr2(c.kind, old, n)?,
                };
                out.push(ChunkOut { stream, kind, bytes, was: c.offset });
            }
        }
        // (Empty chunks can share an offset: the sort keeps their order.)
        out.sort_by_key(|c| c.was);
        Ok(out)
    }

    /// One chunk of a sound with new audio, and its kind.
    fn replaced_rdr2(&self, kind: u8, old: &[u8], n: &NewSound) -> Result<(u8, Vec<u8>), WriteError> {
        let codec = self.codec_for_rdr2(n.id);
        let short = || WriteError::Damaged("a format chunk is too short".into());
        Ok(match kind {
            CHUNK_FORMAT_RDR2 if codec == Codec::Pcm16 => (kind, pcm_format(old, n.pcm).ok_or_else(short)?),
            CHUNK_FORMAT_RDR2 | CHUNK_FORMAT => {
                (CHUNK_FORMAT, older_format(kind, old, n.pcm, codec).ok_or_else(short)?)
            }
            CHUNK_PEAK => (kind, peak_chunk(&n.pcm.samples)),
            CHUNK_DATA => (kind, data_chunk(&n.pcm.samples, codec)),
            _ => (kind, old.to_vec()),
        })
    }

    fn write_rdr2(&self, new: &[NewSound]) -> Result<Vec<u8>, WriteError> {
        let chunks = self.chunks_rdr2(new)?;
        let start = self.words_start() + self.streams.len() * 4;
        let mut out = self.data[..16].to_vec();
        out.resize(start + chunks.len() * 8, 0);
        let end = out.len() as u32;
        out[12..16].copy_from_slice(&end.to_le_bytes());
        // Each chunk as far from a multiple of 16 as it was, which keeps every alignment the game may need.
        let mut words: Vec<Vec<(u8, u64)>> = vec![Vec::new(); self.streams.len()];
        for c in &chunks {
            let plain_data = c.kind == CHUNK_DATA && new.iter().any(|n| n.id == self.streams[c.stream].0);
            let moved = c.bytes.len() != self.old_size(c);
            let wanted = if plain_data && moved { 0 } else { c.was % ALIGN };
            out.resize(out.len() + (wanted + ALIGN - out.len() % ALIGN) % ALIGN, 0);
            let word = u64::from(c.kind) << 56 | (c.bytes.len() as u64) << 28 | out.len() as u64;
            words[c.stream].push((c.kind, word));
            out.extend_from_slice(&c.bytes);
            if out.len() > MAX_CHUNK_END {
                return Err(WriteError::TooLarge);
            }
        }
        self.write_words(&mut out, start, words);
        Ok(out)
    }

    /// The size the chunk had in this container.
    fn old_size(&self, c: &ChunkOut) -> usize {
        self.streams[c.stream].1.iter().find(|old| old.offset == c.was && old.size > 0).map_or(0, |old| old.size)
    }

    /// Fills in the index table and the words of the streams and their chunks (sorted by kind, as the game's are).
    pub(super) fn write_words(&self, out: &mut [u8], mut at: usize, mut words: Vec<Vec<(u8, u64)>>) {
        let mut first = 0;
        for (i, ((id, _), chunks)) in self.streams.iter().zip(&mut words).enumerate() {
            chunks.sort_by_key(|(kind, _)| *kind);
            if self.flags & 1 != 0 {
                out[16 + i * 2..18 + i * 2].copy_from_slice(&(first as u16).to_le_bytes());
            }
            let word = self.words_start() + i * 4;
            out[word..word + 4].copy_from_slice(&(id | (chunks.len() as u32) << 29).to_le_bytes());
            for (_, chunk) in chunks.iter() {
                out[at..at + 8].copy_from_slice(&chunk.to_le_bytes());
                at += 8;
            }
            first += chunks.len();
        }
    }

    /// Reads a written container again: the new sounds sound as they should and all the others are as they were.
    fn check_written(&self, file: &[u8], new: &[NewSound]) -> Result<(), WriteError> {
        let damaged = |what: String| WriteError::Damaged(what);
        let back = Awc::parse_rdr2(file.to_vec()).map_err(|e| damaged(format!("it does not read back: {e}")))?;
        back.writable_rdr2()?;
        let content = |awc: &Awc, i: usize| -> Vec<(u8, Vec<u8>)> {
            awc.streams[i].1.iter().map(|c| (c.kind, awc.data[c.offset..c.offset + c.size].to_vec())).collect()
        };
        for (i, (id, _)) in self.streams.iter().enumerate() {
            let same = match new.iter().find(|n| n.id == *id) {
                None => back.streams.get(i).map(|(id, _)| id) == Some(id) && content(self, i) == content(&back, i),
                Some(n) => back.has_sound(n, self.codec_for_rdr2(*id)),
            };
            if !same {
                return Err(damaged(format!("sound {id:08x} reads back differently")));
            }
        }
        Ok(())
    }

    /// Whether the sound of this id is `n`, stored with `codec`.
    fn has_sound(&self, n: &NewSound, codec: Codec) -> bool {
        let Some(i) = self.sounds.iter().position(|s| s.id == n.id && s.codec == codec) else { return false };
        self.decode_sound(i).is_ok_and(|pcm| {
            // ADPCM and Opus are not exact.
            let samples = pcm.samples.len() == n.pcm.samples.len();
            pcm.sample_rate == n.pcm.sample_rate && samples && (codec != Codec::Pcm16 || pcm == *n.pcm)
        })
    }
}
