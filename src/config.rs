use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::agents;
use crate::command::Keys;
use crate::complete::Suggestions;
use crate::cursor::Cursor;
use crate::fx::{self, Animations};
use crate::packs;
use crate::record::Recording;
use crate::theme::{THEMES, Theme};
use crate::wallpaper::Wallpaper;

/// Where commands are typed: in a box of their own, or after the prompt of the shell.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Input {
    Bottom,
    Inline,
}

/// The row the tabs are in, and the side the sidebar opens at. The names without a side are from before 2.0.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum TabPlaces {
    #[serde(rename = "top/left", alias = "top", alias = "left")]
    TopLeft,
    #[serde(rename = "top/right")]
    TopRight,
    #[serde(rename = "bottom/left", alias = "bottom")]
    BottomLeft,
    #[serde(rename = "bottom/right")]
    BottomRight,
}

/// Whether scripts and agents may use the terminals.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Control {
    /// Once for each pane they run in.
    Ask,
    On,
    Off,
}

/// What is opened again after ffs or the computer was started again.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Restore {
    /// Tabs and splits, and the agents in them go on with their sessions.
    All,
    Tabs,
    Off,
}

/// What the input box looks like.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InputLook {
    Box,
    /// Only a line above it, from one edge to the other.
    Line,
}

/// Where the pins are in zen mode.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Notch {
    TopLeft,
    TopMiddle,
    TopRight,
    BottomLeft,
    BottomMiddle,
    BottomRight,
    Off,
}

impl Notch {
    pub fn is_below(self) -> bool {
        matches!(self, Self::BottomLeft | Self::BottomMiddle | Self::BottomRight)
    }
}

/// Only the terminal: no title bar, no tabs, no buttons and no space around it.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Zen {
    pub on: bool,
    pub notch: Notch,
    /// In percent.
    pub notch_size: u8,
}

impl Default for Zen {
    fn default() -> Self {
        Self { on: false, notch: Notch::TopLeft, notch_size: 100 }
    }
}

/// Where every new window opens, in pixels of the screen. Written like "1240x780+100+50".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    pub size: (u32, u32),
    /// On Wayland no program knows where its window is.
    pub at: Option<(i32, i32)>,
}

impl Geometry {
    pub fn parse(text: &str) -> Option<Self> {
        let (size, at) = text.split_once('+').map_or((text, None), |(size, at)| (size, Some(at)));
        let (w, h) = size.split_once('x')?;
        let side = |text: &str| text.parse().ok().filter(|side| (100..=16_000).contains(side));
        let at = match at {
            Some(at) => {
                let (x, y) = at.split_once('+')?;
                Some((x.parse().ok()?, y.parse().ok()?))
            }
            None => None,
        };
        Some(Self { size: (side(w)?, side(h)?), at })
    }
}

impl std::fmt::Display for Geometry {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}x{}", self.size.0, self.size.1)?;
        self.at.map_or(Ok(()), |(x, y)| write!(f, "+{x}+{y}"))
    }
}

/// Where the tabs are right now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TabPlace {
    /// Nowhere, in zen mode.
    Hidden,
    Top,
    Bottom,
    Left,
    Right,
}

