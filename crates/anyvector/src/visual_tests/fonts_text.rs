//! Font lists, the live font preview and letters edited one by one (#187, #191, #194).

use super::*;
use crate::dockers::DockerId;
use crate::tools::ToolId;
use egui::{Id, Key};
use egui_kittest::kittest::Queryable;
use vector_core::text::{CharFormat, TextObj};

/// Two texts, both selected, in a document with the Text tool.
fn two_texts<'a>(font: &str) -> (Harness<'a, AnyVectorApp>, [u64; 2]) {
    let mut h = join_harness(ToolId::Text);
    let ids = add_texts(&mut h, font);
    (h, ids)
}

fn add_texts(h: &mut Harness<'_, AnyVectorApp>, font: &str) -> [u64; 2] {
    let d = h.state_mut().doc_mut().unwrap();
    let ids = [(100.0, "Hamburgefonts"), (180.0, "Second text")].map(|(y, s)| {
        let id = d.doc.new_id();
        let t = TextObj::artistic(s, CharFormat { font: font.into(), size: 48.0, ..CharFormat::default() });
        d.add_objects("test", vec![Object::new(id, ObjKind::Text(t), Affine::translate((90.0, y)), Style::text_default())]);
        id
    });
    d.selection = ids.to_vec();
    h.step();
    h.step();
    ids
}

/// Two installed fonts whose letters differ, by name.
fn two_fonts() -> [String; 2] {
    let list = vector_core::text::fonts().lock().font_list();
    let shape = |name: &str| vector_core::text::layout(&TextObj::artistic("Hamburgefonts", CharFormat { font: name.into(), ..CharFormat::default() })).to_path();
    let names: Vec<&str> = ["Arial", "Times New Roman", "Liberation Sans", "Liberation Serif", "DejaVu Sans", "DejaVu Serif"].into_iter().filter(|n| list.iter().any(|f| f.name == *n)).chain(list.iter().map(|f| f.name.as_str())).collect();
    let first = names[0];
    let ink = shape(first);
    let other = names.iter().find(|n| shape(n) != ink).expect("a second font");
    [first.to_string(), other.to_string()]
}

const BOX: &str = "propbar_font";

fn box_rect(h: &Harness<'_, AnyVectorApp>, id: &'static str) -> egui::Rect {
    h.ctx.read_response(Id::unique(id)).expect("no font box").rect
}

fn list_open(h: &Harness<'_, AnyVectorApp>, id: &'static str) -> bool {
    egui::Popup::is_id_open(&h.ctx, Id::unique(id).with("list"))
}

fn open_list(h: &mut Harness<'_, AnyVectorApp>, id: &'static str) {
    let p = box_rect(h, id).center();
    click(h, p);
    h.step();
    assert!(list_open(h, id), "the list did not open");
}

fn type_in(h: &mut Harness<'_, AnyVectorApp>, s: &str) {
    h.input_mut().events.push(egui::Event::Text(s.into()));
    h.step();
    h.step();
    h.step();
}

fn tap(h: &mut Harness<'_, AnyVectorApp>, k: Key) {
    key(h, k, true);
    h.step();
    key(h, k, false);
    h.step();
}

/// The row of a font in the open list (the last one: the recent fonts come first).
fn row(h: &Harness<'_, AnyVectorApp>, name: &str) -> egui::Rect {
    h.get_all_by_label(name).last().unwrap().rect()
}

fn preview(h: &Harness<'_, AnyVectorApp>) -> Option<String> {
    h.state().ts.font_preview.font().map(str::to_string)
}

/// The fonts along the text's characters in the document, and as the drawing window shows them.
fn fonts_of(h: &Harness<'_, AnyVectorApp>, id: u64) -> [Vec<String>; 2] {
    let d = h.state().doc().unwrap();
    let shown = h.state().ts.font_preview.doc(d.uid).unwrap_or(&d.doc);
    [&d.doc, shown].map(|doc| match &doc.find(id).unwrap().kind {
        ObjKind::Text(t) => {
            let mut v: Vec<String> = t.formats_in(0, t.char_count()).into_iter().map(|f| f.font.clone()).collect();
            v.dedup();
            v
        }
        k => panic!("{k:?}"),
    })
}

/// Window ▸ Toolbars ▸ Text shows the font list a second time: each opens under its own box and
/// gives the text the font chosen in it.
#[test]
fn the_text_toolbar_has_a_font_list_of_its_own() {
    let [a, b] = two_fonts();
    let (mut h, ids) = two_texts(&a);
    h.state_mut().settings.extra_toolbars = vec!["Text".into()];
    for _ in 0..3 {
        h.step();
    }
    let bar = Id::unique(BOX);
    let layers: Vec<_> = h.ctx.memory(|m| m.layer_ids().collect());
    let tool = layers.into_iter().map(|l| bar.with(l)).find(|id| h.ctx.read_response(*id).is_some()).expect("the toolbar's font box");
    for (id, font) in [(tool, &b), (bar, &a), (tool, &b)] {
        let at = h.ctx.read_response(id).unwrap().rect;
        click(&mut h, at.center());
        h.step();
        let open = [tool, bar].map(|i| egui::Popup::is_id_open(&h.ctx, i.with("list")));
        assert_eq!(open, [id == tool, id == bar], "the list of the box clicked is open");
        type_in(&mut h, font);
        let below = row(&h, font);
        assert!(below.top() >= at.top() && (below.left() - at.left()).abs() < 60.0, "{below:?} is not under {at:?}");
        tap(&mut h, Key::Enter);
        h.step();
        assert_eq!(fonts_of(&h, ids[0])[0], [font.clone()]);
    }
}

