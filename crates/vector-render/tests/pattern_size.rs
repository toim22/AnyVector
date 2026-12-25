//! Pattern fills keep the size of their tiles however large they are drawn.

use kurbo::{Affine, Rect};
use vector_core::color::Color;
use vector_core::document::Document;
use vector_core::object::{CornerType, ObjKind, Object, RectShape};
use vector_core::style::{Fill, Outline, PatternFill, PatternKind, Style};

#[test]
fn a_pattern_tile_has_its_size_at_every_zoom() {
    let mut doc = Document::new(200.0, 200.0);
    let checker = PatternFill { kind: PatternKind::Checker, fg: Color::BLACK, bg: Color::WHITE, tile: 40.0, angle: 0.0, image: None, transform_with_object: true, vector: false, mirror: 0, source: None };
    let style = Style { fill: Fill::Pattern(checker), outline: Outline::none(), ..Default::default() };
    let shape = ObjKind::Rect(RectShape { w: 160.0, h: 160.0, radii: [0.0; 4], corner: CornerType::Round });
    doc.pages[0].layers[0].objects.push(Object::new(1, shape, Affine::IDENTITY, style));
    let area = Rect::new(0.0, 0.0, 100.0, 30.0);
    // at 30 pixels a point a tile is 1200 pixels wide
    for scale in [1.0, 5.0, 30.0] {
        let px = vector_render::render_page_image(&doc, 0, scale * 72.0, Some(Color::WHITE), Some(area), true).unwrap();
        let dark = |x: f64| px.pixel((x * scale) as u32, (10.0 * scale) as u32).unwrap().red() < 128;
        // the left half of each tile is black up here
        assert_eq!([10.0, 30.0, 50.0, 70.0, 90.0].map(dark), [true, false, true, false, true], "{scale} pixels a point");
    }
}
