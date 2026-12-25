//! Command bars in narrow windows, file locations, templates and quick commands (#128, #175, #182, #195).

use super::*;
use crate::locations::{self, Place};
use egui_kittest::kittest::{NodeT, Queryable};
use std::path::{Path, PathBuf};

/// An empty folder of its own for a test.
fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("anyvector-bars-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Whether a text is drawn in the window.
fn drawn(h: &Harness<'_, AnyVectorApp>, text: &str) -> bool {
    let mut texts = vec![];
    texts_drawn(h, &mut texts);
    texts.iter().any(|(t, _)| t == text)
}

fn steps(h: &mut Harness<'_, AnyVectorApp>, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

fn click_label(h: &mut Harness<'_, AnyVectorApp>, label: &str) {
    let r = h.query_all_by_label(label).last().unwrap_or_else(|| panic!("{label} is not there")).rect();
    click(h, r.center());
    steps(h, 2);
}

// ---------------------------------------------------------------------------- file locations (#175)

fn open_file_locations(h: &mut Harness<'_, AnyVectorApp>) {
    h.state_mut().open_options(crate::commands::OptionsPage::Global, Some("File Locations"));
    steps(h, 3);
}

/// Options ▸ Global ▸ File Locations: the folders AnyVector uses can be moved, a folder that is gone
/// has a warning and keeps its setting, the content types AnyVector has no folder for say so, and
/// OK keeps a change that Cancel, the ✕ and Esc undo.
#[test]
#[ignore]
fn visual_file_locations() {
    let root = temp_dir("locations");
    let (templates, gone) = (root.join("My Templates"), root.join("Symbols on a drive that is gone"));
    std::fs::create_dir_all(&templates).unwrap();
    let mut h = harness();
    {
        let s = &mut h.state_mut().settings;
        s.file_locations = vec![("Templates".into(), templates.display().to_string()), ("Symbols".into(), gone.display().to_string())];
        s.sync_folder = None;
    }
    open_file_locations(&mut h);
    save(&mut h, "bars_file_locations");
    let warning = format!("The Symbols folder is missing or can't be opened. AnyVector uses {} until it is back.", Place::Symbols.default_dir().unwrap().display());
    assert!(drawn(&h, &warning), "the folder that is gone has a warning");
    assert!(drawn(&h, "Not available yet") && drawn(&h, "Asked for the first time it is needed"));
    assert_eq!(crate::dialogs::object::symbols_dir(), Place::Symbols.default_dir().unwrap(), "the default folder stands in");
    // a row without a folder can't be chosen, one with a folder can
    let enabled = |h: &Harness<'_, AnyVectorApp>, label: &str| !h.get_by_label(label).accesskit_node().is_disabled();
    click_label(&mut h, "Fills");
    assert!(!enabled(&h, "Edit") && !enabled(&h, "Reset"));
    click_label(&mut h, "Palettes");
    assert!(enabled(&h, "Edit") && !enabled(&h, "Reset"), "Palettes was not moved: nothing to reset");
    // Edit (the folder dialog is the system's; this is what it does with the folder picked)
    crate::dialogs::options::move_location(h.state_mut(), Place::Palettes, &root);
    steps(&mut h, 2);
    assert_eq!(crate::dockers::palettes::my_palettes_dir(), root);
    assert!(enabled(&h, "Reset"));
    save(&mut h, "bars_file_locations_moved");
    // each way out but OK brings the old folders back
    for how in 0..3 {
        let before = h.state().dialogs.options.backup.as_ref().unwrap().file_locations.clone();
        crate::dialogs::options::move_location(h.state_mut(), Place::Templates, &root);
        steps(&mut h, 2);
        assert_eq!(crate::dialogs::new_doc::templates_dir(), root);
        match how {
            0 => click_label(&mut h, "Cancel"),
            1 => {
                h.key_press(egui::Key::Escape);
                steps(&mut h, 2);
            }
            _ => {
                let r = egui::Rect::from_center_size(h.ctx.content_rect().center(), crate::dialogs::options::SIZE);
                click(&mut h, egui::pos2(r.right() - 22.0, r.top() + 16.0));
                steps(&mut h, 2);
            }
        }
        assert!(!h.state().dialogs.options.open, "way out {how}");
        assert_eq!(h.state().settings.file_locations, before, "way out {how}");
        assert_eq!(crate::dialogs::new_doc::templates_dir(), templates, "way out {how}");
        open_file_locations(&mut h);
    }
    // OK keeps it; Reset and OK goes back to the default folder
    crate::dialogs::options::move_location(h.state_mut(), Place::Templates, &root);
    steps(&mut h, 2);
    click_label(&mut h, "OK");
    assert!(!h.state().dialogs.options.open);
    assert_eq!(crate::dialogs::new_doc::templates_dir(), root);
    open_file_locations(&mut h);
    assert!(drawn(&h, &root.display().to_string()), "the page shows it when it opens again");
    click_label(&mut h, "Templates");
    click_label(&mut h, "Reset");
    click_label(&mut h, "OK");
    assert_eq!(crate::dialogs::new_doc::templates_dir(), Place::Templates.default_dir().unwrap());
    // the folder that is gone kept its setting all along, and is used once it is back
    assert_eq!(locations::chosen(&h.state().settings, Place::Symbols), Some(gone.clone()));
    std::fs::create_dir_all(&gone).unwrap();
    locations::forget_checks();
    assert_eq!(crate::dialogs::object::symbols_dir(), gone);
    // moving Documents starts Open, Save and Export there
    h.state_mut().settings.last_dir = Some(root.join("elsewhere"));
    open_file_locations(&mut h);
    crate::dialogs::options::move_location(h.state_mut(), Place::Documents, &templates);
    steps(&mut h, 2);
    assert_eq!(h.state().open_dir(), root.join("elsewhere"), "not before OK");
    click_label(&mut h, "OK");
    assert_eq!((h.state().open_dir(), h.state().settings.last_export_dir.clone()), (templates.clone(), None));
    // and so do Open and Import when no folder was used yet
    h.state_mut().settings.last_dir = None;
    assert_eq!(h.state().open_dir(), templates);
    // the longest names and sentences
    h.state_mut().settings.language = "de-DE".into();
    h.state_mut().settings.file_locations.push(("Print Styles".into(), root.join("weg").display().to_string()));
    h.state_mut().settings.sync_folder = Some(root.join("weg2"));
    open_file_locations(&mut h);
    save(&mut h, "bars_file_locations_de");
    h.state_mut().settings.language = "en-US".into();
    h.step();
    let _ = std::fs::remove_dir_all(&root);
}

/// Settings that can't be written: one message, with the file and the reason, and the window stays
/// open to show it. Closing it again closes the program.
#[test]
#[ignore]
fn visual_settings_that_cant_be_saved() {
    let root = temp_dir("readonly");
    std::fs::write(root.join("AnyVector"), b"a file where the folder should be").unwrap();
    let file = root.join("AnyVector").join("settings.json");
    let mut h = harness();
    crate::settings::TEST_FILE.with(|f| *f.borrow_mut() = Some(file.clone()));
    open_file_locations(&mut h);
    crate::dialogs::options::move_location(h.state_mut(), Place::Templates, &root);
    click_label(&mut h, "OK");
    let (_, text) = h.state().dialogs.message_box.clone().expect("the user is told");
    assert!(text.contains(&file.display().to_string()), "{text}");
    save(&mut h, "bars_settings_not_saved");
    click_label(&mut h, "OK");
    assert!(h.state().dialogs.message_box.is_none());
    // the change works until the program closes
    assert_eq!(crate::dialogs::new_doc::templates_dir(), root);
    // told once: the next failures are silent, and closing closes
    open_file_locations(&mut h);
    click_label(&mut h, "OK");
    assert!(h.state().dialogs.message_box.is_none(), "told only once");
    let close = |h: &mut Harness<'_, AnyVectorApp>| {
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        h.step();
        let cancelled = h.output().viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::CancelClose);
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.clear();
        h.step();
        !cancelled
    };
    assert!(close(&mut h), "nothing new to say");
    // a failure first met on closing: the window stays to say it, then closes
    let good = root.join("settings.json");
    crate::settings::TEST_FILE.with(|f| *f.borrow_mut() = Some(good.clone()));
    h.state().settings.save();
    assert!(good.exists());
    crate::settings::TEST_FILE.with(|f| *f.borrow_mut() = Some(file.clone()));
    assert!(!close(&mut h), "the window waits");
    assert!(h.state().dialogs.message_box.is_some());
    h.state_mut().dialogs.message_box = None;
    assert!(close(&mut h));
    // the same with File ▸ Exit
    crate::settings::TEST_FILE.with(|f| *f.borrow_mut() = Some(good));
    h.state().settings.save();
    crate::settings::TEST_FILE.with(|f| *f.borrow_mut() = Some(file));
    h.state_mut().quit_requested = true;
    steps(&mut h, 2);
    assert!(!h.state().allow_close && h.state().dialogs.message_box.is_some());
    h.state_mut().dialogs.message_box = None;
    h.state_mut().quit_requested = true;
    steps(&mut h, 2);
    assert!(h.state().allow_close);
    crate::settings::TEST_FILE.with(|f| *f.borrow_mut() = None);
    let _ = std::fs::remove_dir_all(&root);
}

