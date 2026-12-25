//! Whose look an object has (#188): coloring a group, a blend or a PowerClip reaches what is seen of
//! it and never a PowerClip's contents; effects and transparency of a PowerClip are its frame's.

use kurbo::{Affine, Vec2};
use vector_core::look;
use vector_core::object::*;
use vector_core::ops;
use vector_core::style::*;
use vector_core::{Color, Document, ObjId};

const YELLOW: Color = Color::rgb(255, 230, 0);
const BLUE: Color = Color::rgb(0, 60, 200);
const RED: Color = Color::rgb(220, 30, 30);
const GREEN: Color = Color::rgb(20, 160, 60);

fn rect(doc: &mut Document, x: f64, y: f64, w: f64, h: f64, c: Color) -> Object {
    Object::new(doc.new_id(), ObjKind::Rect(RectShape { w, h, radii: [0.0; 4], corner: CornerType::Round }), Affine::translate((x, y)), Style::filled(c))
}

fn place(doc: &mut Document, o: Object) -> ObjId {
    let id = o.id;
    doc.pages[0].layers[0].objects.push(o);
    id
}

/// A blue square at (100, 100) holding a yellow one, made with the command.
fn powerclip(doc: &mut Document) -> ObjId {
    let (f, c) = (rect(doc, 100.0, 100.0, 100.0, 100.0, BLUE), rect(doc, 60.0, 140.0, 80.0, 40.0, YELLOW));
    let (f, c) = (place(doc, f), place(doc, c));
    ops::powerclip(doc, &[c], f).unwrap()
}

fn parts(o: &Object) -> (&Object, &[Object]) {
    match &o.kind {
        ObjKind::PowerClip { frame, contents } => (frame, contents),
        k => panic!("not a PowerClip: {}", k.type_name()),
    }
}

fn paint(o: &mut Object, c: Color) {
    o.each_styled(&mut |x| x.style.fill = Fill::Solid(c));
}

#[test]
fn a_powerclip_is_colored_on_its_frame_only() {
    let mut doc = Document::default();
    let id = powerclip(&mut doc);
    let before = doc.find(id).unwrap().clone();
    assert_eq!(before.look().style.fill, Fill::Solid(BLUE), "the look is the frame's");
    paint(doc.find_mut(id).unwrap(), RED);
    let o = doc.find(id).unwrap();
    assert_eq!(o.look().style.fill, Fill::Solid(RED));
    assert_eq!(parts(o).1, parts(&before).1, "the contents keep everything they had");
    assert_eq!(o.style, before.style, "the PowerClip's own style is never drawn, so it is left alone");
    // Extract Contents gives the contents back as they went in
    let out = ops::extract_powerclip(&mut doc, id);
    assert_eq!(doc.find(out[0]).unwrap().style.fill, Fill::Solid(YELLOW));
}

#[test]
fn a_powerclip_in_a_group_or_in_another_one_keeps_its_contents() {
    let mut doc = Document::default();
    let inner = powerclip(&mut doc);
    let before = doc.find(inner).unwrap().clone();
    let r = rect(&mut doc, 300.0, 100.0, 50.0, 50.0, GREEN);
    let r = place(&mut doc, r);
    let g = ops::group(&mut doc, &[inner, r]).unwrap();
    paint(doc.find_mut(g).unwrap(), RED);
    let (pc, r2) = (doc.find(inner).unwrap(), doc.find(r).unwrap());
    assert_eq!((parts(pc).0.style.fill.clone(), r2.style.fill.clone()), (Fill::Solid(RED), Fill::Solid(RED)), "the group's rectangle and the frame");
    assert_eq!(parts(pc).1, parts(&before).1);
    // the group inside a PowerClip: nothing of it changes
    let outer = rect(&mut doc, 50.0, 50.0, 400.0, 200.0, GREEN);
    let outer = place(&mut doc, outer);
    let whole = ops::powerclip(&mut doc, &[g], outer).unwrap();
    let held = parts(doc.find(whole).unwrap()).1.to_vec();
    paint(doc.find_mut(whole).unwrap(), YELLOW);
    let o = doc.find(whole).unwrap();
    assert_eq!(o.look().style.fill, Fill::Solid(YELLOW));
    assert_eq!(parts(o).1, &held[..]);
}

