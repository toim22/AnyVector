use super::*;
use kurbo::{Affine, BezPath, Point, Rect};
use vector_core::document::{Document, Layer};
use vector_core::object::{EllipseKind, EllipseShape, ObjKind, Object, RectShape};
use vector_core::path::NodePath;
use vector_core::style::{Fill, Gradient, GradientStop, LineCap, LineJoin, Outline, SpreadMode, Style};
use vector_core::text::{CharFormat, TextObj};

fn style(fill: Fill, outline: Outline) -> Style {
    Style { fill, outline, ..Default::default() }
}

fn pen(color: Color, width: f64) -> Outline {
    Outline { color: Some(color), width, ..Default::default() }
}

/// The drawing CorelDRAW is checked against (`write_samples_for_coreldraw`): two letter pages;
/// the first with two layers, a group, a fountain fill, a dashed outline, a CMYK color and text,
/// the second with a rounded rectangle.
pub(crate) fn sample() -> Document {
    let mut doc = Document::new(612.0, 792.0);
    let red = Color::rgb(255, 0, 0);
    let id = doc.new_id();
    let rect = Object::new(id, ObjKind::Rect(RectShape { w: 144.0, h: 144.0, radii: [0.0; 4], corner: Default::default() }), Affine::translate((72.0, 72.0)), style(Fill::Solid(red), pen(Color::BLACK, 1.0)));
    let id = doc.new_id();
    let ellipse = Object::new(id, ObjKind::Ellipse(EllipseShape { w: 144.0, h: 72.0, kind: EllipseKind::Ellipse, start: 0.0, end: 0.0, clockwise: false }), Affine::translate((288.0, 72.0)), style(Fill::Solid(Color::rgb(0, 0, 255)), Outline::none()));
    let mut bp = BezPath::new();
    bp.move_to((72.0, 360.0));
    bp.curve_to((108.0, 288.0), (180.0, 288.0), (216.0, 360.0));
    bp.line_to((216.0, 432.0));
    let id = doc.new_id();
    let curve = Object::new(id, ObjKind::Path(NodePath::from_bez(&bp)), Affine::IDENTITY, style(Fill::None, Outline { cap: LineCap::Round, join: LineJoin::Round, ..pen(Color::rgb(0, 128, 0), 2.0) }));
    doc.pages[0].layers[0].objects = vec![rect, ellipse, curve];

    let mut second = Layer::new(doc.new_id(), "Second");
    let id = doc.new_id();
    let mut yellow = Color::from_cmyk(0.0, 0.0, 100.0, 0.0);
    yellow.cmyk = Some([0, 0, 100, 0]);
    second.objects.push(Object::new(id, ObjKind::Rect(RectShape { w: 144.0, h: 144.0, radii: [0.0; 4], corner: Default::default() }), Affine::translate((360.0, 432.0)), style(Fill::Solid(yellow), Outline::none())));
    let id = doc.new_id();
    let dashed = Object::new(id, ObjKind::Rect(RectShape { w: 72.0, h: 72.0, radii: [0.0; 4], corner: Default::default() }), Affine::translate((36.0, 576.0)), style(Fill::None, Outline { dash: vec![5.0, 2.0], ..pen(Color::BLACK, 3.0) }));
    let id = doc.new_id();
    let mut g = Gradient::linear(Color::rgb(255, 255, 0), Color::rgb(0, 0, 255));
    g.stops = vec![GradientStop::new(0.0, Color::rgb(255, 255, 0)), GradientStop::new(1.0, Color::rgb(0, 0, 255))];
    let fountain = Object::new(id, ObjKind::Ellipse(EllipseShape { w: 72.0, h: 72.0, kind: EllipseKind::Ellipse, start: 0.0, end: 0.0, clockwise: false }), Affine::translate((72.0, 612.0)), style(Fill::Gradient(g), pen(Color::BLACK, 0.5)));
    let id = doc.new_id();
    second.objects.push(Object::new(id, ObjKind::Group(vec![dashed, fountain]), Affine::IDENTITY, Style::default()));
    let id = doc.new_id();
    let text = TextObj::artistic("Hello CMX", CharFormat { size: 24.0, ..Default::default() });
    second.objects.push(Object::new(id, ObjKind::Text(text), Affine::translate((288.0, 648.0)), style(Fill::Solid(Color::BLACK), Outline::none())));
    doc.pages[0].layers.push(second);

    let p = doc.add_page(1, 612.0, 792.0);
    let id = doc.new_id();
    doc.pages[p].layers[0].objects.push(Object::new(id, ObjKind::Rect(RectShape { w: 144.0, h: 144.0, radii: [20.0; 4], corner: Default::default() }), Affine::translate((144.0, 144.0)), style(Fill::Solid(Color::rgb(0, 200, 0)), pen(Color::BLACK, 0.5))));
    doc
}

