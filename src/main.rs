#![cfg_attr(windows, windows_subsystem = "windows")]

#[macro_use]
mod log;

mod access;
mod agents;
mod app;
mod aside;
mod backdrop;
mod bidi;
mod blocks;
mod boxdraw;
mod command;
mod complete;
mod config;
mod control;
mod cursor;
mod draw;
mod edits;
mod font;
mod form;
mod fx;
mod git;
mod gpu;
#[cfg(windows)]
mod handoff;
mod history;
mod keys;
mod links;
mod local;
mod marks;
mod menu;
mod motion;
mod packs;
mod page;
mod panes;
mod pictures;
mod platform;
mod preview;
mod prompt;
mod pty;
mod record;
mod remote;
mod resident;
mod search;
mod select;
mod session;
mod settings;
mod shell;
mod ssh;
mod theme;
mod tray;
mod ui;
mod update;
mod video;
mod wallpaper;
mod warm;
mod web;
mod why;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::LazyLock;
use std::time::Instant;

use winit::event_loop::EventLoop;
use winit::window::WindowId;

pub enum UserEvent {
    Term(u64, alacritty_terminal::event::Event),
    Shell(u64, session::ShellEvent),
    Spare(Result<Box<warm::Spare>, String>),
    GpuReady(Result<Box<gpu::Gpu>, String>),
    GpuLost,
    ConfigChanged,
    Wallpaper(wallpaper::Wallpaper, Result<image::RgbaImage, String>),
    /// The next picture of a video behind the text is there.
    Frame,
    Recorded(Result<PathBuf, String>),
    Picture(PathBuf),
    /// A video that was added to the ones to choose from.
    Video(Result<PathBuf, String>),
    /// The agent in this session has changed files, with the documents among them.
    Edited(u64, Vec<PathBuf>),
    /// Which agents there are, and whether they know about ffs.
    Links(Vec<(&'static agents::Agent, agents::Told)>),
    /// What came out of telling the agents about ffs.
    Connected(Result<String, String>),
    Fonts(Vec<PathBuf>),
    /// The file of a theme for the prompt was chosen in this window.
    PromptFile(WindowId, PathBuf),
    /// A theme for the prompt was added under this name, or why not.
    Prompt(WindowId, Result<String, String>),
    LookForUpdate,
    /// What was found, and whether the user asked.
    Update(Result<Option<String>, String>, bool),
    UpdateFailed(String),
    Request(resident::Request),
    Preview(u64, links::Target, Result<Box<preview::Loaded>, String>),
    PreviewChanged(u64),
    PageTitle(u64, String),
    /// A page wants to open another one in a new window.
    PageOpens(u64, String),
    Git(WindowId, PathBuf, Box<git::News>),
    Agents(WindowId, agents::News),
    /// Where new terminals open.
    StartFolder(PathBuf),
    /// A folder for one of the pins.
    Pinned(usize, PathBuf),
    Remote(remote::Ask),
    /// Something about the sessions without a window, and where the answer goes.
    Sessions(String, std::sync::mpsc::SyncSender<Result<String, String>>),
    /// What a script or an agent wants, and where the answer goes.
    Control(Box<serde_json::Value>, app::Reply),
    /// What the sidebar says about these sessions.
    Aside(Vec<(u64, aside::Aside)>),
    /// The command that a local model made, or why there is none.
    Answer(WindowId, Result<String, String>),
    /// What to type in these sessions, so that their agents go on.
    Resume(Vec<(u64, String)>),
    /// A slow folder was read, so there may be more to suggest.
    FolderRead,
    /// From a screen reader.
    Access(accesskit_winit::Event),
    /// The key for the drop-down window, from anywhere.
    DropDown,
    #[cfg(windows)]
    Guest(handoff::Guest),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::Access(event)
    }
}

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
static TRACE: LazyLock<bool> = LazyLock::new(|| std::env::var_os("FFS_TRACE").is_some());

pub fn trace(label: &str) {
    if *TRACE {
        eprintln!("ffs: {label} {:.1} ms", START.elapsed().as_secs_f64() * 1e3);
    }
}

const HELP: &str = "ffs, a fast, animated terminal

