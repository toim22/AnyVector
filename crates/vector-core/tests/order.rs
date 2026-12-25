//! Object ▸ Order (#185): objects move among those they are with (their layer, group or
//! PowerClip), the ends of a blend change places, and what would change nothing is off.

use kurbo::{Affine, Point, Rect, Shape};
use vector_core::blend_path::{self as bp, blend_of};
use vector_core::object::{blend_steps, BlendObj, BlendPart, BlendSplit, CornerType, RectShape};
use vector_core::ops::{self, Order};
use vector_core::{Color, Document, Fill, Layer, ObjId, ObjKind, Object, Style};

const ALL: [Order; 4] = [Order::ToFront, Order::ToBack, Order::ForwardOne, Order::BackOne];

fn rect(doc: &mut Document, x: f64, y: f64, size: f64) -> Object {
    let st = Style { fill: Fill::Solid(Color::rgb(200, 40, 40)), ..Style::default() };
    Object::new(doc.new_id(), ObjKind::Rect(RectShape { w: size, h: size, radii: [0.0; 4], corner: CornerType::default() }), Affine::translate((x, y)), st)
}

fn push(doc: &mut Document, layer: usize, o: Object) -> ObjId {
    let id = o.id;
    doc.pages[0].layers[layer].objects.push(o);
    id
}

/// `n` squares side by side on the first layer, bottom to top.
fn row(n: usize) -> (Document, Vec<ObjId>) {
    let mut doc = Document::new(600.0, 400.0);
    let ids = (0..n)
        .map(|i| {
            let o = rect(&mut doc, i as f64 * 60.0, 0.0, 50.0);
            push(&mut doc, 0, o)
        })
        .collect();
    (doc, ids)
}

fn stack(doc: &Document, layer: usize) -> Vec<ObjId> {
    doc.pages[0].layers[layer].objects.iter().map(|o| o.id).collect()
}

/// The objects in the group or the PowerClip `id`.
fn inside(doc: &Document, id: ObjId) -> Vec<ObjId> {
    match &doc.find(id).unwrap().kind {
        ObjKind::Group(c) => c.iter().map(|o| o.id).collect(),
        ObjKind::PowerClip { contents, .. } => contents.iter().map(|o| o.id).collect(),
        _ => panic!(),
    }
}

fn on(doc: &Document, ids: &[ObjId]) -> Vec<bool> {
    ALL.iter().map(|o| ops::can_reorder(doc, ids, *o)).collect()
}

#[test]
fn objects_move_on_their_layer_and_the_commands_know_when_they_can() {
    let (doc, v) = row(4);
    let [a, b, c, d] = v[..] else { panic!() };
    // [to front, to back, forward, back] by the place in the stack, whatever the object is
    assert_eq!(on(&doc, &[a]), [true, false, true, false], "the lowest object");
    assert_eq!(on(&doc, &[b]), [true; 4], "one in the middle");
    assert_eq!(on(&doc, &[d]), [false, true, false, true], "the one on top");
    assert_eq!(on(&doc, &[c, d]), [false, true, false, true], "the two on top");
    assert_eq!(on(&doc, &[a, d]), [true; 4]);
    assert_eq!(on(&doc, &[a, b, c, d]), [false; 4], "all of them");
    assert_eq!(on(&doc, &[]), [false; 4], "nothing selected");
    assert_eq!(on(&row(1).0, &[row(1).1[0]]), [false; 4], "the only object");
    for (ids, order, want) in [
        (vec![b], Order::ToFront, vec![a, c, d, b]),
        (vec![b, a], Order::ToFront, vec![c, d, a, b]),
        (vec![d, b], Order::ToBack, vec![b, d, a, c]),
        (vec![a], Order::ForwardOne, vec![b, a, c, d]),
        (vec![a, b], Order::ForwardOne, vec![c, a, b, d]),
        (vec![c, d], Order::BackOne, vec![a, c, d, b]),
        (vec![b, d], Order::ForwardOne, vec![a, c, b, d]),
    ] {
        let mut m = doc.clone();
        assert!(ops::reorder(&mut m, &ids, order));
        assert_eq!(stack(&m, 0), want, "{order:?} on {ids:?}");
    }
    // what is off changes nothing and says so
    let mut m = doc.clone();
    assert!(!ops::reorder(&mut m, &[d], Order::ToFront) && !ops::reorder(&mut m, &[c, d], Order::ForwardOne) && !ops::reorder(&mut m, &[a, b], Order::ToBack));
    assert_eq!(m, doc);
}

