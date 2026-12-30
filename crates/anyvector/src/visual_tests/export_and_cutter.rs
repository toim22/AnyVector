//! The export windows and the frame every dialog has (#192, #196), and what is said about `.cdr` files and
//! CorelDRAW (#197).

use super::*;
use crate::dialogs::cdr_note::{OWN_FORMAT, SEND_CMX};
use crate::dialogs::save_options::give_picked_paths;
use crate::dialogs::{clipboard, cutter, export};
use crate::exec::{AfterSave, SaveOutcome};
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};

type H<'a> = Harness<'a, AnyVectorApp>;

/// The program's window on a full HD screen, and a small one.
const FULL: (f32, f32) = (1920.0, 1051.0);
const SMALL: (f32, f32) = (1024.0, 640.0);

/// The program in a window of `w` x `ht` points, with an empty document.
fn sized<'a>(w: f32, ht: f32) -> H<'a> {
    let mut h = Harness::builder().with_accessibility_check(false).with_size(egui::vec2(w, ht)).wgpu_setup(test_wgpu()).build_eframe(|cc| {
        let mut app = AnyVectorApp::new(cc);
        app.splash = None;
        app.pending.clear();
        app.settings.language = "en-US".into();
        app.settings.default_version = crate::settings::FILE_VERSIONS[0].into();
        app
    });
    h.state_mut().new_default_document();
    h.state_mut().dialogs.new_doc = None;
    settle(&mut h);
    h
}

fn text_selected(h: &mut H) {
    use vector_core::text::{CharFormat, TextObj};
    let d = h.state_mut().doc_mut().unwrap();
    let id = d.doc.new_id();
    let t = TextObj::paragraph("Teh quick brown fox jumps over the lazy dog.", 220.0, 150.0, CharFormat { size: 14.0, ..Default::default() });
    d.add_objects("Text", vec![Object::new(id, ObjKind::Text(t), Affine::translate((60.0, 80.0)), Style::text_default())]);
    d.selection = vec![id];
}

fn table_dialog(h: &mut H, c: Cmd) {
    run_cmd(h, Cmd::CreateTable);
    let a = h.state_mut();
    let st = a.dialogs.table.take().unwrap();
    crate::dialogs::table::apply_for_test(a, &st);
    a.set_tool(crate::tools::ToolId::Table);
    a.ts.table_cell = Some((0, 0));
    a.ts.table_cell_to = Some((1, 1));
    run_cmd(h, c);
}

fn bitmap_dialog(h: &mut H, c: Cmd) {
    sample_bitmap(h);
    run_cmd(h, c);
}

fn bitmap_export(h: &mut H, mode: export::BitmapMode, ext: &str) {
    let st = export::BitmapState::new(h.state(), mode, None, ext, vec![0], false);
    h.state_mut().dialogs.bitmap = Some(st);
}

fn save_step(h: &mut H, name: &str) {
    let dir = temp_file("dialog_frames", "x").parent().unwrap().to_path_buf();
    give_picked_paths(vec![Some(dir.join(name))]);
    run_cmd(h, Cmd::SaveAs);
}

fn release(h: &mut H) {
    use crate::updater::Status;
    h.state_mut().update.install = crate::updater::Install::Setup;
    h.state_mut().update.status = Status::Available(update_release("9.9.9", "AnyVector-9.9.9-setup.exe", "One\nTwo\nThree"));
}

/// A dialog the program shows through `dialogs::window`: its id there, a name for its pictures, and what opens it.
type Dialog = (&'static str, &'static str, fn(&mut H));

fn export_windows() -> Vec<Dialog> {
    vec![
        ("export", "export", |h| run_cmd(h, Cmd::Export)),
        ("bitmap_export", "bitmap_png", |h| bitmap_export(h, export::BitmapMode::Export, "png")),
        ("bitmap_export", "bitmap_jpg", |h| bitmap_export(h, export::BitmapMode::Export, "jpg")),
        ("bitmap_export", "bitmap_office", |h| bitmap_export(h, export::BitmapMode::Office, "png")),
        ("bitmap_export", "bitmap_web", |h| bitmap_export(h, export::BitmapMode::Web, "png")),
        ("bitmap_export", "bitmap_wordpress", |h| bitmap_export(h, export::BitmapMode::WordPress, "png")),
        ("publish_pdf", "publish_pdf", |h| run_cmd(h, Cmd::PublishPdf)),
        ("pdf_settings", "pdf_settings", |h| {
            run_cmd(h, Cmd::PublishPdf);
            h.state_mut().dialogs.pdf.as_mut().unwrap().settings_open = true;
        }),
        ("svg_export", "svg_export", |h| {
            h.state_mut().dialogs.svg = Some(export::SvgState { path: "Drawing.svg".into(), pages: vec![0], selection: false, unit: 0, dpi: 300.0, text_as_text: true });
        }),
        ("hpgl_export", "hpgl_export", |h| {
            let t = cutter::Target::new(h.state(), "Drawing.plt".into(), vec![0], false);
            cutter::start_hpgl(h.state_mut(), t, false);
        }),
        ("dxf_export", "dxf_export", |h| {
            let t = cutter::Target::new(h.state(), "Drawing.dxf".into(), vec![0], false);
            cutter::start_dxf(h.state_mut(), t, false);
        }),
        ("cut_contour", "cut_contour", |h| {
            add_selected_rect(h);
            run_cmd(h, Cmd::CreateCutContour);
        }),
        ("send_to_cutter", "send_to_cutter", |h| {
            add_selected_rect(h);
            run_cmd(h, Cmd::SendToCutter);
        }),
    ]
}

