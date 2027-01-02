//! Selecting in the scrollback with the keys of vi.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vi_mode::{ViModeCursor, ViMotion};
use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::search::Search;

/// A line counted from the top of the scrollback, so new output does not move it, and a column.
pub type Place = (i32, usize);

pub struct Select {
    pub session: u64,
    pub at: Place,
    /// Where the selection starts, and its kind.
    pub from: Option<(Place, SelectionType)>,
    /// The last search, for n and N.
    pub search: Option<Search>,
}

#[derive(Debug, PartialEq)]
pub enum Step {
    Move(ViMotion),
    /// Lines, down is more.
    Lines(i32),
    Top,
    Bottom,
    Start(SelectionType),
    Copy,
    Find,
    /// The next older match, or the next newer one.
    Hit(bool),
    /// Takes the selection away, or leaves if there is none.
    Back,
    Leave,
}

/// `page` is how many lines are shown. None are keys that do nothing here.
pub fn step(key: &Key, mods: ModifiersState, page: i32) -> Option<Step> {
    use ViMotion::*;
    if mods.control_key() {
        let Key::Character(c) = key else { return None };
        return Some(match c.to_lowercase().as_str() {
            "u" => Step::Lines(-page / 2),
            "d" => Step::Lines(page / 2),
            "b" => Step::Lines(-page),
            "f" => Step::Lines(page),
            "v" => Step::Start(SelectionType::Block),
            _ => return None,
        });
    }
    Some(match key {
        Key::Named(named) => match named {
            NamedKey::Escape => Step::Back,
            NamedKey::Enter => Step::Copy,
            NamedKey::ArrowUp => Step::Move(Up),
            NamedKey::ArrowDown => Step::Move(Down),
            NamedKey::ArrowLeft => Step::Move(Left),
            NamedKey::ArrowRight => Step::Move(Right),
            NamedKey::Home => Step::Move(First),
            NamedKey::End => Step::Move(Last),
            NamedKey::PageUp => Step::Lines(-page),
            NamedKey::PageDown => Step::Lines(page),
            NamedKey::Space => Step::Start(SelectionType::Simple),
            _ => return None,
        },
        Key::Character(c) => match c.as_str() {
            "k" => Step::Move(Up),
            "j" => Step::Move(Down),
            "h" => Step::Move(Left),
            "l" => Step::Move(Right),
            "w" => Step::Move(SemanticRight),
            "b" => Step::Move(SemanticLeft),
            "e" => Step::Move(SemanticRightEnd),
            "W" => Step::Move(WordRight),
            "B" => Step::Move(WordLeft),
            "E" => Step::Move(WordRightEnd),
            "0" => Step::Move(First),
            "^" => Step::Move(FirstOccupied),
            "$" => Step::Move(Last),
            "%" => Step::Move(Bracket),
            "{" => Step::Move(ParagraphUp),
            "}" => Step::Move(ParagraphDown),
            "H" => Step::Move(High),
            "M" => Step::Move(Middle),
            "L" => Step::Move(Low),
            "g" => Step::Top,
            "G" => Step::Bottom,
            "v" => Step::Start(SelectionType::Simple),
            "V" => Step::Start(SelectionType::Lines),
            "y" => Step::Copy,
            "/" => Step::Find,
            "n" => Step::Hit(false),
            "N" => Step::Hit(true),
            "q" => Step::Leave,
            _ => return None,
        },
        _ => return None,
    })
}

impl Select {
    pub fn point<T>(&self, term: &Term<T>) -> Point {
        point(term, self.at)
    }

    /// Goes where a key leads, without showing it yet.
    pub fn go<T: EventListener>(&mut self, term: &mut Term<T>, step: &Step) {
        let now = self.point(term);
        let to = match step {
            Step::Move(motion) => ViModeCursor::new(now).motion(term, *motion).point,
            Step::Lines(n) => Point::new(Line(now.line.0.saturating_add(*n)), now.column),
            Step::Top => Point::new(term.topmost_line(), Column(0)),
            Step::Bottom => term.grid().cursor.point,
            _ => now,
        };
        let line = to.line.0.clamp(term.topmost_line().0, term.bottommost_line().0);
        self.at = (line + term.history_size() as i32, to.column.0.min(term.columns() - 1));
    }