#[test]
fn objects_move_inside_their_group_and_their_powerclip() {
    let (mut doc, v) = row(5);
    let [a, b, c, d, e] = v[..] else { panic!() };
    let g = ops::group(&mut doc, &[a, b, c]).unwrap();
    assert_eq!(stack(&doc, 0), vec![g, d, e]);
    assert_eq!(on(&doc, &[a]), [true, false, true, false]);
    assert!(ops::reorder(&mut doc, &[a], Order::ToFront));
    assert_eq!((stack(&doc, 0), inside(&doc, g)), (vec![g, d, e], vec![b, c, a]), "it moves in its group, the group stays");
    // the group selected with one of its objects moves as one
    assert!(ops::reorder(&mut doc, &[g, b], Order::ForwardOne));
    assert_eq!((stack(&doc, 0), inside(&doc, g)), (vec![d, g, e], vec![b, c, a]));
    let pc = ops::powerclip(&mut doc, &[g, d], e).unwrap();
    assert_eq!(inside(&doc, pc), vec![g, d]);
    assert!(ops::reorder(&mut doc, &[d], Order::BackOne));
    assert_eq!(inside(&doc, pc), vec![d, g]);
    // the frame of a PowerClip has no place among the contents
    assert_eq!(on(&doc, &[e]), [false; 4]);
}

#[test]
fn reverse_order_turns_round_a_selection_a_group_and_a_blend() {
    let (mut doc, v) = row(6);
    let [a, b, c, d, e, f] = v[..] else { panic!() };
    assert!(!ops::can_reverse(&doc, &[a]) && !ops::can_reverse(&doc, &[]), "one object has no order to reverse");
    assert!(ops::reverse_order(&mut doc, &[a, c, d]));
    assert_eq!(stack(&doc, 0), vec![d, b, c, a, e, f], "the middle one of three stays");
    assert!(ops::reverse_order(&mut doc, &[e, f]));
    assert_eq!(stack(&doc, 0), vec![d, b, c, a, f, e]);
    let g = ops::group(&mut doc, &[a, b, c]).unwrap();
    assert!(ops::reverse_order(&mut doc, &[g]));
    assert_eq!((stack(&doc, 0), inside(&doc, g)), (vec![d, g, f, e], vec![a, c, b]), "a group: its objects");
    let bl = ops::create_blend(&mut doc, f, e, 3).unwrap();
    let top = |doc: &Document| blend_of(doc, bl).unwrap().ends()[1].id;
    assert_eq!(top(&doc), e);
    assert!(ops::reverse_order(&mut doc, &[bl]));
    assert_eq!(top(&doc), f, "a blend: its two ends");
    // several objects selected: only their own order
    assert!(ops::reverse_order(&mut doc, &[g, bl]));
    assert_eq!((stack(&doc, 0), inside(&doc, g), top(&doc)), (vec![d, bl, g], vec![a, c, b], f));
}

