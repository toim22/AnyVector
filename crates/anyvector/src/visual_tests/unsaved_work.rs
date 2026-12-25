//! Work that must not get lost: changes when the window closes in the full-screen preview or while it is minimized, and
//! what other programs save for bitmaps and inserted objects.

use super::*;
use egui::{Key, Modifiers, ViewportCommand as C};
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use vector_core::codes::Special;
use vector_core::document::ImageData;
use vector_core::object::ImageObj;
use vector_core::{Document, ObjId};

type H<'a> = Harness<'a, AnyVectorApp>;

const GRAY: [u8; 4] = [90, 90, 90, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

const QUESTION: &str = "Save changes to the following documents before closing?";

// ---- closing while the drawing window doesn't show ----

/// A click on the window's X. Does the window stay?
fn close_window(h: &mut H) -> bool {
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    h.step();
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.clear();
    stays(h)
}

/// What the last frame told the window that is being closed.
fn stays(h: &H) -> bool {
    let told = &h.output().viewport_output[&egui::ViewportId::ROOT].commands;
    // (a `Close` after a `CancelClose` closes it with the next frame)
    let last = told.iter().rev().find(|c| matches!(c, C::Close | C::CancelClose));
    last.expect("the window is told") == &C::CancelClose
}

/// AnyVector was busy: a key and the click on X come together.
fn close_window_with_key(h: &mut H, modifiers: Modifiers, key: Key) -> bool {
    h.input_mut().events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
    close_window(h)
}

/// What eframe does while the window is minimized: it draws no frame, it only calls `App::logic`. Returns what the
/// window is told to do. Wayland doesn't say that it is minimized (None).
pub(super) fn minimized(h: &mut H, minimized: Option<bool>, events: Vec<egui::ViewportEvent>) -> Vec<egui::ViewportCommand> {
    let mut input = egui::RawInput::default();
    input.viewports.insert(egui::ViewportId::ROOT, egui::ViewportInfo { minimized, events, ..Default::default() });
    let (ctx, mut frame) = (h.ctx.clone(), eframe::Frame::_new_kittest());
    let out = ctx.run_logic(&input, |ctx| eframe::App::logic(h.state_mut(), ctx, &mut frame));
    out.viewport_commands.get(&egui::ViewportId::ROOT).cloned().unwrap_or_default()
}

fn full_screen(h: &mut H) {
    run_cmd(h, Cmd::FullScreenPreview);
    h.step();
    assert!(h.state().fullscreen_preview);
}

#[test]
fn closing_the_window_in_the_full_screen_preview_asks_about_unsaved_work() {
    let mut h = dialog_harness();
    add_selected_rect(&mut h);
    for cmd in [Cmd::FullScreenPreview, Cmd::PreviewSelectedOnly] {
        run_cmd(&mut h, cmd);
        h.step();
        assert!(h.state().fullscreen_preview);
        assert!(close_window(&mut h), "it closed without a question");
        // the question shows in the drawing window
        assert!(!h.state().fullscreen_preview && !h.state().preview_selected);
        settle(&mut h);
        assert!(has_label(&h, QUESTION) && !h.state().allow_close);
        h.state_mut().dialogs.confirm_quit = false;
        settle(&mut h);
    }
    h.state_mut().docs[0].history.mark_saved();
    full_screen(&mut h);
    assert!(!close_window(&mut h), "nothing to ask about");
}

#[test]
fn a_key_pressed_just_before_the_window_is_closed_counts() {
    let mut h = dialog_harness();
    let path = temp_file("closing_with_a_key", "a.cdr");
    let count = |doc: &Document| doc.pages[0].all_objects().count();
    for preview in [false, true] {
        for saved in [false, true] {
            add_selected_rect(&mut h);
            if saved {
                h.state_mut().docs[0].history.mark_saved();
            }
            h.state_mut().fullscreen_preview = preview;
            h.step();
            assert!(close_window_with_key(&mut h, Modifiers::NONE, Key::Delete), "preview: {preview}, saved: {saved}");
            assert_eq!(count(&h.state().docs[0].doc), 0);
            settle(&mut h);
            assert!(has_label(&h, QUESTION));
            click_label(&mut h, "Cancel");
        }
        // saved with Ctrl+S: nothing is left to ask
        add_selected_rect(&mut h);
        h.state_mut().docs[0].path = Some(path.clone());
        h.state_mut().fullscreen_preview = preview;
        h.step();
        assert!(!close_window_with_key(&mut h, Modifiers::CTRL | Modifiers::COMMAND, Key::S), "preview: {preview}");
        assert!(!h.state().dialogs.confirm_quit);
        assert_eq!(count(&vector_io::open(&path).unwrap()), 1);
        // (the test goes on after the end)
        h.state_mut().allow_close = false;
        h.state_mut().dialogs.cdr_note = None;
        run_cmd(&mut h, Cmd::Delete);
    }
}

/// Settings that can't be written keep the window open only where it can say so.
#[test]
fn settings_that_cant_be_saved_are_told_after_the_preview_and_dont_keep_a_hidden_window() {
    use egui::ViewportEvent::Close;
    let dir = temp_file("closing_settings", "x").parent().unwrap().to_path_buf();
    std::fs::write(dir.join("AnyVector"), b"").unwrap();
    let to = |f: PathBuf| crate::settings::TEST_FILE.with(|t| *t.borrow_mut() = Some(f));
    let mut h = dialog_harness();
    to(dir.join("settings.json"));
    h.state().settings.save();
    to(dir.join("AnyVector").join("settings.json"));
    assert_eq!(minimized(&mut h, None, vec![Close]), []);
    full_screen(&mut h);
    assert!(close_window(&mut h));
    settle(&mut h);
    assert!(!h.state().fullscreen_preview && h.state().dialogs.message_box.is_some());
    h.state_mut().dialogs.message_box = None;
    assert!(!close_window(&mut h), "told once");
    // told after "No" as well: the window goes on, and asks when it is closed later
    to(dir.join("settings.json"));
    h.state().settings.save();
    to(dir.join("AnyVector").join("settings.json"));
    h.state_mut().allow_close = false;
    add_selected_rect(&mut h);
    assert!(close_window(&mut h));
    settle(&mut h);
    click_label(&mut h, "No");
    assert!(h.state().dialogs.message_box.is_some());
    h.state_mut().dialogs.message_box = None;
    assert!(close_window(&mut h) && h.state().dialogs.confirm_quit);
    crate::settings::TEST_FILE.with(|t| *t.borrow_mut() = None);
}

/// From its button in the taskbar.
#[test]
fn a_minimized_window_comes_back_to_ask_before_it_closes() {
    use egui::ViewportEvent::Close;
    let mut h = dialog_harness();
    assert_eq!(minimized(&mut h, Some(true), vec![Close]), [], "nothing to ask about");
    add_selected_rect(&mut h);
    for (known, preview) in [(Some(true), false), (Some(true), true), (None, false)] {
        h.state_mut().fullscreen_preview = preview;
        h.step();
        let told = minimized(&mut h, known, vec![Close]);
        assert!(told.contains(&C::CancelClose), "{told:?}");
        assert_eq!(told.ends_with(&[C::Minimized(false), C::Focus]), known.is_some(), "{told:?}");
        settle(&mut h);
        assert!(has_label(&h, QUESTION));
        h.state_mut().dialogs.confirm_quit = false;
        settle(&mut h);
    }
    // the only change was made in another program
    let id = picture(&mut h, GRAY);
    let file = edit(&mut h);
    h.state_mut().docs[0].history.mark_saved();
    paint(&file, RED);
    assert!(minimized(&mut h, Some(true), vec![Close]).contains(&C::CancelClose));
    assert_eq!(shown(&h, 0, id), RED);
    // "No" was the answer
    h.state_mut().allow_close = true;
    assert_eq!(minimized(&mut h, Some(true), vec![Close]), []);
    let _ = std::fs::remove_file(file);
}

#[test]
fn backups_are_made_in_the_full_screen_preview_and_while_minimized() {
    let mut h = dialog_harness();
    let dir = temp_file("hidden_backup", "x").parent().unwrap().to_path_buf();
    add_selected_rect(&mut h);
    let s = &mut h.state_mut().settings;
    (s.auto_backup, s.auto_backup_minutes, s.auto_backup_dir) = (true, 1, Some(dir.clone()));
    for in_preview in [true, false] {
        if in_preview {
            full_screen(&mut h);
        }
        h.state_mut().docs[0].last_saved_backup = -100.0;
        if in_preview {
            h.step();
            assert!(h.state().fullscreen_preview);
        } else {
            minimized(&mut h, None, vec![]);
        }
        let made: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap()).filter(|f| f.file_name().to_string_lossy().starts_with("AutoBackup_of_")).collect();
        assert_eq!(made.len(), 1, "in the preview: {in_preview}");
        std::fs::remove_file(made[0].path()).unwrap();
    }
}

