//! Objects in perspective (#189) look the same in every export: a copy is opened again and both
//! are compared as pictures.

use kurbo::{Affine, Point, Shape, Vec2};
use std::sync::Arc;
use vector_core::document::ImageData;
use vector_core::object::{CornerType, ImageObj, ObjKind, Object, RectShape};
use vector_core::style::{Fill, Gradient, Outline, Style};
use vector_core::text::{CharFormat, TextObj};
use vector_core::{Color, Document};

fn rect(doc: &mut Document, at: (f64, f64), w: f64, h: f64, fill: Fill) -> Object {
    let st = Style { fill, outline: Outline { width: 2.0, color: Some(Color::BLACK), ..Outline::none() }, ..Style::default() };
    Object::new(doc.new_id(), ObjKind::Rect(RectShape { w, h, radii: [0.0; 4], corner: CornerType::default() }), Affine::translate(at), st)
}

/// The upper side is farther away and turned a little.
fn lean(o: &mut Object) {
    assert!(o.add_perspective());
    let (_, mut q) = o.perspective_corners().unwrap();
    let (w, h) = (q[1].x - q[0].x, q[3].y - q[0].y);
    q[0] += Vec2::new(w * 0.3, h * 0.2);
    q[1] += Vec2::new(-w * 0.1, 0.0);
    assert!(o.set_perspective_corners(q));
}

/// A shape, text, a group and (`bitmap`) a picture, each in perspective.
fn drawing(bitmap: bool) -> Document {
    let mut doc = Document::new(400.0, 400.0);
    let mut shape = rect(&mut doc, (20.0, 20.0), 160.0, 120.0, Fill::Solid(Color::rgb(220, 0, 0)));
    let ink = Style { fill: Fill::Solid(Color::BLACK), outline: Outline::none(), ..Style::default() };
    let mut text = Object::new(doc.new_id(), ObjKind::Text(TextObj::artistic("Perspective", CharFormat { size: 36.0, ..Default::default() })), Affine::translate((20.0, 220.0)), ink);
    let kids = vec![rect(&mut doc, (220.0, 40.0), 80.0, 50.0, Fill::Solid(Color::rgb(0, 160, 0))), rect(&mut doc, (300.0, 90.0), 60.0, 70.0, Fill::Solid(Color::rgb(0, 0, 220)))];
    let mut group = Object::new(doc.new_id(), ObjKind::Group(kids), Affine::IDENTITY, Style::default());
    [&mut shape, &mut text, &mut group].into_iter().for_each(lean);
    let mut all = vec![shape, text, group];
    if bitmap {
        let n = 80usize;
        let rgba: Vec<u8> = (0..n * n).flat_map(|i| if (i % n / 20 + i / n / 20) % 2 == 0 { [240, 220, 0, 255] } else { [120, 0, 160, 255] }).collect();
        let image = doc.add_image(ImageData { width: n as u32, height: n as u32, rgba: Arc::new(rgba), encoded: Default::default(), format: "png".into(), name: "checks".into() });
        let st = Style { fill: Fill::None, outline: Outline::none(), ..Style::default() };
        let mut o = Object::new(doc.new_id(), ObjKind::Image(ImageObj { image, w: 140.0, h: 120.0, crop: [0.0, 0.0, 1.0, 1.0], adjust: Default::default() }), Affine::translate((220.0, 240.0)), st);
        lean(&mut o);
        all.push(o);
    }
    doc.pages[0].layers[0].objects = all;
    doc
}

/// How much of the page (in thousandths) differs clearly between the two.
fn differs(a: &Document, b: &Document) -> f64 {
    let draw = |d: &Document| vector_render::render_page_image(d, 0, 72.0, Some(Color::WHITE), None, true).unwrap();
    let (a, b) = (draw(a), draw(b));
    let far = |a: u8, b: u8| a.abs_diff(b) > 60;
    let n = (0..400u32 * 400)
        .filter(|i| {
            let (p, q) = (a.pixel(i % 400, i / 400).unwrap(), b.pixel(i % 400, i / 400).unwrap_or(p_none()));
            far(p.red(), q.red()) || far(p.green(), q.green()) || far(p.blue(), q.blue())
        })
        .count();
    n as f64 / 160.0
}

