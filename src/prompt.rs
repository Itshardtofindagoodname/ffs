//! What stands before a command. ffs reads the themes of Oh My Posh by itself, so nothing has to be installed for them.
//! Segments that need other programs, like the version of node, are left out.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, PoisonError, RwLock};
use std::time::Duration;

use serde_json::{Value, json};

use crate::config::Config;
use crate::theme::Rgb;

/// What is no theme: the sign of ffs or of the shell, nothing at all, or the folder.
pub const PLAIN: [&str; 3] = ["arrow", "nothing", "folder"];
const LARGEST: usize = 1024 * 1024;
/// How deep templates and markup may be nested.
const DEEPEST: usize = 40;

macro_rules! ours {
    ($($name:literal),*) => { [$(($name, include_str!(concat!("../assets/prompts/", $name, ".json")))),*] };
}

/// From https://github.com/JanDeDobbeleer/oh-my-posh, see assets/prompts/OhMyPosh-LICENSE.txt.
static OURS: [(&str, &str); 14] = ours!(
    "agnoster",
    "atomic",
    "catppuccin-mocha",
    "dracula",
    "gruvbox",
    "half-life",
    "night-owl",
    "paradox",
    "powerlevel10k-rainbow",
    "pure",
    "robbyrussell",
    "spaceship",
    "star",
    "tokyonight-storm"
);

type Named = (String, Arc<Theme>);

static THEMES: LazyLock<RwLock<Vec<Named>>> = LazyLock::new(|| RwLock::new(read_all()));

fn read_all() -> Vec<Named> {
    let ours = OURS.iter().map(|(name, text)| (name.to_string(), Theme::parse(text).expect("a theme of ffs")));
    let mut theirs = Vec::new();
    for file in folder().and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten().flatten() {
        let path = file.path();
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if path.extension().is_none_or(|e| e != "json") || is_ours(&name) {
            continue;
        }
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|text| Theme::parse(&text)) {
            Ok(theme) => theirs.push((name, theme)),
            Err(e) => log!("the prompt theme {} is broken: {e}", path.display()),
        }
    }
    theirs.sort_by(|a, b| a.0.cmp(&b.0));
    ours.chain(theirs).map(|(name, theme)| (name, Arc::new(theme))).collect()
}

fn folder() -> Option<PathBuf> {
    Some(Config::path()?.parent()?.join("prompts"))
}

pub fn is_ours(name: &str) -> bool {
    PLAIN.contains(&name) || OURS.iter().any(|o| o.0 == name)
}

/// All that can be chosen: the plain ones, those in ffs, then those of the user.
pub fn names() -> Vec<String> {
    let themes = THEMES.read().unwrap_or_else(PoisonError::into_inner);
    PLAIN.iter().map(|n| n.to_string()).chain(themes.iter().map(|t| t.0.clone())).collect()
}

fn find(name: &str) -> Option<Arc<Theme>> {
    let themes = THEMES.read().unwrap_or_else(PoisonError::into_inner);
    themes.iter().find(|t| t.0 == name).map(|t| t.1.clone())
}

pub fn reload() {
    *THEMES.write().unwrap_or_else(PoisonError::into_inner) = read_all();
}

/// `catppuccin_mocha.omp.json` becomes `catppuccin-mocha`.
pub fn name_of(from: &str) -> String {
    let file = from.rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
    let name = file.trim_end_matches(".json").trim_end_matches(".omp");
    let name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    name.split('-').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-")
}

/// Saves a theme of Oh My Posh, from a file or an address. Returns the name it can be chosen by.
pub fn add(from: &str, name: Option<&str>) -> Result<String, String> {
    let name = name_of(name.unwrap_or(from));
    crate::packs::check_name(&name)?;
    if is_ours(&name) {
        return Err(format!("ffs has a prompt named {name} already. Give this one another name."));
    }
    let bytes = if from.starts_with("https://") {
        // The page of a file at GitHub shows it, but is not it.
        let raw = from.strip_prefix("https://github.com/").and_then(|rest| rest.split_once("/blob/"));
        crate::packs::download(
            &raw.map_or(from.into(), |(repo, file)| format!("https://raw.githubusercontent.com/{repo}/{file}")),
        )?
    } else {
        std::fs::read(from).map_err(|e| format!("{from}: {e}"))?
    };
    let text = String::from_utf8(bytes).map_err(|_| "This file is not text.")?;
    Theme::parse(&text).map_err(|e| format!("This is no theme of Oh My Posh that ffs can read: {e}"))?;
    let dir = folder().ok_or("There is no folder for settings.")?;
    let save = || {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(format!("{name}.json")), &text)
    };
    save().map_err(|e| format!("Could not save the theme: {e}"))?;
    reload();
    Ok(name)
}

pub fn remove(name: &str) -> Result<String, String> {
    if is_ours(name) {
        return Err(format!("{name} belongs to ffs."));
    }
    if Config::load().is_ok_and(|config| config.prompt == name) {
        return Err(format!("You are using {name}. Choose another one first."));
    }
    crate::packs::check_name(name)?;
    let file = folder().ok_or("There is no folder for settings.")?.join(format!("{name}.json"));
    std::fs::remove_file(file).map_err(|e| format!("Could not remove {name}: {e}"))?;
    reload();
    Ok(format!("Removed {name}."))
}

/// Tells the shell scripts whether ffs writes their prompt, and which one.
pub fn tell_shells(config: &Config) {
    let Some(file) = told() else { return };
    let wanted = !config.boxed() && has_own(&config.prompt);
    let done = match (wanted, std::fs::read_to_string(&file)) {
        (true, now) if now.as_deref().ok() != Some(&config.prompt) => {
            let _ = file.parent().map(std::fs::create_dir_all);
            std::fs::write(&file, &config.prompt)
        }
        (false, Ok(_)) => std::fs::remove_file(&file),
        _ => Ok(()),
    };
    if let Err(e) = done {
        log!("the shells do not know about the prompt: {e}");
    }
}

pub fn told() -> Option<PathBuf> {
    Some(Config::data_dir()?.join("prompt"))
}

/// What a prompt can tell.
pub struct Here {
    pub folder: PathBuf,
    pub branch: Option<String>,
    pub shell: String,
    pub code: i32,
    pub took: Duration,
}