impl TabPlace {
    pub fn is_side(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TabStyle {
    Pill,
    Line,
    Block,
    Plain,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TabLabel {
    Shell,
    Folder,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TabWidth {
    Fit,
    Equal,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tabs {
    pub place: TabPlaces,
    /// Whether the sidebar is open. The tabs are in it then, not in their row.
    pub sidebar: bool,
    /// It also says the pull request, open ports and the last words of agents.
    pub info: bool,
    pub style: TabStyle,
    pub label: TabLabel,
    pub width: TabWidth,
}

impl Default for Tabs {
    fn default() -> Self {
        Self {
            place: TabPlaces::TopLeft,
            sidebar: true,
            info: true,
            style: TabStyle::Pill,
            label: TabLabel::Shell,
            width: TabWidth::Fit,
        }
    }
}

impl Tabs {
    /// A narrow window has no room for the sidebar.
    pub fn at(&self, narrow: bool) -> TabPlace {
        use TabPlaces::*;
        match (self.sidebar && !narrow, self.place) {
            (true, TopLeft | BottomLeft) => TabPlace::Left,
            (true, TopRight | BottomRight) => TabPlace::Right,
            (false, TopLeft | TopRight) => TabPlace::Top,
            (false, BottomLeft | BottomRight) => TabPlace::Bottom,
        }
    }
}

/// Two rows of three.
pub const PINS: usize = 6;

/// In the file it is the folder alone, or `{ folder = "~/code", icon = "rocket" }`.
/// With `agent = "opencode"` it starts that in the folder, with `session = "..."` an old session of it.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(from = "PinText", into = "PinText")]
pub struct Pin {
    pub folder: String,
    pub icon: Option<String>,
    /// Shown instead of the name of the folder.
    pub name: Option<String>,
    /// The program of one of `agents::ALL`.
    pub agent: Option<String>,
    pub session: Option<String>,
}

impl Pin {
    /// What a tab remembers of the pin it belongs to. The look can change.
    pub fn key(&self) -> String {
        match &self.agent {
            Some(agent) => format!("{}\n{agent} {}", self.folder, self.session.as_deref().unwrap_or_default()),
            None => self.folder.clone(),
        }
    }

    /// What to type into its shell.
    pub fn line(&self) -> Option<String> {
        Some(agents::by_program(self.agent.as_deref()?)?.line(self.session.as_deref()))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum PinText {
    Folder(String),
    Full {
        folder: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
}

impl From<PinText> for Pin {
    fn from(text: PinText) -> Self {
        match text {
            PinText::Folder(folder) => Self { folder, ..Self::default() },
            PinText::Full { folder, icon, name, agent, session } => Self { folder, icon, name, agent, session },
        }
    }
}

impl From<Pin> for PinText {
    fn from(Pin { folder, icon, name, agent, session }: Pin) -> Self {
        Self::Full { folder, icon, name, agent, session }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub theme: String,
    pub input: Input,
    pub input_look: InputLook,
    /// How wide the input box is, in percent of its pane.
    pub input_width: u8,
    /// How many lines of it are shown before it scrolls.
    pub input_lines: usize,
    /// What stands before a command, one of `prompt::names`.
    pub prompt: String,
    /// The logo and a few keys, while a terminal is empty.
    pub welcome: bool,
    pub zen: Zen,
    /// Where new windows open: "auto", a `Geometry`, or "here" until ffs has written the place of the window in use.
    pub window: String,
    /// Windows stay in front of those of other programs.
    pub pin_to_top: bool,
    pub scrollback: usize,
    /// Where new terminals open. Empty is the home folder.
    pub start_folder: String,
    pub padding: f32,
    pub background: bool,
    pub restore: Restore,
    pub prewarm: bool,
    pub notifications: bool,
    pub updates: bool,
    /// Phones may connect.
    pub remote: bool,
    pub sign_in: bool,
    /// Closing a window leaves its shells running in the background.
    pub keep_sessions: bool,
    /// Ctrl+B and a letter, as in tmux.
    pub tmux_keys: bool,
    /// Asks before a paste that the shell would run by itself.
    pub paste_warning: bool,
    pub program_copy: bool,
    /// Works everywhere and shows a window at the top of the screen, like "Ctrl+`", or "off".
    pub drop_down_key: String,
    /// How much of the screen that window takes, in percent.
    pub drop_down_height: u8,
    pub shell_integration: bool,
    pub cursor_blink: bool,
    pub opacity: u8,
    pub blur: bool,
    pub suggestions: Suggestions,
    /// Shows what agents change, and lets them show things.
    pub agents: bool,
    /// Whether they, and scripts, may open terminals and type in them.
    pub agent_control: Control,
    /// Folders with a tab that is always there.
    pub pins: Vec<Pin>,
    pub cursor: Cursor,
    pub tabs: Tabs,
    pub recording: Recording,
    pub animations: Animations,
    pub wallpaper: Wallpaper,
    pub font: Font,
    pub keys: Keys,
    pub shell: Option<Shell>,
    /// More to choose from than ffs finds.
    pub shells: Vec<Named>,
    /// Commands to choose from, with blanks like {{name}}.
    pub commands: Vec<Saved>,
    /// More than addresses and files that can be clicked.
    pub links: Vec<Pattern>,
    /// The one to take, or the first that is there.
    pub local_model: String,
    pub local_model_address: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Saved {
    pub name: String,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    pub pattern: String,
    /// What was found is $0, and its groups are $1 and so on.
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Font {
    pub family: String,
    pub size: f32,
    pub line_height: f32,
    /// Added to the width of every letter, in pixels.
    pub letter_spacing: f32,
    /// Joins signs like -> and != if the font can.
    pub ligatures: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Shell {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Named {
    pub name: String,
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "ffs-light".into(),
            agents: true,
            agent_control: Control::Ask,
            input: Input::Bottom,
            input_look: InputLook::Box,
            input_width: 100,
            input_lines: 12,
            prompt: "arrow".into(),
            welcome: true,
            zen: Zen::default(),
            window: "auto".into(),
            pin_to_top: false,
            scrollback: 10_000,
            start_folder: String::new(),
            padding: 16.0,
            background: true,
            restore: Restore::All,
            prewarm: true,
            notifications: true,
            updates: true,
            remote: false,
            sign_in: false,
            keep_sessions: false,
            tmux_keys: false,
            paste_warning: true,
            program_copy: true,
            drop_down_key: "off".into(),
            drop_down_height: 50,
            shell_integration: true,
            cursor_blink: true,
            opacity: 100,
            blur: false,
            suggestions: Suggestions::Ghost,
            pins: Vec::new(),
            cursor: Cursor::default(),
            tabs: Tabs::default(),
            recording: Recording::default(),
            animations: Animations::default(),
            wallpaper: Wallpaper::default(),
            font: Font::default(),
            keys: Keys::new(),
            shell: None,
            shells: Vec::new(),
            commands: Vec::new(),
            links: Vec::new(),
            local_model: String::new(),
            local_model_address: "http://127.0.0.1:11434".into(),
        }
    }
}

impl Default for Font {
    fn default() -> Self {
        Self { family: String::new(), size: 13.0, line_height: 1.7, letter_spacing: 0.0, ligatures: true }
    }
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("FFS_CONFIG") {
            return Some(path.into());
        }
        Some(dirs::config_dir()?.join("ffs").join("ffs.toml"))
    }

    pub fn data_dir() -> Option<PathBuf> {
        match std::env::var_os("FFS_CONFIG") {
            Some(path) => PathBuf::from(path).parent().map(Into::into),
            None => Some(dirs::data_local_dir()?.join("ffs")),
        }
    }

    pub fn load() -> Result<Self, String> {
        packs::load();
        let Some(path) = Self::path() else { return Ok(Self::default()) };
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("ffs.toml: {e}")),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut config: Self = toml::from_str(text).map_err(|e| {
            let line = e.span().map_or(1, |s| text[..s.start].matches('\n').count() + 1);
            format!("ffs.toml line {line}: {}", e.message())
        })?;
        // Until 2.0 these places meant that there is no sidebar.
        let file: toml::Table = text.parse().unwrap_or_default();
        if let Some(tabs) = file.get("tabs")
            && matches!(tabs.get("place").and_then(|p| p.as_str()), Some("top" | "bottom"))
            && tabs.get("sidebar").is_none()
        {
            config.tabs.sidebar = false;
        }
        match Theme::find(&config.theme) {
            // An old name becomes the one in the list.
            Some(theme) => config.theme = theme.name.into(),
            None => return Err(format!("ffs.toml: there is no theme named \"{}\"", config.theme)),
        }
        for (name, value, min, max) in [
            ("font.size", config.font.size, 6.0, 96.0),
            ("font.line_height", config.font.line_height, 0.8, 3.0),
            ("font.letter_spacing", config.font.letter_spacing, -8.0, 20.0),
            ("padding", config.padding, 0.0, 200.0),
            ("input_width", config.input_width as f32, 30.0, 100.0),
            ("input_lines", config.input_lines as f32, 1.0, 40.0),
            ("drop_down_height", config.drop_down_height as f32, 10.0, 100.0),
            ("zen.notch_size", config.zen.notch_size as f32, 60.0, 200.0),
            ("scrollback", config.scrollback as f32, 0.0, 1_000_000.0),
            ("opacity", config.opacity as f32, 10.0, 100.0),
            ("wallpaper.blur", config.wallpaper.blur as f32, 0.0, 100.0),
            ("wallpaper.transparency", config.wallpaper.transparency as f32, 0.0, 100.0),
            ("animations.speed", config.animations.speed, 0.25, 4.0),
        ] {
            if !(min..=max).contains(&value) {
                return Err(format!("ffs.toml: {name} must be from {min} to {max}"));
            }
        }
        if config.pins.len() > PINS {
            return Err(format!("ffs.toml: there is room for {PINS} pins, not {}", config.pins.len()));
        }
        let unknown = |icon: &&String| crate::ui::pin_icon(icon).is_none();
        if let Some(icon) = config.pins.iter().filter_map(|pin| pin.icon.as_ref()).find(unknown) {
            let names = crate::ui::PIN_ICONS.map(|i| i.0).join(", ");
            return Err(format!("ffs.toml: there is no icon \"{icon}\" for a pin. Choose one of: {names}"));
        }
        for pin in &config.pins {
            if let Some(agent) = pin.agent.as_ref().filter(|agent| agents::by_program(agent).is_none()) {
                let names = agents::ALL.map(|a| a.program).join(", ");
                return Err(format!("ffs.toml: there is no agent \"{agent}\" for a pin. Choose one of: {names}"));
            }
            // It becomes part of a command.
            if let Some(session) = pin.session.as_ref().filter(|session| !agents::is_session(session)) {
                return Err(format!("ffs.toml: \"{session}\" cannot be the session of a pin"));
            }
        }
        for Saved { name, command } in &config.commands {
            if name.trim().is_empty() || command.trim().is_empty() || command.contains(|c: char| c.is_control()) {
                return Err(format!("ffs.toml: the command \"{name}\" needs a name, and one line to type"));
            }
        }
        crate::links::Own::new(&config.links).map_err(|e| format!("ffs.toml: {e}"))?;
        if !config.local_model.is_empty() && !crate::local::is_model(&config.local_model) {
            return Err(format!("ffs.toml: \"{}\" cannot be the name of a model", config.local_model));
        }
        if !crate::local::is_address(&config.local_model_address) {
            return Err("ffs.toml: local_model_address has to be like http://127.0.0.1:11434".into());
        }
        // This backdrop was there until 4.0.
        if config.wallpaper.image == "bubbles" {
            config.wallpaper.image.clear();
        }
        let moves = &config.animations;
        for (name, style, allowed) in [
            ("typing", moves.typing, fx::TYPING),
            ("backspace", moves.backspace, fx::BACKSPACE),
            ("completion", moves.completion, fx::COMPLETION),
            ("history", moves.history, fx::HISTORY),
        ] {
            if !allowed.contains(&style) && !matches!(style, fx::Style::Pack(_)) {
                let names: Vec<_> = allowed.iter().map(|s| s.name()).collect();
                return Err(format!("ffs.toml: animations.{name} must be one of {}", names.join(", ")));
            }
        }
        crate::settings::check_keys(&config.keys)?;
        let key = &config.drop_down_key;
        if key != "off" && crate::command::normalize(key).is_none() {
            return Err(format!("ffs.toml: drop_down_key cannot be \"{key}\". Try \"Ctrl+`\" or \"F12\""));
        }
        if !matches!(config.window.as_str(), "auto" | "here") && Geometry::parse(&config.window).is_none() {
            return Err(format!(
                "ffs.toml: window cannot be \"{}\". Try \"auto\" or \"1240x780+100+50\"",
                config.window
            ));
        }
        Ok(config)
    }

    /// The home folder too, if the chosen one is gone.
    pub fn start_folder(&self) -> PathBuf {
        let home = dirs::home_dir().unwrap_or_default();
        let folder =
            match self.start_folder.strip_prefix('~').filter(|rest| rest.is_empty() || rest.starts_with(['/', '\\'])) {
                Some(rest) => home.join(rest.trim_start_matches(['/', '\\'])),
                None => PathBuf::from(&self.start_folder),
            };
        if folder.is_absolute() && folder.is_dir() { folder } else { home }
    }

    pub fn boxed(&self) -> bool {
        self.input == Input::Bottom && self.shell_integration
    }

    /// Zen mode has no box, because nothing there has space around it.
    pub fn flush(&self) -> bool {
        self.zen.on || self.input_look == InputLook::Line
    }

    pub fn tabs_at(&self, narrow: bool) -> TabPlace {
        if self.zen.on { TabPlace::Hidden } else { self.tabs.at(narrow) }
    }

    /// Glass is see-through unless the user wants something else.
    pub fn see_through(&self) -> f32 {
        let opacity = match self.theme() {
            theme if !theme.is_glass() || self.opacity < 100 => self.opacity,
            // Dark text needs more light behind it.
            theme if theme.is_light() => 82,
            _ => 66,
        };
        opacity as f32 / 100.0
    }

    pub fn blurred(&self) -> bool {
        self.blur || self.theme().is_glass()
    }

    pub fn theme(&self) -> &'static Theme {
        // The pack may have been removed since.
        Theme::find(&self.theme).unwrap_or(&THEMES[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_files_keep_defaults() {
        assert_eq!(Config::parse("").unwrap(), Config::default());
        let c = Config::parse("theme = \"nord\"\n[font]\nsize = 14\n[shell]\nprogram = \"fish\"").unwrap();
        assert_eq!((c.theme.as_str(), c.font.size, c.font.line_height), ("nord", 14.0, 1.7));
        assert_eq!(c.shell.unwrap(), Shell { program: "fish".into(), args: vec![] });
        Config::default().theme();
    }

    #[test]
    fn new_terminals_open_in_the_chosen_folder_or_at_home() {
        let home = dirs::home_dir().unwrap();
        let there = std::env::temp_dir();
        let folder =
            |start_folder: &str| Config { start_folder: start_folder.into(), ..Config::default() }.start_folder();
        assert_eq!(folder(&there.to_string_lossy()), there);
        for text in ["", "~", "~/", "~/no such folder", "relative", "/no such folder"] {
            assert_eq!(folder(text), home, "{text}");
        }
    }

    #[test]
    fn glass_is_see_through_until_the_user_chooses() {
        let see = |text: &str| Config::parse(text).unwrap().see_through();
        assert_eq!((see("theme = \"glass\""), see("theme = \"glass\"\nopacity = 90"), see("")), (0.66, 0.9, 1.0));
        let c = Config::parse("[tabs]\nplace = \"left\"\n[cursor]\nshape = \"bar\"\nblink = \"blink\"").unwrap();
        assert_eq!((c.tabs.at(false), c.tabs.label), (TabPlace::Left, TabLabel::Shell));
        assert!(Config::parse("theme = \"glass\"").unwrap().blurred() && !c.blurred());
    }

    #[test]
    fn the_sidebar_opens_at_its_side_and_old_places_still_work() {
        for (text, wide, narrow) in [
            ("", TabPlace::Left, TabPlace::Top),
            ("place = \"top/right\"", TabPlace::Right, TabPlace::Top),
            ("place = \"bottom/left\"", TabPlace::Left, TabPlace::Bottom),
            ("place = \"bottom/right\"\nsidebar = false", TabPlace::Bottom, TabPlace::Bottom),
            ("place = \"left\"", TabPlace::Left, TabPlace::Top),
            ("place = \"top\"", TabPlace::Top, TabPlace::Top),
            ("place = \"bottom\"", TabPlace::Bottom, TabPlace::Bottom),
            ("place = \"top\"\nsidebar = true", TabPlace::Left, TabPlace::Top),
        ] {
            let tabs = Config::parse(&format!("[tabs]\n{text}")).unwrap().tabs;
            assert_eq!((tabs.at(false), tabs.at(true)), (wide, narrow), "{text}");
        }
    }

    #[test]
    fn a_backdrop_that_is_gone_is_no_mistake() {
        assert_eq!(Config::parse("[wallpaper]\nimage = \"bubbles\"").unwrap(), Config::default());
    }

    #[test]
    fn a_place_is_read_as_it_is_written() {
        for text in ["1240x780", "1240x780+100+50", "800x600+-1920+-8"] {
            assert_eq!(Geometry::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(Geometry::parse("800x600+-1920+0").unwrap().at, Some((-1920, 0)));
    }

    #[test]
    fn mistakes_are_reported() {
        for (text, want) in [
            ("theme = \"nope\"", "no theme named"),
            ("scrollback = 5\nthemes = \"nord\"", "line 2"),
            ("[font]\nsize = 0", "font.size"),
            ("[font]\nsize = nan", "font.size"),
            ("theme = ", "line 1"),
            ("opacity = 5", "opacity"),
            ("pins = [\"1\", \"2\", \"3\", \"4\", \"5\", \"6\", \"7\"]", "room for 6"),
            ("pins = [{ folder = \"a\", icon = \"nope\" }]", "no icon"),
            ("pins = [{ folder = \"a\", agent = \"rm\" }]", "no agent"),
            ("pins = [{ folder = \"a\", agent = \"claude\", session = \"x; rm\" }]", "cannot be the session"),
            ("[animations]\ntyping = \"wipe\"", "animations.typing must be one of glitch, blink"),
            ("[animations]\ntyping = \"nope\"", "line 2"),
            ("[wallpaper]\nstyle = \"ascii-art\"", "line 2"),
            ("[zen]\nnotch = \"left\"", "line 2"),
            ("[zen]\nnotch_size = 20", "zen.notch_size"),
            ("window = \"1240x780+5\"", "window cannot be"),
            ("window = \"0x780\"", "window cannot be"),
        ] {
            let e = Config::parse(text).unwrap_err();
            assert!(e.contains(want), "{text:?} gave {e:?}");
        }
    }
}
