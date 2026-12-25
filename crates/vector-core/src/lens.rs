//! Effects ▸ Lens and the object's fill (#186). As in CorelDRAW, the color of a lens is the
//! uniform fill of the object that carries it: a new fill gives the lens a new color, and a color
//! chosen for the lens is the object's fill too. With a gradient, a pattern or no fill the lens
//! keeps the color it had. Lenses of older drawings have a color of their own
//! ([`LensEffect::follow_fill`] is false).

use crate::color::Color;
use crate::document::Document;
use crate::object::{LensEffect, LensKind, Object};
use crate::style::Fill;

impl LensEffect {
    /// The color a lens shares with the object's fill: its color, the From color of a custom
    /// color map, or the outline a wireframe gives. Lenses without a color have none.
    pub fn own_color(&self) -> Option<Color> {
        self.clone().own_color_mut().copied()
    }

    fn own_color_mut(&mut self) -> Option<&mut Color> {
        match self.kind {
            LensKind::ColorAdd | LensKind::ColorLimit | LensKind::CustomColorMap | LensKind::TintedGrayscale | LensKind::Transparency => Some(&mut self.color),
            LensKind::Wireframe => self.outline.as_mut(),
            LensKind::Brighten | LensKind::FishEye | LensKind::HeatMap | LensKind::Invert | LensKind::Magnify | LensKind::BitmapEffect => None,
        }
    }

    fn set_own_color(&mut self, c: Color) {
        if let Some(own) = self.own_color_mut() {
            *own = c;
        }
    }
}

impl Object {
    fn uniform_fill(&self) -> Option<Color> {
        match self.style.fill {
            Fill::Solid(c) => Some(c),
            _ => None,
        }
    }

    /// The object's lens as it shows: in the color of the object's fill when it follows it.
    pub fn shown_lens(&self) -> Option<LensEffect> {
        let mut l = self.effects.lens.clone()?;
        if let (true, Some(c)) = (l.follow_fill, self.uniform_fill()) {
            l.set_own_color(c);
        }
        Some(l)
    }

    /// Gives the object a new lens of `kind`, in the color of its fill. The options every lens
    /// has (frozen, face, viewpoint) stay as they were; a lens of that kind stays altogether.
    pub fn new_lens(&mut self, kind: LensKind) {
        let old = self.shown_lens();
        if old.as_ref().is_some_and(|l| l.kind == kind) {
            return;
        }
        let mut l = LensEffect { follow_fill: true, ..LensEffect::new(kind) };
        if let Some(old) = &old {
            l = LensEffect { frozen: old.frozen, remove_face: old.remove_face, viewpoint: old.viewpoint, ..l };
        }
        // without a uniform fill: the color the last lens had
        if let Some(c) = self.uniform_fill().or(old.and_then(|l| l.own_color())) {
            l.set_own_color(c);
        }
        self.effects.lens = Some(l);
    }

    /// Gives the object's lens another color, and the object the same uniform fill: they are one.
    /// A gradient, a pattern or no fill stays, and only the lens gets the color.
    pub fn set_lens_color(&mut self, c: Color) {
        let Some(l) = &mut self.effects.lens else { return };
        if l.own_color().is_none() {
            return;
        }
        l.set_own_color(c);
        l.follow_fill = true;
        if let Fill::Solid(f) = &mut self.style.fill {
            *f = c;
        }
    }

    /// Copy Effect ▸ Lens From: the lens `l` of another object ([`Object::shown_lens`]), which
    /// brings its color along.
    pub fn copy_lens(&mut self, l: Option<LensEffect>) {
        let color = l.as_ref().filter(|l| l.follow_fill).and_then(|l| l.own_color());
        self.effects.lens = l;
        if let Some(c) = color {
            self.set_lens_color(c);
        }
    }

    /// A lens read from a CorelDRAW drawing. There its color and the fill are one as a rule; a
    /// lens of another color keeps it.
    pub fn import_lens(&mut self, mut l: LensEffect) {
        l.follow_fill = l.own_color().is_some_and(|c| self.uniform_fill() == Some(c));
        self.effects.lens = Some(l);
    }

