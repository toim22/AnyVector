//! Paths as CMX curves hold them. A curve instruction has room for a limited number of points,
//! and CorelDRAW fills a curve by the even-odd rule: a letter torn from the hole in it, or two
//! contours that lie over each other, would be filled wrong.

use kurbo::{Affine, BezPath, ParamCurve, PathEl, PathSeg, Point, Rect, Shape};
use std::collections::HashMap;
use vector_core::geom;

/// A piece of a path for one curve instruction, and what it draws of the path.
pub struct Part {
    pub path: BezPath,
    pub fill: bool,
    pub outline: bool,
}

/// The most points an element takes in the file (closing may add the way back to the start).
fn cost(el: &PathEl) -> usize {
    match el {
        PathEl::CurveTo(..) | PathEl::QuadTo(..) => 3,
        _ => 1,
    }
}

pub(crate) fn size(path: &BezPath) -> usize {
    path.elements().iter().map(cost).sum()
}

/// The subpaths in groups whose boxes touch, so that a shape and its holes are in one group.
fn shapes(path: &BezPath) -> Vec<BezPath> {
    fn root(of: &mut [usize], mut i: usize) -> usize {
        while of[i] != i {
            of[i] = of[of[i]];
            i = of[i];
        }
        i
    }
    let subs = geom::subpaths(path);
    let boxes: Vec<Rect> = subs.iter().map(|s| s.bounding_box()).collect();
    let mut of: Vec<usize> = (0..subs.len()).collect();
    // from left to right: a box can only touch those that reach as far as its left side
    let mut order = of.clone();
    order.sort_by(|a, b| boxes[*a].x0.total_cmp(&boxes[*b].x0));
    let mut open: Vec<usize> = vec![];
    for i in order {
        open.retain(|j| boxes[*j].x1 >= boxes[i].x0);
        for j in &open {
            if boxes[*j].y0 <= boxes[i].y1 && boxes[i].y0 <= boxes[*j].y1 {
                let (a, b) = (root(&mut of, i), root(&mut of, *j));
                of[a.max(b)] = a.min(b);
            }
        }
        open.push(i);
    }
    // a group stands where its first subpath stood
    let mut out: Vec<BezPath> = vec![BezPath::new(); subs.len()];
    for (i, s) in subs.iter().enumerate() {
        let r = root(&mut of, i);
        out[r].extend(s.elements().iter().copied());
    }
    out.retain(|p| !p.elements().is_empty());
    out
}

/// Makes paths for a reader that fills by the even-odd rule. The same letters come again and again in
/// a text: it keeps in mind what became of each shape (`None`: nothing), without where it stood.
#[derive(Default)]
pub struct EvenOdd(HashMap<u64, Option<BezPath>>);

impl EvenOdd {
    /// A path that is filled by the nonzero rule: contours that lie over each other are united, the
    /// others stay as they were drawn.
    pub fn path(&mut self, path: &BezPath) -> BezPath {
        self.united(path).0
    }

    /// The same, and whether anything was united.
    pub fn united(&mut self, path: &BezPath) -> (BezPath, bool) {
        let (mut out, mut any) = (BezPath::new(), false);
        for s in shapes(path) {
            let at = s.elements()[0].end_point().unwrap_or_default().to_vec2();
            let united = self.0.entry(shape_key(&s)).or_insert_with(|| geom::fill_rules_differ(&s).then(|| Affine::translate(-at) * geom::simplify_self(&s)));
            match united {
                Some(p) => {
                    out.extend(p.iter().map(|el| Affine::translate(at) * el));
                    any = true;
                }
                None => out.extend(s.elements().iter().copied()),
            }
        }
        (out, any)
    }
}

/// What a shape looks like, wherever it stands (to a millionth of its unit).
fn shape_key(path: &BezPath) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let start = path.elements()[0].end_point().unwrap_or_default();
    let mut h = DefaultHasher::new();
    let mut add = |kind: u8, points: &[Point]| {
        kind.hash(&mut h);
        points.iter().for_each(|p| [p.x - start.x, p.y - start.y].map(|v| (v * 1e6).round() as i64).hash(&mut h));
    };
    for el in path.elements() {
        match el {
            PathEl::MoveTo(p) => add(0, &[*p]),
            PathEl::LineTo(p) => add(1, &[*p]),
            PathEl::QuadTo(a, p) => add(2, &[*a, *p]),
            PathEl::CurveTo(a, b, p) => add(3, &[*a, *b, *p]),
            PathEl::ClosePath => add(4, &[]),
        }
    }
    h.finish()
}