/// Saves a one-page drawing of a width as a template.
fn write_template(p: &Path, width: f64) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let mut doc = vector_core::Document::new(width, 300.0);
    let id = doc.new_id();
    let mut st = Style::default();
    st.fill = Fill::Solid(Color::rgb(0x1e, 0x90, 0xff));
    doc.pages[0].layers[0].objects.push(Object::new(id, ObjKind::Rect(RectShape { w: width / 2.0, h: 100.0, radii: [0.0; 4], corner: CornerType::Round }), Affine::translate((40.0, 60.0)), st));
    vector_io::cdr::save(&doc, p, &Default::default()).unwrap();
}

/// The Templates folder of File Locations is the one New from Template lists, and only that one.
#[test]
#[ignore]
fn visual_templates_folder() {
    let root = temp_dir("templates");
    write_template(&root.join("Poster.cdrt"), 500.0);
    write_template(&root.join("certificates").join("Diploma.cdt"), 700.0);
    std::fs::write(root.join("notes.txt"), "not a template").unwrap();
    let mut h = harness();
    h.state_mut().settings.file_locations = vec![("Templates".into(), root.display().to_string())];
    run_cmd(&mut h, Cmd::NewFromTemplate);
    steps(&mut h, 3);
    let own: Vec<(String, String)> = h.state().dialogs.new_doc.as_ref().unwrap().templates.as_ref().unwrap().iter().filter(|t| t.path.starts_with(&root)).map(|t| (t.name.clone(), t.category.clone())).collect();
    assert_eq!(own, vec![("Diploma".to_string(), "Certificates".to_string()), ("Poster".to_string(), "Other".to_string())]);
    save(&mut h, "bars_templates_folder");
    let _ = std::fs::remove_dir_all(&root);
}

// ---------------------------------------------------------------------------- narrow windows (#182)

use crate::customize::{drawn_area, drawn_items, items_of};
use crate::overflow::{drawn_flyout, drawn_more};
use crate::tools::ToolId;
use std::collections::BTreeSet;

/// A window of this size in points, with the bars as they come (whatever the settings of this PC).
fn bars_window<'a>(w: f32, h: f32, ppp: f32) -> Harness<'a, AnyVectorApp> {
    let mut h = Harness::builder().with_accessibility_check(false).with_size(egui::vec2(w, h)).with_pixels_per_point(ppp).wgpu_setup(test_wgpu()).build_eframe(|cc| {
        let mut app = AnyVectorApp::new(cc);
        app.splash = None;
        app.pending.clear();
        let s = &mut app.settings;
        s.language = "en-US".into();
        s.button_size = crate::settings::ButtonSize::Small;
        s.bar_layouts.clear();
        s.toolbox_items.clear();
        s.extra_toolbars.clear();
        (s.show_menu_bar, s.show_standard, s.show_property_bar, s.show_toolbox, s.show_status_bar) = (true, true, true, true, true);
        app
    });
    // (a graphics card says how large a picture can be; without that a drawing 2200 points wide is too large)
    h.input_mut().max_texture_side = Some(8192);
    h.state_mut().new_default_document();
    h.state_mut().dialogs.new_doc = None;
    steps(&mut h, 3);
    h
}

fn escape(h: &mut Harness<'_, AnyVectorApp>) {
    h.key_press(egui::Key::Escape);
    steps(h, 2);
}

/// The bars that open a "»": where they are docked and their key.
fn standard_key() -> &'static str {
    crate::ui::bar(crate::cmdbar::toolbar_bar(crate::app::Toolbar::Standard).unwrap()).unwrap().id
}

fn propbar_key(h: &Harness<'_, AnyVectorApp>) -> &'static str {
    crate::ui::bar(crate::propbar::bar_for(h.state()).unwrap()).unwrap().id
}

fn toolbox_key() -> &'static str {
    crate::ui::bar_named("Toolbox").unwrap().1.id
}

/// The items of a bar that are drawn, on the bar or in its flyout, without the separators. The
/// shaping toggles, which follow the items of the Multiple Objects bar, count as two more.
fn shown(h: &Harness<'_, AnyVectorApp>, key: &str) -> Vec<(usize, egui::Rect)> {
    let items = items_of(&h.state().settings, key);
    let mut v: Vec<_> = drawn_items(&h.ctx, key).into_iter().filter(|(i, _)| items[*i].kind != crate::ui::Kind::Separator).collect();
    if key.starts_with(crate::propbar::SHAPING_BAR) {
        for (k, label) in ["Leave original source object", "Leave original target object"].into_iter().enumerate() {
            v.extend(h.query_all_by_label(label).map(|n| (1000 + k, n.rect())));
        }
    }
    v
}

fn places(items: &[(usize, egui::Rect)]) -> BTreeSet<usize> {
    items.iter().map(|i| i.0).collect()
}

/// Every item of the bar at `place` is on the bar, whole, or in the flyout of its "»"; `full` are
/// its items in a window wide enough. Leaves the flyout closed; returns how many are hidden.
fn every_item_is_reachable(h: &mut Harness<'_, AnyVectorApp>, place: &'static str, key: &str, full: &BTreeSet<usize>, what: &str) -> usize {
    let window = h.ctx.content_rect();
    let area = drawn_area(&h.ctx, key).unwrap_or_else(|| panic!("{what}: no bar"));
    // (large buttons are higher than the standard toolbar's row)
    let whole = |r: &egui::Rect| window.contains_rect(*r) && r.left() > area.left() - 0.6 && r.right() < area.right() + 0.6;
    let on_bar = shown(h, key);
    for (i, r) in &on_bar {
        assert!(whole(r), "{what}: item {i} at {r:?} is cut by {area:?}");
    }
    let hidden: BTreeSet<usize> = full.difference(&places(&on_bar)).copied().collect();
    let Some(more) = drawn_more(&h.ctx, place) else {
        assert!(hidden.is_empty(), "{what}: {hidden:?} can't be reached");
        return 0;
    };
    assert!(!hidden.is_empty(), "{what}: a \"»\" with nothing behind it");
    assert!(whole(&more), "{what}: the \"»\" at {more:?}");
    assert!(on_bar.iter().all(|(_, r)| !r.shrink(0.5).intersects(more)), "{what}: the \"»\" covers an item");
    click(h, more.center());
    steps(h, 2);
    let flyout = drawn_flyout(&h.ctx, place).unwrap_or_else(|| panic!("{what}: the \"»\" opens nothing"));
    assert!(window.expand(1.0).contains_rect(flyout), "{what}: the flyout {flyout:?} leaves the window {window:?}");
    let all = shown(h, key);
    assert_eq!(all.len(), full.len(), "{what}: an item is drawn twice or not at all");
    assert_eq!(&places(&all), full, "{what}");
    // the flyout is as high as its rows, or as the window lets it be: then it scrolls
    let room = if place == "toolbox" { window.height() } else { window.bottom() - more.bottom() };
    for (i, r) in all.iter().filter(|i| hidden.contains(&i.0)) {
        assert!(flyout.x_range().contains(r.left()) && flyout.x_range().contains(r.right()), "{what}: item {i} at {r:?} is cut by the flyout {flyout:?}");
        assert!(flyout.contains_rect(*r) || flyout.height() > room - 30.0, "{what}: item {i} at {r:?} is below the flyout {flyout:?}, {room} high at most");
    }
    escape(h);
    assert!(drawn_flyout(&h.ctx, place).is_none(), "{what}: Escape closes the flyout");
    hidden.len()
}

/// The "+" of Quick Customize after the property bar (the icon of the button), whole in the window.
fn propbar_plus(h: &Harness<'_, AnyVectorApp>, what: &str) -> egui::Rect {
    let r = h.query_all_by_label("Quick Customize").map(|n| n.rect()).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap_or_else(|| panic!("{what}: no +"));
    let icon = r.shrink(5.0);
    assert!(h.ctx.content_rect().contains_rect(icon) && icon.top() < 130.0, "{what}: the + at {icon:?}");
    icon
}

/// One object of each kind the Pick tool has a bar for.
fn one_of_each(h: &mut Harness<'_, AnyVectorApp>) -> Vec<(&'static str, vector_core::ObjId)> {
    use vector_core::object::{ConnectorEnd, ConnectorKind, ConnectorObj, DimensionKind, DimensionObj, TableObj};
    use vector_core::text::{CharFormat, TextObj};
    let rect = |w: f64| ObjKind::Rect(RectShape { w, h: w / 2.0, radii: [0.0; 4], corner: CornerType::Round });
    let ellipse = || ObjKind::Ellipse(EllipseShape { w: 60.0, h: 60.0, kind: EllipseKind::Ellipse, start: 90.0, end: 90.0, clockwise: false });
    let polygon = |kind| ObjKind::Polygon(PolygonShape { w: 80.0, h: 80.0, sides: 5, kind, sharpness: 0.0, nodes: Default::default() });
    let end = |x: f64| ConnectorEnd { point: Point::new(x, 500.0), attached: None, dir: None };
    let dim = |kind| ObjKind::Dimension(DimensionObj { kind, points: vec![Point::new(40.0, 600.0), Point::new(200.0, 600.0), Point::new(120.0, 640.0)], precision: 2, show_units: true, font_size: 10.0, ..Default::default() });
    let d = h.state_mut().doc_mut().unwrap();
    let inner = Object::new(d.doc.new_id(), rect(30.0), Affine::IDENTITY, Style::default());
    let frame = Object::new(d.doc.new_id(), ellipse(), Affine::IDENTITY, Style::default());
    let line = {
        let mut p = kurbo::BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((80.0, 40.0));
        p
    };
    let kinds: Vec<(&'static str, ObjKind)> = vec![
        ("rectangle", rect(100.0)),
        ("ellipse", ellipse()),
        ("polygon", polygon(PolygonKind::Polygon)),
        ("star", polygon(PolygonKind::Star)),
        ("curve", ObjKind::Path(vector_core::path::NodePath::from_bez(&line))),
        ("artistic text", ObjKind::Text(TextObj::artistic("Text", CharFormat::default()))),
        ("paragraph text", ObjKind::Text(TextObj::paragraph("Text", 100.0, 60.0, CharFormat::default()))),
        ("table", ObjKind::Table(TableObj::new(3, 3, 120.0, 90.0))),
        ("group", ObjKind::Group(vec![inner.clone()])),
        ("PowerClip", ObjKind::PowerClip { frame: Box::new(frame), contents: vec![inner] }),
        ("dimension", dim(DimensionKind::Parallel)),
        ("callout", dim(DimensionKind::Callout)),
        ("connector", ObjKind::Connector(ConnectorObj { kind: ConnectorKind::Straight, start: end(260.0), end: end(400.0), corner_radius: 0.0 })),
    ];
    let mut ids = vec![];
    let mut objs = vec![];
    for (i, (name, kind)) in kinds.into_iter().enumerate() {
        let o = Object::new(d.doc.new_id(), kind, Affine::translate((40.0 + 120.0 * (i % 5) as f64, 40.0 + 110.0 * (i / 5) as f64)), Style::default());
        ids.push((name, o.id));
        objs.push(o);
    }
    d.add_objects("test", objs);
    ids
}