/// #187, #194: a font typed in the box shows the selected texts in it, without a change of the
/// document; Escape brings them back, Enter gives them the font as one undo step.
#[test]
fn a_font_pointed_at_shows_the_selected_texts_in_it() {
    let [a, b] = two_fonts();
    let (mut h, ids) = two_texts(&a);
    let steps = undo_steps(&h);
    let revision = h.state().doc().unwrap().history.revision;
    let modified = h.state().doc().unwrap().history.is_modified();
    let untouched = |h: &Harness<'_, AnyVectorApp>| {
        let d = h.state().doc().unwrap();
        ids.iter().all(|id| fonts_of(h, *id)[0] == [a.clone()]) && undo_steps(h) == steps && d.history.revision == revision && d.history.is_modified() == modified
    };
    open_list(&mut h, BOX);
    assert_eq!(preview(&h), None, "opening the list shows nothing new");
    type_in(&mut h, &b.to_uppercase());
    assert_eq!(preview(&h).as_deref(), Some(b.as_str()));
    for id in ids {
        assert_eq!(fonts_of(&h, id)[1], [b.clone()]);
    }
    assert!(untouched(&h), "a preview changed the document");
    tap(&mut h, Key::Escape);
    assert!(!list_open(&h, BOX) && preview(&h).is_none() && untouched(&h));
    assert_eq!(h.state().doc().unwrap().selection, ids, "Escape reached the drawing");

    // the pointer: over a font, and off the list
    open_list(&mut h, BOX);
    type_in(&mut h, &b);
    let r = row(&h, &b);
    move_to(&mut h, r.center());
    h.step();
    h.step();
    assert_eq!(preview(&h).as_deref(), Some(b.as_str()));
    move_to(&mut h, egui::pos2(900.0, 800.0));
    h.step();
    h.step();
    assert!(list_open(&h, BOX) && preview(&h).is_none() && untouched(&h));

    // chosen
    move_to(&mut h, r.center());
    h.step();
    press(&mut h, r.center(), true);
    h.step();
    press(&mut h, r.center(), false);
    h.step();
    h.step();
    assert!(!list_open(&h, BOX) && preview(&h).is_none());
    for id in ids {
        assert_eq!(fonts_of(&h, id), [[b.clone()], [b.clone()]]);
    }
    assert_eq!((undo_steps(&h), last_undo(&h).as_str()), (steps + 1, "Font"));
    assert_eq!(h.state().ts.recent_fonts.first(), Some(&b));
    undo(&mut h);
    assert!(ids.iter().all(|id| fonts_of(&h, *id)[0] == [a.clone()]));
}

/// The arrow keys go through the list from the font in use, Enter takes the one reached.
#[test]
fn the_arrow_keys_go_through_the_font_list() {
    let [a, _] = two_fonts();
    let (mut h, ids) = two_texts(&a);
    let list = vector_core::text::fonts().lock().font_list();
    let at = list.iter().position(|f| f.name == a).unwrap();
    let next = &list[(at + 2).min(list.len() - 1)].name;
    open_list(&mut h, BOX);
    tap(&mut h, Key::ArrowDown);
    tap(&mut h, Key::ArrowDown);
    h.step();
    assert_eq!(preview(&h).as_deref(), Some(next.as_str()));
    let value = h.ctx.memory(|m| m.focused());
    assert_eq!(value, Some(Id::unique(BOX)), "the box lost the keyboard");
    tap(&mut h, Key::Enter);
    assert!(!list_open(&h, BOX));
    assert!(ids.iter().all(|id| fonts_of(&h, *id)[0] == [next.clone()]));
    // a press elsewhere leaves the font as it is
    open_list(&mut h, BOX);
    type_in(&mut h, &a);
    assert_eq!(preview(&h).as_deref(), Some(a.as_str()));
    click(&mut h, egui::pos2(1300.0, 850.0));
    h.step();
    assert!(!list_open(&h, BOX) && preview(&h).is_none());
    assert!(ids.iter().all(|id| fonts_of(&h, *id)[0] == [next.clone()]));
}

/// While editing, the letters selected show in the font and get it, not the others; what is
/// typed in the box doesn't go to the text.
#[test]
fn the_letters_selected_show_in_the_font_pointed_at() {
    let [a, b] = two_fonts();
    let (mut h, ids) = two_texts(&a);
    let id = ids[0];
    {
        let d = h.state_mut().doc_mut().unwrap();
        d.selection = vec![id];
        d.text_edit = Some(crate::docview::TextEdit { obj: id, caret: 5, anchor: 2, blink: 0.0 });
    }
    h.step();
    let steps = undo_steps(&h);
    open_list(&mut h, BOX);
    type_in(&mut h, &b);
    assert_eq!(fonts_of(&h, id), [vec![a.clone()], vec![a.clone(), b.clone(), a.clone()]]);
    tap(&mut h, Key::Enter);
    let t = text_of(&h, id);
    assert_eq!(t.content, "Hamburgefonts");
    assert_eq!((t.format_at(1).font.as_str(), t.format_at(2).font.as_str(), t.format_at(4).font.as_str(), t.format_at(5).font.as_str()), (&*a, &*b, &*b, &*a));
    assert_eq!(undo_steps(&h), steps + 1);
    let te = h.state().doc().unwrap().text_edit.clone().expect("still editing");
    assert_eq!((te.caret, te.anchor), (5, 2));
    // typing goes to the text again
    h.input_mut().events.push(egui::Event::Text("x".into()));
    h.step();
    h.step();
    assert_eq!(text_of(&h, id).content, "Haxrgefonts");
}

