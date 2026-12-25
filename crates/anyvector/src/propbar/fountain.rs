//! The property bar of a fountain fill with the Interactive Fill tool (#178): the fill picker,
//! the selected color node, and how the whole fill runs. The color, transparency and position
//! are the ones of the node selected on the canvas (`crate::fountain`); the other settings go to
//! every selected object with a fountain fill, each keeping its own colors.

use super::{edit_look, fields, first_look, lead, pid, tip};
use crate::app::AnyVectorApp;
use crate::fountain::{edit_node, node, space};
use crate::theme;
use crate::ui::Item;
use egui::{pos2, vec2, Popup, PopupCloseBehavior, Rect, Sense, Stroke, StrokeKind, Ui};
use fields::Fmt;
use kurbo::Affine;
use vector_core::style::{Gradient, SpreadMode};
use vector_core::Fill;

/// The buttons of the bar handled here (first 8 characters of the id): Reverse Fill, Smooth
/// Fountain Fill, Free Scale and Skew, and the three arrangements.
pub const OPTIONS: &[&str] = &["0cd734d9", "946061b6", "df0cfc14", "3ede8282", "89d73b83", "b06b83b2"];
/// The Arrangement flyout.
const ARRANGEMENT: &str = "a31a71d3";

/// The fountain fill of the first selected object, or of the first one in a group, and its space
/// on the page.
fn now(app: &AnyVectorApp) -> Option<(Gradient, Affine)> {
    first_look(app, |o| if let Fill::Gradient(g) = &o.style.fill { Some((g.clone(), space(o))) } else { None }).flatten()
}

/// Changes the fountain fill of every selected object that has one.
fn edit(app: &mut AnyVectorApp, f: impl Fn(&mut Gradient, Affine)) {
    edit_look(app, "Fountain Fill", |o| {
        let space = space(o);
        if let Fill::Gradient(g) = &mut o.style.fill {
            f(g, space);
        }
    });
}

fn arrangement(key: &str) -> SpreadMode {
    match key {
        "89d73b83" => SpreadMode::Reflect,
        "b06b83b2" => SpreadMode::Repeat,
        _ => SpreadMode::Pad,
    }
}

/// (enabled, checked) of a button of [`OPTIONS`] and of the Arrangement flyout.
pub fn option_state(app: &AnyVectorApp, key: &str) -> Option<(bool, bool)> {
    if !OPTIONS.contains(&key) && key != ARRANGEMENT {
        return None;
    }
    let Some((g, _)) = now(app) else { return Some((false, false)) };
    Some((
        true,
        match key {
            "946061b6" => g.smooth,
            "df0cfc14" => g.free_scale,
            "3ede8282" | "89d73b83" | "b06b83b2" => g.spread == arrangement(key),
            _ => false,
        },
    ))
}

/// Runs a button of [`OPTIONS`].
pub fn press(app: &mut AnyVectorApp, key: &str) {
    let Some((g, _)) = now(app) else { return };
    match key {
        "0cd734d9" => {
            edit(app, |g, _| g.reverse());
            // the selected node is at the other side now
            if let Some((id, i, g)) = node(app) {
                app.ts.fill_node = Some((id, g.stops.len() - 1 - i));
            }
        }
        "946061b6" => edit(app, |x, _| x.smooth = !g.smooth),
        "df0cfc14" => edit(app, |x, space| x.set_free_scale(!g.free_scale, space)),
        _ => edit(app, |x, _| x.spread = arrangement(key)),
    }
}

/// Draws the field `it` of the bar; false for the other items and while the first selected object
/// has no fountain fill.
pub fn control(app: &mut AnyVectorApp, ui: &mut Ui, it: &'static Item, k: &str) -> bool {
    if !matches!(k, "62577dd4" | "f30d04e3" | "60d7e5f1" | "7c7d156a" | "7ad5c42f") && it.id != "vector:fill-rotate" {
        return false;
    }
    let Some((g, space)) = now(app) else { return false };
    let at = node(app);
    let id = pid(ui, k);
    match k {
        "62577dd4" => {
            if let Some(p) = picker(ui, &g, &tip(it)) {
                edit(app, |x, _| *x = p.clone());
                app.ts.fill_node = None;
            }
        }
        "f30d04e3" => {
            let mut c = at.map(|(_, i, g)| g.stops[i].color);
            if fields::color_picker(ui, "fountain_node", &mut c, 52.0, &tip(it)) {
                // a drag in the picker is one undo step
                app.ts.live_slider = ui.input(|i| i.pointer.press_start_time()).map(|t| id.with(t.to_bits()).value());
                if let Some(c) = c {
                    edit_node(app, |g, i| {
                        g.stops[i].color = c.with_alpha(g.stops[i].color.a);
                        i
                    });
                }
            }
        }
        "60d7e5f1" => {
            let v = at.as_ref().map(|(_, i, g)| 100.0 - g.stops[*i].color.a as f64 / 255.0 * 100.0);
            if let Some(v) = fields::slider(app, ui, id, lead(it), v.map(f64::round), 0.0..=100.0, Fmt::Num(0, ""), 40.0, at.is_some(), &tip(it)) {
                edit_node(app, |g, i| {
                    g.stops[i].color = g.stops[i].color.with_alpha((255.0 * (1.0 - v / 100.0)).round() as u8);
                    i
                });
            }
        }
        // the first and the last node stay where they are
        "7c7d156a" => {
            let v = at.as_ref().map(|(_, i, g)| g.stops[*i].pos * 100.0);
            let on = at.as_ref().is_some_and(|(_, i, g)| !g.is_end(*i));
            if let Some(v) = fields::slider(app, ui, id, lead(it), v, 0.0..=100.0, Fmt::Num(0, ""), 40.0, on, &tip(it)) {
                edit_node(app, |g, i| g.move_stop(i, v / 100.0));
            }
        }
        "7ad5c42f" => {
            if let Some(v) = fields::slider(app, ui, id, lead(it), Some(g.accel), -100.0..=100.0, Fmt::Num(0, ""), 40.0, true, &tip(it)) {
                edit(app, |g, _| g.accel = v);
            }
        }
        // the direction of the line on the page
        _ => {
            if let Some(v) = fields::spin(app, ui, id, lead(it), Some(g.angle(space)), Fmt::Num(1, ""), 52.0, "°", true, &tip(it)) {
                edit(app, |g, space| g.set_angle(v, space));
            }
        }
    }
    true
}

/// The Fill Picker: the fill of the object, and the fountain fills to choose from below it.
fn picker(ui: &mut Ui, g: &Gradient, tip: &str) -> Option<Gradient> {
    let (rect, r) = ui.allocate_exact_size(vec2(72.0, fields::ROW), Sense::click());
    ui.painter().rect_filled(rect, 2.0, if r.hovered() { theme::HOVER() } else { theme::BUTTON() });
    let well = Rect::from_min_max(rect.min + vec2(4.0, 4.0), pos2(rect.right() - 18.0, rect.bottom() - 4.0));
    crate::dockers::props::paint_fountain(ui.painter(), well, g);
    ui.painter().rect_stroke(well, 0.0, Stroke::new(1.0, theme::SEP()), StrokeKind::Outside);
    crate::widgets::chevron(ui.painter(), pos2(rect.right() - 9.0, rect.center().y), 3.5, theme::TEXT());
    let r = r.on_hover_text(tip);
    let mut out = None;
    Popup::menu(&r).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        out = crate::dockers::props::preset_grid(ui, false);
    });
    out
}
