//! The Interactive Fill tool, lens colors and the color palettes (#178, #181, #186).

use super::*;
use crate::tools::ToolId;

/// The pixel of a render at a point of the window.
fn pixel(img: &image::RgbaImage, p: egui::Pos2) -> [u8; 3] {
    let px = img.get_pixel(p.x.round() as u32, p.y.round() as u32);
    [px[0], px[1], px[2]]
}

fn luma(c: [u8; 3]) -> f32 {
    0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32
}

// ---- #181: the black swatch ----

/// The first swatch after "No Color" is black, looks black in the strip, on the page and in the
/// status bar, and reads as the K100 it is; the grays follow it from dark to light.
#[test]
#[ignore]
fn visual_issue_181_the_first_swatch_is_black() {
    let (mut h, id) = palette_harness();
    // the strip starts with "No Color", then black
    let first = h.state().palettes.drawn.iter().find(|d| d.0 == crate::palette::Strip::Column(0) && d.1 == 1).expect("the first color").3;
    let (r, black) = palette_swatch(&h, "Black");
    assert_eq!(first, Some(black));
    assert_eq!(black.cmyk, Some([0, 0, 0, 100]));
    click(&mut h, r.center());
    move_to(&mut h, egui::pos2(700.0, 950.0));
    h.step();
    assert_eq!(fill_of(&h, id), Fill::Solid(black), "the swatch fills with its own color");
    save(&mut h, "issue_181_01_black_fill");
    let texts = status_bar_texts(&h);
    assert!(texts.iter().any(|t| t.0 == "C:0 M:0 Y:0 K:100"), "{texts:?}");
    let img = render(&mut h);
    let near_black = |what: &str, c: [u8; 3]| assert!(luma(c) < 36.0, "{what} is {c:?}");
    near_black("the swatch", pixel(&img, r.center()));
    near_black("the square", pixel(&img, scr(&h, (250.0, 360.0))));
    let well = texts.iter().find(|t| t.0 == "C:0 M:0 Y:0 K:100").unwrap().1.left_center() - egui::vec2(17.0, 0.0);
    near_black("the status bar's swatch", pixel(&img, well));
    // the grays, from dark to light
    let grays: Vec<f32> = std::iter::once("Black".to_string()).chain((1..10).rev().map(|k| format!("{}% Black", k * 10))).chain(["White".to_string()]).map(|n| luma(pixel(&img, palette_swatch(&h, &n).0.center()))).collect();
    assert!(grays.windows(2).all(|w| w[1] > w[0] + 10.0), "{grays:?}");
    // CorelDRAW's grays (its screen): 34, 63, 88, 109, 129, 148, 168, 189, 210, 230
    for (g, want) in grays.iter().zip([31.5, 63.0, 88.0, 109.0, 129.0, 148.0, 168.0, 189.0, 210.0, 230.0]) {
        assert!((g - want).abs() < 3.0, "{grays:?}");
    }
    // the drawing keeps the color as it was defined, and what is exported its converted RGB
    let doc = h.state().doc().unwrap().doc.clone();
    let out = vector_render::render_page_image(&doc, 0, 72.0, Some(Color::WHITE), None, true).unwrap();
    let c = out.pixel(250, 360).unwrap();
    assert!((c.red() as i32 - 55).abs() <= 2 && (c.green() as i32 - 52).abs() <= 2, "exported as {c:?}");
}

/// The eyedropper on a CMYK color takes the color itself: applied elsewhere it looks the same (the
/// RGB it converts to is lighter on screen than black ink).
#[test]
#[ignore]
fn visual_issue_181_the_eyedropper_keeps_the_inks() {
    let mut h = doc_harness();
    let a = square_at(&mut h, (100.0, 100.0), 100.0, (0, 0, 0));
    let b = square_at(&mut h, (300.0, 100.0), 100.0, (200, 220, 60));
    let k = Color::from_cmyk(0.0, 0.0, 0.0, 100.0);
    h.state_mut().doc_mut().unwrap().doc.find_mut(a).unwrap().style.fill = Fill::Solid(k);
    for area in 0..3 {
        h.state_mut().settings.topts.eye_area = area;
        h.state_mut().set_tool(ToolId::ColorEyedropper);
        h.state_mut().ts.eye_apply = false;
        h.step();
        tool_click(&mut h, (150.0, 150.0), egui::Vec2::ZERO);
        assert_eq!(h.state().ts.eyedrop_color, Some(k), "sampled {area}");
        tool_click(&mut h, (350.0, 150.0), egui::Vec2::ZERO);
        assert_eq!(fill_of(&h, b), Fill::Solid(k), "applied {area}");
        undo(&mut h);
    }
    // an RGB color is sampled as before
    h.state_mut().ts.eye_apply = false;
    tool_click(&mut h, (350.0, 150.0), egui::Vec2::ZERO);
    assert_eq!(h.state().ts.eyedrop_color, Some(Color::rgb(200, 220, 60)));
}

// ---- #186: the color of a lens is the object's fill ----

const ORANGE: Color = Color::rgb(240, 130, 30);
const CYAN: Color = Color::rgb(0, 176, 240);

/// The scene of the report: a cyan square in front of an orange one, the Lens docker and the
/// palette shown. The cyan square is selected.
fn lens_scene<'a>() -> (Harness<'a, AnyVectorApp>, vector_core::ObjId, vector_core::ObjId) {
    let mut h = doc_harness();
    h.state_mut().settings.default_palette_visible = true;
    let orange = square_at(&mut h, (250.0, 250.0), 200.0, (ORANGE.r, ORANGE.g, ORANGE.b));
    let cyan = square_at(&mut h, (150.0, 150.0), 200.0, (CYAN.r, CYAN.g, CYAN.b));
    h.state_mut().doc_mut().unwrap().selection = vec![cyan];
    run_cmd(&mut h, Cmd::LensEffect);
    settle(&mut h);
    (h, cyan, orange)
}

/// The box of the docker's color list `id`.
fn color_box(h: &Harness<'_, AnyVectorApp>, id: &str) -> egui::Rect {
    h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(("color_pick_box", id.to_string())))).expect("the color box is shown")
}

