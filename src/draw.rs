use std::ops::Range;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};

use crate::bidi::Order;
use crate::blocks::{self, Blocks, Row};
use crate::cursor::{self, Cursor, Moves, Place, Shape};
use crate::font::{PLAIN, UiFont, Variant};
use crate::fx::{Effects, Light, Screen, Shown};
use crate::gpu::{Frame, Rect, wide};
use crate::motion::Id;
use crate::pictures::{self, Part, Pictures};
use crate::prompt::{self, Ink, Piece};
use crate::theme::{Rgb, Theme, Ui, mix};
use crate::ui;

pub fn table_color(i: usize, changed: &Colors, theme: &Theme) -> Rgb {
    const BG: usize = NamedColor::Background as usize;
    const CURSOR: usize = NamedColor::Cursor as usize;
    const DIM: usize = NamedColor::DimBlack as usize;
    const DIM_END: usize = NamedColor::DimWhite as usize;
    if let Some(c) = changed[i] {
        return [c.r, c.g, c.b];
    }
    match i {
        0..=255 => theme.indexed(i as u8),
        BG => theme.bg,
        CURSOR => theme.accent,
        DIM..=DIM_END => dim(table_color(i - DIM, changed, theme)),
        _ => theme.fg,
    }
}

fn color(c: Color, changed: &Colors, theme: &Theme) -> Rgb {
    match c {
        Color::Spec(c) => [c.r, c.g, c.b],
        Color::Indexed(i) => table_color(i as usize, changed, theme),
        Color::Named(n) => table_color(n as usize, changed, theme),
    }
}

fn dim(c: Rgb) -> Rgb {
    c.map(|v| (v as u16 * 2 / 3) as u8)
}

/// How round the input box is.
const FIELD: f32 = 9.0;

pub struct Pane<'a, T> {
    pub index: usize,
    pub term: &'a Term<T>,
    pub blocks: &'a Blocks,
    pub rows: &'a [Row],
    pub area: Rect,
    pub at: (f32, f32),
    /// The output and the input, if they are apart.
    pub boxes: Option<[Rect; 2]>,
    /// Lines of the input above and below those that are shown.
    pub hidden: (usize, usize),
    /// The input has only a line above it.
    pub flush: bool,
    /// What stands before the input, and on the lines above it.
    pub prompt: Option<&'a [prompt::Line]>,
    pub active: bool,
    pub focused: bool,
    /// How strong the cursor is, from its blinking.
    pub cursor_alpha: f32,
    pub cursor: &'a Cursor,
    pub moves: &'a Place,
    /// The moves before, if something plays around the cursor. With how fast.
    pub steps: Option<(&'a Moves, f32)>,
    pub preedit: &'a str,
    pub fx: &'a Effects,
    pub scale: f32,
}

impl<T> Pane<'_, T> {
    /// Where the columns of a row are, if some of them are read from right to left.
    fn order(&self, row: &Row) -> Option<Order> {
        Order::of(&self.term.grid()[row.line], row.skip..self.term.columns().min(row.end))
    }

    /// The top left corner of a cell, if its line is on screen.
    fn place(&self, line: i32, column: f32, cell: crate::font::Cell) -> Option<(f32, f32)> {
        let here = |r: &&Row| r.line.0 == line && r.skip as f32 <= column && column < r.end as f32;
        let row = self.rows.iter().find(here)?;
        let column = self.order(row).map_or(column, |order| order.place(column as usize) as f32 + column.fract());
        Some((self.at.0 + (column + row.shift as f32) * cell.w, self.at.1 + row.y))
    }
}

/// What the input box says when there is nothing in it.
pub enum Hint {
    None,
    Muted(String),
    Running(String),
}

