//! The text fields of the property bar (font, size, style, alignment), also used by the Text
//! docker.

use super::fields;
use crate::app::AnyVectorApp;
use egui::Ui;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use vector_core::text::{CharFormat, TextAlign, TextObj};
use vector_core::{Document, ObjId, ObjKind, Object};

/// The texts a change goes to, each with the characters it changes (`None`: all of them).
/// Linked frames have their text in the first of them, which stands here for the others.
pub type Targets = Vec<(ObjId, Option<Vec<(usize, usize)>>)>;

/// The characters the fields show and change: those selected while editing a text or picked with
/// the Shape tool, else the whole text of every selected text object, in groups too. Empty with no
/// text selected.
pub fn targets(app: &AnyVectorApp) -> Rc<Targets> {
    thread_local! {
        // the fields ask several times a frame, and the selection may hold thousands of objects
        static FOUND: RefCell<(u64, Rc<Targets>)> = Default::default();
    }
    let Some(d) = app.doc() else { return Default::default() };
    let edited = d.text_edit.as_ref().map(|te| (te.obj, te.caret.min(te.anchor), te.caret.max(te.anchor)));
    let nodes = if app.tool == crate::tools::ToolId::Shape { &d.node_sel[..] } else { &[] };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (d.uid, d.history.revision, &d.selection, edited, nodes).hash(&mut h);
    let key = h.finish() | 1;
    if let Some(t) = FOUND.with(|f| Some(f.borrow()).filter(|f| f.0 == key).map(|f| f.1.clone())) {
        return t;
    }
    fn texts<'a>(o: &'a Object, out: &mut Vec<&'a Object>) {
        match &o.kind {
            ObjKind::Text(_) => out.push(o),
            ObjKind::Group(g) => g.iter().for_each(|c| texts(c, out)),
            // a PowerClip looks like its frame (#188)
            ObjKind::PowerClip { frame, .. } => texts(frame, out),
            _ => {}
        }
    }
    let mut found = vec![];
    match edited {
        Some((id, ..)) => found.extend(d.doc.find(id)),
        None => d.doc.find_all(&d.selection).into_iter().for_each(|o| texts(o, &mut found)),
    }
    let letters = edited.filter(|(_, a, b)| b > a).map(|(_, a, b)| (a, b));
    let mut out = Targets::new();
    // the characters picked (#187)
    for (id, ranges) in if nodes.is_empty() { vec![] } else { crate::tools::letters::picked(d) } {
        let (id, off) = crate::dialogs::text::head_offset(&d.doc, id);
        let ranges = ranges.into_iter().map(|(a, b)| (a + off, b + off));
        match out.iter_mut().find(|t| t.0 == id) {
            Some((_, Some(r))) => r.extend(ranges),
            _ => out.push((id, Some(ranges.collect()))),
        }
    }
    if !out.is_empty() {
        found.clear();
    }
    let mut seen = std::collections::HashSet::new();
    for o in found {
        let linked = matches!(&o.kind, ObjKind::Text(t) if t.link_prev.is_some());
        let (id, off) = if linked { crate::dialogs::text::head_offset(&d.doc, o.id) } else { (o.id, 0) };
        if seen.insert(id) {
            out.push((id, letters.map(|(a, b)| vec![(a + off, b + off)])));
        }
    }
    let out = Rc::new(out);
    FOUND.with(|f| *f.borrow_mut() = (key, out.clone()));
    out
}

/// The formats of the characters of `part`, one for each run of them.
fn formats<'a>(t: &'a TextObj, part: &Option<Vec<(usize, usize)>>) -> Vec<&'a CharFormat> {
    match part {
        Some(ranges) => ranges.iter().flat_map(|&(a, b)| t.formats_in(a, b)).collect(),
        None => t.formats_in(0, t.char_count()),
    }
}

/// The character format the fields show: the selection's first, else that of new text.
pub fn format(app: &AnyVectorApp) -> CharFormat {
    let first = app.doc().and_then(|d| {
        let targets = targets(app);
        let (id, part) = targets.first()?;
        match &d.doc.find(*id)?.kind {
            ObjKind::Text(t) => formats(t, part).first().map(|f| (*f).clone()),
            _ => None,
        }
    });
    first.unwrap_or_else(|| app.ts.text_format.clone())
}

