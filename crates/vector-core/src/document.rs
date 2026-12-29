//! Document → Pages → Layers → Objects, plus document-level resources.

use crate::color::{Color, NamedColor, Palette};
use crate::object::{ObjId, ObjKind, Object};
use crate::style::Style;
use crate::units::{Measure, Unit};
use kurbo::{Affine, Point, Rect, Shape, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: u64,
    pub name: String,
    pub visible: bool,
    pub printable: bool,
    pub locked: bool,
    pub color: Color,
    pub objects: Vec<Object>,
    /// 0 a local layer; a master layer of the Master Page shown on 1 all pages, 2 odd pages,
    /// 3 even pages. Master layers are stored with the first page.
    #[serde(default)]
    pub master: u8,
}

impl Layer {
    pub fn new(id: u64, name: &str) -> Layer {
        Layer { id, name: name.to_string(), visible: true, printable: true, locked: false, color: Color::rgb(34, 31, 32), objects: vec![], master: 0 }
    }

    /// Whether this layer is drawn on page `page` (0-based): local layers on their own page,
    /// master layers on all, odd or even pages.
    pub fn shows_on(&self, page: usize) -> bool {
        match self.master {
            1 => true,
            2 => page % 2 == 0,
            3 => page % 2 == 1,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum GuideKind {
    Horizontal,
    Vertical,
    Angled(f64),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guide {
    pub kind: GuideKind,
    /// Position: y for horizontal, x for vertical, a point on the line for angled.
    pub pos: Point,
    pub locked: bool,
    pub color: Color,
    /// The preset that made it (`guide::GuidePreset`), 0 for none.
    #[serde(default)]
    pub preset: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub id: u64,
    pub name: String,
    pub width: f64,
    pub height: f64,
    pub layers: Vec<Layer>,
    pub background: Option<Color>,
    #[serde(default)]
    pub guides: Vec<Guide>,
}

impl Page {
    pub fn new(id: u64, layer_id: u64, w: f64, h: f64) -> Page {
        Page { id, name: String::new(), width: w, height: h, layers: vec![Layer::new(layer_id, "Layer 1")], background: None, guides: vec![] }
    }
    pub fn rect(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width, self.height)
    }
    pub fn is_landscape(&self) -> bool {
        self.width > self.height
    }
    pub fn all_objects(&self) -> impl Iterator<Item = &Object> {
        self.layers.iter().flat_map(|l| l.objects.iter())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GridKind {
    #[default]
    Lines,
    Dots,
}

fn three() -> u32 {
    3
}

fn half_inch() -> f64 {
    36.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DocSettings {
    pub unit: Unit,
    pub dpi: f64,
    /// Nudge distance in points.
    pub nudge: f64,
    pub super_nudge_mult: f64,
    pub micro_nudge_div: f64,
    pub duplicate_offset: Vec2,
    pub grid_spacing: Vec2,
    pub grid_kind: GridKind,
    pub grid_color: Color,
    pub grid_opacity: f64,
    pub show_grid: bool,
    pub show_rulers: bool,
    pub show_guides: bool,
    pub show_page_border: bool,
    pub show_bleed: bool,
    pub bleed: f64,
    pub snap_to_grid: bool,
    pub snap_to_guides: bool,
    pub snap_to_objects: bool,
    pub snap_to_page: bool,
    pub snap_off: bool,
    /// Ruler origin in page coordinates.
    pub ruler_origin: Point,
    /// The drawing scale (#180): the world length of one length on the page, 2 for 1:2. What it
    /// scales is only what is shown and typed ([`DocSettings::measure`]); the page stays as it is.
    pub drawing_scale: f64,
    /// The scale as it was picked or typed when that says more than the number (`1/4" = 1'`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub drawing_scale_name: String,
    /// No longer read: the application setting (Options ▸ Tools ▸ Pick, the property bar) is the only
    /// one the pick tool uses (#96). Kept so drawings that have it still load.
    pub treat_as_filled: bool,
    pub apply_to_all_pages: bool,
    pub pixel_grid: bool,
    pub facing_pages: bool,
    /// Color management settings chosen in Create a New Document.
    #[serde(default)]
    pub color: ColorSettings,
    /// Page view: false = single page, true = multipage.
    #[serde(default)]
    pub multipage_view: bool,
    /// Multipage view settings: 0 grid, 1 vertical, 2 horizontal, 3 custom; the grid columns and
    /// the spacing between pages in points.
    #[serde(default)]
    pub multipage_arrangement: u8,
    #[serde(default = "three")]
    pub multipage_columns: u32,
    #[serde(default = "half_inch")]
    pub multipage_spacing: f64,
    /// View ▸ Grid ▸ Baseline Grid, and the baseline spacing in points.
    #[serde(default)]
    pub show_baseline_grid: bool,
    #[serde(default = "default_baseline_spacing")]
    pub baseline_spacing: f64,
    /// View ▸ Snap To ▸ Baseline Grid and ▸ Pixels.
    #[serde(default)]
    pub snap_to_baseline: bool,
    #[serde(default)]
    pub snap_to_pixels: bool,
    /// View ▸ Page ▸ Printable Area.
    #[serde(default)]
    pub show_printable_area: bool,
    /// Layout ▸ Page Number Settings: start at number, start on page (1-based) and style
    /// (0 = 1, 2, 3; 1 = I, II, III; 2 = i, ii, iii; 3 = A, B, C; 4 = a, b, c).
    #[serde(default = "one")]
    pub page_number_start: u32,
    #[serde(default = "one")]
    pub page_number_from: u32,
    #[serde(default)]
    pub page_number_style: u8,
}

fn one() -> u32 {
    1
}

fn roman(mut n: u32) -> String {
    const T: [(u32, &str); 13] = [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
    let mut s = String::new();
    for (v, r) in T {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

fn letters(mut n: u32) -> String {
    let mut s = vec![];
    while n > 0 {
        n -= 1;
        s.push(b'A' + (n % 26) as u8);
        n /= 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// The page number shown on page `index` (0-based); empty before the "start on page" page.
pub fn page_number_label(index: usize, start: u32, from: u32, style: u8) -> String {
    let pos = index as u32 + 1;
    if pos < from.max(1) {
        return String::new();
    }
    let n = start.max(1) + (pos - from.max(1));
    match style {
        1 => roman(n),
        2 => roman(n).to_lowercase(),
        3 => letters(n),
        4 => letters(n).to_lowercase(),
        _ => n.to_string(),
    }
}

fn default_baseline_spacing() -> f64 {
    14.0
}

/// Rendering intent used when converting between color spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RenderingIntent {
    Perceptual,
    #[default]
    RelativeColorimetric,
    Saturation,
    AbsoluteColorimetric,
}

impl RenderingIntent {
    pub const ALL: [RenderingIntent; 4] = [RenderingIntent::Perceptual, RenderingIntent::RelativeColorimetric, RenderingIntent::Saturation, RenderingIntent::AbsoluteColorimetric];

    pub fn name(self) -> &'static str {
        match self {
            RenderingIntent::Perceptual => "Perceptual",
            RenderingIntent::RelativeColorimetric => "Relative colorimetric",
            RenderingIntent::Saturation => "Saturation",
            RenderingIntent::AbsoluteColorimetric => "Absolute colorimetric",
        }
    }
}

pub const DEFAULT_RGB_PROFILE: &str = "sRGB IEC61966-2.1";
pub const DEFAULT_CMYK_PROFILE: &str = "U.S. Web Coated (SWOP) v2";
pub const DEFAULT_GRAY_PROFILE: &str = "Dot Gain 20%";

/// Document color settings (primary color mode and the color profiles).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorSettings {
    /// Primary color mode: true = CMYK, false = RGB.
    pub cmyk: bool,
    pub rgb_profile: String,
    pub cmyk_profile: String,
    pub gray_profile: String,
    pub intent: RenderingIntent,
}

impl Default for ColorSettings {
    fn default() -> Self {
        ColorSettings {
            cmyk: true,
            rgb_profile: DEFAULT_RGB_PROFILE.into(),
            cmyk_profile: DEFAULT_CMYK_PROFILE.into(),
            gray_profile: DEFAULT_GRAY_PROFILE.into(),
            intent: RenderingIntent::RelativeColorimetric,
        }
    }
}

impl ColorSettings {
    /// "sRGB IEC61966-2.1; U.S. Web Coated (SWOP) v2; Dot Gain 20%".
    pub fn summary(&self) -> String {
        format!("{}; {}; {}", self.rgb_profile, self.cmyk_profile, self.gray_profile)
    }
}

impl DocSettings {
    /// The drawing scale in effect: pixels have none, and a number that can't be a scale is 1:1.
    pub fn scale(&self) -> f64 {
        let n = self.drawing_scale;
        if self.unit != Unit::Pixels && n.is_finite() && n > 0.0 {
            n
        } else {
            1.0
        }
    }

    /// How the lengths in this drawing read: positions, sizes, distances and outline widths are
    /// at world size. Page and text sizes stay as they are on paper (`dpi` alone).
    pub fn measure(&self) -> Measure {
        Measure { dpi: self.dpi, scale: self.scale() }
    }

    /// The drawing scale as it is shown: "1:50", or as it was picked or typed.
    pub fn scale_text(&self) -> String {
        match crate::scale::parse(&self.drawing_scale_name) {
            Some(n) if crate::scale::same(n, self.drawing_scale) => self.drawing_scale_name.clone(),
            _ if self.drawing_scale.is_finite() && self.drawing_scale > 0.0 => crate::scale::text(self.drawing_scale),
            _ => crate::scale::text(1.0),
        }
    }

    /// Takes a scale as it was picked or typed; false when it can't be read.
    pub fn set_scale(&mut self, text: &str) -> bool {
        let Some(n) = crate::scale::parse(text) else { return false };
        self.drawing_scale = n;
        // 1:50 says no more than the number
        self.drawing_scale_name = if text.contains('=') { crate::scale::typical_name(text).unwrap_or(text.trim()).to_string() } else { String::new() };
        true
    }
}

impl Default for DocSettings {
    fn default() -> Self {
        DocSettings {
            unit: Unit::Inches,
            dpi: 300.0,
            nudge: 7.2,
            super_nudge_mult: 2.0,
            micro_nudge_div: 2.0,
            duplicate_offset: Vec2::new(18.0, 18.0),
            grid_spacing: Vec2::new(18.0, 18.0),
            grid_kind: GridKind::Lines,
            grid_color: Color::rgb(160, 160, 160),
            grid_opacity: 40.0,
            show_grid: false,
            show_rulers: true,
            show_guides: true,
            show_page_border: true,
            show_bleed: false,
            bleed: 0.0,
            snap_to_grid: false,
            snap_to_guides: true,
            snap_to_objects: true,
            snap_to_page: false,
            snap_off: false,
            ruler_origin: Point::ZERO,
            drawing_scale: 1.0,
            drawing_scale_name: String::new(),
            treat_as_filled: false,
            apply_to_all_pages: true,
            pixel_grid: false,
            facing_pages: false,
            color: ColorSettings::default(),
            multipage_view: false,
            multipage_arrangement: 0,
            multipage_columns: 3,
            multipage_spacing: 36.0,
            show_baseline_grid: false,
            baseline_spacing: default_baseline_spacing(),
            snap_to_baseline: false,
            snap_to_pixels: false,
            show_printable_area: false,
            page_number_start: 1,
            page_number_from: 1,
            page_number_style: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolDef {
    pub id: u64,
    pub name: String,
    pub objects: Vec<Object>,
    /// The symbol library file this symbol is linked to (Symbol ▸ Update from Link).
    #[serde(default)]
    pub link: Option<String>,
}

/// A pattern made with Object ▸ Create ▸ Pattern Fill.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NamedPattern {
    pub name: String,
    pub fill: crate::style::PatternFill,
    /// The objects a vector pattern was made from, with the tile's top-left corner at (0, 0):
    /// what the pattern document shows when the pattern is edited.
    #[serde(default)]
    pub source: Vec<crate::object::Object>,
}

/// The objects of a vector pattern's tile (`Document::pattern_tiles`), shared by every fill
/// whose source names it. The fills' `image` is this tile drawn; it is drawn again whenever the
/// objects change, and `revision` counts those changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PatternTile {
    #[serde(default)]
    pub name: String,
    /// The objects that draw one tile, in tile coordinates: the tile's top-left corner at
    /// (0, 0), y down, points.
    pub objects: Vec<Object>,
    /// The tile's size in points.
    pub width: f64,
    pub height: f64,
    /// The color under the objects (CorelDRAW 4 draws its vector patterns on white); `None`
    /// leaves the tile transparent where there are no objects.
    #[serde(default)]
    pub background: Option<Color>,
    #[serde(default)]
    pub revision: u64,
}

/// A color harmony (Color Styles docker): its color styles and the harmony rule that relates
/// their hues (0 Custom, 1 Analogous - Accented, 2 Analogous, 3 Complementary, 4 Monochromatic,
/// 5 Tetrad, 6 Triad).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ColorHarmony {
    pub name: String,
    #[serde(default)]
    pub rule: u8,
    #[serde(default)]
    pub styles: Vec<NamedColor>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectStyle {
    pub name: String,
    pub style: Style,
    /// 0 a style set (outline, fill and transparency); a style of 1 the outline, 2 the fill,
    /// 3 the transparency.
    #[serde(default)]
    pub kind: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DocInfo {
    pub title: String,
    pub subject: String,
    pub author: String,
    pub copyright: String,
    pub keywords: String,
    pub notes: String,
    pub rating: u8,
    /// Document language (File ▸ Document Properties ▸ Language).
    #[serde(default = "default_language")]
    pub language: String,
}

fn default_language() -> String {
    "English (United States)".into()
}

impl Default for DocInfo {
    fn default() -> Self {
        DocInfo { title: String::new(), subject: String::new(), author: String::new(), copyright: String::new(), keywords: String::new(), notes: String::new(), rating: 0, language: default_language() }
    }
}

/// The kind of a print merge column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MergeKind {
    #[default]
    Text,
    Numeric,
    /// A path to an image file.
    Path,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergeField {
    pub name: String,
    pub kind: MergeKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergeRecord {
    pub selected: bool,
    pub values: Vec<String>,
}

/// Print merge data (File ▸ Print Merge): the columns and records of the data source. Text
/// in the document marks a field with its column name in guillemets: «Name».
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PrintMerge {
    pub fields: Vec<MergeField>,
    pub records: Vec<MergeRecord>,
    /// The file the data was imported from, if any.
    #[serde(default)]
    pub source: Option<String>,
}

impl PrintMerge {
    /// The field marker put in text: «Name».
    pub fn marker(name: &str) -> String {
        format!("\u{ab}{name}\u{bb}")
    }

    /// Text with each «field» replaced by the record's value.
    pub fn fill(&self, text: &str, record: &MergeRecord) -> String {
        let mut out = text.to_string();
        for (i, f) in self.fields.iter().enumerate() {
            out = out.replace(&Self::marker(&f.name), record.values.get(i).map(|s| s.as_str()).unwrap_or(""));
        }
        out
    }

    /// Read a data source: CSV (a header row, comma or tab separated) or the text format
    /// (line 1 = number of fields, line 2 = `\Field1\\Field2\`, one record per line in the same
    /// form). A field name starting with `@` is an image path column.
    pub fn parse(text: &str) -> PrintMerge {
        let text = text.trim_start_matches('\u{feff}');
        let mut lines = text.lines().filter(|l| !l.trim().is_empty());
        let mut pm = PrintMerge::default();
        let Some(first) = lines.next() else { return pm };
        let backslash = first.trim().parse::<usize>().is_ok();
        let split = |l: &str| -> Vec<String> {
            if backslash {
                l.trim().trim_matches('\\').split("\\\\").map(|s| s.to_string()).collect()
            } else {
                let sep = if l.contains('\t') { '\t' } else { ',' };
                split_csv(l, sep)
            }
        };
        let header = if backslash { lines.next().map(split).unwrap_or_default() } else { split(first) };
        for h in header {
            let (name, kind) = match h.strip_prefix('@') {
                Some(n) => (n.to_string(), MergeKind::Path),
                None => (h.clone(), MergeKind::Text),
            };
            pm.fields.push(MergeField { name: name.trim().to_string(), kind });
        }
        for l in lines {
            let mut values = split(l);
            values.resize(pm.fields.len(), String::new());
            pm.records.push(MergeRecord { selected: true, values });
        }
        pm
    }

    /// The data as CSV, with a header row and a byte order mark.
    pub fn to_csv(&self, selected_only: bool) -> String {
        let q = |s: &str| if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
        let mut out = String::from("\u{feff}");
        let head: Vec<String> = self.fields.iter().map(|f| q(&if f.kind == MergeKind::Path { format!("@{}", f.name) } else { f.name.clone() })).collect();
        out.push_str(&head.join(","));
        out.push_str("\r\n");
        for r in self.records.iter().filter(|r| r.selected || !selected_only) {
            let v: Vec<String> = r.values.iter().map(|s| q(s)).collect();
            out.push_str(&v.join(","));
            out.push_str("\r\n");
        }
        out
    }
}

fn split_csv(line: &str, sep: char) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => out.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    out.push(cur);
    out
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    #[test]
    fn csv_and_text_sources() {
        let pm = PrintMerge::parse("Name,@Photo\r\n\"Smith, J\",a.png\r\nLee,b.png\r\n");
        assert_eq!(pm.fields.len(), 2);
        assert_eq!(pm.fields[1].kind, MergeKind::Path);
        assert_eq!(pm.records[0].values[0], "Smith, J");
        let t = PrintMerge::parse("2\n\\Name\\\\City\\\n\\Ann\\\\Rome\\\n");
        assert_eq!(t.fields[1].name, "City");
        assert_eq!(t.records[0].values, vec!["Ann", "Rome"]);
        assert_eq!(t.fill("Hi «Name» from «City»", &t.records[0]), "Hi Ann from Rome");
        let back = PrintMerge::parse(&pm.to_csv(false));
        assert_eq!(back.records, pm.records);
    }
}

/// Raw image data stored once per document (RGBA8, premultiplied = false).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    #[serde(skip)]
    pub rgba: Arc<Vec<u8>>,
    /// Original encoded bytes (PNG/JPEG), kept for lossless saving.
    #[serde(skip)]
    pub encoded: Arc<Vec<u8>>,
    pub format: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub id: u64,
    pub author: String,
    pub text: String,
    pub pos: Point,
    pub page: u64,
    pub resolved: bool,
    pub replies: Vec<(String, String)>,
    /// The mark: 0 note, 1 arrow, 2 highlighter, 3 freehand, 4 rectangle, 5 ellipse.
    #[serde(default)]
    pub mark: u8,
    /// The mark's points after `pos`: the arrow's end, the stroke, the opposite corner.
    #[serde(default)]
    pub pts: Vec<Point>,
    #[serde(default = "comment_color")]
    pub color: Color,
    #[serde(default = "comment_width")]
    pub width: f64,
    /// Fill of a rectangle or ellipse mark.
    #[serde(default)]
    pub fill: Option<Color>,
    #[serde(default)]
    pub date: String,
}

fn comment_color() -> Color {
    Color::rgb(0xe5, 0x2b, 0x2b)
}

fn comment_width() -> f64 {
    1.5
}

impl Comment {
    /// A comment of `mark` at `pts` (the first point is the position), in the mark's default style.
    pub fn new(id: u64, page: u64, author: String, mark: u8, pts: &[Point]) -> Comment {
        let (color, width) = if mark == 2 { (Color::rgb(0xff, 0xe6, 0x00), 12.0) } else { (comment_color(), comment_width()) };
        Comment { id, author, text: String::new(), pos: pts.first().copied().unwrap_or_default(), page, resolved: false, replies: vec![], mark, pts: pts.iter().skip(1).copied().collect(), color, width, fill: None, date: String::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedView {
    pub name: String,
    pub page: usize,
    pub zoom: f64,
    pub center: Point,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub version: u32,
    pub pages: Vec<Page>,
    pub settings: DocSettings,
    pub info: DocInfo,
    /// Document palette (colors stored with the document).
    pub palette: Vec<NamedColor>,
    pub color_styles: Vec<NamedColor>,
    /// Color harmonies: folders of color styles that change together.
    #[serde(default)]
    pub color_harmonies: Vec<ColorHarmony>,
    pub object_styles: Vec<ObjectStyle>,
    pub symbols: Vec<SymbolDef>,
    /// Image store; pixel data is saved separately by the file format.
    pub images: BTreeMap<u64, ImageData>,
    pub master_guides: Vec<Guide>,
    pub comments: Vec<Comment>,
    pub views: Vec<SavedView>,
    /// Object data field names (Object Data docker).
    pub data_fields: Vec<String>,
    /// Print merge data (File ▸ Print Merge).
    #[serde(default)]
    pub print_merge: Option<PrintMerge>,
    /// Arrowheads made with Object ▸ Create ▸ Arrowhead that this document uses.
    #[serde(default)]
    pub arrowheads: Vec<crate::style::CustomArrow>,
    /// Patterns made with Object ▸ Create ▸ Pattern Fill.
    #[serde(default)]
    pub patterns: Vec<NamedPattern>,
    /// The objects of vector pattern tiles, by the id their fills' `PatternSource::Tile` names.
    #[serde(default)]
    pub pattern_tiles: BTreeMap<u64, PatternTile>,
    /// Externally linked images: image id → the source file (Sources docker).
    #[serde(default)]
    pub links: BTreeMap<u64, String>,
    /// The color mode of bitmaps converted by Bitmaps ▸ Mode (image id → mode index; RGB when
    /// absent).
    #[serde(default)]
    pub image_modes: BTreeMap<u64, u8>,
    /// Bitmaps ▸ Inflate Bitmap ▸ Auto Inflate Bitmap turned off: a bitmap's effects stay
    /// inside its edges.
    #[serde(default)]
    pub bitmap_no_inflate: bool,
    next_id: u64,
    /// What dimensions have to catch up with (#179).
    #[serde(skip)]
    pub(crate) trail: crate::dimensions::Trail,
    /// Where the last object looked for was (see [`Document::place`]).
    #[serde(skip)]
    last_place: LastPlace,
}

/// The page, the layer and the index there of the object of a layer that was looked for last. Only a
/// hint of where to look first: it may be wrong, and it is no part of what a document is.
#[derive(Default)]
struct LastPlace([AtomicUsize; 3]);

impl LastPlace {
    fn get(&self) -> (usize, usize, usize) {
        let [p, l, i] = &self.0;
        (p.load(Ordering::Relaxed), l.load(Ordering::Relaxed), i.load(Ordering::Relaxed))
    }

    fn set(&self, (p, l, i): (usize, usize, usize)) {
        for (to, v) in self.0.iter().zip([p, l, i]) {
            to.store(v, Ordering::Relaxed);
        }
    }
}

impl Clone for LastPlace {
    fn clone(&self) -> LastPlace {
        let new = LastPlace::default();
        new.set(self.get());
        new
    }
}

impl PartialEq for LastPlace {
    fn eq(&self, _: &LastPlace) -> bool {
        true
    }
}

impl std::fmt::Debug for LastPlace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("..")
    }
}

impl Default for Document {
    fn default() -> Self {
        Document::new(612.0, 792.0)
    }
}

impl Document {
    /// Marks curves whose ends meet as closed (see [`crate::path::NodePath::repair_closure`]). The
    /// loaders call it, so drawings saved before 0.5.3 get their converted ellipses back (#97).
    pub fn repair_closure(&mut self) {
        let fix = |o: &mut Object| {
            o.walk_mut(&mut |x| {
                if let ObjKind::Path(np) = &mut x.kind {
                    np.repair_closure();
                }
            })
        };
        for o in self.pages.iter_mut().flat_map(|p| p.layers.iter_mut()).flat_map(|l| l.objects.iter_mut()) {
            fix(o);
        }
        for o in self.symbols.iter_mut().flat_map(|s| s.objects.iter_mut()) {
            fix(o);
        }
    }

    pub const FORMAT_VERSION: u32 = 1;

    pub fn new(w: f64, h: f64) -> Document {
        let mut d = Document {
            version: Self::FORMAT_VERSION,
            pages: vec![],
            settings: DocSettings::default(),
            info: DocInfo::default(),
            palette: vec![],
            color_styles: vec![],
            color_harmonies: vec![],
            object_styles: vec![],
            symbols: vec![],
            images: BTreeMap::new(),
            master_guides: vec![],
            comments: vec![],
            views: vec![],
            data_fields: vec!["Name".into(), "Cost".into(), "Comments".into(), "CDRStaticID".into()],
            print_merge: None,
            arrowheads: vec![],
            patterns: vec![],
            pattern_tiles: BTreeMap::new(),
            links: BTreeMap::new(),
            image_modes: BTreeMap::new(),
            bitmap_no_inflate: false,
            next_id: 1,
            trail: Default::default(),
            last_place: Default::default(),
        };
        let pid = d.new_id();
        let lid = d.new_id();
        d.pages.push(Page::new(pid, lid, w, h));
        d
    }

    /// The document without what `SharedDoc` keeps apart: the objects of its layers, its symbols and
    /// pattern tiles, and the trail.
    pub(crate) fn without_objects(&self) -> Document {
        let page = |p: &Page| Page {
            id: p.id,
            name: p.name.clone(),
            width: p.width,
            height: p.height,
            layers: p.layers.iter().map(|l| Layer { id: l.id, name: l.name.clone(), visible: l.visible, printable: l.printable, locked: l.locked, color: l.color, objects: vec![], master: l.master }).collect(),
            background: p.background,
            guides: p.guides.clone(),
        };
        Document {
            version: self.version,
            pages: self.pages.iter().map(page).collect(),
            settings: self.settings.clone(),
            info: self.info.clone(),
            palette: self.palette.clone(),
            color_styles: self.color_styles.clone(),
            color_harmonies: self.color_harmonies.clone(),
            object_styles: self.object_styles.clone(),
            symbols: vec![],
            images: self.images.clone(),
            master_guides: self.master_guides.clone(),
            comments: self.comments.clone(),
            views: self.views.clone(),
            data_fields: self.data_fields.clone(),
            print_merge: self.print_merge.clone(),
            arrowheads: self.arrowheads.clone(),
            patterns: self.patterns.clone(),
            pattern_tiles: BTreeMap::new(),
            links: self.links.clone(),
            image_modes: self.image_modes.clone(),
            bitmap_no_inflate: self.bitmap_no_inflate,
            next_id: self.next_id,
            trail: Default::default(),
            last_place: Default::default(),
        }
    }

    /// Whether the documents are equal but for the ids they gave.
    pub(crate) fn same_but_ids(&self, other: &Document) -> bool {
        let mut other = other.clone();
        other.next_id = self.next_id;
        other.palette = self.palette.clone();
        *self == other
    }

    /// The id the next new object gets.
    pub fn next_id_value(&self) -> u64 {
        self.next_id
    }

    /// New ids start at `n` or later (ids taken over from another document stay unique).
    pub fn reserve_ids_below(&mut self, n: u64) {
        self.next_id = self.next_id.max(n);
    }

    /// Another state of this document takes its place (Undo, Redo, Revert). The ids given since then
    /// aren't given again: what still belongs to an object that is gone must not reach another one.
    pub fn go_back_to(&mut self, state: Document) {
        let next = self.next_id;
        *self = state;
        self.reserve_ids_below(next);
    }

    pub fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn ensure_next_id(&mut self) {
        let mut max = self.next_id;
        for p in &self.pages {
            max = max.max(p.id + 1);
            for l in &p.layers {
                max = max.max(l.id + 1);
                for o in &l.objects {
                    o.walk(&mut |x| max = max.max(x.id + 1));
                }
            }
        }
        for s in &self.symbols {
            max = max.max(s.id + 1);
            for o in &s.objects {
                o.walk(&mut |x| max = max.max(x.id + 1));
            }
        }
        for k in self.images.keys() {
            max = max.max(k + 1);
        }
        for (k, t) in &self.pattern_tiles {
            max = max.max(k + 1);
            for o in &t.objects {
                o.walk(&mut |x| max = max.max(x.id + 1));
            }
        }
        for c in &self.comments {
            max = max.max(c.id + 1);
        }
        self.next_id = max;
    }

    /// Give fresh ids to an object tree (used for paste/duplicate).
    pub fn reassign_ids(&mut self, o: &mut Object) {
        let mut next = self.next_id;
        let copies = &mut self.trail.copies;
        let first = copies.len();
        o.walk_mut(&mut |x| {
            copies.push((x.id, next));
            x.id = next;
            next += 1;
        });
        self.next_id = next;
        crate::dimensions::relink_copy(o, &self.trail.copies[first..]);
    }

    pub fn add_page(&mut self, at: usize, w: f64, h: f64) -> usize {
        let pid = self.new_id();
        let mut p = Page::new(pid, 0, w, h);
        // copy layer structure from page 0
        p.layers.clear();
        let names: Vec<(String, bool, bool, bool)> = self
            .pages
            .first()
            .map(|pg| pg.layers.iter().filter(|l| l.master == 0).map(|l| (l.name.clone(), l.visible, l.printable, l.locked)).collect())
            .unwrap_or_else(|| vec![("Layer 1".into(), true, true, false)]);
        for (n, v, pr, lk) in names {
            let lid = self.new_id();
            let mut l = Layer::new(lid, &n);
            l.visible = v;
            l.printable = pr;
            l.locked = lk;
            p.layers.push(l);
        }
        let at = at.min(self.pages.len());
        self.pages.insert(at, p);
        at
    }

    pub fn page_name(&self, i: usize) -> String {
        let p = &self.pages[i];
        if p.name.is_empty() {
            format!("Page {}", i + 1)
        } else {
            p.name.clone()
        }
    }

    /// The object of a layer that is `id` or has it inside: (page, layer, index). It looks first where
    /// the last one was and beside it: what is done to thousands of selected objects looks for one
    /// after the other, and walking the document for each of them took most of the time (#200).
    fn place(&self, id: ObjId) -> Option<(usize, usize, usize)> {
        let (p, l, i) = self.last_place.get();
        if let Some(layer) = self.pages.get(p).and_then(|pg| pg.layers.get(l)) {
            let objs = &layer.objects;
            let len = objs.len();
            let mut found = None;
            for j in [i, i.wrapping_add(1), i.wrapping_sub(1)] {
                if objs.get(j).is_some_and(|o| o.find(id).is_some()) {
                    found = Some(j);
                    break;
                }
            }
            if found.is_none() && i.saturating_add(2) < len {
                found = objs[i + 2..].iter().position(|o| o.find(id).is_some()).map(|k| i + 2 + k);
            }
            if found.is_none() {
                let end = i.saturating_sub(1).min(len);
                found = objs[..end].iter().rposition(|o| o.find(id).is_some());
            }
            if let Some(oi) = found {
                self.last_place.set((p, l, oi));
                return Some((p, l, oi));
            }
        }
        for (pi, pg) in self.pages.iter().enumerate() {
            for (li, layer) in pg.layers.iter().enumerate() {
                if (pi, li) == (p, l) {
                    continue;
                }
                if let Some(oi) = layer.objects.iter().position(|o| o.find(id).is_some()) {
                    self.last_place.set((pi, li, oi));
                    return Some((pi, li, oi));
                }
            }
        }
        None
    }

    pub fn find(&self, id: ObjId) -> Option<&Object> {
        let (p, l, i) = self.place(id)?;
        self.pages[p].layers[l].objects[i].find(id)
    }

    pub fn find_mut(&mut self, id: ObjId) -> Option<&mut Object> {
        let (p, l, i) = self.place(id)?;
        self.pages[p].layers[l].objects[i].find_mut(id)
    }

    /// Location of a top-level object: (page, layer, index).
    pub fn locate(&self, id: ObjId) -> Option<(usize, usize, usize)> {
        self.place(id).filter(|&(p, l, i)| self.pages[p].layers[l].objects[i].id == id)
    }

    /// Path of indices to an object possibly nested in groups: top-level location + child chain.
    pub fn parent_of(&self, id: ObjId) -> Option<ObjId> {
        fn rec(o: &Object, id: ObjId) -> Option<ObjId> {
            for c in o.children() {
                if c.id == id {
                    return Some(o.id);
                }
                if let Some(x) = rec(c, id) {
                    return Some(x);
                }
            }
            None
        }
        let (p, l, i) = self.place(id)?;
        rec(&self.pages[p].layers[l].objects[i], id)
    }

    /// The object of a layer that is `id` or has it inside.
    pub(crate) fn holder(&self, id: ObjId) -> Option<&Object> {
        let (p, l, i) = self.place(id)?;
        Some(&self.pages[p].layers[l].objects[i])
    }

    /// Top-level ancestor of an object.
    pub fn top_level_of(&self, id: ObjId) -> Option<ObjId> {
        self.holder(id).map(|o| o.id)
    }

    /// Remove an object anywhere in the tree; returns it.
    pub fn remove(&mut self, id: ObjId) -> Option<Object> {
        fn inside(o: &mut Object, id: ObjId) -> Option<Object> {
            let list = match &mut o.kind {
                ObjKind::Group(c) => c,
                ObjKind::PowerClip { contents, .. } => contents,
                _ => return None,
            };
            if let Some(i) = list.iter().position(|o| o.id == id) {
                return Some(list.remove(i));
            }
            list.iter_mut().find_map(|o| inside(o, id))
        }
        let (p, l, i) = self.place(id)?;
        let list = &mut self.pages[p].layers[l].objects;
        if list[i].id == id {
            return Some(list.remove(i));
        }
        inside(&mut list[i], id)
    }

    /// Remove the objects of the layers that `gone` picks, not looking inside groups. All at once:
    /// thousands of them removed one after the other move the objects behind them each time.
    pub fn remove_top_level(&mut self, mut gone: impl FnMut(&Object) -> bool) {
        for l in self.pages.iter_mut().flat_map(|p| &mut p.layers) {
            l.objects.retain(|o| !gone(o));
        }
    }

    /// [`Self::remove`], and the groups the removal leaves empty with it: deleting the last
    /// object of a group (picked with Ctrl+click, #151) deletes the group, where
    /// a group is never empty.
    pub fn remove_pruning(&mut self, id: ObjId) -> Option<Object> {
        let mut parent = self.parent_of(id);
        let o = self.remove(id)?;
        while let Some(pid) = parent {
            if !matches!(self.find(pid).map(|x| &x.kind), Some(ObjKind::Group(c)) if c.is_empty()) {
                break;
            }
            parent = self.parent_of(pid);
            self.remove(pid);
        }
        Some(o)
    }

    /// Where the object `id` is kept among the objects it is with: (page, layer, the indices down
    /// from the layer through groups and PowerClip contents, its own last). None for an object
    /// that is not in such a list (a PowerClip frame, a part of a blend) or not in the document.
    pub fn list_path(&self, id: ObjId) -> Option<(usize, usize, Vec<usize>)> {
        fn rec(list: &[Object], id: ObjId, path: &mut Vec<usize>) -> bool {
            for (i, o) in list.iter().enumerate() {
                path.push(i);
                if o.id == id {
                    return true;
                }
                let inner: &[Object] = match &o.kind {
                    ObjKind::Group(c) => c,
                    ObjKind::PowerClip { contents, .. } => contents,
                    _ => &[],
                };
                if rec(inner, id, path) {
                    return true;
                }
                path.pop();
            }
            false
        }
        for (pi, p) in self.pages.iter().enumerate() {
            for (li, l) in p.layers.iter().enumerate() {
                let mut path = vec![];
                if rec(&l.objects, id, &mut path) {
                    return Some((pi, li, path));
                }
            }
        }
        None
    }

    /// The list the object `id` is kept in (its layer's objects, its group's or its PowerClip's
    /// contents) and its index there (see [`Self::list_path`]).
    pub fn siblings_mut(&mut self, id: ObjId) -> Option<(&mut Vec<Object>, usize)> {
        let (p, l, path) = self.list_path(id)?;
        let (&last, down) = path.split_last()?;
        let mut list = &mut self.pages[p].layers[l].objects;
        for &i in down {
            list = match &mut list[i].kind {
                ObjKind::Group(c) => c,
                ObjKind::PowerClip { contents, .. } => contents,
                _ => return None,
            };
        }
        Some((list, last))
    }

    /// Put `o` just above the object `anchor`, among the objects it is with: on its layer, in its
    /// group or in the contents of its PowerClip. Gives `o` back when `anchor` is in none of
    /// those (nowhere, or a part of a blend).
    pub fn insert_above(&mut self, anchor: ObjId, o: Object) -> Result<(), Object> {
        match self.siblings_mut(anchor) {
            Some((list, i)) => {
                list.insert(i + 1, o);
                Ok(())
            }
            None => Err(o),
        }
    }

    pub fn symbol_bounds(&self, id: u64) -> Option<Rect> {
        self.symbol_bounds_in(id, &[])
    }

    /// The bounds of a symbol inside the symbols `outer` (one that would hold itself counts as empty).
    fn symbol_bounds_in(&self, id: u64, outer: &[u64]) -> Option<Rect> {
        let s = self.symbols.iter().find(|s| s.id == id && !outer.contains(&id))?;
        let outer = [outer, &[id]].concat();
        Some(crate::object::union_bounds(s.objects.iter().map(|o| crate::contour::frame(o, &|inner| self.symbol_bounds_in(inner, &outer)))))
    }

    /// Whether `o` is an instance of the symbol `id` or has one in it, also through other symbols.
    pub fn holds_symbol(&self, o: &Object, id: u64) -> bool {
        fn look(doc: &Document, o: &Object, id: u64, seen: &mut Vec<u64>) -> bool {
            let mut inside = vec![];
            o.walk(&mut |x| {
                if let ObjKind::Symbol(s) = x.kind {
                    inside.push(s);
                }
            });
            inside.contains(&id)
                || inside.into_iter().any(|s| {
                    !seen.contains(&s) && {
                        seen.push(s);
                        doc.symbols.iter().filter(|d| d.id == s).flat_map(|d| &d.objects).any(|c| look(doc, c, id, seen))
                    }
                })
        }
        look(self, o, id, &mut vec![])
    }

    /// Takes the instances out of the symbols that would have a symbol in itself: it could never be drawn to its end.
    /// Files, libraries and merged drawings can bring such a one along. True when there was one.
    pub fn drop_symbol_cycles(&mut self) -> bool {
        fn cut(v: &mut Vec<Object>, bad: &[u64]) {
            v.retain(|o| !matches!(o.kind, ObjKind::Symbol(s) if bad.contains(&s)));
            for o in v {
                match &mut o.kind {
                    ObjKind::Group(c) => cut(c, bad),
                    ObjKind::PowerClip { contents, .. } => cut(contents, bad),
                    _ => {}
                }
                // (the frame of a PowerClip and the ends of a blend can't just be left out)
                o.walk_mut(&mut |x| {
                    if matches!(x.kind, ObjKind::Symbol(s) if bad.contains(&s)) {
                        x.kind = ObjKind::Group(vec![]);
                    }
                });
            }
        }
        let mut found = false;
        for i in 0..self.symbols.len() {
            let id = self.symbols[i].id;
            let mut used = vec![];
            for o in &self.symbols[i].objects {
                o.walk(&mut |x| {
                    if let ObjKind::Symbol(s) = x.kind {
                        if !used.contains(&s) {
                            used.push(s);
                        }
                    }
                });
            }
            used.retain(|s| *s == id || self.symbols.iter().filter(|d| d.id == *s).flat_map(|d| &d.objects).any(|o| self.holds_symbol(o, id)));
            if !used.is_empty() {
                cut(&mut self.symbols[i].objects, &used);
                found = true;
            }
        }
        found
    }

    /// `o` with the symbols in it as groups of their objects, in their places: then its box and its effects are those
    /// of what it shows.
    pub fn with_symbols_opened(&self, o: &Object) -> Object {
        fn open(doc: &Document, o: &mut Object, inside: &mut Vec<u64>) {
            let ObjKind::Symbol(sid) = o.kind else {
                return o.children_mut().into_iter().for_each(|c| open(doc, c, inside));
            };
            let mut parts = vec![];
            if !inside.contains(&sid) {
                inside.push(sid);
                parts = doc.symbols.iter().find(|s| s.id == sid).map(|s| s.objects.clone()).unwrap_or_default();
                for p in &mut parts {
                    p.apply_transform(o.transform);
                    open(doc, p, inside);
                }
                inside.pop();
            }
            o.kind = ObjKind::Group(parts);
            o.transform = Affine::IDENTITY;
            // (a symbol has no fill and outline of its own to choose from)
            o.style.transparency_target = 0;
        }
        let mut o = o.clone();
        open(self, &mut o, &mut vec![]);
        o
    }

    /// Whether `o` is a symbol or has one in it.
    pub fn has_symbols(&self, o: &Object) -> bool {
        let mut found = false;
        if !self.symbols.is_empty() {
            o.walk(&mut |x| found |= matches!(x.kind, ObjKind::Symbol(_)));
        }
        found
    }

    /// Refresh the page number text objects after pages were added, moved or deleted, or the
    /// Page Number Settings changed. Returns true when a number changed.
    /// The layers drawn on a page, bottom to top, with where each is stored (page, layer index):
    /// the page's own layers, then the master layers that show on it (master-page content sits on
    /// top).
    pub fn layers_on_page(&self, page: usize) -> Vec<(usize, usize, &Layer)> {
        let mut v: Vec<(usize, usize, &Layer)> = vec![];
        if let Some(pg) = self.pages.get(page) {
            v.extend(pg.layers.iter().enumerate().filter(|(_, l)| l.master == 0).map(|(i, l)| (page, i, l)));
        }
        if let Some(first) = self.pages.first() {
            v.extend(first.layers.iter().enumerate().filter(|(_, l)| l.shows_on(page)).map(|(i, l)| (0, i, l)));
        }
        v
    }

    /// The master layers (stored with the first page): (layer index, layer).
    pub fn master_layers(&self) -> Vec<(usize, &Layer)> {
        self.pages.first().map(|p| p.layers.iter().enumerate().filter(|(_, l)| l.master != 0).collect()).unwrap_or_default()
    }

    /// Remove the master layers from every page (before pages are deleted); put them back with
    /// [`Document::restore_master_layers`].
    pub fn take_master_layers(&mut self) -> Vec<Layer> {
        let mut v = vec![];
        for p in self.pages.iter_mut() {
            let (m, local): (Vec<Layer>, Vec<Layer>) = std::mem::take(&mut p.layers).into_iter().partition(|l| l.master != 0);
            p.layers = local;
            v.extend(m);
        }
        v
    }

    pub fn restore_master_layers(&mut self, layers: Vec<Layer>) {
        if let Some(p) = self.pages.first_mut() {
            p.layers.extend(layers);
        }
    }

    /// Keep the master layers with the first page after pages were reordered.
    pub fn fix_master_layers(&mut self) {
        if self.pages.iter().skip(1).any(|p| p.layers.iter().any(|l| l.master != 0)) {
            let m = self.take_master_layers();
            self.restore_master_layers(m);
        }
    }

    /// Add a master layer shown on 1 all, 2 odd or 3 even pages; returns its index on the first
    /// page.
    pub fn new_master_layer(&mut self, kind: u8) -> usize {
        let id = self.new_id();
        let n = self.pages.first().map(|p| p.layers.len()).unwrap_or(0) + 1;
        let which = match kind {
            2 => "odd pages",
            3 => "even pages",
            _ => "all pages",
        };
        let mut l = Layer::new(id, &format!("Layer {n} ({which})"));
        l.master = kind.clamp(1, 3);
        l.color = Color::rgb(0, 0, 255);
        let p = &mut self.pages[0];
        p.layers.push(l);
        p.layers.len() - 1
    }

    /// The page number text of page `page` (Layout ▸ Page Number Settings).
    pub fn page_number_text(&self, page: usize) -> String {
        page_number_label(page, self.settings.page_number_start, self.settings.page_number_from, self.settings.page_number_style)
    }

    /// A master-layer object as drawn on page `page`: page numbers show that page's number.
    pub fn object_on_page<'a>(&self, o: &'a Object, page: usize) -> std::borrow::Cow<'a, Object> {
        let mut has = false;
        o.walk(&mut |x| {
            if let crate::object::ObjKind::Text(t) = &x.kind {
                has |= t.page_number;
            }
        });
        if !has || page == 0 {
            return std::borrow::Cow::Borrowed(o);
        }
        let label = self.page_number_text(page);
        let mut c = o.clone();
        c.walk_mut(&mut |x| {
            if let crate::object::ObjKind::Text(t) = &mut x.kind {
                if t.page_number {
                    t.content = label.clone();
                    let n = t.content.chars().count();
                    for sp in &mut t.spans {
                        sp.start = sp.start.min(n);
                        sp.end = sp.end.min(n);
                    }
                    t.spans.retain(|sp| sp.start < sp.end);
                }
            }
        });
        std::borrow::Cow::Owned(c)
    }

    pub fn update_page_numbers(&mut self) -> bool {
        self.fix_master_layers();
        let (start, from, style) = (self.settings.page_number_start, self.settings.page_number_from, self.settings.page_number_style);
        let mut changed = false;
        for (i, pg) in self.pages.iter_mut().enumerate() {
            let label = page_number_label(i, start, from, style);
            for l in &mut pg.layers {
                for o in &mut l.objects {
                    o.walk_mut(&mut |x| {
                        if let crate::object::ObjKind::Text(t) = &mut x.kind {
                            if t.page_number && t.content != label {
                                t.content = label.clone();
                                let n = t.content.chars().count();
                                for sp in &mut t.spans {
                                    sp.start = sp.start.min(n);
                                    sp.end = sp.end.min(n);
                                }
                                t.spans.retain(|sp| sp.start < sp.end);
                                changed = true;
                            }
                        }
                    });
                }
            }
        }
        changed
    }

    /// Text ▸ Paragraph Text Frame ▸ Link: each frame after the first of a chain shows the text the frames
    /// before it cannot hold. Also places the baseline grid in frames aligned to it (Text ▸ Align to
    /// Baseline Grid).
    pub fn update_text_flow(&mut self) {
        self.update_text_wrap();
        self.update_text_flow_links();
    }

    /// Wrap Paragraph Text: give every paragraph text the outlines of the objects on its page that
    /// it flows around.
    pub fn update_text_wrap(&mut self) {
        use crate::text::TextKind;
        for pg in self.pages.iter_mut() {
            let mut walls: Vec<(ObjId, u8, kurbo::BezPath, Rect)> = vec![];
            for o in pg.all_objects() {
                let Some(w) = o.effects.wrap else { continue };
                if !o.visible {
                    continue;
                }
                let path = if w.style <= 2 {
                    let p = o.world_path();
                    if w.offset.abs() > 1e-6 {
                        crate::geom::offset_path(&p, w.offset, kurbo::Join::Round)
                    } else {
                        p
                    }
                } else {
                    crate::geom::rect_path(o.bounds().inflate(w.offset, w.offset))
                };
                let bb = path.bounding_box();
                walls.push((o.id, w.style, path, bb));
            }
            if walls.is_empty() {
                for l in pg.layers.iter_mut() {
                    for o in l.objects.iter_mut() {
                        o.walk_mut(&mut |x| {
                            if let ObjKind::Text(t) = &mut x.kind {
                                if !t.wrap_obstacles.is_empty() {
                                    t.wrap_obstacles.clear();
                                }
                            }
                        });
                    }
                }
                continue;
            }
            for l in pg.layers.iter_mut() {
                for o in l.objects.iter_mut() {
                    o.walk_mut(&mut |x| {
                        let id = x.id;
                        let tr = x.transform;
                        let ObjKind::Text(t) = &mut x.kind else { return };
                        let mut obs = vec![];
                        if let TextKind::Paragraph { width, height } = t.kind {
                            let frame = tr.transform_rect_bbox(Rect::new(0.0, 0.0, width, height));
                            let inv = tr.inverse();
                            for (wid, style, path, bb) in &walls {
                                if *wid == id || bb.intersect(frame).area() <= 0.0 {
                                    continue;
                                }
                                for (pts, _) in crate::geom::flatten_polylines(&(inv * path.clone()), 0.5) {
                                    if pts.len() >= 3 {
                                        obs.push((*style, pts));
                                    }
                                }
                            }
                        }
                        if t.wrap_obstacles != obs {
                            t.wrap_obstacles = obs;
                        }
                    });
                }
            }
        }
    }

    fn update_text_flow_links(&mut self) {
        use crate::text::{is_para_end, layout, Flow, Span, TextKind};
        let sp = self.settings.baseline_spacing.max(0.1);
        // links: id → (next, prev) of linked texts, to drop the ones whose other end is gone
        let mut links: std::collections::HashMap<ObjId, (Option<ObjId>, Option<ObjId>)> = std::collections::HashMap::new();
        for pg in &self.pages {
            for o in pg.all_objects() {
                o.walk(&mut |x| {
                    if let ObjKind::Text(t) = &x.kind {
                        if t.link_next.is_some() || t.link_prev.is_some() {
                            links.entry(x.id).or_insert((t.link_next, t.link_prev));
                        }
                    }
                });
            }
        }
        let has_links = !links.is_empty();
        let next_of = |id: ObjId| links.get(&id).and_then(|l| l.0);
        let prev_of = |id: ObjId| links.get(&id).and_then(|l| l.1);
        let mut heads = vec![];
        for pg in self.pages.iter_mut() {
            for l in pg.layers.iter_mut() {
                for o in l.objects.iter_mut() {
                    o.walk_mut(&mut |x| {
                        let c = x.transform.as_coeffs();
                        let id = x.id;
                        if let ObjKind::Text(t) = &mut x.kind {
                            if has_links {
                                if let Some(n) = t.link_next {
                                    if prev_of(n) != Some(id) {
                                        t.link_next = None;
                                    }
                                }
                                if let Some(p) = t.link_prev {
                                    if next_of(p) != Some(id) {
                                        t.link_prev = None;
                                        t.flow = Flow::default();
                                    }
                                }
                                if t.link_next.is_some() && t.link_prev.is_none() {
                                    heads.push(id);
                                }
                            }
                            let g = if t.align_grid && matches!(t.kind, TextKind::Paragraph { .. }) {
                                let sy = c[3].abs().max(1e-6);
                                let ty = c[5];
                                let first = ((ty + 1e-6) / sp).ceil() * sp;
                                Some((sp / sy, (first - ty) / sy))
                            } else {
                                None
                            };
                            if t.grid != g {
                                t.grid = g;
                            }
                        }
                    });
                }
            }
        }
        for head in heads {
            let Some(ObjKind::Text(src)) = self.find(head).map(|o| o.kind.clone()) else { continue };
            let n = src.char_count();
            let chars: Vec<char> = src.content.chars().collect();
            let mut fit = layout(&src).fit_end;
            let mut seen = vec![head];
            let (mut next, mut prev) = (src.link_next, head);
            while let Some(id) = next {
                if seen.contains(&id) {
                    break;
                }
                seen.push(id);
                let Some(ObjKind::Text(t)) = self.find_mut(id).map(|o| &mut o.kind) else { break };
                let start = fit.min(n);
                let mut nt = src.clone();
                nt.content = chars[start..].iter().collect();
                nt.spans = src.spans.iter().filter(|s| s.end > start).map(|s| Span { start: s.start.saturating_sub(start), end: s.end - start, format: s.format.clone() }).collect();
                nt.flow = Flow { start, mid_para: start > 0 && !is_para_end(chars[start - 1]), para_index: chars[..start].iter().filter(|c| is_para_end(**c)).count() };
                nt.link_prev = Some(prev);
                // the frame keeps its own frame settings
                nt.kind = t.kind.clone();
                nt.vertical = t.vertical;
                nt.columns = t.columns;
                nt.column_gap = t.column_gap;
                nt.column_widths = t.column_widths.clone();
                nt.on_path = None;
                nt.page_number = false;
                nt.link_next = t.link_next;
                nt.align_grid = t.align_grid;
                nt.grid = t.grid;
                nt.frame_shape = t.frame_shape.clone();
                if *t != nt {
                    *t = nt;
                }
                fit = start + layout(t).fit_end;
                next = t.link_next;
                prev = id;
            }
        }
    }

    /// The box of an object as the page shows it, its contour included: the frame round a
    /// selected object, its size, what it snaps and aligns by.
    pub fn bounds_of(&self, o: &Object) -> Rect {
        crate::contour::frame(o, &|id| self.symbol_bounds(id))
    }

    /// The box of the object itself, without its contour (its shadows are placed by it).
    pub fn own_bounds(&self, o: &Object) -> Rect {
        o.bounds_with(&|id| self.symbol_bounds(id))
    }

    pub fn selection_bounds(&self, ids: &[ObjId]) -> Option<Rect> {
        let mut acc: Option<Rect> = None;
        for o in self.find_all(ids) {
            let b = self.bounds_of(o);
            acc = Some(acc.map_or(b, |a| a.union(b)));
        }
        acc
    }

    /// The objects with these ids, in the order of `ids` (the same as `find` on each id), found
    /// in one walk of the document. Looking each id up with `find` walks the document once per
    /// id, which a selection of thousands of objects (all the pieces of an ungrouped drawing)
    /// turns into seconds per frame.
    pub fn find_all(&self, ids: &[ObjId]) -> Vec<&Object> {
        if ids.len() <= 8 {
            return ids.iter().filter_map(|id| self.find(*id)).collect();
        }
        let mut want: std::collections::HashMap<ObjId, Option<&Object>> = ids.iter().map(|id| (*id, None)).collect();
        let mut left = want.len();
        fn rec<'a>(o: &'a Object, want: &mut std::collections::HashMap<ObjId, Option<&'a Object>>, left: &mut usize) {
            if *left == 0 {
                return;
            }
            if let Some(slot @ None) = want.get_mut(&o.id) {
                // the first one in document order, as `find` returns
                *slot = Some(o);
                *left -= 1;
            }
            for c in o.children() {
                rec(c, want, left);
            }
        }
        for p in &self.pages {
            for l in &p.layers {
                for o in &l.objects {
                    rec(o, &mut want, &mut left);
                }
            }
        }
        ids.iter().filter_map(|id| want.get(id).copied().flatten()).collect()
    }

    /// Every object id in the document's pages, nested ones included.
    pub fn all_ids(&self) -> std::collections::HashSet<ObjId> {
        let cap: usize = self.pages.iter().flat_map(|p| &p.layers).map(|l| l.objects.len()).sum();
        let mut s = std::collections::HashSet::with_capacity(cap);
        for p in &self.pages {
            for l in &p.layers {
                for o in &l.objects {
                    o.walk(&mut |x| {
                        s.insert(x.id);
                    });
                }
            }
        }
        s
    }

    pub fn add_image(&mut self, data: ImageData) -> u64 {
        let id = self.new_id();
        self.images.insert(id, data);
        id
    }

    pub fn default_palette() -> Palette {
        Palette::default_palette()
    }

    /// Collect all colors used in the document (for "Add Colors from Document").
    pub fn used_colors(&self) -> Vec<Color> {
        let mut v: Vec<Color> = vec![];
        let mut push = |c: Color| {
            if !v.contains(&c) {
                v.push(c)
            }
        };
        for p in &self.pages {
            for o in p.all_objects() {
                o.walk(&mut |x| {
                    if let Some(c) = x.style.fill.main_color() {
                        push(c);
                    }
                    if let Some(c) = x.style.outline.color {
                        push(c);
                    }
                });
            }
        }
        v
    }

    /// Hit-test the topmost object at a point on a page. Returns the top-level object id.
    pub fn hit_test(&self, page: usize, p: Point, tolerance: f64, treat_as_filled: bool) -> Option<ObjId> {
        for (_, _, l) in self.layers_on_page(page).into_iter().rev() {
            if !l.visible || l.locked {
                continue;
            }
            for o in l.objects.iter().rev() {
                if !o.visible {
                    continue;
                }
                if self.hit_object(o, p, tolerance, treat_as_filled) {
                    return Some(o.id);
                }
            }
        }
        None
    }

    /// Every object at a point on a page, topmost first: the order Alt+click walks down (#139).
    /// Top-level object ids; [`Document::hit_test`] gives the first of them.
    pub fn hit_list(&self, page: usize, p: Point, tolerance: f64, treat_as_filled: bool) -> Vec<ObjId> {
        let mut out = vec![];
        for (_, _, l) in self.layers_on_page(page).into_iter().rev() {
            if !l.visible || l.locked {
                continue;
            }
            for o in l.objects.iter().rev() {
                if o.visible && self.hit_object(o, p, tolerance, treat_as_filled) {
                    out.push(o.id);
                }
            }
        }
        out
    }

    /// The object inside the container `o` under `p` that Ctrl+click selects (#151, #149), one
    /// level down: the topmost visible object of a group, or the control of a blend under the
    /// pointer (see [`crate::blend_path::control_at`]; its path picks on its outline only). None
    /// for other objects, for a locked container (what is inside is locked with it) and for a
    /// PowerClip, whose contents are reached by entering it (#111).
    pub fn child_at(&self, o: &Object, p: Point, tol: f64, treat_as_filled: bool) -> Option<ObjId> {
        if o.locked {
            return None;
        }
        match &o.kind {
            ObjKind::Group(c) => c.iter().rev().find(|x| x.visible && self.hit_object(x, p, tol, treat_as_filled)).map(|x| x.id),
            ObjKind::Blend(b) => {
                let part = crate::blend_path::control_at(b, |x, part| self.hit_object(x, p, tol, treat_as_filled && part != crate::object::BlendPart::Path))?;
                b.part(part).map(|x| x.id)
            }
            _ => None,
        }
    }

    /// The objects under `p` from `o` down, outermost first: `o`, the object inside it that
    /// [`Self::child_at`] picks, the object inside that one, and so on ([group, inner group,
    /// rectangle]).
    pub fn chain_at(&self, o: &Object, p: Point, tol: f64, treat_as_filled: bool) -> Vec<ObjId> {
        let mut out = vec![o.id];
        let mut cur = o;
        while let Some(c) = self.child_at(cur, p, tol, treat_as_filled).and_then(|id| cur.find(id)) {
            out.push(c.id);
            cur = c;
        }
        out
    }

    /// [`Self::chain_at`] from the topmost object at a point on a page (the one
    /// [`Self::hit_test`] gives, which comes first). Empty when no object is there.
    pub fn hit_chain(&self, page: usize, p: Point, tol: f64, treat_as_filled: bool) -> Vec<ObjId> {
        self.hit_test(page, p, tol, treat_as_filled).and_then(|id| self.find(id)).map(|o| self.chain_at(o, p, tol, treat_as_filled)).unwrap_or_default()
    }

    /// Is the object `inner` inside the object `outer` (at any depth, not `outer` itself)?
    pub fn is_ancestor(&self, outer: ObjId, inner: ObjId) -> bool {
        outer != inner && self.find(outer).is_some_and(|o| o.find(inner).is_some())
    }

    /// `ids` without those inside another of them, in their order: with a group and an object of
    /// that group both selected the object goes with its group (it must not move twice).
    pub fn outermost(&self, ids: &[ObjId]) -> Vec<ObjId> {
        if ids.len() < 2 {
            return ids.to_vec();
        }
        let want: std::collections::HashSet<ObjId> = ids.iter().copied().collect();
        let mut inner = std::collections::HashSet::new();
        fn rec(o: &Object, want: &std::collections::HashSet<ObjId>, inside: bool, inner: &mut std::collections::HashSet<ObjId>) {
            let here = want.contains(&o.id);
            if inside && here {
                inner.insert(o.id);
            }
            if o.is_container() {
                for c in o.children() {
                    rec(c, want, inside || here, inner);
                }
            }
        }
        for p in &self.pages {
            for l in &p.layers {
                for o in &l.objects {
                    rec(o, &want, false, &mut inner);
                }
            }
        }
        ids.iter().copied().filter(|id| !inner.contains(id)).collect()
    }

    /// Those of `ids` that are inside a locked group, PowerClip or blend: locked with it, even
    /// when picked on their own with Ctrl+click or Show Start (#151, #149).
    pub fn locked_within(&self, ids: &[ObjId]) -> std::collections::HashSet<ObjId> {
        let want: std::collections::HashSet<ObjId> = ids.iter().copied().collect();
        let mut out = std::collections::HashSet::new();
        fn rec(o: &Object, want: &std::collections::HashSet<ObjId>, locked: bool, out: &mut std::collections::HashSet<ObjId>) {
            if locked && want.contains(&o.id) {
                out.insert(o.id);
            }
            if o.is_container() {
                for c in o.children() {
                    rec(c, want, locked || o.locked, out);
                }
            }
        }
        for p in &self.pages {
            for l in &p.layers {
                for o in &l.objects {
                    rec(o, &want, false, &mut out);
                }
            }
        }
        out
    }

    /// Is `p` on the object: on the object itself, on its contour or extrusion, or on one of its
    /// shadows (#106)?
    pub fn hit_object(&self, o: &Object, p: Point, tol: f64, treat_as_filled: bool) -> bool {
        self.hit_body(o, p, tol, treat_as_filled) || crate::contour::hit(o, p, tol) || crate::extrude::hit(o, p, tol) || self.shadow_at(o, p, tol, treat_as_filled).is_some()
    }

    /// The shadow of `o` itself (not one of its parts') that `p` is on, the topmost first: a
    /// block shadow is drawn over a drop shadow. An inner shadow lies on the object, so a click
    /// there is on the object.
    pub fn shadow_at(&self, o: &Object, p: Point, tol: f64, treat_as_filled: bool) -> Option<crate::object::ShadowPart> {
        use crate::object::ShadowPart;
        // a PowerClip has the shadows of its frame
        let of = o.shown();
        if (of.effects.drop_shadow.is_none() && of.effects.block_shadow.is_none()) || of.effects.lens.is_some() {
            return None;
        }
        let bb = self.own_bounds(o);
        let line = if of.style.outline.is_visible() { of.style.outline.width } else { 0.0 };
        if let Some(b) = &of.effects.block_shadow {
            let reach = tol + line + b.expand.max(0.0);
            if bb.union(bb + b.offset).inflate(reach, reach).contains(p) && b.hit(&of, p, tol) {
                return Some(ShadowPart::Block);
            }
        }
        if let Some(s) = &of.effects.drop_shadow {
            // the blurred edge shows about half the feathering past the silhouette
            let reach = tol + s.feather.max(0.0) * 0.5;
            let m = s.placement(bb);
            let near = m.transform_rect_bbox(bb).inflate(reach + line, reach + line).contains(p);
            if s.opacity > 0.0 && m.determinant().abs() > 1e-9 && near && self.hit_body(o, m.inverse() * p, reach, treat_as_filled) {
                return Some(ShadowPart::Drop);
            }
        }
        None
    }

    /// Is `p` on the object itself (its fill, outline or box), its shadows left out?
    pub fn hit_body(&self, o: &Object, p: Point, tol: f64, treat_as_filled: bool) -> bool {
        match &o.kind {
            ObjKind::Group(c) => c.iter().any(|x| self.hit_object(x, p, tol, treat_as_filled)),
            ObjKind::PowerClip { frame, contents } => {
                self.hit_body(frame, p, tol, true) || {
                    let fp = frame.world_path();
                    crate::geom::contains(&fp, p, frame.clips_even_odd()) && contents.iter().any(|x| self.hit_object(x, p, tol, treat_as_filled))
                }
            }
            // a blend on a path covers far less than its bounds (the whole path): its steps,
            // controls and path pick it (#145)
            ObjKind::Blend(b) if b.path.is_some() => {
                self.hit_object(&b.start, p, tol, treat_as_filled)
                    || self.hit_object(&b.end, p, tol, treat_as_filled)
                    || b.path.as_ref().is_some_and(|x| self.hit_object(&x.obj, p, tol, false))
                    || crate::blend_path::hit_steps(b, p, tol)
            }
            ObjKind::Blend(b) => {
                self.own_bounds(o).inflate(tol, tol).contains(p)
                    || self.hit_object(&b.start, p, tol, treat_as_filled)
                    || self.hit_object(&b.end, p, tol, treat_as_filled)
            }
            ObjKind::Symbol(sid) => {
                if let Some(s) = self.symbols.iter().find(|s| s.id == *sid) {
                    let inv = o.transform.inverse();
                    let lp = inv * p;
                    s.objects.iter().any(|x| self.hit_object(x, lp, tol, treat_as_filled))
                } else {
                    false
                }
            }
            ObjKind::Text(_) | ObjKind::Image(_) | ObjKind::Table(_) => {
                // in a perspective: the point of the object that is drawn there
                let Some(p) = o.perspective_map().map_or(Some(p), |m| m.unapply(p)) else { return false };
                let b = self.own_bounds(o);
                if let ObjKind::Text(t) = &o.kind {
                    // use the transformed layout box for rotated text
                    let l = crate::text::layout_shared(t);
                    let inv = o.transform.inverse();
                    let lp = inv * p;
                    return l.bounds.inflate(tol, tol).contains(lp);
                }
                let inv = o.transform.inverse();
                let lp = inv * p;
                let local = o.local_path().bounding_box();
                local.inflate(tol, tol).contains(lp) || b.width() == 0.0 && false
            }
            // a click on the value of a dimension picks it too (#150)
            ObjKind::Dimension(d) if crate::object::dimension_text(d).hit(o.transform.inverse() * p, tol) => true,
            _ => {
                let path = o.world_path();
                let filled = !o.style.fill.is_none() || treat_as_filled;
                if filled && o.is_closed_shape() && crate::geom::contains(&path, p, o.style.even_odd) {
                    return true;
                }
                let w = if o.style.outline.is_visible() { o.style.outline.width / 2.0 } else { 0.0 };
                crate::geom::distance_to_outline(&path, p) <= tol + w
            }
        }
    }

    /// Alt+click on a PowerClip: the contents under a point inside the frame of
    /// the PowerClip `o` (the topmost content object there), digging into PowerClips nested in
    /// the contents. None when `o` is not a PowerClip, the point is outside its frame (the
    /// contents are clipped there) or no content is under it.
    pub fn powerclip_content_at(&self, o: &Object, p: Point, tol: f64, treat_as_filled: bool) -> Option<ObjId> {
        let ObjKind::PowerClip { frame, .. } = &o.kind else { return None };
        if !crate::geom::contains(&frame.world_path(), p, frame.clips_even_odd()) {
            return None;
        }
        let c = self.powerclip_child_at(o, p, tol, treat_as_filled)?;
        let inner = o.find(c).and_then(|x| self.powerclip_content_at(x, p, tol, treat_as_filled));
        Some(inner.unwrap_or(c))
    }

    /// The topmost content object of the PowerClip `o` under a point, inside the frame or not
    /// (contents being edited show and pick in full). Nested PowerClips and groups count as one
    /// object, as on the page.
    pub fn powerclip_child_at(&self, o: &Object, p: Point, tol: f64, treat_as_filled: bool) -> Option<ObjId> {
        let ObjKind::PowerClip { contents, .. } = &o.kind else { return None };
        contents.iter().rev().find(|c| c.visible && self.hit_object(c, p, tol, treat_as_filled)).map(|c| c.id)
    }

    /// The content objects of the PowerClip `o` a marquee selects (as [`Self::objects_in_rect`]
    /// does on the page).
    pub fn powerclip_contents_in_rect(&self, o: &Object, r: Rect, touching: bool) -> Vec<ObjId> {
        let ObjKind::PowerClip { contents, .. } = &o.kind else { return vec![] };
        contents
            .iter()
            .filter(|c| c.visible && !c.locked)
            .filter(|c| {
                let b = self.bounds_of(c);
                if touching {
                    b.intersect(r).area() > 0.0 || r.contains(b.center())
                } else {
                    r.contains(Point::new(b.x0, b.y0)) && r.contains(Point::new(b.x1, b.y1))
                }
            })
            .map(|c| c.id)
            .collect()
    }

    /// All top-level object ids on a page (visible, unlocked layers) whose bounds fall inside `r`.
    pub fn objects_in_rect(&self, page: usize, r: Rect, touching: bool) -> Vec<ObjId> {
        let mut v = vec![];
        {
            for (_, _, l) in self.layers_on_page(page) {
                if !l.visible || l.locked {
                    continue;
                }
                for o in &l.objects {
                    if !o.visible || o.locked {
                        continue;
                    }
                    let b = self.bounds_of(o);
                    let inside = if touching { b.intersect(r).area() > 0.0 || r.contains(b.center()) } else { r.contains(Point::new(b.x0, b.y0)) && r.contains(Point::new(b.x1, b.y1)) };
                    if inside {
                        v.push(o.id);
                    }
                }
            }
        }
        v
    }

    /// Transform objects by an affine in document space.
    pub fn transform_objects(&mut self, ids: &[ObjId], a: Affine) {
        // an object inside another one of `ids` moves with it, not once more (#151)
        let ids = &self.outermost(ids);
        // the start, end, path or split of a blend on a path moved on its own: the blend keeps
        // its controls on the path afterwards (#145)
        let mut on_path: Vec<(ObjId, crate::object::BlendObj)> = vec![];
        if self.has_blend_on_path() {
            let parts = crate::blend_path::all_parts(self);
            for id in ids {
                if let Some((blend, _)) = parts.get(id) {
                    if ids.contains(blend) || on_path.iter().any(|(b, _)| b == blend) {
                        continue;
                    }
                    if let Some(b) = crate::blend_path::blend_of(self, *blend).filter(|b| b.path.is_some()) {
                        on_path.push((*blend, b.clone()));
                    }
                }
            }
        }
        let mut want: Option<std::collections::HashSet<ObjId>> = (ids.len() > 8).then(|| ids.iter().copied().collect());
        if let Some(ref mut want) = want.as_mut().filter(|w| w.len() == ids.len()) {
            fn apply(o: &mut Object, a: Affine, want: &mut std::collections::HashSet<ObjId>, moves: &mut Vec<(ObjId, Affine)>) {
                if want.is_empty() {
                    return;
                }
                if want.remove(&o.id) {
                    o.apply_transform(a);
                    moves.push((o.id, a));
                    return;
                }
                if o.is_container() {
                    for c in o.children_mut() {
                        apply(c, a, want, moves);
                        if want.is_empty() {
                            return;
                        }
                    }
                }
            }
            'walk: for p in &mut self.pages {
                for l in &mut p.layers {
                    for o in &mut l.objects {
                        apply(o, a, want, &mut self.trail.moves);
                        if want.is_empty() {
                            break 'walk;
                        }
                    }
                }
            }
        } else {
            for id in ids {
                if let Some(o) = self.find_mut(*id) {
                    o.apply_transform(a);
                    self.trail.moves.push((*id, a));
                }
            }
        }
        for (blend, before) in on_path {
            if let Some(ObjKind::Blend(b)) = self.find_mut(blend).map(|o| &mut o.kind) {
                crate::blend_path::settle(b, &before);
            }
        }
        self.update_connectors();
    }

    /// Whether any blend of the document follows a path.
    fn has_blend_on_path(&self) -> bool {
        let mut any = false;
        for p in &self.pages {
            for l in &p.layers {
                for o in &l.objects {
                    o.walk(&mut |x| any |= matches!(&x.kind, ObjKind::Blend(b) if b.path.is_some()));
                    if any {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Recompute connector endpoints attached to objects.
    pub fn update_connectors(&mut self) {
        let mut updates: Vec<(ObjId, Option<Point>, Option<Point>)> = vec![];
        let mut dirs: Vec<(ObjId, Option<f64>, Option<f64>)> = vec![];
        let dir_of = |t: &crate::object::Object, anchor: Point| t.effects.anchors.iter().find(|a| (a.pos - anchor).hypot() < 1e-6).and_then(|a| a.dir);
        for p in &self.pages {
            for o in p.all_objects() {
                o.walk(&mut |x| {
                    if let ObjKind::Connector(c) = &x.kind {
                        let mut sp = None;
                        let mut ep = None;
                        if let Some((oid, anchor)) = c.start.attached {
                            if let Some(t) = self.find(oid) {
                                let b = self.own_bounds(t);
                                sp = Some(Point::new(b.x0 + anchor.x * b.width(), b.y0 + anchor.y * b.height()));
                            }
                        }
                        if let Some((oid, anchor)) = c.end.attached {
                            if let Some(t) = self.find(oid) {
                                let b = self.own_bounds(t);
                                ep = Some(Point::new(b.x0 + anchor.x * b.width(), b.y0 + anchor.y * b.height()));
                            }
                        }
                        if sp.is_some() || ep.is_some() {
                            updates.push((x.id, sp, ep));
                        }
                        let sd = c.start.attached.and_then(|(oid, a)| self.find(oid).and_then(|t| dir_of(t, a)));
                        let ed = c.end.attached.and_then(|(oid, a)| self.find(oid).and_then(|t| dir_of(t, a)));
                        if sd != c.start.dir || ed != c.end.dir {
                            dirs.push((x.id, sd, ed));
                        }
                    }
                });
            }
        }
        for (id, sd, ed) in dirs {
            if let Some(o) = self.find_mut(id) {
                if let ObjKind::Connector(c) = &mut o.kind {
                    c.start.dir = sd;
                    c.end.dir = ed;
                }
            }
        }
        for (id, sp, ep) in updates {
            if let Some(o) = self.find_mut(id) {
                if let ObjKind::Connector(c) = &mut o.kind {
                    if let Some(p) = sp {
                        c.start.point = p;
                    }
                    if let Some(p) = ep {
                        c.end.point = p;
                    }
                }
            }
        }
    }

    /// The (family, bold, italic) faces used by text objects, without duplicates.
    pub fn used_fonts(&self) -> Vec<(String, bool, bool)> {
        let mut v: Vec<(String, bool, bool)> = vec![];
        let mut add = |f: &crate::text::CharFormat| {
            let k = (f.font.clone(), f.bold, f.italic);
            if !v.contains(&k) {
                v.push(k);
            }
        };
        for p in &self.pages {
            for o in p.all_objects() {
                o.walk(&mut |x| {
                    match &x.kind {
                        ObjKind::Text(t) => {
                            add(&t.format);
                            for s in &t.spans {
                                add(&s.format);
                            }
                        }
                        ObjKind::Dimension(d) => add(&crate::text::CharFormat { font: d.font.clone(), ..Default::default() }),
                        _ => {}
                    }
                });
            }
        }
        v
    }

    /// Images actually referenced by objects (for saving).
    pub fn referenced_images(&self) -> Vec<u64> {
        let mut v = vec![];
        let mut visit = |o: &Object| {
            o.walk(&mut |x| {
                if let ObjKind::Image(i) = &x.kind {
                    if !v.contains(&i.image) {
                        v.push(i.image);
                    }
                }
                if let crate::style::Fill::Pattern(p) = &x.style.fill {
                    if let Some(img) = p.image {
                        if !v.contains(&img) {
                            v.push(img);
                        }
                    }
                }
            })
        };
        for p in &self.pages {
            for o in p.all_objects() {
                visit(o);
            }
        }
        for s in &self.symbols {
            for o in &s.objects {
                visit(o);
            }
        }
        // the objects of pattern tiles, and the tiles drawn by pattern transparencies and the
        // document's named patterns
        for t in self.pattern_tiles.values() {
            for o in &t.objects {
                visit(o);
            }
        }
        self.pattern_fills(&mut |p| {
            if let Some(img) = p.image {
                if !v.contains(&img) {
                    v.push(img);
                }
            }
        });
        v
    }

    /// Visit every pattern fill and pattern transparency of the document: on the pages, in
    /// symbols, object styles, named patterns and the objects of pattern tiles.
    pub fn pattern_fills(&self, f: &mut dyn FnMut(&crate::style::PatternFill)) {
        use crate::style::{Fill, Transparency};
        let mut style = |s: &Style| {
            if let Fill::Pattern(p) = &s.fill {
                f(p);
            }
            if let Transparency::Pattern { pattern, .. } = &s.transparency {
                f(pattern);
            }
        };
        let objects = |list: &[Object], style: &mut dyn FnMut(&Style)| {
            for o in list {
                o.walk(&mut |x| style(&x.style));
            }
        };
        for p in &self.pages {
            for l in &p.layers {
                objects(&l.objects, &mut style);
            }
        }
        for s in &self.symbols {
            objects(&s.objects, &mut style);
        }
        for t in self.pattern_tiles.values() {
            objects(&t.objects, &mut style);
        }
        for s in &self.object_styles {
            style(&s.style);
        }
        for n in &self.patterns {
            f(&n.fill);
        }
    }

    /// `pattern_fills`, able to change them.
    pub fn pattern_fills_mut(&mut self, f: &mut dyn FnMut(&mut crate::style::PatternFill)) {
        use crate::style::{Fill, Transparency};
        let mut style = |s: &mut Style| {
            if let Fill::Pattern(p) = &mut s.fill {
                f(p);
            }
            if let Transparency::Pattern { pattern, .. } = &mut s.transparency {
                f(pattern);
            }
        };
        let objects = |list: &mut [Object], style: &mut dyn FnMut(&mut Style)| {
            for o in list {
                o.walk_mut(&mut |x| style(&mut x.style));
            }
        };
        for p in &mut self.pages {
            for l in &mut p.layers {
                objects(&mut l.objects, &mut style);
            }
        }
        for s in &mut self.symbols {
            objects(&mut s.objects, &mut style);
        }
        for t in self.pattern_tiles.values_mut() {
            objects(&mut t.objects, &mut style);
        }
        for s in &mut self.object_styles {
            style(&mut s.style);
        }
        for n in &mut self.patterns {
            f(&mut n.fill);
        }
    }

    /// Add a pattern tile and return its id.
    pub fn add_pattern_tile(&mut self, tile: PatternTile) -> u64 {
        let id = self.new_id();
        self.pattern_tiles.insert(id, tile);
        id
    }

    /// The images that draw a pattern tile: the `image` of every fill whose source is the tile.
    pub fn tile_images(&self, tile: u64) -> Vec<u64> {
        let mut v = vec![];
        self.pattern_fills(&mut |p| {
            if let (Some(crate::style::PatternSource::Tile(t)), Some(img)) = (&p.source, p.image) {
                if *t == tile && !v.contains(&img) {
                    v.push(img);
                }
            }
        });
        v
    }

    /// Documents saved before pattern tiles kept a vector pattern's objects in its named pattern
    /// (Object ▸ Create ▸ Pattern Fill): move them into a tile, and point the named pattern and
    /// every fill drawn by the same image at it.
    pub fn upgrade_pattern_tiles(&mut self) {
        let mut moved: Vec<(u64, u64)> = vec![];
        for i in 0..self.patterns.len() {
            let np = &self.patterns[i];
            let Some(image) = np.fill.image else { continue };
            if !np.fill.vector || np.fill.source.is_some() || np.source.is_empty() {
                continue;
            }
            // the tile's size, as the pattern document has it: the longer side is the fill's
            // tile size, the other follows the image
            let (iw, ih) = self.images.get(&image).map_or((1, 1), |im| (im.width.max(1), im.height.max(1)));
            let big = iw.max(ih) as f64;
            let (w, h) = (np.fill.tile * iw as f64 / big, np.fill.tile * ih as f64 / big);
            let objects = std::mem::take(&mut self.patterns[i].source);
            let name = self.patterns[i].name.clone();
            let id = self.add_pattern_tile(PatternTile { name, objects, width: w.max(1.0), height: h.max(1.0), background: None, revision: 0 });
            moved.push((image, id));
        }
        if moved.is_empty() {
            return;
        }
        self.pattern_fills_mut(&mut |p| {
            if p.source.is_none() && p.vector {
                if let Some((_, id)) = moved.iter().find(|(img, _)| Some(*img) == p.image) {
                    p.source = Some(crate::style::PatternSource::Tile(*id));
                }
            }
        });
    }
}
