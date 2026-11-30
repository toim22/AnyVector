//! Bitmap tracing (Quick Trace / PowerTRACE): color quantization, speckle removal, stacked
//! boundary extraction and curve fitting. Produces filled curve objects over the bitmap.

use kurbo::{Affine, BezPath, PathEl, Point};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use vector_core::geom::dist_point_segment;
use vector_core::path::{fit_freehand, NodeKind, NodePath};
use vector_core::{Color, Fill, ObjKind, Object, Outline, Style};

#[derive(Clone, Debug)]
pub struct TraceParams {
    /// Number of colors (2 = black and white line art).
    pub colors: usize,
    /// 0..100: higher = smoother curves, fewer nodes.
    pub smoothing: f64,
    /// How sharply an outline must turn to make a corner (potrace's alphamax): 0 makes every
    /// point a corner, 4/3 none.
    pub corners: f64,
    /// Regions smaller than this many pixels are merged into their neighbors.
    pub min_area: usize,
    /// Remove the background color (the dominant color along the border).
    pub remove_background: bool,
    /// The longer side of the bitmap traced: larger ones are downsampled, smaller ones upsampled
    /// (their anti-aliasing then places the edges between the pixels).
    pub max_side: u32,
    /// Centerline: open strokes along the middle of the lines instead of filled shapes.
    pub centerline: bool,
    /// Remove overlap: each color covers only its own pixels (no stacking under the colors above).
    pub remove_overlap: bool,
    /// Merge adjacent shapes: the shapes of one color form one object.
    pub merge_adjacent: bool,
    /// The trace colors chosen in PowerTRACE (merged or edited); else found in the image.
    pub palette: Option<Vec<[u8; 3]>>,
    /// Colors left out of the result (Remove ▸ Specify color, Delete color).
    pub remove_colors: Vec<[u8; 3]>,
}

impl Default for TraceParams {
    fn default() -> Self {
        TraceParams { colors: 8, smoothing: 50.0, corners: 1.0, min_area: 12, remove_background: true, max_side: 900, centerline: false, remove_overlap: false, merge_adjacent: true, palette: None, remove_colors: vec![] }
    }
}

/// Presets matching the Quick Trace methods.
pub fn preset(method: &str) -> TraceParams {
    let mut p = TraceParams::default();
    match method {
        "Line Art" => {
            p.colors = 2;
            p.smoothing = 35.0;
        }
        "Logo" => {
            p.colors = 6;
            p.smoothing = 45.0;
        }
        "Detailed Logo" => {
            p.colors = 12;
            p.smoothing = 30.0;
            p.min_area = 6;
        }
        "Low Quality Image" => {
            p.colors = 16;
            p.smoothing = 60.0;
            p.min_area = 30;
        }
        "High Quality Image" => {
            p.colors = 32;
            p.smoothing = 25.0;
            p.min_area = 4;
            p.max_side = 1400;
        }
        "Centerline" | "Technical Illustration" | "Line drawing" => {
            p.colors = 2;
            p.smoothing = 20.0;
            p.min_area = 4;
            p.centerline = true;
            p.remove_background = true;
        }
        _ => {}
    }
    p
}

pub struct TraceResult {
    /// Objects in drawing order (bottom first), in document coordinates.
    pub objects: Vec<Object>,
    pub palette: Vec<Color>,
    pub node_count: usize,
}

/// Lets another thread follow a trace and stop it.
#[derive(Default)]
pub struct Control {
    /// Set to stop the trace, which then gives nothing.
    pub cancel: AtomicBool,
    /// How far the trace is, in thousandths.
    progress: AtomicU32,
    /// Tests hold a trace at its first step (until this is cleared or it is stopped), so that
    /// it is still running however fast it is.
    #[cfg(test)]
    pub hold: AtomicBool,
}

impl Control {
    /// Notes how far the trace is (0 to 1); None once it is to stop.
    fn at(&self, done: f64) -> Option<()> {
        self.progress.store((done.clamp(0.0, 1.0) * 1000.0) as u32, Ordering::Relaxed);
        #[cfg(test)]
        while self.hold.load(Ordering::Relaxed) && !self.stopped() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        (!self.stopped()).then_some(())
    }

    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// How far the trace is, 0 to 1.
    pub fn done(&self) -> f32 {
        self.progress.load(Ordering::Relaxed) as f32 / 1000.0
    }
}

/// Trace RGBA pixels. `to_doc` maps pixel coordinates to document coordinates.
pub fn trace(width: u32, height: u32, rgba: &[u8], params: &TraceParams, to_doc: Affine, next_id: impl FnMut() -> u64) -> TraceResult {
    trace_with(width, height, rgba, params, to_doc, next_id, &Control::default()).unwrap_or(TraceResult { objects: vec![], palette: vec![], node_count: 0 })
}

