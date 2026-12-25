//! Guidelines on the canvas and Add Perspective (#176, #189, #190).

use super::*;
use crate::tools::ToolId;
use egui_kittest::kittest::{NodeT, Queryable};
use vector_core::{Guide, GuideKind};

type H<'a> = Harness<'a, AnyVectorApp>;

fn view<'a>(h: &'a H<'_>) -> &'a crate::docview::DocView {
    h.state().doc().unwrap()
}

/// A guideline of the current page through (x, y) at `deg` degrees.
fn put_guide(h: &mut H<'_>, x: f64, y: f64, deg: f64) {
    let d = h.state_mut().doc_mut().unwrap();
    let (page, p) = (d.page, Point::new(x, y));
    d.doc.pages[page].guides.push(Guide::new(GuideKind::Horizontal, p, Color::rgb(0, 0, 255)).through(p, deg));
    h.step();
}

fn guide(h: &H<'_>, i: usize) -> Guide {
    view(h).page_ref().guides[i].clone()
}

/// The places of the selected guidelines in the lists of the page and the master page.
fn picked(h: &H<'_>) -> Vec<usize> {
    crate::guides::selected(view(h)).iter().map(|(r, _)| r.index).collect()
}

fn undo_steps(h: &H<'_>) -> usize {
    view(h).history.undo.len()
}

fn last_step(h: &H<'_>) -> String {
    view(h).history.undo.last().unwrap().label.clone()
}

/// A point of the guideline on the screen, `t` points along it.
fn on_line(h: &H<'_>, g: &Guide, t: f64) -> egui::Pos2 {
    view(h).to_screen(g.pos + g.dir() * t)
}

/// The text fields of the property bar, left to right (of two in a column the upper one first).
fn bar_fields(h: &H<'_>) -> Vec<egui::Rect> {
    let canvas = view(h).canvas_rect;
    let mut v: Vec<egui::Rect> = h.query_all_by_role(egui::accesskit::Role::TextInput).map(|n| n.rect()).filter(|r| r.top() > 55.0 && r.bottom() < canvas.top()).collect();
    v.sort_by(|a, b| (a.left() / 8.0).round().total_cmp(&(b.left() / 8.0).round()).then(a.top().total_cmp(&b.top())));
    v
}

/// Type a value into a text field, over the one that is there.
fn type_into(h: &mut H<'_>, field: egui::Rect, text: &str) {
    click(h, field.center());
    h.input_mut().events.push(egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND });
    h.step();
    type_letters(h, text);
    key(h, egui::Key::Enter, true);
    h.step();
    key(h, egui::Key::Enter, false);
    h.step();
    h.step();
}

/// Where a text is drawn.
fn text_at(h: &H<'_>, text: &str) -> Option<egui::Rect> {
    let mut out = vec![];
    texts_drawn(h, &mut out);
    out.into_iter().find(|t| t.0 == text).map(|t| t.1)
}

/// Open the right-click menu there. (A menu is measured in its first frame and drawn in the next.)
fn menu_at(h: &mut H<'_>, p: egui::Pos2) {
    right_click(h, p);
    h.step();
    h.step();
}

/// The row of the open menu with this caption: where it is, and whether it can be used.
fn menu_row(h: &H<'_>, text: &str) -> Option<(egui::Rect, bool)> {
    let at = text_at(h, text)?.center();
    let row = h.query_all_by_role(egui::accesskit::Role::Button).find(|n| n.rect().contains(at))?;
    Some((row.rect(), !row.accesskit_node().is_disabled()))
}

fn pick_row(h: &mut H<'_>, text: &str) {
    let (row, on) = menu_row(h, text).unwrap_or_else(|| panic!("{text} is missing"));
    assert!(on, "{text} is gray");
    click(h, row.center());
    h.step();
}

// ------------------------------------------------------------------------------------ guidelines

/// #190: an angled guideline is picked anywhere along its line, dragged, turned by its handles
/// (Ctrl holds the steps; upright it is a vertical one again) and deleted, one undo step each.
#[test]
fn issue_190_an_angled_guideline_is_dragged_turned_and_deleted() {
    let mut h = join_harness(ToolId::Pick);
    put_guide(&mut h, 300.0, 300.0, 30.0);
    let (g, n) = (guide(&h, 0), undo_steps(&h));
    let p = on_line(&h, &g, 150.0);
    move_to(&mut h, p);
    h.step();
    assert_eq!(crate::canvas::cursor_for(h.state(), p), egui::CursorIcon::Grab);
    click(&mut h, p);
    assert_eq!(picked(&h), [0]);
    assert_eq!((guide(&h, 0), undo_steps(&h)), (g.clone(), n), "a click changes nothing");
    // the whole line follows the pointer, at the same angle
    let by = egui::vec2(60.0, 45.0);
    drag(&mut h, p, p + by);
    let (m, z) = (guide(&h, 0), view(&h).zoom);
    assert_eq!(m.kind, GuideKind::Angled(30.0));
    assert!((m.pos - g.pos - kurbo::Vec2::new(60.0, 45.0) / z).hypot() < 0.01, "{:?} {:?}", g.pos, m.pos);
    assert_eq!((undo_steps(&h), last_step(&h).as_str()), (n + 1, "Move Guideline"));
    assert!(!view(&h).guide_sel.rotate, "a drag doesn't show the rotation handles");
    // a second click shows them
    click(&mut h, p + by);
    assert!(view(&h).guide_sel.rotate);
    let c = crate::guides::center(view(&h)).unwrap();
    let a = crate::guides::handles(view(&h), &m).unwrap()[1];
    drag(&mut h, a, a + egui::vec2(-30.0, -80.0));
    let t = guide(&h, 0);
    assert!(t.angle() > 35.0 && t.angle() < 60.0 && t.distance(c) < 1e-6, "{t:?}");
    assert_eq!((undo_steps(&h), last_step(&h).as_str()), (n + 2, "Rotate Guideline"));
    let a = crate::guides::handles(view(&h), &t).unwrap()[1];
    let up = view(&h).to_screen(c) + egui::vec2(12.0, -200.0);
    drag_mods(&mut h, a, up, egui::Modifiers::CTRL);
    assert_eq!(guide(&h, 0).kind, GuideKind::Vertical);
    assert!((guide(&h, 0).pos.x - c.x).abs() < 1e-6);
    // and back to an angle from there
    let a = crate::guides::handles(view(&h), &guide(&h, 0)).unwrap()[1];
    drag_mods(&mut h, a, a + egui::vec2(140.0, 0.0), egui::Modifiers::CTRL);
    let k = guide(&h, 0);
    assert!(matches!(k.kind, GuideKind::Angled(_)) && (k.angle() / 15.0).fract().abs() < 1e-9, "{k:?}");
    h.key_press(egui::Key::Delete);
    h.step();
    assert!(view(&h).page_ref().guides.is_empty());
    assert_eq!((undo_steps(&h), last_step(&h).as_str()), (n + 5, "Delete Guideline"));
    for _ in 0..5 {
        run_cmd(&mut h, Cmd::Undo);
    }
    h.step();
    assert_eq!((guide(&h, 0), undo_steps(&h)), (g, n));
}

