//! What the renderer found out about the objects of a document, kept while the document stays as it
//! is and only the view changes.
//!
//! The objects outside the window are left out of its picture. That takes the bounds of every object
//! of the page, and those take its path or its text layout: for a large drawing, and once more for
//! each group an object is in, that was much of the time a picture took, also when almost nothing
//! of the drawing was in sight (#174).

use kurbo::Rect;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;
use vector_core::document::Document;
use vector_core::object::{blend_steps, BlendObj, Object};
use vector_core::ObjId;

/// See the module. Made for one document in memory (not for a copy of it), it is void as soon as
/// anything in that document changes.
#[derive(Debug)]
pub struct Known {
    /// The objects of the pages drawn by their addresses: what the renderer makes for itself (a step
    /// of a blend, an object of a symbol in its place) isn't found here.
    objects: HashMap<usize, Facts>,
}

/// Filled in when first needed.
#[derive(Debug)]
struct Facts {
    id: ObjId,
    visual: OnceLock<Rect>,
    /// An instance of a symbol: the bounds of each object of the symbol where the instance has it.
    placed: OnceLock<Vec<Rect>>,
    /// A blend: its steps.
    steps: OnceLock<Vec<Object>>,
}

impl Known {
    /// For drawing the pages `pages` of `doc` again and again.
    pub fn new(doc: &Document, pages: impl IntoIterator<Item = usize>) -> Known {
        let mut objects = HashMap::new();
        for page in pages {
            for (_, _, l) in doc.layers_on_page(page) {
                for o in &l.objects {
                    o.walk(&mut |x| {
                        objects.insert(address(x), Facts { id: x.id, visual: OnceLock::new(), placed: OnceLock::new(), steps: OnceLock::new() });
                    });
                }
            }
        }
        Known { objects }
    }

    fn facts(&self, o: &Object) -> Option<&Facts> {
        self.objects.get(&address(o)).filter(|f| f.id == o.id)
    }

    /// The bounds of the objects of the symbol of which `o` is an instance, which `find` finds.
    /// `None` for an object that isn't known.
    pub(crate) fn placed(&self, o: &Object, find: impl FnOnce() -> Vec<Rect>) -> Option<&[Rect]> {
        Some(self.facts(o)?.placed.get_or_init(find))
    }
}

fn address(o: &Object) -> usize {
    o as *const Object as usize
}

/// `o.visual_bounds()`, at once when `known` has it.
pub(crate) fn visual_bounds(known: Option<&Known>, o: &Object) -> Rect {
    match known.and_then(|k| k.facts(o)) {
        Some(f) => *f.visual.get_or_init(|| o.visual_bounds()),
        None => o.visual_bounds(),
    }
}

/// The steps of the blend `b`, the object `o`.
pub(crate) fn steps<'a>(known: Option<&'a Known>, o: &Object, b: &BlendObj) -> Cow<'a, [Object]> {
    match known.and_then(|k| k.facts(o)) {
        Some(f) => Cow::Borrowed(f.steps.get_or_init(|| blend_steps(b, || 0)).as_slice()),
        None => Cow::Owned(blend_steps(b, || 0)),
    }
}
