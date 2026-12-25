//! Contours (#183): the frame round them, what transforming an object does to them, clicks on
//! them and Break Contour Apart.

use kurbo::{Affine, BezPath, Point, Rect, Shape};
use vector_core::color::Color;
use vector_core::object::{contour_rings, ContourDir, ContourEffect, CornerType, ObjKind, Object, RectShape};
use vector_core::path::NodePath;
use vector_core::style::{Fill, Outline, Style, Transparency};
use vector_core::text::{CharFormat, TextObj};
use vector_core::{contour, ops, Document};

fn doc() -> Document {
    Document::new(800.0, 600.0)
}

fn style() -> Style {
    Style { fill: Fill::Solid(Color::rgb(30, 90, 200)), ..Default::default() }
}

fn outside(steps: u32, offset: f64) -> Option<ContourEffect> {
    Some(ContourEffect { dir: ContourDir::Outside, steps, offset, ..Default::default() })
}

fn rect(d: &mut Document, r: Rect) -> Object {
    let k = ObjKind::Rect(RectShape { w: r.width(), h: r.height(), radii: [0.0; 4], corner: CornerType::Round });
    Object::new(d.new_id(), k, Affine::translate((r.x0, r.y0)), style())
}

fn word(d: &mut Document, s: &str, at: (f64, f64)) -> Object {
    let t = TextObj::artistic(s, CharFormat { font: "Arial".into(), size: 60.0, ..Default::default() });
    Object::new(d.new_id(), ObjKind::Text(t), Affine::translate(at), style())
}

fn star(d: &mut Document) -> Object {
    let mut bp = BezPath::new();
    for k in 0..10 {
        let (r, a) = (if k % 2 == 0 { 70.0 } else { 25.0 }, k as f64 * std::f64::consts::PI / 5.0);
        let p = Point::new(300.0 + r * a.sin(), 300.0 - r * a.cos());
        if k == 0 { bp.move_to(p) } else { bp.line_to(p) }
    }
    bp.close_path();
    Object::new(d.new_id(), ObjKind::Path(NodePath::from_bez(&bp)), Affine::IDENTITY, style())
}

fn add(d: &mut Document, o: Object) -> u64 {
    let id = o.id;
    d.pages[0].layers[0].objects.push(o);
    id
}

fn near(a: Rect, b: Rect, tol: f64) -> bool {
    [a.x0 - b.x0, a.y0 - b.y0, a.x1 - b.x1, a.y1 - b.y1].iter().all(|d| d.abs() < tol)
}

/// The frame, handles and size of an object go round its outside contour, on its own and in a
/// group; its shadow is still placed by the object.
#[test]
fn the_frame_includes_an_outside_contour() {
    let mut d = doc();
    let mut r = rect(&mut d, Rect::new(100.0, 100.0, 200.0, 150.0));
    r.effects.contour = outside(2, 10.0);
    let want = Rect::new(80.0, 80.0, 220.0, 170.0);
    assert!(near(d.bounds_of(&r), want, 1e-6), "{:?}", d.bounds_of(&r));
    assert_eq!(d.own_bounds(&r), Rect::new(100.0, 100.0, 200.0, 150.0));
    assert!(near(r.visual_bounds(), want.inflate(1.0, 1.0), 1e-6), "{:?}", r.visual_bounds());
    let id = add(&mut d, r.clone());
    assert!(near(d.selection_bounds(&[id]).unwrap(), want, 1e-6));
    let g = Object::new(d.new_id(), ObjKind::Group(vec![r.clone()]), Affine::IDENTITY, Style::default());
    assert!(near(d.bounds_of(&g), want, 1e-6));
    // one inside the object, or one that nothing draws, changes nothing
    r.effects.contour = Some(ContourEffect { dir: ContourDir::Inside, ..outside(2, 10.0).unwrap() });
    assert_eq!(d.bounds_of(&r), d.own_bounds(&r));
    r.effects.contour = outside(2, 10.0);
    (r.style.fill, r.style.outline) = (Fill::None, Outline::none());
    assert_eq!(d.bounds_of(&r), d.own_bounds(&r));
    // a contour round a whole group
    let (a, b) = (rect(&mut d, Rect::new(0.0, 0.0, 50.0, 50.0)), rect(&mut d, Rect::new(40.0, 40.0, 90.0, 90.0)));
    let mut g = Object::new(d.new_id(), ObjKind::Group(vec![a, b]), Affine::IDENTITY, Style::default());
    g.effects.contour = outside(1, 5.0);
    assert!(near(d.bounds_of(&g), Rect::new(-5.0, -5.0, 95.0, 95.0), 1e-6));
    let rings = contour_rings(&g, g.effects.contour.as_ref().unwrap());
    assert_eq!(rings[0].0.elements().len(), 9, "one outline round both squares");
    // and in a symbol
    d.symbols.push(vector_core::document::SymbolDef { id: 77, name: "s".into(), objects: vec![g], link: None });
    let s = Object::new(d.new_id(), ObjKind::Symbol(77), Affine::translate((100.0, 0.0)), Style::default());
    assert!(near(d.bounds_of(&s), Rect::new(95.0, -5.0, 195.0, 95.0), 1e-6));
}

