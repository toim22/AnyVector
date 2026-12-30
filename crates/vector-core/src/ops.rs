//! Document operations (arrange, shaping, alignment…). All operate on top-level objects of a page.

use crate::document::Document;
use crate::geom::{self, BoolOp};
use crate::object::{BlendObj, ObjId, ObjKind, Object, ShadowPart};
use crate::path::NodePath;
use kurbo::{Affine, BezPath, Point, Rect, Shape, Vec2};

/// Where the given objects live: (page, layer, index), only top-level ones.
fn locs(doc: &Document, ids: &[ObjId]) -> Vec<(usize, usize, usize, ObjId)> {
    if ids.len() > 8 {
        let mut want: std::collections::HashSet<ObjId> = ids.iter().copied().collect();
        if want.len() == ids.len() {
            let mut v = Vec::with_capacity(want.len());
            for (p, pg) in doc.pages.iter().enumerate() {
                for (l, layer) in pg.layers.iter().enumerate() {
                    for (i, o) in layer.objects.iter().enumerate() {
                        if want.remove(&o.id) {
                            v.push((p, l, i, o.id));
                            if want.is_empty() {
                                return v;
                            }
                        }
                    }
                }
            }
            return v;
        }
    }
    let mut v: Vec<(usize, usize, usize, ObjId)> = ids.iter().filter_map(|id| doc.locate(*id).map(|(p, l, i)| (p, l, i, *id))).collect();
    v.sort();
    v
}

pub use crate::order::{can_place, can_place_by, can_reorder, can_reverse, place_relative, reorder, reverse_order, Order};

pub fn group(doc: &mut Document, ids: &[ObjId]) -> Option<ObjId> {
    let ls = locs(doc, ids);
    if ls.is_empty() {
        return group_inside(doc, ids);
    }
    let (p, l, at, _) = *ls.last().unwrap();
    let mut children = vec![];
    for (_, _, _, id) in &ls {
        if let Some(o) = doc.remove(*id) {
            children.push(o);
        }
    }
    let at = at + 1 - children.len().min(at + 1);
    let gid = doc.new_id();
    let g = Object::new(gid, ObjKind::Group(children), Affine::IDENTITY, Default::default());
    let layer = &mut doc.pages[p].layers[l];
    let at = at.min(layer.objects.len());
    layer.objects.insert(at, g);
    Some(gid)
}

/// Group objects that are all in the same group (or the same PowerClip's contents), picked with
/// Ctrl+click (#151): the new group goes inside that group, where the topmost of them was.
fn group_inside(doc: &mut Document, ids: &[ObjId]) -> Option<ObjId> {
    let (p, l, path) = doc.list_path(*ids.first()?)?;
    let parent = &path[..path.len() - 1];
    for id in ids {
        let (q, m, other) = doc.list_path(*id)?;
        if (q, m) != (p, l) || other[..other.len() - 1] != *parent {
            return None;
        }
    }
    let gid = doc.new_id();
    let (list, _) = doc.siblings_mut(ids[0])?;
    let at: Vec<usize> = (0..list.len()).filter(|&i| ids.contains(&list[i].id)).collect();
    let top = *at.last()?;
    let mut children: Vec<Object> = at.iter().rev().map(|&i| list.remove(i)).collect();
    children.reverse();
    let at = top + 1 - children.len();
    list.insert(at, Object::new(gid, ObjKind::Group(children), Affine::IDENTITY, Default::default()));
    Some(gid)
}

pub fn ungroup(doc: &mut Document, ids: &[ObjId], all: bool) -> Vec<ObjId> {
    let mut out = vec![];
    for id in ids {
        let Some((p, l, i)) = doc.locate(*id) else {
            // a group inside a group or a PowerClip (picked with Ctrl+click, #151): its objects
            // take its place there
            if !matches!(doc.find(*id).map(|o| &o.kind), Some(ObjKind::Group(_))) {
                out.push(*id);
                continue;
            }
            let Some((list, i)) = doc.siblings_mut(*id) else {
                out.push(*id);
                continue;
            };
            let ObjKind::Group(children) = list.remove(i).kind else { continue };
            let insert: Vec<Object> = if all { children.into_iter().flat_map(flatten_groups).collect() } else { children };
            out.extend(insert.iter().map(|c| c.id));
            list.splice(i..i, insert);
            continue;
        };
        let o = doc.pages[p].layers[l].objects[i].clone();
        if let ObjKind::Group(children) = o.kind {
            doc.pages[p].layers[l].objects.remove(i);
            let mut insert = vec![];
            for c in children {
                if all {
                    insert.extend(flatten_groups(c));
                } else {
                    insert.push(c);
                }
            }
            out.extend(insert.iter().map(|c| c.id));
            doc.pages[p].layers[l].objects.splice(i..i, insert);
        } else {
            out.push(*id);
        }
    }
    out
}

fn flatten_groups(o: Object) -> Vec<Object> {
    match o.kind {
        ObjKind::Group(c) => c.into_iter().flat_map(flatten_groups).collect(),
        _ => vec![o],
    }
}

/// Combine selected objects into one curve (keeps the last-selected object's style, like the original).
pub fn combine(doc: &mut Document, ids: &[ObjId]) -> Option<ObjId> {
    let ls = locs(doc, ids);
    if ls.len() < 2 {
        return None;
    }
    let style_src = ids.last().and_then(|i| doc.find(*i)).map(|o| o.style.clone()).unwrap_or_default();
    let mut np = NodePath::new();
    for (_, _, _, id) in &ls {
        if let Some(o) = doc.find(*id) {
            for leaf in leaves(o) {
                if let Some(c) = leaf.to_curve() {
                    np.subpaths.extend(c.subpaths);
                }
            }
        }
    }
    let (p, l, at, _) = ls[0];
    for (_, _, _, id) in &ls {
        doc.remove(*id);
    }
    let nid = doc.new_id();
    let mut style = style_src;
    style.even_odd = true;
    let o = Object::new(nid, ObjKind::Path(np), Affine::IDENTITY, style);
    let layer = &mut doc.pages[p].layers[l];
    layer.objects.insert(at.min(layer.objects.len()), o);
    Some(nid)
}

pub fn leaves(o: &Object) -> Vec<&Object> {
    match &o.kind {
        ObjKind::Group(c) => c.iter().flat_map(leaves).collect(),
        _ => vec![o],
    }
}

/// Break a combined curve into one object per subpath, and artistic text into lines, then words,
/// then characters, each still text.
pub fn break_apart(doc: &mut Document, ids: &[ObjId]) -> Vec<ObjId> {
    let mut out = vec![];
    for id in ids {
        // one inside a group too, where a word can lose its contour first (#183)
        let Some(o) = doc.siblings_mut(*id).map(|(list, i)| list[i].clone()) else { continue };
        let np = match &o.kind {
            ObjKind::Path(np) => np.clone(),
            // text stays text (#98); only a warped text, whose glyphs aren't where its layout puts
            // them, still becomes curves
            ObjKind::Text(t) if !o.effects.warps_geometry() => {
                match break_text(doc, &o, t) {
                    Some(parts) => {
                        out.extend(parts.iter().map(|o| o.id));
                        if let Some((list, i)) = doc.siblings_mut(*id) {
                            list.splice(i..=i, parts);
                        }
                    }
                    None => out.push(*id),
                }
                continue;
            }
            ObjKind::Text(_) => match o.to_curve() {
                Some(c) => c,
                None => continue,
            },
            // a dimension into its lines and its value, which is text from then on (#179)
            ObjKind::Dimension(_) => {
                let parts = crate::dimensions::dimension_pieces(&o, false, || doc.new_id());
                out.extend(parts.iter().map(|x| x.id));
                if let Some((list, i)) = doc.siblings_mut(*id) {
                    list.splice(i..=i, parts);
                }
                continue;
            }
            _ => continue,
        };
        if np.subpaths.len() < 2 {
            out.push(*id);
            continue;
        }
        let mut parts = vec![];
        for sp in np.subpaths {
            let nid = doc.new_id();
            let np = NodePath { subpaths: vec![sp] };
            let mut no = Object::new(nid, ObjKind::Path(np.clone()), Affine::IDENTITY, o.style.clone());
            no.effects = o.effects.clone();
            if matches!(o.kind, ObjKind::Text(_)) {
                // (these curves are already where the effects drew them)
                no.become_curve(np);
            }
            parts.push(no);
            out.push(nid);
        }
        if let Some((list, i)) = doc.siblings_mut(*id) {
            list.splice(i..=i, parts);
        }
    }
    out
}

/// The shadows of `o` that are drawn, so that Break Apart can separate them (#105): none on a
/// lens; an inner shadow only on shapes and curves whose outline is in front of the fill.
pub fn drawn_shadows(o: &Object) -> Vec<ShadowPart> {
    let o = &*o.shown();
    let mut v = vec![];
    if o.effects.lens.is_some() {
        return v;
    }
    if o.effects.drop_shadow.is_some() {
        v.push(ShadowPart::Drop);
    }
    if o.effects.block_shadow.is_some() {
        v.push(ShadowPart::Block);
    }
    let shape = !matches!(o.kind, ObjKind::Group(_) | ObjKind::PowerClip { .. } | ObjKind::Blend(_) | ObjKind::Symbol(_) | ObjKind::Image(_) | ObjKind::Text(_) | ObjKind::Table(_) | ObjKind::Dimension(_));
    if o.effects.inner_shadow.is_some() && shape && !o.style.outline.behind_fill {
        v.push(ShadowPart::Inner);
    }
    v
}

/// A drop or inner shadow drawn alone: straight RGBA pixels and the page area they cover.
pub struct ShadowRaster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub at: Rect,
}

/// Break the shadows off objects (Break Apart on a shadowed object, #105):
/// a block shadow becomes a curve filled with its color, a drop or inner shadow a bitmap, which
/// `raster` draws (vector-core has no renderer). Drop and block shadows go right behind their
/// object, an inner shadow right in front of it; the object keeps everything but the shadows.
/// Returns the new objects and the objects, in stacking order; an object without a shadow is
/// returned as it is.
pub fn break_shadows(doc: &mut Document, ids: &[ObjId], raster: &mut dyn FnMut(&Document, &Object, ShadowPart) -> Option<ShadowRaster>) -> Vec<ObjId> {
    let mut out = vec![];
    for id in ids {
        let Some(mut o) = doc.find(*id).cloned() else { continue };
        let parts = drawn_shadows(&o);
        // a PowerClip casts its drop shadow as a whole, whether the shadow is its own or its
        // frame's; the others are the frame's
        o.effects.drop_shadow = o.cast_shadow().cloned();
        let of = o.shown().into_owned();
        let (mut behind, mut front) = (vec![], vec![]);
        for part in &parts {
            let made = match part {
                ShadowPart::Block => of.effects.block_shadow.as_ref().and_then(|b| block_shadow_object(doc, &of, b)),
                _ => {
                    let from = if *part == ShadowPart::Drop { &o } else { &of };
                    raster(doc, from, *part).and_then(|r| shadow_bitmap_object(doc, from, *part, r))
                }
            };
            if let Some(no) = made {
                if *part == ShadowPart::Inner {
                    front.push(no);
                } else {
                    behind.push(no);
                }
            }
        }
        let Some((objects, i)) = doc.siblings_mut(*id) else { continue };
        objects[i].edit_shown(|src| {
            for part in &parts {
                match part {
                    ShadowPart::Drop => src.effects.drop_shadow = None,
                    ShadowPart::Block => src.effects.block_shadow = None,
                    ShadowPart::Inner => src.effects.inner_shadow = None,
                }
            }
        });
        let n = behind.len();
        out.extend(behind.iter().map(|o| o.id));
        out.push(*id);
        out.extend(front.iter().map(|o| o.id));
        for (k, no) in behind.into_iter().enumerate() {
            objects.insert(i + k, no);
        }
        for (k, no) in front.into_iter().enumerate() {
            objects.insert(i + n + 1 + k, no);
        }
    }
    out
}

