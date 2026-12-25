//! What is done to a PowerClip is drawn on its frame: its transparency and its effects leave the
//! contents as they are, and its outline lies over them (#188).

use kurbo::{Affine, Vec2};
use vector_core::color::Color;
use vector_core::object::{BlockShadow, ContourDir, ContourEffect, CornerType, DropShadow, LensEffect, LensKind, ObjKind, Object, RectShape};
use vector_core::style::{Fill, Outline, Style, Transparency};
use vector_core::Document;

const BLUE: Color = Color::rgb(0, 0, 220);
const YELLOW: Color = Color::rgb(250, 220, 0);

fn rect(doc: &mut Document, x: f64, y: f64, w: f64, h: f64, c: Color) -> Object {
    let st = Style { fill: Fill::Solid(c), outline: Outline::none(), ..Style::default() };
    let r = RectShape { w, h, radii: [0.0; 4], corner: CornerType::default() };
    Object::new(doc.new_id(), ObjKind::Rect(r), Affine::translate((x, y)), st)
}

/// A yellow rectangle (60..200, 150..250) in a blue frame (100..300 both ways) on a 400 pt page.
fn clip() -> (Document, Object) {
    let mut doc = Document::new(400.0, 400.0);
    let frame = rect(&mut doc, 100.0, 100.0, 200.0, 200.0, BLUE);
    let inside = rect(&mut doc, 60.0, 150.0, 140.0, 100.0, YELLOW);
    let pc = Object::new(doc.new_id(), ObjKind::PowerClip { frame: Box::new(frame), contents: vec![inside] }, Affine::IDENTITY, Style::default());
    (doc, pc)
}

/// The page at 72 dpi on white, read by point.
fn draw(mut doc: Document, o: Object) -> impl Fn(f64, f64) -> (u8, u8, u8) {
    doc.pages[0].layers[0].objects.push(o);
    let pm = vector_render::render_page_image(&doc, 0, 72.0, Some(Color::WHITE), None, true).unwrap();
    move |x, y| {
        let c = pm.pixel(x as u32, y as u32).unwrap();
        (c.red(), c.green(), c.blue())
    }
}

fn near(a: (u8, u8, u8), b: (u8, u8, u8)) -> bool {
    a.0.abs_diff(b.0) < 6 && a.1.abs_diff(b.1) < 6 && a.2.abs_diff(b.2) < 6
}

#[test]
fn a_transparent_powerclip_keeps_its_contents_opaque() {
    let (doc, mut pc) = clip();
    pc.edit_shown(|o| {
        o.style.transparency = Transparency::Uniform(50.0);
        o.style.outline = Outline { width: 10.0, color: Some(Color::BLACK), ..Outline::default() };
    });
    let px = draw(doc, pc);
    assert_eq!(px(150.0, 200.0), (250, 220, 0), "the contents");
    assert!(near(px(250.0, 200.0), (127, 127, 237)), "the frame's fill lets the page through: {:?}", px(250.0, 200.0));
    // the outline, half on the contents and half outside the frame, lies over both
    assert!(near(px(102.0, 200.0), (125, 110, 0)), "{:?}", px(102.0, 200.0));
    assert!(near(px(97.0, 200.0), (127, 127, 127)), "{:?}", px(97.0, 200.0));
    assert_eq!(px(80.0, 200.0), (255, 255, 255), "the contents stay clipped");
}

/// The contents show where the frame's fill does: not in the hole of a ring, whichever way round it runs.
#[test]
fn a_frame_with_a_hole_shows_no_contents_there() {
    for even_odd in [true, false] {
        let (doc, mut pc) = clip();
        pc.edit_shown(|o| {
            let ring = kurbo::BezPath::from_svg("M100 100 H300 V300 H100 Z M150 170 H250 V230 H150 Z").unwrap();
            (o.kind, o.transform) = (ObjKind::Path(vector_core::path::NodePath::from_bez(&ring)), Affine::IDENTITY);
            o.style.even_odd = even_odd;
        });
        let at = kurbo::Point::new(170.0, 200.0);
        assert_eq!(doc.powerclip_content_at(&pc, at, 0.0, false).is_some(), !even_odd);
        assert!(doc.powerclip_content_at(&pc, kurbo::Point::new(120.0, 200.0), 0.0, false).is_some());
        let px = draw(doc, pc);
        assert_eq!(px(120.0, 200.0), (250, 220, 0), "the contents");
        assert_eq!(px(at.x, at.y), if even_odd { (255, 255, 255) } else { (250, 220, 0) });
        assert_eq!(px(280.0, 200.0), (0, 0, 220), "the frame");
    }
}

