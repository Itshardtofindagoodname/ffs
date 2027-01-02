// A phone made of rustls and tungstenite, against the real server.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};

use alacritty_terminal::event::{VoidListener, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term;
use alacritty_terminal::tty;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms, ring as crypto, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};
use tungstenite::Message;

use super::*;
use crate::pty::Msg;

const SECRET: &str = "a-secret-that-the-app-made-up-for-this-run";
type Stream = StreamOwned<ClientConnection, TcpStream>;

/// Like the app: only this certificate.
#[derive(Debug)]
struct Pinned(Print);

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        match transport::print_of(certificate) == self.0 {
            true => Ok(ServerCertVerified::assertion()),
            false => Err(rustls::Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure)),
        }
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        unreachable!("only TLS 1.3")
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, certificate, signed, &algorithms())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        algorithms().supported_schemes()
    }
}

#[expect(deprecated)]
fn provider() -> CryptoProvider {
    crypto::default_provider()
}

fn algorithms() -> WebPkiSupportedAlgorithms {
    provider().signature_verification_algorithms
}

struct Pocket {
    port: u16,
    config: Arc<ClientConfig>,
}

impl Pocket {
    fn new(pc: &Pc, print: Print, with_certificate: bool) -> Self {
        let config = ClientConfig::builder_with_provider(Arc::new(provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Pinned(print)));
        let config = if with_certificate {
            let made = rcgen::generate_simple_self_signed(vec!["phone".into()]).unwrap();
            let key = PrivatePkcs8KeyDer::from(made.signing_key.serialize_der());
            config.with_client_auth_cert(vec![made.cert.der().clone()], key.into()).unwrap()
        } else {
            config.with_no_client_auth()
        };
        let port = lock(&pc.remote.state).open.as_ref().unwrap().port.number;
        Self { port, config: Arc::new(config) }
    }

    fn connect(&self, line: &str) -> std::io::Result<Stream> {
        let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port))?;
        socket.set_read_timeout(Some(Duration::from_secs(20)))?;
        let client = ClientConnection::new(self.config.clone(), "ffs".try_into().unwrap()).unwrap();
        let mut stream = StreamOwned::new(client, socket);
        stream.write_all(format!("{line}\n").as_bytes())?;
        Ok(stream)
    }

    /// All that comes back.
    fn ask(&self, text: &str) -> String {
        let mut answer = Vec::new();
        if let Ok(mut stream) = self.connect(text) {
            let _ = stream.read_to_end(&mut answer);
        }
        String::from_utf8_lossy(&answer).into_owned()
    }

    fn pair(&self, code: &str) -> String {
        self.ask(&format!("pair\n{}", serde_json::json!({ "code": code, "name": "Pocket" })))
    }

    fn get(&self, path: &str, more: &str) -> String {
        let cookie = format!("Cookie: ffs={SECRET}\r\n");
        self.request(&format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:5000\r\n{cookie}{more}\r\n"))
    }

    /// One answer, with its body.
    fn request(&self, request: &str) -> String {
        let mut stream = self.connect(&format!("web {SECRET}")).unwrap();
        let mut answer = Vec::new();
        if stream.write_all(request.as_bytes()).is_err() {
            return String::new();
        }
        let mut buffer = [0; 4096];
        loop {
            let text = String::from_utf8_lossy(&answer).into_owned();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let length: usize =
                    head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
                if body.len() >= length {
                    return text;
                }
            }
            match stream.read(&mut buffer) {
                Ok(len @ 1..) => answer.extend_from_slice(&buffer[..len]),
                _ => return text,
            }
        }
    }
}

struct Pc {
    remote: Arc<Remote>,
    folder: PathBuf,
    asked: Arc<AtomicUsize>,
    allow: Arc<std::sync::atomic::AtomicBool>,
    sizes: Receiver<Option<GridSize>>,
    session: Arc<Mutex<Option<Shell>>>,
}