fn other_dialogs() -> Vec<Dialog> {
    use crate::commands::OptionsPage;
    vec![
        // File, Edit and Help
        ("save_options", "save_options_cdr", |h| save_step(h, "Poster.cdr")),
        ("save_options", "save_options_pdf", |h| save_step(h, "Poster.pdf")),
        ("save_advanced", "save_advanced", |h| {
            save_step(h, "Poster.cdr");
            let st = h.state_mut().dialogs.save_options.as_mut().unwrap();
            st.advanced_open = Some(st.req.advanced);
        }),
        ("save_replace", "save_replace", |h| {
            save_step(h, "Poster.cdr");
            h.state_mut().dialogs.save_options.as_mut().unwrap().confirm_replace = true;
        }),
        ("cdr_note", "cdr_note", |h| {
            set_cdr_notice(h, true);
            let dir = temp_file("dialog_frames", "x").parent().unwrap().to_path_buf();
            h.state_mut().save_copy_to(dir, "the Desktop");
        }),
        ("cdr_note", "cdr_note_mail", |h| {
            set_cdr_notice(h, true);
            run_cmd(h, Cmd::SendToMail);
        }),
        ("replace_original", "replace_original", |h| {
            give_picked_paths(vec![Some(corel_file("dialog_frames", "Logo.cdr"))]);
            let i = h.state().active.unwrap();
            h.state_mut().save_doc(i, true);
            crate::dialogs::save_options::confirm(h.state_mut());
        }),
        ("print", "print", |h| run_cmd(h, Cmd::Print)),
        ("print_prefs", "print_prefs", |h| {
            run_cmd(h, Cmd::Print);
            let st = h.state_mut().dialogs.print.as_mut().unwrap();
            st.prefs = Some(crate::dialogs::print::PrefsState::new("Office_Laser", Default::default(), None, &st.settings));
        }),
        ("print_preview", "print_preview", |h| run_cmd(h, Cmd::PrintPreview)),
        ("print_merge", "print_merge", |h| h.state_mut().dialogs.merge = Some(crate::dialogs::merge::MergeState::new(None))),
        ("doc_props", "doc_props", |h| run_cmd(h, Cmd::DocumentProperties)),
        ("new_doc", "new_doc", |h| run_cmd(h, Cmd::New)),
        ("pdf_import", "pdf_import", |h| {
            let pdf = two_page_pdf("dialog_frames_pdf");
            crate::dialogs::pdf_import::start(h.state_mut(), &pdf, false, None);
        }),
        ("confirm_quit", "confirm_quit", |h| {
            add_selected_rect(h);
            h.state_mut().dialogs.confirm_quit = true;
        }),
        ("confirm_close", "confirm_close", |h| h.state_mut().dialogs.confirm_close = Some(0)),
        ("msgbox", "msgbox", |h| h.state_mut().dialogs.message_box = Some(("Open".into(), "Could not open the drawing. ".repeat(12)))),
        ("paste_special", "paste_special", |h| {
            h.state_mut().dialogs.paste_special = Some(clipboard::PasteSpecialState { source: "Unknown Source".into(), kinds: vec![clipboard::PasteKind::Text, clipboard::PasteKind::Bitmap], chosen: 0 });
        }),
        ("copy_props", "copy_props", |h| h.state_mut().dialogs.copy_props = Some(clipboard::CopyPropsState { fill: true, ..Default::default() })),
        ("insert_object", "insert_object", |h| run_cmd(h, Cmd::InsertObject)),
        ("about", "about", |h| h.state_mut().dialogs.about = true),
        ("system_info", "system_info", |h| {
            let st = crate::about::SystemInfoState::new(&h.state().gpu);
            h.state_mut().dialogs.system_info = Some(st);
        }),
        ("legal_notices", "legal_notices", |h| h.state_mut().dialogs.legal_notices = true),
        ("bug_report", "bug_report", |h| run_cmd(h, Cmd::ReportBug)),
        ("feedback", "feedback", |h| run_cmd(h, Cmd::Feedback)),
        ("ask_language", "ask_language", |h| h.state_mut().dialogs.ask_language = true),
        ("updates", "updates", |h| {
            release(h);
            h.state_mut().update.dialog = true;
        }),
        ("update_prompt", "update_prompt", |h| {
            release(h);
            h.state_mut().update.prompt = true;
        }),
        ("update_failed", "update_failed", |h| {
            h.state_mut().update.error = Some(crate::updater::InstallError { version: "9.9.9".into(), page: "https://github.com/".into(), reason: "The downloaded file is not an AppImage for this computer.".into() });
        }),
        // Layout
        ("insert_page", "insert_page", |h| run_cmd(h, Cmd::InsertPage)),
        ("duplicate_page", "duplicate_page", |h| run_cmd(h, Cmd::DuplicatePage)),
        ("rename_page", "rename_page", |h| run_cmd(h, Cmd::RenamePage)),
        ("delete_page", "delete_page", |h| {
            run_cmd(h, Cmd::InsertPageAfter);
            run_cmd(h, Cmd::DeletePage);
        }),
        ("goto_page", "goto_page", |h| {
            run_cmd(h, Cmd::InsertPageAfter);
            run_cmd(h, Cmd::GoToPage);
        }),
        ("page_numbers", "page_numbers", |h| run_cmd(h, Cmd::PageNumberSettings)),
        ("border_grommet", "border_grommet", |h| {
            run_cmd(h, Cmd::BorderGrommet);
            let st = h.state_mut().dialogs.border_grommet.as_mut().unwrap();
            st.opts.border = true;
            st.opts.grommets = true;
        }),
        // Object, outline and data
        ("create_arrowhead", "create_arrowhead", |h| {
            add_selected_rect(h);
            run_cmd(h, Cmd::CreateArrowhead);
        }),
        ("create_pattern", "create_pattern", |h| run_cmd(h, Cmd::CreatePattern)),
        ("barcode", "barcode", |h| run_cmd(h, Cmd::InsertBarcode)),
        ("outline_pen", "outline_pen", |h| {
            add_selected_rect(h);
            run_cmd(h, Cmd::OutlinePen);
        }),
        ("edit_line_style", "edit_line_style", |h| {
            add_selected_rect(h);
            h.state_mut().dialogs.line_style = Some(crate::dialogs::linestyle::LineStyleState::from_dash(&[3.0, 2.0]));
        }),
        ("node_align", "node_align", |h| h.state_mut().dialogs.node_align = Some([true, true, false])),
        ("data_field_editor", "data_field_editor", |h| h.state_mut().dialogs.data_field_editor = Some(Default::default())),
        ("object_data_manager", "object_data_manager", |h| {
            add_selected_rect(h);
            h.state_mut().dialogs.object_data_manager = true;
        }),
        // Bitmaps
        ("bm_convert", "bm_convert", |h| bitmap_dialog(h, Cmd::ConvertToBitmap)),
        ("bm_inflate", "bm_inflate", |h| bitmap_dialog(h, Cmd::ManualInflateBitmap)),
        ("bm_resample", "bm_resample", |h| bitmap_dialog(h, Cmd::ResampleBitmap)),
        ("bm_1bit", "bm_1bit", |h| bitmap_dialog(h, Cmd::BitmapMode(0))),
        ("bm_duo", "bm_duo", |h| bitmap_dialog(h, Cmd::BitmapMode(2))),
        ("bm_pal", "bm_pal", |h| bitmap_dialog(h, Cmd::BitmapMode(3))),
        ("bm_straighten", "bm_straighten", |h| bitmap_dialog(h, Cmd::StraightenImage)),
        ("bm_lab", "bm_lab", |h| bitmap_dialog(h, Cmd::ImageAdjustmentLab)),
        ("bm_trace", "bm_trace", |h| {
            bitmap_dialog(h, Cmd::OutlineTrace(0));
            wait_for_powertrace(h);
        }),
        // Table
        ("table_create", "table_create", |h| run_cmd(h, Cmd::CreateTable)),
        ("table_insert", "table_insert", |h| table_dialog(h, Cmd::TableInsertMany(false))),
        ("table_split", "table_split", |h| table_dialog(h, Cmd::TableSplit(false))),
        ("table_to_text", "table_to_text", |h| table_dialog(h, Cmd::TableToText)),
        ("text_to_table", "text_to_table", |h| {
            text_selected(h);
            run_cmd(h, Cmd::TextToTable);
        }),
        // Text
        ("tabs", "tabs", |h| {
            text_selected(h);
            run_cmd(h, Cmd::TextTabs);
        }),
        ("leader", "leader", |h| {
            text_selected(h);
            run_cmd(h, Cmd::TextTabs);
            let st = h.state_mut().dialogs.tabs.as_mut().unwrap();
            st.leader_dlg = Some(st.leader);
        }),
        ("columns", "columns", |h| {
            text_selected(h);
            run_cmd(h, Cmd::TextColumns);
        }),
        ("bullets", "bullets", |h| {
            text_selected(h);
            run_cmd(h, Cmd::TextBullets);
            h.step();
            h.state_mut().dialogs.bullets.as_mut().unwrap().on = true;
        }),
        ("drop_cap", "drop_cap", |h| {
            text_selected(h);
            run_cmd(h, Cmd::TextDropCap);
        }),
        ("text_stats", "text_stats", |h| {
            text_selected(h);
            run_cmd(h, Cmd::TextStatistics);
        }),
        ("hyphens", "hyphens", |h| {
            text_selected(h);
            run_cmd(h, Cmd::CustomHyphens);
        }),
        ("writing_tools", "writing_thesaurus", |h| {
            text_selected(h);
            run_cmd(h, Cmd::WritingTools(2));
        }),
        ("text_lang", "text_lang", |h| {
            text_selected(h);
            run_cmd(h, Cmd::TextLanguage);
        }),
        ("change_case", "change_case", |h| {
            text_selected(h);
            run_cmd(h, Cmd::ChangeCaseDialog);
        }),
        ("encode", "encode", |h| {
            text_selected(h);
            run_cmd(h, Cmd::EncodeText);
        }),
        ("edit_text", "edit_text", |h| {
            text_selected(h);
            run_cmd(h, Cmd::EditText);
        }),
        // Tools and Window
        ("options", "options_app", |h| h.state_mut().open_options(OptionsPage::App, None)),
        ("options", "options_global", |h| h.state_mut().open_options(OptionsPage::Global, None)),
        ("options", "options_document", |h| h.state_mut().open_options(OptionsPage::Document, None)),
        ("options", "options_customization", |h| h.state_mut().open_options(OptionsPage::Customization, None)),
        ("options", "options_workspaces", |h| h.state_mut().open_options(OptionsPage::Workspaces, None)),
        ("color_mgmt", "color_mgmt", |h| run_cmd(h, Cmd::ColorManagement)),
        ("script_editor", "script_editor", |h| run_cmd(h, Cmd::ScriptEditor)),
        ("palette_editor", "palette_editor", |h| run_cmd(h, Cmd::PaletteEditor)),
        ("pe_select_color", "pe_select_color", |h| {
            use crate::dialogs::palette::{new_select, Purpose};
            run_cmd(h, Cmd::PaletteEditor);
            let a = h.state_mut();
            let mut st = a.dialogs.palette_editor.take().unwrap();
            st.select = Some(new_select(a, Purpose::Add, Color::BLACK, "Black"));
            a.dialogs.palette_editor = Some(st);
        }),
        ("ws_new", "ws_new", |h| run_cmd(h, Cmd::WorkspaceNew)),
        ("ws_new", "ws_duplicate", |h| crate::dialogs::workspace::open_duplicate(h.state_mut(), "Default")),
        ("ws_delete", "ws_delete", |h| h.state_mut().dialogs.ws.delete = Some("My Layout".into())),
        ("ws_export", "ws_export", |h| crate::dialogs::workspace::open_export(h.state_mut(), "Default")),
        ("ws_import", "ws_import", |h| {
            use crate::workspaces as ws;
            crate::dialogs::workspace::open_export(h.state_mut(), "Default");
            let st = h.state_mut().dialogs.ws.export.take().unwrap();
            let file = temp_file("dialog_frames_ws", "Layout.cdws");
            let f = ws::WorkspaceFile { name: st.name.clone(), description: st.description.clone(), elements: ws::all_keys(&ws::elements(&st.layout)).into_iter().collect(), layout: st.layout.clone() };
            ws::write_file(&file, &f).unwrap();
            crate::dialogs::workspace::open_import(h.state_mut(), &file);
        }),
    ]
}

