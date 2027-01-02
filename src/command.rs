use std::collections::BTreeMap;

use alacritty_terminal::grid::Scroll;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::config::PINS;
use crate::ui::icon;

#[derive(Debug, Clone, Copy)]
pub enum Command {
    /// Where new terminals open, see the settings.
    NewTab,
    /// Like the one in use: the same shell in the same folder.
    CopyTab,
    /// Lists the shells.
    OtherShell,
    /// One of them.
    NewTabWith(usize),
    NewWindow,
    Close,
    NextTab,
    PreviousTab,
    Tab(usize),
    Split,
    SplitDown,
    OtherPane,
    Zoomed,
    /// What is typed goes to every pane of the tab.
    Together,
    /// The nearest pane in this direction, to the right and down.
    PaneAt(i32, i32),
    /// The tab goes on without a window.
    Detach,
    /// Lists the tabs that do.
    Sessions,
    /// One of them.
    Session(usize),
    Find,
    Select,
    Links,
    /// One of the links that the palette lists.
    Link(usize),
    /// One of the branches that the palette lists.
    Branch(usize),
    /// One of the agents or their sessions that the palette lists.
    Agent(usize),
    /// One of the sessions of another computer that the palette lists.
    Join(usize),
    MovePreview,
    /// Shows what the agent in this pane has changed.
    Changes,
    Palette,
    Save,
    /// One of the commands that the user has saved.
    Saved(usize),
    Ask,
    /// An agent with a local model, from the list.
    Local(usize),
    Settings,
    Sidebar,
    /// Only the terminal, without anything around it.
    Zen,
    /// The windows stay in front of those of other programs, or not any more.
    PinToTop,
    /// Shows all tabs at once.
    Overview,
    /// Opens the folder that is pinned here.
    OpenPin(usize),
    /// Pins the tab in use, or takes its pin away.
    Pin,
    /// Opens the git menu.
    Git,
    Suggest,
    Record,
    Copy,
    Paste,
    CopyOutput,
    Rerun,
    Collapse,
    Zoom(f32),
    Scroll(Scroll),
}

pub type Keys = BTreeMap<String, String>;

struct Listed {
    icon: char,
    name: &'static str,
    id: &'static str,
    key: &'static str,
    command: Command,
}

const fn listed(icon: char, name: &'static str, id: &'static str, key: &'static str, command: Command) -> Listed {
    Listed { icon, name, id, key, command }
}