#[test]
fn in_front_of_and_behind_go_by_the_object_clicked() {
    let (mut doc, v) = row(5);
    let [a, b, c, d, e] = v[..] else { panic!() };
    assert!(ops::can_place(&doc, &[a]) && ops::can_place(&doc, &[e]) && !ops::can_place(&doc, &v) && !ops::can_place(&doc, &[]));
    assert!(ops::place_relative(&mut doc, &[a, b], d, true));
    assert_eq!(stack(&doc, 0), vec![c, d, a, b, e]);
    assert!(!ops::place_relative(&mut doc, &[a, b], d, true), "they are there already");
    assert!(ops::place_relative(&mut doc, &[e], c, false));
    assert_eq!(stack(&doc, 0), vec![e, c, d, a, b]);
    // an object on another layer: they go to that layer
    let empty = Layer { objects: vec![], ..doc.pages[0].layers[0].clone() };
    doc.pages[0].layers.push(empty);
    let x = rect(&mut doc, 0.0, 200.0, 50.0);
    let x = push(&mut doc, 1, x);
    assert!(ops::place_relative(&mut doc, &[b, c], x, false));
    assert_eq!((stack(&doc, 0), stack(&doc, 1)), (vec![e, d, a], vec![c, b, x]));
    // an object inside a group: the group is the one they go by
    let g = ops::group(&mut doc, &[e, d]).unwrap();
    assert!(ops::place_relative(&mut doc, &[x], d, true));
    assert_eq!((stack(&doc, 0), stack(&doc, 1)), (vec![g, x, a], vec![c, b]));
    assert!(!ops::place_relative(&mut doc, &[g], d, true), "a group can't go by its own object");
    // objects of a group stay in it: only another of them will do
    assert!(ops::can_place_by(&doc, &[e], d) && ops::place_relative(&mut doc, &[e], d, true));
    assert_eq!(inside(&doc, g), vec![d, e]);
    let before = doc.clone();
    assert!(!ops::can_place_by(&doc, &[e], a) && !ops::place_relative(&mut doc, &[e], a, true));
    assert_eq!(doc, before, "an object left its group");
}

/// The ends of a blend overlap: which is on top shows.
fn blended(a_first: bool) -> (Document, ObjId, ObjId, ObjId) {
    let mut doc = Document::new(600.0, 400.0);
    let (a, b) = (rect(&mut doc, 100.0, 100.0, 100.0), rect(&mut doc, 160.0, 60.0, 50.0));
    let (ia, ib) = (a.id, b.id);
    let (lo, hi) = if a_first { (a, b) } else { (b, a) };
    push(&mut doc, 0, lo);
    push(&mut doc, 0, hi);
    let bl = ops::create_blend(&mut doc, ia, ib, 4).unwrap();
    (doc, bl, ia, ib)
}

#[test]
fn a_new_blend_keeps_the_order_and_the_place_of_its_objects() {
    for start_in_front in [false, true] {
        let (doc, bl, a, b) = blended(!start_in_front);
        let x = blend_of(&doc, bl).unwrap();
        assert_eq!((x.start.id, x.end.id), (a, b), "it still starts where it was dragged from");
        assert_eq!(x.start_on_top, start_in_front);
        assert_eq!(x.ends()[1].id, if start_in_front { a } else { b }, "the one in front stays in front");
    }
    // the blend takes the place of the one in front, with the other objects around it as they were
    for (from, to, want) in [(0, 2, [1, 9, 3]), (2, 0, [1, 9, 3]), (1, 3, [0, 2, 9]), (3, 2, [0, 1, 9])] {
        let (mut doc, v) = row(4);
        let bl = ops::create_blend(&mut doc, v[from], v[to], 2).unwrap();
        let want: Vec<ObjId> = want.iter().map(|i| if *i == 9 { bl } else { v[*i] }).collect();
        assert_eq!(stack(&doc, 0), want, "{from} to {to}");
    }
    // in a group and inside a PowerClip too
    let (mut doc, v) = row(5);
    let g = ops::group(&mut doc, &v[..4]).unwrap();
    let bl = ops::create_blend(&mut doc, v[2], v[0], 2).unwrap();
    assert_eq!(inside(&doc, g), vec![v[1], bl, v[3]]);
    assert!(blend_of(&doc, bl).unwrap().start_on_top);
    // the blend goes where the front object is; a group left empty goes away
    let (mut doc, v) = row(3);
    let g = ops::group(&mut doc, &v[..1]).unwrap();
    let bl = ops::create_blend(&mut doc, v[0], v[2], 2).unwrap();
    assert_eq!(stack(&doc, 0), vec![v[1], bl]);
    assert!(doc.find(g).is_none());
    // not an object into the group it is in
    let (mut doc, v) = row(3);
    let g = ops::group(&mut doc, &v[..2]).unwrap();
    let before = doc.clone();
    assert_eq!((ops::create_blend(&mut doc, g, v[1], 2), ops::create_blend(&mut doc, v[1], g, 2)), (None, None));
    assert_eq!(doc, before);
}