/// What is in a PowerClip is cut to where its frame showed it: with the nonzero rule also where the frame overlaps itself.
#[test]
fn clips_that_overlap_themselves_have_no_holes() {
    use vector_core::geom::contains;
    let ring = BezPath::from_svg("M20 20 H180 V180 H20 Z M70 70 H130 V130 H70 Z").unwrap();
    for even_odd in [true, false] {
        let mut doc = Document::new(200.0, 200.0);
        let inside = Object::new(1, ObjKind::Rect(RectShape { w: 200.0, h: 200.0, radii: [0.0; 4], corner: Default::default() }), Affine::IDENTITY, style(Fill::Solid(Color::rgb(200, 0, 0)), pen(Color::BLACK, 60.0)));
        let frame = Object::new(2, ObjKind::Path(NodePath::from_bez(&ring)), Affine::IDENTITY, Style { even_odd, ..style(Fill::None, Outline::none()) });
        doc.pages[0].layers[0].objects.push(Object::new(3, ObjKind::PowerClip { frame: Box::new(frame), contents: vec![inside] }, Affine::IDENTITY, Style::default()));
        doc.ensure_next_id();
        let back = crate::corel::cmx::load_from_bytes(&to_bytes(&doc, &CmxOptions::default()).unwrap().0).unwrap();
        let mut all = vec![];
        back.pages[0].layers.iter().flat_map(|l| &l.objects).for_each(|o| leaves(o, &mut all));
        let shows = |c: Color, x: f64, y: f64| all.iter().any(|o| o.style.fill == Fill::Solid(c) && contains(&o.world_path(), Point::new(x, y), o.style.even_odd));
        // the fill, and the outline cut to the frame
        assert_eq!((shows(Color::rgb(200, 0, 0), 50.0, 100.0), shows(Color::rgb(200, 0, 0), 100.0, 100.0)), (true, !even_odd), "{even_odd}: {all:?}");
        assert!(shows(Color::BLACK, 25.0, 100.0) && !shows(Color::BLACK, 10.0, 100.0), "{even_odd}");
    }
}

