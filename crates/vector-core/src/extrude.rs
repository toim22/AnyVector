//! The extrusion of an object (Effects ▸ Extrude): its vanishing point and depth, its faces as
//! they are drawn, exported and clicked, and separating them from the object.
//!
//! The far face is the outline of the object again, smaller, larger or as large, and moved away.
//! Between the two every smooth stretch of the outline that is turned one way makes one side.
//! Their edges run toward the vanishing point, or beside each other in the parallel types.

use crate::color::Color;
use crate::document::Document;
use crate::geom;
use crate::object::{blend_steps, ExtrudeEffect, ObjId, ObjKind, Object};
use crate::offset::{Corner, Silhouette};
use crate::perspective::Projective;
use crate::style::{Fill, Gradient, LineJoin, Outline, Style};
use kurbo::{Affine, BezPath, CubicBez, Line, ParamCurve, ParamCurveArclen, ParamCurveArea, ParamCurveDeriv, PathEl, PathSeg, Point, Rect, Shape, Vec2};
use std::cell::RefCell;
use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap};

/// The depth of a new extrusion, in percent (see [`ExtrudeEffect::percent`]).
pub const DEPTH: f64 = 20.0;

impl ExtrudeEffect {
    /// A new extrusion of an object, from its box toward a point: in the color of the object's
    /// fill, which it follows.
    pub fn toward(o: &Object, bb: Rect, vanishing_point: Point) -> ExtrudeEffect {
        // the colors to start from when another color mode is chosen
        let color = parts_of(o).iter().find_map(|p| p.fill).unwrap_or(Color::rgb(0x80, 0x80, 0x80));
        let shade = Color::rgb((color.r as f64 * 0.45) as u8, (color.g as f64 * 0.45) as u8, (color.b as f64 * 0.45) as u8);
        let mut e = ExtrudeEffect { color, shade, color_mode: 0, scale: Some(1.0 - DEPTH / 100.0), ..Default::default() };
        e.set_vanishing_point(bb, vanishing_point);
        e
    }

    /// Does it come toward the viewer, over the object (the front types)?
    pub fn in_front(&self) -> bool {
        matches!(self.kind, 1 | 3 | 5)
    }

    /// The size of the far face against the object.
    pub fn far_size(&self) -> f64 {
        self.scale.unwrap_or(match self.kind {
            0 | 1 => 0.7,
            2 | 3 => 1.4,
            _ => 1.0,
        })
    }

    /// Is the far face as large as the object? Then no vanishing point draws the edges together,
    /// and the far face itself is placed.
    pub fn is_parallel(&self) -> bool {
        (self.far_size() - 1.0).abs() < 1e-6
    }

    /// The part of the way to the vanishing point that the far face is moved by (below 0: away
    /// from it, in the big types).
    fn part(&self) -> f64 {
        if self.is_parallel() {
            1.0
        } else {
            1.0 - self.far_size()
        }
    }

    /// The depth: how far it reaches toward the vanishing point (away from it, in the big
    /// types), in percent. A parallel one has none.
    pub fn percent(&self) -> Option<f64> {
        (!self.is_parallel()).then(|| self.part().abs() * 100.0)
    }

    /// Makes it longer or shorter; the vanishing point stays.
    pub fn set_percent(&mut self, bb: Rect, percent: f64) {
        if !self.is_parallel() {
            let vp = self.vanishing_point(bb);
            self.scale = Some(1.0 - self.part().signum() * percent.clamp(1.0, 99.0) / 100.0);
            self.set_vanishing_point(bb, vp);
        }
    }

    /// Changes the type; the vanishing point and the depth stay.
    pub fn set_kind(&mut self, bb: Rect, kind: u8) {
        let (vp, depth) = (self.vanishing_point(bb), self.percent().unwrap_or(DEPTH).clamp(1.0, 99.0) / 100.0);
        self.kind = kind;
        self.scale = Some(match kind {
            0 | 1 => 1.0 - depth,
            2 | 3 => 1.0 + depth,
            _ => 1.0,
        });
        self.set_vanishing_point(bb, vp);
    }

    /// Turns it further, by degrees around the axes across the page, up it and toward the viewer.
    pub fn turn(&mut self, by: [f64; 3]) {
        for (a, by) in self.rotation.iter_mut().zip(by) {
            *a = (*a + by + 180.0).rem_euclid(360.0) - 180.0;
        }
    }

    /// How the far face of an object with this box is moved: the depth turned around the view
    /// axis and foreshortened around the other two.
    fn shift(&self, bb: Rect) -> Vec2 {
        let [rx, ry, rz] = self.rotation;
        let (sz, cz) = rz.to_radians().sin_cos();
        let d = Vec2::new(self.depth.x * cz - self.depth.y * sz, self.depth.x * sz + self.depth.y * cz);
        let d = Vec2::new(d.x * ry.to_radians().cos() + bb.width() * 0.5 * ry.to_radians().sin(), d.y * rx.to_radians().cos() + bb.height() * 0.5 * rx.to_radians().sin());
        if self.in_front() {
            -d
        } else {
            d
        }
    }

    /// Where the outline of an object with this box is on the far face: the back, or the front
    /// of the front types.
    pub fn far(&self, bb: Rect) -> Affine {
        let c = bb.center();
        Affine::translate(self.shift(bb)) * Affine::translate(c.to_vec2()) * Affine::scale(self.far_size()) * Affine::translate(-c.to_vec2())
    }

