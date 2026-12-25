//! A made-up terminal: it runs the program, types, and keeps the screen as a
//! person would see it.
#![allow(dead_code)] // Each test file uses only some of it.
use std::{
    fs::File,
    io::{Read, Write},
    mem::MaybeUninit,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    process::{Child, Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

pub type Settings = (u32, u32, u32, Vec<u8>);

pub struct Terminal {
    near: File,
    far: OwnedFd,
    child: Child,
    columns: usize,
    cells: Vec<Vec<char>>,
    at: (usize, usize),
    /// Everything that came out.
    pub raw: Vec<u8>,
    /// The settings before the program could change them.
    pub before: Settings,
    unread: Vec<u8>,
}

fn size(columns: usize, rows: usize) -> libc::winsize {
    libc::winsize {
        ws_col: columns as u16,
        ws_row: rows as u16,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

fn settings(far: &OwnedFd) -> Settings {
    let mut t = MaybeUninit::<libc::termios>::uninit();
    let got = unsafe { libc::tcgetattr(far.as_raw_fd(), t.as_mut_ptr()) };
    assert_eq!(got, 0);
    let t = unsafe { t.assume_init() };
    (t.c_iflag, t.c_oflag, t.c_lflag, t.c_cc.to_vec())
}

impl Terminal {
    pub fn run(args: &[&str], columns: usize, rows: usize) -> Self {
        Self::start(None, "foot", args, columns, rows)
    }

    pub fn run_with_term(term: &str, args: &[&str], columns: usize, rows: usize) -> Self {
        Self::start(None, term, args, columns, rows)
    }

    /// Runs it with a made-up file laid over a real one, such as a firmware
    /// setting. A private user and mount namespace (`unshare`, no real root)
    /// does it for this program only. None where the real file is missing or
    /// namespaces aren't allowed, such as some containers.
    pub fn run_faking(
        file: &str,
        contents: &[u8],
        args: &[&str],
        columns: usize,
        rows: usize,
    ) -> Option<Self> {
        std::fs::metadata(file).ok()?;
        let probe = Command::new("/usr/bin/unshare")
            .args(["-r", "-m", "/usr/bin/true"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()?;
        if !probe.success() {
            return None;
        }
        let fake = std::env::temp_dir().join(format!("tenrin-fake-{}", std::process::id()));
        std::fs::write(&fake, contents).unwrap();
        let fake = fake.to_str().unwrap().to_owned();
        Some(Self::start(
            Some((&fake, file)),
            "foot",
            args,
            columns,
            rows,
        ))
    }

    fn start(
        fake: Option<(&str, &str)>,
        term: &str,
        args: &[&str],
        columns: usize,
        rows: usize,
    ) -> Self {
        let (mut near, mut far) = (0, 0);
        let made = unsafe {
            libc::openpty(
                &mut near,
                &mut far,
                std::ptr::null_mut(),
                std::ptr::null(),
                &size(columns, rows),
            )
        };
        assert_eq!(made, 0);
        let (near, far) = unsafe { (File::from_raw_fd(near), OwnedFd::from_raw_fd(far)) };
        unsafe { libc::fcntl(near.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
        let end = || Stdio::from(far.try_clone().unwrap());
        let program = env!("CARGO_BIN_EXE_tenrin-installer");
        let mut command = match fake {
            None => Command::new(program),
            Some((from, over)) => {
                let mut c = Command::new("/usr/bin/unshare");
                c.args(["-r", "-m", "/usr/bin/sh", "-c"])
                    .arg(r#"/usr/bin/mount --bind "$1" "$2" && shift 2 && exec "$@""#)
                    .args(["sh", from, over, program]);
                c
            }
        };
        command
            .args(args)
            // Nothing of the person running the test, their desktop above all.
            .env_clear()
            .env("TERM", term)
            .current_dir("/")
            .stdin(end())
            .stdout(end())
            .stderr(end());
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                libc::ioctl(0, libc::TIOCSCTTY, 0);
                Ok(())
            });
        }
        let before = settings(&far);
        let child = command.spawn().unwrap();
        Self {
            near,
            far,
            child,
            columns,
            cells: vec![vec![' '; columns]; rows],
            at: (0, 0),
            raw: vec![],
            before,
            unread: vec![],
        }
    }

    /// The far end's settings, as a shell would find them afterwards.
    pub fn settings(&self) -> Settings {
        settings(&self.far)
    }

    pub fn resize(&mut self, columns: usize, rows: usize) {
        self.columns = columns;
        self.cells = vec![vec![' '; columns]; rows];
        // Anything before it was drawn for the old size.
        while self.read(Duration::from_millis(100)) {}
        self.cells = vec![vec![' '; columns]; rows];
        let size = size(columns, rows);
        unsafe { libc::ioctl(self.near.as_raw_fd(), libc::TIOCSWINSZ, &size) };
    }

    pub fn press(&mut self, keys: &str) {
        self.near.write_all(keys.as_bytes()).unwrap();
    }
    /// Clicks the middle of the first place these words are.
    pub fn click(&mut self, words: &str) {
        let (y, x) = self
            .rows()
            .iter()
            .enumerate()
            .find_map(|(y, row)| Some((y, row[..row.find(words)?].chars().count())))
            .unwrap_or_else(|| panic!("no {words} in\n{}", self.rows().join("\n")));
        let x = x + words.chars().count() / 2;
        self.press(&format!("\x1b[<0;{0};{1}M\x1b[<0;{0};{1}m", x + 1, y + 1));
    }
    pub fn signal(&self, signal: i32) {
        unsafe { libc::kill(self.child.id() as i32, signal) };
    }

    pub fn rows(&self) -> Vec<String> {
        let row = |r: &Vec<char>| r.iter().collect::<String>().trim_end().to_owned();
        self.cells.iter().map(row).collect()
    }
    /// The screen as one line, so wrapping doesn't matter.
    pub fn text(&self) -> String {
        let all = self.rows().join(" ");
        all.split_whitespace().collect::<Vec<_>>().join(" ")
    }
    /// Waits until the words are on the screen.
    pub fn see(&mut self, words: &str) {
        let start = Instant::now();
        while !self.text().contains(words) {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "never saw {words:?}:\n{}",
                self.rows().join("\n")
            );
            self.read(Duration::from_millis(100));
        }
    }
    pub fn end(&mut self) -> ExitStatus {
        let start = Instant::now();
        loop {
            self.read(Duration::from_millis(20));
            if let Some(status) = self.child.try_wait().unwrap() {
                while self.read(Duration::from_millis(20)) {}
                return status;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "never ended");
        }
    }

    /// Takes in the next piece of what comes out, so that nothing shown only
    /// briefly is missed. False if nothing came within the limit.
    fn read(&mut self, limit: Duration) -> bool {
        let mut fd = libc::pollfd {
            fd: self.near.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        if unsafe { libc::poll(&mut fd, 1, limit.as_millis() as i32) } <= 0 {
            return false;
        }
        let mut bytes = [0; 4096];
        let Ok(n) = self.near.read(&mut bytes) else {
            return false;
        };
        self.raw.extend(&bytes[..n]);
        self.unread.extend(&bytes[..n]);
        self.draw();
        n > 0
    }

    fn draw(&mut self) {
        let bytes = std::mem::take(&mut self.unread);
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == 0x1b {
                let Some(end) = bytes[i..]
                    .iter()
                    .skip(2)
                    .position(|c| (0x40..=0x7e).contains(c))
                else {
                    break;
                };
                let end = i + 2 + end;
                let inside = String::from_utf8_lossy(&bytes[i + 2..end]).into_owned();
                self.code(&inside, bytes[end]);
                i = end + 1;
                continue;
            }
            let length = match bytes[i] {
                0..=0x7f => 1,
                0xc0..=0xdf => 2,
                0xe0..=0xef => 3,
                _ => 4,
            };
            let Some(whole) = bytes.get(i..i + length) else {
                break;
            };
            match std::str::from_utf8(whole).unwrap().chars().next().unwrap() {
                '\r' => self.at.0 = 0,
                '\n' => self.at.1 = (self.at.1 + 1).min(self.cells.len() - 1),
                c => {
                    let (x, y) = self.at;
                    if let Some(cell) = self.cells.get_mut(y).and_then(|row| row.get_mut(x)) {
                        *cell = c;
                    }
                    self.at.0 = (x + 1).min(self.columns);
                }
            }
            i += length;
        }
        self.unread = bytes[i..].to_vec();
    }
    fn code(&mut self, inside: &str, letter: u8) {
        match letter {
            b'H' => {
                let mut n = inside.split(';').map(|n| n.parse::<usize>().unwrap_or(1));
                let y = n.next().unwrap_or(1);
                self.at = (n.next().unwrap_or(1) - 1, y - 1);
            }
            b'J' => self.cells.iter_mut().for_each(|row| row.fill(' ')),
            b'K' => {
                if let Some(row) = self.cells.get_mut(self.at.1) {
                    row.fill(' ');
                }
            }
            // Colours, and things switched on and off.
            b'm' | b'h' | b'l' => {}
            _ => panic!("unexpected code {inside}{}", letter as char),
        }
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Everything switched on has been switched off, in the order it ended.
pub fn assert_put_back(raw: &[u8]) {
    let raw = String::from_utf8_lossy(raw);
    for (on, off) in [
        ("?1049h", "?1049l"),
        ("?1000h", "?1000l"),
        ("?1006h", "?1006l"),
        ("?2004h", "?2004l"),
        ("?25l", "?25h"),
        ("?7l", "?7h"),
    ] {
        let (on, off) = (raw.rfind(on).unwrap(), raw.rfind(off).unwrap());
        assert!(on < off, "left switched on");
    }
}
