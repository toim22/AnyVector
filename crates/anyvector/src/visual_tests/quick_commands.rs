//! #128, commands for what people had macros for: Toggle View, Quick Dimensions, the Distribute
//! commands, Divide Rectangle, and the area and outline length of the selection.

use super::*;
use crate::dockers::DockerId;
use crate::docview::ViewMode;
use egui::{Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};
use vector_core::object::dimension_label;
use vector_core::ops::Distribute;
use vector_core::Unit;

const MM: f64 = 72.0 / 25.4;
/// The items added to the menus, with the menu, the submenu and the caption each is found under.
const ITEMS: [(&str, &[&str], Cmd); 11] = [
    ("View", &["Toggle View"], Cmd::ToggleView),
    ("Object", &["Align and Distribute", "Distribute Left"], Cmd::Distribute(Distribute::Left)),
    ("Object", &["Align and Distribute", "Distribute Centers Horizontally"], Cmd::Distribute(Distribute::CenterH)),
    ("Object", &["Align and Distribute", "Distribute Right"], Cmd::Distribute(Distribute::Right)),
    ("Object", &["Align and Distribute", "Distribute Spacing Horizontally"], Cmd::Distribute(Distribute::SpacingH)),
    ("Object", &["Align and Distribute", "Distribute Top"], Cmd::Distribute(Distribute::Top)),
    ("Object", &["Align and Distribute", "Distribute Centers Vertically"], Cmd::Distribute(Distribute::CenterV)),
    ("Object", &["Align and Distribute", "Distribute Bottom"], Cmd::Distribute(Distribute::Bottom)),
    ("Object", &["Align and Distribute", "Distribute Spacing Vertically"], Cmd::Distribute(Distribute::SpacingV)),
    ("Object", &["Quick Dimensions"], Cmd::QuickDimensions),
    ("Object", &["Divide Rectangle..."], Cmd::DivideRectangle),
];

/// A drawing in millimeters.
fn metric(h: &mut Harness<'_, AnyVectorApp>) {
    let d = h.state_mut().doc_mut().unwrap();
    d.doc.settings.unit = Unit::Millimeters;
    d.doc.settings.ruler_origin = Point::ZERO;
}

/// A blue rectangle, in millimeters from the top left corner of the page, selected.
fn rect(h: &mut Harness<'_, AnyVectorApp>, at: (f64, f64), size: (f64, f64)) -> u64 {
    let d = h.state_mut().doc_mut().unwrap();
    let id = d.doc.new_id();
    let mut st = Style::default();
    st.fill = Fill::Solid(Color::rgb(0x1e, 0x90, 0xff));
    let kind = ObjKind::Rect(RectShape { w: size.0 * MM, h: size.1 * MM, radii: [0.0; 4], corner: CornerType::Round });
    d.add_objects("test", vec![Object::new(id, kind, Affine::translate((at.0 * MM, at.1 * MM)), st)]);
    settle(h);
    id
}

fn select(h: &mut Harness<'_, AnyVectorApp>, ids: &[u64]) {
    h.state_mut().doc_mut().unwrap().selection = ids.to_vec();
    settle(h);
}

/// The box around an object in millimeters: left, top, width and height.
fn place(h: &Harness<'_, AnyVectorApp>, id: u64) -> [f64; 4] {
    let r = bounds_of(h, id);
    [r.x0 / MM, r.y0 / MM, r.width() / MM, r.height() / MM].map(|v| (v * 1000.0).round() / 1000.0)
}

fn view(h: &Harness<'_, AnyVectorApp>) -> ViewMode {
    h.state().doc().unwrap().view_mode
}

/// Choose an entry of a menu by clicking the way there. A row's name holds its shortcut or the
/// arrow of its submenu too.
fn choose(h: &mut Harness<'_, AnyVectorApp>, menu: &str, path: &[&str]) {
    open_menu(h, menu);
    settle(h);
    for p in path {
        let row = |l: &str| l == *p || l.strip_prefix(p).is_some_and(|rest| rest.starts_with([' ', '\n']) || !rest.is_ascii());
        let at = h.query_all_by_label_contains(p).find(|n| n.accesskit_node().label().is_some_and(|l| row(&l))).unwrap_or_else(|| panic!("no '{p}' in the menu {menu}")).rect().center();
        click(h, at);
        settle(h);
    }
}

