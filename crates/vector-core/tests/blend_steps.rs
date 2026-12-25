//! The outlines of a blend's steps (#167): made of the curves of its two objects, so smooth at any
//! size, and between points that belong together, so ovals give ovals that stand as the two do.

use kurbo::{Affine, BezPath, ParamCurve, ParamCurveDeriv, ParamCurveNearest, PathSeg, Point, Shape, Vec2};
use std::f64::consts::{PI, TAU};
use vector_core::blend_path as bp;
use vector_core::object::{blend_steps, BlendObj, CornerType, EllipseKind, EllipseShape, PolygonKind, PolygonShape, RectShape};
use vector_core::pairing::Pairing;
use vector_core::path::NodePath;
use vector_core::{Document, ObjKind, Object, Style};

const ARROW: &str = "M-30 -8 L6 -8 L6 -20 L30 0 L6 20 L6 8 L-30 8 Z";
const HEART: &str = "M0 30 C -10 18 -30 5 -30 -12 C -30 -32 -6 -32 0 -14 C 6 -32 30 -32 30 -12 C 30 5 10 18 0 30 Z";
const DROP: &str = "M0 -30 C 4 -10 18 0 18 14 C 18 24 10 32 0 32 C -10 32 -18 24 -18 14 C -18 0 -4 -10 0 -30 Z";
const HOUSE: &str = "M-24 30 L-24 -6 L0 -30 L24 -6 L24 30 Z";
const TRAPEZOID: &str = "M-10 -25 L10 -25 L34 25 L-34 25 Z";
const LEAF: &str = "M0 -32 C 14 -12 14 12 0 32 C -14 12 -14 -12 0 -32 Z";

fn object(kind: ObjKind) -> Object {
    Object::new(1, kind, Affine::IDENTITY, Style::default())
}

fn ellipse(rx: f64, ry: f64) -> Object {
    object(ObjKind::Ellipse(EllipseShape { w: 2.0 * rx, h: 2.0 * ry, kind: EllipseKind::Ellipse, start: 0.0, end: 0.0, clockwise: false }))
}

fn rect(w: f64, h: f64, r: f64) -> Object {
    object(ObjKind::Rect(RectShape { w, h, radii: [r; 4], corner: CornerType::Round }))
}

fn polygon(kind: PolygonKind, sides: u32, sharpness: f64) -> Object {
    object(ObjKind::Polygon(PolygonShape { kind, sides, w: 60.0, h: 60.0, sharpness, nodes: Default::default() }))
}

fn curve(bez: &BezPath) -> Object {
    object(ObjKind::Path(NodePath::from_bez(bez)))
}

fn svg(d: &str) -> Object {
    curve(&BezPath::from_svg(d).unwrap())
}

/// A round outline with `n` smooth nodes and `waves` waves on it.
fn wavy(n: usize, waves: f64, depth: f64) -> Object {
    let at = |a: f64| Point::new(a.cos(), a.sin()).to_vec2() * 30.0 * (1.0 + depth * (a * waves).sin());
    // (handles as long as those of a circle)
    let slope = |a: f64| (at(a + 1e-5) - at(a - 1e-5)) / 2e-5 * (4.0 / 3.0 * (PI / 2.0 / n as f64).tan());
    let mut p = BezPath::new();
    p.move_to(at(0.0).to_point());
    for k in 0..n {
        let (a, b) = (k as f64 * TAU / n as f64, ((k + 1) % n) as f64 * TAU / n as f64);
        p.curve_to((at(a) + slope(a)).to_point(), (at(b) - slope(b)).to_point(), at(b).to_point());
    }
    p.close_path();
    curve(&p)
}

/// Turned about its middle.
fn turned(mut o: Object, degrees: f64) -> Object {
    let c = o.bounds().center();
    o.apply_transform(Affine::rotate_about(degrees.to_radians(), c));
    o
}

/// Mirrored left to right: its outline runs the other way round.
fn mirrored(mut o: Object) -> Object {
    let c = o.bounds().center().to_vec2();
    o.apply_transform(Affine::translate(c) * Affine::scale_non_uniform(-1.0, 1.0) * Affine::translate(-c));
    o
}

