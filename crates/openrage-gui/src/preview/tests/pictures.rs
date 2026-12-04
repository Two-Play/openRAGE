use super::super::*;
use crate::util::test_support::*;

fn value<'a>(meta: &'a Meta, key: &str) -> &'a str {
    meta.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).unwrap_or_default()
}

#[test]
fn a_picture_file_shows_its_format_its_size_and_the_picture() {
    let s = Scratch::new("preview-pictures");
    let png = rage_formats::png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]).unwrap();
    let path = s.write("shot.png", &png);
    let (meta, body, image) = load_preview(PreviewSource::DiskFile(path), None);
    assert_eq!((value(&meta, "Format"), value(&meta, "Size"), body.as_str()), ("PNG image", "2 × 1", ""));
    assert_eq!(image, Some((2, 1, vec![255, 0, 0, 255, 0, 255, 0, 255])));

    // A picture that is none says so instead of showing its bytes.
    let broken = s.write("broken.jpg", b"not a picture");
    let (meta, _, image) = load_preview(PreviewSource::DiskFile(broken), None);
    assert!(image.is_none() && !value(&meta, "Error").is_empty());
    let missing = s.path().join("gone.png");
    assert!(!value(&load_preview(PreviewSource::DiskFile(missing), None).0, "Error").is_empty());
}

#[test]
fn a_loose_dds_file_is_shown_as_a_texture() {
    let s = Scratch::new("preview-dds");
    let broken = s.write("a.dds", b"not a texture");
    let (meta, _, image) = load_preview(PreviewSource::DiskFile(broken), None);
    assert!(image.is_none() && !value(&meta, "Error").is_empty());
}

#[test]
fn a_program_without_an_icon_keeps_its_plain_preview() {
    let s = Scratch::new("preview-program");
    let path = s.write("tool.exe", b"MZ but nothing more");
    let (meta, body, image) = load_preview(PreviewSource::DiskFile(path), None);
    assert!(image.is_none() && value(&meta, "Icon").is_empty() && !body.is_empty());
}

#[test]
fn pictures_have_a_large_view() {
    for name in ["a.png", "a.JPG", "a.webp", "a.dds", "a.ytd"] {
        assert!(is_viewable(&item(name, ItemKind::File)), "{name}");
    }
    assert!(!is_viewable(&item("a.exe", ItemKind::File)) && !is_viewable(&item("a.txt", ItemKind::File)));
}