/// Click a field of a dialog and type over what it holds.
fn type_over(h: &mut Harness<'_, AnyVectorApp>, at: egui::Pos2, text: &str) {
    click(h, at);
    h.input_mut().events.push(egui::Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND });
    h.step();
    type_letters(h, text);
    key(h, Key::Tab, true);
    key(h, Key::Tab, false);
    settle(h);
}

/// The columns, the rows and the spacing of Divide Rectangle.
fn fields(h: &Harness<'_, AnyVectorApp>) -> [egui::Pos2; 3] {
    ["Columns:", "Rows:", "Spacing:"].map(|caption| {
        let at = h.get_by_label(caption).rect();
        let row = h.query_all_by_role(egui::accesskit::Role::SpinButton).map(|n| n.rect().center()).filter(|p| (p.y - at.center().y).abs() < 6.0 && p.x > at.right());
        row.min_by(|a, b| a.x.total_cmp(&b.x)).unwrap_or_else(|| panic!("{caption} has no field"))
    })
}

// ---- Toggle View ----

/// Shift+F9 and View ▸ Toggle View go between the last two view modes, whatever these are, and
/// change nothing in the drawing.
#[test]
fn toggle_view_goes_between_the_last_two_view_modes() {
    let mut h = dialog_harness();
    let steps = undo_steps(&h);
    let toggle = |h: &mut Harness<'_, AnyVectorApp>| {
        key_tap(h, Key::F9, None, Modifiers::SHIFT);
        settle(h);
        view(h)
    };
    assert_eq!(view(&h), ViewMode::Enhanced);
    assert_eq!(toggle(&mut h), ViewMode::Wireframe, "nothing was chosen before");
    assert_eq!(toggle(&mut h), ViewMode::Enhanced);
    run_cmd(&mut h, Cmd::ViewMode(ViewMode::Normal));
    assert_eq!(toggle(&mut h), ViewMode::Enhanced);
    assert_eq!(toggle(&mut h), ViewMode::Normal);
    // chosen again: the one before stays the one before
    run_cmd(&mut h, Cmd::ViewMode(ViewMode::Normal));
    assert_eq!(toggle(&mut h), ViewMode::Enhanced);
    choose(&mut h, "View", &["Toggle View"]);
    assert_eq!(view(&h), ViewMode::Normal);
    assert!(!h.state().fullscreen_preview, "Shift+F9 is not F9");
    assert_eq!(undo_steps(&h), steps);
}

/// Each window goes back to its own last view mode; that of a pattern leaves Pattern Preview and
/// comes back to it.
#[test]
fn every_window_toggles_its_own_view_modes() {
    let mut h = dialog_harness();
    run_cmd(&mut h, Cmd::ViewMode(ViewMode::Pixels));
    let id = rect(&mut h, (20.0, 30.0), (30.0, 30.0));
    let r = bounds_of(&h, id);
    let d = h.state_mut().doc_mut().unwrap();
    let name = crate::dialogs::object::make_pattern(&mut d.doc, 0, r, 0, 1).unwrap();
    let fill = d.doc.patterns.iter().find(|p| p.name == name).unwrap().fill.clone();
    crate::dialogs::object::edit_pattern(h.state_mut(), &fill);
    settle(&mut h);
    let toggle = |h: &mut Harness<'_, AnyVectorApp>| {
        run_cmd(h, Cmd::ToggleView);
        view(h)
    };
    assert_eq!(view(&h), ViewMode::PatternPreview);
    assert_eq!([toggle(&mut h), toggle(&mut h)], [ViewMode::Enhanced, ViewMode::PatternPreview]);
    h.state_mut().active = Some(0);
    settle(&mut h);
    assert_eq!([toggle(&mut h), toggle(&mut h)], [ViewMode::Enhanced, ViewMode::Pixels]);
}

// ---- Quick Dimensions ----

