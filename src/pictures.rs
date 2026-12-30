// Pictures that programs print: sixel, the kitty graphics protocol, and the one of iTerm2.
//
// A picture takes cells like text does. They are printed as spaces with a hidden link that says which part of which
// picture belongs there, so scrolling, clearing and writing over it work by themselves.

use std::collections::{HashMap, VecDeque};
use std::io::{Cursor, Read};
use std::sync::Arc;

use alacritty_terminal::grid::{Dimensions, Row};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Cell;
use base64::Engine;
use image::RgbaImage;

use crate::font;
use crate::preview::Picture;

/// Of all pictures of a session. The oldest ones go first.
const MOST: usize = 128 * 1024 * 1024;
/// On each side. Larger ones are made smaller, no window shows more.
const LARGEST: u32 = 2560;
/// What a program may claim that a picture is wide or tall.
const LIMIT: u32 = 10_000;

/// How many pixels programs should think a cell has.
pub fn unit(cell: font::Cell) -> (f32, f32) {
    // The console of Windows counts like this for sixel pictures, and has to agree with us on where the cursor is.
    if cfg!(windows) { (10.0, 20.0) } else { (cell.w, cell.h) }
}

/// What to print for a picture, for us and for phones, which do not show pictures.
#[derive(Debug, PartialEq)]
pub struct Print {
    pub ours: String,
    pub plain: String,
}

#[derive(Default)]
pub struct Pictures {
    pub unit: (f32, f32),
    all: HashMap<u32, Picture>,
    order: VecDeque<(u32, usize)>,
    used: usize,
    last: u32,
    /// What kitty programs sent, by their number.
    sent: HashMap<u32, Arc<RgbaImage>>,
    /// Which of ours show that.
    shown: Vec<(u32, u32)>,
    /// A kitty picture that comes in pieces.
    pieces: Option<(HashMap<char, String>, Vec<u8>)>,
}

/// The part of a picture that a cell shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub id: u32,
    pub row: usize,
    /// The column of the terminal where the picture starts.
    pub from: usize,
    /// How many cells the whole picture has.
    pub size: (usize, usize),
}

fn address(part: Part) -> String {
    format!("ffs:picture/{}/{}/{}/{}/{}", part.id, part.row, part.from, part.size.0, part.size.1)
}

pub fn part(cell: &Cell) -> Option<Part> {
    // Hardly any cell has a link, so this is quick.
    let link = cell.hyperlink()?;
    let mut numbers = link.uri().strip_prefix("ffs:picture/")?.split('/').map(|n| n.parse::<usize>().ok());
    let mut next = || numbers.next().flatten();
    Some(Part { id: next()? as u32, row: next()?, from: next()?, size: (next()?, next()?) })
}

/// Nothing is on this line, also no part of a picture, whose cells are spaces.
pub fn blank(line: &Row<Cell>) -> bool {
    line.into_iter().all(|cell| cell.c == ' ' && part(cell).is_none())
}

/// Where the cursor goes after a picture.
enum After {
    /// To its last line, right of it.
    Right,
    /// Below where it was, by this many lines.
    Down(usize),
    /// Nowhere.
    Stay,
}

struct Place {
    /// In cells, may be more than there are.
    size: (f32, f32),
    after: After,
}

impl Pictures {
    pub fn new(unit: (f32, f32)) -> Self {
        Self { unit, ..Self::default() }
    }

    pub fn get(&mut self, id: u32) -> Option<&mut Picture> {
        self.all.get_mut(&id)
    }

    pub fn lose_gpu(&mut self) {
        self.all.values_mut().for_each(Picture::lose_gpu);
    }

    /// `body` is what a program sent, without the escape before it and the end. Returns what to print and to answer.
    pub fn take<T>(&mut self, body: &[u8], term: &mut Term<T>) -> (Option<Print>, Option<String>) {
        match body {
            [b'P', body @ ..] => {
                let Some((image, line)) = sixel(body) else { return (None, None) };
                let size = (image.width() as f32 / self.unit.0, image.height() as f32 / self.unit.1);
                let down = (line as f32 / self.unit.1) as usize;
                (self.show(image, None, Place { size, after: After::Down(down) }, term), None)
            }
            [b']', body @ ..] => (self.iterm(body, term), None),
            [b'_', b'G', body @ ..] => self.kitty(body, term),
            _ => (None, None),
        }
    }

