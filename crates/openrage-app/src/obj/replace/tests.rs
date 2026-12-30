use std::fs;

use super::*;

mod xml;

/// An RPF8 archive (RDR2) with a plain entry table and one resource (a [`resource`] file).
fn archive(name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut out = 0x5250_4638u32.to_le_bytes().to_vec();
    out.extend(1u32.to_le_bytes());
    out.extend((name.len() as u32 + 1).to_le_bytes());
    out.extend(rage_rpf::rpf8::PLAINTEXT.to_le_bytes());
    out.extend([b'y', 0]);
    out.extend([0u8; 256]);
    let (hash, ext) = rage_rpf::rpf8::path_hash(name, 'y');
    let on_disk = (bytes.len() as u64).next_multiple_of(16);
    let first = u64::from(hash) | 0xFF << 40 | u64::from(ext) << 48 | 1 << 56;
    let second = on_disk >> 4 | (0x200u64 >> 4) << 28;
    // The last word of a resource holds its page flags: one system page of 16 bytes.
    for word in [first, second, 16] {
        out.extend(word.to_le_bytes());
    }
    out.resize(0x200, 0);
    out.extend(bytes);
    out.resize(0x200 + on_disk as usize, 0);
    out.extend(name.bytes().chain([0]));
    out
}

/// A resource file of one 16-byte system page filled with `fill`.
fn resource(fill: u8) -> Vec<u8> {
    let mut out = b"RSC8".to_vec();
    out.extend(162u32.to_le_bytes());
    out.extend(16u64.to_le_bytes());
    out.extend([fill; 16]);
    out
}

/// A folder for one test, under the build folder like the scratch folders of other tests.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp/openrage-obj-replace")
        .join(format!("{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn request<'a>(game_dir: &'a Path, vpath: &'a str, file: &'a Path) -> Request<'a> {
    Request {
        game_dir,
        keys: None,
        vpath,
        file,
        lods: &[],
        textures: true,
        shader: None,
        drawable: None,
        collision: None,
        donor: None,
        from_original: false,
        out_name: None,
    }
}

#[test]
fn a_changed_rdr2_file_is_replaced_again_and_the_original_can_still_be_read() {
    for ext in ["ydr", "ydd", "yft", "ybn"] {
        let game = scratch(&format!("mods-{ext}"));
        let name = format!("x.{ext}");
        fs::write(game.join("RDR2.exe"), b"").unwrap();
        fs::write(game.join("levels.rpf"), archive(&name, &resource(0))).unwrap();
        let vpath = format!("levels.rpf/{name}");
        for fill in [1, 2] {
            let new = Replacement { file: resource(fill), ..Default::default() };
            new.install(&game, None, &vpath, Path::new("new.obj")).unwrap();
            let changed = source(&game, None, &vpath, false).unwrap();
            assert_eq!((changed.rsc8, changed.resource.system), (Some(resource(fill)), vec![fill; 16]));
            // The game's own file is still there to start from.
            assert_eq!(source(&game, None, &vpath, true).unwrap().resource.system, vec![0; 16]);
        }
        install::undo_last(&game).unwrap();
        assert_eq!(source(&game, None, &vpath, false).unwrap().resource.system, vec![1; 16]);
        install::undo_last(&game).unwrap();
        assert_eq!(source(&game, None, &vpath, false).unwrap().resource.system, vec![0; 16]);
        // A file that only exists loose is its own template, and cannot be replaced in the game.
        let loose = format!("loose.{ext}");
        fs::write(game.join(&loose), resource(7)).unwrap();
        assert_eq!(source(&game, None, &loose, true).unwrap().resource.system, vec![7; 16]);
        assert!(build(&request(&game, &loose, Path::new("new.obj"))).is_err());
        fs::remove_dir_all(&game).unwrap();
    }
}

#[test]
fn what_does_not_apply_is_refused() {
    let gta5 = |vpath: &str| Source {
        vpath: vpath.to_owned(),
        resource: Resource { version: 165, system: Vec::new(), graphics: Vec::new() },
        flags: None,
        rsc8: None,
    };
    let rdr2 = |vpath: &str| Source { rsc8: Some(Vec::new()), ..gta5(vpath) };
    let gta4 = |vpath: &str| Source { flags: Some(0), ..gta5(vpath) };
    let (dir, file) = (Path::new(""), Path::new("a.obj"));
    let col = Path::new("c.obj");
    let four: &'static [PathBuf] = vec![PathBuf::from("l.obj"); 4].leak();
    let refused = |source: Source, change: &dyn Fn(&mut Request)| {
        let mut r = request(dir, &source.vpath, file);
        change(&mut r);
        let collision = matches!(ext_of(&source.vpath).as_str(), "ybn" | "wbn" | "wbd");
        check(&r, &source, collision).is_err()
    };
    assert!(!refused(gta5("a.ydr"), &|r| r.collision = Some(col)));
    assert!(!refused(gta4("a.wft"), &|r| r.collision = Some(col)));
    assert!(refused(gta4("a.wdr"), &|r| r.collision = Some(col)));
    assert!(refused(gta5("a.yft"), &|r| r.collision = Some(col)));
    assert!(refused(rdr2("a.ydr"), &|r| r.collision = Some(col)));
    assert!(refused(gta5("a.ydr"), &|r| r.drawable = Some("x")));
    assert!(!refused(rdr2("a.ydd"), &|r| r.drawable = Some("x")));
    assert!(refused(gta5("a.ydr"), &|r| r.lods = four));
    assert!(refused(gta5("a.ybn"), &|r| r.lods = &four[..1]));
    assert!(refused(gta5("a.ybn"), &|r| r.donor = Some("d")));
    assert!(!refused(rdr2("a.ybn"), &|r| r.donor = Some("d")));
    assert!(refused(gta5("a.ytd"), &|_| {}));
}

#[test]
fn files_of_an_export_are_found_beside_it() {
    let dir = scratch("siblings");
    for name in ["a.glb", "a.obj", "a_lod1.obj", "a_lod2.obj", "a_collision.obj", "b.obj", "b_lod2.obj"] {
        fs::write(dir.join(name), b"").unwrap();
    }
    assert_eq!(sibling_levels(&dir.join("a.obj")), [dir.join("a_lod1.obj"), dir.join("a_lod2.obj")]);
    assert_eq!(sibling_collision(&dir.join("a.obj")), Some(dir.join("a_collision.obj")));
    // A level that is missing ends them.
    assert!(sibling_levels(&dir.join("b.obj")).is_empty());
    assert!(sibling_levels(&dir.join("a.glb")).is_empty());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_changed_picture_of_dirt_is_noticed() {
    let own = rage_formats::ydr_write::texture_from_rgba("Decal", 4, 4, &[255, 0, 0, 255].repeat(16)).unwrap();
    let dirt = [("decal".to_owned(), [1.0, 0.0, 0.0], &own)];
    let picture = |name: &str, alpha: u8| files::Picture {
        name: name.into(),
        width: 4,
        height: 4,
        rgba: [255, 255, 255, alpha].repeat(16),
        colour_only: false,
    };
    assert!(!is_edited_dirt(&picture("decal_dirt_1_0_0", 255), &dirt));
    assert!(is_edited_dirt(&picture("decal_dirt_1_0_0", 100), &dirt));
    // Another picture that only sounds like it.
    assert!(!is_edited_dirt(&picture("road_dirt_1", 100), &dirt));
}
