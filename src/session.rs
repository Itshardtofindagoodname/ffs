use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use alacritty_terminal::event::{Event as TermEvent, EventListener, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config as TermConfig, Term, TermMode};
use alacritty_terminal::tty;
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;
use crate::blocks::Blocks;
use crate::config::{Config, TabLabel};
use crate::font::Cell;
use crate::marks::{Guest, Mark};
use crate::pictures::{self, Pictures};
use crate::prompt;
use crate::pty::{self, Msg};
use crate::remote::stream::Tap;
use crate::shell::{self, Launch};

#[derive(Debug)]
pub enum ShellEvent {
    Prompt {
        folder: PathBuf,
        branch: Option<String>,
    },
    /// The prompt of a shell on a server, in this folder there.
    Away(String),
    Started,
    /// `away` if it ran on a server.
    Done {
        command: String,
        took: Duration,
        failed: bool,
        away: bool,
    },
    Message(String),
}

#[derive(Clone)]
pub struct Listener {
    id: u64,
    proxy: EventLoopProxy<UserEvent>,
}

impl EventListener for Listener {
    fn send_event(&self, event: TermEvent) {
        let _ = self.proxy.send_event(UserEvent::Term(self.id, event));
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridSize {
    pub cols: usize,
    pub lines: usize,
}

impl GridSize {
    pub fn window_size(self, cell: Cell) -> WindowSize {
        let (cell_width, cell_height) = pictures::unit(cell);
        WindowSize {
            num_lines: self.lines as u16,
            num_cols: self.cols as u16,
            cell_width: cell_width as u16,
            cell_height: cell_height as u16,
        }
    }
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.lines
    }
    fn screen_lines(&self) -> usize {
        self.lines
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

pub struct Session {
    pub id: u64,
    pub term: Arc<FairMutex<Term<Listener>>>,
    /// For phones that watch it.
    pub tap: Arc<Tap>,
    blocks: Arc<Mutex<Blocks>>,
    /// What programs have shown.
    pictures: Arc<Mutex<Pictures>>,
    pub pty: pty::Handle,
    pub shell: String,
    pub marked: bool,
    pub title: String,
    pub folder: Option<PathBuf>,
    pub branch: Option<String>,
    pub took: Option<Duration>,
    /// It runs on another computer, which has the size and answers what programs ask.
    pub peer: bool,
    /// The folder on the server where `ffs ssh` is, while it is there.
    pub away: Option<String>,
    /// The key for the marks from there.
    pub guest: Guest,
    /// Its shell, if that runs on this computer.
    pub pid: Option<u32>,
    /// Windows started the program and put it here.
    pub adopted: bool,
}

impl Session {
    pub fn start(
        id: u64,
        config: &Config,
        dir: &Path,
        size: GridSize,
        cell: Cell,
        mut env: HashMap<String, String>,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<Self, String> {
        let launch = Launch::new(config);
        let (name, has_marks, key) = (launch.name(), launch.marked, launch.key);
        env.insert("TERM_PROGRAM".into(), "ffs".into());
        env.insert("TERM_PROGRAM_VERSION".into(), env!("CARGO_PKG_VERSION").into());
        env.insert("FFS_SESSION".into(), id.to_string());
        if let Ok(instance) = std::env::var("FFS_INSTANCE") {
            env.insert("FFS_INSTANCE".into(), instance);
        }
        env.insert("COLORTERM".into(), "truecolor".into());
        if cfg!(unix) {
            env.insert("TERM".into(), "xterm-256color".into());
        }
        if cfg!(target_os = "linux") {
            env.insert("TERM".into(), shell::term(Path::new("/")).into());
        }
        env.extend(launch.env);
        if let Ok(exe) = std::env::current_exe() {
            let name = env.keys().find(|k| k.eq_ignore_ascii_case("PATH")).cloned().unwrap_or("PATH".into());
            let path = env.get(&name).cloned().or_else(|| std::env::var("PATH").ok()).unwrap_or_default();
            let folders = std::env::split_paths(&path).chain(exe.parent().map(Path::to_owned));
            if let Ok(path) = std::env::join_paths(folders) {
                env.insert(name, path.to_string_lossy().into_owned());
            }
            env.insert("FFS_EXE".into(), exe.to_string_lossy().into_owned());
            if let Some(told) = prompt::told() {
                env.insert("FFS_PROMPT".into(), told.to_string_lossy().into_owned());
            }
        }
        let options = tty::Options {
            shell: Some(tty::Shell::new(launch.program, launch.args)),
            working_directory: dir.is_dir().then(|| dir.to_owned()),
            env,
            #[cfg(windows)]
            escape_args: true,
            ..Default::default()
        };
        let listener = Listener { id, proxy: proxy.clone() };
        let term = Arc::new(FairMutex::new(Term::new(term_config(config), &size, listener)));
        let pty = tty::new(&options, size.window_size(cell), id).map_err(|e| format!("Could not start {name}: {e}"))?;
        #[cfg(windows)]
        let pid = pty.child_watcher().pid().map(Into::into);
        #[cfg(not(windows))]
        let pid = Some(pty.child().id());
        let guest = Guest::default();
        let source = pty::Source::Shell(pty, key, guest.clone());
        let mut session = Self::attach(id, name, has_marks, term, proxy, source)?;
        (session.guest, session.pid) = (guest, pid);
        session.pictures().unit = pictures::unit(cell);
        Ok(session)
    }

    /// For a program that Windows started and wants shown.
    #[cfg(windows)]
    pub fn adopt(
        id: u64,
        config: &Config,
        size: GridSize,
        cell: Cell,
        proxy: EventLoopProxy<UserEvent>,
        guest: crate::handoff::Guest,
    ) -> Result<Self, String> {
        let listener = Listener { id, proxy: proxy.clone() };
        let term = Arc::new(FairMutex::new(Term::new(term_config(config), &size, listener)));
        let name = std::path::Path::new(&guest.title).file_stem().map(|n| n.to_string_lossy().into_owned());
        let name = name.filter(|n| !n.is_empty()).unwrap_or("program".into());
        let mut session = Self::attach(id, name, false, term, proxy, pty::Source::Guest(guest.pipes))?;
        session.adopted = true;
        session.pty.send(Msg::Resize(size.window_size(cell)));
        Ok(session)
    }

    /// A session of another computer.
    pub fn join(
        id: u64,
        config: &Config,
        size: GridSize,
        cell: Cell,
        proxy: EventLoopProxy<UserEvent>,
        peer: crate::remote::peer::Peer,
    ) -> Result<Self, String> {
        let listener = Listener { id, proxy: proxy.clone() };
        let term = Arc::new(FairMutex::new(Term::new(term_config(config), &size, listener)));
        let (computer, title) = (peer.computer.name.clone(), peer.name.clone());
        let mut session = Self::attach(id, computer, false, term, proxy, pty::Source::Peer(Box::new(peer)))?;
        (session.peer, session.title) = (true, title);
        session.pty.send(Msg::Resize(size.window_size(cell)));
        Ok(session)
    }

    /// The other computer may have made it smaller than its place here.
    pub fn grid(&self) -> GridSize {
        let term = self.term.lock();
        GridSize { cols: term.columns(), lines: term.screen_lines() }
    }

    fn attach(
        id: u64,
        name: String,
        has_marks: bool,
        term: Arc<FairMutex<Term<Listener>>>,
        proxy: EventLoopProxy<UserEvent>,
        source: pty::Source,
    ) -> Result<Self, String> {
        let listener = Listener { id, proxy: proxy.clone() };
        let blocks = Arc::new(Mutex::new(Blocks::default()));
        let marked = blocks.clone();
        let pictures = Arc::new(Mutex::new(Pictures::new((10.0, 20.0))));
        let (shown, answers) = (pictures.clone(), listener.clone());
        let send = move |event| drop(proxy.send_event(UserEvent::Shell(id, event)));
        let send_prompt = send.clone();
        let (mut folder, mut away): (Option<PathBuf>, Option<String>) = (None, None);
        let mut left = false;
        let at_prompt = Arc::new(Mutex::new(None));
        let prompted = at_prompt.clone();
        let on_mark = move |mark: Mark, term: &mut Term<Listener>| {
            match &mark {
                Mark::Picture(body) => {
                    let (print, answer) = lock(&shown).take(body, term);
                    answer.into_iter().for_each(|answer| answers.send_event(TermEvent::PtyWrite(answer)));
                    return print;
                }
                Mark::CellSize => {
                    let (w, h) = lock(&shown).unit;
                    answers.send_event(TermEvent::PtyWrite(format!("\x1b[6;{h:.0};{w:.0}t")));
                    return None;
                }
                _ => {}
            }
            // The command that led to a server has done its work, what follows are blocks of their own.
            let arrived = (mark == Mark::Away(None)).then_some(Mark::Done(Some(0)));
            if let Some(block) = lock(&marked).apply(arrived.as_ref().unwrap_or(&mark), term) {
                let (command, took) = (block.command.clone(), block.took.unwrap_or_default());
                send(ShellEvent::Done { command, took, failed: block.failed(), away: away.is_some() || left });
            }
            match mark {
                Mark::Folder(path) => folder = Some(path),
                Mark::Away(there) => away = there.or(away.take()).or(Some(String::new())),
                // The last command there was the one that left.
                Mark::Back => left = away.take().is_some(),
                Mark::Prompt if away.is_some() => send(ShellEvent::Away(away.clone().unwrap_or_default())),
                Mark::Prompt => {
                    left = false;
                    *lock(&at_prompt) = folder.clone();
                }
                Mark::Message(text) => send(ShellEvent::Message(text)),
                Mark::Run(_) => send(ShellEvent::Started),
                _ => {}
            }
            None
        };
        let (printed, printed_term) = (blocks.clone(), term.clone());
        let after_turn = move || {
            let restoring = lock(&printed).restoring();
            if restoring {
                let mut term = printed_term.lock();
                lock(&printed).restore(&mut term);
            }
            let folder = lock(&prompted).take();
            if let Some(folder) = folder {
                let branch = shell::branch(&folder);
                send_prompt(ShellEvent::Prompt { folder, branch });
            }
        };
        let tap = Arc::new(Tap::default());
        let pty = pty::spawn(source, term.clone(), tap.clone(), listener, on_mark, after_turn)
            .map_err(|e| format!("Could not read from {name}: {e}"))?;
        Ok(Self {
            id,
            term,
            tap,
            blocks,
            pictures,
            pty,
            shell: name,
            marked: has_marks,
            title: String::new(),
            folder: None,
            branch: None,
            took: None,
            peer: false,
            away: None,
            guest: Guest::default(),
            pid: None,
            adopted: false,
        })
    }

    pub fn blocks(&self) -> MutexGuard<'_, Blocks> {
        lock(&self.blocks)
    }

    pub fn pictures(&self) -> MutexGuard<'_, Pictures> {
        lock(&self.pictures)
    }

    pub fn write(&self, bytes: Vec<u8>) {
        self.pty.send(Msg::Input(bytes));
    }

    pub fn resize(&self, size: GridSize, cell: Cell) {
        self.pictures().unit = pictures::unit(cell);
        if self.peer {
            return self.pty.send(Msg::Resize(size.window_size(cell)));
        }
        let mut term = self.term.lock();
        if cfg!(windows) && !term.mode().contains(TermMode::ALT_SCREEN) {
            resize_like_conpty(&mut term, size);
        } else {
            term.resize(size);
        }
        self.blocks().keep(&mut term);
        self.tap.resized();
        drop(term);
        self.pty.send(Msg::Resize(size.window_size(cell)));
    }

    pub fn configure(&self, config: &Config) {
        self.term.lock().set_options(term_config(config));
    }

    pub fn label(&self) -> String {
        self.name(TabLabel::Both)
    }

    pub fn name(&self, what: TabLabel) -> String {
        let titled = !self.title.is_empty() && self.title != self.shell;
        if self.peer && titled {
            return format!("{} · {}", self.title, self.shell);
        }
        if titled && (self.folder.is_none() || self.blocks().running()) {
            return self.title.clone();
        }
        match self.folder_name().filter(|_| what != TabLabel::Shell) {
            None => self.shell.clone(),
            Some(name) if what == TabLabel::Folder => name,
            Some(name) => format!("{name} · {}", self.shell),
        }
    }

    pub fn folder_name(&self) -> Option<String> {
        let folder = self.folder.as_ref()?;
        let name = match folder.file_name() {
            _ if Some(folder) == dirs::home_dir().as_ref() => "~".into(),
            Some(name) => name.to_string_lossy(),
            None => folder.to_string_lossy(),
        };
        Some(name.into_owned())
    }

    /// What the name of a tab leaves out.
    pub fn about(&self, name: &str) -> String {
        let parts = [self.folder_name(), Some(self.shell.clone()), self.branch.clone()];
        let new = parts.into_iter().flatten().filter(|part| !name.split(" · ").any(|n| n == part));
        new.take(2).collect::<Vec<_>>().join(" · ")
    }

    /// Whether its files are on another computer, so that those with the same names here are others.
    pub fn elsewhere(&self) -> bool {
        self.peer || self.away.is_some()
    }

    /// The name of the shell and the folder it is in.
    pub fn place(&self) -> (String, String) {
        if let Some(away) = &self.away {
            return ("ssh".into(), away.clone());
        }
        let Some(folder) = &self.folder else { return (self.label(), String::new()) };
        let path = match dirs::home_dir().and_then(|home| Some(folder.strip_prefix(home).ok()?.to_owned())) {
            Some(rest) if rest.as_os_str().is_empty() => "~".into(),
            Some(rest) => Path::new("~").join(rest),
            None => folder.clone(),
        };
        let path = path.display().to_string();
        (self.shell.clone(), if cfg!(windows) { path.replace('/', "\\") } else { path })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.pty.send(Msg::Stop);
        self.tap.close();
    }
}

/// ConPTY knows nothing of the scrollback: it wraps the screen again, keeps its first line at the top if everything
/// fits, and then repaints. Lines would be lost or appear twice if ours were not in the same place.
fn resize_like_conpty<T: EventListener>(term: &mut Term<T>, size: GridSize) {
    let starts = |term: &Term<T>, line: i32| {
        let last = Column(term.columns() - 1);
        line <= term.topmost_line().0 || !term.grid()[Line(line - 1)][last].flags.contains(Flags::WRAPLINE)
    };
    let cursor = term.grid().cursor.point.line.0;
    let count = 1 + (1..=cursor).filter(|&line| starts(term, line)).count();
    let blank = |line: i32| pictures::blank(&term.grid()[Line(line)]);
    let used = (cursor + 1..term.screen_lines() as i32).rev().find(|&line| !blank(line)).unwrap_or(cursor) + 1;
    if size.cols != term.columns() {
        // Without the empty lines below, or wrapping would push the first lines out.
        for cols in [term.columns(), size.cols] {
            term.resize(GridSize { cols, lines: used as usize });
        }
    }
    term.resize(size);
    let cursor = term.grid().cursor.point.line.0;
    let first = (term.topmost_line().0..=cursor).rev().filter(|&line| starts(term, line)).nth(count - 1);
    if let Some(first @ 1..) = first {
        let screen = Line(0)..Line(size.lines as i32);
        term.grid_mut().scroll_up(&screen, first as usize);
        term.grid_mut().cursor.point.line -= first as usize;
    }
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn term_config(config: &Config) -> TermConfig {
    TermConfig {
        scrolling_history: config.scrollback,
        default_cursor_style: config.cursor.style(),
        kitty_keyboard: true,
        ..Default::default()
    }
}

pub fn start_dir() -> PathBuf {
    let usual = || Config::load().unwrap_or_default().start_folder();
    let Ok(dir) = std::env::current_dir() else { return usual() };
    let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_owned));
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from);
    let from_launcher =
        dir.parent().is_none() || Some(&dir) == exe_dir.as_ref() || windows.is_some_and(|w| dir.starts_with(w));
    if from_launcher { usual() } else { dir }
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::index::Point;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    use super::*;

