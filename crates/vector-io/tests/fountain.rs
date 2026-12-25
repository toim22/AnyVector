//! Fountain fills with all the Interactive Fill tool can give them (a turned or skewed second
//! axis, moved midpoints, acceleration, smooth transitions and blends around the color wheel) look
//! the same after an export (#178).

use kurbo::{Affine, Point, Vec2};
use vector_core::object::{CornerType, ObjKind, Object, RectShape};
use vector_core::style::{Fill, Gradient, GradientKind, GradientStop, Outline, SpreadMode, Style};
use vector_core::{Color, Document};
use vector_render::{RenderOptions, Renderer};

const RED: Color = Color::rgb(230, 30, 20);
const BLUE: Color = Color::rgb(20, 40, 220);

/// The unit box of the rectangle [`page`] draws.
fn space() -> Affine {
    Affine::translate((20.0, 30.0)) * Affine::scale_non_uniform(160.0, 80.0)
}

/// A 200 x 140 pt page with a 160 x 80 pt rectangle at (20, 30) filled with `g`.
fn page(g: &Gradient) -> Document {
    let mut doc = Document::new(200.0, 140.0);
    let st = Style { fill: Fill::Gradient(g.clone()), outline: Outline::none(), ..Style::default() };
    let r = RectShape { w: 160.0, h: 80.0, radii: [0.0; 4], corner: CornerType::default() };
    let o = Object::new(doc.new_id(), ObjKind::Rect(r), Affine::translate((20.0, 30.0)), st);
    doc.pages[0].layers[0].objects.push(o);
    doc
}

/// The colors the page shows on a grid of points inside the rectangle.
fn look(doc: &Document) -> Vec<(u32, u32, [u8; 3])> {
    let mut pm = tiny_skia::Pixmap::new(200, 140).unwrap();
    pm.fill(tiny_skia::Color::WHITE);
    Renderer::new().render_page(doc, 0, Affine::IDENTITY, &mut pm, &RenderOptions { draw_page: false, ..Default::default() });
    let mut out = vec![];
    for y in (34..108).step_by(6) {
        for x in (24..178).step_by(6) {
            let p = pm.pixel(x, y).unwrap();
            out.push((x, y, [p.red(), p.green(), p.blue()]));
        }
    }
    out
}

/// The largest difference of a color channel between two looks, and where it is.
fn off(a: &[(u32, u32, [u8; 3])], b: &[(u32, u32, [u8; 3])]) -> (u8, u32, u32) {
    a.iter().zip(b).map(|(p, q)| (p.2.iter().zip(&q.2).map(|(x, y)| x.abs_diff(*y)).max().unwrap(), p.0, p.1)).max().unwrap()
}

/// Gradients that need more than a line and two colors.
fn gradients() -> Vec<(&'static str, Gradient)> {
    let mut v = vec![];
    // from the left to the right, the bands leaning
    let mut g = Gradient::linear(RED, BLUE);
    g.set_skew(35.0, space());
    v.push(("skewed", g.clone()));
    g.stops[0].mid = 0.2;
    v.push(("skewed, midpoint at 20%", g));
    // across the object, the bands square to the line on the page
    let mut g = Gradient::linear(RED, BLUE);
    g.set_angle(40.0, space());
    v.push(("at 40 degrees", g.clone()));
    g.accel = 60.0;
    v.push(("accelerated", g.clone()));
    v.push(("smooth", Gradient { smooth: true, accel: 0.0, ..g.clone() }));
    v.push(("around the color wheel", Gradient { blend: 1, accel: 0.0, ..g.clone() }));
    g.accel = 0.0;
    g.add_stop(0.3, Some(Color::rgb(250, 240, 60)));
    g.move_mid(1, 0.8);
    v.push(("three colors", g.clone()));
    v.push(("reversed", { let mut r = g; r.reverse(); r }));
    // an ellipse of its own, turned
    let mut g = Gradient::radial(RED, BLUE);
    g.move_side(space() * Point::new(0.5, 0.5) + Vec2::new(0.0, 25.0), space());
    g.set_angle(30.0, space());
    v.push(("elliptical", g));
    v
}

#[test]
fn svg_exports_show_the_same_fill() {
    for (name, g) in gradients() {
        let doc = page(&g);
        let svg = vector_io::svg_export::page_to_svg(&doc, 0, &Default::default());
        let back = vector_io::svg_import::document_from_svg(svg.as_bytes()).unwrap();
        let d = off(&look(&doc), &look(&back));
        assert!(d.0 <= 4, "{name}: {d:?}\n{svg}");
        assert!(back.pages[0].layers[0].objects.iter().all(|o| !matches!(o.kind, ObjKind::Image(_))), "{name} is still a vector fill");
    }
}

