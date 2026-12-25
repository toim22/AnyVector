//! What dimensions are attached to (#179): a measured point that was snapped to an object stays on
//! that spot of it, so the dimension follows the object when it is moved, scaled, rotated or
//! edited, and its value with it. `Document::update_dimensions` sees to it after every change.

use crate::color::Color;
use crate::document::{Document, Page};
use crate::object::{callout_outline, dimension_artistic, dimension_dir, dimension_label, dimension_text, union_bounds, DimensionKind, DimensionObj, ObjId, ObjKind, Object, DIM_NOTHING};
use crate::path::NodePath;
use crate::perspective::Projective;
use crate::style::{Fill, Outline};
use kurbo::{Affine, Point, Rect, Shape, Vec2};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

/// Points of the page closer than this (in points) are the same spot.
const SAME: f64 = 1e-4;

/// A spot of an object.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Spot {
    /// A node of the object as a curve: its subpath, its place there, and how many nodes the
    /// curve had (with another number the place says nothing).
    Node { sub: usize, node: usize, of: usize },
    /// A place in the object's own frame, (0, 0) to (1, 1): turned and skewed with the object.
    Frame(Point),
    /// A place in the upright box around the object, (0, 0) to (1, 1).
    Box(Point),
}

/// What a measured point of a dimension is attached to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DimLink {
    pub obj: ObjId,
    pub at: Spot,
    /// Where the spot was when the dimension was last brought up to date.
    pub p: Point,
    /// The dimension was copied and this is still the original's object: the next update attaches
    /// it to the copy of that object, if there is one.
    #[serde(skip)]
    pub copied: bool,
}

/// What was done to objects since the dimensions were last brought up to date. Not part of the
/// drawing: it isn't saved, and drawings that differ only here are equal.
#[derive(Clone, Debug, Default)]
pub struct Trail {
    /// Copies in the order they were made: the original's id, the copy's.
    pub copies: Vec<(ObjId, ObjId)>,
    /// Objects transformed as a whole.
    pub moves: Vec<(ObjId, Affine)>,
    /// Curves whose nodes may have changed places in the list.
    pub reordered: Vec<ObjId>,
}

impl PartialEq for Trail {
    fn eq(&self, _: &Trail) -> bool {
        true
    }
}

impl DimensionKind {
    /// How many of the points, from the first, are measured or pointed at: the ones that can be
    /// attached to an object. The rest place the line and the value.
    pub fn measured(self) -> usize {
        match self {
            DimensionKind::Parallel | DimensionKind::HorizontalVertical | DimensionKind::Segment => 2,
            DimensionKind::Angular => 3,
            DimensionKind::Callout => 1,
        }
    }
}

/// The nodes of the object as a curve, and where they are on the page.
fn node_spots(o: &Object) -> Vec<(Spot, Point)> {
    let (np, to) = match &o.kind {
        // its own nodes, whatever a perspective makes of the lines between them
        ObjKind::Path(np) => (Cow::Borrowed(np), o.placement()),
        ObjKind::Dimension(_) | ObjKind::Connector(_) => return vec![],
        _ => match o.to_curve() {
            Some(np) => (Cow::Owned(np), Projective::IDENTITY),
            None => return vec![],
        },
    };
    let of = np.node_count();
    np.all_refs().into_iter().filter_map(|(sub, node)| Some((Spot::Node { sub, node, of }, to.apply(np.node((sub, node))?.p)))).collect()
}

impl Document {
    /// The box of an object in its own space, for the kinds that have one that turns with them.
    fn frame_of(&self, o: &Object) -> Option<Rect> {
        // (a perspective takes the corners along)
        if o.effects.envelope.is_some() || o.effects.distort.is_some() {
            return None;
        }
        Some(match &o.kind {
            ObjKind::Rect(r) => Rect::new(0.0, 0.0, r.w, r.h),
            ObjKind::Ellipse(e) => Rect::new(0.0, 0.0, e.w, e.h),
            ObjKind::Polygon(p) => Rect::new(0.0, 0.0, p.w, p.h),
            ObjKind::Spiral(s) => Rect::new(0.0, 0.0, s.w, s.h),
            ObjKind::Image(i) => Rect::new(0.0, 0.0, i.w, i.h),
            ObjKind::Table(t) => Rect::new(0.0, 0.0, t.width(), t.height()),
            ObjKind::Text(t) => crate::text::layout(t).bounds,
            ObjKind::Symbol(id) => self.symbol_bounds(*id)?,
            _ => return None,
        })
    }