/// A path in parts of at most `max` points. A shape stays together with its holes; one that is
/// too big by itself is cut into pieces for its fill, lapping over each other by `lap` so that no
/// light shows between them, and its outline is drawn over them by open curves.
pub fn split(path: BezPath, max: usize, fill: bool, outline: bool, lap: f64) -> Vec<Part> {
    if size(&path) <= max {
        return vec![Part { path, fill, outline }];
    }
    let mut out = vec![];
    let (mut cur, mut full) = (BezPath::new(), 0);
    // (a line has no holes to keep together)
    for s in if fill { shapes(&path) } else { geom::subpaths(&path) } {
        let more = size(&s);
        if full + more > max && full > 0 {
            out.push(Part { path: std::mem::take(&mut cur), fill, outline });
            full = 0;
        }
        if more <= max {
            cur.extend(s.elements().iter().copied());
            full += more;
            continue;
        }
        if fill {
            let mut cut = vec![];
            pieces(s.clone(), max, lap, &mut cut);
            out.extend(cut.into_iter().map(|path| Part { path, fill: true, outline: false }));
        }
        if outline {
            out.extend(runs(&s, max).into_iter().map(|path| Part { path, fill: false, outline: true }));
        }
    }
    if !cur.elements().is_empty() {
        out.push(Part { path: cur, fill, outline });
    }
    out
}

/// The line of a path as curves of at most `max` points, one after the other.
fn runs(path: &BezPath, max: usize) -> Vec<BezPath> {
    let mut out = vec![];
    for s in geom::subpaths(path) {
        if size(&s) <= max {
            out.push(s);
            continue;
        }
        let (mut first, mut last) = (Point::ZERO, Point::ZERO);
        let (mut cur, mut full) = (BezPath::new(), 0);
        for el in s.elements() {
            // closing one run would lead back to its own start, not to the path's
            let el = if *el == PathEl::ClosePath { PathEl::LineTo(first) } else { *el };
            if let PathEl::MoveTo(p) = el {
                first = p;
            }
            if full + cost(&el) > max {
                out.push(std::mem::take(&mut cur));
                cur.move_to(last);
                full = 1;
            }
            cur.push(el);
            full += cost(&el);
            last = el.end_point().unwrap_or(last);
        }
        out.push(cur);
    }
    out.retain(|p| p.elements().len() > 1);
    out
}

/// A filled path in pieces of at most `max` points: cut in two at its middle node, across its
/// longer side, until every piece fits.
fn pieces(path: BezPath, max: usize, lap: f64, out: &mut Vec<BezPath>) {
    if size(&path) <= max {
        out.push(path);
        return;
    }
    let b = path.bounding_box();
    let wide = b.width() >= b.height();
    for across_x in [wide, !wide] {
        let mut at: Vec<f64> = path.elements().iter().filter_map(|e| e.end_point()).map(|p| if across_x { p.x } else { p.y }).collect();
        let mid = at.len() / 2;
        let cut = *at.select_nth_unstable_by(mid, f64::total_cmp).1;
        let (low, high) = (half(&path, across_x, cut + lap, true), half(&path, across_x, cut, false));
        // a cut has to bring both sides nearer to the size
        let worth = size(&path) * 9 / 10;
        if size(&low) < worth && size(&high) < worth {
            pieces(low, max, lap, out);
            pieces(high, max, lap, out);
            return;
        }
    }
    // all its nodes in one place: there is no area to speak of
    out.extend(runs(&path, max));
}

/// What a filled path covers on one side of a line across the x (or y) axis. The parts beyond
/// it are replaced by the way along the line, which covers nothing.
fn half(path: &BezPath, across_x: bool, at: f64, low: bool) -> BezPath {
    let off = |p: Point| (if across_x { p.x } else { p.y }) - at;
    let mut out = BezPath::new();
    for mut s in geom::subpaths(path) {
        if s.elements().last() != Some(&PathEl::ClosePath) {
            s.close_path();
        }
        let mut cur = BezPath::new();
        let mut last = Point::ZERO;
        for seg in s.segments() {
            let mut ts = crossings(&seg, off);
            ts.push(1.0);
            let mut from = 0.0;
            for to in ts {
                let piece = if from == 0.0 && to == 1.0 { seg } else { seg.subsegment(from..to) };
                from = to;
                if (off(piece.eval(0.5)) <= 0.0) != low {
                    continue;
                }
                if cur.elements().is_empty() {
                    cur.move_to(piece.start());
                } else if last.distance(piece.start()) > 1e-6 {
                    cur.line_to(piece.start());
                }
                cur.push(piece.as_path_el());
                last = piece.end();
            }
        }
        if cur.elements().len() > 1 {
            cur.close_path();
            out.extend(cur.elements().iter().copied());
        }
    }
    out
}