#[test]
fn a_blend_is_colored_on_its_controls_and_not_on_its_path() {
    let mut doc = Document::default();
    let (a, b) = (rect(&mut doc, 0.0, 0.0, 20.0, 20.0, YELLOW), rect(&mut doc, 200.0, 0.0, 20.0, 20.0, BLUE));
    let (a, b) = (place(&mut doc, a), place(&mut doc, b));
    let id = ops::create_blend(&mut doc, a, b, 3).unwrap();
    let path = rect(&mut doc, 0.0, 100.0, 300.0, 50.0, GREEN);
    if let ObjKind::Blend(x) = &mut doc.find_mut(id).unwrap().kind {
        x.path = Some(BlendPath { obj: Box::new(path), full: false, rotate: false });
    }
    paint(doc.find_mut(id).unwrap(), RED);
    let ObjKind::Blend(x) = &doc.find(id).unwrap().kind else { panic!() };
    assert_eq!((x.start.style.fill.clone(), x.end.style.fill.clone()), (Fill::Solid(RED), Fill::Solid(RED)));
    assert_eq!(x.path.as_ref().unwrap().obj.style.fill, Fill::Solid(GREEN), "the path is a line of its own");
}

#[test]
fn effects_and_transparency_of_a_powerclip_are_its_frames() {
    let mut doc = Document::default();
    let id = powerclip(&mut doc);
    let before = doc.find(id).unwrap().clone();
    let block = BlockShadow { offset: Vec2::new(10.0, 10.0), ..Default::default() };
    doc.find_mut(id).unwrap().edit_shown(|o| {
        o.style.transparency = Transparency::Uniform(40.0);
        o.effects.block_shadow = Some(block.clone());
        o.effects.bitmap.push(BitmapEffect::new("Invert"));
    });
    let o = doc.find(id).unwrap();
    let (frame, contents) = parts(o);
    assert_eq!(frame.style.transparency, Transparency::Uniform(40.0));
    assert_eq!((frame.effects.block_shadow.as_ref(), frame.effects.bitmap.len()), (Some(&block), 1));
    assert_eq!((contents, &o.style, &o.effects), (parts(&before).1, &before.style, &before.effects), "nothing on the contents or the PowerClip");
    let s = o.shown();
    assert_eq!((&s.style.transparency, s.effects.block_shadow.as_ref(), s.id), (&Transparency::Uniform(40.0), Some(&block), frame.id));
}

#[test]
fn what_a_powerclip_already_has_as_a_whole_stays_there() {
    // as in a drawing of an older version, or a clipped group of an SVG file with an opacity
    let mut doc = Document::default();
    let id = powerclip(&mut doc);
    doc.find_mut(id).unwrap().style.transparency = Transparency::Uniform(50.0);
    let o = doc.find(id).unwrap();
    assert_eq!((&o.shown().style.transparency, &o.shown().style.fill), (&Transparency::Uniform(50.0), &Fill::Solid(BLUE)), "shown with the frame's fill");
    doc.find_mut(id).unwrap().edit_shown(|o| {
        o.style.transparency = Transparency::Uniform(20.0);
        o.style.merge = MergeMode::Multiply;
    });
    let o = doc.find(id).unwrap();
    assert_eq!((&o.style.transparency, &parts(o).0.style.transparency), (&Transparency::Uniform(20.0), &Transparency::None), "still of the whole");
    assert_eq!((o.style.merge, parts(o).0.style.merge), (MergeMode::Normal, MergeMode::Multiply), "a new one is the frame's");
    // taken off, the next transparency is the frame's
    doc.find_mut(id).unwrap().edit_shown(|o| o.style.transparency = Transparency::None);
    doc.find_mut(id).unwrap().edit_shown(|o| o.style.transparency = Transparency::Uniform(70.0));
    let o = doc.find(id).unwrap();
    assert_eq!((&o.style.transparency, &parts(o).0.style.transparency), (&Transparency::None, &Transparency::Uniform(70.0)));
}