/// The list of lens types: where it is and what it says.
fn lens_list(h: &Harness<'_, AnyVectorApp>) -> (egui::Rect, String) {
    use egui_kittest::kittest::{NodeT, Queryable};
    let n = h.query_all_by_role(egui::accesskit::Role::ComboBox).filter(|n| n.rect().left() > 1590.0).min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).expect("the list of lenses");
    (n.rect(), n.accesskit_node().value().unwrap_or_default())
}

/// Chooses a lens in the docker's list.
fn choose_lens(h: &mut Harness<'_, AnyVectorApp>, name: &str) {
    use egui_kittest::kittest::Queryable;
    let list = lens_list(h).0;
    click(h, list.center());
    settle(h);
    let at = h.query_all_by_label(name).map(|n| n.rect()).find(|r| r.top() > list.top() && r.left() > 1590.0).unwrap_or_else(|| panic!("no '{name}' in the list")).center();
    click(h, at);
    settle(h);
}

fn lens_of(h: &Harness<'_, AnyVectorApp>, id: vector_core::ObjId) -> vector_core::object::LensEffect {
    h.state().doc().unwrap().doc.find(id).unwrap().shown_lens().expect("a lens")
}

fn select(h: &mut Harness<'_, AnyVectorApp>, ids: &[vector_core::ObjId]) {
    h.state_mut().doc_mut().unwrap().selection = ids.to_vec();
    settle(h);
}

fn about(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3)
}

/// `under` seen half through a film of color `c`.
fn half(c: [u8; 3], under: [u8; 3]) -> [u8; 3] {
    [0, 1, 2].map(|i| ((c[i] as u16 + under[i] as u16) / 2) as u8)
}

/// The lens has the color of the square from the start, and each palette click changes the
/// docker's color, the drawing and the fill together; a color chosen in the docker is both too.
#[test]
#[ignore]
fn visual_issue_186_the_lens_follows_the_fill() {
    let (mut h, id, _) = lens_scene();
    let under = [ORANGE.r, ORANGE.g, ORANGE.b];
    choose_lens(&mut h, "Transparency");
    let l = lens_of(&h, id);
    assert_eq!((l.kind, l.rate, l.color), (vector_core::object::LensKind::Transparency, 50.0, CYAN), "not the blue every lens started with");
    // the docker's color box and the square, where it lies on the page and on the orange one
    let shows = |h: &mut Harness<'_, AnyVectorApp>, c: [u8; 3], what: &str| {
        move_to(h, egui::pos2(700.0, 960.0));
        let img = render(h);
        let b = color_box(h, "lens_color");
        let (swatch, page, over) = (pixel(&img, b.left_center() + egui::vec2(12.0, 0.0)), pixel(&img, scr(h, (180.0, 180.0))), pixel(&img, scr(h, (300.0, 300.0))));
        assert!(about(swatch, c), "{what}: the docker shows {swatch:?}, not {c:?}");
        assert!(about(page, half(c, [255; 3])), "{what}: {page:?} on the page");
        assert!(about(over, half(c, under)), "{what}: {over:?} on the orange square");
    };
    shows(&mut h, [CYAN.r, CYAN.g, CYAN.b], "a new lens");
    save(&mut h, "issue_186_01_new_lens");
    for (i, name) in ["Magenta", "Blue", "Yellow"].into_iter().enumerate() {
        let steps = undo_steps(&h);
        let (r, color) = palette_swatch(&h, name);
        click(&mut h, r.center());
        settle(&mut h);
        assert_eq!(undo_steps(&h), steps + 1, "{name}");
        assert_eq!((fill_of(&h, id), lens_of(&h, id).color, lens_of(&h, id).rate), (Fill::Solid(color), color, 50.0), "{name}");
        let c = crate::theme::to_c32(color);
        shows(&mut h, [c.r(), c.g(), c.b()], name);
        save(&mut h, &format!("issue_186_0{}_{}", i + 2, name.to_lowercase()));
    }
    // a gradient keeps the last color, and No Color too
    let yellow = palette_swatch(&h, "Yellow").1;
    crate::propbar::edit_sel(h.state_mut(), "Fill", |o| o.style.fill = Fill::Gradient(vector_core::style::Gradient::linear(Color::BLACK, Color::WHITE)));
    settle(&mut h);
    let c = crate::theme::to_c32(yellow);
    shows(&mut h, [c.r(), c.g(), c.b()], "with a gradient");
    crate::exec::apply_color(h.state_mut(), None, false);
    settle(&mut h);
    shows(&mut h, [c.r(), c.g(), c.b()], "with no fill");
    crate::exec::apply_color(h.state_mut(), Some(CYAN), false);
    settle(&mut h);
    shows(&mut h, [CYAN.r, CYAN.g, CYAN.b], "with a uniform fill again");

    // a color chosen in the docker: the fill and the lens, in one step
    let steps = undo_steps(&h);
    let b = color_box(&h, "lens_color");
    click(&mut h, b.center());
    settle(&mut h);
    // the picker opens where there is room for it, which depends on how wide the dockers are
    let picker = h.ctx.memory(|m| m.area_rect(egui::Id::unique(("color_pick", "lens_color")))).expect("the color picker is open");
    click(&mut h, picker.min + egui::vec2(60.0, 60.0));
    settle(&mut h);
    let chosen = lens_of(&h, id).color;
    assert_ne!(chosen, CYAN, "the picker's color field was clicked");
    assert_eq!(fill_of(&h, id), Fill::Solid(chosen));
    assert_eq!(undo_steps(&h), steps + 1);
    save(&mut h, "issue_186_05_color_chosen_in_the_docker");
    undo(&mut h);
    assert_eq!((fill_of(&h, id), lens_of(&h, id).color), (Fill::Solid(CYAN), CYAN));
}

