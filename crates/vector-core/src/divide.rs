//! Object ▸ Divide Rectangle (#128): a grid of rectangles in the place of one.

use crate::document::Document;
use crate::object::{ObjId, ObjKind};
use kurbo::{Affine, Point};

/// The most columns and rows, as for graph paper.
pub const MAX: u32 = 99;

/// The width and height each of `cols` times `rows` rectangles gets in the place of `id`, with
/// `gap` between them, all on the page. None when the gaps leave no room for them, and for what
/// can't be divided: anything but an unlocked rectangle with straight sides (no envelope or
/// perspective) that isn't an end of a blend.
pub fn cell_size(doc: &Document, id: ObjId, cols: u32, rows: u32, gap: f64) -> Option<(f64, f64)> {
    let o = doc.find(id)?;
    let ObjKind::Rect(r) = &o.kind else { return None };
    if o.locked || o.effects.warps_geometry() || doc.list_path(id).is_none() || gap.is_nan() || gap < 0.0 {
        return None;
    }
    let [a, b, c, d, ..] = o.transform.as_coeffs();
    let size = |all: f64, n: u32| Some((all.abs() - gap * (n as f64 - 1.0)) / n as f64).filter(|s| (1..=MAX).contains(&n) && *s > 1e-6);
    Some((size(r.w * a.hypot(b), cols)?, size(r.h * c.hypot(d), rows)?))
}

