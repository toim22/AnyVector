//! The geometry of guidelines (#176, #190). Every guideline is a line at an angle, counter-clockwise
//! from horizontal; a horizontal and a vertical one are the lines at 0 and 90 degrees, placed by
//! one coordinate only. Also the preset guidelines of a page.

use crate::document::{Guide, GuideKind};
use crate::Color;
use kurbo::{Affine, Point, Rect, Vec2};

/// An angled guideline this close (degrees) to level or upright is a horizontal or vertical one.
const ON_AXIS: f64 = 1e-6;

impl Guide {
    pub fn new(kind: GuideKind, pos: Point, color: Color) -> Guide {
        Guide { kind, pos, locked: false, color, preset: 0 }
    }

    /// The angle in degrees: 0 for a horizontal guideline, 90 for a vertical one.
    pub fn angle(&self) -> f64 {
        match self.kind {
            GuideKind::Horizontal => 0.0,
            GuideKind::Vertical => 90.0,
            GuideKind::Angled(a) => a,
        }
    }

    /// The way the line runs (y grows downwards on the page).
    pub fn dir(&self) -> Vec2 {
        match self.kind {
            GuideKind::Horizontal => Vec2::new(1.0, 0.0),
            GuideKind::Vertical => Vec2::new(0.0, -1.0),
            GuideKind::Angled(a) => Vec2::new(a.to_radians().cos(), -a.to_radians().sin()),
        }
    }

    /// The point of the line nearest to `p`.
    pub fn nearest(&self, p: Point) -> Point {
        match self.kind {
            GuideKind::Horizontal => Point::new(p.x, self.pos.y),
            GuideKind::Vertical => Point::new(self.pos.x, p.y),
            GuideKind::Angled(_) => {
                let d = self.dir();
                self.pos + d * (p - self.pos).dot(d)
            }
        }
    }

    /// How far `p` is from the line.
    pub fn distance(&self, p: Point) -> f64 {
        (p - self.nearest(p)).hypot()
    }

    /// This guideline as the line through `p` at `deg` degrees. Changed by hand, a preset
    /// guideline is an ordinary one.
    pub fn through(&self, p: Point, deg: f64) -> Guide {
        let a = deg.rem_euclid(180.0);
        let (kind, pos) = if a < ON_AXIS || a > 180.0 - ON_AXIS {
            (GuideKind::Horizontal, Point::new(0.0, p.y))
        } else if (a - 90.0).abs() < ON_AXIS {
            (GuideKind::Vertical, Point::new(p.x, 0.0))
        } else {
            (GuideKind::Angled(deg), p)
        };
        Guide { kind, pos, preset: 0, ..self.clone() }
    }

    /// Moved by `by`: a horizontal guideline up or down only, a vertical one sideways only.
    pub fn moved(&self, by: Vec2) -> Guide {
        if by == Vec2::ZERO {
            return self.clone();
        }
        self.through(self.pos + by, self.angle())
    }

    /// Turned around `c` to `deg` degrees.
    pub fn turned(&self, c: Point, deg: f64) -> Guide {
        if deg == self.angle() {
            return self.clone();
        }
        // counter-clockwise on the page, where y grows downwards
        let turn = Affine::rotate_about(-(deg - self.angle()).to_radians(), c);
        self.through(turn * self.nearest(c), deg)
    }

    /// Where this guideline crosses `other` (None when they run the same way).
    pub fn crossing(&self, other: &Guide) -> Option<Point> {
        let (a, b) = (self.dir(), other.dir());
        let k = a.cross(b);
        if k.abs() < 1e-9 {
            return None;
        }
        Some(self.pos + a * ((other.pos - self.pos).cross(b) / k))
    }
}

/// The preset guidelines (Options ▸ Document ▸ Guidelines ▸ Presets). The number is what the
/// guidelines of a preset keep in [`Guide::preset`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum GuidePreset {
    OneInchMargins = 1,
    Bleed = 2,
    PageBorders = 3,
    PrintableArea = 4,
    ThreeColumns = 5,
    BasicGrid = 6,
    UpperLeftGrid = 7,
}

const INCH: f64 = 72.0;

