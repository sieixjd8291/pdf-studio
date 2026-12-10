//! Pure-Rust Leptos 0.7 Assignment Maker (`src/components/assignment/*` + `src/lib/handwriting/*` port).
//! Links directly to `handwriting_engine` (text prep, grapheme layout, paper renderer, ink texture,
//! photo filter) and `pdf_studio_export` (PDF-1.4, ECMA-376 DOCX, PKZIP, PNG/JPEG) in browser WASM.

use crate::components::modal::{ConfirmDialog, Modal};
use crate::components::toast::{use_toast, ToastKind};
use crate::icons::{Icon, IconKind};
use crate::pdf_interop::revoke_blob_url_delayed;
use crate::storage::{next_uid, now_ms, storage_get, storage_set};
use crate::tools::sample_font::{register_font_bytes_in_browser, SampleFontDialog};
use handwriting_engine::{filters as hw_filters, layout as hw_layout, paper as hw_paper, text as hw_text};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::ImageEncoder;
use leptos::prelude::*;
use pdf_studio_export::docx_writer::{build_docx_bytes, DocxBlock};
use pdf_studio_export::pdf_writer::{IncrementalPdfWriter, PdfImagePage};
use pdf_studio_export::zip_writer::StoredZipWriter;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{Clamped, JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

const DRAFT_STORAGE_KEY: &str = "assignment-maker-draft-v1";
const CUSTOM_FONTS_STORAGE_KEY: &str = "assignment-custom-fonts-v1";
const HISTORY_LIMIT: usize = 120;
const COALESCE_MS: u64 = 600;
const FONT_CSS_HREF: &str = "/fonts/handwriting/fonts.css";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredCustomFont {
    name: String,
    bytes_b64: String,
}

fn load_stored_custom_fonts() -> Vec<StoredCustomFont> {
    storage_get(CUSTOM_FONTS_STORAGE_KEY)
        .and_then(|raw| serde_json::from_str::<Vec<StoredCustomFont>>(&raw).ok())
        .unwrap_or_default()
}

fn save_stored_custom_font(name: &str, bytes: &[u8]) {
    let mut list = load_stored_custom_fonts();
    let clean = name.trim().trim_start_matches("Custom ").to_string();
    let label = if clean.is_empty() { "Handwriting".to_string() } else { clean };
    list.retain(|f| f.name != label);
    let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
    list.insert(0, StoredCustomFont { name: label, bytes_b64: b64 });
    if list.len() > 8 {
        list.truncate(8);
    }
    if let Ok(json) = serde_json::to_string(&list) {
        let _ = storage_set(CUSTOM_FONTS_STORAGE_KEY, &json);
    }
}

pub const SAMPLE_TEXT: &str = "# Newton's Laws of Motion\n\n\
Newton's first law states that an object at rest stays at rest, and an object in motion stays in motion with the same speed and direction, unless acted upon by an unbalanced force. This tendency is called inertia.\n\n\
The second law relates force, mass and acceleration: F = ma. If a net force of 10 N acts on a 2 kg body, the acceleration is a = \\frac{F}{m} = 5 m/s^2.\n\n\
The third law says that for every action there is an equal and opposite reaction. When you push against a wall, the wall pushes back on you with the same force.\n\n\
Kinetic energy is given by KE = \\frac{1}{2}mv^2, and the speed of a freely falling body after time t is v = \\sqrt{2gh}.";

// ============================================================================
// Catalog Types & Presets (1:1 with `src/lib/handwriting/catalog.ts`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontCategory {
    Cursive,
    Print,
    World,
}

impl FontCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cursive => "cursive",
            Self::Print => "print",
            Self::World => "world",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HandwritingFont {
    pub family: String,
    pub label: String,
    pub category: FontCategory,
    pub size_adjust: f64,
    pub scripts: Option<&'static str>,
    pub custom: bool,
}

pub fn builtin_fonts() -> Vec<HandwritingFont> {
    let f = |family: &str, label: &str, category: FontCategory, size_adjust: f64, scripts: Option<&'static str>| {
        HandwritingFont {
            family: family.to_string(),
            label: label.to_string(),
            category,
            size_adjust,
            scripts,
            custom: false,
        }
    };
    use FontCategory::{Cursive, Print, World};
    vec![
        f("Homemade Apple", "Real Cursive", Cursive, 0.78, None),
        f("Cedarville Cursive", "Cedarville Cursive", Cursive, 1.0, None),
        f("La Belle Aurore", "Belle Aurore", Cursive, 1.0, None),
        f("Dancing Script", "Dancing Script", Cursive, 1.0, None),
        f("Nothing You Could Do", "Quick Cursive", Cursive, 0.95, None),
        f("Dawning of a New Day", "Dawning Script", Cursive, 1.05, None),
        f("Waiting for the Sunrise", "Sunrise Hand", Cursive, 1.05, None),
        f("Zeyada", "Zeyada Slant", Cursive, 1.2, None),
        f("Sacramento", "Sacramento Signature", Cursive, 1.25, None),
        f("Satisfy", "Satisfy Brush", Cursive, 1.0, None),
        f("Mrs Saint Delafield", "Formal Calligraphy", Cursive, 1.35, None),
        f("Kristi", "Kristi Flourish", Cursive, 1.35, None),
        f("Great Vibes", "Great Vibes Elegant", Cursive, 1.2, Some("Latin · Cyrillic · Vietnamese")),
        f("Alex Brush", "Alex Brush", Cursive, 1.2, None),
        f("Parisienne", "Parisienne Neat", Cursive, 1.15, None),
        f("Allura", "Allura Flowing", Cursive, 1.25, None),
        f("Square Peg", "Fast Scribble", Cursive, 1.35, None),
        f("Caveat", "Caveat Notes", Print, 1.15, Some("Latin · Cyrillic")),
        f("Indie Flower", "Indie Flower", Print, 1.0, None),
        f("Shadows Into Light", "Student Print", Print, 1.05, None),
        f("Patrick Hand", "Neat Print", Print, 1.05, None),
        f("Reenie Beanie", "Rushed Notes", Print, 1.3, None),
        f("Architects Daughter", "Architect Caps", Print, 0.9, None),
        f("Gloria Hallelujah", "Gloria Round", Print, 0.85, None),
        f("Just Another Hand", "Tall Narrow", Print, 1.35, None),
        f("Over the Rainbow", "Loopy Print", Print, 1.0, None),
        f("Schoolbell", "Schoolbell", Print, 0.95, None),
        f("Coming Soon", "Casual Print", Print, 0.9, None),
        f("Annie Use Your Telescope", "Annie Hand", Print, 1.05, None),
        f("Handlee", "Handlee", Print, 0.95, None),
        f("Sue Ellen Francisco", "Skinny Scrawl", Print, 1.3, None),
        f("Loved by the King", "Loose Print", Print, 1.15, None),
        f("Delius", "Rounded Print", Print, 0.9, None),
        f("Playpen Sans", "Playpen Natural Print", Print, 0.9, Some("Latin · Vietnamese")),
        f("Edu AU VIC WA NT Hand", "School Print (VIC/WA/NT)", Print, 0.95, None),
        f("Edu NSW ACT Foundation", "School Print (NSW)", Print, 0.95, None),
        f("Edu QLD Beginner", "School Print (QLD)", Print, 0.95, None),
        f("Edu SA Beginner", "School Print (SA)", Print, 0.95, None),
        f("Edu TAS Beginner", "School Print (TAS)", Print, 0.95, None),
        f("Mali", "Mali Rounded", Print, 0.9, None),
        f("Itim", "Itim Clean", Print, 0.95, None),
        f("Short Stack", "Short Stack", Print, 0.85, None),
        f("Pangolin", "Pangolin Casual", Print, 0.95, Some("Latin · Cyrillic")),
        f("Sriracha", "Relaxed Pen", Print, 0.95, None),
        f("Shadows Into Light Two", "Student Print Wide", Print, 1.05, None),
        f("The Girl Next Door", "Thin Pencil", Print, 1.0, None),
        f("Just Me Again Down Here", "Hurried Tall", Print, 1.3, None),
        f("Swanky and Moo Moo", "Bubbly Uneven", Print, 1.05, None),
        f("Crafty Girls", "Crafty Round", Print, 0.85, None),
        f("Grape Nuts", "Light Pencil", Print, 1.0, None),
        f("Fuzzy Bubbles", "Soft Bubbles", Print, 0.9, None),
        f("Comic Neue", "Comic Neue Clean", Print, 0.95, None),
        f("Comic Relief", "Comic Relief", Print, 0.9, Some("Latin · Cyrillic")),
        f("Klee One", "Klee Pencil", Print, 0.95, Some("Latin · Cyrillic")),
        f("Andika", "Andika Learner", Print, 0.9, Some("Latin · Cyrillic · Vietnamese")),
        f("Amatic SC", "Amatic Tall Caps", Print, 1.35, Some("Latin · Cyrillic")),
        f("Neythal", "Neythal Playful", Print, 1.0, None),
        f("Gochi Hand", "Gochi Rounded", Print, 1.0, None),
        f("Mynerve", "Mynerve Casual", Print, 1.0, Some("Latin · Vietnamese")),
        f("Sofadi One", "Sofadi Bold Pen", Print, 0.9, None),
        f("Rock Salt", "Messy Marker", Print, 0.75, None),
        f("Kalam", "Kalam (Hindi/Marathi)", World, 0.95, Some("Devanagari · Latin")),
        f("Amita", "Amita (Devanagari)", World, 0.95, Some("Devanagari · Latin")),
        f("Yatra One", "Yatra (Devanagari brush)", World, 1.0, Some("Devanagari · Latin")),
        f("Bad Script", "Bad Script (Cyrillic cursive)", World, 1.05, Some("Cyrillic · Latin")),
        f("Marck Script", "Marck (Cyrillic cursive)", World, 1.05, Some("Cyrillic · Latin")),
        f("Neucha", "Neucha (Russian print)", World, 1.05, Some("Cyrillic · Latin")),
        f("Nanum Pen Script", "Nanum Pen", World, 1.35, Some("Latin")),
    ]
}

