// Lets paired phones and computers in the same network use the sessions of this ffs. Off by default, and then no port is open.

mod files;
pub mod peer;
mod server;
pub mod stream;
#[cfg(test)]
mod tests;
mod transport;

use std::path::{Path, PathBuf};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use alacritty_terminal::event::EventListener;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::Term;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use qrcodegen::{QrCode, QrCodeEcc};
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::resident::{self, Request};
use crate::session::{GridSize, lock};
use crate::{platform, pty, settings};
pub use server::offer;
use stream::{Next, Tap, Viewer};
use transport::{Conn, Identity, Port, Print, hex};

const CODE_LASTS: Duration = Duration::from_secs(5 * 60);
/// Wrong codes until a new one is needed.
const TRIES: u8 = 5;
const DECIDE: Duration = Duration::from_secs(2 * 60);

pub const WARNING: &str = "A paired device can type in your shells and run programs, just like you. Browsing and \
getting files is off until you turn it on for that device, but what it types in a shell can still read them. Pair \
only devices of people you trust.";
const HELP: &str = "If a device cannot connect:
  - Both have to be in the same network. Guest networks often keep devices apart.
  - Windows asks once whether ffs may use the network. If you said no, allow ffs in
    Windows Security, Firewall & network protection, Allow an app through firewall.
  - The computer has to be awake. ffs keeps it from falling asleep, but not from
    sleeping when you close the lid.";

/// What the server needs from the windows.
pub enum Ask {
    Sessions(SyncSender<Vec<Info>>),
    /// A new session in this folder, maybe that of a pin with this key.
    Open(PathBuf, Option<String>, SyncSender<Result<u64, String>>),
    Attach(u64, SyncSender<Option<Wire>>),
    /// The phone that uses a session sets its size. Without one, it has left.
    Size {
        session: u64,
        viewer: u64,
        phone: String,
        size: Option<GridSize>,
        /// It works here together with whoever sits at this computer, so the size has to fit both.
        shared: bool,
        /// The phone asked for its own size, also while a window here shows the session.
        fit: bool,
    },
    /// A session of another computer, as a tab here.
    Join(peer::Peer),
    /// The sessions of another computer, to choose one.
    Choose(Vec<peer::Peer>),
    /// Something to tell the user.
    Say(String),
    Approve(Newcomer),
    /// Something that is shown has changed.
    Changed,
    Failed(String),
    ShowCode,
}

/// A phone that wants to be paired.
pub struct Newcomer {
    pub name: String,
    /// The phone shows the same digits.
    pub check: String,
    pub reply: SyncSender<bool>,
    pub until: Instant,
}

#[derive(Serialize)]
pub struct Info {
    pub id: u64,
    pub name: String,
    pub shell: String,
    pub folder: Option<PathBuf>,
    pub branch: Option<String>,
    /// The command that runs, or nothing at a prompt.
    pub running: Option<String>,
    pub alert: bool,
}

/// The ends of a session that a phone talks to directly, so the windows never wait for it.
pub struct Wire {
    tap: Arc<Tap>,
    pty: pty::Handle,
    next: Box<dyn Fn(&Viewer) -> Next + Send + Sync>,
}

impl Wire {
    pub fn new<T: EventListener + Send + 'static>(
        term: Arc<FairMutex<Term<T>>>,
        tap: Arc<Tap>,
        pty: pty::Handle,
    ) -> Self {
        let output = tap.clone();
        Self { tap, pty, next: Box::new(move |viewer| viewer.next(&output, &term)) }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Phone {
    /// The fingerprint of its certificate.
    id: String,
    name: String,
    /// In seconds since 1970.
    seen: u64,
    /// It may look at files and get them. Phones that were paired before this could be chosen were allowed to.
    #[serde(default = "yes")]
    files: bool,
    /// Another ffs, not a phone.
    #[serde(default)]
    computer: bool,
}

fn yes() -> bool {
    true
}

/// A paired device, for the settings panel.
#[derive(Clone)]
pub struct Device {
    pub name: String,
    /// Whether it is connected, or when it was.
    pub how: String,
    pub files: bool,
    pub computer: bool,
}

impl Device {
    pub fn access(&self) -> &'static str {
        if self.files { "Terminal, servers, files" } else { "Terminal, servers" }
    }
}

struct Code {
    text: String,
    until: Instant,
    tries: u8,
}

