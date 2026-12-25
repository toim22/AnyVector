//! Modal dialogs: Options, New Document, Export, Print, Document Properties, Script Editor,
//! About, Palette Editor, page dialogs, confirmations and the Bitmaps menu (PowerTRACE).

pub mod bitmaps;
pub mod cdr_note;
pub mod forms;
pub mod layout;
pub mod linestyle;
pub mod clipboard;
pub mod colormgmt;
pub mod cutter;
pub mod divide;
pub mod docprops;
pub mod export;
pub mod frame;
pub mod merge;
pub mod new_doc;
pub mod objdata;
pub mod outlinepen;
pub mod object;
pub mod palette;
pub mod options;
pub mod pdf_import;
pub mod print;
pub mod save_options;
#[cfg(any(not(windows), test))]
pub mod sane;
#[cfg(not(windows))]
pub mod scan;
pub mod send_cutter;
pub mod symmetry;
pub mod table;
pub mod text;
pub mod workspace;

use crate::app::AnyVectorApp;
use crate::theme;
use egui::{pos2, vec2, Color32, Frame, Id, Rect, Sense, Stroke, Ui, Vec2};

pub use export::ExportState;
pub use frame::{footer, footer_ui};
pub use forms::ScriptEditorState;
pub use print::PrintState;
pub use new_doc::NewDocState;
pub use options::OptionsState;

/// A question that something waits for: what Yes does.
pub struct Waiting {
    title: &'static str,
    lines: Vec<String>,
    go: Box<dyn FnOnce(&mut AnyVectorApp)>,
}

/// Asks `text` and does `go` after a Yes.
pub fn ask_first(app: &mut AnyVectorApp, title: &'static str, text: String, go: impl FnOnce(&mut AnyVectorApp) + 'static) {
    app.dialogs.waiting = Some(Waiting { title, lines: vec![text], go: Box::new(go) });
}

/// Does `go`, which writes `files`, at once when none of them is there yet, else after a Yes. The system's dialog has
/// asked about the file `asked` already.
pub fn before_replacing(app: &mut AnyVectorApp, title: &'static str, files: &[std::path::PathBuf], asked: Option<&std::path::Path>, go: impl FnOnce(&mut AnyVectorApp) + 'static) {
    const SHOWN: usize = 6;
    let there: Vec<_> = files.iter().filter(|p| Some(p.as_path()) != asked && p.exists()).collect();
    if there.is_empty() {
        return go(app);
    }
    let name = |p: &std::path::Path| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut lines: Vec<String> = there.iter().take(SHOWN).map(|p| format!("{} already exists.", name(p))).collect();
    if there.len() > SHOWN {
        lines.push(format!("... (+{})", there.len() - SHOWN));
    }
    lines.push("Do you want to replace it?".into());
    app.dialogs.waiting = Some(Waiting { title, lines, go: Box::new(go) });
}

fn waiting(app: &mut AnyVectorApp, ctx: &egui::Context) {
    let Some(q) = &app.dialogs.waiting else { return };
    if let Some(yes) = question(ctx, "waiting", q.title, &q.lines.join("\n"), 130.0 + 20.0 * (q.lines.len() - 1) as f32) {
        let q = app.dialogs.waiting.take();
        if let Some(q) = q.filter(|_| yes) {
            (q.go)(app);
        }
    }
}

/// "Save changes to ...?" with Yes, No and Cancel. `None` while it is open.
pub fn save_question(ctx: &egui::Context, id: &str, name: &str) -> Option<Choice> {
    let mut choice = None;
    let ((), dismissed) = window(ctx, id, vector_core::APP_NAME, vec2(420.0, 150.0), |ui| {
        ui.add_space(14.0);
        ui.label(format!("Save changes to {name}?"));
        footer(ui, 24.0, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (text, c) in [("Cancel", Choice::Cancel), ("No", Choice::No)] {
                    if button(ui, text, true) {
                        choice = Some(c);
                    }
                }
                if ok_button(ui, "Yes", true) {
                    choice = Some(Choice::Yes);
                }
            });
        });
    });
    choice.or(dismissed.then_some(Choice::Cancel))
}

