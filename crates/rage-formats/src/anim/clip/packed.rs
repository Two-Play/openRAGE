//! GTA VI's packed channels: delta-coded values in eight interleaved lanes.

use rage_resource::ResourceError;

use super::{bad, bits};

/// Frames of a chunk of delta-coded values.
const CHUNK_FRAMES: usize = 64;
/// Lanes of a packed channel.
const LANES: usize = 8;

/// GTA VI's kind-10 channels, the values before quantum and offset. The
/// parameters are those of linear floats, but `count3` is the number of
/// 32-byte groups of packed deltas at the end (a word for each of eight
/// lanes). In front of them, LSB first: per chunk of 64 frames the bit its
/// deltas start at in the lanes (`count1` bits), per chunk its start value
/// (`count2` bits), then per eight frames of a chunk a unary number, the bits
/// of a delta there (zeros, then a one). Each lane has the deltas of every
/// eighth frame; they are zigzag numbers and change the increment to the next
/// frame, so the last one of a full chunk leads to the next chunk's start.
/// Streams that do not add up (offsets, chunk starts, length) are refused.
pub(super) fn packed_float(data: &[u8], frames: usize, counts: u32) -> Result<Vec<i64>, ResourceError> {
    let p = Packed::new(data, frames, counts)?;
    let mut s = Stream { pos: p.chunks * (p.c1 + p.c2), lane_bit: 0, reached: None, out: Vec::with_capacity(frames) };
    for chunk in 0..p.chunks {
        p.chunk(&mut s, chunk, frames)?;
    }
    if s.pos.div_ceil(32) * 4 != p.lanes_at || s.lane_bit.div_ceil(32) != p.groups {
        return Err(bad("packed channel of another length"));
    }
    Ok(s.out)
}

/// The layout of a packed channel's data.
struct Packed<'a> {
    data: &'a [u8],
    /// Bits of a chunk's lane offset and of its start value.
    c1: usize,
    c2: usize,
    /// Groups of lane words, and where they start.
    groups: usize,
    lanes_at: usize,
    chunks: usize,
}

/// Where reading a packed channel is.
struct Stream {
    /// The next width code.
    pos: usize,
    /// The next delta, in every lane.
    lane_bit: usize,
    /// The value a full chunk leads to: the next chunk's start.
    reached: Option<i64>,
    out: Vec<i64>,
}

impl Packed<'_> {
    fn new(data: &[u8], frames: usize, counts: u32) -> Result<Packed<'_>, ResourceError> {
        let [c1, c2, groups, _] = counts.to_le_bytes().map(usize::from);
        let chunks = frames.div_ceil(CHUNK_FRAMES).max(1);
        let lanes_at = data.len().checked_sub(groups * LANES * 4).ok_or_else(|| bad("packed channel cut off"))?;
        if c1 > 32 || c2 > 32 || (chunks * (c1 + c2)).div_ceil(8) > lanes_at {
            return Err(bad("impossible packed channel"));
        }
        Ok(Packed { data, c1, c2, groups, lanes_at, chunks })
    }

    /// The zigzag delta of `width` bits at bit `at` of a lane.
    fn delta(&self, lane: usize, at: usize, width: u32) -> i64 {
        let word = |i: usize| u64::from(bits(self.data, (self.lanes_at + (i * LANES + lane) * 4) * 8, 32));
        let both = word(at / 32) | word(at / 32 + 1) << 32;
        let z = (both >> (at % 32)) as i64 & ((1i64 << width) - 1);
        (z >> 1) ^ -(z & 1)
    }

    /// The unary width code at `pos`, which moves past it.
    fn width(&self, pos: &mut usize) -> Result<u32, ResourceError> {
        let mut width = 0;
        while bits(self.data, *pos, 1) == 0 {
            (width, *pos) = (width + 1, *pos + 1);
            if width > 32 || *pos >= self.lanes_at * 8 {
                return Err(bad("packed channel without its widths"));
            }
        }
        *pos += 1;
        Ok(width)
    }

    /// Reads the values of chunk `chunk`.
    fn chunk(&self, s: &mut Stream, chunk: usize, frames: usize) -> Result<(), ResourceError> {
        let start = i64::from(bits(self.data, self.chunks * self.c1 + chunk * self.c2, self.c2 as u32));
        if bits(self.data, chunk * self.c1, self.c1 as u32) as usize != s.lane_bit
            || s.reached.is_some_and(|v| v != start)
        {
            return Err(bad("packed channel whose chunks do not fit together"));
        }
        let n = (frames - chunk * CHUNK_FRAMES).min(CHUNK_FRAMES);
        let (mut value, mut step) = (start, 0i64);
        s.out.push(value);
        for group in 0..n.saturating_sub(1).div_ceil(LANES) {
            let width = self.width(&mut s.pos)?;
            for lane in 0..LANES {
                step += self.delta(lane, s.lane_bit, width);
                value += step;
                if group * LANES + lane + 1 < n {
                    s.out.push(value);
                }
            }
            s.lane_bit += width as usize;
        }
        s.reached = (n == CHUNK_FRAMES).then_some(value);
        Ok(())
    }
}
