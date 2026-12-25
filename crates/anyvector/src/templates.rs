//! The templates that come with AnyVector (#195): a gift voucher card and an empty card, both an A4
//! sheet folded once, and a sheet of four vouchers. They are drawn here and not read from files, so
//! both systems have them, and a drawing gets its texts in the interface language of that moment.

use crate::i18n::{lang, t, Lang};
use vector_core::document::ColorSettings;
use vector_core::kurbo::{Affine, BezPath, Point, Rect};
use vector_core::object::{CornerType, RectShape};
use vector_core::path::NodePath;
use vector_core::text::{CharFormat, TextAlign, TextObj};
use vector_core::{Color, Document, Fill, Guide, GuideKind, ObjKind, Object, Outline, Style, Unit};

/// A template that comes with the program. Its name and what the dialog says about it are in
/// English, as all texts of the interface.
pub struct BuiltIn {
    pub name: &'static str,
    pub about: &'static str,
    draw: fn() -> Document,
}

/// The category all of them are in.
pub const CATEGORY: &str = "Cards Invitations";

pub static ALL: [BuiltIn; 3] = [
    BuiltIn {
        name: "Gift Voucher Card",
        about: "Four A5 panels with a title and lines for the value, the names and the date. Print it on both sides of an A4 sheet, flipped on the short edge, and fold it once.",
        draw: voucher_card,
    },
    BuiltIn { name: "Folded Card", about: "Four empty A5 panels. Print it on both sides of an A4 sheet, flipped on the short edge, and fold it once.", draw: folded_card },
    BuiltIn { name: "4 Gift Vouchers", about: "Four A6 vouchers on one A4 sheet, with crop marks for the two cuts.", draw: voucher_sheet },
];

impl BuiltIn {
    /// A new drawing.
    pub fn document(&self) -> Document {
        (self.draw)()
    }

    /// The first page, `width` pixels wide, with the guidelines of the folds and cuts: they are all
    /// there is to see of the empty card. `color` are the settings a drawing made from it will have.
    pub fn picture(&self, width: f64, color: &ColorSettings) -> Option<egui::ColorImage> {
        let mut doc = self.document();
        let page = &mut doc.pages[0];
        let pixel = page.width / width;
        // each line fills one row or column of pixels
        let at = |v: f64| (v / pixel).floor() * pixel;
        for g in doc.master_guides.iter().filter(|g| g.color == MIDDLE) {
            let line = match g.kind {
                GuideKind::Vertical => Rect::new(at(g.pos.x), 0.0, at(g.pos.x) + pixel, page.height),
                _ => Rect::new(0.0, at(g.pos.y), page.width, at(g.pos.y) + pixel),
            };
            page.layers[0].objects.push(rect(line, 0.0, g.color));
        }
        let pm = vector_core::cms::with_settings(color, || {
            let _screen = vector_core::cms::on_screen();
            vector_render::render_page_image(&doc, 0, 72.0 / pixel, Some(Color::WHITE), None, true)
        })?;
        Some(egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data()))
    }
}

// ------------------------------------------------------------------------------------ the sheets

const MM: f64 = 72.0 / 25.4;
/// A4, landscape.
const W: f64 = 297.0 * MM;
const H: f64 = 210.0 * MM;
/// The artwork stays this far from the edges, the folds and the cuts: most printers leave the
/// edges of the paper white, and nobody folds or cuts exactly.
const MARGIN: f64 = 10.0 * MM;
/// The colors of the guidelines: the safe margins, and where the sheet is folded or cut.
const SAFE: Color = Color::rgb(0, 153, 255);
const MIDDLE: Color = Color::rgb(230, 0, 126);

/// Where there is room for artwork in column `c` and row `r` of a sheet of two columns and `rows` rows.
fn panel(c: usize, r: usize, rows: usize) -> Rect {
    let (w, h) = (W / 2.0, H / rows as f64);
    Rect::from_origin_size((c as f64 * w, r as f64 * h), (w, h)).inflate(-MARGIN, -MARGIN)
}

