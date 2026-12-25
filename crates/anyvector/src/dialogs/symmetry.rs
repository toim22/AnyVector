//! Object ▸ Symmetry (live mirror copies), Object ▸ Perspective (drawing on the planes of a
//! perspective field) and Object ▸ Insert ▸ Object (linked and embedded files).

use crate::app::AnyVectorApp;
use crate::docview::DocView;
use egui::{Color32, Context, Painter, Pos2, Stroke};
use kurbo::{Affine, Point, Rect, Vec2};
use std::path::{Path, PathBuf};
use vector_core::codes::Special;
use vector_core::path::{polyline, NodePath};
use vector_core::{geom, Color, Document, Fill, ObjId, ObjKind, Object, Outline, Style};

const LINE: Color32 = Color32::from_rgb(0x1e, 0x90, 0xff);

// ============================================================================== Symmetry

/// The symmetry being edited: its mirror lines and the objects drawn in it.
#[derive(Clone, Debug)]
pub struct SymEdit {
    /// Number of mirror lines (1..12), the center of symmetry and the angle of the first line.
    pub lines: u32,
    pub center: Point,
    pub angle: f64,
    /// The objects of the symmetry; objects with a higher id than `first_new` were drawn while
    /// editing and join it.
    pub ids: Vec<ObjId>,
    pub first_new: ObjId,
    /// The id of the page: pages can be added, moved and deleted meanwhile.
    pub page: u64,
    /// The group being edited (a new symmetry has none yet).
    pub group: Option<ObjId>,
    pub show_lines: bool,
}

/// The transforms that make the mirror copies: the rotations and the reflections across each
/// mirror line (`angle` in degrees, 90 = a vertical line).
pub fn symmetry_transforms(lines: u32, center: Point, angle: f64) -> Vec<Affine> {
    let n = lines.clamp(1, 12) as usize;
    let c = center.to_vec2();
    let about = |a: Affine| Affine::translate(c) * a * Affine::translate(-c);
    let mut v = vec![];
    for k in 1..n {
        v.push(about(Affine::rotate(std::f64::consts::TAU * k as f64 / n as f64)));
    }
    for k in 0..n {
        let phi = angle.to_radians() + std::f64::consts::PI * k as f64 / n as f64;
        let (s, co) = (2.0 * phi).sin_cos();
        v.push(about(Affine::new([co, s, s, -co, 0.0, 0.0])));
    }
    v
}

pub fn is_symmetry(o: &Object) -> bool {
    matches!(o.special, Some(Special::Symmetry { .. }))
}

fn selected_special(app: &AnyVectorApp, f: fn(&Object) -> bool) -> Option<ObjId> {
    let d = app.doc()?;
    let [id] = d.selection.as_slice() else { return None };
    d.doc.find(*id).filter(|o| f(o)).map(|o| o.id)
}

pub fn selected_symmetry(app: &AnyVectorApp) -> Option<ObjId> {
    selected_special(app, is_symmetry)
}

/// A symmetry group: the primary objects followed by their mirror copies.
fn symmetry_group(doc: &mut Document, id: ObjId, prim: Vec<Object>, lines: u32, center: Point, angle: f64) -> Object {
    let mut kids = prim.clone();
    for t in symmetry_transforms(lines, center, angle) {
        for p in &prim {
            let mut c = p.clone();
            doc.reassign_ids(&mut c);
            c.apply_transform(t);
            kids.push(c);
        }
    }
    let mut g = Object::new(id, ObjKind::Group(kids), Affine::IDENTITY, Style::default());
    g.name = "Symmetry".into();
    g.special = Some(Special::Symmetry { lines, center: [center.x, center.y], angle, primaries: prim.len() });
    g
}

/// Take the top-level objects that `keep` accepts off a page: the objects and where the first was.
fn take_objects(doc: &mut Document, page: usize, keep: impl Fn(&Object) -> bool) -> (Vec<Object>, Option<(usize, usize)>) {
    let mut out = vec![];
    let mut at = None;
    for l in 0..doc.pages[page].layers.len() {
        let objs = &mut doc.pages[page].layers[l].objects;
        let mut i = 0;
        while i < objs.len() {
            if keep(&objs[i]) {
                at.get_or_insert((l, i));
                out.push(objs.remove(i));
            } else {
                i += 1;
            }
        }
    }
    (out, at)
}

fn insert_at(doc: &mut Document, page: usize, at: (usize, usize), objs: Vec<Object>) {
    let Some(layer) = doc.pages.get_mut(page).and_then(|p| p.layers.get_mut(at.0)) else { return };
    let i = at.1.min(layer.objects.len());
    for (k, o) in objs.into_iter().enumerate() {
        layer.objects.insert(i + k, o);
    }
}

/// Object ▸ Symmetry ▸ Create New Symmetry: the selected objects (or nothing yet) get a mirror line.
pub fn create_symmetry(app: &mut AnyVectorApp) {
    let Some(d) = app.doc_mut() else { return };
    if d.symmetry_edit.is_some() || d.persp_edit.is_some() {
        return;
    }
    let center = d.selection_bounds().map(|b| Point::new(b.x1, b.center().y)).unwrap_or_else(|| d.page_ref().rect().center());
    let first_new = d.doc.new_id();
    d.symmetry_edit = Some(SymEdit { lines: 1, center, angle: 90.0, ids: d.selection.clone(), first_new, page: d.page_ref().id, group: None, show_lines: true });
    symmetry_changed(d);
}

/// Object ▸ Symmetry ▸ Edit Symmetry: the primary objects can be edited; the copies follow.
pub fn edit_symmetry(app: &mut AnyVectorApp) {
    let Some(id) = selected_symmetry(app) else { return };
    let Some(d) = app.doc_mut() else { return };
    let Some(o) = d.doc.find(id).cloned() else { return };
    let (Some(Special::Symmetry { lines, center, angle, primaries }), ObjKind::Group(kids)) = (&o.special, &o.kind) else { return };
    let prim: Vec<Object> = kids.iter().take(*primaries).cloned().collect();
    let ids: Vec<ObjId> = prim.iter().map(|p| p.id).collect();
    let page = d.page;
    d.modify("Edit Symmetry", |doc, sel| {
        let (_, at) = take_objects(doc, page, |x| x.id == id);
        if let Some(at) = at {
            insert_at(doc, page, at, prim);
        }
        sel.clear();
    });
    let first_new = d.doc.new_id();
    d.symmetry_edit = Some(SymEdit { lines: *lines, center: Point::new(center[0], center[1]), angle: *angle, ids, first_new, page: d.page_ref().id, group: Some(id), show_lines: true });
    d.cache.key = 0;
}

/// The mirror copies are others now: there is something to save when the symmetry being edited has objects.
fn symmetry_changed(d: &mut DocView) {
    if d.symmetry_edit.as_ref().is_some_and(|se| !sym_members(&d.doc, se).is_empty()) {
        d.history.touch();
    }
    d.cache.key = 0;
}

/// Where the page with this id is now.
fn page_at(doc: &Document, id: u64) -> Option<usize> {
    doc.pages.iter().position(|p| p.id == id)
}

/// The id of the group being edited, or a new one: undo can have brought that group back.
fn group_id(doc: &mut Document, group: Option<ObjId>) -> ObjId {
    group.filter(|id| doc.find(*id).is_none()).unwrap_or_else(|| doc.new_id())
}