/// Where a segment crosses the line `off` measures the distance to: its parameters, in order.
fn crossings(seg: &PathSeg, off: impl Fn(Point) -> f64) -> Vec<f64> {
    let mut ts: Vec<f64> = match seg {
        PathSeg::Line(l) => {
            let (a, b) = (off(l.p0), off(l.p1));
            if (a < 0.0) == (b < 0.0) {
                vec![]
            } else {
                vec![a / (a - b)]
            }
        }
        _ => {
            let c = seg.to_cubic();
            let (a, b, c, d) = (off(c.p0), off(c.p1), off(c.p2), off(c.p3));
            kurbo::common::solve_cubic(a, 3.0 * (b - a), 3.0 * (c - 2.0 * b + a), d - 3.0 * c + 3.0 * b - a).into_iter().collect()
        }
    };
    ts.retain(|t| *t > 1e-9 && *t < 1.0 - 1e-9);
    ts.sort_by(f64::total_cmp);
    ts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ring of `n` straight sides with a round hole, the hole after the outer contour.
    fn ring(n: usize) -> BezPath {
        let at = |k: usize, r: f64| {
            let a = k as f64 / n as f64 * std::f64::consts::TAU;
            Point::new(500.0 + a.cos() * r, 500.0 + a.sin() * r)
        };
        let mut bp = BezPath::new();
        for r in [400.0, 250.0] {
            bp.move_to(at(0, r));
            for k in 1..n {
                // every tenth side a curve, bent outwards a little
                if k % 10 == 0 {
                    let (a, b) = (at(k - 1, r), at(k, r));
                    let out = (a.midpoint(b) - Point::new(500.0, 500.0)).normalize() * 0.5;
                    bp.curve_to(a.lerp(b, 0.3) + out, a.lerp(b, 0.7) + out, b);
                } else {
                    bp.line_to(at(k, r));
                }
            }
            bp.close_path();
        }
        bp
    }

    fn filled(parts: &[Part], p: Point) -> bool {
        parts.iter().any(|x| x.fill && geom::contains(&x.path, p, true))
    }

    #[test]
    fn a_big_shape_is_cut_without_losing_its_hole() {
        let path = ring(6000);
        let parts = split(path.clone(), 1000, true, true, 0.05);
        assert!(parts.iter().all(|p| size(&p.path) <= 1000 && p.fill != p.outline));
        for i in 0..100 {
            for j in 0..100 {
                let p = Point::new(i as f64 * 10.0 + 3.3, j as f64 * 10.0 + 7.1);
                assert_eq!(filled(&parts, p), geom::contains(&path, p, true), "{p:?}");
            }
        }
        // the outline is all there, and has no line across the ring
        let line: f64 = parts.iter().filter(|p| p.outline).flat_map(|p| p.path.segments().collect::<Vec<_>>()).map(|s| s.start().distance(s.end())).sum();
        let round = std::f64::consts::TAU * 650.0;
        assert!((line - round).abs() < 5.0, "{line} vs {round}");
    }

    #[test]
    fn shapes_keep_their_holes_and_stay_whole() {
        // 50 small rings: each one fits, so none is cut and none loses its hole
        let mut path = BezPath::new();
        let (mut outer, mut holes) = (BezPath::new(), BezPath::new());
        for i in 0..50 {
            let c = Point::new(i as f64 * 100.0, 0.0);
            outer.extend(kurbo::Circle::new(c, 40.0).path_elements(0.1));
            holes.extend(kurbo::Circle::new(c, 20.0).path_elements(0.1));
        }
        path.extend(outer.elements().iter().copied());
        path.extend(holes.elements().iter().copied());
        let parts = split(path, 100, true, true, 0.0);
        assert!(parts.len() > 5 && parts.iter().all(|p| p.fill && p.outline && size(&p.path) <= 100));
        for i in 0..50 {
            let c = Point::new(i as f64 * 100.0, 0.0);
            assert!(!filled(&parts, c) && filled(&parts, c + (30.0, 0.0)), "ring {i}");
        }
    }

    #[test]
    fn only_overlapping_contours_are_united() {
        let bar = |x0: f64, y0: f64, x1: f64, y1: f64| Rect::new(x0, y0, x1, y1).to_path(0.1);
        let mut path = bar(0.0, 40.0, 100.0, 60.0);
        path.extend(bar(40.0, 0.0, 60.0, 100.0));
        // and a circle by itself, which has to keep its curves
        let circle = kurbo::Circle::new((200.0, 50.0), 30.0).to_path(0.1);
        path.extend(circle.elements().iter().copied());
        let mut even_odd = EvenOdd::default();
        let out = even_odd.path(&path);
        assert!(!geom::contains(&path, Point::new(50.0, 50.0), true), "the crossing is a hole before");
        for p in [(50.0, 50.0), (10.0, 50.0), (50.0, 90.0), (200.0, 50.0)] {
            assert!(geom::contains(&out, p.into(), true), "{p:?}");
        }
        assert!(!geom::contains(&out, Point::new(10.0, 10.0), true));
        let tail: Vec<PathEl> = out.elements().iter().copied().skip(out.elements().len() - circle.elements().len()).collect();
        assert_eq!(tail, circle.elements());
        // the same shapes elsewhere, by what is known of them
        let away = Affine::translate((333.3, -77.7));
        let (moved, known) = (even_odd.path(&(away * path)), even_odd.0.len());
        assert_eq!((known, moved.elements().len()), (2, out.elements().len()));
        for (a, b) in moved.elements().iter().zip((away * out).elements()) {
            assert!(a.end_point().unwrap_or_default().distance(b.end_point().unwrap_or_default()) < 1e-9, "{a:?} {b:?}");
        }
    }
}
