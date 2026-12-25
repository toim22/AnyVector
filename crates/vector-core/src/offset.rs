//! The outline of a shape moved outwards or inwards by a distance: what contours are made of.
//!
//! Every edge pushes out a strip on one side only, the strips are joined round the corners that
//! open to that side, and everything is merged with the shape. (A stroke has corners on both of
//! its sides: the ones inside a letter reach through its thin parts and come out as spikes.)
//! Flattened points keep the direction the curve runs in, so what comes out of the merging is
//! turned back into curves with the nodes of the original.

use crate::geom::{self, Contours};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use kurbo::{BezPath, CubicBez, ParamCurve, ParamCurveDeriv, ParamCurveExtrema, PathEl, PathSeg, Point, Rect, Shape, Vec2};
use std::collections::HashMap;

/// How an offset goes round a corner that opens to its side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Corner {
    /// Pointed, up to so many times the distance from the corner; a sharper one is cut off
    /// square, at the distance itself.
    Miter(f64),
    Round,
    Bevel,
}

/// A point of a flattened outline and the directions the outline comes in and leaves by.
#[derive(Clone, Copy, Debug)]
struct Pt {
    p: Point,
    tin: Vec2,
    tout: Vec2,
    /// A node of the original outline, not a point in between.
    node: bool,
}

type Ring = Vec<Pt>;

/// A shape ready to be moved: its outlines without overlaps, the outer ones turning one way and
/// the holes the other.
pub struct Silhouette {
    rings: Vec<Ring>,
    /// Open subpaths move out on both sides; the area between their ends counts as theirs.
    open: BezPath,
    open_area: Vec<Ring>,
    walls: Walls,
    tol: f64,
    step: f64,
}

impl Silhouette {
    /// One shape made of several paths, each with its fill rule (true: even-odd). `reach` is the
    /// farthest distance it will be moved by: curves are divided finely enough for it.
    pub fn new(parts: &[(BezPath, bool)], reach: f64) -> Silhouette {
        let bb = parts.iter().filter(|p| !p.0.elements().is_empty()).map(|p| p.0.bounding_box()).reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO);
        let size = bb.width().max(bb.height()).max(1e-3);
        let tol = ((size + reach.abs()) / 8000.0).clamp(0.005, 0.1);
        // the turn from point to point: moving the curve away bends its chord off by half of that
        let step = (4.0 * tol / reach.abs().max(1e-9)).sqrt().clamp(0.02, 0.15);
        let (mut rings, mut open, mut open_area) = (vec![], BezPath::new(), vec![]);
        for (path, even_odd) in parts {
            let rule = if *even_odd { FillRule::EvenOdd } else { FillRule::NonZero };
            let (mut closed, mut gaps, mut lines) = (vec![], vec![], vec![]);
            for sub in geom::subpaths(path) {
                let Some((ring, is_closed)) = flatten(&sub, tol, step) else { continue };
                if is_closed {
                    closed.push(ring);
                    lines.extend(sub.elements().iter().copied());
                } else {
                    open.extend(sub.elements().iter().copied());
                    gaps.push(ring);
                }
            }
            let area = merge(&closed, rule);
            if area.is_empty() {
                // closed, but only there and back along a line
                open.extend(lines);
            }
            rings.extend(area);
            open_area.extend(merge(&gaps, rule));
        }
        if parts.len() > 1 {
            rings = merge(&rings, FillRule::NonZero);
            open_area = merge(&open_area, FillRule::NonZero);
        }
        let walls = Walls::new(&rings, 2.0 * tol);
        Silhouette { rings, open, open_area, walls, tol, step }
    }

    /// How many points it was flattened to.
    pub fn points(&self) -> usize {
        self.rings.iter().chain(&self.open_area).map(|r| r.len()).sum()
    }

    /// The shape moved outwards (`d` above 0) or inwards, as curves; empty when nothing is left.
    pub fn offset(&self, d: f64, corner: Corner) -> BezPath {
        if d.abs() < 1e-9 {
            return self.path(&self.rings);
        }
        // counting how often a point is covered: outwards the shape once and once more by each
        // strip, inwards the shape's inside minus once and up again by each strip
        let rule = if d > 0.0 { FillRule::NonZero } else { FillRule::Negative };
        let mut found = merge(&self.moved(d, corner), rule);
        if !self.open.elements().is_empty() {
            let mut parts = self.band(d, corner);
            parts.extend(self.open_area.iter().map(|r| if d > 0.0 { r.clone() } else { reversed(r) }));
            let more = merge(&parts, rule);
            found = if found.is_empty() {
                more
            } else {
                found.extend(more);
                merge(&found, FillRule::NonZero)
            };
        }
        self.path(&found)
    }

    /// The box around the shape moved outwards by `d`: the strips reach that far, merged or not.
    pub fn reach(&self, d: f64, corner: Corner) -> Option<Rect> {
        let d = d.max(0.0);
        let mut all = self.moved(d.max(1e-9), corner);
        if !self.open.elements().is_empty() {
            all.extend(self.band(d.max(1e-9), corner));
        }
        let mut b: Option<Rect> = None;
        for p in all.iter().flatten() {
            let r = Rect::from_points(p.p, p.p);
            b = Some(b.map_or(r, |b| b.union(r)));
        }
        b
    }

    /// Every outline with its strips on one side, not merged yet.
    fn moved(&self, d: f64, corner: Corner) -> Vec<Ring> {
        let strips = |r: &Ring| strips(r, d.abs(), corner, self.step, &self.walls);
        self.rings.iter().map(|r| if d > 0.0 { strips(r) } else { strips(&reversed(r)) }).collect()
    }

    /// The band along the open subpaths, `d` to each side.
    fn band(&self, d: f64, corner: Corner) -> Vec<Ring> {
        let (join, limit) = match corner {
            Corner::Miter(l) => (kurbo::Join::Miter, l),
            Corner::Round => (kurbo::Join::Round, 4.0),
            Corner::Bevel => (kurbo::Join::Bevel, 4.0),
        };
        let st = kurbo::Stroke::new(d.abs() * 2.0).with_join(join).with_miter_limit(limit).with_caps(kurbo::Cap::Butt);
        let s = kurbo::stroke(self.open.elements().iter().copied(), &st, &Default::default(), self.tol);
        let rings: Vec<Ring> = geom::subpaths(&s).iter().filter_map(|p| flatten(p, self.tol, self.step)).map(|r| r.0).collect();
        merge(&rings, FillRule::NonZero)
    }

    fn path(&self, rings: &[Ring]) -> BezPath {
        let mut bp = BezPath::new();
        for r in rings {
            curves(r, (self.tol / 2.0).max(0.01), &mut bp);
        }
        bp
    }
}