/// egui closes the window with Ctrl+Q when nothing else takes it.
#[test]
fn ctrl_q_closes_nothing() {
    let mut h = dialog_harness();
    add_selected_rect(&mut h);
    h.state_mut().docs[0].history.mark_saved();
    let ctrl_q = |h: &mut H| {
        h.input_mut().events.push(egui::Event::Key { key: Key::Q, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::CTRL | Modifiers::COMMAND });
        h.step();
        let told = &h.output().viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(!told.contains(&C::Close), "{told:?}");
        settle(h);
    };
    run_cmd(&mut h, Cmd::InsertObject);
    let st = h.state_mut().dialogs.insert_object.as_mut().unwrap();
    (st.from_file, st.path) = (true, "typed".into());
    h.step();
    ctrl_q(&mut h);
    assert_eq!(h.state().dialogs.insert_object.as_ref().unwrap().path, "typed");
    h.state_mut().dialogs.insert_object = None;
    // in a menu
    let at = scr(&h, (150.0, 130.0));
    right_click(&mut h, at);
    assert!(egui::Popup::is_any_open(&h.ctx));
    ctrl_q(&mut h);
    key(&mut h, Key::Escape, true);
    settle(&mut h);
    let is_rect = |h: &H| matches!(h.state().docs[0].page_ref().all_objects().next().unwrap().kind, ObjKind::Rect(_));
    assert!(is_rect(&h));
    assert!(!egui::Popup::is_any_open(&h.ctx));
    // what it is for
    ctrl_q(&mut h);
    assert!(!is_rect(&h));
}

// ---- a drawing in two windows (Window ▸ New Window) ----

fn objects_in(file: &Path) -> usize {
    vector_io::open(file).unwrap().pages[0].all_objects().count()
}

/// The title of the drawing, and its nudge distance: changing them is no step to undo.
fn title_and_nudge(file: &Path) -> (String, f64) {
    let doc = vector_io::open(file).unwrap();
    (doc.info.title, doc.settings.nudge)
}

/// A drawing with one object in its file and two in its two windows.
fn two_windows(h: &mut H, file: &Path) {
    while !h.state().docs.is_empty() {
        h.state_mut().close_doc_now(0);
    }
    new_drawing(h);
    add_selected_rect(h);
    h.state_mut().docs[0].path = Some(file.to_path_buf());
    let _ = std::fs::remove_file(file);
    assert!(h.state_mut().save_doc(0, false));
    run_cmd(h, Cmd::NewWindow);
    add_selected_rect(h);
    h.step();
}

#[test]
fn a_drawing_in_two_windows_is_asked_about_and_saved_once() {
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    h.state_mut().settings.backup_on_save = true;
    let file = temp_file("two_windows", "a.cdr");
    let backup = file.with_file_name("Backup_of_a.cdr");
    for front in 0..2 {
        // Exit
        two_windows(&mut h, &file);
        h.state_mut().active = Some(front);
        h.state_mut().docs[front].doc.info.title = "Poster".into();
        assert!(close_window(&mut h));
        settle(&mut h);
        assert!(has_label(&h, QUESTION));
        click_label(&mut h, "Yes");
        assert_eq!((objects_in(&file), objects_in(&backup)), (2, 1), "Exit");
        assert_eq!((title_and_nudge(&file).0.as_str(), title_and_nudge(&backup).0.as_str()), ("Poster", ""), "Exit");
        assert!(h.state().allow_close);
        h.state_mut().allow_close = false;
        // Close All
        two_windows(&mut h, &file);
        h.state_mut().active = Some(front);
        h.state_mut().docs[front].doc.settings.nudge = 7.0;
        run_cmd(&mut h, Cmd::CloseAll);
        settle(&mut h);
        assert!(has_label(&h, "Save changes to a.cdr?"));
        click_label(&mut h, "Yes");
        assert_eq!((objects_in(&file), objects_in(&backup)), (2, 1), "Close All");
        assert_eq!(title_and_nudge(&file).1, 7.0, "Close All");
        assert!(h.state().docs.is_empty() && h.state().dialogs.confirm_close.is_none());
        // and without saving
        two_windows(&mut h, &file);
        h.state_mut().active = Some(front);
        run_cmd(&mut h, Cmd::CloseAll);
        settle(&mut h);
        click_label(&mut h, "No");
        assert_eq!(objects_in(&file), 1);
        assert!(h.state().docs.is_empty() && h.state().dialogs.confirm_close.is_none());
    }
}

/// One of the windows is changed, another window comes to the front and the drawing is saved, all within one frame.
#[test]
fn the_window_changed_last_has_what_is_saved() {
    let mut h = dialog_harness();
    let file = temp_file("two_windows_newest", "a.cdr");
    for changed in 0..2 {
        for (front, save) in [(0, true), (1, true), (2, true), (0, false), (1, false), (2, false)] {
            two_windows(&mut h, &file);
            new_drawing(&mut h);
            h.state_mut().active = Some(changed);
            add_selected_rect(&mut h);
            h.state_mut().active = Some(front);
            if save {
                h.state_mut().save_all_then_quit();
                h.state_mut().quit_requested = false;
                assert_eq!(objects_in(&file), 3);
            }
            settle(&mut h);
            for d in &h.state().docs[..2] {
                assert_eq!((d.page_ref().all_objects().count(), d.history.is_modified()), (3, !save), "changed: {changed}, front: {front}");
            }
        }
    }
}

/// Also what was entered in the Save dialog.
#[test]
fn a_drawing_saved_from_one_window_is_saved_in_the_other() {
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    let dir = temp_file("two_windows_save_as", "x").parent().unwrap().to_path_buf();
    two_windows(&mut h, &dir.join("a.cdr"));
    let path = dir.join("b.cdr");
    // the second time only the title is new
    for title in ["Poster", "Flyer"] {
        // the window behind is the one being saved
        h.state_mut().active = Some(0);
        crate::dialogs::save_options::give_picked_paths(vec![Some(path.clone())]);
        run_cmd(&mut h, Cmd::SaveAs);
        h.state_mut().dialogs.save_options.as_mut().unwrap().req.title = title.into();
        h.state_mut().active = Some(1);
        crate::dialogs::save_options::confirm(h.state_mut());
        settle(&mut h);
        for d in &h.state().docs {
            assert_eq!((d.path.as_ref(), d.doc.info.title.as_str(), d.history.is_modified()), (Some(&path), title, false));
        }
    }
    assert!(!close_window(&mut h), "nothing to ask about");
}

/// The curve is finished when another window comes to the front, or its own closes.
#[test]
fn a_curve_being_drawn_goes_into_all_windows() {
    let mut h = dialog_harness();
    let file = temp_file("two_windows_curve", "a.cdr");
    for close in [false, true] {
        two_windows(&mut h, &file);
        h.state_mut().set_tool(crate::tools::ToolId::Polyline);
        for p in [(300.0, 300.0), (400.0, 300.0), (400.0, 400.0)] {
            tool_click(&mut h, p, egui::Vec2::ZERO);
        }
        h.step();
        assert_eq!(object_count(&h), 2, "still being drawn");
        if close {
            h.state_mut().request_close_doc(1);
        } else {
            run_cmd(&mut h, Cmd::WindowList(0));
        }
        settle(&mut h);
        assert_eq!(h.state().docs.len(), if close { 1 } else { 2 });
        for d in &h.state().docs {
            assert!(d.history.is_modified());
            assert_eq!(d.page_ref().all_objects().count(), 3, "close: {close}");
        }
    }
}