/// The width above the selection and its height at the left, in one undo step; they go with the
/// object and read its new size, at the scale of the drawing.
#[test]
fn quick_dimensions_measure_the_selection() {
    let mut h = dialog_harness();
    metric(&mut h);
    let id = rect(&mut h, (40.0, 60.0), (100.0, 50.0));
    let steps = undo_steps(&h);
    choose(&mut h, "Object", &["Quick Dimensions"]);
    assert_eq!(undo_steps(&h), steps + 1);
    let [width, height] = sel(&h)[..] else { panic!("both are selected: {:?}", sel(&h)) };
    let label = |h: &Harness<'_, AnyVectorApp>, id: u64| match &h.state().doc().unwrap().doc.find(id).unwrap().kind {
        ObjKind::Dimension(d) => dimension_label(d).0,
        k => panic!("{k:?}"),
    };
    assert_eq!((label(&h, width), label(&h, height)), ("100.00 mm".to_string(), "50.00 mm".to_string()));
    // clear of the rectangle, not far away
    let (r, w, t) = (bounds_of(&h, id), bounds_of(&h, width), bounds_of(&h, height));
    let line = |h: &Harness<'_, AnyVectorApp>, id: u64| match &h.state().doc().unwrap().doc.find(id).unwrap().kind {
        ObjKind::Dimension(d) => d.points[2],
        _ => unreachable!(),
    };
    assert!(line(&h, width).y < r.y0 - 10.0 && w.y0 > r.y0 - 60.0, "{w:?} above {r:?}");
    assert!(line(&h, height).x < r.x0 - 10.0 && t.x0 > r.x0 - 60.0, "{t:?} at the left of {r:?}");
    // they follow the rectangle
    select(&mut h, &[id]);
    h.state_mut().doc_mut().unwrap().transform_selection("test", Affine::translate((30.0, 40.0)) * Affine::scale_about(2.0, r.origin()));
    settle(&mut h);
    assert_eq!((label(&h, width), label(&h, height)), ("200.00 mm".to_string(), "100.00 mm".to_string()));
    assert!((line(&h, width).y - line_y_above(&h, id)).abs() < 40.0, "the line went along");
    undo(&mut h);
    undo(&mut h);
    assert_eq!(object_count(&h), 1);
    // a plan at 1:50: other values, as near to the rectangle as before
    h.state_mut().doc_mut().unwrap().modify("Drawing Scale", |doc, _| assert!(doc.settings.set_scale("1:50")));
    select(&mut h, &[id]);
    run_cmd(&mut h, Cmd::QuickDimensions);
    let [scaled, tall] = sel(&h)[..] else { panic!("both are selected: {:?}", sel(&h)) };
    assert_eq!((label(&h, scaled), label(&h, tall)), ("5000.00 mm".to_string(), "2500.00 mm".to_string()));
    assert!((line(&h, scaled).y - line_y_above(&h, id)).abs() < 0.01);
}

fn line_y_above(h: &Harness<'_, AnyVectorApp>, id: u64) -> f64 {
    bounds_of(h, id).y0 - 24.0
}

/// Of several objects the dimensions hold on to those at the edges, and what stands between them
/// doesn't matter. A straight line has one size; a dimension isn't measured.
#[test]
fn quick_dimensions_hold_on_to_the_objects_at_the_edges() {
    let mut h = dialog_harness();
    metric(&mut h);
    let a = rect(&mut h, (20.0, 60.0), (30.0, 30.0));
    let b = rect(&mut h, (70.0, 40.0), (20.0, 20.0));
    let c = rect(&mut h, (110.0, 80.0), (40.0, 20.0));
    select(&mut h, &[a, b, c]);
    run_cmd(&mut h, Cmd::QuickDimensions);
    settle(&mut h);
    let made = sel(&h);
    let links = |h: &Harness<'_, AnyVectorApp>, id: u64| match &h.state().doc().unwrap().doc.find(id).unwrap().kind {
        ObjKind::Dimension(d) => (dimension_label(d).0, d.links.iter().map(|l| l.as_ref().map(|l| l.obj)).collect::<Vec<_>>()),
        k => panic!("{k:?}"),
    };
    assert_eq!(links(&h, made[0]), ("130.00 mm".to_string(), vec![Some(a), Some(c)]));
    assert_eq!(links(&h, made[1]), ("60.00 mm".to_string(), vec![Some(b), Some(c)]));
    // dimensions only: nothing to measure
    let item = crate::customize::item_for_cmd(Cmd::QuickDimensions).unwrap();
    assert_eq!(crate::ui::bind::enabled(h.state(), item.id), Some(false));
    let n = object_count(&h);
    run_cmd(&mut h, Cmd::QuickDimensions);
    assert_eq!(object_count(&h), n);
    // a level line
    let d = h.state_mut().doc_mut().unwrap();
    let id = d.doc.new_id();
    d.add_objects("test", vec![Object::new(id, line_curve(&[(100.0, 400.0), (300.0, 400.0)]), Affine::IDENTITY, Style::default())]);
    run_cmd(&mut h, Cmd::QuickDimensions);
    assert_eq!(object_count(&h), n + 2, "the line and its length");
}

