mod control;
mod restore;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use alacritty_terminal::event::{Event as TermEvent, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{ClipboardType, TermMode};
use alacritty_terminal::vi_mode::ViMotion;
use alacritty_terminal::vte::ansi::Rgb as TermRgb;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use notify::Watcher;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{Key, KeyLocation, ModifiersState, NamedKey, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{CursorIcon, ResizeDirection, UserAttentionType, Window, WindowId, WindowLevel};

use crate::agents::{self, Agent, Past, Place, Told};
use crate::aside::{self, Aside};
use crate::bidi::Order;
use crate::blocks::{Boxed, Field, Row};
use crate::command::{self, Command};
use crate::complete::{self, Item, Suggestions, Typed};
use crate::config::{Config, Geometry, PINS, Pin, Shell, TabLabel, TabPlace};
use crate::cursor::{Blink, Motion, Moves};
use crate::edits::Edits;
use crate::font::{Cell, Fonts};
use crate::form::{Form, Next, Part};
use crate::fx::{Effects, Pressed};
use crate::git::{self, Do, News, Want};
use crate::gpu::{Frame, Gpu, Layers, Rect};
use crate::history::History;
use crate::keys::Phase;
use crate::links::{self, Link, Target};
use crate::menu::{Act, Clicked, Menu};
use crate::motion::Motions;
use crate::panes::{self, Bar, Spot, Tree};
use crate::preview::{self, Preview};
use crate::record::{self, Recorder};
use crate::remote::peer::Peer;
use crate::remote::{self, Ask, Info, Newcomer, Wire};
use crate::resident::Request;
use crate::search::Search;
use crate::select::{self, Select, Step};
use crate::session::{GridSize, Session, ShellEvent};
use crate::settings::{self, Kind, Panel, Row as SettingRow};
use crate::theme::{Rgb, Theme};
use crate::ui::{self, Action, Find, Show};
use crate::update::{self, State};
use crate::video::{self, Player};
use crate::warm::{self, Spare};
use crate::{UserEvent, access, blocks, draw, font, form, keys, local, packs, platform, prompt, shell, trace, tray};

pub use control::Reply;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const AZURE: &str = "https://shell.azure.com";
const LONG: Duration = Duration::from_secs(10);
const FRAME: Duration = Duration::from_millis(8);
/// Output this soon after a key is its echo.
const ANSWER: Duration = Duration::from_millis(100);
/// Between two frames of a cursor that fades.
const BREATH: Duration = Duration::from_millis(33);
const BLINK: Duration = Duration::from_millis(500);
/// Shorter commands do not change the input box.
const SETTLE: Duration = Duration::from_millis(300);
const PULSE: Duration = Duration::from_millis(1200);
const BLINK_FOR: Duration = Duration::from_secs(15);

pub struct App {
    proxy: EventLoopProxy<UserEvent>,
    config: Config,
    /// When to look again at what the sidebar says, and whether that is going on.
    look_at_asides: Option<Instant>,
    looking: bool,
    config_broken: bool,
    fonts: Fonts,
    gpu: Option<Box<Gpu>>,
    windows: HashMap<WindowId, Win>,
    /// Tabs that go on without a window.
    detached: Vec<Tab>,
    next_session: u64,
    notice: Option<String>,
    news: Option<String>,
    /// Which of them is shown, and until when.
    told: Option<(String, Instant)>,
    /// The hosts whose pages agents may open until ffs ends.
    allowed: HashSet<String>,
    /// What the user did not allow, and when.
    denied: HashMap<String, Instant>,
    /// What waits for the user to allow it.
    asked: Option<control::Asked>,
    keeper: restore::Keeper,
    history: Option<History>,
    recorder: Option<Recorder>,
    /// Behind the text.
    player: Option<Player>,
    saving: Vec<std::thread::JoinHandle<()>>,
    clipboard: Option<arboard::Clipboard>,
    first_dir: Option<PathBuf>,
    first_request: Option<Request>,
    started: bool,
    resident: bool,
    spare: Option<Box<Spare>>,
    warming: Option<(u64, Vec<TermEvent>)>,
    tray: Option<tray::Tray>,
    /// Phones that wait for an answer, the first one is shown.
    newcomers: Vec<Newcomer>,
    /// The window at the top of the screen, also while it is hidden.
    drop_down: Option<WindowId>,
    hotkey: Option<(GlobalHotKeyManager, HotKey)>,
    _watcher: Option<notify::RecommendedWatcher>,
}

/// Panes with shells, a preview, or both.
struct Tab {
    panes: Vec<Pane>,
    focus: usize,
    /// What is typed goes to all panes.
    together: bool,
    tree: Option<Tree>,
    /// Only the pane in use is shown.
    zoomed: bool,
    preview: Option<Preview>,
    /// How much of the width the panes get next to the preview.
    part: f32,
    /// The preview was clicked last and gets the keys.
    reading: bool,
    /// The key of the pin it belongs to.
    pin: Option<String>,
    /// What the user called it when it was detached.
    name: Option<String>,
}

/// A tab or a pane that the mouse drags.
struct Held {
    what: What,
    from: PhysicalPosition<f64>,
    /// The tab that was shown before.
    before: usize,
    /// It left the place where it was clicked.
    moving: bool,
}

#[derive(Clone, Copy)]
enum What {
    Tab(usize),
    Pane(u64),
}

enum Goal {
    /// In front of this tab.
    Tab(usize),
    Side(Spot),
}

#[derive(Default)]
struct Places {
    /// What the panes share.
    shells: Rect,
    panes: Vec<(usize, Rect)>,
    preview: Option<Rect>,
    /// The one next to the preview comes last.
    bars: Vec<Bar>,
}

struct Pane {
    session: Session,
    /// Not the usual one.
    shell: Option<Shell>,
    area: Rect,
    at: (f32, f32),
    grid: GridSize,
    /// The phone that uses it, and sets its size.
    phone: Option<Phone>,
    /// Other computers that work in it too. The size has to fit all of them.
    guests: Vec<Phone>,
    /// Output and input have frames of their own, unless a full-screen program runs.
    boxed: bool,
    /// Where the cursor was in the last frame.
    cursor: (f32, f32),
    moves: Moves,
    rows: Vec<Row>,
    /// The input box, the lines of it that do not fit above and below, and how far it was scrolled up.
    input: Rect,
    hidden: (usize, usize),
    back: i32,
    /// Below its text, for the notch.
    foot: f32,
    /// What stands before the input, and for which prompt that was made.
    prompt: Option<(PromptOf, Option<Vec<prompt::Line>>)>,
    alert: bool,
    messaged: Option<Instant>,
    /// To type at the first prompt.
    start: Option<String>,
    fx: Effects,
    typed: Option<Typed>,
    ghost: Option<(String, Instant)>,
    shell_suggests: bool,
    /// What the sidebar says about it, and what it told the user last.
    aside: Aside,
    told: Option<String>,
    /// What the agent changes that runs here, or the last one that did.
    edits: Option<Edits>,
}

/// Its name, the number of the block, the folder, the branch, and how wide it can be.
type PromptOf = (String, u32, Option<PathBuf>, Option<String>, usize);

struct Phone {
    viewer: u64,
    name: String,
    size: GridSize,
}

#[derive(Default)]
struct Palette {
    query: String,
    selected: usize,
    /// Lists these instead of commands.
    links: Option<Vec<Target>>,
    /// Lists the shells.
    shells: bool,
    /// Lists the sessions of another computer.
    peers: Option<Vec<Peer>>,
    /// Lists the branches of the repository in this folder.
    branches: Option<(PathBuf, Want, Vec<git::Branch>)>,
    /// The server is being asked for more of them.
    refreshing: bool,
    /// Lists agents with the local models they can use.
    local: Option<(Place, Vec<(&'static Agent, String)>)>,
    /// Lists agents and their sessions, to pin one or to go on with it.
    agents: Option<(Place, bool, Vec<Past>)>,
    /// Lists detached tabs: the first session of each, its name, and what it does.
    sessions: Option<Vec<(u64, String, String)>>,
}

struct Suggest {
    typed: String,
    items: Vec<Item>,
    selected: usize,
}

struct Win {
    /// While the keys select in the scrollback.
    select: Option<Select>,
    /// What the user wants to click besides addresses and files.
    own: Rc<links::Own>,
    // Declared before `window`, so it is dropped first.
    surface: Option<(wgpu::Surface<'static>, wgpu::SurfaceConfiguration)>,
    /// For screen readers, and what they have said.
    access: Option<accesskit_winit::Adapter>,
    said: access::Said,
    vertices: Option<wgpu::Buffer>,
    window: Arc<Window>,
    tabs: Vec<Tab>,
    active: usize,
    size: PhysicalSize<u32>,
    cell: Cell,
    px: f32,
    zoom: f32,
    focused: bool,
    hidden: bool,
    mods: ModifiersState,
    /// Ctrl+B was pressed, the next key is for ffs.
    prefix: bool,
    /// Keys that the program knows are down, so it hears when they are not.
    down: Vec<PhysicalKey>,
    preedit: String,
    palette: Option<Palette>,
    menu: Option<Menu>,
    form: Option<Form>,
    suggest: Option<Suggest>,
    /// All tabs are shown at once, and this one is chosen.
    overview: Option<usize>,
    /// In the pane in use.
    search: Option<Search>,
    /// Under the mouse, in the pane in use.
    link: Option<Link>,
    /// The bar between panes that is being moved.
    dragging: Option<usize>,
    held: Option<Held>,
    /// Where the tabs are.
    tabs_at: TabPlace,
    panel: Option<Panel>,
    /// The phone that wants in, and the digits it shows.
    newcomer: Option<(String, String)>,
    mouse: PhysicalPosition<f64>,
    mouse_inside: bool,
    hits: Vec<(Rect, Action)>,
    hover: Option<Action>,
    icon: CursorIcon,
    motions: Motions,
    reported: Option<u8>,
    selecting: bool,
    last_click: Option<(Instant, PhysicalPosition<f64>, u8)>,
    wheel: f32,
    key_at: Option<Instant>,
    typed: Instant,
    next_frame: Option<Instant>,
    last_frame: Option<Instant>,
    /// When the input box has something new to say.
    settle: Option<Duration>,
    opened: Instant,
    drawn: bool,
}

impl Tab {
    /// More lines for the sidebar: the pull request and the ports, then what an agent said.
    fn more(&self) -> Vec<String> {
        let Some(pane) = self.panes.get(self.focus) else { return Vec::new() };
        let mut ports: Vec<u16> = self.panes.iter().flat_map(|pane| pane.aside.ports.iter().copied()).collect();
        ports.sort();
        ports.dedup();
        // A few are enough to know which one it is.
        let ports = ports.iter().take(3).map(|port| format!(":{port}"));
        let facts: Vec<String> = pane.aside.request.clone().into_iter().chain(ports).collect();
        let said = pane.told.clone().or(pane.aside.said.clone());
        (!facts.is_empty()).then(|| facts.join(" · ")).into_iter().chain(said).collect()
    }

    fn new(pane: Option<Pane>, preview: Option<Preview>) -> Self {
        let tree = pane.as_ref().map(|p| Tree::Pane(p.session.id));
        let panes = pane.into_iter().collect();
        Self {
            panes,
            focus: 0,
            together: false,
            tree,
            zoomed: false,
            preview,
            part: 0.5,
            reading: false,
            pin: None,
            name: None,
        }
    }

    /// The panes that get what is typed. The one in use is the first.
    fn typing(&self) -> Vec<usize> {
        let others = self.visible().filter(|&j| self.together && j != self.focus);
        std::iter::once(self.focus).filter(|&j| j < self.panes.len()).chain(others).collect()
    }

    fn visible(&self) -> std::ops::Range<usize> {
        if self.zoomed { self.focus..self.focus + 1 } else { 0..self.panes.len() }
    }

    fn places(&self, area: Rect) -> Places {
        let mut places = Places { shells: area, ..Places::default() };
        let (mut rest, mut last) = (area, None);
        if self.preview.is_some() {
            if self.panes.is_empty() {
                places.preview = Some(area);
                return places;
            }
            let (left, right, bar) = panes::cut(area, false, self.part);
            (rest, places.preview, last) = (left, Some(right), Some(bar));
        }
        places.shells = rest;
        if self.zoomed {
            places.panes.push((self.focus, rest));
        } else if let Some(tree) = &self.tree {
            let mut found = Vec::new();
            tree.place(rest, &mut found, &mut places.bars);
            let index = |id| self.panes.iter().position(|p| p.session.id == id);
            places.panes = found.into_iter().filter_map(|(id, rect)| Some((index(id)?, rect))).collect();
        }
        places.bars.extend(last);
        places
    }

    fn take_pane(&mut self, id: u64) -> Option<Pane> {
        let j = self.panes.iter().position(|p| p.session.id == id)?;
        let pane = self.panes.remove(j);
        self.tree = self.tree.take().and_then(|tree| tree.without(id));
        self.focus = if j < self.focus { self.focus - 1 } else { self.focus.min(self.panes.len().saturating_sub(1)) };
        self.zoomed = false;
        Some(pane)
    }

    fn label(&self, what: TabLabel) -> String {
        if let Some(name) = &self.name {
            return name.clone();
        }
        match (self.panes.get(self.focus), &self.preview) {
            (Some(pane), _) => pane.session.name(what),
            (None, Some(preview)) => preview.title.clone(),
            (None, None) => String::new(),
        }
    }

    /// The preview, if it gets the keys.
    fn read(&mut self) -> Option<&mut Preview> {
        self.preview.as_mut().filter(|_| self.reading || self.panes.is_empty())
    }
}

/// Makes the lines before the input, again for every new prompt. A time in them is from then too.
fn find_prompt(
    made: &mut Option<(PromptOf, Option<Vec<prompt::Line>>)>,
    session: &Session,
    config: &Config,
    blocks: &blocks::Blocks,
    columns: usize,
) {
    let of = (
        config.prompt.clone(),
        blocks.id(),
        session.folder.clone().or(session.away.as_ref().map(PathBuf::from)),
        session.branch.clone(),
        columns,
    );
    if made.as_ref().is_some_and(|p| p.0 == of) {
        return;
    }
    let last = blocks.target().and_then(|id| blocks.get(id));
    let here = prompt::Here {
        folder: session.folder.clone().or(session.away.as_ref().map(PathBuf::from)).unwrap_or_default(),
        branch: session.branch.clone(),
        shell: session.shell.clone(),
        code: last.and_then(|b| b.exit).unwrap_or(0),
        took: last.and_then(|b| b.took).unwrap_or_default(),
    };
    let mut lines = prompt::show(&config.prompt, &here);
    if let Some(lines) = &mut lines {
        let last = lines.len() - 1;
        for (i, line) in lines.iter_mut().enumerate() {
            // The input needs some space too.
            prompt::fit(&mut line.left, if i == last { columns * 2 / 3 } else { columns });
        }
    }
    *made = Some((of, lines));
}

impl Win {
    /// While all tabs are shown.
    fn overview_key(&mut self, key: &Key, mods: ModifiersState) {
        let (Some(now), count) = (self.overview, self.tabs.len()) else { return };
        let across = ui::overview_grid(count, self.across(), self.scale()).0;
        let last = count.saturating_sub(1);
        self.window.request_redraw();
        let next = match key {
            Key::Named(NamedKey::Escape) => return self.overview = None,
            Key::Named(NamedKey::Enter | NamedKey::Space) => return self.select_tab(now.min(last)),
            Key::Named(NamedKey::Tab) if mods.shift_key() => (now + last) % count.max(1),
            Key::Named(NamedKey::Tab) => (now + 1) % count.max(1),
            Key::Named(NamedKey::ArrowLeft) => now.saturating_sub(1),
            Key::Named(NamedKey::ArrowRight) => now + 1,
            Key::Named(NamedKey::ArrowUp) => now.checked_sub(across).unwrap_or(now),
            Key::Named(NamedKey::ArrowDown) if now / across < last / across => now + across,
            _ => now,
        };
        self.overview = Some(next.min(last));
    }

    fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    fn pane(&self) -> Option<&Pane> {
        self.tab().and_then(|t| t.panes.get(t.focus))
    }

    fn pane_mut(&mut self) -> Option<&mut Pane> {
        self.tabs.get_mut(self.active).and_then(|t| t.panes.get_mut(t.focus))
    }

    fn scale(&self) -> f32 {
        self.window.scale_factor() as f32
    }

    fn padding(&self, config: &Config) -> f32 {
        (config.padding * self.scale()).round()
    }

    /// Where tabs show their content.
    fn area(&self) -> Rect {
        ui::content(self.tabs_at, self.across(), self.scale())
    }

    fn across(&self) -> (f32, f32) {
        (self.size.width as f32, self.size.height as f32)
    }

    /// How much space there is above the text of a pane, and below all of it.
    fn around(&self, config: &Config, area: Rect) -> (f32, f32) {
        let s = self.scale();
        if self.tabs_at != TabPlace::Hidden {
            return ((ui::PANE_HEAD * s).round(), 0.0);
        }
        let (pad, size) = (self.padding(config), config.zen.notch_size as f32 / 100.0);
        let Some(notch) = ui::notch(config.zen.notch, config.pins.len(), self.across(), s * size) else {
            return (pad, 0.0);
        };
        let [x, y, w, h] = area;
        let beside = notch[0] + notch[2] <= x || x + w <= notch[0] || notch[1] + notch[3] <= y || y + h <= notch[1];
        let room = notch[3] + (6.0 * s).round();
        match config.zen.notch.is_below() {
            _ if beside => (pad, 0.0),
            true => (pad, room),
            false => (room.max(pad), 0.0),
        }
    }

    /// Where the text of a pane starts, and how much fits.
    fn place(&self, config: &Config, area: Rect, boxed: bool) -> ((f32, f32), GridSize) {
        let (s, pad) = (self.scale(), self.padding(config));
        let u = |v: f32| (v * s).round();
        let [x, top, width, height] = ui::sheet(area, s);
        let (head, foot) = self.around(config, area);
        let bottom = top + height - foot;
        let (at, right, end) = if boxed {
            let edge = if config.flush() { 0.0 } else { u(ui::BOX_EDGE) };
            let side = pad + edge;
            let lines = 1 + prompt::above(&config.prompt);
            let input = lines as f32 * self.cell.h + 2.0 * u(ui::BOX_INSIDE) + edge;
            ((x + side, top + head), side, bottom - input - u(ui::BOX_GAP))
        } else {
            ((x + pad, top + head), pad, bottom - pad / 2.0)
        };
        let grid = GridSize {
            cols: ((x + width - right - at.0) / self.cell.w).max(2.0) as usize,
            lines: ((end - at.1) / self.cell.h).max(1.0) as usize,
        };
        (at, grid)
    }

    fn layout(&mut self, config: &Config, fonts: &Fonts) {
        self.px = ((config.font.size + self.zoom) * self.scale()).clamp(6.0, 200.0);
        let cell = fonts.cell(self.px, config.font.line_height, config.font.letter_spacing * self.scale());
        let changed = cell != self.cell;
        let narrow = (self.size.width as f32) < ui::NARROW * self.scale();
        (self.cell, self.tabs_at) = (cell, config.tabs_at(narrow));
        let area = self.area();
        let mut tabs = std::mem::take(&mut self.tabs);
        for tab in &mut tabs {
            for (i, area) in tab.places(area).panes {
                let pane = &mut tab.panes[i];
                let (at, grid) = self.place(config, area, pane.boxed);
                // Never larger than the pane, or the end of it could not be seen here.
                let grid = pane.guests.iter().chain(&pane.phone).fold(grid, |grid, guest| GridSize {
                    cols: grid.cols.min(guest.size.cols),
                    lines: grid.lines.min(guest.size.lines),
                });
                (pane.area, pane.at, pane.foot) = (area, at, self.around(config, area).1);
                if changed || grid != pane.grid {
                    pane.grid = grid;
                    pane.session.resize(grid, cell);
                }
            }
        }
        self.tabs = tabs;
        self.window.request_redraw();
    }

    /// Someone types here, so the size is that of the window again.
    fn take_back(&mut self, config: &Config, fonts: &Fonts) {
        if self.pane_mut().is_some_and(|pane| pane.phone.take().is_some()) {
            self.layout(config, fonts);
        }
    }

    /// Gives full-screen programs the whole pane, and takes it back when they end.
    fn fit_boxes(&mut self, config: &Config, fonts: &Fonts) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let visible = tab.visible();
        let mut changed = false;
        for pane in &mut tab.panes[visible] {
            let full_screen = pane.session.term.lock().mode().contains(TermMode::ALT_SCREEN);
            let boxed = config.boxed() && pane.session.marked && !full_screen;
            changed |= std::mem::replace(&mut pane.boxed, boxed) != boxed;
        }
        if changed {
            self.layout(config, fonts);
        }
    }

    /// Web pages are windows of their own: they are put in their place here, and hidden when something covers them.
    fn fit_previews(&mut self) {
        let (area, scale) = (self.area(), self.scale());
        let covered = self.palette.is_some() || self.panel.is_some() || self.dragging.is_some() || self.moving();
        let covered =
            covered || self.newcomer.is_some() || self.menu.is_some() || self.form.is_some() || self.overview.is_some();
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            let place = tab.places(area).preview;
            let Some(preview) = &mut tab.preview else { continue };
            preview.show(i == self.active && !covered);
            if let Some(place) = place.filter(|_| i == self.active) {
                preview.place(&self.window, place, scale);
            }
        }
    }

    fn tab_of_pin(&self, pin: &Pin) -> Option<usize> {
        self.tabs.iter().position(|t| t.pin.as_ref() == Some(&pin.key()))
    }

    fn select_tab(&mut self, i: usize) {
        self.active = i;
        self.leave();
    }

    fn select_pane(&mut self, i: usize) {
        let mut same = true;
        if let Some(tab) = self.tabs.get_mut(self.active).filter(|t| i < t.panes.len()) {
            same = std::mem::replace(&mut tab.focus, i) == i;
            tab.reading = false;
            if let Some(preview) = &tab.preview {
                preview.release();
            }
        }
        if !same {
            self.leave();
        }
        self.seen();
    }

    /// Ends what belongs to the pane that was in use.
    fn leave(&mut self) {
        (self.suggest, self.search, self.link, self.held) = (None, None, None, None);
        self.overview = None;
        self.menu = None;
        self.preedit.clear();
        self.seen();
    }

    fn moving(&self) -> bool {
        self.held.as_ref().is_some_and(|h| h.moving)
    }

    /// Follows the mouse with what it holds. A tab that is over the panes shows the ones it can go next to.
    fn drag_held(&mut self) {
        let scale = self.scale();
        let over_tabs = ui::contains(ui::tab_bar(self.tabs_at, self.across(), scale), self.mouse());
        let (mouse, count) = (self.mouse, self.tabs.len());
        let Some(held) = &mut self.held else { return };
        held.moving |= (mouse.x - held.from.x).hypot(mouse.y - held.from.y) > 6.0 * scale as f64;
        if !held.moving {
            return;
        }
        if let What::Tab(i) = held.what {
            let show = match held.before {
                _ if over_tabs || count < 2 => i,
                before if before != i => before,
                _ if i > 0 => i - 1,
                _ => 1,
            };
            if show != self.active {
                let held = self.held.take();
                self.select_tab(show);
                self.held = held;
            }
        }
        self.window.request_redraw();
    }

    /// Lets go without moving anything.
    fn let_go(&mut self) {
        match self.held.take() {
            Some(Held { what: What::Tab(i), .. }) if i != self.active => self.select_tab(i),
            _ => self.window.request_redraw(),
        }
    }

    /// Where the thing that is dragged would go, and what to mark there.
    fn goal(&self) -> Option<(Goal, Rect)> {
        let held = self.held.as_ref().filter(|h| h.moving)?;
        let (mouse, scale) = (self.mouse(), self.scale());
        let bar = ui::tab_bar(self.tabs_at, self.across(), scale);
        let side = self.tabs_at.is_side();
        if ui::contains(bar, mouse) {
            // At the side only some of them may be shown.
            let shown = |h: &(Rect, Action)| if let Action::Tab(i) = h.1 { Some((i, h.0)) } else { None };
            let (ids, tabs): (Vec<usize>, Vec<Rect>) = self.hits.iter().filter_map(shown).unzip();
            let before = |r: &&Rect| if side { r[1] + r[3] / 2.0 < mouse.1 } else { r[0] + r[2] / 2.0 < mouse.0 };
            let at = tabs.iter().filter(before).count();
            let to = ids.get(at).copied().or(ids.last().map(|last| last + 1)).unwrap_or(self.tabs.len());
            let stays = |i: usize| ids.iter().position(|&id| id == i).is_some_and(|now| at == now || at == now + 1);
            if tabs.is_empty() || matches!(held.what, What::Tab(i) if stays(i)) {
                return None;
            }
            let [x, y, w, h] = *tabs.get(at).or(tabs.last())?;
            if side {
                let y = if at < tabs.len() { y - 2.0 * scale } else { y + h + scale };
                return Some((Goal::Tab(to), [x, y.round(), w, (2.0 * scale).round()]));
            }
            let x = if at < tabs.len() { x - 2.0 * scale } else { x + w + scale };
            return Some((Goal::Tab(to), [x.round(), y, (2.0 * scale).round(), h]));
        }
        let tab = self.tab()?;
        let places = tab.places(self.area());
        let moved = match held.what {
            What::Tab(i) if i == self.active => return None,
            What::Tab(i) if self.tabs.get(i)?.panes.is_empty() => {
                let area = panes::cut(places.shells, false, 0.5).1;
                let free = tab.preview.is_none() && ui::contains(places.shells, mouse);
                return free.then_some((Goal::Side(Spot { at: None, down: false, first: false, area }), area));
            }
            What::Tab(_) => None,
            What::Pane(id) => Some(id),
        };
        let panes: Vec<_> = places.panes.iter().map(|&(i, area)| (tab.panes[i].session.id, area)).collect();
        let spot = panes::spot(&panes, places.shells, mouse, moved, 28.0 * scale)?;
        Some((Goal::Side(spot), spot.area))
    }

    /// Whether every pane keeps a usable size.
    fn fits(&self, config: &Config, tree: &Tree, area: Rect) -> bool {
        let mut panes = Vec::new();
        tree.place(area, &mut panes, &mut Vec::new());
        panes.iter().all(|p| roomy(self.place(config, p.1, config.boxed()).1))
    }

    /// Returns false if there is no room.
    fn drop_held(&mut self, config: &Config, fonts: &Fonts) -> bool {
        let (Some((goal, _)), Some(held)) = (self.goal(), &self.held) else {
            self.let_go();
            return true;
        };
        let (what, here) = (held.what, self.active);
        match (what, goal) {
            (What::Tab(i), Goal::Tab(to)) => {
                let mut tab = self.tabs.remove(i);
                // Among the others it is a tab like them.
                tab.pin = None;
                let to = if to > i { to - 1 } else { to };
                self.tabs.insert(to, tab);
                self.select_tab(to);
            }
            (What::Pane(id), Goal::Tab(to)) => {
                let Some(pane) = self.tabs[here].take_pane(id) else { return true };
                self.tabs.insert(to, Tab::new(Some(pane), None));
                self.select_tab(to);
            }
            (What::Pane(id), Goal::Side(spot)) => {
                let tree = self.tabs[here].tree.clone().and_then(|tree| tree.without(id));
                let Some(tree) = tree.map(|t| t.join(Tree::Pane(id), spot.at, spot.down, spot.first)) else {
                    return true;
                };
                if !self.fits(config, &tree, self.tabs[here].places(self.area()).shells) {
                    self.let_go();
                    return false;
                }
                (self.tabs[here].tree, self.tabs[here].zoomed) = (Some(tree), false);
                self.leave();
            }
            (What::Tab(i), Goal::Side(spot)) => {
                let tree = match (self.tabs[here].tree.clone(), self.tabs[i].tree.clone()) {
                    (Some(old), Some(new)) => Some(old.join(new, spot.at, spot.down, spot.first)),
                    (old, new) => old.or(new),
                };
                let whole = self.tabs[here].places(self.area()).shells;
                if tree.as_ref().is_some_and(|tree| !self.fits(config, tree, whole)) {
                    self.let_go();
                    return false;
                }
                let Tab { panes, focus, preview, part, .. } = self.tabs.remove(i);
                self.active = if i < here { here - 1 } else { here };
                let tab = &mut self.tabs[self.active];
                if !panes.is_empty() {
                    tab.focus = tab.panes.len() + focus;
                }
                tab.panes.extend(panes);
                (tab.tree, tab.zoomed, tab.reading) = (tree, false, false);
                if tab.preview.is_none() {
                    (tab.preview, tab.part) = (preview, part);
                } else if preview.is_some() {
                    // There is only room for one, the other stays in its tab.
                    self.tabs.insert(i, Tab::new(None, preview));
                    self.active = here;
                }
                self.leave();
            }
        }
        self.layout(config, fonts);
        true
    }

    fn read(&mut self) -> Option<&mut Preview> {
        self.tabs.get_mut(self.active).and_then(Tab::read)
    }

    fn seen(&mut self) {
        if self.focused
            && let Some(tab) = self.tabs.get_mut(self.active)
        {
            let visible = tab.visible();
            tab.panes[visible].iter_mut().for_each(|p| p.alert = false);
        }
        self.window.set_title(&self.tab().map_or("ffs".into(), |t| t.label(TabLabel::Both)));
        self.window.request_redraw();
    }

    fn mouse(&self) -> (f32, f32) {
        (self.mouse.x as f32, self.mouse.y as f32)
    }

    fn action(&self) -> Option<Action> {
        self.hits.iter().rev().find(|(rect, _)| ui::contains(*rect, self.mouse())).map(|h| h.1)
    }

    fn edge(&self) -> Option<ResizeDirection> {
        if self.window.is_maximized() {
            return None;
        }
        let (x, y) = self.mouse();
        if !ui::contains([0.0, 0.0, self.size.width as f32, self.size.height as f32], (x, y)) {
            return None;
        }
        let near = 5.0 * self.scale();
        let (left, right) = (x < near, x >= self.size.width as f32 - near);
        let (top, bottom) = (y < near, y >= self.size.height as f32 - near);
        Some(match (left, right, top, bottom) {
            (true, _, true, _) => ResizeDirection::NorthWest,
            (_, true, true, _) => ResizeDirection::NorthEast,
            (true, _, _, true) => ResizeDirection::SouthWest,
            (_, true, _, true) => ResizeDirection::SouthEast,
            (true, ..) => ResizeDirection::West,
            (_, true, ..) => ResizeDirection::East,
            (_, _, true, _) => ResizeDirection::North,
            (.., true) => ResizeDirection::South,
            _ => return None,
        })
    }

    /// What is under the mouse: the line, the column, and which half of the cell.
    fn mouse_row(&self) -> Option<(Row, usize, Side)> {
        let pane = self.pane()?;
        let (x, y) = ((self.mouse.x as f32 - pane.at.0) / self.cell.w, self.mouse.y as f32 - pane.at.1);
        let row = *pane.rows.iter().rev().find(|r| r.y <= y).or(pane.rows.first())?;
        // More than one can be at the same height.
        let under = |r: &&Row| r.y == row.y && x - (r.shift as f32) < r.end as f32;
        let row = pane.rows.iter().find(under).copied().unwrap_or(row);
        let x = (x - row.shift as f32).max(row.skip as f32);
        let cols = pane.session.grid().cols;
        let end = cols.min(row.end);
        let side = if x.fract() < 0.5 && (x as usize) < end { Side::Left } else { Side::Right };
        let place = (x as usize).min(end - 1);
        let term = pane.session.term.lock();
        // The window may have more lines than another computer has sent.
        let kept = row.line >= term.topmost_line() && row.line <= term.bottommost_line();
        let order = if kept { Order::of(&term.grid()[row.line], row.skip..end) } else { None };
        Some((row, order.map_or(place, |order| order.column(place)), side))
    }

    fn link_at_mouse(&self) -> Option<Link> {
        let action = self.action();
        let pane = self.pane().filter(|_| action == self.tab().map(|t| Action::Pane(t.focus)))?;
        let (row, column, _) = self.mouse_row()?;
        // Not in the empty space right of the text.
        let y = self.mouse.y as f32 - pane.at.1 - row.y;
        if y < 0.0 || y >= self.cell.h {
            return None;
        }
        let at = Point::new(row.line, Column(column));
        let link = links::at(&pane.session.term.lock(), at, pane.session.folder.as_deref(), &self.own);
        link.filter(|link| !(pane.session.elsewhere() && matches!(link.target, Target::File(..))))
    }

    fn update_icon(&mut self) {
        let action = self.action();
        let bars = self.tab().map_or(Vec::new(), |t| t.places(self.area()).bars);
        let icon = match (self.edge(), action) {
            _ if self.moving() => CursorIcon::Grabbing,
            (Some(edge), _) => edge.into(),
            (_, Some(Action::Pane(_))) if self.link.is_some() && link_key(self.mods) => CursorIcon::Pointer,
            (_, Some(Action::Pane(_))) => CursorIcon::Text,
            (_, Some(Action::Form(Part::Field(_)))) => CursorIcon::Text,
            (_, Some(Action::PaneHead(_))) => CursorIcon::Grab,
            (_, Some(Action::Bar(i))) if bars.get(i).is_some_and(|b| b.down) => CursorIcon::RowResize,
            (_, Some(Action::Bar(_))) => CursorIcon::ColResize,
            (
                _,
                None
                | Some(
                    Action::MoveWindow
                    | Action::Dismiss
                    | Action::Nothing
                    | Action::Panel
                    | Action::Show(Show::Area | Show::Down | Show::Across),
                ),
            ) => CursorIcon::Default,
            _ => CursorIcon::Pointer,
        };
        if icon != self.icon {
            self.icon = icon;
            self.window.set_cursor(icon);
        }
    }

    /// Scrolls to what the search is at.
    fn reveal_hit(&mut self, config: &Config) {
        self.window.request_redraw();
        let Some(search) = &self.search else { return };
        let Some(hit) = search.hits.get(search.current) else { return };
        self.reveal(hit[0].0, config);
    }

    /// Shows a line, counted from the top of the scrollback. Returns the first column of it that can be seen, if any.
    fn reveal(&self, line: i32, config: &Config) -> Option<usize> {
        let pane = self.pane()?;
        let mut term = pane.session.term.lock();
        let mut blocks = pane.session.blocks();
        let line = line - term.history_size() as i32;
        let shown = |term: &_, blocks: &blocks::Blocks| {
            let field = Field { columns: usize::MAX, lines: config.input_lines, lead: 2, back: 0 };
            let rows = if pane.boxed { blocks.boxed_rows(term, field).rows } else { blocks.rows(term) };
            (rows.iter().find(|r| r.line.0 == line).map(|r| r.skip), rows.first().map_or(line, |r| r.line.0))
        };
        if let (Some(column), _) = shown(&term, &blocks) {
            return Some(column);
        }
        blocks.unfold(&term, line);
        let middle = pane.grid.lines as i32 / 2;
        let offset = (middle - line).clamp(0, term.history_size() as i32) - term.grid().display_offset() as i32;
        term.scroll_display(Scroll::Delta(offset));
        // The layout with an input box counts from the last line of output.
        while let (None, first) = shown(&term, &blocks)
            && first < line
            && term.grid().display_offset() > 0
        {
            term.scroll_display(Scroll::Delta(-1));
        }
        shown(&term, &blocks).0
    }

    /// Column and line as programs count them.
    fn mouse_cell(&self) -> Option<(usize, usize, Side)> {
        let (row, column, side) = self.mouse_row()?;
        let pane = self.pane()?;
        let term = pane.session.term.lock();
        let line = row.line.0 + term.grid().display_offset() as i32;
        Some((column, (line.max(0) as usize).min(term.screen_lines() - 1), side))
    }

    fn mouse_point(&self) -> Option<(Point, Side)> {
        let (row, column, side) = self.mouse_row()?;
        Some((Point::new(row.line, Column(column)), side))
    }

    /// Output can come much faster than a screen shows it. What answers a key is never late.
    fn redraw_for_output(&mut self) {
        match output_waits(self.last_frame, self.typed, Instant::now()) {
            Some(at) => self.next_frame = Some(self.next_frame.map_or(at, |next| next.min(at))),
            None => self.window.request_redraw(),
        }
    }

    fn blinking(&self, config: &Config) -> bool {
        config.cursor_blink && self.focused && !self.hidden && self.typed.elapsed() < BLINK_FOR
    }

    fn attach(&mut self, gpu: &Gpu) -> Result<(), String> {
        let surface = gpu.instance.create_surface(self.window.clone()).map_err(|e| e.to_string())?;
        let caps = surface.get_capabilities(&gpu.adapter);
        let see_through = [wgpu::CompositeAlphaMode::PreMultiplied, wgpu::CompositeAlphaMode::PostMultiplied];
        let alpha_mode = see_through.into_iter().find(|mode| caps.alpha_modes.contains(mode));
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: gpu.format,
            width: self.size.width.max(1),
            height: self.size.height.max(1),
            present_mode,
            alpha_mode: alpha_mode.unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&gpu.device, &config);
        self.surface = Some((surface, config));
        self.window.request_redraw();
        Ok(())
    }

    /// Windows does not say that a window is covered when it is minimized, and it keeps a size.
    fn is_seen(&self) -> bool {
        let minimized = cfg!(windows) && self.window.is_minimized() == Some(true);
        !self.hidden && !minimized && self.size.width > 0 && self.size.height > 0
    }

    fn render(
        &mut self,
        gpu: &mut Gpu,
        fonts: &mut Fonts,
        config: &Config,
        notice: Option<(&str, bool)>,
        history: Option<&History>,
        recorder: &mut Option<Recorder>,
    ) {
        let mut recorder = recorder.as_mut().filter(|r| r.window == self.window.id());
        let recording = recorder.as_ref().map(|r| r.started.elapsed());
        if !self.is_seen() || self.surface.is_none() {
            return;
        }
        self.motions.begin(config.animations.on(), config.animations.speed);
        fonts.ligatures = config.font.ligatures;
        let mut layers = self.layers(gpu, fonts, config, notice, history, recording);
        if gpu.full {
            gpu.clear_glyphs();
            layers = self.layers(gpu, fonts, config, notice, history, recording);
        }

        let Some((surface, surface_config)) = &mut self.surface else { return };
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Occluded | wgpu::CurrentSurfaceTexture::Validation => return,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Suboptimal(_) => {
                surface.configure(&gpu.device, surface_config);
                return self.window.request_redraw();
            }
            wgpu::CurrentSurfaceTexture::Timeout => return self.window.request_redraw(),
            wgpu::CurrentSurfaceTexture::Lost => {
                self.surface = None;
                if let Err(e) = self.attach(gpu) {
                    log!("{e}");
                }
                return;
            }
        };

        let bytes: &[u8] = bytemuck::cast_slice(&layers.quads);
        let vertices = match self.vertices.take() {
            Some(buffer) if buffer.size() >= bytes.len() as u64 => buffer,
            _ => gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("quads"),
                size: (bytes.len() as u64).next_power_of_two().max(64 * 1024),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        };
        gpu.queue.write_buffer(&vertices, 0, bytes);

        let view = frame.texture.create_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        gpu.draw(&mut encoder, &view, &vertices, &layers, layers.quads.len());
        gpu.queue.submit(Some(encoder.finish()));
        self.window.pre_present_notify();
        gpu.queue.present(frame);
        if let Some(recorder) = &mut recorder {
            recorder.capture(gpu, &layers, &vertices);
        }
        self.vertices = Some(vertices);

        let speed = config.animations.speed;
        let moving = |p: &Pane| p.fx.active() || (config.animations.on() && p.moves.active(&config.cursor, speed));
        let animating = self.tab().is_some_and(|t| t.panes[t.visible()].iter().any(moving));
        let animating = animating || (self.focused && self.panel.as_ref().is_some_and(|p| p.animating(config)));
        let pulsing = config.suggestions == Suggestions::Keycap
            && self.pane().and_then(|p| p.ghost.as_ref()).is_some_and(|g| g.1.elapsed() < PULSE);
        let wait = if animating || pulsing || self.motions.active() {
            Some(FRAME)
        } else {
            let breathing = (config.cursor.blink != Blink::Hard && self.blinking(config)).then_some(BREATH);
            let counting = self.panel.as_ref().filter(|p| p.counts()).map(|_| Duration::from_secs(1));
            recorder.map(|_| record::FRAME).or(breathing).or(self.settle).or(counting)
        };
        let now = Instant::now();
        (self.last_frame, self.next_frame) = (Some(now), wait.map(|wait| now + wait));

        trace("frame");
        if !self.drawn {
            self.drawn = true;
            trace(&format!(
                "window opened {:.1} ms before its first frame, at",
                self.opened.elapsed().as_secs_f64() * 1e3
            ));
        }
    }

    fn layers(
        &mut self,
        gpu: &mut Gpu,
        fonts: &mut Fonts,
        config: &Config,
        notice: Option<(&str, bool)>,
        history: Option<&History>,
        recording: Option<Duration>,
    ) -> Layers {
        let (theme, colors) = (config.theme(), config.theme().ui());
        let size = (self.size.width as f32, self.size.height as f32);
        let scale = self.scale();
        let cursor_alpha = if self.blinking(config) { config.cursor.alpha(self.typed.elapsed()) } else { 1.0 };
        // Something is open that gets the keys and the mouse.
        let covered = self.palette.is_some() || self.menu.is_some() || self.form.is_some();
        let covered = covered || self.overview.is_some();
        let in_use = self.focused && !covered && !self.panel.as_ref().is_some_and(|p| p.focused);
        let pins = config.pins.iter().enumerate().map(|(i, pin)| {
            let tab = self.tab_of_pin(pin);
            let icon = pin.icon.as_deref().and_then(ui::pin_icon);
            ui::Pin { name: pin_name(pin), icon, color: pin_color(i, pin, theme), tab }
        });
        let pins = pins.collect();
        let mut view = ui::View {
            scale,
            mouse: if (self.mouse_inside || self.moving()) && !covered { self.mouse() } else { (-1.0, -1.0) },
            maximized: self.window.is_maximized(),
            split: self.tab().is_some_and(|t| t.panes.len() > 1),
            bars: self.tab().map_or(Vec::new(), |t| t.places(self.area()).bars),
            held: self.held.as_ref().filter(|h| h.moving).map(|held| {
                let label = match held.what {
                    What::Tab(i) => self.tabs.get(i).map(|t| t.label(TabLabel::Both)),
                    What::Pane(_) => self.tab().map(|t| t.label(TabLabel::Both)),
                };
                (label.unwrap_or_default(), self.goal().map(|g| g.1))
            }),
            link: self.link.as_ref().map(|l| l.target.to_string()),
            tabs: Vec::new(),
            pins,
            newcomer: self.newcomer.clone(),
            tabs_at: self.tabs_at,
            notch: config.zen.notch,
            notch_size: config.zen.notch_size as f32 / 100.0,
            look: config.tabs,
            active: self.active,
            panes: Vec::new(),
            palette_keys: command::chord_of("palette", &config.keys),
            hints: [
                ("Command palette", "palette"),
                ("Bring back what you ran", "suggest"),
                ("Split this pane", "split"),
                ("Make it yours", "settings"),
            ]
            .map(|(name, id)| (name, command::chord_of(id, &config.keys))),
            update: match update::state() {
                State::Out(version) if config.updates => Some(version),
                _ => None,
            },
            palette: self.palette.as_ref().map(|p| ui::Palette {
                hint: match &p.branches {
                    Some((_, Want::Switch, _)) => "Change to which branch?",
                    Some((_, Want::Merge, _)) => "Merge which branch into this one?",
                    Some((_, Want::Look, _)) => "Branches, the newest first",
                    None if p.agents.as_ref().is_some_and(|a| a.1) => "Pin which one?",
                    None if p.agents.is_some() => "Go on with which session?",
                    None if p.sessions.is_some() => "Attach which session?",
                    None if p.links.is_some() || p.shells => "Which one?",
                    None => "Type a command...",
                },
                query: p.query.clone(),
                selected: p.selected,
                entries: self.entries(p, config).into_iter().map(|(icon, name, keys, _)| (icon, name, keys)).collect(),
                refresh: p.branches.as_ref().map(|_| p.refreshing),
            }),
            notice: notice.map(|(text, bad)| (text.to_owned(), bad)),
        };

        let mut motions = std::mem::take(&mut self.motions);
        let mut frame = Frame::new(gpu, fonts, &mut motions, self.cell, self.px, size);
        frame.flat = self.tabs_at == TabPlace::Hidden;
        frame.opacity = if recording.is_some() { 1.0 } else { config.see_through() };
        let whole = config.wallpaper.fit == crate::wallpaper::Fit::Whole;
        let window = [0.0, 0.0, size.0, size.1];
        frame.base(window, colors.desk);
        frame.picture(window, 1.0 - config.wallpaper.transparency as f32 / 100.0, whole);
        let animate = config.animations.on();
        let (mut anchor, mut settle) = (None, None);
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            let active = i == self.active;
            let dot = if tab.panes.iter().any(|p| p.alert) {
                Some(colors.alert)
            } else {
                let running = !active && tab.panes.iter().any(|p| p.session.blocks().running());
                running.then_some(theme.accent)
            };
            let label = tab.label(config.tabs.label);
            let (icon, about) = match (tab.panes.get(tab.focus), &tab.preview) {
                (Some(pane), _) => (ui::icon::SHELL, pane.session.about(&label)),
                (None, Some(preview)) => (ui::icon::PAGE, preview.target.to_string()),
                (None, None) => (ui::icon::SHELL, String::new()),
            };
            let more = if config.tabs.info { tab.more() } else { Vec::new() };
            view.tabs.push(ui::Tab { label, about, more, icon, dot, pinned: tab.pin.is_some() });
            if !active {
                continue;
            }
            let together = tab.together && tab.panes.len() > 1;
            for j in tab.visible() {
                let focused = j == tab.focus;
                let pane = &mut tab.panes[j];
                let term = pane.session.term.lock();
                let blocks = pane.session.blocks();
                let mut empty = false;
                let own_prompt = prompt::has_own(&config.prompt);
                let boxes = if pane.boxed {
                    let sheet = ui::sheet(pane.area, scale);
                    let across = ((sheet[2] - 2.0 * (pane.at.0 - sheet[0])) / self.cell.w).max(2.0) as usize;
                    let part = (across * config.input_width as usize / 100).clamp(across.min(20), across);
                    let whole = config.input_width >= 100;
                    // A line above the input goes from one edge to the other.
                    let whole = whole || config.flush();
                    let part = if whole { across } else { part };
                    let columns = if whole { usize::MAX } else { part };
                    find_prompt(&mut pane.prompt, &pane.session, config, &blocks, part);
                    let lines = pane.prompt.as_ref().and_then(|p| p.1.as_ref());
                    let above = lines.map_or(0, |lines| lines.len() - 1);
                    let lead = lines.map_or(2, |lines| prompt::width(&lines[above].left));
                    let field = Field { columns, lines: config.input_lines, lead, back: pane.back };
                    let Boxed { rows, first, hidden } = blocks.boxed_rows(&term, field);
                    (pane.rows, pane.hidden) = (rows, hidden);
                    empty = first == 0 && blocks.at_prompt();
                    let fits = (!whole).then_some((part, (across - part) / 2));
                    let area = Edges { area: pane.area, at: pane.at, foot: pane.foot, above, flush: config.flush() };
                    let boxes = arrange(&mut pane.rows, first, area, self.cell, scale, fits);
                    pane.input = boxes[1];
                    Some(boxes)
                } else {
                    (pane.rows, pane.hidden) = (blocks.rows(&term), (0, 0));
                    pane.rows.iter_mut().enumerate().for_each(|(i, row)| row.y = i as f32 * self.cell.h);
                    None
                };
                if pane.phone.is_some() || pane.session.peer {
                    // What does not fit here is above, like everything that was scrolled away.
                    let end = pane.area[1] + pane.area[3] - pane.at.1 - self.cell.h;
                    let below = pane.rows.last().map_or(0.0, |r| r.y - end).max(0.0);
                    if boxes.is_none() && below > 0.0 {
                        let lines = (below / self.cell.h).ceil();
                        pane.rows.iter_mut().for_each(|row| row.y -= lines * self.cell.h);
                    }
                    pane.rows.retain(|row| row.y >= 0.0);
                }
                if animate {
                    pane.fx.update(draw::screen(&term, theme, blocks.at_prompt()), &config.animations);
                } else {
                    pane.fx.clear();
                }
                let cursor = term.grid().cursor.point;
                let (at, mut room) = (cursor.column.0, usize::MAX);
                if let Some(row) = pane.rows.iter().find(|r| r.line == cursor.line && r.skip <= at && at < r.end) {
                    let order = Order::of(&term.grid()[row.line], row.skip..term.columns().min(row.end));
                    let place = order.map_or(at, |order| order.place(at));
                    let x = (place as i32 + row.shift) as f32 * self.cell.w;
                    pane.cursor = (pane.at.0 + x, pane.at.1 + row.y);
                    room = row.end - at;
                }
                let motion = if animate { config.cursor.motion } else { Motion::Jump };
                pane.moves.go(pane.cursor, motion, config.animations.speed);
                let moves = pane.moves.place(motion, config.animations.speed);
                let drawing = draw::Pane {
                    index: j,
                    term: &term,
                    blocks: &blocks,
                    rows: &pane.rows,
                    area: pane.area,
                    at: pane.at,
                    boxes,
                    hidden: pane.hidden,
                    flush: config.flush(),
                    prompt: pane.prompt.as_ref().and_then(|p| p.1.as_deref()),
                    active: focused || together,
                    focused: focused && in_use,
                    cursor_alpha,
                    cursor: &config.cursor,
                    moves: &moves,
                    steps: animate.then_some((&pane.moves, config.animations.speed)),
                    preedit: if focused { &self.preedit } else { "" },
                    fx: &pane.fx,
                    scale,
                };
                draw::terminal(&mut frame, &drawing, theme, &colors);
                draw::pictures(&mut frame, &drawing, &mut pane.session.pictures());
                if focused {
                    let mut found = Vec::new();
                    if let Some(search) = &mut self.search {
                        if let Some(wait) = search.update(&term) {
                            settle = Some(wait);
                        }
                        let history = term.history_size() as i32;
                        let (first, last) = pane.rows.iter().fold((i32::MAX, i32::MIN), |(first, last), row| {
                            (first.min(row.line.0 + history), last.max(row.line.0 + history))
                        });
                        let from = search.hits.partition_point(|hit| hit[hit.len() - 1].0 < first);
                        for (i, hit) in search.hits.iter().enumerate().skip(from).take_while(|(_, h)| h[0].0 <= last) {
                            let part =
                                |(line, range): &(i32, _)| (line - history, Clone::clone(range), i == search.current);
                            found.extend(hit.iter().map(part));
                        }
                    }
                    if let Some(select) = self.select.as_ref().filter(|select| select.session == pane.session.id) {
                        let at = select.point(&term);
                        found.push((at.line.0, at.column.0..at.column.0 + 1, true));
                    }
                    let link = self.link.as_ref().map_or(&[][..], |link| &link.cells);
                    draw::highlights(&mut frame, &drawing, &found, link, theme);
                }
                let typed = if focused { complete::typed(&term, &blocks) } else { None };
                pane.shell_suggests |= typed.as_ref().is_some_and(|t| t.suggested);
                if typed != pane.typed {
                    let on = config.suggestions != Suggestions::Off && !pane.shell_suggests;
                    let rest = typed.as_ref().filter(|t| on && t.room > 1).and_then(|t| {
                        let command = history?.suggest(&t.text, pane.session.folder.as_deref())?;
                        Some(command[t.text.len()..].to_owned())
                    });
                    pane.ghost = rest.map(|rest| (rest, Instant::now()));
                    pane.typed = typed;
                }
                if let (Some((rest, since)), Some(typed), None) = (&pane.ghost, &pane.typed, &self.suggest) {
                    let pulse = (since.elapsed().as_secs_f32() / PULSE.as_secs_f32()).min(1.0);
                    let key = (config.suggestions == Suggestions::Keycap)
                        .then(|| (pulse * std::f32::consts::PI * 3.0).sin().abs() * (1.0 - pulse));
                    draw::suggestion(&mut frame, &drawing, rest, typed.room.min(room), key, theme);
                }
                if boxes.is_some() {
                    let hint = match blocks.current() {
                        // Most commands end at once, and a word that only flashes up is noise.
                        Some((_, since)) if since.elapsed() < SETTLE => {
                            settle = Some(SETTLE - since.elapsed());
                            draw::Hint::None
                        }
                        Some((command, _)) => {
                            let name: String = command.chars().filter(|c| !c.is_control()).take(80).collect();
                            draw::Hint::Running(format!("{name} is running and gets your keys"))
                        }
                        None if blocks.starting() => draw::Hint::Muted(format!("Starting {}...", pane.session.shell)),
                        None => draw::Hint::None,
                    };
                    draw::boxes(&mut frame, &drawing, &hint, theme, &colors);
                }
                if focused {
                    anchor = Some(pane.cursor);
                    if let Some(open) = &mut self.suggest {
                        match &pane.typed {
                            Some(typed) if typed.text == open.typed => {}
                            Some(typed) => {
                                (open.typed, open.selected) = (typed.text.clone(), 0);
                                open.items = history.map_or(Vec::new(), |h| suggestions(&pane.session, &typed.text, h));
                            }
                            None => open.items.clear(),
                        }
                        if open.items.is_empty() && !complete::reading() {
                            self.suggest = None;
                        }
                    }
                }
                // The prompt says it already, or the user does not want to see it.
                let (shell, folder) = if own_prompt { Default::default() } else { pane.session.place() };
                view.panes.push(ui::PaneHead {
                    index: j,
                    area: pane.area,
                    left: pane.at.0,
                    top: pane.at.1,
                    shell,
                    folder,
                    branch: pane.session.branch.clone(),
                    took: pane.session.took.map(blocks::time),
                    focused,
                    alert: pane.alert,
                    empty: boxes.filter(|_| empty && config.welcome).map(|b| b[0]),
                    phone: pane.phone.as_ref().map(|phone| phone.name.clone()),
                    guests: match together {
                        true => "all panes of this tab".into(),
                        false => pane.guests.iter().map(|g| g.name.as_str()).collect::<Vec<_>>().join(", "),
                    },
                });
            }
        }
        let mut hits = ui::draw(&mut frame, &view, theme);
        let area = self.area();
        if let Some(tab) = self.tabs.get_mut(self.active)
            && let (Some(place), alone) = (tab.places(area).preview, tab.panes.is_empty())
            && let Some(preview) = &mut tab.preview
        {
            preview.draw(&mut frame, place, &view, alone, theme, &mut hits);
        }
        if let (Some(search), Some(pane)) = (&self.search, self.pane()) {
            ui::search(&mut frame, pane.area, search, theme, scale, view.mouse, &mut hits);
        }
        ui::draw_frame(&mut frame, &view, theme, &mut hits);
        if let Some(tab) = self.tabs.get(self.active).filter(|_| self.palette.is_none()) {
            for j in tab.visible() {
                let pane = &tab.panes[j];
                for row in &pane.rows {
                    if let Some(id) = row.block {
                        let y = pane.at.1 + row.y;
                        hits.push(([pane.at.0 - 18.0 * scale, y, 13.0 * scale, self.cell.h], Action::Block(j, id)));
                    }
                }
            }
        }
        if let Some(panel) = self.panel.as_mut().filter(|_| self.palette.is_none()) {
            panel.draw(&mut frame, config, scale, view.mouse, &mut hits);
        }
        if let Some(selected) = self.overview {
            let mouse = (self.mouse.x as f32, self.mouse.y as f32);
            let whole = self.area();
            let places = ui::overview(&mut frame, &view, selected, mouse, theme, &mut hits);
            let (px, cell) = (frame.px, frame.cell);
            for (tab, card) in self.tabs.iter().zip(places) {
                // Letters that are smaller than this are only dust.
                let k = (card[2] / whole[2]).max(5.0 * scale / px).min(1.0);
                frame.px = px * k;
                let [w, h, baseline, glyph_h] = [cell.w, cell.h, cell.baseline, cell.glyph_h].map(|v| v * k);
                frame.cell = Cell { w, h, baseline, glyph_h, stroke: cell.stroke };
                let part = |v: f32, side: usize| card[side] + (v - whole[side]) * card[side + 2] / whole[side + 2];
                let places = tab.places(whole);
                for (j, [x, y, w, h]) in places.panes {
                    let (left, top) = (part(x, 0), part(y, 1));
                    let gap = 8.0 * scale;
                    let rect =
                        [left + gap, top + gap, part(x + w, 0) - left - 2.0 * gap, part(y + h, 1) - top - 2.0 * gap];
                    frame.clip = Some(rect);
                    draw::small(&mut frame, &tab.panes[j].session.term.lock(), theme, rect);
                    frame.clip = None;
                }
                for bar in places.bars {
                    let [x, y, w, h] = bar.line;
                    let line = [part(x, 0), part(y, 1), (part(x + w, 0) - part(x, 0)).max(1.0), 0.0];
                    frame.veil([line[0], line[1], line[2], (part(y + h, 1) - line[1]).max(1.0)], 0.0, theme.fg, 0.15);
                }
                if let Some([x, y, w, h]) = places.preview {
                    let mid = (part(x + w / 2.0, 0), part(y + h / 2.0, 1));
                    frame.icon(ui::icon::PAGE, mid.0, mid.1, 28.0 * scale, colors.muted);
                }
            }
            (frame.px, frame.cell) = (px, cell);
        }
        if let (Some(open), Some(at), None) =
            (self.suggest.as_ref().filter(|s| !s.items.is_empty()), anchor, &self.palette)
        {
            ui::suggestions(&mut frame, at, &open.items, open.selected, theme, scale, view.mouse, &mut hits);
        }
        let mouse = (self.mouse.x as f32, self.mouse.y as f32);
        if let Some(menu) = &mut self.menu {
            menu.draw(&mut frame, theme, scale, mouse, &mut hits);
        }
        if let Some(form) = &self.form {
            form.draw(&mut frame, theme, scale, mouse, &mut hits);
        }
        if let Some((name, check)) = &view.newcomer {
            ui::newcomer(&mut frame, &view, (name, check), mouse, theme, &mut hits);
        }
        if let Some(time) = recording {
            frame.only_on_screen();
            ui::recording(&mut frame, time, &command::chord_of("record", &config.keys), &view, theme);
        }
        let layers = frame.finish();
        (self.hits, self.settle, self.motions) = (hits, settle, motions);
        layers
    }