    fn show<T>(&mut self, image: RgbaImage, theirs: Option<u32>, place: Place, term: &Term<T>) -> Option<Print> {
        let cursor = term.grid().cursor.point;
        let from = cursor.column.0;
        let (mut wide, mut tall) = place.size;
        let room = (term.columns() - from) as f32;
        // The console of Windows has counted the lines of a sixel picture already.
        if wide > room && !matches!(place.after, After::Down(_)) {
            tall *= room / wide;
        }
        wide = wide.min(room);
        // Almost a whole cell is one.
        let cells = |n: f32| (n - 0.02).ceil().max(1.0) as usize;
        let mut size = (cells(wide), cells(tall).min(1000));
        if matches!(place.after, After::Stay) {
            size.1 = size.1.min(term.screen_lines() - cursor.line.0.max(0) as usize);
        }
        let id = self.keep(image);
        self.shown.extend(theirs.map(|theirs| (theirs, id)));
        let mut print = Print { ours: String::new(), plain: String::new() };
        let mut both = |text: &str| {
            print.ours += text;
            print.plain += text;
        };
        let blank = " ".repeat(size.0);
        for row in 0..size.1 {
            if row > 0 {
                both(&format!("\n\x1b[{}G", from + 1));
            }
            both(&format!("\x1b]8;;{}\x1b\\{blank}\x1b]8;;\x1b\\", address(Part { id, row, from, size })));
        }
        let back = |up: usize| if up > 0 { format!("\x1b[{up}A") } else { String::new() };
        match place.after {
            After::Right => {}
            After::Stay => both(&format!("{}\x1b[{}G", back(size.1 - 1), from + 1)),
            After::Down(lines) if lines < size.1 => both(&format!("{}\x1b[{}G", back(size.1 - 1 - lines), from + 1)),
            After::Down(lines) => both(&format!("{}\x1b[{}G", "\n".repeat(lines + 1 - size.1), from + 1)),
        }
        // Phones get the spaces without the links.
        while let Some(start) = print.plain.find("\x1b]8;;") {
            let Some(end) = print.plain[start..].find("\x1b\\") else { break };
            print.plain.replace_range(start..start + end + 2, "");
        }
        Some(print)
    }

    fn keep(&mut self, image: RgbaImage) -> u32 {
        let large = image.width().max(image.height()) > LARGEST;
        let image = if large { smaller(&image) } else { image };
        let bytes = image.as_raw().len();
        self.last = self.last.wrapping_add(1);
        self.used += bytes;
        self.order.push_back((self.last, bytes));
        self.all.insert(self.last, Picture::new(image));
        while self.used > MOST && self.order.len() > 1 {
            let Some((old, bytes)) = self.order.pop_front() else { break };
            self.all.remove(&old);
            self.shown.retain(|s| s.1 != old);
            self.used -= bytes;
        }
        self.last
    }

    fn iterm<T>(&mut self, body: &[u8], term: &Term<T>) -> Option<Print> {
        let body = body.strip_prefix(b"1337;File=")?;
        let colon = body.iter().position(|&b| b == b':')?;
        let words = String::from_utf8_lossy(&body[..colon]).into_owned();
        let word = |name: &str| words.split(';').find_map(|w| w.split_once('=').filter(|w| w.0 == name).map(|w| w.1));
        // Without it, it is a download, and programs may not save files here.
        if word("inline") != Some("1") {
            return None;
        }
        let image = open(&decode64(&body[colon + 1..])?)?;
        let natural = (image.width() as f32 / self.unit.0, image.height() as f32 / self.unit.1);
        let length = |text: Option<&str>, unit: f32, all: usize| -> Option<f32> {
            let text = text?;
            let number = |end: &str| text.strip_suffix(end).and_then(|n| n.parse::<f32>().ok()).filter(|n| *n > 0.0);
            number("px").map(|n| n / unit).or(number("%").map(|n| n / 100.0 * all as f32)).or(number(""))
        };
        let wide = length(word("width"), self.unit.0, term.columns());
        let tall = length(word("height"), self.unit.1, term.screen_lines());
        self.show(image, None, Place { size: fit(natural, wide, tall), after: After::Right }, term)
    }

