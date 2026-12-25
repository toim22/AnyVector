//! Dimensions attached to the objects they measure (#179): they follow the object, their copies the
//! copies of it, and they can be taken apart with their value.

use kurbo::{Affine, BezPath, Point, Rect, Shape, Vec2};
use vector_core::object::{dimension_label, dimension_text, measures_width, ContourDir, ContourEffect, CornerType, DimensionKind, DimensionObj, EllipseKind, EllipseShape, PolygonKind, PolygonShape, RectShape};
use vector_core::ops;
use vector_core::path::NodePath;
use vector_core::{Color, Document, Fill, ObjId, ObjKind, Object, Style, Unit};

fn push(doc: &mut Document, kind: ObjKind, at: (f64, f64)) -> ObjId {
    let id = doc.new_id();
    let mut st = Style::default();
    st.outline.color = Some(Color::BLACK);
    doc.pages[0].layers.last_mut().unwrap().objects.push(Object::new(id, kind, Affine::translate(at), st));
    id
}

fn rect(doc: &mut Document, x: f64, y: f64, w: f64, h: f64) -> ObjId {
    push(doc, ObjKind::Rect(RectShape { w, h, radii: [0.0; 4], corner: CornerType::default() }), (x, y))
}

fn curve(doc: &mut Document, pts: &[(f64, f64)], closed: bool) -> ObjId {
    let mut bp = BezPath::new();
    bp.move_to(pts[0]);
    pts[1..].iter().for_each(|p| bp.line_to(*p));
    if closed {
        bp.close_path();
    }
    push(doc, ObjKind::Path(NodePath::from_bez(&bp)), (0.0, 0.0))
}

/// A dimension through `pts`, attached as the tool attaches it.
fn dim(doc: &mut Document, kind: DimensionKind, pts: &[(f64, f64)]) -> ObjId {
    let points: Vec<Point> = pts.iter().map(|p| Point::from(*p)).collect();
    let width = (kind == DimensionKind::HorizontalVertical).then(|| measures_width(points[0], points[1], points[2]));
    let mut d = DimensionObj { kind, points, unit: Unit::Points, precision: 0, show_units: false, font_size: 12.0, measures_width: width, ..Default::default() };
    doc.attach_dimension(0, &mut d);
    push(doc, ObjKind::Dimension(d), (0.0, 0.0))
}

fn get(doc: &Document, id: ObjId) -> DimensionObj {
    match &doc.find(id).expect("the dimension is gone").kind {
        ObjKind::Dimension(d) => d.clone(),
        k => panic!("not a dimension: {k:?}"),
    }
}

fn value(doc: &Document, id: ObjId) -> String {
    dimension_label(&get(doc, id)).0
}

fn attached(doc: &Document, id: ObjId) -> Vec<Option<ObjId>> {
    get(doc, id).links.iter().map(|l| l.map(|l| l.obj)).collect()
}

fn at(doc: &Document, id: ObjId, want: &[(f64, f64)]) {
    let got = get(doc, id).points;
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(want) {
        assert!((*g - Point::from(*w)).hypot() < 1e-6, "{got:?}, not {want:?}");
    }
}

/// One change to the drawing, as the program makes it.
fn change<R>(doc: &mut Document, f: impl FnOnce(&mut Document) -> R) -> R {
    let r = f(doc);
    doc.update_dimensions();
    r
}

fn about(m: Affine, c: (f64, f64)) -> Affine {
    Affine::translate(c) * m * Affine::translate((-c.0, -c.1))
}

const TOP: [(f64, f64); 3] = [(100.0, 200.0), (300.0, 200.0), (200.0, 170.0)];

/// A rectangle from (100, 200) to (300, 300) and a dimension 30 above its top edge.
fn measured() -> (Document, ObjId, ObjId) {
    let mut doc = Document::new(600.0, 600.0);
    let r = rect(&mut doc, 100.0, 200.0, 200.0, 100.0);
    let d = dim(&mut doc, DimensionKind::Parallel, &TOP);
    assert_eq!(attached(&doc, d), [Some(r), Some(r)]);
    assert_eq!(value(&doc, d), "200");
    (doc, r, d)
}

// ---- following ----

/// The report: the square is made wider and the dimension still says the old width.
#[test]
fn widening_the_object_moves_the_end_and_changes_the_value() {
    let (mut doc, r, d) = measured();
    change(&mut doc, |doc| doc.transform_objects(&[r], about(Affine::scale_non_uniform(1.36, 1.0), (100.0, 200.0))));
    at(&doc, d, &[(100.0, 200.0), (372.0, 200.0), (236.0, 170.0)]);
    assert_eq!(value(&doc, d), "272");
    change(&mut doc, |doc| doc.transform_objects(&[r], Affine::translate((10.0, 20.0))));
    at(&doc, d, &[(110.0, 220.0), (382.0, 220.0), (246.0, 190.0)]);
    assert_eq!(value(&doc, d), "272");
}

#[test]
fn the_line_stays_on_its_side_of_a_turned_or_mirrored_object() {
    let c = (200.0, 250.0);
    let quarter = [(250.0, 150.0), (250.0, 350.0), (280.0, 250.0)];
    let mirrored = [(300.0, 200.0), (100.0, 200.0), (200.0, 170.0)];
    let upside_down = [(100.0, 300.0), (300.0, 300.0), (200.0, 330.0)];
    for (m, want) in [(Affine::rotate(std::f64::consts::FRAC_PI_2), quarter), (Affine::scale_non_uniform(-1.0, 1.0), mirrored), (Affine::scale_non_uniform(1.0, -1.0), upside_down)] {
        let (mut doc, r, d) = measured();
        change(&mut doc, |doc| doc.transform_objects(&[r], about(m, c)));
        at(&doc, d, &want);
        assert_eq!(value(&doc, d), "200");
    }
    // any angle: as if the dimension had been turned along
    let (mut doc, r, d) = measured();
    let a = about(Affine::rotate(0.7), c);
    change(&mut doc, |doc| doc.transform_objects(&[r], a));
    at(&doc, d, &TOP.map(|p| (a * Point::from(p)).into()));
}

