//! Chinese, Japanese and Korean fonts by their names.
//!
//! A drawing keeps a font's name only. When an East Asian font isn't installed, its name still
//! tells the letters it has and whether they are serif ones ("思源宋体 CN": simplified Chinese,
//! serif), so a font of the same kind can stand in for it. Data and name rules only, as in
//! `fontsub`: `FontDb::resolve` in `text.rs` uses them.

use crate::fontsub::squeeze;

/// The letters an East Asian font is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Letters {
    /// Simplified Chinese (mainland China, Singapore).
    Simplified,
    /// Traditional Chinese (Taiwan, Hong Kong).
    Traditional,
    Japanese,
    Korean,
}

/// What an East Asian font's name says of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EastAsian {
    pub letters: Letters,
    /// Song, Ming, Mincho, Batang and brush styles; Hei, Gothic and round ones aren't.
    pub serif: bool,
}

/// The regions (and old character sets) East Asian fonts end their names with, and whether the
/// word alone says so: "SC" is also small capitals ("Playfair Display SC").
const REGIONS: &[(&str, Letters, bool)] = &[
    ("SC", Letters::Simplified, false),
    ("CN", Letters::Simplified, true),
    ("GB", Letters::Simplified, false),
    ("GBK", Letters::Simplified, true),
    ("GB2312", Letters::Simplified, true),
    ("GB18030", Letters::Simplified, true),
    ("TC", Letters::Traditional, true),
    ("TW", Letters::Traditional, true),
    ("HK", Letters::Traditional, true),
    ("HC", Letters::Traditional, false),
    ("B5", Letters::Traditional, false),
    ("BIG5", Letters::Traditional, true),
    ("JP", Letters::Japanese, true),
    ("KR", Letters::Korean, true),
];

/// Weights that may follow the region ("思源宋体 CN Heavy").
const WEIGHTS: &[&str] = &[
    "thin", "extralight", "ultralight", "light", "demilight", "semilight", "normal", "regular", "medium", "demibold", "semibold", "bold", "extrabold", "ultrabold", "heavy", "black",
    "italic", "vf",
];

// Words of font names, without spaces and in small letters (see `squeeze`).
const KOREAN: &[&str] = &[
    "batang", "dotum", "gulim", "gungsuh", "malgun", "nanum", "myeongjo", "myungjo", "sdgothicneo", "applegothic", "hygothic", "baekmuk", "pretendard", "sourcehansansk", "sourcehanserifk",
];
const JAPANESE: &[&str] = &[
    "mincho", "meiryo", "yugothic", "msgothic", "mspgothic", "msuigothic", "udgothic", "udpgothic", "hggothic", "hgpgothic", "hgsgothic", "marugothic", "hiragino", "kozuka", "ryumin", "aotf",
    "ipagothic", "ipapgothic", "ipaex", "takao", "vlgothic", "vlpgothic", "kyokasho", "sourcehansans", "sourcehanserif", "明朝", "書体", "游", "小塚",
];
const TRADITIONAL: &[&str] = &["mingliu", "jhenghei", "dfkai", "biaukai", "lisongpro", "liheipro", "applelisung", "appleligothic", "體", "圓", "儷", "華", "細", "標", "繁", "軟", "蘋", "麗"];
const SIMPLIFIED: &[&str] = &[
    "simsun", "simhei", "simkai", "simfang", "simli", "simyou", "yahei", "dengxian", "kaiti", "fangsong", "songti", "heiti", "yuanti", "pingfang", "stsong", "stzhongsong", "stxihei",
    "stxingkai", "stxinwei", "stliti", "stcaiyun", "sthupo", "youyuan", "lisu", "wenquanyi", "arpl", "puhuiti", "founder",
];
/// Families made for several regions, which say which one at the end; without one they are
/// Latin fonts (Noto Sans) or in the lists above.
const SEVERAL: &[&str] = &["notosans", "notoserif", "ibmplex", "harmonyos", "lxgw", "misans", "oppo"];

const SERIF: &[&str] = &[
    "serif", "song", "ming", "mincho", "simsun", "simkai", "simfang", "simli", "kaiti", "dfkai", "biaukai", "batang", "myeongjo", "myungjo", "gungsuh", "kyokasho", "lisu", "lisung", "sungti", "宋", "明", "仿", "楷",
    "隶", "隸", "教科書", "명조", "바탕", "궁서",
];
const SANS: &[&str] = &["sans", "hei", "gothic", "dotum", "gulim", "malgun", "meiryo", "yuan", "黑", "圆", "圓", "ゴ", "고딕", "돋움", "굴림"];

