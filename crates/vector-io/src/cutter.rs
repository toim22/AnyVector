//! Shared geometry for sign-making and CAD output (HPGL plotter files, DXF and device plugins):
//! the paths a cutter or plotter would follow, each with its color and layer.
//!
//! Everything is taken from the visible, printable layers of one page, in document points with
//! the y axis pointing down (page coordinates). Text is converted to curves (glyph outlines),
//! groups, blends, symbols and PowerClips are opened up (PowerClip contents end at the frame),
//! contour effects add their steps, and bitmaps are skipped since they cannot be cut.

use kurbo::{Affine, BezPath, Point, Rect, Shape};
use vector_core::color::{Color, NamedColor};
use vector_core::contour;
use vector_core::document::Document;
use vector_core::geom;
use vector_core::object::{callout_outline, contour_rings, dimension_text, ObjKind, Object};
use vector_core::text::{self, TextAlign, TextObj};
use vector_core::ObjId;

/// One object's geometry and colors.
#[derive(Clone, Debug)]
pub struct CutShape {
    /// Page coordinates (points, y down).
    pub path: BezPath,
    /// The outline color, when the outline is visible.
    pub outline: Option<Color>,
    /// The outline width in points (0 = hairline).
    pub outline_width: f64,
    /// The main fill color, when the object is filled.
    pub fill: Option<Color>,
    /// The name of the layer the object is on.
    pub layer: String,
}

/// What to do with objects that have a fill but no outline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum FillHandling {
    /// Export outlines only: objects without an outline are left out.
    #[default]
    OutlinesOnly,
    /// Objects without an outline but with a fill are exported as their outline, in the fill
    /// color.
    FilledAsOutline,
}

/// A flattened path for a cutter or plotter: straight segments only.
#[derive(Clone, Debug, PartialEq)]
pub struct CutPolyline {
    /// Page coordinates (points, y down). A closed polyline does not repeat its first point.
    pub points: Vec<Point>,
    pub closed: bool,
    /// The color the path is drawn or cut with (outline color, or fill color for filled
    /// objects exported as outlines).
    pub color: Color,
    pub layer: String,
}

impl CutPolyline {
    /// Whether it is a cut line for print-and-cut, in the CutContour color.
    pub fn is_cut_contour(&self) -> bool {
        (self.color.r, self.color.g, self.color.b) == (CUT_CONTOUR.r, CUT_CONTOUR.g, CUT_CONTOUR.b)
    }
}

pub use vector_core::color::{CUT_CONTOUR, CUT_CONTOUR_NAME};

/// The CutContour spot color (see [`NamedColor::cut_contour`]).
pub fn cut_contour() -> NamedColor {
    NamedColor::cut_contour()
}

/// The geometry of a page (all visible, printable layers), or only of the top-level objects in
/// `only` when it is given.
pub fn collect(doc: &Document, page: usize, only: Option<&[ObjId]>) -> Vec<CutShape> {
    let mut out = vec![];
    for (_, _, l) in doc.layers_on_page(page) {
        if !l.visible || !l.printable {
            continue;
        }
        for o in &l.objects {
            if only.is_some_and(|ids| !ids.contains(&o.id)) {
                continue;
            }
            let o = doc.object_on_page(o, page);
            shapes(doc, &o, &l.name, &mut out, false);
        }
    }
    out
}

