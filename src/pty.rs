// alacritty_terminal's own event loop hides OSC 133 and stalls on Windows after a large burst.

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener, OnResize, WindowSize};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::Term;
use alacritty_terminal::tty::{ChildEvent, EventedPty, EventedReadWrite, Pty};
use alacritty_terminal::vte::ansi::Processor;
use polling::{Event as PollEvent, Events, PollMode, Poller};

use crate::marks::{Guest, Mark, Piece, Scanner};
use crate::pictures::Print;
use crate::remote::peer::Peer;
use crate::remote::stream::Tap;

const TURN: usize = 64 * 1024;
/// The Escape key in the encoding of Windows, down and up.
const ESCAPE: &[u8] = b"\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_";

pub enum Msg {
    Input(Vec<u8>),
    Resize(WindowSize),
    Stop,
}

pub enum Source {
    /// With the key of its marks, and the one of a shell on a server.
    Shell(Pty, Option<String>, Guest),
    #[cfg(windows)]
    Guest(Pipes),
    /// A session of another computer.
    Peer(Box<Peer>),
}

/// The ends of a console that another process runs.
#[cfg(windows)]
pub struct Pipes {
    pub input: std::fs::File,
    pub output: std::fs::File,
    pub signal: std::fs::File,
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Msg>,
    poller: Arc<Poller>,
}

impl Handle {
    pub fn send(&self, msg: Msg) {
        let _ = self.tx.send(msg);
        let _ = self.poller.notify();
    }
}

pub fn spawn<T: EventListener + Send + 'static>(
    source: Source,
    term: Arc<FairMutex<Term<T>>>,
    tap: Arc<Tap>,
    listener: T,
    on_mark: impl FnMut(Mark, &mut Term<T>) -> Option<Print> + Send + 'static,
    after_turn: impl FnMut() + Send + 'static,
) -> io::Result<Handle> {
    let (tx, rx) = channel();
    let poller = Arc::new(Poller::new()?);
    let handle = Handle { tx, poller: poller.clone() };
    let (pty, key, guest) = match source {
        Source::Shell(pty, key, guest) => (pty, key, guest),
        Source::Peer(peer) => {
            peer.serve(rx, term, tap, listener)?;
            return Ok(handle);
        }
        #[cfg(windows)]
        Source::Guest(pipes) => {
            serve_guest(pipes, rx, term, tap, listener, on_mark, after_turn)?;
            return Ok(handle);
        }
    };
    let mut shell = Loop {
        pty,
        scanner: Scanner::new(key, guest),
        term,
        tap,
        listener,
        poller,
        rx,
        unsent: VecDeque::new(),
        encoded: false,
        size: None,
        settled: Instant::now(),
        asks: false,
        on_mark,
        after_turn,
    };
    std::thread::Builder::new().name("shell".into()).spawn(move || {
        if let Err(e) = shell.run() {
            log!("lost a shell: {e}");
        }
        let _ = shell.pty.deregister(&shell.poller);
    })?;
    Ok(handle)
}

/// Shows a piece of the output, here and on the phones.
fn take<T: EventListener>(
    piece: Piece,
    parser: &mut Processor,
    term: &mut Term<T>,
    tap: &Tap,
    on_mark: &mut impl FnMut(Mark, &mut Term<T>) -> Option<Print>,
) {
    let print = match piece {
        Piece::Text(text) => {
            parser.advance(term, text);
            return tap.text(text, parser.sync_timeout().sync_timeout().is_some());
        }
        Piece::Mark(mark) => on_mark(mark, term),
    };
    let Some(print) = print else { return };
    let link = term.grid().cursor.template.hyperlink();
    parser.advance(term, print.ours.as_bytes());
    let held = parser.sync_timeout().sync_timeout().is_some();
    if !held {
        term.grid_mut().cursor.template.set_hyperlink(link);
    }
    tap.text(print.plain.as_bytes(), held);
}

#[cfg(windows)]
fn serve_guest<T: EventListener + Send + 'static>(
    mut pipes: Pipes,
    rx: Receiver<Msg>,
    term: Arc<FairMutex<Term<T>>>,
    tap: Arc<Tap>,
    listener: T,
    mut on_mark: impl FnMut(Mark, &mut Term<T>) -> Option<Print> + Send + 'static,
    mut after_turn: impl FnMut() + Send + 'static,
) -> io::Result<()> {
    std::thread::Builder::new().name("guest output".into()).spawn(move || {
        let (mut parser, mut scanner): (Processor, _) = (Processor::new(), Scanner::default());
        let mut buffer = vec![0; TURN];
        // shortcut: synchronized updates are not cut off after their time limit, they end with the next output.
        while let Ok(len @ 1..) = pipes.output.read(&mut buffer) {
            let mut term = term.lock();
            scanner.feed(&buffer[..len], |piece| take(piece, &mut parser, &mut term, &tap, &mut on_mark));
            drop(term);
            after_turn();
            listener.send_event(Event::Wakeup);
        }
        listener.send_event(Event::Exit);
    })?;
    std::thread::Builder::new().name("guest input".into()).spawn(move || {
        // Dropping the pipes closes the console.
        for msg in rx {
            let sent = match msg {
                Msg::Input(bytes) => pipes.input.write_all(&bytes),
                Msg::Resize(size) => pipes.signal.write_all(&resize_signal(size)),
                Msg::Stop => break,
            };
            if sent.is_err() {
                break;
            }
        }
    })?;
    Ok(())
}