    /// Where a spot of `o` is on the page; `None` when `o` no longer has it.
    fn spot_point(&self, o: &Object, at: Spot) -> Option<Point> {
        let within = |r: Rect, uv: Point| Point::new(r.x0 + uv.x * r.width(), r.y0 + uv.y * r.height());
        match at {
            Spot::Node { sub, node, of } => match &o.kind {
                ObjKind::Path(np) if np.node_count() == of => Some(o.drawn_point(np.node((sub, node))?.p)),
                ObjKind::Path(_) => None,
                _ => node_spots(o).into_iter().find(|s| s.0 == at).map(|s| s.1),
            },
            Spot::Frame(uv) => Some(o.drawn_point(within(self.frame_of(o)?, uv))),
            Spot::Box(uv) => Some(within(self.body_box(o), uv)),
        }
    }

    /// The corners, the edge middles and the center of the frame of `o`, and where they are.
    fn frame_spots(&self, o: &Object) -> Vec<(Spot, Point)> {
        let Some(r) = self.frame_of(o) else { return vec![] };
        let uv = |i: u8| Point::new(f64::from(i % 3) / 2.0, f64::from(i / 3) / 2.0);
        (0..9).map(uv).map(|uv| (Spot::Frame(uv), o.drawn_point(Point::new(r.x0 + uv.x * r.width(), r.y0 + uv.y * r.height())))).collect()
    }

    /// The spot of `o` at `p`: a corner, an edge middle or the center of its frame, else a node.
    fn spot_at(&self, o: &Object, p: Point) -> Option<Spot> {
        let there = |s: &(Spot, Point)| (s.1 - p).hypot() < SAME;
        self.frame_spots(o).into_iter().find(there).or_else(|| node_spots(o).into_iter().find(there)).map(|s| s.0)
    }

    /// The spot nearest to `p`, within `reach`, that a dimension can be attached to on the objects
    /// of a page themselves, turned ones and those in groups too: the corners, middles and center
    /// of a rectangle, a picture, a text or a table, the nodes and the center of other shapes.
    pub fn spot_near(&self, page: usize, p: Point, reach: f64) -> Option<(Spot, Point)> {
        fn look(doc: &Document, o: &Object, p: Point, reach: f64, best: &mut Option<(f64, Spot, Point)>) {
            if !o.visible || !doc.bounds_of(o).inflate(reach, reach).contains(p) {
                return;
            }
            match &o.kind {
                ObjKind::Dimension(_) | ObjKind::Connector(_) => return,
                ObjKind::PowerClip { frame, .. } => return look(doc, frame, p, reach, best),
                _ if o.is_container() => return o.children().into_iter().for_each(|c| look(doc, c, p, reach, best)),
                _ => {}
            }
            let mut spots = doc.frame_spots(o);
            if matches!(o.kind, ObjKind::Path(_) | ObjKind::Ellipse(_) | ObjKind::Polygon(_) | ObjKind::Spiral(_)) {
                // nothing is drawn at the corners of their frame
                spots.retain(|s| s.0 == Spot::Frame(Point::new(0.5, 0.5)));
                spots.extend(node_spots(o));
            }
            for (at, q) in spots {
                let far = (q - p).hypot();
                if far <= reach && best.is_none_or(|b| far < b.0) {
                    *best = Some((far, at, q));
                }
            }
        }
        let mut best = None;
        self.pages.get(page)?.layers.iter().filter(|l| l.visible).flat_map(|l| &l.objects).for_each(|o| look(self, o, p, reach, &mut best));
        best.map(|(_, at, q)| (at, q))
    }

