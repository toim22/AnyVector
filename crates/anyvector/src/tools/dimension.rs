//! What the Dimension tools draw: the options of the property bar in a new dimension, the same ones
//! in the preview under the pointer and in the object.

use super::*;
use vector_core::dimensions::Spot;
use vector_core::object::{dimension_label, measures_width, DimensionKind, DimensionObj};

/// The dimension the tool draws through `points`.
pub fn drawn(d: &DocView, s: &Settings, tool: ToolId, points: Vec<Point>) -> DimensionObj {
    let kind = match tool {
        ToolId::HvDim => DimensionKind::HorizontalVertical,
        ToolId::AngularDim => DimensionKind::Angular,
        ToolId::SegmentDim => DimensionKind::Segment,
        ToolId::Callout => DimensionKind::Callout,
        _ => DimensionKind::Parallel,
    };
    let angular = kind == DimensionKind::Angular;
    let width = match (kind, points.as_slice()) {
        (DimensionKind::HorizontalVertical, [a, b, p, ..]) => Some(measures_width(*a, *b, *p)),
        _ => None,
    };
    let t = &s.topts;
    DimensionObj {
        kind,
        points,
        text: String::new(),
        precision: if angular { s.angular_precision } else { s.dim_precision } as usize,
        prefix: s.dim_prefix.clone(),
        suffix: s.dim_suffix.clone(),
        show_units: !angular && t.dim_units,
        font: t.dim_font.clone(),
        font_size: t.dim_font_size,
        unit: d.doc.settings.unit,
        leading_zero: t.dim_leading_zero,
        dynamic: t.dim_dynamic,
        ext_gap: t.dim_ext_gap,
        ext_len: t.dim_ext_len,
        arrow: t.dim_arrow,
        callout_shape: t.callout_shape,
        callout_gap: t.callout_gap,
        placement: t.dim_placement,
        text_centered: t.dim_text_centered,
        horizontal_text: t.dim_horizontal_text,
        boxed_text: t.dim_boxed_text,
        links: vec![],
        measures_width: width,
        measure: d.doc.settings.measure(),
    }
}

/// The object of a new dimension.
pub fn object(d: &mut DocView, ts: &ToolState, mut dim: DimensionObj) -> Object {
    if !dim.dynamic {
        dim.text = dimension_label(&dim).0;
    }
    let mut st = ts.new_style();
    st.fill = Fill::Solid(Color::BLACK);
    st.outline.color = Some(Color::BLACK);
    Object::new(d.doc.new_id(), ObjKind::Dimension(dim), Affine::IDENTITY, st)
}

/// Where the pointer of a dimension tool snaps besides the places all tools share (the boxes around
/// the objects and the nodes of curves): what the dimension can be attached to on the objects
/// themselves, turned, in groups or shapes with nodes (#179).
pub fn spot_near(d: &DocView, s: &Settings, tool: ToolId, p: Point) -> Option<(Point, &'static str)> {
    if !matches!(tool, ToolId::ParallelDim | ToolId::HvDim | ToolId::AngularDim | ToolId::Callout) || !attaches(d, s, DimensionKind::Parallel) {
        return None;
    }
    let (at, q) = d.doc.spot_near(d.page, p, d.doc_len(s.snap_radius.max(2.0) as f32))?;
    let label = match at {
        Spot::Frame(uv) => match (uv.x == 0.5, uv.y == 0.5) {
            (true, true) => "Center",
            (false, false) => "Corner",
            _ => "Midpoint",
        },
        _ => "Node",
    };
    Some((q, label))
}

/// Whether Quick Dimensions measures `o`: all but dimensions and connectors.
pub fn measurable(o: &Object) -> bool {
    !matches!(o.kind, ObjKind::Dimension(_) | ObjKind::Connector(_))
}

/// Object ▸ Quick Dimensions (#128): the width of the selection above it and its height at the
/// left, where the values stand clear of it, attached to the objects at its edges.
pub fn quick(d: &mut DocView, s: &Settings, ts: &ToolState) {
    let boxes: Vec<(ObjId, Rect)> = d.doc.find_all(&d.selection).into_iter().filter(|o| measurable(o)).map(|o| (o.id, d.doc.body_box(o))).collect();
    let Some(all) = boxes.iter().map(|b| b.1).reduce(|a, b| a.union(b)) else { return };
    // room for a value between the line and the objects too
    let away = s.topts.dim_font_size * 2.0;
    let least = |v: fn(&Rect) -> f64| boxes.iter().min_by(|a, b| v(&a.1).total_cmp(&v(&b.1))).copied().unwrap_or(boxes[0]);
    let (left, right) = (least(|r| r.x0), least(|r| -r.x1));
    let (top, bottom) = (least(|r| r.y0), least(|r| -r.y1));
    let width = [(left.0, Point::new(left.1.x0, left.1.y0)), (right.0, Point::new(right.1.x1, right.1.y0))];
    let height = [(top.0, Point::new(top.1.x0, top.1.y0)), (bottom.0, Point::new(bottom.1.x0, bottom.1.y1))];
    let mut objs = vec![];
    for (ends, line, size) in [(width, Point::new(all.center().x, all.y0 - away), all.width()), (height, Point::new(all.x0 - away, all.center().y), all.height())] {
        // a straight line has only one of them
        if size < 1e-6 {
            continue;
        }
        let mut dim = drawn(d, s, ToolId::HvDim, vec![ends[0].1, ends[1].1, line]);
        dim.links = ends.iter().map(|(id, p)| d.doc.dimension_link(*id, *p)).collect();
        objs.push(object(d, ts, dim));
    }
    d.add_objects("Quick Dimensions", objs);
}

/// Are the measured points of a new dimension attached to the objects there (#179)? Yes when they
/// were snapped to them; the Segment tool takes them from the object anyway.
pub fn attaches(d: &DocView, s: &Settings, kind: DimensionKind) -> bool {
    let ds = &d.doc.settings;
    kind == DimensionKind::Segment || !ds.snap_off && ds.snap_to_objects && s.snap_to_objects
}
