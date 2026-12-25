//! Running per-user migrations in order, each exactly once.
//!
//! A migration is `<unix-timestamp>-<slug>.sh` (e.g. `1765000000-add-gpu-env.sh`).
//! Completed names are appended to `migrations.done`, one per line, only
//! after the script exits successfully, so a failed run can simply be retried.

use anyhow::{Context, Result};
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// True for names like `1765000000-add-gpu-env.sh`.
pub fn is_valid_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".sh") else {
        return false;
    };
    let Some((stamp, slug)) = stem.split_once('-') else {
        return false;
    };
    stamp.len() >= 10
        && stamp.chars().all(|c| c.is_ascii_digit())
        && !slug.is_empty()
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[derive(Debug, Default, Serialize)]
pub struct Plan {
    /// Valid migrations not yet run, in order.
    pub pending: Vec<String>,
    /// Migrations already recorded as done.
    pub done: Vec<String>,
    /// Files in the migrations folder whose names don't follow the rule; never run.
    pub invalid: Vec<String>,
}

fn read_done(done_file: &Path) -> BTreeSet<String> {
    fs::read_to_string(done_file)
        .map(|s| {
            s.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

pub fn plan(dir: &Path, done_file: &Path) -> Result<Plan> {
    let done = read_done(done_file);
    let mut plan = Plan::default();
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(plan),
        Err(e) => return Err(e).with_context(|| format!("reading {}", dir.display())),
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n != "README.md" && !n.starts_with('.'))
        .collect();
    // Timestamps are fixed-width for centuries to come, so name order is run order.
    names.sort();
    for name in names {
        if !is_valid_name(&name) {
            plan.invalid.push(name);
        } else if done.contains(&name) {
            plan.done.push(name);
        } else {
            plan.pending.push(name);
        }
    }
    Ok(plan)
}

#[derive(Debug, Serialize)]
pub struct Failure {
    pub migration: String,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub ran: Vec<String>,
    pub already_done: usize,
    pub invalid: Vec<String>,
    pub failed: Option<Failure>,
}

/// Run every pending migration. Stops at the first failure.
pub fn run(dir: &Path, done_file: &Path, dry_run: bool) -> Result<Report> {
    let plan = plan(dir, done_file)?;
    let mut report = Report {
        already_done: plan.done.len(),
        invalid: plan.invalid,
        ..Default::default()
    };
    for name in plan.pending {
        if dry_run {
            report.ran.push(name);
            continue;
        }
        let script: PathBuf = dir.join(&name);
        eprintln!("Running migration {name}");
        let status = crate::sys::command_to_stderr("bash")?
            .arg(&script)
            .env("TENRIN_MIGRATION", &name)
            .status()
            .with_context(|| format!("starting {}", script.display()))?;
        if !status.success() {
            report.failed = Some(Failure {
                migration: name,
                exit_code: status.code(),
            });
            break;
        }
        mark_done(done_file, &name)?;
        report.ran.push(name);
    }
    Ok(report)
}

fn mark_done(done_file: &Path, name: &str) -> Result<()> {
    if let Some(dir) = done_file.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(done_file)
        .with_context(|| format!("opening {}", done_file.display()))?;
    writeln!(f, "{name}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(is_valid_name("1765000000-add-gpu-env.sh"));
        assert!(!is_valid_name("1765000000-Add-GPU.sh"));
        assert!(!is_valid_name("176500-short.sh"));
        assert!(!is_valid_name("1765000000-.sh"));
        assert!(!is_valid_name("1765000000-add.bash"));
        assert!(!is_valid_name("add-gpu-env.sh"));
    }
}