    /// Makes the change from `from` to `to` (a lens before and after it was edited) on this
    /// object's lens too. Everything else about it stays its own, and so does its type: what only
    /// another type of lens has does not change it.
    pub fn change_lens(&mut self, from: &LensEffect, to: &LensEffect) {
        let center = self.bounds().center();
        let fill = self.uniform_fill();
        let Some(l) = &mut self.effects.lens else { return };
        // the options every lens has
        if to.frozen != from.frozen {
            l.frozen = to.frozen;
        }
        if to.remove_face != from.remove_face {
            l.remove_face = to.remove_face;
        }
        match (from.viewpoint, to.viewpoint) {
            // turned on, it starts at the object's own center
            (None, Some(_)) => l.viewpoint = l.viewpoint.or(Some(center)),
            (Some(_), None) => l.viewpoint = None,
            (Some(a), Some(b)) => {
                if let Some(p) = &mut l.viewpoint {
                    if a.x != b.x {
                        p.x = b.x;
                    }
                    if a.y != b.y {
                        p.y = b.y;
                    }
                }
            }
            (None, None) => {}
        }
        if l.kind != to.kind {
            return;
        }
        if to.rate != from.rate {
            l.rate = to.rate;
        }
        if to.amount != from.amount {
            l.amount = to.amount;
        }
        if to.palette != from.palette {
            l.palette = to.palette;
        }
        if to.rotation != from.rotation {
            l.rotation = to.rotation;
        }
        if to.color2 != from.color2 {
            l.color2 = to.color2;
        }
        if to.fill != from.fill {
            l.fill = to.fill;
        }
        match (from.own_color(), to.own_color()) {
            // the outline of a wireframe turned on: in the color of the object
            (None, Some(c)) => l.outline = Some(fill.filter(|_| l.follow_fill).unwrap_or(c)),
            (Some(_), None) => l.outline = None,
            (Some(a), Some(b)) if a != b => self.set_lens_color(b),
            _ => {}
        }
    }
}