/// Puts the rectangles in the place of `id`, row after row; each has its style, effects and corners.
/// Gives their ids, none when it can't be done (see [`cell_size`]).
pub fn divide_rectangle(doc: &mut Document, id: ObjId, cols: u32, rows: u32, gap: f64) -> Vec<ObjId> {
    let (Some((w, h)), Some((all_w, all_h))) = (cell_size(doc, id, cols, rows, gap), cell_size(doc, id, 1, 1, 0.0)) else { return vec![] };
    let Some(o) = doc.find(id).cloned() else { return vec![] };
    let mut cells = vec![];
    for i in 0..cols * rows {
        let mut cell = o.clone();
        cell.id = doc.new_id();
        if let ObjKind::Rect(r) = &mut cell.kind {
            let at = Point::new(r.w * (w + gap) / all_w * (i % cols) as f64, r.h * (h + gap) / all_h * (i / cols) as f64);
            (r.w, r.h) = (r.w * w / all_w, r.h * h / all_h);
            cell.apply_transform(Affine::translate(o.transform * at - o.transform * Point::ZERO));
        }
        cells.push(cell);
    }
    let ids = cells.iter().map(|c| c.id).collect();
    if let Some((list, i)) = doc.siblings_mut(id) {
        list.splice(i..=i, cells);
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;
    use crate::object::{CornerType, DropShadow, EllipseKind, EllipseShape, EnvelopeEffect, Object, RectShape};
    use crate::style::{Fill, Style};
    use kurbo::{Rect, Shape};

    fn rect(id: ObjId, transform: Affine) -> Object {
        let mut o = Object::new(id, ObjKind::Rect(RectShape { w: 100.0, h: 60.0, radii: [4.0, 0.0, 0.0, 0.0], corner: CornerType::Scallop }), transform, Style::default());
        o.style.fill = Fill::Solid(Color::rgb(200, 40, 40));
        o.effects.drop_shadow = Some(DropShadow::default());
        o
    }

    /// A page with `o` between two other rectangles.
    fn page(o: Object) -> Document {
        let mut doc = Document::new(800.0, 600.0);
        doc.pages[0].layers[0].objects.extend([rect(1000, Affine::IDENTITY), o, rect(1002, Affine::IDENTITY)]);
        doc.ensure_next_id();
        doc
    }

    #[track_caller]
    fn near(a: Rect, b: Rect) {
        assert!((a.x0 - b.x0).abs() + (a.y0 - b.y0).abs() + (a.x1 - b.x1).abs() + (a.y1 - b.y1).abs() < 1e-6, "{a:?}, not {b:?}");
    }

    #[test]
    fn a_rectangle_becomes_a_grid_in_its_place() {
        let mut doc = page(rect(1001, Affine::translate((10.0, 20.0))));
        assert_eq!(cell_size(&doc, 1001, 3, 2, 5.0), Some((30.0, 27.5)));
        let ids = divide_rectangle(&mut doc, 1001, 3, 2, 5.0);
        assert_eq!(ids.len(), 6);
        let list = &doc.pages[0].layers[0].objects;
        assert_eq!(list.iter().map(|o| o.id).collect::<Vec<_>>(), [&[1000][..], &ids[..], &[1002]].concat(), "between the same objects as before");
        let was = rect(1001, Affine::IDENTITY);
        for (i, o) in list[1..7].iter().enumerate() {
            let (x, y) = (10.0 + (i % 3) as f64 * 35.0, 20.0 + (i / 3) as f64 * 32.5);
            near(o.world_path().bounding_box(), Rect::new(x, y, x + 30.0, y + 27.5));
            assert!(o.style == was.style && o.effects == was.effects, "drawn as the rectangle was");
            assert!(matches!(&o.kind, ObjKind::Rect(r) if r.radii == [4.0, 0.0, 0.0, 0.0] && r.corner == CornerType::Scallop));
        }
    }

    #[test]
    fn the_gap_is_as_wide_on_a_turned_and_scaled_rectangle() {
        // drawn 200 x 30, turned and mirrored
        let t = Affine::translate((300.0, 200.0)) * Affine::rotate(0.5) * Affine::scale_non_uniform(-2.0, 0.5);
        let mut doc = page(rect(1001, t));
        assert!(cell_size(&doc, 1001, 4, 1, 8.0).is_some_and(|(w, h)| (w - 44.0).abs() < 1e-9 && (h - 30.0).abs() < 1e-9));
        let ids = divide_rectangle(&mut doc, 1001, 4, 1, 8.0);
        // seen along the sides of the rectangle
        let back = Affine::rotate(-0.5) * Affine::translate((-300.0, -200.0));
        for (i, id) in ids.iter().enumerate() {
            let b = (back * doc.find(*id).unwrap().world_path()).bounding_box();
            near(b, Rect::new(-52.0 * i as f64 - 44.0, 0.0, -52.0 * i as f64, 30.0));
        }
    }

    #[test]
    fn one_in_a_group_stays_in_it() {
        let mut doc = page(Object::new(1001, ObjKind::Group(vec![rect(1010, Affine::IDENTITY), rect(1011, Affine::IDENTITY)]), Affine::IDENTITY, Style::default()));
        let ids = divide_rectangle(&mut doc, 1010, 2, 1, 0.0);
        let ObjKind::Group(c) = &doc.find(1001).unwrap().kind else { panic!() };
        assert_eq!(c.iter().map(|o| o.id).collect::<Vec<_>>(), [ids[0], ids[1], 1011]);
    }

    #[test]
    fn what_cant_be_divided_stays_as_it_is() {
        let doc = page(rect(1001, Affine::IDENTITY));
        // no room: three gaps of 20 in a height of 60
        assert_eq!(cell_size(&doc, 1001, 1, 4, 20.0), None);
        assert_eq!(cell_size(&doc, 1001, 0, 1, 0.0), None);
        assert_eq!(cell_size(&doc, 1001, 100, 1, 0.0), None);
        assert_eq!(cell_size(&doc, 1001, 2, 2, -1.0), None);
        let mut locked = rect(1001, Affine::IDENTITY);
        locked.locked = true;
        let mut bent = rect(1001, Affine::IDENTITY);
        bent.effects.envelope = Some(EnvelopeEffect::default());
        let round = Object::new(1001, ObjKind::Ellipse(EllipseShape { w: 9.0, h: 9.0, kind: EllipseKind::Ellipse, start: 0.0, end: 0.0, clockwise: false }), Affine::IDENTITY, Style::default());
        for o in [locked, bent, round] {
            let mut doc = page(o);
            let before = doc.clone();
            assert!(divide_rectangle(&mut doc, 1001, 2, 2, 0.0).is_empty());
            assert!(doc == before);
        }
    }
}