static HOME: LazyLock<Option<PathBuf>> = LazyLock::new(dirs::home_dir);

impl Here {
    /// For the settings, so that every part of a theme has something to show.
    pub fn sample() -> Self {
        let folder = HOME.clone().unwrap_or_default().join("code").join("ffs");
        Self { folder, branch: Some("main".into()), shell: "bash".into(), code: 0, took: Duration::from_millis(1200) }
    }

    /// The names of the folders, and whether they start at home.
    fn parts(&self) -> (bool, Vec<String>) {
        let inside = HOME.as_ref().and_then(|home| self.folder.strip_prefix(home).ok());
        let text = inside.unwrap_or(&self.folder).to_string_lossy().replace('\\', "/");
        (inside.is_some(), text.split('/').filter(|p| !p.is_empty()).map(Into::into).collect())
    }

    fn path(&self) -> String {
        let (home, parts) = self.parts();
        let separator = std::path::MAIN_SEPARATOR_STR;
        let start = if home { "~" } else { "" };
        let rooted = home || !cfg!(windows);
        let mut path = start.to_owned();
        for (i, part) in parts.iter().enumerate() {
            if i > 0 || rooted {
                path += separator;
            }
            path += part;
        }
        if path.is_empty() || path.ends_with(':') { path + separator } else { path }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ink {
    Rgb(Rgb),
    /// From the colors of the terminal.
    Indexed(u8),
    /// What is behind the text.
    Behind,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Piece {
    pub text: String,
    /// None is the usual color.
    pub fg: Option<Ink>,
    pub bg: Option<Ink>,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Line {
    pub left: Vec<Piece>,
    pub right: Vec<Piece>,
    /// Repeated between the two.
    pub filler: Vec<Piece>,
}

/// How many cells it takes.
pub fn width(pieces: &[Piece]) -> usize {
    pieces.iter().flat_map(|p| p.text.chars()).map(|c| crate::gpu::wide(c) as usize).sum()
}

/// Whether something else than the sign of ffs or of the shell is there.
pub fn has_own(name: &str) -> bool {
    matches!(name, "nothing" | "folder") || find(name).is_some()
}

/// Shortens the longest parts until all of them fit.
pub fn fit(pieces: &mut [Piece], room: usize) {
    while width(pieces) > room {
        let long = pieces.iter_mut().max_by_key(|p| p.text.chars().count()).expect("nothing has no width");
        let text: String = long.text.chars().skip_while(|c| *c == '…').skip(2).collect();
        if text.is_empty() {
            long.text.clear();
        } else {
            long.text = format!("…{text}");
        }
    }
}

/// How many lines there are above the one that is typed in.
pub fn above(name: &str) -> usize {
    find(name).map_or(0, |theme| theme.lines() - 1)
}

/// The lines of the prompt, the command goes after the last one. None is for the sign of ffs or of the shell.
pub fn show(name: &str, here: &Here) -> Option<Vec<Line>> {
    if let Some(theme) = find(name) {
        return Some(theme.show(here));
    }
    let left = match name {
        "nothing" => Vec::new(),
        "folder" => vec![Piece { text: here.path() + " ", fg: Some(Ink::Indexed(4)), bold: true, ..Piece::default() }],
        _ => return None,
    };
    Some(vec![Line { left, ..Line::default() }])
}

/// For `ffs --prompt`, which the shells ask when they have no input box: the text with its colors, in the way this shell
/// can count its letters.
pub fn command(args: &[&str]) -> Option<String> {
    let [shell, code, took, columns] = args else { return None };
    let name = std::fs::read_to_string(told()?).ok()?;
    let folder = std::env::var_os("PWD").map(PathBuf::from).filter(|p| p.is_dir());
    let folder = folder.filter(|_| cfg!(unix)).or(std::env::current_dir().ok())?;
    let here = Here {
        branch: crate::shell::branch(&folder),
        folder,
        shell: shell.to_string(),
        code: code.parse().unwrap_or(0),
        took: Duration::from_millis(took.parse().unwrap_or(0)),
    };
    let lines = show(&name, &here)?;
    Some(print(&lines, shell, columns.parse().unwrap_or(0)))
}

fn print(lines: &[Line], shell: &str, columns: usize) -> String {
    // Around what takes no space.
    let (open, close) = match shell {
        "bash" => ("\x01", "\x02"),
        "zsh" => ("%{", "%}"),
        _ => ("", ""),
    };
    let code = |ink: Ink, back: bool| match ink {
        Ink::Rgb([r, g, b]) => format!("{}8;2;{r};{g};{b}", if back { 4 } else { 3 }),
        Ink::Indexed(i) => format!("{}8;5;{i}", if back { 4 } else { 3 }),
        Ink::Behind => String::new(),
    };
    let paint = |pieces: &[Piece]| -> String {
        let mut text = String::new();
        for piece in pieces {
            let mut codes = vec!["0".to_owned()];
            match (piece.fg, piece.bg) {
                // A hole in a color: the color is the text, and both are swapped.
                (Some(Ink::Behind), Some(bg)) => codes.extend(["7".into(), code(bg, false)]),
                (fg, bg) => {
                    codes.extend(fg.map(|fg| code(fg, false)));
                    codes.extend(bg.map(|bg| code(bg, true)));
                }
            }
            codes.extend(piece.bold.then(|| "1".into()));
            codes.extend(piece.italic.then(|| "3".into()));
            codes.retain(|c| !c.is_empty());
            let shown = if shell == "zsh" { piece.text.replace('%', "%%") } else { piece.text.clone() };
            text += &format!("{open}\x1b[{}m{close}{shown}", codes.join(";"));
        }
        text + open + "\x1b[0m" + close
    };
    let last = lines.len().saturating_sub(1);
    let mut all = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let mut text = paint(&line.left);
        let (left, right) = (width(&line.left), width(&line.right));
        // The one that is typed in keeps its space.
        if i < last && right > 0 && left + right < columns {
            let gap = columns - left - right - 1;
            let unit = width(&line.filler);
            let times = gap.checked_div(unit).unwrap_or(0);
            text += &paint(&line.filler).repeat(times);
            text += &" ".repeat(gap - times * unit);
            text += &paint(&line.right);
        }
        all.push(text);
    }
    // Without any letter the shell script has nothing to mark.
    if width(&lines[last].left) == 0 {
        all[last].push(' ');
    }
    all.join("\n")
}

/// A theme of Oh My Posh.
struct Theme {
    blocks: Vec<Part>,
    final_space: bool,
    palette: HashMap<String, String>,
    vars: Value,
}

struct Part {
    newline: bool,
    right: bool,
    filler: Template,
    segments: Vec<Segment>,
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Plain,
    Powerline,
    Diamond,
}

struct Segment {
    kind: String,
    style: Style,
    symbol: String,
    /// The symbol points to the left.
    inverted: bool,
    leading: String,
    trailing: String,
    fg: String,
    bg: String,
    fg_templates: Vec<Template>,
    bg_templates: Vec<Template>,
    template: Template,
    options: Value,
}

/// What stands on this side of a segment.
struct Neighbor {
    bg: Option<Ink>,
    /// With what its color ends, if that is up to whoever comes next.
    symbol: Option<String>,
}

impl Theme {
    fn parse(text: &str) -> Result<Self, String> {
        if text.len() > LARGEST {
            return Err("it is larger than 1 MB".into());
        }
        let all: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        let blocks = all["blocks"].as_array().ok_or("it has no blocks")?;
        let mut palette = strings(&all["palette"]);
        // One of several, for light and dark. The first is as good as any.
        if let Some(list) = all["palettes"]["list"].as_object() {
            let first = list.get("dark").or(list.values().next());
            palette.extend(strings(first.unwrap_or(&Value::Null)));
        }
        let blocks: Vec<Part> = blocks
            .iter()
            .map(|block| {
                let extra = block["type"] == "rprompt";
                Part {
                    newline: block["newline"] == true && !extra,
                    right: extra || block["alignment"] == "right",
                    filler: Template::new(text_of(&block["filler"])),
                    segments: block["segments"].as_array().into_iter().flatten().filter_map(Segment::new).collect(),
                }
            })
            .collect();
        if blocks.iter().all(|b| b.segments.is_empty()) {
            return Err("it has no segment that ffs knows".into());
        }
        Ok(Self { blocks, final_space: all["final_space"] == true, palette, vars: all["var"].clone() })
    }

    fn lines(&self) -> usize {
        1 + self.blocks.iter().skip(1).filter(|b| b.newline).count()
    }

    fn show(&self, here: &Here) -> Vec<Line> {
        let mut lines = vec![Line::default()];
        for (i, block) in self.blocks.iter().enumerate() {
            if block.newline && i > 0 {
                lines.push(Line::default());
            }
            let pieces = self.block(block, here);
            let line = lines.last_mut().expect("there is one");
            if block.right {
                let scope = json!({});
                line.filler = self.markup(&block.filler.fill(&scope), (None, None), (None, None));
                line.right.extend(pieces);
            } else {
                line.left.extend(pieces);
            }
        }
        let last = lines.last_mut().expect("there is one");
        let open = last.left.last().is_some_and(|p| !p.text.ends_with(' ') || p.bg.is_some());
        if !last.left.is_empty() && (self.final_space || open) && open {
            last.left.push(Piece { text: " ".into(), ..Piece::default() });
        }
        lines
    }

    fn block(&self, block: &Part, here: &Here) -> Vec<Piece> {
        let mut pieces = Vec::new();
        let mut before: Option<Neighbor> = None;
        for segment in &block.segments {
            let Some(scope) = segment.scope(here, &self.vars) else { continue };
            let text = segment.template.fill(&scope);
            if text.trim().is_empty() {
                continue;
            }
            let last = before.as_ref().and_then(|b| b.bg);
            let color = |templates: &[Template], usual: &str| {
                let chosen = templates.iter().map(|t| t.fill(&scope)).find(|c| !c.trim().is_empty());
                self.color(chosen.as_deref().unwrap_or(usual).trim(), (None, None), (None, last)).unwrap_or(None)
            };
            let bg = color(&segment.bg_templates, &segment.bg).filter(|bg| *bg != Ink::Behind);
            let fg = color(&segment.fg_templates, &segment.fg);
            match (segment.style, before.take()) {
                (Style::Powerline, Some(_)) if !segment.inverted => {
                    pieces.push(edge(&segment.symbol, last.or(Some(Ink::Behind)), bg));
                }
                (Style::Powerline, _) if segment.inverted => pieces.push(edge(&segment.symbol, bg, last)),
                (style, Some(Neighbor { symbol: Some(symbol), .. })) => {
                    pieces.push(edge(&symbol, last, bg.filter(|_| style == Style::Plain)));
                }
                _ => {}
            }
            let own = (fg, bg);
            if segment.style == Style::Diamond {
                pieces.extend(self.markup(&segment.leading, (bg, None), (own.1, last)));
            }
            pieces.extend(self.markup(&text, own, (own.1, last)));
            if segment.style == Style::Diamond {
                pieces.extend(self.markup(&segment.trailing, (bg, None), (own.1, last)));
            }
            let ends = segment.style == Style::Powerline && !segment.inverted;
            before = Some(Neighbor { bg, symbol: ends.then(|| segment.symbol.clone()) });
        }
        if let Some(Neighbor { bg: Some(bg), symbol: Some(symbol) }) = before {
            pieces.push(edge(&symbol, Some(bg), None));
        }
        pieces.retain(|p| !p.text.is_empty());
        pieces
    }

    /// The outer None is no color at all, the inner one the usual color. `around` has the background of the segment and
    /// of the one before it.
    fn color(
        &self,
        name: &str,
        own: (Option<Ink>, Option<Ink>),
        around: (Option<Ink>, Option<Ink>),
    ) -> Option<Option<Ink>> {
        const NAMES: [&str; 16] = [
            "black",
            "red",
            "green",
            "yellow",
            "blue",
            "magenta",
            "cyan",
            "white",
            "darkGray",
            "lightRed",
            "lightGreen",
            "lightYellow",
            "lightBlue",
            "lightMagenta",
            "lightCyan",
            "lightWhite",
        ];
        let mut name = name;
        // A color of the palette can be another one of them.
        for _ in 0..4 {
            match name.strip_prefix("p:") {
                Some(key) => name = self.palette.get(key)?,
                None => break,
            }
        }
        if let Some(hex) = name.strip_prefix('#') {
            let wide: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.into() };
            let n = u32::from_str_radix(wide.get(..6)?, 16).ok()?;
            return Some(Some(Ink::Rgb([(n >> 16) as u8, (n >> 8) as u8, n as u8])));
        }
        if let Some(i) = NAMES.iter().position(|n| *n == name) {
            return Some(Some(Ink::Indexed(i as u8)));
        }
        Some(match name {
            "" => return Some(None),
            "transparent" => Some(Ink::Behind),
            "background" => around.0,
            "parentBackground" => around.1.or(Some(Ink::Behind)),
            "foreground" => own.0,
            "parentForeground" | "default" => None,
            "accent" => Some(Ink::Indexed(4)),
            _ => Some(Ink::Indexed(name.parse().ok()?)),
        })
    }

    /// Text with colors in it, like `<#ff0000,blue>text</>`.
    fn markup(&self, text: &str, own: (Option<Ink>, Option<Ink>), around: (Option<Ink>, Option<Ink>)) -> Vec<Piece> {
        let new = |colors: (Option<Ink>, Option<Ink>), bold, italic| Piece {
            fg: colors.0,
            bg: colors.1.filter(|bg| *bg != Ink::Behind),
            bold,
            italic,
            text: String::new(),
        };
        let (mut pieces, mut colors) = (Vec::new(), vec![own]);
        let (mut bold, mut italic) = (false, false);
        let mut piece = new(own, false, false);
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            let tag = rest.strip_prefix('<').and_then(|r| r.split_once('>')).map(|(tag, _)| tag);
            let known = match tag {
                Some("/") => {
                    if colors.len() > 1 {
                        colors.pop();
                    }
                    true
                }
                Some("b" | "/b") => {
                    bold = tag == Some("b");
                    true
                }
                Some("i" | "/i") => {
                    italic = tag == Some("i");
                    true
                }
                // Without a picture of their own here.
                Some("u" | "/u" | "o" | "/o" | "s" | "/s" | "d" | "/d" | "f" | "/f" | "r" | "/r") => true,
                Some(tag) if !tag.is_empty() && colors.len() < DEEPEST => {
                    let now = *colors.last().expect("never empty");
                    let (fg, bg) = tag.split_once(',').unwrap_or((tag, ""));
                    let read = |name: &str, usual| match name.trim() {
                        "" => Some(usual),
                        name => self.color(name, own, around),
                    };
                    match (read(fg, now.0), read(bg, now.1)) {
                        (Some(fg), Some(bg)) => {
                            colors.push((fg, bg));
                            true
                        }
                        _ => false,
                    }
                }
                _ => false,
            };
            if known {
                pieces.push(std::mem::replace(&mut piece, new(*colors.last().expect("never empty"), bold, italic)));
                rest = &rest[tag.map_or(0, str::len) + 2..];
                continue;
            }
            // Names of folders and branches can have anything in them, and themes have signs without a width.
            if !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{fe00}'..='\u{fe0f}') {
                piece.text.push(c);
            }
            rest = &rest[c.len_utf8()..];
        }
        pieces.push(piece);
        pieces.retain(|p| !p.text.is_empty());
        pieces
    }
}