/// Another drawing comes to the front, to be asked about or because its file is opened once more.
#[test]
fn a_curve_being_drawn_stays_in_its_drawing() {
    let mut h = dialog_harness();
    new_drawing(&mut h);
    add_selected_rect(&mut h);
    let file = temp_file("curve_stays", "b.cdr");
    h.state_mut().docs[1].path = Some(file.clone());
    for (curves, way) in [(1, "Close"), (2, "Close All"), (3, "Open")] {
        h.state_mut().active = Some(0);
        h.state_mut().set_tool(crate::tools::ToolId::Polyline);
        let x = 100.0 * curves as f64;
        for p in [(x, 300.0), (x + 50.0, 300.0), (x + 50.0, 350.0)] {
            tool_click(&mut h, p, egui::Vec2::ZERO);
        }
        match way {
            "Close" => h.state_mut().request_close_doc(1),
            "Close All" => run_cmd(&mut h, Cmd::CloseAll),
            _ => assert!(h.state_mut().open_path(&file)),
        }
        settle(&mut h);
        let objects: Vec<usize> = h.state().docs.iter().map(|d| d.page_ref().all_objects().count()).collect();
        assert_eq!((h.state().active, objects, h.state().ts.is_busy()), (Some(1), vec![curves, 1], false), "{way}");
        if h.state().dialogs.confirm_close.is_some() {
            click_label(&mut h, "Cancel");
        }
    }
}

/// The nudge distance is being typed in the property bar, and the other window of the drawing is clicked.
#[test]
fn what_is_being_typed_counts_when_another_window_comes_to_the_front() {
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    let file = temp_file("two_windows_typed", "a.cdr");
    for (layout, clicked) in [(0, "tab"), (2, "title bar"), (2, "Maximize")] {
        two_windows(&mut h, &file);
        h.state_mut().doc_layout = layout;
        h.state_mut().docs[1].selection.clear();
        settle(&mut h);
        let field = super::contour_extrude::on_bar(&h, "a49dc96d");
        click(&mut h, egui::pos2(field.right() - 30.0, field.center().y));
        key_tap(&mut h, Key::A, None, Modifiers::COMMAND);
        h.step();
        h.input_mut().events.push(egui::Event::Text("7 mm".into()));
        h.step();
        let (uid, name) = (h.state().docs[0].uid, h.state().docs[0].display_name());
        let at = match clicked {
            "tab" => {
                let mut texts = vec![];
                texts_drawn(&h, &mut texts);
                texts.into_iter().find(|t| t.0 == name).unwrap().1
            }
            "title bar" => h.ctx.read_response(egui::Id::unique(("doc_win_title", uid))).unwrap().rect,
            _ => h.ctx.read_response(egui::Id::unique(("doc_win_btn", uid, 1))).unwrap().rect,
        };
        click(&mut h, at.center());
        assert_eq!((h.state().active, h.state().doc_layout), (Some(0), if clicked == "title bar" { 2 } else { 0 }), "{clicked}");
        for d in &h.state().docs {
            assert!((d.doc.settings.nudge * 25.4 / 72.0 - 7.0).abs() < 0.02, "{clicked}: {}", d.doc.settings.nudge);
        }
    }
}

/// The area was dragged with the Crop tool, but not confirmed (Enter, a double click).
#[test]
fn a_crop_that_was_not_confirmed_goes_with_its_window() {
    let mut h = dialog_harness();
    two_windows(&mut h, &temp_file("two_windows_crop", "a.cdr"));
    h.state_mut().set_tool(crate::tools::ToolId::Crop);
    let ts = &mut h.state_mut().ts;
    (ts.crop_rect, ts.crop_angle) = (Some(kurbo::Rect::new(0.0, 0.0, 10.0, 10.0)), 30.0);
    h.state_mut().request_close_doc(1);
    settle(&mut h);
    assert_eq!((h.state().docs.len(), object_count(&h)), (1, 2));
    assert_eq!((h.state().ts.crop_rect, h.state().ts.crop_angle), (None, 0.0), "the next one starts upright");
}

// ---- signing out of Windows ----

#[cfg(windows)]
#[test]
fn signing_out_of_windows_waits_while_there_is_something_to_save() {
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::UI::WindowsAndMessaging::{ENDSESSION_CLOSEAPP, ENDSESSION_CRITICAL, ENDSESSION_LOGOFF, WM_CLOSE};
    let mut h = dialog_harness();
    let ends = [0, ENDSESSION_LOGOFF, ENDSESSION_CRITICAL];
    let save = |names: &str| Some(format!("Save changes to {names}?"));
    add_selected_rect(&mut h);
    h.state_mut().docs[0].history.mark_saved();
    h.step();
    assert!(ends.iter().all(|f| session_ends(*f).is_none()), "nothing to save");
    // in the very frame that changes the drawing
    key(&mut h, Key::Delete, true);
    let changed = (0..5).any(|_| {
        h.step();
        h.state().docs[0].history.is_modified()
    });
    assert!(changed);
    let first = h.state().docs[0].title.clone();
    for f in ends {
        assert_eq!(session_ends(f), save(&first));
    }
    // the setup of a new version closes AnyVector itself; other messages aren't answered here
    assert_eq!(session_ends(ENDSESSION_CLOSEAPP), None);
    assert_eq!(crate::session_end::refusal(WM_CLOSE, LPARAM(0)), None);
    new_drawing(&mut h);
    add_selected_rect(&mut h);
    h.step();
    let second = h.state().docs[1].title.clone();
    assert_eq!(session_ends(0), save(&format!("{first}, {second}")));
    // in the preview, which ends the frame early
    h.state_mut().docs[0].history.mark_saved();
    full_screen(&mut h);
    assert_eq!(session_ends(0), save(&second));
    h.state_mut().fullscreen_preview = false;
    // a picture is saved in another program while the window is minimized
    h.state_mut().active = Some(1);
    picture(&mut h, GRAY);
    let file = edit(&mut h);
    h.state_mut().docs[1].history.mark_saved();
    h.step();
    assert_eq!(session_ends(0), None, "all saved");
    paint(&file, RED);
    minimized(&mut h, Some(true), vec![]);
    assert_eq!(session_ends(0), save(&second));
    let _ = std::fs::remove_file(file);
    // Windows takes no more than 256 characters
    h.state_mut().docs[1].title = "x".repeat(300);
    h.step();
    assert_eq!(session_ends(0).unwrap().len(), 256);
}

// ---- files saved in other programs ----

#[test]
fn a_bitmap_saved_in_another_program_is_taken_while_the_window_is_minimized() {
    let mut h = doc_harness();
    let id = picture(&mut h, GRAY);
    let file = edit(&mut h);
    paint(&file, RED);
    just_looked(&mut h);
    minimized(&mut h, Some(true), vec![]);
    assert_eq!(shown(&h, 0, id), RED, "egui's clock stands still");
    let _ = std::fs::remove_file(file);
}

/// A picture of one color in the drawing in front, selected. It gets its numbers within the undo step, as with
/// Duplicate.
fn picture(h: &mut H, c: [u8; 4]) -> ObjId {
    let d = h.state_mut().doc_mut().unwrap();
    let (page, layer) = d.active_loc();
    d.modify("test", |doc, sel| {
        let image = doc.add_image(ImageData { width: 4, height: 4, rgba: Arc::new(c.repeat(16)), encoded: Arc::new(vec![]), format: "png".into(), name: "picture.png".into() });
        let id = doc.new_id();
        let io = ImageObj { image, w: 100.0, h: 100.0, crop: [0.0, 0.0, 1.0, 1.0], adjust: Default::default() };
        doc.pages[page].layers[layer].objects.push(Object::new(id, ObjKind::Image(io), Affine::translate((100.0, 100.0)), Style::default()));
        *sel = vec![id];
        id
    })
}

fn color_of(doc: &Document, id: ObjId) -> [u8; 4] {
    let ObjKind::Image(io) = &doc.find(id).unwrap().kind else { panic!("not a bitmap") };
    doc.images[&io.image].rgba[..4].try_into().unwrap()
}

/// The color of a picture in the window `i`.
fn shown(h: &H, i: usize, id: ObjId) -> [u8; 4] {
    color_of(&h.state().docs[i].doc, id)
}

fn new_drawing(h: &mut H) {
    h.state_mut().new_default_document();
    h.state_mut().dialogs.new_doc = None;
    h.step();
}

/// Bitmaps ▸ Edit Bitmap without its last step, which starts the image editor.
fn edit(h: &mut H) -> PathBuf {
    crate::dialogs::bitmaps::file_to_edit(h.state_mut()).expect("a file for the image editor")
}

/// Another program saves the file, some time after its last change.
pub(super) fn save_there(file: &Path, bytes: &[u8]) {
    let later = std::fs::metadata(file).unwrap().modified().unwrap() + Duration::from_secs(5);
    std::fs::write(file, bytes).unwrap();
    std::fs::File::options().write(true).open(file).unwrap().set_modified(later).unwrap();
}

fn paint(file: &Path, c: [u8; 4]) {
    save_there(file, &vector_io::image_io::encode_png(4, 4, &c.repeat(16)));
}