/// `trace`, followed and stopped through `ctl` (None when stopped).
pub fn trace_with(width: u32, height: u32, rgba: &[u8], params: &TraceParams, to_doc: Affine, mut next_id: impl FnMut() -> u64, ctl: &Control) -> Option<TraceResult> {
    // to the size traced
    let scale = params.max_side.max(1) as f64 / width.max(height).max(1) as f64;
    let w = ((width as f64 * scale).round() as usize).max(1);
    let h = ((height as f64 * scale).round() as usize).max(1);
    let px = resample(width as usize, height as usize, rgba, w, h);
    let pixel_to_doc = to_doc * Affine::scale_non_uniform(width as f64 / w as f64, height as f64 / h as f64);
    ctl.at(0.05)?;

    // quantize
    let k = params.colors.clamp(2, 64);
    let centers = match &params.palette {
        Some(p) if !p.is_empty() => p.iter().take(254).copied().collect(),
        _ => find_colors(&px, w, h, k),
    };
    ctl.at(0.12)?;
    const NONE: u8 = 255;
    let mut labels: Vec<u8> = px.iter().map(|p| if p[3] < 128 { NONE } else { nearest(&centers, p) as u8 }).collect();
    for rc in &params.remove_colors {
        let gone = nearest(&centers, &[rc[0], rc[1], rc[2], 255]) as u8;
        for l in labels.iter_mut() {
            if *l == gone {
                *l = NONE;
            }
        }
    }

    // mode filter to remove isolated pixels
    labels = mode_filter(&labels, w, h);
    ctl.at(0.16)?;
    // merge small regions
    merge_small(&mut labels, w, h, params.min_area.max(1), NONE);
    ctl.at(0.2)?;

    // background removal: dominant label on the border
    if params.remove_background {
        let mut counts: HashMap<u8, usize> = HashMap::new();
        for x in 0..w {
            *counts.entry(labels[x]).or_default() += 1;
            *counts.entry(labels[(h - 1) * w + x]).or_default() += 1;
        }
        for y in 0..h {
            *counts.entry(labels[y * w]).or_default() += 1;
            *counts.entry(labels[y * w + w - 1]).or_default() += 1;
        }
        let total: usize = counts.values().sum();
        if let Some((&bg, &n)) = counts.iter().max_by_key(|(_, n)| **n) {
            if bg != NONE && n * 2 > total {
                for l in labels.iter_mut() {
                    if *l == bg {
                        *l = NONE;
                    }
                }
            }
        }
    }

    // order colors by area, largest first (bottom of the stack)
    let mut area = vec![0usize; centers.len()];
    for l in &labels {
        if *l != NONE {
            area[*l as usize] += 1;
        }
    }
    let mut order: Vec<usize> = (0..centers.len()).filter(|i| area[*i] > 0).collect();
    order.sort_by(|a, b| area[*b].cmp(&area[*a]));
    let mut rank = vec![usize::MAX; centers.len()];
    for (r, c) in order.iter().enumerate() {
        rank[*c] = r;
    }

    if params.centerline {
        return centerline(&labels, w, h, scale.max(1.0), &order, &centers, params, pixel_to_doc, next_id, ctl);
    }
    // the curves: corners where an outline turns sharply, smooth elsewhere, as few as stay
    // within `tol` pixels of it (pixels of the bitmap: more of them when it was enlarged)
    let corners = if params.smoothing <= 0.5 { 0.0 } else { params.corners };
    let tol = (0.2 + params.smoothing.clamp(0.0, 100.0) / 100.0 * 0.8) * scale.max(1.0);
    let total = order.iter().map(|c| area[*c]).sum::<usize>().max(1) as f64;
    let mut done = 0;
    let mut objects = vec![];
    let mut palette = vec![];
    let mut node_count = 0;
    for (r, c) in order.iter().enumerate() {
        ctl.at(0.2 + 0.8 * done as f64 / total)?;
        done += area[*c];
        let stack = !params.remove_overlap;
        let above = |l: u8| stack && l != NONE && rank[l as usize] > r;
        let mask = layer_mask(&labels, w, h, *c as u8, &above);
        let loops = boundaries(&mask, w, h);
        // each outer loop with the holes inside it (one object each unless merged)
        let mut shapes: Vec<(f64, NodePath)> = vec![];
        let mut holes: Vec<(Point, NodePath)> = vec![];
        for (n, lp) in loops.into_iter().enumerate() {
            if n % 64 == 63 && ctl.stopped() {
                return None;
            }
            if lp.len() < 4 {
                continue;
            }
            let sa = signed_area(&lp);
            let Some(mut fitted) = fit_loop(&lp, corners, tol, scale.max(1.0)) else { continue };
            fitted.transform(pixel_to_doc);
            if sa >= 0.0 {
                shapes.push((sa, fitted));
            } else {
                holes.push((lp[0], fitted));
            }
        }
        let col = centers[*c];
        let color = Color::rgb(col[0], col[1], col[2]);
        let mut made = vec![];
        if params.merge_adjacent {
            let mut np = NodePath::new();
            for s in shapes.into_iter().map(|s| s.1).chain(holes.into_iter().map(|h| h.1)) {
                np.subpaths.extend(s.subpaths);
            }
            made.push(np);
        } else {
            // a hole goes with the smallest outer shape around it
            shapes.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let mut parts: Vec<NodePath> = shapes.iter().map(|s| s.1.clone()).collect();
            for (at, hole) in holes {
                let dp = pixel_to_doc * (at + kurbo::Vec2::new(0.5, 0.5));
                if let Some(k) = parts.iter().position(|p| kurbo::Shape::contains(&p.to_bez(), dp)) {
                    parts[k].subpaths.extend(hole.subpaths);
                }
            }
            made.extend(parts);
        }
        let mut any = false;
        for np in made {
            if np.is_empty() {
                continue;
            }
            any = true;
            node_count += np.node_count();
            let mut style = Style::filled(color);
            style.outline = Outline::none();
            style.fill = Fill::Solid(color);
            style.even_odd = true;
            let mut o = Object::new(next_id(), ObjKind::Path(np), Affine::IDENTITY, style);
            o.name = format!("Traced {}", color.to_hex());
            objects.push(o);
        }
        if any {
            palette.push(color);
        }
    }
    Some(TraceResult { objects, palette, node_count })
}

