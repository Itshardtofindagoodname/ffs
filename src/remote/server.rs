// What a phone can ask for. Every connection starts with one line that says what it is for:
//
//   pair            then a line of JSON with the code and the name of the phone. All that a stranger can do.
//   hello           whether the phone is still welcome
//   web <secret>    HTTP for the app. The app made the secret up, and every request has to bring it as a cookie.
//   file <path>     its size on a line, then its content
//   tunnel <port>   everything goes to this port of this computer

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::sync_channel;
use std::time::Duration;

use serde_json::{Value, json};
use tungstenite::handshake::derive_accept_key;
use tungstenite::protocol::{Message, Role, WebSocket, WebSocketConfig};

use super::stream::{Next, Viewer};
use super::transport::Conn;
use super::{Ask, Remote, files};
use crate::config::Config;
use crate::pty::Msg;
use crate::session::GridSize;
use crate::{font, links};

const MOST_HEAD: usize = 16 * 1024;
const MOST_BODY: usize = 256 * 1024;
const ANSWER: Duration = Duration::from_secs(10);
/// Without a sign of life, a phone that watches a terminal is gone.
const GONE: Duration = Duration::from_secs(25);

macro_rules! ours {
    ($($name:literal $kind:literal $file:literal,)*) => {
        &[$(($name, $kind, include_bytes!(concat!(env!("OUT_DIR"), "/packed/", $file)))),*]
    };
}

/// The app, built into ffs. Packed.
#[rustfmt::skip]
static FILES: &[(&str, &str, &[u8])] = ours![
    "/" "text/html; charset=utf-8" "remote/index.html",
    "/app.css" "text/css; charset=utf-8" "remote/app.css",
    "/app.js" "text/javascript; charset=utf-8" "remote/app.js",
    "/terminal.js" "text/javascript; charset=utf-8" "remote/terminal.js",
    "/xterm.css" "text/css; charset=utf-8" "remote/vendor/xterm.css",
    "/xterm.mjs" "text/javascript; charset=utf-8" "remote/vendor/xterm.mjs",
    "/addon-unicode11.mjs" "text/javascript; charset=utf-8" "remote/vendor/addon-unicode11.mjs",
    "/pdf.mjs" "text/javascript; charset=utf-8" "remote/vendor/pdf.min.mjs",
    "/pdf.worker.mjs" "text/javascript; charset=utf-8" "remote/vendor/pdf.worker.min.mjs",
    "/wasm/openjpeg.wasm" "application/wasm" "remote/vendor/openjpeg.wasm",
    "/wasm/jbig2.wasm" "application/wasm" "remote/vendor/jbig2.wasm",
    "/wasm/qcms_bg.wasm" "application/wasm" "remote/vendor/qcms_bg.wasm",
    "/fonts/boxes.ttf" "font/ttf" "fonts/more/JetBrainsMono-Regular.ttf",
    "/fonts/signs.ttf" "font/ttf" "remote/vendor/signs.ttf",
];

/// The ones that ffs draws with too.
static FONTS: [(&str, &[u8]); 5] = [
    ("/fonts/medium.ttf", font::MEDIUM),
    ("/fonts/semibold.ttf", font::SEMI_BOLD),
    ("/fonts/mono.ttf", font::MONO),
    ("/fonts/mono-bold.ttf", font::MONO_BOLD),
    ("/fonts/symbols.ttf", font::SYMBOLS),
];

/// Only our own files run. xterm.js needs styles of its own, and pdf.js decodes some pictures with WebAssembly.
const RULES: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; \
style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; font-src 'self' blob: data:; media-src 'self'; \
connect-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
/// For files of the user, should one ever be opened as a page.
const INERT: &str = "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:";
/// For HTML files: scripts run, but as a stranger to the app.
const ISOLATED: &str = "sandbox allow-scripts allow-forms allow-modals; frame-ancestors 'self'";

const NO_FILES: &str = "This device may not open files. Allow it on the computer, in the settings under Devices.";

/// Reads from a phone, and keeps what came too early.
pub(super) struct Input<'a> {
    pub conn: &'a Conn,
    pub early: Vec<u8>,
}

