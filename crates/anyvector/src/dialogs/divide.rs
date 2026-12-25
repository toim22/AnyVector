//! Object ▸ Divide Rectangle (#128).

use super::{ok_cancel_plain, window};
use crate::app::AnyVectorApp;
use crate::commands::Cmd;
use crate::theme;
use egui::{vec2, DragValue, Grid, RichText};
use vector_core::divide::{cell_size, MAX};
use vector_core::ObjId;

pub struct DivideState {
    cols: u32,
    rows: u32,
    /// Points on the page.
    gap: f64,
}

/// The selected rectangle, when it can be divided.
pub fn rectangle(app: &AnyVectorApp) -> Option<ObjId> {
    let d = app.doc()?;
    let [id] = d.selection[..] else { return None };
    cell_size(&d.doc, id, 1, 1, 0.0).map(|_| id)
}

pub fn open(app: &mut AnyVectorApp) {
    if rectangle(app).is_some() {
        app.dialogs.divide = Some(DivideState { cols: 2, rows: 2, gap: 0.0 });
    }
}

pub fn show(app: &mut AnyVectorApp, ctx: &egui::Context) {
    let Some(mut st) = app.dialogs.divide.take() else { return };
    let Some(id) = rectangle(app) else { return };
    let (unit, dpi) = crate::lengths::world(app);
    let ((ok, cancel), dismissed) = window(ctx, "divide_rectangle", "Divide Rectangle", vec2(300.0, 210.0), |ui| {
        ui.add_space(8.0);
        ui.spacing_mut().interact_size = vec2(100.0, 22.0);
        Grid::new("divide_grid").num_columns(2).spacing(vec2(16.0, 8.0)).show(ui, |ui| {
            for (caption, n) in [("Columns:", &mut st.cols), ("Rows:", &mut st.rows)] {
                ui.label(caption);
                ui.add(DragValue::new(n).range(1..=MAX));
                ui.end_row();
            }
            ui.label("Spacing:");
            crate::lengths::drag(ui, &mut st.gap, unit, dpi, 0.0..=72000.0, unit.decimals());
            ui.end_row();
        });
        let fits = app.doc().is_some_and(|d| cell_size(&d.doc, id, st.cols, st.rows, st.gap).is_some());
        if !fits {
            ui.label(RichText::new("The spacing leaves no room for the rectangles.").color(theme::TEXT_DIM()));
        }
        ok_cancel_plain(ui, fits)
    });
    if ok {
        app.run(Cmd::DivideRectangleInto(st.cols, st.rows, st.gap));
    } else if !(cancel || dismissed) {
        app.dialogs.divide = Some(st);
    }
}