/// Shows each property bar once: the Pick tool's by what is selected, then every other tool's.
fn every_property_bar(h: &mut Harness<'_, AnyVectorApp>, ids: &[(&'static str, vector_core::ObjId)], mut f: impl FnMut(&mut Harness<'_, AnyVectorApp>, &str)) {
    use ToolId::*;
    let of = |name: &str| vec![ids.iter().find(|i| i.0 == name).unwrap().1];
    let mut cases: Vec<(String, ToolId, Vec<vector_core::ObjId>)> = vec![("nothing selected".into(), Pick, vec![]), ("two objects".into(), Pick, vec![ids[0].1, ids[1].1])];
    cases.extend(ids.iter().map(|(n, id)| (n.to_string(), Pick, vec![*id])));
    for t in [
        FreehandPick, FreeTransform, Shape, Smooth, Smear, Twirl, AttractRepel, Smudge, Roughen, Crop, Knife, VirtualDelete, Eraser, Zoom, Freehand, TwoPointLine, Pen, Polyline, ThreePointCurve, PainterlyBrush, ArtisticMedia, LiveSketch, SmartDrawing, Rectangle, Rect3, Ellipse, Ellipse3, Polygon,
        Star, Spiral, CommonShapes, GraphPaper, Text, Table, ParallelDim, SegmentDim, Callout, StraightConnector, EditAnchor, DropShadow, InnerShadow, Contour, Blend, Distort, Envelope, Extrude, BlockShadow, Transparency, ColorEyedropper, AttributesEyedropper, InteractiveFill, SmartFill, MeshFill, VariableOutline, Impact,
    ] {
        cases.push((format!("{t:?}"), t, of("rectangle")));
    }
    let mut seen = BTreeSet::new();
    for (name, tool, sel) in cases {
        h.state_mut().doc_mut().unwrap().selection = sel.clone();
        h.state_mut().set_tool(tool);
        h.state_mut().doc_mut().unwrap().selection = sel;
        steps(h, 2);
        if seen.insert(propbar_key(h)) {
            f(h, &name);
        }
    }
    h.state_mut().set_tool(Pick);
    h.state_mut().doc_mut().unwrap().selection.clear();
    steps(h, 2);
}

/// Every item of the standard toolbar, of a few property bars and of the toolbox is reachable at
/// every width and height of the window, and so is the "+" of Quick Customize.
#[test]
fn bar_items_are_reachable_in_a_narrow_window() {
    let mut h = bars_window(2040.0, 1300.0, 1.0);
    let ids = one_of_each(&mut h);
    let (standard, toolbox) = (standard_key(), toolbox_key());
    let (all_standard, all_tools) = (places(&shown(&h, standard)), places(&shown(&h, toolbox)));
    assert!(all_standard.len() > 15 && all_tools.len() > 15);
    let sel = [vec![], vec![ids[0].1], vec![ids[0].1, ids[1].1]];
    let mut full = vec![];
    for s in &sel {
        h.state_mut().doc_mut().unwrap().selection = s.clone();
        steps(&mut h, 2);
        assert!(drawn_more(&h.ctx, "propbar").is_none() && drawn_more(&h.ctx, "standard").is_none() && drawn_more(&h.ctx, "toolbox").is_none());
        full.push(places(&shown(&h, propbar_key(&h))));
    }
    // (width, height): the sizes of the report's video, the first size of the window and the least
    let mut hidden = vec![];
    for (w, hh) in [(1920.0, 1080.0), (1400.0, 860.0), (1020.0, 700.0), (948.0, 600.0), (825.0, 500.0), (480.0, 320.0), (240.0, 160.0)] {
        h.set_size(egui::vec2(w, hh));
        steps(&mut h, 3);
        hidden.push([
            every_item_is_reachable(&mut h, "standard", standard, &all_standard, &format!("standard toolbar, {w}")),
            every_item_is_reachable(&mut h, "toolbox", toolbox, &all_tools, &format!("toolbox, {hh}")),
        ]);
        for (s, full) in sel.iter().zip(&full) {
            h.state_mut().doc_mut().unwrap().selection = s.clone();
            steps(&mut h, 2);
            let what = format!("property bar, {} selected, {w}", s.len());
            let key = propbar_key(&h);
            let n = every_item_is_reachable(&mut h, "propbar", key, full, &what);
            assert_eq!(n == 0, w >= 1900.0 || w == 1400.0 && s.len() != 1, "{what}: {n} hidden");
            propbar_plus(&h, &what);
        }
    }
    // the narrower the window the more is behind the "»", and nothing in a large window
    assert_eq!(hidden[0], [0, 0]);
    assert!(hidden.windows(2).all(|p| p[0][0] <= p[1][0] && p[0][1] <= p[1][1]), "{hidden:?}");
    assert!(hidden[3][0] > 0 && hidden[5][1] > 0);
    // wide again: every item is back on its bar
    h.set_size(egui::vec2(2040.0, 1300.0));
    steps(&mut h, 3);
    assert!(["standard", "propbar", "toolbox"].iter().all(|p| drawn_more(&h.ctx, p).is_none()));
    assert_eq!((places(&shown(&h, standard)), places(&shown(&h, toolbox))), (all_standard.clone(), all_tools));
    // with larger buttons (Options ▸ Customization ▸ Command Bars) less fits
    h.set_size(egui::vec2(1020.0, 700.0));
    h.state_mut().doc_mut().unwrap().selection = sel[1].clone();
    let mut hidden = vec![];
    for size in [crate::settings::ButtonSize::Small, crate::settings::ButtonSize::Large] {
        h.state_mut().settings.button_size = size;
        steps(&mut h, 3);
        let key = propbar_key(&h);
        hidden.push([every_item_is_reachable(&mut h, "standard", standard, &all_standard, "standard toolbar"), every_item_is_reachable(&mut h, "propbar", key, &full[1], "property bar")]);
    }
    assert!(hidden[0][0] < hidden[1][0] && hidden[0][1] < hidden[1][1], "{hidden:?}");
}

/// The "»" comes with the first item that doesn't fit and goes when all fit again, the same
/// whether the window gets smaller or larger.
#[test]
fn the_more_button_comes_and_goes_with_the_size_of_the_window() {
    let mut h = bars_window(1600.0, 1100.0, 1.0);
    let id = one_of_each(&mut h)[0].1;
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    steps(&mut h, 2);
    let bars = [("standard", standard_key()), ("propbar", propbar_key(&h)), ("toolbox", toolbox_key())];
    let mut at = |i: i32| {
        h.set_size(egui::vec2(1600.0 - 28.0 * i as f32, 1100.0 - 20.0 * i as f32));
        steps(&mut h, 2);
        bars.map(|(place, key)| (shown(&h, key).len(), drawn_more(&h.ctx, place).is_some()))
    };
    let smaller: Vec<_> = (0..=36).map(&mut at).collect();
    let mut larger: Vec<_> = (0..=36).rev().map(&mut at).collect();
    larger.reverse();
    assert_eq!(smaller, larger);
    for (b, (place, _)) in bars.iter().enumerate() {
        let all = smaller[0][b].0;
        assert!(smaller.windows(2).all(|p| p[1][b].0 <= p[0][b].0), "{place}: {smaller:?}");
        assert!(smaller.iter().all(|s| s[b].1 == (s[b].0 < all)), "{place}: {smaller:?}");
        assert!(smaller[36][b].1, "{place}");
    }
}

/// Opens what is behind the "»" of the bar at `place`.
fn open_more(h: &mut Harness<'_, AnyVectorApp>, place: &'static str) {
    let more = drawn_more(&h.ctx, place).unwrap_or_else(|| panic!("no \"»\" at {place}"));
    click(h, more.center());
    steps(h, 2);
    assert!(is_open(h, place), "the \"»\" at {place} opens nothing");
}

fn is_open(h: &Harness<'_, AnyVectorApp>, place: &'static str) -> bool {
    drawn_flyout(&h.ctx, place).is_some()
}

