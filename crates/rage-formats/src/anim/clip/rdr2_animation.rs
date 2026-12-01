//! Red Dead Redemption 2's animations.

use rage_resource::{Resource, ResourceError};

use super::{Animation, Block, BoneTrack, Layout, bad, read_block};

/// A Red Dead Redemption 2 animation (`crAnimation` in clip dictionaries
/// of version 58): the same sequence blocks as GTA V's, in a larger header.
pub(super) fn read_animation_rdr2(res: &Resource, ptr: u64) -> Result<Animation, ResourceError> {
    let frames = res.u16(ptr + 0x24)? as usize;
    let frames_per_block = res.u16(ptr + 0x26)? as usize;
    let duration = f32::from_bits(res.u32(ptr + 0x28)?);
    let ((seq_ptr, seq_count), (track_ptr, track_count)) = read_lists(res, ptr)?;
    let tracks = read_tracks(res, track_ptr, track_count)?;
    let blocks = read_blocks(res, (seq_ptr, seq_count), tracks.len())?;
    Ok(Animation { flags: res.u16(ptr + 0x20)?, frames, frames_per_block, duration, tracks, blocks })
}

/// Where a list is and how many items it has.
type List = (u64, u64);

/// The lists of the sequences and the tracks of an animation.
fn read_lists(res: &Resource, ptr: u64) -> Result<(List, List), ResourceError> {
    let seq_ptr = res.u64(ptr + 0x50)?;
    let seq_count = res.u16(ptr + 0x58)? as u64;
    let track_ptr = res.u64(ptr + 0x60)?;
    let track_count = res.u16(ptr + 0x68)? as u64;
    if seq_count > 4096 || track_count > 4096 {
        return Err(bad("implausible animation"));
    }
    Ok(((seq_ptr, seq_count), (track_ptr, track_count)))
}

/// The tracks of an animation: bone, format and kind in one word each.
fn read_tracks(res: &Resource, track_ptr: u64, track_count: u64) -> Result<Vec<BoneTrack>, ResourceError> {
    (0..track_count)
        .map(|i| {
            let v = res.u32(track_ptr + i * 4)?;
            Ok(BoneTrack { bone: v as u16, format: (v >> 16) as u8, track: (v >> 24) as u8, ..Default::default() })
        })
        .collect::<Result<_, ResourceError>>()
}

/// The sequence blocks of the list `seq`.
fn read_blocks(res: &Resource, (seq_ptr, seq_count): List, tracks: usize) -> Result<Vec<Block>, ResourceError> {
    (0..seq_count).map(|i| read_block(res, res.u64(seq_ptr + i * 8)?, tracks, Layout::Rdr2)).collect()
}