/// What the user chose in a confirmation box.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Yes,
    No,
    Cancel,
}

#[derive(Default)]
pub struct Dialogs {
    pub confirm_quit: bool,
    /// Properties ▸ Outline ▸ Edit Line Style.
    pub line_style: Option<linestyle::LineStyleState>,
    /// Outline Pen (F12).
    pub outline_pen: Option<outlinepen::OutlinePenState>,
    /// Shape tool ▸ Align Nodes: horizontally, vertically, control points.
    pub node_align: Option<[bool; 3]>,
    pub options: OptionsState,
    pub new_doc: Option<NewDocState>,
    pub export: Option<ExportState>,
    pub print: Option<PrintState>,
    pub doc_props: bool,
    /// What is typed in Document Properties, and the drawing (its window's uid) it is about.
    pub doc_props_info: Option<(u64, vector_core::document::DocInfo)>,
    /// An export that would replace files, or a script to run, waits for an answer.
    pub waiting: Option<Waiting>,
    /// A window of the updates is open.
    pub updates: bool,
    /// Tools ▸ Color Management.
    pub color_mgmt: Option<colormgmt::CmState>,
    pub script_editor: Option<ScriptEditorState>,
    /// Object Data docker: the spreadsheet (Object Data Manager), its levels, and the field editor.
    pub object_data_manager: bool,
    pub data_levels: usize,
    pub data_field_editor: Option<objdata::FieldEditorState>,
    pub about: bool,
    /// Window ▸ Color Palettes ▸ Palette Editor (and its Select Color).
    pub palette_editor: Option<palette::EditorState>,
    /// Rename page: (page index, edited name).
    pub rename_page: Option<(usize, String)>,
    /// Go to page: edited 1-based page number.
    pub goto_page: Option<usize>,
    /// Confirm closing a modified document (doc index).
    pub confirm_close: Option<usize>,
    /// File ▸ Save As on Linux: the drawing options after the system save dialog.
    pub save_options: Option<save_options::SaveOptionsState>,
    /// After a save as `.cdr`: CorelDRAW does not open it, a CMX copy does.
    pub cdr_note: Option<cdr_note::CdrNote>,
    /// A save waits: it would replace a file that CorelDRAW wrote.
    pub replace_original: Option<cdr_note::ReplaceOriginal>,
    /// The Bitmaps menu dialogs.
    pub bm: bitmaps::BitmapDialogs,
    /// Window ▸ Workspace: New, Delete, Import and Export.
    pub ws: workspace::WorkspaceDialogs,
    /// Simple message box (title, text).
    pub message_box: Option<(String, String)>,
    /// Layout ▸ Insert Page, Duplicate Page and Delete Page.
    pub insert_page: Option<layout::InsertPageState>,
    pub duplicate_page: Option<layout::DuplicatePageState>,
    pub delete_page: Option<layout::DeletePageState>,
    /// Docs still waiting for a decision while closing all / quitting.
    pub close_queue: Vec<usize>,
    pub bug_report: Option<crate::bugreport::BugReportState>,
    /// Help ▸ Submit Ideas and Feedback.
    pub feedback: Option<crate::bugreport::BugReportState>,
    /// Ask for the user interface language at start-up (Options ▸ Global ▸ General).
    pub ask_language: bool,
    /// Help > About > System Info...
    pub system_info: Option<crate::about::SystemInfoState>,
    /// Help > About > Legal Notices...
    pub legal_notices: bool,
    /// File > Print Merge (the data source editor).
    pub merge: Option<merge::MergeState>,
    /// Publish to PDF / PDF Settings.
    pub pdf: Option<export::PdfState>,
    /// SVG Export options.
    pub svg: Option<export::SvgState>,
    /// File > Open / Import of a PDF: Import PDF.
    pub pdf_import: Option<pdf_import::PdfImportState>,
    /// The files being opened.
    pub opening: crate::opening::Opening,
    /// Export to <bitmap>, Export For Office / Web / WordPress.
    pub bitmap: Option<export::BitmapState>,
    pub paste_special: Option<clipboard::PasteSpecialState>,
    pub copy_props: Option<clipboard::CopyPropsState>,
    /// Layout ▸ Page Number Settings.
    pub page_numbers: Option<layout::PageNumberState>,
    /// Layout ▸ Border and Grommet.
    pub border_grommet: Option<layout::BorderGrommetState>,
    /// The Table menu dialogs.
    pub table: Option<table::TableDialog>,
    /// Object ▸ Divide Rectangle.
    pub divide: Option<divide::DivideState>,
    /// Object ▸ Create ▸ Arrowhead.
    pub arrowhead: Option<object::ArrowheadState>,
    /// Object ▸ Create ▸ Pattern Fill.
    pub pattern: Option<object::PatternState>,
    /// Object ▸ Insert ▸ Barcode.
    pub barcode: Option<object::BarcodeState>,
    /// Object ▸ Insert ▸ Object.
    pub insert_object: Option<symmetry::InsertObject>,
    /// A file that a drawing brought along, and the inserted object it belongs to: it can hold a program.
    pub open_file: Option<(std::path::PathBuf, Option<(u64, vector_core::ObjId)>)>,
    /// The Text menu dialogs.
    pub tabs: Option<text::TabsState>,
    pub columns: Option<text::ColumnsState>,
    pub bullets: Option<text::BulletsState>,
    pub drop_cap: Option<text::DropCapState>,
    pub text_stats: Option<text::StatsState>,
    pub hyphens: Option<text::HyphensState>,
    pub writing: Option<text::WritingState>,
    pub text_lang: Option<text::LanguageState>,
    /// Change Case: the chosen row.
    pub change_case: Option<usize>,
    pub encode: Option<text::EncodeState>,
    pub edit_text: Option<text::EditTextState>,
    /// HPGL Export, DXF Export, Create Cut Contour and Send to Cutter.
    pub cutter: cutter::CutterDialogs,
    /// File ▸ Acquire Image through SANE (Windows uses WIA's own dialogs).
    #[cfg(not(windows))]
    pub scan: Option<scan::ScanState>,
}

