//! Writing GTA VI's audio containers: new audio, as Opus like the game's own, for single sounds they have.
//!
//! The chunks of the sounds lie one sound after the other. Within a sound they are packed, but for its facial
//! animation (at a multiple of 16 bytes from the sound's first chunk) and its markers (of 4). A container that is not
//! laid out like this is refused, and so are those with the two more tables: the first has a number for every sound
//! whose meaning is not known, and it may have to fit the audio.
//!
//! What goes with the audio is made anew: the format chunk, the peaks, the seek table (the first sample of every
//! 2048-byte unit, then that of the last packet) and the loudness curve ([`CHUNK_LOUDNESS`]). Facial animation and
//! markers stay as they are.

use super::write::{MAX_CHUNK_END, peak_chunk};
use super::write_rdr2::pcm_format;
use super::*;

/// GTA VI: how loud a sound is, every tenth of a second. Pairs of a sample (u32) and a loudness in decibels (f32) as
/// ITU-R BS.1770 measures it, over 0.4 seconds from there. It is that of the recording, before the studio levelled
/// its volume, so it is lower than the loudness of the stored sound.
pub const CHUNK_LOUDNESS: u8 = 0xB2;

/// Bytes of a unit of Opus packets.
const UNIT: usize = 2048;

/// Samples of an Opus packet (20 ms).
const PACKET_SAMPLES: usize = 960;

/// Bytes of an Opus packet: 64 kbit/s, the rate of the game's mono sounds.
const PACKET_BYTES: usize = 160;

/// Packets in a full unit, each with its length in front.
const UNIT_PACKETS: usize = UNIT / (PACKET_BYTES + 2);

const LOUDNESS_WINDOW: usize = 19_200;
const LOUDNESS_STEP: usize = 4_800;

/// Below this (in decibels) a loudness says little about how far the recording was levelled.
const QUIET: f64 = -60.0;

/// Packets of a sound: the game's have two more than the samples fill, for the encoder's lookahead.
fn packet_count(samples: usize) -> usize {
    samples.div_ceil(PACKET_SAMPLES) + 2
}

/// The samples (mono, 48 kHz) as Opus in units, as the game has them.
pub(super) fn encode_opus(samples: &[i16]) -> Result<Vec<u8>, String> {
    use opus_rs::{Application, Bandwidth, OpusEncoder};
    let mut encoder = OpusEncoder::new(OPUS_RATE as i32, 1, Application::RestrictedLowDelay)?;
    encoder.bitrate_bps = (PACKET_BYTES * 8 * OPUS_RATE as usize / PACKET_SAMPLES) as i32;
    encoder.use_cbr = true;
    encoder.complexity = 10;
    encoder.set_bandwidth(Bandwidth::Fullband);
    // The decoder leaves out the first samples, so that many silent ones go in front beyond what the encoder adds.
    let lead = OPUS_PRE_SKIP - encoder.lookahead();
    let mut padded = vec![0; lead];
    padded.extend_from_slice(samples);
    padded.resize(packet_count(samples.len()) * PACKET_SAMPLES, 0);

    let mut out = Vec::new();
    let mut packet = [0; PACKET_BYTES];
    for unit in padded.chunks(UNIT_PACKETS * PACKET_SAMPLES) {
        for frame in unit.as_chunks::<PACKET_SAMPLES>().0 {
            if encoder.encode_i16(frame, PACKET_SAMPLES, &mut packet)? != PACKET_BYTES {
                return Err("the Opus encoder gave a packet of another size".into());
            }
            out.extend((PACKET_BYTES as u16).to_le_bytes());
            out.extend(packet);
        }
        out.resize(out.len().next_multiple_of(UNIT), 0);
    }
    Ok(out)
}

/// The seek table of a sound that [`encode_opus`] wrote.
pub(super) fn seek_table(samples: usize) -> Vec<u8> {
    let packets = packet_count(samples);
    let firsts = (0..packets).step_by(UNIT_PACKETS).chain([packets - 1]);
    firsts.flat_map(|packet| ((packet * PACKET_SAMPLES) as u32).to_le_bytes()).collect()
}

