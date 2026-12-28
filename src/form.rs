//! The small dialogs of git: a commit, a branch, a pull request, and questions before something is lost.

use std::path::PathBuf;

use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::font::UiFont::{self, Medium, Mono, SemiBold};
use crate::fx::ease_out;
use crate::git::{Change, Do, Draft, Status};
use crate::gpu::{Frame, Rect};
use crate::motion::Id;
use crate::theme::{Theme, Ui, mix};
use crate::ui::{self, Action, icon};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Field(usize),
    File(usize),
    AllFiles,
    Amend,
    Button(usize),
    Close,
}

struct Field {
    label: &'static str,
    hint: String,
    text: String,
    /// Where the cursor is, in bytes.
    at: usize,
    /// Lines that are shown. With more than one, Enter starts a new one.
    lines: usize,
}

impl Field {
    fn new(label: &'static str, hint: &str, text: &str) -> Self {
        Self { label, hint: hint.into(), text: text.into(), at: text.len(), lines: 1 }
    }

    fn insert(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let long = self.lines > 1;
        let text: String = match long {
            true => text.chars().filter(|&c| c == '\n' || !c.is_control()).collect(),
            false => text.replace('\n', " ").chars().filter(|c| !c.is_control()).collect(),
        };
        self.text.insert_str(self.at, &text);
        self.at += text.len();
    }

    fn before(&self) -> usize {
        self.text[..self.at].char_indices().next_back().map_or(0, |(i, _)| i)
    }

    fn after(&self) -> usize {
        self.text[self.at..].chars().next().map_or(self.at, |c| self.at + c.len_utf8())
    }

    /// Up to the start of the word left of the cursor.
    fn word(&self) -> usize {
        let left = self.text[..self.at].trim_end();
        left.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8())
    }

    fn key(&mut self, key: &NamedKey, word: bool) {
        match key {
            NamedKey::Backspace => {
                let from = if word { self.word() } else { self.before() };
                self.text.replace_range(from..self.at, "");
                self.at = from;
            }
            NamedKey::Delete => drop(self.text.drain(self.at..self.after())),
            NamedKey::ArrowLeft => self.at = if word { self.word() } else { self.before() },
            NamedKey::ArrowRight => self.at = self.after(),
            NamedKey::Home => self.at = self.text[..self.at].rfind('\n').map_or(0, |i| i + 1),
            NamedKey::End => self.at += self.text[self.at..].find('\n').unwrap_or(self.text.len() - self.at),
            _ => {}
        }
    }
}

enum What {
    Commit,
    Branch,
    Rename(String),
    Request,
    /// Only a question.
    Sure(Do),
}

pub struct Form {
    pub repo: PathBuf,
    what: What,
    title: String,
    about: String,
    fields: Vec<Field>,
    /// The fields, then the files, then the switch.
    focus: usize,
    files: Vec<(Change, bool)>,
    /// The files that are shown start here, and the one the keys are at.
    first: usize,
    file: usize,
    merging: bool,
    amend: bool,
    buttons: Vec<&'static str>,
    wrong: String,
    /// git works on it.
    pub busy: bool,
}

/// What a key or a click leads to.
#[derive(Debug, PartialEq)]
pub enum Next {
    Stay,
    Close,
    Paste,
    Go(Do),
}

const SHOWN: usize = 6;
const FILE: f32 = 28.0;

impl Form {
    fn new(repo: PathBuf, what: What, title: String, about: String, buttons: Vec<&'static str>) -> Self {
        let (fields, files, wrong) = Default::default();
        let (focus, first, file) = (0, 0, 0);
        let (merging, amend, busy) = (false, false, false);
        Self { repo, what, title, about, fields, focus, files, first, file, merging, amend, buttons, wrong, busy }
    }