#[test]
fn a_width_stays_a_width_and_becomes_a_height_with_a_quarter_turn() {
    let mut doc = Document::new(600.0, 600.0);
    let r = rect(&mut doc, 100.0, 200.0, 200.0, 100.0);
    let below = dim(&mut doc, DimensionKind::HorizontalVertical, &[(100.0, 300.0), (300.0, 300.0), (200.0, 330.0)]);
    let right = dim(&mut doc, DimensionKind::HorizontalVertical, &[(300.0, 200.0), (300.0, 300.0), (330.0, 250.0)]);
    assert_eq!((value(&doc, below), value(&doc, right)), ("200".into(), "100".into()));
    // taller, from the top edge
    change(&mut doc, |doc| doc.transform_objects(&[r], about(Affine::scale_non_uniform(1.0, 2.0), (100.0, 200.0))));
    at(&doc, below, &[(100.0, 400.0), (300.0, 400.0), (200.0, 430.0)]);
    at(&doc, right, &[(300.0, 200.0), (300.0, 400.0), (330.0, 300.0)]);
    assert_eq!((value(&doc, below), value(&doc, right)), ("200".into(), "200".into()));
    // much taller than wide, the values still are what they were
    change(&mut doc, |doc| doc.transform_objects(&[r], about(Affine::scale_non_uniform(0.1, 1.5), (100.0, 200.0))));
    assert_eq!((value(&doc, below), value(&doc, right)), ("20".into(), "300".into()));

    let mut doc = Document::new(600.0, 600.0);
    let r = rect(&mut doc, 100.0, 200.0, 200.0, 100.0);
    let right = dim(&mut doc, DimensionKind::HorizontalVertical, &[(300.0, 200.0), (300.0, 300.0), (330.0, 250.0)]);
    change(&mut doc, |doc| doc.transform_objects(&[r], about(Affine::rotate(std::f64::consts::FRAC_PI_2), (200.0, 250.0))));
    at(&doc, right, &[(250.0, 350.0), (150.0, 350.0), (200.0, 380.0)]);
    assert_eq!(value(&doc, right), "100");
}

/// Beside the middle of an object taller than it is far away: the height, not the width of an
/// upright edge (which is 0).
#[test]
fn a_new_height_beside_a_tall_object_is_not_a_width() {
    let p = |x: f64, y: f64| Point::new(x, y);
    assert!(!measures_width(p(300.0, 0.0), p(300.0, 400.0), p(330.0, 200.0)));
    assert!(measures_width(p(0.0, 0.0), p(400.0, 0.0), p(200.0, 30.0)));
    // a slanted line: above and below it the width, beside it the height
    assert!(measures_width(p(0.0, 0.0), p(100.0, 80.0), p(50.0, -20.0)));
    assert!(measures_width(p(0.0, 0.0), p(100.0, 80.0), p(120.0, 130.0)));
    assert!(!measures_width(p(0.0, 0.0), p(100.0, 80.0), p(-20.0, 40.0)));
}

#[test]
fn an_angle_follows_the_nodes_of_a_curve() {
    let mut doc = Document::new(600.0, 600.0);
    let c = curve(&mut doc, &[(200.0, 100.0), (100.0, 100.0), (100.0, 200.0)], false);
    let d = dim(&mut doc, DimensionKind::Angular, &[(100.0, 100.0), (200.0, 100.0), (100.0, 200.0), (150.0, 150.0)]);
    assert_eq!(attached(&doc, d), [Some(c); 3]);
    assert_eq!(value(&doc, d), "90°");
    change(&mut doc, |doc| {
        let ObjKind::Path(np) = &mut doc.find_mut(c).unwrap().kind else { panic!() };
        np.node_mut((0, 2)).unwrap().p = Point::new(200.0, 200.0);
    });
    let half = Vec2::from_angle(22.5f64.to_radians()) * 50.0f64.hypot(50.0) + Vec2::new(100.0, 100.0);
    at(&doc, d, &[(100.0, 100.0), (200.0, 100.0), (200.0, 200.0), (half.x, half.y)]);
    assert_eq!(value(&doc, d), "45°");
}

#[test]
fn a_callout_goes_along_whole_with_the_spot_it_points_at() {
    let mut doc = Document::new(600.0, 600.0);
    let r = rect(&mut doc, 100.0, 200.0, 200.0, 100.0);
    let d = dim(&mut doc, DimensionKind::Callout, &[(300.0, 200.0), (350.0, 150.0), (400.0, 150.0)]);
    assert_eq!(attached(&doc, d), [Some(r)]);
    change(&mut doc, |doc| doc.transform_objects(&[r], Affine::translate((10.0, 20.0))));
    at(&doc, d, &[(310.0, 220.0), (360.0, 170.0), (410.0, 170.0)]);
    // turned upside down the corner is at the bottom left; the text isn't turned
    change(&mut doc, |doc| doc.transform_objects(&[r], about(Affine::rotate(std::f64::consts::PI), (210.0, 270.0))));
    at(&doc, d, &[(110.0, 320.0), (160.0, 270.0), (210.0, 270.0)]);
}

