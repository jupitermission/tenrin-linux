//! What each screen says and what each key does. Knows nothing of terminals.
use super::{
    keys::Key,
    page::{can_show, Line, Page, Tone},
    Answers, Backend, News,
};
use crate::{
    settings::{username_from, Secret, KEYBOARDS},
    Choices, Disk, Progress, Settings, Stage, State,
};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    /// This computer can't be used.
    Refused,
    Keyboard,
    Disk,
    Name,
    Password,
    Erase,
    Installing,
    Failed,
    /// Another install, started by another window, is still going.
    Busy,
    Done,
    Restarting,
}

/// A line of typed text, with a place in it where the next key goes.
#[derive(Default)]
struct Text {
    chars: Vec<char>,
    at: usize,
}
impl Text {
    fn set(&mut self, text: &str) {
        self.chars = text.chars().collect();
        self.at = self.chars.len();
    }
    fn words(&self) -> String {
        self.chars.iter().collect()
    }
    /// True if the text changed.
    fn key(&mut self, key: Key, most: usize) -> bool {
        match key {
            Key::Char(c) if can_show(c) && self.chars.len() < most => {
                self.chars.insert(self.at, c);
                self.at += 1;
                return true;
            }
            Key::Backspace if self.at > 0 => {
                self.at -= 1;
                self.chars.remove(self.at);
                return true;
            }
            Key::Delete if self.at < self.chars.len() => {
                self.chars.remove(self.at);
                return true;
            }
            Key::Ctrl('u') => {
                self.set("");
                return true;
            }
            Key::Left => self.at = self.at.saturating_sub(1),
            Key::Right => self.at = (self.at + 1).min(self.chars.len()),
            Key::Home => self.at = 0,
            Key::End => self.at = self.chars.len(),
            _ => {}
        }
        false
    }
}

struct Failure {
    doing: Option<Stage>,
    /// None when it isn't known.
    disk: Option<State>,
    reason: String,
}

pub(crate) struct App<'a> {
    backend: &'a mut dyn Backend,
    screen: Screen,
    finished: bool,
    refusal: Option<String>,
    ask_keyboard_when_refused: bool,
    /// Shown on this screen until the next key that changes something.
    problem: Option<String>,
    scroll: usize,
    field: usize,

    keyboard: usize,
    /// The layout in use now, if the installer put it there.
    applied: Option<&'static str>,
    /// Put the chosen layout in use when there's a moment.
    apply: bool,
    tried: Text,

    choices: Option<Choices>,
    look: bool,
    row: usize,
    disk: Option<Disk>,

    name: Text,
    username: Text,
    /// The person changed the username, so it no longer follows the name.
    username_own: bool,

    passwords: [Secret; 2],
    erase: Text,

    news: Option<Receiver<News>>,
    stage: Stage,
    package: Option<(usize, usize)>,
    cannot_stop: bool,
    failure: Option<Failure>,
    recovery_key: Option<Secret>,
    /// Every disk an install may have written to since this program started. It
    /// can't know about any before that.
    erased: Vec<Disk>,
}

impl<'a> App<'a> {
    pub(crate) fn new(backend: &'a mut dyn Backend) -> Self {
        let refusal = backend.refusal();
        let ask_keyboard_when_refused = backend.ask_keyboard_when_refused();
        let ask_keyboard = refusal.is_none() || ask_keyboard_when_refused;
        let current = ask_keyboard
            .then(|| backend.current_keyboard())
            .flatten()
            .and_then(|layout| KEYBOARDS.iter().position(|k| k.layout == layout));
        let (keyboard, applied, apply) = match current {
            Some(index) => (index, Some(KEYBOARDS[index].layout), false),
            None => (0, None, ask_keyboard),
        };
        Self {
            screen: if ask_keyboard {
                Screen::Keyboard
            } else {
                Screen::Refused
            },
            apply,
            backend,
            finished: false,
            refusal,
            ask_keyboard_when_refused,
            problem: None,
            scroll: 0,
            field: 0,
            keyboard,
            applied,
            tried: Text::default(),
            choices: None,
            look: false,
            row: 0,
            disk: None,
            name: Text::default(),
            username: Text::default(),
            username_own: false,
            passwords: [Secret::empty(), Secret::empty()],
            erase: Text::default(),
            news: None,
            stage: Stage::Check,
            package: None,
            cannot_stop: false,
            failure: None,
            recovery_key: None,
            erased: vec![],
        }
    }
    pub(crate) fn finished(&self) -> bool {
        self.finished
    }
    pub(crate) fn refused(&self) -> bool {
        self.refusal.is_some()
    }
    pub(crate) fn keep_scroll_within(&mut self, end: usize) {
        self.scroll = self.scroll.min(end);
    }

    fn open(&mut self, screen: Screen) {
        self.screen = screen;
        self.problem = None;
        self.scroll = 0;
        self.field = 0;
        match screen {
            Screen::Keyboard => self.tried.set(""),
            Screen::Disk => self.look = true,
            // Always typed afresh, so it is always checked against the keyboard
            // chosen last.
            Screen::Password => self.passwords.iter_mut().for_each(Secret::clear),
            Screen::Erase => self.erase.set(""),
            _ => {}
        }
    }

    /// Looking for disks comes before any more keys, as they answer a list that
    /// isn't there yet.
    pub(crate) fn looking(&self) -> bool {
        self.look
    }
    /// The slower things. True if there was one.
    pub(crate) fn work(&mut self, idle: bool) -> bool {
        if self.look {
            self.look = false;
            self.look_for_disks();
            return true;
        }
        // Only where the person stopped, not every layout passed on the way.
        if self.apply && idle {
            self.apply_keyboard();
            return true;
        }
        false
    }

    fn apply_keyboard(&mut self) -> bool {
        self.apply = false;
        let chosen = &KEYBOARDS[self.keyboard];
        if self.applied == Some(chosen.layout) {
            return true;
        }
        self.applied = None;
        match self.backend.set_keyboard(chosen.layout) {
            Ok(()) => {
                self.applied = Some(chosen.layout);
                true
            }
            Err(error) => {
                self.problem = Some(format!(
                    "The keyboard didn't change to {}. {error:#}. Press Enter to try again, or choose another.",
                    chosen.name
                ));
                false
            }
        }
    }

    fn look_for_disks(&mut self) {
        let before = self.disk.as_ref().and_then(Disk::identity);
        match self.backend.choices() {
            Ok(choices) => {
                let same = |d: &Disk| before.is_some() && d.identity() == before;
                self.row = choices.offered.iter().position(same).unwrap_or(0);
                self.choices = Some(choices);
            }
            Err(error) => {
                self.choices = None;
                self.problem = Some(format!("The disks couldn't be read. {error:#}."));
            }
        }
    }

    fn settings(&self) -> Settings {
        let keyboard = &KEYBOARDS[self.keyboard];
        Settings {
            full_name: self.name.words().trim().to_owned(),
            username: self.username.words(),
            layout: keyboard.layout.into(),
            locale: keyboard.locale.into(),
        }
    }

