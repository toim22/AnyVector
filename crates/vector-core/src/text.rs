//! Text objects, the system font database and text layout (shaping with rustybuzz,
//! glyph outlines through ttf-parser).

use crate::cjkfonts::EastAsian;
use crate::color::Color;
use crate::fontsample::{glyph_index, symbol_code};
use kurbo::{Affine, BezPath, Point, Rect, Shape};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
    ForceJustify,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CharFormat {
    pub font: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// A line over the characters.
    #[serde(default)]
    pub overline: bool,
    /// None = use the object's fill.
    pub color: Option<Color>,
    /// Extra spacing between characters, % of space width.
    pub tracking: f64,
    /// Baseline shift in points (positive = up).
    #[serde(default)]
    pub baseline_shift: f64,
    /// Horizontal Character Offset, in points (positive = right). It moves the character alone: the
    /// ones after it stay where they are.
    #[serde(default)]
    pub char_shift: f64,
    /// Character Angle, in degrees counterclockwise, about the character's start on the baseline.
    #[serde(default)]
    pub char_angle: f64,
    #[serde(default)]
    pub caps: bool,
    /// Small Capitals: lowercase letters show as capitals smaller than the others.
    #[serde(default)]
    pub small_caps: bool,
    /// Text ▸ Writing Tools ▸ Language: the language the text is tagged with (a BCP 47 tag; empty = the
    /// default language).
    #[serde(default)]
    pub lang: String,
    /// Variable fonts: the values of the font's design axes (tag, value).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variations: Vec<(String, f32)>,
}

impl Default for CharFormat {
    fn default() -> Self {
        CharFormat {
            font: default_font_family(),
            size: 24.0,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            overline: false,
            color: None,
            tracking: 0.0,
            baseline_shift: 0.0,
            char_shift: 0.0,
            char_angle: 0.0,
            caps: false,
            small_caps: false,
            lang: String::new(),
            variations: vec![],
        }
    }
}

/// The size of small capitals, as a share of the font size.
pub const SMALL_CAPS: f64 = 0.8;

impl CharFormat {
    /// Another font size: the character's shifts stay the same share of it.
    pub fn resize(&mut self, size: f64) {
        if self.size > 0.0 {
            self.baseline_shift *= size / self.size;
            self.char_shift *= size / self.size;
        }
        self.size = size;
    }

    /// The character shown for `c`, and its size as a share of the font size.
    pub fn shown(&self, c: char) -> (char, f64) {
        let capital = || {
            let mut u = c.to_uppercase();
            u.next().filter(|_| u.next().is_none()).unwrap_or(c)
        };
        match (self.caps, self.small_caps) {
            (true, _) => (capital(), 1.0),
            (_, true) if c.is_lowercase() && capital() != c => (capital(), SMALL_CAPS),
            _ => (c, 1.0),
        }
    }

    /// The same but for where the characters are put: they are shaped together, so that a letter
    /// moved keeps its distance to the others (kerning).
    fn same_letters(&self, o: &CharFormat) -> bool {
        let CharFormat { font, size, bold, italic, underline, strike, overline, color, tracking, baseline_shift: _, char_shift: _, char_angle: _, caps, small_caps, lang, variations } = o;
        let marks = (self.underline, self.strike, self.overline) == (*underline, *strike, *overline);
        let case = (self.caps, self.small_caps) == (*caps, *small_caps);
        self.font == *font && self.size == *size && (self.bold, self.italic) == (*bold, *italic) && marks && self.color == *color && self.tracking == *tracking && case && self.lang == *lang && self.variations == *variations
    }

    fn same_place(&self, o: &CharFormat) -> bool {
        (self.baseline_shift, self.char_shift, self.char_angle) == (o.baseline_shift, o.char_shift, o.char_angle)
    }

    /// Where the character's own shifts and angle take what is drawn for it with the pen at `pen`.
    fn own_place(&self, pen: Point) -> Affine {
        let moved = Affine::translate((self.char_shift, -self.baseline_shift));
        if self.char_angle == 0.0 {
            return moved;
        }
        Affine::rotate_about(-self.char_angle.to_radians(), moved * pen) * moved
    }
}

pub fn default_font_family() -> String {
    "Arial".to_string()
}

/// A run of characters [start, end) (char indices) with its own format.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub format: CharFormat,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TextKind {
    /// Artistic text: anchored at the origin (baseline of the first line).
    Artistic,
    /// Paragraph text inside a frame of the given size (top-left at the origin).
    Paragraph { width: f64, height: f64 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextObj {
    pub content: String,
    pub kind: TextKind,
    pub format: CharFormat,
    #[serde(default)]
    pub spans: Vec<Span>,
    pub align: TextAlign,
    /// Line spacing, % of character height.
    pub line_spacing: f64,
    /// Space after paragraph, % of character height.
    #[serde(default)]
    pub para_spacing: f64,
    /// Word spacing, %.
    #[serde(default = "hundred")]
    pub word_spacing: f64,
    #[serde(default)]
    pub first_indent: f64,
    #[serde(default)]
    pub left_indent: f64,
    #[serde(default)]
    pub right_indent: f64,
    #[serde(default)]
    pub vertical: bool,
    #[serde(default)]
    pub columns: u32,
    #[serde(default)]
    pub column_gap: f64,
    /// Text on a path: the path in object-local coordinates, plus offsets.
    #[serde(default)]
    pub on_path: Option<TextOnPath>,
    /// Layout ▸ Insert Page Number: the content is the page's number, kept up to date.
    #[serde(default)]
    pub page_number: bool,
    /// Text ▸ Tabs: the tab stops (None = one every half inch).
    #[serde(default)]
    pub tabs: Option<Vec<TabStop>>,
    /// Text ▸ Tabs ▸ Leader Options.
    #[serde(default)]
    pub leader: Leader,
    /// Text ▸ Columns with columns of their own widths: (width, gutter after) per column; empty = equal
    /// columns.
    #[serde(default)]
    pub column_widths: Vec<(f64, f64)>,
    /// Text ▸ Bullets and Numbering.
    #[serde(default)]
    pub list: Option<ListFormat>,
    /// Text ▸ Drop Cap.
    #[serde(default)]
    pub drop_cap: Option<DropCap>,
    /// Text ▸ Use Hyphenation.
    #[serde(default)]
    pub hyphenate: bool,
    #[serde(default)]
    pub hyphenation: Hyphenation,
    /// Text ▸ Paragraph Text Frame ▸ Link: the frame the text flows on to, and the one it comes from.
    #[serde(default)]
    pub link_next: Option<u64>,
    #[serde(default)]
    pub link_prev: Option<u64>,
    /// Where a linked frame's text starts in the chain (kept by `Document::update_text_flow`).
    #[serde(default)]
    pub flow: Flow,
    /// Text ▸ Align to Baseline Grid.
    #[serde(default)]
    pub align_grid: bool,
    /// The baseline grid while aligned to it: spacing and the first grid line below the frame top (kept by
    /// `Document::update_text_flow`).
    #[serde(default)]
    pub grid: Option<(f64, f64)>,
    /// Text ▸ Make Text Web-compatible.
    #[serde(default)]
    pub web: bool,
    /// A frame made from a shape (Paragraph Text Frame ▸ Create Empty Text Frame): the outline the lines
    /// fit in, in frame coordinates.
    #[serde(default)]
    pub frame_shape: Option<crate::path::NodePath>,
    /// Wrap Paragraph Text: the objects this text flows around, in its own coordinates (style of
    /// the wrap, outline as a polygon). Derived by `Document::update_text_flow`.
    #[serde(skip)]
    pub wrap_obstacles: Vec<(u8, Vec<Point>)>,
    /// Settings of single paragraphs that differ from the text's own (opened drawings keep
    /// them per paragraph), by paragraph number; empty = every paragraph as the text.
    #[serde(default)]
    pub paragraphs: Vec<ParaStyle>,
}

/// A paragraph's own alignment and indents; None takes the text's.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ParaStyle {
    pub align: Option<TextAlign>,
    pub first_indent: Option<f64>,
    pub left_indent: Option<f64>,
    pub right_indent: Option<f64>,
}

/// Formatting codes (Text ▸ Insert Formatting Code).
pub const COLUMN_BREAK: char = '\u{000C}';
pub const SOFT_HYPHEN: char = '\u{00AD}';
pub const NB_HYPHEN: char = '\u{2011}';
pub const NBSP: char = '\u{00A0}';
pub const EM_SPACE: char = '\u{2003}';
pub const EN_SPACE: char = '\u{2002}';
pub const QUARTER_EM_SPACE: char = '\u{2005}';
pub const EM_DASH: char = '\u{2014}';
pub const EN_DASH: char = '\u{2013}';

/// Paragraph ends: a new line or a column/frame break.
pub fn is_para_end(c: char) -> bool {
    c == '\n' || c == COLUMN_BREAK
}

/// The space every half inch that a tab moves to when no tab stops are set.
pub const DEFAULT_TAB: f64 = 36.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TabAlign {
    #[default]
    Left,
    Right,
    Center,
    Decimal,
}

impl TabAlign {
    pub const ALL: [TabAlign; 4] = [TabAlign::Left, TabAlign::Right, TabAlign::Center, TabAlign::Decimal];
    pub fn name(self) -> &'static str {
        match self {
            TabAlign::Left => "Left",
            TabAlign::Right => "Right",
            TabAlign::Center => "Center",
            TabAlign::Decimal => "Decimal",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabStop {
    /// Distance from the left of the frame (points).
    pub pos: f64,
    #[serde(default)]
    pub align: TabAlign,
    #[serde(default)]
    pub leader: bool,
}

/// Tab leaders: the character repeated across the tab and the space between two of them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Leader {
    pub ch: char,
    /// Characters of space between two leader characters.
    pub spacing: u32,
}

impl Default for Leader {
    fn default() -> Self {
        Leader { ch: '.', spacing: 1 }
    }
}

/// Text ▸ Bullets and Numbering.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListFormat {
    /// Numbers instead of bullets.
    pub numbers: bool,
    /// List level, 1 to 9.
    pub level: u8,
    pub use_para_font: bool,
    pub font: String,
    pub glyph: char,
    /// Index into `NUMBER_STYLES`.
    pub style: u8,
    pub prefix: String,
    pub suffix: String,
    /// Bullet or number size when the paragraph font is not used (points).
    pub size: f64,
    pub baseline_shift: f64,
    /// From the bullet or number to the text (points).
    pub glyph_to_text: f64,
    /// From the frame to the bullet or number (points).
    pub frame_to_list: f64,
    /// Wrapped lines start under the text, not under the bullet.
    pub align_lines: bool,
}

impl Default for ListFormat {
    fn default() -> Self {
        ListFormat {
            numbers: false,
            level: 1,
            use_para_font: true,
            font: default_font_family(),
            glyph: '•',
            style: 0,
            prefix: String::new(),
            suffix: ".".into(),
            size: 12.0,
            baseline_shift: 0.0,
            glyph_to_text: 18.0,
            frame_to_list: 0.0,
            align_lines: true,
        }
    }
}

/// The numbering styles of Bullets and Numbering, in the order of its Style list.
pub const NUMBER_STYLES: &[&str] = &[
    "1, 2, 3, ...",
    "1, 1.1, 1.1.1, ...",
    "i, ii, iii, ...",
    "I, II, III, ...",
    "a, b, c, ...",
    "A, B, C, ...",
    "१, २, ३, ...",
    "一, 二, 三, ...",
    "壱, 弐, 参, ...",
    "壹, 貳, 參, ...",
    "甲, 乙, 丙, ...",
    "子, 丑, 寅, ...",
    "ア, イ, ウ, ...",
    "イ, ロ, ハ, ...",
    "01, 02, 03, ...",
    "가, 나, 다, ...",
];

fn roman(mut n: usize) -> String {
    const R: [(usize, &str); 13] = [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
    let mut s = String::new();
    for (v, r) in R {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

/// 1 -> a, 26 -> z, 27 -> aa (with the given letters).
fn alpha(n: usize, set: &[char]) -> String {
    let k = set.len();
    let mut n = n;
    let mut s = vec![];
    while n > 0 {
        n -= 1;
        s.push(set[n % k]);
        n /= k;
    }
    s.iter().rev().collect()
}

fn cjk_number(n: usize, digits: &[char], ten: char) -> String {
    if n == 0 {
        return String::new();
    }
    if n < 10 {
        return digits[n - 1].to_string();
    }
    if n < 100 {
        let (t, u) = (n / 10, n % 10);
        let mut s = String::new();
        if t > 1 {
            s.push(digits[t - 1]);
        }
        s.push(ten);
        if u > 0 {
            s.push(digits[u - 1]);
        }
        return s;
    }
    n.to_string()
}

/// The label of item `n` (from 1) in a numbering style; `level` repeats the parent numbers for the
/// "1, 1.1, 1.1.1" style.
pub fn number_label(style: u8, n: usize, level: u8) -> String {
    let n = n.max(1);
    let chars = |s: &str| s.chars().collect::<Vec<_>>();
    match style {
        1 => {
            let mut s = String::new();
            for _ in 1..level.max(1) {
                s.push_str("1.");
            }
            s + &n.to_string()
        }
        2 => roman(n),
        3 => roman(n).to_uppercase(),
        4 => alpha(n, &chars("abcdefghijklmnopqrstuvwxyz")),
        5 => alpha(n, &chars("ABCDEFGHIJKLMNOPQRSTUVWXYZ")),
        6 => n.to_string().chars().map(|c| char::from_u32(0x0966 + c.to_digit(10).unwrap_or(0)).unwrap_or(c)).collect(),
        7 => cjk_number(n, &chars("一二三四五六七八九"), '十'),
        8 => cjk_number(n, &chars("壱弐参四伍六七八九"), '拾'),
        9 => cjk_number(n, &chars("壹貳參肆伍陸柒捌玖"), '拾'),
        10 => alpha(n, &chars("甲乙丙丁戊己庚辛壬癸")),
        11 => alpha(n, &chars("子丑寅卯辰巳午未申酉戌亥")),
        12 => alpha(n, &chars("アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲン")),
        13 => alpha(n, &chars("イロハニホヘトチリヌルヲワカヨタレソツネナラムウヰノオクヤマケフコエテアサキユメミシヱヒモセス")),
        14 => format!("{n:02}"),
        15 => alpha(n, &chars("가나다라마바사아자차카타파하")),
        _ => n.to_string(),
    }
}

/// Text ▸ Drop Cap.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DropCap {
    /// Number of lines dropped.
    pub lines: u32,
    /// Space after the drop cap (points).
    pub space: f64,
    /// The whole paragraph is indented beside the drop cap.
    pub hanging: bool,
}

impl Default for DropCap {
    fn default() -> Self {
        DropCap { lines: 3, space: 0.0, hanging: false }
    }
}

/// Hyphenation settings of paragraph text.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hyphenation {
    pub break_caps: bool,
    pub break_all_caps: bool,
    pub min_word: u32,
    pub min_before: u32,
    pub min_after: u32,
    /// Hot zone: words starting this close to the right edge move to the next line whole (points).
    pub hot_zone: f64,
}

impl Default for Hyphenation {
    fn default() -> Self {
        Hyphenation { break_caps: true, break_all_caps: false, min_word: 5, min_before: 2, min_after: 2, hot_zone: 36.0 }
    }
}

/// Where a linked frame's text starts in the text of its chain.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Flow {
    /// Character index in the first frame's text.
    pub start: usize,
    /// The frame starts in the middle of a paragraph (no bullet or drop cap for it).
    pub mid_para: bool,
    /// Paragraphs before this frame (list numbers go on from there).
    pub para_index: usize,
}