impl Input<'_> {
    /// Up to and with this ending.
    pub fn until(&mut self, end: &[u8], most: usize) -> io::Result<Vec<u8>> {
        let mut looked = 0;
        loop {
            if let Some(at) = self.early[looked..].windows(end.len()).position(|w| w == end) {
                let rest = self.early.split_off(looked + at + end.len());
                return Ok(std::mem::replace(&mut self.early, rest));
            }
            if self.early.len() > most {
                return Err(io::ErrorKind::InvalidData.into());
            }
            looked = self.early.len().saturating_sub(end.len() - 1);
            self.more()?;
        }
    }

    pub fn exactly(&mut self, len: usize) -> io::Result<Vec<u8>> {
        while self.early.len() < len {
            self.more()?;
        }
        let rest = self.early.split_off(len);
        Ok(std::mem::replace(&mut self.early, rest))
    }

    fn more(&mut self) -> io::Result<()> {
        let mut buffer = [0; 8192];
        match self.conn.read(&mut buffer)? {
            0 => Err(io::ErrorKind::UnexpectedEof.into()),
            len => {
                self.early.extend_from_slice(&buffer[..len]);
                Ok(())
            }
        }
    }

    pub fn line(&mut self) -> io::Result<String> {
        let line = self.until(b"\n", 4096)?;
        String::from_utf8(line).map(|l| l.trim_end().to_owned()).map_err(io::Error::other)
    }
}

pub fn serve(remote: &Remote, conn: &Arc<Conn>) {
    // A phone that is gone in the middle of something is nothing to report.
    let _ = answer(remote, conn);
}

fn answer(remote: &Remote, conn: &Arc<Conn>) -> io::Result<()> {
    let mut input = Input { conn, early: Vec::new() };
    let mut out: &Conn = conn;
    let line = input.line()?;
    let (what, rest) = line.split_once(' ').unwrap_or((&line, ""));
    if what == "pair" {
        let asked: Value = serde_json::from_str(&input.line()?)?;
        let word = |name: &str| asked[name].as_str().unwrap_or_default().to_owned();
        let computer = asked["computer"] == true;
        let done = remote.pair(conn, &word("code"), &word("name"), computer, || drop((&**conn).write_all(b"wait\n")));
        let done =
            done.map_or_else(|e| json!({ "error": e }), |()| json!({ "name": crate::platform::computer_name() }));
        out.write_all(format!("{done}\n").as_bytes())?;
        conn.finish();
        return Ok(());
    }
    let Some(phone) = remote.enter(conn) else {
        out.write_all(b"unknown\n")?;
        conn.finish();
        return Ok(());
    };
    match what {
        "hello" => {
            let about = json!({ "name": crate::platform::computer_name(), "version": env!("CARGO_PKG_VERSION") });
            out.write_all(format!("{about}\n").as_bytes())?;
        }
        "web" if rest.len() >= 32 => {
            conn.set_patience(Some(Duration::from_secs(60)))?;
            while http(remote, conn, &mut input, rest, &phone)? {}
        }
        "file" => {
            let allowed = if remote.may_open_files(&conn.phone) { Ok(rest) } else { Err(NO_FILES.to_owned()) };
            let opened =
                allowed.and_then(files::absolute).and_then(|path| std::fs::File::open(path).map_err(|e| e.to_string()));
            match opened.and_then(|file| Ok((file.metadata().map_err(|e| e.to_string())?.len(), file))) {
                Ok((size, file)) => {
                    out.write_all(format!("{size}\n").as_bytes())?;
                    copy(file.take(size), out)?;
                }
                Err(e) => out.write_all(format!("no {e}\n").as_bytes())?,
            }
        }
        "tunnel" => tunnel(conn, input, rest.parse().unwrap_or(0))?,
        _ => {}
    }
    conn.finish();
    Ok(())
}

pub(super) fn copy(mut from: impl Read, mut to: impl Write) -> io::Result<()> {
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match from.read(&mut buffer)? {
            0 => return Ok(()),
            len => to.write_all(&buffer[..len])?,
        }
    }
}

fn tunnel(conn: &Arc<Conn>, input: Input, port: u16) -> io::Result<()> {
    let mut out: &Conn = conn;
    // Some servers only listen on one of the two.
    let second = Duration::from_secs(1);
    let server = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), second)
        .or_else(|_| TcpStream::connect_timeout(&(Ipv6Addr::LOCALHOST, port).into(), second));
    let Ok(server) = server else { return out.write_all(b"no\n") };
    server.set_nodelay(true)?;
    conn.set_patience(None)?;
    out.write_all(b"ok\n")?;
    (&server).write_all(&input.early)?;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let _ = copy(&server, &**conn);
            conn.finish();
        });
        let done = copy(&**conn, &server);
        let _ = server.shutdown(if done.is_ok() { std::net::Shutdown::Write } else { std::net::Shutdown::Both });
    });
    Ok(())
}

