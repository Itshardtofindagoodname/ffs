use crate::complete::{Item, Kind};
use crate::config::{Notch, PINS, TabPlace, TabPlaces, TabStyle, TabWidth, Tabs};
use crate::font::UiFont::{Medium, Mono, MonoBold, SemiBold};
use crate::fx::{ease_in_out, ease_out};
use crate::gpu::{Frame, Rect};
use crate::motion::Id;
use crate::panes::Bar;
use crate::search::Search;
use crate::theme::{Rgb, Theme, Ui, mix};

pub const HEADER: f32 = 46.0;
/// The height of tabs at the bottom, and the width of those at the side.
const TAB_ROW: f32 = 44.0;
const TAB_SIDE: f32 = 212.0;
const PIN_TILE: f32 = 54.0;
/// Below this width there is no sidebar.
pub const NARROW: f32 = 680.0;
/// Around all panes, and around each of them.
const MARGIN: f32 = 4.0;
const GAP: f32 = 4.0;
pub const RADIUS: f32 = 12.0;
/// The top line of a pane.
pub const PANE_HEAD: f32 = 40.0;
/// Around the input box, inside of it, and between it and the output.
pub const BOX_EDGE: f32 = 10.0;
pub const BOX_INSIDE: f32 = 12.0;
pub const BOX_GAP: f32 = 12.0;

/// How long movements take, in seconds.
const QUICK: f32 = 0.12;
const SMOOTH: f32 = 0.22;

pub mod icon {
    pub const SETTINGS: char = '\u{e8b8}';
    pub const ADD: char = '\u{e145}';
    pub const SEARCH: char = '\u{ef7a}';
    pub const SPLIT: char = '\u{f674}';
    pub const MINIMIZE: char = '\u{e15b}';
    pub const MAXIMIZE: char = '\u{e3c6}';
    pub const RESTORE: char = '\u{e3e0}';
    pub const CLOSE: char = '\u{e5cd}';
    pub const COPY: char = '\u{e14d}';
    pub const PASTE: char = '\u{e14f}';
    pub const REPLAY: char = '\u{e042}';
    pub const COLLAPSE: char = '\u{e5d6}';
    pub const UP: char = '\u{e316}';
    pub const DOWN: char = '\u{e313}';
    pub const TAB: char = '\u{e8d8}';
    pub const WINDOW: char = '\u{e89e}';
    pub const ZOOM_IN: char = '\u{e8ff}';
    pub const ZOOM_OUT: char = '\u{e900}';
    pub const SIDEBAR: char = '\u{f10aa}';
    pub const BRANCH: char = '\u{f062c}';
    pub const SHELL: char = '\u{f07b7}';
    pub const PAGE: char = '\u{f09ee}';
    pub const PIN: char = '\u{f0403}';
    pub const PHONE: char = '\u{f011c}';
    pub const LAPTOP: char = '\u{f0322}';
    pub const FOLDER: char = '\u{f024b}';
    pub const FILE: char = '\u{f0214}';
    pub const AGENT: char = '\u{f06a9}';
    pub const PLAY: char = '\u{f040a}';
    pub const UNPIN: char = '\u{f0404}';
    pub const CHECK: char = '\u{f012c}';
    pub const COMMIT: char = '\u{f0718}';
    pub const MERGE: char = '\u{f062d}';
    pub const REQUEST: char = '\u{f04c2}';
    pub const PUSH: char = '\u{f0552}';
    pub const PULL: char = '\u{f01da}';
    pub const FETCH: char = '\u{f04e6}';
    pub const HISTORY: char = '\u{f02da}';
    pub const STASH: char = '\u{f003c}';
    pub const UNDO: char = '\u{f054c}';
    pub const DELETE: char = '\u{f01b4}';
    pub const REFRESH: char = '\u{f0450}';
    pub const ROBOT: char = '\u{f06a9}';
    /// The space between a rounded corner and the two lines it joins: at the top left of a square, the top right, the
    /// bottom left and the bottom right.
    pub const CORNERS: [char; 4] = ['\u{f8fa}', '\u{f8fb}', '\u{f8fc}', '\u{f8fd}'];
    /// Of the logo, see `font`.
    pub const SMILE: char = '\u{f8fe}';
    pub const OS: char = if cfg!(windows) {
        '\u{f088}'
    } else if cfg!(target_os = "macos") {
        '\u{e320}'
    } else {
        '\u{e875}'
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Tab(usize),
    CloseTab(usize),
    /// The tab of a pin.
    Pin(usize),
    PinTab(usize),
    /// Whether a new phone may connect.
    Newcomer(bool),
    NewTab,
    OtherShell,
    Update,
    Palette,
    Split,
    Minimize,
    Maximize,
    CloseWindow,
    MoveWindow,
    Pane(usize),
    /// Its top line, to drag it.
    PaneHead(usize),
    ClosePane(usize),
    Block(usize, u32),
    Entry(usize),
    Suggestion(usize),
    /// A tab among all of them.
    Overview(usize),
    Dismiss,
    Nothing,
    Settings,
    Sidebar,
    Panel,
    ClosePanel,
    Page(usize),
    Row(usize, usize),
    Slide(usize),
    /// The line between two panes.
    Bar(usize),
    Show(Show),
    Find(Find),
    /// The branch of a pane.
    Git(usize),
    /// An entry of the open menu.
    Menu(usize),
    Form(crate::form::Part),
    /// Asks the server for new branches, for the open list.
    Refresh,
}

/// In the preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Show {
    Area,
    Back,
    Reload,
    Outside,
    Move,
    Close,
    Link(usize),
    /// The scrollbar at the right.
    Down,
    /// The one at the bottom.
    Across,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Find {
    Case,
    Regex,
    Up,
    Down,
    Close,
}

pub struct Tab {
    pub label: String,
    /// Below the label, when the tabs are at the side.
    pub about: String,
    /// More lines below that.
    pub more: Vec<String>,
    pub icon: char,
    pub dot: Option<Rgb>,
    /// Then its pin is shown instead.
    pub pinned: bool,
}

/// What a pin can show instead of its first letter, from Material Design Icons in the bundled Nerd Fonts symbols.
pub const PIN_ICONS: [(&str, char); 35] = [
    ("folder", '\u{f024b}'),
    ("home", '\u{f02dc}'),
    ("code", '\u{f0169}'),
    ("console", '\u{f07b7}'),
    ("git", '\u{f02a2}'),
    ("branch", '\u{f062c}'),
    ("bug", '\u{f00e4}'),
    ("rocket", '\u{f14de}'),
    ("flask", '\u{f0093}'),
    ("cube", '\u{f01a6}'),
    ("database", '\u{f01bc}'),
    ("server", '\u{f048b}'),
    ("cloud", '\u{f015f}'),
    ("web", '\u{f059f}'),
    ("robot", '\u{f06a9}'),
    ("brain", '\u{f09d1}'),
    ("cog", '\u{f0493}'),
    ("wrench", '\u{f05b7}'),
    ("book", '\u{f14f7}'),
    ("document", '\u{f0219}'),
    ("notebook", '\u{f082e}'),
    ("school", '\u{f0474}'),
    ("briefcase", '\u{f00d6}'),
    ("chart", '\u{f0128}'),
    ("image", '\u{f02e9}'),
    ("music", '\u{f075a}'),
    ("movie", '\u{f0fce}'),
    ("game", '\u{f0297}'),
    ("palette", '\u{f03d8}'),
    ("heart", '\u{f02d1}'),
    ("star", '\u{f04ce}'),
    ("flash", '\u{f0241}'),
    ("fire", '\u{f0238}'),
    ("coffee", '\u{f0176}'),
    ("leaf", '\u{f032a}'),
];

pub fn pin_icon(name: &str) -> Option<char> {
    PIN_ICONS.iter().find(|i| i.0 == name).map(|i| i.1)
}

pub fn first_letter(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).unwrap_or('/').to_uppercase().to_string()
}

/// A folder that keeps its place above the tabs.
pub struct Pin {
    pub name: String,
    /// Without one it is the first letter.
    pub icon: Option<char>,
    pub color: Rgb,
    /// Its tab, if it is open.
    pub tab: Option<usize>,
}

pub struct PaneHead {
    pub index: usize,
    pub area: Rect,
    /// Where its text starts.
    pub left: f32,
    pub shell: String,
    pub folder: String,
    pub branch: Option<String>,
    pub took: Option<String>,
    pub focused: bool,
    pub alert: bool,
    /// Where its first line is.
    pub top: f32,
    /// Its output, while there is none.
    pub empty: Option<Rect>,
    /// The phone that sets its size.
    pub phone: Option<String>,
    /// The computers that work in it too.
    pub guests: String,
}

pub struct Palette {
    pub hint: &'static str,
    pub query: String,
    pub selected: usize,
    pub entries: Vec<(char, String, String)>,
    /// Whether the server is being asked for more, if it can be.
    pub refresh: Option<bool>,
}

