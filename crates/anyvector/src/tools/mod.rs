//! Tools: state shared by the toolbox, property bar and canvas, plus the operations the
//! property bar and dockers trigger (node editing, corner rounding, text insertion).
//! Pointer interaction lives in `interact`, on-canvas feedback in `overlay`.

pub mod dimension;
pub mod drop;
pub mod extrude;
pub mod font_preview;
pub mod ids;
pub mod ime;
mod interact;
pub mod letters;
pub(crate) mod overlay;
pub mod perspective;
mod shape_edit;
pub mod shapes;

pub use ids::*;
#[cfg(test)]
pub use interact::snap_point_ex;
pub use interact::{constrain_line, envelope_from_shape, handle_input, handle_point, handle_table_keys, handle_text_keys, regen_impacts, table_typing, tick, Input};
pub use overlay::draw_overlay;
pub use shape_edit::{selected_segment, shape_hit, text_spacing_handles, visible_controls, ShapeHit, TextSpacing};

use crate::app::AnyVectorApp;
use crate::docview::DocView;
use crate::settings::Settings;
use kurbo::{Affine, Point, Rect, Vec2};
use std::collections::HashMap;
use vector_core::object::{DistortKind, DropShadow, EllipseShape, PolygonShape};
use vector_core::path::{Node, NodeKind, NodePath, SubPath};
use vector_core::text::{CharFormat, TextAlign, TextObj};
use vector_core::{Color, Fill, ObjId, ObjKind, Object, Outline, Style};

pub use shapes::COMMON_SHAPES;

/// Double-clicking the Rectangle tool in the toolbox, as in CorelDRAW: a rectangle around the
/// selected objects (their bounding box, #135), or with nothing selected the size of the current
/// page (#99), with the style and corners a dragged rectangle gets, in one undo step.
pub fn rectangle_to_bounds(app: &mut AnyVectorApp) {
    app.set_tool(ToolId::Rectangle);
    // taken before the rectangle is added: it becomes the selection
    let Some(r) = app.doc().and_then(|d| d.selection_bounds().filter(|b| b.width() > 0.0 && b.height() > 0.0).or_else(|| d.doc.pages.get(d.page).map(|p| p.rect()))) else { return };
    if r.width() <= 0.0 || r.height() <= 0.0 {
        return;
    }
    let (ts, s) = (&app.ts, &app.settings);
    let Some(d) = app.active.and_then(|i| app.docs.get_mut(i)) else { return };
    let id = d.doc.new_id();
    if let Some(o) = interact::creation_object(ts, s, ToolId::Rectangle, r.origin(), Point::new(r.x1, r.y1), egui::Modifiers::NONE, id) {
        d.add_objects("Create Rectangle", vec![o]);
    }
}

/// Virtual Segment Delete: find the piece a click at the pointer would delete (kept in
/// `ts.hover_cut` and looked for again only when the pointer or the document changed). The
/// overlay shows it and the pointer becomes a hand over it (#119).
pub fn update_hover_cut(app: &mut AnyVectorApp, hovered: bool) {
    let at = app.ts.hover_doc.filter(|_| hovered && app.tool == ToolId::VirtualDelete && app.ts.drag.is_none());
    let (Some(p), Some(d)) = (at, app.doc()) else {
        app.ts.hover_cut = None;
        return;
    };
    let rev = d.history.revision;
    if app.ts.hover_cut.is_some_and(|(q, r, _)| q == p && r == rev) {
        return;
    }
    let piece = vector_core::ops::virtual_cut_at(&d.doc, d.page, p, d.doc_len(5.0)).and_then(|cut| vector_core::ops::virtual_cut_piece(&d.doc, &cut));
    app.ts.hover_cut = Some((p, rev, piece));
}

/// A one-shot "click an object" target set by commands such as PowerClip > Place Inside.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PickTarget {
    PowerClip,
    /// Copy Properties From: which properties to copy.
    CopyProperties { pen: bool, color: bool, fill: bool, text: bool },
    /// Copy Effect / Clone Effect From: the effect (see `Cmd::CloneEffectFrom`), 255 = all.
    CopyEffect { kind: u8, clone: bool },
    FitToPath,
    /// Envelope ▸ Create Envelope From: the object whose shape the envelope takes.
    EnvelopeFrom,
    /// Impact tool ▸ Select inner / outer boundary: the reference object.
    ImpactBoundary { outer: bool },
    /// Order ▸ In Front Of / Behind.
    Order { in_front: bool },
    CopyPowerClip,
    /// Bitmap Mask color selector: the color under the click.
    SampleColor,
    /// Pointillizer ▸ Shape ▸ Custom ▸ Select: a closed curve.
    TileShape,
    /// A docker measuring on the canvas (Transform ▸ Scale portion, Coordinates): two points.
    Measure { first: Option<Point> },
    /// A docker taking a point clicked on the canvas (Coordinates).
    DockerPoint,
    /// A docker taking an object clicked on the canvas (Shape ▸ Weld to, Trim, Intersect with).
    DockerObject,
    /// A blend command waiting for a click (New Path, New Start, New End, Split, Map nodes).
    Blend(crate::blendpath::Pick),
}

/// Kind of interactive transform on the Pick tool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Xform {
    Move,
    /// Handle index 0..8: TL, T, TR, R, BR, B, BL, L.
    Scale(usize),
    Rotate,
    Skew(usize),
    /// Free Transform tool: 0 rotate, 1 reflect, 2 scale, 3 skew around the point clicked.
    Free(u8),
}