/// Closes whatever is open and goes back to one empty document.
fn close_dialogs(h: &mut H) {
    let a = h.state_mut();
    a.dialogs = Default::default();
    a.update.dialog = false;
    a.update.prompt = false;
    a.update.error = None;
    a.docs.clear();
    a.active = None;
    a.new_default_document();
    a.dialogs.new_doc = None;
    h.step();
}

/// Whether the dialog `id` was drawn in the last frame.
fn is_open(h: &H, id: &str) -> bool {
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique(("dlg", id)));
    h.ctx.memory(|m| m.areas().visible_last_frame(&layer))
}

/// The frame of the dialog `id` on the screen.
fn frame_of(h: &H, id: &str) -> egui::Rect {
    assert!(is_open(h, id), "{id} is not open");
    h.ctx.memory(|m| m.area_rect(egui::Id::unique(("dlg", id)))).unwrap()
}

/// The widgets of the dialog in front: what they are, their text and where they are.
fn widgets(h: &H) -> Vec<(Role, String, egui::Rect)> {
    let mut out = vec![];
    let mut stack: Vec<_> = h.query_all_by_role(Role::Dialog).last().map(|d| d.children().collect()).unwrap_or_default();
    while let Some(n) = stack.pop() {
        stack.extend(n.children());
        let a = n.accesskit_node();
        if a.bounding_box().is_some() {
            out.push((a.role(), a.label().or(a.value()).unwrap_or_default(), n.rect()));
        }
    }
    out
}

/// Where the button `label` of the dialog in front is.
fn button_of(h: &H, label: &str) -> Option<egui::Rect> {
    widgets(h).into_iter().find(|(r, l, _)| *r == Role::Button && l == label).map(|w| w.2)
}

/// The dialog is inside the program's window, no wider than its title bar (it grew with its body: #196), and the
/// button that closes it is inside and closes it with a click. With `all`, every widget of it is inside too.
fn check_and_close(h: &mut H, id: &str, all: bool) -> Result<(), String> {
    if !is_open(h, id) {
        return Err("not open".into());
    }
    let (frame, window) = (frame_of(h, id), h.ctx.content_rect());
    if !window.contains_rect(frame) {
        return Err(format!("{frame:?} is not inside the window"));
    }
    let title = h.ctx.read_response(egui::Id::unique(("dlg_title", id))).unwrap().rect;
    if (frame.width() - title.width()).abs() > 3.0 {
        return Err(format!("made {} wide, shown {}", title.width(), frame.width()));
    }
    if let Some((_, l, r)) = widgets(h).iter().find(|w| all && !frame.contains_rect(w.2)) {
        return Err(format!("{l:?} is at {r:?}, outside the frame {frame:?}"));
    }
    // OK only where it does nothing but close
    let closing: &[&str] = if ["msgbox", "ask_language"].contains(&id) { &["OK"] } else { &["Cancel", "Close", "Close Print Preview", "Later", "No"] };
    let Some((label, at)) = closing.iter().find_map(|l| Some((l, button_of(h, l)?))) else {
        return Err(format!("no button closes it: {:?}", widgets(h)));
    };
    if !frame.contains_rect(at) {
        return Err(format!("{label} is at {at:?}, outside the frame {frame:?}"));
    }
    click(h, at.center());
    h.step();
    if is_open(h, id) { Err(format!("a click on {label} at {at:?} doesn't close it")) } else { Ok(()) }
}

