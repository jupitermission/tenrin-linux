//! The root half: `sudo -n tenrin-installer install`. It trusts nothing it is
//! sent. One line of JSON comes in with the answers, then the password itself;
//! progress goes out, one JSON object to a line. Everything the tools say goes
//! to a log in memory that only root can read.
use crate::{
    command,
    journal::{Journal, Phase},
    keep_in_memory, no_crash_dumps,
    screens::Answers,
    secure_boot_off,
    settings::{console_name, Secret, KEYBOARDS},
    system::install_chosen_with_journal,
    Folders, Identity, NotCleaned, Progress, Settings, Stage, State,
};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    fs::{self, DirBuilder, File, OpenOptions},
    io::{Read, Write},
    mem::ManuallyDrop,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    },
};

/// What the live stick carries.
const FOLDERS: [&str; 3] = [
    "/usr/lib/tenrin-live/packages/arch",
    "/usr/lib/tenrin-live/packages/lists",
    "/usr/lib/tenrin-live/packages/tenrin",
];
/// In memory, gone at the next restart, and never on the new disk.
const PRIVATE: &str = "/run/tenrin-installer";

/// The line before the password.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    full_name: String,
    username: String,
    layout: String,
    locale: String,
    disk: Identity,
    confirmation: String,
    password_bytes: usize,
}
impl Request {
    pub(crate) fn new(answers: &Answers, password_bytes: usize) -> Self {
        let settings = &answers.settings;
        Self {
            full_name: settings.full_name.clone(),
            username: settings.username.clone(),
            layout: settings.layout.clone(),
            locale: settings.locale.clone(),
            disk: answers.disk.clone(),
            confirmation: answers.confirmation.clone(),
            password_bytes,
        }
    }
}

/// Reads the line one byte at a time, so that none of the secret after it is
/// left in a buffer on the way.
pub(crate) fn read_line(from: &mut impl Read, most: usize) -> Result<Vec<u8>> {
    let mut line = vec![];
    let mut byte = [0];
    loop {
        from.read_exact(&mut byte)
            .context("The answers did not arrive")?;
        if byte[0] == b'\n' {
            return Ok(line);
        }
        ensure!(line.len() < most, "The answers are too long");
        line.push(byte[0]);
    }
}

fn read_request(from: &mut impl Read) -> Result<(Settings, Identity, String, Secret)> {
    let line = read_line(from, 8192)?;
    let request = serde_json::from_slice::<Request>(&line).context("The answers made no sense")?;
    let password = Secret::read(from, request.password_bytes)?;
    let settings = Settings {
        full_name: request.full_name,
        username: request.username,
        layout: request.layout,
        locale: request.locale,
    };
    ensure!(
        KEYBOARDS
            .iter()
            .any(|k| k.layout == settings.layout && k.locale == settings.locale),
        "That keyboard and language are not offered together"
    );
    settings.check()?;
    settings.check_password(password.bytes())?;
    Ok((settings, request.disk, request.confirmation, password))
}

fn must_be_root() -> Result<()> {
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "Only root can do this part of the install"
    );
    Ok(())
}

/// Opens the private folder's files: nobody else can have put them there.
fn private(name: &str, truncate: bool) -> Result<File> {
    let made = DirBuilder::new().mode(0o700).create(PRIVATE);
    if let Err(error) = made {
        ensure!(
            error.kind() == std::io::ErrorKind::AlreadyExists,
            "Could not make {PRIVATE}: {error}"
        );
    }
    let folder = fs::symlink_metadata(PRIVATE)?;
    ensure!(
        folder.is_dir() && folder.uid() == 0 && folder.permissions().mode() & 0o077 == 0,
        "{PRIVATE} isn't the installer's own"
    );
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(truncate)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(format!("{PRIVATE}/{name}"))
        .with_context(|| format!("Could not open {PRIVATE}/{name}"))
}

/// Stopping part-way would leave the disk half done, so nothing that asks is
/// listened to. The tools started from here ignore them too.
fn cannot_be_stopped() {
    for signal in [
        libc::SIGHUP,
        libc::SIGINT,
        libc::SIGQUIT,
        libc::SIGTERM,
        libc::SIGTSTP,
        libc::SIGPIPE,
    ] {
        unsafe { libc::signal(signal, libc::SIG_IGN) };
    }
}

