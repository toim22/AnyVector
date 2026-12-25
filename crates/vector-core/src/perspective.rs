//! Object ▸ Perspective ▸ Add Perspective (#189): the object as it looks on a plane seen from the
//! side. The box of the object goes onto four corners the user places; straight lines stay
//! straight and what is farther away gets smaller, which an envelope doesn't do.
//!
//! The effect is kept in document coordinates and moves, turns and scales with the object. A group
//! or PowerClip has one for all it holds; every object inside carries the map of the groups around
//! it (`Effects::plane`), so it is drawn, hit and exported in its place without asking them.

use crate::document::Document;
use crate::object::{Effects, ObjId, ObjKind, Object};
use crate::path::NodePath;
use crate::style::Style;
use crate::text::TextKind;
use kurbo::{Affine, BezPath, CubicBez, ParamCurve, ParamCurveDeriv, PathEl, PathSeg, Point, QuadBez, Rect, Vec2};
use serde::{Deserialize, Serialize};

/// Four corners: upper left, upper right, lower right, lower left (of an object that isn't turned).
pub type Quad = [Point; 4];

pub fn corners(b: Rect) -> Quad {
    [Point::new(b.x0, b.y0), Point::new(b.x1, b.y0), Point::new(b.x1, b.y1), Point::new(b.x0, b.y1)]
}

/// A map of the plane that keeps straight lines straight: with (X, Y, W) = the matrix, given row by
/// row, times (x, y, 1), a point goes to (X / W, Y / W). W grows with the distance from the viewer
/// and is about 1 in the middle of the object; where it is 0 or less the plane is behind the viewer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Projective(pub [f64; 9]);

/// The part of the plane with a W under this is too near to be drawn.
const NEAR: f64 = 0.005;

/// How far a curve may be beside the right one (as an ellipse may), and how often it is halved.
const EXACT: f64 = 0.01;
const MOST_SPLITS: u32 = 9;

