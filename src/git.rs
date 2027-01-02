//! What the git menu does. It runs the git of the user, so their settings, hooks and sign-in all count.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{config::Config, platform};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Status {
    /// Without one, the commit is checked out itself.
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub files: Vec<Change>,
    pub merging: bool,
    pub stashed: bool,
}

/// A file that is not as it was in the last commit. The signs are those of `git status`.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub path: String,
    /// Its name before.
    pub from: Option<String>,
    pub staged: char,
    pub unstaged: char,
}

impl Change {
    pub fn is_conflict(&self) -> bool {
        self.staged == 'U'
    }

    pub fn sign(&self) -> char {
        match (self.staged, self.unstaged) {
            ('U', _) => '!',
            ('?', _) => 'U',
            ('.', sign) | (sign, _) => sign,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Branch {
    pub name: String,
    /// Only there so far, like `origin/main`.
    pub remote: bool,
    pub current: bool,
    /// When its last commit was made, and how far it is from its remote.
    pub about: String,
}

/// What a list of branches is for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Want {
    Switch,
    Look,
    Merge,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    Commit {
        message: String,
        about: String,
        files: Vec<Change>,
        amend: bool,
        push: bool,
    },
    Push,
    Pull,
    Fetch,
    Switch {
        name: String,
        remote: bool,
    },
    /// The folder of a worktree. Not if something in it was not committed.
    RemoveWorktree(PathBuf),
    /// Without a name to start from it is where the user is.
    Create {
        name: String,
        from: String,
    },
    Rename(String, String),
    /// Also when its commits are nowhere else.
    Delete(String, bool),
    Merge(String),
    AbortMerge,
    Stash,
    Unstash,
    Undo,
    Discard,
    Init,
    Request {
        title: String,
        about: String,
        base: String,
    },
}

impl Do {
    /// What to say until it is done.
    pub fn doing(&self) -> &'static str {
        match self {
            Do::Push => "Pushing...",
            Do::Pull => "Pulling...",
            Do::Fetch => "Looking for new changes...",
            Do::Switch { .. } => "Changing the branch...",
            Do::Merge(_) => "Merging...",
            _ => "Working...",
        }
    }
}

pub enum Ask {
    Status,
    /// For the dialog, that pushes too or not.
    Commit(bool),
    /// After asking the server for new ones, or not.
    Branches(Want, bool),
    /// For the dialog of a new branch.
    NewBranch,
    /// The branches to choose from once more, after asking the server. For a pull request they are those there.
    Names(bool),
    /// What a pull request would say.
    Draft,
    Changes,
    History,
    /// A worktree with this branch, for what is started in it.
    Worktree(String, String),
    /// Whether the worktree that the folder is in can go.
    Leave,
    Do(Do),
}

pub enum News {
    Status(Result<Status, String>),
    Commit(bool, Result<Status, String>),
    Branches(Want, bool, Result<Vec<Branch>, String>),
    /// The branch in use, and all to start from.
    NewBranch(Result<(String, Vec<String>), String>),
    Names(bool, Result<Vec<String>, String>),
    Draft(Result<Draft, String>),
    Show(Result<PathBuf, String>),
    /// This branch has commits that would be lost.
    Unmerged(String),
    /// Where it is, and what to start there.
    Worktree(Result<PathBuf, String>, String),
    /// The folder of the repository, and that of the worktree which can go.
    Leave(Result<(PathBuf, PathBuf), String>),
    Done(Result<String, String>),
}

#[derive(Debug, PartialEq)]
pub struct Draft {
    pub head: String,
    pub base: String,
    /// What it can go into.
    pub bases: Vec<String>,
    pub title: String,
}

/// Takes a moment, or longer if it has to reach a server.
pub fn ask(folder: &Path, ask: Ask) -> News {
    let git = Git { folder };
    if !folder.is_dir() {
        return News::Done(Err(format!("The folder {} is gone.", folder.display())));
    }
    match ask {
        Ask::Status => News::Status(git.status()),
        Ask::Commit(push) => News::Commit(push, git.status()),
        Ask::Branches(want, fresh) => {
            let fetched = if fresh { git.fetch() } else { Ok(()) };
            News::Branches(want, fresh, fetched.and_then(|()| git.branches()))
        }
        // Without a branch the commit itself is checked out.
        Ask::NewBranch => News::NewBranch(git.names(false).map(|all| (git.current().unwrap_or_default(), all))),
        Ask::Names(there) => News::Names(there, git.fetch().and_then(|()| git.names(there))),
        Ask::Draft => News::Draft(git.draft()),
        Ask::Changes => News::Show(git.changes().and_then(|text| page("changes.diff", &text))),
        Ask::History => News::Show(git.history().and_then(|text| page("history.txt", &text))),
        Ask::Worktree(branch, what) => News::Worktree(add_worktree(folder, &branch), what),
        Ask::Leave => News::Leave(git.leave()),
        Ask::Do(what) => match git.run(&what) {
            Err(e) if matches!(&what, Do::Delete(_, false)) && e.contains("not fully merged") => {
                let Do::Delete(name, _) = what else { unreachable!("it was just matched") };
                News::Unmerged(name)
            }
            done => News::Done(done),
        },
    }
}

/// Checks out a branch, new or not, in a folder next to the repository. If that is done already, it is that folder.
pub fn add_worktree(folder: &Path, branch: &str) -> Result<PathBuf, String> {
    let git = Git { folder };
    let branch = branch.split_whitespace().collect::<Vec<_>>().join("-");
    if branch.starts_with('-') || git.git(&["check-ref-format", "--branch", &branch]).is_err() {
        return Err(format!("\"{branch}\" cannot be the name of a branch."));
    }
    let all = worktrees(&git.git(&["worktree", "list", "--porcelain"])?);
    let main = all.first().map(|tree| tree.0.clone()).ok_or("This is not a repository.")?;
    if let Some((path, _)) = all.iter().find(|tree| tree.1.as_ref() == Some(&branch)).filter(|tree| tree.0.is_dir()) {
        return Ok(path.clone());
    }
    let name = main.file_name().ok_or("This repository has no folder of its own.")?.to_string_lossy().into_owned();
    let place = main.with_file_name(format!("{name}-worktrees")).join(branch.replace(['/', '\\'], "-"));
    let text = place.to_string_lossy().into_owned();
    let known = git.names(false)?;
    let remote = |known: &String| known.split_once('/').is_some_and(|(_, name)| name == branch);
    // git makes a branch for one that is only on the server by itself.
    if known.contains(&branch) || known.iter().any(remote) {
        git.git(&["worktree", "add", &text, &branch])?;
    } else {
        git.git(&["worktree", "add", "-b", &branch, &text])?;
    }
    Ok(place)
}

/// Whether the folder is in a worktree that was added to a repository. Modules look almost the same.
pub fn in_worktree(folder: &Path) -> bool {
    let git = folder.ancestors().map(|dir| dir.join(".git")).find(|git| git.exists());
    git.filter(|git| git.is_file())
        .and_then(|git| std::fs::read_to_string(git).ok())
        .is_some_and(|text| text.replace('\\', "/").contains("/worktrees/"))
}

/// The folders of `git worktree list --porcelain`, with their branches. The first one is the repository itself.
fn worktrees(list: &str) -> Vec<(PathBuf, Option<String>)> {
    let one = |part: &str| {
        let path = part.lines().find_map(|line| line.strip_prefix("worktree "))?;
        let path = if cfg!(windows) { path.replace('/', "\\") } else { path.to_owned() };
        let branch = part.lines().find_map(|line| line.strip_prefix("branch refs/heads/"));
        Some((PathBuf::from(path), branch.map(str::to_owned)))
    };
    list.replace("\r\n", "\n").split("\n\n").filter_map(one).collect()
}

/// For the preview, which only shows files.
fn page(name: &str, text: &str) -> Result<PathBuf, String> {
    let path = Config::data_dir().ok_or("There is no folder for ffs.")?.join(name);
    let write = || {
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
        platform::write_private(&path, text.as_bytes())
    };
    write().map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(path)
}

struct Git<'a> {
    folder: &'a Path,
}

