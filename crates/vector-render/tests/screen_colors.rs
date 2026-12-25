//! CMYK colors drawn for the screen (black point compensated, #181) and for exports (as they
//! convert to RGB).

use kurbo::{Affine, Point};
use vector_core::cms;
use vector_core::color::Color;
use vector_core::document::ColorSettings;
use vector_core::object::{CornerType, ExtrudeEffect, ObjKind, Object, RectShape};
use vector_core::style::{Fill, Gradient, GradientKind, MeshFill, Outline, PatternFill, PatternKind, Style, Transparency};
use vector_core::Document;
use vector_render::{RenderOptions, Renderer};

/// A 100 pt square with `fill` at (50, 50) on a 200 pt page.
fn page(fill: Fill) -> Document {
    let mut doc = Document::new(200.0, 200.0);
    let st = Style { fill, outline: Outline::none(), ..Style::default() };
    let r = RectShape { w: 100.0, h: 100.0, radii: [0.0; 4], corner: CornerType::default() };
    let o = Object::new(doc.new_id(), ObjKind::Rect(r), Affine::translate((50.0, 50.0)), st);
    doc.pages[0].layers[0].objects.push(o);
    doc
}

/// The page's pixels at `at`, drawn by `r` (for the screen or not).
fn draw(r: &mut Renderer, doc: &Document, screen: bool, at: &[(u32, u32)]) -> Vec<[u8; 3]> {
    let _screen = screen.then(cms::on_screen);
    let mut pm = tiny_skia::Pixmap::new(200, 200).unwrap();
    pm.fill(tiny_skia::Color::WHITE);
    r.render_page(doc, 0, Affine::IDENTITY, &mut pm, &RenderOptions { draw_page: false, ..Default::default() });
    at.iter().map(|(x, y)| pm.pixel(*x, *y).map(|p| [p.red(), p.green(), p.blue()]).unwrap()).collect()
}

/// With the default profiles, as on a computer without profile files.
fn with_default_colors(f: impl FnOnce()) {
    cms::without_installed_profiles(|| cms::with_settings(&ColorSettings::default(), f));
}

fn near(a: [u8; 3], b: [u8; 3], tol: u8) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= tol)
}

const SCREEN_BLACK: [u8; 3] = [34, 31, 32];
const PRINT_BLACK: [u8; 3] = [55, 52, 53];

fn k100() -> Color {
    Color::from_cmyk(0.0, 0.0, 0.0, 100.0)
}

#[test]
fn black_ink_is_black_on_screen_only() {
    with_default_colors(|| {
        let doc = page(Fill::Solid(k100()));
        let mut r = Renderer::new();
        let mid = [(100, 100)];
        assert!(near(draw(&mut r, &doc, true, &mid)[0], SCREEN_BLACK, 2));
        assert_eq!(draw(&mut r, &doc, false, &mid)[0], PRINT_BLACK);
        assert!(!cms::is_on_screen());
    });
}

#[test]
fn every_kind_of_fill_shows_the_same_black() {
    with_default_colors(|| {
        let (k, w) = (k100(), Color::from_cmyk(0.0, 0.0, 0.0, 0.0));
        // the left edge of each fill is its first color
        let stepped = Gradient { steps: 4, ..Gradient::linear(k, w) };
        let quick = Gradient { accel: -30.0, ..Gradient::linear(k, w) };
        let square = Gradient { kind: GradientKind::Rectangular, start: Point::new(0.015, 0.255), end: Point::new(1.0, 0.255), ..Gradient::linear(k, w) };
        let mut mesh = MeshFill::new(1, 1, k);
        mesh.colors[1] = w;
        mesh.colors[3] = w;
        let check = PatternFill { kind: PatternKind::Checker, fg: k, bg: w, tile: 100.0, angle: 0.0, image: None, transform_with_object: true, vector: false, mirror: 0, source: None };
        for (what, fill) in [("smooth", Fill::Gradient(Gradient::linear(k, w))), ("stepped", Fill::Gradient(stepped)), ("accelerated", Fill::Gradient(quick)), ("rectangular", Fill::Gradient(square)), ("mesh", Fill::Mesh(mesh)), ("pattern", Fill::Pattern(check))] {
            let doc = page(fill);
            // one renderer for both: what it keeps for one is not used for the other
            let mut r = Renderer::new();
            for _ in 0..2 {
                let screen = draw(&mut r, &doc, true, &[(51, 75)])[0];
                assert!(near(screen, SCREEN_BLACK, 6), "{what} on screen: {screen:?}");
                let print = draw(&mut r, &doc, false, &[(51, 75)])[0];
                assert!(near(print, PRINT_BLACK, 6), "{what} exported: {print:?}");
            }
        }
    });
}

#[test]
fn the_sides_of_a_black_extrusion_are_not_lighter_than_its_face() {
    with_default_colors(|| {
        let mut doc = page(Fill::Solid(k100()));
        doc.pages[0].layers[0].objects[0].effects.extrude = Some(ExtrudeEffect { color_mode: 0, lights: vec![(4, 100.0)], ..ExtrudeEffect::default() });
        let mut r = Renderer::new();
        let all: Vec<(u32, u32)> = (0..200).flat_map(|y| (0..200).map(move |x| (x, y))).collect();
        let lum = |c: [u8; 3]| c.iter().map(|v| *v as u32).sum::<u32>();
        let face = lum(SCREEN_BLACK) + 6;
        // everything drawn that is not (nearly) the white page, away from the soft edges
        let px = draw(&mut r, &doc, true, &all);
        let dark: Vec<u32> = px.iter().map(|c| lum(*c)).filter(|l| *l < 200).collect();
        assert!(dark.len() > 10_000, "the extrusion is drawn");
        let lighter = dark.iter().filter(|l| **l > face).count();
        assert!(lighter * 20 < dark.len(), "{lighter} of {} pixels are lighter than the face", dark.len());
    });
}

#[test]
fn a_transparency_is_the_same_on_screen() {
    // the colors of a fountain transparency are amounts, not colors that are shown
    with_default_colors(|| {
        let mut doc = page(Fill::Solid(Color::rgb(200, 30, 30)));
        doc.pages[0].layers[0].objects[0].style.transparency = Transparency::Gradient(Gradient::linear(k100(), Color::WHITE));
        let mut r = Renderer::new();
        let at = [(60, 100), (100, 100), (140, 100)];
        assert_eq!(draw(&mut r, &doc, true, &at), draw(&mut r, &doc, false, &at));
    });
}
