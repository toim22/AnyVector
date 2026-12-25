//! CorelDRAW is not at hand to open what is written, so the tests hold it against drawings that CorelDRAW saved
//! (`tests/fixtures/corel/*-x5.cdr`): their records are taken apart into plain values and built again, byte for
//! byte. The importer then reads whole drawings back.

use super::records::*;
use super::*;
use crate::corel::riff::{self, Chunk, Rd};
use vector_core::style::SpreadMode;
use std::io::Read;

const GENUINE: [&str; 13] = [
    "cmyk-fogra39-x5", "columns-x5", "decorations-x5", "effects-x5", "extrude-x5", "fills-x5", "guides-x5", "mixed-x5", "shapes-x5", "shapes-x5-riff", "text-x5",
    "textpath-x5", "vector-pattern-x5",
];

/// The stream of a genuine drawing.
fn genuine(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/corel/{name}.cdr", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(path).unwrap();
    if bytes.starts_with(b"RIFF") {
        return bytes;
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = vec![];
    zip.by_name(container::STREAM).unwrap().read_to_end(&mut out).unwrap();
    out
}

/// The blocks and the table of sizes of each compressed list of a stream.
fn lists(stream: &[u8]) -> Vec<(Vec<u8>, Vec<u32>)> {
    let u32_at = |o: usize| u32::from_le_bytes(stream[o..o + 4].try_into().unwrap()) as usize;
    let inflate = |b: &[u8]| {
        let mut v = vec![];
        flate2::read::ZlibDecoder::new(&b[8..]).read_to_end(&mut v).unwrap();
        v
    };
    let (mut at, mut out) = (12, vec![]);
    while at + 8 <= stream.len() {
        if &stream[at + 8..at + 12] == b"cmpr" {
            let (data, table) = (at + 28, at + 28 + u32_at(at + 12));
            let sizes = inflate(&stream[table..]).chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
            out.push((inflate(&stream[data..]), sizes));
        }
        at += 8 + u32_at(at + 4).next_multiple_of(2);
    }
    out
}

fn chunks(data: &[u8], sizes: &[u32]) -> Vec<Chunk> {
    let mut v = vec![];
    riff::parse(data, 0, data.len(), Some(sizes), None, 0, &mut v);
    v
}

/// The blocks of a genuine drawing, the bitmaps first.
fn blocks(name: &str) -> Vec<Chunk> {
    lists(&genuine(name)).iter().flat_map(|(d, s)| chunks(d, s)).collect()
}

fn block(c: &Chunk) -> Block {
    match c.list {
        Some(id) => Block::List(id, c.children.iter().map(block).collect()),
        None if &c.tag == b"stlt" => Block::Raw(c.tag, c.data.clone()),
        None => Block::Data(c.tag, c.data.clone()),
    }
}

/// Says where two blocks differ.
#[track_caller]
fn same(built: &Block, genuine: &Block, what: &str) {
    match (built, genuine) {
        (Block::Data(a, x), Block::Data(b, y)) | (Block::Raw(a, x), Block::Raw(b, y)) if a == b => {
            if let Some(at) = (0..x.len().max(y.len())).find(|i| x.get(*i) != y.get(*i)) {
                let part = |v: &[u8]| v.iter().skip(at & !7).take(32).map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
                panic!("{what}: {} differs at {at:#x} of {:#x} and {:#x}:\n{}\n{}", String::from_utf8_lossy(a), x.len(), y.len(), part(x), part(y));
            }
        }
        (Block::List(a, x), Block::List(b, y)) if a == b && x.len() == y.len() => x.iter().zip(y).for_each(|(x, y)| same(x, y, what)),
        _ => {
            let shape = |b: &Block| match b {
                Block::Data(id, v) | Block::Raw(id, v) => format!("{} {:#x}", String::from_utf8_lossy(id), v.len()),
                Block::List(id, v) => {
                    let ids: Vec<_> = v.iter().map(|b| match b { Block::Data(id, _) | Block::Raw(id, _) | Block::List(id, _) => String::from_utf8_lossy(id).into_owned() }).collect();
                    format!("{} [{}]", String::from_utf8_lossy(id), ids.join(", "))
                }
            };
            panic!("{what}: {} instead of {}", shape(built), shape(genuine));
        }
    }
}

fn walk<'a>(c: &'a Chunk, f: &mut dyn FnMut(&'a Chunk)) {
    f(c);
    c.children.iter().for_each(|c| walk(c, f));
}

/// Every block of the genuine drawings: the name of the drawing and the block.
fn every(mut f: impl FnMut(&str, &Chunk)) {
    for name in GENUINE {
        blocks(name).iter().for_each(|c| walk(c, &mut |c| f(name, c)));
    }
}

fn data<'a>(c: &'a Chunk, id: &[u8; 4]) -> &'a [u8] {
    c.child(id).map(|c| c.data.as_slice()).unwrap_or_default()
}

fn guid(b: &[u8]) -> Guid {
    b.try_into().unwrap()
}

/// The kind and the attributes of a `loda`.
fn taken(b: &[u8]) -> (u32, Vec<(u32, Vec<u8>)>) {
    let at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize;
    let (n, offsets, numbers) = (at(4), at(8), at(12));
    let arg = |i: usize| (at(numbers + 4 * i) as u32, b[at(offsets + 4 * (n - 1 - i))..at(offsets + 4 * (n - i))].to_vec());
    (at(16) as u32, (0..n).map(arg).collect())
}

fn bounds(b: &[u8]) -> Bounds {
    let mut r = Rd::new(b);
    Bounds([r.i32(), r.i32(), r.i32(), r.i32()])
}

fn boxes(c: &Chunk) -> Boxes {
    let b = data(c, b"obbx");
    Boxes { shape: bounds(&b[..16]), drawn: bounds(&b[16..]) }
}

fn number_of(b: &[u8]) -> Option<u32> {
    (b.len() == 4).then(|| Rd::new(b).u32())
}

fn color_of(b: &[u8]) -> Color {
    let v = &b[13..17];
    match b[5] {
        2 => Color { cmyk: Some(v.try_into().unwrap()), ..Color::BLACK },
        5 => Color::rgb(v[2], v[1], v[0]),
        m => panic!("color model {m}"),
    }
}

#[test]
fn the_container_is_that_of_genuine_drawings() {
    for name in GENUINE {
        let stream = genuine(name);
        let all = lists(&stream);
        assert_eq!(all.len(), 2, "{name}");
        for (data, sizes) in &all {
            let (mut out, mut table) = (vec![], vec![]);
            chunks(data, sizes).iter().for_each(|c| block(c).put(&mut out, &mut table));
            assert!(out == *data && table == *sizes, "{name}: the blocks differ");
        }
        // the whole stream, read back: compression may give other bytes that mean the same
        let [bitmaps, doc] = [0, 1].map(|i| chunks(&all[i].0, &all[i].1));
        let again = container::stream(bitmaps.iter().flat_map(|c| &c.children).map(block), doc.iter().map(block)).unwrap();
        assert!(lists(&again) == all, "{name}: the stream differs");
        assert_eq!(again[8..22], stream[8..22], "{name}: the head differs");
        assert_eq!(u32::from_le_bytes(again[4..8].try_into().unwrap()) as usize, again.len() - 8);
    }
}

/// What is too much for one go is compressed in pieces, and is still one zlib stream for others.
#[test]
fn large_lists_are_compressed_in_pieces() {
    let mut n = 0u64;
    let noise = |n: &mut u64, len: usize| (0..len).map(|i| { *n = mixed(*n + 1); if i % 7 < 3 { 9 } else { *n as u8 } }).collect::<Vec<u8>>();
    let sizes = [0, 5, 3_000_001, 1 << 20, 17_000_000, 1];
    let bitmaps: Vec<Block> = sizes.iter().map(|len| Block::Data(*b"bmp ", noise(&mut n, *len))).collect();
    let doc = vec![Block::List(*b"doc ", vec![Block::Data(*b"mcfg", noise(&mut n, 2_500_000))]), Block::Raw(*b"stlt", vec![1; 3])];
    let stream = container::stream(bitmaps.iter().cloned(), doc.iter().cloned()).unwrap();
    let all = lists(&stream);
    assert_eq!(all.len(), 2);
    for ((data, sizes), want) in all.iter().zip([vec![Block::List(*b"bmpt", bitmaps)], doc]) {
        let (mut out, mut table) = (vec![], vec![]);
        want.iter().for_each(|b| b.put(&mut out, &mut table));
        assert!(out == *data && table == *sizes);
    }
}

#[test]
fn objects_are_those_of_genuine_drawings() {
    let (mut whole, mut curves, mut rects, mut ellipses, mut pictures, mut seen_through) = (0, 0, 0, 0, 0, 0);
    every(|name, c| {
        if !c.is_list(b"obj ") {
            return;
        }
        let lgob = c.list_child(b"lgob").unwrap();
        let (kind, mut args) = taken(data(lgob, b"loda"));
        same(&attributes(kind, args.clone()), &Block::Data(*b"loda", data(lgob, b"loda").to_vec()), &format!("{name}: the table of attributes"));
        if !matches!(kind, RECTANGLE | ELLIPSE | CURVE | BITMAP) {
            return;
        }
        // the geometry
        for (n, b) in &mut args {
            let mut r = Rd::new(b);
            let built = match (*n, kind) {
                (GEOMETRY, RECTANGLE) => {
                    rects += 1;
                    let (w, h) = (r.f64(), r.f64());
                    let stretch = r.bytes(16);
                    let corners: [(f64, u8); 4] = std::array::from_fn(|_| {
                        r.skip(8);
                        let v = (r.f64(), r.u8());
                        r.skip(7);
                        v
                    });
                    let mut v = rectangle(w, h, corners.map(|c| c.0), corners.iter().map(|c| c.1).max().unwrap());
                    v[16..32].copy_from_slice(stretch);
                    v
                }
                (GEOMETRY, ELLIPSE) => {
                    ellipses += 1;
                    let (w, h, from, to, pie) = (r.i32(), r.i32(), r.i32(), r.i32(), r.u32());
                    let whole = from == 270_000_000 && to == from;
                    ellipse(w, h, (!whole).then_some((from as f64 / 1e6, to as f64 / 1e6, pie != 0)))
                }
                (GEOMETRY, CURVE) => {
                    curves += 1;
                    let n = r.u32() as usize;
                    let pts: Vec<(i32, i32)> = (0..n).map(|_| (r.i32(), r.i32())).collect();
                    curve(&pts, r.bytes(n))
                }
                (GEOMETRY, BITMAP) => {
                    pictures += 1;
                    let (_, h, w) = (r.i32(), r.i32(), r.i32());
                    r.skip(0x22 - 12);
                    let depth = r.u16();
                    let (px, serial, id) = ((r.u32(), r.u32()), r.u32(), r.u32());
                    let mut v = picture((w, h), px, serial, id);
                    // a grayscale one says so; the bytes at 0x40 are leftovers of memory
                    v[0x22] = depth as u8;
                    v[0x40..0x48].copy_from_slice(&b[0x40..0x48]);
                    v
                }
                (TRANSPARENCY, _) => {
                    seen_through += 1;
                    r.skip(9);
                    let serial = r.u32();
                    let (percent, target, fill) = (Rd::at(b, 0x45).f64(), Rd::at(b, 0x59).u32(), Rd::at(b, 0x71).u32());
                    let mut v = transparency(serial, percent, fill, [1, 2, 0][target as usize]);
                    // CorelDRAW 2026 has no color here; a drop shadow is a pattern with a merge mode
                    v[0x25..0x45].copy_from_slice(&b[0x25..0x45]);
                    v
                }
                _ => continue,
            };
            same(&Block::Data([0; 4], built), &Block::Data([0; 4], b.clone()), &format!("{name}: attribute {n:#x} of kind {kind}"));
        }
        // the object: its order, its flags, its transform
        let m = lgob.list_child(b"trfl").unwrap();
        let t = data(m, b"trfd");
        let mut r = Rd::at(t, 40);
        let [a, c_, e, b, d, f] = std::array::from_fn(|_| r.f64());
        let flags = number_of(data(c, b"flgs")).unwrap();
        if flags & 0x25 != 0 || data(lgob, b"ttil").get(40..48).is_some_and(|v| v != [0; 8]) || m.children.len() > 1 {
            return; // an end of a blend, a contour or an extrusion, a drop shadow
        }
        whole += 1;
        let common = Common { guid: guid(data(c, b"spid")), boxes: boxes(c), number: number_of(data(c, b"spnd")), data: number_of(data(c, b"usdn")) };
        same(&object(&common, kind, args, Affine::new([a, b, c_, d, e, f])), &block(c), &format!("{name}: an object of kind {kind}"));
    });
    assert!(whole > 40 && curves > 10 && rects > 10 && ellipses > 3 && pictures == 10 && seen_through > 2, "{whole} {curves} {rects} {ellipses} {pictures} {seen_through}");
}

