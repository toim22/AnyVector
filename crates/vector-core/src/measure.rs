//! How much area objects cover and how long their outlines are (#128), as they are drawn on the page.

use crate::document::SymbolDef;
use crate::geom;
use crate::object::{blend_steps, EllipseKind, ObjKind, Object};
use crate::path::bez_length;
use crate::style::Fill;
use crate::text;
use crate::units::{Measure, Unit};
use kurbo::{BezPath, Ellipse, PathEl, Shape};
use std::collections::HashMap;
use std::sync::Arc;

/// Two polygons whose areas differ by less than this part are the same outline.
const SAME: f64 = 1e-4;
/// How finely outlines that cross each other are flattened, in points.
const FINE: f64 = 0.001;

/// An area in square points and a length in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measured {
    pub area: f64,
    pub length: f64,
}

impl Measured {
    /// Both as they are read in a unit at the drawing's scale, "5000.00 mm²" and "300.00 mm".
    pub fn texts(self, u: Unit, m: impl Into<Measure>) -> (String, String) {
        let (per, unit) = (u.points_per_unit(m), if u == Unit::Inches { "in" } else { u.suffix() });
        // less than one gets more decimals
        let number = |v: f64| {
            let decimals = if v > 0.0 && v < 1.0 { (2.0 - v.log10().floor()).min(9.0) as usize } else { 2 };
            format!("{v:.decimals$} {unit}")
        };
        (format!("{}²", number(self.area / (per * per))), number(self.length / per))
    }
}

impl std::ops::AddAssign for Measured {
    fn add_assign(&mut self, o: Measured) {
        self.area += o.area;
        self.length += o.length;
    }
}

/// The area `o` covers and the length of its outline. A line has only a length, a dimension neither;
/// members of a group add up, also where they lie over each other. `symbols` are those of the document.
pub fn measure(o: &Object, symbols: &[SymbolDef]) -> Measured {
    let mut sum = Measured::default();
    match &o.kind {
        _ if !o.visible => {}
        ObjKind::Dimension(_) => {}
        ObjKind::Group(c) => c.iter().for_each(|x| sum += measure(x, symbols)),
        ObjKind::PowerClip { frame, .. } => sum = measure(frame, symbols),
        ObjKind::Blend(b) => b.stacked(&blend_steps(b, || 0)).into_iter().for_each(|x| sum += measure(x, symbols)),
        ObjKind::Symbol(id) => {
            for x in symbols.iter().filter(|s| s.id == *id).flat_map(|s| &s.objects) {
                let mut x = x.clone();
                x.apply_transform(o.transform);
                sum += measure(&x, symbols);
            }
        }
        // the curves drawn for an ellipse are only close to it
        ObjKind::Ellipse(e) if e.kind == EllipseKind::Ellipse && !o.effects.warps_geometry() => {
            let r = (e.w / 2.0, e.h / 2.0);
            let e = o.transform * Ellipse::new(r, r, 0.0);
            sum = Measured { area: e.area().abs(), length: e.perimeter(1e-6) };
        }
        // letters that touch add up; the same letter is measured once, however often it is there
        ObjKind::Text(t) if !o.effects.warps_geometry() => {
            let l = text::layout_shared(t);
            let mut known: HashMap<_, Measured> = HashMap::new();
            for g in &l.glyphs {
                let a = o.transform * g.transform;
                let [xx, xy, yx, yy, ..] = a.as_coeffs().map(f64::to_bits);
                sum += *known.entry((Arc::as_ptr(&g.path), [xx, xy, yx, yy])).or_insert_with(|| outline(&(a * (*g.path).clone()), false, false));
            }
            l.decorations.iter().for_each(|(r, _)| sum += outline(&(o.transform * r.to_path(0.1)), false, false));
        }
        // an open curve covers something when it is filled
        k => sum = outline(&o.world_path(), o.style.even_odd && !matches!(k, ObjKind::Text(_)), matches!(k, ObjKind::Path(_)) && !matches!(o.style.fill, Fill::None)),
    }
    sum
}

/// The length of a path and the area its closed outlines cover, with `open` also the open ones.
/// A path with a broken number in it has neither.
fn outline(path: &BezPath, even_odd: bool, open: bool) -> Measured {
    if !path.is_finite() {
        return Measured::default();
    }
    let mut outlines = geom::subpaths(path);
    let length = outlines.iter().map(bez_length).sum();
    if !open {
        outlines.retain(|p| matches!(p.elements().last(), Some(PathEl::ClosePath)));
    }
    Measured { area: covered(&outlines, even_odd), length }
}