/// The dashes of a thin line come back as CorelDRAW measures them, and those of AnyVector's own as long as they were.
#[test]
fn dashes_of_thin_lines_keep_their_length() {
    let mut doc = Document::new(300.0, 300.0);
    let lines = [
        Outline { dash: vec![5.0, 2.0], dash_min_width: HAIRLINE, ..pen(Color::BLACK, 0.0) },
        Outline { dash: vec![HAIRLINE * 6.0, HAIRLINE * 4.0], ..pen(Color::BLACK, 0.25) },
        Outline { dash: vec![5.0, 2.0], ..pen(Color::BLACK, 2.0) },
    ];
    for (i, ol) in lines.iter().enumerate() {
        let id = doc.new_id();
        doc.pages[0].layers[0].objects.push(Object::new(id, ObjKind::Rect(RectShape { w: 50.0, h: 50.0, radii: [0.0; 4], corner: Default::default() }), Affine::translate((20.0 + 80.0 * i as f64, 20.0)), style(Fill::None, ol.clone())));
    }
    let (bytes, _) = to_bytes(&doc, &CmxOptions { pages: vec![0] }).unwrap();
    let back = crate::corel::cmx::load_from_bytes(&bytes).unwrap();
    let mut all = vec![];
    back.pages[0].layers.iter().flat_map(|l| &l.objects).for_each(|o| leaves(o, &mut all));
    let back: Vec<Outline> = all.into_iter().map(|o| o.style.outline).collect();
    assert_eq!(back[0].dash, [5.0, 2.0]);
    for (a, b) in back.iter().zip(&lines) {
        assert!(a.dash_lengths().iter().zip(b.dash_lengths()).all(|(a, b)| near(*a, b, 0.11)), "{a:?} for {b:?}");
    }
    assert_eq!(back.iter().map(|o| o.dash_min_width).collect::<Vec<_>>(), [HAIRLINE, HAIRLINE, 0.5]);
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn bounds_near(a: Rect, b: Rect, tol: f64) -> bool {
    near(a.x0, b.x0, tol) && near(a.y0, b.y0, tol) && near(a.x1, b.x1, tol) && near(a.y1, b.y1, tol)
}

/// Every leaf object of a page, in drawing order.
fn leaves(o: &Object, out: &mut Vec<Object>) {
    match &o.kind {
        ObjKind::Group(kids) => kids.iter().for_each(|k| leaves(k, out)),
        _ => out.push(o.clone()),
    }
}

#[test]
fn a_cmx_copy_reads_back_with_its_pages_layers_and_shapes() {
    let doc = sample();
    let (bytes, notes) = to_bytes(&doc, &CmxOptions::default()).unwrap();
    assert!(crate::corel::cmx::is_cmx(&bytes));
    assert_eq!(&bytes[8..12], b"CMX1");
    assert_eq!(notes, vec![NOTE_TEXT.to_string()], "only the text changes");
    // a .cdr named copy is recognised as a Corel file, not as AnyVector's
    assert_eq!(crate::cdr::detect(&bytes), crate::cdr::CdrKind::CorelDraw);

    let back = crate::corel::cmx::load_from_bytes(&bytes).unwrap();
    assert_eq!(back.pages.len(), 2);
    for p in &back.pages {
        assert!(near(p.width, 612.0, 0.01) && near(p.height, 792.0, 0.01), "{} x {}", p.width, p.height);
    }
    let names: Vec<&str> = back.pages[0].layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Layer 1", "Second"]);

    // first layer: the rectangle, the ellipse and the open curve, where they were
    let l1 = &back.pages[0].layers[0].objects;
    assert_eq!(l1.len(), 3);
    assert!(bounds_near(l1[0].bounds(), Rect::new(72.0, 72.0, 216.0, 216.0), 0.01), "{:?}", l1[0].bounds());
    assert_eq!(l1[0].style.fill, Fill::Solid(Color::rgb(255, 0, 0)));
    assert!(near(l1[0].style.outline.width, 1.0, 0.001), "{}", l1[0].style.outline.width);
    assert_eq!(l1[0].style.outline.color, Some(Color::BLACK));
    assert!(bounds_near(l1[1].bounds(), Rect::new(288.0, 72.0, 432.0, 144.0), 0.01), "{:?}", l1[1].bounds());
    assert_eq!(l1[1].style.fill, Fill::Solid(Color::rgb(0, 0, 255)));
    assert!(!l1[1].style.outline.is_visible());
    let c = &l1[2];
    assert!(matches!(c.kind, ObjKind::Path(_)));
    assert_eq!(c.style.fill, Fill::None);
    assert_eq!(c.style.outline.color, Some(Color::rgb(0, 128, 0)));
    assert!(near(c.style.outline.width, 2.0, 0.001));
    assert_eq!((c.style.outline.cap, c.style.outline.join), (LineCap::Round, LineJoin::Round));
    if let ObjKind::Path(np) = &c.kind {
        assert!(!np.is_closed());
        let bp = np.to_bez();
        let kinds: Vec<u8> = bp.elements().iter().map(|e| match e {
            PathEl::MoveTo(_) => b'M',
            PathEl::LineTo(_) => b'L',
            PathEl::CurveTo(..) => b'C',
            _ => b'?',
        }).collect();
        assert_eq!(kinds, b"MCL");
        assert!(bp.elements()[0].end_point().unwrap().distance(Point::new(72.0, 360.0)) < 0.01);
    }

    // second layer: the CMYK rectangle, the group (dashed square and fountain circle), the text
    let l2 = &back.pages[0].layers[1].objects;
    assert_eq!(l2.len(), 3, "{:?}", l2.iter().map(|o| o.kind.type_name()).collect::<Vec<_>>());
    match &l2[0].style.fill {
        // the reader turns CMYK into RGB with its own profile, so allow a few levels
        Fill::Solid(c) => {
            let y = yellow_rgb();
            assert!([(c.r, y.r), (c.g, y.g), (c.b, y.b)].iter().all(|(a, b)| a.abs_diff(*b) <= 4), "{c:?} vs {y:?}");
        }
        f => panic!("{f:?}"),
    }
    let ObjKind::Group(kids) = &l2[1].kind else { panic!("{:?}", l2[1].kind.type_name()) };
    assert_eq!(kids.len(), 2);
    assert_eq!(kids[0].style.outline.dash, vec![5.0, 2.0]);
    assert!(near(kids[0].style.outline.width, 3.0, 0.001));
    assert_eq!(kids[0].style.fill, Fill::None);
    let Fill::Gradient(g) = &kids[1].style.fill else { panic!("{:?}", kids[1].style.fill) };
    let s = g.sorted_stops();
    assert_eq!((s[0].color, s[s.len() - 1].color), (Color::rgb(255, 255, 0), Color::rgb(0, 0, 255)));
    // the text, as curves, where it was
    let mut text = vec![];
    leaves(&l2[2], &mut text);
    assert!(!text.is_empty() && text.iter().all(|o| matches!(o.kind, ObjKind::Path(_))));
    let tb = text.iter().map(|o| o.bounds()).reduce(|a, b| a.union(b)).unwrap();
    let source = doc.pages[0].layers[1].objects[2].bounds();
    assert!(tb.x0 >= source.x0 - 1.0 && tb.x1 <= source.x1 + 1.0 && tb.y0 >= source.y0 - 1.0 && tb.y1 <= source.y1 + 1.0, "{tb:?} outside {source:?}");
    assert!(tb.width() > 50.0 && tb.height() > 10.0, "{tb:?}");

    // the second page's rounded rectangle, with its round corners
    let p2 = &back.pages[1].layers[0].objects;
    assert_eq!(p2.len(), 1);
    assert!(bounds_near(p2[0].bounds(), Rect::new(144.0, 144.0, 288.0, 288.0), 0.01), "{:?}", p2[0].bounds());
    if let ObjKind::Path(np) = &p2[0].kind {
        assert!(np.is_closed());
        assert!(np.to_bez().elements().iter().any(|e| matches!(e, PathEl::CurveTo(..))));
    } else {
        panic!("{}", p2[0].kind.type_name());
    }
}

fn yellow_rgb() -> Color {
    Color::from_cmyk(0.0, 0.0, 100.0, 0.0)
}

#[test]
fn the_file_is_laid_out_as_coreldraw_writes_it() {
    let (b, _) = to_bytes(&sample(), &CmxOptions::default()).unwrap();
    // header: id, platform, byte order, coordinate size, version, units
    assert_eq!(&b[0..4], b"RIFF");
    assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize, b.len() - 8);
    assert_eq!(&b[12..16], b"cont");
    let cont = &b[20..];
    assert!(cont.starts_with(b"{Corel Binary Meta File}"));
    assert_eq!(&cont[48..49], b"2");
    assert_eq!(&cont[52..53], b"4");
    assert_eq!(u16::from_le_bytes([cont[62], cont[63]]), 35);
    // the master index lists the tables CorelDRAW looks for
    let index = u32::from_le_bytes(cont[84..88].try_into().unwrap()) as usize;
    assert_eq!(&b[index..index + 4], b"ixmr");
    let n = u16::from_le_bytes([b[index + 12], b[index + 13]]) as usize;
    let ids: Vec<u16> = (0..n).map(|i| u16::from_le_bytes([b[index + 14 + i * 6], b[index + 15 + i * 6]])).collect();
    assert_eq!(ids, [1, 2, 3, 15, 16, 17, 18, 19, 20, 21]);
    for i in 0..n {
        let at = u32::from_le_bytes(b[index + 16 + i * 6..index + 20 + i * 6].try_into().unwrap()) as usize;
        let tag = &b[at..at + 4];
        let want: &[u8] = match ids[i] {
            1 => b"ixmr",
            2 => b"ixpg",
            3 => b"ixtl",
            15 => b"rotl",
            16 => b"rott",
            17 => b"rota",
            18 => b"rscr",
            19 => b"rpen",
            20 => b"rdot",
            _ => b"rclr",
        };
        assert_eq!(tag, want, "table {}", ids[i]);
    }
    // every chunk ends where the next begins; every instruction of a page has an even size
    // (CorelDRAW drops the rest of a page after an odd one)
    let mut at = 12;
    let mut pages = 0;
    while at + 8 <= b.len() {
        let size = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
        if &b[at..at + 4] == b"page" {
            pages += 1;
            let (mut p, end) = (at + 8, at + 8 + size);
            while p < end {
                let short = i16::from_le_bytes([b[p], b[p + 1]]);
                let n = if short < 0 { i32::from_le_bytes(b[p + 2..p + 6].try_into().unwrap()) as usize } else { short as usize };
                assert!(n >= 4 && n % 2 == 0, "instruction of size {n} at {p:#x}");
                p += n;
            }
            assert_eq!(p, end);
        }
        at += 8 + size + (size & 1);
    }
    assert_eq!(at, b.len());
    assert_eq!(pages, 2);
}