/// The texts look with the font pointed at as they do once it is chosen: in a group with a shadow,
/// on a path, and in linked frames of which only the second is selected.
#[test]
fn the_preview_is_what_a_click_gives() {
    let [a, b] = two_fonts();
    let mut h = join_harness(ToolId::Text);
    {
        let d = h.state_mut().doc_mut().unwrap();
        let f = CharFormat { font: a.clone(), size: 30.0, ..CharFormat::default() };
        let mut object = |t: TextObj, at: (f64, f64)| Object::new(d.doc.new_id(), ObjKind::Text(t), Affine::translate(at), Style::text_default());
        let mut shaded = object(TextObj::artistic("Shadow", f.clone()), (60.0, 80.0));
        shaded.effects.drop_shadow = Some(crate::tools::default_shadow(false));
        let mut bent = TextObj::artistic("Along a path", f.clone());
        let mut line = kurbo::BezPath::new();
        line.move_to((0.0, 0.0));
        line.curve_to((60.0, -80.0), (160.0, -80.0), (240.0, 0.0));
        bent.on_path = Some(vector_core::text::TextOnPath { path: vector_core::path::NodePath::from_bez(&line), offset: 0.0, distance: 0.0, flip: false });
        let bent = object(bent, (60.0, 260.0));
        let frame = |s: &str| TextObj::paragraph(s, 200.0, 80.0, f.clone());
        let (mut first, mut second) = (object(frame("These words go on in the second of two frames"), (60.0, 320.0)), object(frame(""), (300.0, 320.0)));
        let (first_id, second_id, bent_id) = (first.id, second.id, bent.id);
        for (o, next, prev) in [(&mut first, Some(second_id), None), (&mut second, None, Some(first_id))] {
            if let ObjKind::Text(t) = &mut o.kind {
                (t.link_next, t.link_prev) = (next, prev);
            }
        }
        let group = Object::new(d.doc.new_id(), ObjKind::Group(vec![shaded]), Affine::IDENTITY, Style::default());
        let group_id = group.id;
        d.add_objects("test", vec![group, bent, first, second]);
        d.selection = vec![group_id, bent_id, second_id];
    }
    settle(&mut h);
    let objects = |doc: &vector_core::Document| doc.pages[0].layers.iter().flat_map(|l| l.objects.clone()).collect::<Vec<_>>();
    let before = objects(&h.state().doc().unwrap().doc);
    open_list(&mut h, BOX);
    type_in(&mut h, &b);
    let shown = {
        let app = h.state();
        objects(app.ts.font_preview.doc(app.doc().unwrap().uid).expect("no preview"))
    };
    assert_eq!(objects(&h.state().doc().unwrap().doc), before);
    tap(&mut h, Key::Enter);
    let chosen = objects(&h.state().doc().unwrap().doc);
    assert_eq!(shown, chosen);
    let mut fonts = vec![];
    chosen.iter().for_each(|o| o.walk(&mut |x| {
        if let ObjKind::Text(t) = &x.kind {
            fonts.extend(t.formats_in(0, t.char_count()).into_iter().map(|f| f.font.clone()));
        }
    }));
    assert!(fonts.len() >= 4 && fonts.iter().all(|f| *f == b), "{fonts:?}");
}

/// The box is empty while the selected texts have several fonts; a font chosen goes to all.
#[test]
fn several_fonts_leave_the_box_empty() {
    let [a, b] = two_fonts();
    let (mut h, ids) = two_texts(&a);
    assert_eq!(crate::propbar::text::font(h.state()), a);
    h.state_mut().doc_mut().unwrap().modify("test", |doc, _| {
        if let ObjKind::Text(t) = &mut doc.find_mut(ids[1]).unwrap().kind {
            t.apply_format(3, 5, |f| f.font = b.clone());
        }
    });
    assert_eq!(crate::propbar::text::font(h.state()), "");
    let steps = undo_steps(&h);
    crate::propbar::text::apply(h.state_mut(), "Font", &|f| f.font = b.clone());
    crate::propbar::text::apply(h.state_mut(), "Bold", &|f| f.bold = true);
    assert_eq!(undo_steps(&h), steps + 2);
    for id in ids {
        assert_eq!(fonts_of(&h, id)[0], [b.clone()]);
        assert!(text_of(&h, id).format.bold);
    }
    assert_eq!(crate::propbar::text::font(h.state()), b);
}

