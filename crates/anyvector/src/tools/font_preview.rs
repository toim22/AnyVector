//! The selected text in the font pointed at in a font list (#187), before it is chosen. The
//! drawing window shows a copy of the document with the font in it, as it does for an input
//! method's composition (`ime`): the document, its undo steps and its backups never see it.
//!
//! Drawing a large document takes longer than the pointer rests on a name, so the text waits
//! for the pointer to stay on one: the names passed over are never drawn.

use crate::app::AnyVectorApp;
use crate::propbar::text as fields;
use egui::{Context, Id};
use std::hash::{Hash, Hasher};
use std::time::Duration;
use vector_core::text::Faces;
use vector_core::Document;

/// How long the pointer rests on a font before the text shows in it (seconds): longer when the
/// drawing takes long to draw, but never as long as this.
const WAIT: f64 = 0.12;
const LONGEST_WAIT: f64 = 0.8;

#[derive(Default)]
pub struct FontPreview {
    pointed: Option<Pointed>,
    shown: Option<Shown>,
    /// How long the last one took to draw (seconds).
    took: f64,
    /// The faces in memory before the first one was shown: the others go with it.
    faces: Option<Faces>,
    /// The fonts (`fonts_version`) the drawing was last drawn with.
    fonts: u64,
}

struct Pointed {
    /// The list it is in.
    list: Id,
    font: String,
    since: f64,
    /// The last frame the list was there and said so.
    frame: u64,
}

struct Shown {
    /// The document and what is selected in it.
    of: u64,
    uid: u64,
    font: String,
    doc: Document,
}

impl FontPreview {
    /// The document to draw instead of document `uid`.
    pub fn doc(&self, uid: u64) -> Option<&Document> {
        self.shown.as_ref().filter(|s| s.uid == uid).map(|s| &s.doc)
    }

    /// Changes with what is drawn in document `uid` (for the render cache).
    pub fn key(&self, uid: u64) -> Option<(u64, &str)> {
        self.shown.as_ref().filter(|s| s.uid == uid).map(|s| (s.of, s.font.as_str()))
    }

    /// The font the text is shown in.
    #[cfg(test)]
    pub fn font(&self) -> Option<&str> {
        self.shown.as_ref().map(|s| s.font.as_str())
    }

    /// The drawing window took this long to draw.
    pub fn drawn(&mut self, uid: u64, took: Duration) {
        if self.doc(uid).is_some() {
            self.took = took.as_secs_f64();
        }
    }

    fn end(&mut self) {
        self.shown = None;
        if let Some(keep) = self.faces.take() {
            vector_core::text::fonts().lock().unload_all_but(&keep);
        }
    }
}

/// The font list `list` points at `font` now, or at nothing.
pub fn point(app: &mut AnyVectorApp, ctx: &Context, list: Id, font: Option<String>) {
    let (now, frame) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
    let p = &mut app.ts.font_preview;
    match (font, &mut p.pointed) {
        (Some(f), Some(at)) if at.list == list && at.font == f => at.frame = frame,
        (Some(font), at) => {
            *at = Some(Pointed { list, font, since: now, frame });
            ctx.request_repaint();
        }
        // the text comes back at once
        (None, Some(at)) if at.list == list => {
            p.pointed = None;
            ctx.request_repaint();
        }
        (None, _) => {}
    }
}

/// Bring what document `ai` shows up to date, before it is drawn.
pub fn update(app: &mut AnyVectorApp, ctx: &Context, ai: usize) {
    fonts_changed(app);
    if app.active != Some(ai) || app.ts.font_preview.pointed.is_none() && app.ts.font_preview.shown.is_none() {
        return;
    }
    let (now, frame) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
    let p = &mut app.ts.font_preview;
    if let Some(at) = &p.pointed {
        if at.frame + 1 < frame {
            // its bar, docker or dialog has gone
            p.pointed = None;
        } else if at.frame < frame {
            // a floating docker is drawn after the drawing: see whether it is still there
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
    let Some((font, since)) = p.pointed.as_ref().map(|at| (at.font.clone(), at.since)) else {
        p.end();
        return;
    };
    let targets = fields::targets(app);
    let same = targets.is_empty() || fields::font(app) == font;
    let Some(d) = app.docs.get(ai) else { return };
    let p = &mut app.ts.font_preview;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (d.uid, d.history.revision, &*targets).hash(&mut h);
    let of = h.finish();
    if same || p.shown.as_ref().is_some_and(|s| s.of != of) {
        // the text has the font, or is another one by now
        p.end();
    }
    if same || p.shown.as_ref().is_some_and(|s| s.font == font) {
        return;
    }
    // the font shown before stays until this one's turn
    let left = since + (p.took * 1.5).clamp(WAIT, LONGEST_WAIT) - now;
    if left > 0.0 {
        ctx.request_repaint_after(Duration::from_secs_f64(left));
        return;
    }
    {
        let mut fonts = vector_core::text::fonts().lock();
        match &p.faces {
            Some(keep) => fonts.unload_all_but(keep),
            None => p.faces = Some(fonts.loaded()),
        }
    }
    let mut doc = d.doc.clone();
    fields::change(&mut doc, &targets, &|c| c.font = font.clone());
    // what a change of the document does after itself (`DocView::after_change`)
    doc.update_connectors();
    doc.update_page_numbers();
    doc.update_text_flow();
    doc.update_perspectives();
    doc.update_dimensions();
    p.shown = Some(Shown { of, uid: d.uid, font, doc });
}

/// Put the document shown in the place of the active one, or back: for drawing the handles, the
/// caret and the selected letters where the text is shown.
pub fn swap(app: &mut AnyVectorApp) {
    let (Some(d), Some(s)) = (app.active.and_then(|a| app.docs.get_mut(a)), &mut app.ts.font_preview.shown) else { return };
    if s.uid == d.uid {
        std::mem::swap(&mut d.doc, &mut s.doc);
    }
}

/// Fonts were installed, removed or came with a drawing: lay out and draw the texts again.
fn fonts_changed(app: &mut AnyVectorApp) {
    let fonts = vector_core::text::fonts_version();
    if std::mem::replace(&mut app.ts.font_preview.fonts, fonts) != fonts {
        app.ts.font_preview.end();
        app.ts.renderer.clear_caches();
        for d in app.docs.iter_mut() {
            d.cache.key = 0;
        }
    }
}