    /// Tells a screen reader what is on the screen, if one is there.
    fn tell(&mut self, config: &Config, notice: Option<&str>) {
        // Taken out, so that the rest can be looked at. Both are back before anything else happens.
        let Some(mut access) = self.access.take() else { return };
        let mut said = std::mem::take(&mut self.said);
        let mut wait = None;
        access.update_if_active(|| {
            let (tree, again) = said.tree(&self.shown(config, notice), Instant::now());
            wait = again;
            tree
        });
        (self.access, self.said) = (Some(access), said);
        if let Some(wait) = wait {
            let at = Instant::now() + wait;
            self.next_frame = Some(self.next_frame.map_or(at, |next| next.min(at)));
        }
    }

    fn shown(&self, config: &Config, notice: Option<&str>) -> access::Shown {
        let mut shown = access::Shown {
            size: self.across(),
            title: self.tab().map_or("ffs".into(), |t| t.label(TabLabel::Both)),
            tabs: self.tabs.iter().map(|t| t.label(TabLabel::Both)).collect(),
            active: self.active,
            ..Default::default()
        };
        if let Some(pane) = self.pane() {
            let term = pane.session.term.lock();
            let (grid, history) = (term.grid(), term.history_size() as i64);
            let (top, end) = (term.topmost_line(), term.bottommost_line());
            let mut last = None;
            for row in pane.rows.iter().filter(|row| row.line >= top && row.line <= end) {
                // A line can be in more than one piece.
                if last.replace(row.line) == Some(row.line) {
                    continue;
                }
                let mut text = String::new();
                for column in 0..term.columns() {
                    let cell = &grid[row.line][Column(column)];
                    if row.line == grid.cursor.point.line && column == grid.cursor.point.column.0 {
                        shown.cursor = Some((shown.lines.len(), text.chars().count()));
                    }
                    if !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                        text.push(if cell.c.is_control() { ' ' } else { cell.c });
                    }
                }
                // Not the empty rest of the line, but what is left of the cursor.
                let typed = shown.cursor.filter(|c| c.0 == shown.lines.len()).map_or(0, |c| c.1);
                let long = text.trim_end().chars().count().max(typed);
                shown.lines.push((row.line.0 as i64 + history, text.chars().take(long).collect()));
            }
            (shown.session, shown.area) = (pane.session.id, pane.area);
        }
        shown.front = if let Some((name, check)) = &self.newcomer {
            format!("{name} wants to connect. It shows {check}")
        } else if let Some(form) = &self.form {
            form.said()
        } else if let Some(menu) = &self.menu {
            menu.said().to_owned()
        } else if let Some(palette) = &self.palette {
            let entries = self.entries(palette, config);
            entries.get(palette.selected).map_or("Nothing found".into(), |entry| format!("{} {}", entry.1, entry.2))
        } else if let Some(open) = &self.suggest {
            open.items.get(open.selected).map_or(String::new(), |item| item.text.clone())
        } else {
            notice.unwrap_or_default().to_owned()
        };
        shown
    }

    fn entries(&self, palette: &Palette, config: &Config) -> Vec<(char, String, String, Command)> {
        if palette.shells {
            let query = palette.query.to_lowercase();
            let all = shell::all(config);
            let names = all.iter().map(|f| (ui::icon::OS, f.name.clone(), f.is_default(config)));
            return names
                .chain([(ui::icon::WINDOW, "Azure Cloud Shell".to_owned(), false)])
                .enumerate()
                .map(|(i, (icon, name, usual))| {
                    let note = if usual { "default" } else { "" };
                    (icon, name, note.to_owned(), Command::NewTabWith(i))
                })
                .filter(|(_, name, ..)| query.split_whitespace().all(|word| name.to_lowercase().contains(word)))
                .collect();
        }
        if let Some((_, want, branches)) = &palette.branches {
            let query = palette.query.to_lowercase();
            let sign = if *want == Want::Merge { ui::icon::MERGE } else { ui::icon::BRANCH };
            return branches
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    let about = if b.current { "in use".into() } else { b.about.clone() };
                    (sign, b.name.clone(), about, Command::Branch(i))
                })
                .filter(|(_, name, ..)| query.split_whitespace().all(|word| name.to_lowercase().contains(word)))
                .collect();
        }
        if let Some((.., all)) = &palette.agents {
            let query = palette.query.to_lowercase();
            return all
                .iter()
                .enumerate()
                .map(|(i, past)| (ui::icon::ROBOT, past.title.clone(), past.about(), Command::Agent(i)))
                .filter(|(_, name, about, _)| {
                    let text = format!("{name} {about}").to_lowercase();
                    query.split_whitespace().all(|word| text.contains(word))
                })
                .collect();
        }
        if let Some((_, all)) = &palette.local {
            let query = palette.query.to_lowercase();
            return all
                .iter()
                .enumerate()
                .map(|(i, (agent, model))| (ui::icon::ROBOT, agent.name.into(), model.clone(), Command::Local(i)))
                .filter(|(_, name, model, _): &(char, String, String, Command)| {
                    let text = format!("{name} {model}").to_lowercase();
                    query.split_whitespace().all(|word| text.contains(word))
                })
                .collect();
        }
        if let Some(sessions) = &palette.sessions {
            let query = palette.query.to_lowercase();
            let all = sessions.iter().enumerate();
            return all
                .map(|(i, (_, name, about))| (ui::icon::TAB, name.clone(), about.clone(), Command::Session(i)))
                .filter(|(_, name, ..)| query.split_whitespace().all(|word| name.to_lowercase().contains(word)))
                .collect();
        }
        if let Some(peers) = &palette.peers {
            let query = palette.query.to_lowercase();
            let all = peers.iter().enumerate();
            return all
                .map(|(i, p)| (ui::icon::LAPTOP, p.name.clone(), p.computer.name.clone(), Command::Join(i)))
                .filter(|(_, name, ..)| query.split_whitespace().all(|word| name.to_lowercase().contains(word)))
                .collect();
        }
        if let Some(links) = &palette.links {
            let query = palette.query.to_lowercase();
            let folder = self.pane().and_then(|p| p.session.folder.as_deref());
            let short = |link: &Target| match link {
                Target::File(path, line) if folder.is_some_and(|f| path != f) => {
                    let path = folder.and_then(|f| path.strip_prefix(f).ok()).unwrap_or(path);
                    Target::File(path.to_owned(), *line).to_string()
                }
                _ => link.to_string(),
            };
            return links
                .iter()
                .enumerate()
                .map(|(i, link)| (ui::icon::WINDOW, short(link), String::new(), Command::Link(i)))
                .filter(|(_, name, ..)| query.split_whitespace().all(|word| name.to_lowercase().contains(word)))
                .collect();
        }
        let tabs: Vec<String> = self.tabs.iter().map(|t| t.label(TabLabel::Both)).collect();
        let mut all = command::search(&palette.query, if tabs.len() > 1 { &tabs } else { &[] }, &config.keys);
        let query = palette.query.to_lowercase();
        let saved = config.commands.iter().enumerate().filter(|(_, saved)| {
            let text = format!("{} {}", saved.name, saved.command).to_lowercase();
            query.split_whitespace().all(|word| text.contains(word))
        });
        all.extend(saved.map(|(i, s)| (ui::icon::HISTORY, s.name.clone(), "saved".into(), Command::Saved(i))));
        all
    }
}