/// A lens takes the color of its own object, whatever lens was made or shown before, and with
/// several objects selected each keeps its lens: only what is changed changes.
#[test]
#[ignore]
fn visual_issue_186_every_object_has_its_own_lens() {
    use vector_core::object::LensKind;
    let green = Color::rgb(0, 160, 60);
    let red = Color::rgb(220, 30, 30);
    let (mut h, a, orange) = lens_scene();
    let b = square_at(&mut h, (400.0, 450.0), 120.0, (red.r, red.g, red.b));
    crate::propbar::edit_sel(h.state_mut(), "Fill", |_| {});
    h.state_mut().doc_mut().unwrap().doc.find_mut(a).unwrap().style.fill = Fill::Solid(green);
    select(&mut h, &[a]);
    choose_lens(&mut h, "Transparency");
    let reference = |h: &Harness<'_, AnyVectorApp>| h.ctx.data(|d| d.get_temp::<Color>(egui::Id::unique(("coled_picker_ref", "lens_color"))));
    let at = color_box(&h, "lens_color").center();
    click(&mut h, at);
    settle(&mut h);
    assert_eq!(reference(&h), Some(green));
    // the red square, clicked while the green one's picker is open
    let p = scr(&h, (460.0, 510.0));
    click(&mut h, p);
    settle(&mut h);
    if selection(&h) != [b] {
        click(&mut h, p);
        settle(&mut h);
    }
    assert_eq!(selection(&h), [b]);
    choose_lens(&mut h, "Transparency");
    assert_eq!(lens_of(&h, b).color, red, "neither green nor blue");
    let at = color_box(&h, "lens_color").center();
    click(&mut h, at);
    settle(&mut h);
    assert_eq!(reference(&h), Some(red), "the picker's reference is this object's color");
    save(&mut h, "issue_186_06_second_object");
    key(&mut h, egui::Key::Escape, true);
    key(&mut h, egui::Key::Escape, false);
    settle(&mut h);

    // both selected: the rate goes to both, their colors stay
    h.state_mut().doc_mut().unwrap().doc.find_mut(b).unwrap().effects.lens.as_mut().unwrap().rate = 20.0;
    select(&mut h, &[a, b]);
    assert_eq!(lens_list(&h).1, "Transparency");
    let rate = { use egui_kittest::kittest::Queryable; h.query_all_by_role(egui::accesskit::Role::SpinButton).map(|n| n.rect()).filter(|r| r.left() > 1590.0).min_by(|a, b| a.top().total_cmp(&b.top())).expect("the rate") };
    let steps = undo_steps(&h);
    drag(&mut h, rate.center(), rate.center() + egui::vec2(24.0, 0.0));
    settle(&mut h);
    let (la, lb) = (lens_of(&h, a), lens_of(&h, b));
    assert!(la.rate > 50.0 && la.rate == lb.rate, "{} {}", la.rate, lb.rate);
    assert_eq!((la.color, lb.color), (green, red));
    assert_eq!(undo_steps(&h), steps + 1, "a drag is one step");

    // one with a lens and one without: no type is shown, and nothing is copied over
    select(&mut h, &[a, orange]);
    assert_eq!(lens_list(&h).1, "");
    save(&mut h, "issue_186_07_mixed_selection");
    click_label(&mut h, "Frozen");
    assert!(lens_of(&h, a).frozen);
    assert_eq!(h.state().doc().unwrap().doc.find(orange).unwrap().effects.lens, None);
    // until a type is chosen: the orange square gets one, the green one keeps its own
    choose_lens(&mut h, "Transparency");
    let (la, lo) = (lens_of(&h, a), lens_of(&h, orange));
    assert_eq!((la.color, lo.color, lo.rate, lo.frozen), (green, ORANGE, 50.0, false));
    assert!(la.rate > 50.0 && la.frozen, "{la:?}");
    choose_lens(&mut h, "Color Add");
    let (la, lo) = (lens_of(&h, a), lens_of(&h, orange));
    assert_eq!((la.kind, la.color, lo.kind, lo.color), (LensKind::ColorAdd, green, LensKind::ColorAdd, ORANGE));
    choose_lens(&mut h, "No Lens Effect");
    let d = &h.state().doc().unwrap().doc;
    assert!([a, orange].iter().all(|id| d.find(*id).unwrap().effects.lens.is_none()));
    assert!(d.find(b).unwrap().effects.lens.is_some(), "not selected");
}

/// The eyedropper of the lens's color list: the color clicked goes to this lens at once, and not
/// to whichever lens opens the picker next. (The click closes the picker: when it was pressed and
/// let go within one frame, as in a drawing that takes long to draw, the color stayed waiting.)
#[test]
#[ignore]
fn visual_issue_186_the_eyedropper_of_the_color_list() {
    let (mut h, id, orange) = lens_scene();
    choose_lens(&mut h, "Transparency");
    let at = color_box(&h, "lens_color").center();
    click(&mut h, at);
    settle(&mut h);
    let dropper = h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(("coled_button", "Eyedropper".to_string())))).expect("the picker's eyedropper");
    click(&mut h, dropper.center());
    settle(&mut h);
    let p = scr(&h, (420.0, 420.0));
    move_to(&mut h, p);
    h.step();
    press(&mut h, p, true);
    press(&mut h, p, false);
    settle(&mut h);
    assert_eq!(selection(&h), [id], "the click takes a color, not the object");
    assert_eq!((lens_of(&h, id).color, fill_of(&h, id)), (ORANGE, Fill::Solid(ORANGE)));
    // the next object's picker opens with its own color
    crate::exec::apply_color(h.state_mut(), Some(CYAN), false);
    select(&mut h, &[orange]);
    choose_lens(&mut h, "Color Limit");
    crate::exec::apply_color(h.state_mut(), Some(Color::rgb(10, 90, 40)), false);
    settle(&mut h);
    let at = color_box(&h, "lens_color").center();
    click(&mut h, at);
    settle(&mut h);
    assert_eq!(lens_of(&h, orange).color, Color::rgb(10, 90, 40));
}

// ---- #178: the fountain fill of the Interactive Fill tool ----

use vector_core::style::{Gradient, GradientKind, SpreadMode};