struct Open {
    port: Port,
    print: Print,
    _awake: platform::Awake,
}

#[derive(Default)]
struct State {
    open: Option<Open>,
    phones: Vec<Phone>,
    code: Option<Code>,
    live: Vec<(Print, Weak<Conn>)>,
    /// Folders of HTML files that are being looked at, by a random name.
    views: Vec<(String, PathBuf)>,
}

pub struct Remote {
    ask: Box<dyn Fn(Ask) + Send + Sync>,
    folder: PathBuf,
    state: Mutex<State>,
}

/// For the settings panel.
#[derive(Default)]
pub struct Status {
    pub on: bool,
    pub place: String,
    pub code: Option<(QrCode, Duration)>,
    pub phones: Vec<Device>,
    /// The names of computers that this one can join.
    pub computers: Vec<String>,
}

static REMOTE: OnceLock<Arc<Remote>> = OnceLock::new();

/// Only in the ffs that has the windows.
pub fn start(ask: impl Fn(Ask) + Send + Sync + 'static) {
    if let Some(data) = Config::data_dir() {
        let _ = REMOTE.set(Remote::new(data.join("remote"), ask));
    }
}

pub fn get() -> Option<&'static Arc<Remote>> {
    REMOTE.get()
}

pub fn random(bytes: usize) -> String {
    let mut all = vec![0; bytes];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut all).expect("the system has random numbers");
    URL_SAFE_NO_PAD.encode(all)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs())
}

/// Both sides compute this from the certificates they see, so nobody can sit in between.
fn check(pc: &Print, phone: &Print) -> String {
    let both = transport::print_of(&[&b"ffs remote"[..], pc, phone].concat());
    let number = u32::from_be_bytes([both[0], both[1], both[2], both[3]]) % 1_000_000;
    format!("{:03} {:03}", number / 1000, number % 1000)
}

fn ago(seen: u64) -> String {
    let passed = now().saturating_sub(seen);
    match passed {
        _ if seen == 0 => "never connected".into(),
        0..=119 => "seen just now".into(),
        120..=7199 => format!("seen {} minutes ago", passed / 60),
        7200..=172_799 => format!("seen {} hours ago", passed / 3600),
        _ => format!("seen {} days ago", passed / 86400),
    }
}