/// Converted to curves, the outline starting at the node `first`.
fn converted(o: &Object, first: usize) -> Object {
    let mut np = NodePath::from_bez(&o.world_path());
    np.subpaths[0].nodes.rotate_left(first);
    curve(&np.to_bez())
}

/// A blend of `a` to `b`, which is put further to the right.
fn blend(a: &Object, b: &Object, steps: u32) -> BlendObj {
    let mut b = b.clone();
    b.apply_transform(Affine::translate((900.0, 40.0)));
    BlendObj { start: Box::new(a.clone()), end: Box::new(b), steps, ..Default::default() }
}

fn steps(a: &Object, b: &Object, n: u32) -> Vec<Object> {
    let out = blend_steps(&blend(a, b, n), || 0);
    assert_eq!(out.len(), n as usize);
    out
}

/// The curves and lines of an outline that have a length.
fn segments(o: &Object) -> Vec<PathSeg> {
    let runs = |s: &PathSeg| {
        let c = s.to_cubic();
        [c.p1, c.p2, c.p3].iter().any(|p| (*p - c.p0).hypot() > 1e-9)
    };
    o.world_path().segments().filter(runs).collect()
}

/// How far (degrees) an outline turns at the nodes between its segments, and for a closed one at
/// its first node.
fn turns(o: &Object, closed: bool) -> Vec<f64> {
    let segs = segments(o);
    let way = |s: &PathSeg, t: f64, near: f64| {
        let d = s.to_cubic().deriv();
        let v = d.eval(t).to_vec2();
        if v.hypot() > 1e-9 { v } else { d.eval(near).to_vec2() }
    };
    let n = segs.len();
    (!closed as usize..n)
        .map(|i| {
            let (x, y) = (way(&segs[(i + n - 1) % n], 1.0, 0.999), way(&segs[i], 0.0, 0.001));
            x.cross(y).atan2(x.dot(y)).to_degrees().abs()
        })
        .collect()
}

/// The sharpest corner of a closed outline, in degrees.
fn sharpest(o: &Object) -> f64 {
    turns(o, true).into_iter().fold(0.0, f64::max)
}

/// The nodes where a closed outline turns more than a few degrees.
fn corners(o: &Object) -> usize {
    turns(o, true).iter().filter(|t| **t > 5.0).count()
}

fn area(o: &Object) -> f64 {
    o.world_path().area().abs()
}

/// How far the outline of `o` is at most from the upright ellipse about its middle.
fn off_ellipse(o: &Object, rx: f64, ry: f64) -> f64 {
    let c = o.bounds().center();
    let mut worst = 0.0f64;
    for s in segments(o) {
        for k in 0..32 {
            let p = s.eval(k as f64 / 32.0) - c;
            let r = (p.x / rx).hypot(p.y / ry);
            let slope = (p.x / (rx * rx)).hypot(p.y / (ry * ry)) / r;
            worst = worst.max((r - 1.0).abs() / slope);
        }
    }
    worst
}

/// How far the outline of `o` is at most from that of `q`, both about their middles, as a part of
/// the size of `q`.
fn apart(o: &Object, q: &Object) -> f64 {
    let (co, cq) = (o.bounds().center(), q.bounds().center());
    let other = segments(q);
    let far = |p: Point| other.iter().map(|s| s.nearest(p, 1e-6).distance_sq).fold(f64::INFINITY, f64::min).sqrt();
    let worst = segments(o).iter().flat_map(|s| (0..8).map(|k| s.eval(k as f64 / 8.0)).collect::<Vec<_>>()).map(|p| far(cq + (p - co))).fold(0.0, f64::max);
    worst / q.bounds().width().max(q.bounds().height())
}

/// The direction of the long side of a closed outline, degrees from upright.
fn lean(o: &Object) -> f64 {
    let c = o.bounds().center();
    let pts: Vec<Vec2> = segments(o).iter().flat_map(|s| (0..32).map(|k| s.eval(k as f64 / 32.0) - c).collect::<Vec<_>>()).collect();
    let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
    for i in 0..pts.len() {
        let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
        let k = p.cross(q);
        xx += (p.x * p.x + p.x * q.x + q.x * q.x) * k / 12.0;
        yy += (p.y * p.y + p.y * q.y + q.y * q.y) * k / 12.0;
        xy += (p.x * q.y + 2.0 * p.x * p.y + 2.0 * q.x * q.y + q.x * p.y) * k / 24.0;
    }
    let s = o.world_path().area().signum();
    ((-2.0 * xy * s).atan2((yy - xx) * s) / 2.0).to_degrees()
}

