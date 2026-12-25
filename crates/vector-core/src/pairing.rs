//! The outlines between two outlines, which the steps of a blend are made of (#167).
//!
//! Both outlines are cut at the same places, the nodes of both, so that every piece of the one has
//! its piece of the other. A step blends the pieces, which are the curves themselves, and so is as
//! smooth as the two objects are, at any size.
//!
//! The places are found by the length along the outlines, once each was made equally wide in every
//! direction without turning it ([`evened`]). There any oval is a circle and any rectangle a square,
//! so the step between two ovals is the oval between them. Closed outlines are taken the same way
//! round and laid on each other so that they lean and turn as little as they can ([`best_turns`]),
//! wherever their first nodes are. Two with as many corners keep them, corner to corner ([`marks`]).

use crate::geom;
use kurbo::{Affine, BezPath, CubicBez, ParamCurve, ParamCurveArea, PathEl, PathSeg, Point, Vec2};
use std::f64::consts::PI;

/// The chords a curve is measured with.
const CHORDS: usize = 16;
/// The places compared to lay one closed outline on the other.
const PLACES: usize = 128;
/// Places no further apart than this part of the length are one.
const SAME: f64 = 2.5e-4;
/// Corners further apart than this part of the length on the average don't belong together.
const APART: f64 = 0.15;
/// A node where the outline turns more than this (radians) is a corner.
const CORNER: f64 = 20.0 * PI / 180.0;
/// A node where the outline turns less than this is smooth.
const SMOOTH: f64 = 3.0 * PI / 180.0;

/// A place on a subpath: one of its curves, and the parameter there. A node is at 0 of its curve.
type Place = (usize, f64);

/// A subpath of an outline.
struct Sub {
    /// A straight side is a curve too, with its handles at the thirds.
    segs: Vec<CubicBez>,
    straight: Vec<bool>,
    closed: bool,
}

impl Sub {
    fn read(path: &BezPath) -> Vec<Sub> {
        let mut out = vec![];
        for p in geom::subpaths(path) {
            let mut s = Sub { segs: vec![], straight: vec![], closed: matches!(p.elements().last(), Some(PathEl::ClosePath)) };
            for seg in p.segments() {
                let (c, straight) = match seg {
                    PathSeg::Line(l) => (CubicBez::new(l.p0, l.eval(1.0 / 3.0), l.eval(2.0 / 3.0), l.p1), true),
                    _ => (seg.to_cubic(), false),
                };
                // (the side back to the first node often has no length)
                if [c.p1, c.p2, c.p3].iter().any(|p| (*p - c.p0).hypot() > 1e-9) {
                    s.segs.push(c);
                    s.straight.push(straight);
                }
            }
            if !s.segs.is_empty() {
                out.push(s);
            }
        }
        out
    }

    /// The way round it runs: the sign of its area, 0 when it has none to speak of.
    fn way(&self) -> f64 {
        let area: f64 = self.segs.iter().map(|s| s.signed_area()).sum();
        let around: f64 = self.segs.iter().map(|s| (s.p1 - s.p0).hypot() + (s.p2 - s.p1).hypot() + (s.p3 - s.p2).hypot()).sum();
        if area.abs() > 1e-6 * around * around {
            area.signum()
        } else {
            0.0
        }
    }

    /// The other way round, from the same first node when it is closed.
    fn reverse(&mut self) {
        self.segs.reverse();
        self.straight.reverse();
        for c in &mut self.segs {
            *c = CubicBez::new(c.p3, c.p2, c.p1, c.p0);
        }
    }

    /// The part of the length up to each node.
    fn parts(&self) -> Vec<f64> {
        let len = lengths(&self.segs);
        len.iter().step_by(CHORDS).take(self.segs.len()).map(|l| l / len[len.len() - 1]).collect()
    }
}

/// The nodes that Map Nodes can match, those of the closed subpaths: the point, the subpath and the
/// part of its length up to there.
pub fn nodes(path: &BezPath) -> Vec<(Point, usize, f64)> {
    let mut out = vec![];
    for (k, s) in Sub::read(path).iter().enumerate().filter(|(_, s)| s.closed) {
        out.extend(s.segs.iter().zip(s.parts()).map(|(c, f)| (c.p0, k, f)));
    }
    out
}