impl Remote {
    fn new(folder: PathBuf, ask: impl Fn(Ask) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { ask: Box::new(ask), folder, state: Mutex::default() })
    }

    /// Opens the port, if it is not open.
    pub fn open(self: &Arc<Self>) -> Result<(), String> {
        let mut state = lock(&self.state);
        if state.open.is_some() {
            return Ok(());
        }
        state.phones = read_phones(&self.folder)?;
        let identity = Identity::load(&self.folder)?;
        let remote = Arc::downgrade(self);
        let port = Port::open(&identity, &platform::computer_name(), move |conn| {
            if let Some(remote) = remote.upgrade() {
                server::serve(&remote, &conn);
            }
        })?;
        state.open = Some(Open { port, print: identity.print, _awake: platform::Awake::new() });
        drop(state);
        (self.ask)(Ask::Changed);
        Ok(())
    }

    pub fn close(&self) {
        let mut state = lock(&self.state);
        let open = state.open.take();
        (state.code, state.views) = (None, Vec::new());
        let live = std::mem::take(&mut state.live);
        drop(state);
        live.iter().filter_map(|(_, conn)| conn.upgrade()).for_each(|conn| conn.close());
        if open.is_some() {
            (self.ask)(Ask::Changed);
        }
    }

    pub fn is_open(&self) -> bool {
        lock(&self.state).open.is_some()
    }

    /// Makes a code for one phone. The one before no longer works.
    pub fn new_code(&self) -> Result<(), String> {
        let mut state = lock(&self.state);
        if state.open.is_none() {
            return Err("Remote access is off. Turn it on with: ffs remote on".into());
        }
        state.code = Some(Code { text: random(12), until: Instant::now() + CODE_LASTS, tries: 0 });
        Ok(())
    }

    /// What the QR code says.
    pub fn link(&self) -> Option<(String, Duration)> {
        let state = lock(&self.state);
        let (open, code) = (state.open.as_ref()?, state.code.as_ref()?);
        let left = code.until.checked_duration_since(Instant::now())?;
        let places: Vec<String> = transport::addresses().iter().take(4).map(|ip| ip.to_string()).collect();
        let print = URL_SAFE_NO_PAD.encode(open.print);
        let link = format!("ffs-remote:1:{print}:{}:{}:{}", code.text, open.port.number, places.join(","));
        Some((link, left))
    }

    pub fn status(&self) -> Status {
        let code = self.link().and_then(|(link, left)| {
            // Asking for the addresses is not free, so callers should not do this for every frame.
            Some((QrCode::encode_text(&link, QrCodeEcc::Medium).ok()?, left))
        });
        let state = lock(&self.state);
        let connected =
            |phone: &Phone| state.live.iter().any(|(print, conn)| hex(print) == phone.id && conn.strong_count() > 0);
        let phones = state.phones.iter().map(|phone| {
            let how = if connected(phone) { "connected".into() } else { ago(phone.seen) };
            Device { name: phone.name.clone(), how, files: phone.files, computer: phone.computer }
        });
        let place = state.open.as_ref().map_or(String::new(), |open| {
            let ip =
                transport::addresses().first().map_or("no network".into(), |ip| format!("{ip}:{}", open.port.number));
            format!("{}, {ip}", platform::computer_name())
        });
        let computers = peer::known(&self.folder).unwrap_or_default().into_iter().map(|c| c.name).collect();
        Status { on: state.open.is_some(), place, code, phones: phones.collect(), computers }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Where a device with this name is. Without an open port, the list is read first.
    fn device(&self, state: &mut State, name: &str) -> Result<usize, String> {
        if state.open.is_none() {
            state.phones = read_phones(&self.folder)?;
        }
        state.phones.iter().position(|p| p.name.eq_ignore_ascii_case(name)).ok_or_else(|| {
            let names: Vec<&str> = state.phones.iter().map(|p| p.name.as_str()).collect();
            let known =
                if names.is_empty() { "No device is paired.".into() } else { format!("Paired: {}", names.join(", ")) };
            format!("There is no device named {name}. {known}")
        })
    }

    /// Lets a device look at files, or takes that back.
    pub fn allow_files(&self, name: &str, allow: bool) -> Result<String, String> {
        let mut state = lock(&self.state);
        let i = self.device(&mut state, name)?;
        let mut phones = state.phones.clone();
        phones[i].files = allow;
        write_phones(&self.folder, &phones)?;
        let (id, name) = (phones[i].id.clone(), phones[i].name.clone());
        state.phones = phones;
        // What it is getting right now ends too. It comes back by itself for the rest.
        let live: Vec<_> = state.live.iter().filter(|(print, _)| !allow && hex(print) == id).cloned().collect();
        drop(state);
        live.iter().filter_map(|(_, conn)| conn.upgrade()).for_each(|conn| conn.close());
        (self.ask)(Ask::Changed);
        Ok(if allow { format!("{name} can open files now.") } else { format!("{name} can no longer open files.") })
    }

    fn may_open_files(&self, print: &Print) -> bool {
        let id = hex(print);
        lock(&self.state).phones.iter().any(|p| p.id == id && p.files)
    }

    pub fn remove(&self, name: &str) -> Result<String, String> {
        let mut state = lock(&self.state);
        let i = self.device(&mut state, name)?;
        let mut rest = state.phones.clone();
        let gone = rest.remove(i);
        write_phones(&self.folder, &rest)?;
        state.phones = rest;
        let (cut, live) = std::mem::take(&mut state.live).into_iter().partition(|(print, _)| hex(print) == gone.id);
        state.live = live;
        drop(state);
        let cut: Vec<(Print, Weak<Conn>)> = cut;
        cut.iter().filter_map(|(_, conn)| conn.upgrade()).for_each(|conn| conn.close());
        (self.ask)(Ask::Changed);
        Ok(format!("{} can no longer connect.", gone.name))
    }

    /// Lets a connection of a paired phone in, and remembers it so it can be cut.
    fn enter(&self, conn: &Arc<Conn>) -> Option<String> {
        let mut state = lock(&self.state);
        state.open.as_ref()?;
        state.live.retain(|(_, conn)| conn.strong_count() > 0);
        let id = hex(&conn.phone);
        let phone = state.phones.iter_mut().find(|p| p.id == id)?;
        let name = phone.name.clone();
        let was = std::mem::replace(&mut phone.seen, now());
        let first = !state.live.iter().any(|(print, _)| *print == conn.phone);
        state.live.push((conn.phone, Arc::downgrade(conn)));
        if now() - was.min(now()) > 60
            && let Err(e) = write_phones(&self.folder, &state.phones)
        {
            log!("{e}");
        }
        drop(state);
        if first {
            (self.ask)(Ask::Changed);
        }
        Some(name)
    }

    /// Asks the user. The code is used up, whatever they say.
    fn pair(&self, conn: &Conn, code: &str, name: &str, computer: bool, waiting: impl FnOnce()) -> Result<(), String> {
        const OLD: &str = "This code no longer works. Show a new one on the computer.";
        let id = hex(&conn.phone);
        let mut state = lock(&self.state);
        let pc = state.open.as_ref().ok_or(OLD)?.print;
        if state.phones.iter().any(|p| p.id == id) {
            return Ok(());
        }
        let valid = state.code.as_mut().filter(|code| code.until > Instant::now()).ok_or(OLD)?;
        // Compared by their hashes, so the time it takes says nothing about the code.
        if transport::print_of(valid.text.as_bytes()) != transport::print_of(code.as_bytes()) {
            valid.tries += 1;
            if valid.tries >= TRIES {
                state.code = None;
            }
            return Err("This is not the code that the computer shows.".into());
        }
        state.code = None;
        drop(state);
        let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
        let name = if name.trim().is_empty() { "Device".to_owned() } else { name.trim().to_owned() };
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let request =
            Newcomer { name: name.clone(), check: check(&pc, &conn.phone), reply, until: Instant::now() + DECIDE };
        (self.ask)(Ask::Approve(request));
        waiting();
        let allowed = answer.recv_timeout(DECIDE).unwrap_or(false);
        let mut state = lock(&self.state);
        if !allowed || state.open.is_none() {
            return Err("The computer did not allow this device.".into());
        }
        let taken = |name: &str| state.phones.iter().any(|p| p.name.eq_ignore_ascii_case(name));
        let free = (2..).map(|n| format!("{name} {n}")).find(|n| !taken(n)).expect("there are enough numbers");
        let name = if taken(&name) { free } else { name };
        let mut phones = state.phones.clone();
        phones.push(Phone { id, name, seen: now(), files: false, computer });
        write_phones(&self.folder, &phones)?;
        state.phones = phones;
        drop(state);
        (self.ask)(Ask::Changed);
        Ok(())
    }

    fn add_view(&self, folder: PathBuf) -> String {
        let mut state = lock(&self.state);
        let name = random(16);
        state.views.push((name.clone(), folder));
        if state.views.len() > 16 {
            state.views.remove(0);
        }
        name
    }

    fn view(&self, name: &str) -> Option<PathBuf> {
        lock(&self.state).views.iter().find(|v| v.0 == name).map(|v| v.1.clone())
    }

    /// Answers `ffs remote ...`, sent by another ffs. The first line says whether it worked.
    pub fn command(self: &Arc<Self>, words: &str) -> String {
        let done = match words.split_once(' ').unwrap_or((words, "")) {
            ("on", _) => self.open().and_then(|()| self.show_code()),
            ("pair", _) => self.show_code(),
            ("off", _) => {
                self.close();
                Ok("Remote access is off, and all devices are disconnected.".into())
            }
            ("remove", name) => self.remove(name),
            ("files", rest) => match rest.split_once(' ') {
                Some((on, name)) => self.allow_files(name, on == "on"),
                None => Ok(self.describe()),
            },
            ("tab", rest) => self.open_peer(rest),
            _ => Ok(self.describe()),
        };
        match done {
            Ok(text) => format!("ok\n{text}"),
            Err(e) => format!("no\n{e}"),
        }
    }

    /// The number of a session, and the name of its computer.
    fn open_peer(&self, words: &str) -> Result<String, String> {
        let (session, name) = words.split_once(' ').ok_or("Which computer?")?;
        let peer = peer::Peer {
            folder: self.folder.clone(),
            computer: peer::named(&self.folder, name)?,
            session: session.parse().map_err(|_| format!("{session} is not the number of a session."))?,
            name: String::new(),
        };
        let name = peer.computer.name.clone();
        (self.ask)(Ask::Join(peer));
        Ok(format!("A session of {name} is open in a tab."))
    }

    /// Asks another computer for its sessions, for the settings panel.
    pub fn choose_peer(self: &Arc<Self>, name: String) {
        let remote = self.clone();
        std::thread::spawn(move || {
            let found = peer::named(&remote.folder, &name).and_then(|c| peer::sessions(&remote.folder, &c));
            (remote.ask)(found.map_or_else(Ask::Failed, Ask::Choose));
        });
    }

    /// Pairs with the computer that this code is from, for the settings panel.
    pub fn join(self: &Arc<Self>, link: String) {
        let remote = self.clone();
        std::thread::spawn(move || {
            let tell =
                |check: &str| (remote.ask)(Ask::Say(format!("Allow it on the other computer if it shows {check}")));
            let joined = peer::join(&remote.folder, &link, tell);
            let found = joined.and_then(|computer| peer::sessions(&remote.folder, &computer));
            (remote.ask)(Ask::Changed);
            (remote.ask)(found.map_or_else(Ask::Failed, Ask::Choose));
        });
    }

    fn show_code(&self) -> Result<String, String> {
        self.new_code()?;
        (self.ask)(Ask::ShowCode);
        let (link, _) = self.link().ok_or("There is no code.")?;
        let code = QrCode::encode_text(&link, QrCodeEcc::Low).map_err(|e| e.to_string())?;
        let minutes = CODE_LASTS.as_secs() / 60;
        Ok(format!(
            "{}\nScan this with the app ffs remote. The settings of ffs show the same code. It works once, for \
             {minutes} minutes.\nWithout a camera, paste this into the app:\n{link}\nOn another computer with ffs: ffs \
             remote join <that text>\n\n{WARNING}\n\n{HELP}",
            draw(&code)
        ))
    }

    fn describe(&self) -> String {
        let status = self.status();
        if !status.on {
            return "Remote access is off. Turn it on with: ffs remote on".into();
        }
        let mut text = format!("Remote access is on: {}\n", status.place);
        if !lock(&self.state).open.as_ref().is_some_and(|open| open.port.announced()) {
            text += "This network does not let ffs announce itself, so devices may need the address.\n";
        }
        if status.phones.is_empty() {
            text += "No device is paired. Show a code with: ffs remote pair\n";
        }
        for device in status.phones {
            text += &format!("  {:<24} {:<26} {}\n", device.name, device.access(), device.how);
        }
        text + "\n" + HELP
    }
}