/// Keeps the screens' line for progress and turns the ordinary output, the
/// tools' included, to the log.
fn turn_output_to(log: &File) -> Result<File> {
    let error = || std::io::Error::last_os_error();
    let screens = unsafe { libc::fcntl(1, libc::F_DUPFD_CLOEXEC, 3) };
    ensure!(
        screens >= 0,
        "Could not keep the screens' line: {}",
        error()
    );
    let screens = unsafe { File::from_raw_fd(screens) };
    for fd in [1, 2] {
        ensure!(
            unsafe { libc::dup2(log.as_raw_fd(), fd) } >= 0,
            "Could not open the log: {}",
            error()
        );
    }
    Ok(screens)
}

fn say(to: &mut impl Write, progress: &Progress) {
    if let Ok(mut line) = serde_json::to_vec(progress) {
        line.push(b'\n');
        // Nobody may be listening any more. The install goes on.
        let _ = to.write_all(&line);
    }
}

/// A line of our own in the log. println would panic if it couldn't be written.
fn note(words: &str) {
    let _ = writeln!(std::io::stdout(), "== {words}");
}

fn left_as(stage: Stage, error: &anyhow::Error) -> State {
    if stage < Stage::Erase {
        State::Unchanged
    } else if error.is::<NotCleaned>() {
        State::Stuck
    } else {
        State::Erased
    }
}

/// True if Tenrin is on the disk.
pub(crate) fn install() -> bool {
    // Standard input by itself, as Rust's own keeps a copy of what it reads.
    let mut input = ManuallyDrop::new(unsafe { File::from_raw_fd(0) });
    let mut early = ManuallyDrop::new(unsafe { File::from_raw_fd(1) });
    let ready = (|| {
        no_crash_dumps()?;
        cannot_be_stopped();
        must_be_root()?;
        secure_boot_off()?;
        std::env::set_current_dir("/")?;
        let lock = private("lock", false)?;
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::WouldBlock {
                return Ok(None);
            }
            return Err(error).context("Could not lock the installer's folder");
        }
        let journal = Journal::from_file(private("journal.jsonl", true)?);
        let screens = turn_output_to(&private("install.log", true)?)?;
        Ok::<_, anyhow::Error>(Some((lock, screens, journal)))
    })();
    let failed = |doing, disk, error: anyhow::Error| Progress::Failed {
        doing,
        disk,
        reason: format!("{error:#}"),
    };
    let (_lock, screens, mut journal) = match ready {
        Ok(Some(ready)) => ready,
        Ok(None) => {
            say(&mut *early, &Progress::Busy);
            return false;
        }
        Err(error) => {
            say(&mut *early, &failed(Stage::Check, State::Unchanged, error));
            return false;
        }
    };

    let stage = Cell::new(Stage::Check);
    let tell = |progress: Progress| {
        if let Progress::Stage { stage: now } = progress {
            stage.set(now);
            note(now.words());
        }
        say(&mut &screens, &progress);
    };
    let result = match read_request(&mut *input) {
        Ok((settings, disk, confirmation, password)) => {
            let [arch, lists, tenrin] = FOLDERS.map(String::from);
            let folders = Folders {
                arch,
                lists,
                tenrin,
            };
            install_chosen_with_journal(
                &disk,
                &confirmation,
                password.bytes(),
                &settings,
                &folders,
                &tell,
                &mut journal,
            )
        }
        Err(error) => {
            journal.fail(Phase::Answers, None, &error);
            Err(error)
        }
    };
    let installed = match result {
        Ok(installed) => installed,
        Err(error) => {
            note(&format!("{error:#}"));
            let disk = left_as(stage.get(), &error);
            say(&mut &screens, &failed(stage.get(), disk, error));
            return false;
        }
    };
    // Nothing is left to protect, so a shutdown needn't wait for this program.
    unsafe { libc::signal(libc::SIGTERM, libc::SIG_DFL) };
    // The stick may come out next.
    keep_in_memory();
    let key = installed.recovery_key;
    say(
        &mut &screens,
        &Progress::Done {
            recovery_key_bytes: key.bytes().len(),
        },
    );
    let _ = (&screens).write_all(key.bytes());
    drop(key);
    if asked_to_restart(&mut *input) {
        restart();
    }
    true
}

/// Only the word itself counts. Screens that end, for any reason, close the
/// line, and that is not asking.
fn asked_to_restart(input: &mut impl Read) -> bool {
    read_line(input, 16).is_ok_and(|line| line == b"restart")
}