const RED: Color = Color::rgb(230, 30, 40);
const BLUE: Color = Color::rgb(30, 60, 200);
/// The property bar of a fountain fill, and its field for the angle.
const FOUNTAIN_BAR: &str = "7f4de96f-e6cb-4f62-8c59-0180b7782b5f";
const ROTATE: &str = "vector:fill-rotate";

/// A selected 300 x 150 pt rectangle at (150, 300) with a fountain fill from red to blue, the
/// Interactive Fill tool, and the palette. The line of the fill runs from (150, 375) to (450, 375).
fn fountain_scene<'a>() -> (Harness<'a, AnyVectorApp>, vector_core::ObjId) {
    let mut h = doc_harness();
    h.state_mut().settings.default_palette_visible = true;
    let id = square_at(&mut h, (150.0, 300.0), 300.0, (RED.r, RED.g, RED.b));
    {
        let d = h.state_mut().doc_mut().unwrap();
        let o = d.doc.find_mut(id).unwrap();
        o.kind = ObjKind::Rect(RectShape { w: 300.0, h: 150.0, radii: [0.0; 4], corner: CornerType::default() });
        o.style.fill = Fill::Gradient(Gradient::linear(RED, BLUE));
        d.selection = vec![id];
    }
    h.state_mut().set_tool(ToolId::InteractiveFill);
    settle(&mut h);
    (h, id)
}

fn gradient_of(h: &Harness<'_, AnyVectorApp>, id: vector_core::ObjId) -> Gradient {
    match fill_of(h, id) {
        Fill::Gradient(g) => g,
        f => panic!("not a fountain fill any more: {f:?}"),
    }
}

/// The color nodes: where they are on the line, in percent, and their colors.
fn nodes_of(h: &Harness<'_, AnyVectorApp>, id: vector_core::ObjId) -> Vec<(f64, Color)> {
    gradient_of(h, id).stops.iter().map(|s| ((s.pos * 100.0).round(), s.color)).collect()
}

/// The angle of a fill as it is seen on the page.
fn angle_of(h: &Harness<'_, AnyVectorApp>, id: vector_core::ObjId) -> f64 {
    let d = h.state().doc().unwrap();
    gradient_of(h, id).angle(crate::fountain::space(d.doc.find(id).unwrap()))
}

fn picked_node(h: &Harness<'_, AnyVectorApp>) -> Option<usize> {
    crate::fountain::node(h.state()).map(|(_, i, _)| i)
}

/// A double-click with the mouse (a frame here is a quarter of a second).
fn double_click(h: &mut Harness<'_, AnyVectorApp>, p: egui::Pos2) {
    move_to(h, p);
    settle(h);
    for _ in 0..2 {
        press(h, p, true);
        press(h, p, false);
        h.step();
    }
    settle(h);
}

fn click_swatch(h: &mut Harness<'_, AnyVectorApp>, name: &str) -> Color {
    let (r, c) = palette_swatch(h, name);
    click(h, r.center());
    settle(h);
    c
}

/// Where an item of the fountain fill's bar is.
fn bar_item(h: &Harness<'_, AnyVectorApp>, id: &str) -> egui::Rect {
    let i = bar_ids(h, FOUNTAIN_BAR).iter().position(|x| x.starts_with(id)).unwrap_or_else(|| panic!("{id} isn't on the bar"));
    item_rect(h, FOUNTAIN_BAR, i)
}

/// The field of a slider of the bar, by its tip.
fn slider_at(h: &Harness<'_, AnyVectorApp>, tip: &str) -> egui::Rect {
    h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(("slider_field", tip.to_string())))).unwrap_or_else(|| panic!("no {tip} slider on the bar"))
}

/// Types a value into the field at `p` and presses Enter.
fn type_value(h: &mut Harness<'_, AnyVectorApp>, p: egui::Pos2, text: &str) {
    click(h, p);
    h.input_mut().events.push(egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND });
    h.step();
    type_letters(h, text);
    key(h, egui::Key::Enter, true);
    h.step();
    key(h, egui::Key::Enter, false);
    settle(h);
}