fn hundred() -> f64 {
    100.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextOnPath {
    pub path: crate::path::NodePath,
    pub offset: f64,
    pub distance: f64,
    pub flip: bool,
}

impl TextObj {
    pub fn artistic(s: &str, format: CharFormat) -> TextObj {
        TextObj {
            content: s.to_string(),
            kind: TextKind::Artistic,
            format,
            spans: vec![],
            align: TextAlign::Left,
            line_spacing: 100.0,
            para_spacing: 0.0,
            word_spacing: 100.0,
            first_indent: 0.0,
            left_indent: 0.0,
            right_indent: 0.0,
            vertical: false,
            columns: 1,
            column_gap: 12.0,
            on_path: None,
            page_number: false,
            tabs: None,
            leader: Leader::default(),
            column_widths: vec![],
            list: None,
            drop_cap: None,
            hyphenate: false,
            hyphenation: Hyphenation::default(),
            link_next: None,
            link_prev: None,
            flow: Flow::default(),
            align_grid: false,
            grid: None,
            web: false,
            frame_shape: None,
            wrap_obstacles: vec![],
            paragraphs: vec![],
        }
    }
    /// Drop the settings of single paragraphs, so that the text's own apply to all of them.
    pub fn clear_paragraph_styles(&mut self) {
        self.paragraphs.clear();
    }
    /// The alignment and the first, left and right indents of paragraph `i`.
    pub fn para_layout(&self, i: usize) -> (TextAlign, f64, f64, f64) {
        let p = self.paragraphs.get(i);
        (
            p.and_then(|p| p.align).unwrap_or(self.align),
            p.and_then(|p| p.first_indent).unwrap_or(self.first_indent),
            p.and_then(|p| p.left_indent).unwrap_or(self.left_indent),
            p.and_then(|p| p.right_indent).unwrap_or(self.right_indent),
        )
    }
    pub fn paragraph(s: &str, w: f64, h: f64, format: CharFormat) -> TextObj {
        let mut t = TextObj::artistic(s, format);
        t.kind = TextKind::Paragraph { width: w, height: h };
        t
    }

    pub fn char_count(&self) -> usize {
        self.content.chars().count()
    }

    /// Format for character `i` (spans override the default).
    pub fn format_at(&self, i: usize) -> &CharFormat {
        for s in self.spans.iter().rev() {
            if i >= s.start && i < s.end {
                return &s.format;
            }
        }
        &self.format
    }

    /// The formats of the characters from `a` up to `b`, one for each run of them; the text's own
    /// when there are none.
    pub fn formats_in(&self, a: usize, b: usize) -> Vec<&CharFormat> {
        let mut spans: Vec<&Span> = self.spans.iter().filter(|s| s.end > a && s.start < b && s.end > s.start).collect();
        spans.sort_by_key(|s| s.start);
        let (mut out, mut at) = (vec![], a);
        for s in spans {
            if s.start > at {
                out.push(&self.format);
            }
            out.push(&s.format);
            at = at.max(s.end);
        }
        if at < b || out.is_empty() {
            out.push(&self.format);
        }
        out
    }

    /// Apply a format change to a char range.
    pub fn apply_format(&mut self, start: usize, end: usize, f: impl Fn(&mut CharFormat)) {
        if start >= end {
            return;
        }
        if start == 0 && end >= self.char_count() {
            f(&mut self.format);
            for s in self.spans.iter_mut() {
                f(&mut s.format);
            }
            return;
        }
        // split into per-char formats and rebuild spans
        let n = self.char_count();
        let mut per: Vec<CharFormat> = (0..n).map(|i| self.format_at(i).clone()).collect();
        for fmt in per.iter_mut().take(end.min(n)).skip(start) {
            f(fmt);
        }
        self.rebuild_spans(per);
    }

    fn rebuild_spans(&mut self, per: Vec<CharFormat>) {
        self.spans.clear();
        let mut i = 0;
        while i < per.len() {
            let mut j = i + 1;
            while j < per.len() && per[j] == per[i] {
                j += 1;
            }
            if per[i] != self.format {
                self.spans.push(Span { start: i, end: j, format: per[i].clone() });
            }
            i = j;
        }
    }

    /// Insert text at char index, keeping span positions consistent.
    pub fn insert(&mut self, at: usize, s: &str) {
        let byte = char_to_byte(&self.content, at);
        self.content.insert_str(byte, s);
        let k = s.chars().count();
        for sp in self.spans.iter_mut() {
            if sp.start >= at && at != 0 || sp.start > at {
                sp.start += k;
                sp.end += k;
            } else if sp.end >= at {
                sp.end += k;
            }
        }
    }

    pub fn delete(&mut self, start: usize, end: usize) {
        if start >= end {
            return;
        }
        let b0 = char_to_byte(&self.content, start);
        let b1 = char_to_byte(&self.content, end);
        self.content.replace_range(b0..b1, "");
        let k = end - start;
        for sp in self.spans.iter_mut() {
            let adj = |x: usize| if x <= start { x } else if x >= end { x - k } else { start };
            sp.start = adj(sp.start);
            sp.end = adj(sp.end);
        }
        self.spans.retain(|s| s.end > s.start);
    }
}

pub fn char_to_byte(s: &str, ci: usize) -> usize {
    s.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(s.len())
}

// ---------------------------------------------------------------------------------------------
// Font database
// ---------------------------------------------------------------------------------------------

pub struct FontDb {
    pub db: fontdb::Database,
    families: Vec<String>,
    /// Every family name a face answers to, by its lowercase form.
    by_lower: HashMap<String, String>,
    /// Families already resolved (see `resolve`).
    resolved: std::cell::RefCell<HashMap<String, crate::fontsub::Resolved>>,
    /// See `legacy`.
    legacy: std::cell::OnceCell<Legacy>,
    face_cache: HashMap<fontdb::ID, Arc<FaceData>>,
    glyph_cache: HashMap<(fontdb::ID, u16, u64), Arc<BezPath>>,
    /// Faces that came embedded in drawings (see `add_embedded`).
    embedded: HashMap<fontdb::ID, EmbeddedFace>,
    /// The face that shows a character its own font lacks, by (character, bold, italic, the kind
    /// of East Asian font); see `fallback_face_like`.
    fallback: HashMap<(char, bool, bool, Option<EastAsian>), Option<fontdb::ID>>,
    /// Windows fonts that aren't installed show in their open equivalents (see `with_equivalents`).
    equivalents: bool,
    /// The layouts of the texts in use (see `layout_shared`), by `text_key`.
    layouts: crate::recent::Recent<u64, (TextObj, Arc<TextLayout>)>,
}

/// A face read from a font embedded in a drawing: kept in memory for the session, never
/// installed on the computer.
#[derive(Clone, Debug)]
struct EmbeddedFace {
    /// The file name to embed it under again.
    file: String,
    /// Its license lets it be used for new text (OS/2 fsType installable or editable); fonts
    /// licensed for preview and print only show the text that already uses them.
    editable: bool,
}

/// The names faces answer to besides their family (see `FontDb::legacy`).
#[derive(Default)]
struct Legacy {
    names: Vec<LegacyName>,
    /// Index into `names` by the name's lowercase form.
    by_lower: HashMap<String, usize>,
    /// The name (a family's or one of `names`) written like this but for spaces, punctuation and
    /// full-width letters (`fontsub::squeeze`).
    by_key: HashMap<String, String>,
    /// See `FontDb::font_list`.
    listed: Arc<Vec<ListedFont>>,
}

/// Faces of the font database (see `FontDb::loaded`).
pub type Faces = std::collections::HashSet<fontdb::ID>;

/// A font as the font lists offer it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedFont {
    /// Its name, in English when it has one: the family's, or the one Windows lists for a weight
    /// or width of it ("Arial Narrow").
    pub name: String,
    /// The same name in other languages ("思源宋体 CN"), to find it by.
    pub also: Vec<String>,
}

/// A name some faces of an installed family go by in other programs.
struct LegacyName {
    name: String,
    /// Where the name comes from: 0 the family name of older programs (name id 1), 1 the full
    /// name (id 4, "Arial Bold"), 2 the PostScript name (id 6, "Arial-BoldMT").
    kind: u8,
    /// An English name (the one to show when there are several).
    english: bool,
    /// The faces that answer to it.
    faces: Vec<fontdb::ID>,
    /// The family of its upright face nearest to a regular weight, with that face's width and
    /// weight.
    family: String,
    stretch: fontdb::Stretch,
    weight: fontdb::Weight,
}

pub struct FaceData {
    pub data: Arc<Vec<u8>>,
    pub index: u32,
    pub units_per_em: f64,
    pub ascender: f64,
    pub descender: f64,
    pub line_gap: f64,
    pub underline_pos: f64,
    pub underline_thick: f64,
    pub cap_height: f64,
}

static FONTS: OnceLock<Mutex<FontDb>> = OnceLock::new();

pub fn fonts() -> &'static Mutex<FontDb> {
    FONTS.get_or_init(|| {
        // Windows: a scan of their own (the interface reads its fonts from the fonts folder);
        // elsewhere the installed fonts the interface finds its fonts in too
        #[cfg(windows)]
        let db = {
            let mut db = fontdb::Database::new();
            crate::sysfonts::load(&mut db);
            db
        };
        #[cfg(not(windows))]
        let db = system_fonts().clone();
        Mutex::new(FontDb::new(db))
    })
}

static SYSTEM: OnceLock<fontdb::Database> = OnceLock::new();

/// The installed fonts, read once for the whole program (see `sysfonts`): the drawing fonts
/// (`fonts`) start from them off Windows, where the interface also finds its fonts in them.
/// The first call reads them; a call meanwhile on another thread waits for it.
pub fn system_fonts() -> &'static fontdb::Database {
    SYSTEM.get_or_init(|| {
        let mut db = fontdb::Database::new();
        crate::sysfonts::load(&mut db);
        db
    })
}

/// A font file used by a document, for embedding when saving.
#[derive(Clone, Debug)]
pub struct FontFile {
    /// File name of the font (e.g. "arial.ttf").
    pub name: String,
    pub data: Arc<Vec<u8>>,
    /// False when the font's license forbids embedding (OS/2 fsType "restricted").
    pub embeddable: bool,
}

