//! The Order commands (Object ▸ Order, #185): To Front, To Back, Forward One, Back One, In Front
//! Of, Behind and Reverse Order.
//!
//! They give the selected objects another place among the objects they are with: on their layer,
//! in their group, inside their PowerClip. The start and the end object of a blend are two such
//! objects with the steps between them: one picked alone goes to the top or to the bottom of the
//! blend, and the other end takes its place ([`BlendObj::start_on_top`]).
//!
//! What a command does is worked out as a new arrangement of each of those lists. One that leaves
//! them all as they are changes nothing, and its menu item is off ([`can_reorder`] and the like).

use crate::document::Document;
use crate::object::{ObjId, ObjKind, Object};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Order {
    ToFront,
    ToBack,
    ForwardOne,
    BackOne,
}

/// Where objects are kept together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Home {
    /// A layer (page, layer).
    Layer(usize, usize),
    /// A group, or the contents of a PowerClip.
    Inside(ObjId),
    /// The two ends of a blend, the lower one first.
    Ends(ObjId),
}

/// The selected objects that are kept in one place: how many objects there are, and the places of
/// the selected ones among them, ascending (0 is the bottom).
struct Held {
    home: Home,
    len: usize,
    at: Vec<usize>,
    ids: Vec<ObjId>,
}

/// The selected objects by where they are kept, bottom to top. An object inside another selected
/// one goes with that one. The property bar asks on every frame, so the walk ends at the last one.
fn held(doc: &Document, ids: &[ObjId]) -> Vec<Held> {
    let many: Option<HashSet<ObjId>> = (ids.len() > 8).then(|| ids.iter().copied().collect());
    let wanted = |id: ObjId| many.as_ref().map_or_else(|| ids.contains(&id), |m| m.contains(&id));
    let mut left = many.as_ref().map_or(ids.len(), |m| m.len());
    let mut out = vec![];
    for (pi, p) in doc.pages.iter().enumerate() {
        for (li, l) in p.layers.iter().enumerate() {
            held_in(&l.objects, Home::Layer(pi, li), &wanted, &mut left, &mut out);
        }
    }
    out
}

/// `left` is how many of the wanted objects are still to be found.
fn held_in(list: &[Object], home: Home, wanted: &dyn Fn(ObjId) -> bool, left: &mut usize, out: &mut Vec<Held>) {
    let mut h = Held { home, len: list.len(), at: vec![], ids: vec![] };
    for (i, o) in list.iter().enumerate() {
        if *left == 0 {
            break;
        }
        if wanted(o.id) {
            h.at.push(i);
            h.ids.push(o.id);
            *left -= 1;
        } else {
            held_inside(o, wanted, left, out);
        }
    }
    if !h.at.is_empty() {
        out.push(h);
    }
}

fn held_inside(o: &Object, wanted: &dyn Fn(ObjId) -> bool, left: &mut usize, out: &mut Vec<Held>) {
    match &o.kind {
        ObjKind::Group(c) => held_in(c, Home::Inside(o.id), wanted, left, out),
        ObjKind::PowerClip { contents, .. } => held_in(contents, Home::Inside(o.id), wanted, left, out),
        ObjKind::Blend(b) => {
            let (at, ids): (Vec<usize>, Vec<ObjId>) = b.ends().into_iter().map(|e| e.id).enumerate().filter(|(_, id)| wanted(*id)).unzip();
            *left = left.saturating_sub(at.len());
            if !at.is_empty() {
                out.push(Held { home: Home::Ends(o.id), len: 2, at, ids });
            }
            for c in o.children().into_iter().filter(|c| !wanted(c.id)) {
                held_inside(c, wanted, left, out);
            }
        }
        _ => {}
    }
}

/// The new arrangement of a list of `n` objects when the ones at `at` get an Order command: the
/// places the objects have now, in their new order (the bottom one first).
fn arranged(n: usize, at: &[usize], order: Order) -> Vec<usize> {
    let on = |i: usize| at.binary_search(&i).is_ok();
    let mut v: Vec<usize> = (0..n).collect();
    match order {
        Order::ToFront => v.sort_by_key(|i| on(*i)),
        Order::ToBack => v.sort_by_key(|i| !on(*i)),
        // one place each, past an object that isn't selected
        Order::ForwardOne => {
            for &i in at.iter().rev() {
                if i + 1 < n && !on(v[i + 1]) {
                    v.swap(i, i + 1);
                }
            }
        }
        Order::BackOne => {
            for &i in at {
                if i > 0 && !on(v[i - 1]) {
                    v.swap(i, i - 1);
                }
            }
        }
    }
    v
}