const LISTED: [Listed; 37] = [
    listed(icon::ADD, "New tab", "new-default-tab", "T", Command::NewTab),
    listed(icon::ADD, "New tab in this folder", "new-tab", "T", Command::CopyTab),
    listed(icon::ADD, "New tab with another shell", "other-shell", "Y", Command::OtherShell),
    listed(icon::WINDOW, "New window", "new-window", "N", Command::NewWindow),
    listed(icon::SPLIT, "Split pane to the right", "split", "D", Command::Split),
    listed(icon::SPLIT, "Split pane down", "split-down", "S", Command::SplitDown),
    listed(icon::SPLIT, "Go to the next pane", "other-pane", "J", Command::OtherPane),
    listed(icon::MAXIMIZE, "Show only this pane, or all", "zoom-pane", "Z", Command::Zoomed),
    listed(icon::SPLIT, "Type in all panes of this tab, or only one", "type-in-all", "X", Command::Together),
    listed(icon::MINIMIZE, "Detach this tab, it goes on in the background", "detach", "H", Command::Detach),
    listed(icon::TAB, "Attach a detached session", "sessions", "U", Command::Sessions),
    listed(icon::SEARCH, "Search in the output", "find", "F", Command::Find),
    listed(icon::COPY, "Select with the keys, as in vi", "select", "F10", Command::Select),
    listed(icon::WINDOW, "Look at a link or file on the screen", "links", "L", Command::Links),
    listed(icon::TAB, "Move the preview to a tab, or back", "move-preview", "P", Command::MovePreview),
    listed(icon::FILE, "See what the agent changed", "changes", "A", Command::Changes),
    listed(icon::CLOSE, "Close pane, preview or tab", "close", "W", Command::Close),
    listed(icon::SETTINGS, "Settings", "settings", ",", Command::Settings),
    listed(icon::SIDEBAR, "Open or close the sidebar", "sidebar", "B", Command::Sidebar),
    listed(icon::MAXIMIZE, "Zen mode: only the terminal, or everything", "zen", "Q", Command::Zen),
    listed(icon::PIN, "Pin to top: stay in front of other windows, or not", "pin-to-top", "F11", Command::PinToTop),
    listed(icon::TAB, "See all tabs at once", "overview", "`", Command::Overview),
    listed(icon::PIN, "Pin this tab, or unpin it", "pin", "I", Command::Pin),
    listed(icon::BRANCH, "Git: commit, push, pull, branches", "git", "G", Command::Git),
    listed(icon::SEARCH, "Suggest commands and files", "suggest", "Space", Command::Suggest),
    listed(icon::WINDOW, "Start or stop recording", "record", "M", Command::Record),
    listed(icon::COPY, "Copy output of command", "copy-output", "O", Command::CopyOutput),
    listed(icon::REPLAY, "Type command again", "type-again", "R", Command::Rerun),
    listed(icon::COLLAPSE, "Hide or show output of command", "hide-output", "E", Command::Collapse),
    listed(icon::COPY, "Copy", "copy", "C", Command::Copy),
    listed(icon::PASTE, "Paste", "paste", "V", Command::Paste),
    listed(icon::ZOOM_IN, "Larger text", "larger", "+", Command::Zoom(1.0)),
    listed(icon::ZOOM_OUT, "Smaller text", "smaller", "-", Command::Zoom(-1.0)),
    listed(icon::SEARCH, "Normal text size", "normal-size", "0", Command::Zoom(0.0)),
    listed(icon::ADD, "Save a command, with blanks to fill in", "save-command", "F9", Command::Save),
    listed(icon::ROBOT, "Ask a local model for a command", "ask-model", "F8", Command::Ask),
    listed(icon::SEARCH, "Command palette", "palette", "K", Command::Palette),
];

const MAC: bool = cfg!(target_os = "macos");

pub fn count() -> usize {
    LISTED.len()
}

pub fn name(i: usize) -> &'static str {
    LISTED[i].name
}

pub fn id(i: usize) -> &'static str {
    LISTED[i].id
}

pub fn ids() -> Vec<&'static str> {
    LISTED.iter().map(|l| l.id).collect()
}

/// Commands that are gone may still be in the settings of someone.
const GONE: [&str; 2] = ["previous-command", "next-command"];

pub fn exists(id: &str) -> bool {
    GONE.contains(&id) || LISTED.iter().any(|l| l.id == id)
}

pub fn chord(i: usize, keys: &Keys) -> String {
    let Listed { id, key, .. } = LISTED[i];
    if let Some(chord) = keys.get(id).and_then(|c| normalize(c)) {
        return chord;
    }
    let letter = key.chars().all(char::is_alphabetic);
    match (MAC, letter) {
        // Cmd+Space is Spotlight.
        _ if key == "Space" => "Ctrl+Space".into(),
        // The same letter twice: with Ctrl it is the usual folder, with Alt that of the tab in use.
        // The keys next to Cmd+Tab, but macOS has Cmd+` for windows and Cmd+Q to quit.
        _ if key == "`" => "Ctrl+`".into(),
        (true, _) if id == "zen" => "Shift+Cmd+Z".into(),
        (true, _) if id == "new-tab" => "Shift+Cmd+T".into(),
        (false, _) if id == "new-tab" => "Alt+T".into(),
        (false, _) if id == "new-default-tab" => "Ctrl+T".into(),
        (true, _) => format!("Cmd+{key}"),
        (false, true) => format!("Ctrl+Shift+{key}"),
        (false, false) => format!("Ctrl+{key}"),
    }
}

pub fn chord_of(id: &str, keys: &Keys) -> String {
    LISTED.iter().position(|l| l.id == id).map_or(String::new(), |i| chord(i, keys))
}

pub fn by_id(id: &str) -> Option<Command> {
    LISTED.iter().find(|l| l.id == id).map(|l| l.command)
}

