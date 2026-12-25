//! Drawing large drawings faster (#174) must not change a pixel of them.

use kurbo::{Affine, BezPath};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tiny_skia as sk;
use vector_core::document::SymbolDef;
use vector_core::object::*;
use vector_core::path::NodePath;
use vector_core::style::*;
use vector_core::text::{CharFormat, TextObj};
use vector_core::{Color, Document};
use vector_render::known::Known;
use vector_render::{to_sk, to_sk_path, RenderOptions, Renderer};

const SIZE: (u32, u32) = (320, 240);

fn color(i: usize) -> Color {
    Color::rgb((i * 53 % 200) as u8, (i * 97 % 200) as u8, (i * 29 % 200) as u8)
}

fn style(i: usize) -> Style {
    let mut st = Style { fill: Fill::Solid(color(i)), ..Default::default() };
    st.outline.width = 1.5;
    st.outline.color = Some(Color::BLACK);
    st
}

/// A star around (x, y).
fn star(doc: &mut Document, i: usize, x: f64, y: f64, size: f64) -> Object {
    let kind = ObjKind::Polygon(PolygonShape { w: size, h: size, sides: 5, kind: PolygonKind::Star, sharpness: 53.0, nodes: Default::default() });
    let middle = Affine::translate((-size / 2.0, -size / 2.0));
    Object::new(doc.new_id(), kind, Affine::translate((x, y)) * Affine::rotate(i as f64 * 0.3) * middle, style(i))
}

fn wave(doc: &mut Document, i: usize, x: f64, y: f64) -> Object {
    let mut p = BezPath::new();
    p.move_to((x, y));
    for k in 0..6 {
        let x = x + 12.0 * k as f64;
        p.curve_to((x + 3.0, y - 12.0), (x + 9.0, y + 12.0), (x + 12.0, y));
    }
    let mut st = style(i);
    st.fill = Fill::None;
    Object::new(doc.new_id(), ObjKind::Path(NodePath::from_bez(&p)), Affine::IDENTITY, st)
}

fn text(doc: &mut Document, i: usize, x: f64, y: f64) -> Object {
    let mut st = style(i);
    st.outline = Outline::none();
    Object::new(doc.new_id(), ObjKind::Text(TextObj::artistic(&format!("Text {i}"), CharFormat { size: 14.0, ..Default::default() })), Affine::translate((x, y)), st)
}

fn group(doc: &mut Document, kids: Vec<Object>) -> Object {
    Object::new(doc.new_id(), ObjKind::Group(kids), Affine::IDENTITY, Style::default())
}

/// A page with every kind of object that holds others, spread over 400 × 300 points.
fn drawing() -> Document {
    let mut doc = Document::new(400.0, 300.0);
    let d = &mut doc;
    let mut objs = vec![];
    for i in 0..12 {
        let (x, y) = (30.0 + 95.0 * (i % 4) as f64, 40.0 + 90.0 * (i / 4) as f64);
        // groups in groups
        let inner = vec![star(d, i, x, y, 24.0), text(d, i, x - 10.0, y + 20.0)];
        let inner = group(d, inner);
        let w = wave(d, i, x, y + 30.0);
        objs.push(group(d, vec![inner, w]));
    }
    // a PowerClip in a PowerClip, and an empty one
    let (a, b, c) = (star(d, 21, 60.0, 70.0, 90.0), star(d, 22, 60.0, 70.0, 50.0), wave(d, 23, 20.0, 70.0));
    let clip = |d: &mut Document, frame: Object, contents: Vec<Object>| Object::new(d.new_id(), ObjKind::PowerClip { frame: Box::new(frame), contents }, Affine::IDENTITY, Style::default());
    let inner = clip(d, b, vec![c]);
    objs.push(clip(d, a, vec![inner]));
    let empty = star(d, 24, 330.0, 230.0, 60.0);
    objs.push(clip(d, empty, vec![]));
    // a blend, one along a path, and one with effects
    for i in 0..3 {
        let y = 60.0 + 80.0 * i as f64;
        let (mut s, e) = (star(d, 30 + i, 150.0, y, 20.0), star(d, 40 + i, 350.0, y + 20.0, 40.0));
        if i == 2 {
            s.effects.drop_shadow = Some(DropShadow { offset: kurbo::Vec2::new(3.0, 3.0), feather: 2.0, ..Default::default() });
        }
        let path = (i == 1).then(|| BlendPath { obj: Box::new(wave(d, 5, 200.0, 150.0)), full: true, rotate: true });
        objs.push(Object::new(d.new_id(), ObjKind::Blend(BlendObj { start: Box::new(s), end: Box::new(e), steps: 6, path, ..Default::default() }), Affine::IDENTITY, Style::default()));
    }
    // instances of a symbol that holds an instance of another one
    let dot = SymbolDef { id: 900, name: "Dot".into(), objects: vec![star(d, 50, 0.0, 0.0, 10.0)], link: None };
    let in_symbol = Object::new(d.new_id(), ObjKind::Symbol(900), Affine::translate((14.0, 0.0)), Style::default());
    let flag = SymbolDef { id: 901, name: "Flag".into(), objects: vec![text(d, 51, 0.0, 0.0), star(d, 52, -8.0, 0.0, 12.0), in_symbol], link: None };
    d.symbols = vec![dot, flag];
    for i in 0..8 {
        let at = Affine::translate((25.0 + 48.0 * i as f64, 150.0)) * Affine::scale(0.6 + 0.1 * i as f64);
        objs.push(Object::new(d.new_id(), ObjKind::Symbol(901), at, Style::default()));
    }
    // a transparent group, one with Object Hinting
    let (a, b) = (star(d, 60, 200.0, 200.0, 50.0), text(d, 61, 190.0, 200.0));
    let mut g = group(d, vec![a, b]);
    g.style.transparency = Transparency::Uniform(40.0);
    g.hinting = true;
    objs.push(g);
    d.pages[0].layers[0].objects = objs;
    // a master layer
    let mut master = vector_core::document::Layer::new(77, "Master");
    master.master = 1;
    master.objects = vec![text(d, 70, 300.0, 280.0)];
    d.pages[0].layers.push(master);
    doc
}