/// The style of a shadow broken off `o`: no outline, and `o`'s uniform transparency (it was
/// drawn with it).
fn shadow_style(o: &Object, fill: crate::style::Fill) -> crate::style::Style {
    let mut st = crate::style::Style { fill, outline: crate::style::Outline::none(), ..Default::default() };
    if let crate::style::Transparency::Uniform(_) = o.style.transparency {
        st.transparency = o.style.transparency.clone();
    }
    st
}

/// The block shadow of `o` as a curve.
fn block_shadow_object(doc: &mut Document, o: &Object, b: &crate::object::BlockShadow) -> Option<Object> {
    let path = b.swept_path(o);
    if path.elements().is_empty() {
        return None;
    }
    let mut st = shadow_style(o, crate::style::Fill::Solid(b.color));
    st.overprint_fill = b.overprint;
    let mut no = Object::new(doc.new_id(), ObjKind::Path(NodePath::from_bez(&path)), Affine::IDENTITY, st);
    no.printable = o.printable;
    Some(no)
}

/// A drop or inner shadow drawn by [`break_shadows`]' `raster`, as a bitmap.
fn shadow_bitmap_object(doc: &mut Document, o: &Object, part: ShadowPart, r: ShadowRaster) -> Option<Object> {
    if r.width == 0 || r.height == 0 || r.rgba.len() != (r.width * r.height * 4) as usize || r.at.width() <= 0.0 || r.at.height() <= 0.0 {
        return None;
    }
    let name = if part == ShadowPart::Inner { "Inner Shadow" } else { "Drop Shadow" };
    let data = crate::document::ImageData { width: r.width, height: r.height, rgba: std::sync::Arc::new(r.rgba), encoded: std::sync::Arc::new(vec![]), format: "png".into(), name: name.into() };
    let image = doc.add_image(data);
    let mut st = shadow_style(o, crate::style::Fill::None);
    // a drop shadow keeps its merge mode (Multiply by default)
    if part == ShadowPart::Drop {
        st.merge = o.effects.drop_shadow.as_ref().map(|s| s.merge).unwrap_or_default();
    }
    let img = crate::object::ImageObj { image, w: r.at.width(), h: r.at.height(), crop: [0.0, 0.0, 1.0, 1.0], adjust: Default::default() };
    let mut no = Object::new(doc.new_id(), ObjKind::Image(img), Affine::translate(r.at.origin().to_vec2()), st);
    no.printable = o.printable;
    Some(no)
}

/// What the next Break Apart of a text splits it into.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextBreak {
    Lines,
    Words,
    Chars,
}

/// Word separators: space, tab and the wide spaces. No-break spaces and hyphens keep words together.
fn is_word_separator(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{2002}' | '\u{2003}' | '\u{2004}' | '\u{2005}' | '\u{2006}' | '\u{2009}' | '\u{200A}' | '\u{3000}')
}