fn dialogs_work(size: (f32, f32), list: Vec<Dialog>, all: bool, picture: Option<&str>) {
    let mut h = sized(size.0, size.1);
    let mut wrong = vec![];
    for (id, name, open) in list {
        close_dialogs(&mut h);
        open(&mut h);
        settle(&mut h);
        if let Some(tag) = picture {
            save(&mut h, &format!("dialog_{tag}_{name}"));
        }
        if let Err(e) = check_and_close(&mut h, id, all) {
            wrong.push(format!("{name}: {e}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// #196: the settings, OK and Cancel of every export window are in sight and work, on a full HD screen and in a small window.
#[test]
#[ignore]
fn visual_issue_196_export_windows() {
    dialogs_work(FULL, export_windows(), true, Some("full"));
    dialogs_work(SMALL, export_windows(), true, Some("small"));
}

/// No other dialog can lose its buttons that way...
#[test]
#[ignore]
fn visual_issue_196_dialogs_on_a_full_screen() {
    dialogs_work(FULL, other_dialogs(), false, None);
}

/// ...nor in a small window, which some dialogs are taller than: those shrink to it, and their body scrolls.
#[test]
#[ignore]
fn visual_issue_196_dialogs_in_a_small_window() {
    dialogs_work(SMALL, other_dialogs(), false, Some("small"));
}

fn click_button(h: &mut H, label: &str) {
    let at = button_of(h, label).unwrap_or_else(|| panic!("no {label} button among {:?}", widgets(h)));
    click(h, at.center());
    settle(h);
}

/// File > Export to `path`, as the user does it: the name and the type in the Export window, what to export, its button, then OK
/// in the window with the settings of that type (EMF and CMX have none), each clicked with the pointer.
fn export_to(h: &mut H, path: &std::path::Path, selected_only: bool) {
    let ext = vector_io::extension(path);
    run_cmd(h, Cmd::Export);
    settle(h);
    let st = h.state_mut().dialogs.export.as_mut().expect("the Export window");
    st.format = vector_io::EXPORT_TYPES.iter().position(|t| t.extensions.contains(&ext.as_str())).unwrap();
    st.path = path.display().to_string();
    h.step();
    // on when something is selected
    if !selected_only {
        let (_, _, at) = widgets(h).into_iter().find(|w| w.0 == Role::CheckBox && w.1 == "Selected only").unwrap();
        click(h, at.center());
    }
    assert_eq!(h.state().dialogs.export.as_ref().unwrap().selected_only, selected_only);
    click_button(h, "Export");
    if let Some(ok) = ["OK", "Save"].into_iter().find(|l| button_of(h, l).is_some()) {
        assert!(!path.exists(), "{ext}: written before OK");
        click_button(h, ok);
    }
    assert!(h.query_all_by_role(Role::Dialog).next().is_none(), "{ext}: {:?}", widgets(h));
}

/// #196 and #192: "exporting a PNG only opens a blank screen". The window shows its settings and OK writes the file.
#[test]
#[ignore]
fn visual_issue_196_a_png_is_exported_by_clicking() {
    for ((w, ht), selected_only) in [(FULL, false), (SMALL, true)] {
        let mut h = sized(w, ht);
        add_selected_rect(&mut h);
        let path = temp_file("issue_196_png", "Page.png");
        export_to(&mut h, &path, selected_only);
        // at 300 dpi on a transparent background: the blue rectangle alone, or the Letter page with it
        let img = image::open(&path).unwrap().to_rgba8();
        let blue = [0x1e, 0x90, 0xff, 255];
        if selected_only {
            assert_eq!(img.dimensions(), (750, 500));
            assert_eq!(img.get_pixel(375, 250).0, blue);
        } else {
            assert_eq!(img.dimensions(), (2550, 3300));
            assert_eq!((img.get_pixel(675, 550).0, img.get_pixel(2000, 2000).0[3]), (blue, 0));
        }
    }
}

/// Every type of File > Export, by clicking, in the small window.
#[test]
#[ignore]
fn visual_issue_196_every_type_is_exported_by_clicking() {
    let mut h = sized(SMALL.0, SMALL.1);
    add_selected_rect(&mut h);
    let dir = temp_file("issue_196_types", "x").parent().unwrap().to_path_buf();
    for t in vector_io::EXPORT_TYPES {
        let ext = t.extensions[0];
        let path = dir.join(format!("Page.{ext}"));
        export_to(&mut h, &path, true);
        let b = std::fs::read(&path).unwrap_or_else(|e| panic!("{ext}: {e}"));
        let has = |s: &str| b.windows(s.len()).any(|w| w == s.as_bytes());
        match ext {
            "pdf" => assert!(b.starts_with(b"%PDF-")),
            "svg" => assert!(has("<svg") && has("#1e90ff")),
            "plt" => assert!(has("PU") && has("PD")),
            "dxf" => assert!(has("SECTION") && has("ENTITIES")),
            "emf" => assert_eq!(&b[40..44], b" EMF"),
            "cmx" => assert_eq!((&b[..4], &b[8..12]), (&b"RIFF"[..], &b"CMX1"[..])),
            "jxl" => assert!(b.starts_with(&[0xff, 0x0a]) || b.starts_with(b"\0\0\0\x0cJXL ")),
            _ => {
                let img = image::load_from_memory(&b).unwrap_or_else(|e| panic!("{ext}: {e}")).to_rgb8();
                assert_eq!(img.dimensions(), (750, 500), "{ext}");
                let p = img.get_pixel(375, 250).0;
                assert!([0x1e, 0x90, 0xff].iter().zip(p).all(|(a, b): (&u8, u8)| a.abs_diff(b) < 12), "{ext}: {p:?}");
            }
        }
    }
}

#[test]
fn print_preview_tiles_the_drawing_and_shares_settings_with_print_options() {
    use crate::printing::{Placement, PrintSettings};

    let mut h = sized(SMALL.0, SMALL.1);
    text_selected(&mut h);
    let app = h.state_mut();
    let page = &mut app.doc_mut().unwrap().doc.pages[0];
    page.width = 1000.0;
    page.height = 1400.0;
    app.settings.print = PrintSettings { placement: Placement::FitToPage, ..Default::default() };
    run_cmd(&mut h, Cmd::PrintPreview);
    // Use the fallback Letter paper regardless of the printers on this machine.
    h.state_mut().dialogs.print.as_mut().unwrap().printer.clear();
    settle(&mut h);
    h.get_by_label("Print tiled pages").click();
    settle(&mut h);
    assert!(h.query_by_label("Page 1 of 4").is_some());
    assert!(h.query_by_label("2 × 2").is_some());
    h.get_by_label("Print tiled pages").click();
    settle(&mut h);
    assert!(h.query_by_label("Page 1 of 1").is_some());
    assert_eq!(h.state().settings.print.placement, Placement::FitToPage);
    h.get_by_label("Print tiled pages").click();
    settle(&mut h);
    h.get_by_label("Tiling marks").click();
    settle(&mut h);
    h.get_by_label("Print Options...").click();
    settle(&mut h);
    let st = h.state().dialogs.print.as_ref().unwrap();
    assert!(st.preview.is_none());
    assert!(st.settings.tiled);
    assert!(!st.settings.tiling_marks);
    assert_eq!(st.settings.placement, Placement::AsInDocument);
}

/// Print and Export are about the whole drawing: they can be clicked as soon as it has an object, also when nothing is
/// selected. In an empty drawing they are gray.
#[test]
fn issue_192_export_and_print_need_an_object_not_a_selection() {
    let ids = ["d430d269", "e3f5366a", "51771ba9", "f5f7cfa8", "CD42798B", "4b3e61ff", "07592ecb", "a604992c", "f87906ed", "21443d9c", "eda72fb9", "fbc9febd"];
    // of the menus and the Standard toolbar
    let off = |h: &H| -> Vec<&str> {
        let items: Vec<_> = crate::ui::bars().iter().flat_map(|b| b.items).collect();
        ids.into_iter()
            .filter(|id| {
                let mut same = items.iter().filter(|it| it.id.starts_with(id)).peekable();
                assert!(same.peek().is_some(), "{id} isn't in the bars");
                !same.all(|it| crate::cmdbar::enabled(h.state(), it, crate::ui::context_bit(h.state())))
            })
            .collect()
    };
    let mut h = sized(FULL.0, FULL.1);
    assert_eq!(off(&h), ids, "an empty drawing");
    let d = h.state_mut().doc_mut().unwrap();
    let id = d.doc.new_id();
    let shape = vector_core::object::RectShape { w: 80.0, h: 50.0, radii: [0.0; 4], corner: Default::default() };
    d.add_objects("Rectangle", vec![Object::new(id, ObjKind::Rect(shape), Affine::IDENTITY, Style::default())]);
    d.selection.clear();
    assert_eq!(off(&h), [""; 0], "nothing selected");
    h.state_mut().doc_mut().unwrap().selection = vec![id];
    assert_eq!(off(&h), [""; 0], "an object selected");
}

/// #166: an Illustrator 7 drawing (no procsets, a layer, `annotatepage` in the page's trailer) opens whole and
/// without a word; one with a placed image still says what was left out.
#[test]
#[ignore]
fn visual_issue_166_an_illustrator_drawing_opens_without_a_message() {
    let file = |art: &str| {
        format!(
            "%!PS-Adobe-3.0\n%%Creator: Adobe Illustrator(TM) 7.0\n%%BoundingBox: 0 0 300 200\n%%EndComments\n%%EndProlog\n%%BeginSetup\n\
             Adobe_level2_AI5 /initialize get exec\nAdobe_Illustrator_AI5_vars Adobe_Illustrator_AI5 /initialize get exec\n%%EndSetup\n\
             %AI5_BeginLayer\n1 1 1 1 0 0 0 79 128 255 Lb\n(Layer 1) Ln\n0 A\n0 O\n0 1 1 0 k\n20 20 m\n140 20 L\n140 180 L\n20 180 L\n20 20 L\nf\n\
             {art}1 0 0 0 k\n160 20 m\n280 20 L\n220 180 L\n160 20 L\nf\nLB\n%AI5_EndLayer--\n\
             %%PageTrailer\ngsave annotatepage grestore showpage\n%%Trailer\nAdobe_Illustrator_AI5 /terminate get exec\n%%EOF\n"
        )
    };
    let mut h = sized(SMALL.0, SMALL.1);
    let path = temp_file("issue_166", "perfecta.ai");
    std::fs::write(&path, file("")).unwrap();
    assert!(h.state_mut().open_path(&path));
    settle(&mut h);
    assert_eq!(h.state().dialogs.message_box, None);
    let objects = |h: &H| h.state().doc().unwrap().doc.pages[0].layers.iter().map(|l| l.objects.len()).sum::<usize>();
    assert_eq!(objects(&h), 2);
    save(&mut h, "issue_166_opened");
    // the same drawing with a placed image, which the reader can't bring in
    let path = path.with_file_name("placed.ai");
    std::fs::write(&path, file("[1 0 0 1 10 10] 0 0 2 2 2 2 8 1 0 0 0 0 XI\n")).unwrap();
    assert!(h.state_mut().open_path(&path));
    let text = h.state().dialogs.message_box.clone().unwrap().1;
    assert!(text.contains("XI") && !text.contains("annotatepage"), "{text}");
}

// ---- AnyVector's .cdr and CorelDRAW (#197) ----

/// A drawing that CorelDRAW X5 saved, copied to a folder only this test uses.
fn corel_file(test: &str, name: &str) -> std::path::PathBuf {
    let p = temp_file(test, name);
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../vector-io/tests/fixtures/corel/shapes-x5.cdr"), &p).unwrap();
    p
}

fn message(h: &H) -> String {
    h.state().message.as_ref().map(|m| m.text.clone()).unwrap_or_default()
}

/// One click in the note after a save writes a CMX copy next to the drawing, with every page, and what the copy can't
/// hold is said. A file that already has its name is replaced only when the user says so.
#[test]
fn one_click_in_the_cdr_note_writes_a_cmx_copy() {
    let mut h = dialog_harness();
    let i = compat_drawing(&mut h);
    let cdr = temp_file("cdr_note_copy", "Poster v1.2.cdr");
    let cmx = cdr.with_file_name("Poster v1.2.cmx");
    h.state_mut().docs[i].path = Some(cdr.clone());
    assert!(h.state_mut().save_doc(i, false));
    settle(&mut h);
    click_label(&mut h, "Save CMX Copy");
    assert!(h.state().dialogs.cdr_note.is_none());
    assert_eq!(vector_io::open(&cmx).unwrap().pages.len(), 2);
    let (_, text) = h.state().dialogs.message_box.clone().expect("what the copy can't hold");
    assert!(text.contains("Poster v1.2.cmx was saved with these differences") && text.contains(vector_io::cmx_export::NOTE_TEXT), "{text}");
    let d = &h.state().docs[i];
    assert!(d.path.as_ref() == Some(&cdr) && !d.history.is_modified(), "the drawing keeps its own file");
    click_label(&mut h, "OK");
    std::fs::write(&cmx, b"another file").unwrap();
    for (answer, kept) in [("No", true), ("Yes", false)] {
        assert!(h.state_mut().save_doc(i, false));
        settle(&mut h);
        click_label(&mut h, "Save CMX Copy");
        assert!(has_label(&h, "Poster v1.2.cmx already exists.\nDo you want to replace it?"));
        click_label(&mut h, answer);
        assert!(h.state().dialogs.cdr_note.is_none());
        assert_eq!(std::fs::read(&cmx).unwrap() == b"another file", kept, "{answer}");
        h.state_mut().dialogs.message_box = None;
        settle(&mut h);
    }
    // a copy that can't be written says why
    std::fs::remove_file(&cmx).unwrap();
    std::fs::create_dir(&cmx).unwrap();
    assert!(h.state_mut().save_doc(i, false));
    settle(&mut h);
    click_label(&mut h, "Save CMX Copy");
    click_label(&mut h, "Yes");
    let (_, text) = h.state().dialogs.message_box.clone().unwrap();
    assert!(text.starts_with("Could not save"), "{text}");
}

/// Drawings saved while closing or on the way out: one note for all of them, which can still write the copies when
/// their tabs are gone, and AnyVector quits once it is answered.
#[test]
fn the_cdr_note_outlives_the_drawing_and_is_read_before_the_exit() {
    let mut h = dialog_harness();
    let dir = temp_file("cdr_note_exit", "x").parent().unwrap().to_path_buf();
    let i = compat_drawing(&mut h);
    h.state_mut().docs[i].path = Some(dir.join("A.cdr"));
    assert!(h.state().docs[i].history.is_modified());
    h.state_mut().request_close_doc(i);
    settle(&mut h);
    click_label(&mut h, "Yes");
    assert!(h.state().docs.is_empty() && h.state().dialogs.cdr_note.is_some());
    click_label(&mut h, "Save CMX Copy");
    assert_eq!(vector_io::open(&dir.join("A.cmx")).unwrap().pages.len(), 2);
    h.state_mut().dialogs.message_box = None;

    for name in ["B.cdr", "C.cdr"] {
        h.state_mut().new_default_document();
        h.state_mut().dialogs.new_doc = None;
        let i = compat_drawing(&mut h);
        h.state_mut().docs[i].path = Some(dir.join(name));
    }
    h.state_mut().dialogs.confirm_quit = true;
    settle(&mut h);
    click_label(&mut h, "Yes");
    assert!(dir.join("B.cdr").exists() && dir.join("C.cdr").exists());
    assert!(has_label(&h, "B.cdr") && has_label(&h, "C.cdr"));
    assert!(h.state().quit_requested && !h.state().allow_close, "the note first");
    click_label(&mut h, "Save CMX Copy");
    assert!(dir.join("B.cmx").exists() && dir.join("C.cmx").exists());
    let (_, text) = h.state().dialogs.message_box.clone().unwrap();
    assert!(text.contains("B.cmx was saved") && text.contains("C.cmx was saved"), "{text}");
    assert!(!h.state().allow_close, "and what the copies can't hold");
    click_label(&mut h, "OK");
    assert!(h.state().allow_close);
}

/// Send To, Save to Cloud and Save as Template write the same format and say the same. Send To ▸ Mail says it before
/// the drawing goes, and sends the CMX copy when that is what the other person needs.
#[test]
fn every_way_to_write_a_cdr_says_that_coreldraw_cannot_open_it() {
    let mut h = dialog_harness();
    let i = compat_drawing(&mut h);
    let dir = temp_file("cdr_note_ways", "x").parent().unwrap().to_path_buf();
    let stem = format!("Flyer {}", std::process::id());
    h.state_mut().docs[i].title = format!("{stem}.cdr");
    let cmx = dir.join(format!("{stem}.cmx"));
    for ext in ["cdr", "cdrt"] {
        let file = dir.join(format!("{stem}.{ext}"));
        if ext == "cdr" { h.state_mut().save_copy_to(dir.clone(), "the Desktop") } else { h.state_mut().save_template(file.clone()) }
        assert!(file.exists());
        settle(&mut h);
        assert!(has_label(&h, &format!("{stem}.{ext}")) && has_label(&h, OWN_FORMAT), "{ext}");
        click_label(&mut h, "Save CMX Copy");
        std::fs::remove_file(&cmx).unwrap();
        h.state_mut().dialogs.message_box = None;
    }
    h.state_mut().message = None;
    run_cmd(&mut h, Cmd::SendToMail);
    settle(&mut h);
    assert!(has_label(&h, OWN_FORMAT) && has_label(&h, SEND_CMX));
    click_label(&mut h, "Cancel");
    assert_eq!((message(&h), h.state().dialogs.cdr_note.is_none()), (String::new(), true), "nothing is sent");
    run_cmd(&mut h, Cmd::SendToMail);
    settle(&mut h);
    click_label(&mut h, "Send CMX Copy");
    let sent = std::path::PathBuf::from(message(&h).strip_prefix("Sent ").unwrap());
    assert_eq!(sent.file_name().unwrap().to_str().unwrap(), format!("{stem}.cmx"));
    assert_eq!(vector_io::open(&sent).unwrap().pages.len(), 2);
    h.state_mut().dialogs.message_box = None;
    run_cmd(&mut h, Cmd::SendToMail);
    settle(&mut h);
    click_label(&mut h, "Don't show this again");
    click_label(&mut h, "Send Drawing");
    assert!(message(&h).ends_with(&format!("{stem}.cdr")), "{}", message(&h));
    // told not to ask again, it goes at once
    h.state_mut().message = None;
    run_cmd(&mut h, Cmd::SendToMail);
    assert!(message(&h).ends_with(&format!("{stem}.cdr")) && h.state().dialogs.cdr_note.is_none());
}

/// Save offers the whole name of a new drawing, also when a file can't be called that.
#[test]
fn save_offers_all_of_a_new_drawings_name() {
    let file = temp_file("save_offers_name", "a.cdr");
    let mut h = dialog_harness();
    h.state_mut().settings.last_dir = Some(file.parent().unwrap().to_path_buf());
    let i = h.state().active.unwrap();
    for (title, offered) in [("Flyer 5/6", "Flyer 5_6.cdr"), ("Flyer v1.2", "Flyer v1.2.cdr"), ("A: front", if cfg!(windows) { "A_ front.cdr" } else { "A: front.cdr" })] {
        h.state_mut().docs[i].title = title.into();
        give_picked_paths(vec![Some(file.clone())]);
        h.state_mut().save_doc(i, false);
        settle(&mut h);
        assert_eq!(h.state().dialogs.save_options.as_ref().unwrap().req.file_name, offered);
        h.state_mut().dialogs.save_options = None;
    }
}

/// The file of a drawing opened from CorelDRAW stays CorelDRAW's: Save offers another name, Send To and the automatic
/// backup take one, and replacing it is a question that says what is lost. Replaced or not, it is never gone.
#[test]
fn a_coreldraw_original_is_never_replaced_unasked() {
    const IN_THERE: &str = "CorelDRAW finds its text as curves and its effects as bitmaps, and what AnyVector does not know of it is lost";
    let question = "Logo.cdr was saved by CorelDRAW. If AnyVector replaces it, CorelDRAW can no longer open it.\nDo you want to replace it?";
    let original = corel_file("corel_original", "Logo.cdr");
    let dir = original.parent().unwrap().to_path_buf();
    let bytes = std::fs::read(&original).unwrap();
    let is_ours = |name: &str| vector_io::cdr::detect_file(&dir.join(name)) == Some(vector_io::cdr::CdrKind::AnyVector);
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    h.state_mut().settings.backup_on_save = true;
    h.state_mut().settings.backup_dir = None;
    assert!(h.state_mut().open_path(&original));
    h.state_mut().dialogs.message_box = None;
    let i = h.state().active.unwrap();
    assert!(h.state().docs[i].path.is_none());

    // Send To, into the folder it came from
    h.state_mut().save_copy_to(dir.clone(), "the Desktop");
    assert!(is_ours("Logo (AnyVector).cdr"));
    std::fs::remove_file(dir.join("Logo (AnyVector).cdr")).unwrap();
    // the automatic backup, into a folder where CorelDRAW keeps its own
    std::fs::copy(&original, dir.join("AutoBackup_of_Logo.cdr")).unwrap();
    {
        let a = h.state_mut();
        (a.settings.auto_backup, a.settings.auto_backup_dir) = (true, Some(dir.clone()));
        a.docs[i].last_saved_backup = -1e9;
        a.run(Cmd::SelectAll);
        a.run(Cmd::Duplicate);
    }
    settle(&mut h);
    assert!(is_ours("AutoBackup_of_Logo (AnyVector).cdr"));
    assert_eq!(std::fs::read(dir.join("AutoBackup_of_Logo.cdr")).unwrap(), bytes);

    // Save: another name is offered; the original's is a question, and No goes back to the Save dialog
    give_picked_paths(vec![Some(original.clone()), Some(dir.join("Other.cdr"))]);
    h.state_mut().save_doc(i, false);
    settle(&mut h);
    assert_eq!(h.state().dialogs.save_options.as_ref().unwrap().req.file_name, "Logo (AnyVector).cdr");
    h.state_mut().dialogs.save_options.as_mut().unwrap().req.title = "Our logo".into();
    // (Enter is Save, then No)
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert!(has_label(&h, question) && !h.state().docs[i].path.is_some());
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(h.state().dialogs.save_options.as_ref().expect("the Save dialog again").req.title, "Our logo");
    click_label(&mut h, "Save");
    assert!(is_ours("Other.cdr") && h.state().docs[i].path == Some(dir.join("Other.cdr")));
    assert_eq!(std::fs::read(&original).unwrap(), bytes);

    // Yes replaces it; the backup of CorelDRAW's file stays when the drawing is saved again
    give_picked_paths(vec![Some(original.clone())]);
    h.state_mut().save_doc(i, true);
    settle(&mut h);
    click_label(&mut h, "Save");
    click_label(&mut h, "Yes");
    assert!(is_ours("Logo.cdr") && h.state().docs[i].path.as_ref() == Some(&original));
    for _ in 0..2 {
        assert_eq!(std::fs::read(dir.join("Backup_of_Logo.cdr")).unwrap(), bytes);
        assert!(h.state_mut().save_doc(i, false));
    }
    assert!(is_ours("Backup_of_Logo (AnyVector).cdr"));

    // CorelDRAW saves over the drawing while it is open here: Ctrl+S asks too
    std::fs::write(&original, &bytes).unwrap();
    give_picked_paths(vec![]);
    assert_eq!(h.state_mut().save_doc_then(i, false, AfterSave::Nothing), SaveOutcome::Pending);
    settle(&mut h);
    let since = "CorelDRAW has saved Logo.cdr since it was opened here. If AnyVector replaces it, what CorelDRAW saved is lost.\nCorelDRAW will not open the new file.\nDo you want to replace it?";
    assert!(has_label(&h, since) && !has_label(&h, question));
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(h.state().dialogs.replace_original.is_none());
    assert_eq!(std::fs::read(&original).unwrap(), bytes);
    // and Open shows what is in the file now, beside the drawing that is still open
    let docs = h.state().docs.len();
    assert!(h.state_mut().open_path(&original));
    h.state_mut().dialogs.message_box = None;
    let new = h.state().active.unwrap();
    assert!(h.state().docs.len() == docs + 1 && new != i && h.state().docs[new].path.is_none());
    // saved over it in the version for CorelDRAW, that drawing has the file, and the one from before has none any more
    h.state_mut().docs[new].for_coreldraw = Some(vec![]);
    give_picked_paths(vec![Some(original.clone())]);
    h.state_mut().save_doc(new, true);
    settle(&mut h);
    click_label(&mut h, "Save");
    assert!(has_label(&h, &question.replace("CorelDRAW can no longer open it", IN_THERE)));
    click_label(&mut h, "Yes");
    h.state_mut().dialogs.message_box = None;
    assert!(is_ours("Logo.cdr") && h.state().docs[new].path.as_ref() == Some(&original));
    let before = &h.state().docs[i];
    assert!(before.path.is_none() && before.display_name() == "Logo.cdr*");
    h.state_mut().bring_to_front(i);
    assert!(h.state_mut().open_path(&original) && h.state().active == Some(new) && h.state().docs.len() == docs + 1);
    // Revert brings in what CorelDRAW saved over it since, as Open does
    std::fs::write(&original, &bytes).unwrap();
    h.state_mut().run(Cmd::SelectAll);
    h.state_mut().run(Cmd::Duplicate);
    h.state_mut().run(Cmd::Revert);
    settle(&mut h);
    let d = &h.state().docs[new];
    assert!(d.path.is_none() && d.for_coreldraw.is_some() && d.display_name() == "Logo.cdr");
    // (a file that is as it was saved here is not opened twice)
    let ours = dir.join("Backup_of_Logo (AnyVector).cdr");
    assert!(h.state_mut().open_path(&ours) && h.state_mut().open_path(&ours));
    assert_eq!(h.state().docs.len(), docs + 2);

    // in the version for CorelDRAW, it still opens there
    let other = question.replace("Logo.cdr", "Card.cdt").replace("CorelDRAW can no longer open it", IN_THERE);
    // a template of CorelDRAW's
    let card = corel_file("corel_original_template", "Card.cdt");
    for (version, asked) in [(0, question.replace("Logo.cdr", "Card.cdt")), (crate::settings::CORELDRAW_VERSION, other)] {
        std::fs::write(&card, &bytes).unwrap();
        h.state_mut().settings.default_version = crate::settings::FILE_VERSIONS[version].into();
        h.state_mut().save_template(card.clone());
        settle(&mut h);
        assert_eq!(std::fs::read(&card).unwrap(), bytes);
        assert!(has_label(&h, &asked), "{asked}");
        click_label(&mut h, "Yes");
        assert_eq!(vector_io::cdr::detect_file(&card), Some(vector_io::cdr::CdrKind::AnyVector));
        assert_eq!(vector_io::cdr::has_coreldraw_part(&card), version == crate::settings::CORELDRAW_VERSION);
    }
}

/// #197 in pictures: the note after saving (one drawing, several), before sending, and what the question about a
/// CorelDRAW file says, also in languages with long texts.
#[test]
#[ignore]
fn visual_issue_197_the_note_and_the_question() {
    let mut h = sized(FULL.0, FULL.1);
    let i = compat_drawing(&mut h);
    let dir = temp_file("issue_197", "x").parent().unwrap().to_path_buf();
    h.state_mut().docs[i].path = Some(dir.join("Poster.cdr"));
    assert!(h.state_mut().save_doc(i, false));
    save(&mut h, "issue_197_01_after_saving");
    h.state_mut().save_copy_to(dir.clone(), "the Desktop");
    settle(&mut h);
    // (the drawing itself has that name there)
    click_label(&mut h, "Yes");
    h.state_mut().save_template(dir.join("Poster.cdrt"));
    save(&mut h, "issue_197_02_several");
    click_label(&mut h, "Save CMX Copy");
    save(&mut h, "issue_197_03_copy_exists");
    click_label(&mut h, "Yes");
    save(&mut h, "issue_197_04_differences");
    h.state_mut().dialogs.message_box = None;
    run_cmd(&mut h, Cmd::SendToMail);
    save(&mut h, "issue_197_05_before_mail");
    click_label(&mut h, "Cancel");
    give_picked_paths(vec![Some(corel_file("issue_197_corel", "Logo.cdr"))]);
    h.state_mut().save_doc(i, true);
    crate::dialogs::save_options::confirm(h.state_mut());
    save(&mut h, "issue_197_06_a_coreldraw_file");
    click_label(&mut h, "No");
    h.state_mut().open_options(crate::commands::OptionsPage::App, Some("Save"));
    save(&mut h, "issue_197_07_options");
    h.state_mut().dialogs = Default::default();
    // languages with long texts
    for lang in ["de-DE", "fr-FR", "ja-JP", "ru-RU"] {
        h.state_mut().settings.language = lang.into();
        h.state_mut().docs[i].path = Some(dir.join("Poster.cdr"));
        assert!(h.state_mut().save_doc(i, false));
        save(&mut h, &format!("issue_197_08_{lang}_note"));
        h.state_mut().dialogs = Default::default();
        run_cmd(&mut h, Cmd::SendToMail);
        save(&mut h, &format!("issue_197_08_{lang}_mail"));
        h.state_mut().dialogs = Default::default();
        h.state_mut().save_template(corel_file("issue_197_corel", "Logo.cdt"));
        save(&mut h, &format!("issue_197_08_{lang}_question"));
        h.state_mut().dialogs = Default::default();
    }
    h.state_mut().settings.language = "en-US".into();
    settle(&mut h);
}

// ---- File > Send to Cutter (#169) ----

use crate::plotter::{serial, Link, Machine};
use std::io::Read;

const MM: f64 = 72.0 / 25.4;

/// A plate with a hole in it, a star beside it and a word on top.
fn sign(h: &mut H) {
    use vector_core::text::{CharFormat, TextObj};
    let d = h.state_mut().doc_mut().unwrap();
    let mut objs = vec![];
    let mut add = |kind: ObjKind, at: (f64, f64)| objs.push(Object::new(d.doc.new_id(), kind, Affine::translate(at), Style::filled(Color::BLACK)));
    add(ObjKind::Rect(RectShape { w: 260.0, h: 150.0, radii: [18.0; 4], corner: CornerType::Round }), (60.0, 200.0));
    add(ObjKind::Ellipse(EllipseShape { w: 100.0, h: 100.0, kind: EllipseKind::Ellipse, start: 90.0, end: 90.0, clockwise: false }), (140.0, 225.0));
    add(ObjKind::Polygon(PolygonShape { w: 150.0, h: 150.0, sides: 5, kind: PolygonKind::Star, sharpness: 53.0, nodes: Default::default() }), (350.0, 200.0));
    add(ObjKind::Text(TextObj::paragraph("OPEN", 400.0, 120.0, CharFormat { size: 96.0, ..Default::default() })), (90.0, 70.0));
    d.add_objects("Sign", objs);
    d.selection.clear();
}

/// Opens the dialog on the set-up `m`.
fn send_with(h: &mut H, m: Machine) {
    h.state_mut().settings.cutter.machines = vec![Machine { name: "Cutter".into(), ..m }];
    run_cmd(h, Cmd::SendToCutter);
    settle(h);
}

fn local(l: &std::net::TcpListener) -> Machine {
    Machine { link: Link::Network, host: "127.0.0.1".into(), tcp_port: l.local_addr().unwrap().port(), ..Default::default() }
}

fn send_state<'a>(h: &'a mut H) -> &'a mut crate::dialogs::send_cutter::SendState {
    h.state_mut().dialogs.cutter.send.as_mut().expect("Send to Cutter is open")
}

fn can_click(h: &H, label: &str) -> bool {
    !h.get_by_label(label).accesskit_node().is_disabled()
}

fn said(h: &H) -> String {
    h.state().message.as_ref().map(|m| m.text.clone()).unwrap_or_default()
}

#[test]
fn send_to_cutter_hands_the_job_to_the_machine() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut h = dialog_harness();
    add_selected_rect(&mut h);
    run_cmd(&mut h, Cmd::SendToCutter);
    settle(&mut h);
    // a first cutter is there; it is not said yet where it is
    assert_eq!(h.state().settings.cutter.machines.len(), 1);
    assert!(!can_click(&h, "Send"));
    let mut m = local(&l);
    m.knife.overcut = 2.0 * MM;
    (m.velocity, m.force) = (Some(20), Some(80));
    h.state_mut().settings.cutter.machines[0] = Machine { name: "Plotter".into(), ..m };
    settle(&mut h);
    click_label(&mut h, "Send");
    let mut got = String::new();
    l.accept().unwrap().0.read_to_string(&mut got).unwrap();
    // 2.5 x 1.67 inches from the origin on, and 2 mm past the start
    assert_eq!(got, "IN;\nPA;\nSP1;\nVS20;\nFS80;\nPU0,1693;\nPD2540,1693,2540,0,0,0,0,1693,80,1693;\nPU;\nSP0;\n");
    wait_until(&mut h, |a| a.dialogs.cutter.sending.is_none());
    assert!(!h.state().dialogs.cutter.any_open(), "the dialog closes with its job");
    assert_eq!(said(&h), "Sent to \"Plotter\".");
}

#[test]
fn send_to_cutter_cuts_the_page_the_selection_or_the_contour_lines() {
    let mut h = dialog_harness();
    sign(&mut h);
    let file = temp_file("send_to_cutter", "job.plt");
    // the lines of a job: how often the knife goes down
    let sent = |h: &mut H| {
        give_picked_paths(vec![Some(file.with_extension(""))]);
        click_label(h, "Send");
        wait_until(h, |a| a.dialogs.cutter.sending.is_none());
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        text.matches("PD").count()
    };
    let to_file = Machine { link: Link::File, ..Default::default() };
    send_with(&mut h, to_file.clone());
    // plate, hole, star, O (2), P (2), E, N
    assert_eq!(sent(&mut h), 9);
    assert_eq!(said(&h), format!("Exported {}", file.display()));
    // two objects selected, three copies of them
    let d = h.state_mut().doc_mut().unwrap();
    d.selection = d.page_ref().all_objects().take(2).map(|o| o.id).collect();
    send_with(&mut h, to_file.clone());
    send_state(&mut h).copies = 3;
    h.step();
    assert_eq!(sent(&mut h), 6);
    // the page all the same
    send_with(&mut h, to_file.clone());
    click_label(&mut h, "Current page");
    assert_eq!(sent(&mut h), 9);
    // a line for print-and-cut round the two: it alone is cut from now on
    assert!(!send_open_with_contours(&mut h, &to_file));
    assert!(cutter::create_cut_contour(h.state_mut(), 2.0 * MM, true));
    assert!(send_open_with_contours(&mut h, &to_file));
    assert_eq!(sent(&mut h), 1);
}

/// Whether the cut contour lines can be chosen; then they are.
fn send_open_with_contours(h: &mut H, m: &Machine) -> bool {
    send_with(h, m.clone());
    let can = can_click(h, "Cut contour lines");
    assert_eq!(send_state(h).what == crate::dialogs::send_cutter::What::Contour, can);
    if !can {
        click_button(h, "Close");
    }
    can
}

#[test]
fn a_job_goes_on_without_its_dialog_and_can_be_stopped() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut h = dialog_harness();
    sign(&mut h);
    send_with(&mut h, local(&l));
    send_state(&mut h).copies = 400;
    h.step();
    click_label(&mut h, "Send");
    // the machine is there and takes nothing
    let mut machine = l.accept().unwrap().0;
    settle(&mut h);
    assert!(!can_click(&h, "Send") && can_click(&h, "Stop"));
    click_button(&mut h, "Close");
    assert!(!h.state().dialogs.cutter.any_open() && h.state().dialogs.cutter.sending.is_some());
    h.step();
    assert!(said(&h).ends_with("\"Cutter\"..."), "{}", said(&h));
    #[cfg(windows)]
    {
        let told = session_ends(0).unwrap();
        let job = ["Sending to", "Waiting for"].map(|s| format!("? {s} \"Cutter\"..."));
        assert!(told.starts_with("Save changes to") && job.iter().any(|j| told.ends_with(j)), "signing out waits for both: {told}");
        // in the user's language
        h.state_mut().settings.language = "de-DE".into();
        h.step();
        let told = session_ends(0).unwrap();
        assert!(told.starts_with("Änderungen an") && told.contains(" speichern? ") && !told.contains("Sending") && !told.contains("Waiting"), "{told}");
        h.state_mut().settings.language = "en-US".into();
        h.step();
    }
    // closing the program brings the dialog back instead
    let close = |h: &mut H| {
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        h.step();
        h.output().viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::CancelClose)
    };
    assert!(close(&mut h));
    settle(&mut h);
    assert!(h.state().dialogs.cutter.send.is_some() && !h.state().dialogs.confirm_quit);
    click_label(&mut h, "Stop");
    assert!(!can_click(&h, "Stop"));
    // (the knife is still to be lifted)
    #[cfg(windows)]
    {
        h.state_mut().docs[0].history.mark_saved();
        h.step();
        assert_eq!(session_ends(0).unwrap(), "Stopping...");
    }
    let mut got = vec![];
    machine.read_to_end(&mut got).unwrap();
    drop(machine);
    wait_until(&mut h, |a| a.dialogs.cutter.sending.is_none());
    assert!(got.ends_with(b"PU;SP0;\n"));
    assert_eq!(said(&h), "Stopped sending to \"Cutter\".");
    #[cfg(windows)]
    assert_eq!(session_ends(0), None);
    assert!(h.state().dialogs.cutter.send.is_some() && can_click(&h, "Send"), "ready for the next try");
}