/// Scaling makes of the frame exactly what the handles or the typed size say, whatever the
/// object and however it is stretched; the distance follows the size, not the stretch.
#[test]
fn transforming_keeps_the_frame_and_the_contour_together() {
    let mut d = doc();
    let objects = {
        let mut v = vec![rect(&mut d, Rect::new(100.0, 100.0, 200.0, 150.0)), word(&mut d, "Example", (100.0, 200.0)), star(&mut d)];
        let kids = vec![rect(&mut d, Rect::new(0.0, 0.0, 50.0, 50.0)), star(&mut d)];
        v.push(Object::new(d.new_id(), ObjKind::Group(kids), Affine::IDENTITY, Style::default()));
        v
    };
    for (n, mut o) in objects.into_iter().enumerate() {
        o.effects.contour = outside(3, 6.0);
        let old = d.bounds_of(&o);
        let about = Point::new(old.x0, old.y1);
        for (sx, sy, offset) in [(2.0, 2.0, 12.0), (0.5, 0.5, 3.0), (1.7, 1.0, 6.0), (1.0, 0.6, 6.0), (3.0, 2.0, 12.0), (3.0, 0.8, 6.0), (-1.0, 1.0, 6.0), (-1.5, 0.9, 6.0), (0.1, 1.0, 0.0)] {
            let a = Affine::translate(about.to_vec2()) * Affine::scale_non_uniform(sx, sy) * Affine::translate(-about.to_vec2());
            let mut t = o.clone();
            t.apply_transform(a);
            let (got, want) = (d.bounds_of(&t), a.transform_rect_bbox(old));
            // squeezed to a tenth, a point of the star gets sharper than its miter limit: the
            // contour is cut off there from one size to the next, and no size fits exactly
            let tol = if sx < 0.2 { 1.5 } else { 1e-3 };
            assert!(near(got, want, tol), "object {n} by {sx}, {sy}: {got:?}, not {want:?}");
            let now = t.effects.contour.as_ref().unwrap().offset;
            if offset > 0.0 {
                assert!((now - offset).abs() < 1e-9, "object {n} by {sx}, {sy}: the distance is {now}, not {offset}");
            } else {
                assert!(now > 0.0 && now < 6.0, "a wide contour gives way: {now}");
            }
        }
        // back and forth, and moved: nothing drifts
        let mut t = o.clone();
        for a in [Affine::scale_non_uniform(2.0, 1.0), Affine::scale_non_uniform(0.5, 1.0), Affine::translate((5.0, 7.0)), Affine::translate((-5.0, -7.0))] {
            t.apply_transform(a);
        }
        assert!((t.effects.contour.as_ref().unwrap().offset - 6.0).abs() < 1e-9);
        assert!(near(d.bounds_of(&t), old, 1e-2));
        // turned, the contour turns with it at the same distance
        let mut t = o.clone();
        t.apply_transform(Affine::rotate_about(0.5, about));
        assert_eq!(t.effects.contour.as_ref().unwrap().offset, 6.0);
    }
}