/// The font files behind the given (family, bold, italic) faces, without duplicates.
pub fn font_files(faces: &[(String, bool, bool)]) -> Vec<FontFile> {
    let db = fonts().lock();
    let mut out: Vec<FontFile> = Vec::new();
    for (family, bold, italic) in faces {
        let Some(id) = db.query(family, *bold, *italic) else { continue };
        let Some(face) = db.db.face(id) else { continue };
        let name = match (&face.source, db.embedded.get(&id)) {
            (_, Some(e)) => e.file.clone(),
            (fontdb::Source::File(p), None) => p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
            _ => format!("{}.ttf", family),
        };
        if out.iter().any(|f| f.name.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let file = db.db.with_face_data(id, |data, index| {
            let embeddable = ttf_parser::Face::parse(data, index).ok().and_then(|f| f.permissions()).map(|p| p != ttf_parser::Permissions::Restricted).unwrap_or(true);
            (Arc::new(data.to_vec()), embeddable)
        });
        if let Some((data, embeddable)) = file {
            out.push(FontFile { name, data, embeddable });
        }
    }
    out
}

/// Use fonts embedded in a drawing that is opening: (file name, font file) each. See
/// `FontDb::add_embedded`.
pub fn register_embedded_fonts(files: Vec<(String, Arc<Vec<u8>>)>) -> Vec<String> {
    if files.is_empty() {
        return vec![];
    }
    fonts().lock().add_embedded(files)
}

/// Start loading the font database on a background thread, with every name the faces go by, so
/// that the first drawing that names a font in another language doesn't wait for them.
pub fn preload_fonts() {
    std::thread::spawn(|| {
        fonts().lock().legacy();
    });
}

/// Counts the changes of the fonts text is laid out with: those of an opened drawing added, the
/// installed ones read again. What is kept of a layout is only good for the same number.
static FONTS_VERSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// See `FONTS_VERSION`.
pub fn fonts_version() -> u64 {
    FONTS_VERSION.load(std::sync::atomic::Ordering::Relaxed)
}

fn fonts_changed() {
    FONTS_VERSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Read the installed fonts again: those installed or removed since the program started. The fonts
/// embedded in the drawings opened meanwhile stay. Takes as long as at the start, so call it on a
/// thread of its own.
pub fn reload_fonts() {
    let mut db = fontdb::Database::new();
    crate::sysfonts::load(&mut db);
    let new = FontDb::new(db);
    let mut fonts = fonts().lock();
    let embedded = fonts.embedded_files();
    *fonts = new;
    fonts.add_embedded(embedded);
    fonts_changed();
}

impl FontDb {
    /// The fonts of `db`, with Windows fonts that aren't installed shown in their open
    /// equivalents everywhere but on Windows (see `with_equivalents`).
    pub fn new(db: fontdb::Database) -> FontDb {
        FontDb::with_equivalents(db, cfg!(not(windows)))
    }

    /// The fonts of `db`. With `equivalents`, a Windows font that isn't installed shows in the
    /// open font made to its metrics, or its look-alike (`fontsub::EQUIVALENTS`: Liberation Sans
    /// for Arial), as where the installed fonts are Linux's; off on Windows, which has its fonts.
    pub fn with_equivalents(db: fontdb::Database, equivalents: bool) -> FontDb {
        let mut fdb = FontDb { db, families: vec![], by_lower: HashMap::new(), resolved: Default::default(), legacy: Default::default(), face_cache: HashMap::new(), glyph_cache: HashMap::new(), embedded: HashMap::new(), fallback: HashMap::new(), equivalents, layouts: crate::recent::Recent::new(LAYOUT_ROOM) };
        fdb.index();
        fdb
    }

    /// List the families and the names they answer to. Fonts embedded in a drawing whose
    /// license is for preview and print only aren't listed, so they aren't offered for other
    /// text, but are found by name.
    fn index(&mut self) {
        let listed = |f: &&fontdb::FaceInfo| self.embedded.get(&f.id).is_none_or(|e| e.editable);
        let mut fam: Vec<String> = self.db.faces().filter(listed).filter_map(|f| f.families.first().map(|(n, _)| n.clone())).collect();
        fam.sort_by_key(|s| s.to_lowercase());
        fam.dedup();
        let mut by_lower = HashMap::new();
        for f in self.db.faces() {
            for (n, _) in &f.families {
                by_lower.entry(n.to_lowercase()).or_insert_with(|| n.clone());
            }
        }
        self.families = fam;
        self.by_lower = by_lower;
        // texts may show in other faces now
        self.layouts.clear();
    }

    pub fn families(&self) -> &[String] {
        &self.families
    }

    /// Use the fonts embedded in a drawing ((file name, font file) each) for this session,
    /// without installing them: text set in them shows in them instead of a substitute, and
    /// saving with embedded fonts embeds them again. A face that is already there (installed,
    /// or embedded in a drawing opened before) is kept, and a font whose license doesn't allow
    /// embedding is still used to show the drawing it came with. The families of the faces
    /// added.
    pub fn add_embedded(&mut self, files: Vec<(String, Arc<Vec<u8>>)>) -> Vec<String> {
        let same = |a: &fontdb::FaceInfo, b: &fontdb::FaceInfo| {
            a.style == b.style && a.weight == b.weight && a.stretch == b.stretch && a.families.iter().any(|(x, _)| b.families.iter().any(|(y, _)| x.eq_ignore_ascii_case(y)))
        };
        let mut added = vec![];
        for (file, data) in files {
            let editable = ttf_parser::Face::parse(&data, 0).ok().and_then(|f| f.permissions()).is_none_or(|p| matches!(p, ttf_parser::Permissions::Installable | ttf_parser::Permissions::Editable));
            let ids = self.db.load_font_source(fontdb::Source::Binary(data));
            for &id in ids.iter() {
                let Some(face) = self.db.face(id) else { continue };
                if self.db.faces().any(|g| !ids.contains(&g.id) && same(g, face)) {
                    self.db.remove_face(id);
                    continue;
                }
                if let Some((n, _)) = face.families.first() {
                    added.push(n.clone());
                }
                self.embedded.insert(id, EmbeddedFace { file: file.clone(), editable });
            }
        }
        if !added.is_empty() {
            self.index();
            self.resolved.borrow_mut().clear();
            // the other names faces go by are read again when needed
            self.legacy = Default::default();
            self.fallback.clear();
            fonts_changed();
        }
        added.sort();
        added.dedup();
        added
    }

    /// The font files `add_embedded` added faces of, as it takes them.
    fn embedded_files(&self) -> Vec<(String, Arc<Vec<u8>>)> {
        let mut out: Vec<(String, Arc<Vec<u8>>)> = vec![];
        for (id, e) in &self.embedded {
            let Some(data) = self.db.with_face_data(*id, |d, _| d.to_vec()) else { continue };
            if !out.iter().any(|(_, d)| **d == data) {
                out.push((e.file.clone(), Arc::new(data)));
            }
        }
        out
    }

    /// The fonts for a font list, by name: every family, and the names Windows lists for its other
    /// weights and widths ("Arial Narrow", "Segoe UI Semibold"), which drawings use too. Not those
    /// embedded in a drawing for preview and print only.
    pub fn font_list(&self) -> Arc<Vec<ListedFont>> {
        self.legacy().listed.clone()
    }

    /// The installed family that shows `family`: the family itself (ignoring case), else a
    /// look-alike from `fontsub::ALIASES`, else an installed face of the width its name asks
    /// for, else the generic sans-serif face. Always the same answer for the same fonts.
    pub fn resolve(&self, family: &str) -> crate::fontsub::Resolved {
        if let Some(r) = self.resolved.borrow().get(family) {
            return r.clone();
        }
        let r = self.resolve_uncached(family);
        self.resolved.borrow_mut().insert(family.to_string(), r.clone());
        r
    }

    /// The family's installed name, when a face answers to it: its family (ignoring case), or
    /// another name its faces go by (see `legacy`): the name Windows lists for a width, weight
    /// or optical size of a family (fontdb files "Arial Narrow" under "Arial" with a condensed
    /// width, "Futura PT Book" under "Futura PT", "Sitka Text" under "Sitka"), in any of the
    /// font's languages, or the name of one face ("Arial Bold", "Arial-BoldMT").
    fn installed(&self, family: &str) -> Option<crate::fontsub::Resolved> {
        use crate::fontsub::{How, Resolved};
        let lower = family.to_lowercase();
        if let Some(f) = self.by_lower.get(&lower) {
            return Some(Resolved { family: f.clone(), name: f.clone(), stretch: fontdb::Stretch::Normal, weight: None, how: How::Installed });
        }
        let legacy = self.legacy();
        legacy.by_lower.get(&lower).map(|&i| {
            let l = &legacy.names[i];
            Resolved { family: l.family.clone(), name: l.name.clone(), stretch: l.stretch, weight: Some(l.weight), how: How::Installed }
        })
    }

    /// The names faces go by besides their family (which fontdb takes from the typographic
    /// family, name id 16, when the font has one): the family names their files give older
    /// programs (name id 1), which is what Windows lists and what CorelDRAW writes in drawings,
    /// then full names (id 4) and PostScript names (id 6), in every language the font has.
    /// Read once, the first time a name isn't a family.
    fn legacy(&self) -> &Legacy {
        self.legacy.get_or_init(|| {
            use crate::fontnames::{face_names, Kind};
            let mut out = Legacy::default();
            let mut listed: std::collections::BTreeMap<String, ListedFont> = Default::default();
            for f in self.db.faces() {
                // only the name table: this reads every installed face
                let names = self.db.with_face_data(f.id, face_names).unwrap_or_default();
                if self.embedded.get(&f.id).is_none_or(|e| e.editable) {
                    list_face(&mut listed, f, &names);
                }
                for n in names {
                    let (name, english) = (n.text.clone(), n.english());
                    let kind = match n.kind {
                        Kind::Typographic | Kind::Family => 0,
                        Kind::Full => 1,
                        Kind::PostScript => 2,
                    };
                    let lower = name.to_lowercase();
                    // a family's own name is found as a family
                    if name.is_empty() || self.by_lower.contains_key(&lower) {
                        continue;
                    }
                    match out.by_lower.get(&lower).map(|&i| &mut out.names[i]) {
                        // a family name of older programs comes before a face's own names
                        Some(l) if kind < l.kind => {
                            l.kind = kind;
                            l.english = english;
                            l.faces = vec![f.id];
                        }
                        Some(l) if kind == l.kind => {
                            l.english |= english;
                            if !l.faces.contains(&f.id) {
                                l.faces.push(f.id);
                            }
                        }
                        Some(_) => {}
                        None => {
                            out.by_lower.insert(lower, out.names.len());
                            let family = f.families.first().map(|(n, _)| n.clone()).unwrap_or_default();
                            out.names.push(LegacyName { name, kind, english, faces: vec![f.id], family, stretch: f.stretch, weight: f.weight });
                        }
                    }
                }
            }
            // each name stands for its upright face nearest to a regular weight (bold and italic
            // faces of "Arial Narrow" carry the same name)
            let rank = |f: &fontdb::FaceInfo| (f.style != fontdb::Style::Normal, (f.weight.0 as i32 - 400).abs());
            for l in &mut out.names {
                if let Some(f) = l.faces.iter().filter_map(|id| self.db.face(*id)).min_by_key(|f| rank(f)) {
                    l.family = f.families.first().map(|(n, _)| n.clone()).unwrap_or_default();
                    l.stretch = f.stretch;
                    l.weight = f.weight;
                }
            }
            // a family's name comes before the names of its faces
            let mut by_key: HashMap<String, String> = HashMap::new();
            for (n, _) in self.db.faces().flat_map(|f| &f.families) {
                by_key.entry(crate::fontsub::squeeze(n)).or_insert_with(|| n.clone());
            }
            for kind in 0..=2 {
                for l in out.names.iter().filter(|l| l.kind == kind) {
                    by_key.entry(crate::fontsub::squeeze(&l.name)).or_insert_with(|| l.name.clone());
                }
            }
            by_key.remove("");
            out.by_key = by_key;
            out.listed = Arc::new(listed.into_values().collect());
            out
        })
    }

    /// The installed font whose name is `family` but for spaces, punctuation and full-width
    /// letters ("思源宋体CN" is "思源宋体 CN").
    fn loosely_installed(&self, family: &str) -> Option<crate::fontsub::Resolved> {
        self.installed(self.legacy().by_key.get(&crate::fontsub::squeeze(family))?)
    }

    /// The face of a name from `legacy` for bold and italic: one of the faces that go by the
    /// name ("Sitka Text" is one of several optical sizes of "Sitka", all of the same weight
    /// and width, so the family alone can't tell them apart). None when none of them has the
    /// slant, or bold is asked for and none is heavier (bold "Segoe UI Semibold" is Segoe UI
    /// Bold); the family then has the face.
    fn legacy_face(&self, name: &str, bold: bool, italic: bool) -> Option<fontdb::ID> {
        let legacy = self.legacy.get()?;
        let l = &legacy.names[*legacy.by_lower.get(&name.to_lowercase())?];
        let base = l.weight.0;
        let want = if bold { base.max(700) } else { base };
        let (dist, id) = l
            .faces
            .iter()
            .filter_map(|id| self.db.face(*id))
            .filter(|f| (f.style != fontdb::Style::Normal) == italic)
            .filter(|f| !bold || f.weight.0 > base || (base >= 700 && f.weight.0 >= base))
            .map(|f| ((f.weight.0 as i32 - want as i32).abs(), f.id))
            .min()?;
        (bold || dist <= 100).then_some(id)
    }

    /// The installed family of a Windows font's open equivalent (`fontsub::EQUIVALENTS`), when
    /// equivalents are on (see `with_equivalents`).
    fn equivalent(&self, family: &str) -> Option<crate::fontsub::Resolved> {
        if !self.equivalents {
            return None;
        }
        crate::fontsub::equivalents(family).iter().find_map(|e| self.installed(e))
    }

    fn resolve_uncached(&self, family: &str) -> crate::fontsub::Resolved {
        use crate::fontsub::{aliases, width_hint, How, Resolved, Width, CONDENSED};
        if self.db.faces().any(|f| f.families.iter().any(|(n, _)| n == family)) {
            return Resolved { family: family.to_string(), name: family.to_string(), stretch: fontdb::Stretch::Normal, weight: None, how: How::Installed };
        }
        if let Some(r) = self.installed(family) {
            return r;
        }
        // the name as Windows has it: without spaces or NULs around it, the "@" of a vertical
        // East Asian font, or the script an old font list adds ("Arial Cyr", "Times New Roman CE")
        let plain = crate::fontsub::undecorated(family);
        let plain = [plain, crate::fontsub::without_script(plain)];
        if let Some(r) = plain.into_iter().filter(|n| *n != family && !n.is_empty()).find_map(|n| self.installed(n)).or_else(|| plain.into_iter().find_map(|n| self.loosely_installed(n))) {
            return r;
        }
        let with = |r: Resolved, how| Resolved { how, ..r };
        // a Windows font where Windows' fonts aren't installed: the open font made to its metrics
        if let Some(r) = self.equivalent(family) {
            return with(r, How::Alias);
        }
        let alias = aliases(family);
        if let Some(r) = alias.iter().find_map(|a| self.installed(a).or_else(|| self.equivalent(a))) {
            return with(r, How::Alias);
        }
        // the same family made for another region ("Source Han Serif SC" for "... CN"), else a
        // font with the letters a Chinese, Japanese or Korean font's name says it has
        if let Some(r) = crate::cjkfonts::other_regions(plain[0]).iter().find_map(|n| self.installed(n)) {
            return with(r, How::Alias);
        }
        if let Some(r) = crate::cjkfonts::east_asian(plain[0]).and_then(|e| crate::cjkfonts::stand_ins(e).find_map(|n| self.installed(n))) {
            return with(r, How::Letters);
        }
        // the width the name asks for, or the width of the look-alike that isn't installed
        let want = match width_hint(family) {
            Width::Normal => alias.first().map(|a| width_hint(a)).unwrap_or(Width::Normal),
            w => w,
        };
        if want == Width::Condensed {
            if let Some(r) = CONDENSED.iter().find_map(|a| self.installed(a)) {
                return with(r, How::Width);
            }
        }
        if want != Width::Normal {
            // the installed upright face nearest to the width and to a regular weight, then the
            // first by name
            let target = if want == Width::Condensed { fontdb::Stretch::Condensed } else { fontdb::Stretch::Expanded };
            let side = |s: fontdb::Stretch| (s.to_number() as i32 - 5).signum();
            let best = self
                .db
                .faces()
                .filter(|f| f.style == fontdb::Style::Normal && side(f.stretch) == side(target))
                .filter_map(|f| f.families.first().map(|(n, _)| ((f.stretch.to_number() as i32 - target.to_number() as i32).abs(), (f.weight.0 as i32 - 400).abs(), n.to_lowercase(), n, f.stretch)))
                .min();
            if let Some((.., n, stretch)) = best {
                // the name Windows lists for that width of the family ("Arial Narrow"), in English
                // when it has one
                let name = self
                    .legacy()
                    .names
                    .iter()
                    .filter(|l| l.kind == 0 && &l.family == n && l.stretch == stretch)
                    .min_by_key(|l| (!l.english, l.name.clone()))
                    .map(|l| l.name.clone())
                    .unwrap_or_else(|| n.clone());
                return Resolved { family: n.clone(), name, stretch, weight: None, how: How::Width };
            }
        }
        let sans = self.db.query(&fontdb::Query { families: &[fontdb::Family::SansSerif], ..Default::default() }).or_else(|| self.db.faces().next().map(|f| f.id));
        let name = sans.and_then(|id| self.db.face(id)).and_then(|f| f.families.first().map(|(n, _)| n.clone())).unwrap_or_default();
        Resolved { family: name.clone(), name, stretch: fontdb::Stretch::Normal, weight: None, how: How::Fallback }
    }

    /// The font that stands in for `family` when it isn't installed (None when it is), by the
    /// name the user knows it by.
    pub fn substitute(&self, family: &str) -> Option<String> {
        let r = self.resolve(family);
        r.substituted().then_some(r.name)
    }

    pub fn query(&self, family: &str, bold: bool, italic: bool) -> Option<fontdb::ID> {
        let r = self.resolve(family);
        if r.name != r.family {
            if let Some(id) = self.legacy_face(&r.name, bold, italic) {
                return Some(id);
            }
        }
        let fams = [fontdb::Family::Name(&r.family), fontdb::Family::SansSerif];
        let q = fontdb::Query {
            families: &fams,
            // a font listed under a weight of its own ("Segoe UI Semibold") keeps it unless bold
            weight: match (bold, r.weight) {
                (true, w) => fontdb::Weight(w.map_or(700, |w| w.0.max(700))),
                (false, Some(w)) => w,
                (false, None) => fontdb::Weight::NORMAL,
            },
            style: if italic { fontdb::Style::Italic } else { fontdb::Style::Normal },
            stretch: r.stretch,
        };
        self.db.query(&q).or_else(|| self.db.faces().next().map(|f| f.id))
    }

    /// An installed face that has a glyph for `c`, for text whose own font lacks it (Japanese
    /// typed in Arial): the character shows in that face, as Windows' font linking does, while
    /// the text keeps its font. The faces usual for the character's script are tried first, then
    /// faces with a wide repertoire. `None` when none of them has the character.
    pub fn fallback_face(&mut self, c: char, bold: bool, italic: bool) -> Option<fontdb::ID> {
        self.fallback_face_like(c, bold, italic, None)
    }

    /// [`FontDb::fallback_face`] for text in an East Asian font of the kind `like`: the fonts of
    /// its kind come first, so a character a Chinese serif font lacks shows in another one.
    fn fallback_face_like(&mut self, c: char, bold: bool, italic: bool, like: Option<EastAsian>) -> Option<fontdb::ID> {
        let like = like.filter(|_| is_east_asian(c));
        if let Some(r) = self.fallback.get(&(c, bold, italic, like)) {
            return *r;
        }
        // where Windows' fonts aren't installed, the fonts Linux has after them
        let (script, free) = fallback_families(c);
        let (free, free_any): (&[&str], &[&str]) = if cfg!(windows) { (&[], &[]) } else { (free, FREE_FALLBACK_ANY) };
        let kind = like.into_iter().flat_map(crate::cjkfonts::stand_ins);
        let found = kind.chain(script.iter().chain(free).chain(FALLBACK_ANY).chain(free_any).copied()).find_map(|family| {
            let fams = [fontdb::Family::Name(family)];
            let q = fontdb::Query {
                families: &fams,
                weight: if bold { fontdb::Weight::BOLD } else { fontdb::Weight::NORMAL },
                style: if italic { fontdb::Style::Italic } else { fontdb::Style::Normal },
                stretch: fontdb::Stretch::Normal,
            };
            let id = self.db.query(&q)?;
            let face = self.face(id)?;
            face_has_glyph(&face, c).then_some(id)
        });
        self.fallback.insert((c, bold, italic, like), found);
        found
    }

    pub fn face(&mut self, id: fontdb::ID) -> Option<Arc<FaceData>> {
        if let Some(f) = self.face_cache.get(&id) {
            return Some(f.clone());
        }
        let fd = self.db.with_face_data(id, |data, index| {
            let face = ttf_parser::Face::parse(data, index).ok()?;
            let upem = face.units_per_em() as f64;
            let ul = face.underline_metrics();
            Some(FaceData {
                data: Arc::new(data.to_vec()),
                index,
                units_per_em: upem,
                ascender: face.ascender() as f64,
                descender: face.descender() as f64,
                line_gap: face.line_gap() as f64,
                underline_pos: ul.map(|u| u.position as f64).unwrap_or(-upem * 0.1),
                underline_thick: ul.map(|u| u.thickness as f64).unwrap_or(upem * 0.05),
                cap_height: face.capital_height().map(|h| h as f64).filter(|h| *h > 0.0).unwrap_or(upem * 0.7),
            })
        })??;
        let fd = Arc::new(fd);
        self.face_cache.insert(id, fd.clone());
        Some(fd)
    }

    /// The installed face that shows `family`, with where its file is: to draw a sample of it
    /// (`fontsample`) without `face`, which keeps every font it is asked for in memory.
    pub fn face_info(&self, family: &str) -> Option<fontdb::FaceInfo> {
        self.query(family, false, false).and_then(|id| self.db.face(id)).cloned()
    }

    /// The faces kept in memory: those text was laid out with (see `unload_all_but`).
    pub fn loaded(&self) -> Faces {
        self.face_cache.keys().copied().collect()
    }

    /// Let go of the faces loaded since `loaded` gave `keep`: text shown in one font after
    /// another, to choose one, would leave them all in memory. One still needed is read again.
    pub fn unload_all_but(&mut self, keep: &Faces) {
        self.face_cache.retain(|id, _| keep.contains(id));
        self.glyph_cache.retain(|(id, ..), _| keep.contains(id));
    }

    fn glyph(&mut self, id: fontdb::ID, face: &FaceData, gid: u16, vars: &[(String, f32)]) -> Arc<BezPath> {
        let vkey = vars_key(vars);
        if let Some(g) = self.glyph_cache.get(&(id, gid, vkey)) {
            return g.clone();
        }
        let mut b = OutlineBuilder(BezPath::new());
        if let Ok(mut f) = ttf_parser::Face::parse(&face.data, face.index) {
            for (tag, v) in vars {
                f.set_variation(ttf_parser::Tag::from_bytes_lossy(tag.as_bytes()), *v);
            }
            f.outline_glyph(ttf_parser::GlyphId(gid), &mut b);
        }
        let g = Arc::new(b.0);
        self.glyph_cache.insert((id, gid, vkey), g.clone());
        g
    }

    /// The design axes of a variable font: (tag, name, minimum, default, maximum). Empty for
    /// fonts that are not variable.
    pub fn variation_axes(&mut self, family: &str, bold: bool, italic: bool) -> Vec<(String, String, f32, f32, f32)> {
        let Some(face) = self.query(family, bold, italic).and_then(|id| self.face(id)) else { return vec![] };
        let Ok(f) = ttf_parser::Face::parse(&face.data, face.index) else { return vec![] };
        f.variation_axes()
            .into_iter()
            .filter(|a| !a.hidden)
            .map(|a| {
                let tag = a.tag.to_string();
                let name = f
                    .names()
                    .into_iter()
                    .find(|n| n.name_id == a.name_id && n.is_unicode())
                    .and_then(|n| n.to_string())
                    .unwrap_or_else(|| match tag.as_str() {
                        "wght" => "Weight".into(),
                        "wdth" => "Width".into(),
                        "ital" => "Italic".into(),
                        "slnt" => "Slant".into(),
                        "opsz" => "Optical Size".into(),
                        _ => tag.clone(),
                    });
                (tag, name, a.min_value, a.def_value, a.max_value)
            })
            .collect()
    }
}

/// Add a face to the font list (see `FontDb::font_list`): under its family, and under the name
/// Windows lists it by when that is another one.
fn list_face(list: &mut std::collections::BTreeMap<String, ListedFont>, face: &fontdb::FaceInfo, names: &[crate::fontnames::FaceName]) {
    use crate::fontnames::Kind;
    let mut add = |name: &str, also: &[&str]| {
        let e = list.entry(name.to_lowercase()).or_insert_with(|| ListedFont { name: name.to_string(), also: vec![] });
        for a in also {
            if !a.eq_ignore_ascii_case(&e.name) && !e.also.iter().any(|x| x == a) {
                e.also.push(a.to_string());
            }
        }
    };
    let Some((family, _)) = face.families.first() else { return };
    let of = |kind: Kind| names.iter().filter(move |n| n.kind == kind);
    let mut all: Vec<&str> = face.families.iter().map(|(n, _)| n.as_str()).chain(of(Kind::Typographic).map(|n| n.text.as_str())).collect();
    let windows: Vec<&str> = of(Kind::Family).map(|n| n.text.as_str()).collect();
    match of(Kind::Family).find(|n| n.english()).map(|n| n.text.as_str()).or(windows.first().copied()) {
        Some(name) if !windows.iter().any(|w| all.iter().any(|a| a.eq_ignore_ascii_case(w))) => add(name, &windows),
        _ => all.extend(windows),
    }
    add(family, &all);
}

pub(crate) struct OutlineBuilder(pub(crate) BezPath);

impl ttf_parser::OutlineBuilder for OutlineBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((x as f64, -y as f64));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((x as f64, -y as f64));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to((x1 as f64, -y1 as f64), (x as f64, -y as f64));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.curve_to((x1 as f64, -y1 as f64), (x2 as f64, -y2 as f64), (x as f64, -y as f64));
    }
    fn close(&mut self) {
        self.0.close_path();
    }
}

