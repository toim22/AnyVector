//! The drawing scale (#180) where the user sets it: the list on the property bar with nothing
//! selected, and the field of Options ▸ Rulers. Both take the scales CorelDRAW lists and a typed
//! one (`vector_core::scale`). Pixels have no scale; with them the property bar's list is the
//! resolution of the document, as CorelDRAW's Drawing Scale/Resolution list is.

use super::{fields, lead, pid, tip};
use crate::app::AnyVectorApp;
use crate::ui::Item;
use egui::{Id, Ui};
use vector_core::document::DocSettings;
use vector_core::{scale, Unit};

/// The list on the property bar.
pub fn control(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item) {
    let doc = app.doc().map(|d| d.doc.settings.clone());
    let pixels = doc.as_ref().is_some_and(|s| s.unit == Unit::Pixels);
    let shown = match &doc {
        Some(s) if pixels => resolution_text(s.dpi),
        Some(s) => s.scale_text(),
        None => String::new(),
    };
    let list = if pixels { crate::dialogs::new_doc::RESOLUTIONS.iter().map(|d| resolution_text(*d)).collect() } else { typical() };
    let id = pid(ui, "drawing_scale");
    let typed = fields::text_list(app, ui, id, lead(it), &shown, 92.0, doc.is_some(), &tip(it), &list);
    let (Some(text), Some(old)) = (typed, doc) else { return };
    let mut new = old.clone();
    let label = if pixels {
        new.dpi = parse_resolution(&text).unwrap_or(old.dpi);
        "Resolution"
    } else {
        new.set_scale(&text);
        "Drawing Scale"
    };
    if new != old {
        if let Some(d) = app.doc_mut() {
            d.modify(label, |doc, _| doc.settings = new);
        }
    }
}

/// The field of Options ▸ Rulers.
pub fn options_field(app: &mut AnyVectorApp, ui: &mut Ui, s: &mut DocSettings) {
    let id = Id::unique("options_drawing_scale");
    if let Some(text) = fields::text_list(app, ui, id, fields::Lead::None, &s.scale_text(), 140.0, s.unit != Unit::Pixels, "", &typical()) {
        s.set_scale(&text);
    }
}

fn typical() -> Vec<String> {
    scale::TYPICAL.iter().map(|(name, _)| name.to_string()).collect()
}

fn resolution_text(dpi: f64) -> String {
    format!("{} dpi", vector_core::units::trim_number(dpi, 2))
}

/// "150" or "150 dpi", in the range New Document takes.
fn parse_resolution(text: &str) -> Option<f64> {
    let t = text.trim().to_lowercase().replace(',', ".");
    vector_core::Unit::parse_number(t.trim_end_matches("dpi")).filter(|v| (1.0..=10000.0).contains(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolutions_read_back() {
        assert_eq!(parse_resolution("150"), Some(150.0));
        assert_eq!(parse_resolution(" 72,5 DPI "), Some(72.5));
        assert_eq!(parse_resolution(&resolution_text(300.0)), Some(300.0));
        for t in ["", "dpi", "0", "-5", "1e9", "1:50"] {
            assert_eq!(parse_resolution(t), None, "{t:?}");
        }
    }
}