    /// The box around `o` without the dimensions and connectors in it: they follow the rest.
    pub fn body_box(&self, o: &Object) -> Rect {
        match &o.kind {
            ObjKind::Group(c) => {
                let follows = |x: &Object| matches!(x.kind, ObjKind::Dimension(_) | ObjKind::Connector(_));
                if c.iter().all(follows) {
                    // there is nothing else to measure
                    return self.bounds_of(o);
                }
                let b = union_bounds(c.iter().filter(|x| !follows(x)).map(|x| self.body_box(x)));
                crate::contour::reach(o).map_or(b, |r| b.union(r))
            }
            _ => self.bounds_of(o),
        }
    }

    /// `p` as a place in the box around `o`.
    fn box_spot(&self, o: &Object, p: Point) -> Spot {
        let b = self.body_box(o);
        let part = |v: f64, from: f64, len: f64| if len > 1e-9 { (v - from) / len } else { 0.0 };
        Spot::Box(Point::new(part(p.x, b.x0, b.width()), part(p.y, b.y0, b.height())))
    }

    /// Attach a measured point at `p` to the object `id`, whatever else is there: to a spot of its
    /// own, else to that place in the box around it.
    pub fn dimension_link(&self, id: ObjId, p: Point) -> Option<DimLink> {
        let o = self.find(id)?;
        let at = self.spot_at(o, p).unwrap_or_else(|| self.box_spot(o, p));
        Some(DimLink { obj: id, at, p, copied: false })
    }

    /// Attach the measured points of a new dimension to the objects of the page that have a
    /// corner, an edge middle, a center or a node there. Of several the one most of the points are
    /// on is taken (the object measured, not its neighbor sharing the corner), then the part of a
    /// group rather than the group, then the topmost.
    pub fn attach_dimension(&self, page: usize, d: &mut DimensionObj) {
        /// The parts of `o` with a spot at `p`, the topmost first.
        fn parts(doc: &Document, o: &Object, p: Point, out: &mut Vec<(ObjId, Spot, bool)>) {
            match &o.kind {
                ObjKind::Dimension(_) | ObjKind::Connector(_) => {}
                // what a PowerClip holds may be hidden: its frame counts
                ObjKind::PowerClip { frame, .. } => parts(doc, frame, p, out),
                _ if o.is_container() => o.children().into_iter().rev().for_each(|c| parts(doc, c, p, out)),
                _ => out.extend(doc.spot_at(o, p).map(|at| (o.id, at, true))),
            }
        }
        let Some(pg) = self.pages.get(page) else { return };
        let n = d.kind.measured().min(d.points.len());
        let mut found: Vec<Vec<(ObjId, Spot, bool)>> = vec![vec![]; n];
        for o in pg.layers.iter().rev().filter(|l| l.visible).flat_map(|l| l.objects.iter().rev()) {
            if !o.visible || matches!(o.kind, ObjKind::Dimension(_) | ObjKind::Connector(_)) {
                continue;
            }
            let b = self.bounds_of(o);
            for (i, list) in found.iter_mut().enumerate() {
                let p = d.points[i];
                if !b.inflate(SAME, SAME).contains(p) {
                    continue;
                }
                parts(self, o, p, list);
                // a corner, an edge middle or the center of the box around it
                let c = b.center();
                let near = |v: f64, at: [f64; 3]| at.iter().any(|a| (v - a).abs() < SAME);
                if near(p.x, [b.x0, c.x, b.x1]) && near(p.y, [b.y0, c.y, b.y1]) {
                    list.push((o.id, self.box_spot(o, p), false));
                }
            }
        }
        let on = |id: ObjId| found.iter().filter(|l| l.iter().any(|f| f.0 == id)).count();
        let links: Vec<Option<DimLink>> = found
            .iter()
            .zip(&d.points)
            .map(|(l, p)| {
                // the first of the best: the topmost
                let best = l.iter().map(|f| (on(f.0), f.2)).max()?;
                let (obj, at, _) = *l.iter().find(|f| (on(f.0), f.2) == best)?;
                Some(DimLink { obj, at, p: *p, copied: false })
            })
            .collect();
        d.links = if links.iter().any(|l| l.is_some()) { links } else { vec![] };
    }