pub struct View {
    pub scale: f32,
    /// Outside while something covers the window.
    pub mouse: (f32, f32),
    pub maximized: bool,
    pub split: bool,
    pub bars: Vec<Bar>,
    /// What the mouse drags, and where it would go.
    pub held: Option<(String, Option<Rect>)>,
    /// Address of the link under the mouse.
    pub link: Option<String>,
    pub tabs: Vec<Tab>,
    pub pins: Vec<Pin>,
    /// A phone that wants in, and the digits it shows.
    pub newcomer: Option<(String, String)>,
    pub tabs_at: TabPlace,
    pub notch: Notch,
    /// 1.0 is the usual size.
    pub notch_size: f32,
    pub look: Tabs,
    pub active: usize,
    pub panes: Vec<PaneHead>,
    pub palette_keys: String,
    /// What an empty pane suggests, with the keys for it.
    pub hints: [(&'static str, String); 4],
    /// A newer version.
    pub update: Option<String>,
    pub palette: Option<Palette>,
    pub notice: Option<(String, bool)>,
}

pub fn contains([x, y, w, h]: Rect, (px, py): (f32, f32)) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}

/// How much the mouse is over something, from 0 to 1.
pub fn hover(frame: &mut Frame, action: Action, rect: Rect, mouse: (f32, f32)) -> f32 {
    frame.motion.to(Id::Hover(action), contains(rect, mouse) as u8 as f32, QUICK)
}

/// Follows a rectangle to its next place.
pub fn follow(frame: &mut Frame, name: &'static str, rect: Rect) -> Rect {
    std::array::from_fn(|i| frame.motion.to(Id::Part(name, i), rect[i], SMOOTH))
}

/// The size of every icon in a button, a list or a line of text.
pub const ICON: f32 = 13.0;

/// An icon that can be clicked.
#[allow(clippy::too_many_arguments)]
pub fn button(
    frame: &mut Frame,
    icon: char,
    rect: Rect,
    action: Action,
    mouse: (f32, f32),
    (theme, ui, s): (&Theme, &Ui, f32),
    hits: &mut Vec<(Rect, Action)>,
) {
    let over = hover(frame, action, rect, mouse);
    let closes = matches!(action, Action::CloseWindow | Action::CloseTab(_) | Action::ClosePane(_));
    let (veil, amount, strong) = if closes { (ui.danger, 0.18, ui.danger) } else { (theme.fg, 0.09, theme.fg) };
    let [x, y, w, h] = rect;
    frame.veil(rect, (w.min(h) * 0.28).round(), veil, amount * over);
    frame.icon(icon, x + w / 2.0, y + h / 2.0, ICON * s, mix(ui.muted, strong, over));
    hits.push((rect, action));
}

/// Every key of a shortcut on a cap of its own, up to `right`. Returns where they start.
pub fn keycaps(frame: &mut Frame, keys: &str, (right, mid): (f32, f32), (theme, ui, s): (&Theme, &Ui, f32)) -> f32 {
    let u = |v: f32| (v * s).round();
    // The last key can be a plus.
    let (rest, plus) = keys.strip_suffix("++").map_or((keys, false), |rest| (rest, true));
    let all: Vec<&str> = rest.split('+').filter(|k| !k.is_empty()).chain(plus.then_some("+")).collect();
    let mut x = right;
    for key in all.into_iter().rev() {
        let text_w = frame.label_width(key, Medium, 11.0 * s);
        let w = (text_w + u(10.0)).max(u(19.0)).round();
        x -= w;
        frame.veil([x, mid - u(9.5), w, u(19.0)], 5.0 * s, theme.fg, 0.07);
        frame.label(key, (x + (w - text_w) / 2.0, mid), Medium, 11.0 * s, ui.muted, f32::MAX);
        x -= u(3.0);
    }
    x
}

/// A pane without the space around it.
pub fn sheet([x, y, w, h]: Rect, s: f32) -> Rect {
    let gap = (GAP * s).round();
    [x + gap, y + gap, (w - 2.0 * gap).max(0.0), (h - 2.0 * gap).max(0.0)]
}

/// Lays a pane on the frame of the window.
pub fn lay_sheet(frame: &mut Frame, area: Rect, color: Rgb, active: bool, theme: &Theme, ui: &Ui, s: f32) {
    let rect = sheet(area, s);
    let [x, y, w, h] = rect;
    let radius = RADIUS * s;
    if frame.flat {
        let strength = if frame.solid() { 1.0 } else { 0.35 };
        return frame.pad(rect, 0.0, 0.0, color, strength);
    }
    if theme.is_glass() {
        let light = if theme.is_light() { [255; 3] } else { mix([255; 3], theme.accent, 0.15) };
        frame.pad(rect, radius, 0.0, color, 0.3);
        return frame.glass(rect, radius, 2.0 * s, light);
    }
    if !frame.solid() {
        frame.pad(rect, radius, 0.0, color, 0.35);
        return frame.outline(rect, radius, 1.0, ui.line);
    }
    let strength = if active { 0.1 } else { 0.05 };
    frame.pad([x, y + 5.0 * s, w, h], radius, 10.0 * s, [0; 3], strength);
    frame.pad([x, y + s, w, h], radius, 1.5 * s, [0; 3], strength);
    frame.pad(rect, radius, 0.0, color, 1.0);
    // Light catches the edge of dark sheets, light ones have their shadow.
    if !theme.is_light() {
        frame.outline(rect, radius, s.round().max(1.0), mix(color, theme.fg, 0.07));
    }
}

/// The logo. `wink` goes from two open eyes to one.
fn face(frame: &mut Frame, (x, y): (f32, f32), size: f32, wink: f32, back: Rgb, ink: Rgb) {
    let k = size / 64.0;
    let part = |x0: f32, y0: f32, w: f32, h: f32| [x + x0 * k, y + y0 * k, w * k, h * k];
    let way = |from: f32, to: f32| from + (to - from) * wink;
    frame.fill([x, y, size, size], 15.0 * k, back);
    frame.fill(part(16.0, 12.0, 8.0, 16.0), 0.0, ink);
    frame.fill(part(way(40.0, 40.0), way(12.0, 20.0), way(8.0, 12.0), way(16.0, 8.0)), 0.0, ink);
    frame.icon(icon::SMILE, x + 32.0 * k, y + 44.5 * k, size, ink);
}

pub fn draw(frame: &mut Frame, view: &View, theme: &Theme) -> Vec<(Rect, Action)> {
    let ui = theme.ui();
    let mut hits = Vec::new();
    for pane in &view.panes {
        hits.push((pane.area, Action::Pane(pane.index)));
        if let Some(area) = pane.empty {
            welcome(frame, view, pane.index, area, theme, &ui);
        }
        if view.tabs_at != TabPlace::Hidden {
            pane_head(frame, view, pane, theme, &ui, &mut hits);
        } else if pane.area[1] <= 0.0 {
            // The empty space above the text moves the window.
            hits.push(([pane.area[0], 0.0, pane.area[2], pane.top], Action::MoveWindow));
        }
    }
    hits
}

/// The logo and a few things to begin with, while a pane is empty.
fn welcome(frame: &mut Frame, view: &View, pane: usize, [x, y, w, h]: Rect, theme: &Theme, ui: &Ui) {
    const FACE: f32 = 60.0;
    const ROW: f32 = 32.0;
    let s = view.scale;
    let u = |v: f32| (v * s).round();
    let (wide, tall) = (u(268.0), u(FACE + 32.0 + 4.0 * ROW));
    if w < wide + u(40.0) || h < tall + u(24.0) {
        return;
    }
    let from = frame.above();
    let (left, top) = ((x + (w - wide) / 2.0).round(), (y + (h - tall) / 2.0).round());
    // It looks at you for a moment, then it winks.
    let since = frame.motion.arrive(Id::Part("wink", pane), 1.5);
    let wink = ease_in_out(((since - 0.72) / 0.12).clamp(0.0, 1.0));
    let at = ((x + (w - u(FACE)) / 2.0).round(), top);
    frame.fade([at.0, at.1 + u(8.0), u(FACE), u(FACE)], 14.0 * s, 14.0 * s, [0; 3], 40);
    face(frame, at, u(FACE), wink, theme.accent, ui.on_accent);
    for (i, (name, keys)) in view.hints.iter().enumerate() {
        let mid = top + u(FACE + 32.0 + ROW / 2.0) + i as f32 * u(ROW);
        frame.label(name, (left, mid), Medium, 13.0 * s, ui.muted, f32::MAX);
        keycaps(frame, keys, (left + wide, mid), (theme, ui, s));
    }
    let part = frame.motion.arrive(Id::Part("welcome", pane), 0.4);
    frame.arrive(from, ease_out(part), (0.0, 10.0 * s));
}

/// The lines between the panes, and everything around them.
pub fn draw_frame(frame: &mut Frame, view: &View, theme: &Theme, hits: &mut Vec<(Rect, Action)>) {
    let ui = theme.ui();
    let s = view.scale;
    for (i, bar) in view.bars.iter().enumerate() {
        let near = ((GAP + 1.0) * s).round();
        let [x, y, w, h] = bar.line;
        let grab = if bar.down { [x, y - near, w, h + 2.0 * near] } else { [x - near, y, w + 2.0 * near, h] };
        let over = hover(frame, Action::Bar(i), grab, view.mouse);
        // Only a handle, that says that it can be dragged.
        let (long, wide) = (((36.0 + 20.0 * over) * s).round(), (4.0 * s).round());
        let handle = if bar.down {
            [x + (w - long) / 2.0, y + (1.0 - wide) / 2.0, long, wide]
        } else {
            [x + (1.0 - wide) / 2.0, y + (h - long) / 2.0, wide, long]
        };
        frame.veil(handle, wide / 2.0, theme.fg, 0.18 + 0.5 * over);
        hits.push((grab, Action::Bar(i)));
    }
    if view.tabs_at == TabPlace::Hidden {
        zen(frame, view, theme, &ui, hits);
    } else {
        title_bar(frame, view, theme, &ui, hits);
    }
    if let Some((label, place)) = &view.held {
        draw_held(frame, view, label, *place, theme, &ui);
    }
    if let Some(palette) = &view.palette {
        draw_palette(frame, view, palette, theme, &ui, hits);
    }
}

const NOTCH: f32 = 30.0;
const NOTCH_ICON: f32 = 28.0;
/// How round the notch is, and how round the edge of the window goes into it.
const NOTCH_ROUND: f32 = 10.0;
const NOTCH_FILLET: f32 = 9.0;

/// Where the pins are in zen mode, if there is a place for them. `s` is the scale of the window and of the notch.
pub fn notch(place: Notch, pins: usize, (w, h): (f32, f32), s: f32) -> Option<Rect> {
    if place == Notch::Off || pins == 0 {
        return None;
    }
    let (wide, tall) = (((NOTCH_ICON * pins as f32 + 12.0) * s).round(), (NOTCH * s).round());
    let x = match place {
        Notch::TopLeft | Notch::BottomLeft => 0.0,
        Notch::TopMiddle | Notch::BottomMiddle => ((w - wide) / 2.0).round(),
        _ => w - wide,
    };
    Some([x, if place.is_below() { h - tall } else { 0.0 }, wide, tall])
}

/// What is left of the window in zen mode: the notch, a dot for every tab, and messages.
fn zen(frame: &mut Frame, view: &View, theme: &Theme, ui: &Ui, hits: &mut Vec<(Rect, Action)>) {
    let s = view.scale;
    let u = |v: f32| (v * s).round();
    let (width, height) = frame.size;
    if let Some(rect) = notch(view.notch, view.pins.len(), frame.size, s * view.notch_size) {
        let n = |v: f32| (v * s * view.notch_size).round();
        let [x, y, w, h] = rect;
        let (below, line) = (view.notch.is_below(), s.round().max(1.0));
        let (round, fillet) = (n(NOTCH_ROUND), n(NOTCH_FILLET));
        let edge = mix(theme.bg, theme.accent, 0.4);
        // It goes on outside of the window, so its line runs straight into the edges it touches.
        let top = if below { y } else { y - round };
        let left = if x > 0.0 { x } else { x - round - line };
        let right = if x + w < width { x + w } else { x + w + round + line };
        frame.fill([left - line, top - line, right - left + 2.0 * line, h + round + 2.0 * line], round + line, edge);
        frame.fill([left, top, right - left, h + round], round, theme.bg);
        let (at, out) = if below { (height - fillet / 2.0, line) } else { (fillet / 2.0, -line) };
        let corners = &icon::CORNERS[if below { 2 } else { 0 }..];
        if x + w < width {
            let mid = x + w + fillet / 2.0;
            frame.icon(corners[0], mid, at, fillet, edge);
            frame.icon(corners[0], mid - line, at + out, fillet, theme.bg);
        }
        if x > 0.0 {
            let mid = x - fillet / 2.0;
            frame.icon(corners[1], mid, at, fillet, edge);
            frame.icon(corners[1], mid + line, at + out, fillet, theme.bg);
        }
        hits.push((rect, Action::MoveWindow));
        for (i, pin) in view.pins.iter().enumerate() {
            let place = [x + n(6.0) + i as f32 * n(NOTCH_ICON), y + n(3.0), n(NOTCH_ICON), h - n(6.0)];
            let over = hover(frame, Action::Pin(i), place, view.mouse);
            let (mid, middle) = (place[0] + place[2] / 2.0, place[1] + place[3] / 2.0);
            let on = if pin.tab == Some(view.active) { 1.0 } else { 0.0 };
            let color = mix(mix(theme.fg, theme.bg, 0.25 * (1.0 - over)), pin.color, on);
            frame.veil([mid - n(12.0), middle - n(11.0), n(24.0), n(22.0)], n(6.0), theme.fg, 0.08 * over);
            frame.icon(pin.icon.unwrap_or(icon::FOLDER), mid, middle, n(ICON), color);
            if let Some(dot) = pin.tab.and_then(|tab| view.tabs.get(tab)).and_then(|tab| tab.dot) {
                frame.fill([mid + n(5.0), middle - n(9.0), n(5.0), n(5.0)], n(5.0) / 2.0, dot);
            }
            hits.push((place, Action::Pin(i)));
            if over > 0.5 {
                let text_w = frame.label_width(&pin.name, Medium, 12.0 * s).ceil().min(u(240.0));
                let w = text_w + u(20.0);
                let left = (mid - w / 2.0).clamp(u(6.0), (width - w - u(6.0)).max(u(6.0))).round();
                let top = if below { y - u(32.0) } else { y + h + u(6.0) };
                frame.float([left, top, w, u(26.0)], 7.0 * s, ui.field, ui.line, 8.0 * s);
                frame.label(&pin.name, (left + u(10.0), top + u(13.0)), Medium, 12.0 * s, theme.fg, text_w + 1.0);
            }
        }
    }

    // Pinned tabs are in the notch.
    let listed: Vec<usize> = (0..view.tabs.len()).filter(|&i| !view.tabs[i].pinned).collect();
    if listed.len() > 1 {
        let step = u(14.0).min((height - u(80.0)) / listed.len() as f32);
        // On the side where the notch is not.
        let left = matches!(view.notch, Notch::TopRight | Notch::BottomRight) && !view.pins.is_empty();
        let x = if left { u(8.0) } else { width - u(8.0) };
        let top = (height - step * listed.len() as f32) / 2.0;
        for (at, &i) in listed.iter().enumerate() {
            let place = [x - u(8.0), top + at as f32 * step, u(16.0), step];
            let over = hover(frame, Action::Tab(i), place, view.mouse);
            let on = frame.motion.to(Id::Part("dot", i), (i == view.active) as u8 as f32, SMOOTH);
            let size = (6.0 * s).min(step * 0.6);
            let tall = size + (step - size - u(2.0)).max(0.0) * on;
            let quiet = mix(theme.bg, theme.fg, 0.3 + 0.4 * over);
            let color = mix(view.tabs[i].dot.unwrap_or(quiet), theme.accent, on);
            frame.fill([x - size / 2.0, place[1] + (step - tall) / 2.0, size, tall], size / 2.0, color);
            hits.push((place, Action::Tab(i)));
        }
    }
    if view.notice.is_some() {
        island(frame, view, (u(8.0), width - u(8.0)), Some(width / 2.0), (theme, ui, s), hits);
    }
}

/// How many tabs are next to each other when all are shown, and the size of each.
pub fn overview_grid(count: usize, (w, h): (f32, f32), s: f32) -> (usize, f32, f32) {
    let (gap, name) = (OVERVIEW_GAP * s, OVERVIEW_NAME * s);
    let size = |across: usize| {
        let down = count.div_ceil(across) as f32;
        let wide = (w - gap * (across + 1) as f32) / across as f32;
        let tall = (h - gap * (down + 1.0)) / down - name;
        // Shaped like the window, and never larger than half of it.
        wide.min(tall * w / h).min(w / 2.0).max(1.0)
    };
    let across = (1..=count.max(1)).max_by(|a, b| size(*a).total_cmp(&size(*b))).unwrap_or(1);
    let wide = size(across).floor();
    (across, wide, (wide * h / w).floor())
}

const OVERVIEW_GAP: f32 = 28.0;
const OVERVIEW_NAME: f32 = 30.0;

/// The frames of all tabs. Returns where the small pictures of them go.
pub fn overview(
    frame: &mut Frame,
    view: &View,
    selected: usize,
    mouse: (f32, f32),
    theme: &Theme,
    hits: &mut Vec<(Rect, Action)>,
) -> Vec<Rect> {
    let (ui, s) = (theme.ui(), view.scale);
    let u = |v: f32| (v * s).round();
    let (width, height) = frame.size;
    let part = ease_out(frame.motion.arrive(Id::Part("overview", 0), 0.18));
    frame.veil([0.0, 0.0, width, height], 0.0, ui.desk, 0.97 * part);
    hits.push(([0.0, 0.0, width, height], Action::Dismiss));
    let (across, w, h) = overview_grid(view.tabs.len(), frame.size, s);
    let (gap, name) = (u(OVERVIEW_GAP), u(OVERVIEW_NAME));
    let down = view.tabs.len().div_ceil(across);
    let top = ((height - down as f32 * (h + name + gap) + gap) / 2.0).round();
    let mut places = Vec::new();
    for (i, tab) in view.tabs.iter().enumerate() {
        let (row, column) = (i / across, i % across);
        // The last row can have fewer.
        let here = if row + 1 == down { view.tabs.len() - row * across } else { across } as f32;
        let left = (width - here * (w + gap) + gap) / 2.0;
        let rect = [(left + column as f32 * (w + gap)).round(), top + row as f32 * (h + name + gap), w, h];
        let over = hover(frame, Action::Overview(i), rect, mouse);
        let ring = if i == selected { u(3.0) } else { s.round().max(1.0) };
        let around = |by: f32| [rect[0] - by, rect[1] - by, rect[2] + 2.0 * by, rect[3] + 2.0 * by];
        let edge = if i == selected { theme.accent } else { mix(ui.line, theme.accent, 0.6 * over) };
        frame.fade([rect[0], rect[1] + u(6.0), w, h], 10.0 * s, 14.0 * s, [0; 3], 40);
        frame.fill(around(ring), 10.0 * s + ring, edge);
        frame.fill(rect, 10.0 * s, theme.bg);
        let mid = rect[1] + h + u(18.0);
        let label_w = frame.label_width(&tab.label, SemiBold, 12.5 * s).min(w - u(24.0));
        let at = rect[0] + (w - label_w) / 2.0;
        let color = if i == selected { theme.fg } else { mix(ui.muted, theme.fg, over) };
        frame.label(&tab.label, (at, mid), SemiBold, 12.5 * s, color, label_w + 1.0);
        if let Some(dot) = tab.dot {
            frame.fill([at - u(13.0), mid - 3.5 * s, 7.0 * s, 7.0 * s], 3.5 * s, dot);
        }
        hits.push(([rect[0], rect[1], w, h + name], Action::Overview(i)));
        places.push(rect);
    }
    places
}

fn draw_held(frame: &mut Frame, view: &View, label: &str, place: Option<Rect>, theme: &Theme, ui: &Ui) {
    let s = view.scale;
    let u = |v: f32| (v * s).round();
    if let Some(place) = place {
        // Between tabs it is only a line.
        if place[2] < u(8.0) || place[3] < u(8.0) {
            frame.fill(place, s, theme.accent);
        } else {
            let place = follow(frame, "goal", sheet(place, s));
            frame.veil(place, RADIUS * s, theme.accent, 0.22);
        }
    }
    let w = frame.label_width(label, Medium, 12.0 * s).min(u(200.0)) + u(24.0);
    let x = (view.mouse.0 + u(12.0)).min(frame.size.0 - w - u(4.0));
    let y = (view.mouse.1 + u(12.0)).min(frame.size.1 - u(34.0));
    frame.float([x, y, w, u(30.0)], 8.0 * s, ui.field, ui.line, 12.0 * s);
    frame.label(label, (x + u(12.0), y + u(15.0)), Medium, 12.0 * s, theme.fg, w - u(23.0));
}

fn pane_head(frame: &mut Frame, view: &View, pane: &PaneHead, theme: &Theme, ui: &Ui, hits: &mut Vec<(Rect, Action)>) {
    let s = view.scale;
    let u = |v: f32| (v * s).round();
    let [x, y, w, _] = sheet(pane.area, s);
    let mid = y + u(PANE_HEAD / 2.0 + 1.0);
    let mut end = x + w - (pane.left - x);
    hits.push(([x, y, w, u(PANE_HEAD)], Action::PaneHead(pane.index)));
    if view.split {
        end = x + w - u(34.0);
        let close = [end, mid - u(12.0), u(24.0), u(24.0)];
        button(frame, icon::CLOSE, close, Action::ClosePane(pane.index), view.mouse, (theme, ui, s), hits);
        end -= u(8.0);
    }
    if let Some(phone) = &pane.phone {
        let text = format!("On {phone}, type here to take it back");
        let w = (frame.label_width(&text, Medium, 11.5 * s).ceil() + u(34.0)).min(end - pane.left - u(60.0));
        end -= w;
        frame.veil([end, mid - u(12.0), w, u(24.0)], 12.0 * s, theme.accent, 0.1);
        frame.icon(icon::PHONE, end + u(14.0), mid, ICON * s, theme.fg);
        frame.label(&text, (end + u(24.0), mid), Medium, 11.5 * s, theme.fg, w - u(32.0));
        end -= u(12.0);
    } else if !pane.guests.is_empty() {
        let text = format!("With {}", pane.guests);
        let w = (frame.label_width(&text, Medium, 11.5 * s).ceil() + u(34.0)).min(end - pane.left - u(60.0));
        end -= w;
        frame.veil([end, mid - u(12.0), w, u(24.0)], 12.0 * s, theme.accent, 0.1);
        frame.icon(icon::LAPTOP, end + u(14.0), mid, ICON * s, theme.fg);
        frame.label(&text, (end + u(24.0), mid), Medium, 11.5 * s, theme.fg, w - u(32.0));
        end -= u(12.0);
    } else if let Some(branch) = &pane.branch {
        // A click on it opens the git menu.
        let w = frame.label_width(branch, Medium, 12.0 * s).min(u(160.0)).ceil() + u(46.0);
        end -= w;
        let rect = [end, mid - u(12.0), w, u(24.0)];
        let over = hover(frame, Action::Git(pane.index), rect, view.mouse);
        frame.veil(rect, 7.0 * s, theme.fg, 0.05 + 0.06 * over);
        let color = mix(ui.muted, theme.fg, over);
        frame.icon(icon::BRANCH, end + u(13.0), mid, ICON * s, color);
        frame.label(branch, (end + u(24.0), mid), Medium, 12.0 * s, color, u(161.0));
        frame.icon(icon::DOWN, end + w - u(11.0), mid, ICON * s, color);
        hits.push((rect, Action::Git(pane.index)));
        end -= u(12.0);
    } else if let Some(took) = &pane.took {
        end -= frame.label_width(took, Medium, 12.0 * s);
        frame.label(took, (end, mid), Medium, 12.0 * s, ui.muted, f32::MAX);
        end -= u(12.0);
    }
    let mut left = pane.left;
    if view.split || pane.alert {
        // Which one gets the keys, and which one wants something.
        let on = frame.motion.to(Id::Part("focus", pane.index), pane.focused as u8 as f32, SMOOTH);
        let quiet = mix(ui.back, theme.dim, 0.45);
        let dot = if pane.alert { ui.alert } else { mix(quiet, theme.accent, on) };
        frame.fill([left, mid - 3.5 * s, 7.0 * s, 7.0 * s], 3.5 * s, dot);
        left += u(15.0);
    }
    let color = if pane.focused { theme.fg } else { ui.muted };
    let next = frame.label(&pane.shell, (left, mid), SemiBold, 12.0 * s, color, end - left) + u(8.0);
    if next + u(30.0) < end {
        frame.label(&pane.folder, (next, mid), Medium, 12.0 * s, ui.muted, end - next);
    }
}

fn title_bar(frame: &mut Frame, view: &View, theme: &Theme, ui: &Ui, hits: &mut Vec<(Rect, Action)>) {
    let s = view.scale;
    let u = |v: f32| (v * s).round();
    let (width, height) = (frame.size.0, u(HEADER));
    let mid = (height / 2.0).round();
    let look = (theme, ui, s);
    hits.push(([0.0, 0.0, width, height], Action::MoveWindow));

    let mut x = width - u(8.0);
    let maximize = if view.maximized { icon::RESTORE } else { icon::MAXIMIZE };
    for (icon, action) in
        [(icon::CLOSE, Action::CloseWindow), (maximize, Action::Maximize), (icon::MINIMIZE, Action::Minimize)]
    {
        x -= u(34.0);
        button(frame, icon, [x, mid - u(15.0), u(34.0), u(30.0)], action, view.mouse, look, hits);
        x -= u(2.0);
    }
    x -= u(10.0);
    let mut tool = |frame: &mut Frame, icon, action| {
        x -= u(32.0);
        button(frame, icon, [x, mid - u(15.0), u(32.0), u(30.0)], action, view.mouse, look, hits);
        x -= u(2.0);
        x
    };
    let mut right = tool(frame, icon::SPLIT, Action::Split);
    let area = tab_bar(view.tabs_at, frame.size, s);
    let at_right = matches!(view.look.place, TabPlaces::TopRight | TabPlaces::BottomRight);
    if !view.tabs_at.is_side() {
        right = tool(frame, icon::SETTINGS, Action::Settings);
        if at_right {
            right = tool(frame, icon::SIDEBAR, Action::Sidebar);
        }
    }
    right -= u(6.0);

    if view.tabs_at.is_side() {
        hits.push((area, Action::MoveWindow));
        face(frame, (u(16.0), mid - u(11.0)), u(22.0), 1.0, theme.accent, ui.on_accent);
        // Above the edge of the sidebar that is next to the panes.
        let toggle = if at_right { area[0] + u(4.0) } else { area[2] - u(36.0) };
        let toggle = [toggle, mid - u(15.0), u(32.0), u(30.0)];
        button(frame, icon::SIDEBAR, toggle, Action::Sidebar, view.mouse, look, hits);
        side_tabs(frame, view, area, theme, ui, hits);
        let (from, to, end) =
            if at_right { (u(50.0), toggle[0] - u(8.0), area[0]) } else { (area[2] + u(12.0), right, area[2] + width) };
        return island(frame, view, (from, to), Some(end / 2.0), look, hits);
    }
    let mut left = u(10.0);
    if !at_right {
        let toggle = [left, mid - u(15.0), u(32.0), u(30.0)];
        button(frame, icon::SIDEBAR, toggle, Action::Sidebar, view.mouse, look, hits);
        left = u(50.0);
    }
    if let Some(version) = &view.update {
        let text = format!("ffs {version} is out");
        let w = frame.label_width(&text, SemiBold, 12.0 * s).ceil() + u(22.0);
        if right - left - w > u(320.0) {
            right -= w;
            update_pill(frame, view, &text, [right, mid - u(14.0), w, u(28.0)], look, hits);
            right -= u(8.0);
        }
    }
    if view.tabs_at == TabPlace::Top {
        row_tabs(frame, view, [left, 0.0, right - u(40.0) - left, height], theme, ui, hits);
        // The messages may cover the tabs.
        left += u(60.0);
        island(frame, view, (left, right), None, look, hits);
    } else {
        row_tabs(frame, view, [u(10.0), area[1], width - u(20.0), area[3]], theme, ui, hits);
        island(frame, view, (left, right), Some(width / 2.0), look, hits);
    }
}

fn update_pill(
    frame: &mut Frame,
    view: &View,
    text: &str,
    rect: Rect,
    (theme, ui, s): (&Theme, &Ui, f32),
    hits: &mut Vec<(Rect, Action)>,
) {
    let over = hover(frame, Action::Update, rect, view.mouse);
    frame.fill(rect, 9.0 * s, mix(theme.accent, ui.desk, 0.12 * over));
    let mid = rect[1] + rect[3] / 2.0;
    frame.label(text, (rect[0] + (11.0 * s).round(), mid), SemiBold, 12.0 * s, ui.on_accent, rect[2] - 12.0 * s);
    hits.push((rect, Action::Update));
}

/// Text on as many lines as it needs, but not more than `most`.
pub fn wrap(frame: &Frame, text: &str, px: f32, room: f32, most: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = &lines[lines.len() - 1];
        let longer = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
        if line.is_empty() || lines.len() == most || frame.label_width(&longer, Medium, px) <= room {
            *lines.last_mut().expect("there is a line") = longer;
        } else {
            lines.push(word.to_owned());
        }
    }
    lines
}