pub fn boxes<T>(frame: &mut Frame, pane: &Pane<T>, hint: &Hint, theme: &Theme, ui: &Ui) {
    let Some([output, input]) = pane.boxes else { return };
    let (s, cell) = (pane.scale, frame.cell);
    // As far from the edge as the text in a box that is as wide as the pane.
    let edge = if pane.flush { 0.0 } else { (ui::BOX_EDGE * s).round() };
    let left = input[0] + pane.at.0 - output[0] - edge;
    let on = frame.motion.to(Id::Part("field", pane.index), (pane.active && pane.focused) as u8 as f32, 0.2);
    let (line, color) = (s.round().max(1.0), mix(ui.line, theme.accent, 0.3 * on));
    if pane.flush {
        frame.pad([input[0], input[1], input[2], line], 0.0, 0.0, color, 1.0);
    } else {
        frame.outline(input, FIELD * s, line, color);
    }
    let above = pane.prompt.map_or(0, |lines| lines.len() - 1) as f32 * cell.h;
    let y = input[1] + (ui::BOX_INSIDE * s).round() + above;
    let mid = y + cell.h / 2.0;
    if let Hint::Running(_) = hint {
        frame.fill([left, mid - 4.0 * s, 8.0 * s, 8.0 * s], 4.0 * s, theme.accent);
    } else if let Some(lines) = pane.prompt {
        // Nothing is typed while there is a hint, and the scrolled input starts somewhere else.
        if matches!(hint, Hint::None) && pane.hidden.0 == 0 {
            let columns = ((input[0] + input[2] - left - (left - input[0])) / cell.w) as usize;
            self::prompt(frame, lines, (left, y - above), columns, theme);
        }
    } else if pane.hidden.0 == 0 {
        let color = mix(ui.muted, theme.accent, on);
        frame.char('>', left, y, color, Variant { bold: true, italic: false }, 1);
    }
    if let Hint::Muted(text) | Hint::Running(text) = hint {
        let x = left + 2.0 * cell.w;
        let room = input[0] + input[2] - x - ui::BOX_INSIDE * s;
        frame.label(text, (x, mid), UiFont::Medium, 13.0 * s, ui.muted, room);
    }
    let (above, below) = pane.hidden;
    if above + below > 0 {
        let shown = pane.rows.iter().filter(|row| !row.joined && pane.at.1 + row.y >= input[1]).count();
        let all = (above + shown + below) as f32;
        let track = input[3] - 12.0 * s;
        let (x, top) = (input[0] + input[2] - 8.0 * s, input[1] + 6.0 * s + track * above as f32 / all);
        frame.veil([x, top, 4.0 * s, track * shown as f32 / all], 2.0 * s, theme.fg, 0.3);
    }
}

/// Draws the lines of a prompt with their top left corner here. Returns the column where the last one ends.
pub fn prompt(frame: &mut Frame, lines: &[prompt::Line], (x, y): (f32, f32), columns: usize, theme: &Theme) -> usize {
    let cell = frame.cell;
    let mut write = |pieces: &[Piece], mut column: usize, y: f32| {
        for piece in pieces {
            let ink = |ink: Option<Ink>| match ink? {
                Ink::Rgb(color) => Some(color),
                Ink::Indexed(i) => Some(theme.indexed(i)),
                // shortcut: a picture behind the terminal is not seen there, only its color.
                Ink::Behind => Some(theme.bg),
            };
            let bg = ink(piece.bg);
            let fg = ink(piece.fg).unwrap_or(bg.map_or(theme.fg, |bg| theme.text_on(bg)));
            let variant = Variant { bold: piece.bold, italic: piece.italic };
            for c in piece.text.chars() {
                let (at, span) = (x + column as f32 * cell.w, wide(c));
                if let Some(bg) = bg {
                    frame.fill([at, y, cell.w * span as f32, cell.h], 0.0, bg);
                }
                frame.char(c, at, y, fg, variant, span);
                column += span as usize;
            }
        }
        column
    };
    let mut end = 0;
    for (i, line) in lines.iter().enumerate() {
        let y = y + i as f32 * cell.h;
        end = write(&line.left, 0, y);
        let start = columns.saturating_sub(prompt::width(&line.right));
        // The input goes where the right side of the last line is.
        if i + 1 < lines.len() && !line.right.is_empty() && end < start {
            let unit = prompt::width(&line.filler);
            let mut at = end;
            while unit > 0 && at + unit <= start {
                at = write(&line.filler, at, y);
            }
            write(&line.right, start, y);
        }
    }
    end
}

