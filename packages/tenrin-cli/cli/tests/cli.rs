//! End-to-end tests: run the real `tenrin` binary against temporary
//! directories.

use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use tempfile::TempDir;

/// A sandbox: fake /usr/share/tenrin and empty XDG dirs.
struct Sandbox {
    root: TempDir,
}

impl Sandbox {
    fn new() -> Self {
        let root = TempDir::new().unwrap();
        fs::create_dir_all(root.path().join("share")).unwrap();
        Self { root }
    }
    fn share(&self) -> PathBuf {
        self.root.path().join("share")
    }
    fn data(&self) -> PathBuf {
        self.root.path().join("data/tenrin")
    }
    fn state(&self) -> PathBuf {
        self.root.path().join("state/tenrin")
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_tenrin"))
            .args(args)
            .env("HOME", self.root.path())
            .env("TENRIN_SHARE_DIR", self.share())
            .env("XDG_DATA_HOME", self.root.path().join("data"))
            .env("XDG_STATE_HOME", self.root.path().join("state"))
            .env("XDG_CACHE_HOME", self.root.path().join("cache"))
            .env("XDG_CONFIG_HOME", self.root.path().join("config"))
            .env("TENRIN_PCI_DEVICES", self.root.path().join("pci"))
            .env_remove("HYPRLAND_INSTANCE_SIGNATURE")
            .output()
            .unwrap()
    }
    fn json(&self, args: &[&str]) -> (bool, Value) {
        let out = self.run(args);
        let value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
            panic!(
                "stdout was not JSON ({e}): {}\nstderr: {}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            )
        });
        (out.status.success(), value)
    }
    fn add_migration(&self, name: &str, body: &str) {
        let dir = self.share().join("migrations");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(name),
            format!("#!/usr/bin/env bash\nset -euo pipefail\n{body}\n"),
        )
        .unwrap();
    }
}

#[test]
fn text_size_writes_foot_override_and_keeps_other_settings() {
    let sb = Sandbox::new();
    assert_eq!(sb.json(&["text-size", "--json"]).1["text_size"], 16);
    fs::create_dir_all(sb.state()).unwrap();
    fs::write(sb.state().join("appearance"), "reduce_motion=yes\n").unwrap();
    let (ok, set) = sb.json(&["text-size", "14", "--no-reload", "--json"]);
    assert!(ok);
    assert_eq!(set["text_size"], 14);
    assert_eq!(sb.json(&["text-size", "--json"]).1["text_size"], 14);
    assert_eq!(
        fs::read_to_string(sb.state().join("appearance")).unwrap(),
        "reduce_motion=yes\ntext_size=14\n"
    );
    let foot = fs::read_to_string(sb.data().join("current/foot-text-size.ini")).unwrap();
    assert!(
        foot.contains("size=10.5\n") && foot.contains("line-height=15\n"),
        "{foot}"
    );
    assert!(!sb.run(&["text-size", "13"]).status.success());
    // Old dark/light-only commands are retired in favour of Noctalia.
    assert!(!sb.run(&["mode"]).status.success());
    assert!(!sb.run(&["wallpaper"]).status.success());
}