/// The report: a circle and a tall oval, at the sizes of its picture and others. Every step is the
/// oval between the two, without a corner and without a lean, however the tall one was made: drawn
/// tall, drawn wide and turned, mirrored, converted to curves with another first node.
#[test]
fn ovals_give_ovals() {
    let mut report = String::new();
    let mut bad = false;
    for (r, rx, ry) in [(6.0, 6.4, 31.8), (2.0, 10.0, 10.0), (19.0, 20.0, 99.0), (50.0, 30.0, 160.0), (300.0, 40.0, 700.0)] {
        let a = ellipse(r, r);
        let tall = ellipse(rx, ry);
        let wide = turned(ellipse(ry, rx), 90.0);
        for (what, b) in [
            ("tall", tall.clone()),
            ("wide, turned", wide.clone()),
            ("tall, mirrored", mirrored(tall.clone())),
            ("wide, turned and mirrored", mirrored(wide.clone())),
            ("converted, second node first", converted(&tall, 1)),
            ("wide, turned and converted, third node first", converted(&wide, 2)),
        ] {
            let (mut off, mut corner, mut tilt) = (0.0f64, 0.0f64, 0.0f64);
            for (k, o) in steps(&a, &b, 20).iter().enumerate() {
                let t = (k + 1) as f64 / 21.0;
                let (x, y) = (r + (rx - r) * t, r + (ry - r) * t);
                off = off.max(off_ellipse(o, x, y) / x.max(y));
                corner = corner.max(sharpest(o));
                if (y - x).abs() > 0.02 * x {
                    tilt = tilt.max(lean(o).abs());
                }
            }
            let ok = off < 0.002 && corner < 0.01 && tilt < 0.05;
            bad |= !ok;
            report += &format!("{} circle {r}, oval {rx} x {ry} {what}: off by {:.3} %, sharpest corner {corner:.3}°, lean {tilt:.3}°\n", if ok { "ok " } else { "BAD" }, off * 100.0);
        }
    }
    println!("{report}");
    assert!(!bad, "\n{report}");
}

/// The same with a circle that came in as many small curves, as from a tracing or another program.
#[test]
fn a_circle_of_many_curves_gives_ovals_too() {
    for n in [3, 90, 500] {
        for (k, o) in steps(&turned(wavy(n, 0.0, 0.0), 11.0), &ellipse(8.0, 50.0), 7).iter().enumerate() {
            let t = (k + 1) as f64 / 8.0;
            let (x, y) = (30.0 - 22.0 * t, 30.0 + 20.0 * t);
            let off = off_ellipse(o, x, y) / x.max(y);
            assert!(off < 0.002, "{n} curves, step {k}: off by {:.3} %", off * 100.0);
            assert!(sharpest(o) < 0.1, "{n} curves, step {k}: a corner of {}°", sharpest(o));
        }
    }
}