fn edge(symbol: &str, fg: Option<Ink>, bg: Option<Ink>) -> Piece {
    // A hole in nothing cannot be seen.
    let text = if fg == Some(Ink::Behind) && bg.is_none() { "" } else { symbol };
    Piece { text: text.chars().filter(|c| !c.is_control()).collect(), fg, bg, ..Piece::default() }
}

fn text_of(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn strings(value: &Value) -> HashMap<String, String> {
    let all = value.as_object().into_iter().flatten();
    all.filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned()))).collect()
}

impl Segment {
    /// None if it needs something that ffs does not know.
    fn new(from: &Value) -> Option<Self> {
        let kind = if from["type"] == "exit" { "status" } else { text_of(&from["type"]) };
        let usual = match kind {
            "path" => " {{ .Path }} ",
            "git" => " {{ .HEAD }} ",
            "session" => " {{ .UserName }}@{{ .HostName }} ",
            "status" => " {{ .String }} ",
            "root" => " \u{f0e7} ",
            "time" => " {{ .CurrentDate | date .Format }} ",
            "executiontime" => " {{ .FormattedMs }} ",
            "shell" => " {{ .Name }} ",
            "os" => " {{ .Icon }} ",
            "text" => "",
            _ => return None,
        };
        let templates = |list: &Value| {
            let list = list.as_array().into_iter().flatten().filter_map(Value::as_str);
            list.map(Template::new).collect()
        };
        let text = |name: &str| text_of(&from[name]).to_owned();
        // It had another name until version 4.
        let options = ["options", "properties"].into_iter().map(|name| &from[name]).find(|o| o.is_object());
        Some(Self {
            kind: kind.into(),
            style: match text_of(&from["style"]) {
                "powerline" => Style::Powerline,
                "diamond" => Style::Diamond,
                _ => Style::Plain,
            },
            symbol: text("powerline_symbol"),
            inverted: from["invert_powerline"] == true,
            leading: text("leading_diamond"),
            trailing: text("trailing_diamond"),
            fg: text("foreground"),
            bg: text("background"),
            fg_templates: templates(&from["foreground_templates"]),
            bg_templates: templates(&from["background_templates"]),
            template: Template::new(from["template"].as_str().unwrap_or(usual)),
            options: options.cloned().unwrap_or_default(),
        })
    }