/// The objects of the symmetry being edited.
fn sym_members(doc: &Document, se: &SymEdit) -> Vec<ObjId> {
    doc.pages.iter().find(|p| p.id == se.page).map(|p| p.layers.iter().flat_map(|l| l.objects.iter()).filter(|o| se.ids.contains(&o.id) || o.id > se.first_new).map(|o| o.id).collect()).unwrap_or_default()
}

/// Object ▸ Symmetry ▸ Finish Editing Symmetry.
pub fn finish_symmetry(app: &mut AnyVectorApp) {
    let Some(d) = app.doc_mut() else { return };
    let Some(se) = d.symmetry_edit.clone() else { return };
    d.modify("Finish Editing Symmetry", |doc, sel| {
        if let Some(id) = make_symmetry(doc, &se) {
            *sel = vec![id];
        }
    });
    d.symmetry_edit = None;
    d.cache.key = 0;
}

/// Makes the symmetry being edited out of its objects, when there are any.
pub(crate) fn make_symmetry(doc: &mut Document, se: &SymEdit) -> Option<ObjId> {
    let page = page_at(doc, se.page)?;
    let members = sym_members(doc, se);
    let (prim, at) = take_objects(doc, page, |o| members.contains(&o.id));
    let at = at?;
    let id = group_id(doc, se.group);
    let g = symmetry_group(doc, id, prim, se.lines, se.center, se.angle);
    insert_at(doc, page, at, vec![g]);
    Some(id)
}

/// Object ▸ Symmetry ▸ Remove Symmetry: only the primary objects stay.
pub fn remove_symmetry(app: &mut AnyVectorApp) {
    let Some(d) = app.doc_mut() else { return };
    if let Some(se) = d.symmetry_edit.take() {
        d.selection = sym_members(&d.doc, &se);
        // (a file saved in the middle of the editing has the symmetry)
        if !d.selection.is_empty() {
            d.history.touch();
        }
        d.cache.key = 0;
        return;
    }
    let Some(id) = selected_symmetry(app) else { return };
    let Some(d) = app.doc_mut() else { return };
    let page = d.page;
    d.modify("Remove Symmetry", |doc, sel| {
        let (mut taken, at) = take_objects(doc, page, |x| x.id == id);
        let (Some(at), Some(o)) = (at, taken.pop()) else { return };
        let (Some(Special::Symmetry { primaries, .. }), ObjKind::Group(kids)) = (o.special, o.kind) else { return };
        let prim: Vec<Object> = kids.into_iter().take(primaries).collect();
        *sel = prim.iter().map(|p| p.id).collect();
        insert_at(doc, page, at, prim);
    });
}

/// Object ▸ Symmetry ▸ Break Symmetry Link: the symmetry becomes a regular group.
pub fn break_symmetry(app: &mut AnyVectorApp) {
    let Some(id) = selected_symmetry(app) else { return };
    let Some(d) = app.doc_mut() else { return };
    d.modify("Break Symmetry Link", |doc, _| {
        if let Some(o) = doc.find_mut(id) {
            o.special = None;
            o.name = String::new();
        }
    });
}

/// The mirror lines of a symmetry as segments long enough to cross the view.
fn mirror_lines(se: &SymEdit, len: f64) -> Vec<(Point, Point)> {
    let n = se.lines.clamp(1, 12);
    (0..n)
        .map(|k| {
            let a = (se.angle + 180.0 * k as f64 / n as f64).to_radians();
            let v = Vec2::new(a.cos(), a.sin()) * len;
            (se.center - v, se.center + v)
        })
        .collect()
}

/// Snap to symmetry lines (on while a symmetry is edited) and to perspective lines (on while
/// drawing in perspective): the nearest point of a mirror line or of a line of the plane grid.
pub fn snap_symmetry(d: &DocView, p: Point, reach: f64) -> Option<Point> {
    let lines = if let Some(se) = d.symmetry_edit.as_ref() {
        mirror_lines(se, 1e5)
    } else {
        let pe = d.persp_edit.as_ref()?;
        let f = pe.field;
        let pr = |q: Point| project_point(pe.kind, f, pe.horizon, pe.plane, q);
        (0..=6)
            .flat_map(|i| {
                let t = i as f64 / 6.0;
                let (x, y) = (f.x0 + t * f.width(), f.y0 + t * f.height());
                [(pr(Point::new(x, f.y0)), pr(Point::new(x, f.y1))), (pr(Point::new(f.x0, y)), pr(Point::new(f.x1, y)))]
            })
            .collect()
    };
    lines
        .into_iter()
        .filter(|(a, b)| (*b - *a).hypot2() > 1e-12)
        .map(|(a, b)| {
            let v = b - a;
            a + v * ((p - a).dot(v) / v.hypot2())
        })
        .filter(|q| (*q - p).hypot() <= reach)
        .min_by(|x, y| (*x - p).hypot().total_cmp(&(*y - p).hypot()))
}

// ============================================================================== Perspective

/// Perspective types and planes, as the floating toolbar names them.
pub const PERSP_TYPES: [&str; 4] = ["One-point", "Two-point", "Three-point (worm's-eye)", "Three-point (bird's-eye)"];
pub const PLANES: [&str; 5] = ["Orthographic", "Top", "Left", "Right", "Side"];

/// The perspective group being drawn or edited.
#[derive(Clone, Debug)]
pub struct PerspEdit {
    pub kind: u8,
    /// The perspective field (viewport) and the height of the horizon.
    pub field: Rect,
    pub horizon: f64,
    /// The plane new objects are drawn on.
    pub plane: u8,
    /// The flat objects and their planes.
    pub planes: Vec<(ObjId, u8)>,
    /// Objects with a higher id appeared since the last frame: they go on the current plane.
    pub last_seen: ObjId,
    /// An id of its own, taken when the editing began.
    pub started: ObjId,
    /// The id of the page.
    pub page: u64,
    pub group: Option<ObjId>,
}

pub fn is_perspective(o: &Object) -> bool {
    matches!(o.special, Some(Special::Perspective { .. }))
}

pub fn selected_perspective(app: &AnyVectorApp) -> Option<ObjId> {
    selected_special(app, is_perspective)
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    a + (b - a) * t
}

/// Where the lines a→b and c→d cross.
fn cross(a: Point, b: Point, c: Point, d: Point) -> Point {
    let (r, s) = (b - a, d - c);
    let den = r.cross(s);
    if den.abs() < 1e-12 {
        return lerp(b, d, 0.5);
    }
    a + r * ((c - a).cross(s) / den)
}

/// The vanishing points of a field: left, right and (three-point) vertical.
fn vanishing_points(kind: u8, f: Rect, horizon: f64) -> (Point, Point, Option<Point>) {
    let (w, h) = (f.width(), f.height());
    match kind {
        0 => {
            let v = Point::new(f.center().x, horizon);
            (v, v, None)
        }
        _ => (
            Point::new(f.x0 - w * 0.5, horizon),
            Point::new(f.x1 + w * 0.5, horizon),
            match kind {
                2 => Some(Point::new(f.center().x, f.y0 - h * 1.5)),
                3 => Some(Point::new(f.center().x, f.y1 + h * 1.5)),
                _ => None,
            },
        ),
    }
}