/// A wide rectangle becomes a tall one over rectangles, rounded corners get rounder, and four
/// corners stay four.
#[test]
fn rectangles_give_rectangles() {
    let a = rect(70.0, 20.0, 0.0);
    let tall = rect(20.0, 64.0, 0.0);
    for (what, b) in [("tall", tall.clone()), ("mirrored", mirrored(tall.clone())), ("converted", converted(&tall, 2)), ("turned", turned(rect(64.0, 20.0, 0.0), 90.0))] {
        for (k, o) in steps(&a, &b, 9).iter().enumerate() {
            let t = (k + 1) as f64 / 10.0;
            let (w, h) = (70.0 - 50.0 * t, 20.0 + 44.0 * t);
            let r = o.bounds();
            assert_eq!(segments(o).len(), 4, "{what}, step {k}");
            assert!((r.width() - w).abs() < 1e-6 && (r.height() - h).abs() < 1e-6 && (area(o) - w * h).abs() < 1e-6, "{what}, step {k}: {} x {}, area {}, not {w} x {h}", r.width(), r.height(), area(o));
        }
    }
    for (from, to) in [(4.0, 26.0), (0.5, 29.5), (12.0, 9.0)] {
        for (k, o) in steps(&rect(60.0, 60.0, from), &rect(60.0, 60.0, to), 9).iter().enumerate() {
            let r = from + (to - from) * (k + 1) as f64 / 10.0;
            let want = 3600.0 - (4.0 - PI) * r * r;
            assert!((area(o) - want).abs() < 0.001 * want && sharpest(o) < 0.01, "radius {r} between {from} and {to}: area {}, not {want}, sharpest corner {}°", area(o), sharpest(o));
        }
    }
    for (what, b) in [("a square", rect(56.0, 56.0, 0.0)), ("its copy upside down", turned(svg(TRAPEZOID), 180.0))] {
        for o in steps(&svg(TRAPEZOID), &b, 9) {
            assert_eq!(segments(&o).len(), 4, "a trapezoid and {what} have only four corners between them");
        }
    }
}

/// Two shapes that stand upright have upright steps, as symmetrical as they are, and none of them
/// is smaller than both.
#[test]
fn upright_shapes_give_upright_steps() {
    let star = polygon(PolygonKind::Star, 5, 50.0);
    let ring = "M30 0 C30 16.6 16.6 30 0 30 C-16.6 30 -30 16.6 -30 0 C-30 -16.6 -16.6 -30 0 -30 C16.6 -30 30 -16.6 30 0 Z M12 0 C12 -6.6 6.6 -12 0 -12 C-6.6 -12 -12 -6.6 -12 0 C-12 6.6 -6.6 12 0 12 C6.6 12 12 6.6 12 0 Z";
    let frame = "M-30 -30 L30 -30 L30 30 L-30 30 Z M-12 -12 L-12 12 L12 12 L12 -12 Z";
    let mut report = String::new();
    let mut bad = false;
    for (what, a, b) in [
        ("star to circle", star.clone(), ellipse(30.0, 30.0)),
        ("circle to star", ellipse(30.0, 30.0), star.clone()),
        ("pentagon to star", polygon(PolygonKind::Polygon, 5, 0.0), star),
        ("square to circle", rect(56.0, 56.0, 0.0), ellipse(30.0, 30.0)),
        ("heart to circle", svg(HEART), ellipse(30.0, 30.0)),
        ("heart to drop", svg(HEART), svg(DROP)),
        ("leaf to oval", svg(LEAF), ellipse(20.0, 30.0)),
        ("ring to frame", svg(ring), svg(frame)),
        ("wide to tall oval", ellipse(34.0, 8.0), ellipse(8.0, 34.0)),
        ("drop to drop upside down", svg(DROP), turned(svg(DROP), 180.0)),
        ("heart upside down", svg(HEART), turned(svg(HEART), 180.0)),
        ("arrow down to up", turned(svg(ARROW), 90.0), turned(svg(ARROW), -90.0)),
        ("house upside down", svg(HOUSE), turned(svg(HOUSE), 180.0)),
        ("house to star", svg(HOUSE), polygon(PolygonKind::Star, 5, 50.0)),
        ("trapezoid upside down", svg(TRAPEZOID), turned(svg(TRAPEZOID), 180.0)),
        ("trapezoid to diamond", svg(TRAPEZOID), turned(rect(46.0, 46.0, 0.0), 45.0)),
        ("tall triangle upside down", svg("M0 -32 L16 32 L-16 32 Z"), svg("M0 32 L16 -32 L-16 -32 Z")),
        ("wide to tall pill", rect(64.0, 20.0, 10.0), rect(20.0, 64.0, 10.0)),
    ] {
        let all = steps(&a, &b, 9);
        let skew = all.iter().map(|o| apart(o, &mirrored(o.clone()))).fold(0.0, f64::max);
        let small = all.iter().map(area).fold(f64::INFINITY, f64::min) / area(&a).min(area(&b));
        let ok = skew < 0.005 && small > 0.99;
        bad |= !ok;
        report += &format!("{} {what}: {:.3} % from its mirror image, smallest {:.3} of the smaller one\n", if ok { "ok " } else { "BAD" }, skew * 100.0, small);
    }
    println!("{report}");
    assert!(!bad, "\n{report}");
}

