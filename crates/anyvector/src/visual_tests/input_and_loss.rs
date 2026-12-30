//! What is typed goes where it was typed, files are not replaced without asking, and work in dialogs and dockers is not
//! lost or put into another drawing.

use super::*;
use crate::dockers::{DockerId, ExportItem};
use egui::Key;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;
use vector_core::object::RectShape;
use vector_core::{ObjKind, Object};

type H<'a> = Harness<'a, AnyVectorApp>;

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("anyvector-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn rect(h: &mut H, at: (f64, f64)) -> u64 {
    let d = h.state_mut().doc_mut().unwrap();
    let id = d.doc.new_id();
    let shape = RectShape { w: 40.0, h: 40.0, radii: [0.0; 4], corner: vector_core::object::CornerType::Round };
    let mut o = Object::new(id, ObjKind::Rect(shape), Affine::translate(at), vector_core::Style::default());
    o.style.fill = vector_core::Fill::Solid(vector_core::Color::BLACK);
    d.add_objects("test", vec![o]);
    id
}

fn answer(h: &mut H, label: &str) {
    h.get_all_by_label(label).last().unwrap().click_accesskit();
    settle(h);
}

fn all(h: &mut H) {
    h.input_mut().events.push(egui::Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND });
    h.step();
}

#[test]
fn an_export_over_a_file_that_is_there_asks_first() {
    let mut h = dialog_harness();
    let dir = folder("replace");
    let file = dir.join("mine.txt");
    let write = |h: &mut H, asked: bool| {
        let f = file.clone();
        crate::dialogs::before_replacing(h.state_mut(), "Export", &[file.clone()], asked.then_some(file.as_path()), move |_| std::fs::write(&f, "new").unwrap());
        settle(h);
    };
    let holds = || std::fs::read_to_string(&file).unwrap();
    write(&mut h, false);
    assert_eq!(holds(), "new", "nothing is there: no question");
    std::fs::write(&file, "mine").unwrap();
    write(&mut h, false);
    assert!(h.state().dialogs.any_modal_open());
    answer(&mut h, "No");
    assert_eq!((holds().as_str(), h.state().dialogs.any_modal_open()), ("mine", false));
    write(&mut h, false);
    answer(&mut h, "Yes");
    assert_eq!(holds(), "new");
    // the system's dialog asked about it
    std::fs::write(&file, "mine").unwrap();
    write(&mut h, true);
    assert_eq!(holds(), "new");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn send_to_and_publish_to_pdf_ask_before_they_replace() {
    let mut h = dialog_harness();
    rect(&mut h, (50.0, 50.0));
    let dir = folder("sendto");
    h.state_mut().save_copy_to(dir.clone(), "a folder");
    let copy = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    std::fs::write(&copy, "mine").unwrap();
    h.state_mut().save_copy_to(dir.clone(), "a folder");
    settle(&mut h);
    answer(&mut h, "No");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "mine");
    let pdf = dir.join("a.pdf");
    std::fs::write(&pdf, "mine").unwrap();
    let mut st = crate::dialogs::export::PdfState::new(h.state(), true);
    st.path = pdf.display().to_string();
    h.state_mut().dialogs.pdf = Some(st);
    settle(&mut h);
    answer(&mut h, "Save");
    answer(&mut h, "No");
    assert!(h.state().dialogs.pdf.is_some(), "back in the dialog, to give another name");
    assert_eq!(std::fs::read_to_string(&pdf).unwrap(), "mine");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn drawings_of_the_same_name_have_a_backup_each() {
    let mut h = dialog_harness();
    h.state_mut().new_default_document();
    let dir = folder("backups");
    let a = h.state_mut();
    a.dialogs.new_doc = None;
    a.docs.iter_mut().for_each(|d| {
        (d.path, d.title, d.last_saved_backup) = (None, "Same.cdr".into(), -100.0);
        d.history.touch();
    });
    let n = a.docs.len();
    (a.settings.auto_backup, a.settings.auto_backup_minutes, a.settings.auto_backup_dir) = (true, 1, Some(dir.clone()));
    h.step();
    h.state_mut().settings.auto_backup = false;
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
    names.sort();
    assert_eq!((n, names), (2, vec!["AutoBackup_of_Same (2).cdr".to_string(), "AutoBackup_of_Same.cdr".to_string()]));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_script_editor_asks_about_a_changed_script() {
    let mut h = dialog_harness();
    h.state_mut().dialogs.script_editor = Some(crate::dialogs::forms::ScriptEditorState { code: "let a = 1;".into(), dirty: true, ..Default::default() });
    settle(&mut h);
    answer(&mut h, "Close");
    answer(&mut h, "Cancel");
    assert_eq!(h.state().dialogs.script_editor.as_ref().map(|s| (s.dirty, s.then)), Some((true, None)));
    answer(&mut h, "Close");
    answer(&mut h, "No");
    assert!(h.state().dialogs.script_editor.is_none());
}

#[test]
fn the_export_docker_keeps_to_the_drawing_of_each_item() {
    let mut h = dialog_harness();
    let first = rect(&mut h, (50.0, 50.0));
    h.state_mut().new_default_document();
    h.state_mut().dialogs.new_doc = None;
    settle(&mut h);
    let dir = folder("export-docker");
    let a = h.state_mut();
    a.docs[1].doc.pages[0].layers.iter_mut().for_each(|l| l.objects.clear());
    let item = |doc| ExportItem { doc, page: None, object: Some(first), name: "same".into(), suffix: String::new(), format: 2, folder: dir.clone(), selected: false, dpi: 72.0 };
    let (of_first, of_second) = (item(a.docs[0].group), item(a.docs[1].group));
    // the second drawing is in front and has no such object
    assert_eq!(a.active, Some(1));
    crate::dockers::misc::export_items(a, vec![of_first.clone(), of_first]);
    assert!(crate::exec::export_item_to(a, &of_second, &dir.join("none.svg")).is_err());
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path().file_stem().unwrap().to_string_lossy().to_string()).collect();
    names.sort();
    assert_eq!(names, ["same", "same (2)"], "items of one name don't replace each other");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A value typed in the property bar goes to the object it was typed for, also when a click on the drawing ends it.
#[test]
fn a_click_on_the_drawing_takes_the_typed_value() {
    let mut h = dialog_harness();
    h.state_mut().doc_mut().unwrap().doc.settings.unit = vector_core::Unit::Millimeters;
    let (a, b) = (rect(&mut h, (60.0, 60.0)), rect(&mut h, (300.0, 300.0)));
    h.state_mut().tool = crate::tools::ToolId::Pick;
    h.state_mut().doc_mut().unwrap().selection = vec![a];
    settle(&mut h);
    let place = |h: &H, id: u64| h.state().doc().unwrap().doc.find(id).unwrap().bounds().center().x;
    let other = place(&h, b);
    let field = h.get_all_by_role(egui::accesskit::Role::TextInput).map(|n| n.rect()).filter(|r| r.top() > 60.0 && r.bottom() < 115.0).min_by(|p, q| (p.left(), p.top()).partial_cmp(&(q.left(), q.top())).unwrap()).unwrap();
    click(&mut h, field.center());
    all(&mut h);
    type_letters(&mut h, "50,5");
    let at = scr(&h, (320.0, 320.0));
    click(&mut h, at);
    settle(&mut h);
    assert!((place(&h, a) - 50.5 * 72.0 / 25.4).abs() < 1e-6, "{}", place(&h, a));
    assert_eq!((place(&h, b), h.state().doc().unwrap().selection.clone()), (other, vec![b]));
}

/// Values typed letter by letter in a field that keeps them in another unit, with a decimal point or a comma.
#[test]
fn a_length_typed_in_millimeters_keeps_its_decimals() {
    for (typed, unit, want) in [("7.5", 72.0 / 25.4, 7.5), ("7,5", 72.0 / 25.4, 7.5), ("12.5", 612.0 / 100.0, 12.5), ("1234,5", 1.0, 1234.5)] {
        let mut h = Harness::builder().with_accessibility_check(false).renderer(test_renderer()).build_ui_state(
            |ui, v: &mut f64| {
                let mut x = *v / unit;
                if ui.add(egui::DragValue::new(&mut x).max_decimals(0)).changed() {
                    *v = x * unit;
                }
            },
            3.0 * unit,
        );
        h.step();
        h.get_by_role(egui::accesskit::Role::SpinButton).focus();
        h.step();
        h.input_mut().events.push(egui::Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND });
        h.step();
        for c in typed.chars() {
            h.input_mut().events.push(egui::Event::Text(c.into()));
            h.step();
        }
        h.input_mut().events.push(egui::Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
        h.step();
        assert!((*h.state() / unit - want).abs() < 1e-9, "{typed}: {}", *h.state() / unit);
    }
}

#[test]
fn escape_closes_the_open_list_and_not_its_dialog() {
    let mut h = Harness::builder().with_accessibility_check(false).with_size(egui::vec2(800.0, 600.0)).renderer(test_renderer()).build_ui_state(
        |ui, closed: &mut bool| {
            let ((), dismissed) = crate::dialogs::window(ui.ctx(), "esc_list", "Test", egui::vec2(300.0, 200.0), |ui| {
                egui::ComboBox::from_id_salt("list").selected_text("shown").show_ui(ui, |ui| {
                    let _ = ui.selectable_label(false, "entry");
                });
            });
            *closed |= dismissed;
        },
        false,
    );
    h.run_steps(3);
    h.get_by_role(egui::accesskit::Role::ComboBox).click();
    h.run_steps(3);
    assert!(h.query_by_label("entry").is_some());
    for closed in [false, true] {
        h.key_press(Key::Escape);
        h.run_steps(3);
        assert_eq!((h.query_by_label("entry").is_some(), *h.state()), (false, closed));
    }
}

/// The windows that lie over the drawing keep the keys from it.
#[test]
fn delete_in_a_window_leaves_the_drawing_alone() {
    let mut h = dialog_harness();
    let id = rect(&mut h, (50.0, 50.0));
    let delete = |h: &mut H| {
        h.state_mut().doc_mut().unwrap().selection = vec![id];
        h.key_press(Key::Delete);
        settle(h);
        h.state().doc().unwrap().doc.find(id).is_none()
    };
    h.state_mut().dialogs.updates = true;
    assert!(h.state().dialogs.any_modal_open());
    h.state_mut().dialogs.updates = false;
    h.state_mut().dialogs.object_data_manager = true;
    settle(&mut h);
    assert!(h.state().dialogs.any_modal_open() && !delete(&mut h));
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(!h.state().dialogs.any_modal_open() && delete(&mut h));
}

/// Edit Master: what is drawn meanwhile is part of the symbol when the editing ends.
#[test]
fn an_object_drawn_while_a_symbol_is_edited_goes_into_it() {
    let mut h = dialog_harness();
    let id = rect(&mut h, (50.0, 50.0));
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    run_cmd(&mut h, Cmd::NewSymbol);
    settle(&mut h);
    if h.query_by_label("OK").is_some() {
        answer(&mut h, "OK");
    }
    assert_eq!(h.state().doc().unwrap().doc.symbols[0].objects.len(), 1);
    run_cmd(&mut h, Cmd::SymbolEditMaster);
    settle(&mut h);
    let new = rect(&mut h, (120.0, 50.0));
    settle(&mut h);
    assert!(h.state().doc().unwrap().focus.contains(&new), "drawn as the rest of the symbol, not dimmed");
    run_cmd(&mut h, Cmd::SymbolFinish);
    settle(&mut h);
    let d = &h.state().doc().unwrap().doc;
    assert_eq!((d.symbols[0].objects.len(), d.pages[0].all_objects().count()), (2, 1));
}

/// Symbols inside symbols go along when drawings are put together.
#[test]
fn a_nested_symbol_keeps_its_parts_when_drawings_are_combined() {
    let doc = |w: f64| {
        let mut d = vector_core::Document::new(200.0, 200.0);
        let shape = RectShape { w, h: 10.0, radii: [0.0; 4], corner: vector_core::object::CornerType::Round };
        let ids = [d.new_id(), d.new_id(), d.new_id()];
        let inst = |id, symbol| Object::new(id, ObjKind::Symbol(symbol), Affine::IDENTITY, Default::default());
        let part = Object::new(ids[0], ObjKind::Rect(shape), Affine::IDENTITY, Default::default());
        d.symbols.push(vector_core::document::SymbolDef { id: 1, name: "in".into(), objects: vec![part], link: None });
        d.symbols.push(vector_core::document::SymbolDef { id: 2, name: "out".into(), objects: vec![inst(ids[1], 1)], link: None });
        d.pages[0].layers.last_mut().unwrap().objects.push(inst(ids[2], 2));
        d
    };
    let (a, b) = (doc(10.0), doc(70.0));
    let both = crate::dialogs::export::combine_documents(&[&a, &b]).unwrap();
    let widths: Vec<f64> = both.pages.iter().flat_map(|p| p.all_objects()).map(|o| both.bounds_of(o).width().round()).collect();
    assert_eq!(widths, [10.0, 70.0]);
}

#[test]
fn a_color_style_is_renamed_in_its_docker() {
    let mut h = dialog_harness();
    let a = h.state_mut();
    a.doc_mut().unwrap().doc.color_styles = vec![vector_core::color::NamedColor::new("Old", vector_core::Color::BLACK)];
    a.dockers.show(DockerId::ColorStyles);
    a.dockers.ui.cs.sel = vec![(None, 0)];
    settle(&mut h);
    let name = |h: &H| h.state().doc().unwrap().doc.color_styles[0].name.clone();
    let field = h.get_all_by_role(egui::accesskit::Role::TextInput).find(|n| n.value().as_deref() == Some("Old")).expect("the name").rect().center();
    for (text, end, want) in [("Brand", Key::Escape, "Old"), ("Brand", Key::Enter, "Brand")] {
        click(&mut h, field);
        all(&mut h);
        type_letters(&mut h, text);
        key(&mut h, end, true);
        h.step();
        key(&mut h, end, false);
        settle(&mut h);
        assert_eq!(name(&h), want);
    }
}

#[test]
fn options_for_snapping_and_scripts_count() {
    let mut h = dialog_harness();
    rect(&mut h, (50.0, 50.0));
    let a = h.state_mut();
    a.settings.snap_to_objects = true;
    let d = a.doc_mut().unwrap();
    d.doc.settings.snap_to_objects = true;
    d.doc.settings.snap_off = false;
    let center = d.doc.pages[0].all_objects().next().unwrap().bounds().center();
    let near = center + kurbo::Vec2::new(0.5, 0.5);
    let label = |a: &AnyVectorApp| crate::tools::snap_point_ex(a.doc().unwrap(), &a.settings, near, &[], None).1;
    assert_eq!(label(a), Some("Center"));
    a.settings.snap_modes[7] = false;
    assert_ne!(label(a), Some("Center"));
    let (own, other) = (crate::scripting::scripts_dir().join("a.rhai"), PathBuf::from("elsewhere").join("a.rhai"));
    a.settings.trust_scripts = false;
    assert_eq!([&own, &other].map(|p| crate::scripting::trusted(a, p)), [true, false]);
    a.settings.trust_scripts = true;
    assert!(crate::scripting::trusted(a, &other));
}

#[test]
fn new_contents_of_a_powerclip_are_centered_as_the_option_says() {
    // (mode, contents overlapping the frame or far from it) -> centered?
    for (mode, far, want) in [(0, true, true), (0, false, false), (1, false, true), (2, true, false)] {
        let mut d = vector_core::Document::new(500.0, 500.0);
        let shape = |w: f64| ObjKind::Rect(RectShape { w, h: w, radii: [0.0; 4], corner: vector_core::object::CornerType::Round });
        let (f, c) = (d.new_id(), d.new_id());
        let at = if far { 300.0 } else { 90.0 };
        let list = &mut d.pages[0].layers.last_mut().unwrap().objects;
        list.push(Object::new(f, shape(100.0), Affine::IDENTITY, Default::default()));
        list.push(Object::new(c, shape(20.0), Affine::translate((at, at)), Default::default()));
        let frame = d.find(f).unwrap().bounds().center();
        vector_core::ops::powerclip_centered(&mut d, &[c], f, mode).unwrap();
        let off = (d.find(c).unwrap().bounds().center() - frame).hypot();
        assert_eq!(off < 1e-6, want, "mode {mode}, far {far}: {off}");
    }
}
