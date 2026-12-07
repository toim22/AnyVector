//! The CorelDRAW object model a VBA macro sees (Application, Document, Page, Layer, Shape, ShapeRange,
//! Curve, Nodes, Node, Fill, Outline), over an AnyVector document.
//!
//! Lengths are in the document unit (`Document.Unit`, inches until a macro changes it) and y grows
//! upward from the bottom-left corner of the page, as the macros written for CorelDRAW expect. Both
//! are taken from how those macros are written, not checked against CorelDRAW itself.
//!
//! The whole run is one undo step: the host takes one checkpoint when it first changes something and
//! edits the document directly after that.

use std::collections::HashMap;

use kurbo::{Affine, Point};
use vector_core::object::{EllipseKind, EllipseShape, RectShape};
use vector_core::ops::{self, Order};
use vector_core::{Color, Fill, ObjId, ObjKind, Object, Style};
use vector_macro::vba::{Handle, Host, Res, Value, VbaError};

use crate::docview::DocView;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum Ent {
    App,
    Doc,
    Page,
    Layer,
    Selection,
    Shape(ObjId),
    /// A shape range of its own (`CreateShapeRange`, `Shapes`): the index in `ranges`.
    Range(usize),
    Curve(ObjId),
    Nodes(ObjId),
    Node(ObjId, usize, usize),
    Fill(ObjId),
    Outline(ObjId),
    /// The colour of a fill (false) or an outline (true).
    Color(ObjId, bool),
}

pub struct CorelHost<'a> {
    d: &'a mut DocView,
    ents: Vec<Ent>,
    ids: HashMap<Ent, Handle>,
    ranges: Vec<Vec<ObjId>>,
    /// Shapes that changed id (a conversion): old id → current id.
    remap: HashMap<ObjId, ObjId>,
    unit: i64,
    ref_point: i64,
    mute: bool,
    shown: u32,
    checkpointed: bool,
    pub messages: Vec<String>,
    pub dialogs: bool,
    /// GetSetting/SaveSetting: where they are kept (None = in memory only) and their values ("app\section\key" → value).
    pub settings_file: Option<std::path::PathBuf>,
    settings: Option<HashMap<String, String>>,
    /// What a method such as GetSize gave back in its arguments.
    outs: Vec<Option<Value>>,
}

fn err_obj() -> VbaError {
    VbaError::new(91, "Object variable or With block variable not set")
}

fn unit_pt(u: i64) -> f64 {
    let mm = 72.0 / 25.4;
    match u {
        0 => mm / 10000.0,
        1 => 72.0,
        2 => 864.0,
        3 => mm,
        4 => mm * 10.0,
        5 => 0.75,
        6 => 72.0 * 63360.0,
        7 => mm * 1000.0,
        8 => mm * 1_000_000.0,
        9 => mm * 0.376065,
        10 => 72.0 / 14.0,
        11 => 2592.0,
        12 => 12.0,
        13 => mm * 0.376065 * 12.0,
        14 => 1.0,
        15 => mm * 0.25,
        _ => 72.0,
    }
}

fn n(v: &Value) -> Res<f64> {
    v.to_f64()
}