/// The end of what is on this screen, much smaller. `frame` has the small letters already.
pub fn small<T: EventListener>(frame: &mut Frame, term: &Term<T>, theme: &Theme, [x, y, w, h]: Rect) {
    let content = term.renderable_content();
    let (grid, cell) = (term.grid(), frame.cell);
    let default_bg = table_color(NamedColor::Background as usize, content.colors, theme);
    let top = -(grid.display_offset() as i32);
    let blank = |line: &i32| pictures::blank(&grid[Line(*line)]);
    let all = top..top + term.screen_lines() as i32;
    let last = all.rev().find(|line| !blank(line)).unwrap_or(top);
    let first = (last + 1 - (h / cell.h) as i32).max(top);
    let columns = term.columns().min((w / cell.w).ceil() as usize);
    for line in first..=last {
        let y = y + (line - first) as f32 * cell.h;
        for column in 0..columns {
            let item = &grid[Line(line)][Column(column)];
            let (fg, bg, variant) = look(item, content.colors, default_bg, theme);
            let at = x + column as f32 * cell.w;
            if bg != default_bg {
                frame.fill([at, y, cell.w, cell.h], 0.0, bg);
            }
            let spacer = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER | Flags::HIDDEN;
            if item.c != ' ' && !item.flags.intersects(spacer) {
                frame.char(item.c, at, y, fg, variant, if item.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 });
            }
        }
    }
}

