//! Ordinary pictures (`.png`, `.jpg`, `.bmp`, `.gif`, `.tga`, `.webp`, `.ico`) and the icon of a Windows
//! program (`.exe`), and the pictures of GTA IV's recorded clips (`.tag`), decoded for the preview.

use std::io::Cursor;

use anyhow::{Context, Result, bail};

use crate::gta4::thumbnail;

/// A decoded picture: RGBA, 8 bits a channel, rows from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// What it was decoded from, e.g. "PNG image".
    pub format: &'static str,
}

/// The extensions of the picture formats read (lower case, without the dot).
const EXTENSIONS: [&str; 9] = ["png", "jpg", "jpeg", "bmp", "gif", "tga", "webp", "ico", "tag"];

/// Files larger than this are not read as pictures.
pub const MAX_FILE: u64 = 64 << 20;

/// Memory a decoded picture may take.
const MAX_DECODED: u64 = 512 << 20;

fn extension(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// Whether a file name is that of a picture that `decode` reads.
pub fn is_picture(name: &str) -> bool {
    EXTENSIONS.contains(&extension(name).as_str())
}

/// Whether a file name is that of a Windows program, which may carry an icon.
pub fn is_program(name: &str) -> bool {
    extension(name) == "exe"
}

/// What a format that is read is called.
fn format_name(format: Option<image::ImageFormat>) -> Result<&'static str> {
    use image::ImageFormat::{Bmp, Gif, Ico, Jpeg, Png, Tga, WebP};
    const NAMES: [(image::ImageFormat, &str); 7] = [
        (Png, "PNG image"),
        (Jpeg, "JPEG image"),
        (Bmp, "Windows bitmap"),
        (Gif, "GIF image"),
        (Tga, "Targa image"),
        (WebP, "WebP image"),
        (Ico, "Windows icon"),
    ];
    let name = NAMES.iter().find(|(f, _)| Some(*f) == format).map(|(_, name)| *name);
    name.context("not a picture format that is read")
}

/// Decodes a picture. The content decides the format; the name only says what to call it when the content
/// does not (Targa files have no signature).
pub fn decode(name: &str, data: &[u8]) -> Result<Picture> {
    let data = if thumbnail::is_thumbnail(name) { thumbnail::jpeg(data)? } else { data };
    let mut reader = image::ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    if reader.format().is_none() {
        let by_name = image::ImageFormat::from_extension(extension(name));
        reader.set_format(by_name.context("not a picture format that is read")?);
    }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_DECODED);
    reader.limits(limits);
    let format = format_name(reader.format())?;
    let image = reader.decode().context("decoding the picture")?.into_rgba8();
    Ok(Picture { width: image.width(), height: image.height(), rgba: image.into_raw(), format })
}

/// Reads `len` bytes at `offset` of a program.
pub type ReadAt<'a> = &'a mut dyn FnMut(u64, usize) -> Result<Vec<u8>>;

fn u16_at(d: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(d.get(at..at + 2).context("the program is cut short")?.try_into()?))
}

fn u32_at(d: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(at..at + 4).context("the program is cut short")?.try_into()?))
}

/// A section of a program: where its addresses lie in the file.
struct Section {
    address: u32,
    size: u32,
    offset: u32,
}

/// The resources of a program: its resource section, read whole.
struct Resources {
    data: Vec<u8>,
    /// The address the section is loaded at; data entries are addressed from the program's start.
    address: u32,
}

const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
/// The resource section read at most.
const MAX_RESOURCES: u32 = 64 << 20;

/// Where a program's headers are: the offset of its section table, how many sections it has, and its
/// optional header.
fn headers(read: ReadAt) -> Result<(u64, usize, Vec<u8>)> {
    let dos = read(0, 64)?;
    if !dos.starts_with(b"MZ") {
        bail!("not a Windows program");
    }
    let pe = u32_at(&dos, 60)? as u64;
    let head = read(pe, 24)?;
    if !head.starts_with(b"PE\0\0") {
        bail!("not a Windows program");
    }
    let optional_size = u16_at(&head, 20)? as usize;
    Ok((pe + 24 + optional_size as u64, u16_at(&head, 6)? as usize, read(pe + 24, optional_size)?))
}

/// The address and the size of the resources, from the optional header.
fn resource_directory(optional: &[u8]) -> Result<(u32, u32)> {
    // The data directories follow the fields of the optional header: 96 bytes in, or 112 for 64 bit.
    let directories = match u16_at(optional, 0)? {
        0x10b => 96,
        0x20b => 112,
        _ => bail!("not a Windows program"),
    };
    let found = (u32_at(optional, directories + 16)?, u32_at(optional, directories + 20)?);
    if found.0 == 0 || found.1 == 0 {
        bail!("the program has no resources");
    }
    Ok(found)
}

/// The section that holds `address`.
fn section_of(table: &[u8], address: u32) -> Option<Section> {
    table
        .as_chunks::<40>()
        .0
        .iter()
        .filter_map(|s| {
            Some(Section { size: u32_at(s, 16).ok()?, address: u32_at(s, 12).ok()?, offset: u32_at(s, 20).ok()? })
        })
        .find(|s| address >= s.address && address - s.address < s.size)
}

