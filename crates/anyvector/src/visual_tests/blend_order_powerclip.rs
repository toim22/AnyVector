//! Blend steps, the Order commands, PowerClip fills and shaping (#167, #177, #185, #188).

use super::*;
use vector_core::ops::Shaping;

const RED: Color = Color::rgb(220, 40, 40);
const BLUE: Color = Color::rgb(40, 90, 220);
const ORANGE: Color = Color::rgb(245, 150, 30);
const YELLOW: Color = Color::rgb(250, 220, 0);
const GRAY: Color = Color::rgb(190, 190, 190);

/// A new drawing with the Pick tool and snapping off, so that a drag ends where the pointer is.
fn pick_doc<'a>() -> Harness<'a, AnyVectorApp> {
    let mut h = doc_harness();
    h.state_mut().doc_mut().unwrap().doc.settings.snap_off = true;
    h.state_mut().set_tool(crate::tools::ToolId::Pick);
    h
}

fn solid(c: Color) -> Style {
    Style { fill: Fill::Solid(c), ..Style::default() }
}

fn add(h: &mut Harness<'_, AnyVectorApp>, kind: ObjKind, at: (f64, f64), c: Color) -> u64 {
    let d = h.state_mut().doc_mut().unwrap();
    let id = d.doc.new_id();
    d.add_objects("test", vec![Object::new(id, kind, Affine::translate(at), solid(c))]);
    id
}

fn add_rect(h: &mut Harness<'_, AnyVectorApp>, at: (f64, f64), size: (f64, f64), c: Color) -> u64 {
    add(h, ObjKind::Rect(RectShape { w: size.0, h: size.1, radii: [0.0; 4], corner: CornerType::default() }), at, c)
}

fn select(h: &mut Harness<'_, AnyVectorApp>, ids: &[u64]) {
    h.state_mut().doc_mut().unwrap().selection = ids.to_vec();
    h.step();
}

fn obj(h: &Harness<'_, AnyVectorApp>, id: u64) -> Object {
    h.state().doc().unwrap().doc.find(id).unwrap_or_else(|| panic!("object {id} is gone")).clone()
}

/// The objects of the page, bottom to top.
fn stack(h: &Harness<'_, AnyVectorApp>) -> Vec<u64> {
    h.state().doc().unwrap().page_ref().all_objects().map(|o| o.id).collect()
}

fn message(h: &Harness<'_, AnyVectorApp>) -> Option<String> {
    h.state().message.as_ref().map(|m| m.text.clone())
}

/// How many steps can be undone.
fn undo_steps(h: &Harness<'_, AnyVectorApp>) -> usize {
    h.state().doc().unwrap().history.undo_labels().len()
}

/// Press the button `id` of the property bar shown now, as a click on it does.
fn bar_button(h: &mut Harness<'_, AnyVectorApp>, id: &str) {
    let app = h.state_mut();
    let bar = crate::propbar::bar_for(app).and_then(crate::ui::bar).expect("no property bar");
    let it = bar.items.iter().find(|i| i.id.starts_with(id)).unwrap_or_else(|| panic!("{id} isn't on the bar {}", bar.id));
    assert!(crate::cmdbar::enabled(app, it, crate::ui::context_bit(app)), "{id} is off");
    crate::cmdbar::run(app, it);
    h.step();
}

/// Choose an entry of a submenu of the menu bar by clicking its way there. A row's name holds its
/// shortcut or the arrow of its submenu too.
fn menu_entry(h: &mut Harness<'_, AnyVectorApp>, menu: &str, path: &[&str]) {
    use egui_kittest::kittest::{NodeT, Queryable};
    open_menu(h, menu);
    settle(h);
    for p in path {
        let row = |l: &str| l == *p || l.strip_prefix(p).is_some_and(|rest| rest.starts_with([' ', '\n']) || !rest.is_ascii());
        let at = h.query_all_by_label_contains(p).find(|n| n.accesskit_node().label().is_some_and(|l| row(&l))).unwrap_or_else(|| panic!("no '{p}' in the menu {menu}")).rect().center();
        click(h, at);
        settle(h);
    }
}

// ---- Front Minus Back and Back Minus Front (#177) ----

/// The report's three rectangles: red at the back, blue over its corner, an orange one apart.
fn minus_doc<'a>() -> (Harness<'a, AnyVectorApp>, [u64; 3]) {
    let mut h = pick_doc();
    let orange = add_rect(&mut h, (80.0, 420.0), (140.0, 90.0), ORANGE);
    let red = add_rect(&mut h, (120.0, 120.0), (240.0, 140.0), RED);
    let blue = add_rect(&mut h, (240.0, 190.0), (220.0, 180.0), BLUE);
    (h, [orange, red, blue])
}

