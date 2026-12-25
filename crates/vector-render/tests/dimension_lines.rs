//! The lines of dimensions on screen (#179): however far the view is zoomed out they are never
//! fainter than one full pixel. Files and printouts keep the width the outline has.

use kurbo::{Affine, Point};
use vector_core::object::{DimensionKind, DimensionObj};
use vector_core::{Color, Document, ObjKind, Object, Style};
use vector_render::{RenderOptions, Renderer};

/// The outline new objects get (0.2 mm): 0.76 px at 100 %.
const WIDTH: f64 = 0.5669;

/// A dimension from (100, 200) to (500, 200 + drop) with its line 100 above.
fn drawing(kind: DimensionKind, drop: f64, style: impl Fn(&mut Style)) -> Document {
    let mut st = Style::default();
    st.outline.color = Some(Color::BLACK);
    st.outline.width = WIDTH;
    style(&mut st);
    let mut doc = Document::new(600.0, 400.0);
    let points = vec![Point::new(100.0, 200.0), Point::new(500.0, 200.0 + drop), Point::new(300.0, 100.0)];
    let o = Object::new(doc.new_id(), ObjKind::Dimension(DimensionObj { kind, points, ..Default::default() }), Affine::IDENTITY, st);
    doc.pages[0].layers[0].objects.push(o);
    doc
}

fn draw(doc: &Document, view: Affine, on_screen: bool) -> tiny_skia::Pixmap {
    let c = view * Point::new(600.0, 400.0);
    let mut pm = tiny_skia::Pixmap::new(c.x.ceil() as u32 + 4, c.y.ceil() as u32 + 4).unwrap();
    let opts = RenderOptions { draw_page: true, page_border: false, desktop: Color::WHITE, on_screen, ..Default::default() };
    Renderer::new().render_page(doc, 0, view, &mut pm, &opts);
    pm
}

/// How dark (0 to 1) the pixels across a line are, 3 to either side of where it is.
fn across(pm: &tiny_skia::Pixmap, at: Point, dir: (i32, i32)) -> Vec<f64> {
    (-3..=3)
        .filter_map(|k| {
            let (x, y) = (at.x.floor() as i32 + k * dir.0, at.y.floor() as i32 + k * dir.1);
            let c = pm.pixel(u32::try_from(x).ok()?, u32::try_from(y).ok()?)?;
            Some(1.0 - f64::from(c.red()) / 255.0)
        })
        .collect()
}

fn darkest(v: &[f64]) -> f64 {
    v.iter().copied().fold(0.0, f64::max)
}

/// Views from 11 % (the clip of the report) to 200 %, on windows at 100 to 200 %, the page
/// anywhere between two pixels.
fn views() -> Vec<Affine> {
    let mut v = vec![];
    for zoom in [0.11, 0.25, 0.5, 0.75, 1.0, 1.3, 2.0] {
        for window in [1.0, 1.25, 1.5, 2.0] {
            for (x, y) in [(0.0, 0.0), (0.5, 0.5), (0.31, 0.77)] {
                v.push(Affine::translate((x, y)) * Affine::scale(zoom * window * 96.0 / 72.0));
            }
        }
    }
    v
}

#[test]
fn level_and_upright_dimension_lines_are_full_pixels_on_screen() {
    let doc = drawing(DimensionKind::Parallel, 0.0, |_| {});
    for view in views() {
        let pm = draw(&doc, view, true);
        // the dimension line, away from its value, and both extension lines
        for x in [160.0, 220.0, 390.0, 440.0] {
            let v = across(&pm, view * Point::new(x, 100.0), (0, 1));
            assert!(darkest(&v) > 0.95, "the line at {x} with {view:?}: {v:.2?}");
        }
        for x in [100.0, 500.0] {
            let v = across(&pm, view * Point::new(x, 160.0), (1, 0));
            assert!(darkest(&v) > 0.95, "the extension line at {x} with {view:?}: {v:.2?}");
        }
    }
}

#[test]
fn slanted_dimension_lines_are_as_wide_as_a_pixel_on_screen() {
    let doc = drawing(DimensionKind::Parallel, 150.0, |_| {});
    // the extension lines are across the measured way (400, 150)
    let n = kurbo::Vec2::new(150.0, -400.0) / 400f64.hypot(150.0);
    for view in views() {
        let pm = draw(&doc, view, true);
        let mut all = vec![];
        for k in 0..40 {
            let p = Point::new(500.0, 350.0) + n * (30.0 + k as f64 * 2.0);
            let v = across(&pm, view * p, (1, 0));
            all.push(v.iter().sum::<f64>());
        }
        // a line one pixel wide covers a little more than a pixel of each row it crosses
        let mean = all.iter().sum::<f64>() / all.len() as f64;
        assert!(mean > 0.85, "{view:?}: {mean:.2} of a pixel per row");
    }
}

/// Exports, prints and thumbnails: the width of the outline, no more and no less.
#[test]
fn files_keep_the_true_width() {
    for (width, zoom) in [(WIDTH, 0.5), (WIDTH, 1.0), (WIDTH, 3.0), (2.0, 1.0)] {
        let doc = drawing(DimensionKind::Parallel, 0.0, |s| s.outline.width = width);
        let view = Affine::scale(zoom * 96.0 / 72.0);
        let px = width * zoom * 96.0 / 72.0;
        let covered = |pm: &tiny_skia::Pixmap| across(pm, view * Point::new(160.0, 100.0), (0, 1)).iter().sum::<f64>();
        let (file, screen) = (draw(&doc, view, false), draw(&doc, view, true));
        // the edges of a line wider than a pixel are drawn to the quarter of one
        let near = if px < 1.0 { 0.06 } else { 0.25 };
        assert!((covered(&file) - px).abs() <= near, "{width} pt at {zoom}: {} px, not {px}", covered(&file));
        // on screen only what is thinner than a pixel changes
        if px < 1.0 {
            assert!((covered(&screen) - 1.0).abs() < 0.06, "{width} pt at {zoom} on screen: {} px", covered(&screen));
        } else {
            assert!(file.data() == screen.data(), "{width} pt at {zoom}: another picture on screen");
        }
    }
}

/// A dashed line stays dashed however small it is drawn.
#[test]
fn dashes_do_not_run_together_on_screen() {
    let doc = drawing(DimensionKind::HorizontalVertical, 0.0, |s| s.outline.dash = vec![3.0, 3.0]);
    for zoom in [0.11, 0.5, 1.0] {
        let view = Affine::scale(zoom * 96.0 / 72.0);
        let pm = draw(&doc, view, true);
        let (from, to) = ((view * Point::new(130.0, 100.0)).x as u32, (view * Point::new(240.0, 100.0)).x as u32);
        let line: Vec<f64> = (from..to).map(|x| darkest(&across(&pm, Point::new(x as f64, (view * Point::new(0.0, 100.0)).y), (0, 1)))).collect();
        assert!(line.iter().any(|v| *v > 0.9) && line.iter().any(|v| *v < 0.1), "{zoom}: {line:.2?}");
    }
}
