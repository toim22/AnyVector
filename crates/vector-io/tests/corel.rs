//! Drawings saved by CorelDRAW open as AnyVector documents.
//!
//! The fixtures were drawn in CorelDRAW 2026 through its automation interface and saved in
//! several file versions; the expected positions are the ones CorelDRAW reported for them.
//! `shapes-*` holds the basic shapes on two pages of different sizes, `mixed-*` bitmaps,
//! formatted text, fountain fills, a PowerClip and layers in every state. `effects-*` holds a
//! drop shadow, a blend, two contours, an envelope, an extrusion and lines with arrowheads;
//! `extrude-x5` the six kinds of extrusion. `fills-*` holds two-color patterns, a texture and
//! seven PostScript fills. `text-*` holds text fitted to an ellipse and to a curve and paragraph
//! frames with paragraphs of their own alignment and indents, a centered heading and two
//! columns; `textpath-*` text at each place on a curve and on each side of an ellipse;
//! `decorations-x5` underlined, struck and overlined text. `vector-pattern-*` fills a rectangle
//! with a full-color pattern drawn from simple shapes, saved as X5, 2026 and CMX (CorelDRAW 2026's
//! CMX 6 export). The 2026 files had their embedded
//! fonts and previews taken out.

use std::path::PathBuf;
use vector_core::color::Color;
use vector_core::document::Document;
use vector_core::object::{ObjKind, Object};
use vector_core::style::{ArrowHead, Fill, GradientKind, LineCap, LineJoin, Transparency};
use vector_core::text::{TextAlign, TextObj};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corel").join(name)
}

fn open(name: &str) -> Document {
    vector_io::open(&fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn find<'a>(doc: &'a Document, page: usize, name: &str) -> &'a Object {
    let mut found = None;
    for o in doc.pages[page].all_objects() {
        o.walk(&mut |x| {
            if x.name == name && found.is_none() {
                found = Some(x);
            }
        });
    }
    found.unwrap_or_else(|| panic!("no object named {name}"))
}

/// Left, bottom, width and height in millimetres from the page's lower-left corner.
fn mm(doc: &Document, page: usize, o: &Object) -> [f64; 4] {
    let b = doc.bounds_of(o);
    let k = 25.4 / 72.0;
    [b.x0 * k, (doc.pages[page].height - b.y1) * k, b.width() * k, b.height() * k]
}

fn close(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 0.05)
}

#[track_caller]
fn at(doc: &Document, page: usize, name: &str, expect: [f64; 4]) {
    let got = mm(doc, page, find(doc, page, name));
    assert!(close(got, expect), "{name}: {got:.3?}, expected {expect:.3?}");
}

const SHAPES: [&str; 4] = ["shapes-x5-riff.cdr", "shapes-x5.cdr", "shapes-x7.cdr", "shapes-2026.cdr"];

#[test]
fn shapes_land_where_coreldraw_put_them() {
    for name in SHAPES {
        let doc = open(name);
        assert_eq!(doc.pages.len(), 2, "{name}");
        let p = &doc.pages[0];
        assert!((p.width - 210.0 / 25.4 * 72.0).abs() < 0.01 && (p.height - 297.0 / 25.4 * 72.0).abs() < 0.01, "{name}");
        let p2 = &doc.pages[1];
        assert!((p2.width - 297.0 / 25.4 * 72.0).abs() < 0.01 && (p2.height - 210.0 / 25.4 * 72.0).abs() < 0.01, "{name}");
        // layers bottom first, like CorelDRAW's Objects docker read upwards
        let layers: Vec<&str> = p.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(layers, ["Base", "Top"], "{name}");
        at(&doc, 0, "rect-rgb", [20.0, 240.0, 60.0, 40.0]);
        at(&doc, 0, "rect-round-cmyk", [100.0, 240.0, 80.0, 40.0]);
        at(&doc, 0, "ellipse", [20.0, 190.0, 60.0, 40.0]);
        at(&doc, 0, "pie", [100.0, 190.0, 55.98, 40.0]);
        at(&doc, 0, "curve-closed", [20.0, 120.0, 60.0, 38.66]);
        at(&doc, 0, "line", [100.0, 120.0, 80.0, 30.0]);
        at(&doc, 0, "polygon", [100.98, 143.82, 38.04, 36.18]);
        at(&doc, 0, "rect-rotated", [15.85, 59.51, 58.30, 50.98]);
        at(&doc, 0, "group", [20.0, 10.0, 45.0, 20.0]);
        at(&doc, 0, "rect-transparent-layer2", [150.0, 10.0, 50.0, 30.0]);
        at(&doc, 1, "page2-rect", [30.0, 30.0, 230.0, 150.0]);
        // drawing order: the first object drawn is at the bottom
        let base: Vec<&str> = p.layers[0].objects.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(base.first(), Some(&"rect-rgb"), "{name}");
        assert_eq!(base.last(), Some(&"group"), "{name}");
    }
}

