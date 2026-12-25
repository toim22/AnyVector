//! Whose look an object has, and what changes with it. A group, a blend and a PowerClip have a
//! style of their own that is never drawn: what is seen is the style of the objects in the group,
//! of the ends of the blend, of the PowerClip's frame. What is done to a PowerClip is done to its
//! frame, and leaves the contents as they are (#188).

use crate::document::Document;
use crate::object::{DropShadow, Effects, ObjId, ObjKind, Object, RectShape};
use crate::style::{Fill, MergeMode, Outline, Style, Transparency};
use std::borrow::Cow;
use std::mem::swap;

impl Object {
    /// Whether the shape of a PowerClip's frame cuts the contents by the even-odd rule, as it is filled.
    pub fn clips_even_odd(&self) -> bool {
        self.style.even_odd && !matches!(self.kind, ObjKind::Text(_))
    }

    /// The object whose fill and outline stand for this one's: a group's first object, a
    /// PowerClip's frame, a blend's start, or the object itself.
    pub fn look(&self) -> &Object {
        match &self.kind {
            ObjKind::Group(c) => c.first().map(Object::look).unwrap_or(self),
            ObjKind::PowerClip { frame, .. } => frame.look(),
            ObjKind::Blend(b) => b.start.look(),
            _ => self,
        }
    }

    /// Runs `f` on the objects whose fill and outline this one is seen with: the objects of a
    /// group, a PowerClip's frame, the controls of a blend (not the path it follows, a line of
    /// its own), or the object itself.
    pub fn each_styled(&mut self, f: &mut dyn FnMut(&mut Object)) {
        match &mut self.kind {
            ObjKind::Group(c) => c.iter_mut().for_each(|o| o.each_styled(f)),
            ObjKind::PowerClip { frame, .. } => frame.each_styled(f),
            ObjKind::Blend(b) => {
                b.start.each_styled(f);
                b.splits.iter_mut().for_each(|s| s.obj.each_styled(f));
                b.end.each_styled(f);
            }
            _ => f(self),
        }
    }

    /// The object the effects, the transparency and the shape settings of this one are read from:
    /// a PowerClip's frame, with what the PowerClip has as a whole (see [`Whole`]); any other
    /// object is itself.
    pub fn shown(&self) -> Cow<'_, Object> {
        let ObjKind::PowerClip { frame, .. } = &self.kind else { return Cow::Borrowed(self) };
        let whole = Whole::of(self, frame);
        if !whole.any(self) {
            return frame.shown();
        }
        let (mut style, mut effects, mut o) = (self.style.clone(), self.effects.clone(), (**frame).clone());
        whole.swap(&mut style, &mut effects, &mut o);
        Cow::Owned(if o.is_container() { o.shown().into_owned() } else { o })
    }

    /// Runs `f` on the object [`Self::shown`] gives, to change it: a PowerClip's frame, while
    /// what the PowerClip has as a whole stays its own.
    pub fn edit_shown<R>(&mut self, f: impl FnOnce(&mut Object) -> R) -> R {
        let whole = match &self.kind {
            ObjKind::PowerClip { frame, .. } => Whole::of(self, frame),
            _ => return f(self),
        };
        let Object { kind: ObjKind::PowerClip { frame, .. }, style, effects, .. } = self else { unreachable!() };
        whole.swap(style, effects, frame);
        let r = frame.edit_shown(f);
        whole.swap(style, effects, frame);
        r
    }

    /// A PowerClip taken apart: its frame, with what the PowerClip had as a whole (its shadow
    /// stays with the frame), and its contents. None, and nothing changed, for any other object.
    pub fn take_apart(&mut self) -> Option<(Object, Vec<Object>)> {
        let whole = match &self.kind {
            ObjKind::PowerClip { frame, .. } => Whole::of(self, frame),
            _ => return None,
        };
        let ObjKind::PowerClip { mut frame, contents } = std::mem::replace(&mut self.kind, ObjKind::Group(vec![])) else { return None };
        whole.swap(&mut self.style, &mut self.effects, &mut frame);
        Some((*frame, contents))
    }

    /// The drop shadow this object casts: its own, or a PowerClip's frame's, which the PowerClip
    /// casts as a whole.
    pub fn cast_shadow(&self) -> Option<&DropShadow> {
        match &self.kind {
            ObjKind::PowerClip { frame, .. } => self.effects.drop_shadow.as_ref().or_else(|| frame.cast_shadow()),
            _ => self.effects.drop_shadow.as_ref(),
        }
    }
}

impl Document {
    /// [`Object::edit_shown`] of the object `id`, when there is one.
    pub fn edit_shown<R>(&mut self, id: ObjId, f: impl FnOnce(&mut Object) -> R) -> Option<R> {
        self.find_mut(id).map(|o| o.edit_shown(f))
    }

    /// The object whose shape `id` has: a PowerClip's frame, or `id` itself.
    pub fn frame_or_self(&self, id: ObjId) -> ObjId {
        match self.find(id).map(|o| &o.kind) {
            Some(ObjKind::PowerClip { frame, .. }) => self.frame_or_self(frame.id),
            _ => id,
        }
    }
}