/// Two objects of which one is a turned copy of the other: the steps are that shape too, turned
/// by a part of it.
#[test]
fn a_turned_copy_turns() {
    let mut report = String::new();
    let mut bad = false;
    for (what, a, degrees) in [
        ("arrow", svg(ARROW), 45.0),
        ("arrow", svg(ARROW), 90.0),
        ("arrow", svg(ARROW), -120.0),
        ("heart", svg(HEART), 60.0),
        ("drop", svg(DROP), 90.0),
        ("leaf", svg(LEAF), -30.0),
        ("oval", ellipse(34.0, 8.0), 30.0),
        ("oval", ellipse(34.0, 8.0), -60.0),
        ("rectangle", rect(64.0, 20.0, 0.0), 50.0),
        ("square", rect(46.0, 46.0, 0.0), 40.0),
        ("rounded rectangle", rect(64.0, 20.0, 6.0), -35.0),
    ] {
        for (how, b) in [("", turned(a.clone(), degrees)), (", converted", converted(&turned(a.clone(), degrees), 1))] {
            let mut off = 0.0f64;
            for (k, o) in steps(&a, &b, 5).iter().enumerate() {
                // every point goes straight from its place to the turned one
                let t = (k + 1) as f64 / 6.0;
                let way = Vec2::new(1.0 - t, 0.0) + Vec2::from_angle(degrees.to_radians()) * t;
                let mut want = turned(a.clone(), way.atan2().to_degrees());
                want.apply_transform(Affine::scale(way.hypot()));
                off = off.max(apart(o, &want));
            }
            let ok = off < 0.003;
            bad |= !ok;
            report += &format!("{} {what} turned by {degrees}°{how}: off by {:.3} %\n", if ok { "ok " } else { "BAD" }, off * 100.0);
        }
    }
    println!("{report}");
    assert!(!bad, "\n{report}");
}

/// The steps don't depend on where the outlines start or which way round they run.
#[test]
fn the_first_node_and_the_direction_dont_matter() {
    for (what, a, b) in [
        ("arrow to heart", svg(ARROW), svg(HEART)),
        ("star to circle", polygon(PolygonKind::Star, 5, 50.0), ellipse(30.0, 30.0)),
        ("wavy ones", wavy(7, 3.0, 0.2), wavy(5, 2.0, 0.3)),
        ("drop to leaf", svg(DROP), svg(LEAF)),
    ] {
        let want = steps(&a, &b, 3);
        for first in 0..segments(&b).len() {
            for back in [false, true] {
                let mut b = converted(&b, first);
                if back {
                    b = curve(&b.world_path().reverse_subpaths());
                }
                for (k, (o, w)) in steps(&a, &b, 3).iter().zip(&want).enumerate() {
                    let d = apart(o, w);
                    assert!(d < 0.002, "{what}, node {first} first, reversed: {back}: step {k} is off by {:.3} %", d * 100.0);
                }
            }
        }
    }
}

/// Where both outlines run on smoothly the steps do, also with other numbers of nodes.
#[test]
fn smooth_outlines_give_smooth_steps() {
    for (n, m) in [(7, 5), (4, 9), (12, 40)] {
        for o in steps(&wavy(n, 3.0, 0.2), &turned(wavy(m, 2.0, 0.3), 20.0), 9) {
            assert!(sharpest(&o) < 0.01, "{n} and {m} nodes: a corner of {}°", sharpest(&o));
        }
    }
    // open curves keep their ends and stay open
    let a = svg("M-35 0 C-25 -30 -15 -30 -5 0 C5 30 15 30 25 0");
    let b = svg("M-60 -10 C-20 -10 20 10 60 10");
    for (k, o) in steps(&a, &b, 5).iter().enumerate() {
        let t = (k + 1) as f64 / 6.0;
        let (path, want) = (o.world_path(), Vec2::new(60.0, 0.0).lerp(Vec2::new(120.0, 20.0), t));
        let segs = segments(o);
        let across = segs[segs.len() - 1].end() - segs[0].start();
        assert!((across - want).hypot() < 1e-6, "step {k} goes {across:?}, not {want:?}");
        assert!(!path.elements().contains(&kurbo::PathEl::ClosePath), "step {k} is closed");
        assert!(turns(o, false).iter().all(|t| *t < 0.01), "step {k} has a corner: {:?}", turns(o, false));
    }
}