/// The pointer drag in progress.
#[derive(Clone, Debug, Default)]
pub enum Drag {
    #[default]
    None,
    Marquee { start: Point },
    /// Object ▸ Create ▸ Pattern Fill: the area the pattern is made from.
    PatternArea { start: Point },
    /// A Comments docker markup being drawn.
    Markup { points: Vec<Point> },
    Lasso { points: Vec<Point> },
    Transform { kind: Xform, start: Point, bb: Rect, ids: Vec<ObjId>, center: Point },
    /// Two-point drags: shapes, text frames, tables, zoom area, crop, knife, effects.
    Create { start: Point },
    Nodes { start: Point, orig: Vec<(ObjId, NodePath)>, moved: bool },
    Control { obj: ObjId, si: usize, ni: usize, incoming: bool, orig: NodePath, moved: bool },
    NodeMarquee { start: Point },
    /// Shape tool: rounding corner `corner` of a rectangle.
    Corner { obj: ObjId, corner: usize, start: Point, orig: [f64; 4], moved: bool },
    /// Shape tool: a node of a polygon or star; the matching nodes follow (#104).
    PolygonNode { obj: ObjId, inner: bool, index: usize, orig: PolygonShape, moved: bool },
    /// Shape tool: the start (`Some(true)`) or end node of an ellipse, pie or arc; `None` for the
    /// one node of a whole ellipse until the drag shows which way the pie opens (#108).
    EllipseNode { obj: ObjId, handle: Option<bool>, orig: EllipseShape, moved: bool },
    /// Shape tool: a segment dragged by its point at `t`: a line moves, a curve bends (#123).
    Segment { obj: ObjId, si: usize, seg: usize, t: f64, start: Point, orig: NodePath, moved: bool },
    /// Shape tool: a spacing handle of a text (#110); `per` is how far the handle goes, along the
    /// text's own x or y, for 1 % of the spacing.
    TextSpacing { obj: ObjId, kind: TextSpacing, start: Point, orig: TextObj, per: f64, moved: bool },
    /// Shape tool: the characters picked, dragged by the node of one of them (#187).
    Letters { start: Point, letters: letters::Move, moved: bool },
    /// Pick tool in rotate mode: moving the rotation center of the selection.
    RotCenter,
    Pan { last: egui::Pos2 },
    /// Guidelines (see `crate::guides`).
    Guide(crate::guides::Grab),
    Stroke { points: Vec<Point>, times: Vec<f64> },
    Brush { last: Point, started: bool },
    Effect { start: Point, obj: ObjId },
    Blend { from: ObjId, start: Point },
    Connector { start: Point, from: Option<(ObjId, Point)> },
    ConnectorEnd { obj: ObjId, is_start: bool },
    Envelope { obj: ObjId, handle: usize, start: Point, orig: [Vec2; 8], moved: bool },
    /// Shape tool: a corner or vanishing point of a perspective (#189).
    Perspective(perspective::Grab),
    /// Extrude tool: a handle of an extrusion, or a new one (#184).
    Extrude(extrude::Grab),
    /// Bézier / Pen: dragging out the handles of the node just placed; `last` is the previous
    /// pointer (Alt moves the node), `cusp` once C was held (the handles stay independent).
    BezierHandle { node: Point, last: Point, cusp: bool },
    /// Table tool: dragging across the cells of a table.
    TableCells { obj: ObjId },
    /// Variable Outline tool: dragging the width of a node (`node` into the profile's nodes).
    VarWidth { obj: ObjId, node: usize, base: Point, normal: Vec2, moved: bool },
    /// Anchor Editing tool: moving an anchor of an object.
    Anchor { obj: ObjId, idx: usize, moved: bool },
    /// Interactive Fill and Transparency tools: moving a part of the vector of a gradient (an
    /// end, a color node, a midpoint, the second axis).
    GradientHandle { obj: ObjId, part: crate::fountain::Part, moved: bool },
}

impl Drag {
    pub fn is_none(&self) -> bool {
        matches!(self, Drag::None)
    }
}