/// The quadrilateral a plane makes of the field (corners in the order top-left, top-right,
/// bottom-right, bottom-left of the flat drawing); `None` for the orthographic plane.
pub fn plane_quad(kind: u8, f: Rect, horizon: f64, plane: u8) -> Option<[Point; 4]> {
    let (tl, tr, br, bl) = (Point::new(f.x0, f.y0), Point::new(f.x1, f.y0), Point::new(f.x1, f.y1), Point::new(f.x0, f.y1));
    let (vl, vr, v3) = vanishing_points(kind, f, horizon);
    let k = 0.55;
    let (ft, fb) = (Point::new(f.center().x, f.y0), Point::new(f.center().x, f.y1));
    let mut q = match (kind, plane) {
        (_, 0) => return None,
        (0, 1) => [lerp(bl, vl, k), lerp(br, vl, k), br, bl],
        (0, 2) => [tl, lerp(tl, vl, k), lerp(bl, vl, k), bl],
        (0, 3) => [lerp(tr, vl, k), tr, br, lerp(br, vl, k)],
        (0, _) => [lerp(tl, vl, k * 0.5), lerp(tr, vl, k * 0.5), lerp(br, vl, k * 0.5), lerp(bl, vl, k * 0.5)],
        (_, 1) => {
            let (left, right) = (lerp(fb, vl, k), lerp(fb, vr, k));
            [cross(left, vr, right, vl), right, fb, left]
        }
        (_, 3) => [ft, lerp(ft, vr, k), lerp(fb, vr, k), fb],
        _ => [lerp(ft, vl, k), ft, fb, lerp(fb, vl, k)],
    };
    // three-point fields: the verticals of the walls meet at the third vanishing point
    if let (Some(v3), true) = (v3, plane >= 2) {
        let (a, b) = if kind == 2 { (0, 1) } else { (3, 2) };
        q[a] = lerp(q[a], v3, 0.2);
        q[b] = lerp(q[b], v3, 0.2);
    }
    Some(q)
}

/// The projective map from the unit square to a quadrilateral.
fn square_to_quad(q: [Point; 4]) -> [f64; 8] {
    let (x0, y0, x1, y1, x2, y2, x3, y3) = (q[0].x, q[0].y, q[1].x, q[1].y, q[2].x, q[2].y, q[3].x, q[3].y);
    let (dx1, dx2, dx3) = (x1 - x2, x3 - x2, x0 - x1 + x2 - x3);
    let (dy1, dy2, dy3) = (y1 - y2, y3 - y2, y0 - y1 + y2 - y3);
    let (g, h) = if dx3.abs() < 1e-12 && dy3.abs() < 1e-12 {
        (0.0, 0.0)
    } else {
        let den = dx1 * dy2 - dx2 * dy1;
        if den.abs() < 1e-12 {
            (0.0, 0.0)
        } else {
            ((dx3 * dy2 - dx2 * dy3) / den, (dx1 * dy3 - dx3 * dy1) / den)
        }
    };
    [x1 - x0 + g * x1, x3 - x0 + h * x3, x0, y1 - y0 + g * y1, y3 - y0 + h * y3, y0, g, h]
}

/// A point of the flat field on a plane.
pub fn project_point(kind: u8, f: Rect, horizon: f64, plane: u8, p: Point) -> Point {
    let Some(q) = plane_quad(kind, f, horizon, plane) else { return p };
    let m = square_to_quad(q);
    let (u, v) = ((p.x - f.x0) / f.width().max(1e-9), (p.y - f.y0) / f.height().max(1e-9));
    let w = m[6] * u + m[7] * v + 1.0;
    let w = if w.abs() < 1e-9 { 1e-9 } else { w };
    Point::new((m[0] * u + m[1] * v + m[2]) / w, (m[3] * u + m[4] * v + m[5]) / w)
}

/// An object drawn flat, as it looks on its plane.
fn project_object(kind: u8, f: Rect, horizon: f64, plane: u8, o: &Object, id: ObjId) -> Object {
    if plane == 0 {
        let mut c = o.clone();
        c.id = id;
        return c;
    }
    let mut np = NodePath::new();
    for (pts, closed) in geom::flatten_polylines(&o.world_path(), 0.25) {
        let mapped: Vec<Point> = pts.iter().map(|p| project_point(kind, f, horizon, plane, *p)).collect();
        if mapped.len() >= 2 {
            np.subpaths.extend(polyline(&mapped, closed).subpaths);
        }
    }
    let mut c = Object::new(id, ObjKind::Path(np), Affine::IDENTITY, o.style.clone());
    c.name = o.name.clone();
    c
}

/// Object ▸ Perspective ▸ Draw in Perspective: a perspective field over the page; objects drawn
/// go on the chosen plane.
pub fn draw_in_perspective(app: &mut AnyVectorApp) {
    let Some(d) = app.doc_mut() else { return };
    if d.persp_edit.is_some() || d.symmetry_edit.is_some() {
        return;
    }
    d.selection.clear();
    let f = d.page_ref().rect();
    let last_seen = d.doc.new_id();
    d.persp_edit = Some(PerspEdit { kind: 0, field: f, horizon: f.y0 + f.height() * 0.4, plane: 1, planes: vec![], last_seen, started: last_seen, page: d.page_ref().id, group: None });
    d.cache.key = 0;
}

/// Object ▸ Perspective ▸ Edit Perspective Group: the objects are flat again until Finish.
pub fn edit_perspective(app: &mut AnyVectorApp) {
    let Some(id) = selected_perspective(app) else { return };
    let Some(d) = app.doc_mut() else { return };
    let Some(Special::Perspective { kind, field, horizon, flats }) = d.doc.find(id).and_then(|o| o.special.clone()) else { return };
    let page = d.page;
    let planes: Vec<(ObjId, u8)> = flats.iter().map(|(p, o)| (o.id, *p)).collect();
    d.modify("Edit Perspective Group", |doc, sel| {
        let (_, at) = take_objects(doc, page, |x| x.id == id);
        if let Some(at) = at {
            insert_at(doc, page, at, flats.into_iter().map(|(_, o)| o).collect());
        }
        sel.clear();
    });
    let last_seen = d.doc.new_id();
    let field = Rect::new(field[0], field[1], field[2], field[3]);
    d.persp_edit = Some(PerspEdit { kind, field, horizon, plane: 1, planes, last_seen, started: last_seen, page: d.page_ref().id, group: Some(id) });
    d.cache.key = 0;
}

/// Finish drawing in perspective: the flat objects become the perspective group.
pub fn finish_perspective(app: &mut AnyVectorApp) {
    let Some(d) = app.doc_mut() else { return };
    let Some(pe) = d.persp_edit.clone() else { return };
    d.modify("Draw in Perspective", |doc, sel| {
        if let Some(id) = make_perspective(doc, &pe) {
            *sel = vec![id];
        }
    });
    d.persp_edit = None;
    d.cache.key = 0;
}