/// Combining marks stay with the character before them.
fn is_mark(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// The words of `chars[a..b]` as char ranges.
fn word_ranges(chars: &[char], a: usize, b: usize) -> Vec<(usize, usize)> {
    let sep = |c: char| is_word_separator(c) || crate::text::is_para_end(c);
    let mut out = vec![];
    let mut i = a;
    while i < b {
        while i < b && sep(chars[i]) {
            i += 1;
        }
        let start = i;
        while i < b && !sep(chars[i]) {
            i += 1;
        }
        if start < i {
            out.push((start, i));
        }
    }
    out
}

/// The lines (split at paragraph ends, not where paragraph text wraps), without the spaces at
/// their ends; empty lines are left out.
fn line_ranges(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut start = 0;
    for i in 0..=chars.len() {
        if i == chars.len() || crate::text::is_para_end(chars[i]) {
            let (mut a, mut b) = (start, i);
            while a < b && is_word_separator(chars[a]) {
                a += 1;
            }
            while b > a && is_word_separator(chars[b - 1]) {
                b -= 1;
            }
            if a < b {
                out.push((a, b));
            }
            start = i + 1;
        }
    }
    out
}

/// The characters as ranges, spaces left out.
fn char_ranges(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    for (i, &c) in chars.iter().enumerate() {
        if is_mark(c) {
            if let Some(last) = out.last_mut().filter(|r| r.1 == i) {
                last.1 = i + 1;
                continue;
            }
        }
        if !c.is_whitespace() {
            out.push((i, i + 1));
        }
    }
    out
}

/// The level the next Break Apart of this text splits at, or `None` when it stays as it is: one
/// character, or text Break Apart doesn't split (on a path, vertical, paragraph text, lists, drop
/// caps, page numbers).
pub fn next_text_break(t: &crate::text::TextObj) -> Option<TextBreak> {
    use crate::text::TextKind;
    if t.on_path.is_some() || t.vertical || t.page_number || t.list.is_some() || t.drop_cap.is_some() || !matches!(t.kind, TextKind::Artistic) {
        return None;
    }
    let chars: Vec<char> = t.content.chars().collect();
    if line_ranges(&chars).len() > 1 {
        return Some(TextBreak::Lines);
    }
    if word_ranges(&chars, 0, chars.len()).len() > 1 {
        return Some(TextBreak::Words);
    }
    (char_ranges(&chars).len() > 1).then_some(TextBreak::Chars)
}

/// One text object per line, word or character of `t` (the next level, [`next_text_break`]), each
/// where its characters were and with their formatting. `None` when the text stays as it is.
pub fn break_text(doc: &mut Document, src: &Object, t: &crate::text::TextObj) -> Option<Vec<Object>> {
    use crate::text::{Span, TextAlign};
    let level = next_text_break(t)?;
    let chars: Vec<char> = t.content.chars().collect();
    let ranges = match level {
        TextBreak::Lines => line_ranges(&chars),
        TextBreak::Words => word_ranges(&chars, 0, chars.len()),
        TextBreak::Chars => char_ranges(&chars),
    };
    let lay = crate::text::layout(t);
    if lay.carets.len() < chars.len() {
        return None;
    }
    let mut out = vec![];
    for (a, b) in ranges {
        let mut nt = t.clone();
        nt.content = chars[a..b].iter().collect();
        nt.spans = t
            .spans
            .iter()
            .filter_map(|s| {
                let (s0, s1) = (s.start.max(a), s.end.min(b));
                (s0 < s1).then(|| Span { start: s0 - a, end: s1 - a, format: s.format.clone() })
            })
            .collect();
        // the piece's position already has its line's alignment and indents
        nt.align = TextAlign::Left;
        nt.first_indent = 0.0;
        nt.left_indent = 0.0;
        nt.right_indent = 0.0;
        nt.link_next = None;
        nt.link_prev = None;
        let (x, baseline, _) = lay.carets[a];
        let mut o = src.clone();
        o.id = doc.new_id();
        o.kind = ObjKind::Text(nt);
        o.transform = src.transform * Affine::translate((x, baseline));
        out.push(o);
    }
    (!out.is_empty()).then_some(out)
}

pub fn convert_to_curves(doc: &mut Document, ids: &[ObjId]) -> Vec<ObjId> {
    let mut out = vec![];
    for id in ids {
        let Some(o) = doc.find(*id).cloned() else { continue };
        match &o.kind {
            ObjKind::Group(_) | ObjKind::PowerClip { .. } => {
                let child_ids: Vec<ObjId> = o.children().iter().map(|c| c.id).collect();
                doc.find_mut(*id).unwrap().hand_down_perspective();
                convert_to_curves(doc, &child_ids);
                out.push(*id);
                continue;
            }
            ObjKind::Path(_) if o.effects.perspective.is_some() => {}
            ObjKind::Path(_) | ObjKind::Image(_) | ObjKind::Symbol(_) => {
                out.push(*id);
                continue;
            }
            ObjKind::Text(t) => {
                // text: one curve per color group, grouped if multicolor
                let layout = crate::text::layout(t);
                let groups = layout.colored_paths();
                let target = doc.find_mut(*id).unwrap();
                if groups.len() <= 1 {
                    let warped = target.apply_warps(target.transform * layout.to_path());
                    target.become_curve(NodePath::from_bez(&warped));
                } else {
                    let mut children = vec![];
                    let base_style = target.style.clone();
                    let tr = target.transform;
                    let mut ids_new = vec![];
                    for _ in 0..groups.len() {
                        ids_new.push(0);
                    }
                    let _ = ids_new;
                    for (c, path) in groups {
                        let mut st = base_style.clone();
                        if let Some(c) = c {
                            st.fill = crate::style::Fill::Solid(c);
                        }
                        children.push((st, target.apply_warps(tr * path)));
                    }
                    let mut objs = vec![];
                    for (st, p) in children {
                        let nid = doc.new_id();
                        let mut c = Object::new(nid, ObjKind::Path(NodePath::new()), Affine::IDENTITY, st);
                        c.effects.plane = o.effects.plane.clone();
                        c.become_curve(NodePath::from_bez(&p));
                        objs.push(c);
                    }
                    let target = doc.find_mut(*id).unwrap();
                    target.become_curve(NodePath::new());
                    target.kind = ObjKind::Group(objs);
                    target.style = Default::default();
                }
                out.push(*id);
                continue;
            }
            // a dimension: its lines and its value are curves of their own, as they are drawn
            // differently (#179)
            ObjKind::Dimension(_) => {
                let parts = crate::dimensions::dimension_pieces(&o, true, || doc.new_id());
                let target = doc.find_mut(*id).unwrap();
                target.kind = ObjKind::Group(parts);
                target.transform = Affine::IDENTITY;
                target.style = Default::default();
                target.effects = Default::default();
                out.push(*id);
                continue;
            }
            _ => {}
        }
        if let Some(c) = o.to_curve() {
            doc.find_mut(*id).unwrap().become_curve(c);
            out.push(*id);
        }
    }
    out
}

pub use crate::shaping::{shaping, shaping_check, shaping_has_effect, Refusal, Shaping};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Align {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlignTo {
    /// Last selected object (the original's default).
    LastSelected,
    FirstSelected,
    Selection,
    Page,
    PageEdge,
    /// The center of the page: each object lines its edge or center up with it.
    PageCenter,
    /// The nearest grid line, for each object on its own.
    Grid,
    Point(f64, f64),
}

/// Align and Distribute ▸ Text: what of a text object lines up vertically.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TextSource {
    FirstBaseline,
    LastBaseline,
    #[default]
    BoundingBox,
}

pub fn align(doc: &mut Document, ids: &[ObjId], how: Align, to: AlignTo, page: usize, use_outline: bool) {
    align_ex(doc, ids, how, to, page, use_outline, TextSource::BoundingBox)
}

/// [`align`], with the baselines of text objects when `text` says so.
pub fn align_ex(doc: &mut Document, ids: &[ObjId], how: Align, to: AlignTo, page: usize, use_outline: bool, text: TextSource) {
    if ids.is_empty() {
        return;
    }
    let b = |doc: &Document, id: ObjId| -> Rect {
        let Some(o) = doc.find(id) else { return Rect::ZERO };
        let r = if use_outline { o.visual_bounds() } else { doc.bounds_of(o) };
        if let (ObjKind::Text(t), TextSource::FirstBaseline | TextSource::LastBaseline) = (&o.kind, text) {
            let l = crate::text::layout(t);
            let mut lines = l.lines.iter().filter(|l| !l.hidden);
            let line = if text == TextSource::FirstBaseline { lines.next() } else { lines.next_back() };
            if let Some(line) = line {
                let (a, c) = (o.drawn_point(Point::new(line.x0, line.baseline)), o.drawn_point(Point::new(line.x1, line.baseline)));
                return Rect::new(r.x0, a.y.min(c.y), r.x1, a.y.max(c.y));
            }
        }
        r
    };
    let page_rect = doc.pages.get(page).map(|p| p.rect()).unwrap_or(Rect::ZERO);
    let reference = match to {
        AlignTo::LastSelected => b(doc, *ids.last().unwrap()),
        AlignTo::FirstSelected => b(doc, ids[0]),
        AlignTo::Selection => doc.selection_bounds(ids).unwrap_or(Rect::ZERO),
        AlignTo::Page | AlignTo::PageEdge => page_rect,
        AlignTo::PageCenter => Rect::from_center_size(page_rect.center(), (0.0, 0.0)),
        AlignTo::Grid => Rect::ZERO,
        AlignTo::Point(x, y) => Rect::new(x, y, x, y),
    };
    let movers: Vec<ObjId> = match to {
        AlignTo::LastSelected => ids[..ids.len() - 1].to_vec(),
        AlignTo::FirstSelected => ids[1..].to_vec(),
        _ => ids.to_vec(),
    };
    let (gs, go) = (doc.settings.grid_spacing, doc.settings.ruler_origin);
    for id in movers {
        let r = b(doc, id);
        if to == AlignTo::Grid {
            // the edge or center moves to the nearest grid line
            let snap = |v: f64, g: f64, o: f64| ((v - o) / g.max(1e-6)).round() * g.max(1e-6) + o;
            let d = match how {
                Align::Left => Vec2::new(snap(r.x0, gs.x, go.x) - r.x0, 0.0),
                Align::Right => Vec2::new(snap(r.x1, gs.x, go.x) - r.x1, 0.0),
                Align::CenterH => Vec2::new(snap(r.center().x, gs.x, go.x) - r.center().x, 0.0),
                Align::Top => Vec2::new(0.0, snap(r.y0, gs.y, go.y) - r.y0),
                Align::Bottom => Vec2::new(0.0, snap(r.y1, gs.y, go.y) - r.y1),
                Align::CenterV => Vec2::new(0.0, snap(r.center().y, gs.y, go.y) - r.center().y),
            };
            doc.transform_objects(&[id], Affine::translate(d));
            continue;
        }
        let d = match how {
            Align::Left => Vec2::new(reference.x0 - r.x0, 0.0),
            Align::Right => Vec2::new(reference.x1 - r.x1, 0.0),
            Align::CenterH => Vec2::new(reference.center().x - r.center().x, 0.0),
            Align::Top => Vec2::new(0.0, reference.y0 - r.y0),
            Align::Bottom => Vec2::new(0.0, reference.y1 - r.y1),
            Align::CenterV => Vec2::new(0.0, reference.center().y - r.center().y),
        };
        doc.transform_objects(&[id], Affine::translate(d));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Distribute {
    Left,
    CenterH,
    SpacingH,
    Right,
    Top,
    CenterV,
    SpacingV,
    Bottom,
}

pub fn distribute(doc: &mut Document, ids: &[ObjId], how: Distribute, extent: Option<Rect>) {
    if ids.len() < 2 {
        return;
    }
    let mut items: Vec<(ObjId, Rect)> = ids.iter().filter_map(|i| doc.find(*i).map(|o| (*i, doc.bounds_of(o)))).collect();
    let horizontal = matches!(how, Distribute::Left | Distribute::CenterH | Distribute::SpacingH | Distribute::Right);
    let key = |r: &Rect| match how {
        Distribute::Left => r.x0,
        Distribute::CenterH | Distribute::SpacingH => r.center().x,
        Distribute::Right => r.x1,
        Distribute::Top => r.y0,
        Distribute::CenterV | Distribute::SpacingV => r.center().y,
        Distribute::Bottom => r.y1,
    };
    items.sort_by(|a, b| key(&a.1).partial_cmp(&key(&b.1)).unwrap());
    let n = items.len();
    let all = extent.unwrap_or_else(|| items.iter().fold(items[0].1, |a, b| a.union(b.1)));
    match how {
        Distribute::SpacingH | Distribute::SpacingV => {
            let total: f64 = items.iter().map(|(_, r)| if horizontal { r.width() } else { r.height() }).sum();
            let span = if horizontal { all.width() } else { all.height() };
            let gap = (span - total) / (n - 1) as f64;
            let mut pos = if horizontal { all.x0 } else { all.y0 };
            for (id, r) in items {
                let d = if horizontal { Vec2::new(pos - r.x0, 0.0) } else { Vec2::new(0.0, pos - r.y0) };
                doc.transform_objects(&[id], Affine::translate(d));
                pos += (if horizontal { r.width() } else { r.height() }) + gap;
            }
        }
        _ => {
            let first = key(&items[0].1);
            let last = key(&items[n - 1].1);
            let (first, last) = if extent.is_some() {
                match how {
                    Distribute::Left => (all.x0, all.x1 - items[n - 1].1.width()),
                    Distribute::Right => (all.x0 + items[0].1.width(), all.x1),
                    Distribute::CenterH => (all.x0 + items[0].1.width() / 2.0, all.x1 - items[n - 1].1.width() / 2.0),
                    Distribute::Top => (all.y0, all.y1 - items[n - 1].1.height()),
                    Distribute::Bottom => (all.y0 + items[0].1.height(), all.y1),
                    _ => (all.y0 + items[0].1.height() / 2.0, all.y1 - items[n - 1].1.height() / 2.0),
                }
            } else {
                (first, last)
            };
            for (k, (id, r)) in items.into_iter().enumerate() {
                let target = first + (last - first) * k as f64 / (n - 1) as f64;
                let cur = key(&r);
                let d = if horizontal { Vec2::new(target - cur, 0.0) } else { Vec2::new(0.0, target - cur) };
                doc.transform_objects(&[id], Affine::translate(d));
            }
        }
    }
}

/// Distribute with a fixed space between the objects (Align and Distribute ▸ Distribute to ▸ Spacing):
/// in their order along the axis, each one `gap` after the one before it, the first staying put.
pub fn distribute_spacing(doc: &mut Document, ids: &[ObjId], how: Distribute, gap: f64) {
    if ids.len() < 2 {
        return;
    }
    let horizontal = matches!(how, Distribute::Left | Distribute::CenterH | Distribute::SpacingH | Distribute::Right);
    let mut items: Vec<(ObjId, Rect)> = ids.iter().filter_map(|i| doc.find(*i).map(|o| (*i, doc.bounds_of(o)))).collect();
    items.sort_by(|a, b| if horizontal { a.1.x0.total_cmp(&b.1.x0) } else { a.1.y0.total_cmp(&b.1.y0) });
    let mut next = if horizontal { items[0].1.x1 } else { items[0].1.y1 } + gap;
    for (id, r) in items.into_iter().skip(1) {
        let d = if horizontal { Vec2::new(next - r.x0, 0.0) } else { Vec2::new(0.0, next - r.y0) };
        doc.transform_objects(&[id], Affine::translate(d));
        next += (if horizontal { r.width() } else { r.height() }) + gap;
    }
}

/// Fit Objects to Path: how the objects are placed along the path.
#[derive(Clone, Debug, PartialEq)]
pub struct FitPathOptions {
    /// Fit copies and leave the objects where they are.
    pub keep_originals: bool,
    /// Group the fitted objects (the path stays out of the group).
    pub group: bool,
    /// Extra copies of the objects along the path.
    pub duplicates: usize,
    /// Spread the objects over all the subpaths as one path (else each subpath gets its share).
    pub contiguous: bool,
    /// 0 selection order, 1 reversed selection, 2 top to bottom, 3 bottom to top, 4 left to right,
    /// 5 right to left, 6 area big to small, 7 small to big, 8 height tall to short, 9 short to tall,
    /// 10 width wide to narrow, 11 narrow to wide, 12 random.
    pub order: usize,
    /// Uniform reference point spacing (else uniform object spacing: equal gaps between the objects).
    pub even_reference: bool,
    /// The point of each object on the path: the object origin picked in `origin` (else its center of rotation).
    pub object_origin: bool,
    /// The 3×3 origin point, row by row from the top left.
    pub origin: usize,
    /// Rotate each object to follow the path.
    pub follow_path: bool,
    /// Clear the rotation the objects already have first.
    pub ignore_rotation: bool,
    /// 0 none, 1 uniform, 2 progressive, 3 jitter, 4 progressive jitter.
    pub style: usize,
    pub start_angle: f64,
    pub spin_angle: f64,
    pub revolutions: f64,
    /// Jitter range (±degrees).
    pub range: f64,
    pub clockwise: bool,
    pub seed: u64,
}

impl Default for FitPathOptions {
    fn default() -> Self {
        FitPathOptions {
            keep_originals: false,
            group: false,
            duplicates: 0,
            contiguous: true,
            order: 0,
            even_reference: false,
            object_origin: false,
            origin: 4,
            follow_path: true,
            ignore_rotation: false,
            style: 0,
            start_angle: 0.0,
            spin_angle: 360.0,
            revolutions: 1.0,
            range: 15.0,
            clockwise: false,
            seed: 1,
        }
    }
}

fn split_subpaths(bp: &BezPath) -> Vec<(BezPath, bool)> {
    let mut out: Vec<(BezPath, bool)> = vec![];
    for el in bp.elements() {
        if let kurbo::PathEl::MoveTo(_) = el {
            out.push((BezPath::new(), false));
        }
        if let Some(last) = out.last_mut() {
            if let kurbo::PathEl::ClosePath = el {
                last.1 = true;
            }
            last.0.push(*el);
        }
    }
    out.retain(|(p, _)| crate::path::bez_length(p) > 1e-9);
    out
}

/// Fit the objects `ids` along the path of `path_id`; gives the fitted objects (or their group).
pub fn fit_objects_to_path(doc: &mut Document, ids: &[ObjId], path_id: ObjId, o: &FitPathOptions) -> Vec<ObjId> {
    let Some(path) = doc.find(path_id).map(|p| p.world_path()) else { return vec![] };
    let mut ids: Vec<ObjId> = ids.iter().copied().filter(|i| *i != path_id && doc.find(*i).is_some()).collect();
    if ids.is_empty() {
        return vec![];
    }
    let mut rng = o.seed.max(1);
    let mut rand = move || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng >> 11) as f64 / (1u64 << 53) as f64
    };
    // the order
    let bounds: std::collections::HashMap<ObjId, Rect> = ids.iter().map(|i| (*i, doc.bounds_of(doc.find(*i).unwrap()))).collect();
    let key = |i: &ObjId| -> f64 {
        let b = bounds[i];
        match o.order {
            2 => b.y0,
            3 => -b.y1,
            4 => b.x0,
            5 => -b.x1,
            6 => -b.area(),
            7 => b.area(),
            8 => -b.height(),
            9 => b.height(),
            10 => -b.width(),
            11 => b.width(),
            _ => 0.0,
        }
    };
    match o.order {
        0 => {}
        1 => ids.reverse(),
        12 => {
            for k in (1..ids.len()).rev() {
                let j = (rand() * (k + 1) as f64) as usize;
                ids.swap(k, j.min(k));
            }
        }
        _ => ids.sort_by(|a, b| key(a).total_cmp(&key(b))),
    }
    // the objects to place: the originals (or copies of them) and the duplicates
    let mut items: Vec<ObjId> = if o.keep_originals { duplicate(doc, &ids, Vec2::ZERO) } else { ids.clone() };
    for _ in 0..o.duplicates {
        items.extend(duplicate(doc, &ids, Vec2::ZERO));
    }
    // clear the rotation they have
    let reference = |doc: &Document, id: ObjId| -> Point {
        let Some(ob) = doc.find(id) else { return Point::ZERO };
        let b = doc.bounds_of(ob);
        if o.object_origin {
            Point::new(b.x0 + b.width() * (o.origin % 3) as f64 / 2.0, b.y0 + b.height() * (o.origin / 3).min(2) as f64 / 2.0)
        } else {
            b.center()
        }
    };
    if o.ignore_rotation {
        for id in &items {
            let Some(ob) = doc.find(*id) else { continue };
            let c = ob.transform.as_coeffs();
            let a = c[1].atan2(c[0]);
            if a.abs() > 1e-9 {
                let p = reference(doc, *id);
                doc.transform_objects(&[*id], Affine::translate(p.to_vec2()) * Affine::rotate(-a) * Affine::translate(-p.to_vec2()));
            }
        }
    }
    // where each one goes: (subpath, length along it)
    let subs = split_subpaths(&path);
    if subs.is_empty() {
        return items;
    }
    let n = items.len();
    let widths: Vec<f64> = items.iter().map(|i| doc.find(*i).map(|ob| doc.bounds_of(ob).width()).unwrap_or(0.0)).collect();
    // the lengths along the path of the reference points: the first at the start, the gaps between
    // the objects equal (uniform object spacing) or the reference points evenly apart
    let spread = |len: f64, closed: bool, w: &[f64]| -> Vec<f64> {
        let m = w.len();
        if m < 2 {
            return vec![0.0; m];
        }
        let slots = if closed { m } else { m - 1 } as f64;
        let total: f64 = w.iter().sum();
        let inner = if closed { total } else { total - (w[0] + w[m - 1]) / 2.0 };
        if o.even_reference || inner > len {
            return (0..m).map(|k| len * k as f64 / slots).collect();
        }
        let gap = (len - inner) / slots;
        let mut out = vec![0.0];
        for k in 1..m {
            out.push(out[k - 1] + w[k - 1] / 2.0 + gap + w[k] / 2.0);
        }
        out
    };
    let mut place: Vec<(usize, f64)> = vec![];
    if o.contiguous || subs.len() == 1 {
        let lens: Vec<f64> = subs.iter().map(|(p, _)| crate::path::bez_length(p)).collect();
        let total: f64 = lens.iter().sum();
        let closed = subs.len() == 1 && subs[0].1;
        for s in spread(total, closed, &widths) {
            let mut s = s.clamp(0.0, total);
            let mut k = 0;
            while k + 1 < lens.len() && s > lens[k] {
                s -= lens[k];
                k += 1;
            }
            place.push((k, s));
        }
    } else {
        let per = n.div_ceil(subs.len());
        for (k, chunk) in widths.chunks(per).enumerate() {
            let k = k.min(subs.len() - 1);
            let (p, closed) = &subs[k];
            for s in spread(crate::path::bez_length(p), *closed, chunk) {
                place.push((k, s));
            }
        }
    }
    for (k, (id, (sub, s))) in items.iter().zip(place).enumerate() {
        let Some((pt, tan)) = crate::path::point_at_length(&subs[sub].0, s) else { continue };
        let r = reference(doc, *id);
        let mut angle = if o.follow_path { tan.y.atan2(tan.x) } else { 0.0 };
        let t = if n > 1 { k as f64 / (n - 1) as f64 } else { 0.0 };
        let sign = if o.clockwise { 1.0 } else { -1.0 };
        let extra = match o.style {
            1 => o.start_angle,
            2 => o.start_angle + o.spin_angle * o.revolutions * t,
            3 => o.start_angle + (rand() * 2.0 - 1.0) * o.range,
            4 => o.start_angle + o.spin_angle * o.revolutions * t + (rand() * 2.0 - 1.0) * o.range,
            _ => 0.0,
        };
        angle += sign * extra.to_radians();
        let m = Affine::translate(pt.to_vec2()) * Affine::rotate(angle) * Affine::translate(-r.to_vec2());
        doc.transform_objects(&[*id], m);
    }
    if o.group {
        if let Some(g) = group(doc, &items) {
            return vec![g];
        }
    }
    items
}

/// Duplicate objects with an offset; returns new ids (placed above originals).
pub fn duplicate(doc: &mut Document, ids: &[ObjId], offset: Vec2) -> Vec<ObjId> {
    let ids = doc.outermost(ids);
    if ids.is_empty() {
        return vec![];
    }
    let mut rem: std::collections::HashSet<ObjId> = ids.iter().copied().collect();
    let has_dups = rem.len() < ids.len();
    let mut top: Vec<(usize, usize, usize)> = Vec::new();
    let mut counts: Vec<(usize, usize, usize)> = Vec::new();
    'scan: for (p, pg) in doc.pages.iter().enumerate() {
        for (l, layer) in pg.layers.iter().enumerate() {
            let before = top.len();
            for (i, o) in layer.objects.iter().enumerate() {
                if rem.remove(&o.id) {
                    let n = if has_dups { ids.iter().filter(|&&x| x == o.id).count() } else { 1 };
                    for _ in 0..n {
                        top.push((p, l, i));
                    }
                    if rem.is_empty() {
                        let added = top.len() - before;
                        if added > 0 {
                            counts.push((p, l, added));
                        }
                        break 'scan;
                    }
                }
            }
            let added = top.len() - before;
            if added > 0 {
                counts.push((p, l, added));
            }
        }
    }
    let nested: Vec<ObjId> = if rem.is_empty() { vec![] } else { ids.iter().copied().filter(|id| rem.contains(id)).collect() };
    for (p, l, count) in counts {
        doc.pages[p].layers[l].objects.reserve(count);
    }
    let mut out = Vec::with_capacity(top.len() + nested.len());
    let tr = Affine::translate(offset);
    for (p, l, i) in top {
        let mut o = doc.pages[p].layers[l].objects[i].clone();
        doc.reassign_ids(&mut o);
        o.apply_transform(tr);
        let nid = o.id;
        doc.pages[p].layers[l].objects.push(o);
        out.push(nid);
    }
    // an object inside a group or a PowerClip (picked with Ctrl+click or Alt+click, #151): the
    // copy goes just above it, in the same group; a copy of a part of a blend goes on the page,
    // above the blend
    for id in nested {
        let Some(mut o) = doc.find(id).cloned() else { continue };
        doc.reassign_ids(&mut o);
        o.apply_transform(tr);
        let nid = o.id;
        if let Err(o) = doc.insert_above(id, o) {
            let Some(top) = doc.top_level_of(id) else { continue };
            if doc.insert_above(top, o).is_err() {
                continue;
            }
        }
        out.push(nid);
    }
    out
}

