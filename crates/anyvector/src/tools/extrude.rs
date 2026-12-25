//! The Extrude tool on the canvas (#184). An extruded object that is selected shows a line to its
//! vanishing point: the x at the end moves the point, the slider on the way changes the depth. A
//! second click on the object shows the circle that turns the extrusion instead, as in CorelDRAW.
//! Dragging from the object extrudes it, or moves the vanishing point it has.

use super::interact::constrain_line;
use super::perspective::cross;
use crate::docview::DocView;
use egui::{vec2, Color32, Painter, Stroke, Vec2};
use kurbo::{Point, Rect};
use vector_core::extrude;
use vector_core::object::{ExtrudeEffect, Object};
use vector_core::ObjId;

/// How near the pointer has to be to a handle, in screen points.
const REACH: f32 = 6.0;
/// The extrusion turns this many degrees for a point the pointer goes, as in the docker.
pub const TURN: f64 = 0.8;

/// What a drag changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    /// The vanishing point (of a parallel extrusion, where the far face is).
    Vanishing,
    Depth,
    /// The rotation around the axes across the page and up it: anywhere inside the circle.
    Tilt,
    /// The rotation in the plane of the page: the circle.
    Turn,
}

/// The drag of a [`Grip`]. Each frame starts from the extrusion as it was at the press.
#[derive(Clone, Debug)]
pub struct Grab {
    pub obj: ObjId,
    pub grip: Grip,
    start: Point,
    /// None: the object gets an extrusion.
    from: Option<ExtrudeEffect>,
    pub moved: bool,
    /// A click changes between the two kinds of handles: the object was selected already.
    pub again: bool,
}

/// Can an object be changed? Not when it is locked, or inside a locked one.
fn is_free(d: &DocView, o: &Object) -> bool {
    !o.locked && d.doc.locked_within(&[o.id]).is_empty()
}

/// The extrusion an object is seen with, and the box it starts from. A locked object shows no
/// handles.
fn seen(d: &DocView, o: &Object) -> Option<(ExtrudeEffect, Rect)> {
    let s = o.shown();
    let e = extrude::drawn(&s)?.clone();
    extrude::base_box(&s).filter(|_| is_free(d, o)).map(|bb| (e, bb))
}

/// The radius of the circle that turns an extrusion: around the object, but in view.
pub fn circle(d: &DocView, bb: Rect) -> f64 {
    let around = bb.width().hypot(bb.height()) / 2.0 + d.doc_len(12.0);
    around.min(d.doc_len(d.canvas_rect.size().min_elem() * 0.45)).max(d.doc_len(40.0))
}

/// The handle of a selected object under the pointer.
pub fn grab(d: &DocView, p: Point) -> Option<Grab> {
    let reach = d.doc_len(REACH);
    d.doc.find_all(&d.selection).into_iter().find_map(|o| {
        let (e, bb) = seen(d, o)?;
        let far = |q: Point| (q - p).hypot();
        let grip = if d.rotate_mode {
            match far(bb.center()) - circle(d, bb) {
                off if off.abs() <= reach => Grip::Turn,
                off if off < 0.0 => Grip::Tilt,
                _ => return None,
            }
        } else {
            // with a deep extrusion the slider lies close to the x: the nearer one is meant
            let (x, slider) = (far(e.vanishing_point(bb)), e.slider(bb).map_or(f64::INFINITY, far));
            match x.min(slider) <= reach {
                true if x <= slider => Grip::Vanishing,
                true => Grip::Depth,
                false => return None,
            }
        };
        Some(Grab { obj: o.id, grip, start: p, from: Some(e), moved: false, again: grip == Grip::Tilt })
    })
}

/// A press on an object.
pub fn press(d: &mut DocView, obj: ObjId, p: Point) -> Grab {
    let from = d.doc.find(obj).and_then(|o| seen(d, o)).map(|s| s.0);
    let again = from.is_some() && d.selection == [obj];
    d.rotate_mode &= again;
    Grab { obj, grip: if d.rotate_mode { Grip::Tilt } else { Grip::Vanishing }, start: p, from, moved: false, again }
}

