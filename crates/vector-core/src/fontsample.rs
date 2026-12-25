//! What a font list shows of a font: its name in its own letters, or a few of its characters when
//! it can't write its name (symbols, or letters of another script only).
//!
//! Drawn away from the font database, which keeps every face it has drawn with in memory: for a
//! list of all the installed fonts that would be all their files. Here the font's file is only
//! open while its sample is made, on whatever thread that is.

use kurbo::{Affine, BezPath, Rect, Shape};

/// The outlines of a font's sample: for a text size of 1, y down, the baseline at 0.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    /// The font's name, or else a few of its characters. Never empty.
    pub path: BezPath,
    /// `path` is the name.
    pub own: bool,
    /// The font's name in another writing ("思源宋体 CN"), when the font can draw it.
    pub also: Option<BezPath>,
}

/// The letters a font without Latin ones is known by, tried in this order.
const LETTERS: &[&str] = &["永あア", "あア", "한글", "漢字", "汉字", "אבג", "ابج", "अआइ", "กขค", "АБВ", "ΑΒΓ"];

/// The sample of the font `face`, called `name`, and `also` in other languages. None for a font
/// with nothing to show (no outlines: bitmaps only).
pub fn sample(face: &fontdb::FaceInfo, name: &str, also: &[String]) -> Option<Sample> {
    let mut db = fontdb::Database::new();
    let id = db.push_face_info(face.clone());
    db.with_face_data(id, |data, index| {
        let f = rustybuzz::Face::from_slice(data, index)?;
        let line = |text: &str| line(&f, text);
        let symbols = is_symbol(&f);
        let also = if symbols { None } else { also.iter().filter(|a| !a.is_ascii()).find_map(|a| line(a)) };
        if let Some(path) = line(name).filter(|_| !symbols) {
            return Some(Sample { path, own: true, also });
        }
        let path = LETTERS.iter().filter(|_| !symbols).find_map(|t| line(t)).or_else(|| first_characters(&f))?;
        Some(Sample { path, own: false, also })
    })?
}

/// A font of pictures: it says so, or its characters aren't Unicode's.
fn is_symbol(face: &ttf_parser::Face) -> bool {
    let os2 = face.raw_face().table(ttf_parser::Tag::from_bytes(b"OS/2")).unwrap_or_default();
    let pictures = os2.get(32) == Some(&5);
    // the code pages the font is for: the symbol one (bit 31) and none of the others
    let pages = os2.get(78..82).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let unicode = face.tables().cmap.is_some_and(|c| c.subtables.into_iter().any(|s| s.is_unicode()));
    pictures || pages == 0x8000_0000 || !unicode
}

/// The glyph a font has for a character. A symbol font (Wingdings) has its pictures at U+F020 to
/// U+F0FF, and text in it has the plain characters, as in Windows: the smiley is "J".
pub fn glyph_index(face: &ttf_parser::Face, c: char) -> Option<ttf_parser::GlyphId> {
    let symbol = || {
        let mut maps = face.tables().cmap?.subtables.into_iter().filter(|s| s.platform_id == ttf_parser::PlatformId::Windows && s.encoding_id == 0);
        maps.find_map(|s| s.glyph_index(c as u32).or_else(|| s.glyph_index(symbol_code(c)?)))
    };
    face.glyph_index(c).or_else(symbol).filter(|g| g.0 != 0)
}

/// Where a symbol font has the picture for a character: by the character's code in Windows'
/// Western code page.
pub fn symbol_code(c: char) -> Option<u32> {
    let mut utf8 = [0; 4];
    let (bytes, _, missing) = encoding_rs::WINDOWS_1252.encode(c.encode_utf8(&mut utf8));
    bytes.first().filter(|b| !missing && **b >= 0x20).map(|b| 0xF000 + *b as u32)
}

/// `text` in the font; None when it lacks one of its characters or has no outlines.
fn line(face: &rustybuzz::Face, text: &str) -> Option<BezPath> {
    if text.trim().is_empty() || !text.chars().all(|c| c.is_whitespace() || glyph_index(face, c).is_some()) {
        return None;
    }
    let mut buffer = rustybuzz::UnicodeBuffer::new();
    buffer.push_str(text);
    let glyphs = rustybuzz::shape(face, &[], buffer);
    let mut path = BezPath::new();
    let mut x = 0.0;
    for (g, p) in glyphs.glyph_infos().iter().zip(glyphs.glyph_positions()) {
        glyph(face, ttf_parser::GlyphId(g.glyph_id as u16), x + p.x_offset as f64, -p.y_offset as f64, &mut path);
        x += p.x_advance as f64;
    }
    scaled(face, path)
}

/// The first few characters of the font that have a shape, side by side.
fn first_characters(face: &rustybuzz::Face) -> Option<BezPath> {
    let mut codes = vec![];
    for s in face.tables().cmap?.subtables.into_iter().filter(|s| s.platform_id != ttf_parser::PlatformId::Macintosh) {
        s.codepoints(|c| codes.push(c));
    }
    codes.sort_unstable();
    codes.dedup();
    let mut path = BezPath::new();
    let (mut x, mut n) = (0.0, 0);
    for c in codes.into_iter().filter(|c| *c > 0x20 && *c != 0xF020) {
        let Some(g) = char::from_u32(c).and_then(|c| glyph_index(face, c)) else { continue };
        if !glyph(face, g, x, 0.0, &mut path) {
            continue;
        }
        let upem = face.units_per_em() as f64;
        x += face.glyph_hor_advance(g).map_or(upem, |a| a as f64) + upem * 0.15;
        n += 1;
        if n == 5 {
            break;
        }
    }
    scaled(face, path)
}

