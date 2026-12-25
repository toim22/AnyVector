//! The drawing scale (#180) and dimensions that follow the objects they measure (#179).

use super::*;
use crate::commands::OptionsPage;
use crate::tools::ToolId;
use egui::Key;
use vector_core::object::{dimension_label, DimensionKind};
use vector_core::Unit;

const MM: f64 = 72.0 / 25.4;

/// A drawing in millimetres at 1:1 with a blue rectangle of 100 x 50 mm, 20 mm from the left of the
/// page and 30 mm from its top, selected.
fn plan(h: &mut Harness<'_, AnyVectorApp>) -> u64 {
    h.state_mut().settings.outline_unit = Unit::Millimeters;
    let d = h.state_mut().doc_mut().unwrap();
    d.doc.settings.unit = Unit::Millimeters;
    d.doc.settings.ruler_origin = Point::ZERO;
    let id = rect(h, (20.0 * MM, 30.0 * MM), (100.0 * MM, 50.0 * MM));
    for _ in 0..3 {
        h.step();
    }
    id
}

fn rect(h: &mut Harness<'_, AnyVectorApp>, at: (f64, f64), size: (f64, f64)) -> u64 {
    let d = h.state_mut().doc_mut().unwrap();
    let id = d.doc.new_id();
    let mut st = Style::default();
    st.fill = Fill::Solid(Color::rgb(0x1e, 0x90, 0xff));
    d.add_objects("test", vec![Object::new(id, ObjKind::Rect(RectShape { w: size.0, h: size.1, radii: [0.0; 4], corner: CornerType::Round }), Affine::translate(at), st)]);
    id
}

fn set_scale(h: &mut Harness<'_, AnyVectorApp>, scale: &str) {
    let ok = h.state_mut().doc_mut().unwrap().modify("Drawing Scale", |doc, _| doc.settings.set_scale(scale));
    assert!(ok, "{scale}");
    for _ in 0..3 {
        h.step();
    }
}

fn settings(h: &Harness<'_, AnyVectorApp>) -> vector_core::document::DocSettings {
    h.state().doc().unwrap().doc.settings.clone()
}

fn bounds(h: &Harness<'_, AnyVectorApp>, id: u64) -> kurbo::Rect {
    h.state().doc().unwrap().doc.find(id).unwrap().bounds()
}

fn select(h: &mut Harness<'_, AnyVectorApp>, ids: &[u64]) {
    h.state_mut().doc_mut().unwrap().selection = ids.to_vec();
    for _ in 0..3 {
        h.step();
    }
}

/// The texts drawn in `area`, left to right.
fn texts_in(h: &Harness<'_, AnyVectorApp>, area: egui::Rect) -> Vec<(String, egui::Rect)> {
    let mut out = vec![];
    texts_drawn(h, &mut out);
    out.retain(|(_, r)| area.contains(r.center()));
    out.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()).then(a.1.top().total_cmp(&b.1.top())));
    out
}

/// The property bar.
fn bar(h: &Harness<'_, AnyVectorApp>) -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(0.0, 62.0), egui::pos2(h.ctx.content_rect().right(), 112.0))
}

/// Where `text` is written in `area`.
fn written(h: &Harness<'_, AnyVectorApp>, area: egui::Rect, text: &str) -> egui::Rect {
    let all = texts_in(h, area);
    all.iter().find(|t| t.0 == text).unwrap_or_else(|| panic!("no {text:?} in {all:?}")).1
}

/// Click a field, type over what it holds and press `end`.
fn type_over(h: &mut Harness<'_, AnyVectorApp>, at: egui::Pos2, text: &str, end: Key) {
    click(h, at);
    h.input_mut().events.push(egui::Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND });
    h.step();
    type_letters(h, text);
    key(h, end, true);
    h.step();
    key(h, end, false);
    for _ in 0..3 {
        h.step();
    }
}

// ---- #180: the drawing scale ----

fn open_rulers(h: &mut Harness<'_, AnyVectorApp>) -> egui::Rect {
    h.state_mut().open_options(OptionsPage::Document, Some("Rulers"));
    settle(h);
    h.ctx.read_response(egui::Id::unique("options_drawing_scale")).expect("the scale is on the Rulers page").rect
}

/// The report: "1:2" typed in Options ▸ Rulers and the dialog closed from the keyboard left 1:1.
/// Now it is taken, with Enter and with OK, in one undo step, and is there when the page is opened
/// again. Esc leaves the drawing as it was.
#[test]
fn a_scale_typed_in_options_is_kept() {
    for (typed, shown, n) in [("1:2", "1:2", 2.0), ("1:4", "1:4", 4.0), ("75", "1:75", 75.0), ("2:1", "2:1", 0.5), ("1/4\" = 1'", "1/4\" = 1'", 48.0), ("5 cm = 1 m", "5 cm = 1 m", 20.0)] {
        for enter in [true, false] {
            let mut h = dialog_harness();
            let id = plan(&mut h);
            let (steps, size) = (undo_steps(&h), bounds(&h, id));
            let field = open_rulers(&mut h);
            assert!(!texts_in(&h, field.expand(4.0)).is_empty() && written(&h, field.expand(4.0), "1:1").width() > 0.0);
            type_over(&mut h, field.center(), typed, if enter { Key::Enter } else { Key::Tab });
            if !enter {
                assert!(h.state().dialogs.options.open, "Tab only leaves the field");
                click_label(&mut h, "OK");
            }
            assert!(!h.state().dialogs.options.open, "{typed}: the dialog is closed");
            assert!((settings(&h).drawing_scale - n).abs() < 1e-9, "{typed}: {}", settings(&h).drawing_scale);
            assert_eq!(undo_steps(&h), steps + 1, "{typed}: one undo step");
            assert_eq!(bounds(&h, id), size, "the drawing itself is as it was");
            // there when the page is opened again; Esc is Cancel
            let field = open_rulers(&mut h);
            written(&h, field.expand(4.0), shown);
            type_over(&mut h, field.center(), "1:500", Key::Escape);
            assert!(!h.state().dialogs.options.open);
            assert!((settings(&h).drawing_scale - n).abs() < 1e-9 && undo_steps(&h) == steps + 1, "Esc changes nothing");
            undo(&mut h);
            assert_eq!(settings(&h).drawing_scale, 1.0);
        }
    }
}

/// What is no scale is refused and the field shows the scale the drawing has; so does Esc.
#[test]
fn what_is_no_scale_changes_nothing() {
    let mut h = dialog_harness();
    plan(&mut h);
    set_scale(&mut h, "1:50");
    let steps = undo_steps(&h);
    let field = open_rulers(&mut h);
    for typed in ["abc", "0", "1:0", "-2", ""] {
        type_over(&mut h, field.center(), typed, Key::Tab);
        written(&h, field.expand(4.0), "1:50");
    }
    click_label(&mut h, "OK");
    select(&mut h, &[]);
    let at = written(&h, bar(&h), "1:50").center();
    for (typed, end) in [("x:y", Key::Enter), ("1:75", Key::Escape), ("1:0", Key::Tab)] {
        type_over(&mut h, at, typed, end);
        written(&h, bar(&h), "1:50");
    }
    assert_eq!((settings(&h).drawing_scale, undo_steps(&h)), (50.0, steps));
}