/// Steps until the fonts on screen are drawn in the open list; how many were drawn so far.
fn samples(h: &mut Harness<'_, AnyVectorApp>) -> usize {
    let since = std::time::Instant::now();
    loop {
        h.step();
        if let Some(n) = crate::fontlist::samples_made(&h.ctx) {
            return n;
        }
        assert!(since.elapsed().as_secs() < 60, "the samples are never ready");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The list is as high as the fonts found need, and grows again when more are.
#[test]
fn the_font_list_grows_again() {
    let [a, _] = two_fonts();
    let (mut h, _) = two_texts(&a);
    open_list(&mut h, BOX);
    let height = |h: &Harness<'_, AnyVectorApp>| h.ctx.memory(|m| m.area_rect(Id::unique(BOX).with("list"))).unwrap().height();
    h.step();
    let all = height(&h);
    type_in(&mut h, &a);
    assert!(height(&h) < all / 2.0, "{} of {all}", height(&h));
    h.key_press_modifiers(egui::Modifiers { ctrl: true, command: true, ..Default::default() }, Key::A);
    h.step();
    tap(&mut h, Key::Delete);
    h.step();
    assert!((height(&h) - all).abs() < 1.0, "{} of {all}", height(&h));
}

/// Enter and Escape in a font list of a dialog are not for the dialog.
#[test]
fn a_font_list_in_a_dialog_keeps_its_keys() {
    let [a, b] = two_fonts();
    let (mut h, ids) = two_texts(&a);
    h.state_mut().doc_mut().unwrap().selection = vec![ids[0]];
    run_cmd(&mut h, Cmd::EditText);
    settle(&mut h);
    open_list(&mut h, "et_font");
    type_in(&mut h, &b);
    tap(&mut h, Key::Escape);
    assert!(!list_open(&h, "et_font") && h.state().dialogs.edit_text.is_some());
    open_list(&mut h, "et_font");
    type_in(&mut h, &b);
    tap(&mut h, Key::Enter);
    let st = h.state().dialogs.edit_text.as_ref().expect("Enter closed the dialog");
    assert_eq!((st.t.format.font.as_str(), st.t.content.as_str()), (b.as_str(), "Hamburgefonts"));
    assert_eq!(fonts_of(&h, ids[0])[0], [a.clone()], "the text changes with OK");
    assert_eq!(preview(&h), None);
}

/// Only the fonts on screen are read and drawn, however many there are.
#[test]
fn only_the_fonts_on_screen_are_drawn() {
    let [a, _] = two_fonts();
    let (mut h, _) = two_texts(&a);
    assert_eq!(samples(&mut h), 0, "fonts were drawn before a list was open");
    open_list(&mut h, BOX);
    // rows of 24 in 420 points, with those half seen at the ends
    let on_screen = 420 / 24 + 2;
    let first = samples(&mut h);
    assert!(first > 0 && first <= on_screen, "{first} fonts drawn for {on_screen} rows");
    type_in(&mut h, &a);
    let more = samples(&mut h);
    assert!(more <= first + on_screen, "{more}");
    // the same ones again are there already
    tap(&mut h, Key::Escape);
    open_list(&mut h, BOX);
    type_in(&mut h, &a);
    assert_eq!(samples(&mut h), more);
}

/// A list that opens at a font far down doesn't draw the ones at its top on the way there.
#[test]
fn the_top_of_the_list_is_not_drawn_on_the_way_to_the_font_in_use() {
    let names: Vec<String> = vector_core::text::fonts().lock().font_list().iter().map(|f| f.name.clone()).collect();
    // both ends of the list are never on screen together with this many
    if names.len() < 45 {
        return;
    }
    let last = names.last().unwrap();
    let (mut h, _) = two_texts(last);
    open_list(&mut h, BOX);
    samples(&mut h);
    assert!(crate::fontlist::sample_made(&h.ctx, last), "the font in use is not on screen");
    let top: Vec<&String> = names[..20].iter().filter(|n| crate::fontlist::sample_made(&h.ctx, n)).collect();
    assert!(top.is_empty(), "drawn for nothing: {top:?}");
}

/// The list of the Text docker shows the texts in the font pointed at too, and a docker that goes
/// away brings them back.
#[test]
fn the_text_docker_shows_the_font_pointed_at_too() {
    let [a, b] = two_fonts();
    let (mut h, ids) = two_texts(&a);
    h.state_mut().dockers.show(DockerId::Text);
    settle(&mut h);
    let steps = undo_steps(&h);
    open_list(&mut h, "tx_font");
    type_in(&mut h, &b);
    assert_eq!(preview(&h).as_deref(), Some(b.as_str()));
    for id in ids {
        assert_eq!(fonts_of(&h, id), [[a.clone()], [b.clone()]]);
    }
    h.state_mut().dockers.close(DockerId::Text);
    settle(&mut h);
    assert_eq!(preview(&h), None);
    assert!(ids.iter().all(|id| fonts_of(&h, *id) == [[a.clone()], [a.clone()]]));
    // chosen there: one undo step, for both
    h.state_mut().dockers.show(DockerId::Text);
    settle(&mut h);
    open_list(&mut h, "tx_font");
    type_in(&mut h, &b);
    tap(&mut h, Key::Enter);
    assert!(ids.iter().all(|id| fonts_of(&h, *id)[0] == [b.clone()]));
    assert_eq!((undo_steps(&h), last_undo(&h).as_str()), (steps + 1, "Font"));
}

// ---- letters changed one by one (#187) ----

/// A selected text of 48 pt on a Shape-tool document.
fn letters<'a>(s: &str) -> (Harness<'a, AnyVectorApp>, u64) {
    let (mut h, id) = spacing_text(s, Affine::translate((100.0, 200.0)));
    let font = two_fonts()[0].clone();
    h.state_mut().doc_mut().unwrap().modify("test", |doc, _| {
        if let ObjKind::Text(t) = &mut doc.find_mut(id).unwrap().kind {
            (t.format.font, t.format.size) = (font, 48.0);
        }
    });
    settle(&mut h);
    (h, id)
}

/// Where the node of a character is.
fn node(h: &Harness<'_, AnyVectorApp>, id: u64, i: usize) -> (f64, f64) {
    let d = h.state().doc().unwrap();
    let at = crate::tools::letters::nodes(d, d.doc.find(id).unwrap()).into_iter().find(|n| n.0 == i).unwrap_or_else(|| panic!("no node for character {i}")).1;
    (at.x, at.y)
}

fn picked(h: &Harness<'_, AnyVectorApp>) -> Vec<usize> {
    let mut v: Vec<usize> = h.state().doc().unwrap().node_sel.iter().map(|n| n.2).collect();
    v.sort_unstable();
    v
}

fn pick(h: &mut Harness<'_, AnyVectorApp>, id: u64, chars: &[usize]) {
    h.state_mut().doc_mut().unwrap().node_sel = chars.iter().map(|i| (id, 0, *i)).collect();
    settle(h);
}

/// Shift to the right, up, and angle of a character.
fn place(h: &Harness<'_, AnyVectorApp>, id: u64, i: usize) -> [f64; 3] {
    let t = text_of(h, id);
    let f = t.format_at(i);
    [f.char_shift, f.baseline_shift, f.char_angle].map(|v| (v * 100.0).round() / 100.0)
}

/// An item of the property bar shown, by the start of its id.
fn bar_item(h: &Harness<'_, AnyVectorApp>, key: &str) -> (&'static str, egui::Rect) {
    let bar = crate::ui::bars()[crate::propbar::bar_for(h.state()).unwrap() as usize].id;
    let ids = bar_ids(h, bar);
    let i = ids.iter().position(|i| i.starts_with(key)).unwrap();
    (ids[i], item_rect(h, bar, i))
}

/// Type a value over the one of the field under `p`, and Enter.
fn type_over(h: &mut Harness<'_, AnyVectorApp>, p: egui::Pos2, s: &str) {
    click(h, p);
    h.key_press_modifiers(egui::Modifiers { ctrl: true, command: true, ..Default::default() }, Key::A);
    h.step();
    for c in s.chars() {
        type_in(h, &c.to_string());
    }
    tap(h, Key::Enter);
}

fn type_in_bar(h: &mut Harness<'_, AnyVectorApp>, key: &str, s: &str) {
    let r = bar_item(h, key).1;
    type_over(h, r.right_center() - egui::vec2(40.0, 0.0), s);
}

/// Every character has a node where it starts on the baseline. A click picks one, with Shift more
/// of them, a frame drawn around them too; those picked are dragged and nudged together, the
/// others stay; Delete takes them out. Each is one undo step.
#[test]
fn letters_are_picked_and_moved_with_the_shape_tool() {
    let shift = egui::Modifiers::SHIFT;
    let none = egui::Modifiers::NONE;
    let (mut h, id) = letters("Letters");
    let t0 = text_of(&h, id);
    let at: Vec<(f64, f64)> = (0..7).map(|i| node(&h, id, i)).collect();
    assert!(at.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 == w[1].1), "{at:?}");
    assert!((at[0].1 - 200.0).abs() < 1e-6, "not on the baseline: {at:?}");
    assert_eq!(crate::canvas::cursor_for(h.state(), scr(&h, at[3])), egui::CursorIcon::PointingHand);
    let steps = undo_steps(&h);

    tool_click(&mut h, at[2], egui::Vec2::ZERO);
    assert_eq!(picked(&h), [2]);
    shape_drag(&mut h, at[4], at[4], shift);
    assert_eq!(picked(&h), [2, 4]);
    shape_drag(&mut h, at[5], at[5], shift);
    shape_drag(&mut h, at[5], at[5], shift);
    assert_eq!(picked(&h), [2, 4], "Shift+click takes a picked one off");
    assert_eq!((undo_steps(&h), text_of(&h, id)), (steps, t0.clone()), "picking changed the text");

    // both go with the one dragged
    shape_drag(&mut h, at[4], (at[4].0 + 10.0, at[4].1 - 20.0), none);
    for i in 0..7 {
        let moved = i == 2 || i == 4;
        assert_eq!(place(&h, id, i), if moved { [10.0, 20.0, 0.0] } else { [0.0; 3] }, "{i}");
        let n = node(&h, id, i);
        let by = (n.0 - at[i].0, n.1 - at[i].1);
        let to = if moved { (10.0, -20.0) } else { (0.0, 0.0) };
        assert!((by.0 - to.0).abs() < 0.01 && (by.1 - to.1).abs() < 0.01, "{i} went {by:?}");
    }
    assert_eq!((undo_steps(&h), last_undo(&h).as_str()), (steps + 1, "Move Nodes"));
    assert_eq!(picked(&h), [2, 4]);

    // nudged with the arrow keys
    let by = h.state().doc().unwrap().doc.settings.nudge;
    arrow(&mut h, Key::ArrowRight);
    assert_eq!(place(&h, id, 2), [((10.0 + by) * 100.0).round() / 100.0, 20.0, 0.0]);
    assert_eq!(place(&h, id, 3), [0.0; 3]);
    assert_eq!(undo_steps(&h), steps + 2);

    // a frame around the first two, drawn from outside the text
    shape_drag(&mut h, (at[0].0 - 12.0, at[0].1 + 12.0), (at[1].0 + 4.0, at[1].1 - 6.0), none);
    assert_eq!(picked(&h), [0, 1]);
    assert_eq!(selection(&h), [id]);
    // and one from inside a letter
    let l = (at[0].0 + 6.5, at[0].1 - 12.0);
    assert!(crate::tools::shape_hit(h.state().doc().unwrap(), l.into(), 3.0).is_none());
    shape_drag(&mut h, l, (at[1].0 + 4.0, at[1].1 + 6.0), none);
    assert_eq!(picked(&h), [1]);

    // every one of them, and gone with Delete
    run_cmd(&mut h, Cmd::SelectAllNodes);
    h.step();
    assert_eq!(picked(&h), [0, 1, 2, 3, 4, 5, 6]);
    pick(&mut h, id, &[0, 6]);
    h.key_press(Key::Delete);
    settle(&mut h);
    assert_eq!(text_of(&h, id).content, "etter");
    assert_eq!(undo_steps(&h), steps + 3);
    for _ in 0..3 {
        undo(&mut h);
    }
    assert_eq!(text_of(&h, id), t0);

    // a click on the page lets go of the letters, then of the text
    tool_click(&mut h, at[2], egui::Vec2::ZERO);
    tool_click(&mut h, (400.0, 600.0), egui::Vec2::ZERO);
    assert!(picked(&h).is_empty() && selection(&h).is_empty());
}

