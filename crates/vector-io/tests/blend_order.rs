//! The exporters write a blend from its lower end to the one on top (#185), and its steps as the
//! curves they are (#167).

use kurbo::{Affine, BezPath, PathSeg};
use vector_core::color::Color;
use vector_core::object::{blend_steps, CornerType, EllipseKind, EllipseShape, ObjKind, Object, RectShape};
use vector_core::style::{Fill, Outline, Style};
use vector_core::{ops, Document};
use vector_io::flat::{FlatOptions, Flattener, Paint, Prim};

const CYAN: Color = Color::rgb(0, 200, 220);
const ORANGE: Color = Color::rgb(240, 140, 0);

fn square(doc: &mut Document, x: f64, y: f64, size: f64, c: Color) -> Object {
    let st = Style { fill: Fill::Solid(c), outline: Outline::none(), ..Style::default() };
    Object::new(doc.new_id(), ObjKind::Rect(RectShape { w: size, h: size, radii: [0.0; 4], corner: CornerType::default() }), Affine::translate((x, y)), st)
}

#[test]
fn the_exports_stack_a_blend_as_it_is_drawn() {
    let mut doc = Document::new(400.0, 400.0);
    let (cyan, orange) = (square(&mut doc, 100.0, 120.0, 160.0, CYAN), square(&mut doc, 180.0, 80.0, 100.0, ORANGE));
    let (c, o) = (cyan.id, orange.id);
    doc.pages[0].layers[0].objects.extend([cyan, orange]);
    let bl = ops::create_blend(&mut doc, c, o, 3).unwrap();
    // SVG, PDF, EMF, CMX and printing all go through the flattener
    let flat = |doc: &Document| {
        let mut f = Flattener::new(doc, FlatOptions { raster_dpi: 72.0, conical_gradients: true, repeat_gradients: true, any_fountain: false, gradient_alpha: true, printing: false, text_as_text: false });
        f.page(0);
        let colors: Vec<Color> = f.out.iter().filter_map(|p| if let Prim::Fill { paint: Paint::Solid(c), .. } = p { Some(*c) } else { None }).collect();
        colors
    };
    let cut = |doc: &Document| vector_io::cutter::collect(doc, 0, None).iter().filter_map(|s| s.fill).collect::<Vec<Color>>();
    let up = flat(&doc);
    assert_eq!((up.len(), up[0], up[4]), (5, CYAN, ORANGE));
    assert_eq!(cut(&doc), up);
    ops::reverse_order(&mut doc, &[bl]);
    let down: Vec<Color> = up.iter().rev().copied().collect();
    assert_eq!(flat(&doc), down);
    assert_eq!(cut(&doc), down);
    let svg = vector_io::svg_export::page_to_svg(&doc, 0, &Default::default());
    let find = |c: &str| svg.to_lowercase().find(c).unwrap_or_else(|| panic!("no {c} in the SVG"));
    assert!(find("#f08c00") < find("#00c8dc"), "the orange end is written first, the cyan one over it");
}

/// Between a circle and an oval every step is written as four curves, the same as the page shows.
#[test]
fn the_exports_write_the_steps_of_ovals_as_curves() {
    let mut doc = Document::new(600.0, 600.0);
    let mut oval = |x: f64, rx: f64, ry: f64| {
        let e = EllipseShape { w: 2.0 * rx, h: 2.0 * ry, kind: EllipseKind::Ellipse, start: 0.0, end: 0.0, clockwise: false };
        let st = Style { fill: Fill::Solid(CYAN), outline: Outline::none(), ..Style::default() };
        let id = doc.new_id();
        doc.pages[0].layers[0].objects.push(Object::new(id, ObjKind::Ellipse(e), Affine::translate((x - rx, 300.0 - ry)), st));
        id
    };
    let (a, b) = (oval(60.0, 6.0, 6.0), oval(500.0, 6.4, 31.8));
    let bl = ops::create_blend(&mut doc, a, b, 20).unwrap();
    let ObjKind::Blend(blend) = &doc.find(bl).unwrap().kind else { panic!("no blend") };
    let shown: Vec<BezPath> = blend_steps(blend, || 0).iter().map(|o| o.world_path()).collect();
    assert_eq!(shown.len(), 20);
    assert!(shown.iter().all(|p| p.segments().count() == 4 && p.segments().all(|s| matches!(s, PathSeg::Cubic(_)))));
    // SVG, PDF, EMF, CMX and printing
    let mut f = Flattener::new(&doc, FlatOptions { raster_dpi: 72.0, conical_gradients: true, repeat_gradients: true, any_fountain: false, gradient_alpha: true, printing: false, text_as_text: false });
    f.page(0);
    let flat: Vec<BezPath> = f.out.iter().filter_map(|p| if let Prim::Fill { path, .. } = p { Some(path.clone()) } else { None }).collect();
    assert_eq!((flat.len(), &flat[1..21]), (22, &shown[..]));
    // DXF, PLT and the cutter
    let cut: Vec<BezPath> = vector_io::cutter::collect(&doc, 0, None).into_iter().map(|s| s.path).collect();
    assert_eq!((cut.len(), &cut[1..21]), (22, &shown[..]));
    let svg = vector_io::svg_export::page_to_svg(&doc, 0, &Default::default());
    let drawn: Vec<&str> = svg.split(" d=\"").skip(1).filter_map(|s| s.split('"').next()).collect();
    assert_eq!(drawn.len(), 22);
    assert!(drawn.iter().all(|d| d.matches('C').count() == 4 && !d.contains('L')), "{drawn:?}");
}