/// The ids of the items of a bar that are drawn, on it or in its flyout.
fn drawn_ids(h: &Harness<'_, AnyVectorApp>, key: &str) -> BTreeSet<&'static str> {
    let items = items_of(&h.state().settings, key);
    places(&shown(h, key)).into_iter().filter_map(|i| items.get(i)).map(|i| i.id).collect()
}

/// Where the item with this id is drawn.
fn item_rect(h: &Harness<'_, AnyVectorApp>, key: &str, id: &str) -> egui::Rect {
    let items = items_of(&h.state().settings, key);
    drawn_items(&h.ctx, key).into_iter().find(|(i, _)| items[*i].id.starts_with(id)).unwrap_or_else(|| panic!("{id} isn't drawn")).1
}

/// The first text field in `area`: its place and its text.
fn field_in(h: &Harness<'_, AnyVectorApp>, area: egui::Rect) -> (egui::Rect, String) {
    let fields = h.query_all_by_role(egui::accesskit::Role::TextInput);
    fields.map(|n| (n.rect(), n.value().unwrap_or_default())).find(|(r, _)| area.contains(r.center())).expect("no field")
}

/// Types over the text of a field, and stays in it.
fn type_over(h: &mut Harness<'_, AnyVectorApp>, field: egui::Rect, text: &str) {
    click(h, field.center());
    h.input_mut().events.push(egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND });
    h.step();
    type_letters(h, text);
    h.step();
}

fn enter(h: &mut Harness<'_, AnyVectorApp>) {
    h.key_press(egui::Key::Enter);
    steps(h, 3);
}

fn object(h: &Harness<'_, AnyVectorApp>, id: vector_core::ObjId) -> Object {
    h.state().doc().unwrap().doc.find(id).unwrap().clone()
}

/// The first corner radius of a rectangle.
fn radius(h: &Harness<'_, AnyVectorApp>, id: vector_core::ObjId) -> f64 {
    match object(h, id).kind {
        ObjKind::Rect(r) => r.radii[0],
        _ => f64::NAN,
    }
}

/// Items of the rectangle's property bar.
const POSITION: &str = "a41164ff";
const SIZE: &str = "325d7c86";
const CORNERS: &str = "11a5ff09";
const OUTLINE: &str = "97e5c8b9";
const MIRROR: &str = "e6644135";
/// Items of the property bar of a text.
const FONT: &str = "586a5b77";
const FONT_SIZE: &str = "4ecf9fb2";

/// What is behind the "»" works there as on the bar: fields, lists and buttons. A value or a list
/// leaves the flyout open; a command, a press outside, its "»" and Escape close it.
#[test]
fn everything_in_a_flyout_works() {
    let mut h = bars_window(480.0, 480.0, 1.0);
    let id = one_of_each(&mut h)[0].1;
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    steps(&mut h, 2);
    let key = propbar_key(&h);
    open_more(&mut h, "propbar");
    // a field: Enter applies the value
    let field = field_in(&h, item_rect(&h, key, CORNERS)).0;
    type_over(&mut h, field, "0.1");
    assert_eq!(radius(&h, id), 0.0);
    enter(&mut h);
    assert!((radius(&h, id) - 7.2).abs() < 1e-6, "{}", radius(&h, id));
    assert!(is_open(&h, "propbar"), "a value leaves the flyout open");
    // Escape gives up what was typed, as on the bar; the next one closes the flyout. Neither does
    // anything else
    type_over(&mut h, field, "0.2");
    escape(&mut h);
    assert!(is_open(&h, "propbar") && (radius(&h, id) - 7.2).abs() < 1e-6, "{}", radius(&h, id));
    escape(&mut h);
    assert!(!is_open(&h, "propbar"));
    assert_eq!((selection(&h), h.state().tool), (vec![id], ToolId::Pick));
    // a list opens over the flyout, and what is picked there applies
    open_more(&mut h, "propbar");
    assert!(object(&h, id).style.outline.width > 0.0);
    let list = item_rect(&h, key, OUTLINE);
    click(&mut h, list.center());
    steps(&mut h, 2);
    assert!(egui::Popup::is_any_open(&h.ctx), "the list opens");
    click_label(&mut h, "Hairline");
    assert_eq!(object(&h, id).style.outline.width, 0.0);
    assert!(is_open(&h, "propbar") && !egui::Popup::is_any_open(&h.ctx), "only the list closes");
    // Escape closes the list first
    click(&mut h, list.center());
    steps(&mut h, 2);
    escape(&mut h);
    assert!(is_open(&h, "propbar") && !egui::Popup::is_any_open(&h.ctx), "Escape closes the list first");
    // a button does what it does on the bar, and closes the flyout
    let before = object(&h, id).transform;
    let mirror = item_rect(&h, key, MIRROR);
    click(&mut h, mirror.center());
    steps(&mut h, 2);
    assert_ne!(object(&h, id).transform, before, "mirrored");
    assert!(!is_open(&h, "propbar"), "a command closes the flyout");
    // so do a press outside, the "»" itself and the "»" of another bar
    open_more(&mut h, "propbar");
    click(&mut h, egui::pos2(60.0, 468.0));
    steps(&mut h, 2);
    assert!(!is_open(&h, "propbar"), "a press outside closes the flyout");
    open_more(&mut h, "propbar");
    let more = drawn_more(&h.ctx, "propbar").unwrap();
    click(&mut h, more.center());
    steps(&mut h, 2);
    assert!(!is_open(&h, "propbar"), "its \"»\" closes the flyout");
    open_more(&mut h, "propbar");
    open_more(&mut h, "standard");
    assert!(!is_open(&h, "propbar"), "one flyout at a time");
    // a menu opens over the flyout; what is chosen there closes both
    click_label(&mut h, "Options");
    assert!(egui::Popup::is_any_open(&h.ctx) && is_open(&h, "standard"));
    click_label(&mut h, "Global...");
    assert_eq!((h.state().dialogs.options.open, is_open(&h, "standard")), (true, false));
}

/// A click elsewhere keeps what was typed in a field, as Enter does: on the bar, in the flyout and in a dialog.
#[test]
fn a_click_elsewhere_keeps_what_was_typed() {
    let mut h = bars_window(2000.0, 600.0, 1.0);
    let id = one_of_each(&mut h)[0].1;
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    steps(&mut h, 2);
    let key = propbar_key(&h);
    let field = field_in(&h, item_rect(&h, key, CORNERS)).0;
    type_over(&mut h, field, "0.1");
    click(&mut h, egui::pos2(1980.0, field.center().y));
    assert!((radius(&h, id) - 7.2).abs() < 1e-6, "{}", radius(&h, id));
    h.set_size(egui::vec2(480.0, 480.0));
    steps(&mut h, 3);
    open_more(&mut h, "propbar");
    let field = field_in(&h, item_rect(&h, key, CORNERS)).0;
    type_over(&mut h, field, "0.2");
    let flyout = drawn_flyout(&h.ctx, "propbar").unwrap();
    assert!(flyout.contains(field.center()));
    click(&mut h, flyout.left_top() + egui::vec2(2.0, 2.0));
    assert!((radius(&h, id) - 14.4).abs() < 1e-6 && is_open(&h, "propbar"), "{}", radius(&h, id));
    // a click that closes the flyout: on its "»", on the one of another bar and on the status bar
    let more = drawn_more(&h.ctx, "propbar").unwrap();
    let other = drawn_more(&h.ctx, "standard").unwrap();
    for (typed, at) in [("0.3", more.center()), ("0.35", other.center()), ("0.4", egui::pos2(300.0, 465.0))] {
        if !is_open(&h, "propbar") {
            open_more(&mut h, "propbar");
        }
        let field = field_in(&h, item_rect(&h, key, CORNERS)).0;
        type_over(&mut h, field, typed);
        click(&mut h, at);
        steps(&mut h, 2);
        let want = typed.parse::<f64>().unwrap() * 72.0;
        assert!((radius(&h, id) - want).abs() < 1e-6 && !is_open(&h, "propbar"), "{typed}: {}", radius(&h, id));
    }
    // a dialog that a key opens closes it too
    open_more(&mut h, "propbar");
    let field = field_in(&h, item_rect(&h, key, CORNERS)).0;
    type_over(&mut h, field, "0.45");
    h.key_press(egui::Key::F12);
    steps(&mut h, 4);
    assert!(h.state().dialogs.outline_pen.is_some() && !is_open(&h, "propbar"));
    assert!((radius(&h, id) - 32.4).abs() < 1e-6, "{}", radius(&h, id));
    escape(&mut h);
    assert!(h.state().dialogs.outline_pen.is_none());
    // dragging something elsewhere is no click: the field goes on, and the flyout stays
    open_more(&mut h, "propbar");
    let field = field_in(&h, item_rect(&h, key, CORNERS)).0;
    type_over(&mut h, field, "0.5");
    drag_with(&mut h, more.center() + egui::vec2(0.0, -40.0), more.center() + egui::vec2(-60.0, -40.0), egui::Modifiers::NONE);
    steps(&mut h, 2);
    assert_eq!((is_open(&h, "propbar"), field_in(&h, item_rect(&h, key, CORNERS)).1), (true, "0.5".into()));
    enter(&mut h);
    assert!(is_open(&h, "propbar"));
    escape(&mut h);
    assert!((radius(&h, id) - 36.0).abs() < 1e-6 && !is_open(&h, "propbar"), "{}", radius(&h, id));
    h.set_size(egui::vec2(1200.0, 900.0));
    run_cmd(&mut h, Cmd::New);
    steps(&mut h, 3);
    let width = |h: &Harness<'_, AnyVectorApp>| h.state().dialogs.new_doc.as_ref().unwrap().width;
    let before = width(&h);
    let field = h.ctx.viewport(|v| v.prev_pass.widgets.get(egui::Id::unique("nd_w")).unwrap().rect);
    type_over(&mut h, field, "50 mm");
    assert_eq!(width(&h), before);
    click(&mut h, field.center() - egui::vec2(0.0, field.height() * 3.0));
    steps(&mut h, 2);
    // (as it was typed: the field shows it rounded)
    assert!((width(&h) - 50.0 * 72.0 / 25.4).abs() < 1e-9, "{}", width(&h));
}