#[test]
fn groups_pages_and_layers_are_those_of_genuine_drawings() {
    let (mut groups, mut clips, mut layers, mut pages, mut lines) = (0, 0, 0, 0, 0);
    every(|name, c| {
        let args = || c.list_child(b"lgob").map(|l| taken(data(l, b"loda"))).unwrap_or_default();
        let kids = |id: &[u8; 4]| c.children.iter().filter(|c| c.is_list(id) || (id == b"obj " && c.is_list(b"grp "))).map(block).collect::<Vec<_>>();
        let flags = number_of(data(c, b"flgs")).unwrap_or(0);
        if c.is_list(b"grp ") {
            let args = args().1;
            if let [(CLIP_HOLDER, holder)] = args.as_slice() {
                clips += 1;
                let built = contents(number_of(data(c, b"spnd")).unwrap(), number_of(holder).unwrap(), &guid(data(c, b"spid")), boxes(c), kids(b"obj "));
                same(&built, &block(c), &format!("{name}: the contents of a PowerClip"));
            } else if c.children.iter().all(|c| c.list != Some(*b"lnkg")) && c.list_child(b"lgob").unwrap().children.len() == 1 && flags & 0x25 == 0 {
                groups += 1;
                let common = Common { guid: guid(data(c, b"spid")), boxes: boxes(c), number: number_of(data(c, b"spnd")), data: number_of(data(c, b"usdn")) };
                same(&group(&common, args, kids(b"obj ")), &block(c), &format!("{name}: a group"));
            }
        }
        if c.is_list(b"layr") {
            layers += 1;
            let (kind, args) = args();
            let arg = |n: u32| args.iter().find(|(k, _)| *k == n).map(|(_, b)| b.as_slice());
            let text = arg(NAME).map(|b| String::from_utf16(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap());
            let own = flags & (MASTER | if kind == LAYER { HIDDEN | NOT_PRINTED | LOCKED } else { 0 });
            let objects: Vec<Block> = c.children.iter().filter(|c| c.list.is_some() && !c.is_list(b"lgob")).map(block).collect();
            let built = layer(kind, own, &guid(arg(LAYER_ID).unwrap()), &guid(data(c, b"spid")), text.as_deref().map(|t| t.trim_end_matches('\0')), color_of(arg(LAYER_COLOR).unwrap()), objects);
            same(&built, &block(c), &format!("{name}: a layer"));
        }
        if c.is_list(b"page") {
            pages += 1;
            let layers = c.list_child(b"gobj").unwrap().children.iter().map(block).collect();
            let size = args().1.iter().find(|(n, _)| *n == PAGE_SIZE).map(|(_, b)| (Rd::new(b).i32(), Rd::at(b, 4).i32()));
            let mut built = page(&guid(data(c, b"spid")), boxes(c), layers, if flags & MASTER != 0 { None } else { Some(size.unwrap_or(LETTER)) });
            // the bit nobody knows: pages with a size of their own have it or not
            if let (Block::List(_, b), true) = (&mut built, flags & MASTER == 0) {
                assert!(flags & !0x40 == 0x9000_0000, "{name}: a page has the flags {flags:#x}");
                b[0] = Block::Data(*b"flgs", data(c, b"flgs").to_vec());
            }
            same(&built, &block(c), &format!("{name}: a page"));
        }
        if c.is_list(b"obj ") && args().0 == 0x16 {
            lines += 1;
            let args = args().1;
            let arg = |n: u32| args.iter().find(|(k, _)| *k == n).map(|(_, b)| b.as_slice()).unwrap();
            let mut r = Rd::at(arg(GUIDE), 12);
            let (angle, x, y) = (r.i32(), r.i32(), r.i32());
            let common = Common { guid: guid(data(c, b"spid")), boxes: boxes(c), number: None, data: number_of(data(c, b"usdn")) };
            // a slanted line through the point in the middle: the angle a file states has millionths
            let middle = if angle % 90_000_000 == 0 { kurbo::Point::new(x as f64, y as f64) } else { kurbo::Point::new(x as f64, y as f64) };
            let line = Line::new(angle as f64 / 1e6, middle);
            let built = guideline(&common, &line, number_of(arg(SERIAL)).unwrap(), number_of(arg(OUTLINE)).unwrap(), number_of(arg(FILL)).unwrap());
            if angle % 90_000_000 == 0 {
                assert_eq!(line.boxes, boxes(c), "{name}: the box of a guideline differs");
                same(&built, &block(c), &format!("{name}: a guideline"));
            } else {
                // its place comes from more digits than the file has
                let near = |a: Bounds, b: Bounds| a.0.iter().zip(b.0).all(|(a, b)| (a - b).abs() < 2000);
                assert!(near(line.boxes.shape, boxes(c).shape) && near(line.boxes.drawn, boxes(c).drawn), "{name}: {line:?} {:?}", boxes(c));
            }
        }
    });
    assert!(groups > 1 && clips == 1 && layers > 100 && pages > 26 && lines == 3, "{groups} {clips} {layers} {pages} {lines}");
}

#[test]
fn fills_outlines_and_bitmaps_are_those_of_genuine_drawings() {
    let (mut uniform, mut none, mut outlines, mut pictures) = (0, 0, 0, 0);
    every(|name, c| {
        let b = c.data.as_slice();
        let id = || Rd::new(b).u32();
        if c.is_list(b"filc") {
            let b = data(c, b"fild");
            let (id, g) = (Rd::new(b).u32(), guid(&b[12..28]));
            match b[0x24] {
                0 => {
                    none += 1;
                    same(&no_fill(id, &g), &block(c), &format!("{name}: no fill"));
                }
                1 if b[0x2e + 5] != 0x19 => {
                    uniform += 1;
                    let mut want = b.to_vec();
                    // leftovers of memory, and a palette
                    want[0x59..0x61].fill(0);
                    want[0x2e + 22..0x2e + 38].fill(0);
                    same(&uniform_fill(id, &g, color_of(&b[0x2e..]), false), &Block::List(*b"filc", vec![Block::Data(*b"fild", want)]), &format!("{name}: a uniform fill"));
                }
                _ => {}
            }
        }
        if c.is(b"outl") {
            let dashed = b[28] == 5;
            let at = if dashed { 155 } else { 99 };
            let mut r = Rd::at(b, at);
            let (flags, cap, join, width) = (r.u16(), r.u16(), r.u16(), r.i32());
            let mut r = Rd::at(b, at + 92);
            let dash = (0..r.u16()).map(|_| r.u16()).collect();
            let arrows = Rd::at(b, at + 114).u32() + Rd::at(b, at + 118).u32();
            // CMYK of 0 to 255: from a picture CorelDRAW traced into an extrusion
            if arrows == 0 && b[at + 64] != 0x11 {
                outlines += 1;
                let color = color_of(&b[at - 8 - 43..]);
                let pen = Pen { width, cap: [LineCap::Butt, LineCap::Round][cap as usize], join: [LineJoin::Miter, LineJoin::Round][join as usize], dash, ..Pen::plain(color) };
                let mut built = outline(id(), &guid(&b[12..28]), Some(&pen));
                if let (Block::Data(_, v), true) = (&mut built, flags == 1) {
                    v[at] = 1;
                }
                same(&built, &block(c), &format!("{name}: an outline"));
            }
        }
        if c.is(b"bmp ") {
            let (w, h, model) = (Rd::at(b, 0x28 + 0x16).u32(), Rd::at(b, 0x28 + 0x1a).u32(), b[0x28 + 0x0e]);
            let per_km = Rd::at(b, 0x28 + 0x32).u32();
            if model != 1 || per_km == 0 {
                return;
            }
            pictures += 1;
            let mask = Rd::at(b, 0x18).u32() as usize;
            let (stride, narrow) = ((w as usize * 3).next_multiple_of(4), (w as usize).next_multiple_of(4));
            let mut rgba = vec![];
            for y in (0..h as usize).rev() {
                for x in 0..w as usize {
                    let p = &b[0x28 + 0x4e + y * stride + x * 3..][..3];
                    let a = if mask == 0 { 255 } else { b[8 + mask + 0x4e + y * narrow + x] };
                    rgba.extend([p[2], p[1], p[0], a]);
                }
            }
            same(&bitmap(id(), w, h, |y| &rgba[y as usize * w as usize * 4..][..w as usize * 4], per_km as f64 * 25.4 / 1e6), &block(c), &format!("{name}: a bitmap"));
        }
    });
    assert!(uniform > 30 && none > 2 && outlines > 40 && pictures > 1, "{uniform} {none} {outlines} {pictures}");
}

#[test]
fn a_fountain_fill_says_the_same_twice() {
    let f = Fountain { kind: 0, angle: 0.0, cx: 0.0, cy: 0.0, part: 1.0, stops: vec![(0, Color::BLACK), (100, Color::WHITE)], approximate: false };
    let place = |angle: f64, w: f64, h: f64| placement(&Fountain { angle, ..f.clone() }, w, h).as_coeffs();
    assert_eq!(place(0.0, 900.0, 900.0), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let r = 0.5f64.sqrt();
    let turned = place(45.0, 900.0, 900.0);
    [1.0, 1.0, -1.0, 1.0, 0.0, 0.0].iter().zip(turned).for_each(|(a, b)| assert!((a * r * 2.0 * r - b).abs() < 1e-9, "{turned:?}"));
    let Block::List(_, b) = fountain_fill(3, &[7; 16], &f, Affine::IDENTITY, false) else { panic!() };
    let [Block::Data(_, b)] = b.as_slice() else { panic!() };
    // the genuine one of a square: 292 bytes, two colors
    assert_eq!((b.len(), b[0x24], b[0x2e], b[0x54], b[0x56]), (292, 2, 1, 50, 2));
    // a round or square one in any box: turned and as long as its colors, its center in both halves
    let f = Fountain { kind: 3, angle: 90.0, cx: 12.5, cy: -40.0, part: 0.7, ..f };
    assert_eq!(placement(&f, 900.0, 300.0).as_coeffs(), [0.0, 0.7, -0.7, 0.0, 0.0, 0.0]);
    let Block::List(_, b) = fountain_fill(3, &[7; 16], &f, placement(&f, 900.0, 300.0), false) else { panic!() };
    let [Block::Data(_, b)] = b.as_slice() else { panic!() };
    let mut old = Rd::at(b, 0x40);
    assert_eq!((old.u16(), old.i32(), old.i32(), old.i32()), (15, 90_000_000, 13, -40));
    let mut new = Rd::at(b, b.windows(8).position(|w| w == [0xa4, 6, 0, 0, 90, 0, 0, 0]).unwrap() + 8);
    assert_eq!([(); 8].map(|_| new.f64()), [0.125, -0.4, 0.0, -0.7, 0.0, 0.7, 0.0, 0.0]);
}

#[test]
fn round_and_square_fountain_fills_come_back_as_they_were() {
    let colors = vec![GradientStop::new(0.0, Color::rgb(255, 200, 0)), GradientStop::new(1.0, Color::rgb(120, 0, 160))];
    // wide and high boxes, the center in and beside the middle, reaching less than the corners and far beyond
    let cases = [((200.0, 100.0), (0.0, 0.0), (40.0, 0.0), 2), ((60.0, 180.0), (12.3, -31.0), (50.0, 20.0), 2), ((100.0, 100.0), (-80.0, 70.0), (0.0, 90.0), 2), ((120.0, 60.0), (10.0, 0.0), (300.0, 0.0), 2)];
    for kind in [GradientKind::Elliptical, GradientKind::Rectangular] {
        for ((w, h), (dx, dy), (x, y), stops) in cases {
            let what = format!("{kind:?} {w}x{h}");
            let mut doc = Document::new(400.0, 400.0);
            let place = Affine::translate((100.0, 100.0));
            let space = place * Affine::scale_non_uniform(w, h);
            let (center, x) = (Point::new(100.0 + w / 2.0 + dx, 100.0 + h / 2.0 + dy), kurbo::Vec2::new(x, y));
            let g = Gradient::on_page(kind, colors.clone(), (center, x, kurbo::Vec2::new(-x.y, x.x)), space);
            add(&mut doc, rect(w, h, [0.0; 4], CornerType::Round), place, style(Fill::Gradient(g), Outline::none()));
            let (back, notes) = read_back(&doc);
            assert!(notes.is_empty(), "{what}: {notes:?}");
            assert!(differ(&doc, &back, 0) < 0.05, "{what}");
            let o = back.pages[0].layers.iter().flat_map(|l| &l.objects).next().unwrap();
            let Fill::Gradient(b) = &o.style.fill else { panic!("{what}: {:?}", o.style.fill) };
            let (c, bx, _) = b.axes(vector_render::Renderer::fill_space(o, &o.world_path()));
            assert!((c - center).hypot() < 0.02, "{what}: {c:?} for {center:?}");
            if x.hypot() < 250.0 {
                // the colors where they were, not moved to whole percents
                assert_eq!(b.stops.len(), stops, "{what}");
                assert!((bx.hypot() - x.hypot()).abs() < 0.02, "{what}: {} for {}", bx.hypot(), x.hypot());
            }
        }
    }
}

#[test]
fn dashes_come_in_pairs() {
    let dash = |d: &[f64]| Pen::new(Color::BLACK, 1.0, LineCap::Butt, LineJoin::Miter, 4.0, d).dash;
    assert_eq!(dash(&[3.0]), [3, 3]);
    assert_eq!(dash(&[4.0, 1.0]), [4, 1]);
    assert_eq!(dash(&[4.0, 1.0, 2.0]), [4, 1, 2, 4, 1, 2]);
    assert_eq!(dash(&[1.0; 13]).len(), 10);
    assert!(dash(&[]).is_empty());
}

#[test]
fn the_document_is_that_of_genuine_drawings() {
    let mut usually = 0;
    for name in GENUINE {
        let all = blocks(name);
        let doc = all.iter().find(|c| c.is_list(b"doc ")).unwrap();
        let mcfg = data(doc, b"mcfg");
        let corner = (Rd::at(mcfg, 670).i32(), Rd::at(mcfg, 674).i32());
        let setup = document::Setup { width: -2 * corner.0, height: -2 * corner.1, dpi: 300.0 };
        let mut names = vec![];
        if let Some(l) = doc.list_child(b"udat") {
            for e in l.lists(b"udte") {
                let text = data(e, b"udta")[6..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>();
                names.push((String::from_utf16(&text).unwrap().trim_end_matches('\0').to_string(), number_of(data(e, b"udid")).unwrap()));
            }
        }
        let Block::List(_, built) = document::document(&setup, bounds(data(doc, b"ptrt")), document::Tables { names, ..Default::default() }) else { panic!() };
        let same = |id: &[u8; 4]| {
            let find = |v: &[Block]| v.iter().filter(|b| matches!(b, Block::Data(i, _) | Block::List(i, _) if i == id)).cloned().collect::<Vec<_>>();
            let Block::List(_, all) = block(doc) else { panic!() };
            assert!(find(&built) == find(&all), "{name}: {} differs", String::from_utf8_lossy(id));
        };
        [b"mcfg", b"ptrt", b"udaf", b"udat"].into_iter().for_each(same);
        // three of them have settings of their own; ours are not rounded to pixels
        let texts = |b: &[u8]| String::from_utf16(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap();
        let Block::Data(_, mine) = &built[1] else { panic!() };
        usually += (texts(mine).replace("Ruler and Grid Settings/AlignPageWithPixelGrid\00\0", "") == texts(data(doc, b"pref"))) as usize;
    }
    assert_eq!(usually, 10);
}

// ------------------------------------------------------------------------------------------
// Whole drawings, written and read back
// ------------------------------------------------------------------------------------------

use kurbo::Point;
use vector_core::document::{Guide, GuideKind, ImageData, Layer};
use vector_core::object::{CornerType, EllipseKind, EllipseShape, ImageObj, PolygonKind, PolygonShape, RectShape};
use vector_core::path::NodePath;
use vector_core::style::{Gradient, GradientStop, Style, Transparency};
use vector_core::text::{CharFormat, TextObj};

fn style(fill: Fill, outline: Outline) -> Style {
    Style { fill, outline, ..Default::default() }
}

fn solid(r: u8, g: u8, b: u8) -> Fill {
    Fill::Solid(Color::rgb(r, g, b))
}

fn line(color: Color, width: f64) -> Outline {
    Outline { color: Some(color), width, ..Default::default() }
}

fn add(doc: &mut Document, kind: ObjKind, m: Affine, st: Style) {
    let id = doc.new_id();
    doc.pages[0].layers[0].objects.push(Object::new(id, kind, m, st));
}

fn rect(w: f64, h: f64, radii: [f64; 4], corner: CornerType) -> ObjKind {
    ObjKind::Rect(RectShape { w, h, radii, corner })
}

fn round(w: f64, h: f64, kind: EllipseKind, start: f64, end: f64) -> ObjKind {
    ObjKind::Ellipse(EllipseShape { w, h, kind, start, end, clockwise: false })
}

fn path(svg: &str) -> ObjKind {
    ObjKind::Path(NodePath::from_bez(&BezPath::from_svg(svg).unwrap()))
}

/// Rectangles, ellipses, curves and groups with all sorts of outlines, on two layers and two pages, with
/// guidelines.
fn shapes() -> Document {
    let mut doc = Document::new(595.0, 842.0);
    let black = || line(Color::BLACK, 1.0);
    let at = |x: f64, y: f64| Affine::translate((x, y));
    let d = &mut doc;
    add(d, rect(90.0, 60.0, [0.0; 4], CornerType::Round), at(40.0, 40.0), style(solid(230, 30, 40), black()));
    add(d, rect(90.0, 60.0, [15.0; 4], CornerType::Round), at(150.0, 40.0), style(solid(40, 120, 220), line(Color::BLACK, 2.0)));
    add(d, rect(90.0, 60.0, [4.0, 8.0, 16.0, 24.0], CornerType::Scallop), at(260.0, 40.0), style(solid(250, 200, 40), black()));
    add(d, rect(90.0, 60.0, [12.0, 0.0, 12.0, 0.0], CornerType::Chamfer), at(370.0, 40.0), style(Fill::Solid(Color { cmyk: Some([100, 0, 100, 0]), ..Color::from_cmyk(100.0, 0.0, 100.0, 0.0) }), black()));
    add(d, rect(80.0, 50.0, [10.0; 4], CornerType::Round), at(90.0, 180.0) * Affine::rotate(0.5), style(solid(120, 60, 200), black()));
    add(d, rect(80.0, 50.0, [0.0; 4], CornerType::Round), at(200.0, 150.0) * Affine::new([1.0, 0.3, 0.5, 1.0, 0.0, 0.0]), style(Fill::None, line(Color::rgb(0, 90, 160), 3.0)));
    add(d, round(90.0, 60.0, EllipseKind::Ellipse, 0.0, 0.0), at(340.0, 150.0), style(solid(20, 170, 120), black()));
    add(d, round(80.0, 80.0, EllipseKind::Pie, 30.0, 300.0), at(450.0, 140.0), style(solid(255, 120, 0), black()));
    add(d, round(90.0, 60.0, EllipseKind::Arc, 200.0, 40.0), at(40.0, 270.0), style(Fill::None, Outline { cap: LineCap::Round, ..line(Color::rgb(200, 0, 90), 4.0) }));
    add(d, round(90.0, 50.0, EllipseKind::Ellipse, 0.0, 0.0), at(180.0, 260.0) * Affine::rotate(0.7), style(solid(255, 255, 0), black()));
    let star = PolygonShape { w: 100.0, h: 100.0, sides: 5, kind: PolygonKind::Star, sharpness: 50.0, nodes: Default::default() };
    add(d, ObjKind::Polygon(star), at(290.0, 250.0), style(solid(255, 128, 0), line(Color::rgb(80, 40, 0), 3.0)));
    add(d, path("M40 400 C90 330 160 470 210 400 S330 330 380 400"), Affine::IDENTITY, style(Fill::None, Outline { dash: vec![3.0, 1.0], ..line(Color::rgb(0, 100, 200), 5.0) }));
    add(d, path("M420 370 H540 V450 H420 Z M450 390 V430 H510 V390 Z"), Affine::IDENTITY, style(solid(90, 90, 90), line(Color::BLACK, 0.5)));
    add(d, path("M40 480 L100 560 L160 480"), Affine::IDENTITY, style(Fill::None, Outline { join: LineJoin::Miter, cap: LineCap::Square, ..line(Color::BLACK, 10.0) }));
    add(d, path("M190 480 L250 560 L310 480"), Affine::IDENTITY, style(Fill::None, Outline { join: LineJoin::Round, cap: LineCap::Round, ..line(Color::BLACK, 10.0) }));
    add(d, path("M340 480 L400 560 L460 480"), Affine::IDENTITY, style(Fill::None, Outline { join: LineJoin::Bevel, ..line(Color::BLACK, 10.0) }));
    add(d, path("M480 480 C520 480 560 510 540 560"), Affine::IDENTITY, style(Fill::None, Outline { stretch: 30.0, nib_angle: 40.0, ..line(Color::rgb(0, 80, 80), 12.0) }));
    let ids = [d.new_id(), d.new_id(), d.new_id(), d.new_id()];
    let one = Object::new(ids[0], rect(60.0, 60.0, [0.0; 4], CornerType::Round), at(60.0, 600.0), style(solid(0, 60, 120), Outline::none()));
    let two = Object::new(ids[1], round(60.0, 60.0, EllipseKind::Ellipse, 0.0, 0.0), at(100.0, 620.0), style(solid(240, 90, 90), black()));
    let inner = Object::new(ids[2], ObjKind::Group(vec![two]), Affine::IDENTITY, Style::default());
    let mut group = Object::new(ids[3], ObjKind::Group(vec![one, inner]), Affine::IDENTITY, Style::default());
    group.name = "A group".into();
    d.pages[0].layers[0].objects.push(group);
    let mut second = Layer::new(d.new_id(), "Second");
    second.locked = true;
    let id = d.new_id();
    second.objects.push(Object::new(id, rect(100.0, 40.0, [0.0; 4], CornerType::Round), at(250.0, 620.0), style(solid(0, 0, 0), Outline::none())));
    let mut hidden = Layer::new(d.new_id(), "Hidden");
    hidden.visible = false;
    let id = d.new_id();
    hidden.objects.push(Object::new(id, rect(50.0, 50.0, [0.0; 4], CornerType::Round), at(400.0, 620.0), style(solid(0, 0, 0), Outline::none())));
    d.pages[0].layers.extend([second, hidden]);
    for (kind, pos) in [(GuideKind::Horizontal, 100.0), (GuideKind::Vertical, 200.0), (GuideKind::Angled(30.0), 300.0)] {
        d.pages[0].guides.push(Guide { kind, pos: Point::new(pos, pos), locked: false, color: Color::rgb(0, 0, 255), preset: 0 });
    }
    let p = d.add_page(1, 420.0, 300.0);
    let id = d.new_id();
    d.pages[p].layers[0].objects.push(Object::new(id, round(200.0, 200.0, EllipseKind::Ellipse, 0.0, 0.0), at(110.0, 50.0), style(solid(200, 40, 160), line(Color::BLACK, 4.0))));
    doc
}

/// Fountain fills of every kind, straight, slanted, off the middle and with many colors, on upright and on
/// turned shapes.
fn fountains() -> Document {
    let mut doc = Document::new(595.0, 842.0);
    let d = &mut doc;
    let at = |i: usize, row: usize| Affine::translate((30.0 + i as f64 * 138.0, 30.0 + row as f64 * 130.0));
    let (yellow, purple) = (Color::rgb(255, 200, 0), Color::rgb(120, 0, 160));
    let make = |kind: GradientKind, start: (f64, f64), end: (f64, f64)| Gradient { kind, start: start.into(), end: end.into(), ..Gradient::linear(yellow, purple) };
    let pen = || line(Color::BLACK, 0.5);
    let kinds = [GradientKind::Linear, GradientKind::Elliptical, GradientKind::Conical, GradientKind::Rectangular];
    for (i, k) in kinds.into_iter().enumerate() {
        let g = if k == GradientKind::Linear { make(k, (0.0, 0.5), (1.0, 0.5)) } else { make(k, (0.5, 0.5), (1.0, 0.5)) };
        add(d, rect(110.0, 110.0, [0.0; 4], CornerType::Round), at(i, 0), style(Fill::Gradient(g), pen()));
    }
    let ends = [((0.0, 0.0), (1.0, 1.0)), ((0.5, 1.0), (0.5, 0.0)), ((0.3, 0.5), (0.7, 0.5)), ((0.2, 0.9), (0.8, 0.3))];
    for (i, (a, b)) in ends.into_iter().enumerate() {
        add(d, rect(110.0, 80.0, [0.0; 4], CornerType::Round), at(i, 1), style(Fill::Gradient(make(GradientKind::Linear, a, b)), pen()));
    }
    for (i, (a, b)) in [((0.3, 0.3), (0.8, 0.3)), ((0.5, 0.5), (0.8, 0.5)), ((0.5, 0.5), (0.5, 1.0))].into_iter().enumerate() {
        add(d, round(110.0, 80.0, EllipseKind::Ellipse, 0.0, 0.0), at(i, 2), style(Fill::Gradient(make(GradientKind::Elliptical, a, b)), pen()));
    }
    let mut many = make(GradientKind::Linear, (0.0, 0.5), (1.0, 0.5));
    many.stops.insert(1, GradientStop::new(0.3, Color::rgb(0, 200, 0)));
    many.stops.insert(2, GradientStop::new(0.6, Color::rgb(0, 90, 255)));
    add(d, rect(110.0, 80.0, [20.0; 4], CornerType::Round), at(3, 2), style(Fill::Gradient(many.clone()), pen()));
    add(d, rect(100.0, 60.0, [0.0; 4], CornerType::Round), at(0, 3) * Affine::translate((30.0, 10.0)) * Affine::rotate(0.6), style(Fill::Gradient(many.clone()), pen()));
    add(d, path("M0 0 C40 60 80 -40 110 20 V100 H0 Z"), at(1, 3), style(Fill::Gradient(Gradient { kind: GradientKind::Elliptical, start: Point::new(0.5, 0.5), end: Point::new(1.0, 0.5), ..many.clone() }), pen()));
    // round and square on the page whatever the box, beside its middle and turned
    for (i, k) in [GradientKind::Elliptical, GradientKind::Rectangular].into_iter().enumerate() {
        let m = at(i + 2, 3);
        let center = m * Point::new(35.0, 30.0);
        let x = kurbo::Vec2::new(45.0, 20.0);
        let g = Gradient::on_page(k, many.stops.clone(), (center, x, kurbo::Vec2::new(-x.y, x.x)), m * Affine::scale_non_uniform(110.0, 80.0));
        add(d, rect(110.0, 80.0, [0.0; 4], CornerType::Round), m, style(Fill::Gradient(g), pen()));
    }
    // over and over, and one that sees through
    let again = Gradient { spread: SpreadMode::Reflect, ..make(GradientKind::Linear, (0.2, 0.2), (0.4, 0.4)) };
    add(d, rect(110.0, 80.0, [0.0; 4], CornerType::Round), at(0, 4), style(Fill::Gradient(again), pen()));
    let mut glass = make(GradientKind::Linear, (0.0, 0.5), (1.0, 0.5));
    glass.stops[1].color.a = 0;
    add(d, rect(110.0, 80.0, [0.0; 4], CornerType::Round), at(1, 4), style(Fill::Gradient(glass), pen()));
    doc
}

/// Bitmaps, opaque and see-through, upright, turned and mirrored; uniform transparency; a PowerClip.
fn pictures() -> Document {
    let mut doc = Document::new(595.0, 842.0);
    let d = &mut doc;
    let (w, h) = (60u32, 40u32);
    let pixel = |x: u32, y: u32, a: u8| [(x * 4) as u8, (y * 6) as u8, if (x / 10 + y / 10) % 2 == 0 { 40 } else { 220 }, a];
    let opaque: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| pixel(x, y, 255))).collect();
    let round: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| pixel(x, y, if (x as f64 - 30.0).hypot(y as f64 - 20.0) < 19.0 { 255 } else { 0 }))).collect();
    let place = |d: &mut Document, rgba: &[u8], m: Affine| {
        let image = d.add_image(ImageData { width: w, height: h, rgba: std::sync::Arc::new(rgba.to_vec()), encoded: Default::default(), format: "png".into(), name: String::new() });
        add(d, ObjKind::Image(ImageObj { image, w: 120.0, h: 80.0, crop: [0.0, 0.0, 1.0, 1.0], adjust: Default::default() }), m, Style::default());
    };
    place(d, &opaque, Affine::translate((40.0, 40.0)));
    place(d, &round, Affine::translate((200.0, 40.0)));
    place(d, &opaque, Affine::translate((400.0, 40.0)) * Affine::rotate(0.4));
    place(d, &opaque, Affine::translate((160.0, 180.0)) * Affine::scale_non_uniform(-1.0, 1.0));
    let mut glass = style(solid(0, 160, 80), line(Color::BLACK, 3.0));
    glass.transparency = Transparency::Uniform(50.0);
    add(d, rect(200.0, 60.0, [0.0; 4], CornerType::Round), Affine::translate((120.0, 90.0)), glass.clone());
    glass.transparency_target = 1;
    add(d, rect(200.0, 60.0, [0.0; 4], CornerType::Round), Affine::translate((200.0, 200.0)), glass.clone());
    glass.transparency_target = 2;
    add(d, rect(120.0, 60.0, [0.0; 4], CornerType::Round), Affine::translate((440.0, 200.0)), glass);
    // a color one sees through under an opaque outline
    add(d, round_shape(100.0, 60.0), Affine::translate((440.0, 300.0)), style(Fill::Solid(Color { a: 100, ..Color::rgb(200, 0, 0) }), line(Color::BLACK, 3.0)));
    // groups seen through as a whole: shapes side by side, and shapes over each other
    for (x, step) in [(220.0, 70.0), (420.0, 30.0)] {
        let kids = [solid(200, 0, 0), solid(0, 0, 200)].into_iter().enumerate().map(|(i, f)| {
            Object::new(d.new_id(), rect(60.0, 60.0, [0.0; 4], CornerType::Round), Affine::translate((x + i as f64 * step, 400.0 + i as f64 * 20.0)), style(f, line(Color::BLACK, 2.0)))
        });
        let kids = kids.collect();
        let mut group = Object::new(d.new_id(), ObjKind::Group(kids), Affine::IDENTITY, Style::default());
        group.style.transparency = Transparency::Uniform(40.0);
        d.pages[0].layers[0].objects.push(group);
    }
    let ids = [d.new_id(), d.new_id(), d.new_id(), d.new_id()];
    let inside = |id, x: f64, y: f64, f: Fill| Object::new(id, rect(80.0, 80.0, [0.0; 4], CornerType::Round), Affine::translate((x, y)), style(f, Outline::none()));
    let contents = vec![inside(ids[0], 40.0, 320.0, solid(255, 0, 0)), inside(ids[1], 100.0, 360.0, solid(0, 0, 255))];
    let holder = Object::new(ids[2], round_shape(140.0, 100.0), Affine::translate((40.0, 330.0)), style(solid(240, 240, 200), line(Color::BLACK, 2.0)));
    d.pages[0].layers[0].objects.push(Object::new(ids[3], ObjKind::PowerClip { frame: Box::new(holder), contents }, Affine::IDENTITY, Style::default()));
    doc
}

