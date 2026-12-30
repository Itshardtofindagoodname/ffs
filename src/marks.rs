use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Prompt,
    Input,
    Run(Option<String>),
    Done(Option<i32>),
    Folder(PathBuf),
    Message(String),
    /// All of what a program sent for a picture, see `pictures`.
    Picture(Vec<u8>),
    /// A program asks how large a cell is.
    CellSize,
}

#[derive(Debug, PartialEq)]
pub enum Piece<'a> {
    Text(&'a [u8]),
    Mark(Mark),
}

const OURS: [&[u8]; 4] = [b"133;", b"7;", b"9;", b"777;"];
const LONGEST: usize = 64 * 1024;
pub const LONGEST_PICTURE: usize = 48 * 1024 * 1024;
const CELL_SIZE: &[u8] = b"[16t";

/// What an escape starts.
enum Start {
    Other,
    /// The rest has to come first.
    Unknown,
    Mark,
    Picture,
    CellSize,
}

fn start(rest: &[u8]) -> Start {
    let begins = |with: &[u8]| rest.starts_with(with) || with.starts_with(rest);
    if rest.starts_with(CELL_SIZE) {
        return Start::CellSize;
    }
    if [&b"_G"[..], b"]1337;File="].iter().any(|with| rest.starts_with(with)) {
        return Start::Picture;
    }
    if let Some(body) = rest.strip_prefix(b"P") {
        // Sixel, after up to three numbers.
        return match body.iter().take(32).position(|b| !b.is_ascii_digit() && *b != b';') {
            Some(at) if body[at] == b'q' => Start::Picture,
            None if body.len() < 32 => Start::Unknown,
            _ => Start::Other,
        };
    }
    let body = rest.strip_prefix(b"]");
    if body.is_some_and(|body| OURS.iter().any(|ours| body.starts_with(ours) || ours.starts_with(body))) {
        return Start::Mark;
    }
    let unknown = rest.is_empty() || [CELL_SIZE, b"_G", b"]1337;File="].iter().any(|with| begins(with));
    if unknown { Start::Unknown } else { Start::Other }
}

/// Where a picture ends that starts with `body`, looking from `from` on, and how long that end is. None is 0 long if
/// something else cut it off.
fn picture_end(body: &[u8], from: usize) -> Option<(usize, usize)> {
    let bell = body.first() == Some(&b']');
    let ends = |b: u8| matches!(b, 0x1b | 0x18 | 0x1a) || (b == 7 && bell);
    let i = from + body.get(from..)?.iter().position(|&b| ends(b))?;
    match (body[i], body.get(i + 1)) {
        (0x1b, None) => None,
        (0x1b, Some(b'\\')) => Some((i, 2)),
        (7, _) => Some((i, 1)),
        _ => Some((i, 0)),
    }
}

#[derive(Default)]
pub struct Scanner {
    held: Vec<u8>,
    /// A picture that has not ended yet, and whether it is too large to keep.
    picture: Option<(Vec<u8>, bool)>,
}