/// The shapes of an object; with `images`, a bitmap gives its frame (filled white).
fn shapes(doc: &Document, o: &Object, layer: &str, out: &mut Vec<CutShape>, images: bool) {
    if !o.visible || !o.printable {
        return;
    }
    if let Some(c) = contour::drawn(o) {
        let (filled, line) = (contour::start_fill(o).is_some(), contour::start_outline(o));
        for (path, fill, outline) in contour_rings(o, c) {
            out.push(CutShape { path, outline: outline.filter(|_| line.is_some()), outline_width: line.map_or(0.0, |l| l.width), fill: fill.main_color().filter(|_| filled), layer: layer.into() });
        }
    }
    match &o.kind {
        ObjKind::Group(children) => children.iter().for_each(|c| shapes(doc, c, layer, out, images)),
        ObjKind::PowerClip { frame, contents } => {
            shapes(doc, frame, layer, out, images);
            let mut inside = vec![];
            contents.iter().for_each(|c| shapes(doc, c, layer, &mut inside, images));
            if !inside.is_empty() {
                let clip = Clip::new(&frame.world_path(), o.clips_even_odd());
                out.extend(inside.into_iter().filter_map(|s| clip.cut(s)));
            }
        }
        ObjKind::Dimension(d) => {
            // the lines, the value where the program draws it, and the shape around a callout's text
            let color = o.style.outline.color.filter(|c| c.a > 0).unwrap_or(Color::BLACK);
            let value = o.transform * dimension_text(d).path();
            let around = (!value.elements().is_empty()).then(|| callout_outline(d, value.bounding_box())).flatten();
            for (i, path) in [Some(o.world_path()), around, Some(value)].into_iter().enumerate() {
                if let Some(path) = path.filter(|p| !p.elements().is_empty()) {
                    // (a value has no outline: its edge is cut along, as that of the lines)
                    out.push(CutShape { path, outline: Some(color), outline_width: if i < 2 { o.style.outline.width } else { 0.0 }, fill: (i == 2).then_some(color), layer: layer.into() });
                }
            }
        }
        ObjKind::Table(t) => {
            let line = |path: BezPath, outline: Option<Color>, outline_width: f64, fill: Option<Color>| CutShape { path: o.transform * path, outline, outline_width, fill, layer: layer.into() };
            let area = Rect::new(0.0, 0.0, t.width(), t.height()).to_path(0.1);
            if let Some(c) = o.style.fill.main_color().filter(|c| c.a > 0) {
                out.push(line(area, None, 0.0, Some(c)));
            }
            let mut borders = BezPath::new();
            for (r, c) in t.anchors() {
                let (cell, frame) = (t.cell(r, c), t.cell_box(r, c).to_path(0.1));
                if let Some(f) = cell.fill.filter(|f| f.a > 0) {
                    out.push(line(frame.clone(), None, 0.0, Some(f)));
                }
                if !cell.text.is_empty() {
                    let at = t.text_rect(r, c);
                    let mut text = TextObj::paragraph(&cell.text, at.width().max(1.0), at.height().max(1.0), t.text_format.clone());
                    text.align = TextAlign::Left;
                    let path = Affine::translate((at.x0, at.y0)) * text::layout(&text).to_path();
                    let color = t.text_format.color.unwrap_or(Color::BLACK);
                    // (what doesn't fit into the cell doesn't show)
                    out.extend(Clip::new(&(o.transform * frame.clone()), false).cut(line(path, Some(color), 0.0, Some(color))));
                }
                borders.extend(frame);
            }
            if t.border.a > 0 && t.border_width > 0.0 {
                out.push(line(if t.spacing.is_some() { borders } else { t.grid_path() }, Some(t.border), t.border_width, None));
            }
        }
        ObjKind::Blend(b) => b.stacked(&vector_core::object::blend_steps(b, || 0)).into_iter().for_each(|x| shapes(doc, x, layer, out, images)),
        ObjKind::Symbol(sid) => {
            if let Some(def) = doc.symbols.iter().find(|s| s.id == *sid) {
                for c in &def.objects {
                    let mut c2 = c.clone();
                    c2.apply_transform(o.transform);
                    shapes(doc, &c2, layer, out, images);
                }
            }
        }
        ObjKind::Image(_) => {
            if images {
                out.push(CutShape { path: o.world_path(), outline: None, outline_width: 0.0, fill: Some(Color::WHITE), layer: layer.into() });
            }
        }
        _ => {
            let path = o.world_path();
            if path.elements().is_empty() {
                return;
            }
            let outline = o.style.outline.color.filter(|c| c.a > 0);
            let fill = o.style.fill.main_color().filter(|c| c.a > 0);
            out.push(CutShape { path, outline, outline_width: o.style.outline.width, fill, layer: layer.into() });
        }
    }
}

