// How devices reach this computer, and how it reaches others: TLS over the local network, and the announcement that lets them find it. Nothing
// else in ffs knows about addresses, so another way in only has to be added here.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, ring as crypto, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{
    ClientConfig, ClientConnection, Connection, DigitallySignedStruct, DistinguishedName, ServerConfig,
    ServerConnection, SignatureScheme,
};

use crate::platform;
use crate::session::lock;

const PORT: u16 = 47333;
const SERVICE: &str = "_ffs-remote._tcp.local.";
const GREETING: Duration = Duration::from_secs(10);
/// How long a write may wait for a phone that is gone.
const STALLED: Duration = Duration::from_secs(20);
const MOST: usize = 256;
/// Of those that have not said who they are yet.
const MOST_GREETING: usize = 32;

/// SHA-256 of a certificate. It is what both sides know each other by.
pub type Print = [u8; 32];

pub fn print_of(certificate: &[u8]) -> Print {
    ring::digest::digest(&ring::digest::SHA256, certificate).as_ref().try_into().expect("SHA-256 has 32 bytes")
}

pub struct Identity {
    pub print: Print,
    config: Arc<ServerConfig>,
    /// To show the same certificate to another computer.
    key: Vec<u8>,
    certificate: Vec<u8>,
}

impl Identity {
    /// Reads the key and the certificate of this computer, or makes them the first time.
    pub fn load(folder: &Path) -> Result<Self, String> {
        let (key_file, file) = (folder.join("key.der"), folder.join("certificate.der"));
        let read = |path: &Path| match std::fs::read(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            other => other.map(Some).map_err(|e| format!("Could not read {}: {e}", path.display())),
        };
        let (key, certificate) = match (read(&key_file)?, read(&file)?) {
            (Some(key), Some(certificate)) => (key, certificate),
            _ => {
                let make = || {
                    let key = rcgen::KeyPair::generate()?;
                    let mut about = rcgen::CertificateParams::new(vec!["ffs".into()])?;
                    about.distinguished_name.push(rcgen::DnType::CommonName, "ffs remote");
                    Ok::<_, rcgen::Error>((key.serialize_der(), about.self_signed(&key)?.der().to_vec()))
                };
                let (key, certificate) = make().map_err(|e| format!("Could not make a certificate: {e}"))?;
                let write = || {
                    std::fs::create_dir_all(folder)?;
                    platform::write_private(&key_file, &key)?;
                    std::fs::write(&file, &certificate)
                };
                write().map_err(|e| format!("Could not save the certificate in {}: {e}", folder.display()))?;
                (key, certificate)
            }
        };
        let print = print_of(&certificate);
        // The other provider needs a C compiler and CMake, and Android does not offer such keys either.
        #[expect(deprecated)]
        let provider = Arc::new(crypto::default_provider());
        let config = ServerConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map(|config| config.with_client_cert_verifier(Arc::new(AnyPhone(provider))))
            .and_then(|config| {
                let key = PrivatePkcs8KeyDer::from(key.clone());
                config.with_single_cert(vec![CertificateDer::from(certificate.clone())], key.into())
            })
            .map_err(|e| format!("The certificate in {} does not work: {e}", folder.display()))?;
        Ok(Self { print, config: Arc::new(config), key, certificate })
    }

    /// Connects to the computer with this certificate, and to no other.
    pub fn connect(&self, address: SocketAddr, computer: Print, wait: Duration) -> io::Result<Conn> {
        #[expect(deprecated)]
        let provider = Arc::new(crypto::default_provider());
        let config = ClientConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(io::Error::other)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Pinned(computer, provider)))
            .with_client_auth_cert(
                vec![CertificateDer::from(self.certificate.clone())],
                PrivatePkcs8KeyDer::from(self.key.clone()).into(),
            )
            .map_err(io::Error::other)?;
        let name = ServerName::try_from("ffs").expect("a name");
        let tls = ClientConnection::new(Arc::new(config), name).map_err(io::Error::other)?;
        Conn::greet(TcpStream::connect_timeout(&address, wait)?, tls.into())
    }
}