/// An A4 sheet of two columns and `rows` rows, with guidelines on every page. They are locked, so that
/// they stay where they are when the artwork is moved.
fn sheet(rows: usize) -> Document {
    let mut doc = Document::new(W, H);
    doc.settings.unit = Unit::Millimeters;
    let mut guide = |kind, x, y, color| doc.master_guides.push(Guide { locked: true, ..Guide::new(kind, Point::new(x, y), color) });
    for p in [panel(0, 0, rows), panel(1, 0, rows)] {
        guide(GuideKind::Vertical, p.x0, 0.0, SAFE);
        guide(GuideKind::Vertical, p.x1, 0.0, SAFE);
    }
    for r in 0..rows {
        guide(GuideKind::Horizontal, 0.0, panel(0, r, rows).y0, SAFE);
        guide(GuideKind::Horizontal, 0.0, panel(0, r, rows).y1, SAFE);
    }
    for r in 1..rows {
        guide(GuideKind::Horizontal, 0.0, H * r as f64 / rows as f64, MIDDLE);
    }
    guide(GuideKind::Vertical, W / 2.0, 0.0, MIDDLE);
    doc
}

/// The outside of the card is the first page, its inside the second.
fn folded_card() -> Document {
    let mut doc = sheet(1);
    doc.add_page(1, W, H);
    doc.pages[0].name = t("Back and Front");
    doc.pages[1].name = t("Inside Pages");
    doc
}

fn voucher_card() -> Document {
    let mut doc = folded_card();
    let front = panel(1, 0, 1);
    let mut cover = present(front);
    cover.push(text(&t("Gift Voucher"), TITLE, 40.0, front.width() * 0.86, TextAlign::Center, Point::new(front.center().x, front.y0 + front.height() * 0.7), LIGHT_GOLD));
    put(&mut doc, 0, cover);
    put(&mut doc, 1, form(front.inflate(-front.width() * 0.07, -front.height() * 0.2), 16.0));
    doc
}

fn voucher_sheet() -> Document {
    let mut doc = sheet(2);
    for (c, r) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        let p = panel(c, r, 2);
        let split = p.x0 + 38.0 * MM;
        put(&mut doc, 0, present(Rect { x1: split, ..p }));
        put(&mut doc, 0, form(Rect { x0: split + 8.0 * MM, ..p }, 12.0));
    }
    put(&mut doc, 0, vec![crop_marks()]);
    doc
}

/// Add objects to a page, on top of the others.
fn put(doc: &mut Document, page: usize, objects: Vec<Object>) {
    for mut o in objects {
        o.walk_mut(&mut |x| x.id = doc.new_id());
        doc.pages[page].layers[0].objects.push(o);
    }
}

// ----------------------------------------------------------------------------------- the artwork

/// Cyan, magenta, yellow and black: the vouchers are for printing.
type Inks = [f64; 4];
const RED: Inks = [20.0, 100.0, 75.0, 25.0];
const GOLD: Inks = [6.0, 22.0, 64.0, 0.0];
const DARK_GOLD: Inks = [15.0, 36.0, 85.0, 3.0];
const SHADE: Inks = [25.0, 50.0, 95.0, 14.0];
const LIGHT_GOLD: Inks = [3.0, 9.0, 32.0, 0.0];
const DARK: Inks = [0.0, 0.0, 0.0, 85.0];

/// Fonts that both systems have, on Linux as their twins from the Liberation fonts (and in place of
/// the ones in `text` from the Noto fonts).
const TITLE: &str = "Times New Roman";
const LABEL: &str = "Arial";

