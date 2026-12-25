//! The names a font file gives its faces.
//!
//! A drawing names a font as the system it was made on did: by its family name in that system's
//! language ("思源宋体 CN" where an English one lists "Source Han Serif CN"), or by the name of
//! one face. fontdb keeps the family names it files a face under, in Unicode records only; here
//! are all the names, in every language, also the ones old East Asian fonts have only in their
//! country's code page or as the Macintosh wrote them.

use encoding_rs::Encoding;
use ttf_parser::name_id;
use ttf_parser::PlatformId;

pub use ttf_parser::Language;

/// One name of a face.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaceName {
    pub kind: Kind,
    pub text: String,
    pub language: Language,
}

/// What a name names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The family with all its weights and widths (name id 16, or 21 without optical sizes).
    Typographic,
    /// The family as older programs and Windows list it, a name for each weight and width
    /// ("Segoe UI Semibold", name id 1).
    Family,
    /// One face ("Arial Bold", name id 4).
    Full,
    /// One face, as printers name it ("Arial-BoldMT", name id 6).
    PostScript,
}

impl FaceName {
    pub fn english(&self) -> bool {
        self.language.primary_language() == "English"
    }
}

/// The names of face `index` of a font file, without the padding some have and in the file's
/// order. Only the name table is read, so this is quick for a whole folder of fonts.
pub fn face_names(data: &[u8], index: u32) -> Vec<FaceName> {
    fn table(data: &[u8], index: u32) -> Option<ttf_parser::name::Table<'_>> {
        let raw = ttf_parser::RawFace::parse(data, index).ok()?;
        ttf_parser::name::Table::parse(raw.table(ttf_parser::Tag::from_bytes(b"name"))?)
    }
    let Some(table) = table(data, index) else { return vec![] };
    let mut out: Vec<FaceName> = vec![];
    let mut push = |kind: Kind, text: &str, language: Language| {
        let text = crate::fontsub::undecorated(text);
        if !text.is_empty() && !out.iter().any(|n| n.kind == kind && n.text == text && n.language == language) {
            out.push(FaceName { kind, text: text.to_string(), language });
        }
    };
    for n in table.names {
        let kind = match n.name_id {
            name_id::TYPOGRAPHIC_FAMILY | name_id::WWS_FAMILY => Kind::Typographic,
            name_id::FAMILY => Kind::Family,
            name_id::FULL_NAME | name_id::COMPATIBLE_FULL => Kind::Full,
            name_id::POST_SCRIPT_NAME => Kind::PostScript,
            _ => continue,
        };
        let Some(text) = decode(&n) else { continue };
        // the Macintosh's Roman records are all called English, whatever they hold; Windows' have
        // the same names right
        let roman = (n.platform_id, n.encoding_id) == (PlatformId::Macintosh, 0) && !text.is_ascii();
        if roman && table.names.into_iter().any(|w| w.platform_id == PlatformId::Windows && w.name_id == n.name_id) {
            continue;
        }
        let language = if roman { Language::Unknown } else { n.language() };
        push(kind, &text, language);
        // the family with the face's style is a full name too, in languages that give none
        if n.name_id == name_id::TYPOGRAPHIC_FAMILY {
            let style = table.names.into_iter().find(|s| s.name_id == name_id::TYPOGRAPHIC_SUBFAMILY && (s.platform_id, s.encoding_id, s.language_id) == (n.platform_id, n.encoding_id, n.language_id));
            if let Some(style) = style.and_then(|s| decode(&s)) {
                push(Kind::Full, &format!("{} {}", text.trim(), style.trim()), language);
            }
        }
    }
    out
}

/// The text of a name record: Unicode in most, else the code page of the record's script.
fn decode(n: &ttf_parser::name::Name<'_>) -> Option<String> {
    let page: &'static Encoding = match (n.platform_id, n.encoding_id) {
        (PlatformId::Unicode, _) | (PlatformId::Windows, 0 | 1 | 10) | (PlatformId::Iso, 1) => return utf16(n.name),
        (PlatformId::Windows, 2) | (PlatformId::Macintosh, 1) => encoding_rs::SHIFT_JIS,
        (PlatformId::Windows, 3) | (PlatformId::Macintosh, 25) => encoding_rs::GBK,
        (PlatformId::Windows, 4) | (PlatformId::Macintosh, 2) => encoding_rs::BIG5,
        (PlatformId::Windows, 5) | (PlatformId::Macintosh, 3) => encoding_rs::EUC_KR,
        (PlatformId::Macintosh, 7) => encoding_rs::X_MAC_CYRILLIC,
        // some East Asian fonts call the record Roman and only give its language
        (PlatformId::Macintosh, 0) => match n.language_id {
            11 => encoding_rs::SHIFT_JIS,
            19 => encoding_rs::BIG5,
            23 => encoding_rs::EUC_KR,
            33 => encoding_rs::GBK,
            _ => encoding_rs::MACINTOSH,
        },
        _ => return None,
    };
    // Windows writes the one-byte characters of these records in two bytes, the first one zero
    let bytes: Vec<u8> = n.name.iter().copied().filter(|b| *b != 0).collect();
    if page == encoding_rs::MACINTOSH && !bytes.is_ascii() {
        // Japanese in a Roman record, mostly Japanese letters when it is read as such
        let (text, bad) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(&bytes);
        let japanese = text.chars().filter(|c| matches!(*c as u32, 0x3000..=0x9FFF | 0xFF01..=0xFF5E)).count();
        if !bad && japanese >= 2 && japanese * 2 >= text.chars().count() {
            return Some(text.into_owned());
        }
    }
    let (text, bad) = page.decode_without_bom_handling(&bytes);
    let odd = |c: char| !(c.is_alphanumeric() || c.is_whitespace() || "-_.,()&+'/".contains(c));
    if !bad && (page == encoding_rs::MACINTOSH || !text.chars().any(odd)) {
        return Some(text.into_owned());
    }
    // and some are Unicode whatever the record says
    utf16(n.name)
}