/// A second-order filter (feed-forward and feedback coefficients).
fn filter(samples: &mut [f64], b: [f64; 3], a: [f64; 2]) {
    let (mut s1, mut s2) = (0.0, 0.0);
    for x in samples {
        let y = b[0] * *x + s1;
        s1 = b[1] * *x - a[0] * y + s2;
        s2 = b[2] * *x - a[1] * y;
        *x = y;
    }
}

/// The loudness of the samples (mono, 48 kHz) in every window, by ITU-R BS.1770 (whose coefficients these are).
pub(super) fn loudness(samples: &[i16]) -> Vec<f64> {
    let mut s: Vec<f64> = samples.iter().map(|&s| f64::from(s) / 32768.0).collect();
    let head = [1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85];
    filter(&mut s, head, [-1.690_659_293_182_41, 0.732_480_774_215_85]);
    filter(&mut s, [1.0, -2.0, 1.0], [-1.990_047_454_833_98, 0.990_072_250_366_21]);
    let windows = samples.len().saturating_sub(LOUDNESS_WINDOW) / LOUDNESS_STEP + 1;
    (0..windows)
        .map(|w| {
            let window = s.iter().skip(w * LOUDNESS_STEP).take(LOUDNESS_WINDOW);
            -0.691 + 10.0 * (window.map(|x| x * x).sum::<f64>() / LOUDNESS_WINDOW as f64).log10()
        })
        .collect()
}

/// The loudness curve for new audio: its own loudness, as much lower as the old curve is than the old audio.
pub(super) fn loudness_chunk(old_curve: &[u8], old: &[i16], new: &[i16]) -> Vec<u8> {
    let stored = old_curve.as_chunks::<8>().0.iter().map(|e| f64::from(f32::from_le_bytes([e[4], e[5], e[6], e[7]])));
    let levelled: Vec<f64> =
        stored.zip(loudness(old)).filter(|(a, b)| *a > QUIET && *b > QUIET).map(|(a, b)| a - b).collect();
    let by = if levelled.is_empty() { 0.0 } else { levelled.iter().sum::<f64>() / levelled.len() as f64 };
    let values = loudness(new).into_iter().map(|l| ((l + by) as f32).max(f32::MIN));
    let entry = |(i, l): (usize, f32)| [((i * LOUDNESS_STEP) as u32).to_le_bytes(), l.to_le_bytes()].concat();
    values.enumerate().flat_map(entry).collect()
}

/// What a chunk's distance from the sound's first chunk is a multiple of.
fn align(kind: u8) -> usize {
    match kind {
        CHUNK_ANIMATION => 16,
        CHUNK_MARKERS => 4,
        _ => 1,
    }
}

impl Awc {
    /// Whether sounds of the container are Opus, as GTA VI has them.
    pub(super) fn has_opus(&self) -> bool {
        self.sounds.iter().any(|s| s.codec == Codec::Opus)
    }

    /// Whether single sounds of the container can be given new audio, or why not.
    pub(super) fn writable_opus(&self) -> Result<(), WriteError> {
        if self.sounds.iter().any(|s| s.codec != Codec::Opus || s.channels != 1) {
            return Err(WriteError::UnknownLayout);
        }
        if self.write_opus(&[])? == self.data { Ok(()) } else { Err(WriteError::UnknownLayout) }
    }

    /// The container with other chunks for the sounds `new` has (by stream), everything else as it is.
    fn write_opus(&self, new: &[(usize, Vec<ChunkOf>)]) -> Result<Vec<u8>, WriteError> {
        let mut out = self.data.get(..self.tables_end()).ok_or(WriteError::UnknownLayout)?.to_vec();
        let mut words = Vec::with_capacity(self.streams.len());
        for stream in 0..self.streams.len() {
            let kept;
            let chunks = match new.iter().find(|(s, _)| *s == stream) {
                Some((_, chunks)) => chunks,
                None => {
                    kept = self.chunks_in_order(stream);
                    &kept
                }
            };
            words.push(append(&mut out, chunks));
            if out.len() > MAX_CHUNK_END {
                return Err(WriteError::TooLarge);
            }
        }
        self.write_words(&mut out, self.words_start() + self.streams.len() * 4, words);
        Ok(out)
    }

