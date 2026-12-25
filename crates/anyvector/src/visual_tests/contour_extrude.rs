//! The Contour and Extrude tools (#183, #184).

use super::*;
use crate::tools::ToolId;
use vector_core::extrude;
use vector_core::object::{contour_rings, ContourDir, ContourEffect, ExtrudeEffect};

const RED: Color = Color::rgb(240, 65, 65);
const GREEN: Color = Color::rgb(20, 120, 60);

/// A new drawing with the Contour tool and the contour values of a new installation.
fn contour_harness<'a>() -> Harness<'a, AnyVectorApp> {
    let mut h = doc_harness();
    h.state_mut().settings.topts.contour = crate::settings::ToolOpts::default().contour;
    h.state_mut().set_tool(ToolId::Contour);
    settle(&mut h);
    h
}

fn last(h: &Harness<'_, AnyVectorApp>) -> ContourEffect {
    h.state().settings.topts.contour.clone()
}

fn contour_of(h: &Harness<'_, AnyVectorApp>, id: u64) -> Option<ContourEffect> {
    h.state().doc().unwrap().doc.find(id).unwrap().effects.contour.clone()
}

/// Black text at `at`, on the active layer (selected).
fn text_at(h: &mut Harness<'_, AnyVectorApp>, s: &str, size: f64, at: (f64, f64)) -> u64 {
    let d = h.state_mut().doc_mut().unwrap();
    let id = d.doc.new_id();
    let t = vector_core::text::TextObj::artistic(s, vector_core::text::CharFormat { font: "Arial".into(), size, ..Default::default() });
    let st = Style { fill: Fill::Solid(Color::BLACK), ..Style::text_default() };
    d.add_objects("test", vec![Object::new(id, ObjKind::Text(t), Affine::translate(at), st)]);
    d.selection = vec![id];
    id
}

/// Where the item `id` of the property bar was drawn.
pub(super) fn on_bar(h: &Harness<'_, AnyVectorApp>, id: &str) -> egui::Rect {
    let bar = crate::propbar::bar_for(h.state()).and_then(crate::ui::bar).expect("a property bar").id;
    let i = bar_ids(h, bar).iter().position(|k| k.starts_with(id)).unwrap_or_else(|| panic!("{id} isn't on the bar"));
    item_rect(h, bar, i)
}

/// The text in a field of the property bar.
fn shown_on_bar(h: &Harness<'_, AnyVectorApp>, id: &str) -> String {
    let (r, mut all) = (on_bar(h, id), vec![]);
    texts_drawn(h, &mut all);
    all.into_iter().filter(|(_, at)| r.contains(at.center())).map(|(s, _)| s).collect()
}

/// Types into a field of the property bar.
fn type_on_bar(h: &mut Harness<'_, AnyVectorApp>, id: &str, text: &str) {
    let r = on_bar(h, id);
    type_at(h, egui::pos2(r.right() - 30.0, r.center().y), text);
}

fn type_at(h: &mut Harness<'_, AnyVectorApp>, p: egui::Pos2, text: &str) {
    click(h, p);
    key_tap(h, egui::Key::A, None, egui::Modifiers::COMMAND);
    h.step();
    type_letters(h, text);
    key_tap(h, egui::Key::Enter, None, egui::Modifiers::NONE);
    settle(h);
}

/// #183: a new contour starts with the values used last, those set on the property bar before
/// there was any contour included; dragging the tool again on an object that has one changes how
/// wide it is and its side, and keeps the rest.
#[test]
#[ignore]
fn visual_issue_183_a_new_contour_starts_with_the_last_values() {
    let mut h = contour_harness();
    let a = square_at(&mut h, (100.0, 150.0), 120.0, (60, 120, 220));
    let b = square_at(&mut h, (380.0, 150.0), 120.0, (60, 120, 220));
    settle(&mut h);
    let n = undo_steps(&h);

    // no contour yet: the bar shows what the next one starts with, and changes that
    assert_eq!(shown_on_bar(&h, "fbe66f8d"), "1");
    type_on_bar(&mut h, "fbe66f8d", "7");
    type_on_bar(&mut h, "d7f2a0b0", "12 pt");
    crate::propbar::press(h.state_mut(), "4a1ca155"); // round corners
    crate::propbar::press(h.state_mut(), "244ade21"); // clockwise colors
    // what picking a color in the Fill color and Outline color lists does
    crate::contour::edit(h.state_mut(), |c| (c.end_fill, c.end_outline) = (RED, GREEN));
    let set = last(&h);
    assert_eq!((set.steps, set.corner, set.color_dir, set.end_fill, set.end_outline), (7, 1, 1, RED, GREEN));
    assert!((set.offset - 12.0).abs() < 0.01, "{}", set.offset);
    assert_eq!((undo_steps(&h), contour_of(&h, a), contour_of(&h, b)), (n, None, None), "nothing in the drawing changed");
    save(&mut h, "issue_183_01_bar_before_a_contour");

    // dragged out of the first square
    let (p, q) = (scr(&h, (200.0, 210.0)), scr(&h, (242.0, 210.0)));
    drag(&mut h, p, q);
    settle(&mut h);
    let c = contour_of(&h, a).expect("a contour");
    assert!((c.offset - 6.0).abs() < 0.2, "seven steps over the 42 points dragged: {}", c.offset);
    assert_eq!(c, ContourEffect { dir: ContourDir::Outside, offset: c.offset, ..set.clone() });
    assert_eq!(undo_steps(&h), n + 1);
    save(&mut h, "issue_183_02_first_contour");

    // other values for this one, on the bar: the next one takes them over
    type_on_bar(&mut h, "fbe66f8d", "4");
    assert_eq!(contour_of(&h, a).unwrap().steps, 4);
    crate::propbar::press(h.state_mut(), "f7ab2ae8"); // mitered corners
    settle(&mut h);
    assert_eq!(undo_steps(&h), n + 3);
    // dragged into the second square, from its edge towards its middle
    let (p, q) = (scr(&h, (496.0, 210.0)), scr(&h, (468.0, 210.0)));
    drag(&mut h, p, q);
    settle(&mut h);
    let c = contour_of(&h, b).expect("a contour");
    assert_eq!(c, ContourEffect { dir: ContourDir::Inside, steps: 4, corner: 0, offset: c.offset, ..set.clone() });
    assert!((c.offset - 7.0).abs() < 0.2, "{}", c.offset);
    save(&mut h, "issue_183_03_second_contour");

    // the first one dragged again: narrower and inside, everything else as it was
    let was = contour_of(&h, a).unwrap();
    let (p, q) = (scr(&h, (210.0, 210.0)), scr(&h, (190.0, 210.0)));
    drag(&mut h, p, q);
    settle(&mut h);
    let c = contour_of(&h, a).unwrap();
    assert_eq!(c, ContourEffect { dir: ContourDir::Inside, offset: c.offset, ..was.clone() });
    assert!((c.offset - 5.0).abs() < 0.2, "{}", c.offset);
    assert_eq!(undo_steps(&h), n + 5, "one undo step for each drag");
    save(&mut h, "issue_183_04_dragged_again");
    undo(&mut h);
    settle(&mut h);
    assert_eq!(contour_of(&h, a), Some(was));

    // Clear Contour takes it off and leaves the values for the next one
    let before = last(&h);
    h.state_mut().doc_mut().unwrap().selection = vec![a];
    crate::propbar::press(h.state_mut(), "60382072");
    settle(&mut h);
    assert_eq!((contour_of(&h, a), last(&h)), (None, before));
}