impl App {
    pub fn new(
        proxy: EventLoopProxy<UserEvent>,
        first_dir: Option<PathBuf>,
        first_request: Option<Request>,
        resident: bool,
    ) -> Self {
        let (config, config_error) = match Config::load() {
            Ok(config) => (config, None),
            Err(e) => (Config::default(), Some(e)),
        };
        prompt::tell_shells(&config);
        let (fonts, font_error) = Fonts::new(&config.font.family);
        Self {
            _watcher: watch_config(proxy.clone()),
            keeper: restore::Keeper::new(&config),
            proxy,
            config,
            look_at_asides: None,
            looking: false,
            config_broken: config_error.is_some(),
            fonts,
            gpu: None,
            windows: HashMap::new(),
            detached: Vec::new(),
            next_session: 0,
            notice: config_error.or(font_error),
            allowed: HashSet::new(),
            denied: HashMap::new(),
            asked: None,
            told: None,
            news: crate::log::crashed().then(|| "ffs broke the last time. ffs log shows where the report is.".into()),
            history: None,
            recorder: None,
            player: None,
            saving: Vec::new(),
            clipboard: None,
            first_dir,
            first_request,
            started: false,
            resident,
            spare: None,
            warming: None,
            tray: None,
            newcomers: Vec::new(),
            drop_down: None,
            hotkey: None,
        }
    }