pub struct ToolState {
    pub previous_tool: Option<ToolId>,
    /// The property-bar slider being dragged this frame (its drag's key): the change it makes
    /// joins the drag's undo step (issue 107). Taken by `propbar::edit_sel`.
    pub live_slider: Option<u64>,
    pub parallel_drawing: bool,
    pub parallel_count: u32,
    pub parallel_distance: f64,
    /// The outline of new objects (Outline Pen with nothing selected, kept in
    /// `Settings::default_outline`; see `AnyVectorApp::set_default_outline`).
    pub default_outline: Outline,
    pub lock_ratio: bool,
    pub lock_corners: bool,
    pub crop_rect: Option<Rect>,
    pub common_shape: usize,
    pub elastic: bool,
    pub brush_size: f64,
    pub brush_strength: f64,
    pub auto_close: bool,
    pub media_width: f64,
    pub media_kind: usize,
    /// Artistic Media docker: the stroke the Artistic Media tool draws (preset kind 0).
    pub media_profile: Option<vector_core::style::WidthProfile>,
    /// A color clicked on the canvas for a docker (Bitmap Mask color selector).
    pub picked_color: Option<Color>,
    /// A closed curve clicked on the canvas for a docker (Pointillizer custom tile).
    pub picked_shape: Option<kurbo::BezPath>,
    /// Two points measured on the canvas for a docker (Transform ▸ Scale portion, Coordinates).
    pub picked_segment: Option<(Point, Point)>,
    /// A point clicked on the canvas for a docker (Coordinates).
    pub picked_point: Option<Point>,
    /// An object clicked on the canvas for a docker (Shape ▸ Weld to, Trim, Intersect with).
    pub picked_object: Option<vector_core::ObjId>,
    pub blend_steps: u32,
    pub distort_kind: DistortKind,
    pub text_format: CharFormat,
    pub text_align: TextAlign,
    /// Paragraph settings for the text you create next (Text menu dialogs used with no text selected).
    pub text_para: TextObj,
    pub recent_fonts: Vec<String>,
    pub last_coalesce: f64,
    pub texture_cache: HashMap<String, egui::TextureHandle>,
    pub shaping_op: usize,
    /// The property bar's shaping toggles (Trim, Intersect…): keep the objects that shape the
    /// target, and keep the target's original. The source is kept by default, as CorelDRAW's
    /// property bar Trim does (#118).
    pub leave_source: bool,
    pub leave_target: bool,
    // ---- interaction state
    pub drag: Drag,
    /// Current (snapped) document point of the pointer during a drag.
    pub cur: Point,
    /// Nodes of a curve being drawn (Bézier, Pen, Polyline, B-Spline).
    pub curve: Vec<Node>,
    /// First click of a two-click line (Freehand / 2-point line).
    pub line_start: Option<Point>,
    /// Auto-join: the curve the one being drawn continues, and whether it continues from that
    /// curve's end (`true`) or its start (see [`join_target`]).
    pub join: Option<(ObjId, bool)>,
    /// Points collected by multi-click tools (dimensions, 3-point shapes).
    pub stage: Vec<Point>,
    pub pick_target: Option<PickTarget>,
    pub table_cell: Option<(usize, usize)>,
    /// The other corner of the selected block of cells (Table tool).
    pub table_cell_to: Option<(usize, usize)>,
    /// Object ▸ Create ▸ Pattern Fill waiting for its marquee: type and resolution.
    pub pattern_area: Option<(u8, u8)>,
    /// A Comments docker markup tool waiting for the pointer (see `Comment::mark`), and the
    /// comment it made last (for the docker to take its text).
    pub markup: Option<u8>,
    pub comment_new: Option<u64>,
    /// Fill for new objects (`None` = no fill, as in the original's defaults).
    pub new_fill: Option<Color>,
    pub eyedrop_color: Option<Color>,
    pub eyedrop_attrs: Option<(Style, vector_core::object::Effects)>,
    pub snap_mark: Option<(Point, &'static str)>,
    /// Alignment and dynamic guides shown while snapping to them.
    /// Alignment, margin and dynamic guide lines on screen: (from, to, 0 alignment / 1 margin / 2 dynamic).
    pub guide_lines: Vec<(Point, Point, u8)>,
    pub renderer: vector_render::Renderer,
    /// Text typed at a point before the text object exists: (point, paragraph frame).
    pub pending_text: Option<(Point, Option<Rect>)>,
    pub text_last_edit: f64,
    /// Input method composition for the text typed on the canvas (#147).
    pub ime: ime::ImeState,
    /// The selected text shown in the font pointed at in a font list (#187).
    pub font_preview: font_preview::FontPreview,
    /// The field that had the keyboard when the drawing window was last drawn.
    pub field: Option<egui::Id>,
    pub hover_doc: Option<Point>,
    /// Screen position where the primary button went down, and whether it moved since.
    pub press: Option<egui::Pos2>,
    pub moved: bool,
    pub mods: egui::Modifiers,
    /// Object whose selection state the last press changed (to toggle rotate mode on a second click).
    pub was_selected: bool,
    /// The curve being drawn holds B-spline control points.
    pub bspline: bool,
    /// Right-click during a Pick drag leaves a copy.
    pub copy_on_drop: bool,
    /// The copies Space left during the drag in progress (#130); snapping ignores them.
    pub stamps: Vec<ObjId>,
    /// A right-button drag of the selection in progress (#140).
    pub right_drag: Option<drop::RightGrab>,
    /// A right-button drag that ended: the menu of what to do with it is open (#140).
    pub right_drop: Option<drop::RightDrop>,
    /// Virtual Segment Delete: the piece under the pointer that a click deletes, for the pointer
    /// position and document revision it was found for (#119).
    pub hover_cut: Option<(Point, u64, Option<kurbo::CubicBez>)>,
    /// A Text tool drag selects characters instead of drawing a frame.
    pub text_drag_select: bool,
    /// Free Transform: the center of rotation set on the property bar (`None` = the center).
    pub ft_center: Option<Point>,
    /// Eyedroppers: apply mode (the paint bucket) instead of sampling.
    pub eye_apply: bool,
    pub attr_apply: bool,
    /// Color Eyedropper: picking a color anywhere on the desktop.
    pub desktop_pick: bool,
    /// The object the attributes were sampled from (transformations are copied from it).
    pub eyedrop_source: Option<vector_core::Object>,
    /// LiveSketch: strokes waiting for the timer, and when the last one ended.
    pub ls_pending: Vec<Vec<Point>>,
    pub ls_last: f64,
    /// Variable Outline tool: the selected width node.
    pub vo_node: Option<usize>,
    /// Anchor Editing tool: the selected anchor.
    pub anchor_sel: Option<(ObjId, usize)>,
    /// Interactive Fill tool: the selected color node of a fountain fill (see `crate::fountain`),
    /// and the kind of fountain fill chosen last, which new ones get.
    pub fill_node: Option<(ObjId, usize)>,
    pub fill_kind: vector_core::style::GradientKind,
    /// Shape tool: 0 move nodes, 1 stretch and scale them, 2 rotate and skew them.
    pub node_mode: u8,
    /// Mesh Fill: the next click samples the color of the selected nodes.
    pub mesh_sample: bool,
    /// Crop tool: rotation of the crop area (degrees).
    pub crop_angle: f64,
    /// Successive dimensioning: the end of the last dimension and its label offset.
    pub dim_chain: Option<(Point, Vec2)>,
    /// Impact tool: the inner boundary (outline) and the outer boundary (bounding box).
    pub impact_inner: Option<kurbo::BezPath>,
    pub impact_outer: Option<Rect>,
}

impl Default for ToolState {
    fn default() -> Self {
        ToolState {
            previous_tool: None,
            live_slider: None,
            parallel_drawing: false,
            parallel_count: 1,
            parallel_distance: 7.2,
            default_outline: Outline::default(),
            lock_ratio: false,
            lock_corners: true,
            crop_rect: None,
            common_shape: 0,
            elastic: false,
            brush_size: 18.0,
            brush_strength: 50.0,
            auto_close: false,
            media_width: 7.2,
            media_kind: 0,
            media_profile: None,
            picked_color: None,
            picked_shape: None,
            picked_segment: None,
            picked_point: None,
            picked_object: None,
            blend_steps: 20,
            distort_kind: DistortKind::PushPull,
            text_format: CharFormat::default(),
            text_align: TextAlign::Left,
            text_para: TextObj::artistic("", CharFormat::default()),
            recent_fonts: vec![],
            last_coalesce: -10.0,
            texture_cache: HashMap::new(),
            shaping_op: 0,
            leave_source: true,
            leave_target: false,
            drag: Drag::None,
            cur: Point::ZERO,
            curve: vec![],
            line_start: None,
            join: None,
            stage: vec![],
            pick_target: None,
            table_cell: None,
            table_cell_to: None,
            pattern_area: None,
            markup: None,
            comment_new: None,
            new_fill: None,
            eyedrop_color: None,
            eyedrop_attrs: None,
            snap_mark: None,
            guide_lines: vec![],
            renderer: vector_render::Renderer::new(),
            pending_text: None,
            text_last_edit: -10.0,
            ime: Default::default(),
            font_preview: Default::default(),
            field: None,
            hover_doc: None,
            press: None,
            moved: false,
            mods: egui::Modifiers::NONE,
            was_selected: false,
            bspline: false,
            copy_on_drop: false,
            stamps: vec![],
            right_drag: None,
            right_drop: None,
            hover_cut: None,
            text_drag_select: false,
            ft_center: None,
            eye_apply: false,
            attr_apply: false,
            desktop_pick: false,
            eyedrop_source: None,
            ls_pending: vec![],
            ls_last: 0.0,
            vo_node: None,
            anchor_sel: None,
            fill_node: None,
            fill_kind: vector_core::style::GradientKind::Linear,
            node_mode: 0,
            mesh_sample: false,
            crop_angle: 0.0,
            dim_chain: None,
            impact_inner: None,
            impact_outer: None,
        }
    }
}

impl ToolState {
    /// The selected block of cells of table `t`.
    pub fn table_range(&self, t: &vector_core::object::TableObj) -> Option<vector_core::object::CellRange> {
        range_of(t, self.table_cell, self.table_cell_to)
    }
    /// Move the selected cells after rows or columns were inserted before them.
    pub fn shift_cells(&mut self, (dr, dc): (usize, usize)) {
        for c in [&mut self.table_cell, &mut self.table_cell_to].into_iter().flatten() {
            c.0 += dr;
            c.1 += dc;
        }
    }
    /// Status bar hint for a tool, adapted to what is in progress.
    pub fn hint(&self, t: ToolId) -> String {
        if let Some(m) = self.markup {
            return if m == 0 { "Click to place a note (Esc to cancel)" } else { "Drag to draw the markup (Esc to cancel)" }.into();
        }
        if let Some(p) = self.pick_target {
            return match p {
                PickTarget::PowerClip => "Click the frame object to place the selection inside it (Esc to cancel)",
                PickTarget::CopyProperties { .. } => "Click the object to copy properties from (Esc to cancel)",
                PickTarget::CopyEffect { .. } => "Click the object to copy the effect from (Esc to cancel)",
                PickTarget::Order { in_front: true } => "Click the object to place the selection in front of (Esc to cancel)",
                PickTarget::Order { in_front: false } => "Click the object to place the selection behind (Esc to cancel)",
                PickTarget::CopyPowerClip => "Click the PowerClip to copy the contents from (Esc to cancel)",
                PickTarget::FitToPath => "Click the path to fit the text to (Esc to cancel)",
                PickTarget::EnvelopeFrom => "Click the object whose shape the envelope takes (Esc to cancel)",
                PickTarget::ImpactBoundary { outer: false } => "Click the object that makes the inner boundary (Esc to cancel)",
                PickTarget::ImpactBoundary { outer: true } => "Click the object that makes the outer boundary (Esc to cancel)",
                PickTarget::SampleColor => "Click a color in the bitmap (Esc to cancel)",
                PickTarget::TileShape => "Click the closed curve to use as the tile (Esc to cancel)",
                PickTarget::Measure { first: None } => "Click the first point (Esc to cancel)",
                PickTarget::Measure { first: Some(_) } => "Click the second point (Esc to cancel)",
                PickTarget::DockerPoint => "Click a point on the page (Esc to cancel)",
                PickTarget::DockerObject => "Click the target object (Esc to cancel)",
                PickTarget::Blend(b) => crate::blendpath::hint(b),
            }
            .into();
        }
        match t {
            ToolId::Bezier | ToolId::Pen if matches!(self.drag, Drag::BezierHandle { .. }) => "Drag to set the curve handles; hold C for a cusp node, Ctrl to constrain the angle, Alt to move the node".into(),
            ToolId::Bezier | ToolId::Pen | ToolId::Polyline | ToolId::BSpline if !self.curve.is_empty() => "Click to add nodes, drag to set curve handles; double-click, Enter or Space to finish; click the first node to close".into(),
            ToolId::ThreePointCurve | ToolId::Rect3 | ToolId::Ellipse3 if self.stage.len() == 2 => "Move the pointer to set the shape, then click".into(),
            ToolId::ParallelDim | ToolId::HvDim | ToolId::SegmentDim if !self.stage.is_empty() => "Click to place the dimension line and text".into(),
            ToolId::AngularDim if !self.stage.is_empty() => "Click the second and third points, then place the text".into(),
            ToolId::Callout if !self.stage.is_empty() => "Click to place the elbow, then click to place the text".into(),
            ToolId::Crop if self.crop_rect.is_some() => "Double-click inside the crop area or press Enter to crop; Esc to cancel".into(),
            ToolId::ColorEyedropper if self.eyedrop_color.is_some() => "Click objects to apply the sampled color (right-click: outline); Shift+click to sample again".into(),
            ToolId::AttributesEyedropper if self.eyedrop_attrs.is_some() => "Click objects to apply the sampled attributes; Shift+click to sample again".into(),
            _ => info(t).hint.to_string(),
        }
    }