/// The files are looked at once a second; a step of the tests takes a quarter of one.
fn look(h: &mut H) {
    for _ in 0..6 {
        h.step();
    }
}

/// They have just been looked at: the next time is in four steps.
fn just_looked(h: &mut H) {
    let now = h.ctx.input(|i| i.time);
    h.state_mut().outside.checked = now;
}

#[test]
fn a_bitmap_saved_in_another_program_goes_into_its_own_drawing() {
    let mut h = doc_harness();
    let a = picture(&mut h, GRAY);
    let file_a = edit(&mut h);
    new_drawing(&mut h);
    let b = picture(&mut h, GRAY);
    let file_b = edit(&mut h);
    assert_eq!(a, b, "every drawing counts its objects from 1");
    assert_ne!(file_a, file_b);
    for d in h.state_mut().docs.iter_mut() {
        d.history.mark_saved();
    }
    // the second drawing is in front, and nothing else happens in the window
    paint(&file_a, RED);
    super::window_and_speed::live(&mut h, 3.0);
    assert_eq!((shown(&h, 0, a), shown(&h, 1, b)), (RED, GRAY));
    let docs = &h.state().docs;
    assert_eq!((docs[0].history.is_modified(), docs[1].history.is_modified()), (true, false));
    assert_eq!(docs[0].history.undo_labels()[0], "Edit Bitmap");
    // in the full-screen preview, and with the Welcome Screen in front
    full_screen(&mut h);
    paint(&file_a, BLUE);
    look(&mut h);
    assert!(h.state().fullscreen_preview);
    assert_eq!((shown(&h, 0, a), shown(&h, 1, b)), (BLUE, GRAY));
    h.state_mut().fullscreen_preview = false;
    h.state_mut().active = None;
    paint(&file_b, RED);
    look(&mut h);
    assert_eq!((shown(&h, 0, a), shown(&h, 1, b)), (BLUE, RED));
    // taken once: what is done afterwards stays
    h.state_mut().active = Some(0);
    undo(&mut h);
    look(&mut h);
    assert_eq!(shown(&h, 0, a), RED);
    for f in [file_a, file_b] {
        let _ = std::fs::remove_file(f);
    }
}

#[test]
fn a_bitmap_saved_in_another_program_shows_in_all_windows_of_its_drawing() {
    let mut h = doc_harness();
    let id = picture(&mut h, GRAY);
    run_cmd(&mut h, Cmd::NewWindow);
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    let file = edit(&mut h);
    new_drawing(&mut h);
    paint(&file, RED);
    look(&mut h);
    let both = |h: &H| (shown(h, 0, id), shown(h, 1, id));
    assert_eq!(both(&h), (RED, RED));
    // whichever window comes to the front later, the other one follows it
    for i in [0, 1] {
        h.state_mut().active = Some(i);
        look(&mut h);
        assert_eq!(both(&h), (RED, RED));
        assert_eq!(undo_steps(&h), 2);
    }
    // the same with one of them in front
    paint(&file, BLUE);
    look(&mut h);
    assert_eq!(both(&h), (BLUE, BLUE));
    // one of them changed at the moment the other drawing came to the front: the windows aren't the same yet
    let left = |h: &H, i: usize| h.state().docs[i].doc.find(id).unwrap().transform.translation().x;
    let start = left(&h, 0);
    for (newest, c) in [(0, RED), (1, BLUE)] {
        let to = Affine::translate((10.0, 0.0));
        h.state_mut().docs[newest].modify("Move", |doc, _| doc.find_mut(id).unwrap().apply_transform(to));
        h.state_mut().active = Some(2);
        paint(&file, c);
        look(&mut h);
        assert_eq!(both(&h), (c, c));
        let moved = start + 10.0 * (newest + 1) as f64;
        assert_eq!((left(&h, 0), left(&h, 1)), (moved, moved));
    }
    // the window it was opened from closes
    h.state_mut().request_close_doc(1);
    h.state_mut().active = Some(1);
    paint(&file, RED);
    look(&mut h);
    assert_eq!(shown(&h, 0, id), RED);
    // and the drawing: the file belongs to none, whatever ids the next one has
    h.state_mut().close_doc_now(0);
    look(&mut h);
    assert_eq!(picture(&mut h, GRAY), id);
    paint(&file, BLUE);
    look(&mut h);
    assert_eq!(shown(&h, 0, id), GRAY);
    let _ = std::fs::remove_file(file);
}

/// The drawing was closed while its picture was still open in the other program, and is opened again.
#[test]
fn a_bitmap_saved_in_another_program_finds_its_drawing_opened_again() {
    use super::window_and_speed::live;
    let mut h = doc_harness();
    let path = temp_file("opened_again", "a.cdr");
    let save = |h: &mut H, i: usize| {
        h.state_mut().docs[i].path = Some(path.clone());
        assert!(h.state_mut().save_doc(i, false));
        h.state_mut().dialogs.cdr_note = None;
    };
    let close_all = |h: &mut H| {
        while !h.state().docs.is_empty() {
            h.state_mut().close_doc_now(0);
        }
        look(h);
    };
    let open = |h: &mut H| assert!(h.state_mut().open_path(&path));
    let id = picture(&mut h, GRAY);
    let file = edit(&mut h);
    save(&mut h, 0);
    close_all(&mut h);
    // nothing to look for meanwhile: the window rests
    h.state_mut().message = None;
    live(&mut h, 3.0);
    assert_eq!(live(&mut h, 5.0), 0);
    paint(&file, RED);
    // a new drawing that has it as its template isn't the same one
    h.state_mut().settings.file_locations = vec![("Templates".into(), path.parent().unwrap().display().to_string())];
    run_cmd(&mut h, Cmd::NewFromTemplate);
    settle(&mut h);
    let st = h.state_mut().dialogs.new_doc.as_mut().unwrap();
    st.template_sel = st.templates.as_ref().unwrap().iter().position(|t| t.path == path);
    settle(&mut h);
    click_label(&mut h, "OK");
    look(&mut h);
    assert_eq!((h.state().docs.len(), shown(&h, 0, id)), (1, GRAY));
    open(&mut h);
    look(&mut h);
    assert_eq!((shown(&h, 0, id), shown(&h, 1, id)), (GRAY, RED));
    // another picture is never saved with the drawing: no other one gets its number, or its file
    save(&mut h, 1);
    let dropped = picture(&mut h, GRAY);
    let file_dropped = edit(&mut h);
    close_all(&mut h);
    open(&mut h);
    let new = picture(&mut h, GRAY);
    let file_new = edit(&mut h);
    assert!(new != dropped && file_new != file_dropped);
    paint(&file_dropped, BLUE);
    look(&mut h);
    assert_eq!((shown(&h, 0, id), shown(&h, 0, new)), (RED, GRAY));
    // opened there again: the same file
    h.state_mut().docs[0].selection = vec![id];
    assert_eq!(edit(&mut h), file);
    // read again while it is open, as New from Template can do: windows with one number would show one drawing
    let read = vector_io::open_with_notes(&path);
    assert!(h.state_mut().finish_open(&path, read));
    assert_ne!(h.state().docs[0].group, h.state().docs[1].group);
    // another drawing is saved over it, while it is still open
    new_drawing(&mut h);
    assert_eq!(picture(&mut h, GRAY), id);
    add_selected_rect(&mut h);
    save(&mut h, 2);
    close_all(&mut h);
    paint(&file, BLUE);
    open(&mut h);
    look(&mut h);
    assert_eq!(shown(&h, 0, id), GRAY);
    for f in [file, file_dropped, file_new] {
        let _ = std::fs::remove_file(f);
    }
}

/// An inserted PDF, say, with CMYK pictures.
#[test]
fn a_file_saved_in_another_program_is_read_with_the_color_profiles_of_its_drawing() {
    let mut h = doc_harness();
    let id = picture(&mut h, GRAY);
    let japan = "Japan Color 2001 Coated";
    h.state_mut().docs[0].doc.settings.color.cmyk_profile = japan.into();
    let file = temp_file("outside_profiles", "page.pdf");
    std::fs::write(&file, "1").unwrap();
    let doc = h.state().docs[0].group;
    crate::outside::watch(h.state_mut(), doc, id, &file, |d, id, _, _| {
        d.doc.find_mut(id).unwrap().name = vector_core::cms::current().settings.cmyk_profile.clone();
        true
    });
    new_drawing(&mut h);
    h.state_mut().docs[1].doc.settings.color = Default::default();
    save_there(&file, b"2");
    look(&mut h);
    assert_eq!(h.state().docs[0].doc.find(id).unwrap().name, japan);
}