    pub(crate) fn handle(&mut self, key: Key) {
        if self.screen == Screen::Installing {
            if matches!(key, Key::Esc | Key::Ctrl('c')) {
                self.cannot_stop = true;
            }
            self.scroll_by(key);
            return;
        }
        if key == Key::Ctrl('c') {
            self.finished = true;
            return;
        }
        match self.screen {
            Screen::Refused => match key {
                Key::Enter => self.finished = true,
                Key::Esc if self.ask_keyboard_when_refused => self.open(Screen::Keyboard),
                Key::Esc => self.finished = true,
                key => self.scroll_by(key),
            },
            Screen::Keyboard => self.keyboard_key(key),
            Screen::Disk => self.disk_key(key),
            Screen::Name => self.name_key(key),
            Screen::Password => self.password_key(key),
            Screen::Erase => self.erase_key(key),
            Screen::Failed => match key {
                Key::Enter if self.can_try_again() => self.open(Screen::Disk),
                Key::Esc => self.finished = true,
                key => self.scroll_by(key),
            },
            Screen::Busy => match key {
                Key::Esc => self.finished = true,
                key => self.scroll_by(key),
            },
            Screen::Done if key == Key::Enter => {
                self.recovery_key = None;
                self.open(Screen::Restarting);
                match self.backend.restart() {
                    Ok(close) => self.finished = close,
                    Err(error) => {
                        self.open(Screen::Done);
                        self.problem = Some(format!(
                            "The computer didn't restart. {error:#}. Hold its power button until it switches off."
                        ));
                    }
                }
            }
            Screen::Done => self.scroll_by(key),
            Screen::Restarting | Screen::Installing => {}
        }
    }

    fn scroll_by(&mut self, key: Key) {
        match key {
            Key::Up => self.scroll = self.scroll.saturating_sub(1),
            Key::Down => self.scroll += 1,
            _ => {}
        }
    }

    /// Moves along a list, then past its end to anything below it.
    fn move_along(&mut self, key: Key, at: usize, count: usize) -> usize {
        match key {
            Key::Up if self.scroll > 0 => self.scroll -= 1,
            Key::Up => return at.saturating_sub(1),
            Key::Down if at + 1 >= count => self.scroll += 1,
            Key::Down => return at + 1,
            Key::Row(row) if row < count => return row,
            _ => {}
        }
        at
    }

    fn keyboard_key(&mut self, key: Key) {
        match key {
            Key::Esc => {
                if self.apply {
                    let _ = self.apply_keyboard();
                }
                self.finished = true;
            }
            Key::Enter => {
                self.problem = None;
                // Never go on as if a layout were in use that isn't.
                if self.apply_keyboard() {
                    if self.refusal.is_some() {
                        self.open(Screen::Refused);
                    } else {
                        self.open(Screen::Disk);
                    }
                }
            }
            Key::Up | Key::Down | Key::Row(_) => {
                let row = self.move_along(key, self.keyboard, KEYBOARDS.len());
                if row != self.keyboard {
                    self.keyboard = row;
                    self.apply = true;
                    self.problem = None;
                    self.tried.set("");
                }
            }
            key => {
                self.tried.key(key, 40);
            }
        }
    }

    fn disk_key(&mut self, key: Key) {
        let offered = self.choices.as_ref().map_or(&[][..], |c| &c.offered);
        match key {
            Key::Esc => self.open(Screen::Keyboard),
            Key::Enter => {
                if let Some(disk) = offered.get(self.row) {
                    self.disk = Some(disk.clone());
                    self.open(Screen::Name);
                }
            }
            Key::Char('r' | 'R') | Key::Again => {
                self.disk = offered.get(self.row).cloned();
                self.open(Screen::Disk);
            }
            key => self.row = self.move_along(key, self.row, offered.len()),
        }
    }

    fn name_key(&mut self, key: Key) {
        match key {
            Key::Esc => self.open(Screen::Disk),
            Key::Tab | Key::BackTab => self.field = 1 - self.field,
            Key::Up | Key::Row(0) => self.field = 0,
            Key::Down | Key::Row(_) => self.field = 1,
            Key::Enter => {
                let settings = self.settings();
                let names = settings.check_full_name();
                let name_wrong = names.is_err();
                // The username is made from the name, so both are looked at
                // once the name is right.
                let wrong = match names {
                    Err(error) => Some(error),
                    Ok(()) if self.field == 1 => settings.check_names().err(),
                    Ok(()) => None,
                };
                match wrong {
                    Some(error) => {
                        self.field = usize::from(!name_wrong);
                        self.problem = Some(format!("{error}."));
                    }
                    None if self.field == 0 => {
                        self.field = 1;
                        self.problem = None;
                    }
                    None => self.open(Screen::Password),
                }
            }
            key if self.field == 0 => {
                if self.name.key(key, 128) {
                    self.problem = None;
                    if !self.username_own {
                        self.username.set(&username_from(&self.name.words()));
                    }
                }
            }
            key => {
                if self.username.key(key, 31) {
                    self.problem = None;
                    self.username_own = !self.username.chars.is_empty();
                }
            }
        }
    }

    fn password_key(&mut self, key: Key) {
        match key {
            Key::Esc => self.open(Screen::Name),
            Key::Tab | Key::BackTab => self.field = 1 - self.field,
            Key::Up | Key::Row(0) => self.field = 0,
            Key::Down | Key::Row(_) => self.field = 1,
            Key::Enter => {
                let [first, second] = &self.passwords;
                if let Err(error) = self.settings().check_password(first.bytes()) {
                    self.passwords.iter_mut().for_each(Secret::clear);
                    self.field = 0;
                    self.problem = Some(format!("{error}."));
                } else if self.field == 0 {
                    self.field = 1;
                    self.problem = None;
                } else if first.bytes() != second.bytes() {
                    self.passwords[1].clear();
                    self.problem = Some(
                        "The two passwords aren't the same. Type the second one again, or go back up to change the first."
                            .into(),
                    );
                } else {
                    self.open(Screen::Erase);
                }
            }
            key => {
                let password = &mut self.passwords[self.field];
                self.problem = None;
                match key {
                    Key::Char(c) => {
                        if !password.push(c) {
                            self.problem = Some("That's as long as a password can be.".into());
                        }
                    }
                    Key::Backspace => password.pop(),
                    Key::Ctrl('u') => password.clear(),
                    _ => {}
                }
            }
        }
    }

    fn erase_key(&mut self, key: Key) {
        match key {
            Key::Esc => self.open(Screen::Password),
            Key::Enter if self.erase.words().trim().eq_ignore_ascii_case("erase") => self.install(),
            Key::Enter => {
                self.problem = Some("Type the word erase first, then press Enter.".into());
            }
            key => {
                if self.erase.key(key, 20) {
                    self.problem = None;
                }
            }
        }
    }

    fn install(&mut self) {
        let settings = self.settings();
        // Every answer once more, the password on the layout chosen last.
        let wrong = if settings.check_names().is_err() {
            Some(Screen::Name)
        } else if settings.check_password(self.passwords[0].bytes()).is_err() {
            Some(Screen::Password)
        } else {
            None
        };
        if let Some(screen) = wrong {
            return self.open(screen);
        }
        let Some(disk) = self.disk.as_ref().and_then(Disk::identity) else {
            return self.open(Screen::Disk);
        };
        let answers = Answers {
            settings,
            disk,
            confirmation: "erase".into(),
        };
        self.passwords[1].clear();
        let password = std::mem::replace(&mut self.passwords[0], Secret::empty());
        self.stage = Stage::Check;
        self.package = None;
        self.cannot_stop = false;
        match self.backend.install(&answers, password) {
            Ok(news) => {
                self.news = Some(news);
                self.open(Screen::Installing);
            }
            Err(error) => self.fail(None, Some(State::Unchanged), format!("{error:#}")),
        }
    }