#[test]
fn curves_close_on_their_first_point_with_coreldraws_point_types() {
    let mut bp = BezPath::new();
    bp.move_to((0.0, 0.0));
    bp.line_to((100.0, 0.0));
    bp.curve_to((150.0, 0.0), (150.0, 100.0), (100.0, 100.0));
    bp.close_path();
    // a stray point alone is left out
    bp.move_to((500.0, 500.0));
    let (pts, kinds) = points(&bp);
    assert_eq!(pts.len(), 6);
    assert_eq!(pts[5], pts[0], "a closed subpath ends on its first point");
    assert_eq!(kinds, vec![0x0c, 0x44, 0xc0, 0xc0, 0x84, 0x48]);
    // an ellipse's nodes are symmetrical
    let e = kurbo::Ellipse::new((0.0, 0.0), (1000.0, 1000.0), 0.0).to_path(0.1);
    let (_, kinds) = points(&e);
    assert!(kinds.iter().filter(|k| *k & 0xc0 == PT_CURVE).take(3).all(|k| k & PT_SYMMETRIC != 0), "{kinds:x?}");
}

#[test]
fn fountain_fills_keep_their_colors_where_the_gradient_puts_them() {
    // a linear fill from a quarter to three quarters of the width: CorelDRAW spans the whole
    // box, so the colors move to 25% and 75%
    let mut doc = Document::new(200.0, 200.0);
    let mut g = Gradient::linear(Color::rgb(255, 0, 0), Color::rgb(0, 0, 255));
    g.start = Point::new(0.25, 0.5);
    g.end = Point::new(0.75, 0.5);
    let id = doc.new_id();
    doc.pages[0].layers[0].objects.push(Object::new(id, ObjKind::Rect(RectShape { w: 100.0, h: 50.0, radii: [0.0; 4], corner: Default::default() }), Affine::translate((50.0, 50.0)), style(Fill::Gradient(g.clone()), Outline::none())));
    let mut b = Builder::new(&doc);
    let page = b.page(0);
    let Item::Curve { fill: Some(CmxFill::Fountain { kind, angle, stops, .. }), .. } = &page.layers[0].items[0] else { panic!() };
    assert_eq!(*kind, 0);
    assert!(angle.abs() < 1e-6);
    let at: Vec<u16> = stops.iter().map(|s| s.1).collect();
    assert_eq!(at, [0, 25, 75, 100]);
    // read back, the gradient draws the same colors at the same places
    let (bytes, _) = to_bytes(&doc, &CmxOptions::default()).unwrap();
    let back = crate::corel::cmx::load_from_bytes(&bytes).unwrap();
    let o = &back.pages[0].layers[0].objects[0];
    let Fill::Gradient(rg) = &o.style.fill else { panic!() };
    for x in [0.1, 0.25, 0.5, 0.75, 0.9] {
        let want = g.color_at(((x - 0.25) / 0.5f64).clamp(0.0, 1.0));
        let t = ((x - rg.start.x) / (rg.end.x - rg.start.x)).clamp(0.0, 1.0);
        let got = rg.color_at(t);
        assert!((want.r as i32 - got.r as i32).abs() <= 8 && (want.b as i32 - got.b as i32).abs() <= 8, "at {x}: {want:?} vs {got:?}");
    }

    // a radial fill reaching half way out: CorelDRAW runs it from the farthest corner to the center
    let mut g = Gradient::radial(Color::WHITE, Color::BLACK);
    g.end = Point::new(0.75, 0.5);
    let mut b = Builder::new(&doc);
    let CmxFill::Fountain { kind, stops, cx, cy, .. } = b.fountain(&g, Affine::scale(100.0), Rect::new(0.0, 0.0, 100.0, 100.0)) else { panic!() };
    assert_eq!((kind, cx, cy), (1, 0, 0));
    let at: Vec<u16> = stops.iter().map(|s| s.1).collect();
    assert_eq!(at, [0, 65, 100], "black from the corners to the circle, then to white at the center");
    assert_eq!(b.tables.colors[stops[0].0 as usize - 1], ColorRec::Rgb([0, 0, 0]));
    assert_eq!(b.tables.colors[stops[2].0 as usize - 1], ColorRec::Rgb([255, 255, 255]));
}