impl Dialogs {
    pub fn any_modal_open(&self) -> bool {
        #[cfg(not(windows))]
        let scan = self.scan.is_some();
        #[cfg(windows)]
        let scan = false;
        scan || self.confirm_quit
            || self.options.open
            || self.new_doc.is_some()
            || self.export.is_some()
            || self.print.is_some()
            || self.doc_props
            || self.waiting.is_some()
            || self.updates
            || self.object_data_manager
            || self.ask_language
            || self.color_mgmt.is_some()
            || self.script_editor.is_some()
            || self.about
            || self.palette_editor.as_ref().is_some_and(|e| !e.sampling())
            || self.rename_page.is_some()
            || self.goto_page.is_some()
            || self.confirm_close.is_some()
            || self.save_options.is_some()
            || self.cdr_note.is_some()
            || self.replace_original.is_some()
            || self.open_file.is_some()
            || self.insert_object.is_some()
            || self.node_align.is_some()
            || self.data_field_editor.is_some()
            || self.bm.any_open()
            || self.message_box.is_some()
            || self.insert_page.is_some()
            || self.duplicate_page.is_some()
            || self.delete_page.is_some()
            || self.bug_report.is_some()
            || self.feedback.is_some()
            || self.system_info.is_some()
            || self.legal_notices
            || self.merge.is_some()
            || self.pdf.is_some()
            || self.svg.is_some()
            || self.pdf_import.is_some()
            || self.opening.busy()
            || self.bitmap.is_some()
            || self.paste_special.is_some()
            || self.copy_props.is_some()
            || self.page_numbers.is_some()
            || self.border_grommet.is_some()
            || self.table.is_some()
            || self.divide.is_some()
            || self.arrowhead.is_some()
            || self.line_style.is_some()
            || self.outline_pen.is_some()
            || self.pattern.is_some()
            || self.barcode.is_some()
            || self.tabs.is_some()
            || self.columns.is_some()
            || self.bullets.is_some()
            || self.drop_cap.is_some()
            || self.text_stats.is_some()
            || self.hyphens.is_some()
            || self.writing.is_some()
            || self.text_lang.is_some()
            || self.change_case.is_some()
            || self.encode.is_some()
            || self.edit_text.is_some()
            || self.ws.any_open()
            || self.cutter.any_open()
    }
}

