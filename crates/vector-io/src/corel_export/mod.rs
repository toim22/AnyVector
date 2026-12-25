//! CorelDRAW drawings: a `.cdr` file for CorelDRAW, in the format of CorelDRAW X5 (version 15), which X5 and
//! every later version opens.
//!
//! The format is not documented. What is written here was read from drawings that CorelDRAW saved: the
//! container (`container`), the document with its settings and tables (`document`), and the records of pages,
//! layers and objects (`records`) are built again byte for byte from those drawings by the tests.
//!
//! Rectangles, ellipses, curves, groups, layers, PowerClips, bitmaps, uniform and fountain fills, outlines
//! and uniform transparency stay what they are. Everything else becomes what it draws: text and dimensions
//! curves; blends, contours, extrusions, block shadows and tables groups of curves; drop shadows, lenses,
//! bevels, pattern and mesh fills, fountain transparency and brush strokes bitmaps. [`export`] says which of
//! these the drawing had, one line each, in English (keys of the app's translation file).

mod container;
mod document;
mod package;
mod records;
#[cfg(test)]
mod tests;

use crate::cmx_export::{self, dash_multiples, fountain, join, points, Fountain, HAIRLINE, UNITS_PER_POINT};
use crate::cmx_split;
use crate::flat::{FlatOptions, Flattener, Paint, Prim, StrokeStyle};
use crate::{IoError, Result};
use container::Block;
pub(crate) use container::STREAM;
use kurbo::{Affine, BezPath, ParamCurveArclen as _, PathEl, Point, Rect, Shape as _, Vec2};
pub(crate) use package::File;
use records::{Bounds, Boxes, Common, Guid};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;
use vector_core::color::Color;
use vector_core::contour::side_by_side;
use vector_core::document::{Document, Guide, GuideKind, Layer};
use vector_core::geom;
use vector_core::object::{CornerType, EllipseKind, EllipseShape, ImageAdjust, ImageObj, ObjKind, Object, RectShape};
use vector_core::style::{Fill, GradientKind, LineCap, LineJoin, MergeMode, Outline, OutlinePosition, Transparency};

/// What to put in the file.
#[derive(Clone, Debug)]
pub struct CorelOptions {
    /// The pages (0-based); empty: all of them.
    pub pages: Vec<usize>,
    /// Pictures of the pages, for file managers and for CorelDRAW's Open window.
    pub previews: bool,
    /// The resolution (dots per inch) of what becomes a bitmap.
    pub dpi: f64,
}

impl Default for CorelOptions {
    fn default() -> Self {
        CorelOptions { pages: vec![], previews: true, dpi: 300.0 }
    }
}

/// What a CorelDRAW copy changes or leaves out, one line each.
pub const NOTE_TEXT: &str = cmx_export::NOTE_TEXT;
pub const NOTE_EFFECTS: &str = cmx_export::NOTE_EFFECTS;
pub const NOTE_BITMAPS: &str = "These became bitmaps: drop and inner shadows, lenses, bevels, bitmap effects, brush strokes, pattern and mesh fills, some fountain fills and transparencies.";
pub const NOTE_FOUNTAINS: &str = cmx_export::NOTE_FOUNTAINS;
pub const NOTE_MERGE: &str = "Merge modes were left out.";
pub const NOTE_HIDDEN: &str = "Hidden objects were left out.";
pub const NOTE_MASTER: &str = "Master layers became layers of each page.";
pub const NOTE_SPOT: &str = "Spot colors became plain colors.";
pub const NOTE_DATA: &str = "Links, comments, object data, page names, and which single objects are locked or not printed were left out.";

/// Write a CorelDRAW drawing of `doc` to `path`; returns what it changes or leaves out (see the notes above).
pub fn export(doc: &Document, path: &Path, opts: &CorelOptions) -> Result<Vec<String>> {
    let (bytes, notes) = to_bytes(doc, opts)?;
    std::fs::write(path, bytes)?;
    Ok(notes)
}

/// The CorelDRAW drawing of `doc`, and what it changes or leaves out.
pub fn to_bytes(doc: &Document, opts: &CorelOptions) -> Result<(Vec<u8>, Vec<String>)> {
    let (files, notes) = files(doc, opts)?;
    Ok((package::zip_file(&files)?, notes))
}

/// The files in a CorelDRAW drawing of `doc`, and what it changes or leaves out.
pub(crate) fn files(doc: &Document, opts: &CorelOptions) -> Result<(Vec<File>, Vec<String>)> {
    let pages: Vec<usize> = if opts.pages.is_empty() { (0..doc.pages.len()).collect() } else { opts.pages.iter().copied().filter(|p| *p < doc.pages.len()).collect() };
    if pages.is_empty() {
        return Err(IoError::Format("the drawing has no pages".into()));
    }
    let mut b = Builder::new(doc, opts.dpi);
    let size = |p: usize| (doc.pages[p].width, doc.pages[p].height);
    b.one_size = pages.iter().all(|p| size(*p) == size(pages[0]));
    let mut built: Vec<PageItems> = pages.iter().map(|p| b.page(*p)).collect();
    // the guidelines of the master page are on it when they lie in the same place on every page
    let mut guides = vec![];
    for (p, items) in pages.iter().zip(&mut built) {
        b.start(*p);
        items.guides.extend(b.guides(&doc.master_guides));
    }
    if b.one_size {
        let own = doc.pages[pages[0]].guides.len();
        guides = built[0].guides.split_off(own);
        built.iter_mut().zip(&pages).skip(1).for_each(|(items, p)| items.guides.truncate(doc.pages[*p].guides.len()));
    }
    if b.too_far {
        return Err(IoError::Format("the drawing is too large for a CorelDRAW file".into()));
    }
    let master = Master { guides, layers: std::mem::take(&mut b.masters).into_iter().map(|(_, l)| l).collect() };
    b.start(pages[0]);
    let drawn = b.to_file.inverse().transform_rect_bbox(built[0].drawn(&master).rect());
    let previews = if opts.previews { previews(doc, &pages, drawn) } else { vec![] };
    let spot = |c: Color| doc.palette.iter().chain(&doc.color_styles).any(|n| n.spot && Color { a: 255, ..n.color } == c);
    b.notes.spot = b.tables.colors().any(spot);
    b.notes.data |= !doc.comments.is_empty();
    let files = write(doc, built, master, &b.tables, opts.dpi, &previews)?;
    let n = &b.notes;
    let notes = [
        (n.text, NOTE_TEXT),
        (n.effects, NOTE_EFFECTS),
        (n.bitmaps, NOTE_BITMAPS),
        (n.fountains, NOTE_FOUNTAINS),
        (n.merge, NOTE_MERGE),
        (n.spot, NOTE_SPOT),
        (n.master, NOTE_MASTER),
        (n.hidden, NOTE_HIDDEN),
        (n.data, NOTE_DATA),
    ];
    Ok((files, notes.into_iter().filter(|(on, _)| *on).map(|(_, s)| s.to_string()).collect()))
}

// ------------------------------------------------------------------------------------------
// The drawing as CorelDRAW objects
// ------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum CorelFill {
    Uniform(Color),
    /// With where it lies in the box of its object (see [`records::placement`]).
    Fountain(Fountain, Affine),
}

/// An outline: its width in file units, its dashes in multiples of the width.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pen {
    pub color: Color,
    pub width: i32,
    pub cap: LineCap,
    pub join: LineJoin,
    /// Corners sharper than this (millionths of a degree) are cut.
    pub miter: i32,
    pub dash: Vec<u16>,
    pub behind_fill: bool,
    pub scaled: bool,
    /// The nib's stretch (percent) and its angle (millionths of a degree).
    pub nib: (u16, i32),
    /// It prints over what is under it.
    pub overprint: bool,
}

/// A bitmap: a part of straight RGBA pixels, which are row by row from the top.
struct Pixels {
    w: u32,
    h: u32,
    rgba: Arc<Vec<u8>>,
    /// Where the part starts and how far its rows are from each other, in bytes.
    start: usize,
    stride: usize,
    /// Pixels an inch.
    dpi: f64,
}

impl Pixels {
    fn row(&self, y: u32) -> &[u8] {
        &self.rgba[self.start + y as usize * self.stride..][..self.w as usize * 4]
    }
}

/// What the objects refer to, by place in the lists from 1; 0 is no fill, no outline.
#[derive(Default)]
struct Tables {
    /// With whether they print over what is under them.
    fills: Vec<(CorelFill, bool)>,
    outlines: Vec<Pen>,
    bitmaps: Vec<Pixels>,
    /// The places of the uniform fills by color, and of the others and of the outlines by all they say.
    uniform: HashMap<(Color, bool), usize>,
    fountains: HashMap<String, usize>,
    pens: HashMap<String, usize>,
    /// The bitmaps made of the document's images, by image and crop box (pixels).
    images: HashMap<(u64, [u32; 4]), usize>,
    /// What was drawn of the objects of master layers, which come again on other pages.
    drawn: HashMap<(u64, bool), Drawn>,
}

/// A bitmap of the table, its pixels and where on the page it lies.
type Drawn = (usize, u32, u32, Rect);

impl Tables {
    fn index<T: std::fmt::Debug>(list: &mut Vec<T>, places: &mut HashMap<String, usize>, v: T) -> usize {
        *places.entry(format!("{v:?}")).or_insert_with(|| {
            list.push(v);
            list.len()
        })
    }
    fn outline(&mut self, p: Pen) -> usize {
        Tables::index(&mut self.outlines, &mut self.pens, p)
    }
    fn fountain(&mut self, f: Fountain, placed: Affine, overprint: bool) -> usize {
        Tables::index(&mut self.fills, &mut self.fountains, (CorelFill::Fountain(f, placed), overprint))
    }
    fn sizes(&self) -> [usize; 3] {
        [self.fills.len(), self.outlines.len(), self.bitmaps.len()]
    }
    /// Drop what came after the tables had these sizes.
    fn shorten(&mut self, [fills, outlines, bitmaps]: [usize; 3]) {
        self.fills.truncate(fills);
        self.outlines.truncate(outlines);
        self.bitmaps.truncate(bitmaps);
        self.uniform.retain(|_, i| *i <= fills);
        self.fountains.retain(|_, i| *i <= fills);
        self.pens.retain(|_, i| *i <= outlines);
        self.images.retain(|_, i| *i <= bitmaps);
        self.drawn.retain(|_, d| d.0 <= bitmaps);
    }
    fn uniform(&mut self, c: Color, overprint: bool) -> usize {
        *self.uniform.entry((c, overprint)).or_insert_with(|| {
            self.fills.push((CorelFill::Uniform(c), overprint));
            self.fills.len()
        })
    }
    /// The colors of the fills and outlines, each once.
    fn colors(&self) -> impl Iterator<Item = Color> + '_ {
        let mut seen = std::collections::HashSet::new();
        let fills = self.fills.iter().flat_map(|(f, _)| match f {
            CorelFill::Uniform(c) => vec![*c],
            CorelFill::Fountain(f, _) => f.stops.iter().map(|(_, c)| *c).collect(),
        });
        fills.chain(self.outlines.iter().map(|p| p.color)).filter(move |c| seen.insert(*c))
    }
}