#[test]
fn a_fixed_text_stays_while_its_line_follows() {
    let (mut doc, r, d) = measured();
    if let ObjKind::Dimension(x) = &mut doc.find_mut(d).unwrap().kind {
        x.dynamic = false;
        x.text = "200".into();
    }
    change(&mut doc, |doc| doc.transform_objects(&[r], about(Affine::scale(2.0), (100.0, 200.0))));
    at(&doc, d, &[(100.0, 200.0), (500.0, 200.0), (300.0, 170.0)]);
    assert_eq!(value(&doc, d), "200");
}

/// The space between two objects is measured and one is moved against the other: "0" with its
/// extension lines, and the line is back where it was when they are moved apart.
#[test]
fn objects_moved_against_each_other_measure_nothing() {
    for kind in [DimensionKind::Parallel, DimensionKind::HorizontalVertical] {
        let mut doc = Document::new(600.0, 600.0);
        let a = rect(&mut doc, 0.0, 0.0, 100.0, 100.0);
        let b = rect(&mut doc, 150.0, 0.0, 100.0, 100.0);
        let d = dim(&mut doc, kind, &[(100.0, 100.0), (150.0, 100.0), (125.0, 130.0)]);
        assert_eq!(attached(&doc, d), [Some(a), Some(b)]);
        change(&mut doc, |doc| doc.transform_objects(&[b], Affine::translate((-50.0, 0.0))));
        assert_eq!(value(&doc, d), "0", "{kind:?}");
        let o = doc.find(d).unwrap();
        let (bounds, path) = (o.bounds(), o.world_path());
        assert!(bounds.is_finite() && path.elements().iter().filter_map(|e| e.end_point()).all(|p| p.is_finite()), "{kind:?}: {bounds:?}");
        // the value is where the line was, below both
        assert!(bounds.x0 > 80.0 && bounds.x1 < 120.0 && bounds.y1 > 129.0 && bounds.y1 < 140.0, "{kind:?}: {bounds:?}");
        change(&mut doc, |doc| doc.transform_objects(&[b], Affine::translate((80.0, 0.0))));
        assert_eq!(value(&doc, d), "80", "{kind:?}");
        at(&doc, d, &[(100.0, 100.0), (180.0, 100.0), (140.0, 130.0)]);
        // past the other one in one go: the line stays below them
        change(&mut doc, |doc| doc.transform_objects(&[b], Affine::translate((-120.0, 0.0))));
        assert_eq!(value(&doc, d), "40", "{kind:?}");
        at(&doc, d, &[(100.0, 100.0), (60.0, 100.0), (80.0, 130.0)]);
    }
}

// ---- moving both, or only the dimension ----

#[test]
fn moved_together_the_dimension_moves_once() {
    let skew = Affine::new([1.0, 0.2, -0.4, 1.0, 3.0, 4.0]);
    for a in [Affine::translate((30.0, -40.0)), about(Affine::rotate(0.5), (10.0, 20.0)), about(Affine::scale_non_uniform(-1.0, 1.0), (0.0, 0.0)), skew] {
        for together in [true, false] {
            let (mut doc, r, d) = measured();
            let ids = if together { vec![r, d] } else { change(&mut doc, |doc| ops::group(doc, &[r, d])).into_iter().collect() };
            for k in 1..=3 {
                change(&mut doc, |doc| doc.transform_objects(&ids, a));
                let all = (0..k).fold(Affine::IDENTITY, |m, _| a * m);
                at(&doc, d, &TOP.map(|p| (all * Point::from(p)).into()));
            }
            assert_eq!(attached(&doc, d), [Some(r), Some(r)]);
        }
    }
}

#[test]
fn moving_only_the_dimension_places_its_line() {
    let (mut doc, r, d) = measured();
    change(&mut doc, |doc| doc.transform_objects(&[d], Affine::translate((5.0, -40.0))));
    at(&doc, d, &[(100.0, 200.0), (300.0, 200.0), (205.0, 130.0)]);
    change(&mut doc, |doc| doc.transform_objects(&[r], Affine::translate((0.0, 100.0))));
    at(&doc, d, &[(100.0, 300.0), (300.0, 300.0), (205.0, 230.0)]);
}

#[test]
fn deleting_the_object_leaves_the_dimension_where_it_was() {
    let (mut doc, r, d) = measured();
    change(&mut doc, |doc| doc.remove(r));
    at(&doc, d, &TOP);
    assert!(get(&doc, d).links.is_empty());
    assert_eq!(value(&doc, d), "200");
    // and it is free to move
    change(&mut doc, |doc| doc.transform_objects(&[d], Affine::translate((10.0, 10.0))));
    at(&doc, d, &TOP.map(|p| (p.0 + 10.0, p.1 + 10.0)));
}

// ---- copies ----

#[test]
fn a_copy_of_both_is_attached_to_the_copy() {
    let (mut doc, r, d) = measured();
    let copies = change(&mut doc, |doc| ops::step_and_repeat(doc, &[r, d], 3, Vec2::new(0.0, 120.0)));
    assert_eq!(copies.len(), 6);
    for (k, c) in copies.chunks(2).enumerate() {
        assert_eq!(attached(&doc, c[1]), [Some(c[0]); 2], "copy {k}");
        at(&doc, c[1], &TOP.map(|p| (p.0, p.1 + 120.0 * (k + 1) as f64)));
    }
    assert_eq!(attached(&doc, d), [Some(r); 2]);
    // each follows its own
    change(&mut doc, |doc| doc.transform_objects(&[copies[2]], about(Affine::scale_non_uniform(0.5, 1.0), (100.0, 0.0))));
    assert_eq!([d, copies[1], copies[3], copies[5]].map(|x| value(&doc, x)), ["200", "200", "100", "200"]);
}