/// A command brings an empty drawing to the front (Ctrl+N, a file that is read by now) while something is typed in a
/// field: in none of the fields of the property bars does the program trip over the value that is gone.
#[test]
fn a_field_outlives_the_object_it_belongs_to() {
    let mut h = bars_window(2200.0, 900.0, 1.0);
    h.state_mut().settings.show_new_doc_dialog = false;
    let ids = one_of_each(&mut h);
    let mut seen = BTreeSet::new();
    let mut tried = 0;
    every_property_bar(&mut h, &ids, |h, name| {
        let key = propbar_key(h);
        let items = items_of(&h.state().settings, key);
        for (i, area) in drawn_items(&h.ctx, key) {
            if !seen.insert(items[i].id) {
                continue;
            }
            let fields: Vec<egui::Rect> = h.query_all_by_role(egui::accesskit::Role::TextInput).filter(|n| !n.accesskit_node().is_disabled()).map(|n| n.rect()).filter(|r| area.contains(r.center())).collect();
            for field in fields {
                type_over(h, field, "45");
                run_cmd(h, Cmd::New);
                steps(h, 3);
                assert_eq!((h.state().docs.len(), h.state().active), (2, Some(1)), "{name}: {} at {field:?}", items[i].text);
                escape(h);
                h.state_mut().close_doc_now(1);
                steps(h, 2);
                tried += 1;
            }
        }
    });
    assert!(tried > 40, "{tried} fields");
}

/// What was typed counts too when another field takes the keyboard at once: with a click into it, with Shift+Tab, and
/// the font list. A field that was only passed through goes with its value, and leaving it changes nothing.
#[test]
fn what_was_typed_counts_when_another_field_takes_the_keyboard() {
    let mut h = bars_window(2000.0, 900.0, 1.0);
    let ids = one_of_each(&mut h);
    let id = ids[0].1;
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    h.state_mut().ts.lock_ratio = true;
    steps(&mut h, 3);
    let key = propbar_key(&h);
    let (upper, lower) = item_rect(&h, key, SIZE).split_top_bottom_at_fraction(0.5);
    let [width, height] = [upper, lower].map(|r| field_in(&h, r).0);
    let size = |h: &Harness<'_, AnyVectorApp>| {
        let b = object(h, id).bounds();
        (b.width(), b.height())
    };
    let is = |h: &Harness<'_, AnyVectorApp>, w: f64| {
        let s = size(h);
        assert!((s.0 - w).abs() < 1e-6 && (s.1 - w / 2.0).abs() < 1e-6, "{s:?}, not {w} wide");
    };
    is(&h, 100.0);
    let undo = |h: &Harness<'_, AnyVectorApp>| h.state().doc().unwrap().history.undo.len();
    let before = undo(&h);
    type_over(&mut h, width, "3");
    click(&mut h, height.center());
    steps(&mut h, 2);
    is(&h, 216.0);
    // the height went with the width, and stays when its field is left
    let shows = field_in(&h, lower).1;
    click(&mut h, egui::pos2(1980.0, height.center().y));
    steps(&mut h, 2);
    is(&h, 216.0);
    assert_eq!((field_in(&h, lower).1, undo(&h)), (shows, before + 1));
    // back with the keyboard: the new width is selected as a whole, so typing replaces it
    type_over(&mut h, height, "6.1725");
    key_tap(&mut h, egui::Key::Tab, Some(egui::Key::Tab), egui::Modifiers::SHIFT);
    steps(&mut h, 3);
    is(&h, 12.345 * 72.0);
    assert!(field_in(&h, upper).1.starts_with("12.345"));
    type_letters(&mut h, "2");
    enter(&mut h);
    is(&h, 144.0);
    assert_eq!(undo(&h), before + 3);

    // the font list has a box to type in too, and its arrow puts the keyboard there
    let text = ids.iter().find(|i| i.0 == "artistic text").unwrap().1;
    h.state_mut().doc_mut().unwrap().selection = vec![text];
    steps(&mut h, 3);
    let key = propbar_key(&h);
    let (fonts, field) = (item_rect(&h, key, FONT), field_in(&h, item_rect(&h, key, FONT_SIZE)).0);
    for (typed, at) in [("30", fonts.left_center() + egui::vec2(20.0, 0.0)), ("31", fonts.right_center() - egui::vec2(8.0, 0.0))] {
        type_over(&mut h, field, typed);
        click(&mut h, at);
        steps(&mut h, 2);
        assert!(egui::Popup::is_any_open(&h.ctx), "the font list");
        let ObjKind::Text(t) = object(&h, text).kind else { unreachable!() };
        assert_eq!(t.formats_in(0, 1)[0].size, typed.parse::<f64>().unwrap());
        escape(&mut h);
        assert!(!egui::Popup::is_any_open(&h.ctx));
    }
    // Escape takes it back, also when the press into the next field comes with it
    type_over(&mut h, field, "32");
    let at = fonts.left_center() + egui::vec2(20.0, 0.0);
    key_tap(&mut h, egui::Key::Escape, Some(egui::Key::Escape), egui::Modifiers::NONE);
    move_to(&mut h, at);
    press(&mut h, at, true);
    h.step();
    press(&mut h, at, false);
    steps(&mut h, 3);
    let ObjKind::Text(t) = object(&h, text).kind else { unreachable!() };
    assert_eq!(t.formats_in(0, 1)[0].size, 31.0);
    escape(&mut h);

    run_cmd(&mut h, Cmd::New);
    steps(&mut h, 3);
    let page = |h: &Harness<'_, AnyVectorApp>| h.state().dialogs.new_doc.as_ref().map(|n| (n.width, n.height)).unwrap();
    let (_, high) = page(&h);
    let place = |h: &Harness<'_, AnyVectorApp>, id: &str| h.ctx.viewport(|v| v.prev_pass.widgets.get(egui::Id::unique(id)).unwrap().rect);
    let (width, height) = (place(&h, "nd_w"), place(&h, "nd_h"));
    type_over(&mut h, width, "50 mm");
    click(&mut h, height.center());
    steps(&mut h, 2);
    // a visit to a field that shows a rounded value leaves the value as it is
    for at in [width, height] {
        click(&mut h, at.center());
        steps(&mut h, 2);
        let (w, now) = page(&h);
        assert!((w - 50.0 * 72.0 / 25.4).abs() < 1e-9 && now == high, "{w} by {now}, not {high}");
    }
}

/// Escape in a field of the bar or a docker drops what was typed and does nothing else: the selection stays.
#[test]
fn escape_leaves_only_the_field() {
    let mut h = bars_window(2000.0, 900.0, 1.0);
    h.state_mut().dockers.show(crate::dockers::DockerId::Transform);
    let id = one_of_each(&mut h)[0].1;
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    steps(&mut h, 3);
    let key = propbar_key(&h);
    let docker = egui::Rect::everything_right_of(h.state().doc().unwrap().canvas_rect.right());
    for field in [field_in(&h, item_rect(&h, key, CORNERS)), field_in(&h, docker)] {
        let before = object(&h, id);
        type_over(&mut h, field.0, "0.1");
        escape(&mut h);
        assert_eq!(field_in(&h, field.0).1, field.1);
        assert_eq!((h.state().doc().unwrap().selection.clone(), object(&h, id)), (vec![id], before));
    }
    escape(&mut h);
    assert!(h.state().doc().unwrap().selection.is_empty());
}