/// What all the characters have in common, else that of new text; None when they differ.
fn common<T: PartialEq>(app: &AnyVectorApp, get: impl Fn(&CharFormat) -> T) -> Option<T> {
    let targets = targets(app);
    let Some(d) = app.doc().filter(|_| !targets.is_empty()) else { return Some(get(&app.ts.text_format)) };
    let ids: Vec<ObjId> = targets.iter().map(|t| t.0).collect();
    let mut found = None;
    for (o, (_, part)) in d.doc.find_all(&ids).into_iter().zip(targets.iter()) {
        let ObjKind::Text(t) = &o.kind else { continue };
        for f in formats(t, part) {
            let v = get(f);
            if *found.get_or_insert_with(|| get(f)) != v {
                return None;
            }
        }
    }
    found
}

/// The font the lists show: that of all the characters, or nothing when they have several.
pub fn font(app: &AnyVectorApp) -> String {
    common(app, |f| f.font.clone()).unwrap_or_default()
}

/// Change the characters of `targets` in `doc`: the document, or the copy of it that shows the
/// font pointed at in a list (`tools::font_preview`).
pub fn change(doc: &mut Document, targets: &Targets, f: &dyn Fn(&mut CharFormat)) {
    each(doc, targets, &mut |t, part| match part {
        Some(ranges) => ranges.iter().for_each(|&(a, b)| t.apply_format(a, b, f)),
        // also the format of a text with no characters yet
        None => t.apply_format(0, t.char_count().max(1), f),
    });
}

fn each(doc: &mut Document, targets: &Targets, f: &mut dyn FnMut(&mut TextObj, &Option<Vec<(usize, usize)>>)) {
    let parts: HashMap<ObjId, &Option<Vec<(usize, usize)>>> = targets.iter().map(|(id, part)| (*id, part)).collect();
    for o in doc.pages.iter_mut().flat_map(|p| &mut p.layers).flat_map(|l| &mut l.objects) {
        o.walk_mut(&mut |x| {
            if let (Some(part), ObjKind::Text(t)) = (parts.get(&x.id), &mut x.kind) {
                f(t, part);
            }
        });
    }
}

/// Change the character format of the selected texts (the selected characters while editing) as
/// one undo step, or the format of new text when no text is selected.
pub fn apply(app: &mut AnyVectorApp, label: &str, f: &dyn Fn(&mut CharFormat)) {
    let targets = targets(app);
    if targets.is_empty() {
        f(&mut app.ts.text_format);
        return;
    }
    // a slider being dragged: the whole drag is one undo step (see `edit_sel`)
    let live = app.ts.live_slider.take();
    let Some(d) = app.doc_mut() else { return };
    match live {
        Some(key) => d.modify_live(key, label, |doc, _| change(doc, &targets, f)),
        None => d.modify(label, |doc, _| change(doc, &targets, f)),
    }
}

/// The paragraph alignment of the selected text, else of new text.
pub fn align(app: &AnyVectorApp) -> TextAlign {
    let first = app.doc().and_then(|d| match &d.doc.find(targets(app).first()?.0)?.kind {
        ObjKind::Text(t) => Some(t.align),
        _ => None,
    });
    first.unwrap_or(app.ts.text_align)
}

pub fn set_align(app: &mut AnyVectorApp, a: TextAlign) {
    let targets = targets(app);
    if targets.is_empty() {
        app.ts.text_align = a;
    } else if let Some(d) = app.doc_mut() {
        d.modify("Alignment", |doc, _| {
            each(doc, &targets, &mut |t, _| {
                t.align = a;
                t.clear_paragraph_styles();
            });
        });
    }
}

/// The font list.
pub fn font_list(app: &mut AnyVectorApp, ui: &mut Ui, lead: fields::Lead, w: f32, tip: &str) {
    let lw = lead.width(ui);
    if lw > 0.0 {
        let (r, _) = ui.allocate_exact_size(egui::vec2(lw, fields::ROW), egui::Sense::hover());
        lead.paint(app, ui, r.left_center(), true);
    }
    // the Text toolbar shows the same list beside the property bar's: each has its own box
    let id = egui::Id::unique("propbar_font");
    let id = if ui.layer_id() == egui::LayerId::background() { id } else { id.with(ui.layer_id()) };
    font_box(app, ui, id, w, tip);
}

/// The font list `id` of the property bar or the Text docker: the text shows in the font pointed
/// at, and gets the one chosen.
pub fn font_box(app: &mut AnyVectorApp, ui: &mut Ui, id: egui::Id, w: f32, tip: &str) {
    let shown = font(app);
    let recent = app.ts.recent_fonts.clone();
    let picked = crate::fontlist::show(ui, id, &shown, &recent, w, true, tip);
    crate::tools::font_preview::point(app, ui.ctx(), id, picked.pointed);
    if let Some(f) = picked.chosen {
        app.ts.recent_fonts.retain(|x| *x != f);
        app.ts.recent_fonts.insert(0, f.clone());
        app.ts.recent_fonts.truncate(app.settings.recent_fonts);
        if f != shown {
            apply(app, "Font", &move |c: &mut CharFormat| c.font = f.clone());
        }
    }
}