/// The request of the report: more colors in the gradient. They are added, moved, recolored and
/// removed on the canvas, each as one undo step.
#[test]
#[ignore]
fn visual_issue_178_color_nodes_on_the_canvas() {
    let (mut h, id) = fountain_scene();
    let steps = undo_steps(&h);
    let away = |h: &Harness<'_, AnyVectorApp>, x: f64| scr(h, (x, 330.0));
    let before = render(&mut h);
    // a double-click on the line adds a color, the one the fill has there: nothing looks different
    let p = scr(&h, (225.0, 375.0));
    double_click(&mut h, p);
    let n = nodes_of(&h, id);
    assert_eq!((n.len(), n[1].0, picked_node(&h)), (3, 25.0, Some(1)));
    assert_eq!(n[1].1, Color::rgb(180, 38, 80));
    assert_eq!(undo_steps(&h), steps + 1);
    let after = render(&mut h);
    for x in [180.0, 225.0, 300.0, 420.0] {
        let (a, b) = (pixel(&before, away(&h, x)), pixel(&after, away(&h, x)));
        assert!(about(a, b), "{x}: {a:?} {b:?}");
    }
    // a palette color goes to the selected node; the fill stays a fountain fill
    let yellow = click_swatch(&mut h, "Yellow");
    assert_eq!(nodes_of(&h, id), [(0.0, RED), (25.0, yellow), (100.0, BLUE)]);
    assert_eq!(undo_steps(&h), steps + 2);
    let img = render(&mut h);
    let c = crate::theme::to_c32(yellow);
    assert!(about(pixel(&img, away(&h, 225.0)), [c.r(), c.g(), c.b()]));
    save(&mut h, "issue_178_01_added_and_colored");
    // dragged along the line
    let (a, b) = (scr(&h, (225.0, 375.0)), scr(&h, (360.0, 390.0)));
    drag(&mut h, a, b);
    settle(&mut h);
    assert_eq!(nodes_of(&h, id), [(0.0, RED), (70.0, yellow), (100.0, BLUE)]);
    assert_eq!(undo_steps(&h), steps + 3);
    // a palette color dropped on the line is a new node, on a node it is its color
    let (r, green) = palette_swatch(&h, "Green");
    let q = scr(&h, (210.0, 375.0));
    drag(&mut h, r.center(), q);
    settle(&mut h);
    assert_eq!(nodes_of(&h, id), [(0.0, RED), (20.0, green), (70.0, yellow), (100.0, BLUE)]);
    assert_eq!((picked_node(&h), undo_steps(&h)), (Some(1), steps + 4));
    let (r, magenta) = palette_swatch(&h, "Magenta");
    let q = scr(&h, (360.0, 375.0));
    drag(&mut h, r.center(), q);
    settle(&mut h);
    assert_eq!(nodes_of(&h, id), [(0.0, RED), (20.0, green), (70.0, magenta), (100.0, BLUE)]);
    assert_eq!((picked_node(&h), undo_steps(&h)), (Some(2), steps + 5));
    // the last color, picked with a click
    let q = scr(&h, (450.0, 375.0));
    click(&mut h, q);
    settle(&mut h);
    assert_eq!((picked_node(&h), undo_steps(&h)), (Some(3), steps + 5), "a click alone changes nothing");
    let cyan = click_swatch(&mut h, "Cyan");
    assert_eq!(nodes_of(&h, id)[3], (100.0, cyan));
    save(&mut h, "issue_178_02_four_colors");
    // a double-click removes a color, but not the first and the last
    let q = scr(&h, (210.0, 375.0));
    double_click(&mut h, q);
    assert_eq!(nodes_of(&h, id), [(0.0, RED), (70.0, magenta), (100.0, cyan)]);
    assert_eq!(undo_steps(&h), steps + 7);
    let q = scr(&h, (150.0, 375.0));
    double_click(&mut h, q);
    assert_eq!(nodes_of(&h, id).len(), 3);
    assert_eq!(undo_steps(&h), steps + 7);
    assert!(has_label(&h, crate::fountain::ENDS_STAY), "no message why it stays");
    // Delete removes the picked color, never the object
    let q = scr(&h, (360.0, 375.0));
    click(&mut h, q);
    settle(&mut h);
    for _ in 0..3 {
        key(&mut h, egui::Key::Delete, true);
        key(&mut h, egui::Key::Delete, false);
        settle(&mut h);
    }
    assert_eq!(nodes_of(&h, id), [(0.0, RED), (100.0, cyan)]);
    assert_eq!(undo_steps(&h), steps + 8);
    // with no node picked, a palette color fills the object as before
    let q = scr(&h, (300.0, 320.0));
    click(&mut h, q);
    settle(&mut h);
    assert_eq!((picked_node(&h), selection(&h)), (None, vec![id]));
    let blue = click_swatch(&mut h, "Blue");
    assert_eq!(fill_of(&h, id), Fill::Solid(blue));
    // and all of it goes back one step at a time
    for _ in 0..9 {
        undo(&mut h);
    }
    assert_eq!((nodes_of(&h, id), undo_steps(&h)), (vec![(0.0, RED), (100.0, BLUE)], steps));
}

/// "Move the gradient in determinate angle": typed on the bar, or held to steps with Ctrl.
#[test]
#[ignore]
fn visual_issue_178_the_angle_of_the_fill() {
    use egui_kittest::kittest::Queryable;
    let (mut h, id) = fountain_scene();
    let steps = undo_steps(&h);
    let at = bar_item(&h, ROTATE).center();
    type_value(&mut h, at, "45");
    assert!((angle_of(&h, id) - 45.0).abs() < 1e-6, "{}", angle_of(&h, id));
    assert_eq!(undo_steps(&h), steps + 1);
    // it turned around the middle of the object, and its bands with it
    let d = h.state().doc().unwrap();
    let space = crate::fountain::space(d.doc.find(id).unwrap());
    let g = gradient_of(&h, id);
    assert!((space * g.center() - Point::new(300.0, 375.0)).hypot() < 1e-6);
    assert!(g.skew(space).abs() < 1e-6);
    let img = render(&mut h);
    let (a, b) = (pixel(&img, scr(&h, (330.0, 375.0))), pixel(&img, scr(&h, (300.0, 345.0))));
    assert!(about(a, b), "the same color along a band, square to the line: {a:?} {b:?}");
    // the Fill section of the Properties docker says the same, and turns it back
    h.state_mut().dockers.show(crate::dockers::DockerId::Properties);
    h.state_mut().dockers.ui.pr.tabbed = true;
    h.state_mut().dockers.ui.pr.tab = 1;
    settle(&mut h);
    save(&mut h, "issue_178_03_angle_typed");
    let field = |h: &Harness<'_, AnyVectorApp>, value: &str| {
        let all: Vec<_> = h.query_all_by_role(egui::accesskit::Role::SpinButton).filter(|n| n.rect().left() > 1590.0).map(|n| (n.rect(), egui_kittest::kittest::NodeT::accesskit_node(&n).value().unwrap_or_default())).collect();
        all.iter().find(|(_, v)| v.trim_start().starts_with(value)).unwrap_or_else(|| panic!("no {value} in the docker: {all:?}")).0
    };
    let at = field(&h, "45").center();
    type_value(&mut h, at, "30");
    assert!((angle_of(&h, id) - 30.0).abs() < 1e-6, "{}", angle_of(&h, id));
    let at = bar_item(&h, ROTATE).center();
    type_value(&mut h, at, "45");
    field(&h, "45");
    let steps = undo_steps(&h) - 1;
    // the end dragged with Ctrl stops at every step of the constrain angle
    let step = h.state().settings.constrain_angle;
    let end = {
        let d = h.state().doc().unwrap();
        crate::fountain::space(d.doc.find(id).unwrap()) * gradient_of(&h, id).end
    };
    let (a, b) = (scr(&h, (end.x, end.y)), scr(&h, (440.0, 352.0)));
    drag_mods(&mut h, a, b, egui::Modifiers::CTRL);
    settle(&mut h);
    let got = angle_of(&h, id);
    assert!((got / step - (got / step).round()).abs() < 1e-6 && got != 45.0, "{got} isn't a step of {step}");
    assert_eq!(undo_steps(&h), steps + 2);
    // without it the end goes where the pointer goes
    let end = {
        let d = h.state().doc().unwrap();
        crate::fountain::space(d.doc.find(id).unwrap()) * gradient_of(&h, id).end
    };
    let (a, b) = (scr(&h, (end.x, end.y)), scr(&h, (437.0, 341.0)));
    drag(&mut h, a, b);
    settle(&mut h);
    let got = angle_of(&h, id);
    assert!((got / step - (got / step).round()).abs() > 1e-3, "{got}");
    // a fill drawn with Ctrl held too
    let (a, b) = (scr(&h, (200.0, 420.0)), scr(&h, (330.0, 345.0)));
    drag_mods(&mut h, a, b, egui::Modifiers::CTRL);
    settle(&mut h);
    assert!((angle_of(&h, id) / step - (angle_of(&h, id) / step).round()).abs() < 1e-6, "{}", angle_of(&h, id));
    assert_eq!(nodes_of(&h, id), [(0.0, RED), (100.0, BLUE)], "drawn again, the fill keeps its colors");
    save(&mut h, "issue_178_04_drawn_with_ctrl");
}