pub fn find_font(family: &str, custom: &[HandwritingFont]) -> HandwritingFont {
    if let Some(c) = custom.iter().find(|f| f.family == family) {
        return c.clone();
    }
    let builtins = builtin_fonts();
    builtins
        .iter()
        .find(|f| f.family == family)
        .cloned()
        .unwrap_or_else(|| builtins[0].clone())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PenType {
    Ballpoint,
    Gel,
    Fountain,
    Pencil,
}

#[derive(Debug, Clone, Copy)]
pub struct PenSpec {
    pub id: PenType,
    pub label: &'static str,
    pub tag: &'static str,
    pub description: &'static str,
    pub engine_id: u32,
    pub stroke_width: f64,
    pub bleed: f64,
    pub icon: IconKind,
}

pub const PENS: [PenSpec; 4] = [
    PenSpec {
        id: PenType::Ballpoint,
        label: "Ball Point",
        tag: "Oil-based",
        description: "Crisp oil-paste ink with natural roller pressure variation and zero fiber bleed.",
        engine_id: 0,
        stroke_width: 0.01,
        bleed: 0.0,
        icon: IconKind::PenLine,
    },
    PenSpec {
        id: PenType::Gel,
        label: "Gel Pen",
        tag: "Water-based",
        description: "Smooth, saturated gel ink with fuller strokes and a soft sheen.",
        engine_id: 1,
        stroke_width: 0.022,
        bleed: 0.012,
        icon: IconKind::PenTool,
    },
    PenSpec {
        id: PenType::Fountain,
        label: "Ink Pen",
        tag: "Fountain",
        description: "Liquid fountain ink that pools at stroke ends with a gentle fiber bleed.",
        engine_id: 2,
        stroke_width: 0.016,
        bleed: 0.03,
        icon: IconKind::Feather,
    },
    PenSpec {
        id: PenType::Pencil,
        label: "Pencil",
        tag: "Graphite",
        description: "Soft graphite with paper-tooth grain and uneven pressure.",
        engine_id: 3,
        stroke_width: 0.004,
        bleed: 0.0,
        icon: IconKind::Pencil,
    },
];

pub fn pen_spec(pen: PenType) -> PenSpec {
    PENS.iter().copied().find(|p| p.id == pen).unwrap_or(PENS[0])
}

#[derive(Debug, Clone, Copy)]
pub struct InkPreset {
    pub id: &'static str,
    pub pen: PenType,
    pub name: &'static str,
    pub description: &'static str,
    pub color: &'static str,
}

pub const INK_PRESETS: [InkPreset; 18] = [
    InkPreset { id: "bp-blue", pen: PenType::Ballpoint, name: "Classic Ballpoint Blue", description: "Everyday blue with crisp oil-paste texture", color: "#1f3ea6" },
    InkPreset { id: "bp-navy", pen: PenType::Ballpoint, name: "Formal Exam Navy", description: "Dense dark navy used in formal exams", color: "#1b2a5e" },
    InkPreset { id: "bp-black", pen: PenType::Ballpoint, name: "Carbon Ballpoint Black", description: "Neutral charcoal-black ballpoint", color: "#24262c" },
    InkPreset { id: "bp-red", pen: PenType::Ballpoint, name: "Correction Red", description: "Teacher grading and margin annotation red", color: "#b3252c" },
    InkPreset { id: "bp-green", pen: PenType::Ballpoint, name: "Notebook Green", description: "Dark green for subheadings and bullets", color: "#1f6a3b" },
    InkPreset { id: "gel-royal", pen: PenType::Gel, name: "Royal Blue Gel", description: "Bright, saturated royal blue", color: "#1c3fd4" },
    InkPreset { id: "gel-deep", pen: PenType::Gel, name: "Classic Deep Blue", description: "Deep blue gel for clean assignments", color: "#182f94" },
    InkPreset { id: "gel-black", pen: PenType::Gel, name: "Midnight Black Gel", description: "Rich jet black with full coverage", color: "#111215" },
    InkPreset { id: "gel-purple", pen: PenType::Gel, name: "Violet Gel", description: "Playful purple for journals and notes", color: "#5a2a9b" },
    InkPreset { id: "gel-red", pen: PenType::Gel, name: "Scarlet Gel", description: "Vivid red for highlights and headings", color: "#c51f2b" },
    InkPreset { id: "gel-teal", pen: PenType::Gel, name: "Teal Gel", description: "Cool teal for diagrams and labels", color: "#0e6a74" },
    InkPreset { id: "fp-blueblack", pen: PenType::Fountain, name: "Blue-Black Ink", description: "Traditional iron-gall style blue-black", color: "#1c2a6a" },
    InkPreset { id: "fp-royal", pen: PenType::Fountain, name: "Washable Royal Blue", description: "Classic school fountain pen blue", color: "#2a4fc2" },
    InkPreset { id: "fp-black", pen: PenType::Fountain, name: "Jet Black Ink", description: "Deep black with soft edges", color: "#131313" },
    InkPreset { id: "fp-sepia", pen: PenType::Fountain, name: "Sepia Brown", description: "Warm vintage brown for letters", color: "#5c3b1e" },
    InkPreset { id: "fp-oxblood", pen: PenType::Fountain, name: "Oxblood", description: "Dark burgundy for signatures", color: "#6d1f27" },
    InkPreset { id: "pc-2b", pen: PenType::Pencil, name: "Soft 2B Graphite", description: "Dark, smudgy sketching graphite", color: "#3f4045" },
    InkPreset { id: "pc-hb", pen: PenType::Pencil, name: "HB Graphite", description: "Light, everyday school pencil", color: "#62636a" },
];

#[derive(Debug, Clone, Copy)]
pub struct PaperTemplate {
    pub id: u32,
    pub name: &'static str,
    pub description: &'static str,
    pub recommended: bool,
}

pub const PAPER_TEMPLATES: [PaperTemplate; 10] = [
    PaperTemplate { id: 0, name: "Classic White", description: "Plain bright sheet", recommended: true },
    PaperTemplate { id: 1, name: "Ruled Notebook", description: "Blue rules, red margin", recommended: false },
    PaperTemplate { id: 2, name: "Spiral Notebook", description: "Ruled with spiral binding", recommended: false },
    PaperTemplate { id: 8, name: "Exam Sheet", description: "Double margin and header", recommended: false },
    PaperTemplate { id: 9, name: "Cream Ruled", description: "Warm ruled, no margin", recommended: false },
    PaperTemplate { id: 5, name: "Legal Pad", description: "Yellow with double margin", recommended: false },
    PaperTemplate { id: 3, name: "Graph Paper", description: "Square grid for maths", recommended: false },
    PaperTemplate { id: 4, name: "Dotted Journal", description: "Dot grid bullet journal", recommended: false },
    PaperTemplate { id: 6, name: "Vintage Parchment", description: "Aged paper, darkened edges", recommended: false },
    PaperTemplate { id: 7, name: "Kraft Paper", description: "Recycled brown fiber", recommended: false },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PageSizeId {
    A4,
    Letter,
    B5,
}

impl PageSizeId {
    pub fn dimensions(self) -> (u32, u32, &'static str, f64, f64) {
        match self {
            Self::A4 => (1240, 1754, "A4", 595.28, 841.89),
            Self::Letter => (1275, 1650, "US Letter", 612.0, 792.0),
            Self::B5 => (1040, 1476, "Notebook (B5)", 498.9, 708.66),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CrossStyle {
    Single,
    Double,
    Wavy,
    Scribble,
    Mixed,
}

impl CrossStyle {
    pub fn engine_id(self) -> i32 {
        match self {
            Self::Single => 0,
            Self::Double => 1,
            Self::Wavy => 2,
            Self::Scribble => 3,
            Self::Mixed => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MistakeKinds {
    pub cross_out: bool,
    pub caret: bool,
    pub overwrite: bool,
}

impl MistakeKinds {
    pub fn mask(self) -> u32 {
        (if self.cross_out { 1 } else { 0 })
            | (if self.caret { 2 } else { 0 })
            | (if self.overwrite { 4 } else { 0 })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextAlign {
    Left,
    Center,
    Right,
    Justify,
}

impl TextAlign {
    pub fn engine_id(self) -> i32 {
        match self {
            Self::Left => 0,
            Self::Center => 1,
            Self::Right => 2,
            Self::Justify => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageNumberPosition {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PageNumberFormat {
    Page,
    Number,
    Slash,
    Dash,
    Pg,
    Circled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VariationStrength {
    Off,
    Subtle,
    Natural,
    Strong,
}

impl VariationStrength {
    pub fn factor(self) -> f64 {
        match self {
            Self::Off => 0.0,
            Self::Subtle => 0.5,
            Self::Natural => 1.0,
            Self::Strong => 1.7,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveGuide {
    MarginLeft,
    MarginRight,
    MarginTop,
    MarginBottom,
    LineHeight,
    ParagraphIndent,
    PageNumber,
    PhotoStrength,
    Adjust,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ImageAdjust {
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub sharpness: i32,
}

impl Default for ImageAdjust {
    fn default() -> Self {
        Self {
            brightness: 0,
            contrast: 0,
            saturation: 0,
            sharpness: 0,
        }
    }
}

impl ImageAdjust {
    pub fn is_neutral(self) -> bool {
        self.brightness == 0 && self.contrast == 0 && self.saturation == 0 && self.sharpness == 0
    }

    pub fn combine(self, extra: Option<ImageAdjust>) -> ImageAdjust {
        let Some(e) = extra else { return self };
        ImageAdjust {
            brightness: (self.brightness + e.brightness).clamp(-100, 100),
            contrast: (self.contrast + e.contrast).clamp(-100, 100),
            saturation: (self.saturation + e.saturation).clamp(-100, 100),
            sharpness: (self.sharpness + e.sharpness).clamp(-100, 100),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageLayout {
    pub margin_left: f64,
    pub margin_right: f64,
    pub margin_top: f64,
    pub margin_bottom: f64,
    pub line_height: f64,
    #[serde(default)]
    pub angle: f64,
    #[serde(default)]
    pub snap_to_lines: Option<bool>,
    #[serde(default)]
    pub ruling_start: Option<f64>,
}

impl Default for PageLayout {
    fn default() -> Self {
        Self {
            margin_left: 150.0,
            margin_right: 70.0,
            margin_top: 176.0,
            margin_bottom: 90.0,
            line_height: 52.0,
            angle: 0.0,
            snap_to_lines: None,
            ruling_start: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PaperChoice {
    Template { template: u32 },
    Stock { id: String },
    Photo { photo_id: Option<String> },
}

#[derive(Debug, Clone, Copy)]
pub struct StockPaper {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub src: &'static str,
    pub thumb: &'static str,
    pub layout: PageLayout,
    pub font_size: f64,
}

pub const STOCK_PAPERS: [StockPaper; 2] = [
    StockPaper {
        id: "spiral-notebook",
        name: "Spiral Notebook Photo",
        description: "Real ruled page, red margin",
        src: "/papers/spiral-notebook.jpg",
        thumb: "/papers/spiral-notebook-thumb.jpg",
        layout: PageLayout {
            margin_left: 196.0,
            margin_right: 46.0,
            margin_top: 227.0,
            margin_bottom: 107.0,
            line_height: 48.78,
            angle: 0.0,
            snap_to_lines: None,
            ruling_start: None,
        },
        font_size: 34.0,
    },
    StockPaper {
        id: "plain-sheet",
        name: "Plain Sheet Photo",
        description: "Real unruled white A4",
        src: "/papers/plain-sheet.jpg",
        thumb: "/papers/plain-sheet-thumb.jpg",
        layout: PageLayout {
            margin_left: 120.0,
            margin_right: 96.0,
            margin_top: 160.0,
            margin_bottom: 110.0,
            line_height: 52.0,
            angle: 0.0,
            snap_to_lines: None,
            ruling_start: None,
        },
        font_size: 38.0,
    },
];

pub fn find_stock_paper(id: &str) -> Option<StockPaper> {
    STOCK_PAPERS.iter().copied().find(|p| p.id == id)
}

pub fn stock_layout(paper: StockPaper, page_size: PageSizeId) -> PageLayout {
    let (w_u, h_u, _, _, _) = page_size.dimensions();
    let w = w_u as f64;
    let h = h_u as f64;
    let k = (w / 1240.0).max(h / 1754.0);
    let ox = (w - 1240.0 * k) / 2.0;
    let oy = (h - 1754.0 * k) / 2.0;
    let l = paper.layout;
    PageLayout {
        margin_left: (ox + l.margin_left * k).round(),
        margin_right: (w - (ox + (1240.0 - l.margin_right) * k)).round(),
        margin_top: (oy + l.margin_top * k).round(),
        margin_bottom: (h - (oy + (1754.0 - l.margin_bottom) * k)).round(),
        line_height: ((l.line_height * k) * 100.0).round() / 100.0,
        angle: 0.0,
        snap_to_lines: None,
        ruling_start: None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct PageVariation {
    #[serde(default)]
    pub seed: Option<u32>,
    #[serde(default)]
    pub off: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct TextOffset {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    pub id: String,
    pub page: usize,
    pub src: String,
    pub tint: bool,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub opacity: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignmentSettings {
    pub page_size: PageSizeId,
    pub paper: Option<PaperChoice>,
    pub layout: PageLayout,
    pub paragraph_indent: f64,
    pub font_family: String,
    pub font_family_b: String,
    pub combine_fonts: bool,
    pub font_mix: f64,
    pub font_size: f64,
    pub letter_spacing: f64,
    pub word_spacing: f64,
    pub tilt: f64,
    pub ink_opacity: f64,
    pub align: TextAlign,
    pub char_variance: f64,
    pub size_variance: f64,
    pub baseline_wobble: f64,
    pub line_slope: f64,
    pub ink_variance: f64,
    pub margin_jitter: f64,
    pub pen: PenType,
    pub ink_id: String,
    pub custom_ink: Option<String>,
    pub auto_mistake: bool,
    pub mistake_rate: f64,
    pub mistake_kinds: MistakeKinds,
    pub mistake_seed: u32,
    pub cross_style: CrossStyle,
    pub latex: bool,
    pub markdown: bool,
    pub underline_headings: bool,
    pub heading_scale: f64,
    pub page_numbers: bool,
    pub page_number_position: PageNumberPosition,
    pub page_number_format: PageNumberFormat,
    pub page_number_scale: f64,
    pub page_number_start: u32,
    pub page_number_offset_x: f64,
    pub page_number_offset_y: f64,
    pub show_guides: bool,
    pub snap_to_lines: bool,
    pub photo_filter: bool,
    pub photo_strength: f64,
    pub adjust: ImageAdjust,
    pub variation: VariationStrength,
    pub variation_seed: u32,
    pub seed: u32,
    pub export_scale: u32,
    pub export_quality: f64,
    pub file_name: String,
}

impl Default for AssignmentSettings {
    fn default() -> Self {
        Self {
            page_size: PageSizeId::A4,
            paper: None,
            layout: PageLayout::default(),
            paragraph_indent: 0.0,
            font_family: "Homemade Apple".to_string(),
            font_family_b: "Cedarville Cursive".to_string(),
            combine_fonts: false,
            font_mix: 0.35,
            font_size: 38.0,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            tilt: 0.0,
            ink_opacity: 0.88,
            align: TextAlign::Left,
            char_variance: 0.45,
            size_variance: 0.4,
            baseline_wobble: 1.6,
            line_slope: 0.35,
            ink_variance: 0.35,
            margin_jitter: 8.0,
            pen: PenType::Ballpoint,
            ink_id: "bp-blue".to_string(),
            custom_ink: None,
            auto_mistake: true,
            mistake_rate: 1.0,
            mistake_kinds: MistakeKinds {
                cross_out: false,
                caret: true,
                overwrite: true,
            },
            mistake_seed: 0,
            cross_style: CrossStyle::Mixed,
            latex: true,
            markdown: true,
            underline_headings: true,
            heading_scale: 1.12,
            page_numbers: false,
            page_number_position: PageNumberPosition::TopRight,
            page_number_format: PageNumberFormat::Page,
            page_number_scale: 0.82,
            page_number_start: 1,
            page_number_offset_x: 0.0,
            page_number_offset_y: 0.0,
            show_guides: false,
            snap_to_lines: true,
            photo_filter: false,
            photo_strength: 0.6,
            adjust: ImageAdjust::default(),
            variation: VariationStrength::Natural,
            variation_seed: 0,
            seed: 1337,
            export_scale: 2,
            export_quality: 0.92,
            file_name: "assignment".to_string(),
        }
    }
}

impl AssignmentSettings {
    pub fn ink_color(&self) -> String {
        if let Some(ref c) = self.custom_ink {
            return c.clone();
        }
        INK_PRESETS
            .iter()
            .find(|i| i.id == self.ink_id)
            .map(|i| i.color.to_string())
            .unwrap_or_else(|| "#1f3ea6".to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignmentDoc {
    pub text: String,
    pub settings: AssignmentSettings,
    #[serde(default)]
    pub overrides: BTreeMap<usize, PageLayout>,
    #[serde(default)]
    pub page_papers: BTreeMap<usize, PaperChoice>,
    #[serde(default)]
    pub page_snap_to_lines: BTreeMap<usize, bool>,
    #[serde(default)]
    pub page_adjust: BTreeMap<usize, ImageAdjust>,
    #[serde(default)]
    pub page_variation: BTreeMap<usize, PageVariation>,
    #[serde(skip)]
    pub diagrams: Vec<Diagram>,
    #[serde(default)]
    pub text_offsets: BTreeMap<String, TextOffset>,
}

impl Default for AssignmentDoc {
    fn default() -> Self {
        Self {
            text: SAMPLE_TEXT.to_string(),
            settings: AssignmentSettings::default(),
            overrides: BTreeMap::new(),
            page_papers: BTreeMap::new(),
            page_snap_to_lines: BTreeMap::new(),
            page_adjust: BTreeMap::new(),
            page_variation: BTreeMap::new(),
            diagrams: Vec::new(),
            text_offsets: BTreeMap::new(),
        }
    }
}

fn load_draft_doc() -> AssignmentDoc {
    let Some(win) = web_sys::window() else {
        return AssignmentDoc::default();
    };
    let Ok(Some(storage)) = win.local_storage() else {
        return AssignmentDoc::default();
    };
    let Ok(Some(raw)) = storage.get_item(DRAFT_STORAGE_KEY) else {
        return AssignmentDoc::default();
    };
    match serde_json::from_str::<AssignmentDoc>(&raw) {
        Ok(mut doc) => {
            if matches!(doc.settings.paper, Some(PaperChoice::Photo { .. })) {
                doc.settings.paper = None;
            }
            doc.page_papers
                .retain(|_, p| !matches!(p, PaperChoice::Photo { .. }));
            doc
        }
        Err(_) => AssignmentDoc::default(),
    }
}

fn save_draft_doc(doc: &AssignmentDoc) {
    let Some(win) = web_sys::window() else { return };
    let Ok(Some(storage)) = win.local_storage() else { return };
    if let Ok(json) = serde_json::to_string(doc) {
        let _ = storage.set_item(DRAFT_STORAGE_KEY, &json);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrangeMode {
    Line,
    Word,
    Page,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Pdf,
    Docx,
    Jpg,
    Png,
    Zip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MobileView {
    Edit,
    Preview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontSlot {
    A,
    B,
}

// ============================================================================
// Font Loading, Smart Pre-Formatting, Segmentation & Layout Composition
// ============================================================================

fn ensure_font_stylesheet() {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    if doc.get_element_by_id("handwriting-fonts").is_some() {
        return;
    }
    if let Ok(link) = doc.create_element("link") {
        let _ = link.set_attribute("id", "handwriting-fonts");
        let _ = link.set_attribute("rel", "stylesheet");
        let _ = link.set_attribute("href", FONT_CSS_HREF);
        if let Some(head) = doc.head() {
            let _ = head.append_child(&link);
        }
    }
}

async fn load_browser_font(family: &str, sample: &str) {
    ensure_font_stylesheet();
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let Ok(fonts) = js_sys::Reflect::get(&doc, &JsValue::from_str("fonts")) else {
        return;
    };
    let Ok(load_fn_val) = js_sys::Reflect::get(&fonts, &JsValue::from_str("load")) else {
        return;
    };
    let Ok(load_fn) = load_fn_val.dyn_into::<js_sys::Function>() else {
        return;
    };
    let spec = JsValue::from_str(&format!("100px \"{family}\""));
    if let Ok(p1) = load_fn.call2(&fonts, &spec, &JsValue::from_str(sample)) {
        if let Ok(pr) = p1.dyn_into::<js_sys::Promise>() {
            let _ = JsFuture::from(pr).await;
        }
    }
    if let Ok(p2) = load_fn.call2(&fonts, &spec, &JsValue::from_str("abcABC0123")) {
        if let Ok(pr) = p2.dyn_into::<js_sys::Promise>() {
            let _ = JsFuture::from(pr).await;
        }
    }
}

async fn register_custom_font_file(file: &web_sys::File) -> Result<String, String> {
    let raw_name = file.name();
    let stem = raw_name
        .trim_end_matches(".ttf")
        .trim_end_matches(".TTF")
        .trim_end_matches(".otf")
        .trim_end_matches(".OTF")
        .trim_end_matches(".woff2")
        .trim_end_matches(".woff");
    let clean: String = stem.chars().take(40).collect();
    let label = if clean.is_empty() { "Handwriting" } else { &clean };
    let ab = JsFuture::from(file.array_buffer())
        .await
        .map_err(|_| "Could not read font buffer.".to_string())?;
    let bytes = js_sys::Uint8Array::new(&ab).to_vec();
    let family = register_font_bytes_in_browser(label, &bytes).await?;
    save_stored_custom_font(label, &bytes);
    Ok(family)
}

// ============================================================================
// Rich Clipboard HTML Paste (`pasteHtml.ts` 1:1 Pure-Rust Port via `DomParser`)
// ============================================================================

fn should_convert_html(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    lower.contains("katex")
        || lower.contains("mathjax")
        || lower.contains("mjx")
        || lower.contains("<math")
        || lower.contains("<h1")
        || lower.contains("<h2")
        || lower.contains("<h3")
        || lower.contains("<h4")
        || lower.contains("<h5")
        || lower.contains("<h6")
        || lower.contains("<li")
        || lower.contains("<table")
        || lower.contains("<pre")
        || lower.contains("<blockquote")
        || lower.contains("<strong")
        || lower.contains("<b ")
        || lower.contains("<b>")
        || lower.contains("<em")
        || lower.contains("<u ")
        || lower.contains("<u>")
}

fn is_math_element(el: &web_sys::Element) -> bool {
    let tag = el.tag_name().to_ascii_uppercase();
    if tag == "MJX-CONTAINER" || tag == "MATH" {
        return true;
    }
    let cls = el.class_name();
    cls.split_whitespace().any(|t| {
        matches!(
            t,
            "katex"
                | "katex-display"
                | "MathJax"
                | "MathJax_Display"
                | "MathJax_Preview"
                | "math-inline"
                | "math-display"
        )
    })
}

fn is_display_math(el: &web_sys::Element) -> bool {
    let cls = el.class_name();
    if cls.contains("katex-display") || cls.contains("MathJax_Display") || cls.contains("math-display") {
        return true;
    }
    if matches!(el.get_attribute("display").as_deref(), Some("block") | Some("true")) {
        return true;
    }
    el.query_selector("math[display=\"block\"]").ok().flatten().is_some()
}

fn extract_tex_annotation(el: &web_sys::Element) -> Option<String> {
    if let Ok(Some(ann)) = el.query_selector("annotation[encoding=\"application/x-tex\"], annotation[encoding=\"TeX\"]") {
        if let Some(txt) = ann.text_content() {
            let tr = txt.trim();
            if !tr.is_empty() {
                return Some(tr.to_string());
            }
        }
    }
    if let Ok(Some(sc)) = el.query_selector("script[type^=\"math/tex\"]") {
        if let Some(txt) = sc.text_content() {
            let tr = txt.trim();
            if !tr.is_empty() {
                return Some(tr.to_string());
            }
        }
    }
    let alt = el
        .get_attribute("data-tex")
        .or_else(|| el.get_attribute("alttext"))
        .or_else(|| {
            el.query_selector("[alttext]")
                .ok()
                .flatten()
                .and_then(|x| x.get_attribute("alttext"))
        });
    alt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn walk_paste_children(node: &web_sys::Node, latex: bool, list_depth: usize) -> String {
    let mut out = String::new();
    let children = node.child_nodes();
    for i in 0..children.length() {
        if let Some(child) = children.get(i) {
            out.push_str(&walk_paste_node(&child, latex, list_depth));
        }
    }
    out
}

fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

fn walk_paste_node(node: &web_sys::Node, latex: bool, list_depth: usize) -> String {
    let nt = node.node_type();
    if nt == web_sys::Node::TEXT_NODE {
        return collapse_ws(&node.text_content().unwrap_or_default());
    }
    if nt != web_sys::Node::ELEMENT_NODE {
        return String::new();
    }
    let Ok(el) = node.clone().dyn_into::<web_sys::Element>() else {
        return String::new();
    };
    let tag = el.tag_name().to_ascii_uppercase();
    if matches!(
        tag.as_str(),
        "SCRIPT"
            | "STYLE"
            | "BUTTON"
            | "SVG"
            | "NOSCRIPT"
            | "TEMPLATE"
            | "IMG"
            | "VIDEO"
            | "AUDIO"
            | "CANVAS"
            | "IFRAME"
            | "META"
            | "LINK"
            | "TITLE"
            | "HEAD"
    ) {
        return String::new();
    }
    if el.get_attribute("aria-hidden").as_deref() == Some("true") && !is_math_element(&el) {
        return String::new();
    }

    if is_math_element(&el) {
        let disp = is_display_math(&el);
        if latex {
            if let Some(tex) = extract_tex_annotation(&el) {
                return if disp {
                    format!("\n\n\\[{tex}\\]\n\n")
                } else {
                    format!("\\({tex}\\)")
                };
            }
        }
        let target = el
            .query_selector(".katex-mathml math, math")
            .ok()
            .flatten()
            .unwrap_or_else(|| el.clone());
        let plain = collapse_ws(&target.text_content().unwrap_or_default()).trim().to_string();
        return if disp { format!("\n\n{plain}\n\n") } else { plain };
    }

    match tag.as_str() {
        "BR" => "\n".to_string(),
        "HR" => "\n\n---\n\n".to_string(),
        "H1" | "H2" | "H3" | "H4" | "H5" | "H6" => {
            let lvl = tag[1..].parse::<usize>().unwrap_or(1).clamp(1, 6);
            let txt = walk_paste_children(node, latex, list_depth)
                .replace('\n', " ")
                .replace("**", "");
            let trimmed = txt.trim();
            if trimmed.is_empty() {
                String::new()
            } else {
                format!("\n\n{} {trimmed}\n\n", "#".repeat(lvl))
            }
        }
        "STRONG" | "B" => {
            let inner = walk_paste_children(node, latex, list_depth);
            let trimmed = inner.trim();
            if trimmed.is_empty() || trimmed.contains('\n') {
                inner
            } else {
                let lead = if inner.starts_with(char::is_whitespace) { " " } else { "" };
                let trail = if inner.ends_with(char::is_whitespace) { " " } else { "" };
                format!("{lead}**{}**{trail}", trimmed.replace("**", ""))
            }
        }
        "EM" | "I" => {
            let inner = walk_paste_children(node, latex, list_depth);
            let trimmed = inner.trim();
            if trimmed.is_empty() || trimmed.contains('\n') {
                inner
            } else {
                let lead = if inner.starts_with(char::is_whitespace) { " " } else { "" };
                let trail = if inner.ends_with(char::is_whitespace) { " " } else { "" };
                format!("{lead}*{trimmed}*{trail}")
            }
        }
        "SUP" => {
            let inner = walk_paste_children(node, latex, list_depth);
            if latex { format!("^{{{}}}", inner.trim()) } else { inner }
        }
        "SUB" => {
            let inner = walk_paste_children(node, latex, list_depth);
            if latex { format!("_{{{}}}", inner.trim()) } else { inner }
        }
        "CODE" => {
            if el.closest("pre").ok().flatten().is_some() {
                el.text_content().unwrap_or_default()
            } else {
                format!("`{}`", el.text_content().unwrap_or_default().replace('`', "'"))
            }
        }
        "PRE" => {
            let target = el.query_selector("code").ok().flatten().unwrap_or(el);
            let code = target.text_content().unwrap_or_default();
            format!("\n\n```\n{}\n```\n\n", code.trim_end_matches('\n'))
        }
        "BLOCKQUOTE" => {
            let inner = walk_paste_children(node, latex, list_depth);
            let quoted: Vec<String> = inner
                .trim()
                .lines()
                .map(|l| if l.trim().is_empty() { ">".to_string() } else { format!("> {}", l.trim()) })
                .collect();
            format!("\n\n{}\n\n", quoted.join("\n"))
        }
        "UL" | "OL" => {
            let ordered = tag == "OL";
            let mut num = el
                .get_attribute("start")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1);
            let indent = "    ".repeat(list_depth);
            let mut lines = Vec::new();
            let kids = el.children();
            for i in 0..kids.length() {
                let Some(li) = kids.item(i) else { continue };
                if li.tag_name().to_ascii_uppercase() != "LI" {
                    continue;
                }
                let marker = if ordered {
                    let cur = num;
                    num += 1;
                    format!("{cur}. ")
                } else {
                    "- ".to_string()
                };
                let li_node: &web_sys::Node = li.as_ref();
                let body = walk_paste_children(li_node, latex, list_depth + 1);
                let mut parts = body.trim().lines();
                let first = parts.next().unwrap_or("").trim();
                lines.push(format!("{indent}{marker}{first}"));
                for rest_line in parts {
                    if !rest_line.trim().is_empty() {
                        if rest_line.starts_with("    ") {
                            lines.push(rest_line.to_string());
                        } else {
                            lines.push(format!("{indent}    {}", rest_line.trim()));
                        }
                    }
                }
            }
            let joined = lines.join("\n");
            if list_depth == 0 {
                format!("\n\n{joined}\n\n")
            } else {
                format!("\n{joined}\n")
            }
        }
        "TABLE" => {
            let mut rows: Vec<Vec<String>> = Vec::new();
            if let Ok(tr_list) = el.query_selector_all("tr") {
                for i in 0..tr_list.length() {
                    let Some(tr_node) = tr_list.get(i) else { continue };
                    let Ok(tr_el) = tr_node.dyn_into::<web_sys::Element>() else { continue };
                    if tr_el.closest("table").ok().flatten().as_ref() != Some(&el) {
                        continue;
                    }
                    let mut cells = Vec::new();
                    let kids = tr_el.children();
                    for c in 0..kids.length() {
                        let Some(cell) = kids.item(c) else { continue };
                        let ct = cell.tag_name().to_ascii_uppercase();
                        if ct == "TD" || ct == "TH" {
                            let cn: &web_sys::Node = cell.as_ref();
                            let val = walk_paste_children(cn, latex, list_depth)
                                .replace('\n', " ")
                                .replace('|', "\\|")
                                .trim()
                                .to_string();
                            cells.push(val);
                        }
                    }
                    if !cells.is_empty() {
                        rows.push(cells);
                    }
                }
            }
            if rows.is_empty() {
                return String::new();
            }
            let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1);
            let fmt_row = |r: &[String]| -> String {
                let padded: Vec<&str> = (0..cols)
                    .map(|idx| r.get(idx).map(|s| s.as_str()).unwrap_or(""))
                    .collect();
                format!("| {} |", padded.join(" | "))
            };
            let mut out = Vec::with_capacity(rows.len() + 1);
            out.push(fmt_row(&rows[0]));
            out.push(format!("|{}", " --- |".repeat(cols)));
            for r in &rows[1..] {
                out.push(fmt_row(r));
            }
            format!("\n\n{}\n\n", out.join("\n"))
        }
        "P" | "DIV" | "SECTION" | "ARTICLE" | "HEADER" | "FOOTER" | "MAIN" | "ASIDE"
        | "FIGURE" | "FIGCAPTION" | "DETAILS" | "SUMMARY" | "DL" | "DT" | "DD" => {
            let inner = walk_paste_children(node, latex, list_depth);
            let tr = inner.trim();
            if tr.is_empty() { String::new() } else { format!("\n\n{tr}\n\n") }
        }
        _ => walk_paste_children(node, latex, list_depth),
    }
}

fn html_to_assignment_text(html: &str, latex: bool) -> String {
    let Ok(parser) = web_sys::DomParser::new() else {
        return String::new();
    };
    let Ok(parsed_doc) = parser.parse_from_string(html, web_sys::SupportedType::TextHtml) else {
        return String::new();
    };
    let Some(body) = parsed_doc.body() else {
        return String::new();
    };
    let body_node: &web_sys::Node = body.as_ref();
    let raw = walk_paste_children(body_node, latex, 0);
    let mut cleaned_lines: Vec<String> = Vec::new();
    let mut blank_run = 0usize;
    for line in raw.lines() {
        let trimmed_end = line.trim_end();
        let norm = trimmed_end.strip_prefix(' ').unwrap_or(trimmed_end);
        if norm.trim().is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !cleaned_lines.is_empty() {
                cleaned_lines.push(String::new());
            }
        } else {
            blank_run = 0;
            cleaned_lines.push(norm.to_string());
        }
    }
    cleaned_lines.join("\n").trim().to_string()
}

/// Pre-normalizes pasted Markdown / ChatGPT / LaTeX blocks before `hw_text::prepare`.
fn normalize_assignment_text(input: &str, latex: bool, markdown: bool) -> String {
    let mut s = input.replace("\r\n", "\n").replace('\r', "\n");
    if latex {
        s = s.replace("\\newpage", "\x0C").replace("\\pagebreak", "\x0C");
        s = s.replace("\\[", "\n").replace("\\]", "\n");
        s = s.replace("\\(", "").replace("\\)", "");
        s = s.replace("$$", "");
    }
    if markdown {
        let mut lines = Vec::new();
        let mut in_fence = false;
        for line in s.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                in_fence = !in_fence;
                continue;
            }
            if !in_fence {
                if let Some(rest) = trimmed.strip_prefix("- [ ] ") {
                    lines.push(format!("☐ {rest}"));
                    continue;
                }
                if let Some(rest) = trimmed.strip_prefix("- [x] ").or_else(|| trimmed.strip_prefix("- [X] ")) {
                    lines.push(format!("☑ {rest}"));
                    continue;
                }
                if trimmed == "---" || trimmed == "***" {
                    lines.push(String::new());
                    continue;
                }
            }
            lines.push(line.to_string());
        }
        s = lines.join("\n");
    }
    s
}

#[derive(Debug, Clone)]
pub struct Segmented {
    pub units: Vec<String>,
    pub seq: Vec<f32>,
}

fn is_combining_mark(ch: char) -> bool {
    let u = ch as u32;
    (0x0300..=0x036F).contains(&u)
        || (0x0900..=0x0903).contains(&u)
        || (0x093A..=0x094F).contains(&u)
        || (0x0951..=0x0957).contains(&u)
        || (0x0962..=0x0963).contains(&u)
        || u == 0x200D
}

pub fn segment_prepared(prepared: &str) -> Segmented {
    let mut units: Vec<String> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut id_of = |g: String| -> usize {
        if let Some(&id) = index.get(&g) {
            id
        } else {
            let id = units.len();
            index.insert(g.clone(), id);
            units.push(g);
            id
        }
    };
    for ch in "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ".chars() {
        let _ = id_of(ch.to_string());
    }

    let mut seq: Vec<f32> = Vec::with_capacity(prepared.len());
    let mut chars = prepared.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' || ch == '\u{200B}' {
            continue;
        }
        let ctrl = match ch {
            ' ' => Some(hw_layout::T_SPACE),
            '\n' => Some(hw_layout::T_NEWLINE),
            '\x0C' => Some(hw_layout::T_PAGE),
            '\u{0001}' => Some(hw_layout::T_SUP),
            '\u{0002}' => Some(hw_layout::T_SUB),
            '\u{0003}' => Some(hw_layout::T_END),
            '\u{0004}' => Some(hw_layout::T_HEADING),
            _ => None,
        };
        if let Some(tok) = ctrl {
            seq.push(tok as f32);
            continue;
        }
        if ch.is_whitespace() {
            seq.push(hw_layout::T_SPACE as f32);
            continue;
        }
        let mut cluster = String::new();
        cluster.push(ch);
        while let Some(&next_ch) = chars.peek() {
            if is_combining_mark(next_ch) {
                cluster.push(next_ch);
                let _ = chars.next();
            } else {
                break;
            }
        }
        let id = id_of(cluster);
        seq.push(id as f32);
    }
    Segmented { units, seq }
}

fn make_canvas(w: u32, h: u32) -> Option<(web_sys::HtmlCanvasElement, web_sys::CanvasRenderingContext2d)> {
    let doc = web_sys::window()?.document()?;
    let canvas = doc.create_element("canvas").ok()?.dyn_into::<web_sys::HtmlCanvasElement>().ok()?;
    canvas.set_width(w.max(1));
    canvas.set_height(h.max(1));
    let ctx = canvas
        .get_context("2d")
        .ok()??
        .dyn_into::<web_sys::CanvasRenderingContext2d>()
        .ok()?;
    Some((canvas, ctx))
}

fn release_canvas(canvas: &web_sys::HtmlCanvasElement) {
    canvas.set_width(0);
    canvas.set_height(0);
}

fn measure_units(units: &[String], font: &HandwritingFont) -> Vec<f32> {
    let mut out = vec![50.0f32; units.len() + 1];
    let Some((c, ctx)) = make_canvas(32, 32) else {
        out[units.len()] = (28.0 * font.size_adjust) as f32;
        return out;
    };
    ctx.set_font(&format!("{:.2}px \"{}\", cursive", 100.0 * font.size_adjust, font.family));
    for (i, u) in units.iter().enumerate() {
        if let Ok(m) = ctx.measure_text(u) {
            out[i] = m.width() as f32;
        }
    }
    let sp = ctx
        .measure_text(" ")
        .map(|m| m.width())
        .unwrap_or(28.0 * font.size_adjust);
    out[units.len()] = (if sp > 1.0 { sp } else { 28.0 * font.size_adjust }) as f32;
    release_canvas(&c);
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextBlock {
    pub id: String,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageBlocks {
    pub page: Option<TextBlock>,
    pub lines: Vec<TextBlock>,
    pub words: Vec<TextBlock>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StrokeItem {
    pub page: usize,
    pub kind: u32,
    pub points: Vec<f32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MistakeCounts {
    pub cross_out: usize,
    pub caret: usize,
    pub overwrite: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComposedLayout {
    pub pages: usize,
    pub glyphs: Vec<f32>,
    pub glyph_count: usize,
    pub strokes: Vec<StrokeItem>,
    pub glyphs_by_page: Vec<Vec<usize>>,
    pub blocks: Vec<PageBlocks>,
    pub units: Vec<String>,
    pub mistake_counts: MistakeCounts,
}

pub fn block_key(page: usize, line: Option<usize>, word: Option<usize>) -> String {
    match (line, word) {
        (None, _) => format!("p{page}"),
        (Some(l), None) => format!("p{page}.l{l}"),
        (Some(l), Some(w)) => format!("p{page}.l{l}.w{w}"),
    }
}

pub fn layout_for_page(s: &AssignmentSettings, overrides: &BTreeMap<usize, PageLayout>, page: usize) -> PageLayout {
    overrides.get(&page).copied().unwrap_or(s.layout)
}

pub fn paper_for_page(
    s: &AssignmentSettings,
    page_papers: &BTreeMap<usize, PaperChoice>,
    page: usize,
) -> Option<PaperChoice> {
    page_papers.get(&page).cloned().or_else(|| s.paper.clone())
}

pub fn template_line_step(paper: Option<&PaperChoice>, layout: &PageLayout) -> Option<f64> {
    let Some(PaperChoice::Template { template }) = paper else {
        return None;
    };
    if ![1, 2, 3, 4, 5, 8, 9].contains(template) {
        return None;
    }
    Some(layout.line_height / if *template == 3 || *template == 4 { 2.0 } else { 1.0 })
}

pub fn compose_document(doc: &AssignmentDoc, custom_fonts: &[HandwritingFont]) -> ComposedLayout {
    let s = &doc.settings;
    let normalized = normalize_assignment_text(&doc.text, s.latex, s.markdown);
    let prepared = hw_text::prepare(&normalized, s.latex, s.markdown);
    let seg = segment_prepared(&prepared);

    let font_a = find_font(&s.font_family, custom_fonts);
    let font_b = find_font(&s.font_family_b, custom_fonts);
    let use_b = s.combine_fonts && font_b.family != font_a.family;
    let wa = measure_units(&seg.units, &font_a);
    let wb = if use_b { measure_units(&seg.units, &font_b) } else { wa.clone() };
    let n = seg.units.len();

    let (pw, ph, _, _, _) = s.page_size.dimensions();
    let l = s.layout;
    let mask = s.mistake_kinds.mask().max(1);

    let mut input: Vec<f32> = Vec::with_capacity(32 + 1 + n * 3 + 1 + seg.seq.len() + 1 + doc.overrides.len() * 6);
    input.extend_from_slice(&[
        pw as f32,
        ph as f32,
        l.margin_left as f32,
        l.margin_right as f32,
        l.margin_top as f32,
        l.margin_bottom as f32,
        l.line_height as f32,
        s.font_size as f32,
        s.letter_spacing as f32,
        s.word_spacing as f32,
        s.tilt as f32,
        s.char_variance as f32,
        if s.snap_to_lines { 0.0 } else { s.baseline_wobble as f32 },
        if s.auto_mistake { (s.mistake_rate / 100.0) as f32 } else { 0.0 },
        s.cross_style.engine_id() as f32,
        s.align.engine_id() as f32,
        s.seed as f32,
        s.font_mix as f32,
        s.paragraph_indent as f32,
        s.size_variance as f32,
        if s.snap_to_lines { 0.0 } else { s.line_slope as f32 },
        s.ink_opacity as f32,
        s.ink_variance as f32,
        s.margin_jitter as f32,
        if use_b { 1.0 } else { 0.0 },
        wa[n],
        wb[n],
        s.heading_scale as f32,
        if s.underline_headings { 1.0 } else { 0.0 },
        300.0,
        mask as f32,
        s.mistake_seed as f32,
    ]);

    input.push(n as f32);
    for i in 0..n {
        let u = &seg.units[i];
        let ascii = if u.len() == 1 && u.as_bytes()[0] < 128 {
            u.as_bytes()[0] as f32
        } else {
            0.0
        };
        input.push(wa[i]);
        input.push(wb[i]);
        input.push(ascii);
    }
    input.push(seg.seq.len() as f32);
    input.extend_from_slice(&seg.seq);
    input.push(doc.overrides.len() as f32);
    for (&page, ov) in &doc.overrides {
        input.extend_from_slice(&[
            page as f32,
            ov.margin_left as f32,
            ov.margin_right as f32,
            ov.margin_top as f32,
            ov.margin_bottom as f32,
            ov.line_height as f32,
        ]);
    }

    let raw = hw_layout::run(&input);
    let pages = raw.pages.max(1);
    let glyph_count = raw.glyph_count;
    let mut glyphs = raw.glyphs;

    let mut strokes = Vec::with_capacity(raw.stroke_count);
    let mut p = 0usize;
    for _ in 0..raw.stroke_count {
        if p + 3 > raw.strokes.len() {
            break;
        }
        let page = raw.strokes[p] as usize;
        let kind = raw.strokes[p + 1] as u32;
        let count = raw.strokes[p + 2] as usize;
        let end = (p + 3 + count * 2).min(raw.strokes.len());
        strokes.push(StrokeItem {
            page,
            kind,
            points: raw.strokes[p + 3..end].to_vec(),
        });
        p = end;
    }

    // Group into lines & words and apply `doc.text_offsets`
    let stride = hw_layout::GLYPH_STRIDE;
    let fs = s.font_size;
    let space_w = (wa[n] as f64 * fs) / 100.0;
    let word_gap = (fs * 0.07).max(0.5 * (fs * 0.12).max(space_w + s.word_spacing));

    let mut line_of = vec![0usize; glyph_count];
    let mut word_of = vec![0usize; glyph_count];
    let mut line_base: Vec<Vec<f64>> = vec![Vec::new(); pages];
    let mut word_count: Vec<Vec<usize>> = vec![Vec::new(); pages];
    let mut adv_of = vec![0.0f64; glyph_count];

    let mut cur_page: Option<usize> = None;
    let mut cur_line: Option<usize> = None;
    let mut cur_word = 0usize;
    let mut prev_x = 0.0f64;
    let mut prev_end = 0.0f64;
    let mut prev_y = 0.0f64;
    let mut line_h = s.layout.line_height;

    for i in 0..glyph_count {
        let o = i * stride;
        let page = (glyphs[o] as usize).min(pages - 1);
        let unit_idx = glyphs[o + 1] as usize;
        let x = glyphs[o + 2] as f64;
        let y = glyphs[o + 3] as f64;
        let scale = glyphs[o + 5] as f64;
        let is_b = glyphs[o + 6] > 0.5;
        let flags = glyphs[o + 9] as u32;
        let uw = *(if is_b { &wb } else { &wa }).get(unit_idx).unwrap_or(&50.0) as f64;
        let adv = (uw * fs) / 100.0 * scale + s.letter_spacing * if scale < 0.75 { 0.62 } else { 1.0 };
        adv_of[i] = adv.max(fs * scale * 0.15);

        if cur_page != Some(page) {
            cur_page = Some(page);
            cur_line = None;
            line_h = layout_for_page(s, &doc.overrides, page).line_height;
        }
        if (flags & 16) != 0 {
            if let Some(l_idx) = cur_line {
                line_of[i] = l_idx;
                word_of[i] = cur_word;
                continue;
            }
        }
        let new_line = match cur_line {
            None => true,
            Some(_) => x < prev_x - fs * 0.5 || (y - prev_y).abs() > line_h * 0.55,
        };
        if new_line {
            let l_idx = line_base[page].len();
            line_base[page].push(y);
            word_count[page].push(1);
            cur_line = Some(l_idx);
            cur_word = 0;
        } else if x - prev_end > word_gap {
            if let Some(l_idx) = cur_line {
                cur_word = word_count[page][l_idx];
                word_count[page][l_idx] += 1;
            }
        }
        let l_idx = cur_line.unwrap_or(0);
        line_of[i] = l_idx;
        word_of[i] = cur_word;
        prev_x = x;
        prev_end = x + adv;
        prev_y = y;
    }

    let shift_for = |page: usize, l: Option<usize>, w: Option<usize>| -> (f64, f64) {
        let mut dx = 0.0;
        let mut dy = 0.0;
        if let Some(o) = doc.text_offsets.get(&block_key(page, None, None)) {
            dx += o.x;
            dy += o.y;
        }
        if let Some(li) = l {
            if let Some(o) = doc.text_offsets.get(&block_key(page, Some(li), None)) {
                dx += o.x;
                dy += o.y;
            }
            if let Some(wi) = w {
                if let Some(o) = doc.text_offsets.get(&block_key(page, Some(li), Some(wi))) {
                    dx += o.x;
                    dy += o.y;
                }
            }
        }
        (dx, dy)
    };

    // Shift strokes to follow line/page offsets
    for st in &mut strokes {
        let n_pts = st.points.len() / 2;
        if n_pts == 0 || st.page >= pages {
            continue;
        }
        let mut my = 0.0f64;
        for k in 0..n_pts {
            my += st.points[k * 2 + 1] as f64;
        }
        my /= n_pts as f64;
        let best_line = line_base[st.page]
            .iter()
            .enumerate()
            .min_by(|a, b| ((a.1 - my).abs()).partial_cmp(&(b.1 - my).abs()).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(idx, _)| idx);
        let (dx, dy) = shift_for(st.page, best_line, None);
        if dx != 0.0 || dy != 0.0 {
            for k in 0..n_pts {
                st.points[k * 2] += dx as f32;
                st.points[k * 2 + 1] += dy as f32;
            }
        }
    }

    #[derive(Clone, Copy)]
    struct Box2 {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    }
    impl Box2 {
        fn empty() -> Self {
            Self {
                x0: f64::INFINITY,
                y0: f64::INFINITY,
                x1: f64::NEG_INFINITY,
                y1: f64::NEG_INFINITY,
            }
        }
        fn grow(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
            self.x0 = self.x0.min(x0);
            self.y0 = self.y0.min(y0);
            self.x1 = self.x1.max(x1);
            self.y1 = self.y1.max(y1);
        }
        fn valid(self) -> bool {
            self.x0.is_finite() && self.x1 > self.x0
        }
    }

    let mut word_boxes: Vec<Vec<Vec<Box2>>> = line_base
        .iter()
        .enumerate()
        .map(|(pg, lines)| {
            lines
                .iter()
                .enumerate()
                .map(|(l, _)| vec![Box2::empty(); word_count[pg][l]])
                .collect()
        })
        .collect();

    let mut glyphs_by_page: Vec<Vec<usize>> = vec![Vec::new(); pages];
    let mut mistake_counts = MistakeCounts::default();
    let mut prev_mistake = false;

    for i in 0..glyph_count {
        let o = i * stride;
        let page = (glyphs[o] as usize).min(pages - 1);
        let (dx, dy) = shift_for(page, Some(line_of[i]), Some(word_of[i]));
        if dx != 0.0 || dy != 0.0 {
            glyphs[o + 2] += dx as f32;
            glyphs[o + 3] += dy as f32;
        }
        glyphs_by_page[page].push(i);

        let flags = glyphs[o + 9] as u32;
        let is_mistake = (flags & 1) != 0;
        if is_mistake && !prev_mistake {
            mistake_counts.cross_out += 1;
        }
        prev_mistake = is_mistake;
        if (flags & 16) != 0 {
            mistake_counts.caret += 1;
        }
        if (flags & 4) != 0 {
            mistake_counts.overwrite += 1;
        }

        let f_adj = if glyphs[o + 6] > 0.5 && use_b {
            font_b.size_adjust
        } else {
            font_a.size_adjust
        };
        let px = fs * (glyphs[o + 5] as f64) * f_adj;
        let gx = glyphs[o + 2] as f64;
        let gy = glyphs[o + 3] as f64;
        if let Some(wb_slot) = word_boxes
            .get_mut(page)
            .and_then(|ls| ls.get_mut(line_of[i]))
            .and_then(|ws| ws.get_mut(word_of[i]))
        {
            wb_slot.grow(gx, gy - px * 0.78, gx + adv_of[i], gy + px * 0.28);
        }
    }

    let blocks: Vec<PageBlocks> = word_boxes
        .into_iter()
        .enumerate()
        .map(|(page, lines)| {
            let mut page_box = Box2::empty();
            let mut line_blocks = Vec::new();
            let mut word_blocks = Vec::new();
            for (l_idx, words) in lines.into_iter().enumerate() {
                let mut line_box = Box2::empty();
                for (w_idx, b) in words.into_iter().enumerate() {
                    if !b.valid() {
                        continue;
                    }
                    word_blocks.push(TextBlock {
                        id: block_key(page, Some(l_idx), Some(w_idx)),
                        x0: b.x0,
                        y0: b.y0,
                        x1: b.x1,
                        y1: b.y1,
                    });
                    line_box.grow(b.x0, b.y0, b.x1, b.y1);
                }
                if line_box.valid() {
                    line_blocks.push(TextBlock {
                        id: block_key(page, Some(l_idx), None),
                        x0: line_box.x0,
                        y0: line_box.y0,
                        x1: line_box.x1,
                        y1: line_box.y1,
                    });
                    page_box.grow(line_box.x0, line_box.y0, line_box.x1, line_box.y1);
                }
            }
            PageBlocks {
                page: page_box.valid().then(|| TextBlock {
                    id: block_key(page, None, None),
                    x0: page_box.x0,
                    y0: page_box.y0,
                    x1: page_box.x1,
                    y1: page_box.y1,
                }),
                lines: line_blocks,
                words: word_blocks,
            }
        })
        .collect();

    ComposedLayout {
        pages,
        glyphs,
        glyph_count,
        strokes,
        glyphs_by_page,
        blocks,
        units: seg.units,
        mistake_counts,
    }
}

// ============================================================================
// Variation, Image Adjustments, Page Numbers & 2D Canvas + Rust Filter Renderer
// ============================================================================

#[derive(Debug, Clone, Copy)]
pub struct PageLook {
    pub zoom: f64,
    pub dx: f64,
    pub dy: f64,
    pub angle: f64,
    pub brightness: f64,
    pub contrast: f64,
    pub warmth: f64,
    pub grain: f64,
    pub seed: u32,
}

fn mulberry_next(state: &mut u32) -> f64 {
    *state = state.wrapping_add(0x6D2B_79F5);
    let mut t = *state;
    t = (t ^ (t >> 15)).wrapping_mul(t | 1);
    t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
    ((t ^ (t >> 14)) as f64) / 4_294_967_296.0
}

pub fn effective_page_seed(variation_seed: u32, pv: Option<PageVariation>, page: usize) -> u32 {
    if let Some(s) = pv.and_then(|v| v.seed) {
        return s;
    }
    (variation_seed ^ 0x9E37_79B9)
        .wrapping_mul(2_654_435_761)
        .wrapping_add(((page as u32) + 1).wrapping_mul(0x85EB_CA6B))
}

pub fn compute_page_look(
    strength: VariationStrength,
    variation_seed: u32,
    pv: Option<PageVariation>,
    page: usize,
    page_w: f64,
    page_h: f64,
) -> Option<PageLook> {
    let k = strength.factor();
    if k == 0.0 || pv.map(|v| v.off).unwrap_or(false) || (variation_seed == 0 && pv.and_then(|v| v.seed).is_none()) {
        return None;
    }
    let seed = effective_page_seed(variation_seed, pv, page);
    let mut st = seed;
    let mut r = || mulberry_next(&mut st);
    let angle = (if r() < 0.5 { -1.0 } else { 1.0 }) * (0.3 + r() * 0.5) * k;
    let dx = (r() * 2.0 - 1.0) * 0.012 * k;
    let dy = (r() * 2.0 - 1.0) * 0.012 * k;
    let theta = (angle * std::f64::consts::PI / 180.0).abs();
    let ratio = (page_w / page_h).max(page_h / page_w);
    let cover = theta.cos() + theta.sin() * ratio + 2.0 * dx.abs().max(dy.abs());
    let zoom = (1.0 + (0.01 + r() * 0.05) * k).max(cover + 0.002).min(1.14);
    Some(PageLook {
        zoom,
        dx,
        dy,
        angle,
        brightness: (r() * 2.0 - 1.0) * 0.06 * k,
        contrast: (r() * 2.0 - 1.0) * 0.05 * k,
        warmth: (r() * 2.0 - 1.0) * 0.08 * k,
        grain: (2.0 + r() * 3.0) * k,
        seed,
    })
}

pub fn look_transform_css(look: Option<PageLook>) -> String {
    let Some(l) = look else { return String::new() };
    format!(
        "translate({:.2}%, {:.2}%) rotate({:.3}deg) scale({:.4})",
        l.dx * 100.0,
        l.dy * 100.0,
        l.angle,
        l.zoom
    )
}

fn apply_rgba_adjust(rgba: &mut [u8], width: u32, height: u32, adj: ImageAdjust) {
    if adj.is_neutral() {
        return;
    }
    let offset = adj.brightness as f32 * 1.1;
    let factor = if adj.contrast >= 0 {
        1.0 + (adj.contrast as f32 / 100.0) * 1.5
    } else {
        1.0 + (adj.contrast as f32 / 100.0) * 0.9
    };
    let sat = 1.0 + adj.saturation as f32 / 100.0;
    for px in rgba.chunks_exact_mut(4) {
        let mut r = (px[0] as f32 + offset - 128.0) * factor + 128.0;
        let mut g = (px[1] as f32 + offset - 128.0) * factor + 128.0;
        let mut b = (px[2] as f32 + offset - 128.0) * factor + 128.0;
        if (sat - 1.0).abs() > 1e-3 {
            let gray = 0.299 * r + 0.587 * g + 0.114 * b;
            r = gray + (r - gray) * sat;
            g = gray + (g - gray) * sat;
            b = gray + (b - gray) * sat;
        }
        px[0] = r.clamp(0.0, 255.0) as u8;
        px[1] = g.clamp(0.0, 255.0) as u8;
        px[2] = b.clamp(0.0, 255.0) as u8;
    }

    if adj.sharpness != 0 && width > 2 && height > 2 {
        let w = width as usize;
        let h = height as usize;
        let k = if adj.sharpness > 0 {
            (adj.sharpness as f32 / 100.0) * 1.6
        } else {
            adj.sharpness as f32 / 100.0
        };
        let copy = rgba.to_vec();
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let p = (y * w + x) * 4;
                for ch in 0..3 {
                    let mut sum = 0u32;
                    for dy in 0..3 {
                        for dx in 0..3 {
                            sum += copy[((y + dy - 1) * w + (x + dx - 1)) * 4 + ch] as u32;
                        }
                    }
                    let blur = sum as f32 / 9.0;
                    let v = copy[p + ch] as f32;
                    rgba[p + ch] = (v + k * (v - blur)).clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

fn apply_look_tone(rgba: &mut [u8], look: PageLook) {
    let bf = (1.0 + look.brightness) as f32;
    let cf = (1.0 + look.contrast) as f32;
    let wf = (look.warmth * 14.0) as f32;
    let gf = look.grain as f32;
    let mut seed = look.seed;
    for px in rgba.chunks_exact_mut(4) {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (((seed >> 16) & 0xFF) as f32 / 255.0 - 0.5) * gf;
        let r = ((px[0] as f32 * bf - 128.0) * cf + 128.0 + wf + noise).clamp(0.0, 255.0);
        let g = ((px[1] as f32 * bf - 128.0) * cf + 128.0 + wf * 0.25 + noise).clamp(0.0, 255.0);
        let b = ((px[2] as f32 * bf - 128.0) * cf + 128.0 - wf * 0.8 + noise).clamp(0.0, 255.0);
        px[0] = r as u8;
        px[1] = g as u8;
        px[2] = b as u8;
    }
}

pub fn format_page_number(s: &AssignmentSettings, page: usize, total_pages: usize) -> String {
    let start = s.page_number_start.max(1) as usize;
    let num = start + page;
    let total = num.max(start + total_pages.max(1) - 1);
    match s.page_number_format {
        PageNumberFormat::Number | PageNumberFormat::Circled => num.to_string(),
        PageNumberFormat::Slash => format!("{num} / {total}"),
        PageNumberFormat::Dash => format!("- {num} -"),
        PageNumberFormat::Pg => format!("Pg. {num}"),
        PageNumberFormat::Page => format!("Page {num}"),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PageNumberBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub fn compute_page_number_placement(
    s: &AssignmentSettings,
    overrides: &BTreeMap<usize, PageLayout>,
    page: usize,
    text_w: f64,
    font_px: f64,
    paper: Option<&PaperChoice>,
) -> PageNumberBox {
    let (pw, ph, _, _, _) = s.page_size.dimensions();
    let w = pw as f64;
    let h = ph as f64;
    let l = layout_for_page(s, overrides, page);
    let is_top = matches!(
        s.page_number_position,
        PageNumberPosition::TopLeft | PageNumberPosition::TopCenter | PageNumberPosition::TopRight
    );
    let rule_scale = w / 1240.0;
    let rule_offset = 2.0 * rule_scale;
    let top_limit = (l.line_height * 1.1).max(h * 0.05);

    let mut base_x_opt: Option<f64> = None;
    let base_y = if is_top {
        match paper {
            Some(PaperChoice::Stock { id }) if id == "spiral-notebook" => {
                let k = (w / 1240.0).max(h / 1754.0);
                let ox = (w - 1240.0 * k) * 0.5;
                let oy = (h - 1754.0 * k) * 0.5;
                if s.page_number_position == PageNumberPosition::TopRight {
                    if matches!(
                        s.page_number_format,
                        PageNumberFormat::Number
                            | PageNumberFormat::Slash
                            | PageNumberFormat::Circled
                            | PageNumberFormat::Dash
                    ) {
                        base_x_opt = Some(ox + 1079.0 * k - text_w * 0.5);
                        oy + 132.0 * k
                    } else {
                        (font_px * 1.1).max(l.margin_top - l.line_height)
                    }
                } else {
                    oy + 146.0 * k
                }
            }
            Some(PaperChoice::Template { template: 8 }) => {
                let header_y = (top_limit * 0.6).max(l.margin_top - l.line_height * 1.35);
                (font_px * 1.05).max(header_y - (16.0f64).max(l.line_height * 0.34))
            }
            Some(PaperChoice::Template { template: 1 | 2 | 5 | 9 }) => {
                let mut top_rule = l.margin_top;
                while top_rule - l.line_height + rule_offset >= top_limit {
                    top_rule -= l.line_height.max(6.0);
                }
                if top_rule < l.margin_top - 4.0 {
                    top_rule
                } else {
                    (font_px * 1.05).max((top_rule - font_px * 0.25) * 0.64)
                }
            }
            _ => (font_px * 1.1).max((l.margin_top - (l.line_height * 0.95).max(font_px * 1.3)).min(l.margin_top * 0.62)),
        }
    } else if matches!(paper, Some(PaperChoice::Template { template: 1 | 2 | 5 | 8 | 9 })) {
        let mut y = l.margin_top;
        while y <= h - l.margin_bottom + 0.5 {
            y += l.line_height.max(6.0);
        }
        if y + rule_offset < h - l.line_height * 0.35 {
            y
        } else {
            (h - (22.0f64).max(font_px * 0.42))
                .min((h - l.margin_bottom + font_px * 1.15).max(h - l.margin_bottom * 0.42))
        }
    } else {
        (h - (24.0f64).max(font_px * 0.45))
            .min((h - l.margin_bottom + font_px * 1.15).max(h - l.margin_bottom * 0.45))
    };

    let base_x = base_x_opt.unwrap_or_else(|| match s.page_number_position {
        PageNumberPosition::TopLeft | PageNumberPosition::BottomLeft => (24.0f64).max(l.margin_left),
        PageNumberPosition::TopCenter | PageNumberPosition::BottomCenter => {
            (l.margin_left + (w - l.margin_right)) / 2.0 - text_w / 2.0
        }
        PageNumberPosition::TopRight | PageNumberPosition::BottomRight => {
            w - (42.0f64).max(l.margin_right) - text_w
        }
    });
    let x = (base_x + s.page_number_offset_x).clamp(8.0, (w - text_w - 8.0).max(8.0));
    let y = (base_y + s.page_number_offset_y).clamp(font_px * 0.85, h - 10.0);
    PageNumberBox {
        x,
        y,
        w: text_w,
        h: font_px,
    }
}

fn draw_smooth_path(ctx: &web_sys::CanvasRenderingContext2d, pts: &[f32], scale: f64) {
    let n = pts.len() / 2;
    if n < 2 {
        return;
    }
    ctx.begin_path();
    ctx.move_to(pts[0] as f64 * scale, pts[1] as f64 * scale);
    for i in 1..n.saturating_sub(1) {
        let mx = ((pts[i * 2] + pts[i * 2 + 2]) as f64 / 2.0) * scale;
        let my = ((pts[i * 2 + 1] + pts[i * 2 + 3]) as f64 / 2.0) * scale;
        ctx.quadratic_curve_to(pts[i * 2] as f64 * scale, pts[i * 2 + 1] as f64 * scale, mx, my);
    }
    ctx.line_to(pts[(n - 1) * 2] as f64 * scale, pts[(n - 1) * 2 + 1] as f64 * scale);
    ctx.stroke();
}

pub fn render_template_thumb_data_url(template_id: u32, page_size: PageSizeId) -> Option<String> {
    let (pw, ph, _, _, _) = page_size.dimensions();
    let scale = 0.22;
    let w = ((pw as f64) * scale).round() as u32;
    let h = ((ph as f64) * scale).round() as u32;
    let l = PageLayout::default();
    let rgba = hw_paper::render(
        w,
        h,
        template_id,
        (l.line_height * scale) as f32,
        (l.margin_top * scale) as f32,
        (l.margin_left * scale) as f32,
        7919,
    );
    let (canvas, ctx) = make_canvas(w, h)?;
    let img_data = web_sys::ImageData::new_with_u8_clamped_array_and_sh(Clamped(&rgba), w, h).ok();
    let res = img_data
        .and_then(|d| ctx.put_image_data(&d, 0.0, 0.0).ok())
        .and_then(|_| canvas.to_data_url_with_type("image/jpeg").ok());
    release_canvas(&canvas);
    res
}

pub struct RenderPageParams<'a> {
    pub doc: &'a AssignmentDoc,
    pub composed: &'a ComposedLayout,
    pub custom_fonts: &'a [HandwritingFont],
    pub doc_photo: Option<&'a web_sys::HtmlImageElement>,
    pub page_images: &'a HashMap<String, web_sys::HtmlImageElement>,
    pub diagram_images: &'a HashMap<String, web_sys::HtmlImageElement>,
    pub tinted_diagrams: Option<&'a HashMap<String, (String, web_sys::HtmlImageElement)>>,
    pub include_diagrams: bool,
    pub page: usize,
    pub scale: f64,
    pub guides: bool,
    pub active_guide: Option<ActiveGuide>,
    pub fast: bool,
}

pub fn render_page_to_canvas(
    target: &web_sys::HtmlCanvasElement,
    p: &RenderPageParams<'_>,
) -> Option<Vec<u8>> {
    let s = &p.doc.settings;
    let (pw, ph, _, _, _) = s.page_size.dimensions();
    let w = ((pw as f64) * p.scale).round().max(1.0) as u32;
    let h = ((ph as f64) * p.scale).round().max(1.0) as u32;
    if target.width() != w {
        target.set_width(w);
    }
    if target.height() != h {
        target.set_height(h);
    }
    let ctx = target
        .get_context("2d")
        .ok()??
        .dyn_into::<web_sys::CanvasRenderingContext2d>()
        .ok()?;
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);

    // 1. Paper layer
    let page_layout = layout_for_page(s, &p.doc.overrides, p.page);
    let choice = paper_for_page(s, &p.doc.page_papers, p.page);
    match choice {
        Some(PaperChoice::Template { template }) => {
            let paper_rgba = hw_paper::render(
                w,
                h,
                template,
                (page_layout.line_height * p.scale) as f32,
                (page_layout.margin_top * p.scale) as f32,
                (page_layout.margin_left * p.scale) as f32,
                7919,
            );
            if let Ok(img_data) = web_sys::ImageData::new_with_u8_clamped_array_and_sh(Clamped(&paper_rgba), w, h) {
                let _ = ctx.put_image_data(&img_data, 0.0, 0.0);
            }
        }
        Some(PaperChoice::Stock { ref id }) => {
            ctx.set_fill_style_str("#fdfdfb");
            ctx.fill_rect(0.0, 0.0, w as f64, h as f64);
            let key = format!("stock:{id}");
            let img_opt = p.page_images.get(&key).or(p.doc_photo);
            if let Some(img) = img_opt {
                let nw = img.natural_width().max(1) as f64;
                let nh = img.natural_height().max(1) as f64;
                let r = (w as f64 / nw).max(h as f64 / nh);
                let dw = nw * r;
                let dh = nh * r;
                let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(
                    img,
                    (w as f64 - dw) / 2.0,
                    (h as f64 - dh) / 2.0,
                    dw,
                    dh,
                );
            }
        }
        Some(PaperChoice::Photo { ref photo_id }) => {
            ctx.set_fill_style_str("#fdfdfb");
            ctx.fill_rect(0.0, 0.0, w as f64, h as f64);
            let img_opt = photo_id
                .as_ref()
                .and_then(|pid| p.page_images.get(&format!("photo:{pid}")))
                .or(p.doc_photo);
            if let Some(img) = img_opt {
                let nw = img.natural_width().max(1) as f64;
                let nh = img.natural_height().max(1) as f64;
                let r = (w as f64 / nw).max(h as f64 / nh);
                let dw = nw * r;
                let dh = nh * r;
                let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(
                    img,
                    (w as f64 - dw) / 2.0,
                    (h as f64 - dh) / 2.0,
                    dw,
                    dh,
                );
            }
        }
        None => {
            ctx.set_fill_style_str("#fdfdfb");
            ctx.fill_rect(0.0, 0.0, w as f64, h as f64);
        }
    }

    // 2. Offscreen ink layer + `hw_filters::ink_texture`
    if let Some((ink_canvas, ink_ctx)) = make_canvas(w, h) {
        let color = s.ink_color();
        let pen = pen_spec(s.pen);
        let font_a = find_font(&s.font_family, p.custom_fonts);
        let font_b = find_font(&s.font_family_b, p.custom_fonts);
        ink_ctx.set_fill_style_str(&color);
        ink_ctx.set_stroke_style_str(&color);
        ink_ctx.set_line_join("round");
        ink_ctx.set_line_cap("round");
        ink_ctx.set_text_baseline("alphabetic");

        let g = &p.composed.glyphs;
        let stride = hw_layout::GLYPH_STRIDE;
        let stroke_w = s.font_size * pen.stroke_width * p.scale;
        let mut cur_font = String::new();

        if let Some(indices) = p.composed.glyphs_by_page.get(p.page) {
            for &idx in indices {
                let o = idx * stride;
                let unit_idx = g[o + 1] as usize;
                let Some(unit) = p.composed.units.get(unit_idx) else { continue };
                let f = if g[o + 6] > 0.5 && s.combine_fonts { &font_b } else { &font_a };
                let px = s.font_size * (g[o + 5] as f64) * f.size_adjust * p.scale;
                let font_spec = format!("{px:.2}px \"{}\", cursive", f.family);
                if font_spec != cur_font {
                    ink_ctx.set_font(&font_spec);
                    cur_font = font_spec;
                }
                let _ = ink_ctx.set_transform(1.0, 0.0, 0.0, 1.0, g[o + 2] as f64 * p.scale, g[o + 3] as f64 * p.scale);
                let _ = ink_ctx.rotate(g[o + 4] as f64);
                let _ = ink_ctx.transform(1.0, 0.0, g[o + 8] as f64, 1.0, 0.0, 0.0);
                ink_ctx.set_global_alpha((g[o + 7] as f64).clamp(0.05, 1.0));
                let _ = ink_ctx.fill_text(unit, 0.0, 0.0);
                let flags = g[o + 9] as u32;
                if (flags & 4) != 0 {
                    ink_ctx.set_global_alpha(((g[o + 7] as f64) * 1.08).min(1.0));
                    ink_ctx.set_line_width((stroke_w * 2.6).max(s.font_size * 0.035 * p.scale));
                    let _ = ink_ctx.stroke_text(unit, 0.0, 0.0);
                    let _ = ink_ctx.fill_text(unit, s.font_size * 0.012 * p.scale, -s.font_size * 0.008 * p.scale);
                }
            }
        }

        let _ = ink_ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        ink_ctx.set_global_alpha((s.ink_opacity * 1.02).min(1.0));
        for st in &p.composed.strokes {
            if st.page != p.page {
                continue;
            }
            let weight = if st.kind == 3 {
                0.04
            } else if st.kind == 4 || st.kind == 5 {
                0.045
            } else {
                0.055
            };
            let pen_mult = match pen.id {
                PenType::Gel => 1.15,
                PenType::Pencil => 0.8,
                _ => 1.0,
            };
            ink_ctx.set_line_width((s.font_size * weight * p.scale * pen_mult).max(1.0));
            draw_smooth_path(&ink_ctx, &st.points, p.scale);
        }

        // Handwritten page numbers
        let mut pnum_box_opt: Option<PageNumberBox> = None;
        if s.page_numbers {
            let num_scale = if s.page_number_scale > 0.1 { s.page_number_scale } else { 0.82 };
            let font_px = s.font_size * num_scale * font_a.size_adjust;
            ink_ctx.set_font(&format!("{:.2}px \"{}\", cursive", font_px * p.scale, font_a.family));
            let label = format_page_number(s, p.page, p.composed.pages);
            let measured_w = ink_ctx
                .measure_text(&label)
                .map(|m| m.width() / p.scale)
                .unwrap_or(label.len() as f64 * font_px * 0.48)
                .max(12.0);
            let page_paper = paper_for_page(s, &p.doc.page_papers, p.page);
            let pbox = compute_page_number_placement(s, &p.doc.overrides, p.page, measured_w, font_px, page_paper.as_ref());
            pnum_box_opt = Some(pbox);
            ink_ctx.set_global_alpha(s.ink_opacity.clamp(0.25, 1.0));
            let _ = ink_ctx.fill_text(&label, pbox.x * p.scale, pbox.y * p.scale);

            if s.page_number_format == PageNumberFormat::Circled {
                let cx = (pbox.x + measured_w / 2.0) * p.scale;
                let cy = (pbox.y - font_px * 0.34) * p.scale;
                let rx = (font_px * 0.64).max(measured_w * 0.68) * p.scale;
                let ry = font_px * 0.6 * p.scale;
                ink_ctx.set_line_width((1.1 * p.scale).max(s.font_size * 0.042 * p.scale));
                ink_ctx.begin_path();
                for step in 0..=22 {
                    let t = (step as f64 / 20.0) * std::f64::consts::TAU + 0.25;
                    let wob = (step as f64 * 1.9 + p.page as f64).sin() * 1.15 * p.scale;
                    let px = cx + t.cos() * (rx + wob);
                    let py = cy + t.sin() * (ry + wob * 0.7);
                    if step == 0 {
                        ink_ctx.move_to(px, py);
                    } else {
                        ink_ctx.line_to(px, py);
                    }
                }
                ink_ctx.stroke();
            }
        }

        ink_ctx.set_global_alpha(1.0);
        if !p.fast {
            if let Ok(img) = ink_ctx.get_image_data(0.0, 0.0, w as f64, h as f64) {
                let mut buf = img.data().0;
                hw_filters::ink_texture(
                    &mut buf,
                    w,
                    h,
                    pen.engine_id,
                    s.seed.wrapping_add((p.page as u32).wrapping_mul(101)),
                    p.scale as f32,
                );
                if let Ok(out_img) = web_sys::ImageData::new_with_u8_clamped_array_and_sh(Clamped(&buf), w, h) {
                    let _ = ink_ctx.put_image_data(&out_img, 0.0, 0.0);
                }
            }
        }

        let _ = ctx.set_global_composite_operation("multiply");
        if !p.fast && pen.bleed > 0.0 {
            ctx.set_filter(&format!("blur({:.2}px)", (s.font_size * pen.bleed * p.scale).max(0.6)));
            ctx.set_global_alpha(0.45);
            let _ = ctx.draw_image_with_html_canvas_element(&ink_canvas, 0.0, 0.0);
            ctx.set_filter("none");
            ctx.set_global_alpha(1.0);
        }
        let _ = ctx.draw_image_with_html_canvas_element(&ink_canvas, 0.0, 0.0);

        if let Some(pbox) = pnum_box_opt {
            if p.guides || p.active_guide == Some(ActiveGuide::PageNumber) {
                let _ = ctx.set_global_composite_operation("source-over");
                ctx.save();
                let pad_x = 10.0 * p.scale;
                let pad_y = 6.0 * p.scale;
                let bx = pbox.x * p.scale - pad_x;
                let by = (pbox.y - pbox.h * 0.85) * p.scale - pad_y;
                let bw = pbox.w * p.scale + pad_x * 2.0;
                let bh = pbox.h * 1.1 * p.scale + pad_y * 2.0;
                ctx.set_stroke_style_str("#b9541a");
                ctx.set_fill_style_str("rgba(185, 84, 26, 0.08)");
                ctx.set_line_width((1.6 * p.scale).max(1.2));
                ctx.fill_rect(bx, by, bw, bh);
                ctx.stroke_rect(bx, by, bw, bh);
                ctx.restore();
                let _ = ctx.set_global_composite_operation("multiply");
            }
        }
        release_canvas(&ink_canvas);
    }

    // 3. Diagram overlays (baked into canvas during export; rendered as interactive DOM in live preview)
    if p.include_diagrams {
        let ink_hex = s.ink_color();
        for d in &p.doc.diagrams {
            if d.page != p.page {
                continue;
            }
            let tinted_img = if d.tint {
                p.tinted_diagrams
                    .and_then(|m| m.get(&format!("{}|{ink_hex}", d.id)))
                    .map(|(_, im)| im)
            } else {
                None
            };
            if let Some(img) = tinted_img.or_else(|| p.diagram_images.get(&d.id)) {
                ctx.set_global_alpha(d.opacity);
                let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(
                    img,
                    d.x * p.scale,
                    d.y * p.scale,
                    d.w * p.scale,
                    d.h * p.scale,
                );
            }
        }
    }
    ctx.set_global_alpha(1.0);
    let _ = ctx.set_global_composite_operation("source-over");

    // 4. Pixel post-filters (`hw_filters::photo_filter`, `ImageAdjust`, `PageLook`)
    let adj = s.adjust.combine(p.doc.page_adjust.get(&p.page).copied());
    let look = compute_page_look(
        s.variation,
        s.variation_seed,
        p.doc.page_variation.get(&p.page).copied(),
        p.page,
        pw as f64,
        ph as f64,
    );
    let need_pixels = (s.photo_filter && s.photo_strength > 0.0 && !p.fast)
        || !adj.is_neutral()
        || (look.is_some() && !p.fast);

    if need_pixels {
        if let Ok(img) = ctx.get_image_data(0.0, 0.0, w as f64, h as f64) {
            let mut rgba = img.data().0;
            if s.photo_filter && s.photo_strength > 0.0 && !p.fast {
                hw_filters::photo_filter(
                    &mut rgba,
                    w,
                    h,
                    s.photo_strength as f32,
                    s.seed.wrapping_add((p.page as u32).wrapping_mul(31)),
                );
            }
            if !adj.is_neutral() {
                apply_rgba_adjust(&mut rgba, w, h, adj);
            }
            if let Some(lk) = look {
                if !p.fast {
                    apply_look_tone(&mut rgba, lk);
                }
            }
            if let Ok(updated) = web_sys::ImageData::new_with_u8_clamped_array_and_sh(Clamped(&rgba), w, h) {
                let _ = ctx.put_image_data(&updated, 0.0, 0.0);
            }
        }
    }

    // 5. Alignment guides overlay
    let layout_drag = matches!(
        p.active_guide,
        Some(
            ActiveGuide::MarginLeft
                | ActiveGuide::MarginRight
                | ActiveGuide::MarginTop
                | ActiveGuide::MarginBottom
                | ActiveGuide::LineHeight
                | ActiveGuide::ParagraphIndent
        )
    );
    if p.guides || layout_drag {
        let box_l = page_layout.margin_left * p.scale;
        let box_r = (pw as f64 - page_layout.margin_right) * p.scale;
        let box_t = (page_layout.margin_top - page_layout.line_height) * p.scale;
        let box_b = (ph as f64 - page_layout.margin_bottom) * p.scale;
        ctx.save();
        ctx.set_stroke_style_str("rgba(37, 99, 235, 0.5)");
        ctx.set_line_width((1.4 * p.scale).max(1.2));
        ctx.stroke_rect(box_l, box_t, box_r - box_l, box_b - box_t);

        ctx.set_stroke_style_str("rgba(37, 99, 235, 0.25)");
        ctx.set_line_width(p.scale.max(1.0));
        let mut y = page_layout.margin_top;
        while y <= ph as f64 - page_layout.margin_bottom + 0.5 {
            ctx.begin_path();
            ctx.move_to(box_l, y * p.scale);
            ctx.line_to(box_r, y * p.scale);
            ctx.stroke();
            y += page_layout.line_height.max(6.0);
        }
        if s.paragraph_indent > 0.0 || p.active_guide == Some(ActiveGuide::ParagraphIndent) {
            let ix = (page_layout.margin_left + s.paragraph_indent) * p.scale;
            ctx.set_stroke_style_str("#d97706");
            ctx.set_line_width((2.0 * p.scale).max(1.5));
            ctx.begin_path();
            ctx.move_to(ix, box_t);
            ctx.line_to(ix, box_b);
            ctx.stroke();
        }
        ctx.restore();
    }

    ctx.get_image_data(0.0, 0.0, w as f64, h as f64)
        .ok()
        .map(|im| im.data().0)
}

// ============================================================================
// Pure-Rust Image Loading & Multi-Format Export (`pdf_studio_export`)
// ============================================================================

async fn load_html_image(src: &str) -> Result<web_sys::HtmlImageElement, String> {
    let img = web_sys::HtmlImageElement::new().map_err(|_| "Could not create Image.".to_string())?;
    img.set_cross_origin(Some("anonymous"));
    img.set_src(src);
    JsFuture::from(img.decode())
        .await
        .map_err(|_| "Image could not be decoded.".to_string())?;
    Ok(img)
}

async fn read_file_data_url_and_image(file: &web_sys::File, max_edge: u32) -> Result<(String, web_sys::HtmlImageElement), String> {
    let ab = JsFuture::from(file.array_buffer())
        .await
        .map_err(|_| "Could not read file.".to_string())?;
    let bytes = js_sys::Uint8Array::new(&ab).to_vec();
    let mime = {
        let t = file.type_();
        if t.is_empty() { "image/jpeg".to_string() } else { t }
    };
    let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes);
    let raw_url = format!("data:{mime};base64,{b64}");
    let img = load_html_image(&raw_url).await?;
    let nw = img.natural_width().max(1);
    let nh = img.natural_height().max(1);
    let k = (max_edge as f64 / (nw.max(nh) as f64)).min(1.0);
    if k >= 1.0 {
        return Ok((raw_url, img));
    }
    let tw = ((nw as f64) * k).round().max(1.0) as u32;
    let th = ((nh as f64) * k).round().max(1.0) as u32;
    let Some((c, ctx)) = make_canvas(tw, th) else {
        return Ok((raw_url, img));
    };
    let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(&img, 0.0, 0.0, tw as f64, th as f64);
    let out_url = c
        .to_data_url_with_type(if mime == "image/png" { "image/png" } else { "image/jpeg" })
        .unwrap_or(raw_url);
    release_canvas(&c);
    let out_img = load_html_image(&out_url).await?;
    Ok((out_url, out_img))
}

fn encode_rgba_jpeg(rgba: &[u8], w: u32, h: u32, quality: u8) -> Result<Vec<u8>, String> {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for px in rgba.chunks_exact(4) {
        rgb.push(px[0]);
        rgb.push(px[1]);
        rgb.push(px[2]);
    }
    let mut out = Vec::new();
    let enc = JpegEncoder::new_with_quality(&mut out, quality.clamp(30, 100));
    enc.write_image(&rgb, w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("JPEG encode error: {e}"))?;
    Ok(out)
}

fn encode_rgba_png(rgba: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let enc = PngEncoder::new(&mut out);
    enc.write_image(rgba, w, h, image::ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG encode error: {e}"))?;
    Ok(out)
}

fn trigger_browser_download(bytes: &[u8], mime: &str, filename: &str) {
    let Some(win) = web_sys::window() else { return };
    let Some(doc) = win.document() else { return };
    let u8_arr = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::of1(&u8_arr);
    let bag = web_sys::BlobPropertyBag::new();
    bag.set_type(mime);
    let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &bag) else {
        return;
    };
    let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else {
        return;
    };
    if let Ok(el) = doc.create_element("a") {
        if let Ok(a) = el.dyn_into::<web_sys::HtmlAnchorElement>() {
            a.set_href(&url);
            a.set_download(filename);
            if let Some(body) = doc.body() {
                let _ = body.append_child(&a);
                a.click();
                let _ = body.remove_child(&a);
            }
        }
    }
    revoke_blob_url_delayed(url, 4000);
}

fn parse_hex_rgb(hex: &str) -> (u8, u8, u8) {
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(31);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(62);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(166);
        (r, g, b)
    } else {
        (31, 62, 166)
    }
}

async fn tint_diagram_data_url(src: &str, hex_color: &str) -> Option<(String, web_sys::HtmlImageElement)> {
    let img = load_html_image(src).await.ok()?;
    let w = img.natural_width().max(1);
    let h = img.natural_height().max(1);
    let (canvas, ctx) = make_canvas(w, h)?;
    let url_opt = (|| -> Option<String> {
        ctx.draw_image_with_html_image_element(&img, 0.0, 0.0).ok()?;
        let img_data = ctx.get_image_data(0.0, 0.0, w as f64, h as f64).ok()?;
        let mut d = img_data.data().0;
        let (tr, tg, tb) = parse_hex_rgb(hex_color);
        for px in d.chunks_exact_mut(4) {
            let lum = (px[0] as f64 * 0.299 + px[1] as f64 * 0.587 + px[2] as f64 * 0.114) / 255.0;
            let a = (1.0 - lum).max(0.0).powf(0.75) * (px[3] as f64 / 255.0);
            px[0] = tr;
            px[1] = tg;
            px[2] = tb;
            px[3] = ((a * 1.35).min(1.0) * 255.0).round() as u8;
        }
        let out_data = web_sys::ImageData::new_with_u8_clamped_array_and_sh(Clamped(&d), w, h).ok()?;
        ctx.put_image_data(&out_data, 0.0, 0.0).ok()?;
        canvas.to_data_url_with_type("image/png").ok()
    })();
    release_canvas(&canvas);
    let url = url_opt?;
    let tinted_img = load_html_image(&url).await.ok()?;
    Some((url, tinted_img))
}

fn safe_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_' || *c == ' ')
        .collect();
    let slug = cleaned.split_whitespace().collect::<Vec<_>>().join("-");
    if slug.is_empty() {
        "assignment".to_string()
    } else {
        slug
    }
}

// ============================================================================
// Reusable UI Controls Preserving Exact `.am-*` CSS Classes
// ============================================================================

#[component]
fn AmSection(
    #[prop(into)] title: String,
    #[prop(default = true)] default_open: bool,
    #[prop(optional, into)] badge_text: Option<String>,
    children: ChildrenFn,
) -> impl IntoView {
    let open = RwSignal::new(default_open);
    view! {
        <section class=move || if open.get() { "am-section" } else { "am-section collapsed" }>
            <header class="am-section-head">
                <h3>{title.clone()}</h3>
                <div class="am-section-tools">
                    {badge_text.map(|b| view! { <span class="am-badge">{b}</span> })}
                    <button
                        type="button"
                        class="am-section-toggle"
                        aria-expanded=move || open.get().to_string()
                        aria-label=move || format!("{} {}", if open.get() { "Collapse" } else { "Expand" }, title)
                        on:click=move |_| open.update(|v| *v = !*v)
                    >
                        <Icon kind=IconKind::ChevronDown size=16 />
                    </button>
                </div>
            </header>
            {move || open.get().then(|| view! { <div class="am-section-body">{children()}</div> })}
        </section>
    }
}

#[component]
fn AmToggle(
    checked: Signal<bool>,
    on_change: Callback<bool>,
    #[prop(into)] label: String,
    #[prop(optional, into)] description: Option<String>,
) -> impl IntoView {
    view! {
        <div class="am-toggle-row">
            <div>
                <label>{label}</label>
                {description.map(|d| view! { <p>{d}</p> })}
            </div>
            <button
                type="button"
                role="switch"
                aria-checked=move || checked.get().to_string()
                class=move || if checked.get() { "am-switch on" } else { "am-switch" }
                on:click=move |_| on_change.run(!checked.get_untracked())
            >
                <span />
            </button>
        </div>
    }
}

#[component]
fn AmSlider(
    #[prop(into)] label: String,
    value: Signal<f64>,
    min: f64,
    max: f64,
    #[prop(default = 1.0)] step: f64,
    #[prop(optional)] default_value: Option<f64>,
    #[prop(default = false)] stepper: bool,
    #[prop(optional, into)] suffix: String,
    #[prop(default = 0)] decimals: usize,
    on_change: Callback<f64>,
    #[prop(optional)] on_drag: Option<Callback<bool>>,
) -> impl IntoView {
    let clamp = move |v: f64| -> f64 {
        let stepped = ((v / step).round()) * step;
        stepped.clamp(min, max)
    };
    let label_dec = label.clone();
    let label_inc = label.clone();
    let label_rst = label.clone();

    view! {
        <div class="am-slider">
            <div class="am-slider-head">
                <label>{label}</label>
                <span class="am-slider-value">
                    {move || {
                        let v = value.get();
                        if decimals == 0 {
                            format!("{}{}", v.round() as i64, suffix)
                        } else if decimals == 1 {
                            format!("{v:.1}{suffix}")
                        } else {
                            format!("{v:.2}{suffix}")
                        }
                    }}
                </span>
                {move || {
                    default_value.and_then(|dv| {
                        ((value.get() - dv).abs() > step / 2.0).then(|| {
                            let lr = label_rst.clone();
                            view! {
                                <button
                                    type="button"
                                    class="am-mini-btn"
                                    aria-label=format!("Reset {lr}")
                                    title=format!("Reset {lr}")
                                    on:click=move |_| on_change.run(clamp(dv))
                                >
                                    <Icon kind=IconKind::RotateCcw size=12 />
                                </button>
                            }
                        })
                    })
                }}
            </div>
            <div class="am-slider-row">
                {stepper.then(|| view! {
                    <button
                        type="button"
                        class="am-step-btn"
                        aria-label=format!("Decrease {label_dec}")
                        on:click=move |_| on_change.run(clamp(value.get_untracked() - step))
                    >
                        <Icon kind=IconKind::Minus size=14 />
                    </button>
                })}
                <input
                    type="range"
                    min=min.to_string()
                    max=max.to_string()
                    step=step.to_string()
                    prop:value=move || value.get().to_string()
                    style=move || {
                        let pct = if max > min {
                            (((value.get() - min) / (max - min)) * 100.0).clamp(0.0, 100.0)
                        } else {
                            0.0
                        };
                        format!("--fill: {pct:.1}%; touch-action: none;")
                    }
                    on:pointerdown=move |_| {
                        if let Some(cb) = on_drag {
                            cb.run(true);
                        }
                    }
                    on:pointerup=move |_| {
                        if let Some(cb) = on_drag {
                            cb.run(false);
                        }
                    }
                    on:blur=move |_| {
                        if let Some(cb) = on_drag {
                            cb.run(false);
                        }
                    }
                    on:input=move |ev| {
                        if let Ok(v) = event_target_value(&ev).parse::<f64>() {
                            on_change.run(clamp(v));
                        }
                    }
                />
                {stepper.then(|| view! {
                    <button
                        type="button"
                        class="am-step-btn"
                        aria-label=format!("Increase {label_inc}")
                        on:click=move |_| on_change.run(clamp(value.get_untracked() + step))
                    >
                        <Icon kind=IconKind::Plus size=14 />
                    </button>
                })}
            </div>
        </div>
    }
}

// ============================================================================
// Main `AssignmentMaker` Component
// ============================================================================

#[component]
pub fn AssignmentMaker() -> impl IntoView {
    ensure_font_stylesheet();
    let toast = use_toast();

    // Document state + coalesced undo/redo history
    let doc = RwSignal::new(load_draft_doc());
    let past = RwSignal::new(Vec::<AssignmentDoc>::new());
    let future = RwSignal::new(Vec::<AssignmentDoc>::new());
    let last_change_ms = RwSignal::new(0u64);

    let commit_doc = move |next: AssignmentDoc, coalesce: bool| {
        let cur = doc.get_untracked();
        if next == cur {
            return;
        }
        let now = now_ms();
        if !coalesce || now.saturating_sub(last_change_ms.get_untracked()) > COALESCE_MS {
            past.update(|p| {
                p.push(cur);
                if p.len() > HISTORY_LIMIT {
                    p.remove(0);
                }
            });
        }
        last_change_ms.set(now);
        future.update(|f| f.clear());
        save_draft_doc(&next);
        doc.set(next);
    };

    let update_doc = Callback::new(move |(mutator, coalesce): (Box<dyn FnOnce(&mut AssignmentDoc)>, bool)| {
        let mut next = doc.get_untracked();
        mutator(&mut next);
        commit_doc(next, coalesce);
    });

    let undo = Callback::new(move |_| {
        let mut popped = None;
        past.update(|p| popped = p.pop());
        if let Some(prev) = popped {
            let cur = doc.get_untracked();
            future.update(|f| f.push(cur));
            last_change_ms.set(0);
            save_draft_doc(&prev);
            doc.set(prev);
        }
    });

    let redo = Callback::new(move |_| {
        let mut popped = None;
        future.update(|f| popped = f.pop());
        if let Some(next) = popped {
            let cur = doc.get_untracked();
            past.update(|p| p.push(cur));
            last_change_ms.set(0);
            save_draft_doc(&next);
            doc.set(next);
        }
    });

    // Loaded images, custom fonts, UI dialogs & interactive state
    let doc_photo = RwSignal::new(Option::<web_sys::HtmlImageElement>::None);
    let page_images = RwSignal::new(HashMap::<String, web_sys::HtmlImageElement>::new());
    let diagram_images = RwSignal::new(HashMap::<String, web_sys::HtmlImageElement>::new());
    let tinted_diagrams = RwSignal::new(HashMap::<String, (String, web_sys::HtmlImageElement)>::new());
    let custom_fonts = RwSignal::new(Vec::<HandwritingFont>::new());
    let template_thumbs = RwSignal::new(HashMap::<String, String>::new());

    let active_page = RwSignal::new(0usize);
    let arrange_mode = RwSignal::new(ArrangeMode::Line);
    let arrange_sel = RwSignal::new((0usize, Vec::<String>::new()));
    let selected_diagram = RwSignal::new(Option::<String>::None);
    let active_guide = RwSignal::new(Option::<ActiveGuide>::None);
    let mobile_view = RwSignal::new(MobileView::Preview);

    let qb_open = RwSignal::new(Option::<String>::None);
    let paper_dialog = RwSignal::new(false);
    let page_paper_dialog = RwSignal::new(Option::<usize>::None);
    let layout_dialog_page = RwSignal::new(Option::<usize>::None);
    let adjust_dialog_page = RwSignal::new(Option::<usize>::None);
    let sample_font_slot = RwSignal::new(Option::<FontSlot>::None);
    let help_open = RwSignal::new(false);
    let rename_open = RwSignal::new(false);
    let rename_draft = RwSignal::new(String::new());
    let confirm_reset = RwSignal::new(false);
    let export_busy = RwSignal::new(Option::<String>::None);
    let fullscreen = RwSignal::new(false);
    let font_ready_tick = RwSignal::new(0u32);

    // Restore persisted custom handwriting fonts + diagram images from saved draft on mount
    Effect::new(move |ran: Option<bool>| {
        if ran.unwrap_or(false) {
            return true;
        }
        let stored_fonts = load_stored_custom_fonts();
        if !stored_fonts.is_empty() {
            wasm_bindgen_futures::spawn_local(async move {
                let mut restored = Vec::new();
                for sf in stored_fonts {
                    if let Ok(bytes) = base64::Engine::decode(
                        &base64::engine::general_purpose::STANDARD,
                        sf.bytes_b64.trim(),
                    ) {
                        if let Ok(family) = register_font_bytes_in_browser(&sf.name, &bytes).await {
                            restored.push(HandwritingFont {
                                family,
                                label: sf.name,
                                category: FontCategory::Print,
                                size_adjust: 1.0,
                                scripts: None,
                                custom: true,
                            });
                        }
                    }
                }
                if !restored.is_empty() {
                    let _ = custom_fonts.try_update(|list| {
                        for entry in restored {
                            list.retain(|x| x.family != entry.family);
                            list.push(entry);
                        }
                    });
                    let _ = font_ready_tick.try_update(|t| *t = t.wrapping_add(1));
                }
            });
        }
        let existing_diagrams = doc.get_untracked().diagrams;
        for dg in existing_diagrams {
            wasm_bindgen_futures::spawn_local(async move {
                if let Ok(img) = load_html_image(&dg.src).await {
                    let _ = diagram_images.try_update(|m| {
                        m.insert(dg.id, img);
                    });
                }
            });
        }
        true
    });

    // Generate ink-tinted diagram variants reactively whenever `d.tint` or active ink color changes
    Effect::new(move |_| {
        let (ink_hex, tinted_specs) = doc.with(|d| {
            let hex = d.settings.ink_color();
            let specs: Vec<(String, String)> = d
                .diagrams
                .iter()
                .filter(|dg| dg.tint)
                .map(|dg| (dg.id.clone(), dg.src.clone()))
                .collect();
            (hex, specs)
        });
        if tinted_specs.is_empty() {
            return;
        }
        let known = tinted_diagrams.get_untracked();
        for (dg_id, src) in tinted_specs {
            let key = format!("{dg_id}|{ink_hex}");
            if known.contains_key(&key) {
                continue;
            }
            let hex = ink_hex.clone();
            wasm_bindgen_futures::spawn_local(async move {
                if let Some(pair) = tint_diagram_data_url(&src, &hex).await {
                    let _ = tinted_diagrams.try_update(|m| {
                        m.insert(key, pair);
                    });
                }
            });
        }
    });

    // File input refs
    let root_ref = NodeRef::<leptos::html::Div>::new();
    let photo_input_ref = NodeRef::<leptos::html::Input>::new();
    let page_photo_input_ref = NodeRef::<leptos::html::Input>::new();
    let diagram_input_ref = NodeRef::<leptos::html::Input>::new();
    let txt_input_ref = NodeRef::<leptos::html::Input>::new();
    let font_input_ref = NodeRef::<leptos::html::Input>::new();
    let font_upload_slot = RwSignal::new(FontSlot::A);
    let textarea_ref = NodeRef::<leptos::html::Textarea>::new();

    // Generate template thumbnails via `hw_paper::render` whenever pageSize changes
    let page_size_memo = Memo::new(move |_| doc.with(|d| d.settings.page_size));
    Effect::new(move |_| {
        let ps = page_size_memo.get();
        let ps_key = match ps {
            PageSizeId::A4 => "a4",
            PageSizeId::Letter => "letter",
            PageSizeId::B5 => "b5",
        };
        let cur = template_thumbs.get_untracked();
        let mut added = HashMap::new();
        for t in PAPER_TEMPLATES {
            let key = format!("{}:{ps_key}", t.id);
            if !cur.contains_key(&key) {
                if let Some(url) = render_template_thumb_data_url(t.id, ps) {
                    added.insert(key, url);
                }
            }
        }
        if !added.is_empty() {
            template_thumbs.update(|m| m.extend(added));
        }
    });

    // Load stock paper image when stock paper is selected
    let stock_needed_memo = Memo::new(move |_| {
        doc.with(|d| {
            let mut needed: Vec<String> = Vec::new();
            if let Some(PaperChoice::Stock { ref id }) = d.settings.paper {
                needed.push(id.clone());
            }
            for p in d.page_papers.values() {
                if let PaperChoice::Stock { ref id } = p {
                    if !needed.contains(id) {
                        needed.push(id.clone());
                    }
                }
            }
            needed
        })
    });
    Effect::new(move |_| {
        let needed = stock_needed_memo.get();
        if needed.is_empty() {
            return;
        }
        let loaded = page_images.get_untracked();
        for id in needed {
            let key = format!("stock:{id}");
            if loaded.contains_key(&key) {
                continue;
            }
            if let Some(stock) = find_stock_paper(&id) {
                wasm_bindgen_futures::spawn_local(async move {
                    if let Ok(img) = load_html_image(stock.src).await {
                        let _ = page_images.try_update(|m| {
                            m.insert(key, img.clone());
                        });
                        let _ = doc_photo.try_set(Some(img));
                    }
                });
            }
        }
    });

    // Ensure web handwriting fonts are loaded into `document.fonts` only when font selection changes
    let font_selection_memo = Memo::new(move |_| {
        doc.with(|d| {
            (
                d.settings.font_family.clone(),
                d.settings.font_family_b.clone(),
                d.settings.combine_fonts,
            )
        })
    });
    Effect::new(move |_| {
        let (fam_a, fam_b, combine) = font_selection_memo.get();
        wasm_bindgen_futures::spawn_local(async move {
            load_browser_font(&fam_a, "Handwriting Page 123").await;
            if combine {
                load_browser_font(&fam_b, "Handwriting Page 123").await;
            }
            let _ = font_ready_tick.try_update(|t| *t = t.wrapping_add(1));
        });
    });

    // Load stock paper image when stock paper is selected
    Effect::new(move |_| {
        let d = doc.get();
        let mut needed: Vec<String> = Vec::new();
        if let Some(PaperChoice::Stock { ref id }) = d.settings.paper {
            needed.push(id.clone());
        }
        for p in d.page_papers.values() {
            if let PaperChoice::Stock { ref id } = p {
                if !needed.contains(id) {
                    needed.push(id.clone());
                }
            }
        }
        let loaded = page_images.get_untracked();
        for id in needed {
            let key = format!("stock:{id}");
            if loaded.contains_key(&key) {
                continue;
            }
            if let Some(stock) = find_stock_paper(&id) {
                wasm_bindgen_futures::spawn_local(async move {
                    if let Ok(img) = load_html_image(stock.src).await {
                        page_images.update(|m| {
                            m.insert(key, img.clone());
                        });
                        doc_photo.set(Some(img));
                    }
                });
            }
        }
    });

    // Ensure web handwriting fonts are loaded into `document.fonts` before canvas paint
    Effect::new(move |_| {
        let s = doc.get().settings;
        let fam_a = s.font_family.clone();
        let fam_b = s.font_family_b.clone();
        let combine = s.combine_fonts;
        wasm_bindgen_futures::spawn_local(async move {
            load_browser_font(&fam_a, "Handwriting Page 123").await;
            if combine {
                load_browser_font(&fam_b, "Handwriting Page 123").await;
            }
            font_ready_tick.update(|t| *t = t.wrapping_add(1));
        });
    });

    // Reactive layout composition via `handwriting_engine::layout::run`
    let composed = Memo::new(move |_| {
        let _ = font_ready_tick.get();
        let d = doc.get();
        let cf = custom_fonts.get();
        compose_document(&d, &cf)
    });

    let page_count = Signal::derive(move || composed.with(|c| c.pages.max(1)));

    // Keep active_page in bounds
    Effect::new(move |_| {
        let pc = page_count.get();
        if active_page.get_untracked() >= pc {
            active_page.set(pc.saturating_sub(1));
        }
    });

    // Global keyboard shortcuts (Ctrl/Cmd+Z, Ctrl/Cmd+Y, Arrow nudging for selected arrange block)
    if let Some(win) = web_sys::window() {
        let cb = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |ev: web_sys::KeyboardEvent| {
            if let Some(target) = ev.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
                let tag = target.tag_name().to_ascii_uppercase();
                if tag == "TEXTAREA" || tag == "INPUT" || tag == "SELECT" {
                    return;
                }
            }
            let md = ev.ctrl_key() || ev.meta_key();
            let k = ev.key().to_ascii_lowercase();
            if md && !ev.alt_key() && k == "z" {
                ev.prevent_default();
                if ev.shift_key() {
                    redo.run(());
                } else {
                    undo.run(());
                }
                return;
            }
            if md && !ev.alt_key() && k == "y" {
                ev.prevent_default();
                redo.run(());
                return;
            }

            if ev.key() == "Escape" && qb_open.try_get_untracked().flatten().is_some() {
                let _ = qb_open.try_set(None);
                return;
            }

            if matches!(ev.key().as_str(), "Delete" | "Backspace") {
                if let Some(sel_dg) = selected_diagram.try_get_untracked().flatten() {
                    ev.prevent_default();
                    update_doc.run((
                        Box::new(move |d| d.diagrams.retain(|x| x.id != sel_dg)),
                        false,
                    ));
                    let _ = selected_diagram.try_set(None);
                    return;
                }
            }

            let Some((_sel_pg, sel_ids)) = arrange_sel.try_get_untracked() else { return };
            if !sel_ids.is_empty() {
                if ev.key() == "Escape" {
                    let _ = arrange_sel.try_update(|s| s.1.clear());
                    return;
                }
                let step = if ev.shift_key() { 10.0 } else { 2.0 };
                let delta = match ev.key().as_str() {
                    "ArrowLeft" => Some((-step, 0.0)),
                    "ArrowRight" => Some((step, 0.0)),
                    "ArrowUp" => Some((0.0, -step)),
                    "ArrowDown" => Some((0.0, step)),
                    _ => None,
                };
                if let Some((dx, dy)) = delta {
                    ev.prevent_default();
                    update_doc.run((
                        Box::new(move |d| {
                            for id in &sel_ids {
                                let cur = d.text_offsets.get(id).copied().unwrap_or_default();
                                let nx = ((cur.x + dx) * 10.0).round() / 10.0;
                                let ny = ((cur.y + dy) * 10.0).round() / 10.0;
                                if nx.abs() < 0.05 && ny.abs() < 0.05 {
                                    d.text_offsets.remove(id);
                                } else {
                                    d.text_offsets.insert(id.clone(), TextOffset { x: nx, y: ny });
                                }
                            }
                        }),
                        true,
                    ));
                }
            }
        });
        let _ = win.add_event_listener_with_callback("keydown", cb.as_ref().unchecked_ref());
        let win_rm = win.clone();
        let kb_stored = StoredValue::new_local(Some(cb));
        on_cleanup(move || {
            let _ = kb_stored.try_update_value(|slot| {
                if let Some(c) = slot.take() {
                    let _ = win_rm.remove_event_listener_with_callback("keydown", c.as_ref().unchecked_ref());
                }
            });
        });
    }

    // Export runner (PDF, DOCX, JPG, PNG, ZIP — 100% pure Rust via `pdf_studio_export`)
    let run_export = Callback::new(move |(format, active_only): (ExportFormat, bool)| {
        if export_busy.get_untracked().is_some() {
            return;
        }
        let d = doc.get_untracked();
        if d.settings.paper.is_none() {
            return;
        }
        let comp = composed.get_untracked();
        let cf = custom_fonts.get_untracked();
        let d_photo = doc_photo.get_untracked();
        let p_imgs = page_images.get_untracked();
        let dg_imgs = diagram_images.get_untracked();
        let tn_imgs = tinted_diagrams.get_untracked();

        let total = comp.pages.max(1);
        let pages_list: Vec<usize> = if active_only {
            vec![active_page.get_untracked().min(total - 1)]
        } else {
            (0..total).collect()
        };
        let fname = safe_filename(&d.settings.file_name);

        if format == ExportFormat::Docx {
            export_busy.set(Some("Building DOCX…".to_string()));
            let paras: Vec<String> = d
                .text
                .split("\n\n")
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
            let docx_bytes = build_docx_bytes(
                &fname,
                &[DocxBlock {
                    heading: Some(d.settings.file_name.clone()),
                    paragraphs: if paras.is_empty() {
                        vec![d.text.clone()]
                    } else {
                        paras
                    },
                    page_break_after: false,
                }],
            );
            trigger_browser_download(
                &docx_bytes,
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                &format!("{fname}.docx"),
            );
            export_busy.set(None);
            toast.show("DOCX downloaded.", ToastKind::Success);
            return;
        }

        export_busy.set(Some("Preparing…".to_string()));
        wasm_bindgen_futures::spawn_local(async move {
            let scale = d.settings.export_scale.clamp(1, 3) as f64;
            let quality = ((d.settings.export_quality * 100.0).round() as u8).clamp(50, 100);
            let (pw, ph, _, pt_w, pt_h) = d.settings.page_size.dimensions();
            let w = ((pw as f64) * scale).round() as u32;
            let h = ((ph as f64) * scale).round() as u32;

            let Some((scratch, _)) = make_canvas(w, h) else {
                export_busy.set(None);
                toast.show("Canvas unavailable for export.", ToastKind::Error);
                return;
            };

            let total_pages = pages_list.len();
            let job_id = crate::storage::next_uid("am_exp");
            let job_label = format!("{fname} ({total_pages} pages)");
            crate::storage::upsert_bg_job_checkpoint(
                &job_id,
                crate::storage::BackgroundJobKind::Export,
                "Assignment Maker",
                &job_label,
                0,
                total_pages,
            );
            match format {
                ExportFormat::Pdf => {
                    let mut writer = IncrementalPdfWriter::with_capacity(
                        total_pages,
                        total_pages.saturating_mul(180_000),
                    );
                    for (idx, &pg) in pages_list.iter().enumerate() {
                        export_busy.set(Some(format!("Exporting PDF {}/{}", idx + 1, total_pages)));
                        crate::pdf_interop::yield_to_ui().await;
                        let params = RenderPageParams {
                            doc: &d,
                            composed: &comp,
                            custom_fonts: &cf,
                            doc_photo: d_photo.as_ref(),
                            page_images: &p_imgs,
                            diagram_images: &dg_imgs,
                            tinted_diagrams: Some(&tn_imgs),
                            include_diagrams: true,
                            page: pg,
                            scale,
                            guides: false,
                            active_guide: None,
                            fast: false,
                        };
                        if let Some(rgba) = render_page_to_canvas(&scratch, &params) {
                            if let Ok(p_img) = PdfImagePage::from_rgba(
                                &rgba,
                                w,
                                h,
                                pt_w as f32,
                                pt_h as f32,
                                quality,
                            ) {
                                writer.push_page(&p_img);
                            }
                        }
                    }
                    let pdf_bytes = writer.finish(&[]);
                    trigger_browser_download(&pdf_bytes, "application/pdf", &format!("{fname}.pdf"));
                    toast.show("PDF downloaded.", ToastKind::Success);
                }
                ExportFormat::Jpg | ExportFormat::Png if total_pages == 1 => {
                    let pg = pages_list[0];
                    export_busy.set(Some("Page 1/1".to_string()));
                    crate::pdf_interop::yield_to_ui().await;
                    let params = RenderPageParams {
                        doc: &d,
                        composed: &comp,
                        custom_fonts: &cf,
                        doc_photo: d_photo.as_ref(),
                        page_images: &p_imgs,
                        diagram_images: &dg_imgs,
                        tinted_diagrams: Some(&tn_imgs),
                        include_diagrams: true,
                        page: pg,
                        scale,
                        guides: false,
                        active_guide: None,
                        fast: false,
                    };
                    if let Some(rgba) = render_page_to_canvas(&scratch, &params) {
                        if format == ExportFormat::Png {
                            if let Ok(png) = encode_rgba_png(&rgba, w, h) {
                                trigger_browser_download(&png, "image/png", &format!("{fname}-page-{}.png", pg + 1));
                                toast.show("PNG downloaded.", ToastKind::Success);
                            }
                        } else if let Ok(jpg) = encode_rgba_jpeg(&rgba, w, h, quality) {
                            trigger_browser_download(&jpg, "image/jpeg", &format!("{fname}-page-{}.jpg", pg + 1));
                            toast.show("JPG downloaded.", ToastKind::Success);
                        }
                    }
                }
                ExportFormat::Zip | ExportFormat::Jpg | ExportFormat::Png => {
                    let as_png = format == ExportFormat::Png;
                    let mut zip = StoredZipWriter::with_capacity(
                        total_pages.saturating_mul(if as_png { 380_000 } else { 180_000 }),
                        total_pages,
                    );
                    for (idx, &pg) in pages_list.iter().enumerate() {
                        export_busy.set(Some(format!("Packing page {}/{}", idx + 1, total_pages)));
                        crate::pdf_interop::yield_to_ui().await;
                        let params = RenderPageParams {
                            doc: &d,
                            composed: &comp,
                            custom_fonts: &cf,
                            doc_photo: d_photo.as_ref(),
                            page_images: &p_imgs,
                            diagram_images: &dg_imgs,
                            tinted_diagrams: Some(&tn_imgs),
                            include_diagrams: true,
                            page: pg,
                            scale,
                            guides: false,
                            active_guide: None,
                            fast: false,
                        };
                        if let Some(rgba) = render_page_to_canvas(&scratch, &params) {
                            if as_png {
                                if let Ok(png) = encode_rgba_png(&rgba, w, h) {
                                    zip.add_file(&format!("{fname}-page-{:02}.png", pg + 1), &png);
                                }
                            } else if let Ok(jpg) = encode_rgba_jpeg(&rgba, w, h, quality) {
                                zip.add_file(&format!("{fname}-page-{:02}.jpg", pg + 1), &jpg);
                            }
                        }
                    }
                    let zip_bytes = zip.finish();
                    trigger_browser_download(&zip_bytes, "application/zip", &format!("{fname}-pages.zip"));
                    toast.show("ZIP archive downloaded.", ToastKind::Success);
                }
                ExportFormat::Docx => {}
            }
            release_canvas(&scratch);
            crate::storage::complete_bg_job_checkpoint(&job_id);
            export_busy.set(None);
        });
    });

    // Helper callbacks for picking paper
    let pick_template = Callback::new(move |id: u32| {
        update_doc.run((
            Box::new(move |d| {
                d.settings.paper = Some(PaperChoice::Template { template: id });
                d.settings.layout.angle = 0.0;
            }),
            false,
        ));
        paper_dialog.set(false);
    });

    let pick_stock = Callback::new(move |id: String| {
        if let Some(stock) = find_stock_paper(&id) {
            update_doc.run((
                Box::new(move |d| {
                    let ps = d.settings.page_size;
                    d.settings.paper = Some(PaperChoice::Stock { id });
                    d.settings.layout = stock_layout(stock, ps);
                    d.settings.font_size = stock.font_size;
                    d.settings.show_guides = false;
                }),
                false,
            ));
            paper_dialog.set(false);
        }
    });

    let handle_photo_file = move |file: web_sys::File| {
        wasm_bindgen_futures::spawn_local(async move {
            match read_file_data_url_and_image(&file, 2600).await {
                Ok((_src, img)) => {
                    doc_photo.set(Some(img));
                    update_doc.run((
                        Box::new(|d| {
                            d.settings.paper = Some(PaperChoice::Photo { photo_id: None });
                            d.settings.show_guides = true;
                        }),
                        false,
                    ));
                    paper_dialog.set(false);
                    toast.show(
                        "Photo added. Use the alignment guides and layout sliders to match its lines.",
                        ToastKind::Info,
                    );
                }
                Err(e) => toast.show(e, ToastKind::Error),
            }
        });
    };

    let toggle_fullscreen = move |_| {
        let Some(doc_el) = web_sys::window().and_then(|w| w.document()) else { return };
        if doc_el.fullscreen_element().is_some() {
            let _ = doc_el.exit_fullscreen();
            fullscreen.set(false);
        } else if let Some(root) = root_ref.get() {
            let _ = root.request_fullscreen();
            fullscreen.set(true);
        }
    };

    let has_paper = Memo::new(move |_| doc.with(|d| d.settings.paper.is_some()));
    let page_w_sig = Signal::derive(move || doc.with(|d| d.settings.page_size.dimensions().0));
    let page_h_sig = Signal::derive(move || doc.with(|d| d.settings.page_size.dimensions().1));

    let insert_at_textarea_cursor = move |snippet: String| {
        if let Some(ta) = textarea_ref.get() {
            let cur_text = doc.get_untracked().text;
            let chars: Vec<char> = cur_text.chars().collect();
            let start_u16 = ta.selection_start().ok().flatten().unwrap_or(cur_text.encode_utf16().count() as u32) as usize;
            let end_u16 = ta.selection_end().ok().flatten().unwrap_or(start_u16 as u32) as usize;
            // Convert UTF-16 code-unit offsets from HTMLTextAreaElement to Rust char indices
            let u16_to_char = |target_u16: usize| -> usize {
                let mut acc = 0usize;
                for (ci, &ch) in chars.iter().enumerate() {
                    if acc >= target_u16 {
                        return ci;
                    }
                    acc += ch.len_utf16();
                }
                chars.len()
            };
            let c_start = u16_to_char(start_u16);
            let c_end = u16_to_char(end_u16).max(c_start);
            let mut next = String::with_capacity(cur_text.len() + snippet.len());
            next.extend(&chars[..c_start]);
            next.push_str(&snippet);
            next.extend(&chars[c_end..]);
            let new_caret = (start_u16 + snippet.encode_utf16().count()) as u32;
            update_doc.run((Box::new(move |d| d.text = next), false));
            if let Some(win) = web_sys::window() {
                let ta_clone = ta.clone();
                let cb = Closure::once(move || {
                    let _ = ta_clone.focus();
                    let _ = ta_clone.set_selection_range(new_caret, new_caret);
                });
                let _ = win.request_animation_frame(cb.as_ref().unchecked_ref());
                cb.forget();
            }
        } else {
            update_doc.run((Box::new(move |d| d.text.push_str(&snippet)), false));
        }
    };

    // Font browser local UI state
    let browsing_slot = RwSignal::new(Option::<FontSlot>::None);
    let font_query = RwSignal::new(String::new());
    let font_filter = RwSignal::new("all".to_string());
    let mistake_open = RwSignal::new(false);

    view! {
        <div class="am-root" node_ref=root_ref>
            // ================================================================
            // Top QuickBar (`QuickBar.tsx` 1:1 `.qb-*` classes)
            // ================================================================
            <div class="qb-wrap">
                <nav class="qb" aria-label="Assignment Maker toolbar">
                    <div class="am-brand">
                        <span class="am-brand-icon" aria-hidden="true">
                            <Icon kind=IconKind::PenLine size=17 />
                        </span>
                        <div class="am-brand-text">
                            <h1>"Assignment Maker"</h1>
                            <p class="hide-md">"Realistic text to handwriting"</p>
                        </div>
                    </div>

                    <div class="qb-divider" aria-hidden="true" />

                    // Arrange mode segmented radio group
                    <div class="qb-group qb-seg qb-arrange" role="radiogroup" aria-label="Move text by">
                        {[
                            (ArrangeMode::Line, "Line", "Drag whole lines on the page"),
                            (ArrangeMode::Word, "Words", "Drag individual words on the page"),
                            (ArrangeMode::Page, "Page", "Drag all text on a page at once"),
                        ]
                        .into_iter()
                        .map(|(mode, label, hint)| {
                            view! {
                                <button
                                    type="button"
                                    role="radio"
                                    aria-checked=move || (arrange_mode.get() == mode).to_string()
                                    class=move || if arrange_mode.get() == mode { "qb-btn on" } else { "qb-btn" }
                                    title=hint
                                    on:click=move |_| {
                                        arrange_mode.set(mode);
                                        arrange_sel.set((0, Vec::new()));
                                    }
                                >
                                    {label}
                                </button>
                            }
                        })
                        .collect_view()}
                    </div>

                    // Combine two fonts pill
                    <button
                        type="button"
                        class=move || if doc.get().settings.combine_fonts { "qb-btn qb-pill on" } else { "qb-btn qb-pill" }
                        aria-pressed=move || doc.get().settings.combine_fonts.to_string()
                        on:click=move |_| {
                            update_doc.run((Box::new(|d| d.settings.combine_fonts = !d.settings.combine_fonts), false));
                        }
                    >
                        <Icon kind=IconKind::Layers size=15 />
                        "Combine"
                    </button>

                    // Quick Font Dropdown
                    <div class="qb-group" style="position: relative;">
                        <button
                            type="button"
                            class="qb-btn qb-pill qb-font"
                            on:click=move |_| {
                                qb_open.update(|cur| *cur = if cur.as_deref() == Some("font") { None } else { Some("font".to_string()) });
                            }
                        >
                            <Icon kind=IconKind::Type size=15 />
                            <span style=move || format!("font-family: '{}', cursive;", doc.get().settings.font_family)>
                                {move || find_font(&doc.get().settings.font_family, &custom_fonts.get()).label}
                            </span>
                            <Icon kind=IconKind::ChevronDown size=14 />
                        </button>
                        {move || (qb_open.get().as_deref() == Some("font")).then(|| {
                            let all_fonts = {
                                let mut v = custom_fonts.get();
                                v.extend(builtin_fonts());
                                v
                            };
                            let cur_fam = doc.get().settings.font_family;
                            view! {
                                <div class="qb-menu" role="menu" style="top: calc(100% + 6px); left: 0;">
                                    <div class="qb-menu-scroll">
                                        {all_fonts.into_iter().map(|f| {
                                            let is_on = f.family == cur_fam;
                                            let fam = f.family.clone();
                                            let fam_style = format!("font-family: '{}', cursive;", f.family);
                                            view! {
                                                <button
                                                    type="button"
                                                    role="menuitemradio"
                                                    aria-checked=is_on.to_string()
                                                    class=if is_on { "qb-item on" } else { "qb-item" }
                                                    on:click=move |_| {
                                                        let chosen = fam.clone();
                                                        update_doc.run((Box::new(move |d| d.settings.font_family = chosen), false));
                                                        qb_open.set(None);
                                                    }
                                                >
                                                    <span style=fam_style>{f.label}</span>
                                                </button>
                                            }
                                        }).collect_view()}
                                    </div>
                                </div>
                            }
                        })}
                    </div>

                    // Font size stepper
                    <div class="qb-group qb-stepper" role="group" aria-label="Font size">
                        <button
                            type="button"
                            class="qb-btn"
                            aria-label="Decrease Font size"
                            on:click=move |_| {
                                update_doc.run((Box::new(|d| d.settings.font_size = (d.settings.font_size - 2.0).max(14.0)), true));
                            }
                        >
                            <Icon kind=IconKind::Minus size=14 />
                        </button>
                        <span class="qb-value">{move || format!("{}px", doc.get().settings.font_size.round() as i32)}</span>
                        <button
                            type="button"
                            class="qb-btn"
                            aria-label="Increase Font size"
                            on:click=move |_| {
                                update_doc.run((Box::new(|d| d.settings.font_size = (d.settings.font_size + 2.0).min(96.0)), true));
                            }
                        >
                            <Icon kind=IconKind::Plus size=14 />
                        </button>
                    </div>

                    // Pen & Ink quick swatch selector
                    <div class="qb-group" style="position: relative;">
                        <button
                            type="button"
                            class="qb-btn qb-pill"
                            on:click=move |_| {
                                qb_open.update(|cur| *cur = if cur.as_deref() == Some("pen") { None } else { Some("pen".to_string()) });
                            }
                        >
                            <span
                                class="qb-dot"
                                style=move || format!("width:10px;height:10px;border-radius:999px;background:{};display:inline-block;", doc.get().settings.ink_color())
                            />
                            <span>{move || pen_spec(doc.get().settings.pen).label}</span>
                            <Icon kind=IconKind::ChevronDown size=14 />
                        </button>
                        {move || (qb_open.get().as_deref() == Some("pen")).then(|| {
                            let cur_pen = doc.get().settings.pen;
                            let cur_ink = doc.get().settings.ink_id;
                            view! {
                                <div class="qb-menu" role="menu" style="top: calc(100% + 6px); left: 0;">
                                    {PENS.into_iter().map(|p| {
                                        let active = p.id == cur_pen;
                                        view! {
                                            <button
                                                type="button"
                                                class=if active { "qb-item on" } else { "qb-item" }
                                                on:click=move |_| {
                                                    let first_ink = INK_PRESETS.iter().find(|i| i.pen == p.id).map(|i| i.id.to_string()).unwrap_or_else(|| "bp-blue".to_string());
                                                    update_doc.run((Box::new(move |d| {
                                                        d.settings.pen = p.id;
                                                        d.settings.ink_id = first_ink;
                                                        d.settings.custom_ink = None;
                                                    }), false));
                                                }
                                            >
                                                <Icon kind=p.icon size=14 />
                                                <span>{p.label}</span>
                                            </button>
                                        }
                                    }).collect_view()}
                                    <div class="qb-menu-sep" />
                                    {INK_PRESETS.into_iter().filter(move |i| i.pen == cur_pen).map(|ink| {
                                        let active = ink.id == cur_ink;
                                        view! {
                                            <button
                                                type="button"
                                                class=if active { "qb-item on" } else { "qb-item" }
                                                on:click=move |_| {
                                                    update_doc.run((Box::new(move |d| {
                                                        d.settings.ink_id = ink.id.to_string();
                                                        d.settings.custom_ink = None;
                                                    }), false));
                                                    qb_open.set(None);
                                                }
                                            >
                                                <span style=format!("width:11px;height:11px;border-radius:999px;background:{};display:inline-block;", ink.color) />
                                                <span>{ink.name}</span>
                                            </button>
                                        }
                                    }).collect_view()}
                                </div>
                            }
                        })}
                    </div>

                    // Text Alignment segmented group
                    <div class="qb-group qb-seg hide-sm" role="radiogroup" aria-label="Text alignment">
                        {[
                            (TextAlign::Left, IconKind::AlignLeft, "Align left"),
                            (TextAlign::Center, IconKind::AlignCenter, "Align center"),
                            (TextAlign::Right, IconKind::AlignRight, "Align right"),
                        ]
                        .into_iter()
                        .map(|(al, ic, lbl)| {
                            view! {
                                <button
                                    type="button"
                                    class=move || if doc.get().settings.align == al { "qb-btn on" } else { "qb-btn" }
                                    aria-label=lbl
                                    title=lbl
                                    on:click=move |_| update_doc.run((Box::new(move |d| d.settings.align = al), false))
                                >
                                    <Icon kind=ic size=15 />
                                </button>
                            }
                        })
                        .collect_view()}
                    </div>

                    // Add Diagram Image button
                    <button
                        type="button"
                        class="qb-btn qb-pill hide-sm"
                        disabled=move || doc.get().settings.paper.is_none()
                        title="Place an image or diagram on the active page"
                        on:click=move |_| {
                            if let Some(inp) = diagram_input_ref.get() {
                                inp.click();
                            }
                        }
                    >
                        <Icon kind=IconKind::ImagePlus size=15 />
                        "Diagram"
                    </button>

                    <div class="qb-spacer" style="flex: 1;" />

                    // Undo / Redo / Shuffle / Fullscreen / Help / Reset
                    <div class="qb-group">
                        <button
                            type="button"
                            class="qb-btn"
                            aria-label="Undo"
                            title="Undo (Ctrl+Z)"
                            disabled=move || past.get().is_empty()
                            on:click=move |_| undo.run(())
                        >
                            <Icon kind=IconKind::Undo2 size=15 />
                        </button>
                        <button
                            type="button"
                            class="qb-btn"
                            aria-label="Redo"
                            title="Redo (Ctrl+Y)"
                            disabled=move || future.get().is_empty()
                            on:click=move |_| redo.run(())
                        >
                            <Icon kind=IconKind::Redo2 size=15 />
                        </button>
                        <button
                            type="button"
                            class="qb-btn hide-sm"
                            aria-label="Re-roll handwriting variation"
                            title="Shuffle handwriting seed"
                            on:click=move |_| {
                                let next_seed = ((now_ms() % 999_983) as u32).max(1);
                                update_doc.run((Box::new(move |d| d.settings.seed = next_seed), false));
                            }
                        >
                            <Icon kind=IconKind::Shuffle size=15 />
                        </button>
                        <button
                            type="button"
                            class="qb-btn hide-sm"
                            aria-label="Help"
                            title="Shortcuts & tips"
                            on:click=move |_| help_open.set(true)
                        >
                            <Icon kind=IconKind::CircleHelp size=15 />
                        </button>
                        <button
                            type="button"
                            class="qb-btn hide-sm"
                            aria-label="Toggle fullscreen"
                            title="Toggle fullscreen"
                            on:click=toggle_fullscreen
                        >
                            <Icon kind=if fullscreen.get() { IconKind::Minimize2 } else { IconKind::Maximize2 } size=15 />
                        </button>
                        <button
                            type="button"
                            class="qb-btn"
                            aria-label="Reset assignment"
                            title="Clear text & overrides"
                            on:click=move |_| confirm_reset.set(true)
                        >
                            <Icon kind=IconKind::RotateCcw size=15 />
                        </button>
                    </div>

                    // Quick Export Dropdown + Rename button
                    <div class="qb-group" style="position: relative;">
                        <button
                            type="button"
                            class="btn primary btn-sm"
                            disabled=move || doc.get().settings.paper.is_none() || export_busy.get().is_some()
                            on:click=move |_| {
                                qb_open.update(|cur| *cur = if cur.as_deref() == Some("export") { None } else { Some("export".to_string()) });
                            }
                        >
                            {move || match export_busy.get() {
                                Some(msg) => view! { <><Icon kind=IconKind::Loader2 size=14 class="am-spin" /><span>{msg}</span></> }.into_any(),
                                None => view! { <><Icon kind=IconKind::Download size=14 /><span>"Export"</span><Icon kind=IconKind::ChevronDown size=13 /></> }.into_any(),
                            }}
                        </button>
                        {move || (qb_open.get().as_deref() == Some("export")).then(|| {
                            let pc = page_count.get();
                            view! {
                                <div class="qb-menu" role="menu" style="top: calc(100% + 6px); right: 0; min-width: 210px;">
                                    <button type="button" class="qb-item" on:click=move |_| { qb_open.set(None); run_export.run((ExportFormat::Pdf, false)); }>
                                        <Icon kind=IconKind::FileText size=15 />
                                        <span>{format!("PDF ({pc} {})", if pc == 1 { "page" } else { "pages" })}</span>
                                    </button>
                                    <button type="button" class="qb-item" on:click=move |_| { qb_open.set(None); run_export.run((ExportFormat::Docx, false)); }>
                                        <Icon kind=IconKind::FileText size=15 />
                                        <span>"Word (.docx)"</span>
                                    </button>
                                    <button type="button" class="qb-item" on:click=move |_| { qb_open.set(None); run_export.run((ExportFormat::Jpg, true)); }>
                                        <Icon kind=IconKind::FileImage size=15 />
                                        <span>"Current page (.jpg)"</span>
                                    </button>
                                    <button type="button" class="qb-item" on:click=move |_| { qb_open.set(None); run_export.run((ExportFormat::Png, true)); }>
                                        <Icon kind=IconKind::FileImage size=15 />
                                        <span>"Current page (.png)"</span>
                                    </button>
                                    {(pc > 1).then(|| view! {
                                        <button type="button" class="qb-item" on:click=move |_| { qb_open.set(None); run_export.run((ExportFormat::Zip, false)); }>
                                            <Icon kind=IconKind::FolderArchive size=15 />
                                            <span>{format!("All pages (.zip · {pc})")}</span>
                                        </button>
                                    })}
                                </div>
                            }
                        })}
                    </div>

                    <span class="am-actionbar-icons">
                        <button
                            type="button"
                            class="icon-button"
                            aria-label="Rename assignment"
                            title="Rename assignment"
                            disabled=move || export_busy.get().is_some()
                            on:click=move |_| {
                                rename_draft.set(doc.get_untracked().settings.file_name);
                                rename_open.set(true);
                            }
                        >
                            <Icon kind=IconKind::Pencil size=16 />
                        </button>
                    </span>
                </nav>
            </div>

            // ================================================================
            // Main Split Stage + Settings Sidebar (`.am-body`)
            // ================================================================
            <div
                class="am-body"
                attr:data-mobile-view=move || match mobile_view.get() {
                    MobileView::Edit => "edit",
                    MobileView::Preview => "preview",
                }
            >
                <div class="am-stage">
                    {move || {
                        if !has_paper.get() {
                            // ====================================================
                            // PaperPicker View (`PaperPicker.tsx` 1:1 `.am-picker`)
                            // ====================================================
                            view! {
                                <div class="am-picker">
                                    <div
                                        class="am-upload-hero"
                                        on:dragover=move |ev| ev.prevent_default()
                                        on:drop=move |ev| {
                                            ev.prevent_default();
                                            if let Some(files) = ev.data_transfer().and_then(|dt| dt.files()) {
                                                if let Some(f) = files.get(0) {
                                                    handle_photo_file(f);
                                                }
                                            }
                                        }
                                    >
                                        <span class="am-hero-badge">
                                            <Icon kind=IconKind::Sparkles size=14 />
                                            "Rendered in Rust · 100% in your browser"
                                        </span>
                                        <span class="am-hero-icon" aria-hidden="true">
                                            <Icon kind=IconKind::ImagePlus size=30 />
                                        </span>
                                        <h2>"Upload your page photo"</h2>
                                        <p>"Take a photo of your notebook or any paper. It becomes the canvas for your handwriting — or start from a ready-made page below."</p>
                                        <div class="am-hero-actions">
                                            <button
                                                type="button"
                                                class="btn primary"
                                                on:click=move |_| {
                                                    if let Some(inp) = photo_input_ref.get() {
                                                        inp.click();
                                                    }
                                                }
                                            >
                                                <Icon kind=IconKind::ImagePlus size=16 />
                                                "Select from device"
                                            </button>
                                            <button
                                                type="button"
                                                class="btn secondary"
                                                on:click=move |_| pick_template.run(0)
                                            >
                                                <Icon kind=IconKind::FileText size=16 />
                                                "Start with Classic White"
                                            </button>
                                        </div>
                                        <span class="am-hero-drop">"or drag & drop anywhere"</span>
                                    </div>

                                    <div class="am-templates-head">
                                        <h3>"Real paper photos"</h3>
                                        <span class="am-tip">
                                            <Icon kind=IconKind::Lightbulb size=13 />
                                            <span>"Lines are pre-aligned to the photo"</span>
                                        </span>
                                    </div>
                                    <div class="am-template-grid">
                                        {STOCK_PAPERS.into_iter().map(|sp| {
                                            let id = sp.id.to_string();
                                            view! {
                                                <button
                                                    type="button"
                                                    class="am-template-card"
                                                    on:click=move |_| pick_stock.run(id.clone())
                                                >
                                                    <span class="am-template-thumb">
                                                        <img src=sp.thumb alt="" loading="lazy" />
                                                        <span class="am-template-badge">"Photo"</span>
                                                    </span>
                                                    <span class="am-template-meta">
                                                        <strong>{sp.name}</strong>
                                                        <small>{sp.description}</small>
                                                    </span>
                                                </button>
                                            }
                                        }).collect_view()}
                                    </div>

                                    <div class="am-templates-head">
                                        <h3>"Notebook page templates"</h3>
                                        <span class="am-tip">
                                            <Icon kind=IconKind::Lightbulb size=13 />
                                            <span><strong>"Tip:"</strong>" use Classic White for the cleanest alignment"</span>
                                        </span>
                                    </div>
                                    <div class="am-template-grid">
                                        {PAPER_TEMPLATES.into_iter().map(|t| {
                                            view! {
                                                <button
                                                    type="button"
                                                    class="am-template-card"
                                                    on:click=move |_| pick_template.run(t.id)
                                                >
                                                    <span class="am-template-thumb">
                                                        {move || {
                                                            let ps_key = match doc.with(|d| d.settings.page_size) {
                                                                PageSizeId::A4 => "a4",
                                                                PageSizeId::Letter => "letter",
                                                                PageSizeId::B5 => "b5",
                                                            };
                                                            match template_thumbs.get().get(&format!("{ps_key}|{}", t.id)).cloned() {
                                                                Some(u) => view! { <img src=u alt="" /> }.into_any(),
                                                                None => view! { <span class="am-thumb-loading" /> }.into_any(),
                                                            }
                                                        }}
                                                        {t.recommended.then(|| view! { <span class="am-template-badge">"Best alignment"</span> })}
                                                    </span>
                                                    <span class="am-template-meta">
                                                        <strong>{t.name}</strong>
                                                        <small>{t.description}</small>
                                                    </span>
                                                </button>
                                            }
                                        }).collect_view()}
                                    </div>
                                </div>
                            }.into_any()
                        } else {
                            // ====================================================
                            // Persistent Multi-Page Handwriting Canvas Stage (`.am-pages`)
                            // Decoupled from `doc.get()` so `<canvas>` NEVER unmounts on edits!
                            // ====================================================
                            view! {
                                <div class="am-pages">
                                    <div class="am-stage-bar">
                                        <button type="button" class="am-paper-chip" on:click=move |_| paper_dialog.set(true)>
                                            <Icon kind=IconKind::FileImage size=14 />
                                            {move || doc.with(|d| match &d.settings.paper {
                                                Some(PaperChoice::Photo { .. }) => "Your photo".to_string(),
                                                Some(PaperChoice::Stock { id }) => find_stock_paper(id).map(|p| p.name.to_string()).unwrap_or_else(|| "Paper photo".to_string()),
                                                Some(PaperChoice::Template { template }) => PAPER_TEMPLATES.iter().find(|t| t.id == *template).map(|t| t.name.to_string()).unwrap_or_else(|| "Template".to_string()),
                                                None => "Paper".to_string(),
                                            })}
                                            <span>"Change"</span>
                                        </button>
                                        <div class="am-arrange-bar">
                                            <span class="am-arrange-hint hide-sm">
                                                <Icon kind=IconKind::Move size=13 />
                                                {move || match arrange_mode.get() {
                                                    ArrangeMode::Line => view! { <>"Drag lines · "<kbd>"Shift"</kbd>"+click to group"</> }.into_any(),
                                                    ArrangeMode::Word => view! { <>"Drag words · "<kbd>"Shift"</kbd>"+click to group"</> }.into_any(),
                                                    ArrangeMode::Page => view! { <>"Drag the page text"</> }.into_any(),
                                                }}
                                            </span>
                                            {move || (doc.with(|d| !d.text_offsets.is_empty())).then(|| view! {
                                                <button
                                                    type="button"
                                                    class="am-arrange-reset"
                                                    on:click=move |_| {
                                                        update_doc.run((Box::new(|doc_mut| doc_mut.text_offsets.clear()), false));
                                                        arrange_sel.set((0, Vec::new()));
                                                    }
                                                >
                                                    <Icon kind=IconKind::RotateCcw size=13 />
                                                    "Reset positions"
                                                </button>
                                            })}
                                            <span class="am-status" aria-live="polite">
                                                {move || {
                                                    let pc = page_count.get();
                                                    let (_, _, size_lbl, _, _) = doc.with(|d| d.settings.page_size.dimensions());
                                                    format!("{pc} {} · {size_lbl}", if pc == 1 { "page" } else { "pages" })
                                                }}
                                            </span>
                                        </div>
                                    </div>

                                    {move || doc.with(|d| d.text.trim().is_empty()).then(|| view! {
                                        <p class="am-empty-hint">"Start typing in the panel to see your handwriting appear."</p>
                                    })}

                                    <For
                                        each=move || 0..page_count.get()
                                        key=|idx| *idx
                                        children=move |pg_idx| {
                                            view! {
                                                <HandwritingPageArticle
                                                    page_index=pg_idx
                                                    page_count=page_count
                                                    page_w=page_w_sig
                                                    page_h=page_h_sig
                                                    doc=doc
                                                    composed=composed
                                                    font_ready_tick=font_ready_tick
                                                    custom_fonts=custom_fonts
                                                    doc_photo=doc_photo
                                                    page_images=page_images
                                                    diagram_images=diagram_images
                                                    tinted_diagrams=tinted_diagrams
                                                    active_page=active_page
                                                    active_guide=active_guide
                                                    arrange_mode=arrange_mode
                                                    arrange_sel=arrange_sel
                                                    selected_diagram=selected_diagram
                                                    on_customize=Callback::new(move |_| layout_dialog_page.set(Some(pg_idx)))
                                                    on_adjust=Callback::new(move |_| {
                                                        active_page.set(pg_idx);
                                                        adjust_dialog_page.set(Some(pg_idx));
                                                    })
                                                    on_change_paper=Callback::new(move |_| {
                                                        active_page.set(pg_idx);
                                                        page_paper_dialog.set(Some(pg_idx));
                                                    })
                                                    on_download_jpg=Callback::new(move |_| {
                                                        active_page.set(pg_idx);
                                                        run_export.run((ExportFormat::Jpg, true));
                                                    })
                                                    update_doc=update_doc
                                                />
                                            }
                                        }
                                    />
                                </div>
                            }.into_any()
                        }
                    }}
                </div>

                // ============================================================
                // Right Settings Sidebar (`aside.am-sidebar` — all 8 panels)
                // ============================================================
                <aside class="am-sidebar" aria-label="Handwriting settings">
                    // 1. Write & edit text (`TextPanel.tsx`)
                    <AmSection title="Write & edit text" default_open=true>
                        <textarea
                            node_ref=textarea_ref
                            class="am-textarea"
                            prop:value=move || doc.get().text
                            placeholder="Type or paste anything — ChatGPT answers, Markdown, LaTeX ($x^2$, \\frac{1}{2}, \\sqrt{x}), tables or code…"
                            aria-label="Assignment text"
                            spellcheck="true"
                            on:input=move |ev| {
                                let val = event_target_value(&ev);
                                update_doc.run((Box::new(move |d| d.text = val), true));
                            }
                            on:paste=move |ev: web_sys::Event| {
                                let Some(ev) = ev.dyn_ref::<web_sys::ClipboardEvent>() else { return };
                                let s = doc.get_untracked().settings;
                                if !s.markdown && !s.latex {
                                    return;
                                }
                                let Some(dt) = ev.clipboard_data() else { return };
                                let Ok(html) = dt.get_data("text/html") else { return };
                                if html.is_empty() || !should_convert_html(&html) {
                                    return;
                                }
                                let converted = html_to_assignment_text(&html, s.latex);
                                if converted.is_empty() {
                                    return;
                                }
                                ev.prevent_default();
                                insert_at_textarea_cursor(converted);
                            }
                        />
                        <div class="am-text-stats" aria-live="polite">
                            <span>
                                {move || {
                                    let t = doc.get().text;
                                    let words = if t.trim().is_empty() { 0 } else { t.split_whitespace().count() };
                                    format!("{words} words")
                                }}
                            </span>
                            <span>{move || format!("{} chars", doc.get().text.chars().count())}</span>
                            <span>
                                {move || {
                                    let p = page_count.get();
                                    format!("{p} {}", if p == 1 { "page" } else { "pages" })
                                }}
                            </span>
                        </div>
                        <div class="am-chip-row">
                            <button
                                type="button"
                                class="btn quiet btn-sm"
                                on:click=move |_| {
                                    insert_at_textarea_cursor("\n\\newpage\n".to_string());
                                }
                            >
                                <Icon kind=IconKind::SeparatorHorizontal size=14 />
                                "Page break"
                            </button>
                            <button
                                type="button"
                                class="btn quiet btn-sm"
                                on:click=move |_| {
                                    if let Some(inp) = txt_input_ref.get() {
                                        inp.click();
                                    }
                                }
                            >
                                <Icon kind=IconKind::FileUp size=14 />
                                "Import .txt"
                            </button>
                            <button
                                type="button"
                                class="btn quiet btn-sm"
                                on:click=move |_| {
                                    update_doc.run((Box::new(|d| d.text = SAMPLE_TEXT.to_string()), false));
                                }
                            >
                                <Icon kind=IconKind::BookOpen size=14 />
                                "Sample"
                            </button>
                            <button
                                type="button"
                                class="btn danger btn-sm"
                                disabled=move || doc.get().text.is_empty()
                                on:click=move |_| {
                                    update_doc.run((Box::new(|d| d.text.clear()), false));
                                }
                            >
                                <Icon kind=IconKind::Eraser size=14 />
                                "Clear"
                            </button>
                        </div>
                        <AmToggle
                            checked=Signal::derive(move || doc.get().settings.latex)
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.latex = v), false)))
                            label="Math & LaTeX"
                            description="$…$, \\[…\\], \\frac, \\sqrt, x^2, matrices, cases, Greek letters"
                        />
                        <AmToggle
                            checked=Signal::derive(move || doc.get().settings.markdown)
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.markdown = v), false)))
                            label="Smart Markdown & paste cleanup"
                            description="Headings, bold/italic, lists, code, quotes — paste straight from ChatGPT"
                        />
                    </AmSection>

                    // 2. Auto mistakes (`MistakePanel.tsx`)
                    <section class=move || if mistake_open.get() { "am-section am-mistake" } else { "am-section am-mistake collapsed" }>
                        <div class="am-mistake-head">
                            <span class="am-mistake-icon" aria-hidden="true">
                                <Icon kind=IconKind::PenLine size=16 />
                            </span>
                            <div>
                                <h3>
                                    "Auto mistakes "
                                    <span class="am-pill">
                                        {move || {
                                            let s = doc.get().settings;
                                            format!("{}%", if s.auto_mistake { s.mistake_rate } else { 0.0 })
                                        }}
                                    </span>
                                </h3>
                                <p>
                                    {move || {
                                        let s = doc.get().settings;
                                        let mc = composed.with(|c| c.mistake_counts);
                                        let tot = mc.cross_out + mc.caret + mc.overwrite;
                                        if s.auto_mistake {
                                            format!("{tot} {} in this document", if tot == 1 { "correction" } else { "corrections" })
                                        } else {
                                            "Human typos & crossed-out words".to_string()
                                        }
                                    }}
                                </p>
                            </div>
                            <button
                                type="button"
                                role="switch"
                                aria-checked=move || doc.get().settings.auto_mistake.to_string()
                                aria-label="Auto mistakes"
                                class=move || if doc.get().settings.auto_mistake { "am-switch warm on" } else { "am-switch warm" }
                                on:click=move |_| {
                                    update_doc.run((Box::new(|d| d.settings.auto_mistake = !d.settings.auto_mistake), false));
                                }
                            >
                                <span />
                            </button>
                            <button
                                type="button"
                                class="am-section-toggle"
                                aria-expanded=move || mistake_open.get().to_string()
                                on:click=move |_| mistake_open.update(|o| *o = !*o)
                            >
                                <Icon kind=IconKind::ChevronDown size=16 />
                            </button>
                        </div>
                        {move || mistake_open.get().then(|| {
                            let s = doc.get().settings;
                            let mc = composed.with(|c| c.mistake_counts);
                            if !s.auto_mistake {
                                return view! {
                                    <div class="am-section-body">
                                        <button
                                            type="button"
                                            class="btn secondary btn-sm am-full"
                                            on:click=move |_| {
                                                update_doc.run((Box::new(|d| {
                                                    d.settings.auto_mistake = true;
                                                    if d.settings.mistake_rate <= 0.0 {
                                                        d.settings.mistake_rate = 1.0;
                                                    }
                                                }), false));
                                            }
                                        >
                                            "Turn on realistic mistakes"
                                        </button>
                                    </div>
                                }.into_any();
                            }
                            let cur_rate = s.mistake_rate;
                            let enabled_cnt = (s.mistake_kinds.cross_out as u8) + (s.mistake_kinds.caret as u8) + (s.mistake_kinds.overwrite as u8);
                            view! {
                                <div class="am-section-body">
                                    <div class="am-rate-grid" role="radiogroup" aria-label="Mistake frequency presets">
                                        {[(0.0, "Off", None), (1.0, "1%", Some("Light")), (2.0, "2%", None), (3.0, "3%", None), (5.0, "5%", Some("Heavy"))]
                                            .into_iter()
                                            .map(|(val, lbl, sub)| {
                                                let active = (cur_rate - val).abs() < 0.05;
                                                view! {
                                                    <button
                                                        type="button"
                                                        role="radio"
                                                        aria-checked=active.to_string()
                                                        class=if active { "active" } else { "" }
                                                        on:click=move |_| {
                                                            update_doc.run((Box::new(move |d| {
                                                                if val <= 0.0 {
                                                                    d.settings.auto_mistake = false;
                                                                } else {
                                                                    d.settings.auto_mistake = true;
                                                                    d.settings.mistake_rate = val;
                                                                }
                                                            }), false));
                                                        }
                                                    >
                                                        <strong>{lbl}</strong>
                                                        {sub.map(|sb| view! { <small>{sb}</small> })}
                                                    </button>
                                                }
                                            })
                                            .collect_view()}
                                    </div>

                                    <AmSlider
                                        label="Fine-tune frequency"
                                        value=Signal::derive(move || doc.get().settings.mistake_rate)
                                        min=0.5
                                        max=5.0
                                        step=0.5
                                        decimals=1
                                        suffix="%"
                                        stepper=true
                                        on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.mistake_rate = v), true)))
                                    />

                                    <p class="am-label">"Mistake types"</p>
                                    <ul class="am-kind-list">
                                        {[
                                            ("crossOut", "Cross-outs", "Wrong word struck through, then rewritten", s.mistake_kinds.cross_out, mc.cross_out),
                                            ("caret", "Inserted letters", "Forgotten letter added above with a ^", s.mistake_kinds.caret, mc.caret),
                                            ("overwrite", "Overwrites", "Letter traced over to correct it", s.mistake_kinds.overwrite, mc.overwrite),
                                        ]
                                        .into_iter()
                                        .map(|(id, lbl, hint, is_on, cnt)| {
                                            let locked = is_on && enabled_cnt <= 1;
                                            view! {
                                                <li>
                                                    <button
                                                        type="button"
                                                        role="checkbox"
                                                        aria-checked=is_on.to_string()
                                                        class=if is_on { "am-kind on" } else { "am-kind" }
                                                        on:click=move |_| {
                                                            if locked {
                                                                return;
                                                            }
                                                            update_doc.run((Box::new(move |d| match id {
                                                                "crossOut" => d.settings.mistake_kinds.cross_out = !d.settings.mistake_kinds.cross_out,
                                                                "caret" => d.settings.mistake_kinds.caret = !d.settings.mistake_kinds.caret,
                                                                _ => d.settings.mistake_kinds.overwrite = !d.settings.mistake_kinds.overwrite,
                                                            }), false));
                                                        }
                                                    >
                                                        <span class="am-kind-check" aria-hidden="true" />
                                                        <span class="am-kind-text">
                                                            <strong>{lbl}</strong>
                                                            <small>{hint}</small>
                                                        </span>
                                                        {is_on.then(|| view! { <span class="am-kind-count">{cnt}</span> })}
                                                    </button>
                                                </li>
                                            }
                                        })
                                        .collect_view()}
                                    </ul>

                                    {s.mistake_kinds.cross_out.then(|| view! {
                                        <p class="am-label">"Cross-out pen style"</p>
                                        <div class="am-cross-grid" role="radiogroup" aria-label="Cross-out pen style">
                                            {[
                                                (CrossStyle::Mixed, "Mixed", "≈"),
                                                (CrossStyle::Single, "Single", "—"),
                                                (CrossStyle::Double, "Double", "═"),
                                                (CrossStyle::Wavy, "Wavy", "〰"),
                                                (CrossStyle::Scribble, "Scribble", "#"),
                                            ]
                                            .into_iter()
                                            .map(|(st, lbl, gl)| {
                                                let active = s.cross_style == st;
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=if active { "active" } else { "" }
                                                        on:click=move |_| update_doc.run((Box::new(move |d| d.settings.cross_style = st), false))
                                                    >
                                                        <span aria-hidden="true">{gl}</span>
                                                        {lbl}
                                                    </button>
                                                }
                                            })
                                            .collect_view()}
                                        </div>
                                    })}

                                    <div class="am-mistake-actions">
                                        <button
                                            type="button"
                                            class="am-off-btn"
                                            on:click=move |_| {
                                                let ns = ((now_ms() % 999_979) as u32).max(1);
                                                update_doc.run((Box::new(move |d| d.settings.mistake_seed = ns), false));
                                            }
                                        >
                                            <Icon kind=IconKind::Shuffle size=14 />
                                            "New mistakes"
                                        </button>
                                        <button
                                            type="button"
                                            class="am-off-btn"
                                            on:click=move |_| update_doc.run((Box::new(|d| d.settings.auto_mistake = false), false))
                                        >
                                            <Icon kind=IconKind::Ban size=14 />
                                            "Turn off"
                                        </button>
                                    </div>
                                </div>
                            }.into_any()
                        })}
                    </section>

                    // 3. Handwriting font (`FontPanel.tsx`)
                    <AmSection title="Handwriting font" default_open=true badge_text="68+ styles">
                        {move || {
                            let s = doc.get().settings;
                            let cf = custom_fonts.get();
                            let font_a = find_font(&s.font_family, &cf);
                            let font_b = find_font(&s.font_family_b, &cf);

                            let render_slot = move |slot: FontSlot, f: HandwritingFont| {
                                let is_open = browsing_slot.get() == Some(slot);
                                let q = font_query.get().trim().to_lowercase();
                                let flt = font_filter.get();
                                let mut all = cf.clone();
                                all.extend(builtin_fonts());
                                let filtered: Vec<HandwritingFont> = all
                                    .into_iter()
                                    .filter(|item| {
                                        let cat_ok = match flt.as_str() {
                                            "custom" => item.custom,
                                            "cursive" => item.category == FontCategory::Cursive,
                                            "print" => item.category == FontCategory::Print,
                                            "world" => item.category == FontCategory::World,
                                            _ => true,
                                        };
                                        cat_ok
                                            && (q.is_empty()
                                                || item.label.to_lowercase().contains(&q)
                                                || item.family.to_lowercase().contains(&q))
                                    })
                                    .collect();
                                let selected_family = f.family.clone();

                                view! {
                                    <div class="am-font-current">
                                        <button
                                            type="button"
                                            class="am-font-trigger"
                                            aria-expanded=is_open.to_string()
                                            on:click=move |_| browsing_slot.update(|cur| *cur = if *cur == Some(slot) { None } else { Some(slot) })
                                        >
                                            <span
                                                class="am-font-sample"
                                                style=format!("font-family: \"{}\", cursive; font-size: {:.1}px;", f.family, 24.0 * f.size_adjust)
                                            >
                                                "Handwriting"
                                            </span>
                                            <span class="am-font-name">
                                                {f.label.clone()}
                                                <small>{if f.custom { "Uploaded font" } else { f.category.label() }}</small>
                                            </span>
                                            <Icon kind=IconKind::ChevronDown size=16 />
                                        </button>
                                        {is_open.then(|| view! {
                                            <div class="am-font-browser">
                                                <div class="am-search">
                                                    <Icon kind=IconKind::Search size=14 />
                                                    <input
                                                        prop:value=move || font_query.get()
                                                        placeholder="Search handwriting fonts…"
                                                        aria-label="Search fonts"
                                                        on:input=move |ev| font_query.set(event_target_value(&ev))
                                                    />
                                                </div>
                                                <div class="am-seg" role="radiogroup" aria-label="Font category">
                                                    {{
                                                        let mut tabs = vec![("all", "All"), ("cursive", "Cursive"), ("print", "Print"), ("world", "World")];
                                                        if !cf.is_empty() {
                                                            tabs.push(("custom", "Mine"));
                                                        }
                                                        tabs
                                                    }
                                                        .into_iter()
                                                        .map(|(k, lbl)| {
                                                            let active = font_filter.get() == k;
                                                            view! {
                                                                <button
                                                                    type="button"
                                                                    class=if active { "active" } else { "" }
                                                                    on:click=move |_| font_filter.set(k.to_string())
                                                                >
                                                                    {lbl}
                                                                </button>
                                                            }
                                                        })
                                                        .collect_view()}
                                                </div>
                                                <ul class="am-font-list" role="listbox" aria-label="Handwriting fonts">
                                                    {filtered.into_iter().map(|item| {
                                                        let active = item.family == selected_family;
                                                        let fam = item.family.clone();
                                                        let sample = if item.scripts.map(|sc| sc.contains("Devanagari")).unwrap_or(false) {
                                                            "नमस्ते Hello"
                                                        } else if item.scripts.map(|sc| sc.contains("Cyrillic")).unwrap_or(false) {
                                                            "Привет Hello"
                                                        } else {
                                                            "The quick fox"
                                                        };
                                                        view! {
                                                            <li>
                                                                <button
                                                                    type="button"
                                                                    role="option"
                                                                    aria-selected=active.to_string()
                                                                    class=if active { "active" } else { "" }
                                                                    on:click=move |_| {
                                                                        let chosen = fam.clone();
                                                                        update_doc.run((Box::new(move |d| {
                                                                            if slot == FontSlot::A {
                                                                                d.settings.font_family = chosen;
                                                                            } else {
                                                                                d.settings.font_family_b = chosen;
                                                                            }
                                                                        }), false));
                                                                        browsing_slot.set(None);
                                                                    }
                                                                >
                                                                    <span
                                                                        class="am-font-sample"
                                                                        style=format!("font-family: \"{}\", cursive; font-size: {:.1}px;", item.family, 20.0 * item.size_adjust)
                                                                    >
                                                                        {sample}
                                                                    </span>
                                                                    <span class="am-font-name">
                                                                        {item.label}
                                                                        {item.scripts.map(|sc| view! { <small>{sc}</small> })}
                                                                    </span>
                                                                </button>
                                                            </li>
                                                        }
                                                    }).collect_view()}
                                                </ul>
                                            </div>
                                        })}
                                    </div>
                                }
                            };

                            let render_sources = move |slot: FontSlot, compact: bool| {
                                let btns = view! {
                                    <>
                                        <button
                                            type="button"
                                            class="btn secondary btn-sm am-full"
                                            on:click=move |_| {
                                                font_upload_slot.set(slot);
                                                if let Some(inp) = font_input_ref.get() {
                                                    inp.click();
                                                }
                                            }
                                        >
                                            <Icon kind=IconKind::Upload size=14 />
                                            {if compact { "Upload font" } else { "Upload your handwriting (.ttf / .otf)" }}
                                        </button>
                                        <button
                                            type="button"
                                            class="btn secondary btn-sm am-full"
                                            on:click=move |_| sample_font_slot.set(Some(slot))
                                        >
                                            <Icon kind=IconKind::WandSparkles size=14 />
                                            {if compact { "From sample" } else { "Make a font from a handwriting sample" }}
                                        </button>
                                    </>
                                };
                                if compact {
                                    view! { <div class="am-font-sources" style="margin-top: 8px;">{btns}</div> }.into_any()
                                } else {
                                    view! { <div style="display:grid;gap:6px;margin-top:8px;">{btns}</div> }.into_any()
                                }
                            };

                            view! {
                                <div>
                                    {if s.combine_fonts {
                                        view! {
                                            <div class="am-font-slot">
                                                <span class="am-font-slot-title">"First font"</span>
                                                {render_slot(FontSlot::A, font_a)}
                                                {render_sources(FontSlot::A, true)}
                                            </div>
                                        }.into_any()
                                    } else {
                                        view! {
                                            <>
                                                {render_slot(FontSlot::A, font_a)}
                                                {render_sources(FontSlot::A, false)}
                                            </>
                                        }.into_any()
                                    }}
                                    <AmToggle
                                        checked=Signal::derive(move || doc.get().settings.combine_fonts)
                                        on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.combine_fonts = v), false)))
                                        label="Combine two fonts"
                                        description="Blends glyphs from two fonts for an ultra-natural look"
                                    />
                                    {s.combine_fonts.then(|| view! {
                                        <div class="am-font-slot" style="margin-top: 8px;">
                                            <span class="am-font-slot-title">"Second font"</span>
                                            {render_slot(FontSlot::B, font_b)}
                                            {render_sources(FontSlot::B, true)}
                                            <AmSlider
                                                label="Second font share"
                                                value=Signal::derive(move || doc.get().settings.font_mix * 100.0)
                                                min=5.0
                                                max=95.0
                                                step=5.0
                                                suffix="%"
                                                default_value=35.0
                                                on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.font_mix = v / 100.0), true)))
                                            />
                                        </div>
                                    })}
                                </div>
                            }
                        }}
                    </AmSection>

                    // 4. Pen & ink (`PenPanel.tsx`)
                    <AmSection title="Pen & ink" default_open=true>
                        <div class="am-pen-grid" role="radiogroup" aria-label="Pen type">
                            {PENS.into_iter().map(|p| {
                                view! {
                                    <button
                                        type="button"
                                        role="radio"
                                        aria-checked=move || (doc.get().settings.pen == p.id).to_string()
                                        class=move || if doc.get().settings.pen == p.id { "active" } else { "" }
                                        on:click=move |_| {
                                            let first_ink = INK_PRESETS.iter().find(|i| i.pen == p.id).map(|i| i.id.to_string()).unwrap_or_else(|| "bp-blue".to_string());
                                            update_doc.run((Box::new(move |d| {
                                                d.settings.pen = p.id;
                                                d.settings.ink_id = first_ink;
                                                d.settings.custom_ink = None;
                                            }), false));
                                        }
                                    >
                                        <Icon kind=p.icon size=16 />
                                        {p.label}
                                    </button>
                                }
                            }).collect_view()}
                        </div>
                        <div class="am-pen-card">
                            <div>
                                <strong>{move || pen_spec(doc.get().settings.pen).label}</strong>
                                <span class="am-badge">{move || pen_spec(doc.get().settings.pen).tag}</span>
                            </div>
                            <p>{move || pen_spec(doc.get().settings.pen).description}</p>
                        </div>
                        <ul class="am-ink-list" role="listbox" aria-label="Ink colour">
                            {move || {
                                let s = doc.get().settings;
                                INK_PRESETS
                                    .into_iter()
                                    .filter(|i| i.pen == s.pen)
                                    .map(|ink| {
                                        let active = s.custom_ink.is_none() && s.ink_id == ink.id;
                                        view! {
                                            <li>
                                                <button
                                                    type="button"
                                                    role="option"
                                                    aria-selected=active.to_string()
                                                    class=if active { "active" } else { "" }
                                                    on:click=move |_| {
                                                        update_doc.run((Box::new(move |d| {
                                                            d.settings.ink_id = ink.id.to_string();
                                                            d.settings.custom_ink = None;
                                                        }), false));
                                                    }
                                                >
                                                    <span class="am-swatch" style=format!("background: {};", ink.color) aria-hidden="true">
                                                        {active.then(|| view! { <Icon kind=IconKind::Check size=12 /> })}
                                                    </span>
                                                    <span class="am-ink-text">
                                                        <strong>{ink.name}</strong>
                                                        <small>{ink.description}</small>
                                                    </span>
                                                </button>
                                            </li>
                                        }
                                    })
                                    .collect_view()
                            }}
                        </ul>
                        <label class="am-color-row">
                            <span>"Custom ink colour"</span>
                            <input
                                type="color"
                                prop:value=move || doc.get().settings.ink_color()
                                on:input=move |ev| {
                                    let c = event_target_value(&ev);
                                    update_doc.run((Box::new(move |d| d.settings.custom_ink = Some(c)), true));
                                }
                            />
                        </label>
                    </AmSection>

                    // 5. Text style (`StylePanel.tsx`)
                    <AmSection title="Text style" default_open=false>
                        <AmSlider
                            label="Font size"
                            value=Signal::derive(move || doc.get().settings.font_size)
                            min=14.0
                            max=96.0
                            default_value=38.0
                            stepper=true
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.font_size = v), true)))
                        />
                        <AmSlider
                            label="Letter spacing"
                            value=Signal::derive(move || doc.get().settings.letter_spacing)
                            min=-6.0
                            max=16.0
                            step=0.5
                            decimals=1
                            suffix="px"
                            default_value=0.0
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.letter_spacing = v), true)))
                        />
                        <AmSlider
                            label="Word spacing"
                            value=Signal::derive(move || doc.get().settings.word_spacing)
                            min=-12.0
                            max=48.0
                            suffix="px"
                            default_value=0.0
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.word_spacing = v), true)))
                        />
                        <AmSlider
                            label="Ink opacity"
                            value=Signal::derive(move || doc.get().settings.ink_opacity)
                            min=0.3
                            max=1.0
                            step=0.02
                            decimals=2
                            default_value=0.88
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.ink_opacity = v), true)))
                        />

                        <p class="am-label">"Text alignment"</p>
                        <div class="am-seg" role="radiogroup" aria-label="Text alignment">
                            {[
                                (TextAlign::Left, IconKind::AlignLeft, "Left"),
                                (TextAlign::Center, IconKind::AlignCenter, "Center"),
                                (TextAlign::Right, IconKind::AlignRight, "Right"),
                                (TextAlign::Justify, IconKind::AlignJustify, "Justify"),
                            ]
                            .into_iter()
                            .map(|(al, ic, lbl)| {
                                view! {
                                    <button
                                        type="button"
                                        class=move || if doc.get().settings.align == al { "active" } else { "" }
                                        title=lbl
                                        on:click=move |_| update_doc.run((Box::new(move |d| d.settings.align = al), false))
                                    >
                                        <Icon kind=ic size=15 />
                                    </button>
                                }
                            })
                            .collect_view()}
                        </div>

                        <p class="am-label">"Natural variation"</p>
                        <div class="am-chip-row">
                            <button
                                type="button"
                                class=move || if (doc.get().settings.char_variance - 0.2).abs() < 0.02 { "am-chip-btn active" } else { "am-chip-btn" }
                                on:click=move |_| update_doc.run((Box::new(|d| {
                                    d.settings.char_variance = 0.2;
                                    d.settings.size_variance = 0.2;
                                    d.settings.baseline_wobble = 0.6;
                                    d.settings.line_slope = 0.1;
                                    d.settings.ink_variance = 0.2;
                                    d.settings.margin_jitter = 3.0;
                                }), false))
                            >
                                "Neat"
                            </button>
                            <button
                                type="button"
                                class=move || if (doc.get().settings.char_variance - 0.45).abs() < 0.02 { "am-chip-btn active" } else { "am-chip-btn" }
                                on:click=move |_| update_doc.run((Box::new(|d| {
                                    d.settings.char_variance = 0.45;
                                    d.settings.size_variance = 0.4;
                                    d.settings.baseline_wobble = 1.6;
                                    d.settings.line_slope = 0.35;
                                    d.settings.ink_variance = 0.35;
                                    d.settings.margin_jitter = 8.0;
                                }), false))
                            >
                                "Natural"
                            </button>
                            <button
                                type="button"
                                class=move || if (doc.get().settings.char_variance - 0.85).abs() < 0.02 { "am-chip-btn active" } else { "am-chip-btn" }
                                on:click=move |_| update_doc.run((Box::new(|d| {
                                    d.settings.char_variance = 0.85;
                                    d.settings.size_variance = 0.75;
                                    d.settings.baseline_wobble = 3.2;
                                    d.settings.line_slope = 0.9;
                                    d.settings.ink_variance = 0.55;
                                    d.settings.margin_jitter = 18.0;
                                }), false))
                            >
                                "Rushed"
                            </button>
                            <button
                                type="button"
                                class="am-chip-btn"
                                on:click=move |_| {
                                    let ns = ((now_ms() % 999_983) as u32).max(1);
                                    update_doc.run((Box::new(move |d| d.settings.seed = ns), false));
                                }
                            >
                                <Icon kind=IconKind::Shuffle size=13 />
                                "Re-roll"
                            </button>
                        </div>

                        <AmSlider
                            label="Character variance"
                            value=Signal::derive(move || doc.get().settings.char_variance * 100.0)
                            min=0.0
                            max=100.0
                            step=5.0
                            suffix="%"
                            default_value=45.0
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.char_variance = v / 100.0), true)))
                        />
                        <AmSlider
                            label="Size variance"
                            value=Signal::derive(move || doc.get().settings.size_variance * 100.0)
                            min=0.0
                            max=100.0
                            step=5.0
                            suffix="%"
                            default_value=40.0
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.size_variance = v / 100.0), true)))
                        />
                        <AmSlider
                            label="Baseline wobble"
                            value=Signal::derive(move || doc.get().settings.baseline_wobble)
                            min=0.0
                            max=6.0
                            step=0.2
                            decimals=1
                            suffix="px"
                            default_value=1.6
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.baseline_wobble = v), true)))
                        />
                        <AmSlider
                            label="Tilt / rotation"
                            value=Signal::derive(move || doc.get().settings.tilt)
                            min=-12.0
                            max=12.0
                            step=0.5
                            decimals=1
                            suffix="°"
                            default_value=0.0
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.tilt = v), true)))
                        />
                        <AmSlider
                            label="Line slope"
                            value=Signal::derive(move || doc.get().settings.line_slope)
                            min=0.0
                            max=2.0
                            step=0.05
                            decimals=2
                            suffix="°"
                            default_value=0.35
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.line_slope = v), true)))
                        />
                        <AmSlider
                            label="Pen pressure variance"
                            value=Signal::derive(move || doc.get().settings.ink_variance * 100.0)
                            min=0.0
                            max=100.0
                            step=5.0
                            suffix="%"
                            default_value=35.0
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.ink_variance = v / 100.0), true)))
                        />
                        <AmSlider
                            label="Margin drift"
                            value=Signal::derive(move || doc.get().settings.margin_jitter)
                            min=0.0
                            max=30.0
                            suffix="px"
                            default_value=8.0
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.margin_jitter = v), true)))
                        />
                    </AmSection>

                    // 6. Default page layout (`LayoutPanel.tsx`)
                    <AmSection title="Default page layout" default_open=false badge_text="Live preview">
                        <p class="am-help">"Drag any slider to preview margins and line spacing live on the page."</p>
                        <AmToggle
                            checked=Signal::derive(move || doc.get().settings.snap_to_lines)
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.snap_to_lines = v), false)))
                            label="Write within the lines"
                            description="Keep baselines aligned with ruled and grid templates automatically"
                        />
                        <div class="am-pnum-card">
                            <div class="am-pnum-head">
                                <span class="am-label">"Page looks · all pages"</span>
                            </div>
                            <div class="am-chip-row">
                                <button
                                    type="button"
                                    class="am-chip-btn"
                                    on:click=move |_| {
                                        let vs = ((now_ms() % 999_999_999) as u32).max(1);
                                        update_doc.run((Box::new(move |d| {
                                            if d.settings.variation == VariationStrength::Off {
                                                d.settings.variation = VariationStrength::Natural;
                                            }
                                            d.settings.variation_seed = vs;
                                            d.page_variation.clear();
                                        }), false));
                                    }
                                >
                                    <Icon kind=IconKind::Dices size=13 />
                                    "Re-roll all pages"
                                </button>
                                <button
                                    type="button"
                                    class=move || {
                                        let d = doc.get();
                                        if d.settings.variation == VariationStrength::Off || (d.settings.variation_seed == 0 && d.page_variation.is_empty()) {
                                            "am-chip-btn active"
                                        } else {
                                            "am-chip-btn"
                                        }
                                    }
                                    on:click=move |_| {
                                        update_doc.run((Box::new(|d| {
                                            d.settings.variation_seed = 0;
                                            d.page_variation.clear();
                                        }), false));
                                    }
                                >
                                    <Icon kind=IconKind::Ban size=13 />
                                    "No variation"
                                </button>
                            </div>
                        </div>

                        <p class="am-label">"Page size"</p>
                        <div class="am-seg" role="radiogroup" aria-label="Page size">
                            {[PageSizeId::A4, PageSizeId::Letter, PageSizeId::B5].into_iter().map(|ps| {
                                let (_, _, lbl, _, _) = ps.dimensions();
                                view! {
                                    <button
                                        type="button"
                                        class=move || if doc.get().settings.page_size == ps { "active" } else { "" }
                                        on:click=move |_| update_doc.run((Box::new(move |d| d.settings.page_size = ps), false))
                                    >
                                        {lbl}
                                    </button>
                                }
                            }).collect_view()}
                        </div>

                        <p class="am-label">"Ruling presets"</p>
                        <div class="am-chip-row">
                            {[("College ruled", 52.0, 38.0), ("Wide ruled", 64.0, 46.0), ("Narrow", 42.0, 31.0)]
                                .into_iter()
                                .map(|(lbl, lh, fs)| {
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if (doc.get().settings.layout.line_height - lh).abs() < 0.5 { "am-chip-btn active" } else { "am-chip-btn" }
                                            on:click=move |_| update_doc.run((Box::new(move |d| {
                                                d.settings.layout.line_height = lh;
                                                d.settings.font_size = fs;
                                            }), false))
                                        >
                                            {lbl}
                                        </button>
                                    }
                                })
                                .collect_view()}
                        </div>

                        <AmSlider
                            label="Left margin"
                            value=Signal::derive(move || doc.get().settings.layout.margin_left)
                            min=0.0
                            max=420.0
                            suffix="px"
                            default_value=150.0
                            stepper=true
                            on_drag=Callback::new(move |dr: bool| active_guide.set(dr.then_some(ActiveGuide::MarginLeft)))
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.layout.margin_left = v), true)))
                        />
                        <AmSlider
                            label="Right margin"
                            value=Signal::derive(move || doc.get().settings.layout.margin_right)
                            min=0.0
                            max=320.0
                            suffix="px"
                            default_value=70.0
                            stepper=true
                            on_drag=Callback::new(move |dr: bool| active_guide.set(dr.then_some(ActiveGuide::MarginRight)))
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.layout.margin_right = v), true)))
                        />
                        <AmSlider
                            label="First line (top)"
                            value=Signal::derive(move || doc.get().settings.layout.margin_top)
                            min=20.0
                            max=900.0
                            suffix="px"
                            default_value=176.0
                            stepper=true
                            on_drag=Callback::new(move |dr: bool| active_guide.set(dr.then_some(ActiveGuide::MarginTop)))
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.layout.margin_top = v), true)))
                        />
                        <AmSlider
                            label="Bottom margin"
                            value=Signal::derive(move || doc.get().settings.layout.margin_bottom)
                            min=20.0
                            max=900.0
                            suffix="px"
                            default_value=90.0
                            stepper=true
                            on_drag=Callback::new(move |dr: bool| active_guide.set(dr.then_some(ActiveGuide::MarginBottom)))
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.layout.margin_bottom = v), true)))
                        />
                        <AmSlider
                            label="Line height"
                            value=Signal::derive(move || doc.get().settings.layout.line_height)
                            min=16.0
                            max=240.0
                            step=0.5
                            decimals=1
                            suffix="px"
                            default_value=52.0
                            stepper=true
                            on_drag=Callback::new(move |dr: bool| active_guide.set(dr.then_some(ActiveGuide::LineHeight)))
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.layout.line_height = v), true)))
                        />
                        <AmSlider
                            label="Paragraph indent"
                            value=Signal::derive(move || doc.get().settings.paragraph_indent)
                            min=0.0
                            max=180.0
                            suffix="px"
                            default_value=0.0
                            on_drag=Callback::new(move |dr: bool| active_guide.set(dr.then_some(ActiveGuide::ParagraphIndent)))
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.paragraph_indent = v), true)))
                        />
                        <AmToggle
                            checked=Signal::derive(move || doc.get().settings.show_guides)
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.show_guides = v), false)))
                            label="Show alignment guides"
                            description="Draws blue margin & baseline guides on the preview canvas"
                        />
                    </AmSection>

                    // 7. Realism (`RealismPanel.tsx`)
                    <AmSection title="Realism" default_open=false>
                        <div class="am-pnum-card">
                            <div class="am-pnum-head">
                                <span class="am-label">"Page variations"</span>
                                {move || (doc.get().settings.variation != VariationStrength::Off).then(|| view! {
                                    <button
                                        type="button"
                                        class="am-pnum-reset"
                                        on:click=move |_| {
                                            let vs = ((now_ms() % 999_999_999) as u32).max(1);
                                            update_doc.run((Box::new(move |d| d.settings.variation_seed = vs), false));
                                        }
                                    >
                                        <Icon kind=IconKind::Dices size=11 />
                                        "Re-roll"
                                    </button>
                                })}
                            </div>
                            <div class="am-seg" role="radiogroup" aria-label="Page variations">
                                {[
                                    (VariationStrength::Off, "Off"),
                                    (VariationStrength::Subtle, "Subtle"),
                                    (VariationStrength::Natural, "Natural"),
                                    (VariationStrength::Strong, "Strong"),
                                ]
                                .into_iter()
                                .map(|(vs, lbl)| {
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if doc.get().settings.variation == vs { "active" } else { "" }
                                            on:click=move |_| update_doc.run((Box::new(move |d| d.settings.variation = vs), false))
                                        >
                                            {lbl}
                                        </button>
                                    }
                                })
                                .collect_view()}
                            </div>
                        </div>

                        <AmToggle
                            checked=Signal::derive(move || doc.get().settings.photo_filter)
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.photo_filter = v), false)))
                            label="Realistic photo filter"
                            description="Warm light, soft shadow and grain — like a phone photo"
                        />
                        {move || doc.get().settings.photo_filter.then(|| view! {
                            <AmSlider
                                label="Filter strength"
                                value=Signal::derive(move || doc.get().settings.photo_strength * 100.0)
                                min=10.0
                                max=100.0
                                step=5.0
                                suffix="%"
                                default_value=60.0
                                on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.photo_strength = v / 100.0), true)))
                            />
                        })}

                        <div class="am-pnum-card">
                            <div class="am-pnum-head">
                                <span class="am-label">"Image adjustments"</span>
                                {move || (!doc.get().settings.adjust.is_neutral()).then(|| view! {
                                    <button
                                        type="button"
                                        class="am-pnum-reset"
                                        on:click=move |_| update_doc.run((Box::new(|d| d.settings.adjust = ImageAdjust::default()), false))
                                    >
                                        <Icon kind=IconKind::RotateCcw size=11 />
                                        "Reset"
                                    </button>
                                })}
                            </div>
                            <AmSlider
                                label="Brightness"
                                value=Signal::derive(move || doc.get().settings.adjust.brightness as f64)
                                min=-100.0
                                max=100.0
                                default_value=0.0
                                stepper=true
                                on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.adjust.brightness = f64::round(v) as i32), true)))
                            />
                            <AmSlider
                                label="Contrast"
                                value=Signal::derive(move || doc.get().settings.adjust.contrast as f64)
                                min=-100.0
                                max=100.0
                                default_value=0.0
                                stepper=true
                                on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.adjust.contrast = f64::round(v) as i32), true)))
                            />
                            <AmSlider
                                label="Saturation"
                                value=Signal::derive(move || doc.get().settings.adjust.saturation as f64)
                                min=-100.0
                                max=100.0
                                default_value=0.0
                                stepper=true
                                on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.adjust.saturation = f64::round(v) as i32), true)))
                            />
                            <AmSlider
                                label="Sharpness"
                                value=Signal::derive(move || doc.get().settings.adjust.sharpness as f64)
                                min=-100.0
                                max=100.0
                                default_value=0.0
                                stepper=true
                                on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.adjust.sharpness = f64::round(v) as i32), true)))
                            />
                        </div>

                        <AmToggle
                            checked=Signal::derive(move || doc.get().settings.underline_headings)
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.underline_headings = v), false)))
                            label="Underline headings"
                            description="Lines starting with # are written larger and underlined"
                        />
                        <AmToggle
                            checked=Signal::derive(move || doc.get().settings.page_numbers)
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.page_numbers = v), false)))
                            label="Handwritten page numbers"
                            description="Aligned to header/footer rules or placed with custom X/Y offsets"
                        />
                        {move || doc.get().settings.page_numbers.then(|| view! {
                            <div class="am-pnum-card">
                                <div class="am-pnum-head">
                                    <p class="am-label">"Position & format"</p>
                                    {move || {
                                        let s = doc.get().settings;
                                        (s.page_number_offset_x.abs() > 0.5 || s.page_number_offset_y.abs() > 0.5).then(|| view! {
                                            <button
                                                type="button"
                                                class="am-pnum-reset"
                                                on:click=move |_| update_doc.run((Box::new(|d| {
                                                    d.settings.page_number_offset_x = 0.0;
                                                    d.settings.page_number_offset_y = 0.0;
                                                }), false))
                                            >
                                                <Icon kind=IconKind::RotateCcw size=11 />
                                                "Reset offset"
                                            </button>
                                        })
                                    }}
                                </div>
                                <div class="am-chip-row">
                                    {[
                                        (PageNumberPosition::TopLeft, "Top L"),
                                        (PageNumberPosition::TopCenter, "Top C"),
                                        (PageNumberPosition::TopRight, "Top R"),
                                        (PageNumberPosition::BottomLeft, "Bot L"),
                                        (PageNumberPosition::BottomCenter, "Bot C"),
                                        (PageNumberPosition::BottomRight, "Bot R"),
                                    ]
                                    .into_iter()
                                    .map(|(pos, lbl)| {
                                        view! {
                                            <button
                                                type="button"
                                                class=move || if doc.get().settings.page_number_position == pos { "am-chip-btn active" } else { "am-chip-btn" }
                                                on:click=move |_| update_doc.run((Box::new(move |d| d.settings.page_number_position = pos), false))
                                            >
                                                {lbl}
                                            </button>
                                        }
                                    })
                                    .collect_view()}
                                </div>
                                <div class="am-chip-row" style="margin-top: 6px;">
                                    {[
                                        (PageNumberFormat::Page, "Page 1"),
                                        (PageNumberFormat::Number, "1"),
                                        (PageNumberFormat::Slash, "1 / N"),
                                        (PageNumberFormat::Dash, "- 1 -"),
                                        (PageNumberFormat::Pg, "Pg. 1"),
                                        (PageNumberFormat::Circled, "Circled"),
                                    ]
                                    .into_iter()
                                    .map(|(fmt, lbl)| {
                                        view! {
                                            <button
                                                type="button"
                                                class=move || if doc.get().settings.page_number_format == fmt { "am-chip-btn active" } else { "am-chip-btn" }
                                                on:click=move |_| update_doc.run((Box::new(move |d| d.settings.page_number_format = fmt), false))
                                            >
                                                {lbl}
                                            </button>
                                        }
                                    })
                                    .collect_view()}
                                </div>
                            </div>
                        })}
                    </AmSection>

                    // 8. Export (`ExportPanel.tsx` + pure-Rust DOCX)
                    <AmSection title="Export" default_open=false>
                        <div class="am-export-grid">
                            <button
                                type="button"
                                disabled=move || doc.get().settings.paper.is_none() || export_busy.get().is_some()
                                on:click=move |_| run_export.run((ExportFormat::Pdf, false))
                            >
                                <Icon kind=IconKind::FileText size=16 />
                                <strong>"PDF"</strong>
                                <small>{move || format!("{} pages", page_count.get())}</small>
                            </button>
                            <button
                                type="button"
                                disabled=move || doc.get().settings.paper.is_none() || export_busy.get().is_some()
                                on:click=move |_| run_export.run((ExportFormat::Docx, false))
                            >
                                <Icon kind=IconKind::FileText size=16 />
                                <strong>"DOCX"</strong>
                                <small>"Word doc"</small>
                            </button>
                            <button
                                type="button"
                                disabled=move || doc.get().settings.paper.is_none() || export_busy.get().is_some()
                                on:click=move |_| run_export.run((ExportFormat::Jpg, true))
                            >
                                <Icon kind=IconKind::FileImage size=16 />
                                <strong>"JPG"</strong>
                                <small>"Current page"</small>
                            </button>
                            <button
                                type="button"
                                disabled=move || doc.get().settings.paper.is_none() || export_busy.get().is_some()
                                on:click=move |_| run_export.run((ExportFormat::Png, true))
                            >
                                <Icon kind=IconKind::FileImage size=16 />
                                <strong>"PNG"</strong>
                                <small>"Lossless"</small>
                            </button>
                            <button
                                type="button"
                                disabled=move || doc.get().settings.paper.is_none() || export_busy.get().is_some() || page_count.get() < 2
                                on:click=move |_| run_export.run((ExportFormat::Zip, false))
                            >
                                <Icon kind=IconKind::FolderArchive size=16 />
                                <strong>"ZIP"</strong>
                                <small>"All as JPG"</small>
                            </button>
                        </div>

                        <p class="am-label">"Resolution"</p>
                        <div class="am-seg" role="radiogroup" aria-label="Export resolution">
                            {[(1u32, "150 DPI"), (2u32, "300 DPI"), (3u32, "450 DPI")].into_iter().map(|(sc, lbl)| {
                                view! {
                                    <button
                                        type="button"
                                        class=move || if doc.get().settings.export_scale == sc { "active" } else { "" }
                                        on:click=move |_| update_doc.run((Box::new(move |d| d.settings.export_scale = sc), false))
                                    >
                                        {lbl}
                                    </button>
                                }
                            }).collect_view()}
                        </div>

                        <AmSlider
                            label="JPG quality"
                            value=Signal::derive(move || doc.get().settings.export_quality * 100.0)
                            min=50.0
                            max=100.0
                            step=2.0
                            suffix="%"
                            default_value=92.0
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |d| d.settings.export_quality = v / 100.0), true)))
                        />

                        <label class="am-text-field">
                            <span>"File name"</span>
                            <input
                                prop:value=move || doc.get().settings.file_name
                                maxlength="80"
                                placeholder="assignment"
                                on:input=move |ev| {
                                    let val = event_target_value(&ev);
                                    update_doc.run((Box::new(move |d| d.settings.file_name = val), true));
                                }
                            />
                        </label>
                    </AmSection>
                </aside>
            </div>

            // ================================================================
            // Mobile Responsive Bottom View Switcher (`MobileTabs.tsx`)
            // ================================================================
            <nav class="am-mobile-tabs" aria-label="Assignment Maker view">
                <div class="am-mobile-tabs-track">
                    <button
                        type="button"
                        class=move || if mobile_view.get() == MobileView::Edit { "active" } else { "" }
                        aria-pressed=move || (mobile_view.get() == MobileView::Edit).to_string()
                        on:click=move |_| mobile_view.set(MobileView::Edit)
                    >
                        <Icon kind=IconKind::Sliders size=15 />
                        "Write & style"
                    </button>
                    <button
                        type="button"
                        class=move || if mobile_view.get() == MobileView::Preview { "active" } else { "" }
                        aria-pressed=move || (mobile_view.get() == MobileView::Preview).to_string()
                        on:click=move |_| mobile_view.set(MobileView::Preview)
                    >
                        {move || {
                            if doc.get().settings.paper.is_none() {
                                view! { <><Icon kind=IconKind::FileImage size=15 />"Paper"</> }.into_any()
                            } else {
                                view! {
                                    <>
                                        <Icon kind=IconKind::Eye size=15 />
                                        "Preview"
                                        <span class="am-mobile-tabs-count">{page_count.get()}</span>
                                    </>
                                }.into_any()
                            }
                        }}
                    </button>
                </div>
            </nav>

            // ================================================================
            // Hidden File Inputs (Paper photo, Per-page photo, Diagram, .txt, .ttf/.otf)
            // ================================================================
            <input
                node_ref=photo_input_ref
                type="file"
                accept="image/*"
                hidden
                on:change=move |ev| {
                    let input: web_sys::HtmlInputElement = event_target(&ev);
                    if let Some(f) = input.files().and_then(|fl| fl.get(0)) {
                        handle_photo_file(f);
                    }
                    input.set_value("");
                }
            />
            <input
                node_ref=page_photo_input_ref
                type="file"
                accept="image/*"
                hidden
                on:change=move |ev| {
                    let input: web_sys::HtmlInputElement = event_target(&ev);
                    let target_pg = page_paper_dialog.get_untracked().unwrap_or(0);
                    if let Some(f) = input.files().and_then(|fl| fl.get(0)) {
                        wasm_bindgen_futures::spawn_local(async move {
                            match read_file_data_url_and_image(&f, 2600).await {
                                Ok((_src, img)) => {
                                    let pid = next_uid("pgimg");
                                    page_images.update(|m| {
                                        m.insert(format!("photo:{pid}"), img);
                                    });
                                    update_doc.run((
                                        Box::new(move |d| {
                                            d.page_papers.insert(target_pg, PaperChoice::Photo { photo_id: Some(pid) });
                                        }),
                                        false,
                                    ));
                                    page_paper_dialog.set(None);
                                    toast.show(format!("Photo set as paper for page {}.", target_pg + 1), ToastKind::Info);
                                }
                                Err(e) => toast.show(e, ToastKind::Error),
                            }
                        });
                    }
                    input.set_value("");
                }
            />
            <input
                node_ref=diagram_input_ref
                type="file"
                accept="image/*"
                hidden
                on:change=move |ev| {
                    let input: web_sys::HtmlInputElement = event_target(&ev);
                    let target_pg = active_page.get_untracked();
                    if let Some(f) = input.files().and_then(|fl| fl.get(0)) {
                        wasm_bindgen_futures::spawn_local(async move {
                            match read_file_data_url_and_image(&f, 1600).await {
                                Ok((src, img)) => {
                                    let d_cur = doc.get_untracked();
                                    let (pw, ph, _, _, _) = d_cur.settings.page_size.dimensions();
                                    let w = (pw as f64) * 0.42;
                                    let h = w * (img.natural_height().max(1) as f64 / img.natural_width().max(1) as f64);
                                    let id = next_uid("dg");
                                    diagram_images.update(|m| {
                                        m.insert(id.clone(), img);
                                    });
                                    let id_sel = id.clone();
                                    update_doc.run((
                                        Box::new(move |d| {
                                            let l = layout_for_page(&d.settings, &d.overrides, target_pg);
                                            d.diagrams.push(Diagram {
                                                id,
                                                page: target_pg,
                                                src,
                                                tint: false,
                                                x: (pw as f64 - w) / 2.0,
                                                y: (ph as f64 - h - l.margin_bottom).min(l.margin_top + l.line_height * 4.0),
                                                w,
                                                h,
                                                opacity: 1.0,
                                            });
                                        }),
                                        false,
                                    ));
                                    selected_diagram.set(Some(id_sel));
                                    mobile_view.set(MobileView::Preview);
                                }
                                Err(e) => toast.show(e, ToastKind::Error),
                            }
                        });
                    }
                    input.set_value("");
                }
            />
            <input
                node_ref=txt_input_ref
                type="file"
                accept=".txt,.md,.tex,text/plain"
                hidden
                on:change=move |ev| {
                    let input: web_sys::HtmlInputElement = event_target(&ev);
                    if let Some(f) = input.files().and_then(|fl| fl.get(0)) {
                        wasm_bindgen_futures::spawn_local(async move {
                            if let Ok(val) = JsFuture::from(f.text()).await {
                                if let Some(s) = val.as_string() {
                                    update_doc.run((Box::new(move |d| d.text = s), false));
                                }
                            }
                        });
                    }
                    input.set_value("");
                }
            />
            <input
                node_ref=font_input_ref
                type="file"
                accept=".ttf,.otf,.woff,.woff2,font/ttf,font/otf"
                hidden
                on:change=move |ev| {
                    let input: web_sys::HtmlInputElement = event_target(&ev);
                    let slot = font_upload_slot.get_untracked();
                    if let Some(f) = input.files().and_then(|fl| fl.get(0)) {
                        wasm_bindgen_futures::spawn_local(async move {
                            match register_custom_font_file(&f).await {
                                Ok(family) => {
                                    let label = family.trim_start_matches("Custom ").to_string();
                                    let entry = HandwritingFont {
                                        family: family.clone(),
                                        label,
                                        category: FontCategory::Print,
                                        size_adjust: 1.0,
                                        scripts: None,
                                        custom: true,
                                    };
                                    custom_fonts.update(|list| {
                                        list.retain(|x| x.family != entry.family);
                                        list.insert(0, entry);
                                    });
                                    update_doc.run((
                                        Box::new(move |d| {
                                            if slot == FontSlot::B {
                                                d.settings.font_family_b = family;
                                            } else {
                                                d.settings.font_family = family;
                                            }
                                        }),
                                        false,
                                    ));
                                    font_ready_tick.update(|t| *t = t.wrapping_add(1));
                                    toast.show("Your handwriting font is ready.", ToastKind::Success);
                                }
                                Err(e) => toast.show(e, ToastKind::Error),
                            }
                        });
                    }
                    input.set_value("");
                }
            />

            // ================================================================
            // Modals & Floating Dialogs (Paper, Per-Page Paper, Per-Page Layout, Per-Page Adjust, Rename, Help, Reset)
            // ================================================================
            {move || paper_dialog.get().then(|| {
                let d = doc.get();
                let ps_key = match d.settings.page_size {
                    PageSizeId::A4 => "a4",
                    PageSizeId::Letter => "letter",
                    PageSizeId::B5 => "b5",
                };
                let thumbs = template_thumbs.get();
                view! {
                    <Modal
                        title="Choose paper"
                        close_label="Close paper dialog"
                        width="lg"
                        on_close=Callback::new(move |_| paper_dialog.set(false))
                    >
                        <div class="am-picker compact">
                            <div class="am-templates-head">
                                <h3>"Real paper photos"</h3>
                            </div>
                            <div class="am-template-grid">
                                {STOCK_PAPERS.into_iter().map(|sp| {
                                    let id = sp.id.to_string();
                                    view! {
                                        <button type="button" class="am-template-card" on:click=move |_| pick_stock.run(id.clone())>
                                            <span class="am-template-thumb">
                                                <img src=sp.thumb alt="" loading="lazy" />
                                                <span class="am-template-badge">"Photo"</span>
                                            </span>
                                            <span class="am-template-meta">
                                                <strong>{sp.name}</strong>
                                                <small>{sp.description}</small>
                                            </span>
                                        </button>
                                    }
                                }).collect_view()}
                            </div>
                            <div class="am-templates-head">
                                <h3>"Notebook page templates"</h3>
                            </div>
                            <div class="am-template-grid">
                                <button
                                    type="button"
                                    class="am-template-card upload"
                                    on:click=move |_| {
                                        if let Some(inp) = photo_input_ref.get() {
                                            inp.click();
                                        }
                                    }
                                >
                                    <span class="am-template-thumb upload-thumb">
                                        <Icon kind=IconKind::ImagePlus size=22 />
                                        <span>"Upload photo"</span>
                                    </span>
                                    <span class="am-template-meta">
                                        <strong>"Your own paper"</strong>
                                        <small>"Photo of any page"</small>
                                    </span>
                                </button>
                                {PAPER_TEMPLATES.into_iter().map(|t| {
                                    let thumb_url = thumbs.get(&format!("{ps_key}|{}", t.id)).cloned();
                                    view! {
                                        <button type="button" class="am-template-card" on:click=move |_| pick_template.run(t.id)>
                                            <span class="am-template-thumb">
                                                {match thumb_url {
                                                    Some(u) => view! { <img src=u alt="" /> }.into_any(),
                                                    None => view! { <span class="am-thumb-loading" /> }.into_any(),
                                                }}
                                            </span>
                                            <span class="am-template-meta">
                                                <strong>{t.name}</strong>
                                                <small>{t.description}</small>
                                            </span>
                                        </button>
                                    }
                                }).collect_view()}
                            </div>
                        </div>
                    </Modal>
                }
            })}

            {move || page_paper_dialog.get().map(|pg| {
                let d = doc.get();
                let ps_key = match d.settings.page_size {
                    PageSizeId::A4 => "a4",
                    PageSizeId::Letter => "letter",
                    PageSizeId::B5 => "b5",
                };
                let thumbs = template_thumbs.get();
                view! {
                    <Modal
                        title=format!("Choose paper for page {}", pg + 1)
                        close_label="Close page paper dialog"
                        width="lg"
                        on_close=Callback::new(move |_| page_paper_dialog.set(None))
                    >
                        <div class="am-page-paper-bar" style="margin-bottom: 12px; display: flex; justify-content: space-between; align-items: center; gap: 12px;">
                            <p>{format!("Only page {} changes. Other pages keep the document paper.", pg + 1)}</p>
                            {d.page_papers.contains_key(&pg).then(|| view! {
                                <button
                                    type="button"
                                    class="btn secondary btn-sm"
                                    on:click=move |_| {
                                        update_doc.run((Box::new(move |dm| { dm.page_papers.remove(&pg); }), false));
                                        page_paper_dialog.set(None);
                                    }
                                >
                                    "Use document paper"
                                </button>
                            })}
                        </div>
                        <div class="am-picker compact">
                            <div class="am-template-grid">
                                <button
                                    type="button"
                                    class="am-template-card upload"
                                    on:click=move |_| {
                                        if let Some(inp) = page_photo_input_ref.get() {
                                            inp.click();
                                        }
                                    }
                                >
                                    <span class="am-template-thumb upload-thumb">
                                        <Icon kind=IconKind::ImagePlus size=22 />
                                        <span>"Upload photo"</span>
                                    </span>
                                    <span class="am-template-meta">
                                        <strong>"Your own paper"</strong>
                                        <small>{format!("Page {} only", pg + 1)}</small>
                                    </span>
                                </button>
                                {PAPER_TEMPLATES.into_iter().map(|t| {
                                    let thumb_url = thumbs.get(&format!("{ps_key}|{}", t.id)).cloned();
                                    view! {
                                        <button
                                            type="button"
                                            class="am-template-card"
                                            on:click=move |_| {
                                                update_doc.run((Box::new(move |dm| {
                                                    dm.page_papers.insert(pg, PaperChoice::Template { template: t.id });
                                                }), false));
                                                page_paper_dialog.set(None);
                                            }
                                        >
                                            <span class="am-template-thumb">
                                                {match thumb_url {
                                                    Some(u) => view! { <img src=u alt="" /> }.into_any(),
                                                    None => view! { <span class="am-thumb-loading" /> }.into_any(),
                                                }}
                                            </span>
                                            <span class="am-template-meta">
                                                <strong>{t.name}</strong>
                                                <small>{t.description}</small>
                                            </span>
                                        </button>
                                    }
                                }).collect_view()}
                            </div>
                        </div>
                    </Modal>
                }
            })}

            {move || layout_dialog_page.get().map(|pg| {
                let d = doc.get();
                let cur_l = layout_for_page(&d.settings, &d.overrides, pg);
                let is_custom = d.overrides.contains_key(&pg);
                view! {
                    <Modal
                        title=format!("Page {} layout", pg + 1)
                        close_label="Close page layout"
                        width="sm"
                        on_close=Callback::new(move |_| {
                            active_guide.set(None);
                            layout_dialog_page.set(None);
                        })
                    >
                        <p class="am-help">{format!("Changes apply only to page {}.", pg + 1)}</p>
                        <AmSlider
                            label="Left margin"
                            value=Signal::derive(move || layout_for_page(&doc.get().settings, &doc.get().overrides, pg).margin_left)
                            min=0.0
                            max=420.0
                            suffix="px"
                            stepper=true
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |dm| {
                                let mut l = layout_for_page(&dm.settings, &dm.overrides, pg);
                                l.margin_left = v;
                                dm.overrides.insert(pg, l);
                            }), true)))
                        />
                        <AmSlider
                            label="Right margin"
                            value=Signal::derive(move || layout_for_page(&doc.get().settings, &doc.get().overrides, pg).margin_right)
                            min=0.0
                            max=320.0
                            suffix="px"
                            stepper=true
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |dm| {
                                let mut l = layout_for_page(&dm.settings, &dm.overrides, pg);
                                l.margin_right = v;
                                dm.overrides.insert(pg, l);
                            }), true)))
                        />
                        <AmSlider
                            label="First line (top)"
                            value=Signal::derive(move || layout_for_page(&doc.get().settings, &doc.get().overrides, pg).margin_top)
                            min=20.0
                            max=900.0
                            suffix="px"
                            stepper=true
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |dm| {
                                let mut l = layout_for_page(&dm.settings, &dm.overrides, pg);
                                l.margin_top = v;
                                dm.overrides.insert(pg, l);
                            }), true)))
                        />
                        <AmSlider
                            label="Line height"
                            value=Signal::derive(move || layout_for_page(&doc.get().settings, &doc.get().overrides, pg).line_height)
                            min=16.0
                            max=240.0
                            step=0.5
                            decimals=1
                            suffix="px"
                            stepper=true
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |dm| {
                                let mut l = layout_for_page(&dm.settings, &dm.overrides, pg);
                                l.line_height = v;
                                dm.overrides.insert(pg, l);
                            }), true)))
                        />
                        <div style="display: flex; justify-content: space-between; margin-top: 16px;">
                            <button
                                type="button"
                                class="btn quiet btn-sm"
                                disabled=!is_custom
                                on:click=move |_| update_doc.run((Box::new(move |dm| { dm.overrides.remove(&pg); }), false))
                            >
                                {format!("Use global ({:.0}px)", cur_l.line_height)}
                            </button>
                            <button type="button" class="btn primary btn-sm" on:click=move |_| layout_dialog_page.set(None)>
                                "Done"
                            </button>
                        </div>
                    </Modal>
                }
            })}

            {move || adjust_dialog_page.get().map(|pg| {
                view! {
                    <Modal
                        title=format!("Page {} image adjustments", pg + 1)
                        close_label="Close page adjustments"
                        width="sm"
                        on_close=Callback::new(move |_| adjust_dialog_page.set(None))
                    >
                        <AmSlider
                            label="Brightness"
                            value=Signal::derive(move || doc.get().page_adjust.get(&pg).copied().unwrap_or_default().brightness as f64)
                            min=-100.0
                            max=100.0
                            default_value=0.0
                            stepper=true
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |dm| {
                                let mut a = dm.page_adjust.get(&pg).copied().unwrap_or_default();
                                a.brightness = f64::round(v) as i32;
                                if a.is_neutral() { dm.page_adjust.remove(&pg); } else { dm.page_adjust.insert(pg, a); }
                            }), true)))
                        />
                        <AmSlider
                            label="Contrast"
                            value=Signal::derive(move || doc.get().page_adjust.get(&pg).copied().unwrap_or_default().contrast as f64)
                            min=-100.0
                            max=100.0
                            default_value=0.0
                            stepper=true
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |dm| {
                                let mut a = dm.page_adjust.get(&pg).copied().unwrap_or_default();
                                a.contrast = f64::round(v) as i32;
                                if a.is_neutral() { dm.page_adjust.remove(&pg); } else { dm.page_adjust.insert(pg, a); }
                            }), true)))
                        />
                        <AmSlider
                            label="Saturation"
                            value=Signal::derive(move || doc.get().page_adjust.get(&pg).copied().unwrap_or_default().saturation as f64)
                            min=-100.0
                            max=100.0
                            default_value=0.0
                            stepper=true
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |dm| {
                                let mut a = dm.page_adjust.get(&pg).copied().unwrap_or_default();
                                a.saturation = f64::round(v) as i32;
                                if a.is_neutral() { dm.page_adjust.remove(&pg); } else { dm.page_adjust.insert(pg, a); }
                            }), true)))
                        />
                        <AmSlider
                            label="Sharpness"
                            value=Signal::derive(move || doc.get().page_adjust.get(&pg).copied().unwrap_or_default().sharpness as f64)
                            min=-100.0
                            max=100.0
                            default_value=0.0
                            stepper=true
                            on_change=Callback::new(move |v| update_doc.run((Box::new(move |dm| {
                                let mut a = dm.page_adjust.get(&pg).copied().unwrap_or_default();
                                a.sharpness = f64::round(v) as i32;
                                if a.is_neutral() { dm.page_adjust.remove(&pg); } else { dm.page_adjust.insert(pg, a); }
                            }), true)))
                        />
                        <div style="display: flex; justify-content: space-between; margin-top: 16px;">
                            <button
                                type="button"
                                class="btn quiet btn-sm"
                                on:click=move |_| update_doc.run((Box::new(move |dm| { dm.page_adjust.remove(&pg); }), false))
                            >
                                "Reset page"
                            </button>
                            <button type="button" class="btn primary btn-sm" on:click=move |_| adjust_dialog_page.set(None)>
                                "Done"
                            </button>
                        </div>
                    </Modal>
                }
            })}

            {move || rename_open.get().then(|| view! {
                <Modal
                    title="Rename assignment"
                    close_label="Close rename"
                    width="sm"
                    on_close=Callback::new(move |_| rename_open.set(false))
                >
                    <form
                        on:submit=move |ev| {
                            ev.prevent_default();
                            let trimmed = rename_draft.get_untracked().trim().to_string();
                            if !trimmed.is_empty() {
                                update_doc.run((Box::new(move |d| d.settings.file_name = trimmed), false));
                                rename_open.set(false);
                            }
                        }
                    >
                        <label class="am-text-field">
                            <span>"File name"</span>
                            <input
                                prop:value=move || rename_draft.get()
                                maxlength="120"
                                on:input=move |ev| rename_draft.set(event_target_value(&ev))
                            />
                        </label>
                        <div style="display: flex; justify-content: flex-end; gap: 8px; margin-top: 14px;">
                            <button type="button" class="btn secondary btn-sm" on:click=move |_| rename_open.set(false)>
                                "Cancel"
                            </button>
                            <button type="submit" class="btn primary btn-sm">
                                "Save"
                            </button>
                        </div>
                    </form>
                </Modal>
            })}

            {move || help_open.get().then(|| view! {
                <Modal
                    title="Assignment Maker tips & shortcuts"
                    close_label="Close help"
                    width="md"
                    on_close=Callback::new(move |_| help_open.set(false))
                >
                    <div class="am-dialog-body" style="display: grid; gap: 10px;">
                        <p>"• Paste Markdown, ChatGPT responses, or LaTeX math ($x^2$, \\frac{a}{b}, \\sqrt{x}) directly into the text box."</p>
                        <p>"• Insert \\newpage anywhere to start a fresh handwritten sheet."</p>
                        <p>"• Drag lines, words, whole-page text, diagrams, or page numbers directly on the page (Shift+click to group; Arrow keys to nudge)."</p>
                        <p>"• Undo with Ctrl/Cmd+Z and Redo with Ctrl/Cmd+Y."</p>
                        <p>"• Export high-DPI multi-page PDF, Word (.docx), lossless PNG, JPG, or a ZIP archive — 100% locally in Rust WebAssembly."</p>
                    </div>
                </Modal>
            })}

            {move || sample_font_slot.get().map(|slot| view! {
                <SampleFontDialog
                    on_close=Callback::new(move |_| sample_font_slot.set(None))
                    on_create=Callback::new(move |(name, bytes): (String, Vec<u8>)| {
                        wasm_bindgen_futures::spawn_local(async move {
                            match register_font_bytes_in_browser(&name, &bytes).await {
                                Ok(family) => {
                                    save_stored_custom_font(&name, &bytes);
                                    let entry = HandwritingFont {
                                        family: family.clone(),
                                        label: name.clone(),
                                        category: FontCategory::Print,
                                        size_adjust: 1.0,
                                        scripts: None,
                                        custom: true,
                                    };
                                    custom_fonts.update(|list| {
                                        list.retain(|x| x.family != entry.family);
                                        list.insert(0, entry);
                                    });
                                    update_doc.run((
                                        Box::new(move |d| {
                                            if slot == FontSlot::B {
                                                d.settings.font_family_b = family;
                                            } else {
                                                d.settings.font_family = family;
                                            }
                                        }),
                                        false,
                                    ));
                                    font_ready_tick.update(|t| *t = t.wrapping_add(1));
                                    sample_font_slot.set(None);
                                    toast.show(
                                        if slot == FontSlot::B {
                                            format!("“{name}” is now the second font.")
                                        } else {
                                            format!("“{name}” was added to your fonts.")
                                        },
                                        ToastKind::Success,
                                    );
                                }
                                Err(e) => toast.show(e, ToastKind::Error),
                            }
                        });
                    })
                />
            })}

            {move || confirm_reset.get().then(|| view! {
                <ConfirmDialog
                    title="Clear assignment?"
                    message="This clears your current text, diagrams, and per-page overrides while keeping your selected paper."
                    confirm_label="Clear assignment"
                    danger=true
                    on_confirm=Callback::new(move |_| {
                        confirm_reset.set(false);
                        update_doc.run((Box::new(|d| {
                            let kept_paper = d.settings.paper.clone();
                            *d = AssignmentDoc {
                                text: String::new(),
                                settings: AssignmentSettings {
                                    paper: kept_paper,
                                    ..AssignmentSettings::default()
                                },
                                ..AssignmentDoc::default()
                            };
                        }), false));
                    })
                    on_close=Callback::new(move |_| confirm_reset.set(false))
                />
            })}
        </div>
    }
}