/// Shift adds a guideline to the selection and takes it off; Esc and a click beside them end it;
/// one of the master page moves like the others.
#[test]
fn issue_190_several_guidelines_go_together() {
    let mut h = join_harness(ToolId::Pick);
    put_guide(&mut h, 0.0, 200.0, 0.0);
    put_guide(&mut h, 300.0, 400.0, 45.0);
    let master = Guide::new(GuideKind::Vertical, Point::new(150.0, 0.0), Color::BLACK);
    h.state_mut().doc_mut().unwrap().doc.master_guides.push(master.clone());
    h.step();
    let (a, b, m) = (scr(&h, (80.0, 200.0)), scr(&h, (300.0, 400.0)), scr(&h, (150.0, 500.0)));
    click(&mut h, a);
    click_mods(&mut h, b, egui::Modifiers::SHIFT);
    click_mods(&mut h, m, egui::Modifiers::SHIFT);
    assert_eq!(crate::guides::selected(view(&h)).len(), 3);
    let n = undo_steps(&h);
    drag(&mut h, b, b + egui::vec2(50.0, 25.0));
    let by = kurbo::Vec2::new(50.0, 25.0) / view(&h).zoom;
    assert!((guide(&h, 0).pos.y - 200.0 - by.y).abs() < 0.01);
    assert!((guide(&h, 1).pos - Point::new(300.0, 400.0) - by).hypot() < 0.01);
    assert!((view(&h).doc.master_guides[0].pos.x - 150.0 - by.x).abs() < 0.01);
    assert_eq!(undo_steps(&h), n + 1);
    run_cmd(&mut h, Cmd::Undo);
    h.step();
    assert_eq!(view(&h).doc.master_guides[0], master);
    h.key_press(egui::Key::Escape);
    h.step();
    assert!(picked(&h).is_empty());
    click(&mut h, a);
    click_mods(&mut h, b, egui::Modifiers::SHIFT);
    assert_eq!(picked(&h), [0, 1]);
    click_mods(&mut h, b, egui::Modifiers::SHIFT);
    assert_eq!(picked(&h), [0]);
    click(&mut h, a);
    let beside = scr(&h, (420.0, 120.0));
    click(&mut h, beside);
    assert!(picked(&h).is_empty());
    // the arrow keys move the selected ones, Edit > Select All > Guidelines takes them all
    run_cmd(&mut h, Cmd::SelectAllGuides);
    h.step();
    assert_eq!(crate::guides::selected(view(&h)).len(), 3);
    h.key_press(egui::Key::ArrowDown);
    h.step();
    assert!((guide(&h, 0).pos.y - 200.0 - view(&h).doc.settings.nudge).abs() < 1e-6);
    assert!((view(&h).doc.master_guides[0].pos.x - 150.0).abs() < 1e-6, "a vertical one has no up and down");
}

/// #190: the right-click menu of a guideline deletes, locks and unlocks it. An object over a
/// guideline still gets its own menu.
#[test]
fn issue_190_a_guideline_has_a_right_click_menu() {
    let mut h = join_harness(ToolId::Pick);
    put_guide(&mut h, 300.0, 300.0, 60.0);
    let g = guide(&h, 0);
    let p = on_line(&h, &g, -60.0);
    menu_at(&mut h, p);
    assert_eq!(picked(&h), [0], "the right-click selects it");
    for t in ["Delete", "Lock", "Show guidelines", "Snap to guidelines", "Guidelines", "Guidelines Setup..."] {
        assert!(menu_row(&h, t).is_some_and(|r| r.1), "{t} is missing or gray");
    }
    assert!(menu_row(&h, "Unlock").is_none());
    pick_row(&mut h, "Lock");
    assert!(guide(&h, 0).locked);
    assert_eq!(last_step(&h), "Lock Guideline");
    // locked it can't be deleted, nor dragged
    drag(&mut h, p, p + egui::vec2(80.0, 0.0));
    assert_eq!(guide(&h, 0).pos, g.pos);
    menu_at(&mut h, p);
    assert!(menu_row(&h, "Lock").is_none());
    assert_eq!(menu_row(&h, "Delete").map(|r| r.1), Some(false));
    pick_row(&mut h, "Unlock");
    assert!(!guide(&h, 0).locked);
    menu_at(&mut h, p);
    pick_row(&mut h, "Delete");
    assert!(view(&h).page_ref().guides.is_empty());
    // the object on top of a guideline that isn't selected
    put_guide(&mut h, 200.0, 160.0, 60.0);
    let id = blue_rect(&mut h);
    h.state_mut().doc_mut().unwrap().selection.clear();
    let on = scr(&h, (200.0, 160.0));
    menu_at(&mut h, on);
    assert_eq!(view(&h).selection, vec![id]);
    assert!(picked(&h).is_empty() && menu_row(&h, "Guidelines Setup...").is_none());
}