/// While a field is edited nothing comes back from the flyout, and the field keeps its place in a
/// window of any width: what was typed isn't lost.
#[test]
fn a_field_being_edited_keeps_its_place() {
    let mut h = bars_window(1000.0, 600.0, 1.0);
    let id = one_of_each(&mut h)[0].1;
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    steps(&mut h, 2);
    let key = propbar_key(&h);
    let width = |h: &mut Harness<'_, AnyVectorApp>, w: f32| {
        h.set_size(egui::vec2(w, 600.0));
        steps(h, 3);
    };
    // on the bar, in a window made wider
    let on_bar = places(&shown(&h, key));
    let field = field_in(&h, item_rect(&h, key, POSITION)).0;
    type_over(&mut h, field, "3");
    width(&mut h, 2000.0);
    assert_eq!(places(&shown(&h, key)), on_bar, "nothing comes back while the position is typed");
    assert_eq!(field_in(&h, item_rect(&h, key, POSITION)).1, "3");
    enter(&mut h);
    let x = object(&h, id).bounds().center().x;
    assert!((x - 216.0).abs() < 1e-6, "{x}");
    let all = places(&shown(&h, key));
    assert!(drawn_more(&h.ctx, "propbar").is_none() && all.len() > on_bar.len(), "then it does");
    // on the bar, in a window made narrower: the field stays, and goes when it is left
    let field = field_in(&h, item_rect(&h, key, CORNERS)).0;
    type_over(&mut h, field, "0.1");
    width(&mut h, 600.0);
    assert_eq!(field_in(&h, item_rect(&h, key, CORNERS)).1, "0.1", "what was typed is still there");
    enter(&mut h);
    assert!((radius(&h, id) - 7.2).abs() < 1e-6, "{}", radius(&h, id));
    assert!(!drawn_ids(&h, key).iter().any(|i| i.starts_with(CORNERS)), "the corners go behind the \"»\"");
    // the same when another field takes the keyboard: one of a docker, drawn after the bar, or the one before it
    h.state_mut().dockers.show(crate::dockers::DockerId::Coordinates);
    for (typed, back) in [("0.15", false), ("0.05", true)] {
        width(&mut h, 2000.0);
        let field = field_in(&h, item_rect(&h, key, CORNERS)).0;
        type_over(&mut h, field, typed);
        width(&mut h, 600.0);
        if back {
            key_tap(&mut h, egui::Key::Tab, Some(egui::Key::Tab), egui::Modifiers::SHIFT);
        } else {
            let other = h.ctx.viewport(|v| v.prev_pass.widgets.get(egui::Id::unique(("co", "x"))).unwrap().rect);
            click(&mut h, other.center());
        }
        steps(&mut h, 3);
        assert!((radius(&h, id) - typed.parse::<f64>().unwrap() * 72.0).abs() < 1e-6, "{typed}: {}", radius(&h, id));
        assert!(!drawn_ids(&h, key).iter().any(|i| i.starts_with(CORNERS)), "{typed}: the corners go behind the \"»\"");
    }
    // Shift+Tab went to a button that has no room either: it stays until it is left
    escape(&mut h);
    // in the flyout
    open_more(&mut h, "propbar");
    let field = field_in(&h, item_rect(&h, key, CORNERS)).0;
    type_over(&mut h, field, "0.2");
    width(&mut h, 2000.0);
    assert!(is_open(&h, "propbar"));
    assert_eq!(field_in(&h, item_rect(&h, key, CORNERS)).1, "0.2");
    enter(&mut h);
    assert!((radius(&h, id) - 14.4).abs() < 1e-6, "{}", radius(&h, id));
    escape(&mut h);
    assert!(!is_open(&h, "propbar") && drawn_more(&h.ctx, "propbar").is_none());
    assert_eq!(places(&shown(&h, key)), all);
}

/// What Quick Customize hides is neither on its bar nor behind the "»"; shown again it is back.
#[test]
fn hidden_items_are_not_behind_the_more_button() {
    let mut h = bars_window(640.0, 400.0, 1.0);
    let id = one_of_each(&mut h)[0].1;
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    steps(&mut h, 2);
    let key = propbar_key(&h);
    // (where, the bar, an item on the bar, one behind its "»")
    for (place, key, on_bar, behind) in [("propbar", key, POSITION, OUTLINE), ("standard", standard_key(), "2d9c749f", "9a7cfe1a")] {
        let ids = |h: &mut Harness<'_, AnyVectorApp>| {
            open_more(h, place);
            let ids = drawn_ids(h, key);
            escape(h);
            ids
        };
        assert!(drawn_ids(&h, key).iter().any(|i| i.starts_with(on_bar)) && !drawn_ids(&h, key).iter().any(|i| i.starts_with(behind)));
        let all = ids(&mut h);
        for item in [on_bar, behind] {
            let id = *all.iter().find(|i| i.starts_with(item)).unwrap_or_else(|| panic!("{item} on {place}"));
            crate::customize::set_shown(&mut h.state_mut().settings, key, id, false);
            steps(&mut h, 2);
            let mut rest = all.clone();
            rest.remove(id);
            assert_eq!(ids(&mut h), rest, "{item} is hidden");
            crate::customize::set_shown(&mut h.state_mut().settings, key, id, true);
            steps(&mut h, 2);
            assert_eq!(ids(&mut h), all, "{item} is back");
        }
    }
    // the toolbox: the Text tool is behind the "»"
    let text = |h: &mut Harness<'_, AnyVectorApp>| {
        open_more(h, "toolbox");
        let n = h.query_all_by_label("Text tool (F8)").count();
        escape(h);
        n
    };
    assert_eq!((h.query_all_by_label("Text tool (F8)").count(), text(&mut h)), (0, 1));
    let tool = crate::tools::tool_item(ToolId::Text).to_string();
    h.state_mut().settings.toolbox_items = vec![(tool, false)];
    steps(&mut h, 2);
    assert_eq!(text(&mut h), 0);
}

/// Alt+drag moves an item out of the flyout onto the bar and back into it, as along a bar (#124).
#[test]
fn items_can_be_dragged_out_of_a_flyout_and_into_it() {
    let mut h = bars_window(948.0, 600.0, 1.0);
    let id = one_of_each(&mut h)[0].1;
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    steps(&mut h, 2);
    let key = propbar_key(&h);
    let before = bar_ids(&h, key);
    open_more(&mut h, "propbar");
    let in_flyout = |h: &Harness<'_, AnyVectorApp>, id: &str| drawn_flyout(&h.ctx, "propbar").is_some_and(|f| f.contains(item_rect(h, key, id).center()));
    assert!(in_flyout(&h, OUTLINE) && !in_flyout(&h, POSITION));
    let (item, field) = (item_rect(&h, key, OUTLINE), item_rect(&h, key, POSITION));
    drag_with(&mut h, item.center(), field.left_center() + egui::vec2(2.0, 0.0), egui::Modifiers::ALT);
    steps(&mut h, 2);
    let moved = bar_ids(&h, key);
    let at = moved.iter().position(|i| i.starts_with(POSITION)).unwrap();
    assert!(moved[at - 1].starts_with(OUTLINE) && moved.len() == before.len(), "{moved:?}");
    assert!((item_rect(&h, key, OUTLINE).center().y - item_rect(&h, key, POSITION).center().y).abs() < 1.0, "it is on the bar now");
    // back, to the end of the flyout
    open_more(&mut h, "propbar");
    let last = *shown(&h, key).last().expect("items");
    assert!(drawn_flyout(&h.ctx, "propbar").unwrap().contains(last.1.center()));
    let item = item_rect(&h, key, OUTLINE);
    drag_with(&mut h, item.center(), last.1.right_center() - egui::vec2(2.0, 0.0), egui::Modifiers::ALT);
    steps(&mut h, 2);
    let back = bar_ids(&h, key);
    assert!(back[last.0].starts_with(OUTLINE) && back.len() == before.len(), "{back:?}");
    open_more(&mut h, "propbar");
    assert!(in_flyout(&h, OUTLINE));
}

/// A tool behind the toolbox's "»" can be chosen there, from its button and from its flyout, and
/// the "+" of Quick Customize is always within reach.
#[test]
fn tools_behind_the_more_button_can_be_chosen() {
    let mut h = bars_window(700.0, 400.0, 1.0);
    open_more(&mut h, "toolbox");
    click_label(&mut h, "Text tool (F8)");
    assert_eq!((h.state().tool, is_open(&h, "toolbox")), (ToolId::Text, false));
    // the corner of a button opens its tools over the flyout
    open_more(&mut h, "toolbox");
    let r = h.get_by_label("Color Eyedropper tool").rect();
    click(&mut h, r.right_bottom() - egui::vec2(4.0, 4.0));
    steps(&mut h, 2);
    assert!(egui::Popup::is_any_open(&h.ctx) && is_open(&h, "toolbox"));
    let tool = h.query_all_by_label_contains("Attributes").last().expect("the other eyedropper").rect();
    click(&mut h, tool.center());
    steps(&mut h, 2);
    assert_eq!((h.state().tool, is_open(&h, "toolbox")), (ToolId::AttributesEyedropper, false));
    // the "+": at the end of the toolbox, in a window without room for it in the flyout
    let plus = |h: &Harness<'_, AnyVectorApp>| h.query_all_by_label("Quick Customize").map(|n| n.rect()).find(|r| r.center().x < 300.0 && r.center().y > 100.0);
    for (hh, in_flyout) in [(1000.0, false), (400.0, false), (170.0, true)] {
        h.set_size(egui::vec2(700.0, hh));
        steps(&mut h, 3);
        assert_eq!(plus(&h).is_none(), in_flyout, "{hh}");
        if in_flyout {
            open_more(&mut h, "toolbox");
        }
        let r = plus(&h).unwrap_or_else(|| panic!("{hh}: no +"));
        assert!(h.ctx.content_rect().contains_rect(r), "{hh}: the + at {r:?}");
        click(&mut h, r.center());
        steps(&mut h, 2);
        assert!(drawn(&h, "Reset toolbar"), "{hh}: Quick Customize opens");
        escape(&mut h);
        escape(&mut h);
    }
}