/// Two modules in every character. The colors are fixed, scanners want dark on light.
fn draw(code: &QrCode) -> String {
    const QUIET: i32 = 2;
    let (from, to) = (-QUIET, code.size() + QUIET);
    let line = |y: i32| {
        let char = |x: i32| match (code.get_module(x, y), code.get_module(x, y + 1)) {
            (true, true) => '█',
            (true, false) => '▀',
            (false, true) => '▄',
            (false, false) => ' ',
        };
        format!("\x1b[38;2;0;0;0;48;2;255;255;255m{}\x1b[m\n", (from..to).map(char).collect::<String>())
    };
    (from..to).step_by(2).map(line).collect()
}

fn read_phones(folder: &Path) -> Result<Vec<Phone>, String> {
    let file = folder.join("phones.json");
    match std::fs::read(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Could not read {}: {e}", file.display())),
        Ok(text) => serde_json::from_slice(&text).map_err(|e| format!("{}: {e}", file.display())),
    }
}

fn write_phones(folder: &Path, phones: &[Phone]) -> Result<(), String> {
    let write = || {
        std::fs::create_dir_all(folder)?;
        let next = folder.join("phones.json.new");
        platform::write_private(&next, &serde_json::to_vec_pretty(phones)?)?;
        std::fs::rename(&next, folder.join("phones.json"))
    };
    write().map_err(|e: std::io::Error| format!("Could not save the devices: {e}"))
}

