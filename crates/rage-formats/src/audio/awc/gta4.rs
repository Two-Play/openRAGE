//! GTA IV's sound files as containers like those of the later games, for what lists, plays and exports them.

use super::{Awc, AwcError, Codec, Pcm, Sound, StreamFormat, damaged};
use crate::ivaud::{self, SoundFile};

impl Awc {
    /// Reads a bank of sounds or a streamed sound of GTA IV.
    pub fn from_gta4(data: Vec<u8>) -> Result<Self, AwcError> {
        let file = SoundFile::parse(&data).map_err(|_| AwcError::NotAwc)?;
        let stream = file.is_stream();
        let sounds: Vec<Sound> = file.sounds.iter().enumerate().map(|(i, s)| sound(s, stream.then_some(i))).collect();
        let stream_format = stream.then_some(StreamFormat { block_count: 0, block_size: 0, channels: sounds.len() });
        Ok(Self {
            data,
            flags: 0,
            streams: Vec::new(),
            sounds,
            stream_format,
            encrypted: false,
            gta4: Some(Box::new(file)),
        })
    }

    /// Decodes a sound of a bank of GTA IV.
    pub(super) fn decode_gta4_sound(file: &SoundFile, index: usize) -> Result<Pcm, AwcError> {
        let sound = file.sounds.get(index).ok_or_else(|| damaged("no such sound"))?;
        let samples = sound.decode().map_err(|e| damaged(e.to_string()))?;
        Ok(Pcm { sample_rate: sound.rate.into(), channels: 1, samples })
    }

    /// Decodes a streamed sound of GTA IV, all its channels.
    pub(super) fn decode_gta4_stream(&self) -> Result<Pcm, AwcError> {
        ivaud::decode(&self.data).map_err(|e| damaged(e.to_string()))
    }
}

fn sound(s: &ivaud::Sound, channel: Option<usize>) -> Sound {
    Sound {
        id: s.hash,
        samples: s.samples,
        sample_rate: s.rate.into(),
        codec: match s.codec_name().as_str() {
            "PCM" => Codec::Pcm16,
            "IMA ADPCM" => Codec::Adpcm,
            _ => Codec::Other(u8::MAX),
        },
        channel,
        headers: None,
        channels: 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bank with the sound 0xAB: four 16-bit samples.
    fn bank() -> Vec<u8> {
        let mut d = vec![0u8; 0x1000];
        let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        for (at, v) in [(0x00, 0x1C), (0x08, 0x2C + 0x20), (0x10, 1), (0x18, 0x800), (0x24, 0xAB), (0x28, 0x20)] {
            put(at, v);
        }
        for (k, v) in [0, 0, 0xAB, 8, 4, u32::MAX, 16_000, 1].into_iter().enumerate() {
            put(0x2C + k * 4, v);
        }
        d[0x800..0x808].copy_from_slice(&[1, 0, 2, 0, 3, 0, 4, 0]);
        d
    }

    #[test]
    fn a_bank_is_a_container_whose_sounds_decode() {
        let awc = Awc::from_gta4(bank()).unwrap();
        assert!(awc.stream_format.is_none());
        let s = &awc.sounds[0];
        assert_eq!((s.id, s.samples, s.sample_rate, s.codec), (0xAB, 4, 16_000, Codec::Pcm16));
        assert_eq!((awc.decode_sound(0).unwrap().samples, awc.stored_len(0)), (vec![1, 2, 3, 4], 8));
        assert!(awc.decode_sound(1).is_err());
        assert!(matches!(Awc::from_gta4(b"text".to_vec()), Err(AwcError::NotAwc)));
    }
}