fn round_shape(w: f64, h: f64) -> ObjKind {
    round(w, h, EllipseKind::Ellipse, 0.0, 0.0)
}

/// Text, which goes as curves.
fn texts() -> Document {
    let mut doc = Document::new(595.0, 842.0);
    let d = &mut doc;
    let t = |s: &str, size: f64| ObjKind::Text(TextObj::artistic(s, CharFormat { size, ..Default::default() }));
    add(d, t("AnyVector", 60.0), Affine::translate((40.0, 100.0)), style(solid(200, 30, 30), Outline::none()));
    add(d, t("ABC abc 0123 &%", 36.0), Affine::translate((40.0, 180.0)), style(solid(0, 0, 0), Outline::none()));
    add(d, t("Outlined", 60.0), Affine::translate((40.0, 280.0)), style(solid(255, 220, 0), line(Color::BLACK, 1.5)));
    add(d, t("Turned", 40.0), Affine::translate((320.0, 380.0)) * Affine::rotate(-0.4), style(solid(0, 100, 60), Outline::none()));
    doc
}

/// A leaflet of two pages with something of everything: a background, layers of its own and one for all pages,
/// guidelines, texts, a picture in a PowerClip, a shadow, a table.
fn leaflet() -> Document {
    use vector_core::object::{DropShadow, TableObj};
    use vector_core::style::ArrowHead;
    let mut doc = Document::new(420.0, 595.0);
    let d = &mut doc;
    d.add_page(1, 420.0, 595.0);
    let at = |x: f64, y: f64| Affine::translate((x, y));
    let format = |size: f64, bold: bool| CharFormat { size, bold, ..Default::default() };
    let word = |s: &str, size: f64| ObjKind::Text(TextObj::artistic(s, format(size, true)));
    let bar = |w: f64, h: f64| rect(w, h, [0.0; 4], CornerType::Round);
    let (navy, sky, gold) = (Color::rgb(20, 40, 90), Color::rgb(40, 150, 220), Color::rgb(250, 190, 40));
    let plain = |c: Color| style(Fill::Solid(c), Outline::none());
    let fade = |kind: GradientKind, a: (f64, f64), b: (f64, f64), from: Color, to: Color| Fill::Gradient(Gradient { kind, start: a.into(), end: b.into(), ..Gradient::linear(from, to) });

    // the second page, made on the first one
    add(d, bar(420.0, 70.0), at(0.0, 0.0), plain(navy));
    add(d, word("Second page", 28.0), at(30.0, 46.0), plain(Color::WHITE));
    let text = "Text in a frame goes to CorelDRAW as curves, so that it looks the same there without the font. Its lines break where they break here.\nThis is another paragraph, a bit shorter.";
    add(d, ObjKind::Text(TextObj::paragraph(text, 170.0, 160.0, format(12.0, false))), at(30.0, 100.0), plain(Color::BLACK));
    let st = style(fade(GradientKind::Elliptical, (0.5, 0.5), (1.0, 0.5), gold, Color::rgb(200, 40, 40)), line(navy, 2.0));
    add(d, round(150.0, 150.0, EllipseKind::Pie, 20.0, 320.0), at(235.0, 100.0), st);
    let st = style(fade(GradientKind::Conical, (0.5, 0.5), (1.0, 0.5), sky, gold), Outline::none());
    add(d, rect(150.0, 100.0, [20.0; 4], CornerType::Round), at(235.0, 280.0), st);
    let arrows = Outline { start_arrow: Some(ArrowHead::Triangle), end_arrow: Some(ArrowHead::Triangle), dash: vec![4.0, 2.0], ..line(Color::rgb(200, 40, 40), 4.0) };
    add(d, path("M30 420 C120 340 160 500 230 420 S340 360 390 430"), Affine::IDENTITY, style(Fill::None, arrows));
    let mut t = TableObj::new(3, 3, 170.0, 90.0);
    (0..9).for_each(|k| t.cells[k].text = format!("{}", k + 1));
    (0..3).for_each(|k| t.cells[k].fill = Some(Color::rgb(210, 230, 250)));
    add(d, ObjKind::Table(t), at(30.0, 280.0), style(Fill::None, Outline::none()));
    let second = std::mem::take(&mut d.pages[0].layers[0].objects);
    d.pages[1].layers[0].objects = second;

    // the first page
    d.pages[0].background = Some(Color::rgb(245, 243, 235));
    add(d, bar(420.0, 200.0), at(0.0, 0.0), style(fade(GradientKind::Linear, (0.0, 0.0), (1.0, 1.0), navy, sky), Outline::none()));
    add(d, word("AnyVector", 60.0), at(30.0, 100.0), style(Fill::Solid(Color::WHITE), Outline::none()));
    d.pages[0].layers[0].objects.last_mut().unwrap().effects.drop_shadow = Some(DropShadow::default());
    add(d, word("a drawing for CorelDRAW", 22.0), at(32.0, 140.0), plain(gold));
    let (w, h) = (120u32, 120u32);
    let hills = |x: f64| 70.0 + 14.0 * (x / 16.0).sin();
    let rgba = (0..w * h).flat_map(|k| {
        let (x, y) = ((k % w) as f64, (k / w) as f64);
        let sun = (x - 85.0).hypot(y - 35.0) < 14.0;
        let c = if sun { [255, 230, 90] } else if y > hills(x) { [60, 140 - (y / 2.0) as u8, 60] } else { [120 + y as u8, 190, 240] };
        [c[0], c[1], c[2], 255]
    });
    let image = d.add_image(ImageData { width: w, height: h, rgba: Arc::new(rgba.collect()), encoded: Default::default(), format: "png".into(), name: String::new() });
    let ids = [d.new_id(), d.new_id(), d.new_id()];
    let photo = Object::new(ids[0], ObjKind::Image(ImageObj { image, w: 190.0, h: 190.0, crop: [0.0, 0.0, 1.0, 1.0], adjust: Default::default() }), at(20.0, 215.0), Style::default());
    let frame = Object::new(ids[1], round_shape(170.0, 170.0), at(30.0, 225.0), style(Fill::None, line(Color::WHITE, 6.0)));
    d.pages[0].layers[0].objects.push(Object::new(ids[2], ObjKind::PowerClip { frame: Box::new(frame), contents: vec![photo] }, Affine::IDENTITY, Style::default()));
    for (k, c) in [Color::rgb(220, 50, 50), Color::rgb(60, 160, 80), Color::rgb(60, 90, 210)].into_iter().enumerate() {
        let mut st = plain(c);
        st.transparency = Transparency::Uniform(40.0);
        add(d, round_shape(90.0, 90.0), at(230.0 + 40.0 * k as f64, 230.0 + 50.0 * (k % 2) as f64), st);
    }
    let star = PolygonShape { w: 90.0, h: 90.0, sides: 5, kind: PolygonKind::Star, sharpness: 50.0, nodes: Default::default() };
    add(d, ObjKind::Polygon(star), at(30.0, 420.0), style(Fill::Solid(gold), Outline { join: LineJoin::Round, ..line(Color::rgb(150, 90, 0), 3.0) }));
    add(d, rect(120.0, 60.0, [15.0; 4], CornerType::Round), at(150.0, 435.0), style(Fill::Solid(Color { cmyk: Some([0, 90, 85, 0]), ..Color::from_cmyk(0.0, 90.0, 85.0, 0.0) }), line(navy, 2.0)));
    add(d, rect(90.0, 60.0, [15.0; 4], CornerType::Scallop), at(300.0, 435.0) * Affine::rotate(0.2), style(Fill::Solid(sky), line(navy, 2.0)));
    // a layer that is locked, and one for all pages
    let mut note = Layer::new(d.new_id(), "Notes");
    note.locked = true;
    note.objects.push(Object::new(d.new_id(), word("Locked layer", 14.0), at(300.0, 180.0), plain(Color::WHITE)));
    let mut logo = Layer::new(d.new_id(), "Logo");
    logo.master = 1;
    logo.objects.push(Object::new(d.new_id(), bar(420.0, 40.0), at(0.0, 555.0), plain(navy)));
    logo.objects.push(Object::new(d.new_id(), word("On every page", 14.0), at(30.0, 580.0), plain(gold)));
    d.pages[0].layers.extend([note, logo]);
    for (kind, pos) in [(GuideKind::Vertical, 30.0), (GuideKind::Vertical, 390.0), (GuideKind::Horizontal, 200.0)] {
        d.pages[0].guides.push(Guide { kind, pos: Point::new(pos, pos), locked: false, color: Color::rgb(0, 0, 255), preset: 0 });
    }
    doc
}