/// Step and repeat.
pub fn step_and_repeat(doc: &mut Document, ids: &[ObjId], copies: u32, offset: Vec2) -> Vec<ObjId> {
    let mut cur = ids.to_vec();
    let mut all = vec![];
    for _ in 0..copies {
        cur = duplicate(doc, &cur, offset);
        all.extend(cur.iter().copied());
    }
    all
}

/// Blend the object `a` into `b`. The one in front stays in front, and the blend takes its place:
/// on its layer, in its group or in its PowerClip (#185).
pub fn create_blend(doc: &mut Document, a: ObjId, b: ObjId, steps: u32) -> Option<ObjId> {
    if doc.find(a)?.find(b).is_some() || doc.find(b)?.find(a).is_some() {
        return None;
    }
    // where an object is drawn: the master layers lie over those of the page
    let height = |id| doc.list_path(id).map(|(p, l, path)| (doc.pages[p].layers[l].master != 0, l, path));
    let start_on_top = height(a)? > height(b)?;
    let (front, back) = if start_on_top { (a, b) } else { (b, a) };
    let back = doc.remove_pruning(back)?;
    let nid = doc.new_id();
    let (list, i) = doc.siblings_mut(front)?;
    let front = list.remove(i);
    let (start, end) = if start_on_top { (front, back) } else { (back, front) };
    let bl = BlendObj { start: Box::new(start), end: Box::new(end), steps, start_on_top, ..Default::default() };
    list.insert(i, Object::new(nid, ObjKind::Blend(bl), Affine::IDENTITY, Default::default()));
    Some(nid)
}

/// Break a blend/effect group apart into separate objects.
pub fn break_blend(doc: &mut Document, id: ObjId) -> Vec<ObjId> {
    let Some(ObjKind::Blend(b)) = doc.find(id).map(|o| o.kind.clone()) else { return vec![] };
    let steps = crate::object::blend_steps(&b, || doc.new_id());
    let mut objs: Vec<Object> = b.stacked(&steps).into_iter().cloned().collect();
    // the path a blend followed stays an object of its own, under the group (#145)
    let path = b.path.is_some().then(|| objs.remove(0));
    let gid = doc.new_id();
    let group = Object::new(gid, ObjKind::Group(objs), Affine::IDENTITY, Default::default());
    let Some((list, i)) = doc.siblings_mut(id) else { return vec![] };
    list.splice(i..=i, path.into_iter().chain([group]));
    vec![gid]
}

/// Clear Blend: the blend gives way to its objects, stacked as they were in it. Gives their ids,
/// the lowest first.
pub fn clear_blend(doc: &mut Document, id: ObjId) -> Vec<ObjId> {
    let Some(ObjKind::Blend(b)) = doc.find(id).map(|o| o.kind.clone()) else { return vec![] };
    let objs: Vec<Object> = b.parts().into_iter().filter_map(|p| b.part(p).cloned()).collect();
    let ids = objs.iter().map(|o| o.id).collect();
    let Some((list, i)) = doc.siblings_mut(id) else { return vec![] };
    list.splice(i..=i, objs);
    ids
}

