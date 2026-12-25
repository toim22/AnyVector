//! The drawing scale (#180): "1 : n" makes a unit on the page n units in the world, for all that is
//! read and typed; nothing on the page changes.

use kurbo::{Affine, Point};
use vector_core::document::DocSettings;
use vector_core::object::{dimension_label, DimensionKind, DimensionObj};
use vector_core::{Document, ObjKind, Object, Style, Unit};

fn set(text: &str) -> DocSettings {
    let mut s = DocSettings::default();
    assert!(s.set_scale(text), "{text}");
    s
}

#[test]
fn a_scale_multiplies_what_is_read_and_divides_what_is_typed() {
    let s = set("1:10");
    let inch = 72.0;
    assert_eq!(s.scale(), 10.0);
    assert!((Unit::Inches.to_unit(inch, s.measure()) - 10.0).abs() < 1e-9);
    assert!((Unit::Inches.from_unit(10.0, s.measure()) - inch).abs() < 1e-9);
    // paper lengths are as they were
    assert!((Unit::Inches.to_unit(inch, s.dpi) - 1.0).abs() < 1e-9);
    assert_eq!(set("2:1").scale(), 0.5);
    assert_eq!(set("5").scale(), 5.0);
}

#[test]
fn a_scale_keeps_the_way_it_was_given() {
    for (typed, shown, n) in [("1:50", "1:50", 50.0), ("2:1", "2:1", 0.5), ("1/4\" = 1'", "1/4\" = 1'", 48.0), ("20", "1:20", 20.0), ("1 : 75", "1:75", 75.0)] {
        let s = set(typed);
        assert_eq!((s.scale_text().as_str(), s.scale()), (shown, n), "{typed}");
    }
    // the number was changed by something that knows no names
    let mut s = set("1/4\" = 1'");
    s.drawing_scale = 10.0;
    assert_eq!(s.scale_text(), "1:10");
    // what can't be read changes nothing
    let before = s.clone();
    for t in ["", "abc", "0", "1:0", "-2:1"] {
        assert!(!s.set_scale(t), "{t}");
    }
    assert_eq!(s, before);
}

#[test]
fn pixels_have_no_scale_and_a_damaged_one_is_none() {
    let mut s = set("1:10");
    s.unit = Unit::Pixels;
    assert_eq!(s.scale(), 1.0);
    // kept for when the unit changes back
    s.unit = Unit::Millimeters;
    assert_eq!(s.scale(), 10.0);
    for n in [0.0, -3.0, f64::NAN, f64::INFINITY] {
        s.drawing_scale = n;
        assert_eq!(s.scale(), 1.0);
    }
}

/// Drawings saved before the scale did anything hold a number and no name.
#[test]
fn older_drawings_use_the_scale_they_hold() {
    let mut v = serde_json::to_value(DocSettings::default()).unwrap();
    assert!(v.get("drawing_scale_name").is_none(), "nothing new in drawings at 1:1");
    v["drawing_scale"] = 100.0.into();
    let s: DocSettings = serde_json::from_value(v).unwrap();
    assert_eq!((s.scale(), s.scale_text().as_str()), (100.0, "1:100"));
    let named = set("3\" = 1'");
    let back: DocSettings = serde_json::from_value(serde_json::to_value(&named).unwrap()).unwrap();
    assert_eq!(back, named);
}

fn with_dimension(kind: DimensionKind, unit: Unit, points: Vec<Point>) -> (Document, u64) {
    let mut doc = Document::new(600.0, 600.0);
    let id = doc.new_id();
    let d = DimensionObj { kind, points, unit, precision: 2, ..Default::default() };
    doc.pages[0].layers.last_mut().unwrap().objects.push(Object::new(id, ObjKind::Dimension(d), Affine::IDENTITY, Style::default()));
    doc.update_dimensions();
    (doc, id)
}

fn value(doc: &Document, id: u64) -> String {
    match &doc.find(id).unwrap().kind {
        ObjKind::Dimension(d) => dimension_label(d).0,
        _ => unreachable!(),
    }
}

/// The reporter's clip: the text of the dimension is multiplied, the object isn't touched.
#[test]
fn dimensions_show_world_lengths() {
    let (mut doc, id) = with_dimension(DimensionKind::Parallel, Unit::Meters, vec![Point::ZERO, Point::new(720.0 / 25.4, 0.0), Point::new(0.0, -20.0)]);
    let points = |doc: &Document| match &doc.find(id).unwrap().kind {
        ObjKind::Dimension(d) => d.points.clone(),
        _ => unreachable!(),
    };
    let before = points(&doc);
    assert_eq!(value(&doc, id), "0.01 m");
    doc.settings.set_scale("1:100");
    doc.update_dimensions();
    assert_eq!(value(&doc, id), "1.00 m");
    assert_eq!(points(&doc), before);
    doc.settings.set_scale("1:1");
    doc.update_dimensions();
    assert_eq!(value(&doc, id), "0.01 m");
}

#[test]
fn angles_have_no_scale_and_pixel_dimensions_count_pixels() {
    let (mut doc, id) = with_dimension(DimensionKind::Angular, Unit::Millimeters, vec![Point::ZERO, Point::new(10.0, 0.0), Point::new(0.0, 10.0), Point::new(7.0, 7.0)]);
    doc.settings.set_scale("1:100");
    doc.update_dimensions();
    assert_eq!(value(&doc, id), "90.00°");
    let (mut doc, id) = with_dimension(DimensionKind::Parallel, Unit::Pixels, vec![Point::ZERO, Point::new(72.0, 0.0), Point::new(0.0, -20.0)]);
    doc.settings.unit = Unit::Pixels;
    doc.settings.dpi = 300.0;
    doc.settings.set_scale("1:100");
    doc.update_dimensions();
    assert_eq!(value(&doc, id), "300.00 px");
}
