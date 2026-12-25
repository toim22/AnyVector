//! Interactive Fill: the vector of a fountain fill on the canvas, with its color nodes, their
//! midpoints and the second axis (#178). The Transparency tool shows the same vector with its two
//! ends only. The property bar of the tool is in `propbar/fountain.rs`.
//!
//! The nodes count from the start of the line, in order. The selected one
//! ([`ToolState::fill_node`]) is what a palette color, the property bar and the docker change.

use crate::app::AnyVectorApp;
use crate::docview::DocView;
use crate::palette::ColorDrag;
use crate::theme;
use crate::tools::{constrain_line, ToolId, ToolState};
use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Stroke, StrokeKind};
use kurbo::{Affine, Point};
use std::borrow::Cow;
use vector_core::style::{Gradient, GradientKind, Transparency};
use vector_core::{Color, Fill, ObjId, Object};

/// Why Delete and a double-click leave the ends of a fountain fill alone.
pub const ENDS_STAY: &str = "The first and the last color of a fountain fill can't be removed.";

/// How far from a handle and from the line the pointer still takes them (screen points).
const REACH: f64 = 7.5;
const LINE_REACH: f64 = 5.0;

/// A part of the vector of a gradient that can be dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The ends of the line, which hold the first and the last color node.
    Start,
    End,
    /// A color node between them, by its number.
    Node(usize),
    /// The midpoint of the colors after a node.
    Mid(usize),
    /// The end of the second axis (free scale and skew).
    Side,
}

impl Part {
    /// The number of the color node it holds.
    fn node(self, g: &Gradient) -> Option<usize> {
        match self {
            Part::Start => Some(0),
            Part::End => Some(g.stops.len().saturating_sub(1)),
            Part::Node(i) => Some(i),
            Part::Mid(_) | Part::Side => None,
        }
    }

    /// Whether it slides along the line (the others go where the pointer goes, and snap).
    pub fn slides(self) -> bool {
        matches!(self, Part::Node(_) | Part::Mid(_))
    }
}

/// From the unit box of an object's fill to the page.
pub fn space(o: &Object) -> Affine {
    vector_render::Renderer::fill_space(o, &o.world_path())
}

/// The object `id` as it is seen (a PowerClip is its frame, #188) and the gradient a tool shows the
/// vector of. A locked object shows none.
fn seen(d: &DocView, id: ObjId, tool: ToolId) -> Option<(Cow<'_, Object>, Gradient)> {
    let o = d.doc.find(id).filter(|o| !o.locked)?.shown();
    let g = gradient(&o, tool)?;
    Some((o, g))
}

/// The gradient a tool shows the vector of: the transparency's or the fill's.
fn gradient(o: &Object, tool: ToolId) -> Option<Gradient> {
    let mut g = match (tool, &o.style.fill, &o.style.transparency) {
        (ToolId::Transparency, _, Transparency::Gradient(g)) => g.clone(),
        (ToolId::InteractiveFill, Fill::Gradient(g), _) => g.clone(),
        _ => return None,
    };
    g.sort_stops();
    Some(g)
}

pub fn gradient_mut(o: &mut Object, tool: ToolId) -> Option<&mut Gradient> {
    match (tool, &mut o.style.fill, &mut o.style.transparency) {
        (ToolId::Transparency, _, Transparency::Gradient(g)) => Some(g),
        (ToolId::InteractiveFill, Fill::Gradient(g), _) => Some(g),
        _ => None,
    }
}

/// The parts of a gradient (its nodes in order) and their places on the page, the topmost last.
fn parts(g: &Gradient, space: Affine, tool: ToolId) -> Vec<(Part, Point)> {
    let (o, x, side) = g.axes(space);
    let n = g.stops.len();
    let mut out = vec![];
    if tool == ToolId::InteractiveFill {
        out.extend((0..n).filter_map(|i| Some((Part::Mid(i), o + x * g.on_line(g.mid_pos(i)?)))));
        if g.free_scale {
            out.push((Part::Side, o + side));
        }
    }
    out.push((Part::Start, o));
    out.push((Part::End, o + x));
    if tool == ToolId::InteractiveFill {
        out.extend((1..n.saturating_sub(1)).map(|i| (Part::Node(i), o + x * g.on_line(g.stops[i].pos))));
    }
    out
}

