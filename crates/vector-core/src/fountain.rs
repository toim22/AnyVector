//! Fountain fills: their axes, their color nodes, and the plain gradient other programs get.
//!
//! A gradient is kept in the unit box of its object (0,0 = top left, 1,1 = bottom right), and a
//! `space` transform takes that box to the page. `start` to `end` is the line the nodes are on.
//! `side` is the second axis, from `start`: the bands of a linear fill run along it, and it is the
//! other radius of the round and the rectangular ones. A gradient without it is as wide as it is
//! long, and square, in the unit box.

use crate::color::Color;
use crate::style::{Gradient, GradientKind, GradientStop};
use kurbo::{Affine, Point, Vec2};

/// How many straight pieces a transition that isn't straight is cut into for the exports.
const PIECES: usize = 50;

/// The nearest and the farthest a midpoint can be from its node.
const MID: (f64, f64) = (0.01, 0.99);

/// How close to the end of the line the first and the last node count as being there.
const END: f64 = 1e-3;

/// A direction taken through a transform (its translation doesn't count).
fn turn(a: Affine, v: Vec2) -> Vec2 {
    let c = a.as_coeffs();
    Vec2::new(c[0] * v.x + c[2] * v.y, c[1] * v.x + c[3] * v.y)
}

/// The vector a quarter turn on: from the right to down, as y grows downward.
fn quarter(v: Vec2) -> Vec2 {
    Vec2::new(-v.y, v.x)
}

impl GradientStop {
    /// A color node, with the midpoint of its transition halfway to the next one.
    pub fn new(pos: f64, color: Color) -> GradientStop {
        GradientStop { pos, color, mid: 0.5 }
    }
}

impl Gradient {
    // ------------------------------------------------------------------------------- colors

    /// The color between two neighboring nodes, `f` (0..1) of the way from `a` to `b`.
    pub(crate) fn between(&self, a: &GradientStop, b: &GradientStop, f: f64) -> Color {
        // both colors are half and half at the midpoint, and it goes straight on either side
        let m = a.mid.clamp(MID.0, MID.1);
        let mut f = if f < m { 0.5 * f / m } else { 0.5 + 0.5 * (f - m) / (1.0 - m) };
        if self.smooth {
            f = f * f * (3.0 - 2.0 * f);
        }
        match self.blend {
            0 => Color::lerp(a.color, b.color, f),
            k => crate::style::hue_lerp(a.color, b.color, f, k == 1),
        }
    }

    /// How far (0..1) between the nodes `a` and `b` a blend around the color wheel turns a corner:
    /// at every sixth of the wheel one part of the color (red, green or blue) starts or ends.
    fn corners(&self, a: &GradientStop, b: &GradientStop) -> Vec<f64> {
        if self.blend == 0 {
            return vec![];
        }
        let (h, way) = (a.color.to_hsb()[0], crate::style::hue_way(a.color, b.color, self.blend == 1));
        let m = a.mid.clamp(MID.0, MID.1);
        (-6..=12)
            .map(|k| (k as f64 * 60.0 - h) / way)
            .filter(|f| *f > 0.0 && *f < 1.0)
            .map(|f| {
                // back through the smooth transition and the midpoint, see `between`
                let f = if self.smooth { 0.5 - ((1.0 - 2.0 * f).asin() / 3.0).sin() } else { f };
                if f < 0.5 { f * 2.0 * m } else { m + (f - 0.5) * 2.0 * (1.0 - m) }
            })
            .collect()
    }

    /// The power the acceleration raises the way along the line to.
    pub(crate) fn hurry(&self) -> f64 {
        if self.accel.abs() > 1e-9 {
            2f64.powf(-self.accel / 50.0)
        } else {
            1.0
        }
    }

    /// Where on the line a node at `pos` shows: the acceleration moves the colors along it.
    pub fn on_line(&self, pos: f64) -> f64 {
        pos.clamp(0.0, 1.0).powf(1.0 / self.hurry())
    }

    /// The node position that shows at `t` of the line (see [`Gradient::on_line`]).
    pub fn from_line(&self, t: f64) -> f64 {
        t.clamp(0.0, 1.0).powf(self.hurry())
    }