impl Projective {
    pub const IDENTITY: Projective = Projective([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);

    /// The map that takes the corners `from` to the corners `to`.
    pub fn between(from: Quad, to: Quad) -> Option<Projective> {
        let m = unit_square_to(from)?.inverse()?.then(&unit_square_to(to)?);
        let w = m.w(center(from));
        (w.is_finite() && w.abs() > 1e-12).then(|| Projective(m.0.map(|x| x / w)))
    }

    /// This map, then `next`.
    pub fn then(&self, next: &Projective) -> Projective {
        Projective(std::array::from_fn(|i| (0..3).map(|k| next.0[i / 3 * 3 + k] * self.0[k * 3 + i % 3]).sum()))
    }

    pub fn inverse(&self) -> Option<Projective> {
        let [a, b, c, d, e, f, g, h, i] = self.0;
        let m = [e * i - f * h, c * h - b * i, b * f - c * e, f * g - d * i, a * i - c * g, c * d - a * f, d * h - e * g, b * g - a * h, a * e - b * d];
        let det = a * m[0] + b * m[3] + c * m[6];
        (det.is_finite() && det.abs() > 1e-12).then(|| Projective(m.map(|x| x / det)))
    }

    /// The same map for the object moved, turned or scaled by `a`.
    pub fn moved(&self, a: Affine) -> Projective {
        if a.determinant().abs() < 1e-12 {
            return *self;
        }
        Projective::from(a.inverse()).then(self).then(&a.into())
    }

    fn w(&self, p: Point) -> f64 {
        self.0[6] * p.x + self.0[7] * p.y + self.0[8]
    }

    /// Where a point goes. One behind the viewer goes far away.
    pub fn apply(&self, p: Point) -> Point {
        let (m, w) = (&self.0, self.w(p).max(NEAR));
        Point::new((m[0] * p.x + m[1] * p.y + m[2]) / w, (m[3] * p.x + m[4] * p.y + m[5]) / w)
    }

    /// Where a point comes from; `None` when no point in front of the viewer goes there.
    pub fn unapply(&self, p: Point) -> Option<Point> {
        let back = self.inverse()?;
        (back.w(p) > 1e-9).then(|| {
            let (m, w) = (&back.0, back.w(p));
            Point::new((m[0] * p.x + m[1] * p.y + m[2]) / w, (m[3] * p.x + m[4] * p.y + m[5]) / w)
        })
    }

    /// A path on the plane. Lines stay lines and get no more nodes.
    pub fn path(&self, p: &BezPath) -> BezPath {
        let near = |q: &Point| self.w(*q) < NEAR;
        let cut = p.elements().iter().any(|e| match e {
            PathEl::MoveTo(a) | PathEl::LineTo(a) => near(a),
            PathEl::QuadTo(a, b) => near(a) || near(b),
            PathEl::CurveTo(a, b, c) => near(a) || near(b) || near(c),
            PathEl::ClosePath => false,
        });
        let front;
        let p = if cut {
            front = self.in_front(p);
            &front
        } else {
            p
        };
        let mut out = BezPath::new();
        let (mut last, mut first) = (Point::ZERO, Point::ZERO);
        for el in p.elements() {
            match *el {
                PathEl::MoveTo(a) => {
                    out.move_to(self.apply(a));
                    (last, first) = (a, a);
                }
                PathEl::LineTo(a) => {
                    out.line_to(self.apply(a));
                    last = a;
                }
                PathEl::QuadTo(a, b) => {
                    self.curve(&mut out, QuadBez::new(last, a, b).raise(), MOST_SPLITS);
                    last = b;
                }
                PathEl::CurveTo(a, b, c) => {
                    self.curve(&mut out, CubicBez::new(last, a, b, c), MOST_SPLITS);
                    last = c;
                }
                PathEl::ClosePath => {
                    out.close_path();
                    last = first;
                }
            }
        }
        out
    }

    /// A curve on the plane isn't a Bézier curve any more. The one through the same control points
    /// on the plane has the right ends and directions; it is split until it is as good between them.
    fn curve(&self, out: &mut BezPath, c: CubicBez, splits: u32) {
        let d = CubicBez::new(self.apply(c.p0), self.apply(c.p1), self.apply(c.p2), self.apply(c.p3));
        // (the two don't run at the same speed)
        let speed = (self.w(c.p3).max(NEAR) / self.w(c.p0).max(NEAR)).cbrt();
        let off = |t: f64| {
            let (p, u) = (c.eval(t), t * speed / (1.0 - t + t * speed));
            let (gap, along) = (self.apply(p) - d.eval(u), d.deriv().eval(u).to_vec2());
            // what is drawn larger may be off by as much more
            gap.cross(along).abs() / along.hypot().max(1e-9) * self.w(p).clamp(NEAR, 1.0)
        };
        if splits > 0 && [0.25, 0.5, 0.75].into_iter().any(|t| off(t) > EXACT) {
            let (a, b) = c.subdivide();
            self.curve(out, a, splits - 1);
            self.curve(out, b, splits - 1);
        } else {
            out.curve_to(d.p1, d.p2, d.p3);
        }
    }

    /// The part of a path in front of the viewer. A closed one is closed along the cut.
    fn in_front(&self, p: &BezPath) -> BezPath {
        let mut subs: Vec<BezPath> = vec![];
        for el in p.elements() {
            if matches!(el, PathEl::MoveTo(_)) || subs.is_empty() {
                subs.push(BezPath::new());
            }
            subs.last_mut().unwrap().push(*el);
        }
        let mut out = BezPath::new();
        for sub in subs {
            let closed = matches!(sub.elements().last(), Some(PathEl::ClosePath));
            // whether a piece is being drawn, and whether there was one
            let (mut on, mut any) = (false, false);
            for seg in sub.segments() {
                let c = seg.to_cubic();
                let [a, b, d, e] = [c.p0, c.p1, c.p2, c.p3].map(|q| self.w(q) - NEAR);
                let (c1, c2, c3) = (3.0 * (b - a), 3.0 * (a - 2.0 * b + d), e - 3.0 * d + 3.0 * b - a);
                // (of a line the last one is a rounding error)
                let c3 = if c3.abs() < (a.abs() + c1.abs() + c2.abs()) * 1e-9 { 0.0 } else { c3 };
                let mut cuts: Vec<f64> = kurbo::common::solve_cubic(a, c1, c2, c3).into_iter().filter(|t| *t > 1e-9 && *t < 1.0 - 1e-9).collect();
                cuts.extend([0.0, 1.0]);
                cuts.sort_by(f64::total_cmp);
                for t in cuts.windows(2) {
                    let s = seg.subsegment(t[0]..t[1]);
                    if self.w(s.eval(0.5)) < NEAR {
                        on = false;
                        continue;
                    }
                    if !on && any && closed {
                        out.line_to(s.start());
                    } else if !on {
                        out.move_to(s.start());
                    }
                    (on, any) = (true, true);
                    match s {
                        PathSeg::Line(l) => out.line_to(l.p1),
                        PathSeg::Quad(q) => out.quad_to(q.p1, q.p2),
                        PathSeg::Cubic(c) => out.curve_to(c.p1, c.p2, c.p3),
                    }
                }
            }
            if any && closed {
                out.close_path();
            }
        }
        out
    }
}

impl From<Affine> for Projective {
    fn from(a: Affine) -> Projective {
        let [a, b, c, d, e, f] = a.as_coeffs();
        Projective([a, c, e, b, d, f, 0.0, 0.0, 1.0])
    }
}

fn center(q: Quad) -> Point {
    (q.iter().map(|p| p.to_vec2()).sum::<Vec2>() / 4.0).to_point()
}

/// The corners of a turned or mirrored box, each named by where it is now.
fn upright(q: Quad) -> Quad {
    let (x, y) = (q.map(|p| p.x), q.map(|p| p.y));
    let min = |v: [f64; 4]| v.into_iter().fold(f64::MAX, f64::min);
    let max = |v: [f64; 4]| v.into_iter().fold(f64::MIN, f64::max);
    let b = corners(Rect::new(min(x), min(y), max(x), max(y)));
    let named = |n: usize| -> Quad { std::array::from_fn(|i| q[if n < 4 { n + i } else { n + 4 - i } % 4]) };
    let off = |q: &Quad| (0..4).map(|i| (q[i] - b[i]).hypot2()).sum::<f64>();
    (0..8).map(named).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap()
}

/// The map from the unit square ((0, 0), (1, 0), (1, 1), (0, 1)) to four corners.
fn unit_square_to(q: Quad) -> Option<Projective> {
    let s = (q[0] - q[1]) + (q[2] - q[3]);
    let (d1, d2) = (q[1] - q[2], q[3] - q[2]);
    let den = d1.cross(d2);
    let scale = d1.hypot() * d2.hypot();
    if !den.is_finite() || scale < 1e-18 || den.abs() < scale * 1e-12 {
        return None;
    }
    let (g, h) = (s.cross(d2) / den, d1.cross(s) / den);
    let (x, y) = (q.map(|p| p.x), q.map(|p| p.y));
    Some(Projective([x[1] - x[0] + g * x[1], x[3] - x[0] + h * x[3], x[0], y[1] - y[0] + g * y[1], y[3] - y[0] + h * y[3], y[0], g, h, 1.0]))
}

// ------------------------------------------------------------------------------- the corners

/// Whether the plane can be seen like this: the corners go around the same way as those of the
/// box, without a dent, and neither the plane nor a side of it is seen from its edge.
fn seen(from: Quad, to: Quad) -> bool {
    let Some(m) = Projective::between(from, to) else { return false };
    let w = from.map(|p| m.w(p));
    let (lo, hi) = (w.iter().copied().fold(f64::MAX, f64::min), w.iter().copied().fold(0.0, f64::max));
    let area = |q: Quad| (q[2] - q[0]).cross(q[3] - q[1]) / 2.0;
    let long = (0..4).map(|i| (to[(i + 1) % 4] - to[i]).hypot()).fold(0.0, f64::max);
    lo > 0.0 && hi / lo < 50.0 && area(to) * area(from).signum() > long * long * 1e-3
}

/// `to`, or as near to it as the corners can come on the way from `start`.
pub fn within_reach(from: Quad, start: Quad, to: Quad) -> Quad {
    let at = |t: f64| std::array::from_fn(|i| start[i].lerp(to[i], t));
    if seen(from, to) {
        return to;
    }
    let (mut good, mut bad) = (0.0, 1.0);
    for _ in 0..30 {
        let t = (good + bad) / 2.0;
        if seen(from, at(t)) {
            good = t;
        } else {
            bad = t;
        }
    }
    at(good)
}

/// Corner `i` dragged by `by`. `axis` (Ctrl): only across or only up and down, for a perspective
/// with one vanishing point. `mirror` (Ctrl+Shift): the corner at the other end of the side that
/// runs along the drag goes as far the other way.
pub fn drag_corner(q: Quad, i: usize, mut by: Vec2, axis: bool, mirror: bool) -> Quad {
    if axis {
        if by.x.abs() >= by.y.abs() {
            by.y = 0.0;
        } else {
            by.x = 0.0;
        }
    }
    let mut out = q;
    out[i] += by;
    if mirror {
        let along = |j: usize| ((q[j] - q[i]).normalize().dot(by)).abs();
        let (next, prev) = ((i + 1) % 4, (i + 3) % 4);
        out[if along(next) >= along(prev) { next } else { prev }] -= by;
    }
    out
}

/// Where the upper and lower side meet, and where the left and right side do. `None`: they are
/// parallel.
pub fn vanishing_points(q: Quad) -> [Option<Point>; 2] {
    [cross_point(q[0], q[1], q[3], q[2]), cross_point(q[0], q[3], q[1], q[2])]
}

/// The point the lines a-b and c-d share.
fn cross_point(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    let (u, v) = (b - a, d - c);
    let den = u.cross(v);
    (den.abs() > u.hypot() * v.hypot() * 1e-6).then(|| a + u * ((c - a).cross(v) / den))
}

/// Vanishing point `k` (see [`vanishing_points`]) dragged to `to`. The side farther from it stays,
/// the corners of the nearer one slide along that side, so the other vanishing point stays too.
pub fn drag_vanishing_point(q: Quad, k: usize, to: Point) -> Option<Quad> {
    let v = vanishing_points(q)[k]?;
    // the two sides the lines to the vanishing point join: their corners, line by line
    let (a, b) = if k == 0 { ([0, 3], [1, 2]) } else { ([0, 1], [3, 2]) };
    let far = |s: [usize; 2]| (q[s[0]].midpoint(q[s[1]]) - v).hypot();
    let (stays, slides) = if far(a) >= far(b) { (a, b) } else { (b, a) };
    let mut out = q;
    for n in 0..2 {
        out[slides[n]] = cross_point(q[stays[n]], to, q[slides[0]], q[slides[1]])?;
    }
    Some(out)
}

// -------------------------------------------------------------------------------- the effect

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PerspectiveEffect {
    /// The corners of the object's box as they are without the perspective.
    pub from: Quad,
    /// Where the perspective takes the points of the object.
    pub map: Projective,
}

impl PerspectiveEffect {
    fn transform(&mut self, a: Affine) {
        if a.determinant().abs() > 1e-12 {
            self.map = self.map.moved(a);
            self.from = self.from.map(|p| a * p);
        }
    }
}

impl Effects {
    /// The object was moved, turned or scaled.
    pub(crate) fn transform_perspective(&mut self, a: Affine) {
        if let Some(p) = &mut self.perspective {
            p.transform(a);
        }
        if let Some(m) = &mut self.plane {
            **m = m.moved(a);
        }
    }