/// The part of a selected object's gradient under a point of the page.
pub fn part_at(d: &DocView, tool: ToolId, p: Point) -> Option<(ObjId, Part)> {
    let reach = d.doc_len(REACH as f32);
    let nearest = |mids: bool| {
        d.selection.iter().find_map(|id| {
            let (o, g) = seen(d, *id, tool)?;
            // of two in the same place, the one drawn on top
            let near = parts(&g, space(&o), tool).into_iter().rev().filter(|(k, _)| matches!(k, Part::Mid(_)) == mids).map(|(k, q)| (k, (q - p).hypot())).filter(|(_, d)| *d <= reach);
            near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, _)| (*id, k))
        })
    };
    // a node that is close to a midpoint wins: the midpoint can be taken from its other side
    nearest(false).or_else(|| nearest(true))
}

/// The selected object whose fountain fill has its line under a point of the page, and where along
/// the line it is (0 = start, 1 = end).
pub fn line_at(d: &DocView, p: Point, reach: f64) -> Option<(ObjId, f64)> {
    let reach = d.doc_len(reach as f32);
    d.selection.iter().find_map(|id| {
        let (o, g) = seen(d, *id, ToolId::InteractiveFill)?;
        let (t, off) = g.along(p, space(&o));
        (off <= reach).then_some((*id, t))
    })
}

/// The object a press of the Interactive Fill tool on the line of its fill is for.
pub fn pressed_line(d: &DocView, p: Point) -> Option<ObjId> {
    line_at(d, p, LINE_REACH).map(|(id, _)| id)
}

/// A press on a part of the vector selects the node it holds.
pub fn press(d: &DocView, ts: &mut ToolState, id: ObjId, part: Part) {
    let node = seen(d, id, ToolId::InteractiveFill).and_then(|(_, g)| part.node(&g));
    if node.is_some() {
        ts.fill_node = node.map(|n| (id, n));
    }
}

/// Drags a part of a gradient to a point of the page; Ctrl holds the ends and the second axis to
/// steps of `step` degrees. Returns the part it is from now on: a node that passes another one
/// changes its number.
pub fn drag(g: &mut Gradient, part: Part, p: Point, space: Affine, mods: egui::Modifiers, step: f64) -> Part {
    g.sort_stops();
    let (o, x, _) = g.axes(space);
    match part {
        Part::Start => g.move_end(false, constrain_line(o + x, p, mods, step).1, space),
        Part::End => g.move_end(true, constrain_line(o, p, mods, step).1, space),
        Part::Side => g.move_side(constrain_line(o, p, mods, step).1, space),
        Part::Node(i) => return Part::Node(g.move_stop(i, g.from_line(g.along(p, space).0))),
        Part::Mid(i) => g.move_mid(i, g.from_line(g.along(p, space).0)),
    }
    part
}

/// A new fountain fill: from a color to white, of the kind chosen last.
pub fn new_fill(kind: GradientKind, base: Color) -> Gradient {
    let mut g = Gradient::linear(base, Color::WHITE);
    g.set_kind(kind);
    g
}

/// The fill of an object the vector was dragged over: a fountain fill keeps its colors and its
/// kind and is placed again, any other fill becomes a new one.
pub fn dragged_fill(o: &Object, kind: GradientKind, base: Color, from: Point, to: Point) -> Gradient {
    if let Fill::Gradient(g) = &o.style.fill {
        let mut g = g.clone();
        g.place(from, to, space(o));
        return g;
    }
    let mut g = new_fill(kind, base);
    g.place_square(from, to, space(o));
    g
}

// ------------------------------------------------------------------------------- the selected node

/// The selected color node: its object, its number and the fill with its nodes in order.
pub fn node(app: &AnyVectorApp) -> Option<(ObjId, usize, Gradient)> {
    let (id, i) = app.ts.fill_node.filter(|_| app.tool == ToolId::InteractiveFill)?;
    let d = app.doc().filter(|d| d.selection.contains(&id))?;
    let (_, g) = seen(d, id, ToolId::InteractiveFill)?;
    (i < g.stops.len()).then_some((id, i, g))
}

/// Selects a color node of an object's fill (the last one: `usize::MAX`).
pub fn select(app: &mut AnyVectorApp, id: ObjId, i: usize) {
    let n = app.doc().and_then(|d| seen(d, id, ToolId::InteractiveFill)).map_or(0, |(_, g)| g.stops.len());
    app.ts.fill_node = (n > 0).then(|| (id, i.min(n - 1)));
}

/// Undo and redo: the selected node stays selected, unless another one has its number afterwards.
pub fn keep_node(app: &mut AnyVectorApp, f: impl FnOnce(&mut DocView)) {
    let count = |app: &AnyVectorApp| node(app).map(|(.., g)| g.stops.len());
    let before = count(app);
    if let Some(d) = app.doc_mut() {
        f(d);
    }
    if count(app) != before {
        app.ts.fill_node = None;
    }
}

