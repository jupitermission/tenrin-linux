//! The terminal itself: keys in, pages out, and putting everything back however
//! the program ends.
use super::{
    app::App,
    keys::{Key, Keys},
    page::{can_show, Laid, Tone},
};
use anyhow::{ensure, Context, Result};
use std::{
    io::{Error, ErrorKind, IsTerminal, Write},
    mem::MaybeUninit,
    sync::{
        atomic::{AtomicBool, AtomicI32, Ordering},
        OnceLock,
    },
};

/// Another screen of its own, so what was there comes back; no cursor; clicks;
/// pastes marked as such; no line breaks of the terminal's own.
const ENTER: &str = "\x1b[?1049h\x1b[2J\x1b[?25l\x1b[?1000h\x1b[?1006h\x1b[?2004h\x1b[?7l";
/// The plain text screen has no second screen, so it is cleared as well.
const LEAVE: &str =
    "\x1b[0m\x1b[?7h\x1b[?2004l\x1b[?1006l\x1b[?1000l\x1b[2J\x1b[H\x1b[?1049l\x1b[?25h";

static BEFORE: OnceLock<libc::termios> = OnceLock::new();
static CHANGED: AtomicBool = AtomicBool::new(false);
static WAKE: AtomicI32 = AtomicI32::new(-1);
const ENDINGS: [i32; 4] = [libc::SIGTERM, libc::SIGHUP, libc::SIGINT, libc::SIGQUIT];

/// Puts the terminal back, once, however often it is called.
fn put_back() {
    if CHANGED.swap(false, Ordering::SeqCst) {
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(LEAVE.as_bytes()).and_then(|()| out.flush());
        if let Some(before) = BEFORE.get() {
            // TCSAFLUSH drops keys still waiting: they were meant for here.
            unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, before) };
        }
    }
}

fn tell_main(byte: u8) {
    unsafe { libc::write(WAKE.load(Ordering::SeqCst), (&raw const byte).cast(), 1) };
}
/// Has the screens look at their news. Safe from any thread.
pub(crate) fn wake() {
    tell_main(0);
}
extern "C" fn signalled(signal: i32) {
    // write may change errno under whatever was interrupted.
    unsafe {
        let errno = *libc::__errno_location();
        tell_main(signal as u8);
        *libc::__errno_location() = errno;
    }
}

pub(crate) enum Happened {
    Key(Key),
    /// There is news, or the window changed size.
    Woken,
    Ended(i32),
}

pub(crate) struct Terminal {
    keys: Keys,
    woken: i32,
    laid: Laid,
    /// The plain text screen, whose font has fewer signs.
    plain: bool,
}
impl Drop for Terminal {
    fn drop(&mut self) {
        put_back();
    }
}