/// A click on the band of a contour is a click on its object; one past it, or on an unfilled
/// object's contour between its lines, is not.
#[test]
fn the_contour_can_be_clicked() {
    let mut d = doc();
    let mut r = rect(&mut d, Rect::new(100.0, 100.0, 200.0, 150.0));
    r.effects.contour = outside(2, 10.0);
    let id = add(&mut d, r);
    let at = |d: &Document, x: f64, y: f64| d.hit_test(0, Point::new(x, y), 1.0, false);
    assert_eq!(at(&d, 85.0, 125.0), Some(id), "on the band");
    assert_eq!(at(&d, 75.0, 125.0), None, "past it");
    d.find_mut(id).unwrap().style.fill = Fill::None;
    assert_eq!(at(&d, 85.0, 125.0), None, "between the lines of a contour without a fill");
    assert_eq!(at(&d, 90.0, 125.0), Some(id), "on one of its lines");
}

/// Break Contour Apart: the text stays text, the contour becomes a group of curves right behind
/// it, and a second Break Apart breaks the text.
#[test]
fn separating_leaves_the_object_as_it_was() {
    let mut d = doc();
    let below = rect(&mut d, Rect::new(0.0, 0.0, 10.0, 10.0));
    let (below, above) = (add(&mut d, below), rect(&mut d, Rect::new(0.0, 0.0, 10.0, 10.0)));
    let mut w = word(&mut d, "Example", (100.0, 200.0));
    w.effects.contour = Some(ContourEffect { end_fill: Color::rgb(255, 220, 0), corner: 1, ..outside(4, 9.0).unwrap() });
    w.style.transparency = Transparency::Uniform(30.0);
    let (text, frame) = (w.clone(), d.bounds_of(&w));
    let rings = contour_rings(&w, w.effects.contour.as_ref().unwrap());
    let id = add(&mut d, w);
    let above = add(&mut d, above);

    let sel = contour::separate(&mut d, &[id]);
    let list: Vec<u64> = d.pages[0].layers[0].objects.iter().map(|o| o.id).collect();
    assert_eq!(list, [below, sel[0], id, above], "the group is right behind the text");
    assert_eq!(sel, [sel[0], id]);
    let o = d.find(id).unwrap();
    assert_eq!(o.kind, text.kind, "still the same text");
    assert_eq!(o.effects.contour, None);
    let g = d.find(sel[0]).unwrap();
    assert_eq!(g.style.transparency, text.style.transparency);
    let ObjKind::Group(steps) = &g.kind else { panic!("a group") };
    assert_eq!(steps.len(), 4);
    for (s, (path, fill, line)) in steps.iter().zip(&rings) {
        assert!(matches!(s.kind, ObjKind::Path(_)));
        assert!(near(s.bounds(), path.bounding_box(), 1e-6));
        assert_eq!((&s.style.fill, &s.style.outline.color), (fill, line));
        assert_eq!(s.style.outline.width, text.style.outline.width);
    }
    assert!(near(d.selection_bounds(&sel).unwrap(), frame, 0.05), "the frame stays where it was");

    let sel = ops::break_apart(&mut d, &sel);
    let letters = sel.iter().filter(|i| matches!(d.find(**i).unwrap().kind, ObjKind::Text(_))).count();
    assert_eq!(letters, 7, "the word is broken into its letters now");
}