    fn option(&self, name: &str) -> Option<&str> {
        self.options[name].as_str()
    }

    /// What its template can use. None if there is nothing to show.
    fn scope(&self, here: &Here, vars: &Value) -> Option<Value> {
        let always = self.options["always_enabled"] == true;
        let ms = here.took.as_millis() as u64;
        let own = match self.kind.as_str() {
            "path" => json!({ "Path": self.path(here), "Location": here.path() }),
            "git" => {
                let branch = here.branch.as_deref()?;
                let icon = self.option("branch_icon").unwrap_or("\u{e0a0} ");
                json!({ "HEAD": format!("{icon}{branch}"), "Ref": branch })
            }
            "status" if here.code == 0 && !always => return None,
            "status" => {
                let code = here.code.to_string();
                json!({ "String": code, "Error": if here.code == 0 { "" } else { &code } })
            }
            "root" if !is_root() => return None,
            "executiontime" if ms < self.options["threshold"].as_u64().unwrap_or(500) && !always => return None,
            "executiontime" => json!({ "Ms": ms, "FormattedMs": crate::blocks::time(here.took) }),
            "time" => {
                json!({ "CurrentDate": "now", "Format": self.option("time_format").unwrap_or("15:04:05") })
            }
            "shell" => json!({ "Name": here.shell }),
            "os" => {
                let (name, icon) = match std::env::consts::OS {
                    "windows" => ("windows", "\u{e62a}"),
                    "macos" => ("macos", "\u{f179}"),
                    _ => ("linux", "\u{f17c}"),
                };
                json!({ "Icon": self.option(name).unwrap_or(icon) })
            }
            _ => json!({}),
        };
        let mut all = json!({
            "Code": here.code,
            "Root": is_root(),
            "Shell": here.shell,
            "UserName": *USER,
            "HostName": *HOST,
            "PWD": here.path(),
            "Folder": here.folder.file_name().map(|n| n.to_string_lossy()),
            "OS": std::env::consts::OS,
            "Var": vars,
        });
        if let (Some(all), Value::Object(own)) = (all.as_object_mut(), own) {
            all.extend(own);
        }
        Some(all)
    }