/// A new fill is of the kind chosen on the bar, and changing the kind moves the line where the
/// new kind needs it.
#[test]
#[ignore]
fn visual_issue_178_the_kind_chosen_on_the_bar() {
    let (mut h, id) = fountain_scene();
    let centered = |g: &Gradient| (g.start - Point::new(0.5, 0.5)).hypot() < 1e-9 && (g.end - Point::new(1.0, 0.5)).hypot() < 1e-9;
    for (key, kind, name) in [("9189e1d9", GradientKind::Elliptical, "elliptical"), ("b04466f3", GradientKind::Conical, "conical"), ("8cabadd3", GradientKind::Rectangular, "rectangular")] {
        let at = bar_item(&h, key).center();
        click(&mut h, at);
        settle(&mut h);
        let g = gradient_of(&h, id);
        assert!(g.kind == kind && centered(&g), "{g:?}");
        save(&mut h, &format!("issue_178_05_{name}"));
    }
    // the middle of a rectangular fill has its first color, the edges of the object the last one
    let img = render(&mut h);
    let red = |x: f64, y: f64| pixel(&img, scr(&h, (x, y)))[0];
    let (mid, left, right) = (red(296.0, 384.0), red(156.0, 330.0), red(444.0, 420.0));
    assert!(mid > 190 && left < 60 && right < 60, "{mid} {left} {right}");
    // new fills are of the last kind chosen: drawn with the tool, and made with the button
    let b = square_at(&mut h, (100.0, 520.0), 120.0, (0, 160, 60));
    let c = square_at(&mut h, (300.0, 520.0), 120.0, (0, 160, 60));
    select(&mut h, &[b]);
    let (p, q) = (scr(&h, (160.0, 580.0)), scr(&h, (200.0, 560.0)));
    drag(&mut h, p, q);
    settle(&mut h);
    let g = gradient_of(&h, b);
    assert_eq!((g.kind, nodes_of(&h, b)), (GradientKind::Rectangular, vec![(0.0, Color::rgb(0, 160, 60)), (100.0, Color::WHITE)]));
    // its last color is the picked one: choosing it is the next click
    assert_eq!(picked_node(&h), Some(1));
    let yellow = click_swatch(&mut h, "Yellow");
    assert_eq!(nodes_of(&h, b)[1], (100.0, yellow));
    select(&mut h, &[c]);
    run_cmd(&mut h, Cmd::BarOption(0x57d25bb7));
    settle(&mut h);
    let g = gradient_of(&h, c);
    assert!(g.kind == GradientKind::Rectangular && centered(&g), "{g:?}");
    save(&mut h, "issue_178_06_new_fills_of_the_kind_chosen");
    // back to linear: across the object again
    select(&mut h, &[id]);
    let at = bar_item(&h, "31a78776").center();
    click(&mut h, at);
    settle(&mut h);
    let g = gradient_of(&h, id);
    assert_eq!((g.kind, g.start, g.end), (GradientKind::Linear, Point::new(0.0, 0.5), Point::new(1.0, 0.5)));
}

