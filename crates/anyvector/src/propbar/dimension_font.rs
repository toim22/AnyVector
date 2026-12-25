//! The font list and the font size on the property bars of dimensions (#179): the value of the
//! selected dimensions, or of the ones drawn next. The fields are the text bar's.

use super::{edit_sel, lead, text, tip};
use crate::app::AnyVectorApp;
use crate::ui::Item;
use egui::Ui;
use vector_core::object::DimensionObj;
use vector_core::text::CharFormat;
use vector_core::ObjKind;

/// The property bars of dimensions: Parallel, Horizontal or Vertical and Angular; Segment; Callout.
const BARS: [&str; 3] = ["47015b40", "b1ae77c4", "820aed33"];

/// Is the bar being drawn one of a dimension? The same fields on other bars are of text objects.
pub fn on_bar() -> bool {
    BARS.iter().any(|b| crate::cmdbar::current_bar().ends_with(b))
}

/// The first dimension of the selection.
fn selected(app: &AnyVectorApp) -> Option<&DimensionObj> {
    let d = app.doc()?;
    d.selection.iter().find_map(|id| match &d.doc.find(*id)?.kind {
        ObjKind::Dimension(x) => Some(x),
        _ => None,
    })
}

/// Draw the font list, or with `size` the font size.
pub fn field(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item, size: bool) {
    let t = &app.settings.topts;
    let (font, pt) = selected(app).map_or((t.dim_font.clone(), t.dim_font_size), |d| (d.font.clone(), d.font_size));
    let shown = CharFormat { font, size: pt, ..Default::default() };
    // with nothing selected the text fields show and set the format of new text: lend them that
    let text_format = std::mem::replace(&mut app.ts.text_format, shown.clone());
    let selection = app.doc_mut().map(|d| std::mem::take(&mut d.selection));
    if size {
        text::font_size(app, ui, lead(it), &tip(it));
    } else {
        text::font_list(app, ui, lead(it), 130.0, &tip(it));
    }
    if let (Some(d), Some(s)) = (app.doc_mut(), selection) {
        d.selection = s;
    }
    let new = std::mem::replace(&mut app.ts.text_format, text_format);
    if new.font == shown.font && new.size == shown.size {
        return;
    }
    if selected(app).is_some() {
        edit_sel(app, if size { "Font Size" } else { "Font" }, |o| {
            if let ObjKind::Dimension(d) = &mut o.kind {
                if size {
                    d.font_size = new.size;
                } else {
                    d.font = new.font.clone();
                }
            }
        });
    } else if size {
        app.settings.topts.dim_font_size = new.size;
    } else {
        app.settings.topts.dim_font = new.font;
    }
}