/// The side a strip goes to: the right of the direction, which is outside for outlines as
/// `merge` returns them.
fn normal(t: Vec2) -> Vec2 {
    Vec2::new(t.y, -t.x)
}

fn unit(v: Vec2) -> Vec2 {
    let l = v.hypot();
    if l > 1e-12 {
        v / l
    } else {
        Vec2::ZERO
    }
}

fn reversed(r: &Ring) -> Ring {
    r.iter().rev().map(|p| Pt { p: p.p, tin: -p.tout, tout: -p.tin, node: p.node }).collect()
}

// ---- flattening ----

/// One subpath as points, and whether it is closed; an open one's last point is kept.
fn flatten(sub: &BezPath, tol: f64, step: f64) -> Option<(Ring, bool)> {
    let mut out: Ring = vec![];
    for seg in sub.segments() {
        let c = match seg {
            PathSeg::Line(l) => {
                let t = unit(l.p1 - l.p0);
                if t != Vec2::ZERO {
                    start(&mut out, l.p0, t);
                    out.push(Pt { p: l.p1, tin: t, tout: Vec2::ZERO, node: true });
                }
                continue;
            }
            PathSeg::Quad(q) => q.raise(),
            PathSeg::Cubic(c) => c,
        };
        let [t0, t1] = end_directions(&c);
        if t0 == Vec2::ZERO {
            continue;
        }
        start(&mut out, c.p0, t0);
        // a point where the curve reaches farthest: the box round the moved one is exact
        let mut from = 0.0;
        for t in c.extrema().into_iter().filter(|t| *t > 1e-4 && *t < 1.0 - 1e-4).chain([1.0]) {
            let part = c.subsegment(from..t);
            divide(&part, tol, step, 11, &mut out);
            let d = unit(part.p3 - part.p2);
            if t < 1.0 && d != Vec2::ZERO {
                out.push(Pt { p: part.p3, tin: d, tout: d, node: false });
            }
            from = t;
        }
        out.push(Pt { p: c.p3, tin: t1, tout: Vec2::ZERO, node: true });
    }
    if out.len() < 2 {
        return None;
    }
    let (first, last) = (out[0].p, out[out.len() - 1]);
    let closed = matches!(sub.elements().last(), Some(PathEl::ClosePath)) || (first - last.p).hypot() < 1e-6;
    if closed && (first - last.p).hypot() < 1e-6 {
        out.pop();
        out[0].tin = last.tin;
    } else {
        // the gap of an open subpath, closed straight
        let t = unit(first - last.p);
        out[0].tin = t;
        out.last_mut().unwrap().tout = t;
    }
    Some((out, closed))
}

fn start(out: &mut Ring, p: Point, t: Vec2) {
    match out.last_mut() {
        Some(l) => l.tout = t,
        None => out.push(Pt { p, tin: Vec2::ZERO, tout: t, node: true }),
    }
}

/// The directions a curve sets off in and arrives in, past handles of no length.
fn end_directions(c: &CubicBez) -> [Vec2; 2] {
    let first = |v: [Vec2; 3]| v.into_iter().find(|d| d.hypot() > 1e-9).map(unit).unwrap_or(Vec2::ZERO);
    [first([c.p1 - c.p0, c.p2 - c.p0, c.p3 - c.p0]), first([c.p3 - c.p2, c.p3 - c.p1, c.p3 - c.p0])]
}

/// The points between a curve's ends: halved until it neither turns nor bows much.
fn divide(c: &CubicBez, tol: f64, step: f64, depth: u32, out: &mut Ring) {
    let hull = [c.p1 - c.p0, c.p2 - c.p1, c.p3 - c.p2];
    let mut turn = 0.0;
    let mut last = Vec2::ZERO;
    for d in hull.into_iter().filter(|d| d.hypot() > 1e-9) {
        if last != Vec2::ZERO {
            turn += last.cross(d).atan2(last.dot(d)).abs();
        }
        last = d;
    }
    let bow = geom::dist_point_segment(c.p1, c.p0, c.p3).max(geom::dist_point_segment(c.p2, c.p0, c.p3)) * 0.75;
    if depth == 0 || (turn <= step && bow <= tol / 2.0) {
        return;
    }
    let (a, b) = c.subdivide();
    divide(&a, tol, step, depth - 1, out);
    let t = unit(b.p1 - a.p2);
    out.push(Pt { p: a.p3, tin: t, tout: t, node: false });
    divide(&b, tol, step, depth - 1, out);
}

// ---- merging ----

/// The area the outlines cover by a fill rule, without overlaps. Its points are looked up among
/// the ones that went in, for the directions the outline runs in there.
fn merge(rings: &[Ring], rule: FillRule) -> Vec<Ring> {
    let polys: Contours = rings.iter().filter(|r| r.len() > 2).map(|r| r.iter().map(|p| [p.p.x, p.p.y]).collect()).collect();
    if polys.is_empty() {
        return vec![];
    }
    let none: Contours = vec![];
    let shapes = polys.overlay(&none, OverlayRule::Subject, rule);
    let known = Known::new(rings);
    let mut out = vec![];
    for c in shapes.into_iter().flatten() {
        let n = c.len();
        let area: f64 = (0..n).map(|i| c[i][0] * c[(i + 1) % n][1] - c[(i + 1) % n][0] * c[i][1]).sum::<f64>() / 2.0;
        let round: f64 = (0..n).map(|i| (c[(i + 1) % n][0] - c[i][0]).hypot(c[(i + 1) % n][1] - c[i][1])).sum();
        // not slivers that nobody sees either
        if n < 3 || area.abs() < 1e-3 + 1e-4 * round {
            continue;
        }
        let p = |i: usize| Point::new(c[i % n][0], c[i % n][1]);
        let mut ring: Ring = (0..n).map(|i| known.at(p(i), unit(p(i) - p(i + n - 1)), unit(p(i + 1) - p(i)))).collect();
        // where two outlines cross nothing is known: the edge's own direction, bent as much as
        // its other end is
        for i in 0..n {
            let j = (i + 1) % n;
            let e = unit(ring[j].p - ring[i].p);
            let bent = |t: Vec2| e * (2.0 * t.dot(e)) - t;
            match (ring[i].tout == Vec2::ZERO, ring[j].tin == Vec2::ZERO) {
                (true, true) => (ring[i].tout, ring[j].tin) = (e, e),
                (true, false) => ring[i].tout = bent(ring[j].tin),
                (false, true) => ring[j].tin = bent(ring[i].tout),
                _ => {}
            }
        }
        out.push(ring);
    }
    out
}