impl GuidePreset {
    pub const ALL: [GuidePreset; 7] = [
        GuidePreset::OneInchMargins,
        GuidePreset::Bleed,
        GuidePreset::PageBorders,
        GuidePreset::PrintableArea,
        GuidePreset::ThreeColumns,
        GuidePreset::BasicGrid,
        GuidePreset::UpperLeftGrid,
    ];

    /// The guidelines of this preset on a page; `printable` is the part of it that can be printed.
    pub fn guides(self, page: Rect, bleed: f64, printable: Rect, color: Color) -> Vec<Guide> {
        let (xs, ys) = self.lines(page, bleed, printable);
        let new = |kind, pos| Guide { preset: self as u8, ..Guide::new(kind, pos, color) };
        let upright = xs.into_iter().map(|x| new(GuideKind::Vertical, Point::new(x, 0.0)));
        upright.chain(ys.into_iter().map(|y| new(GuideKind::Horizontal, Point::new(0.0, y)))).collect()
    }

    /// x of the vertical ones, y of the horizontal ones.
    fn lines(self, page: Rect, bleed: f64, printable: Rect) -> (Vec<f64>, Vec<f64>) {
        let sides = |r: Rect| (vec![r.x0, r.x1], vec![r.y0, r.y1]);
        match self {
            GuidePreset::OneInchMargins => sides(page.inflate(-INCH, -INCH)),
            GuidePreset::Bleed => sides(page.inflate(bleed, bleed)),
            GuidePreset::PageBorders => sides(page),
            GuidePreset::PrintableArea => sides(printable),
            // three columns a quarter inch apart between half inch margins
            GuidePreset::ThreeColumns => {
                let (m, gap) = (INCH / 2.0, INCH / 4.0);
                let col = (page.width() - 2.0 * m - 2.0 * gap) / 3.0;
                let xs = (0..3).flat_map(|i| {
                    let x = page.x0 + m + i as f64 * (col + gap);
                    [x, x + col]
                });
                (xs.collect(), vec![page.y0 + m, page.y1 - m])
            }
            // every inch, or a round number of inches apart on a page too big for that
            GuidePreset::BasicGrid => {
                let step = INCH * (page.width().max(page.height()) / INCH / 50.0).ceil().max(1.0);
                let axis = |a: f64, b: f64| (0..).map(|i| a + i as f64 * step).take_while(|v| *v <= b + 1e-6).collect::<Vec<f64>>();
                (axis(page.x0, page.x1), axis(page.y0, page.y1))
            }
            GuidePreset::UpperLeftGrid => {
                let axis = |a: f64| (0..=4).map(|i| a + i as f64 * INCH).collect::<Vec<f64>>();
                (axis(page.x0), axis(page.y0))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guide(deg: f64, x: f64, y: f64) -> Guide {
        Guide::new(GuideKind::Horizontal, Point::ZERO, Color::BLACK).through(Point::new(x, y), deg)
    }

    fn near(a: Point, b: Point) -> bool {
        (a - b).hypot() < 1e-6
    }

    #[test]
    fn an_angled_guideline_is_a_line_like_the_others() {
        // up to the right at 45 degrees, y down
        let g = guide(45.0, 100.0, 100.0);
        assert_eq!(g.kind, GuideKind::Angled(45.0));
        assert!(g.distance(Point::new(150.0, 50.0)) < 1e-9);
        assert!((g.distance(Point::new(150.0, 150.0)) - 50.0 * 2f64.sqrt()).abs() < 1e-9);
        assert!(near(g.nearest(Point::new(150.0, 150.0)), Point::new(100.0, 100.0)));
        // dragged, it goes where it is taken
        let m = g.moved(Vec2::new(30.0, 0.0));
        assert_eq!((m.kind, m.pos), (GuideKind::Angled(45.0), Point::new(130.0, 100.0)));
        // horizontal and vertical ones keep the one coordinate that places them
        assert_eq!(guide(0.0, 40.0, 60.0).moved(Vec2::new(9.0, 5.0)).pos, Point::new(0.0, 65.0));
        assert_eq!(guide(90.0, 40.0, 60.0).moved(Vec2::new(9.0, 5.0)).pos, Point::new(49.0, 0.0));
    }

    #[test]
    fn turned_to_level_or_upright_it_is_horizontal_or_vertical_again() {
        let c = Point::new(200.0, 300.0);
        let g = guide(0.0, 0.0, 300.0);
        let a = g.turned(c, 30.0);
        assert_eq!(a.kind, GuideKind::Angled(30.0));
        assert!(a.distance(c) < 1e-9);
        // counter-clockwise: right of the center the line is above it
        let right = a.nearest(Point::new(300.0, 300.0));
        assert!(right.x > c.x && right.y < c.y, "{right:?}");
        assert_eq!(a.turned(c, 90.0).kind, GuideKind::Vertical);
        assert!((a.turned(c, 90.0).pos.x - 200.0).abs() < 1e-9);
        for deg in [0.0, 180.0, -180.0, 360.0, 180.0 - 1e-13, -1e-13] {
            let h = a.turned(c, deg);
            assert_eq!(h.kind, GuideKind::Horizontal, "{deg}");
            assert!((h.pos.y - 300.0).abs() < 1e-9);
        }
        // around a center off the line, the line keeps its distance to it
        let off = Point::new(200.0, 350.0);
        assert!((g.turned(off, 77.0).distance(off) - 50.0).abs() < 1e-9);
        // an angle typed out of 0..180 stays as typed
        assert_eq!(g.turned(c, -30.0).kind, GuideKind::Angled(-30.0));
    }

    #[test]
    fn crossings() {
        let p = Point::new(120.0, 80.0);
        assert!(near(guide(0.0, 0.0, 80.0).crossing(&guide(90.0, 120.0, 0.0)).unwrap(), p));
        assert!(near(guide(30.0, 120.0, 80.0).crossing(&guide(135.0, 120.0, 80.0)).unwrap(), p));
        assert!(guide(30.0, 0.0, 0.0).crossing(&guide(210.0, 5.0, 9.0)).is_none());
    }

    #[test]
    fn presets() {
        let page = Rect::new(0.0, 0.0, 612.0, 792.0);
        for p in GuidePreset::ALL {
            let g = p.guides(page, 9.0, Rect::new(18.0, 18.0, 594.0, 774.0), Color::BLACK);
            assert!(g.len() >= 4 && g.iter().all(|g| g.preset == p as u8 && !g.locked), "{p:?}");
        }
        // the places
        let (xs, ys) = GuidePreset::OneInchMargins.lines(page, 0.0, page);
        assert_eq!((xs, ys), (vec![72.0, 540.0], vec![72.0, 720.0]));
        assert_eq!(GuidePreset::Bleed.lines(page, 9.0, page).0, vec![-9.0, 621.0]);
        assert_eq!(GuidePreset::ThreeColumns.lines(page, 0.0, page).0, vec![36.0, 204.0, 222.0, 390.0, 408.0, 576.0]);
        // a page of many metres doesn't get thousands of lines
        let (xs, ys) = GuidePreset::BasicGrid.lines(Rect::new(0.0, 0.0, 30000.0, 90000.0), 0.0, page);
        assert!(xs.len() + ys.len() < 80 && ys.len() > 25, "{} {}", xs.len(), ys.len());
    }

    #[test]
    fn a_preset_guideline_changed_by_hand_is_an_ordinary_one() {
        let g = Guide { preset: 1, ..guide(0.0, 0.0, 72.0) };
        assert_eq!(g.moved(Vec2::ZERO).preset, 1);
        assert_eq!(g.moved(Vec2::new(0.0, 3.0)).preset, 0);
        assert_eq!(g.turned(Point::ZERO, 45.0).preset, 0);
    }

    /// A drawing saved before the presets has no such field.
    #[test]
    fn old_drawings_load() {
        let v = serde_json::json!({ "kind": { "Angled": 30.0 }, "pos": serde_json::to_value(Point::new(1.0, 2.0)).unwrap(), "locked": true, "color": serde_json::to_value(Color::BLACK).unwrap() });
        let g: Guide = serde_json::from_value(v).unwrap();
        assert_eq!((g.preset, g.locked, g.angle()), (0, true, 30.0));
    }
}
