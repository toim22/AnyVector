//! Extrusions (#184): the vanishing point and the depth, the faces they are drawn with, clicks
//! on them and Break Extrude Group Apart.

use kurbo::{Affine, BezPath, Circle, Point, Rect, Shape, Vec2};
use vector_core::color::Color;
use vector_core::extrude::{self, Face, Paint};
use vector_core::object::{BlendObj, CornerType, EnvelopeEffect, ExtrudeEffect, LensEffect, LensKind, ObjKind, Object, PolygonKind, PolygonShape, RectShape};
use vector_core::path::NodePath;
use vector_core::perspective::{corners, PerspectiveEffect, Projective};
use vector_core::style::{Fill, Outline, Style, Transparency};
use vector_core::text::{CharFormat, TextObj};
use vector_core::{geom, Document};

const BLUE: Color = Color::rgb(30, 90, 200);
const RED: Color = Color::rgb(200, 40, 40);

fn style(c: Color) -> Style {
    Style { fill: Fill::Solid(c), outline: Outline::none(), ..Default::default() }
}

fn rect(d: &mut Document, r: Rect, c: Color) -> Object {
    let k = ObjKind::Rect(RectShape { w: r.width(), h: r.height(), radii: [0.0; 4], corner: CornerType::Round });
    Object::new(d.new_id(), k, Affine::translate((r.x0, r.y0)), style(c))
}

fn curve(d: &mut Document, p: &BezPath, c: Color) -> Object {
    Object::new(d.new_id(), ObjKind::Path(NodePath::from_bez(p)), Affine::IDENTITY, style(c))
}

fn word(d: &mut Document, s: &str, at: (f64, f64)) -> Object {
    let t = TextObj::artistic(s, CharFormat { font: "Arial".into(), size: 60.0, ..Default::default() });
    Object::new(d.new_id(), ObjKind::Text(t), Affine::translate(at), style(BLUE))
}

fn star(d: &mut Document) -> Object {
    let mut bp = BezPath::new();
    for k in 0..10 {
        let (r, a) = (if k % 2 == 0 { 70.0 } else { 27.0 }, k as f64 * std::f64::consts::PI / 5.0);
        let p = Point::new(300.0 + r * a.sin(), 300.0 - r * a.cos());
        if k == 0 { bp.move_to(p) } else { bp.line_to(p) }
    }
    bp.close_path();
    curve(d, &bp, BLUE)
}

/// Two circles that run the same way, as combining them leaves them: a ring with the even-odd rule.
fn ring(d: &mut Document) -> Object {
    let mut p = Circle::new((200.0, 200.0), 70.0).to_path(0.01);
    p.extend(Circle::new((200.0, 200.0), 40.0).to_path(0.01));
    let mut o = curve(d, &p, BLUE);
    o.style.even_odd = true;
    o
}

fn add(d: &mut Document, o: Object) -> u64 {
    let id = o.id;
    d.pages[0].layers[0].objects.push(o);
    id
}

fn extruded(mut o: Object, vp: (f64, f64), depth: f64, kind: u8) -> Object {
    let bb = extrude::base_box(&o).unwrap();
    let mut e = ExtrudeEffect::toward(&o, bb, vp.into());
    e.set_percent(bb, depth);
    e.set_kind(bb, kind);
    o.effects.extrude = Some(e);
    o
}

fn near(a: Point, b: Point) -> bool {
    (a - b).hypot() < 1e-6
}

/// The color of the last of these faces that is painted at a point.
fn color_at(faces: &[Face], p: Point) -> Option<Color> {
    let on = |f: &&Face| f.fill.iter().any(|a| geom::contains(&a.0, p, f.even_odd));
    faces.iter().rev().find(on).map(|f| match f.fill.iter().rev().find(|a| geom::contains(&a.0, p, f.even_odd)).unwrap().1 {
        Paint::Solid(c) => c,
        Paint::Fade([(_, c), _]) => c,
    })
}

