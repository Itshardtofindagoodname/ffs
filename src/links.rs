use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Flags;
use regex::Regex;

use crate::config::Pattern;

#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Web(String),
    /// With the line to show.
    File(PathBuf, Option<usize>),
    /// What an agent has changed.
    Changes(crate::edits::Changes),
}

impl Target {
    pub fn name(&self) -> String {
        match self {
            Target::Web(url) => url.split_once("://").map_or(url.as_str(), |u| u.1).trim_end_matches('/').to_owned(),
            Target::File(path, _) => path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned(),
            Target::Changes(_) => "What the agent changed".into(),
        }
    }
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Target::Web(url) => f.write_str(url),
            Target::File(path, None) => write!(f, "{}", path.display()),
            Target::File(path, Some(line)) => write!(f, "{}:{line}", path.display()),
            Target::Changes(changes) => write!(f, "{}", changes.folder.display()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub target: Target,
    /// The cells it covers, line by line.
    pub cells: Vec<(i32, Range<usize>)>,
}

/// What the user wants to click besides addresses and files, like the number of a ticket.
#[derive(Default)]
pub struct Own(Vec<(Regex, String)>);

impl Own {
    pub fn new(patterns: &[Pattern]) -> Result<Self, String> {
        let one = |Pattern { pattern, address }: &Pattern| {
            let wrong = |e: String| format!("the pattern \"{pattern}\" {e}");
            let regex = regex::RegexBuilder::new(pattern).size_limit(1 << 20).build();
            let regex = regex.map_err(|_| wrong("is not a regular expression".into()))?;
            if regex.is_match("") {
                return Err(wrong("also finds nothing, so it would be everywhere".into()));
            }
            // What is on the screen must not choose the site.
            let site =
                host(address).filter(|host| !host.contains('$') && !address.split("://").next().unwrap().contains('$'));
            if site.is_none() || !matches!(resolve(address, None), Some(Target::Web(_))) {
                return Err(wrong("needs an address like https://example.com/$0".into()));
            }
            Ok((regex, address.clone()))
        };
        patterns.iter().map(one).collect::<Result<_, _>>().map(Self)
    }

    /// The address for what is at this place, and which part of the text it is.
    fn at(&self, chars: &[char], at: usize) -> Option<(String, Range<usize>)> {
        if self.0.is_empty() {
            return None;
        }
        // The second half of a wide letter has no letter of its own.
        let (mut text, mut places) = (String::new(), Vec::new());
        for (i, &c) in chars.iter().enumerate().filter(|(_, c)| **c != '\0') {
            places.push((text.len(), i));
            text.push(c);
        }
        let cell = |byte: usize| places.partition_point(|place| place.0 < byte);
        self.0.iter().find_map(|(regex, address)| {
            regex.captures_iter(&text).find_map(|found| {
                let whole = found.get(0)?;
                let start = places.get(cell(whole.start()))?.1;
                let end = places.get(cell(whole.end())).map_or(chars.len(), |place| place.1);
                let end = if cell(whole.end()) == places.len() { places.last()?.1 + 1 } else { end };
                (start..end).contains(&at).then(|| (fill(address, &found), start..end))
            })
        })
    }
}

/// Puts what was found into the address. Nothing in it can become another part of the address.
fn fill(address: &str, found: &regex::Captures) -> String {
    let (mut out, mut rest) = (String::new(), address);
    while let Some((before, after)) = rest.split_once('$') {
        out += before;
        rest = match after.chars().next().and_then(|c| c.to_digit(10)) {
            Some(n) => {
                for byte in found.get(n as usize).map_or("", |m| m.as_str()).bytes() {
                    match byte {
                        b if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) => out.push(b as char),
                        b => out += &format!("%{b:02X}"),
                    }
                }
                &after[1..]
            }
            None => {
                out.push('$');
                after
            }
        };
    }
    out + rest
}

/// A line of text, which may go over several lines of the grid. One char per cell.
pub struct Text {
    pub start: i32,
    pub chars: Vec<char>,
    columns: usize,
}