    fn kitty<T>(&mut self, body: &[u8], term: &mut Term<T>) -> (Option<Print>, Option<String>) {
        let split = body.iter().position(|&b| b == b';').unwrap_or(body.len());
        let words: HashMap<char, String> = String::from_utf8_lossy(&body[..split])
            .split(',')
            .filter_map(|word| word.split_once('=').and_then(|(k, v)| Some((k.chars().next()?, v.to_owned()))))
            .collect();
        let data = body.get(split + 1..).unwrap_or_default();
        let more = words.get(&'m').is_some_and(|m| m == "1");
        // Only the first piece says what it is.
        let (words, data) = match self.pieces.take() {
            Some((first, mut all)) => {
                all.extend_from_slice(data);
                (first, all)
            }
            None => (words, data.to_vec()),
        };
        if more {
            if data.len() < crate::marks::LONGEST_PICTURE {
                self.pieces = Some((words, data));
            }
            return (None, None);
        }
        let number = |key: char| words.get(&key).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let action = words.get(&'a').map_or("t", String::as_str);
        let id = number('i');
        let (print, done) = match action {
            "t" | "T" | "q" => match kitty_image(&words, &data) {
                Ok(image) => {
                    let image = Arc::new(image);
                    if action != "q" && id != 0 {
                        self.send(id, image.clone());
                    }
                    let print = if action == "T" { self.kitty_place(&words, &image, term) } else { None };
                    (print, Ok(()))
                }
                Err(e) => (None, Err(e)),
            },
            "p" => match self.sent.get(&id).cloned() {
                Some(image) => (self.kitty_place(&words, &image, term), Ok(())),
                None => (None, Err("ENOENT:there is no such picture")),
            },
            "d" => {
                self.kitty_delete(words.get(&'d').map_or("a", String::as_str), id, term);
                return (None, None);
            }
            // shortcut: no moving pictures, add them when a program that people use needs them.
            _ => (None, Err("EINVAL:ffs does not know this action")),
        };
        // Programs that do not say which picture want no answer.
        let quiet = number('q');
        let answer = match done {
            _ if id == 0 => None,
            Ok(()) if quiet >= 1 => None,
            Err(_) if quiet >= 2 => None,
            Ok(()) => Some(format!("\x1b_Gi={id};OK\x1b\\")),
            Err(e) => Some(format!("\x1b_Gi={id};{e}\x1b\\")),
        };
        (print, answer)
    }

    fn send(&mut self, id: u32, image: Arc<RgbaImage>) {
        self.sent.insert(id, image);
        let used = |sent: &HashMap<u32, Arc<RgbaImage>>| sent.values().map(|i| i.as_raw().len()).sum::<usize>();
        while used(&self.sent) > MOST && self.sent.len() > 1 {
            let Some(&old) = self.sent.keys().filter(|&&k| k != id).min() else { break };
            self.sent.remove(&old);
        }
    }

    fn kitty_place<T>(&mut self, words: &HashMap<char, String>, image: &RgbaImage, term: &Term<T>) -> Option<Print> {
        let number = |key: char| words.get(&key).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let (x, y) = (number('x').min(image.width() - 1), number('y').min(image.height() - 1));
        let side = |wanted: u32, room: u32| if wanted == 0 { room } else { wanted.min(room) };
        let (w, h) = (side(number('w'), image.width() - x), side(number('h'), image.height() - y));
        let image = image::imageops::crop_imm(image, x, y, w, h).to_image();
        let natural = (w as f32 / self.unit.0, h as f32 / self.unit.1);
        let cells = |n: u32| (n > 0).then_some(n as f32);
        let after = if number('C') == 1 { After::Stay } else { After::Right };
        let place = Place { size: fit(natural, cells(number('c')), cells(number('r'))), after };
        self.show(image, Some(number('i')), place, term)
    }