/// The length up to every chord of the curves, the whole length last.
fn lengths(segs: &[CubicBez]) -> Vec<f64> {
    let mut out = vec![0.0];
    for s in segs {
        let mut p = s.p0;
        for k in 1..=CHORDS {
            let q = s.eval(k as f64 / CHORDS as f64);
            out.push(out[out.len() - 1] + (q - p).hypot());
            p = q;
        }
    }
    out
}

/// The middle of an outline, and the turnless map about it that makes a closed one equally wide in
/// every direction: the inverse square root of how its area is spread. One without an area of its
/// own (open, or crossing itself like an 8) only gets the size the others have.
fn evened(segs: &[CubicBez], closed: bool) -> (Vec2, Affine) {
    let pts: Vec<Point> = segs.iter().flat_map(|s| (0..CHORDS).map(|k| s.eval(k as f64 / CHORDS as f64))).collect();
    let n = pts.len();
    if closed {
        let o = pts[0];
        let (mut area, mut mid, mut xx, mut xy, mut yy) = (0.0, Vec2::ZERO, 0.0, 0.0, 0.0);
        for i in 0..n {
            // the triangle to the first point
            let (p, q) = (pts[i] - o, pts[(i + 1) % n] - o);
            let k = p.cross(q) / 2.0;
            area += k;
            mid += (p + q) * (k / 3.0);
            xx += (p.x * p.x + p.x * q.x + q.x * q.x) * k / 6.0;
            xy += (2.0 * p.x * p.y + p.x * q.y + q.x * p.y + 2.0 * q.x * q.y) * k / 12.0;
            yy += (p.y * p.y + p.y * q.y + q.y * q.y) * k / 6.0;
        }
        let mid = mid / area;
        let (xx, xy, yy) = (xx / area - mid.x * mid.x, xy / area - mid.x * mid.y, yy / area - mid.y * mid.y);
        let det = xx * yy - xy * xy;
        if xx + yy > 0.0 && det > 1e-8 * (xx + yy) * (xx + yy) {
            let r = det.sqrt();
            let k = 1.0 / (r * (xx + yy + 2.0 * r).sqrt());
            return (o.to_vec2() + mid, Affine::new([(yy + r) * k, -xy * k, -xy * k, (xx + r) * k, 0.0, 0.0]));
        }
    }
    let mid = pts.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / n as f64;
    let size = (pts.iter().map(|p| (p.to_vec2() - mid).hypot2()).sum::<f64>() / n as f64).sqrt();
    (mid, Affine::scale(2.0 / size.max(1e-9)))
}

/// How far (radians) an outline turns from the end of a curve to the start of the next.
fn turn(a: &CubicBez, b: &CubicBez) -> f64 {
    let way = |v: [Vec2; 3]| v.into_iter().find(|v| v.hypot() > 1e-6).unwrap_or_default();
    let (x, y) = (way([a.p3 - a.p2, a.p3 - a.p1, a.p3 - a.p0]), way([b.p1 - b.p0, b.p2 - b.p0, b.p3 - b.p0]));
    x.cross(y).atan2(x.dot(y)).abs()
}

/// A subpath with its measures.
struct Measured {
    sub: Sub,
    mid: Vec2,
    /// Its curves [`evened`], about the middle, and the length up to every chord there.
    even: Vec<CubicBez>,
    len: Vec<f64>,
    /// Closed, and so is the other outline.
    round: bool,
}

impl Measured {
    fn new(sub: Sub, round: bool) -> Measured {
        let (mid, map) = evened(&sub.segs, round);
        let map = map * Affine::translate(-mid);
        let even: Vec<CubicBez> = sub.segs.iter().map(|s| map * *s).collect();
        Measured { len: lengths(&even), even, mid, sub, round }
    }

    fn total(&self) -> f64 {
        self.len[self.len.len() - 1]
    }

