use super::*;

fn v(s: &str) -> Version {
    Version::parse(s).unwrap_or_else(|| panic!("{s} is a version"))
}

#[test]
fn versions_are_read_with_or_without_v_and_pre_release() {
    assert_eq!(v("v0.8.0"), Version { major: 0, minor: 8, patch: 0, pre: None });
    assert_eq!(v("1.2"), Version { major: 1, minor: 2, patch: 0, pre: None });
    assert_eq!(v("0.8.0-beta.2+build.5").pre.as_deref(), Some("beta.2"));
    for bad in ["", "v", "nightly", "1.2.3.4", "1.x.0", "1.2.3-"] {
        assert_eq!(Version::parse(bad), None, "{bad}");
    }
    assert_eq!(v("v0.8.0-rc.1").to_string(), "0.8.0-rc.1");
    assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
}

#[test]
fn versions_are_ordered_like_semver() {
    let ordered = [
        "0.7.0",
        "0.7.1",
        "0.8.0-alpha",
        "0.8.0-alpha.1",
        "0.8.0-beta",
        "0.8.0-beta.2",
        "0.8.0-beta.10",
        "0.8.0-rc.1",
        "0.8.0",
        "0.10.0",
        "1.0.0",
    ];
    for pair in ordered.windows(2) {
        assert!(v(pair[0]) < v(pair[1]), "{} < {}", pair[0], pair[1]);
    }
}

const ANSWER: &str = r#"[
  {"tag_name": "v0.9.0-beta.1", "draft": false, "prerelease": true, "html_url": "https://example.test/b", "body": "beta",
   "assets": []},
  {"tag_name": "v0.8.0", "draft": false, "prerelease": false, "html_url": "https://example.test/a", "body": "notes",
   "assets": [
     {"name": "openrage-v0.8.0-linux-x86_64.tar.gz", "browser_download_url": "https://example.test/l", "size": 10},
     {"name": "openrage-v0.8.0-windows-x86_64.zip", "browser_download_url": "https://example.test/w", "size": 11},
     {"name": "openrage-v0.8.0-macos-arm64.tar.gz", "browser_download_url": "https://example.test/m", "size": 12},
     {"name": "openrage-v0.8.0-x86_64.AppImage", "browser_download_url": "https://example.test/ai", "size": 13},
     {"name": "SHA256SUMS.txt", "browser_download_url": "https://example.test/s", "size": 1}
   ]},
  {"tag_name": "v9.9.9", "draft": true, "assets": []},
  {"tag_name": "nightly", "draft": false, "assets": []},
  {"tag_name": "v0.6.0", "draft": false, "prerelease": false, "assets": []}
]"#;

#[test]
fn github_answer_is_read_without_drafts_and_odd_tags() {
    let list = parse_releases(ANSWER).unwrap();
    let tags: Vec<&str> = list.iter().map(|r| r.tag.as_str()).collect();
    assert_eq!(tags, ["v0.9.0-beta.1", "v0.8.0", "v0.6.0"]);
    let r = &list[1];
    assert!(!r.prerelease);
    assert_eq!((r.page.as_str(), r.notes.as_str(), r.assets.len()), ("https://example.test/a", "notes", 5));
    assert_eq!(r.assets[0].size, 10);
    assert!(list[0].prerelease);
    assert!(parse_releases("{\"message\": \"rate limited\"}").is_err());
}

#[test]
fn the_newest_release_above_the_running_one_is_offered() {
    let list = parse_releases(ANSWER).unwrap();
    assert_eq!(newest(&list, &v("0.7.0"), false).map(|r| r.tag.as_str()), Some("v0.8.0"));
    assert_eq!(newest(&list, &v("0.7.0"), true).map(|r| r.tag.as_str()), Some("v0.9.0-beta.1"));
    assert!(newest(&list, &v("0.8.0"), false).is_none());
    assert!(newest(&list, &v("0.9.0"), true).is_none());
    // A pre-release of the coming version is behind its release.
    assert_eq!(newest(&list, &v("0.8.0-rc.1"), false).map(|r| r.tag.as_str()), Some("v0.8.0"));
}

#[test]
fn checksums_are_found_by_file_name() {
    let a = "a".repeat(64);
    let b = "B".repeat(64);
    let sums = format!("{a}  openrage-v0.8.0-linux-x86_64.tar.gz\n{b} *openrage-v0.8.0-windows-x86_64.zip\nshort  x\n");
    assert_eq!(expected_hash(&sums, "openrage-v0.8.0-linux-x86_64.tar.gz"), Some(a));
    assert_eq!(expected_hash(&sums, "openrage-v0.8.0-windows-x86_64.zip"), Some("b".repeat(64)));
    assert_eq!(expected_hash(&sums, "x"), None);
    assert_eq!(expected_hash(&sums, "missing"), None);
}