/// What ConPTY reads from its signal pipe: the number of the request, the columns, the lines.
#[cfg(windows)]
fn resize_signal(size: WindowSize) -> Vec<u8> {
    [8, size.num_cols, size.num_lines].iter().flat_map(|n| n.to_le_bytes()).collect()
}

/// How long ConPTY may take to ask for the cursor, and to read the answer.
const ASKING: Duration = Duration::from_millis(300);
const READING: Duration = Duration::from_millis(30);
/// How it asks.
const WHERE: &[u8] = b"\x1b[6n";

struct Loop<T: EventListener, M, A> {
    pty: Pty,
    scanner: Scanner,
    term: Arc<FairMutex<Term<T>>>,
    tap: Arc<Tap>,
    listener: T,
    poller: Arc<Poller>,
    rx: Receiver<Msg>,
    unsent: VecDeque<u8>,
    /// A key went out in the encoding of Windows. From then on ConPTY waits for more after a lone escape.
    encoded: bool,
    /// The size that comes next, and until when it has to wait, see `resize`.
    size: Option<WindowSize>,
    settled: Instant,
    /// ConPTY is about to ask where the cursor is.
    asks: bool,
    on_mark: M,
    after_turn: A,
}

impl<T: EventListener, M: FnMut(Mark, &mut Term<T>) -> Option<Print>, A: FnMut()> Loop<T, M, A> {
    fn run(&mut self) -> io::Result<()> {
        let mut interest = PollEvent::readable(0);
        // SAFETY: `spawn` deregisters the pty before dropping it.
        unsafe { self.pty.register(&self.poller, interest, PollMode::Level)? };
        let mut parser: Processor = Processor::new();
        let mut buffer = vec![0; TURN];
        let mut events = Events::new();
        let mut more = false;
        loop {
            let held_until = parser.sync_timeout().sync_timeout();
            let due = held_until.into_iter().chain(self.size.map(|_| self.settled)).min();
            let timeout =
                if more { Some(Duration::ZERO) } else { due.map(|at| at.saturating_duration_since(Instant::now())) };
            events.clear();
            match self.poller.wait(&mut events, timeout) {
                Err(e) if e.kind() != ErrorKind::Interrupted => return Err(e),
                _ => {}
            }
            if held_until.is_some_and(|at| at <= Instant::now()) {
                let mut term = self.term.lock();
                parser.stop_sync(&mut *term);
                self.tap.released();
                drop(term);
                self.listener.send_event(Event::Wakeup);
            }

            loop {
                match self.rx.try_recv() {
                    Ok(Msg::Input(bytes)) => {
                        self.encoded |= cfg!(windows) && bytes.starts_with(b"\x1b[") && bytes.ends_with(b"_");
                        self.unsent.extend(if self.encoded && bytes == b"\x1b" { ESCAPE } else { &bytes });
                    }
                    Ok(Msg::Resize(size)) => self.size = Some(size),
                    Ok(Msg::Stop) | Err(TryRecvError::Disconnected) => return Ok(()),
                    Err(TryRecvError::Empty) => break,
                }
            }

            self.resize();
            more = self.read(&mut buffer, &mut parser)?;

            if let Some(ChildEvent::Exited(_)) = self.pty.next_child_event() {
                self.listener.send_event(Event::Exit);
                return Ok(());
            }

            self.write()?;
            let writable = !self.unsent.is_empty();
            if writable != interest.writable {
                interest.writable = writable;
                self.pty.reregister(&self.poller, interest, PollMode::Level)?;
            }
        }
    }

    /// After each new size ConPTY asks where the cursor is, but it takes only one answer for itself. When it has asked
    /// twice by then, the shell gets the other answer as if it were typed.
    fn resize(&mut self) {
        let now = Instant::now();
        if self.settled <= now
            && let Some(size) = self.size.take()
        {
            self.pty.on_resize(size);
            if cfg!(windows) {
                (self.settled, self.asks) = (now + ASKING, true);
            }
        }
    }