    /// The length up to a node.
    fn node(&self, i: usize) -> f64 {
        self.len[i * CHORDS]
    }

    /// The place at a length; past the end it goes on from the start.
    fn place(&self, l: f64) -> Place {
        let l = if l >= self.total() { l - self.total() } else { l };
        let c = self.len.partition_point(|x| *x <= l).clamp(1, self.len.len() - 1) - 1;
        let f = ((l - self.len[c]) / (self.len[c + 1] - self.len[c]).max(1e-300)).clamp(0.0, 1.0);
        (c / CHORDS, ((c % CHORDS) as f64 + f) / CHORDS as f64)
    }

    /// Whether the outline is straight before and after a node.
    fn sides(&self, i: usize) -> (bool, bool) {
        let s = &self.sub.straight;
        (s[(i + s.len() - 1) % s.len()], s[i])
    }

    /// The nodes that stand out: the corners, and with `joints` where a straight side runs into a
    /// curve too.
    fn features(&self, joints: bool) -> Vec<usize> {
        let n = self.even.len();
        let stands_out = |i: usize| turn(&self.even[(i + n - 1) % n], &self.even[i]) > CORNER || joints && self.sides(i).0 != self.sides(i).1;
        (!self.round as usize..n).filter(|i| stands_out(*i)).collect()
    }

    /// Its nodes from the first mark on, each with where it is on the scale of the marks: 0 at the
    /// first, 1 at the second, and between two of them by the length.
    fn stops(&self, marks: &[f64]) -> Vec<(f64, Place)> {
        let n = self.even.len();
        let from = (0..n).find(|i| self.node(*i) >= marks[0]).unwrap_or(n);
        let mut k = 0;
        (from..from + n + !self.round as usize)
            .map(|i| {
                let l = self.node(i % n) + if i >= n { self.total() } else { 0.0 };
                while k + 2 < marks.len() && marks[k + 1] <= l {
                    k += 1;
                }
                (k as f64 + (l - marks[k]) / (marks[k + 1] - marks[k]), (i % n, 0.0))
            })
            .collect()
    }

    /// The place at `u` on the scale of the marks.
    fn at(&self, marks: &[f64], u: f64) -> Place {
        let k = (u as usize).min(marks.len() - 2);
        self.place(marks[k] + (u - k as f64) * (marks[k + 1] - marks[k]))
    }

    /// The outline from a place to the next one that it is cut at (no node lies between them).
    fn piece(&self, from: Place, to: Place) -> CubicBez {
        let end = if to.0 == from.0 && to.1 > from.1 { to.1 } else { 1.0 };
        self.sub.segs[from.0].subsegment(from.1..end)
    }

    fn smooth(&self, at: Place) -> bool {
        let n = self.even.len();
        at.1 > 0.0 || turn(&self.sub.segs[(at.0 + n - 1) % n], &self.sub.segs[at.0]) < SMOOTH
    }
}

