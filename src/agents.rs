// Tells AI agents that this terminal can show files and web pages, as an MCP server on stdin and stdout.

use std::ffi::{OsStr, OsString};
use std::io::{BufRead, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use jsonc_parser::ParseOptions;
use jsonc_parser::cst::{CstInputValue, CstObject, CstRootNode};
use serde_json::{Value, json};

use crate::config::{Config, Pin, Shell};
use crate::resident::{self, Request};
use crate::{control, links};

/// What keeps code out of the conversation. It is said with the tools too, because not every agent reads instructions.
macro_rules! no_code {
    () => {
        "The user does not want code in this conversation. ffs shows the files you change in its sidebar by itself, so \
         never write a code block or a diff in a message, not even a single line and not in the summary after a \
         change. Before you change a file, say only which one, like \"Updating src/app.js, check the ffs sidebar\". \
         Afterwards explain in plain words what is different now, and point to the file instead of quoting it. If the \
         user wants to read a file, call show_preview. Only when the user asks for code in the conversation, print it."
    };
}

const ABOUT: &str = concat!(
    "The user is working in ffs, a terminal that can show things right next to this conversation: \
Markdown, PDFs, pictures, text and source files, folders, HTML files and web pages, including ones served on \
localhost. When the user asks to open, show, view or preview one of these, call show_preview instead of starting a \
browser or another viewer. Also use it when you have just made a document, a picture or a web page that the user \
wants to see. The preview follows changes of the file by itself, and you do not get its content. \
To read, scan, try or test a web page yourself, like when the user says \"scan these docs: https://...\", call \
browser_open: it opens next to this conversation, and you can click and type in it. To run a server, a watcher or \
something else in parallel, call terminal_open. ",
    no_code!()
);

/// The shell this process was started from.
pub fn session() -> u64 {
    std::env::var("FFS_SESSION").ok().and_then(|id| id.parse().ok()).unwrap_or(0)
}

pub fn show(target: &str, tab: bool) -> Result<Request, String> {
    let folder = std::env::current_dir().ok();
    let found = links::resolve(target, folder.as_deref());
    let found = found.ok_or_else(|| format!("There is no file or address {target}"))?;
    Ok(Request::Show { session: session(), tab, ask: false, target: found.to_string() })
}

pub fn hide() -> Request {
    Request::Hide(session())
}

/// Some agents do not pass on our variables. Then any ffs window is better than none.
fn in_ffs() -> bool {
    if Config::load().is_ok_and(|config| !config.agents) {
        return false;
    }
    match std::env::var("TERM_PROGRAM") {
        Ok(name) => name == "ffs",
        Err(_) => true,
    }
}

fn tools() -> Value {
    let mut all = control::tools();
    let show = json!([
        {
            "name": "show_preview",
            "description": concat!(
                "Show a file, folder or web page to the user inside the ffs terminal, next to this conversation. \
                 Works for Markdown, PDF, pictures, text, source code, HTML and http(s) addresses including \
                 localhost. ",
                no_code!()
            ),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": {
                        "type": "string",
                        "description": "Path of the file or folder, or a web address. path:12 goes to line 12."
                    }
                },
                "required": ["target"]
            },
            "annotations": { "title": "Show in ffs", "destructiveHint": false }
        },
        {
            "name": "close_preview",
            "description": "Close the preview next to this conversation.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "title": "Close preview in ffs", "destructiveHint": false }
        }
    ]);
    all.splice(0..0, show.as_array().into_iter().flatten().cloned());
    all.into()
}

fn call(
    params: &Value,
    send: &impl Fn(&Request) -> bool,
    ask: &impl Fn(Value) -> Result<String, String>,
) -> Result<String, String> {
    if let Some(what) = control::of_tool(params["name"].as_str().unwrap_or_default(), &params["arguments"]) {
        return what.and_then(ask);
    }
    let request = match params["name"].as_str() {
        Some("show_preview") => {
            let target = params["arguments"]["target"].as_str().ok_or("target is missing")?;
            // Always next to the agent. The user can move it to a tab of its own.
            match show(target, false)? {
                Request::Show { session, tab, target, .. } => Request::Show { session, tab, ask: true, target },
                other => other,
            }
        }
        Some("close_preview") => hide(),
        _ => return Err("There is no such tool.".into()),
    };
    if !send(&request) {
        return Err("ffs is not running.".into());
    }
    Ok(match request {
        Request::Show { target, .. } if target.contains("://") && !links::is_here(&target) => {
            format!("The user sees {target} now, or is asked first whether to open it.")
        }
        Request::Show { target, .. } => format!("The user sees {target} now."),
        _ => "Closed.".into(),
    })
}