    /// The order of the nodes of a curve was changed: its dimensions find theirs by where it is.
    pub fn nodes_reordered(&mut self, id: ObjId) {
        self.trail.reordered.push(id);
    }

    /// A dimension of a file that was just read is attached only where it is: another program, or
    /// a part of a drawing saved alone, may have left it with an object that isn't the one.
    pub fn check_dimensions(&mut self) {
        self.trail = Trail::default();
        let mut fixed = HashMap::new();
        for page in &self.pages {
            let (dims, objs) = self.linked_dimensions(page);
            for (id, mut d) in dims {
                let before = d.links.clone();
                for (link, p) in d.links.iter_mut().zip(&d.points) {
                    let Some(l) = link else { continue };
                    let at = objs.get(&l.obj).and_then(|(o, _)| {
                        let there = self.spot_point(o, l.at).is_some_and(|q| (q - *p).hypot() < SAME * 10.0);
                        if there { Some(l.at) } else { self.spot_at(o, *p) }
                    });
                    *link = at.map(|at| DimLink { at, p: *p, ..*l });
                }
                if d.links.iter().all(|l| l.is_none()) {
                    d.links.clear();
                }
                if d.links != before {
                    fixed.insert(id, d);
                }
            }
        }
        self.put_dimensions(fixed);
    }