struct Head {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
}

impl Head {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut request = httparse::Request::new(&mut headers);
        request.parse(bytes).ok().filter(httparse::Status::is_complete)?;
        let (path, query) = request.path?.split_once('?').unwrap_or((request.path?, ""));
        let text = |h: &httparse::Header| (h.name.to_ascii_lowercase(), String::from_utf8_lossy(h.value).into_owned());
        Some(Self {
            method: request.method?.into(),
            path: path.into(),
            query: query.into(),
            headers: request.headers.iter().map(text).collect(),
        })
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0 == name).map(|h| h.1.trim())
    }

    fn query(&self, name: &str) -> String {
        let found = self.query.split('&').filter_map(|part| part.split_once('=')).find(|part| part.0 == name);
        found.map_or(String::new(), |part| crate::marks::percent_decode(part.1))
    }

    /// Whether this comes from our own page in the app, and not from another app or from a page that it shows.
    fn allowed(&self, secret: &str) -> bool {
        let host = self.header("host").unwrap_or_default();
        let ours = |origin: &str| origin.strip_prefix("http://") == Some(host);
        let changes = self.method != "GET" || self.header("upgrade").is_some();
        let cookies = self.header("cookie").unwrap_or_default();
        let cookie = cookies.split(';').filter_map(|c| c.trim().strip_prefix("ffs=")).any(|c| c == secret);
        host.starts_with("127.0.0.1:")
            && cookie
            && self.header("origin").map_or(!changes, ours)
            && self.header("sec-fetch-site").is_none_or(|site| matches!(site, "same-origin" | "none"))
    }
}

/// One request. Returns whether the connection can be used again.
fn http(remote: &Remote, conn: &Arc<Conn>, input: &mut Input, secret: &str, phone: &str) -> io::Result<bool> {
    let head = input.until(b"\r\n\r\n", MOST_HEAD)?;
    let Some(head) = Head::parse(&head) else { return Err(io::ErrorKind::InvalidData.into()) };
    let length = head.header("content-length").map_or(Ok(0), str::parse::<usize>).unwrap_or(usize::MAX);
    if length > MOST_BODY || head.header("transfer-encoding").is_some() {
        say(conn, 413, "text/plain", INERT, b"")?;
        return Ok(false);
    }
    let body = input.exactly(length)?;
    // Asked for every request, so it ends at once when it is taken back.
    let files = remote.may_open_files(&conn.phone);

    if let Some(rest) = head.path.strip_prefix("/view/") {
        // The page cannot have the secret. The name of its folder is one of its own.
        let found = rest.split_once('/').and_then(|(id, file)| files::inside(&remote.view(id)?, file));
        return match found.filter(|_| files && head.method == "GET") {
            Some(file) => send_file(conn, &head, &file, ISOLATED),
            None => say(conn, 404, "text/plain", INERT, b"Not found"),
        };
    }
    if !head.allowed(secret) {
        return say(conn, 403, "text/plain", INERT, b"Only the app ffs remote can open this.");
    }
    if let Some((_, kind, file)) = FILES.iter().find(|f| f.0 == head.path && head.method == "GET") {
        return say(conn, 200, kind, RULES, &font::unpack(file));
    }
    if let Some((_, file)) = FONTS.iter().find(|f| f.0 == head.path && head.method == "GET") {
        return say(conn, 200, "font/ttf", RULES, file);
    }
    if let Some(id) = head.path.strip_prefix("/api/terminal/") {
        terminal(remote, conn, input, &head, id.parse().unwrap_or(0), phone)?;
        return Ok(false);
    }
    let done = match (head.method.as_str(), head.path.as_str()) {
        ("GET", "/api/sessions") => sessions(remote, files),
        (_, "/api/files" | "/api/text" | "/api/view" | "/api/file") if !files => Err(NO_FILES.into()),
        ("POST", "/api/open") => open(remote, &body),
        ("GET", "/api/files") => files::list(&head.query("path")),
        ("GET", "/api/text") => files::text(&head.query("path")),
        ("POST", "/api/view") => view(remote, &body),
        ("GET", "/api/file") => match files::absolute(&head.query("path")) {
            Ok(path) => return send_file(conn, &head, &path, INERT),
            Err(e) => Err(e),
        },
        _ => return say(conn, 404, "text/plain", INERT, b"Not found"),
    };
    match done {
        Ok(value) => say(conn, 200, "application/json", INERT, value.to_string().as_bytes()),
        Err(e) => say(conn, 400, "application/json", INERT, json!({ "error": e }).to_string().as_bytes()),
    }
}