/// The area inside the frame of a PowerClip or a table cell.
struct Clip {
    path: BezPath,
    area: geom::Contours,
    even_odd: bool,
    bounds: Rect,
}

impl Clip {
    /// How far the pieces may lie beside the curves they are cut from, in points.
    const TOLERANCE: f64 = 0.01;

    fn new(path: &BezPath, even_odd: bool) -> Clip {
        Clip { path: path.clone(), area: geom::filled_area(path, even_odd, Self::TOLERANCE), even_odd, bounds: path.bounding_box() }
    }

    /// The part of a shape inside. A filled shape gets the frame's edge where it is cut off, a line ends there.
    fn cut(&self, mut s: CutShape) -> Option<CutShape> {
        let b = s.path.bounding_box();
        if !self.bounds.inflate(1e-6, 1e-6).overlaps(b.inflate(1e-6, 1e-6)) {
            return None;
        }
        let edges = geom::flatten_polylines(&self.path, Self::TOLERANCE);
        // wholly inside: its curves stay curves
        let lines = geom::flatten_polylines(&s.path, Self::TOLERANCE);
        let pieces: Vec<Vec<(Vec<Point>, bool)>> = lines.iter().map(|(pts, closed)| self.pieces(pts, *closed, &edges)).collect();
        if pieces.iter().zip(&lines).all(|(p, l)| matches!(p.as_slice(), [(_, whole)] if *whole) && l.0.len() > 1) {
            return Some(s);
        }
        s.path = if s.fill.is_some() {
            geom::contours_to_bez(&geom::overlay_areas(&geom::filled_area(&s.path, false, Self::TOLERANCE), &self.area, geom::BoolOp::Intersect))
        } else {
            let mut path = BezPath::new();
            for (pts, whole) in pieces.iter().flatten() {
                path.move_to(pts[0]);
                pts[1..].iter().for_each(|p| path.line_to(*p));
                if *whole && pts.len() > 2 && pts[0] == pts[pts.len() - 1] {
                    path.close_path();
                }
            }
            path
        };
        (!s.path.elements().is_empty()).then_some(s)
    }

    /// The pieces of a line inside, each with whether it is the whole line.
    fn pieces(&self, pts: &[Point], closed: bool, edges: &[(Vec<Point>, bool)]) -> Vec<(Vec<Point>, bool)> {
        let mut pts = pts.to_vec();
        if closed && pts.first() != pts.last() {
            pts.push(pts[0]);
        }
        let mut out: Vec<(Vec<Point>, bool)> = vec![];
        let (mut now, mut left) = (vec![], false);
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let mut cuts = vec![0.0, 1.0];
            let seg = Rect::from_points(a, b).inflate(1e-6, 1e-6);
            for (e, _) in edges {
                for i in 0..e.len() {
                    let (c, d) = (e[i], e[(i + 1) % e.len()]);
                    if c != d && seg.overlaps(Rect::from_points(c, d).inflate(1e-6, 1e-6)) {
                        cuts.extend(geom::seg_intersect(a, b, c, d).map(|(t, _, _)| t.clamp(0.0, 1.0)));
                    }
                }
            }
            cuts.sort_by(f64::total_cmp);
            cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
            for t in cuts.windows(2) {
                let (p, q) = (a.lerp(b, t[0]), a.lerp(b, t[1]));
                if geom::contains(&self.path, p.midpoint(q), self.even_odd) {
                    if now.is_empty() {
                        now.push(p);
                    }
                    now.push(q);
                } else {
                    left = true;
                    if !now.is_empty() {
                        out.push((std::mem::take(&mut now), false));
                    }
                }
            }
        }
        if !now.is_empty() {
            // a closed line that starts inside: its last piece runs on into its first
            match out.first_mut().filter(|f| closed && left && f.0[0] == pts[0]) {
                Some(first) => {
                    now.extend(first.0.drain(..).skip(1));
                    first.0 = now;
                }
                None => out.push((now, !left)),
            }
        }
        out
    }
}