/// The other lengths in Options are world sizes too, and Enter takes the one just typed with it.
#[test]
fn lengths_typed_in_options_are_world_sizes() {
    let mut h = dialog_harness();
    plan(&mut h);
    select(&mut h, &[]);
    set_scale(&mut h, "1:10");
    let steps = undo_steps(&h);
    let field = open_rulers(&mut h);
    // Origin ▸ Horizontal is above the scale
    let origin = egui::Rect::from_min_max(field.min - egui::vec2(20.0, 130.0), field.right_top());
    let at = written(&h, origin, "0.0 mm").center();
    type_over(&mut h, at, "50", Key::Enter);
    assert!(!h.state().dialogs.options.open);
    let (o, n) = (settings(&h).ruler_origin, undo_steps(&h));
    assert!((o.x - 5.0 * MM).abs() < 1e-6 && o.y == 0.0 && n == steps + 1, "{o:?}, {n} steps after {steps}");
}

/// CorelDRAW's list on the property bar with nothing selected: a pick, a typed scale, one undo step
/// each, and what is shown on the bar is multiplied at once.
#[test]
fn the_scale_is_on_the_property_bar() {
    let mut h = dialog_harness();
    plan(&mut h);
    select(&mut h, &[]);
    let nudge = |h: &Harness<'_, AnyVectorApp>| {
        let d = h.state().doc().unwrap();
        d.doc.settings.unit.format(d.doc.settings.nudge, d.doc.settings.measure())
    };
    let one = nudge(&h);
    written(&h, bar(&h), &one);
    let shown = written(&h, bar(&h), "1:1");
    let steps = undo_steps(&h);
    // the list opens at the arrow; it holds the scales CorelDRAW lists
    let arrow = egui::pos2(shown.left() + 92.0 - 4.0 - 8.0, shown.center().y);
    click(&mut h, arrow);
    settle(&mut h);
    let below = egui::Rect::from_min_max(egui::pos2(shown.left() - 20.0, shown.bottom() + 4.0), egui::pos2(shown.left() + 140.0, h.ctx.content_rect().bottom()));
    let listed: Vec<String> = texts_in(&h, below).into_iter().map(|t| t.0).collect();
    for s in ["100:1", "1:1", "1:2", "1:4", "1:8", "1:10", "1:16", "1:20", "1:30", "1:40", "1:50", "1:100"] {
        assert!(listed.iter().any(|l| l == s), "{s} isn't in {listed:?}");
    }
    let pick = written(&h, below, "1:10").center();
    click(&mut h, pick);
    settle(&mut h);
    assert_eq!((settings(&h).drawing_scale, undo_steps(&h)), (10.0, steps + 1));
    assert_eq!(h.state().doc().unwrap().history.undo_labels()[0], "Drawing Scale");
    written(&h, bar(&h), "1:10");
    let ten = nudge(&h);
    assert_ne!(ten, one);
    written(&h, bar(&h), &ten);
    // typed
    let at = written(&h, bar(&h), "1:10").center();
    type_over(&mut h, at, "3/4\" = 1'", Key::Enter);
    assert_eq!((settings(&h).drawing_scale, undo_steps(&h)), (16.0, steps + 2));
    written(&h, bar(&h), "3/4\" = 1'");
    undo(&mut h);
    undo(&mut h);
    h.step();
    assert_eq!(settings(&h).drawing_scale, 1.0);
    written(&h, bar(&h), "1:1");
    written(&h, bar(&h), &one);
}

/// The numbers written in `area` with the unit `mm`.
fn millimeters(h: &Harness<'_, AnyVectorApp>, area: egui::Rect) -> Vec<f64> {
    let mut out = vec![];
    for (t, _) in texts_in(h, area) {
        // "W: 100.0 mm  H: 50.0 mm  Center: (70.0 mm, 55.0 mm)"
        let words: Vec<&str> = t.split(|c: char| c.is_whitespace() || "(),:".contains(c)).filter(|w| !w.is_empty()).collect();
        for w in words.windows(2) {
            if let ("mm", Ok(v)) = (w[1], w[0].parse::<f64>()) {
                out.push(v);
            }
        }
    }
    out
}

/// At 1:10 every length of the drawing reads ten times as long: position and size on the property
/// bar, the status bar, the dockers and the pointer's position. The page keeps the size of the paper.
#[test]
fn lengths_read_at_world_size() {
    use crate::dockers::DockerId;
    let mut h = dialog_harness();
    let id = plan(&mut h);
    let size = bounds(&h, id);
    let win = h.ctx.content_rect();
    let status = egui::Rect::from_min_max(egui::pos2(0.0, win.bottom() - 30.0), win.max);
    let docker = egui::Rect::from_min_max(egui::pos2(win.right() - 360.0, 112.0), egui::pos2(win.right(), win.bottom() - 60.0));
    let look = |h: &mut Harness<'_, AnyVectorApp>, id: u64| {
        let mut out: Vec<(String, Vec<f64>)> = vec![];
        select(h, &[id]);
        out.push(("property bar".into(), millimeters(h, bar(h))));
        let at = scr(h, (50.0 * MM, 40.0 * MM));
        move_to(h, at);
        for mode in [1, 2] {
            // Object Details, Cursor Coordinates
            h.state_mut().settings.show_tool_hints = mode;
            h.step();
            h.step();
            out.push((format!("status bar {mode}"), millimeters(h, status)));
        }
        for (d, f) in [(DockerId::Coordinates, None), (DockerId::Transform, Some(0)), (DockerId::Transform, Some(3))] {
            let a = h.state_mut();
            a.dockers.open.clear();
            a.dockers.show(d);
            a.dockers.collapsed = false;
            a.dockers.set_width = Some(340.0);
            if let Some(t) = f {
                a.dockers.ui.transform_tab = t;
            }
            settle(h);
            out.push((format!("{d:?} {f:?}"), millimeters(h, docker)));
        }
        out
    };
    let one = look(&mut h, id);
    assert!(one[0].1.contains(&100.0) && one[0].1.contains(&50.0) && one[1].1.contains(&100.0) && one[2].1.contains(&50.0), "{one:?}");
    set_scale(&mut h, "1:10");
    let ten = look(&mut h, id);
    for ((name, a), (_, b)) in one.iter().zip(&ten) {
        assert!(a.len() == b.len() && (name.contains("Transform") || !a.is_empty()), "{name}: {a:?} {b:?}");
        for (a, b) in a.iter().zip(b) {
            assert!((a * 10.0 - b).abs() <= 0.51, "{name}: {a} mm at 1:1, {b} mm at 1:10 ({one:?}, {ten:?})");
        }
    }
    assert_eq!(bounds(&h, id), size, "nothing in the drawing changed");
    // the paper, with nothing selected
    select(&mut h, &[]);
    let d = h.state().doc().unwrap();
    let paper = Unit::Millimeters.format(d.page_ref().width, d.doc.settings.dpi);
    written(&h, bar(&h), &paper);
}

/// Coordinates docker: a side length picked on the page is the one of the polygon it makes, also without a visit to
/// its field.
#[test]
fn a_picked_side_length_sizes_the_polygon() {
    let mut h = dock_harness(&[crate::dockers::DockerId::Coordinates]);
    (h.state_mut().dockers.ui.co.tab, h.state_mut().dockers.ui.co.sides) = (2, 6);
    settle(&mut h);
    let field = h.ctx.viewport(|v| v.prev_pass.widgets.get(egui::Id::unique(("co", "side"))).unwrap().rect);
    click(&mut h, field.right_center() + egui::vec2(35.0, 0.0));
    assert!(h.state().ts.pick_target.is_some(), "the button beside the field");
    let (one, two) = (scr(&h, (100.0, 200.0)), scr(&h, (177.7, 200.0)));
    click(&mut h, one);
    click(&mut h, two);
    settle(&mut h);
    let c = &h.state().dockers.ui.co;
    // (a hexagon is twice as wide as its sides are long)
    assert!((c.side_len - 77.7).abs() < 0.01 && c.size.iter().all(|s| (s - 2.0 * c.side_len).abs() < 1e-9), "{} {:?}", c.side_len, c.size);
}