/// The property bar, the Object menu, the Shaping docker and the command itself (shortcuts and
/// scripts run it) leave the same one object, whatever the bar's Leave Original toggles say; it
/// stays selected and one undo brings everything back.
#[test]
#[ignore]
fn front_and_back_minus_leave_one_object_from_everywhere() {
    let (mut h, [orange, red, blue]) = minus_doc();
    let area = |h: &Harness<'_, AnyVectorApp>, id| kurbo::Shape::area(&obj(h, id).world_path()).abs();
    let overlap = 120.0 * 70.0;
    for (op, id, entry, kept, color, size) in [
        (Shaping::FrontMinusBack, "49d4605c", "Front Minus Back", blue, BLUE, 220.0 * 180.0 - overlap),
        (Shaping::BackMinusFront, "f64b0582", "Back Minus Front", red, RED, 240.0 * 140.0 - overlap),
    ] {
        for way in ["bar", "menu", "docker", "command"] {
            for leave in [true, false] {
                h.state_mut().ts.leave_source = leave;
                h.state_mut().ts.leave_target = leave;
                select(&mut h, &[red, blue]);
                match way {
                    "bar" => bar_button(&mut h, id),
                    "menu" => menu_entry(&mut h, "Object", &["Shaping", entry]),
                    "docker" => {
                        h.state_mut().dockers.show(crate::dockers::DockerId::Shape);
                        h.state_mut().ts.shaping_op = if op == Shaping::FrontMinusBack { 4 } else { 5 };
                        settle(&mut h);
                        click_label(&mut h, "Apply");
                    }
                    _ => run_cmd(&mut h, Cmd::Shaping(op)),
                }
                settle(&mut h);
                let what = format!("{entry}, {way}, leave {leave}");
                assert_eq!(stack(&h), vec![orange, kept], "{what}");
                assert_eq!(sel(&h), vec![kept], "{what}");
                assert!((area(&h, kept) - size).abs() < 1.0, "{what}: {}", area(&h, kept));
                assert_eq!(obj(&h, kept).style.fill, Fill::Solid(color), "{what}");
                if way == "bar" && leave {
                    save(&mut h, &format!("177_{}", entry.to_lowercase().replace(' ', "_")));
                }
                run_cmd(&mut h, Cmd::Undo);
                settle(&mut h);
                assert_eq!(stack(&h), vec![orange, red, blue], "{what}: one undo");
                assert!(matches!(obj(&h, kept).kind, ObjKind::Rect(_)), "{what}: one undo");
            }
        }
    }
}

/// What changes nothing says why and adds no undo step: objects apart, one hidden behind the other,
/// a part of a blend. Objects picked inside a group are cut there.
#[test]
#[ignore]
fn front_and_back_minus_say_why_nothing_changes() {
    let (mut h, [orange, red, blue]) = minus_doc();
    let cover = add_rect(&mut h, (60.0, 60.0), (440.0, 480.0), ORANGE);
    let before = undo_steps(&h);
    for (ids, op, want) in [
        (vec![orange, red], Shaping::FrontMinusBack, crate::exec::NO_OVERLAP),
        (vec![orange, red], Shaping::BackMinusFront, crate::exec::NO_OVERLAP),
        (vec![blue, cover], Shaping::BackMinusFront, "Nothing would be left, so nothing was changed"),
    ] {
        select(&mut h, &ids);
        run_cmd(&mut h, Cmd::Shaping(op));
        assert_eq!(message(&h).as_deref(), Some(want), "{op:?}");
        assert_eq!(stack(&h), vec![orange, red, blue, cover], "{op:?}");
        assert_eq!(undo_steps(&h), before, "{op:?} added an undo step");
    }
    save(&mut h, "177_nothing_left_message");
    // two objects picked inside a group
    select(&mut h, &[red, blue]);
    run_cmd(&mut h, Cmd::Group);
    let g = sel(&h)[0];
    select(&mut h, &[red, blue]);
    run_cmd(&mut h, Cmd::Shaping(Shaping::FrontMinusBack));
    assert_eq!(sel(&h), vec![blue]);
    assert!(matches!(&obj(&h, g).kind, ObjKind::Group(c) if c.len() == 1 && c[0].id == blue));
    run_cmd(&mut h, Cmd::Undo);
    // a part of a blend with an object outside it
    select(&mut h, &[g]);
    run_cmd(&mut h, Cmd::Ungroup);
    let bl = h.state_mut().doc_mut().map(|d| vector_core::ops::create_blend(&mut d.doc, red, blue, 3).unwrap()).unwrap();
    select(&mut h, &[red, cover]);
    run_cmd(&mut h, Cmd::Shaping(Shaping::FrontMinusBack));
    assert!(message(&h).is_some_and(|m| m.contains("break the blend apart")), "{:?}", message(&h));
    assert!(matches!(obj(&h, bl).kind, ObjKind::Blend(_)));
}

// ---- Coloring a PowerClip (#188) ----

