//! GTA IV vehicle recordings (`carrec<number>.rrr`): the path of a vehicle in missions and cutscenes, moment by
//! moment. Read and written, also as text.
//!
//! No header, only records of 32 bytes, little endian: `0x00` u32 time in milliseconds, `0x04` three i16 velocity,
//! `0x0A` three i8 the direction to the vehicle's right, `0x0D` three i8 the direction to its front (about 126 stands
//! for 1), `0x10` i8 steering, `0x11` i8 throttle and `0x12` i8 brake in percent, `0x13` u8 handbrake, `0x14` three
//! f32 position. This is the layout of GTA San Andreas' recordings.
//!
//! Checked on all recordings of the game and its episodes. The unit of the velocity is measured, not known: about
//! 270 for one metre per second along the way between two records.

use std::fmt::Write;

const RECORD: usize = 32;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct CarrecError(String);

fn bad(msg: impl Into<String>) -> CarrecError {
    CarrecError(msg.into())
}

/// Where the vehicle is at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Moment {
    /// Milliseconds from the start.
    pub time: u32,
    pub position: [f32; 3],
    pub velocity: [i16; 3],
    pub right: [i8; 3],
    pub front: [i8; 3],
    pub steering: i8,
    pub throttle: i8,
    pub brake: i8,
    pub handbrake: u8,
}

/// The moments of a recording, in the order of their times.
pub fn parse(data: &[u8]) -> Result<Vec<Moment>, CarrecError> {
    let (records, rest) = data.as_chunks::<RECORD>();
    if records.is_empty() || !rest.is_empty() {
        return Err(bad(format!("{} bytes are not a recording of {RECORD}-byte records", data.len())));
    }
    let moments: Vec<Moment> = records.iter().map(moment).collect();
    check(&moments)?;
    Ok(moments)
}

fn moment(b: &[u8; RECORD]) -> Moment {
    let word = |at: usize| [b[at], b[at + 1], b[at + 2], b[at + 3]];
    let signed = |at: usize| b[at] as i8;
    Moment {
        time: u32::from_le_bytes(word(0)),
        velocity: [4, 6, 8].map(|at| i16::from_le_bytes([b[at], b[at + 1]])),
        right: [10, 11, 12].map(signed),
        front: [13, 14, 15].map(signed),
        steering: signed(16),
        throttle: signed(17),
        brake: signed(18),
        handbrake: b[19],
        position: [20, 24, 28].map(|at| f32::from_le_bytes(word(at))),
    }
}

fn check(moments: &[Moment]) -> Result<(), CarrecError> {
    if let Some(i) = moments.iter().position(|m| m.position.iter().any(|v| !v.is_finite())) {
        return Err(bad(format!("the position of moment {i} is not a number")));
    }
    match moments.windows(2).position(|m| m[1].time <= m[0].time) {
        Some(i) => Err(bad(format!("moment {} is not later than the one before it", i + 1))),
        None => Ok(()),
    }
}

/// The recording as a file.
pub fn write(moments: &[Moment]) -> Vec<u8> {
    let mut out = Vec::with_capacity(moments.len() * RECORD);
    for m in moments {
        out.extend(m.time.to_le_bytes());
        out.extend(m.velocity.iter().flat_map(|v| v.to_le_bytes()));
        out.extend(m.right.iter().chain(&m.front).map(|v| *v as u8));
        out.extend([m.steering as u8, m.throttle as u8, m.brake as u8, m.handbrake]);
        out.extend(m.position.iter().flat_map(|v| v.to_le_bytes()));
    }
    out
}

const TEXT_HEADER: &str = "\
# A GTA IV vehicle recording (.rrr). Put it back with `openrage text FILE --import`.
# A line per moment: TIME  POSITION (x y z)  VELOCITY (x y z)  RIGHT (x y z)  FRONT (x y z)  STEERING THROTTLE BRAKE HANDBRAKE
# Times are milliseconds and have to grow. Velocities are whole numbers, about 270 for one metre per second.
# RIGHT and FRONT are the directions of the vehicle's sides, about 126 for 1. Throttle and brake are percent.
";

