//! The contour of an object (Effects ▸ Contour): its steps as they are drawn, how far they reach
//! (the selection frame goes round them), what a transformation does to them and separating them
//! from the object.

use crate::color::Color;
use crate::document::Document;
use crate::geom;
use crate::object::{accel, blend_color, blend_steps, union_bounds, ContourDir, ContourEffect, ObjId, ObjKind, Object};
use crate::offset::{Corner, Silhouette};
use crate::perspective::Projective;
use crate::style::{Fill, LineJoin, Outline, Style};
use kurbo::{Affine, BezPath, Point, Rect, Shape, Vec2};
use parking_lot::Mutex;
use std::sync::Arc;

/// The most steps a contour has; To Center stops there too.
pub const MOST: u32 = 64;

/// What a contour goes round, each path with its fill rule: the object's own outline, or those
/// of all the objects in a group, as one shape.
fn base(o: &Object, out: &mut Vec<(BezPath, bool)>) {
    match &o.kind {
        ObjKind::Group(c) => c.iter().filter(|x| x.visible).for_each(|x| base(x, out)),
        ObjKind::PowerClip { frame, .. } => base(frame, out),
        ObjKind::Blend(b) => {
            base(&b.start, out);
            base(&b.end, out);
            blend_steps(b, || 0).iter().for_each(|x| base(x, out));
        }
        _ => {
            let p = o.world_path();
            if !p.elements().is_empty() {
                // glyphs may overlap: text is never filled even-odd
                out.push((p, o.style.even_odd && !matches!(o.kind, ObjKind::Text(_))));
            }
        }
    }
}

/// The fill the steps start from: the object's, in a group the first one there is. Without one
/// the steps have no fill either.
pub fn start_fill(o: &Object) -> Option<&Fill> {
    first(o, &|x| !x.style.fill.is_none()).map(|x| &x.style.fill)
}

/// The outline the steps are drawn with: the object's, in a group the first one there is.
/// Without one the steps have none either.
pub fn start_outline(o: &Object) -> Option<&Outline> {
    first(o, &|x| x.style.outline.is_visible()).map(|x| &x.style.outline)
}

fn first<'a>(o: &'a Object, is: &dyn Fn(&Object) -> bool) -> Option<&'a Object> {
    match &o.kind {
        ObjKind::Group(c) => c.iter().find_map(|x| first(x, is)),
        ObjKind::PowerClip { frame, .. } => first(frame, is),
        ObjKind::Blend(b) => first(&b.start, is),
        _ => is(o).then_some(o),
    }
}

/// How the steps turn round corners. Pointed ones go as far as the corners of the object's
/// outline do (its miter limit), so a sharp corner makes no spike.
fn corner(o: &Object, c: &ContourEffect) -> Corner {
    match c.corner {
        1 => Corner::Round,
        2 => Corner::Bevel,
        _ => {
            let line = start_outline(o).or_else(|| first(o, &|_| true).map(|x| &x.style.outline));
            Corner::Miter(line.map_or(Outline::default().miter_limit, |l| l.miter_limit).max(1.0))
        }
    }
}

/// How far each step is from the object, the nearest first.
fn distances(c: &ContourEffect) -> Vec<f64> {
    if c.dir == ContourDir::ToCenter {
        return (1..=MOST).map(|k| c.offset.max(0.01) * k as f64).collect();
    }
    let n = c.steps.clamp(1, MOST);
    (1..=n).map(|k| c.offset * n as f64 * accel(k as f64 / n as f64, c.accel)).collect()
}

/// The steps and reach of the last few contours, each with where the object was then (its
/// outline's first point): the frame round a selected object, a click and a redraw ask for them
/// again and again, wherever the object is moved to.
struct Known {
    key: u64,
    paths: Option<(Point, Arc<Vec<BezPath>>)>,
    reach: Option<(Point, Rect)>,
}

static KNOWN: Mutex<Vec<Known>> = Mutex::new(Vec::new());

