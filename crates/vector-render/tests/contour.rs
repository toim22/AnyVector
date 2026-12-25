//! Contours as they are drawn (#183): no spikes, round words, stars and wedges, and inside
//! contours on text. The pictures are in target/visual/contour_*.png.

use kurbo::{Affine, BezPath, ParamCurve, Point, Rect, Shape};
use vector_core::color::Color;
use vector_core::geom::distance_to_outline;
use vector_core::object::{contour_rings, ContourDir, ContourEffect, ObjKind, Object};
use vector_core::path::NodePath;
use vector_core::style::{Fill, Gradient, OutlinePosition, Style};
use vector_core::text::{CharFormat, TextObj};
use vector_core::{ops, Document};

fn save(pm: &tiny_skia::Pixmap, name: &str) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/visual");
    std::fs::create_dir_all(&dir).unwrap();
    pm.save_png(dir.join(name)).unwrap();
}

fn render(doc: &Document) -> tiny_skia::Pixmap {
    vector_render::render_page_image(doc, 0, 96.0, Some(Color::WHITE), None, true).unwrap()
}

fn style() -> Style {
    let mut st = Style::default();
    st.fill = Fill::Solid(Color::rgb(0x20, 0x60, 0xc0));
    st
}

fn word(doc: &mut Document, s: &str, font: &str, size: f64, at: (f64, f64)) -> Object {
    let t = TextObj::artistic(s, CharFormat { font: font.into(), size, ..Default::default() });
    Object::new(doc.new_id(), ObjKind::Text(t), Affine::translate(at), style())
}

fn curve(doc: &mut Document, pts: &[(f64, f64)]) -> Object {
    let mut bp = BezPath::new();
    bp.move_to(pts[0]);
    pts[1..].iter().for_each(|p| bp.line_to(*p));
    bp.close_path();
    Object::new(doc.new_id(), ObjKind::Path(NodePath::from_bez(&bp)), Affine::IDENTITY, style())
}

fn star(doc: &mut Document, points: usize, r0: f64, r1: f64, c: (f64, f64)) -> Object {
    let pts: Vec<(f64, f64)> = (0..points * 2)
        .map(|k| {
            let (r, a) = (if k % 2 == 0 { r0 } else { r1 }, k as f64 * std::f64::consts::PI / points as f64);
            (c.0 + r * a.sin(), c.1 - r * a.cos())
        })
        .collect();
    curve(doc, &pts)
}

fn outside(steps: u32, offset: f64) -> ContourEffect {
    ContourEffect { dir: ContourDir::Outside, steps, offset, end_fill: Color::rgb(255, 230, 200), ..Default::default() }
}

/// Every point of each step is as far from the object as the step's distance, and no farther
/// than the miter limit allows; a round corner is at the distance itself.
fn check(what: &str, o: &Object, c: &ContourEffect) {
    let base = o.world_path();
    let limit = o.style.outline.miter_limit;
    let rings = contour_rings(o, c);
    assert_eq!(rings.len(), c.steps as usize, "{what}");
    for (k, (p, _, _)) in rings.iter().rev().enumerate() {
        let d = c.offset * (k + 1) as f64;
        let most = d * if c.corner == 1 { 1.0 } else { limit };
        for s in p.segments() {
            for i in 0..=8 {
                let q = s.eval(i as f64 / 8.0);
                let far = distance_to_outline(&base, q);
                assert!(far < most + 0.15, "{what}, step {}: a spike at {q:?}, {far:.1} from the outline (the limit is {most:.1})", k + 1);
                assert!(far > d - 0.15, "{what}, step {}: too near at {q:?}, {far:.1} instead of {d:.1}", k + 1);
            }
        }
    }
}

/// The reporter's word: four steps of 7 mm round 50 mm letters. The corners inside the letters
/// came out on the other side as long spikes.
#[test]
fn words_have_no_spikes() {
    let mut doc = Document::new(760.0, 2100.0);
    for (i, font) in ["Arial", "Times New Roman", "Impact", "Segoe Script", "Consolas"].into_iter().enumerate() {
        let mut o = word(&mut doc, "Example", font, 141.7, (100.0, 260.0 + 420.0 * i as f64));
        for corner in [1, 0] {
            let c = ContourEffect { corner, ..outside(4, 19.84) };
            check(font, &o, &c);
            o.effects.contour = Some(c);
        }
        doc.pages[0].layers[0].objects.push(o);
    }
    save(&render(&doc), "contour_words.png");
}