/// Copies in the same place (Duplicate without a distance, Copy and Paste): each dimension belongs
/// to the object copied with it, though all are at the same spots.
#[test]
fn copies_in_place_are_told_apart() {
    let (mut doc, r, d) = measured();
    let copies = change(&mut doc, |doc| ops::step_and_repeat(doc, &[r, d], 3, Vec2::ZERO));
    for c in copies.chunks(2) {
        assert_eq!(attached(&doc, c[1]), [Some(c[0]); 2]);
    }
    // the dimension below its object in the drawing: copied before it
    let mut doc = Document::new(600.0, 600.0);
    let d = dim(&mut doc, DimensionKind::Parallel, &TOP);
    let r = rect(&mut doc, 100.0, 200.0, 200.0, 100.0);
    let mut x = get(&doc, d);
    doc.attach_dimension(0, &mut x);
    doc.find_mut(d).unwrap().kind = ObjKind::Dimension(x);
    let copies = change(&mut doc, |doc| ops::step_and_repeat(doc, &[r, d], 3, Vec2::ZERO));
    for c in copies.chunks(2) {
        assert_eq!(attached(&doc, c[0]), [Some(c[1]); 2]);
    }
}

#[test]
fn a_mirrored_or_grouped_copy_is_attached_to_the_copy() {
    let a = about(Affine::rotate(0.4) * Affine::scale_non_uniform(-1.0, 1.5), (0.0, 0.0));
    for grouped in [false, true] {
        let (mut doc, r, d) = measured();
        let ids = if grouped { change(&mut doc, |doc| ops::group(doc, &[r, d])).into_iter().collect() } else { vec![r, d] };
        let copies = change(&mut doc, |doc| {
            let c = ops::duplicate(doc, &ids, Vec2::ZERO);
            doc.transform_objects(&c, a);
            c
        });
        let (r2, d2) = if grouped {
            let kids = doc.find(copies[0]).unwrap().children();
            (kids[0].id, kids[1].id)
        } else {
            (copies[0], copies[1])
        };
        assert_eq!(attached(&doc, d2), [Some(r2); 2]);
        at(&doc, d2, &TOP.map(|p| (a * Point::from(p)).into()));
        at(&doc, d, &TOP);
        assert_eq!(attached(&doc, d), [Some(r); 2]);
        change(&mut doc, |doc| doc.transform_objects(&[r2], Affine::translate((7.0, 8.0))));
        at(&doc, d2, &TOP.map(|p| (a * Point::from(p) + Vec2::new(7.0, 8.0)).into()));
    }
}

#[test]
fn a_dimension_copied_alone_is_not_attached() {
    let (mut doc, r, d) = measured();
    let copy = change(&mut doc, |doc| ops::duplicate(doc, &[d], Vec2::new(0.0, -50.0)))[0];
    assert!(get(&doc, copy).links.is_empty());
    assert_eq!(attached(&doc, d), [Some(r); 2]);
    change(&mut doc, |doc| doc.transform_objects(&[r], Affine::translate((40.0, 0.0))));
    at(&doc, copy, &TOP.map(|p| (p.0, p.1 - 50.0)));
    at(&doc, d, &TOP.map(|p| (p.0 + 40.0, p.1)));
}

/// Objects of another drawing get ids that may be ids of that drawing too: a pasted dimension
/// belongs to the object pasted with it, also where two have the same corner.
#[test]
fn objects_of_another_drawing_keep_their_dimensions() {
    let mut other = Document::new(600.0, 600.0);
    let a = rect(&mut other, 100.0, 200.0, 200.0, 100.0);
    let d = dim(&mut other, DimensionKind::Parallel, &TOP);
    let b = rect(&mut other, 100.0, 200.0, 200.0, 50.0);
    let mut doc = Document::new(600.0, 600.0);
    doc.reserve_ids_below(a + 1);
    let mut objs: Vec<Object> = [a, d, b].iter().map(|id| other.find(*id).unwrap().clone()).collect();
    objs.iter_mut().for_each(|o| doc.reassign_ids(o));
    let new: Vec<ObjId> = objs.iter().map(|o| o.id).collect();
    assert_eq!(new[0], d, "the ids of the two drawings overlap");
    doc.relink_dimensions(objs.iter_mut());
    change(&mut doc, |doc| doc.pages[0].layers[0].objects.extend(objs));
    assert_eq!(attached(&doc, new[1]), [Some(new[0]); 2]);
    // pasted alone it is attached to nothing, though there are objects with those ids
    let mut o = other.find(d).unwrap().clone();
    let mut doc = other.clone();
    doc.reassign_ids(&mut o);
    doc.relink_dimensions(std::iter::once(&mut o));
    let id = o.id;
    change(&mut doc, |doc| doc.pages[0].layers[0].objects.push(o));
    assert!(get(&doc, id).links.is_empty());
}

#[test]
fn an_object_on_another_page_is_not_followed() {
    let (mut doc, r, d) = measured();
    doc.add_page(1, 600.0, 600.0);
    change(&mut doc, |doc| {
        let o = doc.remove(r).unwrap();
        doc.pages[1].layers[0].objects.push(o);
    });
    assert!(get(&doc, d).links.is_empty());
    at(&doc, d, &TOP);
    // both moved there: still attached
    let (mut doc, r, d) = measured();
    doc.add_page(1, 600.0, 600.0);
    change(&mut doc, |doc| {
        let both = [r, d].map(|id| doc.remove(id).unwrap());
        doc.pages[1].layers[0].objects.extend(both);
    });
    assert_eq!(attached(&doc, d), [Some(r); 2]);
}