/// The field in the title bar that opens the palette. It grows to say what happened, and what a link leads to.
/// Without a middle it stays at the right, as small as it can be.
fn island(
    frame: &mut Frame,
    view: &View,
    (from, to): (f32, f32),
    middle: Option<f32>,
    (theme, ui, s): (&Theme, &Ui, f32),
    hits: &mut Vec<(Rect, Action)>,
) {
    let u = |v: f32| (v * s).round();
    let (px, line, most) = (12.0 * s, u(17.0), (to - from).max(u(32.0)));
    let key = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
    let how = format!("{key}+click opens it here, with Shift outside");
    let notice = view.notice.as_ref();
    let lines = match notice {
        Some((text, _)) => wrap(frame, text, px, most - u(32.0), 3),
        None => view.link.iter().cloned().collect(),
    };
    let widest = lines.iter().map(|l| frame.label_width(l, Medium, px)).fold(0.0, f32::max).ceil();
    let how_w = if notice.is_none() { frame.label_width(&how, Medium, px).ceil() + u(16.0) } else { 0.0 };
    let how_fits = !lines.is_empty() && notice.is_none() && widest + how_w + u(32.0) <= most;
    let w = match middle {
        _ if !lines.is_empty() => widest + u(32.0) + if how_fits { how_w } else { 0.0 },
        Some(_) => u(400.0),
        None => u(32.0),
    };
    let w = w.min(most);
    let x = middle.map_or(to - w, |middle| (middle - w / 2.0).min(to - w).max(from));
    let h = u(30.0) + line * lines.len().saturating_sub(1) as f32;
    let top = u(HEADER / 2.0) - u(15.0);
    let rect = follow(frame, "island", [x.round(), top, w.round(), h]);
    let [x, y, w, _] = rect;
    let (left, mid) = (x + u(16.0), y + u(15.0));
    let over = hover(frame, Action::Palette, rect, view.mouse);
    hits.push((rect, Action::Palette));
    let radius = 10.0 * s;
    if !lines.is_empty() {
        let bad = notice.is_some_and(|n| n.1);
        let (fill, color) = if bad { (ui.danger_bg, mix(ui.danger, theme.fg, 0.35)) } else { (ui.field, theme.fg) };
        frame.float(rect, radius, fill, ui.line, 12.0 * s);
        frame.clip = Some(rect);
        for (i, text) in lines.iter().enumerate() {
            let at = (left, mid + i as f32 * line);
            let end = frame.label(text, at, Medium, px, color, most - u(31.0));
            if how_fits {
                frame.label(&how, (end + u(16.0), mid), Medium, px, ui.muted, f32::MAX);
            }
        }
        frame.clip = None;
        return;
    }
    let wide = middle.is_some() && w > u(150.0);
    frame.veil(rect, radius, theme.fg, if wide { 0.05 + 0.05 * over } else { 0.09 * over });
    let color = mix(ui.muted, theme.fg, over);
    if !wide {
        return frame.icon(icon::SEARCH, x + w / 2.0, mid, ICON * s, color);
    }
    frame.clip = Some(rect);
    frame.icon(icon::SEARCH, x + u(18.0), mid, ICON * s, color);
    let end = frame.label("Command palette", (x + u(32.0), mid), Medium, px, color, w - u(40.0));
    if end + u(130.0) < x + w {
        keycaps(frame, &view.palette_keys, (x + w - u(6.0), mid), (theme, ui, s));
    }
    frame.clip = None;
}

