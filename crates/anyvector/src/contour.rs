//! Contours (#183): the values the next one starts with are the ones used last, whether they
//! were set with the Contour tool, on its property bar or in the docker. They are kept with the
//! other tool options ([`crate::settings::ToolOpts::contour`]).

use crate::app::AnyVectorApp;
use crate::propbar::edit_sel;
use kurbo::Vec2;
use vector_core::object::{ContourDir, ContourEffect};

/// The contour of the selection: that of the first object that has one.
pub fn of_selection(app: &AnyVectorApp) -> Option<ContourEffect> {
    let d = app.doc()?;
    d.selection.iter().find_map(|id| d.doc.find(*id)?.shown().effects.contour.clone())
}

/// The values the property bar and the docker show: the selection's contour, else what the next
/// one starts with.
pub fn shown(app: &AnyVectorApp) -> ContourEffect {
    of_selection(app).unwrap_or_else(|| app.settings.topts.contour.clone())
}

/// Changes the contours of the selection and with them the values of the next one; only those
/// when nothing selected has a contour.
pub fn edit(app: &mut AnyVectorApp, f: impl Fn(&mut ContourEffect)) {
    if of_selection(app).is_none() {
        return f(&mut app.settings.topts.contour);
    }
    edit_sel(app, "Contour", |o| {
        if let Some(c) = &mut o.effects.contour {
            f(c);
        }
    });
    app.settings.topts.contour = shown(app);
}

/// Contours to that side: the ones there are change it, the other selected objects get one with
/// the values used last.
pub fn direct(app: &mut AnyVectorApp, dir: ContourDir) {
    let new = ContourEffect { dir, ..app.settings.topts.contour.clone() };
    edit_sel(app, "Contour", |o| o.effects.contour.get_or_insert_with(|| new.clone()).dir = dir);
    app.settings.topts.contour = if app.has_selection() { shown(app) } else { new };
}

/// Gives every selected object the contour `c` (the docker's Apply, a preset).
pub fn put(app: &mut AnyVectorApp, c: ContourEffect) {
    edit_sel(app, "Contour", |o| o.effects.contour = Some(c.clone()));
    app.settings.topts.contour = c;
}

/// The contour a drag with the tool makes: as wide as the drag is long, with the values of the
/// contour the object has already, or else of the last one.
pub fn dragged(has: Option<&ContourEffect>, last: &ContourEffect, outward: bool, by: Vec2) -> ContourEffect {
    let mut c = has.unwrap_or(last).clone();
    c.dir = if outward { ContourDir::Outside } else { ContourDir::Inside };
    c.offset = (by.hypot() / c.steps.clamp(1, vector_core::contour::MOST) as f64).max(0.01);
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use vector_core::color::Color;

    const RED: Color = Color::rgb(240, 65, 65);

    /// The values used last come back with the settings; a settings file of an older version,
    /// which has none, opens as it did, with the first ones.
    #[test]
    fn the_last_values_are_kept_with_the_settings() {
        let mut s = Settings::default();
        s.topts.contour = ContourEffect { steps: 7, end_fill: RED, corner: 1, dir: ContourDir::Outside, ..s.topts.contour };
        s.topts.autofit_margin = 12.5;
        let json = s.to_json().unwrap();
        let back: Settings = serde_json::from_slice(&json).unwrap();
        assert_eq!(back.topts.contour, s.topts.contour);
        let mut old: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert!(old["topts"].as_object_mut().unwrap().remove("contour").is_some());
        let old: Settings = serde_json::from_value(old).unwrap();
        assert_eq!(old.topts.contour, Settings::default().topts.contour);
        assert_eq!(old.topts.autofit_margin, 12.5);
    }

    /// A drag sets how wide the contour is and its side; the rest is the last one's, or that of
    /// the contour there is.
    #[test]
    fn a_drag_keeps_everything_else() {
        let last = ContourEffect { steps: 5, end_fill: RED, corner: 2, color_dir: 1, accel: 30.0, ..Default::default() };
        let c = dragged(None, &last, false, Vec2::new(30.0, 40.0));
        assert_eq!(c, ContourEffect { dir: ContourDir::Inside, offset: 10.0, ..last.clone() });
        let there = ContourEffect { steps: 2, end_outline: RED, ..Default::default() };
        let c = dragged(Some(&there), &last, true, Vec2::new(0.0, 8.0));
        assert_eq!(c, ContourEffect { dir: ContourDir::Outside, offset: 4.0, ..there });
    }
}
