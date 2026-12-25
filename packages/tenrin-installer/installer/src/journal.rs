//! Durable, non-secret install journal written as JSON lines.
//!
//! Records every installer phase transition and key execution step so failures
//! can be diagnosed cleanly without ever storing passphrases, recovery keys or
//! raw secret buffers.
use crate::{is_recovery_key, Identity};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

/// The eight ordered phases of the installer state machine.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    Discover,
    Answers,
    Plan,
    Validate,
    Confirm,
    PreflightRevalidate,
    Execute,
    Verify,
}

impl Phase {
    pub const ALL: [Phase; 8] = [
        Phase::Discover,
        Phase::Answers,
        Phase::Plan,
        Phase::Validate,
        Phase::Confirm,
        Phase::PreflightRevalidate,
        Phase::Execute,
        Phase::Verify,
    ];
}

/// Whether a phase or step started, succeeded or failed.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Started,
    Ok,
    Failed,
}

/// Non-secret disk identity recorded in journal entries.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct DiskRecord {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub serial: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wwn: Option<String>,
    pub size: u64,
}

impl From<&Identity> for DiskRecord {
    fn from(id: &Identity) -> Self {
        Self {
            model: id.model.clone(),
            serial: id.serial.clone(),
            wwn: id.wwn.clone(),
            size: id.size,
        }
    }
}

/// One JSON-line record in the install journal.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub seq: u64,
    pub timestamp_unix_ms: u64,
    pub phase: Phase,
    pub outcome: Outcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk: Option<DiskRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

enum Sink {
    Null,
    File(File),
    Memory {
        entries: Vec<Entry>,
        lines: Vec<String>,
    },
}

/// Append-only, non-secret install journal.
///
/// When backed by a file, each entry is written as a single JSON line and
/// synced to storage immediately (`sync_data`) so records survive crashes.
pub struct Journal {
    seq: u64,
    sink: Sink,
}

impl Journal {
    /// A no-op journal for callers that do not keep a file.
    pub fn null() -> Self {
        Self {
            seq: 0,
            sink: Sink::Null,
        }
    }

    /// Durable file-backed journal. Caller is responsible for opening the file
    /// with restrictive permissions (root-only `0600`, `O_NOFOLLOW`).
    pub fn from_file(file: File) -> Self {
        Self {
            seq: 0,
            sink: Sink::File(file),
        }
    }

    /// In-memory journal for mechanical dry runs and unit tests.
    pub fn in_memory() -> Self {
        Self {
            seq: 0,
            sink: Sink::Memory {
                entries: Vec::new(),
                lines: Vec::new(),
            },
        }
    }

    /// Records a phase transition or sub-step. Accepts only non-secret text
    /// and defensively redacts any recovery-key-shaped token.
    pub fn record(
        &mut self,
        phase: Phase,
        outcome: Outcome,
        step: Option<&str>,
        disk: Option<&Identity>,
        detail: Option<&str>,
    ) {
        self.seq += 1;
        let entry = Entry {
            seq: self.seq,
            timestamp_unix_ms: now_unix_ms(),
            phase,
            outcome,
            step: step.map(str::to_owned),
            disk: disk.map(DiskRecord::from),
            detail: detail.map(sanitise_detail),
        };
        let Ok(mut line) = serde_json::to_string(&entry) else {
            return;
        };
        match &mut self.sink {
            Sink::Null => {}
            Sink::File(file) => {
                line.push('\n');
                // A journal write failure must never leave a disk half-erased.
                let _ = file.write_all(line.as_bytes());
                let _ = file.flush();
                let _ = file.sync_data();
            }
            Sink::Memory { entries, lines } => {
                entries.push(entry);
                lines.push(line);
            }
        }
    }

    pub fn start(&mut self, phase: Phase, disk: Option<&Identity>) {
        self.record(phase, Outcome::Started, None, disk, None);
    }

    pub fn ok(&mut self, phase: Phase, disk: Option<&Identity>, detail: Option<&str>) {
        self.record(phase, Outcome::Ok, None, disk, detail);
    }