/// #176: a selected guideline has its own property bar, and the docker shows and changes the same
/// selection.
#[test]
fn issue_176_property_bar_and_docker_follow_the_selected_guideline() {
    let mut h = join_harness(ToolId::Pick);
    h.state_mut().doc_mut().unwrap().doc.settings.unit = vector_core::Unit::Points;
    put_guide(&mut h, 0.0, 200.0, 0.0);
    put_guide(&mut h, 300.0, 400.0, 45.0);
    h.step();
    assert_eq!(crate::propbar::bar_id(h.state()), "232a3ed2", "No Selection");
    let b = scr(&h, (300.0, 400.0));
    click(&mut h, b);
    h.step();
    assert_eq!(crate::propbar::bar_id(h.state()), "ea0255a9");
    // X, Y, the angle, the center of rotation
    let f = bar_fields(&h);
    assert_eq!(f.len(), 5, "{f:?}");
    type_into(&mut h, f[0], "320");
    assert_eq!(guide(&h, 1), Guide::new(GuideKind::Angled(45.0), Point::new(320.0, 400.0), Color::rgb(0, 0, 255)));
    let n = undo_steps(&h);
    type_into(&mut h, f[3], "320");
    type_into(&mut h, f[4], "400");
    assert_eq!(undo_steps(&h), n, "the center is not part of the drawing");
    type_into(&mut h, f[2], "90");
    let g = guide(&h, 1);
    assert_eq!((g.kind, undo_steps(&h)), (GuideKind::Vertical, n + 1));
    assert!((g.pos.x - 320.0).abs() < 1e-6, "{g:?}");
    type_into(&mut h, f[2], "10");
    assert_eq!(guide(&h, 1).kind, GuideKind::Angled(10.0));
    // the docker's fields follow, its list selects, its buttons act
    h.state_mut().dockers.show(crate::dockers::DockerId::Guidelines);
    for _ in 0..4 {
        h.step();
    }
    let ui = &h.state().dockers.ui;
    assert_eq!((ui.guide_type, ui.guide_angle), (2, 10.0));
    let row = text_at(&h, "Horizontal: 200.0 pt").or(text_at(&h, "Horizontal: 200 pt")).expect("the list has no horizontal guideline");
    click(&mut h, row.center());
    h.step();
    assert_eq!(picked(&h), [0]);
    assert_eq!(h.state().dockers.ui.guide_type, 0);
    assert!((h.state().dockers.ui.guide_xy[1] - 200.0).abs() < 1e-6);
    h.state_mut().dockers.ui.guide_type = 2;
    h.state_mut().dockers.ui.guide_angle = 25.0;
    h.step();
    click_label(&mut h, "Modify");
    assert_eq!(guide(&h, 0), Guide::new(GuideKind::Angled(25.0), Point::new(0.0, 200.0), Color::rgb(0, 0, 255)));
    assert_eq!(picked(&h), [0]);
    // Escape in a field of the docker leaves only the field
    let (canvas, caption) = (view(&h).canvas_rect, text_at(&h, "y:").unwrap());
    let field = h.query_all_by_role(egui::accesskit::Role::TextInput).map(|n| n.rect()).find(|r| r.left() > canvas.right() && r.y_range().contains(caption.center().y)).unwrap();
    click(&mut h, field.center());
    type_letters(&mut h, "7");
    h.key_press(egui::Key::Escape);
    h.step();
    h.step();
    assert_eq!((picked(&h), h.state().dockers.ui.guide_xy[1]), (vec![0], 200.0));
    // hiding the guidelines ends the selection
    run_cmd(&mut h, Cmd::ToggleGuidelines);
    h.step();
    assert_eq!(crate::propbar::bar_id(h.state()), "232a3ed2");
}

/// #190: with Snap To Guidelines on, what is drawn snaps to an angled guideline and to the
/// crossing of two.
#[test]
fn issue_190_drawing_snaps_to_angled_guidelines() {
    let mut h = join_harness(ToolId::Rectangle);
    let s = &mut h.state_mut().doc_mut().unwrap().doc.settings;
    (s.snap_off, s.snap_to_guides, s.snap_to_grid, s.snap_to_page, s.snap_to_objects) = (false, true, false, false, false);
    put_guide(&mut h, 200.0, 200.0, 45.0);
    put_guide(&mut h, 400.0, 0.0, 90.0);
    // two pixels off the angled one, then near where the two cross, at (400, 0)
    let g = guide(&h, 0);
    let off = |q: egui::Pos2| q + egui::vec2(1.5, 1.5);
    let (a, b) = (off(on_line(&h, &g, 60.0)), off(scr(&h, (400.0, 0.0))));
    tool_input(&mut h, a, true, true, false);
    tool_input(&mut h, a + (b - a) * 0.5, false, true, false);
    tool_input(&mut h, b, false, true, false);
    tool_input(&mut h, b, false, false, true);
    let o = view(&h).page_ref().all_objects().next().expect("no rectangle").bounds();
    assert!(g.distance(Point::new(o.x0, o.y1)) < 1e-6, "{o:?}");
    assert!((Point::new(o.x1, o.y0) - Point::new(400.0, 0.0)).hypot() < 1e-6, "{o:?}");
}

