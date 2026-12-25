//! Object ▸ Perspective ▸ Add Perspective on the canvas (#189). The Shape tool shows the plane of a
//! selected object as a red dashed grid with a node at each corner, as CorelDRAW does, and the
//! vanishing points that are in view. Both can be dragged.

use super::overlay::{handle, stroke_bez};
use crate::app::AnyVectorApp;
use crate::docview::DocView;
use crate::propbar::edit_whole;
use crate::tools::ToolId;
use egui::{Color32, Painter, Pos2, Shape, Stroke};
use kurbo::Point;
use vector_core::object::Object;
use vector_core::perspective::{self as persp, Quad};
use vector_core::{ObjId, ObjKind};

const RED: Color32 = Color32::from_rgb(0xff, 0, 0);
/// The lines of the grid divide the plane into this many cells each way.
const CELLS: usize = 8;

/// What the Shape tool grabs: a corner, or the point where two sides meet (see
/// [`persp::vanishing_points`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    Corner(usize),
    Vanishing(usize),
}

/// The drag of a [`Grip`]. Each frame starts from the corners as they were at the press.
#[derive(Clone, Debug)]
pub struct Grab {
    pub obj: ObjId,
    pub grip: Grip,
    /// The corners of the object's box, and where they were drawn.
    from: Quad,
    quad: Quad,
    pub moved: bool,
}

/// The vanishing points in view, with their numbers.
fn vanishing(d: &DocView, q: Quad) -> impl Iterator<Item = (usize, Point)> + '_ {
    persp::vanishing_points(q).into_iter().enumerate().filter_map(|(k, v)| Some((k, v?))).filter(|(_, v)| d.canvas_rect.contains(d.to_screen(*v)))
}

/// The corner or vanishing point of a selected object under the pointer.
pub fn grab(d: &DocView, p: Point, tol: f64) -> Option<Grab> {
    d.selection.iter().find_map(|&obj| {
        let o = d.doc.find(obj).filter(|o| !o.locked)?;
        let (from, quad) = o.perspective_corners()?;
        let corners = quad.into_iter().enumerate().map(|(i, c)| (Grip::Corner(i), c));
        let near = |(_, c): &(Grip, Point)| (*c - p).hypot();
        let (grip, _) = corners
            .filter(|c| near(c) <= tol)
            .min_by(|a, b| near(a).total_cmp(&near(b)))
            .or_else(|| vanishing(d, quad).map(|(k, v)| (Grip::Vanishing(k), v)).find(|v| near(v) <= tol))?;
        Some(Grab { obj, grip, from, quad, moved: false })
    })
}

impl Grab {
    /// Drag to `p`. Ctrl: a corner goes only across or only up and down; with Shift the corner at
    /// the other end of the side goes as far the other way.
    pub fn drag(&mut self, d: &mut DocView, p: Point, mods: egui::Modifiers) {
        if !self.moved {
            d.checkpoint("Edit Perspective");
            self.moved = true;
        }
        let to = match self.grip {
            Grip::Corner(i) => persp::drag_corner(self.quad, i, p - self.quad[i], mods.ctrl, mods.ctrl && mods.shift),
            Grip::Vanishing(k) => persp::drag_vanishing_point(self.quad, k, p).unwrap_or(self.quad),
        };
        let to = persp::within_reach(self.from, self.quad, to);
        if let Some(o) = d.doc.find_mut(self.obj) {
            o.set_perspective_corners(to);
        }
        d.history.touch();
    }
}

/// The part of the line a-b in view, dashed: cut first, or a close look at a long line would draw
/// millions of dashes.
fn dashed(painter: &Painter, d: &DocView, a: Point, b: Point) {
    let (a, v) = (d.view() * a, d.view() * b - d.view() * a);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, v, size) in [(a.x, v.x, d.canvas_rect.width() as f64), (a.y, v.y, d.canvas_rect.height() as f64)] {
        if v.abs() < 1e-9 {
            if p < 0.0 || p > size {
                return;
            }
        } else {
            let (s, e) = (-p / v, (size - p) / v);
            t0 = t0.max(s.min(e));
            t1 = t1.min(s.max(e));
        }
    }
    if t0 < t1 {
        let at = |t: f64| d.canvas_rect.min + egui::vec2((a.x + v.x * t) as f32, (a.y + v.y * t) as f32);
        painter.extend(Shape::dashed_line(&[at(t0), at(t1)], Stroke::new(1.0, RED), 3.0, 3.0));
    }
}

