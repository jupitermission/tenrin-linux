//! The screens with made-up disks and a made-up install, to look at and to
//! test. It has no way to ask for anything real: a build with this in it has
//! neither the root half nor the code that starts it.
use crate::{
    guard,
    screens::{self, wake, Answers, Backend, News},
    settings::Secret,
    Choices, Disk, Progress, Stage, State,
};
use anyhow::{ensure, Result};
use std::{
    sync::mpsc::{channel, Receiver},
    thread,
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Play {
    Success,
    Failure,
    Crash,
}

pub(crate) fn run(play: Play) -> Result<bool> {
    ensure!(
        unsafe { libc::geteuid() } != 0,
        "The preview is for an ordinary user, not root"
    );
    crate::no_crash_dumps()?;
    let finished = screens::run(&mut Preview(play))?;
    println!("That was the preview. Nothing was written.");
    Ok(finished)
}

struct Preview(Play);
impl Backend for Preview {
    fn refusal(&self) -> Option<String> {
        None
    }
    fn set_keyboard(&mut self, _layout: &str) -> Result<()> {
        Ok(())
    }
    fn choices(&mut self) -> Result<Choices> {
        assert!(self.0 != Play::Crash, "The preview was asked to crash");
        // The real rules, on disks that don't exist.
        let offer = guard::sort(&disks(), Some(None), true);
        Ok(Choices {
            offered: offer.offered,
            refused: offer.refused,
            start_known: true,
        })
    }
    fn install(&mut self, answers: &Answers, password: Secret) -> Result<Receiver<News>> {
        // As the root half would look at them.
        answers.settings.check()?;
        answers.settings.check_password(password.bytes())?;
        let known = disks()
            .iter()
            .any(|d| d.identity().as_ref() == Some(&answers.disk));
        ensure!(
            known && answers.confirmation == "erase",
            "The answers are wrong"
        );
        let (sender, receiver) = channel();
        let fails = self.0 == Play::Failure;
        thread::spawn(move || {
            for news in story(fails) {
                let pause = match news {
                    News::Progress(Progress::Package { .. }) => 20,
                    _ => 500,
                };
                // Whoever was watching has gone.
                if sender.send(news).is_err() {
                    return;
                }
                wake();
                thread::sleep(Duration::from_millis(pause));
            }
        });
        Ok(receiver)
    }
    fn restart(&mut self) -> Result<bool> {
        Ok(true)
    }
    fn banner(&self) -> Option<&'static str> {
        Some("Preview: the disks are made up and nothing is written")
    }
}

const PREVIEW_RECOVERY_KEY: &str =
    "previewa-notareal-recovery-keyshown-onlyhere-foratest-aaaaaaaa-aaaaaaaa";

fn story(fails: bool) -> Vec<News> {
    const PACKAGES: usize = 120;
    let mut story = vec![];
    for stage in Stage::ALL {
        story.push(News::Progress(Progress::at(stage)));
        if stage != Stage::Packages {
            continue;
        }
        let last = if fails { PACKAGES / 2 } else { PACKAGES };
        story.extend((1..=last).map(|number| {
            News::Progress(Progress::Package {
                number,
                of: PACKAGES,
            })
        }));
        if fails {
            story.push(News::Progress(Progress::Failed {
                doing: stage,
                disk: State::Erased,
                reason: "Could not install the packages: pacman failed: error: failed to commit transaction (invalid or corrupted package)".into(),
            }));
            return story;
        }
    }
    story.push(News::Done(Some(Secret::from_bytes(
        PREVIEW_RECOVERY_KEY.as_bytes(),
    ))));
    story
}

fn disks() -> [Disk; 4] {
    let part = |kind: &str, files: &str| Disk {
        kind: "part".into(),
        parttype: Some(kind.into()),
        fstype: (!files.is_empty()).then(|| files.into()),
        ..Disk::default()
    };
    let disk = |model: &str, serial: &str, tran: &str, size, children| Disk {
        path: format!("/dev/made-up-{serial}"),
        device: format!("0:{serial}"),
        serial: Some(serial.into()),
        model: Some(model.into()),
        tran: Some(tran.into()),
        size,
        kind: "disk".into(),
        children,
        ..Disk::default()
    };
    const ESP: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
    let windows = vec![
        part(ESP, "vfat"),
        part("ebd0a0a2-b9e5-4433-87c0-68b6b72699c7", "ntfs"),
        part("de94bba4-06d1-4d40-a16a-bfd50179d6ac", "ntfs"),
    ];
    let linux = vec![
        part(ESP, "vfat"),
        part("4f68bce3-e8cd-4db1-96e7-fbcaf984b709", "crypto_LUKS"),
    ];
    let long =
        "Very Long Name External Desktop Drive With Built-in Hub And Backup Button Second Edition";
    let mut refused = disk("Pocket Stick", "4", "usb", 64_000_000_000, vec![]);
    refused.serial = None;
    [
        disk("Nimbus 900 Pro", "1", "nvme", 1_000_204_886_016, windows),
        disk("Harbour T7", "2", "usb", 512_110_190_592, linux),
        disk(long, "3", "usb", 4_000_787_030_016, vec![]),
        refused,
    ]
}
