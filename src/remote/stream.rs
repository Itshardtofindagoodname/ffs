// What a session prints, for phones that watch it. The shell never waits for them: each has a queue with a limit, and
// one that falls behind gets the whole screen again.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Cursor, Dimensions, Grid, GridCell};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{CharsetIndex, Color, CursorShape, NamedColor, StandardCharset};

use crate::session::lock;

/// What waits for a slow phone, and what may be on its way there.
const QUEUE: usize = 1024 * 1024;
const WINDOW: u64 = 512 * 1024;
/// The most lines of the scrollback a phone gets.
pub const SCROLLBACK: usize = 10_000;
/// Between two pictures of the whole screen.
const REST: Duration = Duration::from_millis(150);

#[derive(Default)]
pub struct Tap(Mutex<State>);

#[derive(Default)]
struct State {
    track: Track,
    viewers: Vec<Arc<Viewer>>,
}

impl Tap {
    /// Call these while the terminal is locked, or a phone that joins misses something or gets it twice.
    /// `held` says that the parser waits for the end of a synchronized update.
    pub fn text(&self, text: &[u8], held: bool) {
        let mut state = lock(&self.0);
        state.track.feed(text);
        if !held {
            state.track.release();
        }
        state.viewers.iter().for_each(|v| v.push(text));
    }

    pub fn released(&self) {
        lock(&self.0).track.release();
    }

    pub fn resized(&self) {
        let mut state = lock(&self.0);
        (state.track.now.region, state.track.applied.region) = (None, None);
        for viewer in &state.viewers {
            lock(&viewer.queue).stale = true;
            viewer.ready.notify_all();
        }
    }

    pub fn join(&self, viewer: Arc<Viewer>) {
        lock(&self.0).viewers.push(viewer);
    }

    pub fn leave(&self, viewer: &Arc<Viewer>) {
        lock(&self.0).viewers.retain(|v| !Arc::ptr_eq(v, viewer));
    }

    pub fn watched(&self) -> bool {
        !lock(&self.0).viewers.is_empty()
    }

    /// A message for the phones, next to the output.
    pub fn tell(&self, message: &str) {
        lock(&self.0).viewers.iter().for_each(|v| v.tell(message.to_owned()));
    }

    pub fn close(&self) {
        lock(&self.0).viewers.drain(..).for_each(|v| v.close());
    }

    /// The whole terminal as it is now. What is printed after it goes to the queue of the viewer.
    fn picture<T: EventListener>(&self, term: &FairMutex<Term<T>>, viewer: &Viewer) -> Next {
        let mut term = term.lock();
        let state = lock(&self.0);
        let bytes = picture(&mut term, &state.track, SCROLLBACK);
        let mut queue = lock(&viewer.queue);
        queue.bytes.clear();
        (queue.stale, queue.drawn) = (false, Some(Instant::now()));
        queue.sent += bytes.len() as u64;
        Next::Picture { cols: term.columns(), lines: term.screen_lines(), bytes }
    }
}

pub struct Viewer {
    queue: Mutex<Queue>,
    ready: Condvar,
}

struct Queue {
    bytes: Vec<u8>,
    messages: VecDeque<String>,
    /// It needs the whole screen.
    stale: bool,
    drawn: Option<Instant>,
    sent: u64,
    /// How much of that the phone has drawn.
    seen: u64,
    closed: bool,
}

pub enum Next {
    Picture { cols: usize, lines: usize, bytes: Vec<u8> },
    Bytes(Vec<u8>),
    Message(String),
    Closed,
}

impl Viewer {
    pub fn new() -> Arc<Self> {
        let queue = Queue {
            bytes: Vec::new(),
            messages: VecDeque::new(),
            stale: true,
            drawn: None,
            sent: 0,
            seen: 0,
            closed: false,
        };
        Arc::new(Self { queue: Mutex::new(queue), ready: Condvar::new() })
    }

    fn push(&self, bytes: &[u8]) {
        let mut queue = lock(&self.queue);
        if queue.stale {
            return;
        }
        if queue.bytes.len() + bytes.len() > QUEUE {
            queue.bytes = Vec::new();
            queue.stale = true;
        } else {
            queue.bytes.extend_from_slice(bytes);
        }
        self.ready.notify_all();
    }