#[test]
fn the_clipboard_history_keeps_what_it_should() {
    use std::os::unix::fs::PermissionsExt;
    let sb = Sandbox::new();
    let store = |state: &str, data: &[u8], args: &[&str]| {
        use std::io::Write;
        let mut child = Command::new(env!("CARGO_BIN_EXE_tenrin"))
            .args(["clipboard", "store"])
            .args(args)
            .env("HOME", sb.root.path())
            .env("XDG_STATE_HOME", sb.root.path().join("state"))
            .env("CLIPBOARD_STATE", state)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // One that isn't wanted is never read, so this may fail.
        let _ = child.stdin.take().unwrap().write_all(data);
        assert!(child.wait().unwrap().success());
    };
    let texts = || -> Vec<String> {
        let (_, v) = sb.json(&["clipboard", "--json"]);
        let copies = v["copies"].as_array().unwrap();
        copies
            .iter()
            .map(|c| c["preview"].as_str().unwrap().to_string())
            .collect()
    };
    store("data", b"one\n  two", &[]);
    store("data", b"three", &[]);
    store("sensitive", b"hunter2", &[]);
    store("clear", b"", &[]);
    store("data", b"   \n", &[]);
    assert_eq!(texts(), ["three", "one two"]);
    // The same again moves to the top, once.
    store("data", b"one\n  two", &[]);
    assert_eq!(texts(), ["one two", "three"]);
    store("data", b"not really a picture", &["--picture"]);
    let (_, v) = sb.json(&["clipboard", "--json"]);
    assert_eq!(v["copies"][0]["kind"], "picture");
    let dir = sb.state().join("clipboard");
    assert_eq!(
        fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    // Off keeps nothing more, and only names in the history are taken.
    sb.run(&["clipboard", "off"]);
    store("data", b"four", &[]);
    assert_eq!(texts().len(), 3);
    fs::write(sb.state().join("mine.txt"), "keep").unwrap();
    assert!(!sb
        .run(&["clipboard", "delete", "../mine.txt"])
        .status
        .success());
    let id = v["copies"][1]["id"].as_str().unwrap().to_string();
    assert!(sb.run(&["clipboard", "delete", &id]).status.success());
    assert_eq!(texts(), ["", "three"]);
    sb.run(&["clipboard", "clear"]);
    assert!(texts().is_empty());
    assert!(sb.state().join("mine.txt").exists());
}

#[test]
fn clipboard_history_deduplicates_concurrent_stores_and_skips_bitwarden() {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    let sb = Sandbox::new();
    let bin = sb.root.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let hyprctl = bin.join("hyprctl");
    let path_env = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let write_hyprctl = |class: &str| {
        fs::write(
            &hyprctl,
            format!(
                "#!/bin/sh\nprintf '{{\"class\":\"{class}\",\"initialClass\":\"{class}\"}}\\n'\n"
            ),
        )
        .unwrap();
        fs::set_permissions(&hyprctl, fs::Permissions::from_mode(0o755)).unwrap();
    };

    // Eight concurrent stores of the exact same copy must leave only one entry.
    write_hyprctl("foot");
    let mut children = Vec::new();
    for _ in 0..8 {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tenrin"))
            .args(["clipboard", "store"])
            .env("HOME", sb.root.path())
            .env("XDG_STATE_HOME", sb.root.path().join("state"))
            .env("CLIPBOARD_STATE", "data")
            .env("HYPRLAND_INSTANCE_SIGNATURE", "test")
            .env("PATH", &path_env)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(b"same copy");
        children.push(child);
    }
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }

    // Copies while Bitwarden is focused are skipped even without CLIPBOARD_STATE=sensitive.
    write_hyprctl("Bitwarden");
    let mut child = Command::new(env!("CARGO_BIN_EXE_tenrin"))
        .args(["clipboard", "store"])
        .env("HOME", sb.root.path())
        .env("XDG_STATE_HOME", sb.root.path().join("state"))
        .env("CLIPBOARD_STATE", "data")
        .env("HYPRLAND_INSTANCE_SIGNATURE", "test")
        .env("PATH", &path_env)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(b"s3cr3t-vault-pass");
    assert!(child.wait().unwrap().success());

    let (_, v) = sb.json(&["clipboard", "--json"]);
    let copies = v["copies"].as_array().unwrap();
    let previews: Vec<&str> = copies
        .iter()
        .map(|c| c["preview"].as_str().unwrap())
        .collect();
    assert_eq!(previews, ["same copy"]);
}

#[test]
fn reminders_are_set_listed_and_cancelled() {
    let sb = Sandbox::new();
    let count = |v: &Value| v["reminders"].as_array().unwrap().len();
    assert_eq!(count(&sb.json(&["reminder", "--json"]).1), 0);
    let (ok, set) = sb.json(&["reminder", "--json", "2", "weeks", "Renew", "the domain"]);
    assert!(ok, "{set}");
    assert_eq!(set["set"]["what"], "Renew the domain");
    sb.run(&["reminder", "30", "minutes", "Oven"]);
    // Soonest first, and nothing is due yet.
    let (_, list) = sb.json(&["reminder", "--json"]);
    assert_eq!(list["reminders"][0]["what"], "Oven");
    assert_eq!(count(&sb.json(&["reminder", "due", "--json"]).1), 2);
    let file = sb.root.path().join("config/tenrin/reminders");
    let text = fs::read_to_string(&file).unwrap();
    let line = text.lines().find(|l| l.ends_with("= Oven")).unwrap();
    assert!(sb.run(&["reminder", "cancel", line]).status.success());
    assert!(!sb.run(&["reminder", "cancel", "2"]).status.success());
    assert!(!sb.run(&["reminder", "soon"]).status.success());
    assert!(sb.run(&["reminder", "cancel", "1"]).status.success());
    assert_eq!(count(&sb.json(&["reminder", "--json"]).1), 0);
    // The heading stays.
    assert!(fs::read_to_string(&file)
        .unwrap()
        .starts_with("# Your reminders"));
}

#[test]
fn doctor_checks_the_theme() {
    let sb = Sandbox::new();
    let status = |sb: &Sandbox| {
        let (_, v) = sb.json(&["doctor", "--json"]);
        let checks = v.as_array().unwrap().clone();
        checks.iter().find(|c| c["name"] == "theme").unwrap()["status"].clone()
    };
    assert_eq!(status(&sb), "warn");
    let noctalia_dir = sb.root.path().join("config/noctalia");
    fs::create_dir_all(&noctalia_dir).unwrap();
    fs::write(noctalia_dir.join("00-tenrin.toml"), "[theme]\n").unwrap();
    assert_eq!(status(&sb), "fail");
    let theme_dir = sb.data().join("current/theme");
    fs::create_dir_all(&theme_dir).unwrap();
    fs::write(theme_dir.join("hyprland.lua"), "-- theme\n").unwrap();
    assert_eq!(status(&sb), "ok");
}

