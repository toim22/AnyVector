//! Load + render timings for a real drawing, read-only (run on purpose):
//! `ANYVECTOR_PERF_FILE=path.cdr cargo test -p vector-io --release --test perf_real_file -- --ignored --nocapture`

use std::time::Instant;

use kurbo::Affine;
use vector_core::color::Color;
use vector_core::object::{ObjKind, Object};
use vector_render::{RenderOptions, Renderer};

fn walk(o: &Object, n: &mut usize, imgs: &mut usize, img_px: &mut u64) {
    *n += 1;
    if let ObjKind::Image(_) = &o.kind {
        *imgs += 1;
        *img_px += 1;
    }
    for c in o.children() {
        walk(c, n, imgs, img_px);
    }
}

#[test]
#[ignore]
fn real_file_load_and_render() {
    let Ok(path) = std::env::var("ANYVECTOR_PERF_FILE") else { return };
    let t = Instant::now();
    let mut doc = vector_io::open(std::path::Path::new(&path)).expect("open");
    if let Ok(what) = std::env::var("ANYVECTOR_PERF_STRIP") {
        for p in doc.pages.iter_mut() { for l in p.layers.iter_mut() { for o in l.objects.iter_mut() { o.walk_mut(&mut |x| {
            if what.contains('t') { x.style.transparency = vector_core::style::Transparency::None; }
            if what.contains('m') { x.style.merge = vector_core::style::MergeMode::Normal; }
            if what.contains('h') { x.hinting = false; }
        }); } } }
    }
    println!("load: {:.2} s", t.elapsed().as_secs_f64());
    let page = &doc.pages[0];
    for (id, d) in &doc.images { println!("image {id}: {} x {} px", d.width, d.height); }
    let (mut n, mut imgs, mut px) = (0, 0, 0);
    for l in &page.layers {
        for o in &l.objects {
            walk(o, &mut n, &mut imgs, &mut px);
        }
    }
    println!("page {:.0} x {:.0} pt, {} layers, {} objects (incl. children), {} images", page.width, page.height, page.layers.len(), n, imgs);
    let (w, h) = (1920u32, 1080u32);
    let opts = RenderOptions { desktop: Color::WHITE, draw_page: true, antialias: true, ..Default::default() };
    let mut r = Renderer::new();
    let fit = Affine::scale((w as f64 / page.width).min(h as f64 / page.height));
    for (name, view) in [("fit (first)", fit), ("fit (again)", fit), ("zoom out x0.25", Affine::scale(fit.as_coeffs()[0] * 0.25)), ("zoom out x0.1", Affine::scale(fit.as_coeffs()[0] * 0.1)), ("zoom x4 at origin", Affine::scale(fit.as_coeffs()[0] * 4.0)), ("zoom x16", Affine::scale(fit.as_coeffs()[0] * 16.0))] {
        let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
        let mut best = f64::MAX;
        let mut first = 0.0;
        for i in 0..5 {
            pm = tiny_skia::Pixmap::new(w, h).unwrap();
            let t = Instant::now();
            r.render_page(&doc, 0, view, &mut pm, &opts);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            if i == 0 { first = ms; }
            best = best.min(ms);
        }
        let hsh = pm.data().iter().fold(1469598103934665603u64, |h, b| (h ^ *b as u64).wrapping_mul(1099511628211));
        if let Ok(dir) = std::env::var("ANYVECTOR_PERF_PNG") { let _ = pm.save_png(format!("{dir}/{}.png", name.replace(' ', "_").replace('(', "").replace(')', ""))); }
        println!("{name:>20}: first {first:8.1} ms, best of 5 {best:8.1} ms  hash {hsh:016x}");
    }
    // what the objects of page 0 are made of
    {
        let mut c: std::collections::BTreeMap<String, usize> = Default::default();
        let mut nodes = 0usize;
        fn visit(o: &Object, c: &mut std::collections::BTreeMap<String, usize>, nodes: &mut usize) {
            let st = &o.style;
            let fill = match &st.fill { vector_core::style::Fill::None => "fill none", vector_core::style::Fill::Solid(_) => "fill solid", _ => "fill other" };
            *c.entry(fill.into()).or_default() += 1;
            *c.entry(format!("outline visible={} dash={} pos={:?} profile={}", st.outline.is_visible(), !st.outline.dash.is_empty(), st.outline.position, st.outline.profile.is_some())).or_default() += 1;
            if let ObjKind::Path(np) = &o.kind { *nodes += np.subpaths.iter().map(|s| s.nodes.len()).sum::<usize>(); }
            for ch in o.children() { visit(ch, c, nodes); }
        }
        for o in &page.layers[0].objects { visit(o, &mut c, &mut nodes); }
        for (k, v) in &c { println!("  style {k}: {v}"); }
        println!("  total path nodes: {nodes}");
    }
    {
        let objs = &page.layers[0].objects;
        let time = |f: &dyn Fn(&Object) -> f64| { let t = Instant::now(); let mut s = 0.0; for _ in 0..5 { for o in objs { s += f(o); } } (t.elapsed().as_secs_f64() * 200.0, s) };
        let (a, s1) = time(&|o| o.world_path().elements().len() as f64);
        let (b, s2) = time(&|o| o.visual_bounds().x1);
        let (c, s3) = time(&|o| o.quick_visual_bounds().x1);
        println!("  per pass over {} objects: world_path {a:.1} ms, visual_bounds {b:.1} ms, quick_visual_bounds {c:.1} ms ({})", objs.len(), s1 + s2 + s3 > f64::MAX);
    }
    // what a click picks (doc points), with and without "treat as filled"
    if std::env::var_os("ANYVECTOR_PERF_HIT").is_some() {
        let pts = [("far outside page", -400.0, -400.0), ("just outside left", -20.0, 300.0), ("page centre", page.width / 2.0, page.height / 2.0), ("page corner", 5.0, 5.0)];
        for (name, x, y) in pts {
            for filled in [true, false] {
                let t = Instant::now();
                let hit = doc.hit_test(0, kurbo::Point::new(x, y), 3.0, filled);
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                match hit.and_then(|id| doc.find(id)) {
                    Some(o) => {
                        let b = o.bounds();
                        println!("  hit {name:>18} filled={filled}: {} id {} bounds {:.0}x{:.0} at ({:.0},{:.0}) children {} fill_none={} closed={}  [{ms:.1} ms]", o.kind.type_name(), o.id, b.width(), b.height(), b.x0, b.y0, o.children().len(), o.style.fill.is_none(), o.is_closed_shape());
                        let pt = kurbo::Point::new(x, y);
                        println!("      body={} shadow={:?} drop={:?} block={:?}", doc.hit_body(o, pt, 3.0, filled), doc.shadow_at(o, pt, 3.0, filled).is_some(), o.effects.drop_shadow.as_ref().map(|s| (s.offset, s.feather, s.opacity)), o.effects.block_shadow.as_ref().map(|b| (b.offset, b.expand)));
                        if let ObjKind::Image(i) = &o.kind { println!("      image w={} h={} crop={:?} transform={:?}", i.w, i.h, i.crop, o.transform.as_coeffs()); }
                        let chain = doc.chain_at(o, kurbo::Point::new(x, y), 3.0, filled);
                        println!("      chain length {}", chain.len());
                    }
                    None => println!("  hit {name:>18} filled={filled}: nothing  [{ms:.1} ms]"),
                }
            }
        }
    }
    // each top-level object alone, slowest first
    let mut v: Vec<(f64, String)> = Vec::new();
    for o in &page.layers[0].objects {
        let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
        let t = Instant::now();
        let mult: f64 = std::env::var("ANYVECTOR_PERF_SCALE").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
        r.render_objects(&doc, std::slice::from_ref(o), Affine::scale(mult) * fit, &mut pm, &opts);
        v.push((t.elapsed().as_secs_f64() * 1000.0, format!("{} (children {})", o.kind.type_name(), o.children().len())));
    }
    let mut by_kind: std::collections::BTreeMap<String, (f64, usize)> = Default::default();
    for (ms, n) in &v { let e = by_kind.entry(n.split(' ').next().unwrap().to_string()).or_default(); e.0 += ms; e.1 += 1; }
    for (k, (ms, c)) in &by_kind { println!("  kind {k:>14}: {ms:8.1} ms over {c} objects"); }
    v.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    for (ms, n) in v.iter().take(8) { println!("  {ms:8.1} ms  {n}"); }
    println!("  sum of all: {:.1} ms over {} objects", v.iter().map(|x| x.0).sum::<f64>(), v.len());
    // every page: objects, then fit-to-window render (first and again)
    println!("{} pages", doc.pages.len());
    for (pi, pg) in doc.pages.iter().enumerate() {
        let (mut n, mut im, mut px) = (0, 0, 0);
        for l in &pg.layers { for o in &l.objects { walk(o, &mut n, &mut im, &mut px); } }
        let f = Affine::scale((w as f64 / pg.width).min(h as f64 / pg.height));
        let mut ms = [0.0; 2];
        for m in ms.iter_mut() {
            let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
            let t = Instant::now();
            r.render_page(&doc, pi, f, &mut pm, &opts);
            *m = t.elapsed().as_secs_f64() * 1000.0;
        }
        println!("  page {pi}: {n} objects, {im} images | first {:.1} ms, again {:.1} ms", ms[0], ms[1]);
    }
}