    fn start_gpu(&self, event_loop: &ActiveEventLoop) {
        let display = event_loop.owned_display_handle();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            #[cfg(windows)]
            if let Some(folder) = Config::data_dir() {
                let _ = wgpu::hal::dx12::kept::FOLDER.set(folder.join("shaders"));
            }
            let start = |backends: wgpu::Backends| {
                let mut descriptor = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(display.clone()));
                descriptor.backends = wgpu::Backends::from_env().unwrap_or(backends);
                // This compiles shaders at every start, for a way to draw that ffs does not use.
                descriptor.flags.remove(wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL);
                // Needed for transparent windows.
                descriptor.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
                let lost = proxy.clone();
                Gpu::new(descriptor, move || {
                    let _ = lost.send_event(UserEvent::GpuLost);
                })
            };
            let gpu = if cfg!(windows) {
                // DX12 has the lowest latency here, the rest is fallback.
                start(wgpu::Backends::DX12).or_else(|_| start(wgpu::Backends::all()))
            } else {
                start(wgpu::Backends::all())
            };
            let _ = proxy.send_event(UserEvent::GpuReady(gpu.map(Box::new)));
        });
    }

    fn open_window(&mut self, event_loop: &ActiveEventLoop, dir: &Path, env: HashMap<String, String>) {
        let there = self.keeper.old.as_ref().and_then(|old| old.tab_in(dir));
        // Another folder than the usual one was asked for, so it opens too if it is not there yet.
        if let Some(id) = self.restore(event_loop) {
            match (there, self.windows.get_mut(&id)) {
                _ if dir == self.config.start_folder() => {}
                (Some(tab), Some(win)) if tab < win.tabs.len() => win.select_tab(tab),
                _ => self.open_tab(id, dir, env, None),
            }
            return;
        }
        if let Some(id) = self.new_window(event_loop, false) {
            self.open_tab(id, dir, env, None);
            trace("shell started");
            self.present(id);
        }
    }

    /// Shows the window at the top of the screen, or hides it if it is in use.
    fn drop_down(&mut self, event_loop: &ActiveEventLoop) {
        let screen = event_loop.primary_monitor().or_else(|| event_loop.available_monitors().next());
        let height = self.config.drop_down_height as u32;
        let place = |window: &Window, resize: bool| {
            let Some(screen) = &screen else { return };
            window.set_outer_position(screen.position());
            if resize {
                let size = screen.size();
                let _ = window.request_inner_size(PhysicalSize::new(size.width, size.height * height / 100));
            }
        };
        if let Some((id, win)) = self.drop_down.and_then(|id| Some((id, self.windows.get_mut(&id)?))) {
            let hide = !win.hidden && win.focused;
            win.hidden = hide;
            if hide {
                return platform::hide(&win.window);
            }
            win.window.set_minimized(false);
            place(&win.window, false);
            win.window.set_visible(true);
            win.window.focus_window();
            win.typed = Instant::now();
            return self.windows[&id].window.request_redraw();
        }
        let Some(id) = self.new_window(event_loop, true) else { return };
        self.drop_down = Some(id);
        place(&self.windows[&id].window, true);
        let folder = self.config.start_folder();
        self.open_tab(id, &folder, platform::current_env(), None);
        self.present(id);
    }

    /// Takes the key of the settings from everywhere.
    fn take_hotkey(&mut self) {
        self.hotkey = None;
        if self.config.drop_down_key == "off" {
            return;
        }
        let taken = self.config.drop_down_key.parse::<HotKey>().map_err(|e| e.to_string()).and_then(|key| {
            let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
            manager.register(key).map_err(|e| e.to_string())?;
            Ok((manager, key))
        });
        match taken {
            Ok(taken) => self.hotkey = Some(taken),
            Err(e) => {
                log!("no key for the drop-down window: {e}");
                let key = &self.config.drop_down_key;
                self.complain(&format!("{key} cannot open the drop-down window, another program may have it."));
            }
        }
    }

    /// A window without tabs, not on the screen yet. The one at the top of the screen stays in front.
    fn new_window(&mut self, event_loop: &ActiveEventLoop, at_top: bool) -> Option<WindowId> {
        let opened = Instant::now();
        let place = Geometry::parse(&self.config.window).filter(|_| !at_top).map(|place| {
            // The screen it was on may be gone.
            let seen = |(x, y): &(i32, i32)| {
                let (x, y) = (x + place.size.0 as i32 / 2, y + 20);
                event_loop.available_monitors().any(|screen| {
                    let (at, size) = (screen.position(), screen.size());
                    (at.x..at.x + size.width as i32).contains(&x) && (at.y..at.y + size.height as i32).contains(&y)
                })
            };
            (PhysicalSize::from(place.size), place.at.filter(seen).map(PhysicalPosition::<i32>::from))
        });
        let attributes = Window::default_attributes()
            .with_title("ffs")
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_min_inner_size(LogicalSize::new(480.0, 280.0))
            .with_inner_size(LogicalSize::new(1240.0, 780.0))
            .with_window_level(level(at_top || self.config.pin_to_top));
        let attributes = match place {
            Some((size, Some(at))) => attributes.with_inner_size(size).with_position(at),
            Some((size, None)) => attributes.with_inner_size(size),
            None => attributes,
        };
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::{CornerPreference, IconExtWindows, WindowAttributesExtWindows};
            attributes
                .with_undecorated_shadow(true)
                .with_skip_taskbar(at_top)
                .with_corner_preference(CornerPreference::Round)
                .with_window_icon(winit::window::Icon::from_resource(1, None).ok())
                // Avoids a white backing surface when transparent.
                .with_no_redirection_bitmap(true)
        };
        // The name of the .desktop file, so the desktop shows its icon.
        #[cfg(target_os = "linux")]
        let attributes = winit::platform::wayland::WindowAttributesExtWayland::with_name(attributes, "ffs", "ffs");
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(e) => {
                log!("could not open a window: {e}");
                return None;
            }
        };
        // A screen with another scale changes the size on the way.
        if let Some((size, _)) = place.filter(|(size, _)| *size != window.inner_size()) {
            let _ = window.request_inner_size(size);
        }
        window.set_ime_allowed(true);
        let access = accesskit_winit::Adapter::with_event_loop_proxy(event_loop, &window, self.proxy.clone());
        platform::blur_behind(&window, self.config.blurred());
        trace("window");
        let mut win = Win {
            surface: None,
            access: Some(access),
            said: access::Said::default(),
            vertices: None,
            size: window.inner_size(),
            window,
            tabs: Vec::new(),
            active: 0,
            cell: self.usual_cell(),
            px: self.config.font.size,
            zoom: 0.0,
            focused: true,
            hidden: false,
            mods: ModifiersState::empty(),
            prefix: false,
            down: Vec::new(),
            preedit: String::new(),
            palette: None,
            menu: None,
            form: None,
            suggest: None,
            overview: None,
            search: None,
            link: None,
            select: None,
            own: own_links(&self.config),
            dragging: None,
            held: None,
            tabs_at: self.config.tabs_at(false),
            panel: None,
            newcomer: self.newcomers.first().map(|n| (n.name.clone(), n.check.clone())),
            mouse: PhysicalPosition::new(-1.0, -1.0),
            mouse_inside: false,
            hits: Vec::new(),
            hover: None,
            icon: CursorIcon::Default,
            motions: Motions::default(),
            reported: None,
            selecting: false,
            last_click: None,
            wheel: 0.0,
            key_at: None,
            typed: opened,
            next_frame: None,
            last_frame: None,
            settle: None,
            opened,
            drawn: false,
        };
        win.layout(&self.config, &self.fonts);
        let id = win.window.id();
        self.windows.insert(id, win);
        Some(id)
    }

    fn present(&mut self, id: WindowId) {
        if let (Some(gpu), Some(win)) = (&self.gpu, self.windows.get_mut(&id))
            && let Err(e) = win.attach(gpu)
        {
            self.notice = Some(e);
        }
        self.show(id);
    }

    fn show(&mut self, id: WindowId) {
        let (Some(gpu), Some(win)) = (&mut self.gpu, self.windows.get_mut(&id)) else { return };
        if !win.drawn {
            let notice = notice(&self.notice, &self.news);
            win.render(gpu, &mut self.fonts, &self.config, notice, self.history.as_ref(), &mut self.recorder);
            win.window.set_visible(true);
            win.window.focus_window();
        }
    }

    fn start_session(
        &mut self,
        id: WindowId,
        dir: &Path,
        area: Rect,
        env: HashMap<String, String>,
        shell: Option<Shell>,
    ) -> Option<Pane> {
        let win = self.windows.get(&id)?;
        let (cell, (_, grid)) = (win.cell, win.place(&self.config, area, self.config.boxed()));
        let spare = if shell.is_none() { self.take_spare(dir, &env, grid, cell) } else { None };
        let session = match spare {
            Some(session) => Ok(session),
            None => {
                self.next_session += 1;
                let other = shell.clone().map(|shell| Config { shell: Some(shell), ..self.config.clone() });
                let config = other.as_ref().unwrap_or(&self.config);
                Session::start(self.next_session, config, dir, grid, cell, env, self.proxy.clone())
            }
        };
        let pane = self.new_pane(id, area, self.config.boxed(), session)?;
        Some(Pane { shell, ..pane })
    }

    fn new_pane(&mut self, id: WindowId, area: Rect, boxed: bool, session: Result<Session, String>) -> Option<Pane> {
        let (at, grid) = self.windows.get(&id)?.place(&self.config, area, boxed);
        match session {
            Ok(session) => Some(Pane {
                session,
                shell: None,
                area,
                at,
                grid,
                phone: None,
                guests: Vec::new(),
                boxed,
                cursor: at,
                moves: Moves::default(),
                rows: Vec::new(),
                input: [0.0; 4],
                hidden: (0, 0),
                back: 0,
                foot: 0.0,
                prompt: None,
                alert: false,
                messaged: None,
                start: None,
                fx: Effects::default(),
                typed: None,
                ghost: None,
                shell_suggests: false,
                edits: None,
                aside: Aside::default(),
                told: None,
            }),
            Err(e) => {
                self.notice = Some(e);
                self.redraw_all();
                None
            }
        }
    }

    /// Opens a window for a program that has no terminal.
    #[cfg(windows)]
    fn take_guest(&mut self, event_loop: &ActiveEventLoop, guest: crate::handoff::Guest) {
        let Some(id) = self.new_window(event_loop, false) else { return };
        let win = &self.windows[&id];
        let (area, cell) = (win.area(), win.cell);
        let grid = win.place(&self.config, area, false).1;
        self.next_session += 1;
        let session = Session::adopt(self.next_session, &self.config, grid, cell, self.proxy.clone(), guest);
        let Some(pane) = self.new_pane(id, area, false, session) else {
            self.windows.remove(&id);
            return;
        };
        self.add_tab(id, Tab::new(Some(pane), None));
        trace("took a program");
        self.present(id);
    }

    fn take_spare(&mut self, dir: &Path, env: &HashMap<String, String>, grid: GridSize, cell: Cell) -> Option<Session> {
        if !self.spare.as_ref()?.is_current(env) {
            self.spare = None;
            return None;
        }
        let spare = self.spare.as_mut()?;
        if spare.grid != grid {
            spare.grid = grid;
            spare.session.resize(grid, cell);
        }
        if !spare.go_to(dir) {
            return None;
        }
        trace("took the spare shell");
        self.spare.take().map(|spare| spare.session)
    }

    fn warm_up(&mut self, grid: GridSize, cell: Cell) {
        if !self.config.prewarm || !self.config.shell_integration || self.spare.is_some() || self.warming.is_some() {
            return;
        }
        let Some(folder) = Config::data_dir() else { return };
        self.next_session += 1;
        let id = self.next_session;
        self.warming = Some((id, Vec::new()));
        let (config, proxy) = (self.config.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let started = SystemTime::now();
            let env = platform::current_env();
            let go = folder.join(format!("go-{}-{id}.txt", std::process::id()));
            let mut with_go = env.clone();
            with_go.insert("FFS_GO".into(), go.to_string_lossy().into_owned());
            let home = warm::home().unwrap_or(Path::new("."));
            let spare = Session::start(id, &config, home, grid, cell, with_go, proxy.clone())
                .map(|session| Box::new(Spare { session, grid, env, started, go }));
            let _ = proxy.send_event(UserEvent::Spare(spare));
        });
    }

    /// Before a window has its scale and zoom.
    fn usual_cell(&self) -> Cell {
        let font = &self.config.font;
        self.fonts.cell(font.size, font.line_height, font.letter_spacing)
    }

    fn open_tab(&mut self, id: WindowId, dir: &Path, env: HashMap<String, String>, shell: Option<Shell>) {
        self.open_tab_with(id, dir, env, shell, None, None);
    }

    /// Types `line` as soon as the shell is ready, and makes it the tab of a pin.
    fn open_tab_with(
        &mut self,
        id: WindowId,
        dir: &Path,
        env: HashMap<String, String>,
        shell: Option<Shell>,
        line: Option<String>,
        pin: Option<String>,
    ) {
        if let Some(tab) = self.make_tab(id, dir, env, shell, line) {
            self.add_tab(id, Tab { pin, ..tab });
        }
    }

    fn make_tab(
        &mut self,
        id: WindowId,
        dir: &Path,
        env: HashMap<String, String>,
        shell: Option<Shell>,
        line: Option<String>,
    ) -> Option<Tab> {
        let area = self.windows.get(&id).map(Win::area)?;
        let mut pane = self.start_session(id, dir, area, env, shell)?;
        pane.start_with(line);
        Some(Tab::new(Some(pane), None))
    }

    fn add_tab(&mut self, id: WindowId, tab: Tab) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        win.tabs.push(tab);
        win.layout(&self.config, &self.fonts);
        win.select_tab(win.tabs.len() - 1);
    }

    fn split(&mut self, id: WindowId, down: bool) {
        let Some(win) = self.windows.get(&id) else { return };
        let Some(tab) = win.tab().filter(|tab| tab.focus < tab.panes.len()) else { return };
        let (i, j, dir, before) = (win.active, tab.focus, self.folder(id), self.notice.is_some());
        match self.split_pane(id, (i, j), down, &dir, None) {
            Some(_) => {
                let Some(win) = self.windows.get_mut(&id) else { return };
                win.select_pane(win.tabs[i].panes.len() - 1);
            }
            None if before || self.notice.is_none() => self.say(NO_ROOM),
            None => {}
        }
    }

    /// Returns the number of the new pane, or none if there is no room or its shell does not start.
    fn split_pane(
        &mut self,
        id: WindowId,
        (i, j): (usize, usize),
        down: bool,
        dir: &Path,
        line: Option<String>,
    ) -> Option<u64> {
        let win = self.windows.get(&id)?;
        let pane = win.tabs.get(i)?.panes.get(j)?;
        let (at, area, shell) = (pane.session.id, panes::cut(pane.area, down, 0.5).1, pane.shell.clone());
        if !roomy(win.place(&self.config, area, self.config.boxed()).1) {
            return None;
        }
        let mut pane = self.start_session(id, dir, area, platform::current_env(), shell)?;
        pane.start_with(line);
        let win = self.windows.get_mut(&id)?;
        let tab = win.tabs.get_mut(i)?;
        let number = pane.session.id;
        tab.tree = tab.tree.take().map(|tree| tree.join(Tree::Pane(number), Some(at), down, false));
        tab.zoomed = false;
        tab.panes.push(pane);
        win.layout(&self.config, &self.fonts);
        Some(number)
    }

    fn close_pane(&mut self, event_loop: &ActiveEventLoop, id: WindowId, i: usize, j: usize) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let Some(tab) = win.tabs.get_mut(i).filter(|t| j < t.panes.len()) else { return };
        let gone = tab.panes[j].session.id;
        drop(tab.take_pane(gone));
        if tab.panes.is_empty() {
            return self.remove_tab(event_loop, id, i);
        }
        if i == win.active {
            win.leave();
        }
        win.layout(&self.config, &self.fonts);
    }

    fn remove_tab(&mut self, event_loop: &ActiveEventLoop, id: WindowId, i: usize) {
        let Some(win) = self.windows.get_mut(&id).filter(|w| i < w.tabs.len()) else { return };
        win.tabs.remove(i);
        if win.tabs.is_empty() {
            return self.close_window(event_loop, id);
        }
        if i < win.active || win.active == win.tabs.len() {
            win.active -= 1;
        }
        win.leave();
        win.layout(&self.config, &self.fonts);
    }

    /// Shows a file or page next to the shells of a tab, or in a new one.
    fn look_at(&mut self, id: WindowId, i: usize, target: Target, tab: bool) {
        if preview::needs_program(&target) {
            platform::open(&target);
            return self.say(&format!("Opened {}", target.name()));
        }
        let Some(win) = self.windows.get_mut(&id) else { return };
        let Some(here) = win.tabs.get_mut(i) else { return };
        if let Some(preview) = here.preview.as_mut().filter(|_| !tab) {
            preview.open(target);
            return win.window.request_redraw();
        }
        self.next_session += 1;
        let preview = Preview::new(self.next_session, target, self.proxy.clone());
        if tab {
            return self.add_tab(id, Tab::new(None, Some(preview)));
        }
        here.preview = Some(preview);
        win.layout(&self.config, &self.fonts);
    }

    fn find_preview(&mut self, id: u64) -> Option<(&mut Preview, &Window)> {
        self.windows.values_mut().find_map(|win| {
            let preview = win.tabs.iter_mut().filter_map(|t| t.preview.as_mut()).find(|p| p.id == id)?;
            Some((preview, &*win.window))
        })
    }

    fn close_preview(&mut self, event_loop: &ActiveEventLoop, id: WindowId, i: usize) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let Some(tab) = win.tabs.get_mut(i) else { return };
        if tab.panes.is_empty() {
            return self.remove_tab(event_loop, id, i);
        }
        if let Some(preview) = tab.preview.take() {
            preview.release();
            if preview.is_of_changes() {
                tab.panes.iter_mut().filter_map(|p| p.edits.as_mut()).for_each(|edits| edits.closed = true);
            }
        }
        tab.reading = false;
        win.layout(&self.config, &self.fonts);
    }

    /// From the side of a tab to a tab of its own, or back to the side of the nearest one.
    fn move_preview(&mut self, id: WindowId) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let i = win.active;
        let Some(tab) = win.tabs.get_mut(i) else { return };
        if tab.preview.is_none() {
            return self.say("There is no preview here. Ctrl+click a link or a file name to open one.");
        }
        if !tab.panes.is_empty() {
            let preview = tab.preview.take();
            tab.reading = false;
            return self.add_tab(id, Tab::new(None, preview));
        }
        let shells = |j: &usize| !win.tabs[*j].panes.is_empty();
        let Some(to) = (0..i).rev().chain(i + 1..win.tabs.len()).find(shells) else {
            return self.say("There is no tab with a shell to move it to.");
        };
        let preview = win.tabs.remove(i).preview;
        let to = if to > i { to - 1 } else { to };
        win.tabs[to].preview = preview;
        win.active = to;
        win.leave();
        win.layout(&self.config, &self.fonts);
    }

    fn drag_bar(&mut self, id: WindowId, i: usize) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let (area, mouse) = (win.area(), win.mouse());
        let Some(tab) = win.tabs.get_mut(win.active) else { return };
        let bars = tab.places(area).bars;
        let Some(&Bar { down, area: [x, y, w, h], .. }) = bars.get(i) else { return };
        let part = if down { (mouse.1 - y) / h } else { (mouse.0 - x) / w }.clamp(0.1, 0.9);
        if tab.preview.is_some() && i == bars.len() - 1 {
            tab.part = part;
        } else if let Some(tree) = &mut tab.tree {
            tree.drag(i, part);
        }
        win.layout(&self.config, &self.fonts);
    }

    fn request(&mut self, event_loop: &ActiveEventLoop, request: Request) {
        match request {
            // `resident` has answered it.
            Request::Remote(_) | Request::Sessions(_) | Request::Control(_) => {}
            Request::Open(dir) => {
                self.open_window(event_loop, &dir, platform::current_env());
                self.tell_of_detached();
            }
            Request::Show { session, tab, ask, target } => {
                let Some(target) = links::resolve(&target, None) else { return };
                if let Target::Web(url) = &target
                    && ask
                    && !links::is_here(url)
                    && !links::host(url).is_some_and(|host| self.allowed.contains(&host))
                {
                    let place = self.tab_of(session).and_then(|(id, _)| self.windows.get_mut(&id));
                    // Something half written is not thrown away for this. The agent can try again.
                    if let Some(win) = place.filter(|win| win.form.is_none()) {
                        win.form = Some(Form::page(session, url.clone()));
                        win.window.request_redraw();
                    }
                    return;
                }
                if let Some((id, i, j)) = self.find(session).or_else(|| self.agent_pane()) {
                    self.windows[&id].tabs[i].panes[j].session.tap.tell(&remote::offer(&target));
                }
                let place = self.tab_of(session).or_else(|| {
                    self.open_window(event_loop, &self.config.start_folder(), platform::current_env());
                    self.windows.keys().next().map(|id| (*id, 0))
                });
                if let Some((id, i)) = place {
                    self.look_at(id, i, target, tab);
                }
            }
            Request::Hide(session) => {
                // The list of changes is not theirs to close.
                let shown = |&(id, i): &(WindowId, usize)| {
                    let preview = self.windows[&id].tabs[i].preview.as_ref();
                    preview.is_some_and(|p| !matches!(p.target, Target::Changes(_)))
                };
                if let Some((id, i)) = self.tab_of(session).filter(shown) {
                    self.close_preview(event_loop, id, i);
                }
            }
            Request::Update(version) => self.install_update(version),
            Request::DropDown => self.drop_down(event_loop),
            Request::Quit => {
                self.keep_last();
                (self.spare, self.tray) = (None, None);
                self.detached.clear();
                if let Some(remote) = remote::get() {
                    remote.close();
                }
                self.stop_recording();
                self.windows.drain().for_each(|(_, win)| platform::hide(&win.window));
                event_loop.exit();
            }
        }
    }

    fn close_window(&mut self, event_loop: &ActiveEventLoop, id: WindowId) {
        if self.recorder.as_ref().is_some_and(|r| r.window == id) {
            self.stop_recording();
        }
        if let Some(mut win) = self.windows.remove(&id) {
            platform::hide(&win.window);
            if self.config.keep_sessions && self.resident {
                win.tabs.drain(..).for_each(|tab| self.put_away(tab));
            }
        }
        self.exit_if_done(event_loop);
    }

    fn exit_if_done(&self, event_loop: &ActiveEventLoop) {
        let stays = self.config.background || self.config.remote || !self.detached.is_empty();
        if self.windows.is_empty() && !(self.resident && stays) {
            event_loop.exit();
        }
    }

    fn put_away(&mut self, mut tab: Tab) {
        if !tab.panes.is_empty() {
            tab.preview.iter_mut().for_each(Preview::rest);
            self.detached.push(tab);
        }
    }

    /// The tab goes on without a window.
    fn detach(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WindowId,
        i: usize,
        name: Option<String>,
    ) -> Result<String, String> {
        if !self.resident {
            return Err("Another ffs runs in the background, this one cannot keep sessions.".into());
        }
        let Some(win) = self.windows.get_mut(&id) else { return Err("There is no such tab.".into()) };
        let Some(tab) = win.tabs.get_mut(i).filter(|t| !t.panes.is_empty()) else {
            return Err("Only a tab with a shell can be detached.".into());
        };
        tab.name = name.or(tab.name.take());
        let label = tab.label(TabLabel::Both);
        let tab = std::mem::replace(tab, Tab::new(None, None));
        self.put_away(tab);
        self.remove_tab(event_loop, id, i);
        let text = format!("{label} goes on in the background. Bring it back with ffs attach.");
        if self.windows.is_empty() && self.config.notifications {
            platform::notify("ffs", &text);
        }
        self.say(&text);
        Ok(text)
    }

    /// Puts a detached tab into the window used last, or a new one.
    fn reattach(&mut self, event_loop: &ActiveEventLoop, k: usize) {
        if k >= self.detached.len() {
            return;
        }
        let last = self.windows.iter().max_by_key(|(_, w)| (w.focused, w.typed)).map(|(id, _)| *id);
        let Some(id) = last.or_else(|| self.new_window(event_loop, false)) else { return };
        let mut tab = self.detached.remove(k);
        if let Some(preview) = &mut tab.preview {
            preview.refresh();
        }
        for pane in &mut tab.panes {
            (pane.phone, pane.guests) = (None, Vec::new());
        }
        self.add_tab(id, tab);
        (self.notice, self.news) = (None, None);
        match self.windows.get(&id) {
            Some(win) if win.drawn => win.window.focus_window(),
            _ => self.present(id),
        }
    }

    /// Number, name and what each detached tab does.
    fn detached_list(&self) -> Vec<(u64, String, String)> {
        let about = |tab: &Tab| {
            let busy = tab.panes.iter().find_map(|p| info(p).running);
            let panes = tab.panes.len();
            let what = busy.unwrap_or("waits for a command".into());
            if panes > 1 { format!("{panes} panes, {what}") } else { what }
        };
        self.detached.iter().map(|t| (t.panes[0].session.id, t.label(TabLabel::Both), about(t))).collect()
    }

    fn tell_of_detached(&mut self) {
        let n = self.detached.len();
        if n > 0 {
            let (them, what) =
                if n == 1 { ("it", "1 session goes".into()) } else { ("them", format!("{n} sessions go")) };
            let keys = command::chord_of("sessions", &self.config.keys);
            self.say(&format!("{what} on in the background. {keys} brings {them} back."));
        }
    }

    /// `ffs sessions`, `detach`, `attach` and `end`, after them the session of the shell and a name.
    fn sessions(&mut self, event_loop: &ActiveEventLoop, words: &str) -> Result<String, String> {
        let mut words = words.splitn(3, ' ');
        let (what, own, name) =
            (words.next().unwrap_or_default(), words.next(), words.next().unwrap_or_default().trim());
        let all = self.detached_list();
        let list =
            || all.iter().enumerate().map(|(i, s)| format!("  {}  {:<28} {}", i + 1, s.1, s.2)).collect::<Vec<_>>();
        let find = || {
            let number = name.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).filter(|&n| n < all.len());
            let lower = name.to_lowercase();
            let exact = all.iter().position(|s| s.1.to_lowercase() == lower);
            let found: Vec<usize> = (0..all.len()).filter(|&i| all[i].1.to_lowercase().contains(&lower)).collect();
            match (exact.or(number), &found[..]) {
                (Some(i), _) | (None, &[i]) => Ok(i),
                (None, []) if all.is_empty() => Err("No session is detached.".to_owned()),
                (None, []) => Err(format!("No detached session is called {name}. There are:\n{}", list().join("\n"))),
                _ => Err(format!("Which one? Say its number or name:\n{}", list().join("\n"))),
            }
        };
        match what {
            // For the tests, see test/smoke.sh.
            "poke" if *crate::TRACE => self.poke(event_loop, name),
            "detach" => {
                let session = own.and_then(|n| n.parse().ok()).unwrap_or(0);
                let place = self.find(session).ok_or("Run this in a shell of ffs, or press the key for it.")?;
                self.detach(event_loop, place.0, place.1, Some(name.to_owned()).filter(|n| !n.is_empty()))
            }
            "attach" => {
                let k = find()?;
                self.reattach(event_loop, k);
                Ok(format!("{} is back.", all[k].1))
            }
            "end" if name.is_empty() => Err("Say which one: ffs end <name>".into()),
            "end" => {
                let k = find()?;
                drop(self.detached.remove(k));
                self.exit_if_done(event_loop);
                Ok(format!("{} is over.", all[k].1))
            }
            _ if all.is_empty() => {
                Ok("No session is detached. ffs detach keeps a tab running without a window.".into())
            }
            _ => Ok(list().join("\n")),
        }
    }

    /// Does what a hand would do, and says where everything is after that.
    fn poke(&mut self, event_loop: &ActiveEventLoop, words: &str) -> Result<String, String> {
        let words: Vec<&str> = words.split(' ').collect();
        let id = self.windows.iter().max_by_key(|(_, w)| w.typed).map(|(id, _)| *id);
        match (words[..].split_first(), id) {
            (Some((&"drop-down", _)), _) => self.drop_down(event_loop),
            (Some((&"run", [command])), Some(id)) => {
                let command = command::by_id(command).ok_or("There is no such command.")?;
                self.run(event_loop, id, command);
            }
            (Some((&"type", text)), Some(id)) => self.paste(id, &text.join(" ").replace("\\n", "\n")),
            (Some((&"drag", [from, to])), Some(id)) => {
                let (from, to) = (self.spot(id, from)?, self.spot(id, to)?);
                self.mouse_moved(id, from);
                self.mouse_button(event_loop, id, MouseButton::Left, true);
                // Not in one jump, like a hand.
                for part in [0.5, 1.0] {
                    let at = PhysicalPosition::new(from.x + (to.x - from.x) * part, from.y + (to.y - from.y) * part);
                    self.mouse_moved(id, at);
                }
                self.mouse_button(event_loop, id, MouseButton::Left, false);
            }
            (Some((&"state", _)), _) => {}
            (Some((&"leave", _)), Some(id)) => self.ask_git(id, self.folder(id), git::Ask::Leave),
            (Some((&"form", text)), Some(id)) => {
                let form = self.windows.get_mut(&id).and_then(|win| win.form.as_mut()).ok_or("There is no form.")?;
                let next = match text {
                    [] => return Ok(form.said()),
                    ["Enter"] => form.key(&Key::Named(NamedKey::Enter), None, ModifiersState::empty()),
                    ["Tab"] => form.key(&Key::Named(NamedKey::Tab), None, ModifiersState::empty()),
                    text => {
                        form.insert(&text.join(" "));
                        Next::Stay
                    }
                };
                self.form_next(event_loop, id, next);
            }
            (Some((&"key", keys)), Some(id)) => {
                for key in keys {
                    let (mods, key) = match key.strip_prefix('^') {
                        Some(key) if !key.is_empty() => (ModifiersState::CONTROL, key),
                        _ => (ModifiersState::empty(), *key),
                    };
                    let key = match key {
                        "Escape" => Key::Named(NamedKey::Escape),
                        "Enter" => Key::Named(NamedKey::Enter),
                        key => Key::Character(key.into()),
                    };
                    self.select_key(id, &key, mods);
                }
                let win = &self.windows[&id];
                let text = win.pane().and_then(|pane| pane.session.term.lock().selection_to_string());
                return Ok(format!("{:?} {:?}", win.select.as_ref().map(|select| select.at), text));
            }
            (Some((&"find", query)), Some(id)) => {
                let win = self.windows.get_mut(&id).ok_or("There is no window.")?;
                win.search.as_mut().ok_or("Nothing is searched.")?.query = query.join(" ");
                self.search_again(id);
            }
            (Some((&"list", query)), Some(id)) => {
                let win = self.windows.get_mut(&id).ok_or("There is no window.")?;
                win.palette.get_or_insert_default().query = query.join(" ");
                let all = self.windows[&id].entries(self.windows[&id].palette.as_ref().unwrap(), &self.config);
                return Ok(all.into_iter().map(|e| format!("{} {}", e.1, e.2)).collect::<Vec<_>>().join("\n"));
            }
            (Some((&"choose", _)), Some(id)) => self.choose(event_loop, id, 0),
            (Some((&"more", _)), Some(id)) => {
                let all: Vec<_> = self.windows[&id].tabs.iter().map(Tab::more).collect();
                return Ok(format!("{all:?}"));
            }
            (Some((&"asks", _)), _) => return Ok(self.asks()),
            (Some((&"answer", [yes])), Some(id)) => {
                let what = self.windows[&id].form.as_ref().and_then(Form::asks_for).ok_or("Nothing is asked.")?;
                let next = if *yes == "yes" { Next::Allow(what.into()) } else { Next::Close };
                self.form_next(event_loop, id, next);
            }
            _ => return Err("poke run <command>, type <text>, drag <from> <to>, drop-down or state".into()),
        }
        // The session that was seen first is a, the next one b.
        static SEEN: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());
        let mut ids = crate::session::lock(&SEEN);
        let tabs = self.windows.values().flat_map(|w| &w.tabs).chain(&self.detached);
        for pane in tabs.flat_map(|tab| &tab.panes) {
            if !ids.contains(&pane.session.id) {
                ids.push(pane.session.id);
            }
        }
        let tab = |tab: &Tab| {
            let place = |pane: &Pane| ids.iter().position(|&id| id == pane.session.id).unwrap_or(0) as u8;
            tab.panes.iter().map(|pane| char::from(b'a' + place(pane)).to_string()).collect::<Vec<_>>().join("+")
        };
        let all = |tabs: &[Tab]| tabs.iter().map(tab).collect::<Vec<_>>().join(" ");
        let mut windows: Vec<String> = self
            .windows
            .values()
            .filter(|w| !w.hidden)
            .map(|w| {
                let form = if w.form.is_some() { " asks" } else { "" };
                format!("[{}] at {}{form}", all(&w.tabs), w.active)
            })
            .collect();
        windows.sort();
        Ok(format!("{} detached [{}]", windows.join(" "), all(&self.detached)))
    }

    /// Places have names like `tab1`, `pane0-right`, which is its right half, and `head0`, which a pane is held at.
    fn spot(&self, id: WindowId, name: &str) -> Result<PhysicalPosition<f64>, String> {
        let win = self.windows.get(&id).ok_or("no window")?;
        let (what, part) = name.split_once('-').unwrap_or((name, ""));
        let end = what.find(|c: char| c.is_ascii_digit()).ok_or("a place has a number")?;
        let i: usize = what[end..].parse().map_err(|_| "a place has a number")?;
        let action = match &what[..end] {
            "tab" => Action::Tab(i),
            "pane" => Action::Pane(i),
            "head" => Action::PaneHead(i),
            _ => return Err(format!("There is no place {name}.")),
        };
        let [x, y, w, h] = win.hits.iter().find(|hit| hit.1 == action).ok_or(format!("{name} is not there"))?.0;
        let across = match part {
            "left" => 0.1,
            "right" => 0.9,
            _ => 0.5,
        };
        Ok(PhysicalPosition::new((x + w * across) as f64, (y + h * 0.5) as f64))
    }

    /// A pane of a tab without a window.
    fn find_detached(&self, session: u64) -> Option<(usize, usize)> {
        let has = |tab: &Tab| tab.panes.iter().position(|p| p.session.id == session);
        self.detached.iter().enumerate().find_map(|(k, tab)| Some((k, has(tab)?)))
    }

    /// Returns the event if the session is not one of those without a window.
    fn detached_event(&mut self, event_loop: &ActiveEventLoop, session: u64, event: TermEvent) -> Option<TermEvent> {
        let Some((k, j)) = self.find_detached(session) else { return Some(event) };
        let cell = self.usual_cell();
        let pane = &mut self.detached[k].panes[j];
        match Self::answer(&pane.session, pane.grid.window_size(cell), &self.config, event) {
            Some(TermEvent::Title(title)) => pane.session.title = short_title(title),
            Some(TermEvent::Bell) => self.call_user(session, "wants your attention"),
            Some(TermEvent::ChildExit(_) | TermEvent::Exit) => {
                drop(self.detached[k].take_pane(session));
                if self.detached[k].panes.is_empty() {
                    self.detached.remove(k);
                    self.exit_if_done(event_loop);
                }
            }
            _ => {}
        }
        None
    }

    fn folder(&self, id: WindowId) -> PathBuf {
        let folder = self.windows.get(&id).and_then(Win::pane).and_then(own_folder);
        folder.unwrap_or_else(|| self.config.start_folder())
    }

    fn load_wallpaper(&mut self) {
        let wallpaper = self.config.wallpaper.clone();
        self.player = None;
        if wallpaper.image.is_empty() {
            if let Some(gpu) = &mut self.gpu {
                gpu.set_wallpaper(None);
            }
            return;
        }
        let (theme, proxy) = (self.config.theme(), self.proxy.clone());
        if video::is_video(&wallpaper.image) {
            self.player = Some(Player::new(wallpaper, theme, !self.config.animations.on(), proxy));
            return;
        }
        std::thread::spawn(move || {
            let picture = crate::wallpaper::load(&wallpaper, theme);
            let _ = proxy.send_event(UserEvent::Wallpaper(wallpaper, picture));
        });
    }

    fn reload_config(&mut self) {
        let config = match Config::load() {
            Ok(config) => config,
            Err(e) => {
                self.notice = Some(e);
                self.config_broken = true;
                return self.redraw_all();
            }
        };
        if config == self.config && !self.config_broken {
            return;
        }
        self.config_broken = false;
        self.notice = None;
        self.apply(config);
    }

    /// The place of the window in use, for all that open later.
    fn place_here(&self) -> Option<Geometry> {
        let windows = self.windows.iter().filter(|(id, _)| Some(**id) != self.drop_down);
        let window = &windows.max_by_key(|(_, w)| (w.focused, w.typed))?.1.window;
        let at = window.outer_position().ok().map(|at| (at.x, at.y));
        Some(Geometry { size: window.inner_size().into(), at })
    }

    fn apply(&mut self, mut config: Config) {
        if config.window == "here"
            && let Some(place) = self.place_here()
        {
            config.window = place.to_string();
            let text = settings::file_text();
            let text = text.and_then(|text| settings::find("window").expect("a setting").write(&text, &config.window));
            match text.and_then(|text| settings::save(&text)) {
                Ok(()) => self.say("New windows open with this size, in this place."),
                Err(e) => self.complain(&e),
            }
        }
        if config.font.family != self.config.font.family {
            self.load_fonts(&config.font.family);
        }
        let old = std::mem::replace(&mut self.config, config);
        let shell = |c: &Config| (c.shell.clone(), c.shell_integration, c.prewarm, c.scrollback);
        if shell(&old) != shell(&self.config) {
            // Also one that is still starting.
            (self.spare, self.warming) = (None, None);
        }
        if old.links != self.config.links {
            let own = own_links(&self.config);
            self.windows.values_mut().for_each(|win| win.own = own.clone());
        }
        if old.drop_down_key != self.config.drop_down_key {
            self.take_hotkey();
        }
        if old.prompt != self.config.prompt {
            // It may have been added a moment ago, by another ffs.
            prompt::reload();
        }
        prompt::tell_shells(&self.config);
        self.update_tray();
        self.load_effects();
        if old.remote != self.config.remote {
            self.switch_remote(true);
        }
        if old.sign_in != self.config.sign_in
            && let Err(e) = platform::start_at_sign_in(self.config.sign_in)
        {
            self.notice = Some(format!("Could not change what starts when you sign in: {e}"));
        }
        self.detached.iter().flat_map(|t| &t.panes).for_each(|p| p.session.configure(&self.config));
        for tab in self.windows.values_mut().flat_map(|w| &mut w.tabs).chain(&mut self.detached) {
            tab.pin = tab.pin.take().filter(|tab| self.config.pins.iter().any(|pin| pin.key() == *tab));
        }
        let picture = |c: &Config| {
            // Videos stand still without animations.
            let moves = video::is_video(&c.wallpaper.image) && c.animations.on();
            (c.wallpaper.image.clone(), c.wallpaper.style, c.wallpaper.blur, c.theme.clone(), moves)
        };
        if picture(&old) != picture(&self.config) {
            self.load_wallpaper();
        }
        self.follow_agents();
        for (id, win) in &mut self.windows {
            if old.pin_to_top != self.config.pin_to_top && Some(*id) != self.drop_down {
                win.window.set_window_level(level(self.config.pin_to_top));
            }
            if old.blurred() != self.config.blurred() {
                platform::blur_behind(&win.window, self.config.blurred());
            }
            if old.animations != self.config.animations
                && let Some(panel) = &mut win.panel
            {
                panel.restart_demos();
            }
            win.layout(&self.config, &self.fonts);
            for pane in win.tabs.iter_mut().flat_map(|t| &mut t.panes) {
                pane.session.configure(&self.config);
                (pane.typed, pane.ghost) = (None, None);
            }
        }
        self.redraw_all();
    }

    /// On a thread of its own, because the first time makes a certificate.
    fn switch_remote(&self, code: bool) {
        let (Some(remote), on, proxy) = (remote::get(), self.config.remote, self.proxy.clone()) else { return };
        std::thread::spawn(move || {
            let done = if on {
                // Already open if a shell has turned it on, and then there is a code too.
                let new = !remote.is_open();
                remote.open().and_then(|()| if new && code { remote.new_code() } else { Ok(()) })
            } else {
                remote.close();
                Ok(())
            };
            let ask = done.map_or_else(Ask::Failed, |()| Ask::Changed);
            let _ = proxy.send_event(UserEvent::Remote(ask));
        });
    }

    fn remote(&mut self, event_loop: &ActiveEventLoop, ask: Ask) {
        match ask {
            Ask::Sessions(reply) => {
                let tabs = self.windows.values().flat_map(|w| &w.tabs).chain(&self.detached);
                let panes = tabs.flat_map(|t| &t.panes);
                let mut all: Vec<Info> = panes.map(info).collect();
                all.sort_by_key(|info| info.id);
                let _ = reply.try_send(all);
            }
            Ask::Open(dir, pin, reply) => {
                let pin = pin.and_then(|key| self.config.pins.iter().find(|pin| pin.key() == key).cloned());
                let line = pin.as_ref().and_then(Pin::line);
                let key = pin.as_ref().filter(|_| line.is_some()).map(Pin::key);
                // An agent cannot use the same session twice.
                let mut tabs = self.windows.values().flat_map(|w| &w.tabs).chain(&self.detached);
                let there = tabs.find(|t| key.is_some() && t.pin == key);
                if let Some(pane) = there.and_then(|t| t.panes.get(t.focus)) {
                    let _ = reply.try_send(Ok(pane.session.id));
                    return;
                }
                let all = |app: &Self| -> Vec<u64> {
                    let panes = app.windows.values().flat_map(|w| &w.tabs).flat_map(|t| &t.panes);
                    panes.map(|p| p.session.id).collect()
                };
                let before = all(self);
                if self.windows.is_empty() && line.is_some() {
                    self.new_window(event_loop, false);
                }
                match self.windows.iter().max_by_key(|(_, w)| w.typed).map(|(id, w)| (*id, w.active)) {
                    Some((id, active)) => {
                        self.open_tab_with(id, &dir, platform::current_env(), None, line, key);
                        let new = self.windows.get(&id).is_some_and(|win| !win.drawn);
                        if new {
                            self.present(id);
                        }
                        // Whoever sits here keeps the tab they are in.
                        if let Some(win) = self.windows.get_mut(&id) {
                            win.select_tab(active);
                        }
                    }
                    None => self.open_window(event_loop, &dir, platform::current_env()),
                }
                let opened = all(self).into_iter().find(|id| !before.contains(id));
                let _ = reply.try_send(opened.ok_or(self.notice.clone().unwrap_or("No shell started.".into())));
            }
            Ask::Attach(session, reply) => {
                let there = self.find(session).map(|(id, i, j)| &self.windows[&id].tabs[i].panes[j]);
                let there = there.or_else(|| self.find_detached(session).map(|(k, j)| &self.detached[k].panes[j]));
                let wire = there.map(|pane| {
                    let session = &pane.session;
                    Wire::new(session.term.clone(), session.tap.clone(), session.pty.clone())
                });
                let _ = reply.try_send(wire);
            }
            Ask::Size { session, viewer, phone, size, shared, fit } => {
                if let Some((k, j)) = self.find_detached(session) {
                    // Nobody looks at it here, so the last one that does has the size.
                    if let Some(size) = size {
                        let cell = self.usual_cell();
                        let pane = &mut self.detached[k].panes[j];
                        pane.grid = size;
                        pane.session.resize(size, cell);
                    }
                    return;
                }
                let Some((id, i, j)) = self.find(session) else { return };
                let Some(win) = self.windows.get_mut(&id) else { return };
                // A phone would make the window as narrow as itself, and what programs print then stays cut off.
                let size = size.filter(|_| shared || fit);
                let pane = &mut win.tabs[i].panes[j];
                let guests = pane.guests.len();
                pane.guests.retain(|guest| guest.viewer != viewer);
                match size {
                    Some(size) if shared => pane.guests.push(Phone { viewer, name: phone, size }),
                    Some(size) => pane.phone = Some(Phone { viewer, name: phone, size }),
                    None if pane.phone.as_ref().is_some_and(|p| p.viewer == viewer) => pane.phone = None,
                    None if pane.guests.len() < guests => {}
                    None => return,
                }
                win.layout(&self.config, &self.fonts);
            }
            Ask::Join(peer) => self.join(event_loop, peer),
            Ask::Choose(mut peers) => {
                if peers.len() < 2 {
                    return match peers.pop() {
                        Some(peer) => self.join(event_loop, peer),
                        None => self.say("The other computer has no open session."),
                    };
                }
                let Some(win) = self.windows.values_mut().max_by_key(|w| w.typed) else { return };
                win.palette = Some(Palette { peers: Some(peers), ..Palette::default() });
                win.window.request_redraw();
            }
            Ask::Say(text) => self.say(&text),
            Ask::Approve(newcomer) => {
                self.newcomers.push(newcomer);
                // The code is used up.
                self.windows.values_mut().filter_map(|w| w.panel.as_mut()).for_each(Panel::forget_phones);
                if self.windows.is_empty() {
                    self.open_window(event_loop, &self.config.start_folder(), platform::current_env());
                }
                self.show_newcomer();
                if !self.windows.values().any(|w| w.focused) {
                    platform::notify("A device wants to connect", "Open ffs to allow it or to refuse.");
                    let ask = Some(UserAttentionType::Critical);
                    self.windows.values().for_each(|w| w.window.request_user_attention(ask));
                }
            }
            Ask::Changed => {
                self.windows.values_mut().filter_map(|w| w.panel.as_mut()).for_each(Panel::forget_phones);
                self.show_newcomer();
            }
            Ask::Failed(e) => self.complain(&e),
            Ask::ShowCode => {
                if self.windows.is_empty() {
                    self.open_window(event_loop, &self.config.start_folder(), platform::current_env());
                }
                let Some((id, _)) = self.tab_of(0) else { return };
                let Some(win) = self.windows.get_mut(&id) else { return };
                let mut panel = Panel::new();
                panel.show(settings::PHONE);
                // The shell that asked for it goes on.
                panel.focused = false;
                win.panel = Some(panel);
                win.window.request_redraw();
            }
        }
    }

    /// Opens a session of another computer in a tab.
    fn join(&mut self, event_loop: &ActiveEventLoop, peer: Peer) {
        if self.windows.is_empty() {
            self.open_window(event_loop, &self.config.start_folder(), platform::current_env());
        }
        let Some((&id, win)) = self.windows.iter().max_by_key(|(_, w)| w.typed) else { return };
        let (area, cell) = (win.area(), win.cell);
        let grid = win.place(&self.config, area, false).1;
        self.next_session += 1;
        let session = Session::join(self.next_session, &self.config, grid, cell, self.proxy.clone(), peer);
        if let Some(pane) = self.new_pane(id, area, false, session) {
            self.add_tab(id, Tab::new(Some(pane), None));
        }
    }

    fn show_newcomer(&mut self) {
        self.newcomers.retain(|n| n.until > Instant::now());
        let first = self.newcomers.first().map(|n| (n.name.clone(), n.check.clone()));
        for win in self.windows.values_mut() {
            win.newcomer.clone_from(&first);
            win.window.request_redraw();
        }
    }

    fn answer_newcomer(&mut self, allow: bool) {
        if !self.newcomers.is_empty() {
            let newcomer = self.newcomers.remove(0);
            let _ = newcomer.reply.try_send(allow);
        }
        self.show_newcomer();
    }

    /// To the tab of a pin, which is opened if it is not there.
    fn open_pin(&mut self, event_loop: &ActiveEventLoop, id: WindowId, i: usize) {
        let (Some(pin), Some(win)) = (self.config.pins.get(i).cloned(), self.windows.get_mut(&id)) else { return };
        if let Some(tab) = win.tab_of_pin(&pin) {
            return win.select_tab(tab);
        }
        if let Some(k) = self.detached.iter().position(|t| t.pin.as_ref() == Some(&pin.key())) {
            return self.reattach(event_loop, k);
        }
        let folder = Path::new(&pin.folder);
        if !folder.is_dir() {
            let text = format!("The folder {} is gone. Choose another one in the settings.", pin.folder);
            return self.complain(&text);
        }
        self.open_tab_with(id, folder, platform::current_env(), None, pin.line(), Some(pin.key()));
    }

    /// Pins a tab, or takes its pin away.
    fn pin_tab(&mut self, id: WindowId, i: usize) {
        let Some(tab) = self.windows.get_mut(&id).and_then(|w| w.tabs.get_mut(i)) else { return };
        let mut pins = self.config.pins.clone();
        if let Some(pin) = tab.pin.take() {
            pins.retain(|p| p.key() != pin);
            return self.set_pins(&pins);
        }
        let pane = tab.panes.get(tab.focus);
        let Some((pane, place)) = pane.and_then(|pane| Some((pane, pane.place()?))) else {
            return self.say("Only a tab with a shell that says its folder can be pinned.");
        };
        let session = pane.session.id;
        let Some((agent, known, since)) = pane.agent() else {
            let folder = place.folder.to_string_lossy().into_owned();
            return self.add_pin(Some(session), Pin { folder, ..Pin::default() });
        };
        self.ask_agents(id, move || {
            agents::News::Pin(session, agents::pin_of_running(&place.folder, agent, known, since))
        });
    }

    /// For the tab with this shell, or without a tab so far.
    fn add_pin(&mut self, session: Option<u64>, pin: Pin) {
        let (key, mut pins) = (pin.key(), self.config.pins.clone());
        if !pins.iter().any(|p| p.key() == key) {
            if pins.len() >= PINS {
                return self.say(&format!("There is room for {PINS} pins. Take one away in the settings, under Tabs."));
            }
            pins.push(pin);
        }
        if let Some((id, i, _)) = session.and_then(|session| self.find(session)) {
            let tabs = &mut self.windows.get_mut(&id).expect("it was found").tabs;
            // Another tab may have this pin already.
            if !tabs.iter().any(|t| t.pin.as_ref() == Some(&key)) {
                tabs[i].pin = Some(key);
            }
        }
        self.set_pins(&pins);
    }

    /// Looking for agents and their sessions takes a moment.
    fn ask_agents(&self, id: WindowId, ask: impl FnOnce() -> agents::News + Send + 'static) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || drop(proxy.send_event(UserEvent::Agents(id, ask()))));
    }

    fn agent_news(&mut self, id: WindowId, news: agents::News) {
        if let agents::News::Pin(session, pin) = news {
            if pin.session.is_none() {
                self.say("Pinned. It has no saved session yet, so the pin starts a new one.");
            }
            return self.add_pin(Some(session), pin);
        }
        let Some(win) = self.windows.get_mut(&id) else { return };
        // Something else was opened in the meantime.
        if win.menu.is_some() || win.palette.is_some() || win.form.is_some() {
            return;
        }
        match news {
            agents::News::Installed(at, place, all) => {
                win.menu = Some(Menu::of_agents(at, place, all, self.config.pins.len()));
            }
            agents::News::Sessions(_, _, all) if all.is_empty() => {
                return self.say("No agent has an old session in this folder.");
            }
            agents::News::Sessions(place, pin, all) => {
                win.palette = Some(Palette { agents: Some((place, pin, all)), ..Palette::default() });
                self.news = None;
            }
            agents::News::Local(_, Err(e)) => return self.complain(&e),
            agents::News::Local(place, Ok(all)) => {
                win.palette = Some(Palette { local: Some((place, all)), ..Palette::default() });
            }
            agents::News::Worktree(place, all) => win.form = Some(Form::worktree(place.folder, place.shell, &all)),
            agents::News::Pin(..) => {}
        }
        self.redraw_all();
    }

    fn set_pins(&mut self, pins: &[Pin]) {
        let text = settings::file_text().and_then(|text| settings::write_pins(&text, pins));
        self.change(text, true);
        self.redraw_all();
    }

    fn choose_pin(&self, i: usize) {
        let from = self.config.pins.get(i).map(|pin| PathBuf::from(&pin.folder)).unwrap_or_default();
        self.choose_folder("Choose a folder to pin", &from, move |folder| UserEvent::Pinned(i, folder));
    }

    fn choose_folder(&self, title: &str, from: &Path, done: impl FnOnce(PathBuf) -> UserEvent + Send + 'static) {
        let mut dialog = rfd::AsyncFileDialog::new().set_title(title);
        if from.is_dir() {
            dialog = dialog.set_directory(from);
        }
        let (dialog, proxy) = (dialog.pick_folder(), self.proxy.clone());
        std::thread::spawn(move || {
            if let Some(folder) = pollster::block_on(dialog) {
                let _ = proxy.send_event(done(folder.path().to_owned()));
            }
        });
    }

    /// Another terminal like this one: the same shell in the same folder.
    fn copy_tab(&mut self, id: WindowId, i: usize) {
        let pane = self.windows.get(&id).and_then(|w| w.tabs.get(i)).and_then(|t| t.panes.get(t.focus));
        let (folder, shell) = pane.map_or((None, None), |p| (own_folder(p), p.shell.clone()));
        let folder = folder.unwrap_or_else(|| self.config.start_folder());
        self.open_tab(id, &folder, platform::current_env(), shell);
    }

    /// Opens the menu of what was clicked with the right button.
    fn open_menu(&mut self, id: WindowId, action: Action) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let at = win.mouse();
        let menu = match action {
            Action::Tab(i) | Action::CloseTab(i) | Action::PinTab(i) => {
                let Some(tab) = win.tabs.get(i) else { return };
                let pane = tab.panes.get(tab.focus);
                let clicked = Clicked {
                    tab: i,
                    others: others(&win.tabs, i).len(),
                    pinned: tab.pin.is_some(),
                    place: pane.and_then(Pane::place),
                    agent: pane.and_then(Pane::agent).map(|(agent, ..)| agent),
                    has_shell: pane.is_some(),
                    pins: self.config.pins.len(),
                };
                Menu::of_tab(at, clicked)
            }
            Action::Pin(i) => {
                let Some(pin) = self.config.pins.get(i) else { return };
                let place = Place { folder: PathBuf::from(&pin.folder), shell: None };
                Menu::of_pin(at, i, win.tab_of_pin(pin), place)
            }
            Action::Pane(j) | Action::PaneHead(j) | Action::ClosePane(j) => {
                win.select_pane(j);
                let split = win.tab().is_some_and(|t| t.panes.len() > 1);
                let Some(pane) = win.pane() else { return };
                let selected = pane.session.term.lock().selection_to_string().is_some_and(|text| !text.is_empty());
                let branch = pane.session.branch.as_deref();
                let chord = |id: &str| command::chord_of(id, &self.config.keys);
                Menu::of_pane(at, j, (selected, split, branch), pane.place(), chord)
            }
            Action::Git(j) => {
                win.select_pane(j);
                return self.git_menu(id, at);
            }
            _ => return,
        };
        win.menu = Some(menu);
        win.window.request_redraw();
    }

    fn choose_entry(&mut self, event_loop: &ActiveEventLoop, id: WindowId, i: usize) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        // One that is not possible right now leaves the menu open.
        let Some(act) = win.menu.as_ref().and_then(|menu| menu.act(i)) else { return };
        let Some(menu) = win.menu.take() else { return };
        win.window.request_redraw();
        let repo = menu.repo.clone().unwrap_or_default();
        match act {
            Act::Run(name) => {
                if let Some(command) = command::by_id(name) {
                    self.run(event_loop, id, command);
                }
            }
            Act::Paste => self.run(event_loop, id, Command::Paste),
            Act::CloseTab(i) => self.close_tab(event_loop, id, i),
            Act::CloseOthers(i) => {
                // From the last one, so the others keep their places.
                for other in others(&win.tabs, i).into_iter().rev() {
                    self.close_tab(event_loop, id, other);
                }
            }
            Act::CopyTab(i) => self.copy_tab(id, i),
            Act::PinTab(i) => self.pin_tab(id, i),
            Act::OpenPin(i) => self.open_pin(event_loop, id, i),
            Act::LookOfPin(i) => {
                let mut panel = Panel::new();
                panel.show(settings::TABS);
                panel.pin = Some(i);
                win.panel = Some(panel);
            }
            Act::Agents(place) => {
                self.ask_agents(id, move || agents::News::Installed(menu.at, place, agents::installed()));
            }
            Act::Agent(agent, place) => self.open_agent(id, &place, agent, None),
            Act::Worktree(place) => self.ask_agents(id, move || agents::News::Worktree(place, agents::installed())),
            Act::Local(place) => {
                let config = self.config.clone();
                self.ask_agents(id, move || agents::News::Local(place, agents::with_local(&config)));
            }
            Act::AskLeave => win.form = Some(Form::leave(repo)),
            Act::Sessions(place, pin) => {
                self.say("Looking for sessions...");
                self.ask_agents(id, move || {
                    let mut all = if pin { agents::fresh() } else { Vec::new() };
                    all.extend(agents::sessions(&place.folder));
                    agents::News::Sessions(place, pin, all)
                });
            }
            Act::Unpin(i) => drop(self.unpin(id, i)),
            Act::DropPin(i) => {
                if let Some(tab) = self.unpin(id, i) {
                    self.close_tab(event_loop, id, tab);
                }
            }
            Act::ClosePane(j) => {
                let i = win.active;
                self.close_pane(event_loop, id, i, j);
            }
            Act::GitMenu => self.git_menu(id, menu.at),
            Act::Commit(push) => self.ask_git(id, repo, git::Ask::Commit(push)),
            Act::Branches(want) => self.ask_git(id, repo, git::Ask::Branches(want, false)),
            Act::Draft => self.ask_git(id, repo, git::Ask::Draft),
            Act::Changes => self.ask_git(id, repo, git::Ask::Changes),
            Act::History => self.ask_git(id, repo, git::Ask::History),
            Act::NewBranch => self.ask_git(id, repo, git::Ask::NewBranch),
            Act::Rename(name) => win.form = Some(Form::rename(repo, name)),
            Act::AskDelete(name) => win.form = Some(Form::delete(repo, name, false)),
            Act::AskDiscard => win.form = Some(Form::discard(repo)),
            Act::Git(what) => self.do_git(id, repo, what),
        }
    }

    /// In a tab of its own.
    fn open_agent(&mut self, id: WindowId, place: &Place, agent: &'static Agent, session: Option<&str>) {
        let (shell, line) = (place.shell.clone(), agent.line(session));
        self.open_tab_with(id, &place.folder, platform::current_env(), shell, Some(line), None);
    }

    /// Takes a pin away. Returns the tab that it had.
    fn unpin(&mut self, id: WindowId, i: usize) -> Option<usize> {
        let mut pins = self.config.pins.clone();
        let gone = (i < pins.len()).then(|| pins.remove(i))?;
        let tab = self.windows.get(&id)?.tab_of_pin(&gone);
        self.set_pins(&pins);
        tab
    }

    /// The menu of the repository that the pane in use is in.
    fn git_menu(&mut self, id: WindowId, at: (f32, f32)) {
        let Some(pane) = self.windows.get(&id).and_then(Win::pane) else { return };
        if pane.session.peer {
            return self.say("This terminal is on another computer. Its branches can only be changed there.");
        }
        let Some(folder) = own_folder(pane) else {
            return self.say("This shell does not say which folder it is in, so git has nothing to look at.");
        };
        let branch = shell::branch(&folder);
        let menu = match &branch {
            Some(name) => Menu::of_git(at, folder.clone(), Some(name), None),
            None => Menu::of_folder_without_git(at, folder.clone()),
        };
        if let Some(win) = self.windows.get_mut(&id) {
            win.menu = Some(menu);
            win.window.request_redraw();
        }
        if branch.is_some() {
            self.ask_git(id, folder, git::Ask::Status);
        }
    }

    /// The answer comes as an event, because it can take a while.
    fn ask_git(&self, id: WindowId, repo: PathBuf, ask: git::Ask) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let news = Box::new(git::ask(&repo, ask));
            let _ = proxy.send_event(UserEvent::Git(id, repo, news));
        });
    }

    fn do_git(&mut self, id: WindowId, repo: PathBuf, what: Do) {
        self.say(what.doing());
        self.ask_git(id, repo, git::Ask::Do(what));
    }

    fn form_next(&mut self, event_loop: &ActiveEventLoop, id: WindowId, next: Next) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        match next {
            Next::Stay => {}
            Next::Close => {
                let asked = win.form.take().and_then(|form| form.asks_for().map(str::to_owned));
                if let Some(what) = asked {
                    self.answer_asked(event_loop, &what, false);
                }
            }
            Next::Allow(what) => {
                win.form = None;
                self.answer_asked(event_loop, &what, true);
            }
            Next::Paste => {
                let text = self.clipboard().and_then(|c| c.get_text().ok()).unwrap_or_default();
                if let Some(form) = self.windows.get_mut(&id).and_then(|w| w.form.as_mut()) {
                    form.insert(&text);
                }
            }
            Next::Refresh(there) => {
                if let Some(repo) = win.form.as_ref().map(|form| form.repo.clone()) {
                    self.ask_git(id, repo, git::Ask::Names(there));
                }
            }
            Next::Type(text) => {
                win.form = None;
                self.type_in(id, |mode| Some(keys::paste(&text, mode)));
            }
            Next::Look(session, url) => {
                win.form = None;
                self.allowed.extend(links::host(&url));
                let (target, place) = (Target::Web(url), self.tab_of(session));
                if let Some((id, i, j)) = self.find(session).or_else(|| self.agent_pane()) {
                    self.windows[&id].tabs[i].panes[j].session.tap.tell(&remote::offer(&target));
                }
                if let Some((id, i)) = place {
                    self.look_at(id, i, target, false);
                }
            }
            Next::PromptFile => {
                let dialog = rfd::AsyncFileDialog::new()
                    .set_title("Choose a theme of Oh My Posh")
                    .add_filter("Themes", &["json"])
                    .pick_file();
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    if let Some(file) = pollster::block_on(dialog) {
                        let _ = proxy.send_event(UserEvent::PromptFile(id, file.path().to_owned()));
                    }
                });
            }
            Next::Prompt(from, name) => {
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let done = prompt::add(&from, Some(name.as_str()).filter(|name| !name.is_empty()));
                    let _ = proxy.send_event(UserEvent::Prompt(id, done));
                });
            }
            Next::Save(name, command) => {
                win.form = None;
                let text = settings::file_text().and_then(|text| settings::write_command(&text, &name, &command));
                let good = text.is_ok();
                self.change(text, true);
                if good && self.notice.is_none() {
                    self.say(&format!("Saved. {name} is in the command palette now."));
                }
            }
            Next::Ask(question) => {
                let shell = win.pane().map_or(String::new(), |pane| pane.session.shell.clone());
                let (config, proxy) = (self.config.clone(), self.proxy.clone());
                std::thread::spawn(move || {
                    let _ = proxy.send_event(UserEvent::Answer(id, local::ask(&config, &shell, &question)));
                });
            }
            Next::Worktree(branch, what) => {
                if let Some(repo) = win.form.as_ref().map(|form| form.repo.clone()) {
                    self.ask_git(id, repo, git::Ask::Worktree(branch, what));
                }
            }
            Next::Go(what) => {
                let what = if matches!(what, Do::RemoveWorktree(_)) { git::Ask::Leave } else { git::Ask::Do(what) };
                if let Some(repo) = win.form.as_ref().map(|form| form.repo.clone()) {
                    self.ask_git(id, repo, what);
                }
            }
        }
    }

    /// The repository gets a terminal, those in the worktree are closed, and then it is removed.
    fn leave_worktree(&mut self, event_loop: &ActiveEventLoop, id: WindowId, main: PathBuf, root: &Path) {
        if let Some(win) = self.windows.get_mut(&id) {
            win.form = None;
        }
        self.open_tab(id, &main, platform::current_env(), None);
        let small = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
        let inside = |pane: &Pane| {
            pane.place().is_some_and(|place| {
                if cfg!(windows) {
                    small(&place.folder).starts_with(small(root))
                } else {
                    place.folder.starts_with(root)
                }
            })
        };
        let all = self.windows.values().flat_map(|w| &w.tabs).flat_map(|t| &t.panes);
        let gone: Vec<u64> = all.filter(|pane| inside(pane)).map(|pane| pane.session.id).collect();
        for session in gone {
            if let Some((id, i, j)) = self.find(session) {
                self.close_pane(event_loop, id, i, j);
            }
        }
        // A shell that is kept ready may have been there.
        self.spare = None;
        self.do_git(id, main, Do::RemoveWorktree(root.into()));
    }

    /// Asks the server for the branches that the palette lists.
    fn refresh_branches(&mut self, id: WindowId) {
        let Some(palette) = self.windows.get_mut(&id).and_then(|w| w.palette.as_mut()) else { return };
        let Some((repo, want, _)) = palette.branches.as_ref().filter(|_| !palette.refreshing) else { return };
        let (repo, want) = (repo.clone(), *want);
        palette.refreshing = true;
        self.ask_git(id, repo, git::Ask::Branches(want, true));
    }

    fn git_news(&mut self, event_loop: &ActiveEventLoop, id: WindowId, repo: PathBuf, news: News) {
        if matches!(news, News::Done(_)) {
            // Other terminals can be in the same repository.
            for pane in self.windows.values_mut().flat_map(|w| &mut w.tabs).flat_map(|t| &mut t.panes) {
                if let Some(folder) = own_folder(pane) {
                    pane.session.branch = shell::branch(&folder);
                }
            }
            self.redraw_all();
        }
        let Some(win) = self.windows.get_mut(&id) else { return };
        win.window.request_redraw();
        // The answer to a dialog that is still open.
        let waiting = win.form.as_ref().is_some_and(|form| form.busy && form.repo == repo);
        match news {
            News::Status(Ok(status)) => {
                if let Some(menu) = win.menu.as_mut().filter(|m| m.is_of_git() && m.repo.as_ref() == Some(&repo)) {
                    let branch = status.branch.clone().or_else(|| shell::branch(&repo));
                    menu.renew(Menu::of_git((0.0, 0.0), repo, branch.as_deref(), Some(&status)));
                }
            }
            News::Commit(push, Ok(status)) if status.files.is_empty() && !status.merging => {
                if push && (status.ahead > 0 || status.upstream.is_none()) {
                    return self.do_git(id, repo, Do::Push);
                }
                self.say(if push {
                    "There is nothing new to push."
                } else {
                    "Nothing has changed since the last commit."
                });
            }
            News::Names(there, names) => {
                if let Some(form) = win.form.as_mut().filter(|form| form.repo == repo) {
                    form.refreshed(there, names);
                }
            }
            News::Branches(want, true, branches) => {
                // Not if the list was closed in the meantime.
                let Some(palette) = &mut win.palette else { return };
                let Some((_, _, old)) = palette.branches.as_mut().filter(|b| b.0 == repo && b.1 == want) else {
                    return;
                };
                palette.refreshing = false;
                match branches {
                    Ok(mut branches) => {
                        branches.retain(|b| want != Want::Merge || !b.current);
                        *old = branches;
                        palette.selected = 0;
                    }
                    Err(e) => self.complain(&e),
                }
            }
            // Something else was opened in the meantime.
            News::Commit(..) | News::Branches(..) | News::Draft(_) | News::NewBranch(_) if win.form.is_some() => {}
            News::NewBranch(Ok((here, all))) => win.form = Some(Form::branch(repo, here, all)),
            News::Commit(push, Ok(status)) => win.form = Some(Form::commit(repo, status, push)),
            News::Draft(Ok(draft)) => win.form = Some(Form::request(repo, draft)),
            News::Branches(want, _, Ok(mut branches)) => {
                if want == Want::Merge {
                    branches.retain(|b| !b.current);
                }
                if branches.is_empty() {
                    return self.say(if want == Want::Merge {
                        "There is no other branch to merge."
                    } else {
                        "There is no branch before the first commit."
                    });
                }
                win.palette = Some(Palette { branches: Some((repo, want, branches)), ..Palette::default() });
            }
            News::Show(Ok(path)) => {
                let i = win.active;
                self.look_at(id, i, Target::File(path, None), false);
            }
            News::Worktree(Ok(folder), what) => {
                let shell = win.form.as_ref().and_then(Form::shell);
                if waiting {
                    win.form = None;
                }
                let line = agents::ALL.iter().find(|agent| agent.name == what).map(|agent| agent.line(None));
                self.open_tab_with(id, &folder, platform::current_env(), shell, line, None);
                self.say(&format!("It is in {}", folder.display()));
            }
            News::Leave(Ok((main, root))) => self.leave_worktree(event_loop, id, main, &root),
            News::Unmerged(name) => win.form = Some(Form::delete(repo, name, true)),
            News::Done(Ok(done)) => {
                if waiting {
                    win.form = None;
                }
                self.say(&done);
            }
            News::Done(Err(e)) | News::Worktree(Err(e), _) | News::Leave(Err(e)) if waiting => {
                if let Some(form) = &mut win.form {
                    form.fail(e);
                }
            }
            News::Status(Err(e))
            | News::Commit(_, Err(e))
            | News::Branches(_, _, Err(e))
            | News::NewBranch(Err(e))
            | News::Draft(Err(e))
            | News::Show(Err(e))
            | News::Worktree(Err(e), _)
            | News::Leave(Err(e))
            | News::Done(Err(e)) => self.complain(&e),
        }
    }

    /// Up and Down go through the menu. Every other key closes it.
    fn menu_key(&mut self, event_loop: &ActiveEventLoop, id: WindowId, key: &Key) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let Some(menu) = &mut win.menu else { return };
        win.window.request_redraw();
        match key {
            Key::Named(key @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) => menu.select(*key == NamedKey::ArrowDown),
            Key::Named(NamedKey::Enter | NamedKey::Space) => {
                if let Some(i) = menu.selected {
                    self.choose_entry(event_loop, id, i);
                }
            }
            Key::Named(NamedKey::Control | NamedKey::Shift | NamedKey::Alt | NamedKey::Super) => {}
            _ => win.menu = None,
        }
    }

    fn load_fonts(&mut self, family: &str) {
        font::reload_added();
        (self.fonts, self.notice) = Fonts::new(family);
        if let Some(gpu) = &mut self.gpu {
            gpu.clear_glyphs();
        }
        for panel in self.windows.values_mut().filter_map(|win| win.panel.as_mut()) {
            panel.families = font::families();
        }
    }

    fn load_effects(&mut self) {
        let moves = &self.config.animations;
        let wanted = [moves.typing, moves.backspace, moves.completion, moves.history];
        if let Some(Err(e)) = self.gpu.as_mut().map(|gpu| gpu.load_effects(&wanted)) {
            self.notice = Some(e);
        }
    }

    fn update_tray(&mut self) {
        let wanted = self.resident && (self.config.background || self.config.remote);
        if !wanted {
            self.tray = None;
        } else if self.tray.is_none() {
            self.tray = tray::show(self.proxy.clone());
        }
    }

    fn change(&mut self, text: Result<String, String>, save: bool) {
        let config = text.and_then(|text| {
            let config = Config::parse(&text)?;
            if save {
                settings::save(&text)?;
            }
            Ok(config)
        });
        match config {
            Ok(config) => {
                (self.config_broken, self.notice) = (false, None);
                self.apply(config);
            }
            Err(e) => self.complain(&e.replace('\n', " ")),
        }
    }

    fn lose_gpu(&mut self, event_loop: &ActiveEventLoop) {
        self.gpu = None;
        self.stop_recording();
        for win in self.windows.values_mut() {
            win.surface = None;
            win.vertices = None;
            win.tabs.iter_mut().filter_map(|t| t.preview.as_mut()).for_each(Preview::lose_gpu);
            win.tabs.iter().flat_map(|t| &t.panes).for_each(|p| p.session.pictures().lose_gpu());
            win.panel.iter_mut().for_each(Panel::lose_gpu);
        }
        self.start_gpu(event_loop);
    }

    fn redraw_all(&self) {
        self.windows.values().for_each(|w| w.window.request_redraw());
    }

    fn say(&mut self, text: &str) {
        (self.notice, self.news, self.told) = (None, Some(text.into()), None);
        self.redraw_all();
    }

    fn complain(&mut self, text: &str) {
        (self.notice, self.told) = (Some(text.into()), None);
        self.redraw_all();
    }

    fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        self.clipboard.as_mut()
    }

    fn copy(&mut self, text: String) {
        if let Some(Err(e)) = self.clipboard().map(|c| c.set_text(text)) {
            self.complain(&format!("Could not copy: {e}"));
        }
    }

    /// Asks first if the shell would run it by itself.
    fn paste(&mut self, id: WindowId, text: &str) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let runs = win.tab().is_some_and(|tab| {
            let mode = |j: usize| *tab.panes[j].session.term.lock().mode();
            tab.typing().into_iter().any(|j| keys::runs_at_once(text, mode(j)))
        });
        if runs && self.config.paste_warning {
            win.form = Some(Form::paste(text.to_owned()));
            return win.window.request_redraw();
        }
        self.type_in(id, |mode| Some(keys::paste(text, mode)));
    }

    /// Sends to the pane in use, or to all panes of the tab. What it is depends on what the program there expects.
    fn type_in(&mut self, id: WindowId, bytes: impl Fn(TermMode) -> Option<Vec<u8>>) -> bool {
        let Some(win) = self.windows.get_mut(&id) else { return false };
        let Some(tab) = win.tabs.get(win.active) else { return false };
        let typing = tab.typing();
        let written: Vec<_> = typing.iter().map(|&j| bytes(*tab.panes[j].session.term.lock().mode())).collect();
        if written.iter().all(Option::is_none) {
            return false;
        }
        win.take_back(&self.config, &self.fonts);
        let Some(tab) = win.tabs.get_mut(win.active) else { return false };
        for (j, bytes) in typing.into_iter().zip(written) {
            let (pane, Some(bytes)) = (&mut tab.panes[j], bytes) else { continue };
            let mut term = pane.session.term.lock();
            term.selection = None;
            term.scroll_display(Scroll::Bottom);
            drop(term);
            pane.session.write(bytes);
            pane.back = 0;
        }
        true
    }

    fn run(&mut self, event_loop: &ActiveEventLoop, id: WindowId, command: Command) {
        let folder = self.folder(id);
        let Some(win) = self.windows.get_mut(&id) else { return };
        match command {
            Command::NewWindow => self.open_window(event_loop, &folder, platform::current_env()),
            Command::NewTab => self.open_tab(id, &self.config.start_folder(), platform::current_env(), None),
            Command::CopyTab => {
                let i = win.active;
                self.copy_tab(id, i);
            }
            Command::Git => {
                let focus = win.tab().map_or(0, |t| t.focus);
                let branch = win.hits.iter().find(|h| h.1 == Action::Git(focus)).map(|h| h.0);
                let head = branch.or(win.pane().map(|p| [p.area[0] + p.area[2], p.area[1], 0.0, ui::PANE_HEAD]));
                let [x, y, _, h] = head.unwrap_or_default();
                self.git_menu(id, (x, y + h));
            }
            Command::OtherShell => {
                win.palette = Some(Palette { shells: true, ..Palette::default() });
                win.window.request_redraw();
            }
            Command::NewTabWith(i) => match shell::all(&self.config).into_iter().nth(i) {
                Some(found) => {
                    let shell = (!found.is_default(&self.config)).then_some(found.shell);
                    self.open_tab(id, &folder, platform::current_env(), shell);
                }
                None => {
                    let i = win.active;
                    self.look_at(id, i, Target::Web(AZURE.into()), true);
                }
            },
            Command::Close if win.read().is_some() => {
                let i = win.active;
                self.close_preview(event_loop, id, i);
            }
            Command::Close => {
                let (i, j) = (win.active, win.tab().map_or(0, |t| t.focus));
                self.close_pane(event_loop, id, i, j);
            }
            Command::Tab(i) if i < win.tabs.len() => win.select_tab(i),
            Command::Tab(_) => {}
            Command::NextTab | Command::PreviousTab => {
                let n = win.tabs.len().max(1);
                let step = if matches!(command, Command::NextTab) { 1 } else { n - 1 };
                win.select_tab((win.active + step) % n);
            }
            Command::Split => self.split(id, false),
            Command::SplitDown => self.split(id, true),
            Command::OtherPane => {
                if let Some(next) = win.tab().map(|t| (t.focus + 1) % t.panes.len().max(1)) {
                    win.select_pane(next);
                    win.layout(&self.config, &self.fonts);
                }
            }
            Command::Zoomed => {
                if let Some(tab) = win.tabs.get_mut(win.active) {
                    tab.zoomed = !tab.zoomed && tab.panes.len() > 1;
                }
                win.layout(&self.config, &self.fonts);
            }
            Command::Together => {
                let Some(tab) = win.tabs.get_mut(win.active).filter(|tab| tab.together || tab.panes.len() > 1) else {
                    return self.say("This tab has only one pane. Split it first.");
                };
                tab.together = !tab.together;
                let on = tab.together;
                self.say(if on {
                    "What you type goes to all panes of this tab."
                } else {
                    "You type in one pane again."
                });
            }
            Command::PaneAt(right, down) => {
                let places = win.tab().map(|t| (t.places(win.area()).panes, t.focus));
                if let Some(next) = places.and_then(|(panes, focus)| panes::beside(&panes, focus, (right, down))) {
                    win.select_pane(next);
                }
            }
            Command::Detach => {
                let i = win.active;
                if let Err(e) = self.detach(event_loop, id, i, None) {
                    self.say(&e);
                }
            }
            Command::Sessions => {
                let sessions = self.detached_list();
                if sessions.is_empty() {
                    let keys = command::chord_of("detach", &self.config.keys);
                    return self.say(&format!("No session is detached. {keys} keeps a tab running without a window."));
                }
                let Some(win) = self.windows.get_mut(&id) else { return };
                win.palette = Some(Palette { sessions: Some(sessions), ..Palette::default() });
                win.window.request_redraw();
            }
            Command::Find if win.select.is_some() && win.search.is_some() => self.find_action(id, Find::Close),
            Command::Find => {
                win.search = match win.search.take() {
                    None if win.pane().is_some() => {
                        let chosen = win.pane().and_then(|p| p.session.term.lock().selection_to_string());
                        let query = chosen.filter(|t| !t.contains('\n')).unwrap_or_default();
                        Some(Search::new(query))
                    }
                    _ => None,
                };
                self.search_again(id);
            }
            Command::Select => self.start_select(id),
            Command::Links => {
                let Some(pane) = win.pane() else { return };
                let lines: Vec<i32> = pane.rows.iter().map(|r| r.line.0).collect();
                let folder = pane.session.folder.as_deref();
                let mut links = links::all(&pane.session.term.lock(), &lines, folder, &win.own);
                // Files with these names here are other files.
                links.retain(|link| !(pane.session.elsewhere() && matches!(link, Target::File(..))));
                if links.is_empty() {
                    return self.say("There is no link and no file on the screen.");
                }
                win.palette = Some(Palette { links: Some(links), ..Palette::default() });
                win.window.request_redraw();
            }
            // Only the palette knows which one, see `choose`.
            Command::Link(_) | Command::Join(_) | Command::Branch(_) | Command::Agent(_) | Command::Session(_) => {}
            Command::Local(_) => {}
            Command::Save | Command::Saved(_) | Command::Ask => self.use_saved(id, command),
            Command::MovePreview => self.move_preview(id),
            Command::Changes => self.show_changes(id),
            Command::Palette => {
                win.palette = match win.palette {
                    Some(_) => None,
                    None => Some(Palette::default()),
                };
                win.window.request_redraw();
            }
            Command::Settings => {
                win.panel = if win.panel.is_some() { None } else { Some(Panel::new()) };
                packs::load();
                win.window.request_redraw();
            }
            Command::Zen => {
                let on = if self.config.zen.on { "off" } else { "on" };
                self.set("zen", on, true);
            }
            Command::PinToTop => {
                let on = if self.config.pin_to_top { "off" } else { "on" };
                self.set("pin-to-top", on, true);
            }
            Command::OpenPin(i) => self.open_pin(event_loop, id, i),
            Command::Overview => {
                win.overview = if win.overview.is_some() { None } else { Some(win.active) };
                (win.palette, win.menu, win.panel) = (None, None, None);
                win.window.request_redraw();
            }
            Command::Sidebar => {
                let open = self.config.tabs.sidebar;
                self.set("sidebar", if open { "off" } else { "on" }, true);
            }
            Command::Pin => {
                let i = win.active;
                self.pin_tab(id, i);
            }
            Command::Suggest => self.suggest(id),
            Command::Record => self.record(id),
            Command::Copy if win.read().is_some() => {
                if let Some(text) = win.read().and_then(|p| p.text()) {
                    self.copy(text);
                    self.say("Copied the whole file.");
                }
            }
            Command::Copy => {
                let text = win.pane().and_then(|p| p.session.term.lock().selection_to_string());
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    // So the next Ctrl+C stops the program.
                    if let Some(pane) = win.pane() {
                        pane.session.term.lock().selection = None;
                    }
                    win.window.request_redraw();
                    self.copy(text);
                }
            }
            Command::Paste => {
                let key = win.mods == ModifiersState::CONTROL && win.search.is_none();
                let powershell = win.search.is_none()
                    && win.pane().is_some_and(|p| {
                        cfg!(windows)
                            && matches!(p.session.shell.as_str(), "pwsh" | "powershell")
                            && p.session.blocks().at_prompt()
                    });
                let text = self.clipboard().and_then(|c| c.get_text().ok());
                // PowerShell would run every line, but takes them all at once with its own key. Programs like Claude
                // Code look for a picture with it.
                let theirs = match &text {
                    Some(text) => powershell && (key || text.trim_end().contains('\n')),
                    None => key,
                };
                if theirs {
                    if let Some(win) = self.windows.get_mut(&id) {
                        win.take_back(&self.config, &self.fonts);
                    }
                    if let Some(pane) = self.windows.get(&id).and_then(Win::pane) {
                        pane.session.term.lock().scroll_display(Scroll::Bottom);
                        pane.session.write(vec![0x16]);
                    }
                    return;
                }
                let Some(text) = text else { return };
                match self.windows.get_mut(&id).and_then(|w| w.search.as_mut()) {
                    Some(search) => {
                        search.query.extend(text.chars().filter(|c| !c.is_control()));
                        self.search_again(id);
                    }
                    None => self.paste(id, &text),
                }
            }
            Command::Zoom(step) if win.read().is_some() => {
                if let Some(preview) = win.read() {
                    preview.zoom(step);
                }
                win.window.request_redraw();
            }
            Command::Zoom(step) => {
                win.zoom = if step == 0.0 { 0.0 } else { (win.zoom + step).clamp(-7.0, 60.0) };
                win.layout(&self.config, &self.fonts);
            }
            Command::Scroll(scroll) => {
                if let Some(pane) = win.pane() {
                    pane.session.term.lock().scroll_display(scroll);
                }
                win.window.request_redraw();
            }
            Command::CopyOutput | Command::Rerun | Command::Collapse => self.use_block(id, command),
        }
    }

    fn search_again(&mut self, id: WindowId) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        if let Some(mut search) = win.search.take() {
            search.restart();
            if let Some(pane) = win.pane() {
                search.update(&pane.session.term.lock());
            }
            win.search = Some(search);
        }
        win.reveal_hit(&self.config);
    }

    fn find_action(&mut self, id: WindowId, action: Find) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let Some(search) = &mut win.search else { return };
        match action {
            Find::Case => search.case = !search.case,
            Find::Regex => search.regex = !search.regex,
            Find::Up | Find::Down => {
                search.step(action == Find::Down);
                return win.reveal_hit(&self.config);
            }
            Find::Close => {
                let search = win.search.take();
                if let Some(select) = &mut win.select {
                    if let Some(hit) = search.as_ref().and_then(|search| search.hits.get(search.current)) {
                        select.at = (hit[0].0, hit[0].1.start);
                    }
                    select.search = search;
                    self.show_select(id);
                }
                let Some(win) = self.windows.get_mut(&id) else { return };
                return win.window.request_redraw();
            }
        }
        self.search_again(id);
    }

    /// Keys for the search box. Enter goes up, to older output.
    fn search_key(&mut self, id: WindowId, event: &KeyEvent) -> bool {
        let Some(win) = self.windows.get_mut(&id) else { return false };
        let (mods, pane) = (win.mods, win.tabs.get(win.active).and_then(|t| t.panes.get(t.focus)));
        let Some(search) = &mut win.search else { return false };
        let alt = mods.alt_key() && !mods.control_key();
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => self.find_action(id, Find::Close),
            Key::Named(NamedKey::Enter) if mods.control_key() => {
                let lines = pane.map_or(Vec::new(), |p| search.lines(&p.session.term.lock()));
                if !lines.is_empty() {
                    self.copy(lines.join("\n"));
                    self.say(&format!("Copied {} lines with a match.", lines.len()));
                }
            }
            Key::Named(NamedKey::Enter) if mods.shift_key() => self.find_action(id, Find::Down),
            Key::Named(NamedKey::Enter | NamedKey::ArrowUp) => self.find_action(id, Find::Up),
            Key::Named(NamedKey::ArrowDown) => self.find_action(id, Find::Down),
            Key::Named(NamedKey::Backspace) => {
                search.query.pop();
                if mods.control_key() {
                    search.query.clear();
                }
                self.search_again(id);
            }
            Key::Character(c) if alt && c.eq_ignore_ascii_case("c") => self.find_action(id, Find::Case),
            Key::Character(c) if alt && c.eq_ignore_ascii_case("r") => self.find_action(id, Find::Regex),
            _ if mods.control_key() && !mods.alt_key() => return false,
            _ => {
                let text = event.text.as_deref().unwrap_or_default();
                let before = search.query.len();
                search.query.extend(text.chars().filter(|c| !c.is_control()));
                if search.query.len() > before {
                    self.search_again(id);
                }
            }
        }
        true
    }

    /// Starts to select with the keys, at the last line of the output.
    fn start_select(&mut self, id: WindowId) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        win.window.request_redraw();
        if win.select.is_some() {
            return self.leave_select(id);
        }
        let Some(pane) = win.pane() else { return };
        let Some(row) = pane.rows.iter().rfind(|row| row.skip == 0).or(pane.rows.last()) else { return };
        let at = (row.line.0 + pane.session.term.lock().history_size() as i32, row.skip);
        win.select = Some(Select { session: pane.session.id, at, from: None, search: None });
        (win.search, win.link) = (None, None);
        self.show_select(id);
        self.say("The keys select now: h j k l or arrows move, v starts, y copies, / searches, q leaves.");
    }

    fn leave_select(&mut self, id: WindowId) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        if let Some(select) = win.select.take()
            && let Some(pane) = win.pane().filter(|pane| pane.session.id == select.session)
        {
            pane.session.term.lock().selection = None;
        }
        win.window.request_redraw();
        self.notice = None;
    }

    /// Scrolls to where the keys are, and selects up to there.
    fn show_select(&mut self, id: WindowId) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let Some(at) = win.select.as_ref().map(|select| select.at) else { return };
        let first = win.reveal(at.0, &self.config);
        let Some(select) = &mut win.select else { return };
        // What a prompt covers cannot be seen with an input box.
        select.at.1 = at.1.max(first.unwrap_or(0));
        let select = win.select.as_ref().expect("it is there");
        if let Some(pane) = win.pane() {
            select.mark(&mut pane.session.term.lock());
        }
        win.window.request_redraw();
    }

    /// The keys while they select. Returns whether this one is not for the shell.
    fn select_key(&mut self, id: WindowId, key: &Key, mods: ModifiersState) -> bool {
        let Some(win) = self.windows.get_mut(&id) else { return false };
        let Some(session) = win.select.as_ref().map(|select| select.session) else { return false };
        if win.pane().is_none_or(|pane| pane.session.id != session) {
            win.select = None;
            return false;
        }
        if win.search.is_some() || mods.alt_key() && !mods.control_key() || mods.super_key() {
            return false;
        }
        let page = win.pane().map_or(1, |pane| pane.rows.len().max(2) as i32);
        let Some(step) = select::step(key, mods, page) else {
            // Shortcuts go on working.
            return !mods.control_key();
        };
        match step {
            Step::Leave => self.leave_select(id),
            Step::Back => match win.select.as_mut().filter(|select| select.from.is_some()) {
                Some(select) => {
                    select.from = None;
                    self.show_select(id);
                }
                None => self.leave_select(id),
            },
            Step::Copy => {
                let (Some(select), Some(pane)) = (&win.select, win.pane()) else { return true };
                let text = select.text(&pane.session.term.lock());
                self.leave_select(id);
                if !text.is_empty() {
                    self.copy(text);
                    self.say("Copied.");
                }
            }
            Step::Find => {
                win.search = Some(Search::new(String::new()));
                win.window.request_redraw();
            }
            Step::Hit(newer) => {
                let Some(select) = &mut win.select else { return true };
                if let Some(search) = select.search.as_mut().filter(|search| !search.hits.is_empty()) {
                    search.step(newer);
                    let hit = &search.hits[search.current][0];
                    select.at = (hit.0, hit.1.start);
                    self.show_select(id);
                }
            }
            Step::Start(kind) => {
                if let Some(select) = &mut win.select {
                    select.start(kind);
                }
                self.show_select(id);
            }
            step => {
                // A line that is not shown, like a prompt above an input box, is stepped over.
                for _ in 0..20 {
                    let Some(win) = self.windows.get_mut(&id) else { return true };
                    let Some(mut select) = win.select.take() else { return true };
                    let before = select.at;
                    if let Some(pane) = win.pane() {
                        select.go(&mut pane.session.term.lock(), &step);
                    }
                    let at = select.at;
                    win.select = Some(select);
                    let moves = matches!(step, Step::Move(ViMotion::Up | ViMotion::Down));
                    if at == before || win.reveal(at.0, &self.config).is_some() || !moves {
                        break;
                    }
                }
                self.show_select(id);
            }
        }
        true
    }

    /// Keys that move around in the preview. The others go to the shell.
    fn preview_key(&mut self, event_loop: &ActiveEventLoop, id: WindowId, key: &Key) -> bool {
        let Some(win) = self.windows.get_mut(&id).filter(|w| !w.mods.control_key()) else { return false };
        let page = (win.area()[3] / win.cell.h - 4.0).max(1.0);
        let alt = win.mods.alt_key();
        let i = win.active;
        let alone = win.pane().is_none();
        let Some(preview) = win.read() else { return false };
        match key {
            Key::Named(NamedKey::Escape) => self.close_preview(event_loop, id, i),
            Key::Named(NamedKey::ArrowLeft) if alt => preview.go_back(),
            Key::Named(NamedKey::ArrowUp) => preview.scroll(-1.0),
            Key::Named(NamedKey::ArrowDown) => preview.scroll(1.0),
            Key::Named(NamedKey::ArrowLeft) if preview.slide(-4.0) => {}
            Key::Named(NamedKey::ArrowRight) if preview.slide(4.0) => {}
            Key::Named(NamedKey::PageUp) => preview.scroll(-page),
            Key::Named(NamedKey::PageDown) => preview.scroll(page),
            Key::Named(NamedKey::Home) => preview.scroll(f32::MIN),
            Key::Named(NamedKey::End) => preview.scroll(f32::MAX),
            _ => return alone,
        }
        self.redraw_all();
        true
    }

    fn preview_action(&mut self, event_loop: &ActiveEventLoop, id: WindowId, action: Show) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let i = win.active;
        let Some(tab) = win.tabs.get_mut(i) else { return };
        tab.reading = true;
        let Some(preview) = &mut tab.preview else { return };
        win.window.request_redraw();
        match action {
            Show::Area => {}
            Show::Down | Show::Across => {
                let mouse = win.mouse.cast::<f32>();
                preview.hold(action == Show::Down, (mouse.x, mouse.y));
                preview.drag((mouse.x, mouse.y));
            }
            Show::Back => preview.go_back(),
            Show::Reload => preview.reload(),
            Show::Outside => platform::open(&preview.outside()),
            Show::Move => self.move_preview(id),
            Show::Close => self.close_preview(event_loop, id, i),
            Show::Link(n) => match preview.link(n) {
                Some(target) if link_key(win.mods) || preview::needs_program(&target) => platform::open(&target),
                Some(target) => preview.open(target),
                None => self.say("This link leads nowhere."),
            },
        }
    }

    fn suggest(&mut self, id: WindowId) {
        let (Some(win), Some(history)) = (self.windows.get_mut(&id), &self.history) else { return };
        win.window.request_redraw();
        if win.suggest.take().is_some() {
            return;
        }
        let Some(pane) = win.pane() else { return };
        let typed = complete::typed(&pane.session.term.lock(), &pane.session.blocks());
        let items = typed.as_ref().map_or(Vec::new(), |t| suggestions(&pane.session, &t.text, history));
        match typed {
            Some(typed) if !items.is_empty() || complete::reading() => {
                win.suggest = Some(Suggest { typed: typed.text, items, selected: 0 })
            }
            Some(_) => self.say("Nothing to suggest here."),
            None => self.say("Suggestions work at a prompt."),
        }
    }

    /// The files of a slow folder are there now.
    fn suggest_again(&mut self) {
        let Some(history) = &self.history else { return };
        for win in self.windows.values_mut() {
            let Some(open) = win.suggest.as_ref() else { continue };
            let items = win.pane().map_or(Vec::new(), |pane| suggestions(&pane.session, &open.typed, history));
            if let Some(open) = &mut win.suggest {
                open.items = items;
            }
            win.window.request_redraw();
        }
    }

    fn take_suggestion(&mut self, id: WindowId, i: usize) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let Some(open) = win.suggest.take() else { return };
        win.window.request_redraw();
        win.take_back(&self.config, &self.fonts);
        let Some(pane) = win.pane_mut() else { return };
        let typed = complete::typed(&pane.session.term.lock(), &pane.session.blocks());
        if let Some(item) = open.items.get(i).filter(|_| typed.is_some_and(|t| t.text == open.typed)) {
            pane.fx.press(Pressed::Tab, &self.config.animations);
            pane.session.write(item.keys());
        }
    }

    fn suggestion_key(&mut self, id: WindowId, key: &Key) -> bool {
        let Some(win) = self.windows.get_mut(&id).filter(|w| w.mods.is_empty()) else { return false };
        let Key::Named(key) = key else { return false };
        if let Some(open) = win.suggest.as_mut().filter(|open| !open.items.is_empty()) {
            let n = open.items.len().max(1);
            match key {
                NamedKey::Escape => win.suggest = None,
                NamedKey::ArrowDown => open.selected = (open.selected + 1) % n,
                NamedKey::ArrowUp => open.selected = (open.selected + n - 1) % n,
                NamedKey::Enter | NamedKey::Tab => {
                    let i = open.selected;
                    self.take_suggestion(id, i);
                    return true;
                }
                _ => return false,
            }
            win.window.request_redraw();
            return true;
        }
        if !matches!(key, NamedKey::ArrowRight | NamedKey::End) {
            return false;
        }
        let Some(pane) = win.pane_mut() else { return false };
        let Some((rest, _)) = &pane.ghost else { return false };
        if complete::typed(&pane.session.term.lock(), &pane.session.blocks()) != pane.typed {
            return false;
        }
        pane.session.write(rest.clone().into_bytes());
        pane.fx.press(Pressed::Other, &self.config.animations);
        win.take_back(&self.config, &self.fonts);
        true
    }

    fn record(&mut self, id: WindowId) {
        if self.recorder.is_some() {
            return self.stop_recording();
        }
        let (Some(win), Some(gpu)) = (self.windows.get(&id), &self.gpu) else { return };
        match Recorder::start(gpu, id, (win.size.width, win.size.height), &self.config.recording) {
            Ok(recorder) => {
                (self.recorder, self.notice, self.news) = (Some(recorder), None, None);
                self.redraw_all();
            }
            Err(e) => self.complain(&e),
        }
    }

    fn stop_recording(&mut self) {
        let Some(recorder) = self.recorder.take() else { return };
        let (worker, proxy) = (recorder.stop(self.gpu.as_deref()), self.proxy.clone());
        self.saving.retain(|thread| !thread.is_finished());
        self.saving.push(std::thread::spawn(move || {
            let done = worker.join().unwrap_or_else(|_| Err("The recording failed.".into()));
            let _ = proxy.send_event(UserEvent::Recorded(done));
        }));
        self.say("Saving the recording...");
    }

    /// Saves a command, types a saved one, or asks for one. None of them runs by itself.
    fn use_saved(&mut self, id: WindowId, command: Command) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let Some(session) = win.pane().map(|p| &p.session) else { return };
        let form = if let Command::Save = command {
            let blocks = session.blocks();
            let last = blocks.target().and_then(|id| blocks.get(id)).map(|block| block.command.clone());
            Form::save(&last.unwrap_or_default())
        } else {
            if session.marked && !session.blocks().at_prompt() {
                return self.say("Wait until the command that runs now has ended.");
            }
            match command {
                Command::Saved(i) => {
                    let Some(saved) = self.config.commands.get(i).cloned() else { return };
                    if form::blanks(&saved.command).is_empty() {
                        return self.paste(id, &saved.command);
                    }
                    Form::fill(&saved.name, saved.command)
                }
                _ => Form::ask(&self.config.local_model_address),
            }
        };
        win.form = Some(form);
        win.window.request_redraw();
    }

    fn use_block(&mut self, id: WindowId, command: Command) {
        let Some(win) = self.windows.get(&id) else { return };
        let Some(session) = win.pane().map(|p| &p.session) else { return };
        let term = session.term.lock();
        let mut blocks = session.blocks();
        let Some(block) = blocks.target() else {
            drop((term, blocks));
            return self.say("No command has run here yet.");
        };
        match command {
            Command::Collapse => {
                blocks.toggle_collapsed(block);
                win.window.request_redraw();
            }
            Command::CopyOutput => {
                let text = blocks.output(&term, block);
                drop((term, blocks));
                match text {
                    Some(text) => self.copy(text),
                    None => self.say("That command printed nothing, or it is no longer in the scrollback."),
                }
            }
            _ => {
                let ready = blocks.at_prompt();
                let text = blocks.get(block).map(|b| b.command.clone()).unwrap_or_default();
                drop((term, blocks));
                // Never press Enter: the text may come from untrusted output.
                match text.as_str() {
                    _ if !ready => self.say("Wait until the command that runs now has ended."),
                    "" => {}
                    text => self.paste(id, text),
                }
            }
        }
    }

    fn click(&mut self, event_loop: &ActiveEventLoop, id: WindowId, action: Action, twice: bool) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        match action {
            Action::Tab(i) => {
                let before = win.active;
                win.select_tab(i);
                win.held = Some(Held { what: What::Tab(i), from: win.mouse, before, moving: false });
            }
            Action::PaneHead(j) => {
                if let Some(panel) = &mut win.panel {
                    (panel.focused, panel.capturing) = (false, None);
                }
                win.select_pane(j);
                let Some(tab) = win.tab() else { return };
                let alone = tab.panes.len() == 1 && tab.preview.is_none();
                let what = if alone { What::Tab(win.active) } else { What::Pane(tab.panes[tab.focus].session.id) };
                win.held = Some(Held { what, from: win.mouse, before: win.active, moving: false });
            }
            Action::ClosePane(j) => {
                let i = win.active;
                self.close_pane(event_loop, id, i, j);
            }
            Action::CloseTab(i) => self.close_tab(event_loop, id, i),
            Action::Pin(i) => self.open_pin(event_loop, id, i),
            Action::PinTab(i) => self.pin_tab(id, i),
            Action::Newcomer(allow) => self.answer_newcomer(allow),
            Action::NewTab => self.run(event_loop, id, Command::NewTab),
            Action::OtherShell => self.run(event_loop, id, Command::OtherShell),
            Action::Update => {
                let mut panel = Panel::new();
                panel.show(settings::GENERAL);
                win.panel = Some(panel);
                win.window.request_redraw();
            }
            Action::Palette => self.run(event_loop, id, Command::Palette),
            Action::Split => self.run(event_loop, id, Command::Split),
            Action::Minimize => win.window.set_minimized(true),
            Action::Maximize => win.window.set_maximized(!win.window.is_maximized()),
            Action::CloseWindow => self.close_window(event_loop, id),
            Action::MoveWindow if twice => win.window.set_maximized(!win.window.is_maximized()),
            Action::MoveWindow => drop(win.window.drag_window()),
            Action::Pane(i) => win.select_pane(i),
            Action::Block(pane, block) => {
                win.select_pane(pane);
                if let Some(pane) = win.pane() {
                    pane.session.blocks().toggle_collapsed(block);
                }
            }
            Action::Entry(i) => self.choose(event_loop, id, i),
            Action::Suggestion(i) => self.take_suggestion(id, i),
            Action::Git(j) => {
                win.select_pane(j);
                self.run(event_loop, id, Command::Git);
            }
            Action::Refresh => self.refresh_branches(id),
            Action::Menu(i) => self.choose_entry(event_loop, id, i),
            Action::Form(part) => {
                win.window.request_redraw();
                if let Some(next) = win.form.as_mut().map(|form| form.click(part)) {
                    self.form_next(event_loop, id, next);
                }
            }
            Action::Dismiss => {
                (win.palette, win.menu, win.overview) = (None, None, None);
                win.window.request_redraw();
            }
            Action::Overview(i) if i < win.tabs.len() => win.select_tab(i),
            Action::Overview(_) => {}
            Action::Nothing => {}
            Action::Settings => self.run(event_loop, id, Command::Settings),
            Action::Sidebar => self.run(event_loop, id, Command::Sidebar),
            Action::ClosePanel => {
                win.panel = None;
                win.window.request_redraw();
            }
            Action::Bar(i) => win.dragging = Some(i),
            Action::Show(action) => self.preview_action(event_loop, id, action),
            Action::Find(action) => self.find_action(id, action),
            Action::Panel | Action::Page(_) | Action::Row(..) | Action::Slide(_) => self.panel_click(id, action),
        }
    }

    fn close_tab(&mut self, event_loop: &ActiveEventLoop, id: WindowId, i: usize) {
        self.remove_tab(event_loop, id, i);
    }

    fn set(&mut self, name: &str, value: &str, save: bool) {
        let text = settings::file_text().and_then(|text| settings::find(name).expect("a setting").write(&text, value));
        self.change(text, save);
    }

    fn panel_click(&mut self, id: WindowId, action: Action) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        win.window.request_redraw();
        let (scale, x) = (win.scale(), win.mouse.x as f32);
        let hit = win.hits.iter().rev().find(|h| h.1 == action).map(|h| h.0);
        let Some(panel) = &mut win.panel else { return };
        panel.focused = true;
        panel.capturing = None;
        match action {
            Action::Page(page) => {
                panel.show(page);
                self.look_for_agents(id);
            }
            Action::Slide(i) => {
                let Some([left, top, width, height]) = hit else { return };
                let side = (8.0 * scale).round();
                (panel.selected, panel.sliding) = (i, Some((i, [left + side, top, width - 2.0 * side, height])));
                self.slide(id, x, false);
            }
            Action::Row(i, choice) => {
                panel.selected = i;
                self.choose_setting(id, i, Some(choice));
            }
            _ => {}
        }
    }

    fn slide(&mut self, id: WindowId, x: f32, save: bool) {
        let Some(panel) = self.windows.get(&id).and_then(|w| w.panel.as_ref()) else { return };
        if let Some((setting, value)) = panel.slide(&panel.rows(&self.config), x)
            && (save || setting.read(&self.config) != value)
        {
            self.set(setting.name, &value, save);
        }
    }

    fn choose_setting(&mut self, id: WindowId, i: usize, choice: Option<usize>) {
        let Some(panel) = self.windows.get_mut(&id).and_then(|w| w.panel.as_mut()) else { return };
        let rows = panel.rows(&self.config);
        match rows.get(i) {
            Some(SettingRow::Setting(setting, _)) if matches!(setting.kind, Kind::Picture) => {
                match choice.and_then(settings::picture_choice) {
                    Some(value) => self.set(setting.name, value, true),
                    None => self.choose_picture(),
                }
            }
            Some(SettingRow::Setting(setting, _)) if matches!(setting.kind, Kind::Folder) => match choice {
                Some(0) => self.set(setting.name, "home", true),
                _ => {
                    let from = self.config.start_folder();
                    self.choose_folder("Choose where new terminals open", &from, UserEvent::StartFolder);
                }
            },
            Some(SettingRow::Setting(setting, _)) => {
                let chosen = choice.filter(|_| !matches!(setting.kind, Kind::Switch));
                let value = match chosen {
                    Some(k) => setting.choices().get(k).cloned(),
                    None => setting.step(&self.config, true),
                };
                if let Some(value) = value {
                    self.set(setting.name, &value, true);
                }
            }
            Some(SettingRow::Themes(tiles)) => {
                let i = choice.unwrap_or(panel.column).min(tiles.len() - 1);
                panel.column = i;
                self.set("theme", tiles[i].0.name, true);
            }
            Some(SettingRow::Videos(tiles)) => {
                let i = choice.unwrap_or(panel.column).min(tiles.len() - 1);
                panel.column = i;
                match &tiles[i].value {
                    Some(value) => self.set("wallpaper", value, true),
                    None => self.choose_video(),
                }
            }
            // One at a time, because they change files.
            Some(SettingRow::Agent(..)) if panel.is_connecting() => {}
            Some(&SettingRow::Agent(agent, link)) if matches!(link, Told::On | Told::Off) => {
                self.windows.values_mut().filter_map(|w| w.panel.as_mut()).for_each(|p| p.connecting(agent));
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let _ = proxy.send_event(UserEvent::Connected(agents::connect(agent, link == Told::Off)));
                    let _ = proxy.send_event(UserEvent::Links(agents::links()));
                });
            }
            Some(SettingRow::Pins(_)) => {
                let k = choice.unwrap_or(panel.column);
                panel.column = k % PINS;
                if k < PINS {
                    if k >= self.config.pins.len() {
                        return self.choose_pin(k);
                    }
                    panel.pin = if panel.pin == Some(k) { None } else { Some(k) };
                    return;
                }
                panel.pin = None;
                let mut pins = self.config.pins.clone();
                if k - PINS < pins.len() {
                    pins.remove(k - PINS);
                    self.set_pins(&pins);
                }
            }
            Some(&SettingRow::PinLook(k, _)) => {
                let i = choice.unwrap_or(panel.column);
                panel.column = i;
                if i > ui::PIN_ICONS.len() {
                    return self.choose_pin(k);
                }
                let mut pins = self.config.pins.clone();
                // The first choice is the letter.
                pins[k].icon = i.checked_sub(1).map(|i| ui::PIN_ICONS[i].0.into());
                self.set_pins(&pins);
            }
            Some(SettingRow::Pair(..)) => {
                if choice == Some(1) {
                    if let Some((link, _)) = remote::get().and_then(|remote| remote.link()) {
                        self.copy(link);
                        self.say(
                            "Copied. On the other computer, choose \"Paste its code\" in the settings, under Devices.",
                        );
                    }
                    return;
                }
                if let Some(Err(e)) = remote::get().map(|remote| remote.new_code()) {
                    self.complain(&e);
                }
                if let Some(panel) = self.windows.get_mut(&id).and_then(|w| w.panel.as_mut()) {
                    panel.forget_phones();
                }
            }
            Some(SettingRow::Phone(device)) => {
                let Some(remote) = remote::get() else { return };
                let done = match choice {
                    Some(1) => remote.remove(&device.name),
                    _ => remote.allow_files(&device.name, !device.files),
                };
                match done {
                    Ok(done) => self.say(&done),
                    Err(e) => self.complain(&e),
                }
            }
            Some(SettingRow::Computer(name)) => {
                let Some(remote) = remote::get() else { return };
                if choice != Some(1) {
                    win_close_panel(self.windows.get_mut(&id));
                    self.say(&format!("Asking {name} for its sessions..."));
                    return remote.choose_peer(name.clone());
                }
                match remote::peer::forget(remote.folder(), name) {
                    Ok(done) => self.say(&done),
                    Err(e) => self.complain(&e),
                }
                self.windows.values_mut().filter_map(|w| w.panel.as_mut()).for_each(Panel::forget_phones);
            }
            Some(SettingRow::Join) => {
                let link = self.clipboard().and_then(|c| c.get_text().ok()).unwrap_or_default();
                if !link.trim().starts_with(remote::peer::LINK) {
                    return self.complain("First copy the code on the other computer, in its settings under Devices.");
                }
                self.say("Asking the other computer...");
                if let Some(remote) = remote::get() {
                    remote.join(link);
                }
            }
            Some(SettingRow::Font(name, _)) => self.set("font", name, true),
            Some(SettingRow::AddFont) => self.choose_fonts(),
            Some(SettingRow::AddPrompt) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.form = Some(Form::prompt());
                }
            }
            Some(SettingRow::Shell(found, _)) => {
                let text = settings::file_text().and_then(|text| settings::write_shell(&text, Some(&found.shell)));
                self.change(text, true);
            }
            Some(SettingRow::Update(..)) => match update::state() {
                State::Out(version) => self.install_update(version),
                State::Newest | State::Unknown => self.look_for_update(true),
                State::Looking | State::Installing(_) => {}
            },
            Some(&SettingRow::Key(command, ..)) => panel.capturing = Some(command),
            Some(SettingRow::Note(_) | SettingRow::Head(_) | SettingRow::Sample | SettingRow::PromptSample) | None => {}
            Some(SettingRow::Shot(_) | SettingRow::About(_) | SettingRow::Agent(..)) => {}
        }
    }

    /// For the page that lists them. It takes a moment.
    fn look_for_agents(&self, id: WindowId) {
        let panel = self.windows.get(&id).and_then(|w| w.panel.as_ref());
        if panel.is_some_and(|panel| panel.page == settings::AGENTS && !panel.is_connecting()) {
            let proxy = self.proxy.clone();
            std::thread::spawn(move || drop(proxy.send_event(UserEvent::Links(agents::links()))));
        }
    }

    fn look_for_update(&self, asked: bool) {
        if matches!(update::state(), State::Looking | State::Installing(_)) {
            return;
        }
        if asked {
            update::set(State::Looking);
            self.redraw_all();
        }
        let proxy = self.proxy.clone();
        std::thread::spawn(move || drop(proxy.send_event(UserEvent::Update(update::look(), asked))));
    }

    fn install_update(&mut self, version: String) {
        if matches!(update::state(), State::Installing(_)) {
            return;
        }
        if !update::can_install() {
            return update::open_page();
        }
        match update::install() {
            Ok(installer) => {
                self.say(&format!("Downloading ffs {version}. All windows will close, then the new ffs opens."));
                update::set(State::Installing(version));
                let proxy = self.proxy.clone();
                // It ends this ffs, unless something goes wrong.
                std::thread::spawn(move || {
                    let done = installer.wait_with_output();
                    let why = done.map(|d| String::from_utf8_lossy(&d.stderr).trim().replace(['\r', '\n'], " "));
                    let _ = proxy.send_event(UserEvent::UpdateFailed(why.unwrap_or_else(|e| e.to_string())));
                });
            }
            Err(e) => self.complain(&e),
        }
    }

    fn choose_picture(&self) {
        // macOS only opens dialogs from the main thread.
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Choose a wallpaper")
            .add_filter("Pictures and videos", &[&["png", "jpg", "jpeg", "bmp", "webp"], &video::FILES[..]].concat())
            .pick_file();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            if let Some(file) = pollster::block_on(dialog) {
                let _ = proxy.send_event(UserEvent::Picture(file.path().to_owned()));
            }
        });
    }

    fn choose_video(&self) {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Choose a video or GIF to add")
            .add_filter("Videos", &video::FILES)
            .pick_file();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            if let Some(file) = pollster::block_on(dialog) {
                let _ = proxy.send_event(UserEvent::Video(video::add(file.path())));
            }
        });
    }

    fn choose_fonts(&self) {
        let dialog =
            rfd::AsyncFileDialog::new().set_title("Choose font files").add_filter("Fonts", font::FILES).pick_files();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            if let Some(files) = pollster::block_on(dialog) {
                let files = files.iter().map(|file| file.path().to_owned()).collect();
                let _ = proxy.send_event(UserEvent::Fonts(files));
            }
        });
    }

    fn panel_key(&mut self, id: WindowId, event: &KeyEvent) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        win.window.request_redraw();
        let mods = win.mods;
        let Some(panel) = &mut win.panel else { return };
        if let Some(command) = panel.capturing {
            let chord = match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    panel.capturing = None;
                    return;
                }
                Key::Named(NamedKey::Backspace) => String::new(),
                key => match command::pressed(key, mods) {
                    Some(chord) => chord,
                    None => return,
                },
            };
            if let Some(other) = command::holder(&chord, &self.config.keys).filter(|&other| other != command) {
                return self.say(&format!("{chord} already belongs to \"{}\".", command::name(other)));
            }
            panel.capturing = None;
            let text = settings::file_text().and_then(|text| settings::write_key(&text, command::id(command), &chord));
            return self.change(text, true);
        }
        let rows = panel.rows(&self.config);
        let selected = panel.selected;
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => win.panel = None,
            Key::Named(NamedKey::Tab) => {
                let step = if mods.shift_key() { panel.pages() - 1 } else { 1 };
                panel.show(panel.page + step);
                self.look_for_agents(id);
            }
            Key::Named(key @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) => {
                panel.select(*key == NamedKey::ArrowDown, &rows);
            }
            Key::Named(key @ (NamedKey::ArrowLeft | NamedKey::ArrowRight)) => {
                if panel.step(*key == NamedKey::ArrowRight, &rows) {
                    return;
                }
                if let Some(SettingRow::Setting(setting, _)) = rows.get(selected)
                    && let Some(value) = setting.step(&self.config, *key == NamedKey::ArrowRight)
                {
                    self.set(setting.name, &value, true);
                }
            }
            Key::Named(NamedKey::Enter | NamedKey::Space) => self.choose_setting(id, selected, None),
            Key::Named(NamedKey::Delete | NamedKey::Backspace)
                if matches!(rows.get(selected), Some(SettingRow::Pins(_))) =>
            {
                let k = panel.column + PINS;
                self.choose_setting(id, selected, Some(k));
            }
            Key::Named(NamedKey::Delete)
                if matches!(rows.get(selected), Some(SettingRow::Phone(_) | SettingRow::Computer(_))) =>
            {
                self.choose_setting(id, selected, Some(1));
            }
            _ => {}
        }
    }

    fn choose(&mut self, event_loop: &ActiveEventLoop, id: WindowId, i: usize) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let Some(palette) = win.palette.take() else { return };
        win.window.request_redraw();
        let tab = win.active;
        match win.entries(&palette, &self.config).get(i) {
            Some(&(.., Command::Link(n))) => {
                if let Some(target) = palette.links.and_then(|mut links| links.drain(..).nth(n)) {
                    self.look_at(id, tab, target, false);
                }
            }
            Some(&(.., Command::Branch(n))) => {
                let Some((repo, want, branches)) = palette.branches else { return };
                let Some(branch) = branches.get(n) else { return };
                let name = branch.name.clone();
                match want {
                    Want::Switch if branch.current => self.say(&format!("You are on {name} already.")),
                    Want::Switch => self.do_git(id, repo, Do::Switch { name, remote: branch.remote }),
                    Want::Merge => self.do_git(id, repo, Do::Merge(name)),
                    Want::Look => {
                        let at = (win.across().0 / 2.0 - 130.0 * win.scale(), 120.0 * win.scale());
                        win.menu = Some(Menu::of_branch(at, repo, branch));
                    }
                }
            }
            Some(&(.., Command::Agent(n))) => {
                let Some((place, pin, all)) = palette.agents else { return };
                let Some(past) = all.get(n) else { return };
                if pin {
                    self.add_pin(None, past.pin(place.folder.to_string_lossy().into_owned()));
                } else {
                    self.open_agent(id, &place, past.agent, past.id.as_deref());
                }
            }
            Some(&(.., Command::Local(n))) => {
                let Some((place, all)) = palette.local else { return };
                let Some((agent, model)) = all.get(n) else { return };
                let line = local::line(agent.program, model);
                self.open_tab_with(id, &place.folder, platform::current_env(), place.shell, Some(line), None);
            }
            Some(&(.., Command::Session(n))) => {
                // Another one may have ended while the list was open.
                let session = palette.sessions.and_then(|all| all.get(n).map(|s| s.0));
                if let Some((k, _)) = session.and_then(|session| self.find_detached(session)) {
                    self.reattach(event_loop, k);
                }
            }
            Some(&(.., Command::Join(n))) => {
                if let Some(peer) = palette.peers.and_then(|mut peers| peers.drain(..).nth(n)) {
                    self.join(event_loop, peer);
                }
            }
            Some(&(.., command)) => self.run(event_loop, id, command),
            None => {}
        }
    }

    fn palette_key(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: &KeyEvent) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let Some(count) = win.palette.as_ref().map(|p| win.entries(p, &self.config).len().max(1)) else {
            return;
        };
        let typed = win.mods.is_empty() || win.mods == ModifiersState::SHIFT;
        let Some(palette) = &mut win.palette else { return };
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => win.palette = None,
            Key::Named(NamedKey::ArrowDown) => palette.selected = (palette.selected + 1) % count,
            Key::Named(NamedKey::ArrowUp) => palette.selected = (palette.selected + count - 1) % count,
            Key::Named(NamedKey::Enter) => {
                let i = palette.selected;
                return self.choose(event_loop, id, i);
            }
            Key::Named(NamedKey::F5) => return self.refresh_branches(id),
            Key::Named(NamedKey::Backspace) => {
                palette.query.pop();
                palette.selected = 0;
            }
            _ if typed => {
                let text = event.text.as_deref().unwrap_or_default();
                palette.query.extend(text.chars().filter(|c| !c.is_control()));
                palette.selected = 0;
            }
            _ => {}
        }
        win.window.request_redraw();
    }

    fn key(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: KeyEvent) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let mods = win.mods;
        win.typed = Instant::now();
        if win.moving() && event.logical_key == Key::Named(NamedKey::Escape) {
            return win.let_go();
        }
        if win.newcomer.is_some() {
            match event.logical_key {
                Key::Named(NamedKey::Escape) => return self.answer_newcomer(false),
                Key::Named(NamedKey::Enter) if mods == ModifiersState::CONTROL => return self.answer_newcomer(true),
                _ => {}
            }
        }
        if let Some(form) = &mut win.form {
            win.window.request_redraw();
            let next = form.key(&event.logical_key, event.text.as_deref(), mods);
            return self.form_next(event_loop, id, next);
        }
        if win.menu.is_some() {
            return self.menu_key(event_loop, id, &event.logical_key);
        }
        if self.config.tmux_keys && win.palette.is_none() && !win.panel.as_ref().is_some_and(|p| p.focused) {
            let held =
                Key::Named(NamedKey::Shift) == event.logical_key || Key::Named(NamedKey::Control) == event.logical_key;
            let ctrl_b = mods == ModifiersState::CONTROL && matches!(&event.logical_key, Key::Character(c) if c == "b");
            if win.prefix && !held {
                win.prefix = false;
                if !ctrl_b {
                    if let Some(command) = command::of_tmux(&event.logical_key) {
                        self.run(event_loop, id, command);
                    }
                    return;
                }
                // Twice sends it to the program.
            } else if ctrl_b {
                win.prefix = true;
                return;
            }
        }
        let base = event.key_without_modifiers();
        let shortcut = command::shortcut(&event.logical_key, &base, mods, &self.config.keys);
        // Without a pane there is only a file to copy, and nothing to stop.
        let selected =
            win.pane().is_none_or(|p| p.session.term.lock().selection_to_string().is_some_and(|t| !t.is_empty()));
        let shortcut = command::or_interrupt(shortcut, &event.logical_key, mods, selected);
        if win.overview.is_some() && !matches!(shortcut, Some(Command::Overview)) {
            return win.overview_key(&event.logical_key, mods);
        }
        if win.palette.is_some() && !matches!(shortcut, Some(Command::Palette)) {
            return self.palette_key(event_loop, id, &event);
        }
        let panel = win.panel.as_ref().filter(|p| p.focused);
        if panel.is_some_and(|p| p.capturing.is_some() || shortcut.is_none()) {
            return self.panel_key(id, &event);
        }
        let at_prompt = win.pane().is_some_and(|p| p.session.blocks().at_prompt());
        if self.select_key(id, &event.logical_key, mods) {
            return;
        }
        if let Some(command) = shortcut.filter(|c| at_prompt || !matches!(c, Command::Suggest)) {
            return self.run(event_loop, id, command);
        }
        if self.search_key(id, &event)
            || self.preview_key(event_loop, id, &event.logical_key)
            || self.suggestion_key(id, &event.logical_key)
        {
            return;
        }
        let Some(win) = self.windows.get_mut(&id) else { return };
        if !matches!(
            event.logical_key,
            Key::Named(NamedKey::Control | NamedKey::Shift | NamedKey::Alt | NamedKey::Super)
        ) {
            win.link = None;
            if let Some(tab) = win.tabs.get_mut(win.active) {
                tab.reading = false;
            }
        }
        let phase = if event.repeat { Phase::Repeat } else { Phase::Press };
        if !self.send_key(id, &event, phase) {
            return;
        }
        let Some(win) = self.windows.get_mut(&id) else { return };
        if !win.down.contains(&event.physical_key) {
            win.down.push(event.physical_key);
        }
        if let Some(pane) = win.pane_mut() {
            pane.fx.press(pressed(&event.logical_key, mods), &self.config.animations);
        }
        win.key_at = Some(Instant::now());
        if self.notice.take().is_some() | self.news.take().is_some() {
            self.redraw_all();
        }
    }

    fn send_key(&mut self, id: WindowId, event: &KeyEvent, phase: Phase) -> bool {
        let Some(mods) = self.windows.get(&id).map(|win| win.mods) else { return false };
        let base = event.key_without_modifiers();
        let press = keys::Press {
            key: &event.logical_key,
            base: &base,
            text: event.text.as_deref(),
            mods,
            right: event.location == KeyLocation::Right,
            numpad: event.location == KeyLocation::Numpad,
            phase,
        };
        self.type_in(id, |mode| keys::send(&press, mode))
    }

    fn key_up(&mut self, id: WindowId, event: &KeyEvent) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        // Only if the program got it, and not a shortcut of ours.
        let Some(i) = win.down.iter().position(|key| *key == event.physical_key) else { return };
        win.down.remove(i);
        // shortcut: not while something is typed together, the panes would each need their own list.
        let hears = win.pane().is_some_and(|p| p.session.term.lock().mode().contains(TermMode::REPORT_EVENT_TYPES));
        if hears {
            self.send_key(id, event, Phase::Release);
        }
    }

    fn mouse_button(&mut self, event_loop: &ActiveEventLoop, id: WindowId, button: MouseButton, pressed: bool) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let code = match button {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
            _ => return,
        };
        if !pressed && button == MouseButton::Left && win.panel.as_ref().is_some_and(|p| p.sliding.is_some()) {
            let x = win.mouse.x as f32;
            self.slide(id, x, true);
            if let Some(panel) = self.windows.get_mut(&id).and_then(|w| w.panel.as_mut()) {
                panel.sliding = None;
            }
            return;
        }
        let preview = win.tabs.get_mut(win.active).and_then(|t| t.preview.as_mut());
        if !pressed && button == MouseButton::Left && preview.is_some_and(Preview::let_go) {
            return win.window.request_redraw();
        }
        if !pressed && button == MouseButton::Left && win.dragging.take().is_some() {
            return win.window.request_redraw();
        }
        if !pressed && button == MouseButton::Left && win.held.is_some() {
            if !win.drop_held(&self.config, &self.fonts) {
                self.say(NO_ROOM);
            }
            return;
        }
        if pressed && !win.focused {
            // A web page has the keyboard. It can be in another tab than this one.
            win.tabs.iter().filter_map(|tab| tab.preview.as_ref()).for_each(Preview::release);
        }
        let mut clicks = 1;
        if pressed && button == MouseButton::Left {
            win.select = None;
            if let Some(edge) = win.edge() {
                return drop(win.window.drag_resize_window(edge));
            }
            let near = |p: PhysicalPosition<f64>| (p.x - win.mouse.x).hypot(p.y - win.mouse.y) < 4.0;
            if let Some((at, p, n)) = win.last_click
                && near(p)
                && at.elapsed() < Duration::from_millis(400)
            {
                clicks = n % 3 + 1;
            }
            win.last_click = Some((Instant::now(), win.mouse, clicks));
        }
        if pressed {
            if button == MouseButton::Right && win.menu.take().is_some() {
                // Another one opens for what is below it.
                let menu = win.hits.iter().rposition(|h| h.1 == Action::Dismiss).unwrap_or(win.hits.len());
                win.hits.truncate(menu);
                win.window.request_redraw();
            }
            let action = win.action();
            match (action, button) {
                // Programs may want the click, see below.
                (Some(Action::Pane(_)), _) => {}
                (Some(action), MouseButton::Right) => return self.open_menu(id, action),
                _ => {}
            }
            match (action, button) {
                (Some(Action::Pane(i)), _) => {
                    if let Some(panel) = &mut win.panel {
                        (panel.focused, panel.capturing) = (false, None);
                    }
                    win.select_pane(i);
                    let (key, outside) = (link_key(win.mods), win.mods.shift_key());
                    if button == MouseButton::Left
                        && key
                        && let Some(link) = win.link_at_mouse()
                    {
                        let tab = win.active;
                        return if outside {
                            platform::open(&link.target)
                        } else {
                            self.look_at(id, tab, link.target, false)
                        };
                    }
                }
                (Some(Action::Tab(i)), MouseButton::Middle) => return self.close_tab(event_loop, id, i),
                (Some(Action::Pin(i)), MouseButton::Middle) => {
                    let pin = self.config.pins.get(i);
                    let tab = pin.and_then(|pin| win.tab_of_pin(pin));
                    return tab.map_or((), |tab| self.close_tab(event_loop, id, tab));
                }
                (Some(action), MouseButton::Left) => return self.click(event_loop, id, action, clicks == 2),
                _ => return,
            }
        }

        let (Some((column, line, _)), Some((point, side))) = (win.mouse_cell(), win.mouse_point()) else { return };
        let (mods, reported) = (win.mods, win.reported);
        let Some(pane) = win.pane_mut() else { return };
        let mut term = pane.session.term.lock();
        // Another computer may have changed the size since.
        if point.column >= term.columns() || point.line.0 >= term.screen_lines() as i32 {
            return;
        }
        let mode = *term.mode();
        // Shift selects text even when the program uses the mouse.
        let report =
            if pressed { mode.intersects(TermMode::MOUSE_MODE) && !mods.shift_key() } else { reported.is_some() };
        if report {
            drop(term);
            if let Some(bytes) = keys::mouse(code, pressed, false, column, line, mods, mode) {
                pane.session.write(bytes);
            }
            win.reported = pressed.then_some(code);
            return;
        }
        if button != MouseButton::Left {
            drop(term);
            if let Some(tab) = win.tab().filter(|_| pressed && button == MouseButton::Right) {
                let pane = Action::Pane(tab.focus);
                self.open_menu(id, pane);
            }
            return;
        }
        if pressed {
            let kind = match clicks {
                1 => SelectionType::Simple,
                2 => SelectionType::Semantic,
                _ => SelectionType::Lines,
            };
            term.selection = Some(Selection::new(kind, point, side));
        } else if term.selection.as_ref().is_some_and(Selection::is_empty) {
            term.selection = None;
        }
        let selected = term.selection.as_ref().filter(|_| !pressed).and_then(|s| s.to_range(&*term));
        drop(term);
        if let Some(range) = selected {
            let place = |p: Point| (p.line.0, p.column.0);
            pane.fx.select(place(range.start), place(range.end), &self.config.animations);
        }
        win.selecting = pressed;
        win.window.request_redraw();
    }

    fn mouse_moved(&mut self, id: WindowId, position: PhysicalPosition<f64>) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let before = win.mouse_cell();
        win.mouse = position;
        win.mouse_inside = true;
        if win.panel.as_ref().is_some_and(|p| p.sliding.is_some()) {
            return self.slide(id, position.x as f32, false);
        }
        let mouse = win.mouse();
        let preview = win.tabs.get_mut(win.active).and_then(|t| t.preview.as_mut());
        if preview.is_some_and(|p| p.drag(mouse)) {
            return win.window.request_redraw();
        }
        if let Some(i) = win.dragging {
            return self.drag_bar(id, i);
        }
        if win.held.is_some() {
            win.drag_held();
            return win.update_icon();
        }
        let cell = win.mouse_cell();
        if win.selecting {
            let Some((point, side)) = win.mouse_point() else { return };
            let Some(pane) = win.pane() else { return };
            let mut term = pane.session.term.lock();
            if (position.y as f32) < pane.at.1 {
                term.scroll_display(Scroll::Delta(1));
            } else if position.y as f32 > pane.area[1] + pane.area[3] {
                term.scroll_display(Scroll::Delta(-1));
            }
            if let Some(selection) = &mut term.selection {
                selection.update(point, side);
            }
            drop(term);
            return win.window.request_redraw();
        }

        let action = win.action();
        let here = (cell.map(|c| (c.0, c.1)), action);
        if (before.map(|b| (b.0, b.1)), win.hover) != here || win.link.is_some() {
            let link = win.link_at_mouse();
            if link != win.link {
                win.link = link;
                win.window.request_redraw();
            }
        }
        win.update_icon();
        if action != win.hover {
            win.hover = action;
            if let (Some(Action::Entry(i)), Some(palette)) = (action, &mut win.palette) {
                palette.selected = i;
            }
            if let (Some(Action::Menu(i)), Some(menu)) = (action, &mut win.menu) {
                menu.selected = Some(i);
            }
            win.window.request_redraw();
        }

        let (mods, reported) = (win.mods, win.reported);
        let (Some((column, line, _)), Some(pane)) = (cell, win.pane()) else { return };
        let here = reported.is_some() || action == win.tab().map(|t| Action::Pane(t.focus));
        if !here || before.map(|b| (b.0, b.1)) == Some((column, line)) {
            return;
        }
        let mode = *pane.session.term.lock().mode();
        if (mode.contains(TermMode::MOUSE_MOTION) || (mode.contains(TermMode::MOUSE_DRAG) && reported.is_some()))
            && let Some(bytes) = keys::mouse(reported.unwrap_or(3), true, true, column, line, mods, mode)
        {
            pane.session.write(bytes);
        }
    }

    fn wheel(&mut self, id: WindowId, delta: MouseScrollDelta) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        if win.palette.is_some() {
            return;
        }
        let (across, down) = match delta {
            MouseScrollDelta::LineDelta(x, y) => (x * 3.0, y * 3.0),
            MouseScrollDelta::PixelDelta(p) => (p.x as f32 / win.cell.w, p.y as f32 / win.cell.h),
        };
        // With Shift the wheel goes sideways.
        let across = if win.mods.shift_key() && across == 0.0 { down } else { across };
        if across != 0.0
            && matches!(win.action(), Some(Action::Show(_)))
            && let Some(preview) = win.tabs.get_mut(win.active).and_then(|t| t.preview.as_mut())
            && preview.slide(-across * 2.0)
        {
            win.window.request_redraw();
            if win.mods.shift_key() || across.abs() > down.abs() {
                return;
            }
        }
        win.wheel += down;
        let lines = win.wheel.trunc() as i32;
        win.wheel -= lines as f32;
        if lines == 0 {
            return;
        }
        if let Some(form) = &mut win.form {
            form.scroll(lines);
            return win.window.request_redraw();
        }
        if let Some(menu) = &mut win.menu {
            menu.scroll(lines);
            return win.window.request_redraw();
        }
        let action = win.action();
        if let Some(panel) = &mut win.panel
            && matches!(action, Some(Action::Panel | Action::Page(_) | Action::Row(..) | Action::Slide(_)))
        {
            let rows = panel.rows(&self.config).len();
            panel.scroll(lines, rows);
            return win.window.request_redraw();
        }
        if matches!(action, Some(Action::Show(_))) {
            let zooms = win.mods.control_key();
            if let Some(preview) = win.tabs.get_mut(win.active).and_then(|t| t.preview.as_mut()) {
                if zooms { preview.zoom(lines as f32 / 3.0) } else { preview.scroll(-lines as f32) }
            }
            return win.window.request_redraw();
        }
        win.link = None;
        // Over an input box that does not show all of its lines, they are scrolled.
        let mouse = win.mouse();
        if let (Some(Action::Pane(i)), Some(tab)) = (action, win.tabs.get_mut(win.active))
            && let Some(pane) = tab.panes.get_mut(i)
            && pane.hidden != (0, 0)
            && ui::contains(pane.input, mouse)
        {
            pane.back += lines.clamp(-(pane.hidden.1 as i32), pane.hidden.0 as i32);
            return win.window.request_redraw();
        }
        let (mods, cell) = (win.mods, win.mouse_cell());
        let under = match win.action() {
            Some(Action::Pane(i) | Action::PaneHead(i) | Action::Block(i, _)) => win.tab().and_then(|t| t.panes.get(i)),
            _ => None,
        };
        let (Some((column, line, _)), Some(pane)) = (cell, under.or(win.pane())) else { return };
        let mut term = pane.session.term.lock();
        let mode = *term.mode();
        let times = lines.unsigned_abs() as usize;
        if mode.intersects(TermMode::MOUSE_MODE) && !mods.shift_key() {
            drop(term);
            let button = if lines > 0 { 64 } else { 65 };
            if let Some(bytes) = keys::mouse(button, true, false, column, line, mods, mode) {
                pane.session.write(bytes.repeat(times));
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            drop(term);
            let key = Key::Named(if lines > 0 { NamedKey::ArrowUp } else { NamedKey::ArrowDown });
            if let Some(bytes) = keys::encode(&key, None, ModifiersState::empty(), mode) {
                pane.session.write(bytes.repeat(times));
            }
        } else {
            term.scroll_display(Scroll::Delta(lines));
            drop(term);
            win.window.request_redraw();
        }
    }

    /// The tab of a shell. Without one: the tab that was used last.
    fn tab_of(&self, session: u64) -> Option<(WindowId, usize)> {
        // The drop-down window may be hidden.
        let there = |(id, win): &(&WindowId, &Win)| self.drop_down != Some(**id) || !win.hidden;
        let last = || {
            self.windows.iter().filter(there).max_by_key(|(_, w)| (w.focused, w.typed)).map(|(id, w)| (*id, w.active))
        };
        self.find(session).or_else(|| self.agent_pane()).map(|(id, i, _)| (id, i)).or_else(last)
    }

    /// Some agents, like opencode, ask without saying where they run. Then it is most likely this one.
    fn agent_pane(&self) -> Option<(WindowId, usize, usize)> {
        let panes = self.windows.iter().flat_map(|(id, win)| {
            let panes = win.tabs.iter().enumerate().flat_map(|(i, t)| t.panes.iter().enumerate().map(move |p| (i, p)));
            panes.map(move |(i, (j, pane))| (*id, i, j, pane, win.focused && i == win.active))
        });
        let running = panes.filter_map(|(id, i, j, pane, seen)| {
            let (agent, _, since) = pane.agent()?;
            Some(((agent.program == "opencode", pane.phone.is_some(), seen, since), (id, i, j)))
        });
        running.max_by_key(|found| found.0).map(|found| found.1)
    }

    /// Looks at what agents change from the moment they start.
    /// Something has changed that the sidebar could say.
    fn look_soon(&mut self, after: Duration) {
        let at = Instant::now() + after;
        self.look_at_asides = Some(self.look_at_asides.map_or(at, |old| old.min(at)));
    }

    /// Asks for what the sidebar says when it is time. Returns when that is next. Nothing is asked while no window shows
    /// it, and only once while nothing runs.
    fn look_aside(&mut self) -> Option<Instant> {
        let at = self.look_at_asides.filter(|_| self.config.tabs.info && !self.looking)?;
        if at > Instant::now() {
            return Some(at);
        }
        self.look_at_asides = None;
        let shown = |win: &&Win| !win.hidden && win.window.is_minimized() != Some(true);
        let side = self.windows.values().filter(shown).filter(|win| win.tabs_at.is_side());
        let panes = side.flat_map(|win| &win.tabs).flat_map(|tab| &tab.panes).filter(|pane| !pane.session.elsewhere());
        let about = |pane: &Pane| {
            // Both look at the blocks, which only one can at a time.
            let agent = pane.agent().map(|(agent, _, since)| (agent.program, since));
            let running = pane.session.blocks().running();
            aside::About {
                session: pane.session.id,
                pid: pane.session.pid,
                running,
                folder: pane.place().map(|place| place.folder),
                branch: pane.session.branch.clone(),
                agent,
            }
        };
        let all: Vec<_> = panes.map(about).collect();
        if all.is_empty() {
            return None;
        }
        let again = all.iter().any(|one| one.running);
        self.looking = true;
        let proxy = self.proxy.clone();
        std::thread::spawn(move || drop(proxy.send_event(UserEvent::Aside(aside::look(all)))));
        if again {
            self.look_soon(aside::EVERY);
        }
        None
    }

    fn follow_agents(&mut self) {
        for pane in self.windows.values_mut().flat_map(|w| &mut w.tabs).flat_map(|t| &mut t.panes) {
            let runs = self.config.agents && pane.agent().is_some();
            let follows = pane.edits.as_ref().is_some_and(|edits| !edits.over);
            if runs && !follows {
                let folder = pane.place().map(|place| place.folder);
                pane.edits = folder.and_then(|dir| Edits::follow(pane.session.id, &dir, self.proxy.clone()));
            } else if !runs && let Some(edits) = &mut pane.edits {
                edits.end();
            }
        }
    }

    /// The agent has changed files. They are shown next to it, and the documents are offered to phones.
    fn edited(&mut self, session: u64, documents: &[PathBuf]) {
        let Some((id, i, j)) = self.find(session).filter(|_| self.config.agents) else { return };
        let Some(tab) = self.windows.get_mut(&id).and_then(|w| w.tabs.get_mut(i)) else { return };
        let pane = &tab.panes[j];
        if let Some(path) = documents.last() {
            pane.session.tap.tell(&remote::offer(&Target::File(path.clone(), None)));
        }
        let Some(edits) = &pane.edits else { return };
        let (target, opens) = (Target::Changes(edits.changes.clone()), !edits.closed);
        // Two agents next to each other do not take the place from one another.
        let others = |target: &Target| {
            let mut edits = tab.panes.iter().filter_map(|p| p.edits.as_ref()).filter(|e| !e.over);
            edits.any(|e| matches!(target, Target::Changes(changes) if *changes == e.changes))
        };
        match &tab.preview {
            Some(preview) if preview.target != target => {
                if !matches!(preview.target, Target::Changes(_)) || others(&preview.target) {
                    return;
                }
            }
            None if !opens => return,
            _ => {}
        }
        match &mut tab.preview {
            Some(preview) if preview.target == target => preview.refresh(),
            _ => self.look_at(id, i, target, false),
        }
    }

    fn show_changes(&mut self, id: WindowId) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let i = win.active;
        let edits = win.pane_mut().and_then(|pane| pane.edits.as_mut()).filter(|e| !e.changes.list().is_empty());
        let Some(edits) = edits else {
            return self.say("No agent has changed files from this pane yet.");
        };
        edits.closed = false;
        let target = Target::Changes(edits.changes.clone());
        self.look_at(id, i, target, false);
    }

    fn find(&self, session: u64) -> Option<(WindowId, usize, usize)> {
        self.windows.iter().find_map(|(id, win)| {
            win.tabs.iter().enumerate().find_map(|(i, tab)| {
                let j = tab.panes.iter().position(|p| p.session.id == session)?;
                Some((*id, i, j))
            })
        })
    }

    fn answer(session: &Session, size: WindowSize, config: &Config, event: TermEvent) -> Option<TermEvent> {
        let asks =
            matches!(event, TermEvent::PtyWrite(_) | TermEvent::ColorRequest(..) | TermEvent::TextAreaSizeRequest(_));
        if session.peer && asks {
            return None;
        }
        let reply = match event {
            // Programs ask this to find out about sixel pictures, the 4 says yes.
            TermEvent::PtyWrite(text) if text == "\x1b[?6c" => "\x1b[?62;4;22c".into(),
            TermEvent::PtyWrite(text) => text,
            TermEvent::ColorRequest(index, reply) => {
                let [r, g, b] = draw::table_color(index, session.term.lock().colors(), config.theme());
                reply(TermRgb { r, g, b })
            }
            TermEvent::TextAreaSizeRequest(reply) => reply(size),
            other => return Some(other),
        };
        session.write(reply.into_bytes());
        None
    }

    fn spare_event(&mut self, session: u64, event: TermEvent) {
        if let Some((id, early)) = &mut self.warming
            && *id == session
        {
            return early.push(event);
        }
        let cell = self.usual_cell();
        let Some(spare) = self.spare.as_mut().filter(|s| s.session.id == session) else { return };
        match Self::answer(&spare.session, spare.grid.window_size(cell), &self.config, event) {
            Some(TermEvent::Title(title)) => spare.session.title = short_title(title),
            Some(TermEvent::ChildExit(_) | TermEvent::Exit) => self.spare = None,
            _ => {}
        }
    }

    fn term_event(&mut self, event_loop: &ActiveEventLoop, session: u64, event: TermEvent) {
        let Some((id, i, j)) = self.find(session) else {
            if let Some(event) = self.detached_event(event_loop, session, event) {
                self.spare_event(session, event);
            }
            return;
        };
        let Some(win) = self.windows.get_mut(&id) else { return };
        let visible = i == win.active && win.tabs[i].visible().contains(&j);
        if visible && win.tabs[i].focus == j && matches!(event, TermEvent::Wakeup) {
            win.link = None;
            if let Some(search) = &mut win.search {
                search.stale = true;
            }
        }
        let cell = win.cell;
        let pane = &mut win.tabs[i].panes[j];
        let size = pane.grid.window_size(cell);
        let Some(event) = Self::answer(&pane.session, size, &self.config, event) else { return };
        match event {
            TermEvent::Wakeup if visible => win.redraw_for_output(),
            TermEvent::Title(title) => {
                pane.session.title = short_title(title);
                win.seen();
            }
            TermEvent::ResetTitle => {
                pane.session.title.clear();
                win.seen();
            }
            // Only the program the user is with, and not without a word: any printed text can ask for this.
            TermEvent::ClipboardStore(ClipboardType::Clipboard, text)
                if self.config.program_copy && visible && win.focused && win.tabs[i].focus == j =>
            {
                let long = text.chars().count();
                self.copy(text);
                self.news = Some(format!("What runs here has put {long} characters into the clipboard."));
                self.redraw_all();
            }
            TermEvent::Bell => self.call_user(session, "wants your attention"),
            TermEvent::ChildExit(_) | TermEvent::Exit => self.close_pane(event_loop, id, i, j),
            _ => {}
        }
    }

    fn shell_event(&mut self, session: u64, event: ShellEvent) {
        if let Some((k, j)) = self.find_detached(session) {
            let pane = &mut self.detached[k].panes[j];
            match event {
                ShellEvent::Prompt { folder, branch } => {
                    pane.at(Some(folder), branch, None);
                    pane.begin();
                }
                ShellEvent::Away(there) => pane.at(None, None, Some(there)),
                ShellEvent::Done { command, took, failed, away } => {
                    pane.session.took = Some(took);
                    if let Some(history) = self.history.as_mut().filter(|_| pane.session.marked && !away) {
                        history.add(pane.session.folder.as_deref(), &command);
                    }
                    if took >= LONG {
                        self.call_user(session, &finished(&command, took, failed));
                    }
                }
                ShellEvent::Message(text) => {
                    pane.told = Some(text.clone());
                    self.call_user(session, &text);
                }
                ShellEvent::Started => pane.told = None,
            }
            return;
        }
        let Some((id, i, j)) = self.find(session) else {
            if let (Some(spare), ShellEvent::Prompt { folder, branch }) = (&mut self.spare, event)
                && spare.session.id == session
            {
                (spare.session.folder, spare.session.branch) = (Some(folder), branch);
                trace("spare shell ready");
            }
            return;
        };
        let Some(win) = self.windows.get_mut(&id) else { return };
        let pane = &mut win.tabs[i].panes[j];
        match event {
            ShellEvent::Away(there) => {
                pane.at(None, None, Some(there));
                win.seen();
            }
            ShellEvent::Prompt { folder, branch } => {
                pane.at(Some(folder), branch, None);
                pane.begin();
                win.seen();
                // A new prompt: the branch may be another one, and ports are free again.
                let soon = Instant::now() + Duration::from_millis(300);
                self.look_at_asides = Some(self.look_at_asides.map_or(soon, |old| old.min(soon)));
                trace("prompt");
                if self.history.is_none() {
                    self.history = Some(History::load(Config::data_dir().map(|d| d.join("history.txt"))));
                }
                let (grid, cell) = (win.place(&self.config, win.area(), self.config.boxed()).1, win.cell);
                self.warm_up(grid, cell);
            }
            ShellEvent::Done { command, took, failed, away } => {
                pane.session.took = Some(took);
                // Other shells cannot prove that a command was really theirs.
                if let Some(history) = self.history.as_mut().filter(|_| pane.session.marked && !away) {
                    history.add(pane.session.folder.as_deref(), &command);
                }
                win.window.request_redraw();
                if took >= LONG {
                    self.call_user(session, &finished(&command, took, failed));
                }
                self.follow_agents();
            }
            ShellEvent::Started => {
                pane.told = None;
                self.follow_agents();
                self.look_soon(Duration::from_secs(2));
            }
            ShellEvent::Message(text) => {
                pane.told = Some(text.clone());
                self.call_user(session, &text);
            }
        }
    }

    fn call_user(&mut self, session: u64, text: &str) {
        if let Some((k, j)) = self.find_detached(session) {
            if self.config.notifications {
                platform::notify(&self.detached[k].panes[j].session.label(), text);
            }
            return;
        }
        let Some((id, i, j)) = self.find(session) else { return };
        let Some(win) = self.windows.get_mut(&id) else { return };
        if win.focused && i == win.active && win.tabs[i].visible().contains(&j) {
            return;
        }
        let pane = &mut win.tabs[i].panes[j];
        pane.alert = true;
        let again = pane.messaged.is_some_and(|at| at.elapsed() < Duration::from_secs(2));
        if !win.focused && !again && self.config.notifications {
            pane.messaged = Some(Instant::now());
            platform::notify(&pane.session.label(), text);
            win.window.request_user_attention(Some(UserAttentionType::Informational));
        }
        win.window.request_redraw();
    }
}

