use super::*;

/// A picture of one colour, encoded in `format`.
fn encoded(width: u32, height: u32, colour: [u8; 4], format: image::ImageFormat) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba(colour));
    let mut out = Cursor::new(Vec::new());
    match format {
        image::ImageFormat::Jpeg => image::DynamicImage::ImageRgba8(image).into_rgb8().write_to(&mut out, format),
        _ => image.write_to(&mut out, format),
    }
    .unwrap();
    out.into_inner()
}

/// A 64-bit program whose only section holds one icon group with the pictures given (width, PNG data).
fn program(icons: &[(u8, Vec<u8>)]) -> Vec<u8> {
    const RVA: u32 = 0x1000;
    // Resource directories: root → type → name → language, for the group and for each icon.
    let dir = |entries: &[(u32, u32)]| {
        let mut d = vec![0u8; 12];
        d.extend_from_slice(&0u16.to_le_bytes());
        d.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for (id, to) in entries {
            d.extend_from_slice(&id.to_le_bytes());
            d.extend_from_slice(&to.to_le_bytes());
        }
        d
    };
    const SUB: u32 = 0x8000_0000;
    let n = icons.len() as u32;
    // Layout: root (16+16), icon type dir (16+8n), group type dir (16+8), then a language dir (24) per
    // resource, then a data entry (16) per resource, then the data.
    let icon_dir = 32;
    let group_dir = icon_dir + 16 + 8 * n;
    let langs = group_dir + 24;
    let entries = langs + 24 * (n + 1);
    let mut data_at = entries + 16 * (n + 1);
    let mut rsrc = dir(&[(RT_ICON, SUB | icon_dir), (RT_GROUP_ICON, SUB | group_dir)]);
    rsrc.extend(dir(&(0..n).map(|i| (i + 1, SUB | (langs + 24 * i))).collect::<Vec<_>>()));
    rsrc.extend(dir(&[(1, SUB | (langs + 24 * n))]));
    for i in 0..=n {
        rsrc.extend(dir(&[(1033, entries + 16 * i)]));
    }
    let mut group = vec![0, 0, 1, 0];
    group.extend_from_slice(&(icons.len() as u16).to_le_bytes());
    for (i, (width, png)) in icons.iter().enumerate() {
        group.extend_from_slice(&[*width, *width, 0, 0, 1, 0, 32, 0]);
        group.extend_from_slice(&(png.len() as u32).to_le_bytes());
        group.extend_from_slice(&(i as u16 + 1).to_le_bytes());
    }
    let blobs: Vec<&[u8]> = icons.iter().map(|(_, png)| png.as_slice()).chain([group.as_slice()]).collect();
    for blob in &blobs {
        rsrc.extend_from_slice(&(RVA + data_at).to_le_bytes());
        rsrc.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        rsrc.extend_from_slice(&[0; 8]);
        data_at += blob.len() as u32;
    }
    for blob in &blobs {
        rsrc.extend_from_slice(blob);
    }

    let mut exe = vec![0u8; 0x80];
    exe[..2].copy_from_slice(b"MZ");
    exe[60..64].copy_from_slice(&0x80u32.to_le_bytes());
    exe.extend_from_slice(b"PE\0\0");
    let mut coff = vec![0u8; 20];
    coff[2..4].copy_from_slice(&1u16.to_le_bytes());
    coff[16..18].copy_from_slice(&240u16.to_le_bytes());
    exe.extend(coff);
    let mut optional = vec![0u8; 240];
    optional[..2].copy_from_slice(&0x20bu16.to_le_bytes());
    optional[112 + 16..112 + 20].copy_from_slice(&RVA.to_le_bytes());
    optional[112 + 20..112 + 24].copy_from_slice(&(rsrc.len() as u32).to_le_bytes());
    exe.extend(optional);
    let mut section = vec![0u8; 40];
    section[..5].copy_from_slice(b".rsrc");
    section[8..12].copy_from_slice(&(rsrc.len() as u32).to_le_bytes());
    section[12..16].copy_from_slice(&RVA.to_le_bytes());
    section[16..20].copy_from_slice(&(rsrc.len() as u32).to_le_bytes());
    section[20..24].copy_from_slice(&0x200u32.to_le_bytes());
    exe.extend(section);
    exe.resize(0x200, 0);
    exe.extend(rsrc);
    exe
}