/// The font size: a value the user can type, and the list of common sizes, both in the text
/// unit (Options ▸ Text ▸ Default text units, #109); a size typed with its own unit ("12 pt",
/// `0.25"`) is converted. Sizes are kept in points. Empty when the characters have several.
pub fn font_size(app: &mut AnyVectorApp, ui: &mut Ui, lead: fields::Lead, tip: &str) {
    let size = common(app, |f| f.size);
    let (u, dpi) = crate::lengths::text_unit(app);
    let id = ui.make_persistent_id("font_size");
    let list: Vec<(String, f64)> = crate::lengths::FONT_SIZES.iter().map(|s| (crate::lengths::size_text(*s, u, dpi), *s)).collect();
    let typed = fields::edit_list(app, ui, id, lead, size, fields::Fmt::Size(u, dpi), 84.0, true, tip, &list);
    if let Some(s) = typed.map(|v| v.clamp(0.5, 3000.0)).filter(|s| size.is_none_or(|size| (s - size).abs() > 1e-9)) {
        apply(app, "Font Size", &move |c: &mut CharFormat| c.resize(s));
    }
}

/// Horizontal and Vertical Character Offset, in % of the font size as CorelDRAW has them, and
/// Character Angle (the Kerning text bar, #187).
pub fn character_place(app: &mut AnyVectorApp, ui: &mut Ui, id: egui::Id, key: &str, lead: fields::Lead, tip: &str) {
    let f = format(app);
    let on = !targets(app).is_empty();
    let share = |v: f64| if f.size > 0.0 { 100.0 * v / f.size } else { 0.0 };
    let (v, fmt) = match key {
        "6c424d40" => (share(f.char_shift), fields::Fmt::Num(0, " %")),
        "12c95c15" => (share(f.baseline_shift), fields::Fmt::Num(0, " %")),
        _ => (f.char_angle, fields::Fmt::Num(1, " °")),
    };
    let Some(v) = fields::spin(app, ui, id, lead, on.then_some(v), fmt, 62.0, "", on, tip).map(|v| v.clamp(-1000.0, 1000.0)) else { return };
    match key {
        "6c424d40" => apply(app, "Horizontal Character Offset", &move |c| c.char_shift = c.size * v / 100.0),
        "12c95c15" => apply(app, "Vertical Character Offset", &move |c| c.baseline_shift = c.size * v / 100.0),
        _ => apply(app, "Character Angle", &move |c| c.char_angle = v.clamp(-360.0, 360.0)),
    }
}

/// How far up Superscript and Subscript shift the characters, as a share of their size.
pub const SUPERSCRIPT: f64 = 0.33;
pub const SUBSCRIPT: f64 = -0.2;

/// Whether the characters are shifted up by `share` of their size.
pub fn shifted_up(f: &CharFormat, share: f64) -> bool {
    (f.baseline_shift - f.size * share).abs() < 1e-6
}

/// Variable Fonts: a slider for each design axis of the font (off for fonts without axes).
pub fn variable_axes(app: &mut AnyVectorApp, ui: &mut Ui, it: &crate::ui::Item) {
    let f = format(app);
    let axes = vector_core::text::fonts().lock().variation_axes(&f.font, f.bold, f.italic);
    let tip = if it.tip.is_empty() { crate::ui::plain(it.text) } else { it.tip.to_string() };
    let lead = if it.icon.is_empty() { fields::Lead::None } else { fields::Lead::Icon(it.icon) };
    let on = app.has_doc() && !axes.is_empty();
    let mut out: Option<Vec<(String, f32)>> = None;
    fields::panel(app, ui, lead, "", 16.0, on, &tip, |_, ui| {
        let mut vals = f.variations.clone();
        let mut ch = false;
        for (tag, name, lo, def, hi) in &axes {
            let mut v = vals.iter().find(|(t, _)| t == tag).map(|x| x.1).unwrap_or(*def);
            ui.label(name);
            if ui.add(egui::Slider::new(&mut v, *lo..=*hi)).changed() {
                match vals.iter_mut().find(|(t, _)| t == tag) {
                    Some(x) => x.1 = v,
                    None => vals.push((tag.clone(), v)),
                }
                ch = true;
            }
        }
        ui.separator();
        if ui.button("Reset").clicked() {
            vals.clear();
            ch = true;
        }
        if ch {
            out = Some(vals);
        }
    });
    if let Some(v) = out {
        apply(app, "Variable Fonts", &move |c| c.variations = v.clone());
    }
}