#[test]
fn a_powerclip_casts_one_drop_shadow() {
    let shadow = |x: f64| DropShadow { offset: Vec2::new(x, 10.0), ..Default::default() };
    let mut doc = Document::default();
    // a new one is the PowerClip's: its silhouette is the frame with the contents
    let id = powerclip(&mut doc);
    doc.find_mut(id).unwrap().edit_shown(|o| o.effects.drop_shadow = Some(shadow(5.0)));
    let o = doc.find(id).unwrap();
    assert!(o.effects.drop_shadow.is_some() && parts(o).0.effects.drop_shadow.is_none());
    assert_eq!(o.cast_shadow(), Some(&shadow(5.0)));
    // a frame that came with one: shown, changed and removed where it is
    let (f, c) = (rect(&mut doc, 300.0, 100.0, 50.0, 50.0, BLUE), rect(&mut doc, 310.0, 110.0, 50.0, 50.0, YELLOW));
    let (f, c) = (place(&mut doc, f), place(&mut doc, c));
    doc.find_mut(f).unwrap().effects.drop_shadow = Some(shadow(7.0));
    let id = ops::powerclip(&mut doc, &[c], f).unwrap();
    assert_eq!(doc.find(id).unwrap().cast_shadow(), Some(&shadow(7.0)));
    doc.find_mut(id).unwrap().edit_shown(|o| o.effects.drop_shadow.as_mut().unwrap().offset.x = 9.0);
    let o = doc.find(id).unwrap();
    assert_eq!((o.effects.drop_shadow.is_none(), o.cast_shadow()), (true, Some(&shadow(9.0))));
    doc.find_mut(id).unwrap().edit_shown(|o| o.effects.drop_shadow = None);
    assert_eq!(doc.find(id).unwrap().cast_shadow(), None);
}

#[test]
fn the_two_halves_of_a_frame_draw_everything_once() {
    let mut doc = Document::default();
    let mut frame = rect(&mut doc, 0.0, 0.0, 100.0, 100.0, BLUE);
    frame.style.outline = Outline { width: 4.0, color: Some(RED), ..Default::default() };
    frame.effects.drop_shadow = Some(DropShadow::default());
    frame.effects.inner_shadow = Some(DropShadow::default());
    frame.effects.block_shadow = Some(BlockShadow::default());
    frame.effects.lens = Some(LensEffect::new(LensKind::Brighten));
    let (under, over) = look::frame_halves(&frame);
    let over = over.expect("an outline and an inner shadow lie over the contents");
    assert_eq!((under.style.fill.clone(), under.style.outline.is_visible()), (Fill::Solid(BLUE), false));
    assert_eq!((over.style.fill.clone(), over.style.outline.color), (Fill::None, Some(RED)));
    assert!(under.effects.drop_shadow.is_none() && over.effects.drop_shadow.is_none(), "the PowerClip casts it as a whole");
    assert!(under.effects.block_shadow.is_some() && over.effects.block_shadow.is_none());
    assert!(under.effects.lens.is_some() && over.effects.lens.is_none(), "a lens over the contents would change them");
    assert!(under.effects.inner_shadow.is_none() && over.effects.inner_shadow.is_some());
    // a transparency of the fill or of the outline only
    for (target, fades) in [(0u8, (true, true)), (1, (true, false)), (2, (false, true))] {
        frame.style.transparency = Transparency::Uniform(50.0);
        frame.style.transparency_target = target;
        let (under, over) = look::frame_halves(&frame);
        let fades_now = |o: &Object| o.style.transparency != Transparency::None;
        assert_eq!((fades_now(&under), fades_now(&over.unwrap())), fades, "target {target}");
    }
    // an outline behind the fill is behind the contents; without an outline nothing lies over them
    frame.style.outline.behind_fill = true;
    let (under, over) = look::frame_halves(&frame);
    assert!(under.style.outline.is_visible() && over.is_none());
    let plain = rect(&mut doc, 0.0, 0.0, 10.0, 10.0, BLUE);
    assert!(look::frame_halves(&plain).1.is_none());
}