/// Everything the steps' shape depends on, as one number, and the outline's first point: the
/// place doesn't count.
fn key(parts: &[(BezPath, bool)], corner: Corner, distances: &[f64], dir: ContourDir) -> (u64, Point) {
    use kurbo::PathEl;
    let at = parts.iter().find_map(|(p, _)| p.elements().first()?.end_point()).unwrap_or(Point::ZERO);
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |v: u64| h = (h ^ v).wrapping_mul(0x0100_0000_01b3).rotate_left(29);
    for (p, even_odd) in parts {
        add(p.elements().len() as u64 * 2 + *even_odd as u64);
        for e in p.elements() {
            let (kind, pts) = match *e {
                PathEl::MoveTo(a) => (1, [a, a, a]),
                PathEl::LineTo(a) => (2, [a, a, a]),
                PathEl::QuadTo(a, b) => (3, [a, b, b]),
                PathEl::CurveTo(a, b, c) => (4, [a, b, c]),
                PathEl::ClosePath => (5, [at; 3]),
            };
            add(kind);
            for v in pts.map(|p| p - at) {
                add((v.x * 1e6).round() as i64 as u64);
                add((v.y * 1e6).round() as i64 as u64);
            }
        }
    }
    match corner {
        Corner::Miter(l) => add(l.to_bits()),
        Corner::Round => add(1),
        Corner::Bevel => add(2),
    }
    add(dir as u64);
    distances.iter().for_each(|d| add(d.to_bits()));
    (h, at)
}

/// Looks a contour up by its key and moves it to where the object is, or works out what is
/// missing with `make`.
fn recall<T: Clone>((key, at): (u64, Point), slot: fn(&mut Known) -> &mut Option<(Point, T)>, moved: fn(&T, Vec2) -> T, make: impl FnOnce() -> T) -> T {
    if let Some((was, v)) = KNOWN.lock().iter_mut().rev().find(|k| k.key == key).and_then(|k| slot(k).clone()) {
        return if was == at { v } else { moved(&v, at - was) };
    }
    let v = make();
    let mut known = KNOWN.lock();
    let mut k = match known.iter().position(|k| k.key == key) {
        Some(i) => known.remove(i),
        None => Known { key, paths: None, reach: None },
    };
    *slot(&mut k) = Some((at, v.clone()));
    known.push(k);
    let nodes = |k: &Known| k.paths.as_ref().map_or(0, |p| p.1.iter().map(|p| p.elements().len()).sum::<usize>());
    let mut total: usize = known.iter().map(nodes).sum();
    while known.len() > 1 && (known.len() > 64 || total > 1_000_000) {
        total -= nodes(&known.remove(0));
    }
    v
}

/// The steps' outlines in document space, the nearest first; they stop where nothing is left.
fn paths(o: &Object, c: &ContourEffect) -> Arc<Vec<BezPath>> {
    let mut parts = vec![];
    base(o, &mut parts);
    let (corner, mut far) = (corner(o, c), distances(c));
    recall(
        key(&parts, corner, &far, c.dir),
        |k| &mut k.paths,
        |p, by| Arc::new(p.iter().map(|p| Affine::translate(by) * p.clone()).collect()),
        || {
            let out = c.dir == ContourDir::Outside;
            if !out {
                // inwards nothing is left after half the size
                let bb = parts.iter().map(|p| p.0.bounding_box()).reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO);
                far.retain(|d| *d < bb.width().min(bb.height()) / 2.0);
            }
            let shape = Silhouette::new(&parts, far.last().copied().unwrap_or(0.0));
            let mut v = side_by_side(&far, shape.points() > 1000, |d| shape.offset(if out { *d } else { -*d }, corner));
            let left = v.iter().position(|p| p.elements().is_empty() || p.area().abs() < 1e-3).unwrap_or(v.len());
            v.truncate(left);
            Arc::new(v)
        },
    )
}