fn circle(d: f64) -> ObjKind {
    ObjKind::Ellipse(EllipseShape { w: d, h: d, kind: EllipseKind::Ellipse, start: 0.0, end: 0.0, clockwise: false })
}

/// The report's drawing, selected: a yellow circle inside a blue square (a PowerClip), beside a
/// gray rectangle. The PowerClip, its frame, the circle and the rectangle.
fn clip_doc<'a>() -> (Harness<'a, AnyVectorApp>, [u64; 4]) {
    let mut h = pick_doc();
    let frame = add_rect(&mut h, (120.0, 120.0), (240.0, 240.0), BLUE);
    let inside = add(&mut h, circle(160.0), (240.0, 160.0), YELLOW);
    let rect = add_rect(&mut h, (440.0, 120.0), (120.0, 240.0), GRAY);
    let pc = vector_core::ops::powerclip(&mut h.state_mut().doc_mut().unwrap().doc, &[inside], frame).unwrap();
    select(&mut h, &[pc]);
    (h, [pc, frame, inside, rect])
}

/// All of an object, to see that nothing of it changed.
fn whole(h: &Harness<'_, AnyVectorApp>, id: u64) -> String {
    format!("{:?}", obj(h, id))
}

/// Click a color of the palette; the right button colors the outline.
fn palette_click(h: &mut Harness<'_, AnyVectorApp>, name: &str, button: egui::PointerButton) -> Color {
    let (r, c) = palette_swatch(h, name);
    move_to(h, r.center());
    h.step();
    for down in [true, false] {
        pointer_button(h, r.center(), button, down);
        h.step();
    }
    h.step();
    c
}

fn show_palette(h: &mut Harness<'_, AnyVectorApp>) {
    let s = &mut h.state_mut().settings;
    s.default_palette_visible = true;
    s.show_no_color_well = true;
    s.right_click_outline = true;
    settle(h);
}

/// The report: a palette color on a PowerClip colors its frame, the circle inside stays yellow,
/// also once it is taken out again. The status bar shows the frame's fill and outline.
#[test]
#[ignore]
fn coloring_a_powerclip_changes_only_its_frame() {
    let (mut h, [_, frame, inside, _]) = clip_doc();
    show_palette(&mut h);
    save(&mut h, "188_1_powerclip");
    let (before, was) = (whole(&h, inside), whole(&h, frame));
    let n = undo_steps(&h);
    let status = |h: &Harness<'_, AnyVectorApp>| crate::statusbar::current_fill_outline(h.state());
    assert_eq!(status(&h).0, Some(Fill::Solid(BLUE)), "the status bar shows the frame");
    let red = palette_click(&mut h, "Red", egui::PointerButton::Primary);
    let green = palette_click(&mut h, "Green", egui::PointerButton::Secondary);
    run_cmd(&mut h, Cmd::OutlineWidth(Some(6.0)));
    assert_eq!(fill_of(&h, frame), Fill::Solid(red));
    let ol = outline_of(&h, frame);
    assert_eq!((ol.color, ol.width), (Some(green), 6.0));
    assert_eq!(whole(&h, inside), before, "the circle changed");
    assert_eq!(undo_steps(&h), n + 3, "one undo step each");
    assert_eq!(status(&h), (Some(Fill::Solid(red)), Some((Some(green), 6.0))));
    save(&mut h, "188_2_colored");
    // taken out, the circle is as yellow as it went in
    run_cmd(&mut h, Cmd::PowerClipExtract);
    settle(&mut h);
    assert_eq!(whole(&h, inside), before, "the circle changed");
    save(&mut h, "188_3_extracted");
    for _ in 0..4 {
        run_cmd(&mut h, Cmd::Undo);
    }
    assert_eq!(whole(&h, frame), was, "the undo steps bring the frame back");
}