/// No frame is drawn while the window is minimized: then the end of a job is noticed when the window is to be closed.
#[test]
fn a_finished_job_doesnt_keep_a_minimized_window_open() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut h = dialog_harness();
    add_selected_rect(&mut h);
    send_with(&mut h, local(&l));
    h.state_mut().docs[0].history.mark_saved();
    h.get_by_label("Send").click_accesskit();
    h.step();
    l.accept().unwrap().0.read_to_end(&mut vec![]).unwrap();
    let t = std::time::Instant::now();
    #[cfg(windows)]
    while session_ends(0).is_some() {
        assert!(t.elapsed() < std::time::Duration::from_secs(5), "signing out waits for nothing");
        std::thread::sleep(std::time::Duration::from_millis(20));
        super::unsaved_work::minimized(&mut h, Some(true), vec![]);
    }
    assert!(h.state().dialogs.cutter.sending.is_some(), "how it ended is still to be said");
    // (the thread that sent the job may need a moment more)
    while !super::unsaved_work::minimized(&mut h, Some(true), vec![egui::ViewportEvent::Close]).is_empty() {
        assert!(t.elapsed() < std::time::Duration::from_secs(5), "the window stays open");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(said(&h), "Sent to \"Cutter\".");
}

/// A name typed without ".plt" gets it after the system dialog: a file of that name is only
/// replaced after a question.
#[test]
fn a_plotter_file_the_system_did_not_ask_about_is_not_replaced_unasked() {
    let mut h = dialog_harness();
    add_selected_rect(&mut h);
    send_with(&mut h, Machine { link: Link::File, ..Default::default() });
    let file = temp_file("send_to_cutter_replace", "logo.plt");
    std::fs::write(&file, b"another job").unwrap();
    for answer in ["No", "Yes"] {
        give_picked_paths(vec![Some(file.with_extension(""))]);
        click_label(&mut h, "Send");
        settle(&mut h);
        assert!(h.state().dialogs.cutter.sending.is_none() && std::fs::read(&file).unwrap() == b"another job", "{answer}");
        assert!(h.query_by_label_contains("logo.plt already exists.").is_some());
        click_label(&mut h, answer);
        settle(&mut h);
    }
    wait_until(&mut h, |a| a.dialogs.cutter.sending.is_none());
    assert!(std::fs::read_to_string(&file).unwrap().starts_with("IN;"));
    assert!(!h.state().dialogs.cutter.any_open(), "the dialog closes with its job");
}