    fn path(&self, here: &Here) -> String {
        let separator = self.option("folder_separator_icon").unwrap_or(std::path::MAIN_SEPARATOR_STR);
        let icon = self.option("folder_icon").unwrap_or("..");
        let (home, mut parts) = here.parts();
        if home {
            parts.insert(0, self.option("home_icon").unwrap_or("~").into());
        }
        let last = parts.len().saturating_sub(1);
        let short = |part: &String, long: usize| part.chars().take(long + part.starts_with('.') as usize).collect();
        match self.option("style").unwrap_or("agnoster") {
            "folder" => return parts.pop().unwrap_or(std::path::MAIN_SEPARATOR_STR.into()),
            "agnoster" => parts.iter_mut().take(last).skip(1).for_each(|part| *part = icon.into()),
            "agnoster_short" => {
                let kept = self.options["max_depth"].as_u64().unwrap_or(1).max(1) as usize;
                if parts.len() > kept + 1 {
                    parts.drain(1..parts.len() - kept);
                    parts.insert(1, icon.into());
                }
            }
            "letter" | "unique" | "powerlevel" | "fish" => {
                parts.iter_mut().take(last).skip(home as usize).for_each(|part| *part = short(part, 1));
            }
            "mixed" => {
                let long = |part: &&mut String| part.chars().count() > 4;
                parts.iter_mut().take(last).skip(1).filter(long).for_each(|part| *part = icon.into());
            }
            _ => {}
        }
        let root = if home || cfg!(windows) { "" } else { "/" };
        root.to_owned() + &parts.join(separator)
    }
}

static USER: LazyLock<String> =
    LazyLock::new(|| std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default());

#[cfg(windows)]
static HOST: LazyLock<String> = LazyLock::new(|| std::env::var("COMPUTERNAME").unwrap_or_default());

#[cfg(unix)]
static HOST: LazyLock<String> = LazyLock::new(|| {
    let mut name = [0_u8; 256];
    // SAFETY: the buffer is as long as it says, and the last byte stays 0.
    unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len() - 1) };
    let name = String::from_utf8_lossy(&name).into_owned();
    name.split(['\0', '.']).next().unwrap_or_default().to_owned()
});

#[cfg(windows)]
fn is_root() -> bool {
    false
}

#[cfg(unix)]
fn is_root() -> bool {
    // SAFETY: it only returns a number.
    unsafe { libc::geteuid() == 0 }
}

/// Year, month, day, weekday from Sunday, hour, minute, second.
type Moment = [i32; 7];

#[cfg(windows)]
fn now() -> Moment {
    // SAFETY: all zeros is a valid value, and the call fills it.
    let time = unsafe {
        let mut time = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut time);
        time
    };
    [time.wYear, time.wMonth, time.wDay, time.wDayOfWeek, time.wHour, time.wMinute, time.wSecond].map(i32::from)
}

#[cfg(unix)]
fn now() -> Moment {
    // SAFETY: all zeros is a valid value, and the calls only write to what is passed to them.
    let t = unsafe {
        let (seconds, mut time) = (libc::time(std::ptr::null_mut()), std::mem::zeroed());
        libc::localtime_r(&seconds, &mut time);
        time
    };
    [t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_wday, t.tm_hour, t.tm_min, t.tm_sec]
}