/// Options > Document > Guidelines: presets, and lines added with the angle typed, are one undo
/// step; Preset Guidelines on the property bar opens the page on that tab.
#[test]
fn issue_176_guidelines_options_page() {
    let mut h = join_harness(ToolId::Pick);
    put_guide(&mut h, 0.0, 200.0, 0.0);
    let p = scr(&h, (80.0, 200.0));
    click(&mut h, p);
    h.step();
    let n = undo_steps(&h);
    crate::propbar::press(h.state_mut(), "173c8845");
    for _ in 0..4 {
        h.step();
    }
    assert_eq!(h.state().dialogs.options.tab, 4);
    click_label(&mut h, "One inch margins");
    click_label(&mut h, "Three column newsletter");
    click_label(&mut h, "Three column newsletter");
    // the selected guideline is selected in its tab
    click_label(&mut h, "Horizontal");
    assert!(h.state().dialogs.options.doc_edit.as_ref().unwrap().guides[0].selected);
    assert!((h.state().dialogs.options.guides.at[0][1] - 200.0).abs() < 1e-9);
    click_label(&mut h, "Guides");
    let st = &mut h.state_mut().dialogs.options.guides;
    (st.at[0], st.angle) = ([100.0, 120.0], 30.0);
    click_label(&mut h, "Add");
    click_label(&mut h, "OK");
    let d = view(&h);
    let g = &d.page_ref().guides;
    assert_eq!(g.len(), 6);
    assert!(g[1..5].iter().all(|g| g.preset == 1), "{g:?}");
    assert_eq!((g[5].kind, g[5].pos), (GuideKind::Angled(30.0), Point::new(100.0, 120.0)));
    assert_eq!((undo_steps(&h), last_step(&h).as_str(), picked(&h)), (n + 1, "Document Options", vec![5]));
    // taken off again
    crate::propbar::press(h.state_mut(), "173c8845");
    for _ in 0..4 {
        h.step();
    }
    click_label(&mut h, "One inch margins");
    click_label(&mut h, "OK");
    assert_eq!(view(&h).page_ref().guides.len(), 2);
}

/// Enter in a field of that page takes the value; the page stays open for its Add button.
#[test]
fn issue_176_enter_does_not_close_the_guidelines_page() {
    let mut h = join_harness(ToolId::Pick);
    let n = undo_steps(&h);
    h.state_mut().open_options(crate::commands::OptionsPage::Document, Some("Guidelines"));
    for _ in 0..4 {
        h.step();
    }
    click_label(&mut h, "Horizontal");
    let area = h.ctx.content_rect();
    let mut texts = vec![];
    texts_drawn(&h, &mut texts);
    let label = texts.iter().find(|t| t.0 == "Y:" && area.contains(t.1.center())).expect("the Y field").1;
    let field = label.right_center() + egui::vec2(40.0, 0.0);
    click(&mut h, field);
    h.input_mut().events.push(egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND });
    h.step();
    h.input_mut().events.push(egui::Event::Text("50".into()));
    h.step();
    h.key_press(egui::Key::Enter);
    for _ in 0..3 {
        h.step();
    }
    assert!(h.state().dialogs.options.open, "Enter closed the dialog");
    assert!(h.state().dialogs.options.guides.at[0][1] != 0.0, "the value typed is gone");
    let y = h.state().dialogs.options.guides.at[0][1];
    click_label(&mut h, "Add");
    click_label(&mut h, "OK");
    let d = view(&h);
    let g = &d.page_ref().guides;
    assert_eq!((g.len(), undo_steps(&h)), (1, n + 1));
    assert!((g[0].pos.y - d.doc.settings.ruler_origin.y - y).abs() < 1e-6, "{g:?} {y}");
}

/// Pictures of a selected guideline, its rotation handles, its menu, the docker and the options.
#[test]
#[ignore]
fn visual_guidelines() {
    let mut h = doc_harness();
    h.state_mut().dockers.show(crate::dockers::DockerId::Guidelines);
    put_guide(&mut h, 0.0, 200.0, 0.0);
    put_guide(&mut h, 150.0, 0.0, 90.0);
    put_guide(&mut h, 300.0, 400.0, 35.0);
    h.state_mut().doc_mut().unwrap().doc.master_guides.push(Guide { locked: true, ..Guide::new(GuideKind::Angled(-60.0), Point::new(450.0, 300.0), Color::rgb(0, 140, 60)) });
    blue_rect(&mut h);
    h.state_mut().doc_mut().unwrap().selection.clear();
    let g = guide(&h, 2);
    let p = on_line(&h, &g, 80.0);
    click(&mut h, p);
    save(&mut h, "issue_190_01_selected");
    for _ in 0..40 {
        h.step();
    }
    click(&mut h, p);
    save(&mut h, "issue_190_02_rotation_handles");
    // in the middle of turning it
    let a = crate::guides::handles(view(&h), &guide(&h, 2)).unwrap()[1];
    move_to(&mut h, a);
    h.step();
    press(&mut h, a, true);
    h.step();
    for k in 1..=5 {
        move_to(&mut h, a + egui::vec2(-12.0, -30.0) * k as f32);
        h.step();
    }
    save(&mut h, "issue_190_03_turning");
    press(&mut h, a + egui::vec2(-60.0, -150.0), false);
    h.step();
    let g = guide(&h, 2);
    let p = on_line(&h, &g, -60.0);
    right_click(&mut h, p);
    save(&mut h, "issue_190_04_menu");
    close_menu(&mut h);
    run_cmd(&mut h, Cmd::SelectAllGuides);
    save(&mut h, "issue_176_01_all_selected");
    run_cmd(&mut h, Cmd::GuidelinesSetup);
    for (i, name) in ["display", "horizontal", "vertical", "guides", "presets"].iter().enumerate() {
        h.step();
        h.state_mut().dialogs.options.tab = i;
        save(&mut h, &format!("issue_176_02_options_{name}"));
    }
}

// ------------------------------------------------------------------------------------ perspective

fn obj<'a>(h: &'a H<'_>, id: u64) -> &'a Object {
    view(h).doc.find(id).unwrap()
}

/// The corners of an object's perspective, as drawn.
fn corners(h: &H<'_>, id: u64) -> [Point; 4] {
    obj(h, id).perspective_corners().expect("no perspective").1
}

fn near(a: Point, b: Point) -> bool {
    (a - b).hypot() < 0.05
}