#[derive(Debug)]
enum Shape {
    /// In file units, on the page.
    Curve(BezPath),
    /// Its size and its corners (upper right, lower right, lower left, upper left), and the transform
    /// that takes it from its upper left corner at 0, 0 to the page.
    Rectangle { w: f64, h: f64, corners: [f64; 4], shape: u8, m: Affine },
    Ellipse { w: i32, h: i32, arc: Option<(f64, f64, bool)>, m: Affine },
    /// A bitmap of the table; its lower left corner is at 0, 0 before the transform.
    Picture { bitmap: usize, w: i32, h: i32, m: Affine },
    Group(Vec<Item>),
}

/// The contents of a PowerClip, in painting order.
#[derive(Debug, Default)]
struct Contents {
    items: Vec<Item>,
    /// Given when the file is written.
    number: u32,
}

#[derive(Debug)]
struct Item {
    shape: Shape,
    fill: usize,
    outline: usize,
    /// Percent, 0 for none.
    transparency: f64,
    /// What one sees through: 0 all, 1 the fill, 2 the outline.
    applies: u8,
    contents: Option<Contents>,
    name: String,
    boxes: Boxes,
    // given when the file is written
    number: u32,
    data: u32,
    serial: u32,
}

impl Item {
    fn new(shape: Shape, boxes: Boxes) -> Item {
        Item { shape, fill: 0, outline: 0, transparency: 0.0, applies: 0, contents: None, name: String::new(), boxes, number: 0, data: 0, serial: 0 }
    }
    fn group(items: Vec<Item>) -> Option<Item> {
        let boxes = items.iter().map(|i| i.boxes).reduce(Boxes::union)?;
        Some(Item::new(Shape::Group(items), boxes))
    }
    /// See through the item by `opacity` (0..1) more.
    fn fade(&mut self, opacity: f64) {
        let left = (1.0 - self.transparency / 100.0) * opacity.clamp(0.0, 1.0);
        self.transparency = 100.0 * (1.0 - left);
    }
}

struct LayerItems {
    name: String,
    visible: bool,
    printed: bool,
    locked: bool,
    color: Color,
    items: Vec<Item>,
    /// A layer of the master page, by its place there: on the page it only says where it lies.
    master: Option<usize>,
}

impl LayerItems {
    fn new(name: &str) -> LayerItems {
        LayerItems { name: name.into(), visible: true, printed: true, locked: false, color: records::BLACK_INK, items: vec![], master: None }
    }
    fn flags(&self) -> u32 {
        let off = |on: bool, flag: u32| if on { 0 } else { flag };
        off(self.visible, records::HIDDEN) | off(self.printed, records::NOT_PRINTED) | off(!self.locked, records::LOCKED)
    }
}

/// What the master page has: it shows on every page.
struct Master {
    guides: Vec<GuideItem>,
    layers: Vec<LayerItems>,
}

struct GuideItem {
    line: records::Line,
    outline: usize,
    // given when the file is written
    data: u32,
    serial: u32,
}

struct PageItems {
    /// File units.
    width: i32,
    height: i32,
    guides: Vec<GuideItem>,
    /// In painting order.
    layers: Vec<LayerItems>,
}

impl PageItems {
    fn boxes(&self) -> impl Iterator<Item = Boxes> + '_ {
        self.layers.iter().flat_map(|l| &l.items).map(|i| i.boxes)
    }
    /// The box around all the page shows, but for its guidelines.
    fn drawn(&self, master: &Master) -> Bounds {
        let shared = self.layers.iter().filter_map(|l| l.master).flat_map(|k| &master.layers[k].items).map(|i| i.boxes);
        self.boxes().chain(shared).reduce(Boxes::union).unwrap_or(Boxes::EMPTY).drawn
    }
}

/// What the drawing had that the copy changes or leaves out.
#[derive(Clone, Copy, Default)]
struct Notes {
    text: bool,
    effects: bool,
    bitmaps: bool,
    fountains: bool,
    merge: bool,
    spot: bool,
    master: bool,
    hidden: bool,
    data: bool,
}

struct Builder<'a> {
    doc: &'a Document,
    dpi: f64,
    tables: Tables,
    notes: Notes,
    /// The page being built, and its points to file units.
    on: usize,
    to_file: Affine,
    even_odd: cmx_split::EvenOdd,
    /// All pages are of one size: what the master page has lies in the same place on each.
    one_size: bool,
    /// The layers of the master page, by the numbers they have in the document.
    masters: Vec<(u64, LayerItems)>,
    /// The layer being built comes again on other pages.
    again: bool,
    /// Something lies further from the middle of its page than the file's numbers go.
    too_far: bool,
    /// How many pixels were drawn.
    pixels: u64,
    /// Whether the fill and the outline of the object being built print over what is under them.
    over: (bool, bool),
    /// The symbols being taken apart, against one that has itself in it.
    symbols: Vec<u64>,
}

/// See through each shape of a group by `opacity` more, as if through the group. False when that is not the
/// same: where shapes lie over each other, and with a PowerClip, whose contents its holder doesn't fade.
fn fade(items: &mut [Item], opacity: f64) -> bool {
    fn shapes<'a>(items: &'a mut [Item], out: &mut Vec<&'a mut Item>) {
        for i in items {
            if matches!(i.shape, Shape::Group(_)) {
                let Shape::Group(kids) = &mut i.shape else { continue };
                shapes(kids, out);
            } else {
                out.push(i);
            }
        }
    }
    let mut v = vec![];
    shapes(items, &mut v);
    v.sort_by_key(|i| i.boxes.drawn.0[0]);
    let over = |k: usize| {
        let [_, top, right, bottom] = v[k].boxes.drawn.0;
        v[k + 1..].iter().map(|i| i.boxes.drawn.0).take_while(|b| b[0] < right).any(|b| b[1] > bottom && b[3] < top)
    };
    if v.iter().any(|i| i.contents.is_some() || i.applies != 0) || (0..v.len()).any(over) {
        return false;
    }
    v.into_iter().for_each(|i| i.fade(opacity));
    true
}

/// The most points one curve object gets; longer ones are split.
const MAX_POINTS: usize = 16_000;

/// How far from the middle of the page things may lie (file units): the numbers go to 214 meters.
const FAR: f64 = 2.1e9;

/// Whether every contour of a path is closed.
fn is_closed(path: &BezPath) -> bool {
    let e = path.elements();
    e.iter().enumerate().all(|(i, el)| matches!(el, PathEl::ClosePath | PathEl::MoveTo(_)) || !matches!(e.get(i + 1), None | Some(PathEl::MoveTo(_))))
}

/// A path with every contour closed.
fn closed(path: &BezPath) -> BezPath {
    let e = path.elements();
    let mut out = BezPath::new();
    for (i, el) in e.iter().enumerate() {
        out.push(*el);
        if !matches!(el, PathEl::ClosePath | PathEl::MoveTo(_)) && matches!(e.get(i + 1), None | Some(PathEl::MoveTo(_))) {
            out.close_path();
        }
    }
    out
}

/// A line of no length has its round or square ends in AnyVector. CorelDRAW drops single points: here it is one
/// file unit long.
fn dots(path: &BezPath) -> BezPath {
    let one = |s: BezPath| {
        let mut points = s.elements().iter().filter_map(|e| e.end_point());
        let Some(at) = points.next() else { return s };
        let flat = s.elements().iter().all(|e| !matches!(e, PathEl::QuadTo(..) | PathEl::CurveTo(..))) && points.all(|p| p.distance(at) < 0.5);
        if flat { BezPath::from_vec(vec![PathEl::MoveTo(at), PathEl::LineTo(at + (1.0, 0.0))]) } else { s }
    };
    geom::subpaths(path).into_iter().flat_map(one).collect()
}

/// Dashes CorelDRAW would draw otherwise (see [`Pen::dashes`]), aligned ones too, as lines of their own, with the style they get;
/// `None` when it draws them the same, and when there are thousands and thousands of them.
fn cut_dashes(path: &BezPath, s: &StrokeStyle) -> Option<(BezPath, StrokeStyle)> {
    if s.dash.is_empty() || (!s.aligned && Pen::dashes(&dash_multiples(s.width, &s.dash)).is_some()) {
        return None;
    }
    let mut dash: Vec<f64> = s.dash.iter().map(|d| d.max(0.1)).collect();
    if dash.len() % 2 == 1 {
        dash.extend_from_within(..);
    }
    // the lengths are measured where the nib is round
    let space = s.nib_space();
    let line = space.inverse() * path.clone();
    let len: f64 = line.segments().map(|x| x.arclen(0.1)).sum();
    if len / dash.iter().sum::<f64>() * dash.len() as f64 > 20_000.0 {
        return None;
    }
    let cut = space * kurbo::dash(line.elements().iter().copied(), 0.0, &dash).collect::<BezPath>();
    Some((cut, StrokeStyle { dash: vec![], ..s.clone() }))
}

/// Points in file units.
fn units(points: f64) -> i32 {
    (points * UNITS_PER_POINT).round().clamp(i32::MIN as f64, i32::MAX as f64) as i32
}