/// The points that went into a merge, found again by their place (it comes back rounded).
struct Known<'a> {
    rings: &'a [Ring],
    near: f64,
    cells: HashMap<(i64, i64), Vec<(u32, u32)>>,
}

impl Known<'_> {
    fn new(rings: &[Ring]) -> Known<'_> {
        let mut b: Option<Rect> = None;
        for p in rings.iter().flatten() {
            let r = Rect::from_points(p.p, p.p);
            b = Some(b.map_or(r, |b| b.union(r)));
        }
        let b = b.unwrap_or(Rect::ZERO);
        let near = (b.width().max(b.height()) * 2f64.powi(-27)).max(1e-9);
        let mut k = Known { rings, near, cells: HashMap::with_capacity(rings.iter().map(|r| r.len()).sum()) };
        for (i, r) in rings.iter().enumerate() {
            for (j, p) in r.iter().enumerate() {
                let c = k.cell(p.p);
                k.cells.entry(c).or_default().push((i as u32, j as u32));
            }
        }
        k
    }

    fn cell(&self, p: Point) -> (i64, i64) {
        let s = self.near * 32.0;
        ((p.x / s).floor() as i64, (p.y / s).floor() as i64)
    }

    /// The point at `p` whose outline comes in by `ein` and leaves by `eout` (either way round).
    fn at(&self, p: Point, ein: Vec2, eout: Vec2) -> Pt {
        let mut best = 0.0;
        let mut found = Pt { p, tin: Vec2::ZERO, tout: Vec2::ZERO, node: true };
        let (a, b) = (self.cell(p - Vec2::new(self.near, self.near)), self.cell(p + Vec2::new(self.near, self.near)));
        for x in a.0..=b.0 {
            for y in a.1..=b.1 {
                for (i, j) in self.cells.get(&(x, y)).into_iter().flatten() {
                    let q = &self.rings[*i as usize][*j as usize];
                    if (q.p - p).hypot() > self.near * 2.0 {
                        continue;
                    }
                    for (tin, tout) in [(q.tin, q.tout), (-q.tout, -q.tin)] {
                        let fits = |t: Vec2, e: Vec2| Some(t.dot(e)).filter(|d| *d > 0.9);
                        let (i, o) = (fits(tin, ein), fits(tout, eout));
                        let score = i.unwrap_or(0.0) + o.unwrap_or(0.0);
                        if score > best {
                            best = score;
                            found = Pt { p, tin: i.map_or(Vec2::ZERO, |_| tin), tout: o.map_or(Vec2::ZERO, |_| tout), node: q.node };
                        }
                    }
                }
            }
        }
        found
    }
}

// ---- the strips ----

/// How the strips along the edges before and after a point meet, on the side they are on.
#[derive(Clone, Copy, PartialEq)]
enum Meet {
    /// They leave a gap: a join fills it.
    Gap,
    /// They end at one line: square to the curve that runs through, or through the middle of a
    /// hollow corner with room for both. What lies past it is nearer to the next edge.
    Line,
    /// They overlap in a hollow corner between short or curved edges: each one ends square.
    Notch,
}

/// An outline with a strip of width `d` along each of its edges, on the right of it. Of an edge
/// so short that the two ends of its strip cross before the far side (in a hollow tighter than
/// the distance), the triangle up to there is left. Neighbours share the line they end at, so in
/// such a hollow the outline goes straight from crossing to crossing.
fn strips(r: &Ring, d: f64, corner: Corner, step: f64, walls: &Walls) -> Ring {
    let n = r.len();
    let edge = |i: usize| r[(i + 1) % n].p - r[i % n].p;
    let len = |i: usize| edge(i).hypot();
    // a point where the outline turns right back: the edges tell to which side
    let turn = |i: usize| match r[i].tin.cross(r[i].tout).atan2(r[i].tin.dot(r[i].tout)) {
        t if t.abs() > 3.1 => t.abs().copysign(edge(i + n - 1).cross(edge(i))),
        t => t,
    };
    let meet: Vec<Meet> = (0..n)
        .map(|i| match turn(i) {
            t if t >= 0.02 => Meet::Gap,
            t if t > -1e-3 || (t > -3.1 && d * (-t / 2.0).tan() <= len(i).min(len(i + n - 1))) => Meet::Line,
            _ => Meet::Notch,
        })
        .collect();
    // from a point to the far side of the strip along the edge that runs by `t` there
    let end = |i: usize, t: Vec2| {
        let (n1, n2) = (normal(r[i].tin), normal(r[i].tout));
        if meet[i] == Meet::Line { (n1 + n2) * (d / (1.0 + n1.dot(n2))) } else { normal(t) * d }
    };
    let crossing = |i: usize| {
        let j = (i + 1) % n;
        let (p, q, a, b) = (r[i].p, r[j].p, end(i, r[i].tout), end(j, r[j].tin));
        let part = (q - p).hypot2() / (a - b).dot(q - p);
        if !(part > 0.0 && part <= 1.0) {
            return None;
        }
        let exact = (q - p).cross(b) / a.cross(b);
        Some(p + a * if exact > 0.0 && exact <= 1.0 { exact } else { part })
    };
    let short: Vec<Option<Point>> = (0..n).map(crossing).collect();
    let bare = |p: Point| Pt { p, tin: Vec2::ZERO, tout: Vec2::ZERO, node: true };
    let mut out = Vec::with_capacity(n + n / 4);
    for (i, v) in r.iter().enumerate() {
        let (before, after) = (short[(i + n - 1) % n].is_none(), short[i].is_none());
        match meet[i] {
            Meet::Gap => join(&mut out, v, d, corner, step, walls),
            Meet::Line if before || after => out.push(Pt { p: v.p + end(i, v.tin), ..*v }),
            Meet::Line => {}
            Meet::Notch => {
                out.extend(before.then(|| Pt { tin: v.tin, ..bare(v.p + end(i, v.tin)) }));
                out.push(bare(v.p));
                out.extend(after.then(|| Pt { tout: v.tout, ..bare(v.p + end(i, v.tout)) }));
            }
        }
        if let Some(p) = short[i] {
            out.push(bare(p));
            continue;
        }
        // a bend too tight to be divided further: round it
        let w = &r[(i + 1) % n];
        let bend = v.tout.cross(w.tin).atan2(v.tout.dot(w.tin));
        let m = (bend / step / 1.5).ceil() as i32;
        for k in 1..m {
            let s = k as f64 / m as f64;
            let t = turned(v.tout, bend * s);
            out.push(Pt { p: v.p.lerp(w.p, s) + normal(t) * d, tin: t, tout: t, node: false });
        }
    }
    out
}