/// Where the tabs are.
pub fn tab_bar(place: TabPlace, (w, h): (f32, f32), s: f32) -> Rect {
    let [header, row, side] = [HEADER, TAB_ROW, TAB_SIDE].map(|v| (v * s).round());
    match place {
        TabPlace::Hidden => [0.0; 4],
        TabPlace::Top => [0.0, 0.0, w, header],
        TabPlace::Bottom => [0.0, h - row, w, row],
        TabPlace::Left => [0.0, header, side, h - header],
        TabPlace::Right => [w - side, header, side, h - header],
    }
}

/// What is left for the panes.
pub fn content(place: TabPlace, (w, h): (f32, f32), s: f32) -> Rect {
    if place == TabPlace::Hidden {
        // Every pane has a gap around it, here that is outside of the window.
        let gap = (GAP * s).round();
        return [-gap, -gap, w + 2.0 * gap, h + 2.0 * gap];
    }
    let [header, row, side, margin] = [HEADER, TAB_ROW, TAB_SIDE, MARGIN].map(|v| (v * s).round());
    let left = if place == TabPlace::Left { side } else { margin };
    let below = if place == TabPlace::Bottom { row } else { margin };
    let right = if place == TabPlace::Right { side } else { margin };
    [left, header, (w - left - right).max(0.0), (h - header - below).max(0.0)]
}