/// Delete in the middle of a drag takes the letters out for good, and ends the drag.
#[test]
fn letters_deleted_while_dragged_do_not_come_back() {
    let (mut h, id) = letters("ABCDEF");
    let at = node(&h, id, 2);
    let (p, q) = (scr(&h, at), scr(&h, (at.0 + 5.0, at.1 - 40.0)));
    let mut k = 0;
    drag_watching(&mut h, p, q, |h| {
        k += 1;
        if k == 3 {
            h.key_press(Key::Delete);
        }
    });
    settle(&mut h);
    assert_eq!((text_of(&h, id).content.as_str(), last_undo(&h).as_str()), ("ABDEF", "Delete"));
    undo(&mut h);
    undo(&mut h);
    assert_eq!((text_of(&h, id).content.as_str(), place(&h, id, 2)), ("ABCDEF", [0.0; 3]));
}

/// With texts of several sizes the size field is empty, and any size typed or picked is for all.
#[test]
fn a_size_can_be_given_to_texts_of_several_sizes() {
    let mut h = doc_harness();
    let mut ids = vec![];
    for (size, y) in [(12.0, 200.0), (48.0, 300.0)] {
        let d = h.state_mut().doc_mut().unwrap();
        let id = d.doc.new_id();
        let t = TextObj::artistic("Size", CharFormat { font: "Arial".into(), size, ..Default::default() });
        d.doc.pages[0].layers[0].objects.push(Object::new(id, ObjKind::Text(t), Affine::translate((100.0, y)), Style::default()));
        ids.push(id);
    }
    h.state_mut().settings.text_unit = vector_core::Unit::Points;
    h.state_mut().doc_mut().unwrap().history.touch();
    h.state_mut().set_tool(ToolId::Text);
    let sizes = |h: &Harness<'_, AnyVectorApp>| ids.iter().map(|i| text_of(h, *i).format_at(0).size).collect::<Vec<_>>();
    h.state_mut().doc_mut().unwrap().selection = ids.clone();
    settle(&mut h);
    let (r, steps) = (bar_item(&h, "4ecf9fb2").1, undo_steps(&h));
    let shown = |h: &Harness<'_, AnyVectorApp>| {
        let mut all = vec![];
        texts_drawn(h, &mut all);
        all.into_iter().filter(|t| r.contains(t.1.center())).map(|t| t.0).collect::<Vec<_>>()
    };
    assert_eq!(shown(&h), Vec::<String>::new(), "two sizes");
    type_over(&mut h, r.left_center() + egui::vec2(20.0, 0.0), "12");
    settle(&mut h);
    assert_eq!((sizes(&h), undo_steps(&h)), (vec![12.0, 12.0], steps + 1));
    assert_eq!(shown(&h), ["12 pt"]);
    undo(&mut h);
    settle(&mut h);
    assert_eq!((sizes(&h), shown(&h).len()), (vec![12.0, 48.0], 0));
    // from the list
    click(&mut h, r.right_center() - egui::vec2(8.0, 0.0));
    settle(&mut h);
    click_label(&mut h, "24 pt");
    settle(&mut h);
    assert_eq!((sizes(&h), undo_steps(&h)), (vec![24.0, 24.0], steps + 1));
}

