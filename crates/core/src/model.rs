//! Document model shared by every stage of the pipeline.
//!
//! Geometry is in PDF points, origin top-left, y growing downward.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Rect {
    pub fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Self { x0, y0, x1, y1 }
    }

    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> f32 {
        self.y1 - self.y0
    }

    pub fn centre(&self) -> (f32, f32) {
        (self.x0 + self.width() / 2.0, self.y0 + self.height() / 2.0)
    }

    pub fn area(&self) -> f32 {
        self.width() * self.height()
    }

    /// Edges count as intersection: a shared border is not a gap.
    pub fn intersects(&self, other: &Rect) -> bool {
        self.x0 <= other.x1 && other.x0 <= self.x1 && self.y0 <= other.y1 && other.y0 <= self.y1
    }

    pub fn union(&self, other: &Rect) -> Rect {
        Rect::new(
            self.x0.min(other.x0),
            self.y0.min(other.y0),
            self.x1.max(other.x1),
            self.y1.max(other.y1),
        )
    }

    pub fn expand(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x0 - dx, self.y0 - dy, self.x1 + dx, self.y1 + dy)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageKind {
    Vector,
    Scanned,
}

/// What a page holds, once detection has run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PageLayout {
    /// A page that is one image: cover, photo, full-page scan with no text.
    Image,
    /// Text and no score region: front matter, prose, index.
    Text,
    /// Text and score regions, or any page that is both.
    #[default]
    Mixed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    Prose,
    Heading,
    /// A section title inside a page: taller than the body, mixed case.
    Subheading,
    /// A line that starts with a bullet or a number: part of a list.
    ListItem,
    /// Prose set beside a system, tied to the example rather than the flow.
    Note,
    /// A small page-top all-caps line: part of the page furniture, not content.
    RunningHeader,
    Caption,
    Footnote,
    /// A code listing or preformatted technical block. Never translated;
    /// preserves line breaks and indentation.
    Code,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextTranslation {
    pub language: String,
    /// True only for a block added to carry translated text from an image
    /// (text trapped inside a crop, a figure caption in the image). Such text
    /// starts with the literal `<<traducción>>` prefix.
    pub added: bool,
    /// Original block or region context id for an added block, when known.
    #[serde(default)]
    pub source_block: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextBlock {
    /// Stable per page; assigned by `build_blocks`, preserved by region edits.
    #[serde(default)]
    pub id: u32,
    pub rect: Rect,
    pub text: String,
    pub kind: BlockKind,
    #[serde(default)]
    pub translation: Option<TextTranslation>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Staff {
    pub ys: [f32; 5],
    pub x0: f32,
    pub x1: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct System {
    pub rect: Rect,
    pub staves: Vec<Staff>,
    pub angle_deg: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegionSource {
    Auto,
    Edited,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    /// 8-bit grayscale, the default and the smallest output.
    #[default]
    Grayscale,
    /// sRGB as the page renders it: tablets and monitors.
    Srgb,
    /// Pre-compensated for a Kaleido 3 colour e-ink panel.
    Kaleido3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RegionKind {
    /// A system plus the notation hanging off it.
    #[default]
    Score,
    /// A figure, diagram or photo: an image that owns every block it covers.
    Figure,
    /// A legible formula/expression segment: always an image, never prose.
    Formula,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MathInfo {
    /// True for a display equation, false for an inline expression.
    #[serde(default)]
    pub display: bool,
    /// Reserved for an optional later agent/translator-supplied LaTeX string.
    #[serde(default)]
    pub latex: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Region {
    pub id: u32,
    #[serde(default)]
    pub kind: RegionKind,
    pub rect: Rect,
    pub system_ids: Vec<u32>,
    pub caption: Option<String>,
    pub source: RegionSource,
    /// Manual crop rotation in degrees. `None` keeps the detected angle of the
    /// systems the region covers, which is 0 for a figure.
    #[serde(default)]
    pub angle_deg: Option<f32>,
    #[serde(default)]
    pub math: Option<MathInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStatus {
    /// Not looked at yet.
    #[default]
    Pending,
    /// Opened in the editor or edited.
    Visited,
    /// The user checked it.
    Resolved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingKind {
    /// An image placement or drawing cluster that looks like a photo or diagram.
    PossibleFigure,
    /// The page had systems but the region step kept none.
    ZeroRegions,
    /// A surviving text block whose centre sits inside a region.
    TextInsideRegion,
    /// A surviving text block that a region edge cuts through.
    RegionClipsBlock,
    /// A region whose height/width ratio is implausible for a staff.
    RegionAspectOutlier,
    /// A chord or notation label that no region contains.
    NotationOutsideRegion,
    /// A page that is only an image and produced no region.
    PageImageDropped,
    /// The text order jumps back to an earlier column or upwards in one.
    ScrambledReadingOrder,
    /// A system that needs more deskew than a crop can hide.
    AngleSpread,
    /// A scanned block that starts lowercase next to a taller glyph.
    MissingDropCap,
    /// Text that cannot be read: a block mostly of private-use or unmapped
    /// characters, or a scanned page whose OCR found almost nothing.
    IllegibleText,
}

/// Why a page needs a human decision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub kind: FindingKind,
    pub detail: String,
}

/// A reference to one item of a page's content flow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FlowRef {
    Text { block: u32 },
    Region { region: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageTranslationStatus {
    Pending,
    InProgress,
    Translated,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageTranslation {
    pub status: PageTranslationStatus,
    pub updated_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub index: u32,
    pub size: (f32, f32),
    pub kind: PageKind,
    pub columns: Vec<Rect>,
    pub text: Vec<TextBlock>,
    pub systems: Vec<System>,
    pub regions: Vec<Region>,
    /// Blocks that were part of a score (chords, lyrics) and left the text flow.
    pub absorbed_blocks: u32,
    /// The blocks themselves, kept so the review app can show and reassign them.
    #[serde(default)]
    pub absorbed: Vec<TextBlock>,
    /// Deskew angle applied to a scanned page; zero for vector pages.
    #[serde(default)]
    pub skew_deg: f32,
    /// Pages that need a human decision, computed at detection.
    #[serde(default)]
    pub findings: Vec<Finding>,
    /// Where the user is in the review queue for this page.
    #[serde(default)]
    pub review: ReviewStatus,
    /// Explicit page flow; `None` uses the derived order.
    #[serde(default)]
    pub flow: Option<Vec<FlowRef>>,
    #[serde(default)]
    pub translation: Option<PageTranslation>,
    #[serde(default)]
    pub text_repair: Option<PageTextRepair>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageTextRepair {
    pub version: u32,
    pub blocks: Vec<RepairedText>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepairedText {
    pub block: u32,
    pub original: String,
    pub repaired: String,
    pub rules: Vec<TextRepairRule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextRepairRule {
    MissingSpace,
    Ligature,
}

/// Where a chapter starts and what its nav entry says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChapterMark {
    pub page: u32,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub source: String,
    pub meta: Meta,
    pub pages: Vec<Page>,
    /// One mark per chapter-start page, in page order. Empty for projects
    /// written before chapter marks existed; the builder then falls back to
    /// the heading-based derivation.
    #[serde(default)]
    pub chapters: Vec<ChapterMark>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub title: String,
    pub author: Option<String>,
}