/// Half a bow, 50 wide, with the knot at 0, 0.
const TAIL: &str = "M -4 3 C -10 19 -20 33 -33 46 L -22 45 L -20 57 C -8 42 0 24 4 4 Z";
const LOOP: &str = "M 0 0 C -13 -21 -36 -36 -46 -27 C -55 -18 -50 13 -40 17 C -30 20 -12 9 0 0 Z";
const HOLLOW: &str = "M -9 -1 C -18 -14 -33 -23 -39 -17 C -44 -11 -41 6 -35 8 C -28 10 -17 4 -9 -1 Z";

fn ink(c: Inks) -> Color {
    Color::from_cmyk(c[0], c[1], c[2], c[3])
}

fn rect(r: Rect, radius: f64, color: Color) -> Object {
    let shape = RectShape { w: r.width(), h: r.height(), radii: [radius; 4], corner: CornerType::Round };
    Object::new(0, ObjKind::Rect(shape), Affine::translate(r.origin().to_vec2()), Style::filled(color))
}

/// Lines of `width` that aren't filled.
fn lines(path: &BezPath, width: f64, color: Inks) -> Object {
    let style = Style { fill: Fill::None, outline: Outline { width, color: Some(ink(color)), ..Default::default() }, ..Default::default() };
    Object::new(0, ObjKind::Path(NodePath::from_bez(path)), Affine::IDENTITY, style)
}

fn line(path: &mut BezPath, a: (f64, f64), b: (f64, f64)) {
    path.move_to(a);
    path.line_to(b);
}

/// A line of text whose baseline starts, or with `Center` has its middle, at `at`. It is smaller
/// than `size` in the languages in which it would be wider than `room`.
fn text(s: &str, font: &str, size: f64, room: f64, align: TextAlign, at: Point, color: Inks) -> Object {
    // these languages have fonts of their own: in a Latin font each letter would come from whatever font has it
    let font = match lang() {
        Lang::ZhCn => "Microsoft YaHei",
        Lang::ZhTw => "Microsoft JhengHei",
        Lang::JaJp => "Yu Gothic",
        _ => font,
    };
    // tagged with its language for the spell checker
    let format = CharFormat { font: font.into(), size, lang: lang().code().into(), ..Default::default() };
    let mut line = TextObj { align, ..TextObj::artistic(s, format) };
    let width = vector_core::text::layout(&line).bounds.width();
    if width > room {
        line.format.size = (size * room / width * 2.0).floor() / 2.0;
    }
    Object::new(0, ObjKind::Text(line), Affine::translate(at.to_vec2()), Style::filled(ink(color)))
}

/// Red paper with a golden ribbon and a bow around it.
fn present(r: Rect) -> Vec<Object> {
    let bow = (r.width() * 0.75).min(62.0 * MM);
    let knot = Point::new(r.center().x, r.y0 + r.height() * 0.36);
    let mut ribbon = vec![rect(Rect::from_center_size(knot, (r.width(), bow * 0.2)), 0.0, ink(DARK_GOLD))];
    for (half, color) in [(TAIL, DARK_GOLD), (LOOP, GOLD), (HOLLOW, SHADE)] {
        for side in [1.0, -1.0] {
            let place = Affine::translate(knot.to_vec2()) * Affine::scale_non_uniform(side * bow / 100.0, bow / 100.0);
            let path = place * BezPath::from_svg(half).unwrap_or_default();
            ribbon.push(Object::new(0, ObjKind::Path(NodePath::from_bez(&path)), Affine::IDENTITY, Style::filled(ink(color))));
        }
    }
    ribbon.push(rect(Rect::from_center_size(knot, (bow * 0.17, bow * 0.19)), bow * 0.05, ink(LIGHT_GOLD)));
    vec![rect(r, 2.0 * MM, ink(RED)), Object::new(0, ObjKind::Group(ribbon), Affine::IDENTITY, Style::default())]
}