pub fn terminal<T: EventListener>(frame: &mut Frame, pane: &Pane<T>, theme: &Theme, ui: &Ui) {
    let Pane { term, rows, area, at, .. } = *pane;
    let content = term.renderable_content();
    let (colors, cell, grid) = (content.colors, frame.cell, term.grid());
    let default_bg = table_color(NamedColor::Background as usize, colors, theme);
    let own_bg = default_bg == theme.bg;
    let panel = if own_bg && !pane.active { ui.back } else { default_bg };
    ui::lay_sheet(frame, area, panel, pane.active, theme, ui, pane.scale);
    if let Some([_, input]) = pane.boxes.filter(|_| !pane.flush) {
        let (s, [x, y, w, h]) = (pane.scale, input);
        if frame.solid() {
            let color = if pane.active { ui.field } else { panel };
            frame.pad([x, y + 2.0 * s, w, h], FIELD * s, 5.0 * s, [0; 3], if pane.active { 0.1 } else { 0.0 });
            frame.pad(input, FIELD * s, 0.0, color, 1.0);
        } else {
            frame.pad(input, FIELD * s, 0.0, ui.field, 0.45);
        }
    }
    let cursor = content.cursor;
    let shape = pane.cursor.shown(cursor.shape).map(|shape| if pane.focused { shape } else { Shape::Outline });
    // Text on the cursor changes its color only while the cursor is really there.
    let covers = matches!(shape, Some(Shape::Block | Shape::Rounded)) && pane.moves.there && pane.cursor_alpha > 0.5;
    let mut cursor_span = 1;
    let history = term.history_size();
    let mut moving = pane.fx.letters(history);

    for row in rows {
        let y = at.1 + row.y;
        let end = term.columns().min(row.end);
        // Signs that the font joins, from this column to that one.
        let (mut joined, mut first, mut last) = (None, 0, 0);
        let order = pane.order(row);
        for column in row.skip..end {
            let item = &grid[row.line][Column(column)];
            if frame.fonts.ligatures && order.is_none() && column >= last && item.c.is_ascii_punctuation() {
                let here = &grid[row.line];
                let alike = |c: &usize| {
                    let next = &here[Column(*c)];
                    let at_cursor = pane.focused && Point::new(row.line, Column(*c)) == cursor.point;
                    next.c.is_ascii_punctuation()
                        && (next.fg, next.flags & !Flags::WRAPLINE) == (item.fg, item.flags & !Flags::WRAPLINE)
                        && !at_cursor
                        && !moving.contains_key(&(row.line.0, *c))
                };
                let text: String = (column..end).take_while(alike).map(|c| here[Column(c)].c).collect();
                (first, last) = (column, column + text.len().max(1));
                joined = if text.len() > 1 {
                    frame.fonts.join(&text, look(item, colors, default_bg, theme).2)
                } else {
                    None
                };
            }
            let point = Point::new(row.line, Column(column));
            let flags = item.flags;
            let place = order.as_ref().map_or(column, |order| order.place(column));
            let x = at.0 + (place as i32 + row.shift) as f32 * cell.w;
            let letter = order.as_ref().map_or(item.c, |order| order.letter(&grid[row.line], column));
            let span = if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
            let (mut fg, mut bg, variant) = look(item, colors, default_bg, theme);
            if content.selection.is_some_and(|s| s.contains(point)) {
                bg = theme.selection;
            }
            if bg != default_bg {
                frame.background([x, y, cell.w, cell.h], bg);
            }
            if point == cursor.point {
                cursor_span = span;
                if covers {
                    fg = default_bg;
                }
            }
            if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER | Flags::HIDDEN) {
                continue;
            }

            match moving.remove(&(row.line.0, column)) {
                Some((was, motion, true))
                    if item.c == ' ' || item.c == was.c || flags.intersects(Flags::DIM | Flags::ITALIC) =>
                {
                    frame.moved(was, (x, y), &motion, ui.alert, pane.scale)
                }
                Some((was, motion, false)) if was.c == item.c => {
                    frame.moved(Shown { c: letter, color: fg, ..was }, (x, y), &motion, theme.accent, pane.scale);
                }
                _ => match joined.as_ref().filter(|_| column < last).and_then(|glyphs| glyphs[column - first]) {
                    Some(glyph) => frame.joined(glyph, x, y, fg, variant),
                    None => frame.char(letter, x, y, fg, variant, span),
                },
            }
            for &mark in item.zerowidth().unwrap_or_default() {
                // Joiners and variation selectors have no glyph.
                if !matches!(mark, '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}') {
                    frame.mark(mark, x, y, fg, variant, span);
                }
            }
            if flags.intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT) {
                let under = item.underline_color().map_or(fg, |c| color(c, colors, theme));
                decorate(frame, flags, (x, y), cell.w * span as f32, fg, under);
            }
        }
    }

    lights(frame, pane, history, theme);
    block_marks(frame, pane, theme, ui);

    let Some((mut x, y)) = pane.place(cursor.point.line.0, cursor.point.column.0 as f32, cell) else { return };
    let (h, t) = (cell.h, cell.stroke);
    let still = x;

    for c in pane.preedit.chars() {
        let span = wide(c);
        let w = cell.w * span as f32;
        frame.fill([x, y, w, h], 0.0, theme.selection);
        frame.char(c, x, y, theme.fg, PLAIN, span);
        frame.fill([x, y + h - t, w, t], 0.0, theme.accent);
        x += w;
    }
    if !pane.preedit.is_empty() {
        return;
    }

    let (top, tall) = ((y + cell.baseline - cell.glyph_h).round(), (cell.glyph_h * 1.25).round());
    let w = cell.w * cursor_span as f32;
    let tint = table_color(NamedColor::Cursor as usize, colors, theme);
    let Some(shape) = shape else { return };
    let (x, y, extra) = if pane.active { (pane.moves.x, pane.moves.y, pane.moves.extra) } else { (still, y, 0.0) };
    let top = top - pane.place(cursor.point.line.0, 0.0, cell).map_or(y, |p| p.1) + y;
    let alpha = if pane.focused { pane.cursor_alpha } else { 1.0 };
    if let Some((steps, speed)) = pane.steps.filter(|_| pane.focused) {
        let size = (cell.w, tall, (cell.baseline - cell.glyph_h).round());
        cursor::animate(frame, pane.cursor, steps, size, speed, theme, pane.scale);
    }
    cursor::draw(frame, pane.cursor, shape, [x, top, w + extra, tall], tint, alpha, pane.scale);
}