// ---------------------------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------------------------

/// One laid-out glyph.
#[derive(Clone, Debug)]
pub struct LaidGlyph {
    /// Index of the source character.
    pub char_index: usize,
    /// Pen position (baseline origin) in object-local coordinates.
    pub origin: Point,
    pub advance: f64,
    pub size: f64,
    /// Glyph outline already positioned in local coordinates.
    pub path: Arc<BezPath>,
    pub transform: Affine,
    pub color: Option<Color>,
    pub line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct LaidLine {
    pub baseline: f64,
    pub ascent: f64,
    pub descent: f64,
    pub x0: f64,
    pub x1: f64,
    pub first_char: usize,
    pub end_char: usize,
    /// The line is past the bottom of its frame (overflow text): it is not drawn.
    pub hidden: bool,
    pub column: usize,
}

#[derive(Clone, Debug, Default)]
pub struct TextLayout {
    pub glyphs: Vec<LaidGlyph>,
    pub lines: Vec<LaidLine>,
    /// Decorations (underline/strike) as filled rectangles with their colors.
    pub decorations: Vec<(Rect, Option<Color>)>,
    pub bounds: Rect,
    /// Char index -> caret position (x, baseline, line): where the pen is, without the characters'
    /// own shifts and angles.
    pub carets: Vec<(f64, f64, usize)>,
    /// Char index -> where the character starts as shown, on the baseline, and the way it runs
    /// there (radians, clockwise): with its own shifts and angle, along the path of text on one.
    pub shown: Vec<(Point, f64)>,
    /// The text follows a path.
    pub on_path: bool,
    pub overflow: bool,
    /// The first character that does not fit in the frame (the text length when all of it fits).
    pub fit_end: usize,
}

impl TextLayout {
    /// The whole text as a single path (glyphs + decorations) for one color group.
    pub fn to_path(&self) -> BezPath {
        let mut bp = BezPath::new();
        for g in &self.glyphs {
            bp.extend((g.transform * (*g.path).clone()).elements().iter().copied());
        }
        for (r, _) in &self.decorations {
            bp.extend(r.to_path(0.1).elements().iter().copied());
        }
        bp
    }