/// What CorelDRAW X5 draws otherwise or not at all, and so goes as something else, in cells of 110 by 90 points.
fn odd() -> (Document, Vec<&'static str>) {
    use vector_core::object::{BitmapEffect, BlockShadow, DropShadow, EnvelopeEffect, LensEffect, LensKind, TableObj};
    use vector_core::style::{ArrowHead, PatternFill, PatternKind};
    let mut doc = Document::new(570.0, 1010.0);
    let d = &mut doc;
    let mut names = vec![];
    let mut cell = |name: &'static str| {
        names.push(name);
        let k = names.len() - 1;
        Affine::translate((10.0 + (k % 5) as f64 * 110.0, 10.0 + (k / 5) as f64 * 90.0))
    };
    let (red, blue, black) = (Color::rgb(210, 30, 40), Color::rgb(20, 80, 200), Color::BLACK);
    let solid = |c: Color| Fill::Solid(c);
    let glass = |c: Color, a: u8| Color { a, ..c };
    let square = || rect(80.0, 60.0, [0.0; 4], CornerType::Round);
    let star = "M50 5 L76 78 L8 33 L92 33 L24 78 Z";
    let last = |d: &mut Document, f: &dyn Fn(&mut Object)| f(d.pages[0].layers[0].objects.last_mut().unwrap());
    let nonzero = |st: Style| Style { even_odd: false, ..st };

    // lenses: over stripes, one of them painted later
    let lens = |kind: LensKind, viewpoint: Option<Point>| LensEffect { rate: 40.0, viewpoint, ..LensEffect::new(kind) };
    for (name, kind, away) in [("brighten", LensKind::Brighten, false), ("magnify", LensKind::Magnify, false), ("invert", LensKind::Invert, false), ("fish eye", LensKind::FishEye, false), ("viewpoint", LensKind::TintedGrayscale, true)] {
        let m = cell(name);
        for (i, c) in [red, blue, Color::rgb(250, 200, 0), Color::rgb(0, 140, 60)].into_iter().enumerate() {
            add(d, rect(20.0, 70.0, [0.0; 4], CornerType::Round), m * Affine::translate((5.0 + 25.0 * i as f64, 5.0)), style(solid(c), Outline::none()));
        }
        add(d, round_shape(70.0, 50.0), m * Affine::translate((15.0, 15.0)), style(solid(Color::WHITE), line(black, 2.0)));
        let at = m * Point::new(40.0, 30.0);
        last(d, &|o| o.effects.lens = Some(lens(kind, away.then_some(at))));
        add(d, rect(90.0, 6.0, [0.0; 4], CornerType::Round), m * Affine::translate((5.0, 38.0)), style(solid(black), Outline::none()));
    }

    // open curves with a fill
    let open = "M10 70 C10 0 90 0 90 70";
    add(d, path(open), cell("open, filled"), style(solid(red), line(black, 6.0)));
    add(d, path(open), cell("open, line behind"), style(solid(red), Outline { behind_fill: true, ..line(black, 12.0) }));
    add(d, path(open), cell("open, no line"), style(solid(blue), Outline::none()));
    add(d, path("M10 10 H90 V70 H10 Z M30 20 L70 20 L50 60"), cell("open in closed"), style(solid(Color::rgb(250, 200, 0)), line(blue, 3.0)));
    add(d, path(open), cell("open, fountain"), style(Fill::Gradient(Gradient::linear(red, blue)), line(black, 4.0)));

    // PowerClips
    let clip = |d: &mut Document, m: Affine, frame: ObjKind, st: Style| {
        let ids = [d.new_id(), d.new_id(), d.new_id(), d.new_id()];
        let inside = |id, x: f64, c: Color| Object::new(id, rect(55.0, 90.0, [0.0; 4], CornerType::Round), m * Affine::translate((x, 0.0)), style(solid(c), Outline::none()));
        let contents = vec![inside(ids[0], 0.0, Color::rgb(250, 200, 0)), inside(ids[1], 50.0, blue)];
        let at = if matches!(frame, ObjKind::Text(_)) { m * Affine::translate((5.0, 65.0)) } else { m };
        let frame = Box::new(Object::new(ids[2], frame, at, st));
        d.pages[0].layers[0].objects.push(Object::new(ids[3], ObjKind::PowerClip { frame, contents }, Affine::IDENTITY, Style::default()));
    };
    clip(d, cell("clip: star"), path(star), nonzero(style(solid(red), line(black, 3.0))));
    clip(d, cell("clip: open frame"), path(open), style(Fill::None, line(black, 3.0)));
    let word = |s: &str, size: f64| ObjKind::Text(TextObj::artistic(s, CharFormat { size, bold: true, ..Default::default() }));
    clip(d, cell("clip: text"), word("AVX", 48.0), style(Fill::None, line(black, 1.0)));
    clip(d, cell("clip: see-through line"), path("M10 10 H90 V70 H10 Z"), style(Fill::None, line(glass(black, 120), 6.0)));
    clip(d, cell("clip: pie"), round(90.0, 70.0, EllipseKind::Pie, 30.0, 300.0), style(solid(red), line(black, 2.0)));

    // outlines
    let m = Affine::translate((10.0, 10.0));
    add(d, square(), cell("see-through line") * m, style(Fill::None, line(glass(black, 100), 10.0)));
    add(d, square(), cell("see-through line, filled") * m, style(solid(red), line(glass(black, 100), 10.0)));
    add(d, path(star), cell("star, nonzero"), nonzero(style(solid(Color::rgb(250, 200, 0)), line(blue, 4.0))));
    add(d, path(star), cell("inside, broad nib"), style(solid(red), Outline { position: OutlinePosition::Inside, stretch: 30.0, nib_angle: 30.0, ..line(black, 4.0) }));
    add(d, square(), cell("outside, dashed") * m, style(solid(red), Outline { position: OutlinePosition::Outside, dash: vec![3.0, 2.0], ..line(black, 5.0) }));

    // the transparency of one half, and nibs
    let text = |d: &mut Document, m: Affine, target: u8, ol: Outline| {
        add(d, word("Abc", 48.0), m * Affine::translate((5.0, 60.0)), style(solid(red), ol));
        last(d, &|o| (o.style.transparency, o.style.transparency_target) = (Transparency::Uniform(if target > 0 { 60.0 } else { 0.0 }), target));
    };
    text(d, cell("text: fill seen through"), 1, line(black, 4.0));
    text(d, cell("text: line seen through"), 2, line(black, 4.0));
    text(d, cell("text: nib"), 0, Outline { stretch: 20.0, nib_angle: 45.0, ..line(blue, 6.0) });
    let arrow = |ol: Outline| Outline { start_arrow: Some(ArrowHead::Triangle), end_arrow: Some(ArrowHead::OpenTriangle), ..ol };
    add(d, path("M20 60 C40 0 60 80 85 20"), cell("arrows: nib"), style(Fill::None, arrow(Outline { stretch: 25.0, nib_angle: 60.0, ..line(blue, 6.0) })));
    add(d, path(open), cell("line seen through, filled"), style(solid(red), line(black, 8.0)));
    last(d, &|o| (o.style.transparency, o.style.transparency_target) = (Transparency::Uniform(50.0), 2));

    // dashes
    let dashed = |dash: &[f64], width: f64| Outline { dash: dash.to_vec(), ..line(black, width) };
    add(d, path("M10 40 H95"), cell("odd dashes"), style(Fill::None, dashed(&[3.0, 1.0, 2.0], 4.0)));
    add(d, square(), cell("dashes under a thin line") * m, style(solid(Color::rgb(250, 200, 0)), dashed(&[9.0, 7.2], 0.3)));
    add(d, square(), cell("dashes in parts of the width") * m, style(solid(Color::rgb(250, 200, 0)), dashed(&[2.5, 1.4], 4.0)));
    add(d, square(), cell("aligned dashes") * m, style(Fill::None, Outline { dash_mode: 1, ..dashed(&[4.0, 3.0], 3.0) }));
    add(d, path("M10 40 H95"), cell("twelve dashes"), style(Fill::None, dashed(&[4.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.0], 3.0)));

    // effects
    let effect = |d: &mut Document, m: Affine, f: &dyn Fn(&mut Object)| {
        add(d, square(), m * Affine::translate((10.0, 10.0)), style(solid(red), line(black, 2.0)));
        last(d, f);
    };
    effect(d, cell("shadow, seen through"), &|o| (o.effects.drop_shadow, o.style.transparency) = (Some(DropShadow::default()), Transparency::Uniform(50.0)));
    effect(d, cell("shadow"), &|o| o.effects.drop_shadow = Some(DropShadow::default()));
    effect(d, cell("blur"), &|o| o.effects.bitmap = vec![BitmapEffect::new("GaussianBlur").with("Radius", 4.0)]);
    effect(d, cell("block shadow"), &|o| o.effects.block_shadow = Some(BlockShadow { offset: kurbo::Vec2::new(8.0, 8.0), color: blue, expand: 2.0, ..Default::default() }));
    let pattern = PatternFill { kind: PatternKind::Checker, fg: black, bg: Color::WHITE, tile: 20.0, angle: 0.0, image: None, transform_with_object: true, vector: false, mirror: 0, source: None };
    effect(d, cell("pattern transparency"), &|o| o.style.transparency = Transparency::Pattern { pattern: pattern.clone(), front: 80.0, back: 0.0 });

    // bitmaps of eight by six pixels
    let rgba: Vec<u8> = (0..48u32).flat_map(|k| [(k % 8 * 36) as u8, (k / 8 * 50) as u8, if (k + k / 8) % 2 == 0 { 40 } else { 220 }, 255]).collect();
    let image = d.add_image(ImageData { width: 8, height: 6, rgba: Arc::new(rgba), encoded: Default::default(), format: "png".into(), name: String::new() });
    let picture = |crop: [f64; 4]| ObjKind::Image(ImageObj { image, w: 80.0, h: 60.0, crop, adjust: Default::default() });
    let plain = || style(Fill::None, Outline::none());
    add(d, picture([0.2, 0.1, 0.7, 0.8]), cell("cropped inside pixels") * m, plain());
    add(d, picture([0.0, 0.0, 1.0, 1.0]), cell("bent, seen through") * m, plain());
    last(d, &|o| {
        let mut bent = EnvelopeEffect::default();
        bent.handles[1] = kurbo::Vec2::new(0.0, 0.2);
        (o.effects.envelope, o.style.transparency) = (Some(bent), Transparency::Uniform(40.0));
    });
    // a table with margins, and one whose cells are apart
    for (name, spacing) in [("table", None), ("table, cells apart", Some((8.0, 6.0)))] {
        let mut t = TableObj::new(2, 2, 90.0, 70.0);
        (t.margins, t.spacing, t.border_width) = ([8.0, 2.0, 12.0, 2.0], spacing, 1.5);
        t.cells[0].text = "Ab".into();
        t.cells[3].text = "cd".into();
        t.cells[1].fill = Some(Color::rgb(250, 200, 0));
        add(d, ObjKind::Table(t), cell(name) * Affine::translate((5.0, 5.0)), style(Fill::None, Outline::none()));
    }
    // points with round and square ends
    let m = cell("dots");
    for (x, cap) in [(25.0, LineCap::Round), (70.0, LineCap::Square)] {
        add(d, path("M0 40 L0 40"), m * Affine::translate((x, 0.0)), style(Fill::None, Outline { cap, ..line(blue, 20.0) }));
    }

    // outlines on one side, a frame with a hole, and dashes as CorelDRAW measures them
    let (m, outside) = (Affine::translate((10.0, 10.0)), |width: f64| Outline { position: OutlinePosition::Outside, ..line(black, width) });
    add(d, path(star), cell("outside, sharp tips"), style(solid(red), outside(5.0)));
    clip(d, cell("clip: ring"), path("M10 10 H90 V70 H10 Z M30 25 H70 V55 H30 Z"), style(solid(red), line(black, 2.0)));
    add(d, word_apart("Aoooo", 40.0, -60.0), cell("text: letters over each other") * Affine::translate((5.0, 60.0)), style(solid(red), outside(4.0)));
    add(d, square(), cell("outside, hairline") * m, style(solid(Color::rgb(250, 200, 0)), outside(0.0)));
    add(d, square(), cell("dashes of a thin line") * m, style(Fill::None, Outline { dash_min_width: HAIRLINE, ..dashed(&[9.0, 7.0], 0.3) }));
    (doc, names)
}