/// The Project Timer's toolbar is docked like the standard one; the floating toolbars wrap at the
/// window's edge.
#[test]
fn optional_toolbars_fit_the_window() {
    use crate::app::Toolbar;
    let key = |tb| crate::ui::bar(crate::cmdbar::toolbar_bar(tb).unwrap()).unwrap().id;
    let mut h = bars_window(1400.0, 700.0, 1.0);
    let timer = Toolbar::ProjectTimer;
    h.state_mut().settings.extra_toolbars = vec![timer.name().into()];
    steps(&mut h, 3);
    let full = places(&shown(&h, key(timer)));
    assert!(!full.is_empty() && drawn_more(&h.ctx, timer.name()).is_none());
    for w in [480.0, 240.0, 120.0] {
        h.set_size(egui::vec2(w, 700.0));
        steps(&mut h, 3);
        let n = every_item_is_reachable(&mut h, timer.name(), key(timer), &full, &format!("Project Timer, {w}"));
        assert!(n > 0 || w > 150.0, "{w}");
    }
    for w in [1400.0, 480.0] {
        h.set_size(egui::vec2(w, 700.0));
        for tb in Toolbar::EXTRA.into_iter().filter(|t| *t != timer) {
            h.state_mut().settings.extra_toolbars = vec![tb.name().into()];
            steps(&mut h, 4);
            let items = shown(&h, key(tb));
            assert!(!items.is_empty(), "{}", tb.name());
            for (i, r) in &items {
                assert!(h.ctx.content_rect().contains_rect(*r), "{}, {w}: item {i} at {r:?}", tb.name());
            }
            // one straight row where there is room
            let rows: BTreeSet<i32> = items.iter().map(|(_, r)| r.center().y.round() as i32).collect();
            assert!(w < 1400.0 || rows.last().unwrap() - rows.first().unwrap() <= 1, "{}: {rows:?}", tb.name());
        }
    }
}

/// The list fields of the property bar: the id of their item, where they are, their text and
/// whether it is cut.
fn list_fields(h: &mut Harness<'_, AnyVectorApp>) -> Vec<(&'static str, egui::Rect, String, bool)> {
    use crate::propbar::fields::LISTS;
    LISTS.with(|l| l.borrow_mut().clear());
    h.step();
    let key = propbar_key(h);
    let items = items_of(&h.state().settings, key);
    let at = drawn_items(&h.ctx, key);
    let mut lists: Vec<_> = LISTS
        .with(|l| l.take())
        .into_iter()
        .filter_map(|(r, text, cut)| at.iter().find(|(_, i)| i.contains(r.center())).map(|(i, _)| (items[*i].id, r, text, cut)))
        .collect();
    lists.dedup();
    lists
}

/// The entries of the lists that are open, with where they are.
fn entries(h: &Harness<'_, AnyVectorApp>) -> Vec<(String, egui::Rect)> {
    let nodes = h.query_all_by_role(egui::accesskit::Role::Button);
    nodes.filter(|n| n.accesskit_node().toggled().is_some()).map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect())).collect()
}

/// A list field of the property bars is as wide as the widest text of its list, in every language
/// (S11 of #173). Only lists of names that are not AnyVector's (fonts, saved presets) can cut one,
/// which then ends in "…".
#[test]
#[ignore]
fn visual_lists_fit_their_labels_in_every_language() {
    use crate::propbar::fields::{font, LIST_PAD};
    let mut h = bars_window(2200.0, 1200.0, 1.0);
    let ids = one_of_each(&mut h);
    // in English: what each list offers beside the text it shows, and a bar it is on
    let mut offers: std::collections::BTreeMap<&'static str, Vec<String>> = Default::default();
    let mut bars = vec![];
    every_property_bar(&mut h, &ids, |h, name| {
        let mut new = false;
        for (id, r, text, _) in list_fields(h) {
            // a field that shows an icon or a line has no text to cut
            if text.is_empty() || offers.contains_key(id) {
                continue;
            }
            new = true;
            let before = entries(h);
            click(h, r.center());
            steps(h, 2);
            let list = entries(h).into_iter().filter(|e| !before.contains(e)).map(|e| e.0).collect();
            escape(h);
            assert!(!egui::Popup::is_any_open(&h.ctx), "{name}: {id}");
            offers.insert(id, if id.starts_with("586a5b77") || text == "Presets..." { vec![] } else { list });
        }
        if new {
            bars.push((h.state().tool, selection(h)));
        }
    });
    let full = offers.values().filter(|l| l.len() > 1).count();
    assert!(offers.len() > 30 && full > 15, "{} lists, {full} with entries", offers.len());
    for lang in crate::i18n::Lang::ALL {
        h.state_mut().settings.language = lang.code().into();
        for (i, (tool, sel)) in bars.iter().enumerate() {
            h.state_mut().set_tool(*tool);
            h.state_mut().doc_mut().unwrap().selection = sel.clone();
            h.step();
            for (id, r, text, cut) in list_fields(&mut h) {
                let what = format!("{}, {id}", lang.code());
                assert!(!cut, "{what}: {text:?} is cut");
                for t in offers.get(id).into_iter().flatten() {
                    let w = h.ctx.fonts_mut(|f| f.layout_no_wrap(crate::i18n::t(t), font(), egui::Color32::WHITE).size().x);
                    assert!(w + LIST_PAD <= r.width() + 0.6, "{what}: {t:?} needs {w}, the field is {} wide", r.width());
                }
            }
            if i == 0 {
                save(&mut h, &format!("bars_page_{}", lang.code()));
            }
        }
    }
}

/// The arrowhead lists show the arrowhead, not its name, which is cut in every language: the
/// curve's bar with each kind at both ends.
#[test]
#[ignore]
fn visual_arrowhead_lists() {
    use vector_core::style::{ArrowHead, CustomArrow};
    let mut h = bars_window(1400.0, 320.0, 1.0);
    let id = one_of_each(&mut h).iter().find(|i| i.0 == "curve").unwrap().1;
    let d = h.state_mut().doc_mut().unwrap();
    d.selection = vec![id];
    d.doc.arrowheads.push(CustomArrow { id: 7, name: "Barb".into(), path: "M0 0 L-1 0.4 L-0.7 0 L-1 -0.4 Z".into(), width: 0.8, filled: true });
    let heads = [None].into_iter().chain(ArrowHead::ALL.map(Some)).chain([Some(ArrowHead::Custom(7))]);
    for (k, head) in heads.enumerate() {
        let o = &mut h.state_mut().doc_mut().unwrap().doc.find_mut(id).unwrap().style.outline;
        (o.start_arrow, o.end_arrow) = (head, head);
        steps(&mut h, 2);
        save(&mut h, &format!("bars_arrowheads_{k}"));
    }
}

/// Pictures of narrow windows with what is behind each "»" open, in both themes, at larger
/// interface sizes and in other languages.
#[test]
#[ignore]
fn visual_narrow_bars() {
    let mut h = bars_window(948.0, 600.0, 1.0);
    let ids = one_of_each(&mut h);
    let select = |h: &mut Harness<'_, AnyVectorApp>, names: &[&str]| {
        h.state_mut().doc_mut().unwrap().selection = ids.iter().filter(|i| names.contains(&i.0)).map(|i| i.1).collect();
        steps(h, 2);
    };
    let window = |h: &mut Harness<'_, AnyVectorApp>, w: f32, hh: f32, scale: f32| {
        h.ctx.set_zoom_factor(1.0);
        steps(h, 2);
        h.set_size(egui::vec2(w, hh));
        steps(h, 2);
        h.ctx.set_zoom_factor(scale);
        steps(h, 3);
    };
    // the property bar of a rectangle, with the list of outline widths open in the flyout
    select(&mut h, &["rectangle"]);
    save(&mut h, "bars_narrow_1_closed");
    open_more(&mut h, "propbar");
    let list = item_rect(&h, propbar_key(&h), OUTLINE);
    click(&mut h, list.center());
    save(&mut h, "bars_narrow_2_property_bar");
    escape(&mut h);
    escape(&mut h);
    // the standard toolbar in the Light theme
    h.state_mut().settings.theme_name = "Light".into();
    window(&mut h, 640.0, 480.0, 1.0);
    open_more(&mut h, "standard");
    save(&mut h, "bars_narrow_3_standard_light");
    escape(&mut h);
    // the toolbox, with the tool in use and the eyedroppers in its flyout
    window(&mut h, 640.0, 440.0, 1.0);
    h.state_mut().set_tool(ToolId::Text);
    steps(&mut h, 2);
    save(&mut h, "bars_narrow_4_toolbox_closed_light");
    h.state_mut().settings.theme_name = "Dark".into();
    open_more(&mut h, "toolbox");
    let r = h.get_by_label("Color Eyedropper tool").rect();
    click(&mut h, r.right_bottom() - egui::vec2(4.0, 4.0));
    save(&mut h, "bars_narrow_5_toolbox");
    escape(&mut h);
    escape(&mut h);
    h.state_mut().set_tool(ToolId::Pick);
    // two objects at 150 %, and the least window at 200 %
    window(&mut h, 1280.0, 720.0, 1.5);
    select(&mut h, &["rectangle", "ellipse"]);
    open_more(&mut h, "propbar");
    save(&mut h, "bars_narrow_6_two_objects_150");
    escape(&mut h);
    window(&mut h, 480.0, 320.0, 2.0);
    save(&mut h, "bars_narrow_7_least_window_200");
    for place in ["propbar", "standard", "toolbox"] {
        open_more(&mut h, place);
        save(&mut h, &format!("bars_narrow_8_least_window_200_{place}"));
        escape(&mut h);
    }
    // other languages
    window(&mut h, 948.0, 600.0, 1.0);
    for code in ["de-DE", "ja-JP"] {
        h.state_mut().settings.language = code.into();
        for (names, what) in [(&["artistic text"][..], "text"), (&[][..], "page")] {
            select(&mut h, names);
            open_more(&mut h, "propbar");
            save(&mut h, &format!("bars_narrow_9_{code}_{what}"));
            escape(&mut h);
        }
    }
}

