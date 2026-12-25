//! Objects in perspective (#189) are drawn on the plane their corners make: bitmaps too, which
//! tiny-skia can only place with affine maps.

use kurbo::{Affine, Point, Rect, Shape, Vec2};
use std::sync::Arc;
use vector_core::color::Color;
use vector_core::document::ImageData;
use vector_core::object::{CornerType, DropShadow, ImageObj, ObjKind, Object, RectShape};
use vector_core::style::{Fill, Outline, Style};
use vector_core::text::{CharFormat, TextObj};
use vector_core::Document;
use vector_render::{RenderOptions, Renderer};

const RED: Color = Color::rgb(220, 0, 0);
const GREEN: Color = Color::rgb(0, 160, 0);
const BLUE: Color = Color::rgb(0, 0, 220);
const YELLOW: Color = Color::rgb(240, 220, 0);

/// The upper side of a 200 x 200 pt box at (100, 100) is far away: 80 pt wide.
const ROAD: [Point; 4] = [Point::new(160.0, 120.0), Point::new(240.0, 120.0), Point::new(300.0, 300.0), Point::new(100.0, 300.0)];

/// A page of 400 x 400 pt with one object, in the road's perspective.
fn page(kind: ObjKind, st: Style, at: (f64, f64)) -> Document {
    let mut doc = Document::new(400.0, 400.0);
    let mut o = Object::new(doc.new_id(), kind, Affine::translate(at), st);
    assert!(o.add_perspective() && o.set_perspective_corners(ROAD));
    doc.pages[0].layers[0].objects.push(o);
    doc
}

fn square() -> (ObjKind, Style) {
    let st = Style { fill: Fill::Solid(RED), outline: Outline::none(), ..Style::default() };
    (ObjKind::Rect(RectShape { w: 200.0, h: 200.0, radii: [0.0; 4], corner: CornerType::default() }), st)
}

/// The bitmap has a color in each quarter: red and green above blue and yellow.
fn quarters() -> Document {
    let n = 200;
    let rgba: Vec<u8> = (0..n * n)
        .flat_map(|i| {
            let c = [RED, GREEN, BLUE, YELLOW][(i / n >= n / 2) as usize * 2 + (i % n >= n / 2) as usize];
            [c.r, c.g, c.b, 255]
        })
        .collect();
    let st = Style { fill: Fill::None, outline: Outline::none(), ..Style::default() };
    let mut doc = page(ObjKind::Image(ImageObj { image: 0, w: 200.0, h: 200.0, crop: [0.0, 0.0, 1.0, 1.0], adjust: Default::default() }), st, (100.0, 100.0));
    let data = ImageData { width: n as u32, height: n as u32, rgba: Arc::new(rgba), encoded: Default::default(), format: "png".into(), name: "quarters".into() };
    let id = doc.add_image(data);
    if let ObjKind::Image(i) = &mut doc.pages[0].layers[0].objects[0].kind {
        i.image = id;
    }
    doc
}

fn render(doc: &Document, dpi: f64) -> impl Fn(f64, f64) -> Color {
    let pm = vector_render::render_page_image(doc, 0, dpi, Some(Color::WHITE), None, true).unwrap();
    move |x, y| {
        let c = pm.pixel((x * dpi / 72.0) as u32, (y * dpi / 72.0) as u32).unwrap();
        Color::rgb(c.red(), c.green(), c.blue())
    }
}

/// The quarters meet where the diagonals of the corners cross, much nearer to the far side than to
/// the near one (an envelope would have them meet half way).
#[test]
fn a_bitmap_lies_on_the_plane() {
    let doc = quarters();
    // (200, 171.4); drawn larger and smaller than it is
    for dpi in [72.0, 216.0, 24.0] {
        let px = render(&doc, dpi);
        assert_eq!([px(185.0, 160.0), px(215.0, 160.0), px(185.0, 185.0), px(215.0, 185.0)], [RED, GREEN, BLUE, YELLOW], "{dpi} dpi");
        assert_eq!([px(120.0, 290.0), px(280.0, 290.0)], [BLUE, YELLOW]);
        // nothing where the flat bitmap was
        assert_eq!([px(110.0, 110.0), px(290.0, 110.0), px(110.0, 200.0), px(290.0, 200.0)], [Color::WHITE; 4]);
    }
}