/// A fake PCI device, as the kernel lists it in /sys/bus/pci/devices.
fn add_pci(sb: &Sandbox, slot: &str, class: &str, vendor: &str) {
    let dir = sb.root.path().join("pci").join(slot);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("class"), format!("{class}\n")).unwrap();
    fs::write(dir.join("vendor"), format!("{vendor}\n")).unwrap();
}

#[test]
fn doctor_lists_gpus_and_their_settings() {
    let sb = Sandbox::new();
    let find = |v: &Value, name: &str| -> Value {
        v.as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .cloned()
            .unwrap_or_else(|| panic!("no {name} check"))
    };

    // No graphics chip and no settings file yet: warnings, not failures.
    let (_, v) = sb.json(&["doctor", "--json"]);
    assert_eq!(find(&v, "gpu")["status"], "warn");
    assert_eq!(find(&v, "gpu settings")["status"], "warn");

    // A hybrid laptop: Intel and NVIDIA, plus NVIDIA's sound chip, which
    // isn't a graphics chip and must not count.
    add_pci(&sb, "0000:00:02.0", "0x030000", "0x8086");
    add_pci(&sb, "0000:01:00.0", "0x030200", "0x10de");
    add_pci(&sb, "0000:01:00.1", "0x040300", "0x10de");
    fs::create_dir_all(sb.state()).unwrap();
    fs::write(
        sb.state().join("gpu.env"),
        "# Found: Intel\n\n# why\nGSK_RENDERER=gl\n\n# why\nNVD_BACKEND=direct\n",
    )
    .unwrap();
    let (_, v) = sb.json(&["doctor", "--json"]);
    let gpu = find(&v, "gpu");
    assert_eq!(gpu["status"], "ok");
    assert_eq!(gpu["detail"], "Intel + NVIDIA");
    let settings = find(&v, "gpu settings");
    assert_eq!(settings["status"], "ok");
    assert!(
        settings["detail"]
            .as_str()
            .unwrap()
            .starts_with("GSK_RENDERER, NVD_BACKEND"),
        "{settings}"
    );

    // A computer that needs nothing.
    fs::write(sb.state().join("gpu.env"), "# No GPU settings needed\n").unwrap();
    let (_, v) = sb.json(&["doctor", "--json"]);
    assert_eq!(find(&v, "gpu settings")["detail"], "none needed");
}

#[test]
fn migrations_run_once_in_order() {
    let sb = Sandbox::new();
    let log = sb.root.path().join("log");
    let l = log.display();
    sb.add_migration("1765000002-second.sh", &format!("echo second >> {l}"));
    sb.add_migration("1765000001-first.sh", &format!("echo first >> {l}"));
    sb.add_migration("not-a-migration.sh", &format!("echo never >> {l}"));

    let (ok, v) = sb.json(&["update", "--skip-packages", "--no-restore-point", "--json"]);
    assert!(ok, "{v}");
    assert_eq!(
        v["migrations"]["ran"],
        serde_json::json!(["1765000001-first.sh", "1765000002-second.sh"])
    );
    assert_eq!(
        v["migrations"]["invalid"],
        serde_json::json!(["not-a-migration.sh"])
    );
    assert_eq!(fs::read_to_string(&log).unwrap(), "first\nsecond\n");

    // Second run: nothing to do.
    let (ok, v) = sb.json(&["update", "--skip-packages", "--no-restore-point", "--json"]);
    assert!(ok);
    assert_eq!(v["migrations"]["ran"], serde_json::json!([]));
    assert_eq!(v["migrations"]["already_done"], 2);
    assert_eq!(fs::read_to_string(&log).unwrap(), "first\nsecond\n");
}

#[test]
fn failed_migration_stops_and_is_retried_next_time() {
    let sb = Sandbox::new();
    let flag = sb.root.path().join("fixed");
    sb.add_migration("1765000001-ok.sh", "true");
    sb.add_migration(
        "1765000002-flaky.sh",
        &format!("test -e {}", flag.display()),
    );
    sb.add_migration("1765000003-after.sh", "true");

    let (ok, v) = sb.json(&["update", "--skip-packages", "--no-restore-point", "--json"]);
    assert!(!ok);
    assert!(v["error"].as_str().unwrap().contains("1765000002-flaky.sh"));
    let done = fs::read_to_string(sb.state().join("migrations.done")).unwrap();
    assert_eq!(done, "1765000001-ok.sh\n");

    fs::write(&flag, "").unwrap();
    let (ok, v) = sb.json(&["update", "--skip-packages", "--no-restore-point", "--json"]);
    assert!(ok, "{v}");
    assert_eq!(
        v["migrations"]["ran"],
        serde_json::json!(["1765000002-flaky.sh", "1765000003-after.sh"])
    );
}