    /// The same colors with plain nodes only, straight between them: acceleration, midpoints,
    /// smooth transitions and blends around the color wheel become nodes of their own. This is
    /// what a file format that has none of them gets.
    pub fn flattened(&self) -> Gradient {
        let s = self.sorted_stops();
        let curved = self.accel.abs() > 1e-9 || self.blend != 0 || self.smooth;
        if s.len() < 2 || (!curved && s.iter().all(|x| x.mid == 0.5)) {
            return self.clone();
        }
        let k = self.hurry();
        let mut cuts = vec![];
        if curved {
            for i in 1..PIECES {
                let u = i as f64 / PIECES as f64;
                cuts.push(u);
                if k != 1.0 {
                    // even steps of color too, where the acceleration crowds them together
                    cuts.push(u.powf(1.0 / k));
                }
            }
        }
        let mut out: Vec<GradientStop> = vec![];
        for w in s.windows(2) {
            let (p0, p1) = (w[0].pos.clamp(0.0, 1.0), w[1].pos.clamp(0.0, 1.0));
            let (t0, t1) = (p0.powf(1.0 / k), p1.powf(1.0 / k));
            let mut ts: Vec<f64> = cuts.iter().copied().filter(|t| *t > t0 + 1e-6 && *t < t1 - 1e-6).collect();
            // the way bends at the midpoint, and at the corners of the color wheel
            let bends = self.corners(&w[0], &w[1]).into_iter().chain((w[0].mid != 0.5).then(|| w[0].mid.clamp(MID.0, MID.1)));
            ts.extend(bends.map(|f| (p0 + (p1 - p0) * f).powf(1.0 / k)).filter(|t| *t > t0 && *t < t1));
            ts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            out.push(GradientStop::new(t0, w[0].color));
            out.extend(ts.into_iter().map(|t| GradientStop::new(t, self.between(&w[0], &w[1], (t.powf(k) - p0) / (p1 - p0)))));
            out.push(GradientStop::new(t1, w[1].color));
        }
        out.dedup_by(|b, a| (a.pos - b.pos).abs() < 1e-9 && a.color == b.color);
        Gradient { stops: out, accel: 0.0, blend: 0, smooth: false, ..self.clone() }
    }

    // --------------------------------------------------------------------------------- axes

    /// A gradient placed by its start point and its two axes on the page, as the importers find
    /// it.
    pub fn on_page(kind: GradientKind, stops: Vec<GradientStop>, (o, x, side): (Point, Vec2, Vec2), space: Affine) -> Gradient {
        let mut g = Gradient { kind, stops, ..Gradient::linear(Color::BLACK, Color::WHITE) };
        // only a conical fill has a side it turns to first
        let side = if kind != GradientKind::Conical && x.cross(side) < 0.0 { -side } else { side };
        g.set_axes(o, x, side, space);
        // and only the direction of a linear one's bands shows
        if let (GradientKind::Linear, Some(side)) = (kind, g.side) {
            let square = quarter(g.end - g.start);
            if side.cross(square).abs() < 1e-6 * side.hypot() * square.hypot() {
                g.side = None;
            }
        }
        g
    }

    /// The start point and the two axes on the page.
    pub fn axes(&self, space: Affine) -> (Point, Vec2, Vec2) {
        let line = self.end - self.start;
        let (o, x) = (space * self.start, turn(space, line));
        let Some(side) = self.side else { return (o, x, turn(space, quarter(line))) };
        let side = turn(space, side);
        let across = x.cross(side);
        if self.free_scale && across.abs() > 1e-6 * x.hypot() * side.hypot() {
            return (o, x, side);
        }
        // scaled proportionally: square on the page, whatever the shape of the object
        (o, x, if across < 0.0 { -quarter(x) } else { quarter(x) })
    }

    /// Places the gradient by its start point and its two axes on the page.
    pub fn set_axes(&mut self, o: Point, x: Vec2, side: Vec2, space: Affine) {
        let back = space.inverse();
        self.start = back * o;
        self.end = back * (o + x);
        let line = self.end - self.start;
        let side = turn(back, side);
        // the plain case needs no second axis (a rectangular fill without one ignores the
        // direction of its line)
        let plain = self.free_scale && (side - quarter(line)).hypot() < 1e-6 * line.hypot() && (self.kind != GradientKind::Rectangular || line.y.abs() < 1e-6 * line.x);
        self.side = if plain { None } else { Some(side) };
    }

    /// The gradient as it is painted: its line, and the space where its second axis is the plain
    /// one. All that paints, prints or exports a gradient goes through this.
    pub fn placed(&self, space: Affine) -> (Gradient, Affine) {
        let (o, x, side) = self.axes(space);
        if self.side.is_none() || x.cross(side).abs() < 1e-12 {
            return (self.clone(), space);
        }
        let frame = Affine::new([x.x, x.y, side.x, side.y, o.x, o.y]);
        (Gradient { start: Point::ZERO, end: Point::new(1.0, 0.0), side: None, ..self.clone() }, frame)
    }

    /// Free scale and skew: off, the second axis is kept square to the line on the page and as
    /// long. On, both stay as they are until one is changed.
    pub fn set_free_scale(&mut self, on: bool, space: Affine) {
        let (o, x, side) = self.axes(space);
        self.free_scale = on;
        self.set_axes(o, x, side, space);
        if !on {
            let (_, _, square) = self.axes(space);
            self.side = Some(turn(space.inverse(), square));
        }
    }

