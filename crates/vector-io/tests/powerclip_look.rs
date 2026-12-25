//! What the exporters get of a PowerClip (#188): its frame's fill, the contents clipped to it, then
//! its outline; what is set on the frame does not reach the contents.

use kurbo::{Affine, Vec2};
use vector_core::color::Color;
use vector_core::object::{BlockShadow, CornerType, ObjKind, Object, RectShape};
use vector_core::style::{Fill, Outline, Style, Transparency};
use vector_core::Document;
use vector_io::flat::{FlatOptions, Flattener, Paint, Prim};

const BLUE: Color = Color::rgb(0, 0, 220);
const YELLOW: Color = Color::rgb(250, 220, 0);
const GREEN: Color = Color::rgb(0, 160, 0);

fn rect(doc: &mut Document, x: f64, y: f64, w: f64, h: f64, c: Color) -> Object {
    let st = Style { fill: Fill::Solid(c), outline: Outline::none(), ..Style::default() };
    let r = RectShape { w, h, radii: [0.0; 4], corner: CornerType::default() };
    Object::new(doc.new_id(), ObjKind::Rect(r), Affine::translate((x, y)), st)
}

/// The primitives of the page, by a word each.
fn words(doc: &Document) -> Vec<String> {
    let opts = FlatOptions { raster_dpi: 72.0, conical_gradients: true, repeat_gradients: true, any_fountain: false, gradient_alpha: true, printing: false, text_as_text: false };
    let mut f = Flattener::new(doc, opts);
    f.page(0);
    let name = |c: Color| match c {
        BLUE => "blue",
        YELLOW => "yellow",
        GREEN => "green",
        Color::BLACK => "black",
        _ => "other",
    };
    f.out
        .iter()
        .map(|p| match p {
            Prim::Fill { paint: Paint::Solid(c), .. } => format!("fill {}", name(*c)),
            Prim::Stroke { color, .. } => format!("stroke {}", name(*color)),
            Prim::BeginGroup { opacity, .. } => format!("group {opacity:.2}"),
            Prim::EndGroup => "end group".into(),
            Prim::BeginClip { .. } => "clip".into(),
            Prim::EndClip => "end clip".into(),
            Prim::Raster { .. } => "raster".into(),
            p => format!("{p:?}"),
        })
        .collect()
}

fn doc_with(f: impl FnOnce(&mut Object)) -> Document {
    let mut doc = Document::new(400.0, 400.0);
    let frame = rect(&mut doc, 100.0, 100.0, 200.0, 200.0, BLUE);
    let inside = rect(&mut doc, 60.0, 150.0, 140.0, 100.0, YELLOW);
    let mut pc = Object::new(doc.new_id(), ObjKind::PowerClip { frame: Box::new(frame), contents: vec![inside] }, Affine::IDENTITY, Style::default());
    pc.edit_shown(|o| o.style.outline = Outline { width: 4.0, color: Some(Color::BLACK), ..Outline::default() });
    pc.edit_shown(f);
    doc.pages[0].layers[0].objects.push(pc);
    doc
}

/// A clip is a path for the nonzero rule: it leaves out the hole of a ring too.
#[test]
fn a_frame_with_a_hole_clips_like_its_fill() {
    use vector_core::geom::contains;
    let doc = doc_with(|o| {
        let ring = kurbo::BezPath::from_svg("M100 100 H300 V300 H100 Z M150 170 H250 V230 H150 Z").unwrap();
        (o.kind, o.transform) = (ObjKind::Path(vector_core::path::NodePath::from_bez(&ring)), Affine::IDENTITY);
    });
    let opts = FlatOptions { raster_dpi: 72.0, conical_gradients: true, repeat_gradients: true, any_fountain: false, gradient_alpha: true, printing: false, text_as_text: false };
    let mut f = Flattener::new(&doc, opts);
    f.page(0);
    let clip = f.out.iter().find_map(|p| if let Prim::BeginClip { path } = p { Some(path) } else { None }).unwrap();
    let inside = |x: f64, y: f64| contains(clip, kurbo::Point::new(x, y), false);
    assert_eq!((inside(120.0, 200.0), inside(200.0, 200.0), inside(200.0, 280.0), inside(90.0, 200.0)), (true, false, true, false));
}

#[test]
fn a_powerclips_frame_is_exported_around_its_contents() {
    assert_eq!(words(&doc_with(|_| {})), ["fill blue", "clip", "fill yellow", "end clip", "stroke black"]);
    // the transparency of the frame is on its fill and on its outline, not on the contents
    let d = doc_with(|o| o.style.transparency = Transparency::Uniform(50.0));
    assert_eq!(words(&d), ["group 0.50", "fill blue", "end group", "clip", "fill yellow", "end clip", "group 0.50", "stroke black", "end group"]);
    // the block shadow lies under everything, once
    let d = doc_with(|o| o.effects.block_shadow = Some(BlockShadow { offset: Vec2::new(40.0, 40.0), color: GREEN, ..Default::default() }));
    assert_eq!(words(&d), ["fill green", "fill blue", "clip", "fill yellow", "end clip", "stroke black"]);
    // an outline behind the fill is behind the contents
    let d = doc_with(|o| o.style.outline.behind_fill = true);
    assert_eq!(words(&d), ["stroke black", "fill blue", "clip", "fill yellow", "end clip"]);
}