pub fn holder(chord: &str, keys: &Keys) -> Option<usize> {
    (0..LISTED.len()).find(|&i| self::chord(i, keys) == chord)
}

const NAMED: [&str; 24] = [
    "Up", "Down", "Left", "Right", "Home", "End", "PageUp", "PageDown", "Insert", "Delete", "Enter", "Space", "F1",
    "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
];

pub fn normalize(text: &str) -> Option<String> {
    let text = text.trim();
    let (mods, key) = match text.strip_suffix('+') {
        Some(mods) => (mods, "+"),
        None => text.rsplit_once('+').unwrap_or(("", text)),
    };
    let (mut ctrl, mut shift, mut alt, mut cmd) = (false, false, false, false);
    for name in mods.split('+').map(str::trim).filter(|m| !m.is_empty()) {
        match name.to_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "shift" => shift = true,
            "alt" | "option" => alt = true,
            "cmd" | "command" | "super" | "win" => cmd = true,
            _ => return None,
        }
    }
    let key = key.trim();
    let key = match NAMED.iter().find(|n| n.eq_ignore_ascii_case(key)) {
        Some(name) => name.to_string(),
        None if key.chars().count() == 1 => key.to_uppercase(),
        None => return None,
    };
    write(ctrl, shift, alt, cmd, &key)
}

fn write(ctrl: bool, shift: bool, alt: bool, cmd: bool, key: &str) -> Option<String> {
    let function = key.len() > 1 && key.starts_with('F');
    if !(ctrl || alt || cmd || function) {
        return None;
    }
    let shift = shift && (key.chars().count() > 1 || key.chars().all(char::is_alphabetic));
    let mods = [(ctrl, "Ctrl+"), (shift, "Shift+"), (alt, "Alt+"), (cmd, "Cmd+")];
    Some(mods.iter().filter(|m| m.0).map(|m| m.1).collect::<String>() + key)
}

pub fn pressed(key: &Key, mods: ModifiersState) -> Option<String> {
    let name = match key {
        Key::Named(named) => {
            let name = format!("{named:?}");
            let name = name.strip_prefix("Arrow").unwrap_or(&name).to_owned();
            NAMED.contains(&name.as_str()).then_some(name)?
        }
        Key::Character(c) if c == "=" => "+".into(),
        Key::Character(c) => c.to_uppercase(),
        // On some keyboards ` waits for a letter to go above.
        Key::Dead(Some(c)) => c.to_uppercase().collect(),
        _ => return None,
    };
    write(mods.control_key(), mods.shift_key(), mods.alt_key(), mods.super_key(), &name)
}

/// What tmux does with a key after Ctrl+B.
pub fn of_tmux(key: &Key) -> Option<Command> {
    Some(match key {
        Key::Named(NamedKey::ArrowLeft) => Command::PaneAt(-1, 0),
        Key::Named(NamedKey::ArrowRight) => Command::PaneAt(1, 0),
        Key::Named(NamedKey::ArrowUp) => Command::PaneAt(0, -1),
        Key::Named(NamedKey::ArrowDown) => Command::PaneAt(0, 1),
        Key::Character(c) => match c.as_str() {
            "c" => Command::CopyTab,
            "%" => Command::Split,
            "\"" => Command::SplitDown,
            "o" => Command::OtherPane,
            "z" => Command::Zoomed,
            "x" => Command::Close,
            "n" => Command::NextTab,
            "p" => Command::PreviousTab,
            "d" => Command::Detach,
            "s" => Command::Sessions,
            "[" => Command::Select,
            "]" => Command::Paste,
            digit => Command::Tab(digit.parse::<usize>().ok()?.checked_sub(1)?),
        },
        _ => return None,
    })
}

pub fn search(query: &str, tabs: &[String], keys: &Keys) -> Vec<(char, String, String, Command)> {
    let listed = (0..LISTED.len())
        .filter(|&i| !matches!(LISTED[i].command, Command::Palette))
        .map(|i| (LISTED[i].icon, LISTED[i].name.to_owned(), chord(i, keys), LISTED[i].command));
    let tabs = tabs
        .iter()
        .enumerate()
        .map(|(i, t)| (icon::TAB, format!("Go to tab {}: {t}", i + 1), String::new(), Command::Tab(i)));
    let query = query.to_lowercase();
    listed
        .chain(tabs)
        .filter(|(_, name, ..)| {
            let name = name.to_lowercase();
            query.split_whitespace().all(|word| name.contains(word))
        })
        .collect()
}