/// Shapes, their outlines and their shadows.
#[test]
fn a_shape_with_its_outline_and_shadow() {
    let (kind, mut st) = square();
    st.outline = Outline { color: Some(Color::BLACK), width: 6.0, ..Outline::none() };
    let mut doc = page(kind, st, (100.0, 100.0));
    let px = render(&doc, 72.0);
    assert_eq!([px(200.0, 200.0), px(150.0, 280.0)], [RED; 2]);
    // on the slanted sides, as wide as on the others
    assert_eq!([px(130.0, 210.0), px(270.0, 210.0), px(200.0, 120.0), px(200.0, 300.0)], [Color::BLACK; 4]);
    assert_eq!([px(125.0, 210.0), px(200.0, 115.0), px(200.0, 305.0)], [Color::WHITE; 3]);
    let o = &mut doc.pages[0].layers[0].objects[0];
    o.style.outline = Outline::none();
    o.effects.drop_shadow = Some(DropShadow { offset: Vec2::new(60.0, 0.0), feather: 0.0, opacity: 100.0, ..Default::default() });
    let px = render(&doc, 72.0);
    assert_eq!(px(200.0, 200.0), RED);
    assert_eq!(px(310.0, 260.0), Color::BLACK);
    // where the shadow of the flat square would be
    assert_eq!(px(350.0, 130.0), Color::WHITE);
}

/// Text stays text and is drawn between the corners, smaller where it is farther away.
#[test]
fn text_between_the_corners() {
    let st = Style { fill: Fill::Solid(BLUE), outline: Outline::none(), ..Style::default() };
    let doc = page(ObjKind::Text(TextObj::artistic("HHH\nHHH\nHHH\nHHH", CharFormat { size: 60.0, ..Default::default() })), st, (100.0, 100.0));
    let o = &doc.pages[0].layers[0].objects[0];
    assert!(matches!(o.kind, ObjKind::Text(_)));
    let ink = o.world_path().bounding_box();
    let pm = vector_render::render_page_image(&doc, 0, 72.0, Some(Color::WHITE), None, true).unwrap();
    // the first and last blue pixel of a row
    let row = |y: u32| -> Option<(u32, u32)> {
        let on: Vec<u32> = (0..pm.width()).filter(|x| pm.pixel(*x, y).unwrap().red() < 90).collect();
        Some((*on.first()?, *on.last()?))
    };
    let rows: Vec<(u32, (u32, u32))> = (0..pm.height()).filter_map(|y| Some((y, row(y)?))).collect();
    let (top, bottom) = (rows[0], rows[rows.len() - 1]);
    assert!((top.0 as f64 - ink.y0).abs() < 2.0 && (bottom.0 as f64 - ink.y1).abs() < 2.0, "{top:?} {bottom:?} {ink:?}");
    assert!((top.1 .1 - top.1 .0) as f64 * 1.8 < (bottom.1 .1 - bottom.1 .0) as f64, "{top:?} {bottom:?}");
}

/// Wireframe and the draft of a drag show the same place.
#[test]
fn wireframe_and_draft() {
    let doc = quarters();
    let draw = |opts: RenderOptions| {
        let mut pm = tiny_skia::Pixmap::new(400, 400).unwrap();
        pm.fill(tiny_skia::Color::WHITE);
        Renderer::new().render_page(&doc, 0, Affine::IDENTITY, &mut pm, &opts);
        pm
    };
    let dark = |pm: &tiny_skia::Pixmap, r: Rect| (r.y0 as u32..r.y1 as u32).any(|y| (r.x0 as u32..r.x1 as u32).any(|x| pm.pixel(x, y).unwrap().green() < 160));
    let wire = draw(RenderOptions { wireframe: true, draw_page: false, ..Default::default() });
    assert!(dark(&wire, Rect::new(126.0, 206.0, 134.0, 214.0)), "the slanted side");
    assert!(!dark(&wire, Rect::new(96.0, 100.0, 115.0, 220.0)), "the side of the flat bitmap");
    let draft = draw(RenderOptions { draft: true, draw_page: false, ..Default::default() });
    let c = draft.pixel(185, 160).unwrap();
    assert_eq!([c.red(), c.green(), c.blue()], [RED.r, RED.g, RED.b]);
}