impl Git<'_> {
    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        // Nobody could answer a question or close an editor, so it fails and says why.
        command.envs(platform::current_env()).env("GIT_TERMINAL_PROMPT", "0").env("GIT_EDITOR", "true");
        // Its answers are read here, so they have to be in English.
        command.env("GH_PROMPT_DISABLED", "1").env("LANGUAGE", "en");
        command.current_dir(self.folder).stdout(Stdio::piped()).stderr(Stdio::piped());
        platform::no_window(&mut command);
        command
    }

    fn finish(mut command: Command, input: Option<&str>) -> Result<String, String> {
        let program = command.get_program().to_string_lossy().into_owned();
        command.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
        let mut child = command.spawn().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("{program} was not found. Is it installed?"),
            _ => format!("Could not start {program}: {e}"),
        })?;
        if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
            // It may stop reading early, and then its own message is the better one.
            let _ = pipe.write_all(input.as_bytes());
        }
        let done = child.wait_with_output().map_err(|e| e.to_string())?;
        let (out, err) = (String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
        if done.status.success() { Ok(out.into_owned()) } else { Err(reason(&out, &err)) }
    }

    fn git(&self, args: &[&str]) -> Result<String, String> {
        self.git_with(args, None)
    }

    fn git_with(&self, args: &[&str], input: Option<&str>) -> Result<String, String> {
        let mut command = self.command("git");
        command.args(args);
        Self::finish(command, input)
    }

    /// For what talks to a server. ssh must not wait for a password that nobody can type.
    fn far(&self, args: &[&str]) -> Result<String, String> {
        let mut command = self.command("git");
        let own = std::env::var_os("GIT_SSH_COMMAND").is_some() || std::env::var_os("GIT_SSH").is_some();
        if !own && self.git(&["config", "core.sshCommand"]).is_err() {
            command.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
        }
        command.args(args);
        Self::finish(command, None)
    }

    fn status(&self) -> Result<Status, String> {
        // Without locks, so it is never in the way of a command in the shell.
        let list = ["--no-optional-locks", "status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all"];
        let mut status = parse_status(&self.git(&list)?);
        status.merging = self.git(&["rev-parse", "-q", "--verify", "MERGE_HEAD"]).is_ok();
        status.stashed = self.git(&["rev-parse", "-q", "--verify", "refs/stash"]).is_ok();
        Ok(status)
    }

    fn branches(&self) -> Result<Vec<Branch>, String> {
        let format =
            "--format=%(refname)%00%(HEAD)%00%(committerdate:relative)%00%(upstream:track,nobracket)%00%(symref)";
        let list = self.git(&["for-each-ref", "--sort=-committerdate", format, "refs/heads", "refs/remotes"])?;
        Ok(parse_branches(&list))
    }

    fn fetch(&self) -> Result<(), String> {
        self.far(&["fetch", "--all"]).map(drop)
    }

    /// The names of all branches, the newest first and those here before those on the server.
    /// Or only what the server calls its own.
    fn names(&self, there: bool) -> Result<Vec<String>, String> {
        let format = "--format=%(refname)%00%(symref)";
        let list = self.git(&["for-each-ref", "--sort=-committerdate", format, "refs/heads", "refs/remotes"])?;
        // Those with a second name, like origin/HEAD, are only that.
        let names = || list.lines().filter_map(|line| line.strip_suffix('\0'));
        if there {
            let (server, head) = (format!("refs/remotes/{}/", self.remote()?), self.current()?);
            return Ok(names()
                .filter_map(|n| n.strip_prefix(&server))
                .filter(|n| *n != head)
                .map(Into::into)
                .collect());
        }
        let of = |kind: &'static str| names().filter_map(move |name| name.strip_prefix(kind));
        Ok(of("refs/heads/").chain(of("refs/remotes/")).map(Into::into).collect())
    }

    fn current(&self) -> Result<String, String> {
        let name = self.git(&["symbolic-ref", "--short", "-q", "HEAD"]);
        name.map(|n| n.trim().to_owned()).map_err(|_| "No branch is checked out. Make one first.".into())
    }

    fn remote(&self) -> Result<String, String> {
        let all = self.git(&["remote"])?;
        let first = all.lines().find(|r| *r == "origin").or(all.lines().next());
        first.map(str::to_owned).ok_or_else(|| "This repository has no remote yet. Add one with git remote add.".into())
    }

    fn push(&self) -> Result<String, String> {
        let name = self.current()?;
        if self.git(&["rev-parse", "--abbrev-ref", "@{upstream}"]).is_ok() {
            self.far(&["push"])?;
        } else {
            let remote = self.remote()?;
            self.far(&["push", "--set-upstream", &remote, "HEAD"])?;
        }
        Ok(format!("Pushed {name}."))
    }

    fn commit(&self, message: &str, about: &str, files: &[Change], amend: bool) -> Result<(), String> {
        let status = self.status()?;
        for file in files.iter().filter(|f| f.is_conflict()) {
            // Only what git itself writes there.
            let text = std::fs::read(self.root()?.join(&file.path)).unwrap_or_default();
            if text.split(|&b| b == b'\n').any(|line| line.starts_with(b"<<<<<<< ")) {
                return Err(format!("{} still has a conflict in it.", file.path));
            }
        }
        let list = |files: &mut dyn Iterator<Item = &Change>| -> String {
            files.flat_map(|f| std::iter::once(&f.path).chain(&f.from)).map(|path| format!("{path}\0")).collect()
        };
        let from_stdin = ["--pathspec-from-file=-", "--pathspec-file-nul"];
        let mut args = vec!["--literal-pathspecs", "commit"];
        if !message.is_empty() {
            args.extend(["-m", message]);
        } else if amend {
            args.push("--no-edit");
        }
        if !message.is_empty() && !about.is_empty() {
            args.extend(["-m", about]);
        }
        if amend {
            args.push("--amend");
        }
        // What was staged by hand, maybe only parts of a file, is committed as it is.
        let staged = |f: &&Change| !matches!(f.staged, '.' | '?' | 'U');
        let as_staged = !files.is_empty() && files.iter().all(|f| staged(&f)) && {
            status.files.iter().filter(staged).count() == files.len()
        };
        let new = |f: &&Change| f.staged == '?' || status.merging && f.unstaged != '.';
        let added = list(&mut files.iter().filter(new));
        let paths = list(&mut files.iter());
        let done = if as_staged && added.is_empty() {
            self.top(&args, None)
        } else {
            if !added.is_empty() {
                self.top(&[&["--literal-pathspecs", "add", "-A"], &from_stdin[..]].concat(), Some(&added))?;
            }
            if status.merging {
                // git takes no single files for a merge.
                self.top(&args, None)
            } else {
                args.push("--only");
                if paths.is_empty() {
                    self.top(&args, None)
                } else {
                    args.extend(from_stdin);
                    self.top(&args, Some(&paths))
                }
            }
        };
        done.map(drop)
    }

    fn root(&self) -> Result<PathBuf, String> {
        Ok(self.git(&["rev-parse", "--show-toplevel"])?.trim_end_matches(['\r', '\n']).into())
    }

    /// In the top folder, where the paths of `git status` start.
    fn top(&self, args: &[&str], input: Option<&str>) -> Result<String, String> {
        Git { folder: &self.root()? }.git_with(args, input)
    }

    fn run(&self, what: &Do) -> Result<String, String> {
        let done = |text: String| move |_: String| text;
        match what {
            Do::Commit { message, about, files, amend, push } => {
                self.commit(message, about, files, *amend)?;
                if !push {
                    return Ok("Committed.".into());
                }
                // The commit is made, so the dialog must not offer it again.
                Ok(match self.push() {
                    Ok(pushed) => format!("Committed. {pushed}"),
                    Err(e) => format!("Committed, but it could not be pushed. {e}"),
                })
            }
            Do::Push => self.push(),
            Do::Pull => {
                // Without a choice of the user, newer versions of git refuse branches that went apart.
                let chosen = ["pull.rebase", "pull.ff"].iter().any(|key| self.git(&["config", key]).is_ok());
                let args: &[&str] = if chosen { &["pull"] } else { &["-c", "pull.rebase=false", "pull", "--no-edit"] };
                let said = self.far(args)?;
                Ok(if said.contains("Already up to date") { "Nothing new to pull." } else { "Pulled." }.into())
            }
            Do::Fetch => {
                self.fetch()?;
                Ok("Fetched. The git menu says if there is something new.".into())
            }
            Do::Switch { name, remote: false } => self.git(&["switch", name]).map(done(format!("Now on {name}."))),
            Do::Switch { name, remote: true } => {
                self.git(&["switch", "--track", name]).map(done(format!("Now on a branch that follows {name}.")))
            }
            Do::Create { name, from } => {
                // It must not push to the branch that it starts from.
                let start = ["switch", "--no-track", "-c", name, from];
                let args = if from.is_empty() { &["switch", "-c", name][..] } else { &start };
                self.git(args).map(done(format!("Now on the new branch {name}.")))
            }
            Do::Rename(old, new) => {
                self.git(&["branch", "-m", old, new]).map(done(format!("{old} is now called {new}.")))
            }
            Do::Delete(name, force) => {
                let how = if *force { "-D" } else { "-d" };
                self.git(&["branch", how, "--", name]).map(done(format!("Deleted the branch {name}.")))
            }
            Do::Merge(name) => {
                let said = self.git(&["merge", "--no-edit", name])?;
                let new = !said.contains("Already up to date");
                Ok(if new { format!("Merged {name}.") } else { format!("Everything in {name} is here already.") })
            }
            Do::AbortMerge => self.git(&["merge", "--abort"]).map(done("The merge is undone.".into())),
            Do::Stash => {
                let said = self.git(&["stash", "push", "--include-untracked"])?;
                let none = said.contains("No local changes");
                Ok(if none { "There is nothing to put away." } else { "Your changes are put away." }.into())
            }
            Do::Unstash => self.git(&["stash", "pop"]).map(done("Your changes are back.".into())),
            Do::Undo => {
                let done = done("The last commit is undone. Its changes are still here.".into());
                self.git(&["reset", "--soft", "HEAD~1"]).map(done)
            }
            Do::Discard => {
                // In two steps, so that files that were never committed stay.
                self.top(&["restore", "--staged", "."], None)?;
                self.top(&["restore", "--worktree", "."], None)?;
                Ok("Your changes are gone. New files are still here.".into())
            }
            Do::RemoveWorktree(root) => self.remove_worktree(root),
            Do::Init => self.git(&["init"]).map(done("This folder is a repository now.".into())),
            Do::Request { title, about, base } => self.request(title, about, base),
        }
    }

    /// The repository, and the worktree here if nothing in it would be lost.
    fn leave(&self) -> Result<(PathBuf, PathBuf), String> {
        let all = worktrees(&self.git(&["worktree", "list", "--porcelain"])?);
        let main = all.first().map(|tree| tree.0.clone()).ok_or("This is not a repository.")?;
        let root = self.root()?;
        let root = if cfg!(windows) { PathBuf::from(root.to_string_lossy().replace('/', "\\")) } else { root };
        if root == main {
            return Err("This is the repository itself, not a worktree of it.".into());
        }
        if !self.status()?.files.is_empty() {
            return Err("It has changes that are not committed. Commit or discard them first.".into());
        }
        Ok((main, root))
    }

    fn remove_worktree(&self, root: &Path) -> Result<String, String> {
        // The shells that were in it may still be ending, and Windows keeps their folder until then.
        let (text, mut done) = (root.to_string_lossy(), Err(String::new()));
        for _ in 0..6 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            done = self.git(&["worktree", "remove", &text]);
            if !done.as_ref().is_err_and(|e| e.contains("ermission denied") || e.contains("failed to delete")) {
                break;
            }
        }
        match done {
            Ok(_) => Ok("The worktree is gone. Its branch is still there.".into()),
            // git has let go of it, and only the folder is left.
            Err(_) if !root.join(".git").exists() => {
                let _ = self.git(&["worktree", "prune"]);
                let left = root.exists() && std::fs::remove_dir(root).is_err();
                let more = if left { format!(" Something still uses {text}.") } else { String::new() };
                Ok(format!("The worktree is gone. Its branch is still there.{more}"))
            }
            Err(e) => Err(e),
        }
    }

    fn draft(&self) -> Result<Draft, String> {
        let head = self.current()?;
        let remote = self.remote()?;
        let known = self.git(&["symbolic-ref", "--short", "-q", &format!("refs/remotes/{remote}/HEAD")]);
        let base = match known {
            Ok(name) => name.trim().trim_start_matches(&format!("{remote}/")).to_owned(),
            Err(_) => {
                let there = |name: &&str| {
                    self.git(&["rev-parse", "-q", "--verify", &format!("refs/remotes/{remote}/{name}")]).is_ok()
                };
                ["main", "master"].into_iter().find(there).unwrap_or("main").to_owned()
            }
        };
        if head == base {
            return Err(format!("A pull request goes from another branch into {base}. Make a new branch first."));
        }
        let title = self.git(&["log", "-1", "--format=%s"])?.trim().to_owned();
        let mut bases = self.names(true)?;
        if !bases.contains(&base) {
            bases.insert(0, base.clone());
        }
        Ok(Draft { head, base, bases, title })
    }

    fn request(&self, title: &str, about: &str, base: &str) -> Result<String, String> {
        let head = self.current()?;
        self.push()?;
        let address = self.git(&["remote", "get-url", &self.remote()?])?;
        let mut gh = self.command("gh");
        gh.args(["pr", "create", "--title", title, "--body", about, "--base", base, "--head", &head]);
        let why = match Self::finish(gh, None) {
            Ok(said) => {
                let link = said.lines().rev().find(|l| l.starts_with("https://")).unwrap_or_default().to_owned();
                return Ok(format!("The pull request is open: {link}"));
            }
            Err(e) => e,
        };
        // Without the program of GitHub, or its sign-in, the browser does it.
        let page = request_page(&address, title, about, base, &head);
        match page.filter(|_| why.contains("was not found") || why.contains("gh auth login")) {
            Some(url) => {
                platform::open(&crate::links::Target::Web(url));
                Ok("Pushed. Finish the pull request in your browser.".into())
            }
            None => Err(why),
        }
    }

    fn changes(&self) -> Result<String, String> {
        let new = self.git(&["rev-parse", "-q", "--verify", "HEAD"]).is_err();
        let mut diff = vec!["--no-optional-locks", "diff", "--no-ext-diff", "--no-color"];
        // Before the first commit there is nothing to compare with but what is staged.
        diff.push(if new { "--cached" } else { "HEAD" });
        let mut text = self.top(&diff, None)?;
        let untracked: Vec<_> = self.status()?.files.into_iter().filter(|f| f.staged == '?').collect();
        if !untracked.is_empty() {
            text += "\nNew files that git does not know yet:\n";
            untracked.iter().for_each(|f| text += &format!("+ {}\n", f.path));
        }
        if text.is_empty() { Err("Nothing has changed since the last commit.".into()) } else { Ok(text) }
    }

    fn history(&self) -> Result<String, String> {
        let format = "--format=%h  %ad  %an%d%n         %s%n";
        self.git(&["log", "-300", "--date=short", "--no-color", format])
    }
}