/// The Kerning text bar, which the Shape tool shows on a text, changes the characters picked and
/// no others: their shifts in % of their size, angle, size, style, position and capitals.
#[test]
fn the_kerning_bar_changes_the_letters_picked() {
    let (mut h, id) = letters("Letters");
    assert_eq!(bar_shown(&h), "bc2fe774");
    pick(&mut h, id, &[1, 2]);
    let t0 = text_of(&h, id);
    let steps = undo_steps(&h);
    type_in_bar(&mut h, "6c424d40", "50");
    type_in_bar(&mut h, "12c95c15", "-25");
    type_in_bar(&mut h, "4ac1bf22", "30");
    for i in 0..7 {
        assert_eq!(place(&h, id, i), if i == 1 || i == 2 { [24.0, -12.0, 30.0] } else { [0.0; 3] }, "{i}");
    }
    assert_eq!((undo_steps(&h), last_undo(&h).as_str()), (steps + 3, "Character Angle"));
    // twice the size: the shifts keep their share of it
    type_in_bar(&mut h, "4ecf9fb2", "96");
    let t = text_of(&h, id);
    assert_eq!((t.format_at(0).size, t.format_at(1).size, t.format_at(3).size), (48.0, 96.0, 48.0));
    assert_eq!(place(&h, id, 1), [48.0, -24.0, 30.0]);

    let on = |h: &Harness<'_, AnyVectorApp>, key: &str| crate::ui::bind::checked(h.state(), bar_item(h, key).0) == Some(true);
    let push = |h: &mut Harness<'_, AnyVectorApp>, key: &str| {
        let before = undo_steps(h);
        let r = bar_item(h, key).1;
        click(h, r.center());
        settle(h);
        assert_eq!(undo_steps(h), before + 1, "{key} did nothing");
        let t = text_of(h, id);
        assert_eq!(t.format_at(0), t0.format_at(0), "{key} changed another letter");
        t.format_at(1).clone()
    };
    let (bold, up, down, small, all) = ("bbf8b8dd", "4a39f90c", "fac40038", "fb439ed7", "4e8f6778");
    assert!(push(&mut h, bold).bold && on(&h, bold));
    let f = push(&mut h, up);
    assert!(f.baseline_shift > 0.0 && on(&h, up) && !on(&h, down));
    let f = push(&mut h, down);
    assert!(f.baseline_shift < 0.0 && on(&h, down) && !on(&h, up));
    assert_eq!(push(&mut h, down).baseline_shift, 0.0, "pressed again: back on the line");
    let f = push(&mut h, small);
    assert!(f.small_caps && !f.caps && on(&h, small) && !on(&h, all));
    let f = push(&mut h, all);
    assert!(f.caps && !f.small_caps && on(&h, all) && !on(&h, small));
    let f = push(&mut h, all);
    assert!(!f.caps && !f.small_caps);
    // none picked: the whole text
    pick(&mut h, id, &[]);
    type_in_bar(&mut h, "4ac1bf22", "5");
    assert!((0..7).all(|i| place(&h, id, i)[2] == 5.0));
}

/// The letters selected with the Text tool get their spacing, shifts and angle from the Text
/// docker; a value typed or dragged in a field is one undo step.
#[test]
fn the_text_docker_changes_the_letters_selected() {
    let (mut h, id) = letters("Letters");
    h.state_mut().set_tool(ToolId::Text);
    h.state_mut().dockers.ui.tx.more = [true; 3];
    h.state_mut().dockers.show(DockerId::Text);
    h.state_mut().doc_mut().unwrap().text_edit = Some(crate::docview::TextEdit { obj: id, caret: 4, anchor: 2, blink: 0.0 });
    settle(&mut h);
    let steps = undo_steps(&h);
    // the number fields of the Character section, in reading order
    let field = |h: &Harness<'_, AnyVectorApp>, i: usize| {
        let mut r: Vec<egui::Rect> = h.get_all_by_role(egui::accesskit::Role::SpinButton).map(|n| n.rect()).collect();
        r.sort_by(|a, b| a.top().total_cmp(&b.top()));
        r[i]
    };
    let (kerning, up, along, angle) = (1, 2, 3, 4);
    for (i, s) in [(kerning, "40"), (up, "12"), (along, "15"), (angle, "20")] {
        let p = field(&h, i).center();
        type_over(&mut h, p, s);
    }
    for i in 0..7 {
        let some = i == 2 || i == 3;
        assert_eq!(place(&h, id, i), if some { [15.0, 12.0, 20.0] } else { [0.0; 3] }, "{i}");
        assert_eq!(text_of(&h, id).format_at(i).tracking, if some { 40.0 } else { 0.0 }, "{i}");
    }
    assert_eq!((undo_steps(&h), last_undo(&h).as_str()), (steps + 4, "Character Angle"));
    let p = field(&h, angle).center();
    drag(&mut h, p, p + egui::vec2(60.0, 0.0));
    let turned = place(&h, id, 2)[2];
    assert!(turned > 20.0, "{turned}");
    assert_eq!(undo_steps(&h), steps + 5, "a drag is one step");
    drag(&mut h, p, p + egui::vec2(60.0, 0.0));
    assert!(place(&h, id, 2)[2] > turned);
    assert_eq!(undo_steps(&h), steps + 6, "and the next one another");
    let te = h.state().doc().unwrap().text_edit.clone().expect("still editing");
    assert_eq!((te.caret, te.anchor), (4, 2));
}