/// What programs have shown with sixel, or the protocols of kitty and iTerm2.
pub fn pictures<T>(frame: &mut Frame, pane: &Pane<T>, all: &mut Pictures) {
    let (cell, grid) = (frame.cell, pane.term.grid());
    // Rectangles of cells that show the same picture, with the top left corner of all of it.
    let mut seen: Vec<(Part, Rect, (f32, f32))> = Vec::new();
    for row in pane.rows {
        let y = pane.at.1 + row.y;
        for column in row.skip..pane.term.columns().min(row.end) {
            let Some(part) = pictures::part(&grid[row.line][Column(column)]) else { continue };
            let left = |column: usize| pane.at.0 + (column as i32 + row.shift) as f32 * cell.w;
            let (x, corner) = (left(column), (left(part.from.min(column)), y - part.row as f32 * cell.h));
            match seen.last_mut() {
                Some((last, rect, from))
                    if last.id == part.id && *from == corner && rect[1] == y && rect[0] + rect[2] == x =>
                {
                    rect[2] += cell.w;
                }
                _ => seen.push((part, [x, y, cell.w, cell.h], corner)),
            }
        }
    }
    let mut whole: Vec<(Part, Rect, (f32, f32))> = Vec::new();
    for (part, rect, corner) in seen {
        let joins = |(last, area, from): &&mut (Part, Rect, (f32, f32))| {
            last.id == part.id
                && *from == corner
                && area[0] == rect[0]
                && area[2] == rect[2]
                && area[1] + area[3] == rect[1]
        };
        match whole.last_mut().filter(joins) {
            Some((_, area, _)) => area[3] += rect[3],
            None => whole.push((part, rect, corner)),
        }
    }
    for (part, area, (x, y)) in whole {
        let Some(picture) = all.get(part.id) else { continue };
        let (w, h) = picture.size();
        let scale = (part.size.0 as f32 * cell.w / w).min(part.size.1 as f32 * cell.h / h);
        let before = frame.clip.replace(area);
        picture.draw(frame, [x, y, (w * scale).round().max(1.0), (h * scale).round().max(1.0)], 0.0);
        frame.clip = before;
    }
}

/// Marks what a search has found, and the link under the mouse.
pub fn highlights<T>(
    frame: &mut Frame,
    pane: &Pane<T>,
    found: &[(i32, Range<usize>, bool)],
    link: &[(i32, Range<usize>)],
    theme: &Theme,
) {
    let cell = frame.cell;
    // A line can be in more than one piece.
    let place = |line: i32, range: &Range<usize>| -> Vec<Rect> {
        let part = |row: &Row| {
            let (start, end) = (range.start.max(row.skip), range.end.min(row.end));
            let rect = |start: usize, count: usize| {
                let x = pane.at.0 + (start as i32 + row.shift) as f32 * cell.w;
                [x, pane.at.1 + row.y, count as f32 * cell.w, cell.h]
            };
            match pane.order(row) {
                Some(order) => (start..end).map(|column| rect(order.place(column), 1)).collect(),
                None => (start < end).then(|| rect(start, end - start)).into_iter().collect::<Vec<_>>(),
            }
        };
        pane.rows.iter().filter(|r| r.line.0 == line).flat_map(part).collect()
    };
    for (line, range, current) in found {
        for rect in place(*line, range) {
            let strength = if *current { 0.55 } else { 0.28 };
            frame.background(rect, crate::theme::mix(theme.bg, theme.ansi[3], strength));
        }
    }
    for (line, range) in link {
        for [x, y, w, _] in place(*line, range) {
            let top = (y + cell.baseline + 2.0 * cell.stroke).min(y + cell.h - cell.stroke);
            frame.fill([x, top, w, cell.stroke], 0.0, theme.accent);
        }
    }
}