/// A size typed at 1:10 is the size in the world: 2000 mm are 200 mm on the page.
#[test]
fn typed_sizes_are_world_sizes() {
    let mut h = dialog_harness();
    let id = plan(&mut h);
    set_scale(&mut h, "1:10");
    select(&mut h, &[id]);
    let steps = undo_steps(&h);
    let at = written(&h, bar(&h), "1000.0 mm").center();
    type_over(&mut h, at, "2000", Key::Enter);
    assert!((bounds(&h, id).width() - 200.0 * MM).abs() < 1e-6, "{}", bounds(&h, id).width() / MM);
    assert_eq!(undo_steps(&h), steps + 1);
    let at = written(&h, bar(&h), "2000.0 mm").center();
    type_over(&mut h, at, "1.5 m", Key::Enter);
    assert!((bounds(&h, id).width() - 150.0 * MM).abs() < 1e-6, "{}", bounds(&h, id).width() / MM);
}

/// The labels of the ruler at the top: (what it says, where).
fn ruler_labels(h: &Harness<'_, AnyVectorApp>) -> Vec<(f64, f32)> {
    let d = h.state().doc().unwrap();
    let c = d.canvas_rect;
    let strip = egui::Rect::from_min_max(egui::pos2(c.left(), c.top() - 24.0), egui::pos2(c.right(), c.top()));
    texts_in(h, strip).into_iter().filter_map(|(t, r)| Some((t.parse().ok()?, r.left()))).collect()
}

/// The report: "the ruler scale remains unchanged even when the proportion is modified". The labels
/// are world distances: ten times as far for the same way on the screen.
#[test]
fn rulers_show_world_distances() {
    let mut h = dialog_harness();
    plan(&mut h);
    let per_mm = |h: &Harness<'_, AnyVectorApp>| {
        let l = ruler_labels(h);
        assert!(l.len() > 4, "{l:?}");
        let (a, b) = (l[0], l[l.len() - 1]);
        f64::from(b.1 - a.1) / (b.0 - a.0)
    };
    let zoom = h.state().doc().unwrap().zoom;
    let one = per_mm(&h);
    assert!((one - zoom * MM).abs() < 0.02 * one, "{one} points a millimeter at zoom {zoom}");
    for (scale, n) in [("1:2", 2.0), ("1:10", 10.0), ("2:1", 0.5)] {
        set_scale(&mut h, scale);
        assert_eq!(h.state().doc().unwrap().zoom, zoom, "the view stays");
        let now = per_mm(&h);
        assert!((now * n - one).abs() < 0.02 * one, "{scale}: {now}, not {one} / {n}");
    }
}

/// Pick `to` in the Units list of the property bar, nothing being selected.
fn pick_unit(h: &mut Harness<'_, AnyVectorApp>, from: Unit, to: Unit) {
    select(h, &[]);
    let at = written(h, bar(h), from.name()).center();
    click(h, at);
    settle(h);
    let row = written(h, h.ctx.content_rect(), to.name()).center();
    click(h, row);
    settle(h);
    assert_eq!(settings(h).unit, to);
}

/// Pixels have no scale: the lengths are those of the page, the list on the bar is the resolution
/// (CorelDRAW's Drawing Scale/Resolution) and the field in Options is off. The scale is there again
/// with the next unit.
#[test]
fn pixels_have_a_resolution_instead_of_a_scale() {
    let mut h = dialog_harness();
    let id = plan(&mut h);
    let dim = dt_add(&mut h, DimensionKind::Parallel, &[(20.0 * MM, 30.0 * MM), (120.0 * MM, 30.0 * MM), (70.0 * MM, 20.0 * MM)], |d| d.precision = 0);
    set_scale(&mut h, "1:10");
    assert_eq!(dimension_label(&dt_dim(&h, dim)).0, "1000 mm");
    pick_unit(&mut h, Unit::Millimeters, Unit::Pixels);
    assert_eq!((settings(&h).drawing_scale, settings(&h).measure().scale), (10.0, 1.0));
    assert_eq!(dimension_label(&dt_dim(&h, dim)).0, "100 mm", "in the unit it has");
    pick_unit(&mut h, Unit::Pixels, Unit::Millimeters);
    assert_eq!(dimension_label(&dt_dim(&h, dim)).0, "1000 mm");
    pick_unit(&mut h, Unit::Millimeters, Unit::Pixels);
    let dpi = settings(&h).dpi;
    let at = written(&h, bar(&h), &format!("{dpi} dpi")).center();
    let steps = undo_steps(&h);
    type_over(&mut h, at, "96", Key::Enter);
    assert_eq!((settings(&h).dpi, undo_steps(&h)), (96.0, steps + 1));
    written(&h, bar(&h), "96 dpi");
    select(&mut h, &[id]);
    let w = Unit::Pixels.format(100.0 * MM, 96.0);
    written(&h, bar(&h), &w);
    let field = open_rulers(&mut h);
    let before = settings(&h);
    type_over(&mut h, field.center(), "1:2", Key::Tab);
    click_label(&mut h, "OK");
    assert_eq!(settings(&h), before, "the scale can't be typed over");
}

/// The unit is picked in one of two windows of the drawing: only that changes in the other one.
#[test]
fn a_unit_picked_in_one_window_counts_in_the_other() {
    let mut h = dialog_harness();
    let id = plan(&mut h);
    let dim = dt_add(&mut h, DimensionKind::Parallel, &[(20.0 * MM, 30.0 * MM), (120.0 * MM, 30.0 * MM), (70.0 * MM, 20.0 * MM)], |d| d.precision = 0);
    set_scale(&mut h, "1:10");
    run_cmd(&mut h, Cmd::NewWindow);
    h.state_mut().docs[0].node_sel = vec![(id, 0, 0)];
    pick_unit(&mut h, Unit::Millimeters, Unit::Pixels);
    h.state_mut().active = Some(0);
    assert_eq!(settings(&h).unit, Unit::Pixels);
    assert_eq!(dimension_label(&dt_dim(&h, dim)).0, "100 mm");
    assert_eq!(h.state().docs[0].node_sel, [(id, 0, 0)]);
}

/// Drawings that already hold a scale use it, and one without the name of it (saved before) shows it
/// as a ratio. Files hold paper sizes: an export is the same at every scale.
#[test]
fn stored_scales_are_used_and_exports_keep_the_paper_size() {
    let mut h = dialog_harness();
    let id = plan(&mut h);
    let svg = |h: &Harness<'_, AnyVectorApp>| vector_io::svg_export::page_to_svg(&h.state().doc().unwrap().doc, 0, &Default::default());
    let one = svg(&h);
    h.state_mut().doc_mut().unwrap().doc.settings.drawing_scale = 48.0;
    select(&mut h, &[]);
    written(&h, bar(&h), "1:48");
    select(&mut h, &[id]);
    written(&h, bar(&h), "4800.0 mm");
    assert_eq!(svg(&h), one);
}