/// A word whose letters stand `apart` percent of a space further away from each other than usual.
fn word_apart(s: &str, size: f64, apart: f64) -> ObjKind {
    ObjKind::Text(TextObj::artistic(s, CharFormat { size, tracking: apart, bold: true, ..Default::default() }))
}

/// A hairline has no sides and keeps CorelDRAW's dashes, whatever width it gets later; AnyVector's own are as long as
/// on its screen.
#[test]
fn hairlines_and_their_dashes_stay_what_they_are() {
    let square = |ol: Outline| {
        let mut doc = Document::new(200.0, 200.0);
        add(&mut doc, rect(80.0, 60.0, [0.0; 4], CornerType::Round), Affine::translate((50.0, 50.0)), style(Fill::None, ol));
        doc
    };
    for position in [OutlinePosition::Inside, OutlinePosition::Outside] {
        let doc = square(Outline { position, ..line(Color::BLACK, 0.0) });
        let v = items(&doc);
        assert!(matches!(v.as_slice(), [Item { shape: Shape::Rectangle { .. }, outline: 1, .. }]), "{v:?}");
    }
    let dashes = |doc: &Document| doc.pages[0].layers[0].objects[0].style.outline.clone();
    let from_corel = Outline { dash_min_width: HAIRLINE, dash: vec![5.0, 2.0], ..line(Color::BLACK, 0.0) };
    let mut back = dashes(&read_back(&square(from_corel.clone())).0);
    assert_eq!((back.dash.clone(), back.dash_min_width), (from_corel.dash.clone(), HAIRLINE));
    assert!((back.dash_lengths()[0] - 5.0 * HAIRLINE).abs() < 0.01, "{back:?}");
    back.width = 1.0;
    assert_eq!(back.dash_lengths(), [5.0, 2.0]);
    // half a point each: more than twice CorelDRAW's hairline
    let own = Outline { dash_min_width: 0.5, dash: vec![HAIRLINE * 6.0, HAIRLINE * 4.0], ..from_corel };
    let back = dashes(&read_back(&square(own.clone())).0);
    assert_eq!(back.dash, [3.0, 2.0]);
    assert!(back.dash_lengths().iter().zip(own.dash_lengths()).all(|(a, b)| (a - b).abs() < 0.01), "{back:?}");
    // thicker lines are measured the same everywhere
    let back = dashes(&read_back(&square(Outline { dash: vec![5.0, 2.0], ..line(Color::BLACK, 3.0) })).0);
    assert_eq!((back.dash, back.dash_min_width), (vec![5.0, 2.0], 0.5));
}

