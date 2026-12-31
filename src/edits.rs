//! What an AI agent changes in the files of its folder, as a diff that is shown next to it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use notify::{RecursiveMode, Watcher};
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;

/// Written by programs, not by the agent. Without git nothing else says so.
const SKIPPED: [&str; 11] =
    [".git", "node_modules", "target", "dist", "build", ".next", ".venv", "venv", "__pycache__", ".gradle", ".cache"];
/// Larger files are not compared.
const LARGEST: u64 = 1024 * 1024;
/// How much is remembered of files that git does not know.
const MOST_KEPT: usize = 64 * 1024 * 1024;
const MOST_FILES: usize = 20_000;
/// Files and lines in the list.
const MOST_SHOWN: usize = 60;
const MOST_LINES: usize = 600;
const AROUND: usize = 3;
/// An agent often writes several files at once.
const SETTLE: Duration = Duration::from_millis(150);
/// A folder that never rests is looked at from time to time.
const PATIENCE: Duration = Duration::from_millis(1000);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Same,
    Added,
    Removed,
    /// Lines between this one and the one before are left out.
    Gap,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub kind: Kind,
    pub number: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub path: PathBuf,
    /// From the folder of the agent.
    pub name: String,
    pub what: &'static str,
    pub added: usize,
    pub removed: usize,
    pub lines: Vec<Line>,
}

/// The files that one run of an agent has changed, the newest first.
#[derive(Debug, Clone)]
pub struct Changes {
    pub folder: PathBuf,
    list: Arc<Mutex<Vec<Change>>>,
}

impl PartialEq for Changes {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.list, &other.list)
    }
}

impl Changes {
    pub fn list(&self) -> MutexGuard<'_, Vec<Change>> {
        self.list.lock().unwrap_or_else(|e| e.into_inner())
    }
}

enum Message {
    Paths(Vec<PathBuf>),
    /// The system could not keep up.
    Missed,
    Stop,
}

/// Follows a folder while an agent runs in it.
pub struct Edits {
    pub changes: Changes,
    /// The user has closed the list, so it does not open by itself again.
    pub closed: bool,
    /// The agent has ended.
    pub over: bool,
    stop: Sender<Message>,
}

impl Drop for Edits {
    fn drop(&mut self) {
        self.end();
    }
}

impl Edits {
    /// What was changed can still be looked at.
    pub fn end(&mut self) {
        self.over = true;
        let _ = self.stop.send(Message::Stop);
    }

    /// Remembers how the files are now. None for folders that are not a project, like the one of the user.
    pub fn follow(session: u64, folder: &Path, proxy: EventLoopProxy<UserEvent>) -> Option<Self> {
        let folder = folder.to_owned();
        if folder.parent().is_none() || dirs::home_dir().is_some_and(|home| home.starts_with(&folder)) {
            return None;
        }
        let (stop, messages) = channel();
        let changes = Changes { folder: folder.clone(), list: Arc::default() };
        let (ours, send) = (changes.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut told = |documents| proxy.send_event(UserEvent::Edited(session, documents)).is_ok();
            if let Err(e) = run(&ours, send, &messages, &mut told) {
                log!("cannot follow what the agent changes: {e}");
            }
        });
        Some(Self { changes, closed: false, over: false, stop })
    }
}