  ffs            open a window
  ffs <folder>   open a window in that folder
  ffs drop-down  show or hide a window at the top of the screen, for a
                 key of your desktop. ffs drop-down-key has one of its own
  ffs quit       close every window and stop ffs

  ffs show <file or address>   look at it next to the shell: Markdown, PDF,
                               pictures, text, folders, HTML, web pages
  ffs show --tab <...>         in a tab of its own
  ffs show --close
  ffs detach [name]            this tab goes on without a window, as in tmux
  ffs sessions                 the ones that do
  ffs attach [name]            bring one back
  ffs end <name>               stop one

  ffs panes                    the terminals that are open, with their numbers
  ffs new right -- npm run dev     a split, or a tab without right or down
  ffs new --worktree <branch>      in a folder of its own for that branch
  ffs type <pane> <text>       type in one, or ffs press <pane> Ctrl+C
  ffs read <pane>              what it shows, once ffs wait <pane> is done
  ffs close <pane>
  ffs browser open <address>   a page next to the shell that agents and scripts can
                               read, click, type, press, scroll, wait, back, close
  ffs agent-control ask        whether they may: ask, on or off

  ffs ssh <server>             ssh with command blocks, nothing is installed there

  ffs local                    the models on this computer, from Ollama or others
  ffs local claude             an agent with one, or codex, opencode, aider, goose
  ffs local use <model>        the one to take, and ffs local at <address>
  ffs local ask <words>        ask it for a command

  ffs agents on                show what AI agents change next to them, and tell the
                               agents on this computer about ffs show
  ffs default-terminal on      open programs and scripts in ffs (Windows 11)

  ffs remote on                let your phone or another ffs use your sessions, in the same network
  ffs remote                   whether it is on, and the paired devices with what they may do
  ffs remote pair              a code for one more device
  ffs remote files on <device> let it open your files, or off
  ffs remote remove <device>   disconnect a device for good
  ffs remote join <code>       work in the terminal of another computer
  ffs remote off

  ffs settings               every setting and its value
  ffs theme dracula          change one, in all open windows too
  ffs theme                  what there is to choose from
  ffs wallpaper desktop ascii 60   on Windows it moves with a live wallpaper
  ffs wallpaper night-city   a video, also your own: .mp4, .gif
  ffs cursor-animation fire
  ffs typing blur
  ffs font ~/Downloads/Hack.ttf   add a font file and use it
  ffs start-folder ~/code         where new terminals open
  ffs zen on                      only the terminal, with nothing around it
  ffs restore all                 what opens again after a restart: all, tabs, off
  ffs sidebar-info off            no pull requests and ports in the sidebar
  ffs window here                 new windows open with this size, in this place
  ffs pin-to-top on               stay in front of the windows of other programs
  ffs prompt agnoster             what stands before a command
  ffs prompt add <file or address> [name]   a theme of Oh My Posh
  ffs prompt remove <name>

  ffs add <address or zip>   add a pack of themes and effects
  ffs packs                  the packs you have
  ffs remove <pack>

  ffs shell                  the shells you have
  ffs shell git-bash         start this one in new tabs

  ffs update                 install the newest ffs
  ffs why-slow               what makes your shell start slowly
  ffs log                    what went wrong, for a bug report

