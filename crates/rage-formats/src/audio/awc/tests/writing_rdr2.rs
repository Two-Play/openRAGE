use super::support::*;
use super::*;

fn pcm(samples: Vec<i16>, sample_rate: u32) -> Pcm {
    Pcm { sample_rate, channels: 1, samples }
}

fn wave(len: usize, scale: i16) -> Vec<i16> {
    (0..len).map(|i| ((i % 100) as i16 - 50) * scale).collect()
}

/// A PCM sound's format chunk as the game writes it.
fn plain_format(samples: &[i16], rate: u16, loop_point: i32, headroom: i16) -> Vec<u8> {
    let peak = samples.iter().take(4096).map(|s| s.unsigned_abs() * 2).max().unwrap();
    let mut f = rdr2_format(samples.len() as u32, rate, 0, 0, &[]);
    f[4..8].copy_from_slice(&loop_point.to_le_bytes());
    f[10..12].copy_from_slice(&headroom.to_le_bytes());
    f[12..16].copy_from_slice(&(samples.len() as u32).to_le_bytes());
    f[22..24].copy_from_slice(&(loop_point as i16).to_le_bytes());
    let end = if loop_point < 0 { u16::MAX } else { (samples.len() - 1) as u16 };
    f[24..26].copy_from_slice(&end.to_le_bytes());
    f[26..28].copy_from_slice(&peak.to_le_bytes());
    f
}

/// A looping PCM sound (7), a Vorbis sound (8, not decodable) and one with a chunk of an unknown kind (9).
fn container(flags: u16) -> Vec<u8> {
    let (a, b) = (wave(5000, 100), wave(64, 3));
    let peaks = Vec::new();
    let vorbis = rdr2_format(1000, 48000, 8, 0, &[1; 9]);
    let streams = [
        (
            7,
            vec![
                (CHUNK_PEAK, peaks),
                (CHUNK_DATA, pcm_bytes(&a)),
                (CHUNK_FORMAT_RDR2, plain_format(&a, 32000, 5, 300)),
            ],
        ),
        (
            8,
            vec![
                (0x2B, vec![0xAB; 16]),
                (CHUNK_DATA, vec![9; 48]),
                (CHUNK_FORMAT_RDR2, vorbis),
                (CHUNK_SEEK_TABLE, vec![4; 8]),
            ],
        ),
        (9, vec![(CHUNK_DATA, pcm_bytes(&b)), (CHUNK_FORMAT_RDR2, plain_format(&b, 16000, -1, 0))]),
    ];
    let mut file = build(flags, &streams);
    if flags & 1 != 0 {
        // Each stream's first chunk.
        file[16..22].copy_from_slice(&[0, 0, 3, 0, 7, 0]);
    }
    file
}

fn content(awc: &Awc, stream: usize) -> Vec<(u8, Vec<u8>)> {
    awc.streams[stream].1.iter().map(|c| (c.kind, awc.data[c.offset..c.offset + c.size].to_vec())).collect()
}

#[test]
fn a_container_written_with_its_own_sounds_is_the_same() {
    for flags in [0xFF00, 0xFF01, 0xFF02] {
        let awc = Awc::parse_rdr2(container(flags)).unwrap();
        assert_eq!(awc.check_rewrite_rdr2(), Ok((2, true)));
        let same = awc.decode_sound(0).unwrap();
        assert!(awc.with_sounds_rdr2(&[NewSound::new(7, &same)]).unwrap() == awc.data);
    }
}