/// Everything else that sets a fill, an outline, a transparency or an effect does it to the frame
/// too, as one undo step, and leaves what is inside alone.
#[test]
#[ignore]
fn every_way_of_styling_a_powerclip_styles_its_frame() {
    use crate::tools::ToolId;
    let (mut h, [pc, frame, inside, rect]) = clip_doc();
    {
        // what the rectangle gives: orange, a wide red outline, half transparent
        let d = h.state_mut().doc_mut().unwrap();
        let st = &mut d.doc.find_mut(rect).unwrap().style;
        st.fill = Fill::Solid(ORANGE);
        st.outline = vector_core::style::Outline { width: 5.0, color: Some(RED), ..Default::default() };
        st.transparency = vector_core::Transparency::Uniform(50.0);
    }
    let before = whole(&h, inside);
    let plain = whole(&h, frame);
    type Way = (&'static str, fn(&mut Harness<'_, AnyVectorApp>, u64), fn(&Object) -> bool);
    let ways: [Way; 13] = [
        ("the property bar's width", |h, _| crate::propbar::set_outline_width(h.state_mut(), Some(6.0)), |o| o.style.outline.width == 6.0),
        ("the property bar's transparency", |h, _| crate::propbar::edit_sel(h.state_mut(), "Transparency", |o| o.style.transparency = vector_core::Transparency::Uniform(40.0)), |o| {
            o.style.transparency == vector_core::Transparency::Uniform(40.0)
        }),
        (
            "Outline Pen",
            |h, _| {
                run_cmd(h, Cmd::OutlinePen);
                let st = h.state_mut().dialogs.outline_pen.as_mut().expect("no Outline Pen");
                (st.ol.width, st.ol.color) = (9.0, Some(RED));
                h.step();
                click_label(h, "OK");
            },
            |o| (o.style.outline.width, o.style.outline.color) == (9.0, Some(RED)),
        ),
        (
            "the Properties docker",
            |h, _| {
                let app = h.state_mut();
                app.dockers.open.clear();
                app.dockers.show(crate::dockers::DockerId::Properties);
                app.dockers.collapsed = false;
                app.dockers.set_width = Some(320.0);
                (app.dockers.ui.pr.tabbed, app.dockers.ui.pr.summary, app.dockers.ui.pr.tab) = (true, false, 0);
                settle(h);
                save(h, "188_4_properties_outline");
                click_label(h, "Overprint outline");
            },
            |o| o.style.overprint_outline,
        ),
        (
            "the color eyedropper",
            |h, _| {
                h.state_mut().set_tool(ToolId::ColorEyedropper);
                (h.state_mut().ts.eyedrop_color, h.state_mut().ts.eye_apply) = (Some(ORANGE), true);
                pick_click(h, (300.0, 240.0), egui::Modifiers::NONE);
            },
            |o| o.style.fill == Fill::Solid(ORANGE),
        ),
        (
            "the attributes eyedropper",
            |h, _| {
                h.state_mut().set_tool(ToolId::AttributesEyedropper);
                h.state_mut().ts.attr_apply = false;
                pick_click(h, (500.0, 240.0), egui::Modifiers::NONE);
                pick_click(h, (300.0, 240.0), egui::Modifiers::NONE);
            },
            |o| o.style.fill == Fill::Solid(ORANGE) && o.style.outline.width == 5.0 && o.style.transparency == vector_core::Transparency::Uniform(50.0),
        ),
        (
            "Copy Properties From",
            |h, _| {
                h.state_mut().ts.pick_target = Some(crate::tools::PickTarget::CopyProperties { pen: true, color: true, fill: true, text: false });
                pick_click(h, (500.0, 240.0), egui::Modifiers::NONE);
            },
            |o| o.style.fill == Fill::Solid(ORANGE) && o.style.outline.width == 5.0 && o.style.outline.color == Some(RED),
        ),
        (
            "Copy Fill Here",
            |h, rect| {
                let src = obj(h, rect);
                let ids = sel(h);
                let d = h.state_mut().doc_mut().unwrap();
                d.modify("Copy Fill", |doc, _| crate::tools::drop::copy_properties(doc, &src, &ids, crate::tools::drop::Props::FILL));
            },
            |o| o.style.fill == Fill::Solid(ORANGE),
        ),
        (
            "an object style",
            |h, rect| {
                let ids = sel(h);
                let d = h.state_mut().doc_mut().unwrap();
                let style = d.doc.find(rect).unwrap().style.clone();
                d.doc.object_styles = vec![crate::dockers::ostyles::style_from("Warm".into(), 2, &style)];
                select(h, &ids);
                crate::dockers::ostyles::apply_to_selection(h.state_mut(), 0);
                assert_eq!(crate::dockers::ostyles::linked_style(h.state()), Some(0), "the PowerClip isn't linked to the style");
            },
            |o| o.style.fill == Fill::Solid(ORANGE) && o.object_style.as_deref() == Some("Warm"),
        ),
        ("a script", |h, _| crate::scripting::run_script(h.state_mut(), "fill(\"#F5961E\");").unwrap(), |o| o.style.fill == Fill::Solid(ORANGE)),
        (
            "Interactive Fill",
            |h, _| {
                h.state_mut().set_tool(ToolId::InteractiveFill);
                shape_drag(h, (150.0, 240.0), (330.0, 240.0), egui::Modifiers::NONE);
                save(h, "188_5_interactive_fill");
            },
            |o| matches!(o.style.fill, Fill::Gradient(_)),
        ),
        (
            "Interactive Transparency",
            |h, _| {
                h.state_mut().set_tool(ToolId::Transparency);
                shape_drag(h, (150.0, 240.0), (330.0, 240.0), egui::Modifiers::NONE);
                save(h, "188_6_interactive_transparency");
            },
            |o| matches!(o.style.transparency, vector_core::Transparency::Gradient(_)),
        ),
        (
            "Block Shadow",
            |h, _| {
                h.state_mut().set_tool(ToolId::BlockShadow);
                shape_drag(h, (180.0, 340.0), (240.0, 420.0), egui::Modifiers::NONE);
                save(h, "188_7_block_shadow");
            },
            |o| o.effects.block_shadow.is_some(),
        ),
    ];
    for (what, way, done) in ways {
        h.state_mut().set_tool(ToolId::Pick);
        select(&mut h, &[pc]);
        let n = undo_steps(&h);
        way(&mut h, rect);
        settle(&mut h);
        let o = obj(&h, frame);
        assert!(done(&o), "{what} isn't on the frame: {:?} {:?}", o.style, o.effects);
        assert_eq!(whole(&h, inside), before, "{what} changed the contents");
        assert_eq!(undo_steps(&h), n + 1, "{what}: one undo step");
        run_cmd(&mut h, Cmd::Undo);
        assert_eq!(whole(&h, frame), plain, "{what}: undone in one step");
    }
}