/// What the Shape tool shows of an object with a perspective, instead of its own nodes: those are
/// not where the object is drawn. An object in a group with a perspective shows only its outline.
pub fn draw(painter: &Painter, d: &DocView, o: &Object, node: f32) {
    let Some((f, quad)) = o.perspective_corners() else {
        stroke_bez(painter, d, &o.world_path(), Stroke::new(1.0, crate::theme::SELECTION));
        return;
    };
    let Some(map) = o.perspective_map() else { return };
    let at = |u: f64, v: f64| map.apply(f[0] + (f[1] - f[0]) * u + (f[3] - f[0]) * v);
    for k in 0..=CELLS {
        let t = k as f64 / CELLS as f64;
        dashed(painter, d, at(t, 0.0), at(t, 1.0));
        dashed(painter, d, at(0.0, t), at(1.0, t));
    }
    for c in quad {
        handle(painter, d.to_screen(c), node, true);
    }
    for (_, v) in vanishing(d, quad) {
        cross(painter, d.to_screen(v), RED);
    }
}

/// A vanishing point: a cross, light around it to be seen on any color.
pub(super) fn cross(painter: &Painter, c: Pos2, color: Color32) {
    for (w, color) in [(3.5, Color32::WHITE), (1.5, color)] {
        for v in [egui::vec2(4.0, 4.0), egui::vec2(4.0, -4.0)] {
            painter.line_segment([c - v, c + v], Stroke::new(w, color));
        }
    }
}

// --------------------------------------------------------------------------------- commands

const NOT_FOR_THESE: &str = "Paragraph text, tables, symbols, blends, dimension lines and connectors can't be put in perspective.";

/// Whether an object selected has a perspective: Clear Effect is then Clear Perspective.
pub fn selected(d: &DocView) -> bool {
    d.doc.find_all(&d.selection).iter().any(|o| o.effects.perspective.is_some())
}

/// Add Perspective: the selected object gets one (if it has none yet) and the Shape tool shows
/// its corners.
pub fn add(app: &mut AnyVectorApp) {
    let Some(d) = app.doc() else { return };
    let [id] = d.selection[..] else { return };
    let Some(o) = d.doc.find(id) else { return };
    if o.without_perspective().is_some() {
        app.flash(NOT_FOR_THESE);
        return;
    }
    let has = o.effects.perspective.is_some();
    app.set_tool(ToolId::Shape);
    let Some(d) = app.doc_mut() else { return };
    d.node_sel.clear();
    d.seg_sel = None;
    if !has {
        d.modify("Add Perspective", |doc, _| {
            if let Some(o) = doc.find_mut(id) {
                o.add_perspective();
            }
        });
    }
}

/// Clear Perspective, for every selected object that has one.
pub fn clear(app: &mut AnyVectorApp) {
    if app.doc().is_some_and(selected) {
        edit_whole(app, "Clear Perspective", |o| _ = o.clear_perspective());
    }
}

/// Whether Copy Perspective From has an object to copy from.
pub fn another_has_one(d: &DocView) -> bool {
    d.page_ref().all_objects().any(|o| o.effects.perspective.is_some() && !d.selection.contains(&o.id))
}

/// Whether Clear Effect has something to clear.
pub fn effect_selected(d: &DocView) -> bool {
    let any = |o: &Object| o.effects != o.effects.cleared();
    d.doc.find_all(&d.selection).iter().any(|o| matches!(o.kind, ObjKind::Blend(_)) || any(o) || any(&o.shown()))
}

/// Object ▸ Clear Effect. It names the perspective when there is one, as in CorelDRAW, and leaves
/// the other effects; a blend gives back its objects.
pub fn clear_effect(app: &mut AnyVectorApp) {
    let Some(d) = app.doc().filter(|d| effect_selected(d)) else { return };
    if selected(d) {
        clear(app);
    } else if d.doc.find_all(&d.selection).iter().any(|o| matches!(o.kind, ObjKind::Blend(_))) {
        crate::propbar::clear_blend(app);
    } else {
        // of a PowerClip, those of its frame too (#188)
        edit_whole(app, "Clear Effect", |o| {
            o.edit_shown(|o| o.effects = o.effects.cleared());
            o.effects = o.effects.cleared();
        });
    }
}

/// Copy Perspective From: `to` get the perspective of `from`, made to fit their boxes. What to tell
/// the user when it can't be done.
pub fn copy(d: &mut DocView, from: &Object, to: &[ObjId]) -> Option<&'static str> {
    let Some(p) = &from.effects.perspective else { return Some("The object clicked does not have that effect") };
    if d.doc.find_all(to).iter().all(|o| o.without_perspective().is_some()) {
        return Some(NOT_FOR_THESE);
    }
    d.modify("Copy Effect", |doc, _| {
        for id in to {
            if let Some(o) = doc.find_mut(*id) {
                o.copy_perspective(p);
            }
        }
    });
    None
}
