use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, LazyLock, Mutex};

use fontdb::{Database, FaceInfo, Family, Query, Source, Stretch, Style, Weight};
use swash::scale::image::{Content, Image};
use swash::scale::{Render, ScaleContext, Source as Ink, StrikeWith};
use swash::shape::ShapeContext;
use swash::zeno::{Format, Mask, Transform, Vector};
use swash::{CacheKey, FontRef};

use crate::config::Config;
use crate::session::lock;
use crate::ui::icon;

static SYSTEM: LazyLock<Mutex<Database>> = LazyLock::new(|| {
    let mut db = Database::new();
    db.load_system_fonts();
    // On Linux that is ~/.local/share/fonts, which the fontconfig of some systems leaves out.
    if let Some(dir) = dirs::font_dir().filter(|dir| inside(&db, dir).is_empty()) {
        db.load_fonts_dir(dir);
    }
    load_added(&mut db);
    Mutex::new(db)
});

/// Where the fonts are that the user added to ffs.
fn folder() -> Option<PathBuf> {
    Some(Config::path()?.parent()?.join("fonts"))
}

fn is_inside(face: &FaceInfo, dir: &Path) -> bool {
    matches!(&face.source, Source::File(path) if path.starts_with(dir))
}

fn inside(db: &Database, dir: &Path) -> Vec<fontdb::ID> {
    db.faces().filter(|f| is_inside(f, dir)).map(|f| f.id).collect()
}

fn load_added(db: &mut Database) {
    let Some(dir) = folder() else { return };
    for id in inside(db, &dir) {
        db.remove_face(id);
    }
    db.load_fonts_dir(dir);
}

/// Finds fonts that were added since the start.
pub fn reload_added() {
    load_added(&mut lock(&SYSTEM));
}

pub const FILES: &[&str] = &["ttf", "otf", "ttc", "otc"];

fn extension(path: &Path) -> Option<String> {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).filter(|e| FILES.contains(&e.as_str()))
}

pub fn is_file(path: &Path) -> bool {
    extension(path).is_some()
}

/// Copies font files into the folder of ffs, all or none if one is not a font. Returns the family of the first.
pub fn add(files: &[PathBuf]) -> Result<String, String> {
    add_to(&folder().ok_or("There is no folder for settings.")?, files)
}

fn add_to(dir: &Path, files: &[PathBuf]) -> Result<String, String> {
    let mut fonts = Vec::new();
    for path in files {
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut db = Database::new();
        db.load_font_data(data.clone());
        let family = db.faces().next().and_then(|f| f.families.first()).map(|f| f.0.clone());
        match (family, extension(path), path.file_stem()) {
            (Some(family), Some(kind), Some(stem)) if FontRef::from_index(&data, 0).is_some() => {
                fonts.push((family, format!("{}.{kind}", stem.to_string_lossy()), data));
            }
            _ => return Err(format!("{} is not a font that ffs can read (.ttf, .otf, .ttc).", path.display())),
        }
    }
    let family = fonts.first().ok_or("No font was chosen.")?.0.clone();
    std::fs::create_dir_all(dir).map_err(|e| format!("Could not add the font: {e}"))?;
    for (_, name, data) in fonts {
        // shortcut: replaces an added font with the same file name, name them by family if that ever happens.
        std::fs::write(dir.join(name), data).map_err(|e| format!("Could not add the font: {e}"))?;
    }
    Ok(family)
}

pub fn warm_up() {
    std::thread::spawn(|| LazyLock::force(&SYSTEM));
}

/// The mouth of the logo, in a square of 64.
const SMILE: &str = "M12 36H20A12 9 0 0 0 44 36H52A20 17 0 0 1 12 36Z";
/// What is between a quarter of a circle and the corner around it, see `icon::CORNERS`.
const CORNERS: [&str; 4] = [
    "M0 0H64A64 64 0 0 0 0 64Z",
    "M64 0H0A64 64 0 0 1 64 64Z",
    "M0 64H64A64 64 0 0 1 0 0Z",
    "M64 64H0A64 64 0 0 0 64 0Z",
];