fn all_near(a: [Point; 4], b: [Point; 4]) -> bool {
    (0..4).all(|i| near(a[i], b[i]))
}

fn put(h: &mut H<'_>, kind: ObjKind, at: (f64, f64)) -> u64 {
    let d = h.state_mut().doc_mut().unwrap();
    let id = d.doc.new_id();
    let st = Style { fill: Fill::Solid(Color::rgb(0x46, 0x82, 0xc8)), ..Style::default() };
    d.add_objects("test", vec![Object::new(id, kind, Affine::translate(at), st)]);
    d.selection = vec![id];
    id
}

fn text(s: &str) -> ObjKind {
    ObjKind::Text(vector_core::text::TextObj::artistic(s, vector_core::text::CharFormat { size: 48.0, ..Default::default() }))
}

/// Add Perspective to the selection and take the upper corners in, the left one more.
fn lean(h: &mut H<'_>, id: u64) {
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    run_cmd(h, Cmd::AddPerspective);
    let q = corners(h, id);
    let (a, b) = (scr(h, (q[0].x, q[0].y)), scr(h, (q[1].x, q[1].y)));
    drag(h, a, a + (b - a) * 0.3 + egui::vec2(0.0, 12.0));
    drag(h, b, b - (b - a) * 0.1);
}

/// #189: the command puts the object on a plane with a node at each corner and leaves the Shape
/// tool ready to drag them. Ctrl keeps a corner to one axis, with Shift the opposite one goes the
/// other way, and the vanishing point can be dragged. Each drag is one undo step.
#[test]
fn issue_189_add_perspective_gives_corners_to_drag() {
    const ADD: &str = "00f16820-b826-45a2-ad9a-4287b280a7b2";
    let mut h = join_harness(ToolId::Pick);
    let id = blue_rect(&mut h);
    // for one object, also in a drawing of several pages
    run_cmd(&mut h, Cmd::InsertPageAfter);
    assert_eq!(view(&h).doc.pages.len(), 2);
    assert!(view(&h).selection.is_empty() && crate::ui::bind::enabled(h.state(), ADD) == Some(false));
    h.state_mut().doc_mut().unwrap().undo();
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    assert_ne!(crate::ui::bind::enabled(h.state(), ADD), Some(false));
    let (plain, n) = (obj(&h, id).clone(), undo_steps(&h));
    run_cmd(&mut h, Cmd::AddPerspective);
    h.step();
    assert_eq!(h.state().tool, ToolId::Shape);
    assert_eq!((undo_steps(&h), last_step(&h).as_str()), (n + 1, "Add Perspective"));
    let q = vector_core::perspective::corners(kurbo::Rect::new(100.0, 100.0, 300.0, 220.0));
    assert!(all_near(corners(&h, id), q), "{:?}", corners(&h, id));
    assert_eq!(obj(&h, id).bounds(), plain.bounds(), "nothing moves yet");
    assert_eq!(crate::statusbar::object_info(h.state()), "Rectangle on Layer 1  (Perspective)");
    // again: it has one, so only its corners show
    h.state_mut().set_tool(ToolId::Pick);
    run_cmd(&mut h, Cmd::AddPerspective);
    assert_eq!((h.state().tool, undo_steps(&h)), (ToolId::Shape, n + 1));
    let z = view(&h).zoom;
    let at = |h: &H<'_>, p: Point| view(h).to_screen(p);
    let a = at(&h, q[0]);
    move_to(&mut h, a);
    h.step();
    assert_eq!(crate::canvas::cursor_for(h.state(), a), egui::CursorIcon::PointingHand);
    // a click changes nothing, a drag takes the corner along and leaves the others
    click(&mut h, a);
    assert_eq!(undo_steps(&h), n + 1);
    drag(&mut h, a, a + egui::vec2(60.0, 40.0));
    let c = corners(&h, id);
    assert!(all_near(c, [q[0] + kurbo::Vec2::new(60.0, 40.0) / z, q[1], q[2], q[3]]), "{c:?}");
    assert_eq!((undo_steps(&h), last_step(&h).as_str()), (n + 2, "Edit Perspective"));
    // a plane seen from the side: the middle of the box is where the diagonals cross, not half way
    let m = obj(&h, id).drawn_point(Point::new(100.0, 60.0));
    let cross = |a: Point, b: Point| (a - m).cross(b - m) / (a - b).hypot();
    assert!(cross(c[0], c[2]).abs() < 1e-6 && cross(c[1], c[3]).abs() < 1e-6, "{m:?}");
    // it is there where it is drawn, and no more where it was
    let hit = |h: &H<'_>, p: Point| view(h).doc.hit_body(obj(h, id), p, 0.5, true);
    assert!(hit(&h, m) && !hit(&h, Point::new(103.0, 103.0)));
    // Ctrl: across or up and down only
    let a = at(&h, c[0]);
    drag_mods(&mut h, a, a + egui::vec2(9.0, -30.0), egui::Modifiers::CTRL);
    let k = corners(&h, id);
    assert!(near(k[0], c[0] - kurbo::Vec2::new(0.0, 30.0 / z)), "{k:?}");
    h.state_mut().doc_mut().unwrap().undo();
    h.state_mut().doc_mut().unwrap().undo();
    h.step();
    assert!(all_near(corners(&h, id), q));
    // Ctrl+Shift: both ends of the right side, for one vanishing point
    let b = at(&h, q[1]);
    drag_mods(&mut h, b, b + egui::vec2(4.0, 30.0 * z as f32), egui::Modifiers::CTRL | egui::Modifiers::SHIFT);
    let c = corners(&h, id);
    assert!(all_near(c, [q[0], Point::new(300.0, 130.0), Point::new(300.0, 190.0), q[3]]), "{c:?}");
    let v = Point::new(500.0, 160.0);
    assert_eq!(vector_core::perspective::vanishing_points(c).map(|v| v.is_some()), [true, false]);
    // that point is on the screen: farther away, the right side grows
    let p = at(&h, v);
    move_to(&mut h, p);
    h.step();
    assert_eq!(crate::canvas::cursor_for(h.state(), p), egui::CursorIcon::PointingHand);
    drag(&mut h, p, p + egui::vec2(100.0 * z as f32, 0.0));
    let c = corners(&h, id);
    assert!(all_near(c, [q[0], Point::new(300.0, 124.0), Point::new(300.0, 196.0), q[3]]), "{c:?}");
    assert_eq!((undo_steps(&h), last_step(&h).as_str()), (n + 3, "Edit Perspective"));
    // turned inside out it would be no plane: the corner stops before
    let (a, b) = (at(&h, c[0]), at(&h, Point::new(400.0, 260.0)));
    drag(&mut h, a, b);
    assert!(corners(&h, id)[0].x < 300.0);
    for _ in 0..4 {
        h.state_mut().doc_mut().unwrap().undo();
    }
    assert_eq!(obj(&h, id), &plain);
}