fn headers(status: u16, kind: &str, rules: &str, length: u64, more: &str) -> String {
    let name = match status {
        200 => "OK",
        206 => "Partial Content",
        403 => "Forbidden",
        404 => "Not Found",
        416 => "Range Not Satisfiable",
        _ => "Bad Request",
    };
    format!(
        "HTTP/1.1 {status} {name}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: {rules}\r\n{more}\r\n"
    )
}

fn say(mut conn: &Conn, status: u16, kind: &str, rules: &str, body: &[u8]) -> io::Result<bool> {
    let mut all = headers(status, kind, rules, body.len() as u64, "").into_bytes();
    all.extend_from_slice(body);
    conn.write_all(&all)?;
    Ok(true)
}

fn send_file(mut conn: &Conn, head: &Head, path: &Path, rules: &str) -> io::Result<bool> {
    let Some(size) = path.metadata().ok().filter(|m| m.is_file()).map(|m| m.len()) else {
        return say(conn, 404, "text/plain", INERT, b"Not found");
    };
    let range = head.header("range");
    let Some((from, length)) = files::part(range, size) else {
        let more = format!("Content-Range: bytes */{size}\r\n");
        conn.write_all(headers(416, "text/plain", INERT, 0, &more).as_bytes())?;
        return Ok(true);
    };
    let Ok(file) = files::open_at(path, from) else {
        return say(conn, 403, "text/plain", INERT, b"This file cannot be opened.");
    };
    let mut more = "Accept-Ranges: bytes\r\n".to_owned();
    let whole = range.is_none();
    if !whole {
        more += &format!("Content-Range: bytes {from}-{}/{size}\r\n", (from + length).saturating_sub(1));
    }
    let status = if whole { 200 } else { 206 };
    conn.write_all(headers(status, files::kind(path).1, rules, length, &more).as_bytes())?;
    copy(file.take(length), conn)?;
    // A file that got shorter in the meantime would mix up what comes next.
    Ok(path.metadata().is_ok_and(|m| m.len() >= from + length))
}

fn sessions(remote: &Remote, files: bool) -> Result<Value, String> {
    let (reply, answer) = sync_channel(1);
    (remote.ask)(Ask::Sessions(reply));
    let all = answer.recv_timeout(ANSWER).map_err(|_| "ffs does not answer.")?;
    // Shells do not agree on the slash.
    let show = |path: &Path| match cfg!(windows) {
        true => path.to_string_lossy().replace('/', "\\"),
        false => path.to_string_lossy().into_owned(),
    };
    let all = all.iter().map(|s| {
        json!({
            "id": s.id, "name": s.name, "shell": s.shell, "folder": s.folder.as_deref().map(show),
            "branch": s.branch, "running": s.running, "alert": s.alert,
        })
    });
    let config = Config::load().unwrap_or_default();
    Ok(json!({
        "name": crate::platform::computer_name(),
        "home": dirs::home_dir().as_deref().map(show),
        "pins": config.pins.iter().map(|pin| {
            let icon = pin.icon.as_deref().and_then(crate::ui::pin_icon);
            json!({ "folder": pin.folder, "icon": icon, "name": crate::app::pin_name(pin), "key": pin.key() })
        }).collect::<Vec<_>>(),
        "sessions": all.collect::<Vec<_>>(),
        "files": files,
    }))
}

fn open(remote: &Remote, body: &[u8]) -> Result<Value, String> {
    let asked: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    let folder = files::absolute(asked["folder"].as_str().unwrap_or_default())?;
    if !folder.is_dir() {
        return Err(format!("There is no folder {}", folder.display()));
    }
    let (reply, answer) = sync_channel(1);
    (remote.ask)(Ask::Open(folder, asked["pin"].as_str().map(str::to_owned), reply));
    let id = answer.recv_timeout(ANSWER).map_err(|_| "ffs does not answer.")??;
    Ok(json!({ "id": id }))
}

fn view(remote: &Remote, body: &[u8]) -> Result<Value, String> {
    let asked: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    let file = files::absolute(asked["path"].as_str().unwrap_or_default())?;
    let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else { return Err("not a file".into()) };
    let id = remote.add_view(folder.to_owned());
    Ok(json!({ "url": format!("/view/{id}/{}", files::encode(&name.to_string_lossy())) }))
}

