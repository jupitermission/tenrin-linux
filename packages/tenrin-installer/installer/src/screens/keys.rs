//! Turns what a terminal sends into keys.
use crate::settings::wipe;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Char(char),
    Ctrl(char),
    Enter,
    Esc,
    Tab,
    BackTab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Backspace,
    Delete,
    /// F5.
    Again,
    /// A left click, from the top left corner, which is 0, 0.
    Click {
        x: usize,
        y: usize,
    },
    /// A click on this row of a list, or this field.
    Row(usize),
}

/// What was typed but not yet read. Its place never changes and what has been
/// read is wiped, as a password passes through here.
pub(crate) struct Keys {
    bytes: [u8; 512],
    used: usize,
    pasting: bool,
}
impl Drop for Keys {
    fn drop(&mut self) {
        wipe(&mut self.bytes);
    }
}

enum Read {
    Key(Key),
    Nothing,
    PasteStart,
    PasteEnd,
}

impl Keys {
    pub(crate) fn new() -> Self {
        Self {
            bytes: [0; 512],
            used: 0,
            pasting: false,
        }
    }
    /// Where the next bytes go. Say how many arrived with `added`.
    pub(crate) fn room(&mut self) -> &mut [u8] {
        &mut self.bytes[self.used..]
    }
    pub(crate) fn added(&mut self, n: usize) {
        self.used += n;
    }
    /// Part of something is here: a lone Esc, or the start of a longer code.
    pub(crate) fn waiting(&self) -> bool {
        self.used > 0
    }

    /// `last`: nothing more is coming, so a lone Esc is the key itself.
    pub(crate) fn next(&mut self, last: bool) -> Option<Key> {
        while self.used > 0 {
            let full = self.used == self.bytes.len();
            let (read, length) = match parse(&self.bytes[..self.used]) {
                Some(found) => found,
                None if last && self.bytes[0] == 0x1b && self.used == 1 => (Read::Key(Key::Esc), 1),
                // Half of something that will never be finished.
                None if last || full => (Read::Nothing, self.used),
                None => return None,
            };
            self.bytes.copy_within(length..self.used, 0);
            let left = self.used - length;
            wipe(&mut self.bytes[left..self.used]);
            self.used = left;
            match read {
                // A pasted line break can't answer a question.
                Read::Key(key) if !self.pasting || matches!(key, Key::Char(_)) => return Some(key),
                Read::Key(_) | Read::Nothing => {}
                Read::PasteStart => self.pasting = true,
                Read::PasteEnd => self.pasting = false,
            }
        }
        None
    }
}

/// The first thing in `bytes` and how long it is. None when it isn't all here.
fn parse(bytes: &[u8]) -> Option<(Read, usize)> {
    let key = |key, length| Some((Read::Key(key), length));
    match bytes[0] {
        b'\r' | b'\n' => key(Key::Enter, 1),
        b'\t' => key(Key::Tab, 1),
        0x7f | 0x08 => key(Key::Backspace, 1),
        0x1b => escape(bytes),
        c @ 1..=26 => key(Key::Ctrl((c + b'a' - 1) as char), 1),
        0..=0x1f => Some((Read::Nothing, 1)),
        first => {
            let length = match first {
                0..=0x7f => 1,
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => return Some((Read::Nothing, 1)),
            };
            let whole = bytes.get(..length)?;
            match std::str::from_utf8(whole).map(|text| text.chars().next()) {
                Ok(Some(c)) if !c.is_control() => key(Key::Char(c), length),
                Ok(_) => Some((Read::Nothing, length)),
                Err(_) => Some((Read::Nothing, 1)),
            }
        }
    }
}