impl<'a> CorelHost<'a> {
    pub fn new(d: &'a mut DocView) -> CorelHost<'a> {
        CorelHost { d, ents: vec![], ids: HashMap::new(), ranges: vec![], remap: HashMap::new(), unit: 1, ref_point: 9, mute: false, shown: 0, checkpointed: false, messages: vec![], dialogs: true, settings_file: None, settings: None, outs: vec![] }
    }

    /// Run once the macro is over: the document settles (connectors, text flow, page numbers).
    pub fn finish(&mut self) {
        if self.checkpointed {
            self.d.after_change();
        }
    }

    fn bbox(&self, ids: &[ObjId]) -> Res<(f64, f64, f64, f64)> {
        let mut acc: Option<(f64, f64, f64, f64)> = None;
        for id in ids {
            let b = self.box_of(*id)?;
            acc = Some(acc.map_or(b, |a| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))));
        }
        acc.ok_or_else(err_obj)
    }

    /// GetSize / GetPosition / GetBoundingBox: the answers go back in the caller's variables.
    fn out_call(&mut self, name: &str, b: (f64, f64, f64, f64)) -> Option<Value> {
        let (l, bo, r, t) = b;
        let (fx, fy) = self.rp();
        let o: Vec<f64> = match name {
            "getsize" => vec![r - l, t - bo],
            "getposition" => vec![l + (r - l) * fx, bo + (t - bo) * fy],
            "getboundingbox" => vec![l, bo, r - l, t - bo],
            _ => return None,
        };
        self.outs = o.into_iter().map(|v| Some(Value::Double(v))).collect();
        Some(Value::Empty)
    }

    fn settings(&mut self) -> &mut HashMap<String, String> {
        if self.settings.is_none() {
            let mut m = HashMap::new();
            if let Some(p) = &self.settings_file {
                if let Ok(t) = std::fs::read_to_string(p) {
                    match serde_json::from_str(&t) {
                        Ok(v) => m = v,
                        // a file that does not read is kept aside, not overwritten
                        Err(_) => {
                            let _ = std::fs::rename(p, p.with_extension("json.bad"));
                        }
                    }
                }
            }
            self.settings = Some(m);
        }
        self.settings.as_mut().unwrap()
    }

    fn settings_saved(&mut self) {
        if let (Some(p), Some(m)) = (self.settings_file.clone(), self.settings.as_ref()) {
            if let Ok(t) = serde_json::to_string_pretty(m) {
                if let Some(d) = p.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                let tmp = p.with_extension("json.tmp");
                if std::fs::write(&tmp, t).is_ok() {
                    let _ = std::fs::rename(&tmp, &p);
                }
            }
        }
    }

    fn intern(&mut self, e: Ent) -> Value {
        if let Some(h) = self.ids.get(&e) {
            return Value::Obj(*h);
        }
        self.ents.push(e.clone());
        let h = self.ents.len() as Handle;
        self.ids.insert(e, h);
        Value::Obj(h)
    }

    fn range(&mut self, ids: Vec<ObjId>) -> Value {
        self.ranges.push(ids);
        self.ents.push(Ent::Range(self.ranges.len() - 1));
        Value::Obj(self.ents.len() as Handle)
    }

    fn ent(&self, h: Handle) -> Option<&Ent> {
        self.ents.get((h as usize).checked_sub(1)?)
    }

    /// The point of a shape's box that `PositionX/Y` and `SetPosition` use (Document.ReferencePoint).
    fn rp(&self) -> (f64, f64) {
        match self.ref_point {
            1 => (1.0, 1.0),
            2 => (0.5, 1.0),
            3 => (0.0, 1.0),
            4 => (0.0, 0.5),
            5 => (0.0, 0.0),
            6 => (0.5, 0.0),
            7 => (1.0, 0.0),
            8 => (1.0, 0.5),
            _ => (0.5, 0.5),
        }
    }

    fn obj_edit(&mut self, id: ObjId) -> Res<&mut Object> {
        let id = self.rid(id);
        if self.d.doc.find(id).is_none() {
            return Err(err_obj());
        }
        self.begin();
        Ok(self.d.doc.find_mut(id).unwrap())
    }

    fn rid(&self, id: ObjId) -> ObjId {
        let mut id = id;
        while let Some(n) = self.remap.get(&id) {
            id = *n;
        }
        id
    }

    /// The first change of the run takes the undo checkpoint.
    fn begin(&mut self) {
        if !self.checkpointed {
            self.d.checkpoint("Macro");
            self.checkpointed = true;
        }
    }

    fn page_h(&self) -> f64 {
        self.d.page_ref().height
    }

    fn u(&self) -> f64 {
        unit_pt(self.unit)
    }

    /// A macro point (document unit, y up) in the document's points (y down).
    fn to_doc(&self, x: f64, y: f64) -> Point {
        Point::new(x * self.u(), self.page_h() - y * self.u())
    }

    fn from_doc(&self, p: Point) -> (f64, f64) {
        (p.x / self.u(), (self.page_h() - p.y) / self.u())
    }

    fn obj(&self, id: ObjId) -> Res<&Object> {
        self.d.doc.find(self.rid(id)).ok_or_else(err_obj)
    }

    fn obj_mut(&mut self, id: ObjId) -> Res<&mut Object> {
        let id = self.rid(id);
        self.d.doc.find_mut(id).ok_or_else(err_obj)
    }

    /// Ids as they stand now (after a conversion), without the ones that are gone or repeated.
    fn live(&self, ids: Vec<ObjId>) -> Vec<ObjId> {
        let mut out: Vec<ObjId> = vec![];
        for i in ids {
            let i = self.rid(i);
            if self.d.doc.find(i).is_some() && !out.contains(&i) {
                out.push(i);
            }
        }
        out
    }

    fn shape_ids(&self, h: Handle) -> Res<Vec<ObjId>> {
        match self.ent(h) {
            Some(Ent::Range(i)) => Ok(self.live(self.ranges[*i].clone())),
            Some(Ent::Selection) => Ok(self.live(self.d.selection.clone())),
            Some(Ent::Page) => Ok(self.page_shapes()),
            Some(Ent::Layer) => Ok(self.layer_shapes()),
            Some(Ent::Shape(id)) => Ok(vec![self.rid(*id)]),
            _ => Err(VbaError::unsupported("Shapes")),
        }
    }

    fn page_shapes(&self) -> Vec<ObjId> {
        self.d.page_ref().layers.iter().flat_map(|l| l.objects.iter().map(|o| o.id)).collect()
    }

    fn layer_shapes(&self) -> Vec<ObjId> {
        let (pi, li) = self.d.active_loc();
        let p = &self.d.doc.pages[pi];
        p.layers.get(li.min(p.layers.len().saturating_sub(1))).map(|l| l.objects.iter().map(|o| o.id).collect()).unwrap_or_default()
    }

    fn shape_type(o: &Object) -> i64 {
        match &o.kind {
            ObjKind::Rect(_) => 1,
            ObjKind::Ellipse(_) => 2,
            ObjKind::Path(_) | ObjKind::Spiral(_) | ObjKind::Connector(_) => 3,
            ObjKind::Polygon(_) => 4,
            ObjKind::Image(_) => 5,
            ObjKind::Text(_) => 6,
            ObjKind::Blend(_) => 10,
            ObjKind::PowerClip { frame, .. } => Self::shape_type(frame),
            _ => 7,
        }
    }

    /// The bounds of a shape in macro coordinates: (left, bottom, right, top).
    fn box_of(&self, id: ObjId) -> Res<(f64, f64, f64, f64)> {
        let o = self.obj(id)?;
        let b = self.d.doc.bounds_of(o);
        let (l, t) = self.from_doc(Point::new(b.x0, b.y0));
        let (r, bo) = self.from_doc(Point::new(b.x1, b.y1));
        Ok((l, bo, r, t))
    }

    /// Move a shape so a point of its box is at (x, y); `fx`/`fy` say which point (0 = left/bottom, .5 centre, 1 = right/top).
    fn put(&mut self, id: ObjId, x: Option<f64>, y: Option<f64>, fx: f64, fy: f64) -> Res<()> {
        let (l, b, r, t) = self.box_of(id)?;
        let dx = x.map_or(0.0, |x| x - (l + (r - l) * fx));
        let dy = y.map_or(0.0, |y| y - (b + (t - b) * fy));
        self.begin();
        let u = self.u();
        let id = self.rid(id);
        self.d.doc.transform_objects(&[id], Affine::translate((dx * u, -dy * u)));
        Ok(())
    }

    fn add(&mut self, o: Object) -> Value {
        self.begin();
        let id = o.id;
        self.d.active_layer_mut().objects.push(o);
        self.intern(Ent::Shape(id))
    }

    fn new_obj(&mut self, kind: ObjKind, at: Affine, style: Style) -> Object {
        let id = self.d.doc.new_id();
        Object::new(id, kind, at, style)
    }

    fn layer_call(&mut self, name: &str, a: &[Value]) -> Res<Value> {
        match name {
            // CreateEllipse2(CenterX, CenterY, RadiusX, [RadiusY], [Angle1], [Angle2], [ArcType])
            "createellipse2" => {
                if a.len() < 3 {
                    return Err(VbaError::new(450, "Wrong number of arguments"));
                }
                let (cx, cy, rx) = (n(&a[0])?, n(&a[1])?, n(&a[2])?.abs());
                let ry = match a.get(3) {
                    Some(Value::Empty) | None => rx,
                    Some(v) => n(v)?.abs(),
                };
                let c = self.to_doc(cx, cy);
                let (rx, ry) = (rx * self.u(), ry * self.u());
                let e = EllipseShape { w: rx * 2.0, h: ry * 2.0, kind: EllipseKind::Ellipse, start: 90.0, end: 90.0, clockwise: false };
                let o = self.new_obj(ObjKind::Ellipse(e), Affine::translate((c.x - rx, c.y - ry)), Style::default());
                Ok(self.add(o))
            }
            // CreateEllipse(Left, Top, Right, Bottom); CreateRectangle(Left, Top, Right, Bottom); CreateRectangle2(x, y, width, height)
            "createellipse" | "createrectangle" | "createrectangle2" => {
                let v: Vec<f64> = a.iter().take(4).map(n).collect::<Res<_>>()?;
                if v.len() < 4 {
                    return Err(VbaError::new(450, "Wrong number of arguments"));
                }
                let (l, b, r, t) = if name == "createrectangle2" { (v[0], v[1], v[0] + v[2], v[1] + v[3]) } else { (v[0], v[3], v[2], v[1]) };
                let (x0, x1, y0, y1) = (l.min(r), l.max(r), b.min(t), b.max(t));
                let a0 = self.to_doc(x0, y1);
                let (w, h) = ((x1 - x0) * self.u(), (y1 - y0) * self.u());
                let kind = if name != "createellipse" { ObjKind::Rect(RectShape { w, h, radii: [0.0; 4], corner: Default::default() }) } else { ObjKind::Ellipse(EllipseShape { w, h, kind: EllipseKind::Ellipse, start: 90.0, end: 90.0, clockwise: false }) };
                let o = self.new_obj(kind, Affine::translate((a0.x, a0.y)), Style::default());
                Ok(self.add(o))
            }
            "createlinesegment" => {
                let v: Vec<f64> = a.iter().take(4).map(n).collect::<Res<_>>()?;
                if v.len() < 4 {
                    return Err(VbaError::new(450, "Wrong number of arguments"));
                }
                let (p, q) = (self.to_doc(v[0], v[1]), self.to_doc(v[2], v[3]));
                let np = vector_core::path::polyline(&[p, q], false);
                let o = self.new_obj(ObjKind::Path(np), Affine::IDENTITY, Style::default());
                Ok(self.add(o))
            }
            "createartistictext" => {
                let (x, y) = (n(a.first().unwrap_or(&Value::Empty))?, n(a.get(1).unwrap_or(&Value::Empty))?);
                let s = a.get(2).map(|v| v.to_str()).transpose()?.unwrap_or_default();
                let p = self.to_doc(x, y);
                let t = vector_core::text::TextObj::artistic(&s, Default::default());
                let o = self.new_obj(ObjKind::Text(t), Affine::translate((p.x, p.y)), Style::text_default());
                Ok(self.add(o))
            }
            _ => Err(VbaError::unsupported(name)),
        }
    }

    fn shape_get(&mut self, id: ObjId, name: &str, a: &[Value]) -> Res<Value> {
        let arg = |i: usize| a.get(i).map(n).transpose();
        Ok(match name {
            "getsize" | "getposition" | "getboundingbox" => {
                let b = self.box_of(id)?;
                self.out_call(name, b).unwrap()
            }
            "type" => Value::Int(Self::shape_type(self.obj(id)?)),
            "name" => Value::Str(self.obj(id)?.name.clone()),
            "visible" => Value::Bool(self.obj(id)?.visible),
            "locked" => Value::Bool(self.obj(id)?.locked),
            "centerx" => Value::Double({
                let (l, _, r, _) = self.box_of(id)?;
                (l + r) / 2.0
            }),
            "centery" => Value::Double({
                let (_, b, _, t) = self.box_of(id)?;
                (b + t) / 2.0
            }),
            "positionx" => Value::Double({
                let (l, _, r, _) = self.box_of(id)?;
                l + (r - l) * self.rp().0
            }),
            "positiony" => Value::Double({
                let (_, b, _, t) = self.box_of(id)?;
                b + (t - b) * self.rp().1
            }),
            "leftx" => Value::Double(self.box_of(id)?.0),
            "rightx" => Value::Double(self.box_of(id)?.2),
            "topy" => Value::Double(self.box_of(id)?.3),
            "bottomy" => Value::Double(self.box_of(id)?.1),
            "sizewidth" => Value::Double({
                let (l, _, r, _) = self.box_of(id)?;
                r - l
            }),
            "sizeheight" => Value::Double({
                let (_, b, _, t) = self.box_of(id)?;
                t - b
            }),
            "curve" => match &self.obj(id)?.kind {
                ObjKind::Path(_) => self.intern(Ent::Curve(id)),
                _ => Value::Nothing,
            },
            "fill" => self.intern(Ent::Fill(id)),
            "outline" => self.intern(Ent::Outline(id)),
            "shapes" => match &self.obj(id)?.kind {
                ObjKind::Group(c) => {
                    let ids = c.iter().map(|c| c.id).collect();
                    self.range(ids)
                }
                _ => return Err(VbaError::unsupported("Shapes")),
            },
            "selected" => Value::Bool(self.d.selection.contains(&self.rid(id))),
            "convertocurves" | "converttocurves" => {
                let id = self.rid(id);
                self.begin();
                let out = ops::convert_to_curves(&mut self.d.doc, &[id]);
                if let Some(nid) = out.first() {
                    if *nid != id {
                        self.remap.insert(id, *nid);
                    }
                }
                // a Sub in CorelDRAW: a macro that does `Set x = shp.ConvertToCurves` gets Nothing
                Value::Nothing
            }
            "duplicate" => {
                let (ox, oy) = (arg(0)?.unwrap_or(0.0), arg(1)?.unwrap_or(0.0));
                let id = self.rid(id);
                self.begin();
                let u = self.u();
                let out = ops::duplicate(&mut self.d.doc, &[id], kurbo::Vec2::new(ox * u, -oy * u));
                match out.first() {
                    Some(nid) => self.intern(Ent::Shape(*nid)),
                    None => Value::Nothing,
                }
            }
            "delete" => {
                let id = self.rid(id);
                self.begin();
                self.d.doc.remove(id);
                self.d.selection.retain(|s| *s != id);
                Value::Empty
            }
            "setposition" => {
                let (x, y) = (arg(0)?.unwrap_or(0.0), arg(1)?.unwrap_or(0.0));
                let (fx, fy) = self.rp();
                self.put(id, Some(x), Some(y), fx, fy)?;
                Value::Empty
            }
            "move" => {
                let (dx, dy) = (arg(0)?.unwrap_or(0.0), arg(1)?.unwrap_or(0.0));
                self.begin();
                let (u, id) = (self.u(), self.rid(id));
                self.d.doc.transform_objects(&[id], Affine::translate((dx * u, -dy * u)));
                Value::Empty
            }
            "ordertofront" | "ordertoback" | "orderforwardone" | "orderbackone" => {
                let o = match name {
                    "ordertofront" => Order::ToFront,
                    "ordertoback" => Order::ToBack,
                    "orderforwardone" => Order::ForwardOne,
                    _ => Order::BackOne,
                };
                let id = self.rid(id);
                self.begin();
                ops::reorder(&mut self.d.doc, &[id], o);
                Value::Empty
            }
            // OrderBackOf(Shape): just behind that shape; OrderFrontOf: just in front of it
            "orderbackof" | "orderfrontof" => {
                let other = match a.first() {
                    Some(Value::Obj(h)) => match self.ent(*h) {
                        Some(Ent::Shape(o)) => self.rid(*o),
                        _ => return Err(Value::type_mismatch()),
                    },
                    _ => return Err(Value::type_mismatch()),
                };
                let id = self.rid(id);
                self.begin();
                self.order_next_to(id, other, name == "orderbackof");
                Value::Empty
            }
            // Content.AddToPowerClip Frame
            "addtopowerclip" => {
                let frame = match a.first() {
                    Some(Value::Obj(h)) => match self.ent(*h) {
                        Some(Ent::Shape(o)) => self.rid(*o),
                        _ => return Err(Value::type_mismatch()),
                    },
                    _ => return Err(Value::type_mismatch()),
                };
                let id = self.rid(id);
                if self.d.doc.find(id).is_none() || self.d.doc.find(frame).is_none() {
                    return Err(err_obj());
                }
                self.begin();
                if let Some(pc) = ops::powerclip(&mut self.d.doc, &[id], frame) {
                    if pc != frame {
                        self.remap.insert(frame, pc);
                        self.d.selection.retain(|s| *s != id);
                        for s in self.d.selection.iter_mut() {
                            if *s == frame {
                                *s = pc;
                            }
                        }
                    }
                }
                Value::Empty
            }
            "select" | "addtoselection" => {
                let id = self.rid(id);
                self.begin();
                if name == "select" {
                    self.d.selection.clear();
                }
                if !self.d.selection.contains(&id) {
                    self.d.selection.push(id);
                }
                Value::Empty
            }
            _ => return Err(VbaError::unsupported(name)),
        })
    }

    /// Put `id` just behind (or in front of) `other` in the same list, when both are in the same layer.
    fn order_next_to(&mut self, id: ObjId, other: ObjId, behind: bool) {
        let Some((p, l, _)) = self.d.doc.locate(id) else { return };
        let Some((p2, l2, _)) = self.d.doc.locate(other) else { return };
        if (p, l) != (p2, l2) {
            return;
        }
        let list = &mut self.d.doc.pages[p].layers[l].objects;
        let Some(i) = list.iter().position(|o| o.id == id) else { return };
        let o = list.remove(i);
        let Some(j) = list.iter().position(|o| o.id == other) else {
            list.insert(i, o);
            return;
        };
        list.insert(if behind { j } else { j + 1 }, o);
    }

    fn shape_set(&mut self, id: ObjId, name: &str, v: Value) -> Res<()> {
        match name {
            "centerx" => self.put(id, Some(n(&v)?), None, 0.5, 0.5),
            "positionx" => {
                let fx = self.rp().0;
                self.put(id, Some(n(&v)?), None, fx, 0.5)
            }
            "positiony" => {
                let fy = self.rp().1;
                self.put(id, None, Some(n(&v)?), 0.5, fy)
            }
            "centery" => self.put(id, None, Some(n(&v)?), 0.5, 0.5),
            "name" => {
                self.obj_edit(id)?.name = v.to_str()?;
                Ok(())
            }
            "visible" => {
                self.obj_edit(id)?.visible = v.to_bool()?;
                Ok(())
            }
            _ => Err(VbaError::unsupported(name)),
        }
    }

    fn range_get(&mut self, h: Handle, name: &str, a: &[Value]) -> Res<Value> {
        let ids = self.shape_ids(h)?;
        Ok(match name {
            "count" => Value::Int(ids.len() as i64),
            "" | "item" | "shapes" if !a.is_empty() => {
                let i = a[0].to_i64()?;
                match ids.get((i - 1).max(-1) as usize).filter(|_| i >= 1) {
                    Some(id) => self.intern(Ent::Shape(*id)),
                    None => return Err(VbaError::new(9, "Subscript out of range")),
                }
            }
            "shapes" | "" => self.range(ids),
            "firstshape" => match ids.first() {
                Some(id) => self.intern(Ent::Shape(*id)),
                None => Value::Nothing,
            },
            "lastshape" => match ids.last() {
                Some(id) => self.intern(Ent::Shape(*id)),
                None => Value::Nothing,
            },
            "add" => {
                for v in a {
                    let id = match v {
                        Value::Obj(sh) => match self.ent(*sh) {
                            Some(Ent::Shape(id)) => self.rid(*id),
                            _ => return Err(Value::type_mismatch()),
                        },
                        _ => return Err(Value::type_mismatch()),
                    };
                    if let Some(Ent::Range(i)) = self.ent(h).cloned() {
                        if !self.ranges[i].contains(&id) {
                            self.ranges[i].push(id);
                        }
                    }
                }
                Value::Empty
            }
            "creategroup" | "group" => {
                self.begin();
                match ops::group(&mut self.d.doc, &ids) {
                    Some(g) => {
                        self.d.selection = vec![g];
                        self.intern(Ent::Shape(g))
                    }
                    None => Value::Nothing,
                }
            }
            "delete" => {
                self.begin();
                for id in &ids {
                    self.d.doc.remove(*id);
                }
                self.d.selection.retain(|s| !ids.contains(s));
                Value::Empty
            }
            "move" => {
                let (dx, dy) = (a.first().map(n).transpose()?.unwrap_or(0.0), a.get(1).map(n).transpose()?.unwrap_or(0.0));
                self.begin();
                let u = self.u();
                self.d.doc.transform_objects(&ids, Affine::translate((dx * u, -dy * u)));
                Value::Empty
            }
            "sizewidth" | "sizeheight" | "centerx" | "centery" | "leftx" | "rightx" | "topy" | "bottomy" => {
                let mut acc: Option<(f64, f64, f64, f64)> = None;
                for id in &ids {
                    let b = self.box_of(*id)?;
                    acc = Some(acc.map_or(b, |a| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))));
                }
                let (l, b, r, t) = acc.ok_or_else(err_obj)?;
                Value::Double(match name {
                    "sizewidth" => r - l,
                    "sizeheight" => t - b,
                    "centerx" => (l + r) / 2.0,
                    "centery" => (b + t) / 2.0,
                    "leftx" => l,
                    "rightx" => r,
                    "topy" => t,
                    _ => b,
                })
            }
            "getsize" | "getposition" | "getboundingbox" => {
                let b = self.bbox(&ids)?;
                self.out_call(name, b).unwrap()
            }
            "selectall" | "select" => {
                self.d.selection = ids;
                Value::Empty
            }
            _ => return Err(VbaError::unsupported(name)),
        })
    }

    fn path_of(&self, id: ObjId) -> Res<(&vector_core::path::NodePath, Affine)> {
        let o = self.obj(id)?;
        match &o.kind {
            ObjKind::Path(p) => Ok((p, o.transform)),
            _ => Err(err_obj()),
        }
    }

    fn color_set(&mut self, id: ObjId, outline: bool, c: Color) -> Res<()> {
        let o = self.obj_edit(id)?;
        if outline {
            o.style.outline.color = Some(c);
        } else {
            o.style.fill = Fill::Solid(c);
        }
        Ok(())
    }

    fn color_call(&mut self, id: ObjId, outline: bool, name: &str, a: &[Value]) -> Res<Value> {
        match name {
            "rgbassign" => {
                let v: Vec<i64> = a.iter().take(3).map(|x| x.to_i64()).collect::<Res<_>>()?;
                if v.len() < 3 {
                    return Err(VbaError::new(450, "Wrong number of arguments"));
                }
                let hex = format!("#{:02x}{:02x}{:02x}", v[0].clamp(0, 255), v[1].clamp(0, 255), v[2].clamp(0, 255));
                let c = Color::from_hex(&hex).ok_or_else(|| VbaError::new(5, "Invalid procedure call or argument"))?;
                self.color_set(id, outline, c)?;
                Ok(Value::Empty)
            }
            _ => Err(VbaError::unsupported(name)),
        }
    }
}