#[test]
fn flatpak_and_own_builds_are_only_told() {
    let list = parse_releases(ANSWER).unwrap();
    let r = &list[1];
    assert!(installable(r, &Install::Flatpak).unwrap_err().contains("Flatpak"));
    assert!(installable(r, &Install::Unmanaged).unwrap_err().contains("built from source"));
    if archive_name("v0.8.0").is_some() {
        let asset = installable(r, &Install::Folder(PathBuf::from("/x"))).unwrap();
        assert!(asset.name.starts_with("openrage-v0.8.0-"));
        assert!(installable(&list[2], &Install::Folder(PathBuf::from("/x"))).unwrap_err().contains("v0.6.0"));
    }
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        let asset = installable(r, &Install::AppImage(PathBuf::from("/x.AppImage"))).unwrap();
        assert_eq!(asset.url, "https://example.test/ai");
    }
}

fn temp(name: &str) -> PathBuf {
    // Below the workspace's target folder, not the shared temporary folder.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp/openrage-app-tests")
        .join(format!("update-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes the files a release folder needs, with `text` in each.
fn release_files(dir: &Path, text: &str) {
    fs::create_dir_all(dir.join("plugins/strings")).unwrap();
    for f in
        ["NOTICE.md", "THIRD_PARTY_LICENSES.md", &exe("openrage"), &exe("openrage-gui"), "plugins/strings/plugin.toml"]
    {
        fs::write(dir.join(f), text).unwrap();
    }
}

#[test]
fn an_unpacked_release_replaces_the_installed_files_and_keeps_others() {
    let root = temp("replace");
    let installed = root.join("installed");
    release_files(&installed, "old");
    fs::create_dir_all(installed.join("plugins/mine")).unwrap();
    fs::write(installed.join("plugins/mine/plugin.toml"), "mine").unwrap();
    assert!(is_release_folder(&installed));

    // A .tar.gz as the release workflow makes it: one folder inside.
    let src = root.join("src/openrage-v9.0.0-linux-x86_64");
    release_files(&src, "new");
    let archive = root.join("openrage-v9.0.0-linux-x86_64.tar.gz");
    {
        let gz = flate2::write::GzEncoder::new(fs::File::create(&archive).unwrap(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        tar.append_dir_all("openrage-v9.0.0-linux-x86_64", &src).unwrap();
        tar.into_inner().unwrap().finish().unwrap();
    }
    let unpacked = root.join("unpacked");
    unpack(&archive, &unpacked).unwrap();
    let top = single_folder(&unpacked).unwrap();
    replace_tree(&top, &installed).unwrap();

    for f in ["NOTICE.md", &exe("openrage-gui"), "plugins/strings/plugin.toml"] {
        assert_eq!(fs::read_to_string(installed.join(f)).unwrap(), "new", "{f}");
    }
    assert_eq!(fs::read_to_string(installed.join("plugins/mine/plugin.toml")).unwrap(), "mine");
    remove_old_files(&installed);
    let left: Vec<_> = walk(&installed).into_iter().filter(|p| p.to_string_lossy().ends_with(OLD_SUFFIX)).collect();
    assert!(left.is_empty(), "{left:?}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn an_archive_that_is_not_a_release_is_refused() {
    let root = temp("refuse");
    fs::create_dir_all(root.join("a")).unwrap();
    fs::create_dir_all(root.join("b")).unwrap();
    assert!(single_folder(&root).is_err());
    fs::remove_dir_all(root.join("b")).unwrap();
    assert!(single_folder(&root).is_err(), "a folder without the programs");
    let _ = fs::remove_dir_all(&root);
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            out.extend(walk(&e.path()));
        } else {
            out.push(e.path());
        }
    }
    out
}

/// Downloads a real release from GitHub and installs it into a scratch
/// folder and over a scratch AppImage (`cargo test -- --ignored`, needs the network).
#[test]
#[ignore = "downloads a release from GitHub"]
fn a_published_release_installs_into_a_folder_and_over_an_appimage() {
    let list = releases(None).unwrap();
    let release = list
        .iter()
        .find(|r| !r.prerelease && archive_name(&r.tag).is_some_and(|n| r.assets.iter().any(|a| a.name == n)))
        .expect("a stable release");
    let root = temp("published");
    let folder = root.join("folder");
    release_files(&folder, "old");
    let mut calls = 0;
    install(release, &Install::Folder(folder.clone()), &mut |_, _| calls += 1).unwrap();
    assert!(calls > 0);
    assert_ne!(fs::read(folder.join(exe("openrage-gui"))).unwrap(), b"old");
    assert!(folder.join("plugins").is_dir());
    assert!(!folder.join(STAGING).exists());
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        let appimage = root.join("OpenRAGE.AppImage");
        fs::write(&appimage, "old").unwrap();
        install(release, &Install::AppImage(appimage.clone()), &mut |_, _| {}).unwrap();
        assert!(fs::read(&appimage).unwrap().starts_with(b"\x7fELF"));
    }
    let _ = fs::remove_dir_all(&root);
}