#[test]
fn what_a_cmx_copy_cannot_hold_is_said() {
    let mut doc = Document::new(200.0, 200.0);
    let id = doc.new_id();
    let mut o = Object::new(id, ObjKind::Rect(RectShape { w: 50.0, h: 50.0, radii: [0.0; 4], corner: Default::default() }), Affine::translate((10.0, 10.0)), style(Fill::Solid(Color::BLACK), Outline::none()));
    o.style.transparency = Transparency::Uniform(50.0);
    o.effects.drop_shadow = Some(Default::default());
    doc.pages[0].layers[0].objects.push(o);
    let mut hidden = Layer::new(doc.new_id(), "Hidden");
    hidden.visible = false;
    let id = doc.new_id();
    hidden.objects.push(Object::new(id, ObjKind::Rect(RectShape { w: 5.0, h: 5.0, radii: [0.0; 4], corner: Default::default() }), Affine::IDENTITY, Style::default()));
    doc.pages[0].layers.push(hidden);
    let (bytes, notes) = to_bytes(&doc, &CmxOptions::default()).unwrap();
    assert_eq!(notes, vec![NOTE_RASTER_EFFECTS.to_string(), NOTE_TRANSPARENCY.to_string(), NOTE_HIDDEN.to_string()]);
    // the rectangle itself is there
    let back = crate::corel::cmx::load_from_bytes(&bytes).unwrap();
    assert_eq!(back.pages[0].layers.len(), 1);
    assert_eq!(back.pages[0].layers[0].objects.len(), 1);
}

#[test]
fn a_curve_too_long_for_one_instruction_is_split() {
    let mut doc = Document::new(1000.0, 1000.0);
    let mut bp = BezPath::new();
    bp.move_to((0.0, 0.0));
    for i in 1..20_000 {
        bp.line_to((i as f64 * 0.05, (i as f64 * 0.01).sin() * 100.0 + 500.0));
    }
    let id = doc.new_id();
    doc.pages[0].layers[0].objects.push(Object::new(id, ObjKind::Path(NodePath::from_bez(&bp)), Affine::IDENTITY, style(Fill::None, pen(Color::BLACK, 1.0))));
    let (bytes, _) = to_bytes(&doc, &CmxOptions::default()).unwrap();
    let back = crate::corel::cmx::load_from_bytes(&bytes).unwrap();
    let mut out = vec![];
    for o in &back.pages[0].layers[0].objects {
        leaves(o, &mut out);
    }
    assert!(out.len() >= 3, "{}", out.len());
    let nodes: usize = out.iter().map(|o| if let ObjKind::Path(np) = &o.kind { np.to_bez().elements().len() } else { 0 }).sum();
    assert!(nodes >= 20_000, "{nodes}");
}

/// The first page of a drawing and of its CMX copy, drawn: the pixels where a channel differs by
/// more than `far`, out of all of them. And the copy's notes.
fn compare_by(doc: &Document, far: u8) -> (usize, usize, Vec<String>) {
    let (bytes, notes) = to_bytes(doc, &CmxOptions::default()).unwrap();
    let back = crate::corel::cmx::load_from_bytes(&bytes).unwrap();
    let draw = |d: &Document| vector_render::render_page_image(d, 0, 96.0, Some(Color::WHITE), None, true).unwrap();
    let (a, b) = (draw(doc), draw(&back));
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    let n = a.data().chunks(4).zip(b.data().chunks(4)).filter(|(p, q)| (0..3).any(|i| p[i].abs_diff(q[i]) > far)).count();
    (n, a.data().len() / 4, notes)
}

/// The pixels painted in one of the two and left as bare paper in the other, past the smoothing of the edges.
fn missing(doc: &Document) -> usize {
    let (bytes, _) = to_bytes(doc, &CmxOptions::default()).unwrap();
    let back = crate::corel::cmx::load_from_bytes(&bytes).unwrap();
    let draw = |d: &Document| vector_render::render_page_image(d, 0, 96.0, None, None, true).unwrap();
    let (a, b) = (draw(doc), draw(&back));
    a.data().chunks(4).zip(b.data().chunks(4)).filter(|(p, q)| p[3].abs_diff(q[3]) > 128).count()
}

/// The pixels that are clearly different.
fn compare(doc: &Document) -> (usize, usize, Vec<String>) {
    compare_by(doc, 48)
}

fn rect_at(doc: &mut Document, x: f64, y: f64, w: f64, h: f64, st: Style) -> Object {
    Object::new(doc.new_id(), ObjKind::Rect(RectShape { w, h, radii: [0.0; 4], corner: Default::default() }), Affine::translate((x, y)), st)
}

#[test]
fn a_long_text_keeps_the_holes_of_its_letters() {
    // far more points than one curve instruction holds: the text is split many times
    let mut doc = Document::new(700.0, 400.0);
    let text = vec!["a good book about 8 people 0 dogged egg baboon ode"; 10].join("\n");
    let id = doc.new_id();
    let text = TextObj::artistic(&text, CharFormat { size: 24.0, ..Default::default() });
    doc.pages[0].layers[0].objects.push(Object::new(id, ObjKind::Text(text), Affine::translate((20.0, 40.0)), style(Fill::Solid(Color::BLACK), Outline::none())));
    // paper where there was ink or ink where there was paper, more than the edges' smoothing
    let (different, _, notes) = compare_by(&doc, 128);
    assert_eq!(different, 0, "a letter lost its hole");
    assert_eq!(notes, [NOTE_TEXT]);
}

