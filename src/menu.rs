//! What a right click opens, and the git menu.

use std::path::PathBuf;

use crate::agents::{Agent, Place};
use crate::config::PINS;
use crate::font::UiFont::{Medium, SemiBold};
use crate::fx::ease_out;
use crate::git::{Branch, Do, Status, Want};
use crate::gpu::{Frame, Rect};
use crate::motion::Id;
use crate::theme::{Theme, mix};
use crate::ui::{self, Action, icon};

/// What an entry does.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// By the name of the command, in the pane in use.
    Run(&'static str),
    Paste,
    CloseTab(usize),
    CloseOthers(usize),
    /// Like this tab: the same shell in the same folder.
    CopyTab(usize),
    PinTab(usize),
    OpenPin(usize),
    LookOfPin(usize),
    /// The menu of agents, to start one here.
    Agents(Place),
    Agent(&'static Agent, Place),
    /// The dialog for a worktree, and something that starts in it.
    Worktree(Place),
    /// The question before the worktree goes.
    AskLeave,
    /// An agent with a model on this computer.
    Local(Place),
    /// The list of their sessions, to pin one or to go on with it.
    Sessions(Place, bool),
    Unpin(usize),
    /// Closes the terminal of a pin, and takes the pin away.
    DropPin(usize),
    ClosePane(usize),
    GitMenu,
    /// The dialog, that pushes too or not.
    Commit(bool),
    Branches(Want),
    NewBranch,
    Rename(String),
    AskDelete(String),
    AskDiscard,
    Draft,
    Changes,
    History,
    Git(Do),
}

pub struct Entry {
    icon: char,
    name: String,
    /// A shortcut or a number.
    note: String,
    act: Act,
    danger: bool,
    /// Not possible right now.
    off: bool,
    /// A line above it.
    apart: bool,
}

impl Entry {
    fn new(icon: char, name: impl Into<String>, act: Act) -> Self {
        let (note, name) = (String::new(), name.into());
        Self { icon, name, note, act, danger: false, off: false, apart: false }
    }

    fn note(self, note: impl Into<String>) -> Self {
        Self { note: note.into(), ..self }
    }

    fn danger(self) -> Self {
        Self { danger: true, ..self }
    }

    fn only_if(self, possible: bool) -> Self {
        Self { off: !possible, ..self }
    }

    fn apart(self) -> Self {
        Self { apart: true, ..self }
    }
}

pub struct Menu {
    /// The corner it opens from.
    pub at: (f32, f32),
    title: String,
    about: String,
    entries: Vec<Entry>,
    pub selected: Option<usize>,
    first: usize,
    shown: usize,
    /// The folder that git works in, for the menus of git.
    pub repo: Option<PathBuf>,
}

/// What a tab that was clicked is like.
pub struct Clicked {
    pub tab: usize,
    /// How many tabs would be closed with "Close the other tabs".
    pub others: usize,
    pub pinned: bool,
    /// Where it is. Without one it cannot be pinned.
    pub place: Option<Place>,
    /// The agent that runs in it.
    pub agent: Option<&'static Agent>,
    pub has_shell: bool,
    pub pins: usize,
}

const ROW: f32 = 32.0;
const APART: f32 = 9.0;
const TITLE: f32 = 50.0;

fn open_with(place: Option<Place>) -> Entry {
    let possible = place.is_some();
    let place = place.unwrap_or(Place { folder: PathBuf::new(), shell: None });
    Entry::new(icon::ROBOT, "Open with agent...", Act::Agents(place)).only_if(possible)
}

impl Menu {
    /// For a screen reader.
    pub fn said(&self) -> &str {
        self.selected.and_then(|i| self.entries.get(i)).map_or(&self.title, |entry| &entry.name)
    }

    fn new(at: (f32, f32), entries: Vec<Entry>) -> Self {
        let (title, about) = Default::default();
        Self { at, title, about, entries, selected: None, first: 0, shown: 1, repo: None }
    }

    pub fn of_tab(at: (f32, f32), clicked: Clicked) -> Self {
        let i = clicked.tab;
        let pin = match clicked.agent {
            _ if clicked.pinned => "Remove the pin".into(),
            Some(agent) => format!("Pin this {} session", agent.name),
            None => "Pin this terminal".into(),
        };
        let can_pin = clicked.pinned || clicked.place.is_some() && clicked.pins < PINS;
        Self::new(
            at,
            vec![
                Entry::new(icon::ADD, "New terminal in this folder", Act::CopyTab(i)).only_if(clicked.has_shell),
                open_with(clicked.place),
                Entry::new(if clicked.pinned { icon::UNPIN } else { icon::PIN }, pin, Act::PinTab(i)).only_if(can_pin),
                Entry::new(icon::CLOSE, "Close the other tabs", Act::CloseOthers(i))
                    .only_if(clicked.others > 0)
                    .apart(),
                Entry::new(icon::CLOSE, "Close", Act::CloseTab(i)).danger(),
            ],
        )
    }

    /// `tab` is the terminal of the pin, if it is open.
    pub fn of_pin(at: (f32, f32), pin: usize, tab: Option<usize>, place: Place) -> Self {
        let close = Entry::new(icon::CLOSE, "Close the terminal", Act::CloseTab(tab.unwrap_or(0)));
        let mut entries = vec![
            Entry::new(icon::SHELL, if tab.is_some() { "Go to it" } else { "Open" }, Act::OpenPin(pin)),
            open_with(Some(place)),
            Entry::new(icon::SETTINGS, "Change its icon or folder", Act::LookOfPin(pin)),
            close.only_if(tab.is_some()).apart(),
            Entry::new(icon::UNPIN, "Remove the pin", Act::Unpin(pin)),
        ];
        if tab.is_some() {
            entries.push(Entry::new(icon::DELETE, "Remove the pin and close", Act::DropPin(pin)).danger());
        }
        Self::new(at, entries)
    }

    /// The agents that are installed.
    pub fn of_agents(at: (f32, f32), place: Place, agents: Vec<&'static Agent>, pins: usize) -> Self {
        let about = match agents.is_empty() {
            true => "None was found on the PATH".into(),
            false => place.folder.to_string_lossy().into_owned(),
        };
        let any = !agents.is_empty();
        let start = |agent: &'static Agent| Entry::new(icon::ROBOT, agent.name, Act::Agent(agent, place.clone()));
        let mut entries: Vec<_> = agents.into_iter().map(start).collect();
        let old = Entry::new(icon::HISTORY, "Go on with an old session...", Act::Sessions(place.clone(), false));
        let pin = Entry::new(icon::PIN, "Pin an agent or a session...", Act::Sessions(place.clone(), true));
        let tree = Entry::new(icon::BRANCH, "In a worktree of its own...", Act::Worktree(place.clone()));
        let in_git = crate::shell::branch(&place.folder).is_some();
        let local = Entry::new(icon::LAPTOP, "With a local model...", Act::Local(place.clone()));
        entries.extend([
            tree.only_if(in_git).apart(),
            local.only_if(any),
            old.only_if(any),
            pin.only_if(any && pins < PINS),
        ]);
        Self { title: "Open with agent".into(), about, ..Self::new(at, entries) }
    }

    /// `chord` says the shortcut of a command.
    pub fn of_pane(
        at: (f32, f32),
        pane: usize,
        (selected, split, branch): (bool, bool, Option<&str>),
        place: Option<Place>,
        chord: impl Fn(&str) -> String,
    ) -> Self {
        let run = |icon, name: &str, id: &'static str| Entry::new(icon, name, Act::Run(id)).note(chord(id));
        let mut entries = vec![
            run(icon::COPY, "Copy", "copy").only_if(selected),
            Entry::new(icon::PASTE, "Paste", Act::Paste).note(chord("paste")),
            run(icon::COPY, "Copy output of the last command", "copy-output"),
            run(icon::SEARCH, "Search in the output", "find"),
            Entry::new(icon::BRANCH, branch.map_or("Git".into(), |name| format!("Git: {name}")), Act::GitMenu)
                .note(chord("git"))
                .apart(),
            run(icon::ADD, "New terminal", "new-default-tab").apart(),
            run(icon::ADD, "New terminal in this folder", "new-tab"),
            open_with(place),
            run(icon::SPLIT, "Split to the right", "split"),
            run(icon::SPLIT, "Split down", "split-down"),
        ];
        let close = if split { "Close this pane" } else { "Close this terminal" };
        entries.push(Entry::new(icon::CLOSE, close, Act::ClosePane(pane)).danger().apart());
        Self::new(at, entries)
    }

    /// Without a status it is still being asked for. The entries keep their places when it comes.
    pub fn of_git(at: (f32, f32), repo: PathBuf, branch: Option<&str>, status: Option<&Status>) -> Self {
        let none = Status::default();
        let now = status.unwrap_or(&none);
        let known = status.is_some();
        let count = |n: usize| if n == 0 { String::new() } else { n.to_string() };
        let merge = if now.merging {
            Entry::new(icon::UNDO, "Abort the merge", Act::Git(Do::AbortMerge)).danger()
        } else {
            Entry::new(icon::MERGE, "Merge a branch into this one...", Act::Branches(Want::Merge))
        };
        // Without a remote branch nobody else can have the last commit yet.
        let own = known && !now.merging && (now.ahead > 0 || now.upstream.is_none());
        let entries = vec![
            Entry::new(icon::COMMIT, "Commit changes...", Act::Commit(false)).note(count(now.files.len())),
            Entry::new(icon::PUSH, "Push new changes...", Act::Commit(true)).note(count(now.ahead)),
            Entry::new(icon::PULL, "Pull new changes", Act::Git(Do::Pull)).note(count(now.behind)),
            Entry::new(icon::FETCH, "Look for new changes", Act::Git(Do::Fetch)),
            Entry::new(icon::BRANCH, "Change branch...", Act::Branches(Want::Switch)).apart(),
            Entry::new(icon::BRANCH, "See active branches...", Act::Branches(Want::Look)),
            Entry::new(icon::ADD, "New branch...", Act::NewBranch),
            merge,
            if crate::git::in_worktree(&repo) {
                Entry::new(icon::DELETE, "Remove this worktree...", Act::AskLeave).danger()
            } else {
                let place = Place { folder: repo.clone(), shell: None };
                Entry::new(icon::BRANCH, "New worktree...", Act::Worktree(place))
            },
            Entry::new(icon::REQUEST, "Make a pull request...", Act::Draft),
            Entry::new(icon::FILE, "Show the changes", Act::Changes).apart(),
            Entry::new(icon::HISTORY, "Show the history", Act::History),
            Entry::new(icon::STASH, "Put changes away (stash)", Act::Git(Do::Stash))
                .only_if(!now.files.is_empty())
                .apart(),
            Entry::new(icon::STASH, "Bring them back", Act::Git(Do::Unstash)).only_if(now.stashed),
            Entry::new(icon::UNDO, "Undo the last commit", Act::Git(Do::Undo)).only_if(own),
            Entry::new(icon::DELETE, "Discard all changes...", Act::AskDiscard).only_if(!now.files.is_empty()).danger(),
        ];
        let plural = |n: usize, one: &str, more: &str| format!("{n} {}", if n == 1 { one } else { more });
        let about = match status {
            None => "Looking for changes...".into(),
            Some(s) if s.merging => "In the middle of a merge".into(),
            Some(s) => {
                let mut parts = Vec::new();
                if !s.files.is_empty() {
                    parts.push(plural(s.files.len(), "file changed", "files changed"));
                }
                if s.ahead > 0 {
                    parts.push(format!("{} to push", s.ahead));
                }
                if s.behind > 0 {
                    parts.push(format!("{} to pull", s.behind));
                }
                if s.upstream.is_none() {
                    parts.push("only on this computer".into());
                }
                if parts.is_empty() { "Nothing has changed".into() } else { parts.join(", ") }
            }
        };
        let title = branch.unwrap_or("No branch").to_owned();
        Self { title, about, repo: Some(repo), ..Self::new(at, entries) }
    }

    pub fn of_folder_without_git(at: (f32, f32), repo: PathBuf) -> Self {
        let entries = vec![Entry::new(icon::ADD, "Make a repository here", Act::Git(Do::Init))];
        let (title, about) = ("No repository".into(), "git does not follow this folder".into());
        Self { title, about, repo: Some(repo), ..Self::new(at, entries) }
    }

    pub fn of_branch(at: (f32, f32), repo: PathBuf, branch: &Branch) -> Self {
        let name = || branch.name.clone();
        let (other, here) = (!branch.current, !branch.remote);
        let switch = Do::Switch { name: name(), remote: branch.remote };
        let entries = vec![
            Entry::new(icon::BRANCH, "Change to it", Act::Git(switch)).only_if(other),
            Entry::new(icon::MERGE, "Merge it into this branch", Act::Git(Do::Merge(name()))).only_if(other),
            Entry::new(icon::SETTINGS, "Rename...", Act::Rename(name())).only_if(here).apart(),
            Entry::new(icon::DELETE, "Delete...", Act::AskDelete(name())).only_if(other && here).danger(),
        ];
        let about = if branch.current { format!("In use, {}", branch.about) } else { branch.about.clone() };
        Self { title: name(), about, repo: Some(repo), ..Self::new(at, entries) }
    }

    /// The same menu with news in it.
    pub fn renew(&mut self, new: Menu) {
        let (at, selected, first) = (self.at, self.selected, self.first);
        *self = Menu { at, selected, first, ..new };
    }

    /// For the git menu, which is also the one that `renew` is for.
    pub fn is_of_git(&self) -> bool {
        self.entries.iter().any(|e| e.act == Act::Changes)
    }

    pub fn act(&self, i: usize) -> Option<Act> {
        self.entries.get(i).filter(|e| !e.off).map(|e| e.act.clone())
    }

    pub fn select(&mut self, down: bool) {
        let n = self.entries.len();
        let from = self.selected.unwrap_or(if down { n - 1 } else { 0 });
        let order = (1..=n).map(|k| if down { (from + k) % n } else { (from + n - k) % n });
        self.selected = order.into_iter().find(|&i| !self.entries[i].off);
        if let Some(i) = self.selected {
            self.first = self.first.min(i).max((i + 1).saturating_sub(self.shown));
        }
    }

    pub fn scroll(&mut self, lines: i32) {
        let last = self.entries.len().saturating_sub(self.shown) as i32;
        self.first = (self.first as i32 - lines.signum()).clamp(0, last) as usize;
    }

    pub fn draw(
        &mut self,
        frame: &mut Frame,
        theme: &Theme,
        s: f32,
        mouse: (f32, f32),
        hits: &mut Vec<(Rect, Action)>,
    ) {
        let ui = theme.ui();
        let u = |v: f32| (v * s).round();
        let (width, height) = frame.size;
        hits.push(([0.0, 0.0, width, height], Action::Dismiss));
        let notes = |e: &Entry| {
            if e.note.is_empty() { 0.0 } else { u(20.0) + frame.label_width(&e.note, Medium, 11.0 * s) * 1.7 }
        };
        let widest =
            self.entries.iter().map(|e| frame.label_width(&e.name, Medium, 13.0 * s) + notes(e)).fold(0.0, f32::max);
        let titled = !self.title.is_empty();
        let titles =
            frame.label_width(&self.title, SemiBold, 13.0 * s).max(frame.label_width(&self.about, Medium, 11.5 * s));
        let w = (widest + u(64.0)).max(titles + u(36.0)).clamp(u(210.0), u(380.0)).min(width - u(16.0)).ceil();
        let head = if titled { u(TITLE) } else { 0.0 };
        let tall = |e: &Entry| u(ROW) + if e.apart { u(APART) } else { 0.0 };
        let room = height - u(16.0) - u(12.0) - head;
        let mut used = 0.0;
        let fits = |e: &&Entry| {
            let more = used + tall(e) <= room;
            if more {
                used += tall(e);
            }
            more
        };
        self.shown = self.entries[self.first..].iter().take_while(fits).count().max(1);
        let h = head + u(12.0) + used.max(u(ROW));
        // The git menu stays below the branch, others open on the other side of the mouse.
        let flip = self.at.0 + w > width - u(8.0) && !titled;
        let x = if flip { self.at.0 - w } else { self.at.0 };
        let x = x.clamp(u(8.0), (width - w - u(8.0)).max(u(8.0))).round();
        let y = self.at.1.min(height - h - u(8.0)).max(u(8.0)).round();

        let from = frame.above();
        frame.float([x, y, w, h], 12.0 * s, ui.field, ui.line, 24.0 * s);
        hits.push(([x, y, w, h], Action::Nothing));
        if titled {
            let room = w - u(30.0);
            frame.label(&self.title, (x + u(16.0), y + u(18.0)), SemiBold, 13.0 * s, theme.fg, room);
            frame.label(&self.about, (x + u(16.0), y + u(36.0)), Medium, 11.5 * s, ui.muted, room);
            frame.veil([x, y + head - 1.0, w, 1.0], 0.0, theme.fg, 0.08);
        }
        let mut top = y + head + u(6.0);
        for (i, entry) in self.entries.iter().enumerate().skip(self.first).take(self.shown) {
            if entry.apart {
                frame.veil([x + u(12.0), top + u(APART / 2.0), w - u(24.0), 1.0], 0.0, theme.fg, 0.08);
                top += u(APART);
            }
            let rect = [x + u(6.0), top, w - u(12.0), u(ROW)];
            let mid = top + u(ROW / 2.0);
            top += u(ROW);
            let chosen = self.selected == Some(i) && !entry.off;
            let over = ui::hover(frame, Action::Menu(i), rect, mouse).max(chosen as u8 as f32);
            let over = if entry.off { 0.0 } else { over };
            let strong = if entry.danger { ui.danger } else { theme.fg };
            frame.veil(rect, 8.0 * s, strong, 0.08 * over);
            let color = match () {
                _ if entry.off => mix(ui.field, theme.dim, 0.45),
                _ if entry.danger => mix(theme.fg, ui.danger, over),
                _ => theme.fg,
            };
            let sign = if entry.off { color } else { mix(ui.muted, strong, over) };
            frame.icon(entry.icon, x + u(24.0), mid, ui::ICON * s, sign);
            let end = ui::keycaps(frame, &entry.note, (x + w - u(14.0), mid), (theme, &ui, s));
            frame.label(&entry.name, (x + u(42.0), mid), Medium, 13.0 * s, color, end - x - u(46.0));
            hits.push((rect, if entry.off { Action::Nothing } else { Action::Menu(i) }));
        }
        if self.shown < self.entries.len() {
            let all = self.entries.len() as f32;
            let track = h - head - u(12.0);
            let (size, at) = (self.shown as f32 / all, self.first as f32 / all);
            frame.veil([x + w - u(5.0), y + head + u(6.0) + track * at, u(3.0), track * size], 1.5 * s, theme.fg, 0.25);
        }
        let part = frame.motion.arrive(Id::Part("menu", 0), 0.13);
        frame.arrive(from, ease_out(part), (0.0, -6.0 * s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_skip_what_is_not_possible() {
        let place = Place { folder: "x".into(), shell: None };
        let mut menu = Menu::of_pin((0.0, 0.0), 0, None, place.clone());
        menu.shown = 9;
        let mut seen = Vec::new();
        for _ in 0..5 {
            menu.select(true);
            seen.push(menu.act(menu.selected.unwrap()).unwrap());
        }
        assert_eq!(seen, [Act::OpenPin(0), Act::Agents(place), Act::LookOfPin(0), Act::Unpin(0), Act::OpenPin(0)]);
        assert!(menu.act(3).is_none(), "there is no terminal to close");
        menu.select(false);
        assert_eq!(menu.selected, Some(4));
    }

    #[test]
    fn the_git_menu_keeps_its_places() {
        let menu = |status: Option<&Status>| Menu::of_git((0.0, 0.0), "x".into(), Some("main"), status);
        let status = Status { ahead: 2, upstream: Some("origin/main".into()), ..Status::default() };
        let names = |menu: &Menu| menu.entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        let (before, after) = (menu(None), menu(Some(&status)));
        assert_eq!(names(&before), names(&after));
        assert_eq!(after.about, "2 to push");
        let undo = |menu: &Menu| menu.entries.iter().any(|e| e.act == Act::Git(Do::Undo) && !e.off);
        assert!(!undo(&before) && undo(&after) && !undo(&menu(Some(&Status { ahead: 0, ..status }))));
    }
}