fn views() -> Vec<Affine> {
    let at = |z: f64, x: f64, y: f64| Affine::translate((160.0, 120.0)) * Affine::scale(z) * Affine::translate((-x, -y));
    vec![at(0.7, 200.0, 150.0), at(3.0, 60.0, 70.0), at(4.0, 330.0, 150.0), at(9.0, 200.0, 160.0), at(2.0, -200.0, -200.0), at(40.0, 214.0, 151.0)]
}

fn draw(r: &mut Renderer, doc: &Document, view: Affine, opts: &RenderOptions) -> sk::Pixmap {
    let mut pm = sk::Pixmap::new(SIZE.0, SIZE.1).unwrap();
    r.render_page(doc, 0, view, &mut pm, opts);
    pm
}

/// What is kept of the objects of a document while only the view changes gives the same pictures.
#[test]
fn known_objects_are_drawn_the_same() {
    let doc = drawing();
    let mut kept = Renderer::new();
    for wireframe in [false, true] {
        let plain = RenderOptions { wireframe, ..Default::default() };
        let known = RenderOptions { known: Some(Arc::new(Known::new(&doc, [0]))), ..plain.clone() };
        // twice around, so that everything is known the second time
        for (n, view) in views().into_iter().chain(views()).enumerate() {
            let want = draw(&mut Renderer::new(), &doc, view, &plain);
            assert!(want.data() == draw(&mut kept, &doc, view, &known).data(), "wireframe {wireframe}: picture {n} differs");
        }
    }
    // the first views do show something
    let page = draw(&mut kept, &doc, views()[0], &RenderOptions::default());
    assert!(page.pixels().iter().filter(|p| p.red() < 150).count() > 2000);
}

/// Another document, though equal, isn't taken for the one that is known.
#[test]
fn what_is_known_is_of_one_document() {
    let doc = drawing();
    let opts = RenderOptions { known: Some(Arc::new(Known::new(&doc, [0]))), ..Default::default() };
    let view = views()[1];
    draw(&mut Renderer::new(), &doc, view, &opts);
    let mut other = doc.clone();
    for o in &mut other.pages[0].layers[0].objects {
        o.apply_transform(Affine::translate((40.0, 25.0)));
    }
    let want = draw(&mut Renderer::new(), &other, view, &RenderOptions::default());
    assert!(want.data() == draw(&mut Renderer::new(), &other, view, &opts).data());
}

/// A PowerClip as it was drawn before: the whole window for its contents and for its mask.
fn clip_over_whole_window(doc: &Document, frame: &Object, contents: &[Object], view: Affine, target: &mut sk::Pixmap) {
    let opts = RenderOptions { draw_page: false, ..Default::default() };
    let mut r = Renderer::new();
    let mut part = frame.clone();
    let outline = std::mem::replace(&mut part.style.outline, Outline::none());
    r.render_objects(doc, std::slice::from_ref(&part), view, target, &opts);
    let mut mask = sk::Mask::new(target.width(), target.height()).unwrap();
    mask.fill_path(&to_sk_path(&frame.world_path()).unwrap(), sk::FillRule::Winding, true, to_sk(view));
    let mut layer = sk::Pixmap::new(target.width(), target.height()).unwrap();
    r.render_objects(doc, contents, view, &mut layer, &opts);
    layer.apply_mask(&mask);
    target.draw_pixmap(0, 0, layer.as_ref(), &sk::PixmapPaint::default(), sk::Transform::identity(), None);
    part.style.outline = outline;
    part.style.fill = Fill::None;
    r.render_objects(doc, std::slice::from_ref(&part), view, target, &opts);
}