#[test]
fn a_filled_curve_too_long_for_one_instruction_keeps_its_fill() {
    // a ring with a wavy edge and a round hole, filled with a fountain fill
    let mut bp = BezPath::new();
    for (n, r, wave) in [(16_000, 170.0, 6.0), (4_000, 90.0, 0.0)] {
        for k in 0..n {
            let a = k as f64 / n as f64 * std::f64::consts::TAU;
            let r = r + wave * (a * 60.0).sin();
            let p = Point::new(200.0 + a.cos() * r, 200.0 + a.sin() * r);
            if k == 0 {
                bp.move_to(p);
            } else {
                bp.line_to(p);
            }
        }
        bp.close_path();
    }
    let mut doc = Document::new(400.0, 400.0);
    let g = Gradient::linear(Color::rgb(255, 220, 0), Color::rgb(0, 40, 160));
    for (fill, outline) in [(Fill::Gradient(g), pen(Color::BLACK, 2.0)), (Fill::Solid(Color::rgb(200, 0, 0)), Outline::none())] {
        let id = doc.new_id();
        doc.pages[0].layers[0].objects = vec![Object::new(id, ObjKind::Path(NodePath::from_bez(&bp)), Affine::IDENTITY, style(fill, outline))];
        let (different, all, notes) = compare(&doc);
        assert!(different < all / 1000, "{different} of {all} pixels");
        assert!(notes.is_empty(), "{notes:?}");
    }
}

#[test]
fn fountain_settings_are_kept_as_colors() {
    use vector_core::style::GradientKind;
    let mut doc = Document::new(600.0, 420.0);
    let plain = Gradient::linear(Color::rgb(255, 230, 0), Color::rgb(0, 0, 180));
    let mut three = plain.clone();
    three.stops.insert(1, GradientStop::new(0.3, Color::rgb(220, 0, 60)));
    let short = |kind| Gradient { kind, start: Point::new(0.5, 0.5), end: Point::new(0.75, 0.5), ..plain.clone() };
    let fills = [
        Gradient { steps: 5, ..plain.clone() },
        Gradient { accel: 70.0, ..plain.clone() },
        Gradient { smooth: true, ..three.clone() },
        Gradient { blend: 1, ..plain.clone() },
        Gradient { spread: SpreadMode::Repeat, ..short(GradientKind::Linear) },
        Gradient { spread: SpreadMode::Reflect, ..short(GradientKind::Linear) },
        Gradient { steps: 4, ..short(GradientKind::Elliptical) },
        Gradient { steps: 3, end: Point::new(1.0, 0.5), ..short(GradientKind::Rectangular) },
    ];
    for (i, g) in fills.iter().enumerate() {
        let o = rect_at(&mut doc, 10.0 + (i % 4) as f64 * 145.0, 20.0 + (i / 4) as f64 * 200.0, 130.0, 130.0, style(Fill::Gradient(g.clone()), Outline::none()));
        doc.pages[0].layers[0].objects = vec![o];
        let (different, all, notes) = compare(&doc);
        // colors jump within a percent of the fill in the copy
        assert!(different < all / 250, "fill {i}: {different} of {all} pixels");
        assert!(notes.is_empty(), "{notes:?}");
    }
}

/// CorelDRAW's own rule for a linear fill: the color at `p` for an angle on the page and stops in percent, from one side
/// of the box to the other along that angle.
fn in_coreldraw(angle: f64, stops: &[(f64, Color)], bounds: Rect, p: Point) -> Color {
    let dir = kurbo::Vec2::from_angle(-angle.to_radians());
    let length = bounds.width() * dir.x.abs() + bounds.height() * dir.y.abs();
    crate::emf::stop_color(stops, 0.5 + (p - bounds.center()).dot(dir) / length)
}

#[test]
fn a_slanted_fountain_fill_keeps_its_slant_in_any_box() {
    let near = |a: Color, b: Color| a.r.abs_diff(b.r) <= 6 && a.b.abs_diff(b.b) <= 6;
    let plain = Gradient::linear(Color::rgb(255, 0, 0), Color::rgb(0, 0, 255));
    for (w, h, turn) in [(300.0, 100.0, 0.0), (80.0, 160.0, 0.0), (120.0, 120.0, 0.0), (200.0, 70.0, 0.5)] {
        for (start, end) in [((0.0, 0.0), (1.0, 1.0)), ((0.2, 0.9), (0.7, 0.3)), ((0.0, 0.5), (1.0, 0.5)), ((0.9, 0.1), (0.4, 0.8))] {
            let what = format!("{w}x{h} turned {turn}, {start:?} to {end:?}");
            let g = Gradient { start: start.into(), end: end.into(), ..plain.clone() };
            let mut doc = Document::new(400.0, 400.0);
            let mut o = rect_at(&mut doc, 0.0, 0.0, w, h, style(Fill::Gradient(g.clone()), Outline::none()));
            o.transform = Affine::translate((130.0, 80.0)) * Affine::rotate(turn);
            let (to_page, bounds) = (o.transform * Affine::scale_non_uniform(w, h), o.bounds());
            doc.pages[0].layers[0].objects = vec![o];
            // the colors CorelDRAW gives the places of the shape are the drawing's
            let mut b = Builder::new(&doc);
            let page = b.page(0);
            let Item::Curve { fill: Some(CmxFill::Fountain { kind: 0, angle, stops, .. }), .. } = &page.layers[0].items[0] else { panic!("{what}") };
            let stops: Vec<(f64, Color)> = stops
                .iter()
                .map(|(c, at)| {
                    let ColorRec::Rgb([r, g, b]) = b.tables.colors[*c as usize - 1] else { panic!() };
                    (*at as f64 / 100.0, Color::rgb(r, g, b))
                })
                .collect();
            for (u, v) in [(0.05, 0.05), (0.95, 0.05), (0.5, 0.5), (0.3, 0.8), (0.05, 0.95), (0.95, 0.95)] {
                let (want, got) = (vector_render::gradient_color(&g, u, v), in_coreldraw(*angle, &stops, bounds, to_page * Point::new(u, v)));
                assert!(near(want, got), "{what}, at {u}, {v}: {want:?}, in CorelDRAW {got:?}");
            }
            // and the copy opens here with the same picture
            let (different, all, notes) = compare_by(&doc, 12);
            assert!(different < all / 1000 && notes.is_empty(), "{what}: {different} pixels, {notes:?}");
        }
    }
}

