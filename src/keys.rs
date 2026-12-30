use alacritty_terminal::term::TermMode;
use winit::keyboard::{Key, ModifiersState, NamedKey};

pub fn encode(key: &Key, text: Option<&str>, mods: ModifiersState, mode: TermMode) -> Option<Vec<u8>> {
    let (shift, alt, ctrl) = (mods.shift_key(), mods.alt_key(), mods.control_key());
    let m = 1 + shift as u8 + 2 * alt as u8 + 4 * ctrl as u8;
    let esc = |s: &str| Some(if alt { format!("\x1b{s}") } else { s.to_owned() }.into_bytes());
    let letter = |c: char| {
        Some(
            match m {
                1 if mode.contains(TermMode::APP_CURSOR) => format!("\x1bO{c}"),
                1 => format!("\x1b[{c}"),
                _ => format!("\x1b[1;{m}{c}"),
            }
            .into_bytes(),
        )
    };
    let tilde = |n: u8| Some(if m == 1 { format!("\x1b[{n}~") } else { format!("\x1b[{n};{m}~") }.into_bytes());
    let f1_4 = |c: char| Some(if m == 1 { format!("\x1bO{c}") } else { format!("\x1b[1;{m}{c}") }.into_bytes());

    match key {
        Key::Named(named) => match named {
            NamedKey::Enter => esc("\r"),
            NamedKey::Backspace => esc(if ctrl { "\x08" } else { "\x7f" }),
            NamedKey::Tab if shift => Some(b"\x1b[Z".to_vec()),
            NamedKey::Tab => esc("\t"),
            NamedKey::Escape => esc("\x1b"),
            NamedKey::Space => esc(if ctrl { "\0" } else { " " }),
            NamedKey::ArrowUp => letter('A'),
            NamedKey::ArrowDown => letter('B'),
            NamedKey::ArrowRight => letter('C'),
            NamedKey::ArrowLeft => letter('D'),
            NamedKey::Home => letter('H'),
            NamedKey::End => letter('F'),
            NamedKey::Insert => tilde(2),
            NamedKey::Delete => tilde(3),
            NamedKey::PageUp => tilde(5),
            NamedKey::PageDown => tilde(6),
            NamedKey::F1 => f1_4('P'),
            NamedKey::F2 => f1_4('Q'),
            NamedKey::F3 => f1_4('R'),
            NamedKey::F4 => f1_4('S'),
            NamedKey::F5 => tilde(15),
            NamedKey::F6 => tilde(17),
            NamedKey::F7 => tilde(18),
            NamedKey::F8 => tilde(19),
            NamedKey::F9 => tilde(20),
            NamedKey::F10 => tilde(21),
            NamedKey::F11 => tilde(23),
            NamedKey::F12 => tilde(24),
            _ => None,
        },
        Key::Character(s) => {
            let c = s.chars().next()?;
            // Ctrl+Alt is AltGr on Windows.
            if ctrl && !alt {
                let code = match c.to_ascii_lowercase() {
                    c @ 'a'..='z' => c as u8 - b'a' + 1,
                    '@' | '2' => 0,
                    '[' | '3' => 0x1b,
                    '\\' | '4' => 0x1c,
                    ']' | '5' => 0x1d,
                    '^' | '6' => 0x1e,
                    '_' | '/' | '-' | '7' => 0x1f,
                    '8' => 0x7f,
                    _ => return None,
                };
                return Some(vec![code]);
            }
            let typed = text.filter(|t| !t.chars().any(char::is_control)).unwrap_or(s);
            if alt && !ctrl { esc(typed) } else { Some(typed.as_bytes().to_vec()) }
        }
        _ => text.map(|t| t.as_bytes().to_vec()),
    }
}

/// What happens to a key. The numbers are those of the kitty keyboard protocol.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Press = 1,
    Repeat = 2,
    Release = 3,
}

pub struct Press<'a> {
    pub key: &'a Key,
    /// The same key without Shift, Alt and Ctrl.
    pub base: &'a Key,
    pub text: Option<&'a str>,
    pub mods: ModifiersState,
    /// The one on the right, of two.
    pub right: bool,
    pub numpad: bool,
    pub phase: Phase,
}

/// Where the number of a key goes, and how the sequence ends.
enum Code {
    Number(u32),
    Tilde(u8),
    Letter(char),
}

