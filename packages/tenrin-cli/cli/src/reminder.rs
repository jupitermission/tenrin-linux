//! `tenrin reminder`: a message after a number of minutes, hours, days or
//! weeks.
//!
//! They're kept in ~/.config/tenrin/reminders, a plain-text file you can read
//! and change, one a line: "2026-12-18 20:15:00 = Check the oven". Tenrin's
//! shell watches the file, shows what's set, and runs `tenrin reminder due`
//! when one's time has come, so this is the only thing that writes it.

use crate::sys;
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::fs::{self, File};
use std::process::Command;
use tenrin_core::files;
use tenrin_core::paths::Paths;

const HOW: &str = "say how long and what for, for example: \
tenrin reminder 30 minutes \"Check the oven\" (minutes, hours, days or weeks)";
const HEADING: &str =
    "# Your reminders, one a line: when = what for. `tenrin reminder` adds them.\n";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Reminder {
    /// Local time, "2026-12-18 20:15:00", so it sorts as text.
    pub when: String,
    pub what: String,
}

#[derive(Debug, Serialize)]
pub struct Report {
    /// The one just set, if one was.
    pub set: Option<Reminder>,
    pub cancelled: Vec<Reminder>,
    pub shown: Vec<Reminder>,
    pub reminders: Vec<Reminder>,
}

/// "2026-12-18 20:15", with or without seconds, as written by hand too.
fn read_when(text: &str) -> Option<String> {
    let text = text.trim();
    let shape: String = text
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect();
    match shape.as_str() {
        "0000-00-00 00:00" => Some(format!("{text}:00")),
        "0000-00-00 00:00:00" => Some(text.to_string()),
        _ => None,
    }
}

fn parse(line: &str) -> Option<Reminder> {
    let (when, what) = line.split_once('=')?;
    Some(Reminder {
        when: read_when(when)?,
        what: what.trim().to_string(),
    })
}

/// Every reminder in the file, soonest first.
fn all(file: &str) -> Vec<Reminder> {
    let mut list: Vec<Reminder> = file.lines().filter_map(parse).collect();
    list.sort();
    list
}

/// The file without some reminders: each goes once, and every other line,
/// your own notes included, stays as it was.
fn without(file: &str, gone: &[Reminder]) -> String {
    let mut gone = gone.to_vec();
    file.lines()
        .filter(|l| {
            let at = parse(l).and_then(|r| gone.iter().position(|g| *g == r));
            at.map(|i| gone.remove(i)).is_none()
        })
        .map(|l| format!("{l}\n"))
        .collect()
}

/// What `date` understands for "3 days": the same time of day, whatever the
/// clocks do in between.
fn ahead(number: &str, unit: &str) -> Result<String> {
    let n: u32 = number.parse().ok().filter(|n| *n > 0).context(HOW)?;
    let unit = match unit.trim_end_matches('s') {
        "minute" => "minutes",
        "hour" => "hours",
        "day" => "days",
        "week" => "weeks",
        _ => bail!("{HOW}"),
    };
    if n > 9999 {
        bail!("that's too far ahead: 9999 {unit} at most");
    }
    Ok(format!("+{n} {unit}"))
}

fn date(of: &str) -> Result<String> {
    Ok(
        sys::output(Command::new("date").args(["-d", of, "+%F %T"]))?
            .trim()
            .to_string(),
    )
}

/// More than two minutes late: the computer was off or asleep.
fn missed(when: &str, two_minutes_ago: &str) -> bool {
    when < two_minutes_ago
}

fn notify(r: &Reminder, missed: bool) -> Result<(), String> {
    let title = if r.what.is_empty() {
        "Reminder"
    } else {
        &r.what
    };
    let body = if missed {
        // "Friday 18 December, 20:15"; as it's written if `date` can't say it.
        let day = sys::output(Command::new("date").args(["-d", &r.when, "+%A %-d %B, %H:%M"]))
            .unwrap_or_else(|_| r.when.clone());
        format!("Missed while off: {}", day.trim())
    } else {
        String::new()
    };
    // Half a minute on screen, then it waits in the notification list.
    sys::run_quiet(Command::new("notify-send").args([
        "--app-name=Reminder",
        "--expire-time=30000",
        "--",
        title,
        &body,
    ]))
}