    pub fn fail(&mut self, phase: Phase, disk: Option<&Identity>, error: &anyhow::Error) {
        let text = format!("{error:#}");
        self.record(phase, Outcome::Failed, None, disk, Some(&text));
    }

    pub fn step(
        &mut self,
        phase: Phase,
        step: &str,
        outcome: Outcome,
        disk: Option<&Identity>,
        detail: Option<&str>,
    ) {
        self.record(phase, outcome, Some(step), disk, detail);
    }

    /// Entries recorded in memory (empty for file or null sinks).
    pub fn entries(&self) -> &[Entry] {
        match &self.sink {
            Sink::Memory { entries, .. } => entries,
            Sink::Null | Sink::File(_) => &[],
        }
    }

    /// Raw JSONL text recorded in memory (empty for file or null sinks).
    pub fn raw_jsonl(&self) -> String {
        match &self.sink {
            Sink::Memory { lines, .. } => {
                let mut out = lines.join("\n");
                if !out.is_empty() {
                    out.push('\n');
                }
                out
            }
            Sink::Null | Sink::File(_) => String::new(),
        }
    }

    /// Parses every JSON line from a journal file on disk.
    pub fn read_file(path: &Path) -> Result<Vec<Entry>> {
        let text = fs::read_to_string(path)
            .with_context(|| format!("Could not read journal {}", path.display()))?;
        let mut entries = Vec::new();
        for (idx, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let entry = serde_json::from_str::<Entry>(line)
                .with_context(|| format!("Invalid journal entry on line {}", idx + 1))?;
            entries.push(entry);
        }
        Ok(entries)
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// Strips line breaks and redacts any recovery-key-shaped token defensively.
fn sanitise_detail(raw: &str) -> String {
    let mut words = Vec::new();
    for word in raw.split_whitespace() {
        let core = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-');
        if is_recovery_key(core.as_bytes()) {
            words.push("<redacted>");
        } else {
            words.push(word);
        }
    }
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn sample_id() -> Identity {
        Identity {
            serial: "TENRIN-01".into(),
            wwn: Some("0x5000c50012345678".into()),
            model: Some("Nimbus 900".into()),
            size: 512_110_190_592,
        }
    }

    #[test]
    fn phase_order_matches_state_machine() {
        assert!(Phase::ALL.is_sorted());
        assert_eq!(Phase::ALL[0], Phase::Discover);
        assert_eq!(Phase::ALL[7], Phase::Verify);
    }

    #[test]
    fn writes_durable_jsonl_and_redacts_recovery_keys() {
        let path = std::env::temp_dir().join(format!("tenrin-journal-{}.jsonl", Uuid::new_v4()));
        let file = File::create(&path).unwrap();
        let mut journal = Journal::from_file(file);
        let id = sample_id();
        let fake_key = "rrgrnkjb-bvijhncj-tebtjutv-ccrenkif-itdjvkjv-drbbinnk-tjktibhc-jlgfidbn";
        journal.start(Phase::Discover, None);
        journal.ok(Phase::Confirm, Some(&id), Some("confirmed erase"));
        journal.step(
            Phase::Execute,
            "recovery-key",
            Outcome::Failed,
            Some(&id),
            Some(&format!("unexpected output\n{fake_key}.")),
        );
        drop(journal);

        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains(fake_key), "recovery key leaked into journal");
        assert!(raw.contains("<redacted>"));
        assert_eq!(raw.lines().count(), 3);

        let parsed = Journal::read_file(&path).unwrap();
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].seq, 1);
        assert_eq!(parsed[0].phase, Phase::Discover);
        assert_eq!(parsed[0].outcome, Outcome::Started);
        assert_eq!(parsed[1].phase, Phase::Confirm);
        assert_eq!(parsed[1].disk.as_ref().unwrap().serial, "TENRIN-01");
        assert_eq!(parsed[2].step.as_deref(), Some("recovery-key"));
        assert_eq!(
            parsed[2].detail.as_deref(),
            Some("unexpected output <redacted>")
        );

        let _ = fs::remove_file(&path);
    }
}