/// Go describes a format with how it writes the 2nd of January 2006, 15:04:05.
fn date(format: &str, [year, month, day, weekday, hour, minute, second]: Moment) -> String {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    #[rustfmt::skip]
    const MONTHS: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
        "December",
    ];
    let (name, moon) = (DAYS[weekday.clamp(0, 6) as usize], MONTHS[(month - 1).clamp(0, 11) as usize]);
    let half = (hour + 11) % 12 + 1;
    // Longer ones first, where one starts with another.
    let known: [(&str, String); 19] = [
        ("Monday", name.into()),
        ("Mon", name[..3].into()),
        ("January", moon.into()),
        ("Jan", moon[..3].into()),
        ("2006", year.to_string()),
        ("01", format!("{month:02}")),
        ("02", format!("{day:02}")),
        ("03", format!("{half:02}")),
        ("04", format!("{minute:02}")),
        ("05", format!("{second:02}")),
        ("06", format!("{:02}", year % 100)),
        ("15", format!("{hour:02}")),
        ("_2", format!("{day:2}")),
        ("PM", if hour < 12 { "AM" } else { "PM" }.into()),
        ("pm", if hour < 12 { "am" } else { "pm" }.into()),
        ("1", month.to_string()),
        ("2", day.to_string()),
        ("3", half.to_string()),
        ("4", minute.to_string()),
    ];
    let (mut text, mut rest) = (String::new(), format);
    while let Some(c) = rest.chars().next() {
        // Not the digits of a color.
        if c == '<'
            && let Some(end) = rest.find('>')
        {
            text += &rest[..=end];
            rest = &rest[end + 1..];
        } else if let Some((key, value)) = known.iter().find(|k| rest.starts_with(k.0)) {
            text += value;
            rest = &rest[key.len()..];
        } else {
            text.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    text
}

/// The part of the templates of Go that themes use.
struct Template(Vec<Node>);

enum Node {
    Text(String),
    Value(Expr),
    If(Vec<(Expr, Vec<Node>)>, Vec<Node>),
}

enum Expr {
    Known(Value),
    /// `.Working.Changed`
    Field(Vec<String>),
    Call(String, Vec<Expr>),
}

enum Token {
    Text(String),
    Code(String),
}

impl Template {
    /// Shows nothing where it does not understand it.
    fn new(text: &str) -> Self {
        let mut tokens = tokens(text).into_iter();
        Self(nodes(&mut tokens, 0).map(|(nodes, _)| nodes).unwrap_or_default())
    }

    fn fill(&self, scope: &Value) -> String {
        let mut text = String::new();
        fill(&self.0, scope, &mut text);
        text
    }
}

fn fill(nodes: &[Node], scope: &Value, text: &mut String) {
    for node in nodes {
        match node {
            Node::Text(more) => *text += more,
            Node::Value(expr) => *text += &written(&expr.value(scope)),
            Node::If(cases, rest) => {
                let case = cases.iter().find(|(when, _)| is_true(&when.value(scope)));
                fill(case.map_or(rest, |(_, nodes)| nodes), scope, text);
            }
        }
    }
}

fn tokens(text: &str) -> Vec<Token> {
    let (mut tokens, mut rest, mut trim) = (Vec::new(), text, false);
    loop {
        let (before, after) = rest.split_once("{{").map_or((rest, None), |(before, after)| (before, Some(after)));
        let mut before = if trim { before.trim_start() } else { before };
        let code = after.and_then(|after| after.split_once("}}"));
        if code.is_some_and(|(code, _)| code.starts_with("- ")) {
            before = before.trim_end();
        }
        tokens.push(Token::Text(before.into()));
        let Some((code, after)) = code else { return tokens };
        trim = code.ends_with(" -");
        let code = code.strip_prefix("- ").unwrap_or(code);
        tokens.push(Token::Code(code.strip_suffix(" -").unwrap_or(code).trim().into()));
        rest = after;
    }
}

/// Up to the `else` or `end` that belongs to them, which comes back too.
fn nodes(tokens: &mut std::vec::IntoIter<Token>, deep: usize) -> Option<(Vec<Node>, String)> {
    if deep > DEEPEST {
        return None;
    }
    let mut all = Vec::new();
    while let Some(token) = tokens.next() {
        let code = match token {
            Token::Text(text) => {
                all.push(Node::Text(text));
                continue;
            }
            Token::Code(code) => code,
        };
        let word = code.split_whitespace().next().unwrap_or_default();
        match word {
            "end" | "else" => return Some((all, code)),
            "if" => {
                let (mut cases, mut when) = (Vec::new(), code[2..].to_owned());
                let rest = loop {
                    let expr = expression(&when)?;
                    let (inside, end) = nodes(tokens, deep + 1)?;
                    cases.push((expr, inside));
                    match end.strip_prefix("else").map(str::trim) {
                        None => break Vec::new(),
                        Some("") => break nodes(tokens, deep + 1)?.0,
                        Some(more) => when = more.strip_prefix("if")?.to_owned(),
                    }
                };
                all.push(Node::If(cases, rest));
            }
            // Loops and variables.
            "range" | "with" | "define" | "block" | "template" => return None,
            _ if code.contains(":=") => {}
            _ => all.push(Node::Value(expression(&code)?)),
        }
    }
    Some((all, String::new()))
}

fn expression(text: &str) -> Option<Expr> {
    // Words, texts in quotes, and signs that stand alone.
    let (mut words, mut rest) = (Vec::new(), text.trim());
    while let Some(c) = rest.chars().next() {
        let long = match c {
            '(' | ')' | '|' => 1,
            '"' | '`' => {
                let mut escaped = false;
                let end = rest[1..].char_indices().find(|&(_, d)| {
                    let ends = d == c && !escaped;
                    escaped = d == '\\' && !escaped && c == '"';
                    ends
                });
                end?.0 + 2
            }
            _ => rest.find(|d: char| d.is_whitespace() || "()|".contains(d)).unwrap_or(rest.len()),
        };
        words.push(&rest[..long]);
        rest = rest[long..].trim_start();
    }
    let mut words = words.into_iter().peekable();
    let expr = pipeline(&mut words, 0)?;
    words.next().is_none().then_some(expr)
}

type Words<'a> = std::iter::Peekable<std::vec::IntoIter<&'a str>>;

fn pipeline(words: &mut Words, deep: usize) -> Option<Expr> {
    if deep > DEEPEST {
        return None;
    }
    let mut value: Option<Expr> = None;
    loop {
        let mut terms = Vec::new();
        let name = words.peek().filter(|w| w.starts_with(|c: char| c.is_ascii_alphabetic()) && !is_known(w)).copied();
        if name.is_some() {
            words.next();
        }
        while let Some(word) = words.next_if(|w| !matches!(*w, ")" | "|")) {
            terms.push(match word {
                "(" => {
                    let inside = pipeline(words, deep + 1)?;
                    words.next().filter(|w| *w == ")")?;
                    inside
                }
                _ => term(word)?,
            });
        }
        terms.extend(value.take());
        let now = match name {
            Some(name) => Expr::Call(name.into(), terms),
            None if terms.len() == 1 => terms.pop()?,
            None => return None,
        };
        if words.next_if(|w| *w == "|").is_none() {
            return Some(now);
        }
        value = Some(now);
    }
}

fn is_known(word: &str) -> bool {
    matches!(word, "true" | "false" | "nil")
}

fn term(word: &str) -> Option<Expr> {
    if let Some(path) = word.strip_prefix('$').unwrap_or(word).strip_prefix('.') {
        return Some(Expr::Field(path.split('.').filter(|p| !p.is_empty()).map(Into::into).collect()));
    }
    Some(match word {
        "true" => Expr::Known(true.into()),
        "false" => Expr::Known(false.into()),
        "nil" => Expr::Known(Value::Null),
        _ if word.starts_with('"') => Expr::Known(serde_json::from_str(word).ok()?),
        _ if word.starts_with('`') => Expr::Known(word.trim_matches('`').into()),
        _ if word.starts_with(|c: char| c.is_ascii_alphabetic()) => Expr::Call(word.into(), Vec::new()),
        _ => Expr::Known(word.parse::<f64>().ok()?.into()),
    })
}

fn is_true(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(on) => *on,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(all) => !all.is_empty(),
        Value::Object(all) => !all.is_empty(),
    }
}