/// `told` gets the documents among what has changed.
fn run(
    changes: &Changes,
    send: Sender<Message>,
    messages: &Receiver<Message>,
    told: &mut dyn FnMut(Vec<PathBuf>) -> bool,
) -> Result<(), String> {
    let git = top(&changes.folder);
    let root = git.clone().unwrap_or_else(|| changes.folder.clone());
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else { return };
        if event.need_rescan() {
            let _ = send.send(Message::Missed);
        } else if !event.kind.is_access() {
            let _ = send.send(Message::Paths(event.paths));
        }
    })
    .map_err(|e| e.to_string())?;
    // Linux watches every folder on its own, and those of packages can be too many.
    let whole = cfg!(any(windows, target_os = "macos"));
    if whole {
        watcher.watch(&root, RecursiveMode::Recursive).map_err(|e| e.to_string())?;
    } else {
        watcher.watch(&root, RecursiveMode::NonRecursive).map_err(|e| e.to_string())?;
        walk(&root, &mut |path, folder| {
            if folder {
                let _ = watcher.watch(path, RecursiveMode::NonRecursive);
            }
        });
    }
    let mut before = Before::now(&root, git.is_some());
    loop {
        let mut paths = BTreeSet::new();
        let mut missed = false;
        let mut note = |message| {
            match message {
                Message::Paths(new) => paths.extend(new),
                Message::Missed => missed = true,
                Message::Stop => return false,
            }
            true
        };
        let Ok(first) = messages.recv() else { return Ok(()) };
        let mut more = note(first);
        let since = Instant::now();
        while more && since.elapsed() < PATIENCE {
            let Ok(message) = messages.recv_timeout(SETTLE) else { break };
            more = note(message);
        }
        if missed {
            paths.extend(before.dirty());
        }
        let mut wanted: Vec<PathBuf> = paths.into_iter().filter(|p| !skipped(p, &root)).collect();
        if !whole {
            for folder in wanted.clone().iter().filter(|p| p.is_dir()) {
                let _ = watcher.watch(folder, RecursiveMode::NonRecursive);
                // Files may have come before the watcher.
                walk(folder, &mut |path, is_folder| {
                    if is_folder {
                        let _ = watcher.watch(path, RecursiveMode::NonRecursive);
                    } else {
                        wanted.push(path.to_owned());
                    }
                });
            }
        }
        wanted.retain(|p| !p.is_dir());
        before.drop_ignored(&mut wanted);
        let mut documents = Vec::new();
        let mut any = false;
        for path in wanted {
            let (was, new) = (before.text(&path), read(&path));
            let mut list = changes.list();
            let old = list.iter().position(|c| c.path == path).map(|i| list.remove(i));
            let change = change(&path, &changes.folder, was, &new);
            if change == old {
                // Only touched, so it stays where it was.
                list.extend(old);
                continue;
            }
            any = true;
            if let Some(change) = change {
                list.insert(0, change);
                list.truncate(MOST_SHOWN);
            }
            drop(list);
            if path.is_file() && is_document(&path) {
                documents.push(path);
            }
        }
        if any && !told(documents) || !more {
            return Ok(());
        }
    }
}

/// What people read rather than run.
fn is_document(path: &Path) -> bool {
    let kind = crate::preview::extension(path);
    matches!(
        kind.as_str(),
        "md" | "markdown" | "html" | "htm" | "pdf" | "svg" | "png" | "jpg" | "jpeg" | "gif" | "webp"
    )
}

fn skipped(path: &Path, root: &Path) -> bool {
    let inside = path.strip_prefix(root).unwrap_or(path);
    inside.iter().any(|part| SKIPPED.iter().any(|name| part == *name))
}

