//! Letters changed one by one (#187): shifted, turned, in small capitals; what the caret, clicks,
//! Break Apart and Convert to Curves make of them.

use kurbo::{Affine, BezPath, Point, Rect, Shape};
use vector_core::path::NodePath;
use vector_core::text::{self as vt, CharFormat, TextLayout, TextObj, TextOnPath};
use vector_core::{ops, Document, ObjKind, Object, Style};

fn abc() -> TextObj {
    TextObj::artistic("ABC", CharFormat { size: 100.0, ..Default::default() })
}

/// The box of character `ci` as drawn.
fn ink(l: &TextLayout, ci: usize) -> Rect {
    let mut p = BezPath::new();
    l.glyphs.iter().filter(|g| g.char_index == ci).for_each(|g| p.extend((g.transform * (*g.path).clone()).elements().iter().copied()));
    p.bounding_box()
}

fn near(a: Rect, b: Rect) -> bool {
    [(a.x0, b.x0), (a.y0, b.y0), (a.x1, b.x1), (a.y1, b.y1)].iter().all(|(p, q)| (p - q).abs() < 0.01)
}

#[test]
fn a_letter_moves_without_the_others() {
    let plain = vt::layout(&abc());
    let mut t = abc();
    t.apply_format(1, 2, |f| {
        f.char_shift = 10.0;
        f.baseline_shift = 25.0;
    });
    let l = vt::layout(&t);
    assert!(near(ink(&l, 0), ink(&plain, 0)) && near(ink(&l, 2), ink(&plain, 2)), "A and C stay");
    assert!(near(ink(&l, 1), ink(&plain, 1) + kurbo::Vec2::new(10.0, -25.0)), "{:?} {:?}", ink(&l, 1), ink(&plain, 1));
    assert_eq!(l.carets, plain.carets, "the pen goes on as if B were in its place");
    assert!((l.bounds.x1 - plain.bounds.x1).abs() < 0.01, "C is still the last letter");
}

/// Kerned letters too: moving one kept neither its place nor that of the letters after it.
#[test]
fn a_moved_letter_keeps_its_kerning() {
    let t = TextObj::artistic("AVATo", CharFormat { size: 100.0, ..Default::default() });
    let plain = vt::layout(&t);
    let alone = vt::layout(&TextObj::artistic("A", t.format.clone())).carets[1].0;
    if plain.carets[1].0 > alone - 1.0 {
        return; // a font without kerning
    }
    for moved in 0..5 {
        let mut t = t.clone();
        t.apply_format(moved, moved + 1, |f| (f.char_shift, f.baseline_shift) = (10.0, 25.0));
        let l = vt::layout(&t);
        for i in 0..5 {
            let to = if i == moved { kurbo::Vec2::new(10.0, -25.0) } else { kurbo::Vec2::ZERO };
            assert!(near(ink(&l, i), ink(&plain, i) + to), "{moved} moved: {i} is at {:?}, not {:?}", ink(&l, i), ink(&plain, i) + to);
        }
        assert_eq!(l.carets, plain.carets);
    }
}

/// A letter that is part of a ligature comes off it when it is moved.
#[test]
fn a_letter_moved_leaves_its_ligature() {
    let one_glyph = |f: &CharFormat| vt::layout(&TextObj::artistic("fi", f.clone())).glyphs.len() == 1;
    let names = ["Calibri", "Gabriola", "Constantia", "DejaVu Sans", "Liberation Serif", "Noto Sans", "Noto Serif"];
    let Some(format) = names.map(|n| CharFormat { font: n.into(), size: 100.0, ..Default::default() }).into_iter().find(one_glyph) else { return };
    let mut t = TextObj::artistic("fin", format.clone());
    let plain = vt::layout(&t);
    t.apply_format(1, 2, |f| f.baseline_shift = 40.0);
    let l = vt::layout(&t);
    let f = vt::layout(&TextObj::artistic("f", format.clone()));
    assert!(near(ink(&l, 0), ink(&f, 0)), "{:?} {:?}", ink(&l, 0), ink(&f, 0));
    let i = vt::layout(&TextObj::artistic("i", format));
    assert!((ink(&l, 1).y0 - (ink(&i, 0).y0 - 40.0)).abs() < 0.01 && (ink(&l, 1).height() - ink(&i, 0).height()).abs() < 0.01);
    // moved together, they stay one
    t.apply_format(0, 1, |f| f.baseline_shift = 40.0);
    let both = vt::layout(&t);
    assert!(near(ink(&both, 0), ink(&plain, 0) + kurbo::Vec2::new(0.0, -40.0)));
    assert!(near(ink(&both, 2), ink(&plain, 2)));
}

