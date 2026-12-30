use super::*;

/// A made-up game folder of GTA VI and a place for packs beside it.
struct Folders(PathBuf);

impl Folders {
    fn new(name: &str) -> Folders {
        let dir = std::env::temp_dir().join(format!("openrage-gta6-pack-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("game/pack")).unwrap();
        let archive = super::super::install::tests::archive(&[b"the first text"]);
        fs::write(dir.join("game/common.rpf"), archive).unwrap();
        Folders(dir)
    }

    fn game(&self) -> PathBuf {
        self.0.join("game")
    }

    fn write(&self, rel: &str, data: &[u8]) {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        fs::read(self.0.join(rel)).ok()
    }
}

impl Drop for Folders {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_pack_brings_the_same_files_back_and_is_one_step() {
    for name in ["mine.zip", "mine"] {
        let f = Folders::new(name);
        f.write("game/mods/text/a.txt", b"one");
        f.write("game/mods/text/b.txt", b"two");
        let pack = f.0.join(name);
        assert_eq!(export(&f.game(), &pack).unwrap(), 2);
        fs::remove_dir_all(f.game().join("mods")).unwrap();
        assert_eq!(install(&f.game(), &pack).unwrap(), 2);
        assert_eq!(f.read("game/mods/text/a.txt").unwrap(), b"one");
        assert_eq!(f.read("game/mods/text/b.txt").unwrap(), b"two");
        crate::install::undo_last(&f.game()).unwrap();
        assert!(rage_mods::scan(&f.game()).is_empty(), "one undo takes the whole pack back");
    }
}

#[test]
fn nothing_is_replaced_by_an_export() {
    let f = Folders::new("full");
    assert!(export(&f.game(), &f.0.join("x.zip")).is_err(), "no changes yet");
    f.write("game/mods/a.txt", b"one");
    f.write("full/other.txt", b"mine");
    assert!(export(&f.game(), &f.0.join("full")).is_err());
    assert!(export(&f.game(), &f.game().join("mods/new")).is_err());
    assert_eq!(fs::read_dir(f.0.join("full")).unwrap().count(), 1);
}

#[test]
fn a_pack_with_one_bad_file_installs_nothing() {
    let f = Folders::new("bad");
    f.write("pack/mods/good.txt", b"good");
    f.write("pack/mods/nowhere.rpf/a.txt", b"bad");
    assert!(install(&f.game(), &f.0.join("pack")).is_err());
    assert!(!f.game().join("mods").exists());

    // A path that leads out of the folder.
    let file = File::create(f.0.join("evil.zip")).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    zip.start_file("../evil.txt", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(b"x").unwrap();
    zip.finish().unwrap();
    assert!(install(&f.game(), &f.0.join("evil.zip")).is_err());
    assert!(!f.0.join("evil.txt").exists());
}

#[test]
fn a_loose_file_that_is_refused_is_found_before_the_first_is_written() {
    let f = Folders::new("pool");
    f.write("pack/a.txt", b"good");
    f.write("pack/pools/a.ttpf", b"a whole pool");
    let error = install(&f.game(), &f.0.join("pack")).unwrap_err().to_string();
    assert!(error.contains("texture pools are not copied"), "{error}");
    assert!(!f.game().join("mods").exists());
}

#[test]
fn a_pack_that_cannot_be_written_whole_says_so() {
    let f = Folders::new("half");
    f.write("pack/a.txt", b"good");
    f.write("pack/b/c.txt", b"no room");
    // A file where the pack needs a folder.
    f.write("game/mods/b", b"in the way");
    let error = format!("{:#}", install(&f.game(), &f.0.join("pack")).unwrap_err());
    assert!(error.contains("Undo takes back those that were"), "{error}");
    assert_eq!(f.read("game/mods/a.txt").unwrap(), b"good");
    crate::install::undo_last(&f.game()).unwrap();
    assert!(f.read("game/mods/a.txt").is_none());
}