    /// The point the edges run toward; of a parallel extrusion the center of the far face.
    pub fn vanishing_point(&self, bb: Rect) -> Point {
        bb.center() + self.shift(bb) / self.part()
    }

    /// Moves the vanishing point. The depth, the type and the rotation stay.
    pub fn set_vanishing_point(&mut self, bb: Rect, p: Point) {
        let d = (p - bb.center()) * if self.in_front() { -self.part() } else { self.part() };
        let [rx, ry, rz] = self.rotation.map(f64::to_radians);
        let (sz, cz) = rz.sin_cos();
        let now = Vec2::new(self.depth.x * cz - self.depth.y * sz, self.depth.x * sz + self.depth.y * cz);
        // seen edge-on, no shift goes that way: it stays as it is
        let x = if ry.cos().abs() > 0.05 { (d.x - bb.width() * 0.5 * ry.sin()) / ry.cos() } else { now.x };
        let y = if rx.cos().abs() > 0.05 { (d.y - bb.height() * 0.5 * rx.sin()) / rx.cos() } else { now.y };
        self.depth = Vec2::new(x * cz + y * sz, y * cz - x * sz);
    }

    /// Where the depth is on the way to the vanishing point: the slider of the handles.
    pub fn slider(&self, bb: Rect) -> Option<Point> {
        (!self.is_parallel()).then(|| bb.center() + self.shift(bb) * self.part().signum())
    }

    /// The depth with the slider nearest to a point.
    pub fn percent_at(&self, bb: Rect, p: Point) -> Option<f64> {
        let way = self.vanishing_point(bb) - bb.center();
        (!self.is_parallel() && way.hypot() > 1e-9).then(|| (p - bb.center()).dot(way) / way.hypot2() * 100.0)
    }
}

/// Can an object have an extrusion? A lens and a symbol can't.
pub fn fits(o: &Object) -> bool {
    o.effects.lens.is_none() && !matches!(o.kind, ObjKind::Symbol(_))
}

/// The extrusion of an object that is drawn: not the one an older version, which did not draw it,
/// stored for a group (it has no size).
pub fn drawn(o: &Object) -> Option<&ExtrudeEffect> {
    let e = o.effects.extrude.as_ref()?;
    let unseen = matches!(o.kind, ObjKind::Group(_) | ObjKind::PowerClip { .. } | ObjKind::Blend(_)) && e.scale.is_none();
    (!unseen && fits(o)).then_some(e)
}

/// Changes the extrusion of an object, given the box it starts from.
pub fn edit(o: &mut Object, f: impl FnOnce(&mut ExtrudeEffect, Rect)) {
    let bb = base_box(o);
    if let (Some(e), Some(bb)) = (&mut o.effects.extrude, bb) {
        f(e, bb);
    }
}

/// Gives an object the extrusion of another one, or of a preset. Stored with its size, it is drawn
/// on a group too (see [`drawn`]).
pub fn put(o: &mut Object, e: &ExtrudeEffect) {
    o.effects.extrude = Some(ExtrudeEffect { scale: Some(e.far_size()), ..e.clone() });
}

/// The object whose extrusion this one is seen with: a PowerClip's is its frame's, unless an
/// older version gave it one of its own.
fn holder(o: &Object) -> &Object {
    match &o.kind {
        ObjKind::PowerClip { frame, .. } if o.effects.extrude.is_none() => holder(frame),
        _ => o,
    }
}

/// The extrusion of a PowerClip's frame in two: what lies under the contents, and what lies over
/// them, where the frame is drawn without its fill (a front one, and the bevel).
pub(crate) fn halves(frame: &Object) -> (Option<ExtrudeEffect>, Option<ExtrudeEffect>) {
    let Some(e) = drawn(frame) else { return (None, None) };
    let mut over = e.clone();
    let fill = frame.style.fill.main_color();
    over.bevel_color = if e.bevel_fill { Some(e.color) } else { e.bevel_color.or(fill) };
    over.bevel_fill = false;
    if e.color_mode == 0 {
        over.color = fill.unwrap_or(e.color);
    }
    if e.in_front() {
        return (None, Some(over));
    }
    over.bevel_only = true;
    (Some(ExtrudeEffect { bevel: None, line: line_of(frame), ..e.clone() }), e.bevel.is_some().then_some(over))
}

/// What gets faces of its own: the object, each object in a group, the letters of one color.
struct Part {
    path: BezPath,
    even_odd: bool,
    fill: Option<Color>,
    /// The outline: the sides are drawn with it too.
    line: Option<(Color, f64)>,
    miter: f64,
    /// Nothing behind it is seen through it.
    solid: bool,
    /// The box of its object.
    bb: Rect,
}

/// The outline as the sides are drawn with it.
fn line_of(o: &Object) -> Option<(Color, f64)> {
    let line = &o.style.outline;
    line.color.filter(|_| line.width > 0.0).map(|c| (c, line.width.min(2.0)))
}