/// `width`×`height` RGBA pixels at `w`×`h`: each one the average of the ones it covers when
/// smaller, bilinear when larger (weighted by alpha both ways).
fn resample(width: usize, height: usize, rgba: &[u8], w: usize, h: usize) -> Vec<[u8; 4]> {
    if w > width || h > height {
        let axis = |i: usize, n: usize, of: usize| {
            let f = ((i as f32 + 0.5) * of as f32 / n as f32 - 0.5).clamp(0.0, (of - 1) as f32);
            (f as usize, (f as usize + 1).min(of - 1), f.fract())
        };
        let xs: Vec<(usize, usize, f32)> = (0..w).map(|x| axis(x, w, width)).collect();
        let mut out = Vec::with_capacity(w * h);
        for y in 0..h {
            let (y0, y1, ty) = axis(y, h, height);
            for &(x0, x1, tx) in &xs {
                let mut s = [0f32; 4];
                for (x, y, k) in [(x0, y0, (1.0 - tx) * (1.0 - ty)), (x1, y0, tx * (1.0 - ty)), (x0, y1, (1.0 - tx) * ty), (x1, y1, tx * ty)] {
                    let c = &rgba[(y * width + x) * 4..(y * width + x) * 4 + 4];
                    let a = c[3] as f32 * k;
                    for i in 0..3 {
                        s[i] += c[i] as f32 * a;
                    }
                    s[3] += a;
                }
                out.push(if s[3] <= 0.0 { [0; 4] } else { [(s[0] / s[3]).round() as u8, (s[1] / s[3]).round() as u8, (s[2] / s[3]).round() as u8, s[3].round() as u8] });
            }
        }
        return out;
    }
    let span = |i: usize, n: usize, of: usize| (i * of / n, ((i + 1) * of / n).clamp(i * of / n + 1, of));
    let xs: Vec<(usize, usize)> = (0..w).map(|x| span(x, w, width)).collect();
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let (y0, y1) = span(y, h, height);
        for &(x0, x1) in &xs {
            let mut s = [0u64; 4];
            for sy in y0..y1 {
                for c in rgba[(sy * width + x0) * 4..(sy * width + x1) * 4].chunks_exact(4) {
                    let a = c[3] as u64;
                    s[0] += c[0] as u64 * a;
                    s[1] += c[1] as u64 * a;
                    s[2] += c[2] as u64 * a;
                    s[3] += a;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            out.push(if s[3] == 0 { [0; 4] } else { [(s[0] / s[3]) as u8, (s[1] / s[3]) as u8, (s[2] / s[3]) as u8, (s[3] / n) as u8] });
        }
    }
    out
}

/// Twice the signed area of a pixel-crack loop (positive for outer boundaries).
fn signed_area(pts: &[Point]) -> f64 {
    let n = pts.len();
    (0..n).map(|i| pts[i].x * pts[(i + 1) % n].y - pts[(i + 1) % n].x * pts[i].y).sum()
}

/// Centerline trace: each color but the background is thinned to one-pixel lines (Zhang-Suen),
/// the lines are followed between their ends and junctions and fitted as open curves whose
/// outline is as thick as the lines were. `up`: how many times the bitmap was enlarged.
#[allow(clippy::too_many_arguments)]
fn centerline(labels: &[u8], w: usize, h: usize, up: f64, order: &[usize], centers: &[[u8; 3]], params: &TraceParams, pixel_to_doc: Affine, mut next_id: impl FnMut() -> u64, ctl: &Control) -> Option<TraceResult> {
    let mut objects = vec![];
    let mut palette = vec![];
    let mut node_count = 0;
    let px_size = pixel_to_doc.as_coeffs()[0].hypot(pixel_to_doc.as_coeffs()[1]);
    for (k, c) in order.iter().enumerate() {
        ctl.at(0.2 + 0.8 * k as f64 / order.len() as f64)?;
        let mask: Vec<bool> = labels.iter().map(|l| *l as usize == *c).collect();
        let area = mask.iter().filter(|m| **m).count();
        if area == 0 {
            continue;
        }
        let skel = thin(&mask, w, h, ctl);
        ctl.at(0.2 + 0.8 * (k as f64 + 0.5) / order.len() as f64)?;
        let mut lines = skeleton_lines(&skel, w, h);
        let length: f64 = lines.iter().map(|l| l.windows(2).map(|p| (p[1] - p[0]).hypot()).sum::<f64>()).sum::<f64>().max(1.0);
        // a line of thickness t covers t × (its skeleton + t for the ends, which thinning shortens)
        let ends = lines.iter().filter(|l| l.len() < 3 || (l[0] - l[l.len() - 1]).hypot() >= 1.5).count() as f64;
        let t = if ends > 0.0 { (-length + (length * length + 4.0 * ends * area as f64).sqrt()) / (2.0 * ends) } else { area as f64 / length };
        let mut thickness = t.clamp(1.0, 40.0 * up);
        // an area rather than a line: its edge becomes a thin line, as centerline tracing does
        let side = w.min(h) as f64;
        if thickness > (side * 0.05).max(12.0 * up) {
            lines = boundaries(&mask, w, h).into_iter().filter(|l| l.len() > 3).map(|mut l| {
                l.push(l[0]);
                l
            }).collect();
            thickness = 1.0;
        }
        let min_len = (params.min_area as f64).sqrt() * 2.0;
        let mut np = NodePath::new();
        for l in lines {
            let len: f64 = l.windows(2).map(|p| (p[1] - p[0]).hypot()).sum();
            if len < min_len {
                continue;
            }
            let closed = l.len() > 3 && (l[0] - l[l.len() - 1]).hypot() < 1.5;
            let pts = rdp(&l, 0.6);
            let docpts: Vec<Point> = pts.iter().map(|p| pixel_to_doc * (*p + kurbo::Vec2::new(0.5, 0.5))).collect();
            if docpts.len() < 2 {
                continue;
            }
            let fitted = if params.smoothing <= 0.5 || docpts.len() < 3 { vector_core::path::polyline(&docpts, closed) } else { fit_freehand(&docpts, params.smoothing * 0.25, closed) };
            np.subpaths.extend(fitted.subpaths);
        }
        if np.is_empty() {
            continue;
        }
        node_count += np.node_count();
        let col = centers[*c];
        let color = Color::rgb(col[0], col[1], col[2]);
        palette.push(color);
        let mut style = Style::default();
        style.fill = Fill::None;
        style.outline = Outline { width: thickness * px_size, color: Some(color), cap: vector_core::style::LineCap::Round, join: vector_core::style::LineJoin::Round, ..Outline::default() };
        let mut o = Object::new(next_id(), ObjKind::Path(np), Affine::IDENTITY, style);
        o.name = format!("Centerline {}", color.to_hex());
        objects.push(o);
    }
    Some(TraceResult { objects, palette, node_count })
}

/// Zhang-Suen thinning of a binary mask (as far as it got when the trace is stopped).
fn thin(mask: &[bool], w: usize, h: usize, ctl: &Control) -> Vec<bool> {
    let mut m = mask.to_vec();
    let at = |m: &[bool], x: i64, y: i64| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && m[y as usize * w + x as usize];
    loop {
        if ctl.stopped() {
            return m;
        }
        let mut changed = false;
        for pass in 0..2 {
            let mut del = vec![];
            for y in 0..h as i64 {
                for x in 0..w as i64 {
                    if !at(&m, x, y) {
                        continue;
                    }
                    // p2..p9 clockwise from north
                    let n = [at(&m, x, y - 1), at(&m, x + 1, y - 1), at(&m, x + 1, y), at(&m, x + 1, y + 1), at(&m, x, y + 1), at(&m, x - 1, y + 1), at(&m, x - 1, y), at(&m, x - 1, y - 1)];
                    let b = n.iter().filter(|v| **v).count();
                    if !(2..=6).contains(&b) {
                        continue;
                    }
                    let a = (0..8).filter(|i| !n[*i] && n[(i + 1) % 8]).count();
                    if a != 1 {
                        continue;
                    }
                    let (p2, p4, p6, p8) = (n[0], n[2], n[4], n[6]);
                    let ok = if pass == 0 { !(p2 && p4 && p6) && !(p4 && p6 && p8) } else { !(p2 && p4 && p8) && !(p2 && p6 && p8) };
                    if ok {
                        del.push(y as usize * w + x as usize);
                    }
                }
            }
            if !del.is_empty() {
                changed = true;
                for i in del {
                    m[i] = false;
                }
            }
        }
        if !changed {
            return m;
        }
    }
}

/// The lines of a one-pixel skeleton, from end or junction to end or junction (closed loops
/// whole), as pixel positions.
fn skeleton_lines(sk: &[bool], w: usize, h: usize) -> Vec<Vec<Point>> {
    let on = |x: i64, y: i64| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && sk[y as usize * w + x as usize];
    let nbrs = |i: usize| -> Vec<usize> {
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        let mut v = vec![];
        for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)] {
            if on(x + dx, y + dy) {
                v.push((y + dy) as usize * w + (x + dx) as usize);
            }
        }
        v
    };
    let degree: Vec<usize> = (0..w * h).map(|i| if sk[i] { nbrs(i).len() } else { 0 }).collect();
    let node = |i: usize| degree[i] != 2;
    let key = |a: usize, b: usize| if a < b { (a, b) } else { (b, a) };
    let pt = |i: usize| Point::new((i % w) as f64, (i / w) as f64);
    let mut used: std::collections::HashSet<(usize, usize)> = Default::default();
    let walk = |start: usize, first: usize, used: &mut std::collections::HashSet<(usize, usize)>| -> Vec<Point> {
        let mut line = vec![pt(start)];
        let (mut prev, mut cur) = (start, first);
        used.insert(key(prev, cur));
        loop {
            line.push(pt(cur));
            if node(cur) || cur == start {
                break;
            }
            let Some(next) = nbrs(cur).into_iter().find(|n| *n != prev && !used.contains(&key(cur, *n))) else { break };
            used.insert(key(cur, next));
            prev = cur;
            cur = next;
        }
        line
    };
    let mut lines = vec![];
    for i in 0..w * h {
        if sk[i] && node(i) {
            for n in nbrs(i) {
                if !used.contains(&key(i, n)) {
                    lines.push(walk(i, n, &mut used));
                }
            }
        }
    }
    // loops without ends or junctions
    for i in 0..w * h {
        if sk[i] && !node(i) {
            if let Some(n) = nbrs(i).into_iter().find(|n| !used.contains(&key(i, *n))) {
                lines.push(walk(i, n, &mut used));
            }
        }
    }
    lines.retain(|l| l.len() >= 2);
    lines
}

/// The pixels of one color, plus holes filled entirely by colors drawn above it, plus a one
/// pixel overlap under neighboring colors drawn above (so no hairline gaps remain).
fn layer_mask(labels: &[u8], w: usize, h: usize, color: u8, above: &dyn Fn(u8) -> bool) -> Vec<bool> {
    let mut mask: Vec<bool> = labels.iter().map(|l| *l == color).collect();
    // holes: components of !mask not touching the border
    let mut seen = vec![false; w * h];
    let mut stack = vec![];
    let mut comp = vec![];
    for start in 0..w * h {
        if mask[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        comp.clear();
        let mut border = false;
        let mut fillable = true;
        while let Some(i) = stack.pop() {
            comp.push(i);
            let (x, y) = (i % w, i / w);
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                border = true;
            }
            if !above(labels[i]) {
                fillable = false;
            }
            let mut push = |j: usize| {
                if !mask[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                push(i - 1);
            }
            if x + 1 < w {
                push(i + 1);
            }
            if y > 0 {
                push(i - w);
            }
            if y + 1 < h {
                push(i + w);
            }
        }
        if !border && fillable {
            for &i in &comp {
                mask[i] = true;
            }
        }
    }
    // one pixel overlap under colors drawn above
    let base = mask.clone();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if base[i] || !above(labels[i]) {
                continue;
            }
            let near = (x > 0 && base[i - 1]) || (x + 1 < w && base[i + 1]) || (y > 0 && base[i - w]) || (y + 1 < h && base[i + w]);
            if near {
                mask[i] = true;
            }
        }
    }
    mask
}

