//! Text menu layout: tabs, columns, column breaks, hyphenation, bullets and numbering, drop caps and
//! linked frames.

use kurbo::Affine;
use vector_core::text::{self as vt, CharFormat, DropCap, ListFormat, TabAlign, TabStop, TextKind, TextObj};
use vector_core::{Document, ObjKind, Object, Style};

fn fmt(size: f64) -> CharFormat {
    CharFormat { size, ..Default::default() }
}

fn glyph_x(lay: &vt::TextLayout, ci: usize) -> f64 {
    lay.glyphs.iter().find(|g| g.char_index == ci).map(|g| g.origin.x).expect("glyph")
}

#[test]
fn tab_stops_place_text() {
    let mut t = TextObj::artistic("a\tb", fmt(12.0));
    t.tabs = Some(vec![TabStop { pos: 100.0, align: TabAlign::Left, leader: false }]);
    let lay = vt::layout(&t);
    assert!((glyph_x(&lay, 2) - 100.0).abs() < 0.5, "b at {}", glyph_x(&lay, 2));
    // right tab: the text ends at the stop
    t.tabs = Some(vec![TabStop { pos: 100.0, align: TabAlign::Right, leader: false }]);
    let lay = vt::layout(&t);
    let b = lay.glyphs.iter().find(|g| g.char_index == 2).unwrap();
    assert!((b.origin.x + b.advance - 100.0).abs() < 0.5);
    // default stops every half inch
    let stops = vt::tab_list(&TextObj::paragraph("", 144.0, 72.0, fmt(12.0)), 144.0);
    assert_eq!(stops.iter().map(|s| s.pos).collect::<Vec<_>>(), vec![36.0, 72.0, 108.0, 144.0]);
}

#[test]
fn columns_and_column_break() {
    let mut t = TextObj::paragraph("", 200.0, 100.0, fmt(12.0));
    t.columns = 2;
    t.column_gap = 20.0;
    assert_eq!(vt::column_boxes(&t, 200.0), vec![(0.0, 90.0), (110.0, 90.0)]);
    t.insert(0, &format!("one{}two", vt::COLUMN_BREAK));
    let lay = vt::layout(&t);
    let two = lay.glyphs.iter().find(|g| g.char_index == 4).unwrap();
    assert!(two.origin.x >= 110.0 - 0.01, "second column starts at 110");
    assert!(lay.lines.iter().any(|l| l.column == 1));
    // text past the last column does not show and is reported as overflow
    let mut long = TextObj::paragraph(&"word ".repeat(400), 100.0, 40.0, fmt(12.0));
    long.columns = 1;
    let lay = vt::layout(&long);
    assert!(lay.fit_end < long.char_count());
    assert!(lay.lines.iter().any(|l| l.hidden));
}

#[test]
fn hyphenation_breaks_long_words() {
    assert!(!vt::hyphenation_points("internationalization").is_empty());
    let mut t = TextObj::paragraph("a internationalization", 80.0, 200.0, fmt(12.0));
    let plain = vt::layout(&t);
    t.hyphenate = true;
    let hy = vt::layout(&t);
    assert!(hy.lines[0].end_char > plain.lines[0].end_char, "the word starts on the first line when hyphenated");
}

#[test]
fn bullets_numbers_and_drop_cap() {
    assert_eq!(vt::number_label(2, 4, 1), "iv");
    assert_eq!(vt::number_label(5, 28, 1), "AB");
    assert_eq!(vt::number_label(1, 3, 3), "1.1.3");
    assert_eq!(vt::number_label(14, 7, 1), "07");
    let mut t = TextObj::paragraph("first\nsecond", 300.0, 200.0, fmt(12.0));
    t.list = Some(ListFormat::default());
    let lay = vt::layout(&t);
    assert!(lay.carets[0].0 >= 18.0 - 0.01, "text after the bullet");
    assert!(lay.glyphs.iter().any(|g| g.char_index == 0 && g.origin.x < 1.0), "the bullet at the frame edge");
    assert!(lay.glyphs.len() > t.char_count() - 1, "bullets are drawn");
    let mut d = TextObj::paragraph(&"Drop cap paragraph text that runs over several lines of the frame. ".repeat(4), 200.0, 300.0, fmt(12.0));
    d.drop_cap = Some(DropCap { lines: 3, space: 0.0, hanging: false });
    let lay = vt::layout(&d);
    let first = lay.glyphs.iter().find(|g| g.char_index == 0).unwrap();
    assert!(first.size > 24.0, "the first letter is several lines tall");
    let second_line = &lay.lines[1];
    assert!(second_line.x0 > 0.0, "lines beside the drop cap are indented");
}

