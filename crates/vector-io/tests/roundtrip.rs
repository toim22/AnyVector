use kurbo::{Affine, Shape};
use vector_core::object::*;
use vector_core::style::*;
use vector_core::text::{CharFormat, TextObj};
use vector_core::{Color, Document, ObjKind, Object};

fn sample() -> Document {
    let mut d = Document::new(612.0, 792.0);
    let id = d.new_id();
    let mut st = Style::filled(Color::RED);
    st.outline = Outline { width: 2.0, ..Default::default() };
    let r = Object::new(id, ObjKind::Rect(RectShape { w: 200.0, h: 100.0, radii: [10.0; 4], corner: CornerType::Round }), Affine::translate((50.0, 50.0)), st);
    let id = d.new_id();
    let mut st2 = Style::default();
    st2.fill = Fill::Gradient(Gradient::linear(Color::BLUE, Color::WHITE));
    let mut e = Object::new(id, ObjKind::Ellipse(EllipseShape { w: 150.0, h: 150.0, kind: EllipseKind::Ellipse, start: 0.0, end: 360.0, clockwise: false }), Affine::translate((300.0, 300.0)), st2);
    e.style.transparency = Transparency::Uniform(30.0);
    let id = d.new_id();
    let mut star = Object::new(id, ObjKind::Polygon(PolygonShape { w: 120.0, h: 120.0, sides: 5, kind: PolygonKind::Star, sharpness: 53.0, nodes: Default::default() }), Affine::translate((80.0, 400.0)), Style::filled(Color::rgb(255, 241, 0)));
    star.effects.drop_shadow = Some(DropShadow { offset: kurbo::Vec2::new(6.0, 6.0), feather: 4.0, color: Color::BLACK, opacity: 50.0, inner: false, ..Default::default() });
    let id = d.new_id();
    let t = Object::new(id, ObjKind::Text(TextObj::artistic("Vector", CharFormat::default())), Affine::translate((60.0, 650.0)), Style::text_default());
    d.pages[0].layers[0].objects = vec![r, e, star, t];
    d
}

#[test]
fn native_roundtrip() {
    let d = sample();
    let bytes = vector_io::native::save_to_bytes(&d).unwrap();
    let d2 = vector_io::native::load_from_bytes(&bytes).unwrap();
    assert_eq!(d.pages[0].layers[0].objects, d2.pages[0].layers[0].objects);
}

#[test]
fn exports() {
    let d = sample();
    let dir = std::env::temp_dir().join("vector-io-test");
    std::fs::create_dir_all(&dir).unwrap();
    let svg = vector_io::svg_export::page_to_svg(&d, 0, &Default::default());
    assert!(svg.contains("<svg"));
    std::fs::write(dir.join("out.svg"), &svg).unwrap();
    let d3 = vector_io::svg_import::document_from_svg(svg.as_bytes()).unwrap();
    assert!(!d3.pages[0].layers[0].objects.is_empty());
    let pdf = vector_io::pdf::export_bytes(&d, &Default::default()).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    std::fs::write(dir.join("out.pdf"), &pdf).unwrap();
    vector_io::image_io::export_raster(&d, 0, &dir.join("out.png"), &vector_io::image_io::RasterOptions { dpi: 72.0, ..Default::default() }).unwrap();
    println!("written to {}", dir.display());
}

/// Letters moved and turned on their own (and small capitals) are where the page shows them in
/// every format, and in the drawing saved and opened again.
#[test]
fn letters_with_a_place_of_their_own_go_to_every_format() {
    let mut t = TextObj::artistic("Abcd", CharFormat { size: 60.0, ..Default::default() });
    let plain = vector_core::text::layout(&t).to_path();
    t.apply_format(1, 2, |f| (f.char_shift, f.baseline_shift, f.char_angle) = (12.0, 40.0, 30.0));
    t.apply_format(3, 4, |f| (f.char_shift, f.baseline_shift, f.small_caps) = (25.0, -35.0, true));
    let mut d = Document::new(612.0, 792.0);
    let id = d.new_id();
    d.pages[0].layers[0].objects = vec![Object::new(id, ObjKind::Text(t), Affine::translate((100.0, 300.0)), Style::text_default())];
    let bounds = |d: &Document| {
        let mut b: Option<kurbo::Rect> = None;
        for o in &d.pages[0].layers[0].objects {
            o.walk(&mut |x| {
                if !matches!(x.kind, ObjKind::Group(_)) {
                    let r = x.world_path().bounding_box();
                    b = Some(b.map_or(r, |b| b.union(r)));
                }
            });
        }
        b.expect("nothing drawn")
    };
    let page = bounds(&d);
    assert!(page.height() > plain.bounding_box().height() + 60.0);
    let saved = vector_io::cdr::save_to_bytes(&d, &Default::default()).unwrap();
    assert_eq!(vector_io::cdr::load_from_bytes(&saved).unwrap().pages[0].layers[0].objects, d.pages[0].layers[0].objects);
    let read = [
        ("PDF", vector_io::pdf_import::load_with_notes(&vector_io::pdf::export_bytes(&d, &Default::default()).unwrap(), &Default::default()).unwrap().0),
        ("EMF", vector_io::emf_import::document_from_emf(&vector_io::emf::page_to_emf(&d, 0, &Default::default())).unwrap()),
        ("CMX", vector_io::corel::cmx::load_from_bytes(&vector_io::cmx_export::to_bytes(&d, &Default::default()).unwrap().0).unwrap()),
        ("DXF", vector_io::dxf_import::load_with_notes(vector_io::dxf::to_dxf(&d, &Default::default()).as_bytes()).unwrap().0),
        ("SVG", vector_io::svg_import::document_from_svg(vector_io::svg_export::page_to_svg(&d, 0, &Default::default()).as_bytes()).unwrap()),
    ];
    for (format, d) in &read {
        let r = bounds(d);
        assert!((r.width() - page.width()).abs() < 1.0 && (r.height() - page.height()).abs() < 1.0, "{format}: {r:?}, not {page:?}");
    }
}