fn parts(o: &Object, out: &mut Vec<Part>) {
    let mut add = |path: BezPath, fill: Option<Color>, bb: Rect| {
        if !path.elements().is_empty() {
            // glyphs may overlap: text is never filled even-odd
            let even_odd = o.style.even_odd && !matches!(o.kind, ObjKind::Text(_));
            let solid = o.is_closed_shape() && fill.is_some();
            out.push(Part { path, even_odd, fill, line: line_of(o), miter: o.style.outline.miter_limit.max(1.0), solid, bb });
        }
    };
    match &o.kind {
        ObjKind::Group(c) => c.iter().filter(|x| x.visible).for_each(|x| parts(x, out)),
        ObjKind::PowerClip { frame, .. } => parts(frame, out),
        // (without the path it runs along, which lies under the rest)
        ObjKind::Blend(b) => b.stacked(&blend_steps(b, || 0)).into_iter().skip(b.path.is_some() as usize).for_each(|x| parts(x, out)),
        ObjKind::Text(t) => {
            let bb = o.world_path().bounding_box();
            for (color, letters) in crate::text::layout_shared(t).colored_paths() {
                add(o.apply_warps(o.transform * letters), color.or(o.style.fill.main_color()), bb);
            }
        }
        _ => {
            let path = o.world_path();
            let bb = path.bounding_box();
            add(path, o.style.fill.main_color(), bb);
        }
    }
}

fn parts_of(o: &Object) -> Vec<Part> {
    let mut v = vec![];
    parts(o, &mut v);
    v
}

fn box_of(parts: &[Part]) -> Option<Rect> {
    parts.iter().map(|p| p.path.bounding_box()).reduce(|a, b| a.union(b))
}

/// The box an extrusion of the object starts from: the one of its outline as it is drawn.
pub fn base_box(o: &Object) -> Option<Rect> {
    box_of(&parts_of(o))
}

/// What a face is painted with.
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Solid(Color),
    /// From the first color at the first point to the second one at the second point.
    Fade([(Point, Color); 2]),
}

/// A face of an extrusion as it is drawn.
#[derive(Clone, Debug)]
pub struct Face {
    /// Its areas: a side round a curve has one for every shade.
    pub fill: Vec<(BezPath, Paint)>,
    pub even_odd: bool,
    /// Painted a little past its edges too ([`SEAM`]), so that no gap shows to the next one: a
    /// side without a line that covers it.
    pub seam: bool,
    /// The line around it, with the color and width.
    pub line: Option<(BezPath, Color, f64)>,
}

/// The width of the line around the areas of sides, in their own paint.
pub const SEAM: f64 = 0.6;

/// The faces of an extrusion in drawing order: those behind the object and those over it.
#[derive(Clone, Debug, Default)]
pub struct Faces {
    pub behind: Vec<Face>,
    pub front: Vec<Face>,
}

/// The faces of an object's extrusion; none when it has none that is drawn.
pub fn faces(o: &Object) -> Faces {
    faces_of(o, |_, _| true, |_| true)
}

/// Its faces: the sides and the ends (the back or the front of every part) that are asked for.
fn faces_of(o: &Object, side: impl Fn(&Side, &Part) -> bool, end: impl Fn(&Part) -> bool) -> Faces {
    let mut all = Faces::default();
    let Some(e) = drawn(o) else { return all };
    let parts = parts_of(o);
    let Some(bb) = box_of(&parts) else { return all };
    let far = e.far(bb);
    if !e.bevel_only {
        let line = |p: &Part, path: BezPath| e.line.or(p.line).map(|(c, w)| (path, c, w));
        let ends = parts.iter().filter(|p| end(p)).map(|p| {
            let path = far * p.path.clone();
            // (the back lies behind the sides, and their lines)
            let line = if e.in_front() { line(p, path.clone()) } else { None };
            Face { fill: vec![(path, Paint::Solid(far_color(e, p)))], even_odd: p.even_odd, seam: false, line }
        });
        let sides = sides(e, &parts, bb).into_iter().filter(|s| side(s, &parts[s.part])).map(|s| {
            let line = line(&parts[s.part], band(&s.segs, far, s.ring));
            Face { fill: s.areas(e, &parts[s.part], far), even_odd: false, seam: !line.as_ref().is_some_and(|l| l.1.a == 255 && l.2 >= 0.5), line }
        });
        if e.in_front() {
            all.front = sides.chain(ends).collect();
        } else {
            all.behind = ends.chain(sides).collect();
        }
    }
    all.front.extend(parts.iter().filter_map(|p| Some(Face { fill: bevel(e, p)?, even_odd: true, seam: false, line: None })));
    all
}

/// The box of an object's extrusion as it is drawn, the object's own outline with it.
pub fn reach(o: &Object) -> Option<Rect> {
    let e = drawn(o)?;
    let bb = base_box(o)?;
    // (the lines around the sides are at most 2 points wide)
    Some(if e.bevel_only { bb } else { bb.union(e.far(bb).transform_rect_bbox(bb)).inflate(1.0, 1.0) })
}

/// Is a point on the extrusion of an object?
pub fn hit(o: &Object, p: Point, tol: f64) -> bool {
    let o = holder(o);
    if !reach(o).is_some_and(|r| r.inflate(tol, tol).contains(p)) {
        return false;
    }
    let f = faces(o);
    let found = f.behind.iter().chain(&f.front).any(|f| f.fill.iter().any(|a| geom::contains(&a.0, p, f.even_odd)));
    found
}

/// Is a light on? With every light off the sides are not lit, as in CorelDRAW: one color, or the
/// shading from the extrusion's color at the object to the shade color at the far end.
fn is_lit(e: &ExtrudeEffect) -> bool {
    e.lights.iter().any(|l| l.0 < 27)
}

/// The color a part's faces start from: the object's, or the extrusion's.
fn base_color(e: &ExtrudeEffect, p: &Part) -> Color {
    match e.color_mode {
        0 => p.fill.unwrap_or(e.color),
        _ => e.color,
    }
}

