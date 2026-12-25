//! Extrusions in exported files (#184) are those of the canvas: a page with every type is written
//! as SVG, PDF, EMF and CMX, read back and compared with the page as it is drawn. The pictures
//! are in target/visual/extrude_export_*.png.

use kurbo::Affine;
use vector_core::color::Color;
use vector_core::extrude;
use vector_core::object::{BlendObj, CornerType, EllipseShape, ExtrudeEffect, ObjKind, Object, PolygonKind, PolygonShape, RectShape};
use vector_core::style::{Fill, Outline, Style, Transparency};
use vector_core::text::{CharFormat, TextObj};
use vector_core::Document;

fn save(pm: &tiny_skia::Pixmap, name: &str) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/visual");
    std::fs::create_dir_all(&dir).unwrap();
    pm.save_png(dir.join(name)).unwrap();
}

fn render(doc: &Document) -> tiny_skia::Pixmap {
    vector_render::render_page_image(doc, 0, 96.0, Some(Color::WHITE), None, true).unwrap()
}

fn object(d: &mut Document, kind: ObjKind, at: (f64, f64), c: Color, line: f64) -> Object {
    let mut st = Style { fill: Fill::Solid(c), outline: Outline::none(), ..Default::default() };
    if line > 0.0 {
        st.outline = Outline { width: line, color: Some(Color::rgb(20, 20, 60)), ..Default::default() };
    }
    Object::new(d.new_id(), kind, Affine::translate(at), st)
}

/// Extruded toward a point that far from the center of its box.
fn extruded(mut o: Object, by: (f64, f64), depth: f64, kind: u8, change: impl Fn(&mut ExtrudeEffect)) -> Object {
    let bb = extrude::base_box(&o).unwrap();
    let mut e = ExtrudeEffect::toward(&o, bb, bb.center() + kurbo::Vec2::from(by));
    e.set_percent(bb, depth);
    e.set_kind(bb, kind);
    change(&mut e);
    o.effects.extrude = Some(e);
    o
}

/// Every type on squares, and each way of coloring the sides on round shapes, stars, text, a
/// group, a blend, a PowerClip and something half transparent.
fn page() -> Document {
    let mut d = Document::new(620.0, 520.0);
    let (blue, red, gold) = (Color::rgb(40, 90, 200), Color::rgb(220, 60, 50), Color::rgb(230, 180, 40));
    let square = |w: f64| ObjKind::Rect(RectShape { w, h: w, radii: [0.0; 4], corner: CornerType::Round });
    let disc = |w: f64| ObjKind::Ellipse(EllipseShape { w, h: w, kind: Default::default(), start: 0.0, end: 360.0, clockwise: false });
    let star = || ObjKind::Polygon(PolygonShape { w: 80.0, h: 80.0, sides: 5, sharpness: 50.0, kind: PolygonKind::Star, nodes: Default::default() });
    let text = |s: &str| ObjKind::Text(TextObj::artistic(s, CharFormat { font: "Arial".into(), size: 64.0, bold: true, ..Default::default() }));
    let mut objs = vec![];
    for kind in 0..6u8 {
        let by = if kind < 4 { (90.0, -70.0) } else { (24.0, -18.0) };
        let o = object(&mut d, square(40.0), (40.0 + 95.0 * kind as f64, 60.0), blue, 1.0);
        objs.push(extruded(o, by, 25.0, kind, |_| {}));
    }
    // shaded to the far end, lit, and one color of its own
    let o = object(&mut d, disc(70.0), (40.0, 170.0), red, 0.0);
    objs.push(extruded(o, (150.0, -100.0), 30.0, 0, |e| e.color_mode = 2));
    let o = object(&mut d, disc(70.0), (180.0, 170.0), blue, 1.0);
    objs.push(extruded(o, (150.0, -100.0), 30.0, 0, |e| e.lights = vec![(0, 100.0)]));
    let o = object(&mut d, star(), (330.0, 160.0), gold, 1.0);
    objs.push(extruded(o, (150.0, -100.0), 30.0, 0, |e| (e.color_mode, e.color) = (1, red)));
    let o = object(&mut d, star(), (480.0, 170.0), gold, 1.0);
    objs.push(extruded(o, (60.0, -60.0), 40.0, 1, |e| (e.color_mode, e.shade, e.bevel) = (2, red, Some((3.0, 45.0)))));
    let o = object(&mut d, text("Bag"), (40.0, 350.0), blue, 0.0);
    objs.push(extruded(o, (220.0, -120.0), 25.0, 0, |e| e.color_mode = 2));
    let o = object(&mut d, text("8&"), (240.0, 350.0), gold, 1.0);
    objs.push(extruded(o, (120.0, -90.0), 25.0, 0, |_| {}));
    // a rotated one, half transparent
    let mut o = object(&mut d, square(60.0), (400.0, 300.0), red, 0.0);
    o.style.transparency = Transparency::Uniform(40.0);
    objs.push(extruded(o, (120.0, -90.0), 25.0, 0, |e| e.rotation = [0.0, 20.0, 15.0]));
    let kids = vec![object(&mut d, square(50.0), (40.0, 420.0), blue, 1.0), object(&mut d, disc(50.0), (80.0, 440.0), gold, 1.0)];
    let g = Object::new(d.new_id(), ObjKind::Group(kids), Affine::IDENTITY, Style::default());
    objs.push(extruded(g, (200.0, -80.0), 25.0, 0, |_| {}));
    let (start, end) = (Box::new(object(&mut d, square(40.0), (500.0, 440.0), red, 1.0)), Box::new(object(&mut d, square(40.0), (550.0, 460.0), gold, 1.0)));
    let b = Object::new(d.new_id(), ObjKind::Blend(BlendObj { start, end, steps: 2, start_on_top: true, ..Default::default() }), Affine::IDENTITY, Style::default());
    objs.push(extruded(b, (-20.0, -90.0), 30.0, 1, |_| {}));
    // toward the viewer over the contents of a PowerClip, and away from it under them
    for (x, kind) in [(240.0, 1u8), (400.0, 0)] {
        let frame = object(&mut d, square(60.0), (x, 430.0), blue, 1.0);
        let inside = object(&mut d, disc(50.0), (x + 20.0, 420.0), gold, 0.0);
        let mut pc = Object::new(d.new_id(), ObjKind::PowerClip { frame: Box::new(frame), contents: vec![inside] }, Affine::IDENTITY, Style::default());
        pc.edit_shown(|o| *o = extruded(o.clone(), (120.0, -60.0), 25.0, kind, |_| {}));
        objs.push(pc);
    }
    d.pages[0].layers[0].objects = objs;
    d
}