// ---- what a point is attached to ----

/// The corner is of both rectangles: the one the other end is on is the one measured.
#[test]
fn of_two_objects_at_a_corner_the_measured_one_is_taken() {
    let mut doc = Document::new(600.0, 600.0);
    let a = rect(&mut doc, 0.0, 0.0, 100.0, 100.0);
    let b = rect(&mut doc, 100.0, 0.0, 100.0, 100.0);
    let d = dim(&mut doc, DimensionKind::Parallel, &[(0.0, 0.0), (100.0, 0.0), (50.0, -20.0)]);
    assert_eq!(attached(&doc, d), [Some(a); 2]);
    let d = dim(&mut doc, DimensionKind::Parallel, &[(100.0, 0.0), (200.0, 0.0), (150.0, -20.0)]);
    assert_eq!(attached(&doc, d), [Some(b); 2]);
    // from one to the other
    let d = dim(&mut doc, DimensionKind::Parallel, &[(0.0, 0.0), (200.0, 0.0), (100.0, -40.0)]);
    assert_eq!(attached(&doc, d), [Some(a), Some(b)]);
    change(&mut doc, |doc| doc.transform_objects(&[b], Affine::translate((50.0, 0.0))));
    assert_eq!(value(&doc, d), "250");
    // a point on nothing stays
    let d = dim(&mut doc, DimensionKind::Parallel, &[(0.0, 100.0), (30.0, 300.0), (0.0, 200.0)]);
    assert_eq!(attached(&doc, d), [Some(a), None]);
    change(&mut doc, |doc| doc.transform_objects(&[a], Affine::translate((-10.0, 0.0))));
    assert_eq!(get(&doc, d).points[..2], [Point::new(-10.0, 100.0), Point::new(30.0, 300.0)]);
}

#[test]
fn hidden_objects_and_free_points_attach_to_nothing() {
    let mut doc = Document::new(600.0, 600.0);
    let r = rect(&mut doc, 100.0, 200.0, 200.0, 100.0);
    doc.find_mut(r).unwrap().visible = false;
    let d = dim(&mut doc, DimensionKind::Parallel, &TOP);
    assert!(get(&doc, d).links.is_empty());
    doc.find_mut(r).unwrap().visible = true;
    let d = dim(&mut doc, DimensionKind::Parallel, &[(101.0, 200.0), (290.0, 200.0), (200.0, 170.0)]);
    assert!(get(&doc, d).links.is_empty());
}

#[test]
fn a_part_of_a_group_and_the_middles_of_an_ellipse_can_be_measured() {
    let mut doc = Document::new(600.0, 600.0);
    let e = push(&mut doc, ObjKind::Ellipse(EllipseShape { w: 200.0, h: 100.0, kind: EllipseKind::Ellipse, start: 0.0, end: 360.0, clockwise: false }), (100.0, 200.0));
    let r = rect(&mut doc, 0.0, 0.0, 50.0, 50.0);
    let g = ops::group(&mut doc, &[e, r]).unwrap();
    let d = dim(&mut doc, DimensionKind::Parallel, &[(100.0, 250.0), (300.0, 250.0), (200.0, 350.0)]);
    assert_eq!(attached(&doc, d), [Some(e); 2]);
    change(&mut doc, |doc| doc.transform_objects(&[g], about(Affine::scale(2.0), (0.0, 0.0))));
    assert_eq!(value(&doc, d), "400");
    at(&doc, d, &[(200.0, 500.0), (600.0, 500.0), (400.0, 600.0)]);
    // a corner of the group where none of its parts has one: the box around it
    let d = dim(&mut doc, DimensionKind::Parallel, &[(0.0, 600.0), (600.0, 600.0), (300.0, 650.0)]);
    assert_eq!(attached(&doc, d), [Some(g); 2]);
    change(&mut doc, |doc| doc.transform_objects(&[g], Affine::translate((-20.0, 10.0))));
    at(&doc, d, &[(-20.0, 610.0), (580.0, 610.0), (280.0, 660.0)]);
}

/// A rectangle and a curve in perspective (#189): measured where they are drawn, and followed when
/// the perspective comes later.
#[test]
fn a_dimension_goes_along_with_a_perspective() {
    let quad = [(130.0, 80.0), (280.0, 120.0), (300.0, 220.0), (100.0, 220.0)].map(Point::from);
    let line = (200.0, 40.0);
    for is_curve in [false, true] {
        let mut doc = Document::new(600.0, 600.0);
        let id = match is_curve {
            false => rect(&mut doc, 100.0, 100.0, 200.0, 120.0),
            true => curve(&mut doc, &[(100.0, 100.0), (300.0, 100.0), (300.0, 220.0), (100.0, 220.0)], true),
        };
        let before = dim(&mut doc, DimensionKind::Parallel, &[(100.0, 100.0), (300.0, 100.0), line]);
        assert_eq!((attached(&doc, before), value(&doc, before).as_str()), (vec![Some(id); 2], "200"));
        change(&mut doc, |doc| {
            let o = doc.find_mut(id).unwrap();
            assert!(o.add_perspective() && o.set_perspective_corners(quad));
        });
        let after = dim(&mut doc, DimensionKind::Parallel, &[(130.0, 80.0), (280.0, 120.0), line]);
        assert_eq!(attached(&doc, after), [Some(id); 2], "curve: {is_curve}");
        for (d, by) in [(before, 0.0), (after, 0.0), (before, 10.0), (after, 10.0)] {
            if by > 0.0 && get(&doc, d).points[0].x < 135.0 {
                change(&mut doc, |doc| doc.transform_objects(&[id], Affine::translate((by, 0.0))));
            }
            let got = get(&doc, d);
            let want = [Point::new(130.0 + by, 80.0), Point::new(280.0 + by, 120.0)];
            assert!(got.points.iter().zip(want).all(|(g, w)| (*g - w).hypot() < 1e-6), "curve: {is_curve}, {:?}, not {want:?}", got.points);
            assert_eq!(value(&doc, d), "155");
        }
    }
}