/// The color of the far face (the back, or the front of a front extrusion): the shade color when
/// shaded, the extrusion's or object's color otherwise (darkened under lights).
fn far_color(e: &ExtrudeEffect, p: &Part) -> Color {
    match e.color_mode {
        1 => e.color,
        0 if is_lit(e) => Color::mix(Color::BLACK, base_color(e, p), 0.55),
        0 => base_color(e, p),
        _ => e.shade,
    }
}

/// The extrusion's light: direction (toward the light) and intensity factor.
fn light(e: &ExtrudeEffect) -> (Vec2, f64) {
    if !is_lit(e) {
        return (Vec2::new(-0.6, -0.8), 1.0);
    }
    let mut dir = Vec2::ZERO;
    let mut total = 0.0;
    for (pos, intensity) in e.lights.iter().filter(|l| l.0 < 27) {
        // where the lines of the light cube cross: layer × 9 + row × 3 + column
        let gx = (*pos % 3) as f64 - 1.0;
        let gy = ((*pos % 9) / 3) as f64 - 1.0;
        let k = intensity / 100.0;
        dir += Vec2::new(gx, gy) * k;
        total += k;
    }
    let n = if dir.hypot() > 1e-6 { dir.normalize() } else { Vec2::new(-0.6, -0.8) };
    (n, (0.4 + total * 0.6).clamp(0.2, 1.6))
}

/// The bevel: a ring inside the outline, lit in the upper left half and dark in the other one.
fn bevel(e: &ExtrudeEffect, p: &Part) -> Option<Vec<(BezPath, Paint)>> {
    let (depth, angle) = e.bevel?;
    let depth = depth.max(0.1);
    let shape = Silhouette::new(&[(p.path.clone(), p.even_odd)], depth);
    let mut ring = shape.offset(0.0, Corner::Round);
    if ring.elements().is_empty() {
        return None;
    }
    ring.extend(shape.offset(-depth, Corner::Miter(p.miter)));
    let base = if e.bevel_fill { e.color } else { e.bevel_color.or(p.fill).unwrap_or(e.color) };
    let lit = Color::mix(base, Color::WHITE, (0.35 * light(e).1).clamp(0.0, 0.8));
    let dark = Color::mix(base, Color::BLACK, (0.25 + angle.clamp(0.0, 89.0) / 300.0).clamp(0.0, 0.8));
    let half = right_of(&ring, Line::new((p.bb.x1 + 1.0, p.bb.y0 - 1.0), (p.bb.x0 - 1.0, p.bb.y1 + 1.0)));
    Some(vec![(ring, Paint::Solid(dark)), (half, Paint::Solid(lit))])
}

/// The part of an even-odd area on the right of a line that goes past it at both ends. (The two
/// outlines of a thin ring are nearly parallel: `geom::boolean` makes spikes of them.)
fn right_of(area: &BezPath, line: Line) -> BezPath {
    let way = line.p1 - line.p0;
    let mut out = BezPath::new();
    // the stretches of the outlines on that side, each from the line to the line
    let mut runs: Vec<Option<Vec<PathSeg>>> = vec![];
    for sub in geom::subpaths(area) {
        let mut pieces: Vec<(PathSeg, bool)> = vec![];
        for s in sub.segments() {
            let mut at: Vec<f64> = s.intersect_line(line).iter().map(|i| i.segment_t.clamp(0.0, 1.0)).chain([0.0, 1.0]).collect();
            at.sort_by(f64::total_cmp);
            let cut = at.windows(2).filter(|t| t[1] - t[0] > 1e-9).map(|t| s.subsegment(t[0]..t[1]));
            pieces.extend(cut.map(|s| (s, way.cross(s.eval(0.5) - line.p0) > 0.0)));
        }
        let Some(off) = pieces.iter().position(|p| !p.1) else {
            out.extend(sub);
            continue;
        };
        pieces.rotate_left(off);
        runs.extend(pieces.split(|p| !p.1).filter(|r| !r.is_empty()).map(|r| Some(r.iter().map(|p| p.0).collect())));
    }
    // on the line the area goes from the first of their ends to the second one, from the third to
    // the fourth and so on (stretch i starts at end 2i and stops at 2i + 1)
    let mut ends: Vec<(f64, usize)> = vec![];
    for (i, r) in runs.iter().flatten().enumerate() {
        ends.extend([(way.dot(r[0].start() - line.p0), 2 * i), (way.dot(r[r.len() - 1].end() - line.p0), 2 * i + 1)]);
    }
    ends.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut across = vec![0; ends.len()];
    for p in ends.chunks_exact(2) {
        (across[p[0].1], across[p[1].1]) = (p[1].1, p[0].1);
    }
    for i in 0..runs.len() {
        let (mut end, mut started) = (2 * i, false);
        while let Some(mut r) = runs[end / 2].take() {
            if end % 2 == 1 {
                r = r.iter().rev().map(|s| s.reverse()).collect();
            }
            out.push(if started { PathEl::LineTo(r[0].start()) } else { PathEl::MoveTo(r[0].start()) });
            out.extend(r.iter().map(|s| s.as_path_el()));
            started = true;
            end = across[end ^ 1];
        }
        if started {
            out.close_path();
        }
    }
    out
}