#[test]
fn an_error_is_shown_and_the_dialog_stays() {
    let mut h = dialog_harness();
    add_selected_rect(&mut h);
    send_with(&mut h, Machine { link: Link::File, ..Default::default() });
    // no name given: nothing is sent
    give_picked_paths(vec![None, Some(temp_file("send_to_cutter_error", "none").join("job.plt"))]);
    click_label(&mut h, "Send");
    assert!(h.state().dialogs.cutter.send.is_some() && h.state().dialogs.cutter.sending.is_none());
    click_label(&mut h, "Send");
    wait_until(&mut h, |a| a.dialogs.cutter.sending.is_none());
    let (title, text) = h.state().dialogs.message_box.clone().expect("the error");
    assert!(title == "Send to Cutter" && text.starts_with("The file could not be written:\n"), "{title}: {text}");
    assert!(h.state().dialogs.cutter.send.is_some());
}

#[test]
fn cutters_are_added_and_deleted() {
    let mut h = dialog_harness();
    send_with(&mut h, Machine { force: Some(80), ..Default::default() });
    let names = |h: &H| h.state().settings.cutter.machines.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    assert!(!can_click(&h, "Delete"), "one is always there");
    click_label(&mut h, "New");
    click_label(&mut h, "New");
    assert_eq!(names(&h), ["Cutter", "Cutter 2", "Cutter 3"]);
    let s = &mut h.state_mut().settings.cutter;
    assert_eq!((s.machine, s.machines[2].force), (2, None));
    s.machine = 1;
    settle(&mut h);
    for (answer, left) in [("No", 3), ("Yes", 2)] {
        click_label(&mut h, "Delete");
        assert!(has_label(&h, "Delete the settings of \"Cutter 2\"?"));
        click_label(&mut h, answer);
        assert_eq!(names(&h).len(), left);
    }
    assert_eq!(names(&h), ["Cutter", "Cutter 3"]);
    // Escape closes the question alone, then the dialog
    click_label(&mut h, "Delete");
    for open in [true, false] {
        h.key_press(egui::Key::Escape);
        settle(&mut h);
        assert_eq!(h.state().dialogs.cutter.send.is_some(), open);
    }
    assert_eq!(names(&h).len(), 2);
}