    /// Only what gives the object its shape on the page: for its shadow.
    pub fn perspective_only(&self) -> Effects {
        Effects { perspective: self.perspective.clone(), plane: self.plane.clone(), ..Default::default() }
    }

    /// What Clear Effect leaves: the text wrap, the connector anchors and what the groups around
    /// the object do to it.
    pub fn cleared(&self) -> Effects {
        Effects { wrap: self.wrap.clone(), anchors: self.anchors.clone(), plane: self.plane.clone(), ..Default::default() }
    }

    /// The effects for another object, `to`: a perspective is made to fit its box.
    pub fn copy_to(&self, to: &mut Object) {
        let mut e = self.clone();
        let own = e.perspective.take();
        e.plane = to.effects.plane.take();
        to.effects = e;
        match own {
            Some(p) => _ = to.copy_perspective(&p),
            None => to.place_children(),
        }
    }
}

/// Maps an affine frame's unit square onto the corners.
fn frame(q: Quad) -> Affine {
    Affine::new([q[1].x - q[0].x, q[1].y - q[0].y, q[3].x - q[0].x, q[3].y - q[0].y, q[0].x, q[0].y])
}

impl Object {
    /// What its perspective and those of the groups around it do to the points of the object.
    pub fn perspective_map(&self) -> Option<Projective> {
        match (&self.effects.perspective, &self.effects.plane) {
            (None, None) => None,
            (Some(p), None) => Some(p.map),
            (None, Some(m)) => Some(**m),
            (Some(p), Some(m)) => Some(p.map.then(m)),
        }
    }

    /// From the object's own coordinates to where it is drawn: its transform, then the perspective.
    pub fn placement(&self) -> Projective {
        let t = Projective::from(self.transform);
        self.perspective_map().map_or(t, |m| t.then(&m))
    }

    /// Where the point `p` of the object, in its own coordinates, is drawn.
    pub fn drawn_point(&self, p: Point) -> Point {
        self.placement().apply(p)
    }

    /// The point of the object, in its own coordinates, that is drawn at `p`.
    pub fn local_point(&self, p: Point) -> Point {
        self.transform.inverse() * self.perspective_map().and_then(|m| m.unapply(p)).unwrap_or(p)
    }

    /// Another transform for the object. Its perspective goes along.
    pub fn set_transform(&mut self, t: Affine) {
        if self.transform.determinant().abs() > 1e-12 {
            self.effects.transform_perspective(t * self.transform.inverse());
        }
        self.transform = t;
    }

    /// Whether this kind of object can't be put in perspective: as in CorelDRAW paragraph text
    /// and symbols, and what is drawn by rules of its own.
    fn stays_flat(&self) -> bool {
        match &self.kind {
            ObjKind::Text(t) => matches!(t.kind, TextKind::Paragraph { .. }),
            ObjKind::Symbol(_) | ObjKind::Blend(_) | ObjKind::Table(_) | ObjKind::Dimension(_) | ObjKind::Connector(_) => true,
            _ => false,
        }
    }

    /// The first object here (itself or one inside) that can't be put in perspective, if any.
    pub fn without_perspective(&self) -> Option<&Object> {
        if self.stays_flat() {
            return Some(self);
        }
        self.children().into_iter().find_map(|c| c.without_perspective())
    }

    /// The box around the object without its perspective and those around it, measured along the
    /// sides of `f` (1 = as long as the side).
    fn flat_box(&self, f: Affine) -> Rect {
        let mut o = self.clone();
        o.effects.perspective = None;
        o.effects.plane = None;
        o.place_children();
        // (a contour would keep its width, at the cost of the object)
        fn alone(o: &mut Object) {
            o.effects.contour = None;
            o.children_mut().into_iter().for_each(alone);
        }
        alone(&mut o);
        o.apply_transform(f.inverse());
        o.bounds()
    }

    /// The bounds the object has without its perspective and those of the groups around it.
    pub fn flat_bounds(&self) -> Rect {
        if self.effects.perspective.is_none() && self.effects.plane.is_none() {
            return self.bounds();
        }
        self.flat_box(Affine::IDENTITY)
    }

    /// Give the object a perspective, its corners still on those of its box. False when it has one
    /// or can't have one.
    pub fn add_perspective(&mut self) -> bool {
        if self.effects.perspective.is_some() || self.without_perspective().is_some() {
            return false;
        }
        let b = self.flat_box(Affine::IDENTITY);
        if b.width() < 1e-6 || b.height() < 1e-6 {
            return false;
        }
        self.effects.perspective = Some(Box::new(PerspectiveEffect { from: corners(b), map: Projective::IDENTITY }));
        self.place_children();
        true
    }

    pub fn clear_perspective(&mut self) -> bool {
        let had = self.effects.perspective.take().is_some();
        self.place_children();
        had
    }

    /// The corners of the box without the perspective, and as they are drawn.
    pub fn perspective_corners(&self) -> Option<(Quad, Quad)> {
        let p = self.effects.perspective.as_ref()?;
        let m = self.perspective_map()?;
        Some((p.from, p.from.map(|q| m.apply(q))))
    }

    /// Put the corners somewhere else (as they are drawn).
    pub fn set_perspective_corners(&mut self, to: Quad) -> bool {
        let back = match &self.effects.plane {
            Some(m) => to.map(|q| m.unapply(q)),
            None => to.map(Some),
        };
        let ([Some(a), Some(b), Some(c), Some(d)], Some(p)) = (back, &mut self.effects.perspective) else { return false };
        let Some(m) = Projective::between(p.from, [a, b, c, d]) else { return false };
        p.map = m;
        self.place_children();
        true
    }

    /// Copy Perspective From: the same corners, in proportion to the box of this object.
    pub fn copy_perspective(&mut self, from: &PerspectiveEffect) -> bool {
        let had = self.effects.perspective.take();
        if !self.add_perspective() {
            self.effects.perspective = had;
            return false;
        }
        if let Some(p) = &mut self.effects.perspective {
            p.map = from.map.moved(frame(p.from) * frame(upright(from.from)).inverse());
        }
        self.place_children();
        true
    }

    /// Give the objects it holds the map of its perspective and of those around it: also for new
    /// ones that take the place of the old.
    pub fn place_children(&mut self) {
        let m = self.perspective_map();
        for c in self.children_mut() {
            c.effects.plane = if c.stays_flat() { None } else { m.map(Box::new) };
            c.place_children();
        }
    }