// ============================================================================
// Per-Page Article + Live Canvas + Arrange & Diagram Overlay (`PageCanvas.tsx`)
// ============================================================================

#[component]
fn HandwritingPageArticle(
    page_index: usize,
    page_count: Signal<usize>,
    page_w: Signal<u32>,
    page_h: Signal<u32>,
    doc: RwSignal<AssignmentDoc>,
    composed: Memo<ComposedLayout>,
    font_ready_tick: RwSignal<u32>,
    custom_fonts: RwSignal<Vec<HandwritingFont>>,
    doc_photo: RwSignal<Option<web_sys::HtmlImageElement>>,
    page_images: RwSignal<HashMap<String, web_sys::HtmlImageElement>>,
    diagram_images: RwSignal<HashMap<String, web_sys::HtmlImageElement>>,
    tinted_diagrams: RwSignal<HashMap<String, (String, web_sys::HtmlImageElement)>>,
    active_page: RwSignal<usize>,
    active_guide: RwSignal<Option<ActiveGuide>>,
    arrange_mode: RwSignal<ArrangeMode>,
    arrange_sel: RwSignal<(usize, Vec<String>)>,
    selected_diagram: RwSignal<Option<String>>,
    on_customize: Callback<()>,
    on_adjust: Callback<()>,
    on_change_paper: Callback<()>,
    on_download_jpg: Callback<()>,
    update_doc: Callback<(Box<dyn FnOnce(&mut AssignmentDoc)>, bool)>,
) -> impl IntoView {
    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let frame_ref = NodeRef::<leptos::html::Div>::new();

    let preview_scale: f64 = web_sys::window()
        .and_then(|w| w.match_media("(pointer: coarse)").ok().flatten())
        .map(|mq| if mq.matches() { 0.6 } else { 1.0 })
        .unwrap_or(1.0);

    let raf_handle = StoredValue::new(0i32);
    let settle_handle = StoredValue::new(0i32);

    let paint_canvas = move |fast_mode: bool| {
        let Some(canvas) = canvas_ref.get_untracked() else { return };
        let Some(ag) = active_guide.try_get_untracked() else { return };
        let _ = doc.try_with_untracked(|d| {
            let _ = composed.try_with_untracked(|comp| {
                let _ = custom_fonts.try_with_untracked(|cf| {
                    let _ = doc_photo.try_with_untracked(|d_photo| {
                        let _ = page_images.try_with_untracked(|p_imgs| {
                            let _ = diagram_images.try_with_untracked(|dg_imgs| {
                                let params = RenderPageParams {
                                    doc: d,
                                    composed: comp,
                                    custom_fonts: cf,
                                    doc_photo: d_photo.as_ref(),
                                    page_images: p_imgs,
                                    diagram_images: dg_imgs,
                                    tinted_diagrams: None,
                                    include_diagrams: false,
                                    page: page_index,
                                    scale: preview_scale,
                                    guides: d.settings.show_guides,
                                    active_guide: ag,
                                    fast: fast_mode || ag.is_some(),
                                };
                                let _ = render_page_to_canvas(&canvas, &params);
                            });
                        });
                    });
                });
            });
        });
    };

    let raf_cb = StoredValue::new_local(Closure::<dyn FnMut()>::new(move || {
        let _ = raf_handle.try_set_value(0);
        paint_canvas(true);
    }));
    let settle_cb = StoredValue::new_local(Closure::<dyn FnMut()>::new(move || {
        let _ = settle_handle.try_set_value(0);
        if active_guide.try_get_untracked().flatten().is_none() {
            paint_canvas(false);
        }
    }));

    on_cleanup(move || {
        if let Some(win) = web_sys::window() {
            if let Some(r) = raf_handle.try_get_value() {
                if r != 0 {
                    let _ = win.cancel_animation_frame(r);
                    let _ = raf_handle.try_set_value(0);
                }
            }
            if let Some(s) = settle_handle.try_get_value() {
                if s != 0 {
                    win.clear_timeout_with_handle(s);
                    let _ = settle_handle.try_set_value(0);
                }
            }
        }
    });

    // Two-stage incremental render pipeline (`useHandwritingPages.ts` parity):
    // 1. Coalesced 60fps `requestAnimationFrame` pass (`fast: true`) for instant typing/slider responsiveness.
    // 2. Settled 130ms pass (`fast: false`) for full WASM ink texture and paper rules once idle.
    Effect::new(move |_| {
        let Some(_canvas) = canvas_ref.get() else { return };
        let _ = font_ready_tick.get();
        doc.with(|_| ());
        composed.with(|_| ());
        custom_fonts.with(|_| ());
        doc_photo.with(|_| ());
        page_images.with(|_| ());
        diagram_images.with(|_| ());
        let ag = active_guide.get();

        let Some(win) = web_sys::window() else { return };

        if raf_handle.get_value() == 0 {
            raf_cb.with_value(|cb| {
                if let Ok(id) = win.request_animation_frame(cb.as_ref().unchecked_ref()) {
                    raf_handle.set_value(id);
                }
            });
        }

        let prev_settle = settle_handle.get_value();
        if prev_settle != 0 {
            win.clear_timeout_with_handle(prev_settle);
            settle_handle.set_value(0);
        }
        if ag.is_none() {
            settle_cb.with_value(|cb| {
                if let Ok(tid) = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                    cb.as_ref().unchecked_ref(),
                    130,
                ) {
                    settle_handle.set_value(tid);
                }
            });
        }
    });

    let pct = move |v: f64, total: u32| -> f64 { (v / (total.max(1) as f64)) * 100.0 };

    let start_page_number_drag = move |ev: web_sys::PointerEvent| {
        if ev.button() != 0 {
            return;
        }
        ev.prevent_default();
        ev.stop_propagation();
        let Some(frame) = frame_ref.get_untracked() else { return };
        let rect = frame.get_bounding_client_rect();
        if rect.width() <= 1.0 {
            return;
        }
        let k = (page_w.get_untracked() as f64) / rect.width();
        let start_x = ev.client_x() as f64;
        let start_y = ev.client_y() as f64;
        let (base_ox, base_oy) = doc.with_untracked(|d| {
            (d.settings.page_number_offset_x, d.settings.page_number_offset_y)
        });
        let pointer_id = ev.pointer_id();
        active_guide.set(Some(ActiveGuide::PageNumber));

        let Some(win) = web_sys::window() else { return };
        let win_up = win.clone();

        type ListenerSlot = std::rc::Rc<std::cell::RefCell<Option<(Closure<dyn FnMut(web_sys::PointerEvent)>, Closure<dyn FnMut(web_sys::PointerEvent)>)>>>;
        let slot: ListenerSlot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let slot_up = slot.clone();

        let move_cb = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(move |mv: web_sys::PointerEvent| {
            if mv.pointer_id() != pointer_id {
                return;
            }
            let dx = ((mv.client_x() as f64 - start_x) * k).round();
            let dy = ((mv.client_y() as f64 - start_y) * k).round();
            let nx = (base_ox + dx).clamp(-600.0, 600.0);
            let ny = (base_oy + dy).clamp(-600.0, 600.0);
            update_doc.run((
                Box::new(move |d| {
                    d.settings.page_number_offset_x = nx;
                    d.settings.page_number_offset_y = ny;
                }),
                true,
            ));
        });

        let up_cb = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(move |uev: web_sys::PointerEvent| {
            if uev.pointer_id() != pointer_id {
                return;
            }
            active_guide.set(None);
            if let Some((m_cb, u_cb)) = slot_up.borrow_mut().take() {
                let _ = win_up.remove_event_listener_with_callback("pointermove", m_cb.as_ref().unchecked_ref());
                let _ = win_up.remove_event_listener_with_callback("pointerup", u_cb.as_ref().unchecked_ref());
                let _ = win_up.remove_event_listener_with_callback("pointercancel", u_cb.as_ref().unchecked_ref());
            }
        });

        let _ = win.add_event_listener_with_callback("pointermove", move_cb.as_ref().unchecked_ref());
        let _ = win.add_event_listener_with_callback("pointerup", up_cb.as_ref().unchecked_ref());
        let _ = win.add_event_listener_with_callback("pointercancel", up_cb.as_ref().unchecked_ref());
        *slot.borrow_mut() = Some((move_cb, up_cb));
    };

    let start_diagram_gesture = move |ev: web_sys::PointerEvent, dg_id: String, resize: bool| {
        if ev.button() != 0 {
            return;
        }
        ev.prevent_default();
        ev.stop_propagation();
        selected_diagram.set(Some(dg_id.clone()));
        let Some(frame) = frame_ref.get_untracked() else { return };
        let rect = frame.get_bounding_client_rect();
        if rect.width() <= 1.0 {
            return;
        }
        let pw = page_w.get_untracked() as f64;
        let ph = page_h.get_untracked() as f64;
        let k = pw / rect.width();
        let Some((start_dx, start_dy, start_w, start_h)) = doc.with_untracked(|d| {
            d.diagrams
                .iter()
                .find(|x| x.id == dg_id)
                .map(|x| (x.x, x.y, x.w, x.h))
        }) else {
            return;
        };
        let ratio = (start_h / start_w.max(1.0)).max(0.05);
        let start_x = ev.client_x() as f64;
        let start_y = ev.client_y() as f64;
        let pointer_id = ev.pointer_id();

        let Some(win) = web_sys::window() else { return };
        let win_up = win.clone();

        type ListenerSlot = std::rc::Rc<std::cell::RefCell<Option<(Closure<dyn FnMut(web_sys::PointerEvent)>, Closure<dyn FnMut(web_sys::PointerEvent)>)>>>;
        let slot: ListenerSlot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let slot_up = slot.clone();

        let move_cb = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(move |mv: web_sys::PointerEvent| {
            if mv.pointer_id() != pointer_id {
                return;
            }
            let mx = (mv.client_x() as f64 - start_x) * k;
            let my = (mv.client_y() as f64 - start_y) * k;
            let target_id = dg_id.clone();
            if resize {
                let nw = (start_w + mx).max(60.0).min(pw);
                let nh = nw * ratio;
                update_doc.run((
                    Box::new(move |d| {
                        if let Some(item) = d.diagrams.iter_mut().find(|x| x.id == target_id) {
                            item.w = nw;
                            item.h = nh;
                        }
                    }),
                    true,
                ));
            } else {
                let nx = (start_dx + mx).clamp(20.0 - start_w, pw - 20.0);
                let ny = (start_dy + my).clamp(20.0 - start_h, ph - 20.0);
                update_doc.run((
                    Box::new(move |d| {
                        if let Some(item) = d.diagrams.iter_mut().find(|x| x.id == target_id) {
                            item.x = nx;
                            item.y = ny;
                        }
                    }),
                    true,
                ));
            }
        });

        let up_cb = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(move |uev: web_sys::PointerEvent| {
            if uev.pointer_id() != pointer_id {
                return;
            }
            if let Some((m_cb, u_cb)) = slot_up.borrow_mut().take() {
                let _ = win_up.remove_event_listener_with_callback("pointermove", m_cb.as_ref().unchecked_ref());
                let _ = win_up.remove_event_listener_with_callback("pointerup", u_cb.as_ref().unchecked_ref());
                let _ = win_up.remove_event_listener_with_callback("pointercancel", u_cb.as_ref().unchecked_ref());
            }
        });

        let _ = win.add_event_listener_with_callback("pointermove", move_cb.as_ref().unchecked_ref());
        let _ = win.add_event_listener_with_callback("pointerup", up_cb.as_ref().unchecked_ref());
        let _ = win.add_event_listener_with_callback("pointercancel", up_cb.as_ref().unchecked_ref());
        *slot.borrow_mut() = Some((move_cb, up_cb));
    };

    let start_arrange_drag = move |ev: web_sys::PointerEvent, blk_id: String| {
        if ev.button() != 0 {
            return;
        }
        ev.stop_propagation();
        let additive = ev.shift_key() || ev.meta_key() || ev.ctrl_key();
        let (cur_pg, cur_ids) = arrange_sel.get_untracked();
        let cur_on_page = if cur_pg == page_index { cur_ids } else { Vec::new() };
        let was_selected = cur_on_page.contains(&blk_id);

        let ids: Vec<String> = if additive {
            let next: Vec<String> = if was_selected {
                cur_on_page.into_iter().filter(|x| x != &blk_id).collect()
            } else {
                let mut v = cur_on_page;
                v.push(blk_id.clone());
                v
            };
            arrange_sel.set((page_index, next.clone()));
            if was_selected {
                return;
            }
            next
        } else if was_selected {
            cur_on_page
        } else {
            let next = vec![blk_id.clone()];
            arrange_sel.set((page_index, next.clone()));
            next
        };

        if ev.pointer_type() == "touch" && !was_selected {
            return;
        }

        let Some(frame) = frame_ref.get_untracked() else { return };
        let rect = frame.get_bounding_client_rect();
        if rect.width() <= 1.0 {
            return;
        }
        let pw = page_w.get_untracked() as f64;
        let ph = page_h.get_untracked() as f64;

        let mode = arrange_mode.get_untracked();
        let list: Vec<TextBlock> = composed.with_untracked(|c| {
            c.blocks
                .get(page_index)
                .map(|pb| match mode {
                    ArrangeMode::Page => pb.page.iter().cloned().collect(),
                    ArrangeMode::Line => pb.lines.clone(),
                    ArrangeMode::Word => pb.words.clone(),
                })
                .unwrap_or_default()
        });

        let mut b_left = f64::INFINITY;
        let mut b_top = f64::INFINITY;
        let mut b_right = f64::NEG_INFINITY;
        let mut b_bottom = f64::NEG_INFINITY;
        for blk in &list {
            if ids.contains(&blk.id) {
                b_left = b_left.min(blk.x0);
                b_top = b_top.min(blk.y0);
                b_right = b_right.max(blk.x1);
                b_bottom = b_bottom.max(blk.y1);
            }
        }
        if !b_left.is_finite() {
            return;
        }

        ev.prevent_default();

        let (base_offsets, m_left, m_top, m_right, m_bottom, line_step, look_opt) = doc.with_untracked(|d| {
            let l = layout_for_page(&d.settings, &d.overrides, page_index);
            let snap = d
                .page_snap_to_lines
                .get(&page_index)
                .copied()
                .or(l.snap_to_lines)
                .unwrap_or(d.settings.snap_to_lines);
            let step = if snap { Some(l.line_height.max(6.0)) } else { None };
            let lk = compute_page_look(
                d.settings.variation,
                d.settings.variation_seed,
                d.page_variation.get(&page_index).copied(),
                page_index,
                pw,
                ph,
            );
            (
                d.text_offsets.clone(),
                l.margin_left,
                l.margin_top,
                pw - l.margin_right,
                ph - l.margin_bottom,
                step,
                lk,
            )
        });

        let k = pw / rect.width();
        let (cos_inv, sin_inv, inv_zoom) = if let Some(lk) = look_opt {
            let rad = -lk.angle.to_radians();
            (rad.cos(), rad.sin(), 1.0 / lk.zoom.max(0.5))
        } else {
            (1.0, 0.0, 1.0)
        };

        let start_x = ev.client_x() as f64;
        let start_y = ev.client_y() as f64;
        let pointer_id = ev.pointer_id();
        let mut moved = false;
        let mut prev_qx = 0i64;
        let mut prev_qy = 0i64;

        let Some(win) = web_sys::window() else { return };
        if let Some(body) = win.document().and_then(|d| d.body()) {
            let _ = body.class_list().add_1("am-arranging");
        }
        let win_up = win.clone();

        type ListenerSlot = std::rc::Rc<std::cell::RefCell<Option<(Closure<dyn FnMut(web_sys::PointerEvent)>, Closure<dyn FnMut(web_sys::PointerEvent)>)>>>;
        let slot: ListenerSlot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let slot_up = slot.clone();

        let move_cb = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(move |mv: web_sys::PointerEvent| {
            if mv.pointer_id() != pointer_id {
                return;
            }
            let sx = (mv.client_x() as f64 - start_x) * inv_zoom;
            let sy = (mv.client_y() as f64 - start_y) * inv_zoom;
            let rx = (sx * cos_inv - sy * sin_inv) * k;
            let ry = (sx * sin_inv + sy * cos_inv) * k;
            if !moved && rx.hypot(ry) < 3.0 * k {
                return;
            }
            moved = true;

            let min_x = (m_left - b_left).min(0.0);
            let max_x = (m_right - b_right).max(0.0);
            let min_y = (m_top - b_top).min(0.0);
            let max_y = (m_bottom - b_bottom).max(0.0);
            let dx = rx.clamp(min_x, max_x);
            let dy = if let Some(step) = line_step {
                let first_step = (min_y / step).ceil();
                let last_step = (max_y / step).floor();
                let steps = (ry / step).round().clamp(first_step, last_step.max(first_step));
                steps * step
            } else {
                ry.clamp(min_y, max_y)
            };

            let qx = (dx * 10.0).round() as i64;
            let qy = (dy * 10.0).round() as i64;
            if qx == prev_qx && qy == prev_qy {
                return;
            }
            prev_qx = qx;
            prev_qy = qy;

            let ids_apply = ids.clone();
            let base_apply = base_offsets.clone();
            update_doc.run((
                Box::new(move |d| {
                    for id in &ids_apply {
                        let o = base_apply.get(id).copied().unwrap_or_default();
                        let nx = ((o.x + dx) * 10.0).round() / 10.0;
                        let ny = ((o.y + dy) * 10.0).round() / 10.0;
                        d.text_offsets.insert(id.clone(), TextOffset { x: nx, y: ny });
                    }
                }),
                true,
            ));
        });

        let up_cb = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(move |uev: web_sys::PointerEvent| {
            if uev.pointer_id() != pointer_id {
                return;
            }
            if let Some(body) = win_up.document().and_then(|d| d.body()) {
                let _ = body.class_list().remove_1("am-arranging");
            }
            if let Some((m_cb, u_cb)) = slot_up.borrow_mut().take() {
                let _ = win_up.remove_event_listener_with_callback("pointermove", m_cb.as_ref().unchecked_ref());
                let _ = win_up.remove_event_listener_with_callback("pointerup", u_cb.as_ref().unchecked_ref());
                let _ = win_up.remove_event_listener_with_callback("pointercancel", u_cb.as_ref().unchecked_ref());
            }
        });

        let _ = win.add_event_listener_with_callback("pointermove", move_cb.as_ref().unchecked_ref());
        let _ = win.add_event_listener_with_callback("pointerup", up_cb.as_ref().unchecked_ref());
        let _ = win.add_event_listener_with_callback("pointercancel", up_cb.as_ref().unchecked_ref());
        *slot.borrow_mut() = Some((move_cb, up_cb));
    };

    view! {
        <article
            class=move || if active_page.get() == page_index { "am-page active" } else { "am-page" }
            aria-label=format!("Page {}", page_index + 1)
            on:pointerdown=move |_| active_page.set(page_index)
        >
            <div class="am-page-bar">
                <span class="am-page-num">
                    {format!("Page {}", page_index + 1)}
                    <small>{move || format!(" / {}", page_count.get())}</small>
                    {move || {
                        doc.with(|d| {
                            d.page_papers.get(&page_index).map(|pp| {
                                let lbl = match pp {
                                    PaperChoice::Template { template } => PAPER_TEMPLATES
                                        .iter()
                                        .find(|t| t.id == *template)
                                        .map(|t| t.name.to_string())
                                        .unwrap_or_else(|| "Custom paper".to_string()),
                                    PaperChoice::Stock { id } => find_stock_paper(id)
                                        .map(|s| s.name.to_string())
                                        .unwrap_or_else(|| "Custom paper".to_string()),
                                    PaperChoice::Photo { .. } => "Custom photo".to_string(),
                                };
                                view! { <span class="am-chip">{lbl}</span> }
                            })
                        })
                    }}
                    {move || {
                        doc.with(|d| {
                            (d.overrides.contains_key(&page_index) && !d.page_papers.contains_key(&page_index))
                                .then(|| view! { <span class="am-chip">"Custom layout"</span> })
                        })
                    }}
                    {move || {
                        doc.with(|d| {
                            d.page_adjust
                                .get(&page_index)
                                .map(|a| !a.is_neutral())
                                .unwrap_or(false)
                                .then(|| view! { <span class="am-chip">"Adjusted"</span> })
                        })
                    }}
                    {move || {
                        doc.with(|d| {
                            d.page_variation.get(&page_index).and_then(|pv| {
                                if pv.off {
                                    Some(view! { <span class="am-chip">"Flat look"</span> })
                                } else if pv.seed.is_some() {
                                    Some(view! { <span class="am-chip">"Locked look"</span> })
                                } else {
                                    None
                                }
                            })
                        })
                    }}
                </span>
                <div class="am-page-actions">
                    <button
                        type="button"
                        class=move || if doc.with(|d| d.page_adjust.get(&page_index).map(|a| !a.is_neutral()).unwrap_or(false)) { "icon-button active" } else { "icon-button" }
                        title="Adjust this page's image"
                        aria-label=format!("Adjust brightness, contrast, saturation and sharpness of page {}", page_index + 1)
                        on:click=move |_| on_adjust.run(())
                    >
                        <Icon kind=IconKind::Sun size=15 />
                    </button>
                    <button
                        type="button"
                        class="icon-button"
                        title="Change this page's paper"
                        aria-label=format!("Change paper of page {}", page_index + 1)
                        on:click=move |_| on_change_paper.run(())
                    >
                        <Icon kind=IconKind::ImagePlus size=15 />
                    </button>
                    <button
                        type="button"
                        class="icon-button"
                        title="Customize this page's layout"
                        aria-label=format!("Customize layout of page {}", page_index + 1)
                        on:click=move |_| on_customize.run(())
                    >
                        <Icon kind=IconKind::Sliders size=15 />
                    </button>
                    <button
                        type="button"
                        class="icon-button"
                        title="Download this page as JPG"
                        aria-label=format!("Download page {} as JPG", page_index + 1)
                        on:click=move |_| on_download_jpg.run(())
                    >
                        <Icon kind=IconKind::Download size=15 />
                    </button>
                </div>
            </div>

            <div
                node_ref=frame_ref
                class="am-page-frame"
                style=move || format!("aspect-ratio: {} / {};", page_w.get(), page_h.get())
                on:pointerdown=move |ev: web_sys::PointerEvent| {
                    let clear = ev
                        .target()
                        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                        .map(|el| {
                            let tag = el.tag_name();
                            tag == "CANVAS"
                                || el.class_list().contains("am-page-frame")
                                || el.class_list().contains("am-page-look")
                                || el.class_list().contains("am-arrange-layer")
                        })
                        .unwrap_or(false);
                    if clear {
                        selected_diagram.set(None);
                        if !ev.shift_key() {
                            arrange_sel.update(|s| s.1.clear());
                        }
                    }
                }
            >
                <div
                    class="am-page-look"
                    style=move || {
                        let pw = page_w.get() as f64;
                        let ph = page_h.get() as f64;
                        let lk = doc.with(|d| {
                            compute_page_look(
                                d.settings.variation,
                                d.settings.variation_seed,
                                d.page_variation.get(&page_index).copied(),
                                page_index,
                                pw,
                                ph,
                            )
                        });
                        let tr = look_transform_css(lk);
                        if tr.is_empty() { String::new() } else { format!("transform: {tr};") }
                    }
                >
                    <div class="am-canvas-host">
                        <canvas
                            node_ref=canvas_ref
                            class="am-page-canvas"
                            role="img"
                            aria-label=move || format!("Handwritten page {} of {}", page_index + 1, page_count.get())
                        />
                    </div>

                    // Selectable & Draggable Text Arrange Blocks (`TextArrangeLayer.tsx`)
                    <div class="am-arrange-layer">
                        {move || {
                            let mode = arrange_mode.get();
                            let pw = page_w.get();
                            let ph = page_h.get();
                            let list: Vec<TextBlock> = composed.with(|comp| {
                                comp.blocks
                                    .get(page_index)
                                    .map(|pb| match mode {
                                        ArrangeMode::Page => pb.page.iter().cloned().collect(),
                                        ArrangeMode::Line => pb.lines.clone(),
                                        ArrangeMode::Word => pb.words.clone(),
                                    })
                                    .unwrap_or_default()
                            });
                            let (sel_pg, sel_ids) = arrange_sel.get();
                            let mode_lbl = match mode {
                                ArrangeMode::Line => "line",
                                ArrangeMode::Word => "word",
                                ArrangeMode::Page => "page text",
                            };
                            list.into_iter()
                                .map(|blk| {
                                    let id = blk.id.clone();
                                    let is_sel = sel_pg == page_index && sel_ids.contains(&id);
                                    let left = pct(blk.x0, pw);
                                    let top = pct(blk.y0, ph);
                                    let width = pct((blk.x1 - blk.x0).max(8.0), pw);
                                    let height = pct((blk.y1 - blk.y0).max(8.0), ph);
                                    view! {
                                        <div
                                            class=if is_sel { "am-text-block selected" } else { "am-text-block" }
                                            style=format!("left:{left:.2}%;top:{top:.2}%;width:{width:.2}%;height:{height:.2}%;")
                                            title=format!("Drag to move {mode_lbl}")
                                            on:pointerdown=move |ev| {
                                                start_arrange_drag(ev, id.clone());
                                            }
                                        />
                                    }
                                })
                                .collect::<Vec<_>>()
                        }}
                    </div>

                    // Draggable Page Number Hotspot (`am-pnum-hotspot`)
                    {move || {
                        let pw = page_w.get();
                        let ph = page_h.get();
                        let total_pages = page_count.get();
                        let cf = custom_fonts.get();
                        doc.with(|d| {
                            if !d.settings.page_numbers {
                                return None;
                            }
                            let s = &d.settings;
                            let font_a = find_font(&s.font_family, &cf);
                            let num_scale = if s.page_number_scale > 0.1 { s.page_number_scale } else { 0.82 };
                            let font_px = s.font_size * num_scale * font_a.size_adjust;
                            let label = format_page_number(s, page_index, total_pages);
                            let est_w = (label.chars().count() as f64 * font_px * 0.48).max(16.0);
                            let pp = paper_for_page(s, &d.page_papers, page_index);
                            let pn = compute_page_number_placement(s, &d.overrides, page_index, est_w, font_px, pp.as_ref());
                            let left = pct((pn.x - 10.0).max(0.0), pw);
                            let top = pct((pn.y - pn.h * 0.85 - 6.0).max(0.0), ph);
                            let width = pct(pn.w + 20.0, pw);
                            let height = pct(pn.h * 1.1 + 12.0, ph);
                            Some(view! {
                                <div
                                    class="am-pnum-hotspot"
                                    style=format!("left:{left:.2}%;top:{top:.2}%;width:{width:.2}%;height:{height:.2}%;")
                                    title="Drag to move page number (double-click to reset)"
                                    aria-label="Drag to reposition page number"
                                    on:pointerdown=start_page_number_drag
                                    on:dblclick=move |ev| {
                                        ev.stop_propagation();
                                        update_doc.run((
                                            Box::new(|dm| {
                                                dm.settings.page_number_offset_x = 0.0;
                                                dm.settings.page_number_offset_y = 0.0;
                                            }),
                                            false,
                                        ));
                                    }
                                />
                            })
                        })
                    }}

                    // Placed Diagram Overlays with drag-to-move, corner resize, ink tint, opacity & delete
                    {move || {
                        let sel_dg = selected_diagram.get();
                        let pw = page_w.get();
                        let ph = page_h.get();
                        let tn_map = tinted_diagrams.get();
                        let (ink_hex, diagrams) = doc.with(|d| {
                            (
                                d.settings.ink_color(),
                                d.diagrams
                                    .iter()
                                    .filter(|x| x.page == page_index)
                                    .cloned()
                                    .collect::<Vec<_>>(),
                            )
                        });
                        diagrams
                            .into_iter()
                            .map(|dg| {
                                let id_move = dg.id.clone();
                                let id_resize = dg.id.clone();
                                let id_tint = dg.id.clone();
                                let id_opac = dg.id.clone();
                                let id_del = dg.id.clone();
                                let is_sel = sel_dg.as_deref() == Some(dg.id.as_str());
                                let tint_on = dg.tint;
                                let opac = dg.opacity;
                                let display_src = if dg.tint {
                                    let k = format!("{}|{ink_hex}", dg.id);
                                    tn_map.get(&k).map(|p| p.0.clone()).unwrap_or_else(|| dg.src.clone())
                                } else {
                                    dg.src.clone()
                                };
                                view! {
                                    <div
                                        class=if is_sel { "am-diagram selected" } else { "am-diagram" }
                                        style=format!(
                                            "left:{:.2}%;top:{:.2}%;width:{:.2}%;height:{:.2}%;",
                                            pct(dg.x, pw),
                                            pct(dg.y, ph),
                                            pct(dg.w, pw),
                                            pct(dg.h, ph),
                                        )
                                        on:pointerdown=move |ev| {
                                            start_diagram_gesture(ev, id_move.clone(), false);
                                        }
                                    >
                                        <img
                                            src=display_src
                                            alt="Diagram"
                                            draggable="false"
                                            style=format!("opacity:{opac:.2};")
                                        />
                                        {is_sel.then(|| view! {
                                            <>
                                                <span
                                                    class="am-diagram-handle"
                                                    aria-hidden="true"
                                                    on:pointerdown=move |ev| {
                                                        start_diagram_gesture(ev, id_resize.clone(), true);
                                                    }
                                                />
                                                <div
                                                    class="am-diagram-tools"
                                                    on:pointerdown=move |ev| ev.stop_propagation()
                                                >
                                                    <button
                                                        type="button"
                                                        class=if tint_on { "active" } else { "" }
                                                        title="Redraw in ink colour"
                                                        aria-pressed=tint_on.to_string()
                                                        on:click=move |ev| {
                                                            ev.stop_propagation();
                                                            let tid = id_tint.clone();
                                                            update_doc.run((
                                                                Box::new(move |dm| {
                                                                    if let Some(item) = dm.diagrams.iter_mut().find(|x| x.id == tid) {
                                                                        item.tint = !item.tint;
                                                                    }
                                                                }),
                                                                false,
                                                            ));
                                                        }
                                                    >
                                                        <Icon kind=IconKind::Droplet size=13 />
                                                        "Ink"
                                                    </button>
                                                    <label title="Opacity">
                                                        <span class="sr-only">"Diagram opacity"</span>
                                                        <input
                                                            type="range"
                                                            min="0.2"
                                                            max="1"
                                                            step="0.05"
                                                            prop:value=move || opac.to_string()
                                                            on:input=move |ev| {
                                                                if let Ok(v) = event_target_value(&ev).parse::<f64>() {
                                                                    let oid = id_opac.clone();
                                                                    let clamped = v.clamp(0.2, 1.0);
                                                                    update_doc.run((
                                                                        Box::new(move |dm| {
                                                                            if let Some(item) = dm.diagrams.iter_mut().find(|x| x.id == oid) {
                                                                                item.opacity = clamped;
                                                                            }
                                                                        }),
                                                                        true,
                                                                    ));
                                                                }
                                                            }
                                                        />
                                                    </label>
                                                    <button
                                                        type="button"
                                                        title="Delete diagram"
                                                        aria-label="Delete diagram"
                                                        on:click=move |ev| {
                                                            ev.stop_propagation();
                                                            let rm = id_del.clone();
                                                            update_doc.run((Box::new(move |dm| dm.diagrams.retain(|x| x.id != rm)), false));
                                                            selected_diagram.set(None);
                                                        }
                                                    >
                                                        <Icon kind=IconKind::Trash2 size=13 />
                                                    </button>
                                                </div>
                                            </>
                                        })}
                                    </div>
                                }
                            })
                            .collect_view()
                    }}
                </div>
            </div>
        </article>
    }
}