/// Every item of the bar does what it says: no empty boxes, and only the kinds of fill AnyVector
/// doesn't have are off.
#[test]
#[ignore]
fn visual_issue_178_the_whole_bar_works() {
    let (mut h, id) = fountain_scene();
    *crate::cmdbar::MISSING.lock().unwrap() = Some(Default::default());
    settle(&mut h);
    let missing = crate::cmdbar::MISSING.lock().unwrap().take().unwrap_or_default();
    let keys: Vec<&str> = bar_ids(&h, FOUNTAIN_BAR).into_iter().filter_map(|id| id.get(..8)).collect();
    let empty: Vec<_> = missing.iter().filter(|(_, item, _)| keys.iter().any(|k| item.ends_with(&format!("[{k}]")))).collect();
    assert!(empty.is_empty(), "not connected: {empty:?}");
    let off: Vec<&str> = bar_ids(&h, FOUNTAIN_BAR).into_iter().filter(|id| crate::ui::bind::enabled(h.state(), id) == Some(false)).map(|id| &id[..8]).collect();
    assert_eq!(off, ["d7f3e609", "067ed1ff", "4b50ea12", "8fbbe9a2", "c4be6b56"], "vector, bitmap, hatch, texture and PostScript fills");

    // a node to work on
    let p = scr(&h, (225.0, 375.0));
    double_click(&mut h, p);
    let steps = undo_steps(&h);
    let old = nodes_of(&h, id);

    // the sliders: the position and the transparency of the node, the acceleration of the fill
    let slide = |h: &mut Harness<'_, AnyVectorApp>, tip: &str, from: f32, to: f32| {
        let fr = slider_at(h, tip);
        let track = crate::propbar::fields::slider_track(fr);
        let at = |t: f32| egui::pos2(track.left() + t * track.width(), fr.bottom() - 3.0);
        drag(h, at(from), at(to));
        settle(h);
    };
    slide(&mut h, "Node position", 0.25, 0.6);
    assert_eq!(nodes_of(&h, id)[1], (60.0, old[1].1));
    assert_eq!(undo_steps(&h), steps + 1, "a drag is one step");
    slide(&mut h, "Node transparency", 0.0, 0.5);
    assert_eq!(gradient_of(&h, id).stops[1].color, old[1].1.with_alpha(128));
    assert_eq!(undo_steps(&h), steps + 2);
    let fr = slider_at(&h, "Acceleration");
    type_value(&mut h, egui::pos2(fr.center().x, fr.top() + 8.0), "40");
    assert_eq!(gradient_of(&h, id).accel, 40.0);
    assert_eq!(undo_steps(&h), steps + 3);
    save(&mut h, "issue_178_07_sliders");
    type_value(&mut h, egui::pos2(fr.center().x, fr.top() + 8.0), "0");

    // the color of the node, in the picker of the bar
    let field = h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(("color_field", "Node color".to_string())))).expect("the node's color");
    click(&mut h, field.center());
    settle(&mut h);
    save(&mut h, "issue_178_08_node_color");
    click(&mut h, field.left_bottom() + egui::vec2(70.0, 60.0));
    settle(&mut h);
    let c = gradient_of(&h, id).stops[1].color;
    assert!(c.with_alpha(255) != old[1].1 && c.a == 128, "{c:?}");
    assert_eq!(undo_steps(&h), steps + 5);
    key(&mut h, egui::Key::Escape, true);
    key(&mut h, egui::Key::Escape, false);
    settle(&mut h);

    // the buttons
    let push = |h: &mut Harness<'_, AnyVectorApp>, key: &str| {
        let at = bar_item(h, key).center();
        click(h, at);
        settle(h);
    };
    let (sel, before) = (picked_node(&h), nodes_of(&h, id));
    push(&mut h, "0cd734d9");
    let after = nodes_of(&h, id);
    assert_eq!((after[0].1, after[1].0, after[2].1), (before[2].1, 40.0, before[0].1), "Reverse Fill");
    assert_eq!((sel, picked_node(&h)), (Some(1), Some(1)));
    push(&mut h, "946061b6");
    assert!(gradient_of(&h, id).smooth);
    push(&mut h, "946061b6");
    assert!(!gradient_of(&h, id).smooth);
    push(&mut h, "df0cfc14");
    assert!(!gradient_of(&h, id).free_scale);
    push(&mut h, "df0cfc14");
    assert!(gradient_of(&h, id).free_scale);
    // the arrangement shows when the fill is smaller than the object
    crate::propbar::edit_sel(h.state_mut(), "Fountain Fill", |o| {
        if let Fill::Gradient(g) = &mut o.style.fill {
            *g = Gradient { start: Point::new(0.4, 0.5), end: Point::new(0.6, 0.5), side: None, ..Gradient::linear(RED, BLUE) };
        }
    });
    settle(&mut h);
    push(&mut h, "a31a71d3");
    save(&mut h, "issue_178_09_arrangement");
    click_label(&mut h, "Repeat and Mirror");
    settle(&mut h);
    assert_eq!(gradient_of(&h, id).spread, SpreadMode::Reflect);
    let img = render(&mut h);
    let at = |x: f64| pixel(&img, scr(&h, (x, 330.0)));
    assert!(about(at(270.0), [RED.r, RED.g, RED.b]) && about(at(330.0), [BLUE.r, BLUE.g, BLUE.b]) && about(at(390.0), [RED.r, RED.g, RED.b]), "{:?} {:?} {:?}", at(270.0), at(330.0), at(390.0));
    run_cmd(&mut h, Cmd::BarOption(0xb06b83b2));
    assert_eq!(gradient_of(&h, id).spread, SpreadMode::Repeat);
    run_cmd(&mut h, Cmd::BarOption(0x3ede8282));
    assert_eq!(gradient_of(&h, id).spread, SpreadMode::Pad);

    // the fill picker
    push(&mut h, "62577dd4");
    save(&mut h, "issue_178_10_fill_picker");
    let r = bar_item(&h, "62577dd4");
    click(&mut h, r.left_bottom() + egui::vec2(35.0, 75.0));
    settle(&mut h);
    assert_eq!(gradient_of(&h, id).stops.len(), 3, "the preset with three colors: {:?}", nodes_of(&h, id));
}

/// The midpoint between two colors and the second axis are dragged on the canvas.
#[test]
#[ignore]
fn visual_issue_178_midpoint_and_second_axis() {
    let (mut h, id) = fountain_scene();
    let steps = undo_steps(&h);
    let (a, b) = (scr(&h, (300.0, 375.0)), scr(&h, (210.0, 380.0)));
    drag(&mut h, a, b);
    settle(&mut h);
    let g = gradient_of(&h, id);
    assert!((g.stops[0].mid - 0.2).abs() < 0.01, "{:?}", g.stops);
    assert_eq!((g.start, g.end, undo_steps(&h)), (Point::new(0.0, 0.5), Point::new(1.0, 0.5), steps + 1));
    // half of each color is there now
    let img = render(&mut h);
    let mid = pixel(&img, scr(&h, (210.0, 330.0)));
    assert!(about(mid, half([RED.r, RED.g, RED.b], [BLUE.r, BLUE.g, BLUE.b])), "{mid:?}");
    save(&mut h, "issue_178_11_midpoint");
    // the round handle leans the bands; the line stays
    let side = {
        let d = h.state().doc().unwrap();
        let (o, _, side) = g.axes(crate::fountain::space(d.doc.find(id).unwrap()));
        o + side
    };
    let (a, b) = (scr(&h, (side.x, side.y)), scr(&h, (side.x + 60.0, side.y)));
    drag(&mut h, a, b);
    settle(&mut h);
    let g = gradient_of(&h, id);
    let space = crate::fountain::space(h.state().doc().unwrap().doc.find(id).unwrap());
    assert!(g.skew(space).abs() > 10.0, "{}", g.skew(space));
    assert_eq!((g.start, g.end, undo_steps(&h)), (Point::new(0.0, 0.5), Point::new(1.0, 0.5), steps + 2));
    save(&mut h, "issue_178_12_second_axis");
    // Free Scale and Skew off: square again, and no round handle
    run_cmd(&mut h, Cmd::BarOption(0xdf0cfc14));
    settle(&mut h);
    let g = gradient_of(&h, id);
    assert!(!g.free_scale && g.skew(space).abs() < 1e-6);
    save(&mut h, "issue_178_13_not_free");
    for _ in 0..3 {
        undo(&mut h);
    }
    assert_eq!(gradient_of(&h, id), Gradient::linear(RED, BLUE));
}