/// `base` is the key without the modifiers, which is all there is when they do not make a letter with it.
pub fn shortcut(key: &Key, base: &Key, mods: ModifiersState, keys: &Keys) -> Option<Command> {
    let (ctrl, shift) = (mods.control_key(), mods.shift_key());
    if let Some(i) = pressed(key, mods).and_then(|chord| holder(&chord, keys)) {
        return Some(LISTED[i].command);
    }
    Some(match key {
        Key::Named(NamedKey::Tab) if ctrl && shift => Command::PreviousTab,
        Key::Named(NamedKey::Tab) if ctrl => Command::NextTab,
        Key::Named(NamedKey::PageUp) if shift => Command::Scroll(Scroll::PageUp),
        Key::Named(NamedKey::PageDown) if shift => Command::Scroll(Scroll::PageDown),
        Key::Named(NamedKey::Home) if ctrl && shift => Command::Scroll(Scroll::Top),
        Key::Named(NamedKey::End) if ctrl && shift => Command::Scroll(Scroll::Bottom),
        Key::Named(NamedKey::Insert) if shift => Command::Paste,
        // Ctrl+Alt is AltGr, which makes letters on some keyboards. Those are not for ffs.
        _ if mods == ModifiersState::CONTROL | ModifiersState::ALT => {
            let digit = if MAC || !matches!(key, Key::Character(_)) { base } else { key };
            let Key::Character(c) = digit else { return None };
            Command::OpenPin(c.parse::<usize>().ok().filter(|n| (1..=PINS).contains(n))? - 1)
        }
        // As in other terminals on Windows. Elsewhere programs expect this key.
        Key::Character(c) if cfg!(windows) && mods == ModifiersState::CONTROL && c.eq_ignore_ascii_case("v") => {
            Command::Paste
        }
        _ => return None,
    })
}

