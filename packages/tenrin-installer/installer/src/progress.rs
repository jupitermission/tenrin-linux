//! How an install reports itself. The root half prints one of these as JSON on
//! each line; only real stages and pacman's own count, never a guess.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    Check,
    /// Told just before the first write, so anything earlier left the disk as
    /// it was.
    Erase,
    Packages,
    StartUp,
    Settings,
    Account,
    Finish,
}
impl Stage {
    pub const ALL: [Stage; 7] = [
        Stage::Check,
        Stage::Erase,
        Stage::Packages,
        Stage::StartUp,
        Stage::Settings,
        Stage::Account,
        Stage::Finish,
    ];
    pub fn words(self) -> &'static str {
        match self {
            Stage::Check => "Checking the disk and the packages",
            Stage::Erase => "Erasing the disk and encrypting it",
            Stage::Packages => "Installing the packages",
            Stage::StartUp => "Making the start-up files",
            Stage::Settings => "Writing the settings",
            Stage::Account => "Adding your account",
            Stage::Finish => "Finishing the last writes",
        }
    }
}

/// What a failure left of the chosen disk.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    Unchanged,
    Erased,
    /// Erased, and something of it is still open, so it can't be used until the
    /// computer has restarted.
    Stuck,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
pub enum Progress {
    Stage {
        stage: Stage,
    },
    /// pacman has started on this package.
    Package {
        number: usize,
        of: usize,
    },
    Done {
        #[serde(default)]
        recovery_key_bytes: usize,
    },
    /// Another install holds the lock. This one did nothing at all.
    Busy,
    Failed {
        doing: Stage,
        disk: State,
        reason: String,
    },
}
impl Progress {
    pub(crate) fn at(stage: Stage) -> Self {
        Progress::Stage { stage }
    }
}
pub(crate) type Tell<'a> = &'a dyn Fn(Progress);

/// Reads pacman's own lines, printed in English as the installer asks for. A
/// line it doesn't know counts for nothing, so the worst case is no count.
#[derive(Default)]
pub(crate) struct Counter {
    number: usize,
    of: usize,
}
impl Counter {
    pub(crate) fn line(&mut self, line: &str) -> Option<Progress> {
        if let Some((of, _)) = line
            .strip_prefix("Packages (")
            .and_then(|rest| rest.split_once(')'))
        {
            self.of = of.parse().unwrap_or(0);
        } else if line.starts_with("installing ") && line.ends_with("...") && self.number < self.of
        {
            self.number += 1;
            let (number, of) = (self.number, self.of);
            return Some(Progress::Package { number, of });
        } else if line.starts_with(":: Running post-transaction hooks") {
            return Some(Progress::at(Stage::StartUp));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_only_what_pacman_says() {
        let mut counter = Counter::default();
        let mut seen = vec![];
        for line in [
            "installing too-early...",
            "Packages (2) linux-7.3-1  base-3-3",
            "Total Installed Size:  900.00 MiB",
            "checking package integrity...",
            ":: Processing package changes...",
            "installing linux...",
            "Optional dependencies for linux",
            "installing base...",
            "installing one-too-many...",
            ":: Running post-transaction hooks...",
            "( 1/12) Creating system user accounts...",
        ] {
            seen.extend(counter.line(line));
        }
        assert_eq!(
            seen,
            [
                Progress::Package { number: 1, of: 2 },
                Progress::Package { number: 2, of: 2 },
                Progress::at(Stage::StartUp),
            ]
        );
    }
    #[test]
    fn is_one_json_object() {
        let failed = Progress::Failed {
            doing: Stage::StartUp,
            disk: State::Erased,
            reason: "a\n\"b\"".into(),
        };
        let text = serde_json::to_string(&failed).unwrap();
        assert_eq!(
            text,
            r#"{"event":"failed","doing":"start-up","disk":"erased","reason":"a\n\"b\""}"#
        );
        assert_eq!(serde_json::from_str::<Progress>(&text).unwrap(), failed);
        assert!(Stage::ALL.is_sorted());
    }
}