    /// The same kind again takes the selection away.
    pub fn start(&mut self, kind: SelectionType) {
        self.from = match self.from.take() {
            Some((_, old)) if old == kind => None,
            Some((from, _)) => Some((from, kind)),
            None => Some((self.at, kind)),
        };
    }

    /// Selects from where it started up to here, with both ends.
    pub fn mark<T: EventListener>(&self, term: &mut Term<T>) {
        term.selection = self.from.map(|(from, kind)| {
            let (from, to) = (point(term, from), self.point(term));
            // A block goes from its left column to its right one, in any direction.
            let forward = if kind == SelectionType::Block { from.column <= to.column } else { from <= to };
            let sides = if forward { (Side::Left, Side::Right) } else { (Side::Right, Side::Left) };
            let mut selection = Selection::new(kind, from, sides.0);
            selection.update(to, sides.1);
            selection
        });
    }

    /// What is selected, or the line if nothing is.
    pub fn text<T: EventListener>(&self, term: &Term<T>) -> String {
        if self.from.is_some() {
            return term.selection_to_string().unwrap_or_default();
        }
        let (mut first, mut last) = (self.point(term).line, self.point(term).line);
        let end = Column(term.columns() - 1);
        let wraps = |line: Line| term.grid()[line][end].flags.contains(Flags::WRAPLINE);
        while first > term.topmost_line() && wraps(first - 1) {
            first -= 1;
        }
        while last < term.bottommost_line() && wraps(last) {
            last += 1;
        }
        term.bounds_to_string(Point::new(first, Column(0)), Point::new(last, end)).trim_end().to_owned()
    }
}

/// The scrollback can have been cleared in the meantime.
fn point<T>(term: &Term<T>, (line, column): Place) -> Point {
    let line = (line - term.history_size() as i32).clamp(term.topmost_line().0, term.bottommost_line().0);
    Point::new(Line(line), Column(column.min(term.columns() - 1)))
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    use super::*;
    use crate::session::GridSize;

    fn printed(text: &str) -> Term<VoidListener> {
        let mut term = Term::new(Config::default(), &GridSize { columns: 12, lines: 4 }, VoidListener);
        Processor::<StdSyncHandler>::new().advance(&mut term, text.as_bytes());
        term
    }

    fn press(select: &mut Select, term: &mut Term<VoidListener>, keys: &str) {
        for key in keys.chars() {
            let (c, mods) = match key {
                '\x16' => ("v".into(), ModifiersState::CONTROL),
                c => (c.to_string(), ModifiersState::empty()),
            };
            match step(&Key::Character(c.as_str().into()), mods, 4).unwrap() {
                Step::Start(kind) => select.start(kind),
                step => select.go(term, &step),
            }
            select.mark(term);
        }
    }

    #[test]
    fn keys_select_what_vi_would() {
        for (keys, want) in [
            ("gwve", "two"),
            ("gvjj", "one two\nthree\nf"),
            ("gjV", "three\n"),
            ("g$hhvb", "one"),
            ("gl\x16jl", "ne\nhr"),
            ("gvlv", "one two"),
            ("Gkkk", "three"),
        ] {
            let mut term = printed("one two\r\nthree\r\nfour five\r\nsix\r\nseven\r\nend");
            let mut select = Select { session: 0, at: (0, 0), from: None, search: None };
            press(&mut select, &mut term, keys);
            assert_eq!(select.text(&term), want, "{keys:?}");
        }
    }

    #[test]
    fn new_output_does_not_move_the_start() {
        let mut term = printed("one\r\ntwo\r\nthree");
        let mut select = Select { session: 0, at: (0, 0), from: None, search: None };
        press(&mut select, &mut term, "gv$");
        Processor::<StdSyncHandler>::new().advance(&mut term, b"\r\n4\r\n5\r\n6\r\n7");
        press(&mut select, &mut term, "j");
        assert!(select.text(&term).starts_with("one\ntwo"), "{:?}", select.text(&term));
    }
}