/// The zoom box doesn't say 0% where a large plan is seen whole.
#[test]
fn small_zooms_show_their_decimals() {
    let mut h = dialog_harness();
    plan(&mut h);
    let top = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(h.ctx.content_rect().right(), 62.0));
    for (zoom, text) in [(0.002, "0.15%"), (0.01, "0.75%"), (0.4, "30%"), (4.0 / 3.0, "100%")] {
        h.state_mut().doc_mut().unwrap().zoom = zoom;
        settle(&mut h);
        written(&h, top, text);
    }
}

// ---- #179: dimensions that follow the objects they measure ----

const METER: f64 = 1000.0 * MM;

/// The drawing of the report: in metres, a square of 1 m, seen whole with room around it, and
/// snapping to objects on.
fn square(h: &mut Harness<'_, AnyVectorApp>) -> u64 {
    h.state_mut().settings.snap_to_objects = true;
    let d = h.state_mut().doc_mut().unwrap();
    d.doc.settings.unit = Unit::Meters;
    d.doc.settings.ruler_origin = Point::ZERO;
    (d.doc.settings.snap_off, d.doc.settings.snap_to_objects) = (false, true);
    let id = rect(h, (0.0, 0.0), (METER, METER));
    look_at(h, id);
    id
}

fn look_at(h: &mut Harness<'_, AnyVectorApp>, id: u64) {
    select(h, &[id]);
    run_cmd(h, Cmd::ZoomToSelected);
    let d = h.state_mut().doc_mut().unwrap();
    let c = d.canvas_rect.center();
    d.zoom_at(c, 0.6);
    for _ in 0..3 {
        h.step();
    }
}

/// Draw a dimension as a user does: drag from one point to the other, some pixels beside them (the
/// snapping finds them), and click where the line goes.
fn measure(h: &mut Harness<'_, AnyVectorApp>, tool: ToolId, a: (f64, f64), b: (f64, f64), line: (f64, f64)) -> u64 {
    h.state_mut().set_tool(tool);
    h.step();
    let off = egui::vec2(3.0, 2.0);
    let (a, b, line) = (scr(h, a) + off, scr(h, b) - off, scr(h, line));
    drag(h, a, b);
    click(h, line);
    for _ in 0..3 {
        h.step();
    }
    last(h, |k| matches!(k, ObjKind::Dimension(_))).expect("a dimension")
}

/// The newest object of a kind.
fn last(h: &Harness<'_, AnyVectorApp>, is: impl Fn(&ObjKind) -> bool) -> Option<u64> {
    h.state().doc().unwrap().page_ref().all_objects().filter(|o| is(&o.kind)).map(|o| o.id).max()
}

fn value(h: &Harness<'_, AnyVectorApp>, id: u64) -> String {
    dimension_label(&dt_dim(h, id)).0
}

/// The first two points of a dimension are where they should be.
fn measures(h: &Harness<'_, AnyVectorApp>, id: u64, a: (f64, f64), b: (f64, f64)) {
    let d = dt_dim(h, id);
    // (a place taken from the pointer has the precision of the screen)
    assert!((d.points[0] - Point::from(a)).hypot() < 1e-3 && (d.points[1] - Point::from(b)).hypot() < 1e-3, "{:?}, not {a:?} and {b:?}", d.points);
}

/// Take the object `id` by the middle handle of its right side and pull it `by` points to the right.
fn widen(h: &mut Harness<'_, AnyVectorApp>, id: u64, by: f64) {
    h.state_mut().set_tool(ToolId::Pick);
    select(h, &[id]);
    let b = bounds(h, id);
    let e = h.state().doc().unwrap().doc_len(6.0);
    let y = (b.y0 + b.y1) / 2.0;
    let (from, to) = (scr(h, (b.x1 + e, y)), scr(h, (b.x1 + e + by, y)));
    drag(h, from, to);
    for _ in 0..3 {
        h.step();
    }
}

/// The report: the square gets wider by its right handle and the dimension stayed as it was. It
/// goes along now and says the new width; one Undo takes both back, one Redo brings both again.
#[test]
fn a_dimension_follows_the_square_it_measures() {
    let mut h = join_harness(ToolId::Pick);
    let sq = square(&mut h);
    let dim = measure(&mut h, ToolId::HvDim, (0.0, 0.0), (METER, 0.0), (0.5 * METER, -0.1 * METER));
    assert_eq!(value(&h, dim), "1.00 m");
    measures(&h, dim, (0.0, 0.0), (METER, 0.0));
    let steps = undo_steps(&h);
    widen(&mut h, sq, 0.36 * METER);
    let w = bounds(&h, sq).width();
    assert!((w / METER - 1.36).abs() < 0.01, "{}", w / METER);
    for (n, w) in [(1, w), (0, METER), (1, w)] {
        assert_eq!(undo_steps(&h), steps + n, "one undo step for both");
        assert!((bounds(&h, sq).width() - w).abs() < 1e-6);
        assert_eq!(value(&h, dim), format!("{:.2} m", w / METER));
        measures(&h, dim, (0.0, 0.0), (w, 0.0));
        if n == 1 && h.state().doc().unwrap().history.redo.is_empty() {
            undo(&mut h);
        } else {
            run_cmd(&mut h, Cmd::Redo);
        }
    }
}

/// The pointer beside the corners of a turned rectangle, the points of a star in a group and an
/// edge of a rectangle in it: the dimensions are attached there and go along.
#[test]
fn dimensions_find_turned_objects_shapes_and_parts_of_groups() {
    let mut h = join_harness(ToolId::Pick);
    let sq = square(&mut h);
    let turn = Affine::translate((0.5 * METER, 0.5 * METER)) * Affine::rotate(0.5) * Affine::translate((-0.5 * METER, -0.5 * METER));
    let d = h.state_mut().doc_mut().unwrap();
    d.modify("Rotate", |doc, _| doc.transform_objects(&[sq], turn));
    let place = |p: (f64, f64)| {
        let q = turn * Point::from(p);
        (q.x, q.y)
    };
    let (a, b) = (place((0.0, 0.0)), place((METER, 0.0)));
    let dim = measure(&mut h, ToolId::ParallelDim, a, b, place((0.5 * METER, -0.1 * METER)));
    assert_eq!(value(&h, dim), "1.00 m");
    measures(&h, dim, a, b);
    let to = |h: &Harness<'_, AnyVectorApp>, dim| dt_dim(h, dim).links.iter().map(|l| l.map(|l| l.obj)).collect::<Vec<_>>();
    assert_eq!(to(&h, dim), [Some(sq); 2]);
    // the same with a star and a rectangle in a group, the star measured from tip to tip
    let d = h.state_mut().doc_mut().unwrap();
    let id = d.doc.new_id();
    let shape = PolygonShape { w: 0.3 * METER, h: 0.3 * METER, sides: 5, sharpness: 50.0, kind: PolygonKind::Star, nodes: Default::default() };
    d.add_objects("Star", vec![vector_core::Object::new(id, ObjKind::Polygon(shape), Affine::translate((0.35 * METER, 0.35 * METER)), Default::default())]);
    let tips: Vec<_> = d.doc.find(id).unwrap().to_curve().unwrap().subpaths[0].nodes.iter().map(|n| (n.p.x, n.p.y)).collect();
    let group = d.modify("Group", |doc, _| vector_core::ops::group(doc, &[sq, id])).unwrap();
    h.step();
    let tip = measure(&mut h, ToolId::ParallelDim, tips[2], tips[8], (0.5 * METER, 0.3 * METER));
    assert_eq!(to(&h, tip), [Some(id); 2]);
    measures(&h, tip, tips[2], tips[8]);
    h.state_mut().set_tool(ToolId::SegmentDim);
    h.step();
    let (edge, line) = (scr(&h, place((METER, 0.3 * METER))), scr(&h, place((1.1 * METER, 0.5 * METER))));
    click(&mut h, edge);
    click(&mut h, line);
    let side = last(&h, |k| matches!(k, ObjKind::Dimension(_))).unwrap();
    assert!(side != tip, "the Segment tool drew nothing");
    assert_eq!(to(&h, side), [Some(sq); 2]);
    // all three go along with the group
    let before: Vec<_> = [dim, tip, side].map(|d| dt_dim(&h, d).points).into();
    h.state_mut().set_tool(ToolId::Pick);
    select(&mut h, &[group]);
    h.key_press(Key::ArrowRight);
    for _ in 0..3 {
        h.step();
    }
    for (d, old) in [dim, tip, side].into_iter().zip(before) {
        let by: Vec<_> = dt_dim(&h, d).points.iter().zip(&old).map(|(p, q)| *p - *q).collect();
        assert!(by[0].x > 0.0 && by.iter().all(|v| (*v - by[0]).hypot() < 1e-6 && v.y.abs() < 1e-6), "{by:?}");
    }
}