    pub fn commit(repo: PathBuf, status: Status, push: bool) -> Self {
        let branch = status.branch.as_deref().unwrap_or("no branch");
        let buttons = if push { vec!["Commit and push", "Commit"] } else { vec!["Commit", "Commit and push"] };
        let title = if push { format!("Push to {branch}") } else { format!("Commit to {branch}") };
        let message = if status.merging { "Merge" } else { "" };
        // What was staged is what the user means. Otherwise it is everything, but no unsolved conflicts.
        let any = status.files.iter().any(|f| !matches!(f.staged, '.' | '?' | 'U'));
        let chosen = |f: &Change| if any { !matches!(f.staged, '.' | '?' | 'U') } else { !f.is_conflict() };
        let mut form = Self::new(repo, What::Commit, title, String::new(), buttons);
        form.merging = status.merging;
        form.files = status.files.into_iter().map(|f| (chosen(&f), f)).map(|(on, f)| (f, on)).collect();
        form.fields = vec![
            Field::new("Message", "What did you change?", message),
            Field { lines: 3, ..Field::new("Description", "Why, if it is not clear (optional)", "") },
        ];
        form
    }

    pub fn branch(repo: PathBuf, from: &str) -> Self {
        let about = format!("It starts from {from}, and your changes come along.");
        let mut form = Self::new(repo, What::Branch, "New branch".into(), about, vec!["Make the branch"]);
        form.fields = vec![Field::new("Name", "feature/something", "")];
        form
    }

    pub fn rename(repo: PathBuf, name: String) -> Self {
        let mut form =
            Self::new(repo, What::Rename(name.clone()), format!("Rename {name}"), String::new(), vec!["Rename"]);
        form.fields = vec![Field::new("New name", "", &name)];
        form
    }

    pub fn request(repo: PathBuf, draft: Draft) -> Self {
        let about = format!("{} is pushed first. What is not committed stays here.", draft.head);
        let mut form = Self::new(repo, What::Request, "Pull request".into(), about, vec!["Make the pull request"]);
        form.fields = vec![
            Field::new("Title", "", &draft.title),
            Field { lines: 4, ..Field::new("Description", "What reviewers should know (optional)", "") },
            Field::new("Into the branch", "main", &draft.base),
        ];
        form
    }

    pub fn discard(repo: PathBuf) -> Self {
        let about = "Every file is as in the last commit again. This cannot be undone. New files stay.";
        Self::new(repo, What::Sure(Do::Discard), "Discard all changes?".into(), about.into(), vec!["Discard them"])
    }

    pub fn delete(repo: PathBuf, name: String, lost: bool) -> Self {
        let about = if lost {
            "It has commits that are in no other branch. They would be lost."
        } else {
            "Only here. A branch with the same name on the server stays."
        };
        let button = if lost { "Delete it anyway" } else { "Delete" };
        let title = format!("Delete {name}?");
        Self::new(repo, What::Sure(Do::Delete(name, lost)), title, about.into(), vec![button])
    }

    pub fn fail(&mut self, why: String) {
        (self.busy, self.wrong) = (false, why);
    }

    fn stops(&self) -> usize {
        self.fields.len() + if matches!(self.what, What::Commit) { 2 } else { 0 }
    }

    fn submit(&mut self, button: usize) -> Next {
        if self.busy {
            return Next::Stay;
        }
        let text = |i: usize| self.fields.get(i).map(|f| f.text.trim().to_owned()).unwrap_or_default();
        let files = || self.files.iter().filter(|f| f.1).map(|f| f.0.clone()).collect::<Vec<_>>();
        let wrong = match &self.what {
            What::Commit if text(0).is_empty() && !self.amend => "A commit needs a message.",
            What::Commit if files().is_empty() && !self.amend && !self.merging => "Choose at least one file.",
            What::Branch | What::Rename(_) if text(0).is_empty() => "A branch needs a name.",
            What::Request if text(0).is_empty() => "A pull request needs a title.",
            _ => "",
        };
        self.wrong = wrong.into();
        if !wrong.is_empty() {
            return Next::Stay;
        }
        self.busy = true;
        // Nobody types spaces into the name of a branch on purpose.
        let name = || text(0).split_whitespace().collect::<Vec<_>>().join("-");
        Next::Go(match &self.what {
            What::Commit => {
                let push = self.buttons.get(button) == Some(&"Commit and push");
                Do::Commit { message: text(0), about: text(1), files: files(), amend: self.amend, push }
            }
            What::Branch => Do::Create(name()),
            What::Rename(old) => Do::Rename(old.clone(), name()),
            What::Request => Do::Request {
                title: text(0),
                about: text(1),
                base: if text(2).is_empty() { "main".into() } else { text(2) },
            },
            What::Sure(what) => what.clone(),
        })
    }