/// PowerClip: place `contents` inside `frame`.
pub fn powerclip(doc: &mut Document, contents: &[ObjId], frame: ObjId) -> Option<ObjId> {
    let (p, l, i) = doc.locate(frame)?;
    let mut items = vec![];
    for c in contents {
        if *c == frame {
            continue;
        }
        if let Some(o) = doc.remove(*c) {
            items.push(o);
        }
    }
    let (p, l, i) = doc.locate(frame).unwrap_or((p, l, i));
    // a PowerClip takes them in with what it holds, and keeps all it has (its shadow, its name)
    if let ObjKind::PowerClip { contents, .. } = &mut doc.pages[p].layers[l].objects[i].kind {
        contents.extend(items);
        return Some(frame);
    }
    let fo = doc.pages[p].layers[l].objects[i].clone();
    let nid = doc.new_id();
    let mut o = Object::new(nid, ObjKind::PowerClip { frame: Box::new(fo), contents: items }, Affine::IDENTITY, Default::default());
    o.name = "PowerClip".into();
    doc.pages[p].layers[l].objects[i] = o;
    Some(nid)
}

/// [`powerclip`] with Options ▸ PowerClip ▸ Auto-center new content: 0 centers what is completely outside the frame,
/// 1 always, 2 never.
pub fn powerclip_centered(doc: &mut Document, contents: &[ObjId], frame: ObjId, center: u8) -> Option<ObjId> {
    let around = match doc.find(frame).map(|o| &o.kind) {
        Some(ObjKind::PowerClip { frame, .. }) => Some(doc.bounds_of(frame)),
        _ => doc.find(frame).map(|o| doc.bounds_of(o)),
    };
    let new: Vec<ObjId> = contents.iter().copied().filter(|c| *c != frame).collect();
    if let (Some(f), Some(b)) = (around, doc.selection_bounds(&new)) {
        let outside = b.x1 < f.x0 || b.x0 > f.x1 || b.y1 < f.y0 || b.y0 > f.y1;
        if center == 1 || center == 0 && outside {
            doc.transform_objects(&new, Affine::translate(f.center() - b.center()));
        }
    }
    powerclip(doc, contents, frame)
}