/// Makes the perspective group being drawn or edited out of its flat objects, when there are any.
pub(crate) fn make_perspective(doc: &mut Document, pe: &PerspEdit) -> Option<ObjId> {
    // (an object drawn a moment ago isn't in the list yet, see `floating_bars`)
    let plane_of = |id: ObjId| pe.planes.iter().find(|(x, _)| *x == id).map(|x| x.1).or((id > pe.last_seen).then_some(pe.plane));
    let page = page_at(doc, pe.page)?;
    let (flat, at) = take_objects(doc, page, |o| plane_of(o.id).is_some());
    let at = at?;
    let mut kids = vec![];
    let mut flats = vec![];
    for o in flat {
        let plane = plane_of(o.id).unwrap_or(0);
        let nid = doc.new_id();
        kids.push(project_object(pe.kind, pe.field, pe.horizon, plane, &o, nid));
        flats.push((plane, o));
    }
    let id = group_id(doc, pe.group);
    let mut g = Object::new(id, ObjKind::Group(kids), Affine::IDENTITY, Style::default());
    g.name = "Perspective Group".into();
    let f = pe.field;
    g.special = Some(Special::Perspective { kind: pe.kind, field: [f.x0, f.y0, f.x1, f.y1], horizon: pe.horizon, flats });
    insert_at(doc, page, at, vec![g]);
    Some(id)
}

/// Right-click ▸ Move to Plane: the selected objects go on another plane.
pub fn move_to_plane(app: &mut AnyVectorApp, plane: u8) {
    let Some(d) = app.doc_mut() else { return };
    let sel = d.selection.clone();
    let Some(pe) = d.persp_edit.as_mut() else { return };
    for id in sel {
        match pe.planes.iter_mut().find(|(x, _)| *x == id) {
            Some(e) => e.1 = plane,
            None => pe.planes.push((id, plane)),
        }
    }
    // (to be saved)
    d.history.touch();
    d.cache.key = 0;
}

// ============================================================================== floating toolbars

/// The floating toolbars of symmetry and perspective editing, and the bookkeeping that puts new
/// objects on the current perspective plane.
pub fn floating_bars(app: &mut AnyVectorApp, ctx: &Context) {
    let Some(ai) = app.active.filter(|a| *a < app.docs.len()) else { return };
    let pos = app.docs[ai].canvas_rect.min + egui::vec2(12.0, 12.0);
    let (unit, dpi) = (app.docs[ai].doc.settings.unit, app.docs[ai].doc.settings.measure());
    if app.docs[ai].symmetry_edit.is_some() {
        let mut finish = false;
        let mut remove = false;
        let mut changed = false;
        egui::Area::new(egui::Id::unique("symmetry_bar")).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let d = &mut app.docs[ai];
                    let Some(se) = d.symmetry_edit.as_mut() else { return };
                    let before = (se.lines, se.angle, se.center);
                    ui.label("Mirror lines:");
                    ui.add(egui::DragValue::new(&mut se.lines).range(1..=12));
                    ui.label("Angle of rotation:");
                    ui.add(egui::DragValue::new(&mut se.angle).speed(0.5).suffix("°"));
                    let k = 1.0 / unit.points_per_unit(dpi).max(1e-9);
                    let (mut x, mut y) = (se.center.x * k, se.center.y * k);
                    ui.label("X:");
                    let moved = ui.add(egui::DragValue::new(&mut x).speed(0.1).suffix(format!(" {}", unit.suffix()))).changed();
                    ui.label("Y:");
                    if ui.add(egui::DragValue::new(&mut y).speed(0.1).suffix(format!(" {}", unit.suffix()))).changed() || moved {
                        se.center = Point::new(x / k, y / k);
                    }
                    changed = before != (se.lines, se.angle, se.center);
                    if ui.checkbox(&mut se.show_lines, "Show symmetry lines").changed() {
                        d.cache.key = 0;
                    }
                    ui.separator();
                    finish = ui.button("Finish").clicked();
                    remove = ui.button("Remove").on_hover_text("Remove symmetry: keep the objects you drew").clicked();
                });
            });
        });
        if changed {
            symmetry_changed(&mut app.docs[ai]);
        }
        if finish {
            finish_symmetry(app);
        } else if remove {
            remove_symmetry(app);
        }
    }
    if app.docs[ai].persp_edit.is_some() {
        // new objects go on the current plane
        {
            let d = &mut app.docs[ai];
            let page = d.page_ref().id;
            let fresh: Vec<ObjId> = match d.persp_edit.as_ref() {
                Some(pe) if pe.page == page => d.page_ref().layers.iter().flat_map(|l| l.objects.iter()).filter(|o| o.id > pe.last_seen).map(|o| o.id).collect(),
                _ => vec![],
            };
            if let Some(pe) = d.persp_edit.as_mut() {
                for id in fresh {
                    if !pe.planes.iter().any(|(x, _)| *x == id) {
                        pe.planes.push((id, pe.plane));
                    }
                    pe.last_seen = pe.last_seen.max(id);
                }
            }
        }
        let mut finish = false;
        egui::Area::new(egui::Id::unique("perspective_bar")).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let d = &mut app.docs[ai];
                    let page_rect = d.page_ref().rect();
                    let Some(pe) = d.persp_edit.as_mut() else { return };
                    let before = (pe.kind, pe.plane, pe.field, pe.horizon);
                    // the type cannot change once objects are drawn
                    ui.add_enabled_ui(pe.planes.is_empty(), |ui| {
                        egui::ComboBox::from_id_salt("persp_type").selected_text(PERSP_TYPES[pe.kind as usize % 4]).show_ui(ui, |ui| {
                            for (i, n) in PERSP_TYPES.iter().enumerate() {
                                ui.selectable_value(&mut pe.kind, i as u8, *n);
                            }
                        });
                    });
                    ui.separator();
                    for (i, n) in PLANES.iter().enumerate() {
                        // the side plane is for one-point perspective
                        if i == 4 && pe.kind != 0 {
                            continue;
                        }
                        ui.selectable_value(&mut pe.plane, i as u8, *n);
                    }
                    ui.separator();
                    let k = 1.0 / unit.points_per_unit(dpi).max(1e-9);
                    let mut hz = (pe.horizon - pe.field.y0) * k;
                    ui.label("Horizon:");
                    if ui.add(egui::DragValue::new(&mut hz).speed(0.1).suffix(format!(" {}", unit.suffix()))).changed() {
                        pe.horizon = pe.field.y0 + hz / k;
                    }
                    if ui.button("Fill page").on_hover_text("The perspective field covers the page").clicked() {
                        let h = (pe.horizon - pe.field.y0) / pe.field.height().max(1e-9);
                        pe.field = page_rect;
                        pe.horizon = page_rect.y0 + h * page_rect.height();
                    }
                    // (the objects look different on their planes: to be saved)
                    if (before.2, before.3) != (pe.field, pe.horizon) && !pe.planes.is_empty() {
                        d.history.touch();
                    }
                    if before != (pe.kind, pe.plane, pe.field, pe.horizon) {
                        d.cache.key = 0;
                    }
                    ui.separator();
                    finish = ui.button("Finish").clicked();
                });
            });
        });
        if finish {
            finish_perspective(app);
        }
    }
}