fn dist2(a: &[u8; 3], b: &[u8; 4]) -> u32 {
    let dr = a[0] as i32 - b[0] as i32;
    let dg = a[1] as i32 - b[1] as i32;
    let db = a[2] as i32 - b[2] as i32;
    // perceptual-ish weights
    (2 * dr * dr + 4 * dg * dg + 3 * db * db) as u32
}

fn nearest(centers: &[[u8; 3]], p: &[u8; 4]) -> usize {
    let mut best = 0;
    let mut bd = u32::MAX;
    for (i, c) in centers.iter().enumerate() {
        let d = dist2(c, p);
        if d < bd {
            bd = d;
            best = i;
        }
    }
    best
}

/// The colors of the picture, at most `k`: k-means started from its most frequent distinct
/// colors (the pixels away from edges count most). The colors where two others blend into each
/// other along their edges (anti-aliasing) and those very close to another (noise) are left out.
fn find_colors(px: &[[u8; 4]], w: usize, h: usize, k: usize) -> Vec<[u8; 3]> {
    // flat: no edge next to it
    let flat = |i: usize| {
        let p = px[i];
        let near = |j: usize| px[j][3] >= 128 && (0..3).all(|c| (p[c] as i32 - px[j][c] as i32).abs() <= 24);
        let (x, y) = (i % w, i / w);
        (x == 0 || near(i - 1)) && (x + 1 == w || near(i + 1)) && (y == 0 || near(i - w)) && (y + 1 == h || near(i + w))
    };
    let opaque = px.iter().filter(|p| p[3] >= 128).count();
    let samples: Vec<([u8; 4], bool)> = (0..px.len()).filter(|i| px[*i][3] >= 128).step_by((opaque / 20000).max(1)).map(|i| (px[i], flat(i))).collect();
    if samples.is_empty() {
        return vec![[0, 0, 0]];
    }
    let weight = |f: bool| if f { 4u64 } else { 1 };
    let rgb = |p: [u8; 4]| [p[0], p[1], p[2]];
    // the distinct colors (5 bits a channel) with enough pixels, most first
    let mut bins = vec![[0u64; 4]; 1 << 15];
    let mut total = 0;
    for (p, f) in &samples {
        let b = &mut bins[(p[0] as usize >> 3) << 10 | (p[1] as usize >> 3) << 5 | p[2] as usize >> 3];
        let wt = weight(*f);
        for c in 0..3 {
            b[c] += p[c] as u64 * wt;
        }
        b[3] += wt;
        total += wt;
    }
    let mean = |b: &[u64; 4]| [(b[0] / b[3]) as u8, (b[1] / b[3]) as u8, (b[2] / b[3]) as u8, 255];
    let mut cands: Vec<([u8; 4], u64)> = bins.iter().filter(|b| b[3] > 0 && b[3] * 500 >= total).map(|b| (mean(b), b[3])).collect();
    if cands.is_empty() {
        cands = bins.iter().filter(|b| b[3] > 0).map(|b| (mean(b), b[3])).collect();
    }
    cands.sort_by(|a, b| b.1.cmp(&a.1));
    // the first centers: the farthest from those taken, none closer to another than `apart`
    let apart = {
        let d = (60.0 / (k as f64).sqrt()).clamp(6.0, 24.0);
        (9.0 * d * d) as u32
    };
    let mut centers = vec![rgb(cands[0].0)];
    let mut dmin: Vec<u32> = cands.iter().map(|c| dist2(&centers[0], &c.0)).collect();
    while centers.len() < k {
        let Some((i, &d)) = dmin.iter().enumerate().max_by_key(|(_, d)| **d) else { break };
        if d < apart {
            break;
        }
        let c = rgb(cands[i].0);
        centers.push(c);
        for (j, s) in cands.iter().enumerate() {
            dmin[j] = dmin[j].min(dist2(&c, &s.0));
        }
    }
    for _ in 0..12 {
        let mut sum = vec![[0u64; 4]; centers.len()];
        for (s, f) in &samples {
            let i = nearest(&centers, s);
            let wt = weight(*f);
            for c in 0..3 {
                sum[i][c] += s[c] as u64 * wt;
            }
            sum[i][3] += wt;
        }
        let mut moved = false;
        for (i, c) in centers.iter_mut().enumerate() {
            if sum[i][3] > 0 {
                let n = rgb(mean(&sum[i]));
                if n != *c {
                    moved = true;
                    *c = n;
                }
            }
        }
        if !moved {
            break;
        }
    }
    // the pixels of each color, and how many of them are flat
    let mut n = vec![[0u64; 2]; centers.len()];
    for (s, f) in &samples {
        let i = nearest(&centers, s);
        n[i][0] += 1;
        n[i][1] += *f as u64;
    }
    let mut cs: Vec<([u8; 3], [u64; 2])> = centers.into_iter().zip(n).filter(|c| c.1[0] > 0).collect();
    // the close ones become one
    loop {
        let mut best = None;
        for i in 0..cs.len() {
            for j in i + 1..cs.len() {
                let d = dist2(&cs[i].0, &[cs[j].0[0], cs[j].0[1], cs[j].0[2], 255]);
                if d < apart / 4 && best.is_none_or(|(_, _, b)| d < b) {
                    best = Some((i, j, d));
                }
            }
        }
        let Some((i, j, _)) = best else { break };
        let (a, b) = (cs[i], cs.remove(j));
        let (na, nb) = (a.1[0], b.1[0]);
        cs[i] = (std::array::from_fn(|c| ((a.0[c] as u64 * na + b.0[c] as u64 * nb) / (na + nb)) as u8), [na + nb, a.1[1] + b.1[1]]);
    }
    // the blends: mostly along edges, and on the way from one other color to another
    let at = |c: [u8; 3]| [c[0] as f64 * 2f64.sqrt(), c[1] as f64 * 2.0, c[2] as f64 * 3f64.sqrt()];
    let blend = |c: usize, cs: &[([u8; 3], [u64; 2])]| {
        if cs[c].1[1] * 5 >= cs[c].1[0] {
            return false;
        }
        let p = at(cs[c].0);
        (0..cs.len()).any(|a| {
            (a + 1..cs.len()).any(|b| {
                if a == c || b == c {
                    return false;
                }
                let (pa, pb) = (at(cs[a].0), at(cs[b].0));
                let ab: Vec<f64> = (0..3).map(|i| pb[i] - pa[i]).collect();
                let len2: f64 = ab.iter().map(|v| v * v).sum();
                let t = (0..3).map(|i| (p[i] - pa[i]) * ab[i]).sum::<f64>() / len2.max(1e-9);
                let off: f64 = (0..3).map(|i| (p[i] - pa[i] - t * ab[i]).powi(2)).sum::<f64>().sqrt();
                (0.1..=0.9).contains(&t) && off < 0.15 * len2.sqrt() + 6.0
            })
        })
    };
    while let Some(c) = (0..cs.len()).filter(|c| blend(*c, &cs)).min_by_key(|c| cs[*c].1[1]) {
        cs.remove(c);
    }
    cs.into_iter().map(|c| c.0).collect()
}