/// CorelDRAW keeps the corners from the upper right one clockwise. (The macro that made this rectangle asked
/// for 2, 6, 10 and 14 percent from the upper left one on, but its corners go into the file upside down.)
#[test]
fn unequal_corners_are_where_coreldraw_draws_them() {
    for name in ["mixed-x5.cdr", "mixed-2026.cdr"] {
        let doc = open(name);
        let ObjKind::Rect(r) = &find(&doc, 0, "corners").kind else { panic!("{name}") };
        let tenths_of_mm = r.radii.map(|r| (r / 72.0 * 254.0).round());
        assert_eq!(tenths_of_mm, [21.0, 15.0, 9.0, 3.0], "{name}");
    }
}

#[test]
fn shapes_keep_their_kind_and_look() {
    for name in SHAPES {
        let doc = open(name);
        let r = find(&doc, 0, "rect-rgb");
        assert!(matches!(r.kind, ObjKind::Rect(_)), "{name}");
        assert_eq!(r.style.fill, Fill::Solid(Color::rgb(32, 80, 220)), "{name}");
        assert_eq!(r.style.outline.color, Some(Color::rgb(200, 0, 0)), "{name}");
        assert!((r.style.outline.width - 1.0 / 25.4 * 72.0).abs() < 0.01, "{name}");
        // CMYK red as CorelDRAW shows it, and no outline
        let c = find(&doc, 0, "rect-round-cmyk");
        assert_eq!(c.style.fill, Fill::Solid(Color::rgb(237, 50, 55).with_cmyk([0.0, 100.0, 100.0, 0.0])), "{name}");
        assert_eq!(c.style.outline.color, None, "{name}");
        match &c.kind {
            ObjKind::Rect(s) => assert!(s.radii.iter().all(|r| *r > 0.5), "{name}: {:?}", s.radii),
            k => panic!("{name}: {}", k.type_name()),
        }
        match &find(&doc, 0, "pie").kind {
            ObjKind::Ellipse(e) => {
                assert_eq!(e.kind, vector_core::object::EllipseKind::Pie, "{name}");
                assert!((e.start - 30.0).abs() < 0.01 && (e.end - 270.0).abs() < 0.01, "{name}: {} {}", e.start, e.end);
            }
            k => panic!("{name}: {}", k.type_name()),
        }
        // a rotated rectangle stays a rectangle
        assert!(matches!(find(&doc, 0, "rect-rotated").kind, ObjKind::Rect(_)), "{name}");
        match &find(&doc, 0, "group").kind {
            ObjKind::Group(kids) => assert_eq!(kids.len(), 2, "{name}"),
            k => panic!("{name}: {}", k.type_name()),
        }
        assert_eq!(find(&doc, 0, "rect-transparent-layer2").style.transparency, Transparency::Uniform(50.0), "{name}");
        match &find(&doc, 0, "paragraph").kind {
            ObjKind::Text(t) => {
                assert_eq!(t.content, "Paragraph text in a frame.\nSecond line.", "{name}");
                assert_eq!(t.format.font, "Arial", "{name}");
                assert!((t.format.size - 12.0).abs() < 0.01, "{name}: {}", t.format.size);
            }
            k => panic!("{name}: {}", k.type_name()),
        }
    }
    // from X7 on the fountain fill and the artistic text are stored as such
    for name in ["shapes-x7.cdr", "shapes-2026.cdr"] {
        let doc = open(name);
        match &find(&doc, 0, "gradient").style.fill {
            Fill::Gradient(g) => {
                assert_eq!(g.kind, GradientKind::Linear);
                assert_eq!(g.stops.first().map(|s| s.color), Some(Color::rgb(255, 0, 0)));
                assert_eq!(g.stops.last().map(|s| s.color), Some(Color::rgb(0, 0, 255)));
                assert!(g.start.x < 0.01 && g.end.x > 0.99, "{:?} {:?}", g.start, g.end);
            }
            f => panic!("{name}: {}", f.type_name()),
        }
        match &find(&doc, 0, "artistic").kind {
            ObjKind::Text(t) => {
                assert_eq!(t.content, "Hello AnyVector");
                assert!((t.format.size - 24.0).abs() < 0.01);
            }
            k => panic!("{name}: {}", k.type_name()),
        }
    }
}

