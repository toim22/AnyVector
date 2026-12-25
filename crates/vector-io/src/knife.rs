//! What a drag knife needs besides the lines of the drawing. The machine moves the holder of the knife, and the tip of the
//! blade trails the middle of it by the blade offset: left alone it cuts a sharp corner round. So the holder goes past the
//! corner by the offset and swings round it on an arc, which turns the blade where its tip stands. An overcut goes on past
//! the start of a closed shape, so that it comes off the material, and the shapes inside another one can be cut before it.

use crate::cutter::CutPolyline;
use kurbo::{Point, Rect, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Knife {
    /// The blade offset in points; 0 moves along the lines as they are drawn.
    pub offset: f64,
    /// The blade is turned at the corners sharper than this, in degrees: it follows a smaller turn by itself.
    pub corner: f64,
    /// How far a closed shape is cut on past its start, in points.
    pub overcut: f64,
    /// Cut the shapes inside another one before it, while it still holds them.
    pub inner_first: bool,
}

impl Default for Knife {
    /// Everything off.
    fn default() -> Self {
        Knife { offset: 0.0, corner: 30.0, overcut: 0.0, inner_first: false }
    }
}

/// The holder swings round a corner in steps of at most 15°.
const STEP: f64 = std::f64::consts::PI / 12.0;

impl Knife {
    /// The line the tip cuts: `points`, for a closed shape back to its start and on by the overcut (once round at most).
    /// `unit` is the length of a point in the units of the line.
    pub fn tip(&self, mut points: Vec<Point>, closed: bool, unit: f64) -> Vec<Point> {
        if !closed || points.is_empty() {
            return points;
        }
        points.push(points[0]);
        let mut left = self.overcut * unit;
        for i in 0..points.len() - 1 {
            if left <= 0.0 {
                break;
            }
            let (a, b) = (points[i], points[i + 1]);
            let edge = a.distance(b);
            points.push(if left < edge { a.lerp(b, left / edge) } else { b });
            left -= edge;
        }
        points
    }

    /// How the holder moves for the tip to cut the line `tip`. `blade` is the direction the last line left the blade in
    /// (None: not known), and then the one this line leaves it in.
    pub fn holder(&self, tip: &[Point], unit: f64, blade: &mut Option<Vec2>) -> Vec<Point> {
        let mut tip = tip.to_vec();
        let offset = self.offset * unit;
        if offset <= 0.0 {
            return tip;
        }
        tip.dedup_by(|a, b| a.distance(*b) < 1e-6);
        let edges: Vec<Vec2> = tip.windows(2).map(|w| (w[1] - w[0]).normalize()).collect();
        let Some(first) = edges.first() else { return tip };
        let mut out = Vec::with_capacity(tip.len());
        let mut from = blade.unwrap_or(*first);
        for (i, p) in tip.iter().enumerate() {
            let to = edges.get(i).copied().unwrap_or(from);
            let turn = from.cross(to).atan2(from.dot(to));
            let ahead = |part: f64| *p + Vec2::from_angle(from.atan2() + turn * part) * offset;
            if turn.abs() > self.corner.to_radians() {
                let steps = (turn.abs() / STEP - 1e-6).ceil().max(1.0) as usize;
                out.extend((0..=steps).map(|s| ahead(s as f64 / steps as f64)));
            } else {
                // on a curve: ahead along its tangent
                out.push(ahead(0.5));
            }
            from = to;
        }
        *blade = Some(from);
        out
    }
}

/// The order of the lines that cuts what is inside a shape right before the shape. The rest keeps its order.
pub fn inner_first(lines: &[CutPolyline]) -> Vec<usize> {
    let boxes: Vec<Rect> = lines.iter().map(|l| l.points.iter().fold(Rect::from_points(l.points[0], l.points[0]), |r, p| r.union_pt(*p))).collect();
    // only closed shapes have an inside
    let areas: Vec<f64> = lines.iter().map(|l| if l.closed { area(&l.points) } else { 0.0 }).collect();
    // the smallest shape round each one. From left to right, only the shapes that have not ended yet can be round the next
    // one; of two that start together the larger comes first
    let mut around: Vec<Option<usize>> = vec![None; lines.len()];
    let mut by_left: Vec<usize> = (0..lines.len()).collect();
    by_left.sort_by(|a, b| boxes[*a].x0.total_cmp(&boxes[*b].x0).then(areas[*b].total_cmp(&areas[*a])));
    let mut open: Vec<usize> = vec![];
    for i in by_left {
        let b = boxes[i];
        open.retain(|j| boxes[*j].x1 >= b.x0);
        let holds = |j: &usize| {
            let r = boxes[*j];
            areas[*j] > areas[i] && r.y0 <= b.y0 && r.x1 >= b.x1 && r.y1 >= b.y1 && lines[i].points.iter().any(|p| contains(&lines[*j].points, *p))
        };
        around[i] = open.iter().copied().filter(holds).min_by(|a, b| areas[*a].total_cmp(&areas[*b]));
        open.push(i);
    }
    let mut inside: Vec<Vec<usize>> = vec![vec![]; lines.len()];
    let mut outer = vec![];
    for (i, a) in around.iter().enumerate() {
        match a {
            Some(j) => inside[*j].push(i),
            None => outer.push(i),
        }
    }
    let mut out = Vec::with_capacity(lines.len());
    // each with whether what is inside it has been cut
    let mut todo: Vec<(usize, bool)> = outer.into_iter().rev().map(|i| (i, false)).collect();
    while let Some((i, free)) = todo.pop() {
        if free {
            out.push(i);
        } else {
            todo.push((i, true));
            todo.extend(inside[i].iter().rev().map(|c| (*c, false)));
        }
    }
    out
}

fn area(shape: &[Point]) -> f64 {
    let last = shape[shape.len() - 1];
    let twice: f64 = shape.iter().zip(std::iter::once(&last).chain(shape)).map(|(b, a)| a.to_vec2().cross(b.to_vec2())).sum();
    twice.abs() / 2.0
}

fn contains(shape: &[Point], p: Point) -> bool {
    let mut inside = false;
    let mut a = shape[shape.len() - 1];
    for &b in shape {
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        a = b;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;
    use vector_core::color::Color;

    const SQUARE: [(f64, f64); 4] = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];

    fn pts(v: &[(f64, f64)]) -> Vec<Point> {
        v.iter().map(|p| Point::new(p.0, p.1)).collect()
    }

    /// A five-pointed star with 36° points.
    fn star() -> Vec<Point> {
        let inner = 38.196601125;
        (0..10).map(|i| Point::ZERO + Vec2::from_angle(i as f64 * std::f64::consts::PI / 5.0) * if i % 2 == 0 { 100.0 } else { inner }).collect()
    }

    fn circle(n: usize) -> Vec<Point> {
        (0..n).map(|i| Point::ZERO + Vec2::from_angle(i as f64 / n as f64 * std::f64::consts::TAU) * 100.0).collect()
    }

    /// Where the tip of a blade goes that the holder drags along `holder`: always `offset` behind it, towards where it was.
    fn dragged(holder: &[Point], mut tip: Point, offset: f64) -> Vec<Point> {
        let mut out = vec![tip];
        for w in holder.windows(2) {
            let n = (w[0].distance(w[1]) / (offset / 200.0)).ceil().max(1.0) as usize;
            for i in 1..=n {
                let h = w[0].lerp(w[1], i as f64 / n as f64);
                tip = h + (tip - h).normalize() * offset;
                out.push(tip);
            }
        }
        out
    }

    /// How far the closed shape is from the line cut, at most.
    fn missed(shape: &[Point], cut: &[Point]) -> f64 {
        shape.iter().map(|c| cut.iter().map(|p| p.distance(*c)).fold(f64::MAX, f64::min)).fold(0.0, f64::max)
    }

    #[test]
    fn an_overcut_goes_on_along_the_first_edges() {
        let knife = |overcut: f64| Knife { overcut, ..Default::default() };
        assert_eq!(knife(0.0).tip(pts(&SQUARE), true, 1.0), pts(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0), (0.0, 0.0)]));
        assert_eq!(knife(30.0).tip(pts(&SQUARE), true, 1.0)[5..], pts(&[(30.0, 0.0)]));
        assert_eq!(knife(30.0).tip(pts(&SQUARE), true, 2.0)[5..], pts(&[(60.0, 0.0)]), "a point of the knife's lengths is two units");
        assert_eq!(knife(130.0).tip(pts(&SQUARE), true, 1.0)[5..], pts(&[(100.0, 0.0), (100.0, 30.0)]));
        assert_eq!(knife(9000.0).tip(pts(&SQUARE), true, 1.0).len(), 9, "once round again, no more");
        assert_eq!(knife(30.0).tip(pts(&SQUARE), false, 1.0), pts(&SQUARE), "an open line ends where it ends");
    }

    #[test]
    fn the_holder_swings_round_corners_and_not_on_curves() {
        let knife = Knife { offset: 2.0, ..Default::default() };
        // every corner of the star turns by 72° or by 144°: arcs of 2 points round the corner, nothing else
        let tip = knife.tip(star(), true, 1.0);
        let holder = knife.holder(&tip, 1.0, &mut None);
        let arcs = 4 * 11 + 5 * 6;
        assert_eq!(holder.len(), arcs + 2, "the start, the arcs of nine corners, the end");
        for p in &holder {
            let near = tip.iter().map(|c| p.distance(*c)).fold(f64::MAX, f64::min);
            assert!((near - 2.0).abs() < 1e-9, "{p:?} is {near} from the next corner");
        }
        // a circle keeps its points, all of them ahead by the offset
        let tip = knife.tip(circle(60), true, 1.0);
        let holder = knife.holder(&tip, 1.0, &mut None);
        assert_eq!(holder.len(), tip.len());
        assert!(holder.iter().zip(&tip).all(|(h, t)| (h.distance(*t) - 2.0).abs() < 1e-9));
        // with a limit under its 6° a vertex, each one is a corner
        let sharp = Knife { corner: 5.0, ..knife };
        assert!(sharp.holder(&tip, 1.0, &mut None).len() > tip.len());
        // no blade offset: the line itself
        assert_eq!(Knife::default().holder(&tip, 1.0, &mut None), tip);
    }

    #[test]
    fn the_dragged_tip_cuts_the_corners_out() {
        let knife = Knife { offset: 2.0, overcut: 4.0, ..Default::default() };
        for shape in [star(), pts(&SQUARE), circle(360)] {
            let tip = knife.tip(shape.clone(), true, 1.0);
            let cut = dragged(&knife.holder(&tip, 1.0, &mut None), shape[0], 2.0);
            assert!(missed(&shape, &cut) < 0.02, "{} points, off by {}", shape.len(), missed(&shape, &cut));
        }
        // moved along the bare lines, the blade misses the points of the star
        let bare = knife.tip(star(), true, 1.0);
        assert!(missed(&star(), &dragged(&bare, Point::new(98.0, 0.0), 2.0)) > 0.5);
    }

    #[test]
    fn a_line_starts_with_the_blade_as_the_last_one_left_it() {
        let knife = Knife { offset: 2.0, ..Default::default() };
        let mut blade = None;
        let first = knife.holder(&pts(&[(0.0, 0.0), (50.0, 0.0)]), 1.0, &mut blade);
        assert_eq!(first, pts(&[(2.0, 0.0), (52.0, 0.0)]));
        // the next one goes up: the knife goes down with the blade pointing right, its tip on the start, and turns there
        let up = knife.holder(&pts(&[(80.0, 0.0), (80.0, 50.0)]), 1.0, &mut blade);
        assert_eq!(up.len(), 7 + 1);
        assert!(up[0].distance(Point::new(82.0, 0.0)) < 1e-9 && up[6].distance(Point::new(80.0, 2.0)) < 1e-9, "{up:?}");
        assert!(up[7].distance(Point::new(80.0, 52.0)) < 1e-9);
        let cut = dragged(&up, Point::new(80.0, 0.0), 2.0);
        assert!(cut.iter().all(|p| (p.x - 80.0).abs() < 0.02), "straight up from the start");
    }

    #[test]
    fn inner_shapes_come_right_before_the_one_round_them() {
        let boxed = |x: f64, y: f64, w: f64, h: f64, closed: bool| CutPolyline { points: pts(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)]), closed, color: Color::BLACK, layer: String::new() };
        let lines = [
            boxed(0.0, 0.0, 300.0, 100.0, true),    // 0: the plate
            boxed(10.0, 10.0, 80.0, 80.0, true),    // 1: a letter on it
            boxed(30.0, 30.0, 40.0, 40.0, true),    // 2: its hole
            boxed(35.0, 35.0, 10.0, 10.0, false),   // 3: an open line in the hole
            boxed(110.0, 10.0, 80.0, 80.0, true),   // 4: another letter
            boxed(130.0, 30.0, 40.0, 40.0, true),   // 5: its hole
            boxed(400.0, 0.0, 50.0, 50.0, true),    // 6: beside the plate
            boxed(110.0, 10.0, 80.0, 80.0, true),   // 7: the letter 4 a second time
        ];
        assert_eq!(inner_first(&lines), [3, 2, 1, 5, 4, 7, 0, 6]);
        // the same from the other side, and shapes that share their left and top edges
        let mirrored: Vec<CutPolyline> = lines.iter().map(|l| CutPolyline { points: l.points.iter().map(|p| Point::new(-p.x, p.y)).collect(), ..l.clone() }).collect();
        assert_eq!(inner_first(&mirrored), [3, 2, 1, 5, 4, 7, 0, 6]);
        assert_eq!(inner_first(&[boxed(0.0, 0.0, 10.0, 10.0, true), boxed(0.0, 0.0, 30.0, 30.0, true), boxed(0.0, 0.0, 20.0, 20.0, true)]), [0, 2, 1]);
        assert_eq!(inner_first(&lines[..1]), [0]);
        assert!(inner_first(&[]).is_empty());
        // an open line round others holds nothing
        assert_eq!(inner_first(&[boxed(0.0, 0.0, 300.0, 100.0, false), boxed(10.0, 10.0, 80.0, 80.0, true)]), [0, 1]);
    }
}