/// A path (file units) with its points where the file has them, on whole units.
fn whole(path: &BezPath) -> BezPath {
    let on = |p: Point| p.round();
    path.elements().iter().map(|e| match *e {
        PathEl::MoveTo(p) => PathEl::MoveTo(on(p)),
        PathEl::LineTo(p) => PathEl::LineTo(on(p)),
        PathEl::QuadTo(a, p) => PathEl::QuadTo(on(a), on(p)),
        PathEl::CurveTo(a, b, p) => PathEl::CurveTo(on(a), on(b), on(p)),
        PathEl::ClosePath => PathEl::ClosePath,
    }).collect()
}

impl<'a> Builder<'a> {
    fn new(doc: &'a Document, dpi: f64) -> Self {
        Builder {
            doc,
            dpi,
            tables: Tables::default(),
            notes: Notes::default(),
            on: 0,
            to_file: Affine::IDENTITY,
            even_odd: Default::default(),
            one_size: false,
            masters: vec![],
            again: false,
            too_far: false,
            pixels: 0,
            over: (false, false),
            symbols: vec![],
        }
    }

    /// Measure from the middle of a page.
    fn start(&mut self, page: usize) {
        let (pg, k) = (&self.doc.pages[page], UNITS_PER_POINT);
        self.to_file = Affine::new([k, 0.0, 0.0, -k, -pg.width / 2.0 * k, pg.height / 2.0 * k]);
        self.on = page;
        self.too_far |= [pg.width, pg.height].iter().any(|v| !(v.abs() * k < FAR));
    }

    fn guides(&mut self, guides: &[Guide]) -> Vec<GuideItem> {
        let mut v = vec![];
        for g in guides {
            let p = self.to_file * g.pos;
            let line = match g.kind {
                GuideKind::Horizontal => records::Line::new(0.0, p),
                GuideKind::Vertical => records::Line::new(90.0, p),
                GuideKind::Angled(a) => records::Line::new(a, p),
            };
            let pen = Pen { width: records::GUIDE_WIDTH, ..Pen::plain(Color { a: 255, ..g.color }) };
            v.push(GuideItem { line, outline: self.tables.outline(pen), data: 0, serial: 0 });
        }
        v
    }

    fn page(&mut self, page: usize) -> PageItems {
        let doc = self.doc;
        let pg = &doc.pages[page];
        self.start(page);
        self.notes.data |= !pg.name.is_empty();
        let mut layers: Vec<LayerItems> = vec![];
        if let Some(bg) = pg.background {
            // the page's background color: a rectangle under everything, on a layer of its own
            self.over = (false, false);
            let items = self.curves(pg.rect().to_path(0.1), Some((&Fill::Solid(bg), Affine::IDENTITY)), None);
            layers.push(LayerItems { locked: true, items, ..LayerItems::new("Background") });
        }
        let own = layers.len();
        for (_, _, l) in doc.layers_on_page(page) {
            if !self.shared(l) {
                self.notes.master |= l.master != 0;
                self.again = l.master != 0;
                let l = self.layer(l, page);
                layers.push(l);
                self.again = false;
                continue;
            }
            // on the master page, once
            let k = match self.masters.iter().position(|(id, _)| *id == l.id) {
                Some(k) => k,
                None => {
                    let items = self.layer(l, page);
                    self.masters.push((l.id, items));
                    self.masters.len() - 1
                }
            };
            let m = &self.masters[k].1;
            layers.push(LayerItems { visible: m.visible, printed: m.printed, locked: m.locked, color: m.color, master: Some(k), ..LayerItems::new("") });
        }
        if layers[own..].iter().all(|l| l.master.is_some()) {
            layers.insert(own, LayerItems::new("Layer 1"));
        }
        PageItems { width: units(pg.width), height: units(pg.height), guides: self.guides(&pg.guides), layers }
    }

    /// Whether a layer can be one of the master page: it looks the same on every page.
    fn shared(&self, l: &Layer) -> bool {
        let mut same = true;
        if self.one_size && l.master == 1 {
            l.objects.iter().for_each(|o| o.walk(&mut |x| same &= x.effects.lens.is_none() && !matches!(&x.kind, ObjKind::Text(t) if t.page_number)));
            return same;
        }
        false
    }

    fn layer(&mut self, l: &Layer, page: usize) -> LayerItems {
        let mut items = vec![];
        for o in &l.objects {
            let o = self.doc.object_on_page(o, page);
            if self.near(&o) {
                self.object(&o, &mut items);
            }
        }
        let color = if l.color.cmyk.is_none() && (l.color.r, l.color.g, l.color.b) == (34, 31, 32) { records::BLACK_INK } else { l.color };
        LayerItems { visible: l.visible, printed: l.printable, locked: l.locked, color, items, ..LayerItems::new(&l.name) }
    }

    /// Whether an object lies where the numbers of the file go.
    fn near(&mut self, o: &Object) -> bool {
        let b = self.to_file.transform_rect_bbox(o.visual_bounds());
        let near = [b.x0, b.y0, b.x1, b.y1].iter().all(|v| v.abs() < FAR);
        self.too_far |= !near;
        near
    }

    /// The items an object becomes, in painting order.
    fn object(&mut self, o: &Object, out: &mut Vec<Item>) {
        self.left_out(o);
        if !o.visible {
            return;
        }
        let start = out.len();
        self.shown(o, out);
        if !o.name.is_empty() && out.len() > start {
            if out.len() > start + 1 {
                // the name goes to all of it
                let items = out.split_off(start);
                out.extend(Item::group(items));
            }
            if let Some(i) = out.last_mut() {
                i.name = o.name.clone();
            }
        }
    }

    /// What of an object is not in the file, but for how it looks.
    fn left_out(&mut self, o: &Object) {
        if !o.visible {
            self.notes.hidden = true;
        } else {
            self.notes.data |= o.locked || !o.printable || o.data.iter().any(|(_, v)| !v.is_empty()) || o.url.as_ref().is_some_and(|u| !u.is_empty());
        }
    }

    /// The items an object shows as, without its name.
    fn shown(&mut self, o: &Object, out: &mut Vec<Item>) {
        let e = &o.effects;
        // (what one sees through, a blur or a bevel is made of the object with its shadow)
        let apart = o.style.transparency == Transparency::None && e.lens.is_none() && e.bitmap.is_empty() && e.bevel.is_none() && !matches!(o.kind, ObjKind::PowerClip { .. });
        if let Some(s) = e.drop_shadow.as_ref().filter(|_| apart) {
            // a drop shadow is a bitmap behind the object, which stays as it is
            self.notes.bitmaps = true;
            let black = [s.color.r, s.color.g, s.color.b].iter().all(|v| *v < 40);
            self.notes.merge |= s.merge != MergeMode::Normal && !(s.merge == MergeMode::Multiply && black);
            let shadow = self.drawn(o, true, |b| {
                let (px, area) = vector_render::shadow_image(b.doc, o, false, b.resolution().min(150.0))?;
                Some((area, px.width(), px.height(), vector_render::pixmap_to_rgba(&px)))
            });
            out.extend(shadow);
            let mut lit = o.clone();
            lit.effects.drop_shadow = None;
            return self.shown(&lit, out);
        }
        let (start, tables, notes) = (out.len(), self.tables.sizes(), self.notes);
        if !self.pieces(o, out) {
            out.truncate(start);
            self.tables.shorten(tables);
            self.notes = notes;
            self.painted(o, out);
        }
    }

    /// The object as one bitmap.
    fn painted(&mut self, o: &Object, out: &mut Vec<Item>) {
        self.notes.bitmaps = true;
        let lens = o.effects.lens.is_some();
        o.walk(&mut |x| {
            self.left_out(x);
            self.notes.merge |= !lens && x.style.merge != MergeMode::Normal;
        });
        let picture = self.drawn(o, false, |b| {
            let mut f = b.flattener();
            f.rasterize(o);
            match f.out.pop() {
                Some(Prim::Raster { rect, w, h, rgba }) => Some((rect, w, h, rgba)),
                _ => None,
            }
        });
        out.extend(picture);
    }

    /// What `draw` draws for an object (of the object itself or of its shadow): the area of the page, the size and
    /// the pixels. On a layer that comes again on other pages it is drawn once, but for a lens, which shows what is
    /// under it.
    fn drawn(&mut self, o: &Object, shadow: bool, draw: impl FnOnce(&Self) -> Option<(Rect, u32, u32, Vec<u8>)>) -> Option<Item> {
        let mut lens = false;
        o.walk(&mut |x| lens |= x.effects.lens.is_some());
        let key = (self.again && !lens).then(|| (vector_render::obj_hash(o), shadow));
        if let Some((bitmap, w, h, area)) = key.and_then(|k| self.tables.drawn.get(&k).copied()) {
            return self.spread(bitmap, w, h, area);
        }
        let (area, w, h, rgba) = draw(self)?;
        let item = self.raster(area, w, h, rgba)?;
        if let Some(k) = key {
            self.tables.drawn.insert(k, (self.tables.bitmaps.len(), w, h, area));
        }
        Some(item)
    }

    /// The resolution of the next bitmap: the more there are, the coarser, or the file would grow without end.
    fn resolution(&self) -> f64 {
        self.dpi.min(match self.pixels / 1_000_000 {
            0..100 => f64::MAX,
            100..200 => 150.0,
            200..400 => 96.0,
            _ => 48.0,
        })
    }