fn mode_filter(labels: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = labels.to_vec();
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let c = labels[y * w + x];
            let mut same = 0;
            let mut counts: [(u8, u8); 8] = [(0, 0); 8];
            let mut n = 0;
            for dy in [-1i32, 0, 1] {
                for dx in [-1i32, 0, 1] {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let l = labels[(y as i32 + dy) as usize * w + (x as i32 + dx) as usize];
                    if l == c {
                        same += 1;
                    } else if let Some(e) = counts[..n].iter_mut().find(|e| e.0 == l) {
                        e.1 += 1;
                    } else {
                        counts[n] = (l, 1);
                        n += 1;
                    }
                }
            }
            if same <= 1 {
                if let Some(best) = counts[..n].iter().max_by_key(|e| e.1) {
                    if best.1 >= 5 {
                        out[y * w + x] = best.0;
                    }
                }
            }
        }
    }
    out
}

fn merge_small(labels: &mut [u8], w: usize, h: usize, min_area: usize, none: u8) {
    if min_area <= 1 {
        return;
    }
    let mut comp = vec![false; w * h];
    let mut stack = vec![];
    let mut members = vec![];
    // the labels around a region, with how many pixel sides it shares with each
    let mut neighbors: Vec<(u8, usize)> = vec![];
    for start in 0..w * h {
        if comp[start] {
            continue;
        }
        let l = labels[start];
        comp[start] = true;
        stack.clear();
        members.clear();
        neighbors.clear();
        stack.push(start);
        while let Some(i) = stack.pop() {
            members.push(i);
            let (x, y) = (i % w, i / w);
            let mut visit = |j: usize| {
                if labels[j] == l {
                    if !comp[j] {
                        comp[j] = true;
                        stack.push(j);
                    }
                } else if let Some(e) = neighbors.iter_mut().find(|e| e.0 == labels[j]) {
                    e.1 += 1;
                } else {
                    neighbors.push((labels[j], 1));
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        if members.len() < min_area && l != none {
            if let Some(&(nl, _)) = neighbors.iter().filter(|(k, _)| *k != none).max_by_key(|(_, n)| *n) {
                for &m in &members {
                    labels[m] = nl;
                }
            }
        }
    }
}

/// Extract closed boundary loops of a binary mask by following pixel cracks
/// (outer boundaries clockwise, holes counter-clockwise in y-down coordinates).
fn boundaries(mask: &[bool], w: usize, h: usize) -> Vec<Vec<Point>> {
    let inside = |x: i64, y: i64| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && mask[y as usize * w + x as usize];
    // the cracks leaving each pixel corner, a bit per direction: 0 = +x, 1 = +y, 2 = -x, 3 = -y
    let vw = w + 1;
    let v = |x: i64, y: i64| y as usize * vw + x as usize;
    let mut out = vec![0u8; vw * (h + 1)];
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            if !inside(x, y) {
                continue;
            }
            if !inside(x, y - 1) {
                out[v(x, y)] |= 1;
            }
            if !inside(x + 1, y) {
                out[v(x + 1, y)] |= 2;
            }
            if !inside(x, y + 1) {
                out[v(x + 1, y + 1)] |= 4;
            }
            if !inside(x - 1, y) {
                out[v(x, y + 1)] |= 8;
            }
        }
    }
    let mut loops = vec![];
    for s in 0..out.len() {
        while out[s] != 0 {
            let mut d = out[s].trailing_zeros() as usize;
            out[s] &= !(1 << d);
            let (mut x, mut y) = ((s % vw) as i64, (s / vw) as i64);
            let mut pts = vec![];
            let mut guard = 0;
            loop {
                pts.push(Point::new(x as f64, y as f64));
                match d {
                    0 => x += 1,
                    1 => y += 1,
                    2 => x -= 1,
                    _ => y -= 1,
                }
                let at = v(x, y);
                if at == s {
                    break;
                }
                guard += 1;
                if guard > 4 * vw * (h + 1) {
                    break;
                }
                // at saddles prefer turning right (keeps diagonal pixels separate)
                let Some(nd) = [(d + 1) % 4, d, (d + 3) % 4].into_iter().find(|p| out[at] & (1 << p) != 0) else { break };
                out[at] &= !(1 << nd);
                d = nd;
            }
            if pts.len() >= 4 {
                loops.push(pts);
            }
        }
    }
    loops
}

/// How much the staircase of a boundary is smoothed before it is fitted: a Gaussian, its sigma
/// in points of the staircase (about a pixel apart).
const STAIR_SIGMA: f64 = 1.5;

/// The curve of a boundary loop (pixel corners), in pixels: corners where its polygon turns
/// sharply (`corners`, potrace's alphamax; the polygon's sides between two corners straight
/// lines) and, between them, the staircase smoothed and fitted with as few curves as stay
/// within `tol` pixels of it. `up`: how much the bitmap was enlarged, which the polygon and its
/// corners are found at the scale of (enlarging rounds the corners off).
fn fit_loop(lp: &[Point], corners: f64, tol: f64, up: f64) -> Option<NodePath> {
    let n = lp.len();
    // the midpoints of the cracks: the staircase smoothed a first time
    let mids: Vec<Point> = (0..n).map(|i| lp[i].midpoint(lp[(i + 1) % n])).collect();
    let (idx, poly) = polygon(&mids, 0.6 * up, up);
    let m = poly.len();
    if m < 3 {
        return None;
    }
    // how far each point is off the line between its neighbors (potrace's alpha)
    let alpha = |j: usize| {
        let (a, b, c) = (poly[(j + m - 1) % m], poly[j], poly[(j + 1) % m]);
        let d = c - a;
        let denom = d.x.abs() + d.y.abs();
        if denom < 1e-9 {
            return 4.0 / 3.0;
        }
        let dd = ((b - a).cross(d) / denom).abs() / up;
        (if dd > 1.0 { 1.0 - 1.0 / dd } else { 0.0 }) / 0.75
    };
    let cs: Vec<usize> = (0..m).filter(|j| alpha(*j) >= corners).collect();
    let mut bp = BezPath::new();
    if cs.is_empty() {
        // no corners: round from the first point back to it
        let mut pts = smooth(&mids, true);
        let k = 3.min(n / 2);
        let t = (pts[k] - pts[n - k]).normalize();
        pts.push(pts[0]);
        bp.move_to(pts[0]);
        fit_run(&pts, t, -t, tol, &mut bp);
    } else {
        bp.move_to(poly[cs[0]]);
        for (k, &ci) in cs.iter().enumerate() {
            let cj = cs[(k + 1) % cs.len()];
            if (ci + 1) % m == cj {
                bp.line_to(poly[cj]);
                continue;
            }
            let (a, mut b) = (idx[ci], idx[cj]);
            if b <= a {
                b += n;
            }
            let mut pts = vec![poly[ci]];
            pts.extend((a + 1..b).map(|i| mids[i % n]));
            pts.push(poly[cj]);
            let pts = smooth(&pts, false);
            let (ta, tb) = (end_tangent(pts.iter()), end_tangent(pts.iter().rev()));
            fit_run(&pts, ta, tb, tol, &mut bp);
        }
    }
    bp.close_path();
    let mut np = NodePath::from_bez(&straighten(&bp, (tol * 0.1).max(0.02)));
    np.close_all();
    // smooth nodes where the curve goes straight through
    for n in np.subpaths.iter_mut().flat_map(|sp| sp.nodes.iter_mut()) {
        let (a, b) = (n.c_in - n.p, n.c_out - n.p);
        if a.hypot() > 1e-6 && b.hypot() > 1e-6 && a.dot(b) < 0.0 && a.cross(b).abs() < 1e-3 * a.hypot() * b.hypot() {
            n.kind = NodeKind::Smooth;
        }
    }
    Some(np)
}

/// A staircase smoothed (a Gaussian of `STAIR_SIGMA`); an open one keeps its ends, its window
/// narrowing towards them.
fn smooth(pts: &[Point], closed: bool) -> Vec<Point> {
    let n = pts.len() as isize;
    let r = (STAIR_SIGMA * 2.5).ceil() as isize;
    let w: Vec<f64> = (-r..=r).map(|k| (-((k * k) as f64) / (2.0 * STAIR_SIGMA * STAIR_SIGMA)).exp()).collect();
    (0..n)
        .map(|i| {
            let rr = if closed { r } else { r.min(i).min(n - 1 - i) };
            let (mut s, mut ws) = (kurbo::Vec2::ZERO, 0.0);
            for k in -rr..=rr {
                let wk = w[(k + r) as usize];
                s += pts[(i + k).rem_euclid(n) as usize].to_vec2() * wk;
                ws += wk;
            }
            (s / ws).to_point()
        })
        .collect()
}

/// The direction a run of points sets off in from its first point (towards the middle of the
/// next few).
fn end_tangent<'a>(mut pts: impl Iterator<Item = &'a Point>) -> kurbo::Vec2 {
    let p0 = *pts.next().unwrap();
    let (s, c) = pts.take(4).fold((kurbo::Vec2::ZERO, 0.0), |(s, c), p| (s + (*p - p0), c + 1.0));
    if c > 0.0 && s.hypot() > 1e-9 {
        (s / c).normalize()
    } else {
        kurbo::Vec2::ZERO
    }
}