const EMOJI: &[&str] = &["Segoe UI Emoji", "Apple Color Emoji", "Noto Color Emoji"];
const TEXT: &[&str] = &[
    "Cascadia Mono",
    "Consolas",
    "Menlo",
    "DejaVu Sans Mono",
    "Segoe UI Symbol",
    "Apple Symbols",
    "Microsoft YaHei",
    "Yu Gothic",
    "Malgun Gothic",
    "PingFang SC",
    "Hiragino Sans",
    "Apple SD Gothic Neo",
    "Noto Sans CJK SC",
    "Segoe UI",
];

/// Once in the program, because phones get them too.
pub static MONO: &[u8] = include_bytes!("../assets/fonts/SplineSansMono-Regular.ttf");
pub static MONO_BOLD: &[u8] = include_bytes!("../assets/fonts/SplineSansMono-SemiBold.ttf");
pub static MEDIUM: &[u8] = include_bytes!("../assets/fonts/InstrumentSans-Medium.ttf");
pub static SEMI_BOLD: &[u8] = include_bytes!("../assets/fonts/InstrumentSans-SemiBold.ttf");
pub static SYMBOLS: &[u8] = include_bytes!("../assets/fonts/SymbolsNerdFontMono-Regular.ttf");

/// A file that build.rs has packed.
pub fn unpack(packed: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::ZlibDecoder::new(packed), &mut data).expect("packed by build.rs");
    data
}

macro_rules! more {
    ($($name:literal),*) => { [$(include_bytes!(concat!(env!("OUT_DIR"), "/packed/fonts/more/", $name, ".ttf"))),*] };
}

/// Comes with ffs, next to Spline Sans Mono: regular, bold, italic, both. Packed.
#[rustfmt::skip]
static MORE: [(&str, [&[u8]; 4]); 8] = [
    ("JetBrains Mono", more!("JetBrainsMono-Regular", "JetBrainsMono-Bold", "JetBrainsMono-Italic", "JetBrainsMono-BoldItalic")),
    ("IBM Plex Mono", more!("IBMPlexMono-Regular", "IBMPlexMono-Bold", "IBMPlexMono-Italic", "IBMPlexMono-BoldItalic")),
    ("Source Code Pro", more!("SourceCodePro-Regular", "SourceCodePro-Bold", "SourceCodePro-Italic", "SourceCodePro-BoldItalic")),
    ("Fira Mono", more!("FiraMono-Regular", "FiraMono-Bold", "FiraMono-Regular", "FiraMono-Bold")),
    ("DM Mono", more!("DMMono-Regular", "DMMono-Medium", "DMMono-Italic", "DMMono-MediumItalic")),
    ("Space Mono", more!("SpaceMono-Regular", "SpaceMono-Bold", "SpaceMono-Italic", "SpaceMono-BoldItalic")),
    ("Courier Prime", more!("CourierPrime-Regular", "CourierPrime-Bold", "CourierPrime-Italic", "CourierPrime-BoldItalic")),
    ("VT323", more!("VT323-Regular", "VT323-Regular", "VT323-Regular", "VT323-Regular")),
];

#[derive(Clone)]
struct Face {
    data: Arc<[u8]>,
    offset: u32,
    key: CacheKey,
}

impl Face {
    fn new(data: &[u8], index: usize) -> Option<Self> {
        let font = FontRef::from_index(data, index)?;
        Some(Self { offset: font.offset, key: font.key, data: data.into() })
    }

    fn installed(db: &Database, id: fontdb::ID) -> Option<Self> {
        db.with_face_data(id, |data, index| Self::new(data, index as usize))?
    }