    /// Paths grouped by color override (None = object fill).
    pub fn colored_paths(&self) -> Vec<(Option<Color>, BezPath)> {
        let mut groups: Vec<(Option<Color>, BezPath)> = vec![];
        let mut push = |c: Option<Color>, els: &BezPath| {
            if let Some(g) = groups.iter_mut().find(|g| g.0 == c) {
                g.1.extend(els.elements().iter().copied());
            } else {
                groups.push((c, els.clone()));
            }
        };
        for g in &self.glyphs {
            push(g.color, &(g.transform * (*g.path).clone()));
        }
        for (r, c) in &self.decorations {
            push(*c, &r.to_path(0.1));
        }
        groups
    }

    /// The place of character `i` as shown (its start on the baseline is the origin) and its width.
    pub fn cell(&self, i: usize) -> Option<(Affine, f64)> {
        let ((x, _, line), next) = (*self.carets.get(i)?, self.carets.get(i + 1)?);
        let (p, angle) = *self.shown.get(i)?;
        let end = if next.2 == line { next.0 } else { self.lines.get(line)?.x1 };
        Some((Affine::translate(p.to_vec2()) * Affine::rotate(angle), (end - x).max(0.0)))
    }

    /// Whether character `i` is shown away from where the pen put it.
    fn moved(&self, i: usize) -> bool {
        matches!((self.carets.get(i), self.shown.get(i)), (Some(c), Some((p, angle))) if (p.x - c.0).abs() + (p.y - c.1).abs() + angle.abs() > 1e-9)
    }

    /// Char index nearest to a local point.
    pub fn hit(&self, p: Point) -> usize {
        if self.carets.is_empty() {
            return 0;
        }
        let any_visible = self.lines.iter().any(|l| !l.hidden);
        let seen = |i: usize| self.lines.get(self.carets[i].2).is_none_or(|l| !l.hidden || !any_visible);
        // a character moved or turned on its own: before it, or after it
        for i in (0..self.carets.len().saturating_sub(1)).filter(|&i| self.moved(i) && seen(i)) {
            let (Some((place, w)), Some(l)) = (self.cell(i), self.lines.get(self.carets[i].2)) else { continue };
            let q = place.inverse() * p;
            if w > 0.0 && (0.0..=w).contains(&q.x) && (-l.ascent..=l.descent).contains(&q.y) {
                return if q.x < w / 2.0 { i } else { i + 1 };
            }
        }
        if self.on_path {
            let far = |i: usize| self.shown.get(i).map_or(f64::INFINITY, |s| (s.0 - p).hypot2());
            return (0..self.carets.len()).filter(|&i| seen(i)).min_by(|&a, &b| far(a).total_cmp(&far(b))).unwrap_or(0);
        }
        let mut best = 0;
        let mut bd = f64::INFINITY;
        // choose line by baseline proximity first
        let mut line = 0;
        let mut ld = f64::INFINITY;
        for (i, l) in self.lines.iter().enumerate() {
            if l.hidden && any_visible {
                continue;
            }
            let mid = l.baseline - (l.ascent - l.descent) / 2.0 + l.descent;
            let top = l.baseline - l.ascent;
            let bot = l.baseline + l.descent;
            let inside_x = p.x >= l.x0 - 4.0 && p.x <= l.x1.max(l.x0 + 8.0) + 4.0;
            let d = if p.y >= top && p.y <= bot { if inside_x { 0.0 } else { 0.5 + (p.x - (l.x0 + l.x1) / 2.0).abs() * 1e-3 } } else { (p.y - mid).abs() + 1.0 };
            if d < ld {
                ld = d;
                line = i;
            }
        }
        for (i, c) in self.carets.iter().enumerate() {
            if c.2 != line {
                continue;
            }
            let d = (c.0 - p.x).abs();
            if d < bd {
                bd = d;
                best = i;
            }
        }
        best
    }
}

struct ShapedChar {
    ch: char,
    glyphs: Vec<(u16, f64, f64, f64)>, // gid, x_advance, x_offset, y_offset (pt)
    /// The size of the glyphs (small capitals are smaller than the font size).
    size: f64,
    advance: f64,
    face_id: fontdb::ID,
    face: Arc<FaceData>,
    fmt: CharFormat,
}

pub fn layout(t: &TextObj) -> TextLayout {
    (*layout_shared(t)).clone()
}

/// How many characters of text keep their layouts (in each half of a `Recent`): a layout takes
/// about 150 bytes a character.
const LAYOUT_ROOM: usize = 100_000;

/// The layout of `t`, made once for all who ask for the same text: drawing, culling, the overlay
/// and picking need the layouts of the texts on the page in every frame, and making one takes
/// far longer than finding it (#174). A text that changed in any way gets a new one.
pub fn layout_shared(t: &TextObj) -> Arc<TextLayout> {
    let key = text_key(t);
    let mut db = fonts().lock();
    if let Some((_, l)) = db.layouts.get(&key).filter(|(of, _)| of == t) {
        return l.clone();
    }
    let l = Arc::new(layout_with(&mut db, t));
    // some room for the texts themselves, also for empty ones
    db.layouts.put(key, (t.clone(), l.clone()), l.carets.len() + 20);
    l
}

/// A hash of what texts differ in most (`layout_shared` compares the texts themselves).
fn text_key(t: &TextObj) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let format = |f: &CharFormat, h: &mut std::collections::hash_map::DefaultHasher| {
        (&f.font, f.size.to_bits(), f.bold, f.italic, f.underline, f.strike, f.color, f.tracking.to_bits()).hash(h);
        (f.baseline_shift.to_bits(), f.char_shift.to_bits(), f.char_angle.to_bits(), f.caps, f.small_caps).hash(h);
        vars_key(&f.variations).hash(h);
    };
    t.content.hash(&mut h);
    format(&t.format, &mut h);
    for s in &t.spans {
        (s.start, s.end).hash(&mut h);
        format(&s.format, &mut h);
    }
    if let TextKind::Paragraph { width, height } = t.kind {
        (width.to_bits(), height.to_bits()).hash(&mut h);
    }
    (t.align as u8, t.line_spacing.to_bits(), t.para_spacing.to_bits(), t.columns, t.paragraphs.len(), t.wrap_obstacles.len()).hash(&mut h);
    (t.flow.start, t.flow.para_index, t.grid.map(|g| (g.0.to_bits(), g.1.to_bits()))).hash(&mut h);
    t.on_path.as_ref().map(|p| (p.offset.to_bits(), p.distance.to_bits(), p.flip)).hash(&mut h);
    h.finish()
}

/// Shape one run of text in one face: glyphs per character.
/// A key for a set of axis values (0 = the default instance).
fn vars_key(vars: &[(String, f32)]) -> u64 {
    use std::hash::{Hash, Hasher};
    if vars.is_empty() {
        return 0;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (t, v) in vars {
        t.hash(&mut h);
        v.to_bits().hash(&mut h);
    }
    h.finish() | 1
}

/// The characters `apart` are not joined to the one before (no ligature), but keep their kerning.
fn shape_run(face: &FaceData, run: &str, scale: f64, n: usize, vars: &[(String, f32)], apart: &[usize]) -> Vec<Vec<(u16, f64, f64, f64)>> {
    let mut per_char: Vec<Vec<(u16, f64, f64, f64)>> = vec![vec![]; n];
    if n == 0 {
        return per_char;
    }
    if let Some(mut rb) = rustybuzz::Face::from_slice(&face.data, face.index) {
        if !vars.is_empty() {
            let v: Vec<rustybuzz::Variation> = vars.iter().map(|(t, v)| rustybuzz::Variation { tag: ttf_parser::Tag::from_bytes_lossy(t.as_bytes()), value: *v }).collect();
            rb.set_variations(&v);
        }
        // a symbol font (Wingdings) has its pictures away from the characters typed for them
        let symbols: String;
        let run = if rb.tables().cmap.is_some_and(|c| c.subtables.into_iter().any(|s| s.is_unicode())) {
            run
        } else {
            symbols = run.chars().map(|c| if rb.glyph_index(c).is_none() { symbol_code(c).and_then(char::from_u32).unwrap_or(c) } else { c }).collect();
            &symbols
        };
        // cluster = byte offset in `shaped`: the run, with a non-joiner before the characters apart
        let mut shaped = String::with_capacity(run.len() + 3 * apart.len());
        let mut byte_to_char = vec![];
        for (ci, c) in run.chars().enumerate() {
            if apart.contains(&ci) {
                shaped.push('\u{200C}');
            }
            shaped.push(c);
            byte_to_char.resize(shaped.len(), ci);
        }
        let mut buf = rustybuzz::UnicodeBuffer::new();
        buf.push_str(&shaped);
        let gb = rustybuzz::shape(&rb, &[], buf);
        for (info, pos) in gb.glyph_infos().iter().zip(gb.glyph_positions()) {
            let ci = byte_to_char.get(info.cluster as usize).copied().unwrap_or(0).min(n - 1);
            per_char[ci].push((info.glyph_id as u16, pos.x_advance as f64 * scale, pos.x_offset as f64 * scale, pos.y_offset as f64 * scale));
        }
    }
    per_char
}

/// Characters shaped on their own (no glyph of the font, or a width of their own).
fn is_special(c: char) -> bool {
    matches!(c, '\n' | '\t' | COLUMN_BREAK | SOFT_HYPHEN | EM_SPACE | EN_SPACE | QUARTER_EM_SPACE)
}

/// Faces usual for the script of `c`, tried first when a text's font lacks it (Windows, then
/// macOS and Linux names). Han characters go to Japanese faces first: they are shared with
/// Chinese, and kana typed next to them must match. Then more for where Windows' fonts aren't
/// installed (the Chinese, Japanese, Korean and Thai fonts Linux distributions install), tried
/// after the first ones there only.
fn fallback_families(c: char) -> (&'static [&'static str], &'static [&'static str]) {
    const KOREAN: &[&str] = &["Malgun Gothic", "Gulim", "Apple SD Gothic Neo", "Noto Sans CJK KR", "Noto Sans KR", "NanumGothic"];
    const CJK: &[&str] = &["Yu Gothic", "Meiryo", "MS Gothic", "Microsoft YaHei", "Microsoft JhengHei", "SimSun", "Hiragino Sans", "PingFang SC", "Noto Sans CJK JP", "Noto Sans JP", "Source Han Sans", "Malgun Gothic"];
    const THAI: &[&str] = &["Leelawadee UI", "Tahoma", "Thonburi", "Noto Sans Thai"];
    const INDIC: &[&str] = &["Nirmala UI", "Kohinoor Devanagari", "Noto Sans Devanagari"];
    const KOREAN_FREE: &[&str] = &["UnDotum", "Baekmuk Gulim", "WenQuanYi Micro Hei", "WenQuanYi Zen Hei", "Droid Sans Fallback"];
    const CJK_FREE: &[&str] = &["Noto Sans CJK SC", "Noto Sans CJK TC", "IPAGothic", "WenQuanYi Micro Hei", "WenQuanYi Zen Hei", "Droid Sans Fallback"];
    const THAI_FREE: &[&str] = &["Noto Sans Thai Looped", "Noto Looped Thai", "Loma", "Garuda", "Norasi"];
    const INDIC_FREE: &[&str] = &[
        "Lohit Devanagari", "Noto Sans Bengali", "Lohit Bengali", "Noto Sans Gurmukhi", "Lohit Gurmukhi", "Noto Sans Gujarati", "Lohit Gujarati",
        "Noto Sans Oriya", "Lohit Odia", "Noto Sans Tamil", "Lohit Tamil", "Noto Sans Telugu", "Lohit Telugu", "Noto Sans Kannada", "Lohit Kannada",
        "Noto Sans Malayalam", "Lohit Malayalam", "Noto Sans Sinhala",
    ];
    match c as u32 {
        0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF => (KOREAN, KOREAN_FREE),
        0x2E80..=0x2FDF | 0x3000..=0x30FF | 0x31C0..=0x31FF | 0x3200..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF => (CJK, CJK_FREE),
        0x0E00..=0x0EFF => (THAI, THAI_FREE),
        0x0900..=0x0DFF => (INDIC, INDIC_FREE),
        _ => (&[], &[]),
    }
}

