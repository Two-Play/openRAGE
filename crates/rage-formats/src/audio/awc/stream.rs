//! The format chunk of a multi-channel stream: its blocks and channels.

use super::*;

impl Awc {
    pub(super) fn read_stream_format(&mut self) -> Result<(), AwcError> {
        let Some(f) = self.chunk(0, CHUNK_STREAM_FORMAT).cloned() else {
            return Err(damaged("stream without format"));
        };
        let d = &self.data[f.offset..f.offset + f.size];
        let format = stream_format(d)?;
        for c in 0..format.channels {
            let sound = self.channel_sound(d, c)?;
            self.sounds.push(sound);
        }
        self.stream_format = Some(format);
        // An Opus channel can be stereo, which only its packets say; its
        // sample count then counts both sides.
        if self.sounds.iter().any(|s| s.codec == Codec::Opus) {
            self.find_opus_stereo()?;
        }
        Ok(())
    }

    /// The sound of channel `c` of a stream format chunk `d`.
    fn channel_sound(&self, d: &[u8], c: usize) -> Result<Sound, AwcError> {
        let o = 12 + c * 16;
        let id = u32_at(d, o)?;
        let headers = self.channel_headers(id);
        Ok(Sound {
            id,
            samples: u32_at(d, o + 4)?,
            sample_rate: u16_at(d, o + 10)? as u32,
            codec: Codec::from_byte(*d.get(o + 12).ok_or_else(|| damaged("truncated"))?),
            channel: Some(c),
            headers,
            channels: 1,
        })
    }

    /// RDR2: the channel's Vorbis headers are in a stream with its id.
    fn channel_headers(&self, id: u32) -> Option<(usize, usize)> {
        self.streams
            .iter()
            .find(|(sid, _)| *sid == id & 0x1FFF_FFFF)
            .and_then(|(_, chunks)| chunks.iter().find(|ch| ch.kind == CHUNK_VORBIS_HEADERS))
            .map(|ch| (ch.offset, ch.size))
    }

    /// Opus channels whose first packet is stereo get two channels and half
    /// the samples; all are at 48 kHz.
    fn find_opus_stereo(&mut self) -> Result<(), AwcError> {
        let stereo: Vec<bool> = self
            .stream_channels_with(24)?
            .iter()
            .map(|blocks| {
                blocks.first().and_then(|(data, ..)| opus_packets(data).next()).map(opus_packet_channels) == Some(2)
            })
            .collect();
        for (sound, stereo) in self.sounds.iter_mut().zip(stereo) {
            sound.sample_rate = OPUS_RATE;
            if stereo {
                sound.channels = 2;
                sound.samples /= 2;
            }
        }
        Ok(())
    }
}

/// The block count, block size and channel count of a stream format chunk.
fn stream_format(d: &[u8]) -> Result<StreamFormat, AwcError> {
    let block_count = u32_at(d, 0)? as usize;
    let block_size = u32_at(d, 4)? as usize;
    let channels = u32_at(d, 8)? as usize;
    if channels > 64 || block_size == 0 {
        return Err(damaged("bad stream format"));
    }
    Ok(StreamFormat { block_count, block_size, channels })
}