#[test]
fn dry_run_changes_nothing() {
    let sb = Sandbox::new();
    sb.add_migration("1765000001-first.sh", "true");
    let (ok, v) = sb.json(&["update", "--dry-run", "--json"]);
    assert!(ok, "{v}");
    assert_eq!(v["packages"], "planned");
    assert_eq!(v["snapshot"], Value::Null);
    assert_eq!(
        v["migrations"]["ran"],
        serde_json::json!(["1765000001-first.sh"])
    );
    assert!(!sb.state().join("migrations.done").exists());
}

/// Run `tenrin keybinds` with a stand-in `hyprctl` first on PATH, which
/// prints `stdout` and exits with `code`.
fn keybinds_with_fake_hyprctl(stdout: &str, code: i32, json: bool) -> Output {
    let sb = Sandbox::new();
    let bin = sb.root.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("reply"), stdout).unwrap();
    let fake = bin.join("hyprctl");
    fs::write(
        &fake,
        format!(
            "#!/usr/bin/env bash\n[ \"$*\" = \"binds -j\" ] || exit 9\ncat \"{}\"\nexit {code}\n",
            bin.join("reply").display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let mut args = vec!["keybinds"];
    if json {
        args.push("--json");
    }
    Command::new(env!("CARGO_BIN_EXE_tenrin"))
        .args(&args)
        .env("HOME", sb.root.path())
        .env("PATH", path)
        .output()
        .unwrap()
}

#[test]
fn keybinds_lists_what_hyprland_reports() {
    let reply = r#"[{"modmask":65,"key":"B","keycode":0,"mouse":false,"submap":"","has_description":true,"description":"Web browser","dispatcher":"x","arg":""},
                    {"modmask":64,"key":"mouse:272","keycode":0,"mouse":true,"submap":"","has_description":true,"description":"Move window"}]"#;
    let out = keybinds_with_fake_hyprctl(reply, 0, true);
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v[0]["keys"], "Super + Shift + B");
    assert_eq!(v[0]["description"], "Web browser");
    assert_eq!(v[1]["keys"], "Super + Left drag");
    assert_eq!(v[1]["mouse"], true);

    let out = keybinds_with_fake_hyprctl(reply, 0, false);
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Super + Shift + B  Web browser\nSuper + Left drag  Move window\n"
    );
}

#[test]
fn keybinds_fails_cleanly_without_hyprland() {
    let out = keybinds_with_fake_hyprctl(
        "HYPRLAND_INSTANCE_SIGNATURE not set! (is hyprland running?)\n",
        1,
        true,
    );
    assert_eq!(out.status.code(), Some(1));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let err = v["error"].as_str().unwrap();
    assert!(err.contains("is it running?"), "{err}");
    assert!(err.contains("HYPRLAND_INSTANCE_SIGNATURE not set"), "{err}");
}

