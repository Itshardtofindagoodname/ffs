// Another computer with ffs: its sessions as tabs here, and its files and ports. This side talks like the phone does,
// so everything that keeps strangers away from a computer holds here too.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::Term;
use alacritty_terminal::vte::ansi::Processor;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tungstenite::protocol::Role;
use tungstenite::{HandshakeError, Message, WebSocket};

use super::server::{Input, copy};
use super::stream::Tap;
use super::transport::{self, Conn, Identity, Print};
use super::{DECIDE, check, random};
use crate::platform;
use crate::pty::Msg;
use crate::session::{GridSize, lock};

pub const LINK: &str = "ffs-remote:1:";
const REACH: Duration = Duration::from_secs(2);
const LOOK: Duration = Duration::from_secs(4);
const ALIVE: Duration = Duration::from_secs(10);
const GONE: Duration = Duration::from_secs(25);
const AGAIN: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Computer {
    /// The fingerprint of its certificate.
    print: Print,
    pub name: String,
    places: Vec<SocketAddr>,
}

/// A session of another computer.
#[derive(Debug, Clone)]
pub struct Peer {
    /// Where our key is.
    pub folder: PathBuf,
    pub computer: Computer,
    pub session: u64,
    pub name: String,
}

/// The computer that a code is from, and the word that proves we saw it.
fn parse(link: &str) -> Option<(Computer, String)> {
    let mut parts = link.trim().strip_prefix(LINK)?.split(':');
    let print = URL_SAFE_NO_PAD.decode(parts.next()?).ok()?.try_into().ok()?;
    let (code, port) = (parts.next()?.to_owned(), parts.next()?.parse::<u16>().ok()?);
    let places = parts.next()?.split(',').filter_map(|ip| Some((ip.parse::<Ipv4Addr>().ok()?, port).into())).collect();
    Some((Computer { print, name: "The other computer".into(), places }, code))
}

pub fn known(folder: &Path) -> Result<Vec<Computer>, String> {
    let file = folder.join("computers.json");
    match std::fs::read(&file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Could not read {}: {e}", file.display())),
        Ok(text) => serde_json::from_slice(&text).map_err(|e| format!("{}: {e}", file.display())),
    }
}

fn write(folder: &Path, computers: &[Computer]) -> Result<(), String> {
    let write = || {
        std::fs::create_dir_all(folder)?;
        let next = folder.join("computers.json.new");
        platform::write_private(&next, &serde_json::to_vec_pretty(computers)?)?;
        std::fs::rename(&next, folder.join("computers.json"))
    };
    write().map_err(|e: io::Error| format!("Could not save the computers: {e}"))
}

pub fn named(folder: &Path, name: &str) -> Result<Computer, String> {
    let all = known(folder)?;
    let names: Vec<&str> = all.iter().map(|c| c.name.as_str()).collect();
    let known = if names.is_empty() { "None is paired yet.".into() } else { format!("Paired: {}", names.join(", ")) };
    all.iter()
        .find(|c| c.name.eq_ignore_ascii_case(name))
        .cloned()
        .ok_or_else(|| format!("There is no computer named {name}. {known}"))
}

pub fn forget(folder: &Path, name: &str) -> Result<String, String> {
    let gone = named(folder, name)?;
    let rest: Vec<Computer> = known(folder)?.into_iter().filter(|c| c.print != gone.print).collect();
    write(folder, &rest)?;
    Ok(format!("{} is forgotten here. It still lists this computer until you remove it there.", gone.name))
}

/// A new connection, with the line that says what it is for.
fn dial(folder: &Path, computer: &Computer, line: &str) -> Result<Conn, String> {
    let identity = Identity::load(folder)?;
    let near = computer.places.iter().find_map(|at| identity.connect(*at, computer.print, REACH).ok());
    let conn = near.or_else(|| {
        let at = transport::find(&computer.print, LOOK)?;
        let conn = identity.connect(at, computer.print, REACH).ok()?;
        // For the next time.
        if let Ok(mut all) = known(folder)
            && let Some(one) = all.iter_mut().find(|c| c.print == computer.print)
        {
            one.places = vec![at];
            let _ = write(folder, &all);
        }
        Some(conn)
    });
    let conn = conn.ok_or_else(|| {
        let name = &computer.name;
        format!("{name} does not answer. ffs remote has to be on there, and both have to be in the same network.")
    })?;
    (&conn).write_all(format!("{line}\n").as_bytes()).map_err(|e| e.to_string())?;
    Ok(conn)
}

