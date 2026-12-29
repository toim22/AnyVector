//! Pointer and keyboard interaction of every tool in the drawing window.
//!
//! The canvas builds an [`Input`] each frame; [`handle_input`] routes it to the active tool.
//! Previews of drags in progress are drawn by `overlay`, which uses the same geometry
//! helpers (`creation_object`, `xform_affine`...) so what you see is what gets created.

use super::*;
use crate::commands::Cmd;
use egui::Pos2;
use kurbo::{BezPath, CubicBez, ParamCurve, Shape};
use vector_core::object::*;
use vector_core::path::{fit_freehand, polyline};
use vector_core::style::{Gradient, Transparency, VarWidth, WidthProfile};
use vector_core::text::TextKind;
use vector_core::{geom, ops};

/// Pointer state for one frame, in screen coordinates.
#[derive(Clone, Debug)]
pub struct Input {
    pub pos: Pos2,
    /// The pointer is over the drawing area.
    pub hovered: bool,
    pub pressed: bool,
    pub released: bool,
    pub down: bool,
    pub double: bool,
    pub secondary: bool,
    /// The right button is held / was let go this frame (right-button drags, #140).
    pub secondary_down: bool,
    pub secondary_released: bool,
    pub mods: egui::Modifiers,
    /// C is held (Bézier / Pen: the node being dragged becomes a cusp).
    pub key_c: bool,
    pub time: f64,
    pub dt: f64,
}

#[derive(Default)]
struct Out {
    tool: Option<ToolId>,
    flash: Option<String>,
    cmds: Vec<Cmd>,
    /// In-place text editing to start once the tool switch (which ends editing) is done.
    text_edit: Option<crate::docview::TextEdit>,
    /// The contour just made: the next one starts with its values.
    contour: Option<ContourEffect>,
}

pub fn handle_input(app: &mut AnyVectorApp, inp: &Input) {
    let Some(ai) = app.active else { return };
    if ai >= app.docs.len() {
        return;
    }
    let mut out = Out::default();
    {
        let tool = app.tool;
        let default_fill = app.default_fill;
        let ts = &mut app.ts;
        let s = &app.settings;
        let d = &mut app.docs[ai];
        ts.mods = inp.mods;
        let raw = d.to_doc(inp.pos);
        ts.hover_doc = inp.hovered.then_some(raw);
        if inp.pressed {
            ts.press = Some(inp.pos);
            ts.moved = false;
            ts.stamps.clear();
        }
        if let Some(p0) = ts.press {
            if (inp.pos - p0).length() > 3.0 {
                ts.moved = true;
            }
        }
        let mut cx = Cx { ts, d, s, tool, inp, out: &mut out, default_fill, raw };
        cx.run();
        if inp.released {
            cx.ts.press = None;
        }
    }
    if let Some(t) = out.tool {
        app.set_tool(t);
    }
    if let Some(te) = out.text_edit {
        if let Some(d) = app.docs.get_mut(ai) {
            d.text_edit = Some(te);
        }
    }
    if let Some(m) = out.flash {
        app.flash(m);
    }
    if let Some(c) = out.contour {
        app.settings.topts.contour = c;
    }
    for c in out.cmds {
        app.run(c);
    }
}

struct Cx<'a> {
    ts: &'a mut ToolState,
    d: &'a mut DocView,
    s: &'a Settings,
    tool: ToolId,
    inp: &'a Input,
    out: &'a mut Out,
    default_fill: Color,
    raw: Point,
}

/// Handle positions around a bounding box: 0 TL, 1 T, 2 TR, 3 R, 4 BR, 5 B, 6 BL, 7 L.
pub fn handle_point(bb: Rect, i: usize) -> Point {
    let (cx, cy) = ((bb.x0 + bb.x1) / 2.0, (bb.y0 + bb.y1) / 2.0);
    match i % 8 {
        0 => Point::new(bb.x0, bb.y0),
        1 => Point::new(cx, bb.y0),
        2 => Point::new(bb.x1, bb.y0),
        3 => Point::new(bb.x1, cy),
        4 => Point::new(bb.x1, bb.y1),
        5 => Point::new(cx, bb.y1),
        6 => Point::new(bb.x0, bb.y1),
        _ => Point::new(bb.x0, cy),
    }
}

/// The affine of an interactive transform in progress.
pub fn xform_affine(kind: Xform, start: Point, cur: Point, bb: Rect, center: Point, mods: egui::Modifiers, constrain_deg: f64) -> Affine {
    match kind {
        Xform::Move => {
            let mut dv = cur - start;
            if mods.ctrl {
                if dv.x.abs() > dv.y.abs() {
                    dv.y = 0.0;
                } else {
                    dv.x = 0.0;
                }
            }
            Affine::translate(dv)
        }
        Xform::Scale(h) => {
            let hp = handle_point(bb, h);
            let anchor = if mods.shift { bb.center() } else { handle_point(bb, (h + 4) % 8) };
            let d0 = hp - anchor;
            let d1 = (hp + (cur - start)) - anchor;
            let mut sx = 1.0;
            let mut sy = 1.0;
            if d0.x.abs() > 1e-9 && h != 1 && h != 5 {
                sx = d1.x / d0.x;
            }
            if d0.y.abs() > 1e-9 && h != 3 && h != 7 {
                sy = d1.y / d0.y;
            }
            if h % 2 == 0 {
                // corner handles keep the proportions
                let k = sx.abs().max(sy.abs());
                sx = k * if sx < 0.0 { -1.0 } else { 1.0 };
                sy = k * if sy < 0.0 { -1.0 } else { 1.0 };
            } else if mods.ctrl {
                // Ctrl on a side handle: scale in 100% steps (mirror)
                sx = sx.round();
                sy = sy.round();
                if sx == 0.0 {
                    sx = 1.0;
                }
                if sy == 0.0 {
                    sy = 1.0;
                }
            }
            let sx = if sx.abs() < 1e-4 { 1e-4 } else { sx };
            let sy = if sy.abs() < 1e-4 { 1e-4 } else { sy };
            Affine::translate(anchor.to_vec2()) * Affine::scale_non_uniform(sx, sy) * Affine::translate(-anchor.to_vec2())
        }
        Xform::Rotate => {
            let a0 = (start - center).atan2();
            let a1 = (cur - center).atan2();
            let mut a = a1 - a0;
            if mods.ctrl {
                let step = constrain_deg.max(1.0).to_radians();
                a = (a / step).round() * step;
            }
            Affine::rotate_about(a, center)
        }
        Xform::Free(m) => free_affine(m, center, cur, bb, mods, constrain_deg),
        Xform::Skew(h) => {
            let dv = cur - start;
            if h == 1 || h == 5 {
                let (moving, anchor) = if h == 1 { (bb.y0, bb.y1) } else { (bb.y1, bb.y0) };
                let den = moving - anchor;
                let k = if den.abs() > 1e-9 { dv.x / den } else { 0.0 };
                Affine::new([1.0, 0.0, k, 1.0, -k * anchor, 0.0])
            } else {
                let (moving, anchor) = if h == 3 { (bb.x1, bb.x0) } else { (bb.x0, bb.x1) };
                let den = moving - anchor;
                let k = if den.abs() > 1e-9 { dv.y / den } else { 0.0 };
                Affine::new([1.0, k, 0.0, 1.0, 0.0, -k * anchor])
            }
        }
    }
}

/// Free Transform tool: the transform dragged out from the point clicked (`center`): 0 rotates
/// by the angle of the drag line, 1 reflects across it, 2 scales, 3 skews.
pub fn free_affine(mode: u8, center: Point, cur: Point, bb: Rect, mods: egui::Modifiers, constrain_deg: f64) -> Affine {
    let v = cur - center;
    let c = center.to_vec2();
    let about = |a: Affine| Affine::translate(c) * a * Affine::translate(-c);
    let mut ang = v.atan2();
    if mods.ctrl {
        let step = constrain_deg.max(1.0).to_radians();
        ang = (ang / step).round() * step;
    }
    let (w, h) = (bb.width().max(1e-9), bb.height().max(1e-9));
    match mode {
        0 => Affine::rotate_about(ang, center),
        1 => {
            let (s, co) = (2.0 * ang).sin_cos();
            about(Affine::new([co, s, s, -co, 0.0, 0.0]))
        }
        3 => about(Affine::new([1.0, v.y / w, v.x / h, 1.0, 0.0, 0.0])),
        _ => {
            let mut sx = 1.0 + v.x / w;
            let mut sy = 1.0 + v.y / h;
            if mods.ctrl {
                let k = sx.abs().max(sy.abs());
                sx = k * sx.signum();
                sy = k * sy.signum();
            }
            let fix = |s: f64| if s.abs() < 1e-4 { 1e-4 } else { s };
            about(Affine::scale_non_uniform(fix(sx), fix(sy)))
        }
    }
}

/// Rectangle from a drag with Ctrl (constrain) and Shift (from center).
pub fn drag_rect(a: Point, b: Point, mods: egui::Modifiers) -> Rect {
    let mut dx = b.x - a.x;
    let mut dy = b.y - a.y;
    if mods.ctrl {
        let m = dx.abs().max(dy.abs());
        dx = m * if dx < 0.0 { -1.0 } else { 1.0 };
        dy = m * if dy < 0.0 { -1.0 } else { 1.0 };
    }
    if mods.shift {
        Rect::new(a.x - dx, a.y - dy, a.x + dx, a.y + dy).abs()
    } else {
        Rect::new(a.x, a.y, a.x + dx, a.y + dy).abs()
    }
}

/// The object a two-point drag would create (also used for the live preview).
pub fn creation_object(ts: &ToolState, s: &Settings, tool: ToolId, a: Point, b: Point, mods: egui::Modifiers, id: ObjId) -> Option<Object> {
    let r = drag_rect(a, b, mods);
    if r.width() < 0.01 && r.height() < 0.01 {
        return None;
    }
    let (w, h) = (r.width().max(0.01), r.height().max(0.01));
    let tr = Affine::translate((r.x0, r.y0));
    let style = ts.new_style();
    let kind = match tool {
        ToolId::Rectangle => ObjKind::Rect(RectShape {
            w,
            h,
            radii: s.rect_radii,
            corner: match s.rect_corner {
                1 => CornerType::Scallop,
                2 => CornerType::Chamfer,
                _ => CornerType::Round,
            },
        }),
        ToolId::Ellipse => ObjKind::Ellipse(EllipseShape {
            w,
            h,
            kind: match s.ellipse_kind {
                1 => EllipseKind::Pie,
                2 => EllipseKind::Arc,
                _ => EllipseKind::Ellipse,
            },
            start: s.ellipse_start,
            end: s.ellipse_end,
            clockwise: s.ellipse_clockwise,
        }),
        ToolId::Polygon => ObjKind::Polygon(PolygonShape { w, h, sides: s.polygon_sides.max(3), kind: PolygonKind::Polygon, sharpness: 0.0, nodes: Default::default() }),
        ToolId::Star => ObjKind::Polygon(PolygonShape { w, h, sides: s.star_points.max(3), kind: PolygonKind::Star, sharpness: s.star_sharpness, nodes: Default::default() }),
        ToolId::Spiral => ObjKind::Spiral(SpiralShape { w, h, revolutions: s.spiral_revs.max(1) as f64, logarithmic: s.spiral_log, expansion: s.spiral_expansion }),
        ToolId::CommonShapes => ObjKind::Path(shapes::common_shape(ts.common_shape, w, h)),
        ToolId::Table => ObjKind::Table(TableObj::new(s.table_rows.max(1) as usize, s.table_cols.max(1) as usize, w, h)),
        ToolId::GraphPaper => {
            let cols = s.graph_cols.max(1) as usize;
            let rows = s.graph_rows.max(1) as usize;
            let (cw, ch) = (w / cols as f64, h / rows as f64);
            let mut kids = vec![];
            let mut k = 1;
            for rr in 0..rows {
                for cc in 0..cols {
                    let cell = Object::new(
                        id + k,
                        ObjKind::Rect(RectShape { w: cw, h: ch, radii: [0.0; 4], corner: CornerType::Round }),
                        Affine::translate((r.x0 + cc as f64 * cw, r.y0 + rr as f64 * ch)),
                        style.clone(),
                    );
                    k += 1;
                    kids.push(cell);
                }
            }
            return Some(Object::new(id, ObjKind::Group(kids), Affine::IDENTITY, Style::default()));
        }
        ToolId::TwoPointLine => {
            let (a, b) = constrain_line(a, b, mods, s.constrain_angle);
            let mut st = style;
            st.fill = Fill::None;
            return Some(Object::new(id, ObjKind::Path(polyline(&[a, b], false)), Affine::IDENTITY, st));
        }
        _ => return None,
    };
    let mut o = Object::new(id, kind, tr, style);
    if tool == ToolId::Table {
        o.style.fill = Fill::None;
    }
    Some(o)
}

/// Constrain a line to multiples of the constrain angle (Ctrl).
pub fn constrain_line(a: Point, b: Point, mods: egui::Modifiers, constrain_deg: f64) -> (Point, Point) {
    if !mods.ctrl {
        return (a, b);
    }
    let v = b - a;
    let len = v.hypot();
    let step = constrain_deg.max(1.0).to_radians();
    let ang = (v.atan2() / step).round() * step;
    (a, a + Vec2::new(ang.cos(), ang.sin()) * len)
}

/// Object for the three-point tools (rectangle, ellipse, curve) once the third point is known.
pub fn three_point_object(ts: &ToolState, tool: ToolId, a: Point, b: Point, c: Point, id: ObjId) -> Option<Object> {
    let v = b - a;
    let len = v.hypot();
    if len < 1e-6 {
        return None;
    }
    let ang = v.atan2();
    let dir = v / len;
    let normal = Vec2::new(-dir.y, dir.x);
    let hgt = (c - a).dot(normal);
    let style = ts.new_style();
    match tool {
        ToolId::Rect3 => {
            if hgt.abs() < 1e-6 {
                return None;
            }
            let tr = Affine::translate(a.to_vec2()) * Affine::rotate(ang) * Affine::translate((0.0, hgt.min(0.0)));
            Some(Object::new(id, ObjKind::Rect(RectShape { w: len, h: hgt.abs(), radii: [0.0; 4], corner: CornerType::Round }), tr, style))
        }
        ToolId::Ellipse3 => {
            if hgt.abs() < 1e-6 {
                return None;
            }
            let h = hgt.abs() * 2.0;
            let tr = Affine::translate(a.to_vec2()) * Affine::rotate(ang) * Affine::translate((0.0, -h / 2.0));
            Some(Object::new(id, ObjKind::Ellipse(EllipseShape { w: len, h, kind: EllipseKind::Ellipse, start: 90.0, end: 90.0, clockwise: false }), tr, style))
        }
        ToolId::ThreePointCurve => {
            // quadratic through c at t = 0.5, raised to a cubic
            let q = Point::new(2.0 * c.x - 0.5 * (a.x + b.x), 2.0 * c.y - 0.5 * (a.y + b.y));
            let c1 = a + (q - a) * (2.0 / 3.0);
            let c2 = b + (q - b) * (2.0 / 3.0);
            let mut na = Node::corner(a);
            na.c_out = c1;
            na.line_out = false;
            let mut nb = Node::corner(b);
            nb.c_in = c2;
            let np = NodePath { subpaths: vec![SubPath { nodes: vec![na, nb], closed: false }] };
            let mut st = style;
            st.fill = Fill::None;
            Some(Object::new(id, ObjKind::Path(np), Affine::IDENTITY, st))
        }
        _ => None,
    }
}

/// Uniform cubic B-spline through control points (clamped at both ends), as Bézier nodes.
pub fn bspline_path(ctrl: &[Point], closed: bool) -> NodePath {
    if ctrl.len() < 3 {
        return polyline(ctrl, closed);
    }
    let mut p: Vec<Point> = vec![];
    if closed {
        p.extend_from_slice(ctrl);
        p.extend_from_slice(&ctrl[..3]);
    } else {
        p.push(ctrl[0]);
        p.push(ctrl[0]);
        p.extend_from_slice(ctrl);
        p.push(*ctrl.last().unwrap());
        p.push(*ctrl.last().unwrap());
    }
    let mut bp = BezPath::new();
    for i in 0..p.len() - 3 {
        let (p0, p1, p2, p3) = (p[i].to_vec2(), p[i + 1].to_vec2(), p[i + 2].to_vec2(), p[i + 3].to_vec2());
        let b0 = (p0 + p1 * 4.0 + p2) / 6.0;
        let b1 = (p1 * 2.0 + p2) / 3.0;
        let b2 = (p1 + p2 * 2.0) / 3.0;
        let b3 = (p1 + p2 * 4.0 + p3) / 6.0;
        if i == 0 {
            bp.move_to(b0.to_point());
        }
        bp.curve_to(b1.to_point(), b2.to_point(), b3.to_point());
    }
    if closed {
        bp.close_path();
    }
    NodePath::from_bez(&bp)
}

/// Normalized fill-space coordinates of a document point for an object (gradients, transparency).
pub fn fill_uv(o: &Object, p: Point) -> Point {
    let space = vector_render::Renderer::fill_space(o, &o.world_path());
    space.inverse() * p
}

/// The bounding box envelope / distort handles refer to (geometry before warps).
pub fn warp_bbox(o: &Object) -> Rect {
    (o.transform * o.local_path()).bounding_box()
}

/// Where a point of the geometry before the perspective is drawn, and the way back (#189).
pub fn on_plane(o: &Object, p: Point) -> Point {
    o.perspective_map().map_or(p, |m| m.apply(p))
}

fn off_plane(o: &Object, p: Point) -> Point {
    o.perspective_map().and_then(|m| m.unapply(p)).unwrap_or(p)
}

