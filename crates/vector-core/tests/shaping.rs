//! Front Minus Back and Back Minus Front leave one object (#177), and what every shaping operation
//! does with groups, holes, PowerClips, blends, bitmaps and objects picked inside a group.

use kurbo::{Affine, BezPath, Circle, Point, Shape};
use vector_core::object::{CornerType, ImageObj, RectShape};
use vector_core::ops::{self, Refusal, Shaping};
use vector_core::path::NodePath;
use vector_core::{Color, Document, Fill, ObjKind, Object, Style};

const RED: Color = Color::rgb(255, 0, 0);
const BLUE: Color = Color::rgb(0, 0, 255);
const GREEN: Color = Color::rgb(0, 160, 0);
const MINUS: [Shaping; 2] = [Shaping::FrontMinusBack, Shaping::BackMinusFront];

fn filled(c: Color) -> Style {
    Style { fill: Fill::Solid(c), ..Default::default() }
}

fn rect(doc: &mut Document, x: f64, y: f64, w: f64, h: f64, c: Color) -> Object {
    let shape = RectShape { w, h, radii: [0.0; 4], corner: CornerType::default() };
    Object::new(doc.new_id(), ObjKind::Rect(shape), Affine::translate((x, y)), filled(c))
}

/// A ring made with Combine: radius 60 with a hole of radius 30, both circles running the same way.
fn ring(doc: &mut Document, c: (f64, f64)) -> Object {
    let mut bp = Circle::new(c, 60.0).to_path(0.01);
    bp.extend(Circle::new(c, 30.0).to_path(0.01));
    Object::new(doc.new_id(), ObjKind::Path(NodePath::from_bez(&bp)), Affine::IDENTITY, filled(RED))
}

fn put(doc: &mut Document, o: Object) -> u64 {
    let id = o.id;
    doc.pages[0].layers.last_mut().unwrap().objects.push(o);
    id
}

fn ids(doc: &Document) -> Vec<u64> {
    doc.pages[0].all_objects().map(|o| o.id).collect()
}

fn fill_at(o: &Object, p: (f64, f64)) -> bool {
    vector_core::geom::contains(&o.world_path(), Point::from(p), o.style.even_odd)
}

fn area(o: &Object) -> f64 {
    o.world_path().area().abs()
}

/// Red at the back, blue in front of its corner, and a green one apart from both.
fn scene() -> (Document, u64, u64) {
    let mut doc = Document::new(600.0, 600.0);
    let (r, b) = (rect(&mut doc, 0.0, 0.0, 100.0, 100.0, RED), rect(&mut doc, 50.0, 50.0, 100.0, 100.0, BLUE));
    let (red, blue) = (put(&mut doc, r), put(&mut doc, b));
    (doc, red, blue)
}

#[test]
fn the_minus_commands_keep_one_object_whatever_the_options() {
    for op in MINUS {
        for (leave_source, leave_target) in [(false, false), (true, false), (false, true), (true, true)] {
            // selected in either order: the stacking decides, not the order of the clicks
            for back_first in [true, false] {
                let (mut doc, red, blue) = scene();
                let sel = if back_first { [red, blue] } else { [blue, red] };
                let (kept, color) = if op == Shaping::FrontMinusBack { (blue, BLUE) } else { (red, RED) };
                let out = ops::shaping(&mut doc, &sel, op, leave_source, leave_target);
                let what = format!("{op:?} {leave_source} {leave_target} {back_first}");
                assert_eq!(out, vec![kept], "{what}");
                assert_eq!(ids(&doc), vec![kept], "{what}");
                let o = doc.find(kept).unwrap();
                assert_eq!(o.style.fill, Fill::Solid(color), "{what}: the survivor changed its color");
                assert!((area(o) - 7500.0).abs() < 1.0, "{what}: {}", area(o));
                assert!(!fill_at(o, (75.0, 75.0)), "{what}: the overlap is still there");
            }
        }
    }
}