/// A save that can't go into the drawing at once isn't forgotten.
#[test]
fn a_bitmap_saved_in_another_program_waits_for_its_object() {
    let mut h = doc_harness();
    let id = picture(&mut h, GRAY);
    let file = edit(&mut h);
    // deleted meanwhile, and brought back
    let twice = |h: &mut H, cmd: Cmd| {
        run_cmd(h, cmd.clone());
        run_cmd(h, cmd);
    };
    run_cmd(&mut h, Cmd::Delete);
    add_selected_rect(&mut h);
    paint(&file, RED);
    look(&mut h);
    let objects = |h: &H| h.state().doc().unwrap().page_ref().all_objects().map(|o| o.id).collect::<Vec<_>>();
    let without = objects(&h);
    assert!(without.len() == 1 && without[0] != id);
    twice(&mut h, Cmd::Undo);
    look(&mut h);
    assert_eq!(shown(&h, 0, id), RED);
    // what was done after it was deleted can still be done again
    twice(&mut h, Cmd::Redo);
    assert_eq!(objects(&h), without);
    twice(&mut h, Cmd::Undo);
    look(&mut h);
    assert_eq!(shown(&h, 0, id), RED);
    // a file that is only half there
    let png = vector_io::image_io::encode_png(4, 4, &BLUE.repeat(16));
    save_there(&file, &png[..png.len() / 2]);
    look(&mut h);
    assert_eq!(shown(&h, 0, id), RED);
    // (the rest came within the same step of the disk's clock)
    let time = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::fs::write(&file, &png).unwrap();
    std::fs::File::options().write(true).open(&file).unwrap().set_modified(time).unwrap();
    look(&mut h);
    assert_eq!(shown(&h, 0, id), BLUE);
    // the other program keeps the file to itself for a moment
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        paint(&file, GRAY);
        let held = std::fs::File::options().read(true).share_mode(0).open(&file).unwrap();
        look(&mut h);
        assert_eq!(shown(&h, 0, id), BLUE);
        drop(held);
        look(&mut h);
        assert_eq!(shown(&h, 0, id), GRAY);
    }
    let _ = std::fs::remove_file(file);
}

/// Undo and Revert take back the object, but no other one gets its number.
#[test]
fn a_bitmap_saved_in_another_program_never_goes_into_another_object() {
    let mut h = doc_harness();
    let path = temp_file("another_object", "drawing.cdr");
    let d = h.state_mut().doc_mut().unwrap();
    vector_io::cdr::save(&d.doc, &path, &Default::default()).unwrap();
    d.path = Some(path);
    for back in [Cmd::Revert, Cmd::Undo] {
        let gone = picture(&mut h, GRAY);
        let file = edit(&mut h);
        run_cmd(&mut h, back);
        assert!(h.state().doc().unwrap().doc.find(gone).is_none());
        let other = picture(&mut h, GRAY);
        paint(&file, RED);
        look(&mut h);
        assert_eq!(shown(&h, 0, other), GRAY);
        let _ = std::fs::remove_file(file);
    }
}

/// Saved in the other program and closed here at once: the drawing has changed.
#[test]
fn a_bitmap_saved_in_another_program_a_moment_before_closing_is_asked_about() {
    let mut h = doc_harness();
    let id = picture(&mut h, GRAY);
    let file = edit(&mut h);
    let saved = |h: &mut H, c: [u8; 4]| {
        h.state_mut().docs[0].history.mark_saved();
        paint(&file, c);
        just_looked(h);
    };
    saved(&mut h, RED);
    assert!(close_window(&mut h) && h.state().dialogs.confirm_quit);
    assert_eq!(shown(&h, 0, id), RED);
    h.state_mut().dialogs.confirm_quit = false;
    for (cmd, c) in [(Cmd::Close, BLUE), (Cmd::CloseAll, RED)] {
        saved(&mut h, c);
        run_cmd(&mut h, cmd);
        assert_eq!(h.state().dialogs.confirm_close, Some(0));
        assert_eq!(shown(&h, 0, id), c);
        h.state_mut().dialogs.confirm_close = None;
    }
    // the other program is still writing: the file is whole when the question is answered
    let path = temp_file("still_writing", "a.cdr");
    h.state_mut().docs[0].path = Some(path.clone());
    h.state_mut().docs[0].history.mark_saved();
    let png = vector_io::image_io::encode_png(4, 4, &GRAY.repeat(16));
    save_there(&file, &png[..png.len() / 2]);
    just_looked(&mut h);
    run_cmd(&mut h, Cmd::Close);
    assert_eq!(h.state().dialogs.confirm_close, Some(0));
    settle(&mut h);
    save_there(&file, &png);
    just_looked(&mut h);
    click_label(&mut h, "Yes");
    assert_eq!(color_of(&vector_io::open(&path).unwrap(), id), GRAY);
    // it keeps the file to itself: this is asked about once
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        h.state_mut().dialogs.cdr_note = None;
        assert!(h.state_mut().open_path(&path));
        paint(&file, RED);
        just_looked(&mut h);
        let _held = std::fs::File::options().read(true).share_mode(0).open(&file).unwrap();
        assert!(close_window(&mut h));
        settle(&mut h);
        click_label(&mut h, "Yes");
        h.state_mut().dialogs.cdr_note = None;
        settle(&mut h);
        assert!(!h.state().dialogs.confirm_quit && h.state().allow_close);
    }
    let _ = std::fs::remove_file(file);
}

/// Saved there while the Save dialog is open, with the drawing in two windows: what was typed in the dialog stays.
#[test]
fn a_bitmap_saved_in_another_program_during_the_save_dialog_leaves_its_title() {
    let mut h = doc_harness();
    let id = picture(&mut h, GRAY);
    let file = edit(&mut h);
    run_cmd(&mut h, Cmd::NewWindow);
    // the window behind is the one being saved
    h.state_mut().active = Some(0);
    let path = temp_file("save_dialog_title", "a.cdr");
    crate::dialogs::save_options::give_picked_paths(vec![Some(path.clone())]);
    run_cmd(&mut h, Cmd::SaveAs);
    h.state_mut().dialogs.save_options.as_mut().unwrap().req.title = "Poster".into();
    h.state_mut().active = Some(1);
    paint(&file, RED);
    crate::dialogs::save_options::confirm(h.state_mut());
    let doc = vector_io::open(&path).unwrap();
    assert_eq!((doc.info.title.as_str(), color_of(&doc, id)), ("Poster", RED));
    let _ = std::fs::remove_file(file);
}

/// Saved in the other program while AnyVector asks: the answer is for this change too.
#[test]
fn a_bitmap_saved_in_another_program_while_closing_asks_is_not_lost() {
    let mut h = doc_harness();
    set_cdr_notice(&mut h, true);
    let dir = temp_file("while_closing_asks", "x").parent().unwrap().to_path_buf();
    // Close, Yes: it is in the file
    let id = picture(&mut h, GRAY);
    let first = edit(&mut h);
    let path = dir.join("a.cdr");
    h.state_mut().docs[0].path = Some(path.clone());
    run_cmd(&mut h, Cmd::Close);
    settle(&mut h);
    paint(&first, RED);
    just_looked(&mut h);
    click_label(&mut h, "Yes");
    assert!(h.state().docs.is_empty());
    assert_eq!(color_of(&vector_io::open(&path).unwrap(), id), RED);
    h.state_mut().dialogs.cdr_note = None;

    // Close All: a drawing without changes waits for its turn while another one is asked about
    new_drawing(&mut h);
    let id = picture(&mut h, GRAY);
    let file = edit(&mut h);
    h.state_mut().docs[0].history.mark_saved();
    new_drawing(&mut h);
    picture(&mut h, GRAY);
    run_cmd(&mut h, Cmd::CloseAll);
    settle(&mut h);
    assert_eq!(h.state().dialogs.confirm_close, Some(1));
    paint(&file, RED);
    just_looked(&mut h);
    click_label(&mut h, "No");
    assert_eq!((h.state().docs.len(), h.state().dialogs.confirm_close), (1, Some(0)));
    assert_eq!(shown(&h, 0, id), RED);
    h.state_mut().dialogs.confirm_close = None;

    // Exit, Yes: AnyVector stays for the note about the file it has saved
    h.state_mut().docs[0].path = Some(dir.join("b.cdr"));
    let exit_yes = |h: &mut H, c: [u8; 4]| {
        h.state_mut().dialogs.confirm_quit = true;
        settle(h);
        click_label(h, "Yes");
        assert!(h.state().quit_requested && h.state().dialogs.cdr_note.is_some());
        paint(&file, c);
        just_looked(h);
    };
    exit_yes(&mut h, BLUE);
    h.state_mut().dialogs.cdr_note = None;
    settle(&mut h);
    assert!(has_label(&h, QUESTION) && !h.state().allow_close);
    assert_eq!(shown(&h, 0, id), BLUE);
    click_label(&mut h, "Cancel");
    // a click on X while the note shows, and Cancel: it stays open, also after the note
    exit_yes(&mut h, RED);
    assert!(close_window(&mut h));
    settle(&mut h);
    assert!(has_label(&h, QUESTION));
    assert_eq!(shown(&h, 0, id), RED);
    click_label(&mut h, "Cancel");
    h.state_mut().dialogs.cdr_note = None;
    settle(&mut h);
    assert!(!h.state().dialogs.confirm_quit && !h.state().allow_close);
    // No
    exit_yes(&mut h, BLUE);
    h.state_mut().dialogs.cdr_note = None;
    settle(&mut h);
    {
        use egui_kittest::kittest::Queryable;
        h.get_by_label("No").click_accesskit();
    }
    h.step();
    assert!(!stays(&h) && !h.state().dialogs.confirm_quit);
    for f in [first, file] {
        let _ = std::fs::remove_file(f);
    }
}