    pub fn tell(&self, message: String) {
        lock(&self.queue).messages.push_back(message);
        self.ready.notify_all();
    }

    pub fn seen(&self, bytes: u64) {
        let mut queue = lock(&self.queue);
        queue.seen = queue.seen.max(bytes.min(queue.sent));
        self.ready.notify_all();
    }

    pub fn close(&self) {
        lock(&self.queue).closed = true;
        self.ready.notify_all();
    }

    /// Waits for what the phone should get next.
    pub fn next<T: EventListener>(&self, tap: &Tap, term: &FairMutex<Term<T>>) -> Next {
        let mut queue = lock(&self.queue);
        loop {
            if let Some(message) = queue.messages.pop_front() {
                return Next::Message(message);
            }
            if queue.closed && (queue.stale || queue.bytes.is_empty()) {
                return Next::Closed;
            }
            let room = queue.sent - queue.seen < WINDOW;
            let rest = queue.drawn.map_or(Duration::ZERO, |at| REST.saturating_sub(at.elapsed()));
            if room && queue.stale && rest.is_zero() {
                drop(queue);
                return tap.picture(term, self);
            }
            if (room || queue.closed) && !queue.stale && !queue.bytes.is_empty() {
                let bytes = std::mem::take(&mut queue.bytes);
                queue.sent += bytes.len() as u64;
                return Next::Bytes(bytes);
            }
            let wait = if room && queue.stale { rest } else { Duration::from_secs(60) };
            queue = self.ready.wait_timeout(queue, wait).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        }
    }
}

/// What the terminal does not tell: the bytes it has read but not acted on yet, and two settings it keeps to itself.
#[derive(Default)]
struct Track {
    at: At,
    /// An unfinished sequence, or a synchronized update that has not ended.
    pending: Vec<u8>,
    /// Where the unfinished sequence starts in there.
    tail: usize,
    params: Vec<u8>,
    held: bool,
    now: Kept,
    /// Without what is still pending.
    applied: Kept,
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
struct Kept {
    region: Option<(u16, Option<u16>)>,
    /// The second set of characters is in use.
    shifted: bool,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum At {
    #[default]
    Text,
    /// Inside of a character of this many more bytes.
    Char(u8),
    Escape,
    Between,
    Control,
    Text2,
}

impl Track {
    fn feed(&mut self, bytes: &[u8]) {
        let mut i = 0;
        while i < bytes.len() {
            if self.at == At::Text && !self.held {
                // Most of the output is text without any state.
                let plain = |b: &u8| matches!(b, 0x20..=0x7f | b'\n' | b'\r');
                i += bytes[i..].iter().take_while(|b| plain(b)).count();
                if i == bytes.len() {
                    break;
                }
            }
            self.step(bytes[i]);
            i += 1;
        }
    }

    fn step(&mut self, byte: u8) {
        if byte == 0x1b {
            self.start(byte, At::Escape);
            return;
        }
        match self.at {
            At::Text => match byte {
                0xc2..=0xdf => self.start(byte, At::Char(1)),
                0xe0..=0xef => self.start(byte, At::Char(2)),
                0xf0..=0xf4 => self.start(byte, At::Char(3)),
                _ => {
                    if matches!(byte, 0x0e | 0x0f) {
                        self.now.shifted = byte == 0x0e;
                    }
                    self.start(byte, At::Text);
                    self.done();
                }
            },
            At::Char(left) if matches!(byte, 0x80..=0xbf) => {
                self.pending.push(byte);
                match left {
                    1 => self.done(),
                    _ => self.at = At::Char(left - 1),
                }
            }
            At::Char(_) => {
                self.at = At::Text;
                self.step(byte);
            }
            _ if matches!(byte, 0x18 | 0x1a) => {
                self.pending.push(byte);
                self.done();
            }
            At::Escape | At::Between => {
                self.pending.push(byte);
                match byte {
                    b'[' if self.at == At::Escape => {
                        self.params.clear();
                        self.at = At::Control;
                    }
                    b']' | b'P' | b'X' | b'^' | b'_' if self.at == At::Escape => self.at = At::Text2,
                    0x20..=0x2f => self.at = At::Between,
                    0x30..=0x7e => {
                        if byte == b'c' && self.at == At::Escape {
                            self.now = Kept::default();
                        }
                        self.done();
                    }
                    _ => {}
                }
            }
            At::Control => {
                self.pending.push(byte);
                match byte {
                    0x40..=0x7e => {
                        self.control(byte);
                        self.done();
                    }
                    _ if self.params.len() < 32 => self.params.push(byte),
                    _ => {}
                }
            }
            At::Text2 => {
                self.pending.push(byte);
                if byte == 7 {
                    self.done();
                }
            }
        }
    }