/// Stars, thin wedges and a narrow slit, far out: their corners are sharper than the limit.
#[test]
fn stars_and_wedges_have_no_spikes() {
    let mut doc = Document::new(1500.0, 900.0);
    let shapes = [
        ("star", star(&mut doc, 5, 90.0, 35.0, (250.0, 230.0))),
        ("many points", star(&mut doc, 24, 90.0, 45.0, (700.0, 230.0))),
        ("needles", star(&mut doc, 7, 90.0, 9.0, (1150.0, 230.0))),
        ("wedge", curve(&mut doc, &[(130.0, 650.0), (400.0, 653.0), (130.0, 656.0)])),
        ("zigzag", curve(&mut doc, &[(580.0, 700.0), (600.0, 600.0), (620.0, 690.0), (640.0, 600.0), (660.0, 690.0), (820.0, 640.0), (660.0, 700.0)])),
        ("slit", curve(&mut doc, &[(1100.0, 580.0), (1200.0, 580.0), (1202.0, 690.0), (1204.0, 580.0), (1300.0, 580.0), (1300.0, 700.0), (1100.0, 700.0)])),
    ];
    for (what, mut o) in shapes {
        for corner in [1, 0] {
            for offset in [3.0, 30.0, 60.0] {
                let c = ContourEffect { corner, ..outside(2, offset) };
                check(what, &o, &c);
                o.effects.contour = Some(c);
            }
        }
        doc.pages[0].layers[0].objects.push(o);
    }
    save(&render(&doc), "contour_stars.png");
}

/// The steps are curves with few nodes, as smooth as the letters.
#[test]
fn steps_are_smooth_curves() {
    let mut doc = Document::new(400.0, 400.0);
    let o = word(&mut doc, "S", "Arial", 200.0, (100.0, 300.0));
    let own = o.world_path().elements().len();
    for (p, _, _) in contour_rings(&o, &outside(3, 8.0)) {
        assert!(p.elements().len() <= own * 2, "{} nodes for a letter of {own}", p.elements().len());
        // out of the letter it turns only at the letter's four corners: from one curve into the
        // next it runs straight on (where a hollow closes there is a new corner, turned in)
        for sub in vector_core::geom::subpaths(&p) {
            let segs: Vec<_> = sub.segments().collect();
            let dir = |a: Point, b: Point| (b - a).normalize();
            for (a, b) in segs.iter().zip(segs.iter().cycle().skip(1)) {
                let turn = dir(a.eval(0.999), a.eval(1.0)).cross(dir(b.eval(0.0), b.eval(0.001)));
                assert!(turn < 0.05 || turn > 0.95, "a kink in the curve at {:?}: {turn}", a.eval(1.0));
            }
        }
    }
}

fn at(pm: &tiny_skia::Pixmap, p: Point) -> [u8; 3] {
    let k = 96.0 / 72.0;
    let c = pm.pixel((p.x * k) as u32, (p.y * k) as u32).unwrap();
    [c.red(), c.green(), c.blue()]
}

/// Inside and to-center contours are drawn on letters, under their outline, and on groups; an
/// outside one goes round a group as a whole.
#[test]
fn inside_contours_on_text_and_groups() {
    let mut doc = Document::new(700.0, 620.0);
    let red = Color::rgb(255, 0, 0);
    let mut o = word(&mut doc, "IL", "Arial", 200.0, (40.0, 200.0));
    let stem = o.world_path().bounding_box().x0;
    // the middle of the I's stem
    let i = contour_middle(&o);
    o.style.outline.width = 4.0;
    o.effects.contour = Some(ContourEffect { dir: ContourDir::ToCenter, offset: 2.0, end_fill: red, end_outline: red, ..Default::default() });
    assert!(i.x > stem);
    let mut two = o.clone();
    two.id = doc.new_id();
    two.apply_transform(Affine::translate((260.0, 0.0)));
    two.effects.contour = Some(ContourEffect { dir: ContourDir::Inside, steps: 2, offset: 4.0, end_fill: red, end_outline: red, ..Default::default() });
    let mut behind = two.clone();
    behind.id = doc.new_id();
    behind.style.outline.behind_fill = true;
    behind.apply_transform(Affine::translate((200.0, 0.0)));
    let square = |doc: &mut Document, x: f64, y: f64| curve(doc, &[(x, y), (x + 80.0, y), (x + 80.0, y + 80.0), (x, y + 80.0)]);
    let kids = vec![square(&mut doc, 60.0, 300.0), square(&mut doc, 120.0, 360.0)];
    let mut group = Object::new(doc.new_id(), ObjKind::Group(kids), Affine::IDENTITY, Style::default());
    group.effects.contour = Some(ContourEffect { end_fill: red, ..outside(2, 15.0) });
    let mut group2 = group.clone();
    group2.id = doc.new_id();
    group2.apply_transform(Affine::translate((260.0, 0.0)));
    group2.effects.contour = Some(ContourEffect { dir: ContourDir::Inside, steps: 2, offset: 15.0, end_fill: red, end_outline: red, ..Default::default() });
    doc.pages[0].layers[0].objects.extend([o, two, behind, group, group2]);
    let pm = render(&doc);
    save(&pm, "contour_inside.png");
    assert_eq!(at(&pm, i), [255, 0, 0], "to the center of the letter");
    for dx in [260.0, 460.0] {
        assert_eq!(at(&pm, i + kurbo::Vec2::new(dx, 0.0)), [255, 0, 0], "inside the letter, {dx}");
    }
    // the letter's outline is over the contour, unless it is behind the fill
    assert_eq!(at(&pm, Point::new(stem + 261.0, i.y)), [0, 0, 0]);
    assert_eq!(at(&pm, Point::new(stem + 461.0, i.y)), [0x20, 0x60, 0xc0]);
    assert_eq!(at(&pm, Point::new(100.0, 275.0)), [255, 0, 0], "round the group");
    assert_eq!(at(&pm, Point::new(166.0, 334.0)), [255, 0, 0], "in the group's corner");
    assert_eq!(at(&pm, Point::new(360.0, 340.0)), [255, 0, 0], "in the group");
}