    /// Objects of another drawing were given fresh ids (`reassign_ids`): attach their dimensions to
    /// them again right away. The ids of the two drawings have nothing to do with each other, so
    /// later on nobody could tell what is a copy of what.
    pub fn relink_dimensions<'a>(&mut self, objs: impl Iterator<Item = &'a mut Object>) {
        let mut objs: Vec<&mut Object> = objs.collect();
        let mut new = HashSet::new();
        for o in &objs {
            o.walk(&mut |x| {
                new.insert(x.id);
            });
        }
        let (these, others): (Vec<_>, Vec<_>) = std::mem::take(&mut self.trail.copies).into_iter().partition(|c| new.contains(&c.1));
        self.trail.copies = others;
        let ids: HashMap<ObjId, ObjId> = these.into_iter().collect();
        for o in &mut objs {
            o.walk_mut(&mut |x| {
                let ObjKind::Dimension(d) = &mut x.kind else { return };
                for l in &mut d.links {
                    if let Some(c) = l.filter(|l| l.copied) {
                        *l = ids.get(&c.obj).map(|id| DimLink { obj: *id, copied: false, ..c });
                    }
                }
            });
        }
    }

    /// Bring the dimensions up to date after a change: the measured points go where the spots they
    /// are attached to are now, the copies of dimensions are attached to the copies of the objects,
    /// a dimension whose object is gone (or on another page) stays where it is, unattached, and all
    /// lengths read at the drawing's scale (#180).
    pub fn update_dimensions(&mut self) {
        let copies = Copies::new(&self.trail.copies);
        let mut changed = HashMap::new();
        for page in &self.pages {
            let (dims, objs) = self.linked_dimensions(page);
            for (id, mut d) in dims {
                let before = d.clone();
                let n = d.kind.measured().min(d.points.len());
                d.links.truncate(n);
                let mut to: Vec<Point> = d.points[..n].to_vec();
                // did an object it measures change, and how were they all transformed?
                let mut moved = false;
                let mut maps: Vec<Option<Affine>> = vec![];
                for (i, link) in d.links.iter_mut().enumerate() {
                    let Some(l) = link else { continue };
                    let new = l.copied;
                    if new && !self.attach_copy(id, l, to[i], &copies, &objs) {
                        *link = None;
                        continue;
                    }
                    let Some((o, a)) = objs.get(&l.obj) else {
                        *link = None;
                        continue;
                    };
                    // (a copy was found where it is now)
                    let a = a.filter(|_| !new);
                    let was = l.p;
                    to[i] = self.settle(o, l, a, self.trail.reordered.contains(&l.obj));
                    moved |= (to[i] - was).hypot() > SAME;
                    l.p = to[i];
                    maps.push(a);
                }
                if d.links.iter().all(|l| l.is_none()) {
                    d.links.clear();
                }
                let apart = to.iter().zip(&d.points).any(|(q, p)| (*q - *p).hypot() > SAME);
                if moved && apart {
                    let a = maps.first().copied().flatten().filter(|a| maps.iter().all(|m| *m == Some(*a)));
                    follow(&mut d, &to, a.unwrap_or(Affine::IDENTITY));
                } else {
                    // moved together with its object, or the dimension alone: its line goes where it
                    // was put
                    d.points[..n].copy_from_slice(&to);
                }
                if d != before {
                    changed.insert(id, d);
                }
            }
        }
        self.trail = Trail::default();
        self.put_dimensions(changed);
    }

    /// Does a dimension read its lengths another way than the drawing does now?
    fn dimensions_misread(&self) -> bool {
        let m = self.settings.measure();
        let mut any = false;
        let mut look = |o: &Object| o.walk(&mut |x| any |= matches!(&x.kind, ObjKind::Dimension(d) if d.measure != m));
        self.pages.iter().flat_map(|p| p.all_objects()).for_each(&mut look);
        self.symbols.iter().flat_map(|s| s.objects.iter()).for_each(&mut look);
        self.pattern_tiles.values().flat_map(|t| t.objects.iter()).for_each(&mut look);
        any
    }

    /// The dimensions of a page that are attached to something, and its objects they are attached to
    /// or could be (the copies of those), with how each was transformed since the last update.
    #[allow(clippy::type_complexity)]
    fn linked_dimensions<'a>(&self, page: &'a Page) -> (Vec<(ObjId, DimensionObj)>, HashMap<ObjId, (&'a Object, Option<Affine>)>) {
        let mut dims = vec![];
        for o in page.all_objects() {
            o.walk(&mut |x| {
                if let ObjKind::Dimension(d) = &x.kind {
                    if !d.links.is_empty() {
                        dims.push((x.id, d.clone()));
                    }
                }
            });
        }
        let mut objs = HashMap::new();
        if dims.is_empty() {
            return (dims, objs);
        }
        let links = || dims.iter().flat_map(|(_, d)| d.links.iter().flatten());
        let mut want: HashSet<ObjId> = links().filter(|l| !l.copied).map(|l| l.obj).collect();
        if links().any(|l| l.copied) {
            want.extend(self.trail.copies.iter().map(|c| c.1));
        }
        let mut moves: HashMap<ObjId, Affine> = HashMap::new();
        for (id, a) in &self.trail.moves {
            let m = moves.entry(*id).or_insert(Affine::IDENTITY);
            *m = *a * *m;
        }
        fn rec<'a>(o: &'a Object, a: Option<Affine>, want: &HashSet<ObjId>, moves: &HashMap<ObjId, Affine>, out: &mut HashMap<ObjId, (&'a Object, Option<Affine>)>) {
            let a = match (a, moves.get(&o.id)) {
                (Some(a), Some(m)) => Some(a * *m),
                (a, m) => a.or(m.copied()),
            };
            if want.contains(&o.id) {
                out.insert(o.id, (o, a));
            }
            for c in o.children() {
                rec(c, a, want, moves, out);
            }
        }
        for o in page.all_objects() {
            rec(o, None, &want, &moves, &mut objs);
        }
        (dims, objs)
    }

    /// Put changed dimensions back, and have all of them read their lengths as the drawing does.
    fn put_dimensions(&mut self, mut changed: HashMap<ObjId, DimensionObj>) {
        if changed.is_empty() && !self.dimensions_misread() {
            return;
        }
        let m = self.settings.measure();
        let mut set = |o: &mut Object| {
            o.walk_mut(&mut |x| {
                if let ObjKind::Dimension(d) = &mut x.kind {
                    if let Some(new) = changed.remove(&x.id) {
                        *d = new;
                    }
                    d.measure = m;
                }
            })
        };
        self.pages.iter_mut().flat_map(|p| p.layers.iter_mut()).flat_map(|l| l.objects.iter_mut()).for_each(&mut set);
        self.symbols.iter_mut().flat_map(|s| s.objects.iter_mut()).for_each(&mut set);
        self.pattern_tiles.values_mut().flat_map(|t| t.objects.iter_mut()).for_each(&mut set);
    }

    /// Where the spot of `link` is now, `o` being its object and `a` how `o` was transformed since.
    fn settle(&self, o: &Object, link: &mut DimLink, a: Option<Affine>, by_place: bool) -> Point {
        let at = a.map_or(link.p, |a| a * link.p);
        // the box around an object doesn't turn with it: a spot of the box does
        if matches!(link.at, Spot::Box(_)) && a.is_some_and(turns) {
            link.at = self.box_spot(o, at);
            return at;
        }
        if by_place && matches!(link.at, Spot::Node { .. }) {
            link.at = self.spot_at(o, at).unwrap_or(link.at);
        }
        if let Some(q) = self.spot_point(o, link.at) {
            return q;
        }
        // converted to curves, nodes added or taken away: what is there now
        link.at = self.spot_at(o, at).unwrap_or_else(|| self.box_spot(o, at));
        self.spot_point(o, link.at).unwrap_or(at)
    }

    /// Attach the link `l` of the copied dimension `id`, whose point is at `p`, to the copy of the
    /// original's object there. False when that object wasn't copied along.
    fn attach_copy(&self, id: ObjId, l: &mut DimLink, p: Point, copies: &Copies, objs: &HashMap<ObjId, (&Object, Option<Affine>)>) -> bool {
        let far: Vec<(usize, f64)> = copies
            .of(l.obj)
            .into_iter()
            .filter_map(|k| {
                let o = objs.get(&copies.pairs[k].1)?.0;
                Some((k, (self.spot_point(o, l.at)? - p).hypot()))
            })
            .collect();
        let near = far.iter().fold(f64::INFINITY, |m, f| m.min(f.1));
        let fit: Vec<usize> = far.iter().filter(|f| f.1 <= near + SAME).map(|f| f.0).collect();
        let Some(k) = copies.same_batch(id, l.obj, &fit) else { return false };
        let obj = copies.pairs[k].1;
        // the box around a turned copy isn't the turned box
        if near > SAME * 10.0 {
            if !matches!(l.at, Spot::Box(_)) {
                return false;
            }
            l.at = self.box_spot(objs[&obj].0, p);
        }
        *l = DimLink { obj, p, copied: false, ..*l };
        true
    }
}