/// Show all open dialogs.
pub fn show(app: &mut AnyVectorApp, ctx: &egui::Context) {
    crate::ai::quick_dialog(app, ctx);
    crate::updater::dialogs(app, ctx);
    if app.dialogs.options.open || app.dialogs.options.page.is_some() {
        options::show(app, ctx);
    }
    forms::show_all(app, ctx);
    bitmaps::show(app, ctx);
    workspace::show(app, ctx);
    palette::show(app, ctx);
    if app.dialogs.feedback.is_some() {
        crate::bugreport::dialog(app, ctx, true);
    }
    if app.dialogs.ask_language {
        ask_language(app, ctx);
    }
    if app.dialogs.bug_report.is_some() {
        crate::bugreport::dialog(app, ctx, false);
    }
    if app.dialogs.about {
        crate::about::about(app, ctx);
    }
    if app.dialogs.system_info.is_some() {
        crate::about::system_info(app, ctx);
    }
    if app.dialogs.legal_notices {
        crate::about::legal_notices(app, ctx);
    }
    if app.dialogs.merge.is_some() {
        merge::show(app, ctx);
    }
    if app.dialogs.color_mgmt.is_some() {
        colormgmt::show(app, ctx);
    }
    if app.dialogs.export.is_some() {
        export::show_export(app, ctx);
    }
    if app.dialogs.pdf.is_some() {
        export::show_pdf(app, ctx);
    }
    if app.dialogs.svg.is_some() {
        export::show_svg(app, ctx);
    }
    if app.dialogs.pdf_import.is_some() {
        pdf_import::show(app, ctx);
    }
    crate::opening::show(app, ctx);
    #[cfg(not(windows))]
    if app.dialogs.scan.is_some() {
        scan::show(app, ctx);
    }
    if app.dialogs.bitmap.is_some() {
        export::show_bitmap(app, ctx);
    }
    cutter::show(app, ctx);
    if app.dialogs.paste_special.is_some() {
        clipboard::paste_special(app, ctx);
    }
    if app.dialogs.page_numbers.is_some() {
        layout::page_number_settings(app, ctx);
    }
    if app.dialogs.border_grommet.is_some() {
        layout::border_grommet(app, ctx);
    }
    if app.dialogs.table.is_some() {
        table::show(app, ctx);
    }
    if app.dialogs.divide.is_some() {
        divide::show(app, ctx);
    }
    if app.dialogs.copy_props.is_some() {
        clipboard::copy_properties(app, ctx);
    }
    if app.dialogs.arrowhead.is_some() {
        object::arrowhead(app, ctx);
    }
    if app.dialogs.line_style.is_some() {
        linestyle::show(app, ctx);
    }
    if app.dialogs.outline_pen.is_some() {
        outlinepen::show(app, ctx);
    }
    if app.dialogs.pattern.is_some() {
        object::pattern(app, ctx);
    }
    if app.dialogs.barcode.is_some() {
        object::barcode(app, ctx);
    }
    if app.dialogs.insert_object.is_some() {
        symmetry::insert_object_dialog(app, ctx);
    }
    crate::outside::question(app, ctx);
    symmetry::floating_bars(app, ctx);
    crate::powerclip::floating_toolbar(app, ctx);
    text::tabs(app, ctx);
    text::columns(app, ctx);
    text::bullets(app, ctx);
    text::drop_cap(app, ctx);
    text::text_stats(app, ctx);
    text::hyphens(app, ctx);
    text::writing_tools(app, ctx);
    text::language(app, ctx);
    text::change_case(app, ctx);
    text::encode(app, ctx);
    text::edit_text(app, ctx);
    // over the export dialog it belongs to
    waiting(app, ctx);
}