fn utf16(b: &[u8]) -> Option<String> {
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
    String::from_utf16(&units).ok()
}

/// Font files made up for tests: a bundled font under other names.
#[cfg(test)]
pub(crate) mod made_up {
    /// Selawik, bundled with the app: a real font to give made-up names.
    pub const FONT: &[u8] = include_bytes!("../../anyvector/assets/fonts/selawk.ttf");

    /// A name record: (platform, encoding, language, name id, the bytes).
    pub type Record = (u16, u16, u16, u16, Vec<u8>);

    /// A Windows Unicode record.
    pub fn windows(language: u16, id: u16, text: &str) -> Record {
        (3, 1, language, id, text.encode_utf16().flat_map(|u| u.to_be_bytes()).collect())
    }

    /// [`FONT`] with `names` for its name table.
    pub fn font(names: &[Record]) -> Vec<u8> {
        let be16 = |v: usize| (v as u16).to_be_bytes();
        let mut names = names.to_vec();
        names.sort();
        let (mut records, mut pool) = (vec![], vec![]);
        for (platform, encoding, language, id, text) in &names {
            for v in [*platform as usize, *encoding as usize, *language as usize, *id as usize, text.len(), pool.len()] {
                records.extend(be16(v));
            }
            pool.extend_from_slice(text);
        }
        let mut table = vec![];
        for v in [0, names.len(), 6 + 12 * names.len()] {
            table.extend(be16(v));
        }
        table.extend(records);
        table.extend(pool);
        with_table(FONT, b"name", |t| *t = table.clone())
    }

    /// A font with one of its tables changed: the other tables as they are, the new one at the end.
    pub fn with_table(font: &[u8], tag: &[u8; 4], change: impl Fn(&mut Vec<u8>)) -> Vec<u8> {
        let at = |i: usize| 12 + 16 * i;
        let u32_at = |i: usize| u32::from_be_bytes(font[i..i + 4].try_into().unwrap()) as usize;
        let count = u16::from_be_bytes([font[4], font[5]]) as usize;
        let i = (0..count).find(|&i| &font[at(i)..at(i) + 4] == tag).unwrap();
        let (from, len) = (u32_at(at(i) + 8), u32_at(at(i) + 12));
        let mut table = font[from..from + len].to_vec();
        change(&mut table);
        let mut out = font.to_vec();
        out.resize(out.len().next_multiple_of(4), 0);
        let offset = out.len() as u32;
        out[at(i) + 8..at(i) + 12].copy_from_slice(&offset.to_be_bytes());
        out[at(i) + 12..at(i) + 16].copy_from_slice(&(table.len() as u32).to_be_bytes());
        out.extend(table);
        out
    }

    /// [`FONT`] as a symbol font called "Made Up Symbols": its "A", "B" and the euro sign are the
    /// pictures at U+F041, U+F042 and U+F080 (the euro's code in Windows' Western code page).
    pub fn symbols() -> Vec<u8> {
        let face = ttf_parser::Face::parse(FONT, 0).unwrap();
        let map = [(0xF041u16, 'A'), (0xF042, 'B'), (0xF080, '€')].map(|(code, c)| (code, face.glyph_index(c).unwrap().0));
        // a cmap with one map, for Windows symbols, in format 4: a segment for each picture and
        // the last one the format asks for
        let segments: Vec<(u16, u16)> = map.iter().map(|(code, glyph)| (*code, glyph.wrapping_sub(*code))).chain([(0xFFFF, 1)]).collect();
        let n = segments.len() as u16;
        let mut words: Vec<u16> = vec![0, 1, 3, 0, 0, 12, 4, 16 + 8 * n, 0, 2 * n, 0, 0, 0];
        words.extend(segments.iter().map(|s| s.0));
        words.push(0);
        words.extend(segments.iter().map(|s| s.0));
        words.extend(segments.iter().map(|s| s.1));
        words.extend(segments.iter().map(|_| 0));
        let cmap: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
        with_table(&font(&[windows(0x409, 1, "Made Up Symbols"), windows(0x409, 6, "MadeUpSymbols")]), b"cmap", |t| *t = cmap.clone())
    }