/// PowerClip ▸ Extract Contents: the frame becomes an ordinary object again and the contents go
/// in front of it, in the same list (the layer, or the group or PowerClip the PowerClip is in).
/// Gives the ids of the contents (they are selected next).
pub fn extract_powerclip(doc: &mut Document, id: ObjId) -> Vec<ObjId> {
    /// The list holding the object `id`, and its index there.
    fn holder(list: &mut Vec<Object>, id: ObjId) -> Option<(&mut Vec<Object>, usize)> {
        if let Some(i) = list.iter().position(|o| o.id == id) {
            return Some((list, i));
        }
        for o in list.iter_mut() {
            let found = match &mut o.kind {
                ObjKind::Group(c) => holder(c, id),
                ObjKind::PowerClip { contents, .. } => holder(contents, id),
                _ => None,
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }
    let mut at = None;
    for p in doc.pages.iter_mut() {
        for l in p.layers.iter_mut() {
            if at.is_none() {
                at = holder(&mut l.objects, id);
            }
        }
    }
    let Some((list, i)) = at else { return vec![] };
    let Some((frame, contents)) = list[i].take_apart() else { return vec![] };
    list[i] = frame;
    let out: Vec<ObjId> = contents.iter().map(|c| c.id).collect();
    for (k, c) in contents.into_iter().enumerate() {
        list.insert(i + 1 + k, c);
    }
    out
}

/// Create an outline-to-object conversion (stroke becomes a filled curve).
pub fn outline_to_object(doc: &mut Document, ids: &[ObjId]) -> Vec<ObjId> {
    let mut out = vec![];
    for id in ids {
        // a PowerClip's outline is its frame's
        let Some((o, plane)) = doc.find(*id).map(|o| (o.shown().into_owned(), o.effects.plane.clone())) else { continue };
        let Some(color) = o.style.outline.color else { continue };
        let path = o.world_path();
        // a group has no outline of its own (a contour broken off is one, #183)
        if path.elements().is_empty() {
            continue;
        }
        let join = match o.style.outline.join {
            crate::style::LineJoin::Miter => kurbo::Join::Miter,
            crate::style::LineJoin::Round => kurbo::Join::Round,
            crate::style::LineJoin::Bevel => kurbo::Join::Bevel,
        };
        let cap = match o.style.outline.cap {
            crate::style::LineCap::Butt => kurbo::Cap::Butt,
            crate::style::LineCap::Round => kurbo::Cap::Round,
            crate::style::LineCap::Square => kurbo::Cap::Square,
        };
        // as it is drawn: corners as far as the outline's limit lets them go, and an outline
        // inside or outside of the object on that side only
        let line = &o.style.outline;
        let half = line.position != crate::style::OutlinePosition::Center && o.is_closed_shape();
        let width = line.width.max(0.25) * if half { 2.0 } else { 1.0 };
        let mut style = kurbo::Stroke::new(width).with_join(join).with_caps(cap).with_miter_limit(line.miter_limit.max(1.0));
        if !line.dash.is_empty() {
            style = style.with_dashes(0.0, line.dash_lengths());
        }
        let stroke = kurbo::stroke(path.elements().iter().copied(), &style, &Default::default(), 0.05);
        let stroke = if half {
            let body = if o.style.even_odd && !matches!(o.kind, ObjKind::Text(_)) { geom::boolean(&path, &BezPath::new(), BoolOp::Union, true) } else { path };
            let side = if line.position == crate::style::OutlinePosition::Inside { BoolOp::Intersect } else { BoolOp::Difference };
            geom::boolean(&stroke, &body, side, false)
        } else {
            geom::simplify_self(&stroke)
        };
        let nid = doc.new_id();
        let mut st = crate::style::Style::filled(color);
        st.even_odd = false;
        let so = Object::drawn_curve(nid, &stroke, st, plane);
        let Some((list, i)) = doc.siblings_mut(*id) else { continue };
        list[i].edit_shown(|x| x.style.outline.color = None);
        list.insert(if line.behind_fill { i } else { i + 1 }, so);
        out.push(nid);
    }
    out
}

/// Bounding box of the (top-level) objects intersecting a point region; used by Smart Fill.
pub fn smart_fill_region(doc: &Document, page: usize, p: Point) -> Option<BezPath> {
    let pg = doc.pages.get(page)?;
    let mut containing = vec![];
    let mut others = vec![];
    for l in &pg.layers {
        if !l.visible {
            continue;
        }
        for o in &l.objects {
            for leaf in leaves(o) {
                let wp = leaf.world_path();
                if wp.elements().is_empty() {
                    continue;
                }
                // closed version of the path
                let mut np = NodePath::from_bez(&wp);
                np.close_all();
                let closed = np.to_bez();
                if geom::contains(&closed, p, leaf.style.even_odd) {
                    containing.push(closed);
                } else {
                    others.push(closed);
                }
            }
        }
    }
    if containing.is_empty() {
        return None;
    }
    let mut region = containing[0].clone();
    for c in &containing[1..] {
        region = geom::boolean(&region, c, BoolOp::Intersect, false);
    }
    for o in &others {
        if o.bounding_box().intersect(region.bounding_box()).area() > 0.0 {
            region = geom::boolean(&region, o, BoolOp::Difference, false);
        }
    }
    // keep only the piece containing the point
    let np = NodePath::from_bez(&region);
    let mut pieces: Vec<BezPath> = vec![];
    for sp in np.subpaths {
        pieces.push(NodePath { subpaths: vec![sp] }.to_bez());
    }
    let mut best: Option<BezPath> = None;
    for pc in &pieces {
        if geom::contains(pc, p, false) {
            // add holes that lie inside it
            let mut acc = pc.clone();
            for h in &pieces {
                if !std::ptr::eq(h, pc) && pc.bounding_box().contains(h.bounding_box().center()) && !geom::contains(h, p, false) && h.area().abs() < pc.area().abs() {
                    acc.extend(h.elements().iter().copied());
                }
            }
            let area = pc.area().abs();
            if best.as_ref().map_or(true, |b| area < b.area().abs()) {
                best = Some(acc);
            }
        }
    }
    best.or(Some(region))
}

/// Cut objects with a knife polyline (straight segments). Returns ids of the resulting pieces.
pub fn knife(doc: &mut Document, page: usize, a: Point, b: Point) -> Vec<ObjId> {
    let mut out = vec![];
    let ids: Vec<ObjId> = doc.pages.get(page).map(|p| p.all_objects().map(|o| o.id).collect()).unwrap_or_default();
    let dir = (b - a).normalize();
    if !dir.x.is_finite() {
        return out;
    }
    let normal = Vec2::new(-dir.y, dir.x);
    let big = 1.0e5;
    let half_a = {
        let mut bp = BezPath::new();
        bp.move_to(a - dir * big);
        bp.line_to(b + dir * big);
        bp.line_to(b + dir * big + normal * big);
        bp.line_to(a - dir * big + normal * big);
        bp.close_path();
        bp
    };
    let half_b = {
        let mut bp = BezPath::new();
        bp.move_to(a - dir * big);
        bp.line_to(b + dir * big);
        bp.line_to(b + dir * big - normal * big);
        bp.line_to(a - dir * big - normal * big);
        bp.close_path();
        bp
    };
    for id in ids {
        let Some(o) = doc.find(id).cloned() else { continue };
        if o.locked || o.is_container() || matches!(o.kind, ObjKind::Image(_) | ObjKind::Text(_)) {
            continue;
        }
        let wp = o.world_path();
        // does the cutting line cross the object?
        let crosses = {
            let mut hit = 0;
            for (pts, closed) in geom::flatten_polylines(&wp, 0.2) {
                let n = pts.len();
                let m = if closed { n } else { n - 1 };
                for k in 0..m {
                    if geom::seg_intersect(a, b, pts[k], pts[(k + 1) % n]).is_some() {
                        hit += 1;
                    }
                }
            }
            hit >= 2 || (!o.is_closed_shape() && hit >= 1)
        };
        if !crosses {
            continue;
        }
        if o.is_closed_shape() {
            let pa = geom::boolean(&wp, &half_a, BoolOp::Intersect, false);
            let pb = geom::boolean(&wp, &half_b, BoolOp::Intersect, false);
            let Some((p, l, i)) = doc.locate(id) else { continue };
            doc.pages[p].layers[l].objects.remove(i);
            for (k, piece) in [pa, pb].into_iter().enumerate() {
                if piece.elements().is_empty() {
                    continue;
                }
                let nid = doc.new_id();
                let mut no = Object::new(nid, ObjKind::Path(NodePath::from_bez(&piece)), Affine::IDENTITY, o.style.clone());
                no.effects = Default::default();
                doc.pages[p].layers[l].objects.insert(i + k, no);
                out.push(nid);
            }
        } else if let ObjKind::Path(np) = &o.kind {
            // open path: split at the first intersection (warped: of the curve as it is drawn)
            let mut np = if o.effects.warps_geometry() { NodePath::from_bez(&wp) } else { np.clone() };
            if let Some((si, seg, t)) = first_intersection(&np, a, b) {
                if let Some(r) = np.insert_node(si, seg, t) {
                    np.break_at(r);
                }
                let parts = np.subpaths.clone();
                let Some((p, l, i)) = doc.locate(id) else { continue };
                doc.pages[p].layers[l].objects.remove(i);
                for (k, sp) in parts.into_iter().enumerate() {
                    let nid = doc.new_id();
                    let no = Object::new(nid, ObjKind::Path(NodePath { subpaths: vec![sp] }), Affine::IDENTITY, o.style.clone());
                    doc.pages[p].layers[l].objects.insert(i + k, no);
                    out.push(nid);
                }
            }
        }
    }
    out
}

fn first_intersection(np: &NodePath, a: Point, b: Point) -> Option<(usize, usize, f64)> {
    use kurbo::ParamCurve;
    for (si, sp) in np.subpaths.iter().enumerate() {
        for seg in 0..sp.segment_count() {
            let (c, _) = sp.segment(seg)?;
            let steps = 32;
            let mut prev = c.eval(0.0);
            for k in 1..=steps {
                let t = k as f64 / steps as f64;
                let cur = c.eval(t);
                if let Some((_, u, _)) = geom::seg_intersect(prev, cur, a, b) {
                    let t0 = (k - 1) as f64 / steps as f64;
                    return Some((si, seg, t0 + u * (1.0 / steps as f64)));
                }
                prev = cur;
            }
        }
    }
    None
}

/// Erase: subtract a brush stroke (polyline with given width) from closed shapes; open curves are cut.
pub fn erase(doc: &mut Document, page: usize, stroke: &[Point], width: f64) -> Vec<ObjId> {
    erase_nib(doc, page, stroke, width, false)
}

/// Erase with a round or square nib.
pub fn erase_nib(doc: &mut Document, page: usize, stroke: &[Point], width: f64, square: bool) -> Vec<ObjId> {
    if stroke.is_empty() {
        return vec![];
    }
    let mut sp = BezPath::new();
    sp.move_to(stroke[0]);
    for p in &stroke[1..] {
        sp.line_to(*p);
    }
    if stroke.len() == 1 {
        sp.line_to(stroke[0] + Vec2::new(0.01, 0.0));
    }
    let brush = if square {
        geom::stroke_to_path(&sp, width, kurbo::Join::Miter, kurbo::Cap::Square, &[])
    } else {
        geom::stroke_to_path(&sp, width, kurbo::Join::Round, kurbo::Cap::Round, &[])
    };
    let brush_bb = brush.bounding_box();
    let mut out = vec![];
    let ids: Vec<ObjId> = doc.pages.get(page).map(|p| p.all_objects().map(|o| o.id).collect()).unwrap_or_default();
    for id in ids {
        let Some(o) = doc.find(id).cloned() else { continue };
        if o.locked || o.is_container() || matches!(o.kind, ObjKind::Image(_)) {
            continue;
        }
        let wp = o.world_path();
        if wp.bounding_box().intersect(brush_bb).area() <= 0.0 && wp.bounding_box().width() > 0.0 && wp.bounding_box().height() > 0.0 {
            continue;
        }
        if o.is_closed_shape() {
            let res = geom::boolean(&wp, &brush, BoolOp::Difference, o.style.even_odd);
            if let Some(t) = doc.find_mut(id) {
                t.become_curve(NodePath::from_bez(&res));
            }
            out.push(id);
        } else {
            // open path: drop flattened points inside the brush, keep remaining runs
            let polys = geom::flatten_polylines(&wp, 0.25);
            let mut np = NodePath::new();
            for (pts, _) in polys {
                let mut run: Vec<Point> = vec![];
                for p in pts {
                    if geom::contains(&brush, p, false) {
                        if run.len() >= 2 {
                            np.subpaths.extend(crate::path::fit_freehand(&run, 10.0, false).subpaths);
                        }
                        run.clear();
                    } else {
                        run.push(p);
                    }
                }
                if run.len() >= 2 {
                    np.subpaths.extend(crate::path::fit_freehand(&run, 10.0, false).subpaths);
                }
            }
            if let Some(t) = doc.find_mut(id) {
                t.become_curve(np);
            }
            out.push(id);
        }
    }
    out
}

/// Crop all (or selected) objects on a page to a rectangle.
pub fn crop(doc: &mut Document, page: usize, ids: &[ObjId], r: Rect) {
    let rp = r.to_path(0.1);
    let targets: Vec<ObjId> = if ids.is_empty() {
        doc.pages.get(page).map(|p| p.all_objects().map(|o| o.id).collect()).unwrap_or_default()
    } else {
        ids.to_vec()
    };
    for id in targets {
        let Some(o) = doc.find(id).cloned() else { continue };
        // the object is cropped; its contour goes round what is left of it
        let b = doc.own_bounds(&o);
        if r.contains(Point::new(b.x0, b.y0)) && r.contains(Point::new(b.x1, b.y1)) {
            continue;
        }
        if b.intersect(r).area() <= 0.0 {
            doc.remove(id);
            continue;
        }
        match &o.kind {
            ObjKind::Image(img) if o.perspective_map().is_none() => {
                // crop image (axis-aligned transforms)
                let inv = o.transform.inverse();
                let lr = inv.transform_rect_bbox(r);
                let x0 = (lr.x0 / img.w).clamp(0.0, 1.0);
                let y0 = (lr.y0 / img.h).clamp(0.0, 1.0);
                let x1 = (lr.x1 / img.w).clamp(0.0, 1.0);
                let y1 = (lr.y1 / img.h).clamp(0.0, 1.0);
                if let Some(t) = doc.find_mut(id) {
                    if let ObjKind::Image(im) = &mut t.kind {
                        let c = im.crop;
                        let cw = c[2] - c[0];
                        let ch = c[3] - c[1];
                        im.crop = [c[0] + x0 * cw, c[1] + y0 * ch, c[0] + x1 * cw, c[1] + y1 * ch];
                        let (ow, oh) = (im.w, im.h);
                        im.w = (x1 - x0) * ow;
                        im.h = (y1 - y0) * oh;
                        t.transform = t.transform * Affine::translate((x0 * ow, y0 * oh));
                    }
                }
            }
            // (a bitmap in perspective can't be cut along its pixels)
            ObjKind::Group(_) | ObjKind::PowerClip { .. } | ObjKind::Blend(_) | ObjKind::Symbol(_) | ObjKind::Image(_) => {
                // wrap in a powerclip with a rectangle frame
                let fid = doc.new_id();
                let frame = Object::new(
                    fid,
                    ObjKind::Rect(crate::object::RectShape { w: r.width(), h: r.height(), radii: [0.0; 4], corner: Default::default() }),
                    Affine::translate(r.origin().to_vec2()),
                    crate::style::Style { outline: crate::style::Outline::none(), ..Default::default() },
                );
                if let Some((p, l, i)) = doc.locate(id) {
                    let obj = doc.pages[p].layers[l].objects.remove(i);
                    let nid = doc.new_id();
                    let pc = Object::new(nid, ObjKind::PowerClip { frame: Box::new(frame), contents: vec![obj] }, Affine::IDENTITY, Default::default());
                    doc.pages[p].layers[l].objects.insert(i, pc);
                }
            }
            _ => {
                let wp = o.world_path();
                let res = if o.is_closed_shape() {
                    geom::boolean(&wp, &rp, BoolOp::Intersect, o.style.even_odd)
                } else {
                    // clip open path by dropping outside points
                    let mut np = NodePath::new();
                    for (pts, _) in geom::flatten_polylines(&wp, 0.25) {
                        let mut run = vec![];
                        for p in pts {
                            if r.contains(p) {
                                run.push(p);
                            } else if run.len() >= 2 {
                                np.subpaths.extend(crate::path::polyline(&run, false).subpaths);
                                run.clear();
                            } else {
                                run.clear();
                            }
                        }
                        if run.len() >= 2 {
                            np.subpaths.extend(crate::path::polyline(&run, false).subpaths);
                        }
                    }
                    np.to_bez()
                };
                if let Some(t) = doc.find_mut(id) {
                    t.become_curve(NodePath::from_bez(&res));
                }
            }
        }
    }
}

/// Fit text to path: attach a text object to a curve.
pub fn fit_text_to_path(doc: &mut Document, text_id: ObjId, path_id: ObjId) -> bool {
    let Some(po) = doc.find(path_id).cloned() else { return false };
    let wp = po.world_path();
    let Some(t) = doc.find_mut(text_id) else { return false };
    let inv = t.transform.inverse();
    // (a text in perspective needs the path as it is without that)
    let wp = t.perspective_map().and_then(|m| m.inverse()).map_or(wp.clone(), |back| back.path(&wp));
    let local = NodePath::from_bez(&(inv * wp));
    if let ObjKind::Text(tx) = &mut t.kind {
        tx.on_path = Some(crate::text::TextOnPath { path: local, offset: 0.0, distance: 0.0, flip: false });
        tx.kind = crate::text::TextKind::Artistic;
        return true;
    }
    false
}

/// Join curves: merge open subpaths whose ends are within `tolerance`.
pub fn join_curves(doc: &mut Document, ids: &[ObjId], tolerance: f64) -> Option<ObjId> {
    let combined = if ids.len() > 1 { combine(doc, ids)? } else { *ids.first()? };
    let o = doc.find_mut(combined)?;
    if let ObjKind::Path(np) = &mut o.kind {
        loop {
            let mut merged = false;
            let n = np.subpaths.len();
            'outer: for a in 0..n {
                if np.subpaths[a].closed {
                    continue;
                }
                let alen = np.subpaths[a].nodes.len();
                // close itself?
                if alen > 2 {
                    let first = np.subpaths[a].nodes[0].p;
                    let last = np.subpaths[a].nodes[alen - 1].p;
                    if (first - last).hypot() <= tolerance {
                        np.join_nodes((a, 0), (a, alen - 1));
                        merged = true;
                        break 'outer;
                    }
                }
                for b in 0..n {
                    if a == b || np.subpaths[b].closed {
                        continue;
                    }
                    let blen = np.subpaths[b].nodes.len();
                    for &ea in &[0, alen - 1] {
                        for &eb in &[0, blen - 1] {
                            let pa = np.subpaths[a].nodes[ea].p;
                            let pb = np.subpaths[b].nodes[eb].p;
                            if (pa - pb).hypot() <= tolerance {
                                np.join_nodes((a, ea), (b, eb));
                                merged = true;
                                break 'outer;
                            }
                        }
                    }
                }
            }
            if !merged {
                break;
            }
        }
    }
    Some(combined)
}

/// Join Curves docker ▸ how the end nodes join: Extend, Chamfer, Fillet, Bézier curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinMode {
    /// Extend the end segments until they meet.
    Extend,
    /// A straight segment between the ends.
    Chamfer,
    /// Extend them and round the corner they make.
    Fillet,
    /// A smooth curve leaving each end along its direction.
    Bezier,
}