/// The depth is how much of the way to the vanishing point the extrusion reaches, and every
/// edge runs toward that point; changing the depth or the type leaves it where it is.
#[test]
fn the_depth_is_a_part_of_the_way_to_the_vanishing_point() {
    let mut d = Document::new(800.0, 600.0);
    let r = Rect::new(100.0, 100.0, 200.0, 150.0);
    let o = rect(&mut d, r, BLUE);
    let vp = Point::new(400.0, 25.0);
    let mut e = ExtrudeEffect::toward(&o, r, vp);
    assert_eq!((e.percent().map(f64::round), e.kind, e.color_mode), (Some(20.0), 0, 0));
    for (kind, reach) in [(0u8, 1.0), (1, 1.0), (2, -1.0), (3, -1.0)] {
        for depth in [20.0, 65.0, 1.0, 99.0] {
            e.set_kind(r, kind);
            e.set_percent(r, depth);
            assert!((e.percent().unwrap() - depth).abs() < 1e-9 && near(e.vanishing_point(r), vp), "type {kind}, depth {depth}: {e:?}");
            // each corner goes that part of its own way
            for p in [r.origin(), Point::new(r.x1, r.y0), Point::new(r.x1, r.y1)] {
                assert!(near(e.far(r) * p, p + (vp - p) * reach * depth / 100.0), "type {kind}, depth {depth}");
            }
        }
    }
    // out of range it stops at the ends
    e.set_percent(r, 500.0);
    assert_eq!(e.percent().map(f64::round), Some(99.0));
    e.set_percent(r, -3.0);
    assert_eq!(e.percent().map(f64::round), Some(1.0));
    // the parallel ones have a far face as large as the object, at the point itself
    e.set_kind(r, 4);
    assert!(e.is_parallel() && e.percent().is_none() && e.slider(r).is_none() && near(e.vanishing_point(r), vp));
    assert!(near(e.far(r) * r.origin(), r.origin() + (vp - r.center())));
    e.set_percent(r, 50.0);
    assert!(near(e.far(r) * r.center(), vp), "no depth to change");
    e.set_kind(r, 5);
    assert!(near(e.far(r) * r.center(), vp) && e.in_front());
    e.set_kind(r, 1);
    assert!(e.percent().map(f64::round) == Some(20.0) && near(e.vanishing_point(r), vp));
}

/// The handles: dropping the vanishing point or the slider somewhere puts it there, in every
/// type and with a rotation too.
#[test]
fn the_handles_go_where_they_are_dragged() {
    let mut d = Document::new(800.0, 600.0);
    let r = Rect::new(100.0, 100.0, 200.0, 150.0);
    let o = rect(&mut d, r, BLUE);
    for kind in 0..6u8 {
        for rotation in [[0.0; 3], [25.0, 0.0, 0.0], [0.0, -40.0, 0.0], [0.0, 0.0, 110.0], [20.0, 35.0, -70.0]] {
            let mut e = ExtrudeEffect::toward(&o, r, Point::new(300.0, 40.0));
            e.set_kind(r, kind);
            e.rotation = rotation;
            let to = Point::new(20.0, 260.0);
            e.set_vanishing_point(r, to);
            assert!(near(e.vanishing_point(r), to), "type {kind}, {rotation:?}: {:?}", e.vanishing_point(r));
            for other in 0..6u8 {
                let mut e = e.clone();
                e.set_kind(r, other);
                assert!(near(e.vanishing_point(r), to), "type {kind} to {other}, {rotation:?}");
            }
            let Some(was) = e.percent() else { continue };
            assert!((e.percent_at(r, e.slider(r).unwrap()).unwrap() - was).abs() < 1e-6);
            let mut deeper = e.clone();
            deeper.set_percent(r, 70.0);
            assert!(near(deeper.vanishing_point(r), to), "type {kind}, {rotation:?}: only the depth changes");
            let at = deeper.slider(r).unwrap();
            e.set_percent(r, e.percent_at(r, at).unwrap());
            assert!((e.percent().unwrap() - 70.0).abs() < 1e-6 && near(e.slider(r).unwrap(), at), "type {kind}, {rotation:?}");
        }
    }
    // on the way from the object to the point, as far as the depth
    let e = ExtrudeEffect::toward(&o, r, Point::new(350.0, 25.0));
    assert!(near(e.slider(r).unwrap(), Point::new(190.0, 105.0)));
    // the point on the object itself: no way to drag the slider along
    let e = ExtrudeEffect::toward(&o, r, r.center());
    assert!(e.percent_at(r, Point::new(0.0, 0.0)).is_none());
    // turned edge-on, a point can only be dragged the other way
    let mut e = ExtrudeEffect::toward(&o, r, Point::new(350.0, 25.0));
    e.rotation = [0.0, 90.0, 0.0];
    e.set_vanishing_point(r, Point::new(500.0, 10.0));
    assert!(e.depth.x.is_finite() && (e.vanishing_point(r).y - 10.0).abs() < 1e-6);
}