// ---- Distribute ----

/// The eight ways of the Align and Distribute docker are on the Object menu.
#[test]
fn distribute_from_the_menu() {
    let mut h = dialog_harness();
    metric(&mut h);
    let ids = [((10.0, 10.0), (20.0, 20.0)), ((40.0, 45.0), (10.0, 30.0)), ((130.0, 120.0), (40.0, 10.0))].map(|(at, size)| rect(&mut h, at, size));
    for (k, row, edge) in [(0, "Distribute Left", 0.0), (0, "Distribute Centers Horizontally", 0.5), (0, "Distribute Right", 1.0), (1, "Distribute Top", 0.0), (1, "Distribute Centers Vertically", 0.5), (1, "Distribute Bottom", 1.0)] {
        select(&mut h, &ids);
        choose(&mut h, "Object", &["Align and Distribute", row]);
        let at = ids.map(|id| place(&h, id)).map(|p| p[k] + p[k + 2] * edge);
        assert!((at[1] - at[0] - (at[2] - at[1])).abs() < 0.01, "{row}: {at:?}");
        undo(&mut h);
    }
    for (k, row) in [(0, "Distribute Spacing Horizontally"), (1, "Distribute Spacing Vertically")] {
        select(&mut h, &ids);
        choose(&mut h, "Object", &["Align and Distribute", row]);
        let p = ids.map(|id| place(&h, id));
        assert!((p[1][k] - p[0][k] - p[0][k + 2] - (p[2][k] - p[1][k] - p[1][k + 2])).abs() < 0.01, "{row}: {p:?}");
        undo(&mut h);
    }
    // nothing lies between two objects
    let on = |h: &Harness<'_, AnyVectorApp>| crate::ui::bind::enabled(h.state(), "vector:distribute-left");
    assert_eq!(on(&h), Some(true));
    select(&mut h, &ids[..2]);
    assert_eq!(on(&h), Some(false));
}

// ---- Divide Rectangle ----

/// The dialog takes columns, rows and the space between; OK puts the rectangles in the place of the
/// selected one in one undo step, selected.
#[test]
fn divide_rectangle_from_its_dialog() {
    let mut h = dialog_harness();
    metric(&mut h);
    let id = rect(&mut h, (20.0, 30.0), (100.0, 50.0));
    let steps = undo_steps(&h);
    choose(&mut h, "Object", &["Divide Rectangle..."]);
    let at = fields(&h);
    type_over(&mut h, at[0], "3");
    type_over(&mut h, at[1], "2");
    type_over(&mut h, at[2], "7.25");
    click_label(&mut h, "OK");
    settle(&mut h);
    assert!(!h.state().dialogs.any_modal_open());
    let ids = sel(&h);
    let cells: Vec<[f64; 4]> = ids.iter().map(|id| place(&h, *id)).collect();
    let (w, d) = (28.5, 21.375);
    assert_eq!(cells, [[20.0, 30.0, w, d], [55.75, 30.0, w, d], [91.5, 30.0, w, d], [20.0, 58.625, w, d], [55.75, 58.625, w, d], [91.5, 58.625, w, d]]);
    assert_eq!((object_count(&h), undo_steps(&h)), (6, steps + 1));
    // again on another one with Repeat
    let other = rect(&mut h, (20.0, 100.0), (40.0, 25.0));
    run_cmd(&mut h, Cmd::Repeat);
    settle(&mut h);
    assert!(sel(&h).len() == 6 && !sel(&h).contains(&other));
    assert_eq!(place(&h, sel(&h)[0]), [20.0, 100.0, 8.5, 8.875]);
    undo(&mut h);
    undo(&mut h);
    undo(&mut h);
    assert_eq!((object_count(&h), place(&h, id)), (1, [20.0, 30.0, 100.0, 50.0]));
}

