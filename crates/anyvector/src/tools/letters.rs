//! Letters changed one by one with the Shape tool (#187), as in CorelDRAW: every character of a
//! selected text has a node where it starts on the baseline. The nodes picked can be dragged or
//! nudged, which moves their characters and no others, and the fields of the property bar and
//! the Text docker change just those characters. `DocView::node_sel` holds them as
//! (text, 0, character), next to the nodes of curves.

use crate::docview::DocView;
use kurbo::{Affine, Point, Vec2};
use vector_core::text::{is_para_end, layout_shared, TextKind, TextObj, SOFT_HYPHEN};
use vector_core::{Document, ObjId, ObjKind, Object};

/// The characters of a text that have a node, each with the node's place in the document. None
/// for a text being edited, or warped by an effect (its characters are not where they are laid
/// out).
pub fn nodes(d: &DocView, o: &Object) -> Vec<(usize, Point)> {
    let ObjKind::Text(t) = &o.kind else { return vec![] };
    if o.effects.warps_geometry() || d.text_edit.as_ref().is_some_and(|e| e.obj == o.id) {
        return vec![];
    }
    let l = layout_shared(t);
    let seen = |i: usize| l.carets.get(i).and_then(|c| l.lines.get(c.2)).is_some_and(|x| !x.hidden);
    let chars = t.content.chars().enumerate().filter(|&(i, c)| !is_para_end(c) && !matches!(c, '\t' | SOFT_HYPHEN) && seen(i));
    chars.map(|(i, _)| (i, o.transform * l.shown[i].0)).collect()
}

/// The characters picked in each text that has some, as ranges in order.
pub fn picked(d: &DocView) -> Vec<(ObjId, Vec<(usize, usize)>)> {
    let mut texts: Vec<(ObjId, Vec<usize>)> = vec![];
    for &(id, _, i) in &d.node_sel {
        match texts.iter_mut().find(|t| t.0 == id) {
            Some(t) => t.1.push(i),
            None if matches!(d.doc.find(id).map(|o| &o.kind), Some(ObjKind::Text(_))) => texts.push((id, vec![i])),
            None => {}
        }
    }
    let ranges = |mut chars: Vec<usize>| {
        chars.sort_unstable();
        let mut out: Vec<(usize, usize)> = vec![];
        for i in chars {
            match out.last_mut() {
                Some(r) if i <= r.1 => r.1 = i + 1,
                _ => out.push((i, i + 1)),
            }
        }
        out
    };
    texts.into_iter().map(|(id, chars)| (id, ranges(chars))).collect()
}

/// The characters picked, being moved.
#[derive(Clone, Debug)]
pub struct Move {
    /// The texts that hold them (the first of linked frames), as they were.
    orig: Vec<(ObjId, TextObj)>,
    /// A text, characters of it, and the map from the document to the way they shift: along the
    /// line and across it, or along and across the path under the character.
    parts: Vec<(ObjId, usize, usize, Affine)>,
}

impl Move {
    pub fn of(d: &DocView) -> Option<Move> {
        let mut m = Move { orig: vec![], parts: vec![] };
        for (id, ranges) in picked(d) {
            let Some(o) = d.doc.find(id) else { continue };
            let ObjKind::Text(t) = &o.kind else { continue };
            let (head, off) = crate::dialogs::text::head_offset(&d.doc, id);
            if !m.orig.iter().any(|x| x.0 == head) {
                let Some(ObjKind::Text(h)) = d.doc.find(head).map(|o| &o.kind) else { continue };
                m.orig.push((head, h.clone()));
            }
            let [a, b, c, e, _, _] = o.transform.as_coeffs();
            let line = Affine::new([a, b, c, e, 0.0, 0.0]).inverse();
            if t.on_path.is_none() {
                m.parts.extend(ranges.into_iter().map(|(a, b)| (head, a + off, b + off, line)));
                continue;
            }
            let l = layout_shared(t);
            for i in ranges.iter().flat_map(|r| r.0..r.1) {
                let Some((_, way)) = l.shown.get(i) else { continue };
                // the path's way there, without the character's own angle
                let path = way + t.format_at(i).char_angle.to_radians();
                m.parts.push((head, i + off, i + 1 + off, Affine::rotate(-path) * line));
            }
        }
        (!m.parts.is_empty()).then_some(m)
    }

    /// Put the characters `dv` (in the document) away from where they were; `straight` keeps them
    /// on their line, or right above or below their places.
    pub fn shift(&self, doc: &mut Document, dv: Vec2, straight: bool) {
        let mut linked = false;
        for (id, orig) in &self.orig {
            let mut t = orig.clone();
            for (_, a, b, way) in self.parts.iter().filter(|p| p.0 == *id) {
                let mut v = (*way * dv.to_point()).to_vec2();
                if straight {
                    v = if v.x.abs() >= v.y.abs() { Vec2::new(v.x, 0.0) } else { Vec2::new(0.0, v.y) };
                }
                t.apply_format(*a, *b, |f| {
                    f.char_shift += v.x;
                    f.baseline_shift -= v.y;
                });
            }
            linked |= t.link_next.is_some();
            if let Some(o) = doc.find_mut(*id) {
                o.kind = ObjKind::Text(t);
            }
        }
        if linked {
            doc.update_text_flow();
        }
    }
}