impl<'a> Host for CorelHost<'a> {
    fn global(&mut self, name: &str) -> Res<Option<Value>> {
        let l = name.to_ascii_lowercase();
        Ok(Some(match l.as_str() {
            "application" => self.intern(Ent::App),
            "activedocument" => self.intern(Ent::Doc),
            "activepage" => self.intern(Ent::Page),
            "activelayer" => self.intern(Ent::Layer),
            "activeselection" => self.intern(Ent::Selection),
            "activewindow" => self.intern(Ent::App),
            "activeselectionrange" => {
                let ids = self.d.selection.clone();
                self.range(ids)
            }
            "activeshape" => match self.d.selection.first() {
                Some(id) => {
                    let id = *id;
                    self.intern(Ent::Shape(id))
                }
                None => Value::Nothing,
            },
            _ => match super::consts::lookup(&l) {
                Some(v) => Value::Int(v),
                None => return Ok(None),
            },
        }))
    }

    fn get(&mut self, obj: Handle, name: &str, args: &[Value]) -> Res<Value> {
        let l = name.to_ascii_lowercase();
        let name = l.as_str();
        self.outs.clear();
        let ent = self.ent(obj).cloned().ok_or_else(err_obj)?;
        match ent {
            Ent::App => match name {
                "name" => Ok(Value::Str("AnyVector".into())),
                "version" => Ok(Value::Str(env!("CARGO_PKG_VERSION").into())),
                "refresh" => Ok(Value::Empty),
                "activedocument" | "activepage" | "activelayer" | "activeselection" | "activeselectionrange" | "activeshape" => Ok(self.global(name)?.unwrap_or(Value::Nothing)),
                _ => Err(VbaError::unsupported(name)),
            },
            Ent::Doc => match name {
                "activelayer" | "activepage" | "activeshape" => Ok(self.global(name)?.unwrap_or(Value::Nothing)),
                "selection" => Ok(self.intern(Ent::Selection)),
                "selectionrange" => {
                    let ids = self.d.selection.clone();
                    Ok(self.range(ids))
                }
                "createshaperange" => Ok(self.range(vec![])),
                "clearselection" => {
                    self.d.selection.clear();
                    Ok(Value::Empty)
                }
                "unit" => Ok(Value::Int(self.unit)),
                "referencepoint" => Ok(Value::Int(self.ref_point)),
                "begincommandgroup" | "endcommandgroup" => Ok(Value::Empty),
                "name" => Ok(Value::Str(self.d.title.clone())),
                _ => Err(VbaError::unsupported(name)),
            },
            Ent::Page => match name {
                "shapes" if args.is_empty() => Ok(self.range(self.page_shapes())),
                "shapes" | "" => self.range_get(obj, "item", args),
                "activelayer" => Ok(self.intern(Ent::Layer)),
                "getsize" => {
                    let (w, h) = (self.d.page_ref().width / self.u(), self.page_h() / self.u());
                    Ok(self.out_call(name, (0.0, 0.0, w, h)).unwrap())
                }
                "sizewidth" => Ok(Value::Double(self.d.page_ref().width / self.u())),
                "sizeheight" => Ok(Value::Double(self.page_h() / self.u())),
                "name" => Ok(Value::Str(self.d.page_ref().name.clone())),
                _ => Err(VbaError::unsupported(name)),
            },
            Ent::Layer => match name {
                "shapes" if args.is_empty() => Ok(self.range(self.layer_shapes())),
                "shapes" | "" => self.range_get(obj, "item", args),
                "name" => Ok({
                    let (pi, li) = self.d.active_loc();
                    Value::Str(self.d.doc.pages[pi].layers.get(li).map(|l| l.name.clone()).unwrap_or_default())
                }),
                _ => self.layer_call(name, args),
            },
            Ent::Selection | Ent::Range(_) => self.range_get(obj, name, args),
            Ent::Shape(id) => self.shape_get(id, name, args),
            Ent::Curve(id) => match name {
                "nodes" => {
                    let h = self.intern(Ent::Nodes(id));
                    match (&h, args.is_empty()) {
                        (Value::Obj(h), false) => self.get(*h, "item", args),
                        _ => Ok(h),
                    }
                }
                "closed" => Ok(Value::Bool(self.path_of(id)?.0.subpaths.iter().all(|s| s.closed) && !self.path_of(id)?.0.subpaths.is_empty())),
                _ => Err(VbaError::unsupported(name)),
            },
            Ent::Nodes(id) => match name {
                "count" => Ok(Value::Int(self.path_of(id)?.0.node_count() as i64)),
                "first" | "last" | "" | "item" => {
                    let total = self.path_of(id)?.0.node_count();
                    let i = match name {
                        "first" => 1,
                        "last" => total as i64,
                        _ => args.first().ok_or_else(|| VbaError::new(450, "Wrong number of arguments"))?.to_i64()?,
                    };
                    if i < 1 || i as usize > total {
                        return Err(VbaError::new(9, "Subscript out of range"));
                    }
                    // nodes count across the sub-paths, in order
                    let (mut sub, mut k) = (0, i as usize - 1);
                    for (si, s) in self.path_of(id)?.0.subpaths.iter().enumerate() {
                        if k < s.nodes.len() {
                            sub = si;
                            break;
                        }
                        k -= s.nodes.len();
                    }
                    Ok(self.intern(Ent::Node(id, sub, k)))
                }
                _ => Err(VbaError::unsupported(name)),
            },
            Ent::Node(id, sub, k) => {
                let (p, tf) = self.path_of(id)?;
                let node = p.subpaths.get(sub).and_then(|s| s.nodes.get(k)).ok_or_else(err_obj)?;
                let (x, y) = self.from_doc(tf * node.p);
                match name {
                    "positionx" => Ok(Value::Double(x)),
                    "positiony" => Ok(Value::Double(y)),
                    _ => Err(VbaError::unsupported(name)),
                }
            }
            Ent::Fill(id) => match name {
                "uniformcolor" => Ok(self.intern(Ent::Color(id, false))),
                "applynofill" => {
                    self.obj_edit(id)?.style.fill = Fill::None;
                    Ok(Value::Empty)
                }
                _ => Err(VbaError::unsupported(name)),
            },
            Ent::Outline(id) => match name {
                "color" => Ok(self.intern(Ent::Color(id, true))),
                "width" => Ok(Value::Double(self.obj(id)?.style.outline.width / self.u())),
                "setnooutline" => {
                    self.obj_edit(id)?.style.outline.color = None;
                    Ok(Value::Empty)
                }
                _ => Err(VbaError::unsupported(name)),
            },
            Ent::Color(id, outline) => self.color_call(id, outline, name, args),
        }
    }