/// The nodes that bridge the end `a` (arriving from `pa`) and the start `b` (leaving towards `pb`).
fn join_bridge(a: &mut crate::path::Node, b: &mut crate::path::Node, pa: Point, pb: Point, mode: JoinMode, radius: f64) -> Vec<crate::path::Node> {
    use crate::path::Node;
    let unit = |v: Vec2| if v.hypot() > 1e-9 { v / v.hypot() } else { Vec2::ZERO };
    let da = unit(a.p - pa);
    let db = unit(b.p - pb);
    let gap = b.p - a.p;
    let dist = gap.hypot().max(1e-6);
    // where the extensions of the two ends meet
    let meet = || -> Option<Point> {
        let det = -da.x * db.y + da.y * db.x;
        if det.abs() < 1e-9 || da == Vec2::ZERO || db == Vec2::ZERO {
            return None;
        }
        let s = (gap.x * -db.y - gap.y * -db.x) / det;
        let t = (da.x * gap.y - da.y * gap.x) / det;
        (s >= -1e-9 && t >= -1e-9).then(|| a.p + da * s)
    };
    let bezier = |a: &mut Node, b: &mut Node| {
        a.line_out = false;
        a.c_out = a.p + da * dist * 0.55;
        b.c_in = b.p + db * dist * 0.55;
        vec![]
    };
    match mode {
        JoinMode::Chamfer => {
            a.line_out = true;
            vec![]
        }
        JoinMode::Bezier => bezier(a, b),
        JoinMode::Extend => match meet() {
            Some(x) => {
                a.line_out = true;
                vec![Node::corner(x)]
            }
            None => bezier(a, b),
        },
        JoinMode::Fillet => match meet() {
            Some(x) => {
                let (ua, ub) = (a.p - x, b.p - x);
                let (la, lb) = (ua.hypot(), ub.hypot());
                let theta = if la > 1e-9 && lb > 1e-9 { (ua.dot(ub) / (la * lb)).clamp(-1.0, 1.0).acos() } else { 0.0 };
                if theta < 1e-3 || theta > std::f64::consts::PI - 1e-3 {
                    a.line_out = true;
                    return vec![Node::corner(x)];
                }
                let t = (radius / (theta / 2.0).tan()).min(la).min(lb);
                let pa2 = x + ua * (t / la);
                let pb2 = x + ub * (t / lb);
                let k = 4.0 / 3.0 * ((std::f64::consts::PI - theta) / 4.0).tan();
                let mut na = Node::corner(pa2);
                let mut nb = Node::corner(pb2);
                na.line_out = false;
                na.c_out = pa2 + (x - pa2) * k;
                nb.c_in = pb2 + (x - pb2) * k;
                a.line_out = true;
                vec![na, nb]
            }
            None => bezier(a, b),
        },
    }
}

/// The point the segment arriving at `nodes[i]` comes from (its control, or the node before).
fn arriving_from(nodes: &[crate::path::Node], i: usize) -> Point {
    let prev = nodes[i - 1];
    if prev.line_out {
        prev.p
    } else if nodes[i].c_in != nodes[i].p {
        nodes[i].c_in
    } else if prev.c_out != prev.p {
        prev.c_out
    } else {
        prev.p
    }
}

/// The point the segment leaving `nodes[0]` goes towards.
fn leaving_to(nodes: &[crate::path::Node]) -> Point {
    let (n0, n1) = (nodes[0], nodes[1]);
    if n0.line_out {
        n1.p
    } else if n0.c_out != n0.p {
        n0.c_out
    } else if n1.c_in != n1.p {
        n1.c_in
    } else {
        n1.p
    }
}

/// Join Curves docker: join the end nodes of the selected curves that are within `tolerance`,
/// the way `mode` says (the radius for Fillet).
pub fn join_curves_ex(doc: &mut Document, ids: &[ObjId], tolerance: f64, mode: JoinMode, radius: f64) -> Option<ObjId> {
    use crate::path::SubPath;
    let combined = if ids.len() > 1 { combine(doc, ids)? } else { *ids.first()? };
    let o = doc.find_mut(combined)?;
    let ObjKind::Path(np) = &mut o.kind else { return Some(combined) };
    loop {
        let n = np.subpaths.len();
        let mut found = None;
        'outer: for a in 0..n {
            let sa = &np.subpaths[a];
            if sa.closed || sa.nodes.len() < 2 {
                continue;
            }
            let alen = sa.nodes.len();
            if alen > 2 && (sa.nodes[0].p - sa.nodes[alen - 1].p).hypot() <= tolerance {
                found = Some(((a, alen - 1), (a, 0)));
                break;
            }
            for b in a + 1..n {
                let sb = &np.subpaths[b];
                if sb.closed || sb.nodes.len() < 2 {
                    continue;
                }
                let blen = sb.nodes.len();
                for ea in [alen - 1, 0] {
                    for eb in [0, blen - 1] {
                        if (sa.nodes[ea].p - sb.nodes[eb].p).hypot() <= tolerance {
                            found = Some(((a, ea), (b, eb)));
                            break 'outer;
                        }
                    }
                }
            }
        }
        let Some(((ai, ae), (bi, be))) = found else { break };
        if ai == bi {
            let sp = &mut np.subpaths[ai];
            let n = sp.nodes.len();
            let (pa, pb) = (arriving_from(&sp.nodes, n - 1), leaving_to(&sp.nodes));
            let (mut last, mut first) = (sp.nodes[n - 1], sp.nodes[0]);
            let mid = join_bridge(&mut last, &mut first, pa, pb, mode, radius);
            sp.nodes[n - 1] = last;
            sp.nodes[0] = first;
            sp.nodes.extend(mid);
            sp.closed = true;
            continue;
        }
        let mut sa = np.subpaths[ai].clone();
        if ae == 0 {
            sa.reverse();
        }
        let mut sb = np.subpaths[bi].clone();
        if be != 0 {
            sb.reverse();
        }
        let la = sa.nodes.len() - 1;
        let (pa, pb) = (arriving_from(&sa.nodes, la), leaving_to(&sb.nodes));
        let (mut last, mut first) = (sa.nodes[la], sb.nodes[0]);
        let mid = join_bridge(&mut last, &mut first, pa, pb, mode, radius);
        sa.nodes[la] = last;
        sb.nodes[0] = first;
        let mut nodes = sa.nodes;
        nodes.extend(mid);
        nodes.extend(sb.nodes);
        let (lo, hi) = if ai < bi { (ai, bi) } else { (bi, ai) };
        np.subpaths.remove(hi);
        np.subpaths[lo] = SubPath { nodes, closed: false };
    }
    Some(combined)
}

/// Mirror selection about its center.
pub fn mirror(doc: &mut Document, ids: &[ObjId], horizontal: bool) {
    if let Some(b) = doc.selection_bounds(ids) {
        let c = b.center();
        let a = Affine::translate(c.to_vec2()) * if horizontal { Affine::scale_non_uniform(-1.0, 1.0) } else { Affine::scale_non_uniform(1.0, -1.0) } * Affine::translate(-c.to_vec2());
        doc.transform_objects(ids, a);
    }
}

/// PowerClip ▸ Center, Fit Proportionally, Fill Proportionally, Stretch to Fill (mode 0..3):
/// place the contents in the frame.
pub fn powerclip_place(doc: &mut Document, id: ObjId, mode: u8) {
    let Some(o) = doc.find_mut(id) else { return };
    let ObjKind::PowerClip { frame, contents } = &mut o.kind else { return };
    if contents.is_empty() {
        return;
    }
    let fb = frame.bounds();
    let cb = crate::object::union_bounds(contents.iter().map(|c| c.bounds()));
    if cb.width() <= 0.0 && cb.height() <= 0.0 {
        return;
    }
    let (sx, sy) = (fb.width() / cb.width().max(1e-9), fb.height() / cb.height().max(1e-9));
    let (sx, sy) = match mode {
        0 => (1.0, 1.0),
        1 => (sx.min(sy), sx.min(sy)),
        2 => (sx.max(sy), sx.max(sy)),
        _ => (sx, sy),
    };
    let a = Affine::translate(fb.center().to_vec2()) * Affine::scale_non_uniform(sx, sy) * Affine::translate(-cb.center().to_vec2());
    for c in contents.iter_mut() {
        c.apply_transform(a);
    }
}

/// Align and Distribute ▸ Align with Pixel Grid: move and size the objects so their edges fall
/// on whole pixels (`px` = the size of a pixel in points).
pub fn align_pixel_grid(doc: &mut Document, ids: &[ObjId], px: f64) {
    let px = px.max(1e-6);
    for id in ids {
        let Some(o) = doc.find_mut(*id) else { continue };
        let b = o.bounds();
        let snap = |v: f64| (v / px).round() * px;
        let (x0, y0) = (snap(b.x0), snap(b.y0));
        let x1 = if b.width() > 0.0 { snap(b.x1).max(x0 + px) } else { x0 };
        let y1 = if b.height() > 0.0 { snap(b.y1).max(y0 + px) } else { y0 };
        let sx = if b.width() > 0.0 { (x1 - x0) / b.width() } else { 1.0 };
        let sy = if b.height() > 0.0 { (y1 - y0) / b.height() } else { 1.0 };
        let a = Affine::translate((x0, y0)) * Affine::scale_non_uniform(sx, sy) * Affine::translate((-b.x0, -b.y0));
        o.apply_transform(a);
    }
}

/// Knife options of the property bar.
#[derive(Clone, Copy, Debug, Default)]
pub struct KnifeOpts {
    /// Cut span: 0 none, 1 create gap, 2 overlap.
    pub span: u8,
    pub width: f64,
    /// Auto-close: the pieces of closed objects are closed objects (off: open curves).
    pub auto_close: bool,
    /// Outline options: 1 converts outlines to objects before cutting.
    pub outline: u8,
}

/// Split a path made of separate parts into its parts: each outer contour with its holes.
pub fn components(path: &BezPath) -> Vec<BezPath> {
    let subs = geom::subpaths(path);
    if subs.len() <= 1 {
        return subs;
    }
    let main = subs.iter().map(|p| p.area()).max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(1.0).signum();
    let (outer, holes): (Vec<BezPath>, Vec<BezPath>) = subs.into_iter().partition(|p| p.area().signum() == main);
    let mut out: Vec<BezPath> = outer.clone();
    for h in holes {
        let Some(pt) = h.elements().first().and_then(|e| e.end_point()) else { continue };
        let best = outer.iter().enumerate().filter(|(_, o)| geom::contains(o, pt, false)).min_by(|a, b| a.1.area().abs().total_cmp(&b.1.area().abs())).map(|(i, _)| i);
        match best {
            Some(i) => out[i].extend(h.elements().iter().copied()),
            None => out.push(h),
        }
    }
    out
}