    fn note_erased(&mut self) {
        let Some(disk) = &self.disk else { return };
        if !self.erased_before(disk) {
            self.erased.push(disk.clone());
        }
    }
    fn erased_before(&self, disk: &Disk) -> bool {
        self.erased.iter().any(|d| d.identity() == disk.identity())
    }

    fn fail(&mut self, doing: Option<Stage>, disk: Option<State>, reason: String) {
        if disk != Some(State::Unchanged) {
            self.note_erased();
        }
        self.failure = Some(Failure {
            doing,
            disk,
            reason,
        });
        self.news = None;
        self.open(Screen::Failed);
    }
    /// Only once it's known what happened the first time, and the disk is free.
    fn can_try_again(&self) -> bool {
        self.failure
            .as_ref()
            .is_some_and(|f| matches!(f.disk, Some(State::Unchanged | State::Erased)))
    }

    /// Takes in whatever the install has sent.
    pub(crate) fn listen(&mut self) {
        while let Some(news) = &self.news {
            match news.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.lost(String::new()),
                Ok(News::Lost(said)) => self.lost(said),
                Ok(News::Done(key)) => {
                    self.recovery_key = key;
                    self.news = None;
                    self.open(Screen::Done);
                }
                Ok(News::Progress(progress)) => match progress {
                    Progress::Stage { stage } => {
                        self.stage = stage;
                        if stage >= Stage::Erase {
                            self.note_erased();
                        }
                    }
                    Progress::Busy => {
                        self.news = None;
                        self.open(Screen::Busy);
                    }
                    Progress::Package { number, of } => self.package = Some((number, of)),
                    Progress::Done { .. } => {
                        self.recovery_key = None;
                        self.news = None;
                        self.open(Screen::Done);
                    }
                    Progress::Failed {
                        doing,
                        disk,
                        reason,
                    } => self.fail(Some(doing), Some(disk), reason),
                },
            }
        }
    }
    /// The root half says so before its first write, so silence before that
    /// means the disk is as it was. After it, nobody knows.
    fn lost(&mut self, said: String) {
        let disk = (self.stage < Stage::Erase).then_some(State::Unchanged);
        let reason = if said.is_empty() {
            "It stopped without saying why".into()
        } else {
            said
        };
        self.fail(Some(self.stage), disk, reason);
    }

    /// The name and size, and the end of the serial number when another disk
    /// here would read the same.
    fn disk_words(&self, disk: &Disk) -> String {
        let words = |d: &Disk| format!("{}, {}", d.name(), d.size_words());
        let listed = self.choices.iter().flat_map(|c| {
            let refused = c.refused.iter().map(|r| &r.disk);
            c.offered.iter().chain(refused)
        });
        // One that failed earlier and has been unplugged since counts too.
        let alike = listed
            .chain(&self.erased)
            .any(|d| d.identity() != disk.identity() && words(d) == words(disk));
        if alike {
            return format!("{} (serial ends {})", words(disk), disk.serial_end());
        }
        words(disk)
    }
    fn chosen_words(&self) -> String {
        self.disk
            .as_ref()
            .map_or_else(|| "the disk".into(), |disk| self.disk_words(disk))
    }

    pub(crate) fn page(&self, plain: bool) -> Page {
        let draw = Draw {
            // The plain text screen's font has this tick and no other.
            tick: if plain { '\u{221a}' } else { '\u{2713}' },
        };
        let mut page = match self.screen {
            Screen::Refused => self.refused_page(),
            Screen::Keyboard => self.keyboard_page(&draw),
            Screen::Disk => self.disk_page(&draw),
            Screen::Name => self.name_page(&draw),
            Screen::Password => self.password_page(&draw),
            Screen::Erase => self.erase_page(&draw),
            Screen::Installing => self.installing_page(&draw),
            Screen::Failed => self.failed_page(),
            Screen::Busy => busy_page(),
            Screen::Done | Screen::Restarting => self.done_page(&draw),
        };
        let number = match self.screen {
            Screen::Keyboard if self.refusal.is_none() => "1 of 5",
            Screen::Disk => "2 of 5",
            Screen::Name => "3 of 5",
            Screen::Password => "4 of 5",
            Screen::Erase => "5 of 5",
            _ => "",
        };
        let title = Line::new("Install Tenrin", Tone::Strong).right(number, Tone::Quiet);
        page.header = vec![title, Line::blank()];
        if let Some(banner) = self.backend.banner() {
            page.header.insert(1, Line::new(banner, Tone::Quiet));
        }
        if let Some(problem) = &self.problem {
            let problem = Line::new(problem, Tone::Error).marked('!', Tone::Error);
            page.footer.splice(0..0, [Line::blank(), problem]);
        }
        page.scroll = self.scroll;
        page
    }

    fn refused_page(&self) -> Page {
        let reason = self.refusal.as_deref().unwrap_or_default();
        let footer = if self.ask_keyboard_when_refused {
            hints(&[("Enter", "Close", Key::Enter), ("Esc", "Back", Key::Esc)])
        } else {
            hints(&[("Enter", "Close", Key::Enter)])
        };
        Page {
            body: vec![
                Line::new(reason, Tone::Plain).marked('!', Tone::Error),
                Line::blank(),
                Line::new("Nothing on this computer has been changed.", Tone::Plain),
            ],
            footer,
            ..Page::default()
        }
    }

    fn keyboard_page(&self, draw: &Draw) -> Page {
        let note = if self.refusal.is_some() {
            "Used on this live system until you restart."
        } else {
            "Tenrin's language follows it."
        };
        let mut body = question("Which keyboard do you have?", note);
        let first = body.len();
        for (i, k) in KEYBOARDS.iter().enumerate() {
            body.push(draw.row(k.name, i == self.keyboard).target(Key::Row(i)));
        }
        let try_it = if self.applied == Some(KEYBOARDS[self.keyboard].layout) {
            "Type here to try it, not your password"
        } else {
            "Changing the keyboard\u{2026}"
        };
        let next = if self.refusal.is_some() {
            ("Enter", "Continue", Key::Enter)
        } else {
            ("Enter", "Next", Key::Enter)
        };
        let mut footer = hints(&[
            ("\u{2191}\u{a0}\u{2193}", "Choose", Key::Down),
            next,
            ("Esc", "Close and try Tenrin first", Key::Esc),
        ]);
        // Down here it stays in view however far the list has moved.
        let try_it = Line::new(try_it, Tone::Quiet);
        footer.splice(0..0, [Line::blank(), try_it, draw.text(&self.tried, true)]);
        let focus = first + self.keyboard..first + self.keyboard + 1;
        Page {
            body,
            footer,
            focus: Some(focus),
            ..Page::default()
        }
    }

    fn disk_page(&self, draw: &Draw) -> Page {
        let mut body = question(
            "Which disk should Tenrin go on?",
            "Everything on that disk will be erased, but only after the last question.",
        );
        let again = ("R", "Look again", Key::Again);
        let back = ("Esc", "Back", Key::Esc);
        if self.look {
            body.push(Line::new("Looking for disks\u{2026}", Tone::Quiet));
            return Page {
                body,
                footer: hints(&[back]),
                ..Page::default()
            };
        }
        let nothing = Choices::default();
        let choices = self.choices.as_ref().unwrap_or(&nothing);
        let mut focus = None;
        for (i, disk) in choices.offered.iter().enumerate() {
            let here = i == self.row;
            if here {
                focus = Some(body.len()..body.len() + 2);
            }
            let about = [
                disk.connection().unwrap_or_default(),
                disk.contents().into(),
            ];
            let about = about.into_iter().filter(|w| !w.is_empty());
            let about = about.collect::<Vec<_>>().join(", ");
            body.push(draw.row(&self.disk_words(disk), here).target(Key::Row(i)));
            let mut about = Line::new(&about, Tone::Quiet);
            if here {
                about = about.marked(draw.marker(), Tone::Here);
            }
            body.push(about.target(Key::Row(i)));
            body.push(Line::blank());
        }
        if self.choices.is_some() && choices.offered.is_empty() {
            let (what, next) = if choices.start_known {
                (
                    "There's no disk here that Tenrin can go on.",
                    "Plug one in, then press R to look again.",
                )
            } else {
                (
                    "The USB stick Tenrin started from can't be told apart from the other disks, so none can be offered safely.",
                    "Unplug any other Tenrin stick, then press R to look again. If that doesn't help, start again from the stick.",
                )
            };
            body.push(Line::new(what, Tone::Plain).marked('!', Tone::Error));
            body.push(Line::new(next, Tone::Plain));
            body.push(Line::blank());
        }
        if !choices.refused.is_empty() && choices.start_known {
            body.push(Line::new("Can't be used", Tone::Strong));
            for refused in &choices.refused {
                body.push(Line::new(&self.disk_words(&refused.disk), Tone::Plain));
                body.push(Line::new(refused.reason, Tone::Quiet));
                body.push(Line::blank());
            }
        }
        body.pop();
        let footer = if choices.offered.is_empty() {
            hints(&[again, back])
        } else {
            hints(&[
                ("\u{2191}\u{a0}\u{2193}", "Choose", Key::Down),
                ("Enter", "Next", Key::Enter),
                again,
                back,
            ])
        };
        Page {
            body,
            footer,
            focus,
            ..Page::default()
        }
    }

    fn fields(&self, mut body: Vec<Line>, fields: [(&str, Line); 2]) -> Page {
        let mut focus = None;
        for (i, (label, line)) in fields.into_iter().enumerate() {
            let here = i == self.field;
            if here {
                focus = Some(body.len()..body.len() + 2);
            }
            let tone = if here { Tone::Here } else { Tone::Quiet };
            body.push(Line::new(label, tone).target(Key::Row(i)));
            body.push(line);
            body.push(Line::blank());
        }
        body.pop();
        Page {
            body,
            focus,
            footer: hints(&[
                ("Tab", "Move", Key::Tab),
                ("Enter", "Next", Key::Enter),
                ("Esc", "Back", Key::Esc),
            ]),
            ..Page::default()
        }
    }

    fn name_page(&self, draw: &Draw) -> Page {
        let body = question(
            "What's your name?",
            "The username is made from it. You can change it here.",
        );
        let line = |text, i| draw.text(text, self.field == i);
        let fields = [
            ("Full name", line(&self.name, 0)),
            ("Username", line(&self.username, 1)),
        ];
        self.fields(body, fields)
    }

    fn password_page(&self, draw: &Draw) -> Page {
        let body = question(
            "Choose a password",
            "It signs you in and unlocks the disk. Use at least 8 characters: a few words together make a good one. Without it, nobody can open what's on the disk, so don't forget it.",
        );
        let line = |i: usize| {
            let dots = "\u{2022}".repeat(self.passwords[i].count());
            draw.field(&dots, dots.chars().count(), self.field == i)
        };
        let fields = [("Password", line(0)), ("The same again", line(1))];
        self.fields(body, fields)
    }

    fn erase_page(&self, draw: &Draw) -> Page {
        let disk = self.chosen_words();
        let now = self.disk.as_ref().map_or("", |d| d.contents());
        let mut body = question(
            &format!("Erase {disk} and install Tenrin?"),
            &format!(
                "Everything on this disk will be gone for good. Now, it {now}. No other disk is touched."
            ),
        );
        if let Some(chosen) = &self.disk {
            body.push(Line::new("Model: ", Tone::Quiet).and(&chosen.name(), Tone::Plain));
            body.push(Line::new("Serial: ", Tone::Quiet).and(&chosen.serial_words(), Tone::Plain));
            body.push(
                Line::new("Size: ", Tone::Quiet).and(&chosen.exact_size_words(), Tone::Plain),
            );
            body.push(Line::blank());
        }
        body.push(Line::new("Type erase and press Enter", Tone::Here));
        body.push(draw.text(&self.erase, true));
        Page {
            focus: Some(body.len() - 2..body.len()),
            body,
            footer: hints(&[
                ("Enter", "Erase and install", Key::Enter),
                ("Esc", "Back", Key::Esc),
            ]),
            ..Page::default()
        }
    }

    fn installing_page(&self, draw: &Draw) -> Page {
        let mut body = vec![
            Line::new(
                &format!("Installing Tenrin on {}", self.chosen_words()),
                Tone::Strong,
            ),
            Line::blank(),
        ];
        let mut focus = None;
        for (i, stage) in Stage::ALL.into_iter().enumerate() {
            let line = if stage < self.stage {
                Line::new(stage.words(), Tone::Plain).marked(draw.tick, Tone::Good)
            } else if stage > self.stage {
                Line::new(stage.words(), Tone::Quiet)
            } else {
                focus = Some(body.len()..body.len() + 1);
                let count = match self.package {
                    Some((number, of)) if stage == Stage::Packages => {
                        format!(": {number} of {of}")
                    }
                    _ => String::new(),
                };
                Line::new(stage.words(), Tone::Here)
                    .and(&count, Tone::Here)
                    .marked(draw.marker(), Tone::Here)
                    .right(
                        &format!("Step {} of {}", i + 1, Stage::ALL.len()),
                        Tone::Quiet,
                    )
            };
            body.push(line);
        }
        let mut footer = vec![Line::blank()];
        let words = "It can't be stopped now. Keep the computer on and the stick in.";
        footer.push(if self.cannot_stop {
            Line::new(words, Tone::Error).marked('!', Tone::Error)
        } else {
            Line::new(words, Tone::Quiet)
        });
        footer.push(Line::blank());
        Page {
            body,
            footer,
            focus,
            ..Page::default()
        }
    }

    /// What became of each disk, by what this run of the program has seen.
    fn disks_left(&self, state: Option<State>) -> Vec<String> {
        let Some(now) = &self.disk else {
            return vec![];
        };
        let disk = self.disk_words(now);
        let mut lines = vec![match state {
            Some(State::Unchanged) if self.erased_before(now) => format!(
                "Nothing was written to {disk} this time, but an earlier try erased it, and Tenrin isn't fully on it."
            ),
            Some(State::Unchanged) => format!("Nothing was written to {disk} this time."),
            Some(State::Erased) => {
                format!("{disk} has been erased, and Tenrin isn't fully on it.")
            }
            Some(State::Stuck) => format!(
                "{disk} has been erased, and the installer couldn't close it, so it's still in use."
            ),
            None => format!(
                "{disk} may have been erased. The installer stopped before it could say, so treat the disk as erased."
            ),
        }];
        let others = self
            .erased
            .iter()
            .filter(|d| d.identity() != now.identity())
            .map(|d| self.disk_words(d));
        lines.extend(
            others.map(|d| format!("An earlier try erased {d}, and Tenrin isn't fully on it.")),
        );
        lines.push("This installer window touched no other disk.".into());
        lines
    }

    fn failed_page(&self) -> Page {
        let Some(failure) = &self.failure else {
            return Page::default();
        };
        let mut body = vec![
            Line::new("Tenrin wasn't installed", Tone::Strong).marked('!', Tone::Error),
            Line::blank(),
        ];
        let doing = failure.doing.map_or("Starting the install", Stage::words);
        body.push(Line::new("What failed", Tone::Quiet));
        body.push(Line::new(doing, Tone::Plain));
        body.push(Line::blank());
        body.push(Line::new("The reason it gave", Tone::Quiet));
        for line in failure.reason.lines().filter(|l| !l.trim().is_empty()) {
            body.push(Line::new(line, Tone::Plain));
        }
        body.push(Line::blank());
        body.push(Line::new("Your disks", Tone::Quiet));
        for line in self.disks_left(failure.disk) {
            body.push(Line::new(&line, Tone::Plain));
        }
        let close = ("Esc", "Close", Key::Esc);
        let footer = if self.can_try_again() {
            body.push(Line::blank());
            body.push(Line::new(
                "Press Enter to try again, with this disk or another. Your answers are kept, except the password.",
                Tone::Plain,
            ));
            hints(&[("Enter", "Try again", Key::Enter), close])
        } else {
            body.push(Line::blank());
            body.push(Line::new(
                "Restart the computer from the stick first. Until then, don't use that disk or try again.",
                Tone::Plain,
            ));
            hints(&[close])
        };
        Page {
            body,
            footer,
            ..Page::default()
        }
    }

    fn done_page(&self, draw: &Draw) -> Page {
        let restarting = self.screen == Screen::Restarting;
        let words = if restarting {
            "Restarting\u{2026} If nothing happens, hold the power button until the computer switches off, then start it again."
        } else {
            "Done. Take out the USB stick and press Enter to restart."
        };
        let mut body = vec![Line::new(words, Tone::Strong).marked(draw.tick, Tone::Good)];
        if !restarting {
            if let Some(key) = &self.recovery_key {
                if let Ok(text) = std::str::from_utf8(key.bytes()) {
                    body.push(Line::blank());
                    body.push(Line::new("Recovery key", Tone::Strong));
                    for line in split_recovery_key(text) {
                        body.push(Line::new(&line, Tone::Here));
                    }
                    body.push(Line::blank());
                    body.push(Line::new(
                        "Write this down on paper and keep it somewhere safe, away from this computer. It is shown only once and is never saved or sent anywhere.",
                        Tone::Plain,
                    ));
                    body.push(Line::new(
                        "If you forget your disk password, enter this key at the disk password screen instead.",
                        Tone::Quiet,
                    ));
                }
            }
        }
        Page {
            body,
            footer: if restarting {
                vec![]
            } else {
                hints(&[("Enter", "Restart", Key::Enter)])
            },
            ..Page::default()
        }
    }
}