    /// The object as objects of CorelDRAW X5; false when they can't show it.
    fn pieces(&mut self, o: &Object, out: &mut Vec<Item>) -> bool {
        let raster = |b: &Self, o: &Object| Flattener::new(b.doc, b.flat()).needs_raster(o) || (!o.is_container() && b.unknown_fill(o));
        if raster(self, o) {
            // only its fill becomes a bitmap when the outline can stay one
            if o.effects != Default::default() || o.style.transparency != Transparency::None {
                return false;
            }
            let (fill, Some(outline)) = vector_core::look::frame_halves(o) else { return false };
            if raster(self, &outline) {
                return false;
            }
            let mut items = vec![];
            self.painted(&fill, &mut items);
            self.shown(&outline, &mut items);
            return self.together(items, 1.0, out);
        }
        let e = &o.effects;
        let drawn_by_effect = e.block_shadow.is_some() || e.extrude.is_some() || e.contour.is_some() || e.warps_geometry();
        self.notes.effects |= drawn_by_effect;
        self.notes.merge |= o.style.merge != MergeMode::Normal;
        if !drawn_by_effect {
            let mut items = vec![];
            match &o.kind {
                ObjKind::Group(kids) => {
                    kids.iter().for_each(|k| self.object(k, &mut items));
                    return self.together(items, o.style.transparency.uniform_opacity(), out);
                }
                ObjKind::Symbol(id) => {
                    if !self.symbols.contains(id) {
                        self.symbols.push(*id);
                        for x in self.doc.symbols.iter().filter(|s| s.id == *id).flat_map(|s| &s.objects) {
                            let mut x = x.clone();
                            x.apply_transform(o.transform);
                            if self.near(&x) {
                                self.object(&x, &mut items);
                            }
                        }
                        self.symbols.pop();
                    }
                    return self.together(items, o.style.transparency.uniform_opacity(), out);
                }
                ObjKind::Blend(b) => {
                    self.notes.effects = true;
                    for x in b.stacked(&vector_core::object::blend_steps(b, || 0)) {
                        self.object(x, &mut items);
                    }
                    return self.together(items, o.style.transparency.uniform_opacity(), out);
                }
                ObjKind::PowerClip { frame, contents } => {
                    if let Some(items) = self.powerclip(frame, contents) {
                        return self.together(items, o.style.transparency.uniform_opacity(), out);
                    }
                }
                ObjKind::Image(img) if img.adjust == ImageAdjust::default() => {
                    if let Some(i) = self.image(img, o.transform) {
                        items.push(i);
                        if o.style.outline.is_visible() {
                            // its outline: a rectangle around it
                            let mut line = Object::new(0, ObjKind::Rect(RectShape { w: img.w, h: img.h, radii: [0.0; 4], corner: CornerType::Round }), o.transform, o.style.clone());
                            (line.style.fill, line.style.transparency) = (Fill::None, Default::default());
                            self.shown(&line, &mut items);
                        }
                        return self.together(items, o.style.transparency.uniform_opacity(), out);
                    }
                }
                _ => {
                    if let Some(items) = self.direct(o) {
                        out.extend(items);
                        return true;
                    }
                }
            }
        }
        self.flattened(o, out)
    }

    fn flat(&self) -> FlatOptions {
        FlatOptions { raster_dpi: self.resolution(), conical_gradients: true, repeat_gradients: true, any_fountain: true, gradient_alpha: true, printing: false, text_as_text: false }
    }