/// The title and below it the lines to write on, evenly down to the bottom of `r`; `size` is the
/// size of the words at the start of the lines.
fn form(r: Rect, size: f64) -> Vec<Object> {
    let title = size * 2.2;
    let mut out = vec![text(&t("Gift Voucher"), TITLE, title, r.width(), TextAlign::Center, Point::new(r.center().x, r.y0 + title), RED)];
    // one text, so that it is translated as the words of a voucher
    let words = t("Value:\nTo:\nFrom:\nValid until:");
    let top = r.y0 + title * 1.3;
    let step = (r.y1 - top) / words.lines().count() as f64;
    for (k, word) in words.lines().enumerate() {
        let y = top + step * (k + 1) as f64;
        let mut path = BezPath::new();
        line(&mut path, (r.x0, y), (r.x1, y));
        out.push(lines(&path, 0.5, DARK_GOLD));
        out.push(text(word, LABEL, size, r.width() * 0.6, TextAlign::Left, Point::new(r.x0, y - size * 0.4), DARK));
    }
    out
}

/// Where to cut the sheet of four: at the middle of each edge, and where the cuts cross. The marks
/// are on the lines of the cuts, so nothing of them is left on the vouchers but a trace at the edge.
fn crop_marks() -> Object {
    let (x, y, long, short) = (W / 2.0, H / 2.0, MARGIN, MARGIN / 2.0);
    let mut path = BezPath::new();
    line(&mut path, (x, 0.0), (x, long));
    line(&mut path, (x, H - long), (x, H));
    line(&mut path, (0.0, y), (long, y));
    line(&mut path, (W - long, y), (W, y));
    line(&mut path, (x, y - short), (x, y + short));
    line(&mut path, (x - short, y), (x + short, y));
    let mut o = lines(&path, 0.25, [0.0, 0.0, 0.0, 100.0]);
    o.name = t("Crop marks");
    o.locked = true;
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use vector_core::kurbo::Shape as _;

    fn mm(v: f64) -> f64 {
        (v / MM * 100.0).round() / 100.0
    }

    /// Where a drawing has guidelines, in millimeters: down the page, across it, and at the folds and cuts.
    fn guides(doc: &Document) -> [Vec<f64>; 3] {
        let at = |g: &Guide| mm(if g.kind == GuideKind::Vertical { g.pos.x } else { g.pos.y });
        let pick = |keep: &dyn Fn(&Guide) -> bool| {
            let mut v: Vec<f64> = doc.master_guides.iter().filter(|g| keep(g)).map(at).collect();
            v.sort_by(f64::total_cmp);
            v
        };
        [pick(&|g| g.kind == GuideKind::Vertical), pick(&|g| g.kind == GuideKind::Horizontal), pick(&|g| g.color == MIDDLE)]
    }

    #[test]
    fn sheets_have_guidelines_at_the_folds_the_cuts_and_the_margins() {
        for b in &ALL {
            let doc = b.document();
            assert!(doc.pages.iter().all(|p| (mm(p.width), mm(p.height)) == (297.0, 210.0)), "{}", b.name);
            assert!(doc.settings.show_guides && doc.master_guides.iter().all(|g| g.locked) && doc.settings.unit == Unit::Millimeters);
            let (pages, across, folds): (_, &[f64], &[f64]) = if b.name == "4 Gift Vouchers" { (1, &[10.0, 95.0, 105.0, 115.0, 200.0], &[105.0, 148.5]) } else { (2, &[10.0, 200.0], &[148.5]) };
            assert_eq!((doc.pages.len(), guides(&doc)), (pages, [vec![10.0, 138.5, 148.5, 158.5, 287.0], across.to_vec(), folds.to_vec()]), "{}", b.name);
        }
    }

    /// In every language the vouchers have their title and four lines to fill in, the artwork stays
    /// inside the safe margins (only the crop marks are on the cuts), and the texts are tagged with
    /// the language they are in.
    #[test]
    fn vouchers_are_whole_in_every_language() {
        for l in Lang::ALL {
            crate::i18n::set_lang(l);
            for b in &ALL {
                let what = format!("{} in {}", b.name, l.code());
                let doc = b.document();
                let rows = if b.name == "4 Gift Vouchers" { 2 } else { 1 };
                let room: Vec<Rect> = (0..rows).flat_map(|r| [panel(0, r, rows), panel(1, r, rows)]).map(|r| r.inflate(0.5, 0.5)).collect();
                let (mut ids, mut texts) = (std::collections::HashSet::new(), vec![]);
                for o in doc.pages.iter().flat_map(|p| p.all_objects()) {
                    o.walk(&mut |x| assert!(x.id > 0 && ids.insert(x.id), "{what}"));
                    // (of a text the letters, not its line)
                    let r = if matches!(o.kind, ObjKind::Text(_)) { o.world_path().bounding_box() } else { o.bounds() };
                    let marks = o.name == t("Crop marks");
                    assert!(marks || room.iter().any(|p| p.union(r) == *p), "{what}: {} at {r:?}", o.display_name());
                    if let ObjKind::Text(text) = &o.kind {
                        assert_eq!(text.format.lang, l.code());
                        assert_eq!(crate::spell::lang_of(&text.format.lang), l.code(), "{what}: checked in another language");
                        assert!(text.format.size >= 12.0, "{what}: {} is too small", text.content);
                        texts.push(text.content.clone());
                    }
                }
                let words = t("Value:\nTo:\nFrom:\nValid until:");
                let words: Vec<String> = words.lines().map(String::from).collect();
                assert_eq!(words.len(), 4, "{what}");
                let count = |s: &String| texts.iter().filter(|x| *x == s).count();
                let (titles, forms) = [(2, 1), (0, 0), (4, 4)][ALL.iter().position(|x| x.name == b.name).unwrap()];
                assert_eq!(count(&t("Gift Voucher")), titles, "{what}");
                assert!(words.iter().all(|w| count(w) == forms) && texts.len() == titles + 4 * forms, "{what}: {texts:?}");
            }
        }
    }

    /// The texts are made in the language of that moment and are the user's from then on.
    #[test]
    fn a_drawing_keeps_the_language_it_was_made_in() {
        let marks = |doc: &Document| doc.pages[0].all_objects().find(|o| o.locked).map(|o| o.name.clone());
        crate::i18n::set_lang(Lang::DeDe);
        let german = ALL[2].document();
        crate::i18n::set_lang(Lang::EnUs);
        assert_eq!((marks(&german).as_deref(), marks(&ALL[2].document()).as_deref()), (Some("Schnittmarken"), Some("Crop marks")));
    }

    #[test]
    fn a_drawing_is_the_same_after_saving() {
        let look = |d: &Document| (0..d.pages.len()).map(|p| (d.pages[p].name.clone(), vector_render::render_page_image(d, p, 50.0, None, None, true).map(|pm| pm.data().to_vec()))).collect::<Vec<_>>();
        let dir = std::env::temp_dir().join(format!("anyvector-templates-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (k, b) in ALL.iter().enumerate() {
            let (doc, file) = (b.document(), dir.join(format!("{k}.cdr")));
            vector_io::cdr::save(&doc, &file, &Default::default()).unwrap();
            let back = vector_io::open(&file).unwrap();
            assert_eq!(back.master_guides, doc.master_guides, "{}", b.name);
            assert!(look(&back) == look(&doc), "{}", b.name);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The pictures in the list: a page with something on it, as large as asked for.
    #[test]
    fn every_template_has_a_picture() {
        for b in &ALL {
            let picture = b.picture(95.0, &ColorSettings::default()).unwrap();
            assert_eq!(picture.size, [95, 67], "{}", b.name);
            let fold = picture.pixels[33 * 95 + 47];
            assert!(fold.r() > 200 && fold.g() < 60, "{}: {fold:?}", b.name);
            let empty = picture.pixels.iter().filter(|p| **p == egui::Color32::WHITE).count();
            assert_eq!(empty == 95 * 67 - 67, b.name == "Folded Card", "{}: {empty}", b.name);
        }
    }
}