impl Pc {
    fn new() -> Self {
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        let number = NUMBER.fetch_add(1, Ordering::SeqCst);
        let folder = std::env::temp_dir().join(format!("ffs-remote-{}-{number}", std::process::id()));
        let asked = Arc::new(AtomicUsize::new(0));
        let allow = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let session: Arc<Mutex<Option<Shell>>> = Arc::default();
        let (size, sizes) = channel();
        let (count, says, shell, size) = (asked.clone(), allow.clone(), session.clone(), Mutex::new(size));
        let remote = Remote::new(folder.clone(), move |ask| match ask {
            Ask::Approve(newcomer) => {
                count.fetch_add(1, Ordering::SeqCst);
                assert_eq!(newcomer.check.len(), 7);
                newcomer.reply.send(says.load(Ordering::SeqCst)).unwrap();
            }
            Ask::Sessions(reply) => {
                let one = Info {
                    id: 1,
                    name: "shell".into(),
                    shell: "sh".into(),
                    folder: None,
                    branch: None,
                    running: Some("make".into()),
                    alert: false,
                };
                reply.send(vec![one]).unwrap();
            }
            Ask::Attach(_, reply) => {
                let shell = lock(&shell);
                let wire = shell.as_ref().map(|s| Wire::new(s.term.clone(), s.tap.clone(), s.pty.clone()));
                reply.send(wire).unwrap();
            }
            Ask::Size { size: grid, shared, .. } => {
                let _ = lock(&size).send(grid);
                assert!(!shared || grid.is_some());
            }
            _ => {}
        });
        remote.open().unwrap();
        Self { remote, folder, asked, allow, sizes, session }
    }

    fn print(&self) -> Print {
        lock(&self.remote.state).open.as_ref().unwrap().print
    }

    fn code(&self) -> String {
        self.remote.new_code().unwrap();
        lock(&self.remote.state).code.as_ref().unwrap().text.clone()
    }