/// What a program wants to show, for the phones that watch its session.
pub fn offer(target: &links::Target) -> String {
    let show = match target {
        links::Target::Web(url) => json!({ "url": url, "name": target.name() }),
        links::Target::File(path, line) => json!({
            "path": path.to_string_lossy(), "name": target.name(), "line": line, "folder": path.is_dir(),
            "kind": files::kind(path).0,
        }),
        links::Target::Changes(changes) => {
            json!({ "path": changes.folder.to_string_lossy(), "name": target.name(), "folder": true })
        }
    };
    json!({ "show": show }).to_string()
}

/// To the phone: 0 and output, or 1, the columns, the lines and a picture of everything so far, or JSON.
/// From the phone: bytes that were typed, or JSON.
fn terminal(
    remote: &Remote,
    conn: &Arc<Conn>,
    input: &mut Input,
    head: &Head,
    session: u64,
    phone: &str,
) -> io::Result<()> {
    static VIEWERS: AtomicU64 = AtomicU64::new(1);
    let (reply, answer) = sync_channel(1);
    (remote.ask)(Ask::Attach(session, reply));
    let wire = answer.recv_timeout(ANSWER).ok().flatten();
    let (Some(wire), Some(key)) = (wire, head.header("sec-websocket-key")) else {
        say(conn, 404, "text/plain", INERT, b"This session has ended.")?;
        return Ok(());
    };
    let mut out: &Conn = conn;
    let accept = derive_accept_key(key.as_bytes());
    out.write_all(
        format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Accept: {accept}\r\n\r\n"
        )
        .as_bytes(),
    )?;
    conn.set_patience(Some(GONE))?;
    let limits = WebSocketConfig::default().max_message_size(Some(1024 * 1024)).max_frame_size(Some(1024 * 1024));
    let early = std::mem::take(&mut input.early);
    let mut from = WebSocket::from_partially_read(&**conn, early, Role::Server, Some(limits));
    let (id, viewer) = (VIEWERS.fetch_add(1, Ordering::Relaxed), Viewer::new());
    let size = |size, shared, fit| Ask::Size { session, viewer: id, phone: phone.to_owned(), size, shared, fit };
    std::thread::scope(|scope| {
        let mut to = WebSocket::from_raw_socket(&**conn, Role::Server, None);
        let (wire, viewer) = (&wire, &viewer);
        scope.spawn(move || {
            loop {
                let message = match (wire.next)(viewer) {
                    Next::Picture { cols, lines, bytes } => {
                        let mut all = Vec::with_capacity(bytes.len() + 5);
                        all.push(1);
                        all.extend((cols as u16).to_be_bytes());
                        all.extend((lines as u16).to_be_bytes());
                        all.extend(bytes);
                        Message::Binary(all.into())
                    }
                    Next::Bytes(mut bytes) => {
                        bytes.insert(0, 0);
                        Message::Binary(bytes.into())
                    }
                    Next::Message(text) => Message::Text(text.into()),
                    Next::Closed => break,
                };
                if to.send(message).is_err() {
                    break;
                }
            }
            let _ = to.send(Message::Text(r#"{"closed":true}"#.into()));
            conn.close();
        });
        wire.tap.join(viewer.clone());
        while let Ok(message) = from.read() {
            match message {
                Message::Binary(bytes) => wire.pty.send(Msg::Input(bytes.to_vec())),
                Message::Text(text) => {
                    let Ok(asked) = serde_json::from_str::<Value>(&text) else { continue };
                    if let Some(seen) = asked["seen"].as_u64() {
                        viewer.seen(seen);
                    }
                    if let (Some(cols), Some(lines)) = (asked["size"][0].as_u64(), asked["size"][1].as_u64()) {
                        let grid = GridSize { cols: cols.clamp(10, 500) as usize, lines: lines.clamp(3, 300) as usize };
                        (remote.ask)(size(Some(grid), asked["shared"] == true, asked["fit"] == true));
                    }
                    if asked["left"] == true {
                        (remote.ask)(size(None, false, false));
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        wire.tap.leave(viewer);
        viewer.close();
        // Or the other thread would go on writing to a phone that does not listen.
        conn.close();
    });
    (remote.ask)(size(None, false, false));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_of_the_app_can_be_read() {
        for (name, _, file) in FILES {
            assert!(!font::unpack(file).is_empty(), "{name}");
        }
    }
}
