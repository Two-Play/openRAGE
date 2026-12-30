use super::*;
use crate::test_env::{Scratch, gta4_bank as bank};

fn wav(samples: usize) -> Vec<u8> {
    rage_formats::awc::Pcm { sample_rate: 16_000, channels: 1, samples: vec![7; samples] }.to_wav()
}

#[test]
fn a_sound_file_is_put_in_as_it_is_and_wavs_are_converted() {
    let s = Scratch::new("gta4-sounds-raw");
    let raw = s.write("doors", &bank());
    assert_eq!(other_file(std::slice::from_ref(&raw)).unwrap(), Some(bank()));
    let (one, two) = (s.write("a.wav", &wav(4)), s.write("b.WAV", &wav(4)));
    assert_eq!(other_file(&[one.clone(), two]).unwrap(), None);
    let text = s.write("a.txt", b"text");
    let refused = |files: &[PathBuf]| other_file(files).unwrap_err().to_string();
    assert_eq!(refused(std::slice::from_ref(&text)), "a.txt is neither a WAV file nor a GTA IV sound file");
    assert_eq!(refused(&[one, text]), "a.txt is not a WAV file");
}