#[test]
fn a_thick_frame_outline_is_inside_the_bounds_drawn() {
    let mut doc = Document::default();
    let id = powerclip(&mut doc);
    doc.find_mut(id).unwrap().each_styled(&mut |o| o.style.outline = Outline { width: 30.0, color: Some(RED), ..Default::default() });
    let o = doc.find(id).unwrap();
    assert!(o.visual_bounds().contains_rect(o.bounds().inflate(15.0, 15.0)), "{:?}", o.visual_bounds());
    // and those of a group with a thick outline inside, whatever the group's own style is
    let g = ops::group(&mut doc, &[id]).or_else(|| {
        let r = rect(&mut doc, 0.0, 0.0, 10.0, 10.0, GREEN);
        let r = place(&mut doc, r);
        ops::group(&mut doc, &[id, r])
    });
    let o = doc.find(g.unwrap()).unwrap();
    assert!(o.visual_bounds().contains_rect(doc.find(id).unwrap().bounds().inflate(15.0, 15.0)));
}

#[test]
fn the_shadows_of_a_powerclip_are_hit_and_broken_apart() {
    use kurbo::Point;
    let mut doc = Document::default();
    let id = powerclip(&mut doc);
    let block = BlockShadow { offset: Vec2::new(60.0, 0.0), color: GREEN, ..Default::default() };
    doc.find_mut(id).unwrap().edit_shown(|o| o.effects.block_shadow = Some(block));
    let o = doc.find(id).unwrap();
    let on = Point::new(230.0, 150.0);
    assert_eq!(doc.shadow_at(o, on, 1.0, true), Some(ShadowPart::Block));
    assert!(!doc.hit_body(o, on, 1.0, true) && doc.hit_object(o, on, 1.0, true), "on the shadow, not on the PowerClip itself");
    assert_eq!(ops::drawn_shadows(o), vec![ShadowPart::Block]);
    let out = ops::break_shadows(&mut doc, &[id], &mut |_, _, _| None);
    assert_eq!((out.len(), out[1]), (2, id), "the shadow goes right behind the PowerClip");
    let made = doc.find(out[0]).unwrap();
    assert_eq!((made.style.fill.clone(), made.bounds().x1.round()), (Fill::Solid(GREEN), 260.0));
    assert!(ops::drawn_shadows(doc.find(id).unwrap()).is_empty());
}

/// The shadow a PowerClip was given is its frame's again when the contents are taken out, and it
/// isn't lost when more objects are placed inside.
#[test]
fn the_shadow_of_a_powerclip_is_not_lost() {
    let mut doc = Document::default();
    let id = powerclip(&mut doc);
    let shadow = DropShadow { offset: Vec2::new(9.0, 9.0), opacity: 40.0, ..Default::default() };
    doc.edit_shown(id, |o| o.effects.drop_shadow = Some(shadow.clone()));
    doc.find_mut(id).unwrap().name = "Badge".into();
    // more contents: the same PowerClip, with its name and its shadow
    let more = rect(&mut doc, 120.0, 110.0, 20.0, 20.0, GREEN);
    let more = place(&mut doc, more);
    assert_eq!(ops::powerclip(&mut doc, &[more], id), Some(id));
    let o = doc.find(id).unwrap();
    assert_eq!((o.name.as_str(), o.cast_shadow(), parts(o).1.len()), ("Badge", Some(&shadow), 2));
    let frame = parts(o).0.id;
    // Extract Contents
    let out = ops::extract_powerclip(&mut doc, id);
    assert_eq!(out.len(), 2);
    assert_eq!(doc.find(frame).unwrap().effects.drop_shadow, Some(shadow), "the frame lost its shadow");
    assert!(out.iter().all(|c| doc.find(*c).unwrap().effects.is_empty()), "the contents have none");
    // an object that is no PowerClip is left alone
    let before = doc.find(frame).unwrap().clone();
    assert!(doc.find_mut(frame).unwrap().take_apart().is_none());
    assert_eq!(doc.find(frame), Some(&before));
}

#[test]
fn a_powerclips_outline_becomes_an_object() {
    let mut doc = Document::default();
    let id = powerclip(&mut doc);
    doc.find_mut(id).unwrap().each_styled(&mut |o| o.style.outline = Outline { width: 10.0, color: Some(RED), ..Default::default() });
    let out = ops::outline_to_object(&mut doc, &[id]);
    let made = doc.find(out[0]).unwrap();
    assert_eq!((made.style.fill.clone(), made.bounds().width().round()), (Fill::Solid(RED), 110.0));
    assert!(!doc.find(id).unwrap().look().style.outline.is_visible());
    assert_eq!(parts(doc.find(id).unwrap()).1[0].style.outline, Outline::none(), "the contents had none and get none");
}