    /// Source Han Serif CN as its files name it: the regular weight, and the heavy one, which
    /// Windows lists as a family of its own.
    pub fn source_han_serif_cn(heavy: bool) -> Vec<u8> {
        let (en, zh) = (0x0409, 0x0804);
        font(&if heavy {
            vec![
                windows(en, 1, "Source Han Serif CN Heavy"),
                windows(en, 2, "Regular"),
                windows(en, 4, "Source Han Serif CN Heavy"),
                windows(en, 6, "SourceHanSerifCN-Heavy"),
                windows(en, 16, "Source Han Serif CN"),
                windows(en, 17, "Heavy"),
                windows(zh, 1, "思源宋体 CN Heavy"),
                windows(zh, 16, "思源宋体 CN"),
                windows(zh, 17, "Heavy"),
            ]
        } else {
            vec![
                windows(en, 1, "Source Han Serif CN"),
                windows(en, 2, "Regular"),
                windows(en, 4, "Source Han Serif CN"),
                windows(en, 6, "SourceHanSerifCN-Regular"),
                windows(zh, 1, "思源宋体 CN"),
                windows(zh, 4, "思源宋体 CN"),
            ]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::made_up::*;
    use super::*;

    fn texts(data: &[u8]) -> Vec<(Kind, String, bool)> {
        face_names(data, 0).into_iter().map(|n| (n.kind, n.text.clone(), n.english())).collect()
    }

    #[test]
    fn a_face_has_its_names_in_every_language() {
        let names = texts(&source_han_serif_cn(true));
        for want in [
            (Kind::Family, "Source Han Serif CN Heavy", true),
            (Kind::Typographic, "Source Han Serif CN", true),
            (Kind::Full, "Source Han Serif CN Heavy", true),
            (Kind::PostScript, "SourceHanSerifCN-Heavy", true),
            (Kind::Family, "思源宋体 CN Heavy", false),
            (Kind::Typographic, "思源宋体 CN", false),
            // from the family and the style: the font has no Chinese full name
            (Kind::Full, "思源宋体 CN Heavy", false),
        ] {
            assert!(names.contains(&(want.0, want.1.to_string(), want.2)), "{want:?} in {names:?}");
        }
        assert!(texts(FONT).contains(&(Kind::Family, "Selawik".into(), true)));
        assert!(face_names(b"not a font", 0).is_empty());
    }

    /// The records of old fonts: Windows' for a code page, with one-byte characters in two bytes,
    /// the Macintosh's, and Unicode under another label.
    #[test]
    fn names_in_code_pages_are_read() {
        let page = |e: &'static Encoding, s: &str| e.encode(s).0.into_owned();
        // "方正A" as Windows wrote it for GBK: the letter after a zero byte
        let mut padded = page(encoding_rs::GBK, "方正");
        padded.extend([0, b'A']);
        let data = font(&[
            (3, 3, 0x0804, 1, padded),
            (1, 25, 33, 4, page(encoding_rs::GBK, "汉仪旗黑")),
            (1, 1, 11, 1, page(encoding_rs::SHIFT_JIS, "新ゴ")),
            (1, 2, 19, 1, page(encoding_rs::BIG5, "儷宋")),
            (1, 3, 23, 1, page(encoding_rs::EUC_KR, "나눔명조")),
            // Roman by its encoding, simplified Chinese by its language
            (3, 10, 0x0411, 1, windows(0, 0, "游明朝").4),
            (3, 4, 0x0404, 4, windows(0, 0, "標楷體").4),
        ]);
        let names = texts(&data);
        for want in ["方正A", "汉仪旗黑", "新ゴ", "儷宋", "나눔명조", "游明朝", "標楷體"] {
            assert!(names.iter().any(|(_, t, english)| t == want && !english), "{want} in {names:?}");
        }
        // Roman records: Chinese by the language, Japanese with no hint at all, and Roman ones;
        // they say English whatever they hold
        let roman = |id: u16, language: u16, text: Vec<u8>| -> Record { (1, 0, language, id, text) };
        let data = font(&[
            roman(1, 0, b"Plain".to_vec()),
            roman(1, 33, page(encoding_rs::GBK, "华文行楷")),
            roman(4, 0, b"Caf\x8e Fran\x8dais".to_vec()),
            roman(16, 0, page(encoding_rs::SHIFT_JIS, "ＤＦ特太ゴシック体")),
        ]);
        let names = texts(&data);
        for (want, english) in [("Plain", true), ("华文行楷", false), ("Café Français", false), ("ＤＦ特太ゴシック体", false)] {
            assert!(names.iter().any(|(_, t, e)| t == want && *e == english), "{want} in {names:?}");
        }
        // Windows' record is the one to trust when there is one
        let data = font(&[roman(1, 0, page(encoding_rs::SHIFT_JIS, "ＤＦPOP1体W9")), windows(0x411, 1, "ＤＦPOP1体W9")]);
        assert_eq!(texts(&data), [(Kind::Family, "ＤＦPOP1体W9".to_string(), false)]);
    }
}