pub const ENVELOPE_BASE: [(f64, f64); 8] = [(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (1.0, 0.5), (1.0, 1.0), (0.5, 1.0), (0.0, 1.0), (0.0, 0.5)];

pub fn envelope_handle(bb: Rect, env: &EnvelopeEffect, i: usize) -> Point {
    let (u, v) = ENVELOPE_BASE[i];
    let h = env.handles[i];
    Point::new(bb.x0 + (u + h.x) * bb.width(), bb.y0 + (v + h.y) * bb.height())
}

impl<'a> Cx<'a> {
    fn tol(&self) -> f64 {
        self.d.doc_len(5.0)
    }

    fn screen_dist(&self, a: Point, b: Point) -> f32 {
        (self.d.to_screen(a) - self.d.to_screen(b)).length()
    }

    fn hit(&self, p: Point) -> Option<ObjId> {
        // one source of truth: Settings::treat_as_filled (#96)
        let filled = self.s.treat_as_filled;
        // editing a PowerClip: its contents are what a click picks (#111)
        if let Some(pc) = self.d.editing_powerclip().and_then(|id| self.d.doc.find(id)) {
            return self.d.doc.powerclip_child_at(pc, p, self.tol(), filled);
        }
        let id = if self.s.edit_across_layers {
            self.d.doc.hit_test(self.d.page, p, self.tol(), filled)?
        } else {
            // Objects docker ▸ Options ▸ Edit Across Layers off: only the active layer is editable
            let (pi, li) = self.d.active_loc();
            let l = self.d.doc.pages.get(pi)?.layers.get(li)?;
            if !l.visible || l.locked {
                return None;
            }
            l.objects.iter().rev().find(|o| o.visible && self.d.doc.hit_object(o, p, self.tol(), filled)).map(|o| o.id)?
        };
        // in focus mode only the objects in focus can be picked
        (self.d.focus.is_empty() || self.d.focus.contains(&id)).then_some(id)
    }

    /// Every object [`Cx::hit`] could pick at `p`, topmost first (Alt+click walks them, #139).
    fn hit_all(&self, p: Point) -> Vec<ObjId> {
        let filled = self.s.treat_as_filled;
        let mut ids = if self.s.edit_across_layers {
            self.d.doc.hit_list(self.d.page, p, self.tol(), filled)
        } else {
            let (pi, li) = self.d.active_loc();
            match self.d.doc.pages.get(pi).and_then(|pg| pg.layers.get(li)) {
                Some(l) if l.visible && !l.locked => l.objects.iter().rev().filter(|o| o.visible && self.d.doc.hit_object(o, p, self.tol(), filled)).map(|o| o.id).collect(),
                _ => vec![],
            }
        };
        if !self.d.focus.is_empty() {
            ids.retain(|id| self.d.focus.contains(id));
        }
        ids
    }

    /// The shadow of `id` that `p` is on, when `p` isn't on the object itself (#106).
    fn shadow_part(&self, id: ObjId, p: Point) -> Option<ShadowPart> {
        let o = self.d.doc.find(id)?;
        let filled = self.s.treat_as_filled;
        // (its contour and its extrusion lie over them)
        if self.d.doc.hit_body(o, p, self.tol(), filled) || vector_core::contour::hit(o, p, self.tol()) || vector_core::extrude::hit(o, p, self.tol()) {
            return None;
        }
        self.d.doc.shadow_at(o, p, self.tol(), filled)
    }

    /// The objects a marquee selects (only the active layer's without Edit Across Layers).
    fn in_rect(&self, r: Rect, touching: bool) -> Vec<ObjId> {
        // editing a PowerClip: the marquee selects among its contents (#111)
        if let Some(pc) = self.d.editing_powerclip().and_then(|id| self.d.doc.find(id)) {
            return self.d.doc.powerclip_contents_in_rect(pc, r, touching);
        }
        let mut ids = self.d.doc.objects_in_rect(self.d.page, r, touching);
        if !self.s.edit_across_layers {
            let (pi, li) = self.d.active_loc();
            ids.retain(|id| self.d.doc.locate(*id).is_some_and(|(p, l, _)| (p, l) == (pi, li)));
        }
        ids
    }

    /// PowerClip contents an Alt+click picks instead of the PowerClip under the pointer (#111):
    /// the contents under the pointer (selected without entering the PowerClip).
    /// None off a PowerClip, where Alt+click keeps its own meaning.
    fn powerclip_pick(&self, p: Point) -> Option<ObjId> {
        let top = self.hit(p)?;
        let o = self.d.doc.find(top)?;
        if o.locked || !matches!(o.kind, ObjKind::PowerClip { .. }) {
            return None;
        }
        self.d.doc.powerclip_content_at(o, p, self.tol(), self.s.treat_as_filled)
    }

    /// The objects under `p` a Ctrl+click goes down through (#151, #149): the object
    /// [`Cx::hit`] picks, the object of that group or blend under the pointer, and so on (see
    /// `Document::chain_at`). Empty off every object.
    fn pick_chain(&self, p: Point) -> Vec<ObjId> {
        let Some(o) = self.hit(p).and_then(|id| self.d.doc.find(id)) else { return vec![] };
        self.d.doc.chain_at(o, p, self.tol(), self.s.treat_as_filled)
    }

    /// Is `p` on `o`, an object inside another one? (The path of a blend picks on its outline
    /// only, as in `Document::child_at`.)
    fn on_inner(&self, o: &Object, p: Point) -> bool {
        let path = vector_core::blend_path::part_of(&self.d.doc, o.id).is_some_and(|(_, part)| part == BlendPart::Path);
        o.visible && self.d.doc.hit_object(o, p, self.tol(), self.s.treat_as_filled && !path)
    }

    /// A selected object inside the object under `p`, when `p` is on it: an object of a group
    /// or a blend picked with Ctrl+click (#151, #149), a part of a blend clicked or shown on its own
    /// (#145), PowerClip contents picked with Alt+click (#111). A press there goes on with it (a
    /// drag moves it, not what it is in).
    fn selected_inside(&self, p: Point) -> Option<ObjId> {
        let top = self.hit(p)?;
        let o = self.d.doc.find(top)?;
        self.d.selection.iter().copied().find(|id| *id != top && o.find(*id).is_some_and(|c| self.on_inner(c, p)))
    }

    /// What a Ctrl+click at `p` selects inside a group or a blend (#151, #149), one level per
    /// click: the object just below the deepest object under the pointer that is
    /// selected or holds something selected. So the first Ctrl+click on a group picks its object
    /// under the pointer, the next one goes inside that object if it is a group too, and with an
    /// object of a group selected a Ctrl+click on another object of that group picks that one.
    /// At the bottom, the object there. None off a group or a blend: there a Ctrl+click is a
    /// plain click (on a PowerClip it enters it, #111).
    fn inside_pick(&self, p: Point) -> Option<ObjId> {
        let chain = self.pick_chain(p);
        if chain.len() < 2 {
            return None;
        }
        let sel: std::collections::HashSet<ObjId> = self.d.selection.iter().copied().collect();
        let holds = |c: ObjId| {
            let mut any = false;
            if let Some(o) = self.d.doc.find(c) {
                o.walk(&mut |x| any |= sel.contains(&x.id));
            }
            any
        };
        Some(match chain.iter().rposition(|c| holds(*c)) {
            Some(k) => chain[(k + 1).min(chain.len() - 1)],
            None => chain[1],
        })
    }

    /// A Ctrl+click (Ctrl+Shift+click with `add`) picked `id` inside a group or a blend: it is
    /// selected (added, or taken off when it is selected already), and a drag goes on to move the
    /// selection.
    fn select_inside(&mut self, id: ObjId, add: bool, p: Point) {
        let before = self.d.selection.clone();
        if add && before.contains(&id) {
            self.d.selection.retain(|x| *x != id);
        } else if add {
            self.add_inside(id);
        } else if !before.contains(&id) {
            self.d.selection = vec![id];
        }
        if self.d.selection != before {
            self.d.rotate_mode = false;
        }
        self.d.shadow_sel = None;
        self.d.node_sel.clear();
        self.ts.was_selected = false;
        if self.d.selection.contains(&id) {
            if let Some(bb) = self.d.shown_selection_bounds() {
                self.ts.drag = Drag::Transform { kind: Xform::Move, start: p, bb, ids: self.d.selection.clone(), center: bb.center() };
                self.ts.cur = p;
                self.ts.copy_on_drop = false;
            }
        }
    }

    /// Add `id` to the selection in place of what holds it and what is inside it: an object and
    /// the group it is in are never both selected (a move would move it twice).
    fn add_inside(&mut self, id: ObjId) {
        let doc = &self.d.doc;
        let mut drop = std::collections::HashSet::new();
        if let Some(o) = doc.find(id) {
            o.walk(&mut |x| {
                drop.insert(x.id);
            });
        }
        let mut cur = id;
        while let Some(parent) = doc.parent_of(cur) {
            drop.insert(parent);
            cur = parent;
        }
        self.d.selection.retain(|x| !drop.contains(x));
        self.d.selection.push(id);
    }

    /// A plain click on a control of the blend selected, or of the blend one of whose parts is
    /// selected: that control, its start, end, path or a split object (#149). Its grip on the
    /// canvas picks it too. A click elsewhere on that blend while one of its parts is selected:
    /// the blend again. The controls are not objects of their own: they live in the
    /// blend, so the blend is selected first (or Ctrl+click goes straight to a control).
    fn blend_control_pick(&self, p: Point) -> Option<ObjId> {
        let [id] = self.d.selection.as_slice() else { return None };
        let doc = &self.d.doc;
        let blend = if vector_core::blend_path::blend_of(doc, *id).is_some() { *id } else { vector_core::blend_path::part_of(doc, *id)?.0 };
        if let Some((_, c)) = crate::blendpath::grip_at(self.d, self.inp.pos) {
            return Some(c);
        }
        let chain = self.pick_chain(p);
        let i = chain.iter().position(|c| *c == blend)?;
        match chain.get(i + 1) {
            Some(c) => Some(*c),
            None => (blend != *id).then_some(blend),
        }
    }

    /// The PowerClip a Ctrl+click at `p` enters for editing (#111): the PowerClip under the
    /// pointer, for a plain Ctrl+click of the Pick tool. With the Windows modifier keys Ctrl is
    /// Duplicate, and a Ctrl+click enters nothing.
    fn ctrl_click_powerclip(&self, p: Point, mods: egui::Modifiers) -> Option<ObjId> {
        if self.tool != ToolId::Pick || !mods.ctrl || mods.shift || mods.alt || self.s.windows_modifiers {
            return None;
        }
        let id = self.hit(p)?;
        let o = self.d.doc.find(id)?;
        (!o.locked && matches!(o.kind, ObjKind::PowerClip { .. })).then_some(id)
    }

    /// Enter the PowerClip `id` to edit its contents; the content object clicked (under `at`) is
    /// selected.
    fn enter_powerclip(&mut self, id: ObjId, at: Point) {
        self.d.focus = vec![id];
        self.d.selection.clear();
        self.d.node_sel.clear();
        self.d.rotate_mode = false;
        self.d.cache.key = 0;
        if let Some(c) = self.hit(at) {
            self.d.selection = vec![c];
        }
    }

    fn snap(&mut self, p: Point, exclude: &[ObjId]) -> Point {
        let own = super::dimension::spot_near(self.d, self.s, self.tool, p);
        let (q, label, lines) = snap_point_ex(self.d, self.s, p, exclude, own);
        self.ts.snap_mark = label.map(|l| (q, l));
        self.ts.guide_lines = lines;
        q
    }

    /// Snap the rotation center being dragged: like any point, but the selection's own geometry
    /// counts too (its nodes, the corners, midpoints and center of each object and of the
    /// whole selection).
    fn snap_rot_center(&mut self, p: Point) -> Point {
        let (q, label, lines) = snap_point_ex(self.d, self.s, p, &[], None);
        let (q, label, lines) = match self.d.rot_center_snap(self.s, p) {
            Some((own, l)) if label.is_none() || (own - p).hypot() < (q - p).hypot() => (own, Some(l), vec![]),
            _ => (q, label, lines),
        };
        self.ts.snap_mark = label.map(|l| (q, l));
        self.ts.guide_lines = lines;
        q
    }

    fn mods(&self) -> egui::Modifiers {
        self.inp.mods
    }

    /// Auto-join distance (Options ▸ Freehand/Bézier tool), in screen pixels.
    fn auto_join_px(&self) -> f64 {
        self.s.auto_join.max(1.0)
    }

    /// The end of the selected curve a curve started at `p` continues (see [`join_target`]).
    fn join_at(&self, p: Point) -> Option<(ObjId, bool, Point)> {
        super::join_target(self.d, p, self.auto_join_px())
    }

    /// While continuing a curve: the other end of the joined subpath when `p` is on it (ending
    /// there closes the curve).
    fn joined_close_at(&self, p: Point) -> Option<Point> {
        let f = super::joined_far_end(self.d, self.ts.join?)?;
        ((self.screen_dist(f, p) as f64) < self.auto_join_px()).then_some(f)
    }

    fn run(&mut self) {
        let p = self.raw;
        if !self.ts.ls_pending.is_empty() && self.tool != ToolId::LiveSketch {
            self.commit_livesketch();
        }
        if !self.ts.drag.is_none() || self.ts.press.is_none() {
            // keep the pointer position current for previews of multi-click tools
            if self.ts.drag.is_none() {
                let excl = self.d.selection.clone();
                let use_snap = !matches!(self.tool, ToolId::Pick | ToolId::Shape | ToolId::Zoom | ToolId::Pan);
                self.ts.cur = if use_snap && self.inp.hovered { self.snap(p, &excl) } else { p };
                if !use_snap {
                    self.ts.snap_mark = None;
                    self.ts.guide_lines.clear();
                }
            }
        }
        if self.inp.secondary {
            self.secondary();
        }
        if self.ts.right_drag.is_some() {
            self.right_drag();
            return;
        }
        if self.ts.pick_target.is_some() {
            if self.inp.pressed {
                self.pick_target_click();
            }
            return;
        }
        if let (Some(m), true) = (self.ts.markup, self.ts.drag.is_none()) {
            if self.inp.pressed {
                if m == 0 {
                    self.ts.markup = None;
                    self.add_comment(0, vec![p]);
                } else {
                    self.ts.drag = Drag::Markup { points: vec![p] };
                    self.ts.cur = p;
                }
            }
            return;
        }
        if self.ts.pattern_area.is_some() && self.ts.drag.is_none() {
            if self.inp.pressed {
                self.ts.drag = Drag::PatternArea { start: p };
                self.ts.cur = p;
            }
            return;
        }
        if self.inp.pressed {
            self.press();
        }
        if self.inp.down && self.ts.press.is_some() && !self.inp.pressed {
            self.drag();
        }
        if self.inp.released && self.ts.press.is_some() {
            self.release();
        }
        if self.inp.double {
            self.double_click();
        }
    }

    // ------------------------------------------------------------------------------ press

    fn press(&mut self) {
        let p = self.raw;
        use ToolId::*;
        if self.tool == Table && self.table_press() {
            return;
        }
        // (drawing or zooming leaves the selected guidelines alone)
        if matches!(self.tool, FreehandPick | Shape) && !self.mods().shift {
            crate::guides::clear(self.d);
        }
        match self.tool {
            Pick | FreeTransform => self.pick_press(),
            FreehandPick => self.ts.drag = Drag::Lasso { points: vec![p] },
            Shape => self.shape_press(),
            Smooth | Smear | Twirl | AttractRepel | Smudge | Roughen => {
                if self.d.selection.is_empty() {
                    if let Some(id) = self.hit(p) {
                        self.d.selection = vec![id];
                    }
                }
                self.ts.drag = Drag::Brush { last: p, started: false };
            }
            Crop => {
                let s = self.snap(p, &[]);
                self.ts.drag = Drag::Create { start: s };
            }
            Knife if self.s.topts.knife_mode == 1 => self.ts.drag = Drag::Stroke { points: vec![p], times: vec![self.inp.time] },
            Knife if self.s.topts.knife_mode == 2 => {
                let s = self.snap(p, &[]);
                if self.ts.stage.last().map(|l| self.screen_dist(*l, s) > 2.0).unwrap_or(true) {
                    self.ts.stage.push(s);
                }
            }
            VariableOutline => self.var_outline_press(),
            ParallelDim | HvDim if self.s.topts.dim_successive && self.ts.stage.is_empty() && self.ts.dim_chain.is_some() => {
                // Successive dimensioning: each click measures from the end of the last dimension
                let s = self.snap(p, &[]);
                if let Some((last, off)) = self.ts.dim_chain {
                    if (s - last).hypot() > 1e-6 {
                        self.add_dimension(vec![last, s, s + off]);
                    }
                }
            }
            Knife | Zoom | Rectangle | Ellipse | Polygon | Star | Spiral | GraphPaper | CommonShapes | Table | TwoPointLine | Impact => {
                let s = if self.tool == Zoom || self.tool == Knife { p } else { self.snap(p, &[]) };
                self.ts.drag = Drag::Create { start: s };
                self.ts.cur = s;
            }
            Pan => self.ts.drag = Drag::Pan { last: self.inp.pos },
            VirtualDelete => self.virtual_delete(p),
            Eraser | Freehand | LiveSketch | SmartDrawing | ArtisticMedia | PainterlyBrush => {
                let s = if self.tool == Freehand { self.snap(p, &[]) } else { p };
                self.ts.drag = Drag::Stroke { points: vec![s], times: vec![self.inp.time] };
            }
            Bezier | Pen => self.bezier_press(),
            BSpline => {
                let s = self.snap(p, &[]);
                if self.ts.curve.len() >= 3 && self.screen_dist(self.ts.curve[0].p, s) <= 6.0 {
                    let pts: Vec<Point> = self.ts.curve.iter().map(|n| n.p).collect();
                    self.ts.curve.clear();
                    let np = bspline_path(&pts, true);
                    add_curve(self.ts, self.d, np, "Create B-Spline");
                    return;
                }
                self.ts.curve.push(Node::corner(s));
                self.ts.bspline = true;
            }
            Polyline => {
                let mut s = self.snap(p, &[]);
                if self.ts.curve.is_empty() {
                    // Auto-join: starting on an end of the selected curve continues it
                    self.ts.join = self.join_at(s).map(|(id, at_end, q)| {
                        s = q;
                        (id, at_end)
                    });
                } else if let Some(f) = self.joined_close_at(s) {
                    // ending on the other end of the joined curve closes it
                    let mut nodes = std::mem::take(&mut self.ts.curve);
                    nodes.push(Node::corner(f));
                    commit_curve(self.ts, self.d, nodes, true, "Create Polyline");
                    return;
                }
                if self.ts.join.is_none() && self.ts.curve.len() >= 2 && self.screen_dist(self.ts.curve[0].p, s) <= 6.0 {
                    let mut nodes = std::mem::take(&mut self.ts.curve);
                    if let Some(l) = nodes.last_mut() {
                        l.line_out = true;
                    }
                    let np = NodePath { subpaths: vec![SubPath { nodes, closed: true }] };
                    add_curve(self.ts, self.d, np, "Create Polyline");
                    return;
                }
                self.ts.curve.push(Node::corner(s));
                self.ts.drag = Drag::Stroke { points: vec![s], times: vec![self.inp.time] };
            }
            ThreePointCurve | Rect3 | Ellipse3 => {
                let s = self.snap(p, &[]);
                if self.ts.stage.len() == 2 {
                    let (a, b) = (self.ts.stage[0], self.ts.stage[1]);
                    let id = self.d.doc.new_id();
                    if let Some(o) = three_point_object(self.ts, self.tool, a, b, s, id) {
                        self.d.add_objects(&format!("Create {}", self.tool.name()), vec![o]);
                    }
                    self.ts.stage.clear();
                } else {
                    self.ts.drag = Drag::Create { start: s };
                }
            }
            Text => self.text_press(),
            ParallelDim | HvDim | Callout => {
                let s = self.snap(p, &[]);
                if self.ts.stage.len() == 2 {
                    let mut pts = self.ts.stage.clone();
                    pts.push(s);
                    self.add_dimension(pts);
                    self.ts.stage.clear();
                } else {
                    self.ts.drag = Drag::Create { start: s };
                }
            }
            AngularDim => {
                let s = self.snap(p, &[]);
                self.ts.stage.push(s);
                if self.ts.stage.len() == 4 {
                    let pts = std::mem::take(&mut self.ts.stage);
                    self.add_dimension(pts);
                }
            }
            SegmentDim => {
                let s = self.snap(p, &[]);
                if self.ts.stage.len() == 2 {
                    let mut pts = self.ts.stage.clone();
                    pts.push(s);
                    self.add_dimension(pts);
                    self.ts.stage.clear();
                } else if let Some((a, b)) = self.segment_at(p) {
                    self.ts.stage = vec![a, b];
                } else {
                    self.out.flash = Some("Click a segment of a curve to measure it".into());
                }
            }
            StraightConnector | RightAngleConnector | RoundedConnector => {
                let from = self.attach_at(p);
                let start = from.map(|f| f.2).unwrap_or_else(|| self.snap(p, &[]));
                self.ts.drag = Drag::Connector { start, from: from.map(|f| (f.0, f.1)) };
                self.ts.cur = start;
            }
            EditAnchor => self.edit_anchor_press(),
            Transparency | InteractiveFill if crate::fountain::part_at(self.d, self.tool, p).is_some() => {
                if let Some((obj, part)) = crate::fountain::part_at(self.d, self.tool, p) {
                    crate::fountain::press(self.d, self.ts, obj, part);
                    self.ts.drag = Drag::GradientHandle { obj, part, moved: false };
                    self.ts.cur = p;
                }
            }
            Extrude if super::extrude::grab(self.d, p).is_some() => {
                self.ts.drag = super::extrude::grab(self.d, p).map_or(Drag::None, Drag::Extrude);
                self.ts.cur = p;
            }
            DropShadow | InnerShadow | BlockShadow | Contour | Distort | Extrude | Transparency | InteractiveFill => {
                // dragging from an object makes its effect anew: not from its shadow (#106)
                let line = (self.tool == InteractiveFill).then(|| crate::fountain::pressed_line(self.d, p)).flatten();
                self.ts.fill_node = None;
                let target = line.or_else(|| self.hit(p).filter(|id| self.shadow_part(*id, p).is_none())).or_else(|| self.d.selection.first().copied().filter(|id| self.d.doc.find(*id).map(|o| self.d.doc.bounds_of(o).inflate(self.tol(), self.tol()).contains(p)).unwrap_or(false)));
                match target {
                    Some(id) => {
                        self.ts.drag = if self.tool == Extrude { Drag::Extrude(super::extrude::press(self.d, id, p)) } else { Drag::Effect { start: p, obj: id } };
                        self.d.selection = vec![id];
                        self.ts.cur = p;
                    }
                    None => {
                        self.d.selection.clear();
                    }
                }
            }
            Blend => {
                if let Some(id) = self.hit(p) {
                    self.ts.drag = Drag::Blend { from: id, start: p };
                    self.ts.cur = p;
                }
            }
            Envelope => self.envelope_press(),
            ColorEyedropper => self.color_eyedropper(false),
            AttributesEyedropper => self.attributes_eyedropper(),
            MeshFill => self.mesh_fill_click(),
            SmartFill => self.smart_fill(),
        }
    }

    fn pick_press(&mut self) {
        let p = self.raw;
        let pos = self.inp.pos;
        // a click on a guideline selects it, a second one shows its rotation handles, a drag moves
        // or turns it (#190)
        if crate::guides::over(self.d, pos).is_some() {
            let covered = self.hit(p).is_some();
            if let Some((drag, was)) = crate::guides::press(self.d, pos, self.mods().shift, covered) {
                self.ts.drag = drag;
                self.ts.cur = p;
                self.ts.was_selected = was;
                self.ts.copy_on_drop = false;
                return;
            }
        }
        if !self.mods().shift {
            crate::guides::clear(self.d);
        }
        // rotate mode: the rotation center marker moves (issue 79)
        if self.d.rotate_mode && self.tool == ToolId::Pick {
            if let Some(c) = self.d.rotation_center() {
                if (self.d.to_screen(c) - pos).length() <= 7.0 {
                    self.ts.drag = Drag::RotCenter;
                    self.ts.cur = p;
                    return;
                }
            }
        }
        if let Some(bb) = self.d.shown_selection_bounds() {
            let e = self.d.doc_len(6.0);
            let eb = bb.inflate(e, e);
            for i in 0..8 {
                let hp = self.d.to_screen(handle_point(eb, i));
                if (hp - pos).length() <= 6.0 {
                    let kind = if self.d.rotate_mode || self.tool == ToolId::FreeTransform {
                        if i % 2 == 0 {
                            Xform::Rotate
                        } else {
                            Xform::Skew(i)
                        }
                    } else {
                        Xform::Scale(i)
                    };
                    let center = if matches!(kind, Xform::Rotate) { self.d.rotation_center().unwrap_or(bb.center()) } else { bb.center() };
                    self.ts.drag = Drag::Transform { kind, start: p, bb, ids: self.d.selection.clone(), center };
                    self.ts.cur = p;
                    self.ts.copy_on_drop = false;
                    return;
                }
            }
        }
        let m = self.mods();
        // Ctrl+click selects inside a group or a blend, one level per click; Ctrl+Shift+click adds
        // such an object or takes it off (#151, #149). With the Windows modifier keys Ctrl is
        // Duplicate, and a Ctrl+click stays a plain click.
        if self.tool == ToolId::Pick && m.ctrl && !m.alt && !self.s.windows_modifiers {
            if let Some(id) = self.inside_pick(p) {
                self.select_inside(id, m.shift, p);
                return;
            }
        }
        // what a press picks instead of the object under the pointer: with Alt, PowerClip
        // contents (#111); else a control of the blend selected, or an object selected inside it
        let clip_pick = if m.alt {
            self.powerclip_pick(p)
        } else {
            let control = if self.tool == ToolId::Pick && !m.shift { self.blend_control_pick(p) } else { None };
            control.or_else(|| self.selected_inside(p))
        };
        let hit = clip_pick.or_else(|| self.hit(p));
        // Free Transform: the selection turns around the point clicked
        if self.tool == ToolId::FreeTransform && !self.d.selection.is_empty() && hit.map_or(true, |id| self.d.selection.contains(&id)) {
            if let Some(bb) = self.d.shown_selection_bounds() {
                let t = &self.s.topts;
                self.ts.ft_center = Some(p);
                self.ts.drag = Drag::Transform { kind: Xform::Free(t.ft_mode.min(3)), start: p, bb, ids: self.d.selection.clone(), center: p };
                self.ts.cur = p;
                self.ts.copy_on_drop = t.ft_duplicate;
                return;
            }
        }
        let shift = self.mods().shift;
        // Alt+click selects the object behind (Shift+Alt adds it) (#139)
        // ...except on a PowerClip, where Alt+click selects the contents under the pointer
        // (#111); once those are selected, Alt+click goes on down the stack
        let clip_content = clip_pick.is_some_and(|c| self.d.selection != [c]);
        if self.mods().alt && self.tool == ToolId::Pick && !clip_content {
            let list = self.hit_all(p);
            if !list.is_empty() {
                if let Some(id) = super::alt_pick(&list, &self.d.selection, shift) {
                    if shift {
                        self.d.selection.push(id);
                        // what was picked inside it goes with it (#151)
                        self.d.selection = self.d.doc.outermost(&self.d.selection);
                    } else {
                        self.d.selection = vec![id];
                    }
                    self.d.rotate_mode = false;
                }
                self.d.node_sel.clear();
                self.d.shadow_sel = None;
                self.ts.was_selected = false;
                // a drag goes on to move it
                if let Some(bb) = self.d.shown_selection_bounds() {
                    self.ts.drag = Drag::Transform { kind: Xform::Move, start: p, bb, ids: self.d.selection.clone(), center: bb.center() };
                    self.ts.cur = p;
                    self.ts.copy_on_drop = false;
                }
                return;
            }
        }
        match hit {
            Some(id) => {
                // a click on the object's shadow selects the shadow (#106); going from the object
                // to its shadow or back isn't a second click on the object (which turns on the
                // rotate handles)
                let before = self.d.shadow_focus();
                let part = if shift { None } else { self.shadow_part(id, p) };
                let contains = self.d.selection.contains(&id);
                self.ts.was_selected = contains && (shift || (part.is_none() && before.is_none()));
                if shift {
                    if contains {
                        self.d.selection.retain(|x| *x != id);
                    } else {
                        self.d.selection.push(id);
                        // what was picked inside it with Ctrl+click goes with it (#151)
                        self.d.selection = self.d.doc.outermost(&self.d.selection);
                    }
                } else if !self.ts.was_selected {
                    self.d.selection = vec![id];
                    self.d.rotate_mode = false;
                }
                self.d.shadow_sel = part.map(|k| (id, k));
                self.d.node_sel.clear();
                if self.d.selection.contains(&id) {
                    if let Some(bb) = self.d.shown_selection_bounds() {
                        let kind = if self.tool == ToolId::FreeTransform { Xform::Rotate } else { Xform::Move };
                        self.ts.drag = Drag::Transform { kind, start: p, bb, ids: self.d.selection.clone(), center: bb.center() };
                        self.ts.cur = p;
                        self.ts.copy_on_drop = false;
                    }
                }
            }
            None => {
                self.d.shadow_sel = None;
                self.ts.drag = Drag::Marquee { start: p };
                self.ts.cur = p;
            }
        }
    }

    fn shape_press(&mut self) {
        let p = self.raw;
        let tol = self.tol();
        let shift = self.mods().shift;
        if let Some(g) = super::perspective::grab(self.d, p, tol) {
            self.ts.drag = Drag::Perspective(g);
            return;
        }
        // control points, nodes, then segments of the selected objects (see `shape_hit`)
        let hit = super::shape_hit(self.d, p, tol);
        let kind = hit.and_then(|h| {
            let obj = match h {
                ShapeHit::Control { obj, .. } | ShapeHit::Node { obj, .. } | ShapeHit::Corner { obj, .. } | ShapeHit::PolygonNode { obj, .. } | ShapeHit::EllipseNode { obj, .. } | ShapeHit::Segment { obj, .. } | ShapeHit::TextSpacing { obj, .. } | ShapeHit::Letter { obj, .. } => obj,
            };
            self.d.doc.find(obj).map(|o| o.kind.clone())
        });
        match (hit, kind) {
            (Some(ShapeHit::Control { obj, si, ni, incoming }), Some(ObjKind::Path(np))) => {
                self.ts.drag = Drag::Control { obj, si, ni, incoming, orig: np, moved: false };
            }
            (Some(ShapeHit::Node { obj: id, si, ni }), Some(ObjKind::Path(np))) => {
                let r = (id, si, ni);
                let selected = self.d.node_sel.contains(&r);
                if shift {
                    if selected {
                        self.d.node_sel.retain(|x| *x != r);
                    } else {
                        self.d.node_sel.push(r);
                    }
                } else {
                    if !selected {
                        self.d.node_sel = vec![r];
                    }
                    self.d.seg_sel = None;
                }
                let mut orig: Vec<(ObjId, NodePath)> = vec![];
                for (oid, _, _) in &self.d.node_sel {
                    if orig.iter().any(|(x, _)| x == oid) {
                        continue;
                    }
                    if let Some(ObjKind::Path(np)) = self.d.doc.find(*oid).map(|o| &o.kind) {
                        orig.push((*oid, np.clone()));
                    }
                }
                let t = self.d.doc.find(id).map(|o| o.transform).unwrap_or_default();
                let start = t * np.subpaths[si].nodes[ni].p;
                self.ts.drag = Drag::Nodes { start, orig, moved: false };
            }
            (Some(ShapeHit::Corner { obj, corner }), Some(ObjKind::Rect(r))) => {
                self.ts.drag = Drag::Corner { obj, corner, start: p, orig: r.radii, moved: false };
            }
            (Some(ShapeHit::PolygonNode { obj, inner, index }), Some(ObjKind::Polygon(pg))) => {
                self.ts.drag = Drag::PolygonNode { obj, inner, index, orig: pg, moved: false };
            }
            (Some(ShapeHit::EllipseNode { obj, start }), Some(ObjKind::Ellipse(e))) => {
                // a whole ellipse has one node: which end it becomes depends on the drag
                let handle = (e.kind != EllipseKind::Ellipse).then_some(start);
                self.ts.drag = Drag::EllipseNode { obj, handle, orig: e, moved: false };
            }
            (Some(ShapeHit::Segment { obj, si, seg, t }), Some(ObjKind::Path(np))) => {
                // the segment is selected (#122) and can be dragged (#123)
                if !shift {
                    self.d.node_sel.clear();
                }
                self.d.seg_sel = Some((obj, si, seg));
                self.ts.drag = Drag::Segment { obj, si, seg, t, start: p, orig: np, moved: false };
            }
            (Some(ShapeHit::TextSpacing { obj, vertical }), Some(ObjKind::Text(t))) => {
                // Shift as the drag starts: word spacing, or the space after paragraphs (#110)
                let kind = super::TextSpacing::of_handle(vertical, shift);
                let per = kind.rate(&t);
                self.ts.drag = Drag::TextSpacing { obj, kind, start: p, orig: t, per, moved: false };
            }
            (Some(ShapeHit::Letter { obj, index }), Some(ObjKind::Text(_))) => {
                // picked as the nodes of curves are; the ones picked are dragged together (#187)
                let r = (obj, 0, index);
                let picked = self.d.node_sel.contains(&r);
                match (shift, picked) {
                    (true, true) => self.d.node_sel.retain(|x| *x != r),
                    (true, false) => self.d.node_sel.push(r),
                    (false, false) => self.d.node_sel = vec![r],
                    (false, true) => {}
                }
                self.d.seg_sel = None;
                if let Some(letters) = super::letters::Move::of(self.d) {
                    self.ts.drag = Drag::Letters { start: p, letters, moved: false };
                }
            }
            _ => {
                if !shift {
                    self.d.seg_sel = None;
                }
                match self.hit(p) {
                    Some(id) => {
                        if !self.d.selection.contains(&id) {
                            self.d.selection = vec![id];
                            self.d.node_sel.clear();
                        } else {
                            if !shift {
                                self.d.node_sel.clear();
                            }
                            // a marquee around letters can start on the text (#187)
                            if matches!(self.d.doc.find(id).map(|o| &o.kind), Some(ObjKind::Text(_))) {
                                self.ts.drag = Drag::NodeMarquee { start: p };
                                self.ts.cur = p;
                            }
                        }
                    }
                    None => {
                        if !shift {
                            self.d.node_sel.clear();
                        }
                        self.ts.drag = Drag::NodeMarquee { start: p };
                        self.ts.cur = p;
                    }
                }
            }
        }
    }

    fn bezier_press(&mut self) {
        // Auto-join: starting on an end of the selected curve continues it (before the Pen's
        // auto add/delete)
        let join = if self.ts.curve.is_empty() { self.join_at(self.raw) } else { None };
        if join.is_none() && self.tool == ToolId::Pen && self.s.topts.pen_auto_add && self.ts.curve.is_empty() && self.pen_auto_add_delete() {
            return;
        }
        let mut s = self.snap(self.raw, &[]);
        if self.ts.curve.is_empty() {
            self.ts.join = join.map(|(id, at_end, q)| {
                s = q;
                (id, at_end)
            });
        } else if let Some(f) = self.joined_close_at(s) {
            // ending on the other end of the joined curve closes it
            let mut nodes = std::mem::take(&mut self.ts.curve);
            if let Some(l) = nodes.last_mut() {
                l.line_out = l.c_out == l.p;
            }
            nodes.push(Node::corner(f));
            commit_curve(self.ts, self.d, nodes, true, "Create Curve");
            return;
        }
        if self.ts.join.is_none() && self.ts.curve.len() >= 2 && self.screen_dist(self.ts.curve[0].p, s) <= 6.0 {
            let first = self.ts.curve[0].p;
            let mut nodes = std::mem::take(&mut self.ts.curve);
            let _ = first;
            let first_plain = nodes.first().map(|f| f.c_in == f.p).unwrap_or(true);
            if let Some(l) = nodes.last_mut() {
                if l.c_out == l.p {
                    l.line_out = first_plain;
                } else {
                    l.line_out = false;
                }
            }
            let np = NodePath { subpaths: vec![SubPath { nodes, closed: true }] };
            add_curve(self.ts, self.d, np, "Create Curve");
            return;
        }
        if let Some(l) = self.ts.curve.last() {
            if self.screen_dist(l.p, s) < 2.0 {
                return; // second press of a double-click
            }
            // Ctrl: the segment from the last node keeps to the constrain angle
            s = constrain_line(l.p, s, self.mods(), self.s.constrain_angle).1;
        }
        self.ts.curve.push(Node::corner(s));
        self.ts.bspline = false;
        self.ts.drag = Drag::BezierHandle { node: s, last: self.raw, cusp: false };
    }

    /// Pen ▸ Auto add or delete nodes: clicking a node of a selected curve deletes it, clicking
    /// one of its segments adds a node.
    fn pen_auto_add_delete(&mut self) -> bool {
        let p = self.raw;
        let tol = self.tol();
        for id in self.d.selection.clone() {
            let Some(o) = self.d.doc.find(id).filter(|o| o.perspective_map().is_none()) else { continue };
            let ObjKind::Path(np) = &o.kind else { continue };
            let t = o.transform;
            for (si, sp) in np.subpaths.iter().enumerate() {
                for (ni, n) in sp.nodes.iter().enumerate() {
                    if ((t * n.p) - p).hypot() <= tol {
                        if np.node_count() <= 2 {
                            return true;
                        }
                        self.d.modify("Delete Node", |doc, _| {
                            if let Some(ObjKind::Path(np)) = doc.find_mut(id).map(|o| &mut o.kind) {
                                np.delete_nodes(&[(si, ni)]);
                            }
                        });
                        self.d.node_sel.clear();
                        return true;
                    }
                }
            }
            let local = t.inverse() * p;
            if let Some((si, seg, tt, q, _)) = np.nearest(local) {
                if ((t * q) - p).hypot() <= tol && tt > 0.02 && tt < 0.98 {
                    self.d.modify("Add Node", |doc, _| {
                        if let Some(ObjKind::Path(np)) = doc.find_mut(id).map(|o| &mut o.kind) {
                            np.insert_node(si, seg, tt);
                        }
                    });
                    return true;
                }
            }
        }
        false
    }

    /// Variable Outline tool: a press on the outline of the selected object selects the width node
    /// there, or adds one; dragging sets the width of that side.
    fn var_outline_press(&mut self) {
        let p = self.raw;
        let tol = self.tol();
        let mut target = None;
        for id in self.d.selection.clone() {
            let Some(o) = self.d.doc.find(id).map(|o| o.shown()) else { continue };
            if o.is_container() {
                continue;
            }
            let reach = tol + o.style.outline.width / 2.0
                + match &o.style.outline.profile {
                    Some(WidthProfile::Variable { nodes, .. }) => nodes.iter().map(|w| w.side1.max(w.side2)).fold(0.0, f64::max),
                    _ => 0.0,
                };
            if let Some(r) = outline_param(&o.world_path(), p) {
                if r.3 <= reach {
                    target = Some((id, r, outline_length(&o.world_path())));
                    break;
                }
            }
        }
        let Some((id, (t, q, normal, _), total)) = target else {
            self.ts.vo_node = None;
            match self.hit(p) {
                Some(id) => self.d.selection = vec![id],
                None => self.d.selection.clear(),
            }
            return;
        };
        let Some(o) = self.d.doc.find(id).map(|o| o.shown()) else { return };
        let mut nodes = match &o.style.outline.profile {
            Some(WidthProfile::Variable { nodes, .. }) => nodes.clone(),
            _ => vec![],
        };
        let idx = match nodes.iter().position(|w| (w.t - t).abs() * total <= tol) {
            Some(i) => i,
            None => {
                let w = o.style.outline.width.max(self.ts.default_outline.width).max(0.5) / 2.0;
                if nodes.is_empty() {
                    nodes = vec![VarWidth { t: 0.0, side1: w, side2: w }, VarWidth { t: 1.0, side1: w, side2: w }];
                }
                let (s1, s2) = vector_core::style::var_width_at(&nodes, t);
                nodes.push(VarWidth { t, side1: s1, side2: s2 });
                nodes.sort_by(|a, b| a.t.total_cmp(&b.t));
                let i = nodes.iter().position(|w| w.t == t).unwrap_or(0);
                let scale = self.s.topts.vo_scale;
                self.d.modify("Add Node", |doc, _| {
                    doc.edit_shown(id, |o| {
                        let scale = match &o.style.outline.profile {
                            Some(WidthProfile::Variable { scale, .. }) => *scale,
                            _ => scale,
                        };
                        o.style.outline.profile = Some(WidthProfile::Variable { nodes, scale });
                        if o.style.outline.color.is_none() {
                            o.style.outline.color = Some(Color::BLACK);
                        }
                    });
                });
                i
            }
        };
        self.ts.vo_node = Some(idx);
        self.ts.drag = Drag::VarWidth { obj: id, node: idx, base: q, normal, moved: false };
        self.ts.cur = p;
    }

    /// Where an anchor goes for a pointer position: the nearest point of the object's outline, or
    /// its center, normalized to the bounding box.
    fn anchor_spot(&self, id: ObjId, p: Point) -> Option<Point> {
        let o = self.d.doc.find(id)?;
        if matches!(o.kind, ObjKind::Connector(_) | ObjKind::Dimension(_)) {
            return None;
        }
        let b = self.d.doc.own_bounds(o);
        if b.width() <= 0.0 || b.height() <= 0.0 {
            return None;
        }
        let q = if (p - b.center()).hypot() <= self.tol() * 2.0 { b.center() } else { outline_param(&o.world_path(), p).map(|r| r.1).unwrap_or(p) };
        Some(Point::new(((q.x - b.x0) / b.width()).clamp(0.0, 1.0), ((q.y - b.y0) / b.height()).clamp(0.0, 1.0)))
    }

    /// The anchor of an object under the pointer: (index, document point).
    fn anchor_under(&self, id: ObjId, p: Point) -> Option<usize> {
        let o = self.d.doc.find(id)?;
        let b = self.d.doc.own_bounds(o);
        let tol = self.tol();
        o.effects.anchor_list().iter().position(|a| (Point::new(b.x0 + a.pos.x * b.width(), b.y0 + a.pos.y * b.height()) - p).hypot() <= tol)
    }

    fn knife_opts(&self) -> ops::KnifeOpts {
        let t = &self.s.topts;
        ops::KnifeOpts { span: t.knife_span, width: t.knife_width, auto_close: t.knife_auto_close, outline: t.knife_outline }
    }

    /// Knife along a polyline with the property bar options.
    fn knife_along(&mut self, pts: Vec<Point>) {
        if pts.len() < 2 {
            return;
        }
        let page = self.d.page;
        let o = self.knife_opts();
        let plain = pts.len() == 2 && o.span == 0 && o.auto_close && o.outline == 0;
        self.d.modify("Knife", |doc, sel| {
            let ids = if plain { ops::knife(doc, page, pts[0], pts[1]) } else { ops::knife_path(doc, page, &pts, o) };
            if !ids.is_empty() {
                *sel = ids;
            }
        });
    }

    /// Fit a curve to pointer points (fitted in screen space so smoothing does not depend on zoom).
    fn fit_points(&self, pts: &[Point], smoothing: f64, closed: bool) -> NodePath {
        let zoom = self.d.zoom.max(1e-6);
        let scaled: Vec<Point> = pts.iter().map(|p| Point::new(p.x * zoom, p.y * zoom)).collect();
        let mut np = fit_freehand(&scaled, smoothing, closed);
        np.transform(Affine::scale(1.0 / zoom));
        np
    }

    /// LiveSketch: turn the strokes waiting for the timer into curves. With "Create single curve"
    /// they become one curve; with "Include curves" a stroke that starts or ends near the end of an
    /// open curve extends it.
    fn commit_livesketch(&mut self) {
        let strokes = std::mem::take(&mut self.ts.ls_pending);
        let t = self.s.topts.clone();
        let reach = self.d.doc_len(t.ls_distance.max(0.0) as f32);
        let groups: Vec<Vec<Point>> = if t.ls_single && strokes.len() > 1 {
            // chain the strokes: each one continues from the end nearest to the last point
            let mut rest = strokes;
            let mut out = rest.remove(0);
            while !rest.is_empty() {
                let last = *out.last().unwrap();
                let (i, rev) = rest
                    .iter()
                    .enumerate()
                    .flat_map(|(i, s)| [((s[0] - last).hypot(), i, false), ((s[s.len() - 1] - last).hypot(), i, true)])
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, i, r)| (i, r))
                    .unwrap_or((0, false));
                let mut s = rest.remove(i);
                if rev {
                    s.reverse();
                }
                out.extend(s);
            }
            vec![out]
        } else {
            strokes
        };
        let smoothing = t.ls_smoothing.clamp(0.0, 100.0);
        let join = self.d.doc_len(self.s.auto_join.max(1.0) as f32);
        for pts in groups {
            if pts.len() < 2 {
                continue;
            }
            let closed = pts.len() > 3 && (pts[0] - pts[pts.len() - 1]).hypot() <= join;
            let np = self.fit_points(&pts, smoothing, closed);
            if t.ls_include && !closed && self.extend_curve(&np, reach) {
                continue;
            }
            add_curve(self.ts, self.d, np, "LiveSketch");
        }
    }

    /// Join a new open curve to an open curve whose end is within `reach` of one of its ends.
    fn extend_curve(&mut self, np: &NodePath, reach: f64) -> bool {
        let Some(sp) = np.subpaths.first() else { return false };
        if sp.nodes.len() < 2 {
            return false;
        }
        let (a, b) = (sp.nodes[0].p, sp.nodes[sp.nodes.len() - 1].p);
        let mut best: Option<(ObjId, bool, bool, f64)> = None;
        for o in self.d.page_ref().all_objects() {
            if o.locked || !o.visible || o.perspective_map().is_some() {
                continue;
            }
            let ObjKind::Path(op) = &o.kind else { continue };
            if op.subpaths.len() != 1 || op.subpaths[0].closed || op.subpaths[0].nodes.len() < 2 {
                continue;
            }
            let on = &op.subpaths[0].nodes;
            let (s, e) = (o.transform * on[0].p, o.transform * on[on.len() - 1].p);
            for (at_end, pt) in [(true, e), (false, s)] {
                for (new_start, q) in [(true, a), (false, b)] {
                    let dd = (pt - q).hypot();
                    if dd <= reach && best.map_or(true, |x| dd < x.3) {
                        best = Some((o.id, at_end, new_start, dd));
                    }
                }
            }
        }
        let Some((id, at_end, new_start, _)) = best else { return false };
        let mut add: Vec<Node> = sp.nodes.clone();
        // orient the new nodes to continue the old curve
        if at_end != new_start {
            add.reverse();
            for n in add.iter_mut() {
                std::mem::swap(&mut n.c_in, &mut n.c_out);
            }
            for i in 0..add.len().saturating_sub(1) {
                add[i].line_out = add[i + 1].line_out;
            }
        }
        self.d.modify("LiveSketch", |doc, sel| {
            let Some(o) = doc.find_mut(id) else { return };
            let inv = o.transform.inverse();
            let ObjKind::Path(op) = &mut o.kind else { return };
            let mut local: Vec<Node> = add
                .iter()
                .map(|n| {
                    let mut n = *n;
                    n.p = inv * n.p;
                    n.c_in = inv * n.c_in;
                    n.c_out = inv * n.c_out;
                    n
                })
                .collect();
            let nodes = &mut op.subpaths[0].nodes;
            if at_end {
                local.remove(0);
                if let Some(l) = nodes.last_mut() {
                    l.line_out = false;
                    l.kind = NodeKind::Smooth;
                }
                nodes.extend(local);
            } else {
                local.pop();
                if let Some(f) = nodes.first_mut() {
                    f.kind = NodeKind::Smooth;
                }
                local.extend(nodes.drain(..));
                *nodes = local;
            }
            *sel = vec![id];
        });
        true
    }

    fn text_press(&mut self) {
        let p = self.raw;
        // click into existing text
        if let Some(id) = self.hit(p) {
            if let Some(o) = self.d.doc.find(id) {
                if let ObjKind::Text(t) = &o.kind {
                    let local = o.local_point(p);
                    let caret = vector_core::text::layout(t).hit(local);
                    self.d.selection = vec![id];
                    self.d.text_edit = Some(crate::docview::TextEdit { obj: id, caret, anchor: caret, blink: self.inp.time });
                    self.ts.pending_text = None;
                    self.ts.drag = Drag::Create { start: p };
                    self.ts.text_drag_select = true;
                    return;
                }
                if let ObjKind::Table(tb) = &o.kind {
                    let local = o.transform.inverse() * p;
                    self.ts.table_cell = tb.cell_at(local);
                    self.ts.table_cell_to = None;
                    self.d.selection = vec![id];
                    return;
                }
            }
        }
        // leave current editing
        if self.d.text_edit.is_some() {
            super::finish(self.ts, self.d, self.s);
        }
        self.ts.text_drag_select = false;
        let s = self.snap(p, &[]);
        self.ts.drag = Drag::Create { start: s };
        self.ts.cur = s;
    }

    /// Table tool on a table: select the cell under the pointer; Shift extends the block, and
    /// dragging selects the cells passed over.
    fn table_press(&mut self) -> bool {
        let p = self.raw;
        let Some(id) = self.hit(p) else { return false };
        let Some(o) = self.d.doc.find(id) else { return false };
        let ObjKind::Table(tb) = &o.kind else { return false };
        let Some(cell) = tb.cell_at(o.transform.inverse() * p) else { return false };
        if self.mods().shift && self.d.selection == [id] && self.ts.table_cell.is_some() {
            self.ts.table_cell_to = Some(cell);
        } else {
            self.ts.table_cell = Some(cell);
            self.ts.table_cell_to = None;
        }
        self.d.selection = vec![id];
        self.ts.drag = Drag::TableCells { obj: id };
        true
    }

    fn edit_anchor_press(&mut self) {
        let p = self.raw;
        let tol = self.tol();
        for id in self.d.page_ref().all_objects().map(|o| o.id).collect::<Vec<_>>() {
            if let Some(ObjKind::Connector(c)) = self.d.doc.find(id).map(|o| &o.kind) {
                if (c.start.point - p).hypot() <= tol {
                    self.d.selection = vec![id];
                    self.ts.drag = Drag::ConnectorEnd { obj: id, is_start: true };
                    return;
                }
                if (c.end.point - p).hypot() <= tol {
                    self.d.selection = vec![id];
                    self.ts.drag = Drag::ConnectorEnd { obj: id, is_start: false };
                    return;
                }
            }
        }
        // anchors of the selected object
        if let Some(&id) = self.d.selection.first() {
            if let Some(i) = self.anchor_under(id, p) {
                self.ts.anchor_sel = Some((id, i));
                self.ts.drag = Drag::Anchor { obj: id, idx: i, moved: false };
                return;
            }
        }
        self.ts.anchor_sel = None;
        if let Some(id) = self.hit(p) {
            self.d.selection = vec![id];
        }
    }

    fn envelope_press(&mut self) {
        let p = self.raw;
        let tol = self.tol();
        if let Some(&id) = self.d.selection.first() {
            if let Some(o) = self.d.doc.find(id).map(|o| o.shown()) {
                if let Some(env) = &o.effects.envelope {
                    let bb = warp_bbox(&o);
                    for i in 0..8 {
                        // straight-line envelopes have no middle nodes
                        if env.mode == 0 && i % 2 == 1 {
                            continue;
                        }
                        if (on_plane(&o, envelope_handle(bb, env, i)) - p).hypot() <= tol {
                            self.ts.drag = Drag::Envelope { obj: id, handle: i, start: p, orig: env.handles, moved: false };
                            return;
                        }
                    }
                }
            }
        }
        match self.hit(p) {
            Some(id) => {
                self.d.selection = vec![id];
                let has = self.d.doc.find(id).map(|o| o.shown().effects.envelope.is_some()).unwrap_or(true);
                let container = self.d.doc.find(id).map(|o| o.shown().is_container()).unwrap_or(true);
                if !has && !container {
                    let t = &self.s.topts;
                    let env = EnvelopeEffect { handles: [Vec2::ZERO; 8], mode: t.env_mode, mapping: t.env_mapping, keep_lines: t.env_keep_lines };
                    self.d.modify("Envelope", |doc, _| {
                        doc.edit_shown(id, |o| o.effects.envelope = Some(env));
                    });
                }
            }
            None => self.d.selection.clear(),
        }
    }

    // ------------------------------------------------------------------------------ drag

    fn drag(&mut self) {
        let p = self.raw;
        let moved = self.ts.moved;
        let mut drag = std::mem::take(&mut self.ts.drag);
        match &mut drag {
            Drag::None => {}
            Drag::Marquee { .. } | Drag::NodeMarquee { .. } | Drag::Effect { .. } | Drag::Blend { .. } | Drag::PatternArea { .. } => self.ts.cur = p,
            Drag::Markup { points } => {
                if matches!(self.ts.markup, Some(2 | 3)) && points.last().is_none_or(|l| self.screen_dist(*l, p) > 2.0) {
                    points.push(p);
                }
                self.ts.cur = p;
            }
            Drag::Create { .. } => {
                self.ts.cur = if matches!(self.tool, ToolId::Zoom | ToolId::Knife) { p } else { self.snap(p, &[]) };
                if self.ts.text_drag_select && moved {
                    // extend the text selection
                    if let Some(te) = self.d.text_edit.clone() {
                        if let Some(o) = self.d.doc.find(te.obj) {
                            if let ObjKind::Text(t) = &o.kind {
                                let local = o.local_point(p);
                                let c = vector_core::text::layout(t).hit(local);
                                if let Some(te) = self.d.text_edit.as_mut() {
                                    te.caret = c;
                                }
                            }
                        }
                    }
                }
            }
            Drag::Lasso { points } => {
                if points.last().map(|l| self.screen_dist(*l, p) > 2.0).unwrap_or(true) {
                    points.push(p);
                }
            }
            Drag::Transform { ids, .. } => {
                // nor to the copies Space left on the way (#130)
                let ex: Vec<ObjId> = ids.iter().chain(&self.ts.stamps).copied().collect();
                self.ts.cur = self.snap(p, &ex);
            }
            Drag::Nodes { start, orig, moved: started } => {
                let cur = self.snap(p, &[]);
                self.ts.cur = cur;
                if !*started && moved {
                    self.d.checkpoint("Move Nodes");
                    *started = true;
                }
                if *started {
                    let start_pt = *start;
                    let mut dv = cur - start_pt;
                    // Ctrl: horizontal or vertical only
                    if self.mods().ctrl && self.ts.node_mode == 0 {
                        if dv.x.abs() > dv.y.abs() {
                            dv.y = 0.0;
                        } else {
                            dv.x = 0.0;
                        }
                    }
                    let elastic = self.ts.elastic;
                    let mode = self.ts.node_mode;
                    let (rh, rv) = (self.s.topts.reflect_h, self.s.topts.reflect_v);
                    // the center of the selected nodes, for stretching and rotating them
                    let mut sum = Vec2::ZERO;
                    let mut cnt = 0.0;
                    for (id, np0) in orig.iter() {
                        let Some(o) = self.d.doc.find(*id) else { continue };
                        for (_, s, n) in self.d.node_sel.iter().filter(|(x, _, _)| x == id) {
                            if let Some(nd) = np0.node((*s, *n)) {
                                sum += (o.transform * nd.p).to_vec2();
                                cnt += 1.0;
                            }
                        }
                    }
                    let c = if cnt > 0.0 { (sum / cnt).to_point() } else { start_pt };
                    let world: Option<Affine> = match mode {
                        1 if cnt > 1.0 => {
                            let k = |a: f64, b: f64, s: f64| if (s - a).abs() > 1e-6 { (b - a) / (s - a) } else { 1.0 };
                            let (sx, sy) = (k(c.x, cur.x, start_pt.x), k(c.y, cur.y, start_pt.y));
                            Some(Affine::translate(c.to_vec2()) * Affine::scale_non_uniform(sx, sy) * Affine::translate(-c.to_vec2()))
                        }
                        2 if cnt > 1.0 => Some(Affine::rotate_about((cur - c).atan2() - (start_pt - c).atan2(), c)),
                        _ => None,
                    };
                    for (id, np0) in orig.iter() {
                        let refs: Vec<(usize, usize)> = self.d.node_sel.iter().filter(|(o, _, _)| o == id).map(|(_, s, n)| (*s, *n)).collect();
                        if let Some(o) = self.d.doc.find_mut(*id) {
                            let t = o.transform;
                            let inv = t.inverse();
                            let ld = inv * Point::new(dv.x, dv.y) - inv * Point::ZERO;
                            let mut np = np0.clone();
                            if let Some(a) = world {
                                let la = inv * a * t;
                                for r in &refs {
                                    if let Some(n) = np.node_mut(*r) {
                                        n.p = la * n.p;
                                        n.c_in = la * n.c_in;
                                        n.c_out = la * n.c_out;
                                    }
                                }
                            } else if (rh || rv) && cnt > 1.0 {
                                // reflect: the node dragged follows the pointer, the others mirror its move
                                let m = Vec2::new(if rh { -dv.x } else { dv.x }, if rv { -dv.y } else { dv.y });
                                let lm = inv * Point::new(m.x, m.y) - inv * Point::ZERO;
                                for r in &refs {
                                    let dragged = np0.node(*r).map(|n| ((t * n.p) - start_pt).hypot() < 1e-6).unwrap_or(false);
                                    move_nodes(&mut np, &[*r], if dragged { ld } else { lm });
                                }
                            } else if elastic {
                                elastic_move(&mut np, &refs, ld);
                            } else {
                                move_nodes(&mut np, &refs, ld);
                            }
                            o.kind = ObjKind::Path(np);
                        }
                    }
                    self.d.history.touch();
                }
            }
            Drag::Control { obj, si, ni, incoming, orig, moved: started } => {
                if !*started && moved {
                    self.d.checkpoint("Edit Curve");
                    *started = true;
                }
                if *started {
                    let mods = self.mods();
                    let angle = self.s.constrain_angle;
                    if let Some(o) = self.d.doc.find_mut(*obj) {
                        // Ctrl: the handle keeps to the constrain angle
                        let wp = orig.node((*si, *ni)).map(|n| o.transform * n.p).unwrap_or(p);
                        let lc = o.transform.inverse() * constrain_line(wp, p, mods, angle).1;
                        let mut np = orig.clone();
                        let closed = np.subpaths.get(*si).map(|s| s.closed).unwrap_or(false);
                        let count = np.subpaths.get(*si).map(|s| s.nodes.len()).unwrap_or(0);
                        if let Some(n) = np.node_mut((*si, *ni)) {
                            if *incoming {
                                n.c_in = lc;
                            } else {
                                n.c_out = lc;
                                n.line_out = false;
                            }
                            let (this, other) = if *incoming { (n.c_in, n.c_out) } else { (n.c_out, n.c_in) };
                            let v = this - n.p;
                            let new_other = match n.kind {
                                NodeKind::Symmetric => Some(n.p - v),
                                NodeKind::Smooth => {
                                    let l = (other - n.p).hypot().max(v.hypot() * 0.3);
                                    let len = v.hypot();
                                    (len > 1e-9).then(|| n.p - v * (l / len))
                                }
                                NodeKind::Cusp => None,
                            };
                            if let Some(no) = new_other {
                                if *incoming {
                                    n.c_out = no;
                                } else {
                                    n.c_in = no;
                                }
                            }
                        }
                        if *incoming {
                            let prev = if *ni > 0 { Some(*ni - 1) } else if closed { Some(count - 1) } else { None };
                            if let Some(pi) = prev {
                                if let Some(pn) = np.node_mut((*si, pi)) {
                                    pn.line_out = false;
                                }
                            }
                        }
                        o.kind = ObjKind::Path(np);
                    }
                    self.d.history.touch();
                }
            }
            Drag::Corner { obj, corner, start, orig, moved: started } => {
                if !*started && moved {
                    self.d.checkpoint("Round Corners");
                    *started = true;
                }
                if *started {
                    let lock = self.ts.lock_corners;
                    if let Some(o) = self.d.doc.find_mut(*obj) {
                        let inv = o.transform.inverse();
                        let (ls, lc) = (inv * *start, inv * p);
                        if let ObjKind::Rect(r) = &mut o.kind {
                            let k = *corner;
                            let nr = super::rect_corner_drag(r, k, orig[k], ls, lc);
                            if lock {
                                r.radii = [nr; 4];
                            } else {
                                r.radii = *orig;
                                r.radii[k] = nr;
                            }
                        }
                    }
                    self.d.history.touch();
                }
            }
            Drag::PolygonNode { obj, inner, index, orig, moved: started } => {
                if !*started && moved {
                    self.d.checkpoint("Edit Polygon");
                    *started = true;
                }
                if *started {
                    // Ctrl: the nodes only move toward or away from the center
                    let radial = self.mods().ctrl;
                    if let Some(o) = self.d.doc.find_mut(*obj) {
                        let mut pg = orig.clone();
                        pg.move_node(*inner, *index, o.transform.inverse() * p, radial);
                        o.kind = ObjKind::Polygon(pg);
                    }
                    self.d.history.touch();
                }
            }
            Drag::EllipseNode { obj, handle, orig, moved: started } => {
                if !*started && moved {
                    self.d.checkpoint("Edit Ellipse");
                    *started = true;
                }
                if *started {
                    // Ctrl: the angle keeps to the constrain angle
                    let step = self.mods().ctrl.then_some(self.s.constrain_angle);
                    if let Some(o) = self.d.doc.find_mut(*obj) {
                        let (e, h) = orig.drag_node(*handle, o.transform.inverse() * p, step);
                        *handle = h;
                        o.kind = ObjKind::Ellipse(e);
                    }
                    self.d.history.touch();
                }
            }
            Drag::Segment { obj, si, seg, t, start, orig, moved: started } => {
                let line = orig.node((*si, *seg)).is_some_and(|n| n.line_out);
                if !*started && moved {
                    self.d.checkpoint(if line { "Move Segment" } else { "Edit Curve" });
                    *started = true;
                }
                if *started {
                    let mut dv = p - *start;
                    // Ctrl: horizontal or vertical only
                    if self.mods().ctrl {
                        if dv.x.abs() > dv.y.abs() {
                            dv.y = 0.0;
                        } else {
                            dv.x = 0.0;
                        }
                    }
                    if let Some(o) = self.d.doc.find_mut(*obj) {
                        let inv = o.transform.inverse();
                        let ld = inv * Point::new(dv.x, dv.y) - inv * Point::ZERO;
                        let mut np = orig.clone();
                        // a line moves, a curve bends through the point dragged
                        if line {
                            np.move_segment(*si, *seg, ld);
                        } else {
                            np.bend_segment(*si, *seg, *t, ld);
                        }
                        o.kind = ObjKind::Path(np);
                    }
                    self.d.history.touch();
                }
            }
            Drag::TextSpacing { obj, kind, start, orig, per, moved: started } => {
                if !*started && moved {
                    self.d.checkpoint(kind.label());
                    *started = true;
                }
                if *started {
                    if let Some(o) = self.d.doc.find_mut(*obj) {
                        // the drag along the text's own x (character, word) or y (line, paragraph)
                        let inv = o.transform.inverse();
                        let dv = inv * p - inv * *start;
                        let along = if kind.vertical() { dv.y } else { dv.x };
                        o.kind = ObjKind::Text(kind.changed(orig, along / *per));
                    }
                    self.d.history.touch();
                }
            }
            Drag::Letters { start, letters, moved: started } => {
                if !*started && moved {
                    self.d.checkpoint("Move Nodes");
                    *started = true;
                }
                if *started {
                    letters.shift(&mut self.d.doc, p - *start, self.inp.mods.ctrl);
                    self.d.history.touch();
                }
            }
            Drag::TableCells { obj } => {
                if let Some(o) = self.d.doc.find(*obj) {
                    if let ObjKind::Table(tb) = &o.kind {
                        if let Some(c) = tb.cell_at(o.transform.inverse() * p) {
                            if self.ts.table_cell != Some(c) || self.ts.table_cell_to.is_some() {
                                self.ts.table_cell_to = Some(c);
                            }
                        }
                    }
                }
            }
            Drag::Pan { last } => {
                let dv = self.inp.pos - *last;
                self.d.origin += dv;
                *last = self.inp.pos;
                crate::picture::moved(self.d);
            }
            Drag::Guide(grab) => {
                let center = matches!(grab, crate::guides::Grab::Center);
                self.ts.cur = if center && moved { self.snap(p, &[]) } else { p };
                if center && moved {
                    self.d.guide_sel.center = Some(self.ts.cur);
                }
            }
            Drag::RotCenter => {
                // the center snaps like objects do (to nodes, the grid, guides), and also to the
                // selection's own nodes, corners and midpoints (issue 126)
                let q = self.snap_rot_center(p);
                self.ts.cur = q;
                self.d.rot_center = Some((self.d.selection.clone(), q));
            }
            Drag::Stroke { points, times } => {
                let q = if self.tool == ToolId::Freehand || self.tool == ToolId::Polyline { self.snap(p, &[]) } else { p };
                if points.last().map(|l| self.screen_dist(*l, q) > 1.5).unwrap_or(true) {
                    points.push(q);
                    times.push(self.inp.time);
                    if self.tool == ToolId::Polyline && moved {
                        // freehand segments of the polyline
                        if self.ts.curve.last().map(|l| self.screen_dist(l.p, q) > 4.0).unwrap_or(true) {
                            self.ts.curve.push(Node::corner(q));
                        }
                    }
                }
            }
            Drag::Brush { last, started } => {
                if !*started {
                    self.begin_brush();
                    *started = true;
                }
                let delta = p - *last;
                self.brush_step(p, delta);
                *last = p;
            }
            Drag::Connector { .. } => {
                self.ts.cur = match self.attach_at(p) {
                    Some((_, _, q)) => q,
                    None => self.snap(p, &[]),
                };
            }
            Drag::ConnectorEnd { obj, is_start } => {
                let q = match self.attach_at(p) {
                    Some((_, _, q)) => q,
                    None => p,
                };
                if moved {
                    if let Some(o) = self.d.doc.find_mut(*obj) {
                        if let ObjKind::Connector(c) = &mut o.kind {
                            let e = if *is_start { &mut c.start } else { &mut c.end };
                            e.point = q;
                        }
                    }
                    self.d.history.touch();
                }
                self.ts.cur = q;
            }
            Drag::Envelope { obj, handle, start, orig, moved: started } => {
                if !*started && moved {
                    self.d.checkpoint("Envelope");
                    *started = true;
                }
                if *started {
                    self.d.doc.edit_shown(*obj, |o| {
                        let bb = warp_bbox(o);
                        if bb.width() > 1e-9 && bb.height() > 1e-9 {
                            let mut dv = off_plane(o, p) - off_plane(o, *start);
                            // straight line, single arc and double arc nodes move across or up and down only
                            if o.effects.envelope.as_ref().map(|e| e.mode <= 2).unwrap_or(false) {
                                if dv.x.abs() > dv.y.abs() {
                                    dv.y = 0.0;
                                } else {
                                    dv.x = 0.0;
                                }
                            }
                            let mut h = *orig;
                            h[*handle] += Vec2::new(dv.x / bb.width(), dv.y / bb.height());
                            if let Some(env) = o.effects.envelope.as_mut() {
                                env.handles = h;
                            }
                        }
                    });
                    self.d.history.touch();
                }
            }
            Drag::Perspective(g) => {
                // a corner snaps as a node does
                self.ts.cur = if matches!(g.grip, super::perspective::Grip::Corner(_)) { self.snap(p, &[g.obj]) } else { p };
                if moved {
                    let mods = self.mods();
                    g.drag(self.d, self.ts.cur, mods);
                }
            }
            Drag::Extrude(g) => {
                self.ts.cur = p;
                if moved {
                    // (it goes where the pointer is, not to what the press was near)
                    self.ts.snap_mark = None;
                    self.ts.guide_lines.clear();
                    let mods = self.mods();
                    g.drag(self.d, p, mods, self.s.constrain_angle);
                }
            }
            Drag::VarWidth { obj, node, base, normal, moved: started } => {
                if !*started && moved {
                    self.d.checkpoint("Variable Outline");
                    *started = true;
                }
                if *started {
                    let off = (p - *base).dot(*normal);
                    let w = off.abs();
                    let lock = self.s.topts.vo_lock;
                    self.d.doc.edit_shown(*obj, |o| {
                        if let Some(WidthProfile::Variable { nodes, .. }) = &mut o.style.outline.profile {
                            if let Some(n) = nodes.get_mut(*node) {
                                if lock {
                                    let cur = if off >= 0.0 { n.side1 } else { n.side2 };
                                    let k = if cur > 1e-6 { w / cur } else { 1.0 };
                                    n.side1 *= k;
                                    n.side2 *= k;
                                    if cur <= 1e-6 {
                                        n.side1 = w;
                                        n.side2 = w;
                                    }
                                } else if off >= 0.0 {
                                    n.side1 = w;
                                } else {
                                    n.side2 = w;
                                }
                            }
                        }
                    });
                    self.d.history.touch();
                }
                self.ts.cur = p;
            }
            Drag::GradientHandle { obj, part, moved: started } => {
                if moved {
                    if !*started {
                        self.d.checkpoint(if self.tool == ToolId::Transparency { "Transparency" } else { "Fill" });
                        *started = true;
                    }
                    let q = if part.slides() { p } else { self.snap(p, &[*obj]) };
                    let (tool, mods, step) = (self.tool, self.mods(), self.s.constrain_angle);
                    self.d.doc.edit_shown(*obj, |o| {
                        let space = crate::fountain::space(o);
                        if let Some(g) = crate::fountain::gradient_mut(o, tool) {
                            *part = crate::fountain::drag(g, *part, q, space, mods, step);
                        }
                    });
                    crate::fountain::press(self.d, self.ts, *obj, *part);
                    self.d.history.touch();
                }
                self.ts.cur = p;
            }
            Drag::Anchor { obj, idx, moved: started } => {
                if moved {
                    if let Some(q) = self.anchor_spot(*obj, p) {
                        if !*started {
                            self.d.checkpoint("Edit Anchor");
                            *started = true;
                        }
                        if let Some(o) = self.d.doc.find_mut(*obj) {
                            if o.effects.anchors.is_empty() {
                                o.effects.anchors = o.effects.anchor_list();
                            }
                            if let Some(a) = o.effects.anchors.get_mut(*idx) {
                                a.pos = q;
                            }
                        }
                        self.d.doc.update_connectors();
                        self.d.history.touch();
                    }
                }
                self.ts.cur = p;
            }
            Drag::BezierHandle { node, last, cusp } => {
                let n = self.ts.curve.len();
                let mods = self.mods();
                if mods.alt && n >= 1 {
                    // Alt: move the node being placed, handles and all
                    let dv = p - *last;
                    *node += dv;
                    let l = &mut self.ts.curve[n - 1];
                    l.p += dv;
                    l.c_in += dv;
                    l.c_out += dv;
                } else if moved && n >= 1 {
                    // Ctrl: the handle keeps to the constrain angle
                    let h = constrain_line(*node, p, mods, self.s.constrain_angle).1 - *node;
                    // C: a cusp, the outgoing handle moves on its own
                    *cusp |= self.inp.key_c;
                    let l = &mut self.ts.curve[n - 1];
                    l.c_out = *node + h;
                    l.line_out = false;
                    if *cusp {
                        l.kind = NodeKind::Cusp;
                    } else {
                        l.c_in = *node - h;
                        l.kind = NodeKind::Symmetric;
                        if n >= 2 {
                            self.ts.curve[n - 2].line_out = false;
                        }
                    }
                }
                *last = p;
                self.ts.cur = p;
            }
        }
        self.ts.drag = drag;
    }

    // ------------------------------------------------------------------------------ release

    fn release(&mut self) {
        let p = self.raw;
        let moved = self.ts.moved;
        let drag = std::mem::take(&mut self.ts.drag);
        let mods = self.mods();
        match drag {
            Drag::None => {}
            Drag::Markup { points } => {
                let Some(m) = self.ts.markup.take() else { return };
                if !moved {
                    self.ts.markup = Some(m);
                    return;
                }
                let pts = if m == 2 || m == 3 { points } else { vec![points[0], p] };
                self.add_comment(m, pts);
            }
            Drag::PatternArea { start } => {
                let Some((kind, res)) = self.ts.pattern_area.take() else { return };
                let r = Rect::from_points(start, p);
                if !moved || r.width() < 1.0 || r.height() < 1.0 {
                    self.ts.pattern_area = Some((kind, res));
                    self.out.flash = Some("Drag a marquee around the area to make the pattern from".into());
                    return;
                }
                let page = self.d.page;
                match self.d.modify("Create Pattern", |doc, _| crate::dialogs::object::make_pattern(doc, page, r, kind, res)) {
                    Some(name) => self.out.flash = Some(format!("{name} was added to the pattern fills")),
                    None => self.out.flash = Some("Nothing to make a pattern from in that area".into()),
                }
            }
            Drag::Marquee { start } => {
                if moved {
                    let r = Rect::from_points(start, p);
                    // Alt selects objects touched by the marquee
                    let ids = self.in_rect(r, mods.alt);
                    if mods.shift {
                        for id in ids {
                            if !self.d.selection.contains(&id) {
                                self.d.selection.push(id);
                            }
                        }
                        // what was picked inside them with Ctrl+click goes with them (#151)
                        self.d.selection = self.d.doc.outermost(&self.d.selection);
                    } else {
                        self.d.selection = ids;
                    }
                    self.d.rotate_mode = false;
                } else if mods.ctrl && !mods.shift && self.tool == ToolId::Pick && self.d.editing_powerclip().is_some() {
                    // Ctrl+click off the contents finishes editing the PowerClip (#111)
                    self.out.cmds.push(Cmd::PowerClipFinish);
                } else if !mods.shift {
                    self.d.selection.clear();
                    self.d.rotate_mode = false;
                }
            }
            Drag::Lasso { points } => {
                if points.len() > 2 {
                    let bb = points.iter().fold(Rect::from_points(points[0], points[0]), |r, q| r.union_pt(*q));
                    let poly = polyline(&points, true).to_bez();
                    let ids: Vec<ObjId> = self
                        .in_rect(bb, true)
                        .into_iter()
                        .filter(|id| self.d.doc.find(*id).map(|o| geom::contains(&poly, o.bounds().center(), false)).unwrap_or(false))
                        .collect();
                    if mods.shift {
                        for id in ids {
                            if !self.d.selection.contains(&id) {
                                self.d.selection.push(id);
                            }
                        }
                    } else {
                        self.d.selection = ids;
                    }
                }
            }
            Drag::Transform { kind, start, bb, ids, center } => {
                if moved {
                    let a = xform_affine(kind, start, self.ts.cur, bb, center, mods, self.s.constrain_angle);
                    let copy = self.ts.copy_on_drop;
                    let label = match kind {
                        Xform::Move => "Move",
                        Xform::Scale(_) => "Stretch",
                        Xform::Rotate => "Rotate",
                        Xform::Skew(_) => "Skew",
                        Xform::Free(m) => ["Rotate", "Reflect", "Scale", "Skew"][m.min(3) as usize],
                    };
                    // (an object inside a locked group, PowerClip or blend is locked with it)
                    let before_rev = self.d.history.revision;
                    let drag_ids = ids.clone();
                    let locked = self.d.doc.locked_within(&ids);
                    let ids: Vec<ObjId> = self.d.doc.find_all(&ids).into_iter().filter(|o| !o.locked && !locked.contains(&o.id)).map(|o| o.id).collect();
                    if !ids.is_empty() {
                        self.d.modify(label, |doc, sel| {
                            let targets = if copy { ops::duplicate(doc, &ids, Vec2::ZERO) } else { ids.clone() };
                            doc.transform_objects(&targets, a);
                            *sel = targets;
                        });
                        // Keep the drag outlines at the new place if the updated picture finishes
                        // on a worker thread (cleared immediately if drawn synchronously this frame).
                        self.d.cache.pending_drop = Some(crate::picture::PendingDrop { before_rev, after_rev: self.d.history.revision, ids: drag_ids, bb, affine: a });
                        // a moved rotation center goes along with its objects (or their copies)
                        if let Some((cids, c)) = self.d.rot_center.take() {
                            if cids == ids {
                                self.d.rot_center = Some((self.d.selection.clone(), a * c));
                            }
                        }
                    }
                    self.ts.copy_on_drop = false;
                } else if let Some(pc) = matches!(kind, Xform::Move).then(|| self.ctrl_click_powerclip(start, mods)).flatten() {
                    // Ctrl+click enters the PowerClip to edit its contents (#111)
                    self.enter_powerclip(pc, start);
                } else if self.ts.was_selected && !mods.shift && self.tool == ToolId::Pick {
                    self.d.rotate_mode = !self.d.rotate_mode;
                }
                self.ts.was_selected = false;
            }
            Drag::Create { start } => self.release_create(start, moved),
            Drag::Nodes { moved: started, .. } | Drag::Control { moved: started, .. } | Drag::Corner { moved: started, .. } | Drag::PolygonNode { moved: started, .. } | Drag::EllipseNode { moved: started, .. } | Drag::Segment { moved: started, .. } | Drag::TextSpacing { moved: started, .. } | Drag::Letters { moved: started, .. } | Drag::Envelope { moved: started, .. } | Drag::Perspective(super::perspective::Grab { moved: started, .. }) | Drag::VarWidth { moved: started, .. } | Drag::Anchor { moved: started, .. } | Drag::GradientHandle { moved: started, .. } => {
                if started {
                    self.d.after_change();
                    self.d.history.touch();
                }
            }
            Drag::Extrude(g) => {
                if g.moved {
                    self.d.after_change();
                    self.d.history.touch();
                } else if g.again && !moved {
                    self.d.rotate_mode = !self.d.rotate_mode;
                }
            }
            Drag::NodeMarquee { start } => {
                if moved {
                    let r = Rect::from_points(start, p);
                    if !mods.shift {
                        self.d.node_sel.clear();
                        self.d.seg_sel = None;
                    }
                    for id in self.d.selection.clone() {
                        if let Some(o) = self.d.doc.find(id).filter(|o| o.perspective_map().is_none()) {
                            if let ObjKind::Path(np) = &o.kind {
                                for (si, sp) in np.subpaths.iter().enumerate() {
                                    for (ni, n) in sp.nodes.iter().enumerate() {
                                        if r.contains(o.transform * n.p) && !self.d.node_sel.contains(&(id, si, ni)) {
                                            self.d.node_sel.push((id, si, ni));
                                        }
                                    }
                                }
                            }
                            // the characters of a text (#187)
                            for (i, q) in super::letters::nodes(self.d, o) {
                                if r.contains(q) && !self.d.node_sel.contains(&(id, 0, i)) {
                                    self.d.node_sel.push((id, 0, i));
                                }
                            }
                        }
                    }
                    // marquee over unselected curves selects them first
                    if self.d.node_sel.is_empty() {
                        let ids = self.in_rect(r, false);
                        if !ids.is_empty() {
                            self.d.selection = ids;
                        }
                    }
                } else if !mods.shift && self.hit(start).is_none() {
                    self.d.selection.clear();
                }
            }
            Drag::Pan { .. } => {}
            Drag::Guide(grab) => self.release_guide(grab, moved),
            Drag::RotCenter => {}
            Drag::Stroke { points, times } => self.release_stroke(points, times, moved),
            Drag::Brush { started, .. } => {
                if started {
                    self.d.after_change();
                    self.d.history.touch();
                }
            }
            Drag::Effect { start, obj } => {
                if moved {
                    self.apply_effect(obj, start, p);
                }
            }
            Drag::Blend { from, .. } => {
                if let Some(to) = self.hit(p) {
                    if to != from {
                        let steps = self.ts.blend_steps.max(1);
                        self.d.modify("Blend", |doc, sel| {
                            if let Some(id) = ops::create_blend(doc, from, to, steps) {
                                *sel = vec![id];
                            }
                        });
                    }
                }
            }
            Drag::Connector { start, from } => {
                if moved {
                    let end = self.attach_at(p);
                    let to = end.map(|e| e.2).unwrap_or(self.ts.cur);
                    let kind = match self.tool {
                        ToolId::RightAngleConnector => ConnectorKind::RightAngle,
                        ToolId::RoundedConnector => ConnectorKind::RoundedRightAngle,
                        _ => ConnectorKind::Straight,
                    };
                    let c = ConnectorObj {
                        kind,
                        start: ConnectorEnd { point: start, attached: from, dir: None },
                        end: ConnectorEnd { point: to, attached: end.map(|e| (e.0, e.1)), dir: None },
                        corner_radius: if kind == ConnectorKind::RoundedRightAngle { 8.0 } else { 0.0 },
                    };
                    let id = self.d.doc.new_id();
                    let mut st = self.ts.new_style();
                    st.fill = Fill::None;
                    self.d.add_objects("Create Connector", vec![Object::new(id, ObjKind::Connector(c), Affine::IDENTITY, st)]);
                }
            }
            Drag::ConnectorEnd { obj, is_start } => {
                if moved {
                    let att = self.attach_at(p);
                    let q = self.ts.cur;
                    // restore so the undo step records the pre-drag state
                    self.d.modify("Edit Anchor", |doc, _| {
                        if let Some(o) = doc.find_mut(obj) {
                            if let ObjKind::Connector(c) = &mut o.kind {
                                let e = if is_start { &mut c.start } else { &mut c.end };
                                e.point = q;
                                e.attached = att.map(|a| (a.0, a.1));
                            }
                        }
                    });
                }
            }
            Drag::BezierHandle { .. } | Drag::TableCells { .. } => {}
        }
        self.ts.snap_mark = None;
        self.ts.text_drag_select = false;
    }

    fn release_create(&mut self, start: Point, moved: bool) {
        let cur = self.ts.cur;
        let mods = self.mods();
        use ToolId::*;
        match self.tool {
            Zoom => {
                if moved {
                    self.d.zoom_to_rect(Rect::from_points(start, self.raw), 0.0);
                } else {
                    let f = if mods.shift { 0.5 } else { 2.0 };
                    let at = if self.s.zoom_center_mouse || true { self.inp.pos } else { self.d.canvas_rect.center() };
                    self.d.zoom_at(at, f);
                }
            }
            Crop => {
                if moved {
                    self.ts.crop_rect = Some(Rect::from_points(start, cur));
                }
            }
            Knife => {
                if moved {
                    let b = self.raw;
                    self.knife_along(vec![start, b]);
                }
            }
            Impact => {
                if moved {
                    let id = self.d.doc.new_id();
                    let color = self.ts.new_fill.unwrap_or(Color::BLACK);
                    let frame = self.ts.impact_outer.unwrap_or_else(|| Rect::from_points(start, cur));
                    if let Some(g) = impact_group(self.d, &self.s.topts, frame, self.ts.impact_inner.as_ref(), color, id) {
                        self.d.add_objects("Impact", vec![g]);
                    }
                }
            }
            TwoPointLine if moved && self.s.topts.line2_mode == 0 && self.join_at(start).is_some() => {
                // Auto-join: a line dragged from an end of the selected curve continues it;
                // ending on the curve's other end closes it
                let (id, at_end, q) = self.join_at(start).unwrap();
                let (a, mut b) = constrain_line(q, cur, mods, self.s.constrain_angle);
                if (b - a).hypot() > 1e-6 {
                    self.ts.join = Some((id, at_end));
                    let close = self.joined_close_at(b).map(|f| b = f).is_some();
                    let nodes = polyline(&[a, b], false).subpaths.remove(0).nodes;
                    commit_curve(self.ts, self.d, nodes, close, "Create 2-Point Line");
                }
            }
            TwoPointLine if moved && self.s.topts.line2_mode != 0 => {
                // perpendicular or tangent to the curve the line starts on
                let tol = self.tol();
                let on = self.d.page_ref().all_objects().filter(|o| o.visible && !o.is_container()).filter_map(|o| outline_param(&o.world_path(), start)).filter(|r| r.3 <= tol).min_by(|a, b| a.3.total_cmp(&b.3));
                let (a, b) = match on {
                    Some((_, q, normal, _)) => {
                        let dir = if self.s.topts.line2_mode == 1 { normal } else { Vec2::new(normal.y, -normal.x) };
                        (q, q + dir * (cur - q).dot(dir))
                    }
                    None => (start, cur),
                };
                if (b - a).hypot() > 1e-6 {
                    add_curve(self.ts, self.d, polyline(&[a, b], false), "Create 2-Point Line");
                }
            }
            Text => {
                if self.ts.text_drag_select {
                    return;
                }
                if moved {
                    let r = Rect::from_points(start, cur);
                    if r.width() > 2.0 && r.height() > 2.0 {
                        self.ts.pending_text = Some((Point::new(r.x0, r.y0), Some(r)));
                        self.d.selection.clear();
                        return;
                    }
                }
                self.ts.pending_text = Some((start, None));
                self.d.selection.clear();
            }
            ThreePointCurve | Rect3 | Ellipse3 => {
                if moved {
                    self.ts.stage = vec![start, cur];
                }
            }
            ParallelDim | HvDim | Callout => {
                if moved {
                    self.ts.stage = vec![start, cur];
                }
            }
            _ => {
                if !moved {
                    return;
                }
                let id = self.d.doc.new_id();
                // reserve ids for graph paper cells
                if self.tool == GraphPaper {
                    for _ in 0..(self.s.graph_cols.max(1) * self.s.graph_rows.max(1)) {
                        self.d.doc.new_id();
                    }
                }
                if let Some(o) = creation_object(self.ts, self.s, self.tool, start, cur, mods, id) {
                    let label = format!("Create {}", self.tool.name());
                    self.d.add_objects(&label, vec![o]);
                }
            }
        }
    }

    fn release_guide(&mut self, grab: crate::guides::Grab, moved: bool) {
        if moved {
            let inside = self.d.canvas_rect.contains(self.inp.pos);
            let select = matches!(self.tool, ToolId::Pick | ToolId::FreehandPick | ToolId::FreeTransform);
            crate::guides::drop(self.d, self.ts, self.s, grab, self.raw, inside, select);
        } else if self.ts.was_selected && !self.mods().shift {
            crate::guides::toggle_rotate(self.d);
        }
        self.ts.was_selected = false;
        self.ts.copy_on_drop = false;
    }

    fn release_stroke(&mut self, points: Vec<Point>, times: Vec<f64>, moved: bool) {
        use ToolId::*;
        match self.tool {
            Eraser => {
                if points.len() >= 1 {
                    let page = self.d.page;
                    let w = self.s.eraser_thickness.max(0.5);
                    let mut pts = points;
                    if pts.len() == 1 {
                        pts.push(pts[0] + Vec2::new(0.01, 0.0));
                    }
                    let square = self.s.topts.eraser_square;
                    self.d.modify("Erase", |doc, sel| {
                        let ids = ops::erase_nib(doc, page, &pts, w, square);
                        if !ids.is_empty() {
                            *sel = ids;
                        }
                    });
                }
            }
            Polyline => {
                // nodes were added on press and while dragging
            }
            Knife => {
                if moved {
                    self.knife_along(points);
                }
            }
            LiveSketch => {
                if points.len() >= 2 && moved {
                    self.ts.ls_pending.push(points);
                    self.ts.ls_last = self.inp.time;
                    if self.s.topts.ls_timer <= 0.0 {
                        self.commit_livesketch();
                    }
                }
            }
            Freehand if !moved => {
                // click-click straight lines
                let p = points[0];
                match self.ts.line_start.take() {
                    Some(a) => {
                        let (a, mut b) = constrain_line(a, p, self.mods(), self.s.constrain_angle);
                        if (b - a).hypot() > 1e-6 {
                            // continuing a curve: ending on its other end closes it
                            let close = self.joined_close_at(b).map(|f| b = f).is_some();
                            let nodes = polyline(&[a, b], false).subpaths.remove(0).nodes;
                            commit_curve(self.ts, self.d, nodes, close, "Create Line");
                        }
                        self.ts.join = None;
                    }
                    None => {
                        // Auto-join: a line started on an end of the selected curve continues it
                        let j = self.join_at(p);
                        self.ts.join = j.map(|(id, at_end, _)| (id, at_end));
                        self.ts.line_start = Some(j.map_or(p, |j| j.2));
                    }
                }
            }
            _ => {
                if points.len() < 2 || !moved {
                    return;
                }
                let zoom = self.d.zoom.max(1e-6);
                let join = self.d.doc_len(self.s.auto_join.max(1.0) as f32);
                let closed_by_proximity = points.len() > 3 && (points[0] - *points.last().unwrap()).hypot() <= join;
                let fit = |pts: &[Point], smoothing: f64, closed: bool| -> NodePath {
                    let scaled: Vec<Point> = pts.iter().map(|p| Point::new(p.x * zoom, p.y * zoom)).collect();
                    let mut np = fit_freehand(&scaled, smoothing, closed);
                    np.transform(Affine::scale(1.0 / zoom));
                    np
                };
                match self.tool {
                    Freehand if self.mods().ctrl => {
                        // Ctrl: a straight line from where the drag started, at a multiple of the
                        // constrain angle, as a click-click line is (#134)
                        let j = if self.ts.line_start.is_none() { self.join_at(points[0]) } else { None };
                        self.ts.join = j.map(|(id, at_end, _)| (id, at_end));
                        let a = j.map_or(points[0], |j| j.2);
                        let (a, mut b) = constrain_line(a, *points.last().unwrap(), self.mods(), self.s.constrain_angle);
                        if (b - a).hypot() > 1e-6 {
                            let close = self.joined_close_at(b).map(|f| b = f).is_some();
                            let nodes = polyline(&[a, b], false).subpaths.remove(0).nodes;
                            commit_curve(self.ts, self.d, nodes, close, "Create Line");
                        }
                        self.ts.join = None;
                    }
                    Freehand if self.ts.line_start.is_none() && self.join_at(points[0]).is_some() => {
                        // Auto-join: a stroke started on an end of the selected curve continues it;
                        // ending on the curve's other end closes it
                        let (id, at_end, q) = self.join_at(points[0]).unwrap();
                        let mut points = points;
                        points[0] = q;
                        self.ts.join = Some((id, at_end));
                        let end = self.joined_close_at(*points.last().unwrap());
                        if let Some(f) = end {
                            *points.last_mut().unwrap() = f;
                        }
                        let mut np = fit(&points, self.s.freehand_smoothing, false);
                        let close = self.ts.auto_close || end.is_some();
                        if np.subpaths.is_empty() {
                            self.ts.join = None;
                            return;
                        }
                        commit_curve(self.ts, self.d, np.subpaths.remove(0).nodes, close, "Freehand");
                    }
                    Freehand => {
                        let closed = self.ts.auto_close || closed_by_proximity;
                        let np = fit(&points, self.s.freehand_smoothing, closed);
                        add_curve(self.ts, self.d, np, "Freehand");
                    }
                    SmartDrawing => {
                        let id = self.d.doc.new_id();
                        let level = [0.0, 0.4, 0.7, 1.0, 1.5, 2.0][self.s.smart_recognition.min(5) as usize];
                        let shape = if level > 0.0 { recognize_shape(self.ts, &points, closed_by_proximity, self.d.doc_len(6.0 * level), id) } else { None };
                        let o = shape.unwrap_or_else(|| {
                            let np = fit(&points, self.s.smart_smoothing.min(5) as f64 * 20.0, closed_by_proximity);
                            let mut st = self.ts.new_style();
                            if !closed_by_proximity {
                                st.fill = Fill::None;
                            }
                            Object::new(id, ObjKind::Path(np), Affine::IDENTITY, st)
                        });
                        self.d.add_objects("Smart Drawing", vec![o]);
                    }
                    ArtisticMedia | PainterlyBrush => {
                        let seed = (self.inp.time * 1000.0) as u32;
                        let smooth = if self.tool == PainterlyBrush { (40.0 + self.s.topts.paint_smoothing * 0.6).min(100.0) } else { 40.0 };
                        let np = fit(&points, smooth, false);
                        let profile = if self.tool == PainterlyBrush {
                            crate::propbar::painterly_profile(&self.s.topts, seed)
                        } else {
                            match self.ts.media_kind {
                                1 => WidthProfile::TaperEnd,
                                2 => WidthProfile::TaperStart,
                                3 => WidthProfile::Calligraphic { angle: 45.0, min_ratio: 0.2 },
                                4 => WidthProfile::Pressure(speed_pressure(&points, &times)),
                                5 => crate::propbar::painterly_profile(&self.s.topts, seed),
                                _ => match &self.ts.media_profile {
                                    Some(p) => crate::dockers::fit_profile(p, self.ts.media_width.max(0.1)),
                                    None => WidthProfile::Taper,
                                },
                            }
                        };
                        let id = self.d.doc.new_id();
                        let color = self.ts.new_fill.unwrap_or(Color::BLACK);
                        let style = Style { fill: Fill::None, outline: Outline { width: self.ts.media_width.max(0.1), color: Some(color), profile: Some(profile), cap: vector_core::style::LineCap::Round, join: vector_core::style::LineJoin::Round, scale_with_object: self.s.topts.media_scale, ..Outline::default() }, ..Default::default() };
                        let o = Object::new(id, ObjKind::Path(np), Affine::IDENTITY, style);
                        self.d.add_objects("Artistic Media", vec![o]);
                    }
                    _ => {}
                }
            }
        }
    }

    // ------------------------------------------------------------------------------ other events

    fn double_click(&mut self) {
        let p = self.raw;
        use ToolId::*;
        match self.tool {
            Bezier | Pen | Polyline | BSpline => {
                self.ts.drag = Drag::None;
                self.auto_close_polyline();
                super::finish(self.ts, self.d, self.s);
            }
            Crop => {
                if self.ts.crop_rect.map(|r| r.contains(p)).unwrap_or(false) {
                    super::finish(self.ts, self.d, self.s);
                }
            }
            Knife if !self.ts.stage.is_empty() => {
                let pts = std::mem::take(&mut self.ts.stage);
                self.knife_along(pts);
            }
            EditAnchor => {
                // add an anchor where the object was double-clicked
                let Some(id) = self.d.selection.first().copied().or_else(|| self.hit(p)) else { return };
                if self.anchor_under(id, p).is_some() {
                    return;
                }
                let Some(q) = self.anchor_spot(id, p) else { return };
                let auto = self.s.topts.anchor_auto;
                let mut n = 0;
                self.d.modify("Add Anchor", |doc, _| {
                    if let Some(o) = doc.find_mut(id) {
                        if o.effects.anchors.is_empty() {
                            o.effects.anchors = o.effects.anchor_list();
                        }
                        o.effects.anchors.push(ObjAnchor { pos: q, dir: None, auto });
                        n = o.effects.anchors.len() - 1;
                    }
                });
                self.ts.anchor_sel = Some((id, n));
            }
            // on a guideline the second click was for its rotation handles
            Pick if !crate::guides::selected(self.d).is_empty() => {}
            InteractiveFill => {
                if let Some(m) = crate::fountain::double_click(self.d, self.ts, p) {
                    self.out.flash = Some(m.into());
                }
            }
            Pick => {
                // an object selected inside a group or a blend (Ctrl+click, #151, #149) is what a
                // double-click on it opens; PowerClip contents picked with Alt+click are not (a
                // double-click there enters the PowerClip, #111)
                let top = self.hit(p);
                let clip = top.and_then(|t| self.d.doc.find(t)).is_some_and(|o| matches!(o.kind, ObjKind::PowerClip { .. }));
                let inner = if clip { None } else { self.selected_inside(p) };
                if let Some(id) = inner.or(top) {
                    // symmetry and perspective groups open for editing; inserted objects open in
                    // their programs
                    let open = match self.d.doc.find(id).and_then(|o| o.special.as_ref()) {
                        Some(vector_core::codes::Special::Symmetry { .. }) => Some(Cmd::SymmetryEdit),
                        Some(vector_core::codes::Special::Perspective { .. }) => Some(Cmd::PerspectiveEdit),
                        Some(vector_core::codes::Special::Ole { .. }) => Some(Cmd::OleOpen),
                        _ => None,
                    };
                    if let Some(c) = open {
                        self.d.selection = vec![id];
                        self.out.cmds.push(c);
                        return;
                    }
                    // text: edit in place, the caret at the character clicked
                    let caret = self.d.doc.find(id).and_then(|o| match &o.kind {
                        ObjKind::Text(t) => Some(vector_core::text::layout(t).hit(o.local_point(p))),
                        _ => None,
                    });
                    if let Some(caret) = caret {
                        self.d.selection = vec![id];
                        // the second click toggled rotate mode
                        self.d.rotate_mode = false;
                        self.ts.drag = Drag::None;
                        self.out.tool = Some(Text);
                        self.out.text_edit = Some(crate::docview::TextEdit { obj: id, caret, anchor: caret, blink: self.inp.time });
                        return;
                    }
                    match self.d.doc.find(id).map(|o| &o.kind) {
                        Some(ObjKind::Path(_)) => self.out.tool = Some(Shape),
                        // a PowerClip opens for editing its contents (#111)
                        Some(ObjKind::PowerClip { .. }) if self.s.dblclick_focus_mode && !self.d.doc.find(id).is_some_and(|o| o.locked) => self.enter_powerclip(id, p),
                        Some(ObjKind::Group(_)) if self.s.dblclick_focus_mode && Some(id) == top => {
                            self.d.focus = vec![id];
                            self.d.cache.key = 0;
                        }
                        Some(ObjKind::Image(_)) if self.s.dblclick_bitmap_editor => self.out.cmds.push(Cmd::EditBitmap),
                        _ => {}
                    }
                } else if self.d.editing_powerclip().is_some() {
                    // a double-click off the contents finishes editing the PowerClip
                    self.out.cmds.push(Cmd::PowerClipFinish);
                } else if !self.d.focus.is_empty() {
                    self.d.focus.clear();
                    self.d.cache.key = 0;
                }
            }
            Shape => {
                // a node double-clicked is deleted (#122); a segment double-clicked
                // gets a node there
                let tol = self.tol();
                let node = self.d.selection.iter().find_map(|&id| {
                    let o = self.d.doc.find(id).filter(|o| o.perspective_map().is_none())?;
                    let ObjKind::Path(np) = &o.kind else { return None };
                    np.all_refs().into_iter().find(|&r| np.node(r).is_some_and(|n| ((o.transform * n.p) - p).hypot() <= tol)).map(|(si, ni)| (id, si, ni))
                });
                if let Some((id, si, ni)) = node {
                    if !matches!(self.d.doc.find(id).map(|o| &o.kind), Some(ObjKind::Path(np)) if np.node_count() > 2) {
                        self.out.flash = Some("A curve needs at least two nodes".into());
                        return;
                    }
                    self.ts.drag = Drag::None;
                    self.d.modify("Delete Node", |doc, _| {
                        if let Some(ObjKind::Path(np)) = doc.find_mut(id).map(|o| &mut o.kind) {
                            np.delete_nodes(&[(si, ni)]);
                        }
                    });
                    self.d.node_sel.clear();
                    self.d.seg_sel = None;
                    return;
                }
                for id in self.d.selection.clone() {
                    let Some(o) = self.d.doc.find(id).filter(|o| o.perspective_map().is_none()) else { continue };
                    let ObjKind::Path(np) = &o.kind else { continue };
                    let local = o.transform.inverse() * p;
                    if let Some((si, seg, t, q, _)) = np.nearest(local) {
                        if ((o.transform * q) - p).hypot() <= self.tol() && t > 0.02 && t < 0.98 {
                            let mut added = None;
                            self.d.modify("Add Node", |doc, _| {
                                if let Some(o) = doc.find_mut(id) {
                                    if let ObjKind::Path(np) = &mut o.kind {
                                        added = np.insert_node(si, seg, t);
                                    }
                                }
                            });
                            if let Some((a, b)) = added {
                                self.d.node_sel = vec![(id, a, b)];
                                self.d.seg_sel = None;
                            }
                            return;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Polyline ▸ Auto-close curve: finishing a polyline closes it.
    fn auto_close_polyline(&mut self) {
        if self.tool != ToolId::Polyline || !self.s.topts.polyline_auto_close {
            return;
        }
        let n = self.ts.curve.len();
        if n >= 2 && (self.ts.curve[n - 1].p - self.ts.curve[n - 2].p).hypot() < self.d.doc_len(3.0) {
            self.ts.curve.pop();
        }
        if self.ts.curve.len() >= 3 || (self.ts.join.is_some() && self.ts.curve.len() >= 2) {
            let mut nodes = std::mem::take(&mut self.ts.curve);
            if let Some(l) = nodes.last_mut() {
                l.line_out = true;
            }
            commit_curve(self.ts, self.d, nodes, true, "Create Polyline");
        }
    }

    fn secondary(&mut self) {
        use ToolId::*;
        if matches!(self.ts.drag, Drag::Transform { .. } | Drag::Guide(crate::guides::Grab::Move { .. } | crate::guides::Grab::Turn { .. })) {
            self.ts.copy_on_drop = true;
            self.out.flash = Some("A copy will be left at the original position".into());
            return;
        }
        match self.tool {
            Zoom if self.s.zoom_right_click_out => self.d.zoom_at(self.inp.pos, 0.5),
            Bezier | Pen | Polyline | BSpline if !self.ts.curve.is_empty() => {
                self.auto_close_polyline();
                super::finish(self.ts, self.d, self.s);
            }
            ColorEyedropper => self.color_eyedropper(true),
            // right-clicking an object selects it before its right-click menu opens
            Pick | FreehandPick | FreeTransform => {
                // an object selected inside the one under the pointer (#151, #149, #111) keeps
                // its selection: the menu and a right-button drag are for it
                let hit = self.selected_inside(self.raw).or_else(|| self.hit(self.raw));
                // a guideline under the pointer is selected too, for its own menu (#190)
                match crate::guides::over(self.d, self.inp.pos) {
                    Some(crate::guides::Over::Handle(_) | crate::guides::Over::Center) => return,
                    Some(crate::guides::Over::Line(g)) if crate::guides::is_selected(self.d, g) => return,
                    Some(crate::guides::Over::Line(g)) if hit.is_none() => {
                        crate::guides::select(self.d, g, false);
                        return;
                    }
                    _ => crate::guides::clear(self.d),
                }
                match hit {
                    Some(t) if !self.d.selection.contains(&t) => self.d.selection = vec![t],
                    Some(_) => {}
                    None => self.d.selection.clear(),
                }
                // and a drag from it with the right button ends in the drop menu (#140)
                if let Some(t) = hit {
                    self.start_right_drag(t);
                }
            }
            _ => {}
        }
    }

    /// A right-button press on object `t` (now selected) with the Pick tool: the start of a
    /// right-button drag of the selection (#140).
    fn start_right_drag(&mut self, t: ObjId) {
        if !matches!(self.tool, ToolId::Pick | ToolId::FreehandPick) || !self.ts.drag.is_none() || self.ts.pick_target.is_some() || self.d.text_edit.is_some() || self.d.doc.find(t).is_none_or(|o| o.locked) {
            return;
        }
        let Some(bb) = self.d.shown_selection_bounds() else { return };
        let p = self.raw;
        self.ts.drag = Drag::Transform { kind: Xform::Move, start: p, bb, ids: self.d.selection.clone(), center: bb.center() };
        self.ts.cur = p;
        self.ts.moved = false;
        self.ts.copy_on_drop = false;
        self.ts.stamps.clear();
        self.ts.right_drag = Some(super::drop::RightGrab { obj: t, press: self.inp.pos, far: false });
    }

    /// A right-button drag: the selection follows the pointer (as an outline, nothing moves yet);
    /// let go after a real drag, the drop menu opens there. A right-click that did not move
    /// leaves the right-click menu to the canvas.
    fn right_drag(&mut self) {
        let Some(mut grab) = self.ts.right_drag else { return };
        grab.far |= (self.inp.pos - grab.press).length() > super::drop::RIGHT_DRAG_DIST;
        self.ts.moved = grab.far;
        if let Drag::Transform { ids, .. } = &self.ts.drag {
            let ex: Vec<ObjId> = ids.iter().chain(&self.ts.stamps).copied().collect();
            self.ts.cur = self.snap(self.raw, &ex);
        }
        if self.inp.secondary_down && !self.inp.secondary_released {
            self.ts.right_drag = Some(grab);
            return;
        }
        self.ts.right_drag = None;
        self.ts.moved = false;
        self.ts.snap_mark = None;
        self.ts.guide_lines.clear();
        let drag = std::mem::take(&mut self.ts.drag);
        let Drag::Transform { kind, start, bb, ids, center } = drag else { return };
        if !grab.far {
            return;
        }
        let affine = xform_affine(kind, start, self.ts.cur, bb, center, self.mods(), self.s.constrain_angle);
        let target = self.hit_except(self.raw, &ids);
        self.ts.right_drop = Some(super::drop::RightDrop { ids, source: grab.obj, affine, target, at: self.inp.pos, shown: false });
    }

    /// The topmost object at `p` other than `skip` (and their parts), as [`Self::hit`] picks.
    /// An object that holds one of `skip` (the group of an object picked with Ctrl+click, #151)
    /// is not a target either.
    fn hit_except(&self, p: Point, skip: &[ObjId]) -> Option<ObjId> {
        let filled = self.s.treat_as_filled;
        let skipped: std::collections::HashSet<ObjId> = skip.iter().copied().collect();
        let holds = |o: &Object| {
            let mut any = false;
            o.walk(&mut |x| any |= skipped.contains(&x.id));
            any
        };
        let (pi, li) = self.d.active_loc();
        let layers: Vec<&vector_core::Layer> = if self.s.edit_across_layers {
            self.d.doc.layers_on_page(self.d.page).into_iter().rev().map(|(_, _, l)| l).collect()
        } else {
            self.d.doc.pages.get(pi).and_then(|pg| pg.layers.get(li)).into_iter().collect()
        };
        let id = layers.into_iter().filter(|l| l.visible && !l.locked).find_map(|l| l.objects.iter().rev().find(|o| o.visible && self.d.doc.hit_object(o, p, self.tol(), filled) && !holds(o)).map(|o| o.id))?;
        (self.d.focus.is_empty() || self.d.focus.contains(&id)).then_some(id)
    }

    /// A comment of a Comments docker tool; the docker then takes its text.
    fn add_comment(&mut self, mark: u8, pts: Vec<Point>) {
        let author = crate::dockers::comment_author(&self.s.user_name);
        let page = self.d.page;
        let id = self.d.modify("Add Comment", |doc, _| {
            let id = doc.new_id();
            let mut c = vector_core::document::Comment::new(id, doc.pages[page].id, author, mark, &pts);
            c.date = crate::dockers::today();
            doc.comments.push(c);
            id
        });
        self.ts.comment_new = Some(id);
    }

    fn pick_target_click(&mut self) {
        let Some(target) = self.ts.pick_target.take() else { return };
        if let PickTarget::Measure { first } = target {
            match first {
                None => self.ts.pick_target = Some(PickTarget::Measure { first: Some(self.raw) }),
                Some(a) => self.ts.picked_segment = Some((a, self.raw)),
            }
            return;
        }
        if let PickTarget::DockerPoint = target {
            self.ts.picked_point = Some(self.raw);
            return;
        }
        if let PickTarget::SampleColor = target {
            let c = sample_color(self.ts, self.d, self.raw);
            self.ts.picked_color = Some(c);
            return;
        }
        if let PickTarget::Blend(b) = target {
            let hit = self.hit(self.raw);
            match crate::blendpath::pick_click(self.d, b, self.raw, hit, self.tol()) {
                crate::blendpath::Picked::Again(next) => self.ts.pick_target = Some(PickTarget::Blend(next)),
                crate::blendpath::Picked::Flash(m) => self.out.flash = Some(m.into()),
                crate::blendpath::Picked::Done => {}
            }
            return;
        }
        let Some(t) = self.hit(self.raw) else {
            self.out.flash = Some("No object was clicked".into());
            return;
        };
        if let PickTarget::DockerObject = target {
            self.ts.picked_object = Some(t);
            return;
        }
        if let PickTarget::TileShape = target {
            let Some(o) = self.d.doc.find(t) else { return };
            let closed = matches!(&o.kind, ObjKind::Path(np) if np.subpaths.iter().any(|s| s.closed)) || matches!(o.kind, ObjKind::Rect(_) | ObjKind::Ellipse(_) | ObjKind::Polygon(_));
            if !closed {
                self.out.flash = Some("Click a closed curve".into());
                return;
            }
            self.ts.picked_shape = Some(o.world_path());
            return;
        }
        if let PickTarget::ImpactBoundary { outer } = target {
            let Some(o) = self.d.doc.find(t) else { return };
            if o.is_container() || matches!(o.kind, ObjKind::Text(_)) {
                self.out.flash = Some("Groups, text and impact effects can't be boundaries".into());
                return;
            }
            let wp = o.world_path();
            if outer {
                self.ts.impact_outer = Some(self.d.doc.own_bounds(o));
            } else {
                self.ts.impact_inner = Some(wp);
            }
            let (inner, outer_r) = (self.ts.impact_inner.clone(), self.ts.impact_outer);
            regen_selected_impacts(self.d, &self.s.topts, inner.as_ref(), outer_r);
            return;
        }
        let sel: Vec<ObjId> = self.d.selection.iter().copied().filter(|x| *x != t).collect();
        if sel.is_empty() {
            return;
        }
        match target {
            PickTarget::PowerClip => {
                let center = self.s.powerclip_autocenter;
                self.d.modify("PowerClip Inside", |doc, s| {
                    if let Some(id) = ops::powerclip_centered(doc, &sel, t, center) {
                        *s = vec![id];
                    }
                });
            }
            PickTarget::CopyProperties { pen, color, fill, text } => {
                let src = self.d.doc.find(t).cloned();
                if let Some(src) = src {
                    // the same as the right-drag menu's Copy Fill / Outline / All Properties Here
                    let what = super::drop::Props { pen, color, fill, text };
                    self.d.modify("Copy Properties", |doc, _| super::drop::copy_properties(doc, &src, &sel, what));
                }
            }
            PickTarget::CopyEffect { kind, clone } => {
                let Some(src) = self.d.doc.find(t).cloned() else { return };
                if kind == 0 {
                    self.out.flash = super::perspective::copy(self.d, &src, &sel).map(Into::into);
                    return;
                }
                let name = if clone { "Clone Effect" } else { "Copy Effect" };
                // a fill or an outline goes to every object of a group; a PowerClip gives and takes
                // all of them on its frame (#188)
                let look = matches!(kind, 8 | 10 | 11);
                let own = src.effects.perspective.clone();
                let mut src = if look { src.look().clone() } else { src.shown().into_owned() };
                // (a PowerClip has its perspective for all it holds, not on its frame)
                src.effects.perspective = None;
                let ok = self.d.modify(name, |doc, _| {
                    let e = &src.effects;
                    let mut ok = false;
                    for id in &sel {
                        let Some(o) = doc.find_mut(*id) else { continue };
                        let mut copy = |o: &mut Object| match kind {
                            1 if e.envelope.is_some() => {
                                o.effects.envelope = e.envelope.clone();
                                ok = true;
                            }
                            2 => {
                                if let (ObjKind::Blend(from), ObjKind::Blend(to)) = (&src.kind, &mut o.kind) {
                                    to.steps = from.steps;
                                    to.rotation = from.rotation;
                                    to.acceleration = from.acceleration;
                                    to.color_dir = from.color_dir;
                                    to.looped = from.looped;
                                    to.color_accel = from.color_accel;
                                    to.link_accel = from.link_accel;
                                    to.size_accel = from.size_accel;
                                    ok = true;
                                }
                            }
                            3 if e.extrude.is_some() => {
                                e.extrude.iter().for_each(|e| vector_core::extrude::put(o, e));
                                ok = true;
                            }
                            4 if e.contour.is_some() => {
                                o.effects.contour = e.contour.clone();
                                ok = true;
                            }
                            5 if e.lens.is_some() => {
                                o.copy_lens(src.shown_lens());
                                ok = true;
                            }
                            6 if e.drop_shadow.is_some() || e.inner_shadow.is_some() || e.block_shadow.is_some() => {
                                o.effects.drop_shadow = e.drop_shadow.clone();
                                o.effects.inner_shadow = e.inner_shadow.clone();
                                o.effects.block_shadow = e.block_shadow.clone();
                                ok = true;
                            }
                            7 if e.distort.is_some() => {
                                o.effects.distort = e.distort.clone();
                                ok = true;
                            }
                            8 => {
                                o.style.fill = src.style.fill.clone();
                                ok = true;
                            }
                            9 => {
                                o.style.transparency = src.style.transparency.clone();
                                ok = true;
                            }
                            10 if matches!(src.style.outline.profile, Some(WidthProfile::Variable { .. })) => {
                                o.style.outline.profile = src.style.outline.profile.clone();
                                if o.style.outline.color.is_none() {
                                    o.style.outline.color = src.style.outline.color;
                                }
                                ok = true;
                            }
                            11 if matches!(src.style.fill, Fill::Mesh(_)) => {
                                o.style.fill = src.style.fill.clone();
                                ok = true;
                            }
                            255 => {
                                e.copy_to(o);
                                ok = true;
                            }
                            _ => {}
                        };
                        if look {
                            o.each_styled(&mut copy);
                        } else {
                            o.edit_shown(copy);
                        }
                        if kind == 255 {
                            match &own {
                                Some(p) => _ = o.copy_perspective(p),
                                None => _ = o.clear_perspective(),
                            }
                        }
                    }
                    ok
                });
                if !ok {
                    self.out.flash = Some("The object clicked does not have that effect".into());
                }
            }
            PickTarget::Order { in_front } => {
                // the innermost object clicked: one picked inside a group or a PowerClip goes by an
                // object of that group (#185)
                let (p, tol, filled) = (self.raw, self.tol(), self.s.treat_as_filled);
                let inner = self.d.doc.find(t).and_then(|o| self.d.doc.chain_at(o, p, tol, filled).pop()).unwrap_or(t);
                let inner = self.d.doc.find(inner).and_then(|o| self.d.doc.powerclip_content_at(o, p, tol, filled)).unwrap_or(inner);
                if !ops::can_place_by(&self.d.doc, &sel, inner) {
                    self.out.flash = Some("The object clicked isn't in the same group as the selected one".into());
                    return;
                }
                let mut doc = self.d.doc.clone();
                if ops::place_relative(&mut doc, &sel, inner, in_front) {
                    self.d.modify(if in_front { "In Front Of" } else { "Behind" }, |d, _| *d = doc);
                }
            }
            PickTarget::CopyPowerClip => {
                let Some(src) = self.d.doc.find(t).cloned() else { return };
                let ObjKind::PowerClip { frame: sf, contents: sc } = &src.kind else {
                    self.out.flash = Some("Click a PowerClip object".into());
                    return;
                };
                let sc_center = sf.bounds().center();
                let sc = sc.clone();
                self.d.modify("Copy PowerClip From", |doc, s| {
                    let mut out = vec![];
                    for id in &sel {
                        let Some((p, l, i)) = doc.locate(*id) else { continue };
                        let mut o = doc.pages[p].layers[l].objects[i].clone();
                        let frame = o.take_apart().map(|(f, _)| f).unwrap_or(o);
                        let fb = frame.bounds();
                        let mut contents = sc.clone();
                        for c in contents.iter_mut() {
                            doc.reassign_ids(c);
                            c.apply_transform(kurbo::Affine::translate(fb.center() - sc_center));
                        }
                        let nid = doc.new_id();
                        let mut w = vector_core::Object::new(nid, ObjKind::PowerClip { frame: Box::new(frame), contents }, kurbo::Affine::IDENTITY, Default::default());
                        w.name = "PowerClip".into();
                        doc.pages[p].layers[l].objects[i] = w;
                        out.push(nid);
                    }
                    *s = out;
                });
            }
            PickTarget::ImpactBoundary { .. } | PickTarget::SampleColor | PickTarget::TileShape | PickTarget::Measure { .. } | PickTarget::DockerPoint | PickTarget::DockerObject | PickTarget::Blend(_) => {}
            PickTarget::EnvelopeFrom => {
                let Some(src) = self.d.doc.find(t) else { return };
                let Some(handles) = envelope_from_shape(&src.shown().world_path()) else {
                    self.out.flash = Some("The object clicked has no shape to take".into());
                    return;
                };
                let tt = &self.s.topts;
                let env = EnvelopeEffect { handles, mode: 3, mapping: tt.env_mapping, keep_lines: tt.env_keep_lines };
                self.d.modify("Create Envelope From", |doc, _| {
                    for id in &sel {
                        doc.edit_shown(*id, |o| {
                            if !o.is_container() {
                                o.effects.envelope = Some(env.clone());
                            }
                        });
                    }
                });
            }
            PickTarget::FitToPath => {
                let text = sel[0];
                let ok = self.d.modify("Fit Text to Path", |doc, _| ops::fit_text_to_path(doc, text, t));
                if !ok {
                    self.out.flash = Some("Select a text object, then click a curve".into());
                }
            }
        }
    }

    // ------------------------------------------------------------------------------ tool actions

    fn add_dimension(&mut self, pts: Vec<Point>) {
        let chain = (pts.len() == 3).then(|| (pts[1], pts[2] - pts[1]));
        let mut dim = super::dimension::drawn(self.d, self.s, self.tool, pts);
        if self.s.topts.dim_successive && chain.is_some() && matches!(dim.kind, DimensionKind::Parallel | DimensionKind::HorizontalVertical) {
            self.ts.dim_chain = chain;
        }
        if super::dimension::attaches(self.d, self.s, dim.kind) {
            self.d.doc.attach_dimension(self.d.page, &mut dim);
        }
        let o = super::dimension::object(self.d, self.ts, dim);
        let label = format!("Create {}", self.tool.name());
        self.d.add_objects(&label, vec![o]);
    }

    /// The straight chord of the segment of a curve under the pointer (document coordinates), of a
    /// part of a group too.
    fn segment_at(&self, p: Point) -> Option<(Point, Point)> {
        let o = self.d.doc.find(self.hit(p)?)?;
        let part = self.d.doc.chain_at(o, p, self.tol(), self.s.treat_as_filled).last().copied();
        let o = part.and_then(|id| o.find(id)).unwrap_or(o);
        let o = if let ObjKind::PowerClip { frame, .. } = &o.kind { frame } else { o };
        // to_curve() is already in document coordinates
        let np = o.to_curve()?;
        let (si, seg, _, _, _) = np.nearest(p)?;
        let (c, _) = np.subpaths.get(si)?.segment(seg)?;
        Some((c.p0, c.p3))
    }

    /// Connector attachment under the pointer: (object, normalized anchor, document point).
    fn attach_at(&self, p: Point) -> Option<(ObjId, Point, Point)> {
        let id = self.hit(p)?;
        let o = self.d.doc.find(id)?;
        if matches!(o.kind, ObjKind::Connector(_) | ObjKind::Dimension(_)) {
            return None;
        }
        let b = self.d.doc.own_bounds(o);
        if b.width() <= 0.0 || b.height() <= 0.0 {
            return None;
        }
        let mut best = (f64::MAX, Point::ZERO, Point::ZERO);
        for a in o.effects.anchor_list() {
            let (u, v) = (a.pos.x, a.pos.y);
            let q = Point::new(b.x0 + u * b.width(), b.y0 + v * b.height());
            let dd = (q - p).hypot();
            if dd < best.0 {
                best = (dd, Point::new(u, v), q);
            }
        }
        Some((id, best.1, best.2))
    }

    fn apply_effect(&mut self, obj: ObjId, start: Point, end: Point) {
        // Ctrl holds the line of a gradient to the constrain-angle steps
        let end = if matches!(self.tool, ToolId::Transparency | ToolId::InteractiveFill) { constrain_line(start, end, self.mods(), self.s.constrain_angle).1 } else { end };
        let dv = end - start;
        let tool = self.tool;
        let Some(o) = self.d.doc.find(obj).map(|o| o.shown()) else { return };
        let o = &*o;
        let bb = o.bounds();
        let center = bb.center();
        let main = o.style.fill.main_color().unwrap_or(Color::rgb(0x80, 0x80, 0x80));
        let wbb = warp_bbox(o);
        let distort_kind = self.ts.distort_kind;
        let outward = (end - center).hypot() > (start - center).hypot();
        let contour = crate::contour::dragged(o.effects.contour.as_ref(), &self.s.topts.contour, outward, dv);
        if tool == ToolId::Contour {
            self.out.contour = Some(contour.clone());
        }
        let fill_kind = self.ts.fill_kind;
        let label = match tool {
            ToolId::DropShadow => "Drop Shadow",
            ToolId::InnerShadow => "Inner Shadow",
            ToolId::BlockShadow => "Block Shadow",
            ToolId::Contour => "Contour",
            ToolId::Distort => "Distortion",
            ToolId::Transparency => "Transparency",
            _ => "Fill",
        };
        self.d.modify(label, |doc, _| {
            doc.edit_shown(obj, |o| match tool {
                ToolId::DropShadow => o.effects.drop_shadow = Some(DropShadow { offset: dv, feather: 8.0, color: Color::BLACK, opacity: 50.0, inner: false, ..Default::default() }),
                ToolId::InnerShadow => o.effects.inner_shadow = Some(DropShadow { offset: dv, feather: 6.0, color: Color::BLACK, opacity: 70.0, inner: true, ..Default::default() }),
                ToolId::BlockShadow => o.effects.block_shadow = Some(BlockShadow { offset: dv, color: Color::rgb(0x40, 0x40, 0x40), ..Default::default() }),
                ToolId::Contour => o.effects.contour = Some(contour),
                ToolId::Distort => {
                    let rmax = (wbb.width().max(wbb.height()) / 2.0).max(1.0);
                    let start = off_plane(o, start);
                    let c = Point::new(((start.x - wbb.x0) / wbb.width().max(1e-9)).clamp(0.0, 1.0), ((start.y - wbb.y0) / wbb.height().max(1e-9)).clamp(0.0, 1.0));
                    let amount = match distort_kind {
                        DistortKind::Twister => dv.x / rmax * 360.0,
                        _ => (dv.x / rmax * 100.0).clamp(-200.0, 200.0),
                    };
                    o.effects.distort = Some(DistortEffect { kind: distort_kind, amount, frequency: 6.0, center: c });
                }
                ToolId::Transparency => {
                    let mut g = Gradient::linear(Color::WHITE, Color::BLACK);
                    g.place_square(start, end, crate::fountain::space(o));
                    o.style.transparency = Transparency::Gradient(g);
                }
                _ => o.style.fill = Fill::Gradient(crate::fountain::dragged_fill(o, fill_kind, main, start, end)),
            });
        });
        if tool == ToolId::InteractiveFill {
            // its last color is ready to be changed
            crate::fountain::press(self.d, self.ts, obj, crate::fountain::Part::End);
        }
    }

    fn color_eyedropper(&mut self, outline: bool) {
        let p = self.raw;
        if !self.ts.eye_apply || self.ts.eyedrop_color.is_none() || self.mods().shift {
            // sample size: 1 x 1, 2 x 2 or 5 x 5 screen pixels
            let n = [1, 2, 5][self.s.topts.eye_area.min(2) as usize];
            let step = self.d.doc_len(1.0);
            let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
            // one color all over: kept as it is, with its inks
            let mut same: Option<Color> = None;
            let mut mixed = false;
            for i in 0..n {
                for j in 0..n {
                    let q = p + Vec2::new((i as f64 - (n - 1) as f64 / 2.0) * step, (j as f64 - (n - 1) as f64 / 2.0) * step);
                    let c = sample_color(self.ts, self.d, q);
                    mixed |= *same.get_or_insert(c) != c;
                    r += c.r as u32;
                    g += c.g as u32;
                    b += c.b as u32;
                }
            }
            let k = (n * n) as u32;
            let c = same.filter(|_| !mixed).unwrap_or(Color::rgb((r / k) as u8, (g / k) as u8, (b / k) as u8));
            self.ts.eyedrop_color = Some(c);
            self.ts.eye_apply = true;
            // Linux: a click in the drawing ends "Select from Desktop", as the click
            // Windows reads from the screen does (X11 leaves clicks inside the window to this)
            #[cfg(target_os = "linux")]
            {
                self.ts.desktop_pick = false;
            }
            self.out.flash = Some(format!("Sampled color R{} G{} B{}", c.r, c.g, c.b));
            return;
        }
        let Some(c) = self.ts.eyedrop_color else { return };
        if let Some(id) = self.hit(p) {
            self.d.modify(if outline { "Outline Color" } else { "Fill Color" }, |doc, _| {
                if let Some(o) = doc.find_mut(id) {
                    o.each_styled(&mut |o| {
                        if outline {
                            o.style.outline.color = Some(c);
                        } else {
                            o.style.fill = Fill::Solid(c);
                        }
                    });
                }
            });
        }
    }

    fn attributes_eyedropper(&mut self) {
        let p = self.raw;
        let Some(id) = self.hit(p) else { return };
        if !self.ts.attr_apply || self.ts.eyedrop_attrs.is_none() || self.mods().shift {
            if let Some(o) = self.d.doc.find(id) {
                let shown = o.shown();
                let style = vector_core::Style { transparency: shown.style.transparency.clone(), ..o.look().style.clone() };
                self.ts.eyedrop_attrs = Some((style, shown.effects.clone()));
                self.ts.eyedrop_source = Some(o.clone());
                self.ts.attr_apply = true;
                self.out.flash = Some("Attributes sampled; click objects to apply them".into());
            }
            return;
        }
        let Some((st, fx)) = self.ts.eyedrop_attrs.clone() else { return };
        let src = self.ts.eyedrop_source.clone();
        let src_bounds = src.as_ref().map(|s| self.d.doc.bounds_of(s));
        let t = self.s.topts.clone();
        self.d.modify("Apply Attributes", |doc, _| {
            let Some(b) = doc.find(id).map(|o| doc.bounds_of(o)) else { return };
            let Some(o) = doc.find_mut(id) else { return };
            // properties: outline, fill, text (of a PowerClip's frame, #188)
            o.each_styled(&mut |o| {
                if t.eye_props[0] {
                    o.style.outline = st.outline.clone();
                }
                if t.eye_props[1] {
                    o.style.fill = st.fill.clone();
                }
            });
            if t.eye_props[1] {
                o.edit_shown(|o| o.style.transparency = st.transparency.clone());
            }
            if t.eye_props[2] {
                let from = src.as_ref().map(|s| s.shown());
                if let Some(ObjKind::Text(from)) = from.as_ref().map(|s| &s.kind) {
                    o.edit_shown(|o| {
                        if let ObjKind::Text(dst) = &mut o.kind {
                            dst.format = from.format.clone();
                            dst.spans.clear();
                        }
                    });
                }
            }
            // transformations: size, rotation, position
            if let (Some(s), Some(sb)) = (&src, src_bounds) {
                if t.eye_xforms[1] {
                    let ang = |a: Affine| {
                        let c = a.as_coeffs();
                        c[1].atan2(c[0])
                    };
                    let d = ang(s.transform) - ang(o.transform);
                    if d.abs() > 1e-9 {
                        o.apply_transform(Affine::rotate_about(d, b.center()));
                    }
                }
                // the sizes the selection frames show, contours included
                let frame = |o: &Object| vector_core::contour::frame(o, &|_| None);
                let b = frame(o);
                if t.eye_xforms[0] && b.width() > 1e-9 && b.height() > 1e-9 {
                    let a = Affine::translate(b.center().to_vec2()) * Affine::scale_non_uniform(sb.width() / b.width(), sb.height() / b.height()) * Affine::translate(-b.center().to_vec2());
                    o.apply_transform(a);
                }
                if t.eye_xforms[2] {
                    let b = frame(o);
                    o.apply_transform(Affine::translate(sb.center() - b.center()));
                }
            }
            // effects: perspective, envelope, blend, extrude, contour, lens, PowerClip, drop shadow, distortion
            let e = &t.eye_effects;
            o.edit_shown(|o| {
                if e[1] {
                    o.effects.envelope = fx.envelope.clone();
                }
                if e[3] {
                    o.effects.extrude = None;
                    fx.extrude.iter().for_each(|e| vector_core::extrude::put(o, e));
                }
                if e[4] {
                    o.effects.contour = fx.contour.clone();
                }
                if e[5] {
                    o.copy_lens(src.as_ref().and_then(|s| s.shown().shown_lens()));
                }
                if e[7] {
                    o.effects.drop_shadow = fx.drop_shadow.clone();
                    o.effects.inner_shadow = fx.inner_shadow.clone();
                    o.effects.block_shadow = fx.block_shadow.clone();
                }
                if e[8] {
                    o.effects.distort = fx.distort.clone();
                }
            });
            // (last: it is made to fit the object; a PowerClip has it for all it holds)
            if e[0] {
                match src.as_ref().and_then(|s| s.effects.perspective.as_deref()) {
                    Some(p) => _ = o.copy_perspective(p),
                    None => _ = o.clear_perspective(),
                }
            }
        });
    }

    fn mesh_fill_click(&mut self) {
        let p = self.raw;
        if self.ts.mesh_sample {
            // Sample: the color under the pointer goes to the selected patch
            self.ts.mesh_sample = false;
            let c = sample_color(self.ts, self.d, p);
            let Some(&id) = self.d.selection.first() else { return };
            let cell = self.ts.table_cell;
            self.d.modify("Mesh Fill Color", |doc, _| {
                doc.edit_shown(id, |o| {
                    if let Fill::Mesh(m) = &mut o.style.fill {
                        let n = m.cols + 1;
                        let nodes: Vec<usize> = match cell.filter(|(r, c)| *r < m.rows && *c < m.cols) {
                            Some((r, cc)) => vec![r * n + cc, r * n + cc + 1, (r + 1) * n + cc, (r + 1) * n + cc + 1],
                            None => (0..m.colors.len()).collect(),
                        };
                        for i in nodes {
                            if let Some(x) = m.colors.get_mut(i) {
                                *x = c;
                            }
                        }
                    }
                });
            });
            return;
        }
        let Some(id) = self.hit(p) else {
            self.d.selection.clear();
            return;
        };
        self.d.selection = vec![id];
        let (cols, rows) = (self.s.mesh_cols.max(1) as usize, self.s.mesh_rows.max(1) as usize);
        let Some(o) = self.d.doc.find(id).map(|o| o.shown()) else { return };
        if let Fill::Mesh(m) = &o.style.fill {
            // select the patch under the pointer (used by palette clicks)
            let uv = fill_uv(&o, p);
            let c = ((uv.x * m.cols as f64).floor().max(0.0) as usize).min(m.cols.saturating_sub(1));
            let r = ((uv.y * m.rows as f64).floor().max(0.0) as usize).min(m.rows.saturating_sub(1));
            self.ts.table_cell = Some((r, c));
            return;
        }
        let base = o.style.fill.main_color().unwrap_or(Color::WHITE);
        self.d.modify("Mesh Fill", |doc, _| {
            doc.edit_shown(id, |o| o.style.fill = Fill::Mesh(vector_core::style::MeshFill::new(cols, rows, base)));
        });
    }

    fn smart_fill(&mut self) {
        let p = self.raw;
        let page = self.d.page;
        match ops::smart_fill_region(&self.d.doc, page, p) {
            Some(bp) => {
                let id = self.d.doc.new_id();
                let t = &self.s.topts;
                let mut st = self.ts.new_style();
                st.fill = match t.sf_fill_src {
                    1 => Fill::Solid(t.sf_fill),
                    2 => Fill::None,
                    _ => Fill::Solid(self.ts.new_fill.unwrap_or(self.default_fill)),
                };
                match t.sf_outline_src {
                    1 => {
                        st.outline.width = t.sf_outline_w;
                        st.outline.color = Some(t.sf_outline);
                    }
                    2 => st.outline.color = None,
                    _ => {}
                }
                let o = Object::new(id, ObjKind::Path(NodePath::from_bez(&bp)), Affine::IDENTITY, st);
                self.d.add_objects("Smart Fill", vec![o]);
            }
            None => self.out.flash = Some("Click inside an area enclosed by objects".into()),
        }
    }

    fn virtual_delete(&mut self, p: Point) {
        // any curve or shape outline; a shape becomes curves in the same undo step (#117)
        let Some(cut) = ops::virtual_cut_at(&self.d.doc, self.d.page, p, self.tol()) else {
            self.out.flash = Some("Click a curve segment between intersections".into());
            return;
        };
        self.d.modify("Virtual Segment Delete", |doc, sel| {
            if ops::apply_virtual_cut(doc, &cut).is_none() {
                sel.retain(|id| *id != cut.id);
            }
        });
    }

    // ------------------------------------------------------------------------------ brushes

    fn begin_brush(&mut self) {
        // the deformation brushes work on curves: convert the selected shapes first
        let needs: Vec<ObjId> = self.d.selection.iter().copied().filter(|id| self.d.doc.find(*id).map(|o| !matches!(o.kind, ObjKind::Path(_)) && !o.is_container()).unwrap_or(false)).collect();
        self.d.checkpoint(self.tool.name());
        if !needs.is_empty() {
            let new_ids = ops::convert_to_curves(&mut self.d.doc, &needs);
            self.d.selection.retain(|id| !needs.contains(id));
            self.d.selection.extend(new_ids);
        }
    }

    fn brush_step(&mut self, p: Point, delta: Vec2) {
        let radius = (self.ts.brush_size / 2.0).max(0.5);
        let strength = (self.ts.brush_strength / 100.0).clamp(0.01, 1.0);
        let dt = self.inp.dt.clamp(0.0, 0.1);
        let tool = self.tool;
        let t = &self.s.topts;
        let repel = t.repel != self.mods().ctrl;
        let ccw = t.twirl_ccw != self.mods().ctrl;
        let smear_smooth = t.smear_smooth;
        let rough = (t.rough_freq.max(0.1), t.rough_fixed.then_some(t.rough_bearing));
        let ids = self.d.selection.clone();
        let mut changed = false;
        for id in ids {
            let Some(o) = self.d.doc.find_mut(id) else { continue };
            let t = o.transform;
            let inv = t.inverse();
            let lp = o.local_point(p);
            let ld = lp - o.local_point(p - delta);
            let scale = (o.local_point(p + Vec2::new(radius, 0.0)) - lp).hypot();
            let r = scale.max(1e-6);
            let ObjKind::Path(np) = &mut o.kind else { continue };
            if tool == ToolId::Roughen {
                let bearing = rough.1.map(|b| {
                    let v = Vec2::new(b.to_radians().cos(), -b.to_radians().sin());
                    inv * Point::new(v.x, v.y) - inv * Point::ZERO
                });
                changed |= roughen(np, lp, r, strength, rough.0, bearing);
                continue;
            }
            for sp in np.subpaths.iter_mut() {
                let n = sp.nodes.len();
                let snapshot: Vec<Point> = sp.nodes.iter().map(|x| x.p).collect();
                for i in 0..n {
                    let dist = (sp.nodes[i].p - lp).hypot();
                    if dist > r {
                        continue;
                    }
                    let fall = 1.0 - dist / r;
                    // smooth smears fall off gently, pointed ones are drawn out to a point
                    let w = if tool == ToolId::Smear && !smear_smooth { fall * fall * fall } else { fall * fall * (3.0 - 2.0 * fall) };
                    let mv: Vec2 = match tool {
                        ToolId::Smear | ToolId::Smudge => ld * (w * strength),
                        ToolId::AttractRepel => {
                            let v = lp - sp.nodes[i].p;
                            let k = w * strength * dt * 4.0;
                            if repel {
                                -v * k
                            } else {
                                v * k
                            }
                        }
                        ToolId::Twirl => {
                            let ang = w * strength * dt * 6.0 * if ccw { -1.0 } else { 1.0 };
                            let v = sp.nodes[i].p - lp;
                            let (sn, cs) = ang.sin_cos();
                            let nv = Vec2::new(v.x * cs - v.y * sn, v.x * sn + v.y * cs);
                            nv - v
                        }
                        ToolId::Smooth => {
                            if !sp.closed && (i == 0 || i == n - 1) {
                                Vec2::ZERO
                            } else {
                                let prev = snapshot[(i + n - 1) % n];
                                let next = snapshot[(i + 1) % n];
                                let mid = prev.midpoint(next);
                                (mid - snapshot[i]) * (w * strength * 0.15)
                            }
                        }
                        _ => Vec2::ZERO,
                    };
                    if mv.hypot() > 0.0 {
                        let nd = &mut sp.nodes[i];
                        nd.p += mv;
                        nd.c_in += mv;
                        nd.c_out += mv;
                        if tool == ToolId::Smooth {
                            nd.kind = NodeKind::Smooth;
                        }
                        changed = true;
                    }
                }
                if tool == ToolId::Smooth && changed {
                    // re-derive smooth handles for the moved nodes
                    for i in 0..n {
                        if (sp.nodes[i].p - lp).hypot() > r || (!sp.closed && (i == 0 || i == n - 1)) {
                            continue;
                        }
                        let prev = sp.nodes[(i + n - 1) % n].p;
                        let next = sp.nodes[(i + 1) % n].p;
                        let tan = (next - prev) * (1.0 / 6.0);
                        let nd = &mut sp.nodes[i];
                        nd.c_in = nd.p - tan;
                        nd.c_out = nd.p + tan;
                        nd.line_out = false;
                        let pi = (i + n - 1) % n;
                        sp.nodes[pi].line_out = false;
                    }
                }
            }
        }
        if changed {
            self.d.history.touch();
        }
    }
}

// ------------------------------------------------------------------------------ geometry helpers

/// The nearest point of an outline by arc length: (t 0..1 along its subpath, point, left
/// normal, distance). `t` is measured like the variable width renderer measures it.
pub fn outline_param(path: &BezPath, p: Point) -> Option<(f64, Point, Vec2, f64)> {
    let mut best: Option<(f64, Point, Vec2, f64)> = None;
    for (pts, _) in geom::flatten_polylines(path, 0.2) {
        if pts.len() < 2 {
            continue;
        }
        let mut acc = vec![0.0];
        for w in pts.windows(2) {
            acc.push(acc.last().unwrap() + (w[1] - w[0]).hypot());
        }
        let total = acc.last().copied().unwrap_or(1.0).max(1e-9);
        for (i, w) in pts.windows(2).enumerate() {
            let d = w[1] - w[0];
            let l2 = d.hypot2();
            let f = if l2 > 1e-12 { ((p - w[0]).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let q = w[0] + d * f;
            let dist = (p - q).hypot();
            if best.map_or(true, |b| dist < b.3) {
                let dir = d.normalize();
                let dir = if dir.x.is_finite() { dir } else { Vec2::new(1.0, 0.0) };
                best = Some(((acc[i] + f * d.hypot()) / total, q, Vec2::new(-dir.y, dir.x), dist));
            }
        }
    }
    best
}

/// The length of the longest subpath of an outline.
pub fn outline_length(path: &BezPath) -> f64 {
    geom::flatten_polylines(path, 0.2).iter().map(|(pts, _)| pts.windows(2).map(|w| (w[1] - w[0]).hypot()).sum::<f64>()).fold(0.0, f64::max)
}

/// The point and left normal of the first subpath of an outline at arc-length fraction `t`.
pub fn outline_point(path: &BezPath, t: f64) -> Option<(Point, Vec2)> {
    let (pts, _) = geom::flatten_polylines(path, 0.2).into_iter().find(|(p, _)| p.len() >= 2)?;
    let total: f64 = pts.windows(2).map(|w| (w[1] - w[0]).hypot()).sum();
    let mut want = t.clamp(0.0, 1.0) * total;
    let last = pts.len() - 2;
    for (i, w) in pts.windows(2).enumerate() {
        let l = (w[1] - w[0]).hypot();
        if want <= l || i == last {
            let d = (w[1] - w[0]).normalize();
            let d = if d.x.is_finite() { d } else { Vec2::new(1.0, 0.0) };
            let f = if l > 1e-12 { (want / l).clamp(0.0, 1.0) } else { 0.0 };
            return Some((w[0] + (w[1] - w[0]) * f, Vec2::new(-d.y, d.x)));
        }
        want -= l;
    }
    None
}

/// Where a ray from `c` along `u` last crosses an outline.
fn ray_exit(path: &BezPath, c: Point, u: Vec2) -> Option<Point> {
    let far = c + u * 1e5;
    let mut best: Option<f64> = None;
    for (pts, closed) in geom::flatten_polylines(path, 0.2) {
        let mut pts = pts;
        if closed && !pts.is_empty() {
            pts.push(pts[0]);
        }
        for w in pts.windows(2) {
            if let Some((ta, _, _)) = geom::seg_intersect(c, far, w[0], w[1]) {
                best = Some(best.map_or(ta, |b: f64| b.max(ta)));
            }
        }
    }
    best.map(|ta| c + (far - c) * ta)
}

/// The parameters where the line `p + u * s` is inside `frame`.
fn clip_line(frame: Rect, p: Point, u: Vec2) -> Option<(f64, f64)> {
    let mut t0 = f64::NEG_INFINITY;
    let mut t1 = f64::INFINITY;
    for (pc, uc, lo, hi) in [(p.x, u.x, frame.x0, frame.x1), (p.y, u.y, frame.y0, frame.y1)] {
        if uc.abs() < 1e-12 {
            if pc < lo || pc > hi {
                return None;
            }
        } else {
            let (a, b) = ((lo - pc) / uc, (hi - pc) / uc);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
        }
    }
    (t1 > t0).then_some((t0, t1))
}

/// Envelope ▸ Create Envelope From: the envelope handles that give an object the shape of an
/// outline (rays from its center through the eight handle positions).
pub fn envelope_from_shape(path: &BezPath) -> Option<[Vec2; 8]> {
    let b = path.bounding_box();
    if b.width() < 1e-6 || b.height() < 1e-6 {
        return None;
    }
    let c = b.center();
    let mut h = [Vec2::ZERO; 8];
    for (i, hv) in h.iter_mut().enumerate() {
        let (u, v) = ENVELOPE_BASE[i];
        let target = Point::new(b.x0 + u * b.width(), b.y0 + v * b.height());
        let q = ray_exit(path, c, (target - c).normalize()).unwrap_or(target);
        *hv = Vec2::new((q.x - b.x0) / b.width() - u, (q.y - b.y0) / b.height() - v);
    }
    Some(h)
}

// ------------------------------------------------------------------------------ Impact tool

/// Impact tool: the lines of an impact effect in `frame`: radial lines toward the center (or
/// around the inner boundary), or parallel lines at the angle, with the property bar settings.
pub fn impact_paths(t: &crate::settings::ToolOpts, frame: Rect, inner: Option<&BezPath>, seed: u32) -> Vec<BezPath> {
    let mut out = vec![];
    if frame.width() < 1.0 || frame.height() < 1.0 {
        return out;
    }
    let mut state = seed.wrapping_mul(747796405).wrapping_add(2891336453).max(1);
    let mut rnd = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as f64 / u32::MAX as f64
    };
    // widths and spacings go from the minimum to the maximum in steps, in order or at random
    let series = |range: [f64; 2], steps: u32| -> Vec<f64> {
        if (range[1] - range[0]).abs() < 1e-9 {
            return vec![range[0]];
        }
        let n = steps as usize + 2;
        (0..n).map(|i| range[0] + (range[1] - range[0]) * i as f64 / (n - 1) as f64).collect()
    };
    let widths = series(t.impact_width, t.impact_width_steps);
    let spacings = series(t.impact_spacing, t.impact_spacing_steps);
    let pick = |v: &[f64], i: usize, random: bool, r: f64| if random { v[((r * v.len() as f64) as usize).min(v.len() - 1)] } else { v[i % v.len()] };
    let widest = (t.impact_widest / 100.0).clamp(0.0, 1.0);
    let style = t.impact_style;
    let (rand_start, rand_end) = (t.impact_ends & 1 != 0, t.impact_ends & 2 != 0);
    // a line from `a` (s = 0) to `b` (s = 1) in the line style
    let shape = |a: Point, b: Point, w: f64| -> BezPath {
        let d = b - a;
        let len = d.hypot();
        let mut bp = BezPath::new();
        if len < 1e-6 || w <= 0.0 {
            return bp;
        }
        let n = Vec2::new(-d.y, d.x) / len * (w / 2.0);
        let m = a + d * widest;
        match style {
            1 => {
                bp.move_to(a);
                bp.line_to(m + n);
                bp.line_to(b);
                bp.line_to(m - n);
            }
            2 => {
                bp.move_to(a);
                bp.line_to(m + n);
                bp.line_to(b + n);
                bp.line_to(b - n);
                bp.line_to(m - n);
            }
            3 => {
                bp.move_to(a + n);
                bp.line_to(b + n);
                bp.line_to(b - n);
                bp.line_to(a - n);
            }
            _ => {
                bp.move_to(a);
                bp.line_to(b + n);
                bp.line_to(b - n);
            }
        }
        bp.close_path();
        bp
    };
    if !t.impact_parallel {
        // radial: from the inner edge out to the frame; the spacing is measured around the frame
        let c = inner.map(|p| p.bounding_box().center()).unwrap_or(frame.center());
        let (rx, ry) = (frame.width() * 0.2, frame.height() * 0.2);
        let radius = ((frame.width() + frame.height()) / 4.0).max(1.0);
        let rot = t.impact_angle.to_radians();
        let mut ang = 0.0f64;
        let mut i = 0;
        while ang < std::f64::consts::TAU - 1e-9 && i < 4000 {
            let u = Vec2::new(ang.cos(), ang.sin());
            let pin = match inner {
                Some(path) => ray_exit(path, c, u).unwrap_or(c),
                None => c + u * (1.0 / ((u.x / rx).powi(2) + (u.y / ry).powi(2)).sqrt()),
            };
            // with an inner boundary the lines turn around its edge by the angle
            let dir = if inner.is_some() { Vec2::new(u.x * rot.cos() - u.y * rot.sin(), u.x * rot.sin() + u.y * rot.cos()) } else { u };
            if let Some((_, s1)) = clip_line(frame, pin, dir).filter(|r| r.1 > 0.0) {
                let (mut a, mut b) = (pin, pin + dir * s1);
                if rand_start {
                    b = a + (b - a) * (0.6 + 0.4 * rnd());
                }
                if rand_end {
                    a = a + (b - a) * (0.4 * rnd());
                }
                let r = rnd();
                let bp = shape(a, b, pick(&widths, i, t.impact_width_random, r));
                if !bp.elements().is_empty() {
                    out.push(bp);
                }
            }
            let r = rnd();
            ang += (pick(&spacings, i, t.impact_spacing_random, r) / radius).max(0.002);
            i += 1;
        }
    } else {
        // parallel: lines across the frame at the angle, the spacing apart
        let th = t.impact_angle.to_radians();
        let u = Vec2::new(th.cos(), -th.sin());
        let n = Vec2::new(-u.y, u.x);
        let corners = [Point::new(frame.x0, frame.y0), Point::new(frame.x1, frame.y0), Point::new(frame.x1, frame.y1), Point::new(frame.x0, frame.y1)];
        let lo = corners.iter().map(|p| p.to_vec2().dot(n)).fold(f64::INFINITY, f64::min);
        let hi = corners.iter().map(|p| p.to_vec2().dot(n)).fold(f64::NEG_INFINITY, f64::max);
        let along = frame.center().to_vec2().dot(u);
        let mut i = 0;
        let mut off = lo + pick(&spacings, 0, false, 0.0) / 2.0;
        while off < hi && i < 4000 {
            let base = Point::ZERO + n * off + u * along;
            if let Some((s0, s1)) = clip_line(frame, base, u) {
                // pieces outside the inner boundary
                let mut cuts = vec![s0, s1];
                if let Some(path) = inner {
                    let (a, b) = (base + u * s0, base + u * s1);
                    for (pts, closed) in geom::flatten_polylines(path, 0.2) {
                        let mut pts = pts;
                        if closed && !pts.is_empty() {
                            pts.push(pts[0]);
                        }
                        for w in pts.windows(2) {
                            if let Some((ta, _, _)) = geom::seg_intersect(a, b, w[0], w[1]) {
                                cuts.push(s0 + (s1 - s0) * ta);
                            }
                        }
                    }
                    cuts.sort_by(|x, y| x.total_cmp(y));
                }
                for w in cuts.windows(2) {
                    let (mut a, mut b) = (base + u * w[0], base + u * w[1]);
                    if (b - a).hypot() < 0.5 {
                        continue;
                    }
                    if let Some(path) = inner {
                        if geom::contains(path, a.midpoint(b), false) {
                            continue;
                        }
                    }
                    if rand_start {
                        a = a + (b - a) * (0.4 * rnd());
                    }
                    if rand_end {
                        b = b + (a - b) * (0.4 * rnd());
                    }
                    let r = rnd();
                    let bp = shape(a, b, pick(&widths, i, t.impact_width_random, r));
                    if !bp.elements().is_empty() {
                        out.push(bp);
                    }
                }
            }
            let r = rnd();
            off += pick(&spacings, i + 1, t.impact_spacing_random, r).max(0.1) + pick(&widths, i, false, 0.0);
            i += 1;
        }
    }
    out
}

/// The lines of an impact effect as objects of the given color.
fn impact_objects(doc: &mut vector_core::Document, paths: Vec<BezPath>, color: Color) -> Vec<Object> {
    paths
        .into_iter()
        .map(|bp| {
            let st = Style { fill: Fill::Solid(color), outline: Outline { color: None, ..Outline::default() }, ..Default::default() };
            Object::new(doc.new_id(), ObjKind::Path(NodePath::from_bez(&bp)), Affine::IDENTITY, st)
        })
        .collect()
}

/// A new impact effect: a group of its lines that remembers its frame so the property bar can
/// change it later.
fn impact_group(d: &mut DocView, t: &crate::settings::ToolOpts, frame: Rect, inner: Option<&BezPath>, color: Color, id: ObjId) -> Option<Object> {
    let seed = (id as u32).wrapping_mul(2654435761);
    let paths = impact_paths(t, frame, inner, seed);
    if paths.is_empty() {
        return None;
    }
    let kids = impact_objects(&mut d.doc, paths, color);
    let mut g = Object::new(id, ObjKind::Group(kids), Affine::IDENTITY, Style::default());
    g.name = "Impact Effect".into();
    let b = d.doc.own_bounds(&g);
    g.special = Some(vector_core::codes::Special::Impact { frame: [frame.x0, frame.y0, frame.x1, frame.y1], bounds: [b.x0, b.y0, b.x1, b.y1], seed });
    Some(g)
}

/// Make the selected impact effects again with the property bar settings and boundaries.
fn regen_selected_impacts(d: &mut DocView, t: &crate::settings::ToolOpts, inner: Option<&BezPath>, outer: Option<Rect>) {
    use vector_core::codes::Special;
    let targets: Vec<(ObjId, Rect, u32, Color)> = d
        .selection
        .iter()
        .filter_map(|id| {
            let o = d.doc.find(*id)?;
            let Some(Special::Impact { frame, bounds, seed }) = &o.special else { return None };
            // the frame follows the effect where it was moved or sized
            let now = o.flat_bounds();
            let was = Rect::new(bounds[0], bounds[1], bounds[2], bounds[3]);
            let k = |a: f64, b: f64| if a > 1e-9 { b / a } else { 1.0 };
            let (sx, sy) = (k(was.width(), now.width()), k(was.height(), now.height()));
            let map = |x: f64, y: f64| Point::new(now.x0 + (x - was.x0) * sx, now.y0 + (y - was.y0) * sy);
            let f = outer.unwrap_or_else(|| Rect::from_points(map(frame[0], frame[1]), map(frame[2], frame[3])));
            let color = match &o.kind {
                ObjKind::Group(k) => k.first().and_then(|c| c.style.fill.main_color()),
                _ => None,
            }
            .unwrap_or(Color::BLACK);
            Some((*id, f, *seed, color))
        })
        .collect();
    if targets.is_empty() {
        return;
    }
    d.modify("Impact", |doc, _| {
        for (id, frame, seed, color) in targets {
            let kids = impact_objects(doc, impact_paths(t, frame, inner, seed), color);
            if let Some(o) = doc.find_mut(id) {
                o.kind = ObjKind::Group(kids);
                o.transform = Affine::IDENTITY;
                o.place_children();
            }
            let Some(b) = doc.find(id).map(|o| o.flat_bounds()) else { continue };
            if let Some(o) = doc.find_mut(id) {
                o.special = Some(Special::Impact { frame: [frame.x0, frame.y0, frame.x1, frame.y1], bounds: [b.x0, b.y0, b.x1, b.y1], seed });
            }
        }
    });
}

/// The property bar changed an Impact setting: the selected impact effects follow.
pub fn regen_impacts(app: &mut AnyVectorApp) {
    let t = app.settings.topts.clone();
    let (inner, outer) = (app.ts.impact_inner.clone(), app.ts.impact_outer);
    if let Some(d) = app.doc_mut() {
        regen_selected_impacts(d, &t, inner.as_ref(), outer);
    }
}

// ------------------------------------------------------------------------------ every frame

/// Work that runs every frame: LiveSketch strokes waiting for the timer, and picking a color
/// anywhere on the desktop with the Color Eyedropper.
pub fn tick(app: &mut AnyVectorApp, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    if !app.ts.ls_pending.is_empty() && app.ts.drag.is_none() {
        let wait = app.settings.topts.ls_timer.max(0.0);
        let left = wait - (now - app.ts.ls_last);
        if app.tool != ToolId::LiveSketch || left <= 0.0 {
            if let Some(ai) = app.active.filter(|a| *a < app.docs.len()) {
                let mut out = Out::default();
                let inp = Input { pos: Pos2::ZERO, hovered: false, pressed: false, released: false, down: false, double: false, secondary: false, secondary_down: false, secondary_released: false, mods: Default::default(), key_c: false, time: now, dt: 0.0 };
                let default_fill = app.default_fill;
                let tool = app.tool;
                let mut cx = Cx { ts: &mut app.ts, d: &mut app.docs[ai], s: &app.settings, tool, inp: &inp, out: &mut out, default_fill, raw: Point::ZERO };
                cx.commit_livesketch();
            } else {
                app.ts.ls_pending.clear();
            }
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left.max(0.01)));
        }
    }
    #[cfg(not(target_os = "linux"))]
    if app.ts.desktop_pick {
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
        if let Some(c) = desktop_click_color() {
            app.ts.desktop_pick = false;
            app.ts.eyedrop_color = Some(c);
            app.ts.eye_apply = true;
            app.flash(format!("Sampled color R{} G{} B{}", c.r, c.g, c.b));
        }
    }
    #[cfg(target_os = "linux")]
    linux_desktop_pick(app, ctx);
}

/// "Select from Desktop" on Linux (see `screen_pick`): X11 reads the pixel clicked outside
/// the window, Wayland asks the desktop's color picker. The Color Eyedropper dragged from the
/// drawing and let go outside the window samples the screen there too.
#[cfg(target_os = "linux")]
fn linux_desktop_pick(app: &mut AnyVectorApp, ctx: &egui::Context) {
    use crate::screen_pick::{self, Polled};
    let (rect, pos, down, released) = ctx.input(|i| (i.content_rect(), i.pointer.latest_pos(), i.pointer.primary_down(), i.pointer.primary_released()));
    // where a drag from the drawing (not from a ruler) was last seen: the pointer may be reported
    // gone in the frame it is let go
    let drag_id = egui::Id::unique("eyedropper_drag_at");
    let last = ctx.data(|d| d.get_temp::<Pos2>(drag_id));
    let dragging = down && app.ts.press.is_some() && app.ts.drag.is_none() && app.tool == ToolId::ColorEyedropper;
    let mut now = false;
    if dragging {
        if let Some(p) = pos {
            ctx.data_mut(|d| d.insert_temp(drag_id, p));
        }
    } else if last.is_some() {
        ctx.data_mut(|d| d.remove_temp::<Pos2>(drag_id));
        now = released && app.tool == ToolId::ColorEyedropper && pos.or(last).is_some_and(|p| !rect.contains(p));
        app.ts.desktop_pick |= now;
    }
    if !app.ts.desktop_pick {
        screen_pick::stop();
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(30));
    let inside = pos.is_some_and(|p| rect.contains(p));
    match screen_pick::poll(now, inside) {
        Polled::Waiting => {}
        Polled::Note(m) => app.flash(m),
        Polled::Color(c) => {
            app.ts.desktop_pick = false;
            app.ts.eyedrop_color = Some(c);
            app.ts.eye_apply = true;
            app.flash(format!("Sampled color R{} G{} B{}", c.r, c.g, c.b));
        }
        Polled::Cancelled => app.ts.desktop_pick = false,
        Polled::Message(m) => {
            app.ts.desktop_pick = false;
            app.dialogs.message_box = Some(("Color Eyedropper".into(), m));
        }
    }
}

/// The color of the screen pixel clicked (polled each frame; the click is taken when the
/// button goes down after having been up).
#[cfg(windows)]
fn desktop_click_color() -> Option<Color> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    static ARMED: AtomicBool = AtomicBool::new(false);
    let down = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000 != 0;
    if !down {
        ARMED.store(true, Ordering::Relaxed);
        return None;
    }
    if !ARMED.swap(false, Ordering::Relaxed) {
        return None;
    }
    let mut pt = POINT::default();
    unsafe {
        GetCursorPos(&mut pt).ok()?;
        let dc = GetDC(None);
        let c = GetPixel(dc, pt.x, pt.y);
        ReleaseDC(None, dc);
        let v = c.0;
        if v == u32::MAX {
            return None;
        }
        Some(Color::rgb((v & 0xff) as u8, ((v >> 8) & 0xff) as u8, ((v >> 16) & 0xff) as u8))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn desktop_click_color() -> Option<Color> {
    None
}

/// Elastic mode: unselected nodes follow with a falloff based on their distance to the dragged nodes.
fn elastic_move(np: &mut NodePath, refs: &[(usize, usize)], d: Vec2) {
    let sel_pts: Vec<Point> = refs.iter().filter_map(|r| np.node(*r).map(|n| n.p)).collect();
    let bb = np.bounds();
    let span = bb.width().max(bb.height()).max(1e-6);
    for (si, sp) in np.subpaths.iter_mut().enumerate() {
        for (ni, n) in sp.nodes.iter_mut().enumerate() {
            let w = if refs.contains(&(si, ni)) {
                1.0
            } else {
                let dmin = sel_pts.iter().map(|q| (n.p - *q).hypot()).fold(f64::MAX, f64::min);
                (1.0 - dmin / span).clamp(0.0, 1.0).powi(2)
            };
            let m = d * w;
            n.p += m;
            n.c_in += m;
            n.c_out += m;
        }
    }
}

/// Replace long segments near the brush with zigzags. Returns whether anything changed.
fn roughen(np: &mut NodePath, lp: Point, r: f64, strength: f64, freq: f64, bearing: Option<Vec2>) -> bool {
    // Frequency: more spikes for higher values
    let spacing = (r / (3.0 * freq)).max(0.5);
    let amp = r * 0.25 * strength;
    let mut changed = false;
    for sp in np.subpaths.iter_mut() {
        let n = sp.nodes.len();
        if n < 2 {
            continue;
        }
        let segs = if sp.closed { n } else { n - 1 };
        let mut out: Vec<Node> = vec![];
        for i in 0..n {
            let a = sp.nodes[i];
            out.push(a);
            if i >= segs {
                continue;
            }
            let b = sp.nodes[(i + 1) % n];
            let mid = a.p.midpoint(b.p);
            let len = (b.p - a.p).hypot();
            if (mid - lp).hypot() > r || len < spacing * 2.0 {
                continue;
            }
            let c = CubicBez::new(a.p, if a.line_out { a.p } else { a.c_out }, if a.line_out { b.p } else { b.c_in }, b.p);
            let k = (len / spacing).floor() as usize;
            out.last_mut().unwrap().line_out = true;
            out.last_mut().unwrap().c_out = a.p;
            for j in 1..k {
                let t = j as f64 / k as f64;
                let q = c.eval(t);
                let q2 = c.eval((t + 0.01).min(1.0));
                let tan = (q2 - q).normalize();
                // Spike direction: fixed bearing, or across the curve
                let normal = bearing.map(|b| b.normalize()).unwrap_or(Vec2::new(-tan.y, tan.x));
                let sign = if j % 2 == 0 { 1.0 } else { -1.0 };
                out.push(Node::corner(q + normal * amp * sign));
            }
            changed = true;
        }
        if changed {
            for n in out.iter_mut() {
                if n.c_out == n.p {
                    n.line_out = true;
                }
            }
            sp.nodes = out;
        }
    }
    changed
}

/// Pseudo-pressure from drawing speed (slow = heavy) for the Pressure media.
fn speed_pressure(points: &[Point], times: &[f64]) -> Vec<f32> {
    if points.len() < 2 || times.len() != points.len() {
        return vec![1.0; points.len().max(2)];
    }
    let mut v: Vec<f64> = vec![];
    for i in 1..points.len() {
        let dt = (times[i] - times[i - 1]).max(1e-3);
        v.push((points[i] - points[i - 1]).hypot() / dt);
    }
    let vmax = v.iter().copied().fold(1e-6, f64::max);
    let mut out: Vec<f32> = vec![];
    let mut s = 1.0;
    for x in v {
        let target = 1.0 - (x / vmax) * 0.75;
        s = s * 0.7 + target * 0.3;
        out.push(s as f32);
    }
    out.insert(0, out[0]);
    out
}

/// Smart Drawing: turn a rough stroke into a basic shape when it looks like one.
fn recognize_shape(ts: &ToolState, points: &[Point], closed: bool, tol: f64, id: ObjId) -> Option<Object> {
    let bb = points.iter().fold(Rect::from_points(points[0], points[0]), |r, q| r.union_pt(*q));
    if bb.width() < tol * 2.0 && bb.height() < tol * 2.0 {
        return None;
    }
    let style = ts.new_style();
    let simplified = rdp(points, tol * 1.8);
    if !closed {
        if simplified.len() == 2 {
            let mut st = style;
            st.fill = Fill::None;
            return Some(Object::new(id, ObjKind::Path(polyline(&[points[0], *points.last().unwrap()], false)), Affine::IDENTITY, st));
        }
        return None;
    }
    // ellipse fit error
    let c = bb.center();
    let (rx, ry) = (bb.width() / 2.0, bb.height() / 2.0);
    let ell_err = points.iter().map(|p| (((p.x - c.x) / rx).powi(2) + ((p.y - c.y) / ry).powi(2)).sqrt() - 1.0).map(|e| e.abs()).sum::<f64>() / points.len() as f64;
    // corners of the closed polygon (drop the duplicated end point)
    let mut corners = simplified.clone();
    if corners.len() > 2 && (corners[0] - *corners.last().unwrap()).hypot() < tol * 3.0 {
        corners.pop();
    }
    let n = corners.len();
    if (3..=4).contains(&n) && ell_err > 0.08 {
        if n == 4 {
            // axis-aligned rectangle?
            let rect_err = corners.iter().map(|p| (p.x - bb.x0).abs().min((p.x - bb.x1).abs()) + (p.y - bb.y0).abs().min((p.y - bb.y1).abs())).sum::<f64>() / 4.0;
            if rect_err < tol * 3.0 {
                return Some(Object::new(id, ObjKind::Rect(RectShape { w: bb.width(), h: bb.height(), radii: [0.0; 4], corner: CornerType::Round }), Affine::translate((bb.x0, bb.y0)), style));
            }
        }
        return Some(Object::new(id, ObjKind::Path(polyline(&corners, true)), Affine::IDENTITY, style));
    }
    if ell_err < 0.15 {
        return Some(Object::new(
            id,
            ObjKind::Ellipse(EllipseShape { w: bb.width(), h: bb.height(), kind: EllipseKind::Ellipse, start: 90.0, end: 90.0, clockwise: false }),
            Affine::translate((bb.x0, bb.y0)),
            style,
        ));
    }
    if (5..=8).contains(&n) {
        return Some(Object::new(id, ObjKind::Path(polyline(&corners, true)), Affine::IDENTITY, style));
    }
    None
}

fn rdp(points: &[Point], eps: f64) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let (a, b) = (points[0], *points.last().unwrap());
    let mut idx = 0;
    let mut dmax = 0.0;
    for (i, p) in points.iter().enumerate().skip(1).take(points.len() - 2) {
        let d = geom::dist_point_segment(*p, a, b);
        if d > dmax {
            dmax = d;
            idx = i;
        }
    }
    if dmax > eps {
        let mut left = rdp(&points[..=idx], eps);
        let right = rdp(&points[idx..], eps);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![a, b]
    }
}

/// Render one pixel of the page to sample its color. Where the plain CMYK color of an object shows
/// there, it is that color with its inks: their RGB looks different on screen (#181).
fn sample_color(ts: &mut ToolState, d: &DocView, p: Point) -> Color {
    let Some(mut pm) = tiny_skia::Pixmap::new(1, 1) else { return Color::WHITE };
    let view = Affine::translate((0.5 - p.x, 0.5 - p.y));
    let opts = vector_render::RenderOptions { desktop: Color::WHITE, ..Default::default() };
    let _screen = vector_core::cms::on_screen();
    ts.renderer.render_page(&d.doc, d.page, view, &mut pm, &opts);
    let Some(px) = pm.pixel(0, 0).map(|c| c.demultiply()) else { return Color::WHITE };
    let seen = Color::rgb(px.red(), px.green(), px.blue());
    let mut own = None;
    for (_, _, layer) in d.doc.layers_on_page(d.page) {
        for o in layer.objects.iter().filter(|o| layer.visible && o.visible) {
            o.walk(&mut |x| {
                if !x.visual_bounds().contains(p) {
                    return;
                }
                let fill = if let Fill::Solid(c) = &x.style.fill { Some(*c) } else { None };
                for c in [fill, x.style.outline.color].into_iter().flatten().filter(|c| c.is_cmyk()) {
                    if vector_core::cms::display(c) == seen {
                        own = Some(c);
                    }
                }
            });
        }
    }
    own.unwrap_or(seen)
}

/// Snap a document point to grid, guides, page and object points. Returns the label of the snap.
/// The anchor points of the objects near `p`: bounding box corners, midpoints and centers.
fn anchors_near(d: &DocView, p: Point, reach: f64, exclude: &[ObjId], groups: bool) -> Vec<(kurbo::Rect, Point)> {
    let mut out = vec![];
    for l in d.page_ref().layers.iter().filter(|l| l.visible) {
        for o in &l.objects {
            if exclude.contains(&o.id) || !o.visible {
                continue;
            }
            let b = d.doc.bounds_of(o);
            if !b.inflate(reach, reach).contains(p) {
                continue;
            }
            out.push((b, b.center()));
            // Live Guides ▸ Individual objects in a group
            if groups {
                if let ObjKind::Group(children) = &o.kind {
                    for c in children {
                        let cb = d.doc.bounds_of(c);
                        out.push((cb, cb.center()));
                    }
                }
            }
            if out.len() > 500 {
                return out;
            }
        }
    }
    out
}

/// Snap a point, also returning the alignment or dynamic guide lines it snapped to. `own` is a
/// place on an object that only the tool in use knows.
pub fn snap_point_ex(d: &DocView, s: &Settings, p: Point, exclude: &[ObjId], own: Option<(Point, &'static str)>) -> (Point, Option<&'static str>, Vec<(Point, Point, u8)>) {
    let ds = &d.doc.settings;
    if ds.snap_off {
        return (p, None, vec![]);
    }
    let r = d.doc_len(s.snap_radius.max(2.0) as f32);
    let mut best: Option<(f64, Point, &'static str)> = None;
    // Options ▸ Snap to Objects ▸ Modes
    let on = |label: &str| match label {
        "Node" => s.snap_modes[0],
        "Midpoint" => s.snap_modes[2],
        "Center" => s.snap_modes[7],
        _ => true,
    };
    let mut consider = |q: Point, label: &'static str| {
        if !on(label) {
            return;
        }
        let dist = (q - p).hypot();
        if dist <= r && best.map_or(true, |b| dist < b.0) {
            best = Some((dist, q, label));
        }
    };
    // View ▸ Snap To ▸ Symmetry Lines: on while a symmetry is edited
    if let Some(q) = crate::dialogs::symmetry::snap_symmetry(d, p, r) {
        consider(q, if d.symmetry_edit.is_some() { "Symmetry line" } else { "Perspective line" });
    }
    if let Some((q, label)) = own {
        consider(q, label);
    }
    let page = d.page_ref();
    if ds.snap_to_objects && s.snap_to_objects {
        let mut budget = 4000usize;
        for l in &page.layers {
            if !l.visible {
                continue;
            }
            for o in &l.objects {
                if exclude.contains(&o.id) || !o.visible {
                    continue;
                }
                let b = d.doc.bounds_of(o);
                if !b.inflate(r, r).contains(p) {
                    continue;
                }
                // by its frame, and with a contour by the object itself too
                let own = d.doc.own_bounds(o);
                for b in std::iter::once(b).chain((own != b).then_some(own)) {
                    for q in [Point::new(b.x0, b.y0), Point::new(b.x1, b.y0), Point::new(b.x1, b.y1), Point::new(b.x0, b.y1)] {
                        consider(q, "Corner");
                    }
                    consider(b.center(), "Center");
                    for q in [Point::new(b.center().x, b.y0), Point::new(b.x1, b.center().y), Point::new(b.center().x, b.y1), Point::new(b.x0, b.center().y)] {
                        consider(q, "Midpoint");
                    }
                }
                if let ObjKind::Path(np) = &o.kind {
                    for sp in &np.subpaths {
                        for n in &sp.nodes {
                            if budget == 0 {
                                break;
                            }
                            budget -= 1;
                            consider(o.drawn_point(n.p), "Node");
                        }
                    }
                }
            }
        }
    }
    if ds.snap_to_page || s.snap_to_page {
        let b = page.rect();
        for q in [Point::new(b.x0, b.y0), Point::new(b.x1, b.y0), Point::new(b.x1, b.y1), Point::new(b.x0, b.y1)] {
            consider(q, "Page corner");
        }
        consider(b.center(), "Page center");
        for q in [Point::new(b.center().x, b.y0), Point::new(b.x1, b.center().y), Point::new(b.center().x, b.y1), Point::new(b.x0, b.center().y)] {
            consider(q, "Page edge");
        }
    }
    if let Some((_, q, l)) = best {
        return (q, Some(l), vec![]);
    }
    let mut q = p;
    let mut label = None;
    let mut lines = vec![];
    // the coordinates a guideline settled: the grid has no say in them
    let mut settled = [false; 2];
    if ds.snap_to_guides && ds.show_guides {
        if let Some((g, by)) = crate::guides::snap(d, p, r) {
            (q, settled) = (g, by);
            label = Some("Guideline");
        }
    }
    if ds.snap_to_grid {
        let (gx, gy) = (ds.grid_spacing.x.max(1e-3), ds.grid_spacing.y.max(1e-3));
        let o = ds.ruler_origin;
        let sx = ((p.x - o.x) / gx).round() * gx + o.x;
        let sy = ((p.y - o.y) / gy).round() * gy + o.y;
        if (sx - p.x).abs() <= r && !settled[0] {
            q.x = sx;
            label = label.or(Some("Grid"));
        }
        if (sy - p.y).abs() <= r && !settled[1] {
            q.y = sy;
            label = label.or(Some("Grid"));
        }
    }
    // View ▸ Snap To ▸ Baseline Grid: the lines from the top of the page
    if ds.snap_to_baseline && label.is_none() {
        let pr = page.rect();
        let sp = ds.baseline_spacing.max(0.1);
        let sy = ((p.y - pr.y0) / sp).round() * sp + pr.y0;
        if (sy - p.y).abs() <= r {
            q.y = sy;
            label = Some("Baseline grid");
        }
    }
    let reach = d.doc_len(400.0);
    // View ▸ Dynamic Guides: lines at the angles checked in the Live Guides docker through the snap
    // points of nearby objects, and along the end segments of open curves (Extend along segment)
    if s.dynamic_guides && label.is_none() {
        let angles: Vec<f64> = s.dyn_angles.iter().filter(|a| a.1).map(|a| a.0).collect();
        let mut rays: Vec<(Point, kurbo::Vec2)> = vec![];
        for (b, c) in anchors_near(d, p, reach, exclude, false) {
            for a in [c, Point::new(b.x0, b.y0), Point::new(b.x1, b.y0), Point::new(b.x1, b.y1), Point::new(b.x0, b.y1)] {
                for deg in &angles {
                    rays.push((a, kurbo::Vec2::new(deg.to_radians().cos(), -deg.to_radians().sin())));
                }
            }
        }
        if s.dyn_extend_segment {
            for l in d.page_ref().layers.iter().filter(|l| l.visible) {
                for o in l.objects.iter().filter(|o| o.visible && !exclude.contains(&o.id)) {
                    let ObjKind::Path(np) = &o.kind else { continue };
                    for sp in np.subpaths.iter().filter(|sp| !sp.closed && sp.nodes.len() > 1) {
                        let n = sp.nodes.len();
                        for (end, prev) in [(n - 1, n - 2), (0, 1)] {
                            let a = o.drawn_point(sp.nodes[end].p);
                            let v = a - o.drawn_point(sp.nodes[prev].p);
                            if v.hypot() > 1e-9 && (a - p).hypot() <= reach {
                                rays.push((a, v / v.hypot()));
                            }
                        }
                    }
                }
            }
        }
        let mut found: Option<(f64, Point, Point)> = None;
        for (a, dir) in rays {
            let mut t = (p - a).dot(dir);
            if s.dyn_ticks {
                let step = s.dyn_tick_spacing.max(0.01);
                t = (t / step).round() * step;
            }
            let foot = a + dir * t;
            let dist = (p - foot).hypot();
            if dist <= r * if s.dyn_ticks { 1.5 } else { 1.0 } && (foot - a).hypot() > r && found.map_or(true, |f| dist < f.0) {
                found = Some((dist, foot, a));
            }
        }
        if let Some((_, f, a)) = found {
            q = f;
            label = Some("Dynamic guide");
            let ext = (f - a) * (d.doc_len(40.0) / (f - a).hypot().max(1e-9));
            lines.push((a, f + ext, 2));
        }
    }
    // View ▸ Alignment Guides: line up with the edges and centers of nearby objects and the page
    if s.live_guides && label.is_none() {
        // (position, anchor, 0 alignment / 1 margin)
        let mut xs: Vec<(f64, Point, u8)> = vec![];
        let mut ys: Vec<(f64, Point, u8)> = vec![];
        let margins = s.guide_margins;
        let (mx, my) = (s.guide_margin[0], s.guide_margin[1]);
        let (modex, modey) = (s.guide_margin_mode[0], s.guide_margin_mode[1]);
        let mut add = |b: kurbo::Rect, edges: bool, centers: bool, margin: bool| {
            let c = b.center();
            if edges {
                xs.extend([(b.x0, Point::new(b.x0, c.y), 0), (b.x1, Point::new(b.x1, c.y), 0)]);
                ys.extend([(b.y0, Point::new(c.x, b.y0), 0), (b.y1, Point::new(c.x, b.y1), 0)]);
            }
            if centers {
                xs.push((c.x, c, 0));
                ys.push((c.y, c, 0));
            }
            // Margins: Offset (outside), Inset (inside), Offset and inset, No margin
            if margin {
                for (mode, m, horizontal) in [(modex, mx, true), (modey, my, false)] {
                    let sides: &[f64] = match mode {
                        0 => &[1.0],
                        1 => &[-1.0],
                        2 => &[1.0, -1.0],
                        _ => &[],
                    };
                    for k in sides {
                        if horizontal {
                            xs.extend([(b.x0 - k * m, Point::new(b.x0, c.y), 1), (b.x1 + k * m, Point::new(b.x1, c.y), 1)]);
                        } else {
                            ys.extend([(b.y0 - k * m, Point::new(c.x, b.y0), 1), (b.y1 + k * m, Point::new(c.x, b.y1), 1)]);
                        }
                    }
                }
            }
        };
        for (b, _) in anchors_near(d, p, reach, exclude, s.live_guides_groups) {
            add(b, s.live_guides_edges, s.live_guides_centers, margins);
        }
        if s.live_guides_page {
            add(page.rect(), true, true, false);
        }
        let near = |v: f64, list: &[(f64, Point, u8)]| list.iter().filter(|(x, _, _)| (x - v).abs() <= r).min_by(|a, b| (a.0 - v).abs().total_cmp(&(b.0 - v).abs()).then(a.2.cmp(&b.2))).copied();
        let bx = near(p.x, &xs);
        let by = near(p.y, &ys);
        if let Some((x, _, _)) = bx {
            q.x = x;
        }
        if let Some((y, _, _)) = by {
            q.y = y;
        }
        for (a, k, horizontal) in [bx.map(|(_, a, k)| (a, k, true)), by.map(|(_, a, k)| (a, k, false))].into_iter().flatten() {
            // a margin line runs at the margin, from the level of the anchor
            let from = match (k, horizontal) {
                (1, true) => Point::new(q.x, a.y),
                (1, false) => Point::new(a.x, q.y),
                _ => a,
            };
            lines.push((from, Point::new(q.x, q.y), k));
            label = Some(if k == 1 { "Margin guide" } else { "Alignment guide" });
        }
    }
    // View ▸ Snap To ▸ Pixels (Pixels view): whole document pixels
    if ds.snap_to_pixels && d.view_mode == crate::docview::ViewMode::Pixels && label.is_none() {
        let px = 72.0 / ds.dpi.max(1.0);
        q = Point::new((q.x / px).round() * px, (q.y / px).round() * px);
    }
    (q, label, lines)
}

// ------------------------------------------------------------------------------------------
// Text editing keys
// ------------------------------------------------------------------------------------------

/// Keyboard input for the text being edited (or typed at a pending text position).
pub fn handle_text_keys(app: &mut AnyVectorApp, ctx: &egui::Context) {
    let Some(ai) = app.active else { return };
    if app.dialogs.any_modal_open() || ctx.egui_wants_keyboard_input() {
        return;
    }
    let editing = app.docs.get(ai).map(|d| d.text_edit.is_some()).unwrap_or(false);
    if !editing && app.ts.pending_text.is_none() {
        return;
    }
    let events: Vec<egui::Event> = ctx.input(|i| i.events.clone());
    let now = app.time();
    for ev in events {
        // an input method composing (#147): its events, and the keys it takes
        if let egui::Event::Ime(e) = &ev {
            match super::ime::event(app, e, now) {
                Some(super::ime::Action::Insert(s)) => type_text(app, &s, now),
                Some(super::ime::Action::Delete { before, after }) => {
                    delete_around(app, before, after, now);
                    super::ime::retarget(app);
                }
                None => {}
            }
            continue;
        }
        if super::ime::swallows(app, &ev, now) {
            continue;
        }
        match ev {
            egui::Event::Text(t) | egui::Event::Paste(t) => {
                let t = t.replace("\r\n", "\n");
                if !t.is_empty() {
                    type_text(app, &t, now);
                }
            }
            egui::Event::Copy | egui::Event::Cut => {
                let cut = matches!(ev, egui::Event::Cut);
                if let Some(s) = selected_text(app) {
                    ctx.copy_text(s);
                    if cut {
                        delete_selection_or(app, 0, now);
                    }
                }
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } => {
                use egui::Key;
                match key {
                    Key::Escape => {
                        let ts = &mut app.ts;
                        if let Some(d) = app.docs.get_mut(ai) {
                            let obj = d.text_edit.as_ref().map(|t| t.obj);
                            super::finish(ts, d, &app.settings);
                            if let Some(o) = obj {
                                if d.doc.find(o).is_some() {
                                    d.selection = vec![o];
                                }
                            }
                        }
                        ts.pending_text = None;
                    }
                    Key::Enter => type_text(app, "\n", now),
                    Key::Tab => type_text(app, "\t", now),
                    Key::Backspace => delete_selection_or(app, -1, now),
                    Key::Delete => delete_selection_or(app, 1, now),
                    Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End => move_caret(app, key, modifiers),
                    Key::A if modifiers.command => {
                        if let Some(d) = app.docs.get_mut(ai) {
                            let n = d.text_edit.as_ref().and_then(|te| d.doc.find(te.obj)).and_then(|o| if let ObjKind::Text(t) = &o.kind { Some(t.char_count()) } else { None });
                            if let (Some(n), Some(te)) = (n, d.text_edit.as_mut()) {
                                te.anchor = 0;
                                te.caret = n;
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// The Table tool has one cell of the selected table chosen: typing goes into that cell.
pub fn table_typing(app: &AnyVectorApp) -> bool {
    if !matches!(app.tool, ToolId::Table | ToolId::Text) {
        return false;
    }
    let Some((r, c)) = app.ts.table_cell else { return false };
    if app.ts.table_cell_to.is_some_and(|x| x != (r, c)) {
        return false;
    }
    app.doc().is_some_and(|d| {
        d.text_edit.is_none()
            && matches!(d.selection.as_slice(), [id] if d.doc.find(*id).is_some_and(|o| matches!(&o.kind, ObjKind::Table(t) if r < t.rows && c < t.cols)))
    })
}

/// Typing into the chosen table cell: text goes to the end of the cell (with QuickCorrect), Backspace
/// takes the last character back, Tab moves to the next cell and Shift+Tab to the one before.
pub fn handle_table_keys(app: &mut AnyVectorApp, ctx: &egui::Context) {
    if !table_typing(app) || app.dialogs.any_modal_open() || ctx.egui_wants_keyboard_input() {
        return;
    }
    let Some((r, c)) = app.ts.table_cell else { return };
    let Some(d) = app.doc() else { return };
    let id = d.selection[0];
    let Some(ObjKind::Table(t)) = d.doc.find(id).map(|o| &o.kind) else { return };
    let anchors = t.anchors();
    let events: Vec<egui::Event> = ctx.input(|i| i.events.clone());
    let now = app.time();
    let mut cell = (r, c);
    for ev in events {
        // characters taken back from the end of the cell, and the text typed
        let (back, typed) = match &ev {
            // an input method composing (#147): typing goes to the end of the cell
            egui::Event::Ime(e) => match super::ime::event(app, e, now) {
                Some(super::ime::Action::Insert(s)) => (0, s),
                Some(super::ime::Action::Delete { before, .. }) => (before, String::new()),
                None => continue,
            },
            _ if super::ime::swallows(app, &ev, now) => continue,
            egui::Event::Text(s) | egui::Event::Paste(s) => (0, s.replace("\r\n", "\n")),
            egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. } if !modifiers.ctrl => (0, "\n".to_string()),
            egui::Event::Key { key: egui::Key::Backspace, pressed: true, .. } => (1, String::new()),
            egui::Event::Key { key: egui::Key::Tab, pressed: true, .. } if !app.settings.table_tab_moves => (0, "\t".to_string()),
            egui::Event::Key { key: egui::Key::Tab, pressed: true, modifiers, .. } => {
                let i = anchors.iter().position(|a| *a == cell).unwrap_or(0);
                let n = anchors.len().max(1);
                cell = anchors[if modifiers.shift { (i + n - 1) % n } else { (i + 1) % n }];
                app.ts.table_cell = Some(cell);
                app.ts.table_cell_to = None;
                continue;
            }
            egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } => {
                app.ts.table_cell = None;
                app.ts.table_cell_to = None;
                return;
            }
            _ => continue,
        };
        if back == 0 && typed.is_empty() {
            continue;
        }
        let last = app.ts.text_last_edit;
        app.ts.text_last_edit = now;
        let settings = app.settings.clone();
        let Some(d) = app.doc_mut() else { return };
        if now - last > 1.0 || typed == "\n" {
            d.checkpoint("Edit Table Text");
        }
        if let Some(ObjKind::Table(t)) = d.doc.find_mut(id).map(|o| &mut o.kind) {
            let text = &mut t.cell_mut(cell.0, cell.1).text;
            let mut chars: Vec<char> = text.chars().collect();
            if back > 0 {
                chars.truncate(chars.len().saturating_sub(back));
            } else {
                let (k, s) = crate::dialogs::text::quick_correct(&settings, &chars, &typed);
                chars.truncate(chars.len() - k.min(chars.len()));
                chars.extend(s.chars());
            }
            *text = chars.into_iter().collect();
            if t.auto_resize {
                t.fit_rows();
            }
        }
        d.doc.update_dimensions();
        d.history.touch();
        super::ime::retarget(app);
    }
}

fn selected_text(app: &AnyVectorApp) -> Option<String> {
    let d = app.doc()?;
    let te = d.text_edit.as_ref()?;
    let ObjKind::Text(t) = &d.doc.find(te.obj)?.kind else { return None };
    let (a, b) = (te.caret.min(te.anchor), te.caret.max(te.anchor));
    if a == b {
        return None;
    }
    Some(t.content.chars().skip(a).take(b - a).collect())
}

/// The text object typing `s` at a pending text position (`p`, paragraph `frame`) creates,
/// with the Text tool's character and paragraph settings.
pub(super) fn new_text_object(ts: &ToolState, id: ObjId, p: Point, frame: Option<Rect>, s: &str) -> Object {
    let fmt = ts.text_format.clone();
    let mut t = match frame {
        Some(r) => TextObj::paragraph(s, r.width(), r.height(), fmt),
        None => TextObj::artistic(s, fmt),
    };
    t.align = ts.text_align;
    crate::dialogs::text::apply_defaults(&mut t, &ts.text_para);
    let mut style = Style::text_default();
    if let Some(f) = ts.new_fill {
        style.fill = Fill::Solid(f);
    }
    Object::new(id, ObjKind::Text(t), Affine::translate(p.to_vec2()), style)
}

/// Insert typed text: creates the text object for a pending position, coalesces undo steps.
fn type_text(app: &mut AnyVectorApp, s: &str, now: f64) {
    let Some(ai) = app.active else { return };
    let ts = &mut app.ts;
    let d = &mut app.docs[ai];
    if let Some((p, frame)) = ts.pending_text.take() {
        let id = d.doc.new_id();
        let o = new_text_object(ts, id, p, frame, s);
        d.add_objects("Create Text", vec![o]);
        let n = s.chars().count();
        d.text_edit = Some(crate::docview::TextEdit { obj: id, caret: n, anchor: n, blink: now });
        ts.text_last_edit = now;
        return;
    }
    let Some(te) = d.text_edit.clone() else { return };
    if now - ts.text_last_edit > 1.0 || s == "\n" {
        d.checkpoint("Edit Text");
    }
    ts.text_last_edit = now;
    let (a, b) = (te.caret.min(te.anchor), te.caret.max(te.anchor));
    // QuickCorrect and custom optional hyphens as you type
    let before: Vec<char> = match d.doc.find(te.obj).map(|o| &o.kind) {
        Some(ObjKind::Text(t)) => t.content.chars().take(a).collect(),
        _ => vec![],
    };
    let (back, s) = crate::dialogs::text::quick_correct(&app.settings, &before, s);
    let a = a - back.min(a);
    crate::dialogs::text::edit_chain(&mut d.doc, te.obj, a, b, &s);
    d.history.touch();
    let n = s.chars().count();
    if let Some(te) = d.text_edit.as_mut() {
        te.caret = a + n;
        te.anchor = te.caret;
        te.blink = now;
    }
}

/// Delete the selection, or one character before (-1) / after (1) the caret.
fn delete_selection_or(app: &mut AnyVectorApp, dir: i32, now: f64) {
    let Some(ai) = app.active else { return };
    let ts = &mut app.ts;
    let d = &mut app.docs[ai];
    let Some(te) = d.text_edit.clone() else { return };
    let len = match d.doc.find(te.obj).map(|o| &o.kind) {
        Some(ObjKind::Text(t)) => t.char_count(),
        _ => return,
    };
    let (mut a, mut b) = (te.caret.min(te.anchor), te.caret.max(te.anchor));
    if a == b {
        match dir {
            -1 if a > 0 => a -= 1,
            1 if b < len => b += 1,
            _ => return,
        }
    }
    if now - ts.text_last_edit > 1.0 {
        d.checkpoint("Delete Text");
    }
    ts.text_last_edit = now;
    crate::dialogs::text::edit_chain(&mut d.doc, te.obj, a, b, "");
    d.history.touch();
    if let Some(te) = d.text_edit.as_mut() {
        te.caret = a;
        te.anchor = a;
        te.blink = now;
    }
}

/// An input method deleting characters around the caret (`before` it and `after` the
/// selection), counted in characters.
fn delete_around(app: &mut AnyVectorApp, before: usize, after: usize, now: f64) {
    let Some(ai) = app.active else { return };
    let ts = &mut app.ts;
    let d = &mut app.docs[ai];
    let Some(te) = d.text_edit.clone() else { return };
    let len = match d.doc.find(te.obj).map(|o| &o.kind) {
        Some(ObjKind::Text(t)) => t.char_count(),
        _ => return,
    };
    let (a, b) = (te.caret.min(te.anchor).min(len), te.caret.max(te.anchor).min(len));
    let (a0, b1) = (a.saturating_sub(before), (b + after).min(len));
    if a0 == a && b1 == b {
        return;
    }
    if now - ts.text_last_edit > 1.0 {
        d.checkpoint("Delete Text");
    }
    ts.text_last_edit = now;
    // after the selection first, so the characters before it keep their places
    if b1 > b {
        crate::dialogs::text::edit_chain(&mut d.doc, te.obj, b, b1, "");
    }
    if a > a0 {
        crate::dialogs::text::edit_chain(&mut d.doc, te.obj, a0, a, "");
    }
    d.history.touch();
    if let Some(te) = d.text_edit.as_mut() {
        let k = a - a0;
        te.caret -= k.min(te.caret);
        te.anchor -= k.min(te.anchor);
        te.blink = now;
    }
}

fn move_caret(app: &mut AnyVectorApp, key: egui::Key, mods: egui::Modifiers) {
    use egui::Key;
    let now = app.time();
    let Some(d) = app.doc_mut() else { return };
    let Some(te) = d.text_edit.clone() else { return };
    let Some(ObjKind::Text(t)) = d.doc.find(te.obj).map(|o| &o.kind) else { return };
    let lay = vector_core::text::layout(t);
    let n = t.char_count();
    let chars: Vec<char> = t.content.chars().collect();
    let caret = te.caret.min(n);
    let line_of = |i: usize| lay.carets.get(i).map(|c| c.2).unwrap_or(0);
    let mut c = caret;
    match key {
        Key::ArrowLeft => {
            if mods.command {
                while c > 0 && chars[c - 1].is_whitespace() {
                    c -= 1;
                }
                while c > 0 && !chars[c - 1].is_whitespace() {
                    c -= 1;
                }
            } else if !mods.shift && te.anchor != te.caret {
                c = te.caret.min(te.anchor);
            } else {
                c = c.saturating_sub(1);
            }
        }
        Key::ArrowRight => {
            if mods.command {
                while c < n && !chars[c].is_whitespace() {
                    c += 1;
                }
                while c < n && chars[c].is_whitespace() {
                    c += 1;
                }
            } else if !mods.shift && te.anchor != te.caret {
                c = te.caret.max(te.anchor);
            } else {
                c = (c + 1).min(n);
            }
        }
        Key::Home => {
            let l = line_of(caret);
            while c > 0 && line_of(c - 1) == l && chars.get(c - 1) != Some(&'\n') {
                c -= 1;
            }
        }
        Key::End => {
            let l = line_of(caret);
            while c < n && line_of(c + 1) == l && chars.get(c) != Some(&'\n') {
                c += 1;
            }
        }
        Key::ArrowUp | Key::ArrowDown => {
            let l = line_of(caret) as i64;
            let target = if key == Key::ArrowUp { l - 1 } else { l + 1 };
            let x = lay.carets.get(caret).map(|c| c.0).unwrap_or(0.0);
            if target >= 0 {
                let best = lay.carets.iter().enumerate().filter(|(_, cc)| cc.2 as i64 == target).min_by(|a, b| (a.1 .0 - x).abs().total_cmp(&(b.1 .0 - x).abs()));
                if let Some((i, _)) = best {
                    c = i;
                }
            } else {
                c = 0;
            }
        }
        _ => {}
    }
    if let Some(te) = d.text_edit.as_mut() {
        te.caret = c;
        if !mods.shift {
            te.anchor = c;
        }
        te.blink = now;
    }
}

/// Whether the text tool is about to place text (used by the overlay to draw the insertion caret).
#[allow(dead_code)]
pub fn text_kind_is_paragraph(t: &TextObj) -> bool {
    matches!(t.kind, TextKind::Paragraph { .. })
}

#[cfg(test)]
mod batch5_tests {
    use super::*;
    use crate::settings::ToolOpts;

    #[test]
    fn impact_radial_and_parallel() {
        let frame = Rect::new(0.0, 0.0, 200.0, 100.0);
        let t = ToolOpts { impact_width: [2.0, 2.0], impact_spacing: [10.0, 10.0], ..Default::default() };
        let radial = impact_paths(&t, frame, None, 7);
        assert!(radial.len() > 10, "{} radial lines", radial.len());
        // lines reach the frame and keep clear of the middle
        for bp in &radial {
            let b = bp.bounding_box();
            assert!(b.x0 >= -2.0 && b.y0 >= -2.0 && b.x1 <= 202.0 && b.y1 <= 102.0);
            assert!(!b.contains(frame.center()) || b.width() > 150.0 || b.height() > 80.0);
        }
        let par = ToolOpts { impact_parallel: true, ..t.clone() };
        let lines = impact_paths(&par, frame, None, 7);
        // horizontal lines 10 pt apart plus their 2 pt width: about 100 / 12
        assert!((7..=10).contains(&lines.len()), "{} parallel lines", lines.len());
        // an inner boundary leaves a gap: lines through it are cut in two
        let mut hole = BezPath::new();
        hole.extend(Rect::new(80.0, 0.0, 120.0, 100.0).to_path(0.1));
        let cut = impact_paths(&par, frame, Some(&hole), 7);
        assert_eq!(cut.len(), lines.len() * 2);
    }

    #[test]
    fn free_transform_modes() {
        let bb = Rect::new(0.0, 0.0, 100.0, 50.0);
        let c = Point::new(10.0, 10.0);
        let m = egui::Modifiers::NONE;
        // rotate by the angle of the drag line
        let r = free_affine(0, c, Point::new(10.0, 60.0), bb, m, 15.0);
        let p = r * Point::new(20.0, 10.0);
        assert!((p - Point::new(10.0, 20.0)).hypot() < 1e-9, "{p:?}");
        // reflect across a horizontal line through the point clicked
        let f = free_affine(1, c, Point::new(60.0, 10.0), bb, m, 15.0);
        assert!(((f * Point::new(30.0, 30.0)) - Point::new(30.0, -10.0)).hypot() < 1e-9);
        // scale: dragging one width to the right doubles the width
        let s = free_affine(2, c, Point::new(110.0, 10.0), bb, m, 15.0);
        assert!(((s * Point::new(20.0, 10.0)) - Point::new(30.0, 10.0)).hypot() < 1e-9);
    }

    #[test]
    fn envelope_takes_the_shape_of_an_ellipse() {
        let e = kurbo::Ellipse::new((50.0, 50.0), (50.0, 50.0), 0.0).to_path(0.01);
        let h = envelope_from_shape(&e).unwrap();
        // the side middles touch the box; the corners come in to the circle
        assert!(h[1].hypot() < 0.01 && h[3].hypot() < 0.01);
        let k = 0.5 - 0.5 / std::f64::consts::SQRT_2;
        assert!((h[0] - Vec2::new(k, k)).hypot() < 0.01, "{:?}", h[0]);
    }

    #[test]
    fn outline_parameter_along_a_line() {
        let mut bp = BezPath::new();
        bp.move_to((0.0, 0.0));
        bp.line_to((100.0, 0.0));
        let (t, q, n, d) = outline_param(&bp, Point::new(25.0, 5.0)).unwrap();
        assert!((t - 0.25).abs() < 1e-9 && (q - Point::new(25.0, 0.0)).hypot() < 1e-9 && (d - 5.0).abs() < 1e-9);
        assert!((n - Vec2::new(0.0, 1.0)).hypot() < 1e-9);
        let (p, _) = outline_point(&bp, 0.75).unwrap();
        assert!((p - Point::new(75.0, 0.0)).hypot() < 1e-9);
    }
}