/// A dialog window in the application style: dark frame, title text at the top left and a
/// close ✕ at the top right, modal. It opens centered over the main window and moves by
/// dragging its title bar (issue 82); it keeps its place for the rest of the session. The
/// frame keeps its size whatever the body does, and never exceeds the main window (see `frame`).
/// Returns the body's result and whether the dialog was dismissed (✕ or Escape).
pub fn window<R>(ctx: &egui::Context, id: &str, title: &str, size: Vec2, body: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let mut dismissed = false;
    let modal_id = Id::unique(("dlg", id));
    let off_id = Id::unique(("dlg_offset", id));
    let shown = frame::shown_size(ctx, size);
    let offset = dialog_offset(ctx, id, shown);
    let list_open = egui::Popup::is_any_open(ctx);
    let resp = egui::Modal::new(modal_id)
        .area(egui::Modal::default_area(modal_id).anchor(egui::Align2::CENTER_CENTER, offset))
        .backdrop_color(Color32::from_black_alpha(70))
        .frame(Frame::new().fill(theme::BG()).stroke(Stroke::new(1.0, theme::gray(0x48))).corner_radius(4.0).inner_margin(0.0))
        .show(ctx, |ui| {
            let (full, _) = ui.allocate_exact_size(shown, Sense::hover());
            let title_rect = Rect::from_min_size(full.min, vec2(shown.x, 32.0));
            // the title bar moves the dialog (the ✕ below takes its own clicks)
            let drag = ui.interact(title_rect, Id::unique(("dlg_title", id)), Sense::drag());
            if drag.dragged() {
                let moved = offset + drag.drag_delta();
                ui.ctx().data_mut(|d| d.insert_temp(off_id, moved));
                ui.ctx().request_repaint();
            }
            let p = ui.painter();
            p.text(pos2(title_rect.left() + 11.0, title_rect.center().y), egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(13.0), theme::TEXT());
            let close = Rect::from_center_size(pos2(title_rect.right() - 22.0, title_rect.center().y), vec2(30.0, 26.0));
            let cr = ui.interact(close, Id::unique(("dlg_close", id)), Sense::click());
            if cr.hovered() {
                ui.painter().rect_filled(close, 2.0, Color32::from_rgb(0xc4, 0x2b, 0x1c));
            }
            let c = close.center();
            let s = 6.0;
            let st = Stroke::new(1.2, theme::TEXT());
            ui.painter().line_segment([pos2(c.x - s, c.y - s), pos2(c.x + s, c.y + s)], st);
            ui.painter().line_segment([pos2(c.x - s, c.y + s), pos2(c.x + s, c.y - s)], st);
            if cr.clicked() {
                dismissed = true;
            }
            let body_rect = Rect::from_min_max(pos2(full.left() + 10.0, title_rect.bottom()), pos2(full.right() - 10.0, full.bottom() - 9.0));
            frame::body(ui, modal_id, body_rect, size - vec2(20.0, 41.0), body)
        });
    // (an open list has closed on this Escape by now: it was for the list alone)
    if has_keys(ctx, id) && ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !list_open && !egui::Popup::is_any_open(ctx) {
        dismissed = true;
    }
    (resp.inner, dismissed)
}