/// A letter or mark of Chinese, Japanese or Korean.
fn is_east_asian(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

/// Faces with a wide repertoire, tried after the script's own.
const FALLBACK_ANY: &[&str] = &["Segoe UI", "Arial Unicode MS", "Segoe UI Symbol", "Segoe UI Historic", "Nirmala UI", "Ebrima", "Gadugi", "Leelawadee UI", "Yu Gothic", "Microsoft YaHei", "Malgun Gothic", "Segoe UI Emoji", "Noto Sans", "DejaVu Sans", "Lucida Grande"];

/// More faces with a wide repertoire where Windows' fonts aren't installed, tried after
/// `FALLBACK_ANY` there: Noto's symbol faces cover the symbols Segoe UI Symbol has on Windows,
/// the other scripts' Noto faces what Segoe UI, Ebrima and Gadugi have there, and the big
/// CJK faces (Noto Sans CJK, WenQuanYi, Droid Sans Fallback) the rest of Unicode they hold.
/// Bitmap-only faces (Noto Color Emoji) are left out: they have no outlines to draw.
const FREE_FALLBACK_ANY: &[&str] = &[
    "Noto Sans Symbols 2", "Noto Sans Symbols2", "Noto Sans Symbols", "Noto Sans Math", "Symbola",
    "Noto Sans Arabic", "Noto Naskh Arabic", "Noto Sans Hebrew", "Noto Sans Armenian", "Noto Sans Georgian", "Noto Sans Ethiopic", "Noto Sans Lao", "Noto Sans Khmer", "Noto Sans Myanmar",
    "Noto Sans CJK JP", "Noto Sans CJK SC", "WenQuanYi Micro Hei", "Droid Sans Fallback",
];

fn face_has_glyph(face: &FaceData, c: char) -> bool {
    ttf_parser::Face::parse(&face.data, face.index).ok().and_then(|f| glyph_index(&f, c)).is_some()
}

/// A character that needs no glyph of its own (spaces, controls, joiners and selectors): never a
/// reason to change faces.
fn needs_no_glyph(c: char) -> bool {
    c.is_whitespace() || c.is_control() || matches!(c as u32, 0x200B..=0x200F | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF | 0x2060..=0x2064)
}

/// The face each of `chars` shows in: the run's own `face`, or for a character it lacks, the
/// fallback face that has it (see `FontDb::fallback_face`).
fn faces_for_run(db: &mut FontDb, chars: &[char], fid: fontdb::ID, face: &Arc<FaceData>, fmt: &CharFormat) -> Vec<(fontdb::ID, Arc<FaceData>)> {
    let own = ttf_parser::Face::parse(&face.data, face.index).ok();
    let mut like = None;
    chars
        .iter()
        .map(|&c| {
            let covered = needs_no_glyph(c) || own.as_ref().is_none_or(|f| glyph_index(f, c).is_some());
            if !covered {
                let like = *like.get_or_insert_with(|| crate::cjkfonts::east_asian(&fmt.font));
                if let Some(id) = db.fallback_face_like(c, fmt.bold, fmt.italic, like).filter(|id| *id != fid) {
                    if let Some(f) = db.face(id) {
                        return (id, f);
                    }
                }
            }
            (fid, face.clone())
        })
        .collect()
}

fn shape_text(db: &mut FontDb, t: &TextObj, chars: &[char], fallback: (fontdb::ID, Arc<FaceData>)) -> Vec<ShapedChar> {
    let mut shaped: Vec<ShapedChar> = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        let fmt = t.format_at(i).clone();
        let mut j = i + 1;
        if !is_special(chars[i]) {
            while j < chars.len() && t.format_at(j).same_letters(&fmt) && !is_special(chars[j]) && fmt.shown(chars[j]).1 == fmt.shown(chars[i]).1 {
                j += 1;
            }
        }
        let (fid, face) = match db.query(&fmt.font, fmt.bold, fmt.italic).and_then(|id| db.face(id).map(|f| (id, f))) {
            Some(x) => x,
            None => fallback.clone(),
        };
        // characters the font lacks show in a face that has them: the run is shaped in pieces,
        // one per face
        let faces = faces_for_run(db, &chars[i..j], fid, &face, &fmt);
        let mut k0 = 0;
        while k0 < faces.len() {
            let mut k1 = k0 + 1;
            while k1 < faces.len() && faces[k1].0 == faces[k0].0 {
                k1 += 1;
            }
            let (fid, face) = faces[k0].clone();
            shape_piece(&mut shaped, t, chars, i + k0, i + k1, &fmt, fid, face);
            k0 = k1;
        }
        i = j;
    }
    shaped
}

/// Shape `chars[i..j]` (one format but for their places, one size, one face) onto `shaped`.
#[allow(clippy::too_many_arguments)]
fn shape_piece(shaped: &mut Vec<ShapedChar>, t: &TextObj, chars: &[char], i: usize, j: usize, fmt: &CharFormat, fid: fontdb::ID, face: Arc<FaceData>) {
    let size = fmt.size * chars.get(i).map_or(1.0, |c| fmt.shown(*c).1);
    let run: String = chars[i..j].iter().map(|c| if *c == NB_HYPHEN { '-' } else { fmt.shown(*c).0 }).collect();
    let apart: Vec<usize> = (i + 1..j).filter(|&c| !t.format_at(c).same_place(t.format_at(c - 1))).map(|c| c - i).collect();
    let per_char = shape_run(&face, &run, size / face.units_per_em, j - i, &fmt.variations, &apart);
    for (k, ci) in (i..j).enumerate() {
        let c = chars[ci];
        let space_w = fmt.size * 0.25;
        let mut adv: f64 = per_char[k].iter().map(|g| g.1).sum();
        let mut glyphs = per_char[k].clone();
        match c {
            ' ' | NBSP => adv *= t.word_spacing / 100.0,
            '\n' | '\t' | COLUMN_BREAK | SOFT_HYPHEN => {
                adv = 0.0;
                glyphs.clear();
            }
            EM_SPACE => {
                adv = fmt.size;
                glyphs.clear();
            }
            EN_SPACE => {
                adv = fmt.size / 2.0;
                glyphs.clear();
            }
            QUARTER_EM_SPACE => {
                adv = fmt.size / 4.0;
                glyphs.clear();
            }
            _ => {}
        }
        if !matches!(c, '\n' | '\t' | COLUMN_BREAK | SOFT_HYPHEN) {
            adv += fmt.tracking / 100.0 * space_w;
        }
        shaped.push(ShapedChar { ch: c, glyphs, size, advance: adv, face_id: fid, face: face.clone(), fmt: t.format_at(ci).clone() });
    }
}

/// A string shaped in one format (bullets, numbers, hyphens, leaders).
struct ShapedStr {
    glyphs: Vec<(u16, f64, f64, f64)>,
    width: f64,
    face_id: fontdb::ID,
    face: Arc<FaceData>,
    size: f64,
}

fn shape_str(db: &mut FontDb, font: &str, bold: bool, italic: bool, size: f64, s: &str) -> Option<ShapedStr> {
    let fid = db.query(font, bold, italic)?;
    let face = db.face(fid)?;
    let n = s.chars().count();
    let glyphs: Vec<(u16, f64, f64, f64)> = shape_run(&face, s, size / face.units_per_em, n, &[], &[]).into_iter().flatten().collect();
    let width = glyphs.iter().map(|g| g.1).sum();
    Some(ShapedStr { glyphs, width, face_id: fid, face, size })
}

impl FontDb {
    /// Glyphs of a shaped string placed with their pen at (x, y), scaled by `k`.
    fn emit(&mut self, out: &mut Vec<LaidGlyph>, s: &ShapedStr, x: f64, y: f64, k: f64, char_index: usize, color: Option<Color>, line: usize) {
        let scale = s.size / s.face.units_per_em * k;
        let mut gx = x;
        for &(gid, adv, xo, yo) in &s.glyphs {
            let path = self.glyph(s.face_id, &s.face, gid, &[]);
            if !path.elements().is_empty() {
                out.push(LaidGlyph {
                    char_index,
                    origin: Point::new(gx, y),
                    advance: adv * k,
                    size: s.size * k,
                    path,
                    transform: Affine::translate((gx + xo * k, y - yo * k)) * Affine::scale(scale),
                    color,
                    line,
                });
            }
            gx += adv * k;
        }
    }
}

static HYPHENATOR: OnceLock<Option<hyphenation::Standard>> = OnceLock::new();

/// The hyphenation dictionary (English, United States).
fn hyphenator() -> Option<&'static hyphenation::Standard> {
    HYPHENATOR
        .get_or_init(|| {
            use hyphenation::Load;
            hyphenation::Standard::from_embedded(hyphenation::Language::EnglishUS).ok()
        })
        .as_ref()
}

/// The places a word can be hyphenated (character counts from its start).
pub fn hyphenation_points(word: &str) -> Vec<usize> {
    use hyphenation::Hyphenator;
    let Some(dict) = hyphenator() else { return vec![] };
    let w = dict.hyphenate(word);
    w.breaks.iter().map(|b| word[..*b].chars().count()).collect()
}

/// The next tab stop after `at` (points from the left of the frame).
pub fn next_tab_stop(t: &TextObj, at: f64) -> TabStop {
    let mut last = 0.0f64;
    if let Some(tabs) = &t.tabs {
        let mut v: Vec<TabStop> = tabs.clone();
        v.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        for s in &v {
            if s.pos > at + 0.01 {
                return *s;
            }
            last = last.max(s.pos);
        }
    }
    let base = at.max(last);
    TabStop { pos: ((base + 0.01) / DEFAULT_TAB).floor() * DEFAULT_TAB + DEFAULT_TAB, align: TabAlign::Left, leader: false }
}

/// The tab stops shown by Text ▸ Tabs: the ones set, or one every half inch up to `width`.
pub fn tab_list(t: &TextObj, width: f64) -> Vec<TabStop> {
    match &t.tabs {
        Some(v) => {
            let mut v = v.clone();
            v.sort_by(|a, b| a.pos.total_cmp(&b.pos));
            v
        }
        None => {
            let n = ((width / DEFAULT_TAB).floor() as usize).max(1);
            (1..=n).map(|i| TabStop { pos: i as f64 * DEFAULT_TAB, align: TabAlign::Left, leader: false }).collect()
        }
    }
}

/// Width of a tab at `at` (from the frame left), and whether it has a leader.
fn tab_advance(t: &TextObj, chars: &[char], adv: &[f64], k: usize, at: f64) -> (f64, bool) {
    let stop = next_tab_stop(t, at);
    let mut seg = 0.0;
    let mut dec: Option<f64> = None;
    let mut j = k + 1;
    while j < chars.len() && chars[j] != '\t' && !is_para_end(chars[j]) {
        if dec.is_none() && (chars[j] == '.' || chars[j] == ',') {
            dec = Some(seg);
        }
        seg += adv[j];
        j += 1;
    }
    let w = match stop.align {
        TabAlign::Left => stop.pos - at,
        TabAlign::Right => stop.pos - at - seg,
        TabAlign::Center => stop.pos - at - seg / 2.0,
        TabAlign::Decimal => stop.pos - at - dec.unwrap_or(seg),
    };
    (w.max(0.0), stop.leader)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum BreakKind {
    ParaEnd,
    ColBreak,
    Wrap,
    Hyphen,
}

struct LineBreak {
    /// Characters [start, end) are on the line.
    end: usize,
    /// First character of the next line.
    next: usize,
    kind: BreakKind,
}

fn is_break_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | EM_SPACE | EN_SPACE | QUARTER_EM_SPACE)
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == SOFT_HYPHEN || c == '\'' || c == '’'
}