/// PowerClips look only at the pixels around their frames, wherever those are.
#[test]
fn small_powerclips_are_drawn_the_same() {
    let mut doc = Document::new(400.0, 300.0);
    // half transparent contents over a filled frame, larger than it
    let mut inside = star(&mut doc, 1, 100.0, 80.0, 90.0);
    inside.style.transparency = Transparency::Uniform(35.0);
    let contents = vec![inside, wave(&mut doc, 2, 60.0, 90.0), text(&mut doc, 3, 70.0, 100.0)];
    let frame = star(&mut doc, 4, 100.0, 80.0, 60.0);
    let clip = Object::new(doc.new_id(), ObjKind::PowerClip { frame: Box::new(frame.clone()), contents: contents.clone() }, Affine::IDENTITY, Style::default());
    let opts = RenderOptions { draw_page: false, ..Default::default() };
    // in the middle, over each edge and corner of the window, larger than it, and out of sight
    let place = |z: f64, x: f64, y: f64| Affine::translate((x, y)) * Affine::scale(z) * Affine::translate((-100.0, -80.0));
    for (z, x, y) in [(1.0, 160.0, 120.0), (1.3, 2.4, 118.7), (1.3, 318.0, 60.2), (1.1, 90.5, -3.0), (0.9, 200.0, 240.0), (2.0, 0.0, 0.0), (2.0, 320.0, 240.0), (14.0, 160.0, 120.0), (1.0, 900.0, 120.0)] {
        let view = place(z, x, y);
        let backdrop = sk::Color::from_rgba8(200, 220, 180, 255);
        let (mut got, mut want) = (sk::Pixmap::new(SIZE.0, SIZE.1).unwrap(), sk::Pixmap::new(SIZE.0, SIZE.1).unwrap());
        got.fill(backdrop);
        want.fill(backdrop);
        Renderer::new().render_objects(&doc, std::slice::from_ref(&clip), view, &mut got, &opts);
        clip_over_whole_window(&doc, &frame, &contents, view, &mut want);
        assert!(got.data() == want.data(), "zoom {z} at ({x}, {y})");
        // the contents do show, except out of sight
        let mut empty = sk::Pixmap::new(SIZE.0, SIZE.1).unwrap();
        empty.fill(backdrop);
        Renderer::new().render_objects(&doc, std::slice::from_ref(&frame), view, &mut empty, &opts);
        assert_eq!(got.data() != empty.data(), x < 900.0, "zoom {z} at ({x}, {y})");
    }
}

/// A thread draws with a clone: the two share what they keep, and the one told to stop skips the rest.
#[test]
fn a_picture_can_be_given_up() {
    let doc = drawing();
    let mut r = Renderer::new();
    let whole = draw(&mut r, &doc, views()[0], &RenderOptions::default());
    let stop = Arc::new(AtomicBool::new(false));
    let mut other = r.clone();
    other.stop = Some(stop.clone());
    let doc = Arc::new(doc);
    let copy = doc.clone();
    let on_thread = std::thread::spawn(move || {
        let done = draw(&mut other, &copy, views()[0], &RenderOptions::default());
        stop.store(true, Ordering::Relaxed);
        (done, draw(&mut other, &copy, views()[0], &RenderOptions::default()))
    });
    // meanwhile this one goes on
    assert!(draw(&mut r, &doc, views()[0], &RenderOptions::default()).data() == whole.data());
    let (done, given_up) = on_thread.join().unwrap();
    assert!(done.data() == whole.data(), "a thread draws the same");
    let empty = draw(&mut Renderer::new(), &Document::new(400.0, 300.0), views()[0], &RenderOptions::default());
    assert!(given_up.data() == empty.data(), "nothing but the page was drawn");
}

/// The bounds are found out once and then kept, until the drawing window starts afresh because the
/// document changed: here it does, unnoticed, and the object stays out of sight.
#[test]
fn bounds_are_kept_while_the_view_changes() {
    let mut doc = Document::new(400.0, 300.0);
    let o = star(&mut doc, 1, 1000.0, 80.0, 40.0);
    doc.pages[0].layers[0].objects = vec![o];
    let opts = RenderOptions { known: Some(Arc::new(Known::new(&doc, [0]))), ..Default::default() };
    let view = views()[0];
    let empty = draw(&mut Renderer::new(), &doc, view, &opts);
    doc.pages[0].layers[0].objects[0].apply_transform(Affine::translate((-900.0, 0.0)));
    assert!(draw(&mut Renderer::new(), &doc, view, &opts).data() == empty.data(), "its bounds were found out again");
    let opts = RenderOptions { known: Some(Arc::new(Known::new(&doc, [0]))), ..Default::default() };
    assert!(draw(&mut Renderer::new(), &doc, view, &opts).data() != empty.data());
}
