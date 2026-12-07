//! Render timings for large drawings (run on purpose, they print numbers):
//! `cargo test -p vector-render --release --test perf_large_drawing -- --ignored --nocapture`

use std::time::Instant;

use kurbo::Affine;
use vector_core::color::Color;
use vector_core::object::{CornerType, EllipseKind, EllipseShape, ObjKind, Object, RectShape};
use vector_core::style::{Fill, Style};
use vector_core::Document;
use vector_render::{RenderOptions, Renderer};

/// `n` rectangles and ellipses laid out on a grid that fills a 2000 x 1400 pt page.
fn big_doc(n: usize) -> Document {
    let mut doc = Document::new(2000.0, 1400.0);
    let cols = (n as f64 * 2000.0 / 1400.0).sqrt().ceil() as usize;
    let rows = n.div_ceil(cols);
    let (cw, ch) = (2000.0 / cols as f64, 1400.0 / rows as f64);
    for i in 0..n {
        let (cx, cy) = ((i % cols) as f64 * cw, (i / cols) as f64 * ch);
        let (w, h) = (cw * 0.8, ch * 0.8);
        let color = Color::rgb((i * 37 % 255) as u8, (i * 91 % 255) as u8, (i * 53 % 255) as u8);
        let style = Style { fill: Fill::Solid(color), ..Style::default() };
        let kind = if i % 2 == 0 {
            ObjKind::Rect(RectShape { w, h, radii: [0.0; 4], corner: CornerType::default() })
        } else {
            ObjKind::Ellipse(EllipseShape { w, h, kind: EllipseKind::Ellipse, start: 0.0, end: 360.0, clockwise: false })
        };
        let o = Object::new(doc.new_id(), kind, Affine::translate((cx, cy)), style);
        doc.pages[0].layers[0].objects.push(o);
    }
    doc
}

fn time_render(r: &mut Renderer, doc: &Document, view: Affine, w: u32, h: u32, opts: &RenderOptions) -> f64 {
    let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
    let t = Instant::now();
    r.render_page(doc, 0, view, &mut pm, opts);
    t.elapsed().as_secs_f64() * 1000.0
}

#[test]
#[ignore]
fn large_drawing_render_times() {
    let (w, h) = (1920u32, 1080u32);
    let opts = RenderOptions { desktop: Color::WHITE, draw_page: true, antialias: true, ..Default::default() };
    for n in [1_000usize, 10_000, 50_000] {
        let doc = big_doc(n);
        let mut r = Renderer::new();
        // the whole page in the window: every object is on screen
        let fit = Affine::scale((w as f64 / 2000.0).min(h as f64 / 1400.0));
        let first = time_render(&mut r, &doc, fit, w, h, &opts);
        let again = time_render(&mut r, &doc, fit, w, h, &opts);
        // zoomed to one corner: nearly everything is off screen
        let zoom = Affine::scale(8.0);
        let zoomed = time_render(&mut r, &doc, zoom, w, h, &opts);
        // dim_others with half the objects kept at full strength
        let keep: Vec<u64> = doc.pages[0].layers[0].objects.iter().step_by(2).map(|o| o.id).collect();
        let dim = RenderOptions { dim_others: Some((keep, 0.3)), ..opts.clone() };
        let dimmed = time_render(&mut r, &doc, fit, w, h, &dim);
        // what the rasterizing costs: no anti-aliasing, then no outline
        let noaa = time_render(&mut r, &doc, fit, w, h, &RenderOptions { antialias: false, ..opts.clone() });
        let mut flat = doc.clone();
        for o in flat.pages[0].layers[0].objects.iter_mut() {
            o.style.outline = vector_core::style::Outline::none();
        }
        let no_outline = time_render(&mut r, &flat, fit, w, h, &opts);
        // the bounds every object computes before it is drawn
        let t = Instant::now();
        let mut sink = 0.0;
        for o in &doc.pages[0].layers[0].objects {
            sink += o.visual_bounds().x1;
        }
        let bounds = t.elapsed().as_secs_f64() * 1000.0;
        println!("       (no anti-aliasing: {noaa:.1} ms, no outline: {no_outline:.1} ms, visual_bounds of all objects: {bounds:.1} ms {})", if sink < 0.0 { "-" } else { "" });
        println!("{n:>6} objects | fit (all visible): {first:8.1} ms, again {again:8.1} ms | zoomed in: {zoomed:8.1} ms | dim_others: {dimmed:8.1} ms");
    }
}
