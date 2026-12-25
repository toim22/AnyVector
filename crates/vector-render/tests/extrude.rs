//! Extrusions with every light off are drawn as CorelDRAW draws them: one color, or shaded
//! from the extrusion's color at the object to the shade color at the far end. How they lie
//! over the contents of a PowerClip, and what a bevel looks like (#184).

use kurbo::Affine;
use vector_core::color::Color;
use vector_core::extrude;
use vector_core::object::{CornerType, ExtrudeEffect, ObjKind, Object, RectShape};
use vector_core::style::{Fill, Outline, Style};
use vector_core::text::{CharFormat, TextObj};
use vector_core::Document;

/// A 40 pt square at (20, 100) on a 200 pt page, extruded 80 pt to the right.
fn extruded(color_mode: u8, lights: Vec<(u8, f64)>) -> tiny_skia::Pixmap {
    let mut doc = Document::new(200.0, 200.0);
    let rect = ObjKind::Rect(RectShape { w: 40.0, h: 40.0, radii: [0.0; 4], corner: CornerType::Round });
    let mut style = Style::default();
    style.fill = Fill::Solid(Color::rgb(0, 150, 220));
    style.outline.color = None;
    let mut o = Object::new(doc.new_id(), rect, Affine::translate((20.0, 100.0)), style);
    o.effects.extrude = Some(ExtrudeEffect {
        depth: kurbo::Vec2::new(80.0, 0.0),
        color: Color::rgb(200, 0, 0),
        shade: Color::rgb(0, 0, 60),
        kind: 4,
        color_mode,
        lights,
        scale: Some(1.0),
        ..Default::default()
    });
    doc.pages[0].layers[0].objects.push(o);
    vector_render::render_page_image(&doc, 0, 72.0, Some(Color::WHITE), None, true).unwrap()
}

fn at(p: &tiny_skia::Pixmap, x: u32, y: u32) -> [u8; 3] {
    let c = p.pixel(x, y).unwrap();
    [c.red(), c.green(), c.blue()]
}

fn close(a: [u8; 3], b: [u8; 3], tol: i32) -> bool {
    a.iter().zip(b).all(|(x, y)| (*x as i32 - y as i32).abs() <= tol)
}

#[test]
fn unlit_shading_runs_from_the_object_to_the_far_end() {
    let p = extruded(2, vec![]);
    // the right side, just right of the square and at its far end
    let (near, far) = (at(&p, 62, 101), at(&p, 138, 101));
    assert!(close(near, [200, 0, 0], 30), "near {near:?}");
    assert!(close(far, [0, 0, 60], 30), "far {far:?}");
}

#[test]
fn unlit_solid_and_object_colors_are_flat() {
    let p = extruded(1, vec![]);
    assert!(close(at(&p, 62, 101), [200, 0, 0], 4) && close(at(&p, 138, 101), [200, 0, 0], 4));
    let p = extruded(0, vec![]);
    assert!(close(at(&p, 62, 101), [0, 150, 220], 4) && close(at(&p, 138, 101), [0, 150, 220], 4));
}

/// The contents of a PowerClip lie over the extrusion of its frame, and under one that comes
/// toward the viewer; the sides have the frame's outline.
#[test]
fn an_extruded_powerclip_keeps_its_contents_in_place() {
    let look = |kind: u8| {
        let mut doc = Document::new(200.0, 200.0);
        let square = |doc: &mut Document, at: (f64, f64), w: f64, c: Color, line: f64| {
            let st = Style { fill: Fill::Solid(c), outline: Outline { width: line, color: (line > 0.0).then_some(Color::BLACK), ..Default::default() }, ..Default::default() };
            Object::new(doc.new_id(), ObjKind::Rect(RectShape { w, h: w, radii: [0.0; 4], corner: CornerType::Round }), Affine::translate(at), st)
        };
        let frame = square(&mut doc, (20.0, 100.0), 60.0, Color::rgb(0, 150, 220), 2.0);
        let inside = square(&mut doc, (30.0, 110.0), 40.0, Color::rgb(230, 180, 0), 0.0);
        let mut pc = Object::new(doc.new_id(), ObjKind::PowerClip { frame: Box::new(frame), contents: vec![inside] }, Affine::IDENTITY, Style::default());
        pc.edit_shown(|o| {
            let bb = extrude::base_box(o).unwrap();
            let mut e = ExtrudeEffect::toward(o, bb, bb.center() + kurbo::Vec2::new(200.0, -200.0));
            e.set_percent(bb, 30.0);
            e.set_kind(bb, kind);
            o.effects.extrude = Some(e);
        });
        doc.pages[0].layers[0].objects.push(pc);
        vector_render::render_page_image(&doc, 0, 72.0, Some(Color::WHITE), None, true).unwrap()
    };
    // away from the viewer: the contents, and the sides at the top and the right with their line
    let p = look(0);
    assert!(close(at(&p, 50, 130), [230, 180, 0], 4), "{:?}", at(&p, 50, 130));
    assert!(close(at(&p, 95, 110), [0, 150, 220], 4), "{:?}", at(&p, 95, 110));
    assert!(close(at(&p, 131, 70), [0, 0, 0], 60), "the line at the far end {:?}", at(&p, 131, 70));
    // toward the viewer: the front is over them
    let p = look(1);
    assert!(close(at(&p, 69, 119), [0, 150, 220], 4), "{:?}", at(&p, 69, 119));
    assert!(close(at(&p, 40, 130), [0, 150, 220], 4), "a side {:?}", at(&p, 40, 130));
}

/// A bevel is a rim cut into the object: nothing of it is outside, and Show Bevel Only shows it.
#[test]
fn a_bevel_is_a_rim_inside_the_object() {
    let look = |bevel: Option<(f64, f64)>| {
        let mut doc = Document::new(330.0, 100.0);
        let t = TextObj::artistic("MWAKv", CharFormat { font: "Arial".into(), size: 90.0, bold: true, ..Default::default() });
        let mut o = Object::new(doc.new_id(), ObjKind::Text(t), Affine::translate((10.0, 80.0)), Style { fill: Fill::Solid(Color::rgb(0, 150, 220)), outline: Outline::none(), ..Default::default() });
        let bb = extrude::base_box(&o).unwrap();
        o.effects.extrude = bevel.map(|b| ExtrudeEffect { bevel: Some(b), bevel_only: true, ..ExtrudeEffect::toward(&o, bb, bb.center()) });
        doc.pages[0].layers[0].objects.push(o);
        vector_render::render_page_image(&doc, 0, 144.0, Some(Color::WHITE), None, true).unwrap()
    };
    let (plain, cut) = (look(None), look(Some((4.0, 45.0))));
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/visual");
    std::fs::create_dir_all(&dir).unwrap();
    cut.save_png(dir.join("extrude_bevel.png")).unwrap();
    let count = |f: &dyn Fn([u8; 3], [u8; 3]) -> bool| (0..plain.width() * plain.height()).filter(|i| f(at(&plain, i % plain.width(), i / plain.width()), at(&cut, i % plain.width(), i / plain.width()))).count();
    // (one or two at the edge, depending on the font that stands in for Arial)
    let outside = count(&|a, b| a == [255; 3] && !close(b, a, 20));
    assert!(outside < 4, "{outside} pixels of the bevel outside the letters");
    let (inside, rim) = (count(&|a, _| a == [0, 150, 220]), count(&|a, b| a == [0, 150, 220] && !close(b, a, 20)));
    assert!(rim * 10 > inside * 4 && rim * 10 < inside * 9, "the rim has {rim} of {inside} pixels");
}