#[test]
fn the_ends_of_a_blend_go_to_its_top_and_bottom() {
    let (mut doc, bl, a, b) = blended(true);
    let top = |doc: &Document| blend_of(doc, bl).unwrap().ends()[1].id;
    // as in the report's clip: the forward commands for the end at the back, the back ones for the
    // end in front, In Front Of and Behind for both, Reverse Order for neither
    for flip in [false, true] {
        let (lower, upper) = if flip { (b, a) } else { (a, b) };
        assert_eq!(top(&doc), upper);
        assert_eq!(on(&doc, &[lower]), [true, false, true, false]);
        assert_eq!(on(&doc, &[upper]), [false, true, false, true]);
        assert!(ops::can_place(&doc, &[lower]) && ops::can_place(&doc, &[upper]) && !ops::can_reverse(&doc, &[lower]));
        for (id, order) in [(lower, Order::ToFront), (lower, Order::ForwardOne), (upper, Order::ToBack), (upper, Order::BackOne)] {
            let mut m = doc.clone();
            assert!(ops::reorder(&mut m, &[id], order));
            assert_eq!(top(&m), lower, "{order:?}");
        }
        let mut m = doc.clone();
        assert!(!ops::reorder(&mut m, &[upper], Order::ToFront) && m == doc);
        // the other end, a step or the blend itself clicked
        for target in [upper, bl] {
            let mut m = doc.clone();
            assert!(ops::place_relative(&mut m, &[lower], target, true));
            assert_eq!(top(&m), lower);
            assert!(!ops::place_relative(&mut m, &[lower], target, true));
        }
        ops::reorder(&mut doc, &[lower], Order::ToFront);
    }
    // an end can't leave the blend
    let x = rect(&mut doc, 300.0, 300.0, 40.0);
    let x = push(&mut doc, 0, x);
    assert!(!ops::can_place_by(&doc, &[a], x) && !ops::place_relative(&mut doc, &[a], x, true));
    // both picked: they can only change places
    assert_eq!(on(&doc, &[a, b]), [false; 4]);
    assert!(ops::reverse_order(&mut doc, &[a, b]));
    assert_eq!(top(&doc), a);
    // the whole blend is one object among the others
    assert_eq!(on(&doc, &[bl]), [true, false, true, false]);
}

#[test]
fn picking_and_break_apart_follow_the_order_in_the_blend() {
    let (mut doc, bl, a, b) = blended(true);
    let at = Point::new(180.0, 105.0); // on both ends
    let picked = |doc: &Document| doc.child_at(doc.find(bl).unwrap(), at, 1.0, true);
    assert_eq!(picked(&doc), Some(b));
    let steps: Vec<Rect> = blend_steps(blend_of(&doc, bl).unwrap(), || 0).iter().map(|o| o.bounds()).collect();
    ops::reverse_order(&mut doc, &[bl]);
    assert_eq!(picked(&doc), Some(a));
    assert_eq!(blend_steps(blend_of(&doc, bl).unwrap(), || 0).iter().map(|o| o.bounds()).collect::<Vec<_>>(), steps, "the steps are the same ones");
    let g = ops::break_blend(&mut doc, bl)[0];
    let ObjKind::Group(c) = &doc.find(g).unwrap().kind else { panic!() };
    assert_eq!((c[0].id, c[5].id), (b, a), "bottom and top");
    assert!(c[1..5].iter().zip(steps.iter().rev()).all(|(o, r)| (o.bounds().center() - r.center()).hypot() < 1e-9), "the steps from the bottom end to the top one");
    // a blend in a group breaks apart there
    let (mut doc, bl, ..) = blended(false);
    let x = rect(&mut doc, 300.0, 300.0, 40.0);
    let x = push(&mut doc, 0, x);
    let g = ops::group(&mut doc, &[bl, x]).unwrap();
    let parts = ops::break_blend(&mut doc, bl);
    assert_eq!(inside(&doc, g), vec![parts[0], x]);
}