/// What versions up to 0.7.1 stored without a size of the far face is placed as they drew it.
#[test]
fn an_extrusion_of_an_older_version_keeps_its_place() {
    let bb = Rect::new(100.0, 100.0, 200.0, 150.0);
    let json = r#"{"depth":[30.0,-18.0],"color":{"r":1,"g":2,"b":3,"a":255},"shade":{"r":0,"g":0,"b":0,"a":255},"steps":24}"#;
    let old: ExtrudeEffect = serde_json::from_str(json).unwrap();
    assert_eq!((old.color_mode, old.scale), (2, None));
    for (kind, size, depth) in [(0u8, 0.7, Some(30.0)), (1, 0.7, Some(30.0)), (2, 1.4, Some(40.0)), (3, 1.4, Some(40.0)), (4, 1.0, None), (5, 1.0, None)] {
        let mut e = ExtrudeEffect { kind, ..old.clone() };
        assert_eq!(e.percent().map(f64::round), depth);
        for rotation in [[0.0; 3], [20.0, -50.0, 130.0]] {
            e.rotation = rotation;
            // the shift as those versions worked it out
            let [rx, ry, rz] = rotation.map(f64::to_radians);
            let v = Affine::rotate(rz) * Point::new(30.0, -18.0);
            let v = Vec2::new(v.x * ry.cos() + 50.0 * ry.sin(), v.y * rx.cos() + 25.0 * rx.sin()) * if e.in_front() { -1.0 } else { 1.0 };
            for p in [bb.origin(), Point::new(170.0, 111.0)] {
                assert!(near(e.far(bb) * p, bb.center() + v + (p - bb.center()) * size), "type {kind}, {rotation:?}");
            }
        }
    }
}

/// Near sides cover far ones, whatever the shape: the notches of a star, the hole of a ring.
#[test]
fn a_side_lies_over_the_ones_behind_it() {
    let mut d = Document::new(800.0, 600.0);
    let light = |e: &mut ExtrudeEffect| e.lights = vec![(0, 100.0)];
    // toward the upper right: the upper edge of the star's left arm runs behind its top arm
    let mut s = extruded(star(&mut d), (420.0, 230.0), 50.0, 0);
    s.effects.extrude.as_mut().map(light);
    let f = extrude::faces(&s);
    assert!(f.front.is_empty() && f.behind.len() == 11, "the back and ten sides: {}", f.behind.len());
    let (left_arm, top_arm) = (color_at(&f.behind, Point::new(262.0, 275.0)).unwrap(), color_at(&f.behind, Point::new(330.0, 240.0)).unwrap());
    assert_ne!(left_arm, top_arm);
    for p in [(330.0, 257.0), (338.0, 256.0), (322.0, 258.0)] {
        assert_eq!(color_at(&f.behind, p.into()), Some(top_arm), "{p:?}");
    }
    // a hole is open at the far end too
    let f = extrude::faces(&extruded(ring(&mut d), (400.0, 60.0), 10.0, 0)).behind;
    assert!(color_at(&f, Point::new(212.0, 191.0)).is_none(), "the page through the hole");
    assert!(color_at(&f, Point::new(172.0, 222.0)).is_some(), "the wall of the hole");
    // and its far wall is behind the outer side of the ring
    let f = extrude::faces(&extruded(ring(&mut d), (400.0, 60.0), 40.0, 0)).behind;
    let on = |i: usize, p: Point| f[i].fill.iter().any(|a| geom::contains(&a.0, p, f[i].even_odd));
    let p = Point::new(285.0, 140.0);
    let over: Vec<usize> = (0..f.len()).filter(|i| f[*i].seam && on(*i, p)).collect();
    assert_eq!(over.len(), 2, "both are there");
    assert!(on(over[1], Point::new(308.0, 124.0)) && !on(over[0], Point::new(308.0, 124.0)), "the outer one last");
    // toward the viewer the order is turned round
    let mut s = extruded(star(&mut d), (420.0, 230.0), 50.0, 1);
    s.effects.extrude.as_mut().map(light);
    let f = extrude::faces(&s);
    assert!(f.behind.is_empty() && f.front.len() == 11 && !f.front[10].seam, "the front face last");
}