fn is_han(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF)
}

fn is_kana(c: char) -> bool {
    matches!(c as u32, 0x3041..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F)
}

fn is_hangul(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x11FF | 0x3131..=0x318E | 0xAC00..=0xD7A3)
}

/// Whether the name is one of an East Asian font, whatever region it ends in.
fn known(name: &str) -> bool {
    let s = squeeze(name);
    // Founder's and Hanyi's fonts: "FZShuSong-Z01S", "HYQiHei-55S"
    let vendor = ["FZ", "HY"].iter().any(|v| name.strip_prefix(v).and_then(|r| r.chars().next()).is_some_and(char::is_uppercase));
    vendor || name.chars().any(|c| is_han(c) || is_kana(c) || is_hangul(c)) || [KOREAN, JAPANESE, TRADITIONAL, SIMPLIFIED, SEVERAL].iter().any(|l| l.iter().any(|w| s.contains(w)))
}

/// The region a font's name ends in ("CN" in "Source Han Serif CN", "思源宋体 CN Heavy" and
/// "SourceHanSerifCN-Regular"): the name before it, and its entry of [`REGIONS`]. Regions are
/// written in capitals: "Univers Cn" is a condensed Univers.
fn region(name: &str) -> Option<(&str, &'static (&'static str, Letters, bool))> {
    let separator = |c: char| c.is_whitespace() || matches!(c, '-' | '_' | ',');
    let mut s = name.trim_end_matches(separator);
    while let Some((base, last)) = s.rsplit_once(separator) {
        if base.is_empty() || !WEIGHTS.contains(&last.to_lowercase().as_str()) {
            break;
        }
        s = base.trim_end_matches(separator);
    }
    REGIONS.iter().find_map(|r| {
        let at = s.len().checked_sub(r.0.len()).filter(|&at| at > 0 && s.is_char_boundary(at))?;
        let (base, end) = s.split_at(at);
        let before = base.chars().next_back()?;
        // a word of its own, or right after the name: "思源宋体CN", "SourceHanSerifCN",
        // "NotoSansCJKsc"
        let apart = separator(before) || is_han(before) || is_kana(before) || is_hangul(before) || (before.is_lowercase() && end == r.0) || base.ends_with("CJK");
        let base = base.trim_end_matches(separator);
        (apart && !base.is_empty() && (end == r.0 || (end.eq_ignore_ascii_case(r.0) && known(base)))).then_some((base, r))
    })
}

/// A font's name without the region at its end (and a weight after it); the name itself when it
/// ends in none.
pub fn without_region(name: &str) -> &str {
    region(name).map_or(name, |(base, _)| base)
}

/// What the name of a Chinese, Japanese or Korean font says of it; None for the name of another
/// font.
pub fn east_asian(name: &str) -> Option<EastAsian> {
    let s = squeeze(name);
    let has = |words: &[&str]| words.iter().any(|w| s.contains(w));
    let known = known(name);
    let letters = match region(name) {
        Some((_, (_, letters, alone))) if *alone || known => *letters,
        _ if !known => return None,
        _ if name.chars().any(is_hangul) || has(KOREAN) => Letters::Korean,
        _ if name.chars().any(is_kana) || has(JAPANESE) => Letters::Japanese,
        _ if has(TRADITIONAL) => Letters::Traditional,
        // "Noto Sans" and the like without a region are the Latin fonts
        _ if has(SEVERAL) && !name.chars().any(is_han) => return None,
        _ => Letters::Simplified,
    };
    Some(EastAsian { letters, serif: has(SERIF) && !has(SANS) })
}

/// The names of the same family made for other regions, the ones with the same letters first:
/// for "Source Han Serif CN" "Source Han Serif SC", then "Source Han Serif", then "Source Han
/// Serif TC"... Empty for a name that doesn't end in a region.
pub fn other_regions(name: &str) -> Vec<String> {
    let Some((base, (own, letters, _))) = region(name) else { return vec![] };
    let (same, others): (Vec<_>, Vec<_>) = REGIONS.iter().filter(|r| r.0 != *own).partition(|r| r.1 == *letters);
    let named = |r: &&(&str, Letters, bool)| format!("{base} {}", r.0);
    same.iter().map(named).chain([base.to_string()]).chain(others.iter().map(named)).collect()
}