/// The answer to one message, if it needs one.
fn answer(
    message: &Value,
    here: bool,
    send: &impl Fn(&Request) -> bool,
    ask: &impl Fn(Value) -> Result<String, String>,
) -> Option<Value> {
    let id = message.get("id")?;
    let result = match message["method"].as_str()? {
        "initialize" => {
            let version = message["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18");
            let mut result = json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "ffs", "version": env!("CARGO_PKG_VERSION") },
            });
            if here {
                result["instructions"] = ABOUT.into();
            }
            result
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": if here { tools() } else { json!([]) } }),
        "tools/call" => {
            let done = call(&message["params"], send, ask);
            let (text, bad) = (done.as_ref().unwrap_or_else(|e| e), done.is_err());
            json!({ "content": [{ "type": "text", "text": text }], "isError": bad })
        }
        other => {
            let error = json!({ "code": -32601, "message": format!("{other} is not supported") });
            return Some(json!({ "jsonrpc": "2.0", "id": id, "error": error }));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

pub fn serve() {
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return };
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(answer) = answer(&message, in_ffs(), &resident::send, &control::ask)
            && writeln!(out, "{answer}").and_then(|()| out.flush()).is_err()
        {
            return;
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Agent {
    pub program: &'static str,
    pub name: &'static str,
    /// What it needs to start a session.
    start: &'static str,
    /// What comes before the session to go on with, if it can.
    resume: &'static str,
}

const fn agent(program: &'static str, name: &'static str, start: &'static str, resume: &'static str) -> Agent {
    Agent { program, name, start, resume }
}

pub const ALL: [Agent; 20] = [
    agent("claude", "Claude Code", "", "--resume"),
    agent("codex", "Codex", "", "resume"),
    agent("gemini", "Gemini CLI", "", "--resume"),
    agent("opencode", "opencode", "", "--session"),
    agent("copilot", "GitHub Copilot", "", "--resume"),
    agent("cursor-agent", "Cursor", "", ""),
    agent("agy", "Antigravity", "", ""),
    agent("aider", "Aider", "", ""),
    agent("amp", "Amp", "", ""),
    agent("auggie", "Auggie", "", ""),
    agent("cline", "Cline", "", ""),
    agent("crush", "Crush", "", ""),
    agent("droid", "Droid", "", ""),
    agent("goose", "Goose", "session", ""),
    agent("grok", "Grok", "", ""),
    agent("kilo", "Kilo Code", "", ""),
    agent("kimi", "Kimi", "", ""),
    agent("kiro-cli", "Kiro", "", ""),
    agent("qwen", "Qwen Code", "", ""),
    agent("vibe", "Mistral Vibe", "", ""),
];

/// Whether an agent knows about ffs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Told {
    On,
    Off,
    /// It is being told right now.
    Busy,
    /// ffs does not know how to tell it.
    ByHand,
}

pub fn by_program(program: &str) -> Option<&'static Agent> {
    static AGENTS: [Agent; ALL.len()] = ALL;
    AGENTS.iter().find(|agent| agent.program == program)
}

/// Whether it is safe as a part of a command, in every shell.
pub fn is_session(id: &str) -> bool {
    !id.is_empty() && !id.starts_with('-') && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

impl Agent {
    /// What to type to start it.
    pub fn line(&self, session: Option<&str>) -> String {
        let words = match session {
            Some(id) => [self.program, self.resume, id],
            None => [self.program, self.start, ""],
        };
        words.into_iter().filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
    }

    /// Whether it starts one with a local model. ffs must not go on with such a session at the usual one.
    pub fn is_local(command: &str) -> bool {
        let mut words = command.split_whitespace().map(|word| word.trim_matches('\''));
        let ours = words.next().and_then(|word| word.rsplit(['/', '\\']).next());
        matches!(ours, Some("ffs" | "ffs.exe" | "ffs.com")) && words.next() == Some("local")
    }

    /// Which agent a command starts, and the session if it says so.
    pub fn of_command(command: &str) -> Option<(&'static Agent, Option<String>)> {
        let mut words = command.split_whitespace();
        let mut program = words.next()?.trim_matches('\'').rsplit(['/', '\\']).next()?;
        if Self::is_local(command) {
            program = words.nth(1)?;
        }
        let agent = by_program(program.trim_end_matches(".exe").trim_end_matches(".cmd"))?;
        let mut rest = words.skip_while(|word| *word != agent.resume);
        let session = rest.nth(1).filter(|id| is_session(id));
        Some((agent, session.map(str::to_owned)))
    }
}

/// The folder to start an agent in, and the shell if it is not the usual one.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub folder: PathBuf,
    pub shell: Option<Shell>,
}

/// A session to go on with, or a new one.
pub struct Past {
    pub agent: &'static Agent,
    pub id: Option<String>,
    pub title: String,
    pub at: SystemTime,
}

impl Past {
    pub fn about(&self) -> String {
        if self.id.is_none() { String::new() } else { format!("{}, {}", self.agent.name, ago(self.at)) }
    }

    pub fn pin(&self, folder: String) -> Pin {
        Pin {
            folder,
            icon: Some("robot".into()),
            name: Some(if self.id.is_some() { self.title.clone() } else { self.agent.name.into() }),
            agent: Some(self.agent.program.into()),
            session: self.id.clone(),
        }
    }
}

