//! Pure-Rust Notebook / Infinite Whiteboard domain models, LWW merge,
//! Excalidraw-compatible JSON import/export, and custom add-on extension hooks.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const WHITEBOARD_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum FillStyle {
    #[default]
    Solid,
    Hachure,
    CrossHatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum StrokeStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ArrowRouting {
    #[default]
    Straight,
    Curved,
    Elbow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Arrowhead {
    None,
    #[default]
    Arrow,
    Triangle,
    Dot,
    Bar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum FontFamily {
    #[default]
    Hand,
    Sans,
    Mono,
}

impl FontFamily {
    pub fn css_stack(self) -> &'static str {
        match self {
            FontFamily::Hand => "'Excalifont', 'Virgil', 'Segoe Print', 'Comic Sans MS', cursive",
            FontFamily::Sans => "'Nunito', 'Assistant', Inter, system-ui, -apple-system, sans-serif",
            FontFamily::Mono => "'Cascadia Code', 'Cascadia', 'Comic Shanns', 'JetBrains Mono', ui-monospace, SFMono-Regular, monospace",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum EraserMode {
    #[default]
    Stroke,
    Point,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum WhiteboardTool {
    #[default]
    Select,
    Hand,
    Rectangle,
    Diamond,
    Ellipse,
    Arrow,
    Line,
    Pencil,
    Highlighter,
    Text,
    Image,
    Eraser,
    Frame,
    StickyNote,
    Laser,
    BucketFill,
    Lasso,
    /// Extension hook for future custom tools without altering core tool dispatch.
    Custom(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraState {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

impl Default for CameraState {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementStyle {
    pub stroke_color: String,
    pub fill_color: String,
    #[serde(default)]
    pub fill_style: FillStyle,
    pub stroke_width: f64,
    #[serde(default)]
    pub stroke_style: StrokeStyle,
    /// 0 = clean geometry (architect), 1 = artist sketch, 2 = cartoonist rough
    #[serde(default = "default_roughness")]
    pub roughness: u8,
    /// Corner roundness in pixels (0 = sharp)
    #[serde(default)]
    pub roundness: f64,
    /// 0.0..=1.0
    #[serde(default = "default_opacity")]
    pub opacity: f64,
    /// Excalidraw-style freehand pressure sensitivity (true = pressure/velocity variable width, false = uniform)
    #[serde(default = "default_simulate_pressure")]
    pub simulate_pressure: bool,
    /// When true on Freehand strokes, renders with highlighter blending (multiply on light pages).
    #[serde(default)]
    pub is_highlighter: bool,
}

fn default_roughness() -> u8 {
    1
}

fn default_opacity() -> f64 {
    1.0
}

fn default_simulate_pressure() -> bool {
    false
}

impl Default for ElementStyle {
    fn default() -> Self {
        Self {
            stroke_color: "#1e1e1e".to_string(),
            fill_color: "transparent".to_string(),
            fill_style: FillStyle::Hachure,
            stroke_width: 2.0,
            stroke_style: StrokeStyle::Solid,
            roughness: 1,
            roundness: 8.0,
            opacity: 1.0,
            simulate_pressure: false,
            is_highlighter: false,
        }
    }
}

/// Extension payload for future custom element add-ons (e.g. LaTeX cards, PDF snippets, sticky notes).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomElementPayload {
    pub plugin_id: String,
    pub kind: String,
    #[serde(default)]
    pub data: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageCrop {
    /// Normalized source rect in `0.0..=1.0` of the image's natural dimensions.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Default for ImageCrop {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArrowBinding {
    pub element_id: String,
    #[serde(default = "default_fixed_point")]
    pub fixed_point: [f64; 2],
    #[serde(default = "default_binding_gap")]
    pub gap: f64,
}

fn default_fixed_point() -> [f64; 2] {
    [0.5, 0.5]
}

fn default_binding_gap() -> f64 {
    6.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ElementKind {
    Rectangle,
    Diamond,
    Ellipse,
    Line {
        /// Points relative to `(element.x, element.y)`.
        points: Vec<[f64; 2]>,
    },
    Arrow {
        /// Points relative to `(element.x, element.y)`.
        points: Vec<[f64; 2]>,
        #[serde(default)]
        routing: ArrowRouting,
        #[serde(default = "default_start_head")]
        start_head: Arrowhead,
        #[serde(default)]
        end_head: Arrowhead,
        #[serde(default)]
        start_binding: Option<ArrowBinding>,
        #[serde(default)]
        end_binding: Option<ArrowBinding>,
    },
    Freehand {
        /// Points relative to `(element.x, element.y)`.
        points: Vec<[f64; 2]>,
        #[serde(default)]
        pressures: Vec<f64>,
    },
    Text {
        text: String,
        #[serde(default = "default_font_size")]
        font_size: f64,
        #[serde(default)]
        font_family: FontFamily,
        #[serde(default)]
        align: TextAlign,
        /// When `Some(w)`, text wraps to `w` in world pixels; when `None`, auto-expands per line.
        #[serde(default)]
        wrap_width: Option<f64>,
    },
    StickyNote {
        #[serde(default)]
        text: String,
        #[serde(default = "default_sticky_font_size")]
        font_size: f64,
        #[serde(default)]
        font_family: FontFamily,
        #[serde(default)]
        align: TextAlign,
    },
    Image {
        #[serde(default, alias = "src", alias = "dataUrl")]
        data_url: String,
        natural_width: u32,
        natural_height: u32,
        #[serde(default)]
        crop: Option<ImageCrop>,
        #[serde(default, alias = "asset_hash", alias = "assetHash", skip_serializing_if = "Option::is_none")]
        asset_id: Option<String>,
    },
    PdfDocument {
        filename: String,
        /// Rendered page image data URLs (0-indexed; may contain only cover/cached pages).
        #[serde(default)]
        pages: Vec<String>,
        #[serde(default)]
        current_page: usize,
        #[serde(default)]
        total_pages: usize,
        #[serde(default = "default_pdf_natural_w")]
        natural_width: u32,
        #[serde(default = "default_pdf_natural_h")]
        natural_height: u32,
        #[serde(default, alias = "asset_hash", alias = "assetHash", skip_serializing_if = "Option::is_none")]
        asset_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cover_asset_id: Option<String>,
    },
    Frame {
        #[serde(default)]
        label: String,
        #[serde(default)]
        clip_content: bool,
    },
    FileCard {
        filename: String,
        #[serde(default)]
        mime: String,
        #[serde(default)]
        size_bytes: u64,
        #[serde(default)]
        preview_text: String,
        #[serde(default, alias = "asset_hash", alias = "assetHash", skip_serializing_if = "Option::is_none")]
        asset_id: Option<String>,
    },
    Custom(CustomElementPayload),
}

fn default_start_head() -> Arrowhead {
    Arrowhead::None
}

fn default_font_size() -> f64 {
    20.0
}

fn default_sticky_font_size() -> f64 {
    16.0
}

fn default_pdf_natural_w() -> u32 {
    612
}

fn default_pdf_natural_h() -> u32 {
    792
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhiteboardElement {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub angle: f64,
    #[serde(default = "default_seed")]
    pub seed: u32,
    #[serde(default)]
    pub style: ElementStyle,
    pub kind: ElementKind,
    #[serde(default)]
    pub group_ids: Vec<String>,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub z_index: i64,
    #[serde(default)]
    pub updated_at: u64,
}

fn default_seed() -> u32 {
    42
}

impl WhiteboardElement {
    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        match &self.kind {
            ElementKind::Line { points } | ElementKind::Freehand { points, .. } => {
                if points.is_empty() {
                    let min_x = self.x.min(self.x + self.width);
                    let min_y = self.y.min(self.y + self.height);
                    let max_x = self.x.max(self.x + self.width);
                    let max_y = self.y.max(self.y + self.height);
                    return (min_x, min_y, max_x, max_y);
                }
                let mut min_x = f64::INFINITY;
                let mut min_y = f64::INFINITY;
                let mut max_x = f64::NEG_INFINITY;
                let mut max_y = f64::NEG_INFINITY;
                for pt in points {
                    let wx = self.x + pt[0];
                    let wy = self.y + pt[1];
                    min_x = min_x.min(wx);
                    min_y = min_y.min(wy);
                    max_x = max_x.max(wx);
                    max_y = max_y.max(wy);
                }
                (min_x, min_y, max_x, max_y)
            }
            ElementKind::Arrow {
                points, routing, ..
            } => {
                if points.is_empty() {
                    let min_x = self.x.min(self.x + self.width);
                    let min_y = self.y.min(self.y + self.height);
                    let max_x = self.x.max(self.x + self.width);
                    let max_y = self.y.max(self.y + self.height);
                    return (min_x, min_y, max_x, max_y);
                }
                let mut min_x = f64::INFINITY;
                let mut min_y = f64::INFINITY;
                let mut max_x = f64::NEG_INFINITY;
                let mut max_y = f64::NEG_INFINITY;
                for pt in points {
                    let wx = self.x + pt[0];
                    let wy = self.y + pt[1];
                    min_x = min_x.min(wx);
                    min_y = min_y.min(wy);
                    max_x = max_x.max(wx);
                    max_y = max_y.max(wy);
                }
                if matches!(routing, ArrowRouting::Curved) && points.len() >= 2 {
                    let p0 = (self.x + points[0][0], self.y + points[0][1]);
                    let pl = (
                        self.x + points[points.len() - 1][0],
                        self.y + points[points.len() - 1][1],
                    );
                    let ctrl_x = (p0.0 + pl.0) * 0.5 - (pl.1 - p0.1) * 0.22;
                    let ctrl_y = (p0.1 + pl.1) * 0.5 + (pl.0 - p0.0) * 0.22;
                    let bx = 0.25 * p0.0 + 0.5 * ctrl_x + 0.25 * pl.0;
                    let by = 0.25 * p0.1 + 0.5 * ctrl_y + 0.25 * pl.1;
                    min_x = min_x.min(bx);
                    min_y = min_y.min(by);
                    max_x = max_x.max(bx);
                    max_y = max_y.max(by);
                }
                (min_x, min_y, max_x, max_y)
            }
            _ => {
                let min_x = self.x.min(self.x + self.width);
                let min_y = self.y.min(self.y + self.height);
                let max_x = self.x.max(self.x + self.width);
                let max_y = self.y.max(self.y + self.height);
                (min_x, min_y, max_x, max_y)
            }
        }
    }

    pub fn center(&self) -> (f64, f64) {
        let (x1, y1, x2, y2) = self.bounds();
        ((x1 + x2) * 0.5, (y1 + y2) * 0.5)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotebookFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub order: i64,
    #[serde(default)]
    pub updated_at: u64,
}

impl NotebookFolder {
    pub fn new(id: String, name: String, parent_id: Option<String>, order: i64, now: u64) -> Self {
        Self {
            id,
            name,
            parent_id,
            collapsed: false,
            order,
            updated_at: now,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhiteboardNotebook {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub order: i64,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PageMode {
    #[default]
    Infinite,
    Notebook,
}

/// Standard roomy writing sheet dimensions (US Letter / A4 aspect ratio) for Notebook Mode
/// so 100% zoom fills the writing viewport comfortably without needing >100% zoom.
pub const NOTEBOOK_SHEET_WIDTH: f64 = 1120.0;
pub const NOTEBOOK_SHEET_HEIGHT: f64 = 1448.0;
pub const NOTEBOOK_SHEET_GAP: f64 = 32.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhiteboardPage {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notebook_id: Option<String>,
    /// Folder placement for legacy pages without a notebook.
    #[serde(default)]
    pub folder_id: Option<String>,
    /// Quick Draft scratchpad page (unorganized, bypasses manual Folder -> Notebook creation).
    #[serde(default)]
    pub is_draft: bool,
    /// Unorganized Quick Note canvas page (lives under the Notes tab until moved into a Notebook).
    #[serde(default)]
    pub is_quick_note: bool,
    /// Dual page creation mode: unbounded Infinite Canvas or vertically stacked Notebook sheets.
    #[serde(default)]
    pub page_mode: PageMode,
    /// Number of vertically stacked sheets when `page_mode == PageMode::Notebook`.
    #[serde(default = "default_sheet_count")]
    pub sheet_count: u32,
    #[serde(default)]
    pub order: i64,
    #[serde(default)]
    pub background_color: Option<String>,
    #[serde(default)]
    pub camera: CameraState,
    #[serde(default = "default_grid_enabled")]
    pub grid_enabled: bool,
    #[serde(default)]
    pub snap_to_grid: bool,
    #[serde(default = "default_grid_size")]
    pub grid_size: f64,
    #[serde(default)]
    pub elements: Vec<WhiteboardElement>,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
}

fn default_sheet_count() -> u32 {
    1
}

fn default_grid_enabled() -> bool {
    false
}

fn default_grid_size() -> f64 {
    20.0
}

impl WhiteboardPage {
    pub fn new(id: String, name: String, now: u64) -> Self {
        Self::new_with_mode(id, name, PageMode::Infinite, now)
    }

    pub fn new_with_mode(id: String, name: String, page_mode: PageMode, now: u64) -> Self {
        Self {
            id,
            name,
            notebook_id: None,
            folder_id: None,
            is_draft: false,
            is_quick_note: false,
            page_mode,
            sheet_count: 1,
            order: 0,
            background_color: None,
            camera: CameraState::default(),
            grid_enabled: false,
            snap_to_grid: false,
            grid_size: 20.0,
            elements: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }

    pub fn is_notebook_mode(&self) -> bool {
        self.page_mode == PageMode::Notebook
    }

    pub fn notebook_total_height(&self) -> f64 {
        let count = self.sheet_count.max(1) as f64;
        count * NOTEBOOK_SHEET_HEIGHT + (count - 1.0) * NOTEBOOK_SHEET_GAP
    }

    /// Returns the 0-based notebook sheet index containing world point `(wx, wy)`,
    /// or `None` if outside all sheet bounds (margins or inter-sheet gap).
    pub fn notebook_sheet_index_at(&self, wx: f64, wy: f64) -> Option<u32> {
        if !self.is_notebook_mode() || wx < 0.0 || wx > NOTEBOOK_SHEET_WIDTH || wy < 0.0 {
            return None;
        }
        let step = NOTEBOOK_SHEET_HEIGHT + NOTEBOOK_SHEET_GAP;
        let idx = (wy / step).floor() as u32;
        if idx >= self.sheet_count.max(1) {
            return None;
        }
        let local_y = wy - idx as f64 * step;
        if local_y <= NOTEBOOK_SHEET_HEIGHT {
            Some(idx)
        } else {
            None
        }
    }

    /// Returns the nearest valid 0-based sheet index for world Y coordinate `wy`.
    pub fn notebook_nearest_sheet_index(&self, wy: f64) -> u32 {
        let count = self.sheet_count.max(1);
        if wy <= 0.0 {
            return 0;
        }
        let step = NOTEBOOK_SHEET_HEIGHT + NOTEBOOK_SHEET_GAP;
        let idx = (wy / step).floor() as u32;
        idx.min(count - 1)
    }

    /// Clamps world point `(wx, wy)` strictly inside the given notebook sheet's writable area.
    pub fn clamp_to_notebook_sheet(sheet_idx: u32, wx: f64, wy: f64) -> (f64, f64) {
        let pad = 2.0;
        let sy = sheet_idx as f64 * (NOTEBOOK_SHEET_HEIGHT + NOTEBOOK_SHEET_GAP);
        let cx = wx.clamp(pad, NOTEBOOK_SHEET_WIDTH - pad);
        let cy = wy.clamp(sy + pad, sy + NOTEBOOK_SHEET_HEIGHT - pad);
        (cx, cy)
    }

    pub fn new_draft(id: String, name: String, now: u64) -> Self {
        let mut page = Self::new(id, name, now);
        page.is_draft = true;
        page
    }

    pub fn new_quick_note(id: String, name: String, now: u64) -> Self {
        let mut page = Self::new(id, name, now);
        page.is_quick_note = true;
        page
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletedPageRecord {
    pub page: WhiteboardPage,
    #[serde(default)]
    pub original_notebook_id: Option<String>,
    #[serde(default)]
    pub original_notebook_name: Option<String>,
    #[serde(default)]
    pub original_folder_id: Option<String>,
    #[serde(default)]
    pub original_folder_name: Option<String>,
    #[serde(default)]
    pub deleted_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteRecord {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotebookWorkspace {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub folders: Vec<NotebookFolder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notebooks: Vec<WhiteboardNotebook>,
    #[serde(default)]
    pub pages: Vec<WhiteboardPage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deleted_pages: Vec<DeletedPageRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quick_notes: Vec<QuickNoteRecord>,
    #[serde(default)]
    pub active_page_id: Option<String>,
    #[serde(default)]
    pub view_mode: bool,
    #[serde(default)]
    pub zen_mode: bool,
    #[serde(default)]
    pub updated_at: u64,
    /// Reserved bag for future custom add-on metadata without breaking schema compatibility.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

fn default_schema_version() -> u32 {
    WHITEBOARD_SCHEMA_VERSION
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderMovePosition {
    Before,
    After,
    Inside,
}

impl NotebookWorkspace {
    pub fn fresh(now: u64) -> Self {
        Self {
            schema_version: WHITEBOARD_SCHEMA_VERSION,
            folders: Vec::new(),
            notebooks: Vec::new(),
            active_page_id: None,
            pages: Vec::new(),
            deleted_pages: Vec::new(),
            quick_notes: Vec::new(),
            view_mode: false,
            zen_mode: false,
            updated_at: now,
            extensions: BTreeMap::new(),
        }
    }

    /// Lazily materializes a page inside a default notebook when the workspace has no pages.
    pub fn ensure_active_page_mut(&mut self, now: u64) -> &mut WhiteboardPage {
        if self.pages.is_empty() {
            let book_id = if let Some(book) = self.notebooks.first() {
                book.id.clone()
            } else {
                let id = "book_root".to_string();
                self.notebooks.push(WhiteboardNotebook {
                    id: id.clone(),
                    name: "Notes".to_owned(),
                    folder_id: None,
                    order: 0,
                    collapsed: false,
                    updated_at: now,
                });
                id
            };
            let folder_id = self
                .notebooks
                .iter()
                .find(|b| b.id == book_id)
                .and_then(|b| b.folder_id.clone());
            let mut page = WhiteboardPage::new(format!("page_{now}"), "Page 1".to_string(), now);
            page.notebook_id = Some(book_id);
            page.folder_id = folder_id;
            self.active_page_id = Some(page.id.clone());
            self.pages.push(page);
            self.updated_at = now;
        } else if self
            .active_page_id
            .as_deref()
            .is_none_or(|id| !self.pages.iter().any(|p| p.id == id))
        {
            self.active_page_id = self.pages.first().map(|p| p.id.clone());
        }
        self.active_page_mut().expect("pages is non-empty")
    }

    pub fn normalize_hierarchy(&mut self, deleted: &HashMap<String, u64>) {
        // Repair broken or cyclic folder parent_id pointers deterministically.
        let valid_ids: std::collections::HashSet<String> =
            self.folders.iter().map(|f| f.id.clone()).collect();
        let parent_map: HashMap<String, Option<String>> = self
            .folders
            .iter()
            .map(|f| (f.id.clone(), f.parent_id.clone()))
            .collect();
        for folder in &mut self.folders {
            let mut bad = false;
            if let Some(ref pid) = folder.parent_id {
                if pid == &folder.id || !valid_ids.contains(pid) {
                    bad = true;
                } else {
                    let mut seen = std::collections::HashSet::new();
                    seen.insert(folder.id.as_str());
                    let mut cursor = Some(pid.as_str());
                    while let Some(cur) = cursor {
                        if !seen.insert(cur) {
                            bad = true;
                            break;
                        }
                        cursor = parent_map
                            .get(cur)
                            .and_then(|p| p.as_deref());
                    }
                }
            }
            if bad {
                folder.parent_id = None;
            }
        }
        for book in &mut self.notebooks {
            if book.folder_id.as_ref().is_some_and(|id| !self.folders.iter().any(|f| &f.id == id)) {
                book.folder_id = None;
            }
        }
        for page in &mut self.pages {
            if page.is_draft {
                page.is_draft = false;
            }
            if page.is_quick_note && page.notebook_id.is_none() {
                page.folder_id = None;
                continue;
            }
            if let Some(book) = self.notebooks.iter().find(|b| Some(&b.id) == page.notebook_id.as_ref()) {
                page.is_quick_note = false;
                page.folder_id.clone_from(&book.folder_id);
                continue;
            }
            if page.folder_id.as_ref().is_some_and(|id| !self.folders.iter().any(|f| &f.id == id)) {
                page.folder_id = None;
            }
            // Stable across devices, including when a former default notebook was moved or deleted.
            let base = page.folder_id.as_ref().map_or_else(|| "book_root".to_owned(), |id| format!("book_folder_{id}"));
            let mut id = base.clone();
            let mut suffix = 0_u64;
            while deleted.contains_key(&id) || self.notebooks.iter().any(|b| b.id == id && b.folder_id != page.folder_id) {
                suffix += 1;
                id = format!("{base}_{suffix}");
            }
            if !self.notebooks.iter().any(|b| b.id == id) {
                self.notebooks.push(WhiteboardNotebook {
                    id: id.clone(), name: "Notes".to_owned(), folder_id: page.folder_id.clone(),
                    order: 0, collapsed: false, updated_at: 0,
                });
            }
            page.notebook_id = Some(id);
        }
    }

    pub fn active_page(&self) -> Option<&WhiteboardPage> {
        if let Some(id) = self.active_page_id.as_deref() {
            if let Some(p) = self.pages.iter().find(|p| p.id == id) {
                return Some(p);
            }
        }
        self.pages.first()
    }

    pub fn active_page_mut(&mut self) -> Option<&mut WhiteboardPage> {
        let idx = self
            .active_page_id
            .as_deref()
            .and_then(|id| self.pages.iter().position(|p| p.id == id))
            .unwrap_or(0);
        self.pages.get_mut(idx)
    }

    /// Returns the effective parent ID of a folder, falling back to `None` (root)
    /// if the parent is missing, self-referential, or forms a cycle.
    pub fn folder_parent_effective<'a>(&'a self, folder_id: &str) -> Option<&'a str> {
        let folder = self.folders.iter().find(|f| f.id == folder_id)?;
        let pid = folder.parent_id.as_deref()?;
        if pid == folder_id || !self.folders.iter().any(|f| f.id == pid) {
            return None;
        }
        let mut seen = std::collections::HashSet::new();
        seen.insert(folder_id);
        let mut cursor = Some(pid);
        while let Some(cur) = cursor {
            if !seen.insert(cur) {
                return None;
            }
            cursor = self
                .folders
                .iter()
                .find(|f| f.id == cur)
                .and_then(|f| f.parent_id.as_deref());
        }
        Some(pid)
    }

    /// True if `candidate_id` is `ancestor_id` or a nested descendant of `ancestor_id` (cycle-safe).
    pub fn folder_is_descendant(&self, candidate_id: &str, ancestor_id: &str) -> bool {
        if candidate_id == ancestor_id {
            return true;
        }
        let mut seen = std::collections::HashSet::new();
        let mut cursor = Some(candidate_id);
        while let Some(cur) = cursor {
            if !seen.insert(cur) {
                break;
            }
            if cur == ancestor_id {
                return true;
            }
            cursor = self
                .folders
                .iter()
                .find(|f| f.id == cur)
                .and_then(|f| f.parent_id.as_deref());
        }
        false
    }

    /// Returns the root-to-folder breadcrumb chain for `folder_id` (cycle-safe).
    pub fn folder_breadcrumbs(&self, folder_id: &str) -> Vec<&NotebookFolder> {
        let mut chain = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut cursor = Some(folder_id);
        while let Some(cur) = cursor {
            if !seen.insert(cur) {
                break;
            }
            let Some(f) = self.folders.iter().find(|f| f.id == cur) else {
                break;
            };
            chain.push(f);
            cursor = self.folder_parent_effective(cur);
        }
        chain.reverse();
        chain
    }

    /// Returns child folders under `parent_id` (`None` = root) sorted deterministically by `(order, name, id)`.
    pub fn ordered_child_folders(&self, parent_id: Option<&str>) -> Vec<&NotebookFolder> {
        let mut list: Vec<&NotebookFolder> = self
            .folders
            .iter()
            .filter(|f| self.folder_parent_effective(&f.id) == parent_id)
            .collect();
        list.sort_by(|a, b| (a.order, &a.name, &a.id).cmp(&(b.order, &b.name, &b.id)));
        list
    }

    /// Validates and moves `src_id` before/after/inside `target_folder_id` (or to root when `target_folder_id` is `None`).
    /// Returns `true` only when the workspace actually changed.
    pub fn move_folder(
        &mut self,
        src_id: &str,
        target_folder_id: Option<&str>,
        position: FolderMovePosition,
        now: u64,
    ) -> bool {
        if !self.folders.iter().any(|f| f.id == src_id) {
            return false;
        }
        let new_parent: Option<String> = match target_folder_id {
            None => None,
            Some(dst_id) => {
                if dst_id == src_id || !self.folders.iter().any(|f| f.id == dst_id) {
                    return false;
                }
                match position {
                    FolderMovePosition::Inside => {
                        if self.folder_is_descendant(dst_id, src_id) {
                            return false;
                        }
                        Some(dst_id.to_string())
                    }
                    FolderMovePosition::Before | FolderMovePosition::After => {
                        let parent = self
                            .folder_parent_effective(dst_id)
                            .map(ToString::to_string);
                        if parent
                            .as_deref()
                            .is_some_and(|p| p == src_id || self.folder_is_descendant(p, src_id))
                        {
                            return false;
                        }
                        parent
                    }
                }
            }
        };

        let old_parent = self.folder_parent_effective(src_id).map(ToString::to_string);
        let old_siblings: Vec<String> = self
            .ordered_child_folders(new_parent.as_deref())
            .into_iter()
            .map(|f| f.id.clone())
            .collect();

        let mut next_siblings: Vec<String> = old_siblings
            .iter()
            .filter(|id| id.as_str() != src_id)
            .cloned()
            .collect();

        let insert_idx = match (target_folder_id, position) {
            (Some(dst_id), FolderMovePosition::Before) => next_siblings
                .iter()
                .position(|id| id == dst_id)
                .unwrap_or(next_siblings.len()),
            (Some(dst_id), FolderMovePosition::After) => next_siblings
                .iter()
                .position(|id| id == dst_id)
                .map(|i| i + 1)
                .unwrap_or(next_siblings.len()),
            _ => next_siblings.len(),
        };
        next_siblings.insert(insert_idx, src_id.to_string());

        if old_parent == new_parent && old_siblings == next_siblings {
            return false;
        }

        if let Some(dst_id) = target_folder_id {
            if position == FolderMovePosition::Inside {
                if let Some(dst) = self.folders.iter_mut().find(|f| f.id == dst_id) {
                    dst.collapsed = false;
                    dst.updated_at = now;
                }
            }
        }
        if let Some(src) = self.folders.iter_mut().find(|f| f.id == src_id) {
            src.parent_id = new_parent;
            src.updated_at = now;
        }
        for (i, fid) in next_siblings.into_iter().enumerate() {
            if let Some(f) = self.folders.iter_mut().find(|f| f.id == fid) {
                let next_order = i as i64;
                if f.order != next_order || f.id == src_id {
                    f.order = next_order;
                    f.updated_at = now;
                }
            }
        }
        self.updated_at = now;
        true
    }

    /// Reorders `src_id` up (`delta = -1`) or down (`delta = 1`) among its siblings.
    pub fn move_folder_step(&mut self, src_id: &str, delta: isize, now: u64) -> bool {
        if delta == 0 || !self.folders.iter().any(|f| f.id == src_id) {
            return false;
        }
        let parent = self.folder_parent_effective(src_id).map(ToString::to_string);
        let mut siblings: Vec<String> = self
            .ordered_child_folders(parent.as_deref())
            .into_iter()
            .map(|f| f.id.clone())
            .collect();
        let Some(pos) = siblings.iter().position(|id| id == src_id) else {
            return false;
        };
        let target_pos = (pos as isize + delta).clamp(0, siblings.len().saturating_sub(1) as isize) as usize;
        if target_pos == pos {
            return false;
        }
        let item = siblings.remove(pos);
        siblings.insert(target_pos, item);
        for (i, fid) in siblings.into_iter().enumerate() {
            if let Some(f) = self.folders.iter_mut().find(|f| f.id == fid) {
                f.order = i as i64;
                f.updated_at = now;
            }
        }
        self.updated_at = now;
        true
    }
}

/// Deterministic Last-Write-Wins merge for Notebook workspaces respecting page tombstones.
pub fn merge_notebooks(
    local: &NotebookWorkspace,
    cloud: &NotebookWorkspace,
    tombstones: &HashMap<String, u64>,
) -> NotebookWorkspace {
    let mut merged_map: HashMap<String, WhiteboardPage> = HashMap::new();
    let mut order: Vec<String> = Vec::new();

    for page in &local.pages {
        if tombstones.get(&page.id).copied().unwrap_or(0) > page.updated_at {
            continue;
        }
        let mut clean_page = page.clone();
        clean_page.elements.retain(|el| match tombstones.get(&el.id) {
            Some(&t) => el.updated_at > t,
            None => true,
        });
        order.push(page.id.clone());
        merged_map.insert(page.id.clone(), clean_page);
    }

    for page in &cloud.pages {
        if tombstones.get(&page.id).copied().unwrap_or(0) > page.updated_at {
            continue;
        }
        match merged_map.get_mut(&page.id) {
            Some(existing) => {
                // Element-level LWW merge so simultaneous multi-device edits on the same page
                // never wipe each other out while still honoring element tombstones.
                // Always preserve the local viewport camera so background sync never snaps
                // the user's pan/zoom back to a previous region of the canvas.
                let local_camera = existing.camera.clone();
                let cloud_newer = page.updated_at > existing.updated_at;
                let mut merged_page = if cloud_newer {
                    page.clone()
                } else {
                    existing.clone()
                };
                merged_page.camera = local_camera;
                let other_elements = if cloud_newer {
                    &existing.elements
                } else {
                    &page.elements
                };
                let mut max_ts = existing.updated_at.max(page.updated_at);
                merged_page.elements.retain(|el| match tombstones.get(&el.id) {
                    Some(&t) => el.updated_at > t,
                    None => true,
                });
                let mut idx_by_id: HashMap<String, usize> =
                    HashMap::with_capacity(merged_page.elements.len());
                for (i, el) in merged_page.elements.iter().enumerate() {
                    idx_by_id.insert(el.id.clone(), i);
                }
                for other_el in other_elements {
                    if let Some(&t) = tombstones.get(&other_el.id) {
                        if other_el.updated_at <= t {
                            continue;
                        }
                    }
                    max_ts = max_ts.max(other_el.updated_at);
                    if let Some(&idx) = idx_by_id.get(&other_el.id) {
                        if other_el.updated_at > merged_page.elements[idx].updated_at {
                            let prev_el = merged_page.elements[idx].clone();
                            let mut next_el = other_el.clone();
                            match (&prev_el.kind, &mut next_el.kind) {
                                (
                                    ElementKind::Image {
                                        data_url: prev_url,
                                        asset_id: prev_aid,
                                        ..
                                    },
                                    ElementKind::Image {
                                        data_url: next_url,
                                        asset_id: next_aid,
                                        ..
                                    },
                                ) => {
                                    if next_aid.is_none() {
                                        *next_aid = prev_aid.clone();
                                    }
                                    if next_url.is_empty()
                                        && !prev_url.is_empty()
                                        && (next_aid == prev_aid || prev_aid.is_none())
                                    {
                                        *next_url = prev_url.clone();
                                    }
                                }
                                (
                                    ElementKind::PdfDocument {
                                        pages: prev_pages,
                                        asset_id: prev_aid,
                                        cover_asset_id: prev_cov,
                                        ..
                                    },
                                    ElementKind::PdfDocument {
                                        pages: next_pages,
                                        asset_id: next_aid,
                                        cover_asset_id: next_cov,
                                        ..
                                    },
                                ) => {
                                    if next_aid.is_none() {
                                        *next_aid = prev_aid.clone();
                                    }
                                    if next_cov.is_none() {
                                        *next_cov = prev_cov.clone();
                                    }
                                    if next_pages.is_empty() && !prev_pages.is_empty() {
                                        *next_pages = prev_pages.clone();
                                    }
                                }
                                _ => {}
                            }
                            merged_page.elements[idx] = next_el;
                        }
                    } else {
                        idx_by_id.insert(other_el.id.clone(), merged_page.elements.len());
                        merged_page.elements.push(other_el.clone());
                    }
                }
                merged_page.updated_at = max_ts;
                *existing = merged_page;
            }
            None => {
                let mut clean_page = page.clone();
                clean_page.elements.retain(|el| match tombstones.get(&el.id) {
                    Some(&t) => el.updated_at > t,
                    None => true,
                });
                order.push(page.id.clone());
                merged_map.insert(page.id.clone(), clean_page);
            }
        }
    }

    let mut seen = HashSet::new();
    let mut pages = Vec::new();
    for id in order {
        if seen.insert(id.clone()) {
            if let Some(p) = merged_map.remove(&id) {
                pages.push(p);
            }
        }
    }

    let active_page_id = local
        .active_page_id
        .as_ref()
        .filter(|id| pages.iter().any(|p| &p.id == *id))
        .cloned()
        .or_else(|| {
            cloud
                .active_page_id
                .as_ref()
                .filter(|id| pages.iter().any(|p| &p.id == *id))
                .cloned()
        })
        .or_else(|| pages.first().map(|p| p.id.clone()));

    let mut folder_map: HashMap<String, NotebookFolder> = HashMap::new();
    let mut folder_order: Vec<String> = Vec::new();
    for f in &local.folders {
        if tombstones.get(&f.id).copied().unwrap_or(0) > f.updated_at {
            continue;
        }
        folder_order.push(f.id.clone());
        folder_map.insert(f.id.clone(), f.clone());
    }
    for f in &cloud.folders {
        if tombstones.get(&f.id).copied().unwrap_or(0) > f.updated_at {
            continue;
        }
        match folder_map.get(&f.id) {
            Some(existing) if existing.updated_at >= f.updated_at => {}
            Some(_) => {
                folder_map.insert(f.id.clone(), f.clone());
            }
            None => {
                folder_order.push(f.id.clone());
                folder_map.insert(f.id.clone(), f.clone());
            }
        }
    }
    let mut seen_folders = HashSet::new();
    let mut folders = Vec::new();
    for id in folder_order {
        if seen_folders.insert(id.clone()) {
            if let Some(f) = folder_map.remove(&id) {
                folders.push(f);
            }
        }
    }

    let mut by_id: BTreeMap<&str, &WhiteboardNotebook> = BTreeMap::new();
    for book in local.notebooks.iter().chain(&cloud.notebooks) {
        if tombstones.get(&book.id).is_some_and(|&ts| ts >= book.updated_at) {
            continue;
        }
        let current = by_id.entry(book.id.as_str()).or_insert(book);
        if (book.updated_at, &book.folder_id, book.order, &book.name, book.collapsed)
            > (current.updated_at, &current.folder_id, current.order, &current.name, current.collapsed)
        {
            *current = book;
        }
    }
    let mut notebooks: Vec<_> = by_id.values().copied().cloned().collect();
    notebooks.sort_by_key(|book| book.order);

    let mut deleted_map: HashMap<String, DeletedPageRecord> = HashMap::new();
    for rec in local.deleted_pages.iter().chain(&cloud.deleted_pages) {
        if tombstones.get(&rec.page.id).copied().unwrap_or(0) >= rec.deleted_at {
            continue;
        }
        match deleted_map.get(&rec.page.id) {
            Some(existing) if existing.deleted_at >= rec.deleted_at => {}
            _ => {
                deleted_map.insert(rec.page.id.clone(), rec.clone());
            }
        }
    }
    pages.retain(|p| {
        !deleted_map
            .get(&p.id)
            .is_some_and(|d| d.deleted_at > p.updated_at)
    });
    let live_pages: HashMap<&str, u64> = pages
        .iter()
        .map(|p| (p.id.as_str(), p.updated_at))
        .collect();
    let mut deleted_pages: Vec<DeletedPageRecord> = deleted_map
        .into_values()
        .filter(|d| {
            !live_pages
                .get(d.page.id.as_str())
                .is_some_and(|&live_ts| live_ts >= d.deleted_at)
        })
        .collect();
    deleted_pages.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at).then(a.page.id.cmp(&b.page.id)));

    let mut note_map: HashMap<String, QuickNoteRecord> = HashMap::new();
    for note in local.quick_notes.iter().chain(&cloud.quick_notes) {
        if tombstones.get(&note.id).copied().unwrap_or(0) >= note.updated_at {
            continue;
        }
        match note_map.get(&note.id) {
            Some(existing) if existing.updated_at >= note.updated_at => {}
            _ => {
                note_map.insert(note.id.clone(), note.clone());
            }
        }
    }
    let mut quick_notes: Vec<QuickNoteRecord> = note_map.into_values().collect();
    quick_notes.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then(b.updated_at.cmp(&a.updated_at))
            .then(a.id.cmp(&b.id))
    });

    let active_page_id = active_page_id
        .filter(|id| pages.iter().any(|p| p.id == *id))
        .or_else(|| pages.first().map(|p| p.id.clone()));

    let mut extensions = cloud.extensions.clone();
    for (k, v) in &local.extensions {
        extensions.insert(k.clone(), v.clone());
    }

    let mut merged = NotebookWorkspace {
        schema_version: WHITEBOARD_SCHEMA_VERSION,
        folders,
        notebooks,
        pages,
        deleted_pages,
        quick_notes,
        active_page_id,
        view_mode: local.view_mode,
        zen_mode: local.zen_mode,
        updated_at: local.updated_at.max(cloud.updated_at),
        extensions,
    };
    merged.normalize_hierarchy(tombstones);
    merged
}

fn data_url_mime_type(data_url: &str) -> String {
    if let Some(rest) = data_url.strip_prefix("data:") {
        let end = rest.find(|c| c == ';' || c == ',').unwrap_or(rest.len());
        let mime = rest[..end].trim();
        if !mime.is_empty() {
            return mime.to_string();
        }
    }
    "image/png".to_string()
}

/// Export a single whiteboard page into an Excalidraw-compatible JSON document (`.excalidraw`).
pub fn export_page_to_excalidraw_json(page: &WhiteboardPage) -> String {
    let mut files = serde_json::Map::new();
    let page_ts = if page.updated_at > 0 {
        page.updated_at
    } else {
        page.created_at
    };
    let elements: Vec<serde_json::Value> = page
        .elements
        .iter()
        .map(|el| {
            let fill_style = match el.style.fill_style {
                FillStyle::Solid => "solid",
                FillStyle::Hachure => "hachure",
                FillStyle::CrossHatch => "cross-hatch",
            };
            let stroke_style = match el.style.stroke_style {
                StrokeStyle::Solid => "solid",
                StrokeStyle::Dashed => "dashed",
                StrokeStyle::Dotted => "dotted",
            };
            let mut obj = serde_json::json!({
                "id": el.id,
                "x": el.x,
                "y": el.y,
                "width": el.width,
                "height": el.height,
                "angle": el.angle,
                "strokeColor": el.style.stroke_color,
                "backgroundColor": el.style.fill_color,
                "fillStyle": fill_style,
                "strokeWidth": el.style.stroke_width,
                "strokeStyle": stroke_style,
                "roughness": el.style.roughness,
                "opacity": (el.style.opacity * 100.0).round() as i64,
                "groupIds": el.group_ids,
                "locked": el.locked,
                "seed": el.seed,
                "roundness": if el.style.roundness > 0.0 {
                    serde_json::json!({ "type": 3, "value": el.style.roundness })
                } else {
                    serde_json::Value::Null
                },
                "isDeleted": false,
            });
            if let Some(map) = obj.as_object_mut() {
                match &el.kind {
                    ElementKind::Rectangle => {
                        map.insert("type".into(), "rectangle".into());
                    }
                    ElementKind::Diamond => {
                        map.insert("type".into(), "diamond".into());
                    }
                    ElementKind::Ellipse => {
                        map.insert("type".into(), "ellipse".into());
                    }
                    ElementKind::Line { points } => {
                        map.insert("type".into(), "line".into());
                        map.insert("points".into(), serde_json::json!(points));
                    }
                    ElementKind::Arrow {
                        points,
                        routing,
                        start_head,
                        end_head,
                        start_binding,
                        end_binding,
                    } => {
                        map.insert("type".into(), "arrow".into());
                        map.insert("points".into(), serde_json::json!(points));
                        map.insert(
                            "elbowed".into(),
                            serde_json::json!(matches!(routing, ArrowRouting::Elbow)),
                        );
                        map.insert(
                            "startArrowhead".into(),
                            arrowhead_to_excalidraw(*start_head),
                        );
                        map.insert("endArrowhead".into(), arrowhead_to_excalidraw(*end_head));
                        if let Some(b) = start_binding {
                            map.insert(
                                "startBinding".into(),
                                serde_json::json!({
                                    "elementId": b.element_id,
                                    "fixedPoint": b.fixed_point,
                                    "gap": b.gap,
                                }),
                            );
                        }
                        if let Some(b) = end_binding {
                            map.insert(
                                "endBinding".into(),
                                serde_json::json!({
                                    "elementId": b.element_id,
                                    "fixedPoint": b.fixed_point,
                                    "gap": b.gap,
                                }),
                            );
                        }
                    }
                    ElementKind::Freehand { points, pressures } => {
                        map.insert("type".into(), "freedraw".into());
                        map.insert("points".into(), serde_json::json!(points));
                        map.insert("pressures".into(), serde_json::json!(pressures));
                    }
                    ElementKind::Text {
                        text,
                        font_size,
                        font_family,
                        align,
                        wrap_width,
                    } => {
                        map.insert("type".into(), "text".into());
                        map.insert("text".into(), text.clone().into());
                        map.insert("fontSize".into(), serde_json::json!(font_size));
                        map.insert(
                            "fontFamily".into(),
                            serde_json::json!(match font_family {
                                FontFamily::Hand => 1,
                                FontFamily::Sans => 2,
                                FontFamily::Mono => 3,
                            }),
                        );
                        map.insert(
                            "textAlign".into(),
                            serde_json::json!(match align {
                                TextAlign::Left => "left",
                                TextAlign::Center => "center",
                                TextAlign::Right => "right",
                            }),
                        );
                        if let Some(w) = wrap_width {
                            map.insert(
                                "customData".into(),
                                serde_json::json!({ "wrapWidth": w }),
                            );
                        }
                    }
                    ElementKind::StickyNote {
                        text,
                        font_size,
                        font_family,
                        align,
                    } => {
                        map.insert("type".into(), "rectangle".into());
                        map.insert(
                            "customData".into(),
                            serde_json::json!({
                                "pdfStudioStickyNote": {
                                    "text": text,
                                    "fontSize": font_size,
                                    "fontFamily": font_family,
                                    "align": align
                                }
                            }),
                        );
                    }
                    ElementKind::Image {
                        data_url,
                        natural_width,
                        natural_height,
                        crop,
                        asset_id,
                    } => {
                        map.insert("type".into(), "image".into());
                        map.insert("status".into(), "saved".into());
                        map.insert("scale".into(), serde_json::json!([1, 1]));
                        if !data_url.is_empty() {
                            let file_id = format!("file_{}", el.id);
                            let ts = if el.updated_at > 0 { el.updated_at } else { page_ts };
                            map.insert("fileId".into(), file_id.clone().into());
                            files.insert(
                                file_id.clone(),
                                serde_json::json!({
                                    "id": file_id,
                                    "mimeType": data_url_mime_type(data_url),
                                    "dataURL": data_url,
                                    "created": ts,
                                    "lastRetrieved": ts,
                                }),
                            );
                        } else {
                            map.insert("fileId".into(), serde_json::Value::Null);
                        }
                        map.insert(
                            "customData".into(),
                            serde_json::json!({
                                "pdfStudio": {
                                    "kind": "image",
                                    "dataUrl": data_url,
                                    "naturalWidth": natural_width,
                                    "naturalHeight": natural_height,
                                    "crop": crop,
                                    "assetId": asset_id
                                }
                            }),
                        );
                    }
                    ElementKind::PdfDocument {
                        filename,
                        pages,
                        current_page,
                        total_pages,
                        natural_width,
                        natural_height,
                        asset_id,
                        cover_asset_id,
                    } => {
                        map.insert("type".into(), "image".into());
                        map.insert("status".into(), "saved".into());
                        map.insert("scale".into(), serde_json::json!([1, 1]));
                        let active_idx = (*current_page).min(pages.len().saturating_sub(1));
                        if let Some(page_url) = pages.get(active_idx).filter(|u| !u.is_empty()) {
                            let file_id = format!("pdf_{}_{}", el.id, active_idx);
                            let ts = if el.updated_at > 0 { el.updated_at } else { page_ts };
                            map.insert("fileId".into(), file_id.clone().into());
                            files.insert(
                                file_id.clone(),
                                serde_json::json!({
                                    "id": file_id,
                                    "mimeType": data_url_mime_type(page_url),
                                    "dataURL": page_url,
                                    "created": ts,
                                    "lastRetrieved": ts,
                                }),
                            );
                        } else {
                            map.insert("fileId".into(), serde_json::Value::Null);
                        }
                        map.insert(
                            "customData".into(),
                            serde_json::json!({
                                "pdfStudioPdfDocument": {
                                    "filename": filename,
                                    "pages": pages,
                                    "currentPage": current_page,
                                    "totalPages": (*total_pages).max(pages.len()).max(1),
                                    "naturalWidth": natural_width,
                                    "naturalHeight": natural_height,
                                    "assetId": asset_id,
                                    "coverAssetId": cover_asset_id
                                }
                            }),
                        );
                    }
                    ElementKind::Frame {
                        label,
                        clip_content,
                    } => {
                        map.insert("type".into(), "frame".into());
                        map.insert("name".into(), label.clone().into());
                        if *clip_content {
                            map.insert(
                                "customData".into(),
                                serde_json::json!({ "clipContent": true }),
                            );
                        }
                    }
                    ElementKind::FileCard {
                        filename,
                        mime,
                        size_bytes,
                        preview_text,
                        asset_id,
                    } => {
                        map.insert("type".into(), "rectangle".into());
                        map.insert(
                            "customData".into(),
                            serde_json::json!({
                                "pdfStudioFileCard": {
                                    "filename": filename,
                                    "mime": mime,
                                    "sizeBytes": size_bytes,
                                    "previewText": preview_text,
                                    "assetId": asset_id
                                }
                            }),
                        );
                    }
                    ElementKind::Custom(payload) => {
                        map.insert("type".into(), "rectangle".into());
                        map.insert(
                            "customData".into(),
                            serde_json::json!({
                                "pdfStudioCustom": payload
                            }),
                        );
                    }
                }
            }
            obj
        })
        .collect();

    let doc = serde_json::json!({
        "type": "excalidraw",
        "version": 2,
        "source": "pdf-studio-whiteboard",
        "elements": elements,
        "appState": {
            "viewBackgroundColor": page.background_color.as_deref().unwrap_or("#ffffff"),
            "gridSize": if page.grid_enabled { Some(page.grid_size) } else { None },
            "scrollX": page.camera.x,
            "scrollY": page.camera.y,
            "zoom": { "value": page.camera.zoom }
        },
        "files": files
    });
    serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".to_string())
}

fn arrowhead_to_excalidraw(head: Arrowhead) -> serde_json::Value {
    match head {
        Arrowhead::None => serde_json::Value::Null,
        Arrowhead::Arrow => serde_json::json!("arrow"),
        Arrowhead::Triangle => serde_json::json!("triangle"),
        Arrowhead::Dot => serde_json::json!("dot"),
        Arrowhead::Bar => serde_json::json!("bar"),
    }
}

fn arrowhead_from_excalidraw(val: Option<&serde_json::Value>) -> Arrowhead {
    match val.and_then(|v| v.as_str()) {
        Some("arrow") => Arrowhead::Arrow,
        Some("triangle") => Arrowhead::Triangle,
        Some("dot") => Arrowhead::Dot,
        Some("bar") => Arrowhead::Bar,
        _ => Arrowhead::None,
    }
}

/// Import either a native `NotebookWorkspace` JSON or an `.excalidraw` scene JSON.
pub fn import_notebook_or_excalidraw_json(
    raw: &str,
    now: u64,
) -> Result<NotebookWorkspace, String> {
    let val: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid JSON: {e}"))?;

    if val.get("pages").is_some() {
        let mut ws: NotebookWorkspace =
            serde_json::from_value(val).map_err(|e| format!("Invalid notebook schema: {e}"))?;
        if ws.pages.is_empty() {
            ws.pages.push(WhiteboardPage::new("page_1".into(), "Untitled Canvas".into(), now));
            ws.active_page_id = Some("page_1".into());
        }
        ws.normalize_hierarchy(&HashMap::new());
        return Ok(ws);
    }

    if val.get("type").and_then(|v| v.as_str()) == Some("excalidraw")
        || val.get("elements").and_then(|v| v.as_array()).is_some()
    {
        let mut page = WhiteboardPage::new("page_import".to_string(), "Imported Scene".to_string(), now);
        if let Some(app_state) = val.get("appState") {
            if let Some(bg) = app_state.get("viewBackgroundColor").and_then(|v| v.as_str()) {
                if !bg.is_empty() && bg != "#ffffff" {
                    page.background_color = Some(bg.to_string());
                }
            }
            if let Some(sx) = app_state.get("scrollX").and_then(|v| v.as_f64()) {
                page.camera.x = sx;
            }
            if let Some(sy) = app_state.get("scrollY").and_then(|v| v.as_f64()) {
                page.camera.y = sy;
            }
            if let Some(z) = app_state
                .get("zoom")
                .and_then(|z| z.get("value"))
                .and_then(|v| v.as_f64())
            {
                page.camera.zoom = z.clamp(0.1, 8.0);
            }
        }

        let files_map = val.get("files").and_then(|v| v.as_object());
        let resolve_file_data_url = |item: &serde_json::Value| -> Option<String> {
            let file_id = item.get("fileId").and_then(|v| v.as_str())?;
            let entry = files_map.and_then(|m| m.get(file_id))?;
            entry
                .get("dataURL")
                .or_else(|| entry.get("dataUrl"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
        };

        if let Some(arr) = val.get("elements").and_then(|v| v.as_array()) {
            for (idx, item) in arr.iter().enumerate() {
                if item.get("isDeleted").and_then(|v| v.as_bool()).unwrap_or(false) {
                    continue;
                }
                let id = item
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("imp_{idx}"));
                let x = item.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let y = item.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let width = item.get("width").and_then(|v| v.as_f64()).unwrap_or(100.0);
                let height = item.get("height").and_then(|v| v.as_f64()).unwrap_or(60.0);
                let angle = item.get("angle").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let seed = item
                    .get("seed")
                    .and_then(|v| v.as_u64())
                    .unwrap_or((idx as u64) + 1) as u32;
                let locked = item.get("locked").and_then(|v| v.as_bool()).unwrap_or(false);
                let group_ids = item
                    .get("groupIds")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|s| s.as_str().map(|x| x.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();

                let fill_style = match item.get("fillStyle").and_then(|v| v.as_str()) {
                    Some("solid") => FillStyle::Solid,
                    Some("cross-hatch") => FillStyle::CrossHatch,
                    _ => FillStyle::Hachure,
                };
                let stroke_style = match item.get("strokeStyle").and_then(|v| v.as_str()) {
                    Some("dashed") => StrokeStyle::Dashed,
                    Some("dotted") => StrokeStyle::Dotted,
                    _ => StrokeStyle::Solid,
                };
                let opacity_raw = item.get("opacity").and_then(|v| v.as_f64()).unwrap_or(100.0);
                let opacity = if opacity_raw > 1.0 {
                    (opacity_raw / 100.0).clamp(0.05, 1.0)
                } else {
                    opacity_raw.clamp(0.05, 1.0)
                };
                let roundness = item
                    .get("roundness")
                    .and_then(|r| {
                        r.get("value")
                            .and_then(|v| v.as_f64())
                            .or_else(|| if r.is_object() { Some(8.0) } else { None })
                    })
                    .unwrap_or(0.0);

                let style = ElementStyle {
                    stroke_color: item
                        .get("strokeColor")
                        .and_then(|v| v.as_str())
                        .unwrap_or("#1e1e1e")
                        .to_string(),
                    fill_color: item
                        .get("backgroundColor")
                        .and_then(|v| v.as_str())
                        .unwrap_or("transparent")
                        .to_string(),
                    fill_style,
                    stroke_width: item
                        .get("strokeWidth")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(2.0),
                    stroke_style,
                    roughness: item.get("roughness").and_then(|v| v.as_u64()).unwrap_or(1) as u8,
                    roundness,
                    opacity,
                    simulate_pressure: item
                        .get("simulatePressure")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true),
                    is_highlighter: item
                        .get("customData")
                        .and_then(|cd| cd.get("isHighlighter"))
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                };

                let parse_points = |v: Option<&serde_json::Value>| -> Vec<[f64; 2]> {
                    v.and_then(|a| a.as_array())
                        .map(|pts| {
                            pts.iter()
                                .filter_map(|p| {
                                    let arr = p.as_array()?;
                                    Some([arr.first()?.as_f64()?, arr.get(1)?.as_f64()?])
                                })
                                .collect()
                        })
                        .unwrap_or_else(|| vec![[0.0, 0.0], [width, height]])
                };

                let kind = if let Some(fc) = item
                    .get("customData")
                    .and_then(|cd| cd.get("pdfStudioFileCard"))
                {
                    ElementKind::FileCard {
                        filename: fc
                            .get("filename")
                            .and_then(|v| v.as_str())
                            .unwrap_or("File")
                            .to_string(),
                        mime: fc
                            .get("mime")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        size_bytes: fc.get("sizeBytes").and_then(|v| v.as_u64()).unwrap_or(0),
                        preview_text: fc
                            .get("previewText")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        asset_id: fc
                            .get("assetId")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty())
                            .map(|s| s.to_string()),
                    }
                } else if let Some(custom) = item
                    .get("customData")
                    .and_then(|cd| cd.get("pdfStudioCustom"))
                    .and_then(|c| serde_json::from_value::<CustomElementPayload>(c.clone()).ok())
                {
                    ElementKind::Custom(custom)
                } else {
                    match item.get("type").and_then(|v| v.as_str()).unwrap_or("rectangle") {
                        "diamond" => ElementKind::Diamond,
                        "ellipse" => ElementKind::Ellipse,
                        "line" => ElementKind::Line {
                            points: parse_points(item.get("points")),
                        },
                        "arrow" => {
                            let routing = if item
                                .get("elbowed")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false)
                            {
                                ArrowRouting::Elbow
                            } else {
                                ArrowRouting::Straight
                            };
                            let parse_binding = |v: Option<&serde_json::Value>| -> Option<ArrowBinding> {
                                let obj = v?.as_object()?;
                                let element_id = obj.get("elementId")?.as_str()?.to_string();
                                let fixed_point = obj
                                    .get("fixedPoint")
                                    .and_then(|fp| fp.as_array())
                                    .and_then(|arr| {
                                        if arr.len() >= 2 {
                                            Some([arr[0].as_f64()?, arr[1].as_f64()?])
                                        } else {
                                            None
                                        }
                                    })
                                    .unwrap_or([0.5, 0.5]);
                                let gap = obj.get("gap").and_then(|g| g.as_f64()).unwrap_or(6.0);
                                Some(ArrowBinding {
                                    element_id,
                                    fixed_point,
                                    gap,
                                })
                            };
                            ElementKind::Arrow {
                                points: parse_points(item.get("points")),
                                routing,
                                start_head: arrowhead_from_excalidraw(item.get("startArrowhead")),
                                end_head: arrowhead_from_excalidraw(item.get("endArrowhead")),
                                start_binding: parse_binding(item.get("startBinding")),
                                end_binding: parse_binding(item.get("endBinding")),
                            }
                        }
                        "freedraw" => ElementKind::Freehand {
                            points: parse_points(item.get("points")),
                            pressures: item
                                .get("pressures")
                                .and_then(|a| a.as_array())
                                .map(|ps| ps.iter().filter_map(|p| p.as_f64()).collect())
                                .unwrap_or_default(),
                        },
                        "text" => ElementKind::Text {
                            text: item
                                .get("text")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            font_size: item
                                .get("fontSize")
                                .and_then(|v| v.as_f64())
                                .unwrap_or(20.0),
                            font_family: match item.get("fontFamily").and_then(|v| v.as_u64()) {
                                Some(2) => FontFamily::Sans,
                                Some(3) => FontFamily::Mono,
                                _ => FontFamily::Hand,
                            },
                            align: match item.get("textAlign").and_then(|v| v.as_str()) {
                                Some("center") => TextAlign::Center,
                                Some("right") => TextAlign::Right,
                                _ => TextAlign::Left,
                            },
                            wrap_width: item
                                .get("customData")
                                .and_then(|c| c.get("wrapWidth"))
                                .and_then(|v| v.as_f64()),
                        },
                        "image" => {
                            let cd = item.get("customData");
                            if let Some(pdf_doc) = cd.and_then(|c| c.get("pdfStudioPdfDocument")) {
                                let filename = pdf_doc
                                    .get("filename")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("Document.pdf")
                                    .to_string();
                                let mut pages: Vec<String> = pdf_doc
                                    .get("pages")
                                    .and_then(|v| v.as_array())
                                    .map(|arr| {
                                        arr.iter()
                                            .filter_map(|p| p.as_str().map(|s| s.to_string()))
                                            .collect()
                                    })
                                    .unwrap_or_default();
                                if pages.is_empty() {
                                    if let Some(fallback_url) = resolve_file_data_url(item) {
                                        pages.push(fallback_url);
                                    }
                                }
                                let current_page = pdf_doc
                                    .get("currentPage")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0)
                                    as usize;
                                let total_pages = pdf_doc
                                    .get("totalPages")
                                    .and_then(|v| v.as_u64())
                                    .map(|v| v as usize)
                                    .unwrap_or_else(|| pages.len().max(1));
                                let nw = pdf_doc
                                    .get("naturalWidth")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(612) as u32;
                                let nh = pdf_doc
                                    .get("naturalHeight")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(792) as u32;
                                let asset_id = pdf_doc
                                    .get("assetId")
                                    .and_then(|v| v.as_str())
                                    .filter(|s| !s.is_empty())
                                    .map(|s| s.to_string());
                                let cover_asset_id = pdf_doc
                                    .get("coverAssetId")
                                    .and_then(|v| v.as_str())
                                    .filter(|s| !s.is_empty())
                                    .map(|s| s.to_string());
                                ElementKind::PdfDocument {
                                    filename,
                                    pages,
                                    current_page,
                                    total_pages,
                                    natural_width: nw,
                                    natural_height: nh,
                                    asset_id,
                                    cover_asset_id,
                                }
                            } else {
                                let ps = cd.and_then(|c| c.get("pdfStudio"));
                                let data_url = resolve_file_data_url(item)
                                    .or_else(|| {
                                        ps.and_then(|p| {
                                            p.get("dataUrl").or_else(|| p.get("dataURL"))
                                        })
                                        .and_then(|v| v.as_str())
                                        .filter(|s| !s.is_empty())
                                        .map(|s| s.to_string())
                                    })
                                    .or_else(|| {
                                        cd.and_then(|c| {
                                            c.get("dataUrl").or_else(|| c.get("dataURL"))
                                        })
                                        .and_then(|v| v.as_str())
                                        .filter(|s| !s.is_empty())
                                        .map(|s| s.to_string())
                                    })
                                    .unwrap_or_default();
                                let nw = ps
                                    .and_then(|p| p.get("naturalWidth"))
                                    .or_else(|| cd.and_then(|c| c.get("naturalWidth")))
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(width.max(1.0) as u64)
                                    as u32;
                                let nh = ps
                                    .and_then(|p| p.get("naturalHeight"))
                                    .or_else(|| cd.and_then(|c| c.get("naturalHeight")))
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(height.max(1.0) as u64)
                                    as u32;
                                let crop = ps
                                    .and_then(|p| p.get("crop"))
                                    .or_else(|| cd.and_then(|c| c.get("crop")))
                                    .and_then(|v| serde_json::from_value::<ImageCrop>(v.clone()).ok());
                                let asset_id = ps
                                    .and_then(|p| p.get("assetId"))
                                    .or_else(|| cd.and_then(|c| c.get("assetId")))
                                    .and_then(|v| v.as_str())
                                    .filter(|s| !s.is_empty())
                                    .map(|s| s.to_string());
                                ElementKind::Image {
                                    data_url,
                                    natural_width: nw,
                                    natural_height: nh,
                                    crop,
                                    asset_id,
                                }
                            }
                        }
                        "frame" => ElementKind::Frame {
                            label: item
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("Frame")
                                .to_string(),
                            clip_content: item
                                .get("customData")
                                .and_then(|c| c.get("clipContent"))
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false),
                        },
                        _ => {
                            if let Some(sn) = item
                                .get("customData")
                                .and_then(|c| c.get("pdfStudioStickyNote"))
                            {
                                ElementKind::StickyNote {
                                    text: sn
                                        .get("text")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                    font_size: sn
                                        .get("fontSize")
                                        .and_then(|v| v.as_f64())
                                        .unwrap_or(16.0),
                                    font_family: sn
                                        .get("fontFamily")
                                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                                        .unwrap_or_default(),
                                    align: sn
                                        .get("align")
                                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                                        .unwrap_or_default(),
                                }
                            } else {
                                ElementKind::Rectangle
                            }
                        }
                    }
                };

                page.elements.push(WhiteboardElement {
                    id,
                    x,
                    y,
                    width,
                    height,
                    angle,
                    seed,
                    style,
                    kind,
                    group_ids,
                    locked,
                    z_index: idx as i64,
                    updated_at: now,
                });
            }
        }

        let mut ws = NotebookWorkspace::fresh(now);
        ws.active_page_id = Some(page.id.clone());
        ws.pages = vec![page];
        ws.normalize_hierarchy(&HashMap::new());
        return Ok(ws);
    }

    Err("Unrecognized whiteboard/Excalidraw JSON format".to_string())
}