/// A curve makes one side as far as it is turned one way, not one for every piece.
#[test]
fn a_smooth_outline_makes_few_sides() {
    let mut d = Document::new(800.0, 600.0);
    let count = |o: &Object| extrude::faces(o).behind.iter().filter(|f| f.seam).count();
    let disc = curve(&mut d, &Circle::new((200.0, 200.0), 70.0).to_path(0.01), BLUE);
    assert_eq!(count(&extruded(disc.clone(), (500.0, 60.0), 20.0, 0)), 2, "the half that is seen and the other one");
    assert_eq!(count(&extruded(disc.clone(), (210.0, 190.0), 20.0, 0)), 1, "all of it turned away");
    let square = rect(&mut d, Rect::new(0.0, 0.0, 50.0, 50.0), BLUE);
    assert_eq!(count(&extruded(square, (500.0, 60.0), 20.0, 0)), 4);
    // the side meets the object and the far face in the same curves as theirs
    let o = extruded(disc, (500.0, 60.0), 20.0, 0);
    let bb = extrude::base_box(&o).unwrap();
    let far = o.effects.extrude.as_ref().unwrap().far(bb);
    for f in extrude::faces(&o).behind.iter().filter(|f| f.seam) {
        for p in f.fill[0].0.segments().flat_map(|s| [0.0, 0.3, 0.7].map(|t| kurbo::ParamCurve::eval(&s, t))) {
            let on = |c: Point, r: f64| ((p - c).hypot() - r).abs();
            // (between them it runs straight along the edges)
            let edge = on(Point::new(200.0, 200.0), 70.0).min(on(far * Point::new(200.0, 200.0), 56.0));
            assert!(edge < 0.03 || f.fill[0].0.segments().any(|s| matches!(s, kurbo::PathSeg::Line(l) if geom::dist_point_segment(p, l.p0, l.p1) < 1e-6)), "{p:?}: {edge}");
        }
    }
}

/// With Use Object Fill the faces have the color of what they belong to: of the object now, of
/// each object of a group, of letters with a color of their own.
#[test]
fn faces_follow_the_fill() {
    let mut d = Document::new(800.0, 600.0);
    let colors = |o: &Object| {
        let mut v: Vec<Color> = extrude::faces(o).behind.iter().flat_map(|f| f.fill.iter().map(|a| if let Paint::Solid(c) = a.1 { c } else { panic!("shaded") })).collect();
        v.dedup();
        v
    };
    let mut r = extruded(rect(&mut d, Rect::new(100.0, 100.0, 200.0, 150.0), BLUE), (400.0, 25.0), 20.0, 0);
    assert_eq!(colors(&r), [BLUE]);
    r.style.fill = Fill::Solid(RED);
    assert_eq!(colors(&r), [RED]);
    // the other choices of the bar keep their own color
    r.effects.extrude.as_mut().unwrap().color_mode = 1;
    assert_eq!(colors(&r), [BLUE], "the solid color it started with");
    // under a light the sides are shades of the fill, and light ones with Drape Fills
    let e = r.effects.extrude.as_mut().unwrap();
    (e.color_mode, e.lights) = (0, vec![(0, 100.0)]);
    let darkest = |o: &Object| extrude::faces(o).behind.iter().filter(|f| f.seam).map(|f| if let Paint::Solid(c) = f.fill[0].1 { c.r } else { panic!("one shade a side") }).min().unwrap();
    let plain = darkest(&r);
    r.effects.extrude.as_mut().unwrap().drape = true;
    assert!(plain < 130 && darkest(&r) > 160, "{plain} {}", darkest(&r));
    // a group: its objects toward one point, each in its own color
    let kids = vec![rect(&mut d, Rect::new(0.0, 0.0, 50.0, 50.0), BLUE), rect(&mut d, Rect::new(100.0, 0.0, 150.0, 50.0), RED)];
    let g = extruded(Object::new(d.new_id(), ObjKind::Group(kids), Affine::IDENTITY, Style::default()), (75.0, -200.0), 50.0, 0);
    let f = extrude::faces(&g).behind;
    assert_eq!((color_at(&f, Point::new(30.0, -20.0)), color_at(&f, Point::new(120.0, -20.0))), (Some(BLUE), Some(RED)));
    let bb = Rect::new(0.0, 0.0, 150.0, 50.0);
    assert_eq!(extrude::base_box(&g), Some(bb));
    assert!(near(g.effects.extrude.as_ref().unwrap().vanishing_point(bb), Point::new(75.0, -200.0)));
    // letters
    let mut t = word(&mut d, "II", (100.0, 300.0));
    let ObjKind::Text(x) = &mut t.kind else { unreachable!() };
    x.apply_format(1, 2, |f| f.color = Some(RED));
    let t = extruded(t, (120.0, 100.0), 50.0, 0);
    let c = colors(&t);
    assert!(c.contains(&BLUE) && c.contains(&RED), "{c:?}");
}