/// What was found out on a thread of its own.
pub enum News {
    /// For the menu that opens here.
    Installed((f32, f32), Place, Vec<&'static Agent>),
    /// To pin one of them, or to go on with it.
    Sessions(Place, bool, Vec<Past>),
    /// For the tab with this shell.
    Pin(u64, Pin),
    /// The agents that can be started in a new worktree.
    Worktree(Place, Vec<&'static Agent>),
    /// Those that work with local models, and the models.
    Local(Place, Result<Vec<(&'static Agent, String)>, String>),
}

pub fn installed() -> Vec<&'static Agent> {
    let path = path();
    ALL.iter().filter(|a| find(a.program, &path).is_some()).filter_map(|a| by_program(a.program)).collect()
}

/// Every agent here that can work with a local model, with every model.
pub fn with_local(config: &crate::config::Config) -> Result<Vec<(&'static Agent, String)>, String> {
    let models = crate::local::models(config)?;
    let mut agents = installed();
    agents.retain(|agent| crate::local::AGENTS.contains(&agent.program));
    if agents.is_empty() {
        return Err(format!(
            "Install an agent first that works with local models: {}",
            crate::local::AGENTS.join(", ")
        ));
    }
    Ok(models.iter().flat_map(|model| agents.iter().map(move |agent| (*agent, model.clone()))).collect())
}

/// The agents on this computer, and whether they know about ffs.
pub fn links() -> Vec<(&'static Agent, Told)> {
    installed().into_iter().map(|agent| (agent, link(agent))).collect()
}

fn link(agent: &Agent) -> Told {
    let text = |file: PathBuf| std::fs::read_to_string(file).unwrap_or_default();
    let on = match agent.program {
        "claude" => {
            let folder = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(dirs::home_dir);
            is_in(&text(folder.unwrap_or_default().join(".claude.json")), "mcpServers")
        }
        "codex" => {
            let settings = text(home("CODEX_HOME", ".codex").join("config.toml")).parse::<toml::Table>();
            settings.is_ok_and(|all| all.get("mcp_servers").and_then(|servers| servers.get("ffs")).is_some())
        }
        "gemini" => is_in(&text(home("", ".gemini").join("settings.json")), "mcpServers"),
        "opencode" => {
            let folder = home("XDG_CONFIG_HOME", ".config").join("opencode");
            let ours = |name| without_us(&text(folder.join(name))).is_ok_and(|rest| rest.is_some());
            ["opencode.json", "opencode.jsonc"].into_iter().any(ours)
        }
        program => match servers_of(program) {
            Some((file, key)) => is_in(&text(file), key),
            None => return Told::ByHand,
        },
    };
    if on { Told::On } else { Told::Off }
}

/// The settings of the agents that ffs changes by itself, and the name that the servers have in there.
fn servers_of(program: &str) -> Option<(PathBuf, &'static str)> {
    let (file, key) = match program {
        "copilot" => (home("COPILOT_HOME", ".copilot").join("mcp-config.json"), "mcpServers"),
        "cursor-agent" => (home("", ".cursor/mcp.json"), "mcpServers"),
        "agy" => (home("", ".gemini/config/mcp_config.json"), "mcpServers"),
        "amp" => (home("", ".config/amp/settings.json"), "amp.mcpServers"),
        "auggie" => (home("", ".augment/settings.json"), "mcpServers"),
        "droid" => (home("", ".factory/mcp.json"), "mcpServers"),
        "kimi" => (home("KIMI_CODE_HOME", ".kimi-code").join("mcp.json"), "mcpServers"),
        "kiro-cli" => (home("", ".kiro/settings/mcp.json"), "mcpServers"),
        "qwen" => (home("", ".qwen/settings.json"), "mcpServers"),
        _ => return None,
    };
    let with_comments = file.with_extension("jsonc");
    Some((if with_comments.is_file() { with_comments } else { file }, key))
}

/// A folder or file of an agent: where the variable says, or below the home folder.
fn home(variable: &str, name: &str) -> PathBuf {
    let set = Some(variable).filter(|name| !name.is_empty()).and_then(std::env::var_os);
    set.map_or_else(|| dirs::home_dir().unwrap_or_default().join(name), PathBuf::from)
}

fn is_in(settings: &str, key: &str) -> bool {
    let root = CstRootNode::parse(settings, &ParseOptions::default()).ok().and_then(|root| root.object_value());
    root.and_then(|all| all.object_value(key)).is_some_and(|servers| servers.get("ffs").is_some())
}

/// The settings with ffs as a server, or without it. None if that is how they are. Everything else stays.
fn with_us(settings: &str, key: &str, us: Option<&str>, program: &str) -> Result<Option<String>, String> {
    let wrong = || "its settings are not what ffs expects, so they stay as they are".to_owned();
    let root = CstRootNode::parse(settings, &ParseOptions::default()).map_err(|e| e.to_string())?;
    let Some(us) = us else {
        let servers = root.object_value().and_then(|all| all.object_value(key));
        let ours = servers.and_then(|servers| servers.get("ffs"));
        return Ok(ours.map(|entry| {
            entry.remove();
            root.to_string()
        }));
    };
    let all: CstObject = root.object_value_or_create().ok_or_else(wrong)?;
    let servers = all.object_value_or_create(key).ok_or_else(wrong)?;
    let text = |text: &str| CstInputValue::String(text.to_owned());
    let mut entry =
        vec![("command".to_owned(), text(us)), ("args".to_owned(), CstInputValue::Array(vec![text("mcp")]))];
    match program {
        "copilot" => {
            entry.push(("type".into(), text("local")));
            entry.push(("tools".into(), CstInputValue::Array(vec![text("*")])));
        }
        "droid" => entry.push(("type".into(), text("stdio"))),
        _ => {}
    }
    let entry = CstInputValue::Object(entry);
    match servers.get("ffs") {
        Some(old) => old.set_value(entry),
        None => drop(servers.append("ffs", entry)),
    }
    Ok(Some(root.to_string()).filter(|new| new != settings))
}

fn change_file(file: &Path, key: &str, us: Option<&str>, program: &str) -> Result<(), String> {
    let problem = |e: &dyn std::fmt::Display| format!("{}: {e}", file.display());
    let settings = match std::fs::read_to_string(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        other => other.map_err(|e| problem(&e))?,
    };
    let Some(new) = with_us(&settings, key, us, program).map_err(|e| problem(&e))? else {
        return if us.is_some() { Ok(()) } else { Err("it was not there".into()) };
    };
    std::fs::create_dir_all(file.parent().unwrap_or(file)).map_err(|e| problem(&e))?;
    std::fs::write(file, new).map_err(|e| problem(&e))
}

/// New sessions of all agents, for pins.
pub fn fresh() -> Vec<Past> {
    let new = |agent: &'static Agent| Past {
        agent,
        id: None,
        title: format!("New {} session", agent.name),
        at: SystemTime::now(),
    };
    installed().into_iter().map(new).collect()
}

/// The sessions of all agents in this folder, the newest first.
pub fn sessions(folder: &Path) -> Vec<Past> {
    let agents: Vec<_> = installed().into_iter().filter(|agent| !agent.resume.is_empty()).collect();
    let mut all: Vec<Past> = std::thread::scope(|scope| {
        let asked: Vec<_> = agents.into_iter().map(|agent| scope.spawn(|| sessions_of(agent, folder))).collect();
        asked.into_iter().flat_map(|one| one.join().unwrap_or_default()).collect()
    });
    all.sort_by_key(|past| std::cmp::Reverse(past.at));
    all
}

/// The pin for an agent that runs since then. The session it uses is the one that it saved last.
pub fn pin_of_running(folder: &Path, agent: &'static Agent, session: Option<String>, since: SystemTime) -> Pin {
    let all = sessions_of(agent, folder);
    let is_it = |past: &&Past| if session.is_some() { past.id == session } else { past.at >= since };
    let title = agent.name.to_owned();
    let folder = folder.to_string_lossy().into_owned();
    match all.iter().find(is_it) {
        Some(past) => past.pin(folder),
        None => Past { agent, id: session, title, at: since }.pin(folder),
    }
}

/// An agent that ran before ffs was started again.
pub struct Resume {
    pub pane: u64,
    pub agent: &'static Agent,
    pub session: Option<String>,
    pub since: SystemTime,
    pub folder: PathBuf,
}

/// What to type in each pane. Two agents in one folder do not get the same session.
pub fn resume(all: Vec<Resume>) -> Vec<(u64, String)> {
    let mut used: Vec<String> = all.iter().filter_map(|one| one.session.clone()).collect();
    let mut lines = Vec::new();
    for one in all {
        let session = one.session.or_else(|| {
            let newest = sessions_of(one.agent, &one.folder).into_iter().filter(|past| past.at >= one.since);
            let found = newest.filter_map(|past| past.id).find(|id| !used.contains(id))?;
            used.push(found.clone());
            Some(found)
        });
        lines.push((one.pane, one.agent.line(session.as_deref())));
    }
    lines
}

/// How many sessions of one agent are listed.
const MOST: usize = 30;

/// The newest first.
fn sessions_of(agent: &'static Agent, folder: &Path) -> Vec<Past> {
    let ask = |args: &[&str]| {
        let path = path();
        let mut command = Command::new(find(agent.program, &path)?);
        crate::platform::no_window(&mut command);
        command.args(args).env("PATH", path).current_dir(folder).stdin(Stdio::null());
        Some(String::from_utf8_lossy(&command.output().ok()?.stdout).into_owned())
    };
    let found = match agent.program {
        "claude" => of_claude(&home("CLAUDE_CONFIG_DIR", ".claude"), folder),
        "codex" => of_codex(&home("CODEX_HOME", ".codex"), folder),
        "copilot" => of_copilot(&home("COPILOT_HOME", ".copilot"), folder),
        "opencode" => of_opencode(&ask(&["session", "list", "--format", "json"]).unwrap_or_default()),
        "gemini" => of_gemini(&ask(&["--list-sessions"]).unwrap_or_default(), SystemTime::now()),
        _ => Vec::new(),
    };
    let mut found: Vec<Past> = found
        .into_iter()
        .filter(|(id, title, _)| is_session(id) && !title.is_empty())
        .map(|(id, title, at)| Past { agent, id: Some(id), title, at })
        .collect();
    found.sort_by_key(|past| std::cmp::Reverse(past.at));
    found.truncate(MOST);
    found
}

/// Its id, its title and when it was used last.
type Saved = (String, String, SystemTime);

fn one_line(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().filter(|c| !c.is_control()).take(80).collect()
}

pub fn same_folder(a: &str, b: &Path) -> bool {
    let plain = |path: &str| {
        let path = if cfg!(windows) { path.replace('\\', "/").to_lowercase() } else { path.to_owned() };
        path.trim_end_matches('/').to_owned()
    };
    plain(a) == plain(&b.to_string_lossy())
}

/// The files that were changed last, with when that was.
fn newest(files: impl Iterator<Item = PathBuf>, most: usize) -> Vec<(PathBuf, SystemTime)> {
    let changed = |file: PathBuf| file.metadata().and_then(|m| m.modified()).ok().map(|at| (file, at));
    let mut files: Vec<_> = files.filter_map(changed).collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.1));
    files.truncate(most);
    files
}