    fn flattener(&self) -> Flattener<'a> {
        let mut f = Flattener::new(self.doc, self.flat());
        f.lenses_on = Some(self.on);
        f
    }

    /// The object as the curves and bitmaps it draws; false when objects of CorelDRAW X5 can't show it.
    fn flattened(&mut self, o: &Object, out: &mut Vec<Item>) -> bool {
        o.walk(&mut |x| {
            self.notes.text |= matches!(x.kind, ObjKind::Text(_) | ObjKind::Dimension(_) | ObjKind::Table(_));
            self.left_out(x);
        });
        let st = &o.style;
        if st.transparency_target != 0 && st.transparency != Transparency::None && st.outline.is_visible() && !st.fill.is_none() && !o.is_container() {
            // one sees through the fill alone, or through the outline
            let (fill, Some(line)) = vector_core::look::frame_halves(o) else { return false };
            if o.effects.contour.is_some() {
                return false;
            }
            let mut items = vec![];
            self.shown(&fill, &mut items);
            self.shown(&line, &mut items);
            return self.together(items, 1.0, out);
        }
        self.over = (st.overprint_fill, st.overprint_outline);
        let mut f = self.flattener();
        f.object(o);
        match self.prims(f.out) {
            Some(items) => self.together(items, 1.0, out),
            None => false,
        }
    }

    /// One item as it is, several as a group, seen through by `opacity` as a whole. False when that can't
    /// be: CorelDRAW X5 sees through single shapes, not through groups.
    fn together(&mut self, mut items: Vec<Item>, opacity: f32, out: &mut Vec<Item>) -> bool {
        if opacity < 0.999 && !fade(&mut items, opacity as f64) {
            return false;
        }
        out.extend(if items.len() == 1 && !matches!(items[0].shape, Shape::Group(_)) { items.pop() } else { Item::group(items) });
        true
    }

    /// A PowerClip: the frame holds the contents. `None` when the frame has too many points for that.
    fn powerclip(&mut self, frame: &Object, contents: &[Object]) -> Option<Vec<Item>> {
        // CorelDRAW cuts by the even-odd rule, and by closed curves only
        let path = closed(&frame.world_path());
        let overlaps = !frame.clips_even_odd() && geom::fill_rules_differ(&path);
        let mut items = vec![];
        contents.iter().for_each(|c| self.object(c, &mut items));
        let tables = self.tables.sizes();
        let mut holder = vec![];
        self.object(frame, &mut holder);
        // (whether what a holder has in it fades with it is not known)
        let simple = !overlaps && matches!(holder.as_slice(), [i] if i.contents.is_none() && i.transparency == 0.0 && match &i.shape {
            Shape::Curve(p) => is_closed(p),
            Shape::Rectangle { .. } => true,
            Shape::Ellipse { arc, .. } => !matches!(arc, Some((_, _, false))),
            _ => false,
        });
        if simple {
            holder[0].contents = (!items.is_empty()).then_some(Contents { items, number: 0 });
            return Some(holder);
        }
        let path = if overlaps { self.even_odd.path(&path) } else { path };
        if cmx_split::size(&path) > MAX_POINTS {
            return None;
        }
        // the frame's fill under the contents, a frame that draws nothing around them, its outline over them
        let (under, over) = vector_core::look::frame_halves(frame);
        if over.is_some() {
            holder.clear();
            self.tables.shorten(tables);
            self.object(&under, &mut holder);
        }
        holder.extend(self.clipped(path, items));
        if let Some(over) = over {
            self.object(&over, &mut holder);
        }
        Some(holder)
    }

    /// Items inside a shape (page points) that is not drawn.
    fn clipped(&mut self, path: BezPath, items: Vec<Item>) -> Option<Item> {
        let path = whole(&(self.to_file * closed(&path)));
        if items.is_empty() || path.elements().len() < 2 {
            return None;
        }
        let boxes = self.boxes(&path, 0);
        let mut holder = Item::new(Shape::Curve(path), boxes);
        holder.contents = Some(Contents { items, number: 0 });
        Some(holder)
    }

    /// A shape written as one object with its own fill and outline; `None` when it needs more than that
    /// (text, arrowheads, outlines inside or outside the shape...).
    fn direct(&mut self, o: &Object) -> Option<Vec<Item>> {
        if !matches!(o.kind, ObjKind::Rect(_) | ObjKind::Ellipse(_) | ObjKind::Polygon(_) | ObjKind::Spiral(_) | ObjKind::Path(_) | ObjKind::Connector(_)) {
            return None;
        }
        self.over = (o.style.overprint_fill, o.style.overprint_outline);
        let ol = &o.style.outline;
        let visible = ol.is_visible();
        if visible && (ol.profile.is_some() || ol.start_arrow.is_some() || ol.end_arrow.is_some() || (ol.position != OutlinePosition::Center && ol.width > 0.0 && o.is_closed_shape())) {
            return None;
        }
        if visible && !ol.dash.is_empty() && (ol.dash_mode == 1 || Pen::dashes(&dash_multiples(ol.width, &ol.dash_lengths())).is_none()) {
            return None;
        }
        let mut opacity = o.style.transparency.uniform_opacity() as f64;
        let mut applies = if opacity < 1.0 && visible && o.style.fill != Fill::None { o.style.transparency_target } else { 0 };
        let path = o.world_path();
        if path.elements().is_empty() {
            return Some(vec![]);
        }
        let fill = (o.is_closed_shape() || matches!(o.kind, ObjKind::Path(_))) && o.style.fill != Fill::None;
        // a fill the even-odd rule would show with holes, or one in pieces over its outline
        if fill && ((!o.style.even_odd && geom::fill_rules_differ(&path)) || (visible && ol.behind_fill && cmx_split::size(&path) > MAX_POINTS)) {
            return None;
        }
        // an outline one sees through
        if let Some(c) = ol.color.filter(|c| visible && c.a < 255) {
            if fill {
                return None;
            }
            opacity *= c.a as f64 / 255.0;
        }
        // a color one sees through, and an outline
        let clear = fill && matches!(o.style.fill, Fill::Solid(c) if c.a < 255);
        if clear && visible {
            if opacity < 1.0 {
                return None;
            }
            applies = 1;
        }
        let tables = self.tables.sizes();
        let space = vector_render::Renderer::fill_space(o, &path);
        let pen = visible.then(|| self.outline(ol));
        // a fountain fill turns with its object in some versions and not in others: such an object is a curve
        let upright = |s: &Shape| match s {
            Shape::Rectangle { m, .. } | Shape::Ellipse { m, .. } => (*m * Affine::translate(-m.translation())).as_coeffs()[..4] == [1.0, 0.0, 0.0, 1.0],
            _ => true,
        };
        let shape = match &o.kind {
            ObjKind::Rect(r) => self.rectangle(r, o.transform),
            ObjKind::Ellipse(e) => self.ellipse(e, o.transform),
            _ => None,
        };
        let shape = shape.filter(|s| upright(s) || !matches!(o.style.fill, Fill::Gradient(_)));
        let fill = fill.then_some((&o.style.fill, space));
        let mut items = match shape {
            Some(shape) => {
                let path = whole(&(self.to_file * path));
                let boxes = self.boxes(&path, pen.unwrap_or(0));
                let (paint, seen) = fill.map(|(f, space)| self.fill(f, space, boxes.shape)).unwrap_or((0, 1.0));
                let mut i = Item::new(shape, boxes);
                (i.fill, i.outline) = (paint, pen.unwrap_or(0));
                i.fade(seen);
                vec![i]
            }
            None => self.curves(path, fill, pen),
        };
        if (opacity < 1.0 || applies != 0 || clear) && items.iter().any(|i| matches!(i.shape, Shape::Group(_))) {
            // one would see where its curves lie over each other
            self.tables.shorten(tables);
            return None;
        }
        for i in &mut items {
            i.fade(opacity);
            i.applies = applies;
        }
        Some(items)
    }

    /// A rectangle, unless its transform bends its corners or slants it.
    fn rectangle(&self, r: &RectShape, xf: Affine) -> Option<Shape> {
        let [a, b, c, d, e, f] = (self.to_file * xf).as_coeffs();
        let (u, v) = (Vec2::new(a, b), Vec2::new(c, d));
        let (x, y) = (u.hypot(), v.hypot());
        let square = u.dot(v).abs() <= 1e-9 * x * y;
        let round = r.radii.iter().any(|r| *r > 0.0);
        if !square || (round && (x - y).abs() > 1e-6 * x) || r.w * x < 1.0 || r.h * y < 1.0 {
            return None;
        }
        let most = r.w.min(r.h) / 2.0;
        let corners = [1, 2, 3, 0].map(|i| r.radii[i].clamp(0.0, most) * x);
        let shape = match r.corner {
            CornerType::Round => 0,
            CornerType::Scallop => 1,
            CornerType::Chamfer => 2,
        };
        // the height goes down from the corner
        Some(Shape::Rectangle { w: (r.w * x).round(), h: -(r.h * y).round(), corners, shape, m: turned([a / x, b / x, -c / y, -d / y], e, f) })
    }

    fn ellipse(&self, s: &EllipseShape, xf: Affine) -> Option<Shape> {
        let [a, b, c, d, e, f] = (self.to_file * xf).as_coeffs();
        let (x, y) = (a.hypot(b), c.hypot(d));
        let (w, h) = ((s.w * x).round(), (s.h * y).round());
        if !(w >= 1.0 && h >= 1.0) || (a * d - b * c).abs() < 1e-9 * x * y {
            return None;
        }
        let arc = match s.kind {
            EllipseKind::Ellipse => None,
            // the angles go the other way round, and from the start to the end
            kind => {
                let (from, to) = if s.clockwise { (s.end, s.start) } else { (s.start, s.end) };
                Some((-to, -from, kind == EllipseKind::Pie))
            }
        };
        Some(Shape::Ellipse { w: w as i32, h: -h as i32, arc, m: turned([a / x, b / x, -c / y, -d / y], e, f) })
    }

    /// A bitmap object with the part of its image that shows; `None` when the image is missing.
    fn image(&mut self, img: &ImageObj, xf: Affine) -> Option<Item> {
        let data = self.doc.images.get(&img.image)?;
        if data.width == 0 || data.height == 0 || data.rgba.len() < data.width as usize * data.height as usize * 4 {
            return None;
        }
        let (iw, ih) = (data.width as f64, data.height as f64);
        let [x0, y0, x1, y1] = img.crop;
        // whole pixels around the part that shows
        let px = [(x0 * iw).floor().clamp(0.0, iw - 1.0), (y0 * ih).floor().clamp(0.0, ih - 1.0), (x1 * iw).ceil().clamp(1.0, iw), (y1 * ih).ceil().clamp(1.0, ih)];
        let (w, h) = (px[2] - px[0], px[3] - px[1]);
        if w < 1.0 || h < 1.0 {
            return None;
        }
        // image pixels to page points
        let scale = (img.w / ((x1 - x0).max(1e-6) * iw), img.h / ((y1 - y0).max(1e-6) * ih));
        let to_page = xf * Affine::scale_non_uniform(scale.0, scale.1) * Affine::translate((px[0] - x0 * iw, px[1] - y0 * ih));
        let key = (img.image, px.map(|v| v as u32));
        let bitmap = match self.tables.images.get(&key) {
            Some(b) => *b,
            None => {
                let stride = data.width as usize * 4;
                let [a, b, ..] = to_page.as_coeffs();
                self.tables.bitmaps.push(Pixels {
                    w: w as u32,
                    h: h as u32,
                    rgba: data.rgba.clone(),
                    start: px[1] as usize * stride + px[0] as usize * 4,
                    stride,
                    dpi: 72.0 / a.hypot(b).max(1e-6),
                });
                self.tables.images.insert(key, self.tables.bitmaps.len());
                self.tables.bitmaps.len()
            }
        };
        let item = self.picture(bitmap, w, h, to_page)?;
        // whole pixels that reach visibly past the part that shows are cut off
        let [a, b, c, d, ..] = xf.as_coeffs();
        let (x, y) = (scale.0.abs() * a.hypot(b), scale.1.abs() * c.hypot(d));
        let past = [(x0 * iw - px[0]) * x, (px[2] - x1 * iw) * x, (y0 * ih - px[1]) * y, (px[3] - y1 * ih) * y];
        if past.iter().any(|v| *v > 0.25) {
            return self.clipped(xf * Rect::new(0.0, 0.0, img.w, img.h).to_path(0.1), vec![item]);
        }
        Some(item)
    }

    /// A bitmap of the table whose pixels `to_page` takes to the page (points).
    fn picture(&self, bitmap: usize, w: f64, h: f64, to_page: Affine) -> Option<Item> {
        let m = self.to_file * to_page;
        let [a, b, c, d, e, f] = m.as_coeffs();
        let (x, y) = (a.hypot(b), c.hypot(d));
        let (uw, uh) = ((w * x).round().max(1.0), (h * y).round().max(1.0));
        if !(x > 0.0 && y > 0.0 && uw < i32::MAX as f64 && uh < i32::MAX as f64) {
            return None;
        }
        // from the lower left corner, y up
        let (u, v) = (Vec2::new(a, b) * w / uw, Vec2::new(c, d) * h / uh);
        let own = turned([u.x, u.y, -v.x, -v.y], e + c * h, f + d * h);
        let boxes = self.boxes(&whole(&(m * Rect::new(0.0, 0.0, w, h).to_path(0.1))), 0);
        Some(Item::new(Shape::Picture { bitmap, w: uw as i32, h: uh as i32, m: own }, boxes))
    }

    /// Pixels over an area of the page.
    fn raster(&mut self, area: Rect, w: u32, h: u32, rgba: Vec<u8>) -> Option<Item> {
        if w == 0 || h == 0 || rgba.chunks_exact(4).all(|p| p[3] == 0) {
            return None;
        }
        self.pixels += w as u64 * h as u64;
        let dpi = w as f64 / area.width().max(1e-6) * 72.0;
        self.tables.bitmaps.push(Pixels { w, h, rgba: Arc::new(rgba), start: 0, stride: w as usize * 4, dpi });
        self.spread(self.tables.bitmaps.len(), w, h, area)
    }

    /// A bitmap of the table over an area of the page.
    fn spread(&self, bitmap: usize, w: u32, h: u32, area: Rect) -> Option<Item> {
        let to_page = Affine::translate((area.x0, area.y0)) * Affine::scale_non_uniform(area.width() / w as f64, area.height() / h as f64);
        self.picture(bitmap, w as f64, h as f64, to_page)
    }

    fn outline(&mut self, ol: &Outline) -> usize {
        let mut pen = Pen::new(ol.color.unwrap_or(Color::BLACK), ol.width, ol.cap, ol.join, ol.miter_limit, &dash_multiples(ol.width, &ol.dash_lengths()));
        (pen.behind_fill, pen.scaled) = (ol.behind_fill, ol.scale_with_object);
        self.pen(pen, ol.stretch, ol.nib_angle)
    }

    fn stroke_pen(&mut self, color: Color, s: &StrokeStyle) -> usize {
        let (stretch, angle) = s.nib.unwrap_or((100.0, 0.0));
        self.pen(Pen::new(color, s.width, s.cap, s.join, s.miter, &dash_multiples(s.width, &s.dash)), stretch, angle)
    }

    fn pen(&mut self, mut pen: Pen, stretch: f64, angle: f64) -> usize {
        if stretch > 0.0 && stretch < 99.5 {
            pen.nib = (stretch.round().max(1.0) as u16, (angle * 1e6).round() as i32);
        }
        pen.overprint = self.over.1;
        self.tables.outline(pen)
    }

    /// The boxes of a path (file units, see [`whole`]), without and with its outline (0: none).
    fn boxes(&self, path: &BezPath, outline: usize) -> Boxes {
        let shape = path.bounding_box();
        let drawn = match outline.checked_sub(1).map(|k| &self.tables.outlines[k]) {
            None => shape,
            Some(p) => {
                let half = p.width as f64 / 2.0;
                let round = shape.inflate(half, half);
                // only the points of sharp corners and square ends reach further than half the width
                if (p.join == LineJoin::Miter || p.cap == LineCap::Square) && path.elements().len() < 5000 {
                    let limit = 1.0 / (p.miter as f64 / 2e6).to_radians().sin().max(1e-3);
                    let style = kurbo::Stroke::new(p.width as f64).with_join(join(p.join)).with_miter_limit(limit).with_caps(cmx_export::cap(p.cap));
                    let line = kurbo::stroke(path.iter(), &style, &kurbo::StrokeOpts::default(), half.max(4.0) / 4.0).bounding_box();
                    if line.is_finite() && !line.is_zero_area() { line } else { round }
                } else {
                    round
                }
            }
        };
        Boxes { shape: Bounds::of(shape), drawn: Bounds::of(drawn) }
    }

    /// The primitives an object draws, as items; `None` when objects of CorelDRAW X5 can't show them.
    fn prims(&mut self, prims: Vec<Prim>) -> Option<Vec<Item>> {
        // what is being gathered: the page, or the inside of a clip or of a group with an opacity
        enum Open {
            Clip(BezPath),
            Group(f32),
        }
        let mut open: Vec<(Open, Vec<Item>)> = vec![];
        let mut out: Vec<Item> = vec![];
        // the last filled path, while its outline may still go to the same object
        let mut filled: Option<(BezPath, usize)> = None;
        for p in prims {
            let last = filled.take();
            match p {
                Prim::Fill { path, paint, even_odd } => {
                    let (shape, united) = if even_odd { (path.clone(), false) } else { self.even_odd.united(&path) };
                    let (fill, space) = match paint {
                        Paint::Solid(c) => (Fill::Solid(c), Affine::IDENTITY),
                        Paint::Gradient(g, space) => (Fill::Gradient(g), space),
                    };
                    if self.unknown(&fill, &path, space) {
                        return None;
                    }
                    let items = self.curves(shape, Some((&fill, space)), None);
                    if matches!(fill, Fill::Solid(c) if c.a < 255) && items.iter().any(|i| matches!(i.shape, Shape::Group(_))) {
                        // one would see where its pieces lie over each other
                        return None;
                    }
                    if !united && is_closed(&path) && items.len() == 1 && matches!(items[0].shape, Shape::Curve(_)) && items[0].transparency == 0.0 {
                        filled = Some((path, out.len()));
                    }
                    out.extend(items);
                }
                Prim::Stroke { path, color, style } => {
                    let cut = cut_dashes(&path, &style);
                    let pen = self.stroke_pen(color, cut.as_ref().map_or(&style, |(_, s)| s));
                    match last {
                        // the outline of what was just filled, and nothing in between
                        Some((p, at)) if p == path && at + 1 == out.len() && cut.is_none() && color.a == 255 => {
                            if let Shape::Curve(p) = &out[at].shape {
                                out[at].boxes = self.boxes(p, pen);
                            }
                            out[at].outline = pen;
                        }
                        _ => {
                            let mut line = self.curves(cut.map_or(path, |(p, _)| p), None, Some(pen));
                            if color.a < 255 && !fade(&mut line, color.a as f64 / 255.0) {
                                return None;
                            }
                            out.extend(line);
                        }
                    }
                }
                Prim::Image { image, xf, clip } => out.extend(self.cropped_image(image, xf, &clip)),
                Prim::Raster { rect, w, h, rgba } => {
                    self.notes.bitmaps = true;
                    out.extend(self.raster(rect, w, h, rgba));
                }
                Prim::BeginClip { path } => open.push((Open::Clip(path), std::mem::take(&mut out))),
                Prim::BeginGroup { opacity, blend } => {
                    self.notes.merge |= blend != MergeMode::Normal;
                    open.push((Open::Group(opacity), std::mem::take(&mut out)));
                }
                Prim::EndClip | Prim::EndGroup => {
                    let Some((what, before)) = open.pop() else { continue };
                    let inside = std::mem::replace(&mut out, before);
                    match what {
                        Open::Clip(_) if inside.is_empty() => {}
                        Open::Clip(path) if self.surrounds(&path, &inside) => out.extend(inside),
                        Open::Clip(path) => {
                            let path = self.even_odd.path(&closed(&path));
                            if cmx_split::size(&path) > MAX_POINTS {
                                return None;
                            }
                            out.extend(self.clipped(path, inside));
                        }
                        Open::Group(opacity) if opacity >= 0.999 => out.extend(inside),
                        Open::Group(opacity) => {
                            if !self.together(inside, opacity, &mut out) {
                                return None;
                            }
                        }
                    }
                }
                Prim::Text { .. } | Prim::Link { .. } => {}
            }
        }
        Some(out)
    }

    /// Whether a path is an upright rectangle that cuts nothing off the items, like the cell of a table around a short
    /// text.
    fn surrounds(&self, path: &BezPath, items: &[Item]) -> bool {
        let straight = path.elements().len() <= 6 && path.segments().all(|s| matches!(s, kurbo::PathSeg::Line(_)));
        let (path, all) = (closed(path), path.bounding_box());
        let edge = (self.to_file * path.clone()).bounding_box();
        straight && (path.area().abs() - all.area()).abs() <= 1e-6 * all.area() && items.iter().all(|i| edge.union(i.boxes.drawn.rect()) == edge)
    }

    /// The part of an image inside `clip`, the box of an image object; `xf` takes its pixels to the page.
    fn cropped_image(&mut self, image: u64, xf: Affine, clip: &BezPath) -> Option<Item> {
        let data = self.doc.images.get(&image)?;
        let (w, h) = (data.width as f64, data.height as f64);
        let b = (xf.inverse() * clip.clone()).bounding_box();
        let img = ImageObj { image, w: b.width(), h: b.height(), crop: [b.x0 / w, b.y0 / h, b.x1 / w, b.y1 / h], adjust: ImageAdjust::default() };
        self.image(&img, xf * Affine::translate((b.x0, b.y0)))
    }

    /// A path of the page as a curve, or as a group of several when one can't show it. The fill comes with its
    /// fill space (unit square to page points).
    fn curves(&mut self, path: BezPath, fill: Option<(&Fill, Affine)>, pen: Option<usize>) -> Vec<Item> {
        let mut path = self.to_file * path;
        let pen_is = |what: fn(&Pen) -> bool| pen.is_some_and(|k| what(&self.tables.outlines[k - 1]));
        let behind = pen_is(|p| p.behind_fill);
        if pen_is(|p| p.cap != LineCap::Butt) {
            path = dots(&path);
        }
        let mut items = vec![];
        if fill.is_none() || is_closed(&path) {
            self.parts(path, fill, pen, &mut items);
        } else {
            // CorelDRAW fills closed curves only: the area is one, the line another
            self.parts(closed(&path), fill, None, &mut items);
            let area = items.len();
            self.parts(path, None, pen, &mut items);
            if behind {
                items.rotate_left(area);
            }
        }
        if items.len() < 2 {
            return items;
        }
        Item::group(items).into_iter().collect()
    }

    /// A path (file units) as curves of at most as many points as one object gets.
    fn parts(&mut self, path: BezPath, fill: Option<(&Fill, Affine)>, pen: Option<usize>, items: &mut Vec<Item>) {
        if path.elements().len() < 2 || (fill.is_none() && pen.is_none()) {
            return;
        }
        // a hundredth of a millimeter: the pieces of a cut fill lap over each other by that much
        for p in cmx_split::split(path, MAX_POINTS, fill.is_some(), pen.is_some(), 0.03 * UNITS_PER_POINT) {
            if p.path.elements().len() < 2 {
                continue;
            }
            let path = whole(&p.path);
            // all in one place: it shows nothing
            if path.bounding_box().size() == kurbo::Size::ZERO {
                continue;
            }
            let pen = if p.outline { pen.unwrap_or(0) } else { 0 };
            let boxes = self.boxes(&path, pen);
            // CorelDRAW spans a fountain fill over the curve that has it, so each part has its own
            let (paint, seen) = fill.filter(|_| p.fill).map(|(f, space)| self.fill(f, space, boxes.shape)).unwrap_or((0, 1.0));
            if paint == 0 && pen == 0 {
                continue;
            }
            let mut i = Item::new(Shape::Curve(path), boxes);
            (i.fill, i.outline) = (paint, pen);
            i.fade(seen);
            items.push(i);
        }
    }

    /// Whether CorelDRAW X5 lacks a fill for the shape `path`, whose fill space (unit square to page points)
    /// is `space`: a fountain fill with colors one sees through, a conical one (that of X5 goes there and
    /// back in one turn), one stretched with the box, or one that is not straight on a curve that has to be cut.
    /// CorelDRAW saves them as bitmaps for X5, too.
    fn unknown(&self, f: &Fill, path: &BezPath, space: Affine) -> bool {
        let Fill::Gradient(g) = f else { return false };
        let (g, space) = g.placed(self.to_file * space);
        let shape = (self.to_file * path.clone()).bounding_box();
        g.kind == GradientKind::Conical
            || g.stops.iter().any(|s| s.color.a < 255)
            || (g.kind != GradientKind::Linear && cmx_split::size(path) > MAX_POINTS)
            || fountain(&g, space, shape, true).approximate
    }

    fn unknown_fill(&self, o: &Object) -> bool {
        if !matches!(o.style.fill, Fill::Gradient(_)) {
            return false;
        }
        let path = o.world_path();
        self.unknown(&o.style.fill, &path, vector_render::Renderer::fill_space(o, &path))
    }

    /// The number of a fill for a shape with this box, whose fill space (unit square to page points) is
    /// `space`, and its opacity (0..1).
    fn fill(&mut self, f: &Fill, space: Affine, bounds: Bounds) -> (usize, f64) {
        let opaque = |c: Color| Color { a: 255, ..c };
        match f {
            Fill::Solid(c) if c.a > 0 => (self.tables.uniform(opaque(*c), self.over.0), c.a as f64 / 255.0),
            Fill::Gradient(g) => {
                let (g, space) = g.placed(self.to_file * space);
                let b = bounds.rect();
                let mut f = fountain(&g, space, b, true);
                self.notes.fountains |= std::mem::take(&mut f.approximate);
                if f.kind == 1 {
                    // a round one has no direction
                    f.angle = 0.0;
                }
                let placed = records::placement(&f, b.width(), b.height());
                (self.tables.fountain(f, placed, self.over.0), 1.0)
            }
            Fill::Pattern(_) | Fill::Mesh(_) => (f.main_color().map(|c| self.tables.uniform(opaque(c), self.over.0)).unwrap_or(0), 1.0),
            _ => (0, 1.0),
        }
    }
}

