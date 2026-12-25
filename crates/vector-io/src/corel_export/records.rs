//! The records of a CorelDRAW X5 drawing. What each one holds was read from drawings that CorelDRAW
//! saved; the tests take such drawings apart and build every record again, byte for byte.
//!
//! Lengths are in file units, a 254000th of an inch, with y up and the center of the page at 0, 0.

use super::container::Block;
use super::Pen;
use crate::cmx_export::Fountain;
use kurbo::{Affine, Point, Rect};
use vector_core::color::Color;
use vector_core::style::{LineCap, LineJoin};

/// The version of most structures in a drawing of X5 (they are those of X3).
const STRUCTURE: u32 = 0x514;

/// Little-endian bytes, one value after the other.
#[derive(Clone, Default)]
pub(crate) struct Bytes(Vec<u8>);

impl Bytes {
    pub fn new() -> Bytes {
        Bytes::default()
    }
    pub fn u8(mut self, v: u8) -> Bytes {
        self.0.push(v);
        self
    }
    pub fn u16(mut self, v: u16) -> Bytes {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn u32(mut self, v: u32) -> Bytes {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn i16(mut self, v: i16) -> Bytes {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn i32(mut self, v: i32) -> Bytes {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn f64(mut self, v: f64) -> Bytes {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn raw(mut self, v: &[u8]) -> Bytes {
        self.0.extend(v);
        self
    }
    pub fn zeros(mut self, n: usize) -> Bytes {
        self.0.resize(self.0.len() + n, 0);
        self
    }
    /// UTF-16 with a zero at the end.
    pub fn wide(mut self, s: &str) -> Bytes {
        self.0.extend(s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        self
    }
    /// A property: its number, its length and its bytes.
    pub fn property(self, number: u32, bytes: Vec<u8>) -> Bytes {
        self.u32(number).u32(bytes.len() as u32).raw(&bytes)
    }
    /// The end of a list of properties.
    pub fn end(self) -> Vec<u8> {
        self.zeros(8).0
    }
    pub fn done(self) -> Vec<u8> {
        self.0
    }
}

pub(crate) fn number(v: u32) -> Vec<u8> {
    v.to_le_bytes().to_vec()
}

/// A globally unique identifier, as bytes.
pub(crate) type Guid = [u8; 16];

// ------------------------------------------------------------------------------------------
// Attributes, boxes, transforms, colors
// ------------------------------------------------------------------------------------------

/// Numbers of attributes.
pub(crate) const OUTLINE: u32 = 0x0a;
pub(crate) const FILL: u32 = 0x14;
pub(crate) const GEOMETRY: u32 = 0x1e;
pub(crate) const SERIAL: u32 = 0x64;
pub(crate) const NAME: u32 = 0x3e8;
pub(crate) const LAYER_COLOR: u32 = 0x7d0;
pub(crate) const CLIP_HOLDER: u32 = 0xdac;
pub(crate) const TRANSPARENCY: u32 = 0x1f40;
pub(crate) const CLIP: u32 = 0x1f45;
pub(crate) const GUIDE: u32 = 0x3e80;
pub(crate) const GUIDES: u32 = 0x3e81;
pub(crate) const PAGE_SIZE: u32 = 0x4aba;
pub(crate) const LAYER_ID: u32 = 0x9c72;

/// The attributes of an object, a layer or a page (`loda`): the table has their numbers in ascending
/// order, their bytes are the other way round.
pub(crate) fn attributes(kind: u32, mut args: Vec<(u32, Vec<u8>)>) -> Block {
    args.sort_by_key(|(n, _)| *n);
    let n = args.len() as u32;
    let (starts, numbers) = (20, 20 + 4 * (n + 1));
    let mut at = numbers + 4 * n;
    let mut table = Bytes::new();
    let mut data = Bytes::new();
    for (_, bytes) in args.iter().rev() {
        table = table.u32(at);
        at += bytes.len() as u32;
        data = data.raw(bytes);
    }
    let table = args.iter().fold(table.u32(at), |t, (n, _)| t.u32(*n));
    let head = Bytes::new().u32(at).u32(n).u32(starts).u32(numbers).u32(kind);
    Block::Data(*b"loda", head.raw(&table.done()).raw(&data.done()).done())
}

/// A box in file units: left, top, right, bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bounds(pub [i32; 4]);

impl Bounds {
    /// What an empty page or layer has.
    pub const EMPTY: Bounds = Bounds([-2, 2, 2, -2]);

    /// The whole units around the box of a shape whose y goes up; a level or an upright line gets two
    /// units on each side.
    pub fn of(r: Rect) -> Bounds {
        let v = |x: f64| x.clamp(i32::MIN as f64, i32::MAX as f64) as i32;
        let side = |lo: f64, hi: f64| {
            let (lo, hi) = ((lo + 1e-6).floor(), (hi - 1e-6).ceil());
            if lo >= hi { (v(lo - 2.0), v(lo + 2.0)) } else { (v(lo), v(hi)) }
        };
        let ((left, right), (bottom, top)) = (side(r.x0, r.x1), side(r.y0, r.y1));
        Bounds([left, top, right, bottom])
    }
    pub fn union(self, o: Bounds) -> Bounds {
        let ([a, b, c, d], [e, f, g, h]) = (self.0, o.0);
        Bounds([a.min(e), b.max(f), c.max(g), d.min(h)])
    }
    /// As a rectangle, y up.
    pub fn rect(self) -> Rect {
        let [left, top, right, bottom] = self.0.map(|v| v as f64);
        Rect::new(left, bottom, right, top)
    }
    pub fn bytes(self, out: Bytes) -> Bytes {
        self.0.iter().fold(out, |out, v| out.i32(*v))
    }
}

/// The box of a shape, then the box that also has its outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Boxes {
    pub shape: Bounds,
    pub drawn: Bounds,
}

impl Boxes {
    pub const EMPTY: Boxes = Boxes { shape: Bounds::EMPTY, drawn: Bounds::EMPTY };

    pub fn union(self, o: Boxes) -> Boxes {
        Boxes { shape: self.shape.union(o.shape), drawn: self.drawn.union(o.drawn) }
    }
    fn blocks(self) -> [Block; 2] {
        [Block::Data(*b"bbox", self.shape.bytes(Bytes::new()).done()), Block::Data(*b"obbx", self.drawn.bytes(self.shape.bytes(Bytes::new())).done())]
    }
}

/// A matrix row by row: x' = a x + c y + e, y' = b x + d y + f.
fn matrix(m: Affine, out: Bytes) -> Bytes {
    let [a, b, c, d, e, f] = m.as_coeffs();
    [a, c, e, b, d, f].iter().fold(out, |out, v| out.f64(*v))
}

/// An object's transform, from its own units to the page (`trfl`, a list for the effects that bend it).
pub(crate) fn transform(m: Affine) -> Block {
    let head = Bytes::new().u32(96).u32(1).u32(16).u32(0xffff).u32(24).u32(96).u32(STRUCTURE).u32(0).u16(8).zeros(6);
    Block::List(*b"trfl", vec![Block::Data(*b"trfd", matrix(m, head).zeros(8).done())])
}

/// A color: RGB or CMYK (inks in percent), with the palette it is from (5: none) and its name there.
pub(crate) fn color(c: Color) -> Vec<u8> {
    let (model, value) = match c.cmyk {
        Some(inks) => (2, inks.map(|i| i.min(100))),
        None => (5, [c.b, c.g, c.r, 0]),
    };
    Bytes::new().u8(1).u32(12).u16(model).u16(5).u32(0).raw(&value).u8(7).u32(16).zeros(16 + 5).done()
}

// ------------------------------------------------------------------------------------------
// Fills and transparency
// ------------------------------------------------------------------------------------------

/// A fill of the drawing's table (`filc`): its number, its identifier, its type and what that needs.
fn fill(id: u32, guid: &Guid, body: Vec<u8>) -> Block {
    let b = Bytes::new().u32(id).property(0x960, guid.to_vec()).property(STRUCTURE, body).end();
    Block::List(*b"filc", vec![Block::Data(*b"fild", b)])
}

pub(crate) fn no_fill(id: u32, guid: &Guid) -> Block {
    fill(id, guid, vec![0, 0])
}

/// Whether a fill or an outline prints over what is under it, then its halftone screen: 45 degrees, 60 lines
/// an inch.
fn screen(out: Bytes, overprint: bool) -> Bytes {
    out.u32(0).u32(overprint as u32).u32(45_000_000).u32(60)
}

pub(crate) fn uniform_fill(id: u32, guid: &Guid, c: Color, overprint: bool) -> Block {
    let what = screen(Bytes::new().raw(&color(c)), overprint).done();
    fill(id, guid, Bytes::new().u16(1).property(STRUCTURE, what).end())
}

/// The version that brought the second half of a fountain fill, X7.
const FREE_SCALING: u32 = 1700;

/// A fountain fill. Its angle belongs to the page; `placed` says the same as versions since X7 have it
/// (see [`placement`]).
pub(crate) fn fountain_fill(id: u32, guid: &Guid, f: &Fountain, placed: Affine, overprint: bool) -> Block {
    let n = f.stops.len();
    let millionths = (f.angle.rem_euclid(360.0) * 1e6).round() as i32;
    let pad = (50.0 * (1.0 - f.part)).round().clamp(0.0, 49.0) as i16;
    // no steps; more than two colors have a mode of their own; the middle of two colors
    let b = screen(Bytes::new().u16(f.kind + 1), overprint).i16(pad).i32(millionths).i32(f.cx.round() as i32).i32(f.cy.round() as i32);
    let b = b.u16(0).u16(if n > 2 { 3 } else { 0 }).u16(0).u16(50).u16(n as u16);
    let old = f.stops.iter().fold(b, |b, (at, c)| b.raw(&color(*c)).u16(*at)).done();
    let new = matrix(placed, Bytes::new().f64(f.cx / 100.0).f64(f.cy / 100.0)).zeros(16);
    // each color's opacity and midpoint
    let new = f.stops.iter().fold(new, |b, _| b.u8(255).u16(0).u16(50)).done();
    fill(id, guid, Bytes::new().u16(2).property(STRUCTURE, old).property(FREE_SCALING, new).end())
}

/// Where a fountain fill lies in the box (width, height) of its object. For a linear one this is the
/// transform of the box's unit square, both around their middle. The others only turn and shrink: up to X6
/// they are round or square on the page and reach the farthest corner.
pub(crate) fn placement(f: &Fountain, w: f64, h: f64) -> Affine {
    let (sin, cos) = f.angle.to_radians().sin_cos();
    let run = f.part * (w * cos.abs() + h * sin.abs());
    let (x, y) = if f.kind == 0 { (run / w, run / h) } else { (f.part, f.part) };
    let clean = |v: f64| if v.abs() < 1e-12 { 0.0 } else { v };
    Affine::new([cos * x, sin * y, -sin * x, cos * y, 0.0, 0.0].map(clean))
}

/// The attribute of a uniform transparency (percent): `serial` is the next of the numbers that
/// bitmaps and transparencies count together, `fill` a uniform fill of the table for it alone;
/// `applies` says what one sees through: 0 all, 1 the fill, 2 the outline.
pub(crate) fn transparency(serial: u32, percent: f64, fill: u32, applies: u8) -> Vec<u8> {
    let b = Bytes::new().u32(STRUCTURE).u32(0x75).u8(5).u32(serial).zeros(24 + 12 + 16).u32(u32::MAX);
    b.f64(percent).f64(100.0).u32(0).u32([2, 0, 1][applies as usize % 3]).zeros(20).u32(fill).zeros(8).done()
}

/// The color of the fill a transparency has.
pub(crate) const TRANSPARENCY_FILL: Color = Color::WHITE;

/// CorelDRAW's black: that of new layers, and of the outline that draws nothing.
pub(crate) const BLACK_INK: Color = Color { r: 34, g: 31, b: 32, a: 255, cmyk: Some([0, 0, 0, 100]) };

/// An outline of the drawing's table (`outl`); without a pen it draws nothing.
pub(crate) fn outline(id: u32, guid: &Guid, pen: Option<&Pen>) -> Block {
    const NONE: u16 = 1;
    const SOLID: u16 = 2;
    const DASHED: u16 = 4;
    const BEHIND_FILL: u16 = 0x10;
    const SCALED: u16 = 0x20;
    let nothing = Pen { width: 0, ..Pen::plain(BLACK_INK) };
    let (p, mut flags) = match pen {
        // the dashed line of guidelines has no dashes
        Some(p) if !p.dash.is_empty() || p.width == GUIDE_WIDTH => (p, DASHED),
        Some(p) => (p, SOLID),
        None => (&nothing, NONE),
    };
    if p.behind_fill {
        flags |= BEHIND_FILL;
    }
    if p.scaled {
        flags |= SCALED;
    }
    let cap = match p.cap {
        LineCap::Butt => 0,
        LineCap::Round => 1,
        LineCap::Square => 2,
    };
    let join = match p.join {
        LineJoin::Miter => 0,
        LineJoin::Round => 1,
        LineJoin::Bevel => 2,
    };
    let c = color(p.color);
    let n = p.dash.len().min(10);
    let dashes = |i: usize| p.dash.get(i).copied().unwrap_or(0);
    let body = matrix(Affine::IDENTITY, Bytes::new().u16(flags).u16(cap).u16(join).i32(p.width).u16(p.nib.0).i32(p.nib.1));
    let body = screen(body.raw(&c[5..17]), p.overprint).u16(n as u16);
    // the arrowheads at the start and at the end: none
    let body = (0..10).fold(body, |b, i| b.u16(dashes(i))).u32(0).u32(0).zeros(8).done();
    let mut b = Bytes::new().u32(id).property(0x0b, guid.to_vec());
    if flags & DASHED != 0 {
        b = b.property(5, (0..11).fold(Bytes::new().u32(n as u32), |b, i| b.u32(if i < 10 { dashes(i) as u32 } else { 0 })).done());
    }
    Block::Data(*b"outl", b.property(3, p.miter.to_le_bytes().to_vec()).property(2, c).property(1, body).end())
}

/// The width of the line of guidelines, which stays that thin at every zoom.
pub(crate) const GUIDE_WIDTH: i32 = 1;

// ------------------------------------------------------------------------------------------
// Objects
// ------------------------------------------------------------------------------------------

/// Flags of an object.
const OBJECT: u32 = 0x0800_0200;
const GROUP: u32 = 0x1000_0000;
/// The contents of a PowerClip.
const CONTENTS: u32 = 0x1080_0800;
/// It has a number others can call it by.
const NUMBERED: u32 = 0x80;
const TRANSPARENT: u32 = 0x0008_0000;
const CONTAINER: u32 = 0x0010_0000;

/// What every object, group and list of contents has.
#[derive(Clone, Debug)]
pub(crate) struct Common {
    pub guid: Guid,
    pub boxes: Boxes,
    /// The number others call it by: objects with a name, the holders of a PowerClip.
    pub number: Option<u32>,
    /// The number of its data (Object Data Manager), its own in the whole drawing; the contents of a
    /// PowerClip have none.
    pub data: Option<u32>,
}

/// The kind of a shape (the word at the head of its attributes).
pub(crate) const RECTANGLE: u32 = 1;
pub(crate) const ELLIPSE: u32 = 2;
pub(crate) const CURVE: u32 = 3;
pub(crate) const BITMAP: u32 = 5;
const GUIDELINE: u32 = 0x16;

fn head(c: &Common, flags: u32) -> Vec<Block> {
    let mut b = vec![];
    if let Some(n) = c.number {
        b.push(Block::Data(*b"spnd", number(n)));
    }
    let numbered = if c.number.is_some() { NUMBERED } else { 0 };
    b.push(Block::Data(*b"flgs", number(flags | numbered)));
    b.push(Block::Data(*b"spid", c.guid.to_vec()));
    b.extend(c.boxes.blocks());
    b.extend(c.data.map(|n| Block::Data(*b"usdn", number(n))));
    b
}

/// A shape or a bitmap (`obj `): `args` are its attributes, `m` its transform.
pub(crate) fn object(c: &Common, kind: u32, args: Vec<(u32, Vec<u8>)>, m: Affine) -> Block {
    let has = |n: u32| args.iter().any(|(k, _)| *k == n);
    let (transparent, container) = (has(TRANSPARENCY), has(CLIP));
    let flags = OBJECT | if transparent { TRANSPARENT } else { 0 } | if container { CONTAINER } else { 0 };
    let own = |id: [u8; 4]| Block::Data(id, matrix(Affine::IDENTITY, Bytes::new()).done());
    // the transforms of the fill and of the transparency
    let mut lgob = vec![attributes(kind, args), own(*b"ftil")];
    if transparent {
        lgob.push(own(*b"ttil"));
    }
    lgob.push(transform(m));
    let mut b = head(c, flags);
    b.push(Block::List(*b"lgob", lgob));
    Block::List(*b"obj ", b)
}

/// A group (`grp `) of objects, the frontmost first.
pub(crate) fn group(c: &Common, args: Vec<(u32, Vec<u8>)>, objects: Vec<Block>) -> Block {
    let mut b = head(c, GROUP);
    b.push(Block::List(*b"lgob", vec![attributes(0, args)]));
    b.extend(objects);
    Block::List(*b"grp ", b)
}

/// The contents of a PowerClip: a group numbered `number` in the list `clpt`, for the object numbered
/// `holder`; its objects are in page units, the frontmost first.
pub(crate) fn contents(number_: u32, holder: u32, guid: &Guid, boxes: Boxes, objects: Vec<Block>) -> Block {
    let mut b = vec![Block::Data(*b"spnd", number(number_)), Block::Data(*b"flgs", number(CONTENTS)), Block::Data(*b"spid", guid.to_vec())];
    b.extend(boxes.blocks());
    b.push(Block::List(*b"lgob", vec![attributes(0, vec![(CLIP_HOLDER, number(holder))])]));
    b.extend(objects);
    Block::List(*b"grp ", b)
}

/// The attribute of an object that holds a PowerClip: the number of its contents.
pub(crate) fn clip(contents: u32) -> Vec<u8> {
    Bytes::new().u32(contents).u32(1).u32(0).u32(1).done()
}

/// A rectangle's geometry: its size from the corner at 0, 0 (a negative height goes down), the sizes of
/// its corners (at w, 0; at w, h; at 0, h; at 0, 0) and their shape (0 round, 1 scalloped, 2 chamfered).
pub(crate) fn rectangle(w: f64, h: f64, corners: [f64; 4], shape: u8) -> Vec<u8> {
    let b = Bytes::new().f64(w).f64(h).f64(1.0).f64(1.0);
    corners.iter().fold(b, |b, r| b.u8((*r != 0.0) as u8).zeros(7).f64(*r).u8(if *r != 0.0 { shape } else { 0 }).zeros(7)).done()
}

/// An ellipse's geometry: its size from the corner at 0, 0, and the angles (degrees) of an arc or a
/// pie.
pub(crate) fn ellipse(w: i32, h: i32, arc: Option<(f64, f64, bool)>) -> Vec<u8> {
    let millionths = |a: f64| (a.rem_euclid(360.0) * 1e6).round() as i32;
    let (from, to, pie) = arc.unwrap_or((270.0, 270.0, false));
    Bytes::new().i32(w).i32(h).i32(millionths(from)).i32(millionths(to)).u32(if pie { u32::MAX } else { 0 }).done()
}

/// A curve's geometry: its points and what each is (see `cmx_export::points`).
pub(crate) fn curve(points: &[(i32, i32)], kinds: &[u8]) -> Vec<u8> {
    let b = Bytes::new().u32(points.len() as u32);
    points.iter().fold(b, |b, (x, y)| b.i32(*x).i32(*y)).raw(kinds).zeros(8).done()
}

// ------------------------------------------------------------------------------------------
// Bitmaps
// ------------------------------------------------------------------------------------------

/// Rows of bytes, the lowest first, each filled up to four bytes.
fn raster(model: u32, bits: u32, w: u32, h: u32, per_km: u32, row: impl Fn(u32, &mut Vec<u8>)) -> Vec<u8> {
    let stride = (w as usize * bits as usize).div_ceil(32) * 4;
    let mut px = Vec::with_capacity(stride * h as usize);
    for y in (0..h).rev() {
        let end = px.len() + stride;
        row(y, &mut px);
        px.resize(end, 0);
    }
    let size = px.len() as u32;
    let b = Bytes::new().raw(b"RI").u32(0x4e + size).u32(0).u32(0x4e);
    let b = b.u32(model).u32(1).u32(w).u32(h).u32(1).u32(bits).u32(stride as u32).u32(size).u32(0).u32(per_km).u32(per_km).u32(0).u32(0x40).zeros(12);
    b.raw(&px).done()
}

/// A bitmap of the drawing's list (`bmp `), number `id`: `row` has the pixels (RGBA) of each row, counted from the
/// top, `dpi` says how close they are. The opacity goes into a mask when it isn't whole everywhere.
pub(crate) fn bitmap<'a>(id: u32, w: u32, h: u32, row: impl Fn(u32) -> &'a [u8], dpi: f64) -> Block {
    let per_km = (dpi / 25.4 * 1e6 + 1e-6) as u32;
    let row = |y: u32| row(y).chunks_exact(4);
    let picture = raster(1, 24, w, h, per_km, |y, out| row(y).for_each(|p| out.extend(if p[3] == 0 { [0; 3] } else { [p[2], p[1], p[0]] })));
    let mask = if (0..h).all(|y| row(y).all(|p| p[3] == 255)) { vec![] } else { raster(0x63, 8, w, h, 0, |y, out| out.extend(row(y).map(|p| p[3]))) };
    let at = if mask.is_empty() { 0 } else { 0x20 + picture.len() as u32 };
    let b = Bytes::new().u32(id).u32(1).raw(b"UI\0\0").u32(0x20 + (picture.len() + mask.len()) as u32).u32(0).u32(0x20).u32(at).u32(0).u32(2).u32(0xff);
    Block::Data(*b"bmp ", b.raw(&picture).raw(&mask).done())
}

/// The geometry of a bitmap object: its size in file units (its lower left corner is at 0, 0) and in
/// pixels, `serial` (see [`transparency`]) and the bitmap's number. The curve that crops it goes around all
/// of it.
pub(crate) fn picture(size: (i32, i32), px: (u32, u32), serial: u32, bitmap: u32) -> Vec<u8> {
    let (w, h) = size;
    let b = Bytes::new().i32(0).i32(h).i32(w).i32(0).i32(0).i32(h).i32(w).i32(0);
    let b = b.u16(2).u16(24).u32(px.0).u32(px.1).u32(serial).u32(bitmap).zeros(8).i32(-1).zeros(8).u16(5).u16(0);
    let around = [(0, h), (w, h), (w, 0), (0, 0), (0, h)];
    around.iter().fold(b, |b, (x, y)| b.i32(*x).i32(*y)).raw(&[0x0c, 0x44, 0x44, 0x44, 0x48]).zeros(4).done()
}

// ------------------------------------------------------------------------------------------
// Pages, layers, guidelines
// ------------------------------------------------------------------------------------------

/// Kinds of layers.
pub(crate) const LAYER: u32 = 0;
pub(crate) const GUIDES_LAYER: u32 = 0x0c;
pub(crate) const DESKTOP_LAYER: u32 = 0x11;
pub(crate) const GRID_LAYER: u32 = 0x0b;

/// Flags of layers.
pub(crate) const MASTER: u32 = 0x1_0000;
pub(crate) const HIDDEN: u32 = 0x140;
pub(crate) const NOT_PRINTED: u32 = 0x08;
pub(crate) const LOCKED: u32 = 0x10;

/// A layer (`layr`): `id` is the same on every page for a layer of the master page, `objects` are the
/// frontmost first.
pub(crate) fn layer(kind: u32, flags: u32, id: &Guid, guid: &Guid, name: Option<&str>, c: Color, objects: Vec<Block>) -> Block {
    let usual = match kind {
        GUIDES_LAYER => 0x9800_000a,
        DESKTOP_LAYER => 0x9800_0008,
        GRID_LAYER => 0x9800_011a,
        _ => 0x9800_0000,
    };
    let mut args = vec![(LAYER_ID, id.to_vec()), (LAYER_COLOR, color(c))];
    if kind == GUIDES_LAYER {
        args.push((GUIDES, number(2)));
    }
    if let Some(name) = name {
        args.push((NAME, Bytes::new().wide(name).done()));
    }
    let mut b = vec![Block::Data(*b"flgs", number(usual | flags)), Block::Data(*b"spid", guid.to_vec()), Block::List(*b"lgob", vec![attributes(kind, args)])];
    b.extend(objects);
    Block::List(*b"layr", b)
}

/// The size of the pages that don't state one.
pub(crate) const LETTER: (i32, i32) = (2_159_000, 2_794_000);

/// A page, or the master page; `size` is given for real pages.
pub(crate) fn page(guid: &Guid, boxes: Boxes, layers: Vec<Block>, size: Option<(i32, i32)>) -> Block {
    let own = size.filter(|s| *s != LETTER);
    let flags: u32 = match (size, own) {
        (None, _) => 0x9001_0040,
        (_, None) => 0x9000_0040,
        _ => 0x9000_0000,
    };
    let mut b = vec![Block::Data(*b"flgs", number(flags)), Block::Data(*b"spid", guid.to_vec())];
    b.extend(boxes.blocks());
    b.push(Block::List(*b"gobj", layers));
    if let Some((w, h)) = own {
        let size = Bytes::new().i32(w).i32(h).u32(paper(w, h)).u32((w >= h) as u32).done();
        b.push(Block::List(*b"lgob", vec![attributes(0, vec![(PAGE_SIZE, size)])]));
    }
    Block::List(*b"page", b)
}

/// The number of a paper size (0: custom).
pub(crate) fn paper(w: i32, h: i32) -> u32 {
    let near = |a: i32, b: i32| (a - b).abs() <= 254;
    let (w, h) = (w.min(h), w.max(h));
    match (w, h) {
        _ if near(w, 2_159_000) && near(h, 2_794_000) => 3,
        _ if near(w, 2_100_000) && near(h, 2_970_000) => 15,
        _ => 0,
    }
}

/// How far guidelines go: 900 inches each way.
const FAR: f64 = 228_600_000.0;

/// Where a guideline lies.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    /// Millionths of a degree, counterclockwise.
    angle: i32,
    /// Three points on it.
    points: [(i32, i32); 3],
    pub boxes: Boxes,
}

impl Line {
    /// The line at an angle (degrees, counterclockwise from level) through a point (file units).
    pub fn new(angle: f64, p: Point) -> Line {
        let turn = angle.rem_euclid(180.0);
        let on = |x: f64, y: f64| (x.round() as i32, y.round() as i32);
        let thin = |x: f64, y: f64, pad: f64| Bounds::of(if turn == 0.0 { Rect::new(-FAR, y - pad, FAR, y + pad) } else { Rect::new(x - pad, -FAR, x + pad, FAR) });
        if turn == 0.0 || turn == 90.0 {
            let (x, y) = (p.x.round(), p.y.round());
            let boxes = Boxes { shape: thin(x, y, 2.0), drawn: thin(x, y, 1.0) };
            return if turn == 0.0 {
                Line { angle: 0, points: [on(-FAR / 2.0, y), on(FAR / 2.0, y), on(FAR, y)], boxes }
            } else {
                Line { angle: 270_000_000, points: [on(x, FAR / 2.0), on(x, -FAR / 2.0), (0, 0)], boxes }
            };
        }
        // a slanted one is cut at the sides it reaches first
        let slope = turn.to_radians().tan();
        let shallow = slope.abs() <= 1.0;
        let at = |t: f64| if shallow { Point::new(t, p.y + (t - p.x) * slope) } else { Point::new(p.x + (t - p.y) / slope, t) };
        let b = Bounds::of(Rect::from_points(at(-FAR), at(FAR)));
        Line { angle: (turn * 1e6).round() as i32, points: [-FAR / 2.0, FAR / 2.0, FAR].map(|t| on(at(t).x, at(t).y)), boxes: Boxes { shape: b, drawn: b } }
    }
}

/// A guideline: `serial` is as for objects, `outline` its line, `fill` draws nothing.
pub(crate) fn guideline(c: &Common, line: &Line, serial: u32, outline: u32, fill: u32) -> Block {
    let place = line.points.iter().fold(Bytes::new().zeros(12).i32(line.angle), |b, (x, y)| b.i32(*x).i32(*y)).done();
    let args = vec![(OUTLINE, number(outline)), (FILL, number(fill)), (GEOMETRY, vec![0; 12]), (SERIAL, number(serial)), (GUIDE, place), (0x9ce0, number(2))];
    object(c, GUIDELINE, args, Affine::IDENTITY)
}