/// Overlay of symmetry and perspective editing: mirror lines and copies, the perspective field
/// and how the flat objects look on their planes.
pub fn draw_overlay(painter: &Painter, d: &DocView) {
    let to = |p: Point| -> Pos2 { d.to_screen(p) };
    if let Some(se) = &d.symmetry_edit {
        if se.show_lines {
            for (a, b) in mirror_lines(se, 1e4) {
                painter.extend(egui::Shape::dashed_line(&[to(a), to(b)], Stroke::new(1.0, LINE), 6.0, 4.0));
            }
            painter.circle_stroke(to(se.center), 5.0, Stroke::new(1.5, LINE));
        }
        let ts = symmetry_transforms(se.lines, se.center, se.angle);
        for id in sym_members(&d.doc, se) {
            let Some(o) = d.doc.find(id) else { continue };
            let wp = o.world_path();
            for t in &ts {
                crate::tools::overlay::stroke_bez(painter, d, &(*t * wp.clone()), Stroke::new(1.0, Color32::from_rgb(0x60, 0x60, 0x60)));
            }
        }
    }
    if let Some(pe) = &d.persp_edit {
        let f = pe.field;
        // horizon and vanishing points
        painter.line_segment([to(Point::new(f.x0 - f.width(), pe.horizon)), to(Point::new(f.x1 + f.width(), pe.horizon))], Stroke::new(1.0, Color32::from_rgb(0xe0, 0x40, 0x40)));
        let (vl, vr, v3) = vanishing_points(pe.kind, f, pe.horizon);
        for v in [Some(vl), Some(vr), v3].into_iter().flatten() {
            painter.circle_stroke(to(v), 4.0, Stroke::new(1.5, Color32::from_rgb(0xe0, 0x40, 0x40)));
        }
        // the planes as grids of perspective lines; the current one stronger
        for plane in 1..=4u8 {
            if plane == 4 && pe.kind != 0 {
                continue;
            }
            let Some(q) = plane_quad(pe.kind, f, pe.horizon, plane) else { continue };
            let strong = plane == pe.plane;
            let st = Stroke::new(if strong { 1.2 } else { 0.6 }, if strong { LINE } else { Color32::from_rgba_unmultiplied(0x1e, 0x90, 0xff, 90) });
            for i in 0..=6 {
                let t = i as f64 / 6.0;
                for (a, b) in [(Point::new(f.x0 + t * f.width(), f.y0), Point::new(f.x0 + t * f.width(), f.y1)), (Point::new(f.x0, f.y0 + t * f.height()), Point::new(f.x1, f.y0 + t * f.height()))] {
                    let (pa, pb) = (project_point(pe.kind, f, pe.horizon, plane, a), project_point(pe.kind, f, pe.horizon, plane, b));
                    painter.line_segment([to(pa), to(pb)], st);
                }
            }
            let _ = q;
        }
        painter.rect_stroke(d.to_screen_rect(f), 0.0, Stroke::new(1.0, Color32::from_gray(150)), egui::StrokeKind::Middle);
        // the flat objects as they will look
        for (id, plane) in &pe.planes {
            let Some(o) = d.doc.find(*id) else { continue };
            let p = project_object(pe.kind, f, pe.horizon, *plane, o, 0);
            crate::tools::overlay::stroke_bez(painter, d, &p.world_path(), Stroke::new(1.5, Color32::from_rgb(0x20, 0xa0, 0x40)));
        }
    }
}

// ============================================================================== Insert ▸ Object

/// A document type Create New makes: the types the desktop can create empty (its New menu: the
/// ShellNew types of Windows; the templates folder and KDE's Create New templates on Linux),
/// opened in their program once inserted.
#[derive(Clone, Debug)]
pub struct NewType {
    pub name: String,
    pub ext: String,
    how: NewHow,
}

#[derive(Clone, Debug)]
enum NewHow {
    Empty,
    Template(PathBuf),
    Data(Vec<u8>),
}

pub fn new_types() -> &'static [NewType] {
    static TYPES: std::sync::OnceLock<Vec<NewType>> = std::sync::OnceLock::new();
    TYPES.get_or_init(|| {
        let mut v = load_new_types();
        if v.is_empty() {
            let image = if cfg!(windows) {
                NewType { name: "Bitmap image".into(), ext: ".bmp".into(), how: NewHow::Empty }
            } else {
                // the image programs of Linux take an empty file for a broken image: a white one
                NewType { name: "PNG image".into(), ext: ".png".into(), how: NewHow::Data(vector_io::image_io::encode_png(320, 240, &vec![255; 320 * 240 * 4])) }
            };
            v = vec![
                image,
                NewType { name: "Rich Text Document".into(), ext: ".rtf".into(), how: NewHow::Data(b"{\\rtf1}".to_vec()) },
                NewType { name: "Text Document".into(), ext: ".txt".into(), how: NewHow::Empty },
            ];
        }
        v.sort_by_key(|t| t.name.to_lowercase());
        v.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
        v
    })
}

/// A template file of the New menu: absolute, or in the Windows and user template folders.
#[cfg(windows)]
fn template_path(f: &str) -> Option<PathBuf> {
    let mut s = f.to_string();
    for (k, v) in std::env::vars() {
        s = s.replace(&format!("%{k}%"), &v).replace(&format!("%{}%", k.to_uppercase()), &v);
    }
    let p = PathBuf::from(&s);
    if p.is_absolute() {
        return p.exists().then_some(p);
    }
    let mut dirs = vec![];
    if let Ok(w) = std::env::var("WINDIR") {
        dirs.push(PathBuf::from(w).join("ShellNew"));
    }
    if let Some(t) = dirs::template_dir() {
        dirs.push(t);
    }
    if let Ok(pd) = std::env::var("ProgramData") {
        dirs.push(PathBuf::from(pd).join(r"Microsoft\Windows\Templates"));
    }
    dirs.into_iter().map(|d| d.join(&s)).find(|p| p.exists())
}