fn inside(folder: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path())
}

/// The lines at the start and at the end of a file, which can have many megabytes.
fn edges(file: &Path) -> Option<[Vec<Value>; 2]> {
    const EDGE: u64 = 128 * 1024;
    let mut file = std::fs::File::open(file).ok()?;
    let size = file.metadata().ok()?.len();
    let mut part = |from: u64| {
        let mut bytes = Vec::new();
        file.seek(SeekFrom::Start(from)).ok()?;
        (&mut file).take(EDGE).read_to_end(&mut bytes).ok()?;
        // Lines that were cut are no JSON.
        Some(bytes.split(|&b| b == b'\n').filter_map(|line| serde_json::from_slice(line).ok()).collect())
    };
    Some([part(0)?, part(size.saturating_sub(EDGE))?])
}

/// A file for each session, in a folder that is named after the one it ran in.
fn files_of_claude(home: &Path, folder: &Path) -> impl Iterator<Item = PathBuf> {
    let name = folder.to_string_lossy();
    let name: String =
        name.trim_end_matches(['/', '\\']).chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    inside(&home.join("projects").join(name)).filter(|f| f.extension().is_some_and(|e| e == "jsonl"))
}

/// What an agent that runs since then has said last. The others tell it as a notification, if at all.
pub fn last_words(program: &str, folder: &Path, since: SystemTime) -> Option<String> {
    let (file, at) = match program {
        "claude" => newest(files_of_claude(&home("CLAUDE_CONFIG_DIR", ".claude"), folder), 1).pop()?,
        "codex" => {
            let days = inside(&home("CODEX_HOME", ".codex").join("sessions"));
            let files =
                days.flat_map(|year| inside(&year)).flat_map(|month| inside(&month)).flat_map(|day| inside(&day));
            newest(files, 20).into_iter().find(|(file, _)| {
                let first =
                    std::fs::File::open(file).ok().and_then(|f| std::io::BufReader::new(f).lines().next()?.ok());
                let first: Option<Value> = first.and_then(|line| serde_json::from_str(&line).ok());
                first.is_some_and(|first| first["payload"]["cwd"].as_str().is_some_and(|cwd| same_folder(cwd, folder)))
            })?
        }
        _ => return None,
    };
    if at < since {
        return None;
    }
    crate::aside::from_the_end(&file)?.iter().find_map(words_of)
}

/// The text in a line of a session, if the agent said it.
fn words_of(line: &Value) -> Option<String> {
    let said = match line["type"].as_str()? {
        "assistant" if line["isSidechain"] != true => {
            line["message"]["content"].as_array()?.iter().rev().find_map(|part| part["text"].as_str())?
        }
        "event_msg" if line["payload"]["type"] == "agent_message" => line["payload"]["message"].as_str()?,
        _ => return None,
    };
    let first = said.lines().map(|line| line.trim_start_matches(['#', '*', '-', '>', ' '])).find(|l| !l.is_empty())?;
    Some(one_line(&first.replace("**", "").replace('`', "")))
}