/// #189: every kind of object the command works for, and what it says about the others.
#[test]
fn issue_189_perspective_of_every_kind_of_object() {
    use vector_core::text::{CharFormat, TextObj};
    let mut h = join_harness(ToolId::Pick);
    let ellipse = ObjKind::Ellipse(EllipseShape { w: 120.0, h: 80.0, kind: EllipseKind::Ellipse, start: 0.0, end: 0.0, clockwise: false });
    let mut curve = kurbo::BezPath::new();
    curve.move_to((0.0, 0.0));
    curve.curve_to((60.0, -40.0), (120.0, 90.0), (0.0, 100.0));
    curve.close_path();
    let square = |x: f64| Object::new(900 + x as u64, ObjKind::Rect(RectShape { w: 50.0, h: 70.0, radii: [0.0; 4], corner: CornerType::default() }), Affine::translate((x, 300.0)), Style::default());
    let frame = Box::new(square(150.0));
    let kinds = [ellipse, ObjKind::Path(vector_core::path::NodePath::from_bez(&curve)), text("Perspective"), ObjKind::Group(vec![square(100.0), square(180.0)]), ObjKind::PowerClip { frame, contents: vec![square(170.0)] }];
    for kind in kinds {
        let at = if matches!(kind, ObjKind::Group(_) | ObjKind::PowerClip { .. }) { (0.0, 0.0) } else { (150.0, 300.0) };
        let id = put(&mut h, kind, at);
        let (name, b) = (obj(&h, id).kind.type_name(), obj(&h, id).bounds());
        lean(&mut h, id);
        let o = obj(&h, id);
        let q = corners(&h, id);
        assert_eq!(o.kind.type_name(), name, "it stays what it is");
        assert!(q[0].x > b.x0 + b.width() * 0.25 && (o.bounds().y0 - b.y0).abs() < b.height() && o.bounds() != b, "{name}: {q:?} {b:?}");
        // its nodes and handles aren't on offer meanwhile: only the corners
        assert!(crate::tools::shape_hit(view(&h), o.drawn_point(Point::ZERO), 3.0).is_none());
        assert_eq!(last_step(&h), "Edit Perspective");
        h.key_press(egui::Key::Delete);
        h.step();
    }
    let frame = put(&mut h, ObjKind::Text(TextObj::paragraph("A frame", 200.0, 80.0, CharFormat::default())), (100.0, 100.0));
    let n = undo_steps(&h);
    h.state_mut().set_tool(ToolId::Pick);
    run_cmd(&mut h, Cmd::AddPerspective);
    assert_eq!((undo_steps(&h), h.state().tool), (n, ToolId::Pick));
    assert!(obj(&h, frame).effects.is_empty());
    assert!(h.state().message.as_ref().is_some_and(|m| m.text.contains("Paragraph text") && m.text.contains("can't be put in perspective")));
}

/// #189: Object ▸ Clear Effect was always gray. It clears the effects of the selection; with a
/// perspective it is Clear Perspective, and clears that one first.
#[test]
fn issue_189_clear_effect_and_clear_perspective() {
    let mut h = join_harness(ToolId::Pick);
    let id = blue_rect(&mut h);
    let row = |h: &mut H<'_>, text: &str| {
        open_menu(h, "Object");
        h.step();
        h.step();
        let r = menu_row(h, text);
        close_menu(h);
        r.map(|r| r.1)
    };
    let choose = |h: &mut H<'_>, text: &str| {
        open_menu(h, "Object");
        h.step();
        h.step();
        pick_row(h, text);
        h.step();
    };
    assert_eq!(row(&mut h, "Clear Effect"), Some(false), "nothing to clear");
    let plain = obj(&h, id).clone();
    {
        let d = h.state_mut().doc_mut().unwrap();
        let e = &mut d.doc.find_mut(id).unwrap().effects;
        e.drop_shadow = Some(vector_core::object::DropShadow { offset: kurbo::Vec2::new(8.0, 8.0), ..Default::default() });
    }
    h.step();
    let n = undo_steps(&h);
    choose(&mut h, "Clear Effect");
    assert_eq!(obj(&h, id), &plain);
    assert_eq!((undo_steps(&h), last_step(&h).as_str()), (n + 1, "Clear Effect"));
    h.state_mut().doc_mut().unwrap().undo();
    lean(&mut h, id);
    assert_eq!(row(&mut h, "Clear Effect"), None);
    let n = undo_steps(&h);
    choose(&mut h, "Clear Perspective");
    assert!(obj(&h, id).effects.perspective.is_none() && obj(&h, id).effects.drop_shadow.is_some(), "the shadow stays");
    assert_eq!((undo_steps(&h), last_step(&h).as_str()), (n + 1, "Clear Perspective"));
    assert_eq!(row(&mut h, "Clear Effect"), Some(true));
    assert_eq!(obj(&h, id).bounds(), plain.bounds());
}