/// The other ways to change the object: a size typed on the property bar, the arrow keys, a turn.
#[test]
fn a_dimension_follows_typed_sizes_nudges_and_turns() {
    let mut h = join_harness(ToolId::Pick);
    let sq = square(&mut h);
    let dim = measure(&mut h, ToolId::ParallelDim, (0.0, 0.0), (METER, 0.0), (0.5 * METER, -0.1 * METER));
    h.state_mut().set_tool(ToolId::Pick);
    select(&mut h, &[sq]);
    let fields: Vec<_> = texts_in(&h, bar(&h)).into_iter().filter(|t| t.0 == "1.00 m" || t.0 == "1.0 m").collect();
    // width over height
    let width = fields.iter().min_by(|a, b| a.1.top().total_cmp(&b.1.top())).unwrap_or_else(|| panic!("{:?}", texts_in(&h, bar(&h)))).1;
    type_over(&mut h, width.center(), "2.5", Key::Enter);
    let b = bounds(&h, sq);
    assert!((b.width() - 2.5 * METER).abs() < 1e-6, "{}", b.width() / METER);
    assert_eq!(value(&h, dim), "2.50 m");
    measures(&h, dim, (b.x0, b.y0), (b.x1, b.y0));
    run_cmd(&mut h, Cmd::Nudge(1.0, 0.0));
    let moved = bounds(&h, sq);
    assert!(moved.x0 > b.x0);
    measures(&h, dim, (moved.x0, moved.y0), (moved.x1, moved.y0));
    assert_eq!(value(&h, dim), "2.50 m");
    // a quarter turn: the top edge is the right one
    let c = moved.center();
    h.state_mut().doc_mut().unwrap().modify("Rotate", |doc, _| doc.transform_objects(&[sq], Affine::rotate_about(std::f64::consts::FRAC_PI_2, c)));
    h.step();
    let b = bounds(&h, sq);
    measures(&h, dim, (b.x1, b.y0), (b.x1, b.y1));
    assert_eq!(value(&h, dim), "2.50 m");
}

/// With Dynamic Dimensioning off the value stays as it was drawn; the line still goes along. What was
/// drawn with snapping off is attached to nothing.
#[test]
fn a_fixed_value_stays_and_unsnapped_dimensions_stay_free() {
    let mut h = join_harness(ToolId::Pick);
    let sq = square(&mut h);
    h.state_mut().settings.topts.dim_dynamic = false;
    let fixed = measure(&mut h, ToolId::ParallelDim, (0.0, 0.0), (METER, 0.0), (0.5 * METER, -0.1 * METER));
    h.state_mut().settings.topts.dim_dynamic = true;
    h.state_mut().doc_mut().unwrap().doc.settings.snap_off = true;
    let free = measure(&mut h, ToolId::ParallelDim, (0.0, METER), (METER, METER), (0.5 * METER, 1.1 * METER));
    let was = dt_dim(&h, free);
    assert!(was.links.is_empty());
    widen(&mut h, sq, 0.5 * METER);
    let b = bounds(&h, sq);
    assert!(b.width() > 1.4 * METER);
    measures(&h, fixed, (0.0, 0.0), (b.x1, 0.0));
    assert_eq!(value(&h, fixed), "1.00 m");
    assert_eq!(dt_dim(&h, free).points, was.points);
}

/// Deleting the object leaves its dimension where it is, with its value; it can be moved and
/// deleted on its own, and Undo attaches it again.
#[test]
fn a_dimension_outlives_the_object_it_measured() {
    let mut h = join_harness(ToolId::Pick);
    let sq = square(&mut h);
    let dim = measure(&mut h, ToolId::HvDim, (0.0, 0.0), (METER, 0.0), (0.5 * METER, -0.1 * METER));
    h.state_mut().set_tool(ToolId::Pick);
    select(&mut h, &[sq]);
    run_cmd(&mut h, Cmd::Delete);
    assert!(h.state().doc().unwrap().doc.find(sq).is_none());
    measures(&h, dim, (0.0, 0.0), (METER, 0.0));
    assert_eq!(value(&h, dim), "1.00 m");
    select(&mut h, &[dim]);
    run_cmd(&mut h, Cmd::Nudge(1.0, 0.0));
    assert!(dt_dim(&h, dim).points[0].x > 0.0);
    undo(&mut h);
    undo(&mut h);
    widen(&mut h, sq, 0.5 * METER);
    let w = bounds(&h, sq).width();
    assert!(w > 1.4 * METER);
    measures(&h, dim, (0.0, 0.0), (w, 0.0));
}

/// Saved and opened again, the drawing has its scale, and the dimension its font and size and the
/// object it measures.
#[test]
fn a_saved_drawing_keeps_its_scale_and_attached_dimensions() {
    let mut h = join_harness(ToolId::Pick);
    let sq = square(&mut h);
    let dim = measure(&mut h, ToolId::HvDim, (0.0, 0.0), (METER, 0.0), (0.5 * METER, -0.1 * METER));
    set_scale(&mut h, "1/4\" = 1'");
    h.state_mut().doc_mut().unwrap().modify("test", |doc, _| {
        let Some(ObjKind::Dimension(d)) = doc.find_mut(dim).map(|o| &mut o.kind) else { panic!("a dimension") };
        (d.font, d.font_size) = ("Noto Serif".into(), 40.0);
    });
    let (i, p) = (h.state().active.unwrap(), temp_file("scale_dimensions", "plan.cdr"));
    h.state_mut().docs[i].path = Some(p.clone());
    set_cdr_notice(&mut h, false);
    assert!(h.state_mut().save_doc(i, false));
    // (a file that is open already would only be brought to the front)
    h.state_mut().docs[i].path = None;
    assert!(h.state_mut().open_path(&p));
    settle(&mut h);
    assert_ne!(h.state().active, Some(i), "the file, not the drawing it was saved from");
    let d = dt_dim(&h, dim);
    assert_eq!((settings(&h).scale_text().as_str(), d.font.as_str(), d.font_size), ("1/4\" = 1'", "Noto Serif", 40.0));
    assert_eq!(value(&h, dim), "48.00 m");
    look_at(&mut h, sq);
    widen(&mut h, sq, 0.5 * METER);
    let w = bounds(&h, sq).width();
    assert!(w > 1.4 * METER);
    measures(&h, dim, (0.0, 0.0), (w, 0.0));
    assert_eq!(value(&h, dim), format!("{:.2} m", 48.0 * w / METER));
    let _ = std::fs::remove_dir_all(p.parent().unwrap());
}