/// The knife in HPGL Export: the file is the one of before until an option is on.
#[test]
fn hpgl_export_has_the_options_of_the_knife() {
    let mut h = dialog_harness();
    add_selected_rect(&mut h);
    let plt = temp_file("hpgl_knife", "drawing.plt");
    let mut export = |overcut: f64| {
        let t = cutter::Target::new(h.state(), plt.clone(), vec![0], false);
        cutter::start_hpgl(h.state_mut(), t, false);
        let st = h.state_mut().dialogs.cutter.hpgl.as_mut().unwrap();
        st.s.hpgl_fills = vector_io::cutter::FillHandling::FilledAsOutline;
        (st.tab, st.s.hpgl_knife.overcut) = (1, overcut);
        settle(&mut h);
        assert!(has_label(&h, "Overcut:") && has_label(&h, "Blade offset:"));
        click_label(&mut h, "OK");
        std::fs::read_to_string(&plt).unwrap()
    };
    let before = "IN;\nPA;\nSP1;\nPU1016,10160;\nPD3556,10160,3556,8467,1016,8467,1016,10160;\nPU;\nSP0;\n";
    assert_eq!(export(0.0), before);
    assert_eq!(export(1.0 * MM), before.replace("1016,10160;\nPU;", "1016,10160,1056,10160;\nPU;"));
}

