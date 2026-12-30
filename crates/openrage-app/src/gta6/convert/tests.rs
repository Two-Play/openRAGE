use super::*;

#[test]
fn files_for_other_games_and_of_other_kinds_are_not_converted() {
    let dir = std::env::temp_dir().join(format!("openrage-gta6-convert-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.xml");
    std::fs::write(&file, "<A />").unwrap();
    assert_eq!(read(&dir, "x.rpf/a.xml", &file).unwrap(), ("x.rpf/a.xml".to_owned(), None));
    std::fs::remove_dir_all(&dir).unwrap();
}