impl Resources {
    fn open(read: ReadAt) -> Result<Self> {
        let (table_at, sections, optional) = headers(read)?;
        let (address, size) = resource_directory(&optional)?;
        let table = read(table_at, sections.min(96) * 40)?;
        let section = section_of(&table, address).context("the program's resources are in no section")?;
        let start = (section.offset + (address - section.address)) as u64;
        let available = section.size - (address - section.address);
        let data = read(start, size.min(available).min(MAX_RESOURCES) as usize)?;
        Ok(Self { data, address })
    }

    /// The entries of a directory at `at`: (id, offset, is a directory). Named entries have no id.
    fn entries(&self, at: usize) -> Result<Vec<(Option<u32>, usize, bool)>> {
        let count = u16_at(&self.data, at + 12)? as usize + u16_at(&self.data, at + 14)? as usize;
        (0..count.min(4096))
            .map(|i| {
                let e = at + 16 + i * 8;
                let (id, to) = (u32_at(&self.data, e)?, u32_at(&self.data, e + 4)?);
                Ok(((id & 0x8000_0000 == 0).then_some(id), (to & 0x7fff_ffff) as usize, to & 0x8000_0000 != 0))
            })
            .collect()
    }

    /// The bytes of a data entry.
    fn data_at(&self, at: usize) -> Result<&[u8]> {
        let (address, size) = (u32_at(&self.data, at)?, u32_at(&self.data, at + 4)? as usize);
        let start = address.checked_sub(self.address).context("a resource lies outside the resources")? as usize;
        self.data.get(start..start + size).context("a resource is cut short")
    }

    /// The first data found under a directory (its first language).
    fn first_data(&self, at: usize, depth: usize) -> Result<&[u8]> {
        let (_, to, is_dir) = *self.entries(at)?.first().context("an empty resource directory")?;
        match is_dir {
            true if depth < 4 => self.first_data(to, depth + 1),
            true => bail!("the resources are nested too deep"),
            false => self.data_at(to),
        }
    }

    /// The directory of a resource type.
    fn kind(&self, kind: u32) -> Result<Vec<(Option<u32>, usize, bool)>> {
        let (_, at, _) = self
            .entries(0)?
            .into_iter()
            .find(|(id, _, is_dir)| *id == Some(kind) && *is_dir)
            .context("the program has no icon")?;
        self.entries(at)
    }

    fn resource(&self, (_, to, is_dir): (Option<u32>, usize, bool)) -> Result<&[u8]> {
        if is_dir { self.first_data(to, 0) } else { self.data_at(to) }
    }
}

/// The entry of an icon group with the largest picture and the most colours. Each entry: width, height
/// (0 for 256), colours, reserved, planes, bits a pixel, size, id.
fn best_entry(group: &[u8]) -> Result<&[u8]> {
    let count = u16_at(group, 4)? as usize;
    (0..count)
        .filter_map(|i| group.get(6 + i * 14..20 + i * 14))
        .max_by_key(|e| (if e[0] == 0 { 256 } else { e[0] as u32 }, u16::from_le_bytes([e[6], e[7]])))
        .context("the program's icon has no pictures")
}

/// An `.ico` file with one picture: its header, the entry (with the offset of the picture), the picture.
fn ico_of(entry: &[u8], picture: &[u8]) -> Vec<u8> {
    let mut ico = vec![0, 0, 1, 0, 1, 0];
    ico.extend_from_slice(&entry[..8]);
    ico.extend_from_slice(&(picture.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(picture);
    ico
}

/// The icon of a Windows program: the largest picture of its first icon group, with the most colours.
pub fn program_icon(read: ReadAt) -> Result<Picture> {
    let resources = Resources::open(read)?;
    let group = *resources.kind(RT_GROUP_ICON)?.first().context("the program has no icon")?;
    let best = best_entry(resources.resource(group)?)?;
    let id = u16::from_le_bytes([best[12], best[13]]) as u32;
    let icon = resources.kind(RT_ICON)?.into_iter().find(|(i, ..)| *i == Some(id)).context("an icon is missing")?;
    let ico = ico_of(best, resources.resource(icon)?);
    let image = image::load_from_memory_with_format(&ico, image::ImageFormat::Ico)
        .context("decoding the program's icon")?
        .into_rgba8();
    Ok(Picture { width: image.width(), height: image.height(), rgba: image.into_raw(), format: "Program icon" })
}

/// The icon of a program held in memory.
pub fn program_icon_of(data: &[u8]) -> Result<Picture> {
    program_icon(&mut |offset, len| {
        let start = usize::try_from(offset)?;
        Ok(data.get(start..start.saturating_add(len)).context("the program is cut short")?.to_vec())
    })
}

/// The icon of a program on disk; only its headers and resources are read.
pub fn program_icon_file(path: &std::path::Path) -> Result<Picture> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    program_icon(&mut |offset, len| {
        file.seek(SeekFrom::Start(offset))?;
        let mut data = vec![0; len];
        file.read_exact(&mut data).context("the program is cut short")?;
        Ok(data)
    })
}

#[cfg(test)]
mod tests;
