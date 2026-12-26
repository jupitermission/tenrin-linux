//! `tenrin update`: make a restore point, refresh the signing keyrings, upgrade packages,
//! run migrations.

use crate::migrate;
use crate::restore;
use crate::start_up;
use crate::sys;
use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use std::ffi::OsString;
use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;
use tenrin_core::paths::Paths;

/// The packages that carry the keys pacman checks signatures against. Each
/// is refreshed before the main upgrade, if installed, so a package signed
/// with a new key never stops an update with "unknown trust".
const KEYRINGS: [&str; 2] = ["archlinux-keyring", "tenrin-keyring"];
/// pacman's record of installed packages. Overridable in tests via
/// `TENRIN_PACMAN_LOCAL`.
const PACMAN_LOCAL: &str = "/var/lib/pacman/local";

#[derive(Debug, PartialEq, Eq)]
struct PackageRecord {
    name: OsString,
    modified: Option<SystemTime>,
    desc: Option<(u64, Option<SystemTime>)>,
    files: Option<(u64, Option<SystemTime>)>,
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub skip_packages: bool,
    pub no_restore_point: bool,
    pub dry_run: bool,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub dry_run: bool,
    /// The restore point (a Btrfs snapshot) made before anything changed.
    pub snapshot: Option<u32>,
    /// The keyrings refreshed (or, in a dry run, to be refreshed) first.
    pub keyrings: Vec<&'static str>,
    /// "upgraded", "skipped" or "planned"
    pub packages: &'static str,
    pub migrations: migrate::Report,
}

pub fn run(paths: &Paths, opts: Options) -> Result<Report> {
    // pacman would only say that it can't lock its database.
    if !opts.dry_run && !opts.skip_packages && start_up::cut_off() {
        bail!(
            "Nothing was updated: the last update was cut off before it finished.\n\
             Run `tenrin start-up repair`, then `tenrin update` again."
        );
    }
    let snapshot = if opts.dry_run || opts.no_restore_point {
        None
    } else {
        if let Err(why) = restore::ready() {
            bail!(
                "Nothing was updated: Tenrin makes a restore point first, and can't. {why}\n\
                 To update without one, run `tenrin update --no-restore-point`."
            );
        }
        eprintln!("Making a restore point");
        Some(restore::create("tenrin update").map_err(|e| anyhow!("Nothing was updated.\n{e}"))?)
    };

    let keyrings = if opts.skip_packages {
        Vec::new()
    } else {
        installed_keyrings()
    };

    let packages = if opts.dry_run {
        "planned"
    } else if opts.skip_packages {
        "skipped"
    } else {
        if sys::which("pacman").is_none() {
            bail!("pacman is not installed");
        }
        let local_dir = pacman_local_dir();
        let before_keyrings = pacman_local_state(&local_dir);

        // The keyrings first, as their own small step: fetch the package
        // lists and install only a newer keyring (--needed). This is the one
        // partial upgrade Arch recommends, and the full upgrade follows
        // straight after, so nothing is left half-updated.
        let main_step = if keyrings.is_empty() {
            "-Syu"
        } else {
            eprintln!("Checking the signing keys");
            let status = sys::privileged("pacman")?
                .args(["-Sy", "--needed", "--noconfirm"])
                .args(&keyrings)
                .status()?;
            if !status.success() {
                let mut part_way = stopped_part_way(&before_keyrings, &local_dir);
                if start_up::problem().is_some() || start_up::cut_off() {
                    let _ = start_up::check();
                    part_way = stopped_part_way(&before_keyrings, &local_dir);
                }
                bail!(keyring_failure_message(
                    part_way,
                    snapshot,
                    start_up::problem().is_some(),
                ));
            }
            // The lists were fetched a moment ago.
            "-Su"
        };
        let before_upgrade = pacman_local_state(&local_dir);
        let keyrings_changed = !keyrings.is_empty() && before_keyrings != before_upgrade;

        eprintln!("Upgrading packages");
        // Full upgrade only: Arch does not support partial upgrades.
        let status = sys::privileged("pacman")?.arg(main_step).status()?;
        if !status.success() {
            let mut part_way = stopped_part_way(&before_upgrade, &local_dir);
            if start_up::problem().is_some() || start_up::cut_off() {
                // It may have stopped after the pre-transaction hook before
                // changing anything, so look again before recommending recovery.
                let _ = start_up::check();
                part_way = stopped_part_way(&before_upgrade, &local_dir);
            }
            bail!(upgrade_failure_message(
                part_way,
                keyrings_changed,
                std::io::stdin().is_terminal(),
                snapshot,
                start_up::problem().is_some(),
            ));
        }
        "upgraded"
    };

    let migrations = migrate::run(
        &paths.migrations_dir(),
        &paths.migrations_done_file(),
        opts.dry_run,
    )?;
    if let Some(f) = &migrations.failed {
        bail!(restore_hint(
            &format!("Migration {} failed.", f.migration),
            snapshot
        ));
    }
    // pacman carries on when making the start-up files fails; its hook looked.
    if packages == "upgraded" {
        if let Some(what) = start_up::problem() {
            bail!(restore_hint(
                &format!("The packages were updated, but this computer may not start. {what}"),
                snapshot
            ));
        }
    }
    Ok(Report {
        dry_run: opts.dry_run,
        snapshot,
        keyrings,
        packages,
        migrations,
    })
}

