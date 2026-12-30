//! The channels of sequence blocks as they are stored, for writing a block again without
//! touching the channels that do not change.

use rage_resource::{Resource, ResourceError};

use super::{BlockCtx, BlockHeader, Channel, Cursor, Layout, bad, bits, channel_count, packed_float, read_channel};

/// A channel with its parameters and frame bits as they are in the file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StoredChannel {
    pub(crate) track: usize,
    /// The low two bits of its item: the component. For the mark of a derived one in GTA V that is the derived
    /// component, and the three that are stored count without it; in Red Dead Redemption 2 it means something else.
    pub(crate) component: usize,
    pub(crate) kind: usize,
    pub(crate) params: Vec<u8>,
    /// Its bits in a frame.
    pub(crate) bits: u32,
    pub(crate) frames: Vec<u32>,
}

impl StoredChannel {
    /// The step and the smallest value of a quantized channel.
    pub(crate) fn steps(&self) -> Option<(f32, f32)> {
        match read_channel(self.kind as u16, &mut Cursor { data: &self.params, pos: 0 }, self.frames.len()) {
            Ok(Channel::QuantizeFloat { quantum, offset, .. }) => Some((quantum, offset)),
            _ => None,
        }
    }

    /// Its own value at each of so many frames; `None` for a channel that is not one float. (Those of a rotation can be
    /// a little longer or shorter than the rotation that is read from them, which has unit length.)
    pub(crate) fn values(&self, frames: usize) -> Option<Vec<f32>> {
        let channel = read_channel(self.kind as u16, &mut Cursor { data: &self.params, pos: 0 }, frames).ok()?;
        let stored = |value: &dyn Fn(u32) -> f32| self.frames.iter().map(|&raw| value(raw)).collect();
        Some(match channel {
            Channel::StaticFloat(v) => vec![v; frames],
            Channel::RawFloat { .. } => stored(&f32::from_bits),
            Channel::QuantizeFloat { quantum, offset, .. } => stored(&|raw| raw as f32 * quantum + offset),
            Channel::IndirectQuantizeFloat { table, .. } => {
                stored(&|raw| table.get(raw as usize).copied().unwrap_or(0.0))
            }
            Channel::LinearFloat(values) => values,
            _ => return None,
        })
    }
}

/// The values of a channel as whole numbers of steps.
pub(crate) struct Numbers {
    /// The size of a step, and the value of the number zero.
    pub(crate) quantum: f32,
    pub(crate) offset: f32,
    pub(crate) numbers: Vec<i64>,
}

impl StoredChannel {
    /// Its value at each of so many frames as a number of steps: of a quantized channel, one with a table, and one
    /// packed as in GTA VI.
    pub(crate) fn numbers(&self, frames: usize) -> Option<Numbers> {
        let word = |i: usize| self.params.get(i * 4..i * 4 + 4)?.first_chunk::<4>().map(|b| u32::from_le_bytes(*b));
        let (at, numbers) = match self.kind {
            4 => (1, self.frames.iter().map(|&n| i64::from(n)).collect()),
            5 => {
                let width = word(1)?.clamp(1, 32);
                let entry = |&i: &u32| {
                    let at = i as usize * width as usize;
                    let table = self.params.get(20..)?;
                    (at + width as usize <= table.len() * 8).then(|| i64::from(bits(table, at, width)))
                };
                (3, self.frames.iter().map(entry).collect::<Option<_>>()?)
            }
            10 => (2, packed_float(self.params.get(16..)?, frames, word(1)?).ok()?),
            _ => return None,
        };
        let (quantum, offset) = (f32::from_bits(word(at)?), f32::from_bits(word(at + 1)?));
        Some(Numbers { quantum, offset, numbers })
    }
}

/// The track and component of the channel item at `at`.
fn item(data: &[u8], at: usize) -> Result<(usize, usize), ResourceError> {
    let raw = data.get(at..at + 2).ok_or_else(|| bad("channel item outside the block"))?;
    let raw = usize::from(u16::from_le_bytes([raw[0], raw[1]]));
    Ok((raw >> 2, raw & 3))
}

/// The frame bits of a channel `width` wide, which start at `bit` of each frame.
fn frame_bits(header: &BlockHeader, data: &[u8], bit: usize, width: u32) -> Vec<u32> {
    let frame = |f: usize| bits(data, (header.frame_offset + header.frame_len * f) * 8 + bit, width);
    if width == 0 { Vec::new() } else { (0..header.frames).map(frame).collect() }
}

/// The channels of the block at `ptr`, in the order they are stored.
pub(crate) fn stored_channels(res: &Resource, ptr: u64, layout: Layout) -> Result<Vec<StoredChannel>, ResourceError> {
    let header = BlockHeader::read(res, ptr)?;
    let data = res.bytes(ptr + 0x20, header.data_len)?;
    let list = header.frame_offset + header.frame_len * header.frames;
    let ctx = BlockCtx { data, list, frames: header.frames, layout };
    let mut params = Cursor { data, pos: 0 };
    let (mut items, mut bit, mut out) = (list + layout.kinds() * 2, 0, Vec::new());
    for kind in 0..layout.kinds() {
        let count = channel_count(&ctx, kind)?;
        for i in 0..count {
            let (track, component) = item(data, items + i * 2)?;
            let start = params.pos;
            let width = read_channel(kind as u16, &mut params, header.frames)?.frame_bits();
            let own = data.get(start..params.pos).ok_or_else(|| bad("channel parameters truncated"))?.to_vec();
            let frames = frame_bits(&header, data, bit, width);
            out.push(StoredChannel { track, component, kind, params: own, bits: width, frames });
            bit += width as usize;
        }
        items += count.next_multiple_of(4) * 2;
    }
    Ok(out)
}
