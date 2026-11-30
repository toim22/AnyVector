//! The screenshots on the README: the showcase poster (`docs/screenshots/showcase-poster.svg`)
//! open with the most used CorelDRAW-style tools, dockers and dialogs.
//! Run with `cargo test -p anyvector readme_shots -- --ignored`; the images go to
//! `target/visual/readme/`, and the ones the README shows are copied to `docs/screenshots/`.

use super::*;
use crate::dockers::DockerId;
use crate::tools::ToolId;

fn readme_dir() -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/visual/readme");
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn shot(h: &mut Harness<'_, AnyVectorApp>, name: &str) {
    for _ in 0..6 {
        h.step();
    }
    let mut result = h.render();
    for _ in 0..4 {
        if result.is_ok() {
            break;
        }
        h.step();
        result = h.render();
    }
    result.expect("render").save(readme_dir().join(format!("{name}.png"))).unwrap();
}

fn repo_file(rel: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(rel)
}

/// The harness with the showcase poster open.
fn poster() -> Harness<'static, AnyVectorApp> {
    let mut h = harness();
    let p = repo_file("docs/screenshots/showcase-poster.svg");
    assert!(h.state_mut().open_path(&p), "the poster opens");
    h.state_mut().dialogs.message_box = None;
    for _ in 0..4 {
        h.step();
    }
    h
}

/// The id of the first object named `name`.
fn named(h: &Harness<'_, AnyVectorApp>, name: &str) -> Option<u64> {
    all_named(h).into_iter().find(|(n, _)| n == name).map(|(_, id)| id)
}

/// Every object of the first page, groups opened, with its name.
fn all_named(h: &Harness<'_, AnyVectorApp>) -> Vec<(String, u64)> {
    let mut out = vec![];
    for o in h.state().doc().unwrap().doc.pages[0].all_objects() {
        o.walk(&mut |c| out.push((c.name.clone(), c.id)));
    }
    out
}

fn show_docker(h: &mut Harness<'_, AnyVectorApp>, d: DockerId) {
    let app = h.state_mut();
    app.dockers.open.clear();
    app.dockers.show(d);
    app.dockers.collapsed = false;
    app.dockers.set_width = Some(330.0);
}

fn poster_ungrouped() -> Harness<'static, AnyVectorApp> {
    let mut h = poster();
    let all: Vec<u64> = h.state().doc().unwrap().doc.pages[0].all_objects().map(|o| o.id).collect();
    h.state_mut().doc_mut().unwrap().selection = all;
    h.state_mut().run(Cmd::UngroupAll);
    h.step();
    // the lettering as real text (an SVG's text opens as curves)
    {
        use vector_core::text::{CharFormat, TextAlign, TextObj};
        let d = h.state_mut().doc_mut().unwrap();
        let mut objs = vec![];
        for (name, s, size, bold, tracking, color, y) in [
            ("Title", "SUMMER", 64.0, true, 0.0, Color::WHITE, 170.0),
            ("Subtitle", "FESTIVAL", 64.0, true, 0.0, Color::rgb(0xff, 0xd1, 0x5c), 235.0),
            ("Dates", "JULY 12 – 14 · BY THE SEA", 22.0, false, 30.0, Color::WHITE, 740.0),
        ] {
            let mut t = TextObj::artistic(s, CharFormat { font: "Segoe UI".into(), size, bold, tracking, ..CharFormat::default() });
            t.align = TextAlign::Center;
            let mut o = Object::new(d.doc.new_id(), ObjKind::Text(t), Affine::translate((306.0, y)), Style { fill: Fill::Solid(color), ..Style::default() });
            o.name = name.into();
            objs.push(o);
        }
        d.add_objects("Text", objs);
    }
    h.state_mut().doc_mut().unwrap().selection.clear();
    h
}

fn select(h: &mut Harness<'_, AnyVectorApp>, names: &[&str]) {
    let ids: Vec<u64> = names.iter().map(|n| named(h, n).unwrap_or_else(|| panic!("{n} is on the poster"))).collect();
    h.state_mut().doc_mut().unwrap().selection = ids;
}

fn shape(d: &mut crate::docview::DocView, kind: ObjKind, at: (f64, f64), fill: Fill, outline: Option<Color>) -> Object {
    let mut st = Style::default();
    st.fill = fill;
    st.outline.color = outline;
    st.outline.width = if outline.is_some() { 1.5 } else { 0.0 };
    Object::new(d.doc.new_id(), kind, Affine::translate(at), st)
}

fn star(points: u32, size: f64) -> ObjKind {
    ObjKind::Polygon(PolygonShape { w: size, h: size, sides: points, kind: PolygonKind::Star, sharpness: 50.0, nodes: Default::default() })
}

fn circle(size: f64) -> ObjKind {
    ObjKind::Ellipse(EllipseShape { w: size, h: size, kind: EllipseKind::Ellipse, start: 0.0, end: 0.0, clockwise: false })
}