fn lost(computer: &Computer, input: &Input) -> String {
    let name = &computer.name;
    match input.early.starts_with(b"unknown") {
        true => format!("{name} no longer knows this computer. Pair them again with a new code."),
        false => format!("The connection to {name} was lost."),
    }
}

/// Asks to be let in. `tell` gets the digits that both computers show.
pub fn join(folder: &Path, link: &str, tell: impl Fn(&str)) -> Result<Computer, String> {
    const WRONG: &str = "This is not a code of ffs remote. The other computer shows one with: ffs remote pair";
    let (mut computer, code) = parse(link).ok_or(WRONG)?;
    let conn = dial(folder, &computer, "pair")?;
    let asked = json!({ "code": code, "name": platform::computer_name(), "computer": true });
    (&conn).write_all(format!("{asked}\n").as_bytes()).map_err(|e| e.to_string())?;
    conn.set_patience(Some(DECIDE + ALIVE)).map_err(|e| e.to_string())?;
    let mut input = Input { conn: &conn, early: Vec::new() };
    let mut line = input.line().map_err(|_| lost(&computer, &input))?;
    if line == "wait" {
        tell(&check(&computer.print, &Identity::load(folder)?.print));
        line = input.line().map_err(|_| lost(&computer, &input))?;
    }
    let said: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    if let Some(e) = said["error"].as_str() {
        return Err(e.into());
    }
    let mut all = known(folder)?;
    all.retain(|c| c.print != computer.print);
    let name: String = said["name"].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(40).collect();
    let taken = |name: &str| all.iter().any(|c| c.name.eq_ignore_ascii_case(name));
    computer.name = match name.trim() {
        "" => "Computer".into(),
        name => name.to_owned(),
    };
    if taken(&computer.name) {
        let free = (2..).map(|n| format!("{} {n}", computer.name)).find(|n| !taken(n));
        computer.name = free.expect("there are enough numbers");
    }
    all.push(computer.clone());
    write(folder, &all)?;
    Ok(computer)
}

pub fn sessions(folder: &Path, computer: &Computer) -> Result<Vec<Peer>, String> {
    let secret = random(24);
    let conn = dial(folder, computer, &format!("web {secret}"))?;
    let request = format!("GET /api/sessions HTTP/1.1\r\nHost: 127.0.0.1:1\r\nCookie: ffs={secret}\r\n\r\n");
    (&conn).write_all(request.as_bytes()).map_err(|e| e.to_string())?;
    let mut input = Input { conn: &conn, early: Vec::new() };
    let head = input.until(b"\r\n\r\n", 16 * 1024).map_err(|_| lost(computer, &input))?;
    let head = String::from_utf8_lossy(&head).into_owned();
    let length = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")?.parse::<usize>().ok());
    let length = length.filter(|l| *l < 4 * 1024 * 1024).ok_or("The other computer did not make sense.")?;
    let body = input.exactly(length).map_err(|_| lost(computer, &input))?;
    let said: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    if let Some(e) = said["error"].as_str() {
        return Err(e.into());
    }
    let clean = |text: &str| text.chars().filter(|c| !c.is_control()).take(120).collect::<String>();
    let all = said["sessions"].as_array().map(Vec::as_slice).unwrap_or_default().iter().filter_map(|one| {
        let about = one["running"].as_str().or(one["folder"].as_str()).unwrap_or_default();
        let name = clean(one["name"].as_str().unwrap_or("session"));
        let name = if about.is_empty() || about == name { name } else { format!("{name}  {}", clean(about)) };
        Some(Peer { folder: folder.to_owned(), computer: computer.clone(), session: one["id"].as_u64()?, name })
    });
    Ok(all.collect())
}