#[cfg(windows)]
fn load_new_types() -> Vec<NewType> {
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{RegEnumKeyExW, RegGetValueW, HKEY_CLASSES_ROOT, REG_BINARY, REG_ROUTINE_FLAGS, REG_VALUE_TYPE, RRF_RT_ANY};
    let get = |sub: &str, value: &str, flags: REG_ROUTINE_FLAGS| -> Option<(Vec<u8>, REG_VALUE_TYPE)> {
        let (s, v) = (HSTRING::from(sub), HSTRING::from(value));
        let mut size = 0u32;
        let mut ty = REG_VALUE_TYPE::default();
        if unsafe { RegGetValueW(HKEY_CLASSES_ROOT, &s, &v, flags, Some(&mut ty), None, Some(&mut size)) } != ERROR_SUCCESS {
            return None;
        }
        let mut buf = vec![0u8; size as usize + 2];
        let mut size = buf.len() as u32;
        if unsafe { RegGetValueW(HKEY_CLASSES_ROOT, &s, &v, flags, Some(&mut ty), Some(buf.as_mut_ptr().cast()), Some(&mut size)) } != ERROR_SUCCESS {
            return None;
        }
        buf.truncate(size as usize);
        Some((buf, ty))
    };
    let text = |b: &[u8]| -> String {
        let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let n = w.iter().position(|c| *c == 0).unwrap_or(w.len());
        String::from_utf16_lossy(&w[..n]).trim().to_string()
    };
    // strings and expandable strings
    let sz = REG_ROUTINE_FLAGS(0x0002 | 0x0004);
    let mut out = vec![];
    let mut seen_ext = false;
    for i in 0..100_000u32 {
        let mut name = [0u16; 512];
        let mut len = name.len() as u32;
        let r = unsafe { RegEnumKeyExW(HKEY_CLASSES_ROOT, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) };
        if r == ERROR_MORE_DATA {
            continue;
        }
        if r != ERROR_SUCCESS {
            break;
        }
        let ext = String::from_utf16_lossy(&name[..len as usize]);
        if !ext.starts_with('.') {
            // the keys come in order: the extensions are together
            if seen_ext {
                break;
            }
            continue;
        }
        seen_ext = true;
        let progid = get(&ext, "", sz).map(|(b, _)| text(&b)).filter(|s| !s.is_empty());
        let mut keys = vec![format!(r"{ext}\ShellNew")];
        if let Some(p) = &progid {
            keys.insert(0, format!(r"{ext}\{p}\ShellNew"));
        }
        for k in keys {
            let how = if get(&k, "NullFile", RRF_RT_ANY).is_some() {
                Some(NewHow::Empty)
            } else if let Some((b, _)) = get(&k, "FileName", sz) {
                template_path(&text(&b)).map(NewHow::Template)
            } else if let Some((b, ty)) = get(&k, "Data", RRF_RT_ANY) {
                Some(NewHow::Data(if ty == REG_BINARY { b } else { text(&b).into_bytes() }))
            } else {
                None
            };
            let Some(how) = how else { continue };
            let name = progid.as_deref().and_then(|p| get(p, "", sz)).map(|(b, _)| text(&b)).filter(|s| !s.is_empty() && !s.starts_with('@'));
            let name = name.unwrap_or_else(|| format!("{} File", ext.trim_start_matches('.').to_uppercase()));
            out.push(NewType { name, ext: ext.clone(), how });
            break;
        }
    }
    out
}

/// The New types of Linux: the user's templates folder (xdg-user-dirs' Templates; `~/Templates`
/// when that is not set; set to the home folder it means none) and KDE's templates in
/// `templates` of the XDG data folders, the user's first.
#[cfg(not(windows))]
fn load_new_types() -> Vec<NewType> {
    let home = dirs::home_dir();
    let user = dirs::template_dir().or_else(|| home.as_ref().map(|h| h.join("Templates")).filter(|d| d.is_dir())).filter(|d| Some(d) != home.as_ref());
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    let mut data: Vec<PathBuf> = vec![];
    data.extend(var("XDG_DATA_HOME").map(PathBuf::from).or_else(|| home.as_ref().map(|h| h.join(".local/share"))));
    data.extend(std::env::split_paths(&var("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into())));
    let kde: Vec<PathBuf> = data.into_iter().filter(|d| d.has_root()).map(|d| d.join("templates")).collect();
    xdg_new_types(user.as_deref(), &kde)
}

/// The New types of a Linux desktop: each file of the templates folder `templates` (GNOME Files
/// and Dolphin offer them under New Document), with those of its subfolders two levels down, named
/// by its file name; then the entries of KDE's Create New menu, `*.desktop` files in the folders
/// `kde`, where a file of the user's hides the system's of the same name.
#[cfg(any(not(windows), test))]
fn xdg_new_types(templates: Option<&Path>, kde: &[PathBuf]) -> Vec<NewType> {
    let mut out = vec![];
    if let Some(dir) = templates {
        template_files(dir, 2, &mut out);
    }
    let mut seen = std::collections::HashSet::new();
    for dir in kde {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "desktop")).collect();
        entries.sort();
        for p in entries {
            if seen.insert(p.file_name().map(|n| n.to_os_string())) {
                out.extend(std::fs::read_to_string(&p).ok().and_then(|t| kde_template(&t, dir)));
            }
        }
    }
    out
}

/// The files of the templates folder `dir` and of its subfolders `depth` levels down, in name
/// order.
#[cfg(any(not(windows), test))]
fn template_files(dir: &Path, depth: u32, out: &mut Vec<NewType>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    paths.sort();
    let mut folders = vec![];
    for p in paths {
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        // hidden files and editor backups are no templates
        if name.starts_with('.') || name.ends_with('~') {
            continue;
        }
        if p.is_dir() {
            if depth > 0 {
                folders.push(p);
            }
        } else if p.is_file() {
            out.push(template_type(&p, None));
        }
    }
    for f in folders {
        template_files(&f, depth - 1, out);
    }
}

/// The New type that copies the template `file`, named `name` or by the file's name.
#[cfg(any(not(windows), test))]
fn template_type(file: &Path, name: Option<String>) -> NewType {
    let ext = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let name = name.unwrap_or_else(|| file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
    NewType { name, ext, how: NewHow::Template(file.to_path_buf()) }
}

/// A KDE Create New entry: a `[Desktop Entry]` of `Type=Link` with a `Name` and the template file
/// in `URL`, relative to the entry's folder `dir`. None for an entry that makes a folder or a link
/// (no template file), or a hidden one.
#[cfg(any(not(windows), test))]
fn kde_template(text: &str, dir: &Path) -> Option<NewType> {
    let (mut group, mut name, mut url, mut link, mut hidden) = ("", None, None, false, false);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            group = line;
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| group == "[Desktop Entry]") else { continue };
        let value = value.trim();
        match key.trim() {
            "Name" => name = Some(value.to_string()),
            "URL" => url = Some(value.to_string()),
            "Type" => link = value == "Link",
            "Hidden" | "NoDisplay" => hidden |= value == "true",
            _ => {}
        }
    }
    let url = url.filter(|u| link && !hidden && !u.is_empty())?;
    let file = dir.join(url.strip_prefix("file://").unwrap_or(&url));
    // a .desktop template makes a link, not a document
    if !file.is_file() || file.extension().is_some_and(|e| e == "desktop") {
        return None;
    }
    // KDE's names end with "..." (its menu asks for the new file's name)
    let name = name.map(|n| n.trim_end_matches("...").trim_end_matches('…').trim().to_string()).filter(|n| !n.is_empty());
    Some(template_type(&file, name))
}

/// Object ▸ Insert ▸ Object.
#[derive(Clone, Debug, Default)]
pub struct InsertObject {
    pub from_file: bool,
    pub kind: usize,
    pub path: String,
    pub link: bool,
    pub as_icon: bool,
}