/// The faces of a blend lie over each other as its objects do, whichever end is on top.
#[test]
fn a_blend_is_extruded_in_its_stacking_order() {
    let mut d = Document::new(800.0, 600.0);
    let (start, end) = (rect(&mut d, Rect::new(100.0, 100.0, 160.0, 160.0), BLUE), rect(&mut d, Rect::new(140.0, 100.0, 200.0, 160.0), RED));
    for (start_on_top, top) in [(false, RED), (true, BLUE)] {
        let b = BlendObj { start: Box::new(start.clone()), end: Box::new(end.clone()), steps: 3, start_on_top, ..Default::default() };
        let o = extruded(Object::new(d.new_id(), ObjKind::Blend(b), Affine::IDENTITY, Style::default()), (150.0, 400.0), 20.0, 1);
        let both = o.effects.extrude.as_ref().unwrap().far(extrude::base_box(&o).unwrap()) * Point::new(150.0, 130.0);
        assert_eq!(color_at(&extrude::faces(&o).front, both), Some(top), "start on top: {start_on_top}");
    }
}

/// A click on a side is on the object, and what is drawn is inside the box that is drawn again.
#[test]
fn the_extrusion_is_part_of_the_object() {
    let mut d = Document::new(800.0, 600.0);
    for kind in 0..6u8 {
        let o = extruded(rect(&mut d, Rect::new(300.0, 300.0, 400.0, 350.0), BLUE), (420.0, 230.0), 60.0, kind);
        let f = extrude::faces(&o);
        let all = f.behind.iter().chain(&f.front).flat_map(|f| f.fill.iter().map(|a| a.0.bounding_box())).reduce(|a, b| a.union(b)).unwrap();
        assert!(o.visual_bounds().contains_rect(all), "type {kind}: {:?} {all:?}", o.visual_bounds());
        let e = o.effects.extrude.as_ref().unwrap();
        // halfway along the edge that starts at the corner toward the vanishing point
        let corner = if matches!(kind, 2 | 3) { Point::new(303.0, 346.0) } else { Point::new(397.0, 304.0) };
        let on = corner + (e.far(o.bounds()) * corner - corner) * 0.8;
        assert!(!d.hit_body(&o, on, 1.0, true) && d.hit_object(&o, on, 1.0, true), "type {kind}: {on:?}");
        assert!(!d.hit_object(&o, Point::new(300.0, 230.0), 1.0, true));
    }
}

/// None of these is drawn: on a lens, and what an older version stored for a group without
/// drawing it.
#[test]
fn an_extrusion_that_is_not_drawn_is_no_extrusion() {
    let mut d = Document::new(800.0, 600.0);
    let mut o = extruded(rect(&mut d, Rect::new(0.0, 0.0, 50.0, 50.0), BLUE), (120.0, -40.0), 60.0, 0);
    assert!(extrude::separable(&o));
    o.effects.lens = Some(LensEffect::new(LensKind::Invert));
    assert!(extrude::drawn(&o).is_none() && !extrude::separable(&o) && extrude::faces(&o).behind.is_empty());
    let kids = vec![rect(&mut d, Rect::new(0.0, 0.0, 50.0, 50.0), BLUE)];
    let mut g = Object::new(d.new_id(), ObjKind::Group(kids), Affine::IDENTITY, Style::default());
    g.effects.extrude = Some(ExtrudeEffect::default());
    assert!(extrude::drawn(&g).is_none() && extrude::reach(&g).is_none());
    assert!(!extrude::hit(&g, Point::new(55.0, -5.0), 1.0));
}

fn children(o: &Object) -> &[Object] {
    let ObjKind::Group(c) = &o.kind else { panic!("not a group") };
    c
}