    fn read(&mut self, buffer: &mut [u8], parser: &mut Processor) -> io::Result<bool> {
        let mut len = 0;
        while len < buffer.len() {
            match self.pty.reader().read(&mut buffer[len..]) {
                Ok(0) => break,
                Ok(n) => len += n,
                Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock) => break,
                // Linux returns EIO when the shell exits.
                Err(_) if cfg!(target_os = "linux") => break,
                Err(e) => return Err(e),
            }
        }
        if len == 0 {
            return Ok(false);
        }
        let mut term = self.term.lock();
        let mut output = &buffer[..len];
        if self.asks
            && let Some(at) = output.windows(WHERE.len()).position(|bytes| bytes == WHERE)
        {
            self.scanner.feed(&output[..at], |piece| take(piece, parser, &mut term, &self.tap, &mut self.on_mark));
            // The window can be busy for a second, and by then the shell has printed something and the answer is wrong.
            let cursor = term.grid().cursor.point;
            self.unsent.extend(format!("\x1b[{};{}R", cursor.line.0 + 1, cursor.column.0 + 1).bytes());
            (self.settled, self.asks) = (Instant::now() + READING, false);
            output = &output[at + WHERE.len()..];
        }
        self.scanner.feed(output, |piece| take(piece, parser, &mut term, &self.tap, &mut self.on_mark));
        drop(term);
        (self.after_turn)();
        if parser.sync_bytes_count() < len {
            self.listener.send_event(Event::Wakeup);
        }
        Ok(len == buffer.len())
    }

    fn write(&mut self) -> io::Result<()> {
        while !self.unsent.is_empty() {
            let (bytes, _) = self.unsent.as_slices();
            match self.pty.writer().write(bytes) {
                Ok(0) => break,
                Ok(n) => drop(self.unsent.drain(..n)),
                Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock) => break,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::index::{Column, Line, Point};
    use alacritty_terminal::term::Config;
    use alacritty_terminal::tty;

    use super::*;
    use crate::session::GridSize;

    #[test]
    fn a_burst_of_output_does_not_freeze() {
        let file = std::env::temp_dir().join(format!("ffs-burst-{}.txt", std::process::id()));
        std::fs::write(&file, "a line of forty characters, more or less\r\n".repeat(60_000) + "the end").unwrap();

        let size = GridSize { cols: 80, lines: 24 };
        let window = WindowSize { num_cols: 80, num_lines: 24, cell_width: 10, cell_height: 20 };
        let options = tty::Options {
            shell: Some(tty::Shell::new("cmd".into(), vec!["/c".into(), format!("type {} & pause", file.display())])),
            ..Default::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(Config::default(), &size, VoidListener)));
        let pty = tty::new(&options, window, 0).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        let handle = spawn(
            Source::Shell(pty, None, Guest::default()),
            term.clone(),
            Arc::default(),
            VoidListener,
            |_, _| None,
            || {},
        )
        .unwrap();

        let screen = || term.lock().bounds_to_string(Point::new(Line(0), Column(0)), Point::new(Line(23), Column(79)));
        let start = Instant::now();
        while !screen().contains("the end") && start.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let last = screen();
        handle.send(Msg::Stop);
        let _ = std::fs::remove_file(file);
        assert!(last.contains("the end"), "output stopped early:\n{last}");
    }

    /// The key that sends a spare shell to its folder is written in the encoding of Windows. After one of those, ConPTY
    /// takes a lone escape for the start of something longer.
    #[test]
    fn escape_works_after_a_key_in_the_encoding_of_windows() {
        let size = GridSize { cols: 80, lines: 24 };
        let window = WindowSize { num_cols: 80, num_lines: 24, cell_width: 10, cell_height: 20 };
        let keys = "'ready'; while (1) { 'got ' + [Console]::ReadKey($true).Key }";
        let shell = tty::Shell::new("powershell".into(), ["-NoProfile", "-Command", keys].map(str::to_owned).to_vec());
        let options = tty::Options { shell: Some(shell), escape_args: true, ..Default::default() };
        let term = Arc::new(FairMutex::new(Term::new(Config::default(), &size, VoidListener)));
        let source = Source::Shell(tty::new(&options, window, 0).unwrap(), None, Guest::default());
        let handle = spawn(source, term.clone(), Arc::default(), VoidListener, |_, _| None, || {}).unwrap();
        let screen = || term.lock().bounds_to_string(Point::new(Line(0), Column(0)), Point::new(Line(23), Column(79)));
        let shows = |wanted: &str| {
            let start = Instant::now();
            while !screen().contains(wanted) {
                assert!(start.elapsed() < Duration::from_secs(20), "no {wanted} in:\n{}", screen());
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        shows("ready");
        handle.send(Msg::Input(b"\x1b[131;0;0;1;0;1_\x1b[131;0;0;0;0;1_".to_vec()));
        shows("got F20");
        handle.send(Msg::Input(b"\x1b".to_vec()));
        shows("got Escape");
        handle.send(Msg::Input(b"\x1b[A".to_vec()));
        shows("got UpArrow");
        handle.send(Msg::Stop);
    }
}