/// #183: the bar changes only what was changed on it, on every selected object that has a
/// contour; its direction buttons give a selected object without one the values used last.
#[test]
#[ignore]
fn visual_issue_183_the_bar_changes_one_value_at_a_time() {
    let mut h = contour_harness();
    let a = square_at(&mut h, (100.0, 150.0), 100.0, (60, 120, 220));
    let b = square_at(&mut h, (300.0, 150.0), 100.0, (60, 120, 220));
    let c = square_at(&mut h, (500.0, 150.0), 40.0, (60, 120, 220));
    h.state_mut().settings.topts.contour = ContourEffect { steps: 3, offset: 6.0, end_fill: RED, ..last(&h) };
    h.state_mut().doc_mut().unwrap().selection = vec![a, b];
    crate::propbar::press(h.state_mut(), "c746acef"); // outside
    settle(&mut h);
    let want = ContourEffect { dir: ContourDir::Outside, steps: 3, offset: 6.0, end_fill: RED, ..last(&h) };
    assert_eq!((contour_of(&h, a), contour_of(&h, b)), (Some(want.clone()), Some(want.clone())));
    // each with a color of its own
    h.state_mut().doc_mut().unwrap().doc.find_mut(b).unwrap().effects.contour.as_mut().unwrap().end_fill = GREEN;
    h.state_mut().doc_mut().unwrap().selection = vec![a, b, c];
    settle(&mut h);
    type_on_bar(&mut h, "fbe66f8d", "2");
    assert_eq!(contour_of(&h, a), Some(ContourEffect { steps: 2, ..want.clone() }));
    assert_eq!(contour_of(&h, b), Some(ContourEffect { steps: 2, end_fill: GREEN, ..want.clone() }), "the other one keeps its color");
    assert_eq!(contour_of(&h, c), None);
    // to the center there is no number of steps to set
    crate::propbar::press(h.state_mut(), "e9c835fd");
    settle(&mut h);
    assert_eq!(contour_of(&h, b), Some(ContourEffect { dir: ContourDir::ToCenter, steps: 2, end_fill: GREEN, ..want.clone() }));
    assert_eq!(contour_of(&h, c).unwrap().dir, ContourDir::ToCenter);
    assert_eq!(shown_on_bar(&h, "fbe66f8d"), "");
    save(&mut h, "issue_183_05_three_at_once");
}

/// #183: the docker shows the values of the selected contour or else the ones used last, takes
/// over what the bar and the tool set, and its Apply is remembered too; values set in it stay
/// until something else brings new ones.
#[test]
#[ignore]
fn visual_issue_183_the_docker_shares_the_values() {
    let mut h = contour_harness();
    let a = square_at(&mut h, (100.0, 150.0), 100.0, (60, 120, 220));
    let b = square_at(&mut h, (300.0, 150.0), 100.0, (60, 120, 220));
    h.state_mut().dockers.show(crate::dockers::DockerId::Contour);
    settle(&mut h);
    let docker = |h: &Harness<'_, AnyVectorApp>| h.state().dockers.ui.contour.clone();
    assert_eq!(docker(&h), last(&h));
    type_on_bar(&mut h, "fbe66f8d", "5");
    assert_eq!(docker(&h).steps, 5, "typed on the bar");
    // set in the docker, not applied yet
    let c = &mut h.state_mut().dockers.ui.contour;
    (c.corner, c.end_fill, c.dir) = (2, RED, ContourDir::Outside);
    settle(&mut h);
    assert_eq!((docker(&h).corner, last(&h).corner), (2, 0));
    h.state_mut().doc_mut().unwrap().selection = vec![a];
    settle(&mut h);
    assert_eq!(docker(&h).corner, 2, "an object without a contour changes nothing");
    click_label(&mut h, "Apply");
    let c = contour_of(&h, a).expect("applied");
    assert_eq!((c.steps, c.corner, c.end_fill, c.dir), (5, 2, RED, ContourDir::Outside));
    assert_eq!(last(&h), c);
    save(&mut h, "issue_183_06_docker");
    // the tool on another object: the docker shows its contour
    let (p, q) = (scr(&h, (390.0, 200.0)), scr(&h, (420.0, 200.0)));
    drag(&mut h, p, q);
    settle(&mut h);
    let c = contour_of(&h, b).expect("a contour");
    assert_eq!((c.steps, c.corner, c.end_fill), (5, 2, RED));
    assert_eq!(docker(&h), c);
    // and the first one's again when that is selected
    h.state_mut().doc_mut().unwrap().selection = vec![a];
    settle(&mut h);
    assert_eq!(docker(&h).offset, contour_of(&h, a).unwrap().offset);
    assert_ne!(docker(&h).offset, c.offset);
}

/// #183, #187: Break Apart (Ctrl+K) on a word with a contour separates the contour, as one
/// group behind the word, which stays text; the page looks the same. The menu says so. The next
/// Break Apart breaks the word into its letters. Each is one undo step.
#[test]
#[ignore]
fn visual_issue_183_break_contour_apart() {
    let mut h = contour_harness();
    h.state_mut().set_tool(ToolId::Pick);
    let below = square_at(&mut h, (90.0, 190.0), 60.0, (240, 200, 60));
    let id = text_at(&mut h, "Example", 90.0, (120.0, 260.0));
    let above = square_at(&mut h, (400.0, 230.0), 50.0, (120, 200, 90));
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    crate::contour::put(h.state_mut(), ContourEffect { dir: ContourDir::Outside, steps: 3, offset: 9.0, end_fill: RED, ..Default::default() });
    settle(&mut h);
    let word = h.state().doc().unwrap().doc.find(id).unwrap().clone();
    let steps = contour_rings(&word, word.effects.contour.as_ref().unwrap()).len();
    assert_eq!(steps, 3);
    let in_menu = |h: &Harness<'_, AnyVectorApp>| {
        use egui_kittest::kittest::Queryable;
        h.query_by_label_contains("Break Contour Apart").is_some()
    };
    open_menu(&mut h, "Object");
    settle(&mut h);
    assert!(in_menu(&h), "the menu says what comes apart");
    save(&mut h, "issue_183_07_menu");
    close_menu(&mut h);
    let page = |h: &mut Harness<'_, AnyVectorApp>| {
        let d = h.state().doc().unwrap();
        vector_render::render_page_image(&d.doc, 0, 96.0, Some(Color::WHITE), None, true).unwrap()
    };
    let (before, n) = (page(&mut h), undo_steps(&h));

    // (closing the menu with Esc deselects)
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    settle(&mut h);
    key_tap(&mut h, egui::Key::K, None, CTRL);
    settle(&mut h);
    let ids = page_ids(&h);
    let group = ids[1];
    assert_eq!(ids, [below, group, id, above], "right behind the word");
    assert_eq!(sel(&h), [group, id]);
    assert_eq!((kind_of(&h, id), contour_of(&h, id)), (word.kind.clone(), None), "the word is as it was");
    let ObjKind::Group(c) = kind_of(&h, group) else { panic!("a group") };
    assert_eq!(c.len(), 3, "one curve for each step");
    assert_eq!(undo_steps(&h), n + 1);
    let after = page(&mut h);
    let off = before.pixels().iter().zip(after.pixels()).filter(|(a, b)| a.red().abs_diff(b.red()) > 40 || a.green().abs_diff(b.green()) > 40).count();
    assert_eq!(off, 0, "it looks the same");
    save(&mut h, "issue_183_08_broken_apart");

    // each on its own: the contour moved down, the word broken into letters
    h.state_mut().doc_mut().unwrap().selection = vec![group];
    run_cmd(&mut h, Cmd::Nudge(0.0, 160.0));
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    settle(&mut h);
    open_menu(&mut h, "Object");
    settle(&mut h);
    assert!(!in_menu(&h));
    close_menu(&mut h);
    run_cmd(&mut h, Cmd::BreakApart);
    settle(&mut h);
    let letters: String = sel(&h).iter().map(|i| text_of(&h, *i).content).collect();
    assert_eq!((letters.as_str(), sel(&h).len()), ("Example", 7));
    save(&mut h, "issue_183_09_then_the_letters");

    for _ in 0..3 {
        undo(&mut h);
    }
    settle(&mut h);
    assert_eq!(page_ids(&h), [below, id, above]);
    assert_eq!(h.state().doc().unwrap().doc.find(id), Some(&word));
}