/// `make` for every one of `d`, in several threads when it is `worth` it.
pub fn side_by_side<A: Sync, T: Send>(d: &[A], worth: bool, make: impl Fn(&A) -> T + Sync) -> Vec<T> {
    let n = if worth { std::thread::available_parallelism().map_or(1, |n| n.get()).min(d.len()) } else { 1 };
    if n < 2 {
        return d.iter().map(make).collect();
    }
    // the far distances of a contour take longest: dealt out in turn
    let mut v: Vec<(usize, T)> = std::thread::scope(|s| {
        // (as much stack as the program itself has: drawings have groups in groups)
        let threads: Vec<_> = (0..n).map(|k| std::thread::Builder::new().stack_size(8 << 20).spawn_scoped(s, {
            let make = &make;
            move || (k..d.len()).step_by(n).map(|i| (i, make(&d[i]))).collect::<Vec<_>>()
        }).expect("a thread")).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

/// The steps of a contour in drawing order (the farthest from the object first): each one's
/// path in document space, fill and outline color. To center adds steps of `offset` until the
/// object is filled; Inside and Outside spread `steps` steps with the object acceleration.
pub fn contour_rings(o: &Object, c: &ContourEffect) -> Vec<(BezPath, Fill, Option<Color>)> {
    let paths = paths(o, c);
    let count = if c.dir == ContourDir::ToCenter { paths.len().max(1) } else { c.steps.clamp(1, MOST) as usize };
    let fill = start_fill(o);
    let start = fill.and_then(|f| f.main_color()).unwrap_or(Color::WHITE);
    let start_ol = start_outline(o).and_then(|l| l.color).unwrap_or(Color::BLACK);
    let mut v: Vec<_> = paths
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let lin = (i + 1) as f64 / count as f64;
            let t = accel(lin, if c.link_accel { c.accel } else { c.color_accel });
            // fountain fills blend their first color to the fill color and their last one
            // to the last fill color
            let fill = match (fill, c.last_fill) {
                (Some(Fill::Gradient(g)), Some(lf)) if g.stops.len() >= 2 => {
                    let mut g = g.clone();
                    let m = g.stops.len();
                    g.stops[0].color = blend_color(g.stops[0].color, c.end_fill, t, c.color_dir);
                    g.stops[m - 1].color = blend_color(g.stops[m - 1].color, lf, t, c.color_dir);
                    Fill::Gradient(g)
                }
                _ => Fill::Solid(blend_color(start, c.end_fill, t, c.color_dir)),
            };
            (p.clone(), fill, Some(blend_color(start_ol, c.end_outline, t, c.color_dir)))
        })
        .collect();
    if c.dir == ContourDir::Outside {
        v.reverse();
    }
    v
}

/// The object whose contour this one is seen with: a PowerClip's is its frame's (#188), unless an
/// older version gave it one of its own.
fn holder(o: &Object) -> &Object {
    match &o.kind {
        ObjKind::PowerClip { frame, .. } if o.effects.contour.is_none() => holder(frame),
        _ => o,
    }
}

/// How many frames down in `o` that object is.
pub(crate) fn holder_depth(o: &Object) -> usize {
    match &o.kind {
        ObjKind::PowerClip { frame, .. } if o.effects.contour.is_none() => 1 + holder_depth(frame),
        _ => 0,
    }
}

/// The frame that many frames down in a PowerClip; the object itself for 0.
pub(crate) fn frame_mut(mut o: &mut Object, down: usize) -> &mut Object {
    for _ in 0..down {
        let ObjKind::PowerClip { frame, .. } = &mut o.kind else { unreachable!("only PowerClips have frames") };
        o = frame;
    }
    o
}

/// The contour of an object that is drawn: none on a lens, nor without a fill and an outline to
/// draw it with. An inside one is drawn on shapes, curves, text and groups.
pub fn drawn(o: &Object) -> Option<&ContourEffect> {
    let c = o.effects.contour.as_ref()?;
    if o.effects.lens.is_some() || matches!(o.kind, ObjKind::Symbol(_)) || (start_fill(o).is_none() && start_outline(o).is_none()) {
        return None;
    }
    let inside_ok = !matches!(o.kind, ObjKind::PowerClip { .. } | ObjKind::Blend(_) | ObjKind::Image(_) | ObjKind::Table(_) | ObjKind::Dimension(_) | ObjKind::Connector(_));
    (c.dir == ContourDir::Outside || inside_ok).then_some(c)
}

/// Has the object a contour with steps to see, which Break Apart separates? One inside a
/// PowerClip's frame lies under the contents and stays there.
pub fn separable(o: &Object) -> bool {
    let h = holder(o);
    drawn(h).filter(|c| c.dir == ContourDir::Outside || std::ptr::eq(h, o)).is_some_and(|c| !paths(h, c).is_empty())
}

/// The box of an object's outside contour as it is drawn.
pub fn reach(o: &Object) -> Option<Rect> {
    let c = drawn(o).filter(|c| c.dir == ContourDir::Outside)?;
    let mut parts = vec![];
    base(o, &mut parts);
    if parts.is_empty() {
        return None;
    }
    let (corner, far) = (corner(o, c), distances(c));
    let most = far.iter().copied().fold(0.0, f64::max);
    let r = recall(
        key(&parts, corner, &far, c.dir),
        |k| &mut k.reach,
        |r, by| *r + by,
        || Silhouette::new(&parts, most).reach(most, corner).unwrap_or(Rect::ZERO),
    );
    (r.width() > 0.0 || r.height() > 0.0).then_some(r)
}

/// The box the selection frame, the handles and the size of an object go by: its own bounds and
/// its outside contour, and those of the objects in it.
pub fn frame(o: &Object, sym: &dyn Fn(u64) -> Option<Rect>) -> Rect {
    let b = match &o.kind {
        ObjKind::Group(c) => union_bounds(c.iter().map(|x| frame(x, sym))),
        ObjKind::PowerClip { frame: f, .. } => frame(f, sym),
        ObjKind::Blend(b) => o.bounds_with(sym).union(frame(&b.start, sym)).union(frame(&b.end, sym)),
        _ => o.bounds_with(sym),
    };
    reach(o).map_or(b, |r| b.union(r))
}

/// Is a point on the outside contour of an object: on a step's fill, or on the lines of steps
/// that have none?
pub fn hit(o: &Object, p: Point, tol: f64) -> bool {
    let o = holder(o);
    let (Some(r), Some(c)) = (reach(o), &o.effects.contour) else { return false };
    let line = start_outline(o).map(|l| l.width / 2.0);
    let near = tol + line.unwrap_or(0.0);
    if !r.inflate(near, near).contains(p) {
        return false;
    }
    let steps = paths(o, c);
    if start_fill(o).is_some() && steps.last().is_some_and(|far| geom::contains(far, p, false)) {
        return true;
    }
    line.is_some() && steps.iter().any(|s| geom::distance_to_outline(s, p) <= near)
}

/// How much `a` scales the distance of a contour: as it scales the object, and not at all when
/// one side grows and the other one doesn't. None when it flattens the object.
pub fn growth(a: Affine) -> Option<f64> {
    let (_, _, _, sx, sy) = geom::decompose(a);
    let (sx, sy) = (sx.abs(), sy.abs());
    ((sx * sy).is_finite() && sx > 1e-9 && sy > 1e-9).then(|| 1f64.clamp(sx.min(sy), sx.max(sy)))
}

/// What transforming an object by `a` does to its contour: the distance scales with the object.
/// Returns the transformation the object itself gets, so that the box round both becomes exactly
/// what `a` makes of it: stretched one way, the distance stays as it is and the object takes all
/// of the stretch.
pub fn transform(o: &mut Object, a: Affine) -> Affine {
    let Some(c) = &o.effects.contour else { return a };
    let outside = c.dir == ContourDir::Outside;
    let Some(mut k) = growth(a) else { return a };
    let (_, _, _, sx, sy) = geom::decompose(a);
    let (sx, sy) = (sx.abs(), sy.abs());
    if (sx - 1.0).abs() < 1e-9 && (sy - 1.0).abs() < 1e-9 {
        return a;
    }
    let m = a.as_coeffs();
    let stretched = outside && (sx - sy).abs() > 1e-9 * sx.max(sy) && m[1].abs() < 1e-9 && m[2].abs() < 1e-9;
    let none = |_| None;
    let (old, own) = (frame(o, &none), o.bounds());
    if !stretched || own.width() < 1e-6 || own.height() < 1e-6 {
        o.effects.contour.as_mut().unwrap().offset *= k;
        return a;
    }
    let want = a.transform_rect_bbox(old);
    // a wide contour gives way before the object shrinks to nothing between its sides
    for (all, part, s) in [(old.width(), own.width(), sx), (old.height(), own.height(), sy)] {
        if all - part > 1e-9 {
            k = k.min((all * s - part * s * 0.25) / (all - part));
        }
    }
    o.effects.contour.as_mut().unwrap().offset *= k;
    let c = o.effects.contour.clone();
    let (mut fit, mut best, mut since) = (a, (f64::INFINITY, a), 0);
    // the corners' points reach farther or less far in the new shape: some rounds settle it
    // (one that passes the miter limit on the way jumps: then the nearest)
    while since < 4 {
        let mut t = o.clone();
        t.effects.contour = None;
        t.apply_transform(fit);
        t.effects.contour = c.clone();
        let (all, part) = (frame(&t, &none), t.bounds());
        let off = [all.x0 - want.x0, all.y0 - want.y0, all.x1 - want.x1, all.y1 - want.y1].iter().fold(0.0, |m, d| f64::max(m, d.abs()));
        since += 1;
        if off < best.0 * 0.9 {
            (best, since) = ((off, fit), 0);
        }
        let r = Rect::new(want.x0 + part.x0 - all.x0, want.y0 + part.y0 - all.y0, want.x1 + part.x1 - all.x1, want.y1 + part.y1 - all.y1);
        if off < 1e-4 || r.width() <= 0.0 || r.height() <= 0.0 {
            break;
        }
        // the object's box onto `r`, mirrored as `a` mirrors it
        let (fx, fy) = (r.width() / own.width() * m[0].signum(), r.height() / own.height() * m[3].signum());
        fit = Affine::translate(r.center().to_vec2()) * Affine::scale_non_uniform(fx, fy) * Affine::translate(-own.center().to_vec2());
    }
    best.1
}

/// The steps of an object's contour as a group of curves that look like them, the farthest at
/// the back. `plane` is what the groups around it do to it.
fn as_group(doc: &mut Document, o: &Object, c: &ContourEffect, plane: &Option<Box<Projective>>) -> Option<Object> {
    let rings = contour_rings(o, c);
    if rings.is_empty() {
        return None;
    }
    let filled = start_fill(o).is_some();
    let steps = rings
        .into_iter()
        .map(|(p, fill, color)| {
            let mut st = Style { fill: if filled { fill } else { Fill::None }, outline: Outline::none(), ..Default::default() };
            if let Some(line) = start_outline(o) {
                let join = match c.corner {
                    1 => LineJoin::Round,
                    2 => LineJoin::Bevel,
                    _ => LineJoin::Miter,
                };
                st.outline = Outline { color, width: line.width, join, miter_limit: line.miter_limit, scale_with_object: line.scale_with_object, ..Default::default() };
            }
            Object::drawn_curve(doc.new_id(), &p, st, plane.clone())
        })
        .collect();
    let mut g = Object::new(doc.new_id(), ObjKind::Group(steps), Affine::IDENTITY, Style::default());
    g.effects.plane = plane.clone();
    // it was drawn with the object's transparency and merge mode
    g.style.transparency = o.style.transparency.clone();
    g.style.merge = o.style.merge;
    g.printable = o.printable;
    Some(g)
}

/// Break Contour Apart: the contour of each object becomes a group of curves right behind it
/// (right in front of it, when it is inside the object), the object keeps everything else.
/// Returns the groups and the objects, in stacking order.
pub fn separate(doc: &mut Document, ids: &[ObjId]) -> Vec<ObjId> {
    let mut out = vec![];
    for id in ids {
        let Some(o) = doc.find(*id) else { continue };
        let (plane, printable) = (o.effects.plane.clone(), o.printable);
        let mut o = if separable(o) { o.shown().into_owned() } else { out.push(*id); continue };
        o.printable = printable;
        let made = drawn(&o).and_then(|c| Some((as_group(doc, &o, c, &plane)?, c.dir == ContourDir::Outside)));
        let (Some((g, behind)), Some((list, i))) = (made, doc.siblings_mut(*id)) else {
            out.push(*id);
            continue;
        };
        list[i].edit_shown(|o| o.effects.contour = None);
        out.extend(if behind { [g.id, *id] } else { [*id, g.id] });
        list.insert(if behind { i } else { i + 1 }, g);
    }
    out
}