fn turned(v: Vec2, by: f64) -> Vec2 {
    let (s, c) = by.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

/// Round the corner `v`, from the strip along the edge before it to the one along the edge after.
fn join(out: &mut Ring, v: &Pt, d: f64, corner: Corner, step: f64, walls: &Walls) {
    let (t1, t2) = (v.tin, v.tout);
    let (n1, n2) = (normal(t1), normal(t2));
    let at = |n: Vec2, tin: Vec2, tout: Vec2| Pt { p: v.p + n * d, tin, tout, node: true };
    let dot = t1.dot(t2);
    match corner {
        Corner::Bevel => {
            let e = unit(n2 - n1);
            out.push(at(n1, t1, e));
            out.push(at(n2, e, t2));
        }
        Corner::Round => {
            let turn = t1.cross(t2).abs().atan2(dot);
            let m = (turn / step).ceil().max(1.0) as usize;
            for k in 0..=m {
                let t = if k == m { t2 } else { turned(t1, turn * k as f64 / m as f64) };
                out.push(Pt { node: k == 0 || k == m, ..at(normal(t), t, t) });
            }
        }
        Corner::Miter(limit) => {
            let tip = |na: Vec2, nb: Vec2| (na + nb) / (1.0 + na.dot(nb));
            out.push(at(n1, t1, t1));
            // the tip is as far as 1 / cos(half the turn)
            if 2.0 <= limit * limit * (1.0 + dot) * (1.0 + 1e-9) {
                let w = tip(n1, n2);
                let s = walls.stop(v.p, w, 1.0, d);
                if s < d {
                    // cut off inside of the part that covers it
                    let e = unit(n2 - n1);
                    out.push(at((w * s + n1 * (d - s)) / d, t1, e));
                    out.push(at((w * s + n2 * (d - s)) / d, e, t2));
                } else {
                    out.push(at(w, t1, t2));
                }
            } else {
                let b = if t1.cross(t2) > 0.0 && 1.0 + dot > 1e-9 { unit(n1 + n2) } else { t1 };
                let tb = Vec2::new(-b.y, b.x);
                for (na, ta, nb, tb) in [(n1, t1, b, tb), (b, tb, n2, t2)] {
                    let w = tip(na, nb);
                    // the corners of the cut are none of the shape's: where another part is
                    // nearer than the corner itself they go on round, or they would stick out
                    // between the points of a star
                    let s = walls.stop(v.p, w, w.hypot(), d);
                    if s < d {
                        let turn = ta.cross(tb).atan2(ta.dot(tb));
                        let m = (turn / step).ceil().max(1.0) as usize;
                        for k in 0..=m {
                            let t = if k == m { tb } else { turned(ta, turn * k as f64 / m as f64) };
                            out.push(Pt { node: k == 0 || k == m, ..at((w * s + normal(t) * (d - s)) / d, t, t) });
                        }
                    } else {
                        out.push(at(w, ta, tb));
                    }
                }
            }
            out.push(at(n2, t2, t2));
        }
    }
}

/// The edges of a shape, in short runs with a circle round each: what the tips of its pointed
/// corners run into. A tip moves faster than the edges do. Without a stop it would go through a
/// neighbour (the next letter) and come out again behind it.
struct Walls {
    runs: Vec<(Point, f64, Vec<(Point, Point)>)>,
    /// How much nearer than the distance a tip must come: the edges stand for curves.
    slack: f64,
}

impl Walls {
    fn new(rings: &[Ring], slack: f64) -> Walls {
        let mut runs = vec![];
        for r in rings {
            let edges: Vec<(Point, Point)> = (0..r.len()).map(|i| (r[i].p, r[(i + 1) % r.len()].p)).collect();
            for run in edges.chunks(12) {
                let mid = run.iter().map(|e| Rect::from_points(e.0, e.1)).reduce(|a, b| a.union(b)).unwrap().center();
                let round = run.iter().map(|e| (e.0 - mid).hypot().max((e.1 - mid).hypot())).fold(0.0, f64::max);
                runs.push((mid, round, run.to_vec()));
            }
        }
        Walls { runs, slack }
    }

    /// The distance at which the tip of the corner `v`, which is at `v + w` times the distance,
    /// is nearer than `most` times that to an edge, or level with it (two letters on one
    /// baseline): with 1 that one's strip covers it from there on. `d` when it gets that far.
    fn stop(&self, v: Point, w: Vec2, most: f64, d: f64) -> f64 {
        // one hardly ahead of a round corner makes no point
        if w.hypot2() < 1.04 {
            return d;
        }
        let level_too = most == 1.0;
        // nearer than `t * most - slack`
        let most = most * 0.999;
        let a = w.hypot2() - most * most;
        // when the tip is that near to a circle, 0 from inside of it
        let near = |c: Point, round: f64| {
            let (o, k) = (v - c, self.slack - round);
            let (b, c) = (w.dot(o) + most * k, o.hypot2() - k * k);
            let q = b * b - a * c;
            if c <= 0.0 {
                Some(0.0)
            } else {
                (b < 0.0 && q > 0.0).then(|| c / (q.sqrt() - b))
            }
        };
        let mut stop = d;
        for (mid, round, edges) in &self.runs {
            if !near(*mid, *round).is_some_and(|t| t < stop) {
                continue;
            }
            for (p, q) in edges {
                if let Some(t) = near(*p, 0.0).filter(|t| *t > 0.0) {
                    stop = stop.min(t);
                }
                // beside the edge, between its ends
                let (along, len) = (unit(*q - *p), (*q - *p).hypot());
                let o = v - *p;
                let mut side = Vec2::new(-along.y, along.x);
                if o.dot(side) < -self.slack || o.dot(side) <= self.slack && w.dot(side) < 0.0 {
                    side = -side;
                }
                let (h, k) = (o.dot(side), w.dot(side));
                let (x, g) = (o.dot(along), w.dot(along));
                if g.abs() < 1e-12 && !(0.0..=len).contains(&x) {
                    continue;
                }
                let (from, to) = if g.abs() < 1e-12 { (0.0, f64::INFINITY) } else { ((-x / g).min((len - x) / g), (-x / g).max((len - x) / g)) };
                let past = if k < -most { (h - self.slack) / (-k - most) } else { f64::INFINITY };
                let level = level_too && h <= self.slack && h + (k - 1.0) * d <= self.slack && *p != v && *q != v;
                let t = if level {
                    from.max(0.0)
                } else if most - k > 1e-9 {
                    ((h + self.slack) / (most - k)).max(from)
                } else {
                    continue;
                };
                if t < to.min(past).min(stop) {
                    stop = t;
                }
            }
        }
        stop
    }
}

// ---- back to curves ----

/// One outline as lines and curves, added to `bp`.
fn curves(r: &Ring, tol: f64, bp: &mut BezPath) {
    let n = r.len();
    // an edge both of whose ends run along it is straight
    let line: Vec<bool> = (0..n)
        .map(|i| {
            let (a, b) = (&r[i], &r[(i + 1) % n]);
            let c = b.p - a.p;
            let k = 1e-3 + 1e-5 / c.hypot().max(1e-9);
            let e = unit(c);
            a.tout.cross(e).abs() < k && b.tin.cross(e).abs() < k
        })
        .collect();
    let bend = |i: usize| r[i].tin.cross(r[i].tout).atan2(r[i].tin.dot(r[i].tout)).abs();
    let keep = |i: usize| {
        let (before, after) = (line[(i + n - 1) % n], line[i]);
        before != after || bend(i) > if before { 2e-3 } else { 0.03 }
    };
    let ends: Vec<usize> = (0..n).filter(|i| keep(*i)).collect();
    if ends.is_empty() {
        // smooth all the way round: from a node of the original
        let s = (0..n).find(|i| r[*i].node).unwrap_or(0);
        let run: Ring = (0..=n).map(|k| r[(s + k) % n]).collect();
        bp.move_to(run[0].p);
        fit(&run, tol, bp);
        bp.close_path();
        return;
    }
    bp.move_to(r[ends[0]].p);
    for (k, &a) in ends.iter().enumerate() {
        let last = k + 1 == ends.len();
        let b = if last { ends[0] + n } else { ends[k + 1] };
        if !line[a] {
            let run: Ring = (a..=b).map(|i| r[i % n]).collect();
            fit(&run, tol, bp);
        } else if !last {
            bp.line_to(r[b].p);
        }
    }
    bp.close_path();
}

/// Curves through a smooth run of points, each within `tol` of them: as few as will do, split at
/// the nodes of the original.
fn fit(pts: &[Pt], tol: f64, bp: &mut BezPath) {
    let last = pts.len() - 1;
    let turn: f64 = pts.windows(2).map(|w| w[0].tout.cross(w[1].tin).abs()).sum();
    if last == 1 || turn < 2.2 {
        if let Some(c) = one_curve(pts, tol) {
            bp.curve_to(c.p1, c.p2, c.p3);
            return;
        }
        if last == 1 {
            bp.line_to(pts[1].p);
            return;
        }
    }
    let mid = last / 2;
    let k = (1..last).filter(|k| pts[*k].node).min_by_key(|k| k.abs_diff(mid)).unwrap_or(mid);
    fit(&pts[..=k], tol, bp);
    fit(&pts[k..], tol, bp);
}

/// The curve through a run of points that sets off and arrives in their directions, if one is
/// within `tol` of all of them (its handle lengths by least squares, the points' places along it
/// improved step by step, as in Schneider's Algorithm for Automatically Fitting Digitized Curves).
fn one_curve(pts: &[Pt], tol: f64) -> Option<CubicBez> {
    let n = pts.len();
    let (p0, p3) = (pts[0].p, pts[n - 1].p);
    let (ta, tb) = (pts[0].tout, -pts[n - 1].tin);
    let chord = (p3 - p0).hypot();
    if n == 2 {
        // the handles of a circle's arc
        let half = ta.cross(-tb).atan2(ta.dot(-tb)).abs() / 2.0;
        let h = chord * 2.0 / 3.0 / (1.0 + half.cos());
        let c = CubicBez::new(p0, p0 + ta * h, p3 + tb * h, p3);
        return keeps_to(&c, pts, &[0.0, 1.0], tol).then_some(c);
    }
    if chord < 1e-9 {
        return None;
    }
    let mut u = Vec::with_capacity(n);
    let mut len = 0.0;
    u.push(0.0);
    for w in pts.windows(2) {
        len += (w[1].p - w[0].p).hypot();
        u.push(len);
    }
    u.iter_mut().for_each(|t| *t /= len);
    for round in 0..6 {
        let c = handles(pts, &u, ta, tb)?;
        let worst = (1..n - 1).map(|i| (c.eval(u[i]) - pts[i].p).hypot2()).fold(0.0, f64::max).sqrt();
        if worst <= tol {
            return keeps_to(&c, pts, &u, tol).then_some(c);
        }
        if worst > 30.0 * tol && round > 0 {
            return None;
        }
        let d1 = c.deriv();
        let d2 = d1.deriv();
        for (t, p) in u.iter_mut().zip(pts) {
            let q = c.eval(*t) - p.p;
            let (q1, q2) = (d1.eval(*t).to_vec2(), d2.eval(*t).to_vec2());
            let den = q1.dot(q1) + q.dot(q2);
            if den.abs() > 1e-12 {
                *t = (*t - q.dot(q1) / den).clamp(0.0, 1.0);
            }
        }
    }
    None
}

/// Whether a curve through points stays with them in between too, where it could make a loop: the
/// flattened outline is at most twice `tol` from the curve it stands for.
fn keeps_to(c: &CubicBez, pts: &[Pt], u: &[f64], tol: f64) -> bool {
    pts.windows(2).zip(u.windows(2)).all(|(p, u)| [0.25, 0.5, 0.75].into_iter().all(|t| geom::dist_point_segment(c.eval(u[0] + (u[1] - u[0]) * t), p[0].p, p[1].p) <= 3.0 * tol))
}

fn handles(pts: &[Pt], u: &[f64], ta: Vec2, tb: Vec2) -> Option<CubicBez> {
    let (p0, p3) = (pts[0].p, pts[pts.len() - 1].p);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, &t) in pts.iter().zip(u) {
        let s = 1.0 - t;
        let (b0, b1, b2, b3) = (s * s * s, 3.0 * t * s * s, 3.0 * t * t * s, t * t * t);
        let (a0, a1) = (ta * b1, tb * b2);
        c00 += a0.dot(a0);
        c01 += a0.dot(a1);
        c11 += a1.dot(a1);
        let rest = p.p.to_vec2() - p0.to_vec2() * (b0 + b1) - p3.to_vec2() * (b2 + b3);
        x0 += a0.dot(rest);
        x1 += a1.dot(rest);
    }
    let chord = (p3 - p0).hypot();
    let det = c00 * c11 - c01 * c01;
    let (l, r) = if det.abs() > 1e-9 * c00 * c11 { ((x0 * c11 - x1 * c01) / det, (c00 * x1 - c01 * x0) / det) } else { (chord / 3.0, chord / 3.0) };
    let ok = |h: f64| h.is_finite() && h > 1e-3 * chord && h < 4.0 * chord;
    (ok(l) && ok(r)).then(|| CubicBez::new(p0, p0 + ta * l, p3 + tb * r, p3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{Affine, Circle};

    fn poly(pts: &[(f64, f64)]) -> BezPath {
        let mut bp = BezPath::new();
        bp.move_to(pts[0]);
        for p in &pts[1..] {
            bp.line_to(*p);
        }
        bp.close_path();
        bp
    }

    fn moved(p: &BezPath, d: f64, c: Corner) -> BezPath {
        Silhouette::new(&[(p.clone(), false)], d.abs()).offset(d, c)
    }

    /// The outline of a shape as short lines, in runs with the box round each.
    struct Outline(Vec<(Rect, Vec<(Point, Point)>)>);

    impl Outline {
        fn new(p: &BezPath) -> Outline {
            let (mut lines, mut at) = (vec![], Point::ZERO);
            kurbo::flatten(p.segments().flat_map(|s| [PathEl::MoveTo(s.start()), s.as_path_el()]), 0.005, |e| match e {
                PathEl::MoveTo(q) => at = q,
                PathEl::LineTo(q) => {
                    lines.push((at, q));
                    at = q;
                }
                _ => {}
            });
            Outline(lines.chunks(16).map(|c| (c.iter().map(|l| Rect::from_points(l.0, l.1)).reduce(|a, b| a.union(b)).unwrap(), c.to_vec())).collect())
        }

        fn distance(&self, q: Point) -> f64 {
            self.0.iter().fold(f64::INFINITY, |best, (r, lines)| {
                let (dx, dy) = ((r.x0 - q.x).max(q.x - r.x1).max(0.0), (r.y0 - q.y).max(q.y - r.y1).max(0.0));
                if dx.hypot(dy) >= best { best } else { lines.iter().map(|l| geom::dist_point_segment(q, l.0, l.1)).fold(best, f64::min) }
            })
        }
    }

    /// The farthest and the nearest point of a path from a shape's outline.
    fn distances(from: &Outline, p: &BezPath) -> (f64, f64) {
        let mut r = (0.0, f64::INFINITY);
        for s in p.segments() {
            for k in 0..=8 {
                let d = from.distance(s.eval(k as f64 / 8.0));
                r = (f64::max(r.0, d), f64::min(r.1, d));
            }
        }
        r
    }

    #[test]
    fn squares_move_by_their_corners() {
        let sq = poly(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)]);
        for sq in [sq.clone(), sq.reverse_subpaths()] {
            let out = moved(&sq, 20.0, Corner::Miter(2.6131));
            assert_eq!(out.bounding_box(), Rect::new(-20.0, -20.0, 120.0, 120.0));
            assert_eq!(out.elements().len(), 5, "four lines: {out:?}");
            let inn = moved(&sq, -20.0, Corner::Miter(2.6131));
            assert_eq!(inn.bounding_box(), Rect::new(20.0, 20.0, 80.0, 80.0));
            assert_eq!(inn.elements().len(), 5, "four lines: {inn:?}");
            assert!(moved(&sq, -50.1, Corner::Miter(2.6131)).elements().is_empty(), "nothing is left");
            let round = moved(&sq, 20.0, Corner::Round);
            let want = 100.0 * 100.0 + 4.0 * 100.0 * 20.0 + std::f64::consts::PI * 400.0;
            assert!((round.area().abs() - want).abs() < 1.0, "{} instead of {want}", round.area());
            assert_eq!(round.elements().iter().filter(|e| matches!(e, PathEl::CurveTo(..))).count(), 4, "a curve round each corner: {round:?}");
            let bevel = moved(&sq, 20.0, Corner::Bevel);
            assert!((bevel.area().abs() - (18000.0 + 4.0 * 200.0)).abs() < 1.0);
            // a corner sharper than the limit is cut off square at the distance
            let cut = moved(&sq, 20.0, Corner::Miter(1.2));
            let far = distances(&Outline::new(&sq), &cut).0;
            assert!((far - 20.0 / std::f64::consts::FRAC_PI_8.cos()).abs() < 1e-3, "{far}");
        }
    }

    #[test]
    fn circles_stay_circles() {
        // four curves, as an ellipse is made of
        let c = Circle::new((50.0, 60.0), 40.0).to_path(0.02);
        assert_eq!(c.elements().len(), 6);
        for d in [30.0, -30.0, 300.0] {
            let p = moved(&c, d, Corner::Miter(2.6131));
            let r = 40.0 + d;
            assert!(p.elements().len() <= 10, "few nodes: {}", p.elements().len());
            for s in p.segments() {
                for k in 0..=20 {
                    let off = (s.eval(k as f64 / 20.0) - Point::new(50.0, 60.0)).hypot() - r;
                    assert!(off.abs() < 0.06, "{off} off a circle of {r}");
                }
            }
        }
    }

    /// A ring's hole closes when both sides meet, and an outline inside another is no edge.
    #[test]
    fn holes_and_overlaps() {
        let mut ring = Circle::new((0.0, 0.0), 50.0).to_path(1e-6);
        ring.extend(Circle::new((0.0, 0.0), 20.0).to_path(1e-6).reverse_subpaths());
        assert_eq!(geom::subpaths(&moved(&ring, 15.0, Corner::Round)).len(), 2, "the hole gets smaller");
        assert_eq!(geom::subpaths(&moved(&ring, 25.0, Corner::Round)).len(), 1, "and closes");
        assert_eq!(geom::subpaths(&moved(&ring, -10.0, Corner::Round)).len(), 2);
        // two overlapping squares: the corner hidden in the other one makes no point outside
        let mut two = poly(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)]);
        two.extend(Affine::translate((50.0, 50.0)) * poly(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)]));
        let out = moved(&two, 10.0, Corner::Miter(2.6131));
        assert_eq!(out.elements().len(), 9, "{out:?}");
        // even-odd: the overlap is a hole
        let eo = Silhouette::new(&[(two, true)], 10.0).offset(10.0, Corner::Miter(2.6131));
        assert!((out.area().abs() - eo.area().abs() - 30.0 * 30.0).abs() < 1e-3, "{} and {}", out.area(), eo.area());
    }

    /// Hollows tighter than the distance, corners of every size and thin parts: nothing is
    /// nearer to the shape than the distance, and nothing farther than the limit.
    #[test]
    fn no_point_is_too_near_or_too_far() {
        let mut wave = BezPath::new();
        wave.move_to((0.0, 0.0));
        wave.curve_to((10.0, 60.0), (20.0, 60.0), (30.0, 0.0));
        wave.curve_to((33.0, -4.0), (37.0, -4.0), (40.0, 0.0));
        wave.curve_to((60.0, 80.0), (80.0, -80.0), (100.0, 0.0));
        wave.line_to((100.0, 90.0));
        wave.line_to((97.0, 5.0));
        wave.line_to((0.0, 5.0));
        wave.close_path();
        let spike = poly(&[(0.0, 0.0), (300.0, 4.0), (0.0, 8.0)]);
        let star: Vec<(f64, f64)> = (0..14).map(|k| {
            let (r, a) = (if k % 2 == 0 { 100.0 } else { 22.0 }, k as f64 * std::f64::consts::PI / 7.0);
            (r * f64::sin(a), -r * f64::cos(a))
        }).collect();
        for (name, shape) in [("wave", wave), ("spike", spike), ("star", poly(&star))] {
            let shape = Silhouette::new(&[(shape, false)], 0.0).offset(0.0, Corner::Round);
            for d in [1.0, 10.0, 60.0, 250.0] {
                for (corner, most) in [(Corner::Round, 1.0), (Corner::Miter(1.0), std::f64::consts::SQRT_2), (Corner::Miter(2.6131), 2.6131), (Corner::Miter(4.0), 4.0)] {
                    let p = moved(&shape, d, corner);
                    let (far, near) = distances(&Outline::new(&shape), &p);
                    assert!(near > d - 0.08, "{name} by {d}, {corner:?}: {near} is too near");
                    assert!(far < d * most + 0.08, "{name} by {d}, {corner:?}: {far} is too far");
                }
            }
        }
    }

    /// The same for shapes of curves and corners thrown together at random, outwards and inwards;
    /// and what lies nearer than the distance is covered, what lies farther isn't.
    #[test]
    fn random_shapes_move_evenly() {
        let mut seed = 7u64;
        let mut next = |a: f64, b: f64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            a + (b - a) * ((seed >> 33) as f64 / (1u64 << 31) as f64)
        };
        for n in 0..150 {
            let mut shape = BezPath::new();
            let corners = next(3.0, 12.0) as usize;
            let mut at = |k: usize| {
                let (a, r) = (k as f64 / corners as f64 * std::f64::consts::TAU, next(5.0, 100.0));
                Point::new(r * a.cos(), r * a.sin())
            };
            let first = at(0);
            shape.move_to(first);
            for k in 1..=corners {
                let p = if k == corners { first } else { at(k) };
                match k % 3 {
                    0 => shape.line_to(p),
                    1 => shape.quad_to(at(k * 5), p),
                    _ => shape.curve_to(at(k * 3), at(k * 7), p),
                }
            }
            shape.close_path();
            let shape = Silhouette::new(&[(shape, n % 2 == 0)], 0.0).offset(0.0, Corner::Round);
            let outline = Outline::new(&shape);
            // the tip of a needle thinner than the flattening may be lost: nothing is sure round it
            let needle = Silhouette::new(&[(shape.clone(), false)], 0.0).rings.iter().flatten().any(|p| p.tin.dot(p.tout) < -0.999);
            for d in [0.5, 4.0, 15.0, 40.0, 150.0, -0.5, -4.0, -15.0] {
                for (corner, most) in [(Corner::Round, 1.0), (Corner::Miter(2.6131), 2.6131)] {
                    let p = moved(&shape, d, corner);
                    // flattened, moved and made curves again, each within the tolerance
                    let by = f64::abs(d);
                    let slack = 0.02 + 2.5 * (200.0 + by) / 8000.0;
                    let (far, near) = distances(&outline, &p);
                    assert!(needle || near > by - slack, "{n} by {d}, {corner:?}: {near} is too near\n{}", shape.to_svg());
                    assert!(far < by * most + slack, "{n} by {d}, {corner:?}: {far} is too far\n{}", shape.to_svg());
                    for _ in 0..20 {
                        let q = Point::new(next(-100.0, 100.0) * (1.0 + by / 100.0), next(-100.0, 100.0) * (1.0 + by / 100.0));
                        let (off, inside, covered) = (outline.distance(q), geom::contains(&shape, q, false), geom::contains(&p, q, false));
                        let (near, past) = (off < by - slack, off > by * most + slack);
                        let (surely, never) = if d > 0.0 { (inside || near, !inside && past) } else { (inside && past, !inside || near) };
                        assert!(needle || !(surely && !covered || never && covered), "{n} by {d}, {corner:?}: {q:?} is {off} from the outline, covered: {covered}\n{}", shape.to_svg());
                    }
                }
            }
        }
    }

    /// The tip of a pointed corner ends where it runs into another part of the shape, and
    /// doesn't come out again behind it: that part's own edge is what there is to see there.
    #[test]
    fn tips_end_at_the_next_part() {
        let arrow = poly(&[(0.0, 0.0), (50.0, 25.0), (0.0, 50.0)]);
        let wall = |x: f64| poly(&[(x, -100.0), (x + 4.0, -100.0), (x + 4.0, 150.0), (x, 150.0)]);
        let m = Corner::Miter(4.0);
        for turn in [0.0, 0.7, 2.0, 4.0] {
            let a = Affine::rotate(turn);
            // alone the arrow's tip is at 50 + d / sin(26.57 degrees)
            let far = |p: &BezPath| (a.inverse() * p.clone()).bounding_box().x1;
            let alone = far(&moved(&(a * arrow.clone()), 60.0, m));
            assert!((alone - 50.0 - 60.0 * 5f64.sqrt()).abs() < 0.05, "{alone}");
            for d in [10.0, 20.0, 60.0, 200.0] {
                let both = [(a * arrow.clone(), false), (a * wall(70.0), false)];
                let s = Silhouette::new(&both, d);
                let p = s.offset(d, m);
                assert!((far(&p) - 74.0 - d).abs() < 0.05, "by {d}: the wall's side is at {} instead of {}", far(&p), 74.0 + d);
                let (r, b) = (s.reach(d, m).unwrap(), p.bounding_box());
                assert!((r.x0 - b.x0).abs() < 0.05 && (r.y0 - b.y0).abs() < 0.05 && (r.x1 - b.x1).abs() < 0.05 && (r.y1 - b.y1).abs() < 0.05, "{r:?} and {b:?}");
                assert_eq!(geom::subpaths(&p).len(), if d < 6.0 { 2 } else { 1 });
            }
        }
        // a foot on the same line as the block before it, as letters are
        let foot = poly(&[(20.0, 0.0), (60.0, 40.0), (70.0, 40.0), (30.0, 0.0)]).reverse_subpaths();
        let block = poly(&[(-10.0, 0.0), (10.0, 0.0), (10.0, 60.0), (-10.0, 60.0)]);
        for turn in [0.0, 0.7, 2.0, 4.0] {
            let a = Affine::rotate(turn);
            for d in [5.0, 15.0, 40.0, 200.0] {
                let p = Silhouette::new(&[(a * foot.clone(), false), (a * block.clone(), false)], d).offset(d, m);
                let b = (a.inverse() * p).bounding_box();
                assert!((b.x0 + 10.0 + d).abs() < 0.05 && (b.y0 + d).abs() < 0.05, "by {d}: {b:?}");
            }
        }
        // the needles of a star, cut off by the limit: farther out they make an even outline
        let star: Vec<(f64, f64)> = (0..48).map(|k| {
            let (r, a) = (if k % 2 == 0 { 120.0 } else { 60.0 }, k as f64 * std::f64::consts::PI / 24.0);
            (r * f64::sin(a), -r * f64::cos(a))
        }).collect();
        for d in [40.0, 80.0, 160.0, 400.0] {
            let p = moved(&poly(&star), d, Corner::Miter(2.6131));
            for q in p.segments().flat_map(|s| [0.0, 0.3, 0.6].map(|t| s.eval(t))) {
                let r = q.to_vec2().hypot() - 120.0 - d;
                assert!(r > -0.05 && r < 2.0, "by {d}: {r} from the circle round the star");
            }
        }
        // inwards: a notch that ends 2 above the bottom of its block takes nothing from the
        // block below
        let notched = poly(&[(0.0, 0.0), (40.0, 0.0), (50.0, 20.0), (60.0, 0.0), (100.0, 0.0), (100.0, 22.0), (0.0, 22.0)]);
        let below = poly(&[(0.0, 23.0), (100.0, 23.0), (100.0, 80.0), (0.0, 80.0)]);
        let mut both = notched.clone();
        both.extend(below.clone());
        let area = |p: &BezPath| moved(p, -8.0, m).area().abs();
        assert!((area(&both) - area(&notched) - area(&below)).abs() < 0.01, "{} instead of {} and {}", area(&both), area(&notched), area(&below));
    }

    /// A line gets a band round it, and its pointed bend is limited too.
    #[test]
    fn open_lines_get_a_band() {
        let mut v = BezPath::new();
        v.move_to((0.0, 0.0));
        v.line_to((100.0, 5.0));
        v.line_to((0.0, 10.0));
        let p = moved(&v, 20.0, Corner::Miter(2.6131));
        assert!(!p.elements().is_empty());
        assert!(p.bounding_box().x1 < 100.0 + 20.0 * 2.6131, "{:?}", p.bounding_box());
        assert!(moved(&v, -20.0, Corner::Miter(2.6131)).elements().is_empty());
        // closed, there and back along the same line: a line too
        let flat = moved(&poly(&[(0.0, 0.0), (100.0, 0.0)]), 20.0, Corner::Bevel).bounding_box();
        assert!((flat.height() - 40.0).abs() < 0.01 && flat.width() > 99.9, "{flat:?}");
    }

    #[test]
    fn reach_is_the_box_of_the_moved_shape() {
        let c = Circle::new((50.0, 60.0), 40.0).to_path(1e-6);
        let s = Silhouette::new(&[(c, false), (poly(&[(100.0, 0.0), (300.0, 10.0), (100.0, 20.0)]), false)], 30.0);
        for corner in [Corner::Miter(2.6131), Corner::Round, Corner::Bevel] {
            let (r, b) = (s.reach(30.0, corner).unwrap(), s.offset(30.0, corner).bounding_box());
            assert!((r.x0 - b.x0).abs() < 0.05 && (r.y0 - b.y0).abs() < 0.05 && (r.x1 - b.x1).abs() < 0.05 && (r.y1 - b.y1).abs() < 0.05, "{r:?} and {b:?}");
        }
    }
}