impl Text {
    pub fn around<T: EventListener>(term: &Term<T>, line: i32) -> Self {
        let (grid, columns) = (term.grid(), term.columns());
        let wraps = |line: i32| grid[Line(line)][Column(columns - 1)].flags.contains(Flags::WRAPLINE);
        let (mut start, mut end) = (line, line);
        // Some programs print one endless line.
        while start > term.topmost_line().0 && line - start < 500 && wraps(start - 1) {
            start -= 1;
        }
        while end < term.screen_lines() as i32 - 1 && end - line < 500 && wraps(end) {
            end += 1;
        }
        let spacers = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
        let cells = (start..=end).flat_map(|line| (0..columns).map(move |c| &grid[Line(line)][Column(c)]));
        let chars = cells.map(|cell| if cell.flags.intersects(spacers) { '\0' } else { cell.c }).collect();
        Self { start, chars, columns }
    }

    pub fn lines(&self) -> i32 {
        (self.chars.len() / self.columns) as i32
    }

    pub fn cells(&self, range: Range<usize>) -> Vec<(i32, Range<usize>)> {
        let mut cells = Vec::new();
        let mut at = range.start;
        while at < range.end {
            let row = at / self.columns;
            let end = range.end.min((row + 1) * self.columns);
            cells.push((self.start + row as i32, at - row * self.columns..end - row * self.columns));
            at = end;
        }
        cells
    }

    fn word(&self, range: &Range<usize>) -> String {
        self.chars[range.clone()].iter().filter(|&&c| c != '\0').collect()
    }
}

fn splits(c: char) -> bool {
    c.is_whitespace() || (c.is_control() && c != '\0') || "\"'`<>|*─│┃".contains(c)
}

/// The part of a line around `at` that could be an address or a file.
fn candidate(chars: &[char], at: usize) -> Option<Range<usize>> {
    if splits(*chars.get(at)?) {
        return None;
    }
    let mut start = (0..at).rev().find(|&i| splits(chars[i])).map_or(0, |i| i + 1);
    let mut end = (at..chars.len()).find(|&i| splits(chars[i])).unwrap_or(chars.len());
    if let Some(i) = (start..end.saturating_sub(2)).find(|&i| chars[i..i + 3] == [':', '/', '/']) {
        // Addresses may follow other text at once, like in [name](https://...).
        let scheme = (start..i).rev().take_while(|&i| chars[i].is_ascii_alphabetic()).last().unwrap_or(i);
        if at >= scheme { start = scheme } else { end = scheme }
    }
    while start < end && "([{".contains(chars[start]) {
        start += 1;
    }
    while start < end {
        let last = chars[end - 1];
        let open = match last {
            ')' => Some('('),
            ']' => Some('['),
            '}' => Some('{'),
            '.' | ',' | ';' | ':' | '!' | '?' | '\0' => None,
            _ => break,
        };
        let count = |c: char| chars[start..end].iter().filter(|&&other| other == c).count();
        if open.is_some_and(|open| count(open) >= count(last)) {
            break;
        }
        end -= 1;
    }
    (start..end).contains(&at).then_some(start..end)
}

/// The host of a web address, with its port. None if a browser could read it in another way.
pub fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '\\', '?', '#']).next()?.rsplit('@').next()?.to_lowercase();
    let plain = |c: char| c.is_ascii_alphanumeric() || ".-:[]".contains(c);
    (!host.is_empty() && host.chars().all(plain)).then_some(host)
}

/// Whether a web address stays on this computer.
pub fn is_here(url: &str) -> bool {
    let Some(host) = host(url) else { return false };
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => &host,
    };
    matches!(name, "localhost" | "127.0.0.1" | "[::1]") || name.ends_with(".localhost")
}

