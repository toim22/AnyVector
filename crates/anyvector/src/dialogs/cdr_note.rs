//! What AnyVector says about its `.cdr` files and CorelDRAW (#197). After a drawing is saved in one: that CorelDRAW does
//! not open it, with a CMX copy for CorelDRAW one click away. Before a file that CorelDRAW wrote is replaced: what that
//! means, and whether to do it.

use super::{button, ok_button, question, window};
use crate::app::AnyVectorApp;
use crate::commands::Cmd;
use crate::exec::{AfterSave, SaveOutcome};
use crate::save_dialog::SaveResult;
use egui::{vec2, RichText};
use std::path::{Path, PathBuf};
use vector_core::Document;

/// What the file is.
pub const OWN_FORMAT: &str = "AnyVector saves drawings in its own .cdr format, which CorelDRAW cannot open.";
/// How to get a file CorelDRAW opens: after saving, and before sending.
pub const SAVE_CMX: &str = "For CorelDRAW, save a CMX copy next to the drawing.";
pub const SEND_CMX: &str = "If the drawing is for someone who uses CorelDRAW, send a CMX copy.";
/// What is in the copy (see `cmx_export`; the differences of each drawing are listed once it is written).
pub const IN_THE_COPY: &str = "The copy has every page with its shapes, colors and outlines. Text becomes curves; bitmaps and transparency are left out.";

/// The note after a drawing is saved as AnyVector's `.cdr`.
#[derive(Default)]
pub struct CdrNote {
    /// What was saved, and the drawing in it: its tab may be closed before the note is answered.
    pub saved: Vec<(PathBuf, Document)>,
    /// Send To ▸ Mail: asked before the file goes, so that the copy can go instead.
    mail: bool,
    /// "Don't show this again" is ticked.
    dont_show: bool,
    /// The copies of `saved` are being written, one a frame, as each may ask before it replaces a file.
    copying: bool,
    /// What the copies could not hold.
    report: Vec<String>,
}

impl CdrNote {
    /// The note before Send To ▸ Mail.
    pub fn before_mail() -> Self {
        Self { mail: true, ..Default::default() }
    }
}

/// A save that would replace a file that CorelDRAW wrote, waiting for the answer.
pub enum ReplaceOriginal {
    /// File ▸ Save or Save As of the document with this `uid`, as the Save dialog returned it.
    Save { doc: u64, result: SaveResult, then: AfterSave },
    /// File ▸ Save as Template.
    Template(PathBuf),
}

