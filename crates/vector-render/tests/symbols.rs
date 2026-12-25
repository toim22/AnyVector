//! Symbols with effects show their objects, and shadows are not cut off at the bounds the export goes by.

use kurbo::{Affine, Vec2};
use vector_core::object::{CornerType, DropShadow, RectShape};
use vector_core::style::Transparency;
use vector_core::{Color, Document, Fill, ObjKind, Object};

fn drawing(change: impl Fn(&mut Object)) -> Document {
    let mut d = Document::new(100.0, 100.0);
    let (a, b) = (d.new_id(), d.new_id());
    let shape = RectShape { w: 40.0, h: 40.0, radii: [0.0; 4], corner: CornerType::Round };
    let mut part = Object::new(a, ObjKind::Rect(shape), Affine::translate((30.0, 30.0)), Default::default());
    part.style.fill = Fill::Solid(Color::BLACK);
    d.symbols.push(vector_core::document::SymbolDef { id: 1, name: "s".into(), objects: vec![part], link: None });
    let mut o = Object::new(b, ObjKind::Symbol(1), Affine::IDENTITY, Default::default());
    change(&mut o);
    d.pages[0].layers.last_mut().unwrap().objects.push(o);
    d
}

/// How dark the middle of the symbol is, 0 to 255.
fn dark(d: &Document) -> u8 {
    let pm = vector_render::render_page_image(d, 0, 72.0, Some(Color::WHITE), None, true).unwrap();
    let c = d.bounds_of(d.pages[0].all_objects().next().unwrap()).center();
    255 - pm.pixel(c.x as u32, c.y as u32).unwrap().red()
}

#[test]
fn a_symbol_with_transparency_or_a_shadow_is_drawn() {
    assert_eq!(dark(&drawing(|_| {})), 255);
    let half = dark(&drawing(|o| o.style.transparency = Transparency::Uniform(50.0)));
    assert!((120..=135).contains(&half), "{half}");
    assert_eq!(dark(&drawing(|o| o.effects.drop_shadow = Some(DropShadow::default()))), 255);
}

#[test]
fn the_bounds_of_a_shadow_take_in_a_wide_outline() {
    let mut d = Document::new(400.0, 400.0);
    let id = d.new_id();
    let shape = RectShape { w: 100.0, h: 100.0, radii: [0.0; 4], corner: CornerType::Round };
    let mut o = Object::new(id, ObjKind::Rect(shape), Affine::translate((150.0, 150.0)), Default::default());
    o.style.outline.width = 40.0;
    o.style.outline.color = Some(Color::BLACK);
    o.effects.drop_shadow = Some(DropShadow { offset: Vec2::new(30.0, 30.0), feather: 4.0, ..Default::default() });
    let (_, at) = vector_render::shadow_image(&d, &o, false, 72.0).unwrap();
    let b = o.visual_bounds();
    assert!(at.x1 >= o.bounds().x1 + 45.0, "as wide as the outline: {at:?}");
    assert!(b.x0 <= at.x0 + 1.0 && b.y0 <= at.y0 + 1.0 && b.x1 >= at.x1 - 1.0 && b.y1 >= at.y1 - 1.0, "{b:?} {at:?}");
    d.pages[0].layers.last_mut().unwrap().objects.push(o);
}