    fn start(&mut self, byte: u8, at: At) {
        // An escape ends what came before it, and an unfinished sequence does nothing.
        self.pending.truncate(if self.held { self.pending.len() } else { 0 });
        self.tail = self.pending.len();
        self.pending.push(byte);
        self.at = at;
    }

    fn done(&mut self) {
        self.at = At::Text;
        if !self.held {
            self.pending.clear();
            self.applied = self.now;
        }
        self.tail = self.pending.len();
    }

    fn control(&mut self, last: u8) {
        match (self.params.as_slice(), last) {
            (b"?2026", b'h') => self.held = true,
            (b"?2026", b'l') => self.held = false,
            (params, b'r') if params.iter().all(|b| b.is_ascii_digit() || *b == b';') => {
                let text = String::from_utf8_lossy(params);
                let mut numbers = text.split(';').map(|n| n.parse::<u16>().ok().filter(|n| *n > 0));
                let (top, bottom) = (numbers.next().flatten().unwrap_or(1), numbers.next().flatten());
                if bottom.is_none_or(|bottom| top < bottom) {
                    self.now.region = Some((top, bottom)).filter(|r| *r != (1, None));
                }
            }
            _ => {}
        }
    }

    /// The terminal has acted on everything but an unfinished sequence.
    fn release(&mut self) {
        if std::mem::take(&mut self.held) {
            self.pending.drain(..self.tail);
            self.tail = 0;
        }
        self.applied = self.now;
        if self.at == At::Text {
            self.pending.clear();
        }
    }
}

/// Everything that makes a terminal look and behave like this one, once it was reset.
fn picture<T: EventListener>(term: &mut Term<T>, track: &Track, most: usize) -> Vec<u8> {
    let mut out = Out::default();
    let mode = *term.mode();
    if mode.contains(TermMode::ALT_SCREEN) {
        // There is no other way to the grid behind a full-screen program. Leaving and entering clears its own.
        let (shown, chosen) = (term.grid().clone(), term.selection.take());
        term.swap_alt();
        out.grid(term.grid(), most);
        out.cursor(&term.grid().cursor, term.grid(), Some(0));
        out.text.push_str("\x1b[m\x1b[?1049h");
        out.style = None;
        term.swap_alt();
        *term.grid_mut() = shown;
        term.selection = chosen;
        out.grid(term.grid(), 0);
    } else {
        out.grid(term.grid(), most);
    }
    out.state(term, track, mode);
    let mut bytes = out.text.into_bytes();
    bytes.extend_from_slice(&track.pending);
    bytes
}

#[derive(Default)]
struct Out {
    text: String,
    /// Of the last cell. None is the plain one.
    style: Option<Cell>,
    link: Option<String>,
}

const LOOKS: Flags = Flags::INVERSE
    .union(Flags::BOLD_ITALIC)
    .union(Flags::DIM)
    .union(Flags::HIDDEN)
    .union(Flags::STRIKEOUT)
    .union(Flags::ALL_UNDERLINES);

impl Out {
    fn grid(&mut self, grid: &Grid<Cell>, most: usize) {
        let columns = grid.columns();
        let top = -(grid.history_size().min(most) as i32);
        let last = grid.screen_lines() as i32 - 1;
        let used = |line: i32| {
            let row = &grid[Line(line)];
            (0..columns).rev().find(|&c| !row[Column(c)].is_empty()).map_or(0, |c| c + 1)
        };
        for line in top..=last {
            let row = &grid[Line(line)];
            let wraps = line < last && row[Column(columns - 1)].flags.contains(Flags::WRAPLINE);
            let before = self.text.len();
            for column in 0..if wraps { columns } else { used(line) } {
                let cell = &row[Column(column)];
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }
                if cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER)
                    && wraps
                    && grid[Line(line + 1)][Column(0)].flags.contains(Flags::WIDE_CHAR)
                {
                    continue;
                }
                self.cell(cell);
            }
            let continues = line > top && grid[Line(line - 1)][Column(columns - 1)].flags.contains(Flags::WRAPLINE);
            if continues && self.text.len() == before {
                // Only a character makes the line before it wrap.
                self.look(None);
                self.text.push(' ');
            }
            if !wraps && line < last {
                self.look(None);
                self.text.push_str("\r\n");
            }
        }
        self.look(None);
    }