/// The space between is a length of the drawing: 1 m in a plan at 1:50 is 20 mm on the page. When it
/// leaves no room for the rectangles, OK is off; Cancel leaves the rectangle alone.
#[test]
fn divide_rectangle_in_a_scaled_drawing_and_without_room() {
    let mut h = dialog_harness();
    metric(&mut h);
    let id = rect(&mut h, (20.0, 30.0), (100.0, 50.0));
    h.state_mut().doc_mut().unwrap().modify("Drawing Scale", |doc, _| assert!(doc.settings.set_scale("1:50")));
    select(&mut h, &[id]);
    run_cmd(&mut h, Cmd::DivideRectangle);
    settle(&mut h);
    let at = fields(&h);
    type_over(&mut h, at[2], "2500");
    let note = "The spacing leaves no room for the rectangles.";
    assert!(has_label(&h, note), "50 mm between two rows leave nothing of a height of 50 mm");
    click_label(&mut h, "OK");
    assert!(h.state().dialogs.divide.is_some() && object_count(&h) == 1, "OK is off");
    type_over(&mut h, at[2], "1000");
    assert!(!has_label(&h, note));
    click_label(&mut h, "OK");
    settle(&mut h);
    assert_eq!(sel(&h).iter().map(|id| place(&h, *id)).collect::<Vec<_>>(), [[20.0, 30.0, 40.0, 15.0], [80.0, 30.0, 40.0, 15.0], [20.0, 65.0, 40.0, 15.0], [80.0, 65.0, 40.0, 15.0]]);
    undo(&mut h);
    select(&mut h, &[id]);
    let steps = undo_steps(&h);
    run_cmd(&mut h, Cmd::DivideRectangle);
    settle(&mut h);
    click_label(&mut h, "Cancel");
    assert!(h.state().dialogs.divide.is_none() && object_count(&h) == 1 && undo_steps(&h) == steps);
    // what is no single rectangle has no dialog
    let two = rect(&mut h, (20.0, 100.0), (40.0, 25.0));
    for ids in [vec![], vec![id, two]] {
        select(&mut h, &ids);
        assert_eq!(crate::ui::bind::enabled(h.state(), "vector:divide-rectangle"), Some(false));
        run_cmd(&mut h, Cmd::DivideRectangle);
        settle(&mut h);
        assert!(h.state().dialogs.divide.is_none());
        run_cmd(&mut h, Cmd::DivideRectangleInto(2, 2, 0.0));
        assert_eq!(object_count(&h), 2);
    }
}

// ---- Area and outline length ----

/// The text drawn to the right of a caption in the Properties docker.
fn fact(h: &Harness<'_, AnyVectorApp>, caption: &str) -> Option<String> {
    let mut all = vec![];
    texts_drawn(h, &mut all);
    let at = all.iter().find(|t| t.0 == caption)?.1;
    all.iter().filter(|t| t.1.left() > at.right() && (t.1.center().y - at.center().y).abs() < 6.0).min_by(|a, b| a.1.left().total_cmp(&b.1.left())).map(|t| t.0.clone())
}

fn show_summary(h: &mut Harness<'_, AnyVectorApp>) {
    let app = h.state_mut();
    app.dockers.show(DockerId::Properties);
    (app.dockers.ui.pr.tabbed, app.dockers.ui.pr.summary, app.dockers.ui.pr.tab) = (true, true, 6);
    settle(h);
}

/// Wait for the sums of a large selection.
fn measured(h: &mut Harness<'_, AnyVectorApp>) -> (Option<String>, Option<String>) {
    let start = std::time::Instant::now();
    while fact(h, "Area:").as_deref() == Some("...") || fact(h, "Outline length:").as_deref() == Some("...") {
        assert!(start.elapsed().as_secs() < 60, "still measuring");
        h.step();
    }
    (fact(h, "Area:"), fact(h, "Outline length:"))
}