#[test]
fn linked_frames_flow() {
    let mut doc = Document::new(612.0, 792.0);
    let text = "Linked frames share one text that flows from one frame into the next. ".repeat(6);
    let (h, f) = (doc.new_id(), doc.new_id());
    let mut head = TextObj::paragraph(&text, 120.0, 40.0, fmt(12.0));
    head.link_next = Some(f);
    let mut follower = TextObj::paragraph("", 120.0, 400.0, fmt(12.0));
    follower.link_prev = Some(h);
    let layer = &mut doc.pages[0].layers[0];
    layer.objects.push(Object::new(h, ObjKind::Text(head.clone()), Affine::translate((10.0, 10.0)), Style::text_default()));
    layer.objects.push(Object::new(f, ObjKind::Text(follower), Affine::translate((200.0, 10.0)), Style::text_default()));
    doc.update_text_flow();
    let fit = vt::layout(&head).fit_end;
    assert!(fit > 0 && fit < head.char_count());
    let Some(ObjKind::Text(ft)) = doc.find(f).map(|o| &o.kind) else { panic!() };
    assert_eq!(ft.flow.start, fit);
    assert_eq!(ft.content, text.chars().skip(fit).collect::<String>());
    assert!(matches!(ft.kind, TextKind::Paragraph { height, .. } if height == 400.0), "the frame keeps its own size");
    // a dangling link is dropped
    doc.pages[0].layers[0].objects.retain(|o| o.id != h);
    doc.update_text_flow();
    let Some(ObjKind::Text(ft)) = doc.find(f).map(|o| &o.kind) else { panic!() };
    assert!(ft.link_prev.is_none());
}

#[test]
fn overline_sits_above_the_capitals() {
    let mut t = TextObj::artistic("Over", CharFormat { overline: true, ..fmt(20.0) });
    let lay = vt::layout(&t);
    assert_eq!(lay.decorations.len(), 4);
    let top = lay.glyphs.iter().map(|g| g.transform.transform_rect_bbox(kurbo::Shape::bounding_box(&*g.path)).y0).fold(f64::MAX, f64::min);
    for (r, _) in &lay.decorations {
        // above the tallest letter, by less than half the size
        assert!(r.y1 <= top + 0.5 && r.y0 > top - 10.0, "{r:?} over {top}");
    }
    t.format.overline = false;
    assert!(vt::layout(&t).decorations.is_empty());
}