impl Pen {
    /// A plain pen, a hairline.
    fn plain(color: Color) -> Pen {
        Pen { color, width: units(HAIRLINE), cap: LineCap::Butt, join: LineJoin::Miter, miter: 45_000_000, dash: vec![], behind_fill: false, scaled: false, nib: (100, 0), overprint: false }
    }

    /// `width` in points; corners whose point reaches further than `limit` half widths are cut; `dash` in
    /// multiples of the width the file gives the line (see [`dash_multiples`]).
    fn new(color: Color, width: f64, cap: LineCap, join: LineJoin, limit: f64, dash: &[f64]) -> Pen {
        let angle = 2.0 * (1.0 / limit.max(1.0)).asin().to_degrees();
        // the usual 45 degrees exactly
        let miter = if (angle - 45.0).abs() < 0.01 { 45_000_000 } else { (angle * 1e6).round().max(1.0) as i32 };
        let dash = Pen::dashes(dash).unwrap_or_else(|| Pen::lengths(dash).iter().take(10).map(|d| d.round().clamp(1.0, 1000.0) as u16).collect());
        Pen { width: units(width.max(HAIRLINE)), cap, join, miter, dash, ..Pen::plain(Color { a: 255, ..color }) }
    }

    /// Lines and gaps in turn: an odd number of lengths swaps them the second time, and CorelDRAW drops the last.
    fn lengths(dash: &[f64]) -> Vec<f64> {
        dash.repeat(if dash.len() % 2 == 1 { 2 } else { 1 })
    }