fn escape(bytes: &[u8]) -> Option<(Read, usize)> {
    let simple = |letter: u8| {
        Some(match letter {
            b'A' => Key::Up,
            b'B' => Key::Down,
            b'C' => Key::Right,
            b'D' => Key::Left,
            b'H' => Key::Home,
            b'F' => Key::End,
            b'Z' => Key::BackTab,
            b'M' => Key::Enter,
            _ => return None,
        })
    };
    let read = |key: Option<Key>| key.map_or(Read::Nothing, Read::Key);
    match *bytes.get(1)? {
        // Esc, then quickly another key such as Enter or Ctrl+C: both count.
        0..=0x1f | 0x7f => Some((Read::Key(Key::Esc), 1)),
        b'O' => Some((read(simple(*bytes.get(2)?)), 3)),
        b'[' => {
            // The plain text screen's own way of sending F1 to F5.
            if *bytes.get(2)? == b'[' {
                let again = *bytes.get(3)? == b'E';
                return Some((read(again.then_some(Key::Again)), 4));
            }
            let end = bytes[2..].iter().position(|c| (0x40..=0x7e).contains(c))? + 2;
            let (inside, letter) = (&bytes[2..end], bytes[end]);
            let inside = std::str::from_utf8(inside).unwrap_or_default();
            let found = match (letter, inside) {
                (b'M' | b'm', _) if inside.starts_with('<') => read(mouse(&inside[1..], letter)),
                (b'~', "1" | "7") => Read::Key(Key::Home),
                (b'~', "4" | "8") => Read::Key(Key::End),
                (b'~', "3") => Read::Key(Key::Delete),
                (b'~', "15") => Read::Key(Key::Again),
                (b'~', "200") => Read::PasteStart,
                (b'~', "201") => Read::PasteEnd,
                (letter, "") if letter != b'M' => read(simple(letter)),
                _ => Read::Nothing,
            };
            Some((found, end + 1))
        }
        // Alt and a key does nothing here.
        _ => Some((Read::Nothing, 2)),
    }
}

/// button;x;y, with M for pressed and m for let go.
fn mouse(inside: &str, letter: u8) -> Option<Key> {
    let mut numbers = inside.split(';').map(|n| n.parse::<usize>().ok());
    let (button, x, y) = (numbers.next()??, numbers.next()??, numbers.next()??);
    match button {
        0 if letter == b'M' => Some(Key::Click {
            x: x.checked_sub(1)?,
            y: y.checked_sub(1)?,
        }),
        64 => Some(Key::Up),
        65 => Some(Key::Down),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(bytes: &[u8]) -> Vec<Key> {
        let mut keys = Keys::new();
        let mut found = vec![];
        // One byte at a time, as a slow line may send them.
        for &byte in bytes {
            keys.room()[0] = byte;
            keys.added(1);
            found.extend(std::iter::from_fn(|| keys.next(false)));
        }
        found.extend(std::iter::from_fn(|| keys.next(true)));
        assert!(!keys.waiting() && keys.bytes.iter().all(|&b| b == 0));
        found
    }

    #[test]
    fn reads_keys() {
        use Key::*;
        assert_eq!(
            typed("a£é\r\t\u{7f}".as_bytes()),
            [Char('a'), Char('£'), Char('é'), Enter, Tab, Backspace]
        );
        assert_eq!(
            typed(b"\x1b[A\x1bOB\x1b[H\x1b[4~\x1b[Z\x1b[3~\x1b[15~\x1b[[E\x03"),
            [
                Up,
                Down,
                Home,
                End,
                BackTab,
                Delete,
                Again,
                Again,
                Ctrl('c')
            ]
        );
        assert_eq!(typed(b"\x1b"), [Esc]);
        assert_eq!(typed(b"\x1b\x1b[A"), [Esc, Up]);
        assert_eq!(typed(b"\x1b\x1b"), [Esc, Esc]);
        assert_eq!(typed(b"\x1b\x03\x1b\r"), [Esc, Ctrl('c'), Esc, Enter]);
    }
    #[test]
    fn reads_the_mouse() {
        assert_eq!(
            typed(b"\x1b[<0;10;5M\x1b[<0;10;5m\x1b[<2;1;1M\x1b[<65;1;1M\x1b[<0;0;1M"),
            [Key::Click { x: 9, y: 4 }, Key::Down]
        );
    }
    #[test]
    fn passes_over_what_it_does_not_know() {
        let odd = b"\x1ba\x1b[1;5A\x1b[99~\xff\xc3(\x00\xc2\x9b\x1b[31mz";
        assert_eq!(typed(odd), [Key::Char('('), Key::Char('z')]);
        // Cut off, or longer than anything real.
        assert_eq!(typed(b"\x1b[<0;1"), []);
        assert_eq!(
            typed(&[b"\x1b[".as_slice(), &[b'0'; 600]].concat()).len(),
            90
        );
    }
    #[test]
    fn a_paste_is_only_text() {
        assert_eq!(
            typed(b"\x1b[200~a\r\x1b[Ab\x1b[201~\r"),
            [Key::Char('a'), Key::Char('b'), Key::Enter]
        );
    }
}