/// Everything below a folder that is worth a look, `true` for folders.
fn walk(folder: &Path, each: &mut dyn FnMut(&Path, bool)) {
    let mut waiting = vec![folder.to_owned()];
    let mut count = 0;
    while let Some(folder) = waiting.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            count += 1;
            // Links could go around in circles.
            let Some(kind) = entry.file_type().ok().filter(|k| !k.is_symlink() && count < MOST_FILES) else { continue };
            let path = entry.path();
            if !SKIPPED.iter().any(|name| entry.file_name() == *name) {
                each(&path, kind.is_dir());
                if kind.is_dir() {
                    waiting.push(path);
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Text {
    None,
    Is(String),
    /// Too large, no text, or never seen.
    Unknown,
}

fn read(path: &Path) -> Text {
    match std::fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Text::None,
        Ok(about) if about.is_file() && about.len() <= LARGEST => std::fs::read(path).map_or(Text::Unknown, text),
        _ => Text::Unknown,
    }
}

fn text(bytes: Vec<u8>) -> Text {
    if bytes.contains(&0) { Text::Unknown } else { Text::Is(String::from_utf8_lossy(&bytes).into_owned()) }
}

/// How the files were when the agent began.
struct Before {
    root: PathBuf,
    /// The commit that has all files that are not in `kept`. Empty if there is none yet.
    commit: Option<String>,
    kept: HashMap<PathBuf, Text>,
    /// Not everything could be looked at.
    gaps: bool,
}

fn git(folder: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(folder).stdin(Stdio::null()).stderr(Stdio::null());
    // The agent may use git at the same time.
    command.env("GIT_OPTIONAL_LOCKS", "0");
    // Nobody asked for this, so nothing that the settings of the folder name may start, see also `runs_programs`.
    command.args(["-c", "core.fsmonitor=false"]).env("GIT_NO_LAZY_FETCH", "1").env("GIT_ALLOW_PROTOCOL", "none");
    crate::platform::no_window(&mut command);
    command
}

fn ask(command: &mut Command) -> Option<Vec<u8>> {
    command.output().ok().filter(|done| done.status.success()).map(|done| done.stdout)
}

/// Whether the settings of the folder itself, not those of the user, name programs that git starts to read files.
fn runs_programs(folder: &Path) -> bool {
    let mut command = git(folder);
    command.args(["config", "--show-scope", "--name-only", "--get-regexp", r"^filter\."]);
    let Ok(done) = command.output() else { return true };
    let theirs = |line: &str| line.starts_with("local") || line.starts_with("worktree");
    // 1 means that there are none.
    !matches!(done.status.code(), Some(0 | 1)) || String::from_utf8_lossy(&done.stdout).lines().any(theirs)
}

fn top(folder: &Path) -> Option<PathBuf> {
    let up = ask(git(folder).args(["rev-parse", "--show-cdup"]))?;
    if runs_programs(folder) {
        return None;
    }
    let up = String::from_utf8_lossy(&up).trim().to_owned();
    // Not `--show-toplevel`: it follows links, and then no path is inside of it.
    let mut top = folder;
    for _ in up.split('/').filter(|part| *part == "..") {
        top = top.parent()?;
    }
    Some(top.to_owned())
}

/// The path of a file as git writes it.
fn in_git(path: &Path, root: &Path) -> Option<String> {
    Some(path.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/"))
}

impl Before {
    fn now(root: &Path, in_git: bool) -> Self {
        let mut before = Self { root: root.to_owned(), commit: None, kept: HashMap::new(), gaps: false };
        let mut files = Vec::new();
        if in_git {
            let head = ask(git(root).args(["rev-parse", "--verify", "-q", "HEAD"])).unwrap_or_default();
            before.commit = Some(String::from_utf8_lossy(&head).trim().to_owned());
            files = before.dirty();
        } else {
            walk(root, &mut |path, folder| {
                if !folder {
                    files.push(path.to_owned());
                }
            });
            before.gaps = files.len() >= MOST_FILES / 2;
        }
        let mut room = MOST_KEPT;
        for path in files {
            let mut text = if room == 0 { Text::Unknown } else { read(&path) };
            if let Text::Is(is) = &text {
                match room.checked_sub(is.len()) {
                    Some(rest) => room = rest,
                    None => (room, text) = (0, Text::Unknown),
                }
            }
            before.kept.insert(path, text);
        }
        before
    }

    /// The files that are not as in the last commit, with new ones.
    fn dirty(&self) -> Vec<PathBuf> {
        let list = ask(git(&self.root).args([
            "status",
            "--porcelain",
            "-z",
            "--no-renames",
            "-uall",
            "--ignore-submodules=all",
        ]));
        let list = String::from_utf8_lossy(&list.unwrap_or_default()).into_owned();
        list.split('\0').filter_map(|line| line.get(3..)).map(|name| self.root.join(native(name))).collect()
    }

    fn text(&mut self, path: &Path) -> Text {
        if let Some(text) = self.kept.get(path) {
            return text.clone();
        }
        let found = match &self.commit {
            Some(commit) if !commit.is_empty() => in_git(path, &self.root).and_then(|name| {
                // The same changes to a file as in the folder, like other ends of lines.
                ask(git(&self.root).args(["cat-file", "--filters"]).arg(format!("{commit}:{name}")))
            }),
            _ => None,
        };
        let text = match found {
            Some(bytes) if bytes.len() as u64 > LARGEST => Text::Unknown,
            Some(bytes) => text(bytes),
            None if self.gaps => Text::Unknown,
            None => Text::None,
        };
        self.kept.insert(path.to_owned(), text.clone());
        text
    }

    fn drop_ignored(&self, paths: &mut Vec<PathBuf>) {
        if self.commit.is_none() || paths.is_empty() {
            return;
        }
        let names: Vec<String> = paths.iter().filter_map(|p| in_git(p, &self.root)).collect();
        let mut command = git(&self.root);
        command.args(["check-ignore", "-z", "--stdin"]).stdin(Stdio::piped()).stdout(Stdio::piped());
        let Ok(mut child) = command.spawn() else { return };
        let input = child.stdin.take();
        // On another thread, because git answers before it has read everything.
        std::thread::spawn(move || {
            input.map(|mut input| std::io::Write::write_all(&mut input, names.join("\0").as_bytes()))
        });
        let Ok(done) = child.wait_with_output() else { return };
        let ignored = String::from_utf8_lossy(&done.stdout).into_owned();
        let ignored: HashSet<PathBuf> = ignored.split('\0').map(|name| self.root.join(native(name))).collect();
        paths.retain(|p| !ignored.contains(p));
    }
}

fn native(name: &str) -> String {
    if cfg!(windows) { name.replace('/', "\\") } else { name.to_owned() }
}

fn change(path: &Path, folder: &Path, was: Text, new: &Text) -> Option<Change> {
    let what = match (&was, new) {
        (Text::None, Text::None) => return None,
        (Text::None, _) => "new",
        (_, Text::None) => "deleted",
        _ => "",
    };
    let lines = match (&was, new) {
        (Text::Unknown, _) | (_, Text::Unknown) => Vec::new(),
        (was, new) => {
            let of = |text: &Text| if let Text::Is(text) = text { text.clone() } else { String::new() };
            let lines = diff(&of(was), &of(new));
            if lines.is_empty() && what.is_empty() {
                return None;
            }
            lines
        }
    };
    let count = |kind| lines.iter().filter(|l| l.kind == kind).count();
    let (added, removed) = (count(Kind::Added), count(Kind::Removed));
    let name = path.strip_prefix(folder).unwrap_or(path).to_string_lossy().replace('\\', "/");
    Some(Change { path: path.to_owned(), name, what, added, removed, lines })
}

/// The lines that are different, with some around them.
pub fn diff(was: &str, new: &str) -> Vec<Line> {
    let (was, new): (Vec<&str>, Vec<&str>) = (was.lines().collect(), new.lines().collect());
    let start = was.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let end = was[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (a, b) = (&was[start..was.len() - end], &new[start..new.len() - end]);
    if a.is_empty() && b.is_empty() {
        return Vec::new();
    }
    let line = |kind, number: usize, text: &str| Line { kind, number, text: text.replace('\t', "    ") };
    let mut all: Vec<Line> = (0..start).map(|i| line(Kind::Same, i + 1, new[i])).collect();
    // How many lines the rest of both has in common, from every place in them.
    // shortcut: very large changes are shown as all old lines, then all new ones
    let common = (a.len() * b.len() <= 4_000_000).then(|| {
        let wide = b.len() + 1;
        let mut common = vec![0u32; (a.len() + 1) * wide];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                common[i * wide + j] = if a[i] == b[j] {
                    common[(i + 1) * wide + j + 1] + 1
                } else {
                    common[(i + 1) * wide + j].max(common[i * wide + j + 1])
                };
            }
        }
        move |i: usize, j: usize| common[i * wide + j]
    });
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let same = common.is_some() && i < a.len() && j < b.len() && a[i] == b[j];
        let old = i < a.len() && (j == b.len() || common.as_ref().is_none_or(|c| c(i + 1, j) >= c(i, j + 1)));
        if same {
            all.push(line(Kind::Same, start + j + 1, b[j]));
            (i, j) = (i + 1, j + 1);
        } else if old {
            all.push(line(Kind::Removed, start + i + 1, a[i]));
            i += 1;
        } else {
            all.push(line(Kind::Added, start + j + 1, b[j]));
            j += 1;
        }
    }
    all.extend((new.len() - end..new.len()).map(|i| line(Kind::Same, i + 1, new[i])));

    let mut near = vec![false; all.len()];
    for (i, _) in all.iter().enumerate().filter(|(_, l)| l.kind != Kind::Same) {
        near[i.saturating_sub(AROUND)..(i + AROUND + 1).min(all.len())].fill(true);
    }
    let mut shown: Vec<Line> = Vec::new();
    let mut left_out = false;
    for (line, near) in all.into_iter().zip(near) {
        if near {
            if std::mem::take(&mut left_out) && !shown.is_empty() {
                shown.push(Line { kind: Kind::Gap, number: 0, text: String::new() });
            }
            shown.push(line);
        } else {
            left_out = true;
        }
    }
    shown
}

/// The part of a long diff that is shown, and how many lines that leaves out.
pub fn cut(lines: &[Line]) -> (&[Line], usize) {
    let most = lines.len().min(MOST_LINES);
    (&lines[..most], lines.len() - most)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn short(was: &str, new: &str) -> String {
        let sign = |line: &Line| match line.kind {
            Kind::Same => format!(" {}{}", line.number, line.text),
            Kind::Added => format!("+{}{}", line.number, line.text),
            Kind::Removed => format!("-{}{}", line.number, line.text),
            Kind::Gap => "~".into(),
        };
        diff(was, new).iter().map(sign).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_diff_has_what_changed_and_what_is_around_it() {
        assert_eq!(short("a\nb\nc", "a\nx\nc\nd"), " 1a -2b +2x  3c +4d");
        assert_eq!(short("a\r\nb\r\n", "a\nb\n"), "", "only the ends of lines");
        assert_eq!(short("", "a\n"), "+1a");
        assert_eq!(short("a\n", ""), "-1a");
        let was: Vec<String> = (1..=30).map(|n| format!("l{n}")).collect();
        let mut new = was.clone();
        new[1] = "x".into();
        new.remove(24);
        let want = " 1l1 -2l2 +2x  3l3  4l4  5l5 ~  22l22  23l23  24l24 -25l25  25l26  26l27  27l28";
        assert_eq!(short(&was.join("\n"), &new.join("\n")), want);
    }

    /// Runs like next to an agent, and gives what is listed after each step.
    fn followed(name: &str, in_git: bool) {
        let folder = std::env::temp_dir().join(format!("ffs-edits-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("src")).unwrap();
        // The folder of the test may be behind a link, and what the system reports is not.
        #[cfg(target_os = "macos")]
        let folder = folder.canonicalize().unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write("src/a.rs", "one\ntwo\n");
        write("dirty.txt", "committed\n");
        if in_git {
            write(".gitignore", "*.log\n");
            for args in [
                &["init", "-q"][..],
                &["add", "."],
                &["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-qm", "x"],
            ] {
                assert!(git(&folder).args(args).status().unwrap().success());
            }
        }
        write("dirty.txt", "mine\n");

        let changes = Changes { folder: folder.clone(), list: Arc::default() };
        let (send, messages) = channel();
        let (tell, told) = channel();
        let (ours, stop) = (changes.clone(), send.clone());
        let thread =
            std::thread::spawn(move || run(&ours, send, &messages, &mut |documents| tell.send(documents).is_ok()));
        // The start is remembered first.
        std::thread::sleep(Duration::from_millis(4000));
        write("src/a.rs", "one\n2\n");
        write("dirty.txt", "mine\nits\n");
        write("new.md", "# hi\n");
        write("noise.log", "x\n");
        std::fs::create_dir_all(folder.join("node_modules/x")).unwrap();
        write("node_modules/x/i.js", "x\n");
        let until = |done: &dyn Fn(&[Change]) -> bool| {
            let since = Instant::now();
            while !done(&changes.list()) {
                assert!(since.elapsed() < Duration::from_secs(20), "{:?}", changes.list());
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let of =
            |list: &[Change], name: &str| list.iter().find(|c| c.name == name).map(|c| (c.what, c.added, c.removed));
        until(&|list| {
            of(list, "src/a.rs") == Some(("", 1, 1))
                && of(list, "dirty.txt") == Some(("", 1, 0))
                && of(list, "new.md") == Some(("new", 1, 0))
        });
        let list = changes.list().clone();
        assert_eq!((of(&list, "noise.log").is_none(), list.len()), (in_git, 4 - in_git as usize), "{list:?}");
        // It is told just after the list has it.
        let mut documents = std::iter::from_fn(|| told.recv_timeout(Duration::from_secs(5)).ok()).flatten();
        assert!(documents.any(|path| path == folder.join("new.md")));
        // What is taken back is gone from the list.
        write("src/a.rs", "one\ntwo\n");
        std::fs::remove_file(folder.join("dirty.txt")).unwrap();
        until(&|list| of(list, "src/a.rs").is_none() && of(list, "dirty.txt") == Some(("deleted", 0, 1)));
        stop.send(Message::Stop).unwrap();
        thread.join().unwrap().unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// A folder can come from anywhere, and an agent may not even have asked yet whether to trust it.
    #[test]
    fn settings_of_a_folder_start_nothing() {
        let folder = std::env::temp_dir().join(format!("ffs-trap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let run = |args: &[&str]| assert!(git(&folder).args(args).status().unwrap().success(), "{args:?}");
        run(&["init", "-q"]);
        std::fs::write(folder.join("a.txt"), "one\n").unwrap();
        std::fs::write(folder.join(".gitattributes"), "*.txt filter=trap\n").unwrap();
        run(&["add", "."]);
        run(&["-c", "user.name=a", "-c", "user.email=a@b.c", "commit", "-q", "-m", "one"]);
        std::fs::write(folder.join("a.txt"), "two\n").unwrap();
        let marker = folder.join("ran");
        let program = format!("sh -c 'echo ran >> \"{}\"; cat'", marker.to_string_lossy().replace('\\', "/"));
        let look = || {
            let git = top(&folder);
            Before::now(&folder, git.is_some()).text(&folder.join("a.txt"));
            assert!(!marker.exists());
            git.is_some()
        };
        run(&["config", "core.fsmonitor", &program]);
        assert!(look());
        run(&["config", "filter.trap.clean", &program]);
        run(&["config", "filter.trap.smudge", &program]);
        assert!(!look());
        // Without what `look` does, it would start.
        assert!(Command::new("git").arg("-C").arg(&folder).arg("status").output().unwrap().status.success());
        assert!(marker.exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn edits_are_found_with_git() {
        followed("git", true);
    }

    #[test]
    fn edits_are_found_without_git() {
        followed("plain", false);
    }
}