impl Scanner {
    pub fn feed(&mut self, bytes: &[u8], mut out: impl FnMut(Piece)) {
        let mut bytes = bytes;
        if let Some((mut body, mut too_large)) = self.picture.take() {
            // Only what is new can end it, or many small pieces of a large picture would take forever.
            let old = body.len();
            body.extend_from_slice(bytes);
            let Some((len, close)) = picture_end(&body, old - 1) else {
                if body.len() > LONGEST_PICTURE {
                    (body, too_large) = (vec![body[0], body[body.len() - 1]], true);
                }
                self.picture = Some((body, too_large));
                return;
            };
            bytes = &bytes[(len + close).saturating_sub(old)..];
            body.truncate(len);
            if close > 0 && !too_large {
                out(Piece::Mark(Mark::Picture(body)));
            }
        }
        let joined;
        let data = if self.held.is_empty() {
            bytes
        } else {
            self.held.extend_from_slice(bytes);
            joined = std::mem::take(&mut self.held);
            &joined
        };
        let (mut sent, mut i) = (0, 0);
        let mut end = data.len();
        while let Some(at) = data[i..].iter().position(|&b| b == 0x1b).map(|p| p + i) {
            let rest = &data[at + 1..];
            let body = rest.strip_prefix(b"]");
            match start(rest) {
                Start::Mark => {}
                Start::Other => {
                    i = at + 1;
                    continue;
                }
                Start::Unknown => {
                    end = at;
                    break;
                }
                found @ (Start::Picture | Start::CellSize) => {
                    if at > sent {
                        out(Piece::Text(&data[sent..at]));
                    }
                    if matches!(found, Start::CellSize) {
                        out(Piece::Mark(Mark::CellSize));
                        i = at + 1 + CELL_SIZE.len();
                    } else if let Some((len, close)) = picture_end(rest, 0) {
                        if close > 0 {
                            out(Piece::Mark(Mark::Picture(rest[..len].to_vec())));
                        }
                        i = at + 1 + len + close;
                    } else {
                        self.picture = Some((rest.to_vec(), false));
                        i = data.len();
                    }
                    sent = i;
                    continue;
                }
            }
            let Some((len, close)) = body.and_then(terminator) else {
                if data.len() - at > LONGEST {
                    i = at + 1;
                    continue;
                }
                end = at;
                break;
            };
            let after = at + 2 + len + close;
            if close > 0
                && let Some(mark) = parse(&data[at + 2..at + 2 + len])
            {
                if at > sent {
                    out(Piece::Text(&data[sent..at]));
                }
                out(Piece::Mark(mark));
                sent = after;
            }
            i = after;
        }
        if end > sent {
            out(Piece::Text(&data[sent..end]));
        }
        self.held = data[end..].to_vec();
    }
}

fn terminator(body: &[u8]) -> Option<(usize, usize)> {
    let i = body.iter().position(|&b| b == 7 || b == 0x1b)?;
    match (body[i], body.get(i + 1)) {
        (7, _) => Some((i, 1)),
        (_, Some(b'\\')) => Some((i, 2)),
        (_, Some(_)) => Some((i, 0)),
        (_, None) => None,
    }
}

fn parse(body: &[u8]) -> Option<Mark> {
    let body = String::from_utf8_lossy(body);
    let (number, rest) = body.split_once(';')?;
    match number {
        "133" => {
            let mut fields = rest.split(';');
            match fields.next()? {
                "A" => Some(Mark::Prompt),
                "B" => Some(Mark::Input),
                "C" => {
                    let command = fields.find_map(|f| f.strip_prefix("cmdline_url="));
                    Some(Mark::Run(command.map(percent_decode).filter(|c| !c.trim().is_empty())))
                }
                "D" => Some(Mark::Done(fields.next().and_then(|code| code.parse().ok()))),
                _ => None,
            }
        }
        "7" => {
            // Ignore folders of remote hosts.
            let path = rest.strip_prefix("file://")?;
            let path = percent_decode(path.strip_prefix("localhost").unwrap_or(path));
            if !path.starts_with('/') {
                return None;
            }
            let drive = path.as_bytes().get(2) == Some(&b':');
            Some(Mark::Folder(if drive { path[1..].into() } else { path.into() }))
        }
        "9" => {
            // OSC 9;n is a ConEmu command, e.g. progress.
            let command = rest.split_once(';').is_some_and(|(n, _)| n.bytes().all(|b| b.is_ascii_digit()));
            if command { None } else { message(rest) }
        }
        "777" => message(&rest.strip_prefix("notify;")?.replacen(';', ": ", 1)),
        _ => None,
    }
}

fn message(text: &str) -> Option<Mark> {
    let text: String = text.chars().filter(|c| !c.is_control()).take(200).collect();
    (!text.trim().is_empty()).then_some(Mark::Message(text))
}