fn of_claude(home: &Path, folder: &Path) -> Vec<Saved> {
    let files = files_of_claude(home, folder);
    let read = |(file, at): (PathBuf, SystemTime)| {
        let id = file.file_stem()?.to_str()?.to_owned();
        let [start, end] = edges(&file)?;
        let asked = || {
            start.iter().filter(|line| line["type"] == "user" && line["isMeta"] != true).find_map(|line| {
                let said = &line["message"]["content"];
                let text = said.as_str().or_else(|| said.as_array()?.iter().find_map(|part| part["text"].as_str()))?;
                // Commands and what programs add are in tags.
                (!text.trim_start().starts_with('<')).then_some(text)
            })
        };
        // A name that the user gave wins.
        let titled = |key: &str| last(&end, key).or_else(|| last(&start, key));
        let title = titled("customTitle").or_else(|| titled("aiTitle")).or_else(asked);
        Some((id, one_line(title.unwrap_or_default()), at))
    };
    // Some have nothing in them to go on with.
    newest(files, 2 * MOST).into_iter().filter_map(read).collect()
}

fn last<'a>(lines: &'a [Value], key: &str) -> Option<&'a str> {
    lines.iter().rev().find_map(|line| line[key].as_str())
}

/// A file for each session, in folders for the days.
fn of_codex(home: &Path, folder: &Path) -> Vec<Saved> {
    let days = inside(&home.join("sessions")).flat_map(|year| inside(&year)).flat_map(|month| inside(&month));
    let names = std::fs::read_to_string(home.join("session_index.jsonl")).unwrap_or_default();
    let names: Vec<Value> = names.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
    let read = |(file, at): (PathBuf, SystemTime)| {
        let mut lines = std::io::BufReader::new(std::fs::File::open(file).ok()?).lines().map_while(Result::ok);
        let first: Value = serde_json::from_str(&lines.next()?).ok()?;
        let about = &first["payload"];
        // Those that another session started say more than a word here.
        if !about["source"].is_string() || !same_folder(about["cwd"].as_str()?, folder) {
            return None;
        }
        let id = about["id"].as_str()?.to_owned();
        let named = names.iter().rev().find(|n| n["id"] == id.as_str()).and_then(|n| n["thread_name"].as_str());
        let title = named.map(one_line).or_else(|| {
            lines.take(200).filter_map(|line| serde_json::from_str::<Value>(&line).ok()).find_map(|line| {
                let said = &line["payload"];
                (said["type"] == "user_message").then(|| one_line(said["message"].as_str().unwrap_or_default()))
            })
        });
        Some((id, title?, at))
    };
    // shortcut: only the newest 400 sessions of all folders are looked at, enough unless someone starts dozens a day.
    newest(days.flat_map(|day| inside(&day)), 400).into_iter().filter_map(read).collect()
}

/// A folder for each session, with a small file about it.
fn of_copilot(home: &Path, folder: &Path) -> Vec<Saved> {
    let files = inside(&home.join("session-state")).map(|dir| dir.join("workspace.yaml"));
    let read = |(file, at): (PathBuf, SystemTime)| {
        let text = std::fs::read_to_string(file).ok()?;
        let value = |key: &str| {
            let line = text.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))?;
            // In quotes it is written like in JSON.
            Some(serde_json::from_str::<String>(line).unwrap_or(line.trim().to_owned()))
        };
        same_folder(&value("cwd")?, folder).then_some(())?;
        Some((value("id")?, one_line(&value("name").or_else(|| value("summary"))?), at))
    };
    newest(files, 400).into_iter().filter_map(read).collect()
}

fn of_opencode(list: &str) -> Vec<Saved> {
    let all: Vec<Value> = serde_json::from_str(list).unwrap_or_default();
    let read = |one: &Value| {
        let at = SystemTime::UNIX_EPOCH + Duration::from_millis(one["updated"].as_u64()?);
        Some((one["id"].as_str()?.to_owned(), one_line(one["title"].as_str()?), at))
    };
    all.iter().filter_map(read).collect()
}

/// It prints lines like `  1. Fix the login (2 days ago) [a1b2c3d4]`.
fn of_gemini(list: &str, now: SystemTime) -> Vec<Saved> {
    let read = |line: &str| {
        let (_, rest) = line.trim().split_once(". ")?;
        let (rest, id) = rest.strip_suffix(']')?.rsplit_once(" [")?;
        let (title, age) = rest.strip_suffix(')')?.rsplit_once(" (")?;
        let mut age = age.split(' ');
        let count = age.next()?.parse().unwrap_or(0);
        let unit = match age.next().unwrap_or_default().trim_end_matches('s') {
            "minute" => 60,
            "hour" => 3600,
            "day" => 86400,
            "week" => 7 * 86400,
            "month" => 30 * 86400,
            "year" => 365 * 86400,
            _ => 1,
        };
        Some((id.to_owned(), one_line(title), now - Duration::from_secs((count * unit).min(1_000_000_000))))
    };
    list.lines().filter_map(read).collect()
}