    pub fn insert(&mut self, text: &str) {
        if let Some(field) = self.fields.get_mut(self.focus).filter(|_| !self.busy) {
            field.insert(text);
        }
    }

    pub fn key(&mut self, key: &Key, text: Option<&str>, mods: ModifiersState) -> Next {
        // Ctrl+Alt is AltGr.
        let ctrl = (mods.control_key() && !mods.alt_key()) || mods.super_key();
        let on_files = self.focus == self.fields.len() && !self.files.is_empty();
        let field = self.fields.get_mut(self.focus);
        let long = field.as_ref().is_some_and(|f| f.lines > 1);
        match key {
            Key::Named(NamedKey::Escape) => return Next::Close,
            Key::Named(NamedKey::Enter) if ctrl || !long => return self.submit(0),
            _ if self.busy => {}
            Key::Named(NamedKey::Enter) => self.insert("\n"),
            Key::Named(NamedKey::Tab) => {
                let n = self.stops().max(1);
                self.focus = (self.focus + if mods.shift_key() { n - 1 } else { 1 }) % n;
            }
            Key::Named(NamedKey::ArrowDown) if on_files => self.point((self.file + 1).min(self.files.len() - 1)),
            Key::Named(NamedKey::ArrowUp) if on_files => self.point(self.file.saturating_sub(1)),
            Key::Named(NamedKey::Space) if on_files => return self.click(Part::File(self.file)),
            Key::Named(NamedKey::Space) if field.is_none() => return self.click(Part::Amend),
            Key::Named(NamedKey::Insert) if mods.shift_key() => return Next::Paste,
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("v") => return Next::Paste,
            Key::Named(NamedKey::Space) => self.insert(" "),
            Key::Named(key) => {
                if let Some(field) = field {
                    field.key(key, ctrl);
                }
            }
            _ if ctrl => {}
            _ => self.insert(text.unwrap_or_default()),
        }
        Next::Stay
    }

    fn point(&mut self, file: usize) {
        self.file = file;
        self.first = self.first.min(file).max((file + 1).saturating_sub(SHOWN));
    }

    pub fn scroll(&mut self, lines: i32) {
        let last = self.files.len().saturating_sub(SHOWN) as i32;
        self.first = (self.first as i32 - lines).clamp(0, last) as usize;
    }

    pub fn click(&mut self, part: Part) -> Next {
        match part {
            Part::Close => return Next::Close,
            _ if self.busy => {}
            Part::Button(i) => return self.submit(i),
            Part::Field(i) => {
                self.focus = i;
                if let Some(field) = self.fields.get_mut(i) {
                    field.at = field.text.len();
                }
            }
            Part::File(i) => {
                if let Some(file) = self.files.get_mut(i) {
                    file.1 = !file.1;
                    (self.file, self.focus) = (i, self.fields.len());
                }
            }
            Part::AllFiles => {
                let on = !self.files.iter().all(|f| f.1);
                self.files.iter_mut().for_each(|f| f.1 = on);
            }
            Part::Amend => self.amend = !self.amend,
        }
        Next::Stay
    }