/// #183: a right-click on an object with a contour, on the contour too, offers to break it off:
/// the reference has that in the contour's own right-click menu, and here the contour is part of
/// the object.
#[test]
#[ignore]
fn visual_issue_183_the_right_click_menu_breaks_the_contour_off() {
    use egui_kittest::kittest::Queryable;
    let mut h = contour_harness();
    h.state_mut().set_tool(ToolId::Pick);
    let rows = |h: &Harness<'_, AnyVectorApp>, label: &str| h.query_all_by_label_contains(label).count();
    let id = text_at(&mut h, "Example", 90.0, (120.0, 200.0));
    settle(&mut h);
    let on_word = scr(&h, (131.0, 170.0));
    right_click(&mut h, on_word);
    settle(&mut h);
    assert_eq!((sel(&h), rows(&h, "Convert to Curves"), rows(&h, "Apart")), (vec![id], 1, 0), "a word without a contour");
    close_menu(&mut h);

    let red = ContourEffect { dir: ContourDir::Outside, steps: 3, offset: 7.0, end_fill: RED, ..Default::default() };
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    crate::contour::put(h.state_mut(), red.clone());
    settle(&mut h);
    h.state_mut().doc_mut().unwrap().selection.clear();
    let on_contour = scr(&h, (112.0, 170.0));
    right_click(&mut h, on_contour);
    settle(&mut h);
    assert_eq!((sel(&h), rows(&h, "Convert to Curves"), rows(&h, "Break Contour Apart")), (vec![id], 1, 1), "a word with one");
    save(&mut h, "issue_183_14_right_click");
    h.get_by_label_contains("Break Contour Apart").click_accesskit();
    settle(&mut h);
    let ids = page_ids(&h);
    assert_eq!((ids.len(), ids[1]), (2, id));
    assert!(matches!(kind_of(&h, ids[0]), ObjKind::Group(c) if c.len() == 3) && matches!(kind_of(&h, id), ObjKind::Text(_)) && contour_of(&h, id).is_none());

    // the other menus of one object: once in each, whether the reference's has a Break Apart or not
    let style = Style { fill: Fill::Solid(GREEN), ..Style::default() };
    let d = h.state_mut().doc_mut().unwrap();
    let image = d.doc.add_image(vector_core::document::ImageData { width: 2, height: 2, rgba: std::sync::Arc::new([0xff, 0xd0, 0x20, 0xff].repeat(4)), encoded: Default::default(), format: "png".into(), name: "test.png".into() });
    let square = |d: &mut crate::docview::DocView, x: f64| Object::new(d.doc.new_id(), ObjKind::Rect(RectShape { w: 40.0, h: 60.0, radii: [0.0; 4], corner: CornerType::Round }), Affine::translate((x, 330.0)), style.clone());
    let kinds = vec![
        ObjKind::Text(vector_core::text::TextObj::paragraph("Paragraph text", 100.0, 60.0, vector_core::text::CharFormat { font: "Arial".into(), size: 20.0, ..Default::default() })),
        ObjKind::Image(vector_core::object::ImageObj { image, w: 100.0, h: 60.0, crop: [0.0, 0.0, 1.0, 1.0], adjust: Default::default() }),
        // (the parts of a group have their place on the page)
        ObjKind::Group(vec![square(d, 340.0), square(d, 400.0)]),
        ObjKind::Rect(RectShape { w: 100.0, h: 60.0, radii: [0.0; 4], corner: CornerType::Round }),
    ];
    let mut objs = vec![];
    for (i, kind) in kinds.into_iter().enumerate() {
        let at = if matches!(kind, ObjKind::Group(_)) { Affine::IDENTITY } else { Affine::translate((60.0 + 140.0 * i as f64, 330.0)) };
        let mut o = Object::new(d.doc.new_id(), kind, at, style.clone());
        o.effects.contour = Some(ContourEffect { steps: 1, ..red.clone() });
        objs.push(o);
    }
    let new: Vec<u64> = objs.iter().map(|o| o.id).collect();
    d.add_objects("test", objs);
    settle(&mut h);
    for (i, id) in new.into_iter().enumerate() {
        h.state_mut().doc_mut().unwrap().selection.clear();
        let on_contour = scr(&h, (56.0 + 140.0 * i as f64, 360.0));
        right_click(&mut h, on_contour);
        settle(&mut h);
        assert_eq!((sel(&h), rows(&h, "Apart"), rows(&h, "Break Contour Apart")), (vec![id], 1, 1), "object {i}");
        save(&mut h, &format!("issue_183_15_right_click_{i}"));
        close_menu(&mut h);
    }
}

/// #183: the frame, the handles and the size of an object go round its contour; dragging a
/// handle and typing a size make exactly that frame.
#[test]
#[ignore]
fn visual_issue_183_the_frame_goes_round_the_contour() {
    let mut h = contour_harness();
    h.state_mut().set_tool(ToolId::Pick);
    let id = text_at(&mut h, "Example", 90.0, (120.0, 260.0));
    let own = bounds_of(&h, id);
    let letters = kurbo::Shape::bounding_box(&h.state().doc().unwrap().doc.find(id).unwrap().world_path());
    let frame = |h: &Harness<'_, AnyVectorApp>| h.state().doc().unwrap().selection_bounds().unwrap();
    assert_eq!(frame(&h), own);
    let mut widths = vec![own.width()];
    for steps in [1, 2, 4] {
        crate::contour::put(h.state_mut(), ContourEffect { dir: ContourDir::Outside, steps, offset: 7.5, end_fill: RED, ..Default::default() });
        settle(&mut h);
        // (the frame of a text has room for accents: a narrow contour stays within it at the top)
        let (f, d) = (frame(&h), 7.5 * steps as f64);
        assert!((f.y0 - own.y0.min(letters.y0 - d)).abs() < 0.05 && (f.y1 - own.y1.max(letters.y1 + d)).abs() < 0.05, "{steps} steps: {f:?}, the letters {letters:?}");
        assert!(f.x0 < letters.x0 - d + 0.05 && f.x1 > letters.x1 + d - 0.05);
        widths.push(f.width());
    }
    // (by how much at first depends on the font, whose letters have room beside them)
    assert!(widths.windows(2).all(|w| w[1] > w[0]), "it grows with the steps: {widths:?}");
    // the size on the property bar is the frame's
    h.state_mut().doc_mut().unwrap().doc.settings.unit = vector_core::units::Unit::Inches;
    settle(&mut h);
    let inches = |v: f64| format!("{:.3}", v / 72.0);
    let shown = shown_on_bar(&h, "325d7c86");
    let f = frame(&h);
    assert!(shown.contains(&inches(f.width())) && shown.contains(&inches(f.height())), "{shown}, not {} by {}", inches(f.width()), inches(f.height()));
    save(&mut h, "issue_183_10_frame");

    // the bottom right handle dragged: the frame ends where the pointer does
    let f = frame(&h);
    let (p, d) = (scr(&h, (f.x1, f.y1)) + egui::vec2(6.0, 6.0), egui::vec2(120.0, 60.0));
    drag(&mut h, p, p + d);
    settle(&mut h);
    let g = frame(&h);
    assert!((g.x0 - f.x0).abs() < 0.05 && (g.y0 - f.y0).abs() < 0.05, "the other corner stays: {f:?}, {g:?}");
    assert!((g.width() / f.width() - g.height() / f.height()).abs() < 1e-3, "in proportion");
    let k = g.width() / f.width();
    assert!(k > 1.1);
    assert!((contour_of(&h, id).unwrap().offset - 7.5 * k).abs() < 1e-3, "the contour scales with the word");
    save(&mut h, "issue_183_11_scaled");
    // the middle handle at the right: wider only, the contour stays as wide as it is
    let was = contour_of(&h, id).unwrap().offset;
    let p = scr(&h, (g.x1, g.center().y)) + egui::vec2(6.0, 0.0);
    let q = p + egui::vec2(-150.0, 0.0);
    let mut k = 0;
    drag_watching(&mut h, p, q, |h| {
        k += 1;
        if k == 6 {
            save(h, "issue_183_12_stretching");
        }
    });
    settle(&mut h);
    let e = frame(&h);
    assert!((e.x0 - g.x0).abs() < 0.05 && (e.height() - g.height()).abs() < 0.05, "{g:?}, {e:?}");
    assert!(e.width() < g.width() - 50.0);
    assert!((contour_of(&h, id).unwrap().offset - was).abs() < 1e-6);
    save(&mut h, "issue_183_13_stretched");

    // a width typed on the bar is the frame's
    let r = on_bar(&h, "325d7c86");
    type_at(&mut h, egui::pos2(r.right() - 30.0, r.top() + r.height() * 0.25), "100 mm");
    let t = frame(&h);
    assert!((t.width() - 100.0 * 72.0 / 25.4).abs() < 0.05, "{t:?}");
    assert!((t.height() - e.height()).abs() < 0.05);
}