/// Curves from the end of `bp` (the first of `pts`) through a run of points to its last, each
/// within `tol` of them: Schneider's algorithm (An Algorithm for Automatically Fitting
/// Digitized Curves, Graphics Gems), from `ta` (the direction it sets off in) to `tb` (the
/// direction it comes back from its end in); where a curve can't fit, the run is split at its
/// worst point and the halves go through it smoothly.
fn fit_run(pts: &[Point], ta: kurbo::Vec2, tb: kurbo::Vec2, tol: f64, bp: &mut BezPath) {
    let last = pts.len() - 1;
    let mut todo = vec![(0, last, ta, tb)];
    while let Some((a, b, ta, tb)) = todo.pop() {
        match fit_cubic(&pts[a..=b], ta, tb, tol) {
            Ok(c) => bp.curve_to(c.p1, c.p2, c.p3),
            Err(split) => {
                let s = a + split;
                let (lo, hi) = (s.saturating_sub(3).max(a), (s + 3).min(b));
                let d = pts[hi] - pts[lo];
                let tc = if d.hypot() > 1e-9 { d.normalize() } else { kurbo::Vec2::ZERO };
                todo.push((s, b, tc, tb));
                todo.push((a, s, ta, -tc));
            }
        }
    }
}

/// One curve within `tol` of `pts` from their first to their last, or where to split them.
fn fit_cubic(pts: &[Point], ta: kurbo::Vec2, tb: kurbo::Vec2, tol: f64) -> Result<kurbo::CubicBez, usize> {
    use kurbo::{ParamCurve, ParamCurveDeriv};
    let n = pts.len();
    let (p0, p3) = (pts[0], pts[n - 1]);
    if n <= 2 {
        let d = (p3 - p0).hypot() / 3.0;
        return Ok(kurbo::CubicBez::new(p0, p0 + ta * d, p3 + tb * d, p3));
    }
    // parameters by the distance along the points
    let mut u = Vec::with_capacity(n);
    let mut len = 0.0;
    u.push(0.0);
    for w in pts.windows(2) {
        len += (w[1] - w[0]).hypot();
        u.push(len);
    }
    for (i, t) in u.iter_mut().enumerate() {
        *t = if len > 1e-12 { *t / len } else { i as f64 / (n - 1) as f64 };
    }
    let worst = |c: &kurbo::CubicBez, u: &[f64]| {
        (1..n - 1).map(|i| ((c.eval(u[i]) - pts[i]).hypot2(), i)).fold((0.0, n / 2), |w, e| if e.0 > w.0 { e } else { w })
    };
    let mut c = generate(pts, &u, ta, tb);
    let (mut err, mut split) = worst(&c, &u);
    let tol2 = tol * tol;
    if err > tol2 && err < 16.0 * tol2 {
        // move each point's parameter to the nearest point of the curve (Newton) and fit again
        for _ in 0..8 {
            let d1 = c.deriv();
            let d2 = d1.deriv();
            for (i, t) in u.iter_mut().enumerate() {
                let q = c.eval(*t) - pts[i];
                let (q1, q2) = (d1.eval(*t).to_vec2(), d2.eval(*t).to_vec2());
                let den = q1.dot(q1) + q.dot(q2);
                if den.abs() > 1e-12 {
                    *t = (*t - q.dot(q1) / den).clamp(0.0, 1.0);
                }
            }
            c = generate(pts, &u, ta, tb);
            (err, split) = worst(&c, &u);
            if err <= tol2 {
                break;
            }
        }
    }
    if err <= tol2 {
        Ok(c)
    } else {
        Err(split.clamp(1, n - 2))
    }
}

/// The curve from the first of `pts` to their last, setting off in `ta` and coming back in
/// `tb`, whose handle lengths fit the points at parameters `u` best (least squares).
fn generate(pts: &[Point], u: &[f64], ta: kurbo::Vec2, tb: kurbo::Vec2) -> kurbo::CubicBez {
    let (p0, p3) = (pts[0], pts[pts.len() - 1]);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, &t) in pts.iter().zip(u) {
        let s = 1.0 - t;
        let (b0, b1, b2, b3) = (s * s * s, 3.0 * t * s * s, 3.0 * t * t * s, t * t * t);
        let (a0, a1) = (ta * b1, tb * b2);
        c00 += a0.dot(a0);
        c01 += a0.dot(a1);
        c11 += a1.dot(a1);
        let rest = p.to_vec2() - p0.to_vec2() * (b0 + b1) - p3.to_vec2() * (b2 + b3);
        x0 += a0.dot(rest);
        x1 += a1.dot(rest);
    }
    let chord = (p3 - p0).hypot();
    let det = c00 * c11 - c01 * c01;
    let (mut l, mut r) = if det.abs() > 1e-12 { ((x0 * c11 - x1 * c01) / det, (c00 * x1 - c01 * x0) / det) } else { (0.0, 0.0) };
    // handles that point backwards or reach past the far end: Schneider's guess
    let ok = |h: f64| h.is_finite() && h > 1e-6 * chord && h < 2.0 * chord;
    if !ok(l) || !ok(r) {
        l = chord / 3.0;
        r = l;
    }
    kurbo::CubicBez::new(p0, p0 + ta * l, p3 + tb * r, p3)
}