fn read_back(doc: &Document) -> (Document, Vec<String>) {
    let (bytes, notes) = to_bytes(doc, &CorelOptions::default()).unwrap();
    assert_eq!(crate::cdr::detect(&bytes), crate::cdr::CdrKind::CorelDraw);
    (crate::corel::load_from_bytes(&bytes).unwrap(), notes)
}

/// The share of the pixels of a page that clearly differ between two drawings, in percent.
fn differ(a: &Document, b: &Document, page: usize) -> f64 {
    let (v, all) = differences(a, b, page);
    v.len() as f64 * 100.0 / all as f64
}

/// Where the pixels of a page clearly differ between two drawings (page points), and how many there are in all.
/// Each pixel is the mean of 3 x 3, so that a bitmap's thin lines count for what they are.
fn differences(a: &Document, b: &Document, page: usize) -> (Vec<Point>, usize) {
    let draw = |d: &Document| {
        let big = vector_render::render_page_image(d, page, 288.0, Some(Color::WHITE), None, true).unwrap();
        let (w, h, row) = (big.width() / 3, big.height() / 3, big.width() as usize * 4);
        let mut px = tiny_skia::Pixmap::new(w, h).unwrap();
        for (i, v) in px.data_mut().iter_mut().enumerate() {
            let (x, y, c) = (i / 4 % w as usize, i / 4 / w as usize, i % 4);
            let sum: usize = (0..9).map(|k| big.data()[(y * 3 + k / 3) * row + (x * 3 + k % 3) * 4 + c] as usize).sum();
            *v = (sum / 9) as u8;
        }
        px
    };
    let (a, b) = (draw(a), draw(b));
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    let other = a.data().chunks(4).zip(b.data().chunks(4)).enumerate().filter(|(_, (p, q))| (0..3).any(|i| p[i].abs_diff(q[i]) > 48));
    let w = a.width() as usize;
    let v: Vec<Point> = other.map(|(k, _)| Point::new((k % w) as f64 * 0.75, (k / w) as f64 * 0.75)).collect();
    (v, a.data().len() / 4)
}

/// What is not in the file is said, whatever the group it is in becomes: a group, a bitmap, or curves.
#[test]
fn what_is_left_out_is_said() {
    let fill = |r| style(solid(r, 40, 200), Outline::default());
    let mut parts = Document::new(300.0, 200.0);
    add(&mut parts, rect(80.0, 60.0, [0.0; 4], CornerType::Round), Affine::translate((40.0, 40.0)), fill(20));
    add(&mut parts, rect(80.0, 60.0, [0.0; 4], CornerType::Round), Affine::translate((80.0, 70.0)), fill(120));
    add(&mut parts, rect(30.0, 30.0, [0.0; 4], CornerType::Round), Affine::translate((200.0, 40.0)), fill(220));
    let mut kids = std::mem::take(&mut parts.pages[0].layers[0].objects);
    kids[1].url = Some("https://example.com".into());
    kids[2].visible = false;
    let group = Object::new(parts.new_id(), ObjKind::Group(kids), Affine::IDENTITY, Style::default());
    let mut seen_through = group.clone();
    seen_through.style.transparency = Transparency::Uniform(0.5);
    let mut contour = group.clone();
    contour.effects.contour = Some(Default::default());
    for (o, note) in [(group, None), (seen_through, Some(NOTE_BITMAPS)), (contour, Some(NOTE_EFFECTS))] {
        parts.pages[0].layers[0].objects = vec![o];
        let expected: Vec<&str> = note.into_iter().chain([NOTE_HIDDEN, NOTE_DATA]).collect();
        assert_eq!(files(&parts, &CorelOptions::default()).unwrap().1, expected);
    }
    // a comment on the page
    let mut doc = Document::new(300.0, 200.0);
    doc.comments.push(vector_core::document::Comment::new(1, doc.pages[0].id, String::new(), 0, &[Point::new(50.0, 50.0)]));
    assert_eq!(files(&doc, &CorelOptions::default()).unwrap().1, [NOTE_DATA]);
}