/// The shadow given to a PowerClip stays with it when it gets another object, takes the contents of
/// another PowerClip or gives its own back.
#[test]
#[ignore]
fn a_powerclip_keeps_its_shadow_when_its_contents_change() {
    let (mut h, [pc, frame, _, rect]) = clip_doc();
    let shadow = vector_core::object::DropShadow { offset: kurbo::Vec2::new(14.0, 14.0), feather: 6.0, opacity: 70.0, ..Default::default() };
    h.state_mut().doc_mut().unwrap().doc.edit_shown(pc, |o| o.effects.drop_shadow = Some(shadow.clone()));
    let held = |h: &Harness<'_, AnyVectorApp>, id: u64| match obj(h, id).kind {
        ObjKind::PowerClip { contents, .. } => contents.iter().map(|o| o.style.fill.clone()).collect::<Vec<_>>(),
        k => panic!("{}", k.type_name()),
    };
    // PowerClip Inside with a click on it: the rectangle goes in too
    select(&mut h, &[rect]);
    run_cmd(&mut h, Cmd::PowerClipInside);
    pick_click(&mut h, (150.0, 150.0), egui::Modifiers::NONE);
    assert_eq!((sel(&h), held(&h, pc)), (vec![pc], vec![Fill::Solid(YELLOW), Fill::Solid(GRAY)]));
    assert_eq!(obj(&h, pc).cast_shadow(), Some(&shadow));
    // Copy PowerClip From a second one below
    let other = add_rect(&mut h, (120.0, 440.0), (240.0, 160.0), GRAY);
    let c = add(&mut h, circle(100.0), (140.0, 460.0), RED);
    vector_core::ops::powerclip(&mut h.state_mut().doc_mut().unwrap().doc, &[c], other).unwrap();
    select(&mut h, &[pc]);
    run_cmd(&mut h, Cmd::CopyPowerClipFrom);
    pick_click(&mut h, (340.0, 580.0), egui::Modifiers::NONE);
    let pc = sel(&h)[0];
    assert_eq!((held(&h, pc), obj(&h, pc).cast_shadow()), (vec![Fill::Solid(RED)], Some(&shadow)));
    save(&mut h, "188_11_shadow_kept");
    // Extract Contents
    run_cmd(&mut h, Cmd::PowerClipExtract);
    settle(&mut h);
    assert_eq!(obj(&h, frame).effects.drop_shadow, Some(shadow));
    save(&mut h, "188_12_extracted_with_shadow");
}