    /// Changes the kind. A linear fill runs across the object and the others from their center,
    /// so the line is placed again when it goes from one to the other: the same middle, the same
    /// reach.
    pub fn set_kind(&mut self, kind: GradientKind) {
        let was = std::mem::replace(&mut self.kind, kind);
        let line = self.end - self.start;
        match (was == GradientKind::Linear, kind == GradientKind::Linear) {
            (true, false) => {
                self.start += line / 2.0;
                self.side = self.side.map(|s| s / 2.0);
            }
            (false, true) => {
                self.start -= line;
                self.side = self.side.map(|s| s * 2.0);
            }
            _ => {}
        }
    }

    /// The point the gradient turns around: the middle of a linear one, the center of the others.
    pub fn center(&self) -> Point {
        match self.kind {
            GradientKind::Linear => self.start.midpoint(self.end),
            _ => self.start,
        }
    }

    /// The direction of the line on the page: degrees counterclockwise from the right, above -180
    /// and up to 180.
    pub fn angle(&self, space: Affine) -> f64 {
        let (_, x, _) = self.axes(space);
        let a = (-x.y).atan2(x.x).to_degrees();
        if a <= -180.0 + 1e-9 {
            180.0
        } else {
            a + 0.0
        }
    }

    /// Turns the gradient to an angle (see [`Gradient::angle`]) around its center. A linear one
    /// keeps its length in the unit box, so it goes on spanning the object as much as it did; the
    /// others keep their size on the page.
    pub fn set_angle(&mut self, deg: f64, space: Affine) {
        let (o, x, side) = self.axes(space);
        if x.hypot() < 1e-9 {
            return;
        }
        let by = Affine::rotate((self.angle(space) - deg).to_radians());
        let (mut nx, mut ns) = (turn(by, x), turn(by, side));
        let mut start = o;
        if self.kind == GradientKind::Linear {
            let back = space.inverse();
            let grow = turn(back, x).hypot() / turn(back, nx).hypot().max(1e-12);
            nx *= grow;
            ns *= grow;
            start = o + x / 2.0 - nx / 2.0;
        }
        self.set_axes(start, nx, ns, space);
    }

    /// How far the second axis leans from square to the line on the page, in degrees
    /// counterclockwise.
    pub fn skew(&self, space: Affine) -> f64 {
        let (_, x, side) = self.axes(space);
        let square = if x.cross(side) < 0.0 { -quarter(x) } else { quarter(x) };
        -square.cross(side).atan2(square.dot(side)).to_degrees() + 0.0
    }

    /// Leans the second axis (see [`Gradient::skew`]); its length on the page stays.
    pub fn set_skew(&mut self, deg: f64, space: Affine) {
        let (o, x, side) = self.axes(space);
        let square = if x.cross(side) < 0.0 { -quarter(x) } else { quarter(x) };
        if square.hypot() < 1e-9 {
            return;
        }
        let side = turn(Affine::rotate(-deg.clamp(-89.0, 89.0).to_radians()), square * (side.hypot() / square.hypot()));
        self.set_axes(o, x, side, space);
    }

    /// Places the line between two points of the page. The second axis turns and grows with it.
    pub fn place(&mut self, from: Point, to: Point, space: Affine) {
        let (_, x, side) = self.axes(space);
        let nx = to - from;
        if nx.hypot() < 1e-6 {
            return;
        }
        let ns = if x.hypot() < 1e-6 {
            quarter(nx)
        } else {
            turn(Affine::rotate(nx.atan2() - x.atan2()), side) * (nx.hypot() / x.hypot())
        };
        self.set_axes(from, nx, ns, space);
    }

    /// Places the line between two points of the page, square to its second axis and as wide as
    /// it is long there.
    pub fn place_square(&mut self, from: Point, to: Point, space: Affine) {
        let x = to - from;
        if x.hypot() > 1e-6 {
            self.set_axes(from, x, quarter(x), space);
        }
    }

    /// Moves the start or the end of the line to a point on the page (see [`Gradient::place`]).
    pub fn move_end(&mut self, end: bool, to: Point, space: Affine) {
        let (o, x, _) = self.axes(space);
        if end {
            self.place(o, to, space);
        } else {
            self.place(to, o + x, space);
        }
    }

    /// How long the line and the second axis are in the unit box (1 = the width or the height of
    /// the object).
    pub fn lengths(&self, space: Affine) -> (f64, f64) {
        let (_, _, side) = self.axes(space);
        ((self.end - self.start).hypot(), turn(space.inverse(), side).hypot())
    }