/// Clear Blend, and deleting one end, leave the objects stacked as they were in the blend.
#[test]
fn a_blend_taken_apart_leaves_its_objects_in_their_order() {
    for start_in_front in [false, true] {
        let (mut doc, bl, a, b) = blended(!start_in_front);
        let x = rect(&mut doc, 300.0, 300.0, 40.0);
        let x = push(&mut doc, 0, x);
        let split = bp::split(&mut doc, bl, 2).unwrap();
        let mut want = if start_in_front { vec![b, split, a] } else { vec![a, split, b] };
        for (part, gone, kept) in [(BlendPart::Start, a, b), (BlendPart::End, b, a)] {
            let mut m = doc.clone();
            assert_eq!(bp::delete_part(&mut m, bl, part), Some(vec![kept]));
            assert_eq!(stack(&m, 0), want.iter().copied().filter(|i| *i != gone).chain([x]).collect::<Vec<_>>(), "{part:?} deleted, start in front {start_in_front}");
        }
        assert_eq!(ops::clear_blend(&mut doc, bl), want);
        want.push(x);
        assert_eq!(stack(&doc, 0), want);
    }
    // in a group they stay there; what isn't a blend stays as it is
    let (mut doc, bl, a, b) = blended(false);
    let x = rect(&mut doc, 300.0, 300.0, 40.0);
    let x = push(&mut doc, 0, x);
    let g = ops::group(&mut doc, &[bl, x]).unwrap();
    assert_eq!(ops::clear_blend(&mut doc, bl), vec![b, a]);
    assert_eq!(inside(&doc, g), vec![b, a, x]);
    assert!(ops::clear_blend(&mut doc, g).is_empty());
}

#[test]
fn the_parts_of_a_split_blend_on_a_path_are_stacked_both_ways() {
    let mut doc = Document::new(600.0, 400.0);
    let o = |doc: &mut Document, x: f64| Box::new(rect(doc, x, 0.0, 10.0));
    let mut b = BlendObj { start: o(&mut doc, 0.0), end: o(&mut doc, 300.0), steps: 5, ..Default::default() };
    b.splits = vec![BlendSplit { obj: o(&mut doc, 100.0), at: 0.33 }, BlendSplit { obj: o(&mut doc, 200.0), at: 0.66 }];
    let mut line = kurbo::BezPath::new();
    line.move_to((5.0, 5.0));
    line.line_to((305.0, 5.0));
    let path = Object::new(doc.new_id(), ObjKind::Path(vector_core::path::NodePath::from_bez(&line)), Affine::IDENTITY, Style::default());
    b.path = Some(vector_core::object::BlendPath { obj: Box::new(path), full: false, rotate: false });
    use BlendPart::*;
    assert_eq!(b.parts(), vec![Path, Start, Split(0), Split(1), End]);
    let ids = |b: &BlendObj| b.stacked(&blend_steps(b, || 0)).iter().map(|o| o.id).collect::<Vec<_>>();
    let up = ids(&b);
    assert_eq!((up[0], up[1], *up.last().unwrap(), up.len()), (b.path.as_ref().unwrap().obj.id, b.start.id, b.end.id, 8));
    b.start_on_top = true;
    assert_eq!(b.parts(), vec![Path, End, Split(1), Split(0), Start]);
    let down = ids(&b);
    assert_eq!(down[0], up[0], "the path stays under it all");
    assert_eq!(down[1..].iter().rev().copied().collect::<Vec<_>>(), up[1..]);
    // among overlapping controls the one on top is picked
    let over = |b: &BlendObj| bp::control_at(b, |o, _| o.world_path().bounding_box().area() > 0.0);
    assert_eq!(over(&b), Some(Start));
}

#[test]
fn old_drawings_keep_their_blends_as_they_were() {
    let (doc, bl, ..) = blended(false);
    let mut v = serde_json::to_value(doc.find(bl).unwrap()).unwrap();
    let o: Object = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(&o, doc.find(bl).unwrap(), "the order is kept in the file");
    fn strip(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) => {
                m.remove("start_on_top");
                m.values_mut().for_each(strip);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut v);
    let o: Object = serde_json::from_value(v).unwrap();
    let ObjKind::Blend(b) = &o.kind else { panic!() };
    assert_eq!(b.ends()[1].id, b.end.id, "the end on top, as older versions draw it");
}
