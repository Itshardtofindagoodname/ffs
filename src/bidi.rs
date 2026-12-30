//! Arabic, Hebrew and other text that is read from right to left. Programs print it in the order it is spoken, here
//! it gets its place on the line, and Arabic letters the form they have next to each other.

use std::ops::Range;

use alacritty_terminal::grid::Row;
use alacritty_terminal::index::Column;
use alacritty_terminal::term::cell::{Cell, Flags};
use unicode_bidi::{BidiClass, BidiInfo, Level, bidi_class};

const SPACERS: Flags = Flags::WIDE_CHAR_SPACER.union(Flags::LEADING_WIDE_CHAR_SPACER);

/// Where the cells of a line are shown.
pub struct Order {
    from: usize,
    /// The place of every column, and whether it is read from the right.
    places: Vec<(usize, bool)>,
}

impl Order {
    /// None if the line is read from left to right, as almost all are.
    pub fn of(line: &Row<Cell>, columns: Range<usize>) -> Option<Self> {
        let turned = |c: char| c >= '\u{590}' && matches!(bidi_class(c), BidiClass::R | BidiClass::AL);
        if !columns.clone().any(|c| turned(line[Column(c)].c)) {
            return None;
        }
        // A wide letter stays in one piece.
        let starts: Vec<usize> = columns.clone().filter(|&c| !line[Column(c)].flags.intersects(SPACERS)).collect();
        // Nothing in a cell may end the paragraph.
        let text = |&c: &usize| Some(line[Column(c)].c).filter(|c| !c.is_control()).unwrap_or(' ');
        let text: String = starts.iter().map(text).collect();
        // The line itself goes from left to right, so the prompt stays where it is.
        let info = BidiInfo::new(&text, Some(Level::ltr()));
        let paragraph = info.paragraphs.first()?;
        let levels = info.reordered_levels_per_char(paragraph, paragraph.range.clone());
        let mut places = vec![(0, false); columns.len()];
        let mut at = columns.start;
        for i in BidiInfo::reorder_visual(&levels) {
            let start = *starts.get(i)?;
            let end = starts.get(i + 1).copied().unwrap_or(columns.end);
            for column in start..end {
                places[column - columns.start] = (at, levels[i].is_rtl());
                at += 1;
            }
        }
        Some(Self { from: columns.start, places })
    }

    /// Where this column is shown.
    pub fn place(&self, column: usize) -> usize {
        column.checked_sub(self.from).and_then(|i| self.places.get(i)).map_or(column, |p| p.0)
    }

    /// The column that is shown there.
    pub fn column(&self, place: usize) -> usize {
        self.places.iter().position(|p| p.0 == place).map_or(place, |i| i + self.from)
    }

    fn turned(&self, column: usize) -> bool {
        column.checked_sub(self.from).and_then(|i| self.places.get(i)).is_some_and(|p| p.1)
    }

    /// The letter to draw for the one in this column.
    pub fn letter(&self, line: &Row<Cell>, column: usize) -> char {
        let c = line[Column(column)].c;
        if !self.turned(column) {
            return c;
        }
        let at = |column: Option<usize>| {
            column.filter(|c| (self.from..self.from + self.places.len()).contains(c)).map_or(' ', |c| line[Column(c)].c)
        };
        joined(at(column.checked_sub(1)), c, at(Some(column + 1))).unwrap_or(mirrored(c))
    }
}

fn mirrored(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        c => c,
    }
}

/// Where the forms of an Arabic letter start: alone, at the end, at the start and in the middle of a word. Half of
/// them do not join the letter after them and have only the first two.
fn forms(c: char) -> Option<(u32, bool)> {
    Some(match c {
        'ء' => (0xFE80, false),
        'آ' => (0xFE81, false),
        'أ' => (0xFE83, false),
        'ؤ' => (0xFE85, false),
        'إ' => (0xFE87, false),
        'ئ' => (0xFE89, true),
        'ا' => (0xFE8D, false),
        'ب' => (0xFE8F, true),
        'ة' => (0xFE93, false),
        'ت'..='خ' => (0xFE95 + (c as u32 - 'ت' as u32) * 4, true),
        'د'..='ز' => (0xFEA9 + (c as u32 - 'د' as u32) * 2, false),
        'س'..='غ' => (0xFEB1 + (c as u32 - 'س' as u32) * 4, true),
        'ف'..='ه' => (0xFED1 + (c as u32 - 'ف' as u32) * 4, true),
        'و' => (0xFEED, false),
        'ى' => (0xFEEF, false),
        'ي' => (0xFEF1, true),
        // Persian and Urdu.
        'پ' => (0xFB56, true),
        'چ' => (0xFB7A, true),
        'ژ' => (0xFB8A, false),
        'ک' => (0xFB8E, true),
        'گ' => (0xFB92, true),
        'ی' => (0xFBFC, true),
        _ => return None,
    })
}

/// shortcut: a lam and an alef stay two letters, their joined form would leave a cell empty.
fn joined(before: char, c: char, after: char) -> Option<char> {
    // The line that makes words longer joins on both sides.
    let line = 'ـ';
    let (first, on) = forms(c)?;
    let left = on && (after == line || forms(after).is_some_and(|_| after != 'ء'));
    let right = c != 'ء' && (before == line || forms(before).is_some_and(|f| f.1));
    char::from_u32(first + right as u32 + 2 * left as u32)
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::index::Line;
    use alacritty_terminal::term::{Config, Term};
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    use super::*;
    use crate::session::GridSize;

    /// What the eye sees.
    fn shown(text: &str) -> Option<String> {
        let cols = 24;
        let mut term = Term::new(Config::default(), &GridSize { cols, lines: 2 }, VoidListener);
        Processor::<StdSyncHandler>::new().advance(&mut term, text.as_bytes());
        let line = &term.grid()[Line(0)];
        let order = Order::of(line, 0..cols)?;
        for column in 0..cols {
            assert_eq!(order.column(order.place(column)), column);
        }
        let letters = (0..cols).map(|place| order.column(place));
        let letters = letters.filter(|&c| !line[Column(c)].flags.intersects(SPACERS)).map(|c| order.letter(line, c));
        Some(letters.collect::<String>().trim_end().to_owned())
    }

    #[test]
    fn hebrew_goes_to_the_left() {
        assert_eq!(shown("ls -la"), None);
        assert_eq!(shown("> שלום").unwrap(), "> םולש");
        assert_eq!(shown("a אבג b").unwrap(), "a גבא b");
        assert_eq!(shown("אב 12 גד").unwrap(), "דג 12 בא", "numbers are read from the left");
        assert_eq!(shown("א(ב)").unwrap(), "(ב)א", "brackets still open to the text inside");
        assert_eq!(shown("א😀ב").unwrap(), "ב😀א");
    }

    #[test]
    fn arabic_letters_join() {
        let forms = |text: &str| {
            let mut letters: Vec<u32> = shown(text).unwrap().chars().map(|c| c as u32).collect();
            letters.reverse();
            letters
        };
        // Start, middle, end.
        assert_eq!(forms("بيت"), [0xFE91, 0xFEF4, 0xFE96]);
        // Alef and dal do not join what comes after.
        assert_eq!(forms("باب"), [0xFE91, 0xFE8E, 0xFE8F]);
        assert_eq!(forms("سلام"), [0xFEB3, 0xFEE0, 0xFE8E, 0xFEE1]);
        assert_eq!(forms("هود"), [0xFEEB, 0xFEEE, 0xFEA9]);
    }
}
