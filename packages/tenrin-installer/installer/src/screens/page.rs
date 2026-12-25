//! Lays a page of lines out in a column, and says where a click lands.
use super::keys::Key;
use std::{ops::Range, sync::Once};

/// The terminal's own colours, so a page follows dark and light by itself. The
/// numbers are its 16 slots (the Chromatic Language): 6 Jade, 1 Coral, 2 Sage,
/// 8 the quiet one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Plain,
    Strong,
    Quiet,
    Here,
    Error,
    Good,
}
impl Tone {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Tone::Plain => "\x1b[0m",
            Tone::Strong => "\x1b[0;1m",
            Tone::Quiet => "\x1b[0;90m",
            Tone::Here => "\x1b[0;36m",
            Tone::Error => "\x1b[0;31m",
            Tone::Good => "\x1b[0;32m",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cell {
    pub c: char,
    pub tone: Tone,
    pub target: Option<Key>,
}

/// A line of a page before it is wrapped. Everything keeps to the right of a
/// narrow edge, where the marker goes.
#[derive(Clone, Default)]
pub(crate) struct Line {
    cells: Vec<Cell>,
    marker: Option<(char, Tone)>,
    /// Something at the right-hand end of the line.
    right: Vec<Cell>,
    /// Typed text: broken anywhere, not only between words.
    typed: bool,
    /// The place in the text the next key goes.
    cursor: Option<usize>,
}
impl Line {
    pub(crate) fn blank() -> Self {
        Self::default()
    }
    pub(crate) fn new(text: &str, tone: Tone) -> Self {
        Self::blank().and(text, tone)
    }
    pub(crate) fn and(self, text: &str, tone: Tone) -> Self {
        self.link(text, tone, None)
    }
    /// Text that does something when clicked.
    pub(crate) fn link(mut self, text: &str, tone: Tone, target: Option<Key>) -> Self {
        let cell = |c| Cell { c, tone, target };
        self.cells.extend(text.chars().map(cell));
        self
    }
    pub(crate) fn marked(mut self, marker: char, tone: Tone) -> Self {
        self.marker = Some((marker, tone));
        self
    }
    pub(crate) fn right(mut self, text: &str, tone: Tone) -> Self {
        self.right = Line::new(text, tone).cells;
        self
    }
    pub(crate) fn typed(mut self, cursor: Option<usize>) -> Self {
        self.typed = true;
        self.cursor = cursor;
        self
    }
    /// The whole line does this when clicked.
    pub(crate) fn target(mut self, key: Key) -> Self {
        self.cells.iter_mut().for_each(|c| c.target = Some(key));
        self
    }
}

#[derive(Default)]
pub(crate) struct Page {
    pub header: Vec<Line>,
    pub body: Vec<Line>,
    pub footer: Vec<Line>,
    /// The lines of the body that must be in view.
    pub focus: Option<Range<usize>>,
    /// Rows the person has moved past that.
    pub scroll: usize,
}

/// What goes on the screen, row by row, and what each place in it does.
#[derive(Default)]
pub(crate) struct Laid {
    pub rows: Vec<Vec<Cell>>,
    pub left: usize,
    /// Column and row.
    pub cursor: Option<(usize, usize)>,
    /// The furthest `Page::scroll` could usefully go.
    pub scroll_end: usize,
}
impl Laid {
    pub(crate) fn target(&self, x: usize, y: usize) -> Option<Key> {
        let mut at = self.left;
        for cell in self.rows.get(y)? {
            let next = at + width(cell.c);
            if (at..next).contains(&x) {
                return cell.target;
            }
            at = next;
        }
        None
    }
}

const COLUMN: usize = 64;
/// The marker and a space.
const EDGE: usize = 2;

/// How many columns a character takes. None for control characters and those
/// that are invisible or turn text around: they are never sent to the terminal.
fn columns(c: char) -> Option<usize> {
    if c.is_ascii() {
        return (!c.is_control()).then_some(1);
    }
    extern "C" {
        fn wcwidth(c: libc::wchar_t) -> libc::c_int;
    }
    static ONCE: Once = Once::new();
    // glibc knows widths only once told which characters there are.
    ONCE.call_once(|| unsafe {
        libc::setlocale(libc::LC_CTYPE, c"C.UTF-8".as_ptr());
    });
    let hidden = matches!(
        c,
        '\u{ad}'
            | '\u{61c}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
    );
    if hidden {
        return None;
    }
    usize::try_from(unsafe { wcwidth(c as libc::wchar_t) }).ok()
}
/// One that can't be shown is drawn as a question mark, so it takes one.
pub(crate) fn width(c: char) -> usize {
    columns(c).unwrap_or(1)
}
pub(crate) fn can_show(c: char) -> bool {
    columns(c).is_some()
}
fn total(cells: &[Cell]) -> usize {
    cells.iter().map(|c| width(c.c)).sum()
}
fn spaces(n: usize) -> impl Iterator<Item = Cell> {
    let space = Cell {
        c: ' ',
        tone: Tone::Plain,
        target: None,
    };
    std::iter::repeat_n(space, n)
}

/// Where each row of the text starts and ends.
fn wrap(line: &Line, room: usize) -> Vec<Range<usize>> {
    let cells = &line.cells;
    let mut rows = vec![];
    let mut start = 0;
    loop {
        let mut used = 0;
        let mut end = start;
        while end < cells.len() && used + width(cells[end].c) <= room {
            used += width(cells[end].c);
            end += 1;
        }
        if end == cells.len() {
            rows.push(start..end);
            return rows;
        }
        // Always go forward, however narrow it is.
        end = end.max(start + 1);
        let space = (start + 1..=end).rev().find(|&i| cells[i].c == ' ');
        match space {
            Some(space) if !line.typed => {
                rows.push(start..space);
                start = space + 1;
            }
            _ => {
                rows.push(start..end);
                start = end;
            }
        }
    }
}

struct Wrapped {
    rows: Vec<Vec<Cell>>,
    cursor: Option<(usize, usize)>,
    /// The first row of each line, and one past the last.
    starts: Vec<usize>,
}

fn wrap_all(lines: &[Line], column: usize) -> Wrapped {
    let room = column.saturating_sub(EDGE).max(1);
    let mut all = Wrapped {
        rows: vec![],
        cursor: None,
        starts: vec![0],
    };
    for line in lines {
        for (i, range) in wrap(line, room).into_iter().enumerate() {
            let cells = &line.cells[range.clone()];
            if let Some(cursor) = line
                .cursor
                .filter(|c| (range.start..=range.end).contains(c))
            {
                // A full row: the next key is the first of the row below, if
                // there is one, which then wins.
                let x = (EDGE + total(&cells[..cursor - range.start])).min(column - 1);
                all.cursor = Some((x, all.rows.len()));
            }
            let target = line.cells.first().and_then(|c| c.target);
            let mut edge = spaces(EDGE).collect::<Vec<_>>();
            // A bar runs down beside every row; a sign stands only at the first.
            let bar = |c| matches!(c, '\u{258c}' | '\u{2502}');
            if let Some((c, tone)) = line.marker.filter(|m| i == 0 || bar(m.0)) {
                edge[0] = Cell { c, tone, target };
            }
            let mut row = [&edge, cells].concat();
            let gap = column.saturating_sub(total(&row) + total(&line.right));
            if i == 0 && !line.right.is_empty() && gap > 0 {
                row.extend(spaces(gap));
                row.extend(&line.right);
            }
            all.rows.push(row);
        }
        all.starts.push(all.rows.len());
    }
    all
}

impl Page {
    pub(crate) fn lay(&self, columns: usize, rows: usize) -> Laid {
        let column = COLUMN.min(columns);
        if column <= EDGE || rows == 0 {
            return Laid::default();
        }
        let mut header = wrap_all(&self.header, column).rows;
        let body = wrap_all(&self.body, column);
        let footer = wrap_all(&self.footer, column);
        let (mut footer, typing) = (footer.rows, footer.cursor);
        // On a tiny screen the question itself matters most.
        footer.truncate((rows / 2).max(usize::from(rows > 1)));
        if header.len() + footer.len() + 4 > rows {
            header.truncate(rows.saturating_sub(footer.len() + 4));
        }
        let room = rows - header.len() - footer.len();

        let end = body.rows.len().saturating_sub(room);
        let focus = match &self.focus {
            Some(f) => body.starts[f.start]..body.starts[f.end],
            None => 0..0,
        };
        // Enough to bring the focus up from below, with a row to spare for the
        // words that say there is more.
        let first = (focus.end + 1).saturating_sub(room).min(focus.start);
        let top = (first + self.scroll).min(end);
        let mut shown = body.rows[top..(top + room).min(body.rows.len())].to_vec();
        let more = |words: &str| {
            wrap_all(&[Line::new(words, Tone::Quiet)], column)
                .rows
                .remove(0)
        };
        if shown.len() > 2 {
            if top > 0 {
                shown[0] = more("\u{2191} more");
            }
            if top < end {
                *shown.last_mut().unwrap() = more("\u{2193} more");
            }
        }

        let spare = room - shown.len();
        let above = (spare / 4).min(6);
        let mut all = vec![vec![]; above];
        all.append(&mut header);
        let start = all.len();
        all.append(&mut shown);
        all.resize(rows - footer.len(), vec![]);
        let left = (columns - column) / 2;
        let typing = typing
            .filter(|(_, y)| *y < footer.len())
            .map(|(x, y)| (left + x, all.len() + y));
        all.append(&mut footer);
        Laid {
            cursor: body
                .cursor
                .filter(|(_, y)| (top..top + room).contains(y))
                .map(|(x, y)| (left + x, start + y - top))
                .or(typing),
            rows: all,
            left,
            scroll_end: end.saturating_sub(first),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn text(laid: &Laid) -> Vec<String> {
        let row = |r: &Vec<Cell>| r.iter().map(|c| c.c).collect::<String>();
        laid.rows
            .iter()
            .map(|r| row(r).trim_end().to_owned())
            .collect()
    }
    fn page(lines: Vec<Line>) -> Page {
        Page {
            body: lines,
            ..Page::default()
        }
    }

    #[test]
    fn wraps_between_words_and_typed_text_anywhere() {
        let words = page(vec![Line::new("one two threefour", Tone::Plain)]);
        assert_eq!(
            text(&words.lay(9, 4)),
            ["  one two", "  threefo", "  ur", ""]
        );
        let typed = page(vec![Line::new("a bcdef", Tone::Plain).typed(Some(7))]);
        let laid = typed.lay(6, 3);
        assert_eq!(text(&laid), ["  a bc", "  def", ""]);
        assert_eq!(laid.cursor, Some((5, 1)));
    }
    #[test]
    fn centres_the_column_and_knows_what_was_clicked() {
        let line = Line::new("Esc", Tone::Strong)
            .target(Key::Esc)
            .marked('|', Tone::Here);
        let laid = page(vec![line]).lay(100, 1);
        assert_eq!(laid.left, 18);
        for (x, target) in [
            (17, None),
            (18, Some(Key::Esc)),
            (19, None),
            (22, Some(Key::Esc)),
        ] {
            assert_eq!(laid.target(x, 0), target, "{x}");
        }
        assert_eq!(laid.target(22, 1), None);
        let line = Line::new("Title", Tone::Plain).right("1 of 5", Tone::Quiet);
        let laid = page(vec![line]).lay(30, 1);
        assert_eq!(text(&laid), ["  Title                 1 of 5"]);
    }
    #[test]
    fn keeps_the_chosen_row_in_view() {
        let lines = (0..20).map(|i| Line::new(&format!("row {i}"), Tone::Plain));
        let mut page = page(lines.collect());
        for at in 0..20 {
            page.focus = Some(at..at + 1);
            let shown = text(&page.lay(20, 6));
            assert_eq!(shown.len(), 6);
            assert!(shown.contains(&format!("  row {at}")), "{at} {shown:?}");
        }
        page.focus = None;
        let laid = page.lay(20, 6);
        assert_eq!(laid.scroll_end, 14);
        assert_eq!(text(&laid)[5], "  \u{2193} more");
        page.scroll = 14;
        assert_eq!(text(&page.lay(20, 6))[5], "  row 19");
    }
    #[test]
    fn wide_and_odd_characters_keep_their_place() {
        assert_eq!(width('a'), 1);
        assert_eq!(width('é'), 1);
        assert_eq!(width('花'), 2);
        assert_eq!(width('\u{301}'), 0);
        for c in ['\u{1b}', '\u{9b}', '\u{202e}', '\u{200b}'] {
            assert!(!can_show(c));
            assert_eq!(width(c), 1);
        }
    }
}