/// What marks the tab in use. It slides from one to the next.
fn mark_tab(frame: &mut Frame, view: &View, rect: Rect, theme: &Theme, ui: &Ui) {
    let s = view.scale;
    let u = |v: f32| (v * s).round();
    let side = view.tabs_at.is_side();
    let [x, y, w, h] = follow(frame, if side { "side tab" } else { "tab" }, rect);
    let radius = 9.0 * s;
    match view.look.style {
        TabStyle::Pill => {
            frame.fade([x, y + 2.0 * s, w, h], radius, 5.0 * s, [0; 3], 26);
            frame.fade([x, y + s, w, h], radius, 1.5 * s, [0; 3], 26);
            frame.fill([x, y, w, h], radius, ui.tab);
        }
        TabStyle::Block => {
            frame.fill([x - 1.0, y - 1.0, w + 2.0, h + 2.0], radius + 1.0, theme.accent);
            frame.fill([x, y, w, h], radius, theme.bg);
        }
        TabStyle::Line if side => frame.fill([x, y + u(9.0), u(3.0), h - u(18.0)], 1.5 * s, theme.accent),
        TabStyle::Line => frame.fill([x + u(10.0), y + h - u(2.0), w - u(20.0), u(2.0)], s, theme.accent),
        TabStyle::Plain => {}
    }
}

/// What all tabs have: the mouse over them, their dot, and the button that closes them.
fn tab_end(
    frame: &mut Frame,
    view: &View,
    i: usize,
    [x, y, w, h]: Rect,
    over: f32,
    look: (&Theme, &Ui, f32),
    hits: &mut Vec<(Rect, Action)>,
) {
    let s = look.2;
    let u = |v: f32| (v * s).round();
    let mid = y + h / 2.0;
    hits.push(([x, y, w, h], Action::Tab(i)));
    let close = [x + w - u(26.0), mid - u(10.0), u(20.0), u(20.0)];
    let side = view.tabs_at.is_side();
    if side && over > 0.5 && view.pins.len() < PINS {
        let pin = [close[0] - u(22.0), close[1], u(20.0), u(20.0)];
        button(frame, icon::PIN, pin, Action::PinTab(i), view.mouse, look, hits);
    }
    if over > 0.5 || i == view.active && !side {
        button(frame, icon::CLOSE, close, Action::CloseTab(i), view.mouse, look, hits);
    } else if let Some(dot) = view.tabs[i].dot {
        frame.fill([x + w - u(20.0), mid - 3.5 * s, 7.0 * s, 7.0 * s], 3.5 * s, dot);
    }
}

/// Which rows are shown, from where and how many. The one in use is always among them.
fn fitting(heights: &[f32], room: f32, current: Option<usize>) -> (usize, usize) {
    let fits = |from: usize| {
        let mut left = room;
        heights[from..].iter().take_while(|h| (left >= **h).then(|| left -= **h).is_some()).count()
    };
    let first = current.map_or(0, |at| (0..=at).find(|&from| from + fits(from) > at).unwrap_or(at));
    (first, fits(first).max(1).min(heights.len() - first))
}