/// The keyrings from KEYRINGS that are installed here (`pacman -Q` only reads).
fn installed_keyrings() -> Vec<&'static str> {
    if sys::which("pacman").is_none() {
        return Vec::new();
    }
    KEYRINGS
        .into_iter()
        .filter(|name| {
            Command::new("pacman")
                .args(["-Q", name])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        })
        .collect()
}

fn pacman_local_dir() -> PathBuf {
    std::env::var_os("TENRIN_PACMAN_LOCAL")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(PACMAN_LOCAL))
}

fn file_stamp(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

fn pacman_local_state(dir: &Path) -> Option<Vec<PackageRecord>> {
    let entries = fs::read_dir(dir).ok()?;
    let mut records = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let modified = entry.metadata().ok().and_then(|m| m.modified().ok());
        let (desc, files) = if path.is_dir() {
            (
                file_stamp(&path.join("desc")),
                file_stamp(&path.join("files")),
            )
        } else {
            (None, None)
        };
        records.push(PackageRecord {
            name: entry.file_name(),
            modified,
            desc,
            files,
        });
    }
    records.sort_by(|a, b| a.name.cmp(&b.name));
    Some(records)
}

fn stopped_part_way(before: &Option<Vec<PackageRecord>>, local_dir: &Path) -> bool {
    let after = pacman_local_state(local_dir);
    *before != after || start_up::cut_off() || start_up::problem().is_some()
}

fn keyring_failure_message(
    stopped_part_way: bool,
    snapshot: Option<u32>,
    start_up_problem: bool,
) -> String {
    if stopped_part_way {
        restore_hint_with(
            "Refreshing the signing keys stopped part-way.",
            snapshot,
            start_up_problem,
        )
    } else {
        "Refreshing the signing keys failed, so nothing on this computer was changed.".to_string()
    }
}

fn upgrade_failure_message(
    stopped_part_way: bool,
    keyrings_changed: bool,
    interactive: bool,
    snapshot: Option<u32>,
    start_up_problem: bool,
) -> String {
    if stopped_part_way {
        return restore_hint_with(
            "Package upgrade stopped part-way.",
            snapshot,
            start_up_problem,
        );
    }
    match (keyrings_changed, interactive) {
        (false, true) => {
            "Nothing was changed: the update was cancelled or stopped before any packages changed."
                .to_string()
        }
        (false, false) => "Nothing was changed: the update didn't run. Run `tenrin update` in a \
             terminal to confirm it, or check pacman's message above."
            .to_string(),
        (true, true) => "The signing keys were updated, but nothing else was changed: the update \
             was cancelled or stopped before upgrading packages."
            .to_string(),
        (true, false) => {
            "The signing keys were updated, but nothing else was changed: the package \
             upgrade didn't run. Run `tenrin update` in a terminal to confirm it, or check \
             pacman's message above."
                .to_string()
        }
    }
}

fn restore_hint(what: &str, snapshot: Option<u32>) -> String {
    restore_hint_with(what, snapshot, start_up::problem().is_some())
}