    pub fn is_busy(&self) -> bool {
        !self.drag.is_none() || !self.curve.is_empty() || self.crop_rect.is_some() || self.line_start.is_some() || !self.stage.is_empty() || self.pick_target.is_some() || self.pending_text.is_some() || self.pattern_area.is_some() || self.markup.is_some()
    }

    pub fn cancel(&mut self) {
        self.drag = Drag::None;
        self.curve.clear();
        self.crop_rect = None;
        self.crop_angle = 0.0;
        self.line_start = None;
        self.join = None;
        self.stage.clear();
        self.pick_target = None;
        self.pending_text = None;
        self.pattern_area = None;
        self.markup = None;
        self.snap_mark = None;
        self.guide_lines.clear();
        self.press = None;
        self.bspline = false;
        self.copy_on_drop = false;
        self.stamps.clear();
        self.right_drag = None;
        self.right_drop = None;
        self.dim_chain = None;
        self.fill_node = None;
    }

    /// Style for newly drawn objects.
    pub fn new_style(&self) -> Style {
        Style {
            fill: self.new_fill.map(Fill::Solid).unwrap_or(Fill::None),
            outline: self.default_outline.clone(),
            ..Default::default()
        }
    }
}

/// Finish whatever the active tool has in progress (curve being drawn, crop marquee...).
pub fn finish(ts: &mut ToolState, d: &mut DocView, _settings: &Settings) {
    // drop the duplicate node a double-click leaves at the end
    if ts.curve.len() >= 2 {
        let n = ts.curve.len();
        if (ts.curve[n - 1].p - ts.curve[n - 2].p).hypot() < d.doc_len(3.0) {
            ts.curve.pop();
        }
    }
    if ts.curve.len() >= 2 {
        let nodes = std::mem::take(&mut ts.curve);
        if ts.bspline {
            let pts: Vec<Point> = nodes.iter().map(|n| n.p).collect();
            add_curve(ts, d, interact::bspline_path(&pts, false), "Create B-Spline");
        } else {
            commit_curve(ts, d, nodes, false, "Create Curve");
        }
    }
    ts.bspline = false;
    ts.curve.clear();
    if let Some(r) = ts.crop_rect.take() {
        let page = d.page;
        let ids = d.selection.clone();
        let angle = ts.crop_angle;
        d.modify("Crop", |doc, sel| {
            if angle.abs() > 1e-9 {
                // a rotated crop area: turn the drawing so the area is upright, crop, turn back
                let all = |doc: &vector_core::Document| -> Vec<ObjId> { doc.pages[page].layers.iter().filter(|l| !l.locked).flat_map(|l| l.objects.iter().map(|o| o.id)).collect() };
                let ids0 = all(doc);
                doc.transform_objects(&ids0, Affine::rotate_about(-angle.to_radians(), r.center()));
                ops_crop(doc, page, &ids, r);
                let ids1 = all(doc);
                doc.transform_objects(&ids1, Affine::rotate_about(angle.to_radians(), r.center()));
            } else {
                ops_crop(doc, page, &ids, r);
            }
            sel.clear();
        });
    }
    if let Some(te) = d.text_edit.take() {
        // remove empty text objects
        if let Some(o) = d.doc.find(te.obj) {
            if let ObjKind::Text(t) = &o.kind {
                if t.content.is_empty() {
                    d.doc.remove(te.obj);
                    d.selection.retain(|x| *x != te.obj);
                    d.history.touch();
                }
            }
        }
    }
    ts.cancel();
}

fn ops_crop(doc: &mut vector_core::Document, page: usize, ids: &[ObjId], r: Rect) {
    let ids: Vec<ObjId> = if ids.is_empty() { doc.pages[page].layers.iter().filter(|l| !l.locked).flat_map(|l| l.objects.iter().map(|o| o.id)).collect() } else { ids.to_vec() };
    vector_core::ops::crop(doc, page, &ids, r);
}

/// Add a drawn curve (plus parallel copies when Parallel Drawing is on).
pub fn add_curve(ts: &ToolState, d: &mut DocView, np: NodePath, label: &str) {
    if np.is_empty() || np.node_count() < 2 {
        return;
    }
    let mut objs = vec![];
    let id = d.doc.new_id();
    let mut style = ts.new_style();
    if !np.is_closed() {
        style.fill = Fill::None;
    }
    let base = Object::new(id, ObjKind::Path(np.clone()), Affine::IDENTITY, style.clone());
    if ts.parallel_drawing {
        let bp = np.to_bez();
        for k in 1..=ts.parallel_count.max(1) {
            for sign in [1.0, -1.0] {
                let off = vector_core::geom::offset_path(&bp, sign * ts.parallel_distance * k as f64, kurbo::Join::Round);
                if off.elements().is_empty() {
                    continue;
                }
                let pid = d.doc.new_id();
                objs.push(Object::new(pid, ObjKind::Path(NodePath::from_bez(&off)), Affine::IDENTITY, style.clone()));
            }
        }
    }
    objs.insert(0, base);
    d.add_objects(label, objs);
}

/// Freehand / Bézier tool ▸ Auto-join: the end of the selected curve that a new curve started
/// at `p` continues, as (curve, `true` for its end / `false` for its start, the end node).
///
/// As CorelDRAW's `CBezierCore::CanWeJoinToSelected` with `CheckAJPoints`: exactly one object is
/// selected, it is a curve whose first and last nodes are open, and `p` is closer than the
/// Auto-join distance (Options ▸ Freehand/Bézier tool, in screen pixels) to its first node
/// (tested first) or its last node.
pub fn join_target(d: &DocView, p: Point, reach_px: f64) -> Option<(ObjId, bool, Point)> {
    let [id] = d.selection[..] else { return None };
    let o = d.doc.find(id)?;
    if o.locked || !o.visible || o.perspective_map().is_some() {
        return None;
    }
    let ObjKind::Path(np) = &o.kind else { return None };
    let (first, last) = (np.subpaths.first()?, np.subpaths.last()?);
    if first.closed || last.closed || first.nodes.is_empty() || last.nodes.is_empty() {
        return None;
    }
    let (s, e) = (o.transform * first.nodes[0].p, o.transform * last.nodes[last.nodes.len() - 1].p);
    let at = d.to_screen(p);
    let near = |q: Point| ((d.to_screen(q) - at).length() as f64) < reach_px;
    if near(s) {
        Some((id, false, s))
    } else if near(e) {
        Some((id, true, e))
    } else {
        None
    }
}

/// The other end of the subpath a joined curve continues: where ending the new part closes it.
pub fn joined_far_end(d: &DocView, (id, at_end): (ObjId, bool)) -> Option<Point> {
    let o = d.doc.find(id)?;
    let ObjKind::Path(np) = &o.kind else { return None };
    let sp = if at_end { np.subpaths.last()? } else { np.subpaths.first()? };
    let n = if at_end { sp.nodes.first()? } else { sp.nodes.last()? };
    Some(o.transform * n.p)
}

/// Continue curve `id` with `nodes` (document coordinates, starting at the end node it joins at)
/// as one undo step. `at_end`: the nodes continue the last subpath from its last node, otherwise
/// the first subpath from its first node. `close` closes that subpath; a last new node on the
/// subpath's other end merges into it. Returns false when there is no such curve.
pub fn append_to_curve(d: &mut DocView, id: ObjId, at_end: bool, nodes: Vec<Node>, close: bool, label: &str) -> bool {
    let Some(o) = d.doc.find(id) else { return false };
    let ok = match &o.kind {
        ObjKind::Path(np) => np.subpaths.first().is_some_and(|s| !s.nodes.is_empty()) && np.subpaths.last().is_some_and(|s| !s.nodes.is_empty()),
        _ => false,
    };
    if !ok || nodes.len() < 2 {
        return false;
    }
    let inv = o.transform.inverse();
    let mut add = SubPath {
        nodes: nodes
            .into_iter()
            .map(|mut n| {
                n.p = inv * n.p;
                n.c_in = inv * n.c_in;
                n.c_out = inv * n.c_out;
                n
            })
            .collect(),
        closed: false,
    };
    // the new nodes run away from the joined end; at the start of the curve they must run into it
    if !at_end {
        add.reverse();
    }
    // "the same point", in the curve's own units
    let same = |a: Point, b: Point| (a - b).hypot() <= 1e-6 * (1.0 + a.to_vec2().hypot());
    d.modify(label, |doc, sel| {
        let Some(o) = doc.find_mut(id) else { return };
        let ObjKind::Path(np) = &mut o.kind else { return };
        let Some(sp) = (if at_end { np.subpaths.last_mut() } else { np.subpaths.first_mut() }) else { return };
        let mut new = add.nodes;
        // no trivial closed shape (CorelDRAW's WouldProduceATrivialClosedShape): closing needs
        // three nodes once the new nodes on the curve's ends are merged into them
        let far = if at_end { sp.nodes[0].p } else { sp.nodes[sp.nodes.len() - 1].p };
        let on_far = if at_end { new.last() } else { new.first() }.is_some_and(|n| same(n.p, far));
        let close = close && sp.nodes.len() + new.len() - 1 - on_far as usize >= 3;
        if at_end {
            // the first new node is the joined end node: it starts the new segments
            let j = new.remove(0);
            let l = sp.nodes.last_mut().unwrap();
            l.c_out = j.c_out;
            l.line_out = j.line_out;
            l.kind = NodeKind::Cusp;
            if close {
                if on_far {
                    let n = new.pop().unwrap();
                    sp.nodes[0].c_in = n.c_in;
                    sp.nodes[0].kind = NodeKind::Cusp;
                } else if let Some(n) = new.last_mut() {
                    n.line_out = true;
                }
            }
            sp.nodes.extend(new);
        } else {
            // the last new node is the joined start node: it ends the new segments
            let j = new.pop().unwrap();
            sp.nodes[0].c_in = j.c_in;
            sp.nodes[0].kind = NodeKind::Cusp;
            if close {
                let l = sp.nodes.len() - 1;
                if on_far {
                    let n = new.remove(0);
                    sp.nodes[l].c_out = n.c_out;
                    sp.nodes[l].line_out = n.line_out;
                    sp.nodes[l].kind = NodeKind::Cusp;
                } else {
                    sp.nodes[l].line_out = true;
                }
            }
            new.extend(sp.nodes.drain(..));
            sp.nodes = new;
        }
        sp.closed |= close;
        *sel = vec![id];
    });
    true
}

/// Commit the open curve a drawing tool made (document coordinates): continue the curve it was
/// joined to (Auto-join), or add it as a new curve. `closed` closes it.
pub fn commit_curve(ts: &mut ToolState, d: &mut DocView, mut nodes: Vec<Node>, closed: bool, label: &str) {
    if let Some((id, at_end)) = ts.join.take() {
        if append_to_curve(d, id, at_end, nodes.clone(), closed, label) {
            return;
        }
    }
    if closed {
        if let Some(l) = nodes.last_mut() {
            if l.c_out == l.p {
                l.line_out = true;
            }
        }
    }
    add_curve(ts, d, NodePath { subpaths: vec![SubPath { nodes, closed }] }, label);
}

pub fn default_shadow(inner: bool) -> DropShadow {
    DropShadow { offset: Vec2::new(6.0, 6.0), feather: 8.0, color: Color::BLACK, opacity: 50.0, inner, ..Default::default() }
}

/// What Alt+click selects among the objects at the pointer (`under`, topmost first), as in
/// CorelDRAW (#139): the object under the lowest selected one, the top one again after the
/// bottom one; with none of them selected, the one under the top one. With `add` (Shift+Alt) the
/// next one down that isn't selected yet (`None` when all of them are).
pub fn alt_pick(under: &[ObjId], selection: &[ObjId], add: bool) -> Option<ObjId> {
    let n = under.len();
    if n == 0 {
        return None;
    }
    let next = under.iter().rposition(|id| selection.contains(id)).map_or(1.min(n - 1), |i| i + 1);
    if !add {
        return Some(under[next % n]);
    }
    (0..n).map(|k| under[(next + k) % n]).find(|id| !selection.contains(id))
}

// ------------------------------------------------------------------------------------------
// Node editing (Shape tool)
// ------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum NodeOp {
    Add,
    Delete,
    Join,
    Break,
    ToLine,
    ToCurve,
    Cusp,
    Smooth,
    Symmetric,
    Reverse,
    ExtendClose,
    Close,
    Extract,
    Reduce,
    SelectAll,
    Elastic,
}

