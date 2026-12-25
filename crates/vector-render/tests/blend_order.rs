//! The end of a blend that is on top is drawn on top, the steps going down to the other one (#185).

use kurbo::Affine;
use vector_core::color::Color;
use vector_core::object::{CornerType, ObjKind, Object, RectShape};
use vector_core::style::{Fill, Outline, Style};
use vector_core::{ops, Document};

const CYAN: Color = Color::rgb(0, 200, 220);
const ORANGE: Color = Color::rgb(240, 140, 0);

fn square(doc: &mut Document, x: f64, y: f64, size: f64, c: Color) -> Object {
    let st = Style { fill: Fill::Solid(c), outline: Outline::none(), ..Style::default() };
    Object::new(doc.new_id(), ObjKind::Rect(RectShape { w: size, h: size, radii: [0.0; 4], corner: CornerType::default() }), Affine::translate((x, y)), st)
}

#[test]
fn a_blend_is_drawn_from_its_lower_end_to_the_one_on_top() {
    // the scene of the report: a small orange square behind a larger cyan one
    let mut doc = Document::new(400.0, 400.0);
    let (orange, cyan) = (square(&mut doc, 180.0, 80.0, 100.0, ORANGE), square(&mut doc, 100.0, 120.0, 160.0, CYAN));
    let (o, c) = (orange.id, cyan.id);
    doc.pages[0].layers[0].objects.extend([orange, cyan]);
    let bl = ops::create_blend(&mut doc, c, o, 6).unwrap();
    let at = |doc: &Document, x: u32, y: u32| {
        let pm = vector_render::render_page_image(doc, 0, 72.0, Some(Color::WHITE), None, true).unwrap();
        let p = pm.pixel(x, y).unwrap();
        (p.red(), p.green(), p.blue())
    };
    // a point on both ends and every step, one on the steps and the orange end only
    let (all, steps) = ((200, 150), (230, 110));
    assert_eq!(at(&doc, all.0, all.1), (0, 200, 220), "the cyan start was in front and stays there");
    let near = at(&doc, steps.0, steps.1);
    ops::reverse_order(&mut doc, &[bl]);
    assert_eq!(at(&doc, all.0, all.1), (240, 140, 0), "the orange end on top");
    assert_eq!(at(&doc, steps.0, steps.1), (240, 140, 0));
    assert!(near != (240, 140, 0) && near != (0, 200, 220), "a step over the orange end: {near:?}");
}