    fn screen(term: &Term<VoidListener>) -> Vec<String> {
        let text = term
            .bounds_to_string(Point::new(Line(0), Column(0)), Point::new(term.bottommost_line(), term.last_column()));
        text.trim_end().lines().map(str::to_owned).collect()
    }

    #[test]
    fn the_screen_starts_with_the_same_line_after_a_resize() {
        let mut term = Term::new(TermConfig::default(), &GridSize { cols: 20, lines: 6 }, VoidListener);
        let text = "old 1\r\nold 2\r\nold 3 old 3 old 3 old 3\r\n\x1b[2J\x1b[Hfirst\r\na longer line of text\r\n> ";
        Processor::<StdSyncHandler>::new().advance(&mut term, text.as_bytes());
        let before = (screen(&term), term.history_size());
        assert_eq!(before.0[0], "first");
        for (cols, lines) in [(12, 6), (20, 6), (40, 9), (20, 9), (12, 5), (40, 12), (20, 6)] {
            resize_like_conpty(&mut term, GridSize { cols, lines });
            let now = screen(&term);
            assert_eq!(now[0], "first", "{cols}x{lines}: {now:?}");
            assert!(now.last().unwrap().starts_with('>'), "{cols}x{lines}: {now:?}");
            assert_eq!(term.grid()[term.grid().cursor.point.line][Column(0)].c, '>', "{cols}x{lines}");
        }
        assert_eq!((screen(&term), term.history_size()), before);
    }