impl ReplaceOriginal {
    fn path(&self) -> &Path {
        match self {
            ReplaceOriginal::Save { result, .. } => &result.path,
            ReplaceOriginal::Template(p) => p,
        }
    }
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

pub fn show(app: &mut AnyVectorApp, ctx: &egui::Context) {
    if let Some(q) = &app.dialogs.replace_original {
        let version = match q {
            ReplaceOriginal::Save { result, .. } => Some(result.version),
            ReplaceOriginal::Template(_) => app.active.filter(|&i| i < app.docs.len()).map(|i| app.version_index(i)),
        };
        // the drawing's own file, that CorelDRAW has saved since
        let own = matches!(q, ReplaceOriginal::Save { doc, result, .. } if app.docs.iter().any(|d| d.uid == *doc && d.path.as_ref() == Some(&result.path)));
        let for_coreldraw = version == Some(crate::settings::CORELDRAW_VERSION);
        let text = if own {
            let then = if for_coreldraw { "" } else { "CorelDRAW will not open the new file.\n" };
            format!("CorelDRAW has saved {} since it was opened here. If AnyVector replaces it, what CorelDRAW saved is lost.\n{then}Do you want to replace it?", name(q.path()))
        } else if for_coreldraw {
            format!("{} was saved by CorelDRAW. If AnyVector replaces it, CorelDRAW finds its text as curves and its effects as bitmaps, and what AnyVector does not know of it is lost.\nDo you want to replace it?", name(q.path()))
        } else {
            format!("{} was saved by CorelDRAW. If AnyVector replaces it, CorelDRAW can no longer open it.\nDo you want to replace it?", name(q.path()))
        };
        if let Some(yes) = question(ctx, "replace_original", "Save Drawing", &text, 200.0) {
            answer(app, yes);
        }
        return;
    }
    // one note for all that was saved: it waits for the drawings still being asked about
    let d = &app.dialogs;
    if d.confirm_close.is_some() || d.confirm_quit || d.save_options.is_some() || d.message_box.is_some() {
        return;
    }
    let Some(mut st) = app.dialogs.cdr_note.take() else { return };
    if st.copying || note(app, ctx, &mut st) {
        copy_next(app, ctx, &mut st);
        if st.saved.is_empty() {
            if !st.report.is_empty() {
                app.dialogs.message_box = Some(("Save".into(), st.report.join("\n\n")));
            }
            return;
        }
    }
    if !st.saved.is_empty() || st.mail {
        app.dialogs.cdr_note = Some(st);
    }
}

/// The note itself. True when CMX copies of `st.saved` are to be written; answered in any other way, it empties `st`.
fn note(app: &mut AnyVectorApp, ctx: &egui::Context, st: &mut CdrNote) -> bool {
    let (mut copy, mut drawing, mut close) = (false, false, false);
    let names: Vec<String> = st.saved.iter().map(|(p, _)| name(p)).collect();
    // a line for each further name; a longer list scrolls
    let more = 20.0 * names.len().clamp(1, 6) as f32 - 20.0;
    let ((), dismissed) = window(ctx, "cdr_note", if st.mail { "Send To Mail" } else { "Save Drawing" }, vec2(480.0, 268.0 + more), |ui| {
        ui.add_space(8.0);
        egui::ScrollArea::vertical().max_height(154.0 + more).show(ui, |ui| {
            for n in &names {
                ui.label(RichText::new(n).strong());
            }
            ui.add_space(4.0);
            ui.label(OWN_FORMAT);
            ui.add_space(6.0);
            ui.label(if st.mail { SEND_CMX } else { SAVE_CMX });
            ui.label(IN_THE_COPY);
        });
        super::footer(ui, 54.0, |ui| {
            ui.checkbox(&mut st.dont_show, "Don't show this again");
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = button(ui, if st.mail { "Cancel" } else { "Close" }, true);
                ui.add_space(4.0);
                if st.mail {
                    drawing = button(ui, "Send Drawing", true);
                    ui.add_space(4.0);
                }
                copy = ok_button(ui, if st.mail { "Send CMX Copy" } else { "Save CMX Copy" }, true);
            });
        });
    });
    if !(copy || drawing || close || dismissed) {
        return false;
    }
    if st.dont_show {
        app.set_cdr_note(false);
    }
    if st.mail {
        st.mail = false;
        if copy || drawing {
            app.send_to_mail(copy);
        }
        return false;
    }
    st.copying = copy;
    if !copy {
        st.saved.clear();
    }
    copy
}

/// Writes the CMX copy of the first drawing in `st.saved`, next to its file, and takes it off the list.
fn copy_next(app: &mut AnyVectorApp, ctx: &egui::Context, st: &mut CdrNote) {
    let Some(path) = st.saved.first().map(|(p, _)| p.with_extension("cmx")) else { return };
    let write = if path.exists() {
        let text = format!("{} already exists.\nDo you want to replace it?", name(&path));
        let Some(yes) = question(ctx, "cdr_note_replace", "Save Drawing", &text, 150.0) else { return };
        yes
    } else {
        true
    };
    let (_, doc) = st.saved.remove(0);
    if write {
        match crate::file_copy::write_copy(app, &doc, &path) {
            Ok(notes) => {
                app.flash(format!("Saved a copy as {}", path.display()));
                if !notes.is_empty() {
                    st.report.push(crate::file_copy::copy_notes_text(&path, &notes));
                }
            }
            Err(e) => st.report.push(format!("Could not save {}:\n{e}", path.display())),
        }
    }
    ctx.request_repaint();
}

/// The answer about a file that CorelDRAW wrote: Yes replaces it, No goes back to the Save dialog.
fn answer(app: &mut AnyVectorApp, yes: bool) {
    match app.dialogs.replace_original.take() {
        Some(ReplaceOriginal::Save { doc, result, then }) => {
            let Some(i) = app.docs.iter().position(|d| d.uid == doc) else { return };
            let done = if yes { SaveOutcome::from(app.save_with(i, result)) } else { app.save_again(i, result, then) };
            if done != SaveOutcome::Pending {
                app.after_save(i, then, done == SaveOutcome::Saved);
            }
        }
        Some(ReplaceOriginal::Template(p)) if yes => app.write_template(&p),
        Some(ReplaceOriginal::Template(_)) => app.run(Cmd::SaveAsTemplate),
        None => {}
    }
}