/// What matters in the many lines that git prints when something goes wrong.
fn reason(out: &str, err: &str) -> String {
    let conflicts = out.lines().filter(|l| l.starts_with("CONFLICT")).count();
    if conflicts > 0 {
        let files = if conflicts == 1 { "1 file has".into() } else { format!("{conflicts} files have") };
        return format!(
            "{files} a conflict. Solve it there and commit, or choose \"Abort the merge\" in the git menu."
        );
    }
    if err.contains("[rejected]") || err.contains("(fetch first)") {
        return "The remote has commits that are not here. Pull first, then push again.".into();
    }
    let lines = || err.lines().chain(out.lines()).map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("hint:"));
    let strong = |l: &&str| ["fatal:", "error:", "remote: error:", "ERROR:"].iter().any(|s| l.starts_with(s));
    let mut found: Vec<&str> = lines().filter(strong).collect();
    if found.is_empty() || err.contains("would be overwritten") {
        found = lines().collect();
    }
    let clean = |l: &str| l.trim_start_matches("fatal: ").trim_start_matches("error: ").to_owned();
    let text = found.into_iter().take(4).map(clean).collect::<Vec<_>>().join(" ");
    if text.is_empty() { "git failed, but did not say why.".into() } else { text }
}

fn parse_status(text: &str) -> Status {
    let mut status = Status::default();
    let mut parts = text.split('\0');
    while let Some(line) = parts.next() {
        let signs = |xy: &str| {
            let mut signs = xy.chars();
            (signs.next().unwrap_or('.'), signs.next().unwrap_or('.'))
        };
        let field = |n: usize| line.splitn(n + 1, ' ').nth(n).unwrap_or_default().to_owned();
        match line.split_once(' ') {
            Some(("#", rest)) => match rest.split_once(' ') {
                Some(("branch.head", name)) => status.branch = (name != "(detached)").then(|| name.to_owned()),
                Some(("branch.upstream", name)) => status.upstream = Some(name.to_owned()),
                Some(("branch.ab", counts)) => {
                    let mut counts = counts.split(' ').map(|n| n.trim_start_matches(['+', '-']).parse().unwrap_or(0));
                    (status.ahead, status.behind) = (counts.next().unwrap_or(0), counts.next().unwrap_or(0));
                }
                _ => {}
            },
            Some((kind @ ("1" | "2"), rest)) => {
                let (staged, unstaged) = signs(rest);
                let renamed = kind == "2";
                let from = if renamed { parts.next().map(str::to_owned) } else { None };
                // A copy leaves the other file as it was.
                let from = from.filter(|_| staged != 'C');
                status.files.push(Change { path: field(if renamed { 9 } else { 8 }), from, staged, unstaged });
            }
            Some(("u", _)) => {
                status.files.push(Change { path: field(10), from: None, staged: 'U', unstaged: 'U' });
            }
            Some(("?", path)) => {
                status.files.push(Change { path: path.to_owned(), from: None, staged: '?', unstaged: '?' });
            }
            _ => {}
        }
    }
    status
}