/// #189: Copy Effect ▸ Perspective From and the Attributes Eyedropper's Perspective make the
/// perspective of one object fit another.
#[test]
fn issue_189_copy_perspective_from_and_the_eyedropper() {
    const FROM: &str = "fc31d658-6417-43cd-a621-eca747039d63";
    let mut h = join_harness(ToolId::Pick);
    let from = blue_rect(&mut h);
    let to = square_at(&mut h, (350.0, 100.0), 100.0, (200, 0, 0));
    let other = square_at(&mut h, (350.0, 300.0), 100.0, (0, 200, 0));
    h.state_mut().doc_mut().unwrap().selection = vec![to];
    let on = |h: &H<'_>| crate::ui::bind::enabled(h.state(), FROM);
    assert_eq!(on(&h), Some(false), "no object has one");
    lean(&mut h, from);
    assert_eq!(on(&h), Some(false), "only the selected object has one");
    h.state_mut().set_tool(ToolId::Pick);
    h.state_mut().doc_mut().unwrap().selection = vec![to];
    assert_eq!(on(&h), Some(true));
    // the corners in proportion to the box
    let share = |h: &H<'_>, id: u64, x: f64, y: f64, w: f64, k: f64| corners(h, id).map(|p| Point::new((p.x - x) / w, (p.y - y) / k));
    let want = share(&h, from, 100.0, 100.0, 200.0, 120.0);
    let n = undo_steps(&h);
    run_cmd(&mut h, Cmd::CopyEffectFrom(0));
    let on_it = obj(&h, from).drawn_point(Point::new(100.0, 60.0));
    let p = view(&h).to_screen(on_it);
    click(&mut h, p);
    assert_eq!((undo_steps(&h), last_step(&h).as_str()), (n + 1, "Copy Effect"));
    assert!(all_near(share(&h, to, 350.0, 100.0, 100.0, 100.0), want));
    assert!(obj(&h, to).effects.envelope.is_none());
    // the eyedropper: sample, then apply
    h.state_mut().set_tool(ToolId::AttributesEyedropper);
    click(&mut h, p);
    let q = scr(&h, (400.0, 350.0));
    click(&mut h, q);
    assert!(all_near(share(&h, other, 350.0, 300.0, 100.0, 100.0), want));
    assert_eq!(last_step(&h), "Apply Attributes");
    // from an object without one: it goes, as the other effects do
    let plain = square_at(&mut h, (100.0, 400.0), 60.0, (0, 0, 200));
    let s = scr(&h, (130.0, 430.0));
    click_mods(&mut h, s, egui::Modifiers::SHIFT);
    click(&mut h, q);
    assert!(obj(&h, other).effects.is_empty() && obj(&h, plain).effects.is_empty());
    // nothing to copy where there is no perspective
    h.state_mut().set_tool(ToolId::Pick);
    h.state_mut().doc_mut().unwrap().selection = vec![other];
    let n = undo_steps(&h);
    run_cmd(&mut h, Cmd::CopyEffectFrom(0));
    click(&mut h, s);
    assert_eq!(undo_steps(&h), n);
    assert_eq!(h.state().message.as_ref().unwrap().text, "The object clicked does not have that effect");
}

/// #189: text in perspective is still text: a click with the Text tool puts the caret at the letter
/// drawn there, and the corners are around the new text.
#[test]
fn issue_189_text_in_perspective_is_edited_in_place() {
    let mut h = join_harness(ToolId::Pick);
    let id = put(&mut h, text("Perspective"), (100.0, 300.0));
    lean(&mut h, id);
    let map = obj(&h, id).perspective_map().unwrap();
    h.state_mut().set_tool(ToolId::Text);
    for i in [2, 7, 11] {
        let p = ime_caret_point(&h, &view(&h).doc, id, i);
        // (the letters stand above the base line of the flat text by the same share)
        click(&mut h, p + egui::vec2(if i == 11 { 4.0 } else { 0.5 }, 0.0));
        assert_eq!(view(&h).text_edit.as_ref().map(|t| (t.obj, t.caret)), Some((id, i)));
        for _ in 0..40 {
            h.step();
        }
    }
    let was = obj(&h, id).perspective_corners().unwrap();
    h.input_mut().events.push(egui::Event::Text(" view".into()));
    h.step();
    h.step();
    let ObjKind::Text(t) = &obj(&h, id).kind else { panic!("it is text") };
    assert_eq!(t.content, "Perspective view");
    let now = obj(&h, id).perspective_corners().unwrap();
    assert!(near(now.0[0], was.0[0]) && now.0[1].x > was.0[1].x + 20.0 && near(now.1[3], was.1[3]), "{was:?} {now:?}");
    assert_eq!(obj(&h, id).perspective_map().unwrap(), map);
}

/// #189: moved and turned with the Pick tool the perspective goes along, in one undo step, and Clear
/// Transformations takes it along too.
#[test]
fn issue_189_perspective_goes_along_with_the_object() {
    let mut h = join_harness(ToolId::Pick);
    let id = blue_rect(&mut h);
    lean(&mut h, id);
    let (q, n) = (corners(&h, id), undo_steps(&h));
    h.state_mut().set_tool(ToolId::Pick);
    let m = obj(&h, id).drawn_point(Point::new(100.0, 60.0));
    let (p, z) = (view(&h).to_screen(m), view(&h).zoom);
    drag(&mut h, p, p + egui::vec2(80.0, 50.0));
    let by = kurbo::Vec2::new(80.0, 50.0) / z;
    assert!(all_near(corners(&h, id), q.map(|p| p + by)), "{:?}", corners(&h, id));
    assert_eq!(undo_steps(&h), n + 1);
    let b = view(&h).selection_bounds().unwrap();
    run_cmd(&mut h, Cmd::Rotate(90.0));
    let t = Affine::translate(b.center().to_vec2()) * Affine::rotate(-std::f64::consts::FRAC_PI_2) * Affine::translate(-b.center().to_vec2());
    assert!(all_near(corners(&h, id), q.map(|p| t * (p + by))), "{:?}", corners(&h, id));
    run_cmd(&mut h, Cmd::ClearTransformations);
    let c = corners(&h, id);
    let off = c[0] - q[0];
    assert!(all_near(c, q.map(|p| p + off)), "{c:?} {q:?}");
}