#[test]
fn fountain_fills_that_cannot_follow_their_shape_are_said() {
    use vector_core::style::GradientKind;
    let round = Gradient::radial(Color::WHITE, Color::BLACK);
    let note = |kind, w: f64, h: f64, g: Gradient| {
        let mut doc = Document::new(400.0, 400.0);
        let o = rect_at(&mut doc, 20.0, 20.0, w, h, style(Fill::Gradient(Gradient { kind, ..g }), Outline::none()));
        doc.pages[0].layers[0].objects = vec![o];
        to_bytes(&doc, &CmxOptions::default()).unwrap().1.contains(&NOTE_FOUNTAINS.to_string())
    };
    for kind in [GradientKind::Elliptical, GradientKind::Conical, GradientKind::Rectangular] {
        assert!(!note(kind, 100.0, 100.0, round.clone()), "{kind:?}");
        assert!(note(kind, 200.0, 100.0, round.clone()), "{kind:?} in a wide box");
    }
    assert!(!note(GradientKind::Linear, 200.0, 100.0, round.clone()));
    // from a corner to the opposite one: a CMX fill reaches the corner farthest from its center
    let corner = Gradient { start: Point::ZERO, end: Point::new(1.0, 1.0), ..round.clone() };
    assert!(!note(GradientKind::Elliptical, 100.0, 100.0, corner.clone()));
    assert!(!note(GradientKind::Conical, 100.0, 100.0, corner));
    // a center farther away than the box is wide
    let away = Gradient { start: Point::new(2.0, 0.5), end: Point::new(3.0, 0.5), ..round };
    assert!(note(GradientKind::Elliptical, 100.0, 100.0, away));
}

#[test]
fn no_object_goes_missing_for_its_fill_or_outline() {
    use vector_core::style::{GradientKind, WidthProfile};
    // drawn as pictures by the other exports: they have to be curves here
    let mut doc = Document::new(400.0, 300.0);
    let g = Gradient { kind: GradientKind::Rectangular, start: Point::new(0.5, 0.5), end: Point::new(1.0, 0.5), steps: 6, ..Gradient::linear(Color::rgb(255, 120, 0), Color::rgb(60, 0, 90)) };
    let id = doc.new_id();
    let text = TextObj::artistic("HEAVY", CharFormat { size: 90.0, bold: true, ..Default::default() });
    let text = Object::new(id, ObjKind::Text(text), Affine::translate((20.0, 100.0)), style(Fill::Gradient(g.clone()), Outline::none()));
    let frame = rect_at(&mut doc, 40.0, 150.0, 120.0, 120.0, style(Fill::None, pen(Color::BLACK, 1.0)));
    let inside = rect_at(&mut doc, 20.0, 130.0, 100.0, 100.0, style(Fill::Gradient(g), Outline::none()));
    let id = doc.new_id();
    let clip = Object::new(id, ObjKind::PowerClip { frame: Box::new(frame), contents: vec![inside] }, Affine::IDENTITY, Style::default());
    doc.pages[0].layers[0].objects = vec![text, clip];
    assert_eq!(missing(&doc), 0);
    // CMX has squares only, where these fills are as wide as the text and off center in the clip: most of it is the same
    let (different, all, notes) = compare(&doc);
    assert!(different < all / 50, "{different} of {all} pixels");
    assert_eq!(notes, [NOTE_TEXT, NOTE_EFFECTS, NOTE_FOUNTAINS]);

    // a brush stroke becomes a plain outline; the shape it is on stays
    let brush = WidthProfile::Painterly { bristles: 12, jitter: 0.2, seed: 1, opts: Default::default() };
    let painted = rect_at(&mut doc, 50.0, 50.0, 200.0, 150.0, style(Fill::Solid(Color::rgb(0, 150, 60)), Outline { profile: Some(brush), ..pen(Color::rgb(200, 0, 0), 8.0) }));
    doc.pages[0].layers[0].objects = vec![painted];
    let (bytes, notes) = to_bytes(&doc, &CmxOptions::default()).unwrap();
    assert_eq!(notes, [NOTE_BRUSH]);
    let back = crate::corel::cmx::load_from_bytes(&bytes).unwrap();
    let o = &back.pages[0].layers[0].objects[0];
    assert_eq!((&o.style.fill, o.style.outline.color), (&Fill::Solid(Color::rgb(0, 150, 60)), Some(Color::rgb(200, 0, 0))));
}