/// A side: the surface from one smooth stretch of an outline to the far face.
struct Side {
    part: usize,
    /// The closed curve of the part's outline it belongs to.
    curve: usize,
    /// Which way it is turned toward the far face (see [`turned`]).
    turned: Ordering,
    /// The stretch, in the segments of the outline.
    segs: Vec<PathSeg>,
    /// It goes all the way round an outline without corners.
    ring: bool,
    /// Turned toward the viewer, as far as the direction of its outline tells.
    seen: bool,
    /// How far along the shift of the far face it lies: the farther one is painted first when
    /// none lies over the other.
    rank: f64,
    /// Points along it: across the way to the far face, along it, and the point.
    track: Vec<(f64, f64, Point)>,
}

/// The area between a stretch of an outline and the same stretch on the far face.
fn band(segs: &[PathSeg], far: Affine, ring: bool) -> BezPath {
    let mut p = BezPath::new();
    let (Some(first), Some(last)) = (segs.first(), segs.last()) else { return p };
    p.move_to(first.start());
    p.extend(segs.iter().map(|s| s.as_path_el()));
    if ring {
        p.close_path();
        p.move_to(far * last.end());
    } else {
        p.line_to(far * last.end());
    }
    p.extend(segs.iter().rev().map(|s| (far * *s).reverse().as_path_el()));
    p.close_path();
    p
}

impl Side {
    /// Its areas with their paint. Lit, or shaded toward the far end, a curve changes its shade
    /// on the way: it is painted in pieces that are nearly straight, each going on under the
    /// next one so that no gap shows between them.
    fn areas(&self, e: &ExtrudeEffect, part: &Part, far: Affine) -> Vec<(BezPath, Paint)> {
        let (base, lit) = (base_color(e, part), is_lit(e));
        if e.color_mode == 1 || (e.color_mode == 0 && !lit) {
            return vec![(band(&self.segs, far, self.ring), Paint::Solid(base))];
        }
        let light = light(e);
        let all: Vec<PathSeg> = self.segs.iter().flat_map(|s| pieces(*s)).filter(|s| (s.end() - s.start()).hypot() > 1e-6).collect();
        let mut v = vec![];
        for (i, s) in all.iter().enumerate() {
            let (a, b) = (s.start(), s.end());
            let edge = b - a;
            let paint = if e.color_mode == 0 || lit {
                let normal = Vec2::new(edge.y, -edge.x).normalize();
                let shade = (normal.dot(light.0) * 0.5 + 0.5).clamp(0.0, 1.0) * light.1;
                Paint::Solid(match e.color_mode {
                    // draped: the fill runs over the sides, lightly shaded
                    0 if e.drape => Color::mix(Color::mix(Color::BLACK, base, 0.8), base, shade),
                    0 => Color::mix(Color::mix(Color::BLACK, base, 0.45), base, shade),
                    _ => Color::mix(e.shade, e.color, shade),
                })
            } else {
                // straight back from the object's edge
                let near = a.midpoint(b);
                let across = edge.normalize();
                let back = (far * a).midpoint(far * b) - near;
                Paint::Fade([(near, e.color), (near + (back - across * back.dot(across)), e.shade)])
            };
            // (all the way round, the first one goes on under the last one)
            let round = all.last().filter(|_| self.ring && i == 0 && all.len() > 2);
            let span: Vec<PathSeg> = round.into_iter().chain(all[i..].iter().take(2)).copied().collect();
            v.push((band(&span, far, false), paint));
        }
        v
    }
}

/// A segment in pieces that are straight to half a point.
fn pieces(s: PathSeg) -> impl Iterator<Item = PathSeg> {
    let n = match s {
        PathSeg::Line(_) => 1,
        _ => {
            let c = s.to_cubic();
            let bend = (c.p0.to_vec2() - c.p1.to_vec2() * 2.0 + c.p2.to_vec2()).hypot().max((c.p1.to_vec2() - c.p2.to_vec2() * 2.0 + c.p3.to_vec2()).hypot());
            ((bend * 0.75 / 0.5).sqrt().ceil() as usize).clamp(1, 200)
        }
    };
    (0..n).map(move |i| if n == 1 { s } else { s.subsegment(i as f64 / n as f64..(i + 1) as f64 / n as f64) })
}

/// The directions a segment starts and ends in.
fn directions(s: &PathSeg) -> (Vec2, Vec2) {
    let c = s.to_cubic();
    let long = |v: Vec2| (v.hypot() > 1e-9).then(|| v.normalize());
    let all = long(c.p3 - c.p0).unwrap_or(Vec2::ZERO);
    (long(c.p1 - c.p0).or(long(c.p2 - c.p0)).unwrap_or(all), long(c.p3 - c.p2).or(long(c.p3 - c.p1)).unwrap_or(all))
}

/// Which way a segment is turned toward the far face, and where along it that changes.
fn turned(s: PathSeg, far: Affine) -> Vec<(PathSeg, Ordering)> {
    let side = |d: Vec2, p: Point| {
        let way = far * p - p;
        let v = d.y * way.x - d.x * way.y;
        // (nearly edge-on counts as edge-on)
        if v.abs() <= 1e-9 * d.hypot() * way.hypot() {
            Ordering::Equal
        } else {
            v.total_cmp(&0.0)
        }
    };
    if let PathSeg::Line(l) = s {
        return vec![(s, side(l.p1 - l.p0, l.midpoint()))];
    }
    let c: CubicBez = s.to_cubic();
    let at = |t: f64| side(c.deriv().eval(t).to_vec2(), c.eval(t));
    let n = 16;
    let (mut out, mut from, mut last) = (vec![], 0.0, (0.0, at(1e-4)));
    for k in 1..=n {
        let t = (k as f64 / n as f64).min(1.0 - 1e-4);
        let now = at(t);
        if now != Ordering::Equal && last.1 != Ordering::Equal && now != last.1 {
            let (mut a, mut b) = (last.0, t);
            for _ in 0..40 {
                let m = (a + b) / 2.0;
                if at(m) == last.1 {
                    a = m;
                } else {
                    b = m;
                }
            }
            out.push((s.subsegment(from..b), last.1));
            from = b;
        }
        if now != Ordering::Equal {
            last = (t, now);
        }
    }
    out.push((if from > 0.0 { s.subsegment(from..1.0) } else { s }, last.1));
    out
}

