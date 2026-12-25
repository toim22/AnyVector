//! Object ▸ Shaping: Weld, Trim, Intersect, Simplify, Front Minus Back, Back Minus Front and
//! Boundary, for objects on a layer, in a group or in a PowerClip.
//!
//! Every object takes part with the area it is seen to cover, its holes left out: a group with that
//! of its members, a PowerClip with its frame, a blend with its steps, a symbol with its objects.
//! What is cut keeps its look: the members of a group are cut one by one, a PowerClip has its frame
//! reshaped, a bitmap keeps its pixels.

use crate::document::Document;
use crate::geom::{self, BoolOp, Contours};
use crate::object::{ObjId, ObjKind, Object};
use crate::path::NodePath;
use kurbo::{Affine, Rect};

/// Shaping (Weld / Trim / Intersect / Simplify / Front minus back / Back minus front / Boundary).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Shaping {
    Weld,
    Trim,
    Intersect,
    Simplify,
    FrontMinusBack,
    BackMinusFront,
    Boundary,
}

/// Why a shaping operation would leave the drawing as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Too few objects, or none of them overlaps the one it would cut (#118).
    NoOverlap,
    /// Front/Back Minus: the others cover the whole object, so all of them would go.
    NothingLeft,
    /// An object that would go, or get a new neighbor, is a part of a blend.
    InBlend,
}

/// Areas smaller than this (square points) count as none.
const NO_AREA: f64 = 1e-6;

/// `ids` in the order they are drawn, back to front, whatever list each is in: a layer, a group or
/// a PowerClip (master layers lie on top). Objects that are in no list (the parts of a blend) are
/// left out.
fn stacked(doc: &Document, ids: &[ObjId]) -> Vec<ObjId> {
    let mut v: Vec<_> = ids
        .iter()
        .filter_map(|id| {
            let (p, l, path) = doc.list_path(*id)?;
            Some((doc.pages[p].layers[l].master != 0, p, l, path, *id))
        })
        .collect();
    v.sort();
    v.into_iter().map(|x| x.4).collect()
}

/// Reads areas and cuts objects with them. It works on copies, so the document stays free to be
/// read; `next` is the next free object id.
struct Shaper<'a> {
    doc: &'a Document,
    next: ObjId,
    tol: f64,
}