/// Hyphenate the word starting at `ws` (at `wx` on the line) so that its first part fits in `avail`.
fn auto_hyphen(chars: &[char], shaped: &[ShapedChar], adv: &[f64], t: &TextObj, ws: usize, wx: f64, avail: f64) -> Option<usize> {
    let h = &t.hyphenation;
    if wx > avail - h.hot_zone {
        return None;
    }
    let mut we = ws;
    while we < chars.len() && chars[we].is_alphabetic() {
        we += 1;
    }
    let len = we - ws;
    if len < h.min_word.max(2) as usize {
        return None;
    }
    let all_upper = chars[ws..we].iter().all(|c| !c.is_lowercase());
    if all_upper && !h.break_all_caps {
        return None;
    }
    if chars[ws].is_uppercase() && !all_upper && !h.break_caps {
        return None;
    }
    let word: String = chars[ws..we].iter().collect();
    let hyphen_w = shaped[ws].fmt.size * 0.33;
    let mut best = None;
    for p in hyphenation_points(&word) {
        if p < h.min_before as usize || len - p < h.min_after as usize {
            continue;
        }
        let w: f64 = adv[ws..ws + p].iter().sum();
        if wx + w + hyphen_w <= avail {
            best = Some(ws + p);
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn break_line(chars: &[char], shaped: &[ShapedChar], adv: &mut [f64], leader_at: &mut [bool], t: &TextObj, start: usize, avail: f64, left: f64, limit: bool) -> LineBreak {
    let n = chars.len();
    let mut x = 0.0;
    let mut k = start;
    let mut last: Option<(usize, bool)> = None;
    loop {
        if k >= n {
            return LineBreak { end: n, next: n + 1, kind: BreakKind::ParaEnd };
        }
        let c = chars[k];
        if c == '\n' {
            return LineBreak { end: k, next: k + 1, kind: BreakKind::ParaEnd };
        }
        if c == COLUMN_BREAK {
            return LineBreak { end: k, next: k + 1, kind: BreakKind::ColBreak };
        }
        if c == '\t' {
            let (w, lead) = tab_advance(t, chars, adv, k, left + x);
            adv[k] = w;
            leader_at[k] = lead;
        }
        let w = adv[k];
        if limit && x + w > avail && k > start && !is_break_space(c) && c != SOFT_HYPHEN {
            let mut ws = k;
            while ws > start && is_word_char(chars[ws - 1]) {
                ws -= 1;
            }
            // a soft hyphen inside this word
            if let Some((b, true)) = last {
                if b > ws {
                    return LineBreak { end: b, next: b, kind: BreakKind::Hyphen };
                }
            }
            if t.hyphenate && is_word_char(c) {
                let wx = x - adv[ws..k].iter().sum::<f64>();
                if let Some(b) = auto_hyphen(chars, shaped, adv, t, ws, wx, avail) {
                    if b > start {
                        return LineBreak { end: b, next: b, kind: BreakKind::Hyphen };
                    }
                }
            }
            return match last {
                Some((b, hy)) if b > start => LineBreak { end: b, next: b, kind: if hy { BreakKind::Hyphen } else { BreakKind::Wrap } },
                _ => LineBreak { end: k, next: k, kind: BreakKind::Wrap },
            };
        }
        match c {
            ' ' | '\t' | EM_SPACE | EN_SPACE | QUARTER_EM_SPACE | '-' | EN_DASH | EM_DASH => last = Some((k + 1, false)),
            SOFT_HYPHEN if !limit || x + shaped[k].fmt.size * 0.33 <= avail => last = Some((k + 1, true)),
            _ => {}
        }
        x += w;
        k += 1;
    }
}

/// The columns of a frame: (left, width).
pub fn column_boxes(t: &TextObj, frame_w: f64) -> Vec<(f64, f64)> {
    if !t.column_widths.is_empty() && matches!(t.kind, TextKind::Paragraph { .. }) {
        let mut x = 0.0;
        t.column_widths
            .iter()
            .map(|&(w, g)| {
                let b = (x, w.max(1.0));
                x += w + g;
                b
            })
            .collect()
    } else {
        let cols = t.columns.max(1) as usize;
        let w = ((frame_w - t.column_gap * (cols as f64 - 1.0)) / cols as f64).max(1.0);
        (0..cols).map(|i| (i as f64 * (w + t.column_gap), w)).collect()
    }
}

fn flatten_poly(bp: &BezPath) -> Vec<Vec<Point>> {
    let mut polys: Vec<Vec<Point>> = vec![];
    kurbo::flatten(bp.elements().iter().copied(), 0.25, |el| match el {
        kurbo::PathEl::MoveTo(p) => polys.push(vec![p]),
        kurbo::PathEl::LineTo(p) => {
            if let Some(v) = polys.last_mut() {
                v.push(p);
            }
        }
        kurbo::PathEl::ClosePath => {
            if let Some(v) = polys.last_mut() {
                if let Some(f) = v.first().copied() {
                    v.push(f);
                }
            }
        }
        _ => {}
    });
    polys
}

/// Inside intervals of the polygons on a horizontal line (even-odd).
fn scan(polys: &[Vec<Point>], y: f64) -> Vec<(f64, f64)> {
    let mut xs = vec![];
    for poly in polys {
        let n = poly.len();
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            if (a.y <= y && b.y > y) || (b.y <= y && a.y > y) {
                xs.push(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
            }
        }
    }
    xs.sort_by(|a, b| a.total_cmp(b));
    xs.chunks(2).filter(|c| c.len() == 2).map(|c| (c[0], c[1])).collect()
}

/// The part of [x0, x1] left for a line over the band [y0, y1] by the objects text wraps around
/// (`None` = no room of at least `min` here).
fn wrap_span(obstacles: &[(u8, Vec<Point>)], (x0, x1): (f64, f64), y0: f64, y1: f64, min: f64) -> Option<(f64, f64)> {
    let mut free = vec![(x0, x1)];
    for (style, poly) in obstacles {
        let (bx0, bx1, by0, by1) = poly.iter().fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |a, p| (a.0.min(p.x), a.1.max(p.x), a.2.min(p.y), a.3.max(p.y)));
        if by1 <= y0 || by0 >= y1 {
            continue;
        }
        // what the object covers across the band
        let (l, r) = if *style <= 2 {
            let mut l = f64::MAX;
            let mut r = f64::MIN;
            for k in 0..=4 {
                let y = y0 + (y1 - y0) * k as f64 / 4.0;
                for (a, b) in scan(std::slice::from_ref(poly), y) {
                    l = l.min(a);
                    r = r.max(b);
                }
            }
            if l > r {
                continue;
            }
            (l, r)
        } else {
            (bx0, bx1)
        };
        let (l, r) = match style % 3 {
            // left: text only on the left of the object
            0 if *style < 6 => (l, f64::MAX),
            // right: text only on its right
            1 if *style < 6 => (f64::MIN, r),
            _ => (l, r),
        };
        let (l, r) = if *style == 6 { (f64::MIN, f64::MAX) } else { (l, r) };
        let mut next = vec![];
        for (a, b) in free {
            if r <= a || l >= b {
                next.push((a, b));
                continue;
            }
            if l > a {
                next.push((a, l));
            }
            if r < b {
                next.push((r, b));
            }
        }
        free = next;
    }
    free.into_iter().filter(|s| s.1 - s.0 >= min).max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
}

/// The widest stretch inside the shape over the band [y0, y1].
fn shape_span(polys: &[Vec<Point>], y0: f64, y1: f64) -> Option<(f64, f64)> {
    let mut cur = scan(polys, y0);
    for y in [(y0 + y1) / 2.0, y1] {
        let other = scan(polys, y);
        let mut next = vec![];
        for a in &cur {
            for b in &other {
                let (l, r) = (a.0.max(b.0), a.1.min(b.1));
                if r > l {
                    next.push((l, r));
                }
            }
        }
        cur = next;
    }
    cur.into_iter().filter(|s| s.1 - s.0 > 1.0).max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
}

/// Line metrics (ascent, descent, size) of the characters [s, e), or of the format around an empty line.
fn line_metrics(shaped: &[ShapedChar], s: usize, e: usize, base: &FaceData, base_fmt: &CharFormat) -> (f64, f64, f64) {
    let (mut asc, mut desc, mut size) = (0.0f64, 0.0f64, 0.0f64);
    for sc in &shaped[s..e.min(shaped.len())] {
        if matches!(sc.ch, '\n' | COLUMN_BREAK) {
            continue;
        }
        let k = sc.fmt.size / sc.face.units_per_em;
        asc = asc.max(sc.face.ascender * k);
        desc = desc.max(-sc.face.descender * k);
        size = size.max(sc.fmt.size);
    }
    if size == 0.0 {
        // empty line: the format of the paragraph mark, or of the character before
        let (face, size) = if s < shaped.len() {
            (shaped[s].face.as_ref(), shaped[s].fmt.size)
        } else if s > 0 && s - 1 < shaped.len() {
            (shaped[s - 1].face.as_ref(), shaped[s - 1].fmt.size)
        } else {
            (base, base_fmt.size)
        };
        let k = size / face.units_per_em;
        return (face.ascender * k, -face.descender * k, size);
    }
    (asc, desc, size)
}

/// A paragraph's bullet or number.
struct Marker {
    shaped: ShapedStr,
    x: f64,
    text_x: f64,
    shift: f64,
    color: Option<Color>,
}

/// A paragraph's drop cap.
struct Drop {
    ci: usize,
    k: f64,
    width: f64,
}

pub fn layout_with(db: &mut FontDb, t: &TextObj) -> TextLayout {
    let chars: Vec<char> = t.content.chars().collect();
    let n = chars.len();
    let mut out = TextLayout { fit_end: n, ..Default::default() };
    let Some(base) = db.query(&t.format.font, t.format.bold, t.format.italic).and_then(|id| db.face(id).map(|f| (id, f))) else {
        out.carets = vec![(0.0, 0.0, 0); n + 1];
        out.shown = vec![(Point::ZERO, 0.0); n + 1];
        out.bounds = Rect::new(0.0, -t.format.size * 0.8, 1.0, t.format.size * 0.2);
        return out;
    };
    let base_face = base.1.clone();
    let shaped = shape_text(db, t, &chars, base.clone());
    let mut adv: Vec<f64> = shaped.iter().map(|s| s.advance).collect();
    let mut leader_at = vec![false; n];

    let paragraph = matches!(t.kind, TextKind::Paragraph { .. });
    let (frame_w, frame_h) = match t.kind {
        TextKind::Paragraph { width, height } => (width, height),
        TextKind::Artistic => (0.0, 0.0),
    };
    let bk = t.format.size / base_face.units_per_em;
    let (base_asc, base_desc) = (base_face.ascender * bk, -base_face.descender * bk);
    let base_line_h = ((base_asc + base_desc) * t.line_spacing / 100.0).max(1.0);
    let columns = column_boxes(t, frame_w);
    let poly = t.frame_shape.as_ref().filter(|_| paragraph).map(|p| flatten_poly(&p.to_bez()));
    let drop_cap = t.drop_cap.filter(|d| paragraph && d.lines >= 1);

    let mut carets: Vec<(f64, f64, usize)> = vec![(0.0, 0.0, 0); n + 1];
    let mut shown: Vec<(Point, f64)> = vec![(Point::ZERO, 0.0); n + 1];
    let mut have = vec![false; n + 1];
    let mut k = 0usize;
    let mut li = 0usize;
    let mut col = 0usize;
    let mut y = 0.0f64;
    let mut first_in_col = true;
    let mut para_line = 0usize;
    let mut para_no = t.flow.para_index;
    let mut mid_para = t.flow.mid_para;
    let mut pending_space = 0.0f64;
    let mut hidden = false;
    let mut marker: Option<Marker> = None;
    let mut drop: Option<Drop> = None;

    while k <= n {
        // --- a new paragraph: its bullet or number and its drop cap
        if para_line == 0 {
            marker = None;
            drop = None;
            let fmt = if k < n { shaped[k].fmt.clone() } else if k > 0 { shaped[k - 1].fmt.clone() } else { t.format.clone() };
            if let Some(l) = t.list.as_ref().filter(|_| !mid_para) {
                let label = if l.numbers { format!("{}{}{}", l.prefix, number_label(l.style, para_no + 1, l.level), l.suffix) } else { l.glyph.to_string() };
                let (font, size, bold, italic) = if l.use_para_font { (fmt.font.clone(), fmt.size, fmt.bold, fmt.italic) } else { (l.font.clone(), l.size, false, false) };
                if let Some(ss) = shape_str(db, &font, bold, italic, size, &label) {
                    let x = t.left_indent + l.frame_to_list + (l.level.max(1) - 1) as f64 * 18.0;
                    let text_x = x + l.glyph_to_text.max(ss.width + size * 0.25);
                    marker = Some(Marker { shaped: ss, x, text_x, shift: l.baseline_shift, color: fmt.color });
                }
            }
            if let Some(dc) = drop_cap.filter(|_| !mid_para && k < n && !is_para_end(chars[k])) {
                let sc = &shaped[k];
                let cap = sc.face.cap_height / sc.face.units_per_em;
                let target = (dc.lines - 1) as f64 * base_line_h + sc.fmt.size * cap;
                let kk = (target / cap / sc.size).max(1.0);
                let width = sc.advance * kk;
                adv[k] = 0.0;
                drop = Some(Drop { ci: k, k: kk, width });
            }
        }

        // --- where the line goes
        let (col_x, col_w) = columns[col.min(columns.len() - 1)];
        let est_y = if first_in_col { if paragraph { base_asc } else { 0.0 } } else { y + base_line_h + pending_space };
        let (mut span_x, mut span_w, mut push_down) = (col_x, col_w, 0.0);
        if let Some(polys) = &poly {
            let mut yy = est_y;
            let mut found = None;
            while yy <= frame_h + base_line_h {
                if let Some(s) = shape_span(polys, yy - base_asc, yy + base_desc) {
                    found = Some(s);
                    break;
                }
                yy += base_line_h;
            }
            match found {
                Some((a, b)) => {
                    span_x = a;
                    span_w = b - a;
                    push_down = yy - est_y;
                }
                None => {
                    span_x = 0.0;
                    span_w = frame_w;
                    push_down = frame_h + base_line_h - est_y;
                }
            }
        }
        if paragraph && !t.wrap_obstacles.is_empty() {
            // Wrap Paragraph Text: move the line beside or below the objects it flows around
            let mut yy = est_y + push_down;
            loop {
                match wrap_span(&t.wrap_obstacles, (span_x, span_x + span_w), yy - base_asc, yy + base_desc, t.format.size * 2.0) {
                    Some((a, b)) => {
                        span_x = a;
                        span_w = b - a;
                        push_down = yy - est_y;
                        break;
                    }
                    None if yy > frame_h + base_line_h => {
                        push_down = yy - est_y;
                        break;
                    }
                    None => yy += base_line_h * 0.5,
                }
            }
        }
        let (p_align, p_first, p_left, p_right) = t.para_layout(para_no);
        let dc_indent = match (&drop, drop_cap) {
            (Some(d), Some(dc)) if para_line < dc.lines as usize || dc.hanging => d.width + dc.space,
            _ => 0.0,
        };
        let left = match &marker {
            Some(m) if para_line == 0 || t.list.as_ref().is_some_and(|l| l.align_lines) => m.text_x,
            Some(m) => m.x,
            None => p_left + if para_line == 0 && !mid_para { p_first } else { 0.0 },
        } + dc_indent;
        let avail = if paragraph { (span_w - left - p_right).max(1.0) } else { f64::INFINITY };

        let br = break_line(&chars, &shaped, &mut adv, &mut leader_at, t, k, avail, left, paragraph);
        let (asc, desc, size) = line_metrics(&shaped, k, br.end, &base_face, &t.format);
        let line_h = (asc + desc) * t.line_spacing / 100.0;
        let mut by = if first_in_col { if paragraph { asc } else { 0.0 } } else { y + line_h + pending_space } + push_down;
        if paragraph && t.align_grid {
            if let Some((sp, off)) = t.grid.filter(|g| g.0 > 0.1) {
                by = off + ((by - off) / sp - 1e-6).ceil() * sp;
            }
        }
        if paragraph && !hidden && by + desc > frame_h + 0.5 {
            if col + 1 < columns.len() && poly.is_none() && !first_in_col {
                col += 1;
                first_in_col = true;
                pending_space = 0.0;
                continue;
            }
            hidden = true;
        }
        if hidden {
            out.overflow = true;
            out.fit_end = out.fit_end.min(k);
        }

        // --- horizontal placement
        let e = br.end;
        let mut e_trim = e;
        while e_trim > k && matches!(chars[e_trim - 1], ' ' | EM_SPACE | EN_SPACE | QUARTER_EM_SPACE) {
            e_trim -= 1;
        }
        let hyphen = if br.kind == BreakKind::Hyphen && e > 0 {
            let f = &shaped[e - 1].fmt;
            shape_str(db, &f.font, f.bold, f.italic, f.size, "-").map(|s| (s, f.color))
        } else {
            None
        };
        let hyph_w = hyphen.as_ref().map(|h| h.0.width).unwrap_or(0.0);
        let content_w: f64 = adv[k..e_trim].iter().sum::<f64>() + hyph_w;
        let (mut x, mut extra_per_space) = (0.0, 0.0);
        if paragraph {
            match p_align {
                TextAlign::Left => {}
                TextAlign::Center => x = (avail - content_w) / 2.0,
                TextAlign::Right => x = avail - content_w,
                TextAlign::Justify | TextAlign::ForceJustify => {
                    let spaces = chars[k..e_trim].iter().filter(|c| **c == ' ').count();
                    let ends_para = matches!(br.kind, BreakKind::ParaEnd | BreakKind::ColBreak);
                    if spaces > 0 && (!ends_para || p_align == TextAlign::ForceJustify) && !chars[k..e_trim].contains(&'\t') {
                        extra_per_space = ((avail - content_w) / spaces as f64).max(0.0);
                    }
                }
            }
            x += span_x + left;
        } else {
            x = match p_align {
                TextAlign::Center => -content_w / 2.0,
                TextAlign::Right => -content_w,
                _ => 0.0,
            } + left;
        }
        let line_x0 = x;
        // bullet or number
        if para_line == 0 && !hidden {
            if let Some(m) = &marker {
                let mx = if paragraph { span_x + m.x } else { m.x };
                db.emit(&mut out.glyphs, &m.shaped, mx, by - m.shift, 1.0, k.min(n.saturating_sub(1)), m.color, li);
            }
        }
        for ci in k..e {
            carets[ci] = (x, by, li);
            have[ci] = true;
            let sc = &shaped[ci];
            let turn = -sc.fmt.char_angle.to_radians();
            if let Some(d) = drop.as_ref().filter(|d| d.ci == ci && para_line == 0) {
                // the drop cap, in the space before the first lines
                let dx = span_x + left - dc_indent;
                carets[ci] = (dx, by, li);
                let base_y = by + (drop_cap.map(|d| d.lines).unwrap_or(1) - 1) as f64 * line_h;
                let pen = Point::new(dx, base_y);
                let own = sc.fmt.own_place(pen);
                shown[ci] = (own * pen, turn);
                if !hidden {
                    let ss = ShapedStr { glyphs: sc.glyphs.clone(), width: d.width, face_id: sc.face_id, face: sc.face.clone(), size: sc.size };
                    let first = out.glyphs.len();
                    db.emit(&mut out.glyphs, &ss, dx, base_y, d.k, ci, sc.fmt.color, li);
                    for g in &mut out.glyphs[first..] {
                        g.transform = own * g.transform;
                    }
                }
                continue;
            }
            let a = adv[ci] + if sc.ch == ' ' { extra_per_space } else { 0.0 };
            let own = sc.fmt.own_place(Point::new(x, by));
            shown[ci] = (own * Point::new(x, by), turn);
            if !hidden {
                let mut gx = x;
                for &(gid, gadv, xo, yo) in &sc.glyphs {
                    let gpath = db.glyph(sc.face_id, &sc.face, gid, &sc.fmt.variations);
                    let sc_scale = sc.size / sc.face.units_per_em;
                    let mut tr = own * Affine::translate((gx + xo, by - yo)) * Affine::scale(sc_scale);
                    if sc.fmt.italic && !is_italic_face(db, sc.face_id) {
                        tr = own * Affine::translate((gx + xo, by - yo)) * Affine::new([1.0, 0.0, -0.2, 1.0, 0.0, 0.0]) * Affine::scale(sc_scale);
                    }
                    if !gpath.elements().is_empty() {
                        out.glyphs.push(LaidGlyph { char_index: ci, origin: Point::new(gx + sc.fmt.char_shift, by), advance: gadv, size: sc.size, path: gpath, transform: tr, color: sc.fmt.color, line: li });
                    }
                    gx += gadv;
                }
                // tab leader
                if sc.ch == '\t' && leader_at[ci] && a > 0.0 {
                    if let Some(ls) = shape_str(db, &sc.fmt.font, sc.fmt.bold, sc.fmt.italic, sc.fmt.size, &t.leader.ch.to_string()) {
                        let step = ls.width.max(0.5) * (1.0 + t.leader.spacing as f64);
                        let mut lx = ((x + ls.width * 0.5) / step).ceil() * step;
                        while lx + ls.width <= x + a - ls.width * 0.5 {
                            db.emit(&mut out.glyphs, &ls, lx, by, 1.0, ci, sc.fmt.color, li);
                            lx += step;
                        }
                    }
                }
                // decorations
                if (sc.fmt.underline || sc.fmt.strike || sc.fmt.overline) && !matches!(sc.ch, SOFT_HYPHEN) {
                    let scale = sc.fmt.size / sc.face.units_per_em;
                    let th = (sc.face.underline_thick * scale).max(0.5);
                    if sc.fmt.underline {
                        let uy = by - sc.face.underline_pos * scale;
                        out.decorations.push((Rect::new(x, uy, x + a, uy + th), sc.fmt.color));
                    }
                    if sc.fmt.strike {
                        let sy = by - sc.fmt.size * 0.28;
                        out.decorations.push((Rect::new(x, sy, x + a, sy + th), sc.fmt.color));
                    }
                    if sc.fmt.overline {
                        // as far above the capitals as an underline is below the baseline
                        let oy = by - sc.face.cap_height * scale + sc.face.underline_pos * scale - th;
                        out.decorations.push((Rect::new(x, oy, x + a, oy + th), sc.fmt.color));
                    }
                }
            }
            x += a;
        }
        if let Some((h, color)) = &hyphen {
            if !hidden {
                db.emit(&mut out.glyphs, h, x, by, 1.0, e.saturating_sub(1), *color, li);
            }
            x += h.width;
        }
        // caret at line end
        let end_ci = e.min(n);
        if !have[end_ci] || matches!(br.kind, BreakKind::ParaEnd | BreakKind::ColBreak) {
            carets[end_ci] = (x, by, li);
            // past the last character, wherever that one is
            shown[end_ci] = match end_ci.checked_sub(1).filter(|&c| c >= k && have[c]) {
                Some(c) => {
                    let (p, turn) = shown[c];
                    (p + kurbo::Vec2::from_angle(turn) * (x - carets[c].0), turn)
                }
                None => (Point::new(x, by), 0.0),
            };
            have[end_ci] = true;
        }
        out.lines.push(LaidLine { baseline: by, ascent: asc, descent: desc, x0: line_x0, x1: x, first_char: k.min(n), end_char: end_ci, hidden, column: col });

        first_in_col = false;
        y = by;
        pending_space = 0.0;
        li += 1;
        match br.kind {
            BreakKind::ParaEnd | BreakKind::ColBreak => {
                pending_space = size * t.para_spacing / 100.0;
                para_line = 0;
                para_no += 1;
                mid_para = false;
            }
            BreakKind::Wrap | BreakKind::Hyphen => para_line += 1,
        }
        if br.kind == BreakKind::ColBreak && paragraph && !hidden {
            if col + 1 < columns.len() && poly.is_none() {
                col += 1;
                first_in_col = true;
                pending_space = 0.0;
            } else {
                hidden = true;
                if br.next <= n {
                    out.overflow = true;
                    out.fit_end = out.fit_end.min(br.next);
                }
            }
        }
        k = br.next;
    }
    // fill missing carets (e.g. newline chars)
    for i in 1..carets.len() {
        if !have[i] {
            carets[i] = carets[i - 1];
            shown[i] = shown[i - 1];
        }
    }

    // text on path: remap glyphs along the path
    if let Some(top) = &t.on_path {
        let bp = top.path.to_bez();
        let total = crate::path::bez_length(&bp);
        if total > 0.0 {
            // the point `u` along the way the text runs, moved `distance` off the path, and the
            // direction there
            let at = |u: f64| -> Option<(Point, f64)> {
                let s = if top.flip { total - u } else { u };
                let (p, d) = crate::path::point_at_length(&bp, s)?;
                let mut ang = d.y.atan2(d.x);
                if top.flip {
                    ang += std::f64::consts::PI;
                }
                let normal = kurbo::Vec2::new(-ang.sin(), ang.cos());
                Some((p - normal * top.distance, ang))
            };
            // off the path, letters are spaced along the curve at that distance: (length along
            // that curve, u) at small steps
            let steps: Vec<(f64, f64)> = if top.distance.abs() > 1e-6 {
                let n = (total / 0.25).clamp(64.0, 4000.0) as usize;
                let mut acc = 0.0;
                let mut prev: Option<Point> = None;
                (0..=n)
                    .filter_map(|i| {
                        let u = total * i as f64 / n as f64;
                        let (q, _) = at(u)?;
                        acc += prev.map_or(0.0, |p| p.distance(q));
                        prev = Some(q);
                        Some((acc, u))
                    })
                    .collect()
            } else {
                vec![]
            };
            let to_u = |m: f64| -> Option<f64> {
                if steps.is_empty() {
                    return Some(m);
                }
                let i = steps.partition_point(|s| s.0 < m);
                let (b, a) = (steps.get(i)?, steps.get(i.checked_sub(1)?)?);
                let f = if b.0 > a.0 { (m - a.0) / (b.0 - a.0) } else { 0.0 };
                Some(a.1 + (b.1 - a.1) * f)
            };
            // what is drawn `w` wide at `pen` moves to the path, its middle on it; past the ends of
            // the path nothing is drawn (`None`)
            let place = |pen: Point, w: f64| -> Option<(Affine, f64)> {
                let u = to_u(pen.x + w / 2.0 + top.offset).filter(|u| (0.0..=total).contains(u))?;
                let (q, ang) = at(u)?;
                Some((Affine::translate(q.to_vec2()) * Affine::rotate(ang) * Affine::translate((-pen.x - w / 2.0, -pen.y)), ang))
            };
            // the characters' starts, with the same middles as their glyphs; those past an end of the
            // path go straight on from there
            let pen_at = |i: usize| Point::new(carets[i].0 + shaped.get(i).map_or(0.0, |s| s.fmt.char_shift), carets[i].1);
            let mut width: Vec<Option<f64>> = vec![None; n + 1];
            for g in &out.glyphs {
                if (g.origin.x - pen_at(g.char_index).x).abs() < 1e-6 {
                    width[g.char_index].get_or_insert(g.advance);
                }
            }
            let len = steps.last().map_or(total, |s| s.0);
            for i in 0..=n {
                let pen = pen_at(i);
                let w = width[i].or_else(|| carets.get(i + 1).filter(|c| c.2 == carets[i].2).map(|c| c.0 - carets[i].0)).unwrap_or(0.0);
                let end = Point::new((pen.x + top.offset).clamp(1e-6, len.max(2e-6) - 1e-6) - top.offset, pen.y);
                if let Some((p, ang)) = place(pen, w).or_else(|| place(end, 0.0)) {
                    shown[i] = (p * shown[i].0, shown[i].1 + ang);
                }
            }
            let mut remapped = vec![];
            for g in out.glyphs.drain(..) {
                if let Some((p, _)) = place(g.origin, g.advance) {
                    let mut g2 = g.clone();
                    g2.transform = p * g.transform;
                    remapped.push(g2);
                }
            }
            out.glyphs = remapped;
            out.decorations.clear();
            out.on_path = true;
        }
    }
    out.carets = carets;
    out.shown = shown;

    // bounds
    let mut b: Option<Rect> = None;
    for g in &out.glyphs {
        let r = (g.transform * (*g.path).clone()).bounding_box();
        b = Some(b.map_or(r, |x| x.union(r)));
    }
    for (r, _) in &out.decorations {
        b = Some(b.map_or(*r, |x| x.union(*r)));
    }
    out.bounds = match t.kind {
        TextKind::Paragraph { .. } => Rect::new(0.0, 0.0, frame_w, frame_h),
        TextKind::Artistic => {
            let line_box = out.lines.iter().fold(None::<Rect>, |acc, l| {
                let r = Rect::new(l.x0, l.baseline - l.ascent, l.x1.max(l.x0 + 1.0), l.baseline + l.descent);
                Some(acc.map_or(r, |a| a.union(r)))
            });
            match (b, line_box) {
                (Some(a), Some(l)) => {
                    if t.on_path.is_some() {
                        a
                    } else {
                        a.union(l)
                    }
                }
                (Some(a), None) => a,
                (None, Some(l)) => l,
                (None, None) => Rect::new(0.0, -t.format.size * 0.8, 1.0, t.format.size * 0.2),
            }
        }
    };
    out
}

fn is_italic_face(db: &FontDb, id: fontdb::ID) -> bool {
    db.db.face(id).map(|f| f.style != fontdb::Style::Normal).unwrap_or(false)
}

/// Glyph coverage for the Glyphs docker: list of (char, gid) available in a font.
/// The glyph of a character in a font: its id and its name (from the font's post table).
pub fn glyph_info(family: &str, c: char) -> Option<(u16, Option<String>)> {
    let mut db = fonts().lock();
    let id = db.query(family, false, false)?;
    let face = db.face(id)?;
    let f = ttf_parser::Face::parse(&face.data, face.index).ok()?;
    let g = glyph_index(&f, c)?;
    Some((g.0, f.glyph_name(g).map(|s| s.to_string())))
}

pub fn font_chars(family: &str, bold: bool, italic: bool, max: usize) -> Vec<char> {
    let mut db = fonts().lock();
    let Some(id) = db.query(family, bold, italic) else { return vec![] };
    let Some(face) = db.face(id) else { return vec![] };
    let Ok(f) = ttf_parser::Face::parse(&face.data, face.index) else { return vec![] };
    let mut out = vec![];
    if let Some(cmap) = f.tables().cmap {
        for sub in cmap.subtables {
            if !sub.is_unicode() {
                continue;
            }
            let mut cps = vec![];
            sub.codepoints(|cp| cps.push(cp));
            cps.sort();
            for cp in cps {
                if let Some(c) = char::from_u32(cp) {
                    if !c.is_control() && !out.contains(&c) {
                        out.push(c);
                        if out.len() >= max {
                            return out;
                        }
                    }
                }
            }
        }
    }
    if out.is_empty() {
        // a symbol font: the characters typed for its pictures
        out = (0x20..=0xFF).filter_map(|b| encoding_rs::WINDOWS_1252.decode_without_bom_handling(&[b]).0.chars().next()).filter(|c| !c.is_control() && glyph_index(&f, *c).is_some()).take(max).collect();
    }
    out
}