    /// Stretches the line and the second axis to these lengths (see [`Gradient::lengths`]),
    /// around the center of the gradient.
    pub fn set_lengths(&mut self, long: f64, wide: f64, space: Affine) {
        let (_, x, side) = self.axes(space);
        let (l, w) = self.lengths(space);
        if l < 1e-9 || w < 1e-9 {
            return;
        }
        let (nx, ns) = (x * (long.max(1e-3) / l), side * (wide.max(1e-3) / w));
        let c = space * self.center();
        let o = if self.kind == GradientKind::Linear { c - nx / 2.0 } else { c };
        self.set_axes(o, nx, ns, space);
    }

    /// Moves the center of the gradient to a point of the unit box.
    pub fn set_center(&mut self, c: Point) {
        let by = c - self.center();
        self.start += by;
        self.end += by;
    }

    /// Moves the end of the second axis to a point on the page. With free scale the line stays;
    /// without it the line turns and grows with it, as [`Gradient::move_end`] does the other way.
    pub fn move_side(&mut self, to: Point, space: Affine) {
        let (o, x, side) = self.axes(space);
        let ns = to - o;
        if ns.hypot() < 1e-6 {
            return;
        }
        if self.free_scale {
            if x.cross(ns).abs() > 1e-3 * x.hypot() * ns.hypot() {
                self.set_axes(o, x, ns, space);
            }
        } else if side.hypot() > 1e-6 {
            let nx = turn(Affine::rotate(ns.atan2() - side.atan2()), x) * (ns.hypot() / side.hypot());
            self.set_axes(o, nx, ns, space);
        }
    }

    /// Where the line passes nearest a point on the page (0 = start, 1 = end), and how far that is.
    pub fn along(&self, p: Point, space: Affine) -> (f64, f64) {
        let (o, x, _) = self.axes(space);
        let t = ((p - o).dot(x) / x.hypot2().max(1e-12)).clamp(0.0, 1.0);
        (t, (o + x * t - p).hypot())
    }

    // -------------------------------------------------------------------------------- nodes

    /// Puts the nodes in order, which is how they are counted. The first and the last one are the
    /// ends of the line: where a drawing has its outer nodes inside the line, the ends get nodes
    /// of the same colors, which changes nothing in how it looks.
    pub fn sort_stops(&mut self) {
        self.stops = self.sorted_stops();
        if let Some(a) = self.stops.first().filter(|s| s.pos > END) {
            self.stops.insert(0, GradientStop::new(0.0, a.color));
        }
        if let Some(b) = self.stops.last().filter(|s| s.pos < 1.0 - END) {
            self.stops.push(GradientStop::new(1.0, b.color));
        }
    }

    /// Whether node `i` (in order) is the first or the last one: those keep their place.
    pub fn is_end(&self, i: usize) -> bool {
        i == 0 || i + 1 >= self.stops.len()
    }

    /// Adds a node at `pos` with the color the gradient has there, or with `color`. Returns its
    /// number in order.
    pub fn add_stop(&mut self, pos: f64, color: Option<Color>) -> usize {
        self.sort_stops();
        if self.stops.len() < 2 {
            return 0;
        }
        let last = self.stops.len() - 1;
        let pos = pos.clamp(self.stops[0].pos, self.stops[last].pos);
        let color = color.unwrap_or_else(|| self.color_at(self.on_line(pos)));
        // always between the ends, which stay the first and the last
        let i = self.stops.iter().position(|s| s.pos > pos).unwrap_or(last).clamp(1, last);
        // the transition it cuts in two starts over with even halves
        self.stops[i - 1].mid = 0.5;
        self.stops.insert(i, GradientStop::new(pos, color));
        i
    }

    /// Slides node `i` along the line; the first and the last stay. Returns its number in the new
    /// order.
    pub fn move_stop(&mut self, i: usize, t: f64) -> usize {
        self.sort_stops();
        if self.is_end(i) {
            return i;
        }
        let (lo, hi) = (self.stops[0].pos, self.stops[self.stops.len() - 1].pos);
        let mut s = self.stops.remove(i);
        s.pos = t.clamp(lo, hi);
        // among nodes at the same place it stays on the side it came from
        let n = self.stops.len();
        let to = if self.stops[i - 1].pos > s.pos { self.stops.iter().position(|x| x.pos > s.pos).unwrap_or(n - 1) } else { self.stops[i..].iter().position(|x| x.pos >= s.pos).map(|k| i + k).unwrap_or(n - 1) };
        let to = to.clamp(1, n - 1);
        self.stops.insert(to, s);
        to
    }

    /// Removes node `i`; the first and the last can't be removed.
    pub fn remove_stop(&mut self, i: usize) -> bool {
        self.sort_stops();
        if self.is_end(i) {
            return false;
        }
        self.stops.remove(i);
        self.stops[i - 1].mid = 0.5;
        true
    }