    fn kitty_delete<T>(&mut self, what: &str, id: u32, term: &mut Term<T>) {
        let ours: Vec<u32> = match what {
            "a" | "A" => self.shown.iter().map(|s| s.1).collect(),
            "i" | "I" => self.shown.iter().filter(|s| s.0 == id).map(|s| s.1).collect(),
            // shortcut: not by place or layer, add those when a program that people use needs them.
            _ => return,
        };
        self.shown.retain(|s| !ours.contains(&s.1));
        match what {
            "I" => drop(self.sent.remove(&id)),
            "A" => self.sent.clear(),
            _ => {}
        }
        // Those that were scrolled away stay.
        for line in 0..term.screen_lines() as i32 {
            for column in 0..term.columns() {
                let cell = &mut term.grid_mut()[Line(line)][Column(column)];
                if part(cell).is_some_and(|part| ours.contains(&part.id)) {
                    cell.set_hyperlink(None);
                }
            }
        }
    }
}

/// How many cells a picture gets. With only one side given, the other one follows.
fn fit(natural: (f32, f32), wide: Option<f32>, tall: Option<f32>) -> (f32, f32) {
    match (wide, tall) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, natural.1 * w / natural.0),
        (None, Some(h)) => (natural.0 * h / natural.1, h),
        (None, None) => natural,
    }
}

fn smaller(image: &RgbaImage) -> RgbaImage {
    let part = LARGEST as f32 / image.width().max(image.height()) as f32;
    let side = |n: u32| ((n as f32 * part) as u32).max(1);
    image::imageops::thumbnail(image, side(image.width()), side(image.height()))
}

fn decode64(data: &[u8]) -> Option<Vec<u8>> {
    use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
    let config = GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
    let clean: Vec<u8> = data.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
    GeneralPurpose::new(&base64::alphabet::STANDARD, config).decode(clean).ok()
}

// shortcut: read while the terminal waits, about 0.1 s for a photo of 12 megapixels. Move it to a thread if that hurts.
fn open(data: &[u8]) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(LIMIT), Some(LIMIT));
    reader.limits(limits);
    let image = reader.decode().ok()?.into_rgba8();
    (image.width() > 0 && image.height() > 0).then_some(image)
}

fn kitty_image(words: &HashMap<char, String>, data: &[u8]) -> Result<RgbaImage, &'static str> {
    let word = |key: char| words.get(&key).map(String::as_str);
    // The others name a file, and what is printed may come from anywhere.
    if word('t').is_some_and(|t| t != "d") {
        return Err("EINVAL:ffs only takes pictures that are sent directly");
    }
    let mut data = decode64(data).ok_or("EINVAL:this is not base64")?;
    let side = |key: char| word(key).and_then(|v| v.parse::<u32>().ok()).filter(|n| (1..=LIMIT).contains(n));
    let channels = match word('f').unwrap_or("32") {
        "24" => 3,
        "32" => 4,
        "100" => 0,
        _ => return Err("EINVAL:ffs does not know this format"),
    };
    if word('o') == Some("z") {
        let mut whole = Vec::new();
        let most = 4 * 64 * 1024 * 1024;
        flate2::read::ZlibDecoder::new(&data[..])
            .take(most)
            .read_to_end(&mut whole)
            .map_err(|_| "EINVAL:broken data")?;
        data = whole;
    }
    if channels == 0 {
        return open(&data).ok_or("EBADPNG:this is not a picture");
    }
    let (Some(w), Some(h)) = (side('s'), side('v')) else { return Err("EINVAL:the size is missing or too large") };
    let need = w as usize * h as usize * channels;
    let data = data.get(..need).ok_or("ENODATA:the picture is cut off")?;
    let rgba = match channels {
        4 => data.to_vec(),
        _ => data.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, 255]).collect(),
    };
    RgbaImage::from_raw(w, h, rgba).ok_or("EINVAL:the size is wrong")
}