/// With several objects the bar changes the fountain fill of each and keeps its colors, a color
/// node is only changed in its own object, and undo doesn't pick another node.
#[test]
#[ignore]
fn visual_issue_178_several_objects() {
    let (mut h, a) = fountain_scene();
    let green = Color::rgb(0, 160, 60);
    let b = square_at(&mut h, (200.0, 520.0), 150.0, (0, 0, 0));
    h.state_mut().doc_mut().unwrap().doc.find_mut(b).unwrap().style.fill = Fill::Gradient(Gradient::linear(green, Color::WHITE));
    let plain = square_at(&mut h, (400.0, 520.0), 100.0, (90, 90, 90));
    select(&mut h, &[a, b, plain]);
    let steps = undo_steps(&h);
    let at = bar_item(&h, ROTATE).center();
    type_value(&mut h, at, "90");
    assert!((angle_of(&h, a) - 90.0).abs() < 1e-6 && (angle_of(&h, b) - 90.0).abs() < 1e-6);
    assert_eq!((nodes_of(&h, a)[0].1, nodes_of(&h, b)[0].1, undo_steps(&h)), (RED, green, steps + 1));
    assert_eq!(fill_of(&h, plain), Fill::Solid(Color::rgb(90, 90, 90)));
    // the second object's first color
    let p = scr(&h, (275.0, 670.0));
    click(&mut h, p);
    settle(&mut h);
    assert_eq!((selection(&h).len(), picked_node(&h)), (3, Some(0)));
    let yellow = click_swatch(&mut h, "Yellow");
    assert_eq!((nodes_of(&h, a)[0].1, nodes_of(&h, b)[0].1), (RED, yellow));
    save(&mut h, "issue_178_14_several_objects");
    // undo keeps the node picked while it is the same one, and picks no other
    undo(&mut h);
    settle(&mut h);
    assert_eq!((nodes_of(&h, b)[0].1, picked_node(&h)), (green, Some(0)));
    let p = scr(&h, (275.0, 595.0 + 30.0));
    double_click(&mut h, p);
    assert_eq!((nodes_of(&h, b).len(), picked_node(&h)), (3, Some(1)));
    undo(&mut h);
    settle(&mut h);
    assert_eq!((nodes_of(&h, b).len(), picked_node(&h)), (2, None));
}

/// A fountain fill given to a group is changed on its bar too: every object in it that has one.
#[test]
fn issue_178_the_bar_works_on_a_group() {
    let (mut h, a) = fountain_scene();
    let green = Color::rgb(0, 160, 60);
    let b = square_at(&mut h, (200.0, 520.0), 150.0, (0, 0, 0));
    let plain = square_at(&mut h, (400.0, 520.0), 100.0, (90, 90, 90));
    let d = h.state_mut().doc_mut().unwrap();
    d.doc.find_mut(b).unwrap().style.fill = Fill::Gradient(Gradient::linear(green, Color::WHITE));
    let g = vector_core::ops::group(&mut d.doc, &[a, b, plain]).unwrap();
    d.history.touch();
    select(&mut h, &[g]);
    let steps = undo_steps(&h);
    let p = bar_item(&h, ROTATE).center();
    type_value(&mut h, p, "90");
    assert!((angle_of(&h, a) - 90.0).abs() < 1e-6 && (angle_of(&h, b) - 90.0).abs() < 1e-6, "{} {}", angle_of(&h, a), angle_of(&h, b));
    let p = bar_item(&h, "0cd734d9").center();
    click(&mut h, p);
    settle(&mut h);
    assert_eq!((nodes_of(&h, a)[0].1, nodes_of(&h, b)[0].1, undo_steps(&h)), (BLUE, Color::WHITE, steps + 2));
    assert_eq!(fill_of(&h, plain), Fill::Solid(Color::rgb(90, 90, 90)));
}

/// The Transparency tool shares the line: it still has its two ends, and Ctrl holds its angle too.
#[test]
#[ignore]
fn visual_issue_178_the_transparency_tool() {
    let (mut h, id) = fountain_scene();
    h.state_mut().set_tool(ToolId::Transparency);
    settle(&mut h);
    let (a, b) = (scr(&h, (170.0, 440.0)), scr(&h, (330.0, 320.0)));
    drag_mods(&mut h, a, b, egui::Modifiers::CTRL);
    settle(&mut h);
    let step = h.state().settings.constrain_angle;
    let trans = |h: &Harness<'_, AnyVectorApp>| match h.state().doc().unwrap().doc.find(id).unwrap().style.transparency.clone() {
        vector_core::Transparency::Gradient(g) => g,
        t => panic!("{t:?}"),
    };
    let space = crate::fountain::space(h.state().doc().unwrap().doc.find(id).unwrap());
    let g = trans(&h);
    assert!((g.angle(space) / step - (g.angle(space) / step).round()).abs() < 1e-6 && g.skew(space).abs() < 1e-6, "{g:?}");
    let end = space * g.end;
    let (a, b) = (scr(&h, (end.x, end.y)), scr(&h, (420.0, 400.0)));
    drag(&mut h, a, b);
    settle(&mut h);
    let end = space * trans(&h).end;
    assert!((end - Point::new(420.0, 400.0)).hypot() < 6.0, "{end:?}");
    save(&mut h, "issue_178_15_transparency");
    // there are no color nodes to pick: a palette color is the fill of the object
    let yellow = click_swatch(&mut h, "Yellow");
    assert_eq!(fill_of(&h, id), Fill::Solid(yellow));
}