#[test]
fn pictures_are_known_by_their_extension() {
    for name in ["a.png", "B.JPG", "c.jpeg", "d.bmp", "e.gif", "f.tga", "g.webp", "h.ico"] {
        assert!(is_picture(name), "{name}");
    }
    assert!(!is_picture("a.dds") && !is_picture("png") && !is_picture("a.exe"));
    assert!(is_program("GTA5.EXE") && !is_program("a.dll"));
}

#[test]
fn every_format_is_decoded_to_rgba() {
    use image::ImageFormat::*;
    let cases = [
        ("a.png", Png, "PNG image"),
        ("a.bmp", Bmp, "Windows bitmap"),
        ("a.gif", Gif, "GIF image"),
        ("a.tga", Tga, "Targa image"),
        ("a.webp", WebP, "WebP image"),
        ("a.ico", Ico, "Windows icon"),
    ];
    for (name, format, called) in cases {
        let p = decode(name, &encoded(3, 2, [10, 200, 30, 255], format)).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!((p.width, p.height, p.format), (3, 2, called), "{name}");
        assert_eq!(&p.rgba[..4], [10, 200, 30, 255], "{name}");
        assert_eq!(p.rgba.len(), 24);
    }
    let jpeg = decode("a.jpg", &encoded(8, 8, [200, 0, 0, 255], Jpeg)).unwrap();
    assert_eq!((jpeg.width, jpeg.height, jpeg.format), (8, 8, "JPEG image"));
    assert!(jpeg.rgba[0] > 150 && jpeg.rgba[1] < 60);
}

#[test]
fn the_content_decides_the_format_not_the_name() {
    let png = encoded(1, 1, [1, 2, 3, 255], image::ImageFormat::Png);
    assert_eq!(decode("really.jpg", &png).unwrap().format, "PNG image");
    assert!(decode("a.png", b"not a picture").is_err());
    assert!(decode("a.txt", b"not a picture").is_err());
    assert!(decode("a.png", &png[..20]).is_err());
}

#[test]
fn the_icon_of_a_program_is_its_largest_picture() {
    let small = encoded(16, 16, [255, 0, 0, 255], image::ImageFormat::Png);
    let large = encoded(48, 48, [0, 0, 255, 255], image::ImageFormat::Png);
    let exe = program(&[(16, small), (48, large)]);
    let icon = program_icon_of(&exe).unwrap();
    assert_eq!((icon.width, icon.height, icon.format), (48, 48, "Program icon"));
    assert_eq!(&icon.rgba[..4], [0, 0, 255, 255]);

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/openrage-app-pictures");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("icon-{}.exe", std::process::id()));
    std::fs::write(&path, &exe).unwrap();
    assert_eq!(program_icon_file(&path).unwrap(), icon);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_program_without_an_icon_or_a_damaged_one_is_an_error() {
    assert!(program_icon_of(b"not a program at all, but long enough to hold a header of sixty-four bytes..").is_err());
    assert!(program_icon_of(b"MZ").is_err());
    let exe = program(&[(16, encoded(16, 16, [1, 1, 1, 255], image::ImageFormat::Png))]);
    // No resources at all.
    let mut none = exe.clone();
    none[0x80 + 24 + 112 + 16..0x80 + 24 + 112 + 24].fill(0);
    assert!(program_icon_of(&none).unwrap_err().to_string().contains("no resources"));
    // Cut in the middle of the resources.
    assert!(program_icon_of(&exe[..0x200 + 40]).is_err());
    // Not a program after the DOS header.
    let mut no_pe = exe.clone();
    no_pe[0x80] = b'X';
    assert!(program_icon_of(&no_pe).is_err());
    // An unknown kind of optional header.
    let mut odd = exe;
    odd[0x80 + 24] = 0;
    assert!(program_icon_of(&odd).is_err());
}