/// The curves of a path whose handles lie within `tol` of their chord become lines.
fn straighten(bp: &BezPath, tol: f64) -> BezPath {
    let mut out = BezPath::new();
    let mut last = Point::ZERO;
    for el in bp.elements() {
        let el = match *el {
            PathEl::CurveTo(c1, c2, p) if dist_point_segment(c1, last, p) < tol && dist_point_segment(c2, last, p) < tol => PathEl::LineTo(p),
            e => e,
        };
        if let Some(p) = el.end_point() {
            last = p;
        }
        out.push(el);
    }
    out
}

/// The polygon of a closed staircase (the midpoints of a boundary's cracks): the points it
/// can't do without at `tol` pixels (their indices), each one then moved to where the straight
/// runs on either side of it meet (as potrace does), if that is within `reach` pixels.
fn polygon(mids: &[Point], tol: f64, reach: f64) -> (Vec<usize>, Vec<Point>) {
    let n = mids.len();
    let idx = closed_rdp(mids, tol);
    let m = idx.len();
    if m < 3 {
        let pts = idx.iter().map(|i| mids[*i]).collect();
        return (idx, pts);
    }
    // the line through the points of each side (from vertex j to j + 1)
    let lines: Vec<(Point, kurbo::Vec2)> = (0..m)
        .map(|j| {
            let (a, b) = (idx[j], if j + 1 < m { idx[j + 1] } else { idx[0] + n });
            let c = (b - a + 1) as f64;
            let sum = (a..=b).fold(kurbo::Vec2::ZERO, |s, i| s + mids[i % n].to_vec2());
            let mean = (sum / c).to_point();
            let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
            for i in a..=b {
                let d = mids[i % n] - mean;
                xx += d.x * d.x;
                xy += d.x * d.y;
                yy += d.y * d.y;
            }
            let ang = 0.5 * (2.0 * xy).atan2(xx - yy);
            (mean, kurbo::Vec2::new(ang.cos(), ang.sin()))
        })
        .collect();
    let pts = (0..m)
        .map(|j| {
            let at = mids[idx[j]];
            let ((p1, d1), (p2, d2)) = (lines[(j + m - 1) % m], lines[j]);
            let det = d1.cross(d2);
            if det.abs() < 1e-9 {
                return at;
            }
            let q = p1 + d1 * ((p2 - p1).cross(d2) / det);
            if (q - at).hypot() <= reach {
                q
            } else {
                at
            }
        })
        .collect();
    (idx, pts)
}

/// The indices of the points of a closed polyline that Ramer–Douglas–Peucker keeps at `tol`.
fn closed_rdp(pts: &[Point], tol: f64) -> Vec<usize> {
    let n = pts.len();
    let far = (0..n).max_by(|a, b| (pts[*a] - pts[0]).hypot2().total_cmp(&(pts[*b] - pts[0]).hypot2())).unwrap_or(0);
    let mut keep = vec![false; n + 1];
    keep[0] = true;
    keep[far] = true;
    rdp_keep(&|i| pts[i % n], &mut keep, vec![(0, far), (far, n)], tol);
    (0..n).filter(|i| keep[*i]).collect()
}

/// Ramer–Douglas–Peucker between the index pairs on `stack`: marks the points kept.
fn rdp_keep(at: &dyn Fn(usize) -> Point, keep: &mut [bool], mut stack: Vec<(usize, usize)>, tol: f64) {
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (pa, pb) = (at(a), at(b));
        let (mut idx, mut dmax) = (a, 0.0);
        for i in a + 1..b {
            let d = dist_point_segment(at(i), pa, pb);
            if d > dmax {
                dmax = d;
                idx = i;
            }
        }
        if dmax > tol {
            keep[idx] = true;
            stack.push((a, idx));
            stack.push((idx, b));
        }
    }
}