#[test]
fn mixed_drawing_text_bitmaps_and_layers() {
    for name in ["mixed-x5.cdr", "mixed-2026.cdr"] {
        let doc = open(name);
        let p = &doc.pages[0];
        let layers: Vec<(&str, u8, bool, bool, bool)> = p.layers.iter().map(|l| (l.name.as_str(), l.master, l.visible, l.printable, l.locked)).collect();
        assert_eq!(
            layers,
            [("MasterArt", 1, true, true, false), ("Art", 0, true, true, false), ("Hidden", 0, false, true, false), ("NoPrint", 0, true, false, false), ("Locked", 0, true, true, true)],
            "{name}"
        );
        // formatted runs: "Bold " bold, "Italic " italic, "Normal" red, all Times New Roman 18 pt
        match &find(&doc, 0, "mixed").kind {
            ObjKind::Text(t) => {
                assert_eq!(t.content, "Bold Italic Normal", "{name}");
                let look = |i: usize| t.format_at(i).clone();
                assert_eq!(look(0).font, "Times New Roman", "{name}");
                assert!((look(0).size - 18.0).abs() < 0.01, "{name}");
                assert!(look(0).bold && !look(0).italic, "{name}");
                assert!(!look(6).bold && look(6).italic, "{name}");
                assert!(!look(14).bold && !look(14).italic, "{name}");
                assert_eq!(look(14).color, Some(Color::rgb(220, 0, 0)), "{name}");
            }
            k => panic!("{name}: {}", k.type_name()),
        }
        match &find(&doc, 0, "two-lines").kind {
            ObjKind::Text(t) => assert_eq!(t.content, "Linha um\nLinha dois a\u{e7}\u{e3}o", "{name}"),
            k => panic!("{name}: {}", k.type_name()),
        }
        match &find(&doc, 0, "para-center").kind {
            ObjKind::Text(t) => {
                assert_eq!(t.align, TextAlign::Center, "{name}");
                assert!((t.format.size - 10.0).abs() < 0.01, "{name}");
            }
            k => panic!("{name}: {}", k.type_name()),
        }
        assert_eq!(find(&doc, 0, "text-rot").style.fill, Fill::Solid(Color::rgb(0, 0, 200)), "{name}");
        // bitmaps: size on the page, pixels, and the transparency mask of the PNG with alpha
        at(&doc, 0, "rgb.png", [15.0, 275.89, 21.17, 14.11]);
        match &find(&doc, 0, "rgb.png").kind {
            ObjKind::Image(i) => {
                let img = &doc.images[&i.image];
                assert_eq!((img.width, img.height), (60, 40), "{name}");
                // top-left pixel of the test image is yellow
                assert_eq!(&img.rgba[0..4], &[255, 255, 0, 255], "{name}");
            }
            k => panic!("{name}: {}", k.type_name()),
        }
        match &find(&doc, 0, "alpha.png").kind {
            ObjKind::Image(i) => {
                let img = &doc.images[&i.image];
                let px = |x: usize, y: usize| &img.rgba[(y * 40 + x) * 4..(y * 40 + x) * 4 + 4];
                assert_eq!(px(0, 0)[3], 0, "{name}");
                assert_eq!(px(20, 20), &[255, 100, 0, 255], "{name}");
            }
            k => panic!("{name}: {}", k.type_name()),
        }
        match &find(&doc, 0, "gray.png").kind {
            ObjKind::Image(i) => assert_eq!(&doc.images[&i.image].rgba[4..8], &[6, 6, 6, 255], "{name}"),
            k => panic!("{name}: {}", k.type_name()),
        }
        // the PowerClip keeps its frame and its contents
        match &find(&doc, 0, "clip-frame").kind {
            ObjKind::PowerClip { frame, contents } => {
                assert!(matches!(frame.kind, ObjKind::Ellipse(_)), "{name}");
                assert_eq!(contents.len(), 1, "{name}");
                assert_eq!(contents[0].name, "clip-content", "{name}");
            }
            k => panic!("{name}: {}", k.type_name()),
        }
        // a combined curve keeps its hole; line caps, corners and dashes come through
        match &find(&doc, 0, "donut").kind {
            ObjKind::Path(np) => assert_eq!(np.subpaths.len(), 2, "{name}"),
            k => panic!("{name}: {}", k.type_name()),
        }
        let z = find(&doc, 0, "zigzag-round");
        assert_eq!((z.style.outline.cap, z.style.outline.join), (LineCap::Round, LineJoin::Round), "{name}");
        assert!(!find(&doc, 0, "dashed").style.outline.dash.is_empty(), "{name}");
        assert_eq!(find(&doc, 0, "transp30").style.transparency, Transparency::Uniform(30.0), "{name}");
        at(&doc, 0, "stretched", [90.0, 235.0, 60.0, 15.0]);
        at(&doc, 0, "on-master", [165.0, 15.0, 20.0, 20.0]);
    }
    // from X7 on fountain fills are stored as such (older versions get them as bitmaps)
    let doc = open("mixed-2026.cdr");
    for (name, kind, stops) in [("linear45", GradientKind::Linear, 2), ("radial", GradientKind::Elliptical, 2), ("conical", GradientKind::Conical, 2), ("three-stop", GradientKind::Linear, 3)] {
        match &find(&doc, 0, name).style.fill {
            Fill::Gradient(g) => {
                assert_eq!(g.kind, kind, "{name}");
                assert_eq!(g.stops.len(), stops, "{name}");
                // where CorelDRAW 2026 puts them: inside the object's box, which is 1 long
                let (r, line) = (std::f64::consts::FRAC_1_SQRT_2 / 2.0, [g.start.x, g.start.y, g.end.x, g.end.y]);
                let want = match name {
                    "linear45" => [0.5 - r, 0.5 + r, 0.5 + r, 0.5 - r],
                    "three-stop" => [0.5, 1.0, 0.5, 0.0],
                    "conical" => [0.5, 0.5, 0.0, 0.5],
                    _ => [0.5, 0.5, 1.0, 0.5],
                };
                assert!(line.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-3), "{name}: {line:?}");
                assert!(g.side.is_none() && g.stops.iter().all(|s| s.mid == 0.5 && s.color.a == 255), "{name}: {g:?}");
            }
            f => panic!("{name}: {}", f.type_name()),
        }
    }
}