pub fn run(paths: &Paths, words: &[String]) -> Result<Report> {
    let path = paths.reminders_file();
    let mut report = Report {
        set: None,
        cancelled: vec![],
        shown: vec![],
        reminders: vec![],
    };
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    if !words.is_empty() {
        // One at a time, so two can't each write over the other's change.
        fs::create_dir_all(&paths.state)?;
        let lock = File::create(paths.state.join("reminders.lock"))?;
        lock.lock().context("waiting for another tenrin reminder")?;

        let file = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => HEADING.to_string(),
            Err(e) => return Err(e).context("reading your reminders"),
        };
        let now = all(&file);
        match words.as_slice() {
            ["due"] => {
                let (time, late) = (date("now")?, date("2 minutes ago")?);
                for r in now.into_iter().filter(|r| r.when <= time) {
                    // One that couldn't be shown stays, to be tried again.
                    notify(&r, missed(&r.when, &late))
                        .map_err(|e| anyhow::anyhow!("showing a reminder: {e}"))?;
                    files::write_if_changed(
                        &path,
                        &without(&fs::read_to_string(&path)?, std::slice::from_ref(&r)),
                    )?;
                    report.shown.push(r);
                }
            }
            ["cancel", "all"] => report.cancelled = now,
            ["cancel", which @ ..] if !which.is_empty() => {
                let which = which.join(" ");
                // By its number in the list, or by its whole line.
                let found = match which.parse::<usize>() {
                    Ok(n) => n.checked_sub(1).and_then(|i| now.get(i)).cloned(),
                    Err(_) => parse(&which).filter(|r| now.contains(r)),
                };
                report.cancelled = vec![found.context("there's no such reminder")?];
            }
            [number, unit, what @ ..] => {
                let r = Reminder {
                    when: date(&ahead(number, unit)?)?,
                    what: what
                        .join(" ")
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" "),
                };
                let mut file = file;
                if !file.is_empty() && !file.ends_with('\n') {
                    file.push('\n');
                }
                file += &format!("{} = {}\n", r.when, r.what);
                files::write_if_changed(&path, &file)?;
                report.set = Some(r);
            }
            _ => bail!("{HOW}"),
        }
        if !report.cancelled.is_empty() {
            files::write_if_changed(&path, &without(&file_now(&path)?, &report.cancelled))?;
        }
    }
    report.reminders = all(&fs::read_to_string(&path).unwrap_or_default());
    Ok(report)
}

fn file_now(path: &std::path::Path) -> Result<String> {
    fs::read_to_string(path).context("reading your reminders")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_read_as_written_by_hand() {
        let file = "# mine\n2026-12-18 20:15 = Bins\nnot one\n2026-12-16 08:00:30 = a = b\n2026-12-17 09:00 =\n";
        let list = all(file);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].what, "a = b");
        assert_eq!(list[1].what, "");
        assert_eq!(list[2].when, "2026-12-18 20:15:00");
    }

    #[test]
    fn cancelling_keeps_every_other_line() {
        let file =
            "# mine\n2026-12-18 20:15 = Bins\n2026-12-18 20:15 = Bins\n2026-12-19 20:15 = Call\n";
        let gone = [parse("2026-12-18 20:15 = Bins").unwrap()];
        assert_eq!(
            without(file, &gone),
            "# mine\n2026-12-18 20:15 = Bins\n2026-12-19 20:15 = Call\n"
        );
    }

    #[test]
    fn how_long_is_a_number_and_a_unit() {
        assert_eq!(ahead("30", "minutes").unwrap(), "+30 minutes");
        assert_eq!(ahead("1", "week").unwrap(), "+1 weeks");
        for (n, unit) in [
            ("0", "days"),
            ("-1", "days"),
            ("2", "months"),
            ("x", "days"),
        ] {
            assert!(ahead(n, unit).is_err(), "{n} {unit}");
        }
    }
}