    #[cfg(windows)]
    #[test]
    fn typing_works_after_a_pane_was_narrower_than_the_prompt() {
        let [wide, narrow] = [100, 18].map(|cols| GridSize { cols, lines: 20 });
        let cell = |g: GridSize| WindowSize {
            num_lines: g.lines as u16,
            num_cols: g.cols as u16,
            cell_width: 10,
            cell_height: 20,
        };
        // The profile of whoever runs this must not matter.
        let config = Config {
            shell: Some(crate::config::Shell { program: "powershell".into(), args: vec!["-NoProfile".into()] }),
            ..Config::default()
        };
        let mut launch = Launch::new(&config);
        launch.env.remove("FFS_SETTINGS");
        let options = tty::Options {
            shell: Some(tty::Shell::new(launch.program, launch.args)),
            working_directory: Some(std::env::temp_dir()),
            env: launch.env,
            escape_args: true,
            ..Default::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(TermConfig::default(), &wide, VoidListener)));
        let blocks = Arc::new(Mutex::new(Blocks::default()));
        let marked = blocks.clone();
        let on_mark = move |mark: Mark, term: &mut Term<VoidListener>| {
            lock(&marked).apply(&mark, term);
            None
        };
        let source = pty::Source::Shell(tty::new(&options, cell(wide), 0).unwrap(), launch.key, Guest::default());
        let shell = pty::spawn(source, term.clone(), Arc::default(), VoidListener, on_mark, || {}).unwrap();
        let wait = |what: &dyn Fn() -> bool| {
            let start = std::time::Instant::now();
            while !what() && start.elapsed() < Duration::from_secs(30) {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(what(), "{:#?}", screen(&term.lock()));
        };
        let shows = |text: &str| screen(&term.lock()).concat().contains(text);
        wait(&|| lock(&blocks).at_prompt());
        for (size, typed) in [(narrow, "PS> q"), (wide, "PS> qq")] {
            resize_like_conpty(&mut term.lock(), size);
            shell.send(Msg::Resize(cell(size)));
            std::thread::sleep(Duration::from_millis(500));
            shell.send(Msg::Input(b"q".to_vec()));
            wait(&|| shows(typed));
        }
        shell.send(Msg::Stop);
    }
}