#[test]
fn a_coreldraw_file_is_not_saved_over() {
    // opened drawings that CorelDRAW saved must go through Save As
    assert!(!vector_io::is_drawing(&fixture("shapes-x5.cdr")));
    assert!(!vector_io::is_drawing(&fixture("shapes-x5-riff.cdr")));
    assert!(!vector_io::is_drawing(&fixture("shapes-2026.cdr")));
    let dir = std::env::temp_dir().join(format!("anyvector-corel-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let own = dir.join("own.cdr");
    vector_io::cdr::save(&open("shapes-x5.cdr"), &own, &Default::default()).unwrap();
    assert!(vector_io::is_drawing(&own));
    // what was imported survives AnyVector's own format
    let back = vector_io::open(&own).unwrap();
    assert_eq!(back.pages.len(), 2);
    at(&back, 0, "polygon", [100.98, 143.82, 38.04, 36.18]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_file_is_told_apart_without_reading_all_of_it() {
    use vector_io::cdr::{detect, detect_file, CdrKind};
    for f in std::fs::read_dir(fixture("")).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e != "md")) {
        assert_eq!(detect_file(&f), Some(CdrKind::CorelDraw), "{}", f.display());
    }
    let dir = std::env::temp_dir().join(format!("anyvector-corel-kinds-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let own = dir.join("own.cdr");
    vector_io::cdr::save(&Document::new(100.0, 100.0), &own, &Default::default()).unwrap();
    assert_eq!(detect_file(&own), Some(CdrKind::AnyVector));
    for bytes in [&b""[..], b"WL", b"PK", b"RIFF"] {
        std::fs::write(&own, bytes).unwrap();
        assert_eq!(detect_file(&own), Some(detect(bytes)), "{bytes:?}");
    }
    assert_eq!(detect_file(&dir.join("none.cdr")), None);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn damaged_files_fail_cleanly() {
    let bytes = std::fs::read(fixture("shapes-x5-riff.cdr")).unwrap();
    // every truncation either opens or reports an error; none may panic
    for cut in (0..bytes.len()).step_by(bytes.len() / 60) {
        let _ = vector_io::corel::load_from_bytes(&bytes[..cut]);
    }
    // flipped bytes all over the file
    let mut seed = 0x2545_f491u32;
    for _ in 0..40 {
        let mut b = bytes.clone();
        for _ in 0..24 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let i = seed as usize % b.len();
            b[i] = (seed >> 8) as u8;
        }
        let _ = vector_io::corel::load_from_bytes(&b);
    }
    let zipped = std::fs::read(fixture("shapes-2026.cdr")).unwrap();
    for cut in (0..zipped.len()).step_by(zipped.len() / 40) {
        let _ = vector_io::corel::load_from_bytes(&zipped[..cut]);
    }
}

/// Older versions read the same records with other layouts (16-bit numbers before 6, no
/// property lists before X3, ...). Every one of those readers must cope with whatever bytes
/// it is handed, so the X5 drawing is read again as if each older version had written it.
#[test]
fn older_layouts_never_panic() {
    let bytes = std::fs::read(fixture("shapes-x5-riff.cdr")).unwrap();
    let at = bytes.windows(4).position(|w| w == b"vrsn").expect("version chunk") + 8;
    let mut seed = 0x9e37_79b9u32;
    for (i, ver) in [300u16, 400, 500, 600, 700, 800, 900, 1000, 1100, 1200, 1300, 1400].into_iter().enumerate() {
        let mut b = bytes.clone();
        b[at..at + 2].copy_from_slice(&ver.to_le_bytes());
        // the form type names the version too: CDR3..CDR9, then CDRA (10), CDRB, ...
        b[11] = if ver < 1000 { b'0' + (ver / 100) as u8 } else { b'A' + (ver / 100 - 10) as u8 };
        assert_eq!(vector_io::corel::version(&b).ok(), Some(ver as u32), "{ver}");
        let _ = vector_io::corel::load_from_bytes(&b);
        for _ in 0..8 {
            let mut d = b.clone();
            for _ in 0..16 {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let j = 12 + seed as usize % (d.len() - 12);
                d[j] = (seed >> 8) as u8 ^ i as u8;
            }
            let _ = vector_io::corel::load_from_bytes(&d);
        }
    }
}

fn blends(doc: &Document) -> Vec<&vector_core::object::BlendObj> {
    let mut out = vec![];
    for o in doc.pages[0].all_objects() {
        o.walk(&mut |x| {
            if let ObjKind::Blend(b) = &x.kind {
                out.push(b);
            }
        });
    }
    out
}

#[test]
fn effects_come_in_live() {
    for name in ["effects-x5.cdr", "effects-2026.cdr"] {
        let doc = open(name);
        // the blend: its two ends and the steps between, made again by AnyVector
        let b = blends(&doc);
        assert_eq!(b.len(), 1, "{name}");
        assert_eq!(b[0].steps, 6, "{name}");
        // the extrusion: toward its vanishing point, 20 % deep
        let e = find(&doc, 0, "extrude").effects.extrude.as_ref().unwrap_or_else(|| panic!("{name}: no extrusion"));
        assert_eq!((e.kind, e.color_mode), (0, 2), "{name}");
        assert!((e.scale.unwrap() - 0.8).abs() < 1e-6, "{name}");
        assert_eq!(e.color, Color::rgb(0, 150, 220), "{name}");
        // lines keep their arrowheads, as shapes of the document
        let o = &find(&doc, 0, "arrow0").style.outline;
        assert!(matches!(o.start_arrow, Some(ArrowHead::Custom(_))) && matches!(o.end_arrow, Some(ArrowHead::Custom(_))), "{name}: {:?} {:?}", o.start_arrow, o.end_arrow);
        // the envelope bends the rectangle into curves, inside the same box
        let env = find(&doc, 0, "envelope");
        assert!(!matches!(env.kind, ObjKind::Rect(_)), "{name}");
    }
    // CorelDRAW 2026 keeps the shadow as a live effect (X5 stores a picture of it)
    let doc = open("effects-2026.cdr");
    let s = find(&doc, 0, "shadow").effects.drop_shadow.as_ref().expect("no shadow");
    assert!((s.opacity - 60.0).abs() < 0.5, "{}", s.opacity);
    let k = 25.4 / 72.0;
    assert!((s.offset.x * k - 3.0).abs() < 0.01 && (s.offset.y * k - 3.0).abs() < 0.01, "{:?}", s.offset);
    assert_eq!(s.color, Color::rgb(0, 0, 80));
}

#[test]
fn every_kind_of_extrusion() {
    let doc = open("extrude-x5.cdr");
    let mut got = vec![];
    for i in 0..6 {
        let e = find(&doc, 0, &format!("ex{i}")).effects.extrude.clone().expect("no extrusion");
        got.push((e.kind, (e.scale.unwrap() * 100.0).round() as i32));
    }
    // small back, small front, big back (saved as small front), big front (saved as small
    // back), back parallel, front parallel
    assert_eq!(got, [(0, 80), (1, 80), (1, 80), (0, 80), (4, 100), (5, 100)]);
}

/// The pattern's tile image: its colors, from most to least used.
fn tile_colors(doc: &Document, o: &Object) -> Vec<Color> {
    let Fill::Pattern(p) = &o.style.fill else { panic!("{}: not a pattern: {:?}", o.name, o.style.fill) };
    let img = &doc.images[&p.image.expect("no tile image")];
    let mut n: std::collections::HashMap<[u8; 3], usize> = Default::default();
    for px in img.rgba.chunks_exact(4) {
        *n.entry([px[0], px[1], px[2]]).or_default() += 1;
    }
    let mut v: Vec<_> = n.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.into_iter().map(|(c, _)| Color::rgb(c[0], c[1], c[2])).collect()
}

/// `texture-cdr12.cdr` comes from libcdr's test files (see `fixtures/corel/NOTICE.md`): a
/// square with a "Surfaces" texture in blue and white, 2 inches a tile, as CorelDRAW 12 saves it.
#[test]
fn a_coreldraw_12_texture_fill_is_drawn_in_its_colors() {
    let bytes = std::fs::read(fixture("texture-cdr12.cdr")).unwrap();
    let (doc, report) = vector_io::corel::load_with_report(&bytes).unwrap();
    let o = doc.pages[0].all_objects().next().expect("the square");
    let Fill::Pattern(p) = &o.style.fill else { panic!("not a texture: {:?}", o.style.fill) };
    // the tile repeats at the record's size, 2 inches
    assert!((p.tile - 144.0).abs() < 0.5, "tile {} pt", p.tile);
    // blue and white, not grey
    let img = &doc.images[&p.image.expect("no tile image")];
    let blue = img.rgba.chunks_exact(4).filter(|px| px[2] as i32 - px[0] as i32 > 40).count();
    assert!(blue > img.rgba.len() / 4 / 10, "the tile has little blue: {blue}");
    assert!(tile_colors(&doc, o).len() > 50);
    // the style is in CorelDRAW's library, so there is nothing to tell
    assert!(report.notes.is_empty(), "{:?}", report.notes);
}

/// `postscript-cdr12.cdr` comes from libcdr's test files too: a square with the PostScript fill
/// "Archimedes" (frequency 8, lines 5 thousandths of an inch, black on white), as CorelDRAW 12
/// saves it. CorelDRAW draws a lattice of triangles and squares a quarter of an inch apart.
#[test]
fn a_coreldraw_12_postscript_fill_is_drawn() {
    let bytes = std::fs::read(fixture("postscript-cdr12.cdr")).unwrap();
    let (doc, _) = vector_io::corel::load_with_report(&bytes).unwrap();
    let o = doc.pages[0].all_objects().next().expect("the square");
    let Fill::Pattern(p) = &o.style.fill else { panic!("not drawn: {:?}", o.style.fill) };
    // it keeps what it was drawn from
    assert!(matches!(p.source, Some(vector_core::style::PatternSource::PostScript { .. })), "{:?}", p.source);
    // one picture over the square's box
    let bounds = kurbo::Shape::bounding_box(&o.world_path());
    assert!((p.tile - bounds.width()).abs() < 1.0, "tile {} pt for a box {} wide", p.tile, bounds.width());
    let img = &doc.images[&p.image.expect("no picture")];
    let (w, h) = (img.width as usize, img.height as usize);
    // white with black lines: as dark on average as CorelDRAW's (199 of 255 at 150 dpi)
    let gray = |x: usize, y: usize| img.rgba[(y * w + x) * 4] as f64;
    let mean = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| gray(x, y)).sum::<f64>() / (w * h) as f64;
    assert!((mean - 199.0).abs() < 25.0, "mean gray {mean}");
    // the lattice repeats every quarter inch (2000 / 8 thousandths): a row of pixels matches
    // itself shifted by that much
    let period = (0.25 * 72.0 / p.tile * w as f64).round() as usize;
    let y = h / 2;
    let diff = |shift: usize| (0..w - shift).map(|x| (gray(x, y) - gray(x + shift, y)).abs()).sum::<f64>() / (w - shift) as f64;
    assert!(diff(period) < diff(period / 2) / 2.0, "no quarter inch period: {} against {}", diff(period), diff(period / 2));
}

#[test]
fn pattern_texture_and_postscript_fills() {
    for name in ["fills-x5.cdr", "fills-2026.cdr"] {
        let doc = open(name);
        // two-color patterns: the pattern's bits in its two colors, background most
        let c = tile_colors(&doc, find(&doc, 0, "two0"));
        assert_eq!(c[..2], [Color::rgb(255, 230, 120), Color::rgb(200, 0, 0)], "{name}");
        let c = tile_colors(&doc, find(&doc, 0, "two1"));
        assert_eq!(c[..2], [Color::rgb(255, 255, 255), Color::rgb(0, 0, 160)], "{name}");
        // a texture: the bitmap CorelDRAW rendered for it
        assert!(tile_colors(&doc, find(&doc, 0, "texture")).len() > 100, "{name}");
        // regular PostScript fills are drawn again as a tile of dark lines on white (thin lines show gray)
        for ps in ["ps-Bricks", "ps-Hatching", "ps-Crosshatching"] {
            let c = tile_colors(&doc, find(&doc, 0, ps));
            assert_eq!(c[0], Color::WHITE, "{name} {ps}");
            assert!(c.iter().any(|c| c.r < 160 && c.g < 160 && c.b < 160), "{name} {ps}");
        }
        let Fill::Pattern(h) = &find(&doc, 0, "ps-Hatching").style.fill else { unreachable!() };
        assert_eq!(h.angle, -45.0, "{name}");
        // the others are drawn over the object's box: one picture the size of the box, blades
        // of grass on white
        let grass = find(&doc, 0, "ps-Grass");
        let c = tile_colors(&doc, grass);
        assert_eq!(c[0], Color::WHITE, "{name}");
        assert!(c.iter().any(|c| c.r < 100 && c.g < 100 && c.b < 100), "{name}");
        let Fill::Pattern(g) = &grass.style.fill else { unreachable!() };
        let bounds = kurbo::Shape::bounding_box(&grass.world_path());
        assert!((g.tile - bounds.width()).abs() < 1.0, "{name}: tile {} for a box {} wide", g.tile, bounds.width());
    }
}

fn text<'a>(doc: &'a Document, name: &str) -> &'a TextObj {
    match &find(doc, 0, name).kind {
        ObjKind::Text(t) => t,
        _ => panic!("{name} is not text"),
    }
}

/// Where text fitted to a path starts, as a share of the path's length.
fn path_start(t: &TextObj) -> f64 {
    let tp = t.on_path.as_ref().expect("on a path");
    tp.offset / vector_core::path::bez_length(&tp.path.to_bez())
}

#[test]
fn text_fitted_to_a_path() {
    for name in ["text-x5.cdr", "text-2026.cdr"] {
        let doc = open(name);
        // on a curve: 10 mm from its start and 3 mm away from it
        let wave = text(&doc, "on-wave");
        let tp = wave.on_path.as_ref().unwrap_or_else(|| panic!("{name}: not on the wave"));
        assert!((tp.distance - 3.0 * 72.0 / 25.4).abs() < 0.01, "{name} {}", tp.distance);
        assert!((path_start(wave) - 0.0871).abs() < 1e-3, "{name}");
        assert!(!tp.flip, "{name}");
        // on an ellipse: centered on its top, going clockwise from its bottom
        let circle = text(&doc, "on-circle");
        let tp = circle.on_path.as_ref().unwrap_or_else(|| panic!("{name}: not on the circle"));
        assert_eq!(circle.align, TextAlign::Center, "{name}");
        let bp = tp.path.to_bez();
        let b = kurbo::Shape::bounding_box(&bp);
        let start = bp.elements()[0].end_point().unwrap();
        assert!((start.y - b.y1).abs() < 0.5 && (start.x - b.center().x).abs() < 0.5, "{name} {start:?} {b:?}");
        assert!((tp.offset - vector_core::path::bez_length(&bp) / 2.0).abs() < 0.01, "{name}");
    }
    for name in ["textpath-x5.cdr", "textpath-2026.cdr"] {
        let doc = open(name);
        // left, right and centered on a curve
        for (n, start) in [("place0", 0.0), ("place1", 0.8336), ("place2", 0.4168)] {
            assert!((path_start(text(&doc, n)) - start).abs() < 1e-3, "{name} {n}");
        }
        // each side of an ellipse: the path starts across from it
        for (n, side) in [("q1", "right"), ("q2", "top"), ("q3", "bottom")] {
            let tp = text(&doc, n).on_path.as_ref().unwrap();
            let bp = tp.path.to_bez();
            let b = kurbo::Shape::bounding_box(&bp);
            let s = bp.elements()[0].end_point().unwrap();
            let across = match side {
                "right" => (s.x - b.x0).abs(),
                "top" => (s.y - b.y1).abs(),
                _ => (s.y - b.y0).abs(),
            };
            assert!(across < 0.5, "{name} {n} {s:?} {b:?}");
        }
    }
    // the other side of a path, in the version that keeps the setting
    assert!(text(&open("textpath-2026.cdr"), "flip").on_path.as_ref().unwrap().flip);
}

#[test]
fn paragraph_frames_keep_their_layout() {
    let doc = open("text-2026.cdr");
    // each paragraph keeps its own alignment, and the first line its indent
    let t = text(&doc, "para-frame");
    assert_eq!(t.align, TextAlign::Left);
    assert!((t.first_indent - 6.0 * 72.0 / 25.4).abs() < 0.01, "{}", t.first_indent);
    let aligns: Vec<_> = t.paragraphs.iter().map(|p| p.align).collect();
    assert_eq!(aligns, [None, Some(TextAlign::Justify), Some(TextAlign::Right)]);
    // a paragraph without an alignment of its own is left aligned, under a centered heading
    let t = text(&doc, "para-center");
    assert_eq!(t.align, TextAlign::Center);
    assert_eq!(t.paragraphs.get(1).and_then(|p| p.align), Some(TextAlign::Left));
    // two equal columns over the frame's width, with a gutter an eighth of a column
    let t = text(&doc, "para-columns");
    assert_eq!(t.columns, 2);
    let vector_core::text::TextKind::Paragraph { width, .. } = t.kind else { panic!("not a frame") };
    let column = (width - t.column_gap) / 2.0;
    assert!((t.column_gap / column - 0.125).abs() < 1e-3, "{} {column}", t.column_gap);
}

/// Columns of paragraph frames saved by CorelDRAW X5, which keeps them in the text stream.
#[test]
fn x5_paragraph_columns() {
    let doc = open("columns-x5.cdr");
    let mm = |v: f64| v * 72.0 / 25.4;
    assert_eq!(text(&doc, "one").columns, 1);
    // two equal columns 85 mm wide, 10 mm apart
    let t = text(&doc, "two");
    assert_eq!(t.columns, 2);
    assert!((t.column_gap - mm(10.0)).abs() < 0.05, "{}", t.column_gap);
    // three of their own widths: 40, 80 and 40 mm, gutters of 5 and 15 mm
    let t = text(&doc, "three");
    assert_eq!(t.columns, 3);
    let want = [(40.0, 5.0), (80.0, 15.0), (40.0, 0.0)];
    assert_eq!(t.column_widths.len(), 3);
    for ((w, g), (ww, wg)) in t.column_widths.iter().zip(want) {
        assert!((w - mm(ww)).abs() < 0.05 && (g - mm(wg)).abs() < 0.05, "{:?}", t.column_widths);
    }
}

#[test]
fn underlined_struck_and_overlined_text() {
    let doc = open("decorations-x5.cdr");
    for (n, under, strike, over) in [
        ("plain", false, false, false),
        ("under-single", true, false, false),
        ("under-thick", true, false, false),
        ("under-double", true, false, false),
        ("strike", false, true, false),
        ("over", false, false, true),
    ] {
        let f = &text(&doc, n).format;
        assert_eq!((f.underline, f.strike, f.overline), (under, strike, over), "{n}");
    }
    assert!(text(&open("overline-2026.cdr"), "over").format.overline);
}

/// Guidelines on the master page: a horizontal one 25 mm and a vertical one 50 mm from the
/// page's corner, and one at 30 degrees through (120, 50) mm (the page is 200 by 100 mm).
#[test]
fn guidelines() {
    use vector_core::document::GuideKind;
    let mm = |v: f64| v * 72.0 / 25.4;
    for name in ["guides-x5.cdr", "guides-2026.cdr"] {
        let doc = open(name);
        let g = &doc.master_guides;
        assert_eq!(g.len(), 3, "{name}");
        let h = g.iter().find(|g| g.kind == GuideKind::Horizontal).unwrap();
        assert!((h.pos.y - mm(75.0)).abs() < 0.05, "{name}: {h:?}");
        let v = g.iter().find(|g| g.kind == GuideKind::Vertical).unwrap();
        assert!((v.pos.x - mm(50.0)).abs() < 0.05, "{name}: {v:?}");
        let a = g.iter().find(|g| matches!(g.kind, GuideKind::Angled(_))).unwrap();
        let GuideKind::Angled(deg) = a.kind else { unreachable!() };
        assert!((deg - 30.0).abs() < 0.01, "{name}: {deg}");
        // (120, 50) mm lies on it
        let (dx, dy) = (mm(120.0) - a.pos.x, a.pos.y - mm(50.0));
        assert!((dy - dx * deg.to_radians().tan()).abs() < 0.05, "{name}: {a:?}");
    }
}

/// A drawing made with another CMYK profile (Coated FOGRA39) shows its CMYK as CorelDRAW does
/// with that profile: 100% cyan is (0, 160, 227) there, (0, 175, 239) with the default one.
#[test]
fn cmyk_follows_the_drawings_color_profile() {
    for name in ["cmyk-fogra39-2026.cdr", "cmyk-fogra39-x5.cdr"] {
        let doc = open(name);
        let o = doc.pages[0].all_objects().next().unwrap_or_else(|| panic!("{name}: no object"));
        match &o.style.fill {
            Fill::Solid(c) => {
                assert_eq!((c.r, c.g, c.b), (0, 160, 227), "{name}");
            }
            f => panic!("{name}: {f:?}"),
        }
        // the document takes the drawing's profile, so its CMYK keeps that look
        assert!(doc.settings.color.cmyk_profile.contains("FOGRA39"), "{name}: {}", doc.settings.color.cmyk_profile);
    }
}

/// `vector-pattern-*` holds a rectangle 4 by 3 inches filled with a vector ("full color")
/// pattern drawn for it in CorelDRAW 2026: a cream square, a red rectangle turned 30 degrees, a
/// blue ellipse, a green curve, a yellow pentagon and a group of a black square and a circle in a
/// red to blue fountain, 2 inches across, repeated as tiles of 1.5 inches. X5 and 2026 keep the
/// drawing as a `CMX3` document in a `vpat` chunk; the `.cmx` is the same drawing exported as a
/// Corel metafile, where it is a procedure.
#[test]
fn vector_patterns_keep_their_drawing() {
    for name in ["vector-pattern-x5.cdr", "vector-pattern-2026.cdr", "vector-pattern-2026.cmx"] {
        let doc = open(name);
        let o = doc.pages[0].all_objects().next().expect("the rectangle");
        let Fill::Pattern(p) = &o.style.fill else { panic!("{name}: not a pattern: {:?}", o.style.fill) };
        assert!((p.tile - 108.0).abs() < 0.5, "{name}: tile {} pt", p.tile);
        assert!(p.vector, "{name}");
        let Some(vector_core::style::PatternSource::Tile(tid)) = p.source else { panic!("{name}: {:?}", p.source) };
        // the tile keeps the pattern's objects, fitted to it
        let tile = &doc.pattern_tiles[&tid];
        assert_eq!((tile.width.round(), tile.height.round()), (108.0, 108.0), "{name}");
        let mut fills = vec![];
        for t in &tile.objects {
            t.walk(&mut |x| {
                if !matches!(x.kind, ObjKind::Group(_)) {
                    fills.push(x.style.fill.clone());
                    let b = x.bounds();
                    assert!(b.x0 > -2.0 && b.y0 > -2.0 && b.x1 < 110.0 && b.y1 < 110.0, "{name}: {b:?} outside the tile");
                }
            });
        }
        assert_eq!(fills.len(), 7, "{name}: {fills:?}");
        for c in [Color::rgb(250, 240, 200), Color::rgb(220, 30, 30), Color::rgb(30, 30, 220), Color::rgb(240, 200, 0), Color::BLACK] {
            assert!(fills.contains(&Fill::Solid(c)), "{name}: no {c:?} in {fills:?}");
        }
        assert!(fills.iter().any(|f| matches!(f, Fill::Gradient(_))), "{name}: no fountain fill");
        // the picture of the tile: cream most, then the shapes' colors
        let c = tile_colors(&doc, o);
        assert_eq!(c[0], Color::rgb(250, 240, 200), "{name}");
        for want in [Color::rgb(220, 30, 30), Color::rgb(30, 30, 220), Color::rgb(240, 200, 0)] {
            assert!(c[..12].contains(&want), "{name}: {want:?} not among {:?}", &c[..12]);
        }
    }
}
