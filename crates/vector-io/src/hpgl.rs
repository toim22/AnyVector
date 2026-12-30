//! HPGL plotter file export (`.plt`, `.hgl`) for vinyl cutters and pen plotters.
//!
//! Curves are flattened to polylines within the curve resolution, text is output as its glyph
//! outlines, and each color is drawn with its own pen (`SP`). Coordinates are in plotter units
//! (1016 per inch by default) with the origin at the bottom left and y pointing up, the way
//! plotters count. Only outlines are exported unless filled objects are asked for, which are
//! then cut along their edge. For a drag knife the lines can be led round corners, cut on past
//! their start and put in order (see [`crate::knife`]).

use crate::cutter::{self, CutPolyline, FillHandling};
use crate::knife::{self, Knife};
use crate::Result;
use kurbo::{Point, Rect};
use std::fmt::Write;
use std::path::Path;
use vector_core::color::Color;
use vector_core::document::Document;
use vector_core::ObjId;

/// Where the plotter origin (0,0) is put.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum HpglOrigin {
    /// The bottom left corner of the page.
    #[default]
    PageBottomLeft,
    /// The center of the page.
    PageCenter,
    /// The bottom left corner of the exported objects (no material wasted on a cutter).
    ObjectsBottomLeft,
}

impl HpglOrigin {
    pub const ALL: [HpglOrigin; 3] = [HpglOrigin::PageBottomLeft, HpglOrigin::PageCenter, HpglOrigin::ObjectsBottomLeft];
    pub fn name(self) -> &'static str {
        match self {
            HpglOrigin::PageBottomLeft => "Bottom left of page",
            HpglOrigin::PageCenter => "Page center",
            HpglOrigin::ObjectsBottomLeft => "Bottom left of objects",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HpglOptions {
    pub page: usize,
    /// Export only these top-level objects (the selection); `None` = the whole page.
    pub only: Option<Vec<ObjId>>,
    /// Export only the lines in the CutContour color.
    pub cut_contour_only: bool,
    /// Plotter units per inch (1016 for HP-GL).
    pub units_per_inch: f64,
    /// Curve resolution: the largest distance, in points, between a curve and the straight
    /// segments that replace it.
    pub tolerance: f64,
    /// Scale factor (1 = 100%).
    pub scale: f64,
    pub origin: HpglOrigin,
    pub fills: FillHandling,
    /// Pen per color. Colors not listed get the next free pen in the order they first appear.
    pub pens: Vec<(Color, u16)>,
    /// Everything with pen 1: a cutter has one knife.
    pub one_pen: bool,
    /// Pen velocity (`VS`, cm/s); `None` leaves the plotter's own.
    pub velocity: Option<u32>,
    /// Pen or knife force (`FS`, grams); `None` leaves the plotter's own.
    pub force: Option<u32>,
    pub knife: Knife,
    /// How often the drawing is put side by side, and the gap between two of them in points.
    pub copies: u32,
    pub gap: f64,
}

impl Default for HpglOptions {
    fn default() -> Self {
        HpglOptions {
            page: 0,
            only: None,
            cut_contour_only: false,
            units_per_inch: 1016.0,
            // 0.004 inch, the usual curve resolution of cutters
            tolerance: 0.004 * 72.0,
            scale: 1.0,
            origin: HpglOrigin::PageBottomLeft,
            fills: FillHandling::OutlinesOnly,
            pens: vec![],
            one_pen: false,
            velocity: None,
            force: None,
            knife: Knife::default(),
            copies: 1,
            gap: 0.0,
        }
    }
}

/// The distinct colors of the polylines in order of appearance, each with its pen: the pen in
/// `pens` when the color is listed there, otherwise the lowest pen number not yet used.
pub fn assign_pens(lines: &[CutPolyline], pens: &[(Color, u16)]) -> Vec<(Color, u16)> {
    let mut out: Vec<(Color, u16)> = vec![];
    for l in lines {
        if out.iter().any(|(c, _)| *c == l.color) {
            continue;
        }
        let pen = match pens.iter().find(|(c, _)| *c == l.color) {
            Some((_, p)) => *p,
            None => (1u16..).find(|p| !out.iter().any(|(_, q)| q == p) && !pens.iter().any(|(_, q)| q == p)).unwrap_or(1),
        };
        out.push((l.color, pen));
    }
    out
}

/// The colors (with their pens) that an export with these options would use.
pub fn used_pens(doc: &Document, opts: &HpglOptions) -> Vec<(Color, u16)> {
    assign_pens(&lines(doc, opts), &opts.pens)
}

fn lines(doc: &Document, opts: &HpglOptions) -> Vec<CutPolyline> {
    // the tolerance is on the output: shrink it when the drawing is scaled up
    let tol = opts.tolerance / opts.scale.abs().max(1e-6);
    let mut lines = cutter::page_polylines(doc, opts.page, opts.only.as_deref(), opts.fills, tol);
    if opts.cut_contour_only {
        lines.retain(|l| l.is_cut_contour());
    }
    lines
}

/// Map page points (y down) to device coordinates (y up) for the chosen origin and scale.
pub fn device_transform(doc: &Document, page: usize, origin: HpglOrigin, lines: &[CutPolyline]) -> impl Fn(Point) -> (f64, f64) {
    let (w, h) = doc.pages.get(page).map(|p| (p.width, p.height)).unwrap_or((0.0, 0.0));
    let (ox, oy) = match origin {
        HpglOrigin::PageBottomLeft => (0.0, h),
        HpglOrigin::PageCenter => (w / 2.0, h / 2.0),
        HpglOrigin::ObjectsBottomLeft => {
            let bb = lines.iter().flat_map(|l| l.points.iter()).fold(Rect::new(f64::MAX, f64::MAX, f64::MIN, f64::MIN), |r, p| Rect::new(r.x0.min(p.x), r.y0.min(p.y), r.x1.max(p.x), r.y1.max(p.y)));
            if bb.x0 <= bb.x1 {
                (bb.x0, bb.y1)
            } else {
                (0.0, h)
            }
        }
    };
    move |p: Point| (p.x - ox, oy - p.y)
}

/// What a plotter does for a page: the moves in plotter units, in the order they are made, and the figures the preview of
/// Send to Cutter gives, in points on the material.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Job {
    /// The pens with their lines. The pen goes down at the first point of a line and up at the last one.
    pub pens: Vec<(u16, Vec<Vec<(i64, i64)>>)>,
    /// Width and height of all that is drawn.
    pub size: (f64, f64),
    /// The length drawn with the pen down, and the way between the lines (from the origin to the first one, too).
    pub drawn: f64,
    pub travel: f64,
}

/// The job for a page.
pub fn job(doc: &Document, opts: &HpglOptions) -> Job {
    let lines = lines(doc, opts);
    let mut pens = assign_pens(&lines, &opts.pens);
    if opts.one_pen {
        pens.iter_mut().for_each(|(_, p)| *p = 1);
    }
    let to_dev = device_transform(doc, opts.page, opts.origin, &lines);
    let unit = opts.units_per_inch / 72.0;
    let k = unit * opts.scale;
    // the holder of the knife runs ahead of its tip: the origin leaves room for that
    let ahead = if opts.origin == HpglOrigin::ObjectsBottomLeft { opts.knife.offset * unit } else { 0.0 };
    let tips: Vec<Vec<Point>> = lines
        .iter()
        .map(|l| {
            let pts = l.points.iter().map(|p| to_dev(*p)).map(|(x, y)| Point::new(x * k + ahead, y * k + ahead)).collect();
            opts.knife.tip(pts, l.closed, unit)
        })
        .collect();
    let Some(first) = tips.first().map(|t| t[0]) else { return Job::default() };
    let all = tips.iter().flatten().fold(Rect::from_points(first, first), |r, p| r.union_pt(*p));
    let copies = opts.copies.max(1) as i64;
    let next = (all.width() + opts.gap * unit).round() as i64;
    let mut job = Job { size: ((all.width() + ((copies - 1) * next) as f64) / unit, all.height() / unit), ..Default::default() };
    let in_order = if opts.knife.inner_first { knife::inner_first(&lines) } else { (0..lines.len()).collect() };
    let mut order: Vec<u16> = pens.iter().map(|(_, p)| *p).collect();
    order.sort_unstable();
    order.dedup();
    let length = |a: Point, b: Point| a.distance(b) / unit;
    let point = |p: (i64, i64)| Point::new(p.0 as f64, p.1 as f64);
    let mut at = (0, 0);
    for pen in order {
        let mut blade = None;
        let mut out = vec![];
        for copy in 0..copies {
            for &i in in_order.iter().filter(|i| pens.iter().any(|(c, p)| *c == lines[**i].color && *p == pen)) {
                let mut pts: Vec<(i64, i64)> = opts.knife.holder(&tips[i], unit, &mut blade).iter().map(|p| (p.x.round() as i64 + copy * next, p.y.round() as i64)).collect();
                pts.dedup();
                if pts.len() < 2 {
                    continue;
                }
                job.travel += length(point(at), point(pts[0]));
                job.drawn += tips[i].windows(2).map(|w| length(w[0], w[1])).sum::<f64>();
                at = pts[pts.len() - 1];
                out.push(pts);
            }
        }
        job.pens.push((pen, out));
    }
    job
}

impl Job {
    /// The HPGL commands, with the speed and force of the options.
    pub fn hpgl(&self, opts: &HpglOptions) -> String {
        let mut s = String::from("IN;\nPA;\n");
        for (pen, lines) in &self.pens {
            writeln!(s, "SP{pen};").unwrap();
            if let Some(v) = opts.velocity {
                writeln!(s, "VS{v};").unwrap();
            }
            if let Some(f) = opts.force {
                writeln!(s, "FS{f};").unwrap();
            }
            for pts in lines {
                writeln!(s, "PU{},{};", pts[0].0, pts[0].1).unwrap();
                let rest: Vec<String> = pts[1..].iter().map(|(x, y)| format!("{x},{y}")).collect();
                writeln!(s, "PD{};", rest.join(",")).unwrap();
            }
        }
        s.push_str("PU;\nSP0;\n");
        s
    }
}

/// The HPGL commands for a page.
pub fn to_hpgl(doc: &Document, opts: &HpglOptions) -> String {
    job(doc, opts).hpgl(opts)
}

pub fn export(doc: &Document, path: &Path, opts: &HpglOptions) -> Result<()> {
    std::fs::write(path, to_hpgl(doc, opts))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Affine;
    use vector_core::object::{ObjKind, Object};
    use vector_core::{Fill, Style};

    fn poly(doc: &mut Document, pts: &[(f64, f64)], closed: bool, color: Color) -> Object {
        let pts: Vec<Point> = pts.iter().map(|p| Point::new(p.0, p.1)).collect();
        let mut st = Style::default();
        st.outline.color = Some(color);
        st.fill = Fill::None;
        Object::new(doc.new_id(), ObjKind::Path(vector_core::path::polyline(&pts, closed)), Affine::IDENTITY, st)
    }

    #[test]
    fn square_and_line_give_exact_commands() {
        // a 1 x 0.5 inch rectangle at the top left of a 2 x 2 inch page, plus a red line
        let mut doc = Document::new(144.0, 144.0);
        let r = poly(&mut doc, &[(0.0, 0.0), (72.0, 0.0), (72.0, 36.0), (0.0, 36.0)], true, Color::BLACK);
        let l = poly(&mut doc, &[(36.0, 72.0), (108.0, 144.0)], false, Color::rgb(255, 0, 0));
        doc.pages[0].layers[0].objects.extend([r, l]);
        let out = to_hpgl(&doc, &HpglOptions::default());
        assert_eq!(out, "IN;\nPA;\nSP1;\nPU0,2032;\nPD1016,2032,1016,1524,0,1524,0,2032;\nSP2;\nPU508,1016;\nPD1524,0;\nPU;\nSP0;\n");
    }

    #[test]
    fn pens_origin_scale_and_velocity() {
        let mut doc = Document::new(144.0, 144.0);
        let l = poly(&mut doc, &[(72.0, 72.0), (144.0, 72.0)], false, Color::rgb(0, 0, 255));
        doc.pages[0].layers[0].objects.push(l);
        let opts = HpglOptions { origin: HpglOrigin::PageCenter, scale: 0.5, pens: vec![(Color::rgb(0, 0, 255), 4)], velocity: Some(20), ..Default::default() };
        assert_eq!(to_hpgl(&doc, &opts), "IN;\nPA;\nSP4;\nVS20;\nPU0,0;\nPD508,0;\nPU;\nSP0;\n");
        let opts = HpglOptions { origin: HpglOrigin::ObjectsBottomLeft, units_per_inch: 72.0, ..Default::default() };
        assert_eq!(to_hpgl(&doc, &opts), "IN;\nPA;\nSP1;\nPU0,0;\nPD72,0;\nPU;\nSP0;\n");
    }

    /// The 1 x 0.5 inch rectangle at the top left of a 2 x 2 inch page.
    fn rectangle() -> Document {
        let mut doc = Document::new(144.0, 144.0);
        let r = poly(&mut doc, &[(0.0, 0.0), (72.0, 0.0), (72.0, 36.0), (0.0, 36.0)], true, Color::BLACK);
        doc.pages[0].layers[0].objects.push(r);
        doc
    }

    /// Ten plotter units in points.
    const TEN: f64 = 10.0 * 72.0 / 1016.0;

    #[test]
    fn an_overcut_ends_past_the_start() {
        let opts = HpglOptions { knife: Knife { overcut: 7.2, ..Default::default() }, ..Default::default() };
        assert_eq!(to_hpgl(&rectangle(), &opts), "IN;\nPA;\nSP1;\nPU0,2032;\nPD1016,2032,1016,1524,0,1524,0,2032,102,2032;\nPU;\nSP0;\n");
        // the overcut is a length on the material: the scale of the drawing leaves it as it is
        let opts = HpglOptions { scale: 0.5, ..opts };
        assert_eq!(to_hpgl(&rectangle(), &opts), "IN;\nPA;\nSP1;\nPU0,1016;\nPD508,1016,508,762,0,762,0,1016,102,1016;\nPU;\nSP0;\n");
    }

    #[test]
    fn a_blade_offset_swings_round_the_corners() {
        let opts = HpglOptions { knife: Knife { offset: TEN, overcut: 7.2, ..Default::default() }, ..Default::default() };
        let corners = [
            "1026,2032,1026,2029,1025,2027,1023,2025,1021,2023,1019,2022,1016,2022",
            "1016,1514,1013,1514,1011,1515,1009,1517,1007,1519,1006,1521,1006,1524",
            "-10,1524,-10,1527,-9,1529,-7,1531,-5,1533,-3,1534,0,1534",
            "0,2042,3,2042,5,2041,7,2039,9,2037,10,2035,10,2032",
        ];
        assert_eq!(to_hpgl(&rectangle(), &opts), format!("IN;\nPA;\nSP1;\nPU10,2032;\nPD{},112,2032;\nPU;\nSP0;\n", corners.join(",")));
        // from the corner of the objects, nothing is left of or below the origin
        let j = job(&rectangle(), &HpglOptions { origin: HpglOrigin::ObjectsBottomLeft, ..opts });
        let pts = &j.pens[0].1[0];
        assert_eq!((pts.iter().map(|p| p.0).min(), pts.iter().map(|p| p.1).min()), (Some(0), Some(0)));
        // without a corner sharper than the limit, the holder only runs ahead
        let round = HpglOptions { knife: Knife { offset: TEN, corner: 95.0, ..Default::default() }, ..Default::default() };
        assert_eq!(to_hpgl(&rectangle(), &round), "IN;\nPA;\nSP1;\nPU10,2032;\nPD1023,2025,1009,1517,-7,1531,0,2042;\nPU;\nSP0;\n");
    }

    #[test]
    fn copies_side_by_side_with_speed_and_force() {
        let mut doc = rectangle();
        // a hole in the rectangle, drawn after it, and a blue line for another pen
        let hole = poly(&mut doc, &[(18.0, 9.0), (54.0, 9.0), (54.0, 27.0)], true, Color::BLACK);
        let line = poly(&mut doc, &[(0.0, 72.0), (72.0, 72.0)], false, Color::BLUE);
        doc.pages[0].layers[0].objects.extend([hole, line]);
        let opts = HpglOptions { units_per_inch: 72.0, origin: HpglOrigin::ObjectsBottomLeft, copies: 2, gap: 8.0, velocity: Some(20), force: Some(80), knife: Knife { inner_first: true, ..Default::default() }, ..Default::default() };
        let j = job(&doc, &opts);
        let one = |x: i32| format!("PU{},63;\nPD{},63,{},45,{},63;\nPU{},72;\nPD{},72,{},36,{},36,{},72;\n", x + 18, x + 54, x + 54, x + 18, x, x + 72, x + 72, x, x);
        assert_eq!(j.hpgl(&opts), format!("IN;\nPA;\nSP1;\nVS20;\nFS80;\n{}{}SP2;\nVS20;\nFS80;\nPU0,0;\nPD72,0;\nPU80,0;\nPD152,0;\nPU;\nSP0;\n", one(0), one(80)));
        assert_eq!(j.size, (152.0, 72.0));
        let hole = 36.0 + 18.0 + 36f64.hypot(18.0);
        assert!((j.drawn - 2.0 * (hole + 216.0 + 72.0)).abs() < 1e-9, "{}", j.drawn);
        // origin, hole, rectangle, hole, rectangle, then the blue lines
        let way = 18f64.hypot(63.0) + 18f64.hypot(9.0) + 98f64.hypot(9.0) + 18f64.hypot(9.0) + 80f64.hypot(72.0) + 8.0;
        assert!((j.travel - way).abs() < 1e-9, "{} for {way}", j.travel);
        // with one knife each copy is complete before the next
        let opts = HpglOptions { one_pen: true, ..opts };
        let one = |x: i32| format!("{}PU{x},0;\nPD{},0;\n", one(x), x + 72);
        assert_eq!(to_hpgl(&doc, &opts), format!("IN;\nPA;\nSP1;\nVS20;\nFS80;\n{}{}PU;\nSP0;\n", one(0), one(80)));
    }

    #[test]
    fn only_the_cut_contour_lines() {
        let mut doc = rectangle();
        let cut = poly(&mut doc, &[(0.0, 72.0), (72.0, 72.0)], false, Color { cmyk: Some([0, 100, 0, 0]), ..cutter::CUT_CONTOUR });
        doc.pages[0].layers[0].objects.push(cut);
        let opts = HpglOptions { cut_contour_only: true, ..Default::default() };
        assert_eq!(to_hpgl(&doc, &opts), "IN;\nPA;\nSP1;\nPU0,1016;\nPD1016,1016;\nPU;\nSP0;\n");
        // nothing to cut is a job without lines
        assert_eq!(job(&rectangle(), &opts), Job::default());
        assert_eq!(to_hpgl(&rectangle(), &opts), "IN;\nPA;\nPU;\nSP0;\n");
    }

    #[test]
    fn auto_pens_skip_assigned_numbers() {
        let mk = |c: Color| CutPolyline { points: vec![Point::ZERO, Point::new(1.0, 0.0)], closed: false, color: c, layer: String::new() };
        let a = Color::rgb(1, 0, 0);
        let b = Color::rgb(2, 0, 0);
        let c = Color::rgb(3, 0, 0);
        let pens = assign_pens(&[mk(a), mk(b), mk(a), mk(c)], &[(b, 1)]);
        assert_eq!(pens, vec![(a, 2), (b, 1), (c, 3)]);
    }

    #[test]
    fn curves_are_flattened_with_the_curve_resolution() {
        use vector_core::object::{EllipseKind, EllipseShape};
        let mut doc = Document::new(288.0, 288.0);
        let e = EllipseShape { w: 144.0, h: 144.0, kind: EllipseKind::Ellipse, start: 90.0, end: 90.0, clockwise: false };
        let o = Object::new(doc.new_id(), ObjKind::Ellipse(e), Affine::translate((72.0, 72.0)), Style::default());
        doc.pages[0].layers[0].objects.push(o);
        let count = |tol: f64| to_hpgl(&doc, &HpglOptions { tolerance: tol, ..Default::default() }).matches(',').count();
        assert!(count(0.01) > count(0.5), "a finer curve resolution gives more points");
        // every vertex is on the circle (radius 1 inch = 1016 units around 2032,2032)
        let out = to_hpgl(&doc, &HpglOptions::default());
        let pd = out.lines().find(|l| l.starts_with("PD")).unwrap();
        let nums: Vec<f64> = pd[2..pd.len() - 1].split(',').map(|v| v.parse().unwrap()).collect();
        for xy in nums.chunks(2) {
            let r = ((xy[0] - 2032.0).powi(2) + (xy[1] - 2032.0).powi(2)).sqrt();
            assert!((r - 1016.0).abs() < 2.0, "vertex {xy:?} is {r} from the center");
        }
    }
}