/// The same for every property bar, at the widths and interface scales of #182.
#[test]
#[ignore]
fn visual_every_bar_is_reachable_at_every_size() {
    let mut h = bars_window(2200.0, 1200.0, 1.0);
    let ids = one_of_each(&mut h);
    let mut full = std::collections::HashMap::new();
    every_property_bar(&mut h, &ids, |h, name| {
        assert!(drawn_more(&h.ctx, "propbar").is_none(), "{name}: wider than 2200");
        full.insert(propbar_key(h), places(&shown(h, propbar_key(h))));
    });
    assert!(full.len() > 50, "{} bars", full.len());
    let mut most = 0;
    let sizes = [(480.0, 320.0, 1.0), (640.0, 480.0, 1.0), (948.0, 600.0, 1.0), (1280.0, 720.0, 0.75), (1280.0, 720.0, 1.0), (1600.0, 900.0, 1.0), (1920.0, 1080.0, 1.25), (1920.0, 1080.0, 1.5), (1366.0, 768.0, 1.75), (1920.0, 1080.0, 2.0), (480.0, 320.0, 2.0)];
    for (w, hh, scale) in sizes {
        // Options ▸ Appearance ▸ Size: the window has the same pixels and fewer points
        h.ctx.set_zoom_factor(1.0);
        steps(&mut h, 2);
        h.set_size(egui::vec2(w, hh));
        steps(&mut h, 2);
        h.ctx.set_zoom_factor(scale);
        steps(&mut h, 2);
        assert!((h.ctx.content_rect().width() - w / scale).abs() < 1.0);
        every_property_bar(&mut h, &ids, |h, name| {
            let what = format!("{name}, {w} at {scale}");
            let key = propbar_key(h);
            most = most.max(every_item_is_reachable(h, "propbar", key, &full[key], &what));
            propbar_plus(h, &what);
        });
    }
    assert!(most > 20, "{most} at most behind the \"»\"");
}

// ------------------------------------------------------------ the program's own templates (#195)

/// The window, with `root` as the folder of the user's templates.
fn templates_window<'a>(root: &Path) -> Harness<'a, AnyVectorApp> {
    let mut h = harness();
    h.state_mut().settings.file_locations = vec![("Templates".into(), root.display().to_string())];
    h
}

/// A click on a template in the list of New from Template, on its name there.
fn click_template(h: &mut Harness<'_, AnyVectorApp>, name: &str) {
    let mut texts = vec![];
    texts_drawn(h, &mut texts);
    let r = texts.iter().find(|(t, _)| t == name).unwrap_or_else(|| panic!("{name} is not in the list, only {texts:?}")).1;
    click(h, r.center());
    steps(h, 2);
}

/// File ▸ New from Template with a template, by its name in the list.
fn new_from(h: &mut Harness<'_, AnyVectorApp>, name: &str) {
    run_cmd(h, Cmd::NewFromTemplate);
    steps(h, 3);
    click_template(h, name);
    click_label(h, "OK");
}

/// The texts of a drawing.
fn texts_of(d: &crate::docview::DocView) -> Vec<String> {
    let texts = d.doc.pages.iter().flat_map(|p| p.all_objects()).filter_map(|o| match &o.kind {
        ObjKind::Text(t) => Some(t.content.clone()),
        _ => None,
    });
    texts.collect()
}

/// The names of the program's templates are written whole under their pictures in every language.
#[test]
fn built_in_templates_have_names_that_fit() {
    let root = temp_dir("template-names");
    let mut h = templates_window(&root);
    let mut cut = vec![];
    for l in crate::i18n::Lang::ALL {
        h.state_mut().settings.language = l.code().into();
        run_cmd(&mut h, Cmd::NewFromTemplate);
        steps(&mut h, 3);
        cut.extend(crate::templates::ALL.iter().map(|b| crate::i18n::t(b.name)).filter(|name| !drawn(&h, name)).map(|name| (l.code(), name)));
        h.state_mut().dialogs.new_doc = None;
        h.step();
    }
    h.state_mut().settings.language = "en-US".into();
    h.step();
    let _ = std::fs::remove_dir_all(&root);
    assert!(cut.is_empty(), "{cut:?}");
}

/// What is made from a template is the user's own: its texts are edited with the Text tool, and stay
/// as they are when the next drawing is made and when the interface gets another language.
#[test]
fn drawings_from_a_template_are_the_users_own() {
    let root = temp_dir("template-drawings");
    let mut h = templates_window(&root);
    h.state_mut().settings.language = "de-DE".into();
    h.step();
    let [name, title, words] = ["Gift Voucher Card", "Gift Voucher", "Value:\nTo:\nFrom:\nValid until:"].map(crate::i18n::t);
    let fresh: Vec<String> = [&title, &title].into_iter().map(String::from).chain(words.lines().map(String::from)).collect();
    new_from(&mut h, &name);
    assert_eq!(texts_of(h.state().doc().unwrap()), fresh);
    // the value goes behind its word
    let d = h.state_mut().doc_mut().unwrap();
    d.page = 1;
    let (id, b) = d.page_ref().all_objects().find(|o| matches!(&o.kind, ObjKind::Text(t) if t.content == fresh[2])).map(|o| (o.id, o.bounds())).unwrap();
    h.state_mut().set_tool(crate::tools::ToolId::Text);
    steps(&mut h, 2);
    let end = h.state().doc().unwrap().to_screen(vector_core::kurbo::Point::new(b.x1 - 0.5, b.center().y));
    click(&mut h, end);
    assert_eq!(h.state().doc().unwrap().text_edit.as_ref().map(|t| t.obj), Some(id));
    h.input_mut().events.push(egui::Event::Text(" 50 €".into()));
    steps(&mut h, 2);
    let mut edited = fresh.clone();
    edited[2] += " 50 €";
    assert_eq!(texts_of(h.state().doc().unwrap()), edited);
    // the template is as it was
    new_from(&mut h, &name);
    assert_eq!(h.state().docs.iter().map(texts_of).collect::<Vec<_>>(), [edited.clone(), fresh.clone()]);
    h.state_mut().settings.language = "en-US".into();
    h.step();
    new_from(&mut h, "Gift Voucher Card");
    let english: Vec<String> = ["Gift Voucher", "Gift Voucher", "Value:", "To:", "From:", "Valid until:"].map(String::from).into();
    assert_eq!(h.state().docs.iter().map(texts_of).collect::<Vec<_>>(), [edited, fresh, english]);
    let _ = std::fs::remove_dir_all(&root);
}

/// A template of the user's that is open in a tab, edited there: the new drawing gets a tab of its
/// own and is what the file says, and the open one keeps its file.
#[test]
fn a_template_that_is_open_keeps_its_tab() {
    let root = temp_dir("open-template");
    let file = root.join("Poster.cdr");
    write_template(&file, 500.0);
    let mut h = templates_window(&root);
    assert!(h.state_mut().open_path(&file));
    h.state_mut().doc_mut().unwrap().modify("Delete", |doc, _| doc.pages[0].layers[0].objects.clear());
    steps(&mut h, 2);
    new_from(&mut h, "Poster");
    let tabs: Vec<_> = h.state().docs.iter().map(|d| (d.path.clone(), d.title.as_str(), d.doc.pages[0].all_objects().count())).collect();
    assert_eq!(tabs, [(Some(file), "Poster.cdr", 0), (None, "Untitled-1.cdr", 1)]);
    let _ = std::fs::remove_dir_all(&root);
}

/// The templates of the program are in the list without any folder of the user's, each with its
/// picture, and choosing one makes an untitled drawing, here looked at page by page.
#[test]
#[ignore]
fn visual_built_in_templates() {
    let root = temp_dir("no-templates");
    let mut h = templates_window(&root);
    for code in ["en-US", "de-DE", "fr-FR", "ru-RU", "ja-JP"] {
        h.state_mut().settings.language = code.into();
        h.step();
        for (k, b) in crate::templates::ALL.iter().enumerate() {
            let (recent, open) = (h.state().settings.recent_files.clone(), h.state().docs.len());
            run_cmd(&mut h, Cmd::NewFromTemplate);
            steps(&mut h, 3);
            assert!(!drawn(&h, &crate::i18n::t("No templates found.")));
            click_template(&mut h, &crate::i18n::t(b.name));
            assert_eq!(h.state().dialogs.new_doc.as_ref().unwrap().template().map(|t| t.name.clone()), Some(crate::i18n::t(b.name)));
            save(&mut h, &format!("195_dialog_{code}_{k}"));
            click_label(&mut h, "OK");
            assert!(h.state().dialogs.new_doc.is_none());
            assert_eq!(h.state().docs.len(), open + 1);
            let d = h.state().doc().unwrap();
            assert!(d.path.is_none() && d.title.starts_with("Untitled-") && d.history.is_modified(), "{}", d.title);
            assert_eq!(h.state().settings.recent_files, recent);
            for p in 0..d.doc.pages.len() {
                h.state_mut().doc_mut().unwrap().page = p;
                save(&mut h, &format!("195_page_{code}_{k}_{p}"));
            }
        }
    }
    h.state_mut().settings.language = "en-US".into();
    run_cmd(&mut h, Cmd::NewFromTemplate);
    // found by their size too; and what isn't there isn't found
    for (typed, found) in [("a5", 2), ("poster", 0)] {
        h.state_mut().dialogs.new_doc.as_mut().unwrap().template_search = typed.into();
        steps(&mut h, 2);
        assert_eq!(crate::templates::ALL.iter().filter(|b| drawn(&h, b.name)).count(), found, "{typed}");
        assert_eq!(drawn(&h, "No templates found."), found == 0);
        save(&mut h, &format!("195_dialog_search_{typed}"));
    }
    let _ = std::fs::remove_dir_all(&root);
}