/// Drawing, culling, the overlay and picking share the layouts of the texts (#174): a text that
/// changed in any way gets a new one, and the unchanged one its own.
#[test]
fn shared_layouts_follow_every_change() {
    use vector_core::text::{Flow, Hyphenation, Leader, ParaStyle, Span, TextAlign, TextOnPath};
    let square = |s: f64| vector_core::path::NodePath::from_bez(&kurbo::Shape::to_path(&kurbo::Rect::new(0.0, 0.0, s, s), 0.1));
    let base = TextObj::paragraph("Extraordinary words that wrap\nand\ta second paragraph, longer than its line", 110.0, 90.0, fmt(12.0));
    let changes: Vec<(&str, Box<dyn Fn(&mut TextObj)>)> = vec![
        ("a character", Box::new(|t| t.insert(3, "x"))),
        ("font", Box::new(|t| t.format.font = "Courier New".into())),
        ("size", Box::new(|t| t.format.size = 12.5)),
        ("bold", Box::new(|t| t.format.bold = true)),
        ("italic", Box::new(|t| t.format.italic = true)),
        ("underline", Box::new(|t| t.format.underline = true)),
        ("strikethrough", Box::new(|t| t.format.strike = true)),
        ("overline", Box::new(|t| t.format.overline = true)),
        ("color", Box::new(|t| t.format.color = Some(vector_core::Color::WHITE))),
        ("tracking", Box::new(|t| t.format.tracking = 20.0)),
        ("baseline shift", Box::new(|t| t.format.baseline_shift = 3.0)),
        ("capitals", Box::new(|t| t.format.caps = true)),
        ("language", Box::new(|t| t.format.lang = "de-DE".into())),
        ("font axes", Box::new(|t| t.format.variations = vec![("wght".into(), 650.0)])),
        ("some characters", Box::new(|t| t.spans = vec![Span { start: 2, end: 9, format: fmt(18.0) }])),
        ("frame width", Box::new(|t| t.kind = TextKind::Paragraph { width: 140.0, height: 90.0 })),
        ("frame height", Box::new(|t| t.kind = TextKind::Paragraph { width: 110.0, height: 30.0 })),
        ("artistic", Box::new(|t| t.kind = TextKind::Artistic)),
        ("alignment", Box::new(|t| t.align = TextAlign::Justify)),
        ("line spacing", Box::new(|t| t.line_spacing = 150.0)),
        ("paragraph spacing", Box::new(|t| t.para_spacing = 200.0)),
        ("word spacing", Box::new(|t| t.word_spacing = 180.0)),
        ("first line indent", Box::new(|t| t.first_indent = 9.0)),
        ("left indent", Box::new(|t| t.left_indent = 9.0)),
        ("right indent", Box::new(|t| t.right_indent = 30.0)),
        ("one paragraph", Box::new(|t| t.paragraphs = vec![ParaStyle { align: Some(TextAlign::Right), ..Default::default() }])),
        ("vertical", Box::new(|t| t.vertical = true)),
        ("columns", Box::new(|t| t.columns = 2)),
        ("column widths", Box::new(|t| (t.columns, t.column_widths) = (2, vec![(60.0, 10.0), (40.0, 0.0)]))),
        ("path", Box::new(move |t| t.on_path = Some(TextOnPath { path: square(90.0), offset: 0.0, distance: 0.0, flip: false }))),
        ("place on the path", Box::new(move |t| t.on_path = Some(TextOnPath { path: square(90.0), offset: 25.0, distance: 0.0, flip: false }))),
        ("another path", Box::new(move |t| t.on_path = Some(TextOnPath { path: square(120.0), offset: 25.0, distance: 0.0, flip: false }))),
        ("tabs", Box::new(|t| t.tabs = Some(vec![TabStop { pos: 50.0, align: TabAlign::Left, leader: true }]))),
        ("tab leader", Box::new(|t| (t.tabs, t.leader) = (Some(vec![TabStop { pos: 50.0, align: TabAlign::Left, leader: true }]), Leader { ch: '-', spacing: 0 }))),
        ("bullets", Box::new(|t| t.list = Some(ListFormat::default()))),
        ("drop cap", Box::new(|t| t.drop_cap = Some(DropCap::default()))),
        ("hyphens", Box::new(|t| (t.hyphenate, t.kind) = (true, TextKind::Paragraph { width: 60.0, height: 190.0 }))),
        ("hyphen settings", Box::new(|t| (t.hyphenate, t.kind, t.hyphenation) = (true, TextKind::Paragraph { width: 60.0, height: 190.0 }, Hyphenation { min_word: 30, ..Default::default() }))),
        ("linked frame", Box::new(|t| t.flow = Flow { start: 8, mid_para: true, para_index: 0 })),
        ("baseline grid", Box::new(|t| (t.align_grid, t.grid) = (true, Some((17.0, 4.0))))),
        ("frame shape", Box::new(move |t| t.frame_shape = Some(square(75.0)))),
        ("wrap around an object", Box::new(|t| t.wrap_obstacles = vec![(0, vec![(0.0, 0.0).into(), (40.0, 0.0).into(), (40.0, 40.0).into(), (0.0, 40.0).into()])])),
    ];
    let fresh = |t: &TextObj| format!("{:?}", vt::layout_with(&mut vt::fonts().lock(), t));
    let first = fresh(&base);
    // twice, so that each one meets the layouts of the others
    for (what, change) in changes.iter().chain(&changes) {
        let mut t = base.clone();
        change(&mut t);
        assert_ne!(t, base, "{what}");
        assert_eq!(format!("{:?}", vt::layout_shared(&t)), fresh(&t), "{what}");
        assert_eq!(format!("{:?}", vt::layout_shared(&base)), first, "before {what}");
    }
}

/// A drawing with many texts keeps the layouts of all of them: with room for 400, one more made
/// every frame lay out all of them again.
#[test]
fn many_texts_keep_their_layouts() {
    let texts: Vec<TextObj> = (0..2000).map(|i| TextObj::artistic(&format!("Label {i}"), fmt(9.0))).collect();
    let first: Vec<_> = texts.iter().map(vt::layout_shared).collect();
    for (t, l) in texts.iter().zip(&first) {
        assert!(std::sync::Arc::ptr_eq(l, &vt::layout_shared(t)), "{} is laid out again", t.content);
    }
}
