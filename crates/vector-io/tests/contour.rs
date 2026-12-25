//! Contours in exported files (#183) are those of the canvas: a page with each kind is written
//! as SVG, PDF, EMF and CMX, read back and compared with the page as it is drawn. The pictures
//! are in target/visual/contour_export_*.png.

use kurbo::{Affine, BezPath};
use vector_core::color::Color;
use vector_core::object::{ContourDir, ContourEffect, CornerType, ObjKind, Object, RectShape};
use vector_core::path::NodePath;
use vector_core::style::{Fill, Gradient, Outline, Style};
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

fn style(fill: Fill, line: f64) -> Style {
    let mut st = Style { fill, ..Default::default() };
    st.outline = if line > 0.0 { Outline { width: line, color: Some(Color::rgb(20, 20, 60)), ..Default::default() } } else { Outline::none() };
    st
}

fn square(d: &mut Document, at: (f64, f64), w: f64, st: Style) -> Object {
    Object::new(d.new_id(), ObjKind::Rect(RectShape { w, h: w, radii: [0.0; 4], corner: CornerType::Round }), Affine::translate(at), st)
}

/// Contours outside and inside of words, a group, a fountain fill and a star without a fill.
fn page() -> Document {
    let mut d = Document::new(520.0, 420.0);
    let blue = || Fill::Solid(Color::rgb(40, 90, 200));
    let red = Color::rgb(240, 65, 65);
    let mut objs = vec![];
    for (k, (s, at, dir, steps, offset)) in [("Example", (40.0, 90.0), ContourDir::Outside, 3, 6.0), ("MILK", (300.0, 100.0), ContourDir::Inside, 3, 1.5)].into_iter().enumerate() {
        let t = TextObj::artistic(s, CharFormat { font: "Arial".into(), size: 64.0, bold: k == 1, ..Default::default() });
        let mut o = Object::new(d.new_id(), ObjKind::Text(t), Affine::translate(at), style(blue(), if k == 1 { 1.0 } else { 0.0 }));
        o.effects.contour = Some(ContourEffect { dir, steps, offset, end_fill: red, corner: k as u8, ..Default::default() });
        objs.push(o);
    }
    for (x, dir) in [(40.0, ContourDir::Outside), (200.0, ContourDir::ToCenter)] {
        let kids = vec![square(&mut d, (x, 180.0), 60.0, style(blue(), 0.75)), square(&mut d, (x + 40.0, 220.0), 60.0, style(blue(), 0.75))];
        let mut g = Object::new(d.new_id(), ObjKind::Group(kids), Affine::IDENTITY, Style::default());
        g.effects.contour = Some(ContourEffect { dir, steps: 2, offset: 8.0, end_fill: red, ..Default::default() });
        objs.push(g);
    }
    let mut g = square(&mut d, (380.0, 190.0), 70.0, style(Fill::Gradient(Gradient::linear(Color::rgb(0, 0, 255), Color::rgb(0, 255, 0))), 0.0));
    g.effects.contour = Some(ContourEffect { steps: 2, offset: 15.0, end_fill: red, last_fill: Some(Color::rgb(255, 255, 0)), ..Default::default() });
    objs.push(g);
    let mut bp = BezPath::new();
    for k in 0..10 {
        let (r, a) = (if k % 2 == 0 { 40.0 } else { 16.0 }, k as f64 * std::f64::consts::PI / 5.0);
        let p = (260.0 + r * a.sin(), 350.0 - r * a.cos());
        if k == 0 { bp.move_to(p) } else { bp.line_to(p) }
    }
    bp.close_path();
    let mut star = Object::new(d.new_id(), ObjKind::Path(NodePath::from_bez(&bp)), Affine::IDENTITY, style(Fill::None, 1.5));
    star.effects.contour = Some(ContourEffect { steps: 2, offset: 6.0, end_outline: red, ..Default::default() });
    objs.push(star);
    d.pages[0].layers[0].objects = objs;
    d
}

/// How many pixels of two pictures of the same size are clearly different.
fn different(a: &tiny_skia::Pixmap, b: &tiny_skia::Pixmap) -> usize {
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    a.pixels().iter().zip(b.pixels()).filter(|(a, b)| a.red().abs_diff(b.red()).max(a.green().abs_diff(b.green())).max(a.blue().abs_diff(b.blue())) > 90).count()
}

#[test]
fn exported_contours_look_like_the_page() {
    let d = page();
    let want = render(&d);
    save(&want, "contour_export_page.png");
    let svg = vector_io::svg_export::page_to_svg(&d, 0, &Default::default());
    let pdf = vector_io::pdf::export_bytes(&d, &Default::default()).unwrap();
    let emf = vector_io::emf::page_to_emf(&d, 0, &Default::default());
    let (cmx, _) = vector_io::cmx_export::to_bytes(&d, &Default::default()).unwrap();
    for (name, back) in [
        ("svg", vector_io::svg_import::document_from_svg(svg.as_bytes())),
        ("pdf", vector_io::pdf_import::load_with_notes(&pdf, &Default::default()).map(|r| r.0)),
        ("emf", vector_io::emf_import::document_from_emf(&emf)),
        ("cmx", vector_io::corel::load_from_bytes(&cmx)),
    ] {
        let got = render(&back.unwrap_or_else(|e| panic!("{name}: {e:#}")));
        save(&got, &format!("contour_export_{name}.png"));
        let off = different(&got, &want);
        assert!(off < 100, "{name}: {off} pixels are different");
    }
}

/// Break Contour Apart changes nothing on the page, whatever has the contour and wherever it is.
#[test]
fn separated_contours_look_like_the_page() {
    let mut d = page();
    let want = render(&d);
    let ids: Vec<_> = d.pages[0].layers[0].objects.iter().map(|o| o.id).collect();
    assert_eq!(vector_core::contour::separate(&mut d, &ids).len(), 2 * ids.len());
    assert!(d.pages[0].layers[0].objects.iter().all(|o| o.effects.contour.is_none()));
    assert_eq!(different(&render(&d), &want), 0);
}

/// A plotter gets each step as a shape, filled or not as it is drawn.
#[test]
fn plotters_get_every_step() {
    let shapes = vector_io::cutter::collect(&page(), 0, None);
    // the words (one curve each), the groups (two squares; three steps fit in one), the fountain
    // fill and the star
    assert_eq!(shapes.len(), (3 + 1) + (3 + 1) + (2 + 2) + (3 + 2) + (2 + 1) + (2 + 1));
    assert_eq!(shapes.iter().filter(|s| s.fill == Some(Color::rgb(240, 65, 65))).count(), 5, "the last step of each filled one");
    assert_eq!(shapes.iter().filter(|s| s.fill.is_none()).count(), 3, "the star and its steps have no fill");
}