/// The Enter or Escape that ends a field goes no further: it took the place of the letters selected,
/// so that no value could be typed for them.
#[test]
fn ending_a_field_leaves_the_letters_selected_alone() {
    let (mut h, id) = letters("Letters");
    h.state_mut().set_tool(ToolId::Text);
    h.state_mut().doc_mut().unwrap().text_edit = Some(crate::docview::TextEdit { obj: id, caret: 4, anchor: 2, blink: 0.0 });
    settle(&mut h);
    let steps = undo_steps(&h);
    let size = bar_item(&h, "4ecf9fb2").1.right_center() - egui::vec2(40.0, 0.0);
    type_over(&mut h, size, "96");
    let t = text_of(&h, id);
    assert_eq!(t.content, "Letters");
    assert_eq!([1, 2, 3, 4].map(|i| t.format_at(i).size), [48.0, 96.0, 96.0, 48.0]);
    assert_eq!((undo_steps(&h), last_undo(&h).as_str()), (steps + 1, "Font Size"));
    let editing = |h: &Harness<'_, AnyVectorApp>| h.state().doc().unwrap().text_edit.as_ref().map(|te| (te.caret, te.anchor));
    click(&mut h, size);
    tap(&mut h, Key::Escape);
    assert_eq!(editing(&h), Some((4, 2)), "Escape in the field ended the editing of the text");
    // the next keys are the text's again
    type_in(&mut h, "x");
    assert_eq!(text_of(&h, id).content, "Lexers");
    tap(&mut h, Key::Escape);
    assert_eq!(editing(&h), None);
}

// ---- pictures ----

fn pictured<'a>(font: &str) -> (Harness<'a, AnyVectorApp>, [u64; 2]) {
    let mut h = doc_harness();
    h.state_mut().set_tool(ToolId::Text);
    let ids = add_texts(&mut h, font);
    (h, ids)
}

/// The installed font of these that comes first, else any other than `not`.
fn one_of(names: &[&str], not: &str) -> String {
    let list = vector_core::text::fonts().lock().font_list();
    let found = names.iter().find(|n| list.iter().any(|f| f.name == **n)).map(|n| n.to_string());
    found.unwrap_or_else(|| list.iter().find(|f| f.name != not).unwrap().name.clone())
}

/// The font list of the property bar: the names in their own letters, symbol fonts with some of
/// their characters, what typing finds, and the texts in the font pointed at (#187, #194).
#[test]
#[ignore]
fn visual_font_list() {
    let [a, _] = two_fonts();
    let (mut h, ids) = pictured(&a);
    open_list(&mut h, BOX);
    samples(&mut h);
    save(&mut h, "fonts_01_list");
    for (k, typed) in ["sans", "wing", "symbol", "gothic", "zzzz"].into_iter().enumerate() {
        h.key_press_modifiers(egui::Modifiers { ctrl: true, command: true, ..Default::default() }, Key::A);
        h.step();
        type_in(&mut h, typed);
        samples(&mut h);
        save(&mut h, &format!("fonts_02_typed_{}_{typed}", k + 1));
    }
    tap(&mut h, Key::Escape);
    let b = one_of(&["Impact", "Comic Sans MS", "DejaVu Serif"], &a);
    open_list(&mut h, BOX);
    type_in(&mut h, &b);
    samples(&mut h);
    let p = row(&h, &b).center();
    move_to(&mut h, p);
    settle(&mut h);
    assert_eq!(preview(&h).as_deref(), Some(b.as_str()));
    save(&mut h, "fonts_03_preview");
    tap(&mut h, Key::Escape);
    save(&mut h, "fonts_04_escape");
    open_list(&mut h, BOX);
    type_in(&mut h, &b);
    tap(&mut h, Key::Enter);
    assert!(ids.iter().all(|id| fonts_of(&h, *id)[0] == [b.clone()]));
    save(&mut h, "fonts_05_chosen");
    // the one used last comes first
    open_list(&mut h, BOX);
    let p = box_rect(&h, BOX).center() + egui::vec2(0.0, 60.0);
    h.input_mut().events.push(egui::Event::PointerMoved(p));
    h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 1e6), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE, source: egui::MouseWheelSource::Unknown });
    samples(&mut h);
    save(&mut h, "fonts_06_recent");
}