/// Ctrl+C copies what is selected and otherwise belongs to the program, also when it is the key set for copy.
pub fn or_interrupt(shortcut: Option<Command>, key: &Key, mods: ModifiersState, selected: bool) -> Option<Command> {
    let ctrl_c = mods == ModifiersState::CONTROL && matches!(key, Key::Character(c) if c.eq_ignore_ascii_case("c"));
    match shortcut {
        Some(Command::Copy) if ctrl_c && !selected => None,
        // On macOS that is Cmd+C.
        None if ctrl_c && selected && !MAC => Some(Command::Copy),
        shortcut => shortcut,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: &Key, mods: ModifiersState, keys: &Keys) -> Option<Command> {
        shortcut(key, key, mods, keys)
    }

    #[test]
    fn shortcuts_leave_the_shell_its_keys() {
        let key = |c: &str| Key::Character(c.into());
        let ctrl_shift = ModifiersState::CONTROL | ModifiersState::SHIFT;
        if !MAC {
            assert!(matches!(press(&key("t"), ModifiersState::ALT, &Keys::new()), Some(Command::CopyTab)));
            assert!(press(&key("T"), ctrl_shift, &Keys::new()).is_none());
            assert!(matches!(press(&key("t"), ModifiersState::CONTROL, &Keys::new()), Some(Command::NewTab)));
            assert!(matches!(press(&key("c"), ctrl_shift, &Keys::new()), Some(Command::Copy)));
            assert!(press(&Key::Named(NamedKey::ArrowUp), ctrl_shift, &Keys::new()).is_none());
            assert!(matches!(press(&key("="), ModifiersState::CONTROL, &Keys::new()), Some(Command::Zoom(1.0))));
        }
        for c in ["c", "g", "w", "n", "r", "k", "d", "e", "o", "j", "s", "z", "f", "l", "p", "y", "b", "i"] {
            assert!(press(&key(c), ModifiersState::CONTROL, &Keys::new()).is_none(), "Ctrl+{c}");
            assert!(press(&key(c), ModifiersState::empty(), &Keys::new()).is_none(), "{c}");
        }
        let paste = press(&key("v"), ModifiersState::CONTROL, &Keys::new());
        assert_eq!(matches!(paste, Some(Command::Paste)), cfg!(windows));
        assert!(press(&Key::Named(NamedKey::ArrowUp), ModifiersState::empty(), &Keys::new()).is_none());
        assert!(press(&Key::Named(NamedKey::Tab), ModifiersState::SHIFT, &Keys::new()).is_none());
    }

    #[test]
    fn ctrl_c_only_copies_what_is_selected() {
        let c = Key::Character("c".into());
        let set = Keys::from([("copy".to_owned(), "Ctrl+C".to_owned())]);
        let copies = |keys: &Keys, mods, selected| {
            matches!(or_interrupt(press(&c, mods, keys), &c, mods, selected), Some(Command::Copy))
        };
        assert!(!copies(&Keys::new(), ModifiersState::CONTROL, false));
        assert!(!copies(&set, ModifiersState::CONTROL, false));
        assert!(copies(&set, ModifiersState::CONTROL, true));
        assert_eq!(copies(&Keys::new(), ModifiersState::CONTROL, true), !MAC);
        assert!(!copies(&Keys::new(), ModifiersState::empty(), true));
    }

    #[test]
    fn ctrl_alt_and_a_number_opens_a_pin() {
        let mods = ModifiersState::CONTROL | ModifiersState::ALT;
        let key = |c: &str| Key::Character(c.into());
        let of = |key: Key, base: &str| shortcut(&key, &self::Key::Character(base.into()), mods, &Keys::new());
        assert!(matches!(of(key("2"), "2"), Some(Command::OpenPin(1))));
        assert!(matches!(of(Key::Dead(None), "6"), Some(Command::OpenPin(5))));
        assert!(of(key("0"), "0").is_none() && of(key("7"), "7").is_none());
        // What AltGr writes on a German keyboard.
        assert_eq!(of(key("²"), "2").is_some(), MAC);
    }

    #[test]
    fn keys_of_tmux() {
        let of = |c: &str| of_tmux(&Key::Character(c.into()));
        assert!(matches!(
            (of("%"), of("\""), of("d")),
            (Some(Command::Split), Some(Command::SplitDown), Some(Command::Detach))
        ));
        assert!(matches!((of("1"), of("9")), (Some(Command::Tab(0)), Some(Command::Tab(8)))));
        assert!(of("0").is_none() && of("ü").is_none());
        assert!(matches!(of_tmux(&Key::Named(NamedKey::ArrowUp)), Some(Command::PaneAt(0, -1))));
    }

    #[test]
    fn search_matches_all_words_in_any_order() {
        let names =
            |q: &str| search(q, &["ffs · pwsh".into()], &Keys::new()).into_iter().map(|e| e.1).collect::<Vec<_>>();
        assert_eq!(names("output copy"), ["Copy output of command"]);
        assert_eq!(names("TAB 1"), ["Go to tab 1: ffs · pwsh"]);
        assert!(names("zzz").is_empty());
        assert_eq!(names("").len(), LISTED.len());
    }

    #[test]
    fn shortcuts_can_be_changed() {
        let keys = Keys::from([("new-tab".to_owned(), "shift+ctrl+n".to_owned()), ("split".into(), "alt+f5".into())]);
        let ctrl_shift = ModifiersState::CONTROL | ModifiersState::SHIFT;
        let n = Key::Character("N".into());
        assert!(matches!(press(&n, ctrl_shift, &keys), Some(Command::CopyTab)));
        assert!(matches!(press(&Key::Named(NamedKey::F5), ModifiersState::ALT, &keys), Some(Command::Split)));
        for (text, want) in [
            ("ctrl++", Some("Ctrl++")),
            ("Ctrl+Shift+,", Some("Ctrl+,")),
            ("t", None),
            ("shift+t", None),
            ("ctrl+tt", None),
            ("f5", Some("F5")),
        ] {
            assert_eq!(normalize(text).as_deref(), want, "{text}");
        }
    }
}