/// `ffs remote ...` in a shell.
pub fn command_line(words: &[&str]) -> Result<String, String> {
    let save =
        |on: &str| settings::save(&settings::find("remote").expect("a setting").write(&settings::file_text()?, on)?);
    let ask = |words: String| {
        resident::ask(&Request::Remote(words)).map(|answer| match answer.split_once('\n') {
            Some(("ok", text)) => Ok(text.to_owned()),
            Some((_, text)) => Err(text.to_owned()),
            None => Err("ffs did not answer.".into()),
        })
    };
    const CLOSED: &str = "ffs is not running.";
    let folder = || Ok::<_, String>(Config::data_dir().ok_or("There is no folder for settings.")?.join("remote"));
    match words {
        ["on"] => {
            save("on")?;
            if let Some(done) = ask("on".into()) {
                return done;
            }
            platform::start_in_background().map_err(|e| format!("Could not start ffs: {e}"))?;
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(15) {
                std::thread::sleep(Duration::from_millis(200));
                if let Some(done) = ask("on".into()) {
                    return done;
                }
            }
            Err("Remote access is on, but ffs did not start. Open ffs, then run: ffs remote pair".into())
        }
        ["off"] => {
            save("off")?;
            ask("off".into()).unwrap_or(Ok("Remote access is off.".into()))
        }
        [] => ask("status".into()).unwrap_or_else(|| {
            let on = Config::load()?.remote;
            Ok(if on { "Remote access is on, but ffs is not running." } else { "Remote access is off." }.into())
        }),
        ["pair"] => ask("pair".into()).unwrap_or(Err(CLOSED.into())),
        ["remove", name @ ..] if !name.is_empty() => {
            let name = name.join(" ");
            ask(format!("remove {name}")).unwrap_or_else(|| Remote::new(folder()?, |_| {}).remove(&name))
        }
        ["files", on @ ("on" | "off"), name @ ..] if !name.is_empty() => {
            let name = name.join(" ");
            ask(format!("files {on} {name}"))
                .unwrap_or_else(|| Remote::new(folder()?, |_| {}).allow_files(&name, *on == "on"))
        }
        ["join", rest @ ..] => join_command(rest, ask),
        ["leave", name @ ..] if !name.is_empty() => peer::forget(&folder()?, &name.join(" ")),
        ["get", computer, file] => peer::get(&folder()?, &peer::named(&folder()?, computer)?, file),
        ["port", computer, port] => {
            let port = port.parse().ok().filter(|p| *p > 0).ok_or("A port is a number up to 65535.")?;
            peer::forward(&folder()?, &peer::named(&folder()?, computer)?, port)
        }
        _ => Err("ffs remote            whether it is on, and what each paired device may do
ffs remote on         let phones and other ffs terminals in, and show a code to pair one
ffs remote off        disconnect all devices and close the port
ffs remote pair       show a new code
ffs remote files on <device>    let it look at your files, off takes that back
ffs remote remove <device>

ffs remote join <code>          pair with another computer, and work in its terminal
ffs remote join <computer>      its sessions, or the only one in a tab
ffs remote get <computer> <file>     a copy of a file, if you may open its files
ffs remote port <computer> <port>    its localhost:<port> here, until Ctrl+C
ffs remote leave <computer>     forget it"
            .into()),
    }
}