/// The other font lists are the same one: the Text docker, Edit Text, Bullets and Numbering, Find
/// and Replace, Glyphs.
#[test]
#[ignore]
fn visual_font_lists_elsewhere() {
    let [a, _] = two_fonts();
    let b = one_of(&["Comic Sans MS", "Impact", "DejaVu Serif"], &a);
    let mut h = dock_harness(&[DockerId::Text]);
    h.state_mut().set_tool(ToolId::Text);
    let ids = add_texts(&mut h, &a);
    let shot = |h: &mut Harness<'_, AnyVectorApp>, id: &'static str, name: &str| {
        open_list(h, id);
        type_in(h, &b);
        samples(h);
        save(h, name);
        assert!(ids.iter().all(|id| fonts_of(h, *id)[0] == [a.clone()]));
        tap(h, Key::Escape);
        assert!(!list_open(h, id));
    };
    shot(&mut h, "tx_font", "fonts_10_text_docker");
    h.state_mut().dockers.show(DockerId::Glyphs);
    settle(&mut h);
    shot(&mut h, "gl_font", "fonts_11_glyphs");
    h.state_mut().dockers.show(DockerId::FontSampler);
    settle(&mut h);
    shot(&mut h, "fs_font", "fonts_15_font_sampler");
    h.state_mut().dockers.show(DockerId::FindReplace);
    let fr = &mut h.state_mut().dockers.ui.fr;
    (fr.mode, fr.rep, fr.font_find, fr.font_rep) = (1, 3, Some(a.clone()), Some(a.clone()));
    settle(&mut h);
    shot(&mut h, "fr_font_rep", "fonts_12_find_and_replace");
    run_cmd(&mut h, Cmd::EditText);
    settle(&mut h);
    shot(&mut h, "et_font", "fonts_13_edit_text");
    h.state_mut().dialogs.edit_text = None;
    // bullets are for paragraph text
    let d = h.state_mut().doc_mut().unwrap();
    d.modify("test", |doc, _| {
        for id in ids {
            if let ObjKind::Text(t) = &mut doc.find_mut(id).unwrap().kind {
                t.kind = vector_core::text::TextKind::Paragraph { width: 300.0, height: 60.0 };
            }
        }
    });
    run_cmd(&mut h, Cmd::TextBullets);
    settle(&mut h);
    let st = h.state_mut().dialogs.bullets.as_mut().expect("Bullets and Numbering");
    (st.on, st.list.use_para_font) = (true, false);
    settle(&mut h);
    shot(&mut h, "bullet_font", "fonts_14_bullets");
}

/// The note about a missing Chinese font in the Chinese interface: both fonts by their names
/// (#191 showed "Impact" as the effect of that name).
#[test]
#[ignore]
fn visual_missing_font_note() {
    let mut h = doc_harness();
    h.state_mut().settings.language = "zh-CN".into();
    let note = vector_io::corel::ImportNote::FontSubstituted { missing: "思源宋体 CN".into(), used: "Impact".into() };
    h.state_mut().show_import_notes("Open", std::path::Path::new("shop sign.cdr"), &[note.describe(1)]);
    save(&mut h, "fonts_20_missing_font_note");
    let mut drawn = vec![];
    texts_drawn(&h, &mut drawn);
    let said = drawn.iter().map(|t| t.0.as_str()).find(|t| t.contains("思源宋体 CN")).expect("no note");
    h.state_mut().settings.language = "en-US".into();
    assert!(said.contains("Impact") && !said.contains("冲击效果"), "{said}");
    h.step();
}

/// Letters changed with the Shape tool: their nodes, some of them picked, moved, turned and made
/// larger, on a line, on a turned text and on a path; the Text docker's fields; the caret and the
/// selection of the Text tool where the letters are shown.
#[test]
#[ignore]
fn visual_letters() {
    let mut h = dock_harness(&[DockerId::Text]);
    h.state_mut().dockers.ui.tx.more = [true; 3];
    h.state_mut().set_tool(ToolId::Shape);
    h.state_mut().settings.crosshair_cursor = false;
    let font = two_fonts()[0].clone();
    let ids = {
        let d = h.state_mut().doc_mut().unwrap();
        let f = CharFormat { font, size: 64.0, ..CharFormat::default() };
        let mut round = TextObj::artistic("Around the bend", CharFormat { size: 40.0, ..f.clone() });
        let mut arc = kurbo::BezPath::new();
        arc.move_to((0.0, 0.0));
        arc.curve_to((120.0, -170.0), (330.0, -170.0), (450.0, 0.0));
        round.on_path = Some(vector_core::text::TextOnPath { path: vector_core::path::NodePath::from_bez(&arc), offset: 20.0, distance: 0.0, flip: false });
        let texts = [(TextObj::artistic("Letters", f.clone()), Affine::translate((80.0, 150.0))), (TextObj::artistic("Turned", f), Affine::translate((120.0, 380.0)) * Affine::rotate(-0.35)), (round, Affine::translate((80.0, 640.0)))];
        texts.map(|(t, tr)| {
            let id = d.doc.new_id();
            d.add_objects("test", vec![Object::new(id, ObjKind::Text(t), tr, Style::text_default())]);
            id
        })
    };
    h.state_mut().doc_mut().unwrap().selection = ids.to_vec();
    settle(&mut h);
    save(&mut h, "letters_01_nodes");
    let all: Vec<(u64, usize, usize)> = ids.iter().flat_map(|id| [1, 3, 4].map(|i| (*id, 0, i))).collect();
    h.state_mut().doc_mut().unwrap().node_sel = all.clone();
    settle(&mut h);
    type_in_bar(&mut h, "6c424d40", "10");
    type_in_bar(&mut h, "12c95c15", "30");
    type_in_bar(&mut h, "4ac1bf22", "25");
    move_to(&mut h, egui::pos2(900.0, 900.0));
    save(&mut h, "letters_02_changed");
    // dragged by one of them, straight up on the page: each along its own line or path
    let a = node(&h, ids[0], 3);
    let (a, b) = (scr(&h, a), scr(&h, (a.0, a.1 - 30.0)));
    drag(&mut h, a, b);
    move_to(&mut h, egui::pos2(900.0, 900.0));
    save(&mut h, "letters_03_dragged");
    // superscript, small capitals
    pick(&mut h, ids[0], &[5, 6]);
    for key in ["4a39f90c", "fb439ed7"] {
        let r = bar_item(&h, key).1;
        click(&mut h, r.center());
        settle(&mut h);
    }
    move_to(&mut h, egui::pos2(900.0, 900.0));
    save(&mut h, "letters_04_position_and_capitals");
    // the Text tool: the letters selected, and the caret, where they are shown
    h.state_mut().set_tool(ToolId::Text);
    for (k, id) in ids.into_iter().enumerate() {
        let d = h.state_mut().doc_mut().unwrap();
        d.selection = vec![id];
        d.text_edit = Some(crate::docview::TextEdit { obj: id, caret: 5, anchor: 1, blink: 0.0 });
        settle(&mut h);
        save(&mut h, &format!("letters_05_selected_{}", k + 1));
    }
}