/// Ramer–Douglas–Peucker on an open polyline.
fn rdp(pts: &[Point], tol: f64) -> Vec<Point> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    rdp_keep(&|i| pts[i], &mut keep, vec![(0, pts.len() - 1)], tol);
    pts.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RGBA pixels of `color_at`, sampled 4×4 times a pixel (so edges are anti-aliased).
    fn paint(w: u32, h: u32, color_at: impl Fn(f64, f64) -> [u8; 3]) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let mut s = [0u32; 3];
                for k in 0..16 {
                    let c = color_at(x as f64 + (k % 4) as f64 / 4.0 + 0.125, y as f64 + (k / 4) as f64 / 4.0 + 0.125);
                    for i in 0..3 {
                        s[i] += c[i] as u32;
                    }
                }
                rgba.extend_from_slice(&[(s[0] / 16) as u8, (s[1] / 16) as u8, (s[2] / 16) as u8, 255]);
            }
        }
        rgba
    }

    fn path(o: &Object) -> &NodePath {
        match &o.kind {
            ObjKind::Path(np) => np,
            k => panic!("{k:?}"),
        }
    }

    /// A rectangle traces as one: four corners where the bitmap has them and straight sides (its
    /// curves used to go round the corners, which made it a blob). Traced as it is and enlarged.
    #[test]
    fn a_rectangle_keeps_its_corners() {
        let rgba = paint(200, 120, |x, y| if (30.0..170.0).contains(&x) && (25.0..95.0).contains(&y) { [20, 40, 160] } else { [255, 255, 255] });
        for side in [200, 600] {
            let p = TraceParams { max_side: side, smoothing: 40.0, ..preset("Detailed Logo") };
            let r = trace(200, 120, &rgba, &p, Affine::IDENTITY, || 0);
            assert_eq!(r.objects.len(), 1, "{side}");
            let np = path(&r.objects[0]);
            assert_eq!(np.subpaths.len(), 1, "{side}");
            let nodes = &np.subpaths[0].nodes;
            assert_eq!(nodes.len(), 4, "{side}: {nodes:?}");
            for n in nodes {
                assert!(n.line_out, "{side}: the sides are lines");
                let corner = [(30.0, 25.0), (170.0, 25.0), (170.0, 95.0), (30.0, 95.0)].iter().any(|c| (n.p - Point::new(c.0, c.1)).hypot() < 0.5);
                assert!(corner, "{side}: {:?} is no corner", n.p);
            }
        }
    }

    /// A disc traces as a round curve: a few smooth nodes, every point of it on the circle.
    #[test]
    fn a_disc_stays_round() {
        let rgba = paint(160, 160, |x, y| if (x - 80.0).hypot(y - 80.0) < 50.0 { [200, 30, 30] } else { [255; 3] });
        for side in [160, 640] {
            let p = TraceParams { max_side: side, smoothing: 40.0, ..preset("Logo") };
            let r = trace(160, 160, &rgba, &p, Affine::IDENTITY, || 0);
            assert_eq!(r.objects.len(), 1, "{side}");
            let np = path(&r.objects[0]);
            let nodes = &np.subpaths[0].nodes;
            assert!((4..=8).contains(&nodes.len()), "{side}: {} nodes", nodes.len());
            assert!(nodes.iter().all(|n| n.kind == NodeKind::Smooth && !n.line_out), "{side}: {nodes:?}");
            for seg in np.to_bez().segments() {
                for k in 0..=16 {
                    let q = kurbo::ParamCurve::eval(&seg, k as f64 / 16.0);
                    let d = (q - Point::new(80.0, 80.0)).hypot();
                    assert!((d - 50.0).abs() < 0.6, "{side}: {q:?} is {d} from the center");
                }
            }
        }
    }

    /// Detailed Logo (12 colors) on a black and white logo with anti-aliased edges and JPEG-like
    /// noise: two colors. The blends along the edges and the noise made colors of their own, a
    /// ring of gray around every shape (the result was "terrible", a Linux user reported).
    #[test]
    fn edges_and_noise_make_no_colors_of_their_own() {
        let mut rgba = paint(300, 160, |x, y| {
            let ring = ((x - 80.0).hypot(y - 80.0) - 45.0).abs() < 12.0;
            let bars = (150.0..280.0).contains(&x) && ((40.0..60.0).contains(&y) || (100.0..120.0).contains(&y));
            let slant = (x - 150.0 - (y - 40.0) * 0.5).abs() < 8.0 && (40.0..120.0).contains(&y);
            if ring || bars || slant {
                [10, 10, 10]
            } else {
                [250, 250, 250]
            }
        });
        for (i, v) in rgba.iter_mut().enumerate() {
            if i % 4 != 3 {
                *v = (*v as i32 + ((i * 7919) % 17) as i32 - 8).clamp(0, 255) as u8;
            }
        }
        for side in [300, 900] {
            let p = TraceParams { max_side: side, remove_background: false, ..preset("Detailed Logo") };
            let r = trace(300, 160, &rgba, &p, Affine::IDENTITY, || 0);
            assert_eq!(r.palette.len(), 2, "{side}: {:?}", r.palette);
            assert!(r.palette.iter().all(|c| c.r < 30 || c.r > 230), "{side}: {:?}", r.palette);
        }
    }

    /// A thin line of a color of its own stays, although it is all edge.
    #[test]
    fn a_thin_line_keeps_its_color() {
        let rgba = paint(200, 100, |x, y| {
            if (y - 50.0 - (x - 100.0) * 0.2).abs() < 1.5 {
                [230, 30, 30]
            } else if x < 100.0 {
                [30, 30, 200]
            } else {
                [255; 3]
            }
        });
        let p = TraceParams { max_side: 600, remove_background: false, ..preset("Detailed Logo") };
        let r = trace(200, 100, &rgba, &p, Affine::IDENTITY, || 0);
        assert!(r.palette.iter().any(|c| c.r > 180 && c.g < 90 && c.b < 90), "{:?}", r.palette);
    }

    /// Larger pictures are averaged down (no pixel skipped), smaller ones enlarged smoothly; a
    /// transparent pixel gives its neighbors no color.
    #[test]
    fn resampling_averages_and_enlarges() {
        let checker: Vec<u8> = (0..16).flat_map(|i| {
            let v = if (i % 4 + i / 4) % 2 == 0 { 0 } else { 255 };
            [v, v, v, 255]
        }).collect();
        let half = resample(4, 4, &checker, 2, 2);
        assert!(half.iter().all(|p| (120..=135).contains(&p[0]) && p[3] == 255), "{half:?}");
        let up = resample(2, 1, &[255, 0, 0, 255, 0, 0, 0, 0], 8, 4);
        assert!(up.iter().all(|p| p[3] == 0 || p[..3] == [255, 0, 0]), "{up:?}");
        assert!(up.iter().any(|p| p[3] > 0 && p[3] < 255), "{up:?}");
    }

    /// A small picture traced larger still covers the bitmap where it is.
    #[test]
    fn an_enlarged_trace_stays_in_place() {
        let rgba = paint(40, 30, |x, y| if (x - 20.0).hypot(y - 15.0) < 10.0 { [0; 3] } else { [255; 3] });
        let p = TraceParams { max_side: 160, ..preset("Logo") };
        let r = trace(40, 30, &rgba, &p, Affine::scale(2.0), || 0);
        let b = r.objects[0].bounds();
        assert!((b.x0 - 20.0).abs() < 0.8 && (b.x1 - 60.0).abs() < 0.8 && (b.y0 - 10.0).abs() < 0.8 && (b.y1 - 50.0).abs() < 0.8, "{b:?}");
    }

    /// A trace can be stopped (PowerTRACE and Quick Trace run on their own thread): it then gives
    /// nothing.
    #[test]
    fn a_stopped_trace_gives_nothing() {
        let rgba = paint(100, 100, |x, _| if x < 50.0 { [0; 3] } else { [255; 3] });
        for name in ["Logo", "Centerline"] {
            let ctl = Control::default();
            assert!(trace_with(100, 100, &rgba, &preset(name), Affine::IDENTITY, || 0, &ctl).is_some_and(|r| !r.objects.is_empty()), "{name}");
            assert!(ctl.done() >= 0.2, "{name}: {}", ctl.done());
            ctl.cancel.store(true, Ordering::Relaxed);
            assert!(trace_with(100, 100, &rgba, &preset(name), Affine::IDENTITY, || 0, &ctl).is_none(), "{name}");
        }
    }

    #[test]
    fn traces_two_squares() {
        let (w, h) = (40u32, 20u32);
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        for y in 5..15 {
            for x in 5..15 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 3].copy_from_slice(&[255, 0, 0]);
            }
            for x in 25..35 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 3].copy_from_slice(&[0, 0, 255]);
            }
        }
        let mut id = 0;
        let p = TraceParams { colors: 3, smoothing: 0.0, min_area: 2, remove_background: true, max_side: 100, ..Default::default() };
        let r = trace(w, h, &rgba, &p, Affine::IDENTITY, || {
            id += 1;
            id
        });
        assert_eq!(r.objects.len(), 2, "red and blue, white removed");
        for o in &r.objects {
            let b = o.bounds();
            assert!(b.width() > 8.0 && b.width() < 11.0, "{b:?}");
        }
    }

    #[test]
    fn centerline_traces_a_thick_line_as_one_stroke() {
        let (w, h) = (60u32, 30u32);
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        for y in 12..18 {
            for x in 8..52 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 3].copy_from_slice(&[0, 0, 0]);
            }
        }
        let mut id = 0;
        let p = TraceParams { max_side: 100, ..preset("Technical Illustration") };
        let r = trace(w, h, &rgba, &p, Affine::IDENTITY, || {
            id += 1;
            id
        });
        assert_eq!(r.objects.len(), 1);
        let o = &r.objects[0];
        assert!(o.style.outline.width > 3.0 && o.style.outline.width < 9.0, "{}", o.style.outline.width);
        assert!(o.bounds().width() > 30.0, "{:?}", o.bounds());
    }

    /// Issue #102: an anti-aliased logo traced with several colors gives thin gray slivers whose
    /// curve fit used to loop forever. Every preset must finish.
    #[test]
    fn anti_aliased_logo_traces_with_every_preset() {
        let (w, h) = (240u32, 160u32);
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                // a ring and a diagonal bar with soft, noisy edges
                let (dx, dy) = (x as f64 - 80.0, y as f64 - 80.0);
                let ring = ((dx.hypot(dy) - 50.0).abs() - 6.0).max(-1.0);
                let bar = ((x as f64 - y as f64 - 40.0).abs() / 1.414 - 3.0).max(-1.0);
                let d = ring.min(bar);
                let v = (d.clamp(0.0, 1.5) / 1.5 * 255.0) as i32 + ((x * 7 + y * 13) % 9) as i32 - 4;
                let i = ((y * w + x) * 4) as usize;
                let c = v.clamp(0, 255) as u8;
                rgba[i..i + 3].copy_from_slice(&[c, c, c]);
            }
        }
        for name in ["Line Art", "Logo", "Clipart", "Detailed Logo", "High Quality Image", "Technical Illustration"] {
            for merge in [true, false] {
                let p = TraceParams { merge_adjacent: merge, ..preset(name) };
                let r = trace(w, h, &rgba, &p, Affine::IDENTITY, || 0);
                assert!(!r.objects.is_empty(), "{name} merge={merge}");
            }
        }
    }
}