fn contour_middle(o: &Object) -> Point {
    // the first letter only
    let first = vector_core::geom::subpaths(&o.world_path()).remove(0);
    first.bounding_box().center()
}

/// The Last Fill Color: the steps of a fountain-filled object are fountain fills too. They
/// weren't drawn at all.
#[test]
fn steps_of_a_fountain_fill() {
    let mut doc = Document::new(300.0, 200.0);
    let mut o = curve(&mut doc, &[(100.0, 50.0), (200.0, 50.0), (200.0, 150.0), (100.0, 150.0)]);
    o.style.fill = Fill::Gradient(Gradient::linear(Color::rgb(0, 0, 255), Color::rgb(0, 255, 0)));
    o.style.outline.color = None;
    o.effects.contour = Some(ContourEffect { end_fill: Color::rgb(255, 0, 0), last_fill: Some(Color::rgb(255, 255, 0)), ..outside(1, 30.0) });
    let far = Rect::new(70.0, 20.0, 230.0, 180.0);
    assert_eq!(contour_rings(&o, o.effects.contour.as_ref().unwrap())[0].0.bounding_box(), far);
    doc.pages[0].layers[0].objects.push(o);
    let pm = render(&doc);
    save(&pm, "contour_fountain.png");
    let (l, r) = (at(&pm, Point::new(73.0, 100.0)), at(&pm, Point::new(227.0, 100.0)));
    assert!(l[0] > 240 && l[1] < 20 && r[0] > 240 && r[1] > 235, "from red to yellow: {l:?} and {r:?}");
}

/// Convert Outline to Object on text: the word stays one text, its outline becomes one curve
/// that looks like it, sharp corners and an outline on one side of the letters included.
#[test]
fn a_word_and_its_outline_become_two_objects() {
    let mut doc = Document::new(560.0, 420.0);
    let mut ids = vec![];
    for (row, position) in [OutlinePosition::Center, OutlinePosition::Outside, OutlinePosition::Inside].into_iter().enumerate() {
        let mut w = word(&mut doc, "MANWkz", "Arial", 120.0, (20.0, 120.0 + 130.0 * row as f64));
        (w.style.outline.width, w.style.outline.color, w.style.outline.position) = (if row == 0 { 12.0 } else { 6.0 }, Some(Color::rgb(230, 60, 40)), position);
        ids.push(w.id);
        doc.pages[0].layers[0].objects.push(w);
    }
    let before = render(&doc);
    let made = ops::outline_to_object(&mut doc, &ids);
    let after = render(&doc);
    save(&before, "contour_outline_before.png");
    save(&after, "contour_outline_after.png");
    let list = &doc.pages[0].layers[0].objects;
    assert_eq!(list.len(), 6);
    for k in 0..3 {
        assert!(matches!(&list[2 * k].kind, ObjKind::Text(t) if t.content == "MANWkz"));
        assert_eq!((list[2 * k].style.outline.color, list[2 * k + 1].id), (None, made[k]));
        assert_eq!(list[2 * k + 1].style.fill, Fill::Solid(Color::rgb(230, 60, 40)));
    }
    let off = before.pixels().iter().zip(after.pixels()).filter(|(a, b)| a.red().abs_diff(b.red()) as u32 + a.blue().abs_diff(b.blue()) as u32 > 120).count();
    assert!(off < 60, "{off} pixels look different");
}