pub fn suggestion<T: EventListener>(
    frame: &mut Frame,
    pane: &Pane<T>,
    text: &str,
    room: usize,
    key: Option<f32>,
    theme: &Theme,
) {
    let cursor = pane.term.renderable_content().cursor;
    let cell = frame.cell;
    let Some((x, y)) = pane.place(cursor.point.line.0, cursor.point.column.0 as f32, cell) else { return };
    let grey = crate::theme::mix(theme.bg, theme.fg, 0.5);
    let shape = pane.cursor.shown(cursor.shape);
    let solid = pane.focused
        && pane.moves.there
        && pane.cursor_alpha > 0.5
        && matches!(shape, Some(Shape::Block | Shape::Rounded));
    let mut at = 0;
    for (i, c) in text.chars().enumerate() {
        let span = wide(c) as usize;
        if at + span >= room {
            break;
        }
        let color = if i == 0 && solid { theme.bg } else { grey };
        frame.char(c, x + at as f32 * cell.w, y, color, PLAIN, span as u32);
        at += span;
    }
    if let Some(strength) = key.filter(|_| at + 5 < room) {
        let (s, ui) = (pane.scale, theme.ui());
        let rect = [x + (at as f32 + 1.0) * cell.w, y + cell.h / 2.0 - 9.0 * s, 26.0 * s, 18.0 * s];
        frame.fill(rect, 5.0 * s, crate::theme::mix(ui.raised, theme.accent, strength));
        let color = crate::theme::mix(ui.muted, ui.on_accent, strength);
        frame.label("→", (rect[0] + 7.0 * s, y + cell.h / 2.0), UiFont::Medium, 12.0 * s, color, f32::MAX);
    }
}

fn look(item: &Cell, colors: &Colors, default_bg: Rgb, theme: &Theme) -> (Rgb, Rgb, Variant) {
    let flags = item.flags;
    let mut variant = Variant { bold: flags.contains(Flags::BOLD), italic: flags.contains(Flags::ITALIC) };
    let mut fg = color(item.fg, colors, theme);
    let mut bg = color(item.bg, colors, theme);
    if item.extra.is_some() && item.fg == Color::Named(NamedColor::Foreground) && blocks::is_prompt(item) {
        fg = theme.accent;
        variant.bold = true;
    } else if item.fg == Color::Named(NamedColor::Foreground) && bg != default_bg {
        fg = theme.text_on(bg);
    }
    if flags.contains(Flags::DIM) {
        fg = dim(fg);
    }
    if flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    (fg, bg, variant)
}

pub fn screen<T: EventListener>(term: &Term<T>, theme: &Theme, at_prompt: bool) -> Screen {
    let content = term.renderable_content();
    let (grid, columns) = (term.grid(), term.columns());
    let default_bg = table_color(NamedColor::Background as usize, content.colors, theme);
    let mut cells = Vec::with_capacity(columns * term.screen_lines());
    let mut prompt = None;
    for line in 0..term.screen_lines() {
        for column in 0..columns {
            let item = &grid[Line(line as i32)][Column(column)];
            if at_prompt && item.extra.is_some() && blocks::is_prompt(item) {
                prompt = Some(cells.len());
            }
            let hidden = item.flags.contains(Flags::HIDDEN);
            let spacer = item.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER);
            let (color, _, variant) = look(item, content.colors, default_bg, theme);
            let c = if spacer {
                '\0'
            } else if hidden {
                ' '
            } else {
                item.c
            };
            cells.push(Shown { c, color, variant, span: if item.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 } });
        }
    }
    let at = grid.cursor.point;
    let cursor = at.line.0 as usize * columns + at.column.0;
    Screen {
        cells,
        columns,
        history: term.history_size(),
        alternate: term.mode().contains(TermMode::ALT_SCREEN),
        cursor,
        cursor_visible: content.cursor.shape != CursorShape::Hidden,
        input: prompt.map(|p| p + 1).filter(|&p| p <= cursor),
    }
}

fn lights<T>(frame: &mut Frame, pane: &Pane<T>, history: usize, theme: &Theme) {
    let (cell, s) = (frame.cell, pane.scale);
    for light in pane.fx.lights(history) {
        match light {
            Light::Spot { x, y, radius, hot, alpha } => {
                let Some((x, top)) = pane.place(y.floor() as i32, x, cell) else { continue };
                let color = if hot { theme.ansi[1] } else { theme.accent };
                frame.glow(x, top + y.rem_euclid(1.0) * cell.h, radius * s, color, alpha);
            }
            Light::Cell { line, column, alpha } => {
                let Some((x, y)) = pane.place(line, column as f32, cell) else { continue };
                frame.shine([x, y, cell.w, cell.h], theme.accent, alpha);
            }
        }
    }
}

