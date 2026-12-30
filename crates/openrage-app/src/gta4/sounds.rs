//! New audio for GTA IV's sounds: banks (`resident.rpf`, speech, …) and
//! streams (radio, cutscenes, ambience) from WAV files.

use anyhow::{Context, Result, bail};
use rage_formats::awc::{Awc, Pcm};
use rage_formats::ivaud::SoundFile;

use crate::audio::replace::{Replaced, SoundChange, WavsTo, assign};

/// Gives sounds of the file `name` the audio of WAV files (name, content); `to` says which. A stream takes one WAV
/// for all its channels.
pub fn replace(name: &str, original: &[u8], wavs: &[(String, Vec<u8>)], to: WavsTo) -> Result<Replaced> {
    let mut file = SoundFile::for_writing(original).with_context(|| format!("cannot change {name}"))?;
    let old = Awc::from_gta4(original.to_vec())?;
    let ids = sounds_for(&old, name, wavs, to)?;
    let mut notes = put_all(&mut file, &ids, wavs)?;
    let data = file.write()?;
    anyhow::ensure!(SoundFile::parse(&data)? == file, "the written file does not read back the same");
    if !file.is_stream() {
        notes.extend(grown(original.len(), data.len()));
    }
    let new = Awc::from_gta4(data)?;
    let changes = ids.iter().zip(wavs).filter_map(|(id, (wav, _))| change(&old, &new, *id, wav)).collect();
    Ok(Replaced { data: new.data, changes, notes })
}

/// The sound each WAV goes to; a stream has one place for one WAV. No sound can be added.
fn sounds_for(awc: &Awc, name: &str, wavs: &[(String, Vec<u8>)], to: WavsTo) -> Result<Vec<u32>> {
    let first = awc.sounds.first().map(|s| s.id).with_context(|| format!("{name} has no sounds"))?;
    if awc.stream_format.is_some() {
        anyhow::ensure!(wavs.len() == 1, "{name} is one streamed sound: give it one WAV file");
        return Ok(vec![first]);
    }
    if wavs.is_empty() {
        bail!("no WAV files");
    }
    let files: Vec<String> = wavs.iter().map(|(file, _)| file.clone()).collect();
    assign(awc, name, &files, if to == WavsTo::NamedOrNew { WavsTo::Named(None) } else { to })
}

/// Puts the audio of each WAV into its sound; what there is to know about it.
fn put_all(file: &mut SoundFile, ids: &[u32], wavs: &[(String, Vec<u8>)]) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    for (id, (wav, data)) in ids.iter().zip(wavs) {
        let pcm = rage_formats::wav::read_wav(data).with_context(|| format!("cannot read {wav}"))?;
        if put(file, *id, &pcm).with_context(|| format!("cannot use {wav}"))? {
            notes.push("markers (track times, talk-over times) behind the new end were moved to it".into());
        }
    }
    Ok(notes)
}

/// The warning for a bank that is larger than before.
fn grown(old: usize, new: usize) -> Option<String> {
    (new > old).then(|| {
        format!(
            "the file grew from {old} to {new} bytes: the game loads banks into memory of a fixed size; if sounds are \
             missing or it crashes, raise the bank's Size in pc/audio/config/waveslots.xml"
        )
    })
}

/// Puts new audio into the sound `id`, or into the stream; whether markers of a stream had to move.
fn put(file: &mut SoundFile, id: u32, pcm: &Pcm) -> Result<bool> {
    if file.is_stream() {
        return Ok(file.replace_stream(pcm)?);
    }
    file.replace(id, pcm)?;
    Ok(false)
}

fn change(old: &Awc, new: &Awc, id: u32, wav: &str) -> Option<SoundChange> {
    let find = |awc: &Awc| awc.sounds.iter().find(|s| s.id == id).cloned();
    let after = find(new)?;
    Some(SoundChange {
        id,
        source: wav.to_owned(),
        old: find(old).map(|s| (s.duration_secs(), s.sample_rate)),
        new_secs: after.duration_secs(),
        new_rate: after.sample_rate,
        codec: after.codec,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bank with the sounds 0xAB (PCM) and joaat("siren").
    fn bank(count: u32) -> Vec<u8> {
        let hashes = [0xAB, rage_core::hash::joaat("siren")];
        let mut d = vec![0u8; 0x800 * (1 + count as usize)];
        let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        let infos = 0x1C + 16 * count as usize;
        for (at, v) in [(0x00, 0x1C), (0x08, infos as u32 + 0x20 * count), (0x10, count), (0x18, 0x800)] {
            put(at, v);
        }
        for (i, hash) in hashes.into_iter().enumerate().take(count as usize) {
            put(0x1C + i * 16, i as u32 * 0x20);
            put(0x24 + i * 16, hash);
            put(0x28 + i * 16, 0x20);
            let at = infos + i * 0x20;
            for (k, v) in [i as u32 * 0x800, 0, hash, 8, 4, u32::MAX, 16_000, 1].into_iter().enumerate() {
                put(at + k * 4, v);
            }
        }
        d
    }

    fn wav(name: &str, channels: u16, samples: usize) -> (String, Vec<u8>) {
        let pcm = Pcm { sample_rate: 16_000, channels, samples: vec![7; samples] };
        (name.into(), pcm.to_wav())
    }

    fn replace_named(file: &[u8], wavs: &[(String, Vec<u8>)]) -> Result<Replaced> {
        replace("doors", file, wavs, WavsTo::Named(None))
    }

    #[test]
    fn a_wav_goes_to_the_sound_it_was_picked_for() {
        let siren = rage_core::hash::joaat("siren");
        let new = replace("doors", &bank(2), &[wav("other.wav", 1, 5)], WavsTo::Sound(siren)).unwrap();
        let bank = Awc::from_gta4(new.data).unwrap();
        let samples = |id| bank.sounds.iter().find(|s| s.id == id).unwrap().samples;
        assert_eq!((samples(siren), samples(0xAB)), (5, 4));
    }

    #[test]
    fn wavs_go_to_the_sounds_they_are_named_after() {
        let new = replace_named(&bank(2), &[wav("SIREN.wav", 1, 2000), wav("doors_000000ab.wav", 1, 5)]).unwrap();
        assert_eq!(new.changes.len(), 2);
        assert!(new.changes[0].describe().contains("SIREN.wav: 0.0 s → 0.1 s, 16000 Hz, PCM"), "{:?}", new.changes);
        assert!(new.notes[0].contains("waveslots.xml"));
        let back = SoundFile::parse(&new.data).unwrap();
        assert_eq!(back.sounds.iter().map(|s| s.samples).collect::<Vec<_>>(), [5, 2000]);
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let refused =
            |count, wavs: &[(String, Vec<u8>)]| format!("{:#}", replace_named(&bank(count), wavs).unwrap_err());
        assert!(refused(2, &[wav("other.wav", 1, 5)]).contains("for example 000000ab.wav"));
        assert!(refused(2, &[wav("ab.wav", 1, 5), wav("000000ab.wav", 1, 5)]).contains("ab.wav is not named"));
        assert!(refused(2, &[wav("siren.wav", 1, 5), wav("siren.WAV", 1, 5)]).contains("would both replace"));
        assert!(refused(1, &[wav("other.wav", 2, 4)]).contains("mono"));
        assert!(replace_named(&bank(1), &[wav("other.wav", 1, 4)]).unwrap().notes.is_empty());
        assert!(replace_named(b"no sound", &[]).is_err());
    }
}