#[test]
fn the_survivor_keeps_its_place_and_every_selected_object_behind_it_goes() {
    for op in MINUS {
        let mut doc = Document::new(600.0, 600.0);
        // not selected, below, between and above the selected ones
        let mut made = vec![];
        for (k, at) in [(400.0, 400.0), (0.0, 0.0), (410.0, 400.0), (50.0, 50.0), (420.0, 400.0), (300.0, 0.0), (430.0, 400.0)].into_iter().enumerate() {
            let o = rect(&mut doc, at.0, at.1, 100.0, 100.0, if k % 2 == 1 { RED } else { GREEN });
            made.push(put(&mut doc, o));
        }
        // 1 and 3 overlap; 5 touches neither
        let (a, b, far) = (made[1], made[3], made[5]);
        let sel = if op == Shaping::FrontMinusBack { [far, a, b] } else { [a, b, far] };
        if op == Shaping::FrontMinusBack {
            // b in front: put the one apart at the back
            let layer = &mut doc.pages[0].layers.last_mut().unwrap().objects;
            let o = layer.remove(5);
            layer.insert(0, o);
        }
        let before: Vec<u64> = ids(&doc);
        let kept = if op == Shaping::FrontMinusBack { b } else { a };
        assert_eq!(ops::shaping(&mut doc, &sel, op, true, true), vec![kept], "{op:?}");
        let want: Vec<u64> = before.into_iter().filter(|i| *i == kept || !sel.contains(i)).collect();
        assert_eq!(ids(&doc), want, "{op:?}: the others moved, or an object behind stayed");
    }
}

#[test]
fn three_objects_are_all_taken_out_of_the_survivor() {
    let mut doc = Document::new(600.0, 600.0);
    let mut sel = vec![];
    for (x, y, w, h) in [(0.0, 0.0, 40.0, 40.0), (80.0, 80.0, 40.0, 40.0), (20.0, 20.0, 80.0, 80.0)] {
        let o = rect(&mut doc, x, y, w, h, BLUE);
        sel.push(put(&mut doc, o));
    }
    assert_eq!(ops::shaping(&mut doc, &sel, Shaping::FrontMinusBack, true, false), vec![sel[2]]);
    let o = doc.find(sel[2]).unwrap();
    assert!((area(o) - (6400.0 - 800.0)).abs() < 1.0, "{}", area(o));
    assert!(!fill_at(o, (30.0, 30.0)) && !fill_at(o, (90.0, 90.0)) && fill_at(o, (60.0, 60.0)));
}

#[test]
fn nothing_goes_when_nothing_would_be_left() {
    for op in MINUS {
        let mut doc = Document::new(600.0, 600.0);
        let (small, big) = (rect(&mut doc, 50.0, 50.0, 20.0, 20.0, RED), rect(&mut doc, 0.0, 0.0, 100.0, 100.0, BLUE));
        // the one that would be kept lies wholly under or over the other
        let v = if op == Shaping::FrontMinusBack { [big, small] } else { [small, big] };
        let sel = v.map(|o| put(&mut doc, o));
        let before = doc.clone();
        assert_eq!(ops::shaping_check(&doc, &sel, op, false, false), Err(Refusal::NothingLeft), "{op:?}");
        assert!(ops::shaping(&mut doc, &sel, op, false, false).is_empty());
        assert_eq!(doc.pages, before.pages, "{op:?} deleted objects and left nothing");
    }
}

#[test]
fn objects_picked_inside_a_group_are_cut_there() {
    for op in MINUS {
        let mut doc = Document::new(600.0, 600.0);
        let (r, b, g) = (rect(&mut doc, 0.0, 0.0, 100.0, 100.0, RED), rect(&mut doc, 50.0, 50.0, 100.0, 100.0, BLUE), rect(&mut doc, 300.0, 0.0, 9.0, 9.0, GREEN));
        let (red, blue, green) = (r.id, b.id, g.id);
        let gid = doc.new_id();
        put(&mut doc, Object::new(gid, ObjKind::Group(vec![r, g, b]), Affine::IDENTITY, Default::default()));
        let kept = if op == Shaping::FrontMinusBack { blue } else { red };
        assert_eq!(ops::shaping(&mut doc, &[blue, red], op, true, false), vec![kept], "{op:?}");
        let ObjKind::Group(c) = &doc.find(gid).unwrap().kind else { panic!() };
        let left: Vec<u64> = c.iter().map(|o| o.id).collect();
        assert_eq!(left, if op == Shaping::FrontMinusBack { vec![green, blue] } else { vec![red, green] }, "{op:?}");
        assert!((area(doc.find(kept).unwrap()) - 7500.0).abs() < 1.0);
    }
}