#[test]
fn contours_over_each_other_stay_filled() {
    // a cross of two bars, filled by the nonzero rule: the even-odd rule leaves its middle empty
    let mut bp = Rect::new(20.0, 80.0, 180.0, 120.0).to_path(0.1);
    bp.extend(Rect::new(80.0, 20.0, 120.0, 180.0).to_path(0.1));
    for outline in [Outline::none(), pen(Color::BLACK, 3.0)] {
        let mut doc = Document::new(200.0, 200.0);
        let id = doc.new_id();
        let st = Style { even_odd: false, ..style(Fill::Solid(Color::rgb(0, 90, 200)), outline) };
        doc.pages[0].layers[0].objects.push(Object::new(id, ObjKind::Path(NodePath::from_bez(&bp)), Affine::IDENTITY, st));
        let (different, _, notes) = compare(&doc);
        assert!(different <= 4, "{different} pixels");
        assert!(notes.is_empty(), "{notes:?}");
    }
}

#[test]
fn a_merge_mode_is_said_to_be_left_out() {
    let mut doc = Document::new(200.0, 200.0);
    let mut o = rect_at(&mut doc, 10.0, 10.0, 50.0, 50.0, style(Fill::Solid(Color::BLACK), Outline::none()));
    o.style.merge = MergeMode::Multiply;
    doc.pages[0].layers[0].objects.push(o);
    assert_eq!(compare(&doc).2, [NOTE_TRANSPARENCY]);
}

/// Writes the sample drawing and a few more to `target/cmx/` for checking in CorelDRAW:
/// `cargo test -p vector-io write_samples_for_coreldraw -- --ignored`.
#[test]
#[ignore]
fn write_samples_for_coreldraw() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/cmx");
    std::fs::create_dir_all(&dir).unwrap();
    let notes = export(&sample(), &dir.join("sample.cmx"), &CmxOptions::default()).unwrap();
    println!("sample.cmx: {notes:?}");
    let notes = export(&fills_sample(), &dir.join("fills.cmx"), &CmxOptions::default()).unwrap();
    println!("fills.cmx: {notes:?}");
}

/// Every fountain fill kind, a three-color fill at an angle, a rotated star, a dashed open curve
/// with a thick round outline, a hidden layer and a transparent shape.
fn fills_sample() -> Document {
    use vector_core::style::GradientKind;
    let mut doc = Document::new(612.0, 792.0);
    let mut objs = vec![];
    let kinds = [GradientKind::Linear, GradientKind::Elliptical, GradientKind::Conical, GradientKind::Rectangular];
    for (i, k) in kinds.into_iter().enumerate() {
        let mut g = Gradient::linear(Color::rgb(255, 200, 0), Color::rgb(120, 0, 160));
        g.kind = k;
        if k != GradientKind::Linear {
            g.start = Point::new(0.5, 0.5);
            g.end = Point::new(1.0, 0.5);
        }
        let id = doc.new_id();
        objs.push(Object::new(id, ObjKind::Rect(RectShape { w: 120.0, h: 120.0, radii: [0.0; 4], corner: Default::default() }), Affine::translate((36.0 + i as f64 * 140.0, 36.0)), style(Fill::Gradient(g), pen(Color::BLACK, 0.5))));
    }
    let mut g = Gradient::linear(Color::rgb(255, 0, 0), Color::rgb(0, 0, 255));
    g.stops.insert(1, GradientStop::new(0.5, Color::rgb(0, 200, 0)));
    g.start = Point::new(0.0, 0.0);
    g.end = Point::new(1.0, 1.0);
    let id = doc.new_id();
    objs.push(Object::new(id, ObjKind::Ellipse(EllipseShape { w: 200.0, h: 120.0, kind: EllipseKind::Ellipse, start: 0.0, end: 0.0, clockwise: false }), Affine::translate((36.0, 200.0)), style(Fill::Gradient(g), Outline::none())));
    let id = doc.new_id();
    let star = vector_core::object::PolygonShape { w: 150.0, h: 150.0, sides: 5, kind: vector_core::object::PolygonKind::Star, sharpness: 50.0, nodes: Default::default() };
    objs.push(Object::new(id, ObjKind::Polygon(star), Affine::translate((400.0, 280.0)) * Affine::rotate(0.3) * Affine::translate((-75.0, -75.0)), style(Fill::Solid(Color::rgb(255, 128, 0)), pen(Color::rgb(80, 40, 0), 2.0))));
    let mut bp = BezPath::new();
    bp.move_to((36.0, 400.0));
    bp.curve_to((150.0, 340.0), (250.0, 460.0), (360.0, 400.0));
    let id = doc.new_id();
    objs.push(Object::new(id, ObjKind::Path(NodePath::from_bez(&bp)), Affine::IDENTITY, style(Fill::None, Outline { dash: vec![3.0, 1.0], cap: LineCap::Round, ..pen(Color::rgb(0, 100, 200), 6.0) })));
    let id = doc.new_id();
    let mut see_through = style(Fill::Solid(Color::rgb(0, 160, 80)), Outline::none());
    see_through.transparency = vector_core::style::Transparency::Uniform(0.5);
    objs.push(Object::new(id, ObjKind::Rect(RectShape { w: 100.0, h: 100.0, radii: [10.0; 4], corner: Default::default() }), Affine::translate((400.0, 450.0)), see_through));
    doc.pages[0].layers[0].objects = objs;
    let mut hidden = Layer::new(doc.new_id(), "Hidden");
    hidden.visible = false;
    let id = doc.new_id();
    hidden.objects.push(Object::new(id, ObjKind::Rect(RectShape { w: 50.0, h: 50.0, radii: [0.0; 4], corner: Default::default() }), Affine::translate((500.0, 600.0)), style(Fill::Solid(Color::BLACK), Outline::none())));
    doc.pages[0].layers.push(hidden);
    doc
}