fn written(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(n) => n.as_f64().map_or(String::new(), |n| n.to_string()),
        Value::Bool(on) => on.to_string(),
        _ => String::new(),
    }
}

impl Expr {
    fn value(&self, scope: &Value) -> Value {
        let (name, args) = match self {
            Self::Known(value) => return value.clone(),
            Self::Field(path) => {
                return match &path[..] {
                    [env, name] if env == "Env" => std::env::var(name).map_or(Value::Null, Into::into),
                    path => path.iter().try_fold(scope, |value, key| value.get(key)).cloned().unwrap_or_default(),
                };
            }
            Self::Call(name, args) => (name.as_str(), args),
        };
        let args: Vec<Value> = args.iter().map(|arg| arg.value(scope)).collect();
        let text = |i: usize| args.get(i).map(written).unwrap_or_default();
        let number = |i: usize| match args.get(i) {
            Some(Value::String(s)) => s.parse().unwrap_or(0.0),
            Some(value) => value.as_f64().unwrap_or(0.0),
            None => 0.0,
        };
        let first = || args.first().cloned().unwrap_or_default();
        match name {
            "and" => args.iter().find(|a| !is_true(a)).or(args.last()).cloned().unwrap_or_default(),
            "or" => args.iter().find(|a| is_true(a)).or(args.last()).cloned().unwrap_or_default(),
            "not" | "empty" => (!is_true(&first())).into(),
            "eq" => (1..args.len()).any(|i| text(0) == text(i)).into(),
            "ne" => (text(0) != text(1)).into(),
            "lt" => (number(0) < number(1)).into(),
            "le" => (number(0) <= number(1)).into(),
            "gt" => (number(0) > number(1)).into(),
            "ge" => (number(0) >= number(1)).into(),
            "add" => (number(0) + number(1)).into(),
            "sub" => (number(0) - number(1)).into(),
            "mul" => (number(0) * number(1)).into(),
            "div" if number(1) != 0.0 => (number(0) / number(1)).into(),
            "len" => text(0).chars().count().into(),
            "upper" => text(0).to_uppercase().into(),
            "lower" => text(0).to_lowercase().into(),
            "title" => {
                let word = text(0);
                let mut letters = word.chars();
                letters.next().map_or(String::new(), |c| c.to_uppercase().collect::<String>() + letters.as_str()).into()
            }
            "trim" => text(0).trim().into(),
            "trunc" => {
                let (long, all) = (number(0), text(1));
                let skip = if long < 0.0 { all.chars().count().saturating_sub(-long as usize) } else { 0 };
                all.chars().skip(skip).take(long.abs() as usize).collect::<String>().into()
            }
            // What is empty would go between all letters.
            "replace" if !text(0).is_empty() => text(2).replace(&text(0), &text(1)).into(),
            "contains" => text(1).contains(&text(0)).into(),
            "hasPrefix" => text(1).starts_with(&text(0)).into(),
            "hasSuffix" => text(1).ends_with(&text(0)).into(),
            "default" => args.get(1).filter(|value| is_true(value)).cloned().unwrap_or_else(first),
            "ternary" => args.get(if is_true(args.get(2).unwrap_or(&Value::Null)) { 0 } else { 1 }).cloned().into(),
            "regexMatch" => regex::Regex::new(&text(0)).is_ok_and(|find| find.is_match(&text(1))).into(),
            "date" => date(&text(0), now()).into(),
            // The link around it is not shown.
            "path" | "url" | "reason" | "int" | "float64" | "round" | "replace" => first(),
            _ => Value::Null,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(code: i32) -> Here {
        Here { code, ..Here::sample() }
    }

    fn plain(pieces: &[Piece]) -> String {
        pieces.iter().map(|p| p.text.as_str()).collect()
    }

    fn fill(template: &str) -> String {
        let scope = json!({ "A": "x", "N": 3, "Deep": { "Yes": true } });
        Template::new(template).fill(&scope)
    }

    #[test]
    fn templates() {
        for (template, want) in [
            ("a{{ .A }}b{{ .Gone.More }}", "axb"),
            ("{{ if .Gone }}1{{ else if gt .N 2 }}2{{ else }}3{{ end }}!", "2!"),
            ("{{ if and (.Deep.Yes) (not .Gone) }}yes{{ end }}", "yes"),
            ("{{ if eq \"x\" .A }}a}b{{ end }}", "a}b"),
            ("a {{- if .A -}} b {{- end }} c", "ab c"),
            ("{{ .A | upper | replace \"X\" \"y)\" }}", "y)"),
            ("{{ $.A }}{{ default \"d\" .Gone }}{{ trunc 2 \"äöü\" }}", "xdäö"),
            // What is not understood is left out, and nothing panics.
            ("{{ range .A }}x{{ end }}", ""),
            ("{{ if }}", ""),
            ("{{ nope .A }}{{ ( }}", ""),
            ("{{ \"", "{{ \""),
        ] {
            let filled = fill(template);
            assert!(filled == want || want == "{{ \"" && filled.len() < 5, "{template} gave {filled:?}");
        }
        assert!(fill(&"{{ if .A }}".repeat(5000)).is_empty());
        assert!(fill(&format!("{{{{ {} }}}}", "(".repeat(5000))).is_empty());
    }

    #[test]
    fn dates() {
        let time = [2027, 1, 9, 6, 15, 7, 2];
        for (format, want) in [
            ("15:04:05", "15:07:02"),
            ("3:04 PM", "3:07 PM"),
            ("Mon, Jan _2 2006", "Sat, Jan  9 2027"),
            ("<#123456>Monday</> 02/01/06", "<#123456>Saturday</> 09/01/27"),
        ] {
            assert_eq!(date(format, time), want);
        }
        assert!(now()[0] >= 2026);
    }

    #[test]
    fn a_theme_is_drawn_like_oh_my_posh_does() {
        let theme = Theme::parse(OURS.iter().find(|o| o.0 == "robbyrussell").unwrap().1).unwrap();
        let left = |code| theme.show(&here(code)).pop().unwrap().left;
        assert_eq!(plain(&left(0)), "\u{279c}  ffs git:(main) ");
        assert_eq!(left(0)[0].fg, Some(Ink::Rgb([0x98, 0xc3, 0x79])));
        assert_eq!(left(1)[0].fg, Some(Ink::Rgb([0xe0, 0x6c, 0x75])), "another color after something went wrong");

        let theme = Theme::parse(
            r##"{"blocks": [
                {"alignment": "left", "segments": [
                    {"type": "path", "style": "powerline", "powerline_symbol": ">", "background": "red",
                     "options": {"style": "folder"}, "template": "{{ .Path }}"},
                    {"type": "node", "style": "powerline", "powerline_symbol": ">", "background": "white"},
                    {"type": "git", "style": "powerline", "powerline_symbol": ">", "background": "p:mine",
                     "template": "{{ .HEAD }}", "options": {"branch_icon": ""}}]},
                {"alignment": "right", "segments": [{"type": "text", "style": "diamond", "leading_diamond": "(",
                    "trailing_diamond": ")", "background": "blue", "template": "<b>r</b>"}]},
                {"newline": true, "alignment": "left", "segments": [{"type": "text", "template": "$"}]}],
              "palette": {"mine": "#010203"}}"##,
        );
        let theme = theme.unwrap();
        let lines = theme.show(&here(0));
        assert_eq!((lines.len(), theme.lines()), (2, 2));
        let [red, mine] = [Some(Ink::Indexed(1)), Some(Ink::Rgb([1, 2, 3]))];
        let edges: Vec<_> = lines[0].left.iter().map(|p| (p.text.as_str(), p.fg, p.bg)).collect();
        assert_eq!(
            edges,
            [("ffs", None, red), (">", red, mine), ("main", None, mine), (">", mine, None)],
            "what ffs does not know leaves no gap"
        );
        assert_eq!((plain(&lines[0].right), plain(&lines[1].left)), ("(r)".into(), "$ ".into()));
        assert!(lines[0].right[1].bold);
    }