    fn font(&self) -> FontRef<'_> {
        FontRef { data: &self.data, offset: self.offset, key: self.key }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Variant {
    pub bold: bool,
    pub italic: bool,
}

impl Variant {
    fn index(self) -> usize {
        self.bold as usize + 2 * self.italic as usize
    }
}

/// No font has this glyph.
const EMPTY: u16 = u16::MAX;

pub const PLAIN: Variant = Variant { bold: false, italic: false };

/// The fonts that come with ffs. The first one is the usual one.
pub fn ours() -> impl Iterator<Item = &'static str> {
    std::iter::once("default").chain(MORE.iter().map(|m| m.0))
}

pub fn families() -> Vec<String> {
    let (db, added) = (lock(&SYSTEM), folder());
    // Many patched fonts do not say that they are monospaced. Those that were added are listed anyway.
    let wanted = |f: &&FaceInfo| f.monospaced || added.as_ref().is_some_and(|dir| is_inside(f, dir));
    let names = db.faces().filter(wanted).filter_map(|f| f.families.first().map(|f| f.0.clone()));
    let names = names.collect::<std::collections::BTreeSet<_>>();
    names.into_iter().filter(|name| !MORE.iter().any(|m| m.0 == name)).collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    pub w: f32,
    pub h: f32,
    pub baseline: f32,
    pub glyph_h: f32,
    pub stroke: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiFont {
    Medium,
    SemiBold,
    /// The font of the terminal.
    Mono,
    MonoBold,
    Icons,
    /// From `Fonts::sample`.
    Sample(u16),
}

pub struct Fonts {
    faces: [Face; 4],
    ui: [Face; 3],
    samples: Vec<(String, Option<Face>)>,
    symbols: Face,
    fallbacks: HashMap<char, Option<Face>>,
    scaler: ScaleContext,
    shaper: ShapeContext,
    /// Whether signs are joined, and how, for every variant.
    pub ligatures: bool,
    joined: [HashMap<String, Joined>; 4],
}

/// The glyph for every sign that looks different next to the others. Some are empty, their neighbor draws for them.
pub type Joined = Option<Rc<[Option<u16>]>>;

impl Fonts {
    pub fn new(family: &str) -> (Self, Option<String>) {
        let bundled = || {
            [
                MONO,
                MONO_BOLD,
                include_bytes!("../assets/fonts/SplineSansMono-Italic.ttf"),
                include_bytes!("../assets/fonts/SplineSansMono-SemiBoldItalic.ttf"),
            ]
            .map(|data| Face::new(data, 0).expect("bundled font"))
        };
        let installed = |bold, italic| {
            let db = lock(&SYSTEM);
            let id = db.query(&Query {
                families: &[Family::Name(family)],
                weight: if bold { Weight::BOLD } else { Weight::NORMAL },
                stretch: Stretch::Normal,
                style: if italic { Style::Italic } else { Style::Normal },
            })?;
            Face::installed(&db, id)
        };
        let mut notice = None;
        let faces = if family.is_empty() {
            bundled()
        } else if let Some((_, faces)) = MORE.iter().find(|m| m.0 == family) {
            faces.map(|data| Face::new(&unpack(data), 0).expect("bundled font"))
        } else {
            match (installed(false, false), installed(true, false), installed(false, true), installed(true, true)) {
                (Some(a), Some(b), Some(c), Some(d)) => [a, b, c, d],
                _ => {
                    notice = Some(format!("The font \"{family}\" is not installed. Using Spline Sans Mono."));
                    bundled()
                }
            }
        };
        let ui = [MEDIUM, SEMI_BOLD, include_bytes!("../assets/fonts/MaterialSymbols-ffs.ttf")]
            .map(|data| Face::new(data, 0).expect("bundled font"));
        let fonts = Self {
            faces,
            ui,
            samples: Vec::new(),
            symbols: Face::new(SYMBOLS, 0).expect("bundled font"),
            fallbacks: HashMap::new(),
            scaler: ScaleContext::new(),
            shaper: ShapeContext::new(),
            ligatures: true,
            joined: Default::default(),
        };
        (fonts, notice)
    }

    /// `spacing` is added to the width, in pixels.
    pub fn cell(&self, px: f32, line_height: f32, spacing: f32) -> Cell {
        let font = self.faces[0].font();
        let m = font.metrics(&[]).scale(px);
        let widths = font.glyph_metrics(&[]).scale(px);
        let wide = |c: char| widths.advance_width(font.charmap().map(c));
        let w = if (wide('i') - wide('M')).abs() < 0.5 {
            wide('M')
        } else {
            // Not made for terminals. A cell as wide as its widest letter would leave gaps between all others.
            ('a'..='z').chain('0'..='9').map(wide).sum::<f32>() / 36.0 * 1.1
        };
        let natural = m.ascent + m.descent + m.leading;
        let h = (px * line_height).round().max(1.0);
        Cell {
            // Letters stay readable, whatever is taken away.
            w: (w + spacing).max(w * 0.5).round().max(1.0),
            h,
            baseline: ((h - natural) / 2.0 + m.leading / 2.0 + m.ascent).round(),
            glyph_h: (px * 0.95).round(),
            stroke: m.stroke_size.round().max(1.0),
        }
    }

    /// To write the name of a font in that font.
    pub fn sample(&mut self, family: &str) -> UiFont {
        let i = self.samples.iter().position(|s| s.0 == family).unwrap_or_else(|| {
            let face = match MORE.iter().find(|m| m.0 == family) {
                Some((_, faces)) => Face::new(&unpack(faces[0]), 0),
                None if family == "default" => Face::new(MONO, 0),
                None => {
                    let db = lock(&SYSTEM);
                    db.query(&Query { families: &[Family::Name(family)], ..Query::default() })
                        .and_then(|id| Face::installed(&db, id))
                }
            };
            self.samples.push((family.to_owned(), face));
            self.samples.len() - 1
        });
        if self.samples[i].1.is_some() { UiFont::Sample(i as u16) } else { UiFont::Medium }
    }

    fn ui_face(&self, font: UiFont) -> &Face {
        match font {
            UiFont::Medium => &self.ui[0],
            UiFont::SemiBold => &self.ui[1],
            UiFont::Mono => &self.faces[0],
            UiFont::MonoBold => &self.faces[1],
            UiFont::Icons => &self.ui[2],
            UiFont::Sample(i) => self.samples.get(i as usize).and_then(|s| s.1.as_ref()).unwrap_or(&self.ui[0]),
        }
    }

    pub fn ui_advance(&self, c: char, font: UiFont, px: f32) -> Option<f32> {
        let font = self.ui_face(font).font();
        let glyph = font.charmap().map(c);
        (glyph != 0).then(|| font.glyph_metrics(&[]).scale(px).advance_width(glyph))
    }

    /// `shift` moves it to the right by a part of a pixel.
    pub fn ui_raster(&mut self, c: char, font: UiFont, px: f32, shift: f32) -> Option<Image> {
        let corner = icon::CORNERS.iter().position(|corner| *corner == c).map(|i| CORNERS[i]);
        if let Some(path) = corner.or((c == icon::SMILE).then_some(SMILE)) {
            let scale = Transform::scale(px / 64.0, px / 64.0);
            let (data, placement) = Mask::new(path).transform(Some(scale)).format(Format::Alpha).render();
            return Some(Image { content: Content::Mask, data, placement, ..Image::default() });
        }
        let mut face = self.ui_face(font).clone();
        let mut px = px;
        if font == UiFont::Icons {
            if face.font().charmap().map(c) == 0 {
                face = self.symbols.clone();
            }
            // The two fonts leave different space around their icons, so only what is drawn counts.
            let glyph = face.font().charmap().map(c);
            let drawn = self.scaler.builder(face.font()).size(px).build().scale_outline(glyph)?.bounds();
            px *= px / drawn.width().max(drawn.height()).max(1.0);
        }
        let font = face.font();
        let glyph = font.charmap().map(c);
        let mut scaler = self.scaler.builder(font).size(px).build();
        let at = Vector::new(shift, 0.0);
        Render::new(&[Ink::Outline]).format(Format::Alpha).offset(at).render(&mut scaler, glyph)
    }

    /// How the font joins these signs, None if it does not.
    pub fn join(&mut self, text: &str, variant: Variant) -> Joined {
        if !self.ligatures {
            return None;
        }
        let i = variant.index();
        if let Some(joined) = self.joined[i].get(text) {
            return joined.clone();
        }
        let font = self.faces[i].font();
        let mut glyphs: Vec<Option<u16>> = vec![None; text.len()];
        let mut shaper = self.shaper.builder(font).build();
        shaper.add_str(text);
        shaper.shape_with(|cluster| {
            let (from, to) = (cluster.source.start as usize, cluster.source.end as usize);
            for (n, at) in (from..to.min(text.len())).enumerate() {
                let plain = font.charmap().map(text.as_bytes()[at] as char);
                let glyph = cluster.glyphs.get(n).map_or(EMPTY, |g| g.id);
                glyphs[at] = (glyph != plain && plain != 0).then_some(glyph);
            }
        });
        let joined: Joined = glyphs.iter().any(Option::is_some).then(|| glyphs.into());
        if self.joined[i].len() > 5000 {
            self.joined[i].clear();
        }
        self.joined[i].insert(text.to_owned(), joined.clone());
        joined
    }

    pub fn joined_raster(&mut self, glyph: u16, variant: Variant, px: f32, cell: Cell) -> Option<Image> {
        if glyph == EMPTY {
            return None;
        }
        let face = self.faces[variant.index()].clone();
        let font = face.font();
        let widths = font.glyph_metrics(&[]).scale(px);
        let (one, own) = (widths.advance_width(font.charmap().map('M')), widths.advance_width(glyph));
        // One glyph for several signs goes to the middle of their cells.
        let cells = if one > 0.0 { (own / one).round().max(1.0) } else { 1.0 };
        let shift = ((cell.w * cells - own) / 2.0).round();
        let mut scaler = self.scaler.builder(font).size(px).hint(true).build();
        Render::new(&[Ink::Outline]).format(Format::Alpha).offset(Vector::new(shift, 0.0)).render(&mut scaler, glyph)
    }

    pub fn raster(&mut self, c: char, variant: Variant, px: f32, cell: Cell, span: u32) -> Option<Image> {
        let room = cell.w * span as f32;
        if let Some(data) = crate::boxdraw::draw(c, room as u32, cell.h as u32) {
            let mut image = Image { content: Content::Mask, data, ..Image::default() };
            image.placement.top = cell.baseline as i32;
            image.placement.width = room as u32;
            image.placement.height = cell.h as u32;
            return Some(image);
        }

        let main = &self.faces[variant.index()];
        let is_main = span == 1 && main.font().charmap().map(c) != 0;
        let face = if is_main {
            main.clone()
        } else if (span == 1 || is_private(c)) && self.symbols.font().charmap().map(c) != 0 {
            self.symbols.clone()
        } else {
            let main = main.clone();
            self.fallbacks.entry(c).or_insert_with(|| find_installed(c, span)).clone().unwrap_or(main)
        };

        let font = face.font();
        let glyph = font.charmap().map(c);
        let mut px = px;
        let advance = font.glyph_metrics(&[]).scale(px).advance_width(glyph);
        // Letters of the main font stay as tall as the others, and in the middle of a cell with another width.
        let (mut squeeze, mut shift) = (1.0, 0.0);
        // Marks without a width of their own already know their place.
        if is_main && advance > 0.0 {
            let ink = advance * 0.85;
            squeeze = if ink > room { room / ink } else { 1.0 };
            shift = ((room - advance * squeeze) / 2.0).round();
        } else if !is_main && advance > room {
            px *= room / advance;
        } else if advance > 0.0
            && matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
        {
            // Hebrew and Arabic letters have many widths and few fonts for terminals.
            shift = ((room - advance) / 2.0).round();
        }
        let mut scaler = self.scaler.builder(font).size(px).hint(true).build();
        Render::new(&[Ink::ColorOutline(0), Ink::ColorBitmap(StrikeWith::BestFit), Ink::Outline])
            .format(Format::Alpha)
            .transform((squeeze < 1.0).then(|| Transform::scale(squeeze, 1.0)))
            .offset(Vector::new(shift, 0.0))
            .render(&mut scaler, glyph)
    }
}

/// Icons have no code of their own in Unicode. Other fonts on the computer have other pictures there, or none.
fn is_private(c: char) -> bool {
    matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..)
}