/// The recording as text ([`from_text`] reads it).
pub fn to_text(moments: &[Moment]) -> String {
    let mut out = String::from(TEXT_HEADER);
    for m in moments {
        let ([x, y, z], [vx, vy, vz], [rx, ry, rz], [fx, fy, fz]) = (m.position, m.velocity, m.right, m.front);
        // Writing to a string does not fail.
        let _ = writeln!(
            out,
            "{}  {x} {y} {z}  {vx} {vy} {vz}  {rx} {ry} {rz}  {fx} {fy} {fz}  {} {} {} {}",
            m.time, m.steering, m.throttle, m.brake, m.handbrake
        );
    }
    out
}

/// The next `N` numbers of a line.
fn numbers<T: std::str::FromStr, const N: usize>(words: &mut std::slice::Iter<&str>) -> Result<[T; N], String> {
    let mut out = Vec::with_capacity(N);
    for word in words.by_ref().take(N) {
        out.push(word.parse().map_err(|_| format!("{word:?} does not fit here"))?);
    }
    out.try_into().map_err(|_| "a number is missing".to_owned())
}

fn text_line(words: &[&str]) -> Result<Moment, String> {
    if words.len() != 17 {
        return Err(format!("expected 17 numbers, found {}", words.len()));
    }
    let mut words = words.iter();
    let [time] = numbers(&mut words)?;
    let (position, velocity) = (numbers(&mut words)?, numbers(&mut words)?);
    let (right, front) = (numbers(&mut words)?, numbers(&mut words)?);
    let [steering, throttle, brake] = numbers(&mut words)?;
    let [handbrake] = numbers(&mut words)?;
    Ok(Moment { time, position, velocity, right, front, steering, throttle, brake, handbrake })
}

/// Reads the text form.
pub fn from_text(text: &str) -> Result<Vec<Moment>, CarrecError> {
    let mut moments = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.first().is_some_and(|w| !w.starts_with('#')) {
            moments.push(text_line(&words).map_err(|what| bad(format!("line {}: {what}", i + 1)))?);
        }
    }
    if moments.is_empty() {
        return Err(bad("a recording needs at least one moment"));
    }
    check(&moments)?;
    Ok(moments)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Moment> {
        let first = Moment {
            time: 0,
            position: [-970.5, 1674.7097, 20.875],
            velocity: [16, 2721, -280],
            right: [126, 0, 0],
            front: [0, 126, -13],
            steering: -12,
            throttle: 100,
            brake: 0,
            handbrake: 1,
        };
        vec![first.clone(), Moment { time: 248, position: [0.1, -0.0, 1e-7], ..first }]
    }

    #[test]
    fn files_and_texts_read_back_as_written() {
        let file = write(&sample());
        assert_eq!((file.len(), &file[4..6], file[10], file[14]), (64, &[16, 0][..], 126, 126));
        assert_eq!(parse(&file).unwrap(), sample());
        let text = to_text(&sample());
        assert!(
            text.contains("\n0  -970.5 1674.7097 20.875  16 2721 -280  126 0 0  0 126 -13  -12 100 0 1\n"),
            "{text}"
        );
        assert_eq!(write(&from_text(&text).unwrap()), file, "also the sign of zero");
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        assert!(parse(&[]).is_err());
        assert!(parse(&[0; 40]).is_err());
        assert!(parse(&[0; 64]).unwrap_err().to_string().contains("moment 1"), "times have to grow");
        let mut file = write(&sample());
        file[20..24].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(parse(&file).unwrap_err().to_string().contains("not a number"));
        let refused = |text: &str| from_text(text).unwrap_err().to_string();
        assert!(refused("# nothing").contains("at least one"));
        assert!(refused("0 1 2").contains("line 1: expected 17"));
        assert!(refused("0 1 2 3 40000 0 0 0 0 0 0 0 0 0 0 0 0").contains("\"40000\""));
        assert!(refused("0 1 NaN 3 0 0 0 0 0 0 0 0 0 0 0 0 0").contains("not a number"));
    }
}