    fn set(&mut self, obj: Handle, name: &str, _args: &[Value], value: Value) -> Res<()> {
        let l = name.to_ascii_lowercase();
        let name = l.as_str();
        let ent = self.ent(obj).cloned().ok_or_else(err_obj)?;
        match ent {
            Ent::App => match name {
                // speed-up and UI switches of CorelDRAW: nothing to do here
                "optimization" | "eventsenabled" | "preserveselection" | "windowstate" | "visible" | "refresh" => Ok(()),
                _ => Err(VbaError::unsupported(name)),
            },
            Ent::Doc => match name {
                "unit" => {
                    let u = value.to_i64()?;
                    if !(0..=15).contains(&u) {
                        return Err(VbaError::new(5, "Invalid procedure call or argument"));
                    }
                    self.unit = u;
                    Ok(())
                }
                "referencepoint" => {
                    let r = value.to_i64()?;
                    if !(1..=9).contains(&r) {
                        return Err(VbaError::new(5, "Invalid procedure call or argument"));
                    }
                    self.ref_point = r;
                    Ok(())
                }
                "dimensionlevel" => Ok(()),
                _ => Err(VbaError::unsupported(name)),
            },
            Ent::Shape(id) => self.shape_set(id, name, value),
            Ent::Outline(id) if name == "width" => {
                self.begin();
                let w = n(&value)? * self.u();
                self.obj_mut(id)?.style.outline.width = w;
                Ok(())
            }
            _ => Err(VbaError::unsupported(name)),
        }
    }