/// A new drawing with the Extrude tool.
fn extrude_harness<'a>() -> Harness<'a, AnyVectorApp> {
    let mut h = doc_harness();
    h.state_mut().set_tool(ToolId::Extrude);
    settle(&mut h);
    h
}

/// The object an extrusion is on: itself, or the frame of a PowerClip.
fn extruded(h: &Harness<'_, AnyVectorApp>, id: u64) -> Object {
    h.state().doc().unwrap().doc.find(id).unwrap().shown().into_owned()
}

fn extrusion(h: &Harness<'_, AnyVectorApp>, id: u64) -> Option<ExtrudeEffect> {
    extruded(h, id).effects.extrude
}

/// Where the vanishing point of an object's extrusion is, and the slider (at the vanishing point
/// when it has none), on the page.
fn handles(h: &Harness<'_, AnyVectorApp>, id: u64) -> (Point, Point) {
    let o = extruded(h, id);
    let (e, bb) = (o.effects.extrude.as_ref().expect("an extrusion"), extrude::base_box(&o).unwrap());
    (e.vanishing_point(bb), e.slider(bb).unwrap_or(e.vanishing_point(bb)))
}

fn at(h: &Harness<'_, AnyVectorApp>, p: Point) -> egui::Pos2 {
    scr(h, (p.x, p.y))
}

fn is_near(a: Point, b: Point, by: f64) -> bool {
    (a - b).hypot() < by
}

/// #184: dragging from an object extrudes it toward the pointer, 20 percent deep and in the
/// color of its fill, which it goes on following. Then its handles show: the x moves the
/// vanishing point and the slider changes the depth, and nothing else; each drag is one undo
/// step. A click leaves the extrusion alone, and one with a few points of movement does not make
/// a new one.
#[test]
#[ignore]
fn visual_issue_184_the_handles_of_an_extrusion() {
    let mut h = extrude_harness();
    let id = square_at(&mut h, (150.0, 300.0), 120.0, (60, 120, 220));
    settle(&mut h);
    let n = undo_steps(&h);
    let (p, q) = (scr(&h, (200.0, 350.0)), scr(&h, (400.0, 180.0)));
    let mut k = 0;
    drag_watching(&mut h, p, q, |h| {
        k += 1;
        if k == 5 {
            save(h, "issue_184_01_dragging");
        }
    });
    settle(&mut h);
    let e = extrusion(&h, id).expect("an extrusion");
    assert_eq!((e.kind, e.color_mode, e.percent().map(f64::round)), (0, 0, Some(20.0)));
    let (vp, slider) = handles(&h, id);
    assert!(is_near(vp, Point::new(400.0, 180.0), 1.0), "where the pointer was let go: {vp:?}");
    assert!(is_near(slider, Point::new(210.0, 360.0).lerp(vp, 0.2), 0.01), "a fifth of the way: {slider:?}");
    assert_eq!((undo_steps(&h), sel(&h)), (n + 1, vec![id]));
    save(&mut h, "issue_184_02_handles");

    // another color for the object, as from the palette
    let sides = |h: &Harness<'_, AnyVectorApp>| extrude::faces(&extruded(h, id)).behind.iter().flat_map(|f| f.fill.iter().map(|a| a.1.clone()).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert!(sides(&h).iter().all(|p| *p == extrude::Paint::Solid(Color::rgb(60, 120, 220))));
    crate::exec::apply_color(h.state_mut(), Some(GREEN), false);
    settle(&mut h);
    assert!(sides(&h).len() > 1 && sides(&h).iter().all(|p| *p == extrude::Paint::Solid(GREEN)), "{:?}", sides(&h));
    assert_eq!(extrusion(&h, id), Some(e.clone()));
    save(&mut h, "issue_184_03_recolored");

    // other values, which the handles must keep
    let set = ExtrudeEffect { rotation: [10.0, -20.0, 30.0], bevel: Some((6.0, 45.0)), lights: vec![(0, 80.0)], vp_page: true, ..e };
    h.state_mut().doc_mut().unwrap().doc.find_mut(id).unwrap().effects.extrude = Some(set.clone());
    h.state_mut().doc_mut().unwrap().history.touch();
    settle(&mut h);
    let n = undo_steps(&h);
    let (vp, slider) = handles(&h, id);
    // the slider, half of the way
    let half = Point::new(210.0, 360.0).lerp(vp, 0.5);
    let (p, q) = (at(&h, slider), at(&h, half));
    drag(&mut h, p, q);
    settle(&mut h);
    let e = extrusion(&h, id).unwrap();
    assert!(e.percent().is_some_and(|d| (d - 50.0).abs() <= 1.0 && d.fract().abs() < 1e-6), "{:?}", e.percent());
    assert!(is_near(handles(&h, id).0, vp, 1e-6), "the vanishing point stays");
    assert_eq!(e, ExtrudeEffect { depth: e.depth, scale: e.scale, ..set.clone() });
    assert_eq!(undo_steps(&h), n + 1);
    save(&mut h, "issue_184_04_deeper");
    // the x, to the other side
    let (p, q) = (at(&h, vp), scr(&h, (60.0, 500.0)));
    drag(&mut h, p, q);
    settle(&mut h);
    let e2 = extrusion(&h, id).unwrap();
    assert!(is_near(handles(&h, id).0, Point::new(60.0, 500.0), 1.0), "{:?}", handles(&h, id).0);
    assert_eq!(e2, ExtrudeEffect { depth: e2.depth, ..e.clone() });
    assert_eq!(undo_steps(&h), n + 2);
    save(&mut h, "issue_184_05_moved");

    // clicks: on the object twice (its other handles and back), and one with a slip of the hand
    let on = scr(&h, (190.0, 330.0));
    for _ in 0..2 {
        click(&mut h, on);
        settle(&mut h);
        assert_eq!((extrusion(&h, id), undo_steps(&h)), (Some(e2.clone()), n + 2));
    }
    let was = handles(&h, id).0;
    drag(&mut h, on, on + egui::vec2(5.0, 0.0));
    settle(&mut h);
    let e3 = extrusion(&h, id).unwrap();
    assert_eq!(e3, ExtrudeEffect { depth: e3.depth, ..e2.clone() });
    assert!(is_near(handles(&h, id).0, was, 10.0), "the vanishing point moved by as much as the pointer");
    for _ in 0..3 {
        undo(&mut h);
    }
    settle(&mut h);
    assert_eq!(extrusion(&h, id), Some(set));
}