    fn paired(&self) -> Pocket {
        let phone = Pocket::new(self, self.print(), true);
        let answer = phone.pair(&self.code());
        assert!(answer.starts_with("wait\n{\"name\""), "{answer}");
        phone
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        self.remote.close();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn strangers_can_do_nothing_but_ask() {
    let pc = Pc::new();
    let stranger = Pocket::new(&pc, pc.print(), true);
    for line in
        ["hello", &format!("web {SECRET}\nGET / HTTP/1.1\r\n\r\n"), "tunnel 80", "file C:\\Windows\\win.ini", ""]
    {
        assert_eq!(stranger.ask(line), "unknown\n", "{line}");
    }
    let nobody = Pocket::new(&pc, pc.print(), false);
    assert_eq!(nobody.ask("hello"), "");
    // The phone does not talk to a computer with another certificate.
    let fooled = Pocket::new(&pc, [7; 32], true);
    assert!(fooled.connect("hello").is_err());
}

#[test]
fn a_code_pairs_one_phone_and_only_for_a_while() {
    let pc = Pc::new();
    let [first, second, third] = std::array::from_fn(|_| Pocket::new(&pc, pc.print(), true));
    assert!(first.pair("").contains("no longer works"), "there is no code yet");
    let code = pc.code();
    assert!(first.pair("guess").contains("not the code"));
    assert!(first.pair(&code).contains("\"name\""));
    assert!(first.ask("hello").contains("version"));
    assert!(second.pair(&code).contains("no longer works"), "a code works once");

    let code = pc.code();
    lock(&pc.remote.state).code.as_mut().unwrap().until = Instant::now();
    assert!(second.pair(&code).contains("no longer works"), "it is too old");

    let code = pc.code();
    for _ in 0..TRIES {
        assert!(second.pair("guess").contains("not the code"));
    }
    assert!(second.pair(&code).contains("no longer works"), "too many tries");

    assert_eq!(pc.asked.load(Ordering::SeqCst), 1);
    pc.allow.store(false, Ordering::SeqCst);
    assert!(third.pair(&pc.code()).contains("did not allow"));
    assert_eq!(third.ask("hello"), "unknown\n");
    // The two phones that are paired after each other have different names.
    pc.allow.store(true, Ordering::SeqCst);
    assert!(second.pair(&pc.code()).contains("\"name\""));
    let names: Vec<String> = pc.remote.status().phones.into_iter().map(|p| p.name).collect();
    assert_eq!(names, ["Pocket", "Pocket 2"]);
}

#[test]
fn a_removed_phone_is_cut_off_at_once() {
    let pc = Pc::new();
    let phone = pc.paired();
    let mut open = phone.connect(&format!("web {SECRET}")).unwrap();
    let request = format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:1\r\nCookie: ffs={SECRET}\r\n\r\n");
    open.write_all(request.as_bytes()).unwrap();
    let mut start = [0; 15];
    open.read_exact(&mut start).unwrap();
    assert_eq!(&start, b"HTTP/1.1 200 OK");

    assert!(pc.remote.command("remove nobody").starts_with("no\nThere is no device named nobody. Paired: Pocket"));
    assert!(pc.remote.command("remove pocket").starts_with("ok\n"));
    let since = Instant::now();
    let _ = open.read_to_end(&mut Vec::new());
    assert!(since.elapsed() < Duration::from_secs(2), "it was still connected");
    assert_eq!(phone.ask("hello"), "unknown\n");
    // Nor after a restart.
    pc.remote.close();
    pc.remote.open().unwrap();
    let again = Pocket { port: lock(&pc.remote.state).open.as_ref().unwrap().port.number, config: phone.config };
    assert_eq!(again.ask("hello"), "unknown\n");
}

#[test]
fn turned_off_there_is_no_port_and_the_phone_is_known_afterwards() {
    let pc = Pc::new();
    let (phone, print) = (pc.paired(), pc.print());
    pc.remote.close();
    assert!(phone.connect("hello").is_err());
    pc.remote.open().unwrap();
    assert_eq!(pc.print(), print, "the certificate stays");
    let port = lock(&pc.remote.state).open.as_ref().unwrap().port.number;
    assert!(Pocket { port, config: phone.config }.ask("hello").contains("version"));
}

#[test]
fn other_apps_and_pages_are_kept_out() {
    let pc = Pc::new();
    let phone = pc.paired();
    let ok = |answer: String| answer.starts_with("HTTP/1.1 200");
    assert!(ok(phone.get("/", "")) && ok(phone.get("/api/sessions", "Origin: http://127.0.0.1:5000\r\n")));
    let without = |cookie: &str| phone.request(&format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:5000\r\n{cookie}\r\n"));
    for refused in [
        without(""),
        without("Cookie: ffs=wrong\r\n"),
        phone.get("/api/sessions", "Origin: http://127.0.0.1:3000\r\n"),
        phone.get("/api/sessions", "Origin: null\r\n"),
        phone.get("/api/sessions", "Sec-Fetch-Site: cross-site\r\n"),
        phone.get("/api/terminal/1", "Upgrade: websocket\r\n"),
        phone.request(&format!("POST /api/open HTTP/1.1\r\nHost: 127.0.0.1:5000\r\nCookie: ffs={SECRET}\r\n\r\n")),
        phone.request(&format!("GET / HTTP/1.1\r\nHost: evil.com\r\nCookie: ffs={SECRET}\r\n\r\n")),
    ] {
        assert!(refused.starts_with("HTTP/1.1 403"), "{refused}");
    }
}

#[test]
fn files_come_in_parts_and_pages_are_isolated() {
    let pc = Pc::new();
    let phone = pc.paired();
    pc.remote.allow_files("Pocket", true).unwrap();
    std::fs::write(pc.folder.join("film.mp4"), "0123456789").unwrap();
    std::fs::write(pc.folder.join("page.html"), "<script src=a.js></script>").unwrap();
    std::fs::write(pc.folder.join("a.js"), "1").unwrap();
    let path = |name: &str| files::encode(&pc.folder.join(name).to_string_lossy());
    let film = format!("/api/file?path={}", path("film.mp4"));
    let part = phone.get(&film, "Range: bytes=3-5\r\n");
    assert!(part.starts_with("HTTP/1.1 206") && part.contains("Content-Range: bytes 3-5/10\r\n"), "{part}");
    assert!(part.ends_with("\r\n\r\n345") && part.contains("Content-Type: video/mp4"), "{part}");
    assert!(phone.get(&film, "Range: bytes=10-\r\n").starts_with("HTTP/1.1 416"));
    assert!(phone.get(&film, "").ends_with("0123456789"));
    assert_eq!(phone.ask(&format!("file {}", pc.folder.join("film.mp4").display())), "10\n0123456789");

    let page = phone.get(&format!("/api/file?path={}", path("page.html")), "");
    assert!(page.contains("Content-Security-Policy: sandbox; default-src 'none'"), "{page}");
    let body = serde_json::json!({ "path": pc.folder.join("page.html") }).to_string();
    let made = phone.request(&format!(
        "POST /api/view HTTP/1.1\r\nHost: 127.0.0.1:5000\r\nOrigin: http://127.0.0.1:5000\r\nCookie: ffs={SECRET}\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    ));
    let made: serde_json::Value = serde_json::from_str(made.split_once("\r\n\r\n").unwrap().1).unwrap();
    let url = made["url"].as_str().unwrap();
    let view = |url: &str| phone.request(&format!("GET {url} HTTP/1.1\r\nHost: 127.0.0.1:5000\r\n\r\n"));
    let page = view(url);
    assert!(page.contains("Policy: sandbox allow-scripts") && !page.contains("allow-same-origin"), "{page}");
    assert!(view(&url.replace("page.html", "a.js")).ends_with("\r\n\r\n1"));
    assert!(view(&url.replace("page.html", "../phones.json")).starts_with("HTTP/1.1 404"));
    assert!(view("/view/guess/page.html").starts_with("HTTP/1.1 404"));
}

#[test]
fn files_are_closed_until_they_are_allowed_and_again_when_that_ends() {
    let pc = Pc::new();
    let phone = pc.paired();
    let file = pc.folder.join("notes.md");
    std::fs::write(&file, "# secret").unwrap();
    let path = files::encode(&file.to_string_lossy());
    let post = |phone: &Pocket| {
        let body = serde_json::json!({ "path": file }).to_string();
        phone.request(&format!(
            "POST /api/view HTTP/1.1\r\nHost: 127.0.0.1:5000\r\nOrigin: http://127.0.0.1:5000\r\nCookie: ffs={SECRET}\r\n\
             Content-Length: {}\r\n\r\n{body}",
            body.len()
        ))
    };
    let closed = || {
        for way in
            ["files?path=", &format!("files?path={path}"), &format!("text?path={path}"), &format!("file?path={path}")]
        {
            let answer = phone.get(&format!("/api/{way}"), "");
            assert!(answer.starts_with("HTTP/1.1 400") && answer.contains("may not open files"), "{way}: {answer}");
        }
        assert!(post(&phone).starts_with("HTTP/1.1 400"));
        assert!(phone.ask(&format!("file {}", file.display())).starts_with("no This device may not"));
        assert!(phone.get("/api/sessions", "").contains("\"files\":false"), "the terminal stays");
    };
    closed();
    assert!(pc.remote.command("files on pocket").starts_with("ok\n"));
    assert!(phone.get(&format!("/api/text?path={path}"), "").contains("secret"));
    let made = post(&phone);
    let made: serde_json::Value = serde_json::from_str(made.split_once("\r\n\r\n").unwrap().1).unwrap();
    let view = format!("GET {} HTTP/1.1\r\nHost: 127.0.0.1:5000\r\n\r\n", made["url"].as_str().unwrap());
    assert!(phone.request(&view).ends_with("# secret"));
    let mut open = phone.connect(&format!("web {SECRET}")).unwrap();
    let request = format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:1\r\nCookie: ffs={SECRET}\r\n\r\n");
    open.write_all(request.as_bytes()).unwrap();
    open.read_exact(&mut [0; 15]).unwrap();

    assert!(pc.remote.command("files off pocket").starts_with("ok\n"));
    closed();
    assert!(phone.request(&view).starts_with("HTTP/1.1 404"), "a page that was open is closed too");
    let since = Instant::now();
    let _ = open.read_to_end(&mut Vec::new());
    assert!(since.elapsed() < Duration::from_secs(2), "an old connection went on");
    // Nor after a restart.
    pc.remote.close();
    pc.remote.open().unwrap();
    assert!(!pc.remote.status().phones[0].files);
}

#[test]
fn phones_from_before_keep_their_files() {
    let old = r#"[{ "id": "ab", "name": "Pixel", "seen": 5 }]"#;
    let phones: Vec<Phone> = serde_json::from_str(old).unwrap();
    assert!(phones[0].files && !phones[0].computer);
}

#[test]
fn another_ffs_works_in_the_same_shell() {
    let pc = Pc::new();
    let there = pc.folder.join("other");
    pc.remote.new_code().unwrap();
    // Not over the network of the computer that runs the tests.
    let (link, _) = pc.remote.link().unwrap();
    let link = format!("{}:127.0.0.1", link.rsplit_once(':').unwrap().0);
    let digits = std::cell::RefCell::new(String::new());
    let computer = peer::join(&there, &link, |check| *digits.borrow_mut() = check.into()).unwrap();
    assert_eq!(*digits.borrow(), check(&pc.print(), &Identity::load(&there).unwrap().print));
    assert_eq!(peer::known(&there).unwrap(), std::slice::from_ref(&computer));
    assert!(peer::join(&there, "ffs-remote:1:nonsense", |_| {}).is_err());
    let listed = pc.remote.status().phones.remove(0);
    assert!(listed.computer && !listed.files);

    let mut found = peer::sessions(&there, &computer).unwrap();
    let one = found.pop().unwrap();
    assert_eq!((one.session, one.name.as_str()), (1, "shell  make"));

    // A server there, reached from a port here.
    let server = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut socket, _) = server.accept().unwrap();
        let mut word = String::new();
        socket.read_to_string(&mut word).unwrap();
        socket.write_all(word.to_uppercase().as_bytes()).unwrap();
    });
    let here = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut browser = TcpStream::connect(here.local_addr().unwrap()).unwrap();
    let (folder, other, socket) = (there.clone(), computer.clone(), here.accept().unwrap().0);
    let tunnel = std::thread::spawn(move || peer::tunnel(&folder, &other, port, &socket));
    browser.write_all(b"ping").unwrap();
    browser.shutdown(std::net::Shutdown::Write).unwrap();
    let mut answer = String::new();
    browser.read_to_string(&mut answer).unwrap();
    assert_eq!(answer, "PING");
    tunnel.join().unwrap().unwrap();

    *lock(&pc.session) = Some(Shell::start());
    let size = GridSize { cols: 90, lines: 20 };
    let term = Arc::new(FairMutex::new(Term::new(term::Config::default(), &size, VoidListener)));
    let source = pty::Source::Peer(Box::new(one));
    let keys = pty::spawn(source, term.clone(), Arc::default(), VoidListener, |_, _| None, || {}).unwrap();
    keys.send(Msg::Resize(WindowSize { num_cols: 90, num_lines: 20, cell_width: 10, cell_height: 20 }));
    let shows = |term: &FairMutex<Term<VoidListener>>, wanted: &str| {
        let since = Instant::now();
        loop {
            let text: String = term.lock().grid().display_iter().map(|cell| cell.c).collect();
            if text.contains(wanted) {
                return;
            }
            assert!(since.elapsed() < Duration::from_secs(20), "no {wanted} in {text}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let wanted = pc.sizes.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    assert_eq!((wanted.cols, wanted.lines), (90, 20));
    // What either side types, both see.
    let ((mine, first), (theirs, second)) = (echo("mine"), echo("theirs"));
    let (host, host_keys) = lock(&pc.session).as_ref().map(|s| (s.term.clone(), s.pty.clone())).unwrap();
    shows(&term, if cfg!(windows) { ">" } else { "$" });
    keys.send(Msg::Input(theirs));
    shows(&host, &second);
    shows(&term, &second);
    host_keys.send(Msg::Input(mine));
    shows(&term, &first);
    // The picture has the size of the shell, not the one of this terminal.
    assert_eq!(term.lock().columns(), 120);

    // Taking files back cuts the line for a moment, the terminal finds its way back.
    pc.remote.allow_files(&listed.name, false).unwrap();
    shows(&term, "Looking for");
    let (typed, third) = echo("again");
    host_keys.send(Msg::Input(typed));
    shows(&term, &third);

    // Removed, it is over.
    pc.remote.remove(&listed.name).unwrap();
    assert!(peer::sessions(&there, &computer).unwrap_err().contains("no longer knows"));
    keys.send(Msg::Stop);
}

#[test]
fn a_tunnel_reaches_only_its_port() {
    let pc = Pc::new();
    let phone = pc.paired();
    let server = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut socket, _) = server.accept().unwrap();
        let mut word = [0; 5];
        socket.read_exact(&mut word).unwrap();
        word.reverse();
        socket.write_all(&word).unwrap();
    });
    assert_eq!(phone.ask(&format!("tunnel {port}\nping")), "ok\n\ngnip");
    assert_eq!(phone.ask(&format!("tunnel {port}")), "no\n");
}

struct Shell {
    term: Arc<FairMutex<Term<VoidListener>>>,
    tap: Arc<Tap>,
    pty: pty::Handle,
}

impl Shell {
    fn start() -> Self {
        let program = if cfg!(windows) { "cmd.exe" } else { "/bin/sh" };
        let options = tty::Options { shell: Some(tty::Shell::new(program.into(), Vec::new())), ..Default::default() };
        let size = GridSize { cols: 120, lines: 30 };
        let window = WindowSize { num_cols: 120, num_lines: 30, cell_width: 10, cell_height: 20 };
        let term = Arc::new(FairMutex::new(Term::new(term::Config::default(), &size, VoidListener)));
        let source = pty::Source::Shell(tty::new(&options, window, 0).unwrap(), None, Default::default());
        let tap = Arc::new(Tap::default());
        let pty = pty::spawn(source, term.clone(), tap.clone(), VoidListener, |_, _| None, || {}).unwrap();
        Self { term, tap, pty }
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        self.tap.close();
        self.pty.send(Msg::Stop);
    }
}

/// What to type, and what only the shell can make of it.
fn echo(word: &str) -> (Vec<u8>, String) {
    match cfg!(windows) {
        true => (format!("echo {word}-%OS%\r").into(), format!("{word}-Windows_NT")),
        false => (format!("echo {word}-$((1+1))\r").into(), format!("{word}-2")),
    }
}

struct Screen {
    socket: tungstenite::WebSocket<Stream>,
    text: String,
    pictures: usize,
}

impl Screen {
    fn open(phone: &Pocket) -> Self {
        let stream = phone.connect(&format!("web {SECRET}")).unwrap();
        let request = tungstenite::http::Request::get("ws://127.0.0.1:5000/api/terminal/1")
            .header("Host", "127.0.0.1:5000")
            .header("Origin", "http://127.0.0.1:5000")
            .header("Cookie", format!("ffs={SECRET}"))
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
            .body(())
            .unwrap();
        let socket = tungstenite::client(request, stream).unwrap().0;
        Self { socket, text: String::new(), pictures: 0 }
    }

    fn until(&mut self, wanted: &str) {
        let since = Instant::now();
        while !self.text.contains(wanted) {
            assert!(since.elapsed() < Duration::from_secs(20), "no {wanted} in {}", self.text);
            let Message::Binary(bytes) = self.socket.read().unwrap() else { continue };
            let skip = if bytes[0] == 1 { 5 } else { 1 };
            if bytes[0] == 1 {
                self.text.clear();
                self.pictures += 1;
            }
            self.text += &String::from_utf8_lossy(&bytes[skip..]);
        }
    }

    fn say(&mut self, value: serde_json::Value) {
        self.socket.send(Message::Text(value.to_string().into())).unwrap();
    }
}

#[test]
fn a_phone_types_in_a_shell_that_outlives_it() {
    let pc = Pc::new();
    let phone = pc.paired();
    *lock(&pc.session) = Some(Shell::start());
    let mut screen = Screen::open(&phone);
    screen.say(serde_json::json!({ "size": [40, 20] }));
    let size = pc.sizes.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!((size.cols, size.lines), (40, 20));
    let ((typed, first), (again, second)) = (echo("one"), echo("later"));
    screen.socket.send(Message::Binary(typed.into())).unwrap();
    screen.until(&first);
    drop(screen);
    assert!(pc.sizes.recv_timeout(Duration::from_secs(10)).unwrap().is_none(), "the size is free again");

    // What was there comes back, and the shell still listens.
    let mut screen = Screen::open(&phone);
    screen.until(&first);
    assert_eq!(screen.pictures, 1);
    screen.socket.send(Message::Binary(again.into())).unwrap();
    screen.until(&second);

    lock(&pc.session).take();
    while !matches!(screen.socket.read(), Ok(Message::Text(text)) if text.contains("closed")) {}
}

#[test]
fn a_phone_that_stops_reading_does_not_slow_the_shell() {
    let pc = Pc::new();
    let phone = pc.paired();
    *lock(&pc.session) = Some(Shell::start());
    let term = lock(&pc.session).as_ref().unwrap().term.clone();
    let shown = |wanted: &str| {
        let term = term.lock();
        let text: String = term.grid().display_iter().map(|cell| cell.c).collect();
        text.contains(wanted)
    };
    // About 2 MB, more than any buffer on the way.
    let flood = |mark: &str| {
        let line = "x".repeat(100);
        let (end, done) = echo(mark);
        let mut command = if cfg!(windows) {
            format!("(for /l %i in (1,1,20000) do @echo {line}) & ").into_bytes()
        } else {
            format!("i=0; while [ $i -lt 20000 ]; do echo {line}; i=$((i+1)); done; ").into_bytes()
        };
        command.extend(end);
        let since = Instant::now();
        lock(&pc.session).as_ref().unwrap().pty.send(Msg::Input(command));
        while !shown(&done) {
            assert!(since.elapsed() < Duration::from_secs(60), "the shell is stuck");
            std::thread::sleep(Duration::from_millis(5));
        }
        since.elapsed()
    };
    let alone = flood("alone");
    // It joins, and then never reads again.
    let stalled = Screen::open(&phone);
    std::thread::sleep(Duration::from_millis(200));
    let watched = flood("watched");
    assert!(watched < alone * 2 + Duration::from_secs(2), "{watched:?} instead of {alone:?}");
    drop(stalled);
    // One that comes afterwards sees the end.
    Screen::open(&phone).until(&echo("watched").1);
}

#[test]
fn both_sides_show_the_same_digits() {
    assert_eq!(check(&[1; 32], &[2; 32]), "722 575");
}