/// It works for single letters, shapes, groups and objects in groups; a contour inside the
/// object ends up in front of it.
#[test]
fn separating_works_for_every_kind_of_object() {
    let mut d = doc();
    let mut letter = word(&mut d, "g", (100.0, 200.0));
    letter.effects.contour = outside(2, 4.0);
    let mut shape = star(&mut d);
    shape.effects.contour = Some(ContourEffect { dir: ContourDir::Inside, ..outside(2, 4.0).unwrap() });
    let kids = vec![rect(&mut d, Rect::new(0.0, 0.0, 50.0, 50.0)), rect(&mut d, Rect::new(40.0, 40.0, 90.0, 90.0))];
    let mut group = Object::new(d.new_id(), ObjKind::Group(kids), Affine::IDENTITY, Style::default());
    group.effects.contour = outside(3, 4.0);
    let mut inner = rect(&mut d, Rect::new(400.0, 0.0, 450.0, 50.0));
    inner.effects.contour = outside(1, 4.0);
    let inner_id = inner.id;
    let outer = Object::new(d.new_id(), ObjKind::Group(vec![inner]), Affine::IDENTITY, Style::default());
    let plain = rect(&mut d, Rect::new(500.0, 0.0, 550.0, 50.0));
    let ids = [add(&mut d, letter), add(&mut d, shape), add(&mut d, group), inner_id, add(&mut d, plain)];
    let outer = add(&mut d, outer);

    let sel = contour::separate(&mut d, &ids);
    assert_eq!(sel.len(), 9, "four groups and the five objects");
    let steps = |d: &Document, id: u64| match &d.find(id).unwrap().kind {
        ObjKind::Group(c) => c.len(),
        _ => 0,
    };
    let list: Vec<u64> = d.pages[0].layers[0].objects.iter().map(|o| o.id).collect();
    assert_eq!(list[1], ids[0], "behind the letter");
    assert_eq!(steps(&d, list[0]), 2);
    assert_eq!(list[2], ids[1]);
    assert_eq!(steps(&d, list[3]), 2, "in front of the star");
    assert_eq!(steps(&d, list[4]), 3, "behind the group");
    assert_eq!(list[5], ids[2]);
    let ObjKind::Group(c) = &d.find(outer).unwrap().kind else { panic!() };
    assert_eq!((c.len(), c[1].id), (2, inner_id), "next to the object, in its group");
    assert!(ids.iter().all(|i| d.find(*i).unwrap().effects.contour.is_none()));
}

/// A word inside a group: its contour is separated there, and the next Break Apart leaves its
/// letters in the group.
#[test]
fn a_word_in_a_group_breaks_apart_in_its_place() {
    let mut d = doc();
    let mut w = word(&mut d, "two words", (100.0, 200.0));
    w.effects.contour = outside(2, 4.0);
    let id = w.id;
    let (first, last) = (rect(&mut d, Rect::new(0.0, 0.0, 9.0, 9.0)), rect(&mut d, Rect::new(0.0, 0.0, 9.0, 9.0)));
    let g = Object::new(d.new_id(), ObjKind::Group(vec![first, w, last]), Affine::IDENTITY, Style::default());
    let g = add(&mut d, g);
    let kinds = |d: &Document| {
        let ObjKind::Group(c) = &d.find(g).unwrap().kind else { panic!() };
        c.iter().map(|o| match &o.kind {
            ObjKind::Text(t) => t.content.clone(),
            ObjKind::Group(steps) => format!("{} steps", steps.len()),
            _ => "-".into(),
        }).collect::<Vec<_>>()
    };
    let sel = contour::separate(&mut d, &[id]);
    assert_eq!(kinds(&d), ["-", "2 steps", "two words", "-"]);
    let sel = ops::break_apart(&mut d, &sel[1..]);
    assert_eq!(kinds(&d), ["-", "2 steps", "two", "words", "-"]);
    assert_eq!(sel.len(), 2);
}

/// The word and its contour, both selected after they came apart, and then the outline too: one
/// curve for the word's outline, and nothing for the group, which has no outline of its own.
#[test]
fn a_word_its_contour_and_its_outline() {
    let mut d = doc();
    let mut w = word(&mut d, "Example", (100.0, 200.0));
    w.effects.contour = outside(2, 6.0);
    let id = add(&mut d, w);
    let both = contour::separate(&mut d, &[id]);
    let made = ops::outline_to_object(&mut d, &both);
    let ids: Vec<u64> = d.pages[0].layers[0].objects.iter().map(|o| o.id).collect();
    assert_eq!((made.len(), ids), (1, vec![both[0], id, made[0]]));
    let (word, line) = (d.find(id).unwrap(), d.find(made[0]).unwrap());
    assert!(matches!(&word.kind, ObjKind::Text(t) if t.content == "Example") && word.style.outline.color.is_none());
    assert_eq!(line.style.fill, Fill::Solid(Color::BLACK));
    assert!(near(line.bounds(), word.world_path().bounding_box().inflate(0.25, 0.25), 0.5), "{:?}", line.bounds());
}