fn find_installed(c: char, span: u32) -> Option<Face> {
    let db = lock(&SYSTEM);
    let has = |id| {
        db.with_face_data(id, |data, i| FontRef::from_index(data, i as usize).is_some_and(|f| f.charmap().map(c) != 0))
            .unwrap_or(false)
    };
    let preferred = if span == 2 { [EMOJI, TEXT] } else { [TEXT, EMOJI] };
    let named = preferred
        .into_iter()
        .flatten()
        .filter_map(|name| db.query(&Query { families: &[Family::Name(name)], ..Query::default() }));
    let id = named.chain(db.faces().map(|f| f.id)).find(|&id| has(id))?;
    Face::installed(&db, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_files_come_back_as_they_were() {
        for (name, faces) in &MORE {
            assert!(Fonts::new(name).1.is_none() && faces.iter().all(|data| Face::new(&unpack(data), 0).is_some()));
        }
        let wasm = include_bytes!("../assets/remote/vendor/openjpeg.wasm");
        let packed = include_bytes!(concat!(env!("OUT_DIR"), "/packed/remote/vendor/openjpeg.wasm"));
        assert!(unpack(packed) == wasm && packed.len() < wasm.len());
    }

    #[test]
    fn bundled_fonts_cover_text_and_prompt_icons() {
        let (mut fonts, notice) = Fonts::new("");
        assert!(notice.is_none());
        let cell = fonts.cell(16.0, 1.7, 0.0);
        assert!(cell.w >= 8.0 && cell.h > cell.baseline && cell.baseline > 0.0, "{cell:?}");
        for c in ['g', '\u{e0a0}', '\u{f09b}', '\u{f07b}'] {
            let image = fonts.raster(c, PLAIN, 16.0, cell, 1).unwrap();
            assert!(image.data.iter().any(|&p| p > 128), "{c:?} is blank");
            assert!(image.placement.width as f32 <= cell.w + 2.0, "{c:?} is too wide");
        }
    }

    #[test]
    fn icons_come_from_the_fonts_in_ffs() {
        let (mut fonts, _) = Fonts::new("");
        // Every icon that is written down in the source, so that a new one cannot be forgotten.
        let sources = [
            include_str!("ui.rs"),
            include_str!("settings.rs"),
            include_str!("menu.rs"),
            include_str!("form.rs"),
            include_str!("preview.rs"),
            include_str!("prompt.rs"),
        ];
        let codes = sources.iter().flat_map(|s| s.split("\\u{").skip(1)).filter_map(|s| s.split('}').next());
        let icons: Vec<char> = codes
            .filter_map(|code| char::from_u32(u32::from_str_radix(code, 16).ok()?))
            .filter(|c| is_private(*c) && *c != icon::SMILE && !icon::CORNERS.contains(c))
            .collect();
        assert!(icons.len() > 80, "{}", icons.len());
        for c in icons {
            let bundled = [&fonts.symbols, &fonts.ui[2]].iter().any(|face| face.font().charmap().map(c) != 0);
            assert!(bundled, "{c:?} is in no font of ffs");
            let image = fonts.ui_raster(c, UiFont::Icons, 32.0, 0.0).unwrap();
            assert!(image.data.iter().any(|&p| p > 128), "{c:?} is blank");
            let side = image.placement.width.max(image.placement.height);
            assert!((31..=34).contains(&side), "{c:?} is {side} and not as large as the others");
        }
        assert!(fonts.fallbacks.is_empty(), "looked for {:?} on this computer", fonts.fallbacks.keys());
    }

    #[test]
    fn fonts_that_can_join_signs() {
        let (mut fonts, _) = Fonts::new("JetBrains Mono");
        let cell = fonts.cell(16.0, 1.7, 0.0);
        for text in ["->", "!=", "=>", "<=", "&&", "|>", "::"] {
            let joined = fonts.join(text, PLAIN).unwrap_or_else(|| panic!("{text} is not joined"));
            assert_eq!(joined.len(), text.len());
            let images = joined.iter().flatten().filter_map(|&g| fonts.joined_raster(g, PLAIN, 16.0, cell));
            assert!(images.filter(|i| i.placement.width > 0).count() > 0, "{text} is blank");
        }
        assert!(fonts.join("()", PLAIN).is_none());
        fonts.ligatures = false;
        assert!(fonts.join("->", PLAIN).is_none());
        assert!(Fonts::new("").0.join("->", PLAIN).is_none(), "Spline Sans Mono has none");
    }

    #[test]
    fn letters_can_be_closer_or_further_apart() {
        let (mut fonts, _) = Fonts::new("");
        let (usual, wide) = (fonts.cell(16.0, 1.7, 0.0), fonts.cell(16.0, 1.7, 4.0));
        assert_eq!(wide.w, usual.w + 4.0);
        let left = |fonts: &mut Fonts, cell| fonts.raster('n', PLAIN, 16.0, cell, 1).unwrap().placement.left;
        assert_eq!(left(&mut fonts, wide), left(&mut fonts, usual) + 2);
        let narrow = fonts.cell(16.0, 1.7, -8.0);
        assert!(narrow.w >= 5.0 && narrow.w < usual.w);
        let image = fonts.raster('M', PLAIN, 16.0, narrow, 1).unwrap();
        assert!(image.placement.width as f32 <= narrow.w + 1.0, "{} in {}", image.placement.width, narrow.w);
    }

    #[test]
    fn a_font_with_letters_of_all_widths_has_no_gaps() {
        let (mut fonts, _) = Fonts::new("");
        fonts.faces[0] = fonts.ui[0].clone();
        let cell = fonts.cell(16.0, 1.7, 0.0);
        assert!(cell.w < fonts.ui_advance('M', UiFont::Medium, 16.0).unwrap() * 0.8, "{cell:?}");
        let image = fonts.raster('M', PLAIN, 16.0, cell, 1).unwrap();
        assert!(image.placement.width as f32 <= cell.w + 1.0);
    }

    #[test]
    fn font_files_can_be_added() {
        let dir = std::env::temp_dir().join(format!("ffs-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (upper, broken) = (dir.join("Mono.TTF"), dir.join("broken.ttf"));
        std::fs::copy("assets/fonts/more/VT323-Regular.ttf", &upper).unwrap();
        std::fs::write(&broken, "no font").unwrap();
        let to = dir.join("added");
        assert!(add_to(&to, &[upper.clone(), broken]).unwrap_err().contains("not a font"));
        assert!(!to.exists());
        assert_eq!(add_to(&to, &[upper]).unwrap(), "VT323");
        let mut db = Database::new();
        db.load_fonts_dir(&to);
        assert_eq!(inside(&db, &to).len(), 1);
        assert!(to.join("Mono.ttf").is_file() && is_file(Path::new("a.OTF")) && !is_file(Path::new("Fira Code")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unknown_family_falls_back() {
        for name in ours().skip(1) {
            let (mut fonts, notice) = Fonts::new(name);
            assert!(notice.is_none() && matches!(fonts.sample(name), UiFont::Sample(_)), "{name}");
            assert!(fonts.cell(16.0, 1.7, 0.0).w >= 6.0, "{name}");
        }
        assert!(Fonts::new("No Such Font 123").1.unwrap().contains("not installed"));
    }
}