/// The links of a dimension copied together with its object, in one group: `pairs` are the ids
/// of the group's objects before and after.
pub(crate) fn relink_copy(o: &mut Object, pairs: &[(ObjId, ObjId)]) {
    let mut new: Option<HashMap<ObjId, ObjId>> = None;
    o.walk_mut(&mut |x| {
        let ObjKind::Dimension(d) = &mut x.kind else { return };
        for l in d.links.iter_mut().flatten() {
            let new = new.get_or_insert_with(|| pairs.iter().copied().collect());
            match new.get(&l.obj) {
                Some(id) if !l.copied => l.obj = *id,
                _ => l.copied = true,
            }
        }
    });
}

/// The copies made since the last update, to look up both ways.
struct Copies<'a> {
    pairs: &'a [(ObjId, ObjId)],
    /// The places in `pairs` of the copies of an object.
    of: HashMap<ObjId, Vec<usize>>,
    /// The place of a copy.
    at: HashMap<ObjId, usize>,
}

impl<'a> Copies<'a> {
    fn new(pairs: &'a [(ObjId, ObjId)]) -> Copies<'a> {
        let mut of: HashMap<ObjId, Vec<usize>> = HashMap::new();
        for (k, (old, _)) in pairs.iter().enumerate() {
            of.entry(*old).or_default().push(k);
        }
        Copies { pairs, of, at: pairs.iter().enumerate().map(|(k, c)| (c.1, k)).collect() }
    }

    /// The copies of `id` and the copies of those, in the order they were made.
    fn of(&self, id: ObjId) -> Vec<usize> {
        let mut out = vec![];
        let mut seen = HashSet::from([id]);
        let mut next = vec![id];
        while let Some(id) = next.pop() {
            for k in self.of.get(&id).into_iter().flatten() {
                let c = self.pairs[*k].1;
                if seen.insert(c) {
                    out.push(*k);
                    next.push(c);
                }
            }
        }
        out.sort_unstable();
        out
    }

    /// Of the copies `fit` of `obj`, the one made in the same go as the dimension `id`: several
    /// objects copied several times come one after the other, always in the same order.
    fn same_batch(&self, id: ObjId, obj: ObjId, fit: &[usize]) -> Option<usize> {
        let at = *self.at.get(&id)?;
        let mut root = id;
        for _ in 0..self.pairs.len() {
            match self.at.get(&root) {
                Some(k) => root = self.pairs[*k].0,
                None => break,
            }
        }
        let first = |id: ObjId| self.of.get(&id).and_then(|v| v.first()).copied().unwrap_or(0);
        let before = first(obj) < first(root);
        let (earlier, later) = (fit.iter().rev().find(|k| **k < at), fit.iter().find(|k| **k > at));
        if before { earlier.or(later) } else { later.or(earlier) }.copied()
    }
}

/// Does `a` turn, skew or mirror?
fn turns(a: Affine) -> bool {
    let c = a.as_coeffs();
    c[1].abs() > 1e-12 || c[2].abs() > 1e-12 || c[0] <= 0.0 || c[3] <= 0.0
}

/// A distance `t` along a line whose length goes from `from` to `to`: the same part of the line,
/// and the same distance past its ends.
fn slide(t: f64, from: f64, to: f64) -> f64 {
    if t < 0.0 {
        t
    } else if t > from {
        to + t - from
    } else if from > 1e-9 {
        t / from * to
    } else {
        to / 2.0
    }
}

/// An angle within half a turn either way.
fn half_turn(a: f64) -> f64 {
    let a = a.rem_euclid(2.0 * PI);
    if a > PI {
        a - 2.0 * PI
    } else {
        a
    }
}

/// Move the measured points of `d` to `to`, and with them the points that place the line and the
/// value: the line keeps its distance from what it measures, on the same side of the object (`a`:
/// how that was transformed), and the value its place along the line. A callout goes along whole.
fn follow(d: &mut DimensionObj, to: &[Point], a: Affine) {
    let n = to.len();
    let from = d.points[..n].to_vec();
    let by = to[0] - from[0];
    let label = d.points.get(n).copied();
    let together = !turns(a) && to.iter().zip(&from).all(|(q, p)| (*q - *p - by).hypot() < 1e-9);
    if !to.iter().all(|p| p.is_finite()) {
        return;
    }
    d.points[n..].iter_mut().for_each(|p| *p += by);
    let Some(label) = label.filter(|_| !together && n == d.kind.measured()) else {
        d.points[..n].copy_from_slice(to);
        return;
    };
    let label = match d.kind {
        DimensionKind::Callout => label + by,
        DimensionKind::HorizontalVertical => {
            let (p, width) = follow_level(&from, to, label, dimension_width(d, &from, label), a);
            d.measures_width = Some(width);
            p
        }
        DimensionKind::Angular => {
            let angle = |v: Point, p: Point| (p - v).atan2();
            let (s0, s1) = (half_turn(angle(from[0], from[2]) - angle(from[0], from[1])), half_turn(angle(to[0], to[2]) - angle(to[0], to[1])));
            let turn = half_turn(angle(from[0], label) - angle(from[0], from[1])) * if s0 < 0.0 { -1.0 } else { 1.0 };
            let at = angle(to[0], to[1]) + slide(turn, s0.abs(), s1.abs()) * if s1 < 0.0 { -1.0 } else { 1.0 };
            to[0] + Vec2::from_angle(at) * (label - from[0]).hypot()
        }
        DimensionKind::Parallel | DimensionKind::Segment => {
            let v1 = to[1] - to[0];
            let (l0, l1) = ((from[1] - from[0]).hypot(), v1.hypot());
            let across = |t: Vec2| Vec2::new(-t.y, t.x);
            // with nothing left to measure the line keeps its direction
            let t0 = dimension_dir(from[0], from[1], label);
            let t1 = if l1 < DIM_NOTHING { t0 } else { v1 / l1 };
            // mirrored, what was on the left of the line is on its right; ends moved past each
            // other leave the line on the side it is on
            let swap = if turns(a) { a.determinant() < 0.0 } else { t0.dot(t1) < 0.0 };
            let off = (label - from[0]).dot(across(t0)) * if swap { -1.0 } else { 1.0 };
            to[0] + t1 * slide((label - from[0]).dot(t0), l0, l1) + across(t1) * off
        }
    };
    d.points[..n].copy_from_slice(to);
    d.points[n] = label;
}

/// Did the Horizontal or Vertical Dimension measure the width with its points where they were?
fn dimension_width(d: &DimensionObj, from: &[Point], label: Point) -> bool {
    dimension_label(&DimensionObj { points: vec![from[0], from[1], label], ..d.clone() }).2 == 0.0
}

/// [`follow`] for a dimension of the width or the height only: where its value goes, and what it
/// measures then, the other one after a quarter turn.
fn follow_level(from: &[Point], to: &[Point], label: Point, width: bool, a: Affine) -> (Point, bool) {
    let c = a.as_coeffs();
    let new_width = width != (c[1].abs() > c[0].abs());
    // the measured coordinate first
    let read = |width: bool, p: Point| if width { (p.x, p.y) } else { (p.y, p.x) };
    let ((a0, u0), (b0, v0), (l0, w0)) = (read(width, from[0]), read(width, from[1]), read(width, label));
    let ((a1, u1), (b1, v1)) = (read(new_width, to[0]), read(new_width, to[1]));
    let (lo0, hi0, lo1, hi1) = (u0.min(v0), u0.max(v0), u1.min(v1), u1.max(v1));
    // the side of the measured points the line is on, as the object was turned or mirrored
    let turned = |side: f64| {
        let v = if width { Vec2::new(c[2], c[3]) } else { Vec2::new(c[0], c[1]) } * side;
        if new_width { v.y } else { v.x }
    };
    let across = if (lo0..=hi0).contains(&w0) {
        lo1 + slide(w0 - lo0, hi0 - lo0, hi1 - lo1)
    } else {
        let (side, off) = if w0 < lo0 { (-1.0, lo0 - w0) } else { (1.0, w0 - hi0) };
        if turned(side) < 0.0 { lo1 - off } else { hi1 + off }
    };
    let (s0, s1) = ((b0 - a0).signum(), (b1 - a1).signum());
    let along = a1 + slide((l0 - a0) * s0, (b0 - a0).abs(), (b1 - a1).abs()) * s1;
    (if new_width { Point::new(along, across) } else { Point::new(across, along) }, new_width)
}

/// The pieces of a dimension as objects of their own: its lines (with the shape around the text
/// of a callout) as a curve, and its value as artistic text, or with `curves` as a curve too.
pub fn dimension_pieces(o: &Object, curves: bool, mut id: impl FnMut() -> ObjId) -> Vec<Object> {
    let ObjKind::Dimension(d) = &o.kind else { return vec![] };
    let color = o.style.outline.color.unwrap_or(Color::BLACK);
    let value = dimension_text(d);
    let letters = o.transform * value.path();
    let piece = |id: ObjId, kind: ObjKind, at: Affine| {
        let mut p = Object { id, kind, transform: at, name: String::new(), ..o.clone() };
        // the lines are taken as the envelope or distortion left them
        p.effects.envelope = None;
        p.effects.distort = None;
        p
    };
    let mut lines = o.world_path();
    if !letters.elements().is_empty() {
        lines.extend(callout_outline(d, letters.bounding_box()).into_iter().flat_map(|s| s.elements().to_vec()));
    }
    let mut out = vec![piece(id(), ObjKind::Path(NodePath::from_bez(&lines)), Affine::IDENTITY)];
    out[0].style.fill = Fill::None;
    out[0].style.outline.color = Some(color);
    if !letters.elements().is_empty() {
        let mut t = if curves {
            piece(id(), ObjKind::Path(NodePath::from_bez(&letters)), Affine::IDENTITY)
        } else {
            piece(id(), ObjKind::Text(dimension_artistic(d, &value.text)), o.transform * value.transform)
        };
        t.style.fill = Fill::Solid(color);
        t.style.outline = Outline::none();
        out.push(t);
    }
    out
}