/// What a PowerClip has as a whole, drawn on its frame and contents together. Its drop shadow is,
/// unless the frame came with one; the others are only where an older version or an importer put
/// them (the opacity of a clipped group in an SVG file), and stay there.
#[derive(Clone, Copy)]
struct Whole {
    transparency: bool,
    merge: bool,
    bitmap: bool,
    bevel: bool,
    lens: bool,
    contour: bool,
    block: bool,
    extrude: bool,
    shadow: bool,
}

impl Whole {
    fn of(pc: &Object, frame: &Object) -> Whole {
        Whole {
            transparency: pc.style.transparency != Transparency::None,
            merge: pc.style.merge != MergeMode::Normal,
            bitmap: !pc.effects.bitmap.is_empty(),
            bevel: pc.effects.bevel.is_some(),
            lens: pc.effects.lens.is_some(),
            contour: pc.effects.contour.is_some(),
            block: pc.effects.block_shadow.is_some(),
            extrude: pc.effects.extrude.is_some(),
            shadow: pc.effects.drop_shadow.is_some() || frame.cast_shadow().is_none(),
        }
    }

    /// Does the PowerClip have any of it now?
    fn any(self, pc: &Object) -> bool {
        self.transparency || self.merge || self.bitmap || self.bevel || self.lens || self.contour || self.block || self.extrude || pc.effects.drop_shadow.is_some()
    }

    /// Exchanges it between the PowerClip (its `style` and `effects`) and its frame.
    fn swap(self, style: &mut Style, effects: &mut Effects, frame: &mut Object) {
        let (fs, fe) = (&mut frame.style, &mut frame.effects);
        if self.transparency {
            swap(&mut style.transparency, &mut fs.transparency);
            swap(&mut style.transparency_target, &mut fs.transparency_target);
        }
        if self.merge {
            swap(&mut style.merge, &mut fs.merge);
        }
        if self.bitmap {
            swap(&mut effects.bitmap, &mut fe.bitmap);
        }
        if self.bevel {
            swap(&mut effects.bevel, &mut fe.bevel);
        }
        if self.lens {
            swap(&mut effects.lens, &mut fe.lens);
        }
        if self.contour {
            swap(&mut effects.contour, &mut fe.contour);
        }
        if self.block {
            swap(&mut effects.block_shadow, &mut fe.block_shadow);
        }
        if self.extrude {
            swap(&mut effects.extrude, &mut fe.extrude);
        }
        if self.shadow {
            swap(&mut effects.drop_shadow, &mut fe.drop_shadow);
        }
    }
}

/// A PowerClip's frame as it is drawn around the contents: the part under them (the fill, with
/// what is drawn behind it) and the part over them (the inner shadow, the outline and an
/// extrusion toward the viewer), which is None when nothing of the frame lies there. The drop
/// shadow is in neither: the PowerClip casts it as a whole ([`Object::cast_shadow`]).
pub fn frame_halves(frame: &Object) -> (Object, Option<Object>) {
    let mut under = frame.clone();
    under.effects.drop_shadow = None;
    // an outline behind the fill is behind the contents too, and objects made of several others
    // are drawn as one
    let one_piece = frame.is_container() || matches!(frame.kind, ObjKind::Symbol(_) | ObjKind::Table(_) | ObjKind::Dimension(_) | ObjKind::Connector(_));
    if one_piece || frame.style.outline.behind_fill {
        return (under, None);
    }
    let mut over = under.clone();
    under.effects.inner_shadow = None;
    under.style.outline = Outline::none();
    under.style.overprint_outline = false;
    if under.style.transparency_target == 2 {
        under.style.transparency = Transparency::None;
    }
    under.style.transparency_target = 0;
    (under.effects.extrude, over.effects.extrude) = crate::extrude::halves(frame);
    if !over.style.outline.is_visible() && over.effects.inner_shadow.is_none() && over.effects.extrude.is_none() {
        return (under, None);
    }
    // a bevel is lit on the fill, on the outline only where there is no fill
    if !over.style.fill.is_none() || matches!(over.kind, ObjKind::Image(_)) {
        over.effects.bevel = None;
    }
    over.style.fill = Fill::None;
    over.style.overprint_fill = false;
    over.style.overprint_bitmap = false;
    if over.style.transparency_target == 1 {
        over.style.transparency = Transparency::None;
    }
    over.style.transparency_target = 0;
    over.effects.block_shadow = None;
    over.effects.lens = None;
    match &mut over.kind {
        // characters with a color of their own are filled whatever the object's fill
        ObjKind::Text(t) => {
            t.format.color = None;
            t.spans.iter_mut().for_each(|s| s.format.color = None);
        }
        ObjKind::Image(i) => {
            let (w, h) = (i.w, i.h);
            over.kind = ObjKind::Rect(RectShape { w, h, radii: [0.0; 4], corner: Default::default() });
        }
        _ => {}
    }
    (under, Some(over))
}