/// Properties ▸ Summary tells the area and the outline length of what is selected, in the unit and
/// at the scale of the drawing.
#[test]
fn the_summary_shows_area_and_outline_length() {
    let some = |a: &str, l: &str| (Some(a.to_string()), Some(l.to_string()));
    let mut h = dialog_harness();
    metric(&mut h);
    show_summary(&mut h);
    let a = rect(&mut h, (20.0, 30.0), (100.0, 50.0));
    assert_eq!(measured(&mut h), some("5000.00 mm²", "300.00 mm"));
    let b = rect(&mut h, (20.0, 100.0), (10.0, 10.0));
    assert_eq!(measured(&mut h), some("100.00 mm²", "40.00 mm"));
    select(&mut h, &[a, b]);
    assert_eq!(measured(&mut h), some("5100.00 mm²", "340.00 mm"));
    run_cmd(&mut h, Cmd::Group);
    settle(&mut h);
    assert_eq!(measured(&mut h), some("5100.00 mm²", "340.00 mm"));
    let doc = |h: &mut Harness<'_, AnyVectorApp>, unit: Unit, scale: &str| {
        h.state_mut().doc_mut().unwrap().modify("test", |doc, _| {
            doc.settings.unit = unit;
            assert!(doc.settings.set_scale(scale));
        });
        settle(h);
        measured(h)
    };
    assert_eq!(doc(&mut h, Unit::Meters, "1:100"), some("51.00 m²", "34.00 m"));
    assert_eq!(doc(&mut h, Unit::Inches, "1:1"), some("7.91 in²", "13.39 in"));
    // a line has a length only, a dimension neither
    let d = h.state_mut().doc_mut().unwrap();
    d.doc.settings.unit = Unit::Millimeters;
    let id = d.doc.new_id();
    d.add_objects("test", vec![Object::new(id, line_curve(&[(0.0, 400.0), (100.0 * MM, 400.0)]), Affine::IDENTITY, Style::default())]);
    settle(&mut h);
    assert_eq!(measured(&mut h), (None, Some("100.00 mm".to_string())));
    run_cmd(&mut h, Cmd::QuickDimensions);
    settle(&mut h);
    assert_eq!(measured(&mut h), (None, None));
}

/// What takes long to measure doesn't hold the window up: the docker shows that it is on its way, the
/// numbers come by themselves there and in the status bar, and the window rests before and after.
#[test]
fn a_heavy_selection_is_measured_in_the_background() {
    use kurbo::Shape;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let mut h = dialog_harness();
    metric(&mut h);
    show_summary(&mut h);
    h.state_mut().settings.show_tool_hints = 1;
    // a net of 500 bars, 0.2 x 100 mm: even-odd, each crossing is a hole
    let mut net = kurbo::BezPath::new();
    for k in 0..250 {
        let at = k as f64 * 0.4 * MM;
        for (w, h, x, y) in [(0.2, 100.0, at, 0.0), (100.0, 0.2, 0.0, at)] {
            net.extend(kurbo::Rect::new(x, y, x + w * MM, y + h * MM).path_elements(0.1));
        }
    }
    let d = h.state_mut().doc_mut().unwrap();
    let mut o = Object::new(d.doc.new_id(), ObjKind::Path(vector_core::path::NodePath::from_bez(&net)), Affine::translate((100.0, 100.0)), Style::default());
    (o.style.fill, o.style.even_odd) = (Fill::Solid(Color::BLACK), true);
    d.add_objects("test", vec![o]);
    // from here on only the frames the window asks for
    let asked = std::sync::Arc::new(AtomicBool::new(false));
    let ask = asked.clone();
    h.ctx.set_request_repaint_callback(move |r| {
        if r.delay.is_zero() {
            ask.store(true, SeqCst);
        }
    });
    let rest = |h: &mut Harness<'_, AnyVectorApp>| {
        let mut frames = 0;
        while asked.swap(false, SeqCst) || h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay.is_zero() {
            h.step();
            frames += 1;
            assert!(frames < 30, "the window doesn't rest");
        }
    };
    let facts = |h: &Harness<'_, AnyVectorApp>| ["Area:", "Outline length:"].map(|c| fact(h, c).unwrap_or_default());
    h.step();
    assert_eq!(facts(&h), ["...", "..."]);
    let size = status_bar_texts(&h)[1].0.clone();
    assert!(size.ends_with(')'), "the size and the center only: {size}");
    rest(&mut h);
    let start = std::time::Instant::now();
    while facts(&h) == ["...", "..."] {
        assert!(start.elapsed().as_secs() < 20, "no frame for the numbers");
        std::thread::sleep(std::time::Duration::from_millis(1));
        rest(&mut h);
    }
    assert_eq!(facts(&h), ["5000.00 mm²", "100200.00 mm"]);
    assert_eq!(status_bar_texts(&h)[1].0, format!("{size}  Area: 5000.00 mm²  Outline length: 100200.00 mm"));
}