fn restore_hint_with(what: &str, snapshot: Option<u32>, start_up_problem: bool) -> String {
    let hint = hint(what, snapshot);
    if start_up_problem {
        format!("{hint}\nBefore you restart, run `tenrin start-up repair`.")
    } else {
        hint
    }
}

fn hint(what: &str, snapshot: Option<u32>) -> String {
    match snapshot {
        Some(n) => format!(
            "{what} Your system from before this update is restore point {n}: \
             restart and choose it in the boot menu."
        ),
        None => format!("{what} No restore point was made for this run."),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        keyring_failure_message, pacman_local_state, restore_hint_with, upgrade_failure_message,
    };
    use std::fs;

    #[test]
    fn a_failed_update_points_to_the_boot_menu() {
        let hint = restore_hint_with("It failed.", Some(7), false);
        assert!(hint.ends_with("restore point 7: restart and choose it in the boot menu."));
        // It changes a setting that Tenrin's start-up never looks at.
        assert!(!hint.contains("rollback"));
    }

    #[test]
    fn declined_or_non_interactive_update_says_nothing_changed() {
        let declined = upgrade_failure_message(false, false, true, Some(7), false);
        assert!(declined.contains("Nothing was changed"), "{declined}");
        assert!(!declined.contains("restore point"), "{declined}");
        assert!(!declined.contains("boot menu"), "{declined}");

        let non_interactive = upgrade_failure_message(false, false, false, Some(7), false);
        assert!(
            non_interactive.contains("Nothing was changed"),
            "{non_interactive}"
        );
        assert!(
            non_interactive.contains("in a terminal"),
            "{non_interactive}"
        );
        assert!(
            !non_interactive.contains("restore point"),
            "{non_interactive}"
        );
        assert!(!non_interactive.contains("boot menu"), "{non_interactive}");

        let after_keys = upgrade_failure_message(false, true, true, Some(7), false);
        assert!(
            after_keys.contains("signing keys were updated"),
            "{after_keys}"
        );
        assert!(
            after_keys.contains("nothing else was changed"),
            "{after_keys}"
        );
        assert!(!after_keys.contains("boot menu"), "{after_keys}");
    }

    #[test]
    fn part_way_failure_keeps_restore_point_and_repair_advice() {
        let msg = upgrade_failure_message(true, false, true, Some(12), false);
        assert!(msg.contains("stopped part-way"), "{msg}");
        assert!(msg.contains("restore point 12"), "{msg}");
        assert!(msg.contains("boot menu"), "{msg}");

        let with_repair = upgrade_failure_message(true, false, true, Some(12), true);
        assert!(with_repair.contains("restore point 12"), "{with_repair}");
        assert!(
            with_repair.contains("tenrin start-up repair"),
            "{with_repair}"
        );

        let calm_keys = keyring_failure_message(false, Some(12), false);
        assert!(calm_keys.contains("nothing on this computer was changed"));
        assert!(!calm_keys.contains("boot menu"));

        let broken_keys = keyring_failure_message(true, Some(12), true);
        assert!(broken_keys.contains("restore point 12"));
        assert!(broken_keys.contains("tenrin start-up repair"));
    }

    #[test]
    fn pacman_local_state_spots_added_or_edited_package_records() {
        let dir = tempfile::tempdir().unwrap();
        let pkg = dir.path().join("bash-5.3-1");
        fs::create_dir_all(&pkg).unwrap();
        fs::write(pkg.join("desc"), "name=bash\n").unwrap();
        fs::write(pkg.join("files"), "usr/bin/bash\n").unwrap();

        let before = pacman_local_state(dir.path());
        assert_eq!(before, pacman_local_state(dir.path()));

        // A half-written record or new package changes the snapshot.
        fs::remove_file(pkg.join("files")).unwrap();
        let after_half = pacman_local_state(dir.path());
        assert_ne!(before, after_half);

        let newer = dir.path().join("linux-7.0-1");
        fs::create_dir_all(&newer).unwrap();
        fs::write(newer.join("desc"), "name=linux\n").unwrap();
        assert_ne!(after_half, pacman_local_state(dir.path()));
    }
}