/// Break Extrude Group Apart: the faces that are seen, as curves right behind the object, or in
/// front of it; the object stays what it was.
#[test]
fn breaking_apart_makes_curves_of_the_faces() {
    let mut d = Document::new(800.0, 600.0);
    let below = rect(&mut d, Rect::new(0.0, 0.0, 10.0, 10.0), RED);
    let below = add(&mut d, below);
    let mut r = extruded(rect(&mut d, Rect::new(100.0, 100.0, 200.0, 150.0), BLUE), (400.0, 25.0), 20.0, 0);
    r.style.outline = Outline { color: Some(RED), width: 1.5, ..Default::default() };
    r.style.transparency = Transparency::Uniform(30.0);
    let id = add(&mut d, r.clone());
    let out = extrude::separate(&mut d, &[id]);
    assert_eq!((out.len(), out[1]), (2, id));
    let order: Vec<u64> = d.pages[0].layers[0].objects.iter().map(|o| o.id).collect();
    assert_eq!(order, [below, out[0], id]);
    let (o, g) = (d.find(id).unwrap(), d.find(out[0]).unwrap());
    assert!(o.effects.extrude.is_none() && o.style == r.style && matches!(o.kind, ObjKind::Rect(_)));
    assert_eq!(g.style.transparency, r.style.transparency);
    let sides = children(g);
    assert_eq!(sides.len(), 2, "the two sides that are seen");
    for s in sides {
        assert!(matches!(s.kind, ObjKind::Path(_)) && s.style.fill == Fill::Solid(BLUE));
        assert_eq!((s.style.outline.color, s.style.outline.width), (Some(RED), 1.5));
    }
    // the top side: from the object's upper edge a fifth of the way to the point
    let bb = sides.iter().map(|s| s.bounds()).find(|b| b.y1 < 100.1).expect("the top side");
    assert!((bb.y0 - 85.0).abs() < 1e-6 && (bb.x0 - 100.0).abs() < 1e-6 && (bb.x1 - 240.0).abs() < 1e-6, "{bb:?}");
    // toward the viewer: in front of the object, with the front face on top
    let r = extruded(rect(&mut d, Rect::new(100.0, 300.0, 200.0, 350.0), BLUE), (400.0, 225.0), 20.0, 1);
    let id = add(&mut d, r);
    let out = extrude::separate(&mut d, &[id]);
    assert_eq!((out.len(), out[0]), (2, id));
    let g = d.find(out[1]).unwrap();
    assert_eq!(children(g).len(), 3);
    assert!(((children(g)[2].bounds().width() - 80.0).abs()) < 1e-6);
    // nothing to see inside an open object may get lost
    let mut r = extruded(rect(&mut d, Rect::new(100.0, 300.0, 200.0, 350.0), BLUE), (400.0, 225.0), 20.0, 0);
    r.style.fill = Fill::None;
    let id = add(&mut d, r);
    let out = extrude::separate(&mut d, &[id]);
    assert_eq!(children(d.find(out[0]).unwrap()).len(), 5, "the back and all four sides");
    // an object without an extrusion is left alone
    assert_eq!(extrude::separate(&mut d, &[below]), [below]);
}

/// The outline in straight lines: whether a point is inside is certain then (kurbo is up to half
/// a point off beside a curve that is nearly a parabola).
fn straight(p: &BezPath) -> BezPath {
    let mut out = BezPath::new();
    kurbo::flatten(p, 0.01, |e| out.push(e));
    out
}

/// The areas an object fills, with their rule.
fn areas(o: &Object, out: &mut Vec<(BezPath, bool)>) {
    match &o.kind {
        ObjKind::Group(c) => c.iter().for_each(|x| areas(x, out)),
        _ => out.push((straight(&o.world_path()), o.style.even_odd && !matches!(o.kind, ObjKind::Text(_)))),
    }
}

fn complex_star(d: &mut Document, sides: u32, sharpness: f64, even_odd: bool) -> Object {
    let k = ObjKind::Polygon(PolygonShape { w: 100.0, h: 100.0, sides, kind: PolygonKind::ComplexStar, sharpness, nodes: Default::default() });
    let mut o = Object::new(d.new_id(), k, Affine::translate((100.0, 100.0)), style(BLUE));
    o.style.even_odd = even_odd;
    o
}