/// Changes the fill of the selected node, `f` gets it with the number of the node and gives the
/// number it has afterwards. One undo step (a slider being dragged: one for the whole drag).
pub fn edit_node(app: &mut AnyVectorApp, mut f: impl FnMut(&mut Gradient, usize) -> usize) {
    let Some((id, i, _)) = node(app) else { return };
    let mut now = i;
    crate::propbar::edit_whole(app, "Fountain Fill", |o| {
        if o.id != id {
            return;
        }
        o.edit_shown(|o| {
            if let Some(g) = gradient_mut(o, ToolId::InteractiveFill) {
                g.sort_stops();
                now = f(g, i);
            }
        });
    });
    app.ts.fill_node = Some((id, now));
}

/// A palette color clicked with a node selected goes to the node, which keeps its transparency.
/// False when none is selected.
pub fn color_node(app: &mut AnyVectorApp, c: Color) -> bool {
    let on = node(app).is_some();
    edit_node(app, |g, i| {
        g.stops[i].color = c.with_alpha(g.stops[i].color.a);
        i
    });
    on
}

/// Delete with a node selected: the node goes, never the object. False when none is selected.
pub fn delete_node(app: &mut AnyVectorApp) -> bool {
    let Some((_, i, g)) = node(app) else { return false };
    if g.is_end(i) {
        app.flash(ENDS_STAY);
    } else {
        edit_node(app, |g, i| {
            g.remove_stop(i);
            i - 1
        });
    }
    true
}

/// A double-click: on a color node it removes the node, on the line it adds one with the color
/// the fill has there. Returns a message for the user when it can't.
pub fn double_click(d: &mut DocView, ts: &mut ToolState, p: Point) -> Option<&'static str> {
    let hit = part_at(d, ToolId::InteractiveFill, p);
    let (id, old, t) = match hit {
        Some((_, Part::Start | Part::End)) => return Some(ENDS_STAY),
        Some((id, Part::Node(i))) => (id, Some(i), 0.0),
        Some((_, Part::Side)) => return None,
        _ => {
            let (id, t) = line_at(d, p, LINE_REACH)?;
            (id, None, t)
        }
    };
    let mut now = 0;
    d.modify("Fountain Fill", |doc, _| {
        doc.edit_shown(id, |o| {
            if let Some(g) = gradient_mut(o, ToolId::InteractiveFill) {
                now = match old {
                    Some(i) => {
                        g.remove_stop(i);
                        i - 1
                    }
                    None => g.add_stop(g.from_line(t), None),
                };
            }
        });
    });
    ts.fill_node = Some((id, now));
    None
}

/// A palette color dragged over the canvas shows where on the vector it would go; dropped, it
/// colors the node there, or adds one on the line.
pub fn color_drop(app: &mut AnyVectorApp, painter: &Painter, resp: &egui::Response) {
    if app.tool != ToolId::InteractiveFill {
        return;
    }
    let Some(c) = resp.dnd_hover_payload::<ColorDrag>().and_then(|c| c.0) else { return };
    let (Some(d), Some(at)) = (app.doc(), painter.ctx().input(|i| i.pointer.latest_pos())) else { return };
    let p = d.to_doc(at);
    let on_node = part_at(d, ToolId::InteractiveFill, p).and_then(|(id, k)| {
        let (_, g) = seen(d, id, ToolId::InteractiveFill)?;
        Some((id, k.node(&g)?))
    });
    let Some((id, i, t)) = on_node.map(|(id, i)| (id, Some(i), 0.0)).or_else(|| line_at(d, p, REACH).map(|(id, t)| (id, None, t))) else { return };
    if resp.dnd_release_payload::<ColorDrag>().is_some() {
        app.ts.fill_node = Some((id, i.unwrap_or(0)));
        edit_node(app, |g, i0| match i {
            Some(_) => {
                g.stops[i0].color = c.with_alpha(g.stops[i0].color.a);
                i0
            }
            None => g.add_stop(g.from_line(t), Some(c)),
        });
        crate::exec::remember_color(app, c);
        painter.ctx().request_repaint();
        return;
    }
    let Some((o, g)) = seen(d, id, ToolId::InteractiveFill) else { return };
    let (a, x, _) = g.axes(space(&o));
    let t = i.map_or(t, |i| if i == 0 { 0.0 } else if g.is_end(i) { 1.0 } else { g.on_line(g.stops[i].pos) });
    square(painter, d.to_screen(a + x * t), Some(c), true);
}