/// A copy of a file, in the folder of the shell.
pub fn get(folder: &Path, computer: &Computer, path: &str) -> Result<String, String> {
    let name = path.rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).ok_or("This is not a file.")?;
    let conn = dial(folder, computer, &format!("file {path}"))?;
    let mut input = Input { conn: &conn, early: Vec::new() };
    let line = input.line().map_err(|_| lost(computer, &input))?;
    if line == "unknown" {
        input.early = line.into_bytes();
        return Err(lost(computer, &input));
    }
    let size: u64 = line.parse().map_err(|_| line.trim_start_matches("no ").to_owned())?;
    let mut file = std::fs::File::create_new(name).map_err(|e| format!("Could not make {name} here: {e}"))?;
    let from = input.early.as_slice().chain(&conn).take(size);
    let done = copy(from, &file).and_then(|()| file.flush()).and_then(|()| file.metadata()).map(|m| m.len());
    if done.as_ref().is_ok_and(|len| *len == size) {
        return Ok(format!("{name} is here, {size} bytes."));
    }
    drop(file);
    let _ = std::fs::remove_file(name);
    Err(done.map_or_else(|e| e.to_string(), |_| format!("The connection to {} was lost.", computer.name)))
}

/// A port of the other computer, at the same number here. Only programs on this computer reach it.
pub fn forward(folder: &Path, computer: &Computer, port: u16) -> Result<String, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .map_err(|e| format!("Port {port} cannot be opened on this computer: {e}"))?;
    platform::attach_console();
    println!("http://localhost:{port} is the one of {}, until you press Ctrl+C.", computer.name);
    for socket in listener.incoming().flatten() {
        let (folder, computer) = (folder.to_owned(), computer.clone());
        std::thread::spawn(move || {
            if let Err(e) = tunnel(&folder, &computer, port, &socket) {
                eprintln!("{e}");
            }
            let _ = socket.shutdown(std::net::Shutdown::Both);
        });
    }
    Ok(String::new())
}

pub(super) fn tunnel(folder: &Path, computer: &Computer, port: u16, socket: &TcpStream) -> Result<(), String> {
    let conn = dial(folder, computer, &format!("tunnel {port}"))?;
    let mut input = Input { conn: &conn, early: Vec::new() };
    match input.line().map_err(|_| lost(computer, &input))?.as_str() {
        "ok" => {}
        "no" => return Err(format!("Nothing answers at port {port} of {}.", computer.name)),
        _ => return Err(lost(computer, &Input { conn: &conn, early: b"unknown".to_vec() })),
    }
    conn.set_patience(None).map_err(|e| e.to_string())?;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let _ = copy(socket, &conn);
            conn.finish();
        });
        // Either side may hang up first, that is not an error.
        let _ = copy(input.early.as_slice().chain(&conn), socket);
        let _ = socket.shutdown(std::net::Shutdown::Write);
    });
    Ok(())
}

/// One connection for the thread that reads and the one that writes.
#[derive(Clone)]
struct Line(Arc<Conn>);

impl Read for Line {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buffer)
    }
}

impl Write for Line {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (&*self.0).write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// What the thread with the keys needs to know.
#[derive(Default)]
struct Out {
    socket: Option<WebSocket<Line>>,
    size: Option<WindowSize>,
    /// The tab is closed.
    stopped: bool,
}

impl Out {
    fn send(&mut self, message: Message) {
        if self.socket.as_mut().is_some_and(|socket| socket.send(message).is_err()) {
            self.hang_up();
        }
    }

    fn send_size(&mut self) {
        if let Some(size) = self.size {
            self.send(Message::Text(
                json!({ "size": [size.num_cols, size.num_lines], "shared": true }).to_string().into(),
            ));
        }
    }

