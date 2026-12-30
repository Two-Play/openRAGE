use super::write_gta6::*;
use super::*;

/// A sound like speech in one way: its loudness goes up and down.
fn tone(len: usize, scale: f64) -> Pcm {
    let sample = |i: usize| {
        let t = i as f64 / 48_000.0;
        (scale * (t * 9.0).sin().abs() * (t * 2_000.0).sin()) as i16
    };
    Pcm { sample_rate: 48_000, channels: 1, samples: (0..len).map(sample).collect() }
}

fn chunks(pcm: &Pcm, curve: Vec<u8>, animation: usize) -> Vec<(u8, Vec<u8>)> {
    let mut format = vec![0; 32];
    format[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    let mut format = write_rdr2::pcm_format(&format, pcm).unwrap();
    (format[28], format[29]) = (11, 1);
    vec![
        (CHUNK_DATA, encode_opus(&pcm.samples).unwrap()),
        (CHUNK_LOUDNESS, curve),
        (CHUNK_ANIMATION, vec![0xA5; animation]),
        (CHUNK_PEAK, write::peak_chunk(&pcm.samples)),
        (CHUNK_SEEK_TABLE, seek_table(pcm.samples.len())),
        (CHUNK_MARKERS, vec![7; 16]),
        (CHUNK_FORMAT_RDR2, format),
    ]
}

/// A sound's id and its chunks.
type Sound = (u32, Vec<(u8, Vec<u8>)>);

/// A container with these sounds, laid out as the game's are.
fn container(sounds: &[Sound]) -> Vec<u8> {
    let start = 16 + sounds.len() * 6 + sounds.iter().map(|(_, c)| c.len() * 8).sum::<usize>();
    let mut head = [&MAGIC.to_le_bytes()[..], &[1, 0, 2 | 1, 0xFF]].concat();
    head.extend([sounds.len() as u32, start as u32].iter().flat_map(|n| n.to_le_bytes()));
    let mut out = vec![0; start];
    let words: Vec<_> = sounds.iter().map(|(_, chunks)| append(&mut out, chunks)).collect();
    let mut first = 0u16;
    for (_, chunks) in sounds {
        head.extend(first.to_le_bytes());
        first += chunks.len() as u16;
    }
    head.extend(sounds.iter().flat_map(|(id, c)| (id | (c.len() as u32) << 29).to_le_bytes()));
    for mut sound in words {
        sound.sort_by_key(|(kind, _)| *kind);
        head.extend(sound.iter().flat_map(|(_, word)| word.to_le_bytes()));
    }
    out[..start].copy_from_slice(&head);
    out
}

fn two_sounds() -> Awc {
    let (a, b) = (tone(50_000, 9_000.0), tone(30_001, 3_000.0));
    let lowered = |pcm: &Pcm| loudness_chunk(&[], &[], &pcm.samples.iter().map(|s| s / 4).collect::<Vec<_>>());
    Awc::parse(container(&[(5, chunks(&a, lowered(&a), 40)), (9, chunks(&b, lowered(&b), 24))]), None).unwrap()
}

fn content(awc: &Awc, stream: usize, kind: u8) -> Vec<u8> {
    let c = awc.chunk(stream, kind).unwrap();
    awc.data[c.offset..c.offset + c.size].to_vec()
}

/// How far the samples are from each other, compared with how loud they are.
fn error(a: &[i16], b: &[i16]) -> f64 {
    let power = |s: &mut dyn Iterator<Item = f64>| s.map(|x| x * x).sum::<f64>();
    let off = power(&mut a.iter().zip(b).map(|(a, b)| f64::from(*a) - f64::from(*b)));
    off / power(&mut a.iter().map(|a| f64::from(*a)))
}

#[test]
fn encoded_opus_is_like_the_games_and_comes_back_in_time() {
    let sound = tone(12 * 960 * 2 + 1, 12_000.0);
    let data = encode_opus(&sound.samples).unwrap();
    // 27 packets, 12 to a unit: full-band packets of 20 ms with one frame, mono.
    assert_eq!(data.len(), 3 * 2048);
    assert!(opus_packets(&data).all(|p| p.len() == 160 && p[0] == 0xF8));
    let firsts = [0u32, 11_520, 23_040, 26 * 960];
    assert_eq!(seek_table(sound.samples.len()), firsts.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>());
    let back = decode_opus(&data, 1, sound.samples.len()).unwrap();
    assert_eq!(back.len(), sound.samples.len());
    assert!(error(&sound.samples, &back) < 0.01, "{}", error(&sound.samples, &back));
}

#[test]
fn a_sound_gets_new_audio_and_the_other_stays() {
    let awc = two_sounds();
    let own = awc.decode_sound(0).unwrap();
    assert!(awc.with_sounds_rdr2(&[NewSound::new(5, &own)]).unwrap() == awc.data, "its own audio changes nothing");
    let new = tone(100_000, 20_000.0);
    let back = Awc::parse(awc.with_sounds_rdr2(&[NewSound::new(5, &new)]).unwrap(), None).unwrap();
    assert_eq!(back.writable_rdr2(), Ok(()));
    assert_eq!((back.sounds[0].samples, back.sounds[0].codec), (100_000, Codec::Opus));
    assert!(error(&new.samples, &back.decode_sound(0).unwrap().samples) < 0.01);
    for kind in [CHUNK_ANIMATION, CHUNK_MARKERS] {
        assert_eq!(content(&back, 0, kind), content(&awc, 0, kind));
    }
    for (kind, _) in chunks(&own, Vec::new(), 0) {
        assert_eq!(content(&back, 1, kind), content(&awc, 1, kind), "{kind:x}");
    }
    let format = content(&back, 0, CHUNK_FORMAT_RDR2);
    assert_eq!((&format[12..16], &format[28..]), (&100_000u32.to_le_bytes()[..], &[11, 1, 0, 0][..]));
}

#[test]
fn the_loudness_is_that_of_the_new_audio_as_far_below_as_before() {
    // A full-scale sine at 997 Hz has -3.01 dB by the recommendation.
    let sine: Vec<i16> = (0..48_000)
        .map(|i| (32_767.0 * (f64::from(i) * 997.0 * std::f64::consts::TAU / 48_000.0).sin()) as i16)
        .collect();
    let measured = loudness(&sine);
    assert_eq!(measured.len(), 7);
    assert!(measured[1..].iter().all(|l| (l + 3.01).abs() < 0.02), "{measured:?}");
    let values = |chunk: &[u8]| -> Vec<(u32, f32)> {
        chunk.as_chunks::<8>().0.iter().map(|e| (e.u32_at(0).unwrap(), f32::from_bits(e.u32_at(4).unwrap()))).collect()
    };
    let lowered = [&0u32.to_le_bytes()[..], &(measured[0] as f32 - 20.0).to_le_bytes()].concat();
    let curve = values(&loudness_chunk(&lowered, &sine, &sine[..30_000]));
    assert_eq!(curve.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [0, 4_800, 9_600]);
    assert!((curve[1].1 + 23.01).abs() < 0.03, "{curve:?}");
    // Silence, and a sound shorter than a window.
    assert_eq!(values(&loudness_chunk(&lowered, &sine, &[0; 100])), [(0, f32::MIN)]);
}

#[test]
fn what_is_not_known_is_refused() {
    let awc = two_sounds();
    let wrong_rate = Pcm { sample_rate: 44_100, ..tone(100, 1.0) };
    let refused = awc.with_sounds_rdr2(&[NewSound::new(5, &wrong_rate)]).unwrap_err();
    assert_eq!(refused, WriteError::NotOpusRate { id: 5, rate: 44_100 });
    assert_eq!(awc.with_sounds_rdr2(&[NewSound::new(6, &tone(100, 1.0))]).unwrap_err(), WriteError::NoSound(6));

    let mut longer = awc.data.clone();
    longer.push(0);
    assert_eq!(Awc::parse(longer, None).unwrap().writable_rdr2(), Err(WriteError::UnknownLayout));

    let mut unknown = chunks(&tone(5_000, 900.0), Vec::new(), 0);
    unknown.push((0x11, vec![1; 4]));
    unknown.remove(2);
    let unknown = Awc::parse(container(&[(5, unknown)]), None).unwrap();
    assert_eq!(unknown.with_sounds_rdr2(&[NewSound::new(5, &tone(100, 1.0))]), Err(WriteError::UnknownLayout));

    // The table with a number for every sound.
    let mut tables = awc.data[..20].to_vec();
    tables[6] |= 0x20;
    tables.extend([0xEE; 12]);
    tables.extend(&awc.data[20..]);
    let start = awc.data.u32_at(12).unwrap() + 12;
    tables[12..16].copy_from_slice(&start.to_le_bytes());
    for at in (40..start as usize).step_by(8) {
        let word = tables.u64_at(at).unwrap() + 12;
        tables[at..at + 8].copy_from_slice(&word.to_le_bytes());
    }
    let tables = Awc::parse(tables, None).unwrap();
    assert_eq!((tables.sounds.len(), tables.writable_rdr2()), (2, Err(WriteError::UnknownTable)));
}
