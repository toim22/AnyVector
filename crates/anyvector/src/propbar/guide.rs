//! The fields of the Guideline bar (#176): the position, angle and center of rotation of the
//! selected guidelines (see `crate::guides`).

use super::*;
use vector_core::GuideKind;

/// The bar for selected guidelines.
pub const BAR: &str = "ea0255a9";

/// Draw the field `key` of the Guideline bar; false leaves it to the other bars, which have
/// fields with the same ids.
pub fn control(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item, key: &str) -> bool {
    if !matches!(key, "a41164ff" | "8723ad52" | "067af1c1") || bar_id(app) != BAR {
        return false;
    }
    let Some(d) = app.doc() else { return false };
    // moved or turned by the drag in progress
    let sel = crate::guides::shown(d, &app.ts, &app.settings);
    let Some((_, g)) = crate::guides::lead(&sel).cloned() else { return false };
    let c = crate::guides::center_now(d, &app.ts, &sel);
    let o = d.doc.settings.ruler_origin;
    let on = !g.locked;
    let f = len(app);
    // a text typed for one guideline is not for the next one clicked
    let id = ui.make_persistent_id(("propbar_guide", key, sel.iter().map(|(r, _)| (r.page, r.index)).collect::<Vec<_>>()));
    match key {
        "a41164ff" => {
            // a horizontal guideline has no X and a vertical one no Y
            let has = [g.kind != GuideKind::Horizontal, g.kind != GuideKind::Vertical];
            let vals = [Some(if has[0] { g.pos.x - o.x } else { 0.0 }), Some(if has[1] { g.pos.y - o.y } else { 0.0 })];
            let r = fields::stacked_each(app, ui, id, [Lead::Text("X:"), Lead::Text("Y:")], vals, f, 86.0, "", true, false, [on && has[0], on && has[1]], &tip(it));
            if r != [None, None] {
                if let Some(d) = app.doc_mut() {
                    crate::guides::set_position(d, r[0].map(|x| x + o.x), r[1].map(|y| y + o.y));
                }
            }
        }
        "8723ad52" => {
            if let Some(a) = fields::spin(app, ui, id, Lead::Icon("rotate"), Some(g.angle()), Fmt::Num(1, ""), 52.0, "°", on, &tip(it)) {
                if let Some(d) = app.doc_mut() {
                    crate::guides::set_angle(d, a);
                }
            }
        }
        _ => {
            let vals = [c.map(|c| c.x - o.x), c.map(|c| c.y - o.y)];
            let r = fields::stacked(app, ui, id, [Lead::Icon("rotate"), Lead::Icon("rotate")], vals, f, 72.0, "", true, true, on, &tip(it));
            if r != [None, None] {
                if let Some(d) = app.doc_mut() {
                    crate::guides::set_center(d, r[0].map(|x| x + o.x), r[1].map(|y| y + o.y));
                }
            }
        }
    }
    true
}
