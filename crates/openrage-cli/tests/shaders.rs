//! `openrage shaders`: list a shader database and write the code of its shaders.

use std::process::Command;

fn openrage(args: &[&std::ffi::OsStr]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_openrage")).args(args).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned())
}

#[test]
fn shaders_are_listed_and_written() {
    let dir = std::env::temp_dir().join(format!("openrage-shaders-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("test.fxdb");
    let mut data = Vec::new();
    for (name, code) in [("a:VS_one", b"DXBCone"), ("PS_two", b"DXBCtwo")] {
        data.push(u8::try_from(name.len() + "_Wrapped\0".len()).unwrap());
        data.extend(format!("{name}_Wrapped\0").bytes());
        data.push(0x32);
        data.extend(u32::try_from(code.len()).unwrap().to_le_bytes());
        data.extend(code);
    }
    std::fs::write(&db, data).unwrap();

    let (ok, list) = openrage(&["shaders".as_ref(), db.as_os_str()]);
    assert!(ok);
    assert!(list.contains("0  a:VS_one") && list.contains("1  PS_two"), "{list}");

    let out = dir.join("out");
    let (ok, _) = openrage(&[
        "shaders".as_ref(),
        db.as_os_str(),
        "--name".as_ref(),
        "1".as_ref(),
        "--out".as_ref(),
        out.as_os_str(),
    ]);
    assert!(ok);
    assert_eq!(std::fs::read(out.join("PS_two_1.dxbc")).unwrap(), b"DXBCtwo");
    assert!(!out.join("aVS_one_0.dxbc").exists());

    std::fs::write(&db, b"not a database").unwrap();
    assert!(!openrage(&["shaders".as_ref(), db.as_os_str()]).0);
    std::fs::remove_dir_all(&dir).unwrap();
}