/// Selected nodes of curves grouped by object: (object, [(subpath, node)]). Those of a text's
/// characters are in `letters::picked`.
fn nodes_by_object(d: &DocView) -> Vec<(ObjId, Vec<(usize, usize)>)> {
    let mut out: Vec<(ObjId, Vec<(usize, usize)>)> = vec![];
    for (id, si, ni) in &d.node_sel {
        match out.iter_mut().find(|(o, _)| o == id) {
            Some(e) => e.1.push((*si, *ni)),
            None => out.push((*id, vec![(*si, *ni)])),
        }
    }
    out.retain(|(id, _)| !matches!(d.doc.find(*id).map(|o| &o.kind), Some(ObjKind::Text(_))));
    out
}

/// The curve objects the Shape tool operates on (selected paths).
fn selected_paths(d: &DocView) -> Vec<ObjId> {
    d.selection.iter().copied().filter(|id| d.doc.find(*id).is_some_and(|o| matches!(o.kind, ObjKind::Path(_)) && o.perspective_map().is_none())).collect()
}

pub fn node_op(app: &mut AnyVectorApp, op: NodeOp) {
    if op == NodeOp::Elastic {
        app.ts.elastic = !app.ts.elastic;
        return;
    }
    if op == NodeOp::Delete && matches!(app.ts.drag, Drag::Letters { .. }) {
        // (a drag that goes on would put them back)
        app.ts.drag = Drag::None;
    }
    let Some(d) = app.doc_mut() else { return };
    // characters picked in a text (#187)
    if op == NodeOp::Delete && letters::delete(d) {
        return;
    }
    let groups = nodes_by_object(d);
    let paths = selected_paths(d);
    match op {
        NodeOp::SelectAll => {
            d.node_sel.clear();
            for id in d.selection.clone() {
                let chars = d.doc.find(id).map(|o| letters::nodes(d, o)).unwrap_or_default();
                d.node_sel.extend(chars.into_iter().map(|(i, _)| (id, 0, i)));
            }
            for id in &paths {
                if let Some(ObjKind::Path(np)) = d.doc.find(*id).map(|o| &o.kind) {
                    for (si, sp) in np.subpaths.iter().enumerate() {
                        for ni in 0..sp.nodes.len() {
                            d.node_sel.push((*id, si, ni));
                        }
                    }
                }
            }
        }
        NodeOp::Reverse | NodeOp::Close | NodeOp::Reduce => {
            if paths.is_empty() {
                return;
            }
            let label = match op {
                NodeOp::Reverse => "Reverse Direction",
                NodeOp::Close => "Close Curve",
                _ => "Reduce Nodes",
            };
            d.modify(label, |doc, _| {
                for id in &paths {
                    doc.nodes_reordered(*id);
                    if let Some(o) = doc.find_mut(*id) {
                        if let ObjKind::Path(np) = &mut o.kind {
                            match op {
                                NodeOp::Reverse => np.reverse(),
                                NodeOp::Close => np.close_all(),
                                _ => np.reduce(0.5),
                            }
                        }
                    }
                }
            });
            d.node_sel.clear();
        }
        _ => {
            // no node selected: the segment clicked (#122)
            let seg = if groups.is_empty() { selected_segment(d) } else { None };
            if let Some((id, si, sg)) = seg {
                if matches!(op, NodeOp::Add | NodeOp::Delete | NodeOp::ToLine | NodeOp::ToCurve) {
                    segment_op(d, op, id, si, sg);
                    d.cache.key = 0;
                    return;
                }
            }
            // the other node commands act on the segment's two nodes
            let seg_nodes = seg.and_then(|(id, si, sg)| match &d.doc.find(id)?.kind {
                ObjKind::Path(np) => np.segment_nodes(si, sg).map(|(a, b)| (id, vec![a, b])),
                _ => None,
            });
            let groups = match seg_nodes {
                Some(g) => vec![g],
                None => groups,
            };
            if groups.is_empty() {
                return;
            }
            let label = match op {
                NodeOp::Add => "Add Nodes",
                NodeOp::Delete => "Delete Nodes",
                NodeOp::Join => "Join Nodes",
                NodeOp::Break => "Break Curve",
                NodeOp::ToLine => "To Line",
                NodeOp::ToCurve => "To Curve",
                NodeOp::Cusp => "Cusp",
                NodeOp::Smooth => "Smooth",
                NodeOp::Symmetric => "Symmetrical",
                NodeOp::ExtendClose => "Extend Curve to Close",
                _ => "Extract Subpath",
            };
            let mut new_sel = vec![];
            d.modify(label, |doc, sel| {
                for (id, refs) in &groups {
                    doc.nodes_reordered(*id);
                    let Some(o) = doc.find_mut(*id) else { continue };
                    let transform = o.transform;
                    let style = o.style.clone();
                    let ObjKind::Path(np) = &mut o.kind else { continue };
                    match op {
                        NodeOp::Add => {
                            // a node in the middle of the segment between two selected nodes, or of
                            // each segment leaving a selected node (#123); the new nodes stay
                            // selected so `+` again keeps adding
                            new_sel.extend(np.add_nodes(refs).into_iter().map(|(a, b)| (*id, a, b)));
                        }
                        NodeOp::Delete => np.delete_nodes(refs),
                        NodeOp::Join => {
                            if refs.len() == 2 {
                                np.join_nodes(refs[0], refs[1]);
                            }
                        }
                        NodeOp::ExtendClose => {
                            if refs.len() == 2 {
                                np.extend_to_close(refs[0], refs[1]);
                            }
                        }
                        NodeOp::Break => {
                            let mut rs = refs.clone();
                            rs.sort();
                            for r in rs.into_iter().rev() {
                                np.break_at(r);
                            }
                        }
                        NodeOp::ToLine | NodeOp::ToCurve => {
                            for r in refs {
                                np.set_segment_line(*r, op == NodeOp::ToLine);
                            }
                        }
                        NodeOp::Cusp | NodeOp::Smooth | NodeOp::Symmetric => {
                            let k = match op {
                                NodeOp::Cusp => NodeKind::Cusp,
                                NodeOp::Smooth => NodeKind::Smooth,
                                _ => NodeKind::Symmetric,
                            };
                            for r in refs {
                                np.set_node_kind(*r, k);
                            }
                        }
                        _ => {
                            // Extract subpath: move the subpaths of the selected nodes into new objects
                            let mut sis: Vec<usize> = refs.iter().map(|r| r.0).collect();
                            sis.sort();
                            sis.dedup();
                            if sis.len() >= np.subpaths.len() {
                                continue;
                            }
                            let mut extracted = vec![];
                            for si in sis.into_iter().rev() {
                                extracted.push(np.subpaths.remove(si));
                            }
                            let loc = doc.locate(*id);
                            for sp in extracted {
                                let nid = doc.new_id();
                                let no = Object::new(nid, ObjKind::Path(NodePath { subpaths: vec![sp] }), transform, style.clone());
                                if let Some((p, l, _)) = loc {
                                    doc.pages[p].layers[l].objects.push(no);
                                }
                                sel.push(nid);
                            }
                            continue;
                        }
                    }
                }
            });
            d.node_sel = new_sel;
            d.seg_sel = None;
        }
    }
    d.cache.key = 0;
}