    /// `around` is what the perspectives of the groups around the object do now. An object that
    /// came from elsewhere, or was moved on its own, keeps its look: the difference becomes a
    /// perspective of its own.
    fn keep_look(&mut self, around: Option<&Projective>) {
        let around = around.filter(|_| !self.stays_flat());
        if self.effects.plane.as_deref() != around {
            let now = self.perspective_map().unwrap_or(Projective::IDENTITY);
            let own = around.map_or(Some(now), |m| m.inverse().map(|back| now.then(&back)));
            let was = self.effects.perspective.take();
            let from = was.as_ref().map_or_else(|| corners(self.flat_box(Affine::IDENTITY)), |p| p.from);
            let old = was.as_ref().map_or(Projective::IDENTITY, |p| p.map);
            let far = (from[2] - from[0]).hypot().max(1e-9);
            // (after a move the maps differ by rounding errors)
            self.effects.perspective = match own {
                Some(m) if from.iter().any(|p| (m.apply(*p) - old.apply(*p)).hypot() > far * 1e-7) => {
                    let w = m.w(center(from)).abs().max(1e-12);
                    Some(Box::new(PerspectiveEffect { from, map: Projective(m.0.map(|x| x / w)) }))
                }
                _ => was,
            };
            self.effects.plane = around.map(|m| Box::new(*m));
        }
        self.fit_corners();
        let m = self.perspective_map();
        for c in self.children_mut() {
            c.keep_look(m.as_ref());
        }
    }

    /// The corners are those of the box again after the object has changed (its text, what a group
    /// holds). The plane stays where it is.
    fn fit_corners(&mut self) {
        let Some(p) = &self.effects.perspective else { return };
        let f = frame(p.from);
        if f.determinant().abs() < 1e-12 {
            return;
        }
        let b = self.flat_box(f);
        let off = (b.x0.abs()).max(b.y0.abs()).max((b.x1 - 1.0).abs()).max((b.y1 - 1.0).abs());
        let from = corners(b).map(|q| f * q);
        // (corners that would be behind the viewer can't be shown)
        let shown = from.iter().all(|q| p.map.w(*q) > 0.05 && self.effects.plane.as_ref().is_none_or(|m| m.w(p.map.apply(*q)) > 0.05));
        if off > 1e-6 && shown && b.width() > 1e-9 && b.height() > 1e-9 {
            self.effects.perspective.as_mut().unwrap().from = from;
        }
    }

    /// Each object of a group gets the perspective of the group as its own.
    pub fn hand_down_perspective(&mut self) {
        if self.effects.perspective.take().is_some() {
            let around = self.effects.plane.clone();
            for c in self.children_mut() {
                c.keep_look(around.as_deref());
            }
        }
    }

    /// A new curve that is drawn as `p` on the page, in a group whose objects are seen in `plane`.
    pub fn drawn_curve(id: ObjId, p: &BezPath, style: Style, plane: Option<Box<Projective>>) -> Object {
        let mut o = Object::new(id, ObjKind::Path(NodePath::new()), Affine::IDENTITY, style);
        o.effects.plane = plane;
        o.become_curve(NodePath::from_bez(p));
        o
    }

