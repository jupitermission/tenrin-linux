//! `tenrin doctor`: check the system is set up the way Tenrin expects.

use crate::migrate;
use crate::start_up;
use crate::sys;
use serde::Serialize;
use std::fs;
use tenrin_core::paths::Paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub name: String,
    pub status: Status,
    pub detail: String,
}

fn check(name: &str, status: Status, detail: impl Into<String>) -> Check {
    Check {
        name: name.to_string(),
        status,
        detail: detail.into(),
    }
}

pub fn run(paths: &Paths) -> Vec<Check> {
    let mut checks = Vec::new();

    // Noctalia theme config and generated theme files.
    let noctalia_cfg = paths.noctalia_config_file();
    let hyprland = paths.generated_colours_dir().join("hyprland.lua");
    if noctalia_cfg.exists() && hyprland.is_file() {
        checks.push(check(
            "theme",
            Status::Ok,
            format!("Noctalia theme templates active ({})", hyprland.display()),
        ));
    } else if noctalia_cfg.exists() {
        checks.push(check(
            "theme",
            Status::Fail,
            "Noctalia is configured, but theme files are missing; run `tenrin-setup-user` or `noctalia msg templates-apply`",
        ));
    } else {
        checks.push(check(
            "theme",
            Status::Warn,
            "not set up yet; run `tenrin-setup-user`",
        ));
    }

    // Migrations: nothing malformed, and note anything still pending.
    match migrate::plan(&paths.migrations_dir(), &paths.migrations_done_file()) {
        Ok(plan) if !plan.invalid.is_empty() => checks.push(check(
            "migrations",
            Status::Fail,
            format!("badly named, will never run: {}", plan.invalid.join(", ")),
        )),
        Ok(plan) if !plan.pending.is_empty() => checks.push(check(
            "migrations",
            Status::Warn,
            format!("{} pending; run `tenrin update`", plan.pending.len()),
        )),
        Ok(plan) => checks.push(check(
            "migrations",
            Status::Ok,
            format!("{} done", plan.done.len()),
        )),
        Err(e) => checks.push(check("migrations", Status::Fail, format!("{e:#}"))),
    }

    // The root filesystem must be Btrfs for restore points (Btrfs snapshots).
    let root_fs = fs::read_to_string("/proc/mounts").ok().and_then(|m| {
        m.lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>())
            .rfind(|f| f.len() > 2 && f[1] == "/")
            .map(|f| f[2].to_string())
    });
    checks.push(match root_fs.as_deref() {
        Some("btrfs") => check("root filesystem", Status::Ok, "btrfs"),
        Some(other) => check(
            "root filesystem",
            Status::Warn,
            format!("{other}; restore points need btrfs"),
        ),
        None => check(
            "root filesystem",
            Status::Warn,
            "could not read /proc/mounts",
        ),
    });

    // What pacman's hooks last found (only root can look at the files).
    checks.push(match start_up::problem() {
        None => check("start-up", Status::Ok, "nothing wrong at the last check"),
        Some(what) => check(
            "start-up",
            Status::Fail,
            format!("{what} Before you restart, run `tenrin start-up repair`"),
        ),
    });

    // Tools the defaults rely on.
    for (cmd, why, missing) in [
        ("pacman", "package manager", Status::Fail),
        (
            "snapper",
            "makes restore points before updates",
            Status::Fail,
        ),
        (
            "limine",
            "boot menu that can start a restore point",
            Status::Warn,
        ),
        ("hyprctl", "Hyprland compositor", Status::Warn),
        ("noctalia", "desktop shell", Status::Warn),
        ("flea", "file manager", Status::Warn),
        ("foot", "terminal", Status::Warn),
        ("nvim", "editor", Status::Warn),
        ("starship", "prompt", Status::Warn),
        (
            "gsettings",
            "light and dark switching for GTK apps",
            Status::Warn,
        ),
    ] {
        checks.push(match sys::which(cmd) {
            Some(p) => check(cmd, Status::Ok, format!("{why} ({})", p.display())),
            None => check(cmd, missing, format!("not installed: {why}")),
        });
    }

    // GPUs: display devices (class 0x03....) in the kernel's PCI list, the
    // same source tenrin-gpu-detect reads, so the two never disagree.
    let mut gpus: Vec<&str> = Vec::new();
    if let Ok(devices) = fs::read_dir(&paths.pci_devices) {
        let mut devices: Vec<_> = devices.flatten().map(|d| d.path()).collect();
        devices.sort();
        for device in devices {
            let read = |file: &str| {
                fs::read_to_string(device.join(file))
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase()
            };
            if !read("class").starts_with("0x03") {
                continue;
            }
            let name = match read("vendor").as_str() {
                "0x10de" => "NVIDIA",
                "0x1002" => "AMD",
                "0x8086" => "Intel",
                _ => "other",
            };
            if !gpus.contains(&name) {
                gpus.push(name);
            }
        }
    }
    checks.push(if gpus.is_empty() {
        check("gpu", Status::Warn, "no graphics chip found")
    } else {
        check("gpu", Status::Ok, gpus.join(" + "))
    });

    // What tenrin-gpu-detect set for them (Hyprland runs it at every start).
    let gpu_env = paths.gpu_env_file();
    checks.push(match fs::read_to_string(&gpu_env) {
        Ok(text) => {
            let set: Vec<&str> = text
                .lines()
                .filter(|l| !l.starts_with('#') && l.contains('='))
                .filter_map(|l| l.split('=').next())
                .collect();
            if set.is_empty() {
                check("gpu settings", Status::Ok, "none needed")
            } else {
                check(
                    "gpu settings",
                    Status::Ok,
                    format!("{} ({})", set.join(", "), gpu_env.display()),
                )
            }
        }
        Err(_) => check(
            "gpu settings",
            Status::Warn,
            "not written yet: Hyprland runs tenrin-gpu-detect when it starts",
        ),
    });

    checks
}