/// How many pixels of two pictures of the same size are more than that different from all the
/// pixels around the same place in the other one.
fn different(a: &tiny_skia::Pixmap, b: &tiny_skia::Pixmap, tol: u8) -> usize {
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    let near = |p: tiny_skia::PremultipliedColorU8, q: tiny_skia::PremultipliedColorU8| p.red().abs_diff(q.red()).max(p.green().abs_diff(q.green())).max(p.blue().abs_diff(q.blue())) <= tol;
    let alone = |a: &tiny_skia::Pixmap, b: &tiny_skia::Pixmap, x: u32, y: u32| {
        let p = a.pixel(x, y).unwrap();
        !(y.max(1) - 1..=y + 1).any(|v| (x.max(1) - 1..=x + 1).any(|u| b.pixel(u, v).is_some_and(|q| near(p, q))))
    };
    (0..a.height()).flat_map(|y| (0..a.width()).map(move |x| (x, y))).filter(|(x, y)| alone(a, b, *x, *y) || alone(b, a, *x, *y)).count()
}

/// How many pixels have something, however faint, where the page has nothing near them.
fn stray(got: &tiny_skia::Pixmap, page: &tiny_skia::Pixmap) -> usize {
    let empty = |p: tiny_skia::PremultipliedColorU8| p.red().min(p.green()).min(p.blue()) > 250;
    let alone = |x: u32, y: u32| (y.max(2) - 2..=y + 2).all(|v| (x.max(2) - 2..=x + 2).all(|u| page.pixel(u, v).is_none_or(empty)));
    (0..got.height()).flat_map(|y| (0..got.width()).map(move |x| (x, y))).filter(|(x, y)| !empty(got.pixel(*x, *y).unwrap()) && alone(*x, *y)).count()
}

#[test]
fn exported_extrusions_look_like_the_page() {
    let mut d = page();
    save(&render(&d), "extrude_export_page.png");
    let svg = |d: &Document| vector_io::svg_import::document_from_svg(vector_io::svg_export::page_to_svg(d, 0, &Default::default()).as_bytes());
    let pdf = |d: &Document| vector_io::pdf_import::load_with_notes(&vector_io::pdf::export_bytes(d, &Default::default()).unwrap(), &Default::default()).map(|r| r.0);
    let emf = |d: &Document| vector_io::emf_import::document_from_emf(&vector_io::emf::page_to_emf(d, 0, &Default::default()));
    let cmx = |d: &Document| vector_io::corel::load_from_bytes(&vector_io::cmx_export::to_bytes(d, &Default::default()).unwrap().0);
    let same = |name: &str, d: &Document, back: vector_io::Result<Document>| {
        let got = render(&back.unwrap_or_else(|e| panic!("{name}: {e:#}")));
        save(&got, &format!("extrude_export_{name}.png"));
        let want = render(d);
        let off = different(&got, &want, 60);
        // (the letters are others where another font stands in for Arial)
        assert!(off < 100, "{name}: {off} pixels are different");
        assert_eq!(stray(&got, &want), 0, "{name}: pixels beside the drawing");
    };
    same("pdf", &d, pdf(&d));
    // (clip paths come back at another size from SVG)
    let clips = d.pages[0].layers[0].objects.split_off(15);
    same("svg", &d, svg(&d));
    // (and neither EMF nor CMX has transparency)
    let objs = &mut d.pages[0].layers[0].objects;
    objs.retain(|o| o.style.transparency == Transparency::None);
    objs.extend(clips);
    same("emf", &d, emf(&d));
    same("cmx", &d, cmx(&d));
}

/// Break Extrude Group Apart changes nothing on the page, whatever has the extrusion (the faces
/// lose the thin line that closes the gaps between them, no more).
#[test]
fn separated_extrusions_look_like_the_page() {
    let mut d = page();
    let want = render(&d);
    let ids: Vec<_> = d.pages[0].layers[0].objects.iter().map(|o| o.id).collect();
    let out = extrude::separate(&mut d, &ids);
    assert_eq!(out.len(), 2 * ids.len());
    let got = render(&d);
    save(&got, "extrude_separated.png");
    assert_eq!(different(&got, &want, 110), 0);
}