#[test]
fn a_vorbis_sound_becomes_a_plain_one_and_the_others_stay() {
    for (flags, codec, format) in [(0xFF01, Codec::Pcm16, CHUNK_FORMAT_RDR2), (0xFF02, Codec::Adpcm, CHUNK_FORMAT)] {
        let awc = Awc::parse_rdr2(container(flags)).unwrap();
        let sound = pcm(wave(9000, 50), 44100);
        let file = awc.with_sounds_rdr2(&[NewSound::new(8, &sound)]).unwrap();
        let back = Awc::parse_rdr2(file).unwrap();
        let s = &back.sounds[1];
        assert_eq!((s.id, s.samples, s.sample_rate, s.codec), (8, 9000, 44100, codec));
        let kinds: Vec<u8> = back.streams[1].1.iter().map(|c| c.kind).collect();
        assert_eq!(kinds.len(), 3, "without the seek table");
        assert!(kinds.contains(&format) && kinds.is_sorted());
        assert_eq!(back.streams[1].1[0].size, 16, "the unknown chunk stays");
        assert_eq!(back.decode_sound(1).unwrap().samples.len(), 9000);
        for other in [0, 2] {
            assert_eq!(content(&back, other), content(&awc, other));
        }
        if flags & 1 != 0 {
            assert_eq!(back.data[16..22], [0, 0, 3, 0, 6, 0]);
        }
    }
}

#[test]
fn a_loop_and_the_headroom_stay_while_they_fit() {
    let awc = Awc::parse_rdr2(container(0xFF01)).unwrap();
    let format = |sound: &Pcm| {
        let back = Awc::parse_rdr2(awc.with_sounds_rdr2(&[NewSound::new(7, sound)]).unwrap()).unwrap();
        let c = back.chunk(0, CHUNK_FORMAT_RDR2).unwrap();
        back.data[c.offset..c.offset + c.size].to_vec()
    };
    let long = wave(6000, 20);
    assert_eq!(format(&pcm(long.clone(), 22050)), plain_format(&long, 22050, 5, 300));
    let short = wave(4, 20);
    assert_eq!(format(&pcm(short.clone(), 22050)), plain_format(&short, 22050, -1, 300));
}

#[test]
fn a_sound_with_both_format_chunks_gets_both_written() {
    let samples = wave(5000, 100);
    let mut older = format_chunk(5000, 32000, 0);
    older[4..8].copy_from_slice(&5u32.to_le_bytes());
    older[12..16].copy_from_slice(&[5, 0, 0x87, 0x13]);
    older[20..22].copy_from_slice(&10000u16.to_le_bytes());
    let chunks = vec![
        (CHUNK_DATA, pcm_bytes(&samples)),
        (CHUNK_FORMAT_RDR2, plain_format(&samples, 32000, 5, 0)),
        (CHUNK_FORMAT, older),
    ];
    let awc = Awc::parse_rdr2(build(0xFF00, &[(7, chunks)])).unwrap();
    assert_eq!(awc.check_rewrite_rdr2(), Ok((1, true)));
    let new = pcm(wave(300, 7), 8000);
    let back = Awc::parse_rdr2(awc.with_sounds_rdr2(&[NewSound::new(7, &new)]).unwrap()).unwrap();
    let c = back.chunk(0, CHUNK_FORMAT).unwrap();
    assert_eq!(back.data[c.offset..c.offset + 16], [44, 1, 0, 0, 5, 0, 0, 0, 0x40, 0x1F, 0, 0, 5, 0, 43, 1]);
}

#[test]
fn what_cannot_be_written_is_refused() {
    let awc = Awc::parse_rdr2(container(0xFF01)).unwrap();
    let sound = pcm(wave(10, 1), 8000);
    let refused = |awc: &Awc, id: u32, sound: &Pcm| awc.with_sounds_rdr2(&[NewSound::new(id, sound)]).unwrap_err();
    assert_eq!(refused(&awc, 55, &sound), WriteError::NoSound(55));
    let stereo = Pcm { channels: 2, ..sound.clone() };
    assert_eq!(refused(&awc, 7, &stereo), WriteError::Channels { id: 7, channels: 2 });
    // Bytes that belong to nothing would be lost.
    let mut file = container(0xFF01);
    file.push(1);
    assert_eq!(refused(&Awc::parse_rdr2(file).unwrap(), 7, &sound), WriteError::UnknownLayout);
}
