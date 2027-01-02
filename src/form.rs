//! The small dialogs of git: a commit, a branch, a pull request, and questions before something is lost.

use std::borrow::Cow;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::agents::Agent;
use crate::config::Shell;
use crate::font::UiFont::{self, Medium, Mono, SemiBold};
use crate::fx::ease_out;
use crate::git::{Change, Do, Draft, Status};
use crate::gpu::{Frame, Rect};
use crate::links;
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
    /// One of the branches in the open list.
    Choice(usize),
    /// Next to the open list.
    Shut,
    Refresh,
    Close,
}

struct Field {
    label: Cow<'static, str>,
    hint: String,
    text: String,
    /// Where the cursor is, in bytes.
    at: usize,
    /// Lines that are shown. With more than one, Enter starts a new one.
    lines: usize,
    /// Then it is chosen from these, not typed.
    choices: Option<Vec<String>>,
}

impl Field {
    fn new(label: impl Into<Cow<'static, str>>, hint: &str, text: &str) -> Self {
        Self { label: label.into(), hint: hint.into(), text: text.into(), at: text.len(), lines: 1, choices: None }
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

/// The open list of a field with choices.
#[derive(Default)]
struct Pick {
    /// Only what has these words in it is listed.
    query: String,
    selected: usize,
    first: usize,
}

enum What {
    Commit,
    /// The branch in use, which it starts from unless another one is chosen.
    Branch(String),
    Rename(String),
    /// A branch in a folder of its own, and the shell for it.
    Worktree(Option<Shell>),
    Request,
    /// Only a question.
    Sure(Do),
    /// Whether to type this, which the shell runs right away.
    Paste(String),
    /// Whether an agent may open this address next to the shell with this number.
    Page(u64, String),
    /// Whether scripts or agents may do something, which has this name in the list of what is allowed.
    Allow(String),
    /// A theme for the prompt, from a file or an address.
    Prompt,
    /// A command with blanks.
    Fill(String),
    /// A command to keep.
    Save,
    /// What a local model shall make a command for.
    Ask,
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
    pick: Option<Pick>,
    /// What became of asking the server for new branches.
    news: &'static str,
    since: Instant,
}

/// What a key or a click leads to.
#[derive(Debug, PartialEq)]
pub enum Next {
    Stay,
    Close,
    Paste,
    /// Ask the server for its branches. Those there are wanted, or all.
    Refresh(bool),
    Go(Do),
    Type(String),
    Look(u64, String),
    Allow(String),
    /// The branch, and the name of what to start.
    Worktree(String, String),
    /// Choose the file of a theme for the prompt.
    PromptFile,
    /// Add it, under this name.
    Prompt(String, String),
    /// Keep this command, under the first name.
    Save(String, String),
    Ask(String),
}

/// The blanks of a command, {{name}} or {{name=what it usually is}}. Each one once.
pub fn blanks(command: &str) -> Vec<(&str, &str)> {
    let mut all: Vec<(&str, &str)> = Vec::new();
    for part in command.split("{{").skip(1).filter_map(|part| part.split_once("}}")) {
        let (name, usual) = part.0.split_once('=').unwrap_or((part.0, ""));
        if !name.trim().is_empty() && !all.iter().any(|(old, _)| *old == name.trim()) {
            all.push((name.trim(), usual));
        }
    }
    all
}

/// The command with its blanks filled in, in the order of `blanks`.
fn fill(command: &str, with: impl Fn(usize) -> String) -> String {
    let names = blanks(command);
    let mut out = String::new();
    for (i, part) in command.split("{{").enumerate() {
        let blank = part.split_once("}}").filter(|_| i > 0);
        let at = blank.and_then(|(blank, _)| {
            let name = blank.split('=').next()?.trim();
            names.iter().position(|(other, _)| *other == name)
        });
        match (blank, at) {
            (Some((_, rest)), Some(at)) => out += &(with(at) + rest),
            _ => out += &format!("{}{part}", if i > 0 { "{{" } else { "" }),
        }
    }
    out
}

/// How long a question that nobody asked for has to be there before Enter counts.
const READ: Duration = Duration::from_millis(1500);
const SHOWN: usize = 6;
const FILE: f32 = 28.0;
const CHOICE: f32 = 30.0;
const CHOICES: usize = 7;
const REFRESHING: &str = "Looking for new branches...";
/// Without an agent.
const TERMINAL: &str = "Only a terminal";
/// For a commit without a branch.
const HERE: &str = "this commit";

impl Form {
    fn new(repo: PathBuf, what: What, title: String, about: String, buttons: Vec<&'static str>) -> Self {
        let (fields, files, wrong) = Default::default();
        let (focus, first, file) = (0, 0, 0);
        let (merging, amend, busy) = (false, false, false);
        let (pick, news) = (None, "");
        Self {
            repo,
            what,
            title,
            about,
            fields,
            focus,
            files,
            first,
            file,
            merging,
            amend,
            buttons,
            wrong,
            busy,
            pick,
            news,
            since: Instant::now(),
        }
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

    pub fn branch(repo: PathBuf, here: String, all: Vec<String>) -> Self {
        let here = if here.is_empty() { HERE.into() } else { here };
        let about = "Your changes come along.".into();
        let mut form = Self::new(repo, What::Branch(here.clone()), "New branch".into(), about, vec!["Make the branch"]);
        form.fields = vec![Field::new("Name", "feature/something", ""), Field::new("From the branch", "", &here)];
        form.set_choices(all);
        form
    }

    /// For the field with choices, which is always the last one.
    fn set_choices(&mut self, mut all: Vec<String>) {
        // One without commits is not among them.
        if let What::Branch(here) = &self.what
            && !all.contains(here)
        {
            all.insert(0, here.clone());
        }
        if let Some(field) = self.fields.last_mut() {
            field.choices = Some(all);
        }
        if self.pick.as_ref().is_some_and(|pick| pick.query.is_empty()) {
            self.open_list();
        } else if let Some(pick) = &mut self.pick {
            (pick.selected, pick.first) = (0, 0);
        }
    }

    /// The server was asked. `there` says for which dialog.
    pub fn refreshed(&mut self, there: bool, names: Result<Vec<String>, String>) {
        if there != matches!(self.what, What::Request) || self.news != REFRESHING {
            return;
        }
        (self.news, self.wrong) = match names {
            Ok(names) => {
                self.set_choices(names);
                ("Up to date", String::new())
            }
            Err(e) => ("", e),
        };
    }

    fn refresh(&mut self) -> Next {
        if self.news == REFRESHING || self.fields.last().is_none_or(|f| f.choices.is_none()) {
            return Next::Stay;
        }
        self.news = REFRESHING;
        Next::Refresh(matches!(self.what, What::Request))
    }

    /// What the open list shows.
    fn listed(&self) -> Vec<&String> {
        let Some(pick) = &self.pick else { return Vec::new() };
        let query = pick.query.to_lowercase();
        let fits = |name: &&String| query.split_whitespace().all(|word| name.to_lowercase().contains(word));
        self.fields.last().and_then(|f| f.choices.as_ref()).into_iter().flatten().filter(fits).collect()
    }

    /// At the one that is chosen.
    fn open_list(&mut self) {
        self.pick = Some(Pick::default());
        let now = self.fields.last().map(|f| &f.text);
        let selected = self.listed().iter().position(|name| Some(*name) == now).unwrap_or(0);
        self.pick = Some(Pick { selected, first: (selected + 1).saturating_sub(CHOICES), ..Pick::default() });
    }

    fn choose(&mut self, i: usize) {
        let chosen = self.listed().get(i).map(|name| name.to_string());
        if let (Some(chosen), Some(field)) = (chosen, self.fields.last_mut()) {
            field.text = chosen;
            self.pick = None;
        }
    }

    /// The keys of a field with choices. False if they mean what they do elsewhere.
    fn pick_key(&mut self, key: &NamedKey) -> bool {
        let count = self.listed().len();
        let Some(pick) = &mut self.pick else {
            let opens = matches!(key, NamedKey::ArrowDown | NamedKey::ArrowUp | NamedKey::Space);
            if opens {
                self.open_list();
            }
            return opens;
        };
        match key {
            NamedKey::Escape => self.pick = None,
            NamedKey::Enter => {
                let i = pick.selected;
                self.choose(i);
            }
            NamedKey::Tab => {
                self.pick = None;
                return false;
            }
            NamedKey::ArrowDown => pick.selected = (pick.selected + 1).min(count.saturating_sub(1)),
            NamedKey::ArrowUp => pick.selected = pick.selected.saturating_sub(1),
            NamedKey::Backspace => {
                pick.query.pop();
                (pick.selected, pick.first) = (0, 0);
            }
            _ => return false,
        }
        if let Some(pick) = &mut self.pick {
            pick.first = pick.first.min(pick.selected).max((pick.selected + 1).saturating_sub(CHOICES));
        }
        true
    }

    pub fn worktree(repo: PathBuf, shell: Option<Shell>, agents: &[&'static Agent]) -> Self {
        let about = "A folder next to the repository, with a branch of its own. What works there is in nobody's way.";
        let buttons = vec!["Make the worktree"];
        let mut form = Self::new(repo, What::Worktree(shell), "New worktree".into(), about.into(), buttons);
        let names: Vec<String> = agents.iter().map(|agent| agent.name.into()).chain([TERMINAL.into()]).collect();
        form.fields = vec![Field::new("Branch, new or not", "fix/something", ""), Field::new("Start", "", &names[0])];
        form.set_choices(names);
        form
    }

    /// The shell for the worktree that is being made.
    pub fn shell(&self) -> Option<Shell> {
        if let What::Worktree(shell) = &self.what { shell.clone() } else { None }
    }

    pub fn leave(repo: PathBuf) -> Self {
        let about = "Its folder is deleted and the terminals in it are closed. The branch stays, with its commits.";
        let what = What::Sure(Do::RemoveWorktree(PathBuf::new()));
        Self::new(repo, what, "Remove this worktree?".into(), about.into(), vec!["Remove it"])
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
            Field::new("Into the branch", "", &draft.base),
        ];
        form.set_choices(draft.bases);
        form
    }

    pub fn prompt() -> Self {
        let about = "Any theme of Oh My Posh. They are in the folder themes of its repository, at GitHub.";
        let buttons = vec!["Add it", "Choose a file..."];
        let mut form = Self::new(PathBuf::new(), What::Prompt, "Add a prompt theme".into(), about.into(), buttons);
        form.fields = vec![
            Field::new("File or address", "https://github.com/.../themes/amro.omp.json", ""),
            Field::new("Name", "Without one it is that of the file", ""),
        ];
        form
    }

    pub fn fill(name: &str, command: String) -> Self {
        let fields: Vec<_> =
            blanks(&command).into_iter().map(|(name, usual)| Field::new(name.to_owned(), "", usual)).collect();
        let about = format!("It is typed for you, and runs when you press Enter there: {command}");
        let mut form = Self::new(PathBuf::new(), What::Fill(command), name.into(), about, vec!["Type it"]);
        form.fields = fields;
        form
    }

    pub fn save(command: &str) -> Self {
        let about = "It is in the command palette then. A part like {{branch}} or {{branch=main}} is asked for.";
        let buttons = vec!["Save it"];
        let mut form = Self::new(PathBuf::new(), What::Save, "Save a command".into(), about.into(), buttons);
        form.fields = vec![Field::new("Name", "Undo the last commit", ""), Field::new("Command", "", command)];
        form
    }

    pub fn ask(address: &str) -> Self {
        let about = format!("Only the model at {address} gets to know it. The command is typed for you, not run.");
        let title = "What do you want to do?";
        let mut form = Self::new(PathBuf::new(), What::Ask, title.into(), about, vec!["Ask"]);
        form.fields = vec![Field::new("In your words", "find files larger than 100 MB", "")];
        form
    }

    pub fn is_ask(&self) -> bool {
        matches!(self.what, What::Ask)
    }

    /// The file that was chosen for the theme of a prompt.
    pub fn take_file(&mut self, file: &str) {
        if let (What::Prompt, Some(field)) = (&self.what, self.fields.first_mut()) {
            (field.text, field.at) = (file.into(), file.len());
            self.wrong.clear();
        }
    }

    pub fn is_prompt(&self) -> bool {
        matches!(self.what, What::Prompt)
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

    pub fn paste(text: String) -> Self {
        let lines = text.lines().filter(|line| !line.trim().is_empty()).count();
        let title = if lines == 1 { "Paste and run it?".into() } else { format!("Paste and run {lines} lines?") };
        let about = "This shell runs a line as soon as it arrives, without waiting for Enter. The first one is:";
        let first: String = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default().into();
        let first: String = first.chars().filter(|c| !c.is_control()).take(60).collect();
        let about = format!("{about} {first}");
        Self::new(PathBuf::new(), What::Paste(text), title, about, vec!["Paste and run"])
    }

    pub fn page(session: u64, url: String) -> Self {
        let title = links::host(&url).map_or("Open this address?".into(), |host| format!("Open a page of {host}?"));
        let long = url.chars().count();
        let shown: String = url.chars().filter(|c| !c.is_control()).take(100).collect();
        let about =
            format!("An agent wants to show it. Its owner gets to know all {long} characters of the address: {shown}");
        Self::new(PathBuf::new(), What::Page(session, url), title, about, vec!["Open it"])
    }

    pub fn allow(what: String, title: String, about: &str) -> Self {
        Self::new(PathBuf::new(), What::Allow(what), title, about.into(), vec!["Allow it"])
    }

    /// What it asks the user to allow.
    pub fn asks_for(&self) -> Option<&str> {
        if let What::Allow(what) = &self.what { Some(what) } else { None }
    }

    /// For a screen reader.
    pub fn said(&self) -> String {
        let field = self.fields.get(self.focus).map_or("", |field| &*field.label);
        [self.title.as_str(), &self.about, &self.wrong, field].join("\n").trim().to_owned()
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
        if let What::Paste(text) = &self.what {
            return Next::Type(text.clone());
        }
        if let What::Page(session, url) = &self.what {
            return Next::Look(*session, url.clone());
        }
        if let What::Allow(what) = &self.what {
            return Next::Allow(what.clone());
        }
        let text = |i: usize| self.fields.get(i).map(|f| f.text.trim().to_owned()).unwrap_or_default();
        let files = || self.files.iter().filter(|f| f.1).map(|f| f.0.clone()).collect::<Vec<_>>();
        if matches!(self.what, What::Prompt) && button == 1 {
            return Next::PromptFile;
        }
        if let What::Fill(command) = &self.what {
            return Next::Type(fill(command, |i| self.fields.get(i).map(|f| f.text.clone()).unwrap_or_default()));
        }
        let wrong = match &self.what {
            What::Save if text(0).is_empty() || text(1).is_empty() => "It needs a name and a command.",
            What::Ask if text(0).is_empty() => "Say what you want to do.",
            What::Prompt if text(0).is_empty() => "Choose a file, or paste an address.",
            What::Commit if text(0).is_empty() && !self.amend => "A commit needs a message.",
            What::Commit if files().is_empty() && !self.amend && !self.merging => "Choose at least one file.",
            What::Branch(_) | What::Rename(_) | What::Worktree(_) if text(0).is_empty() => "A branch needs a name.",
            What::Request if text(0).is_empty() => "A pull request needs a title.",
            _ => "",
        };
        self.wrong = wrong.into();
        if !wrong.is_empty() {
            return Next::Stay;
        }
        self.busy = true;
        if matches!(self.what, What::Prompt) {
            return Next::Prompt(text(0), text(1));
        }
        match self.what {
            What::Save => return Next::Save(text(0), text(1)),
            What::Ask => return Next::Ask(text(0)),
            _ => {}
        }
        // Nobody types spaces into the name of a branch on purpose.
        let name = || text(0).split_whitespace().collect::<Vec<_>>().join("-");
        if matches!(self.what, What::Worktree(_)) {
            return Next::Worktree(name(), text(1));
        }
        Next::Go(match &self.what {
            What::Commit => {
                let push = self.buttons.get(button) == Some(&"Commit and push");
                Do::Commit { message: text(0), about: text(1), files: files(), amend: self.amend, push }
            }
            What::Branch(here) => {
                Do::Create { name: name(), from: if text(1) == *here { String::new() } else { text(1) } }
            }
            What::Rename(old) => Do::Rename(old.clone(), name()),
            What::Request => Do::Request { title: text(0), about: text(1), base: text(2) },
            What::Sure(what) => what.clone(),
            _ => return Next::Stay,
        })
    }

    pub fn insert(&mut self, text: &str) {
        let Some(field) = self.fields.get_mut(self.focus).filter(|_| !self.busy) else { return };
        if field.choices.is_none() {
            return field.insert(text);
        }
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if !text.is_empty() {
            let pick = self.pick.get_or_insert_default();
            pick.query += &text;
            (pick.selected, pick.first) = (0, 0);
        }
    }

    pub fn key(&mut self, key: &Key, text: Option<&str>, mods: ModifiersState) -> Next {
        // Ctrl+Alt is AltGr.
        let ctrl = (mods.control_key() && !mods.alt_key()) || mods.super_key();
        let on_files = self.focus == self.fields.len() && !self.files.is_empty();
        let choices = self.fields.get(self.focus).is_some_and(|f| f.choices.is_some());
        if let Key::Named(named) = key
            && choices
            && !self.busy
            && !(ctrl && *named == NamedKey::Enter)
            && self.pick_key(named)
        {
            return Next::Stay;
        }
        let field = self.fields.get_mut(self.focus);
        let long = field.as_ref().is_some_and(|f| f.lines > 1);
        match key {
            Key::Named(NamedKey::Escape) => return Next::Close,
            // It comes while the user types to the agent, so an Enter may still be meant for that.
            Key::Named(NamedKey::Enter)
                if matches!(self.what, What::Page(..) | What::Allow(_)) && self.since.elapsed() < READ => {}
            Key::Named(NamedKey::Enter) if ctrl || !long => return self.submit(0),
            _ if self.busy => {}
            Key::Named(NamedKey::F5) => return self.refresh(),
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
                if let Some(field) = field.filter(|_| !choices) {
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
        let listed = self.listed().len();
        if let Some(pick) = &mut self.pick {
            pick.first = (pick.first as i32 - lines).clamp(0, listed.saturating_sub(CHOICES) as i32) as usize;
            return;
        }
        let last = self.files.len().saturating_sub(SHOWN) as i32;
        self.first = (self.first as i32 - lines).clamp(0, last) as usize;
    }

    pub fn click(&mut self, part: Part) -> Next {
        match part {
            Part::Close => return Next::Close,
            _ if self.busy => {}
            Part::Button(i) => return self.submit(i),
            Part::Refresh => return self.refresh(),
            Part::Choice(i) => self.choose(i),
            Part::Shut => self.pick = None,
            Part::Field(i) => {
                self.focus = i;
                self.pick = None;
                if self.fields.get(i).is_some_and(|f| f.choices.is_some()) {
                    self.open_list();
                }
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
        ui::button(frame, icon::CLOSE, close, Action::Form(Part::Close), mouse, look, hits);
        let mut top = y + u(54.0);
        if !self.about.is_empty() {
            for line in &about {
                frame.label(line, (left, top + u(6.0)), Medium, 12.5 * s, ui.muted, inner + 1.0);
                top += u(18.0);
            }
            top += u(10.0);
        }
        let mut chosen = [0.0; 4];
        for (i, field) in self.fields.iter().enumerate() {
            frame.label(&field.label, (left, top + u(8.0)), SemiBold, 12.0 * s, ui.muted, inner);
            let area = [left, top + u(22.0), inner, field.lines as f32 * u(19.0) + u(16.0)];
            let area = if field.choices.is_some() {
                let refresh = [right - area[3], area[1], area[3], area[3]];
                let working = self.news == REFRESHING;
                frame.veil(refresh, 9.0 * s, theme.fg, if working { 0.02 } else { 0.05 });
                ui::button(frame, icon::REFRESH, refresh, Action::Form(Part::Refresh), mouse, look, hits);
                let news_w = frame.label_width(self.news, Medium, 11.5 * s);
                frame.label(self.news, (right - news_w, top + u(8.0)), Medium, 11.5 * s, ui.muted, f32::MAX);
                [left, area[1], inner - area[3] - u(6.0), area[3]]
            } else {
                area
            };
            self.draw_field(frame, i, field, area, look, hits);
            if field.choices.is_some() {
                chosen = area;
            }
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
        if self.pick.is_some() && !self.busy {
            hits.push(([0.0, 0.0, width, height], Action::Form(Part::Shut)));
            let [x, y, w, h] = chosen;
            hits.push(([x + w + u(6.0), y, h, h], Action::Form(Part::Refresh)));
            self.draw_choices(frame, chosen, mouse, look, hits);
        }
        frame.arrive(from, part, (0.0, 14.0 * s));
    }

    /// The open list, below its field or above it if there is more room.
    fn draw_choices(
        &self,
        frame: &mut Frame,
        [x, y, w, h]: Rect,
        mouse: (f32, f32),
        (theme, ui, s): (&Theme, &Ui, f32),
        hits: &mut Vec<(Rect, Action)>,
    ) {
        let Some(pick) = &self.pick else { return };
        let u = |v: f32| (v * s).round();
        let listed = self.listed();
        let (below, above) = (frame.size.1 - y - h - u(12.0), y - u(12.0));
        let down = below >= above || below >= CHOICES as f32 * u(CHOICE) + u(12.0);
        let room = ((if down { below } else { above } - u(12.0)) / u(CHOICE)).max(1.0) as usize;
        let shown = listed.len().clamp(1, CHOICES.min(room));
        let tall = shown as f32 * u(CHOICE) + u(12.0);
        let top = if down { y + h + u(4.0) } else { y - tall - u(4.0) };
        frame.float([x, top, w, tall], 10.0 * s, ui.field, ui.line, 20.0 * s);
        hits.push(([x, top, w, tall], Action::Nothing));
        if listed.is_empty() {
            let at = (x + u(16.0), top + u(6.0 + CHOICE / 2.0));
            frame.label("Nothing matches", at, Medium, 12.5 * s, ui.muted, w - u(32.0));
            return;
        }
        // In a low window fewer fit than the keys count with.
        let first = pick.first.max((pick.selected + 1).saturating_sub(shown).min(pick.first + CHOICES - shown));
        let first = first.min(listed.len() - shown);
        let now = self.fields.last().map(|f| &f.text);
        for (i, name) in listed.iter().enumerate().skip(first).take(shown) {
            let rect = [x + u(6.0), top + u(6.0) + (i - first) as f32 * u(CHOICE), w - u(12.0), u(CHOICE)];
            let mid = rect[1] + u(CHOICE / 2.0);
            let over = ui::hover(frame, Action::Form(Part::Choice(i)), rect, mouse);
            frame.veil(rect, 7.0 * s, theme.fg, 0.08 * over.max((i == pick.selected) as u8 as f32));
            frame.icon(icon::BRANCH, x + u(20.0), mid, ui::ICON * s, ui.muted);
            frame.label(name, (x + u(34.0), mid), Medium, 13.0 * s, theme.fg, w - u(72.0));
            if now == Some(*name) {
                frame.icon(icon::CHECK, x + w - u(22.0), mid, ui::ICON * s, theme.accent);
            }
            hits.push((rect, Action::Form(Part::Choice(i))));
        }
        if listed.len() > shown {
            let (all, track) = (listed.len() as f32, tall - u(12.0));
            let bar = [x + w - u(5.0), top + u(6.0) + track * first as f32 / all, u(3.0), track * shown as f32 / all];
            frame.veil(bar, 1.5 * s, theme.fg, 0.25);
        }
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
        if field.choices.is_some() {
            let mid = y + h / 2.0;
            let query = self.pick.as_ref().map(|pick| pick.query.as_str()).filter(|query| !query.is_empty());
            let end =
                frame.label(query.unwrap_or(&field.text), (x + u(12.0), mid), Medium, px, theme.fg, room - u(24.0));
            if query.is_some() {
                let caret = [end + 1.0, mid - u(8.0), (1.5 * s).round().max(1.0), u(16.0)];
                frame.fill(caret, 0.0, theme.accent);
            }
            return frame.icon(icon::DOWN, x + w - u(18.0), mid, ui::ICON * s, ui.muted);
        }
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
    fn enter_does_not_open_a_page_that_has_just_come_up() {
        let mut form = Form::page(7, "https://a.b/c".into());
        assert_eq!(form.key(&Key::Named(NamedKey::Enter), None, ModifiersState::empty()), Next::Stay);
        form.since = Instant::now().checked_sub(READ).unwrap();
        let next = form.key(&Key::Named(NamedKey::Enter), None, ModifiersState::empty());
        assert_eq!(next, Next::Look(7, "https://a.b/c".into()));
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
    fn a_branch_is_chosen_from_a_list() {
        let all = || ["main", "work/one", "origin/two"].map(String::from).to_vec();
        let mut form = Form::branch("x".into(), "main".into(), all());
        form.insert("my branch");
        let mut same = Form::branch("x".into(), "main".into(), all());
        same.insert("a");
        assert_eq!(press(&mut same, NamedKey::Enter), Next::Go(Do::Create { name: "a".into(), from: "".into() }));

        press(&mut form, NamedKey::Tab);
        form.insert("TWO");
        assert_eq!(form.listed(), ["origin/two"]);
        assert_eq!((press(&mut form, NamedKey::Enter), form.fields[1].text.as_str()), (Next::Stay, "origin/two"));
        press(&mut form, NamedKey::ArrowDown);
        assert_eq!(form.pick.as_ref().map(|pick| pick.selected), Some(2), "it opens at the chosen one");
        press(&mut form, NamedKey::ArrowUp);
        assert_eq!((press(&mut form, NamedKey::Escape), form.pick.is_none()), (Next::Stay, true));

        // Once is enough, and only an answer to this dialog counts.
        assert_eq!(press(&mut form, NamedKey::F5), Next::Refresh(false));
        assert_eq!(form.click(Part::Refresh), Next::Stay);
        form.refreshed(true, Ok(vec!["other".into()]));
        form.refreshed(false, Ok(vec!["new".into()]));
        form.click(Part::Field(1));
        assert_eq!(form.listed(), ["main", "new"]);
        form.click(Part::Choice(1));
        assert_eq!(
            press(&mut form, NamedKey::Enter),
            Next::Go(Do::Create { name: "my-branch".into(), from: "new".into() })
        );

        let draft = Draft { head: "a".into(), base: "main".into(), bases: all(), title: "T".into() };
        let mut form = Form::request("x".into(), draft);
        assert_eq!(form.click(Part::Refresh), Next::Refresh(true));
        form.refreshed(true, Err("no network".into()));
        assert_eq!(form.wrong, "no network");
        assert_eq!(form.click(Part::Refresh), Next::Refresh(true));
        form.click(Part::Field(2));
        form.click(Part::Choice(1));
        assert!(matches!(form.click(Part::Button(0)), Next::Go(Do::Request { base, .. }) if base == "work/one"));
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