    fn cell(&mut self, cell: &Cell) {
        self.look(Some(cell));
        self.text.push(if cell.c.is_control() { ' ' } else { cell.c });
        self.text.extend(cell.zerowidth().unwrap_or_default());
    }

    fn look(&mut self, cell: Option<&Cell>) {
        let link = cell.and_then(Cell::hyperlink).filter(|l| !l.uri().starts_with("ffs:"));
        let uri = link.as_ref().map(|l| l.uri());
        if uri != self.link.as_deref() {
            let _ = write!(self.text, "\x1b]8;;{}\x1b\\", uri.unwrap_or_default());
            self.link = uri.map(str::to_owned);
        }
        let plain = Cell::default();
        let (new, old) = (cell.unwrap_or(&plain), self.style.as_ref().unwrap_or(&plain));
        let looks = |c: &Cell| (c.fg, c.bg, c.flags & LOOKS, c.underline_color());
        if looks(new) == looks(old) {
            return;
        }
        self.text.push_str("\x1b[0");
        for (flag, code) in [
            (Flags::BOLD, "1"),
            (Flags::DIM, "2"),
            (Flags::ITALIC, "3"),
            (Flags::UNDERLINE, "4"),
            (Flags::DOUBLE_UNDERLINE, "4:2"),
            (Flags::UNDERCURL, "4:3"),
            (Flags::DOTTED_UNDERLINE, "4:4"),
            (Flags::DASHED_UNDERLINE, "4:5"),
            (Flags::INVERSE, "7"),
            (Flags::HIDDEN, "8"),
            (Flags::STRIKEOUT, "9"),
        ] {
            if new.flags.contains(flag) {
                let _ = write!(self.text, ";{code}");
            }
        }
        self.color(new.fg, 30);
        self.color(new.bg, 40);
        match new.underline_color() {
            Some(Color::Spec(c)) => drop(write!(self.text, ";58:2::{}:{}:{}", c.r, c.g, c.b)),
            Some(Color::Indexed(i)) => drop(write!(self.text, ";58:5:{i}")),
            _ => {}
        }
        self.text.push('m');
        self.style = Some(new.clone());
    }

    fn color(&mut self, color: Color, base: usize) {
        let _ = match color {
            Color::Spec(c) => write!(self.text, ";{};2;{};{};{}", base + 8, c.r, c.g, c.b),
            Color::Indexed(i) => write!(self.text, ";{};5;{i}", base + 8),
            Color::Named(name) => match name as usize {
                i @ 0..=7 => write!(self.text, ";{}", base + i),
                i @ 8..=15 => write!(self.text, ";{}", base + 60 + i - 8),
                _ => Ok(()),
            },
        };
    }

