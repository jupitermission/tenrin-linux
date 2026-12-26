//! What both compositors share: a socket for questions, and a second one that
//! says when something changed.

use crate::{Desktop, Error, Result, Update};
use std::io::{self, BufRead, BufReader};
use std::ops::ControlFlow;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

/// How long to wait for an answer before giving up.
const ANSWER: Duration = Duration::from_secs(2);
/// Events come in bursts. Wait this long for a quiet moment...
const QUIET: Duration = Duration::from_millis(10);
/// ...but never hold a change back longer than this.
const LONGEST: Duration = Duration::from_millis(50);

pub(crate) fn connect(path: &Path) -> Result<UnixStream> {
    let stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(ANSWER))?;
    stream.set_write_timeout(Some(ANSWER))?;
    Ok(stream)
}

pub(crate) struct Source<'a> {
    /// Connects to the socket that reports changes.
    pub open: &'a dyn Fn() -> Result<BufReader<UnixStream>>,
    /// Whether a line on it could mean the desktop changed.
    pub matters: &'a dyn Fn(&[u8]) -> bool,
    pub read: &'a dyn Fn() -> Result<Desktop>,
}

/// An event only says when to look. The desktop is read whole each time, so a
/// missed event can't leave the caller with something out of date.
pub(crate) fn follow(source: Source, on: &mut dyn FnMut(Update) -> ControlFlow<()>) {
    let mut tries = 0;
    loop {
        let Err(why) = session(&source, &mut tries, on) else {
            return;
        };
        tries += 1;
        if on(Update::Lost { tries, why }).is_break() {
            return;
        }
        std::thread::sleep(pause(tries));
    }
}

fn pause(tries: u32) -> Duration {
    Duration::from_millis(100 << (tries - 1).min(4)).min(Duration::from_secs(1))
}

/// One connection. `Ok` means the caller asked to stop.
fn session(
    source: &Source,
    tries: &mut u32,
    on: &mut dyn FnMut(Update) -> ControlFlow<()>,
) -> Result<()> {
    // Listen first, then look: a change in between is still heard.
    let mut events = Events {
        from: (source.open)()?,
        line: Vec::new(),
    };
    let mut last = (source.read)()?;
    *tries = 0;
    if on(Update::Desktop(last.clone())).is_break() {
        return Ok(());
    }
    loop {
        while !(source.matters)(&events.next(None)?.unwrap_or_default()) {}
        let started = Instant::now();
        while started.elapsed() < LONGEST && events.next(Some(QUIET))?.is_some() {}
        let now = (source.read)()?;
        if now != last {
            last = now;
            if on(Update::Desktop(last.clone())).is_break() {
                return Ok(());
            }
        }
    }
}

struct Events {
    from: BufReader<UnixStream>,
    line: Vec<u8>,
}

impl Events {
    /// The next line, or `None` if `wait` ran out first. Half a line is kept
    /// for next time.
    fn next(&mut self, wait: Option<Duration>) -> Result<Option<Vec<u8>>> {
        self.from.get_ref().set_read_timeout(wait)?;
        match self.from.read_until(b'\n', &mut self.line) {
            Ok(_) if self.line.ends_with(b"\n") => Ok(Some(std::mem::take(&mut self.line))),
            Ok(_) => Err(Error::Io(io::ErrorKind::UnexpectedEof.into())),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}