fn finished(command: &str, took: Duration, failed: bool) -> String {
    let how = if failed { "failed" } else { "finished" };
    let command: String = command.chars().filter(|c| !c.is_control()).take(80).collect();
    format!("{command} {how} after {}", blocks::time(took))
}

/// What a phone lists.
fn info(pane: &Pane) -> Info {
    let session = &pane.session;
    let blocks = session.blocks();
    let running = blocks.current().map(|(command, _)| command.chars().filter(|c| !c.is_control()).take(200).collect());
    drop(blocks);
    // Shells without marks do not say when they are at a prompt, but full-screen programs show.
    let full = session.term.lock().mode().contains(TermMode::ALT_SCREEN);
    let running = running.or((full && !session.title.is_empty()).then(|| session.title.clone()));
    Info {
        id: session.id,
        name: session.label(),
        shell: session.shell.clone(),
        folder: session.folder.clone(),
        branch: session.branch.clone(),
        running,
        alert: pane.alert,
    }
}

pub fn pin_name(pin: &Pin) -> String {
    if let Some(name) = &pin.name {
        return name.clone();
    }
    let folder = &pin.folder;
    let name = Path::new(folder).file_name().map(|name| name.to_string_lossy().into_owned());
    name.unwrap_or(folder.trim_end_matches(['/', '\\']).to_owned())
}

