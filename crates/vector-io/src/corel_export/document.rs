//! The document of a CorelDRAW X5 drawing: its settings, its tables of fills, outlines and styles, and
//! the names of its objects (see `records` for how the layouts were found).

use super::container::Block;
use super::records::{color, number, Bounds, Bytes};
use vector_core::color::Color;

/// What a drawing's settings say of its first page and its rulers.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Setup {
    /// The size of the first page, in file units.
    pub width: i32,
    pub height: i32,
    /// The resolution for effects, in dots per inch.
    pub dpi: f64,
}

/// The color CorelDRAW gives new guidelines.
pub(crate) const GUIDE_COLOR: Color = Color::rgb(0, 0, 255);

/// The length of the settings record.
const SETTINGS: usize = 8323;

/// The lower left corner of a page, where the rulers start: the page's center is at 0, 0.
fn origin(side: i32) -> i32 {
    -(side / 2)
}

/// The settings (`mcfg`), a record of a fixed length: size of new pages (Letter in every drawing seen,
/// each page has its own), grid, rulers, duplicate and nudge distances. The fields left at zero are zero in
/// every drawing seen, or leftovers of memory.
fn settings(s: &Setup) -> Vec<u8> {
    let mut d = vec![0u8; SETTINGS];
    let mut put = |at: usize, b: Bytes| {
        let b = b.done();
        d[at..at + b.len()].copy_from_slice(&b);
    };
    let ints = |v: &[i32]| v.iter().fold(Bytes::new(), |b, v| b.i32(*v));
    let floats = |v: &[f64]| v.iter().fold(Bytes::new(), |b, v| b.f64(*v));
    let rgb = |c: Color| Bytes::new().raw(&color(c));
    let inch = 254_000;
    let per_km = (s.dpi / 0.0254 * 1000.0).round() as i32;
    put(0, ints(&[1300, SETTINGS as i32 - 8]));
    put(12, ints(&[17 * inch / 2, 11 * inch, 3, 1, 0]));
    // the bleed
    put(34, ints(&[1, 1, inch / 8]));
    put(670, ints(&[origin(s.width), origin(s.height)]));
    // the grid: four lines an inch
    put(678, floats(&[4.0, 4.0]).u16(1).f64(1.0).u16(1).u16(1).u32(1));
    put(716, ints(&[per_km, per_km, 1, 1, 1, per_km, per_km, 1]));
    put(760, Bytes::new().u8(1).u32(12).u16(0).u16(5).zeros(8).u8(7).u32(16));
    // where a duplicate goes, how far an arrow key moves an object
    put(811, ints(&[1, 1, 1, 0, 1, inch / 4, inch / 4, inch / 100, 2, 2, 1, 0]).u8(1).i32(12700 * 256));
    put(869, ints(&[inch / 100, inch / 100, 1, 1, 1, 0, 1]));
    put(909, rgb(Color::rgb(0, 0, 196)));
    put(952, rgb(Color::rgb(196, 0, 32)));
    put(995, rgb(Color::rgb(196, 0, 196)));
    for at in [1038, 1088, 1138] {
        put(at, Bytes::new().wide("CorelDefaultID_10900"));
    }
    put(1192, ints(&[3, 1, 1, 1, 0, 1]));
    put(1236, ints(&[2, 0, 4, 100, 0, 0, 1]));
    put(1264, rgb(GUIDE_COLOR));
    put(1307, rgb(Color::rgb(0, 100, 0)));
    put(1350, ints(&[1]));
    put(1386, ints(&[1]));
    put(1398, floats(&[1.0, 1.0, 1.0, 1.0]).u32(2).f64(0.2).u32(1).f64(4.0).f64(4.0).u8(4).u32(1));
    put(1479, ints(&[1]));
    put(1495, Bytes::new().wide("Corel\\WebSite\\"));
    // the drawing scale's projection: isometric, 30, 90 and 210 degrees
    put(7739, floats(&[12.0]).u32(1).u32(1).u32(1));
    put(7759, floats(&[0.8165; 3]).i32(330_000_000).i32(90_000_000).i32(210_000_000).wide("Isometric"));
    d
}

/// The named settings (`pref`): pairs of a name and a value, in alphabetical order. These are the ones all
/// drawings have, with their usual values.
fn preferences(s: &Setup) -> Vec<u8> {
    let per_km = ((s.dpi / 0.0254 * 1000.0).round() as i64).to_string();
    let pairs = include_str!("preferences.txt").lines().filter_map(|l| l.split_once('='));
    pairs.fold(Bytes::new(), |b, (name, value)| b.wide(name).wide(if name.ends_with("PixelResolution") { &per_km } else { value })).done()
}

/// The fields of the Object Data Manager CorelDRAW gives every drawing: number, type, name, format of a
/// value and of a sum.
const FIELDS: [(u32, u32, u32, &str, &str); 3] = [(1, 0x13, 1, "Name", "General"), (2, 0x1_000f, 4, "Cost", "$\"$\"#,##0.00"), (3, 0x2_0003, 1, "Comments", "General")];

/// The fields of the object data, and the names of the objects that have one: the name and the object's
/// data number.
fn object_data(names: &[(String, u32)]) -> Vec<Block> {
    let wide = |s: &str| s.encode_utf16().count() as u16;
    let field = |(id, kind, flags, name, format): &(u32, u32, u32, &str, &str)| {
        let b = Bytes::new().u32(*id).u32(*kind).u32(*flags).u32(0).u16(wide(name)).u16(wide(format)).u16(wide("General")).u32(0);
        Block::Data(*b"udfe", b.wide(name).wide(format).wide("General").zeros(6).done())
    };
    let entry = |(name, object): &(String, u32)| {
        let value = Bytes::new().u32(1).u16(2).wide(name).u8(0).done();
        Block::List(*b"udte", vec![Block::Data(*b"udta", value), Block::Data(*b"udid", number(*object))])
    };
    vec![Block::List(*b"udaf", FIELDS.iter().map(field).collect()), Block::List(*b"udat", names.iter().map(entry).collect()), Block::List(*b"udat", vec![])]
}

/// What the pages use, in the order of the file.
#[derive(Default)]
pub(crate) struct Tables {
    /// The names of objects, with their data numbers.
    pub names: Vec<(String, u32)>,
    pub fills: Vec<Block>,
    pub outlines: Vec<Block>,
    /// The contents of the PowerClips.
    pub clips: Vec<Block>,
}

/// The document's own list (`doc `); `drawn` is the box of what the first page shows.
pub(crate) fn document(setup: &Setup, drawn: Bounds, tables: Tables) -> Block {
    let mut b = vec![
        Block::Data(*b"mcfg", settings(setup)),
        Block::Data(*b"pref", preferences(setup)),
        Block::Data(*b"ptrt", drawn.bytes(Bytes::new()).done()),
    ];
    if !tables.names.is_empty() {
        b.extend(object_data(&tables.names));
    }
    b.push(Block::List(*b"filt", tables.fills));
    b.push(Block::List(*b"otlt", tables.outlines));
    // no styles
    b.push(Block::Raw(*b"stlt", vec![0; 4]));
    if !tables.clips.is_empty() {
        b.push(Block::List(*b"clpt", tables.clips));
    }
    Block::List(*b"doc ", b)
}