/// Convert to Curves keeps the contour, of a text in several colors too (it becomes a group).
#[test]
fn text_made_into_curves_keeps_its_contour() {
    let mut d = doc();
    let mut w = word(&mut d, "Example", (100.0, 200.0));
    w.effects.contour = outside(3, 6.0);
    let (frame, id) = (d.bounds_of(&w), add(&mut d, w));
    let mut two = d.clone();
    if let ObjKind::Text(t) = &mut two.find_mut(id).unwrap().kind {
        t.apply_format(2, 4, |f| f.color = Some(Color::rgb(200, 0, 0)));
    }
    for (d, group) in [(&mut d, false), (&mut two, true)] {
        let sel = ops::convert_to_curves(d, &[id]);
        let o = d.find(sel[0]).unwrap();
        assert_eq!(matches!(o.kind, ObjKind::Group(_)), group);
        assert_eq!(contour_rings(o, o.effects.contour.as_ref().unwrap()).len(), 3);
        assert!(near(d.bounds_of(o), frame, 0.05), "{:?}, not {frame:?}", d.bounds_of(o));
    }
}

/// Clear Transformations gives the contour the distance it had before the object was scaled;
/// a connector stays on the object, not on its contour; a crop leaves an object alone that is
/// inside the crop itself, whatever its contour does.
#[test]
fn what_goes_by_the_object_itself() {
    let mut d = doc();
    let k = contour::growth(Affine::rotate(0.3) * Affine::scale(2.5)).unwrap();
    assert!((k - 2.5).abs() < 1e-9);
    assert_eq!(contour::growth(Affine::scale_non_uniform(3.0, 0.5)), Some(1.0));
    assert_eq!(contour::growth(Affine::scale_non_uniform(3.0, 0.0)), None);

    let mut w = word(&mut d, "Example", (100.0, 200.0));
    w.effects.contour = outside(2, 10.0);
    let (own, id) = (d.own_bounds(&w), add(&mut d, w));
    ops::crop(&mut d, 0, &[id], own.inflate(5.0, 5.0));
    assert!(matches!(d.find(id).unwrap().kind, ObjKind::Text(_)), "not cut into curves");

    use vector_core::object::{ConnectorEnd, ConnectorKind, ConnectorObj};
    let end = |o: Option<u64>| ConnectorEnd { point: Point::ZERO, attached: o.map(|o| (o, Point::new(1.0, 0.5))), dir: None };
    let c = ConnectorObj { kind: ConnectorKind::Straight, start: end(Some(id)), end: end(None), corner_radius: 0.0 };
    let c = Object::new(d.new_id(), ObjKind::Connector(c), Affine::IDENTITY, Style::default());
    let c = add(&mut d, c);
    d.update_connectors();
    let ObjKind::Connector(c) = &d.find(c).unwrap().kind else { panic!() };
    assert!((c.start.point.x - own.x1).abs() < 1e-6, "{:?} on the edge of {own:?}", c.start.point);
}

/// A PowerClip that an older version gave a contour of its own has it there after a move too, not
/// on its frame, also when it is the frame of another one.
#[test]
fn a_contour_of_the_powerclip_itself_stays_on_it() {
    let mut d = doc();
    let mut clip = |frame: Object| Object::new(d.new_id(), ObjKind::PowerClip { frame: Box::new(frame), contents: vec![] }, Affine::IDENTITY, Style::default());
    let frame = Object::new(900, ObjKind::Rect(RectShape { w: 200.0, h: 200.0, radii: [0.0; 4], corner: CornerType::Round }), Affine::translate((100.0, 100.0)), style());
    let mut own = clip(frame);
    own.effects.contour = Some(ContourEffect { dir: ContourDir::Inside, ..outside(3, 8.0).unwrap() });
    let mut outer = clip(own.clone());
    fn frame_of(o: &Object) -> &Object {
        let ObjKind::PowerClip { frame, .. } = &o.kind else { panic!("not a PowerClip") };
        frame
    }
    for o in [&mut own, &mut outer] {
        o.apply_transform(Affine::translate((40.0, 0.0)));
        o.apply_transform(Affine::scale(2.0));
    }
    let has = |o: &Object| o.effects.contour.as_ref().map(|c| c.offset);
    assert_eq!((has(&own), has(frame_of(&own))), (Some(16.0), None));
    assert_eq!((has(&outer), has(frame_of(&outer)), has(frame_of(frame_of(&outer)))), (None, Some(16.0), None));
}