    /// Puts the cursor in its place, and gives it the look of what is printed next.
    fn cursor(&mut self, cursor: &Cursor<Cell>, grid: &Grid<Cell>, from: Option<i32>) {
        let Point { line, column } = cursor.point;
        let row = line.0 - from.unwrap_or(0) + 1;
        let _ = write!(self.text, "\x1b[{row};{}H", column.0 + 1);
        if cursor.input_needs_wrap {
            // At the end of a line, where the next character goes to a new one.
            let mut last = column;
            if grid[line][last].flags.contains(Flags::WIDE_CHAR_SPACER) {
                last -= 1;
                let _ = write!(self.text, "\x1b[{row};{}H", last.0 + 1);
            }
            self.cell(&grid[line][last].clone());
        }
        self.look(Some(&cursor.template));
    }

    // shortcut: tab stops that a program moved are not sent, alacritty_terminal keeps them to itself.
    fn state<T: EventListener>(&mut self, term: &Term<T>, track: &Track, mode: TermMode) {
        let (grid, kept) = (term.grid(), track.applied);
        for i in 0..=NamedColor::Cursor as usize {
            let Some(c) = term.colors()[i] else { continue };
            let what = if i < 256 { format!("4;{i}") } else { (i - 256 + 10).to_string() };
            let _ = write!(self.text, "\x1b]{what};rgb:{:02x}/{:02x}/{:02x}\x1b\\", c.r, c.g, c.b);
        }
        if grid.saved_cursor != Cursor::default() {
            self.cursor(&grid.saved_cursor, grid, None);
            self.text.push_str("\x1b7");
        }
        if let Some((top, bottom)) = kept.region {
            let bottom = bottom.map_or(String::new(), |b| b.to_string());
            let _ = write!(self.text, "\x1b[{top};{bottom}r");
        }
        let origin = mode.contains(TermMode::ORIGIN);
        if origin {
            self.text.push_str("\x1b[?6h");
        }
        let top = kept.region.filter(|_| origin).map_or(0, |(top, _)| top as i32 - 1);
        self.cursor(&grid.cursor, grid, Some(top));
        for (on, set) in [
            (TermMode::APP_CURSOR, "\x1b[?1h"),
            (TermMode::APP_KEYPAD, "\x1b="),
            (TermMode::MOUSE_REPORT_CLICK, "\x1b[?1000h"),
            (TermMode::MOUSE_DRAG, "\x1b[?1002h"),
            (TermMode::MOUSE_MOTION, "\x1b[?1003h"),
            (TermMode::UTF8_MOUSE, "\x1b[?1005h"),
            (TermMode::SGR_MOUSE, "\x1b[?1006h"),
            (TermMode::FOCUS_IN_OUT, "\x1b[?1004h"),
            (TermMode::BRACKETED_PASTE, "\x1b[?2004h"),
            (TermMode::INSERT, "\x1b[4h"),
            (TermMode::LINE_FEED_NEW_LINE, "\x1b[20h"),
        ] {
            if mode.contains(on) {
                self.text.push_str(set);
            }
        }
        for (on, reset) in [
            (TermMode::SHOW_CURSOR, "\x1b[?25l"),
            (TermMode::LINE_WRAP, "\x1b[?7l"),
            (TermMode::ALTERNATE_SCROLL, "\x1b[?1007l"),
        ] {
            if !mode.contains(on) {
                self.text.push_str(reset);
            }
        }
        let style = term.cursor_style();
        let shape = match style.shape {
            CursorShape::Underline => 4,
            CursorShape::Beam => 6,
            _ => 2,
        };
        let _ = write!(self.text, "\x1b[{} q", shape - style.blinking as u8);
        for (set, mark) in [(CharsetIndex::G0, '('), (CharsetIndex::G1, ')')] {
            if grid.cursor.charsets[set] == StandardCharset::SpecialCharacterAndLineDrawing {
                let _ = write!(self.text, "\x1b{mark}0");
            }
        }
        if kept.shifted {
            self.text.push('\x0e');
        }
    }
}