    fn items(&mut self, obj: Handle) -> Res<Vec<Value>> {
        let ent = self.ent(obj).cloned().ok_or_else(err_obj)?;
        match ent {
            Ent::Nodes(id) => {
                let total = self.path_of(id)?.0.node_count();
                let mut out = vec![];
                for i in 1..=total {
                    out.push(self.get(obj, "item", &[Value::Int(i as i64)])?);
                }
                Ok(out)
            }
            Ent::Range(_) | Ent::Selection | Ent::Page | Ent::Layer | Ent::Shape(_) => {
                let ids = self.shape_ids(obj)?;
                Ok(ids.into_iter().map(|id| self.intern(Ent::Shape(id))).collect())
            }
            _ => Err(VbaError::unsupported("For Each")),
        }
    }

    fn msgbox(&mut self, prompt: &str, buttons: i64, title: &str) -> i64 {
        self.messages.push(prompt.to_string());
        if !self.dialogs || self.mute {
            return 1;
        }
        self.shown += 1;
        if self.shown % 20 == 0 {
            let more = rfd::MessageDialog::new().set_level(rfd::MessageLevel::Warning).set_title("AnyVector").set_description("This macro keeps showing messages. Stop showing them (the macro goes on, answering OK)?").set_buttons(rfd::MessageButtons::YesNo).show();
            if more == rfd::MessageDialogResult::Yes {
                self.mute = true;
                return 1;
            }
        }
        let level = match buttons & 0x70 {
            0x10 => rfd::MessageLevel::Error,
            0x30 => rfd::MessageLevel::Warning,
            _ => rfd::MessageLevel::Info,
        };
        let kind = match buttons & 0x7 {
            1 => rfd::MessageButtons::OkCancel,
            4 => rfd::MessageButtons::YesNo,
            3 => rfd::MessageButtons::YesNoCancel,
            _ => rfd::MessageButtons::Ok,
        };
        let r = rfd::MessageDialog::new().set_level(level).set_title(if title.is_empty() { "AnyVector" } else { title }).set_description(prompt).set_buttons(kind).show();
        match r {
            rfd::MessageDialogResult::Ok => 1,
            rfd::MessageDialogResult::Cancel => 2,
            rfd::MessageDialogResult::Yes => 6,
            rfd::MessageDialogResult::No => 7,
            _ => 1,
        }
    }

