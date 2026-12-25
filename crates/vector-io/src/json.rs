//! The document of a drawing as JSON. Groups in groups are read and written one inside the other: that is done on a
//! thread of its own with much stack, so that drawings with many of them open again.

use crate::{IoError, Result};
use vector_core::Document;

/// How deep the brackets of a drawing may go: about 300 groups one in the other. A file with more could not be drawn.
const MAX_DEPTH: usize = 1024;

const TOO_DEEP: &str = "too many groups inside one another";

/// (only what is used of it takes memory)
const STACK: usize = 256 << 20;

fn with_stack<R: Send>(f: impl FnOnce() -> R + Send) -> Result<R> {
    std::thread::scope(|s| {
        let t = std::thread::Builder::new().stack_size(STACK).spawn_scoped(s, f)?;
        t.join().map_err(|_| IoError::Format("the drawing could not be read or written".into()))
    })
}

/// How many brackets are open at once in `json`.
fn depth(json: &[u8]) -> usize {
    let (mut now, mut most) = (0usize, 0);
    let (mut text, mut escaped) = (false, false);
    for b in json {
        match b {
            _ if escaped => escaped = false,
            b'\\' if text => escaped = true,
            b'"' => text = !text,
            b'[' | b'{' if !text => {
                now += 1;
                most = most.max(now);
            }
            b']' | b'}' if !text => now = now.saturating_sub(1),
            _ => {}
        }
    }
    most
}

/// `doc` as JSON; an error when it could not be read again.
pub(crate) fn write(doc: &Document) -> Result<Vec<u8>> {
    let json = with_stack(|| serde_json::to_vec(doc))?.map_err(|e| IoError::Format(e.to_string()))?;
    if depth(&json) > MAX_DEPTH {
        return Err(IoError::Format(TOO_DEEP.into()));
    }
    Ok(json)
}

/// The document in `json`.
pub(crate) fn read(json: &[u8]) -> Result<Document> {
    if depth(json) > MAX_DEPTH {
        return Err(IoError::Format(TOO_DEEP.into()));
    }
    let mut doc = with_stack(|| {
        let mut d = serde_json::Deserializer::from_slice(json);
        d.disable_recursion_limit();
        let doc = <Document as serde::Deserialize>::deserialize(&mut d)?;
        d.end().map(|()| doc)
    })?
    .map_err(|e: serde_json::Error| IoError::Format(e.to_string()))?;
    doc.drop_symbol_cycles();
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Affine;
    use vector_core::document::SymbolDef;
    use vector_core::object::RectShape;
    use vector_core::{ObjKind, Object, Style};

    fn in_groups(n: usize) -> Document {
        let mut doc = Document::new(200.0, 200.0);
        let id = doc.new_id();
        let shape = RectShape { w: 50.0, h: 50.0, radii: [0.0; 4], corner: Default::default() };
        let mut o = Object::new(id, ObjKind::Rect(shape), Affine::translate((20.0, 20.0)), Style::default());
        for _ in 0..n {
            o = Object::new(doc.new_id(), ObjKind::Group(vec![o]), Affine::IDENTITY, Style::default());
        }
        doc.pages[0].layers[0].objects.push(o);
        doc
    }

    #[test]
    fn brackets_in_texts_do_not_count() {
        assert_eq!(depth(br#"{"a":[1,{"b":"[[[{\"[["}],"c":"\\"}"#), 3);
    }

    /// 38 groups one in the other were saved, but not opened again.
    #[test]
    fn many_groups_in_groups_open_again() {
        for n in [38, 200] {
            let doc = in_groups(n);
            let back = read(&write(&doc).unwrap()).unwrap();
            assert_eq!(back.pages[0].layers[0].objects, doc.pages[0].layers[0].objects, "{n}");
        }
        let bytes = crate::native::save_to_bytes(&in_groups(60)).unwrap();
        assert!(crate::native::load_from_bytes(&bytes).is_ok());
        // more than can be read is not written
        assert!(write(&in_groups(2000)).is_err());
    }

    #[test]
    fn a_symbol_in_itself_is_taken_apart_when_read() {
        let mut doc = Document::new(200.0, 200.0);
        let instance = |doc: &mut Document, s| Object::new(doc.new_id(), ObjKind::Symbol(s), Affine::IDENTITY, Style::default());
        let (a, b) = (doc.new_id(), doc.new_id());
        let (in_a, in_b, on_page) = (instance(&mut doc, b), instance(&mut doc, a), instance(&mut doc, a));
        let shape = in_groups(1).pages[0].layers[0].objects[0].clone();
        doc.symbols.push(SymbolDef { id: a, name: "A".into(), objects: vec![in_a], link: None });
        doc.symbols.push(SymbolDef { id: b, name: "B".into(), objects: vec![shape, in_b], link: None });
        doc.pages[0].layers[0].objects.push(on_page);
        let back = read(&serde_json::to_vec(&doc).unwrap()).unwrap();
        let kept: usize = back.symbols.iter().map(|s| s.objects.len()).sum();
        assert_eq!(kept, 2, "only the instance that closes the circle goes");
        assert!(!back.symbols.iter().any(|s| s.objects.iter().any(|o| back.holds_symbol(o, s.id))));
        assert!(back.symbol_bounds(a).is_some());
        assert_eq!(back.pages[0].layers[0].objects.len(), 1);
    }
}