/// Opened again right after it was saved in the other program: the old picture doesn't go over the new one.
#[test]
fn a_bitmap_opened_again_at_once_keeps_what_was_saved() {
    let mut h = doc_harness();
    let id = picture(&mut h, GRAY);
    let file = edit(&mut h);
    paint(&file, RED);
    assert_eq!(edit(&mut h), file);
    assert_eq!(shown(&h, 0, id), RED);
    let img = vector_io::image_io::decode(&std::fs::read(&file).unwrap(), "bitmap.png").unwrap();
    assert_eq!(img.rgba[..4], RED);
    let _ = std::fs::remove_file(file);
}

#[test]
fn a_bitmap_saved_in_another_program_while_it_is_dragged_is_moved_and_changed() {
    let mut h = doc_harness();
    let id = picture(&mut h, GRAY);
    let file = edit(&mut h);
    h.step();
    let (p, q) = (scr(&h, (150.0, 150.0)), scr(&h, (260.0, 210.0)));
    let mut k = 0;
    drag_watching(&mut h, p, q, |_| {
        k += 1;
        if k == 1 {
            paint(&file, RED);
        }
    });
    look(&mut h);
    let at = h.state().doc().unwrap().doc.find(id).unwrap().bounds().origin();
    assert_eq!(shown(&h, 0, id), RED);
    assert!((at.x - 210.0).abs() < 3.0 && (at.y - 160.0).abs() < 3.0, "{at:?}");
    let _ = std::fs::remove_file(file);
}

#[test]
fn an_inserted_object_saved_in_its_program_goes_into_its_own_drawing() {
    let mut h = dialog_harness();
    let svg = |c: &str| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\"><rect width=\"40\" height=\"20\" fill=\"{c}\"/></svg>");
    let source = temp_file("inserted_object", "box.svg");
    std::fs::write(&source, svg("#ff0000")).unwrap();
    let insert = |h: &mut H, link: bool| {
        run_cmd(h, Cmd::InsertObject);
        let st = h.state_mut().dialogs.insert_object.as_mut().unwrap();
        (st.from_file, st.link, st.path) = (true, link, source.display().to_string());
        h.step();
        click_label(h, "OK");
        let d = h.state().doc().unwrap();
        d.page_ref().all_objects().find(|o| matches!(o.special, Some(Special::Ole { .. }))).unwrap().id
    };
    fn color(o: &Object) -> Option<Color> {
        match (&o.kind, &o.style.fill) {
            (ObjKind::Group(c), _) => c.iter().find_map(color),
            (_, Fill::Solid(c)) => Some(c.clone()),
            _ => None,
        }
    }
    let shown = |h: &H, i: usize, id: ObjId| color(h.state().docs[i].doc.find(id).unwrap());
    // a double click, and the file that is opened (the first time after a question)
    let open = |h: &mut H, id: ObjId| {
        crate::dialogs::symmetry::open_ole(h.state_mut(), id);
        if h.state().dialogs.open_file.is_some() {
            settle(h);
            click_label(h, "Yes");
        }
        crate::platform::OPENED.take().pop().unwrap()
    };
    let (red, green, blue) = (Some(Color::rgb(255, 0, 0)), Some(Color::rgb(0, 255, 0)), Some(Color::rgb(0, 0, 255)));
    let a = insert(&mut h, false);
    let file_a = open(&mut h, a);
    new_drawing(&mut h);
    let b = insert(&mut h, false);
    let file_b = open(&mut h, b);
    assert_eq!(a, b);
    assert_ne!(file_a, file_b);
    assert_eq!((shown(&h, 0, a), shown(&h, 1, b)), (red.clone(), red.clone()));
    // the second drawing is in front
    save_there(&file_a, svg("#0000ff").as_bytes());
    look(&mut h);
    assert_eq!((shown(&h, 0, a), shown(&h, 1, b)), (blue.clone(), red.clone()));
    assert_eq!(h.state().docs[0].history.undo_labels()[0], "Update Object");
    // opened again right after it was saved there: the old contents don't go over the new ones
    h.state_mut().active = Some(0);
    h.step();
    save_there(&file_a, svg("#00ff00").as_bytes());
    assert_eq!(open(&mut h, a), file_a);
    assert_eq!((std::fs::read_to_string(&file_a).unwrap(), shown(&h, 0, a)), (svg("#00ff00"), green.clone()));
    // a linked file shows in every drawing it was opened from
    let mut linked = vec![];
    for _ in 0..2 {
        new_drawing(&mut h);
        let id = insert(&mut h, true);
        assert_eq!(open(&mut h, id), source);
        linked.push(id);
    }
    save_there(&source, svg("#0000ff").as_bytes());
    look(&mut h);
    assert_eq!((shown(&h, 2, linked[0]), shown(&h, 3, linked[1])), (blue.clone(), blue));
    assert_eq!((shown(&h, 0, a), shown(&h, 1, b)), (green, red));
    for f in [file_a, file_b] {
        let _ = std::fs::remove_dir_all(f.parent().unwrap());
    }
}

/// The files made for other programs go after a month without a save.
#[test]
fn old_files_made_for_other_programs_are_removed() {
    let dir = temp_file("tidy", "x").parent().unwrap().to_path_buf();
    let age = |p: &Path, days: u64| {
        let mut o = std::fs::File::options();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_WRITE_ATTRIBUTES, and FILE_FLAG_BACKUP_SEMANTICS for the folders
            o.access_mode(0x100).custom_flags(0x0200_0000);
        }
        #[cfg(not(windows))]
        o.read(true);
        o.open(p).unwrap().set_modified(SystemTime::now() - Duration::from_secs(days * 24 * 3600)).unwrap();
    };
    for (name, days) in [("old.png", 31), ("new.png", 29), ("old/old.docx", 31), ("mixed/old.docx", 31), ("mixed/new.docx", 1)] {
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, name).unwrap();
        age(&p, days);
    }
    for folder in ["old", "mixed"] {
        age(&dir.join(folder), 31);
    }
    crate::outside::tidy(&dir);
    let left = |p: &Path| {
        let mut v: Vec<_> = std::fs::read_dir(p).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    };
    assert_eq!(left(&dir), ["mixed", "new.png"]);
    assert_eq!(left(&dir.join("mixed")), ["new.docx"]);
}

// ---- saving while a symbol, a rollover, a symmetry or a perspective group is open ----

const EDITS: [&str; 6] = ["Edit Symbol", "Edit Rollover", "Create New Symmetry", "Edit Symmetry", "Draw in Perspective", "Edit Perspective Group"];