/// Knife along a polyline (freehand and Bezier modes, cut spans): closed objects are split into
/// their parts on each side of the cut; open curves are cut where the line crosses them.
pub fn knife_path(doc: &mut Document, page: usize, cut: &[Point], o: KnifeOpts) -> Vec<ObjId> {
    let mut out = vec![];
    if cut.len() < 2 {
        return out;
    }
    let mut line = BezPath::new();
    line.move_to(cut[0]);
    for p in &cut[1..] {
        line.line_to(*p);
    }
    let gap = match o.span {
        1 => o.width.max(0.01),
        _ => 0.02,
    };
    let blade = geom::stroke_to_path(&line, gap, kurbo::Join::Miter, kurbo::Cap::Butt, &[]);
    let ids: Vec<ObjId> = doc.pages.get(page).map(|p| p.all_objects().map(|o| o.id).collect()).unwrap_or_default();
    for id in ids {
        let Some(obj) = doc.find(id).cloned() else { continue };
        if obj.locked || obj.is_container() || matches!(obj.kind, ObjKind::Image(_) | ObjKind::Text(_)) {
            continue;
        }
        let wp = obj.world_path();
        let crosses = geom::flatten_polylines(&wp, 0.2).iter().any(|(pts, closed)| {
            let n = pts.len();
            let m = if *closed { n } else { n.saturating_sub(1) };
            (0..m).any(|k| cut.windows(2).any(|c| geom::seg_intersect(c[0], c[1], pts[k], pts[(k + 1) % n]).is_some()))
        });
        if !crosses {
            continue;
        }
        let Some((p, l, i)) = doc.locate(id) else { continue };
        if !obj.is_closed_shape() {
            // open curves: cut at every crossing
            if !matches!(obj.kind, ObjKind::Path(_)) {
                continue;
            }
            let mut parts = vec![NodePath::from_bez(&wp)];
            for c in cut.windows(2) {
                let mut next = vec![];
                for mut part in parts {
                    if let Some((si, seg, t)) = first_intersection(&part, c[0], c[1]) {
                        if let Some(r) = part.insert_node(si, seg, t) {
                            part.break_at(r);
                        }
                        for sp in part.subpaths {
                            next.push(NodePath { subpaths: vec![sp] });
                        }
                    } else {
                        next.push(part);
                    }
                }
                parts = next;
            }
            doc.pages[p].layers[l].objects.remove(i);
            for (k, part) in parts.into_iter().enumerate() {
                let nid = doc.new_id();
                doc.pages[p].layers[l].objects.insert(i + k, Object::new(nid, ObjKind::Path(part), Affine::IDENTITY, obj.style.clone()));
                out.push(nid);
            }
            continue;
        }
        let mut sources = vec![(wp.clone(), obj.style.clone())];
        if o.outline == 1 && obj.style.outline.is_visible() && obj.style.outline.width > 0.0 {
            // the outline becomes an object of its own, cut with the shape
            let ol = &obj.style.outline;
            let shape = geom::stroke_to_path(&wp, ol.width, kurbo::Join::Miter, kurbo::Cap::Butt, &[]);
            let mut st = obj.style.clone();
            st.fill = crate::style::Fill::Solid(ol.color.unwrap_or(crate::Color::BLACK));
            st.outline = crate::style::Outline::none();
            sources[0].1.outline = crate::style::Outline::none();
            sources.push((shape, st));
        }
        doc.pages[p].layers[l].objects.remove(i);
        let mut k = 0;
        for (src, style) in sources {
            let rest = geom::boolean(&src, &blade, BoolOp::Difference, false);
            for piece in components(&rest) {
                let piece = if o.span == 2 && o.width > 0.0 {
                    // overlap: each piece reaches over the cut by half the width
                    geom::boolean(&geom::offset_path(&piece, o.width / 2.0, kurbo::Join::Miter), &src, BoolOp::Intersect, false)
                } else {
                    piece
                };
                let mut np = NodePath::from_bez(&piece);
                if !o.auto_close {
                    np = open_along(&np, cut, gap.max(0.5) * 2.0);
                }
                let nid = doc.new_id();
                let mut no = Object::new(nid, ObjKind::Path(np), Affine::IDENTITY, style.clone());
                if !o.auto_close {
                    no.style.fill = crate::style::Fill::None;
                    if no.style.outline.color.is_none() {
                        no.style.outline = crate::style::Outline::default();
                    }
                }
                doc.pages[p].layers[l].objects.insert(i + k, no);
                k += 1;
                out.push(nid);
            }
        }
    }
    out
}

/// Remove the segments that lie along the cut, leaving open curves (Auto-Close off).
fn open_along(np: &NodePath, cut: &[Point], tol: f64) -> NodePath {
    use kurbo::ParamCurve;
    let near = |q: Point| cut.windows(2).any(|c| geom::dist_point_segment(q, c[0], c[1]) <= tol);
    let mut out = NodePath::new();
    for sp in &np.subpaths {
        let n = sp.segment_count();
        let keep: Vec<bool> = (0..n).map(|s| sp.segment(s).map(|(c, _)| !(near(c.eval(0.5)) && near(c.eval(0.25)) && near(c.eval(0.75)))).unwrap_or(true)).collect();
        if n == 0 || keep.iter().all(|k| *k) {
            out.subpaths.push(sp.clone());
            continue;
        }
        // start after a removed segment, then emit the runs of kept segments
        let start = keep.iter().position(|k| !*k).map(|s| (s + 1) % n).unwrap_or(0);
        let mut run: Vec<crate::path::Node> = vec![];
        for j in 0..n {
            let s = (start + j) % n;
            if keep[s] {
                if run.is_empty() {
                    run.push(sp.nodes[s].clone());
                }
                run.push(sp.nodes[(s + 1) % sp.nodes.len()].clone());
            } else if run.len() >= 2 {
                out.subpaths.push(crate::path::SubPath { nodes: std::mem::take(&mut run), closed: false });
            } else {
                run.clear();
            }
        }
        if run.len() >= 2 {
            out.subpaths.push(crate::path::SubPath { nodes: run, closed: false });
        }
    }
    out
}

/// The segment piece the Virtual Segment Delete tool removes: segment `seg` of subpath `si` of
/// object `id`, between the parameters `t0` and `t1` where other lines cross it (`None` runs to
/// the segment's node). `convert` when the object is a shape (rectangle, ellipse, polygon,
/// spiral…) that becomes curves first (#117).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VirtualCut {
    pub id: ObjId,
    pub convert: bool,
    pub si: usize,
    pub seg: usize,
    pub t0: Option<f64>,
    pub t1: Option<f64>,
}

/// An object's curves and the transform that places them, for Virtual Segment Delete: a curve as
/// it is, a shape (or a curve in perspective) as the curves Convert to Curves would make of it
/// (already in page space).
fn virtual_curve(o: &Object) -> Option<(NodePath, Affine, bool)> {
    match &o.kind {
        ObjKind::Path(np) if o.effects.perspective.is_none() => Some((np.clone(), o.transform, false)),
        ObjKind::Path(_) | ObjKind::Rect(_) | ObjKind::Ellipse(_) | ObjKind::Polygon(_) | ObjKind::Spiral(_) => o.to_curve().map(|c| (c, Affine::IDENTITY, true)),
        _ => None,
    }
}

/// The segment piece under `p` (page point, within `tol`) on page `page`, or `None` when the
/// click isn't on a curve or shape outline.
pub fn virtual_cut_at(doc: &Document, page: usize, p: Point, tol: f64) -> Option<VirtualCut> {
    use kurbo::{CubicBez, ParamCurve};
    let pg = doc.pages.get(page)?;
    // nearest segment under the pointer
    let mut best: Option<(ObjId, NodePath, Affine, bool, usize, usize, f64, f64)> = None;
    for o in pg.all_objects() {
        if !o.visible || o.locked {
            continue;
        }
        let Some((np, tr, convert)) = virtual_curve(o) else { continue };
        let local = tr.inverse() * p;
        if let Some((si, seg, t, q, _)) = np.nearest(local) {
            let dd = ((tr * q) - p).hypot();
            if dd <= tol && best.as_ref().map_or(true, |b| dd < b.7) {
                best = Some((o.id, np, tr, convert, si, seg, t, dd));
            }
        }
    }
    let (id, np, tr, convert, si, seg, t, _) = best?;
    let (cubic, _) = np.subpaths[si].segment(seg)?;
    let wc = CubicBez::new(tr * cubic.p0, tr * cubic.p1, tr * cubic.p2, tr * cubic.p3);
    // the other lines that may cross it: its own other segments and the other objects
    let mut lines: Vec<Vec<Point>> = vec![];
    for (osi, sp) in np.subpaths.iter().enumerate() {
        for k in 0..sp.segment_count() {
            if osi == si && k == seg {
                continue;
            }
            if let Some((c, _)) = sp.segment(k) {
                let c = CubicBez::new(tr * c.p0, tr * c.p1, tr * c.p2, tr * c.p3);
                lines.push((0..=24).map(|i| c.eval(i as f64 / 24.0)).collect());
            }
        }
    }
    for other in pg.all_objects() {
        if other.id == id || !other.visible {
            continue;
        }
        for (mut pts, closed) in geom::flatten_polylines(&other.world_path(), 0.1) {
            if closed && !pts.is_empty() {
                pts.push(pts[0]);
            }
            lines.push(pts);
        }
    }
    let n = 96;
    let samples: Vec<Point> = (0..=n).map(|i| wc.eval(i as f64 / n as f64)).collect();
    let mut hits: Vec<f64> = vec![];
    for i in 0..n {
        for l in &lines {
            for w in l.windows(2) {
                if let Some((ta, _, _)) = geom::seg_intersect(samples[i], samples[i + 1], w[0], w[1]) {
                    let tt = (i as f64 + ta) / n as f64;
                    if tt > 0.005 && tt < 0.995 {
                        hits.push(tt);
                    }
                }
            }
        }
    }
    let t0 = hits.iter().copied().filter(|x| *x < t).reduce(f64::max);
    let t1 = hits.iter().copied().filter(|x| *x > t).reduce(f64::min);
    Some(VirtualCut { id, convert, si, seg, t0, t1 })
}

/// The piece `cut` names, on the page: what Virtual Segment Delete would remove (shown under the
/// pointer before the click).
pub fn virtual_cut_piece(doc: &Document, cut: &VirtualCut) -> Option<kurbo::CubicBez> {
    use kurbo::{CubicBez, ParamCurve};
    let (np, tr, _) = virtual_curve(doc.find(cut.id)?)?;
    let (c, _) = np.subpaths.get(cut.si)?.segment(cut.seg)?;
    let wc = CubicBez::new(tr * c.p0, tr * c.p1, tr * c.p2, tr * c.p3);
    Some(wc.subsegment(cut.t0.unwrap_or(0.0)..cut.t1.unwrap_or(1.0)))
}

/// Delete the piece `cut` names (converting a shape to curves first). An object left without a
/// segment is removed. Returns the object's id when it is still there.
pub fn apply_virtual_cut(doc: &mut Document, cut: &VirtualCut) -> Option<ObjId> {
    if cut.convert {
        convert_to_curves(doc, &[cut.id]);
    }
    doc.nodes_reordered(cut.id);
    let o = doc.find_mut(cut.id)?;
    let ObjKind::Path(np) = &mut o.kind else { return Some(cut.id) };
    let mut target = cut.seg;
    if let Some(t1) = cut.t1 {
        np.insert_node(cut.si, cut.seg, t1);
    }
    if let Some(t0) = cut.t0 {
        let tt = match cut.t1 {
            Some(t1) => t0 / t1,
            None => t0,
        };
        np.insert_node(cut.si, cut.seg, tt);
        target = cut.seg + 1;
    }
    np.delete_segment(cut.si, target);
    if np.subpaths.iter().all(|s| s.nodes.len() < 2) {
        doc.remove(cut.id);
        return None;
    }
    Some(cut.id)
}