/// For letters the colors of the theme in turn, so neighbors differ. Icons have that of the text.
pub fn pin_color(i: usize, pin: &Pin, theme: &Theme) -> Rgb {
    if pin.icon.is_some() { theme.fg } else { theme.ansi[[4, 3, 5, 2, 6, 1][i % PINS]] }
}

impl Pane {
    /// Types what it was opened for.
    fn begin(&mut self) {
        if let Some(line) = self.start.take() {
            self.session.write(format!("{line}\r").into_bytes());
        }
    }

    /// Where its prompt is: in a folder here, or on a server.
    fn at(&mut self, folder: Option<PathBuf>, branch: Option<String>, away: Option<String>) {
        (self.session.folder, self.session.branch, self.session.away) = (folder, branch, away);
    }

    /// What to type as soon as the shell is ready.
    fn start_with(&mut self, line: Option<String>) {
        // A shell without marks does not say when it is ready, but it reads what was typed before.
        let ready = !self.session.marked || self.session.blocks().at_prompt();
        self.start = line;
        if ready {
            self.begin();
        }
    }

    /// The folder and the shell, for another one like it.
    fn place(&self) -> Option<Place> {
        let folder = own_folder(self)?;
        // Shells do not agree on the slash.
        let folder = if cfg!(windows) { folder.to_string_lossy().replace('/', "\\").into() } else { folder };
        Some(Place { folder, shell: self.shell.clone() })
    }