/// Where an outline crosses itself, or two shapes in one curve lie over each other, the outside
/// changes sides along a line, and a part of its face is seen: all that shows of the extrusion
/// still does when it is broken apart, and what nothing shows is left out.
#[test]
fn outlines_that_cross_themselves_break_apart_whole() {
    let mut d = Document::new(800.0, 600.0);
    let two = |d: &mut Document, even_odd: bool| {
        let mut p = Rect::new(100.0, 100.0, 160.0, 160.0).to_path(0.1);
        p.extend(Rect::new(130.0, 80.0, 220.0, 145.0).to_path(0.1));
        let mut o = curve(d, &p, BLUE);
        o.style.even_odd = even_odd;
        o
    };
    let drawn = |d: &mut Document, svg: &str| curve(d, &BezPath::from_svg(svg).unwrap(), BLUE);
    let shapes = [
        ("7 points", complex_star(&mut d, 7, 3.0, true)),
        ("9 points", complex_star(&mut d, 9, 2.0, false)),
        ("overlapping", two(&mut d, true)),
        ("overlapping, filled", two(&mut d, false)),
        ("a loop", drawn(&mut d, "M100,100 C260,220 40,220 200,100 Z")),
        ("a bow tie", drawn(&mut d, "M100,100 L200,180 L200,100 L100,180 Z")),
        ("text", word(&mut d, "Bow&", (100.0, 160.0))),
    ];
    for (name, o) in shapes {
        for (kind, by) in [(0, (200.0, -150.0)), (0, (-160.0, 90.0)), (2, (200.0, -150.0)), (2, (30.0, 250.0))] {
            let c = extrude::base_box(&o).unwrap().center();
            let mut o = extruded(o.clone(), (c.x + by.0, c.y + by.1), 40.0, kind);
            o.id = d.new_id();
            let mut own = vec![];
            areas(&o, &mut own);
            let before: Vec<(BezPath, bool)> = extrude::faces(&o).behind.iter().flat_map(|f| f.fill.iter().map(|a| (straight(&a.0), f.even_odd))).collect();
            let bb = extrude::reach(&o).unwrap();
            let id = add(&mut d, o);
            let out = extrude::separate(&mut d, &[id]);
            let mut after = vec![];
            areas(d.find(out[0]).unwrap(), &mut after);
            assert!(name != "text" || after.len() < before.len() * 2 / 3, "{name} {kind}: {} of {}", after.len(), before.len());
            let (mut shown, mut bare) = (0, 0);
            for p in (0..4900).map(|i| Point::new(bb.x0 + bb.width() * ((i % 70) as f64 + 0.37) / 70.0, bb.y0 + bb.height() * ((i / 70) as f64 + 0.61) / 70.0)) {
                let in_one = |list: &[(BezPath, bool)]| list.iter().any(|a| geom::contains(&a.0, p, a.1));
                if in_one(&before) && !in_one(&own) {
                    shown += 1;
                    bare += !in_one(&after) as usize;
                }
            }
            assert!(shown > 300 && bare == 0, "{name} {kind} {by:?}: {bare} of {shown} places are bare");
        }
    }
}

/// A side in several shades is a group of them, and a bevel goes in front.
#[test]
fn shaded_sides_and_bevels_break_apart_too() {
    let mut d = Document::new(800.0, 600.0);
    let disc = curve(&mut d, &Circle::new((200.0, 200.0), 70.0).to_path(0.01), BLUE);
    let mut o = extruded(disc, (500.0, 60.0), 20.0, 0);
    let e = o.effects.extrude.as_mut().unwrap();
    (e.color_mode, e.bevel) = (2, Some((8.0, 45.0)));
    let id = add(&mut d, o);
    let out = extrude::separate(&mut d, &[id]);
    assert_eq!((out.len(), out[1]), (3, id), "behind, the object, in front");
    let sides = children(d.find(out[0]).unwrap());
    assert_eq!(sides.len(), 1);
    let shades = children(&sides[0]);
    assert!(shades.len() > 8 && shades.iter().all(|s| matches!(s.style.fill, Fill::Gradient(_))), "{}", shades.len());
    let bevel = children(d.find(out[2]).unwrap());
    let (b, inner) = (bevel[0].bounds(), Rect::new(130.0, 130.0, 270.0, 270.0));
    assert!((b.x0 - inner.x0).abs() < 0.1 && (b.y1 - inner.y1).abs() < 0.1, "{b:?}");
}