/// Add Node, Delete, To Line and To Curve on the segment clicked with the Shape tool (#122).
fn segment_op(d: &mut DocView, op: NodeOp, id: ObjId, si: usize, seg: usize) {
    let label = match op {
        NodeOp::Add => "Add Node",
        NodeOp::Delete => "Delete Segment",
        NodeOp::ToLine => "To Line",
        _ => "To Curve",
    };
    let mut added = None;
    d.modify(label, |doc, _| {
        doc.nodes_reordered(id);
        let Some(ObjKind::Path(np)) = doc.find_mut(id).map(|o| &mut o.kind) else { return };
        match op {
            NodeOp::Add => added = np.insert_node(si, seg, 0.5),
            NodeOp::Delete => {
                np.delete_segment(si, seg);
                // nothing left of the curve: it goes (as with Virtual Segment Delete)
                if np.subpaths.iter().all(|s| s.nodes.len() < 2) {
                    let _ = doc.remove(id);
                }
            }
            _ => np.set_segment_line((si, seg), op == NodeOp::ToLine),
        }
    });
    if matches!(op, NodeOp::Add | NodeOp::Delete) {
        d.seg_sel = None;
        d.node_sel = added.map(|(a, b)| vec![(id, a, b)]).unwrap_or_default();
    }
}