    /// The agent that runs in it, the session if the command says so, and since when.
    fn agent(&self) -> Option<(&'static Agent, Option<String>, SystemTime)> {
        let blocks = self.session.blocks();
        let (command, at) = blocks.current()?;
        let (agent, session) = Agent::of_command(command)?;
        Some((agent, session, SystemTime::now() - at.elapsed()))
    }
}

fn own_links(config: &Config) -> Rc<links::Own> {
    Rc::new(links::Own::new(&config.links).unwrap_or_default())
}

/// Where the shell of a pane is. The folders of another computer are not here.
fn own_folder(pane: &Pane) -> Option<PathBuf> {
    pane.session.folder.clone().filter(|_| !pane.session.elsewhere())
}

/// The tabs that "Close the other tabs" closes. Those with a pin stay.
fn others(tabs: &[Tab], but: usize) -> Vec<usize> {
    (0..tabs.len()).filter(|&i| i != but && tabs[i].pin.is_none()).collect()
}

/// So that the list of sessions is not behind it.
fn win_close_panel(win: Option<&mut Win>) {
    if let Some(win) = win {
        win.panel = None;
    }
}

const NO_ROOM: &str = "There is no room for another pane.";

fn roomy(grid: GridSize) -> bool {
    grid.cols >= 16 && grid.lines >= 4
}