    #[test]
    fn every_theme_of_ffs_shows_something() {
        for (name, _) in &OURS {
            for (code, branch) in [(0, Some("main".to_owned())), (1, None)] {
                let lines = show(name, &Here { branch, ..here(code) }).unwrap();
                assert_eq!(lines.len(), above(name) + 1, "{name}");
                assert!(lines.iter().any(|l| width(&l.left) > 1), "{name}");
                assert!(!plain(&lines[0].left).contains(['{', '<']), "{name}: {}", plain(&lines[0].left));
            }
        }
        assert!(show("arrow", &here(0)).is_none() && show("nothing", &here(0)).unwrap()[0].left.is_empty());
        assert!(plain(&show("folder", &here(0)).unwrap()[0].left).starts_with('~'));
        // For the ones in a copy of their repository: OMP=.../themes cargo test every_theme
        for file in std::env::var("OMP").ok().and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten() {
            let path = file.unwrap().path();
            if path.to_string_lossy().ends_with(".omp.json") {
                let theme = Theme::parse(&std::fs::read_to_string(&path).unwrap()).unwrap_or_else(|e| {
                    panic!("{}: {e}", path.display());
                });
                let lines = theme.show(&here(0));
                assert!(lines.iter().any(|l| width(&l.left) > 0), "{}", path.display());
                assert!(!lines.iter().any(|l| plain(&l.left).contains("{{")), "{}", path.display());
            }
        }
    }

    #[test]
    fn names_of_folders_cannot_do_anything() {
        let evil = Here { branch: Some("a\u{1b}]0;x\u{7}$(rm)%n".into()), ..here(0) };
        let lines = show("robbyrussell", &evil).unwrap();
        let text = print(&lines, "zsh", 80);
        assert!(!text.contains("\u{1b}]") && !text.contains('\u{7}') && text.contains("%%n"), "{text:?}");
        assert!(print(&lines, "bash", 80).starts_with("\u{1}\u{1b}["));
        assert_eq!(print(&show("nothing", &evil).unwrap(), "fish", 80), "\u{1b}[0m ", "the scripts mark this space");
    }

    #[test]
    fn what_is_on_the_right_ends_at_the_edge() {
        let piece = |text: &str| vec![Piece { text: text.into(), ..Piece::default() }];
        let line = Line { left: piece("ab"), right: piece("cd"), filler: piece("-") };
        let text = print(&[line, Line { left: piece("$ "), ..Line::default() }], "fish", 10);
        let text = regex::Regex::new("\x1b\\[[0-9;]*m").unwrap().replace_all(&text, "").into_owned();
        assert_eq!(text, "ab-----cd\n$ ");
    }

    #[test]
    fn a_long_prompt_is_cut_where_it_is_longest() {
        let piece = |text: &str| Piece { text: text.into(), ..Piece::default() };
        let mut pieces = [piece("> "), piece("a/very/long/folder"), piece(" main ")];
        fit(&mut pieces, 16);
        assert!(width(&pieces) <= 16 && pieces[0].text == "> " && pieces[2].text == " main ", "{pieces:?}");
        assert!(pieces[1].text.starts_with('…') && pieces[1].text.ends_with("folder"), "{pieces:?}");
        fit(&mut pieces, 0);
        assert_eq!(width(&pieces), 0);
    }

    #[test]
    fn names_come_from_files() {
        for (from, want) in [
            ("https://github.com/a/b/blob/main/themes/tokyonight_storm.omp.json", "tokyonight-storm"),
            (r"C:\My Themes\M365Princess.omp.json", "m365princess"),
            ("My Theme!", "my-theme"),
        ] {
            assert_eq!(name_of(from), want);
        }
        assert!(add("x.json", Some("agnoster")).unwrap_err().contains("already"));
    }
}