#[test]
fn a_letter_turns_about_its_start_on_the_baseline() {
    let plain = vt::layout(&abc());
    let mut t = abc();
    t.apply_format(1, 2, |f| f.char_angle = 90.0);
    let l = vt::layout(&t);
    let pen = Point::new(plain.carets[1].0, plain.carets[1].1);
    // counterclockwise: what was right of the start is now above it
    let (was, is) = (ink(&plain, 1), ink(&l, 1));
    let want = Rect::new(pen.x + was.y0 - pen.y, pen.y - (was.x1 - pen.x), pen.x + was.y1 - pen.y, pen.y - (was.x0 - pen.x));
    assert!(near(is, want), "{is:?}, not {want:?}");
    assert!(near(ink(&l, 2), ink(&plain, 2)), "C stays");
}

#[test]
fn drawings_from_before_look_the_same() {
    let mut t = abc();
    t.apply_format(1, 2, |f| f.baseline_shift = 5.0);
    let now = serde_json::to_value(&t).unwrap();
    // the same text as an older version wrote it
    let mut old = now.clone();
    let strip = |f: &mut serde_json::Value| ["char_shift", "char_angle", "small_caps"].iter().for_each(|k| drop(f.as_object_mut().unwrap().remove(*k).expect(k)));
    strip(&mut old["format"]);
    old["spans"].as_array_mut().unwrap().iter_mut().for_each(|s| strip(&mut s["format"]));
    let old: TextObj = serde_json::from_value(old).unwrap();
    assert_eq!(old, t);
    // and what is set comes back
    t.apply_format(2, 3, |f| (f.char_shift, f.char_angle, f.small_caps) = (3.5, -12.0, true));
    assert_eq!(serde_json::from_value::<TextObj>(serde_json::to_value(&t).unwrap()).unwrap(), t);
}

#[test]
fn the_caret_and_clicks_follow_a_moved_letter() {
    let plain = vt::layout(&abc());
    let mut t = abc();
    // B up and to the right, turned a quarter to the left
    t.apply_format(1, 2, |f| (f.char_shift, f.baseline_shift, f.char_angle) = (300.0, 200.0, 90.0));
    let l = vt::layout(&t);
    let (start, way) = l.shown[1];
    assert!((start - Point::new(plain.carets[1].0 + 300.0, -200.0)).hypot() < 1e-6, "{start:?}");
    assert!((way + std::f64::consts::FRAC_PI_2).abs() < 1e-9, "it runs up: {way}");
    // the letter's first half is its lower one now
    let b = ink(&l, 1);
    assert_eq!(l.hit(Point::new(b.center().x, b.y1 - 5.0)), 1);
    assert_eq!(l.hit(Point::new(b.center().x, b.y0 + 5.0)), 2);
    // the others as before
    let c = ink(&l, 2);
    assert_eq!(l.hit(Point::new(c.x0 + 2.0, -30.0)), 2);
    assert_eq!(l.hit(Point::new(c.x1 - 2.0, -30.0)), 3);
    // the caret at the end is after the last letter, wherever it is
    t.apply_format(2, 3, |f| f.char_shift = 40.0);
    let l = vt::layout(&t);
    assert!((l.shown[3].0.x - (plain.carets[3].0 + 40.0)).abs() < 1e-6, "{:?}", l.shown[3]);
}