/// Map Nodes: the matched nodes go to each other, and the steps turn with them; a split keeps that.
#[test]
fn matched_nodes_go_to_each_other() {
    let star = polygon(PolygonKind::Star, 5, 50.0);
    let mut doc = Document::new(1200.0, 400.0);
    let id = doc.new_id();
    doc.pages[0].layers.last_mut().unwrap().objects.push(Object::new(id, ObjKind::Blend(blend(&star, &star, 3)), Affine::IDENTITY, Style::default()));
    let all = |doc: &Document| blend_steps(bp::blend_of(doc, id).unwrap(), || 0);
    for o in all(&doc) {
        assert!(apart(&o, &star) < 1e-6, "two equal stars have that star between them");
    }
    // the tip at the top goes to the next one, 72° on
    let bl = bp::blend_of(&doc, id).unwrap().clone();
    let tip = |o: &Object, k: usize| bp::map_node_at(o, bp::map_candidates(o)[2 * k].0 + Vec2::new(0.1, 0.0), 1.0).unwrap();
    let ((sub, fa), (_, fb)) = (tip(&bl.start, 0), tip(&bl.end, 1));
    assert!(bp::map_nodes(&mut doc, id, sub, fa, fb));
    let before = all(&doc);
    let mut want = turned(star.clone(), 36.0);
    want.apply_transform(Affine::scale(36.0f64.to_radians().cos()));
    assert!(apart(&before[1], &want) < 1e-6, "the middle step isn't the star turned half the way");
    bp::split(&mut doc, id, 2).unwrap();
    for (o, w) in all(&doc).iter().zip(&before) {
        assert!(apart(o, w) < 1e-6, "the split changed the steps");
    }
}

/// Blend Rotation turns the steps, which stay the shapes they are.
#[test]
fn blend_rotation_turns_the_steps() {
    let mut b = blend(&ellipse(8.0, 34.0), &ellipse(10.0, 50.0), 5);
    b.rotation = 90.0;
    for (k, o) in blend_steps(&b, || 0).iter().enumerate() {
        let t = (k + 1) as f64 / 6.0;
        let back = turned(o.clone(), -90.0 * t);
        assert!(off_ellipse(&back, 8.0 + 2.0 * t, 34.0 + 16.0 * t) < 0.05 && lean(&back).abs() < 0.05, "step {k} isn't the oval turned by {}°", 90.0 * t);
    }
}