#[cfg(test)]
pub mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler, Timeout};

    use super::*;
    use crate::session::GridSize;

    pub struct Shell {
        pub term: FairMutex<Term<VoidListener>>,
        pub tap: Tap,
        parser: Processor<StdSyncHandler>,
    }

    impl Shell {
        pub fn new(cols: usize, lines: usize) -> Self {
            let term = FairMutex::new(Term::new(Config::default(), &GridSize { cols, lines }, VoidListener));
            Self { term, tap: Tap::default(), parser: Processor::new() }
        }

        pub fn print(&mut self, bytes: &[u8]) {
            let mut term = self.term.lock();
            self.parser.advance(&mut *term, bytes);
            self.tap.text(bytes, self.parser.sync_timeout().pending_timeout());
        }

        fn end_update(&mut self) {
            let mut term = self.term.lock();
            self.parser.stop_sync(&mut *term);
            self.tap.released();
        }
    }

    /// Everything a user could see, now or after the program goes on.
    fn seen(shell: &Shell) -> String {
        let mut term = shell.term.lock();
        let mut text = format!("{:?}\n", *term.mode());
        let alt = term.mode().contains(TermMode::ALT_SCREEN);
        for screen in 0..if alt { 2 } else { 1 } {
            if screen == 1 {
                term.swap_alt();
            }
            let grid = term.grid();
            let cursor = &grid.cursor;
            text += &format!("{:?} {} {:?}\n", cursor.point, cursor.input_needs_wrap, cursor.charsets);
            for line in -(grid.history_size() as i32)..grid.screen_lines() as i32 {
                for column in 0..grid.columns() {
                    let c = &grid[Line(line)][Column(column)];
                    let looks = (c.fg, c.bg, c.flags & (LOOKS | Flags::WIDE_CHAR | Flags::WRAPLINE));
                    let char = if c.c == '\t' { ' ' } else { c.c };
                    if looks == (Cell::default().fg, Cell::default().bg, Flags::empty()) && c.zerowidth().is_none() {
                        text.push(char);
                    } else {
                        text += &format!("<{char}{:?}{looks:?}>", c.zerowidth());
                    }
                }
                text.push('\n');
            }
        }
        text
    }

    fn copy(shell: &Shell, viewer: &Viewer, into: &mut Option<Shell>) {
        while !{ lock(&viewer.queue).bytes.is_empty() && !lock(&viewer.queue).stale } {
            lock(&viewer.queue).drawn = None;
            match viewer.next(&shell.tap, &shell.term) {
                Next::Picture { cols, lines, bytes } => {
                    let mut phone = Shell::new(cols, lines);
                    phone.print(&bytes);
                    viewer.seen(u64::MAX);
                    *into = Some(phone);
                }
                Next::Bytes(bytes) => {
                    into.as_mut().expect("a picture comes first").print(&bytes);
                    viewer.seen(u64::MAX);
                }
                _ => {}
            }
        }
    }

    const OUTPUTS: &[&[u8]] = &[
        b"one\r\ntwo \x1b[1;31mred\x1b[0m \x1b[48;2;1;2;3mback\x1b[4:3;58:2::9:8:7mcurl\x1b[m\r\nthree\tfour\x1b[7m  \x1b[m\r\n",
        "a line that is longer than the screen, with wide 漢字漢字漢字漢字 and e\u{301} 👩\u{200d}💻 in it\r\nnext\r\n12345678901234567890".as_bytes(),
        b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\r\n8\r\n\x1b[2;4r\x1b[4;1Hin\r\nthe\r\nregion\x1b[?6h\x1b[2;2Hat\x1b7\x1b[1;1H\r\nmore\x1b8back\x1b[?6l\x1b[r.",
        b"shell\r\n$ vim\x1b[?1049h\x1b[?1h\x1b=\x1b[?1000h\x1b[?1006h\x1b[2J\x1b[1;1Hfile\x1b[6;1H\x1b[7mstatus\x1b[m\x1b[?25l\x1b[3;3H\x1b[5 qx\x1b[?2004h\x1b[?1049l$ back\r\nand on\r\n",
        b"\x1b[?2026hheld \x1b[32mtext\r\nmore\x1b[?2026lshown\x1b[?2026h again\x1b[2;3r\x1b[?2026l\r\n\n\n\n\nend",
        b"\x1b(0lqqk\x1b(B box \x1b)0\x0eqqq\x0f plain\x1b]0;title\x07after\x1b]8;;http://a.b\x1b\\link\x1b]8;;\x1b\\ \x1bPq\x1b\\\x18x\x1b[4hins\x1b[1Dert\x1b[4l\x1bcnew",
    ];

    #[test]
    fn a_phone_that_joins_at_any_byte_sees_the_same_as_the_pc() {
        for (n, output) in OUTPUTS.iter().enumerate() {
            for at in 0..=output.len() {
                let mut shell = Shell::new(20, 6);
                let (viewer, mut phone) = (Viewer::new(), None);
                output[..at].chunks(7).for_each(|part| shell.print(part));
                shell.tap.join(viewer.clone());
                copy(&shell, &viewer, &mut phone);
                for part in output[at..].chunks(5) {
                    shell.print(part);
                    copy(&shell, &viewer, &mut phone);
                }
                let (pc, phone) = (seen(&shell), seen(&phone.unwrap()));
                assert_eq!(pc, phone, "output {n}, joined at {at}");
            }
        }
    }

    #[test]
    fn an_update_that_never_ends_is_not_sent_twice() {
        let mut shell = Shell::new(20, 6);
        shell.print(b"a\x1b[?2026hbc\x1b[3");
        shell.end_update();
        let (viewer, mut phone) = (Viewer::new(), None);
        shell.tap.join(viewer.clone());
        copy(&shell, &viewer, &mut phone);
        shell.print(b"1mred");
        copy(&shell, &viewer, &mut phone);
        assert_eq!(seen(&shell), seen(&phone.unwrap()));
    }

    #[test]
    fn looking_behind_a_full_screen_program_changes_nothing() {
        let mut shell = Shell::new(20, 4);
        shell.print(b"1\r\n2\r\n3\r\n4\r\n5\r\n\x1b[?1049h\x1b[31mvim\x1b[2;5H");
        let term = &mut shell.term.lock();
        let before = (term.grid().clone(), *term.mode());
        let first = picture(term, &Track::default(), SCROLLBACK);
        assert!(before == (term.grid().clone(), *term.mode()));
        assert_eq!(first, picture(term, &Track::default(), SCROLLBACK));
    }

    #[test]
    fn a_phone_that_falls_behind_gets_the_screen_again() {
        let mut shell = Shell::new(80, 24);
        let (viewer, mut phone) = (Viewer::new(), None);
        shell.tap.join(viewer.clone());
        copy(&shell, &viewer, &mut phone);
        let line = "a line that nobody reads\r\n".repeat(1000);
        let started = Instant::now();
        for _ in 0..200 {
            shell.print(line.as_bytes());
            assert!(lock(&viewer.queue).bytes.len() <= QUEUE);
        }
        assert!(started.elapsed() < Duration::from_secs(30));
        assert!(lock(&viewer.queue).stale);
        shell.print(b"the end");
        copy(&shell, &viewer, &mut phone);
        let phone = phone.unwrap();
        assert_eq!(seen(&shell), seen(&phone));
        assert!(phone.term.lock().history_size() > 9000);
    }

    #[test]
    fn nothing_more_is_sent_until_the_phone_has_drawn_it() {
        let mut shell = Shell::new(80, 24);
        let viewer = Viewer::new();
        shell.tap.join(viewer.clone());
        assert!(matches!(viewer.next(&shell.tap, &shell.term), Next::Picture { .. }));
        shell.print(&vec![b'x'; WINDOW as usize]);
        assert!(matches!(viewer.next(&shell.tap, &shell.term), Next::Bytes(_)));
        shell.print(b"more");
        viewer.tell("hello".into());
        assert!(matches!(viewer.next(&shell.tap, &shell.term), Next::Message(_)));
        std::thread::scope(|scope| {
            let next = scope.spawn(|| viewer.next(&shell.tap, &shell.term));
            std::thread::sleep(Duration::from_millis(100));
            assert!(!next.is_finished());
            viewer.seen(WINDOW);
            assert!(matches!(next.join().unwrap(), Next::Bytes(bytes) if bytes == b"more"));
        });
    }
}