#[test]
fn objects_of_different_groups_are_cut_and_an_emptied_group_goes() {
    let mut doc = Document::new(600.0, 600.0);
    let (r, b) = (rect(&mut doc, 0.0, 0.0, 100.0, 100.0, RED), rect(&mut doc, 50.0, 50.0, 100.0, 100.0, BLUE));
    let (red, blue) = (r.id, b.id);
    let (g1, g2) = (doc.new_id(), doc.new_id());
    put(&mut doc, Object::new(g1, ObjKind::Group(vec![r]), Affine::IDENTITY, Default::default()));
    put(&mut doc, Object::new(g2, ObjKind::Group(vec![b]), Affine::IDENTITY, Default::default()));
    // one of them picked inside its group, the other a whole group on the layer
    assert_eq!(ops::shaping(&mut doc, &[g2, red], Shaping::FrontMinusBack, true, false), vec![g2]);
    assert_eq!(ids(&doc), vec![g2], "the emptied group stayed");
    assert!((area(doc.find(blue).unwrap()) - 7500.0).abs() < 1.0);
}

#[test]
fn a_part_of_a_blend_is_refused_not_deleted() {
    let (mut doc, red, blue) = scene();
    let far = rect(&mut doc, 60.0, 0.0, 30.0, 30.0, GREEN);
    let far = put(&mut doc, far);
    let bl = ops::create_blend(&mut doc, red, blue, 3).unwrap();
    let before = doc.clone();
    for op in [Shaping::FrontMinusBack, Shaping::BackMinusFront, Shaping::Weld, Shaping::Simplify, Shaping::Boundary] {
        assert_eq!(ops::shaping_check(&doc, &[far, red], op, true, false), Err(Refusal::InBlend), "{op:?}");
        assert!(ops::shaping(&mut doc, &[far, red], op, true, false).is_empty());
        assert_eq!(doc.pages, before.pages, "{op:?}");
    }
    // Trim reshapes it where it is, and keeps the blend
    assert_eq!(ops::shaping(&mut doc, &[far, red], Shaping::Trim, true, false), vec![red]);
    let ObjKind::Blend(b) = &doc.find(bl).unwrap().kind else { panic!() };
    assert!((area(&b.start) - 9100.0).abs() < 1.0, "{}", area(&b.start));
}

#[test]
fn a_hole_stays_a_hole() {
    for (op, ring_in_front) in [(Shaping::BackMinusFront, false), (Shaping::FrontMinusBack, true), (Shaping::Trim, false), (Shaping::Simplify, false)] {
        let mut doc = Document::new(600.0, 600.0);
        let (r, b) = (ring(&mut doc, (100.0, 100.0)), rect(&mut doc, 100.0, 90.0, 100.0, 20.0, BLUE));
        let (ring_id, bar) = (r.id, b.id);
        for o in if ring_in_front { [b, r] } else { [r, b] } {
            put(&mut doc, o);
        }
        let out = ops::shaping(&mut doc, &[bar, ring_id], op, true, false);
        assert!(out.contains(&ring_id), "{op:?}: {out:?}");
        let o = doc.find(ring_id).unwrap();
        assert!(!fill_at(o, (85.0, 100.0)), "{op:?} filled the hole");
        assert!(fill_at(o, (55.0, 100.0)), "{op:?} lost the ring");
        assert!(!fill_at(o, (145.0, 100.0)), "{op:?} didn't cut the ring");
    }
    // and an object behind the hole of a ring that only surrounds it isn't touched by it
    let mut doc = Document::new(600.0, 600.0);
    let (b, r) = (rect(&mut doc, 90.0, 90.0, 20.0, 20.0, BLUE), ring(&mut doc, (100.0, 100.0)));
    let sel = [put(&mut doc, b), put(&mut doc, r)];
    assert_eq!(ops::shaping_check(&doc, &sel, Shaping::BackMinusFront, true, false), Err(Refusal::NoOverlap));
    // welding keeps the hole too, and intersecting finds only the ring
    let mut doc = Document::new(600.0, 600.0);
    let (b, r) = (rect(&mut doc, 140.0, 90.0, 60.0, 20.0, BLUE), ring(&mut doc, (100.0, 100.0)));
    let sel = [put(&mut doc, b), put(&mut doc, r)];
    let o = ops::shaping(&mut doc.clone(), &sel, Shaping::Weld, false, false);
    assert_eq!(o.len(), 1);
    let mut welded = doc.clone();
    let id = ops::shaping(&mut welded, &sel, Shaping::Weld, false, false)[0];
    let o = welded.find(id).unwrap();
    assert!(!fill_at(o, (100.0, 100.0)), "Weld filled the hole");
    assert!(fill_at(o, (145.0, 100.0)) && fill_at(o, (190.0, 100.0)));
    assert_eq!(o.style.fill, Fill::Solid(RED), "Weld takes the look of the target");
}