/// What the pointer of the dimension tools finds: corners of turned objects, nodes of shapes and
/// the parts of groups, each of which a dimension is then attached to.
#[test]
fn turned_objects_shapes_and_parts_of_groups_have_places_to_measure() {
    let mut doc = Document::new(600.0, 600.0);
    let near = |doc: &Document, p: (f64, f64)| doc.spot_near(0, Point::from(p) + Vec2::new(3.0, -2.0), 5.0).map(|(_, q)| q);
    let r = rect(&mut doc, 100.0, 100.0, 200.0, 120.0);
    let turn = about(Affine::rotate(0.5), (200.0, 160.0));
    doc.transform_objects(&[r], turn);
    let star = push(&mut doc, ObjKind::Polygon(PolygonShape { w: 100.0, h: 100.0, sides: 5, sharpness: 50.0, kind: PolygonKind::Star, nodes: Default::default() }), (400.0, 400.0));
    let tips: Vec<Point> = doc.find(star).unwrap().to_curve().unwrap().subpaths[0].nodes.iter().map(|n| n.p).collect();
    let other = rect(&mut doc, 50.0, 450.0, 60.0, 60.0);
    let g = ops::group(&mut doc, &[star, other]).unwrap();
    let corners = [(100.0, 100.0), (300.0, 100.0), (200.0, 160.0)].map(|p| turn * Point::from(p));
    let inside = Point::new(110.0, 450.0);
    for (q, id) in corners.iter().map(|q| (*q, r)).chain(tips.iter().map(|q| (*q, star))).chain([(inside, other)]) {
        let found = near(&doc, (q.x, q.y)).unwrap_or_else(|| panic!("nothing at {q:?}"));
        assert!((found - q).hypot() < 1e-6, "{found:?}, not {q:?}");
        let d = dim(&mut doc, DimensionKind::Callout, &[(found.x, found.y), (300.0, 300.0)]);
        assert_eq!(attached(&doc, d), [Some(id)], "{q:?}");
        doc.remove(d);
    }
    // a corner of the star's frame has nothing, neither has what isn't shown
    assert_eq!(near(&doc, (400.0, 400.0)), None);
    doc.find_mut(g).unwrap().visible = false;
    assert_eq!(near(&doc, (110.0, 450.0)), None);
}

/// Quick Dimensions of a group with a contour (#128): the size the property bar shows, as for a
/// single object.
#[test]
fn a_group_is_measured_with_its_contour() {
    let mut doc = Document::new(600.0, 600.0);
    let (a, b) = (rect(&mut doc, 100.0, 100.0, 100.0, 50.0), rect(&mut doc, 200.0, 100.0, 100.0, 50.0));
    let g = ops::group(&mut doc, &[a, b]).unwrap();
    let c = ContourEffect { steps: 1, offset: 10.0, dir: ContourDir::Outside, ..Default::default() };
    doc.find_mut(g).unwrap().effects.contour = Some(c);
    let o = doc.find(g).unwrap();
    let (got, shown) = (doc.body_box(o), doc.bounds_of(o));
    assert!(near(got, shown) && (got.width() - 220.0).abs() < 1.0, "{got:?}, shown {shown:?}");
}

/// Trim with the originals left makes a new group: the dimension in it goes with the new group's
/// rectangle, not with the old one's.
#[test]
fn the_dimension_in_a_trimmed_copy_measures_the_copy() {
    let mut doc = Document::new(600.0, 600.0);
    let r = rect(&mut doc, 100.0, 100.0, 200.0, 100.0);
    let d = dim(&mut doc, DimensionKind::Parallel, &[(100.0, 100.0), (300.0, 100.0), (200.0, 60.0)]);
    let g = ops::group(&mut doc, &[r, d]).unwrap();
    let by = rect(&mut doc, 250.0, 150.0, 150.0, 250.0);
    let out = change(&mut doc, |doc| ops::shaping(doc, &[by, g], ops::Shaping::Trim, true, true));
    let new = *out.iter().find(|i| **i != g && **i != by).expect("a new group");
    let mut found = None;
    let ObjKind::Group(c) = &doc.find(new).unwrap().kind else { panic!("not a group") };
    c.iter().filter(|x| matches!(x.kind, ObjKind::Dimension(_))).for_each(|x| found = Some(x.id));
    let copy = found.expect("the dimension is in the group");
    assert!(attached(&doc, copy).iter().all(|o| o.is_some_and(|o| c.iter().any(|x| x.id == o))), "{:?}", attached(&doc, copy));
    change(&mut doc, |doc| doc.find_mut(new).unwrap().apply_transform(Affine::translate((0.0, 300.0))));
    at(&doc, copy, &[(100.0, 400.0), (300.0, 400.0), (200.0, 360.0)]);
    at(&doc, d, &[(100.0, 100.0), (300.0, 100.0), (200.0, 60.0)]);
}