/// Splits an 8-group recovery key into two neat 4-group lines so it fits inside
/// the 62-column column without wrapping mid-group.
fn split_recovery_key(key: &str) -> Vec<String> {
    let groups = key.split('-').collect::<Vec<_>>();
    if groups.len() == 8 {
        vec![format!("{}-", groups[..4].join("-")), groups[4..].join("-")]
    } else {
        vec![key.to_owned()]
    }
}

/// Says nothing of any disk: this program knows only its own installs.
fn busy_page() -> Page {
    let mut body = vec![
        Line::new("Another install is still running", Tone::Strong).marked('!', Tone::Error),
        Line::blank(),
    ];
    for words in [
        "It was started in another installer window, and closing that window doesn't stop it. This one hasn't started anything.",
        "Keep the computer on and the stick in. If the other window is open, it says when it's done. If it isn't, nothing here can show how far the install has got or how it ends.",
        "Give it at least an hour before you take out the stick and restart, even if the computer seems quiet. Then see if Tenrin starts.",
    ] {
        body.push(Line::new(words, Tone::Plain));
        body.push(Line::blank());
    }
    body.pop();
    Page {
        body,
        footer: hints(&[("Esc", "Close", Key::Esc)]),
        ..Page::default()
    }
}

fn question(words: &str, help: &str) -> Vec<Line> {
    vec![
        Line::new(words, Tone::Strong),
        Line::new(help, Tone::Quiet),
        Line::blank(),
    ]
}