#[test]
fn a_group_is_cut_object_by_object() {
    for op in [Shaping::FrontMinusBack, Shaping::Trim] {
        let mut doc = Document::new(600.0, 600.0);
        let bar = rect(&mut doc, 0.0, 40.0, 300.0, 20.0, GREEN);
        let bar = put(&mut doc, bar);
        let (a, b, c) = (rect(&mut doc, 0.0, 0.0, 100.0, 100.0, RED), rect(&mut doc, 150.0, 0.0, 100.0, 100.0, BLUE), rect(&mut doc, 0.0, 200.0, 50.0, 50.0, BLUE));
        let (red, blue, apart) = (a.id, b.id, c.id);
        let gid = doc.new_id();
        put(&mut doc, Object::new(gid, ObjKind::Group(vec![a, b, c]), Affine::IDENTITY, Default::default()));
        assert_eq!(ops::shaping(&mut doc, &[bar, gid], op, false, false), vec![gid], "{op:?}");
        assert_eq!(ids(&doc), vec![gid]);
        for (id, color, size) in [(red, RED, 8000.0), (blue, BLUE, 8000.0), (apart, BLUE, 2500.0)] {
            let o = doc.find(id).unwrap_or_else(|| panic!("{op:?}: an object of the group is gone"));
            assert_eq!(o.style.fill, Fill::Solid(color), "{op:?}: a member of the group lost its color");
            assert!((area(o) - size).abs() < 1.0, "{op:?}: {}", area(o));
        }
        assert!(matches!(doc.find(apart).unwrap().kind, ObjKind::Rect(_)), "a member the cut doesn't touch isn't converted");
    }
}

#[test]
fn a_group_cuts_with_all_its_objects() {
    let mut doc = Document::new(600.0, 600.0);
    // two overlapping members whose outlines run in opposite ways: together they still cut
    let mut back = BezPath::new();
    for (k, p) in [(20.0, 20.0), (20.0, 60.0), (60.0, 60.0), (60.0, 20.0)].into_iter().enumerate() {
        if k == 0 {
            back.move_to(p);
        } else {
            back.line_to(p);
        }
    }
    back.close_path();
    let a = Object::new(doc.new_id(), ObjKind::Path(NodePath::from_bez(&back)), Affine::IDENTITY, filled(RED));
    let b = rect(&mut doc, 40.0, 40.0, 40.0, 40.0, BLUE);
    let gid = doc.new_id();
    put(&mut doc, Object::new(gid, ObjKind::Group(vec![a, b]), Affine::IDENTITY, Default::default()));
    let front = rect(&mut doc, 0.0, 0.0, 100.0, 100.0, GREEN);
    let front = put(&mut doc, front);
    assert_eq!(ops::shaping(&mut doc, &[gid, front], Shaping::FrontMinusBack, true, false), vec![front]);
    assert_eq!(ids(&doc), vec![front]);
    let o = doc.find(front).unwrap();
    assert!(!fill_at(o, (50.0, 50.0)), "where the members overlap nothing was cut");
    assert!((area(o) - (10000.0 - 2800.0)).abs() < 1.0, "{}", area(o));
}

#[test]
fn a_powerclip_has_its_frame_cut_and_keeps_its_contents() {
    let (mut doc, red, blue) = scene();
    let c = Object::new(doc.new_id(), ObjKind::Path(NodePath::from_bez(&Circle::new((100.0, 100.0), 30.0).to_path(0.01))), Affine::IDENTITY, filled(GREEN));
    let content = put(&mut doc, c);
    let pc = ops::powerclip(&mut doc, &[content], blue).unwrap();
    let before = doc.find(content).unwrap().clone();
    let mut front = doc.clone();
    assert_eq!(ops::shaping(&mut front, &[red, pc], Shaping::FrontMinusBack, true, false), vec![pc]);
    let ObjKind::PowerClip { frame, contents } = &front.find(pc).unwrap().kind else { panic!("the PowerClip became something else") };
    assert!((area(frame) - 7500.0).abs() < 1.0, "the frame wasn't cut: {}", area(frame));
    assert_eq!(frame.style.fill, Fill::Solid(BLUE));
    assert_eq!(contents, &vec![before], "the contents changed");
    assert!(front.find(red).is_none());
    // and it cuts with its frame, then goes with what is in it
    assert_eq!(ops::shaping(&mut doc, &[red, pc], Shaping::BackMinusFront, true, false), vec![red]);
    assert_eq!(ids(&doc), vec![red]);
    assert!((area(doc.find(red).unwrap()) - 7500.0).abs() < 1.0);
}

