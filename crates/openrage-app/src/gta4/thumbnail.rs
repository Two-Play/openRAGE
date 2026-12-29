//! The picture of a recorded clip of GTA IV's video editor (`.tag`, beside the `.cli` with the clip itself).
//!
//! A checksum, then a JPEG picture filled up with zeros to a multiple of 16 bytes. The checksum is the CRC-32 of all
//! that follows it, without the inversion at the end that is usual.

use std::io::Cursor;

use anyhow::{Context, Result, ensure};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;

/// The size all of the game's pictures have.
const SIZE: (u32, u32) = (456, 256);
const QUALITY: u8 = 90;
const ALIGN: usize = 16;

/// Whether a file name is that of such a picture.
pub fn is_thumbnail(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".tag")
}

fn checksum(data: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(data);
    !crc.sum()
}

/// The JPEG picture in the file (with the zeros after it).
pub fn jpeg(data: &[u8]) -> Result<&[u8]> {
    let (sum, picture) = data.split_first_chunk::<4>().context("the file is cut off")?;
    ensure!(picture.starts_with(&[0xFF, 0xD8]), "not the picture of a GTA IV clip");
    ensure!(u32::from_le_bytes(*sum) == checksum(picture), "the checksum of the picture does not fit");
    Ok(picture)
}

/// The file with the picture in `source` (any format that is read), scaled to the size the game uses.
pub fn from_picture(source: &[u8]) -> Result<Vec<u8>> {
    let mut picture = match image::load_from_memory(source).context("reading the picture")? {
        // It is what the game has: nothing gets lost by packing it again.
        read if source.starts_with(&[0xFF, 0xD8]) && (read.width(), read.height()) == SIZE => source.to_vec(),
        read => {
            let mut out = Vec::new();
            let scaled = read.resize_exact(SIZE.0, SIZE.1, FilterType::Lanczos3).into_rgb8();
            JpegEncoder::new_with_quality(Cursor::new(&mut out), QUALITY).encode_image(&scaled)?;
            out
        }
    };
    picture.resize(picture.len().next_multiple_of(ALIGN), 0);
    Ok([&checksum(&picture).to_le_bytes()[..], &picture].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbImage::from_fn(width, height, |x, _| image::Rgb([x as u8, 80, 10]));
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_picture_becomes_a_thumbnail_and_comes_back() {
        let file = from_picture(&picture(100, 40)).unwrap();
        assert_eq!((file.len() - 4) % ALIGN, 0);
        let jpeg = jpeg(&file).unwrap();
        let shown = crate::pictures::decode("Clip.TAG", &file).unwrap();
        assert_eq!((shown.width, shown.height, shown.format), (456, 256, "JPEG image"));
        // A JPEG picture of the right size is taken as it is.
        assert_eq!(from_picture(jpeg).unwrap(), file);
        assert!(is_thumbnail("pc/data/Benchmark.tag") && !is_thumbnail("a.tga"));
    }

    #[test]
    fn a_damaged_file_is_refused() {
        let mut file = from_picture(&picture(8, 8)).unwrap();
        *file.last_mut().unwrap() ^= 1;
        assert!(jpeg(&file).unwrap_err().to_string().contains("checksum"));
        assert!(jpeg(b"abc").is_err() && jpeg(b"12345678").is_err());
        assert!(from_picture(b"no picture").is_err());
    }
}