fn parse_branches(text: &str) -> Vec<Branch> {
    let mut all = Vec::new();
    for line in text.lines() {
        let [name, head, age, track, symref] = line.split('\0').collect::<Vec<_>>()[..] else { continue };
        // Like origin/HEAD, which is only another name.
        if !symref.is_empty() {
            continue;
        }
        let about = [age, track].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
        if let Some(name) = name.strip_prefix("refs/heads/") {
            all.push(Branch { name: name.into(), remote: false, current: head == "*", about });
        } else if let Some(name) = name.strip_prefix("refs/remotes/") {
            all.push(Branch { name: name.into(), remote: true, current: false, about });
        }
    }
    let local: Vec<String> = all.iter().filter(|b| !b.remote).map(|b| b.name.clone()).collect();
    let here = |b: &Branch| b.remote && b.name.split_once('/').is_some_and(|(_, name)| local.iter().any(|l| l == name));
    all.retain(|b| !here(b));
    // The one in use first, those that are only on the server last.
    all.sort_by_key(|b| (!b.current, b.remote));
    all
}

/// Where the site of a remote makes a pull request.
fn request_page(remote: &str, title: &str, about: &str, base: &str, head: &str) -> Option<String> {
    let remote = remote.trim().trim_end_matches('/').trim_end_matches(".git");
    let rest = match remote.split_once("://") {
        Some((_, rest)) => rest.to_owned(),
        // git@github.com:me/project
        None => remote.replacen(':', "/", 1),
    };
    let (host, path) = rest.split_once('/')?;
    let host = host.rsplit('@').next()?.split(':').next()?;
    let [title, about, base, head] = [title, about, base, head].map(escape);
    match host {
        "github.com" => {
            Some(format!("https://github.com/{path}/compare/{base}...{head}?expand=1&title={title}&body={about}"))
        }
        host if host.contains("gitlab") => Some(format!(
            "https://{host}/{path}/-/merge_requests/new?merge_request[source_branch]={head}\
             &merge_request[target_branch]={base}&merge_request[title]={title}&merge_request[description]={about}"
        )),
        _ => None,
    }
}