/// Add a glyph's outline to `path`, in font units, y down; false when it has none.
fn glyph(face: &ttf_parser::Face, g: ttf_parser::GlyphId, x: f64, y: f64, path: &mut BezPath) -> bool {
    let mut b = crate::text::OutlineBuilder(BezPath::new());
    face.outline_glyph(g, &mut b);
    path.extend((Affine::translate((x, y)) * b.0.clone()).iter());
    !b.0.is_empty()
}

fn scaled(face: &ttf_parser::Face, path: BezPath) -> Option<BezPath> {
    let upem = face.units_per_em() as f64;
    let path = Affine::scale(1.0 / upem) * path;
    let ink: Rect = path.bounding_box();
    (!path.is_empty() && ink.width() > 0.0 && ink.height() > 0.0).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fontnames::made_up::{self, windows, FONT};

    fn face(data: Vec<u8>) -> fontdb::FaceInfo {
        let mut db = fontdb::Database::new();
        db.load_font_data(data);
        let f = db.faces().next().unwrap().clone();
        f
    }

    /// Selawik with one table changed: its characters or what it is for.
    fn changed(tag: &[u8; 4], change: impl Fn(&mut Vec<u8>)) -> Vec<u8> {
        made_up::with_table(&made_up::font(&[windows(0x409, 1, "Made Up"), windows(0x409, 6, "MadeUp")]), tag, change)
    }

    #[test]
    fn a_name_is_drawn_in_its_own_letters() {
        let s = sample(&face(FONT.to_vec()), "Selawik", &["思源".to_string()]).unwrap();
        assert!(s.own);
        assert_eq!(s.also, None, "Selawik has no Chinese letters");
        let ink = s.path.bounding_box();
        // a size of 1: capitals about 0.7 high, on the baseline
        assert!((0.6..0.85).contains(&-ink.y0) && ink.y1 < 0.1, "{ink:?}");
        assert!((2.5..5.0).contains(&ink.width()), "{ink:?}");
    }

    #[test]
    fn a_font_that_cannot_write_its_name_shows_its_characters() {
        // a name in letters it lacks
        let s = sample(&face(FONT.to_vec()), "宋体", &[]).unwrap();
        assert!(!s.own);
        let greek = sample(&face(FONT.to_vec()), "ΑΒΓ", &[]).map(|s| s.own);
        assert!(greek.is_some());
        // a font of pictures says so in its PANOSE number or its code pages
        for symbols in [changed(b"OS/2", |t| t[32] = 5), changed(b"OS/2", |t| t[78..82].copy_from_slice(&[0x80, 0, 0, 0]))] {
            let s = sample(&face(symbols), "Made Up", &[]).unwrap();
            assert!(!s.own);
            assert!(s.path.bounding_box().width() > 1.0);
        }
    }

    /// Wingdings and the like: the pictures are at U+F0xx, and the text has the plain letters.
    #[test]
    fn a_symbol_font_shows_its_pictures() {
        let data = made_up::symbols();
        let f = ttf_parser::Face::parse(&data, 0).unwrap();
        assert_eq!(f.glyph_index('A'), None);
        let a = glyph_index(&f, 'A').unwrap();
        assert_eq!(glyph_index(&f, '\u{F041}'), Some(a));
        assert_ne!(glyph_index(&f, 'B'), Some(a));
        // by its code in Windows' Western code page
        assert_eq!(glyph_index(&f, '€'), glyph_index(&f, '\u{F080}'));
        assert!(glyph_index(&f, '€').is_some());
        assert_eq!(glyph_index(&f, 'Ā'), None);
        assert!(!sample(&face(data.clone()), "Made Up Symbols", &[]).unwrap().own);
        // text in it has them too, where it showed the letters of another font
        let mut db = fontdb::Database::new();
        db.load_font_data(FONT.to_vec());
        db.load_font_data(made_up::font(&[windows(0x409, 1, "Segoe UI"), windows(0x409, 6, "SegoeUI")]));
        db.load_font_data(data);
        let mut db = crate::text::FontDb::with_equivalents(db, false);
        let text = |font: &str, db: &mut crate::text::FontDb| {
            let t = crate::text::TextObj::artistic("AB€", crate::text::CharFormat { font: font.into(), size: 100.0, ..Default::default() });
            crate::text::layout_with(db, &t)
        };
        let symbols = db.query("Made Up Symbols", false, false).unwrap();
        let lay = text("Made Up Symbols", &mut db);
        assert_eq!(lay.glyphs.len(), 3);
        assert!(lay.glyphs.iter().all(|g| !g.path.is_empty()));
        assert_eq!(db.loaded(), [symbols].into(), "no other font lent its letters");
        // fonts tried and left don't stay in memory
        let keep = db.loaded();
        text("Selawik", &mut db);
        assert_eq!(db.loaded().len(), 2);
        db.unload_all_but(&keep);
        assert_eq!(db.loaded(), keep);
        assert_eq!(text("Selawik", &mut db).glyphs.len(), 3);
    }
}