/// The color a shape is output with, or `None` when it is left out.
pub fn shape_color(s: &CutShape, fills: FillHandling) -> Option<Color> {
    match (s.outline, fills) {
        (Some(c), _) => Some(c),
        (None, FillHandling::FilledAsOutline) => s.fill,
        (None, FillHandling::OutlinesOnly) => None,
    }
}

/// Flatten a path into polylines of at least two distinct points: (points, closed). A subpath
/// that ends where it starts counts as closed, and a closed polyline does not repeat its first
/// point.
pub fn polylines(path: &BezPath, tolerance: f64) -> Vec<(Vec<Point>, bool)> {
    let same = |a: &Point, b: &Point| (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6;
    let mut out = vec![];
    for (mut points, mut closed) in geom::flatten_polylines(path, tolerance.max(0.001)) {
        points.dedup_by(|a, b| same(a, b));
        if points.len() > 2 && same(&points[0], &points[points.len() - 1]) {
            points.pop();
            closed = true;
        }
        if points.len() >= 2 {
            let closed = closed && points.len() > 2;
            out.push((points, closed));
        }
    }
    out
}

/// Flatten shapes into polylines whose segments stay within `tolerance` points of the curves.
pub fn flatten(shapes: &[CutShape], fills: FillHandling, tolerance: f64) -> Vec<CutPolyline> {
    let mut out = vec![];
    for s in shapes {
        let Some(color) = shape_color(s, fills) else { continue };
        for (points, closed) in polylines(&s.path, tolerance) {
            out.push(CutPolyline { points, closed, color, layer: s.layer.clone() });
        }
    }
    out
}

/// The polylines of a page (or of the top-level objects in `only`), ready for a cutter.
pub fn page_polylines(doc: &Document, page: usize, only: Option<&[ObjId]>, fills: FillHandling, tolerance: f64) -> Vec<CutPolyline> {
    flatten(&collect(doc, page, only), fills, tolerance)
}

/// The cut line around objects for print-and-cut: the outside edge of everything they cover
/// (fills, outlines, text and bitmap frames), grown by `offset` points. With `outer_only`, holes
/// are dropped so the cutter follows the outside only.
pub fn contour_for_cutting(doc: &Document, objects: &[&Object], offset: f64, outer_only: bool) -> BezPath {
    let mut found = vec![];
    for o in objects {
        shapes(doc, o, "", &mut found, true);
    }
    let mut areas = vec![];
    for s in &found {
        let closed = s.path.elements().iter().any(|e| matches!(e, kurbo::PathEl::ClosePath)) || polylines(&s.path, 0.5).iter().all(|(_, c)| *c);
        if closed && s.fill.is_some() {
            areas.push(s.path.clone());
        }
        if s.outline.is_some() {
            areas.push(geom::stroke_to_path(&s.path, s.outline_width.max(0.25), kurbo::Join::Round, kurbo::Cap::Round, &[]));
        }
    }
    if areas.is_empty() {
        return BezPath::new();
    }
    let all: BezPath = areas.iter().flat_map(|p| p.elements().iter().copied()).collect();
    let mut edge = geom::simplify_self(&all);
    if offset.abs() > 1e-9 {
        edge = geom::offset_path(&edge, offset, kurbo::Join::Round);
    }
    if !outer_only {
        return edge;
    }
    let parts = geom::subpaths(&edge);
    let mut out = BezPath::new();
    for (i, p) in parts.iter().enumerate() {
        let Some(start) = p.elements().first().and_then(|e| match e {
            kurbo::PathEl::MoveTo(a) => Some(*a),
            _ => None,
        }) else {
            continue;
        };
        let inside_other = parts.iter().enumerate().any(|(j, q)| j != i && geom::path_area(q).abs() > geom::path_area(p).abs() && geom::contains(q, start, false));
        if !inside_other {
            out.extend(p.elements().iter().copied());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use vector_core::object::{EllipseKind, EllipseShape, RectShape};
    use vector_core::{Fill, Style};

    fn circle(doc: &mut Document, r: f64) -> Object {
        let e = EllipseShape { w: 2.0 * r, h: 2.0 * r, kind: EllipseKind::Ellipse, start: 90.0, end: 90.0, clockwise: false };
        Object::new(doc.new_id(), ObjKind::Ellipse(e), Affine::translate((100.0, 100.0)), Style::default())
    }

    fn rect(doc: &mut Document, x: f64, y: f64, w: f64, h: f64) -> Object {
        let r = RectShape { w, h, radii: [0.0; 4], corner: Default::default() };
        Object::new(doc.new_id(), ObjKind::Rect(r), Affine::translate((x, y)), Style::default())
    }

    /// The contents of a PowerClip were sent whole.
    #[test]
    fn the_contents_of_a_powerclip_end_at_its_frame() {
        let mut doc = Document::new(400.0, 400.0);
        let frame = rect(&mut doc, 100.0, 100.0, 100.0, 100.0);
        let (over, inside, outside) = (rect(&mut doc, 50.0, 120.0, 200.0, 40.0), rect(&mut doc, 110.0, 110.0, 20.0, 5.0), rect(&mut doc, 300.0, 300.0, 20.0, 20.0));
        let mut filled = rect(&mut doc, 150.0, 170.0, 200.0, 10.0);
        filled.style.fill = Fill::Solid(Color::BLACK);
        let clip = Object::new(doc.new_id(), ObjKind::PowerClip { frame: Box::new(frame), contents: vec![over, inside, outside, filled] }, Affine::IDENTITY, Style::default());
        doc.pages[0].layers[0].objects.push(clip);
        let shapes = collect(&doc, 0, None);
        let boxes: Vec<[i64; 4]> = shapes.iter().map(|s| s.path.bounding_box()).map(|b| [b.x0, b.y0, b.x1, b.y1].map(|v| v.round() as i64)).collect();
        assert_eq!(boxes, [[100, 100, 200, 200], [100, 120, 200, 160], [110, 110, 130, 115], [150, 170, 200, 180]]);
        // an outline is open where the frame cuts it, a filled shape runs along the frame
        let closed = |i: usize| polylines(&shapes[i].path, 0.1).iter().map(|l| l.1).collect::<Vec<_>>();
        assert_eq!((closed(1), closed(2), closed(3)), (vec![false, false], vec![true], vec![true]));
    }

    /// A closed line that starts inside the frame isn't torn at its start.
    #[test]
    fn a_clipped_line_is_whole_at_its_start() {
        let mut doc = Document::new(400.0, 400.0);
        let frame = rect(&mut doc, 100.0, 100.0, 100.0, 100.0).world_path();
        let line = rect(&mut doc, 150.0, 150.0, 100.0, 20.0).world_path();
        let s = Clip::new(&frame, false).cut(CutShape { path: line, outline: Some(Color::BLACK), outline_width: 1.0, fill: None, layer: String::new() }).unwrap();
        assert_eq!(polylines(&s.path, 0.1).len(), 1);
    }

    /// Dimensions and tables gave their lines only.
    #[test]
    fn dimension_values_and_table_texts_are_cut_too() {
        let mut doc = Document::new(400.0, 400.0);
        let mut t = vector_core::object::TableObj::new(2, 2, 200.0, 100.0);
        let empty = Object::new(doc.new_id(), ObjKind::Table(t.clone()), Affine::translate((50.0, 50.0)), Style::default());
        t.cells[0].text = "Total".into();
        let table = Object::new(doc.new_id(), ObjKind::Table(t), Affine::translate((50.0, 50.0)), Style::default());
        let mut lines = |o: Object| {
            doc.pages[0].layers[0].objects = vec![o];
            page_polylines(&doc, 0, None, FillHandling::OutlinesOnly, 0.1).len()
        };
        let (without, with) = (lines(empty), lines(table));
        assert!(without > 0 && with > without + 4, "{without} {with}");
    }

    #[test]
    fn flattening_stays_within_tolerance() {
        let mut doc = Document::new(400.0, 400.0);
        let r = 72.0;
        let o = circle(&mut doc, r);
        doc.pages[0].layers[0].objects.push(o);
        let shapes = collect(&doc, 0, None);
        let center = Point::new(100.0 + r, 100.0 + r);
        let mut counts = vec![];
        for tol in [1.0, 0.25, 0.01] {
            let lines = flatten(&shapes, FillHandling::OutlinesOnly, tol);
            assert_eq!(lines.len(), 1);
            let pl = &lines[0];
            assert!(pl.closed);
            let n = pl.points.len();
            counts.push(n);
            for i in 0..n {
                let (a, b) = (pl.points[i], pl.points[(i + 1) % n]);
                // vertices lie on the circle (the ellipse is a cubic approximation, so allow a
                // hair) and chord midpoints are no farther than the tolerance from it
                assert!(((a - center).hypot() - r).abs() < 0.05, "vertex off the curve");
                let mid = a.midpoint(b);
                assert!(r - (mid - center).hypot() <= tol + 0.05, "segment deviates more than {tol}");
            }
        }
        assert!(counts[0] < counts[1] && counts[1] < counts[2], "finer tolerance gives more points: {counts:?}");
    }

    #[test]
    fn fill_handling() {
        let mut doc = Document::new(400.0, 400.0);
        let mut o = circle(&mut doc, 10.0);
        o.style.outline.color = None;
        o.style.fill = Fill::Solid(Color::RED);
        doc.pages[0].layers[0].objects.push(o);
        assert!(page_polylines(&doc, 0, None, FillHandling::OutlinesOnly, 0.1).is_empty());
        let v = page_polylines(&doc, 0, None, FillHandling::FilledAsOutline, 0.1);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].color, Color::RED);
        assert_eq!(v[0].layer, doc.pages[0].layers[0].name);
    }

    #[test]
    fn contour_for_cutting_surrounds_the_artwork() {
        use kurbo::Shape;
        let mut doc = Document::new(400.0, 400.0);
        // a ring (outline only, 4 pt wide) and a filled square apart from it
        let mut ring = circle(&mut doc, 20.0);
        ring.style.outline.width = 4.0;
        ring.style.fill = Fill::None;
        let sq = vector_core::path::polyline(&[Point::new(200.0, 100.0), Point::new(240.0, 100.0), Point::new(240.0, 140.0), Point::new(200.0, 140.0)], true);
        let mut st = Style::filled(Color::RED);
        st.outline.color = None;
        let sq = Object::new(doc.new_id(), ObjKind::Path(sq), Affine::IDENTITY, st);
        let p = contour_for_cutting(&doc, &[&ring, &sq], 3.0, true);
        let parts = geom::subpaths(&p);
        assert_eq!(parts.len(), 2, "one cut line around each, the ring's hole dropped");
        let bb = p.bounding_box();
        // the ring reaches 22 pt from its center (half the outline), plus the 3 pt offset
        assert!((bb.x0 - (120.0 - 25.0)).abs() < 0.5, "{bb:?}");
        assert!((bb.x1 - 243.0).abs() < 0.5, "{bb:?}");
        let with_holes = contour_for_cutting(&doc, &[&ring, &sq], 3.0, false);
        assert_eq!(geom::subpaths(&with_holes).len(), 3);
    }

    #[test]
    fn hidden_and_non_printing_layers_are_skipped() {
        let mut doc = Document::new(400.0, 400.0);
        let o = circle(&mut doc, 10.0);
        doc.pages[0].layers[0].objects.push(o);
        doc.pages[0].layers[0].printable = false;
        assert!(collect(&doc, 0, None).is_empty());
    }
}
