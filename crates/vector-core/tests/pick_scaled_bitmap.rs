//! A bitmap that is 1 x 1 in its own units and scaled up by its transform (how Corel files bring them in)
//! is picked within the click tolerance in points, not within that many of its own units.

use kurbo::{Affine, Point};
use vector_core::object::{ImageAdjust, ImageObj, ObjKind, Object};
use vector_core::style::Style;
use vector_core::Document;

#[test]
fn scaled_bitmap_is_not_picked_from_far_away() {
    let mut doc = Document::new(1000.0, 1000.0);
    let img = ImageObj { image: 1, w: 1.0, h: 1.0, crop: [0.0, 0.0, 1.0, 1.0], adjust: ImageAdjust::default() };
    let o = Object::new(doc.new_id(), ObjKind::Image(img), Affine::translate((100.0, 100.0)) * Affine::scale(400.0), Style::default());
    let id = o.id;
    doc.pages[0].layers[0].objects.push(o);
    // inside, and within the 3 pt tolerance of the edge
    assert_eq!(doc.hit_test(0, Point::new(300.0, 300.0), 3.0, true), Some(id));
    assert_eq!(doc.hit_test(0, Point::new(99.0, 300.0), 3.0, true), Some(id));
    // far from it (it used to be picked from 3 x 400 pt away)
    assert_eq!(doc.hit_test(0, Point::new(30.0, 300.0), 3.0, true), None);
    assert_eq!(doc.hit_test(0, Point::new(900.0, 900.0), 3.0, true), None);
}

/// Ctrl+click in a group: an unfilled frame drawn over other objects is picked only near its outline
/// (or where nothing else is), so the objects under it can be reached.
#[test]
fn an_unfilled_frame_does_not_hide_what_is_under_it() {
    use vector_core::color::Color;
    use vector_core::object::{CornerType, RectShape};
    use vector_core::style::{Fill, Style};
    let mut doc = Document::new(1000.0, 1000.0);
    let rect = |w: f64, h: f64| ObjKind::Rect(RectShape { w, h, radii: [0.0; 4], corner: CornerType::default() });
    let small = Object::new(doc.new_id(), rect(50.0, 50.0), Affine::translate((200.0, 200.0)), Style { fill: Fill::Solid(Color::rgb(255, 0, 0)), ..Style::default() });
    let frame = Object::new(doc.new_id(), rect(400.0, 400.0), Affine::translate((100.0, 100.0)), Style { fill: Fill::None, ..Style::default() });
    let (small_id, frame_id) = (small.id, frame.id);
    // the frame is last: on top
    let group = Object::new(doc.new_id(), ObjKind::Group(vec![small, frame]), Affine::IDENTITY, Style::default());
    let gid = group.id;
    doc.pages[0].layers[0].objects.push(group);
    let g = doc.find(gid).unwrap();
    assert_eq!(doc.child_at(g, Point::new(225.0, 225.0), 3.0, true), Some(small_id), "on the small rectangle");
    assert_eq!(doc.child_at(g, Point::new(400.0, 400.0), 3.0, true), Some(frame_id), "inside the frame, nothing else there");
    assert_eq!(doc.child_at(g, Point::new(101.0, 300.0), 3.0, true), Some(frame_id), "on the frame's outline");
}
