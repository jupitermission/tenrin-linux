//! The five questions and what follows them, run by an ordinary user. Nothing
//! here writes to a disk: that is asked of a `Backend`.
mod app;
mod keys;
mod page;
mod terminal;

use crate::{settings::Secret, Choices, Identity, Progress, Settings};
use anyhow::Result;
use std::sync::mpsc::Receiver;
pub(crate) use terminal::wake;

/// Every answer but the password.
pub(crate) struct Answers {
    pub settings: Settings,
    pub disk: Identity,
    /// The word as the person typed it on the last question.
    pub confirmation: String,
}

/// What an install sends back.
pub(crate) enum News {
    Progress(Progress),
    /// Finished, carrying the one-time recovery key (wiped on drop).
    Done(Option<Secret>),
    /// It ended without saying whether it worked. Anything it did say.
    #[cfg_attr(feature = "rehearsal-hooks", allow(dead_code))]
    Lost(String),
}

/// What the screens need done for them: for real, or made up for the preview.
pub(crate) trait Backend {
    /// Why this computer can't be used.
    fn refusal(&self) -> Option<String>;
    /// True on the live stick, so the person can still pick a keyboard layout
    /// for the live session even when this computer cannot be installed on.
    fn ask_keyboard_when_refused(&self) -> bool {
        false
    }
    /// The layout already chosen earlier in this live session, if any.
    fn current_keyboard(&self) -> Option<String> {
        None
    }
    /// Returns only once the layout is in use.
    fn set_keyboard(&mut self, layout: &str) -> Result<()>;
    fn choices(&mut self) -> Result<Choices>;
    /// Starts the install. Call `wake` after sending each piece of news.
    fn install(&mut self, answers: &Answers, password: Secret) -> Result<Receiver<News>>;
    /// True if the screens should close now, rather than wait for the computer.
    fn restart(&mut self) -> Result<bool>;
    /// A line shown above everything, for the preview.
    fn banner(&self) -> Option<&'static str>;
}

/// Runs until the person leaves. True unless the installer refused to start.
pub(crate) fn run(backend: &mut dyn Backend) -> Result<bool> {
    let mut terminal = terminal::Terminal::open()?;
    let mut app = app::App::new(backend);
    while !app.finished() {
        let idle = !terminal.busy();
        if idle || app.looking() {
            terminal.draw(&mut app)?;
        }
        // Anything slow comes after the screen has answered the key.
        if app.work(idle) {
            continue;
        }
        match terminal.wait()? {
            terminal::Happened::Key(key) => {
                if let Some(key) = terminal.target(key) {
                    app.handle(key);
                }
                // It may have opened another screen, where a click on the same
                // place means something else.
                terminal.forget_targets();
            }
            terminal::Happened::Woken => app.listen(),
            // Ended from outside: the terminal is put back as this returns.
            terminal::Happened::Ended(signal) => {
                drop(terminal);
                std::process::exit(128 + signal);
            }
        }
    }
    Ok(!app.refused())
}