/// The lengths along `b` where the first node of `a` belongs when the two closed outlines are laid
/// on each other, at a node of `b` if there is one: as they lie, so that their points move as little
/// as they can on the way and nothing turns or leans, and turned, if the one is a turned copy of
/// the other, whose points keep together only when they turn.
///
/// Turned by about a right angle or more, a copy must still be one when both are [`evened`]: an
/// arrow is, but a wide oval and a tall one, or two such rectangles, are the same as they lie. What
/// is upside down goes over the shape between the two.
fn best_turns(a: &Measured, b: &Measured) -> (f64, Option<f64>) {
    // the places of `b` moved on by every number of places: how alike the two are then (the length,
    // 1 for the same outline) and how far one is turned (the direction)
    let laid = |even: bool| -> Vec<Vec2> {
        let places = |s: &Measured| -> Vec<Vec2> {
            let at = |k: usize| s.place(s.total() * k as f64 / PLACES as f64);
            (0..PLACES).map(at).map(|(i, t)| if even { s.even[i].eval(t).to_vec2() } else { s.sub.segs[i].eval(t).to_vec2() - s.mid }).collect()
        };
        let (p, q) = (places(a), places(b));
        let size = |v: &[Vec2]| v.iter().map(|v| v.hypot2()).sum::<f64>().sqrt();
        let size = size(&p) * size(&q);
        let sum = |k: usize| (0..PLACES).map(|i| (p[i], q[(i + k) % PLACES])).fold(Vec2::ZERO, |s, (p, q)| s + Vec2::new(p.dot(q), p.cross(q)));
        (0..PLACES).map(|k| sum(k) / size).collect()
    };
    let (real, even) = (laid(false), laid(true));
    let lying: Vec<f64> = real.iter().map(|v| v.x).collect();
    // the likest, of several as like the least turned
    let turned: Vec<f64> = real.iter().map(|v| v.hypot() + 0.02 * v.x / v.hypot()).collect();
    let (k, j) = (best(&lying), best(&turned));
    let unlike = |v: &Vec2| 1.0 - v.hypot();
    let copy = |laid: &[Vec2]| unlike(&laid[k]) > 0.01 && unlike(&laid[j]) < 0.2 * unlike(&laid[k]);
    let within = |degrees: f64| real[j].x > degrees.to_radians().cos() * real[j].hypot();
    let is_copy = copy(&real) && (within(80.0) || within(125.0) && copy(&even));
    // between the places, by a parabola through the best and its neighbors
    let length = |fits: &[f64], k: usize| {
        let (before, after) = (fits[(k + PLACES - 1) % PLACES], fits[(k + 1) % PLACES]);
        let bend = before - 2.0 * fits[k] + after;
        let off = if bend < 0.0 { 0.5 * (before - after) / bend } else { 0.0 };
        let l = ((k as f64 + off) / PLACES as f64).rem_euclid(1.0) * b.total();
        let away = |i: &usize| apart(b.node(*i) / b.total(), l / b.total());
        let near = (0..b.even.len()).min_by(|i, j| away(i).total_cmp(&away(j))).unwrap_or(0);
        if away(&near) <= SAME {
            b.node(near)
        } else {
            l
        }
    };
    (length(&lying, k), is_copy.then(|| length(&turned, j)))
}

/// How far two places of a closed outline are apart, as parts of its length.
fn apart(f: f64, g: f64) -> f64 {
    let d = (f - g).rem_euclid(1.0);
    d.min(1.0 - d)
}

/// The first of the largest (equal but for rounding).
fn best(fits: &[f64]) -> usize {
    let mut k = 0;
    for i in 1..fits.len() {
        if fits[i] > fits[k] + 1e-9 * fits[k].abs() {
            k = i;
        }
    }
    k
}

/// The corners of the two in pairs, when both have as many, and with them the joints of straight
/// sides and curves: as lengths along the two, in order. `on` tells how many further on those of
/// `b` start, or that they don't belong together.
fn corners(a: &Measured, b: &Measured, on: impl Fn(&[usize], &[usize], bool) -> Option<usize>) -> Option<Vec<(f64, f64)>> {
    [true, false].into_iter().find_map(|joints| {
        let (fa, fb) = (a.features(joints), b.features(joints));
        let n = fa.len();
        let on = if n > 0 && fb.len() == n { on(&fa, &fb, joints)? } else { return None };
        Some((0..n).map(|i| (a.node(fa[i]), b.node(fb[(i + on) % n]))).collect())
    })
}

/// [`corners`] of two closed outlines when the first node of `a` is laid on the length `first` of
/// `b`, unless they are further apart then than `most` on the average.
fn corners_laid(a: &Measured, b: &Measured, first: f64, most: impl Fn(usize) -> f64) -> Option<Vec<(f64, f64)>> {
    corners(a, b, |fa, fb, joints| {
        let n = fa.len();
        let part = |i: usize| (a.node(fa[i]) / a.total() + first / b.total()).fract();
        let far = |i: usize, j: usize| if joints && a.sides(fa[i]) != b.sides(j) { 100.0 } else { apart(part(i), b.node(j) / b.total()).powi(2) };
        let off = |k: usize| (0..n).map(|i| far(i, fb[(i + k) % n])).sum::<f64>() / n as f64;
        let near = fb.partition_point(|j| b.node(*j) / b.total() < part(0));
        let tries: Vec<usize> = (0..n.min(9)).map(|d| (near + n - 4.min(n - 1) + d) % n).collect();
        let fits: Vec<f64> = tries.iter().map(|k| -off(*k)).collect();
        let k = best(&fits);
        // (or another way is about as good, as from an arrow to its mirror image: by either of the
        // two it would lean)
        let next = (0..fits.len()).filter(|i| *i != k).map(|i| fits[i]).fold(f64::NEG_INFINITY, f64::max);
        (fits[k] > -most(n).powi(2) && next < 1.5 * fits[k]).then_some(tries[k])
    })
}