/// The light half of a bevel is what its rim has on the upper left, no more: a thin rim, whose
/// two outlines run beside each other, gets no spikes from being cut.
#[test]
fn the_light_half_of_a_bevel_is_a_part_of_its_rim() {
    let mut d = Document::new(800.0, 600.0);
    for font in ["Arial", "Comic Sans MS", "Segoe Script"] {
        for (s, turn) in [("Bag", 0.0), ("Bag", 0.3), ("quick brown fox", 0.3)] {
            for depth in [0.1, 0.5, 2.0, 9.0] {
                let mut o = word(&mut d, s, (40.0, 350.0));
                let ObjKind::Text(t) = &mut o.kind else { unreachable!() };
                t.apply_format(0, s.len(), |f| (f.font, f.size) = (font.into(), 64.0));
                o.transform *= Affine::rotate(turn);
                let bb = extrude::base_box(&o).unwrap();
                o.effects.extrude = Some(ExtrudeEffect { bevel: Some((depth, 45.0)), ..ExtrudeEffect::toward(&o, bb, bb.center()) });
                let f = extrude::faces(&o).front;
                let [(rim, _), (light, _)] = &f[0].fill[..] else { panic!("the rim and its light half") };
                assert!(rim.bounding_box().inflate(0.01, 0.01).contains_rect(light.bounding_box()), "{font} {s} {turn} {depth}: {:?} {:?}", rim.bounding_box(), light.bounding_box());
                if depth != 2.0 {
                    continue;
                }
                let (from, way) = (Point::new(bb.x1 + 1.0, bb.y0 - 1.0), Vec2::new(-bb.width() - 2.0, bb.height() + 2.0));
                for p in (0..600).map(|i| Point::new(bb.x0 + bb.width() * (i % 30) as f64 / 29.0, bb.y0 + bb.height() * (i / 30) as f64 / 19.0)) {
                    let on = way.cross(p - from) / way.hypot();
                    let want = on > 0.0 && geom::contains(rim, p, true);
                    assert!(on.abs() < 0.01 || geom::contains(light, p, true) == want, "{font} {s} {turn}: {p:?}");
                }
            }
        }
    }
}

/// A PowerClip's extrusion is its frame's: it goes behind the PowerClip, or in front of it, and
/// comes from there again. Text, a perspective and an envelope are broken apart as drawn.
#[test]
fn every_kind_of_object_breaks_apart_as_it_is_drawn() {
    let mut d = Document::new(800.0, 600.0);
    let frame = rect(&mut d, Rect::new(100.0, 100.0, 200.0, 150.0), BLUE);
    let inside = rect(&mut d, Rect::new(120.0, 110.0, 150.0, 130.0), RED);
    let mut pc = Object::new(d.new_id(), ObjKind::PowerClip { frame: Box::new(frame.clone()), contents: vec![inside] }, Affine::IDENTITY, Style::default());
    let e = extruded(frame, (400.0, 25.0), 20.0, 0).effects.extrude;
    pc.edit_shown(|o| o.effects.extrude = e.clone());
    let ObjKind::PowerClip { frame, .. } = &pc.kind else { unreachable!() };
    assert!(frame.effects.extrude.is_some() && pc.effects.extrude.is_none());
    assert!(extrude::separable(&pc) && extrude::hit(&pc, Point::new(220.0, 100.0), 1.0));
    let id = add(&mut d, pc);
    let out = extrude::separate(&mut d, &[id]);
    assert_eq!((out.len(), out[1]), (2, id));
    assert!(!extrude::separable(d.find(id).unwrap()));
    // text and warped shapes
    let mut warped = rect(&mut d, Rect::new(100.0, 100.0, 200.0, 150.0), BLUE);
    warped.effects.envelope = Some(EnvelopeEffect { handles: { let mut h = [Vec2::ZERO; 8]; h[1] = Vec2::new(0.0, -0.5); h }, ..Default::default() });
    let mut seen_far = rect(&mut d, Rect::new(100.0, 100.0, 200.0, 150.0), BLUE);
    let from = corners(Rect::new(100.0, 100.0, 200.0, 150.0));
    let map = Projective::between(from, [Point::new(100.0, 100.0), Point::new(200.0, 120.0), Point::new(200.0, 140.0), Point::new(100.0, 150.0)]).unwrap();
    seen_far.effects.perspective = Some(Box::new(PerspectiveEffect { from, map }));
    for (n, o) in [word(&mut d, "Boat", (100.0, 200.0)), warped, seen_far].into_iter().enumerate() {
        let shape = o.world_path();
        assert_eq!(extrude::base_box(&o), Some(shape.bounding_box()), "{n}: round what is drawn");
        let o = extruded(o, (600.0, -100.0), 20.0, 0);
        let want: Rect = extrude::faces(&o).behind.iter().filter(|f| f.seam).map(|f| f.fill[0].0.bounding_box()).reduce(|a, b| a.union(b)).unwrap();
        let id = add(&mut d, o);
        let out = extrude::separate(&mut d, &[id]);
        let got = d.find(out[0]).unwrap().bounds();
        assert!((got.x1 - want.x1).abs() < 0.1 && (got.y0 - want.y0).abs() < 0.1, "{n}: {got:?} {want:?}");
        assert!(d.find(id).unwrap().effects.extrude.is_none());
    }
}
