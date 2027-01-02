use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use toml_edit::{DocumentMut, Item, Table, Value};

use crate::agents::{Agent, Told};
use crate::app::{pin_color, pin_name};
use crate::command::{self, Keys};
use crate::config::{Config, Geometry, PINS, Pin, Shell};
use crate::cursor::{self, Motion, Moves};
use crate::draw;
use crate::font::UiFont::{Medium, MonoBold, SemiBold};
use crate::font::{PLAIN, Variant};
use crate::fx::{self, Effects, Style};
use crate::gpu::{Frame, Rect};
use crate::motion::Id;
use crate::packs;
use crate::preview::Picture as Drawing;
use crate::prompt;
use crate::prompt::Here;
use crate::remote::{Device, Status};
use crate::shell::{self, Found};
use crate::theme::{THEMES, Theme, mix};
use crate::ui::{self, Action, PIN_ICONS, contains, icon};
use crate::update::{self, State};
use crate::video;

pub enum Kind {
    Switch,
    Number(f64, f64, f64, &'static str),
    Style(&'static [Style]),
    Choice(&'static [&'static str]),
    Theme,
    Font,
    Picture,
    Folder,
    Prompt,
}

pub struct Setting {
    pub name: &'static str,
    path: &'static [&'static str],
    label: &'static str,
    pub kind: Kind,
}

const fn setting(name: &'static str, path: &'static [&'static str], label: &'static str, kind: Kind) -> Setting {
    Setting { name, path, label, kind }
}

use Kind::*;

const CURSOR_ANIMATIONS: [&str; 10] =
    ["off", "ripple", "echo", "sparkle", "fire", "bubbles", "orbit", "lightning", "petals", "confetti"];

const NOTCHES: [&str; 7] =
    ["top-left", "top-middle", "top-right", "bottom-left", "bottom-middle", "bottom-right", "off"];

static SETTINGS: [Setting; 65] = [
    setting("theme", &["theme"], "Theme", Kind::Theme),
    setting("input", &["input"], "Type commands", Choice(&["bottom", "inline"])),
    setting("input-width", &["input_width"], "Width of the input box", Number(30.0, 100.0, 5.0, "%")),
    setting("input-lines", &["input_lines"], "Height of the input box", Number(1.0, 40.0, 1.0, " lines")),
    setting("input-look", &["input_look"], "Look of the input box", Choice(&["box", "line"])),
    setting("prompt", &["prompt"], "Before a command", Prompt),
    setting("welcome", &["welcome"], "Welcome screen", Switch),
    setting("zen", &["zen", "on"], "Zen mode", Switch),
    setting("notch", &["zen", "notch"], "Notch with your pins", Choice(&NOTCHES)),
    setting("notch-size", &["zen", "notch_size"], "Size of the notch", Number(60.0, 200.0, 10.0, "%")),
    setting("window", &["window"], "Where new windows open", Choice(&["auto", "here"])),
    setting("pin-to-top", &["pin_to_top"], "Pin to top", Switch),
    setting("opacity", &["opacity"], "Opacity", Number(10.0, 100.0, 5.0, "%")),
    setting("blur", &["blur"], "Blur", Switch),
    setting("font", &["font", "family"], "Font", Kind::Font),
    setting("size", &["font", "size"], "Text size", Number(6.0, 40.0, 1.0, " px")),
    setting("line-height", &["font", "line_height"], "Line height", Number(1.0, 2.5, 0.1, "×")),
    setting("letter-spacing", &["font", "letter_spacing"], "Letter spacing", Number(-5.0, 10.0, 0.5, " px")),
    setting("ligatures", &["font", "ligatures"], "Ligatures", Switch),
    setting("padding", &["padding"], "Space around the text", Number(0.0, 60.0, 4.0, " px")),
    setting("cursor", &["cursor", "shape"], "Shape", Choice(&["block", "rounded", "bar", "underline", "outline"])),
    setting("cursor-motion", &["cursor", "motion"], "Movement", Choice(&["jump", "glide", "spring", "stretch"])),
    setting("cursor-blink", &["cursor_blink"], "Blink", Switch),
    setting("blink-style", &["cursor", "blink"], "Blink style", Choice(&["blink", "fade", "pulse"])),
    setting("cursor-glow", &["cursor", "glow"], "Glow", Switch),
    setting("cursor-animation", &["cursor", "animation"], "When it moves", Choice(&CURSOR_ANIMATIONS)),
    setting("tabs", &["tabs", "place"], "Position", Choice(&["top/left", "top/right", "bottom/left", "bottom/right"])),
    setting("sidebar", &["tabs", "sidebar"], "Sidebar", Switch),
    setting("sidebar-info", &["tabs", "info"], "More in the sidebar", Switch),
    setting("tab-style", &["tabs", "style"], "Style", Choice(&["pill", "line", "block", "plain"])),
    setting("tab-label", &["tabs", "label"], "Name", Choice(&["shell", "folder", "both"])),
    setting("tab-width", &["tabs", "width"], "Width", Choice(&["fit", "equal"])),
    setting("wallpaper", &["wallpaper", "image"], "Picture", Picture),
    setting("wallpaper-style", &["wallpaper", "style"], "Show it as", Choice(&["image", "ascii", "ascii-theme"])),
    setting("wallpaper-fit", &["wallpaper", "fit"], "Size", Choice(&["fill", "whole"])),
    setting("wallpaper-blur", &["wallpaper", "blur"], "Blur", Number(0.0, 100.0, 5.0, "%")),
    setting("transparency", &["wallpaper", "transparency"], "Transparency", Number(0.0, 100.0, 5.0, "%")),
    setting("animations", &["animations", "enabled"], "Animations", Switch),
    setting("speed", &["animations", "speed"], "Speed", Number(0.25, 4.0, 0.25, "×")),
    setting("typing", &["animations", "typing"], "Typing", Kind::Style(fx::TYPING)),
    setting("backspace", &["animations", "backspace"], "Deleting", Kind::Style(fx::BACKSPACE)),
    setting("completion", &["animations", "completion"], "Tab completion", Kind::Style(fx::COMPLETION)),
    setting("history", &["animations", "history"], "History (Up and Down)", Kind::Style(fx::HISTORY)),
    setting("submit", &["animations", "submit"], "Fade the command on Enter", Switch),
    setting("reveal", &["animations", "reveal"], "Fade in output", Switch),
    setting("power", &["animations", "power"], "Sparks and cursor trail", Switch),
    setting("suggestions", &["suggestions"], "Suggest commands", Choice(&["ghost", "keycap", "off"])),
    setting("recording", &["recording", "format"], "Record to", Choice(&["gif", "mp4"])),
    setting("start-folder", &["start_folder"], "Default terminal location", Folder),
    setting("scrollback", &["scrollback"], "Lines to scroll back", Number(0.0, 100_000.0, 1000.0, "")),
    setting("background", &["background"], "Keep running for a fast next start", Switch),
    setting("restore", &["restore"], "Open your tabs again after a restart", Choice(&["all", "tabs", "off"])),
    setting("keep-sessions", &["keep_sessions"], "Keep shells when a window closes", Switch),
    setting("tmux-keys", &["tmux_keys"], "Keys of tmux", Switch),
    setting("paste-warning", &["paste_warning"], "Ask before a paste that runs by itself", Switch),
    setting("program-copy", &["program_copy"], "Let programs copy to the clipboard", Switch),
    setting(
        "drop-down-key",
        &["drop_down_key"],
        "Key for a drop-down window",
        Choice(&["off", "Ctrl+`", "Alt+`", "Alt+Space", "F12"]),
    ),
    setting("drop-down-height", &["drop_down_height"], "Height of the drop-down window", Number(10.0, 100.0, 5.0, "%")),
    setting("prewarm", &["prewarm"], "Keep a shell ready for the next tab", Switch),
    setting("notifications", &["notifications"], "Notifications", Switch),
    setting("updates", &["updates"], "Look for new versions", Switch),
    setting("agents", &["agents"], "Work with AI agents", Switch),
    setting(
        "agent-control",
        &["agent_control"],
        "Let scripts and agents use your terminals",
        Choice(&["ask", "on", "off"]),
    ),
    setting("remote", &["remote"], "Let devices connect", Switch),
    setting("sign-in", &["sign_in"], "Start when you sign in", Switch),
];

fn themes() -> impl Iterator<Item = &'static Theme> {
    THEMES.iter().chain(packs::themes())
}

pub fn find(name: &str) -> Option<&'static Setting> {
    let name = match name {
        "delete" => "backspace",
        "tab" => "completion",
        name => name,
    };
    SETTINGS.iter().find(|s| s.name == name)
}

impl Setting {
    pub fn read(&self, config: &Config) -> String {
        if self.name == "animations" {
            return if config.animations.on() { "on" } else { "off" }.into();
        }
        let all = toml::Value::try_from(config).expect("settings are plain values");
        let value = self.path.iter().try_fold(&all, |v, key| v.get(key));
        match value {
            Some(toml::Value::Boolean(on)) => if *on { "on" } else { "off" }.into(),
            Some(toml::Value::Float(f)) => ((f * 100.0).round() / 100.0).to_string(),
            Some(toml::Value::String(s)) if s.is_empty() => match self.kind {
                Picture => "off",
                Folder => "home",
                _ => "default",
            }
            .into(),
            Some(toml::Value::String(s)) => s.clone(),
            Some(value) => value.to_string(),
            None => String::new(),
        }
    }

    pub fn choices(&self) -> Vec<String> {
        match self.kind {
            Switch => vec!["on".into(), "off".into()],
            Kind::Style(styles) => {
                styles.iter().map(|s| s.name()).chain(packs::effects().iter().map(|e| e.name.to_owned())).collect()
            }
            Choice(names) => names.iter().map(|n| n.to_string()).collect(),
            Kind::Theme => themes().map(|t| t.name.to_owned()).collect(),
            Prompt => prompt::names(),
            _ => Vec::new(),
        }
    }

    pub fn write(&self, text: &str, value: &str) -> Result<String, String> {
        let choices = self.choices();
        let value: Value = match self.kind {
            Switch => match value {
                "on" | "true" | "yes" => true.into(),
                "off" | "false" | "no" => false.into(),
                _ => return Err(format!("{} is either on or off, not \"{value}\".", self.name)),
            },
            Number(min, max, _, _) => {
                let number = value.trim_end_matches(['%', 'x', '×']).parse::<f64>().ok();
                let number = number.filter(|n| (min..=max).contains(n));
                let number = number.ok_or_else(|| format!("{} is a number from {min} to {max}.", self.name))?;
                if number.fract() == 0.0 { (number as i64).into() } else { ((number * 100.0).round() / 100.0).into() }
            }
            Kind::Font if value == "default" => "".into(),
            Picture if matches!(value, "off" | "none") => "".into(),
            Folder if value == "home" => "".into(),
            Kind::Font | Picture | Folder => value.into(),
            Kind::Theme if Theme::find(value).is_some() => value.into(),
            _ if choices.iter().any(|c| c == value) => value.into(),
            // Others work too, these are only the usual ones.
            _ if self.name == "drop-down-key" && command::normalize(value).is_some() => value.into(),
            _ if self.name == "window" && Geometry::parse(value).is_some() => value.into(),
            _ => return Err(format!("{} cannot be \"{value}\". Choose one of: {}", self.name, choices.join(", "))),
        };
        if self.name == "tabs" && Config::parse(text).is_ok_and(|c| !c.tabs.sidebar) {
            // Without the old name of the place, the file has to say that the sidebar is closed.
            return edit(&edit(text, self.path, value)?, &["tabs", "sidebar"], false.into());
        }
        edit(text, self.path, value)
    }

    /// The choice that a value belongs to. ffs writes the place of the window instead of "here".
    fn chosen<'a>(&self, value: &'a str) -> &'a str {
        if self.name == "window" && value != "auto" { "here" } else { value }
    }

    pub fn step(&self, config: &Config, up: bool) -> Option<String> {
        let now = self.read(config);
        if let Number(min, max, step, _) = self.kind {
            let next = now.parse::<f64>().ok()? + if up { step } else { -step };
            return Some(((next.clamp(min, max) * 100.0).round() / 100.0).to_string());
        }
        let choices = self.choices();
        let at = choices.iter().position(|c| *c == self.chosen(&now))?;
        let n = choices.len();
        choices.get((at + if up { 1 } else { n - 1 }) % n).cloned()
    }
}