/// Are the keys for the dialog `id`? Only for the one on top, and not yet when it opens: the Enter that opened it
/// doesn't answer it.
fn has_keys(ctx: &egui::Context, id: &str) -> bool {
    ctx.memory(|m| m.top_modal_layer()) == Some(egui::Modal::default_area(Id::unique(("dlg", id))).layer())
}

/// How far from the screen center a dialog shown at `shown` is.
fn dialog_offset(ctx: &egui::Context, id: &str, shown: Vec2) -> Vec2 {
    let moved = ctx.data(|d| d.get_temp::<Vec2>(Id::unique(("dlg_offset", id)))).unwrap_or(Vec2::ZERO);
    clamp_dialog_offset(moved, shown, ctx.content_rect().size())
}

/// Where the dialog `id`, made for `size`, is on the screen.
pub fn dialog_rect(ctx: &egui::Context, id: &str, size: Vec2) -> Rect {
    let shown = frame::shown_size(ctx, size);
    Rect::from_center_size(ctx.content_rect().center() + dialog_offset(ctx, id, shown), shown)
}

/// Keeps a moved dialog's title bar on the screen: `offset` is from the screen center.
fn clamp_dialog_offset(offset: Vec2, size: Vec2, screen: Vec2) -> Vec2 {
    // at least this much of the title bar stays reachable at the left and right
    let keep = 80.0_f32.min(size.x);
    let max_x = ((screen.x + size.x) / 2.0 - keep).max(0.0);
    // the title bar never goes above the top or below the bottom
    let max_up = ((screen.y - size.y) / 2.0).max(0.0);
    let max_down = ((screen.y + size.y) / 2.0 - 32.0).max(0.0);
    vec2(offset.x.clamp(-max_x, max_x), offset.y.clamp(-max_up, max_down))
}

/// The blue default button (OK) used at the bottom right of dialogs.
pub fn ok_button(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    let r = ui.add_enabled(enabled, egui::Button::new(egui::RichText::new(text).color(Color32::WHITE)).fill(theme::PRIMARY()).min_size(vec2(80.0, 24.0)));
    r.clicked()
}

/// A normal dialog button (Cancel, Browse..., etc.).
pub fn button(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, egui::Button::new(text).min_size(vec2(75.0, 24.0))).clicked()
}

/// A question with Yes and No, where No is the default (Enter, Escape and ✕), as in the Windows Save dialog. `None`
/// while it is open.
pub fn question(ctx: &egui::Context, id: &str, title: &str, text: &str, height: f32) -> Option<bool> {
    let enter = has_keys(ctx, id) && ctx.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.is_none()) && ctx.memory(|m| m.focused().is_none());
    let mut choice = None;
    let ((), dismissed) = window(ctx, id, title, vec2(420.0, height), |ui| {
        ui.add_space(14.0);
        ui.label(text);
        footer(ui, 24.0, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ok_button(ui, "No", true) {
                    choice = Some(false);
                }
                if button(ui, "Yes", true) {
                    choice = Some(true);
                }
            });
        });
    });
    choice.or((dismissed || enter).then_some(false))
}

/// Bottom button row: `?` at the left; returns (ok, cancel) clicks for OK/Cancel at the right.
pub fn ok_cancel_row(ui: &mut Ui, ok_text: &str, ok_enabled: bool) -> (bool, bool) {
    ok_cancel_at_bottom(ui, ok_text, ok_enabled, true)
}

/// Bottom button row with OK and Cancel at the right only (dialogs without a Help button).
pub fn ok_cancel_plain(ui: &mut Ui, ok_enabled: bool) -> (bool, bool) {
    ok_cancel_at_bottom(ui, "OK", ok_enabled, false)
}