/// For programs that asked for the kitty keyboard protocol its sequences, for all others the usual ones.
/// https://sw.kovidgoyal.net/kitty/keyboard-protocol/
/// shortcut: Caps Lock and Num Lock are never reported, winit does not tell their state.
pub fn send(press: &Press, mode: TermMode) -> Option<Vec<u8>> {
    let Press { key, base, text, mut mods, right, numpad, phase } = *press;
    let release = phase == Phase::Release;
    let events = mode.contains(TermMode::REPORT_EVENT_TYPES);
    let all = mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC);
    if release && !events {
        return None;
    }
    let usual = |mods| encode(key, text, mods, mode);
    if !mode.intersects(TermMode::KITTY_KEYBOARD_PROTOCOL) {
        return usual(mods);
    }
    let typed = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control));
    // Ctrl+Alt is AltGr on Windows, if it types something else.
    if mods.control_key()
        && mods.alt_key()
        && typed.is_some()
        && !matches!((base, typed), (Key::Character(b), Some(t)) if b.eq_ignore_ascii_case(t))
    {
        mods -= ModifiersState::CONTROL | ModifiersState::ALT;
    }
    let types = matches!(key, Key::Character(_) | Key::Named(NamedKey::Space));
    let edits = matches!(key, Key::Named(NamedKey::Enter | NamedKey::Tab | NamedKey::Backspace));
    if !all {
        let only_shift = (mods - ModifiersState::SHIFT).is_empty();
        if edits && release {
            return None;
        }
        if !release && ((edits && mods.is_empty()) || (types && only_shift)) {
            return if types { typed.map(|t| t.as_bytes().to_vec()).or_else(|| usual(mods)) } else { usual(mods) };
        }
        if !release && !mode.contains(TermMode::DISAMBIGUATE_ESC_CODES) {
            return usual(mods);
        }
    }
    let side = |left: u32| Code::Number(left + 6 * right as u32);
    let code = match key {
        Key::Character(c) if all && numpad => match c.chars().next()? {
            c @ '0'..='9' => Code::Number(57399 + c as u32 - '0' as u32),
            c => Code::Number(57409 + "./*-+".find(c)? as u32),
        },
        Key::Character(c) => {
            let Key::Character(base) = base else { return None };
            // On a keyboard with other letters the key is named by its own.
            Code::Number(base.chars().next().or(c.chars().next())?.to_lowercase().next()? as u32)
        }
        Key::Named(named) => match named {
            NamedKey::Escape => Code::Number(27),
            NamedKey::Enter if all && numpad => Code::Number(57414),
            NamedKey::Enter => Code::Number(13),
            NamedKey::Tab => Code::Number(9),
            NamedKey::Backspace => Code::Number(127),
            NamedKey::Space => Code::Number(32),
            NamedKey::ArrowUp => Code::Letter('A'),
            NamedKey::ArrowDown => Code::Letter('B'),
            NamedKey::ArrowRight => Code::Letter('C'),
            NamedKey::ArrowLeft => Code::Letter('D'),
            NamedKey::Home => Code::Letter('H'),
            NamedKey::End => Code::Letter('F'),
            NamedKey::F1 => Code::Letter('P'),
            NamedKey::F2 => Code::Letter('Q'),
            NamedKey::F4 => Code::Letter('S'),
            NamedKey::Insert => Code::Tilde(2),
            NamedKey::Delete => Code::Tilde(3),
            NamedKey::PageUp => Code::Tilde(5),
            NamedKey::PageDown => Code::Tilde(6),
            NamedKey::F3 => Code::Tilde(13),
            NamedKey::F5 => Code::Tilde(15),
            NamedKey::F6 => Code::Tilde(17),
            NamedKey::F7 => Code::Tilde(18),
            NamedKey::F8 => Code::Tilde(19),
            NamedKey::F9 => Code::Tilde(20),
            NamedKey::F10 => Code::Tilde(21),
            NamedKey::F11 => Code::Tilde(23),
            NamedKey::F12 => Code::Tilde(24),
            NamedKey::ScrollLock => Code::Number(57359),
            NamedKey::PrintScreen => Code::Number(57361),
            NamedKey::Pause => Code::Number(57362),
            NamedKey::ContextMenu => Code::Number(57363),
            NamedKey::CapsLock if all => Code::Number(57358),
            NamedKey::NumLock if all => Code::Number(57360),
            NamedKey::Shift if all => side(57441),
            NamedKey::Control if all => side(57442),
            NamedKey::Alt if all => side(57443),
            NamedKey::Super if all => side(57444),
            _ => return None,
        },
        _ => return typed.filter(|_| !release).map(|t| t.as_bytes().to_vec()),
    };
    let held = [(mods.shift_key(), 1), (mods.alt_key(), 2), (mods.control_key(), 4), (mods.super_key(), 8)];
    let mut held = (1 + held.iter().filter(|h| h.0).map(|h| h.1).sum::<u32>()).to_string();
    if events && phase != Phase::Press {
        held += &format!(":{}", phase as u8);
    }
    let plain = held == "1";
    Some(
        match code {
            Code::Letter(c) if plain => format!("\x1b[{c}"),
            Code::Letter(c) => format!("\x1b[1;{held}{c}"),
            Code::Tilde(n) if plain => format!("\x1b[{n}~"),
            Code::Tilde(n) => format!("\x1b[{n};{held}~"),
            Code::Number(n) => {
                let mut number = n.to_string();
                if let Key::Character(c) = key
                    && mods.shift_key()
                    && mode.contains(TermMode::REPORT_ALTERNATE_KEYS)
                    && let Some(shifted) = c.chars().next().filter(|&c| c as u32 != n)
                {
                    number += &format!(":{}", shifted as u32);
                }
                let says = mode.contains(TermMode::REPORT_ASSOCIATED_TEXT) && all && !release && types;
                let text = typed.filter(|_| says && !mods.control_key() && !mods.alt_key() && !mods.super_key());
                match text.map(|t| t.chars().map(|c| (c as u32).to_string()).collect::<Vec<_>>().join(":")) {
                    Some(text) => format!("\x1b[{number};{held};{text}u"),
                    None if plain => format!("\x1b[{number}u"),
                    None => format!("\x1b[{number};{held}u"),
                }
            }
        }
        .into_bytes(),
    )
}