/// However an object is copied with its dimension, the new dimension measures the new object and the
/// old one the old object.
#[test]
fn a_copied_dimension_measures_the_copied_object() {
    type Copying = fn(&mut Harness<'_, AnyVectorApp>, u64);
    let ways: [(&str, Copying); 5] = [
        ("Duplicate", |h, _| run_cmd(h, Cmd::Duplicate)),
        ("Copy and Paste", |h, _| {
            run_cmd(h, Cmd::Copy);
            run_cmd(h, Cmd::Paste);
        }),
        ("Paste into another drawing", |h, _| {
            run_cmd(h, Cmd::Copy);
            h.state_mut().new_default_document();
            h.state_mut().dialogs.new_doc = None;
            for _ in 0..3 {
                h.step();
            }
            run_cmd(h, Cmd::Paste);
        }),
        // the right button pressed while the left one drags leaves a copy
        ("A drag that copies", |h, sq| {
            let b = bounds(h, sq);
            let (from, to) = (scr(h, (b.center().x, b.center().y)), scr(h, (b.center().x + 0.3 * METER, b.center().y + 0.2 * METER)));
            let mut asked = false;
            drag_watching(h, from, to, |h| {
                if !std::mem::replace(&mut asked, true) {
                    for pressed in [true, false] {
                        h.input_mut().events.push(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
                        h.step();
                    }
                }
            });
        }),
        ("Duplicated twice", |h, _| {
            run_cmd(h, Cmd::Duplicate);
            run_cmd(h, Cmd::Duplicate);
        }),
    ];
    for (name, copy) in ways {
        let mut h = join_harness(ToolId::Pick);
        let sq = square(&mut h);
        let dim = measure(&mut h, ToolId::HvDim, (0.0, 0.0), (METER, 0.0), (0.5 * METER, -0.1 * METER));
        h.state_mut().set_tool(ToolId::Pick);
        select(&mut h, &[sq, dim]);
        copy(&mut h, sq);
        h.step();
        let new = sel(&h);
        // (the right button's menu may be open)
        key(&mut h, Key::Escape, true);
        h.step();
        key(&mut h, Key::Escape, false);
        h.step();
        assert_eq!(new.len(), 2, "{name}");
        let is_dim = |id: &u64| matches!(kind_of(&h, *id), ObjKind::Dimension(_));
        let (sq2, dim2) = (*new.iter().find(|id| !is_dim(id)).unwrap(), *new.iter().find(|id| is_dim(id)).unwrap());
        assert!(h.state().docs.len() == 2 || (sq2 != sq && dim2 != dim), "{name}");
        assert_eq!(value(&h, dim2), "1.00 m", "{name}");
        look_at(&mut h, sq2);
        widen(&mut h, sq2, 0.5 * METER);
        let b = bounds(&h, sq2);
        assert!(b.width() > 1.4 * METER, "{name}: {b:?}");
        measures(&h, dim2, (b.x0, b.y0), (b.x1, b.y0));
        assert_eq!(value(&h, dim2), format!("{:.2} m", b.width() / METER), "{name}");
        let d = h.state_mut();
        d.active = Some(0);
        h.step();
        measures(&h, dim, (0.0, 0.0), (METER, 0.0));
        widen(&mut h, sq, 0.2 * METER);
        let w = bounds(&h, sq).width();
        assert!(w > 1.1 * METER, "{name}: {w}");
        measures(&h, dim, (0.0, 0.0), (w, 0.0));
    }
}

/// A node pulled with the Shape tool takes along the dimension that ends there, and the Segment tool
/// measures a side of the curve whether or not snapping is on.
#[test]
fn a_dimension_follows_the_node_it_ends_at() {
    let mut h = join_harness(ToolId::Shape);
    let d = h.state_mut().doc_mut().unwrap();
    d.doc.settings.unit = Unit::Points;
    let id = d.doc.new_id();
    let mut st = Style::default();
    st.fill = Fill::Solid(Color::rgb(0x1e, 0x90, 0xff));
    let tri = vector_core::path::polyline(&[Point::new(100.0, 100.0), Point::new(300.0, 100.0), Point::new(200.0, 300.0)], true);
    d.add_objects("test", vec![Object::new(id, ObjKind::Path(tri), Affine::IDENTITY, st)]);
    h.state_mut().set_tool(ToolId::SegmentDim);
    h.step();
    for at in [(180.0, 104.0), (200.0, 60.0)] {
        let p = scr(&h, at);
        click(&mut h, p);
    }
    let dim = last(&h, |k| matches!(k, ObjKind::Dimension(_))).expect("the side is measured");
    measures(&h, dim, (100.0, 100.0), (300.0, 100.0));
    h.state_mut().set_tool(ToolId::Shape);
    select(&mut h, &[id]);
    let steps = undo_steps(&h);
    shape_drag(&mut h, (300.0, 100.0), (360.0, 100.0), egui::Modifiers::NONE);
    h.step();
    measures(&h, dim, (100.0, 100.0), (360.0, 100.0));
    assert!(value(&h, dim).starts_with("260"), "{}", value(&h, dim));
    assert_eq!(undo_steps(&h), steps + 1);
    undo(&mut h);
    measures(&h, dim, (100.0, 100.0), (300.0, 100.0));
}

/// A text measured from side to side: the dimension grows with every letter typed, and goes back with
/// one Undo.
#[test]
fn a_dimension_follows_the_text_typed_on() {
    let (mut h, id) = ime_text("Word", 4, Affine::translate((100.0, 200.0)));
    let b = bounds(&h, id);
    let d = h.state_mut().doc_mut().unwrap();
    let mut dim = vector_core::object::DimensionObj { points: vec![Point::new(b.x0, b.y0), Point::new(b.x1, b.y0), Point::new(b.center().x, b.y0 - 20.0)], ..Default::default() };
    d.doc.attach_dimension(d.page, &mut dim);
    assert_eq!(dim.links.iter().filter(|l| l.is_some()).count(), 2, "{:?}", dim.links);
    let dim_id = d.doc.new_id();
    // (added without a change of the selection, the text goes on being edited)
    d.add_objects("test", vec![Object::new(dim_id, ObjKind::Dimension(dim), Affine::IDENTITY, Style::default())]);
    d.selection = vec![id];
    d.text_edit = Some(crate::docview::TextEdit { obj: id, caret: 4, anchor: 4, blink: 0.0 });
    h.state_mut().ts.text_last_edit = -10.0;
    h.step();
    for (typed, content) in [("s", "Words"), (" and", "Words and")] {
        h.input_mut().events.push(egui::Event::Text(typed.into()));
        h.step();
        h.step();
        assert_eq!(text_of(&h, id).content, content);
        let now = bounds(&h, id);
        assert!(now.x1 > b.x1 + 5.0);
        measures(&h, dim_id, (now.x0, now.y0), (now.x1, now.y0));
    }
    undo(&mut h);
    assert_eq!(text_of(&h, id).content, "Word");
    measures(&h, dim_id, (b.x0, b.y0), (b.x1, b.y0));
}

/// The report: "font settings available here" in CorelDRAW. The list and the size on the bar of a
/// selected dimension change it, and with a Dimension tool all the selected ones, one undo step
/// each, and nothing else.
#[test]
fn font_and_size_of_the_selected_dimensions() {
    let mut h = dialog_harness();
    let sq = plan(&mut h);
    let one = dt_add(&mut h, DimensionKind::Parallel, &[(100.0, 100.0), (300.0, 100.0), (200.0, 60.0)], |_| {});
    let two = dt_add(&mut h, DimensionKind::Angular, &[(100.0, 300.0), (200.0, 300.0), (100.0, 200.0), (150.0, 250.0)], |_| {});
    let other = dt_add(&mut h, DimensionKind::Parallel, &[(100.0, 400.0), (300.0, 400.0), (200.0, 460.0)], |_| {});
    let text_format = |h: &Harness<'_, AnyVectorApp>| (h.state().ts.text_format.font.clone(), h.state().ts.text_format.size);
    let new_text = text_format(&h);
    let drawn_next = |h: &Harness<'_, AnyVectorApp>| (h.state().settings.topts.dim_font.clone(), h.state().settings.topts.dim_font_size);
    let next = drawn_next(&h);
    let size_before = vector_core::object::dimension_text(&dt_dim(&h, one)).ink.unwrap();
    let family = dt_dim(&h, one).font;
    // the Pick tool shows the bar of what is selected
    select(&mut h, &[other]);
    written(&h, bar(&h), &family);
    written(&h, bar(&h), "12 pt");
    // several objects have a bar of their own there; the tool's bar is for all of them
    h.state_mut().set_tool(ToolId::ParallelDim);
    select(&mut h, &[one, two, sq]);
    let steps = undo_steps(&h);
    let at = written(&h, bar(&h), &family);
    let pick = vector_core::text::fonts().lock().families().iter().find(|f| **f != family).expect("another font").clone();
    type_over(&mut h, at.center(), &pick, Key::Enter);
    settle(&mut h);
    let fonts = |h: &Harness<'_, AnyVectorApp>| [one, two, other].map(|id| dt_dim(h, id).font);
    assert_eq!(fonts(&h), [pick.clone(), pick.clone(), family.clone()]);
    assert_eq!(undo_steps(&h), steps + 1);
    written(&h, bar(&h), &pick);
    // the size as the reporter typed it: "100 mm"
    let at = written(&h, bar(&h), "12 pt").center();
    type_over(&mut h, at, "100 mm", Key::Enter);
    let sizes = |h: &Harness<'_, AnyVectorApp>| [one, two, other].map(|id| dt_dim(h, id).font_size);
    let now = sizes(&h);
    assert!((now[0] - 100.0 * MM).abs() < 0.01 && now[0] == now[1] && now[2] == 12.0, "{now:?}");
    assert_eq!(undo_steps(&h), steps + 2);
    let big = vector_core::object::dimension_text(&dt_dim(&h, one)).ink.unwrap();
    assert!(big.height() > 15.0 * size_before.height(), "{size_before:?} {big:?}");
    undo(&mut h);
    assert_eq!(sizes(&h), [12.0; 3]);
    undo(&mut h);
    assert_eq!(fonts(&h), [family.clone(), family.clone(), family.clone()]);
    assert_eq!((text_format(&h), drawn_next(&h)), (new_text, next), "new texts and new dimensions keep theirs");
}

/// With a Dimension tool and nothing selected the two fields are those of the next dimension: the
/// drawing and the format of new texts stay as they are.
#[test]
fn font_and_size_of_the_next_dimension() {
    let mut h = join_harness(ToolId::Pick);
    let _ = square(&mut h);
    let plain = measure(&mut h, ToolId::ParallelDim, (0.0, 0.0), (METER, 0.0), (0.5 * METER, -0.1 * METER));
    select(&mut h, &[]);
    let (steps, new_text) = (undo_steps(&h), h.state().ts.text_format.size);
    let at = written(&h, bar(&h), "12 pt").center();
    type_over(&mut h, at, "30", Key::Enter);
    let family = h.state().settings.topts.dim_font.clone();
    let at = written(&h, bar(&h), &family);
    let pick = vector_core::text::fonts().lock().families().iter().find(|f| **f != family).expect("another font").clone();
    type_over(&mut h, at.center(), &pick, Key::Enter);
    settle(&mut h);
    assert_eq!((undo_steps(&h), h.state().ts.text_format.size), (steps, new_text));
    assert_eq!((dt_dim(&h, plain).font_size, dt_dim(&h, plain).font), (12.0, family));
    let next = measure(&mut h, ToolId::ParallelDim, (0.0, METER), (METER, METER), (0.5 * METER, 1.1 * METER));
    assert_ne!(next, plain);
    assert_eq!((dt_dim(&h, next).font_size, dt_dim(&h, next).font), (30.0, pick));
}

/// What is under the pointer before the last click is the dimension the click draws: the same line and
/// the same value, with the options of the bar.
#[test]
fn the_preview_is_the_dimension_that_is_drawn() {
    let mut h = join_harness(ToolId::Pick);
    let _ = square(&mut h);
    set_scale(&mut h, "1:2");
    let a = h.state_mut();
    (a.settings.dim_precision, a.settings.dim_prefix) = (1, "~".into());
    a.settings.topts.dim_units = false;
    a.set_tool(ToolId::ParallelDim);
    h.step();
    let (a, b, line) = (scr(&h, (0.0, 0.0)), scr(&h, (METER, 0.0)), scr(&h, (0.5 * METER, -0.1 * METER)));
    drag(&mut h, a, b);
    move_to(&mut h, line);
    for _ in 0..3 {
        h.step();
    }
    let canvas = h.state().doc().unwrap().canvas_rect;
    let shown: Vec<String> = texts_in(&h, canvas).into_iter().map(|t| t.0).collect();
    assert!(shown.iter().any(|t| t == "~2.0"), "{shown:?}");
    click(&mut h, line);
    h.step();
    let dim = last(&h, |k| matches!(k, ObjKind::Dimension(_))).unwrap();
    assert_eq!(value(&h, dim), "~2.0");
}

/// Break Dimension Apart leaves its lines and its value as a text; Convert to Curves keeps the value
/// too. Both are in the menu for a dimension, and one Undo brings the dimension back.
#[test]
fn a_dimension_broken_apart_keeps_its_value() {
    for cmd in [Cmd::BreakApart, Cmd::ConvertToCurves] {
        let mut h = join_harness(ToolId::Pick);
        let _ = square(&mut h);
        let dim = measure(&mut h, ToolId::HvDim, (0.0, 0.0), (METER, 0.0), (0.5 * METER, -0.1 * METER));
        h.state_mut().set_tool(ToolId::Pick);
        let was = dt_dim(&h, dim);
        let text = vector_core::object::dimension_text(&was);
        let ink = text.transform.transform_rect_bbox(text.ink.unwrap());
        select(&mut h, &[dim]);
        let steps = undo_steps(&h);
        run_cmd(&mut h, cmd.clone());
        h.step();
        assert_eq!(undo_steps(&h), steps + 1, "{cmd:?}");
        assert!(last(&h, |k| matches!(k, ObjKind::Dimension(_))).is_none(), "{cmd:?}");
        // something is where the value was, as large as it was
        let mut parts = vec![];
        for o in h.state().doc().unwrap().page_ref().all_objects() {
            o.walk(&mut |o| parts.push(o.bounds()));
        }
        let near = |r: &kurbo::Rect| (r.center() - ink.center()).hypot() < 2.0 && (r.width() - ink.width()).abs() < 4.0;
        assert!(parts.iter().any(near), "{cmd:?}: {ink:?} {parts:?}");
        if cmd == Cmd::BreakApart {
            let text = last(&h, |k| matches!(k, ObjKind::Text(_))).expect("the value is a text");
            assert_eq!(text_of(&h, text).content, "1.00 m");
        }
        undo(&mut h);
        assert_eq!(dt_dim(&h, dim), was);
    }
}

/// The darkest pixel within two pixels of a point of the drawing, 0 (black) to 255 (white).
fn darkest(h: &Harness<'_, AnyVectorApp>, img: &image::RgbaImage, at: (f64, f64)) -> u8 {
    let p = scr(h, at);
    let (x, y) = (p.x.floor() as i64, p.y.floor() as i64);
    let near = (-2..=2).flat_map(|dx| (-2..=2).map(move |dy| (x + dx, y + dy)));
    near.map(|(x, y)| img.get_pixel(x as u32, y as u32).0[..3].iter().copied().max().unwrap()).min().unwrap()
}

/// Pictures: the lines of a dimension at the zooms of the report, where they went from gray to
/// nothing (each is a black pixel at least), its bar with the font list open, the square widened,
/// and the dimension broken apart (`target/visual/issue_179_*.png`).
#[test]
#[ignore]
fn visual_dimensions() {
    let mut h = doc_harness();
    let sq = square(&mut h);
    // a page as large as the drawing, so that the lines are on white
    h.state_mut().doc_mut().unwrap().modify("Page Size", |doc, _| (doc.pages[0].width, doc.pages[0].height) = (1.6 * METER, 1.6 * METER));
    h.state_mut().doc_mut().unwrap().modify("Move", |doc, _| doc.transform_objects(&[sq], Affine::translate((0.3 * METER, 0.3 * METER))));
    look_at(&mut h, sq);
    let (a, b) = (0.3 * METER, 1.3 * METER);
    let width = measure(&mut h, ToolId::HvDim, (a, a), (b, a), (0.8 * METER, 0.2 * METER));
    let height = measure(&mut h, ToolId::HvDim, (a, a), (a, b), (0.2 * METER, 0.8 * METER));
    h.state_mut().set_tool(ToolId::Pick);
    select(&mut h, &[]);
    assert_eq!((value(&h, width), value(&h, height)), ("1.00 m".to_string(), "1.00 m".to_string()));
    let line = dt_dim(&h, width).points[2].y;
    let side = dt_dim(&h, height).points[2].x;
    for pct in [8.0, 11.0, 15.0, 25.0, 35.0, 50.0, 99.0, 100.0] {
        // the corner of the two dimensions, 100 pixels from the middle of the view at most
        let d = h.state_mut().doc_mut().unwrap();
        d.set_zoom_percent(pct);
        let away = 100.0 / d.zoom;
        d.origin = egui::vec2(d.canvas_rect.width() / 2.0 - (a * d.zoom) as f32, d.canvas_rect.height() / 2.0 - (a * d.zoom) as f32);
        let name = format!("issue_179_01_zoom_{pct:03}");
        save(&mut h, &name);
        let img = image::open(out_dir().join(format!("{name}.png"))).unwrap().to_rgba8();
        for at in [(a + away, line), (a + 0.7 * away, line), (side, a + away), (side, a + 0.7 * away)] {
            let c = scr(&h, at);
            assert!(h.state().doc().unwrap().canvas_rect.contains(c), "{pct} %: {c:?} is out of view");
            let dark = darkest(&h, &img, at);
            assert!(dark <= 8, "{pct} %: the line at {at:?} is {dark}, not black");
        }
    }
    look_at(&mut h, sq);
    select(&mut h, &[width]);
    save(&mut h, "issue_179_02_selected");
    let family = dt_dim(&h, width).font;
    let at = written(&h, bar(&h), &family).center();
    click(&mut h, at);
    save(&mut h, "issue_179_03_font_list");
    key(&mut h, Key::Escape, true);
    h.step();
    key(&mut h, Key::Escape, false);
    select(&mut h, &[width]);
    let at = written(&h, bar(&h), "12 pt").center();
    type_over(&mut h, at, "100 mm", Key::Enter);
    crate::propbar::edit_sel(h.state_mut(), "Font", |o| {
        if let ObjKind::Dimension(d) = &mut o.kind {
            d.font = "Times New Roman".into();
        }
    });
    save(&mut h, "issue_179_04_font_and_size");
    widen(&mut h, sq, 0.25 * METER);
    assert_eq!(value(&h, width), format!("{:.2} m", bounds(&h, sq).width() / METER));
    save(&mut h, "issue_179_05_widened");
    select(&mut h, &[width]);
    run_cmd(&mut h, Cmd::BreakApart);
    save(&mut h, "issue_179_06_broken_apart");
    undo(&mut h);
    select(&mut h, &[width]);
    run_cmd(&mut h, Cmd::ConvertToCurves);
    save(&mut h, "issue_179_07_curves");
}

/// Pictures: the bar and the rulers at 1:1 and at 1:10, the list, Options ▸ Rulers, pixels, and the
/// bar in Portuguese (`target/visual/issue_180_*.png`).
#[test]
#[ignore]
fn visual_drawing_scale() {
    let mut h = doc_harness();
    let id = plan(&mut h);
    let dim = dt_add(&mut h, DimensionKind::Parallel, &[(20.0 * MM, 30.0 * MM), (120.0 * MM, 30.0 * MM), (70.0 * MM, 20.0 * MM)], |d| d.precision = 0);
    select(&mut h, &[]);
    save(&mut h, "issue_180_01_at_1_1");
    assert_eq!(dimension_label(&dt_dim(&h, dim)).0, "100 mm");
    set_scale(&mut h, "1:10");
    save(&mut h, "issue_180_02_at_1_10");
    assert_eq!(dimension_label(&dt_dim(&h, dim)).0, "1000 mm");
    let shown = written(&h, bar(&h), "1:10");
    click(&mut h, egui::pos2(shown.left() + 80.0, shown.center().y));
    save(&mut h, "issue_180_03_list");
    key(&mut h, Key::Escape, true);
    h.step();
    key(&mut h, Key::Escape, false);
    select(&mut h, &[id]);
    save(&mut h, "issue_180_04_selected_at_1_10");
    open_rulers(&mut h);
    save(&mut h, "issue_180_05_options");
    h.state_mut().dialogs.options = Default::default();
    pick_unit(&mut h, Unit::Millimeters, Unit::Pixels);
    save(&mut h, "issue_180_06_pixels");
    open_rulers(&mut h);
    save(&mut h, "issue_180_07_options_pixels");
    h.state_mut().dialogs.options = Default::default();
    pick_unit(&mut h, Unit::Pixels, Unit::Millimeters);
    h.state_mut().settings.language = "pt-BR".into();
    save(&mut h, "issue_180_08_pt");
    crate::i18n::set_lang(crate::i18n::Lang::EnUs);
}