    pub fn draw(&self, frame: &mut Frame, theme: &Theme, s: f32, mouse: (f32, f32), hits: &mut Vec<(Rect, Action)>) {
        let ui = &theme.ui();
        let look = (theme, ui, s);
        let u = |v: f32| (v * s).round();
        let (width, height) = frame.size;
        let part = ease_out(frame.motion.arrive(Id::Part("form", 0), 0.18));
        frame.veil([0.0, 0.0, width, height], 0.0, mix(theme.fg, [0; 3], 0.6), 0.28 * part);
        // A click next to it must not lose a message that was typed.
        hits.push(([0.0, 0.0, width, height], Action::Nothing));

        let from = frame.above();
        let commit = matches!(self.what, What::Commit);
        let w = u(if self.fields.len() > 1 { 520.0 } else { 420.0 }).min(width - u(16.0));
        let inner = w - u(40.0);
        let about = ui::wrap(frame, &self.about, 12.5 * s, inner, 3);
        let wrong = ui::wrap(frame, &self.wrong, 12.5 * s, inner - u(24.0), 4);
        let field_h = |f: &Field| u(24.0) + f.lines as f32 * u(19.0) + u(28.0);
        let mut h = u(54.0) + u(64.0);
        h += if self.about.is_empty() { 0.0 } else { about.len() as f32 * u(18.0) + u(10.0) };
        h += if self.wrong.is_empty() { 0.0 } else { wrong.len() as f32 * u(18.0) + u(24.0) };
        h += self.fields.iter().map(field_h).sum::<f32>();
        // In a low window the list of files gives way first.
        let rows = if commit { self.files.len().clamp(1, SHOWN) } else { 0 };
        let extra = if commit { u(28.0) + u(42.0) } else { 0.0 };
        let rows = rows.min((((height - u(16.0) - h - extra) / u(FILE)).max(1.0)) as usize);
        h += extra + rows as f32 * u(FILE);
        let (x, y) = (((width - w) / 2.0).round(), ((height - h) * 0.4).max(u(4.0)).round());
        frame.float([x, y, w, h], 16.0 * s, ui.field, ui.line, 40.0 * s);
        let (left, right) = (x + u(20.0), x + w - u(20.0));
        frame.label(&self.title, (left, y + u(28.0)), SemiBold, 15.0 * s, theme.fg, inner - u(36.0));
        let close = [right - u(24.0), y + u(14.0), u(28.0), u(28.0)];
        ui::button(frame, icon::CLOSE, 15.0, close, Action::Form(Part::Close), mouse, look, hits);
        let mut top = y + u(54.0);
        if !self.about.is_empty() {
            for line in &about {
                frame.label(line, (left, top + u(6.0)), Medium, 12.5 * s, ui.muted, inner + 1.0);
                top += u(18.0);
            }
            top += u(10.0);
        }
        for (i, field) in self.fields.iter().enumerate() {
            frame.label(field.label, (left, top + u(8.0)), SemiBold, 12.0 * s, ui.muted, inner);
            let area = [left, top + u(22.0), inner, field.lines as f32 * u(19.0) + u(16.0)];
            self.draw_field(frame, i, field, area, look, hits);
            top += field_h(field);
        }
        if commit {
            top = self.draw_files(frame, (left, right, top), rows, mouse, look, hits);
        }
        if !self.wrong.is_empty() {
            let box_h = wrong.len() as f32 * u(18.0) + u(14.0);
            frame.fill([left, top, inner, box_h], 9.0 * s, ui.danger_bg);
            for (i, line) in wrong.iter().enumerate() {
                let at = (left + u(12.0), top + u(16.0) + i as f32 * u(18.0));
                frame.label(line, at, Medium, 12.5 * s, mix(ui.danger, theme.fg, 0.35), inner - u(22.0));
            }
        }

        let mid = y + h - u(34.0);
        let danger = matches!(self.what, What::Sure(_));
        let mut end = right;
        for (i, name) in self.buttons.iter().enumerate() {
            let text = if self.busy && i == 0 { "Working..." } else { name };
            let text_w = frame.label_width(text, SemiBold, 13.0 * s).ceil();
            let rect = [end - text_w - u(32.0), mid - u(18.0), text_w + u(32.0), u(36.0)];
            let over = ui::hover(frame, Action::Form(Part::Button(i)), rect, mouse);
            let color = match i {
                0 if danger => {
                    frame.veil(rect, 10.0 * s, ui.danger, 0.16 + 0.1 * over);
                    ui.danger
                }
                0 => {
                    frame.fill(rect, 10.0 * s, mix(theme.accent, ui.field, if self.busy { 0.4 } else { 0.14 * over }));
                    ui.on_accent
                }
                _ => {
                    frame.veil(rect, 10.0 * s, theme.fg, 0.07 + 0.05 * over);
                    theme.fg
                }
            };
            frame.label(text, (rect[0] + u(16.0), mid), SemiBold, 13.0 * s, color, f32::MAX);
            hits.push((rect, Action::Form(Part::Button(i))));
            end = rect[0] - u(8.0);
        }
        frame.arrive(from, part, (0.0, 14.0 * s));
    }