/// #184: with a deep extrusion the slider lies close to the x; each is dragged where it is.
#[test]
fn issue_184_the_x_of_a_deep_extrusion_can_be_dragged() {
    let mut h = extrude_harness();
    let id = square_at(&mut h, (150.0, 300.0), 120.0, (60, 120, 220));
    settle(&mut h);
    let (p, q) = (scr(&h, (200.0, 350.0)), scr(&h, (330.0, 250.0)));
    drag(&mut h, p, q);
    settle(&mut h);
    let bb = extrude::base_box(&extruded(&h, id)).unwrap();
    let d = h.state_mut().doc_mut().unwrap();
    d.doc.find_mut(id).unwrap().effects.extrude.as_mut().unwrap().set_percent(bb, 98.0);
    d.history.touch();
    settle(&mut h);
    let deep = |h: &Harness<'_, AnyVectorApp>| extrusion(h, id).unwrap().percent().unwrap().round();
    let (vp, slider) = handles(&h, id);
    let (x, s) = (at(&h, vp), at(&h, slider));
    assert!((1.0..6.0).contains(&(x - s).length()), "{x:?} {s:?}");
    let by = egui::vec2(30.0, 40.0);
    drag(&mut h, x, x + by);
    settle(&mut h);
    let to = at(&h, handles(&h, id).0);
    assert!((to - x - by).length() < 1.5 && deep(&h) == 98.0, "the x went from {x:?} to {to:?}, {} deep", deep(&h));
    // the slider, taken on its other side
    let (vp, slider) = handles(&h, id);
    let (x, s) = (at(&h, vp), at(&h, slider));
    let away = s + (s - x).normalized() * 3.0;
    let middle = at(&h, bb.center());
    drag(&mut h, away, away.lerp(middle, 0.5));
    settle(&mut h);
    assert!((45.0..53.0).contains(&deep(&h)) && is_near(handles(&h, id).0, vp, 1e-6), "{} deep", deep(&h));
}

/// #184: a second click on an extruded object shows the circle that turns its extrusion: a drag
/// inside it tilts the extrusion, the far face with the pointer, and a drag along it turns the
/// extrusion around the object. The next click shows the vanishing point again, and so does
/// taking the tool again.
#[test]
#[ignore]
fn visual_issue_184_turning_an_extrusion() {
    let mut h = extrude_harness();
    let id = square_at(&mut h, (200.0, 300.0), 120.0, (240, 160, 40));
    let (p, q) = (scr(&h, (260.0, 360.0)), scr(&h, (420.0, 240.0)));
    drag(&mut h, p, q);
    settle(&mut h);
    let turning = |h: &Harness<'_, AnyVectorApp>| h.state().doc().unwrap().rotate_mode;
    let far = |h: &Harness<'_, AnyVectorApp>| {
        let o = extruded(h, id);
        o.effects.extrude.as_ref().unwrap().far(extrude::base_box(&o).unwrap()) * Point::new(260.0, 360.0)
    };
    assert!(!turning(&h));
    click(&mut h, p);
    settle(&mut h);
    assert!(turning(&h));
    save(&mut h, "issue_184_06_circle");
    let (n, before) = (undo_steps(&h), far(&h));
    // right and down: the far face too
    drag(&mut h, p, p + egui::vec2(30.0, 20.0));
    settle(&mut h);
    let e = extrusion(&h, id).unwrap();
    assert_eq!(e.rotation.map(|a| a.round()), [16.0, 24.0, 0.0]);
    assert!(far(&h).x > before.x + 5.0 && far(&h).y > before.y + 5.0, "{before:?}, {:?}", far(&h));
    assert_eq!(undo_steps(&h), n + 1);
    save(&mut h, "issue_184_07_tilted");
    undo(&mut h);
    settle(&mut h);
    // a front one comes toward the viewer: its face goes with the pointer as well
    extrude::edit(h.state_mut().doc_mut().unwrap().doc.find_mut(id).unwrap(), |e, bb| e.set_kind(bb, 1));
    h.state_mut().doc_mut().unwrap().history.touch();
    settle(&mut h);
    let before = far(&h);
    drag(&mut h, p, p + egui::vec2(30.0, 20.0));
    settle(&mut h);
    assert!(far(&h).x > before.x + 5.0 && far(&h).y > before.y + 5.0, "{before:?}, {:?}", far(&h));
    save(&mut h, "issue_184_08_tilted_front");
    undo(&mut h);
    settle(&mut h);

    // along the circle, a quarter turn: the vanishing point goes round the object
    let vp = handles(&h, id).0;
    let c = scr(&h, (260.0, 360.0));
    let r = c.distance(circle_edge(&h, id));
    let around = |deg: f32| c + egui::Vec2::angled(deg.to_radians()) * r;
    move_to(&mut h, around(0.0));
    h.step();
    press(&mut h, around(0.0), true);
    h.step();
    for k in 1..=9 {
        move_to(&mut h, around(k as f32 * 10.0));
        h.step();
    }
    save(&mut h, "issue_184_09_turning");
    press(&mut h, around(90.0), false);
    settle(&mut h);
    let e = extrusion(&h, id).unwrap();
    assert!((e.rotation[2] - 90.0).abs() < 1.0 && e.rotation[..2] == [0.0; 2], "{:?}", e.rotation);
    let v = vp - Point::new(260.0, 360.0);
    assert!(is_near(handles(&h, id).0, Point::new(260.0 - v.y, 360.0 + v.x), 4.0), "clockwise on the page: {vp:?}, {:?}", handles(&h, id).0);

    click(&mut h, p);
    settle(&mut h);
    assert!(!turning(&h));
    click(&mut h, p);
    settle(&mut h);
    assert!(turning(&h));
    h.state_mut().set_tool(ToolId::Pick);
    assert!(!turning(&h), "the Pick tool starts with its own first handles");
    h.state_mut().set_tool(ToolId::Extrude);
    settle(&mut h);
    assert!(!turning(&h));
}

/// The rightmost point of the circle that turns the extrusion of an object, on the screen.
fn circle_edge(h: &Harness<'_, AnyVectorApp>, id: u64) -> egui::Pos2 {
    let (d, bb) = (h.state().doc().unwrap(), extrude::base_box(&extruded(h, id)).unwrap());
    d.to_screen(bb.center() + kurbo::Vec2::new(crate::tools::extrude::circle(d, bb), 0.0))
}

/// The types of an extrusion, as their lists name them.
const TYPES: [&str; 6] = ["Small Back", "Small Front", "Big Back", "Big Front", "Back Parallel", "Front Parallel"];

/// Opens a list of the property bar.
fn open_list(h: &mut Harness<'_, AnyVectorApp>, id: &str) {
    let p = on_bar(h, id).center();
    click(h, p);
    settle(h);
}