/// Whatever the outlines and their nodes, the way from the one to the other starts at the first and
/// ends at the second: no piece is left out, taken twice or out of order.
#[test]
fn the_way_leads_from_the_one_outline_to_the_other() {
    let mut seed = 7u64;
    let mut random = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    let mut tried = 0;
    for round in 0..1500 {
        let mut round_places = |n: usize| -> Vec<Vec2> {
            let mut angles: Vec<f64> = (0..n).map(|_| random() * TAU).collect();
            angles.sort_by(f64::total_cmp);
            angles.iter().map(|a| Vec2::from_angle(*a) * 100.0 * (0.4 + 0.6 * random())).collect()
        };
        let places = round_places(2 + round % 6);
        // every other time the second one has its nodes at nearly the same places
        let others = if round % 2 == 0 { places.clone() } else { round_places(2 + round % 5) };
        // straight sides and curves, and up to three more nodes close to each
        let mut outline = |places: &[Vec2]| {
            let mut nodes: Vec<Vec2> = vec![];
            for (i, p) in places.iter().enumerate() {
                let on = places[(i + 1) % places.len()] - *p;
                nodes.push(*p);
                for _ in 0..(random() * 4.0) as usize {
                    nodes.push(nodes[nodes.len() - 1] + on * 10f64.powf(-2.0 - 3.0 * random()));
                }
            }
            let mut p = BezPath::new();
            p.move_to(nodes[0].to_point());
            for i in 0..nodes.len() {
                let (from, to) = (nodes[i], nodes[(i + 1) % nodes.len()]);
                let mut near = |f: f64| (from.lerp(to, f) + Vec2::new(random() - 0.5, random() - 0.5) * (to - from).hypot()).to_point();
                let (c, d) = (near(0.3), near(0.7));
                if random() < 0.5 { p.line_to(to.to_point()) } else { p.curve_to(c, d, to.to_point()) }
            }
            if round % 3 > 0 {
                p.close_path();
            }
            p
        };
        let (a, b) = (outline(&places), outline(&others));
        // (nodes that are all but smooth become smooth)
        let nearly = |p: &BezPath| turns(&curve(p), true).iter().any(|t| *t > 1e-3 && *t < 3.1);
        if nearly(&a) || nearly(&b) {
            continue;
        }
        tried += 1;
        let map = if round % 5 == 0 { (Some((0, random())), Some((0, random()))) } else { (None, None) };
        let way = Pairing::new(&a, &b, map);
        for (t, end) in [(0.0, &a), (1.0, &b)] {
            let (o, w) = (curve(&way.at(t)), curve(end));
            let off = apart(&o, &w).max(apart(&w, &o));
            assert!(off < 1e-4, "round {round}: at {t} the outline is {off} away\nfrom {}\n  to {}\n got {}", a.to_svg(), b.to_svg(), way.at(t).to_svg());
        }
    }
    assert!(tried > 500, "only {tried} pairs");
}

/// Outlines without a size, a middle or an area give steps too, and never one that can't be drawn.
#[test]
fn odd_outlines_are_safe() {
    let odd = [
        "",
        "M5 5",
        "M5 5 Z",
        "M5 5 L5 5 Z",
        "M0 0 L40 0",
        "M0 0 L40 0 Z",
        "M0 0 C40 -40 40 40 0 0 Z",
        "M0 0 C30 -40 30 40 60 0 C30 -40 30 40 0 0 Z",
        "M0 0 L20 20 L20 0 L0 20 Z",
        "M0 0 L1e-7 0 L0 1e-7 Z",
        "M0 0 L1e7 0 L0 1e7 Z",
        "M0 0 L10 0 L10 10 Z M20 20 L30 20 M40 40 L50 40 L50 50 L40 50 Z",
        ARROW,
    ];
    let subs = |o: &Object| vector_core::geom::subpaths(&o.world_path()).len();
    for a in odd {
        for b in odd {
            let (a, b) = (svg(a), svg(b));
            for o in steps(&a, &b, 2) {
                let path = o.world_path();
                assert!(path.segments().all(|s| s.to_cubic().p1.is_finite() && s.to_cubic().p2.is_finite() && s.end().is_finite()), "{path:?}");
                assert!(subs(&o) <= subs(&a).min(subs(&b)));
            }
        }
    }
    // Map Nodes with places that are no longer there
    for map in [(0, 0.99, 0.5), (3, 0.0, 0.0), (0, f64::NAN, 7.0)] {
        let mut b = blend(&svg(ARROW), &svg(HEART), 3);
        b.map = Some(map);
        assert!(blend_steps(&b, || 0).iter().all(|o| o.bounds().is_finite()));
    }
}

/// Taken out of the blend, a step is an object with few nodes, all smooth.
#[test]
fn a_split_step_is_a_smooth_curve() {
    let mut doc = Document::new(1200.0, 400.0);
    let id = doc.new_id();
    doc.pages[0].layers.last_mut().unwrap().objects.push(Object::new(id, ObjKind::Blend(blend(&ellipse(6.0, 6.0), &ellipse(6.4, 31.8), 20)), Affine::IDENTITY, Style::default()));
    let split = bp::split(&mut doc, id, 10).unwrap();
    let o = doc.find(split).unwrap();
    let ObjKind::Path(p) = &o.kind else { panic!("not a curve") };
    assert_eq!((p.subpaths.len(), p.node_count(), corners(o)), (1, 4, 0));
}