impl Document {
    /// Lenses that follow the fill remember its color, for when the object gets a gradient, a
    /// pattern or no fill. Done before every change.
    pub fn keep_lens_colors(&mut self) {
        for o in self.pages.iter_mut().flat_map(|p| p.layers.iter_mut()).flat_map(|l| l.objects.iter_mut()) {
            o.walk_mut(&mut |x| {
                if x.effects.lens.as_ref().is_some_and(|l| l.follow_fill) {
                    x.effects.lens = x.shown_lens();
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::{CornerType, ObjKind, RectShape};
    use crate::style::{Gradient, Style};
    use kurbo::{Affine, Point};

    const CYAN: Color = Color::rgb(0, 176, 240);
    const MAGENTA: Color = Color::rgb(237, 39, 144);
    const GREEN: Color = Color::rgb(0, 160, 60);
    /// The color a lens has without a fill to take it from.
    const BLUE: Color = Color::rgb(0x46, 0x82, 0xdc);

    fn square(id: u64, fill: Fill) -> Object {
        let r = RectShape { w: 100.0, h: 100.0, radii: [0.0; 4], corner: CornerType::default() };
        Object::new(id, ObjKind::Rect(r), Affine::translate((id as f64 * 200.0, 0.0)), Style { fill, ..Style::default() })
    }

    fn color(o: &Object) -> Color {
        o.shown_lens().unwrap().own_color().unwrap()
    }

    fn gradient() -> Fill {
        Fill::Gradient(Gradient::linear(Color::WHITE, Color::BLACK))
    }

    /// The lenses with a color of their own to share.
    const COLORED: [LensKind; 6] = [LensKind::ColorAdd, LensKind::ColorLimit, LensKind::CustomColorMap, LensKind::TintedGrayscale, LensKind::Transparency, LensKind::Wireframe];

    #[test]
    fn a_new_lens_has_the_color_of_the_fill_and_follows_it() {
        for kind in LensKind::ALL {
            let mut o = square(1, Fill::Solid(CYAN));
            o.new_lens(kind);
            assert_eq!(o.shown_lens().unwrap().own_color(), COLORED.contains(&kind).then_some(CYAN), "{kind:?}");
            o.style.fill = Fill::Solid(MAGENTA);
            assert_eq!(o.shown_lens().unwrap().own_color(), COLORED.contains(&kind).then_some(MAGENTA), "{kind:?}");
        }
    }

    #[test]
    fn without_a_uniform_fill_the_lens_keeps_the_color_it_had() {
        let mut doc = Document::new(500.0, 500.0);
        doc.pages[0].layers[0].objects.push(square(1, Fill::Solid(CYAN)));
        doc.find_mut(1).unwrap().new_lens(LensKind::Transparency);
        for fill in [gradient(), Fill::None] {
            doc.keep_lens_colors();
            doc.find_mut(1).unwrap().style.fill = Fill::Solid(MAGENTA);
            doc.keep_lens_colors();
            doc.find_mut(1).unwrap().style.fill = fill;
            doc.keep_lens_colors();
            assert_eq!(color(doc.find(1).unwrap()), MAGENTA);
            // another type of lens keeps it too, and a uniform fill is followed again
            doc.find_mut(1).unwrap().new_lens(LensKind::ColorAdd);
            assert_eq!(color(doc.find(1).unwrap()), MAGENTA);
            doc.find_mut(1).unwrap().style.fill = Fill::Solid(CYAN);
            assert_eq!(color(doc.find(1).unwrap()), CYAN);
        }
        // one that never had a color to take
        let mut o = square(2, gradient());
        o.new_lens(LensKind::Transparency);
        assert_eq!(color(&o), BLUE);
    }

    #[test]
    fn a_color_chosen_for_the_lens_is_the_fill_too() {
        let mut o = square(1, Fill::Solid(CYAN));
        o.new_lens(LensKind::ColorLimit);
        o.set_lens_color(GREEN);
        assert_eq!((color(&o), &o.style.fill), (GREEN, &Fill::Solid(GREEN)));
        // a gradient stays: only the lens changes
        o.style.fill = gradient();
        o.set_lens_color(MAGENTA);
        assert_eq!((color(&o), &o.style.fill), (MAGENTA, &gradient()));
        // a lens without a color leaves the fill alone
        let mut o = square(1, Fill::Solid(CYAN));
        o.new_lens(LensKind::Invert);
        o.set_lens_color(GREEN);
        assert_eq!(o.style.fill, Fill::Solid(CYAN));
    }

    #[test]
    fn lenses_of_older_drawings_keep_their_color() {
        // as version 0.7.1 saved it: a blue lens on a cyan square
        let mut o = square(1, Fill::Solid(CYAN));
        o.effects.lens = Some(LensEffect::new(LensKind::Transparency));
        let mut old = serde_json::to_value(&o).unwrap();
        assert!(old["effects"]["lens"].as_object_mut().unwrap().remove("follow_fill").is_some());
        let mut o: Object = serde_json::from_value(old).unwrap();
        assert_eq!(color(&o), BLUE);
        o.style.fill = Fill::Solid(MAGENTA);
        assert_eq!(color(&o), BLUE);
        // until it gets a color, or another type
        let mut other = o.clone();
        o.set_lens_color(GREEN);
        o.style.fill = Fill::Solid(CYAN);
        assert_eq!(color(&o), CYAN);
        other.new_lens(LensKind::ColorAdd);
        assert_eq!(color(&other), MAGENTA);
        // the lenses before that had even less
        for (json, kind, own) in [
            (r#"{"ColorAdd":{"r":1,"g":2,"b":3,"a":255}}"#, LensKind::ColorAdd, Some(Color::rgb(1, 2, 3))),
            (r#""Grayscale""#, LensKind::TintedGrayscale, Some(Color::WHITE)),
            (r#""Invert""#, LensKind::Invert, None),
            (r#"{"Magnify":3.0}"#, LensKind::Magnify, None),
            (r#"{"Brighten":20.0}"#, LensKind::Brighten, None),
        ] {
            let mut v = serde_json::to_value(square(1, Fill::Solid(CYAN))).unwrap();
            v["effects"]["lens"] = serde_json::from_str(json).unwrap();
            let l = serde_json::from_value::<Object>(v).unwrap().shown_lens().unwrap();
            assert_eq!((l.kind, l.own_color(), l.follow_fill), (kind, own, false), "{json}");
        }
        // and a new one is saved with what it follows
        let mut o = square(1, Fill::Solid(CYAN));
        o.new_lens(LensKind::Transparency);
        let back: Object = serde_json::from_value(serde_json::to_value(&o).unwrap()).unwrap();
        assert_eq!(back, o);
    }

    #[test]
    fn an_imported_lens_keeps_its_look() {
        // its color is the fill's: they are one, as in CorelDRAW
        let mut o = square(1, Fill::Solid(CYAN));
        o.import_lens(LensEffect { color: CYAN, ..LensEffect::new(LensKind::Transparency) });
        assert_eq!(color(&o), CYAN);
        o.style.fill = Fill::Solid(MAGENTA);
        assert_eq!(color(&o), MAGENTA);
        // a color of its own stays
        for fill in [Fill::Solid(CYAN), gradient(), Fill::None] {
            let mut o = square(1, fill);
            o.import_lens(LensEffect { color: GREEN, ..LensEffect::new(LensKind::Transparency) });
            assert_eq!(color(&o), GREEN);
            o.style.fill = Fill::Solid(MAGENTA);
            assert_eq!(color(&o), GREEN);
        }
    }

    #[test]
    fn a_copied_lens_brings_its_color() {
        let mut from = square(1, Fill::Solid(GREEN));
        from.new_lens(LensKind::Transparency);
        let mut to = square(2, Fill::Solid(CYAN));
        to.copy_lens(from.shown_lens());
        assert_eq!((color(&to), &to.style.fill), (GREEN, &Fill::Solid(GREEN)));
        // onto a gradient, and from a lens with a color of its own: the fill stays
        let mut to = square(2, gradient());
        to.copy_lens(from.shown_lens());
        assert_eq!((color(&to), &to.style.fill), (GREEN, &gradient()));
        from.effects.lens = Some(LensEffect::new(LensKind::Transparency));
        let mut to = square(2, Fill::Solid(CYAN));
        to.copy_lens(from.shown_lens());
        assert_eq!((color(&to), &to.style.fill), (BLUE, &Fill::Solid(CYAN)));
        // no lens takes the lens away
        to.copy_lens(None);
        assert_eq!(to.effects.lens, None);
    }

    #[test]
    fn a_change_leaves_the_rest_of_each_lens_alone() {
        let mut a = square(1, Fill::Solid(CYAN));
        a.new_lens(LensKind::Transparency);
        let mut b = square(2, Fill::Solid(GREEN));
        b.new_lens(LensKind::Transparency);
        b.effects.lens.as_mut().unwrap().rate = 20.0;
        let mut other = square(3, Fill::Solid(MAGENTA));
        other.new_lens(LensKind::ColorAdd);
        let mut plain = square(4, Fill::Solid(CYAN));
        let mut edit = |f: &dyn Fn(&mut LensEffect)| {
            let from = a.shown_lens().unwrap();
            let mut to = from.clone();
            f(&mut to);
            for o in [&mut a, &mut b, &mut other, &mut plain] {
                o.change_lens(&from, &to);
            }
            [&a, &b, &other].map(|o| o.shown_lens().unwrap())
        };
        // the viewpoint: each at its own center, then the same distance from the left
        let [la, lb, lo] = edit(&|l| l.viewpoint = Some(Point::new(250.0, 50.0)));
        assert_eq!([la.viewpoint, lb.viewpoint, lo.viewpoint], [Some(Point::new(250.0, 50.0)), Some(Point::new(450.0, 50.0)), Some(Point::new(650.0, 50.0))]);
        assert_eq!([la.color, lb.color, lo.color], [CYAN, GREEN, MAGENTA], "their colors stay");
        assert_eq!([la.rate, lb.rate, lo.rate], [50.0, 20.0, 50.0], "and their rates");
        let [la, lb, _] = edit(&|l| l.viewpoint.as_mut().unwrap().y = 80.0);
        assert_eq!([la.viewpoint, lb.viewpoint], [Some(Point::new(250.0, 80.0)), Some(Point::new(450.0, 80.0))]);
        // the options of every lens, whatever its type
        let [_, lb, lo] = edit(&|l| (l.remove_face, l.frozen, l.viewpoint) = (true, true, None));
        assert!([lb, lo].iter().all(|l| l.remove_face && l.frozen && l.viewpoint.is_none()));
        // the rate: only of the same type
        let [la, lb, lo] = edit(&|l| l.rate = 70.0);
        assert_eq!([la.rate, lb.rate, lo.rate], [70.0, 70.0, 50.0]);
        assert_eq!([la.color, lb.color, lo.color], [CYAN, GREEN, MAGENTA]);
        // the color, with the fills
        let red = Color::rgb(255, 0, 0);
        let [la, lb, lo] = edit(&|l| l.color = red);
        assert_eq!([la.color, lb.color, lo.color], [red, red, MAGENTA]);
        assert_eq!([&a.style.fill, &b.style.fill, &other.style.fill, &plain.style.fill], [&Fill::Solid(red), &Fill::Solid(red), &Fill::Solid(MAGENTA), &Fill::Solid(CYAN)]);
        assert_eq!(plain.effects.lens, None, "an object without a lens gets none");
    }

    #[test]
    fn the_outline_of_a_wireframe_goes_and_comes_back() {
        let mut o = square(1, Fill::Solid(CYAN));
        o.new_lens(LensKind::Wireframe);
        let on = o.shown_lens().unwrap();
        assert_eq!((on.outline, on.fill), (Some(CYAN), Some(Color::WHITE)));
        let off = LensEffect { outline: None, ..on.clone() };
        o.change_lens(&on, &off);
        assert_eq!(o.shown_lens().unwrap().outline, None);
        o.style.fill = Fill::Solid(GREEN);
        assert_eq!(o.shown_lens().unwrap().outline, None);
        o.change_lens(&off, &LensEffect { outline: Some(BLUE), ..off.clone() });
        assert_eq!((o.shown_lens().unwrap().outline, &o.style.fill), (Some(GREEN), &Fill::Solid(GREEN)));
    }
}