/// The sides of an extrusion in the order they are painted in.
fn sides(e: &ExtrudeEffect, parts: &[Part], bb: Rect) -> Vec<Side> {
    let (far, shift, way) = (e.far(bb), e.shift(bb), Way::new(e, bb));
    let mut all: Vec<Side> = vec![];
    for (part, p) in parts.iter().enumerate() {
        for (curve, sub) in geom::subpaths(&p.path).into_iter().enumerate() {
            let closed = sub.elements().iter().any(|e| matches!(e, PathEl::ClosePath));
            let segs: Vec<PathSeg> = sub.segments().filter(|s| (s.end() - s.start()).hypot() > 1e-6 || s.arclen(1e-3) > 1e-6).collect();
            let (Some(first), Some(last)) = (segs.first(), segs.last()) else { continue };
            // outlines that run clockwise on the page have their outside on the left
            let area: f64 = segs.iter().map(|s| s.signed_area()).sum::<f64>() + kurbo::Line::new(last.end(), first.start()).signed_area();
            let toward = if (area > 0.0) != e.in_front() { Ordering::Greater } else { Ordering::Less };
            let mut turns: Vec<(PathSeg, Ordering)> = segs.iter().flat_map(|s| turned(*s, far)).collect();
            // one side goes on over a joint without a corner
            let joined = |a: &(PathSeg, Ordering), b: &(PathSeg, Ordering)| a.1 == b.1 && directions(&a.0).1.dot(directions(&b.0).0) > 0.99;
            let n = turns.len();
            let start = if closed { (0..n).find(|i| !joined(&turns[(i + n - 1) % n], &turns[*i])) } else { Some(0) };
            turns.rotate_left(start.unwrap_or(0));
            let mut i = 0;
            while i < n {
                let end = (i + 1..n).find(|k| !joined(&turns[k - 1], &turns[*k])).unwrap_or(n);
                let segs: Vec<PathSeg> = turns[i..end].iter().map(|t| t.0).collect();
                let middle = segs[0].start().to_vec2() + segs[segs.len() - 1].end().to_vec2();
                all.push(Side { part, curve, turned: turns[i].1, ring: start.is_none(), seen: turns[i].1 == toward, rank: middle.dot(shift), track: way.track(&segs), segs });
                i = end;
            }
        }
    }
    // the sides turned away from the viewer first, then the ones farther along the way; a side
    // that lies over another one after it
    all.sort_by(|a, b| a.seen.cmp(&b.seen).then(b.rank.total_cmp(&a.rank)));
    let order = way.order(&all, e.in_front());
    let mut all: Vec<Option<Side>> = all.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| all[i].take()).collect()
}

/// The way from an object to the far face of its extrusion: straight on, or on the rays of the
/// vanishing point.
struct Way {
    /// The vanishing point; the center of the object without one.
    at: Point,
    rays: bool,
    /// The direction of the shift; with rays the one from the vanishing point to the object.
    dir: Vec2,
    /// The far face is nearer to the vanishing point (-1) or farther away (1).
    out: f64,
}

impl Way {
    fn new(e: &ExtrudeEffect, bb: Rect) -> Way {
        let rays = !e.is_parallel();
        let at = if rays { e.vanishing_point(bb) } else { bb.center() };
        let dir = if rays { bb.center() - at } else { e.shift(bb) };
        Way { at, rays, dir: if dir.hypot() > 1e-9 { dir.normalize() } else { Vec2::new(1.0, 0.0) }, out: if e.far_size() < 1.0 { -1.0 } else { 1.0 } }
    }

    /// How far a point is along the way.
    fn along(&self, p: Point) -> f64 {
        let v = p - self.at;
        if self.rays {
            v.hypot() * self.out
        } else {
            v.dot(self.dir)
        }
    }

    /// The points of a stretch of an outline with their places across the way (an angle, with
    /// rays) and along it. Turned one way, it always goes on to the same side.
    fn track(&self, segs: &[PathSeg]) -> Vec<(f64, f64, Point)> {
        let points = segs.iter().take(1).map(|s| s.start()).chain(segs.iter().flat_map(|s| pieces(*s)).map(|s| s.end()));
        let mut v: Vec<(f64, f64, Point)> = vec![];
        for p in points {
            let r = p - self.at;
            let across = match v.last() {
                _ if !self.rays => self.dir.cross(r),
                Some(l) => l.0 + (l.2 - self.at).cross(r).atan2((l.2 - self.at).dot(r)),
                None => self.dir.cross(r).atan2(self.dir.dot(r)),
            };
            v.push((across, self.along(p), p));
        }
        if v.first().zip(v.last()).is_some_and(|(a, b)| a.0 > b.0) {
            v.reverse();
        }
        v
    }