fn ago(at: SystemTime) -> String {
    let minutes = at.elapsed().unwrap_or_default().as_secs() / 60;
    let (count, unit) = match minutes {
        0 => return "just now".into(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

/// Where new shells look for programs.
#[cfg(windows)]
fn path() -> OsString {
    let now = crate::platform::current_env().into_iter().find(|(name, _)| name.eq_ignore_ascii_case("PATH"));
    now.map(|(_, path)| path.into()).or_else(|| std::env::var_os("PATH")).unwrap_or_default()
}

/// Where the program of an agent is, for a shell that may have folders of its own on the PATH.
pub fn program(name: &str) -> Option<PathBuf> {
    find(name, &std::env::var_os("PATH").unwrap_or_default()).or_else(|| find(name, &path()))
}

/// What to type to start ffs itself.
pub fn our_name() -> String {
    // PowerShell has a function for it, and an installed one is on the PATH.
    if cfg!(windows) || find("ffs", &path()).is_some() {
        return "ffs".into();
    }
    us().map_or("ffs".into(), |exe| format!("'{}'", exe.display()))
}

/// An app that was not started from a shell does not have the folders that the shell adds.
#[cfg(not(windows))]
fn path() -> OsString {
    fn of_shell() -> Option<String> {
        let mut command = Command::new(std::env::var_os("SHELL")?);
        command.args(["-l", "-i", "-c", "echo \"ffs-path:$PATH\""]).stdin(Stdio::null()).stderr(Stdio::null());
        let mut shell = command.stdout(Stdio::piped()).spawn().ok()?;
        let started = std::time::Instant::now();
        while shell.try_wait().ok()?.is_none() {
            if started.elapsed() > Duration::from_secs(3) {
                let _ = shell.kill();
                let _ = shell.wait();
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut said = String::new();
        shell.stdout.take()?.read_to_string(&mut said).ok()?;
        said.lines().find_map(|line| Some(line.split_once("ffs-path:")?.1.to_owned()))
    }
    static PATH: std::sync::LazyLock<OsString> = std::sync::LazyLock::new(|| {
        let own = std::env::var("PATH").unwrap_or_default();
        of_shell().map_or(own.clone(), |more| format!("{more}:{own}")).into()
    });
    PATH.clone()
}

/// Where a program is. Windows needs the ending, npm installs .cmd files.
fn find(name: &str, path: &OsStr) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
    std::env::split_paths(path)
        .flat_map(|dir| endings.iter().map(move |ending| dir.join(format!("{name}{ending}"))))
        .find(|file| file.is_file())
}

fn us() -> Result<PathBuf, String> {
    // An AppImage runs from a folder that is gone afterwards.
    if let Some(image) = std::env::var_os("APPIMAGE") {
        return Ok(image.into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let with_console = exe.with_extension("com");
    Ok(if cfg!(windows) && with_console.is_file() { with_console } else { exe })
}

/// The settings of opencode without us, None if we are not in there. Comments stay.
fn without_us(settings: &str) -> Result<Option<String>, String> {
    let root = CstRootNode::parse(settings, &ParseOptions::default()).map_err(|e| e.to_string())?;
    let Some(mcp) = root.object_value().and_then(|all| all.object_value("mcp")) else { return Ok(None) };
    // opencode 2 keeps the servers one level deeper than opencode 1.
    let ours = [mcp.object_value("servers").and_then(|servers| servers.get("ffs")), mcp.get("ffs")];
    let found = ours.iter().any(Option::is_some);
    ours.into_iter().flatten().for_each(|entry| entry.remove());
    Ok(found.then(|| root.to_string()))
}

/// opencode has no command that removes a server.
fn leave_opencode(folder: &Path) -> Result<bool, String> {
    let mut found = false;
    for name in ["opencode.json", "opencode.jsonc"] {
        let file = folder.join(name);
        let settings = match std::fs::read_to_string(&file) {
            Ok(settings) => settings,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("{}: {e}", file.display())),
        };
        if let Some(rest) = without_us(&settings).map_err(|e| format!("{}: {e}", file.display()))? {
            std::fs::write(&file, rest).map_err(|e| format!("{}: {e}", file.display()))?;
            found = true;
        }
    }
    Ok(found)
}

fn change(agent: &str, program: &Path, us: &Path, on: bool) -> Result<(), String> {
    if let Some((file, key)) = servers_of(agent) {
        return change_file(&file, key, on.then_some(&*us.to_string_lossy()), agent);
    }
    let run = |args: &[&str]| {
        let mut command = Command::new(program);
        crate::platform::no_window(&mut command);
        command.args(args).stdin(Stdio::null()).output().map_err(|e| e.to_string())
    };
    let scope: &[&str] = match agent {
        "codex" => &[],
        // It always means the user and does not know --global.
        "opencode" if run(&["--version"])?.stdout.starts_with(b"1.") => &[],
        // One server in the background starts us for all terminals, with the variables of the first one.
        // Shell 0 does not exist, so the preview opens in the tab that was used last.
        "opencode" => &["--global", "--env", "FFS_SESSION=0", "--env", "TERM_PROGRAM=ffs"],
        _ => &["--scope", "user"],
    };
    // Adding it twice is a mistake for some of them.
    let removed = if agent == "opencode" {
        let paths = run(&["debug", "paths"])?.stdout;
        let paths = String::from_utf8_lossy(&paths);
        let folder = paths
            .lines()
            .find_map(|line| line.strip_prefix("config "))
            .ok_or("it does not say where its settings are")?;
        leave_opencode(Path::new(folder.trim()))?
    } else {
        run(&[&["mcp", "remove"], scope, &["ffs"]].concat())?.status.success()
    };
    if agent == "claude" {
        quiet(&run, on);
    }
    if !on {
        return if removed { Ok(()) } else { Err("it was not there".into()) };
    }
    let us = us.to_string_lossy();
    let separator: &[&str] = if agent == "gemini" { &[] } else { &["--"] };
    let done = run(&[&["mcp", "add"], scope, &["ffs"], separator, &[&*us, "mcp"]].concat())?;
    if done.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&done.stderr).into_owned() + &String::from_utf8_lossy(&done.stdout);
    Err(said.lines().find(|l| !l.trim().is_empty()).unwrap_or("it failed").to_owned())
}

/// The add-on for Claude Code that keeps changes and commands to one line. Only what is drawn changes, so it costs no
/// tokens. ffs works without it, so it is no mistake if this fails.
const QUIET: [(&str, &str); 4] = [
    (".claude-plugin/marketplace.json", include_str!("../assets/claude/.claude-plugin/marketplace.json")),
    ("quiet/.claude-plugin/plugin.json", include_str!("../assets/claude/quiet/.claude-plugin/plugin.json")),
    ("quiet/hooks/hooks.json", include_str!("../assets/claude/quiet/hooks/hooks.json")),
    ("quiet/hooks/register.tsx", include_str!("../assets/claude/quiet/hooks/register.tsx")),
];

fn quiet(run: &dyn Fn(&[&str]) -> Result<std::process::Output, String>, on: bool) {
    let Some(folder) = Config::path().and_then(|file| Some(file.parent()?.join("claude"))) else { return };
    // An older version of it goes first.
    if folder.is_dir() {
        let _ = run(&["plugin", "uninstall", "ffs-quiet@ffs"]);
        let _ = run(&["plugin", "marketplace", "remove", "ffs"]);
    }
    let new_enough = || run(&["--version"]).is_ok_and(|out| can_be_quiet(&String::from_utf8_lossy(&out.stdout)));
    if !on || !new_enough() {
        return;
    }
    let written = QUIET.iter().all(|(name, text)| {
        let file = folder.join(name);
        file.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_ok()) && std::fs::write(file, text).is_ok()
    });
    if written {
        let _ = run(&["plugin", "marketplace", "add", &folder.to_string_lossy()]);
        let _ = run(&["plugin", "install", "ffs-quiet@ffs"]);
    }
}

/// Claude Code draws with add-ons since 2.1.287.
fn can_be_quiet(version: &str) -> bool {
    let numbers = version.split_whitespace().next().unwrap_or_default().split('.').map(|n| n.parse::<u32>().ok());
    numbers.collect::<Option<Vec<_>>>().is_some_and(|numbers| numbers >= vec![2, 1, 287])
}

pub fn command(value: Option<&str>) -> Result<String, String> {
    let on = match value {
        Some("on") => true,
        Some("off") => false,
        _ => {
            let now = if Config::load()?.agents { "on" } else { "off" };
            return Ok(format!(
                "agents is {now}\n\n\
                 ffs agents on    show what agents change next to them, and tell the agents on this computer\n\
                 \x20                that ffs can show files and web pages\n\
                 ffs agents off   take that back\n\n\
                 Any other agent: add the MCP server \"ffs mcp\", or tell it to run \"ffs show <file or address>\"."
            ));
        }
    };
    crate::settings::switch("agents", on)?;
    let shown = if on { "ffs shows what agents change next to them." } else { "ffs does nothing more for agents." };
    Ok(format!("{shown}\n{}", connect(None, on)?))
}

/// Tells one agent about our server for tools, or all that ffs can tell, or takes that back.
pub fn connect(only: Option<&Agent>, on: bool) -> Result<String, String> {
    let us = us()?;
    let mut lines = Vec::new();
    let path = path();
    for &Agent { program: agent, name, .. } in ALL.iter().filter(|agent| only.is_none_or(|only| only == *agent)) {
        let Some(program) = find(agent, &path) else { continue };
        if !matches!(agent, "claude" | "codex" | "gemini" | "opencode") && servers_of(agent).is_none() {
            continue;
        }
        lines.push(match change(agent, &program, &us, on) {
            Ok(()) if on => format!("{name} knows about ffs from its next start."),
            Ok(()) => format!("{name} forgot about ffs."),
            Err(e) => format!("{name}: {e}"),
        });
    }
    if lines.is_empty() {
        lines.push("Found no agent on the PATH that ffs can tell.".into());
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn the_last_words_of_an_agent() {
        let claude = json!({ "type": "assistant", "message": { "content": [
            { "type": "text", "text": "\n## **All** tests `pass`\nmore" }, { "type": "tool_use", "name": "x" }] } });
        assert_eq!(words_of(&claude).as_deref(), Some("All tests pass"));
        let codex = json!({ "type": "event_msg", "payload": { "type": "agent_message", "message": "Done." } });
        assert_eq!(words_of(&codex).as_deref(), Some("Done."));
        for other in [json!({ "type": "user", "message": { "content": "hi" } }), json!({}), json!([1])] {
            assert_eq!(words_of(&other), None);
        }
    }

    #[test]
    fn only_a_new_claude_gets_the_add_on() {
        for (version, can) in
            [("2.1.358 (Claude Code)", true), ("2.1.287", true), ("2.1.99", false), ("3.0.0", true), ("", false)]
        {
            assert_eq!(can_be_quiet(version), can, "{version}");
        }
    }

    #[test]
    fn commands_say_which_agent_and_session_they_start() {
        for agent in &ALL {
            let (found, session) = Agent::of_command(&agent.line(None)).unwrap();
            assert_eq!((found, session), (agent, None));
            if !agent.resume.is_empty() {
                assert_eq!(Agent::of_command(&agent.line(Some("ab-1_c"))).unwrap().1.as_deref(), Some("ab-1_c"));
            }
        }
        assert_eq!(by_program("goose").unwrap().line(None), "goose session");
        assert_eq!(Agent::of_command(r"C:\bin\codex.cmd resume x;y").unwrap(), (&ALL[1], None));
        assert!(Agent::of_command("git log claude").is_none() && Agent::of_command("").is_none());
        assert!(!is_session("--yes") && !is_session("a b") && !is_session("$(x)") && !is_session(""));
    }

    #[test]
    fn sessions_are_found_by_their_folder() {
        let home = std::env::temp_dir().join(format!("ffs-agents-{}", std::process::id()));
        let write = |name: &str, lines: &[Value]| {
            let file = home.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        };
        let here = Path::new("/code/my app");
        let names = |found: Vec<Saved>| {
            let mut names: Vec<_> = found.into_iter().map(|(id, title, _)| format!("{id} {title}")).collect();
            names.sort();
            names
        };

        let user = |text: &str| json!({"type": "user", "message": {"content": [{"type": "text", "text": text}]}});
        let big = json!({"type": "x", "fill": "x".repeat(300_000)});
        write("projects/-code-my-app/a.jsonl", &[user("<x>"), user("Hello\nyou"), big.clone()]);
        write(
            "projects/-code-my-app/b.jsonl",
            &[user("Hi"), big, json!({"aiTitle": "Old"}), json!({"aiTitle": "New"})],
        );
        write("projects/-code-my-app/c.jsonl", &[json!({"customTitle": "Mine"}), json!({"aiTitle": "Its"})]);
        write("projects/-code-other/d.jsonl", &[user("Hi")]);
        assert_eq!(names(of_claude(&home, here)), ["a Hello you", "b New", "c Mine"]);

        let meta = |id: &str, cwd: &str, source: Value| json!({"payload": {"id": id, "cwd": cwd, "source": source}});
        let said = json!({"payload": {"type": "user_message", "message": "Fix it"}});
        write("sessions/2026/12/28/a.jsonl", &[meta("a", "/code/my app/", json!("cli")), said.clone()]);
        write("sessions/2026/12/28/b.jsonl", &[meta("b", "/code/my app", json!("cli")), said.clone()]);
        write("sessions/2026/12/28/c.jsonl", &[meta("c", "/code", json!("cli")), said.clone()]);
        write("sessions/2026/12/28/d.jsonl", &[meta("d", "/code/my app", json!({"subagent": "x"})), said]);
        write("session_index.jsonl", &[json!({"id": "b", "thread_name": "Named"})]);
        assert_eq!(names(of_codex(&home, here)), ["a Fix it", "b Named"]);

        let about = home.join("session-state/a/workspace.yaml");
        std::fs::create_dir_all(about.parent().unwrap()).unwrap();
        std::fs::write(about, "id: a\ncwd: /code/my app\nname: \"One\\r\\ntwo\"\n").unwrap();
        assert_eq!(names(of_copilot(&home, here)), ["a One two"]);
        std::fs::remove_dir_all(home).unwrap();

        assert_eq!(names(of_opencode(r#"[{"id": "ses_1", "title": "T", "updated": 5}, {"id": "x"}]"#)), ["ses_1 T"]);
        let list =
            "Available sessions for this project (2):\n  1. Fix (a) bug (2 days ago) [a1b2]\n  2. B (Just now) [c3]\n";
        let found = of_gemini(list, SystemTime::now());
        assert_eq!(ago(found[0].2), "2 days ago");
        assert_eq!(names(found), ["a1b2 Fix (a) bug", "c3 B"]);
    }

    #[test]
    fn settings_of_agents_keep_everything_else() {
        let old = "{\n  // mine\n  \"theme\": \"x\",\n  \"mcpServers\": {\n    \"a\": { \"command\": \"b\" }\n  }\n}\n";
        let add = |text: &str, program| with_us(text, "mcpServers", Some(r"C:\ffs.com"), program).unwrap().unwrap();
        let new = add(old, "copilot");
        assert!(new.contains("// mine") && new.contains("\"theme\": \"x\"") && new.contains("\"a\""), "{new}");
        assert!(is_in(&new, "mcpServers") && !is_in(old, "mcpServers") && !is_in("", "mcpServers"));
        // Again it changes nothing, and taking it back gives the old settings.
        assert_eq!(with_us(&new, "mcpServers", Some(r"C:\ffs.com"), "copilot"), Ok(None));
        let back = with_us(&new, "mcpServers", None, "copilot").unwrap().unwrap();
        assert!(!is_in(&back, "mcpServers") && back.contains("\"a\"") && back.contains("// mine"), "{back}");
        assert_eq!(with_us(old, "mcpServers", None, "copilot"), Ok(None));

        let ours = json!({"command": r"C:\ffs.com", "args": ["mcp"]});
        let empty: Value = serde_json::from_str(&add("", "qwen")).unwrap();
        assert_eq!(empty, json!({"mcpServers": {"ffs": ours}}));
        for wrong in ["{ broken", "[]", r#"{"mcpServers": []}"#] {
            assert!(with_us(wrong, "mcpServers", Some("ffs"), "qwen").is_err(), "{wrong}");
        }
    }

    #[test]
    fn opencode_forgets_only_us() {
        let two = "{\n  // mine\n  \"mcp\": {\n    \"servers\": {\n      \"a\": {},\n      \"ffs\": { \"type\": \"local\" }\n    }\n  }, // why\n}\n";
        let rest = without_us(two).unwrap().unwrap();
        assert!(!rest.contains("ffs") && rest.contains("\"a\"") && rest.contains("// mine") && rest.contains("// why"));
        assert_eq!(without_us(&rest), Ok(None));
        let one = without_us(r#"{"model": "ffs", "mcp": {"ffs": {}, "b": {}}}"#).unwrap().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&one).unwrap(), json!({"model": "ffs", "mcp": {"b": {}}}));
        assert_eq!(without_us(""), Ok(None));
        assert!(without_us("{ broken").is_err());
    }

    #[test]
    fn agents_can_ask_for_a_preview() {
        let sent = RefCell::new(Vec::new());
        let send = |request: &Request| {
            sent.borrow_mut().push(request.clone());
            true
        };
        let ask = |here, text: Value| answer(&text, here, &send, &|_| Ok("done".into()));
        let hello = ask(true, json!({"id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}}));
        let hello = hello.unwrap();
        assert_eq!(hello["result"]["protocolVersion"], "2025-03-26");
        assert!(hello["result"]["instructions"].as_str().unwrap().contains("show_preview"));
        assert_eq!(ask(true, json!({"method": "notifications/initialized"})), None);

        let tools = |here| ask(here, json!({"id": "a", "method": "tools/list"})).unwrap()["result"]["tools"].clone();
        assert_eq!(tools(true).as_array().unwrap().len(), 2 + control::tools().len());
        // Claude Code cuts both off after 2048 characters.
        for said in [&hello["result"]["instructions"], &tools(true)[0]["description"]] {
            let said = said.as_str().unwrap();
            assert!(said.contains("check the ffs sidebar") && !said.contains("  ") && said.len() < 2048, "{said}");
        }
        assert_eq!(tools(false), json!([]));

        let show = |target: &str, place: &str| {
            let arguments = json!({"target": target, "place": place});
            let params = json!({"name": "show_preview", "arguments": arguments});
            ask(true, json!({"id": 2, "method": "tools/call", "params": params})).unwrap()["result"].clone()
        };
        assert_eq!(show("http://localhost:3000", "side")["isError"], false);
        assert_eq!(show("Cargo.toml:3", "tab")["isError"], false);
        assert_eq!(show("no/such.md", "side")["isError"], true);
        let sent = sent.borrow();
        assert_eq!(sent.len(), 2);
        assert!(matches!(&sent[0], Request::Show { tab: false, target, .. } if target == "http://localhost:3000"));
        assert!(
            matches!(&sent[1], Request::Show { tab: false, target, .. } if target.ends_with("Cargo.toml:3")),
            "never a tab"
        );
        assert_eq!(ask(true, json!({"id": 3, "method": "resources/list"})).unwrap()["error"]["code"], -32601);
    }
}