/// Whether a shell would run this as soon as it arrives, without waiting for Enter.
pub fn runs_at_once(text: &str, mode: TermMode) -> bool {
    text.contains(['\n', '\r']) && !mode.intersects(TermMode::BRACKETED_PASTE | TermMode::ALT_SCREEN)
}

pub fn mouse(
    button: u8,
    pressed: bool,
    moved: bool,
    col: usize,
    line: usize,
    mods: ModifiersState,
    mode: TermMode,
) -> Option<Vec<u8>> {
    let code = button + 32 * moved as u8 + 8 * mods.alt_key() as u8 + 16 * mods.control_key() as u8;
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if pressed { 'M' } else { 'm' };
        return Some(format!("\x1b[<{code};{};{}{end}", col + 1, line + 1).into_bytes());
    }
    // The legacy encoding has no release button.
    let code = if pressed { code } else { code | 3 };
    let byte = |n: usize| u8::try_from(n + 33).ok();
    Some(vec![0x1b, b'[', b'M', 32 + code, byte(col)?, byte(line)?])
}

pub fn paste(text: &str, mode: TermMode) -> Vec<u8> {
    if mode.contains(TermMode::BRACKETED_PASTE) {
        // Strip escapes so pasted text cannot end bracketed paste.
        let clean: String = text.chars().filter(|c| *c != '\x1b' && *c != '\x03').collect();
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: ModifiersState = ModifiersState::empty();

    fn named(k: NamedKey, mods: ModifiersState, mode: TermMode) -> Vec<u8> {
        encode(&Key::Named(k), None, mods, mode).unwrap()
    }

    fn typed(c: &str, mods: ModifiersState) -> Option<Vec<u8>> {
        encode(&Key::Character(c.into()), Some(c), mods, TermMode::NONE)
    }

    #[test]
    fn named_keys() {
        assert_eq!(named(NamedKey::ArrowUp, NONE, TermMode::NONE), b"\x1b[A");
        assert_eq!(named(NamedKey::ArrowUp, NONE, TermMode::APP_CURSOR), b"\x1bOA");
        assert_eq!(named(NamedKey::ArrowLeft, ModifiersState::CONTROL, TermMode::APP_CURSOR), b"\x1b[1;5D");
        assert_eq!(named(NamedKey::Delete, ModifiersState::SHIFT, TermMode::NONE), b"\x1b[3;2~");
        assert_eq!(named(NamedKey::Backspace, ModifiersState::CONTROL, TermMode::NONE), b"\x08");
        assert_eq!(named(NamedKey::Tab, ModifiersState::SHIFT, TermMode::NONE), b"\x1b[Z");
    }

    #[test]
    fn characters() {
        assert_eq!(typed("c", ModifiersState::CONTROL).unwrap(), [3]);
        assert_eq!(typed("C", ModifiersState::CONTROL).unwrap(), [3]);
        assert_eq!(typed("b", ModifiersState::ALT).unwrap(), b"\x1bb");
        assert_eq!(typed("€", ModifiersState::CONTROL | ModifiersState::ALT).unwrap(), "€".as_bytes());
        assert_eq!(typed(";", ModifiersState::CONTROL), None);
    }

    #[test]
    fn keys_of_the_kitty_protocol() {
        let (one, two, all) = (
            TermMode::DISAMBIGUATE_ESC_CODES,
            TermMode::DISAMBIGUATE_ESC_CODES | TermMode::REPORT_EVENT_TYPES,
            TermMode::KITTY_KEYBOARD_PROTOCOL,
        );
        let (shift, ctrl, alt) = (ModifiersState::SHIFT, ModifiersState::CONTROL, ModifiersState::ALT);
        let press = |key: Key, base: &str, text: Option<&str>, mods, mode, phase| {
            let base = if base.is_empty() { key.clone() } else { Key::Character(base.into()) };
            let press = Press { key: &key, base: &base, text, mods, right: false, numpad: false, phase };
            send(&press, mode).map(|bytes| String::from_utf8(bytes).unwrap())
        };
        let named = |key, mods, mode| press(Key::Named(key), "", None, mods, mode, Phase::Press).unwrap();
        let typed =
            |c: &str, base, text, mods, mode| press(Key::Character(c.into()), base, text, mods, mode, Phase::Press);
        // What could not be told apart before.
        assert_eq!(named(NamedKey::Enter, NONE, one), "\r");
        assert_eq!(named(NamedKey::Enter, shift, one), "\x1b[13;2u");
        assert_eq!(named(NamedKey::Tab, NONE, one), "\t");
        assert_eq!(typed("i", "i", None, ctrl, one).unwrap(), "\x1b[105;5u");
        assert_eq!(typed("I", "i", None, ctrl | shift, one).unwrap(), "\x1b[105;6u");
        assert_eq!(named(NamedKey::Escape, NONE, one), "\x1b[27u");
        // Text stays text.
        assert_eq!(typed("A", "a", Some("A"), shift, one).unwrap(), "A");
        assert_eq!(typed("€", "e", Some("€"), ctrl | alt, one).unwrap(), "€");
        assert_eq!(typed("a", "a", Some("a"), alt, one).unwrap(), "\x1b[97;3u");
        assert_eq!(named(NamedKey::ArrowUp, NONE, one | TermMode::APP_CURSOR), "\x1b[A");
        assert_eq!(named(NamedKey::F3, ctrl, one), "\x1b[13;5~");
        // Letting go is only said if the program wants to know.
        let up = |key: Key, mode| press(key, "", None, NONE, mode, Phase::Release);
        assert_eq!(up(Key::Character("a".into()), two).unwrap(), "\x1b[97;1:3u");
        assert_eq!(up(Key::Named(NamedKey::Enter), two), None);
        assert_eq!(up(Key::Character("a".into()), one), None);
        assert_eq!(up(Key::Character("a".into()), TermMode::NONE), None);
        assert_eq!(typed("A", "a", Some("A"), shift, all).unwrap(), "\x1b[97:65;2;65u");
        assert_eq!(named(NamedKey::Shift, shift, all), "\x1b[57441;2u");
        // Without the protocol nothing changes.
        assert_eq!(named(NamedKey::Enter, shift, TermMode::NONE), "\r");
    }

    #[test]
    fn a_paste_that_runs_by_itself() {
        assert!(runs_at_once("a\nb", TermMode::NONE) && runs_at_once("rm x\r\n", TermMode::NONE));
        assert!(!runs_at_once("a", TermMode::NONE));
        assert!(!runs_at_once("a\nb", TermMode::BRACKETED_PASTE));
        assert!(!runs_at_once("a\nb", TermMode::ALT_SCREEN), "an editor takes the lines as text");
    }

    #[test]
    fn mouse_reports() {
        assert_eq!(mouse(0, true, false, 4, 9, NONE, TermMode::SGR_MOUSE).unwrap(), b"\x1b[<0;5;10M");
        assert_eq!(mouse(0, false, false, 4, 9, NONE, TermMode::SGR_MOUSE).unwrap(), b"\x1b[<0;5;10m");
        assert_eq!(mouse(0, true, false, 0, 0, NONE, TermMode::NONE).unwrap(), b"\x1b[M !!");
        assert_eq!(mouse(0, true, false, 300, 0, NONE, TermMode::NONE), None);
    }

    #[test]
    fn paste_cannot_escape_its_brackets() {
        let evil = paste("a\x1b[201~rm -rf", TermMode::BRACKETED_PASTE);
        assert_eq!(evil, b"\x1b[200~a[201~rm -rf\x1b[201~");
        assert_eq!(paste("a\r\nb\nc", TermMode::NONE), b"a\rb\rc");
    }
}