    /// How far along the way a track is where it passes `across`.
    fn place(&self, track: &[(f64, f64, Point)], across: f64) -> f64 {
        let i = track.partition_point(|t| t.0 < across).clamp(1, track.len() - 1);
        let (a, b) = (track[i - 1], track[i]);
        let edge = b.2 - a.2;
        let t = if self.rays {
            let ray = Affine::rotate(across) * self.dir.to_point();
            let ray = ray.to_vec2();
            -ray.cross(a.2 - self.at) / ray.cross(edge)
        } else {
            (across - a.0) / (b.0 - a.0)
        };
        self.along(a.2 + edge * if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.5 })
    }

    /// The order to paint sides in, as their places in the list. Seen from a point on two of
    /// them, the one that starts farther back along the way lies behind the other one; in front
    /// of the object it is the other way round.
    fn order(&self, sides: &[Side], in_front: bool) -> Vec<usize> {
        let n = sides.len();
        let span: Vec<(f64, f64)> = sides.iter().map(|s| (s.track[0].0, s.track[s.track.len() - 1].0)).collect();
        let (low, high) = span.iter().fold((f64::MAX, f64::MIN), |m, s| (m.0.min(s.0), m.1.max(s.1)));
        // rays go round a vanishing point inside the object: the same one again after a turn
        let full = std::f64::consts::TAU;
        let turns: &[f64] = if self.rays && high - low > full / 2.0 { &[0.0, -full, full] } else { &[0.0] };
        let least = (high - low) * 1e-7;
        // does the first side start farther back than the second one, that many turns on?
        let farther = |i: usize, j: usize, turn: f64| {
            let (a, b) = (span[i], span[j]);
            let (from, to) = (a.0.max(b.0 + turn), a.1.min(b.1 + turn));
            let m = (from + to) / 2.0;
            let by = if to - from > least { self.place(&sides[j].track, m - turn) - self.place(&sides[i].track, m) } else { 0.0 };
            (by.abs() > 1e-6).then_some(by > 0.0)
        };
        let mut by_start: Vec<usize> = (0..n).collect();
        by_start.sort_by(|a, b| span[*a].0.total_cmp(&span[*b].0));
        // every side at each of its places, to compare only those that share a stretch
        let mut stretches: Vec<(f64, f64, usize, usize)> = vec![];
        for (k, &i) in by_start.iter().enumerate() {
            stretches.extend(turns.iter().enumerate().map(|(t, turn)| (span[i].0 + turn, span[i].1 + turn, k, t)));
        }
        stretches.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut over, mut waits) = (vec![vec![]; n], vec![0usize; n]);
        for (at, a) in stretches.iter().enumerate() {
            for b in stretches[at + 1..].iter().take_while(|b| b.0 < a.1) {
                let (first, second) = if a.2 < b.2 { (a, b) } else { (b, a) };
                if first.2 == second.2 || first.3 != 0 {
                    continue;
                }
                let (i, j) = (by_start[first.2], by_start[second.2]);
                let (before, turn) = (&turns[..second.3], turns[second.3]);
                // two that meet more than once count the first time
                let Some(back) = farther(i, j, turn).filter(|_| !before.iter().any(|t| farther(i, j, *t).is_some())) else { continue };
                let (under, top) = if back != in_front { (i, j) } else { (j, i) };
                over[under].push(top);
                waits[top] += 1;
            }
        }
        let mut ready: BinaryHeap<Reverse<usize>> = (0..n).filter(|i| waits[*i] == 0).map(Reverse).collect();
        let (mut out, mut done, mut first) = (Vec::with_capacity(n), vec![false; n], 0);
        while out.len() < n {
            let i = ready.pop().map(|i| i.0).unwrap_or_else(|| {
                // each lies over the next one all the way round: any of them starts
                while done[first] {
                    first += 1;
                }
                first
            });
            if std::mem::replace(&mut done[i], true) {
                continue;
            }
            out.push(i);
            for &j in &over[i] {
                waits[j] -= 1;
                if waits[j] == 0 && !done[j] {
                    ready.push(Reverse(j));
                }
            }
        }
        out
    }
}

/// Has the object an extrusion to see, which Break Apart separates?
pub fn separable(o: &Object) -> bool {
    let h = holder(o);
    drawn(h).is_some_and(|e| !e.bevel_only || e.bevel.is_some()) && base_box(h).is_some()
}

/// For each closed curve of a solid part, whether the outside is on its right (as drawn on the
/// page: y goes down) all the way round. None where that changes, or both sides are inside: the
/// curve crosses itself or another one.
fn outsides(p: &Part) -> Vec<Option<bool>> {
    let curves: Vec<(Rect, BezPath)> = geom::subpaths(&p.path).into_iter().map(|c| (c.bounding_box(), c)).collect();
    let find = |(bb, curve): &(Rect, BezPath)| {
        let size = bb.width().max(bb.height());
        // (outside its box a closed curve holds nothing)
        let bb = bb.inflate(size * 1e-3, size * 1e-3);
        let near: Vec<&BezPath> = curves.iter().filter(|(b, _)| b.x0 <= bb.x1 && bb.x0 <= b.x1 && b.y0 <= bb.y1 && bb.y0 <= b.y1).map(|c| &c.1).collect();
        let holds = |at: Point| {
            let turns: i32 = near.iter().map(|c| c.winding(at)).sum();
            if p.even_odd { turns % 2 != 0 } else { turns != 0 }
        };
        let mut found = None;
        for seg in curve.segments() {
            let c = seg.to_cubic();
            let long = (c.p1 - c.p0).hypot() + (c.p2 - c.p1).hypot() + (c.p3 - c.p2).hypot();
            if long <= size * 1e-9 {
                continue;
            }
            let (step, places) = ((size * 1e-4).min(long * 1e-3), (long / size * 24.0).ceil().clamp(1.0, 240.0));
            for k in 0..places as usize {
                let t = (k as f64 + 0.5) / places;
                let (at, d) = (c.eval(t), c.deriv().eval(t).to_vec2());
                let right = Vec2::new(-d.y, d.x).normalize() * step;
                let out = match (holds(at - right), holds(at + right)) {
                    (true, false) => true,
                    (false, true) => false,
                    _ => return None,
                };
                if *found.get_or_insert(out) != out {
                    return None;
                }
            }
        }
        found
    };
    curves.iter().map(find).collect()
}