/// Whether [`arranged`] changes the list: not when the selected objects are already the ones on
/// top (or at the bottom).
fn moves(h: &Held, order: Order) -> bool {
    match order {
        Order::ToFront | Order::ForwardOne => h.at[0] + h.at.len() < h.len,
        Order::ToBack | Order::BackOne => h.at[h.at.len() - 1] >= h.at.len(),
    }
}

/// Put the objects of `home` in the arrangement `to`.
fn rearrange(doc: &mut Document, home: Home, to: &[usize]) {
    let list = match home {
        Home::Layer(p, l) => &mut doc.pages[p].layers[l].objects,
        Home::Inside(id) => match doc.find_mut(id).map(|o| &mut o.kind) {
            Some(ObjKind::Group(c)) => c,
            Some(ObjKind::PowerClip { contents, .. }) => contents,
            _ => return,
        },
        Home::Ends(id) => {
            if let Some(ObjKind::Blend(b)) = doc.find_mut(id).map(|o| &mut o.kind) {
                b.start_on_top ^= to == [1, 0];
            }
            return;
        }
    };
    let mut old: Vec<Option<Object>> = std::mem::take(list).into_iter().map(Some).collect();
    *list = to.iter().filter_map(|i| old[*i].take()).collect();
}

/// Whether To Front, To Back, Forward One or Back One changes anything for the objects `ids`.
pub fn can_reorder(doc: &Document, ids: &[ObjId], order: Order) -> bool {
    held(doc, ids).iter().any(|h| moves(h, order))
}

/// To Front, To Back, Forward One and Back One. False when nothing changed.
pub fn reorder(doc: &mut Document, ids: &[ObjId], order: Order) -> bool {
    let mut changed = false;
    for h in held(doc, ids).iter().filter(|h| moves(h, order)) {
        rearrange(doc, h.home, &arranged(h.len, &h.at, order));
        changed = true;
    }
    changed
}

/// What Reverse Order turns round: selected objects that are kept together; with one object
/// selected, the two ends of a blend or the objects of a group.
fn reversible(doc: &Document, ids: &[ObjId]) -> Vec<Held> {
    let mut v = held(doc, ids);
    if v.len() == 1 && v[0].ids.len() == 1 {
        let id = v[0].ids[0];
        match doc.find(id).map(|o| &o.kind) {
            Some(ObjKind::Blend(_)) => return vec![Held { home: Home::Ends(id), len: 2, at: vec![0, 1], ids: vec![] }],
            Some(ObjKind::Group(c)) if c.len() > 1 => return vec![Held { home: Home::Inside(id), len: c.len(), at: (0..c.len()).collect(), ids: vec![] }],
            _ => {}
        }
    }
    v.retain(|h| h.at.len() > 1);
    v
}

/// Whether Reverse Order changes anything for the objects `ids`.
pub fn can_reverse(doc: &Document, ids: &[ObjId]) -> bool {
    !reversible(doc, ids).is_empty()
}

/// Reverse Order: the lowest of the selected objects becomes the one on top, and so on. On a blend
/// selected alone its start and end change places, on a group its objects. False when nothing
/// changed.
pub fn reverse_order(doc: &mut Document, ids: &[ObjId]) -> bool {
    let lists = reversible(doc, ids);
    for h in &lists {
        let mut to: Vec<usize> = (0..h.len).collect();
        for (i, j) in h.at.iter().zip(h.at.iter().rev()) {
            to[*i] = *j;
        }
        rearrange(doc, h.home, &to);
    }
    !lists.is_empty()
}

/// `target` and the objects it is in, up to the one on the layer.
fn around(doc: &Document, target: ObjId) -> Vec<ObjId> {
    let mut v = vec![target];
    while let Some(p) = doc.parent_of(v[v.len() - 1]) {
        v.push(p);
    }
    v
}

/// The object of `home` that is or holds the last of `chain` (see [`around`]), for objects that
/// stay in their group: its place there.
fn place_in(doc: &Document, home: Home, chain: &[ObjId]) -> Option<usize> {
    let Home::Inside(id) = home else { return None };
    match &doc.find(id)?.kind {
        ObjKind::Group(c) => c,
        ObjKind::PowerClip { contents, .. } => contents,
        _ => return None,
    }
    .iter()
    .position(|o| chain.contains(&o.id))
}