/// Move the selected nodes by a document-space offset (arrow-key nudge with the Shape tool).
pub fn nudge_nodes(app: &mut AnyVectorApp, delta: Vec2) {
    let Some(d) = app.doc_mut() else { return };
    let groups = nodes_by_object(d);
    let letters = letters::Move::of(d);
    // no node selected: the segment clicked is nudged as a drag moves it (#122, #142)
    if groups.is_empty() && letters.is_none() {
        if let Some((id, si, seg)) = selected_segment(d) {
            nudge_segment(d, id, si, seg, delta);
        }
        return;
    }
    d.modify("Move Nodes", |doc, _| {
        for (id, refs) in &groups {
            if let Some(o) = doc.find_mut(*id) {
                let inv = o.transform.inverse();
                let ld = inv * Point::new(delta.x, delta.y) - inv * Point::ZERO;
                if let ObjKind::Path(np) = &mut o.kind {
                    move_nodes(np, refs, ld);
                }
            }
        }
        if let Some(m) = &letters {
            m.shift(doc, delta, false);
        }
    });
}

/// Arrow-key nudge of the segment clicked with the Shape tool, as in CorelDRAW: a straight
/// segment moves with both its nodes; a curved one bends, its middle moving by the nudge while
/// its nodes stay where they are (#142). One undo step per press.
fn nudge_segment(d: &mut DocView, id: ObjId, si: usize, seg: usize, delta: Vec2) {
    let Some(ObjKind::Path(np)) = d.doc.find(id).map(|o| &o.kind) else { return };
    let line = np.node((si, seg)).is_none_or(|n| n.line_out);
    d.modify(if line { "Move Segment" } else { "Edit Curve" }, |doc, _| {
        let Some(o) = doc.find_mut(id) else { return };
        let inv = o.transform.inverse();
        let ld = inv * Point::new(delta.x, delta.y) - inv * Point::ZERO;
        if let ObjKind::Path(np) = &mut o.kind {
            if line {
                np.move_segment(si, seg, ld);
            } else {
                np.bend_segment(si, seg, 0.5, ld);
            }
        }
    });
}

/// Move nodes (and their control points) by a local offset.
pub fn move_nodes(np: &mut NodePath, refs: &[(usize, usize)], d: Vec2) {
    for r in refs {
        if let Some(n) = np.node_mut(*r) {
            n.p += d;
            n.c_in += d;
            n.c_out += d;
        }
    }
}