/// `ffs remote join ...`: a code, or a computer and maybe the number of one of its sessions.
fn join_command(words: &[&str], ask: impl Fn(String) -> Option<Result<String, String>>) -> Result<String, String> {
    let folder = Config::data_dir().ok_or("There is no folder for settings.")?.join("remote");
    let (computer, session) = match words {
        [] => {
            let names: Vec<String> = peer::known(&folder)?.into_iter().map(|c| format!("  {}", c.name)).collect();
            let none = "No computer yet. Run ffs remote on there, then here: ffs remote join <its code>";
            return Ok(if names.is_empty() { none.into() } else { names.join("\n") });
        }
        [link] if link.starts_with(peer::LINK) => {
            platform::attach_console();
            let tell = |check: &str| println!("Allow it on the other computer if it shows {check}");
            (peer::join(&folder, link, tell)?, None)
        }
        [name @ .., number]
            if !name.is_empty() && number.parse::<u64>().is_ok() && {
                // A name may end with a number too.
                peer::named(&folder, &words.join(" ")).is_err()
            } =>
        {
            (peer::named(&folder, &name.join(" "))?, number.parse().ok())
        }
        name => (peer::named(&folder, &name.join(" "))?, None),
    };
    let all = if session.is_some() { Vec::new() } else { peer::sessions(&folder, &computer)? };
    let name = &computer.name;
    match (session, &all[..]) {
        (Some(id), _) | (None, &[peer::Peer { session: id, .. }]) => {
            ask(format!("tab {id} {name}")).unwrap_or(Err("Open ffs first, then try again.".into()))
        }
        (None, []) => Ok(format!("{name} has no open session.")),
        (None, all) => {
            let lines: Vec<String> = all.iter().map(|p| format!("  {:<5} {}", p.session, p.name)).collect();
            Ok(format!("{}\nOpen one with: ffs remote join {name} <number>", lines.join("\n")))
        }
    }
}