impl Terminal {
    pub(crate) fn open() -> Result<Self> {
        ensure!(
            std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
            "The installer needs a terminal to ask its questions in"
        );
        let mut ends = [0; 2];
        let flags = libc::O_CLOEXEC | libc::O_NONBLOCK;
        ensure!(
            unsafe { libc::pipe2(ends.as_mut_ptr(), flags) } == 0,
            "Could not get ready for the keyboard: {}",
            Error::last_os_error()
        );
        WAKE.store(ends[1], Ordering::SeqCst);

        let mut before = MaybeUninit::<libc::termios>::uninit();
        ensure!(
            unsafe { libc::tcgetattr(0, before.as_mut_ptr()) } == 0,
            "Could not read the terminal's settings: {}",
            Error::last_os_error()
        );
        let before = *BEFORE.get_or_init(|| unsafe { before.assume_init() });
        // First, so that a panic's words come out on the ordinary screen.
        let usual = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            put_back();
            usual(info);
        }));
        for signal in ENDINGS.into_iter().chain([libc::SIGWINCH]) {
            let mut action = unsafe { std::mem::zeroed::<libc::sigaction>() };
            action.sa_sigaction = signalled as extern "C" fn(i32) as usize;
            action.sa_flags = libc::SA_RESTART;
            unsafe { libc::sigaction(signal, &action, std::ptr::null_mut()) };
        }
        // Being stopped would leave the terminal as it is now.
        unsafe { libc::signal(libc::SIGTSTP, libc::SIG_IGN) };

        CHANGED.store(true, Ordering::SeqCst);
        let terminal = Self {
            keys: Keys::new(),
            woken: ends[0],
            laid: Laid::default(),
            plain: std::env::var("TERM").is_ok_and(|term| term == "linux"),
        };
        let mut raw = before;
        unsafe { libc::cfmakeraw(&mut raw) };
        ensure!(
            unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, &raw) } == 0,
            "Could not change the terminal's settings: {}",
            Error::last_os_error()
        );
        show(ENTER)?;
        Ok(terminal)
    }

    pub(crate) fn draw(&mut self, app: &mut App) -> Result<()> {
        let (columns, rows) = size();
        self.laid = app.page(self.plain).lay(columns, rows);
        app.keep_scroll_within(self.laid.scroll_end);
        show(&paint(&self.laid, rows))
    }

    /// What a click means, by the page that was on screen.
    pub(crate) fn target(&self, key: Key) -> Option<Key> {
        match key {
            Key::Click { x, y } => self.laid.target(x, y),
            key => Some(key),
        }
    }
    pub(crate) fn forget_targets(&mut self) {
        self.laid = Laid::default();
    }

    pub(crate) fn wait(&mut self) -> Result<Happened> {
        // Read already. Each is handed over by itself, never kept in a list, as
        // it may be part of a password.
        if self.keys.waiting() {
            if let Some(key) = self.keys.next(false) {
                return Ok(Happened::Key(key));
            }
            // It meant nothing here, such as a button let go. Say so, as the
            // page may still be waiting to be drawn.
            if !self.keys.waiting() {
                return Ok(Happened::Woken);
            }
        }
        loop {
            // A lone Esc and the start of a longer code look the same at first.
            let limit = if self.keys.waiting() { 50 } else { -1 };
            let watch = |fd| libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let mut fds = [watch(0), watch(self.woken)];
            let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, limit) };
            if ready < 0 {
                let error = Error::last_os_error();
                if error.kind() == ErrorKind::Interrupted {
                    continue;
                }
                return Err(error).context("Could not wait for a key");
            }
            if fds[1].revents != 0 {
                let mut bytes = [0u8; 64];
                let n = unsafe { libc::read(self.woken, bytes.as_mut_ptr().cast(), bytes.len()) };
                let told = &bytes[..usize::try_from(n).unwrap_or(0)];
                let ended = ENDINGS.into_iter().find(|&s| told.contains(&(s as u8)));
                return Ok(ended.map_or(Happened::Woken, Happened::Ended));
            }
            if fds[0].revents != 0 {
                let room = self.keys.room();
                let n = unsafe { libc::read(0, room.as_mut_ptr().cast(), room.len()) };
                match usize::try_from(n) {
                    Ok(0) => return Ok(Happened::Ended(libc::SIGHUP)),
                    Ok(n) => self.keys.added(n),
                    Err(_) if Error::last_os_error().kind() == ErrorKind::Interrupted => continue,
                    // The terminal has gone.
                    Err(_) => return Ok(Happened::Ended(libc::SIGHUP)),
                }
            }
            if let Some(key) = self.keys.next(ready == 0) {
                return Ok(Happened::Key(key));
            }
            if !self.keys.waiting() {
                return Ok(Happened::Woken);
            }
        }
    }

    /// Whether more keys are already here, so drawing can wait for the last.
    pub(crate) fn busy(&self) -> bool {
        let mut fd = libc::pollfd {
            fd: 0,
            events: libc::POLLIN,
            revents: 0,
        };
        self.keys.waiting() || unsafe { libc::poll(&mut fd, 1, 0) } > 0
    }
}

fn size() -> (usize, usize) {
    let mut size = unsafe { std::mem::zeroed::<libc::winsize>() };
    let known = unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut size) } == 0
        && size.ws_col > 0
        && size.ws_row > 0;
    if known {
        (size.ws_col.into(), size.ws_row.into())
    } else {
        (80, 24)
    }
}

fn show(text: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    out.write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .context("Could not write to the terminal")
}

/// The whole screen in one go, so nothing flickers. The only codes in it are
/// the ones written here: what the page holds is drawn character by character.
fn paint(laid: &Laid, rows: usize) -> String {
    let mut out = String::from("\x1b[?25l");
    for (y, row) in laid.rows.iter().enumerate().take(rows) {
        out += &format!(
            "\x1b[{};1H\x1b[0m\x1b[2K\x1b[{};{}H",
            y + 1,
            y + 1,
            laid.left + 1
        );
        let mut tone = Tone::Plain;
        for cell in row {
            if cell.tone != tone {
                tone = cell.tone;
                out += tone.code();
            }
            out.push(match cell.c {
                '\u{a0}' => ' ',
                c if !can_show(c) => '?',
                c => c,
            });
        }
    }
    if laid.rows.is_empty() {
        out += "\x1b[0m\x1b[2J";
    }
    if let Some((x, y)) = laid.cursor {
        out += &format!("\x1b[0m\x1b[{};{}H\x1b[?25h", y + 1, x + 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::page::{Line, Page};
    use super::*;

    #[test]
    fn nothing_on_a_page_can_steer_the_terminal() {
        let page = Page {
            body: vec![Line::new("a\u{1b}[2Jb\u{9b}c\u{202e}\n", Tone::Plain)],
            ..Page::default()
        };
        let out = paint(&page.lay(40, 1), 1);
        assert!(out.ends_with("a?[2Jb?c??"), "{out:?}");
    }
    #[test]
    fn leaving_undoes_everything_entering_did() {
        for code in ["1049", "1000", "1006", "2004"] {
            assert!(ENTER.contains(&format!("\x1b[?{code}h")));
            assert!(LEAVE.contains(&format!("\x1b[?{code}l")));
        }
        for code in ["25", "7"] {
            assert!(ENTER.contains(&format!("\x1b[?{code}l")));
            assert!(LEAVE.contains(&format!("\x1b[?{code}h")));
        }
    }
}