    /// Dashes as CorelDRAW has them, at most ten whole multiples of the width; `None` when these are not.
    fn dashes(dash: &[f64]) -> Option<Vec<u16>> {
        let v = Pen::lengths(dash);
        let whole = |d: &f64| (1.0..=1000.0).contains(&d.round()) && (d - d.round()).abs() <= 0.05 * d.round();
        (v.len() <= 10 && v.iter().all(whole)).then(|| v.iter().map(|d| d.round() as u16).collect())
    }
}

/// A transform with its turn cleaned of rounding, so that an upright object has none.
fn turned(turn: [f64; 4], x: f64, y: f64) -> Affine {
    let clean = turn.map(|v| if (v - v.round()).abs() < 1e-9 { v.round() + 0.0 } else { v });
    Affine::new([clean[0], clean[1], clean[2], clean[3], x.round() + 0.0, y.round() + 0.0])
}

/// The preview pictures: what the first page shows, its shorter side 256 pixels long, then each page with
/// a longer side of 256 pixels. `drawn` is the box of the first page's objects (page points).
fn previews(doc: &Document, pages: &[usize], drawn: Rect) -> Vec<package::Preview> {
    let picture = |r: &mut vector_render::Renderer, (page, area, scale): &(usize, Rect, f64)| {
        let (page, scale) = (*page, *scale);
        let side = |v: f64| (v * scale + 1e-6).floor().max(1.0);
        let (w, h) = (side(area.width()), side(area.height()));
        let area = Rect::from_origin_size(area.origin(), (w / scale, h / scale));
        let back = doc.pages[page].background.unwrap_or(Color::WHITE);
        let px = vector_render::render_page_image_with(r, doc, page, scale * 72.0, Some(back), Some(area), true)?;
        Some(package::Preview { w: px.width(), h: px.height(), rgba: vector_render::pixmap_to_rgba(&px) })
    };
    let (long, short) = (drawn.width().max(drawn.height()).max(1e-3), drawn.width().min(drawn.height()).max(1e-3));
    let mut list = vec![(pages[0], drawn, (256.0 / short).min(2048.0 / long))];
    list.extend(pages.iter().map(|p| {
        let r = doc.pages[*p].rect();
        (*p, r, 256.0 / r.width().max(r.height()).max(1e-3))
    }));
    // a renderer keeps the bitmaps it has drawn, and its clones share them; two may start on the same one
    let bitmaps: usize = doc.images.values().map(|i| i.rgba.len()).sum();
    let mut r = vector_render::Renderer::new();
    let mut v = vec![picture(&mut r, &list[0])];
    if bitmaps < 100 << 20 {
        // (the color settings in force are those of a thread)
        let colors = vector_core::cms::current();
        v.extend(side_by_side(&list[1..], true, |x| vector_core::cms::with_engine(colors.clone(), || picture(&mut r.clone(), x))));
    } else {
        for x in &list[1..] {
            if bitmaps > 1 << 30 {
                r = vector_render::Renderer::new();
            }
            v.push(picture(&mut r, x));
        }
    }
    v.into_iter().collect::<Option<_>>().unwrap_or_default()
}

// ------------------------------------------------------------------------------------------
// Writing the file
// ------------------------------------------------------------------------------------------

/// Gives out the numbers and identifiers of a file.
struct Numbers {
    seed: u64,
    guids: u64,
    /// The last number objects call each other by, of object data, of the serial all shapes have, and of
    /// the one bitmaps and transparencies share.
    number: u32,
    data: u32,
    serial: u32,
    picture: u32,
}

fn next(n: &mut u32) -> u32 {
    *n += 1;
    *n
}

/// One step of a well mixed sequence of numbers (SplitMix64).
fn mixed(state: u64) -> u64 {
    let z = state.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

impl Numbers {
    /// The identifiers differ between drawings and are the same each time a drawing is written.
    fn new(seed: u64) -> Numbers {
        // object data starts at 4: the three before are the fields every drawing has
        Numbers { seed, guids: 0, number: 0, data: 3, serial: 0, picture: 0 }
    }
    fn guid(&mut self) -> Guid {
        self.guids += 1;
        let (a, b) = (mixed(self.seed ^ mixed(2 * self.guids)), mixed(self.seed ^ mixed(2 * self.guids + 1)));
        let mut g: Guid = [0; 16];
        g[..8].copy_from_slice(&a.to_le_bytes());
        g[8..].copy_from_slice(&b.to_le_bytes());
        // a random one (version 4)
        g[7] = g[7] & 0x0f | 0x40;
        g[8] = g[8] & 0x3f | 0x80;
        g
    }
    /// Identifiers in ascending order: CorelDRAW numbers fills and outlines by theirs.
    fn sorted(&mut self, n: usize) -> Vec<Guid> {
        let mut v: Vec<Guid> = (0..n).map(|_| self.guid()).collect();
        v.sort();
        v
    }

    /// Number items in the order of the file, the frontmost first. Those in a PowerClip have no data
    /// number.
    fn items(&mut self, items: &mut [Item], on_page: bool) {
        for i in items.iter_mut().rev() {
            if i.number == 0 && !i.name.is_empty() {
                i.number = next(&mut self.number);
            }
            if on_page {
                i.data = next(&mut self.data);
            }
            match &mut i.shape {
                Shape::Group(kids) => self.items(kids, on_page),
                _ => i.serial = next(&mut self.serial),
            }
        }
    }
    /// Number the contents of the PowerClips among the items; the file has them before the pages.
    fn contents(&mut self, items: &mut [Item]) {
        for i in items.iter_mut().rev() {
            if let Some(c) = &mut i.contents {
                c.number = next(&mut self.number);
                if i.number == 0 {
                    i.number = next(&mut self.number);
                }
                self.items(&mut c.items, false);
                self.contents(&mut c.items);
            }
            if let Shape::Group(kids) = &mut i.shape {
                self.contents(kids);
            }
        }
    }
    fn guides(&mut self, guides: &mut [GuideItem]) {
        for g in guides {
            (g.data, g.serial) = (next(&mut self.data), next(&mut self.serial));
        }
    }
}

/// Turns the items into blocks, in the order they were numbered.
struct Writer<'a> {
    ids: Numbers,
    tables: &'a Tables,
    /// The number of the next transparency's fill; they come after the table's.
    fills: u32,
    /// The numbers the bitmaps got when they were first used.
    pictures: HashMap<usize, u32>,
    names: Vec<(String, u32)>,
    clips: Vec<Block>,
}

impl Writer<'_> {
    /// The blocks of items given in painting order: the frontmost comes first.
    fn items(&mut self, items: &[Item]) -> Vec<Block> {
        items.iter().rev().map(|i| self.item(i)).collect()
    }

    fn item(&mut self, i: &Item) -> Block {
        let named = !i.name.is_empty();
        let common = Common { guid: self.ids.guid(), boxes: i.boxes, number: named.then_some(i.number), data: (i.data != 0).then_some(i.data) };
        let mut args = vec![];
        if named {
            args.push((records::NAME, records::Bytes::new().wide(&i.name).done()));
            if i.data != 0 {
                self.names.push((i.name.clone(), i.data));
            }
        }
        if i.transparency > 0.0 {
            let serial = next(&mut self.ids.picture);
            args.push((records::TRANSPARENCY, records::transparency(serial, i.transparency.min(100.0), next(&mut self.fills), i.applies)));
        }
        if let Shape::Group(kids) = &i.shape {
            let kids = self.items(kids);
            return records::group(&common, args, kids);
        }
        if let Some(c) = &i.contents {
            args.push((records::CLIP, records::clip(c.number)));
        }
        args.push((records::SERIAL, records::number(i.serial)));
        args.push((records::OUTLINE, records::number(i.outline as u32 + 1)));
        args.push((records::FILL, records::number(i.fill as u32 + 1)));
        let (kind, geometry, m) = match &i.shape {
            Shape::Curve(path) => {
                let (pts, kinds) = points(path);
                (records::CURVE, records::curve(&pts, &kinds), Affine::IDENTITY)
            }
            Shape::Rectangle { w, h, corners, shape, m } => (records::RECTANGLE, records::rectangle(*w, *h, *corners, *shape), *m),
            Shape::Ellipse { w, h, arc, m } => (records::ELLIPSE, records::ellipse(*w, *h, *arc), *m),
            Shape::Picture { bitmap, w, h, m } => {
                let serial = *self.pictures.entry(*bitmap).or_insert_with(|| next(&mut self.ids.picture));
                let px = &self.tables.bitmaps[*bitmap - 1];
                (records::BITMAP, records::picture((*w, *h), (px.w, px.h), serial, *bitmap as u32), *m)
            }
            Shape::Group(_) => unreachable!(),
        };
        args.push((records::GEOMETRY, geometry));
        records::object(&common, kind, args, m)
    }

    /// The contents of the PowerClips among the items, in the order they were numbered.
    fn contents(&mut self, items: &[Item]) {
        for i in items.iter().rev() {
            if let Some(c) = &i.contents {
                let boxes = c.items.iter().map(|x| x.boxes).reduce(Boxes::union).unwrap_or(Boxes::EMPTY);
                let blocks = self.items(&c.items);
                let guid = self.ids.guid();
                self.clips.push(records::contents(c.number, i.number, &guid, boxes, blocks));
                self.contents(&c.items);
            }
            if let Shape::Group(kids) = &i.shape {
                self.contents(kids);
            }
        }
    }

    fn guides(&mut self, guides: &[GuideItem]) -> Vec<Block> {
        let mut v = vec![];
        for g in guides {
            let common = Common { guid: self.ids.guid(), boxes: g.line.boxes, number: None, data: Some(g.data) };
            v.push(records::guideline(&common, &g.line, g.serial, g.outline as u32 + 1, 1));
        }
        v
    }

    fn layer(&mut self, kind: u32, flags: u32, id: &Guid, name: Option<&str>, color: Color, objects: Vec<Block>) -> Block {
        let guid = self.ids.guid();
        records::layer(kind, flags, id, &guid, name, color, objects)
    }
}