/// Tabs below each other, with what is in them, and the settings at the bottom.
fn side_tabs(frame: &mut Frame, view: &View, area: Rect, theme: &Theme, ui: &Ui, hits: &mut Vec<(Rect, Action)>) {
    let s = view.scale;
    let u = |v: f32| (v * s).round();
    let look = (theme, ui, s);
    // The larger space is at the edge of the window.
    let edge = if view.tabs_at == TabPlace::Right { 4.0 } else { 8.0 };
    let (x, w) = (area[0] + u(edge), area[2] - u(12.0));
    let (tall, row) = (u(46.0), u(34.0));
    let high = |i: usize| tall + view.tabs[i].more.len() as f32 * u(15.0);

    let mut bottom = area[1] + area[3] - u(8.0) - row;
    let settings = [x, bottom, w, row];
    side_row(frame, view, icon::SETTINGS, "Settings", settings, Action::Settings, look, hits);
    if let Some(version) = &view.update {
        bottom -= row + u(6.0);
        update_pill(frame, view, &format!("ffs {version} is out"), [x, bottom, w, row], look, hits);
    }
    bottom -= u(8.0);

    let mut top = area[1] + u(4.0);
    if !view.pins.is_empty() {
        let (gap, high) = (u(6.0), u(PIN_TILE));
        let wide = ((w - gap * 2.0) / 3.0).floor();
        for (i, pin) in view.pins.iter().enumerate() {
            let rect = [x + (i % 3) as f32 * (wide + gap), top + (i / 3) as f32 * (high + gap), wide, high];
            pin_tile(frame, view, i, pin, rect, look, hits);
        }
        top += view.pins.len().div_ceil(3) as f32 * (high + gap) + u(6.0);
    }
    // The one in use is always shown.
    let listed: Vec<usize> = (0..view.tabs.len()).filter(|&i| !view.tabs[i].pinned).collect();
    let current = listed.iter().position(|&i| i == view.active);
    let heights: Vec<f32> = listed.iter().map(|&i| high(i) + u(2.0)).collect();
    let (first, shown) = fitting(&heights, bottom - top - row - u(4.0), current);
    let place = |at: usize| {
        let y = top + heights[first..at].iter().sum::<f32>();
        [x, y, w, heights[at] - u(2.0)]
    };
    if let Some(at) = current {
        mark_tab(frame, view, place(at), theme, ui);
    }
    for (at, &i) in listed.iter().enumerate().skip(first).take(shown) {
        let (tab, rect) = (&view.tabs[i], place(at));
        let [x, y, w, h] = rect;
        let active = i == view.active;
        let over = hover(frame, Action::Tab(i), rect, view.mouse);
        if view.look.style == TabStyle::Block && !active {
            frame.veil(rect, 9.0 * s, theme.fg, 0.04);
        }
        if !active {
            frame.veil(rect, 9.0 * s, theme.fg, 0.06 * over);
        }
        let on = if active { 1.0 } else { over };
        frame.icon(tab.icon, x + u(20.0), y + tall / 2.0, ICON * s, mix(ui.muted, theme.fg, on));
        let tools = if over > 0.5 { 50.0 } else { 28.0 };
        let (left, room) = (x + u(38.0), w - u(38.0) - u(tools));
        let font = if active { SemiBold } else { Medium };
        let color = mix(ui.muted, theme.fg, on);
        if tab.about.is_empty() {
            frame.label(&tab.label, (left, y + tall / 2.0), font, 13.0 * s, color, room);
        } else {
            frame.label(&tab.label, (left, y + u(15.5)), font, 13.0 * s, color, room);
            frame.label(&tab.about, (left, y + u(32.0)), Medium, 11.0 * s, ui.muted, room);
        }
        for (n, line) in tab.more.iter().enumerate() {
            let mid = y + u(47.0) + n as f32 * u(15.0);
            frame.label(line, (left, mid), Medium, 11.0 * s, ui.muted, w - u(38.0) - u(10.0));
        }
        tab_end(frame, view, i, [x, y, w, tall], over, look, hits);
        if h > tall {
            hits.push(([x, y + tall, w, h - tall], Action::Tab(i)));
        }
    }
    let new = [x, top + heights[first..first + shown].iter().sum::<f32>(), w, row];
    side_row(frame, view, icon::ADD, "New tab", new, Action::NewTab, look, hits);
    let other = [x + w - u(32.0), new[1] + u(4.0), u(26.0), u(26.0)];
    button(frame, icon::DOWN, other, Action::OtherShell, view.mouse, look, hits);
}

/// The icon or the first letter of a folder, on a tile that rises while its tab is in use.
fn pin_tile(
    frame: &mut Frame,
    view: &View,
    i: usize,
    pin: &Pin,
    rect: Rect,
    look: (&Theme, &Ui, f32),
    hits: &mut Vec<(Rect, Action)>,
) {
    let (theme, ui, s) = look;
    let u = |v: f32| (v * s).round();
    let [x, y, w, h] = rect;
    let small = h < u(PIN_TILE);
    let radius = if small { 8.0 * s } else { 11.0 * s };
    let over = hover(frame, Action::Pin(i), rect, view.mouse);
    let active = pin.tab == Some(view.active);
    let on = frame.motion.to(Id::Part("pin", i), active as u8 as f32, SMOOTH);
    let strong = if theme.is_light() { mix(pin.color, theme.fg, 0.15) } else { pin.color };
    frame.veil(rect, radius, theme.fg, (0.055 + 0.05 * over) * (1.0 - on));
    if on > 0.01 {
        frame.pad([x, y + 2.0 * s, w, h], radius, 5.0 * s, [0; 3], 0.1 * on);
        frame.pad([x, y + s, w, h], radius, 1.5 * s, [0; 3], 0.1 * on);
        frame.pad(rect, radius, 0.0, mix(ui.tab, pin.color, 0.1), on);
        frame.outline(rect, radius, (1.5 * s).round().max(1.0), mix(ui.tab, strong, 0.25 + 0.45 * on));
    }
    let color = mix(mix(strong, ui.muted, 0.15), strong, over.max(on));
    let (px, mid) = if small { (13.0 * s, y + h / 2.0) } else { (18.0 * s, y + u(21.0)) };
    pin_sign(frame, pin.icon, &pin.name, (x + w / 2.0, mid), px, color);
    if !small {
        let room = w - u(6.0);
        let name_w = frame.label_width(&pin.name, Mono, 10.0 * s).min(room);
        let ink = mix(ui.muted, theme.fg, over.max(on));
        frame.label(&pin.name, (x + (w - name_w) / 2.0, y + h - u(13.0)), Mono, 10.0 * s, ink, room + 1.0);
    }
    if let Some(tab) = pin.tab.and_then(|tab| view.tabs.get(tab)) {
        // It is open, or wants something.
        let size = if small { 5.0 } else { 6.0 } * s;
        let inset = if small { 3.0 } else { 7.0 } * s;
        let dot = tab.dot.unwrap_or(mix(ui.back, theme.dim, 0.6));
        frame.fill([x + w - inset - size, y + inset, size, size], size / 2.0, dot);
    }
    hits.push((rect, Action::Pin(i)));
}

/// The icon of a pin or the first letter of its name, in the font of the terminal.
pub fn pin_sign(frame: &mut Frame, icon: Option<char>, name: &str, (x, y): (f32, f32), px: f32, color: Rgb) {
    if let Some(icon) = icon {
        return frame.icon(icon, x, y, px * 1.1, color);
    }
    let letter = first_letter(name);
    let at = x - frame.label_width(&letter, MonoBold, px) / 2.0;
    frame.label(&letter, (at, y), MonoBold, px, color, f32::MAX);
}

/// Asks whether a new phone may connect. Nothing else can be clicked until then.
pub fn newcomer(
    frame: &mut Frame,
    view: &View,
    (name, check): (&str, &str),
    mouse: (f32, f32),
    theme: &Theme,
    hits: &mut Vec<(Rect, Action)>,
) {
    let ui = &theme.ui();
    let s = view.scale;
    let u = |v: f32| (v * s).round();
    let (width, height) = frame.size;
    let part = ease_out(frame.motion.arrive(Id::Part("newcomer", 0), 0.22));
    frame.veil([0.0, 0.0, width, height], 0.0, mix(theme.fg, [0; 3], 0.6), 0.32 * part);
    hits.push(([0.0, 0.0, width, height], Action::Nothing));
    let from = frame.above();
    let (w, h) = (u(400.0).min(width - u(24.0)), u(340.0));
    let (x, y) = (((width - w) / 2.0).round(), ((height - h) * 0.42).max(0.0).round());
    frame.float([x, y, w, h], 18.0 * s, ui.field, ui.line, 44.0 * s);
    let room = w - u(48.0);
    let middle = |frame: &mut Frame, text: &str, at: f32, font, px: f32, color| {
        let text_w = frame.label_width(text, font, px * s).min(room);
        frame.label(text, (x + (w - text_w) / 2.0, y + u(at)), font, px * s, color, room + 1.0);
    };
    frame.veil([x + w / 2.0 - u(24.0), y + u(24.0), u(48.0), u(48.0)], 14.0 * s, theme.accent, 0.1);
    frame.icon(icon::PHONE, x + w / 2.0, y + u(48.0), 24.0 * s, theme.fg);
    middle(frame, &format!("Let {name} connect?"), 98.0, SemiBold, 17.0, theme.fg);
    middle(frame, "Only if it shows the same number:", 124.0, Medium, 12.5, ui.muted);
    frame.veil([x + u(24.0), y + u(144.0), room, u(62.0)], 12.0 * s, theme.fg, 0.05);
    middle(frame, check, 175.0, SemiBold, 30.0, theme.fg);
    middle(frame, "It can then type in your shells and run programs,", 230.0, Medium, 12.5, ui.muted);
    middle(frame, "like you. Browsing files stays off until you turn it on.", 248.0, Medium, 12.5, ui.muted);
    let half = ((room - u(8.0)) / 2.0).round();
    for (i, (text, allow)) in [("Don't allow", false), ("Allow", true)].into_iter().enumerate() {
        let rect = [x + u(24.0) + i as f32 * (half + u(8.0)), y + h - u(64.0), half, u(40.0)];
        let over = hover(frame, Action::Newcomer(allow), rect, mouse);
        if allow {
            frame.fill(rect, 10.0 * s, mix(theme.accent, ui.field, 0.14 * over));
        } else {
            frame.veil(rect, 10.0 * s, theme.fg, 0.07 + 0.05 * over);
        }
        let color = if allow { ui.on_accent } else { theme.fg };
        let text_w = frame.label_width(text, SemiBold, 13.0 * s);
        let at = (rect[0] + (half - text_w) / 2.0, rect[1] + rect[3] / 2.0);
        frame.label(text, at, SemiBold, 13.0 * s, color, f32::MAX);
        hits.push((rect, Action::Newcomer(allow)));
    }
    frame.arrive(from, part, (0.0, 16.0 * s));
}