  ffs --version
  ffs --help";

fn main() -> ExitCode {
    LazyLock::force(&START);
    // SAFETY: no other thread is running yet.
    unsafe {
        std::env::remove_var("WT_SESSION");
        std::env::remove_var("WT_PROFILE_ID");
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let Some(done) = control::command(&args) {
        return say(done.as_ref().unwrap_or_else(|e| e), done.is_ok());
    }
    if let Some(done) = settings::command_line(&args) {
        return say(done.as_ref().unwrap_or_else(|e| e), done.is_ok());
    }
    let say_result = |done: Result<String, String>| say(done.as_ref().unwrap_or_else(|e| e), done.is_ok());
    let dir = match args[..] {
        [] => session::start_dir(),
        ["show", "--close"] => {
            let sent = resident::send(&agents::hide());
            return if sent { ExitCode::SUCCESS } else { say("ffs is not running.", false) };
        }
        ["show", target] | ["show", "--tab", target] | ["show", target, "--tab"] => {
            return match agents::show(target, args.len() == 3) {
                Ok(request) => open(Some(session::start_dir()), Some(request)),
                Err(e) => say(&e, false),
            };
        }
        ["ssh", ref rest @ ..] => return ssh::run(rest),
        ["local", ref rest @ ..] => return local::run(rest),
        ["drop-down"] => return open(None, Some(resident::Request::DropDown)),
        ["mcp"] => {
            agents::serve();
            return ExitCode::SUCCESS;
        }
        ["agents"] => return say_result(agents::command(None)),
        ["agents", value] => return say_result(agents::command(Some(value))),
        #[cfg(windows)]
        ["default-terminal"] => return say_result(handoff::command(None)),
        #[cfg(windows)]
        ["default-terminal", value] => return say_result(handoff::command(Some(value))),
        #[cfg(not(windows))]
        ["default-terminal", ..] => {
            return say("Choose the default terminal in the settings of your desktop.", false);
        }
        // Windows starts us like this when a program needs a terminal.
        ["-Embedding"] => return open(None, None),
        ["--background"] if resident::running() => return ExitCode::SUCCESS,
        ["--background"] => return open(None, None),
        ["--sign-in"] => {
            if !config::Config::load().is_ok_and(|config| config.sign_in) {
                return say_result(platform::start_at_sign_in(false).map(|()| "ffs does not start at sign-in.".into()));
            }
            return if resident::running() { ExitCode::SUCCESS } else { open(None, None) };
        }
        ["--help" | "-h"] => return say(HELP, true),
        ["--version" | "-V"] => return say(concat!("ffs ", env!("CARGO_PKG_VERSION")), true),
        ["update"] => return say_result(update()),
        // The shells ask this when ffs writes their prompt.
        ["--prompt", ref about @ ..] => {
            let Some(text) = prompt::command(about) else { return ExitCode::FAILURE };
            use std::io::Write;
            return if std::io::stdout().write_all(text.as_bytes()).is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        ["sessions" | "detach" | "attach" | "end", ..] => return say_result(sessions(&args)),
        ["log"] => return say_result(log::show()),
        ["why-slow"] => return say_result(why::report()),
        ["add", from] => return say_result(packs::add(from)),
        ["remove", name] => return say_result(packs::remove(name)),
        ["packs"] => return say(&packs::list(), true),
        ["quit"] => {
            let stopped = resident::send(&resident::Request::Quit);
            return say(if stopped { "ffs stopped." } else { "ffs is not running." }, true);
        }
        [dir] => match std::path::absolute(dir) {
            Ok(dir) if dir.is_dir() => dir,
            _ => return say(&format!("There is no folder named {dir}. See ffs --help."), false),
        },
        _ => return say(HELP, false),
    };
    open(Some(dir), None)
}

/// The answer starts with a line that says whether it worked.
fn sessions(args: &[&str]) -> Result<String, String> {
    platform::let_others_take_focus();
    let own = std::env::var("FFS_SESSION").unwrap_or("0".into());
    let words = match args {
        // For test/smoke.sh.
        ["sessions", "poke", rest @ ..] => format!("poke {own} {}", rest.join(" ")),
        _ => format!("{} {own} {}", args[0], args[1..].join(" ")),
    };
    match resident::ask(&resident::Request::Sessions(words)) {
        Some(answer) => match answer.split_once('\n') {
            Some(("yes", text)) => Ok(text.into()),
            Some((_, text)) => Err(text.into()),
            None => Err("ffs does not answer.".into()),
        },
        None => Err("ffs is not running, so there are no sessions.".into()),
    }
}

fn update() -> Result<String, String> {
    let Some(version) = update::look()? else {
        return Ok(format!("ffs {} is the newest one.", update::current()));
    };
    if !update::can_install() {
        update::open_page();
        return Ok(format!("ffs {version} is out. Its download page is open in your browser."));
    }
    // The one that runs can show what goes wrong.
    if !resident::send(&resident::Request::Update(version.clone())) {
        update::install()?;
    }
    Ok(format!("Downloading ffs {version}. All ffs windows will close, then the new ffs opens."))
}

/// Asks the ffs that runs already, or starts with a window in this folder.
fn open(dir: Option<PathBuf>, request: Option<resident::Request>) -> ExitCode {
    platform::let_others_take_focus();
    let ask = request.clone().or(dir.clone().map(resident::Request::Open));
    if ask.is_some_and(|ask| resident::send(&ask)) {
        trace("handed to the running ffs");
        return ExitCode::SUCCESS;
    }
    log::catch_crashes();
    font::warm_up();
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(e) => return say(&format!("ffs cannot open windows here: {e}"), false),
    };
    let proxy = event_loop.create_proxy();
    let ask = event_loop.create_proxy();
    let (sessions, steps) = (event_loop.create_proxy(), event_loop.create_proxy());
    remote::start(move |question| drop(ask.send_event(UserEvent::Remote(question))));
    let resident = resident::serve(
        move |request| drop(proxy.send_event(UserEvent::Request(request))),
        move |request| match request {
            resident::Request::Remote(words) => {
                let none = || "no\nThere is no folder for settings.".into();
                Some(remote::get().map_or_else(none, |remote| remote.command(words)))
            }
            resident::Request::Sessions(words) => {
                let (reply, answer) = std::sync::mpsc::sync_channel(1);
                let _ = sessions.send_event(UserEvent::Sessions(words.clone(), reply));
                let answer = answer.recv_timeout(std::time::Duration::from_secs(5));
                Some(match answer.unwrap_or(Err("ffs does not answer.".into())) {
                    Ok(text) => format!("yes\n{text}"),
                    Err(text) => format!("no\n{text}"),
                })
            }
            resident::Request::Control(what) => {
                let send = |step: &serde_json::Value, wait| {
                    let (reply, answer) = std::sync::mpsc::sync_channel(1);
                    let _ = steps.send_event(UserEvent::Control(Box::new(step.clone()), reply));
                    answer.recv_timeout(wait).unwrap_or(Err("There is no answer yet. Try it again.".into()))
                };
                let what = serde_json::from_str(what).map_err(|e| format!("That is not a request: {e}"));
                Some(match what.and_then(|what| control::drive(&what, &send)) {
                    Ok(text) => format!("yes\n{text}"),
                    Err(text) => format!("no\n{text}"),
                })
            }
            _ => None,
        },
    );
    if let Err(e) = &resident {
        log!("later windows will open on their own: {e}");
    }
    #[cfg(windows)]
    {
        let proxy = event_loop.create_proxy();
        handoff::listen(move |guest| drop(proxy.send_event(UserEvent::Guest(guest))));
    }
    let mut app = app::App::new(event_loop.create_proxy(), dir, request, resident.is_ok());
    match event_loop.run_app(&mut app) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => say(&format!("ffs stopped: {e}"), false),
    }
}

fn say(text: &str, ok: bool) -> ExitCode {
    platform::attach_console();
    if ok {
        println!("{text}");
        ExitCode::SUCCESS
    } else {
        eprintln!("{text}");
        ExitCode::FAILURE
    }
}