impl<'a> Shaper<'a> {
    fn new(doc: &'a Document, ids: &[ObjId]) -> Shaper<'a> {
        let all = ids.iter().filter_map(|id| doc.find(*id)).map(|o| doc.bounds_of(o)).reduce(|a, b| a.union(b));
        Shaper { doc, next: doc.next_id_value(), tol: geom::tolerance_for(all.unwrap_or(Rect::ZERO)) }
    }

    fn new_id(&mut self) -> ObjId {
        self.next += 1;
        self.next - 1
    }

    /// The area an object covers. Lines cover none.
    fn area(&self, o: &Object) -> Contours {
        if !o.visible {
            return vec![];
        }
        match &o.kind {
            ObjKind::Group(c) => c.iter().flat_map(|c| self.area(c)).collect(),
            ObjKind::PowerClip { frame, .. } => self.area(frame),
            ObjKind::Blend(b) => {
                let ends = [self.area(&b.start), self.area(&b.end)];
                ends.into_iter().flatten().chain(crate::object::blend_steps(b, || 0).iter().flat_map(|s| self.area(s))).collect()
            }
            ObjKind::Symbol(_) => self.symbol_objects(o).iter().flat_map(|c| self.area(c)).collect(),
            // glyphs overlap where letters touch: they add up
            k => geom::filled_area(&o.world_path(), o.style.even_odd && !matches!(k, ObjKind::Text(_)), self.tol),
        }
    }

    fn area_of(&self, id: ObjId) -> Contours {
        self.doc.find(id).map(|o| self.area(o)).unwrap_or_default()
    }

    fn overlap(&self, a: &Contours, b: &Contours) -> bool {
        geom::area_size(&geom::overlay_areas(a, b, BoolOp::Intersect)) > NO_AREA
    }

    /// The objects of a symbol instance, where they are drawn.
    fn symbol_objects(&self, o: &Object) -> Vec<Object> {
        let ObjKind::Symbol(sid) = o.kind else { return vec![] };
        let mut v = self.doc.symbols.iter().find(|s| s.id == sid).map(|s| s.objects.clone()).unwrap_or_default();
        v.iter_mut().for_each(|c| c.apply_transform(o.transform));
        v
    }

    /// Take the area `by` out of `o` (`Difference`) or keep only what is inside it (`Intersect`).
    /// Whatever the cut doesn't touch stays the live shape it is. False when nothing is left.
    fn cut(&mut self, o: &mut Object, by: &Contours, op: BoolOp) -> bool {
        // an effect group is made real before its objects are cut, as in CorelDRAW
        if matches!(o.kind, ObjKind::Blend(_) | ObjKind::Symbol(_)) {
            let own = self.area(o);
            let hit = self.overlap(&own, by);
            if !hit {
                return op == BoolOp::Difference;
            }
            let mut parts = match &o.kind {
                ObjKind::Blend(b) => b.stacked(&crate::object::blend_steps(b, || 0)).into_iter().cloned().collect(),
                _ => self.symbol_objects(o),
            };
            self.renew(&mut parts);
            o.kind = ObjKind::Group(parts);
            o.transform = Affine::IDENTITY;
        }
        match &mut o.kind {
            ObjKind::Group(c) => {
                let mut left = vec![];
                for mut x in std::mem::take(c) {
                    if self.cut(&mut x, by, op) {
                        left.push(x);
                    }
                }
                *c = left;
                return !c.is_empty();
            }
            ObjKind::PowerClip { frame, .. } => return self.cut(frame, by, op),
            _ => {}
        }
        let own = self.area(o);
        let other = if op == BoolOp::Difference { BoolOp::Intersect } else { BoolOp::Difference };
        if geom::area_size(&geom::overlay_areas(&own, by, other)) <= NO_AREA {
            // not touched: all of it stays (a line, which covers nothing, is inside of nothing)
            return op == BoolOp::Difference || !own.is_empty();
        }
        let rest = geom::overlay_areas(&own, by, op);
        if geom::area_size(&rest) <= NO_AREA {
            return false;
        }
        // (as it is drawn: what a perspective or an envelope did to it is part of the shape)
        let shape = NodePath::from_bez(&geom::smooth_contours(&rest, self.tol));
        if matches!(o.kind, ObjKind::Image(_)) {
            // a bitmap keeps its pixels and its perspective, seen through a frame of the shape that
            // is left
            let mut bitmap = o.clone();
            bitmap.id = self.new_id();
            bitmap.effects = o.effects.perspective_only();
            let mut effects = std::mem::take(&mut o.effects);
            effects.perspective = None;
            let style = crate::style::Style { outline: crate::style::Outline::none(), ..Default::default() };
            let frame = Object::drawn_curve(self.new_id(), &shape.to_bez(), style, effects.plane.clone());
            let mut clip = Object::new(o.id, ObjKind::PowerClip { frame: Box::new(frame), contents: vec![bitmap] }, Affine::IDENTITY, Default::default());
            clip.name = o.name.clone();
            clip.effects = effects;
            *o = clip;
            return true;
        }
        o.become_curve(shape);
        true
    }

    /// A copy of the object `id` with its own ids.
    fn copy(&mut self, id: ObjId) -> Option<Object> {
        let mut o = [self.doc.find(id)?.clone()];
        self.renew(&mut o);
        let [o] = o;
        Some(o)
    }

    /// Gives copies ids of their own; the dimensions in them go with the objects copied along.
    fn renew(&mut self, list: &mut [Object]) {
        let mut pairs = vec![];
        for o in list.iter_mut() {
            o.walk_mut(&mut |x| {
                let id = self.new_id();
                pairs.push((std::mem::replace(&mut x.id, id), id));
            });
        }
        list.iter_mut().for_each(|o| crate::dimensions::relink_copy(o, &pairs));
    }
}

/// The object a Front Minus Back or a Back Minus Front keeps, and the others.
fn survivor(doc: &Document, ids: &[ObjId], op: Shaping) -> Option<(ObjId, Vec<ObjId>)> {
    let order = stacked(doc, ids);
    let kept = *if op == Shaping::FrontMinusBack { order.last()? } else { order.first()? };
    Some((kept, order.into_iter().filter(|i| *i != kept).collect()))
}

/// Whether a shaping operation can change the drawing, and if not, why: the caller says so
/// instead of deleting objects for nothing (#118) or adding an empty undo step. The arguments are
/// those of [`shaping`].
pub fn shaping_check(doc: &Document, ids: &[ObjId], op: Shaping, leave_source: bool, leave_target: bool) -> Result<(), Refusal> {
    let ids = doc.outermost(ids);
    if ids.is_empty() || (ids.len() < 2 && op != Shaping::Boundary) {
        return Err(Refusal::NoOverlap);
    }
    let (target, sources) = (ids[ids.len() - 1], &ids[..ids.len() - 1]);
    let listed = |id: &ObjId| doc.list_path(*id).is_some();
    // a part of a blend can be reshaped where it is, but not taken away or given a neighbor
    let free = match op {
        Shaping::Trim => (leave_source || sources.iter().all(listed)) && (!leave_target || listed(&target)),
        Shaping::Intersect => (leave_source || sources.iter().all(listed)) && listed(&target),
        _ => ids.iter().all(listed),
    };
    if !free {
        return Err(Refusal::InBlend);
    }
    let mut s = Shaper::new(doc, &ids);
    match op {
        Shaping::Weld | Shaping::Boundary => Ok(()),
        Shaping::Trim | Shaping::Intersect => {
            let t = s.area_of(target);
            sources.iter().any(|i| s.overlap(&t, &s.area_of(*i))).then_some(()).ok_or(Refusal::NoOverlap)
        }
        Shaping::Simplify => {
            let areas: Vec<Contours> = stacked(doc, &ids).into_iter().map(|i| s.area_of(i)).collect();
            (0..areas.len()).any(|i| areas[i + 1..].iter().any(|a| s.overlap(&areas[i], a))).then_some(()).ok_or(Refusal::NoOverlap)
        }
        Shaping::FrontMinusBack | Shaping::BackMinusFront => {
            let (kept, others) = survivor(doc, &ids, op).ok_or(Refusal::NoOverlap)?;
            let by: Contours = others.iter().flat_map(|i| s.area_of(*i)).collect();
            let mut o = doc.find(kept).cloned().ok_or(Refusal::NoOverlap)?;
            if !s.overlap(&s.area(&o), &by) {
                return Err(Refusal::NoOverlap);
            }
            s.cut(&mut o, &by, BoolOp::Difference).then_some(()).ok_or(Refusal::NothingLeft)
        }
    }
}

/// Whether a shaping operation would change anything (see [`shaping_check`]).
pub fn shaping_has_effect(doc: &Document, ids: &[ObjId], op: Shaping) -> bool {
    shaping_check(doc, ids, op, true, false).is_ok()
}

/// Shape `ids`, given in selection order: the last one is the "target" of Weld, Trim and Intersect.
/// Gives the ids of the results.
///
/// `leave_source` keeps the objects that shape the target (Weld, Trim, Intersect) and `leave_target`
/// the original of the object that is reshaped, next to the result. An object that doesn't overlap
/// the target takes no part in Trim and Intersect and is never deleted (#118).
///
/// Front Minus Back keeps only the frontmost object, less all the others, and Back Minus Front the
/// rearmost, whatever the two options say: in CorelDRAW they remove "all selected back objects" (or
/// front objects) along with the overlap (#177). The object kept stays in its place and keeps its
/// style, its name and its id.
pub fn shaping(doc: &mut Document, ids: &[ObjId], op: Shaping, leave_source: bool, leave_target: bool) -> Vec<ObjId> {
    if shaping_check(doc, ids, op, leave_source, leave_target).is_err() {
        return vec![];
    }
    let ids = doc.outermost(ids);
    let target = ids[ids.len() - 1];
    let order = stacked(doc, &ids);
    let mut s = Shaper::new(doc, &ids);
    // the objects as they are after it, those that go, and the new ones with the object each goes above
    let mut changed: Vec<Object> = vec![];
    let mut gone: Vec<ObjId> = vec![];
    let mut made: Vec<(ObjId, Object)> = vec![];
    match op {
        Shaping::Weld | Shaping::Boundary => {
            let all: Contours = ids.iter().flat_map(|i| s.area_of(*i)).collect();
            let joined = geom::overlay_areas(&all, &vec![], BoolOp::Union);
            let style = if op == Shaping::Weld { doc.find(target).map(|o| o.look().style.clone()).unwrap_or_default() } else { Default::default() };
            let above = order[order.len() - 1];
            // it goes into the same group, whose perspective has already placed the objects joined
            let plane = doc.find(above).and_then(|x| x.effects.plane.clone());
            made.push((above, Object::drawn_curve(s.new_id(), &geom::smooth_contours(&joined, s.tol), style, plane)));
            if op == Shaping::Weld {
                gone.extend(ids.iter().filter(|i| !if **i == target { leave_target } else { leave_source }));
            }
        }
        Shaping::Trim | Shaping::Intersect => {
            let t = s.area_of(target);
            let sources: Vec<(ObjId, Contours)> = ids[..ids.len() - 1].iter().map(|i| (*i, s.area_of(*i))).filter(|(_, a)| s.overlap(&t, a)).collect();
            if op == Shaping::Trim {
                let by: Contours = sources.iter().flat_map(|(_, a)| a.iter().cloned()).collect();
                let new = if leave_target { s.copy(target) } else { doc.find(target).cloned() };
                if let Some(mut o) = new {
                    let left = s.cut(&mut o, &by, BoolOp::Difference);
                    match (left, leave_target) {
                        (true, true) => made.push((target, o)),
                        (true, false) => changed.push(o),
                        // the sources cover the whole target: nothing is left of it
                        (false, false) => gone.push(target),
                        (false, true) => {}
                    }
                }
            } else {
                for (_, a) in &sources {
                    if let Some(mut o) = s.copy(target) {
                        if s.cut(&mut o, a, BoolOp::Intersect) {
                            made.push((target, o));
                        }
                    }
                }
                if !leave_target {
                    gone.push(target);
                }
            }
            if !leave_source {
                gone.extend(sources.iter().map(|(i, _)| *i));
            }
        }
        Shaping::Simplify => {
            // each object less all the objects in front of it
            let areas: Vec<Contours> = order.iter().map(|i| s.area_of(*i)).collect();
            for (k, id) in order.iter().enumerate() {
                let by: Contours = areas[k + 1..].iter().flatten().cloned().collect();
                let Some(mut o) = doc.find(*id).cloned() else { continue };
                if s.cut(&mut o, &by, BoolOp::Difference) {
                    changed.push(o);
                } else {
                    // hidden behind the others
                    gone.push(*id);
                }
            }
        }
        Shaping::FrontMinusBack | Shaping::BackMinusFront => {
            let Some((kept, others)) = survivor(doc, &ids, op) else { return vec![] };
            let by: Contours = others.iter().flat_map(|i| s.area_of(*i)).collect();
            if let Some(mut o) = doc.find(kept).cloned() {
                s.cut(&mut o, &by, BoolOp::Difference);
                changed.push(o);
            }
            gone = others;
        }
    }
    let next = s.next;
    doc.reserve_ids_below(next);
    let mut out = vec![];
    for (above, o) in made {
        let id = o.id;
        if doc.insert_above(above, o).is_ok() {
            out.push(id);
        }
    }
    for o in changed {
        let id = o.id;
        if let Some(x) = doc.find_mut(id) {
            *x = o;
            out.push(id);
        }
    }
    for id in gone {
        doc.remove_pruning(id);
    }
    out
}