#[allow(clippy::too_many_arguments)]
fn side_row(
    frame: &mut Frame,
    view: &View,
    icon: char,
    name: &str,
    rect: Rect,
    action: Action,
    (theme, ui, s): (&Theme, &Ui, f32),
    hits: &mut Vec<(Rect, Action)>,
) {
    let over = hover(frame, action, rect, view.mouse);
    let mid = rect[1] + rect[3] / 2.0;
    let color = mix(ui.muted, theme.fg, over);
    frame.veil(rect, 9.0 * s, theme.fg, 0.06 * over);
    frame.icon(icon, rect[0] + (20.0 * s).round(), mid, ICON * s, color);
    frame.label(name, (rect[0] + (38.0 * s).round(), mid), Medium, 13.0 * s, color, f32::MAX);
    hits.push((rect, action));
}

/// Tabs next to each other.
fn row_tabs(frame: &mut Frame, view: &View, area: Rect, theme: &Theme, ui: &Ui, hits: &mut Vec<(Rect, Action)>) {
    let s = view.scale;
    let u = |v: f32| (v * s).round();
    let look = (theme, ui, s);
    let mid = area[1] + (area[3] / 2.0).round();
    let (extra, tall) = (u(42.0), u(30.0));
    let mut x = area[0];
    for (i, pin) in view.pins.iter().enumerate() {
        pin_tile(frame, view, i, pin, [x, mid - u(15.0), tall, tall], look, hits);
        x += tall + u(4.0);
    }
    if !view.pins.is_empty() {
        frame.veil([x + u(3.0), mid - u(8.0), s.round().max(1.0), u(16.0)], 0.0, theme.fg, 0.15);
        x += u(10.0);
    }
    let listed: Vec<usize> = (0..view.tabs.len()).filter(|&i| !view.tabs[i].pinned).collect();
    let count = listed.len().max(1) as f32;
    let room = ((area[0] + area[2] - x - u(60.0) - count * (extra + u(2.0))) / count).clamp(0.0, 200.0 * s);
    let text = |t: &Tab| frame.label_width(&t.label, SemiBold, 12.5 * s).ceil().min(room);
    let mut widths: Vec<f32> = listed.iter().map(|&i| text(&view.tabs[i])).collect();
    if view.look.width == TabWidth::Equal {
        widths.fill(room.min(u(120.0)));
    }
    let rects: Vec<Rect> = widths
        .iter()
        .map(|w| {
            x += w + extra + u(2.0);
            [x - w - extra - u(2.0), mid - u(15.0), w + extra, tall]
        })
        .collect();
    if let Some(rect) = listed.iter().position(|&i| i == view.active).map(|at| &rects[at]) {
        mark_tab(frame, view, *rect, theme, ui);
    }
    for (&i, rect) in listed.iter().zip(rects) {
        let tab = &view.tabs[i];
        let active = i == view.active;
        let over = hover(frame, Action::Tab(i), rect, view.mouse);
        if view.look.style == TabStyle::Block && !active {
            frame.veil(rect, 9.0 * s, theme.fg, 0.04);
        }
        if !active {
            frame.veil(rect, 9.0 * s, theme.fg, 0.06 * over);
        }
        let color = mix(ui.muted, theme.fg, if active { 1.0 } else { over });
        let font = if active { SemiBold } else { Medium };
        let room = rect[2] - extra + 1.0;
        frame.label(&tab.label, (rect[0] + u(13.0), mid), font, 12.5 * s, color, room);
        tab_end(frame, view, i, rect, over, look, hits);
    }
    // They stay in reach when there are too many tabs.
    let x = (x + u(4.0)).min(area[0] + area[2] - u(54.0));
    let add = [x, mid - u(15.0), u(30.0), tall];
    button(frame, icon::ADD, add, Action::NewTab, view.mouse, look, hits);
    let other = [x + u(31.0), mid - u(15.0), u(22.0), tall];
    button(frame, icon::DOWN, other, Action::OtherShell, view.mouse, look, hits);
}

#[allow(clippy::too_many_arguments)]
pub fn suggestions(
    frame: &mut Frame,
    at: (f32, f32),
    items: &[Item],
    selected: usize,
    theme: &Theme,
    s: f32,
    mouse: (f32, f32),
    hits: &mut Vec<(Rect, Action)>,
) {
    const ROWS: usize = 8;
    let ui = theme.ui();
    let u = |v: f32| (v * s).round();
    let first = selected.saturating_sub(ROWS - 1);
    let rows = items.len().min(ROWS);
    let text_w = items.iter().map(|i| frame.label_width(&i.text, Medium, 13.0 * s)).fold(0.0, f32::max);
    let w = (text_w + u(64.0)).clamp(u(220.0), u(560.0)).min(frame.size.0 - u(32.0));
    let h = rows as f32 * u(30.0) + u(12.0);
    let below = at.1 + frame.cell.h + u(4.0);
    let y = if below + h < frame.size.1 - u(8.0) { below } else { (at.1 - h - u(4.0)).max(0.0) };
    let x = (at.0 - u(34.0)).clamp(u(16.0), frame.size.0 - w - u(16.0));
    let from = frame.above();
    frame.float([x, y, w, h], 12.0 * s, ui.field, ui.line, 18.0 * s);
    hits.push(([x, y, w, h], Action::Nothing));
    let chosen = u(6.0) + (selected - first) as f32 * u(30.0);
    let chosen = frame.motion.to(Id::Part("suggestion", 0), chosen, QUICK);
    frame.veil([x + u(6.0), y + chosen, w - u(12.0), u(30.0)], 8.0 * s, theme.fg, 0.08);
    for (i, item) in items.iter().enumerate().skip(first).take(rows) {
        let rect = [x + u(6.0), y + u(6.0) + (i - first) as f32 * u(30.0), w - u(12.0), u(30.0)];
        let mid = rect[1] + u(15.0);
        if i != selected {
            let over = hover(frame, Action::Suggestion(i), rect, mouse);
            frame.veil(rect, 8.0 * s, theme.fg, 0.04 * over);
        }
        let icon = match item.kind {
            Kind::Command => "\u{f02da}",
            Kind::Folder => "\u{f024b}",
            Kind::File => "\u{f0214}",
        };
        let color = if i == selected { theme.accent } else { ui.muted };
        frame.label(icon, (x + u(14.0), mid), Medium, 13.0 * s, color, f32::MAX);
        frame.label(&item.text, (x + u(36.0), mid), Medium, 13.0 * s, theme.fg, w - u(52.0));
        hits.push((rect, Action::Suggestion(i)));
    }
    if items.len() > rows {
        let (size, from) = (rows as f32 / items.len() as f32, first as f32 / items.len() as f32);
        let track = h - u(12.0);
        frame.fill([x + w - u(5.0), y + u(6.0) + track * from, u(3.0), track * size], 1.5 * s, ui.pressed);
    }
    let part = frame.motion.arrive(Id::Part("suggestions", 0), 0.14);
    frame.arrive(from, ease_out(part), (0.0, 6.0 * s));
}

/// The search box in the top right corner of a pane.
pub fn search(
    frame: &mut Frame,
    area: Rect,
    search: &Search,
    theme: &Theme,
    s: f32,
    mouse: (f32, f32),
    hits: &mut Vec<(Rect, Action)>,
) {
    let ui = theme.ui();
    let u = |v: f32| (v * s).round();
    let w = u(420.0).min(area[2] - u(16.0));
    let [x, y, w, h] = [area[0] + area[2] - w - u(12.0), area[1] + u(12.0), w, u(42.0)];
    let from = frame.above();
    frame.float([x, y, w, h], 12.0 * s, ui.field, ui.line, 18.0 * s);
    hits.push(([x, y, w, h], Action::Nothing));
    let mid = y + u(21.0);

    let mut right = x + w - u(6.0);
    let mut button = |frame: &mut Frame, what: Result<char, &str>, on: bool, action: Find| {
        right -= u(28.0);
        let rect = [right, mid - u(13.0), u(26.0), u(26.0)];
        let over = hover(frame, Action::Find(action), rect, mouse);
        if on {
            frame.fill(rect, 7.0 * s, theme.accent);
        } else {
            frame.veil(rect, 7.0 * s, theme.fg, 0.09 * over);
        }
        let color = if on { ui.on_accent } else { mix(ui.muted, theme.fg, over) };
        match what {
            Ok(icon) => frame.icon(icon, right + u(13.0), mid, ICON * s, color),
            Err(text) => {
                let w = frame.label_width(text, SemiBold, 12.0 * s);
                frame.label(text, (right + u(13.0) - w / 2.0, mid), SemiBold, 12.0 * s, color, f32::MAX);
            }
        }
        hits.push((rect, Action::Find(action)));
        right
    };
    button(frame, Ok(icon::CLOSE), false, Find::Close);
    button(frame, Ok(icon::DOWN), false, Find::Down);
    button(frame, Ok(icon::UP), false, Find::Up);
    button(frame, Err(".*"), search.regex, Find::Regex);
    let right = button(frame, Err("Aa"), search.case, Find::Case);

    let status = search.status();
    let status_w = frame.label_width(&status, Medium, 12.0 * s);
    let bad = search.hits.is_empty() && !status.is_empty();
    let at = right - u(8.0) - status_w;
    frame.label(&status, (at, mid), Medium, 12.0 * s, if bad { ui.danger } else { ui.muted }, f32::MAX);
    frame.icon(icon::SEARCH, x + u(20.0), mid, ICON * s, ui.muted);
    let (left, room) = (x + u(36.0), at - x - u(48.0));
    // The end of a long query is what is being typed.
    let mut query = search.query.as_str();
    while frame.label_width(query, Medium, 13.0 * s) > room && !query.is_empty() {
        query = &query[query.chars().next().map_or(0, char::len_utf8)..];
    }
    let end = if search.query.is_empty() {
        frame.label("Search", (left, mid), Medium, 13.0 * s, ui.muted, room);
        left
    } else {
        frame.label(query, (left, mid), Medium, 13.0 * s, theme.fg, f32::MAX)
    };
    frame.fill([end + 1.0, mid - u(8.0), (1.5 * s).round(), u(16.0)], 0.0, theme.accent);
    let part = frame.motion.arrive(Id::Part("search", 0), 0.16);
    frame.arrive(from, ease_out(part), (0.0, -8.0 * s));
}