/// Pictures of the dialog: its tabs, every connection, a job on its way, and a small window.
#[test]
#[ignore]
fn visual_issue_169_send_to_cutter() {
    for (size, tag) in [(FULL, "full"), (SMALL, "small")] {
        let mut h = sized(size.0, size.1);
        sign(&mut h);
        open_menu(&mut h, "File");
        save(&mut h, &format!("issue_169_{tag}_menu"));
        close_menu(&mut h);
        let mut m = Machine { printer: "Vinyl cutter".into(), ..Default::default() };
        m.knife = vector_io::knife::Knife { offset: 0.4 * MM, overcut: 1.0 * MM, ..m.knife };
        (m.velocity, m.force) = (Some(20), Some(80));
        send_with(&mut h, m);
        save(&mut h, &format!("issue_169_{tag}_job"));
        send_state(&mut h).copies = 3;
        send_state(&mut h).tab = 1;
        settle(&mut h);
        save(&mut h, &format!("issue_169_{tag}_knife"));
        send_state(&mut h).tab = 2;
        for l in Link::ALL {
            let m = &mut h.state_mut().settings.cutter.machines[0];
            (m.link, m.port, m.host) = (*l, "COM3".into(), "192.168.0.20".into());
            m.line.handshake = serial::Handshake::Hardware;
            settle(&mut h);
            save(&mut h, &format!("issue_169_{tag}_{l:?}"));
            assert!(widgets(&h).iter().all(|w| frame_of(&h, "send_to_cutter").contains_rect(w.2)) || tag == "small");
        }
        // a job on its way to a machine that takes nothing
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        h.state_mut().settings.cutter.machines[0] = Machine { name: "Cutter".into(), ..local(&l) };
        send_state(&mut h).copies = 300;
        send_state(&mut h).tab = 0;
        h.step();
        click_button(&mut h, "Send");
        let machine = l.accept().unwrap().0;
        wait_until(&mut h, |a| a.dialogs.cutter.sending.as_ref().unwrap().0.is_waiting());
        save(&mut h, &format!("issue_169_{tag}_waiting"));
        click_button(&mut h, "Close");
        h.step();
        save(&mut h, &format!("issue_169_{tag}_closed"));
        h.state_mut().dialogs.cutter.sending.as_ref().unwrap().0.stop();
        drop(machine);
    }
    let mut h = sized(FULL.0, FULL.1);
    sign(&mut h);
    let t = cutter::Target::new(h.state(), "Drawing.plt".into(), vec![0], false);
    cutter::start_hpgl(h.state_mut(), t, false);
    h.state_mut().dialogs.cutter.hpgl.as_mut().unwrap().tab = 1;
    settle(&mut h);
    save(&mut h, "issue_169_hpgl_knife");
}