/// The colors a sixel picture has before it sets its own, in percent.
const SIXEL_COLORS: [[u8; 3]; 16] = [
    [0, 0, 0],
    [20, 20, 80],
    [80, 13, 13],
    [20, 80, 20],
    [80, 20, 80],
    [20, 80, 80],
    [80, 80, 20],
    [53, 53, 53],
    [26, 26, 26],
    [33, 33, 60],
    [60, 26, 26],
    [33, 60, 33],
    [60, 33, 60],
    [33, 60, 60],
    [60, 60, 33],
    [80, 80, 80],
];

/// Also returns where the last band of the picture starts, the cursor goes to that line.
fn sixel(body: &[u8]) -> Option<(RgbaImage, usize)> {
    let start = body.iter().position(|&b| b == b'q')?;
    let percent = |v: u32| (v.min(100) * 255 / 100) as u8;
    let mut colors: HashMap<u32, [u8; 4]> = HashMap::new();
    for (i, color) in SIXEL_COLORS.iter().enumerate() {
        let [r, g, b] = color.map(|v| percent(v as u32));
        colors.insert(i as u32, [r, g, b, 255]);
    }
    // How many times taller than wide a pixel is.
    let shape = std::str::from_utf8(&body[..start]).ok()?.split(';').next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut tall = match shape {
        2 => 5,
        3 | 4 => 3,
        7.. => 1,
        _ => 2,
    };
    let mut lines: Vec<Vec<[u8; 4]>> = Vec::new();
    let (mut x, mut y, mut wide, mut color) = (0usize, 0usize, 0usize, colors[&0]);
    let mut claimed = 0;
    let data = &body[start + 1..];
    let mut i = 0;
    // The numbers after a command, with semicolons between them.
    let numbers = |i: &mut usize| {
        let mut all = vec![0u32];
        while let Some(&b) = data.get(*i) {
            match b {
                b'0'..=b'9' => {
                    let last = all.last_mut().expect("never empty");
                    *last = last.saturating_mul(10).saturating_add((b - b'0') as u32);
                }
                b';' if all.len() < 8 => all.push(0),
                _ => break,
            }
            *i += 1;
        }
        all
    };
    let mut times = 1;
    while let Some(&b) = data.get(i) {
        i += 1;
        match b {
            b'"' => {
                let n = numbers(&mut i);
                let get = |k: usize| n.get(k).copied().unwrap_or(0);
                if get(0) > 0 && get(1) > 0 {
                    tall = get(0).div_ceil(get(1)).clamp(1, 10) as usize;
                }
                wide = wide.max(get(2).min(LIMIT) as usize);
                claimed = get(3).min(LIMIT) as usize;
            }
            b'#' => {
                let n = numbers(&mut i);
                if let [id, space, a, b, c, ..] = n[..] {
                    let [r, g, b] = if space == 1 { hls(a, b, c) } else { [percent(a), percent(b), percent(c)] };
                    if colors.len() < 4096 || colors.contains_key(&id) {
                        colors.insert(id, [r, g, b, 255]);
                    }
                }
                color = colors.get(&n[0]).copied().unwrap_or([255; 4]);
            }
            b'!' => {
                times = numbers(&mut i)[0].clamp(1, LIMIT) as usize;
                continue;
            }
            b'$' => x = 0,
            b'-' => (x, y) = (0, (y + 6 * tall).min(LIMIT as usize)),
            0x3f..=0x7e => {
                let end = (x + times).min(LIMIT as usize);
                let bits = b - 0x3f;
                for bit in (0..6).filter(|bit| bits & (1 << bit) != 0) {
                    for line in y + bit * tall..y + (bit + 1) * tall {
                        if line >= lines.len() {
                            lines.resize(line + 1, Vec::new());
                        }
                        if lines[line].len() < end {
                            lines[line].resize(end, [0; 4]);
                        }
                        lines[line][x..end].fill(color);
                    }
                }
                x = end;
                wide = wide.max(end);
            }
            _ => {}
        }
        times = 1;
    }
    let high = lines.len().max(claimed.min(y + 6 * tall));
    if wide == 0 || high == 0 || wide * high > 64 * 1024 * 1024 {
        return None;
    }
    let mut image = RgbaImage::new(wide as u32, high as u32);
    for (line, row) in lines.iter().zip(image.as_flat_samples_mut().samples.chunks_exact_mut(wide * 4)) {
        row[..line.len() * 4].copy_from_slice(line.as_flattened());
    }
    Some((image, y))
}