/// A group with nothing in it but dimensions has a box to measure as well.
#[test]
fn a_group_of_dimensions_can_be_measured() {
    let mut doc = Document::new(600.0, 600.0);
    let a = dim(&mut doc, DimensionKind::Parallel, &[(200.0, 300.0), (300.0, 300.0), (250.0, 320.0)]);
    let b = dim(&mut doc, DimensionKind::Parallel, &[(200.0, 200.0), (300.0, 200.0), (250.0, 180.0)]);
    let g = ops::group(&mut doc, &[a, b]).unwrap();
    let bb = doc.bounds_of(doc.find(g).unwrap());
    let points = [(bb.x0, bb.y0), (bb.x1, bb.y0), (bb.center().x, bb.y0 - 40.0)];
    let d = dim(&mut doc, DimensionKind::Parallel, &points);
    assert_eq!(attached(&doc, d), [Some(g); 2]);
    change(&mut doc, |_| ());
    at(&doc, d, &points);
}

#[test]
fn a_text_is_measured_as_it_grows() {
    use vector_core::text::{CharFormat, TextObj};
    let mut doc = Document::new(600.0, 600.0);
    let t = push(&mut doc, ObjKind::Text(TextObj::artistic("Wide", CharFormat { size: 40.0, ..Default::default() })), (100.0, 200.0));
    let b = doc.bounds_of(doc.find(t).unwrap());
    let d = dim(&mut doc, DimensionKind::Parallel, &[(b.x0, b.y1), (b.x1, b.y1), (b.center().x, b.y1 + 20.0)]);
    assert_eq!(attached(&doc, d), [Some(t); 2]);
    change(&mut doc, |doc| {
        let ObjKind::Text(x) = &mut doc.find_mut(t).unwrap().kind else { panic!() };
        x.content = "Wider text".into();
    });
    let now = doc.bounds_of(doc.find(t).unwrap());
    assert!(now.width() > b.width() * 1.5);
    assert_eq!(value(&doc, d), format!("{:.0}", now.width()));
}

/// Snapped to the box around an object that is turned already: the spot turns with the object from
/// then on, though the box doesn't.
#[test]
fn a_corner_of_the_box_around_a_turned_object_goes_along() {
    let mut doc = Document::new(600.0, 600.0);
    let r = rect(&mut doc, 100.0, 200.0, 200.0, 100.0);
    doc.transform_objects(&[r], about(Affine::rotate(0.5), (200.0, 250.0)));
    doc.update_dimensions();
    let b = doc.bounds_of(doc.find(r).unwrap());
    let pts = [(b.x0, b.y0), (b.x1, b.y0), (b.center().x, b.y0 - 20.0)];
    let d = dim(&mut doc, DimensionKind::Parallel, &pts);
    assert_eq!(attached(&doc, d), [Some(r); 2]);
    change(&mut doc, |doc| doc.transform_objects(&[r], Affine::translate((5.0, 6.0))));
    let moved = pts.map(|p| (p.0 + 5.0, p.1 + 6.0));
    at(&doc, d, &moved);
    let a = about(Affine::rotate(0.3), (50.0, 50.0));
    change(&mut doc, |doc| doc.transform_objects(&[r], a));
    at(&doc, d, &moved.map(|p| (a * Point::from(p)).into()));
}

// ---- editing the object ----

#[test]
fn nodes_added_deleted_or_turned_round_keep_the_dimension_on_its_node() {
    let pts = [(100.0, 100.0), (300.0, 100.0), (300.0, 200.0), (100.0, 200.0)];
    let end = |doc: &Document, d| get(doc, d).points[1];
    let mut doc = Document::new(600.0, 600.0);
    let c = curve(&mut doc, &pts, true);
    let d = dim(&mut doc, DimensionKind::Parallel, &[pts[0], pts[1], (200.0, 60.0)]);
    let path = |doc: &mut Document, f: &dyn Fn(&mut NodePath)| {
        change(doc, |doc| {
            doc.nodes_reordered(c);
            let ObjKind::Path(np) = &mut doc.find_mut(c).unwrap().kind else { panic!() };
            f(np)
        })
    };
    // a node more before the measured one, and the other way round
    path(&mut doc, &|np| {
        np.insert_node(0, 0, 0.5);
    });
    path(&mut doc, &|np| np.reverse());
    path(&mut doc, &|np| np.delete_segment(0, 1));
    at(&doc, d, &[pts[0], pts[1], (200.0, 60.0)]);
    // the node now at the corner is the one that counts
    let k = {
        let ObjKind::Path(np) = &doc.find(c).unwrap().kind else { panic!() };
        np.all_refs().into_iter().find(|r| np.node(*r).unwrap().p == Point::from(pts[1])).unwrap()
    };
    path(&mut doc, &|np| np.node_mut(k).unwrap().p = Point::new(350.0, 100.0));
    assert_eq!(end(&doc, d), Point::new(350.0, 100.0));
    assert_eq!(value(&doc, d), "250");
    // the node itself deleted: the dimension keeps its place in the box around the curve
    path(&mut doc, &|np| np.delete_nodes(&[k]));
    assert_eq!(attached(&doc, d)[1], Some(c));
    change(&mut doc, |doc| doc.transform_objects(&[c], Affine::translate((0.0, 50.0))));
    assert_eq!(end(&doc, d).y, 150.0);
}

#[test]
fn an_object_converted_to_curves_stays_measured() {
    let (mut doc, r, d) = measured();
    change(&mut doc, |doc| ops::convert_to_curves(doc, &[r]));
    at(&doc, d, &TOP);
    change(&mut doc, |doc| {
        let ObjKind::Path(np) = &mut doc.find_mut(r).unwrap().kind else { panic!() };
        let k = np.all_refs().into_iter().find(|k| np.node(*k).unwrap().p == Point::new(300.0, 200.0)).unwrap();
        np.node_mut(k).unwrap().p.x = 400.0;
    });
    assert_eq!(value(&doc, d), "300");
}