/// Round / scallop / chamfer the sharp corners of a curve.
/// `kind`: 0 = round (fillet), 1 = scallop, 2 = chamfer. A chamfer with `ab` cuts A along the
/// segment arriving at the corner and B along the one leaving it (the Corners docker's distances).
pub fn round_corners_ex(np: &NodePath, r: f64, kind: usize, ab: Option<(f64, f64)>) -> NodePath {
    if r <= 0.0 && ab.is_none() {
        return np.clone();
    }
    let mut out = NodePath::new();
    for sp in &np.subpaths {
        let n = sp.nodes.len();
        if n < 3 {
            out.subpaths.push(sp.clone());
            continue;
        }
        let mut nodes: Vec<Node> = vec![];
        for i in 0..n {
            let node = sp.nodes[i];
            let first_or_last = !sp.closed && (i == 0 || i == n - 1);
            let prev = sp.nodes[(i + n - 1) % n];
            let next = sp.nodes[(i + 1) % n];
            let line_in = prev.line_out || (prev.c_out == prev.p && node.c_in == node.p);
            let line_out = node.line_out || (node.c_out == node.p && next.c_in == next.p);
            if first_or_last || node.kind != NodeKind::Cusp || !line_in || !line_out {
                nodes.push(node);
                continue;
            }
            let din = prev.p - node.p;
            let dout = next.p - node.p;
            let (lin, lout) = (din.hypot(), dout.hypot());
            if lin < 1e-6 || lout < 1e-6 {
                nodes.push(node);
                continue;
            }
            let angle = (din.dot(dout) / (lin * lout)).clamp(-1.0, 1.0).acos();
            if angle > std::f64::consts::PI - 0.01 {
                nodes.push(node);
                continue;
            }
            // distance from the corner to the tangent points
            let t = (r / (angle / 2.0).tan()).min(lin * 0.5).min(lout * 0.5);
            let (ta, tb) = match ab {
                Some((da, db)) if kind == 2 => (da.min(lin * 0.5), db.min(lout * 0.5)),
                _ => (t, t),
            };
            if ta <= 0.0 || tb <= 0.0 {
                nodes.push(node);
                continue;
            }
            let a = node.p + din * (ta / lin);
            let b = node.p + dout * (tb / lout);
            let mut na = Node::corner(a);
            let mut nb = Node::corner(b);
            match kind {
                2 => {
                    na.line_out = true;
                }
                1 => {
                    // scallop: concave arc bulging towards the corner's inside
                    let k = 0.55;
                    let mirror = Point::new(a.x + b.x - node.p.x, a.y + b.y - node.p.y);
                    na.c_out = a + (mirror - a) * k;
                    nb.c_in = b + (mirror - b) * k;
                    na.line_out = false;
                }
                _ => {
                    let k = 4.0 / 3.0 * ((std::f64::consts::PI - angle) / 4.0).tan();
                    let ka = (t * k).min(t);
                    na.c_out = a + (node.p - a) * (ka / t.max(1e-9));
                    nb.c_in = b + (node.p - b) * (ka / t.max(1e-9));
                    na.line_out = false;
                }
            }
            nb.line_out = node.line_out;
            nb.c_out = b;
            nodes.push(na);
            nodes.push(nb);
        }
        out.subpaths.push(SubPath { nodes, closed: sp.closed });
    }
    out
}

/// Insert text: into the text being edited, or as a new artistic text object at the page center.
pub fn insert_text(app: &mut AnyVectorApp, s: &str, font: Option<&str>) {
    insert_text_at(app, s, font, None);
}

/// Insert text at the caret, or as new artistic text centered on `at` (the page center).
pub fn insert_text_at(app: &mut AnyVectorApp, s: &str, font: Option<&str>, at: Option<Point>) {
    if !app.has_doc() {
        app.new_default_document();
    }
    let mut fmt = app.ts.text_format.clone();
    if let Some(f) = font {
        fmt.font = f.to_string();
    }
    let fill = app.ts.new_fill;
    let para = app.ts.text_para.clone();
    let Some(d) = app.doc_mut() else { return };
    if let Some(te) = d.text_edit.clone() {
        let caret = te.caret.min(te.anchor);
        let end = te.caret.max(te.anchor);
        let id = te.obj;
        d.modify("Insert Text", |doc, _| {
            if let Some(o) = doc.find_mut(id) {
                if let ObjKind::Text(t) = &mut o.kind {
                    if end > caret {
                        t.delete(caret, end);
                    }
                    t.insert(caret, s);
                    if font.is_some() {
                        let n = s.chars().count();
                        let f = fmt.font.clone();
                        t.apply_format(caret, caret + n, |cf| cf.font = f.clone());
                    }
                }
            }
        });
        let n = s.chars().count();
        if let Some(te) = d.text_edit.as_mut() {
            te.caret = caret + n;
            te.anchor = te.caret;
        }
        return;
    }
    let c = at.unwrap_or_else(|| d.page_ref().rect().center());
    let id = d.doc.new_id();
    let mut style = Style::text_default();
    if let Some(f) = fill {
        style.fill = Fill::Solid(f);
    }
    let mut t = TextObj::artistic(s, fmt);
    crate::dialogs::text::apply_defaults(&mut t, &para);
    let mut o = Object::new(id, ObjKind::Text(t), Affine::IDENTITY, style);
    let b = o.bounds();
    o.transform = Affine::translate(c - b.center());
    d.add_objects("Insert Text", vec![o]);
}

/// The block of cells from `a` to `b` (or the cell `a`), when they are in the table.
pub fn range_of(t: &vector_core::object::TableObj, a: Option<(usize, usize)>, b: Option<(usize, usize)>) -> Option<vector_core::object::CellRange> {
    let a = a.filter(|a| a.0 < t.rows && a.1 < t.cols)?;
    let b = b.filter(|b| b.0 < t.rows && b.1 < t.cols).unwrap_or(a);
    Some(t.range(a, b))
}

/// The Shape tool nodes of a rectangle, in its own coordinates, with the corner each one
/// rounds (0 top-left, then clockwise): a square corner shows its node at the corner, a rounded
/// one shows two where the rounding meets the sides, as in CorelDRAW.
pub fn rect_corner_nodes(r: &vector_core::object::RectShape) -> Vec<(usize, Point)> {
    let mut out = vec![];
    for k in 0..4 {
        let (c, inx, iny) = rect_corner_dirs(r, k);
        let rad = r.radii[k];
        if rad <= 1e-9 {
            out.push((k, c));
        } else {
            out.push((k, c + inx * rad));
            out.push((k, c + iny * rad));
        }
    }
    out
}

/// A rectangle corner (in its own coordinates) and the directions along its two sides,
/// into the rectangle.
pub fn rect_corner_dirs(r: &vector_core::object::RectShape, k: usize) -> (Point, Vec2, Vec2) {
    let (w, h) = (r.w, r.h);
    let c = [Point::new(0.0, 0.0), Point::new(w, 0.0), Point::new(w, h), Point::new(0.0, h)][k % 4];
    let sx = if c.x == 0.0 { 1.0 } else { -1.0 } * w.signum();
    let sy = if c.y == 0.0 { 1.0 } else { -1.0 } * h.signum();
    (c, Vec2::new(sx, 0.0), Vec2::new(0.0, sy))
}

/// The corner size after dragging a node of corner `k` from `start` to `cur` (rectangle
/// coordinates): the node slides along the sides, so the size grows by how far the pointer moved
/// along them into the rectangle, as in CorelDRAW.
pub fn rect_corner_drag(r: &vector_core::object::RectShape, k: usize, orig: f64, start: Point, cur: Point) -> f64 {
    let (_, inx, iny) = rect_corner_dirs(r, k);
    let dv = cur - start;
    let along = dv.dot(inx).abs().max(dv.dot(iny).abs());
    let into = if dv.dot(inx) + dv.dot(iny) >= 0.0 { along } else { -along };
    let maxr = r.w.abs().min(r.h.abs()) / 2.0;
    (orig + into).clamp(0.0, maxr)
}
