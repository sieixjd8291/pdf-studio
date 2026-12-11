use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppMode {
    #[serde(rename = "dashboard")]
    Dashboard,
    #[serde(rename = "book-mapper")]
    BookMapper,
    #[serde(rename = "question-extractor")]
    QuestionExtractor,
    #[serde(rename = "latex-studio")]
    LatexStudio,
    #[serde(rename = "cam-scanner")]
    CamScanner,
    #[serde(rename = "assignment-maker")]
    AssignmentMaker,
    #[serde(rename = "whiteboard")]
    Whiteboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolMode {
    #[serde(rename = "book-mapper")]
    BookMapper,
    #[serde(rename = "question-extractor")]
    QuestionExtractor,
    #[serde(rename = "latex-studio")]
    LatexStudio,
    #[serde(rename = "cam-scanner")]
    CamScanner,
    #[serde(rename = "assignment-maker")]
    AssignmentMaker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityStatus {
    Success,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEntry {
    pub id: String,
    pub mode: ToolMode,
    pub file_name: String,
    pub timestamp: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    pub status: ActivityStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChapterSource {
    Outline,
    Toc,
    Heading,
    Ai,
    Manual,
    Font,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookChapter {
    pub chapter_index: i32,
    pub chapter_title: String,
    pub start_page: u32,
    pub end_page: u32,
    #[serde(rename = "pageCount", skip_serializing_if = "Option::is_none")]
    pub page_count: Option<u32>,
    #[serde(rename = "firstPagePreview", skip_serializing_if = "Option::is_none")]
    pub first_page_preview: Option<String>,
    #[serde(rename = "lastPagePreview", skip_serializing_if = "Option::is_none")]
    pub last_page_preview: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<ChapterSource>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookMappingResult {
    pub book_title: String,
    pub total_discovered_chapters: usize,
    pub chapters: Vec<BookChapter>,
    #[serde(rename = "totalPages", skip_serializing_if = "Option::is_none")]
    pub total_pages: Option<u32>,
    #[serde(rename = "detectionMethod", skip_serializing_if = "Option::is_none")]
    pub detection_method: Option<String>,
    #[serde(rename = "executionTimeMs", skip_serializing_if = "Option::is_none")]
    pub execution_time_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionValidation {
    pub is_valid: bool,
    pub is_text_truncated: bool,
    pub is_question_number_visible: bool,
    pub is_diagram_intact: bool,
    pub is_single_question_only: bool,
    pub readability_score: f64,
    pub suggestions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionDetection {
    pub id: String,
    pub page_index: usize,
    pub page_number: u32,
    pub question_index: u32,
    pub question_number_raw: String,
    pub title_summary: String,
    #[serde(rename = "box2D")]
    pub box_2d: [i32; 4],
    pub has_diagram: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagram_types: Option<Vec<String>>,
    pub confidence: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub_parts: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_continuation_from_prev_page: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continues_to_next_page: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub png_data_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jpg_data_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pdf_data_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop_width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop_height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validation: Option<QuestionValidation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PageStatus {
    Pending,
    Rendering,
    Analyzing,
    Completed,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageData {
    pub page_number: u32,
    pub width: u32,
    pub height: u32,
    pub canvas_data_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_fragment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detected_layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality_score: Option<f64>,
    pub status: PageStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub questions: Vec<QuestionDetection>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanQualityPreset {
    Small,
    Balanced,
    Best,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanPageSize {
    A4,
    Letter,
    Fit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanMargin {
    None,
    Small,
    Normal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColumnLayoutMode {
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "single")]
    Single,
    #[serde(rename = "two-column")]
    TwoColumn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NamingScheme {
    #[serde(rename = "index")]
    Index,
    #[serde(rename = "label")]
    Label,
    #[serde(rename = "page_index")]
    PageIndex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Png,
    Jpg,
    Pdf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractionSettings {
    pub render_scale: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding_mode: Option<String>,
    pub enable_pdf: bool,
    pub enable_ai_validation: bool,
    pub column_layout_mode: ColumnLayoutMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub naming_scheme: Option<NamingScheme>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_export_format: Option<ExportFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latex_auto_repair: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_quality_preset: Option<ScanQualityPreset>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_quality: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_page_size: Option<ScanPageSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_margin: Option<ScanMargin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_auto_orient_on_import: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_auto_crop_on_import: Option<bool>,
}

impl Default for ExtractionSettings {
    fn default() -> Self {
        Self {
            render_scale: 2,
            padding_mode: Some("auto".to_string()),
            enable_pdf: true,
            enable_ai_validation: false,
            column_layout_mode: ColumnLayoutMode::Auto,
            naming_scheme: Some(NamingScheme::Index),
            default_export_format: Some(ExportFormat::Jpg),
            latex_auto_repair: Some(true),
            scan_quality_preset: Some(ScanQualityPreset::Balanced),
            scan_quality: Some(88),
            scan_page_size: Some(ScanPageSize::Fit),
            scan_margin: Some(ScanMargin::None),
            scan_auto_orient_on_import: Some(true),
            scan_auto_crop_on_import: Some(true),
        }
    }
}
