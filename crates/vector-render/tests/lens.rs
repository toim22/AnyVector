//! Lenses draw what is under them in the color of the object that carries them (#186).

use kurbo::{Affine, Point};
use vector_core::cms;
use vector_core::document::ColorSettings;
use vector_core::object::{CornerType, LensEffect, LensKind, ObjKind, Object, RectShape};
use vector_core::style::{Fill, Gradient, Outline, Style};
use vector_core::{Color, Document};
use vector_render::{RenderOptions, Renderer};

const ORANGE: Color = Color::rgb(240, 130, 30);
const CYAN: Color = Color::rgb(0, 176, 240);
const MAGENTA: Color = Color::rgb(237, 39, 144);
const LENS: u64 = 2;

/// The scene of the report: a 100 pt square with a lens at (20, 20), in front of an orange one at
/// (70, 70), on a white 200 pt page.
fn scene(fill: Fill, kind: LensKind) -> Document {
    let mut doc = Document::new(200.0, 200.0);
    let square = |id: u64, at: f64, fill: Fill| {
        let r = RectShape { w: 100.0, h: 100.0, radii: [0.0; 4], corner: CornerType::default() };
        Object::new(id, ObjKind::Rect(r), Affine::translate((at, at)), Style { fill, outline: Outline::none(), ..Style::default() })
    };
    let mut lens = square(LENS, 20.0, fill);
    lens.new_lens(kind);
    doc.pages[0].layers[0].objects = vec![square(1, 70.0, Fill::Solid(ORANGE)), lens];
    doc
}

/// What shows of the lens over the page, over the orange square, and the orange beside the lens.
fn look(doc: &Document) -> [[u8; 3]; 3] {
    let mut pm = tiny_skia::Pixmap::new(200, 200).unwrap();
    pm.fill(tiny_skia::Color::WHITE);
    Renderer::new().render_page(doc, 0, Affine::IDENTITY, &mut pm, &RenderOptions { draw_page: false, ..Default::default() });
    [(40, 40), (95, 95), (150, 150)].map(|(x, y)| pm.pixel(x, y).map(|p| [p.red(), p.green(), p.blue()]).unwrap())
}

/// `rate` percent of `under` seen through a film of color `c`.
fn film(c: Color, under: Color, rate: f64) -> [u8; 3] {
    [(c.r, under.r), (c.g, under.g), (c.b, under.b)].map(|(c, u)| (c as f64 + (u as f64 - c as f64) * rate / 100.0).round() as u8)
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 1)
}

fn lens(doc: &mut Document) -> &mut Object {
    doc.find_mut(LENS).unwrap()
}

#[test]
fn a_transparency_lens_is_a_film_in_the_color_of_the_fill() {
    let mut doc = scene(Fill::Solid(CYAN), LensKind::Transparency);
    // a new one starts at 50 %; each new fill shows at once
    for c in [CYAN, MAGENTA, Color::rgb(63, 64, 150), Color::rgb(255, 242, 21)] {
        lens(&mut doc).style.fill = Fill::Solid(c);
        for rate in [50.0, 0.0, 100.0, 50.0] {
            lens(&mut doc).effects.lens.as_mut().unwrap().rate = rate;
            let [page, over, beside] = look(&doc);
            assert!(near(page, film(c, Color::WHITE, rate)), "{c:?} at {rate}: {page:?}");
            assert!(near(over, film(c, ORANGE, rate)), "{c:?} at {rate}: {over:?}");
            assert_eq!(beside, [ORANGE.r, ORANGE.g, ORANGE.b]);
        }
    }
}

#[test]
fn every_lens_with_a_color_follows_the_fill() {
    for kind in LensKind::ALL {
        let mut doc = scene(Fill::Solid(CYAN), kind);
        if kind == LensKind::FishEye || kind == LensKind::Magnify {
            continue; // (they only move what is under them)
        }
        let before = look(&doc);
        lens(&mut doc).style.fill = Fill::Solid(MAGENTA);
        let after = look(&doc);
        let colored = matches!(kind, LensKind::ColorAdd | LensKind::ColorLimit | LensKind::CustomColorMap | LensKind::TintedGrayscale | LensKind::Transparency);
        // a wireframe shows its color only along the edges of what is under it
        assert_eq!(before[1] != after[1], colored, "{kind:?}: {before:?} {after:?}");
        if kind == LensKind::Wireframe {
            let l = doc.find(LENS).unwrap().shown_lens().unwrap();
            assert_eq!(l.outline, Some(MAGENTA));
        }
    }
}

#[test]
fn a_gradient_leaves_the_lens_as_it_was() {
    let mut doc = scene(Fill::Solid(MAGENTA), LensKind::Transparency);
    let before = look(&doc);
    doc.keep_lens_colors();
    for fill in [Fill::Gradient(Gradient::linear(CYAN, Color::BLACK)), Fill::None] {
        lens(&mut doc).style.fill = fill;
        assert_eq!(look(&doc), before);
    }
}

#[test]
fn a_lens_of_an_older_drawing_looks_as_before() {
    let mut doc = scene(Fill::Solid(CYAN), LensKind::Transparency);
    let own = Color::rgb(70, 130, 220);
    lens(&mut doc).effects.lens = Some(LensEffect::new(LensKind::Transparency));
    for c in [CYAN, MAGENTA] {
        lens(&mut doc).style.fill = Fill::Solid(c);
        assert!(near(look(&doc)[1], film(own, ORANGE, 50.0)));
    }
}

#[test]
fn a_cmyk_lens_shows_its_color_as_the_fill_would() {
    // the first swatch of the palette is black on screen and a dark gray in an export (#181)
    cms::without_installed_profiles(|| {
        cms::with_settings(&ColorSettings::default(), || {
            let black = Color::from_cmyk(0.0, 0.0, 0.0, 100.0);
            let mut doc = scene(Fill::Solid(black), LensKind::Transparency);
            lens(&mut doc).effects.lens.as_mut().unwrap().rate = 0.0;
            let mut plain = doc.clone();
            lens(&mut plain).effects.lens = None;
            assert_eq!(look(&doc)[1], look(&plain)[1]);
            assert_eq!(look(&doc)[1], [55, 52, 53]);
            let _screen = cms::on_screen();
            assert_eq!(look(&doc)[1], look(&plain)[1]);
            assert!(look(&doc)[1][0] < 37);
        })
    });
}

#[test]
fn a_color_map_runs_between_its_two_colors() {
    // from the fill, for black, to the other color, for white
    let mut doc = scene(Fill::Solid(CYAN), LensKind::CustomColorMap);
    lens(&mut doc).effects.lens.as_mut().unwrap().color2 = Color::rgb(255, 255, 0);
    assert_eq!(look(&doc)[0], [255, 255, 0], "the white page");
    doc.pages[0].layers[0].objects[0].style.fill = Fill::Solid(Color::BLACK);
    assert_eq!(look(&doc)[1], [CYAN.r, CYAN.g, CYAN.b]);
    let gray = Color::rgb(128, 128, 128);
    doc.pages[0].layers[0].objects[0].style.fill = Fill::Solid(gray);
    let want = Color::lerp(CYAN, Color::rgb(255, 255, 0), 128.0 / 255.0);
    assert!(near(look(&doc)[1], [want.r, want.g, want.b]));
    // its viewpoint and options are not touched by any of this
    assert_eq!(doc.find(LENS).unwrap().effects.lens.as_ref().unwrap().viewpoint, None::<Point>);
}