    /// Where the midpoint after node `i` is on the line, when there is room for one.
    pub fn mid_pos(&self, i: usize) -> Option<f64> {
        let s = self.sorted_stops();
        let (a, b) = (s.get(i)?, s.get(i + 1)?);
        (b.pos - a.pos > 1e-6).then(|| a.pos + (b.pos - a.pos) * a.mid.clamp(MID.0, MID.1))
    }

    /// Moves the midpoint after node `i` to a place on the line.
    pub fn move_mid(&mut self, i: usize, t: f64) {
        self.sort_stops();
        if i + 1 < self.stops.len() {
            let (a, b) = (self.stops[i].pos, self.stops[i + 1].pos);
            if b - a > 1e-6 {
                self.stops[i].mid = ((t - a) / (b - a)).clamp(MID.0, MID.1);
            }
        }
    }

    /// Turns the colors around: the last one first.
    pub fn reverse(&mut self) {
        self.sort_stops();
        let old = std::mem::take(&mut self.stops);
        let n = old.len();
        self.stops = (0..n).rev().map(|i| GradientStop { pos: 1.0 - old[i].pos, color: old[i].color, mid: if i > 0 { 1.0 - old[i - 1].mid } else { 0.5 } }).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::rgb(255, 0, 0);
    const BLUE: Color = Color::rgb(0, 0, 255);

    /// A box 200 wide and 100 high at (10, 20) on the page.
    fn wide() -> Affine {
        Affine::translate((10.0, 20.0)) * Affine::scale_non_uniform(200.0, 100.0)
    }

    fn near(a: Point, b: Point) -> bool {
        (a - b).hypot() < 1e-6
    }

    /// The parameter a linear gradient has at a point of the page, as the renderer finds it.
    fn t_at(g: &Gradient, space: Affine, p: Point) -> f64 {
        let (g, space) = g.placed(space);
        let v = g.end - g.start;
        (space.inverse() * p - g.start).dot(v) / v.hypot2()
    }

    #[test]
    fn old_drawings_open_and_plain_gradients_are_written_as_before() {
        let old = r#"{"kind":"Linear","stops":[{"pos":0.0,"color":{"r":255,"g":0,"b":0,"a":255}},{"pos":1.0,"color":{"r":0,"g":0,"b":255,"a":255}}],"start":{"x":0.1,"y":0.2},"end":{"x":0.9,"y":0.7},"spread":"Pad"}"#;
        let g: Gradient = serde_json::from_str(old).unwrap();
        assert_eq!(g.side, None);
        assert!(g.stops.iter().all(|s| s.mid == 0.5));
        // nothing new in the file until a midpoint or the second axis is used
        let text = serde_json::to_string(&g).unwrap();
        assert!(!text.contains("mid") && !text.contains("side"), "{text}");
        // and it is painted in the same place, free scale or not
        for free_scale in [true, false] {
            let g = Gradient { free_scale, ..g.clone() };
            assert_eq!(g.placed(wide()), (g.clone(), wide()));
        }
        let mut g = g;
        g.stops[0].mid = 0.3;
        g.side = Some(Vec2::new(0.0, 0.5));
        let back: Gradient = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(back, g);
    }

    #[test]
    fn a_midpoint_is_where_the_colors_are_half_and_half() {
        let mut g = Gradient::linear(Color::BLACK, Color::WHITE);
        assert_eq!(g.mid_pos(0), Some(0.5));
        g.move_mid(0, 0.2);
        assert_eq!(g.color_at(0.2), Color::rgb(128, 128, 128));
        assert_eq!(g.color_at(0.1), Color::rgb(64, 64, 64));
        assert_eq!(g.color_at(0.6), Color::rgb(191, 191, 191));
        assert_eq!((g.color_at(0.0), g.color_at(1.0)), (Color::BLACK, Color::WHITE));
        // it never reaches the nodes
        g.move_mid(0, -1.0);
        assert_eq!(g.stops[0].mid, 0.01);
        // each transition has its own
        let mut g = Gradient::linear(Color::BLACK, Color::WHITE);
        g.add_stop(0.5, Some(RED));
        g.move_mid(1, 0.9);
        assert_eq!(g.mid_pos(0), Some(0.25));
        assert!((g.mid_pos(1).unwrap() - 0.9).abs() < 1e-9);
        assert_eq!(g.mid_pos(2), None);
    }

    #[test]
    fn flattened_gradients_show_the_same_colors() {
        let mut g = Gradient::linear(RED, BLUE);
        assert_eq!(g.flattened(), g);
        g.add_stop(0.4, Some(Color::rgb(255, 255, 0)));
        g.stops[1].mid = 0.2;
        // a midpoint alone takes just one more node
        assert_eq!(g.flattened().stops.len(), 4);
        for (accel, blend, smooth) in [(0.0, 0, false), (60.0, 0, false), (-100.0, 0, false), (100.0, 0, true), (0.0, 1, false), (0.0, 2, true)] {
            let g = Gradient { accel, blend, smooth, ..g.clone() };
            let f = g.flattened();
            assert!(f.accel == 0.0 && f.blend == 0 && !f.smooth && f.stops.iter().all(|s| s.mid == 0.5));
            for i in 0..=200 {
                let t = i as f64 / 200.0;
                let (a, b) = (g.color_at(t), f.color_at(t));
                let off = [(a.r, b.r), (a.g, b.g), (a.b, b.b)].iter().map(|(x, y)| x.abs_diff(*y)).max().unwrap();
                assert!(off <= 6, "accel {accel} blend {blend} smooth {smooth} at {t}: {a:?} {b:?}");
            }
        }
        // a sudden change of color stays one
        let hard = Gradient { stops: vec![GradientStop::new(0.0, RED), GradientStop::new(0.5, RED), GradientStop::new(0.5, BLUE), GradientStop::new(1.0, BLUE)], smooth: true, ..Gradient::linear(RED, BLUE) };
        let f = hard.flattened();
        assert_eq!((f.color_at(0.49), f.color_at(0.51)), (RED, BLUE));
    }

    #[test]
    fn changing_the_kind_moves_the_line() {
        // the two plain gradients turn into each other
        let mut g = Gradient::linear(RED, BLUE);
        g.set_kind(GradientKind::Elliptical);
        assert_eq!(g, Gradient::radial(RED, BLUE));
        g.set_kind(GradientKind::Conical);
        assert_eq!((g.start, g.end), (Point::new(0.5, 0.5), Point::new(1.0, 0.5)));
        g.set_kind(GradientKind::Linear);
        assert_eq!(g, Gradient::linear(RED, BLUE));
        // the same kind again changes nothing
        g.set_kind(GradientKind::Linear);
        assert_eq!(g, Gradient::linear(RED, BLUE));
    }

    #[test]
    fn the_angle_is_the_one_seen_on_the_page() {
        let mut g = Gradient::linear(RED, BLUE);
        assert_eq!(g.angle(wide()), 0.0);
        g.set_angle(90.0, wide());
        // from the bottom to the top, all the height of the object
        assert!(near(g.start, Point::new(0.5, 1.0)) && near(g.end, Point::new(0.5, 0.0)), "{g:?}");
        assert!((g.angle(wide()) - 90.0).abs() < 1e-9);
        g.set_angle(45.0, wide());
        assert!((g.angle(wide()) - 45.0).abs() < 1e-9);
        let (_, x, side) = g.axes(wide());
        assert!((x.x + x.y).abs() < 1e-9 && x.x > 0.0);
        // the bands are square to the line on the page
        assert!(x.dot(side).abs() < 1e-6 && g.skew(wide()).abs() < 1e-6);
        let c = wide() * Point::new(0.5, 0.5);
        for d in [-30.0, 25.0] {
            assert!((t_at(&g, wide(), c + Vec2::new(d, d)) - 0.5).abs() < 1e-9);
        }
        // back where it was, with nothing left behind
        g.set_angle(0.0, wide());
        assert!(near(g.start, Point::new(0.0, 0.5)) && near(g.end, Point::new(1.0, 0.5)) && g.side.is_none(), "{g:?}");
        g.set_angle(180.0, wide());
        assert_eq!(g.angle(wide()), 180.0);
        g.set_angle(-180.0, wide());
        assert_eq!(g.angle(wide()), 180.0);
        // a round one turns on its center, the size it was
        let mut r = Gradient::radial(RED, BLUE);
        r.set_angle(90.0, wide());
        assert!(near(r.start, Point::new(0.5, 0.5)));
        let (_, x, side) = r.axes(wide());
        assert!((x - Vec2::new(0.0, -100.0)).hypot() < 1e-6 && (side - Vec2::new(50.0, 0.0)).hypot() < 1e-6, "{x:?} {side:?}");
    }

    #[test]
    fn moving_an_end_turns_the_bands_with_the_line() {
        let mut g = Gradient::linear(RED, BLUE);
        g.move_end(true, Point::new(110.0, 120.0), wide());
        assert!(near(wide() * g.start, Point::new(10.0, 70.0)) && near(wide() * g.end, Point::new(110.0, 120.0)));
        let (_, x, side) = g.axes(wide());
        assert!(x.dot(side).abs() < 1e-6);
        g.move_end(false, Point::new(110.0, 20.0), wide());
        assert!(near(wide() * g.end, Point::new(110.0, 120.0)) && near(wide() * g.start, Point::new(110.0, 20.0)));
        assert!(g.skew(wide()).abs() < 1e-6);
        // onto the other end: no line would be left
        let before = g.clone();
        g.move_end(true, Point::new(110.0, 20.0), wide());
        assert_eq!(g, before);
    }

    #[test]
    fn the_second_axis_skews_and_stretches() {
        let mut g = Gradient::radial(RED, BLUE);
        let c = wide() * g.start;
        g.move_side(c + Vec2::new(0.0, 25.0), wide());
        assert_eq!((g.start, g.end), (Point::new(0.5, 0.5), Point::new(1.0, 0.5)));
        let (p, space) = g.placed(wide());
        assert_eq!((p.start, p.end, p.side), (Point::ZERO, Point::new(1.0, 0.0), None));
        // half the height now: the edge of the circle is at 25 points
        assert!(near(space * Point::new(0.0, 1.0), c + Vec2::new(0.0, 25.0)) && near(space * Point::new(1.0, 0.0), c + Vec2::new(100.0, 0.0)));
        g.set_skew(30.0, wide());
        assert!((g.skew(wide()) - 30.0).abs() < 1e-9);
        assert!((g.axes(wide()).2.hypot() - 25.0).abs() < 1e-9);
        // off: square and as long as the line, also when the object is stretched later
        g.set_free_scale(false, wide());
        assert_eq!(g.skew(wide()), 0.0);
        for space in [wide(), Affine::scale_non_uniform(60.0, 400.0)] {
            let (_, x, side) = g.axes(space);
            assert!(x.dot(side).abs() < 1e-6 && (x.hypot() - side.hypot()).abs() < 1e-6);
        }
        // and its handle turns the line with it
        g.move_side(c + Vec2::new(-40.0, 0.0), wide());
        assert!(near(wide() * g.end, c + Vec2::new(0.0, 40.0)), "{g:?}");
        // on again: it stays as it looks
        let look = g.axes(wide());
        g.set_free_scale(true, wide());
        let now = g.axes(wide());
        assert!(near(look.0, now.0) && (look.1 - now.1).hypot() < 1e-6 && (look.2 - now.2).hypot() < 1e-6);
        // an axis along the line can't be used: square instead
        g.side = Some(g.end - g.start);
        let (_, x, side) = g.axes(wide());
        assert!(x.dot(side).abs() < 1e-6 && side.hypot() > 1.0);
    }

    #[test]
    fn nodes_are_added_moved_and_removed() {
        // stops in any order, as old files may have them
        let mut g = Gradient { stops: vec![GradientStop::new(1.0, BLUE), GradientStop::new(0.0, RED)], ..Gradient::linear(RED, BLUE) };
        let i = g.add_stop(0.25, None);
        assert_eq!((i, g.stops.len()), (1, 3));
        assert_eq!(g.stops.iter().map(|s| s.pos).collect::<Vec<_>>(), [0.0, 0.25, 1.0]);
        assert_eq!(g.stops[1].color, Color::rgb(191, 0, 64));
        assert_eq!(g.add_stop(0.6, Some(Color::WHITE)), 2);
        // past its neighbor: its number changes with it
        assert_eq!(g.move_stop(1, 0.8), 2);
        assert_eq!(g.stops[2].color, Color::rgb(191, 0, 64));
        assert_eq!(g.move_stop(2, 0.1), 1);
        // never past the ends, which stay where they are
        assert_eq!(g.move_stop(1, 7.0), 2);
        assert_eq!(g.stops[2].pos, 1.0);
        assert_eq!(g.move_stop(2, -7.0), 1);
        assert_eq!((g.move_stop(0, 0.5), g.stops[0].pos), (0, 0.0));
        assert_eq!((g.move_stop(3, 0.5), g.stops[3].pos), (3, 1.0));
        assert!(!g.remove_stop(0) && !g.remove_stop(3) && !g.remove_stop(9));
        assert!(g.remove_stop(1) && g.remove_stop(1) && !g.remove_stop(1));
        assert_eq!(g.stops, [GradientStop::new(0.0, RED), GradientStop::new(1.0, BLUE)]);
        // at the very ends too, the new node is a middle one
        assert_eq!((g.add_stop(0.0, Some(Color::WHITE)), g.add_stop(1.0, Some(Color::BLACK))), (1, 2));
        assert_eq!((g.stops[0].color, g.stops[3].color), (RED, BLUE));
    }

    #[test]
    fn outer_nodes_inside_the_line_can_be_edited() {
        // as the color band let one drag them before, and as other programs write them
        let old = Gradient { stops: vec![GradientStop::new(0.7, BLUE), GradientStop::new(0.2, RED)], ..Gradient::linear(RED, BLUE) };
        let mut g = old.clone();
        g.sort_stops();
        assert_eq!(g.stops.iter().map(|s| (s.pos, s.color)).collect::<Vec<_>>(), [(0.0, RED), (0.2, RED), (0.7, BLUE), (1.0, BLUE)]);
        for i in 0..=100 {
            assert_eq!(g.color_at(i as f64 / 100.0), old.color_at(i as f64 / 100.0));
        }
        // they are nodes like the others now, and it is done once
        assert_eq!(g.move_stop(1, 0.4), 1);
        assert!(g.remove_stop(2));
        g.sort_stops();
        assert_eq!(g.stops.iter().map(|s| s.pos).collect::<Vec<_>>(), [0.0, 0.4, 1.0]);
        // a new node goes where it was asked for
        let mut g = old;
        assert_eq!(g.add_stop(0.1, Some(Color::WHITE)), 1);
        assert_eq!(g.stops[1].pos, 0.1);
    }

    #[test]
    fn nodes_follow_the_acceleration_along_the_line() {
        let mut g = Gradient { accel: 60.0, ..Gradient::linear(RED, BLUE) };
        let before: Vec<Color> = (0..=20).map(|i| g.color_at(i as f64 / 20.0)).collect();
        // where the middle of the colors shows, and back
        let t = g.on_line(0.5);
        assert!((g.from_line(t) - 0.5).abs() < 1e-9 && (t - 0.5).abs() > 0.05, "{t}");
        assert_eq!(g.color_at(t), Color::rgb(128, 0, 128));
        // a node added there has that color, and nothing else changes
        let i = g.add_stop(0.5, None);
        assert_eq!(g.stops[i].color, Color::rgb(128, 0, 128));
        for (i, a) in before.iter().enumerate() {
            let b = g.color_at(i as f64 / 20.0);
            assert!(a.r.abs_diff(b.r) <= 1 && a.b.abs_diff(b.b) <= 1, "{i}: {a:?} {b:?}");
        }
    }

    #[test]
    fn a_gradient_is_sized_and_placed_by_numbers() {
        let mut g = Gradient::radial(RED, BLUE);
        assert_eq!(g.lengths(wide()), (0.5, 0.5));
        g.set_lengths(0.25, 0.5, wide());
        assert_eq!((g.start, g.end), (Point::new(0.5, 0.5), Point::new(0.75, 0.5)));
        let (l, w) = g.lengths(wide());
        assert!((l - 0.25).abs() < 1e-9 && (w - 0.5).abs() < 1e-9);
        g.set_center(Point::new(0.2, 0.3));
        assert!(near(g.start, Point::new(0.2, 0.3)) && near(g.end, Point::new(0.45, 0.3)));
        // a linear one grows on both sides of its middle
        let mut g = Gradient::linear(RED, BLUE);
        g.set_lengths(0.5, 0.5, wide());
        assert!(near(g.start, Point::new(0.25, 0.5)) && near(g.end, Point::new(0.75, 0.5)));
        g.set_center(Point::new(0.5, 0.25));
        assert!(near(g.start, Point::new(0.25, 0.25)) && near(g.end, Point::new(0.75, 0.25)));
        // drawn between two points of the page, it is square there
        g.place_square(Point::new(20.0, 100.0), Point::new(120.0, 50.0), wide());
        let (o, x, side) = g.axes(wide());
        assert!(near(o, Point::new(20.0, 100.0)) && (x - Vec2::new(100.0, -50.0)).hypot() < 1e-6 && (side - Vec2::new(50.0, 100.0)).hypot() < 1e-6);
        assert!(g.skew(wide()).abs() < 1e-9);
        // placed again, it keeps its shape
        g.set_skew(20.0, wide());
        g.place(Point::new(20.0, 30.0), Point::new(60.0, 30.0), wide());
        assert!((g.skew(wide()) - 20.0).abs() < 1e-6 && (g.axes(wide()).2.hypot() - 40.0).abs() < 1e-6);
    }

    #[test]
    fn reversed_gradients_are_mirrored() {
        let mut g = Gradient::linear(RED, BLUE);
        g.add_stop(0.3, Some(Color::WHITE));
        g.move_mid(1, 0.4);
        let old = g.clone();
        g.reverse();
        for i in 0..=100 {
            let t = i as f64 / 100.0;
            let (a, b) = (old.color_at(t), g.color_at(1.0 - t));
            assert!(a.r.abs_diff(b.r) <= 1 && a.g.abs_diff(b.g) <= 1 && a.b.abs_diff(b.b) <= 1, "{t}: {a:?} {b:?}");
        }
        g.reverse();
        assert!(g.stops.iter().zip(&old.stops).all(|(a, b)| a.color == b.color && (a.pos - b.pos).abs() < 1e-9 && (a.mid - b.mid).abs() < 1e-9));
    }
}