/// Take the characters picked out of their texts, as one undo step. False when none is picked.
pub fn delete(d: &mut DocView) -> bool {
    let mut gone: Vec<(ObjId, usize, usize)> = vec![];
    for (id, ranges) in picked(d) {
        let (head, off) = crate::dialogs::text::head_offset(&d.doc, id);
        gone.extend(ranges.into_iter().map(|(a, b)| (head, a + off, b + off)));
    }
    if gone.is_empty() {
        return false;
    }
    // from the last one: the others keep their places
    gone.sort_by_key(|g| std::cmp::Reverse(g.1));
    d.modify("Delete", |doc, sel| {
        for (id, a, b) in gone {
            crate::dialogs::text::edit_chain(doc, id, a, b, "");
            let empty = matches!(doc.find(id).map(|o| &o.kind), Some(ObjKind::Text(t)) if t.content.is_empty() && t.kind == TextKind::Artistic);
            if empty {
                doc.remove_pruning(id);
                sel.retain(|x| *x != id);
            }
        }
    });
    d.node_sel.clear();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use vector_core::text::CharFormat;

    fn doc_with(t: TextObj, transform: Affine) -> (DocView, ObjId) {
        let mut d = DocView::new(Document::new(800.0, 600.0), "t".into(), 50);
        let id = d.doc.new_id();
        d.add_objects("add", vec![Object::new(id, ObjKind::Text(t), transform, vector_core::Style::text_default())]);
        (d, id)
    }

    fn text(d: &DocView, id: ObjId) -> &TextObj {
        match &d.doc.find(id).unwrap().kind {
            ObjKind::Text(t) => t,
            _ => panic!(),
        }
    }

    #[test]
    fn neighbors_picked_in_any_order_are_one_range() {
        let (mut d, id) = doc_with(TextObj::artistic("ABCDEF", CharFormat::default()), Affine::IDENTITY);
        let other = d.doc.new_id();
        d.node_sel = vec![(id, 0, 4), (id, 0, 1), (id, 0, 2), (id, 0, 1), (other, 0, 0)];
        assert_eq!(picked(&d), vec![(id, vec![(1, 3), (4, 5)])]);
    }

    #[test]
    fn a_letter_goes_where_it_is_dragged_in_a_turned_text() {
        let turned = Affine::translate((300.0, 300.0)) * Affine::rotate(0.7) * Affine::scale(2.0);
        let (mut d, id) = doc_with(TextObj::artistic("ABC", CharFormat { size: 40.0, ..Default::default() }), turned);
        let at = |d: &DocView, i: usize| nodes(d, d.doc.find(id).unwrap()).into_iter().find(|n| n.0 == i).unwrap().1;
        let before = [at(&d, 0), at(&d, 1), at(&d, 2)];
        d.node_sel = vec![(id, 0, 1)];
        let m = Move::of(&d).unwrap();
        m.shift(&mut d.doc, Vec2::new(25.0, -10.0), false);
        assert!((at(&d, 1) - before[1] - Vec2::new(25.0, -10.0)).hypot() < 1e-6, "{:?}", at(&d, 1));
        assert!((at(&d, 0) - before[0]).hypot() < 1e-9 && (at(&d, 2) - before[2]).hypot() < 1e-9);
        // always from where it was, and with Ctrl along the line
        m.shift(&mut d.doc, Vec2::new(25.0, 0.0), true);
        let f = text(&d, id).format_at(1).clone();
        assert!((f.char_shift - 25.0 * 0.7f64.cos() / 2.0).abs() < 1e-9 && f.baseline_shift == 0.0, "{f:?}");
    }

    #[test]
    fn deleting_picked_letters_leaves_the_others() {
        let (mut d, id) = doc_with(TextObj::artistic("ABCDEF", CharFormat::default()), Affine::IDENTITY);
        assert!(!delete(&mut d));
        d.node_sel = vec![(id, 0, 0), (id, 0, 3), (id, 0, 4)];
        assert!(delete(&mut d));
        assert_eq!(text(&d, id).content, "BCF");
        assert!(d.node_sel.is_empty());
        // the last ones take the text with them
        d.node_sel = vec![(id, 0, 0), (id, 0, 1), (id, 0, 2)];
        assert!(delete(&mut d));
        assert!(d.doc.find(id).is_none() && d.selection.is_empty());
        d.undo();
        assert_eq!(text(&d, id).content, "BCF");
    }
}