/// A number that differs between drawings.
fn seed(pages: &[PageItems], master: &Master, tables: &Tables) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    fn items(list: &[Item], h: &mut DefaultHasher) {
        for i in list {
            (i.boxes.shape.0, i.boxes.drawn.0, i.fill, i.outline, i.transparency.to_bits(), &i.name).hash(h);
            i.contents.iter().for_each(|c| items(&c.items, h));
            if let Shape::Group(kids) = &i.shape {
                items(kids, h);
            }
        }
    }
    let mut h = DefaultHasher::new();
    for (width, height, layers) in pages.iter().map(|p| (p.width, p.height, &p.layers)).chain([(0, 0, &master.layers)]) {
        (width, height, layers.len()).hash(&mut h);
        for l in layers {
            l.name.hash(&mut h);
            items(&l.items, &mut h);
        }
    }
    tables.colors().for_each(|c| c.hash(&mut h));
    // (some rows of a picture tell it from others)
    tables.bitmaps.iter().for_each(|b| (0..b.h).step_by(16).for_each(|y| b.row(y).hash(&mut h)));
    h.finish()
}

/// How many of what the drawing has, for its properties (see [`package::About`]).
fn counts(pages: &[PageItems], master: &Master, tables: &Tables) -> BTreeMap<String, usize> {
    fn walk<'a>(items: &'a [Item], f: &mut dyn FnMut(&'a Item)) {
        for i in items {
            f(i);
            i.contents.iter().for_each(|c| walk(&c.items, f));
            if let Shape::Group(kids) = &i.shape {
                walk(kids, f);
            }
        }
    }
    let mut n: BTreeMap<String, usize> = BTreeMap::new();
    let mut add = |section: &str, name: &str, k: usize| *n.entry(format!("{section}/{name}")).or_default() += k;
    let mut most = 0;
    pages.iter().flat_map(|p| &p.layers).chain(&master.layers).for_each(|l| {
        walk(&l.items, &mut |i| {
            let kind = match &i.shape {
                Shape::Curve(path) => {
                    let nodes = path.elements().iter().filter(|e| !matches!(e, PathEl::ClosePath)).count();
                    most = most.max(nodes);
                    add("CurveInfo", "Nodes", nodes);
                    add("CurveInfo", "Subpaths", path.elements().iter().filter(|e| matches!(e, PathEl::MoveTo(_))).count());
                    "Curve"
                }
                Shape::Rectangle { .. } => "Rect",
                Shape::Ellipse { .. } => "Ellipse",
                Shape::Picture { .. } => "Bitmap",
                Shape::Group(_) => "Group",
            };
            add("Objects", kind, 1);
            add("Effects", "Transparency", (i.transparency > 0.0) as usize);
            add("Effects", "PowerClip", i.contents.is_some() as usize);
            if kind == "Group" {
                return;
            }
            add("Objects", "Total", 1);
            let model = |c: &Color| if c.cmyk.is_some() { "CMYK" } else { "RGB" };
            match i.fill.checked_sub(1).map(|k| &tables.fills[k]) {
                None => add("Fills", "None", 1),
                Some((CorelFill::Uniform(c), _)) => {
                    add("Fills", "Uniform", 1);
                    add("Fills", model(c), 1);
                }
                Some((CorelFill::Fountain(f, _), _)) => {
                    add("Fills", "Fountain", 1);
                    f.stops.iter().for_each(|(_, c)| add("Fills", model(c), 1));
                }
            }
            match i.outline.checked_sub(1).map(|k| &tables.outlines[k]) {
                None => add("Outlines", "None", 1),
                Some(p) => {
                    add("Outlines", if p.dash.is_empty() { "Solid" } else { "Dashed" }, 1);
                    add("Outlines", "BehindFill", p.behind_fill as usize);
                    add("Outlines", "ScalePen", p.scaled as usize);
                    add("Outlines", model(&p.color), 1);
                }
            }
        });
    });
    add("CurveInfo", "MaxNodes", most);
    add("Objects", "Guideline", master.guides.len() + pages.iter().map(|p| p.guides.len()).sum::<usize>());
    n
}

/// The color of the grid's and the Desktop's layer.
const GRID_COLOR: Color = Color::rgb(194, 194, 193);

/// The files of the drawing (see [`files`]).
fn write(doc: &Document, mut pages: Vec<PageItems>, mut master: Master, tables: &Tables, dpi: f64, previews: &[package::Preview]) -> Result<Vec<File>> {
    let mut ids = Numbers::new(seed(&pages, &master, tables));
    // in the order of the file: the contents of the PowerClips, the master page, the pages
    let layers = master.layers.iter_mut().rev().chain(pages.iter_mut().flat_map(|p| p.layers.iter_mut().rev()));
    layers.for_each(|l| ids.contents(&mut l.items));
    ids.guides(&mut master.guides);
    master.layers.iter_mut().rev().for_each(|l| ids.items(&mut l.items, true));
    for p in &mut pages {
        ids.guides(&mut p.guides);
        p.layers.iter_mut().rev().for_each(|l| ids.items(&mut l.items, true));
    }

    let mut w = Writer { ids, tables, fills: tables.fills.len() as u32 + 1, pictures: HashMap::new(), names: vec![], clips: vec![] };
    master.layers.iter().rev().chain(pages.iter().flat_map(|p| p.layers.iter().rev())).for_each(|l| w.contents(&l.items));

    // the master page: its layers show on every page, which names them by their identifiers
    let own: Vec<Guid> = master.layers.iter().map(|_| w.ids.guid()).collect();
    let [guides, desktop, grid] = [0; 3].map(|_| w.ids.guid());
    let shared = |w: &mut Writer, objects: Option<Vec<Block>>| {
        let name = |s: &'static str| objects.is_some().then_some(s);
        let (a, b, c) = (name("Guides"), name("Desktop"), name("Document Grid"));
        let g = w.layer(records::GUIDES_LAYER, records::MASTER, &guides, a, document::GUIDE_COLOR, objects.unwrap_or_default());
        let d = w.layer(records::DESKTOP_LAYER, records::MASTER, &desktop, b, records::BLACK_INK, vec![]);
        (vec![g, d], w.layer(records::GRID_LAYER, records::MASTER, &grid, c, GRID_COLOR, vec![]))
    };
    let around = |v: &mut dyn Iterator<Item = Boxes>| v.reduce(Boxes::union).unwrap_or(Boxes::EMPTY);
    let guide_objects = w.guides(&master.guides);
    let (mut layers, last) = shared(&mut w, Some(guide_objects));
    for (l, id) in master.layers.iter().zip(&own).rev() {
        let objects = w.items(&l.items);
        layers.push(w.layer(records::LAYER, records::MASTER | l.flags(), id, Some(&l.name), l.color, objects));
    }
    layers.push(last);
    let guid = w.ids.guid();
    let boxes = master.guides.iter().map(|g| g.line.boxes).chain(master.layers.iter().flat_map(|l| &l.items).map(|i| i.boxes));
    let boxes = around(&mut { boxes }).union(Boxes::EMPTY);
    let mut list = vec![records::page(&guid, boxes, layers, None)];
    for p in &pages {
        let (mut layers, last) = shared(&mut w, None);
        let id = w.ids.guid();
        let guide_objects = w.guides(&p.guides);
        layers.push(w.layer(records::GUIDES_LAYER, 0, &id, Some("Guides"), document::GUIDE_COLOR, guide_objects));
        for l in p.layers.iter().rev() {
            if let Some(k) = l.master {
                layers.push(w.layer(records::LAYER, records::MASTER | l.flags(), &own[k], None, l.color, vec![]));
                continue;
            }
            let (id, objects) = (w.ids.guid(), w.items(&l.items));
            layers.push(w.layer(records::LAYER, l.flags(), &id, Some(&l.name), l.color, objects));
        }
        layers.push(last);
        // the layers without objects have the empty box
        let boxes = around(&mut p.boxes().chain(p.guides.iter().map(|g| g.line.boxes))).union(Boxes::EMPTY);
        let guid = w.ids.guid();
        list.push(records::page(&guid, boxes, layers, Some((p.width, p.height))));
    }

    let first = &pages[0];
    let drawn = first.drawn(&master);
    let id = w.ids.guid();
    let palette = w.ids.guid();
    let guids = w.ids.sorted(w.fills as usize);
    let fills = guids.iter().enumerate().map(|(k, g)| match (k, tables.fills.get(k.wrapping_sub(1))) {
        (0, _) => records::no_fill(1, g),
        (_, Some((CorelFill::Uniform(c), over))) => records::uniform_fill(k as u32 + 1, g, *c, *over),
        (_, Some((CorelFill::Fountain(f, placed), over))) => records::fountain_fill(k as u32 + 1, g, f, *placed, *over),
        // those of the transparencies
        (_, None) => records::uniform_fill(k as u32 + 1, g, records::TRANSPARENCY_FILL, false),
    });
    let fills = fills.collect();
    let guids = w.ids.sorted(tables.outlines.len() + 1);
    let outlines = guids.iter().enumerate().map(|(k, g)| records::outline(k as u32 + 1, g, k.checked_sub(1).map(|k| &tables.outlines[k]))).collect();
    let about = package::About {
        id,
        width: first.width,
        height: first.height,
        pages: pages.len(),
        dpi: dpi.round() as u32,
        layers: pages.iter().flat_map(|p| &p.layers).filter(|l| l.master.is_none()).chain(&master.layers).map(|l| l.name.clone()).collect(),
        objects: w.names.iter().map(|(n, _)| n.clone()).collect(),
        colors: tables.colors().collect(),
        drawn: drawn.0,
        counts: counts(&pages, &master, tables),
        info: doc.info.clone(),
        settings: doc.settings.color.clone(),
    };
    let setup = document::Setup { width: first.width, height: first.height, dpi };
    list.insert(0, document::document(&setup, drawn, document::Tables { names: w.names, fills, outlines, clips: w.clips }));
    let bitmaps = tables.bitmaps.iter().enumerate().map(|(k, b)| records::bitmap(k as u32 + 1, b.w, b.h, |y| b.row(y), b.dpi));
    Ok(package::files(container::stream(bitmaps, list.into_iter())?, &about, &palette, previews))
}