/// A drawing with a rectangle in its file, and with changes in the middle of `edit`.
fn in_the_middle_of(h: &mut H, edit: &str, file: &Path) {
    while !h.state().docs.is_empty() {
        h.state_mut().close_doc_now(0);
    }
    new_drawing(h);
    add_selected_rect(h);
    h.state_mut().docs[0].path = Some(file.to_path_buf());
    assert!(h.state_mut().save_doc(0, false));
    match edit {
        "Edit Symbol" => {
            crate::exec::new_symbol(h.state_mut(), "Symbol");
            run_cmd(h, Cmd::SymbolEditMaster);
            let id = h.state().docs[0].symbol_edit.as_ref().unwrap().ids[0];
            move_object(h, id);
        }
        "Edit Rollover" => {
            run_cmd(h, Cmd::RolloverCreate);
            run_cmd(h, Cmd::RolloverEdit);
            crate::dialogs::object::show_state(h.state_mut(), 1);
        }
        "Create New Symmetry" => run_cmd(h, Cmd::SymmetryCreate),
        "Edit Symmetry" => {
            run_cmd(h, Cmd::SymmetryCreate);
            run_cmd(h, Cmd::SymmetryFinish);
            run_cmd(h, Cmd::SymmetryEdit);
        }
        "Draw in Perspective" => run_cmd(h, Cmd::PerspectiveDraw),
        _ => {
            run_cmd(h, Cmd::PerspectiveDraw);
            add_selected_rect(h);
            h.step();
            run_cmd(h, Cmd::PerspectiveFinish);
            run_cmd(h, Cmd::PerspectiveEdit);
        }
    }
    if !edit.contains("Rollover") {
        add_selected_rect(h);
        let id = h.state().docs[0].selection[0];
        move_object(h, id);
    }
    h.step();
    let d = &h.state().docs[0];
    assert!(d.symbol_edit.is_some() || d.rollover_edit.is_some() || d.symmetry_edit.is_some() || d.persp_edit.is_some(), "{edit}");
}

fn move_object(h: &mut H, id: ObjId) {
    h.state_mut().docs[0].modify("Move", |doc, _| doc.find_mut(id).unwrap().apply_transform(Affine::translate((40.0, 30.0))));
}

/// What is in a drawing, to compare two of them: the objects of its symbols and pages with their places.
fn contents(doc: &Document) -> Vec<String> {
    fn tell(doc: &Document, depth: usize, o: &Object, out: &mut Vec<String>) {
        let b = doc.bounds_of(o);
        let special = o.special.as_ref().map(std::mem::discriminant);
        out.push(format!("{depth} {} {} {special:?} {:.1} {:.1} {:.1} {:.1}", o.kind.type_name(), o.visible, b.x0, b.y0, b.x1, b.y1));
        if let ObjKind::Group(objects) = &o.kind {
            objects.iter().for_each(|o| tell(doc, depth + 1, o, out));
        }
    }
    let mut out = vec![];
    for objects in doc.symbols.iter().map(|s| &s.objects).chain(doc.pages.iter().flat_map(|p| p.layers.iter().map(|l| &l.objects))) {
        out.push("--".into());
        objects.iter().for_each(|o| tell(doc, 0, o, &mut out));
    }
    out
}

fn contents_of(file: &Path) -> Vec<String> {
    contents(&vector_io::open(file).unwrap_or_else(|e| panic!("{}: {e}", file.display())))
}