    /// The chunks of a stream in the order of the file.
    fn chunks_in_order(&self, stream: usize) -> Vec<ChunkOf> {
        let mut chunks: Vec<&Chunk> = self.streams[stream].1.iter().collect();
        chunks.sort_by_key(|c| c.offset);
        chunks.iter().map(|c| (c.kind, self.data[c.offset..c.offset + c.size].to_vec())).collect()
    }

    /// The chunks of a sound given the audio of `n`.
    fn opus_chunks(&self, stream: usize, n: &NewSound) -> Result<Vec<ChunkOf>, WriteError> {
        let mut chunks = self.chunks_in_order(stream);
        for (kind, bytes) in &mut chunks {
            self.renew(*kind, bytes, n)?;
        }
        Ok(chunks)
    }

    /// Makes a chunk that goes with the audio anew.
    fn renew(&self, kind: u8, bytes: &mut Vec<u8>, n: &NewSound) -> Result<(), WriteError> {
        let samples = &n.pcm.samples;
        match kind {
            CHUNK_DATA => *bytes = encode_opus(samples).map_err(WriteError::Damaged)?,
            CHUNK_PEAK => *bytes = peak_chunk(samples),
            CHUNK_SEEK_TABLE => *bytes = seek_table(samples.len()),
            CHUNK_FORMAT_RDR2 => {
                *bytes = pcm_format(bytes, n.pcm).ok_or(WriteError::UnknownLayout)?;
                (bytes[28], bytes[29]) = (OPUS_CODEC, 1);
            }
            CHUNK_LOUDNESS => {
                let old = self.sounds.iter().position(|s| s.id == n.id).ok_or(WriteError::NoSound(n.id))?;
                let old = self.decode_sound(old).map_err(|e| WriteError::Damaged(e.to_string()))?;
                *bytes = loudness_chunk(bytes, &old.samples, samples);
            }
            CHUNK_ANIMATION | CHUNK_MARKERS => {}
            _ => return Err(WriteError::UnknownLayout),
        }
        Ok(())
    }

    /// The container with new audio for the sounds in `new`.
    pub(super) fn with_opus_sounds(&self, new: &[NewSound]) -> Result<Vec<u8>, WriteError> {
        let mut changed = Vec::with_capacity(new.len());
        for n in new {
            if n.pcm.sample_rate != OPUS_RATE {
                return Err(WriteError::NotOpusRate { id: n.id, rate: n.pcm.sample_rate });
            }
            let stream = self.streams.iter().position(|(id, _)| *id == n.id).ok_or(WriteError::NoSound(n.id))?;
            changed.push((stream, self.opus_chunks(stream, n)?));
        }
        self.write_opus(&changed)
    }
}

/// The codec of Opus sounds in a format chunk.
const OPUS_CODEC: u8 = 11;

/// A chunk's kind and content.
type ChunkOf = (u8, Vec<u8>);

/// Puts the chunks of a sound at the end of the file; gives their words for the chunk table.
pub(super) fn append(out: &mut Vec<u8>, chunks: &[ChunkOf]) -> Vec<(u8, u64)> {
    let start = out.len();
    let mut words = Vec::with_capacity(chunks.len());
    for (kind, bytes) in chunks {
        out.resize(start + (out.len() - start).next_multiple_of(align(*kind)), 0);
        words.push((*kind, u64::from(*kind) << 56 | (bytes.len() as u64) << 28 | out.len() as u64));
        out.extend_from_slice(bytes);
    }
    words
}