fn ok_cancel_at_bottom(ui: &mut Ui, ok_text: &str, ok_enabled: bool, help: bool) -> (bool, bool) {
    let mut ok = false;
    let mut cancel = false;
    footer(ui, 24.0, |ui| {
        ui.horizontal(|ui| {
            if help {
                help_button(ui);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = button(ui, "Cancel", true);
                ui.add_space(4.0);
                ok = ok_button(ui, ok_text, ok_enabled);
            });
        });
    });
    (ok, cancel)
}

/// The "?" of the dialogs: opens the user guide.
pub fn help_button(ui: &mut Ui) -> egui::Response {
    let r = ui.add(egui::Button::new("?").min_size(vec2(24.0, 24.0))).on_hover_text("Help");
    helps(&r);
    r
}

/// The user guide when `r` is clicked.
pub fn helps(r: &egui::Response) {
    if r.clicked() {
        let _ = crate::help::open(crate::help::Page::UserGuide);
    }
}

/// Horizontal separator line spanning the available width.
pub fn separator(ui: &mut Ui) {
    ui.add_space(10.0);
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, theme::SEP()));
    ui.add_space(10.0);
}

/// Bold section heading.
pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(egui::RichText::new(text).strong().color(theme::TEXT()).size(13.0));
    ui.add_space(6.0);
}

/// Dimmed explanatory text.
pub fn note(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).color(theme::TEXT_DIM()).size(12.0));
}

/// A row of tabs across the top of a dialog page; returns true when the tab changed.
pub fn tabs(ui: &mut Ui, current: &mut usize, names: &[String]) -> bool {
    let mut changed = false;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let font = egui::FontId::proportional(12.5);
    let mut x = row.left();
    for (i, n) in names.iter().enumerate() {
        let w = ui.painter().layout_no_wrap(n.clone(), font.clone(), theme::TEXT()).size().x + 22.0;
        let r = Rect::from_min_size(pos2(x, row.top()), vec2(w, 28.0));
        let resp = ui.interact(r, ui.scope_id().with(("tab", i)), Sense::click());
        let on = *current == i;
        if on {
            ui.painter().rect_filled(r, 0.0, theme::FIELD());
            ui.painter().hline(r.x_range(), r.bottom() - 1.0, Stroke::new(2.0, theme::ACCENT()));
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 0.0, theme::HOVER());
        }
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, n, font.clone(), if on { theme::TEXT() } else { theme::TEXT_DIM() });
        if resp.clicked() && !on {
            *current = i;
            changed = true;
        }
        x += w;
    }
    ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, theme::SEP()));
    ui.add_space(8.0);
    changed
}

/// A titled group box (the title on its top edge), as in the reference dialogs.
pub fn group<R>(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(6.0);
    let r = Frame::new().stroke(Stroke::new(1.0, theme::SEP())).corner_radius(3.0).inner_margin(egui::Margin { left: 10, right: 10, top: 12, bottom: 8 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui)
    });
    let at = r.response.rect.left_top() + vec2(10.0, 0.0);
    let galley = ui.painter().layout_no_wrap(title.to_string(), egui::FontId::proportional(12.0), theme::TEXT());
    let bg = Rect::from_min_size(at - vec2(3.0, galley.size().y / 2.0), galley.size() + vec2(6.0, 0.0));
    ui.painter().rect_filled(bg, 0.0, theme::BG());
    ui.painter().galley(at - vec2(0.0, galley.size().y / 2.0), galley, theme::TEXT());
    r.inner
}

/// A label of fixed width followed by the widgets `body` adds, on one row.
pub fn row<R>(ui: &mut Ui, label: &str, w: f32, body: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.add_sized(vec2(w, 22.0), egui::Label::new(label).halign(egui::Align::Min));
        body(ui)
    })
    .inner
}