/// The places that surely belong together, as lengths along the two outlines, in order, and at last
/// once round or the end. What lies between two of them goes by the length.
fn marks(a: &Measured, b: &Measured, map: Option<(usize, usize)>) -> (Vec<f64>, Vec<f64>) {
    let mut pairs = if let Some((i, j)) = map {
        let on = |fa: &[usize], fb: &[usize], _: bool| fa.iter().position(|f| *f == i).zip(fb.iter().position(|f| *f == j)).map(|(p, q)| (q + fb.len() - p) % fb.len());
        corners(a, b, on).unwrap_or_else(|| vec![(a.node(i), b.node(j))])
    } else if !a.round {
        let mut pairs = vec![(0.0, 0.0)];
        pairs.extend(corners(a, b, |_, _, _| Some(0)).unwrap_or_default());
        pairs
    } else {
        let (lying, turned) = best_turns(a, b);
        // a turned copy with as many corners has them in the same places
        let (na, nb) = (a.features(false).len(), b.features(false).len());
        let turned = turned.and_then(|t| corners_laid(a, b, t, |n| 0.25 / n as f64).or((na == 0 || na != nb).then(|| vec![(0.0, t)])));
        turned.or_else(|| corners_laid(a, b, lying, |_| APART)).unwrap_or_else(|| vec![(0.0, lying)])
    };
    pairs.push((pairs[0].0 + a.total(), pairs[0].1 + b.total()));
    let (ma, mut mb): (Vec<f64>, Vec<f64>) = pairs.into_iter().unzip();
    // past the first node of `b` they go on
    for k in 1..mb.len() {
        if mb[k] < mb[k - 1] {
            mb[k] += b.total();
        }
    }
    (ma, mb)
}

/// A piece of the one outline and its piece of the other.
struct Piece {
    a: CubicBez,
    b: CubicBez,
    /// Both are straight.
    line: bool,
    /// Both outlines run smoothly into this piece.
    smooth: bool,
}

/// Two subpaths, piece by piece.
struct Pair {
    pieces: Vec<Piece>,
    closed: bool,
}

impl Pair {
    /// `map`: the nodes that Map Nodes matched.
    fn new(a: Sub, mut b: Sub, map: Option<(usize, usize)>) -> Pair {
        let closed = a.closed && b.closed;
        let mut map = map.filter(|_| closed);
        if closed && a.way() * b.way() < 0.0 {
            b.reverse();
            let n = b.segs.len();
            map = map.map(|(i, j)| (i, (n - j) % n));
        }
        let (a, b) = (Measured::new(a, closed), Measured::new(b, closed));
        let (ma, mb) = marks(&a, &b, map);
        // cut both at the nodes of both, once where a node of each is in the same place
        let (sa, sb) = (a.stops(&ma), b.stops(&mb));
        let on = |s: &[(f64, Place)], i: usize| s.get(i).map_or(f64::INFINITY, |s| s.0);
        let mut cuts: Vec<(Place, Place)> = vec![];
        let (mut i, mut j) = (0, 0);
        while i < sa.len() || j < sb.len() {
            let (u, v) = (on(&sa, i), on(&sb, j));
            let d = (u - v).abs();
            if d <= SAME && d <= (on(&sa, i + 1) - v).abs() && d <= (on(&sb, j + 1) - u).abs() {
                cuts.push((sa[i].1, sb[j].1));
                (i, j) = (i + 1, j + 1);
            } else if u < v || j == sb.len() {
                cuts.push((sa[i].1, b.at(&mb, u)));
                i += 1;
            } else {
                cuts.push((a.at(&ma, v), sb[j].1));
                j += 1;
            }
        }
        if closed {
            // a closed curve needs two nodes
            if cuts.len() == 1 {
                cuts.push((a.at(&ma, 0.5), b.at(&mb, 0.5)));
            }
            // it starts where `a` does, or at the node Map Nodes matched
            let start = (map.map_or(0, |m| m.0), 0.0);
            let k = cuts.iter().position(|c| c.0 == start).unwrap_or(0);
            cuts.rotate_left(k);
        }
        let n = cuts.len();
        let piece = |k: usize| {
            let (from, to) = (cuts[k], cuts[(k + 1) % n]);
            Piece {
                a: a.piece(from.0, to.0),
                b: b.piece(from.1, to.1),
                line: a.sub.straight[from.0 .0] && b.sub.straight[from.1 .0],
                smooth: a.smooth(from.0) && b.smooth(from.1),
            }
        };
        Pair { pieces: (0..n - !closed as usize).map(piece).collect(), closed }
    }
}