/// Is a side on the back of a solid part, where nothing shows it? `outside`: of its curve.
fn hidden(s: &Side, outside: Option<bool>, in_front: bool) -> bool {
    outside.is_some_and(|right| {
        let away = if right { Ordering::Less } else { Ordering::Greater };
        (s.turned == away) == in_front
    })
}

/// The faces that can be seen: all of them when the object lets its inside be seen, or when
/// they are all behind it.
fn seen_faces(o: &Object) -> Faces {
    let Some(e) = drawn(o) else { return Faces::default() };
    let in_front = e.in_front();
    let parts = RefCell::new(HashMap::new());
    let hidden = |s: &Side, p: &Part| p.solid && hidden(s, parts.borrow_mut().entry(s.part).or_insert_with(|| outsides(p))[s.curve], in_front);
    let seen = faces_of(o, |s, p| !hidden(s, p), |p| in_front || !p.solid);
    if seen.behind.is_empty() && seen.front.is_empty() {
        faces(o)
    } else {
        seen
    }
}

/// A group of curves for a list of them, or the only one itself.
fn grouped(doc: &mut Document, mut list: Vec<Object>, plane: &Option<Box<Projective>>) -> Object {
    if list.len() == 1 {
        return list.remove(0);
    }
    let mut g = Object::new(doc.new_id(), ObjKind::Group(list), Affine::IDENTITY, Style::default());
    g.effects.plane = plane.clone();
    g
}

/// A face as a curve; one in several shades as a group of them.
fn as_curves(doc: &mut Document, f: Face, plane: &Option<Box<Projective>>) -> Object {
    let outline = |color, width| Outline { color: Some(color), width, join: LineJoin::Round, ..Default::default() };
    let line = f.line.as_ref().map(|(_, c, w)| outline(*c, *w));
    let one = f.fill.len() == 1;
    let mut list = vec![];
    for (path, paint) in f.fill {
        let fill = match paint {
            Paint::Solid(c) => Fill::Solid(c),
            Paint::Fade([(from, a), (to, b)]) => {
                let mut g = Gradient::linear(a, b);
                let bb = path.bounding_box();
                g.place_square(from, to, Affine::translate(bb.origin().to_vec2()) * Affine::scale_non_uniform(bb.width().max(1e-6), bb.height().max(1e-6)));
                Fill::Gradient(g)
            }
        };
        let st = Style { fill, even_odd: f.even_odd, outline: line.clone().filter(|_| one).unwrap_or(Outline::none()), ..Default::default() };
        list.push(Object::drawn_curve(doc.new_id(), &path, st, plane.clone()));
    }
    if let (false, Some((path, ..)), Some(outline)) = (one, &f.line, line) {
        let st = Style { fill: Fill::None, outline, ..Default::default() };
        list.push(Object::drawn_curve(doc.new_id(), path, st, plane.clone()));
    }
    grouped(doc, list, plane)
}

/// Break Extrude Group Apart: the faces of each object's extrusion that can be seen become
/// curves, in a group right behind the object (a front one's right in front of it, and a bevel
/// always is); the object keeps everything else. Returns all of them in stacking order.
pub fn separate(doc: &mut Document, ids: &[ObjId]) -> Vec<ObjId> {
    let mut out = vec![];
    for id in ids {
        let Some(o) = doc.find(*id) else { continue };
        let (plane, printable) = (o.effects.plane.clone(), o.printable);
        let o = if separable(o) { o.shown().into_owned() } else { out.push(*id); continue };
        let faces = seen_faces(&o);
        let group = |doc: &mut Document, faces: Vec<Face>| {
            let list: Vec<Object> = faces.into_iter().map(|f| as_curves(doc, f, &plane)).collect();
            if list.is_empty() {
                return None;
            }
            let mut g = Object::new(doc.new_id(), ObjKind::Group(list), Affine::IDENTITY, Style::default());
            g.effects.plane = plane.clone();
            // they were drawn with the object's transparency and merge mode
            g.style.transparency = o.style.transparency.clone();
            g.style.merge = o.style.merge;
            g.printable = printable;
            Some(g)
        };
        let (behind, front) = (group(doc, faces.behind), group(doc, faces.front));
        let Some((list, i)) = doc.siblings_mut(*id) else { out.push(*id); continue };
        list[i].edit_shown(|o| o.effects.extrude = None);
        out.extend(behind.as_ref().map(|g| g.id).into_iter().chain([*id]).chain(front.as_ref().map(|g| g.id)));
        front.into_iter().for_each(|g| list.insert(i + 1, g));
        behind.into_iter().for_each(|g| list.insert(i, g));
    }
    out
}