/// Whether In Front Of and Behind have another object to go by for one of the objects `ids`: on
/// the layers shown, in its group or its PowerClip; the end of a blend has the other end.
pub fn can_place(doc: &Document, ids: &[ObjId]) -> bool {
    let held = held(doc, ids);
    let on_layers: usize = held.iter().filter(|h| matches!(h.home, Home::Layer(..))).map(|h| h.at.len()).sum();
    held.iter().any(|h| match h.home {
        Home::Layer(p, _) => doc.pages[p].layers.iter().filter(|l| l.visible).map(|l| l.objects.len()).sum::<usize>() > on_layers,
        _ => h.at.len() < h.len,
    })
}

/// Whether the objects `ids` can go in front of or behind `target`: anything on a layer can, what
/// is in a group, a PowerClip or a blend only by an object of the same one.
pub fn can_place_by(doc: &Document, ids: &[ObjId], target: ObjId) -> bool {
    let chain = around(doc, target);
    held(doc, ids).iter().any(|h| match h.home {
        Home::Layer(..) => true,
        Home::Ends(id) => chain.contains(&id),
        Home::Inside(_) => place_in(doc, h.home, &chain).is_some(),
    })
}

/// In Front Of / Behind: put the objects `ids` just above or below `target` (or the group around
/// it that is among them), keeping their own order. Objects on a layer go to the layer of the
/// target; those in a group or a PowerClip stay there. An end of a blend goes above or below
/// the rest of the blend. False when nothing changed.
pub fn place_relative(doc: &mut Document, ids: &[ObjId], target: ObjId, in_front: bool) -> bool {
    let chain = around(doc, target);
    let top = chain[chain.len() - 1];
    let held = held(doc, ids);
    let mut changed = false;
    // the new arrangement of a list whose objects at `at` go by the one at `a`
    let beside = |n: usize, at: &[usize], a: usize| -> Vec<usize> {
        let at: Vec<usize> = at.iter().copied().filter(|i| *i != a).collect();
        let mut v: Vec<usize> = (0..n).filter(|i| at.binary_search(i).is_err()).collect();
        let k = v.iter().position(|i| *i == a).map_or(v.len(), |k| k + in_front as usize);
        v.splice(k..k, at);
        v
    };
    let mut put = |doc: &mut Document, home: Home, to: Vec<usize>| {
        if to.iter().enumerate().any(|(k, i)| k != *i) {
            rearrange(doc, home, &to);
            changed = true;
        }
    };
    for h in &held {
        match h.home {
            Home::Layer(..) => {}
            Home::Ends(id) => {
                if h.at.len() == 1 && chain.contains(&id) && !chain.contains(&h.ids[0]) {
                    put(doc, h.home, arranged(2, &h.at, if in_front { Order::ToFront } else { Order::ToBack }));
                }
            }
            Home::Inside(_) => {
                if let Some(a) = place_in(doc, h.home, &chain) {
                    put(doc, h.home, beside(h.len, &h.at, a));
                }
            }
        }
    }
    // on the layers: within the target's layer, or from the others to it
    let layers: Vec<&Held> = held.iter().filter(|h| matches!(h.home, Home::Layer(..))).collect();
    let Some((p, l, a)) = doc.locate(top) else { return changed };
    if let [h] = layers.as_slice() {
        if h.home == Home::Layer(p, l) {
            put(doc, h.home, beside(h.len, &h.at, a));
            return changed;
        }
    }
    let moved: Vec<Object> = layers.iter().flat_map(|h| &h.ids).filter(|id| **id != top).filter_map(|id| doc.remove(*id)).collect();
    if let Some((p, l, a)) = doc.locate(top) {
        changed |= !moved.is_empty();
        let at = a + in_front as usize;
        doc.pages[p].layers[l].objects.splice(at..at, moved);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What greys an item is what the command does: every selection of a list of up to 6 objects.
    #[test]
    fn a_command_is_off_exactly_when_it_changes_nothing() {
        for n in 1..=6usize {
            for bits in 1..1u32 << n {
                let at: Vec<usize> = (0..n).filter(|i| bits >> i & 1 == 1).collect();
                let h = Held { home: Home::Layer(0, 0), len: n, ids: vec![], at };
                for order in [Order::ToFront, Order::ToBack, Order::ForwardOne, Order::BackOne] {
                    let to = arranged(n, &h.at, order);
                    let mut all = to.clone();
                    all.sort();
                    assert!(all.iter().enumerate().all(|(k, i)| k == *i), "an object was lost: {to:?}");
                    assert_eq!(moves(&h, order), to != all, "{n} objects, {:?} selected, {order:?}: {to:?}", h.at);
                    // the selected objects keep their own order
                    let own: Vec<usize> = to.iter().copied().filter(|i| h.at.contains(i)).collect();
                    assert_eq!(own, h.at, "{order:?}");
                }
            }
        }
    }
}