/// Two outlines paired piece by piece, for all the outlines between them.
pub struct Pairing(Vec<Pair>);

impl Pairing {
    /// Pairs the subpaths of `a` and `b` in their order, as many as both have. `map` is the node of
    /// each that Map Nodes matched, as [`nodes`] gives it (the nearest to it); one without the other
    /// belongs to the first node there.
    pub fn new(a: &BezPath, b: &BezPath, map: (Option<(usize, f64)>, Option<(usize, f64)>)) -> Pairing {
        let node = |s: &Sub, k: usize, map: Option<(usize, f64)>| {
            let (_, f) = map.filter(|m| m.0 == k)?;
            let parts = s.parts();
            (0..parts.len()).min_by(|i, j| apart(parts[*i], f).total_cmp(&apart(parts[*j], f)))
        };
        let pair = |(k, (a, b)): (usize, (Sub, Sub))| {
            let map = match (node(&a, k, map.0), node(&b, k, map.1)) {
                (None, None) => None,
                (i, j) => Some((i.unwrap_or(0), j.unwrap_or(0))),
            };
            Pair::new(a, b, map)
        };
        Pairing(Sub::read(a).into_iter().zip(Sub::read(b)).enumerate().map(pair).collect())
    }

    /// The outline at `t` of the way from the one to the other.
    pub fn at(&self, t: f64) -> BezPath {
        let mut out = BezPath::new();
        for p in &self.0 {
            let n = p.pieces.len();
            let mix = |q: &Piece| CubicBez::new(q.a.p0.lerp(q.b.p0, t), q.a.p1.lerp(q.b.p1, t), q.a.p2.lerp(q.b.p2, t), q.a.p3.lerp(q.b.p3, t));
            let mut c: Vec<CubicBez> = p.pieces.iter().map(mix).collect();
            // where both outlines run on smoothly this one does: its two handles there on one line
            for i in !p.closed as usize..n {
                let j = (i + n - 1) % n;
                let (into, on) = (&p.pieces[j], &p.pieces[i]);
                if !on.smooth || into.line && on.line {
                    continue;
                }
                let node = c[i].p0;
                let (back, ahead) = (node - c[j].p2, c[i].p1 - node);
                let way = if into.line {
                    node - c[j].p0
                } else if on.line {
                    c[i].p3 - node
                } else {
                    back + ahead
                };
                if way.hypot() > 1e-9 {
                    let way = way.normalize();
                    c[j].p2 = node - way * back.hypot();
                    c[i].p1 = node + way * ahead.hypot();
                }
            }
            out.move_to(c[0].p0);
            for (q, c) in p.pieces.iter().zip(&c) {
                if q.line {
                    out.line_to(c.p3);
                } else {
                    out.curve_to(c.p1, c.p2, c.p3);
                }
            }
            if p.closed {
                out.close_path();
            }
        }
        out
    }
}