/// Straight to the kernel. An ordinary shutdown starts programs from the stick,
/// which may be out by now, and could wait for them for ever. The new disk is
/// already closed and written, and the live system keeps nothing.
fn restart() {
    unsafe {
        libc::sync();
        libc::reboot(libc::RB_AUTOBOOT);
    }
}

/// Changes the plain text screens' layout. Writes nothing.
pub(crate) fn keyboard(layout: &str) -> Result<()> {
    let name = console_name(layout)?;
    must_be_root()?;
    let out = command("loadkeys", &[name])
        .output()
        .context("Could not start loadkeys")?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        bail!("loadkeys failed: {}", said.trim());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::tests::good;

    fn request() -> Request {
        let answers = Answers {
            settings: good(),
            disk: Identity {
                serial: "a".into(),
                wwn: None,
                model: Some("Model".into()),
                size: 1 << 40,
            },
            confirmation: "erase".into(),
        };
        Request::new(&answers, 9)
    }
    fn send(request: &Request, password: &str) -> Result<(Settings, Identity, String, Secret)> {
        let mut bytes = serde_json::to_vec(request).unwrap();
        bytes.push(b'\n');
        bytes.extend(password.as_bytes());
        read_request(&mut &bytes[..])
    }

    #[test]
    fn the_answers_arrive_whole() {
        let (settings, disk, confirmation, password) =
            send(&request(), "a b cde£restart\n").unwrap();
        assert_eq!(settings.username, "ada");
        assert_eq!(disk, request().disk);
        assert_eq!(confirmation, "erase");
        // Exactly as long as it was said to be, with the rest left unread.
        assert_eq!(password.bytes(), "a b cde£".as_bytes());
        // It has no place in the line that is read as text.
        let line = serde_json::to_string(&request()).unwrap();
        assert!(line.contains("password_bytes") && !line.contains("a b cde£"));
    }
    #[test]
    fn nothing_the_screens_send_is_trusted() {
        type Change = fn(&mut Request);
        let changes: [(Change, &str); 8] = [
            (|r| r.username = "root".into(), "itself"),
            (|r| r.full_name = "a:b".into(), "full name"),
            (|r| r.layout = "gb; x".into(), "not offered together"),
            (|r| r.locale = "de_DE.UTF-8".into(), "not offered together"),
            (|r| r.password_bytes = 0, "wrong length"),
            (|r| r.password_bytes = 257, "wrong length"),
            (|r| r.password_bytes = 10, "did not arrive"),
            (|r| r.full_name = "a".repeat(9000), "too long"),
        ];
        for (change, words) in changes {
            let mut request = request();
            change(&mut request);
            let error = send(&request, "abcdefghi").err().unwrap().to_string();
            assert!(error.contains(words), "{error}");
        }
        let error = send(&request(), "abcdef\u{e9}g").err().unwrap().to_string();
        assert!(error.contains("keyboard layout") && !error.contains("ab"));
        for bad in ["", "{}", "{}\n", "no\n"] {
            assert!(read_request(&mut bad.as_bytes()).is_err());
        }
    }
    #[test]
    fn says_how_a_failure_left_the_disk() {
        let plain = anyhow::anyhow!("no");
        let stuck = anyhow::anyhow!(NotCleaned("no".into()));
        assert_eq!(left_as(Stage::Check, &plain), State::Unchanged);
        assert_eq!(left_as(Stage::Erase, &plain), State::Erased);
        assert_eq!(left_as(Stage::Finish, &stuck), State::Stuck);
    }
    #[test]
    fn restarts_only_when_asked() {
        assert!(asked_to_restart(&mut &b"restart\n"[..]));
        for other in ["", "restart", "\n", "no\n", "restart now please\n"] {
            assert!(!asked_to_restart(&mut other.as_bytes()), "{other:?}");
        }
    }
    #[test]
    fn only_known_layouts_reach_loadkeys() {
        for bad in ["", "xx", "uk", "../us", "-d"] {
            let error = keyboard(bad).unwrap_err().to_string();
            assert!(error.contains("Unknown keyboard layout"), "{error}");
        }
    }
    #[test]
    fn progress_is_one_line_each() {
        let mut out = vec![];
        say(&mut out, &Progress::at(Stage::Erase));
        say(
            &mut out,
            &Progress::Failed {
                doing: Stage::Erase,
                disk: State::Erased,
                reason: "a\nb".into(),
            },
        );
        assert_eq!(out.iter().filter(|&&b| b == b'\n').count(), 2);
    }
}