    /// The object becomes this curve, as it is drawn on the page: what its effects did to its
    /// shape is part of the curve.
    pub fn become_curve(&mut self, drawn: NodePath) {
        let back = self.effects.plane.as_ref().and_then(|m| m.inverse());
        self.kind = ObjKind::Path(match back {
            Some(back) => NodePath::from_bez(&back.path(&drawn.to_bez())),
            None => drawn,
        });
        self.transform = Affine::IDENTITY;
        self.effects.distort = None;
        self.effects.envelope = None;
        self.effects.perspective = None;
    }
}

impl Document {
    /// After any change: an object that came into a group with a perspective or left it keeps its
    /// look, and the corners of the perspectives are on the boxes of their objects.
    pub fn update_perspectives(&mut self) {
        let on_pages = self.pages.iter_mut().flat_map(|p| &mut p.layers).flat_map(|l| &mut l.objects);
        for o in on_pages.chain(self.symbols.iter_mut().flat_map(|s| &mut s.objects)) {
            o.keep_look(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::{CornerType, EllipseKind, EllipseShape, ImageObj, PolygonKind, PolygonShape, RectShape, SpiralShape};
    use crate::path::NodePath;
    use crate::style::Style;
    use crate::text::{CharFormat, TextObj};
    use kurbo::{ParamCurveNearest, Shape};

    fn near(a: Point, b: Point) -> bool {
        (a - b).hypot() < 1e-6
    }

    /// The points of a path, control points too.
    fn points(p: &BezPath) -> Vec<Point> {
        p.elements()
            .iter()
            .flat_map(|e| match *e {
                PathEl::MoveTo(a) | PathEl::LineTo(a) => vec![a],
                PathEl::QuadTo(a, b) => vec![a, b],
                PathEl::CurveTo(a, b, c) => vec![a, b, c],
                PathEl::ClosePath => vec![],
            })
            .collect()
    }

    fn object(id: u64, kind: ObjKind, at: (f64, f64)) -> Object {
        Object::new(id, kind, Affine::translate(at), Style::default())
    }

    fn rect(id: u64, at: (f64, f64), w: f64, h: f64) -> Object {
        object(id, ObjKind::Rect(RectShape { w, h, radii: [0.0; 4], corner: CornerType::Round }), at)
    }

    fn text(id: u64, at: (f64, f64)) -> Object {
        object(id, ObjKind::Text(TextObj::artistic("Perspective", CharFormat::default())), at)
    }

    /// One object of each kind that can be put in perspective.
    fn every_kind() -> Vec<Object> {
        let ellipse = EllipseShape { w: 80.0, h: 50.0, kind: EllipseKind::Ellipse, start: 90.0, end: 90.0, clockwise: false };
        let polygon = PolygonShape { w: 80.0, h: 60.0, sides: 5, kind: PolygonKind::Star, sharpness: 40.0, nodes: Default::default() };
        let mut curve = BezPath::new();
        curve.move_to((10.0, 10.0));
        curve.curve_to((60.0, -20.0), (90.0, 80.0), (30.0, 90.0));
        curve.quad_to((0.0, 60.0), (10.0, 10.0));
        curve.close_path();
        let clip = ObjKind::PowerClip { frame: Box::new(rect(31, (0.0, 0.0), 50.0, 40.0)), contents: vec![rect(32, (20.0, 10.0), 60.0, 20.0)] };
        vec![
            rect(1, (10.0, 20.0), 100.0, 60.0),
            object(2, ObjKind::Ellipse(ellipse), (40.0, 30.0)),
            object(3, ObjKind::Polygon(polygon), (0.0, 0.0)),
            object(4, ObjKind::Spiral(SpiralShape { w: 70.0, h: 70.0, revolutions: 3.0, logarithmic: false, expansion: 100.0 }), (5.0, 5.0)),
            object(5, ObjKind::Path(NodePath::from_bez(&curve)), (0.0, 0.0)),
            text(6, (50.0, 80.0)),
            object(7, ObjKind::Image(ImageObj { image: 1, w: 90.0, h: 60.0, crop: [0.0, 0.0, 1.0, 1.0], adjust: Default::default() }), (15.0, 25.0)),
            object(8, ObjKind::Group(vec![rect(21, (0.0, 0.0), 40.0, 30.0), text(22, (30.0, 60.0))]), (0.0, 0.0)),
            object(9, clip, (0.0, 0.0)),
        ]
    }

    /// Everything the object draws.
    fn drawn(o: &Object) -> Vec<Point> {
        let mut v = vec![];
        o.walk(&mut |x| v.extend(points(&x.world_path())));
        v
    }

    /// How far the outlines of what two objects draw lie apart, into however many curves they are
    /// divided (that depends on the font and on the scale of the map).
    fn apart(a: &Object, b: &Object) -> f64 {
        let parts = |o: &Object| {
            let mut parts: Vec<BezPath> = vec![];
            o.walk(&mut |x| {
                for el in x.world_path().elements() {
                    if matches!(el, PathEl::MoveTo(_)) {
                        parts.push(BezPath::new());
                    }
                    parts.last_mut().unwrap().push(*el);
                }
            });
            parts.iter().map(|p| p.segments().collect()).collect::<Vec<Vec<PathSeg>>>()
        };
        let (a, b) = (parts(a), parts(b));
        assert_eq!(a.len(), b.len());
        let beside = |a: &[PathSeg], b: &[PathSeg]| {
            let on = a.iter().flat_map(|s| [0.0, 0.25, 0.5, 0.75, 1.0].map(|t| s.eval(t)));
            on.map(|p| b.iter().map(|s| s.nearest(p, 1e-6).distance_sq).fold(f64::MAX, f64::min).sqrt()).fold(0.0, f64::max)
        };
        a.iter().zip(&b).map(|(a, b)| beside(a, b).max(beside(b, a))).fold(0.0, f64::max)
    }

    /// The upper side of the object's perspective made shorter, its left end more.
    fn lean(o: &mut Object) {
        assert!(o.add_perspective());
        let (_, mut q) = o.perspective_corners().unwrap();
        let (w, h) = ((q[1].x - q[0].x), (q[3].y - q[0].y));
        q[0] += Vec2::new(w * 0.3, h * 0.2);
        q[1] += Vec2::new(-w * 0.1, 0.0);
        assert!(o.set_perspective_corners(q));
        let now = o.perspective_corners().unwrap().1;
        assert!((0..4).all(|i| near(now[i], q[i])), "{now:?} {q:?}");
    }

    /// What makes it a perspective and not an envelope: the corners are where they were put, lines
    /// stay lines, and the middle goes to where the diagonals cross.
    #[test]
    fn a_box_seen_from_the_side() {
        let from = corners(Rect::new(100.0, 50.0, 300.0, 150.0));
        let to = [Point::new(120.0, 80.0), Point::new(300.0, 50.0), Point::new(310.0, 160.0), Point::new(90.0, 130.0)];
        let m = Projective::between(from, to).unwrap();
        assert!((0..4).all(|i| near(m.apply(from[i]), to[i])));
        assert!(near(m.apply(Point::new(200.0, 100.0)), cross_point(to[0], to[2], to[1], to[3]).unwrap()));
        assert!((0..4).all(|i| near(m.unapply(to[i]).unwrap(), from[i])));
        // three points of a line are on a line again
        let [a, b, c] = [(110.0, 60.0), (170.0, 90.0), (290.0, 150.0)].map(|p| m.apply(Point::from(p)));
        assert!(((b - a).cross(c - a) / (c - a).hypot()).abs() < 1e-9);
        // no change is no change
        let same = Projective::between(from, from).unwrap();
        assert!(near(same.apply(Point::new(17.0, 230.0)), Point::new(17.0, 230.0)));
        // no plane: three corners on a line
        assert!(Projective::between(from, [to[0], to[1], to[1].midpoint(to[3]), to[3]]).is_none_or(|m| from.iter().any(|p| m.w(*p) < 1e-6)));
    }

    /// A circle in a strong perspective is still as good as the exact curve.
    #[test]
    fn curves_stay_exact() {
        let from = corners(Rect::new(0.0, 0.0, 200.0, 200.0));
        let m = Projective::between(from, [Point::new(90.0, 60.0), Point::new(110.0, 60.0), Point::new(200.0, 200.0), Point::new(0.0, 200.0)]).unwrap();
        let circle = kurbo::Circle::new((100.0, 100.0), 100.0).to_path(1e-6);
        for s in m.path(&circle).segments() {
            for t in 0..=10 {
                let r = (m.unapply(s.eval(t as f64 / 10.0)).unwrap() - Point::new(100.0, 100.0)).hypot();
                assert!((r - 100.0).abs() < 0.02, "{r}");
            }
        }
        // in one from slightly aside it needs few nodes, and the letters of a text no more than flat
        let m = Projective::between(from, [Point::new(10.0, 0.0), Point::new(190.0, 0.0), Point::new(200.0, 200.0), Point::new(0.0, 200.0)]).unwrap();
        let round = kurbo::Circle::new((100.0, 100.0), 100.0).to_path(0.01);
        assert!(m.path(&round).elements().len() <= round.elements().len() * 2, "{}", m.path(&round).elements().len());
        let letters = text(1, (20.0, 100.0)).world_path();
        assert_eq!(m.path(&letters).elements().len(), letters.elements().len());
        // lines get no more nodes
        let square = Rect::new(20.0, 20.0, 180.0, 180.0).to_path(0.1);
        assert_eq!(m.path(&square).elements().len(), square.elements().len());
    }

    /// What reaches behind the viewer is cut off, not turned inside out.
    #[test]
    fn nothing_from_behind_the_viewer() {
        let from = corners(Rect::new(0.0, 0.0, 100.0, 100.0));
        // the lower side is near: under it the plane soon passes the viewer
        let m = Projective::between(from, [Point::new(40.0, 0.0), Point::new(60.0, 0.0), Point::new(100.0, 100.0), Point::new(0.0, 100.0)]).unwrap();
        assert!(m.w(Point::new(50.0, 200.0)) < 0.0);
        for (p, closed) in [(Rect::new(10.0, 10.0, 90.0, 400.0).to_path(0.1), true), (kurbo::Circle::new((50.0, 150.0), 140.0).to_path(0.1), true), (kurbo::Line::new((50.0, 20.0), (60.0, 300.0)).to_path(0.1), false)] {
            let q = m.path(&p);
            assert_eq!(matches!(q.elements().last(), Some(PathEl::ClosePath)), closed);
            let far = 100.0 / NEAR * 5.0;
            assert!(!q.elements().is_empty() && points(&q).iter().all(|p| p.is_finite() && p.y > -1.0 && p.x.abs() < far && p.y < far), "{q:?}");
        }
        assert!(m.path(&Rect::new(10.0, 300.0, 90.0, 400.0).to_path(0.1)).elements().is_empty());
    }

    /// #189: the perspective goes along when the object is moved, turned, scaled, slanted or
    /// mirrored, whatever the object is.
    #[test]
    fn it_follows_the_object() {
        let about = |a: Affine| Affine::translate((60.0, 40.0)) * a * Affine::translate((-60.0, -40.0));
        let changes = [Affine::translate((13.0, -7.0)), about(Affine::rotate(0.6)), about(Affine::scale_non_uniform(2.0, 0.5)), about(Affine::skew(0.4, 0.0)), about(Affine::scale_non_uniform(-1.0, 1.0))];
        for flat in every_kind() {
            let mut o = flat.clone();
            lean(&mut o);
            assert!(drawn(&o).iter().zip(drawn(&flat)).any(|(a, b)| !near(*a, b)), "{} doesn't change", o.kind.type_name());
            for a in changes {
                // the drawing as it was, moved as a drawing, not as an object
                let mut before = object(0, ObjKind::Group(vec![]), (0.0, 0.0));
                let mut parts = vec![];
                o.walk(&mut |x| parts.push(object(0, ObjKind::Path(NodePath::from_bez(&(a * x.world_path()))), (0.0, 0.0))));
                before.kind = ObjKind::Group(parts);
                let was = o.perspective_corners().unwrap().1;
                o.apply_transform(a);
                let off = apart(&before, &o);
                // each curve may be EXACT beside the right one, and the drawing is up to twice as
                // large (a spiral is drawn a little differently at another size, flat ones too)
                let most = if matches!(o.kind, ObjKind::Spiral(_)) { 0.1 } else { 3.0 * EXACT };
                assert!(off < most, "{} {a:?}: {off}", o.kind.type_name());
                assert!((0..4).all(|i| near(a * was[i], o.perspective_corners().unwrap().1[i])));
            }
            // away again, it is the plain object where it is now
            assert!(o.clear_perspective());
            let mut want = flat.clone();
            changes.iter().for_each(|a| want.apply_transform(*a));
            assert_eq!(o, want);
        }
    }

    /// The box of the object, its bounds and its hit area are the ones drawn.
    #[test]
    fn bounds_and_hits_are_those_drawn() {
        for mut o in every_kind() {
            lean(&mut o);
            let b = o.bounds();
            let (_, q) = o.perspective_corners().unwrap();
            assert!(b.x0 > q[3].x - 0.1 && b.x1 < q[2].x + 0.1 && b.y1 < q[2].y + 0.1 && b.y0 > q[1].y - 0.1, "{} {b:?} {q:?}", o.kind.type_name());
        }
        let doc = Document::default();
        for mut o in [rect(1, (100.0, 100.0), 200.0, 100.0), every_kind().remove(6), text(6, (100.0, 100.0))] {
            let flat = o.bounds();
            lean(&mut o);
            o.style.fill = crate::Fill::Solid(crate::Color::BLACK);
            let (_, q) = o.perspective_corners().unwrap();
            assert!(doc.hit_body(&o, q[0] + (q[2] - q[0]) * 0.1, 0.0, true), "{}", o.kind.type_name());
            assert!(!doc.hit_body(&o, Point::new(flat.x0 + 1.0, flat.y0 + 1.0), 0.0, true), "{}", o.kind.type_name());
        }
    }

    /// A group is put in perspective as a whole, also one with a perspective inside; the group's
    /// goes away and comes back without touching the other.
    #[test]
    fn groups_as_a_whole() {
        let mut inner = object(10, ObjKind::Group(vec![rect(1, (0.0, 0.0), 40.0, 30.0), text(2, (10.0, 60.0))]), (0.0, 0.0));
        lean(&mut inner);
        let mut single = rect(3, (100.0, 20.0), 50.0, 50.0);
        lean(&mut single);
        let flat = object(11, ObjKind::Group(vec![inner, single, rect(4, (60.0, 90.0), 30.0, 30.0)]), (0.0, 0.0));
        let mut o = flat.clone();
        assert!(o.add_perspective());
        assert_eq!(drawn(&o).len(), drawn(&flat).len());
        assert!(drawn(&o).iter().zip(drawn(&flat)).all(|(a, b)| near(*a, b)), "nothing moves yet");
        let (from, mut q) = o.perspective_corners().unwrap();
        assert!(near(from[0], flat.bounds().origin()));
        q[1] += Vec2::new(-10.0, 25.0);
        q[2] += Vec2::new(-10.0, -25.0);
        assert!(o.set_perspective_corners(q));
        let m = Projective::between(from, q).unwrap();
        // every line is where the plane of the group puts it
        for (a, b) in o.children().iter().zip(flat.children()) {
            for (a, b) in drawn(a).iter().zip(drawn(b)).filter(|_| a.kind.type_name() == "Rectangle") {
                assert!(near(*a, m.apply(b)), "{a:?} {b:?}");
            }
        }
        // the corners of the one inside are drawn on that plane, and can be put elsewhere there
        let shown = o.children()[0].perspective_corners().unwrap().1;
        let own = flat.children()[0].perspective_corners().unwrap().1;
        assert!((0..4).all(|i| near(shown[i], m.apply(own[i]))));
        let mut to = shown;
        to[2] += Vec2::new(6.0, 4.0);
        let k = o.children_mut().remove(0);
        assert!(k.set_perspective_corners(to) && near(k.perspective_corners().unwrap().1[2], to[2]));
        assert!(k.set_perspective_corners(shown));
        assert!(o.clear_perspective());
        assert!(drawn(&o).iter().zip(drawn(&flat)).all(|(a, b)| near(*a, b)));
        assert!(o.children().iter().all(|c| c.effects.plane.is_none()));
    }

    /// A drawing with these objects on its first layer.
    fn drawing(objects: Vec<Object>) -> Document {
        let mut doc = Document::default();
        let top = doc.pages[0].layers.len() - 1;
        doc.reserve_ids_below(100);
        doc.pages[0].layers[top].objects = objects;
        doc
    }

    /// An object that leaves a group with a perspective, comes into one or is moved in it looks the
    /// same, and what the group did to it is a perspective of its own.
    #[test]
    fn objects_keep_their_look_in_and_out_of_groups() {
        let mut inner = object(10, ObjKind::Group(vec![rect(2, (50.0, 10.0), 40.0, 30.0), text(3, (0.0, 90.0))]), (0.0, 0.0));
        lean(&mut inner);
        let mut outer = object(12, ObjKind::Group(vec![inner, rect(5, (0.0, 100.0), 120.0, 20.0)]), (0.0, 0.0));
        lean(&mut outer);
        let mut doc = drawing(vec![outer.clone(), rect(6, (20.0, 20.0), 30.0, 30.0)]);
        doc.update_perspectives();
        assert_eq!(doc.find(12), Some(&outer), "nothing to do");
        let looks = |doc: &Document| [2, 3, 5, 6].map(|id| doc.find(id).unwrap().clone());
        let same = |a: &[Object; 4], b: &[Object; 4]| a.iter().zip(b).all(|(a, b)| apart(a, b) < 0.02);
        let before = looks(&doc);
        // out of the outer group
        crate::ops::ungroup(&mut doc, &[12], false);
        doc.update_perspectives();
        assert!(same(&looks(&doc), &before));
        assert!(doc.find(5).unwrap().effects.perspective.is_some() && doc.find(5).unwrap().effects.plane.is_none());
        assert!(doc.find(10).unwrap().effects.plane.is_none() && doc.find(2).unwrap().effects.perspective.is_none());
        // out of the inner one
        crate::ops::ungroup(&mut doc, &[10], false);
        doc.update_perspectives();
        assert!(same(&looks(&doc), &before));
        assert!([2, 3, 5].iter().all(|id| doc.find(*id).unwrap().effects.plane.is_none() && doc.find(*id).unwrap().perspective_corners().is_some()));
        assert!(doc.find(6).unwrap().effects.is_empty());
        // into a group with a perspective
        doc = drawing(vec![outer, rect(6, (20.0, 20.0), 30.0, 30.0)]);
        let o = doc.remove(6).unwrap();
        if let ObjKind::Group(c) = &mut doc.find_mut(10).unwrap().kind {
            c.push(o);
        }
        doc.update_perspectives();
        assert!(same(&looks(&doc), &before));
        assert_eq!(doc.find(6).unwrap().effects.plane, doc.find(2).unwrap().effects.plane);
        // moved in it
        doc.find_mut(2).unwrap().apply_transform(Affine::translate((15.0, 4.0)));
        let moved = looks(&doc);
        doc.update_perspectives();
        assert!(same(&looks(&doc), &moved) && !same(&moved, &before));
        assert_eq!(doc.find(6).unwrap().effects.plane, doc.find(2).unwrap().effects.plane);
        // and everything flat again without them
        for id in [12, 10, 2, 6] {
            assert!(doc.find_mut(id).unwrap().clear_perspective());
        }
        doc.update_perspectives();
        assert!(doc.find(12).unwrap().perspective_map().is_none() && doc.find(3).unwrap().effects.is_empty());
    }

    /// The corners stay around the object when it changes, on the plane where they were.
    #[test]
    fn the_corners_follow_the_box() {
        let mut t = text(1, (50.0, 80.0));
        lean(&mut t);
        t.apply_transform(Affine::rotate(0.4));
        let mut doc = drawing(vec![t]);
        doc.update_perspectives();
        let (a, _) = doc.find(1).unwrap().perspective_corners().unwrap();
        let map = doc.find(1).unwrap().perspective_map();
        if let ObjKind::Text(t) = &mut doc.find_mut(1).unwrap().kind {
            t.content.push_str(" view");
        }
        doc.update_perspectives();
        let (b, _) = doc.find(1).unwrap().perspective_corners().unwrap();
        assert!(near(a[0], b[0]) && near(a[3], b[3]) && (b[1] - b[0]).hypot() > (a[1] - a[0]).hypot() * 1.2);
        assert!((b[1] - b[0]).cross(a[1] - a[0]).abs() < 1e-6);
        assert_eq!(doc.find(1).unwrap().perspective_map(), map);
    }

    /// Convert to Curves, Break Apart, Erase and Crop make the perspective part of the curves.
    #[test]
    fn it_becomes_part_of_the_curves() {
        let look = |o: &Object| o.bounds();
        let close = |a: Rect, b: Rect| (a.x0 - b.x0).abs() + (a.y0 - b.y0).abs() + (a.x1 - b.x1).abs() + (a.y1 - b.y1).abs() < 0.2;
        for mut o in every_kind().into_iter().filter(|o| !matches!(o.kind, ObjKind::Image(_))) {
            o.id = 1;
            lean(&mut o);
            // the ink of a text is smaller than its frame
            let was = crate::object::union_bounds(drawn_paths(&o).iter().map(|p| p.bounding_box()));
            let mut doc = drawing(vec![o.clone()]);
            assert_eq!(crate::ops::convert_to_curves(&mut doc, &[1]), vec![1]);
            doc.update_perspectives();
            let c = doc.find(1).unwrap();
            let mut left = 0;
            c.walk(&mut |x| left += x.effects.warps_geometry() as usize + (!x.is_container() && !matches!(x.kind, ObjKind::Path(_))) as usize);
            assert_eq!(left, 0, "{}", o.kind.type_name());
            let now = crate::object::union_bounds(drawn_paths(c).iter().map(|p| p.bounding_box()));
            assert!(close(now, was), "{}: {now:?} {was:?}", o.kind.type_name());
        }
        // text in several colors as well
        let mut t = text(1, (50.0, 80.0));
        if let ObjKind::Text(t) = &mut t.kind {
            t.apply_format(0, 3, |f| f.color = Some(crate::Color::WHITE));
        }
        lean(&mut t);
        let was = t.world_path().bounding_box();
        let mut doc = drawing(vec![t.clone()]);
        crate::ops::convert_to_curves(&mut doc, &[1]);
        assert!(close(look(doc.find(1).unwrap()), was), "{:?} {was:?}", look(doc.find(1).unwrap()));
        // one curve per letter part, each where it was drawn
        let mut doc = drawing(vec![t]);
        let parts = crate::ops::break_apart(&mut doc, &[1]);
        doc.update_perspectives();
        assert!(parts.len() > 5 && close(crate::object::union_bounds(parts.iter().map(|id| look(doc.find(*id).unwrap()))), was));
        // cut by a crop and by the eraser
        let mut r = rect(1, (100.0, 100.0), 200.0, 100.0);
        lean(&mut r);
        let b = r.bounds();
        // (its upper side goes from (160, 120) to (280, 100))
        let mut doc = drawing(vec![r]);
        let left = Rect::new(b.x0, 120.0 - 20.0 * 40.0 / 120.0, b.center().x, b.y1);
        assert!(close(b, Rect::new(100.0, 100.0, 300.0, 200.0)));
        crate::ops::crop(&mut doc, 0, &[1], Rect::new(b.x0, b.y0, b.center().x, b.y1));
        assert!(close(look(doc.find(1).unwrap()), left), "{:?}", look(doc.find(1).unwrap()));
        crate::ops::erase(&mut doc, 0, &[Point::new(b.x0, b.y1), Point::new(b.center().x, b.y1)], 20.0);
        let rest = look(doc.find(1).unwrap());
        assert!((rest.y1 - (b.y1 - 10.0)).abs() < 0.2 && (rest.y0 - left.y0).abs() < 0.2, "{rest:?}");
    }

    /// The knife and Virtual Segment Delete cut a curve where it is drawn, and a text lines up by
    /// the baseline that is drawn.
    #[test]
    fn other_tools_go_by_what_is_drawn() {
        let mut open = BezPath::new();
        open.move_to((100.0, 100.0));
        open.line_to((300.0, 200.0));
        open.line_to((300.0, 120.0));
        let mut o = object(1, ObjKind::Path(NodePath::from_bez(&open)), (0.0, 0.0));
        lean(&mut o);
        let [a, b, c] = points(&o.world_path())[..] else { panic!() };
        let mid = a.lerp(b, 0.3);
        // (the knife finds its place on a segment to a 32nd of it)
        let close = (b - a).hypot() / 32.0;
        assert!((mid - Point::new(100.0, 100.0).lerp(Point::new(300.0, 200.0), 0.3)).hypot() > 5.0 * close);
        let cut = [mid + Vec2::new(0.0, -20.0), mid + Vec2::new(0.0, 20.0)];
        let straight = |doc: &mut Document| crate::ops::knife(doc, 0, cut[0], cut[1]);
        let along = |doc: &mut Document| crate::ops::knife_path(doc, 0, &cut, crate::ops::KnifeOpts { auto_close: true, ..Default::default() });
        for knife in [&straight as &dyn Fn(&mut Document) -> Vec<u64>, &along] {
            let mut doc = drawing(vec![o.clone()]);
            let parts = knife(&mut doc);
            assert_eq!(parts.len(), 2);
            let ends: Vec<Point> = parts.iter().flat_map(|id| points(&doc.find(*id).unwrap().world_path())).collect();
            assert!([a, mid, mid, b, c].iter().zip(&ends).all(|(p, q)| (*p - *q).hypot() < close), "{ends:?}");
        }
        let mut doc = drawing(vec![o]);
        assert!(crate::ops::virtual_cut_at(&doc, 0, Point::new(200.0, 150.0), 1.0).is_none(), "the curve without its perspective");
        let hit = crate::ops::virtual_cut_at(&doc, 0, mid, 1.0).unwrap();
        crate::ops::apply_virtual_cut(&mut doc, &hit);
        let left = points(&doc.find(1).unwrap().world_path());
        assert!(left.len() == 2 && near(left[0], b) && near(left[1], c), "{left:?}");
        // the drawn baseline comes to the line asked for
        let mut t = text(1, (50.0, 80.0));
        lean(&mut t);
        let mut doc = drawing(vec![t]);
        crate::ops::align_ex(&mut doc, &[1], crate::ops::Align::Bottom, crate::ops::AlignTo::Point(0.0, 300.0), 0, false, crate::ops::TextSource::FirstBaseline);
        let t = doc.find(1).unwrap();
        let ObjKind::Text(x) = &t.kind else { unreachable!() };
        let line = crate::text::layout(x).lines[0].clone();
        assert!((t.drawn_point(Point::new(line.x0, line.baseline)).y.max(t.drawn_point(Point::new(line.x1, line.baseline)).y) - 300.0).abs() < 1e-6);
    }

    fn drawn_paths(o: &Object) -> Vec<BezPath> {
        let mut v = vec![];
        o.walk(&mut |x| v.push(x.world_path()));
        v.retain(|p| !p.elements().is_empty());
        v
    }

    /// Copied, the perspective fits the box of the other object, also from one turned upside down.
    #[test]
    fn copies_fit_the_other_box() {
        let mut a = rect(1, (100.0, 100.0), 200.0, 100.0);
        lean(&mut a);
        let share = |o: &Object| {
            let (from, to) = o.perspective_corners().unwrap();
            let b = corners(Rect::from_points(upright(from)[0], upright(from)[2]));
            let m = Projective::between(from, to).unwrap();
            b.map(|p| (m.apply(p) - b[0]).to_point()).map(|p| Point::new(p.x / (b[1].x - b[0].x), p.y / (b[3].y - b[0].y)))
        };
        let mut b = object(2, ObjKind::Group(vec![rect(3, (10.0, 0.0), 30.0, 60.0)]), (0.0, 0.0));
        for a in [a.clone(), { a.apply_transform(Affine::rotate(std::f64::consts::PI)); a }] {
            assert!(b.copy_perspective(a.effects.perspective.as_ref().unwrap()));
            assert_eq!(b.perspective_corners().unwrap().0, corners(Rect::new(10.0, 0.0, 40.0, 60.0)));
            let (x, y) = (share(&a), share(&b));
            assert!((0..4).all(|i| near(x[i], y[i])), "{x:?} {y:?}");
        }
        assert!(!object(4, ObjKind::Symbol(1), (0.0, 0.0)).copy_perspective(b.effects.perspective.as_ref().unwrap()));
    }

    /// Ctrl keeps a corner to one axis, Ctrl+Shift moves the one across it the other way, and the
    /// corners never fold over.
    #[test]
    fn dragging_a_corner() {
        let q = corners(Rect::new(0.0, 0.0, 100.0, 60.0));
        assert_eq!(drag_corner(q, 0, Vec2::new(5.0, 9.0), false, false)[0], Point::new(5.0, 9.0));
        assert_eq!(drag_corner(q, 0, Vec2::new(5.0, 9.0), true, false)[0], Point::new(0.0, 9.0));
        let m = drag_corner(q, 0, Vec2::new(20.0, 9.0), true, true);
        assert_eq!((m[0], m[1], m[2], m[3]), (Point::new(20.0, 0.0), Point::new(80.0, 0.0), q[2], q[3]));
        let m = drag_corner(q, 2, Vec2::new(2.0, -10.0), true, true);
        assert_eq!((m[0], m[1], m[2], m[3]), (q[0], Point::new(100.0, 10.0), Point::new(100.0, 50.0), q[3]));
        // over the opposite corner: it stops on the way
        let far = drag_corner(q, 0, Vec2::new(300.0, 200.0), false, false);
        let held = within_reach(q, q, far);
        assert!(seen(q, held) && held[0].x > 20.0 && held[0].x < 60.0, "{held:?}");
        assert_eq!(within_reach(q, q, drag_corner(q, 0, Vec2::new(-30.0, -20.0), false, false))[0], Point::new(-30.0, -20.0));
        // a box turned by hand (its corners go around the other way) can be dragged as well
        let turned = [q[1], q[0], q[3], q[2]];
        assert!(seen(turned, drag_corner(turned, 0, Vec2::new(-10.0, 5.0), false, false)));
    }

    #[test]
    fn dragging_a_vanishing_point() {
        let q = corners(Rect::new(0.0, 0.0, 100.0, 60.0));
        assert_eq!(vanishing_points(q), [None, None]);
        // the right side shorter: the upper and lower side meet on the right
        let q = [q[0], Point::new(100.0, 10.0), Point::new(100.0, 50.0), q[3]];
        let [Some(v), None] = vanishing_points(q) else { panic!("{:?}", vanishing_points(q)) };
        assert!(near(v, Point::new(300.0, 30.0)));
        // farther away the right side grows; the left one stays, and nothing leaves its line
        let n = drag_vanishing_point(q, 0, Point::new(500.0, 30.0)).unwrap();
        assert!(near(n[0], q[0]) && near(n[3], q[3]) && near(n[1], Point::new(100.0, 6.0)) && near(n[2], Point::new(100.0, 54.0)), "{n:?}");
        let n = drag_vanishing_point(q, 0, Point::new(300.0, -40.0)).unwrap();
        assert!(near(vanishing_points(n)[0].unwrap(), Point::new(300.0, -40.0)) && vanishing_points(n)[1].is_none());
        // two of them: one is dragged, the other stays
        let q = [Point::new(10.0, 5.0), Point::new(95.0, 12.0), Point::new(100.0, 50.0), Point::new(0.0, 60.0)];
        let (h, v) = (vanishing_points(q)[0].unwrap(), vanishing_points(q)[1].unwrap());
        let n = drag_vanishing_point(q, 1, v + Vec2::new(15.0, -30.0)).unwrap();
        assert!(near(vanishing_points(n)[0].unwrap(), h) && near(vanishing_points(n)[1].unwrap(), v + Vec2::new(15.0, -30.0)));
        assert!(drag_vanishing_point(corners(Rect::new(0.0, 0.0, 9.0, 9.0)), 0, h).is_none());
    }

    /// What can't be put in perspective, on its own or in a group.
    #[test]
    fn not_for_everything() {
        let p = object(1, ObjKind::Text(TextObj::paragraph("Frame", 100.0, 50.0, CharFormat::default())), (0.0, 0.0));
        let mut g = object(2, ObjKind::Group(vec![rect(3, (0.0, 0.0), 10.0, 10.0), p.clone()]), (0.0, 0.0));
        assert_eq!(g.without_perspective().map(|o| o.id), Some(1));
        assert!(!g.add_perspective() && g.effects.is_empty() && !p.clone().add_perspective());
        assert!(every_kind().iter().all(|o| o.without_perspective().is_none()));
    }

    /// Drawings from before have no perspective, and one with it comes back the same.
    #[test]
    fn stored_with_the_drawing() {
        let mut o = every_kind().remove(7);
        let old = serde_json::to_string(&o).unwrap().replace(",\"perspective\":null,\"plane\":null", "");
        assert!(!old.contains("plane"));
        assert_eq!(serde_json::from_str::<Object>(&old).unwrap(), o);
        lean(&mut o);
        // (the last digit of a number may be another one)
        let back = serde_json::from_str::<Object>(&serde_json::to_string(&o).unwrap()).unwrap();
        assert!(drawn(&back).iter().zip(drawn(&o)).all(|(a, b)| near(*a, b)) && drawn(&back).len() == drawn(&o).len());
        assert!((0..4).all(|i| near(back.perspective_corners().unwrap().1[i], o.perspective_corners().unwrap().1[i])));
        // nothing changes in it when something else does
        let mut doc = drawing(vec![back.clone()]);
        doc.update_perspectives();
        assert_eq!(doc.find(back.id), Some(&back));
    }
}