/// #184: the property bar shows and changes the depth in percent, the type and the vanishing
/// point, measured from the ruler's origin; each change leaves the rest as it is. The list of
/// types shows a picture of each, in both themes, and its field the one of the object's type.
#[test]
#[ignore]
fn visual_issue_184_the_property_bar() {
    let mut h = extrude_harness();
    h.state_mut().doc_mut().unwrap().doc.settings.unit = vector_core::units::Unit::Points;
    let id = square_at(&mut h, (200.0, 300.0), 120.0, (60, 120, 220));
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    settle(&mut h);
    assert_eq!(shown_on_bar(&h, "bb7f7a77"), "", "no extrusion, no depth");
    let (p, q) = (scr(&h, (260.0, 360.0)), scr(&h, (440.0, 240.0)));
    drag(&mut h, p, q);
    settle(&mut h);
    assert_eq!(shown_on_bar(&h, "bb7f7a77"), "20");
    let vp = handles(&h, id).0;
    let n = undo_steps(&h);
    type_on_bar(&mut h, "bb7f7a77", "60");
    let depth = |h: &Harness<'_, AnyVectorApp>| extrusion(h, id).unwrap().percent().map(f64::round);
    assert_eq!((depth(&h), undo_steps(&h)), (Some(60.0), n + 1));
    assert!(is_near(handles(&h, id).0, vp, 1e-6));
    save(&mut h, "issue_184_10_depth");

    // the types, by their pictures
    for (i, light) in [false, true].into_iter().enumerate() {
        let was = std::mem::replace(&mut h.state_mut().settings.theme_name, if light { "Light" } else { "Dark" }.into());
        settle(&mut h);
        open_list(&mut h, "f43e12b3");
        save(&mut h, &format!("issue_184_{}_types", 11 + i));
        assert!(TYPES.iter().all(|t| has_label(&h, t)));
        close_menu(&mut h);
        h.state_mut().settings.theme_name = was;
        settle(&mut h);
        h.state_mut().doc_mut().unwrap().selection = vec![id];
    }
    let pick = |h: &mut Harness<'_, AnyVectorApp>, name: &str| {
        open_list(h, "f43e12b3");
        let p = text_pos(h, name, 0.0);
        click(h, p);
        settle(h);
    };
    for (kind, name) in TYPES.iter().enumerate().skip(1) {
        pick(&mut h, name);
        assert_eq!(extrusion(&h, id).unwrap().kind as usize, kind);
        assert!(is_near(handles(&h, id).0, vp, 1e-6), "{name}");
        assert_eq!(depth(&h), if kind < 4 { Some(60.0) } else { None });
        assert_eq!(shown_on_bar(&h, "bb7f7a77"), if kind < 4 { "60" } else { "" }, "{name}");
        save(&mut h, &format!("issue_184_13_type_{kind}"));
    }
    pick(&mut h, "Small Back");
    assert_eq!(depth(&h), Some(20.0), "a parallel one has no depth to keep");

    // the vanishing point from the ruler's origin, one coordinate at a time
    h.state_mut().doc_mut().unwrap().doc.settings.ruler_origin = Point::new(100.0, 50.0);
    settle(&mut h);
    let shown = shown_on_bar(&h, "7942470e");
    let (x, y) = (format!("{:.0}", vp.x - 100.0), format!("{:.0}", vp.y - 50.0));
    assert!(shown.contains(&x) && shown.contains(&y), "{shown}: {x}, {y}");
    let r = on_bar(&h, "7942470e");
    type_at(&mut h, egui::pos2(r.right() - 30.0, r.top() + r.height() * 0.25), "20");
    assert!(is_near(handles(&h, id).0, Point::new(120.0, vp.y), 1e-3), "{:?}", handles(&h, id).0);
    let r = on_bar(&h, "7942470e");
    type_at(&mut h, egui::pos2(r.right() - 30.0, r.top() + r.height() * 0.75), "480");
    assert!(is_near(handles(&h, id).0, Point::new(120.0, 530.0), 1e-3), "{:?}", handles(&h, id).0);
    assert_eq!(depth(&h), Some(20.0));
    save(&mut h, "issue_184_14_coordinates");
}

/// The middle of a text of the window, right of `x`.
fn text_pos(h: &Harness<'_, AnyVectorApp>, text: &str, x: f32) -> egui::Pos2 {
    let mut all = vec![];
    texts_drawn(h, &mut all);
    all.into_iter().find(|(t, at)| t == text && at.left() > x).unwrap_or_else(|| panic!("no {text}")).1.center()
}

/// #184: the docker shows and changes the same values as the property bar, and its list of types
/// has the pictures too. The figure that turns the extrusion goes the way of the pointer, as the
/// page does, and one drag is one undo step.
#[test]
#[ignore]
fn visual_issue_184_the_docker() {
    let mut h = extrude_harness();
    h.state_mut().doc_mut().unwrap().doc.settings.unit = vector_core::units::Unit::Points;
    h.state_mut().dockers.show(crate::dockers::DockerId::Extrude);
    let id = square_at(&mut h, (200.0, 300.0), 120.0, (60, 120, 220));
    settle(&mut h);
    let (p, q) = (scr(&h, (260.0, 360.0)), scr(&h, (440.0, 240.0)));
    drag(&mut h, p, q);
    settle(&mut h);
    h.state_mut().doc_mut().unwrap().doc.settings.ruler_origin = Point::new(100.0, 50.0);
    settle(&mut h);
    let vp = handles(&h, id).0;
    save(&mut h, "issue_184_15_docker");
    // (the fields are below their labels)
    let x = h.state().doc().unwrap().canvas_rect.right();
    let under = |h: &Harness<'_, AnyVectorApp>, label: &str| text_pos(h, label, x) + egui::vec2(20.0, 22.0);
    let p = under(&h, "Depth:");
    type_at(&mut h, p, "45");
    assert_eq!(extrusion(&h, id).unwrap().percent().map(f64::round), Some(45.0));
    assert!(is_near(handles(&h, id).0, vp, 1e-6));
    for (typed, depth) in [("20.5", 20.0), ("7", 7.0), ("45", 45.0)] {
        let p = under(&h, "Depth:");
        type_at(&mut h, p, typed);
        assert_eq!(extrusion(&h, id).unwrap().percent().map(f64::round), Some(depth), "{typed}");
    }
    let (n, p) = (undo_steps(&h), under(&h, "Depth:"));
    drag(&mut h, p, p + egui::vec2(20.0, 0.0));
    settle(&mut h);
    assert!(extrusion(&h, id).unwrap().percent().is_some_and(|d| d > 50.0), "{:?}", extrusion(&h, id).unwrap().percent());
    assert_eq!(undo_steps(&h), n + 1, "one step for the drag");
    undo(&mut h);
    settle(&mut h);
    let p = under(&h, "X:");
    type_at(&mut h, p, "20");
    assert!(is_near(handles(&h, id).0, Point::new(120.0, vp.y), 1e-3), "{:?}", handles(&h, id).0);
    let p = text_pos(&h, "Object center", x);
    click(&mut h, p);
    settle(&mut h);
    let p = under(&h, "Y:");
    type_at(&mut h, p, "-200");
    assert!(is_near(handles(&h, id).0, Point::new(120.0, 160.0), 1e-3), "{:?}", handles(&h, id).0);
    assert_eq!(extrusion(&h, id).unwrap().percent().map(f64::round), Some(45.0));

    let p = text_pos(&h, "Small Back", x);
    click(&mut h, p);
    settle(&mut h);
    save(&mut h, "issue_184_16_docker_types");
    let p = text_pos(&h, "Big Back", x);
    click(&mut h, p);
    settle(&mut h);
    assert_eq!(extrusion(&h, id).unwrap().kind, 2);
    assert!(is_near(handles(&h, id).0, Point::new(120.0, 160.0), 1e-3));

    // the rotation page: the figure dragged down
    h.state_mut().dockers.ui.ex_tab = 1;
    settle(&mut h);
    let (n, from) = (undo_steps(&h), text_pos(&h, "Rotation values", x) - egui::vec2(0.0, 100.0));
    drag(&mut h, from, from + egui::vec2(0.0, 30.0));
    settle(&mut h);
    let e = extrusion(&h, id).unwrap();
    assert!(e.rotation[0] > 10.0 && e.rotation[1..] == [0.0; 2], "{:?}", e.rotation);
    assert_eq!(undo_steps(&h), n + 1, "one step for the drag");
    save(&mut h, "issue_184_17_docker_rotation");
}