/// Hue, lightness and saturation the way DEC counts them: blue is at 0.
fn hls(hue: u32, light: u32, saturation: u32) -> [u8; 3] {
    let (l, s) = (light.min(100) as f32 / 100.0, saturation.min(100) as f32 / 100.0);
    let hue = (hue % 360 + 240) as f32;
    let a = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + hue / 30.0) % 12.0;
        ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    use super::*;
    use crate::session::GridSize;

    fn terminal() -> (Term<VoidListener>, Pictures) {
        let term = Term::new(Config::default(), &GridSize { cols: 20, lines: 8 }, VoidListener);
        (term, Pictures { unit: (10.0, 20.0), ..Pictures::default() })
    }

    fn print(term: &mut Term<VoidListener>, text: &str) {
        Processor::<StdSyncHandler>::new().advance(term, text.as_bytes());
    }

    fn take(term: &mut Term<VoidListener>, pictures: &mut Pictures, body: &str) -> Option<String> {
        let (shown, answer) = pictures.take(body.as_bytes(), term);
        if let Some(shown) = shown {
            assert!(!shown.plain.contains("ffs:") && shown.plain.contains(' '));
            print(term, &shown.ours);
        }
        answer
    }

    /// The parts on the screen: line, column, row of the picture.
    fn parts(term: &Term<VoidListener>) -> Vec<(i32, usize, usize)> {
        let cells = (0..8).flat_map(|l| (0..20).map(move |c| (l, c)));
        cells.filter_map(|(l, c)| Some((l, c, part(&term.grid()[Line(l)][Column(c)])?.row))).collect()
    }

    fn at(term: &Term<VoidListener>) -> (i32, usize) {
        let point = term.grid().cursor.point;
        (point.line.0, point.column.0)
    }

    #[test]
    fn sixel_pictures_are_read() {
        let (image, line) = sixel(b"0;1;0q\"1;1;4;12#1;2;100;0;0#2;1;0;50;100#1!3~-#2@$#1?@").unwrap();
        assert_eq!((image.dimensions(), line), ((4, 12), 6));
        assert_eq!(image.get_pixel(2, 5).0, [255, 0, 0, 255]);
        assert_eq!(image.get_pixel(3, 0).0, [0; 4], "what is not drawn is see-through");
        assert_eq!((image.get_pixel(0, 6).0, image.get_pixel(1, 6).0), ([0, 0, 255, 255], [255, 0, 0, 255]));
        // Without a shape its pixels are twice as tall as wide.
        assert_eq!(sixel(b"q#1~").unwrap().0.dimensions(), (1, 12));
        for broken in ["", "q", "0;1", "q!99999999999~", "q\"1;1;99999999;99999999", "q-----", "q#"] {
            assert!(sixel(broken.as_bytes()).is_none_or(|(i, _)| i.width() <= LIMIT), "{broken}");
        }
    }

    /// Windows counts the lines on its own. These are what its console said for the same pictures.
    #[test]
    fn the_cursor_is_where_the_console_of_windows_has_it() {
        for (bands, down) in [(10, 2), (7, 1), (4, 0), (1, 0)] {
            let (mut term, mut pictures) = terminal();
            print(&mut term, "ab");
            let bands = vec!["#1!30~"; bands].join("-");
            take(&mut term, &mut pictures, &format!("P0;1;0q\"1;1;30;60#1;2;100;0;0{bands}"));
            assert_eq!(at(&term), (down, 2), "{bands}");
            assert_eq!(parts(&term)[0], (0, 2, 0));
        }
    }

    #[test]
    fn pictures_scroll_and_are_written_over_like_text() {
        let (mut term, mut pictures) = terminal();
        // One pixel, 3 cells wide and 2 tall.
        let sent = "_Ga=T,f=24,s=1,v=1,c=3,r=2,i=7;AAAA";
        assert_eq!(take(&mut term, &mut pictures, sent).as_deref(), Some("\x1b_Gi=7;OK\x1b\\"));
        assert_eq!(at(&term), (1, 3));
        assert_eq!(parts(&term), [(0, 0, 0), (0, 1, 0), (0, 2, 0), (1, 0, 1), (1, 1, 1), (1, 2, 1)]);
        print(&mut term, "\x1b[1;1Hxy");
        assert_eq!(parts(&term), [(0, 2, 0), (1, 0, 1), (1, 1, 1), (1, 2, 1)]);
        print(&mut term, &format!("\x1b[8;1H{}", "\n"));
        assert_eq!(parts(&term), [(0, 0, 1), (0, 1, 1), (0, 2, 1)]);
        take(&mut term, &mut pictures, "_Ga=d,d=i,i=7;");
        assert!(parts(&term).is_empty());
        // At the bottom it makes room, and without moving the cursor it takes only what is there.
        print(&mut term, "\x1b[2J\x1b[8;1H");
        take(&mut term, &mut pictures, "_Ga=p,c=2,r=3,i=7,q=1;");
        assert_eq!((at(&term), parts(&term)[0]), ((7, 2), (5, 0, 0)));
        print(&mut term, "\x1b[2J\x1b[7;5H");
        take(&mut term, &mut pictures, "_Ga=p,c=2,r=4,C=1,i=7;");
        assert_eq!((at(&term), parts(&term).len()), ((6, 4), 4));
    }

    #[test]
    fn kitty_pictures_come_in_pieces_and_with_errors() {
        let (mut term, mut pictures) = terminal();
        assert_eq!(take(&mut term, &mut pictures, "_Ga=T,f=32,s=1,v=2,i=3,m=1;AAAA"), None);
        assert_eq!(take(&mut term, &mut pictures, "_Gm=0;AAAAAAA=").as_deref(), Some("\x1b_Gi=3;OK\x1b\\"));
        assert_eq!(parts(&term), [(0, 0, 0)]);
        for (body, error) in [
            ("_Ga=q,i=1,s=9,v=9,f=24;AAAA", "ENODATA"),
            ("_Ga=T,i=1,t=f,f=100;L2V0Yy9wYXNzd2Q=", "EINVAL"),
            ("_Ga=p,i=9;", "ENOENT"),
            ("_Ga=T,i=1,s=99999999,v=99999999,f=32;AAAA", "EINVAL"),
        ] {
            assert!(take(&mut term, &mut pictures, body).unwrap().contains(error), "{body}");
        }
        assert_eq!(take(&mut term, &mut pictures, "_Ga=p,i=9,q=2;"), None);
    }

    #[test]
    fn iterm_pictures_get_the_size_they_ask_for() {
        let (mut term, mut pictures) = terminal();
        let mut png = Vec::new();
        RgbaImage::new(40, 40).write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let data = base64::engine::general_purpose::STANDARD.encode(png);
        for (words, size) in [
            ("inline=1", (4, 2)),
            ("inline=1;width=8", (8, 4)),
            ("name=eA==;inline=1;height=20px", (2, 1)),
            ("inline=1;width=100%", (20, 10)),
        ] {
            let print = pictures.take(format!("]1337;File={words}:{data}").as_bytes(), &mut term).0.unwrap();
            assert!(print.ours.contains(&format!("/{}/{}\x1b", size.0, size.1)), "{words}: {:?}", print.ours);
        }
        assert_eq!(pictures.take(format!("]1337;File=name=eA==:{data}").as_bytes(), &mut term).0, None);
    }

    #[test]
    fn old_pictures_make_room() {
        let mut pictures = Pictures::default();
        for _ in 0..12 {
            pictures.keep(RgbaImage::new(2000, 2000));
        }
        assert!(pictures.used <= MOST && pictures.get(1).is_none() && pictures.get(12).is_some());
    }
}
