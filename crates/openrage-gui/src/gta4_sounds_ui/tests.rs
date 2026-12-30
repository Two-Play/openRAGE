use super::*;
use crate::test_env::Scratch;

/// A bank with one sound, 0xAB (16-bit PCM).
fn bank() -> Vec<u8> {
    let mut d = vec![0u8; 0x1000];
    let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
    for (at, v) in [(0x00, 0x1C), (0x08, 0x2C + 0x20), (0x10, 1), (0x18, 0x800), (0x24, 0xAB), (0x28, 0x20)] {
        put(at, v);
    }
    for (k, v) in [0, 0, 0xAB, 8, 4, u32::MAX, 16_000, 1].into_iter().enumerate() {
        put(0x2C + k * 4, v);
    }
    d
}

fn wav(samples: usize) -> Vec<u8> {
    rage_formats::awc::Pcm { sample_rate: 16_000, channels: 1, samples: vec![7; samples] }.to_wav()
}

#[test]
fn wavs_are_converted_into_the_sound_file() {
    let s = Scratch::new("gta4-sounds");
    let file = s.write("new.wav", &wav(4));
    let (data, description) = converted("doors", &bank(), &[file]).unwrap();
    assert_eq!(SoundFile::parse(&data).unwrap().sounds[0].samples, 4);
    assert!(description.starts_with("New audio for doors: 000000ab ← new.wav: "), "{description}");
}

#[test]
fn a_sound_file_is_put_in_as_it_is_and_anything_else_refused() {
    let s = Scratch::new("gta4-sounds-raw");
    let raw = s.write("doors", &bank());
    assert_eq!(converted("doors", &bank(), std::slice::from_ref(&raw)).unwrap(), (bank(), "Replaced doors".into()));
    let text = s.write("a.txt", b"text");
    let refused = |files: &[PathBuf]| converted("doors", &bank(), files).unwrap_err().to_string();
    assert_eq!(refused(std::slice::from_ref(&text)), "a.txt is neither a WAV file nor a GTA IV sound file");
    assert_eq!(refused(&[s.write("a.wav", &wav(4)), text]), "a.txt is not a WAV file");
}
