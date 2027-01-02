//! Writes down which terminals are open, and opens them again after ffs or the computer was started again.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::*;
use crate::agents::Resume;
use crate::config::Restore;

const FILE: &str = "windows.json";
/// How long a change may take to be written down.
const LATER: Duration = Duration::from_secs(2);

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Saved {
    windows: Vec<SavedWindow>,
}

impl Saved {
    /// The tab of the last window that is in this folder, the one in use before the others.
    pub(super) fn tab_in(&self, dir: &Path) -> Option<usize> {
        let window = self.windows.last()?;
        let is_in = |i: &usize| {
            let panes = window.tabs.get(*i).and_then(|tab| tab.panes.as_ref());
            panes.is_some_and(|panes| panes.is_in(dir))
        };
        std::iter::once(window.active).chain(0..window.tabs.len()).find(is_in)
    }
}

impl SavedTree {
    fn is_in(&self, dir: &Path) -> bool {
        match self {
            Self::Pane(pane) => pane.folder.as_ref().is_some_and(|folder| {
                agents::same_folder(&folder.to_string_lossy(), dir)
                    // Through a link it has two names, as the temporary folder of macOS.
                    || folder.canonicalize().is_ok_and(|folder| dir.canonicalize().is_ok_and(|dir| dir == folder))
            }),
            Self::Cut { sides, .. } => sides.iter().any(|side| side.is_in(dir)),
        }
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct SavedWindow {
    active: usize,
    tabs: Vec<SavedTab>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct SavedTab {
    panes: Option<SavedTree>,
    focus: usize,
    zoomed: bool,
    part: f32,
    /// A file or an address next to them.
    page: Option<String>,
    pin: Option<String>,
    name: Option<String>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum SavedTree {
    Pane(SavedPane),
    Cut { down: bool, part: f32, sides: Box<[SavedTree; 2]> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SavedPane {
    folder: Option<PathBuf>,
    shell: Option<Shell>,
    /// Only what `agents` knows is ever started, so the file cannot make ffs run anything else.
    agent: Option<String>,
    session: Option<String>,
    /// When the agent was started, in seconds since 1970.
    since: u64,
}

pub(super) struct Keeper {
    /// What was there when ffs started, until the first window opens.
    pub(super) old: Option<Saved>,
    written: Option<String>,
    /// Not before there was a window, and not while ffs ends.
    on: bool,
    next: Option<Instant>,
}

impl Keeper {
    pub fn new(config: &Config) -> Self {
        let read = || serde_json::from_str(&std::fs::read_to_string(Config::data_dir()?.join(FILE)).ok()?).ok();
        let old = if config.restore == Restore::Off { None } else { read() };
        Self { old, written: None, on: false, next: None }
    }
}

fn save_pane(pane: &Pane) -> SavedPane {
    let local = pane.session.blocks().current().is_some_and(|(line, _)| Agent::is_local(line));
    let agent = pane.agent().filter(|_| !local);
    let since = agent.as_ref().and_then(|agent| agent.2.duration_since(SystemTime::UNIX_EPOCH).ok());
    SavedPane {
        folder: own_folder(pane),
        shell: pane.shell.clone(),
        agent: agent.as_ref().map(|agent| agent.0.program.into()),
        session: agent.and_then(|agent| agent.1),
        since: since.map_or(0, |since| since.as_secs()),
    }
}

/// Terminals of another computer, and programs that Windows put here, cannot be started again.
fn save_tree(tree: &Tree, panes: &[Pane]) -> Option<SavedTree> {
    match tree {
        Tree::Pane(id) => {
            let pane = panes.iter().find(|pane| pane.session.id == *id)?;
            (!pane.session.peer && !pane.session.adopted).then(|| SavedTree::Pane(save_pane(pane)))
        }
        Tree::Cut { down, part, sides } => match (save_tree(&sides[0], panes), save_tree(&sides[1], panes)) {
            (Some(a), Some(b)) => Some(SavedTree::Cut { down: *down, part: *part, sides: Box::new([a, b]) }),
            (a, b) => a.or(b),
        },
    }
}

fn save_tab(tab: &Tab) -> Option<SavedTab> {
    let panes = tab.tree.as_ref().and_then(|tree| save_tree(tree, &tab.panes));
    let page = tab.preview.as_ref().map(|preview| preview.outside());
    let page = page.filter(|target| !matches!(target, Target::Changes(_))).map(|target| target.to_string());
    if panes.is_none() && page.is_none() {
        return None;
    }
    let (focus, zoomed, part) = (tab.focus, tab.zoomed, tab.part);
    Some(SavedTab { panes, focus, zoomed, part, page, pin: tab.pin.clone(), name: tab.name.clone() })
}

impl App {
    fn to_save(&self) -> Saved {
        let mut all: Vec<_> = self.windows.iter().filter(|(id, _)| self.drop_down != Some(**id)).collect();
        all.sort_by_key(|(_, win)| win.opened);
        let window = |(_, win): (&WindowId, &Win)| {
            let tabs: Vec<_> = win.tabs.iter().filter_map(save_tab).collect();
            (!tabs.is_empty()).then_some(SavedWindow { active: win.active, tabs })
        };
        Saved { windows: all.into_iter().filter_map(window).collect() }
    }

    /// Something may have changed. Returns when to look again.
    pub(super) fn keep_windows(&mut self) -> Option<Instant> {
        if !self.keeper.on || self.config.restore == Restore::Off {
            return None;
        }
        match self.keeper.next {
            Some(next) if next > Instant::now() => return Some(next),
            Some(_) => {
                self.keeper.next = None;
                self.write_windows();
            }
            None => {}
        }
        None
    }

    /// Writes it down a moment after an event, and not once for each of them.
    pub(super) fn windows_changed(&mut self) {
        if self.keeper.on {
            self.keeper.next.get_or_insert_with(|| Instant::now() + LATER);
        }
    }

    fn write_windows(&mut self) {
        let Ok(text) = serde_json::to_string(&self.to_save()) else { return };
        if self.keeper.written.as_ref() == Some(&text) {
            return;
        }
        let Some(folder) = Config::data_dir() else { return };
        // In two steps: a computer that goes off in between leaves the old one.
        let (path, next) = (folder.join(FILE), folder.join(format!("{FILE}.new")));
        let write = || {
            std::fs::create_dir_all(&folder)?;
            platform::write_private(&next, text.as_bytes())?;
            std::fs::rename(&next, &path)
        };
        match write() {
            Ok(()) => self.keeper.written = Some(text),
            Err(e) => log!("could not write down the windows: {e}"),
        }
    }

    /// ffs ends with its windows, so they are what comes back.
    pub(super) fn keep_last(&mut self) {
        if std::mem::take(&mut self.keeper.on) && self.config.restore != Restore::Off {
            self.write_windows();
        }
    }

    /// Before the first window. Returns the last one that came back.
    pub(super) fn restore(&mut self, event_loop: &ActiveEventLoop) -> Option<WindowId> {
        self.keeper.on = true;
        let saved = self.keeper.old.take()?;
        let (mut last, mut agents) = (None, Vec::new());
        for window in saved.windows {
            let Some(id) = self.new_window(event_loop, false) else { continue };
            let tabs: Vec<_> =
                window.tabs.into_iter().filter_map(|tab| self.restore_tab(id, tab, &mut agents)).collect();
            if tabs.is_empty() {
                self.windows.remove(&id);
                continue;
            }
            let Some(win) = self.windows.get_mut(&id) else { continue };
            win.tabs = tabs;
            win.layout(&self.config, &self.fonts);
            win.select_tab(window.active.min(win.tabs.len() - 1));
            trace("restored a window");
            self.present(id);
            last = Some(id);
        }
        if !agents.is_empty() {
            let proxy = self.proxy.clone();
            std::thread::spawn(move || drop(proxy.send_event(UserEvent::Resume(agents::resume(agents)))));
        }
        last
    }

    fn restore_tab(&mut self, id: WindowId, saved: SavedTab, agents: &mut Vec<Resume>) -> Option<Tab> {
        let area = self.windows.get(&id)?.area();
        let mut panes = Vec::new();
        let tree = saved.panes.and_then(|tree| self.restore_tree(id, tree, area, &mut panes, agents));
        let target =
            saved.page.and_then(|page| links::resolve(&page, None)).filter(|page| !preview::needs_program(page));
        let preview = target.map(|target| {
            self.next_session += 1;
            Preview::new(self.next_session, target, self.proxy.clone())
        });
        if panes.is_empty() && preview.is_none() {
            return None;
        }
        let focus = saved.focus.min(panes.len().saturating_sub(1));
        let part = if saved.part.is_finite() { saved.part.clamp(0.1, 0.9) } else { 0.5 };
        let zoomed = saved.zoomed && panes.len() > 1;
        Some(Tab { panes, focus, tree, zoomed, part, pin: saved.pin, name: saved.name, ..Tab::new(None, preview) })
    }

    fn restore_tree(
        &mut self,
        id: WindowId,
        tree: SavedTree,
        area: Rect,
        panes: &mut Vec<Pane>,
        agents: &mut Vec<Resume>,
    ) -> Option<Tree> {
        match tree {
            SavedTree::Pane(saved) => {
                let folder = saved.folder.filter(|folder| folder.is_dir());
                let dir = folder.clone().unwrap_or_else(|| self.config.start_folder());
                let pane = self.start_session(id, &dir, area, HashMap::new(), saved.shell)?;
                let number = pane.session.id;
                panes.push(pane);
                let agent = saved.agent.as_deref().and_then(agents::by_program);
                if let (Some(agent), Some(folder), Restore::All) = (agent, folder, self.config.restore) {
                    let session = saved.session.filter(|session| agents::is_session(session));
                    let since = SystemTime::UNIX_EPOCH + Duration::from_secs(saved.since.min(u32::MAX as u64));
                    agents.push(Resume { pane: number, agent, session, since, folder });
                }
                Some(Tree::Pane(number))
            }
            SavedTree::Cut { down, part, sides } => {
                let part = if part.is_finite() { part.clamp(0.1, 0.9) } else { 0.5 };
                let (first, second, _) = panes::cut(area, down, part);
                let [a, b] = *sides;
                let a = self.restore_tree(id, a, first, panes, agents);
                let b = self.restore_tree(id, b, second, panes, agents);
                match (a, b) {
                    (Some(a), Some(b)) => Some(Tree::Cut { down, part, sides: Box::new([a, b]) }),
                    (a, b) => a.or(b),
                }
            }
        }
    }

    /// The agents go on where they were.
    pub(super) fn resume_agents(&mut self, lines: Vec<(u64, String)>) {
        let mut done = HashSet::new();
        for (session, line) in lines {
            let Some((id, i, j)) = self.find(session).filter(|_| done.insert(session)) else { continue };
            if let Some(win) = self.windows.get_mut(&id) {
                win.tabs[i].panes[j].start_with(Some(line));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_written_down_is_read_again() {
        let pane = |folder: &str| {
            SavedTree::Pane(SavedPane {
                folder: Some(folder.into()),
                shell: Some(Shell { program: "bash".into(), args: vec!["-l".into()] }),
                agent: Some("claude".into()),
                session: None,
                since: 7,
            })
        };
        let panes = SavedTree::Cut { down: true, part: 0.25, sides: Box::new([pane("/a b"), pane("/ü")]) };
        let page = Some("https://a.b".into());
        let tab = SavedTab { panes: Some(panes), focus: 1, zoomed: false, part: 0.5, page, pin: None, name: None };
        let saved = Saved { windows: vec![SavedWindow { active: 0, tabs: vec![tab] }] };
        assert_eq!((saved.tab_in(Path::new("/ü/")), saved.tab_in(Path::new("/a"))), (Some(0), None));
        let text = serde_json::to_string(&saved).unwrap();
        assert_eq!(serde_json::from_str::<Saved>(&text).unwrap(), saved);
        assert!(serde_json::from_str::<Saved>("{\"windows\":[{}]}").is_err());
    }
}