#[test]
fn letters_on_a_path_start_where_they_are_drawn() {
    // straight down from (50, 20)
    let mut bp = BezPath::new();
    bp.move_to((50.0, 20.0));
    bp.line_to((50.0, 420.0));
    let mut t = abc();
    t.on_path = Some(TextOnPath { path: NodePath::from_bez(&bp), offset: 0.0, distance: 0.0, flip: false });
    let l = vt::layout(&t);
    let straight = vt::layout(&abc());
    for i in 0..3 {
        let (p, way) = l.shown[i];
        assert!((p - Point::new(50.0, 20.0 + straight.carets[i].0)).hypot() < 0.01, "{i}: {p:?}");
        assert!((way - std::f64::consts::FRAC_PI_2).abs() < 1e-6, "{i}: {way}");
        // its left half gives the caret before it
        let c = ink(&l, i).center();
        assert_eq!(l.hit(Point::new(c.x, p.y + 4.0)), i);
    }
    // a shifted letter slides along the path
    t.apply_format(2, 3, |f| f.char_shift = 30.0);
    let m = vt::layout(&t);
    assert!(near(ink(&m, 2), ink(&l, 2) + kurbo::Vec2::new(0.0, 30.0)));
    assert!((m.shown[2].0 - l.shown[2].0 - kurbo::Vec2::new(0.0, 30.0)).hypot() < 0.01);
}

#[test]
fn small_capitals_are_smaller_capitals() {
    let mut t = TextObj::artistic("Ab1", CharFormat { size: 100.0, small_caps: true, ..Default::default() });
    let l = vt::layout(&t);
    let caps = vt::layout(&TextObj::artistic("AB1", CharFormat { size: 100.0, ..Default::default() }));
    let small = vt::layout(&TextObj::artistic("B", CharFormat { size: 100.0 * vt::SMALL_CAPS, ..Default::default() }));
    assert!((ink(&l, 0).height() - ink(&caps, 0).height()).abs() < 0.01, "a capital stays as it is");
    assert!((ink(&l, 1).height() - ink(&small, 0).height()).abs() < 0.01, "{} {}", ink(&l, 1).height(), ink(&small, 0).height());
    assert!((ink(&l, 2).height() - ink(&caps, 2).height()).abs() < 0.01, "a digit too");
    // the line is as high as with the font size
    assert_eq!((l.lines[0].ascent, l.lines[0].descent), (caps.lines[0].ascent, caps.lines[0].descent));
    // All Caps wins, and a letter without a capital of its own stays
    t.format.caps = true;
    assert_eq!(vt::layout(&t).to_path(), caps.to_path());
    assert_eq!(CharFormat { caps: true, ..Default::default() }.shown('ß'), ('ß', 1.0));
}

#[test]
fn another_size_keeps_the_shifts_in_proportion() {
    let mut f = CharFormat { size: 10.0, char_shift: 2.0, baseline_shift: -1.0, char_angle: 15.0, ..Default::default() };
    f.resize(30.0);
    assert_eq!((f.size, f.char_shift, f.baseline_shift, f.char_angle), (30.0, 6.0, -3.0, 15.0));
}

#[test]
fn break_apart_and_curves_keep_the_letters_where_they_are() {
    let mut t = abc();
    t.apply_format(1, 2, |f| (f.char_shift, f.baseline_shift, f.char_angle) = (12.0, 30.0, -25.0));
    let whole = vt::layout(&t);
    let mut doc = Document::new(600.0, 400.0);
    let src = Object::new(doc.new_id(), ObjKind::Text(t.clone()), Affine::translate((40.0, 200.0)), Style::text_default());
    let pieces = ops::break_text(&mut doc, &src, &t).unwrap();
    assert_eq!(pieces.len(), 3);
    for (i, p) in pieces.iter().enumerate() {
        let ObjKind::Text(one) = &p.kind else { panic!() };
        let is = p.transform.transform_rect_bbox(ink(&vt::layout(one), 0));
        assert!(near(is, ink(&whole, i) + kurbo::Vec2::new(40.0, 200.0)), "{i}: {is:?}");
    }
    let id = src.id;
    doc.pages[0].layers[0].objects = vec![src];
    ops::convert_to_curves(&mut doc, &[id]);
    let o = doc.find(id).unwrap();
    assert!(matches!(o.kind, ObjKind::Path(_)));
    let want = whole.to_path().bounding_box() + kurbo::Vec2::new(40.0, 200.0);
    assert!(near(o.world_path().bounding_box(), want));
}