fn block_marks<T: EventListener>(frame: &mut Frame, pane: &Pane<T>, theme: &Theme, ui: &Ui) {
    let Pane { term, blocks, rows, at, scale: s, .. } = *pane;
    let cell = frame.cell;
    let cursor_line = term.grid().cursor.point.line;
    let mut i = 0;
    while i < rows.len() {
        let id = rows[i].block;
        let len = rows[i..].iter().take_while(|r| r.block == id).count();
        let block = id.and_then(|id| blocks.get(id));
        if let Some(block) = block.filter(|b| b.running() || b.took.is_some()) {
            let color = match () {
                _ if block.failed() => ui.alert,
                _ if block.running() => theme.accent,
                _ => ui.line,
            };
            let used = rows[i..i + len].iter().take_while(|r| !block.running() || r.line <= cursor_line).count();
            let (y, h) = (at.1 + rows[i].y, used as f32 * cell.h);
            let left = at.0 - (13.0 * s).round();
            if pane.boxes.is_some() && i > 0 && rows[i].head {
                let right = at.0 + term.columns() as f32 * cell.w;
                frame.veil([left, y, right - left, 1.0], 0.0, theme.fg, 0.07);
            }
            frame.fill([left, y + 5.0 * s, (3.0 * s).round(), h - 10.0 * s], 1.5 * s, color);

            let head = &rows[i];
            if head.head && block.took.is_some() {
                let mut parts = Vec::new();
                if head.hidden > 0 {
                    parts.push(format!("{} {} hidden", head.hidden, if head.hidden == 1 { "line" } else { "lines" }));
                }
                if let Some(code) = block.exit.filter(|&code| code != 0) {
                    parts.push(format!("exit {code}"));
                }
                parts.extend(block.took.map(blocks::time));
                let px = 12.0 * s;
                let line = &term.grid()[head.line];
                let fits = |text: &String| {
                    let cells = (frame.label_width(text, UiFont::Medium, px) / cell.w).ceil() as usize + 1;
                    let first = term.columns().saturating_sub(cells);
                    let cell = |c: usize| (c as i32 - head.shift) as usize;
                    first > 0
                        && (first..term.columns()).all(|c| cell(c) >= term.columns() || line[Column(cell(c))].c == ' ')
                };
                if let Some(text) = [parts.join(" · "), parts.swap_remove(0)].into_iter().find(fits) {
                    let w = frame.label_width(&text, UiFont::Medium, px);
                    let right = at.0 + term.columns() as f32 * cell.w;
                    let color = if block.failed() { ui.alert } else { theme.dim };
                    let y = at.1 + head.y + cell.h / 2.0;
                    frame.label(&text, (right - w, y), UiFont::Medium, px, color, f32::MAX);
                }
            }
        }
        i += len;
    }
}

fn decorate(frame: &mut Frame, flags: Flags, (x, y): (f32, f32), w: f32, fg: Rgb, under: Rgb) {
    let (t, h) = (frame.cell.stroke, frame.cell.h);
    let top = (y + frame.cell.baseline + 2.0 * t).min(y + h - t);
    if flags.contains(Flags::STRIKEOUT) {
        frame.fill([x, y + frame.cell.baseline - (frame.cell.glyph_h * 0.35).round(), w, t], 0.0, fg);
    }
    if flags.contains(Flags::DOUBLE_UNDERLINE) {
        frame.fill([x, top - 2.0 * t, w, t], 0.0, under);
        frame.fill([x, top, w, t], 0.0, under);
    } else if flags.contains(Flags::UNDERCURL) {
        let step = (w / 4.0).ceil();
        for i in 0..4 {
            let x0 = x + i as f32 * step;
            let up = if i % 2 == 0 { 0.0 } else { t };
            frame.fill([x0, top - up, step.min(x + w - x0).max(0.0), t], 0.0, under);
        }
    } else if flags.intersects(Flags::DOTTED_UNDERLINE | Flags::DASHED_UNDERLINE) {
        let dash = if flags.contains(Flags::DOTTED_UNDERLINE) { t } else { (w / 3.0).floor().max(t) };
        let mut x0 = x;
        while x0 < x + w {
            frame.fill([x0, top, dash.min(x + w - x0), t], 0.0, under);
            x0 += 2.0 * dash;
        }
    } else if flags.contains(Flags::UNDERLINE) {
        frame.fill([x, top, w, t], 0.0, under);
    }
}