/// The items of the first layer of a drawing's first page.
fn items(doc: &Document) -> Vec<Item> {
    let mut b = Builder::new(doc, 300.0);
    b.page(0).layers.remove(0).items
}

#[test]
fn corners_go_clockwise_from_the_upper_right_one() {
    let mut doc = Document::new(100.0, 100.0);
    add(&mut doc, rect(50.0, 40.0, [1.0, 2.0, 3.0, 4.0], CornerType::Round), Affine::IDENTITY, style(solid(0, 0, 0), Outline::none()));
    let Shape::Rectangle { corners, h, .. } = &items(&doc)[0].shape else { panic!() };
    assert!(*h < 0.0);
    assert_eq!(corners.map(|c| (c / UNITS_PER_POINT).round()), [2.0, 3.0, 4.0, 1.0]);
    let (back, _) = read_back(&doc);
    let ObjKind::Rect(r) = &back.pages[0].layers[0].objects[0].kind else { panic!() };
    assert_eq!(r.radii.map(|r| r.round()), [1.0, 2.0, 3.0, 4.0]);
}

#[test]
fn groups_are_seen_through_shape_by_shape_or_as_a_bitmap() {
    let make = |step: f64| {
        let mut doc = Document::new(300.0, 300.0);
        let kid = |x: f64| Object::new(1, rect(50.0, 50.0, [0.0; 4], CornerType::Round), Affine::translate((x, 10.0)), style(solid(9, 9, 9), Outline::none()));
        let mut group = Object::new(3, ObjKind::Group(vec![kid(10.0), kid(10.0 + step)]), Affine::IDENTITY, Style::default());
        group.style.transparency = Transparency::Uniform(25.0);
        group.name = "Glass".into();
        doc.pages[0].layers[0].objects.push(group);
        doc
    };
    // side by side: each shape on its own
    let v = items(&make(60.0));
    let [Item { shape: Shape::Group(kids), transparency, name, .. }] = v.as_slice() else { panic!("{v:?}") };
    assert!(name == "Glass" && *transparency == 0.0);
    assert!(kids.iter().all(|k| (k.transparency - 25.0).abs() < 1e-6));
    // one over the other: a bitmap of both, which has the transparency in its pixels
    let doc = make(30.0);
    let v = items(&doc);
    let [Item { shape: Shape::Picture { bitmap: 1, .. }, transparency, name, .. }] = v.as_slice() else { panic!("{v:?}") };
    assert!(name == "Glass" && *transparency == 0.0);
    let (_, notes) = read_back(&doc);
    assert_eq!(notes, [NOTE_BITMAPS]);
}

/// A layer as the file has it.
#[derive(Debug, PartialEq)]
struct Told {
    kind: u32,
    flags: u32,
    name: String,
    id: Guid,
    objects: usize,
}

/// The layers of each page a drawing is written with, from the front to the back, the master page first.
fn told(doc: &Document) -> (Vec<Vec<Told>>, Vec<String>) {
    let (files, notes) = files(doc, &CorelOptions { previews: false, ..CorelOptions::default() }).unwrap();
    let stream = &files.iter().find(|f| f.name == container::STREAM).unwrap().data;
    let mut pages = vec![];
    for c in lists(stream).iter().flat_map(|(d, s)| chunks(d, s)).filter(|c| c.is_list(b"page")) {
        let layer = |l: &Chunk| {
            let (kind, args) = taken(data(l.list_child(b"lgob").unwrap(), b"loda"));
            let arg = |n: u32| args.iter().find(|(k, _)| *k == n).map(|(_, b)| b.as_slice());
            let text = arg(NAME).map(|b| String::from_utf16(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap());
            let objects = l.children.iter().filter(|c| c.list.is_some() && !c.is_list(b"lgob")).count();
            Told { kind, flags: number_of(data(l, b"flgs")).unwrap_or(0), name: text.unwrap_or_default().trim_end_matches('\0').into(), id: guid(arg(LAYER_ID).unwrap()), objects }
        };
        pages.push(c.list_child(b"gobj").unwrap().children.iter().map(layer).collect());
    }
    (pages, notes)
}

/// Three pages, the first two with a background, and layers for all pages and for the odd ones.
fn with_masters() -> Document {
    let mut doc = Document::new(200.0, 100.0);
    let square = |x: f64, c: Fill| Object::new(900 + x as u64, rect(30.0, 30.0, [0.0; 4], CornerType::Round), Affine::translate((x, 20.0)), style(c, Outline::none()));
    (doc.add_page(1, 200.0, 100.0), doc.add_page(2, 200.0, 100.0));
    for (k, p) in doc.pages.iter_mut().enumerate() {
        p.layers[0].objects.push(square(10.0 + 10.0 * k as f64, solid(200, 30, 30)));
        p.background = (k < 2).then_some(Color::rgb(230, 240, 200));
    }
    for (k, (name, master)) in [("Logo", 1), ("Odd", 2)].into_iter().enumerate() {
        let mut l = Layer::new(800 + k as u64, name);
        (l.master, l.printable) = (master, master == 1);
        l.objects.push(square(100.0 + 40.0 * k as f64, solid(20, 60, 200)));
        doc.pages[0].layers.push(l);
    }
    doc
}

#[test]
fn layers_of_all_pages_are_on_the_master_page() {
    let doc = with_masters();
    let (pages, notes) = told(&doc);
    assert_eq!(notes, [NOTE_MASTER], "the layer of the odd pages is copied");
    let names = |p: &[Told]| p.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&pages[0]), ["Guides", "Desktop", "Logo", "Document Grid"]);
    let logo = &pages[0][2];
    assert_eq!((logo.kind, logo.flags & 0x0fff_ffff & (MASTER | HIDDEN | NOT_PRINTED | LOCKED), logo.objects), (LAYER, MASTER, 1));
    assert_eq!(pages.len(), 4);
    for (k, p) in pages[1..].iter().enumerate() {
        // the guides and the desktop of the master page, the page's guides, its layers, the grid
        let own: Vec<_> = p[3..p.len() - 1].iter().map(|l| (l.name.as_str(), l.objects)).collect();
        let back = if k < 2 { vec![("Background", 1)] } else { vec![] };
        let front = if k % 2 == 0 { vec![("Odd", 1)] } else { vec![] };
        // (the layer of the master page has no name on the others)
        assert_eq!(own, [front, vec![("", 0), ("Layer 1", 1)], back].concat(), "page {}", k + 1);
        let stand_in = p[3..].iter().find(|l| l.name.is_empty()).unwrap();
        assert_eq!((stand_in.id, stand_in.flags & MASTER), (logo.id, MASTER));
        assert!([0, 1, p.len() - 1].iter().zip([0, 1, 3]).all(|(i, j)| p[*i].id == pages[0][j].id && p[*i].name.is_empty()));
        assert!(p.iter().filter(|l| l.name == "Background").all(|l| l.flags & LOCKED != 0));
        assert!(p.iter().filter(|l| l.name == "Odd").all(|l| l.flags & NOT_PRINTED != 0 && l.flags & MASTER == 0));
    }
    // every layer has an identifier of its own
    let mut ids: Vec<_> = pages[1..].iter().flatten().filter(|l| !l.name.is_empty()).map(|l| l.id).collect();
    let n = ids.len();
    (ids.sort(), ids.dedup());
    assert_eq!(ids.len(), n);
    let (back, _) = read_back(&doc);
    (0..3).for_each(|p| assert!(differ(&doc, &back, p) < 0.05, "page {p}"));
}

#[test]
fn layers_that_differ_from_page_to_page_are_copied() {
    // a page of another size, a page number, a lens
    let sizes = {
        let mut doc = with_masters();
        doc.pages[2].width = 300.0;
        doc
    };
    let number = {
        let mut doc = with_masters();
        let mut t = TextObj::artistic("1", CharFormat { size: 20.0, ..Default::default() });
        t.page_number = true;
        doc.pages[0].layers[1].objects.push(Object::new(950, ObjKind::Text(t), Affine::translate((150.0, 80.0)), style(solid(0, 0, 0), Outline::none())));
        doc
    };
    let lens = {
        let mut doc = with_masters();
        doc.pages[0].layers[1].objects[0].effects.lens = Some(vector_core::object::LensEffect::new(vector_core::object::LensKind::Invert));
        doc
    };
    for (what, doc) in [("sizes", sizes), ("number", number), ("lens", lens)] {
        let (pages, notes) = told(&doc);
        assert!(notes.iter().any(|n| n == NOTE_MASTER), "{what}");
        assert_eq!(pages[0].len(), 3, "{what}: the master page has no layer of its own");
        assert!(pages[1..].iter().all(|p| p.iter().filter(|l| l.name == "Logo" && l.objects > 0).count() == 1), "{what}: {pages:?}");
        let (back, _) = read_back(&doc);
        (0..3).for_each(|p| assert!(differ(&doc, &back, p) < 0.05, "{what}, page {p}"));
    }
}

#[test]
fn a_page_has_a_layer_of_its_own() {
    // CorelDRAW needs one to draw on
    let mut doc = with_masters();
    doc.pages[1].layers.clear();
    let (pages, _) = told(&doc);
    let own: Vec<_> = pages[2].iter().filter(|l| l.kind == LAYER).map(|l| l.name.as_str()).collect();
    assert_eq!(own, ["", "Layer 1", "Background"]);
}

#[test]
fn a_drawing_larger_than_the_numbers_of_the_file_is_refused() {
    for x in [1e9, f64::NAN] {
        let mut doc = Document::new(100.0, 100.0);
        add(&mut doc, rect(50.0, 40.0, [0.0; 4], CornerType::Round), Affine::translate((x, 0.0)), style(solid(0, 0, 0), Outline::none()));
        let e = to_bytes(&doc, &CorelOptions::default()).unwrap_err().to_string();
        assert!(e.contains("too large"), "{e}");
    }
    // 100 m are no trouble
    let mut doc = Document::new(100.0, 100.0);
    add(&mut doc, rect(50.0, 40.0, [0.0; 4], CornerType::Round), Affine::translate((283_000.0, 0.0)), style(solid(0, 0, 0), Outline::none()));
    let (back, _) = read_back(&doc);
    let b = back.pages[0].layers[0].objects[0].bounds();
    assert!((b.x0 - 283_000.0).abs() < 0.01 && (b.width() - 50.0).abs() < 0.01, "{b:?}");
}

#[test]
fn what_shows_nothing_is_no_trouble() {
    let mut doc = Document::new(100.0, 100.0);
    let st = || style(solid(9, 9, 9), Outline::none());
    add(&mut doc, ObjKind::Path(Default::default()), Affine::IDENTITY, st());
    add(&mut doc, ObjKind::Text(TextObj::artistic("", CharFormat::default())), Affine::translate((20.0, 20.0)), st());
    add(&mut doc, ObjKind::Text(TextObj::artistic("   ", CharFormat::default())), Affine::translate((20.0, 20.0)), st());
    add(&mut doc, ObjKind::Group(vec![]), Affine::IDENTITY, st());
    add(&mut doc, rect(0.0, 0.0, [0.0; 4], CornerType::Round), Affine::IDENTITY, st());
    add(&mut doc, rect(30.0, 30.0, [0.0; 4], CornerType::Round), Affine::scale(0.0), st());
    add(&mut doc, ObjKind::Symbol(77), Affine::IDENTITY, st());
    add(&mut doc, path("M10 10"), Affine::IDENTITY, style(Fill::None, line(Color::BLACK, 1.0)));
    for effect in [0, 1, 2] {
        add(&mut doc, ObjKind::Path(Default::default()), Affine::IDENTITY, st());
        let o = doc.pages[0].layers[0].objects.last_mut().unwrap();
        match effect {
            0 => o.effects.drop_shadow = Some(Default::default()),
            1 => o.effects.lens = Some(vector_core::object::LensEffect::new(vector_core::object::LensKind::Invert)),
            _ => o.style.transparency = Transparency::Uniform(50.0),
        }
    }
    add(&mut doc, rect(30.0, 30.0, [0.0; 4], CornerType::Round), Affine::translate((50.0, 50.0)), st());
    let (back, _) = read_back(&doc);
    assert!(differ(&doc, &back, 0) < 0.05);
    assert_eq!(back.pages[0].layers[0].objects.len(), 1, "{:?}", back.pages[0].layers[0].objects.iter().map(|o| o.kind.type_name()).collect::<Vec<_>>());
}