/// Only the computer with this certificate.
#[derive(Debug)]
struct Pinned(Print, Arc<CryptoProvider>);

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        match print_of(certificate) == self.0 {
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
        Err(rustls::Error::General("only TLS 1.3".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, certificate, signed, &self.1.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.1.signature_verification_algorithms.supported_schemes()
    }
}

/// Every phone has to prove that it owns its certificate. Whether we know the certificate is checked afterwards, because
/// a new phone has to be able to ask.
#[derive(Debug)]
struct AnyPhone(Arc<CryptoProvider>);

impl ClientCertVerifier for AnyPhone {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("only TLS 1.3".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, certificate, signed, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// A connection to a phone or another computer. One thread can read while another writes.
pub struct Conn {
    /// Of the other side.
    pub phone: Print,
    socket: TcpStream,
    tls: Mutex<Connection>,
    /// Keeps what is encrypted in order on its way out.
    out: Mutex<()>,
}

impl Conn {
    fn accept(socket: TcpStream, config: Arc<ServerConfig>) -> io::Result<Self> {
        Self::greet(socket, ServerConnection::new(config).map_err(io::Error::other)?.into())
    }

    fn greet(socket: TcpStream, mut tls: Connection) -> io::Result<Self> {
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(GREETING))?;
        socket.set_write_timeout(Some(STALLED))?;
        let alive = socket2::TcpKeepalive::new().with_time(GREETING).with_interval(GREETING);
        socket2::SockRef::from(&socket).set_tcp_keepalive(&alive)?;
        let started = std::time::Instant::now();
        while tls.is_handshaking() {
            tls.complete_io(&mut &socket)?;
            if started.elapsed() > GREETING {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
        let certificate = tls.peer_certificates().and_then(|all| all.first());
        let phone = print_of(certificate.ok_or(io::ErrorKind::PermissionDenied)?);
        let conn = Self { phone, socket, tls: Mutex::new(tls), out: Mutex::new(()) };
        conn.send(&[])?;
        Ok(conn)
    }

    pub fn set_patience(&self, wait: Option<Duration>) -> io::Result<()> {
        self.socket.set_read_timeout(wait)
    }

    pub fn close(&self) {
        let _ = self.socket.shutdown(Shutdown::Both);
    }

    /// Says that nothing more comes, after everything that was written.
    pub fn finish(&self) {
        lock(&self.tls).send_close_notify();
        let _ = self.send(&[]);
        let _ = self.socket.shutdown(Shutdown::Write);
    }

    fn send(&self, bytes: &[u8]) -> io::Result<()> {
        let _in_order = lock(&self.out);
        let mut encrypted = Vec::with_capacity(bytes.len() + 256);
        // Small enough for the buffer of rustls.
        let mut parts = bytes.chunks(32 * 1024);
        let mut part = parts.next().unwrap_or_default();
        loop {
            let mut tls = lock(&self.tls);
            tls.writer().write_all(part)?;
            while tls.wants_write() {
                tls.write_tls(&mut encrypted)?;
            }
            drop(tls);
            match parts.next() {
                Some(next) => part = next,
                None => break,
            }
        }
        (&self.socket).write_all(&encrypted)
    }
}

impl Read for &Conn {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut encrypted = [0; 16 * 1024];
        loop {
            match lock(&self.tls).reader().read(buffer) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                other => return other,
            }
            // Not while the lock is held, or nothing could be sent in the meantime.
            let len = (&self.socket).read(&mut encrypted)?;
            if len == 0 {
                return Ok(0);
            }
            let mut tls = lock(&self.tls);
            let mut rest = &encrypted[..len];
            while !rest.is_empty() {
                tls.read_tls(&mut rest)?;
                tls.process_new_packets().map_err(io::Error::other)?;
            }
            let answers = tls.wants_write();
            drop(tls);
            if answers {
                self.send(&[])?;
            }
        }
    }
}

impl Write for &Conn {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.send(bytes)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The open port. Dropping it closes the port, and takes the announcement back.
pub struct Port {
    pub number: u16,
    stopped: Arc<AtomicBool>,
    mdns: Option<ServiceDaemon>,
}

impl Port {
    /// Every connection gets a thread of its own.
    pub fn open(
        identity: &Identity,
        name: &str,
        on_conn: impl Fn(Arc<Conn>) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let bind = |port| TcpListener::bind((Ipv4Addr::UNSPECIFIED, port));
        let listener = (PORT..PORT + 10).find_map(|port| bind(port).ok()).map_or_else(|| bind(0), Ok);
        let listener = listener.map_err(|e| format!("Could not open a port for phones: {e}"))?;
        let number = listener.local_addr().map_err(|e| e.to_string())?.port();
        let stopped = Arc::new(AtomicBool::new(false));
        let (stop, config, on_conn) = (stopped.clone(), identity.config.clone(), Arc::new(on_conn));
        let serve = move || {
            let (all, greeting) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
            for socket in listener.incoming() {
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(socket) = socket else {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                let (Some(one), Some(new)) = (Count::up(&all, MOST), Count::up(&greeting, MOST_GREETING)) else {
                    continue;
                };
                let (config, on_conn) = (config.clone(), on_conn.clone());
                let _ = std::thread::Builder::new().name("phone".into()).spawn(move || {
                    let _one = one;
                    let conn = Conn::accept(socket, config);
                    drop(new);
                    if let Ok(conn) = conn {
                        let conn = Arc::new(conn);
                        on_conn(conn.clone());
                        conn.close();
                    }
                });
            }
        };
        std::thread::Builder::new().name("phones".into()).spawn(serve).map_err(|e| e.to_string())?;
        let mdns = announce(identity, name, number);
        if let Err(e) = &mdns {
            eprintln!("ffs: phones have to know the address, it could not be announced: {e}");
        }
        Ok(Self { number, stopped, mdns: mdns.ok() })
    }

    pub fn announced(&self) -> bool {
        self.mdns.is_some()
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // It waits for the next connection, so here is one.
        let _ = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.number).into(), Duration::from_secs(1));
        if let Some(mdns) = self.mdns.take() {
            let _ = mdns.shutdown();
        }
    }
}

struct Count(Arc<AtomicUsize>);

impl Count {
    fn up(count: &Arc<AtomicUsize>, most: usize) -> Option<Self> {
        let one = Self(count.clone());
        (count.fetch_add(1, Ordering::SeqCst) < most).then_some(one)
    }
}

impl Drop for Count {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn announce(identity: &Identity, name: &str, port: u16) -> Result<ServiceDaemon, mdns_sd::Error> {
    let id = hex(&identity.print);
    let host = format!("ffs-{}.local.", &id[..12]);
    // A label holds 63 bytes.
    let end = (0..=48).rev().find(|&i| name.is_char_boundary(i)).unwrap_or(0).min(name.len());
    let instance = format!("{} {}", name[..end].replace('.', " "), &id[..6]);
    let about = ServiceInfo::new(SERVICE, &instance, &host, "", port, &[("id", id.as_str())][..])?.enable_addr_auto();
    let mdns = ServiceDaemon::new()?;
    mdns.register(about)?;
    Ok(mdns)
}

/// Where a computer says it is now, after its address has changed.
pub fn find(computer: &Print, wait: Duration) -> Option<SocketAddr> {
    let mdns = ServiceDaemon::new().ok()?;
    let (found, until) = (mdns.browse(SERVICE).ok()?, std::time::Instant::now() + wait);
    let id = hex(computer);
    let mut place = None;
    while let Ok(event) = found.recv_timeout(until.saturating_duration_since(std::time::Instant::now())) {
        if let ServiceEvent::ServiceResolved(about) = event
            && about.get_property_val_str("id") == Some(&id)
            && let Some(ip) = about.get_addresses_v4().into_iter().next()
        {
            place = Some((ip, about.get_port()).into());
            break;
        }
    }
    let _ = mdns.shutdown();
    place
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Where a phone in the same network could find this computer, the most likely one first.
pub fn addresses() -> Vec<Ipv4Addr> {
    // Nothing is sent, but the system picks the network it would use.
    let usual = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).and_then(|()| socket.local_addr()));
    let usual = usual.ok().map(|address| address.ip());
    let mut all: Vec<(bool, bool, Ipv4Addr)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_link_local() => {
                let name = interface.name.to_lowercase();
                let inside = ["vethernet", "wsl", "docker", "virtual", "vmnet", "br-", "veth"];
                Some((Some(IpAddr::V4(ip)) != usual, inside.iter().any(|n| name.contains(n)), ip))
            }
            _ => None,
        })
        .collect();
    all.sort();
    all.into_iter().map(|a| a.2).collect()
}
