//! The area and the outline length of the selection (#128), for the Properties docker and the
//! status bar.

use crate::docview::DocView;
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::Duration;
use vector_core::document::SymbolDef;
use vector_core::measure::{measure, Measured};
use vector_core::{ObjKind, Object};

/// So many shapes and nodes are measured in the frame that shows them: some milliseconds at worst,
/// when their outlines cross all over the page.
const AT_ONCE: usize = 10;

#[derive(Default)]
struct Sums {
    /// The selection measured last, and what came out.
    done: (u64, Option<Measured>),
    /// The one being measured.
    next: Option<(u64, Receiver<Measured>)>,
}

/// The shapes and nodes of `o`; for what takes longer to work out, more than are measured at once.
fn parts(o: &Object) -> usize {
    match &o.kind {
        _ if o.effects.warps_geometry() => AT_ONCE + 1,
        ObjKind::Rect(_) | ObjKind::Ellipse(_) | ObjKind::Image(_) => 1,
        ObjKind::Path(p) => p.node_count(),
        ObjKind::Group(c) => c.iter().map(parts).sum(),
        _ => AT_ONCE + 1,
    }
}

fn total<'a>(objs: impl IntoIterator<Item = &'a Object>, symbols: &[SymbolDef]) -> Measured {
    let mut sum = Measured::default();
    objs.into_iter().for_each(|o| sum += measure(o, symbols));
    sum
}

/// The sums over the selection, `None` until they are there. All but small ones are worked out in the
/// background: a selection may hold thousands of curves, and they change with every step of a drag.
fn selection(ctx: &egui::Context, d: &DocView) -> Option<Measured> {
    thread_local! {
        static SUMS: RefCell<Sums> = Default::default();
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (d.uid, d.history.revision, &d.selection).hash(&mut h);
    let key = h.finish();
    SUMS.with(|s| {
        let s = &mut *s.borrow_mut();
        let objects = || d.doc.find_all(&d.doc.outermost(&d.selection));
        if s.done.0 != key && s.next.as_ref().is_none_or(|n| n.0 != key) {
            let objs = objects();
            if objs.iter().map(|o| parts(o)).sum::<usize>() <= AT_ONCE {
                s.done = (key, Some(total(objs, &d.doc.symbols)));
            }
        }
        while s.done.0 != key {
            let (of, rx) = s.next.get_or_insert_with(|| {
                let (tx, rx) = channel();
                let objs: Vec<Object> = objects().into_iter().cloned().collect();
                let (symbols, ctx) = (d.doc.symbols.clone(), ctx.clone());
                let work = move || {
                    let _ = tx.send(total(&objs, &symbols));
                    ctx.request_repaint();
                };
                // the stack of the main thread: groups are measured one call inside the other
                let _ = std::thread::Builder::new().name("measure".into()).stack_size(8 << 20).spawn(work);
                (key, rx)
            });
            // most of these take no longer than a frame can wait
            match rx.recv_timeout(Duration::from_millis(4)) {
                Err(RecvTimeoutError::Timeout) => return None,
                r => s.done = (*of, r.ok()),
            }
            s.next = None;
        }
        s.done.1
    })
}

pub const AREA: &str = "Area:";
pub const LENGTH: &str = "Outline length:";

/// The captions and values to show for the selection, without what it has none of; `None` while it
/// is being measured.
pub fn texts(ctx: &egui::Context, d: &DocView) -> Option<Vec<(&'static str, String)>> {
    let m = selection(ctx, d)?;
    let (area, length) = m.texts(d.doc.settings.unit, d.doc.settings.measure());
    Some([(m.area, AREA, area), (m.length, LENGTH, length)].into_iter().filter(|x| x.0 > 0.0).map(|(_, caption, text)| (caption, text)).collect())
}