/// #184: the panels of the property bar. With Solid fill and Shade the extrusion has colors of its
/// own, and the ones of the object with Use object fill; a drag of the figure that turns it is one
/// undo step.
#[test]
#[ignore]
fn visual_issue_184_the_panels() {
    let mut h = extrude_harness();
    let id = square_at(&mut h, (200.0, 300.0), 120.0, (60, 120, 220));
    let (p, q) = (scr(&h, (260.0, 360.0)), scr(&h, (480.0, 240.0)));
    drag(&mut h, p, q);
    settle(&mut h);
    let sides = |h: &Harness<'_, AnyVectorApp>| extrude::faces(&extruded(h, id)).behind.iter().skip(1).flat_map(|f| f.fill.iter().map(|a| a.1.clone()).collect::<Vec<_>>()).collect::<Vec<_>>();
    let blue = Color::rgb(60, 120, 220);
    let panel = |h: &mut Harness<'_, AnyVectorApp>, button: &str, row: &str| {
        open_list(h, button);
        let p = text_pos(h, row, 0.0);
        click(h, p);
        settle(h);
    };
    panel(&mut h, "a36ae227", "Solid fill");
    save(&mut h, "issue_184_25_colors");
    close_menu(&mut h);
    crate::exec::apply_color(h.state_mut(), Some(GREEN), false);
    settle(&mut h);
    assert!(sides(&h).len() == 4 && sides(&h).iter().all(|p| *p == extrude::Paint::Solid(blue)), "{:?}", sides(&h));
    save(&mut h, "issue_184_26_solid");
    panel(&mut h, "a36ae227", "Shade");
    close_menu(&mut h);
    assert!(sides(&h).iter().all(|p| matches!(p, extrude::Paint::Fade([(_, a), (_, b)]) if *a == blue && b.r < blue.r)), "{:?}", sides(&h));
    save(&mut h, "issue_184_27_shade");
    panel(&mut h, "a36ae227", "Use object fill");
    close_menu(&mut h);
    assert!(sides(&h).iter().all(|p| *p == extrude::Paint::Solid(GREEN)), "{:?}", sides(&h));

    open_list(&mut h, "6fefe159");
    let (n, p) = (undo_steps(&h), text_pos(&h, "Rotation values", 0.0) + egui::vec2(20.0, -100.0));
    drag(&mut h, p, p + egui::vec2(-25.0, 0.0));
    settle(&mut h);
    assert_eq!(extrusion(&h, id).unwrap().rotation.map(f64::round), [0.0, -20.0, 0.0]);
    assert_eq!(undo_steps(&h), n + 1, "one step for the drag");
    save(&mut h, "issue_184_28_rotation");
}

/// #184: the presets show the picture of their type. One saved by an older version, which gave
/// extrusions no size, is seen on a group too.
#[test]
#[ignore]
fn visual_issue_184_the_presets() {
    let mut h = extrude_harness();
    let id = square_at(&mut h, (200.0, 300.0), 80.0, (60, 120, 220));
    let second = square_at(&mut h, (300.0, 340.0), 80.0, (240, 160, 40));
    h.state_mut().doc_mut().unwrap().selection = vec![id, second];
    run_cmd(&mut h, Cmd::Group);
    let group = sel(&h)[0];
    let kinds: Vec<(String, String)> = TYPES.iter().enumerate().map(|(k, n)| {
        let e = ExtrudeEffect { kind: k as u8, ..Default::default() };
        let mut v = serde_json::to_value(&e).unwrap();
        v.as_object_mut().unwrap().remove("scale");
        (format!("My {}", n.to_lowercase()), v.to_string())
    }).collect();
    let presets = &mut h.state_mut().settings.topts;
    presets.presets.insert("Extrude".into(), kinds);
    presets.preset_sel.remove("Extrude");
    settle(&mut h);
    open_list(&mut h, "60c9692d");
    save(&mut h, "issue_184_18_presets");
    click_label(&mut h, "My small front");
    settle(&mut h);
    let e = extrusion(&h, group).expect("an extrusion");
    assert_eq!((e.kind, e.scale), (1, Some(0.7)));
    assert!(!extrude::faces(&extruded(&h, group)).front.is_empty());
    save(&mut h, "issue_184_19_preset_on_a_group");
}

/// The page as it is printed.
fn page_image(h: &Harness<'_, AnyVectorApp>) -> Vec<u8> {
    let d = h.state().doc().unwrap();
    vector_render::render_page_image(&d.doc, 0, 96.0, Some(Color::WHITE), None, true).unwrap().data().to_vec()
}

/// How many pixels of two pictures of the page are clearly different.
fn changed(a: &[u8], b: &[u8]) -> usize {
    a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 90)).count()
}

/// #184: Break Apart (Ctrl+K) separates the extrusion of an object: its faces become curves in a
/// group behind the object, or in front of it, with the contour and the shadow it has in their
/// places; the object stays what it is and the page looks the same. The Object menu and the
/// right-click menus say so. It is one undo step, and the next Break Apart breaks the object.
#[test]
#[ignore]
fn visual_issue_184_break_extrude_group_apart() {
    use egui_kittest::kittest::Queryable;
    let mut h = extrude_harness();
    let below = square_at(&mut h, (90.0, 190.0), 60.0, (240, 200, 60));
    let word = text_at(&mut h, "Abc", 110.0, (120.0, 260.0));
    let above = square_at(&mut h, (300.0, 230.0), 50.0, (120, 200, 90));
    let parts = [square_at(&mut h, (120.0, 420.0), 60.0, (60, 120, 220)), square_at(&mut h, (200.0, 440.0), 60.0, (220, 60, 60))];
    h.state_mut().doc_mut().unwrap().selection = parts.to_vec();
    run_cmd(&mut h, Cmd::Group);
    let group = sel(&h)[0];
    for (id, kind, to) in [(word, 0, (420.0, 40.0)), (group, 1, (330.0, 560.0))] {
        let o = h.state_mut().doc_mut().unwrap().doc.find_mut(id).unwrap();
        let bb = extrude::base_box(o).unwrap();
        let mut e = ExtrudeEffect::toward(o, bb, to.into());
        e.set_kind(bb, kind);
        o.effects.extrude = Some(e);
    }
    let blue = Fill::Solid(Color::rgb(60, 120, 220));
    let o = h.state_mut().doc_mut().unwrap().doc.find_mut(word).unwrap();
    o.style.fill = blue.clone();
    o.style.outline = vector_core::Outline { width: 1.0, color: Some(Color::rgb(10, 30, 90)), ..Default::default() };
    o.effects.contour = Some(ContourEffect { dir: ContourDir::Outside, steps: 1, offset: 5.0, end_fill: RED, ..Default::default() });
    o.effects.drop_shadow = Some(vector_core::object::DropShadow { offset: kurbo::Vec2::new(25.0, 30.0), feather: 4.0, ..Default::default() });
    let d = h.state_mut().doc_mut().unwrap();
    d.selection = vec![word];
    d.history.touch();
    h.state_mut().set_tool(ToolId::Pick);
    settle(&mut h);
    let rows = |h: &Harness<'_, AnyVectorApp>, label: &str| h.query_all_by_label_contains(label).count();
    open_menu(&mut h, "Object");
    settle(&mut h);
    assert_eq!(rows(&h, "Break Extrude Group Apart"), 1);
    save(&mut h, "issue_184_20_menu");
    close_menu(&mut h);
    let (before, n, was) = (page_image(&h), undo_steps(&h), h.state().doc().unwrap().doc.clone());

    // a word with everything: the shadow, the extrusion and the contour behind it
    h.state_mut().doc_mut().unwrap().selection = vec![word];
    settle(&mut h);
    key_tap(&mut h, egui::Key::K, None, CTRL);
    settle(&mut h);
    let ids = page_ids(&h);
    assert_eq!((ids.len(), ids[0], ids[4], ids[5], ids[6]), (7, below, word, above, group));
    assert!(matches!(kind_of(&h, ids[1]), ObjKind::Image(_)), "the shadow");
    let sides = match kind_of(&h, ids[2]) {
        ObjKind::Group(c) => c,
        k => panic!("{k:?}"),
    };
    assert!(sides.len() > 10 && sides.iter().all(|o| matches!(o.kind, ObjKind::Path(_)) && o.style.fill == blue), "the sides of three letters");
    assert!(matches!(kind_of(&h, ids[3]), ObjKind::Path(_) | ObjKind::Group(_)) && ids[1..5] == sel(&h)[..], "the contour, and all of them selected");
    let o = extruded(&h, word);
    assert!(matches!(o.kind, ObjKind::Text(_)) && o.effects == Default::default(), "still a word");
    assert_eq!((undo_steps(&h), changed(&before, &page_image(&h))), (n + 1, 0), "it looks the same");
    save(&mut h, "issue_184_21_word_apart");
    undo(&mut h);
    settle(&mut h);
    assert!(h.state().doc().unwrap().doc.pages == was.pages);

    // the group from its right-click menu, on a side in front of it
    h.state_mut().doc_mut().unwrap().selection.clear();
    settle(&mut h);
    let far = {
        let o = extruded(&h, group);
        let bb = extrude::base_box(&o).unwrap();
        o.effects.extrude.as_ref().unwrap().far(bb) * Point::new(200.0 + 55.0, 440.0 + 55.0)
    };
    let p = at(&h, far);
    right_click(&mut h, p);
    settle(&mut h);
    assert_eq!((sel(&h), rows(&h, "Break Extrude Group Apart"), rows(&h, "Apart")), (vec![group], 1, 1));
    save(&mut h, "issue_184_22_right_click");
    let p = text_pos(&h, "Break Extrude Group Apart", 0.0);
    click(&mut h, p);
    settle(&mut h);
    let ids = page_ids(&h);
    assert_eq!((ids.len(), ids[3]), (5, group), "in front of the group");
    assert!(matches!(kind_of(&h, ids[4]), ObjKind::Group(c) if c.len() > 4));
    assert_eq!((undo_steps(&h), changed(&before, &page_image(&h))), (n + 1, 0));
    // moved away from it
    h.state_mut().doc_mut().unwrap().selection = vec![ids[4]];
    run_cmd(&mut h, Cmd::Nudge(180.0, 0.0));
    // (the Objects docker lists the sides as a group over the one they come from)
    h.state_mut().dockers.show(crate::dockers::DockerId::Objects);
    settle(&mut h);
    save(&mut h, "issue_184_23_group_apart");
    // and nothing more to break off the group
    h.state_mut().doc_mut().unwrap().selection = vec![group];
    settle(&mut h);
    open_menu(&mut h, "Object");
    settle(&mut h);
    assert_eq!(rows(&h, "Break Extrude Group Apart"), 0);
    close_menu(&mut h);
}

