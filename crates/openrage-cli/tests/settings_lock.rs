//! Several `openrage` processes changing the settings at once: none may lose the change of another.
//! Unix only: the `dirs` crate ignores the environment on Windows, so the config folder cannot be redirected.
#![cfg(unix)]

mod common;

use std::process::{Child, Stdio};

use common::{Sandbox, path_str, write};

/// Enabled at once, each a change of its own item of the plugin list. Few enough that none has to wait longer
/// for the lock than a save waits before it goes on without it.
const PLUGINS: usize = 8;
const ROUNDS: usize = 10;

fn plugin_id(n: usize) -> String {
    format!("demo{n}")
}

fn with_plugins() -> Sandbox {
    let s = Sandbox::new();
    for n in 0..PLUGINS {
        let id = plugin_id(n);
        let manifest = format!(
            "id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\napi = \"0.3\"\ndescription = \"d\"\n\
             permissions = [\"read-game\"]\n"
        );
        let dir = s.app_config().join("plugins").join(&id);
        write(&dir.join("plugin.toml"), manifest.as_bytes());
        write(&dir.join("plugin.wasm"), b"not a component");
    }
    s
}

fn start(s: &Sandbox, args: &[&str]) -> Child {
    s.command().args(args).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().expect("run openrage")
}

/// Waits for every process; returns what they warned about.
fn finish(children: Vec<Child>) -> String {
    let mut warnings = String::new();
    for child in children {
        let out = child.wait_with_output().expect("wait for openrage");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "openrage failed: {stderr}");
        warnings.push_str(&stderr);
    }
    warnings
}

#[test]
fn processes_changing_different_settings_at_once_lose_nothing() {
    let s = with_plugins();
    let list = s.path("names.txt");
    write(&list, b"levels/gta6/example.rpf\n");
    let list = path_str(&list);
    let settings = s.app_config().join("settings.conf");
    for round in 0..ROUNDS {
        let _ = std::fs::remove_file(&settings);
        let mut children = vec![start(&s, &["gta6-names", "--list", &list])];
        children.extend((0..PLUGINS).map(|n| start(&s, &["plugin", "enable", &plugin_id(n), "--yes"])));
        let warnings = finish(children);

        let text = std::fs::read_to_string(&settings).expect("settings were written");
        let lines: Vec<&str> = text.lines().collect();
        let mut expected = vec![format!("gta6_names={list}")];
        expected.extend((0..PLUGINS).map(|n| format!("plugin={}:read-game", plugin_id(n))));
        for line in &expected {
            assert!(lines.contains(&line.as_str()), "round {round}: {line} is lost\n{text}\n{warnings}");
        }
        assert_eq!(lines.len(), expected.len(), "round {round}: {text}");
    }
    // The program reads the file as its own.
    let out = s.run_without_game(&["plugin", "list"]).success();
    assert_eq!(out.lines().iter().filter(|l| l.contains(" enabled ")).count(), PLUGINS, "{}", out.stdout);
}