/// In a group and inside another PowerClip: the group's objects and the outer frame take the
/// color, never what a PowerClip holds. While the contents are edited, a color goes to the one
/// selected there.
#[test]
#[ignore]
fn coloring_groups_and_nested_powerclips() {
    let (mut h, [pc, frame, inside, rect]) = clip_doc();
    show_palette(&mut h);
    let before = whole(&h, inside);
    // a group of the PowerClip and the rectangle
    select(&mut h, &[pc, rect]);
    run_cmd(&mut h, Cmd::Group);
    let red = palette_click(&mut h, "Red", egui::PointerButton::Primary);
    assert_eq!((fill_of(&h, frame), fill_of(&h, rect)), (Fill::Solid(red), Fill::Solid(red)));
    assert_eq!(whole(&h, inside), before, "the contents of a PowerClip in a group changed");
    save(&mut h, "188_8_in_a_group");
    run_cmd(&mut h, Cmd::Undo);
    run_cmd(&mut h, Cmd::Undo);
    // the PowerClip inside another one: only the outer frame
    let outer_frame = add_rect(&mut h, (100.0, 100.0), (420.0, 300.0), GRAY);
    let outer = vector_core::ops::powerclip(&mut h.state_mut().doc_mut().unwrap().doc, &[pc], outer_frame).unwrap();
    let nested = whole(&h, pc);
    select(&mut h, &[outer]);
    let cyan = palette_click(&mut h, "Cyan", egui::PointerButton::Primary);
    assert_eq!(fill_of(&h, outer_frame), Fill::Solid(cyan));
    assert_eq!(whole(&h, pc), nested, "a PowerClip inside another one changed");
    save(&mut h, "188_9_nested");
    // inside: a click on the nested PowerClip and a color changes its frame, on its content that
    pick_click(&mut h, (150.0, 150.0), CTRL);
    assert_eq!((editing(&h), sel(&h)), (Some(outer), vec![pc]));
    let red = palette_click(&mut h, "Red", egui::PointerButton::Primary);
    assert_eq!((fill_of(&h, frame), fill_of(&h, inside)), (Fill::Solid(red), Fill::Solid(YELLOW)));
    pick_click(&mut h, (300.0, 240.0), CTRL);
    assert_eq!((editing(&h), sel(&h)), (Some(pc), vec![inside]));
    let green = palette_click(&mut h, "Green", egui::PointerButton::Primary);
    assert_eq!((fill_of(&h, frame), fill_of(&h, inside), fill_of(&h, outer_frame)), (Fill::Solid(red), Fill::Solid(green), Fill::Solid(cyan)));
    save(&mut h, "188_10_editing_the_contents");
}

// ---- Order (#185) ----

/// The items of Object ▸ Order: To Front, To Back, Forward One, Back One, In Front Of, Behind and
/// Reverse Order (the of Page and of Layer ones are the same command).
const ORDER_ITEMS: [&str; 9] = ["1431ed04", "94db9b5a", "6a26f5e7", "8132c321", "de23b084", "2b47a59d", "e54d3dbe", "ce2cdd81", "999dc04b"];

/// Which items of Object ▸ Order are on: "+-+-+-++-" for the lowest of several objects.
fn order_items(h: &Harness<'_, AnyVectorApp>) -> String {
    let bar = crate::ui::bars().iter().find(|b| b.name == "Order").expect("the Order submenu");
    let ctx = crate::ui::context_bit(h.state());
    let item = |id: &str| bar.items.iter().find(|i| i.id.starts_with(id)).unwrap_or_else(|| panic!("{id} isn't in Order"));
    ORDER_ITEMS.iter().map(|id| if crate::cmdbar::enabled(h.state(), item(id), ctx) { '+' } else { '-' }).collect()
}

/// Press a shortcut.
fn chord(h: &mut Harness<'_, AnyVectorApp>, k: egui::Key, mods: egui::Modifiers) {
    key_tap(h, k, Some(k), if mods.ctrl { CTRL } else { mods });
    h.step();
    h.step();
}

/// The report's clip: a large cyan square in front of a smaller orange one, with a gray square
/// far from both. Cyan and orange.
fn order_doc<'a>() -> (Harness<'a, AnyVectorApp>, [u64; 2]) {
    let mut h = pick_doc();
    let orange = add_rect(&mut h, (300.0, 100.0), (110.0, 110.0), ORANGE);
    let cyan = add_rect(&mut h, (160.0, 160.0), (200.0, 200.0), Color::rgb(0, 190, 215));
    (h, [cyan, orange])
}