pub fn insert_object_dialog(app: &mut AnyVectorApp, ctx: &Context) {
    let Some(mut st) = app.dialogs.insert_object.take() else { return };
    let types = new_types();
    let (mut ok, mut cancel) = (false, false);
    let ((), dismissed) = super::window(ctx, "insert_object", "Insert Object", egui::vec2(456.0, 300.0), |ui| {
        let body = ui.max_rect();
        ui.add_space(10.0);
        ui.horizontal_top(|ui| {
            // Create New / Create from File
            ui.vertical(|ui| {
                ui.set_width(112.0);
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.add_space(14.0);
                ui.radio_value(&mut st.from_file, false, "Create New");
                ui.add_space(10.0);
                ui.radio_value(&mut st.from_file, true, "Create from File");
            });
            ui.vertical(|ui| {
                ui.set_width(190.0);
                if st.from_file {
                    ui.label("File:");
                    ui.add(egui::TextEdit::singleline(&mut st.path).desired_width(186.0));
                    ui.horizontal(|ui| {
                        if super::button(ui, "Browse...", true) {
                            if let Some(p) = rfd::FileDialog::new().set_title("Browse").pick_file() {
                                st.path = p.display().to_string();
                            }
                        }
                        ui.checkbox(&mut st.link, "Link");
                    });
                } else {
                    ui.label("Object Type:");
                    egui::Frame::new().fill(crate::theme::gray(0x1e)).stroke(Stroke::new(1.0, crate::theme::gray(80))).inner_margin(2.0).show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(132.0).auto_shrink([false, false]).show(ui, |ui| {
                            ui.set_width(180.0);
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            for (i, t) in types.iter().enumerate() {
                                ui.selectable_value(&mut st.kind, i, &t.name).on_hover_text(&t.ext);
                            }
                        });
                    });
                }
            });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                let can = !st.from_file || !st.path.trim().is_empty();
                ok = ui.add_enabled(can, egui::Button::new("OK").min_size(egui::vec2(98.0, 24.0))).clicked();
                ui.add_space(2.0);
                cancel = ui.add(egui::Button::new("Cancel").min_size(egui::vec2(98.0, 24.0))).clicked();
                ui.add_space(38.0);
                ui.checkbox(&mut st.as_icon, "Display As Icon");
            });
        });
        let kind = types.get(st.kind).map(|t| t.name.as_str()).unwrap_or("");
        let icon = if st.as_icon { " It will be displayed as an icon." } else { "" };
        let result = match (st.from_file, st.link) {
            (false, _) => format!("Inserts a new {kind} object into your document.{icon}"),
            (true, false) => format!("Inserts the contents of the file as an object into your document so that you may activate it using the program which created it.{icon}"),
            (true, true) => format!("Inserts a picture of the file contents into your document. The picture will be linked to the file so that changes to the file will be reflected in your document.{icon}"),
        };
        let r = egui::Rect::from_min_max(egui::pos2(body.left(), body.bottom() - 82.0), egui::pos2(body.right() - 110.0, body.bottom() - 12.0));
        ui.painter().rect_stroke(r, 2.0, Stroke::new(1.0, crate::theme::gray(80)), egui::StrokeKind::Inside);
        let label = egui::Rect::from_min_size(egui::pos2(r.left() + 6.0, r.top() - 8.0), egui::vec2(44.0, 16.0));
        ui.painter().rect_filled(label, 0.0, crate::theme::BG());
        ui.painter().text(egui::pos2(r.left() + 9.0, r.top()), egui::Align2::LEFT_CENTER, "Result", egui::FontId::proportional(12.0), crate::theme::TEXT());
        ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink2(egui::vec2(12.0, 14.0))), |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(result).wrap());
            });
        });
    });
    if ok {
        let r = if st.from_file {
            insert_ole(app, Path::new(st.path.trim()), st.link, st.as_icon, false)
        } else {
            new_ole(app, st.kind, st.as_icon)
        };
        if let Err(e) = r {
            app.dialogs.message_box = Some(("Insert Object".into(), e));
        }
        return;
    }
    if !(cancel || dismissed) {
        app.dialogs.insert_object = Some(st);
    }
}

/// Create New: a new file of the type, embedded and opened in its program.
fn new_ole(app: &mut AnyVectorApp, kind: usize, as_icon: bool) -> Result<(), String> {
    let types = new_types();
    let t = types.get(kind).or(types.first()).ok_or("No object types are available.")?;
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = ole_dir().join(format!("new-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}{}", t.name, t.ext));
    match &t.how {
        NewHow::Empty => std::fs::write(&path, b""),
        NewHow::Data(b) => std::fs::write(&path, b),
        NewHow::Template(f) => std::fs::copy(f, &path).map(|_| ()),
    }
    .map_err(|e| format!("Could not create {}:\n{e}", path.display()))?;
    insert_ole(app, &path, false, as_icon, true)
}

fn ole_dir() -> PathBuf {
    crate::outside::folder("AnyVector OLE")
}

/// What an object shows: the file's contents when AnyVector can read it, else an icon with its name.
fn ole_appearance(doc: &mut Document, path: &Path, name: &str, as_icon: bool) -> Vec<Object> {
    if !as_icon {
        if let Ok(objs) = vector_io::import(doc, path) {
            if !objs.is_empty() {
                return objs;
            }
        }
    }
    let frame = Object::new(
        doc.new_id(),
        ObjKind::Rect(vector_core::object::RectShape { w: 96.0, h: 72.0, radii: [4.0; 4], corner: Default::default() }),
        Affine::IDENTITY,
        Style { fill: Fill::Solid(Color::rgb(0xf2, 0xf2, 0xf2)), outline: Outline { width: 0.75, color: Some(Color::rgb(0x80, 0x80, 0x80)), ..Outline::default() }, ..Default::default() },
    );
    let fmt = vector_core::text::CharFormat { size: 8.0, ..Default::default() };
    let mut label = Object::new(doc.new_id(), ObjKind::Text(vector_core::text::TextObj::artistic(name, fmt)), Affine::translate((6.0, 58.0)), Style { fill: Fill::Solid(Color::BLACK), ..Default::default() });
    label.name = name.into();
    vec![frame, label]
}

/// Place a linked or embedded object (OLE) centered on the page.
pub(crate) fn insert_ole(app: &mut AnyVectorApp, path: &Path, linked: bool, as_icon: bool, open: bool) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read {}:\n{e}", path.display()))?;
    if !linked && bytes.len() > 64 << 20 {
        return Err("The file is too large to embed; insert it as a link.".into());
    }
    let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let data = if linked { String::new() } else { base64(&bytes) };
    if !app.has_doc() {
        app.new_default_document();
    }
    let Some(d) = app.doc_mut() else { return Ok(()) };
    let kids = ole_appearance(&mut d.doc, path, &name, as_icon);
    let id = d.doc.new_id();
    let mut g = Object::new(id, ObjKind::Group(kids), Affine::IDENTITY, Style::default());
    g.name = name.clone();
    g.special = Some(Special::Ole { name, path: path.display().to_string(), linked, data, icon: as_icon });
    let bb = d.doc.bounds_of(&g);
    g.apply_transform(Affine::translate(d.page_ref().rect().center() - bb.center()));
    let doc = d.group;
    d.add_objects("Insert Object", vec![g]);
    if open {
        if let Some(file) = ole_file(app, id) {
            crate::outside::start(app, &file, Some((doc, id)));
        }
    }
    Ok(())
}

/// Double-click an inserted object: it opens in its program (an embedded one from a copy).
/// Saving it there updates the object.
pub fn open_ole(app: &mut AnyVectorApp, id: ObjId) {
    if let Some(file) = ole_file(app, id) {
        crate::outside::open(app, file, Some(id));
    }
}