impl Grab {
    /// Drag to `p`. Ctrl holds the way to the vanishing point, and the turn, to steps of `step`
    /// degrees.
    pub fn drag(&mut self, d: &mut DocView, p: Point, mods: egui::Modifiers, step: f64) {
        if !self.moved {
            if !d.doc.find(self.obj).is_some_and(|o| is_free(d, o) && extrude::fits(&o.shown())) {
                return;
            }
            d.checkpoint("Extrude");
            self.moved = true;
        }
        let (by, zoom) = (p - self.start, d.zoom);
        d.doc.edit_shown(self.obj, |o| {
            let Some(bb) = extrude::base_box(o) else { return };
            let held = |to: Point| constrain_line(bb.center(), to, mods, step).1;
            let Some(from) = &self.from else {
                o.effects.extrude = Some(ExtrudeEffect::toward(o, bb, held(p)));
                return;
            };
            let mut e = from.clone();
            match self.grip {
                Grip::Vanishing => e.set_vanishing_point(bb, held(from.vanishing_point(bb) + by)),
                Grip::Depth => {
                    if let Some(depth) = from.slider(bb).and_then(|s| from.percent_at(bb, s + by)) {
                        e.set_percent(bb, depth.round());
                    }
                }
                Grip::Tilt => {
                    // the far face goes with the pointer
                    let by = by * zoom * if from.in_front() { -TURN } else { TURN };
                    e.turn([by.y, by.x, 0.0]);
                }
                Grip::Turn => {
                    let (a, b) = (self.start - bb.center(), p - bb.center());
                    let mut z = a.cross(b).atan2(a.dot(b)).to_degrees();
                    if mods.ctrl {
                        let step = step.max(1.0);
                        z = ((from.rotation[2] + z) / step).round() * step - from.rotation[2];
                    }
                    e.turn([0.0, 0.0, z]);
                }
            }
            o.effects.extrude = Some(e);
        });
        d.history.touch();
    }
}

/// The handles of the selected objects, light around them to be seen on any color.
pub fn draw(painter: &Painter, d: &DocView) {
    let both = |f: &dyn Fn(Stroke)| [(3.0, Color32::WHITE), (1.0, Color32::BLACK)].into_iter().for_each(|(w, c)| f(Stroke::new(w, c)));
    for o in d.doc.find_all(&d.selection) {
        let Some((e, bb)) = seen(d, o) else { continue };
        let c = d.to_screen(bb.center());
        if d.rotate_mode {
            let r = (circle(d, bb) * d.zoom) as f32;
            both(&|s| _ = painter.circle_stroke(c, r, s));
            let head = |at: Vec2, dir: Vec2| {
                let (tip, side) = (dir * 5.0, dir.rot90() * 4.5);
                painter.add(egui::Shape::convex_polygon(vec![c + at + tip, c + at - tip + side, c + at - tip - side], Color32::BLACK, Stroke::new(1.0, Color32::WHITE)));
            };
            for k in 0..4 {
                let out = Vec2::angled(k as f32 * std::f32::consts::FRAC_PI_2);
                // to tilt it: outward, inside the circle; to turn it: both ways along the circle
                head(out * (r - 12.0), out);
                let mid = Vec2::angled((k as f32 + 0.5) * std::f32::consts::FRAC_PI_2);
                for way in [1.0, -1.0] {
                    head(mid * r + mid.rot90() * way * 6.0, mid.rot90() * way);
                }
            }
            continue;
        }
        let vp = d.to_screen(e.vanishing_point(bb));
        both(&|s| _ = painter.line_segment([c, vp], s));
        cross(painter, vp, Color32::BLACK);
        if let Some(s) = e.slider(bb) {
            let s = d.to_screen(s);
            let across = if (vp - c).length() > 1.0 { (vp - c).normalized().rot90() } else { vec2(0.0, 1.0) };
            painter.line_segment([s - across * 7.0, s + across * 7.0], Stroke::new(6.0, Color32::BLACK));
            painter.line_segment([s - across * 6.0, s + across * 6.0], Stroke::new(4.0, Color32::WHITE));
        }
    }
}