#[test]
#[ignore]
fn readme_shots() {
    // 1. the poster, the Pick tool and the Objects docker
    let mut h = poster_ungrouped();
    h.state_mut().set_tool(ToolId::Pick);
    select(&mut h, &["Sail", "Boat"]);
    show_docker(&mut h, DockerId::Objects);
    shot(&mut h, "01_pick_objects");

    // 2. the Shape tool on the mountains' nodes, with the Properties docker
    h.state_mut().set_tool(ToolId::Pick);
    select(&mut h, &["Near mountains"]);
    h.state_mut().run(Cmd::ConvertToCurves);
    h.step();
    select(&mut h, &["Near mountains"]);
    h.state_mut().set_tool(ToolId::Shape);
    show_docker(&mut h, DockerId::Properties);
    shot(&mut h, "02_shape_tool");

    // 3. the Light theme, with the Color docker
    h.state_mut().set_tool(ToolId::Pick);
    select(&mut h, &["Sun"]);
    h.state_mut().settings.theme_name = "Light".into();
    show_docker(&mut h, DockerId::Color);
    shot(&mut h, "03_light_theme");
    h.state_mut().settings.theme_name = "Dark".into();

    // 4. the Text tool on the title
    h.state_mut().set_tool(ToolId::Pick);
    select(&mut h, &["Title"]);
    h.state_mut().set_tool(ToolId::Text);
    show_docker(&mut h, DockerId::Text);
    shot(&mut h, "04_text");

    // 5. the Effects menu
    h.state_mut().set_tool(ToolId::Pick);
    select(&mut h, &["Sun"]);
    h.state_mut().dockers.open.clear();
    open_menu(&mut h, "Effects");
    shot(&mut h, "05_effects_menu");
    close_menu(&mut h);

    // 8. Print Preview
    h.state_mut().run(Cmd::PrintPreview);
    for _ in 0..6 {
        h.step();
    }
    shot(&mut h, "08_print_preview");
    drop(h);

    // 6. interactive effects: blend, contour, drop shadow and extrude, with the Blend docker
    let mut h = harness();
    h.state_mut().new_default_document();
    h.state_mut().dialogs.new_doc = None;
    let blend = {
        let d = h.state_mut().doc_mut().unwrap();
        let a = shape(d, star(5, 90.0), (70.0, 90.0), Fill::Solid(Color::rgb(0xff, 0xc1, 0x07)), None);
        let b = shape(d, circle(120.0), (420.0, 75.0), Fill::Solid(Color::rgb(0x7b, 0x1f, 0xa2)), None);
        let (ia, ib) = (a.id, b.id);
        let mut c = shape(d, circle(150.0), (90.0, 330.0), Fill::Solid(Color::rgb(0x1e, 0x88, 0xe5)), None);
        c.effects.contour = Some(vector_core::object::ContourEffect { steps: 5, offset: 9.0, end_fill: Color::rgb(0xe3, 0xf2, 0xfd), ..Default::default() });
        let mut r = shape(d, ObjKind::Rect(RectShape { w: 190.0, h: 130.0, radii: [18.0; 4], corner: CornerType::Round }), (360.0, 340.0), Fill::Gradient(vector_core::style::Gradient::linear(Color::rgb(0xff, 0x6f, 0x61), Color::rgb(0xff, 0xb3, 0x47))), None);
        r.effects.drop_shadow = Some(vector_core::object::DropShadow { offset: kurbo::Vec2::new(10.0, 12.0), feather: 14.0, opacity: 55.0, ..crate::tools::default_shadow(false) });
        let mut e = shape(d, star(6, 150.0), (220.0, 560.0), Fill::Solid(Color::rgb(0x26, 0xa6, 0x9a)), Some(Color::rgb(0x00, 0x4d, 0x40)));
        e.effects.extrude = Some(vector_core::object::ExtrudeEffect { depth: kurbo::Vec2::new(30.0, -30.0), color: Color::rgb(0x00, 0x79, 0x6b), ..Default::default() });
        d.add_objects("Showcase", vec![a, b, c, r, e]);
        d.modify("Blend", |doc, _| vector_core::ops::create_blend(doc, ia, ib, 8)).unwrap()
    };
    h.state_mut().doc_mut().unwrap().selection = vec![blend];
    h.state_mut().set_tool(ToolId::Blend);
    show_docker(&mut h, DockerId::Blend);
    shot(&mut h, "06_effects");
    drop(h);

    // 7. PowerTRACE on the AnyVector logo
    let mut h = harness();
    h.state_mut().new_default_document();
    h.state_mut().dialogs.new_doc = None;
    {
        use vector_core::document::ImageData;
        use vector_core::object::ImageObj;
        let png = std::fs::read(repo_file("crates/anyvector/assets/logo.png")).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        let (w, ht) = img.dimensions();
        let d = h.state_mut().doc_mut().unwrap();
        let image = d.doc.add_image(ImageData { width: w, height: ht, rgba: std::sync::Arc::new(img.into_raw()), encoded: std::sync::Arc::new(png), format: "png".into(), name: "logo.png".into() });
        let id = d.doc.new_id();
        let dw = 420.0;
        let dh = dw * ht as f64 / w as f64;
        d.add_objects("Bitmap", vec![Object::new(id, ObjKind::Image(ImageObj { image, w: dw, h: dh, crop: [0.0, 0.0, 1.0, 1.0], adjust: Default::default() }), Affine::translate((96.0, 200.0)), Style::default())]);
        d.selection = vec![id];
    }
    h.state_mut().run(Cmd::OutlineTrace(3));
    for _ in 0..10 {
        h.step();
    }
    super::wait_for_powertrace(&mut h);
    shot(&mut h, "07_powertrace");
    h.state_mut().dialogs.bm = Default::default();
    h.step();

    // 9. Image Adjustment Lab on the same bitmap
    h.state_mut().run(Cmd::ImageAdjustmentLab);
    for _ in 0..6 {
        h.step();
    }
    shot(&mut h, "09_image_adjustment_lab");
    drop(h);

    // 10. the Welcome screen (without this computer's recent files)
    let mut h = harness();
    h.state_mut().settings.recent_files.clear();
    shot(&mut h, "10_welcome");
}