    fn hang_up(&mut self) {
        if let Some(socket) = self.socket.take() {
            socket.get_ref().0.close();
        }
    }
}

impl Peer {
    /// Feeds a terminal here from the session there, in place of a shell. It looks for the computer again when the
    /// connection is lost.
    pub fn serve<T: EventListener + Send + 'static>(
        self,
        rx: Receiver<Msg>,
        term: Arc<FairMutex<Term<T>>>,
        tap: Arc<Tap>,
        listener: T,
    ) -> io::Result<()> {
        let out = Arc::new(Mutex::new(Out::default()));
        let keys = out.clone();
        std::thread::Builder::new().name("peer input".into()).spawn(move || {
            loop {
                match rx.recv_timeout(ALIVE) {
                    Ok(Msg::Input(bytes)) => lock(&keys).send(Message::Binary(bytes.into())),
                    Ok(Msg::Resize(size)) => {
                        let mut out = lock(&keys);
                        out.size = Some(size);
                        out.send_size();
                    }
                    Err(RecvTimeoutError::Timeout) => lock(&keys).send(Message::Ping(Vec::new().into())),
                    Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            let mut out = lock(&keys);
            out.stopped = true;
            out.hang_up();
        })?;
        std::thread::Builder::new().name("peer output".into()).spawn(move || {
            let ended = AtomicBool::new(false);
            let mut parser: Processor = Processor::new();
            let mut show = |size: Option<GridSize>, bytes: &[u8]| {
                let mut term = term.lock();
                if let Some(size) = size {
                    // Everything anew, in the size it has there.
                    parser = Processor::new();
                    parser.advance(&mut *term, b"\x1bc");
                    term.resize(size);
                    tap.text(b"\x1bc", false);
                    tap.resized();
                }
                parser.advance(&mut *term, bytes);
                tap.text(bytes, parser.sync_timeout().sync_timeout().is_some());
                drop(term);
                listener.send_event(Event::Wakeup);
            };
            while !lock(&out).stopped && !ended.load(Ordering::Relaxed) {
                self.watch(&out, &ended, &mut show);
                if lock(&out).stopped || ended.load(Ordering::Relaxed) {
                    break;
                }
                let note = format!("\r\n\x1b[0;7m Looking for {} \x1b[0m", self.computer.name);
                show(None, note.as_bytes());
                std::thread::sleep(AGAIN);
            }
            listener.send_event(Event::Exit);
        })?;
        Ok(())
    }

    /// Until the connection ends. `ended` says that there is nothing to come back to.
    fn watch(&self, out: &Mutex<Out>, ended: &AtomicBool, show: &mut impl FnMut(Option<GridSize>, &[u8])) {
        let secret = random(24);
        let Ok(conn) = dial(&self.folder, &self.computer, &format!("web {secret}")) else { return };
        let line = Line(Arc::new(conn));
        if line.0.set_patience(Some(GONE)).is_err() {
            return;
        }
        let request = tungstenite::http::Request::get(format!("ws://127.0.0.1:1/api/terminal/{}", self.session))
            .header("Host", "127.0.0.1:1")
            .header("Origin", "http://127.0.0.1:1")
            .header("Cookie", format!("ffs={secret}"))
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", tungstenite::handshake::client::generate_key())
            .body(())
            .expect("a request");
        let mut socket = match tungstenite::client(request, line.clone()) {
            Ok((socket, _)) => socket,
            Err(e) => {
                // An answer that is not a session: it has ended, or this computer was removed.
                let away =
                    matches!(&e, HandshakeError::Failure(tungstenite::Error::Io(_)) | HandshakeError::Interrupted(_));
                return ended.store(!away, Ordering::Relaxed);
            }
        };
        {
            let mut out = lock(out);
            if out.stopped {
                return line.0.close();
            }
            out.socket = Some(WebSocket::from_raw_socket(line, Role::Client, None));
            out.send_size();
        }
        let mut seen = 0;
        while let Ok(message) = socket.read() {
            match message {
                Message::Binary(all) => {
                    let (size, bytes) = match all.first() {
                        Some(1) if all.len() >= 5 => {
                            let two = |i: usize| usize::from(u16::from_be_bytes([all[i], all[i + 1]]));
                            // Whoever sits there chooses the numbers, so they have limits.
                            let size = GridSize { cols: two(1).clamp(2, 1000), lines: two(3).clamp(1, 1000) };
                            (Some(size), &all[5..])
                        }
                        Some(0) => (None, &all[1..]),
                        _ => continue,
                    };
                    show(size, bytes);
                    seen += bytes.len();
                    lock(out).send(Message::Text(json!({ "seen": seen }).to_string().into()));
                }
                Message::Text(text) if serde_json::from_str::<Value>(&text).is_ok_and(|v| v["closed"] == true) => {
                    ended.store(true, Ordering::Relaxed);
                    break;
                }
                _ => {}
            }
        }
        lock(out).hang_up();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_read_and_others_are_not() {
        let print = URL_SAFE_NO_PAD.encode([7; 32]);
        let (computer, code) = parse(&format!(" ffs-remote:1:{print}:word:47333:192.168.1.5,10.0.0.2\n")).unwrap();
        assert_eq!((computer.print, code.as_str()), ([7; 32], "word"));
        assert_eq!(computer.places, ["192.168.1.5:47333".parse().unwrap(), "10.0.0.2:47333".parse().unwrap()]);
        for bad in ["", "ffs-remote:2:a", "ffs-remote:1:short:word:1:1.1.1.1", &format!("ffs-remote:1:{print}:word:x:")]
        {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }
}