/// The Order items follow the place of the object in the stack, for a plain square, a blend and
/// one of its ends alike, and what they do is one undo step (none when they are off, also from
/// the keyboard).
#[test]
#[ignore]
fn order_items_follow_the_place_in_the_stack() {
    use crate::tools::ToolId;
    let (mut h, [cyan, orange]) = order_doc();
    assert_eq!({ select(&mut h, &[]); order_items(&h) }, "---------");
    // two plain squares, as at the start of the clip
    for (id, want) in [(orange, "+-+-+-++-"), (cyan, "-+-+-+++-")] {
        select(&mut h, &[id]);
        assert_eq!(order_items(&h), want);
    }
    select(&mut h, &[orange, cyan]);
    assert_eq!(order_items(&h), "--------+", "both: only Reverse Order");
    // from the keyboard: nothing to do is nothing done
    select(&mut h, &[cyan]);
    let n = undo_steps(&h);
    chord(&mut h, egui::Key::PageUp, egui::Modifiers::SHIFT);
    assert_eq!((stack(&h), undo_steps(&h)), (vec![orange, cyan], n), "To Front of the object in front added an undo step");
    chord(&mut h, egui::Key::PageDown, egui::Modifiers::SHIFT);
    assert_eq!((stack(&h), undo_steps(&h)), (vec![cyan, orange], n + 1));
    run_cmd(&mut h, Cmd::Undo);
    // the right-click menu of the square at the back
    select(&mut h, &[orange]);
    let at = scr(&h, (395.0, 115.0));
    order_flyout(&mut h, at);
    save(&mut h, "185_1_plain_square_menu");
    close_menu(&mut h);
    // the Blend tool from the cyan square to the orange one: the cyan one stays in front
    h.state_mut().set_tool(ToolId::Blend);
    h.state_mut().ts.blend_steps = 8;
    shape_drag(&mut h, (200.0, 330.0), (400.0, 110.0), egui::Modifiers::NONE);
    settle(&mut h);
    let blend = sel(&h)[0];
    let ends = |h: &Harness<'_, AnyVectorApp>| match &obj(h, blend).kind {
        ObjKind::Blend(b) => (b.start.id, b.ends()[1].id),
        k => panic!("{}", k.type_name()),
    };
    assert_eq!(ends(&h), (cyan, cyan), "it starts at the cyan square, which stays in front");
    save(&mut h, "185_2_blend_start_in_front");
    // alone on the page the blend has nothing to pass, but its ends can change places
    assert_eq!(order_items(&h), "--------+");
    h.state_mut().set_tool(ToolId::Pick);
    let gray = add_rect(&mut h, (480.0, 300.0), (90.0, 90.0), GRAY);
    select(&mut h, &[blend]);
    assert_eq!(order_items(&h), "+-+-+-+++", "a whole blend behind another object");
    // Reverse Order on the blend, from the Object menu
    menu_entry(&mut h, "Object", &["Order", "Reverse Order"]);
    settle(&mut h);
    assert_eq!(ends(&h), (cyan, orange));
    save(&mut h, "185_3_reverse_order");
    run_cmd(&mut h, Cmd::Undo);
    assert_eq!(ends(&h), (cyan, cyan), "one undo step");
    // an end picked alone: the menu is on as it is for the squares, and flips the blend
    select(&mut h, &[orange]);
    assert_eq!(order_items(&h), "+-+-+-++-");
    let at = scr(&h, (400.0, 110.0));
    order_flyout(&mut h, at);
    save(&mut h, "185_4_blend_end_menu");
    close_menu(&mut h);
    select(&mut h, &[orange]);
    let n = undo_steps(&h);
    chord(&mut h, egui::Key::PageUp, egui::Modifiers::SHIFT);
    assert_eq!((ends(&h), sel(&h), undo_steps(&h)), ((cyan, orange), vec![orange], n + 1));
    assert_eq!(order_items(&h), "-+-+-+++-");
    chord(&mut h, egui::Key::PageUp, egui::Modifiers::CTRL);
    assert_eq!(undo_steps(&h), n + 1, "Forward One of the end on top added an undo step");
    // In Front Of, then a click on the orange end: the start goes back on top
    select(&mut h, &[cyan]);
    run_cmd(&mut h, Cmd::OrderInFrontOf);
    pick_click(&mut h, (400.0, 110.0), egui::Modifiers::NONE);
    assert_eq!(ends(&h), (cyan, cyan));
    // an object outside the blend can't be passed by one of its ends
    let n = undo_steps(&h);
    run_cmd(&mut h, Cmd::OrderBehind);
    pick_click(&mut h, (520.0, 340.0), egui::Modifiers::NONE);
    assert_eq!((message(&h).as_deref(), undo_steps(&h)), (Some("The object clicked isn't in the same group as the selected one"), n));
    // the whole blend goes in front of the gray square
    select(&mut h, &[blend]);
    bar_button(&mut h, "6a26f5e7");
    assert_eq!(stack(&h), vec![gray, blend], "To Front of Layer on the property bar");
}

/// Right-click at `at` and open the Order submenu there.
fn order_flyout(h: &mut Harness<'_, AnyVectorApp>, at: egui::Pos2) {
    use egui_kittest::kittest::Queryable;
    right_click(h, at);
    settle(h);
    let row = h.query_all_by_label_contains("Order").find(|n| n.rect().left() > at.x - 40.0).expect("no Order in the menu").rect().center();
    click(h, row);
    settle(h);
}

/// Break Apart (Ctrl+K) opens a blend up into a group of its objects, stacked as they were.
#[test]
#[ignore]
fn a_blend_breaks_apart_in_its_order() {
    let (mut h, [cyan, orange]) = order_doc();
    let blend = h.state_mut().doc_mut().map(|d| vector_core::ops::create_blend(&mut d.doc, cyan, orange, 4).unwrap()).unwrap();
    select(&mut h, &[blend]);
    menu_entry(&mut h, "Object", &["Break Blend Group Apart"]);
    settle(&mut h);
    let g = sel(&h)[0];
    let ObjKind::Group(c) = obj(&h, g).kind else { panic!("not a group") };
    assert_eq!((c.len(), c[0].id, c[5].id), (6, orange, cyan));
    save(&mut h, "185_5_broken_apart");
    run_cmd(&mut h, Cmd::Undo);
    assert!(matches!(obj(&h, blend).kind, ObjKind::Blend(_)));
    // Clear Blend on the bar of the Blend tool: the two squares again, the cyan one in front
    h.state_mut().set_tool(crate::tools::ToolId::Blend);
    select(&mut h, &[blend]);
    bar_button(&mut h, "f1eb59d2");
    assert_eq!((stack(&h), sel(&h)), (vec![orange, cyan], vec![orange, cyan]));
}