fn edit(text: &str, path: &[&str], mut value: Value) -> Result<String, String> {
    let mistake = |e: String| format!("{e}\nCorrect that first. Nothing was changed.");
    Config::parse(text).map_err(mistake)?;
    let mut doc: DocumentMut = text.parse().map_err(|e| mistake(format!("ffs.toml: {e}")))?;
    let (key, tables) = path.split_last().expect("a path has a name");
    let mut table = doc.as_table_mut() as &mut dyn toml_edit::TableLike;
    for name in tables {
        table = table
            .entry(name)
            .or_insert_with(|| Item::Table(Table::new()))
            .as_table_like_mut()
            .ok_or_else(|| format!("ffs.toml: {name} is not a table"))?;
    }
    match table.get_mut(key) {
        Some(item) => {
            if let Some(old) = item.as_value() {
                *value.decor_mut() = old.decor().clone();
            }
            *item = Item::Value(value);
        }
        None => drop(table.insert(key, Item::Value(value))),
    }
    let text = doc.to_string();
    Config::parse(&text)?;
    Ok(text)
}

/// For `ffs local`.
pub fn write_local(text: &str, key: &str, value: &str) -> Result<String, String> {
    edit(text, &[key], value.into())
}

/// Adds one to the commands of the user.
pub fn write_command(text: &str, name: &str, command: &str) -> Result<String, String> {
    Config::parse(text)?;
    let mut doc: DocumentMut = text.parse().map_err(|e| format!("ffs.toml: {e}"))?;
    let all = doc.entry("commands").or_insert(Item::ArrayOfTables(Default::default()));
    let all = all.as_array_of_tables_mut().ok_or("Write [[commands]] in ffs.toml first, one for each command.")?;
    let mut table = Table::new();
    table.insert("name", toml_edit::value(name));
    table.insert("command", toml_edit::value(command));
    all.push(table);
    let text = doc.to_string();
    Config::parse(&text)?;
    Ok(text)
}

pub fn write_key(text: &str, id: &str, chord: &str) -> Result<String, String> {
    edit(text, &["keys", id], chord.into())
}

/// Makes new tabs start this shell, or the usual one of the system.
pub fn write_shell(text: &str, shell: Option<&Shell>) -> Result<String, String> {
    if let Some(shell) = shell {
        let text = edit(text, &["shell", "program"], shell.program.as_str().into())?;
        return edit(&text, &["shell", "args"], Value::from_iter(shell.args.iter().map(String::as_str)));
    }
    let mut doc: DocumentMut = text.parse().map_err(|e| format!("ffs.toml: {e}"))?;
    doc.remove("shell");
    Ok(doc.to_string())
}

pub fn write_pins(text: &str, pins: &[Pin]) -> Result<String, String> {
    let value = |pin: &Pin| {
        let more = [("icon", &pin.icon), ("name", &pin.name), ("agent", &pin.agent), ("session", &pin.session)];
        let more: Vec<_> = more.into_iter().filter_map(|(key, value)| Some((key, value.as_deref()?))).collect();
        match more.is_empty() {
            true => Value::from(pin.folder.as_str()),
            false => Value::from_iter([("folder", pin.folder.as_str())].into_iter().chain(more)),
        }
    };
    edit(text, &["pins"], Value::from_iter(pins.iter().map(value)))
}

fn shell_command(values: &[&str]) -> Result<String, String> {
    let config = Config::load()?;
    let all = shell::all(&config);
    let Some(&id) = values.first() else {
        let line = |f: &Found| format!("{} {:<20} {}", if f.is_default(&config) { "*" } else { " " }, f.id, f.name);
        return Ok(all.iter().map(line).collect::<Vec<_>>().join("\n") + "\n\nchoose one: ffs shell <name>, or default");
    };
    let chosen = all.iter().find(|f| f.id == id);
    if chosen.is_none() && id != "default" {
        let ids: Vec<_> = all.iter().map(|f| f.id.as_str()).collect();
        return Err(format!("There is no shell named {id}. Choose one of: {}, default", ids.join(", ")));
    }
    save(&write_shell(&file_text()?, chosen.map(|f| &f.shell))?)?;
    Ok(format!("New tabs start {}.", chosen.map_or("the usual shell", |f| f.name.as_str())))
}

pub fn file_text() -> Result<String, String> {
    let path = Config::path().ok_or("There is no folder for settings.")?;
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        other => other.map_err(|e| format!("ffs.toml: {e}")),
    }
}

pub fn save(text: &str) -> Result<(), String> {
    let path = Config::path().ok_or("There is no folder for settings.")?;
    // Follow symlinks to dotfiles.
    let path = path.canonicalize().unwrap_or(path);
    let next = path.with_extension(format!("toml.{}", std::process::id()));
    let write = || {
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
        std::fs::write(&next, text)?;
        std::fs::rename(&next, &path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&next);
        format!("Could not save ffs.toml: {e}")
    })
}

pub fn command_line(args: &[&str]) -> Option<Result<String, String>> {
    let (&first, values) = args.split_first()?;
    if first == "settings" && values.is_empty() {
        return Some(Config::load().map(|config| {
            let lines = SETTINGS.iter().map(|s| format!("  {:<16} {}", s.name, s.read(&config)));
            lines.collect::<Vec<_>>().join("\n")
        }));
    }
    if first == "shell" {
        return Some(shell_command(values));
    }
    if first == "remote" {
        return Some(crate::remote::command_line(values));
    }
    match (first, values) {
        ("prompt", ["add", from]) => return Some(prompt::add(from, None).map(|name| added(&name))),
        ("prompt", ["add", from, name]) => return Some(prompt::add(from, Some(name)).map(|name| added(&name))),
        ("prompt", ["remove", name]) => return Some(prompt::remove(name)),
        _ => {}
    }
    // It has a command of its own, which does more.
    let setting = find(first).filter(|s| s.name != "agents")?;
    packs::load();
    Some(change(setting, values))
}

fn added(name: &str) -> String {
    format!("Added {name}. Use it: ffs prompt {name}")
}

fn change(setting: &Setting, values: &[&str]) -> Result<String, String> {
    let Some((&value, more)) = values.split_first() else {
        let now = setting.read(&Config::load()?);
        let choices = match setting.kind {
            Number(min, max, _, _) => format!("from {min} to {max}"),
            Kind::Font => {
                let ours: Vec<_> = crate::font::ours().collect();
                format!("any installed monospace font, a font file (.ttf, .otf), or {}", ours.join(", "))
            }
            Picture => {
                let videos: Vec<_> = video::SAMPLES.iter().map(|s| s.name).collect();
                format!("a picture or a video, or {}\nvideos: {}", pictures().join(", "), videos.join(", "))
            }
            Folder => "a folder, or home".into(),
            _ => setting.choices().join(", "),
        };
        return Ok(format!("{} is {now}\nchoose: {choices}", setting.name));
    };
    let value = match setting.kind {
        Picture if value != "none" && !is_known(value) && !value.starts_with('~') => {
            let path = std::path::absolute(value).map_err(|e| e.to_string())?;
            if !path.is_file() {
                return Err(format!("There is no picture {}", path.display()));
            }
            path.to_string_lossy().into_owned()
        }
        Folder if value != "home" && !value.starts_with('~') => {
            let path = std::path::absolute(value).map_err(|e| e.to_string())?;
            if !path.is_dir() {
                return Err(format!("There is no folder {}", path.display()));
            }
            path.to_string_lossy().into_owned()
        }
        Kind::Font if crate::font::is_file(Path::new(value)) => crate::font::add(&[value.into()])?,
        _ => value.to_owned(),
    };
    let mut text = setting.write(&file_text()?, &value)?;
    let mut done = format!("{}: {value}", setting.name);
    for &extra in more {
        let number = extra.trim_end_matches('%').parse::<f64>().is_ok();
        let name = match setting.kind {
            Kind::Theme if number => "opacity",
            Kind::Font if number => "size",
            Picture if number => "transparency",
            Picture => "wallpaper-style",
            _ => return Err(format!("\"{extra}\" is too much. {} takes one value.", setting.name)),
        };
        text = find(name).expect("a setting").write(&text, extra)?;
        done += &format!(", {name}: {extra}");
    }
    save(&text)?;
    Ok(done)
}

/// Turns something on or off and saves it.
pub fn switch(name: &str, on: bool) -> Result<(), String> {
    save(&find(name).expect("a setting").write(&file_text()?, if on { "on" } else { "off" })?)
}

/// What agents do in ffs: a title, some words and a picture.
static SHOTS: [(&str, &str, &[u8]); 3] = [
    (
        "See every edit",
        "While an agent works, its changes open in a window beside it: each file, with green and red lines. \
         To close it is fine too: \"See what the agent changed\" in the command palette brings it back.",
        include_bytes!("../assets/shots/diff.jpg"),
    ),
    (
        "Previews beside the chat",
        "Agents can show you documents, PDFs, pictures and web pages next to the conversation, \
         instead of opening a browser.",
        include_bytes!("../assets/shots/preview.jpg"),
    ),
    (
        "On your phone too",
        "When any agent writes a document, a picture or a page, the paired phone that watches it can open it \
         with one tap.",
        include_bytes!("../assets/shots/phone.jpg"),
    ),
];

/// The name of a page and what it is for.
const PAGES: [(&str, &str, char); 12] = [
    ("Themes", "Colors for the text and everything around it", '\u{f0e0c}'),
    ("Window", "How much shows through, and how much space there is", '\u{f0614}'),
    ("Tabs", "Where the tabs are and what they look like", icon::SIDEBAR),
    ("Text", "Fonts, sizes and where you type", '\u{f06d6}'),
    ("Cursor", "How it looks, moves and blinks", '\u{f05e7}'),
    ("Background", "A picture or a video behind the text", '\u{f0976}'),
    ("Motion", "What happens when text comes and goes", '\u{f0a8f}'),
    ("Shell", "Where new tabs open, and what they start", icon::SHELL),
    ("Agents", "What ffs does for Claude Code, Codex, opencode and the others", icon::AGENT),
    ("Devices", "Phones and other computers in the same network, and what they may do", icon::PHONE),
    ("General", "Updates and how ffs behaves", '\u{f08bb}'),
    ("Keyboard", "Every shortcut, and how to change it", '\u{f097b}'),
];
pub const TABS: usize = 2;
const CURSOR: usize = 4;
const MOTION: usize = 6;
const BACKGROUND: usize = 5;
pub const AGENTS: usize = 8;
pub const PHONE: usize = 9;
pub const GENERAL: usize = 10;
/// Pins in a row.
const PINS_ACROSS: usize = 3;
const ICONS_ACROSS: usize = 12;

const WIDTH: f32 = 700.0;
const NAV: f32 = 172.0;
/// Theme tiles in a row.
const ACROSS: usize = 3;

