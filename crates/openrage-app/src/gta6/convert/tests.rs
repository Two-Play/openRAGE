use super::*;

#[test]
fn files_for_other_games_and_of_other_kinds_are_taken_as_they_are() {
    let dir = std::env::temp_dir().join(format!("openrage-gta6-convert-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.xml");
    std::fs::write(&file, "<A />").unwrap();
    let (target, data) = read(&dir, "x.rpf/a.xml", &file).unwrap();
    assert_eq!((target.as_str(), data.as_slice()), ("x.rpf/a.xml", &b"<A />"[..]));
    assert!(read(&dir, "x.rpf/a.xml", &dir.join("missing.xml")).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