/// #184: the tool works alike on text, a group, a PowerClip and an object with a perspective: each
/// is extruded, shows its handles, and lets its depth be dragged; a click on the extrusion of one
/// selects it. With Ctrl the vanishing point stays on steps of the constrain angle.
#[test]
#[ignore]
fn visual_issue_184_every_kind_of_object() {
    let mut h = extrude_harness();
    let word = text_at(&mut h, "Word", 70.0, (60.0, 200.0));
    let parts = [square_at(&mut h, (330.0, 140.0), 50.0, (60, 120, 220)), square_at(&mut h, (400.0, 160.0), 50.0, (220, 60, 60))];
    h.state_mut().doc_mut().unwrap().selection = parts.to_vec();
    run_cmd(&mut h, Cmd::Group);
    let group = sel(&h)[0];
    let d = h.state_mut().doc_mut().unwrap();
    let square = |d: &mut crate::docview::DocView, at: (f64, f64), w: f64, c: Color, line: f64| {
        let st = Style { fill: Fill::Solid(c), outline: vector_core::Outline { width: line, color: (line > 0.0).then_some(Color::BLACK), ..Default::default() }, ..Default::default() };
        Object::new(d.doc.new_id(), ObjKind::Rect(RectShape { w, h: w, radii: [0.0; 4], corner: CornerType::default() }), Affine::translate(at), st)
    };
    let (frame, inside) = (square(d, (80.0, 380.0), 100.0, Color::rgb(240, 200, 60), 2.0), square(d, (140.0, 350.0), 80.0, Color::rgb(60, 160, 90), 0.0));
    let clip = Object::new(d.doc.new_id(), ObjKind::PowerClip { frame: Box::new(frame), contents: vec![inside] }, Affine::IDENTITY, Style::default());
    let mut warped = square(d, (330.0, 380.0), 110.0, Color::rgb(150, 90, 200), 1.0);
    assert!(warped.add_perspective());
    let c = warped.perspective_corners().unwrap().1;
    assert!(warped.set_perspective_corners([c[0], Point::new(c[1].x, c[1].y + 35.0), Point::new(c[2].x, c[2].y - 25.0), c[3]]));
    let (clip_id, warped_id) = (clip.id, warped.id);
    d.add_objects("test", vec![clip, warped]);
    d.selection.clear();
    settle(&mut h);
    // toward the middle of the page, from a point on each
    for (id, from) in [(word, (75.0, 180.0)), (group, (350.0, 160.0)), (clip_id, (100.0, 400.0)), (warped_id, (380.0, 430.0))] {
        let n = undo_steps(&h);
        let (p, q) = (scr(&h, from), scr(&h, (270.0, 290.0)));
        drag(&mut h, p, q);
        settle(&mut h);
        assert!(is_near(handles(&h, id).0, Point::new(270.0, 290.0), 1.0), "{:?}", handles(&h, id).0);
        assert_eq!((sel(&h), undo_steps(&h)), (vec![id], n + 1));
        // half of the way
        let (vp, slider) = handles(&h, id);
        let half = extrude::base_box(&extruded(&h, id)).unwrap().center().lerp(vp, 0.5);
        let (p, q) = (at(&h, slider), at(&h, half));
        drag(&mut h, p, q);
        settle(&mut h);
        assert!(extrusion(&h, id).unwrap().percent().is_some_and(|d| (d - 50.0).abs() < 3.0), "{:?}", extrusion(&h, id).unwrap().percent());
        assert_eq!(undo_steps(&h), n + 2);
    }
    h.state_mut().doc_mut().unwrap().selection = vec![word, group, clip_id, warped_id];
    save(&mut h, "issue_184_24_every_kind");
    // a click on a side
    h.state_mut().set_tool(ToolId::Pick);
    for id in [word, group, clip_id, warped_id] {
        h.state_mut().doc_mut().unwrap().selection.clear();
        settle(&mut h);
        let o = extruded(&h, id);
        let side = kurbo::Shape::bounding_box(&extrude::faces(&o).behind.last().unwrap().fill[0].0);
        let on = [0.5, 0.3, 0.7, 0.1, 0.9].iter().flat_map(|x| [0.5, 0.3, 0.7, 0.1, 0.9].map(|y| Point::new(side.x0 + side.width() * x, side.y0 + side.height() * y))).find(|p| {
            let d = h.state().doc().unwrap();
            extrude::hit(&o, *p, 0.0) && !d.doc.hit_body(d.doc.find(id).unwrap(), *p, 2.0, true)
        });
        let p = at(&h, on.expect("a point on the side alone"));
        click(&mut h, p);
        settle(&mut h);
        assert_eq!(sel(&h), [id]);
    }

    // Ctrl, and a locked object
    h.state_mut().set_tool(ToolId::Extrude);
    h.state_mut().settings.constrain_angle = 15.0;
    let one = square_at(&mut h, (300.0, 560.0), 80.0, (60, 120, 220));
    settle(&mut h);
    let (p, q) = (scr(&h, (340.0, 600.0)), scr(&h, (440.0, 605.0)));
    drag_mods(&mut h, p, q, CTRL);
    settle(&mut h);
    let vp = handles(&h, one).0;
    assert!((vp.y - 600.0).abs() < 0.01 && vp.x > 435.0, "{vp:?}");
    let e = extrusion(&h, one);
    let n = undo_steps(&h);
    h.state_mut().doc_mut().unwrap().doc.find_mut(one).unwrap().locked = true;
    settle(&mut h);
    drag(&mut h, p, p + egui::vec2(-40.0, -90.0));
    settle(&mut h);
    assert_eq!((extrusion(&h, one), undo_steps(&h)), (e, n));
    // and one in a locked group, selected in it: no handle to drag
    let d = h.state_mut().doc_mut().unwrap();
    d.doc.find_mut(group).unwrap().locked = true;
    let o = d.doc.find_mut(parts[0]).unwrap();
    let e = ExtrudeEffect::toward(o, extrude::base_box(o).unwrap(), Point::new(300.0, 60.0));
    o.effects.extrude = Some(e.clone());
    d.selection = vec![parts[0]];
    settle(&mut h);
    let p = scr(&h, (300.0, 60.0));
    drag(&mut h, p, p + egui::vec2(-40.0, 90.0));
    settle(&mut h);
    assert_eq!((extrusion(&h, parts[0]), undo_steps(&h)), (Some(e), n));
}