pub enum Row {
    /// The title of a section.
    Head(&'static str),
    Setting(&'static Setting, String),
    Themes(Vec<(&'static Theme, bool)>),
    /// All places for pins, with the folders in some of them.
    Pins(Vec<Pin>),
    /// How the pin at this place looks: a letter or an icon.
    PinLook(usize, Pin),
    /// The code for a phone and how long it works, and where this computer is.
    Pair(Option<(Rc<Status>, Duration)>, String),
    /// A paired device, and what it may do.
    Phone(Device),
    /// Another computer whose sessions can be opened here.
    Computer(String),
    /// To pair with one more.
    Join,
    Font(String, bool),
    /// To choose font files.
    AddFont,
    /// What the prompt in use looks like.
    PromptSample,
    AddPrompt,
    Key(usize, String, bool),
    Shell(Found, bool),
    /// What is known about a new version, and what the button says.
    Update(String, &'static str),
    /// Text in the font of the terminal, with the cursor.
    Sample,
    /// Videos for the background, and at last one to add more.
    Videos(Vec<Tile>),
    /// An agent on this computer that can be told about ffs, or all of them.
    Agent(Option<&'static Agent>, Told),
    /// The picture of one of `SHOTS`, and what it says.
    Shot(usize),
    About(usize),
    Note(&'static str),
}

pub struct Tile {
    /// None adds one.
    pub value: Option<String>,
    label: String,
    kind: &'static str,
    on: bool,
}

impl Row {
    fn can_be_chosen(&self) -> bool {
        !matches!(self, Row::Head(_) | Row::Note(_) | Row::Sample | Row::PromptSample | Row::Shot(_) | Row::About(_))
            && !matches!(self, Row::Agent(_, Told::ByHand))
    }
}

pub struct Panel {
    pub page: usize,
    pub first: usize,
    visible: usize,
    pub selected: usize,
    /// In a row of themes.
    pub column: usize,
    /// The pin whose look is being chosen.
    pub pin: Option<usize>,
    /// The selection moved, and has to be seen.
    reveal: bool,
    pub focused: bool,
    pub sliding: Option<(usize, Rect)>,
    pub capturing: Option<usize>,
    demos: [Effects; 4],
    demo_round: Option<u128>,
    moves: Moves,
    opened: std::time::Instant,
    pub families: Vec<String>,
    /// What is known about phones, and since when.
    phones: RefCell<Option<(Instant, Rc<Status>)>>,
    /// The videos the user has added.
    videos: Vec<PathBuf>,
    /// The agents on this computer. None until they are found.
    pub agents: Option<Vec<(&'static Agent, Told)>>,
    /// By the name of a video or of a shot. None if it cannot be read.
    drawings: HashMap<String, Option<Drawing>>,
}

impl Panel {
    pub fn new() -> Self {
        Self {
            page: 0,
            first: 0,
            visible: 1,
            selected: 1,
            column: 0,
            pin: None,
            reveal: false,
            focused: true,
            sliding: None,
            capturing: None,
            demos: Default::default(),
            demo_round: None,
            moves: Moves::default(),
            opened: std::time::Instant::now(),
            families: crate::font::families(),
            phones: RefCell::default(),
            videos: video::added(),
            agents: None,
            drawings: HashMap::new(),
        }
    }

    pub fn find_videos(&mut self) {
        self.videos = video::added();
    }

    pub fn is_connecting(&self) -> bool {
        self.agents.iter().flatten().any(|(_, link)| *link == Told::Busy)
    }

    /// Shows that this agent, or all of them, are being told.
    pub fn connecting(&mut self, only: Option<&Agent>) {
        for (agent, link) in self.agents.iter_mut().flatten() {
            if *link != Told::ByHand && only.is_none_or(|only| only == *agent) {
                *link = Told::Busy;
            }
        }
    }

    pub fn lose_gpu(&mut self) {
        self.drawings.clear();
    }

    fn drawing(&mut self, name: &str, read: impl FnOnce() -> Option<image::DynamicImage>) -> Option<&mut Drawing> {
        let new = || read().map(|picture| Drawing::new(picture.into_rgba8()));
        self.drawings.entry(name.to_owned()).or_insert_with(new).as_mut()
    }

    /// Every page starts with a title, so the second row is the first to choose.
    pub fn show(&mut self, page: usize) {
        (self.page, self.first, self.selected, self.column) = (page % PAGES.len(), 0, 1, 0);
        (self.pin, self.capturing, self.demo_round) = (None, None, None);
        self.videos = video::added();
    }

    pub fn forget_phones(&mut self) {
        self.phones.take();
    }

    /// Whether the time that a code has left is shown.
    pub fn counts(&self) -> bool {
        self.page == PHONE && self.phones().1.code.is_some()
    }

    /// Asking for the addresses of the computer takes a moment, so not for every frame.
    fn phones(&self) -> (Instant, Rc<Status>) {
        let mut known = self.phones.borrow_mut();
        if known.as_ref().is_none_or(|(since, _)| since.elapsed() > Duration::from_secs(5)) {
            let status = crate::remote::get().map(|remote| remote.status()).unwrap_or_default();
            *known = Some((Instant::now(), Rc::new(status)));
        }
        known.clone().expect("it was just set")
    }

    pub fn pages(&self) -> usize {
        PAGES.len()
    }

    pub fn animating(&self, config: &Config) -> bool {
        (self.page == MOTION && config.animations.on()) || self.page == CURSOR
    }

    pub fn rows(&self, config: &Config) -> Vec<Row> {
        let named = |names: &[&str]| -> Vec<Row> {
            names.iter().filter_map(|n| find(n)).map(|s| Row::Setting(s, s.read(config))).collect()
        };
        let section = |title, rows: Vec<Row>| std::iter::once(Row::Head(title)).chain(rows);
        match self.page {
            0 => {
                let group = |title, wanted: &dyn Fn(&Theme) -> bool| {
                    let all: Vec<_> = themes().filter(|t| wanted(t)).collect();
                    let tiles = all
                        .chunks(ACROSS)
                        .map(|line| Row::Themes(line.iter().map(|t| (*t, std::ptr::eq(*t, config.theme()))).collect()));
                    section(title, tiles.collect()).collect::<Vec<_>>()
                };
                let ours = |t: &Theme| matches!(t.name, "ffs-light" | "ffs-dark");
                let mut rows = group("ffs", &ours);
                rows.extend(group("Glass", &|t| t.is_glass()));
                rows.extend(group("Colors", &|t| !t.is_glass() && t.is_colorful() && !t.is_light()));
                rows.extend(group("Dark", &|t| !t.is_glass() && !t.is_colorful() && !t.is_light() && !ours(t)));
                rows.extend(group("Light", &|t| !t.is_glass() && t.is_light() && !ours(t)));
                rows
            }
            1 => section("See-through", named(&["opacity", "blur"]))
                .chain(section("Space", named(&["padding", "welcome"])))
                .chain(section("Only the terminal", named(&["zen", "notch", "notch-size"])))
                .collect(),
            2 => {
                let mut pins = vec![Row::Pins(config.pins.clone())];
                pins.extend(self.pin.and_then(|k| Some(Row::PinLook(k, config.pins.get(k)?.clone()))));
                let place = section("Layout", named(&["tabs", "sidebar", "sidebar-info", "tab-style"]));
                place.chain(section("Pins", pins)).chain(section("Names", named(&["tab-label", "tab-width"]))).collect()
            }
            3 => {
                let ours = crate::font::ours().map(|f| {
                    let on = if f == "default" { config.font.family.is_empty() } else { f == config.font.family };
                    Row::Font(f.into(), on)
                });
                let theirs = self.families.iter().map(|f| Row::Font(f.clone(), *f == config.font.family));
                let mut text = named(&["size", "line-height", "letter-spacing", "ligatures"]);
                text.push(Row::Sample);
                let mut prompts = named(&["prompt"]);
                prompts.extend([Row::PromptSample, Row::AddPrompt]);
                section("Size", text)
                    .chain(section(
                        "Input",
                        named(&["input", "input-look", "input-width", "input-lines", "suggestions"]),
                    ))
                    .chain(section("Prompt", prompts))
                    .chain(section("Fonts in ffs", ours.collect()))
                    .chain(section("Fonts on this computer", std::iter::once(Row::AddFont).chain(theirs).collect()))
                    .collect()
            }
            CURSOR => {
                let mut look = named(&["cursor", "cursor-glow"]);
                look.push(Row::Sample);
                section("Shape", look)
                    .chain(section("Movement", named(&["cursor-motion", "cursor-blink", "blink-style"])))
                    .chain(section("Animation", named(&["cursor-animation"])))
                    .collect()
            }
            BACKGROUND => section("Picture", named(&["wallpaper", "wallpaper-style", "wallpaper-fit"]))
                .chain(section("Videos", self.tiles(&config.wallpaper.image)))
                .chain(section("Strength", named(&["transparency", "wallpaper-blur"])))
                .collect(),
            MOTION => section("All animations", named(&["animations", "speed"]))
                .chain(section("Text", named(&["typing", "backspace", "completion", "history"])))
                .chain(section("Extras", named(&["submit", "reveal", "power"])))
                .collect(),
            7 => {
                let shells = shell::all(config).into_iter().map(|found| {
                    let on = found.is_default(config);
                    Row::Shell(found, on)
                });
                let mut rows: Vec<Row> = section("New tabs open in", named(&["start-folder"])).collect();
                rows.extend(section("New tabs start", shells.collect()));
                rows.push(Row::Head("More"));
                rows.push(Row::Note("The arrow next to + opens one tab with another shell."));
                rows.push(Row::Note("Add your own under [[shells]] in ffs.toml, see the README."));
                rows
            }
            AGENTS => {
                let mut rows: Vec<Row> = section("In ffs", named(&["agents"])).collect();
                rows.push(Row::Head("On this computer"));
                let agents = self.agents.as_deref().unwrap_or_default();
                let can: Vec<Told> = agents.iter().map(|a| a.1).filter(|link| *link != Told::ByHand).collect();
                if can.len() > 1 {
                    let all = [Told::Busy, Told::Off].into_iter().find(|link| can.contains(link));
                    rows.push(Row::Agent(None, all.unwrap_or(Told::On)));
                }
                rows.extend(agents.iter().map(|&(agent, link)| Row::Agent(Some(agent), link)));
                match &self.agents {
                    None => rows.push(Row::Note("Looking for agents...")),
                    Some(all) if all.is_empty() => rows.push(Row::Note("Found no agent on the PATH.")),
                    Some(_) => {}
                }
                rows.push(Row::Head("What that gives you"));
                rows.extend((0..SHOTS.len()).flat_map(|n| [Row::Shot(n), Row::About(n)]));
                rows
            }
            PHONE => {
                let mut rows: Vec<Row> = section("Access", named(&["remote", "sign-in"])).collect();
                let (since, status) = self.phones();
                let computers = status.computers.iter().cloned().map(Row::Computer).chain([Row::Join]);
                let others: Vec<Row> =
                    section("Work in the terminal of another computer", computers.collect()).collect();
                if !status.on {
                    rows.push(Row::Note("Turn this on to pair a phone, or another computer with ffs."));
                    rows.extend(others);
                    return rows;
                }
                let left = status.code.as_ref().and_then(|code| code.1.checked_sub(since.elapsed()));
                let code = left.map(|left| (status.clone(), left));
                rows.extend(section("Pair a device", vec![Row::Pair(code, status.place.clone())]));
                let phones = status.phones.iter().cloned().map(Row::Phone).collect();
                rows.extend(section("Paired devices, and what they may do", phones));
                if status.phones.is_empty() {
                    rows.push(Row::Note("None yet."));
                }
                rows.extend(others);
                rows.push(Row::Head("If a device cannot connect"));
                rows.push(Row::Note("Both have to be in the same network. Guest networks keep devices apart."));
                if cfg!(windows) {
                    rows.push(Row::Note("Windows Security, Firewall, Allow an app: ffs has to be allowed there."));
                }
                rows.push(Row::Note("ffs keeps this computer awake, but not with its lid closed."));
                rows
            }
            GENERAL => {
                let mut updates = vec![update_row()];
                updates.extend(named(&["updates"]));
                section("Updates", updates)
                    .chain(section("Start", named(&["window", "pin-to-top", "background", "prewarm"])))
                    .chain(section("Sessions", named(&["keep-sessions", "tmux-keys"])))
                    .chain(section("Drop-down window", named(&["drop-down-key", "drop-down-height"])))
                    .chain(section(
                        "Terminal",
                        named(&["paste-warning", "program-copy", "notifications", "scrollback", "recording"]),
                    ))
                    .chain([Row::Head("Packs"), Row::Note("Drop a pack (.zip) here to add its themes and effects.")])
                    .collect()
            }
            _ => {
                let key = |i| Row::Key(i, command::chord(i, &config.keys), self.capturing == Some(i));
                let mut rows: Vec<Row> = section("Shortcuts", (0..command::count()).map(key).collect()).collect();
                rows.push(Row::Note("Click one, then press the new keys. Backspace brings back the usual ones."));
                rows
            }
        }
    }

    fn tiles(&self, now: &str) -> Vec<Row> {
        let ours = video::SAMPLES.iter().map(|s| (s.name.to_owned(), pretty(s.name), s.kind));
        let theirs = self.videos.iter().map(|path| {
            let label = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            (path.to_string_lossy().into_owned(), label, "Yours")
        });
        let tile = |(value, label, kind)| Tile { on: value == now, value: Some(value), label, kind };
        let add = Tile { value: None, label: "Add your own...".into(), kind: "", on: false };
        let mut tiles = ours.chain(theirs).map(tile).chain([add]).peekable();
        let mut rows = Vec::new();
        while tiles.peek().is_some() {
            rows.push(Row::Videos(tiles.by_ref().take(ACROSS).collect()));
        }
        rows
    }

    pub fn select(&mut self, down: bool, rows: &[Row]) {
        let next = if down {
            (self.selected + 1..rows.len()).find(|&i| rows[i].can_be_chosen())
        } else {
            (0..self.selected.min(rows.len())).rev().find(|&i| rows[i].can_be_chosen())
        };
        self.selected = next.unwrap_or(self.selected);
        // The title above it too.
        if self.selected <= self.first {
            self.first = self.selected.saturating_sub(1);
        }
        self.reveal = true;
    }

    /// To the next theme in the row. Returns false if this row is something else.
    pub fn step(&mut self, right: bool, rows: &[Row]) -> bool {
        let last = match rows.get(self.selected) {
            Some(Row::Themes(tiles)) => tiles.len() - 1,
            Some(Row::Videos(tiles)) => tiles.len() - 1,
            Some(Row::Pins(_)) => PINS - 1,
            // The letter, the icons and the button.
            Some(Row::PinLook(..)) => PIN_ICONS.len() + 1,
            _ => return false,
        };
        self.column = if right { (self.column + 1).min(last) } else { self.column.min(last).saturating_sub(1) };
        true
    }

    pub fn scroll(&mut self, lines: i32, rows: usize) {
        let last = rows.saturating_sub(self.visible) as i32;
        self.first = (self.first as i32 - lines).clamp(0, last) as usize;
    }

    pub fn slide(&self, rows: &[Row], x: f32) -> Option<(&'static Setting, String)> {
        let (i, [left, _, width, _]) = self.sliding?;
        let Some(&Row::Setting(setting, _)) = rows.get(i) else { return None };
        let Number(min, max, step, _) = setting.kind else { return None };
        let part = ((x - left) / width).clamp(0.0, 1.0) as f64;
        let value = (min + ((max - min) * part / step).round() * step).min(max);
        Some((setting, ((value * 100.0).round() / 100.0).to_string()))
    }

    pub fn draw(
        &mut self,
        frame: &mut Frame,
        config: &Config,
        s: f32,
        mouse: (f32, f32),
        hits: &mut Vec<(Rect, Action)>,
    ) {
        let (theme, ui) = (config.theme(), config.theme().ui());
        let u = |v: f32| (v * s).round();
        let (top, bottom) = (u(ui::HEADER + 4.0), frame.size.1 - u(8.0));
        let w = u(WIDTH).min(frame.size.0 - u(16.0));
        let x = frame.size.0 - w - u(8.0);
        let above = frame.above();
        frame.float([x, top, w, bottom - top], ui::RADIUS * s, theme.bg, ui.line, 36.0 * s);
        hits.push(([x, top, w, bottom - top], Action::Panel));

        frame.label("Settings", (x + u(24.0), top + u(34.0)), SemiBold, 15.0 * s, theme.fg, f32::MAX);
        let step = u(36.0).min((bottom - top - u(70.0)) / PAGES.len() as f32);
        let place = |i: usize| [x + u(12.0), top + u(60.0) + i as f32 * step, u(NAV - 20.0), step - u(3.0)];
        let mut mark = place(self.page);
        // Only within the panel, so it does not trail behind a window that changes its size.
        mark[1] = top + frame.motion.to(Id::Part("page", 0), mark[1] - top, 0.2);
        frame.veil(mark, 9.0 * s, theme.fg, 0.08);
        for (i, (name, _, icon)) in PAGES.iter().enumerate() {
            let rect = place(i);
            let on = i == self.page;
            let over = ui::hover(frame, Action::Page(i), rect, mouse);
            frame.veil(rect, 9.0 * s, theme.fg, if on { 0.0 } else { 0.05 * over });
            let color = mix(ui.muted, theme.fg, if on { 1.0 } else { over });
            let font = if on { SemiBold } else { Medium };
            let mid = rect[1] + rect[3] / 2.0;
            frame.icon(*icon, rect[0] + u(18.0), mid, ui::ICON * s, color);
            frame.label(name, (rect[0] + u(35.0), mid), font, 13.0 * s, color, f32::MAX);
            hits.push((rect, Action::Page(i)));
        }

        let (left, right) = (x + u(NAV + 16.0), x + w - u(24.0));
        let (title, about, _) = PAGES[self.page];
        frame.label(title, (left, top + u(34.0)), SemiBold, 20.0 * s, theme.fg, f32::MAX);
        frame.label(about, (left, top + u(59.0)), Medium, 12.5 * s, ui.muted, right - left);
        let close = [right - u(26.0), top + u(16.0), u(30.0), u(30.0)];
        ui::button(frame, icon::CLOSE, close, Action::ClosePanel, mouse, (theme, &ui, s), hits);
        let page = frame.above();

        self.play_demos(config);
        let rows = self.rows(config);
        // Inside of the cards.
        let (from, to) = (left + u(16.0), right - u(16.0));
        let start = top + u(80.0);
        let heights: Vec<f32> =
            rows.iter().map(|row| height(frame, row, &config.prompt, (to - from, right - left), s)).collect();
        let fit = |first: usize| {
            let room = bottom - u(10.0) - start;
            let mut used = 0.0;
            heights[first..].iter().take_while(|h| (used + **h <= room).then(|| used += **h).is_some()).count()
        };
        self.first = self.first.min(rows.len().saturating_sub(1));
        self.visible = fit(self.first).max(1);
        while std::mem::take(&mut self.reveal) && self.selected >= self.first + self.visible {
            self.first += 1;
            self.visible = fit(self.first).max(1);
            self.reveal = true;
        }

        let last = (self.first + self.visible).min(rows.len());
        let tops: Vec<f32> = heights[self.first..last]
            .iter()
            .scan(start, |y, h| {
                *y += h;
                Some(*y - h)
            })
            .collect();
        let in_card = |i: usize| {
            let open = |row: &Row| {
                matches!(row, Row::Head(_) | Row::Themes(_) | Row::Videos(_) | Row::Pins(_) | Row::PinLook(..))
            };
            i < last && !open(&rows[i])
        };
        for i in self.first..last {
            let (row, y, h) = (&rows[i], tops[i - self.first], heights[i]);
            if in_card(i) && (i == self.first || !in_card(i - 1)) {
                let end = (i..last).take_while(|&k| in_card(k)).last().unwrap_or(i);
                let tall = tops[end - self.first] + heights[end] - y;
                frame.veil([left, y, right - left, tall], 12.0 * s, theme.fg, 0.04);
            } else if in_card(i) && !matches!(row, Row::About(_)) {
                frame.veil([from, y, to - from, 1.0], 0.0, theme.fg, 0.07);
            }
            let chosen = self.focused && self.selected == i;
            if chosen && in_card(i) {
                frame.fill([left + u(5.0), y + u(11.0), u(3.0), h - u(22.0)], 1.5 * s, theme.accent);
            }
            let space = Space { left, right, from, to, y, h, s, mouse };
            self.draw_row(frame, config, i, row, &space, hits);
        }
        if last < rows.len() || self.first > 0 {
            let track = bottom - start - u(10.0);
            let (size, at) = (self.visible as f32 / rows.len() as f32, self.first as f32 / rows.len() as f32);
            frame.veil([x + w - u(10.0), start + track * at, u(4.0), track * size], 2.0 * s, theme.fg, 0.2);
        }
        let part = frame.motion.arrive(Id::Part("page content", self.page), 0.2);
        frame.arrive(page, fx::ease_out(part), (0.0, 8.0 * s));
        let part = frame.motion.arrive(Id::Part("panel", 0), 0.24);
        frame.arrive(above, fx::ease_out(part), (32.0 * s, 0.0));
    }

    fn draw_row(
        &mut self,
        frame: &mut Frame,
        config: &Config,
        i: usize,
        row: &Row,
        space: &Space,
        hits: &mut Vec<(Rect, Action)>,
    ) {
        let (theme, ui) = (config.theme(), config.theme().ui());
        let Space { left, right, from, to, y, h, s, mouse } = *space;
        let u = |v: f32| (v * s).round();
        let mid = y + h / 2.0;
        let whole = [left, y, right - left, h];
        if matches!(row, Row::Font(..) | Row::AddFont | Row::AddPrompt | Row::Key(..) | Row::Shell(..)) {
            let over = ui::hover(frame, Action::Row(i, 0), whole, mouse);
            let inner = [left + u(5.0), y + u(3.0), right - left - u(10.0), h - u(6.0)];
            frame.veil(inner, 8.0 * s, theme.fg, 0.05 * over);
        }
        match row {
            Row::Head(title) => {
                frame.label(title, (left + u(2.0), y + h - u(14.0)), SemiBold, 12.0 * s, ui.muted, right - left);
            }
            Row::Setting(setting, value) => self.draw_setting(frame, config, i, (setting, value), space, hits),
            Row::Themes(tiles) => {
                let gap = u(12.0);
                let w = (right - left - gap * (ACROSS - 1) as f32) / ACROSS as f32;
                for (k, (other, on)) in tiles.iter().enumerate() {
                    let tile = [left + k as f32 * (w + gap), y + 1.0, w, h - gap];
                    let chosen = self.focused && self.selected == i && self.column.min(tiles.len() - 1) == k;
                    let over = ui::hover(frame, Action::Row(i, k), tile, mouse);
                    self.draw_theme(frame, theme, other, *on, if chosen { 1.0 } else { over }, tile, s);
                    hits.push((tile, Action::Row(i, k)));
                }
            }
            Row::Pins(pins) => self.draw_pins(frame, theme, i, pins, space, hits),
            Row::PinLook(_, pin) => self.draw_pin_look(frame, theme, i, pin, space, hits),
            Row::Pair(code, place) => draw_code(frame, theme, i, (code.as_ref(), place), space, hits),
            Row::Phone(device) => {
                let end = small_button(frame, theme, "Remove", true, (i, 1), (to, mid), space, hits);
                // The switch for files: filled while they are open to the device.
                let area = [end - u(8.0 + 34.0), mid - u(14.0), u(34.0), u(28.0)];
                let over = ui::hover(frame, Action::Row(i, 0), area, mouse);
                let color = if device.files {
                    frame.fill(area, 8.0 * s, mix(theme.accent, ui.field, 0.14 * over));
                    ui.on_accent
                } else {
                    frame.veil(area, 8.0 * s, theme.fg, 0.07 + 0.05 * over);
                    mix(ui.muted, theme.fg, over)
                };
                frame.icon(icon::FILE, area[0] + area[2] / 2.0, mid, ui::ICON * s, color);
                hits.push((area, Action::Row(i, 0)));
                let sign = if device.computer { icon::LAPTOP } else { icon::PHONE };
                frame.icon(sign, from + u(8.0), mid, ui::ICON * s, ui.muted);
                let (x, room) = (from + u(26.0), area[0] - from - u(38.0));
                let end = frame.label(&device.name, (x, mid - u(9.0)), Medium, 13.0 * s, theme.fg, room * 0.6);
                let left = x + room - end - u(8.0);
                frame.label(&device.how, (end + u(8.0), mid - u(9.0)), Medium, 12.0 * s, ui.muted, left);
                frame.label(device.access(), (x, mid + u(10.0)), Medium, 12.0 * s, ui.muted, room);
            }
            Row::Computer(name) => {
                let end = small_button(frame, theme, "Forget", true, (i, 1), (to, mid), space, hits);
                let end = small_button(frame, theme, "Join", false, (i, 0), (end - u(8.0), mid), space, hits);
                frame.icon(icon::LAPTOP, from + u(8.0), mid, ui::ICON * s, ui.muted);
                frame.label(name, (from + u(26.0), mid), Medium, 13.0 * s, theme.fg, end - from - u(38.0));
            }
            Row::Join => {
                let end = small_button(frame, theme, "Paste its code", false, (i, 0), (to, mid), space, hits);
                let about = "Copy the code there, in its settings under Devices.";
                frame.label(about, (from, mid), Medium, 13.0 * s, theme.fg, end - from - u(12.0));
            }
            Row::Font(family, on) => {
                let name = if family == "default" { "Spline Sans Mono" } else { family };
                let font = frame.fonts.sample(family);
                let end = frame.label(name, (from, mid), font, 14.0 * s, theme.fg, (to - from) * 0.6);
                let sample = "{ 0O 1lI } => 42";
                let w = frame.label_width(sample, font, 13.0 * s);
                if !*on && end + u(16.0) < to - w {
                    frame.label(sample, (to - w, mid), font, 13.0 * s, theme.dim, f32::MAX);
                }
                mark_chosen(frame, *on, (to, mid), theme, s);
                hits.push((whole, Action::Row(i, 0)));
            }
            Row::AddFont => {
                let end = frame.label("Add font files...", (from, mid), SemiBold, 13.0 * s, theme.accent, to - from);
                let about = "From a download: .ttf, .otf or .ttc";
                frame.label(about, (end + u(10.0), mid), Medium, 12.0 * s, ui.muted, to - end - u(10.0));
                hits.push((whole, Action::Row(i, 0)));
            }
            Row::PromptSample => {
                let here = Here::sample();
                let lines = prompt::show(&config.prompt, &here).unwrap_or_else(|| vec![prompt::Line::default()]);
                let columns = ((to - from) / frame.cell.w) as usize;
                let top = (y + (h - lines.len() as f32 * frame.cell.h) / 2.0).round();
                let clip = frame.clip.replace([from, y, to - from, h]);
                let end = draw::prompt(frame, &lines, (from, top), columns, theme);
                let last = top + (lines.len() - 1) as f32 * frame.cell.h;
                let end = if prompt::has_own(&config.prompt) {
                    end
                } else {
                    frame.char('>', from, last, theme.accent, Variant { bold: true, italic: false }, 1);
                    2
                };
                for (i, c) in "git status".chars().enumerate() {
                    frame.char(c, from + (end + i) as f32 * frame.cell.w, last, theme.fg, PLAIN, 1);
                }
                frame.clip = clip;
            }
            Row::AddPrompt => {
                let end = frame.label("Add a theme...", (from, mid), SemiBold, 13.0 * s, theme.accent, to - from);
                let about = "Any .json of Oh My Posh, from a file or its address";
                frame.label(about, (end + u(10.0), mid), Medium, 12.0 * s, ui.muted, to - end - u(10.0));
                hits.push((whole, Action::Row(i, 0)));
            }
            Row::Shell(found, on) => {
                let end = frame.label(&found.name, (from, mid), Medium, 13.0 * s, theme.fg, (to - from) * 0.5);
                let command = found.shell.program.rsplit('/').next().unwrap_or_default();
                frame.label(command, (end + u(10.0), mid), Medium, 12.0 * s, theme.dim, to - end - u(90.0));
                mark_chosen(frame, *on, (to, mid), theme, s);
                hits.push((whole, Action::Row(i, 0)));
            }
            Row::Update(text, button) => {
                let mut end = to;
                if !button.is_empty() {
                    let w = frame.label_width(button, SemiBold, 12.0 * s).ceil() + u(28.0);
                    end -= w;
                    let area = [end, mid - u(15.0), w, u(30.0)];
                    let (bg, fg) = match () {
                        _ if matches!(update::state(), State::Out(_)) => (theme.accent, ui.on_accent),
                        _ if contains(area, mouse) => (ui.hover, theme.fg),
                        _ => (ui.raised, theme.fg),
                    };
                    frame.fill(area, 8.0 * s, bg);
                    frame.label(button, (end + u(14.0), mid), SemiBold, 12.0 * s, fg, f32::MAX);
                    hits.push((area, Action::Row(i, 0)));
                }
                frame.label(text, (from, mid), Medium, 13.0 * s, theme.fg, end - from - u(8.0));
            }
            Row::Key(command, chord, waiting) => {
                let text = match chord.as_str() {
                    _ if *waiting => "Press keys...",
                    "" => "None",
                    chord => chord,
                };
                let end = if *waiting {
                    let w = frame.label_width(text, Medium, 12.0 * s).ceil() + u(16.0);
                    frame.fill([to - w, mid - u(12.0), w, u(24.0)], 6.0 * s, theme.accent);
                    frame.label(text, (to - w + u(8.0), mid), Medium, 12.0 * s, ui.on_accent, f32::MAX);
                    to - w
                } else {
                    ui::keycaps(frame, text, (to, mid), (theme, &ui, s))
                };
                let room = end - from - u(8.0);
                frame.label(command::name(*command), (from, mid), Medium, 13.0 * s, theme.fg, room);
                hits.push((whole, Action::Row(i, 0)));
            }
            Row::Videos(tiles) => {
                let gap = u(12.0);
                let w = (right - left - gap * (ACROSS - 1) as f32) / ACROSS as f32;
                for (k, tile) in tiles.iter().enumerate() {
                    let area = [left + k as f32 * (w + gap), y + u(2.0), w, h - gap];
                    let chosen = self.focused && self.selected == i && self.column.min(tiles.len() - 1) == k;
                    let over = ui::hover(frame, Action::Row(i, k), area, mouse);
                    self.draw_video(frame, theme, tile, if chosen { 1.0 } else { over }, area, s);
                    hits.push((area, Action::Row(i, k)));
                }
            }
            Row::Agent(agent, link) => {
                let button = match (link, agent) {
                    (Told::On, _) => "Connected",
                    (Told::Off, Some(_)) => "Connect",
                    (Told::Off, None) => "Connect all",
                    (Told::Busy, _) => "One moment...",
                    (Told::ByHand, _) => "",
                };
                let mut end = to;
                if *link == Told::On {
                    // It is a button too, and says so once the mouse is there.
                    let w = frame.label_width("Disconnect", SemiBold, 12.0 * s).ceil() + u(24.0);
                    let area = [to - w, mid - u(14.0), w, u(28.0)];
                    let over = contains(area, mouse);
                    frame.veil(area, 8.0 * s, if over { ui.danger } else { theme.accent }, 0.14);
                    let text = if over { "Disconnect" } else { button };
                    let x = area[0] + (w - frame.label_width(text, SemiBold, 12.0 * s)) / 2.0;
                    let color = if over { ui.danger } else { theme.accent };
                    frame.label(text, (x, mid), SemiBold, 12.0 * s, color, f32::MAX);
                    hits.push((area, Action::Row(i, 0)));
                    end = area[0];
                } else if !button.is_empty() {
                    end = small_button(frame, theme, button, false, (i, 0), (to, mid), space, hits);
                }
                let room = end - from - u(38.0);
                let (name, about) = match agent {
                    None => ("All agents", "Lets each of them open files and pages next to it"),
                    Some(agent) if *link == Told::ByHand => {
                        (agent.name, "Add the MCP server \"ffs mcp\" to it by hand")
                    }
                    Some(agent) => (agent.name, ""),
                };
                frame.icon(icon::AGENT, from + u(8.0), mid, ui::ICON * s, ui.muted);
                let up = if about.is_empty() { 0.0 } else { u(9.0) };
                frame.label(name, (from + u(26.0), mid - up), Medium, 13.0 * s, theme.fg, room);
                frame.label(about, (from + u(26.0), mid + u(10.0)), Medium, 11.5 * s, ui.muted, room);
            }
            Row::Shot(n) => {
                let (title, _, picture) = SHOTS[*n];
                let tall = h - u(16.0);
                let wide = (tall * 1.6).round().min(to - from);
                let shot = [from + ((to - from - wide) / 2.0).round(), y + u(16.0), wide, tall];
                frame.fill([shot[0] - 1.0, shot[1] - 1.0, shot[2] + 2.0, shot[3] + 2.0], 8.0 * s + 1.0, ui.line);
                if let Some(drawing) = self.drawing(title, || image::load_from_memory(picture).ok()) {
                    drawing.draw(frame, shot, 8.0 * s);
                }
            }
            Row::About(n) => {
                let (title, text, _) = SHOTS[*n];
                frame.label(title, (from, y + u(22.0)), SemiBold, 13.0 * s, theme.fg, to - from);
                for (n, line) in fold(frame, text, 11.5 * s, to - from).iter().enumerate() {
                    let at = (from, y + u(44.0) + n as f32 * u(17.0));
                    frame.label(line, at, Medium, 11.5 * s, ui.muted, f32::MAX);
                }
            }
            Row::Sample => self.draw_sample(frame, config, space),
            Row::Note(text) => {
                frame.label(text, (from, mid), Medium, 12.0 * s, ui.muted, to - from);
            }
        }
    }

    /// A small picture of a video with its name, or the place for one more.
    fn draw_video(&mut self, frame: &mut Frame, theme: &Theme, tile: &Tile, near: f32, area: Rect, s: f32) {
        let ui = theme.ui();
        let u = |v: f32| (v * s).round();
        let [x, y, w, h] = area;
        let picture = [x, y, w, h - u(24.0)];
        let mid = (x + w / 2.0, y + picture[3] / 2.0);
        let (space, ring) = if tile.on { (u(2.0), u(2.0)) } else { (0.0, 1.0) };
        let around = |by: f32| [x - by, y - by, w + 2.0 * by, picture[3] + 2.0 * by];
        let edge = if tile.on { theme.accent } else { mix(ui.line, theme.accent, 0.6 * near) };
        frame.fill(around(space + ring), 9.0 * s + space + ring, edge);
        frame.fill(around(space), 9.0 * s + space, theme.bg);
        let Some(value) = &tile.value else {
            frame.icon(icon::ADD, mid.0, mid.1, 20.0 * s, mix(ui.muted, theme.fg, near));
            frame.label(&tile.label, (x + u(2.0), y + h - u(10.0)), Medium, 12.0 * s, theme.fg, w);
            return;
        };
        let read = || match video::SAMPLES.iter().find(|s| s.name == value) {
            Some(sample) => image::load_from_memory(sample.small).ok(),
            None => image::open(video::small(Path::new(value))).ok(),
        };
        match self.drawing(value, read) {
            Some(drawing) => drawing.draw(frame, picture, 9.0 * s),
            None => frame.icon(icon::PLAY, mid.0, mid.1, 20.0 * s, ui.muted),
        }
        let end = w - frame.label_width(tile.kind, Medium, 11.0 * s) - u(2.0);
        let mid = y + h - u(10.0);
        frame.label(&tile.label, (x + u(2.0), mid), Medium, 12.0 * s, theme.fg, end - u(8.0));
        frame.label(tile.kind, (x + end, mid), Medium, 11.0 * s, ui.muted, f32::MAX);
    }

    /// The places for pins, like they are above the tabs. A click chooses the folder.
    fn draw_pins(
        &self,
        frame: &mut Frame,
        theme: &Theme,
        i: usize,
        pins: &[Pin],
        space: &Space,
        hits: &mut Vec<(Rect, Action)>,
    ) {
        let ui = theme.ui();
        let Space { left, right, y, h, s, mouse, .. } = *space;
        let u = |v: f32| (v * s).round();
        let gap = u(10.0);
        let w = ((right - left - gap * 2.0) / 3.0).floor();
        let tall = (h - gap * 2.0) / 2.0;
        for k in 0..PINS {
            let (column, line) = ((k % PINS_ACROSS) as f32, (k / PINS_ACROSS) as f32);
            let tile = [left + column * (w + gap), y + line * (tall + gap), w, tall];
            let [x, y, w, h] = tile;
            let mid = y + h / 2.0;
            let chosen = self.focused && self.selected == i && self.column.min(PINS - 1) == k;
            let over = ui::hover(frame, Action::Row(i, k), tile, mouse);
            let near = if chosen { 1.0 } else { over };
            hits.push((tile, Action::Row(i, k)));
            let Some(pin) = pins.get(k) else {
                let edge = s.round().max(1.0);
                frame.fill(tile, 12.0 * s, mix(ui.line, theme.accent, 0.6 * near));
                let inner = [x + edge, y + edge, w - 2.0 * edge, h - 2.0 * edge];
                frame.fill(inner, 12.0 * s - edge, theme.bg);
                let color = mix(ui.muted, theme.fg, near);
                let text_w = frame.label_width("Pin a folder", Medium, 12.0 * s) + u(20.0);
                let at = x + (w - text_w) / 2.0;
                frame.icon(icon::ADD, at + u(6.0), mid, ui::ICON * s, color);
                frame.label("Pin a folder", (at + u(20.0), mid), Medium, 12.0 * s, color, f32::MAX);
                continue;
            };
            let (name, color) = (pin_name(pin), pin_color(k, pin, theme));
            let open = if self.pin == Some(k) { 0.05 } else { 0.0 };
            frame.veil(tile, 12.0 * s, theme.fg, 0.045 + 0.03 * over + open);
            if chosen {
                frame.fill([x + u(5.0), y + u(18.0), u(3.0), h - u(36.0)], 1.5 * s, theme.accent);
            }
            let badge = [x + u(12.0), mid - u(18.0), u(36.0), u(36.0)];
            frame.veil(badge, 10.0 * s, color, if pin.icon.is_some() { 0.09 } else { 0.2 });
            let ink = if theme.is_light() { mix(color, theme.fg, 0.15) } else { color };
            let icon = pin.icon.as_deref().and_then(ui::pin_icon);
            ui::pin_sign(frame, icon, &name, (badge[0] + badge[2] / 2.0, mid), 17.0 * s, ink);
            let (at, room) = (x + u(58.0), w - u(64.0) - if near > 0.5 { u(20.0) } else { 0.0 });
            frame.label(&name, (at, mid - u(8.0)), MonoBold, 12.5 * s, theme.fg, room);
            frame.label(&pin.folder, (at, mid + u(10.0)), Medium, 11.0 * s, ui.muted, room);
            if near > 0.5 {
                let close = [x + w - u(26.0), y + u(6.0), u(20.0), u(20.0)];
                ui::button(frame, icon::CLOSE, close, Action::Row(i, k + PINS), mouse, (theme, &ui, s), hits);
            }
        }
    }

    /// The first letter and all icons, and a button for another folder.
    fn draw_pin_look(
        &self,
        frame: &mut Frame,
        theme: &Theme,
        i: usize,
        pin: &Pin,
        space: &Space,
        hits: &mut Vec<(Rect, Action)>,
    ) {
        let ui = theme.ui();
        let Space { left, right, from, to, y, h, s, mouse } = *space;
        let u = |v: f32| (v * s).round();
        let y = y + u(10.0);
        frame.veil([left, y, right - left, h - u(10.0)], 12.0 * s, theme.fg, 0.04);
        let name = pin_name(pin);
        let chosen = |at: usize| self.focused && self.selected == i && self.column.min(PIN_ICONS.len() + 1) == at;

        let other = PIN_ICONS.len() + 1;
        let text = "Change folder";
        let wide = frame.label_width(text, Medium, 12.0 * s) + u(24.0);
        let button = [to - wide, y + u(11.0), wide, u(28.0)];
        let over = ui::hover(frame, Action::Row(i, other), button, mouse).max(chosen(other) as u8 as f32);
        frame.veil(button, 8.0 * s, theme.fg, 0.07 + 0.06 * over);
        frame.label(text, (button[0] + u(12.0), y + u(25.0)), Medium, 12.0 * s, theme.fg, f32::MAX);
        hits.push((button, Action::Row(i, other)));
        let end = frame.label(&name, (from, y + u(25.0)), MonoBold, 12.5 * s, theme.fg, (to - from) * 0.4);
        frame.label("A letter or an icon", (end + u(10.0), y + u(25.0)), Medium, 12.0 * s, ui.muted, f32::MAX);

        let step = (to - from) / ICONS_ACROSS as f32;
        for at in 0..=PIN_ICONS.len() {
            let icon = at.checked_sub(1).map(|at| PIN_ICONS[at]);
            let cell = [
                (from + (at % ICONS_ACROSS) as f32 * step).round(),
                y + u(50.0) + (at / ICONS_ACROSS) as f32 * u(36.0),
                step.floor() - u(2.0),
                u(34.0),
            ];
            let used = icon.map(|i| i.0) == pin.icon.as_deref();
            let over = ui::hover(frame, Action::Row(i, at), cell, mouse);
            frame.veil(cell, 9.0 * s, theme.fg, if used { 0.13 } else { 0.07 * over });
            if chosen(at) {
                frame.outline(cell, 9.0 * s, (1.5 * s).round().max(1.0), theme.accent);
            }
            let color = mix(ui.muted, theme.fg, if used { 1.0 } else { 0.25 + 0.75 * over });
            let middle = (cell[0] + cell[2] / 2.0, cell[1] + cell[3] / 2.0);
            ui::pin_sign(frame, icon.map(|i| i.1), &name, middle, 16.0 * s, color);
            hits.push((cell, Action::Row(i, at)));
        }
    }

    fn draw_setting(
        &self,
        frame: &mut Frame,
        config: &Config,
        i: usize,
        (setting, value): (&'static Setting, &str),
        space: &Space,
        hits: &mut Vec<(Rect, Action)>,
    ) {
        let (theme, ui) = (config.theme(), config.theme().ui());
        let Space { left, right, from, to, y, h, s, mouse } = *space;
        let u = |v: f32| (v * s).round();
        let (chips, beside) = chips(frame, setting, value, to - from, s);
        let hint = hint(setting.name);
        // The label, with a line below it that explains it.
        let mid = y + u(23.0);
        let end = frame.label(setting.label, (from, mid), Medium, 13.0 * s, theme.fg, (to - from) * 0.6);
        if !hint.is_empty() {
            let room = if beside { to - from - chips.iter().map(|c| c.1[2]).sum::<f32>() - u(24.0) } else { to - from };
            let room = if matches!(setting.kind, Switch) { to - from - u(54.0) } else { room };
            frame.label(hint, (from, mid + u(18.0)), Medium, 11.5 * s, ui.muted, room);
        }
        match setting.kind {
            Switch => {
                let (on, mid) = (value == "on", y + h / 2.0);
                let pill = [to - u(38.0), mid - u(11.0), u(38.0), u(22.0)];
                let part = frame.motion.to(Id::Part(setting.name, 0), on as u8 as f32, 0.18);
                frame.fill(pill, 11.0 * s, mix(ui.pressed, theme.accent, part));
                let knob = [pill[0] + (2.0 + 16.0 * part) * s, pill[1] + u(2.0), u(18.0), u(18.0)];
                frame.fade([knob[0], knob[1] + s, knob[2], knob[3]], 9.0 * s, 2.0 * s, [0; 3], 40);
                frame.fill(knob, 9.0 * s, mix(if theme.is_light() { [255; 3] } else { theme.fg }, ui.on_accent, part));
                hits.push(([left, y, right - left, h], Action::Row(i, 0)));
            }
            Number(min, max, _, unit) => {
                let text = format!("{value}{unit}");
                let text_w = frame.label_width(&text, SemiBold, 12.0 * s);
                frame.label(&text, (to - text_w, mid), SemiBold, 12.0 * s, theme.fg, f32::MAX);
                let track = [from, y + h - u(18.0), to - from, u(4.0)];
                let part = ((value.parse::<f64>().unwrap_or(min) - min) / (max - min)).clamp(0.0, 1.0) as f32;
                frame.veil(track, 2.0 * s, theme.fg, 0.14);
                frame.fill([from, track[1], track[2] * part, track[3]], 2.0 * s, theme.accent);
                let knob = (from + track[2] * part).clamp(from + u(8.0), to - u(8.0));
                let white = if theme.is_light() { [255; 3] } else { theme.fg };
                let knob = [knob - u(8.0), track[1] - u(6.0), u(16.0), u(16.0)];
                frame.float(knob, 8.0 * s, white, mix(white, [0; 3], 0.12), 4.0 * s);
                hits.push(([from - u(8.0), track[1] - u(10.0), track[2] + u(16.0), u(24.0)], Action::Slide(i)));
            }
            Kind::Style(_) => self.draw_demo(frame, setting.name, config, (end + u(12.0), mid, to), s),
            Picture if !pictures().contains(&value) => {
                let name = value.rsplit(['/', '\\']).next().unwrap_or_default();
                let room = to - end - u(12.0);
                let w = frame.label_width(name, Medium, 12.0 * s).min(room);
                frame.label(name, (to - w, mid), Medium, 12.0 * s, ui.muted, room);
            }
            Folder => {
                let value = if value == "home" { "Home folder" } else { value };
                let room = to - end - u(12.0);
                let w = frame.label_width(value, Medium, 12.0 * s).min(room);
                frame.label(value, (to - w, mid), Medium, 12.0 * s, ui.muted, room + 1.0);
            }
            _ => {}
        }
        // Side by side they are one control, and what marks the choice slides along it.
        let joined = beside && !chips.is_empty();
        if joined {
            let (first, last) = (chips[0].1, chips[chips.len() - 1].1);
            let track = [from + first[0], y + first[1], last[0] + last[2] - first[0], first[3]];
            frame.veil(track, 8.0 * s, theme.fg, 0.07);
            if let Some((_, [cx, cy, w, h], _)) = chips.iter().find(|c| c.2) {
                let x = from + frame.motion.to(Id::Part(setting.name, 0), *cx, 0.2);
                let w = frame.motion.to(Id::Part(setting.name, 1), *w, 0.2);
                let mark = [x + u(2.0), y + cy + u(2.0), w - u(4.0), h - u(4.0)];
                frame.fade([mark[0], mark[1] + s, mark[2], mark[3]], 6.0 * s, 2.0 * s, [0; 3], 36);
                frame.fill(mark, 6.0 * s, ui.tab);
            }
        }
        for (k, (text, chip, on)) in chips.into_iter().enumerate() {
            let chip = [from + chip[0], y + chip[1], chip[2], chip[3]];
            let over = ui::hover(frame, Action::Row(i, k), chip, mouse);
            let fg = match () {
                _ if joined => mix(ui.muted, theme.fg, if on { 1.0 } else { over }),
                _ if on => {
                    frame.fill(chip, 8.0 * s, theme.accent);
                    ui.on_accent
                }
                _ => {
                    frame.veil(chip, 8.0 * s, theme.fg, 0.06 + 0.07 * over);
                    theme.fg
                }
            };
            let font = if on { SemiBold } else { Medium };
            let text_w = frame.label_width(&text, font, 12.0 * s);
            let at = chip[0] + (chip[2] - text_w) / 2.0;
            frame.label(&text, (at, chip[1] + chip[3] / 2.0), font, 12.0 * s, fg, f32::MAX);
            hits.push((chip, Action::Row(i, k)));
        }
    }

    /// A small ffs in the colors of a theme.
    #[allow(clippy::too_many_arguments)]
    fn draw_theme(&self, frame: &mut Frame, theme: &Theme, other: &Theme, on: bool, near: f32, tile: Rect, s: f32) {
        let u = |v: f32| (v * s).round();
        let [x, y, w, h] = tile;
        let (radius, theirs) = (10.0 * s, other.ui());
        // A ring around the one in use, with some space between.
        let (space, ring) = if on { (u(2.0), u(2.0)) } else { (0.0, 1.0) };
        let around = |by: f32| [x - by, y - by, w + 2.0 * by, h + 2.0 * by];
        let edge = if on { theme.accent } else { mix(theme.ui().line, theme.accent, 0.6 * near) };
        frame.fill(around(space + ring), radius + space + ring, edge);
        if on {
            frame.fill(around(space), radius + space, theme.bg);
        }
        frame.fill(tile, radius, theirs.desk);
        let pane = [x + u(26.0), y + u(6.0), w - u(32.0), h - u(34.0)];
        frame.fade([pane[0], pane[1] + s, pane[2], pane[3]], 5.0 * s, 3.0 * s, [0; 3], 30);
        frame.fill(pane, 5.0 * s, other.bg);
        if other.is_glass() {
            frame.glass_above(pane, 5.0 * s, 2.0 * s, if other.is_light() { other.accent } else { [255; 3] });
        }
        for k in 0..3 {
            let color = if k == 0 { theirs.tab } else { mix(theirs.desk, other.fg, 0.12) };
            frame.fill([x + u(7.0), y + u(8.0) + k as f32 * u(9.0), u(13.0), u(6.0)], 2.0 * s, color);
        }
        // Lines of output: a command in the accent color, then the others.
        let lines: [&[(usize, f32)]; 3] =
            [&[(0, 0.1), (7, 0.3)], &[(2, 0.24), (3, 0.16), (4, 0.2)], &[(1, 0.14), (5, 0.32)]];
        let step = ((pane[3] - u(12.0)) / 3.0).min(u(11.0));
        for (row, parts) in lines.iter().enumerate() {
            let mut at = pane[0] + u(8.0);
            for &(color, part) in *parts {
                let color = if color == 0 { other.accent } else { other.ansi[color] };
                let long = (pane[2] - u(24.0)) * part;
                frame.fill([at, pane[1] + u(8.0) + row as f32 * step, long, u(4.0)], 2.0 * s, color);
                at += long + u(4.0);
            }
        }
        let name = (x + u(10.0), y + h - u(14.0));
        frame.label(&pretty(other.name), name, SemiBold, 12.0 * s, other.fg, w - u(20.0));
    }

    /// Types a command again and again, to show the font and the cursor.
    fn draw_sample(&mut self, frame: &mut Frame, config: &Config, space: &Space) {
        const TEXT: &str = "git commit -m \"0O 1lI => {}\"";
        let (theme, cell) = (config.theme(), frame.cell);
        let Space { from, to, y, h, s, .. } = *space;
        let (x, top) = (from + cell.w * 2.0, (y + (h - cell.h) / 2.0).round());
        let room = ((to - x) / cell.w) as usize;
        let animated = self.page == CURSOR && config.animations.on();
        let since = self.opened.elapsed();
        let long = TEXT.len().min(room.saturating_sub(1));
        // Typing, then a pause in which it blinks.
        let step = (since.as_millis() / 130) as usize % (long + 26);
        let typed = if animated { step.min(long) } else { long };
        frame.char('>', from, top, theme.accent, Variant { bold: true, italic: false }, 1);
        for (i, c) in TEXT.chars().take(typed).enumerate() {
            let color = if i < 3 {
                theme.accent
            } else if i < 10 {
                theme.fg
            } else {
                theme.ansi[2]
            };
            frame.char(c, x + i as f32 * cell.w, top, color, PLAIN, 1);
        }
        if self.page != CURSOR {
            return;
        }
        let (look, speed) = (&config.cursor, config.animations.speed);
        let motion = if animated { look.motion } else { Motion::Jump };
        self.moves.go((x + typed as f32 * cell.w, top), motion, speed);
        let place = self.moves.place(motion, speed);
        let alpha = if config.cursor_blink && typed == long { look.alpha(since) } else { 1.0 };
        let (up, tall) = ((cell.baseline - cell.glyph_h).round(), (cell.glyph_h * 1.25).round());
        let area = [place.x, place.y + up, cell.w + place.extra, tall];
        if animated {
            let from = frame.below();
            cursor::animate(frame, look, &self.moves, (cell.w, tall, up), speed, theme, s);
            frame.raise(from);
        }
        // The card is above what `cursor::draw` paints, so it is painted again on top.
        cursor::draw_above(frame, look, area, theme.accent, alpha, s);
    }

    fn play_demos(&mut self, config: &Config) {
        if !self.animating(config) {
            return;
        }
        let moves = &config.animations;
        let round = self.opened.elapsed().as_millis() * (moves.speed * 100.0) as u128 / 100 / 2000;
        if self.demo_round != Some(round) {
            self.demo_round = Some(round);
            for (demo, (style, text)) in self.demos.iter_mut().zip([
                (moves.typing, DEMO[0]),
                (moves.backspace, DEMO[1]),
                (moves.completion, DEMO[2]),
                (moves.history, DEMO[3]),
            ]) {
                demo.demo(style, text, text == DEMO[0], text == DEMO[1], moves);
            }
        }
    }

    pub fn restart_demos(&mut self) {
        self.opened = std::time::Instant::now();
        self.demo_round = None;
    }

    fn draw_demo(&self, frame: &mut Frame, name: &str, config: &Config, (from, mid, right): (f32, f32, f32), s: f32) {
        let Some(i) = ["typing", "backspace", "completion", "history"].iter().position(|n| *n == name) else { return };
        let (theme, cell) = (config.theme(), frame.cell);
        let x = right - cell.w * DEMO[i].len() as f32;
        if x < from || cell.h > 40.0 * s {
            return;
        }
        let y = (mid - cell.h / 2.0).round();
        let letters = self.demos[i].letters(0);
        for (k, c) in DEMO[i].chars().enumerate() {
            let at = (x + k as f32 * cell.w, y);
            match letters.get(&(0, k)) {
                Some((shown, motion, _)) => {
                    let shown = fx::Shown { color: theme.fg, ..*shown };
                    frame.moved(shown, at, motion, theme.accent, s);
                }
                None if i == 1 && config.animations.on() => {}
                None => frame.char(c, at.0, at.1, theme.fg, PLAIN, 1),
            }
        }
    }
}

/// At the right end of a row. Returns where it starts.
#[allow(clippy::too_many_arguments)]
fn small_button(
    frame: &mut Frame,
    theme: &Theme,
    text: &str,
    danger: bool,
    (row, choice): (usize, usize),
    (end, mid): (f32, f32),
    space: &Space,
    hits: &mut Vec<(Rect, Action)>,
) -> f32 {
    let s = space.s;
    let u = |v: f32| (v * s).round();
    let w = frame.label_width(text, SemiBold, 12.0 * s).ceil() + u(24.0);
    let area = [end - w, mid - u(14.0), w, u(28.0)];
    let over = ui::hover(frame, Action::Row(row, choice), area, space.mouse);
    let color = if danger { mix(theme.fg, theme.ui().danger, over) } else { theme.fg };
    frame.veil(area, 8.0 * s, color, 0.07 + 0.08 * over);
    frame.label(text, (end - w + u(12.0), mid), SemiBold, 12.0 * s, color, f32::MAX);
    hits.push((area, Action::Row(row, choice)));
    end - w
}

/// The QR code, or only a button that makes one.
fn draw_code(
    frame: &mut Frame,
    theme: &Theme,
    i: usize,
    (code, place): (Option<&(Rc<Status>, Duration)>, &str),
    space: &Space,
    hits: &mut Vec<(Rect, Action)>,
) {
    let ui = theme.ui();
    let Space { from, to, y, h, s, mouse, .. } = *space;
    let u = |v: f32| (v * s).round();
    let found = code.and_then(|(status, left)| status.code.as_ref().map(|(qr, _)| (qr, left)));
    let button = |frame: &mut Frame, text: &str, k: usize, x: f32, mid: f32, hits: &mut Vec<(Rect, Action)>| {
        let area = [x, mid - u(15.0), frame.label_width(text, SemiBold, 12.0 * s).ceil() + u(28.0), u(30.0)];
        let over = ui::hover(frame, Action::Row(i, k), area, mouse);
        frame.fill(area, 8.0 * s, mix(ui.raised, ui.hover, over));
        frame.label(text, (x + u(14.0), mid), SemiBold, 12.0 * s, theme.fg, f32::MAX);
        hits.push((area, Action::Row(i, k)));
        x + area[2]
    };
    let Some((qr, left)) = found else {
        let w = frame.label_width("Show a code", SemiBold, 12.0 * s).ceil() + u(28.0);
        frame.label("A code pairs one device.", (from, y + h / 2.0), Medium, 13.0 * s, theme.fg, to - from - w);
        button(frame, "Show a code", 0, to - w, y + h / 2.0, hits);
        return;
    };
    // Always dark on white, and every module on whole pixels.
    let side = h - u(28.0);
    let module = (side / (qr.size() + 6) as f32).floor().max(1.0);
    let inset = ((side - module * qr.size() as f32) / 2.0).round();
    let (left_at, top) = (from, y + u(14.0));
    frame.fill([left_at, top, side, side], 12.0 * s, [255; 3]);
    // Across and down, because edges are soft and a line would stay between modules that touch.
    for down in [false, true] {
        let dark = |line, at| if down { qr.get_module(line, at) } else { qr.get_module(at, line) };
        for line in 0..qr.size() {
            let mut at = 0;
            while at < qr.size() {
                let long = (at..qr.size()).take_while(|&at| dark(line, at)).count() as i32;
                let (start, across, long_px) = (at as f32 * module, line as f32 * module, long as f32 * module);
                let (x, y) = (left_at + inset, top + inset);
                let run = if down {
                    [x + across, y + start, module, long_px]
                } else {
                    [x + start, y + across, long_px, module]
                };
                if long > 0 {
                    frame.fill(run, 0.0, [0; 3]);
                }
                at += long.max(1);
            }
        }
    }
    let x = left_at + side + u(22.0);
    let seconds = left.as_secs();
    let lines = [
        ("Scan this with the app ffs remote".to_owned(), SemiBold, 14.0, theme.fg),
        ("Or copy it for another ffs. Then allow it here.".into(), Medium, 12.5, ui.muted),
        (format!("Works once, for {}:{:02}", seconds / 60, seconds % 60), Medium, 12.5, ui.muted),
        (place.to_owned(), Medium, 12.5, ui.muted),
    ];
    let mut mid = y + u(44.0);
    for (text, font, px, color) in lines {
        frame.label(&text, (x, mid), font, px * s, color, to - x);
        mid += u(23.0);
    }
    let end = button(frame, "New code", 0, x, mid + u(18.0), hits);
    button(frame, "Copy code", 1, end + u(8.0), mid + u(18.0), hits);
}

fn update_row() -> Row {
    let install = if update::can_install() { "Update and restart" } else { "Download" };
    let (text, button) = match update::state() {
        State::Out(version) => (format!("ffs {version} is out"), install),
        State::Installing(version) => (format!("Downloading ffs {version}..."), ""),
        State::Looking => ("Looking for a new version...".into(), ""),
        State::Newest => (format!("ffs {} is the newest one", update::current()), "Look again"),
        State::Unknown => (format!("This is ffs {}", update::current()), "Look for updates"),
    };
    Row::Update(text, button)
}

const DEMO: [&str; 4] = ["hello world", "delete this", "Documents", "git status"];

/// Where a row is, and the mouse. Rows with a card have their text between `from` and `to`.
struct Space {
    left: f32,
    right: f32,
    from: f32,
    to: f32,
    y: f32,
    h: f32,
    s: f32,
    mouse: (f32, f32),
}

fn height(frame: &Frame, row: &Row, prompt: &str, (inside, whole): (f32, f32), s: f32) -> f32 {
    let u = |v: f32| (v * s).round();
    match row {
        Row::Head(_) => u(38.0),
        Row::Setting(setting, value) => {
            let hint = if hint(setting.name).is_empty() { 0.0 } else { u(18.0) };
            let (chips, beside) = chips(frame, setting, value, inside, s);
            match (&setting.kind, chips.last()) {
                (Number(..), _) => u(62.0) + hint,
                (_, Some((_, last, _))) if !beside => last[1] + last[3] + u(14.0),
                _ => u(46.0) + hint * 0.8,
            }
        }
        Row::Themes(_) => (whole * 0.175).round().max(u(76.0)) + u(12.0),
        // The picture and its name.
        Row::Videos(_) => ((whole - u(24.0)) / 3.0 * 0.5625).round() + u(24.0) + u(12.0),
        Row::Agent(agent, link) => u(if agent.is_none() || *link == Told::ByHand { 58.0 } else { 46.0 }),
        // Low enough for the first one to fit below a few agents.
        Row::Shot(_) => (inside / 1.6).min(u(236.0)).min(frame.size.1 * 0.5).round() + u(16.0),
        Row::About(n) => u(50.0) + fold(frame, SHOTS[*n].1, 11.5 * s, inside).len() as f32 * u(17.0),
        Row::Pins(_) => u(2.0 * 64.0 + 2.0 * 10.0),
        Row::PinLook(..) => u(60.0) + (PIN_ICONS.len() / ICONS_ACROSS + 1) as f32 * u(36.0) + u(8.0),
        Row::Pair(code, _) => u(if code.is_some() { 224.0 } else { 54.0 }),
        Row::Phone(..) => u(58.0),
        Row::Computer(..) | Row::Join => u(46.0),
        Row::Font(..) | Row::AddFont | Row::AddPrompt | Row::Shell(..) => u(42.0),
        Row::Key(..) | Row::Note(_) => u(40.0),
        Row::Update(..) => u(54.0),
        Row::Sample => frame.cell.h + u(28.0),
        Row::PromptSample => (prompt::above(prompt) + 1) as f32 * frame.cell.h + u(28.0),
    }
}

/// Breaks text into lines that are not wider than the room.
fn fold(frame: &Frame, text: &str, px: f32, room: f32) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split(' ') {
        let last = lines.last_mut().expect("one at least");
        let longer = if last.is_empty() { word.to_owned() } else { format!("{last} {word}") };
        if last.is_empty() || frame.label_width(&longer, Medium, px) <= room {
            *last = longer;
        } else {
            lines.push(word.to_owned());
        }
    }
    lines
}

fn mark_chosen(frame: &mut Frame, on: bool, (to, mid): (f32, f32), theme: &Theme, s: f32) {
    if on {
        let w = frame.label_width("In use", SemiBold, 11.0 * s).ceil() + (16.0 * s).round();
        frame.fill([to - w, mid - (10.0 * s).round(), w, (20.0 * s).round()], 10.0 * s, theme.accent);
        let color = theme.ui().on_accent;
        frame.label("In use", (to - w + (8.0 * s).round(), mid), SemiBold, 11.0 * s, color, f32::MAX);
    }
}

/// `ascii-theme` becomes `Ascii theme`. Our name stays small.
fn pretty(name: &str) -> String {
    let name = name.replace('-', " ");
    if name.starts_with("ffs ") {
        return name;
    }
    let mut letters = name.chars();
    letters.next().map_or(String::new(), |first| first.to_uppercase().collect::<String>() + letters.as_str())
}

fn hint(name: &str) -> &'static str {
    match name {
        "blur" => "Frosts what is behind the window",
        "opacity" => "Glass themes are see-through at 100% already",
        "input" => "In a box, or after the prompt",
        "input-look" => "Line goes from one edge to the other, as in zen mode",
        "prompt" => "The themes are from Oh My Posh, there is nothing to install for them",
        "welcome" => "The logo and a few keys, while a terminal is empty",
        "zen" if cfg!(target_os = "macos") => "No title bar, no tabs, no buttons. Shift+Cmd+Z leaves it again",
        "zen" => "No title bar, no tabs, no buttons. Ctrl+Shift+Q leaves it again",
        "notch" => "Only in zen mode, and only if you have pinned folders",
        "notch-size" => "The icons in it grow and shrink too",
        "window" => "Here keeps the size and place this window has now, for every new one",
        "pin-to-top" => "The windows of ffs stay in front of all others. On Linux not with Wayland",
        "input-width" => "100% goes from one edge of the pane to the other",
        "input-lines" => "Longer commands scroll, with the mouse over them",
        "ligatures" => "Joins signs like -> and != if the font can, JetBrains Mono does",
        "letter-spacing" => "Less than 0 brings letters closer together",
        "start-folder" => {
            if cfg!(target_os = "macos") {
                "The + button and Cmd+T open there. With Shift it is the folder you are in"
            } else {
                "The + button and Ctrl+T open there. Alt+T opens the folder you are in"
            }
        }
        "suggestions" => "From what you ran before",
        "tabs" => "The row of the tabs, and the side the sidebar opens at",
        "sidebar" => "The tabs move into it, with their folders",
        "sidebar-info" => "The pull request of the branch, open ports, and what an agent said last",
        "tab-label" => "What a tab says while no program runs",
        "cursor-glow" => "A soft light around it",
        "cursor-motion" => "On the way to the next letter",
        "wallpaper" if cfg!(windows) => {
            "Desktop moves too with Wallpaper Engine or Lively. Or paint one, or use your own"
        }
        "wallpaper" => "Paint one in the colors of the theme, or use your own picture or video",
        "cursor-animation" => "Plays around the cursor while you type",
        "agents" => "Shows what they change, and lets them show you things",
        "agent-control" => "Ask is once for each pane. Web pages always ask once for each site",
        "wallpaper-fit" => "Fill cuts off the edges, whole shows all of it",
        "animations" => "Off means that text simply appears",
        "power" => "Little lights where you type and where the cursor goes",
        "remote" => "In the same network. Every device you pair can type in your shells",
        "sign-in" => "Without a window, so devices find it",
        "updates" => "Asks GitHub once a day",
        "background" => "Windows open at once, even after you closed the last one",
        "restore" => "All also goes on with the sessions of your agents. What ran otherwise is not started again",
        "keep-sessions" => "They go on in the background, ffs attach brings them back",
        "tmux-keys" => "Ctrl+B, then d detaches, s lists sessions, % and \" split",
        "program-copy" => "Only the one you are in, and ffs tells you",
        "paste-warning" => "Some shells run every line at once, like cmd",
        "drop-down-key" => "Shows it from any program, and hides it again. ffs has to be running",
        "prewarm" => "New tabs do not have to wait for their prompt",
        "notifications" => "When a long command ends or a program needs you",
        _ => "",
    }
}

type Chip = (String, Rect, bool);

/// The choices of a setting, from the top left corner of its row. Few of them fit next to the label.
fn chips(frame: &Frame, setting: &Setting, value: &str, width: f32, s: f32) -> (Vec<Chip>, bool) {
    let u = |v: f32| (v * s).round();
    let mut choices: Vec<(String, bool)> = match setting.kind {
        Kind::Style(_) | Choice(_) | Prompt => {
            setting.choices().into_iter().map(|c| (pretty(&c), c == setting.chosen(value))).collect()
        }
        Picture => pictures().iter().map(|&c| (pretty(c), c == value)).collect(),
        Folder => vec![("Revert to default".into(), false), ("Choose a folder".into(), false)],
        _ => return (Vec::new(), true),
    };
    if matches!(setting.kind, Picture) {
        // Those have a tile below.
        let added = Path::new(value).parent().is_some_and(|dir| Some(dir) == video::folder().as_deref());
        let own = !choices.iter().any(|c| c.1) && !added && !is_known(value);
        choices.push(("Choose a file...".into(), own));
    }
    let gap = u(6.0);
    let wide = |text: &str| frame.label_width(text, SemiBold, 12.0 * s).ceil() + u(20.0);
    let all = choices.iter().map(|c| wide(&c.0) + gap).sum::<f32>() - gap;
    let hinted = !hint(setting.name).is_empty();
    let beside = matches!(setting.kind, Choice(_)) && all < width * 0.6;
    let (mut x, mut y) = match beside {
        true => (width - all, if hinted { u(17.0) } else { u(10.0) }),
        false => (0.0, if hinted { u(56.0) } else { u(40.0) }),
    };
    let place = |(text, on): (String, bool)| {
        let w = wide(&text);
        if !beside && x > 0.0 && x + w > width {
            (x, y) = (0.0, y + u(26.0) + gap);
        }
        let rect = [x, y, w, u(26.0)];
        x += w + gap;
        (text, rect, on)
    };
    (choices.into_iter().map(place).collect(), beside)
}

/// The backgrounds that are not files.
fn pictures() -> &'static [&'static str] {
    static ALL: std::sync::LazyLock<Vec<&str>> = std::sync::LazyLock::new(|| {
        let desktop = cfg!(windows).then_some("desktop");
        std::iter::once("off").chain(desktop).chain(crate::backdrop::NAMES).collect()
    });
    &ALL
}

fn is_known(name: &str) -> bool {
    pictures().contains(&name) || video::SAMPLES.iter().any(|s| s.name == name)
}

pub fn picture_choice(i: usize) -> Option<&'static str> {
    pictures().get(i).copied()
}

pub fn check_keys(keys: &Keys) -> Result<(), String> {
    for (id, chord) in keys {
        if !command::exists(id) {
            return Err(format!("ffs.toml: keys.{id} is not a command. They are {}", command::ids().join(", ")));
        }
        if !chord.is_empty() && command::normalize(chord).is_none() {
            return Err(format!("ffs.toml: keys.{id} = \"{chord}\" is not a shortcut like \"Ctrl+Shift+T\""));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(text: &str, name: &str, value: &str) -> Result<String, String> {
        find(name).unwrap().write(text, value)
    }

    #[test]
    fn comments_and_other_settings_stay() {
        let text = "# mine\ntheme = \"nord\" # cold\n\n[font]\nsize = 14\n";
        assert_eq!(set(text, "theme", "dracula").unwrap(), "# mine\ntheme = \"dracula\" # cold\n\n[font]\nsize = 14\n");
        let text = set(text, "typing", "blur").unwrap();
        assert!(text.starts_with("# mine") && text.contains("[animations]\ntyping = \"blur\""), "{text}");
        let config = Config::parse(&set(&text, "opacity", "80%").unwrap()).unwrap();
        assert_eq!((config.opacity, config.font.size), (80, 14.0));
    }

    #[test]
    fn a_new_place_leaves_the_sidebar_as_it_is() {
        for (old, open) in [("top", false), ("bottom", false), ("left", true), ("top/left", true)] {
            let text = set(&format!("[tabs]\nplace = \"{old}\"\n"), "tabs", "bottom/right").unwrap();
            assert_eq!(Config::parse(&text).unwrap().tabs.sidebar, open, "{old}");
        }
    }

    #[test]
    fn wrong_values_change_nothing() {
        for (name, value, want) in [
            ("theme", "nope", "Choose one of: ffs-light, ffs-dark"),
            ("opacity", "5", "from 10 to 100"),
            ("speed", "nan", "from 0.25 to 4"),
            ("blur", "maybe", "on or off"),
            ("typing", "wipe", "glitch, blink"),
        ] {
            let e = set("", name, value).unwrap_err();
            assert!(e.contains(want), "{name} {value}: {e}");
        }
        let old = Config::parse(&set("", "theme", "ffs").unwrap()).unwrap();
        assert_eq!((old.theme.as_str(), Config::default().theme().name), ("ffs-dark", "ffs-light"));
        assert!(set("theme = \"nope\"", "opacity", "50").unwrap_err().contains("Nothing was changed"));
    }

    #[test]
    fn every_setting_can_be_read_and_written_back() {
        let config = Config::default();
        for setting in &SETTINGS {
            let value = setting.read(&config);
            assert!(!value.is_empty(), "{}", setting.name);
            let text = setting.write("", &value).unwrap_or_else(|e| panic!("{}: {e}", setting.name));
            assert_eq!(setting.read(&Config::parse(&text).unwrap()), value, "{}", setting.name);
            if let Some(next) = setting.step(&config, false) {
                let text = setting.write("", &next).unwrap_or_else(|e| panic!("{}: {e}", setting.name));
                assert_eq!(setting.read(&Config::parse(&text).unwrap()), next, "{}", setting.name);
            }
        }
    }

    #[test]
    fn a_shell_can_be_chosen_and_taken_back() {
        let bash = Shell { program: "C:/Git/bin/bash.exe".into(), args: vec!["-l".into(), "-i".into()] };
        let cmd = Shell { program: "cmd".into(), args: vec![] };
        let text = write_shell("theme = \"nord\"\n", Some(&bash)).unwrap();
        assert_eq!(Config::parse(&text).unwrap().shell, Some(bash));
        let text = write_shell(&text, Some(&cmd)).unwrap();
        assert_eq!(Config::parse(&text).unwrap().shell, Some(cmd));
        assert_eq!(Config::parse(&write_shell(&text, None).unwrap()).unwrap().shell, None);
    }

    #[test]
    fn keys_reach_every_row_of_every_page_and_skip_titles() {
        let config = Config::default();
        for (page, (name, ..)) in PAGES.iter().enumerate() {
            let mut panel = Panel::new();
            panel.show(page);
            let rows = panel.rows(&config);
            let all: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].can_be_chosen()).collect();
            assert_eq!(panel.selected, all[0], "{name}");
            let mut seen = vec![panel.selected];
            for _ in 1..all.len() {
                panel.select(true, &rows);
                seen.push(panel.selected);
            }
            assert_eq!(seen, all, "{name}");
            panel.select(true, &rows);
            assert_eq!(panel.selected, all[all.len() - 1]);
        }
        let mut panel = Panel::new();
        let shown: usize = panel.rows(&config).iter().map(|r| if let Row::Themes(t) = r { t.len() } else { 0 }).sum();
        assert!(shown >= THEMES.len());
        let rows = panel.rows(&config);
        assert!(panel.step(true, &rows) && panel.column == 1);
    }

    #[test]
    fn pins_are_saved() {
        let pin = |folder: &str, icon: Option<&str>| Pin {
            folder: folder.into(),
            icon: icon.map(Into::into),
            ..Pin::default()
        };
        let agent = Pin {
            name: Some("Fix \"it\"".into()),
            agent: Some("opencode".into()),
            session: Some("ses_1".into()),
            ..pin("/home/a b", None)
        };
        let pins = [pin(r"D:\code\ffs", None), pin("/home/a b", Some("rocket")), agent];
        let text = write_pins("# mine\nremote = true\n[font]\nsize = 12.0\n", &pins).unwrap();
        let config = Config::parse(&text).unwrap();
        assert!(text.starts_with("# mine") && config.remote && config.pins == pins, "{text}");
        assert!(Config::parse(&write_pins(&text, &[]).unwrap()).unwrap().pins.is_empty());
    }

    #[test]
    fn shortcuts_are_saved_and_checked() {
        let text = write_key("", "new-tab", "Ctrl+Alt+N").unwrap();
        assert_eq!(Config::parse(&text).unwrap().keys["new-tab"], "Ctrl+Alt+N");
        assert!(write_key("", "next-command", "Ctrl+Shift+Down").is_ok());
        assert!(write_key("", "fly", "Ctrl+F").unwrap_err().contains("not a command"));
        assert!(write_key("", "new-tab", "N").unwrap_err().contains("not a shortcut"));
    }
}