/// With Object Details on, the status bar has both after the size, where they have room; where not,
/// it shows what it always did.
#[test]
fn the_status_bar_shows_area_and_outline_length_where_they_fit() {
    for (width, lang, fits) in [(1600.0, "en-US", true), (1600.0, "de-DE", true), (900.0, "en-US", false)] {
        let mut h = Harness::builder().with_accessibility_check(false).with_size(egui::vec2(width, 700.0)).wgpu_setup(test_wgpu()).build_eframe(|cc| {
            let mut app = AnyVectorApp::new(cc);
            app.splash = None;
            app.pending.clear();
            app.settings.language = lang.into();
            app
        });
        h.state_mut().new_default_document();
        h.state_mut().dialogs.new_doc = None;
        metric(&mut h);
        h.state_mut().settings.show_tool_hints = 1;
        rect(&mut h, (20.0, 30.0), (100.0, 50.0));
        let start = std::time::Instant::now();
        while crate::measures::texts(&h.ctx, h.state().doc().unwrap()).is_none() {
            assert!(start.elapsed().as_secs() < 20, "still measuring");
        }
        h.step();
        let details = status_bar_texts(&h)[1].0.clone();
        assert_eq!(details.contains("5000.00 mm²") && details.ends_with("300.00 mm"), fits, "{width} {lang}: {details}");
        assert!(details.contains("100.0 mm") && details.contains("50.0 mm"), "{details}");
        // hints and cursor coordinates have no area
        for mode in [0, 2] {
            h.state_mut().settings.show_tool_hints = mode;
            settle(&mut h);
            assert!(status_bar_texts(&h).iter().all(|t| !t.0.contains('²')));
        }
    }
}

// ---- Everywhere commands are used ----