#[test]
fn a_powerclips_effects_are_not_drawn_over_its_contents() {
    let green = Color::rgb(0, 160, 0);
    let (doc, mut pc) = clip();
    pc.edit_shown(|o| {
        o.style.outline = Outline { width: 4.0, color: Some(Color::BLACK), ..Outline::default() };
        o.effects.block_shadow = Some(BlockShadow { offset: Vec2::new(40.0, 40.0), color: green, ..Default::default() });
    });
    let px = draw(doc, pc);
    assert_eq!(px(150.0, 200.0), (250, 220, 0), "the contents");
    assert_eq!(px(250.0, 200.0), (0, 0, 220), "the frame");
    assert_eq!(px(325.0, 300.0), (0, 160, 0), "the block shadow behind it");
    // a lens on the frame changes what lies behind the PowerClip, not its contents
    let (doc, mut pc) = clip();
    pc.edit_shown(|o| {
        o.style.outline = Outline { width: 4.0, color: Some(Color::BLACK), ..Outline::default() };
        o.effects.lens = Some(LensEffect { rate: -50.0, ..LensEffect::new(LensKind::Brighten) });
    });
    let px = draw(doc, pc);
    assert_eq!(px(150.0, 200.0), (250, 220, 0), "the contents");
    let page = px(250.0, 200.0);
    assert!(page.0 < 200 && page.0 == page.2, "the page, darker, seen through the frame: {page:?}");
    assert_eq!(px(200.0, 100.0), (0, 0, 0), "the outline over it");
}

/// The drop shadow is that of the frame's shape: a contour, a block shadow or an extrusion of the
/// PowerClip casts none, as with any other object.
#[test]
fn what_is_drawn_round_a_powerclip_casts_no_shadow() {
    let shadow = |change: &dyn Fn(&mut Object)| {
        let (doc, mut pc) = clip();
        pc.edit_shown(|o| {
            o.effects.drop_shadow = Some(DropShadow { offset: Vec2::new(-90.0, 90.0), feather: 0.0, opacity: 100.0, color: Color::BLACK, ..Default::default() });
            change(o);
        });
        let px = draw(doc, pc);
        // left of the frame and below it only the shadow is seen
        (0..400).flat_map(|y| (0..60).map(move |x| (x, y))).filter(|(x, y)| px(*x as f64, *y as f64) == (0, 0, 0)).count()
    };
    let plain = shadow(&|_| {});
    assert!((plain as i32 - 50 * 200).abs() < 300, "{plain}");
    assert_eq!(shadow(&|o| o.effects.contour = Some(ContourEffect { steps: 2, offset: 10.0, dir: ContourDir::Outside, ..Default::default() })), plain);
    assert_eq!(shadow(&|o| o.effects.block_shadow = Some(BlockShadow { offset: Vec2::new(60.0, -40.0), color: YELLOW, ..Default::default() })), plain);
    let extrude = |o: &mut Object| {
        let bb = vector_core::extrude::base_box(o).unwrap();
        o.effects.extrude = Some(vector_core::object::ExtrudeEffect::toward(o, bb, bb.center() + Vec2::new(150.0, -150.0)));
    };
    assert_eq!(shadow(&extrude), plain);
}

#[test]
fn a_powerclip_casts_one_shadow_under_everything() {
    let (doc, mut pc) = clip();
    pc.edit_shown(|o| {
        o.style.outline = Outline { width: 4.0, color: Some(Color::BLACK), ..Outline::default() };
        o.effects.drop_shadow = Some(DropShadow { offset: Vec2::new(30.0, 30.0), feather: 0.0, opacity: 50.0, ..Default::default() });
    });
    let at = |o: &Object| {
        let px = draw(doc.clone(), o.clone());
        (px(150.0, 200.0), px(250.0, 200.0), px(320.0, 250.0))
    };
    let (inside, frame, shadow) = at(&pc);
    assert_eq!((inside, frame), ((250, 220, 0), (0, 0, 220)));
    assert!(near(shadow, (127, 127, 127)), "the shadow at its opacity, once: {shadow:?}");
    // a frame drawn with its own shadow before it became one (older drawings) looks the same
    let s = pc.effects.drop_shadow.take();
    let ObjKind::PowerClip { frame: f, .. } = &mut pc.kind else { panic!() };
    f.effects.drop_shadow = s;
    assert_eq!(at(&pc), (inside, frame, shadow));
}