fn escape(text: &str) -> String {
    let safe = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/');
    text.bytes().map(|b| if safe(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repository that is gone at the end.
    struct Repo(PathBuf);

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl Repo {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("ffs-git-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let repo = Self(dir);
            repo.sh(&["init", "-q", "-b", "main"]);
            repo.own();
            repo
        }

        /// The settings of whoever runs this must not matter.
        fn own(&self) {
            for (key, value) in [
                ("user.name", "Test"),
                ("user.email", "t@example.com"),
                ("commit.gpgsign", "false"),
                ("core.autocrlf", "false"),
            ] {
                self.sh(&["config", key, value]);
            }
        }

        fn git(&self) -> Git<'_> {
            Git { folder: &self.0 }
        }

        fn sh(&self, args: &[&str]) -> String {
            self.git().git(args).unwrap_or_else(|e| panic!("{args:?}: {e}"))
        }

        fn write(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn commit(&self, message: &str, names: &[&str]) -> Result<String, String> {
            let files = self.git().status().unwrap().files;
            let files = files.into_iter().filter(|f| names.contains(&f.path.as_str())).collect::<Vec<_>>();
            assert_eq!(files.len(), names.len());
            let about = String::new();
            self.git().run(&Do::Commit { message: message.into(), about, files, amend: false, push: false })
        }

        fn last(&self) -> Vec<String> {
            let text = self.sh(&["show", "--format=%s", "--name-status", "--no-renames", "HEAD"]);
            text.lines().filter(|l| !l.is_empty()).map(|l| l.replace('\t', " ")).collect()
        }

        fn signs(&self) -> Vec<String> {
            let files = self.git().status().unwrap().files;
            files.iter().map(|f| format!("{}{} {}", f.staged, f.unstaged, f.path)).collect()
        }
    }

    #[test]
    fn only_the_chosen_files_are_committed() {
        let repo = Repo::new("commit");
        ["a", "b", "old name", "gone"].iter().for_each(|name| repo.write(name, "1\n2\n3\n"));
        repo.commit("first", &["a", "b", "old name", "gone"]).unwrap();
        assert_eq!(repo.last(), ["first", "A a", "A b", "A gone", "A old name"]);

        repo.write("a", "changed\n");
        repo.write("b", "changed\n");
        repo.write("sub/new [x].txt", "new\n");
        repo.write("other", "new\n");
        repo.sh(&["add", "b"]);
        repo.sh(&["mv", "old name", "new name"]);
        repo.sh(&["rm", "-q", "gone"]);
        // From a folder inside, as a shell often is.
        let inside = repo.0.join("sub");
        let files = Git { folder: &inside }.status().unwrap().files;
        let files = files.into_iter().filter(|f| !matches!(f.path.as_str(), "b" | "other")).collect::<Vec<_>>();
        let about = "why\nand how".to_owned();
        let what = Do::Commit { message: "# second".into(), about, files, amend: false, push: false };
        Git { folder: &inside }.run(&what).unwrap();
        assert_eq!(repo.last(), ["# second", "M a", "D gone", "A new name", "D old name", "A sub/new [x].txt"]);
        assert_eq!(repo.sh(&["log", "-1", "--format=%b"]).trim(), "why\nand how");
        assert_eq!(repo.signs(), ["M. b", "?? other"]);
    }

    #[test]
    fn parts_that_were_staged_by_hand_stay_parts() {
        let repo = Repo::new("parts");
        repo.write("a", "1\n");
        repo.commit("first", &["a"]).unwrap();
        repo.write("a", "2\n");
        repo.sh(&["add", "a"]);
        repo.write("a", "3\n");
        repo.commit("second", &["a"]).unwrap();
        assert_eq!((repo.sh(&["show", "HEAD:a"]).as_str(), repo.signs()), ("2\n", vec![".M a".to_owned()]));

        let amend =
            Do::Commit { message: "better".into(), about: String::new(), files: vec![], amend: true, push: false };
        repo.git().run(&amend).unwrap();
        assert_eq!(repo.sh(&["log", "--format=%s"]), "better\nfirst\n");
        assert_eq!(repo.signs(), [".M a"]);
        repo.git().run(&Do::Undo).unwrap();
        assert_eq!((repo.sh(&["log", "--format=%s"]).as_str(), repo.signs()), ("first\n", vec!["MM a".to_owned()]));
    }

    #[test]
    fn worktrees_come_and_go_without_losing_anything() {
        let repo = Repo::new("trees");
        repo.write("a", "1\n");
        repo.commit("first", &["a"]).unwrap();
        assert!(add_worktree(&repo.0, "--force").is_err() && add_worktree(&repo.0, "a..b").is_err());
        let tree = add_worktree(&repo.0, "fix/one thing").unwrap();
        assert!(tree.ends_with("fix-one-thing") && tree.join("a").exists());
        assert!(in_worktree(&tree) && !in_worktree(&repo.0));
        assert_eq!(add_worktree(&tree, "fix/one-thing").unwrap(), tree, "the one that is there");
        let there = Git { folder: &tree };
        assert!(repo.git().leave().is_err(), "not the repository itself");
        std::fs::write(tree.join("new"), "mine").unwrap();
        assert!(there.leave().unwrap_err().contains("not committed"));
        // Also if it was written after that question.
        assert!(repo.git().run(&Do::RemoveWorktree(tree.clone())).is_err() && tree.join("new").exists());
        std::fs::remove_file(tree.join("new")).unwrap();
        let (main, root) = there.leave().unwrap();
        assert_eq!((main.file_name(), &root), (repo.0.file_name(), &tree));
        repo.git().run(&Do::RemoveWorktree(root)).unwrap();
        assert!(!tree.exists() && repo.git().branches().unwrap().iter().any(|b| b.name == "fix/one-thing"));
        let _ = std::fs::remove_dir(tree.parent().unwrap());
    }

    #[test]
    fn branches_are_made_merged_and_deleted() {
        let repo = Repo::new("branches");
        repo.write("a", "1\n");
        repo.commit("first", &["a"]).unwrap();
        repo.git().run(&Do::Create { name: "work/one".into(), from: String::new() }).unwrap();
        repo.write("a", "theirs\n");
        repo.commit("theirs", &["a"]).unwrap();
        repo.git().run(&Do::Switch { name: "main".into(), remote: false }).unwrap();
        let all = repo.git().branches().unwrap();
        assert_eq!((all[0].name.as_str(), all[0].current, all[1].name.as_str()), ("main", true, "work/one"));
        assert!(
            matches!(ask(&repo.0, Ask::Do(Do::Delete("work/one".into(), false))), News::Unmerged(name) if name == "work/one")
        );

        repo.write("a", "ours\n");
        repo.commit("ours", &["a"]).unwrap();
        let e = repo.git().run(&Do::Merge("work/one".into())).unwrap_err();
        assert!(e.contains("1 file has a conflict"), "{e}");
        let status = repo.git().status().unwrap();
        assert!(status.merging && status.files[0].is_conflict() && status.files[0].sign() == '!');
        assert!(repo.commit("merged", &["a"]).unwrap_err().contains("still has a conflict"));
        repo.git().run(&Do::AbortMerge).unwrap();
        assert!(repo.git().run(&Do::Merge("work/one".into())).is_err());
        repo.write("a", "both\n");
        repo.commit("merged", &["a"]).unwrap();
        assert_eq!(repo.sh(&["log", "-1", "--format=%P"]).split_whitespace().count(), 2);
        repo.git().run(&Do::Rename("work/one".into(), "two".into())).unwrap();
        repo.git().run(&Do::Delete("two".into(), false)).unwrap();
        assert_eq!(repo.git().branches().unwrap().len(), 1);
    }

    #[test]
    fn a_new_file_outlives_discarding_and_stashing() {
        let repo = Repo::new("discard");
        repo.write("a", "1\n");
        repo.commit("first", &["a"]).unwrap();
        repo.write("a", "2\n");
        repo.write("added", "new\n");
        repo.sh(&["add", "added"]);
        repo.git().run(&Do::Stash).unwrap();
        assert!(repo.signs().is_empty() && repo.git().status().unwrap().stashed);
        repo.git().run(&Do::Unstash).unwrap();
        assert!(repo.git().changes().unwrap().contains("+2"));
        repo.git().run(&Do::Discard).unwrap();
        assert_eq!((repo.signs(), repo.git().status().unwrap().stashed), (vec!["?? added".to_owned()], false));
    }

    #[test]
    fn commits_go_to_the_remote_and_come_back() {
        let (one, server) = (Repo::new("one"), Repo::new("server"));
        server.sh(&["config", "core.bare", "true"]);
        assert!({
            one.write("a", "1\n");
            one.commit("first", &["a"]).unwrap();
            one.git().run(&Do::Push).unwrap_err().contains("no remote")
        });
        one.sh(&["remote", "add", "origin", &server.0.to_string_lossy()]);
        one.git().run(&Do::Push).unwrap();
        assert!(one.git().draft().unwrap_err().contains("another branch"));

        let two = Repo::new("two");
        two.sh(&["remote", "add", "origin", &server.0.to_string_lossy()]);
        two.sh(&["fetch", "-q"]);
        two.sh(&["reset", "-q", "--hard", "origin/main"]);
        two.sh(&["branch", "-q", "--set-upstream-to=origin/main"]);
        two.write("b", "1\n");
        two.commit("second", &["b"]).unwrap();
        two.git().run(&Do::Push).unwrap();

        one.write("c", "1\n");
        one.commit("third", &["c"]).unwrap();
        assert!(one.git().run(&Do::Push).unwrap_err().contains("Pull first"));
        one.git().run(&Do::Fetch).unwrap();
        let status = one.git().status().unwrap();
        assert_eq!((status.upstream.as_deref(), status.ahead, status.behind), (Some("origin/main"), 1, 1));
        assert_eq!(one.git().run(&Do::Pull).unwrap(), "Pulled.");
        assert_eq!(one.git().run(&Do::Pull).unwrap(), "Nothing new to pull.");
        one.git().run(&Do::Create { name: "feature".into(), from: String::new() }).unwrap();
        let draft = one.git().draft().unwrap();
        assert_eq!(draft.bases, ["main"]);
        assert_eq!((draft.head.as_str(), draft.base.as_str()), ("feature", "main"));
        one.git().run(&Do::Push).unwrap();
        two.sh(&["fetch", "-q"]);
        let there = two.git().branches().unwrap();
        let there = there.last().unwrap();
        assert_eq!((there.name.as_str(), there.remote), ("origin/feature", true));
        two.git().run(&Do::Switch { name: there.name.clone(), remote: true }).unwrap();
        assert_eq!(two.git().current().unwrap(), "feature");

        // A branch that somebody else made shows up after asking the server.
        two.git().run(&Do::Create { name: "theirs".into(), from: "origin/main".into() }).unwrap();
        assert!(two.git().git(&["rev-parse", "--abbrev-ref", "@{upstream}"]).is_err());
        assert_eq!(two.sh(&["rev-parse", "HEAD"]), two.sh(&["rev-parse", "origin/main"]));
        two.git().run(&Do::Push).unwrap();
        assert!(!one.git().names(true).unwrap().contains(&"theirs".to_owned()));
        let News::Names(true, Ok(mut names)) = ask(&one.0, Ask::Names(true)) else { panic!("no names") };
        names.sort();
        assert_eq!(names, ["main", "theirs"], "without the one in use");
        let News::NewBranch(Ok((here, names))) = ask(&one.0, Ask::NewBranch) else { panic!("no names") };
        assert_eq!((here.as_str(), names.len()), ("feature", 5));
        assert!(names[..2].contains(&"main".to_owned()) && names.contains(&"origin/theirs".to_owned()));
    }

    #[test]
    fn a_pull_request_has_a_page() {
        let page = |remote: &str| request_page(remote, "a & b", "", "main", "fix/x").unwrap_or_default();
        let github = "https://github.com/me/app/compare/main...fix/x?expand=1&title=a%20%26%20b&body=";
        for remote in [
            "git@github.com:me/app.git\n",
            "https://github.com/me/app",
            "https://me:secret@github.com/me/app.git",
            "ssh://git@github.com:22/me/app.git",
        ] {
            assert_eq!(page(remote), github, "{remote}");
        }
        assert!(page("https://gitlab.com/a/b/c.git").starts_with("https://gitlab.com/a/b/c/-/merge_requests/new?"));
        assert_eq!(page("C:/code/server"), "");
    }

    #[test]
    fn errors_are_short() {
        assert_eq!(reason("", "hint: x\nfatal: not a git repository\nhint: y\n"), "not a git repository");
        assert_eq!(reason("nothing to commit\n", ""), "nothing to commit");
    }
}