    fn draw_field(
        &self,
        frame: &mut Frame,
        i: usize,
        field: &Field,
        area: Rect,
        (theme, ui, s): (&Theme, &Ui, f32),
        hits: &mut Vec<(Rect, Action)>,
    ) {
        let u = |v: f32| (v * s).round();
        let [x, y, w, h] = area;
        let on = self.focus == i && !self.busy;
        let edge = if on { theme.accent } else { ui.line };
        frame.fill([x - 1.0, y - 1.0, w + 2.0, h + 2.0], 9.0 * s + 1.0, edge);
        frame.fill(area, 9.0 * s, mix(ui.field, theme.fg, 0.03));
        hits.push((area, Action::Form(Part::Field(i))));
        let (px, room) = (13.0 * s, w - u(24.0));
        let (lines, (line, at)) = rows(frame, field, px, room);
        let first = (line + 1).saturating_sub(field.lines);
        let mid = |row: usize| y + u(8.0) + u(19.0) * (row as f32 + 0.5);
        if field.text.is_empty() {
            frame.label(&field.hint, (x + u(12.0), mid(0)), Medium, px, mix(ui.field, theme.dim, 0.7), room);
        }
        for (row, text) in lines.iter().skip(first).take(field.lines).enumerate() {
            frame.label(text, (x + u(12.0), mid(row)), Medium, px, theme.fg, f32::MAX);
        }
        if on {
            let caret = [x + u(12.0) + at, mid(line - first) - u(8.0), (1.5 * s).round().max(1.0), u(16.0)];
            frame.fill(caret, 0.0, theme.accent);
        }
    }