    fn input_box(&mut self, prompt: &str, title: &str, default: &str) -> Option<String> {
        if !self.dialogs {
            return None;
        }
        super::inputbox::ask(prompt, if title.is_empty() { "AnyVector" } else { title }, default)
    }

    fn take_outputs(&mut self) -> Vec<Option<Value>> {
        std::mem::take(&mut self.outs)
    }

    fn get_setting(&mut self, app: &str, section: &str, key: &str, default: &str) -> String {
        let k = format!("{}\u{1f}{}\u{1f}{}", app.to_lowercase(), section.to_lowercase(), key.to_lowercase());
        self.settings().get(&k).cloned().unwrap_or_else(|| default.to_string())
    }

    fn save_setting(&mut self, app: &str, section: &str, key: &str, value: &str) {
        let k = format!("{}\u{1f}{}\u{1f}{}", app.to_lowercase(), section.to_lowercase(), key.to_lowercase());
        self.settings().insert(k, value.to_string());
        self.settings_saved();
    }

    fn delete_setting(&mut self, app: &str, section: Option<&str>, key: Option<&str>) {
        let mut pre = format!("{}\u{1f}", app.to_lowercase());
        if let Some(s) = section {
            pre = format!("{pre}{}\u{1f}", s.to_lowercase());
            if let Some(k) = key {
                pre = format!("{pre}{}", k.to_lowercase());
                self.settings().remove(&pre);
                self.settings_saved();
                return;
            }
        }
        self.settings().retain(|k, _| !k.starts_with(&pre));
        self.settings_saved();
    }
}