pub fn resolve(word: &str, folder: Option<&Path>) -> Option<Target> {
    static PLACE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(.+?)(?::([0-9]+)(?::[0-9]+)?|\(([0-9]+)(?:,[0-9]+)?\))$").expect("a pattern"));
    if let Some((scheme, rest)) = word.split_once("://")
        && (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
    {
        let has_host = rest.starts_with(|c: char| c.is_alphanumeric() || c == '[');
        return has_host.then(|| Target::Web(word.to_owned()));
    }
    let word = match word.strip_prefix("file://") {
        Some(path) => {
            let path = crate::marks::percent_decode(path.strip_prefix("localhost").unwrap_or(path));
            if path.as_bytes().get(2) == Some(&b':') { path[1..].to_owned() } else { path }
        }
        None => word.to_owned(),
    };
    let file = |name: &str| {
        // Windows signs in to \\server\share just to look whether a file is there.
        if name.is_empty() || name.replace('/', "\\").starts_with("\\\\") || crate::marks::is_away(name) {
            return None;
        }
        let path = match name.strip_prefix('~').filter(|rest| rest.starts_with(['/', '\\'])) {
            Some(rest) => dirs::home_dir()?.join(&rest[1..]),
            None if Path::new(name).is_absolute() => name.into(),
            None => folder?.join(name),
        };
        // One kind of slash, shells and links mix them.
        let path = if cfg!(windows) { PathBuf::from(path.to_string_lossy().replace('/', "\\")) } else { path };
        path.exists().then_some(path)
    };
    if let Some(path) = file(&word) {
        return Some(Target::File(path, None));
    }
    let place = PLACE.captures(&word)?;
    let line = place.get(2).or(place.get(3))?.as_str().parse().ok()?;
    Some(Target::File(file(&place[1])?, Some(line)))
}

pub fn at<T: EventListener>(term: &Term<T>, point: Point, folder: Option<&Path>, own: &Own) -> Option<Link> {
    let text = Text::around(term, point.line.0);
    let i = (point.line.0 - text.start) as usize * text.columns + point.column.0;
    let named = |i: usize| {
        let cell = &term.grid()[Line(text.start + (i / text.columns) as i32)][Column(i % text.columns)];
        cell.hyperlink().filter(|link| !link.uri().starts_with("ffs:"))
    };
    if let Some(link) = named(i) {
        let same = |&i: &usize| named(i).as_ref() == Some(&link);
        let start = (0..i).rev().take_while(same).last().unwrap_or(i);
        let end = (i..text.chars.len()).take_while(same).last().unwrap_or(i) + 1;
        return Some(Link { target: resolve(link.uri(), None)?, cells: text.cells(start..end) });
    }
    // An address that is there stays what it is.
    let usual = candidate(&text.chars, i).and_then(|range| Some((resolve(&text.word(&range), folder)?, range)));
    let own = || own.at(&text.chars, i).map(|(address, range)| (Target::Web(address), range));
    let (target, range) = usual.or_else(own)?;
    Some(Link { target, cells: text.cells(range) })
}

/// Every link in these lines, the last one first.
pub fn all<T: EventListener>(term: &Term<T>, lines: &[i32], folder: Option<&Path>, own: &Own) -> Vec<Target> {
    let mut found: Vec<Target> = Vec::new();
    for &line in lines {
        let text = Text::around(term, line);
        let first = (line - text.start) as usize * text.columns;
        let mut column = 0;
        while column < text.columns {
            let link = at(term, Point::new(Line(line), Column(column)), folder, own);
            let range = candidate(&text.chars, first + column);
            // One of the user can be a part of a word.
            column = match (&link, range) {
                (None, Some(range)) if own.0.is_empty() => range.end - first,
                (Some(link), _) => link.cells.iter().rfind(|cell| cell.0 == line).map_or(column + 1, |cell| cell.1.end),
                _ => column + 1,
            };
            if let Some(link) = link.filter(|link| !found.contains(&link.target)) {
                found.push(link.target);
            }
        }
    }
    found.reverse();
    found
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    use super::*;
    use crate::session::GridSize;

    fn word(text: &str, under: &str) -> Option<String> {
        let chars: Vec<char> = text.chars().collect();
        let at = text[..text.find(under).unwrap()].chars().count();
        candidate(&chars, at).map(|range| chars[range].iter().collect())
    }

    #[test]
    fn addresses_that_leave_this_computer_are_known() {
        for url in ["http://localhost:3000/a", "http://127.0.0.1", "https://[::1]:80/", "http://app.localhost/?q=a"] {
            assert!(is_here(url), "{url}");
        }
        let away = ["https://a.b", "http://localhost.a.b", "http://a.b\\@localhost", "http://localhost@a.b"];
        for url in away.into_iter().chain(["http://a.b/@localhost", "http://a.b?@localhost", "http://local\thost.a"]) {
            assert!(!is_here(url), "{url}");
        }
        assert_eq!(host("https://me@A.b:80/c?d").as_deref(), Some("a.b:80"));
    }

    #[test]
    fn own_patterns_lead_to_their_address_and_nowhere_else() {
        let own =
            |pattern: &str, address: &str| Own::new(&[Pattern { pattern: pattern.into(), address: address.into() }]);
        let tickets = own(r"\b([A-Z]+)-(\d+)\b", "https://x.y/$1/browse?q=$0").unwrap();
        let chars: Vec<char> = "ü see ABC-12, and".chars().collect();
        assert_eq!(tickets.at(&chars, 8), Some(("https://x.y/ABC/browse?q=ABC-12".into(), 6..12)));
        assert_eq!(tickets.at(&chars, 3), None);
        let end: Vec<char> = "ABC-1".chars().collect();
        assert_eq!(tickets.at(&end, 4).unwrap().1, 0..5);
        let quoted = own("'(.+)'", "https://x.y/$1").unwrap();
        let chars: Vec<char> = "'../a?b#c@d'".chars().collect();
        assert_eq!(quoted.at(&chars, 2).unwrap().0, "https://x.y/..%2Fa%3Fb%23c%40d");
        for (pattern, address) in
            [("(", "https://x.y"), ("a*", "https://x.y"), ("a", "https://$0/"), ("a", "$0://x.y"), ("a", "file:///$0")]
        {
            assert!(own(pattern, address).is_err(), "{pattern} {address}");
        }
    }

    #[test]
    fn addresses_end_where_people_mean_them_to() {
        for (text, under, want) in [
            ("see https://a.b/c, then", "a.b", "https://a.b/c"),
            (
                "(https://en.wikipedia.org/wiki/Rust_(language))",
                "wiki",
                "https://en.wikipedia.org/wiki/Rust_(language)",
            ),
            ("[docs](http://localhost:3000/x?a=1&b=[2])", "local", "http://localhost:3000/x?a=1&b=[2]"),
            ("error at src/app.rs:12:5:", "app", "src/app.rs:12:5"),
            ("\"C:\\a b\" 'notes.md'", "notes", "notes.md"),
        ] {
            assert_eq!(word(text, under).as_deref(), Some(want), "{text}");
        }
        assert_eq!(word("a  b", "  "), None);
    }

    #[test]
    fn only_files_that_exist_are_links() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = |name: &str, line| {
            let path = here.join(name);
            let path = if cfg!(windows) { path.to_string_lossy().replace('/', "\\").into() } else { path };
            Some(Target::File(path, line))
        };
        assert_eq!(resolve("README.md", Some(here)), file("README.md", None));
        assert_eq!(resolve("src/app.rs:12:5", Some(here)), file("src/app.rs", Some(12)));
        assert_eq!(resolve("src/app.rs(12,5)", Some(here)), file("src/app.rs", Some(12)));
        assert_eq!(resolve("README.md", None), None);
        for text in ["nope.md", r"\\server\share\x.md", "//server/x.md", "file://server/x.md", "javascript:alert(1)"] {
            assert_eq!(resolve(text, Some(here)), None, "{text}");
        }
        assert_eq!(resolve("https://", None), None);
        assert_eq!(resolve("HTTPS://a.b", None), Some(Target::Web("HTTPS://a.b".into())));
    }

    #[test]
    fn links_are_found_across_lines() {
        let size = GridSize { cols: 20, lines: 5 };
        let mut term = Term::new(Config::default(), &size, VoidListener);
        let text = "go https://example.com/long/way ok\r\n\x1b]8;;https://b.c/\x1b\\here\x1b]8;;\x1b\\ there";
        Processor::<StdSyncHandler>::new().advance(&mut term, text.as_bytes());
        let link = at(&term, Point::new(Line(1), Column(3)), None, &Own::default()).unwrap();
        assert_eq!(link.target, Target::Web("https://example.com/long/way".into()));
        assert_eq!(link.cells, [(0, 3..20), (1, 0..11)]);
        let named = at(&term, Point::new(Line(2), Column(2)), None, &Own::default()).unwrap();
        assert_eq!((named.target, named.cells), (Target::Web("https://b.c/".into()), vec![(2, 0..4)]));
        assert_eq!(at(&term, Point::new(Line(2), Column(6)), None, &Own::default()), None);
        let all = all(&term, &[0, 1, 2, 3, 4], None, &Own::default());
        assert_eq!(all, [Target::Web("https://b.c/".into()), Target::Web("https://example.com/long/way".into())]);
    }
}