    fn draw_files(
        &self,
        frame: &mut Frame,
        (left, right, top): (f32, f32, f32),
        rows: usize,
        mouse: (f32, f32),
        (theme, ui, s): (&Theme, &Ui, f32),
        hits: &mut Vec<(Rect, Action)>,
    ) -> f32 {
        let u = |v: f32| (v * s).round();
        let count = self.files.iter().filter(|f| f.1).count();
        let text = format!("{count} of {} files", self.files.len());
        frame.label(&text, (left, top + u(10.0)), SemiBold, 12.0 * s, ui.muted, f32::MAX);
        let all = if count == self.files.len() { "Choose none" } else { "Choose all" };
        let all_w = frame.label_width(all, SemiBold, 12.0 * s);
        let area = [right - all_w - u(8.0), top, all_w + u(8.0), u(22.0)];
        if !self.files.is_empty() {
            let over = ui::hover(frame, Action::Form(Part::AllFiles), area, mouse);
            let color = mix(ui.muted, theme.fg, over);
            frame.label(all, (right - all_w, top + u(10.0)), SemiBold, 12.0 * s, color, f32::MAX);
            hits.push((area, Action::Form(Part::AllFiles)));
        }
        let list = top + u(24.0);
        if self.files.is_empty() {
            frame.label("Nothing has changed.", (left, list + u(FILE / 2.0)), Medium, 12.5 * s, ui.muted, right - left);
        }
        let first =
            self.first.min(self.files.len().saturating_sub(rows)).max((self.file + 1).saturating_sub(rows).min(
                // The keys move the list, the wheel moves it anywhere.
                if self.focus == self.fields.len() { self.first + SHOWN - rows.min(SHOWN) } else { 0 },
            ));
        for (i, (file, on)) in self.files.iter().enumerate().skip(first).take(rows) {
            let rect = [left - u(6.0), list + (i - first) as f32 * u(FILE), right - left + u(12.0), u(FILE)];
            let mid = rect[1] + u(FILE / 2.0);
            let chosen = self.focus == self.fields.len() && self.file == i;
            let over = ui::hover(frame, Action::Form(Part::File(i)), rect, mouse).max(chosen as u8 as f32);
            frame.veil(rect, 7.0 * s, theme.fg, 0.06 * over);
            tick(frame, *on, (left, mid), theme, ui, s);
            let sign = file.sign();
            let color = match sign {
                'A' | 'U' => theme.ansi[2],
                'D' | '!' => ui.danger,
                _ => theme.ansi[3],
            };
            let sign = sign.to_string();
            let sign_w = frame.label_width(&sign, Mono, 12.0 * s);
            frame.label(&sign, (right - sign_w, mid), Mono, 12.0 * s, mix(color, theme.fg, 0.15), f32::MAX);
            let (folder, name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
            let room = right - left - u(48.0);
            let end = frame.label(name, (left + u(24.0), mid), Medium, 12.5 * s, theme.fg, room);
            let rest = right - u(24.0) - end - u(8.0);
            if rest > u(30.0) {
                frame.label(folder, (end + u(8.0), mid), Medium, 11.5 * s, ui.muted, rest);
            }
            hits.push((rect, Action::Form(Part::File(i))));
        }
        if self.files.len() > rows {
            let all = self.files.len() as f32;
            let track = rows as f32 * u(FILE);
            let bar = [right + u(9.0), list + track * first as f32 / all, u(3.0), track * rows as f32 / all];
            frame.veil(bar, 1.5 * s, theme.fg, 0.25);
        }
        let top = list + rows as f32 * u(FILE);
        let rect = [left - u(6.0), top + u(6.0), right - left + u(12.0), u(28.0)];
        let chosen = self.focus == self.fields.len() + 1;
        let over = ui::hover(frame, Action::Form(Part::Amend), rect, mouse).max(chosen as u8 as f32);
        frame.veil(rect, 7.0 * s, theme.fg, 0.06 * over);
        tick(frame, self.amend, (left, top + u(20.0)), theme, ui, s);
        let text = "Add it to the last commit instead of a new one";
        frame.label(text, (left + u(24.0), top + u(20.0)), Medium, 12.5 * s, theme.fg, right - left - u(24.0));
        hits.push((rect, Action::Form(Part::Amend)));
        top + u(42.0)
    }
}

fn tick(frame: &mut Frame, on: bool, (x, mid): (f32, f32), theme: &Theme, ui: &Ui, s: f32) {
    let size = (15.0 * s).round();
    let area = [x, (mid - size / 2.0).round(), size, size];
    if on {
        frame.fill(area, 4.0 * s, theme.accent);
        return frame.icon(icon::CHECK, x + size / 2.0, area[1] + size / 2.0, 12.0 * s, ui.on_accent);
    }
    let edge = (1.5 * s).round().max(1.0);
    frame.fill(area, 4.0 * s, mix(ui.field, theme.fg, 0.35));
    let inner = [area[0] + edge, area[1] + edge, size - 2.0 * edge, size - 2.0 * edge];
    frame.fill(inner, 4.0 * s - edge, ui.field);
}

/// The text of a field in lines that fit, and where the cursor is: its line, and how far right.
fn rows(frame: &Frame, field: &Field, px: f32, room: f32) -> (Vec<String>, (usize, f32)) {
    let width = |c: char| frame.label_width(c.encode_utf8(&mut [0; 4]), UiFont::Medium, px);
    if field.lines == 1 {
        // The part around the cursor.
        let mut from = 0;
        while frame.label_width(&field.text[from..field.at], Medium, px) > room - px {
            from += field.text[from..].chars().next().map_or(1, char::len_utf8);
        }
        let mut used = 0.0;
        let fits = |c: &char| {
            used += width(*c);
            used <= room
        };
        let text = field.text[from..].chars().take_while(fits).collect();
        return (vec![text], (0, frame.label_width(&field.text[from..field.at], Medium, px)));
    }
    let (mut lines, mut used, mut caret) = (vec![String::new()], 0.0, (0, 0.0));
    for (i, c) in field.text.char_indices() {
        let w = if c == '\n' { 0.0 } else { width(c) };
        if used + w > room {
            lines.push(String::new());
            used = 0.0;
        }
        if i == field.at {
            caret = (lines.len() - 1, used);
        }
        if c == '\n' {
            lines.push(String::new());
            used = 0.0;
        } else {
            lines.last_mut().expect("there is a line").push(c);
            used += w;
        }
    }
    if field.at == field.text.len() {
        caret = (lines.len() - 1, used);
    }
    (lines, caret)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, staged: char, unstaged: char) -> Change {
        Change { path: path.into(), from: None, staged, unstaged }
    }