#[test]
fn symbols_and_groups_come_to_an_end() {
    let mut doc = Document::new(100.0, 100.0);
    let st = || style(solid(9, 9, 9), Outline::none());
    let square = Object::new(5, rect(30.0, 30.0, [0.0; 4], CornerType::Round), Affine::IDENTITY, st());
    let again = |id: u64, of: u64| Object::new(id, ObjKind::Symbol(of), Affine::translate((40.0, 0.0)), Style::default());
    // a symbol with itself in it, by way of another one
    let def = |id: u64, objects: Vec<Object>| vector_core::document::SymbolDef { id, name: String::new(), objects, link: None };
    doc.symbols = vec![def(50, vec![square.clone(), again(6, 51)]), def(51, vec![again(7, 50)])];
    add(&mut doc, ObjKind::Symbol(50), Affine::IDENTITY, Style::default());
    let (files, _) = files(&doc, &CorelOptions { previews: false, ..CorelOptions::default() }).unwrap();
    assert!(!files.is_empty());
    // groups in groups, as many as Ctrl+G held down makes, with the stack that the program has
    let deep = move || {
        let mut o = square;
        for id in 0..200 {
            o = Object::new(100 + id, ObjKind::Group(vec![o]), Affine::IDENTITY, Style::default());
        }
        let mut doc = Document::new(100.0, 100.0);
        doc.pages[0].layers[0].objects.push(o);
        let (back, _) = read_back(&doc);
        assert!(differ(&doc, &back, 0) < 0.05);
    };
    std::thread::Builder::new().stack_size(8 << 20).spawn(deep).unwrap().join().unwrap();
}

#[test]
fn a_table_has_a_powerclip_only_where_a_cell_cuts_its_text() {
    fn clips(items: &[Item]) -> usize {
        let inner = |i: &Item| if let Shape::Group(kids) = &i.shape { clips(kids) } else { 0 };
        items.iter().map(|i| i.contents.is_some() as usize + inner(i)).sum()
    }
    // (a letter wider than the cell)
    for (size, n) in [(20.0, 0), (110.0, 1)] {
        let mut doc = Document::new(200.0, 200.0);
        let mut t = vector_core::object::TableObj::new(1, 2, 160.0, 160.0);
        (t.cells[0].text, t.text_format.size) = ("W".into(), size);
        add(&mut doc, ObjKind::Table(t), Affine::translate((20.0, 20.0)), style(Fill::None, Outline::none()));
        assert_eq!(clips(&items(&doc)), n, "{size}");
        let (back, _) = read_back(&doc);
        assert!(differ(&doc, &back, 0) < 0.05, "{size}");
    }
}

#[test]
fn fills_and_outlines_print_over_what_is_under_them() {
    let mut doc = Document::new(100.0, 100.0);
    for (over_fill, over_line) in [(false, false), (true, false), (false, true)] {
        let st = Style { overprint_fill: over_fill, overprint_outline: over_line, ..style(solid(9, 9, 9), line(Color::BLACK, 2.0)) };
        add(&mut doc, rect(30.0, 30.0, [0.0; 4], CornerType::Round), Affine::IDENTITY, st);
    }
    let mut b = Builder::new(&doc, 300.0);
    b.page(0);
    assert_eq!(b.tables.fills.iter().map(|(_, over)| *over).collect::<Vec<_>>(), [false, true]);
    assert_eq!(b.tables.outlines.iter().map(|p| p.overprint).collect::<Vec<_>>(), [false, true]);
    // one number of the records is another: the second after the color
    fn all(b: Block) -> Vec<u8> {
        match b {
            Block::Data(_, v) | Block::Raw(_, v) => v,
            Block::List(_, v) => v.into_iter().flat_map(all).collect(),
        }
    }
    let differ = |a: Block, b: Block| {
        let (a, b) = (all(a), all(b));
        let v: Vec<_> = a.iter().zip(&b).filter(|(a, b)| a != b).collect();
        assert!(a.len() == b.len() && v == [(&0, &1)], "{v:?}");
    };
    let id: Guid = [7; 16];
    differ(uniform_fill(2, &id, Color::BLACK, false), uniform_fill(2, &id, Color::BLACK, true));
    differ(outline(2, &id, Some(&b.tables.outlines[0])), outline(2, &id, Some(&b.tables.outlines[1])));
}

#[test]
fn the_texts_and_the_colors_of_the_document_go_along() {
    let mut doc = Document::new(100.0, 100.0);
    add(&mut doc, rect(30.0, 30.0, [0.0; 4], CornerType::Round), Affine::IDENTITY, style(solid(9, 9, 9), Outline::none()));
    let text = |doc: &Document, name: &str| {
        let (files, _) = files(doc, &CorelOptions { previews: false, ..CorelOptions::default() }).unwrap();
        String::from_utf8(files.into_iter().find(|f| f.name == name).unwrap().data).unwrap()
    };
    // as CorelDRAW has it when nothing was said
    assert!(!text(&doc, "color/color.xml").contains("ColorProfile") && !text(&doc, "metadata/metadata.xml").contains("<Title"));
    (doc.info.title, doc.info.keywords, doc.info.notes) = ("Sign <1>".into(), "a & b".into(), "Two\nlines".into());
    (doc.info.author, doc.info.subject, doc.info.copyright) = ("Someone".into(), "Signs".into(), "Nobody".into());
    doc.settings.color.cmyk = false;
    doc.settings.color.cmyk_profile = "Coated FOGRA39 (ISO 12647-2:2004)".into();
    doc.settings.color.intent = vector_core::document::RenderingIntent::Saturation;
    let xml = text(&doc, "metadata/metadata.xml");
    for s in ["<Title>Sign &lt;1&gt;</Title>", "<Keywords>a &amp; b</Keywords>", "<Author>Someone</Author>", "<Subject>Signs</Subject>", "<Copyright>Nobody</Copyright>"] {
        assert!(xml.contains(s), "{s} in {xml}");
    }
    let xml = text(&doc, "color/color.xml");
    let at = |s: &str| xml.find(s).unwrap_or_else(|| panic!("{s} in {xml}"));
    // CorelDRAW forgets the model and the intent when it doesn't know the last profile
    assert!(at("id=\"Grayscale\"") < at("id=\"Cmyk\">Coated FOGRA39") && at("id=\"Cmyk\"") < at("id=\"Rgb\">sRGB") && at("id=\"Rgb\"") < at("<ColorModel>Rgb<"));
    assert!(xml.contains("<RenderingIntent>Saturation</RenderingIntent>"));
    let (back, _) = read_back(&doc);
    assert_eq!(back.settings.color.cmyk_profile, doc.settings.color.cmyk_profile);
}

#[test]
fn drawings_look_the_same_when_read_back() {
    let mut wrong = vec![];
    for (name, doc) in [("shapes", shapes()), ("fountains", fountains()), ("pictures", pictures()), ("texts", texts()), ("leaflet", leaflet())] {
        let (back, notes) = read_back(&doc);
        assert_eq!(back.pages.len(), doc.pages.len());
        for p in 0..doc.pages.len() {
            let d = differ(&doc, &back, p);
            println!("{name} page {p}: {d:.3}% {notes:?}");
            if d > 0.05 {
                wrong.push(format!("{name} page {p}: {d:.3}%"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn what_coreldraw_draws_otherwise_looks_the_same_when_read_back() {
    let (doc, names) = odd();
    let (back, notes) = read_back(&doc);
    println!("{notes:?}");
    let (v, _) = differences(&doc, &back, 0);
    let mut wrong: BTreeMap<&str, usize> = BTreeMap::new();
    for p in v {
        let k = ((p.x - 10.0).max(0.0) / 110.0) as usize + ((p.y - 10.0).max(0.0) / 90.0) as usize * 5;
        *wrong.entry(names.get(k).copied().unwrap_or("beside")).or_default() += 1;
    }
    println!("{wrong:?}");
    // (a cell has 17 600 pixels; a bitmap's edges may differ here and there)
    wrong.retain(|_, n| *n > 60);
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn genuine_drawings_look_the_same_written_again() {
    let dir = format!("{}/tests/fixtures/corel", env!("CARGO_MANIFEST_DIR"));
    let mut wrong = vec![];
    for e in std::fs::read_dir(dir).unwrap() {
        let path = e.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".cdr") {
            continue;
        }
        let Ok(doc) = crate::corel::load_from_bytes(&std::fs::read(&path).unwrap()) else { continue };
        let (back, notes) = read_back(&doc);
        assert_eq!(back.pages.len(), doc.pages.len(), "{name}");
        for p in 0..doc.pages.len() {
            let d = differ(&doc, &back, p);
            println!("{name} page {p}: {d:.3}% {notes:?}");
            if d > 0.2 {
                wrong.push(format!("{name} page {p}: {d:.3}% {notes:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Writes drawings to `target/cdr/` to open in CorelDRAW, as AnyVector saves them, with pictures of how their pages
/// look here: `cargo test -p vector-io --lib write_drawings_for_coreldraw -- --ignored`.
#[test]
#[ignore]
fn write_drawings_for_coreldraw() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/cdr");
    std::fs::create_dir_all(&dir).unwrap();
    let load = |name: &str| {
        let path = format!("{}/tests/fixtures/corel/{name}.cdr", env!("CARGO_MANIFEST_DIR"));
        let mut doc = crate::corel::load_from_bytes(&std::fs::read(path).unwrap()).unwrap();
        doc.info = Default::default();
        doc
    };
    let mut plain = Document::new(595.0, 842.0);
    add(&mut plain, rect(200.0, 100.0, [0.0; 4], CornerType::Round), Affine::translate((100.0, 100.0)), style(solid(230, 30, 40), line(Color::BLACK, 2.0)));
    let own = [("plain", plain), ("shapes", shapes()), ("fountains", fountains()), ("pictures", pictures()), ("texts", texts()), ("effects", odd().0), ("leaflet", leaflet()), ("masters", with_masters())];
    let drawings = own.into_iter().map(|(n, d)| (n.to_string(), d)).chain(GENUINE.iter().map(|n| (format!("again-{n}"), load(n))));
    let opts = crate::cdr::SaveOptions { coreldraw: true, ..Default::default() };
    for (name, doc) in drawings {
        let notes = crate::cdr::save_with_notes(&doc, &dir.join(format!("{name}.cdr")), &opts).unwrap();
        println!("{name}: {notes:?}");
        for p in 0..doc.pages.len() {
            let picture = vector_render::render_page_image(&doc, p, 96.0, Some(Color::WHITE), None, true).unwrap();
            picture.save_png(dir.join(format!("{name}-{}.png", p + 1))).unwrap();
        }
    }
    // a drawing of CorelDRAW's own in a file of AnyVector's: which of the two is wrong when the others don't open
    let mut from = zip::ZipArchive::new(std::io::Cursor::new(crate::cdr::save_to_bytes(&load("shapes-x5"), &opts).unwrap())).unwrap();
    let mut to = zip::ZipWriter::new(std::fs::File::create(dir.join("control.cdr")).unwrap());
    for k in 0..from.len() {
        let f = from.by_index_raw(k).unwrap();
        if f.name().unwrap() == container::STREAM {
            to.start_file(container::STREAM, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
            std::io::Write::write_all(&mut to, &genuine("shapes-x5")).unwrap();
        } else {
            to.raw_copy_file(f).unwrap();
        }
    }
    to.finish().unwrap();
}