/// A sandbox whose PATH starts with stand-ins for `sudo` (runs its arguments)
/// and `pacman` (records each call in `calls`), plus an isolated
/// `TENRIN_PACMAN_LOCAL` directory, so the real system tools never run.
fn update_with_fake_pacman_script(
    installed: &[&str],
    pacman_body: &str,
    with_migration: bool,
) -> (bool, Value, String, Sandbox) {
    use std::os::unix::fs::PermissionsExt;
    let sb = Sandbox::new();
    let local = sb.root.path().join("pacman-local");
    fs::create_dir_all(local.join("bash-5.3-1")).unwrap();
    fs::write(local.join("bash-5.3-1/desc"), "name=bash\n").unwrap();
    fs::write(local.join("bash-5.3-1/files"), "usr/bin/bash\n").unwrap();
    if with_migration {
        sb.add_migration("1765000001-after-upgrade.sh", "true");
    }
    let bin = sb.root.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let calls = sb.root.path().join("calls");
    let scripts = [
        (
            "sudo",
            "#!/usr/bin/env bash\n[ \"$1\" = pacman ] && exec \"$@\"\nexit 0\n".to_string(),
        ),
        (
            "pacman",
            format!(
                "#!/usr/bin/env bash\necho \"$*\" >> \"{}\"\ncase \"$1\" in\n  -Q) [[ \" {} \" == *\" $2 \"* ]] ;;\n{pacman_body}\nesac\n",
                calls.display(),
                installed.join(" ")
            ),
        ),
    ];
    for (name, body) in scripts {
        let f = bin.join(name);
        fs::write(&f, body).unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let out = Command::new(env!("CARGO_BIN_EXE_tenrin"))
        .args(["update", "--no-restore-point", "--json"])
        .env("HOME", sb.root.path())
        .env("TENRIN_SHARE_DIR", sb.share())
        .env("TENRIN_PACMAN_LOCAL", &local)
        .env("XDG_DATA_HOME", sb.root.path().join("data"))
        .env("XDG_STATE_HOME", sb.root.path().join("state"))
        .env("PATH", path)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let calls = fs::read_to_string(calls).unwrap_or_default();
    (out.status.success(), v, calls, sb)
}

fn update_with_fake_pacman(installed: &[&str], sync_code: i32) -> (bool, Value, String) {
    let (ok, v, calls, _) =
        update_with_fake_pacman_script(installed, &format!("  -Sy) exit {sync_code} ;;"), false);
    (ok, v, calls)
}

#[test]
fn update_refreshes_installed_keyrings_before_everything_else() {
    let (ok, v, calls) = update_with_fake_pacman(&["archlinux-keyring"], 0);
    assert!(ok, "{v}");
    assert_eq!(v["keyrings"], serde_json::json!(["archlinux-keyring"]));
    assert_eq!(v["packages"], "upgraded");
    assert_eq!(
        calls,
        "-Q archlinux-keyring\n-Q tenrin-keyring\n\
         -Sy --needed --noconfirm archlinux-keyring\n-Su\n"
    );

    // Both installed: both refreshed, in one step.
    let (ok, v, calls) = update_with_fake_pacman(&["archlinux-keyring", "tenrin-keyring"], 0);
    assert!(ok, "{v}");
    assert!(calls.contains("-Sy --needed --noconfirm archlinux-keyring tenrin-keyring\n-Su\n"));

    // No keyring installed: the plain full upgrade, as before.
    let (ok, v, calls) = update_with_fake_pacman(&[], 0);
    assert!(ok, "{v}");
    assert_eq!(v["keyrings"], serde_json::json!([]));
    assert!(calls.ends_with("-Syu\n"), "{calls}");
}

#[test]
fn update_stops_if_the_keyrings_fail() {
    let (ok, v, calls) = update_with_fake_pacman(&["archlinux-keyring"], 1);
    assert!(!ok);
    let err = v["error"].as_str().unwrap();
    assert!(err.contains("signing keys failed"), "{err}");
    assert!(
        err.contains("nothing on this computer was changed"),
        "{err}"
    );
    assert!(!err.contains("restore point"), "{err}");
    assert!(!err.contains("boot menu"), "{err}");
    assert!(!calls.contains("-Su"), "upgraded anyway: {calls}");
}

#[test]
fn update_declined_or_non_interactive_says_nothing_changed() {
    let (ok, v, _, sb) =
        update_with_fake_pacman_script(&["archlinux-keyring"], "  -Su) exit 1 ;;", true);
    assert!(!ok);
    let err = v["error"].as_str().unwrap();
    assert!(err.contains("Nothing was changed"), "{err}");
    assert!(!err.contains("restore point"), "{err}");
    assert!(!err.contains("boot menu"), "{err}");
    // Migrations must not run when the package upgrade did not run.
    assert!(!sb.state().join("migrations.done").exists());

    // If the keyring package itself updated before the main upgrade was declined,
    // say so honestly without recommending a boot-menu restore.
    let (ok, v, _, _) = update_with_fake_pacman_script(
        &["archlinux-keyring"],
        "  -Sy) mkdir -p \"$TENRIN_PACMAN_LOCAL/archlinux-keyring-20261225-1\" ;;\n  -Su) exit 1 ;;",
        false,
    );
    assert!(!ok);
    let err = v["error"].as_str().unwrap();
    assert!(err.contains("signing keys were updated"), "{err}");
    assert!(err.contains("nothing else was changed"), "{err}");
    assert!(!err.contains("restore point"), "{err}");
    assert!(!err.contains("boot menu"), "{err}");
}

#[test]
fn update_stopped_part_way_keeps_restore_point_advice() {
    let (ok, v, _, _) = update_with_fake_pacman_script(
        &[],
        "  -Syu) mkdir -p \"$TENRIN_PACMAN_LOCAL/linux-7.0-1\" && printf 'name=linux\\n' > \"$TENRIN_PACMAN_LOCAL/linux-7.0-1/desc\" && exit 1 ;;",
        false,
    );
    assert!(!ok);
    let err = v["error"].as_str().unwrap();
    assert!(err.contains("stopped part-way"), "{err}");
    assert!(err.contains("restore point"), "{err}");
}

#[test]
fn completions_for_each_shell_need_nothing_from_the_system() {
    for (shell, marker) in [
        ("bash", "complete -F _tenrin"),
        ("zsh", "#compdef tenrin"),
        ("fish", "complete -c tenrin"),
    ] {
        // No HOME or any other setting: the package makes these while it's built.
        let out = Command::new(env!("CARGO_BIN_EXE_tenrin"))
            .args(["completions", shell])
            .env_clear()
            .output()
            .unwrap();
        assert!(out.status.success(), "{shell}");
        let script = String::from_utf8_lossy(&out.stdout);
        assert!(script.contains(marker), "{shell}: no {marker:?}");
        for sub in [
            "update",
            "text-size",
            "layout",
            "keybinds",
            "restore",
            "doctor",
        ] {
            assert!(script.contains(sub), "{shell}: no {sub}");
        }
    }
}

#[test]
fn restore_points_are_called_restore_points() {
    // `tenrin restore` replaced `tenrin snapshot` before any release, with no alias.
    let sb = Sandbox::new();
    let help = sb.run(&["restore", "--help"]);
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    assert!(text.contains("list") && text.contains("create"), "{text}");
    assert!(!sb.run(&["snapshot", "list"]).status.success());

    // Everything a person reads says "restore point".
    for args in [
        &["--help"][..],
        &["update", "--help"],
        &["restore", "--help"],
        &["doctor"],
    ] {
        let out = sb.run(args);
        let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
        for word in ["snapshot", "rollback"] {
            assert!(
                !text.contains(word),
                "`tenrin {}` says {word:?}:\n{text}",
                args.join(" ")
            );
        }
    }
    let update = String::from_utf8_lossy(&sb.run(&["update", "--help"]).stdout).into_owned();
    assert!(update.contains("--no-restore-point"), "{update}");
}

#[test]
fn agent_accounts_meters_auto_switch_and_undo() {
    let sb = Sandbox::new();

    // Fresh system has no preset AI agent (Promise line 5), reading stays normal.
    let (ok, empty) = sb.json(&["agent", "status", "--json"]);
    assert!(ok, "{empty}");
    assert_eq!(empty["account_count"], 0);
    assert_eq!(empty["reading"], "normal");
    assert!(empty["default_agent"].is_null());
    assert!(
        empty["available"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == "antigravity" && a["binary"] == "agy"),
        "{empty}"
    );
    assert!(
        empty["available"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == "grok" && a["binary"] == "grok"),
        "{empty}"
    );

    // Built-in Antigravity (including `agy` alias) and Grok work without --command.
    let (ok, agy) = sb.json(&["agent", "account", "add", "agy", "Personal", "--json"]);
    assert!(ok, "{agy}");
    assert_eq!(agy["default_agent"], "antigravity");
    let (ok, grok) = sb.json(&["agent", "account", "add", "grok", "Personal", "--json"]);
    assert!(ok, "{grok}");
    assert_eq!(grok["account_count"], 2);
    assert!(
        sb.json(&["agent", "account", "remove", "agy", "Personal", "--json"])
            .0
    );
    let (ok, grok_rm) = sb.json(&["agent", "account", "remove", "grok", "Personal", "--json"]);
    assert!(ok, "{grok_rm}");
    assert_eq!(grok_rm["account_count"], 0);

    // Add two Claude accounts and check plain-text config.
    let (ok, added) = sb.json(&["agent", "account", "add", "claude", "Personal", "--json"]);
    assert!(ok, "{added}");
    assert_eq!(added["account_count"], 1);
    assert_eq!(added["default_agent"], "claude");
    let (ok, added2) = sb.json(&["agent", "account", "add", "claude", "Work", "--json"]);
    assert!(ok, "{added2}");
    assert_eq!(added2["account_count"], 2);

    // Seed cached meters: Personal at 95 % (error), Work at 20 % (normal).
    let usage_dir = sb.state().join("agents/usage/claude");
    fs::create_dir_all(&usage_dir).unwrap();
    fs::write(
        usage_dir.join("personal.json"),
        r#"{"session_percent":95,"weekly_percent":40,"status":"ok","note":""}"#,
    )
    .unwrap();
    fs::write(
        usage_dir.join("work.json"),
        r#"{"session_percent":20,"weekly_percent":10,"status":"ok","note":""}"#,
    )
    .unwrap();

    let (ok, before) = sb.json(&["agent", "status", "--json"]);
    assert!(ok, "{before}");
    assert_eq!(before["reading"], "error");
    assert_eq!(before["highest_percent"], 95);

    // Cached refresh triggers auto-switch at 95 % to Work.
    let (ok, refreshed) = sb.json(&["agent", "refresh", "--cached", "--json"]);
    assert!(ok, "{refreshed}");
    assert_eq!(refreshed["switched"].as_array().unwrap().len(), 1);
    assert_eq!(refreshed["switched"][0]["to"], "Work");
    assert_eq!(refreshed["status"]["reading"], "normal");
    assert_eq!(refreshed["status"]["last_switch"]["from"], "Personal");

    // Undo switches back to Personal and clears last_switch.
    let (ok, undone) = sb.json(&["agent", "account", "undo", "--json"]);
    assert!(ok, "{undone}");
    assert_eq!(undone["to"], "Personal");
    let (_, after_undo) = sb.json(&["agent", "status", "--json"]);
    assert!(after_undo["last_switch"].is_null());

    // Auto-switch off stops automatic switching.
    let (ok, off) = sb.json(&["agent", "auto-switch", "off", "--json"]);
    assert!(ok, "{off}");
    assert_eq!(off["auto_switch"], false);
    let (_, stayed) = sb.json(&["agent", "refresh", "--cached", "--json"]);
    assert!(stayed["switched"].as_array().unwrap().is_empty());

    // Remove both accounts cleanly.
    assert!(
        sb.json(&["agent", "account", "remove", "claude", "Personal", "--json"])
            .0
    );
    let (ok, none) = sb.json(&["agent", "account", "remove", "claude", "Work", "--json"]);
    assert!(ok, "{none}");
    assert_eq!(none["account_count"], 0);
}

#[test]
fn recovery_key_status_and_json_safety_checks() {
    let sb = Sandbox::new();
    let plain = sb.root.path().join("plain.img");
    fs::write(&plain, b"not a luks volume").unwrap();
    let dev = plain.to_str().unwrap();

    // Non-LUKS file reports encrypted=false cleanly.
    let (ok, st) = sb.json(&["recovery-key", "status", "--device", dev, "--json"]);
    assert!(ok, "{st}");
    assert_eq!(st["encrypted"], false);
    assert_eq!(st["has_recovery_key"], false);
    assert_eq!(st["recovery_slots"], serde_json::json!([]));

    // Works even in a recovery shell without HOME set.
    let no_home = Command::new(env!("CARGO_BIN_EXE_tenrin"))
        .args(["recovery-key", "status", "--device", dev, "--json"])
        .env_remove("HOME")
        .output()
        .unwrap();
    assert!(no_home.status.success());
    let no_home_json: Value = serde_json::from_slice(&no_home.stdout).unwrap();
    assert_eq!(no_home_json["encrypted"], false);

    // Adding or replacing refuses --json so secrets are never printed as JSON.
    for sub in ["add", "replace"] {
        let (ok, err) = sb.json(&["recovery-key", sub, "--device", dev, "--json"]);
        assert!(!ok, "{sub} should fail with --json");
        assert!(
            err["error"]
                .as_str()
                .unwrap()
                .contains("doesn't print recovery keys as JSON"),
            "{err}"
        );
    }
}

#[test]
fn recovery_key_add_and_replace_work_on_throwaway_luks2_image() {
    use std::io::Write;

    let has = |tool: &str| {
        Command::new("which")
            .arg(tool)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !has("cryptsetup") || !has("systemd-cryptenroll") {
        return;
    }
    let sb = Sandbox::new();
    let img = sb.root.path().join("luks2.img");
    let f = fs::File::create(&img).unwrap();
    f.set_len(32 * 1024 * 1024).unwrap();
    drop(f);
    let dev = img.to_str().unwrap();

    let mut fmt = Command::new("cryptsetup")
        .args([
            "luksFormat",
            "--batch-mode",
            "--type",
            "luks2",
            "--pbkdf",
            "pbkdf2",
            "--pbkdf-force-iterations",
            "1000",
            "--key-file",
            "-",
            dev,
        ])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    fmt.stdin
        .take()
        .unwrap()
        .write_all(b"initial-disk-pass")
        .unwrap();
    assert!(fmt.wait().unwrap().success());

    // Initially no recovery key slot exists.
    let (ok, before) = sb.json(&["recovery-key", "status", "--device", dev, "--json"]);
    assert!(ok, "{before}");
    assert_eq!(before["encrypted"], true);
    assert_eq!(before["has_recovery_key"], false);
    assert_eq!(before["recovery_slots"], serde_json::json!([]));

    let run_with_pass = |subcmd: &str, pass: &[u8]| -> (bool, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tenrin"))
            .args(["recovery-key", subcmd, "--device", dev])
            .env("HOME", sb.root.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(pass).unwrap();
        let out = child.wait_with_output().unwrap();
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        (out.status.success(), combined)
    };

    let extract_key = |text: &str| -> String {
        text.split_whitespace()
            .map(|w| w.trim_matches(|c: char| !c.is_ascii_lowercase() && c != '-'))
            .find(|w| {
                w.len() == 71
                    && w.split('-').count() == 8
                    && w.split('-')
                        .all(|g| g.len() == 8 && g.bytes().all(|b| b.is_ascii_lowercase()))
            })
            .unwrap_or_else(|| panic!("no recovery key found in output:\n{text}"))
            .to_owned()
    };

    let can_unlock = |secret: &str| -> bool {
        let mut child = Command::new("cryptsetup")
            .args(["open", "--test-passphrase", "--key-file", "-", dev])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(secret.as_bytes())
            .unwrap();
        child.wait().unwrap().success()
    };

    // Add a recovery key.
    let (ok, out1) = run_with_pass("add", b"initial-disk-pass");
    assert!(ok, "add failed:\n{out1}");
    let key1 = extract_key(&out1);
    assert!(can_unlock(&key1), "first recovery key did not unlock");

    let (ok, after_add) = sb.json(&["recovery-key", "status", "--device", dev, "--json"]);
    assert!(ok, "{after_add}");
    assert_eq!(after_add["has_recovery_key"], true);
    assert_eq!(after_add["recovery_slots"].as_array().unwrap().len(), 1);

    // Running `add` a second time refuses and points to `replace`.
    let dup = sb.run(&["recovery-key", "add", "--device", dev]);
    assert!(!dup.status.success());
    assert!(String::from_utf8_lossy(&dup.stderr).contains("tenrin recovery-key replace"));

    // A wrong password during `replace` leaves the existing recovery key intact.
    let (ok, _) = run_with_pass("replace", b"wrong-pass");
    assert!(!ok, "replace should fail with wrong password");
    assert!(
        can_unlock(&key1),
        "failed replace must not wipe existing recovery key"
    );

    // Replace enrols a new recovery key and wipes the old one.
    let (ok, out2) = run_with_pass("replace", b"initial-disk-pass");
    assert!(ok, "replace failed:\n{out2}");
    let key2 = extract_key(&out2);
    assert_ne!(key1, key2);
    assert!(!can_unlock(&key1), "old recovery key was not wiped");
    assert!(can_unlock(&key2), "new recovery key did not unlock");
    assert!(
        can_unlock("initial-disk-pass"),
        "original disk passphrase stopped working"
    );

    let (ok, after_replace) = sb.json(&["recovery-key", "status", "--device", dev, "--json"]);
    assert!(ok, "{after_replace}");
    assert_eq!(after_replace["has_recovery_key"], true);
    assert_eq!(after_replace["recovery_slots"].as_array().unwrap().len(), 1);
}

/// A made-up theme and two templates' worth of names, as they're installed.
/// The real ones are tested in crates/tenrin-theme/tests/shipped.rs: this
/// package's own build doesn't have them.
fn add_theme(sb: &Sandbox) {
    let mut text =
        String::from("name = \"Made Up\"\nmode = \"dark\"\nwallpapers = [\"a.png\"]\n[colors]\n");
    for name in tenrin_theme::theme::COLORS {
        let dark = name.starts_with("surface")
            || ["on_primary", "on_error", "primary_container"].contains(&name);
        let hex = if dark { "#101010" } else { "#e0e0e0" };
        text += &format!("{name} = \"{hex}\"\n");
    }
    text += "[terminal]\n";
    for name in tenrin_theme::theme::TERMINAL {
        let dark = ["background", "cursor_text", "selection_bg"].contains(&name);
        let hex = if dark { "#101010" } else { "#e0e0e0" };
        text += &format!("{name} = \"{hex}\"\n");
    }
    for section in ["normal", "bright"] {
        text += &format!("[terminal.{section}]\n");
        for name in tenrin_theme::theme::ANSI {
            text += &format!("{name} = \"#808080\"\n");
        }
    }
    let theme = sb.share().join("themes/made-up");
    fs::create_dir_all(theme.join("wallpapers")).unwrap();
    fs::write(theme.join("theme.toml"), text).unwrap();
    fs::write(theme.join("wallpapers/a.png"), "a").unwrap();
    let templates = sb.share().join("defaults/noctalia/templates");
    fs::create_dir_all(&templates).unwrap();
    for (template, _, _) in tenrin_theme::render::FILES {
        fs::write(templates.join(template), "{{colors.primary.default.hex}}\n").unwrap();
    }
}

#[test]
fn themes_are_listed_and_checked() {
    let sb = Sandbox::new();
    let none = sb.json(&["theme", "list", "--json"]).1;
    assert_eq!(none, serde_json::json!([]));
    add_theme(&sb);
    let own = sb.root.path().join("config/tenrin/themes/mine");
    fs::create_dir_all(&own).unwrap();
    fs::write(own.join("theme.toml"), "name = \"Mine\"\n").unwrap();

    let (ok, list) = sb.json(&["theme", "list", "--json"]);
    assert!(ok);
    assert_eq!(list[0]["name"], "Made Up");
    assert_eq!(list[0]["accent"], "#e0e0e0");
    assert_eq!(list[0]["palette"].as_array().unwrap().len(), 6);
    assert_eq!(list[0]["wallpapers"].as_array().unwrap().len(), 1);
    assert_eq!(list[1]["yours"], true);

    assert!(sb.run(&["theme", "check", "Made Up"]).status.success());
    let (ok, mine) = sb.json(&["theme", "check", "mine", "--json"]);
    assert!(!ok);
    assert!(mine["problems"].as_array().unwrap().len() > 1);
    // A picture that's gone is a problem too.
    fs::remove_file(sb.share().join("themes/made-up/wallpapers/a.png")).unwrap();
    assert!(!sb.run(&["theme", "check", "made-up"]).status.success());
    assert_eq!(sb.run(&["theme", "check", "nope"]).status.code(), Some(1));
    assert_eq!(sb.run(&["theme"]).status.code(), Some(2));
}

#[test]
fn a_theme_preview_never_replaces_anything() {
    let sb = Sandbox::new();
    add_theme(&sb);
    let folder = sb.root.path().join("try");
    let at = folder.to_str().unwrap();
    let (ok, made) = sb.json(&["theme", "preview", "made-up", at, "--json"]);
    assert!(ok);
    assert_eq!(made["files"].as_array().unwrap().len(), 16);
    let foot = folder.join("config/foot/themes/noctalia");
    assert_eq!(fs::read_to_string(foot).unwrap(), "#e0e0e0\n");
    // Nothing outside it, and never into a folder with something in it.
    assert!(!sb.data().exists() && !sb.state().exists());
    let again = sb.run(&["theme", "preview", "made-up", at]);
    assert_eq!(again.status.code(), Some(1));
}