    fn press(form: &mut Form, key: NamedKey) -> Next {
        form.key(&Key::Named(key), None, ModifiersState::empty())
    }

    #[test]
    fn a_commit_is_written_with_the_keys_alone() {
        let files = vec![change("a", '.', 'M'), change("b", '?', '?'), change("c", 'U', 'U')];
        let status = Status { branch: Some("main".into()), files, ..Status::default() };
        let mut form = Form::commit("x".into(), status, true);
        assert_eq!((press(&mut form, NamedKey::Enter), form.wrong.as_str()), (Next::Stay, "A commit needs a message."));
        form.insert("fix é\r\nit");
        press(&mut form, NamedKey::Home);
        press(&mut form, NamedKey::Delete);
        form.insert("F");
        press(&mut form, NamedKey::Tab);
        form.insert("one");
        press(&mut form, NamedKey::Enter);
        form.insert("two");
        press(&mut form, NamedKey::Tab);
        press(&mut form, NamedKey::ArrowDown);
        press(&mut form, NamedKey::Space);
        let Next::Go(Do::Commit { message, about, files, amend, push }) = press(&mut form, NamedKey::Enter) else {
            panic!("it did not start: {}", form.wrong)
        };
        assert_eq!((message.as_str(), about.as_str(), amend, push), ("Fix é it", "one\ntwo", false, true));
        // The file with a conflict was never chosen, the new one no longer is.
        assert_eq!(files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a"]);
        assert_eq!(press(&mut form, NamedKey::Enter), Next::Stay, "it is busy");
        form.fail("no".into());
        assert!(matches!(form.click(Part::Button(1)), Next::Go(Do::Commit { push: false, .. })));
    }

    #[test]
    fn what_was_staged_is_chosen_first() {
        let files = vec![change("a", '.', 'M'), change("b", 'M', '.')];
        let form = Form::commit("x".into(), Status { files, ..Status::default() }, false);
        assert_eq!(form.files.iter().map(|f| f.1).collect::<Vec<_>>(), [false, true]);
    }

    #[test]
    fn letters_and_words_are_deleted_whole() {
        let mut field = Field::new("", "", "one zwei drei é");
        field.key(&NamedKey::Backspace, false);
        assert_eq!(field.text, "one zwei drei ");
        field.key(&NamedKey::Backspace, true);
        assert_eq!((field.text.as_str(), field.at), ("one zwei ", 9));
    }
}