/// Over the field in the title bar, or below the message there.
pub fn recording(frame: &mut Frame, time: std::time::Duration, keys: &str, view: &View, theme: &Theme) {
    let (ui, s) = (theme.ui(), view.scale);
    let u = |v: f32| (v * s).round();
    let text = format!("{}:{:02}  {keys} to stop", time.as_secs() / 60, time.as_secs() % 60);
    let w = frame.label_width(&text, Medium, 12.0 * s).ceil() + u(42.0);
    let mid = u(HEADER / 2.0) + if view.notice.is_some() { u(66.0) } else { 0.0 };
    let place = content(view.tabs_at, frame.size, s);
    let x = (place[0] + (place[2] - w) / 2.0).round();
    frame.float([x, mid - u(15.0), w, u(30.0)], 10.0 * s, ui.danger_bg, ui.line, 12.0 * s);
    frame.fill([x + u(14.0), mid - u(4.0), u(8.0), u(8.0)], 4.0 * s, ui.danger);
    frame.label(&text, (x + u(29.0), mid), Medium, 12.0 * s, mix(ui.danger, theme.fg, 0.35), f32::MAX);
}

const ENTRY: f32 = 42.0;
const QUERY: f32 = 58.0;

fn palette_rows(height: f32, scale: f32) -> usize {
    ((height / scale * 0.86 - QUERY - 40.0) / ENTRY).clamp(1.0, 9.0) as usize
}

fn draw_palette(
    frame: &mut Frame,
    view: &View,
    palette: &Palette,
    theme: &Theme,
    ui: &Ui,
    hits: &mut Vec<(Rect, Action)>,
) {
    let s = view.scale;
    let u = |v: f32| (v * s).round();
    let (width, height) = frame.size;
    let part = ease_out(frame.motion.arrive(Id::Part("palette", 0), 0.18));
    frame.veil([0.0, 0.0, width, height], 0.0, mix(theme.fg, [0; 3], 0.6), 0.24 * part);
    hits.push(([0.0, 0.0, width, height], Action::Dismiss));

    let from = frame.above();
    let rows = palette_rows(height, s);
    let first = palette.selected.saturating_sub(rows - 1);
    let shown = palette.entries.len().clamp(1, rows);
    let w = u(600.0).min(width - u(32.0));
    let h = u(QUERY) + u(16.0) + shown as f32 * u(ENTRY);
    // The place is that of the longest list, so typing does not move it.
    let most = u(QUERY) + u(16.0) + rows as f32 * u(ENTRY);
    let (x, y) = (((width - w) / 2.0).round(), ((height - most) * 0.36).max(0.0).round());
    frame.float([x, y, w, h], 16.0 * s, ui.field, ui.line, 40.0 * s);
    hits.push(([x, y, w, h], Action::Nothing));

    let mid = y + u(QUERY / 2.0);
    frame.icon(icon::SEARCH, x + u(28.0), mid, ICON * s, ui.muted);
    let mut right = keycaps(frame, "Esc", (x + w - u(16.0), mid), (theme, ui, s));
    if let Some(working) = palette.refresh {
        let rect = [right - u(38.0), mid - u(15.0), u(30.0), u(30.0)];
        frame.veil(rect, 8.0 * s, theme.fg, 0.06);
        frame.icon(icon::REFRESH, rect[0] + u(15.0), mid, ICON * s, if working { ui.line } else { theme.fg });
        hits.push((rect, Action::Refresh));
        right = rect[0];
    }
    let (text_x, room) = (x + u(48.0), right - x - u(58.0));
    let end = if palette.query.is_empty() {
        frame.label(palette.hint, (text_x, mid), Medium, 16.0 * s, ui.muted, room);
        text_x - 1.0
    } else {
        frame.label(&palette.query, (text_x, mid), Medium, 16.0 * s, theme.fg, room)
    };
    frame.fill([end + 1.0, mid - u(10.0), (1.5 * s).round(), u(20.0)], 0.0, theme.accent);
    frame.veil([x, y + u(QUERY) - 1.0, w, 1.0], 0.0, theme.fg, 0.08);

    let top = y + u(QUERY) + u(8.0);
    if palette.entries.is_empty() {
        let at = (x + u(20.0), top + u(ENTRY / 2.0));
        frame.label("Nothing matches", at, Medium, 14.0 * s, ui.muted, w - u(40.0));
    } else {
        let chosen = palette.selected.min(palette.entries.len() - 1).saturating_sub(first) as f32 * u(ENTRY);
        let chosen = frame.motion.to(Id::Part("entry", 0), chosen, QUICK);
        frame.veil([x + u(8.0), top + chosen, w - u(16.0), u(ENTRY)], 10.0 * s, theme.fg, 0.07);
    }
    for (i, (icon, name, keys)) in palette.entries.iter().enumerate().skip(first).take(rows) {
        let rect = [x + u(8.0), top + (i - first) as f32 * u(ENTRY), w - u(16.0), u(ENTRY)];
        let mid = rect[1] + u(ENTRY / 2.0);
        let selected = i == palette.selected;
        frame.icon(*icon, x + u(28.0), mid, ICON * s, if selected { theme.fg } else { ui.muted });
        let right = keycaps(frame, keys, (x + w - u(18.0), mid), (theme, ui, s));
        frame.label(name, (x + u(48.0), mid), Medium, 14.0 * s, theme.fg, right - x - u(60.0));
        hits.push((rect, Action::Entry(i)));
    }
    frame.arrive(from, part, (0.0, 14.0 * s));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tab_in_use_is_always_listed() {
        let rows = [48.0, 78.0, 48.0, 63.0, 48.0];
        assert_eq!(fitting(&rows, 500.0, Some(4)), (0, 5));
        assert_eq!(fitting(&rows, 130.0, Some(0)), (0, 2));
        assert_eq!(fitting(&rows, 130.0, Some(4)), (3, 2));
        assert_eq!(fitting(&rows, 10.0, Some(2)), (2, 1));
        assert_eq!(fitting(&[], 100.0, None), (0, 0));
    }

    #[test]
    fn tabs_and_panes_share_the_window_without_a_gap() {
        for (place, tabs, panes) in [
            (TabPlace::Top, [0.0, 0.0, 1000.0, 46.0], [4.0, 46.0, 992.0, 550.0]),
            (TabPlace::Bottom, [0.0, 556.0, 1000.0, 44.0], [4.0, 46.0, 992.0, 510.0]),
            (TabPlace::Left, [0.0, 46.0, 212.0, 554.0], [212.0, 46.0, 784.0, 550.0]),
            (TabPlace::Right, [788.0, 46.0, 212.0, 554.0], [4.0, 46.0, 784.0, 550.0]),
        ] {
            assert_eq!((tab_bar(place, (1000.0, 600.0), 1.0), content(place, (1000.0, 600.0), 1.0)), (tabs, panes));
        }
        let whole = sheet(content(TabPlace::Hidden, (1000.0, 600.0), 1.5), 1.5);
        assert_eq!(whole, [0.0, 0.0, 1000.0, 600.0], "nothing is around the terminal in zen mode");
    }

    #[test]
    fn the_notch_touches_its_edge() {
        let at = |place| notch(place, 4, (1000.0, 600.0), 1.0).unwrap();
        assert_eq!(at(Notch::TopLeft), [0.0, 0.0, 124.0, 30.0]);
        assert_eq!(at(Notch::BottomRight), [876.0, 570.0, 124.0, 30.0]);
        assert_eq!(at(Notch::TopMiddle)[0], 438.0);
        assert!(notch(Notch::Off, 4, (1000.0, 600.0), 1.0).is_none());
        assert!(notch(Notch::TopLeft, 0, (1000.0, 600.0), 1.0).is_none());
    }

    #[test]
    fn all_tabs_fit_when_they_are_shown_at_once() {
        for count in 1..40 {
            for (w, h) in [(1000.0, 600.0), (500.0, 900.0)] {
                let (across, wide, tall) = overview_grid(count, (w, h), 1.0);
                let down = count.div_ceil(across) as f32;
                assert!((wide + OVERVIEW_GAP) * across as f32 <= w && wide >= 1.0, "{count}");
                assert!((tall + OVERVIEW_NAME + OVERVIEW_GAP) * down <= h, "{count}");
            }
        }
        assert_eq!(overview_grid(4, (1000.0, 600.0), 1.0).0, 2);
    }
}