/// The installed fonts that may stand in for `font`, best first: those with its letters, serif
/// or not as it is, then those with its letters, then the other East Asian ones. Windows' and
/// Office's fonts, and the open ones people install or Linux comes with.
pub fn stand_ins(font: EastAsian) -> impl Iterator<Item = &'static str> {
    use Letters::*;
    let near = match font.letters {
        Simplified => [Simplified, Traditional, Japanese, Korean],
        Traditional => [Traditional, Simplified, Japanese, Korean],
        Japanese => [Japanese, Traditional, Simplified, Korean],
        Korean => [Korean, Japanese, Traditional, Simplified],
    };
    near.into_iter().flat_map(move |l| [font.serif, !font.serif].into_iter().flat_map(move |serif| fonts(l, serif).iter().copied()))
}

fn fonts(letters: Letters, serif: bool) -> &'static [&'static str] {
    match (letters, serif) {
        (Letters::Simplified, true) => {
            &["Source Han Serif SC", "Source Han Serif CN", "Noto Serif CJK SC", "Noto Serif SC", "SimSun", "NSimSun", "STSong", "Songti SC", "FangSong", "AR PL SungtiL GB", "AR PL UMing CN"]
        }
        (Letters::Simplified, false) => &[
            "Source Han Sans SC", "Source Han Sans CN", "Noto Sans CJK SC", "Noto Sans SC", "Microsoft YaHei", "DengXian", "SimHei", "PingFang SC", "Heiti SC", "WenQuanYi Micro Hei",
            "WenQuanYi Zen Hei", "Droid Sans Fallback",
        ],
        (Letters::Traditional, true) => {
            &["Source Han Serif TC", "Source Han Serif TW", "Noto Serif CJK TC", "Noto Serif TC", "PMingLiU", "MingLiU", "Songti TC", "AR PL UMing TW", "AR PL New Sung"]
        }
        (Letters::Traditional, false) => {
            &["Source Han Sans TC", "Source Han Sans TW", "Noto Sans CJK TC", "Noto Sans TC", "Microsoft JhengHei", "PingFang TC", "Heiti TC", "Noto Sans CJK HK"]
        }
        (Letters::Japanese, true) => {
            &["Yu Mincho", "Source Han Serif JP", "Source Han Serif", "Noto Serif CJK JP", "Noto Serif JP", "MS PMincho", "MS Mincho", "Hiragino Mincho ProN", "IPAexMincho", "IPAPMincho", "IPAMincho"]
        }
        (Letters::Japanese, false) => &[
            "Yu Gothic", "Source Han Sans JP", "Source Han Sans", "Noto Sans CJK JP", "Noto Sans JP", "Meiryo", "MS PGothic", "MS Gothic", "Hiragino Sans", "IPAexGothic", "IPAPGothic",
            "IPAGothic", "TakaoPGothic", "VL PGothic",
        ],
        (Letters::Korean, true) => {
            &["Batang", "Source Han Serif KR", "Source Han Serif K", "Noto Serif CJK KR", "Noto Serif KR", "Nanum Myeongjo", "NanumMyeongjo", "AppleMyungjo", "UnBatang", "Gungsuh"]
        }
        (Letters::Korean, false) => &[
            "Malgun Gothic", "Source Han Sans KR", "Source Han Sans K", "Noto Sans CJK KR", "Noto Sans KR", "Nanum Gothic", "NanumGothic", "Apple SD Gothic Neo", "Gulim", "Dotum", "UnDotum",
            "Baekmuk Gulim",
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Letters::*;

    fn kind(name: &str) -> Option<(Letters, bool)> {
        east_asian(name).map(|e| (e.letters, e.serif))
    }

    #[test]
    fn the_name_tells_the_letters_and_the_strokes() {
        for (name, letters, serif) in [
            ("思源宋体 CN", Simplified, true),
            ("Source Han Serif CN", Simplified, true),
            ("思源宋体 CN Heavy", Simplified, true),
            ("SourceHanSerifCN-Regular", Simplified, true),
            ("思源黑体CN", Simplified, false),
            ("Noto Sans SC", Simplified, false),
            ("NotoSansCJKsc-Bold", Simplified, false),
            ("微软雅黑", Simplified, false),
            ("宋体", Simplified, true),
            ("楷体_GB2312", Simplified, true),
            ("方正兰亭黑简体", Simplified, false),
            ("FZShuSong-Z01S", Simplified, true),
            ("HYQiHei-55S", Simplified, false),
            ("SimSun", Simplified, true),
            ("KaiTi_GB2312", Simplified, true),
            ("Hiragino Sans GB", Simplified, false),
            ("Noto Serif TC", Traditional, true),
            ("思源宋體 TW", Traditional, true),
            ("新細明體", Traditional, true),
            ("微軟正黑體", Traditional, false),
            ("PMingLiU", Traditional, true),
            ("Source Han Sans HK", Traditional, false),
            ("ＭＳ 明朝", Japanese, true),
            ("游明朝", Japanese, true),
            ("Yu Mincho", Japanese, true),
            ("メイリオ", Japanese, false),
            ("ヒラギノ角ゴ ProN", Japanese, false),
            ("MS PGothic", Japanese, false),
            ("Source Han Serif JP", Japanese, true),
            ("Source Han Sans", Japanese, false),
            ("IBM Plex Sans JP", Japanese, false),
            ("바탕", Korean, true),
            ("맑은 고딕", Korean, false),
            ("Batang", Korean, true),
            ("Noto Serif KR", Korean, true),
        ] {
            assert_eq!(kind(name), Some((letters, serif)), "{name}");
        }
        for name in [
            "Arial", "Century Gothic", "Franklin Gothic Medium", "Noto Sans", "Noto Serif", "Playfair Display SC", "Hypatia Sans Pro", "HY", "Univers Cn", "Futura Md Cn BT", "IBM Plex Sans", "Zapf Chancery ITC",
            "Impact", "Constantia", "",
        ] {
            assert_eq!(kind(name), None, "{name}");
        }
    }

    #[test]
    fn a_region_is_not_part_of_the_name() {
        for (name, base) in [
            ("Source Han Serif CN", "Source Han Serif"),
            ("思源宋体 CN", "思源宋体"),
            ("思源宋体CN", "思源宋体"),
            ("思源宋体 CN Heavy", "思源宋体"),
            ("SourceHanSerifCN-Regular", "SourceHanSerif"),
            ("NotoSansCJKsc-Regular", "NotoSansCJK"),
            ("source han serif cn", "source han serif"),
            ("楷体_GB2312", "楷体"),
            ("Foo KR", "Foo"),
            // condensed fonts, and words that only end like a region
            ("Univers Cn", "Univers Cn"),
            ("univers cn", "univers cn"),
            ("Futura Md Cn BT", "Futura Md Cn BT"),
            ("Zapf Chancery ITC", "Zapf Chancery ITC"),
            ("CN", "CN"),
            ("Arial Bold", "Arial Bold"),
        ] {
            assert_eq!(without_region(name), base, "{name}");
        }
    }

    #[test]
    fn the_family_for_another_region_comes_first() {
        let names = other_regions("思源宋体 CN");
        assert_eq!(names[0], "思源宋体 SC");
        let at = |n: &str| names.iter().position(|x| x == n).unwrap();
        assert!(at("思源宋体") < at("思源宋体 TC"));
        assert!(!names.contains(&"思源宋体 CN".to_string()));
        assert!(other_regions("Arial").is_empty());
    }

    #[test]
    fn stand_ins_have_the_letters_then_the_strokes() {
        let list = |letters, serif| stand_ins(EastAsian { letters, serif }).collect::<Vec<_>>();
        let at = |l: &[&str], n: &str| l.iter().position(|x| *x == n).unwrap_or_else(|| panic!("{n}"));
        let zh = list(Simplified, true);
        assert!(at(&zh, "SimSun") < at(&zh, "Microsoft YaHei") && at(&zh, "Microsoft YaHei") < at(&zh, "PMingLiU") && at(&zh, "PMingLiU") < at(&zh, "Yu Mincho"));
        let ja = list(Japanese, false);
        assert!(at(&ja, "Yu Gothic") < at(&ja, "Yu Mincho") && at(&ja, "Yu Mincho") < at(&ja, "SimSun"));
        // every list has all of them, once
        let mut all = zh.clone();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), zh.len());
        assert_eq!(ja.len(), zh.len());
        // and a stand-in is itself a font of its kind
        for (letters, serif) in [(Simplified, true), (Simplified, false), (Traditional, true), (Traditional, false), (Japanese, true), (Japanese, false), (Korean, true), (Korean, false)] {
            for name in fonts(letters, serif).iter().filter(|n| !["Droid Sans Fallback", "AR PL UMing TW", "AR PL New Sung", "Apple SD Gothic Neo"].contains(n)) {
                assert_eq!(kind(name), Some((letters, serif)), "{name}");
            }
        }
    }
}