// ---- files ----

#[test]
fn drawings_from_before_stay_as_they_are() {
    let old = serde_json::json!({
        "kind": "HorizontalVertical", "points": [{"x": 0.0, "y": 0.0}, {"x": 100.0, "y": 40.0}, {"x": 50.0, "y": -30.0}],
        "text": "", "precision": 2, "prefix": "", "suffix": "", "show_units": true, "font_size": 12.0, "unit": "Millimeters"
    });
    let d: DimensionObj = serde_json::from_value(old).unwrap();
    assert_eq!((d.font.as_str(), d.links.len(), d.measures_width), ("Arial", 0, None));
    assert_eq!(dimension_label(&d).0, "35.28 mm");
    // what isn't used isn't written
    let s = serde_json::to_string(&d).unwrap();
    assert!(!s.contains("links") && !s.contains("measure") && !s.contains("\"font\""), "{s}");
    let mut doc = Document::new(600.0, 600.0);
    let r = rect(&mut doc, 0.0, 0.0, 100.0, 40.0);
    let id = push(&mut doc, ObjKind::Dimension(d.clone()), (0.0, 0.0));
    doc.check_dimensions();
    change(&mut doc, |doc| doc.transform_objects(&[r], Affine::translate((50.0, 50.0))));
    assert_eq!(get(&doc, id).points, d.points);
}

#[test]
fn attachments_are_saved_and_wrong_ones_dropped() {
    let (doc, r, d) = measured();
    let mut back: Document = serde_json::from_str(&serde_json::to_string(&doc).unwrap()).unwrap();
    back.check_dimensions();
    change(&mut back, |doc| doc.transform_objects(&[r], about(Affine::scale(1.5), (100.0, 200.0))));
    assert_eq!(value(&back, d), "300");
    // the object of that id is another one here
    let mut other: Document = serde_json::from_str(&serde_json::to_string(&doc).unwrap()).unwrap();
    other.find_mut(r).unwrap().transform = Affine::translate((400.0, 400.0));
    other.check_dimensions();
    assert!(get(&other, d).links.is_empty());
    at(&other, d, &TOP);
}

// ---- its parts ----

fn boxes(o: &Object) -> Rect {
    o.world_path().bounding_box()
}

fn near(a: Rect, b: Rect) -> bool {
    [(a.x0, b.x0), (a.y0, b.y0), (a.x1, b.x1), (a.y1, b.y1)].iter().all(|(a, b)| (a - b).abs() < 1e-6)
}

#[test]
fn break_apart_gives_the_lines_and_the_value_as_text() {
    let (mut doc, _, d) = measured();
    let red = Color::rgb(200, 0, 0);
    doc.find_mut(d).unwrap().style.outline.color = Some(red);
    let (lines, letters) = (boxes(doc.find(d).unwrap()), dimension_text(&get(&doc, d)).path().bounding_box());
    let parts = change(&mut doc, |doc| ops::break_apart(doc, &[d]));
    assert!(doc.find(d).is_none());
    let [a, b] = parts[..] else { panic!("{parts:?}") };
    let (a, b) = (doc.find(a).unwrap(), doc.find(b).unwrap());
    assert!(matches!(a.kind, ObjKind::Path(_)) && near(boxes(a), lines));
    assert_eq!((a.style.fill.clone(), a.style.outline.color), (Fill::None, Some(red)));
    let ObjKind::Text(t) = &b.kind else { panic!("the value isn't text") };
    assert_eq!((t.content.as_str(), t.format.size), ("200", 12.0));
    assert!(near(boxes(b), letters), "{:?}, not {letters:?}", boxes(b));
    assert_eq!((b.style.fill.clone(), b.style.outline.color), (Fill::Solid(red), None));
}

#[test]
fn converted_to_curves_the_value_stays() {
    let mut doc = Document::new(600.0, 600.0);
    let d = dim(&mut doc, DimensionKind::Callout, &[(300.0, 200.0), (350.0, 150.0), (400.0, 150.0)]);
    if let ObjKind::Dimension(x) = &mut doc.find_mut(d).unwrap().kind {
        x.callout_shape = 1;
        x.text = "Note".into();
    }
    let whole = doc.find(d).unwrap().bounds();
    let letters = dimension_text(&get(&doc, d)).path().bounding_box();
    assert_eq!(change(&mut doc, |doc| ops::convert_to_curves(doc, &[d])), [d]);
    let g = doc.find(d).unwrap();
    let ObjKind::Group(parts) = &g.kind else { panic!("not two curves") };
    assert!(parts.len() == 2 && parts.iter().all(|p| matches!(p.kind, ObjKind::Path(_))));
    assert!(near(boxes(&parts[1]), letters));
    // the shape around the text is there
    assert!(near(g.bounds(), whole), "{:?}, not {whole:?}", g.bounds());
    assert!(boxes(&parts[0]).contains(Point::new(letters.x0 - 1.0, letters.y0 - 1.0)));
}

#[test]
fn the_font_of_the_value_is_used_and_listed() {
    let (mut doc, _, d) = measured();
    let small = dimension_text(&get(&doc, d)).ink.unwrap();
    if let ObjKind::Dimension(x) = &mut doc.find_mut(d).unwrap().kind {
        x.font = "Some Font Nobody Has".into();
        x.font_size = 24.0;
    }
    let big = dimension_text(&get(&doc, d)).ink.unwrap();
    assert!(big.height() > small.height() * 1.8, "{big:?} after {small:?}");
    assert!(doc.used_fonts().iter().any(|f| f.0 == "Some Font Nobody Has"));
}