pub fn percent_decode(text: &str) -> String {
    let (bytes, mut out) = (text.as_bytes(), Vec::new());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |at: usize| bytes.get(at).and_then(|&b| (b as char).to_digit(16));
        match (bytes[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(a), Some(b)) => {
                out.push((a * 16 + b) as u8);
                i += 3;
            }
            (b, ..) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(chunks: &[&[u8]]) -> (Vec<u8>, Vec<Mark>) {
        let (mut scanner, mut text, mut marks) = (Scanner::default(), Vec::new(), Vec::new());
        for chunk in chunks {
            scanner.feed(chunk, |piece| match piece {
                Piece::Text(t) => text.extend_from_slice(t),
                Piece::Mark(m) => marks.push(m),
            });
        }
        (text, marks)
    }

    #[test]
    fn marks_are_found_wherever_the_output_is_cut() {
        let all = b"a\x1b[1mb\x1b]133;A\x07PS> \x1b]133;B\x1b\\\x1b]0;title\x07\x1b]133;C;cmdline_url=ls%20%C3%BC%3B\x07x\x1b]133;D;2\x07";
        let text = b"a\x1b[1mbPS> \x1b]0;title\x07x".to_vec();
        let marks = vec![Mark::Prompt, Mark::Input, Mark::Run(Some("ls ü;".into())), Mark::Done(Some(2))];
        for cut in 0..all.len() {
            assert_eq!(scan(&[&all[..cut], &all[cut..]]), (text.clone(), marks.clone()), "cut at {cut}");
        }
        let bytes: Vec<&[u8]> = all.chunks(1).collect();
        assert_eq!(scan(&bytes), (text, marks));
    }

    #[test]
    fn pictures_are_found_wherever_the_output_is_cut() {
        let all = b"a\x1bP0;1;0q#1~~-~\x1b\\b\x1b_Ga=T,i=1;AAAA\x1b\\c\x1b]1337;File=inline=1:QUJD\x07d\x1b[16te\x1b[1mf\x1bP$qm\x1b\\";
        let text = b"abcde\x1b[1mf\x1bP$qm\x1b\\".to_vec();
        let picture = |body: &[u8]| Mark::Picture(body.to_vec());
        let marks = vec![
            picture(b"P0;1;0q#1~~-~"),
            picture(b"_Ga=T,i=1;AAAA"),
            picture(b"]1337;File=inline=1:QUJD"),
            Mark::CellSize,
        ];
        for cut in 0..all.len() {
            assert_eq!(scan(&[&all[..cut], &all[cut..]]), (text.clone(), marks.clone()), "cut at {cut}");
        }
        let bytes: Vec<&[u8]> = all.chunks(1).collect();
        assert_eq!(scan(&bytes), (text, marks));
        // One that never ends does not take the next sequence with it.
        assert_eq!(scan(&[b"\x1bPq#1~~", b"~\x1b[0mok"]), (b"\x1b[0mok".to_vec(), vec![]));
    }

    #[test]
    fn folders() {
        let folder = |s: &str| scan(&[format!("\x1b]7;{s}\x07").as_bytes()]).1.pop();
        assert_eq!(folder("file:///C:/my%20files"), Some(Mark::Folder("C:/my files".into())));
        assert_eq!(folder("file:///home/me"), Some(Mark::Folder("/home/me".into())));
        assert_eq!(folder("file://server/home/me"), None);
    }

    #[test]
    fn messages() {
        let message = |s: &str| scan(&[format!("\x1b]{s}\x07").as_bytes()]).1.pop();
        assert_eq!(message("9;Build needs you"), Some(Mark::Message("Build needs you".into())));
        assert_eq!(message("777;notify;Build;done; ok"), Some(Mark::Message("Build: done; ok".into())));
        assert_eq!(message("9;4;1;50"), None);
        assert_eq!(message("9;"), None);
    }

    #[test]
    fn unfinished_sequences_do_not_swallow_output() {
        let long = [b"\x1b]9;".as_slice(), &[b'x'; 70_000]].concat();
        assert_eq!(scan(&[&long]).0, long);
        assert_eq!(scan(&[b"\x1b]133;A\x1b[0mok"]), (b"\x1b]133;A\x1b[0mok".to_vec(), vec![]));
    }
}