/// Held to open a link.
fn link_key(mods: ModifiersState) -> bool {
    if cfg!(target_os = "macos") { mods.super_key() } else { mods.control_key() }
}

fn level(on_top: bool) -> WindowLevel {
    if on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal }
}

/// Until when the next frame waits if it only shows new output.
fn output_waits(last_frame: Option<Instant>, typed: Instant, now: Instant) -> Option<Instant> {
    let at = last_frame? + FRAME;
    (at > now && now.duration_since(typed) > ANSWER).then_some(at)
}

/// When the message that is shown goes away. A new one gets its whole time, and a mistake more of it.
fn told_until(told: &mut Option<(String, Instant)>, shown: Option<(&str, bool)>, now: Instant) -> Option<Instant> {
    let Some((text, bad)) = shown else {
        *told = None;
        return None;
    };
    if told.as_ref().is_none_or(|told| told.0 != text) {
        *told = Some((text.to_owned(), now + Duration::from_secs(if bad { 8 } else { 4 })));
    }
    told.as_ref().map(|told| told.1)
}

fn notice<'a>(wrong: &'a Option<String>, news: &'a Option<String>) -> Option<(&'a str, bool)> {
    wrong.as_deref().map(|text| (text, true)).or(news.as_deref().map(|text| (text, false)))
}

fn suggestions(session: &Session, typed: &str, history: &History) -> Vec<Item> {
    let slash = if matches!(session.shell.as_str(), "bash" | "zsh" | "fish") { '/' } else { std::path::MAIN_SEPARATOR };
    complete::items(typed, session.folder.as_deref(), history, slash)
}

/// What `arrange` has to know about a pane.
struct Edges {
    area: Rect,
    /// Where the text starts, and what stays free below all of it.
    at: (f32, f32),
    foot: f32,
    /// Lines of the prompt above the input.
    above: usize,
    /// The input goes to the edges of the pane.
    flush: bool,
}

/// Puts the output above the input box and the text of both on their lines. Returns where the two are.
/// `fits` is how many columns a narrow box has, and how many are left of it.
fn arrange(
    rows: &mut [Row],
    first: usize,
    Edges { area, at, foot, above, flush }: Edges,
    cell: Cell,
    scale: f32,
    fits: Option<(usize, usize)>,
) -> [Rect; 2] {
    let u = |v: f32| (v * scale).round();
    let [x, y, width, height] = ui::sheet(area, scale);
    let (edge, inside) = (if flush { 0.0 } else { u(ui::BOX_EDGE) }, u(ui::BOX_INSIDE));
    let tall = (above + blocks::heights(&rows[first..]).max(1)) as f32 * cell.h + 2.0 * inside;
    let mut input = [x + edge, y + height - foot - edge - tall, width - 2.0 * edge, tall];
    if let Some((columns, left)) = fits {
        let pad = at.0 - input[0];
        input[0] += left as f32 * cell.w;
        input[2] = columns as f32 * cell.w + 2.0 * pad;
        rows[first..].iter_mut().for_each(|row| row.shift += left as i32);
    }
    let output = [x, at.1, width, (input[1] - u(ui::BOX_GAP) - at.1).max(0.0)];
    let end = output[3];
    let mut height = 0;
    for (i, row) in rows.iter_mut().enumerate() {
        height += (i >= first && !row.joined) as usize;
        row.y = if i < first {
            end - (first - i) as f32 * cell.h
        } else {
            input[1] + inside - at.1 + (above + height.saturating_sub(1)) as f32 * cell.h
        };
    }
    [output, input]
}

fn pressed(key: &Key, mods: ModifiersState) -> Pressed {
    let plain = !mods.control_key() && !mods.alt_key() && !mods.super_key();
    match key {
        Key::Named(NamedKey::Enter) if plain => Pressed::Enter,
        Key::Named(NamedKey::Backspace | NamedKey::Delete) => Pressed::Delete,
        Key::Named(NamedKey::Tab) => Pressed::Tab,
        Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown) if plain => Pressed::Vertical,
        Key::Named(NamedKey::Space) if plain => Pressed::Text(' '),
        // Ctrl+Alt is AltGr.
        Key::Character(c) if plain || (mods.control_key() && mods.alt_key()) => {
            c.chars().next().map_or(Pressed::Other, Pressed::Text)
        }
        _ => Pressed::Other,
    }
}

fn short_title(title: String) -> String {
    let name = title.rsplit(['\\', '/']).next().and_then(|name| name.strip_suffix(".exe"));
    name.map(str::to_owned).unwrap_or(title)
}

fn watch_config(proxy: EventLoopProxy<UserEvent>) -> Option<notify::RecommendedWatcher> {
    let path = Config::path()?;
    let dir = path.parent()?;
    std::fs::create_dir_all(dir).ok()?;
    let file = path.file_name()?.to_owned();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event.is_ok_and(|e| !e.kind.is_access() && e.paths.iter().any(|p| p.file_name() == Some(&file))) {
            // Editors truncate before writing, so wait a moment.
            std::thread::sleep(Duration::from_millis(50));
            let _ = proxy.send_event(UserEvent::ConfigChanged);
        }
    })
    .ok()?;
    watcher.watch(dir, notify::RecursiveMode::NonRecursive).ok()?;
    Some(watcher)
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        self.start_gpu(event_loop);
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            // Not while the first window opens.
            std::thread::sleep(Duration::from_secs(5));
            while proxy.send_event(UserEvent::LookForUpdate).is_ok() {
                std::thread::sleep(DAY);
            }
        });
        if let Some(dir) = self.first_dir.take() {
            self.open_window(event_loop, &dir, HashMap::new());
        }
        let keys = self.proxy.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed {
                let _ = keys.send_event(UserEvent::DropDown);
            }
        }));
        self.take_hotkey();
        let slow = self.proxy.clone();
        complete::on_read(move || drop(slow.send_event(UserEvent::FolderRead)));
        if let Some(request) = self.first_request.take() {
            self.request(event_loop, request);
        }
        if self.config.remote {
            self.switch_remote(false);
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.saving.drain(..).for_each(|thread| drop(thread.join()));
    }

    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            let due = |w: &&Win| w.focused || w.next_frame.is_some_and(|at| at <= Instant::now());
            self.windows.values().filter(due).for_each(|w| w.window.request_redraw());
            // A window that is not drawn now, like a minimized one, would be due again and again.
            let over = |w: &&mut Win| w.next_frame.is_some_and(|at| at <= Instant::now());
            self.windows.values_mut().filter(over).for_each(|w| w.next_frame = None);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Also without a window, or an old message would wait for the next one.
        let gone = told_until(&mut self.told, notice(&self.notice, &self.news), Instant::now());
        if gone.is_some_and(|at| at <= Instant::now()) {
            (self.notice, self.news, self.told) = (None, None, None);
            self.redraw_all();
        }
        let keeps = self.keep_windows();
        let looks = self.look_aside();
        let next = self.windows.values().filter(|w| w.blinking(&self.config)).map(|w| {
            let blinks = w.typed.elapsed().as_millis() / BLINK.as_millis();
            w.typed + BLINK * (blinks as u32 + 1)
        });
        let next = next.chain(self.windows.values().filter(|w| !w.hidden).filter_map(|w| w.next_frame));
        let next = next.chain(self.told.as_ref().map(|told| told.1));
        let next = next.chain(keeps).chain(looks);
        event_loop.set_control_flow(next.min().map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        if !matches!(event, UserEvent::Term(_, TermEvent::Wakeup) | UserEvent::Frame) {
            self.windows_changed();
        }
        match event {
            UserEvent::Term(session, event) => self.term_event(event_loop, session, event),
            UserEvent::Shell(session, event) => self.shell_event(session, event),
            UserEvent::GpuReady(Ok(gpu)) => {
                for win in self.windows.values_mut() {
                    if let Err(e) = win.attach(&gpu) {
                        self.notice = Some(e);
                    }
                }
                self.gpu = Some(gpu);
                self.load_effects();
                let ids: Vec<WindowId> = self.windows.keys().copied().collect();
                ids.into_iter().for_each(|id| self.show(id));
                self.load_wallpaper();
                self.update_tray();
            }
            UserEvent::Spare(spare) => {
                let Some((expected, early)) = self.warming.take() else { return };
                match spare {
                    Ok(spare) if spare.session.id != expected => self.warming = Some((expected, early)),
                    Ok(spare) => {
                        let id = spare.session.id;
                        self.spare = Some(spare);
                        early.into_iter().for_each(|event| self.spare_event(id, event));
                    }
                    Err(e) => log!("no spare shell: {e}"),
                }
            }
            UserEvent::GpuReady(Err(e)) => {
                log!("{e}");
                platform::notify("ffs cannot draw", &e);
            }
            UserEvent::GpuLost => self.lose_gpu(event_loop),
            UserEvent::ConfigChanged => self.reload_config(),
            UserEvent::Wallpaper(wallpaper, picture)
                if (&wallpaper.image, wallpaper.style, wallpaper.blur)
                    == (&self.config.wallpaper.image, self.config.wallpaper.style, self.config.wallpaper.blur) =>
            {
                let picture = picture.inspect_err(|e| self.notice = Some(e.clone())).ok();
                if let Some(gpu) = &mut self.gpu {
                    gpu.set_wallpaper(picture);
                }
                self.redraw_all();
            }
            UserEvent::Wallpaper(..) => {}
            UserEvent::Recorded(Ok(path)) => self.say(&format!("Saved {}", path.display())),
            UserEvent::Recorded(Err(e)) => self.complain(&e),
            UserEvent::Frame => {
                self.windows.values().filter(|w| w.is_seen()).for_each(|w| w.window.request_redraw());
            }
            UserEvent::Video(Ok(path)) => {
                self.set("wallpaper", &path.to_string_lossy(), true);
                self.windows.values_mut().filter_map(|w| w.panel.as_mut()).for_each(Panel::find_videos);
            }
            UserEvent::Links(links) => {
                self.windows.values_mut().filter_map(|w| w.panel.as_mut()).for_each(|p| p.agents = Some(links.clone()));
                self.redraw_all();
            }
            UserEvent::Connected(Ok(text)) => self.say(&text.replace('\n', " ")),
            UserEvent::Video(Err(e)) | UserEvent::Connected(Err(e)) => self.complain(&e),
            UserEvent::Edited(session, documents) => self.edited(session, &documents),
            UserEvent::Picture(path) => self.set("wallpaper", &path.to_string_lossy(), true),
            UserEvent::PromptFile(id, file) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.form.iter_mut().for_each(|form| form.take_file(&file.to_string_lossy()));
                    win.window.request_redraw();
                }
            }
            UserEvent::Aside(all) => {
                self.looking = false;
                for (session, aside) in all {
                    let Some((id, i, j)) = self.find(session) else { continue };
                    let Some(win) = self.windows.get_mut(&id) else { continue };
                    let pane = &mut win.tabs[i].panes[j];
                    if pane.aside != aside {
                        pane.aside = aside;
                        win.window.request_redraw();
                    }
                }
            }
            UserEvent::Answer(id, answer) => {
                // Without the question on the screen the user does not want it any more.
                let form = self.windows.get_mut(&id).map(|win| &mut win.form);
                let Some(slot) = form.filter(|form| form.as_ref().is_some_and(Form::is_ask)) else { return };
                match (answer, slot.as_mut()) {
                    (Ok(line), _) => {
                        *slot = None;
                        self.paste(id, &line);
                    }
                    (Err(e), Some(form)) => form.fail(e),
                    _ => {}
                }
                self.redraw_all();
            }
            UserEvent::Prompt(id, done) => {
                let win = self.windows.get_mut(&id);
                let form = win.map(|win| &mut win.form).filter(|form| form.as_ref().is_some_and(Form::is_prompt));
                match (done, form) {
                    (Ok(name), form) => {
                        form.map(Option::take);
                        self.set("prompt", &name, true);
                    }
                    (Err(e), Some(Some(form))) => form.fail(e),
                    (Err(e), _) => self.complain(&e),
                }
                self.redraw_all();
            }
            UserEvent::Fonts(files) => match font::add(&files) {
                Ok(family) => {
                    // More styles of the font in use do not change the settings.
                    self.load_fonts(&family);
                    self.set("font", &family, true);
                }
                Err(e) => self.complain(&e),
            },
            UserEvent::LookForUpdate if self.config.updates => self.look_for_update(false),
            UserEvent::LookForUpdate => {}
            // Found while the one before is being installed.
            UserEvent::Update(..) if matches!(update::state(), State::Installing(_)) => {}
            UserEvent::Update(found, asked) => {
                match found {
                    Ok(Some(version)) => update::set(State::Out(version)),
                    Ok(None) => update::set(State::Newest),
                    Err(e) if asked => {
                        update::set(State::Unknown);
                        self.complain(&e);
                    }
                    // Without a connection there is nothing to tell.
                    Err(e) => log!("{e}"),
                }
                self.redraw_all();
            }
            UserEvent::UpdateFailed(why) => {
                if let State::Installing(version) = update::state() {
                    update::set(State::Out(version));
                }
                self.complain(&format!("The update did not work. {why}"));
            }
            UserEvent::Request(request) => self.request(event_loop, request),
            UserEvent::Remote(ask) => self.remote(event_loop, ask),
            UserEvent::Sessions(words, reply) => {
                let _ = reply.try_send(self.sessions(event_loop, &words));
            }
            UserEvent::Resume(lines) => self.resume_agents(lines),
            UserEvent::Control(step, reply) => self.control(event_loop, *step, reply),
            UserEvent::Git(id, repo, news) => self.git_news(event_loop, id, repo, *news),
            UserEvent::Agents(id, news) => self.agent_news(id, news),
            UserEvent::StartFolder(folder) => self.set("start-folder", &folder.to_string_lossy(), true),
            UserEvent::Pinned(i, folder) => {
                let (folder, mut pins) = (folder.to_string_lossy().into_owned(), self.config.pins.clone());
                let mut new = Pin { folder, ..pins.get(i).cloned().unwrap_or_default() };
                // A session belongs to its folder, so there it is a new one.
                if new.session.take().is_some() {
                    new.name = new.agent.as_deref().and_then(agents::by_program).map(|agent| agent.name.into());
                }
                if pins.iter().any(|pin| pin.key() == new.key()) {
                    return self.say("This folder is pinned already.");
                }
                match pins.get_mut(i) {
                    Some(pin) => *pin = new,
                    None => pins.push(new),
                }
                self.set_pins(&pins);
            }
            UserEvent::Preview(id, target, loaded) => {
                if let Some((preview, window)) = self.find_preview(id).filter(|(p, _)| p.target == target) {
                    preview.take(loaded);
                    window.request_redraw();
                }
            }
            UserEvent::PreviewChanged(id) => {
                if let Some((preview, _)) = self.find_preview(id) {
                    preview.refresh();
                }
            }
            UserEvent::PageTitle(id, title) => {
                if let Some((preview, window)) = self.find_preview(id) {
                    preview.title = title;
                    window.request_redraw();
                }
            }
            UserEvent::PageOpens(id, url) => {
                if let Some((preview, _)) = self.find_preview(id) {
                    preview.open(Target::Web(url));
                }
            }
            UserEvent::DropDown => self.drop_down(event_loop),
            UserEvent::FolderRead => self.suggest_again(),
            UserEvent::Access(event) => {
                let Some(win) = self.windows.get_mut(&event.window_id) else { return };
                match event.window_event {
                    accesskit_winit::WindowEvent::ActionRequested(request) => {
                        if let Some(i) = access::tab(&request).filter(|i| *i < win.tabs.len()) {
                            win.select_tab(i);
                        }
                    }
                    accesskit_winit::WindowEvent::InitialTreeRequested => win.said = access::Said::default(),
                    accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
                }
                win.window.request_redraw();
            }
            #[cfg(windows)]
            UserEvent::Guest(guest) => self.take_guest(event_loop, guest),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::MouseInput { .. } | WindowEvent::KeyboardInput { .. }) {
            self.windows_changed();
        }
        let Some(win) = self.windows.get_mut(&id) else { return };
        if let Some(access) = &mut win.access {
            access.process_event(&win.window, &event);
        }
        match event {
            WindowEvent::CloseRequested => self.close_window(event_loop, id),
            WindowEvent::Resized(size) => {
                win.size = size;
                if size.width == 0 || size.height == 0 {
                    return;
                }
                if let (Some(gpu), Some((surface, config))) = (&self.gpu, &mut win.surface) {
                    (config.width, config.height) = (size.width, size.height);
                    surface.configure(&gpu.device, config);
                }
                win.layout(&self.config, &self.fonts);
                if self.recorder.as_ref().is_some_and(|r| r.window == id && !r.fits((size.width, size.height))) {
                    self.stop_recording();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => win.layout(&self.config, &self.fonts),
            WindowEvent::Occluded(hidden) => {
                win.hidden = hidden;
                win.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                win.fit_boxes(&self.config, &self.fonts);
                win.fit_previews();
                let Some(gpu) = &mut self.gpu else { return };
                // The video waits until its frame is taken, so it rests behind a window that nobody sees.
                if let Some(frame) = self.player.as_ref().filter(|_| win.is_seen()).and_then(Player::take) {
                    gpu.set_wallpaper(Some(frame));
                }
                let notice = notice(&self.notice, &self.news);
                win.render(gpu, &mut self.fonts, &self.config, notice, self.history.as_ref(), &mut self.recorder);
                win.tell(&self.config, notice.map(|n| n.0));
                if let Some(at) = win.key_at.take() {
                    trace(&format!("key to frame {:.2} ms, at", at.elapsed().as_secs_f64() * 1e3));
                }
            }
            WindowEvent::Focused(focused) => {
                win.focused = focused;
                win.down.clear();
                if !focused && win.held.is_some() {
                    win.let_go();
                }
                win.typed = Instant::now();
                if focused {
                    self.look_at_asides = Some(Instant::now());
                }
                if let Some(pane) = win.pane_mut()
                    && pane.session.term.lock().mode().contains(TermMode::FOCUS_IN_OUT)
                {
                    pane.session.write(if focused { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
                }
                win.seen();
            }
            WindowEvent::ModifiersChanged(mods) => {
                win.mods = mods.state();
                win.update_icon();
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && win.preedit.is_empty() =>
            {
                self.key(event_loop, id, event);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Released => {
                self.key_up(id, &event)
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                if let Some(pane) = win.pane() {
                    let size = PhysicalSize::new(win.cell.w, win.cell.h);
                    win.window.set_ime_cursor_area(PhysicalPosition::new(pane.cursor.0, pane.cursor.1), size);
                }
                win.preedit = text;
                win.window.request_redraw();
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                win.preedit.clear();
                if let Some(form) = &mut win.form {
                    form.insert(&text);
                } else if let Some(palette) = &mut win.palette {
                    palette.query.push_str(&text);
                    palette.selected = 0;
                } else if let Some(search) = &mut win.search {
                    search.query.push_str(&text);
                    return self.search_again(id);
                } else if win.select.is_none() {
                    self.type_in(id, |_| Some(text.clone().into_bytes()));
                    return self.redraw_all();
                }
                win.window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => self.mouse_moved(id, position),
            WindowEvent::CursorLeft { .. } => {
                win.mouse_inside = false;
                win.hover = None;
                win.window.request_redraw();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.mouse_button(event_loop, id, button, state == ElementState::Pressed);
            }
            WindowEvent::MouseWheel { delta, .. } => self.wheel(id, delta),
            WindowEvent::DroppedFile(path) if win.panel.is_some() && path.extension().is_some_and(|e| e == "zip") => {
                match packs::add(&path.to_string_lossy()) {
                    Ok(added) => self.say(added.lines().next().unwrap_or_default()),
                    Err(e) => self.complain(&e),
                }
            }
            WindowEvent::DroppedFile(path) => {
                let path = path.to_string_lossy();
                let text = if path.contains(' ') { format!("\"{path}\" ") } else { format!("{path} ") };
                self.paste(id, &text);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(short_title(r"C:\Program Files\PowerShell\pwsh.exe".into()), "pwsh");
        assert_eq!(short_title("vim src/main.rs".into()), "vim src/main.rs");
    }

    fn row(line: i32, joined: bool) -> Row {
        let line = alacritty_terminal::index::Line(line);
        Row { line, block: None, head: false, hidden: 0, skip: 0, end: 80, shift: 0, joined, y: 0.0 }
    }

    #[test]
    fn output_is_above_the_input_box() {
        let cell = Cell { w: 10.0, h: 20.0, baseline: 15.0, glyph_h: 18.0, stroke: 1.0 };
        // Two lines of output, and two of input of which the second goes on where the first ends.
        let mut rows = [row(0, false), row(1, false), row(2, false), row(2, true), row(3, false)];
        let area = [0.0, 0.0, 800.0, 600.0];
        let pane = |above, flush| Edges { area, at: (20.0, 40.0), foot: 0.0, above, flush };
        let [output, input] = arrange(&mut rows, 2, pane(0, false), cell, 1.0, None);
        assert!(output[1] + output[3] <= input[1] && input[1] + input[3] <= 600.0, "{output:?} {input:?}");
        assert_eq!(rows[1].y + cell.h, output[3], "the last line touches the end");
        assert_eq!(rows[1].y - rows[0].y, cell.h);
        assert_eq!((rows[2].y, rows[3].y + cell.h), (rows[3].y, rows[4].y));
        // A narrow box in the middle moves its text along.
        let [_, narrow] = arrange(&mut rows, 2, pane(0, false), cell, 1.0, Some((30, 25)));
        assert_eq!((rows[1].shift, rows[2].shift), (0, 25));
        assert!(narrow[0] >= 250.0 && narrow[2] < input[2]);
        // Only a line above it: it reaches the edges of the pane, and a prompt with two lines makes it higher.
        let [_, flush] = arrange(&mut rows, 2, pane(1, true), cell, 1.0, None);
        assert_eq!((flush[0], flush[2], flush[1] + flush[3]), (4.0, 792.0, 596.0));
        assert_eq!((flush[3], rows[2].y + 40.0), (input[3] + cell.h, flush[1] + ui::BOX_INSIDE + cell.h));
    }

    #[test]
    fn keys_start_the_effect_that_fits() {
        let (none, ctrl, alt) = (ModifiersState::empty(), ModifiersState::CONTROL, ModifiersState::ALT);
        let letter = Key::Character("q".into());
        assert!(matches!(pressed(&letter, none), Pressed::Text('q')));
        assert!(matches!(pressed(&letter, ctrl), Pressed::Other));
        assert!(matches!(pressed(&letter, ctrl | alt), Pressed::Text('q')), "AltGr");
        assert!(matches!(pressed(&Key::Named(NamedKey::Enter), none), Pressed::Enter));
        assert!(matches!(pressed(&Key::Named(NamedKey::ArrowUp), ctrl), Pressed::Other));
        assert!(matches!(pressed(&Key::Named(NamedKey::Backspace), ctrl), Pressed::Delete));
    }

    #[test]
    fn a_notification_has_no_control_characters() {
        let text = finished("cargo\x1b[31m build\n", Duration::from_secs(90), true);
        assert!(text.starts_with("cargo[31m build failed after ") && !text.contains(char::is_control), "{text}");
    }

    #[test]
    fn what_is_wrong_comes_before_news() {
        let (wrong, news) = (Some("wrong".to_owned()), Some("news".to_owned()));
        assert_eq!(notice(&wrong, &news), Some(("wrong", true)));
        assert_eq!(notice(&None, &news), Some(("news", false)));
        assert_eq!(notice(&None, &None), None);
    }

    #[test]
    fn output_waits_for_the_next_frame_but_an_echo_does_not() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        assert_eq!(output_waits(None, start, after(500)), None);
        assert_eq!(output_waits(Some(after(500)), start, after(503)), Some(after(508)));
        assert_eq!(output_waits(Some(after(500)), start, after(508)), None);
        assert_eq!(output_waits(Some(after(500)), after(499), after(503)), None, "a key was pressed");
    }

    #[test]
    fn messages_go_away_by_themselves() {
        let (start, mut told) = (Instant::now(), None);
        let after = |secs| start + Duration::from_secs(secs);
        assert_eq!(told_until(&mut told, Some(("saved", false)), start), Some(after(4)));
        assert_eq!(told_until(&mut told, Some(("saved", false)), after(3)), Some(after(4)), "waiting adds no time");
        assert_eq!(told_until(&mut told, Some(("broken", true)), after(3)), Some(after(11)));
        assert_eq!(told_until(&mut told, None, after(4)), None);
        assert!(told.is_none());
    }

    #[test]
    fn pins_are_named_after_their_folder() {
        let pin = |folder: &str, name: Option<&str>| {
            pin_name(&Pin { folder: folder.into(), name: name.map(Into::into), ..Default::default() })
        };
        assert_eq!(pin("/home/me/app", None), "app");
        assert_eq!(pin("/home/me/app", Some("Shop")), "Shop");
        assert_eq!(pin("/", None), "");
    }

    #[test]
    fn a_tab_without_a_shell() {
        let mut tab = Tab::new(None, None);
        tab.together = true;
        assert!(tab.typing().is_empty() && tab.visible().is_empty());
        assert!(tab.take_pane(7).is_none() && tab.read().is_none());
        assert_eq!(tab.places([0.0, 0.0, 9.0, 9.0]).shells, [0.0, 0.0, 9.0, 9.0]);
        tab.name = Some("build".into());
        assert_eq!(tab.label(TabLabel::Both), "build");
        let mut pinned = Tab::new(None, None);
        pinned.pin = Some("app".into());
        assert_eq!(others(&[Tab::new(None, None), pinned, tab], 2), [0], "a pinned tab stays");
    }
}