/// #189: what a command makes from an object in perspective is on the same plane: the trace of a
/// bitmap, and the lines of an impact effect made again after a change on the property bar.
#[test]
fn issue_189_new_objects_are_on_the_same_plane() {
    let mut h = join_harness(ToolId::Pick);
    let two = vector_core::document::ImageData { width: 2, height: 1, rgba: std::sync::Arc::new(vec![255, 0, 0, 255, 0, 0, 255, 255]), encoded: Default::default(), format: "png".into(), name: "two".into() };
    let image = h.state_mut().doc_mut().unwrap().doc.add_image(two);
    let pic = put(&mut h, ObjKind::Image(vector_core::object::ImageObj { image, w: 160.0, h: 120.0, crop: [0.0, 0.0, 1.0, 1.0], adjust: Default::default() }), (100.0, 100.0));
    lean(&mut h, pic);
    let b = obj(&h, pic).bounds();
    let half = |x: f64| Object::new(0, ObjKind::Rect(RectShape { w: 80.0, h: 120.0, radii: [0.0; 4], corner: CornerType::default() }), Affine::translate((x, 100.0)), Style::default());
    for group in [true, false] {
        h.state_mut().apply_trace(pic, vec![half(100.0), half(180.0)], false, group);
        let made = &view(&h).selection;
        assert_eq!(made.len(), if group { 1 } else { 2 });
        let t = view(&h).doc.selection_bounds(made).unwrap();
        assert!(near(t.origin(), b.origin()) && near(Point::new(t.x1, t.y1), Point::new(b.x1, b.y1)), "{t:?} {b:?}");
    }
    h.state_mut().set_tool(ToolId::Impact);
    let (from, to) = (scr(&h, (350.0, 100.0)), scr(&h, (500.0, 250.0)));
    drag(&mut h, from, to);
    let g = view(&h).selection[0];
    lean(&mut h, g);
    let (q, b) = (corners(&h, g), obj(&h, g).bounds());
    crate::tools::regen_impacts(h.state_mut());
    let o = obj(&h, g);
    assert!(all_near(corners(&h, g), q) && near(o.bounds().origin(), b.origin()), "{:?} {b:?}", o.bounds());
    assert!(!o.children().is_empty() && o.children().iter().all(|k| k.effects.perspective.is_none() && k.effects.plane.as_deref() == o.perspective_map().as_ref()));
}

/// Pictures of the corners, the vanishing points and each kind of object in perspective.
#[test]
#[ignore]
fn visual_perspective() {
    use std::sync::Arc;
    let mut h = doc_harness();
    let id = blue_rect(&mut h);
    run_cmd(&mut h, Cmd::AddPerspective);
    save(&mut h, "issue_189_01_added");
    let q = corners(&h, id);
    let (a, b) = (scr(&h, (q[0].x, q[0].y)), scr(&h, (q[1].x, q[1].y)));
    drag(&mut h, a, a + egui::vec2(70.0, 40.0));
    drag(&mut h, b, b + egui::vec2(-50.0, 10.0));
    save(&mut h, "issue_189_02_vanishing_points");
    open_menu(&mut h, "Object");
    save(&mut h, "issue_189_03_clear_perspective");
    close_menu(&mut h);
    let t = put(&mut h, text("Perspective"), (90.0, 330.0));
    lean(&mut h, t);
    save(&mut h, "issue_189_04_text");
    // a bitmap of checks, a group and a PowerClip
    let n = 160usize;
    let rgba: Vec<u8> = (0..n * n).flat_map(|i| if (i % n / 20 + i / n / 20) % 2 == 0 { [240, 200, 40, 255] } else { [90, 30, 130, 255] }).collect();
    let image = h.state_mut().doc_mut().unwrap().doc.add_image(vector_core::document::ImageData { width: n as u32, height: n as u32, rgba: Arc::new(rgba), encoded: Default::default(), format: "png".into(), name: "checks".into() });
    let pic = put(&mut h, ObjKind::Image(vector_core::object::ImageObj { image, w: 180.0, h: 180.0, crop: [0.0, 0.0, 1.0, 1.0], adjust: Default::default() }), (90.0, 420.0));
    lean(&mut h, pic);
    let [clip, ..] = add_powerclip(&mut h);
    h.state_mut().doc_mut().unwrap().doc.find_mut(clip).unwrap().apply_transform(Affine::translate((230.0, 330.0)));
    lean(&mut h, clip);
    save(&mut h, "issue_189_05_bitmap_and_powerclip");
    // four letters of the text selected, and the caret in the visible half of its blinking
    h.state_mut().set_tool(ToolId::Text);
    let p = ime_caret_point(&h, &view(&h).doc, t, 4);
    click(&mut h, p);
    let now = h.state().time();
    let te = h.state_mut().doc_mut().unwrap().text_edit.as_mut().expect("the text is edited");
    (te.anchor, te.blink) = (te.caret + 4, now);
    save(&mut h, "issue_189_06_text_caret");
    // (with the Shape tool Select All is for the nodes)
    h.state_mut().set_tool(ToolId::Pick);
    run_cmd(&mut h, Cmd::SelectAll);
    run_cmd(&mut h, Cmd::Group);
    let g = view(&h).selection[0];
    assert_eq!(obj(&h, g).children().len(), 4, "not all four are in the group");
    save(&mut h, "issue_189_07_group");
    lean(&mut h, g);
    save(&mut h, "issue_189_08_group_in_perspective");
    h.state_mut().set_tool(ToolId::Pick);
    run_cmd(&mut h, Cmd::ViewMode(crate::docview::ViewMode::Wireframe));
    save(&mut h, "issue_189_09_wireframe");
}