#[test]
fn a_drawing_saved_in_the_middle_of_an_edit_is_finished_in_its_file() {
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    let file = temp_file("open_edits", "a.cdr");
    let dir = file.with_file_name("copies");
    for edit in EDITS {
        in_the_middle_of(&mut h, edit, &file);
        let open = contents(&h.state().docs[0].doc);
        let a = h.state_mut();
        (a.settings.auto_backup, a.settings.auto_backup_minutes, a.settings.auto_backup_dir) = (true, 1, Some(dir.clone()));
        a.docs[0].last_saved_backup = -100.0;
        h.step();
        let a = h.state_mut();
        a.settings.auto_backup = false;
        a.save_copy_to(dir.clone(), "a folder");
        a.write_template(&dir.join("a.cdrt"));
        a.save_copy(0, &dir.join("a.svg"));
        assert!(a.save_doc(0, false));
        // the editing goes on
        let d = &h.state().docs[0];
        assert_eq!((contents(&d.doc), d.history.is_modified()), (open.clone(), false), "{edit}");
        run_cmd(&mut h, Cmd::ExitFocusMode);
        let finished = contents(&h.state().docs[0].doc);
        assert_ne!(finished, open, "{edit}");
        for made in [file.clone(), dir.join("AutoBackup_of_a.cdr"), dir.join("a.cdr"), dir.join("a.cdrt")] {
            assert_eq!(contents_of(&made), finished, "{edit}: {}", made.display());
        }
        let svg = std::fs::read(dir.join("a.svg")).unwrap();
        h.state_mut().save_copy(0, &dir.join("a.svg"));
        assert!(svg == std::fs::read(dir.join("a.svg")).unwrap(), "{edit}: the SVG");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn undo_after_finish_opens_the_edit_again() {
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    let file = temp_file("open_edits_undone", "a.cdr");
    let open = |h: &H, i: usize| {
        let d = &h.state().docs[i];
        [d.symbol_edit.is_some(), d.rollover_edit.is_some(), d.symmetry_edit.is_some(), d.persp_edit.is_some()]
    };
    for edit in EDITS {
        in_the_middle_of(&mut h, edit, &file);
        let (apart, focus, was) = (contents(&h.state().docs[0].doc), h.state().docs[0].focus.clone(), open(&h, 0));
        run_cmd(&mut h, Cmd::ExitFocusMode);
        let finished = contents(&h.state().docs[0].doc);
        assert_eq!(open(&h, 0), [false; 4], "{edit}");
        for _ in 0..2 {
            run_cmd(&mut h, Cmd::Undo);
            let d = &h.state().docs[0];
            assert_eq!((contents(&d.doc), &d.focus, open(&h, 0)), (apart.clone(), &focus, was), "{edit}: undone");
            assert_eq!(contents(&h.state().doc_to_save(0)), finished, "{edit}: saved after Undo");
            run_cmd(&mut h, Cmd::Redo);
            let d = &h.state().docs[0];
            assert_eq!((contents(&d.doc), d.focus.len(), open(&h, 0)), (finished.clone(), 0, [false; 4]), "{edit}: done again");
        }
        // back to before the editing, and all the way forward
        let steps = h.state().docs[0].history.undo.len();
        run_cmd(&mut h, Cmd::UndoTo(steps));
        assert_eq!(open(&h, 0), [false; 4], "{edit}: before it");
        run_cmd(&mut h, Cmd::RedoTo(steps - 1));
        assert_eq!((contents(&h.state().docs[0].doc), open(&h, 0)), (apart, was), "{edit}: forward again");
    }
}

/// The mirror lines are no undo step: Undo during the editing leaves them as they are.
#[test]
fn undo_during_an_edit_keeps_its_settings() {
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    in_the_middle_of(&mut h, "Edit Symmetry", &temp_file("open_edits_kept", "a.cdr"));
    h.state_mut().docs[0].symmetry_edit.as_mut().unwrap().angle = 30.0;
    run_cmd(&mut h, Cmd::Undo);
    assert_eq!(h.state().docs[0].symmetry_edit.as_ref().map(|se| se.angle), Some(30.0));
}

#[test]
fn undo_in_another_window_does_not_open_an_edit_twice() {
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    in_the_middle_of(&mut h, "Edit Symbol", &temp_file("open_edits_twice", "a.cdr"));
    run_cmd(&mut h, Cmd::NewWindow);
    run_cmd(&mut h, Cmd::Undo);
    h.step();
    let d = &h.state().docs;
    assert_eq!((d[0].symbol_edit.is_some(), d[1].symbol_edit.is_some()), (true, false));
}

/// What an export of the page or of the selection and a print take in the middle of an edit is what they take after it.
#[test]
fn exports_and_prints_in_the_middle_of_an_edit_are_finished() {
    use crate::dialogs::{cutter::Target, export::PdfState, print::{job, PrintState}};
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    let file = temp_file("open_edits_exported", "a.cdr");
    for edit in EDITS {
        in_the_middle_of(&mut h, edit, &file);
        // (what was drawn during Edit Symbol is no piece of the symbol)
        let d = &mut h.state_mut().docs[0];
        if let Some(se) = &d.symbol_edit {
            d.selection = se.ids.clone();
        }
        let open = contents(&d.doc);
        let out = |h: &H, selection: bool| {
            let app = h.state();
            let (doc, ids) = app.finished_doc().unwrap();
            let mut pdf = PdfState::new(app, false);
            let mut print = PrintState::new(app, false);
            pdf.range = if selection { 2 } else { 0 };
            print.settings.range = if selection { crate::printing::Range::Selection } else { crate::printing::Range::CurrentDocument };
            let printed = job(app, &mut print).unwrap().docs.remove(0);
            assert_eq!(contents(&printed.doc), contents(&doc), "{edit}: the print");
            if selection {
                assert_eq!(printed.only.as_ref(), Some(&ids), "{edit}");
                assert_eq!(Target::new(app, file.clone(), vec![0], true).only, Some(ids), "{edit}");
            }
            contents(&pdf.source(app).unwrap().0)
        };
        let page = out(&h, false);
        let selected = (!edit.contains("Rollover")).then(|| out(&h, true));
        assert_eq!(contents(&h.state().docs[0].doc), open, "{edit}: the editing goes on");
        run_cmd(&mut h, Cmd::ExitFocusMode);
        assert_eq!(page, contents(&h.state().docs[0].doc), "{edit}: the page");
        // finishing selects the finished object
        if let Some(selected) = selected {
            assert_eq!(selected, out(&h, true), "{edit}: the selection");
        }
    }
}

#[test]
fn closing_in_the_middle_of_an_edit_saves_it_finished() {
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    let file = temp_file("open_edits_closed", "a.cdr");
    for edit in EDITS {
        for exit in [true, false] {
            in_the_middle_of(&mut h, edit, &file);
            let finished = contents(&h.state().doc_to_save(0));
            if exit {
                assert!(close_window(&mut h));
            } else {
                run_cmd(&mut h, Cmd::CloseAll);
            }
            settle(&mut h);
            click_label(&mut h, "Yes");
            assert_eq!((h.state().allow_close, h.state().docs.is_empty()), (exit, !exit), "{edit}");
            h.state_mut().allow_close = false;
            assert_eq!(contents_of(&file), finished, "{edit}, exit: {exit}");
        }
    }
}

#[test]
fn an_edit_open_in_one_window_is_finished_for_the_other() {
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    let file = temp_file("open_edits_windows", "a.cdr");
    for edit in EDITS {
        in_the_middle_of(&mut h, edit, &file);
        let (open, finished) = (contents(&h.state().docs[0].doc), contents(&h.state().doc_to_save(0)));
        run_cmd(&mut h, Cmd::NewWindow);
        assert_eq!(h.state().active, Some(1));
        assert!(h.state_mut().save_doc(1, false));
        assert_eq!(contents_of(&file), finished, "{edit}: saved from the other window");
        assert_eq!(contents(&h.state().docs[0].doc), open, "{edit}");
        // the window with the edit closes
        h.state_mut().request_close_doc(0);
        h.step();
        assert_eq!(h.state().docs.len(), 1);
        assert_eq!(contents(&h.state().docs[0].doc), finished, "{edit}: in the window that is left");
        assert!(h.state_mut().save_doc(0, false));
        assert_eq!(contents_of(&file), finished, "{edit}");
    }
}

/// The mirror lines and the horizon are no objects, but the mirror copies and the perspective come from them.
#[test]
fn what_is_set_for_a_symmetry_or_a_perspective_is_to_be_saved() {
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    let file = temp_file("open_edits_settings", "a.cdr");
    for (edit, field, typed) in [("Edit Symmetry", "Mirror lines:", "3"), ("Edit Symmetry", "X:", "2"), ("Edit Perspective Group", "Horizon:", "2")] {
        in_the_middle_of(&mut h, edit, &file);
        assert!(h.state_mut().save_doc(0, false));
        for _ in 0..5 {
            h.step();
        }
        assert!(!h.state().docs[0].history.is_modified(), "{edit}: nothing was set");
        let before = contents_of(&file);
        // (the property bar has an X and a Y too)
        let bar = h.query_all_by_label(field).map(|n| n.rect()).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        click(&mut h, bar.right_center() + egui::vec2(20.0, 0.0));
        type_letters(&mut h, typed);
        key_tap(&mut h, Key::Enter, Some(Key::Enter), Modifiers::NONE);
        settle(&mut h);
        assert!(h.state().docs[0].history.is_modified(), "{edit}: {field}");
        assert!(h.state_mut().save_doc(0, false));
        assert_ne!(contents_of(&file), before, "{edit}: {field}");
    }
    // a symmetry of the selected object, or one that has no object yet
    for selected in [true, false] {
        while !h.state().docs.is_empty() {
            h.state_mut().close_doc_now(0);
        }
        new_drawing(&mut h);
        add_selected_rect(&mut h);
        h.state_mut().docs[0].path = Some(file.clone());
        assert!(h.state_mut().save_doc(0, false));
        if !selected {
            run_cmd(&mut h, Cmd::Deselect);
        }
        run_cmd(&mut h, Cmd::SymmetryCreate);
        assert_eq!(h.state().docs[0].history.is_modified(), selected);
    }
}

#[test]
fn an_edit_ends_when_its_drawing_is_reverted_and_outlives_its_page() {
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    let file = temp_file("open_edits_reverted", "a.cdr");
    for edit in EDITS {
        in_the_middle_of(&mut h, edit, &file);
        assert!(h.state_mut().save_doc(0, false));
        run_cmd(&mut h, Cmd::Revert);
        run_cmd(&mut h, Cmd::ExitFocusMode);
        assert_eq!(contents(&h.state().docs[0].doc), contents_of(&file), "{edit}");
    }
    for draw in [Cmd::SymmetryCreate, Cmd::PerspectiveDraw] {
        in_the_middle_of(&mut h, "Edit Rollover", &file);
        run_cmd(&mut h, Cmd::RolloverFinish);
        let d = &mut h.state_mut().docs[0];
        d.doc.add_page(1, 300.0, 300.0);
        d.page = 1;
        run_cmd(&mut h, Cmd::Deselect);
        run_cmd(&mut h, draw);
        add_selected_rect(&mut h);
        h.step();
        let d = &mut h.state_mut().docs[0];
        d.modify("Delete Page", |doc, _| doc.pages.remove(1));
        d.page = 0;
        assert!(h.state_mut().save_doc(0, false));
        run_cmd(&mut h, Cmd::ExitFocusMode);
        assert_eq!(contents(&h.state().docs[0].doc), contents_of(&file));
    }
}

/// Remove, undo, a page before the one of the edit: the file has what the window shows.
#[test]
fn an_edit_that_was_removed_undone_or_moved_is_saved_as_it_shows() {
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    let file = temp_file("open_edits_as_shown", "a.cdr");
    // the file has the symmetry until it is removed
    in_the_middle_of(&mut h, "Edit Symmetry", &file);
    assert!(h.state_mut().save_doc(0, false));
    run_cmd(&mut h, Cmd::SymmetryRemove);
    assert!(h.state().docs[0].history.is_modified());
    assert_ne!(contents(&h.state().docs[0].doc), contents_of(&file));
    assert!(h.state_mut().save_doc(0, false));
    assert_eq!(contents(&h.state().docs[0].doc), contents_of(&file));
    // undone: what was edited is back, and an object drawn or edited alone after that doesn't get into it
    for edit in ["Edit Symbol", "Edit Symmetry", "Edit Perspective Group"] {
        in_the_middle_of(&mut h, edit, &file);
        while h.state().docs[0].history.undo.iter().any(|s| s.label == edit) {
            run_cmd(&mut h, Cmd::Undo);
        }
        assert_eq!(h.state().docs[0].history.redo.last().map(|s| s.label.as_str()), Some(edit));
        let whole = contents(&h.state().docs[0].doc);
        add_selected_rect(&mut h);
        h.step();
        let d = &mut h.state_mut().docs[0];
        d.focus = d.selection.clone();
        assert!(h.state_mut().save_doc(0, false));
        let saved = vector_io::open(&file).unwrap();
        let now = contents(&saved);
        assert!(whole.iter().all(|o| now.contains(o)), "{edit}: {whole:?} {now:?}");
        assert_eq!(saved.symbols.iter().map(|s| s.objects.len()).sum::<usize>(), usize::from(edit == "Edit Symbol"));
        let mut ids: Vec<ObjId> = saved.pages[0].all_objects().map(|o| o.id).collect();
        ids.sort_unstable();
        assert!(ids.windows(2).all(|two| two[0] != two[1]), "{edit}: {ids:?}");
    }
    for edit in EDITS {
        in_the_middle_of(&mut h, edit, &file);
        run_cmd(&mut h, Cmd::InsertPageBefore);
        let open = contents(&h.state().docs[0].doc);
        assert!(h.state_mut().save_doc(0, false));
        run_cmd(&mut h, Cmd::ExitFocusMode);
        let finished = contents(&h.state().docs[0].doc);
        assert_ne!(open, finished, "{edit}");
        assert_eq!(contents_of(&file), finished, "{edit}");
    }
}