fn p_none() -> tiny_skia::PremultipliedColorU8 {
    tiny_skia::PremultipliedColorU8::TRANSPARENT
}

/// The drawing without its perspectives: what an export that forgets them would show.
fn flat(doc: &Document) -> Document {
    let mut d = doc.clone();
    d.pages[0].layers[0].objects.iter_mut().for_each(|o| assert!(o.clear_perspective()));
    d
}

#[test]
fn exports_show_the_perspective() {
    let dir = std::env::temp_dir().join(format!("anyvector-perspective-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = drawing(true);
    assert!(differs(&doc, &flat(&doc)) > 60.0, "the test sees the difference: {}", differs(&doc, &flat(&doc)));
    let svg = dir.join("a.svg");
    vector_io::svg_export::export(&doc, 0, &svg, &Default::default()).unwrap();
    let pdf = dir.join("a.pdf");
    vector_io::pdf::export(&doc, &pdf, &Default::default()).unwrap();
    for f in [svg, pdf] {
        let back = vector_io::open(&f).unwrap();
        let d = differs(&doc, &back);
        assert!(d < 12.0, "{}: {d} of 1000", f.display());
    }
    let emf = vector_io::emf::page_to_emf(&doc, 0, &Default::default());
    let mut back = Document::new(400.0, 400.0);
    let objs = vector_io::emf_import::objects_from_emf(&mut back, &emf).unwrap();
    back.pages[0].layers[0].objects = objs;
    let d = differs(&doc, &back);
    assert!(d < 25.0, "EMF: {d} of 1000");
    // (a CMX copy leaves bitmaps out)
    let doc = drawing(false);
    let (cmx, _) = vector_io::cmx_export::to_bytes(&doc, &Default::default()).unwrap();
    let f = dir.join("a.cmx");
    std::fs::write(&f, cmx).unwrap();
    let back = vector_io::open(&f).unwrap();
    let d = differs(&doc, &back);
    assert!(d < 12.0, "CMX: {d} of 1000");
    let _ = std::fs::remove_dir_all(&dir);
}

/// AnyVector's own file keeps the perspective: the text is still text, and it can be cleared.
#[test]
fn it_is_kept_in_the_drawing() {
    let doc = drawing(true);
    let back = vector_io::native::load_from_bytes(&vector_io::native::save_to_bytes(&doc).unwrap()).unwrap();
    let objects = |d: &Document| d.pages[0].layers[0].objects.clone();
    assert_eq!(objects(&back).len(), 4);
    for (a, b) in objects(&doc).iter().zip(&objects(&back)) {
        // (the last digit of a number may be another one)
        let (p, q) = (a.perspective_corners().unwrap().1, b.perspective_corners().unwrap().1);
        assert!(p.iter().zip(q).all(|(p, q)| (*p - q).hypot() < 1e-9), "{p:?} {q:?}");
    }
    assert!(matches!(&objects(&back)[1].kind, ObjKind::Text(t) if t.content == "Perspective"));
    assert_eq!(differs(&doc, &back), 0.0);
    assert_eq!(objects(&flat(&back)), objects(&flat(&doc)));
}

/// A fountain fill lies over the shape as it is drawn, in the exports as on the screen.
#[test]
fn a_fountain_fill_exports_as_drawn() {
    let mut doc = Document::new(400.0, 400.0);
    let mut o = rect(&mut doc, (100.0, 100.0), 200.0, 200.0, Fill::Gradient(Gradient::linear(Color::BLACK, Color::WHITE)));
    lean(&mut o);
    let box_ = o.world_path().bounding_box();
    assert!(box_.contains(Point::new(200.0, 200.0)));
    doc.pages[0].layers[0].objects = vec![o];
    let back = vector_io::svg_import::document_from_svg(vector_io::svg_export::page_to_svg(&doc, 0, &Default::default()).as_bytes()).unwrap();
    let d = differs(&doc, &back);
    assert!(d < 12.0, "{d} of 1000");
}