#[test]
fn a_blend_cuts_and_is_cut_with_its_steps() {
    let make = || {
        let mut doc = Document::new(600.0, 600.0);
        let bar = rect(&mut doc, 0.0, 15.0, 300.0, 10.0, GREEN);
        let bar = put(&mut doc, bar);
        let (a, b) = (rect(&mut doc, 0.0, 0.0, 40.0, 40.0, RED), rect(&mut doc, 200.0, 0.0, 40.0, 40.0, BLUE));
        let (a, b) = (put(&mut doc, a), put(&mut doc, b));
        let bl = ops::create_blend(&mut doc, a, b, 3).unwrap();
        (doc, bar, bl)
    };
    let (mut doc, bar, bl) = make();
    assert_eq!(ops::shaping(&mut doc, &[bar, bl], Shaping::FrontMinusBack, true, false), vec![bl]);
    let ObjKind::Group(c) = &doc.find(bl).unwrap().kind else { panic!("the blend wasn't made real") };
    assert_eq!(c.len(), 5, "start, three steps and end");
    for o in c {
        assert!((area(o) - 1200.0).abs() < 1.0, "{}", area(o));
    }
    let all: Vec<u64> = c.iter().map(|o| o.id).collect();
    assert!(all.iter().all(|i| *i != 0 && all.iter().filter(|j| *j == i).count() == 1), "the steps need ids of their own: {all:?}");
    let (mut doc, bar, bl) = make();
    assert_eq!(ops::shaping(&mut doc, &[bar, bl], Shaping::BackMinusFront, true, false), vec![bar]);
    let o = doc.find(bar).unwrap();
    assert!(!fill_at(o, (120.0, 20.0)), "the middle step didn't cut");
    assert!((area(o) - 1000.0).abs() < 1.0, "{}", area(o));
}

#[test]
fn a_bitmap_keeps_its_pixels() {
    let mut doc = Document::new(600.0, 600.0);
    let back = rect(&mut doc, 0.0, 0.0, 50.0, 50.0, RED);
    let back = put(&mut doc, back);
    let img = Object::new(doc.new_id(), ObjKind::Image(ImageObj { image: 7, w: 100.0, h: 100.0, crop: [0.0, 0.0, 1.0, 1.0], adjust: Default::default() }), Affine::IDENTITY, Style::default());
    let img = put(&mut doc, img);
    assert_eq!(ops::shaping(&mut doc, &[back, img], Shaping::FrontMinusBack, true, false), vec![img]);
    let ObjKind::PowerClip { frame, contents } = &doc.find(img).unwrap().kind else { panic!("the bitmap became an empty curve") };
    assert!((area(frame) - 7500.0).abs() < 1.0);
    assert!(matches!(&contents[0].kind, ObjKind::Image(i) if i.image == 7));
    assert_ne!(contents[0].id, img);
}

#[test]
fn simplify_drops_a_hidden_object_and_leaves_objects_apart_alone() {
    let mut doc = Document::new(600.0, 600.0);
    let v = [rect(&mut doc, 20.0, 20.0, 20.0, 20.0, RED), rect(&mut doc, 80.0, 0.0, 60.0, 60.0, GREEN), rect(&mut doc, 0.0, 0.0, 100.0, 100.0, BLUE)];
    let sel = v.map(|o| put(&mut doc, o));
    let mut out = ops::shaping(&mut doc, &sel, Shaping::Simplify, true, false);
    out.sort();
    assert_eq!(out, vec![sel[1], sel[2]]);
    assert_eq!(ids(&doc), vec![sel[1], sel[2]], "an object with nothing to see stayed");
    assert!(matches!(doc.find(sel[2]).unwrap().kind, ObjKind::Rect(_)), "the front object isn't cut");
    assert!((area(doc.find(sel[1]).unwrap()) - 2400.0).abs() < 1.0);
    assert_eq!(ops::shaping_check(&doc, &[sel[1], sel[2]], Shaping::Simplify, false, false), Err(Refusal::NoOverlap), "a second time changes nothing");
}

#[test]
fn weld_goes_where_the_front_object_was() {
    let mut doc = Document::new(600.0, 600.0);
    let mut v = vec![];
    for x in [0.0, 300.0, 50.0, 400.0] {
        let o = rect(&mut doc, x, 0.0, 100.0, 100.0, RED);
        v.push(put(&mut doc, o));
    }
    let out = ops::shaping(&mut doc, &[v[0], v[2]], Shaping::Weld, false, false);
    assert_eq!(ids(&doc), vec![v[1], out[0], v[3]]);
    assert!((area(doc.find(out[0]).unwrap()) - 15000.0).abs() < 1.0);
}