/// A combo box over a list of names; returns true when the choice changed.
pub fn combo(ui: &mut Ui, id: &str, current: &mut usize, names: &[&str], width: f32) -> bool {
    let mut changed = false;
    let sel = names.get(*current).copied().unwrap_or("");
    egui::ComboBox::from_id_salt(id).selected_text(sel).width(width).show_ui(ui, |ui| {
        for (i, n) in names.iter().enumerate() {
            if ui.selectable_label(*current == i, *n).clicked() && *current != i {
                *current = i;
                changed = true;
            }
        }
    });
    changed
}

/// "Ask me the next time the application starts": the user interface language, before work begins.
fn ask_language(app: &mut AnyVectorApp, ctx: &egui::Context) {
    let mut done = false;
    let ((), dismissed) = window(ctx, "ask_language", "User interface language", vec2(400.0, 290.0), |ui| {
        ui.add_space(10.0);
        ui.label("Choose the language of the user interface:");
        ui.add_space(6.0);
        let cur = crate::i18n::Lang::resolve(&app.settings.language);
        // two columns: English and the first half, then the rest
        let all = crate::i18n::Lang::ALL;
        let half = all.len().div_ceil(2);
        ui.columns(2, |cols| {
            for (i, l) in all.into_iter().enumerate() {
                if cols[i / half].radio(cur == l, l.native_name()).clicked() {
                    app.settings.language = l.code().into();
                }
            }
        });
        footer(ui, 29.0, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ok_button(ui, "OK", true) {
                    done = true;
                }
            });
        });
    });
    if done || dismissed {
        app.dialogs.ask_language = false;
        app.settings.ui_language_ask = false;
        app.settings.save();
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;

    #[test]
    fn a_moved_dialog_keeps_its_title_bar_on_the_screen() {
        let size = vec2(400.0, 300.0);
        let screen = vec2(1600.0, 900.0);
        // a small move stays as it is
        assert_eq!(clamp_dialog_offset(vec2(-250.0, 120.0), size, screen), vec2(-250.0, 120.0));
        // far off to the right: 80 px of the title bar stay on the screen
        let o = clamp_dialog_offset(vec2(5000.0, 0.0), size, screen);
        assert_eq!(800.0 + o.x - 200.0, 1600.0 - 80.0);
        // never above the top
        let o = clamp_dialog_offset(vec2(0.0, -5000.0), size, screen);
        assert_eq!(450.0 + o.y - 150.0, 0.0);
        // and the title bar stays above the bottom
        let o = clamp_dialog_offset(vec2(0.0, 5000.0), size, screen);
        assert_eq!(450.0 + o.y - 150.0, 900.0 - 32.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;

    #[derive(Default)]
    struct Asked {
        open: bool,
        answers: Vec<bool>,
        dismissed: bool,
    }

    /// The keys are for the dialog on top, and the Enter that opens a question doesn't answer it.
    #[test]
    fn keys_go_to_the_dialog_on_top() {
        let mut h = Harness::builder().with_size(vec2(800.0, 600.0)).build_ui_state(
            |ui, s: &mut Asked| {
                let ctx = ui.ctx().clone();
                s.dismissed |= window(&ctx, "keys_below", "Below", vec2(400.0, 300.0), |_| ()).1;
                s.open |= s.answers.is_empty() && ctx.input(|i| i.key_pressed(egui::Key::Enter));
                if s.open {
                    if let Some(yes) = question(&ctx, "keys_on_top", "On top", "Sure?", 150.0) {
                        s.open = false;
                        s.answers.push(yes);
                    }
                }
            },
            Asked::default(),
        );
        let mut press = |key| {
            h.key_press(key);
            h.run_steps(3);
            (h.state().open, h.state().answers.len(), h.state().dismissed)
        };
        assert_eq!(press(egui::Key::Enter), (true, 0, false));
        assert_eq!(press(egui::Key::Escape), (false, 1, false));
        assert_eq!(press(egui::Key::Escape), (false, 1, true));
        assert_eq!(h.state().answers, [false]);
    }
}