#[test]
fn pdf_exports_show_the_same_fill() {
    for (name, g) in gradients() {
        let doc = page(&g);
        let pdf = vector_io::pdf::export_bytes(&doc, &Default::default()).unwrap();
        let (back, _) = vector_io::pdf_import::load_with_notes(&pdf, &Default::default()).unwrap();
        // the importer reads the colors at 25 places
        let d = off(&look(&doc), &look(&back));
        assert!(d.0 <= 9, "{name}: {d:?}");
    }
}

#[test]
fn emf_exports_show_the_same_fill() {
    for (name, g) in gradients() {
        let doc = page(&g);
        let emf = vector_io::emf::page_to_emf(&doc, 0, &Default::default());
        let back = vector_io::emf_import::document_from_emf(&emf).unwrap();
        // the reader takes the 96 bands of plain color drawn for GDI
        let d = off(&look(&doc), &look(&back));
        assert!(d.0 <= 16, "{name}: {d:?}");
    }
}

#[test]
fn cmx_copies_show_the_same_linear_fill() {
    for (name, g) in gradients().into_iter().filter(|(_, g)| g.kind == GradientKind::Linear) {
        let doc = page(&g);
        let (cmx, _) = vector_io::cmx_export::to_bytes(&doc, &Default::default()).unwrap();
        let back = vector_io::corel::cmx::load_from_bytes(&cmx).unwrap();
        // colors sit at whole percents there
        let d = off(&look(&doc), &look(&back));
        assert!(d.0 <= 12, "{name}: {d:?}");
    }
}

#[test]
fn fills_a_format_cannot_hold_are_pictures_that_look_the_same() {
    // turned square and conical fills and repeated ones have no gradient of their own in a PDF
    let mut square = Gradient { kind: GradientKind::Rectangular, ..Gradient::radial(RED, BLUE) };
    square.set_angle(25.0, space());
    let mut cone = Gradient { kind: GradientKind::Conical, ..Gradient::radial(RED, BLUE) };
    cone.set_skew(-20.0, space());
    let mut again = Gradient { spread: SpreadMode::Reflect, stops: vec![GradientStop { mid: 0.3, ..GradientStop::new(0.0, RED) }, GradientStop::new(1.0, BLUE)], ..Gradient::linear(RED, BLUE) };
    again.end = Point::new(0.4, 0.5);
    again.set_skew(20.0, space());
    for (name, g) in [("rectangular", square), ("conical", cone), ("repeated", again)] {
        let doc = page(&g);
        // away from the center and the seam, where a small shift changes the color a lot
        let c = Vec2::new(100.0, 70.0);
        let far = |v: Vec<(u32, u32, [u8; 3])>| -> Vec<_> { v.into_iter().filter(|p| g.kind == GradientKind::Linear || { let d = Vec2::new(p.0 as f64, p.1 as f64) - c; d.hypot() > 12.0 && !(d.x > 0.0 && d.y.abs() < 6.0) }).collect() };
        let pdf = vector_io::pdf::export_bytes(&doc, &Default::default()).unwrap();
        let (back, _) = vector_io::pdf_import::load_with_notes(&pdf, &Default::default()).unwrap();
        let d = off(&far(look(&doc)), &far(look(&back)));
        assert!(d.0 <= 12, "{name}: {d:?}");
    }
}

#[test]
fn bands_of_an_svg_gradient_stay_square_to_its_line() {
    // drawn on the page (not in the object's box), across a shape that isn't square
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200pt" height="140pt" viewBox="0 0 200 140"><defs><linearGradient id="a" gradientUnits="userSpaceOnUse" x1="60" y1="30" x2="140" y2="110"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient></defs><rect x="20" y="30" width="160" height="80" fill="url(#a)"/></svg>"##;
    let doc = vector_io::svg_import::document_from_svg(svg.as_bytes()).unwrap();
    // the middle of the line is at (100, 70): the same color all along the band through it
    for (x, y, c) in look(&doc) {
        let t = ((x as f64 + 0.5 - 60.0) + (y as f64 + 0.5 - 30.0)) / 160.0;
        let want = Color::lerp(Color::rgb(255, 0, 0), Color::rgb(0, 0, 255), t);
        assert!(c[0].abs_diff(want.r) <= 3 && c[2].abs_diff(want.b) <= 3, "at ({x}, {y}): {c:?}, not {want:?}");
    }
}