/// The keys, and each can be clicked. A key and its word stay together.
fn hints(keys: &[(&str, &str, Key)]) -> Vec<Line> {
    let mut line = Line::blank();
    for (i, (key, does, target)) in keys.iter().enumerate() {
        if i > 0 {
            line = line.and("\u{a0}\u{a0}\u{a0} ", Tone::Quiet);
        }
        let does = format!("\u{a0}\u{a0}{}", does.replace(' ', "\u{a0}"));
        line = line
            .link(key, Tone::Strong, Some(*target))
            .link(&does, Tone::Quiet, Some(*target));
    }
    vec![Line::blank(), line, Line::blank()]
}

struct Draw {
    tick: char,
}
impl Draw {
    /// At the left edge of what is chosen, so colour isn't the only sign.
    fn marker(&self) -> char {
        '\u{258c}'
    }
    fn row(&self, words: &str, here: bool) -> Line {
        if here {
            Line::new(words, Tone::Here).marked(self.marker(), Tone::Here)
        } else {
            Line::new(words, Tone::Plain)
        }
    }
    fn text(&self, text: &Text, here: bool) -> Line {
        self.field(&text.words(), text.at, here)
    }
    fn field(&self, words: &str, at: usize, here: bool) -> Line {
        let line = Line::new(words, Tone::Plain).typed(here.then_some(at));
        if here {
            line.marked(self.marker(), Tone::Here)
        } else {
            line.marked('\u{2502}', Tone::Quiet)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::{tests::disk, Refused};
    use anyhow::{bail, Result};
    use std::{
        cell::RefCell,
        rc::Rc,
        sync::mpsc::{channel, Sender},
    };

    #[derive(Default)]
    struct Seen {
        ask_keyboard_when_refused: bool,
        current_keyboard: Option<String>,
        layouts: Vec<String>,
        broken_layout: Option<&'static str>,
        choices: Choices,
        looks: usize,
        installs: Vec<(Answers, Vec<u8>)>,
        sender: Option<Sender<News>>,
        restarts: usize,
        refusal: Option<String>,
    }
    struct Fake(Rc<RefCell<Seen>>);
    impl Backend for Fake {
        fn refusal(&self) -> Option<String> {
            self.0.borrow().refusal.clone()
        }
        fn ask_keyboard_when_refused(&self) -> bool {
            self.0.borrow().ask_keyboard_when_refused
        }
        fn current_keyboard(&self) -> Option<String> {
            self.0.borrow().current_keyboard.clone()
        }
        fn set_keyboard(&mut self, layout: &str) -> Result<()> {
            let mut seen = self.0.borrow_mut();
            if seen.broken_layout == Some(layout) {
                bail!("It said no");
            }
            seen.layouts.push(layout.into());
            Ok(())
        }
        fn choices(&mut self) -> Result<Choices> {
            let mut seen = self.0.borrow_mut();
            seen.looks += 1;
            Ok(seen.choices.clone())
        }
        fn install(&mut self, answers: &Answers, password: Secret) -> Result<Receiver<News>> {
            let mut seen = self.0.borrow_mut();
            let answers = Answers {
                settings: Settings {
                    full_name: answers.settings.full_name.clone(),
                    username: answers.settings.username.clone(),
                    layout: answers.settings.layout.clone(),
                    locale: answers.settings.locale.clone(),
                },
                disk: answers.disk.clone(),
                confirmation: answers.confirmation.clone(),
            };
            seen.installs.push((answers, password.bytes().to_vec()));
            let (sender, receiver) = channel();
            seen.sender = Some(sender);
            Ok(receiver)
        }
        fn restart(&mut self) -> Result<bool> {
            self.0.borrow_mut().restarts += 1;
            Ok(false)
        }
        fn banner(&self) -> Option<&'static str> {
            None
        }
    }
    fn seen() -> Rc<RefCell<Seen>> {
        let mut broken = disk("broken");
        broken.serial = None;
        let seen = Seen {
            choices: Choices {
                offered: vec![disk("one"), disk("two")],
                refused: vec![Refused {
                    disk: broken,
                    reason: "It gives no serial number.",
                }],
                start_known: true,
            },
            ..Seen::default()
        };
        Rc::new(RefCell::new(seen))
    }

    /// Everything on the screen, at an ordinary size.
    fn shown(app: &App) -> String {
        let laid = app.page(false).lay(80, 50);
        let row = |r: &Vec<super::super::page::Cell>| r.iter().map(|c| c.c).collect::<String>();
        let rows = laid.rows.iter().map(row).collect::<Vec<_>>();
        let words = rows.join(" ").replace('\u{a0}', " ");
        words.split_whitespace().collect::<Vec<_>>().join(" ")
    }
    fn press(app: &mut App, keys: &[Key]) {
        for &key in keys {
            app.handle(key);
            while app.work(true) {}
        }
    }
    fn say(app: &mut App, text: &str) {
        for c in text.chars() {
            press(app, &[Key::Char(c)]);
        }
    }
    /// Answers up to the last question, on the second disk.
    fn to_the_last(app: &mut App) {
        while app.work(true) {}
        press(app, &[Key::Enter, Key::Down, Key::Enter]);
        say(app, "Ada Lovelace");
        press(app, &[Key::Enter, Key::Enter]);
        for _ in 0..2 {
            say(app, "open £ sesame");
            press(app, &[Key::Enter]);
        }
        assert_eq!(app.screen, Screen::Erase, "{}", shown(app));
    }

    #[test]
    fn five_answers_start_one_install() {
        let seen = seen();
        let mut fake = Fake(seen.clone());
        let mut app = App::new(&mut fake);
        to_the_last(&mut app);
        let confirm = shown(&app);
        assert!(confirm.contains("Erase Model, 34 GB (serial ends two) and install Tenrin?"));
        assert!(confirm.contains("Model: Model"));
        assert!(confirm.contains("Serial: two"));
        assert!(confirm.contains("Size: 34 GB (34,359,738,368 bytes)"));
        press(&mut app, &[Key::Enter]);
        assert!(shown(&app).contains("! Type the word erase first"));
        assert!(seen.borrow().installs.is_empty());
        say(&mut app, "Erase");
        press(&mut app, &[Key::Enter, Key::Enter]);
        assert_eq!(app.screen, Screen::Installing);
        let seen = seen.borrow();
        assert_eq!(seen.installs.len(), 1);
        let (answers, password) = &seen.installs[0];
        assert_eq!(password, "open £ sesame".as_bytes());
        assert_eq!(answers.disk, disk("two").identity().unwrap());
        assert_eq!(answers.confirmation, "erase");
        assert_eq!(answers.settings.username, "ada");
        assert_eq!(answers.settings.locale, "en_GB.UTF-8");
        // Nothing of it is left here.
        assert!(app.passwords.iter().all(|p| p.count() == 0));
    }
    #[test]
    fn says_why_and_stops_outside_the_live_stick() {
        let seen = seen();
        seen.borrow_mut().refusal = Some("Not this one.".into());
        let mut fake = Fake(seen.clone());
        let mut app = App::new(&mut fake);
        assert!(!app.work(true) && app.refused());
        assert_eq!(app.screen, Screen::Refused);
        assert!(shown(&app).contains("! Not this one."));
        press(&mut app, &[Key::Down]);
        assert!(!app.finished());
        press(&mut app, &[Key::Enter]);
        assert!(app.finished());
        assert!(seen.borrow().layouts.is_empty() && seen.borrow().looks == 0);
    }
    #[test]
    fn asks_for_keyboard_first_then_stops_on_the_live_stick() {
        let seen = seen();
        seen.borrow_mut().refusal = Some("Not this one.".into());
        seen.borrow_mut().ask_keyboard_when_refused = true;
        let mut fake = Fake(seen.clone());
        let mut app = App::new(&mut fake);
        assert!(app.refused());
        assert_eq!(app.screen, Screen::Keyboard);
        assert!(shown(&app).contains("Which keyboard do you have?"));
        assert!(shown(&app).contains("Used on this live system until you restart."));
        assert!(!shown(&app).contains("1 of 5"));
        assert!(app.work(true));
        assert_eq!(seen.borrow().layouts, ["gb"]);
        // Picking a layout, then pressing Enter shows the refusal.
        press(&mut app, &[Key::Down, Key::Enter]);
        assert_eq!(app.screen, Screen::Refused);
        assert_eq!(seen.borrow().layouts, ["gb", "us"]);
        assert!(shown(&app).contains("! Not this one."));
        press(&mut app, &[Key::Down]);
        assert!(!app.finished());
        // Esc goes back to the keyboard list; Enter closes.
        press(&mut app, &[Key::Esc]);
        assert_eq!(app.screen, Screen::Keyboard);
        press(&mut app, &[Key::Enter, Key::Enter]);
        assert!(app.finished());
        assert_eq!(seen.borrow().looks, 0);
    }
    #[test]
    fn reopening_starts_on_the_layout_already_chosen() {
        let seen = seen();
        seen.borrow_mut().current_keyboard = Some("fr".into());
        let mut fake = Fake(seen.clone());
        let mut app = App::new(&mut fake);
        assert_eq!(KEYBOARDS[app.keyboard].layout, "fr");
        assert!(!app.work(true));
        assert!(seen.borrow().layouts.is_empty());
        // Moving to another layout and pressing Esc right away still applies it.
        app.handle(Key::Down);
        app.handle(Key::Esc);
        assert!(app.finished());
        assert_eq!(seen.borrow().layouts, ["de"]);
    }
    #[test]
    fn the_keyboard_is_in_use_before_going_on() {
        let seen = seen();
        seen.borrow_mut().broken_layout = Some("us");
        let mut fake = Fake(seen.clone());
        let mut app = App::new(&mut fake);
        app.work(true);
        assert_eq!(seen.borrow().layouts, ["gb"]);
        press(&mut app, &[Key::Down]);
        assert!(shown(&app).contains("! The keyboard didn't change to English (US). It said no."));
        press(&mut app, &[Key::Enter]);
        assert_eq!(app.screen, Screen::Keyboard);
        seen.borrow_mut().broken_layout = None;
        press(&mut app, &[Key::Enter]);
        assert_eq!(app.screen, Screen::Disk);
        assert_eq!(seen.borrow().layouts, ["gb", "us"]);
        // Passing over layouts quickly puts only the last in use.
        press(&mut app, &[Key::Esc]);
        for _ in 0..3 {
            app.handle(Key::Down);
            assert!(!app.work(false));
        }
        app.work(true);
        assert_eq!(seen.borrow().layouts, ["gb", "us", "be"]);
        // Both Belgian choices are one layout, with different languages.
        assert_eq!(app.settings().locale, "fr_BE.UTF-8");
        press(&mut app, &[Key::Up]);
        assert_eq!(app.settings().locale, "nl_BE.UTF-8");
        assert_eq!(seen.borrow().layouts.len(), 3);
    }
    #[test]
    fn going_back_keeps_the_answers_but_not_the_password() {
        let seen = seen();
        let mut fake = Fake(seen.clone());
        let mut app = App::new(&mut fake);
        to_the_last(&mut app);
        press(&mut app, &[Key::Esc]);
        assert_eq!(app.screen, Screen::Password);
        assert!(app.passwords.iter().all(|p| p.count() == 0));
        press(&mut app, &[Key::Esc]);
        assert!(shown(&app).contains("Ada Lovelace"));
        press(&mut app, &[Key::Esc]);
        assert_eq!(app.row, 1);
        press(&mut app, &[Key::Esc]);
        assert_eq!((app.screen, app.keyboard), (Screen::Keyboard, 0));
        // The same password no longer suits a French keyboard.
        app.keyboard = KEYBOARDS.iter().position(|k| k.name == "French").unwrap();
        press(&mut app, &[Key::Enter, Key::Enter, Key::Enter, Key::Enter]);
        assert_eq!(app.screen, Screen::Password);
        say(&mut app, "abcd~efgh");
        press(&mut app, &[Key::Enter]);
        assert!(
            shown(&app).contains("French keyboard layout"),
            "{}",
            shown(&app)
        );
        assert_eq!(app.passwords[0].count(), 0);
        press(&mut app, &[Key::Esc, Key::Esc, Key::Esc, Key::Esc]);
        assert!(app.finished() && seen.borrow().installs.is_empty());
    }
    #[test]
    fn a_refused_disk_cannot_be_chosen() {
        let seen = seen();
        let mut fake = Fake(seen.clone());
        let mut app = App::new(&mut fake);
        press(&mut app, &[Key::Enter]);
        assert!(shown(&app).contains("Can't be used Model, 34 GB"));
        assert!(shown(&app).contains("It gives no serial number."));
        press(&mut app, &[Key::Down; 5]);
        press(&mut app, &[Key::Row(2)]);
        assert_eq!(app.row, 1);
        seen.borrow_mut().choices.offered.clear();
        press(&mut app, &[Key::Char('r')]);
        assert_eq!(seen.borrow().looks, 2);
        assert!(shown(&app).contains("! There's no disk here that Tenrin can go on."));
        press(&mut app, &[Key::Enter]);
        assert_eq!(app.screen, Screen::Disk);
        seen.borrow_mut().choices.start_known = false;
        press(&mut app, &[Key::Again]);
        assert!(
            shown(&app).contains("can't be told apart from the other disks"),
            "{}",
            shown(&app)
        );
    }
    #[test]
    fn the_username_follows_the_name_until_it_is_changed() {
        let mut fake = Fake(seen());
        let mut app = App::new(&mut fake);
        press(&mut app, &[Key::Enter, Key::Enter, Key::Enter]);
        assert!(shown(&app).contains("! The full name can't be empty"));
        say(&mut app, "Zoë W");
        assert_eq!(app.username.words(), "zoe");
        press(&mut app, &[Key::Tab, Key::Home]);
        say(&mut app, "x");
        press(&mut app, &[Key::BackTab]);
        say(&mut app, "hite");
        assert_eq!(app.username.words(), "xzoe");
        press(&mut app, &[Key::Down, Key::Ctrl('u')]);
        say(&mut app, "root");
        press(&mut app, &[Key::Enter]);
        assert!(shown(&app).contains("! The system uses the username root itself."));
        assert_eq!((app.screen, app.field), (Screen::Name, 1));
    }
    #[test]
    fn the_passwords_must_match() {
        let mut fake = Fake(seen());
        let mut app = App::new(&mut fake);
        to_the_last(&mut app);
        press(&mut app, &[Key::Esc]);
        say(&mut app, "secret one");
        press(&mut app, &[Key::Enter]);
        say(&mut app, "secret two");
        assert!(!shown(&app).contains("secret"));
        press(&mut app, &[Key::Enter]);
        assert!(shown(&app).contains("! The two passwords aren't the same."));
        assert_eq!(app.passwords[0].count(), 10);
        say(&mut app, "secret one");
        press(&mut app, &[Key::Enter]);
        assert_eq!(app.screen, Screen::Erase);
    }

    fn installing<'a>(seen: &Rc<RefCell<Seen>>, fake: &'a mut Fake) -> (App<'a>, Sender<News>) {
        let mut app = App::new(fake);
        to_the_last(&mut app);
        say(&mut app, "erase");
        press(&mut app, &[Key::Enter]);
        let sender = seen.borrow().sender.clone().unwrap();
        seen.borrow_mut().sender = None;
        (app, sender)
    }
    #[test]
    fn an_install_cannot_be_stopped_and_ends_in_a_restart() {
        let seen = seen();
        let mut fake = Fake(seen.clone());
        let (mut app, sender) = installing(&seen, &mut fake);
        let tell = |p| sender.send(News::Progress(p)).unwrap();
        tell(Progress::at(Stage::Packages));
        tell(Progress::Package { number: 3, of: 850 });
        app.listen();
        assert!(shown(&app).contains("Installing the packages: 3 of 850 Step 3 of 7"));
        for key in [Key::Esc, Key::Ctrl('c')] {
            app.cannot_stop = false;
            press(&mut app, &[key]);
            assert!(!app.finished());
            assert!(shown(&app).contains("! It can't be stopped now."));
        }
        let sample = "rrgrnkjb-bvijhncj-tebtjutv-ccrenkif-itdjvkjv-drbbinnk-tjktibhc-jlgfidbn";
        sender
            .send(News::Done(Some(Secret::from_bytes(sample.as_bytes()))))
            .unwrap();
        app.listen();
        let done = "Done. Take out the USB stick and press Enter to restart.";
        let screen = shown(&app);
        assert!(screen.contains(done));
        assert!(screen.contains("Recovery key"));
        assert!(screen.contains("rrgrnkjb-bvijhncj-tebtjutv-ccrenkif-"));
        assert!(screen.contains("itdjvkjv-drbbinnk-tjktibhc-jlgfidbn"));
        assert!(screen.contains("Write this down on paper"));
        press(&mut app, &[Key::Esc, Key::Enter, Key::Enter]);
        assert!(app.recovery_key.is_none());
        assert!(!shown(&app).contains("rrgrnkjb"));
        assert_eq!(seen.borrow().restarts, 1);
    }
    #[test]
    fn a_failure_is_truthful_about_the_disk() {
        let failed = |disk| {
            News::Progress(Progress::Failed {
                doing: Stage::Packages,
                disk,
                reason: "pacman failed: no \u{1b}[2Jspace\nClean-up also failed".into(),
            })
        };
        for (stage, news, words, again) in [
            (
                Stage::Packages,
                Some(failed(State::Erased)),
                "Model, 34 GB (serial ends two) has been erased, and Tenrin isn't fully on it.",
                true,
            ),
            (
                Stage::Check,
                Some(failed(State::Unchanged)),
                "Nothing was written to Model",
                true,
            ),
            (Stage::Check, None, "Nothing was written to Model", true),
            (Stage::Erase, None, "may have been erased.", false),
            (
                Stage::Finish,
                Some(failed(State::Stuck)),
                "couldn't close it, so it's still in use.",
                false,
            ),
            (
                Stage::Packages,
                Some(News::Lost("killed".into())),
                "may have been erased.",
                false,
            ),
        ] {
            let seen = seen();
            let mut fake = Fake(seen.clone());
            let (mut app, sender) = installing(&seen, &mut fake);
            sender.send(News::Progress(Progress::at(stage))).unwrap();
            if let Some(news) = news {
                sender.send(news).unwrap();
            }
            drop(sender);
            app.listen();
            let words_now = shown(&app);
            assert!(words_now.contains(words), "{words_now}");
            assert!(words_now.contains("This installer window touched no other disk."));
            assert_eq!(
                words_now.contains("Restart the computer from the stick"),
                !again
            );
            assert_eq!(words_now.contains("Try again"), again);
            press(&mut app, &[Key::Enter]);
            let expected = if again { Screen::Disk } else { Screen::Failed };
            assert_eq!(app.screen, expected);
            assert_eq!(app.name.words(), "Ada Lovelace");
        }
    }
    /// From the last failure back to a new install, on the chosen row.
    fn again(app: &mut App, seen: &Rc<RefCell<Seen>>, row: usize) -> Sender<News> {
        press(
            app,
            &[
                Key::Enter,
                Key::Row(row),
                Key::Enter,
                Key::Enter,
                Key::Enter,
            ],
        );
        for _ in 0..2 {
            say(app, "open £ sesame");
            press(app, &[Key::Enter]);
        }
        say(app, "erase");
        press(app, &[Key::Enter]);
        assert_eq!(app.screen, Screen::Installing);
        seen.borrow_mut().sender.take().unwrap()
    }
    fn ends(app: &mut App, sender: &Sender<News>, stage: Stage, disk: State) -> String {
        for progress in [
            Progress::at(stage),
            Progress::Failed {
                doing: stage,
                disk,
                reason: "no".into(),
            },
        ] {
            sender.send(News::Progress(progress)).unwrap();
        }
        app.listen();
        assert_eq!(app.screen, Screen::Failed);
        shown(app)
    }
    #[test]
    fn a_second_failure_remembers_the_first() {
        let seen = seen();
        let mut fake = Fake(seen.clone());
        let (mut app, sender) = installing(&seen, &mut fake);
        let words = ends(&mut app, &sender, Stage::Packages, State::Erased);
        assert!(!words.contains("earlier try"));

        // The same disk, stopped before it was written to again.
        let sender = again(&mut app, &seen, 1);
        let words = ends(&mut app, &sender, Stage::Check, State::Unchanged);
        assert!(words.contains("Nothing was written to Model, 34 GB (serial ends two) this time, but an earlier try erased it, and Tenrin isn't fully on it."), "{words}");
        assert_eq!(words.matches("earlier try").count(), 1);

        // Another disk, with the first one unplugged.
        seen.borrow_mut().choices.offered.pop();
        let sender = again(&mut app, &seen, 0);
        let words = ends(&mut app, &sender, Stage::Check, State::Unchanged);
        let first =
            "An earlier try erased Model, 34 GB (serial ends two), and Tenrin isn't fully on it.";
        assert!(words.contains("Nothing was written to Model, 34 GB (serial ends one) this time. "));
        assert!(words.contains(first), "{words}");
        let sender = again(&mut app, &seen, 0);
        let words = ends(&mut app, &sender, Stage::Erase, State::Erased);
        assert!(words.contains("Model, 34 GB (serial ends one) has been erased"));
        assert!(words.contains(first));
        assert_eq!(words.matches("earlier try").count(), 1);
    }
    #[test]
    fn another_install_running_is_not_about_any_disk() {
        let seen = seen();
        let mut fake = Fake(seen.clone());
        let (mut app, sender) = installing(&seen, &mut fake);
        sender.send(News::Progress(Progress::Busy)).unwrap();
        drop(sender);
        app.listen();
        let words = shown(&app);
        assert!(words.contains("! Another install is still running"));
        for claim in [
            "Nothing was written",
            "touched",
            "erased",
            "Try again",
            "Model",
        ] {
            assert!(!words.contains(claim), "{claim}");
        }
        press(&mut app, &[Key::Enter]);
        assert!(!app.finished());
        press(&mut app, &[Key::Esc]);
        assert!(app.finished());
    }
    #[test]
    fn a_long_name_gets_the_right_reason() {
        let mut fake = Fake(seen());
        let mut app = App::new(&mut fake);
        press(&mut app, &[Key::Enter, Key::Enter]);
        say(&mut app, &"花".repeat(43));
        press(&mut app, &[Key::Enter]);
        assert!(shown(&app).contains("! The full name is too long. Use a shorter one."));
    }
    /// Every screen at many sizes: nothing is wider or longer than the screen,
    /// and the cursor is on it.
    #[test]
    fn every_screen_fits_every_size() {
        let seen = seen();
        seen.borrow_mut().choices.offered[0].model = Some("W".repeat(150));
        let mut fake = Fake(seen.clone());
        let (mut app, _sender) = installing(&seen, &mut fake);
        app.fail(Some(Stage::Erase), None, "A long reason. ".repeat(30));
        app.name.set(&"花é\u{301}".repeat(30));
        for screen in [
            Screen::Refused,
            Screen::Keyboard,
            Screen::Disk,
            Screen::Name,
            Screen::Password,
            Screen::Erase,
            Screen::Installing,
            Screen::Failed,
            Screen::Busy,
            Screen::Done,
            Screen::Restarting,
        ] {
            app.open(screen);
            app.look = false;
            app.problem = Some("Something is wrong here. ".repeat(4));
            for columns in [1, 2, 3, 4, 10, 37, 64, 80, 200] {
                for rows in [1, 2, 3, 5, 10, 24, 70] {
                    for scroll in [0, 1000] {
                        app.scroll = scroll;
                        let laid = app.page(true).lay(columns, rows);
                        let at = format!("{screen:?} {columns}x{rows}");
                        assert!(laid.rows.len() <= rows, "{at}");
                        for row in &laid.rows {
                            let used = row.iter().map(|c| super::super::page::width(c.c));
                            let used = used.sum::<usize>() + laid.left;
                            // A wide character can't be split over three columns.
                            assert!(used <= columns.max(4), "{at}: {used}");
                        }
                        if let Some((x, y)) = laid.cursor {
                            assert!(x < columns && y < rows, "{at}");
                        }
                    }
                }
            }
        }
    }
}