// ------------------------------------------------------------------------------- drawing

/// The square of a color node.
fn square(painter: &Painter, at: Pos2, color: Option<Color>, selected: bool) {
    let r = Rect::from_center_size(at, if selected { vec2(11.0, 11.0) } else { vec2(9.0, 9.0) });
    painter.rect_filled(r, 0.0, color.map_or(Color32::WHITE, |c| theme::to_c32(c.with_alpha(255))));
    painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Middle);
    if selected {
        painter.rect_stroke(r.expand(1.0), 0.0, Stroke::new(2.0, theme::FOCUS()), StrokeKind::Outside);
    }
}

/// The vectors of the selected objects' gradients, for the Interactive Fill and the Transparency
/// tools.
pub fn draw(painter: &Painter, d: &DocView, ts: &ToolState, tool: ToolId) {
    for id in &d.selection {
        let Some((o, g)) = seen(d, *id, tool) else { continue };
        let space = space(&o);
        let (start, x, _) = g.axes(space);
        let (a, b) = (d.to_screen(start), d.to_screen(start + x));
        let parts = parts(&g, space, tool);
        if let Some((_, q)) = parts.iter().find(|(k, _)| *k == Part::Side) {
            let q = d.to_screen(*q);
            painter.line_segment([a, q], Stroke::new(1.0, Color32::WHITE));
            painter.extend(egui::Shape::dashed_line(&[a, q], Stroke::new(1.0, Color32::BLACK), 4.0, 4.0));
        }
        painter.line_segment([a, b], Stroke::new(3.0, Color32::WHITE));
        painter.line_segment([a, b], Stroke::new(1.0, Color32::BLACK));
        // a bar across the line for a midpoint
        let v = b - a;
        let across = if v.length() > 1.0 { vec2(-v.y, v.x) / v.length() } else { vec2(0.0, 1.0) };
        for (k, q) in parts {
            let q = d.to_screen(q);
            match k {
                Part::Mid(_) => {
                    painter.line_segment([q - across * 6.0, q + across * 6.0], Stroke::new(4.0, Color32::BLACK));
                    painter.line_segment([q - across * 5.0, q + across * 5.0], Stroke::new(2.0, Color32::WHITE));
                }
                Part::Side => {
                    painter.circle(pos2(q.x, q.y), 4.5, Color32::WHITE, Stroke::new(1.0, Color32::BLACK));
                }
                Part::Start | Part::End | Part::Node(_) => {
                    let i = k.node(&g);
                    let on = tool == ToolId::InteractiveFill && i.is_some() && ts.fill_node == i.map(|i| (*id, i));
                    square(painter, q, i.and_then(|i| g.stops.get(i)).map(|s| s.color), on);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vector_core::style::GradientStop;

    const PAGE: Affine = Affine::scale_non_uniform(200.0, 100.0);

    /// Black, red, white: `at` is the place of the red one.
    fn three(at: f64) -> Gradient {
        let mut g = Gradient::linear(Color::BLACK, Color::WHITE);
        g.add_stop(at, Some(Color::rgb(255, 0, 0)));
        g
    }

    /// Where a part is on the page.
    fn place(g: &Gradient, part: Part) -> Point {
        parts(g, PAGE, ToolId::InteractiveFill).into_iter().find(|(k, _)| *k == part).unwrap_or_else(|| panic!("no {part:?}")).1
    }

    #[test]
    fn the_vector_has_its_nodes_midpoints_and_second_axis() {
        let g = three(0.25);
        let kinds: Vec<Part> = parts(&g, PAGE, ToolId::InteractiveFill).into_iter().map(|(k, _)| k).collect();
        assert_eq!(kinds, [Part::Mid(0), Part::Mid(1), Part::Side, Part::Start, Part::End, Part::Node(1)]);
        assert_eq!(place(&g, Part::Node(1)), Point::new(50.0, 50.0));
        assert_eq!(place(&g, Part::Mid(1)), Point::new(125.0, 50.0));
        // scaled proportionally there is no second axis to pull; a transparency has its ends only
        let g = Gradient { free_scale: false, ..g };
        assert!(parts(&g, PAGE, ToolId::InteractiveFill).iter().all(|(k, _)| *k != Part::Side));
        assert_eq!(parts(&g, PAGE, ToolId::Transparency).len(), 2);
        // accelerated, a node is where its color shows
        let g = Gradient { accel: 40.0, ..g };
        let p = place(&g, Part::Node(1));
        assert_eq!(g.color_at(p.x / 200.0), Color::rgb(255, 0, 0));
        assert!(p.x > 51.0 || p.x < 49.0);
    }

    #[test]
    fn stops_stored_out_of_order_have_their_squares_in_the_right_places() {
        let (red, green, blue) = (Color::rgb(255, 0, 0), Color::rgb(0, 255, 0), Color::rgb(0, 0, 255));
        let stops = vec![GradientStop::new(1.0, blue), GradientStop::new(0.25, green), GradientStop::new(0.0, red)];
        let shape = vector_core::object::RectShape { w: 200.0, h: 100.0, radii: [0.0; 4], corner: vector_core::object::CornerType::Round };
        let mut o = Object::new(7, vector_core::ObjKind::Rect(shape), Affine::IDENTITY, Default::default());
        o.style.fill = Fill::Gradient(Gradient { stops, ..Gradient::linear(red, blue) });
        let g = gradient(&o, ToolId::InteractiveFill).unwrap();
        let squares: Vec<(f64, Color)> = parts(&g, space(&o), ToolId::InteractiveFill).into_iter().filter_map(|(k, p)| Some((p.x.round(), g.stops[k.node(&g)?].color))).collect();
        assert_eq!(squares, [(0.0, red), (200.0, blue), (50.0, green)]);
    }

    #[test]
    fn nodes_slide_along_the_line_and_ends_turn_it() {
        let ctrl = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        let none = egui::Modifiers::default();
        let mut g = three(0.25);
        g.add_stop(0.5, Some(Color::rgb(0, 0, 255)));
        // off the line, the node goes to the nearest place on it; past its neighbor it is the next one
        assert_eq!(drag(&mut g, Part::Node(1), Point::new(150.0, 80.0), PAGE, none, 15.0), Part::Node(2));
        assert_eq!((g.stops[2].pos, g.stops[2].color), (0.75, Color::rgb(255, 0, 0)));
        assert_eq!(drag(&mut g, Part::Mid(0), Point::new(80.0, 40.0), PAGE, none, 15.0), Part::Mid(0));
        assert_eq!((g.stops[0].mid * 100.0).round(), 80.0);
        // an end goes to the pointer, and with Ctrl to the nearest step of the angle
        drag(&mut g, Part::End, Point::new(100.0, -10.0), PAGE, none, 15.0);
        assert!((place(&g, Part::End) - Point::new(100.0, -10.0)).hypot() < 1e-6);
        drag(&mut g, Part::End, Point::new(100.0, -10.0), PAGE, ctrl, 15.0);
        assert!((g.angle(PAGE) - 30.0).abs() < 1e-6, "{}", g.angle(PAGE));
        assert!(((place(&g, Part::End) - Point::new(0.0, 50.0)).hypot() - (100.0f64).hypot(60.0)).abs() < 1e-6);
        drag(&mut g, Part::Start, Point::new(10.0, 90.0), PAGE, ctrl, 45.0);
        assert!((g.angle(PAGE) / 45.0 - (g.angle(PAGE) / 45.0).round()).abs() < 1e-6);
    }

    #[test]
    fn a_new_fill_is_of_the_kind_chosen_and_one_dragged_again_keeps_its_colors() {
        let g = new_fill(GradientKind::Elliptical, Color::BLACK);
        assert_eq!((g.kind, g.start, g.end), (GradientKind::Elliptical, Point::new(0.5, 0.5), Point::new(1.0, 0.5)));
        let shape = vector_core::object::RectShape { w: 200.0, h: 100.0, radii: [0.0; 4], corner: vector_core::object::CornerType::Round };
        let mut o = Object::new(7, vector_core::ObjKind::Rect(shape), Affine::IDENTITY, Default::default());
        let (a, b) = (Point::new(20.0, 80.0), Point::new(80.0, 20.0));
        let g = dragged_fill(&o, GradientKind::Conical, Color::BLACK, a, b);
        assert_eq!(g.kind, GradientKind::Conical);
        // square on the page, whatever the shape of the object
        let (start, x, side) = g.axes(space(&o));
        assert!((start - a).hypot() < 1e-6 && (x - (b - a)).hypot() < 1e-6 && x.dot(side).abs() < 1e-6 && (x.hypot() - side.hypot()).abs() < 1e-6);
        o.style.fill = Fill::Gradient(Gradient { smooth: true, ..three(0.25) });
        let g = dragged_fill(&o, GradientKind::Conical, Color::WHITE, a, b);
        assert_eq!((g.kind, g.smooth, g.stops.len(), g.stops[1].pos), (GradientKind::Linear, true, 3, 0.25));
        assert!((g.axes(space(&o)).0 - a).hypot() < 1e-6);
    }
}