/// The file of an inserted object for its program: the linked one, or a copy of the embedded one.
fn ole_file(app: &mut AnyVectorApp, id: ObjId) -> Option<PathBuf> {
    // what was saved in the file is taken before it is written again
    crate::outside::look(app);
    let d = app.doc()?;
    let Some(Special::Ole { name, path, linked, data, .. }) = &d.doc.find(id)?.special else { return None };
    if *linked {
        // a drawing from Windows or another computer stores the path it had there
        return Some(crate::dockers::misc::linked_file(path, d.path.as_deref()));
    }
    let dir = ole_dir().join(crate::outside::own_name(d, id));
    let file = dir.join(vector_io::paths::safe_file_name(name));
    if std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, unbase64(data))).is_err() {
        app.flash("Could not open the object".to_string());
        return None;
    }
    #[cfg(windows)]
    if let Some(drawing) = &d.path {
        // Windows marks files from the internet, and programs open them with more care: also what came in such a drawing
        let mark = |p: &Path| {
            let mut mark = p.as_os_str().to_os_string();
            mark.push(":Zone.Identifier");
            mark
        };
        let _ = std::fs::read(mark(drawing)).and_then(|m| std::fs::write(mark(&file), m));
    }
    Some(file)
}

/// The file was saved in its program: the object takes the changes.
pub fn take_ole(d: &mut DocView, id: ObjId, file: &Path, bytes: &[u8]) -> bool {
    let Some(o) = d.doc.find(id) else { return true };
    let Some(Special::Ole { name, path, linked, icon, .. }) = o.special.clone() else { return true };
    // (its new contents take the place of the old ones, also in a perspective)
    let place = |doc: &Document, o: &Object| if o.perspective_map().is_some() { o.flat_bounds() } else { doc.bounds_of(o) };
    let bb = place(&d.doc, o);
    let kids = ole_appearance(&mut d.doc, file, &name, icon);
    d.modify("Update Object", |doc, _| {
        let Some(o) = doc.find_mut(id) else { return };
        o.kind = ObjKind::Group(kids);
        o.special = Some(Special::Ole { name, path, linked, data: if linked { String::new() } else { base64(bytes) }, icon });
        let nb = doc.find(id).map(|o| place(doc, o)).unwrap_or(bb);
        if let Some(o) = doc.find_mut(id) {
            o.children_mut().into_iter().for_each(|k| k.apply_transform(Affine::translate(bb.center() - nb.center())));
            o.place_children();
        }
    });
    true
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            s.push(if k <= c.len() { B64[(n >> (18 - 6 * k)) as usize & 63] as char } else { '=' });
        }
    }
    s
}

fn unbase64(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for ch in s.bytes() {
        let Some(v) = B64.iter().position(|x| *x == ch) else { continue };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        for s in [&b""[..], b"a", b"ab", b"abc", b"hello world!"] {
            assert_eq!(unbase64(&base64(s)), s);
        }
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
    }

    /// Insert Object ▸ Create New on Linux: the files of the templates folder and KDE's templates.
    #[test]
    fn linux_new_types_come_from_the_template_folders() {
        let root = std::env::temp_dir().join(format!("anyvector-new-types-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let tpl = root.join("Templates");
        let (kde_user, kde_system) = (root.join("user").join("templates"), root.join("system").join("templates"));
        for d in [tpl.join("Office/Old/Older"), kde_user.clone(), kde_system.join(".source/Directory")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let write = |p: PathBuf, s: &str| std::fs::write(p, s).unwrap();
        write(tpl.join("Text Document.txt"), "");
        write(tpl.join("Makefile"), "all:\n");
        write(tpl.join(".hidden.txt"), "");
        write(tpl.join("notes.txt~"), "");
        write(tpl.join("Office/Report.odt"), "x");
        write(tpl.join("Office/Old/Letter.doc"), "x");
        write(tpl.join("Office/Old/Older/Too Deep.txt"), "x");
        write(kde_system.join(".source/HTMLFile.html"), "<html></html>");
        write(kde_system.join(".source/TextFile.txt"), "");
        write(kde_system.join(".source/linkPath.desktop"), "[Desktop Entry]\nType=Link\nURL=\n");
        write(kde_system.join("HTMLFile.desktop"), "[Desktop Entry]\nName=HTML File...\nName[pt_BR]=Arquivo HTML...\nComment=Enter HTML filename:\nType=Link\nURL=.source/HTMLFile.html\nIcon=text-html\n");
        write(kde_system.join("TextFile.desktop"), "[Desktop Entry]\nName=Text File...\nType=Link\nURL=.source/TextFile.txt\n");
        write(kde_system.join("Directory.desktop"), "[Desktop Entry]\nName=Folder...\nType=Link\nURL=.source/Directory/\n");
        write(kde_system.join("linkURL.desktop"), "[Desktop Entry]\nName=Link to Location (URL)...\nType=Link\nURL=\n");
        write(kde_system.join("linkPath.desktop"), "[Desktop Entry]\nName=Link to File or Directory...\nType=Link\nURL=.source/linkPath.desktop\n");
        write(kde_system.join("Missing.desktop"), "[Desktop Entry]\nName=Missing...\nType=Link\nURL=.source/missing.txt\n");
        write(kde_system.join("Other.desktop"), "[Other Group]\nName=Other\nType=Link\nURL=.source/TextFile.txt\n");
        // the user's file of the same name hides the system's
        write(kde_user.join("TextFile.desktop"), "[Desktop Entry]\nHidden=true\n");

        let types = xdg_new_types(Some(&tpl), &[kde_user, kde_system.clone()]);
        let got: Vec<(&str, &str)> = types.iter().map(|t| (t.name.as_str(), t.ext.as_str())).collect();
        assert_eq!(got, [("Makefile", ""), ("Text Document", ".txt"), ("Report", ".odt"), ("Letter", ".doc"), ("HTML File", ".html")]);
        assert!(matches!(&types[1].how, NewHow::Template(p) if *p == tpl.join("Text Document.txt")));
        assert!(matches!(&types[4].how, NewHow::Template(p) if *p == kde_system.join(".source/HTMLFile.html")));
        // no templates folder and no KDE templates: nothing (Create New then offers its own three)
        assert!(xdg_new_types(None, &[root.join("none")]).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn mirror_copies() {
        // one vertical line through x = 100: (90, 0) mirrors to (110, 0)
        let t = symmetry_transforms(1, Point::new(100.0, 0.0), 90.0);
        assert_eq!(t.len(), 1);
        assert!(((t[0] * Point::new(90.0, 5.0)) - Point::new(110.0, 5.0)).hypot() < 1e-9);
        // three lines: two rotations and three reflections
        assert_eq!(symmetry_transforms(3, Point::ZERO, 90.0).len(), 5);
    }

    #[test]
    fn planes_keep_their_corners() {
        let f = Rect::new(0.0, 0.0, 100.0, 100.0);
        for kind in 0..4u8 {
            for plane in 1..=4u8 {
                let Some(q) = plane_quad(kind, f, 40.0, plane) else { continue };
                let corners = [Point::new(0.0, 0.0), Point::new(100.0, 0.0), Point::new(100.0, 100.0), Point::new(0.0, 100.0)];
                for (c, want) in corners.iter().zip(q) {
                    assert!((project_point(kind, f, 40.0, plane, *c) - want).hypot() < 1e-6, "kind {kind} plane {plane}");
                }
            }
        }
        // the floor of a one-point field narrows toward the horizon
        let back = project_point(0, f, 40.0, 1, Point::new(0.0, 0.0));
        assert!(back.x > 0.0 && back.y > 40.0 - 1e-9);
    }
}