/// Each command can be put on a bar, given a shortcut in Options ▸ Commands, and called from a
/// script; Divide Rectangle is recorded with the numbers of its dialog.
#[test]
fn the_new_commands_work_from_bars_shortcuts_and_scripts() {
    let listed: Vec<(Cmd, String)> = crate::dialogs::options::commands_page::categories().iter().flat_map(|(_, es)| es.iter().map(|e| (e.cmd, crate::widgets::plain(&e.label)))).collect();
    for (_, path, cmd) in ITEMS {
        let caption = path.last().unwrap();
        let item = crate::customize::item_for_cmd(cmd).unwrap_or_else(|| panic!("{caption} can't be put on a bar"));
        assert_eq!(item.text.replace('&', ""), *caption);
        assert!(crate::icons::themed_body(item.icon, false).is_some(), "{caption} has no icon");
        assert_eq!(crate::commands::default_shortcut(cmd), item.keys.first().copied(), "{caption}: the shortcut in the menu is the one that works");
        assert!(listed.iter().any(|(c, l)| *c == cmd && l == caption), "{caption} isn't on the Commands page");
        assert_eq!(crate::scripting::text_to_cmd(&crate::scripting::cmd_to_text(&cmd)), Some(cmd));
    }
    let mut h = dialog_harness();
    metric(&mut h);
    let id = rect(&mut h, (20.0, 30.0), (100.0, 50.0));
    // a shortcut of one's own
    let chord = crate::commands::parse_shortcut("Ctrl+Alt+F8").unwrap();
    crate::dialogs::options::commands_page::assign(h.state_mut(), Cmd::QuickDimensions, &chord, false);
    key_tap(&mut h, Key::F8, None, Modifiers { alt: true, ctrl: true, command: true, ..Modifiers::NONE });
    settle(&mut h);
    assert_eq!(object_count(&h), 3);
    undo(&mut h);
    // recorded, then run on another rectangle
    select(&mut h, &[id]);
    run_cmd(&mut h, Cmd::RecordTemporary);
    run_cmd(&mut h, Cmd::ToggleView);
    run_cmd(&mut h, Cmd::QuickDimensions);
    select(&mut h, &[id]);
    run_cmd(&mut h, Cmd::DivideRectangle);
    settle(&mut h);
    click_label(&mut h, "OK");
    settle(&mut h);
    let lines = h.state().recording.as_ref().unwrap().lines.clone();
    assert_eq!(lines, ["run(\"ToggleView\");", "run(\"QuickDimensions\");", "run(\"{\\\"DivideRectangleInto\\\":[2,2,0.0]}\");"]);
    run_cmd(&mut h, Cmd::StopRecording);
    settle(&mut h);
    let mode = view(&h);
    let n = object_count(&h);
    rect(&mut h, (20.0, 120.0), (40.0, 40.0));
    crate::scripting::run_script(h.state_mut(), &format!("{}\n{}", lines[0], lines[2])).unwrap();
    settle(&mut h);
    assert_ne!(view(&h), mode);
    assert_eq!((object_count(&h), sel(&h).len()), (n + 4, 4));
}

/// The pictures: the menus, both states of the dialog, dimensions on the page, the docker and the
/// status bar.
#[test]
#[ignore]
fn visual_quick_commands() {
    let mut h = doc_harness();
    metric(&mut h);
    let id = rect(&mut h, (40.0, 60.0), (100.0, 50.0));
    h.state_mut().settings.show_tool_hints = 1;
    show_summary(&mut h);
    open_menu(&mut h, "View");
    save(&mut h, "issue_128_view_menu");
    close_menu(&mut h);
    open_menu(&mut h, "Object");
    save(&mut h, "issue_128_object_menu");
    close_menu(&mut h);
    let ids = [id, rect(&mut h, (60.0, 130.0), (30.0, 30.0)), rect(&mut h, (120.0, 150.0), (20.0, 50.0))];
    select(&mut h, &ids);
    open_menu(&mut h, "Object");
    settle(&mut h);
    let at = h.query_all_by_label_contains("Align and Distribute").next().unwrap().rect().center();
    click(&mut h, at);
    save(&mut h, "issue_128_distribute_menu");
    close_menu(&mut h);
    close_menu(&mut h);
    select(&mut h, &ids[..1]);
    run_cmd(&mut h, Cmd::QuickDimensions);
    save(&mut h, "issue_128_quick_dimensions");
    undo(&mut h);
    select(&mut h, &ids);
    run_cmd(&mut h, Cmd::QuickDimensions);
    select(&mut h, &ids);
    save(&mut h, "issue_128_quick_dimensions_of_three");
    undo(&mut h);
    select(&mut h, &ids[..1]);
    run_cmd(&mut h, Cmd::DivideRectangle);
    save(&mut h, "issue_128_divide_rectangle");
    let at = fields(&h);
    type_over(&mut h, at[2], "50");
    save(&mut h, "issue_128_divide_rectangle_no_room");
    type_over(&mut h, at[0], "4");
    type_over(&mut h, at[2], "4");
    click_label(&mut h, "OK");
    save(&mut h, "issue_128_divided");
    // the new buttons on a toolbar
    let app = h.state_mut();
    let bar = crate::customize::new_bar(&mut app.settings, "Quick");
    for (i, (_, _, cmd)) in ITEMS.iter().enumerate() {
        crate::customize::insert(&mut app.settings, &bar, i, crate::customize::item_for_cmd(*cmd).unwrap().id);
    }
    save(&mut h, "issue_128_toolbar");
}