/// The area outlines cover together. Polygons tell what is inside; each ring of theirs that is one
/// of the outlines, with nothing across it, counts with the area of the outline itself.
fn covered(outlines: &[BezPath], even_odd: bool) -> f64 {
    let Some(r) = outlines.iter().map(|p| p.bounding_box()).reduce(|a, b| a.union(b)) else { return 0.0 };
    let all: BezPath = outlines.iter().flat_map(|p| p.elements().iter().copied()).collect();
    let rings = |tol: f64| {
        let mut own: Vec<(f64, f64)> = outlines.iter().map(|p| (geom::area_size(&geom::flatten(p, tol)), p.area().abs())).collect();
        own.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut crossed = false;
        let sum: f64 = geom::filled_area(&all, even_odd, tol)
            .iter()
            .map(|ring| {
                let a = geom::ring_area(ring);
                let i = own.partition_point(|o| o.0 < a.abs() * (1.0 - SAME));
                match own.get(i) {
                    Some(o) if o.0 <= a.abs() * (1.0 + SAME) => o.1.copysign(a),
                    _ => {
                        crossed = true;
                        a
                    }
                }
            })
            .sum();
        (sum.abs(), crossed)
    };
    match rings(geom::tolerance_for(r)) {
        (_, true) => rings(FINE).0,
        (area, _) => area,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;
    use crate::document::SymbolDef;
    use crate::object::{BlendObj, CornerType, EllipseShape, RectShape};
    use crate::path::NodePath;
    use crate::style::Style;
    use crate::text::{CharFormat, TextObj};
    use kurbo::{Affine, Circle, Rect};
    use std::f64::consts::PI;

    const MM: f64 = 72.0 / 25.4;

    fn object(id: u64, kind: ObjKind) -> Object {
        Object::new(id, kind, Affine::translate((30.0, 40.0)), Style::default())
    }

    fn rect(id: u64, w: f64, h: f64) -> Object {
        object(id, ObjKind::Rect(RectShape { w, h, radii: [0.0; 4], corner: CornerType::Round }))
    }

    /// A curve of these outlines; `filled` with a color.
    fn curve(outlines: &[BezPath], even_odd: bool, filled: bool) -> Object {
        let all: BezPath = outlines.iter().flat_map(|p| p.elements().iter().copied()).collect();
        let mut o = object(1, ObjKind::Path(NodePath::from_bez(&all)));
        o.style.even_odd = even_odd;
        o.style.fill = if filled { Fill::Solid(Color::BLACK) } else { Fill::None };
        o
    }

    fn square(at: f64, size: f64) -> BezPath {
        Rect::new(at, at, at + size, at + size).to_path(0.1)
    }

    fn of(o: &Object) -> Measured {
        measure(o, &[])
    }

    #[track_caller]
    fn is(m: Measured, area: f64, length: f64) {
        assert!((m.area - area).abs() <= area * 1e-9 && (m.length - length).abs() <= length * 1e-6, "{m:?}, not {area} and {length}");
    }

    #[test]
    fn plain_shapes_measure_exactly() {
        let mm2 = MM * MM;
        let mut r = rect(1, 100.0 * MM, 50.0 * MM);
        is(of(&r), 5000.0 * mm2, 300.0 * MM);
        // turned it is as large as before
        r.apply_transform(Affine::rotate(0.7));
        is(of(&r), 5000.0 * mm2, 300.0 * MM);
        r.apply_transform(Affine::scale(2.0));
        is(of(&r), 20000.0 * mm2, 600.0 * MM);
        let circle = |w: f64, h: f64| object(1, ObjKind::Ellipse(EllipseShape { w, h, kind: EllipseKind::Ellipse, start: 90.0, end: 90.0, clockwise: false }));
        is(of(&circle(100.0 * MM, 100.0 * MM)), PI * 2500.0 * mm2, PI * 100.0 * MM);
        let mut e = circle(100.0, 100.0);
        e.transform = Affine::rotate(0.4) * Affine::scale_non_uniform(2.0, 1.0);
        assert!((of(&e).area - PI * 5000.0).abs() < 1e-6 && (of(&e).length - 484.4224).abs() < 1e-3, "{:?}", of(&e));
    }

    #[test]
    fn holes_are_left_out_and_islands_count() {
        let nested = [square(0.0, 100.0), square(20.0, 60.0), square(40.0, 20.0)];
        is(of(&curve(&nested, true, true)), 10000.0 - 3600.0 + 400.0, 4.0 * 180.0);
        // the other fill rule leaves nothing out of outlines that run the same way round
        is(of(&curve(&nested, false, true)), 10000.0, 4.0 * 180.0);
        // side by side
        is(of(&curve(&[square(0.0, 10.0), square(50.0, 20.0)], true, false)), 500.0, 120.0);
        // round ones count with the area of their curves, not of polygons
        let rings: Vec<BezPath> = [50.0, 20.0].iter().map(|r| Circle::new((90.0, 90.0), *r).to_path(0.01)).collect();
        let exact = rings[0].area().abs() - rings[1].area().abs();
        assert!((of(&curve(&rings, true, true)).area - exact).abs() < 1e-6 * exact);
    }

    #[test]
    fn outlines_that_cross_count_what_is_filled() {
        let two = [square(0.0, 100.0), square(50.0, 100.0)];
        assert!((of(&curve(&two, true, true)).area - 15000.0).abs() < 0.01);
        assert!((of(&curve(&two, false, true)).area - 17500.0).abs() < 0.01);
        // two circles of 100 with their centers 100 apart
        let r: f64 = 100.0;
        let lens = 2.0 * r * r * (0.5_f64).acos() - 0.5 * r * (4.0 * r * r - r * r).sqrt();
        let circles = [Circle::new((0.0, 0.0), r).to_path(1e-4), Circle::new((r, 0.0), r).to_path(1e-4)];
        let a = of(&curve(&circles, false, true)).area;
        let want = 2.0 * PI * r * r - lens;
        assert!((a - want).abs() < want * 2e-5, "{a}, not {want}");
        // a curve that crosses itself
        let eight = BezPath::from_svg("M0 0 L100 100 L100 0 L0 100 Z").unwrap();
        assert!((of(&curve(&[eight], true, true)).area - 5000.0).abs() < 0.01);
    }

    #[test]
    fn lines_have_a_length_and_an_area_only_when_filled() {
        let open = BezPath::from_svg("M0 0 L30 0 L30 40").unwrap();
        is(of(&curve(&[open.clone()], true, false)), 0.0, 70.0);
        is(of(&curve(&[open.clone()], true, true)), 600.0, 70.0);
        // beside a closed outline of the same curve
        is(of(&curve(&[open, square(50.0, 10.0)], true, false)), 100.0, 110.0);
    }

    #[test]
    fn containers_measure_what_they_show() {
        let mut hidden = rect(4, 10.0, 10.0);
        hidden.visible = false;
        let group = object(9, ObjKind::Group(vec![rect(2, 10.0, 20.0), rect(3, 30.0, 10.0), hidden]));
        is(of(&group), 500.0, 140.0);
        let clip = object(10, ObjKind::PowerClip { frame: Box::new(rect(5, 50.0, 50.0)), contents: vec![rect(6, 400.0, 400.0)] });
        is(of(&clip), 2500.0, 200.0);
        let blend = BlendObj { start: Box::new(rect(7, 10.0, 10.0)), end: Box::new(rect(8, 10.0, 10.0)), steps: 3, ..Default::default() };
        let m = of(&object(11, ObjKind::Blend(blend)));
        assert!((m.area - 500.0).abs() < 1e-6 && (m.length - 200.0).abs() < 1e-3, "{m:?}");

        let part = SymbolDef { id: 77, name: "Part".into(), objects: vec![rect(12, 10.0, 10.0)], link: None };
        let mut copy = object(13, ObjKind::Symbol(77));
        copy.transform = Affine::scale(3.0);
        is(measure(&copy, &[part]), 900.0, 120.0);
    }

    #[test]
    fn letters_measure_without_their_counters() {
        let text = |s: &str| of(&object(1, ObjKind::Text(TextObj::artistic(s, CharFormat { size: 100.0, ..Default::default() }))));
        let (o, i) = (text("o"), text("i"));
        assert!(o.area > 100.0 && o.area < 0.6 * PI / 4.0 * 60.0 * 60.0, "the hole of the letter is empty: {o:?}");
        let both = text("oi");
        assert!((both.area - o.area - i.area).abs() < 1e-6 * both.area && (both.length - o.length - i.length).abs() < 1e-3, "{both:?} {o:?} {i:?}");
    }

    #[test]
    fn broken_numbers_measure_nothing() {
        for v in [f64::NAN, f64::INFINITY] {
            let broken = BezPath::from_iter([PathEl::MoveTo((0.0, 0.0).into()), PathEl::CurveTo((v, 0.0).into(), (50.0, v).into(), (90.0, 90.0).into()), PathEl::ClosePath]);
            assert_eq!(of(&curve(&[broken, square(0.0, 10.0)], true, true)), Measured::default());
            assert_eq!(of(&rect(1, v, 10.0)), Measured::default());
        }
        // shapes without a size
        is(of(&rect(1, 0.0, 0.0)), 0.0, 0.0);
        is(of(&curve(&[BezPath::from_svg("M5 5 Z").unwrap()], true, true)), 0.0, 0.0);
    }

    #[test]
    fn both_read_in_the_unit_and_scale_of_the_drawing() {
        let m = Measured { area: 5000.0 * MM * MM, length: 300.0 * MM };
        let texts = |u: Unit, scale: f64| {
            let (area, length) = m.texts(u, Measure { dpi: 300.0, scale });
            format!("{area}, {length}")
        };
        assert_eq!(texts(Unit::Millimeters, 1.0), "5000.00 mm², 300.00 mm");
        assert_eq!(texts(Unit::Centimeters, 1.0), "50.00 cm², 30.00 cm");
        assert_eq!(texts(Unit::Inches, 1.0), "7.75 in², 11.81 in");
        assert_eq!(texts(Unit::Meters, 1.0), "0.00500 m², 0.300 m");
        // 1:100: a hundred times as wide and as high
        assert_eq!(texts(Unit::Meters, 100.0), "50.00 m², 30.00 m");
        assert_eq!(Measured::default().texts(Unit::Points, 300.0).0, "0.00 pt²");
    }
}