// ---- The steps of a blend (#167) ----

/// The report's drawing at its size: a small cyan circle and a tall red oval drawn with the
/// Ellipse tool, both with a thick black outline, blended with the Blend tool.
fn ovals_doc<'a>() -> Harness<'a, AnyVectorApp> {
    use crate::tools::ToolId;
    let mut h = pick_doc();
    for (c, r, color) in [((100.0, 300.0), (6.0, 6.0), Color::rgb(153, 255, 255)), ((503.0, 300.0), (6.4, 31.8), Color::rgb(255, 0, 0))] {
        h.state_mut().doc_mut().unwrap().zoom_to_rect(kurbo::Rect::from_center_size(c, (90.0, 90.0)), 20.0);
        h.step();
        h.state_mut().set_tool(ToolId::Ellipse);
        shape_drag(&mut h, (c.0 - r.0, c.1 - r.1), (c.0 + r.0, c.1 + r.1), egui::Modifiers::NONE);
        let id = sel(&h)[0];
        let st = &mut h.state_mut().doc_mut().unwrap().doc.find_mut(id).unwrap().style;
        st.fill = Fill::Solid(color);
        st.outline = vector_core::style::Outline { width: 1.4, color: Some(Color::BLACK), ..Default::default() };
    }
    look_at(&mut h, (90.0, 250.0, 515.0, 350.0));
    h.state_mut().set_tool(ToolId::Blend);
    h.state_mut().ts.blend_steps = 20;
    shape_drag(&mut h, (100.0, 300.0), (503.0, 300.0), egui::Modifiers::NONE);
    settle(&mut h);
    assert!(matches!(obj(&h, sel(&h)[0]).kind, ObjKind::Blend(_)), "the Blend tool made no blend");
    h
}

/// Bring a part of the page into view, with nothing selected.
fn look_at(h: &mut Harness<'_, AnyVectorApp>, r: (f64, f64, f64, f64)) {
    let d = h.state_mut().doc_mut().unwrap();
    d.zoom_to_rect(kurbo::Rect::new(r.0, r.1, r.2, r.3), 20.0);
    d.selection.clear();
    settle(h);
}

/// How many of 72 places round the oval about `c` don't look as it should on the canvas: black on
/// its outline (1.4 pt wide), not black a little inside and outside of it.
fn wrong_places(h: &Harness<'_, AnyVectorApp>, img: &image::RgbaImage, c: Point, rx: f64, ry: f64) -> usize {
    let dark = |p: Point| {
        let q = scr(h, (p.x, p.y));
        let px = img.get_pixel(q.x.round() as u32, q.y.round() as u32);
        px[0] < 90 && px[1] < 90 && px[2] < 90
    };
    (0..72)
        .filter(|k| {
            let (s, co) = (*k as f64 * 5.0).to_radians().sin_cos();
            let on = c + kurbo::Vec2::new(rx * co, ry * s);
            let out = kurbo::Vec2::new(co / rx, s / ry).normalize();
            !dark(on) || dark(on + out * 1.1) || dark(on - out * 1.1)
        })
        .count()
}

/// The report: the steps between a circle and a tall oval were octagons, and leaned. On the canvas
/// each is the oval between the two, upright and round, near and far.
#[test]
#[ignore]
fn steps_between_ovals_are_ovals() {
    let mut h = ovals_doc();
    let at = |k: usize| {
        let t = k as f64 / 21.0;
        (Point::new(100.0 + 403.0 * t, 300.0), 6.0 + 0.4 * t, 6.0 + 25.8 * t)
    };
    look_at(&mut h, (90.0, 250.0, 515.0, 350.0));
    save(&mut h, "167_1_ovals");
    let mut wrong = vec![];
    for (name, steps) in [("167_2_first_steps", [1, 2, 3]), ("167_3_later_steps", [10, 11, 12]), ("167_4_last_steps", [18, 19, 20])] {
        let (a, b) = (at(steps[0]), at(steps[2]));
        look_at(&mut h, (a.0.x - 10.0, 300.0 - b.2 - 4.0, b.0.x + 10.0, 300.0 + b.2 + 4.0));
        save(&mut h, name);
        let img = render(&mut h);
        for k in steps {
            let (c, rx, ry) = at(k);
            wrong.push((k, wrong_places(&h, &img, c, rx, ry)));
        }
    }
    assert!(wrong.iter().all(|w| w.1 == 0), "(step, places of 72 that are not on the oval): {wrong:?}");
}
