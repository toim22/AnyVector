//! Object Styles docker: Styles, Style Sets and Default Object Properties, the style editor, and
//! the Object ▸ Object Styles commands.

use super::{drop_mark, icon_button_resp, no_doc};
use crate::app::AnyVectorApp;
use crate::icons::Tone;
use crate::menus::{item, separator};
use crate::propbar::edit_sel;
use crate::theme;
use egui::{pos2, vec2, Color32, Rect, Sense, Stroke, Ui};
use vector_core::document::ObjectStyle;
use vector_core::text::{CharFormat, FrameProps, ParaProps, TextAlign, TextStyleProps};
use vector_core::{Fill, ObjKind, Style, Transparency};

/// Selected row (the active docker tab blue).
fn sel_fill() -> Color32 {
    crate::theme::TAB_ACTIVE()
}
const GREEN: Color32 = Color32::from_rgb(0x36, 0xb2, 0x4a);

/// The kinds of styles: a style set holds the outline, the fill and the transparency.
pub const KINDS: [&str; 7] = ["Style Set", "Outline", "Fill", "Transparency", "Character", "Paragraph", "Frame"];
/// The object types of Default Object Properties.
pub const DEFAULTS: [&str; 6] = ["Artistic Media", "Artistic Text", "Callout", "Dimension", "Graphic", "Paragraph Text"];

#[derive(Clone, Copy, PartialEq, Default)]
pub enum OsSel {
    #[default]
    None,
    Styles,
    Sets,
    Defaults,
    /// A style or style set (index in the document's styles).
    Style(usize),
    Default(usize),
}

/// What the Object Styles docker keeps between frames.
pub struct OsUi {
    pub sel: OsSel,
    /// Styles, Style Sets and Default Object Properties unfolded.
    pub open: [bool; 3],
    /// The height of the list (dragged at the grip under it).
    pub list_h: f32,
    pub rename: Option<(usize, String)>,
    /// The editor sections unfolded: Outline, Fill, Transparency.
    pub sections: [bool; 3],
    /// The search box over the list: only the styles whose names hold it are listed.
    pub filter: String,
}

impl Default for OsUi {
    fn default() -> Self {
        OsUi { sel: OsSel::None, open: [true, true, false], list_h: 72.0, rename: None, sections: [true; 3], filter: String::new() }
    }
}

fn kind_icon(kind: u8) -> &'static str {
    match kind {
        1 => "outline_icon",
        2 => "fill_icon",
        3 => "transparency",
        _ => "os_style",
    }
}

/// A style or style set made from an object's properties.
pub fn style_from(name: String, kind: u8, s: &Style) -> ObjectStyle {
    ObjectStyle { name, style: s.clone(), kind, text: None }
}

/// A Character (4), Paragraph (5) or Frame (6) style.
fn text_style(name: String, kind: u8, p: TextStyleProps) -> ObjectStyle {
    ObjectStyle { name, style: Style::default(), kind, text: Some(p) }
}

/// The first selected text object.
fn first_text(app: &AnyVectorApp) -> Option<vector_core::text::TextObj> {
    let d = app.doc()?;
    d.selection.iter().find_map(|id| match &d.doc.find(*id)?.kind {
        ObjKind::Text(t) => Some(t.clone()),
        _ => None,
    })
}

/// Run `f` on every object of the pages (and their children).
fn for_all(doc: &mut vector_core::Document, f: &mut dyn FnMut(&mut vector_core::Object)) {
    for p in doc.pages.iter_mut() {
        for l in p.layers.iter_mut() {
            for o in l.objects.iter_mut() {
                o.walk_mut(f);
            }
        }
    }
    for s in doc.symbols.iter_mut() {
        for o in s.objects.iter_mut() {
            o.walk_mut(f);
        }
    }
    for t in doc.pattern_tiles.values_mut() {
        for o in t.objects.iter_mut() {
            o.walk_mut(f);
        }
    }
}

/// The character format a new or updated Character style takes: the selected characters' while editing,
/// else the first selected text's, else the format of new text.
fn char_source(app: &AnyVectorApp) -> CharFormat {
    let range = app.doc().and_then(|d| d.text_edit.as_ref()).is_some_and(|te| te.caret != te.anchor);
    match first_text(app) {
        Some(t) if !range => t.format,
        _ => crate::propbar::text::format(app),
    }
}

/// The objects linked to style `s` follow its settings; `old` are the settings the style had, so that
/// what was formatted on a text itself stays.
fn push_style(doc: &mut vector_core::Document, s: &ObjectStyle, old: Option<&TextStyleProps>) {
    for_all(doc, &mut |x| {
        if s.kind < 4 {
            if x.object_style.as_deref() == Some(s.name.as_str()) {
                apply_style(&mut x.style, s);
            }
        } else if let (ObjKind::Text(t), Some(p)) = (&mut x.kind, &s.text) {
            if t.style_link(s.kind).as_deref() == Some(s.name.as_str()) {
                match old {
                    Some(o) => t.restyle(o, p),
                    None => t.apply_text_style(p),
                }
            }
        }
    });
}

/// A style was renamed (`new` is Some) or deleted: the links to it follow.
fn relink(doc: &mut vector_core::Document, old: &str, new: Option<&str>) {
    let to = |l: &mut Option<String>| {
        if l.as_deref() == Some(old) {
            *l = new.map(str::to_string);
        }
    };
    for_all(doc, &mut |x| {
        to(&mut x.object_style);
        if let ObjKind::Text(t) = &mut x.kind {
            to(&mut t.char_style);
            to(&mut t.para_style);
            to(&mut t.frame_style);
        }
    });
}

/// Apply a style to an object's style: a style set applies all its properties, a style its own.
pub fn apply_style(to: &mut Style, s: &ObjectStyle) {
    match s.kind {
        1 => to.outline = s.style.outline.clone(),
        2 => to.fill = s.style.fill.clone(),
        3 => to.transparency = s.style.transparency.clone(),
        0 => {
            to.outline = s.style.outline.clone();
            to.fill = s.style.fill.clone();
            to.transparency = s.style.transparency.clone();
        }
        // the text styles hold no outline, fill or transparency
        _ => {}
    }
}

fn unique_name(doc: &vector_core::Document, base: &str) -> String {
    (1..).map(|i| format!("{base} {i}")).find(|n| !doc.object_styles.iter().any(|s| &s.name == n)).unwrap_or_default()
}

/// New Style (Outline / Fill / Transparency) or New Style Set: from the selection when there is
/// one, else from the default properties of graphics.
pub fn new_style(app: &mut AnyVectorApp, kind: u8) -> Option<usize> {
    let base = app.doc().and_then(|d| d.selection.first().and_then(|id| d.doc.find(*id)).map(|o| o.style.clone())).unwrap_or_else(|| app.ts.new_style());
    // a text style takes the settings of the selected text (the selected characters while editing)
    let text = (kind >= 4).then(|| match (kind, first_text(app)) {
        (4, _) => TextStyleProps::Char(char_source(app)),
        (_, Some(t)) => t.text_style_of(kind),
        (5, None) => TextStyleProps::Para(ParaProps::default()),
        _ => TextStyleProps::Frame(FrameProps::default()),
    });
    let d = app.doc_mut()?;
    let name = unique_name(&d.doc, KINDS[kind as usize]);
    let i = d.modify(if kind == 0 { "New Style Set" } else { "New Style" }, |doc, _| {
        doc.object_styles.push(match text {
            Some(p) => text_style(name, kind, p),
            None => style_from(name, kind, &base),
        });
        doc.object_styles.len() - 1
    });
    app.dockers.ui.os.sel = OsSel::Style(i);
    app.dockers.ui.os.open[if kind == 0 { 1 } else { 0 }] = true;
    Some(i)
}

/// Apply a style to the selection; the objects keep a link to it.
pub fn apply_to_selection(app: &mut AnyVectorApp, i: usize) {
    let Some(s) = app.doc().and_then(|d| d.doc.object_styles.get(i).cloned()) else { return };
    if s.kind >= 4 {
        let Some(p) = s.text.clone() else { return };
        // a character style on the selected characters while editing; else on the whole text
        let range = app.doc().and_then(|d| d.text_edit.as_ref()).is_some_and(|te| te.caret != te.anchor) && first_text(app).is_some();
        if let (4, true, TextStyleProps::Char(f)) = (s.kind, range, &p) {
            let f = f.clone();
            crate::propbar::text::apply(app, "Apply Style", &move |c: &mut CharFormat| *c = f.clone());
            return;
        }
        edit_sel(app, "Apply Style", |o| {
            o.walk_mut(&mut |x| {
                if let ObjKind::Text(t) = &mut x.kind {
                    t.apply_text_style(&p);
                    *t.style_link(s.kind) = Some(s.name.clone());
                }
            });
        });
        return;
    }
    edit_sel(app, "Apply Style", |o| {
        apply_style(&mut o.style, &s);
        o.object_style = Some(s.name.clone());
    });
}

/// The styles the first selected object is linked to: its object style, then a text's character,
/// paragraph and frame styles.
pub fn linked_styles(app: &AnyVectorApp) -> Vec<usize> {
    let Some(d) = app.doc() else { return vec![] };
    let Some(o) = d.selection.first().and_then(|id| d.doc.find(*id)) else { return vec![] };
    let mut names: Vec<(&String, bool)> = o.object_style.iter().map(|n| (n, false)).collect();
    if let ObjKind::Text(t) = &o.kind {
        names.extend([&t.char_style, &t.para_style, &t.frame_style].into_iter().flatten().map(|n| (n, true)));
    }
    // an object style names a style of kind 0-3, a text link one of kind 4-6
    names.into_iter().filter_map(|(n, text)| d.doc.object_styles.iter().position(|s| &s.name == n && (s.kind >= 4) == text)).collect()
}

/// The first style the selected object is linked to.
pub fn linked_style(app: &AnyVectorApp) -> Option<usize> {
    linked_styles(app).first().copied()
}

/// Object ▸ Object Styles ▸ Apply to Style: the style takes the first selected object's
/// properties.
pub fn apply_to_style(app: &mut AnyVectorApp) {
    let linked = linked_styles(app);
    if linked.is_empty() {
        return;
    }
    let chars = char_source(app);
    let text = first_text(app).filter(|_| app.doc().is_some_and(|d| d.selection.first().is_some_and(|id| matches!(d.doc.find(*id).map(|o| &o.kind), Some(ObjKind::Text(_))))));
    let Some(d) = app.doc_mut() else { return };
    let Some(src) = d.selection.first().and_then(|id| d.doc.find(*id)).map(|o| o.style.clone()) else { return };
    d.modify("Apply to Style", |doc, _| {
        for i in linked {
            let s = &mut doc.object_styles[i];
            let old = s.text.clone();
            match (s.kind, &text) {
                (4, _) => s.text = Some(TextStyleProps::Char(chars.clone())),
                (5 | 6, Some(t)) => s.text = Some(t.text_style_of(s.kind)),
                (5 | 6, None) => {}
                _ => {
                    let mut st = s.style.clone();
                    apply_style(&mut st, &style_from(String::new(), s.kind, &src));
                    s.style = st;
                }
            }
            // the other objects linked to the style follow
            let s = s.clone();
            push_style(doc, &s, old.as_ref());
        }
    });
}

/// Object ▸ Object Styles ▸ Revert to Style.
pub fn revert_to_style(app: &mut AnyVectorApp) {
    let styles: Vec<ObjectStyle> = linked_styles(app).into_iter().filter_map(|i| app.doc().map(|d| d.doc.object_styles[i].clone())).collect();
    edit_sel(app, "Revert to Style", |o| {
        for s in &styles {
            match (&mut o.kind, &s.text) {
                (ObjKind::Text(t), Some(p)) => {
                    if t.style_link(s.kind).as_deref() == Some(s.name.as_str()) {
                        t.apply_text_style(p);
                    }
                }
                _ => {
                    if o.object_style.as_deref() == Some(s.name.as_str()) {
                        apply_style(&mut o.style, s);
                    }
                }
            }
        }
    });
}

/// Object ▸ Object Styles ▸ Break Link to Style.
pub fn break_link(app: &mut AnyVectorApp) {
    edit_sel(app, "Break Link to Style", |o| {
        o.object_style = None;
        if let ObjKind::Text(t) = &mut o.kind {
            (t.char_style, t.para_style, t.frame_style) = (None, None, None);
        }
    });
}

pub fn object_styles(app: &mut AnyVectorApp, ui: &mut Ui) {
    if !app.has_doc() {
        return no_doc(ui);
    }
    let mut st = std::mem::take(&mut app.dockers.ui.os);
    body(app, ui, &mut st);
    app.dockers.ui.os = st;
}

fn body(app: &mut AnyVectorApp, ui: &mut Ui, st: &mut OsUi) {
    let Some(d) = app.doc() else { return };
    let styles: Vec<(usize, String, u8)> = d.doc.object_styles.iter().enumerate().map(|(i, s)| (i, s.name.clone(), s.kind)).collect();
    if let OsSel::Style(i) = st.sel {
        if i >= styles.len() {
            st.sel = OsSel::None;
        }
    }
    let has_sel = !d.selection.is_empty();
    // the search box, then the list: Styles, Style Sets and Default Object Properties
    let search = ui.add(egui::TextEdit::singleline(&mut st.filter).hint_text("Search").desired_width(f32::INFINITY));
    if search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        st.filter.clear();
    }
    let q = st.filter.trim().to_lowercase();
    let list_h = st.list_h;
    let mut acts: Vec<(OsSel, u8)> = vec![];
    egui::ScrollArea::vertical().id_salt("os_list").max_height(list_h).min_scrolled_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (root, title, k) in [(OsSel::Styles, "Styles", 0usize), (OsSel::Sets, "Style Sets", 1), (OsSel::Defaults, "Default Object Properties", 2)] {
            let kids: Vec<(OsSel, String, &'static str)> = match k {
                0 => styles.iter().filter(|s| s.2 != 0).map(|s| (OsSel::Style(s.0), s.1.clone(), kind_icon(s.2))).collect(),
                1 => styles.iter().filter(|s| s.2 == 0).map(|s| (OsSel::Style(s.0), s.1.clone(), "os_style")).collect(),
                _ => DEFAULTS.iter().enumerate().map(|(i, n)| (OsSel::Default(i), n.to_string(), "os_style")).collect(),
            };
            let kids: Vec<_> = kids.into_iter().filter(|kid| q.is_empty() || kid.1.to_lowercase().contains(&q) || crate::i18n::t(&kid.1).to_lowercase().contains(&q)).collect();
            if !q.is_empty() && kids.is_empty() {
                continue;
            }
            let fold = (!kids.is_empty()).then_some(st.open[k]);
            let right = if k == 2 { "os_revert" } else { "" };
            if let Some(a) = row(app, ui, st, root, 0, fold, "os_styles", title, true, right) {
                acts.push((root, a));
            }
            // a search shows what it finds, folded or not
            if st.open[k] || !q.is_empty() {
                for (sel, name, icon) in kids {
                    if let Some(a) = row(app, ui, st, sel, 1, None, icon, &name, false, "") {
                        acts.push((sel, a));
                    }
                }
            }
        }
    });
    // the grip that sizes the list
    let (gr, gresp) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::drag());
    let gresp = gresp.on_hover_cursor(egui::CursorIcon::ResizeVertical);
    for k in -1..=1 {
        ui.painter().circle_filled(pos2(gr.center().x + k as f32 * 4.0, gr.center().y - 2.0), 1.1, theme::TEXT());
    }
    if gresp.dragged() {
        st.list_h = (st.list_h + gresp.drag_delta().y).clamp(48.0, 600.0);
    }
    for (sel, a) in acts {
        match a {
            // a click on the row
            0 => {
                st.sel = sel;
                st.rename = None;
            }
            // the fold arrow
            1 => {
                let k = match sel {
                    OsSel::Styles => 0,
                    OsSel::Sets => 1,
                    _ => 2,
                };
                st.open[k] = !st.open[k];
            }
            // the button at the right: New Style Set; Revert All to New Document Default
            2 => match sel {
                OsSel::Sets => {
                    new_style(app, 0);
                }
                OsSel::Defaults => revert_defaults(app),
                _ => {}
            },
            _ => {}
        }
    }
    // import, export or save defaults; From Selection; Apply to Selection
    let selected_style = match st.sel {
        OsSel::Style(i) => Some(i),
        _ => None,
    };
    ui.horizontal(|ui| {
        let io = icon_button_resp(app, ui, "os_io", "Import, export, or save defaults", true);
        drop_mark(ui, io.rect);
        egui::Popup::menu(&io).show(|ui| {
            crate::menus::menu_style(ui);
            if item(app, ui, "&Import Style Sheet...", true, false) {
                import_styles(app);
            }
            if item(app, ui, "&Export Style Sheet...", true, false) {
                export_styles(app);
            }
            separator(ui);
            if item(app, ui, "&Set as New Document Defaults...", true, false) {
                if let Some(d) = app.doc() {
                    app.settings.default_object_styles = d.doc.object_styles.clone();
                    app.flash("The styles are the defaults of new documents.");
                }
            }
        });
        let w = (ui.available_width() - 8.0) / 2.0;
        if ui.add_enabled(has_sel, egui::Button::new("From Selection").min_size(vec2(w, 24.0))).clicked() {
            let kind = match st.sel {
                OsSel::Styles => 2,
                OsSel::Style(i) => styles.get(i).map(|s| s.2).unwrap_or(0),
                _ => 0,
            };
            new_style(app, kind);
            st.sel = app.dockers.ui.os.sel;
            st.open[if kind == 0 { 1 } else { 0 }] = true;
        }
        if ui.add_enabled(has_sel && selected_style.is_some(), egui::Button::new("Apply to Selection").min_size(vec2(w, 24.0))).clicked() {
            if let Some(i) = selected_style {
                apply_to_selection(app, i);
            }
        }
    });
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, theme::SEP()));
    // the editor of the selected style or default properties
    match st.sel {
        OsSel::Style(i) => {
            let Some(s) = app.doc().and_then(|d| d.doc.object_styles.get(i).cloned()) else { return };
            if s.kind >= 4 {
                let old = s.text.clone();
                let mut p = old.clone().unwrap_or(match s.kind {
                    4 => TextStyleProps::Char(CharFormat::default()),
                    5 => TextStyleProps::Para(ParaProps::default()),
                    _ => TextStyleProps::Frame(FrameProps::default()),
                });
                if ui.push_id(("os_text", i), |ui| text_editor(app, ui, &mut p, i)).inner {
                    if let Some(d) = app.doc_mut() {
                        d.modify("Edit Style", |doc, _| {
                            doc.object_styles[i].text = Some(p);
                            let s = doc.object_styles[i].clone();
                            push_style(doc, &s, old.as_ref());
                        });
                    }
                }
                return;
            }
            let mut style = s.style.clone();
            let parts: Vec<usize> = match s.kind {
                1 => vec![0],
                2 => vec![1],
                3 => vec![2],
                _ => vec![0, 1, 2],
            };
            if editor(ui, st, &mut style, &parts, true, crate::lengths::outline_unit(app)) {
                if let Some(d) = app.doc_mut() {
                    d.modify("Edit Style", |doc, _| {
                        doc.object_styles[i].style = style;
                        let s = doc.object_styles[i].clone();
                        push_style(doc, &s, None);
                    });
                }
            }
        }
        OsSel::Default(k) => {
            // graphics take the defaults of new objects; text keeps its own
            let graphic = DEFAULTS[k] == "Graphic" || DEFAULTS[k] == "Artistic Media";
            let mut style = if graphic { app.ts.new_style() } else { Style::text_default() };
            if editor(ui, st, &mut style, &[0, 1, 2], graphic, crate::lengths::outline_unit(app)) && graphic {
                app.ts.new_fill = style.fill.main_color();
                app.set_default_outline(style.outline.clone());
            }
        }
        _ => {}
    }
}

/// A row of the list: (0 clicked, 1 fold arrow, 2 button at the right).
#[allow(clippy::too_many_arguments)]
fn row(app: &mut AnyVectorApp, ui: &mut Ui, st: &mut OsUi, sel: OsSel, depth: usize, fold: Option<bool>, icon: &str, name: &str, bold: bool, right: &str) -> Option<u8> {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let p = ui.painter().clone();
    if st.sel == sel {
        p.rect_filled(r, 0.0, sel_fill());
    } else if resp.hovered() {
        p.rect_filled(r, 0.0, theme::HOVER());
    }
    let cy = r.center().y;
    let x0 = r.left() + 8.0 + depth as f32 * 19.0;
    let mut out = None;
    if let Some(open) = fold {
        let c = pos2(x0, cy);
        let pts = if open { vec![c + vec2(-3.5, -1.5), c + vec2(0.0, 2.0), c + vec2(3.5, -1.5)] } else { vec![c + vec2(-1.5, -3.5), c + vec2(2.0, 0.0), c + vec2(-1.5, 3.5)] };
        p.add(egui::Shape::line(pts, Stroke::new(1.2, theme::TEXT())));
        if resp.clicked() && resp.interact_pointer_pos().is_some_and(|q| (q.x - x0).abs() < 7.0) {
            out = Some(1);
        }
    }
    if let Some(t) = app.icons.get(ui.ctx(), icon, 16.0, Tone::Normal) {
        p.image(t.id, Rect::from_center_size(pos2(x0 + 16.0, cy), vec2(16.0, 16.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    let x = x0 + 26.0;
    if let (OsSel::Style(i), Some((ri, text))) = (sel, st.rename.as_mut()) {
        if *ri == i {
            let te = ui.put(Rect::from_min_max(pos2(x - 2.0, cy - 10.0), pos2(r.right() - 30.0, cy + 10.0)), egui::TextEdit::singleline(text));
            if te.lost_focus() {
                let n = text.trim().to_string();
                st.rename = None;
                rename_style(app, i, n);
            } else {
                crate::widgets::keep_focus(&te);
            }
            return out;
        }
    }
    p.text(pos2(x, cy), egui::Align2::LEFT_CENTER, name, if bold { theme::bold(12.5) } else { theme::body(12.5) }, theme::TEXT());
    // the buttons at the right: New Style (a menu), New Style Set, Revert All
    let br = Rect::from_center_size(pos2(r.right() - 12.0, cy), vec2(18.0, 18.0));
    if matches!(sel, OsSel::Styles | OsSel::Sets) {
        p.rect_filled(br.shrink(2.0), 0.0, GREEN);
        p.hline((br.center().x - 4.5)..=(br.center().x + 4.5), br.center().y, Stroke::new(1.8, Color32::WHITE));
        p.vline(br.center().x, (br.center().y - 4.5)..=(br.center().y + 4.5), Stroke::new(1.8, Color32::WHITE));
        let tip = if sel == OsSel::Styles { "New Style" } else { "New Style Set" };
        let b = ui.interact(br, ui.scope_id().with(("os_new", depth, name)), Sense::click()).on_hover_text(tip);
        if sel == OsSel::Styles {
            egui::Popup::menu(&b).show(|ui| {
                crate::menus::menu_style(ui);
                for (k, text) in [(1u8, "&Outline"), (2, "&Fill"), (3, "&Transparency")] {
                    if item(app, ui, text, true, false) {
                        new_style(app, k);
                    }
                }
                for (k, text) in [(4u8, "&Character"), (5, "&Paragraph"), (6, "F&rame")] {
                    if item(app, ui, text, true, false) {
                        new_style(app, k);
                    }
                }
            });
        } else if b.clicked() {
            out = Some(2);
        }
    } else if !right.is_empty() {
        if let Some(t) = app.icons.get(ui.ctx(), right, 16.0, Tone::Normal) {
            p.image(t.id, Rect::from_center_size(br.center(), vec2(16.0, 16.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        if ui.interact(br, ui.scope_id().with(("os_right", name)), Sense::click()).on_hover_text("Revert All to New Document Default").clicked() {
            out = Some(2);
        }
    }
    if out.is_none() && resp.clicked() {
        out = Some(0);
    }
    if let OsSel::Style(i) = sel {
        if resp.double_clicked() {
            st.rename = Some((i, name.to_string()));
        }
        resp.context_menu(|ui| {
            crate::menus::menu_style(ui);
            let has_sel = app.has_selection();
            if item(app, ui, "&Apply Style", has_sel, false) {
                apply_to_selection(app, i);
            }
            separator(ui);
            if item(app, ui, "&Rename", true, false) {
                st.rename = Some((i, name.to_string()));
            }
            if item(app, ui, "D&uplicate", true, false) {
                duplicate_style(app, i);
            }
            if item(app, ui, "&Delete", true, false) {
                delete_style(app, i);
                st.sel = OsSel::None;
            }
            separator(ui);
            if item(app, ui, "&Select Objects Using Style", true, false) {
                select_using(app, i);
            }
        });
    }
    out
}

/// The editor of a style: its outline, fill and transparency (`parts` of 0, 1, 2).
fn editor(ui: &mut Ui, st: &mut OsUi, s: &mut Style, parts: &[usize], enabled: bool, (unit, dpi): (vector_core::Unit, f64)) -> bool {
    let mut changed = false;
    ui.add_enabled_ui(enabled, |ui| {
        for &k in parts {
            super::fold_header(ui, ["Outline", "Fill", "Transparency"][k], &mut st.sections[k]);
            if !st.sections[k] {
                continue;
            }
            match k {
                0 => {
                    ui.horizontal(|ui| {
                        changed |= super::color_pick_w(ui, "os_ol_color", &mut s.outline.color, true, true, 120.0);
                        changed |= crate::lengths::spin(ui, &mut s.outline.width, unit, dpi, 0.0..=1000.0, crate::lengths::width_step(unit, dpi), crate::lengths::width_decimals(unit), 90.0);
                    });
                }
                1 => {
                    let mut kind = if s.fill.is_none() { 0 } else { 1 };
                    ui.horizontal(|ui| {
                        if super::choice(ui, "os_fill_kind", &mut kind, &["No Fill", "Uniform Fill"], 120.0) {
                            s.fill = if kind == 0 { Fill::None } else { Fill::Solid(s.fill.main_color().unwrap_or(vector_core::Color::BLACK)) };
                            changed = true;
                        }
                        if kind == 1 {
                            let mut c = s.fill.main_color();
                            if super::color_pick_w(ui, "os_fill_color", &mut c, false, true, 90.0) {
                                s.fill = c.map(Fill::Solid).unwrap_or(Fill::None);
                                changed = true;
                            }
                        }
                    });
                }
                _ => {
                    let mut amount = match s.transparency {
                        Transparency::Uniform(v) => Some(v),
                        Transparency::None => None,
                        _ => Some(50.0),
                    };
                    let mut kind = amount.is_some() as usize;
                    ui.horizontal(|ui| {
                        if super::choice(ui, "os_tr_kind", &mut kind, &["No Transparency", "Uniform Transparency"], 160.0) {
                            amount = (kind == 1).then_some(50.0);
                            changed = true;
                        }
                        if let Some(v) = amount.as_mut() {
                            changed |= super::spin(ui, v, 0.0..=100.0, 1.0, 0, " %", 70.0);
                        }
                    });
                    if changed {
                        s.transparency = amount.map(Transparency::Uniform).unwrap_or(Transparency::None);
                    }
                }
            }
        }
    });
    changed
}

/// The editor of a Character, Paragraph or Frame style: the settings Corel lists for each.
fn text_editor(app: &mut AnyVectorApp, ui: &mut Ui, p: &mut TextStyleProps, i: usize) -> bool {
    use super::fxpage::check;
    let mut ch = false;
    let label = |ui: &mut Ui, t: &str| {
        ui.add_sized(vec2(92.0, 22.0), egui::Label::new(egui::RichText::new(t).size(12.5).color(theme::TEXT())).halign(egui::Align::LEFT));
    };
    match p {
        TextStyleProps::Char(f) => {
            ui.horizontal(|ui| {
                label(ui, "Font");
                let families: Vec<String> = vector_core::text::fonts().lock().families().to_vec();
                if let Some(n) = crate::propbar::fields::search_combo(app, ui, egui::Id::new(("os_font", i)), crate::propbar::fields::Lead::None, &f.font, 170.0, "Typeface", &families, &[]) {
                    f.font = n;
                    ch = true;
                }
            });
            ui.horizontal(|ui| {
                label(ui, "Size");
                ch |= super::spin(ui, &mut f.size, 0.5..=3000.0, 1.0, 1, " pt", 90.0);
            });
            ui.horizontal(|ui| {
                ch |= check(ui, &mut f.bold, "Bold");
                ch |= check(ui, &mut f.italic, "Italic");
                ch |= check(ui, &mut f.underline, "Underline");
            });
            ui.horizontal(|ui| {
                ch |= check(ui, &mut f.strike, "Strikethrough");
                ch |= check(ui, &mut f.overline, "Overline");
                ch |= check(ui, &mut f.caps, "All caps");
            });
            ui.horizontal(|ui| {
                label(ui, "Color");
                ch |= super::color_pick_w(ui, &format!("os_tx_color{i}"), &mut f.color, true, true, 120.0);
            });
            ui.horizontal(|ui| {
                label(ui, "Char. spacing");
                ch |= super::spin(ui, &mut f.tracking, -100.0..=1000.0, 1.0, 0, " %", 90.0);
            });
            ui.horizontal(|ui| {
                label(ui, "Baseline shift");
                ch |= super::spin(ui, &mut f.baseline_shift, -3000.0..=3000.0, 0.5, 1, " pt", 90.0);
            });
        }
        TextStyleProps::Para(s) => {
            ui.horizontal(|ui| {
                label(ui, "Alignment");
                let names = ["Left", "Center", "Right", "Full justify", "Force justify"];
                let all = [TextAlign::Left, TextAlign::Center, TextAlign::Right, TextAlign::Justify, TextAlign::ForceJustify];
                let mut k = all.iter().position(|a| *a == s.align).unwrap_or(0);
                if super::choice(ui, &format!("os_para_align{i}"), &mut k, &names, 120.0) {
                    s.align = all[k];
                    ch = true;
                }
            });
            for (t, v, lo, hi, suf) in [("Line spacing", &mut s.line_spacing, 0.0, 1000.0, " %"), ("Space after", &mut s.para_spacing, 0.0, 1000.0, " %"), ("Word spacing", &mut s.word_spacing, 0.0, 1000.0, " %"), ("First line", &mut s.first_indent, -3000.0, 3000.0, " pt"), ("Left indent", &mut s.left_indent, -3000.0, 3000.0, " pt"), ("Right indent", &mut s.right_indent, -3000.0, 3000.0, " pt")] {
                ui.horizontal(|ui| {
                    label(ui, t);
                    ch |= super::spin(ui, v, lo..=hi, 1.0, 1, suf, 90.0);
                });
            }
            ch |= check(ui, &mut s.hyphenate, "Use hyphenation");
        }
        TextStyleProps::Frame(s) => {
            ui.horizontal(|ui| {
                label(ui, "Columns");
                let mut n = s.columns.max(1);
                if super::spin(ui, &mut n, 1..=50, 1.0, 0, "", 90.0) {
                    s.columns = n;
                    ch = true;
                }
            });
            ui.horizontal(|ui| {
                label(ui, "Gutter");
                ch |= super::spin(ui, &mut s.column_gap, 0.0..=1000.0, 1.0, 1, " pt", 90.0);
            });
            ch |= check(ui, &mut s.vertical, "Vertical text");
            ch |= check(ui, &mut s.align_grid, "Align to baseline grid");
        }
    }
    ch
}

fn rename_style(app: &mut AnyVectorApp, i: usize, n: String) {
    let Some(d) = app.doc_mut() else { return };
    if n.is_empty() || d.doc.object_styles.iter().any(|s| s.name == n) {
        return;
    }
    d.modify("Rename Style", |doc, _| {
        let old = std::mem::replace(&mut doc.object_styles[i].name, n.clone());
        relink(doc, &old, Some(&n));
    });
}

fn duplicate_style(app: &mut AnyVectorApp, i: usize) {
    let Some(d) = app.doc_mut() else { return };
    d.modify("Duplicate Style", |doc, _| {
        let mut s = doc.object_styles[i].clone();
        s.name = (1..).map(|k| format!("{} ({k})", s.name)).find(|n| !doc.object_styles.iter().any(|x| &x.name == n)).unwrap_or_default();
        doc.object_styles.insert(i + 1, s);
    });
}

fn delete_style(app: &mut AnyVectorApp, i: usize) {
    let Some(d) = app.doc_mut() else { return };
    d.modify("Delete Style", |doc, _| {
        let s = doc.object_styles.remove(i);
        relink(doc, &s.name, None);
    });
}

fn select_using(app: &mut AnyVectorApp, i: usize) {
    let Some(d) = app.doc_mut() else { return };
    let name = d.doc.object_styles[i].name.clone();
    let page = d.page;
    let ids: Vec<_> = d.doc.layers_on_page(page).into_iter().flat_map(|(_, _, l)| l.objects.iter()).filter(|o| o.object_style.as_deref() == Some(name.as_str()) || matches!(&o.kind, ObjKind::Text(t) if [&t.char_style, &t.para_style, &t.frame_style].into_iter().any(|l| l.as_deref() == Some(name.as_str())))).map(|o| o.id).collect();
    d.selection = ids;
}

/// Revert All to New Document Default: the defaults of new graphics.
fn revert_defaults(app: &mut AnyVectorApp) {
    app.ts.new_fill = None;
    app.set_default_outline(vector_core::style::Outline::default());
}

/// The style sheet file: the document's object styles, color styles and color harmonies as JSON
/// (a plain list of object styles is read too).
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct StyleSheet {
    #[serde(default)]
    object_styles: Vec<ObjectStyle>,
    #[serde(default)]
    color_styles: Vec<vector_core::NamedColor>,
    #[serde(default)]
    color_harmonies: Vec<vector_core::document::ColorHarmony>,
}

pub(crate) fn import_styles(app: &mut AnyVectorApp) {
    let Some(p) = rfd::FileDialog::new().set_title("Import Style Sheet").add_filter("AnyVector Style Sheet (*.vstyles)", &vector_io::paths::dialog_extensions(&["vstyles"])).pick_file() else { return };
    let text = std::fs::read_to_string(&p).unwrap_or_default();
    let sheet: Option<StyleSheet> = serde_json::from_str(&text).ok().or_else(|| serde_json::from_str::<Vec<ObjectStyle>>(&text).ok().map(|object_styles| StyleSheet { object_styles, ..Default::default() }));
    let Some(sheet) = sheet else {
        app.flash("The style sheet could not be read.");
        return;
    };
    let Some(d) = app.doc_mut() else { return };
    d.modify("Import Style Sheet", |doc, _| {
        for s in sheet.object_styles {
            doc.object_styles.retain(|x| x.name != s.name);
            doc.object_styles.push(s);
        }
        for s in sheet.color_styles {
            doc.color_styles.retain(|x| x.name != s.name);
            doc.color_styles.push(s);
        }
        for h in sheet.color_harmonies {
            doc.color_harmonies.retain(|x| x.name != h.name);
            doc.color_harmonies.push(h);
        }
    });
}

pub(crate) fn export_styles(app: &mut AnyVectorApp) {
    let Some(d) = app.doc() else { return };
    let sheet = StyleSheet { object_styles: d.doc.object_styles.clone(), color_styles: d.doc.color_styles.clone(), color_harmonies: d.doc.color_harmonies.clone() };
    let json = serde_json::to_string_pretty(&sheet).unwrap_or_default();
    let Some(p) = rfd::FileDialog::new().set_title("Export Style Sheet").add_filter("AnyVector Style Sheet (*.vstyles)", &["vstyles"]).set_file_name("Styles.vstyles").save_file() else { return };
    if std::fs::write(&p, json).is_err() {
        app.flash("The style sheet could not be saved.");
    }
}

/// The run-time rows of Object ▸ Object Styles ▸ Apply Style (the styles), Edit Style (the
/// styles the selection is linked to) and New Style From (the kinds).
pub fn menu_styles(app: &AnyVectorApp, which: u8) -> Vec<(String, usize, bool)> {
    let Some(d) = app.doc() else { return vec![] };
    let has = !d.selection.is_empty();
    match which {
        0 => d.doc.object_styles.iter().enumerate().map(|(i, s)| (s.name.replace('&', "&&"), i, has)).collect(),
        1 => linked_styles(app).into_iter().map(|i| (d.doc.object_styles[i].name.replace('&', "&&"), i, true)).collect(),
        _ => vec![("&Outline".into(), 1, has), ("&Fill".into(), 2, has), ("&Transparency".into(), 3, has), ("&Character".into(), 4, has), ("&Paragraph".into(), 5, has), ("F&rame".into(), 6, has)],
    }
}

/// Edit Style: the docker with the style selected.
pub fn edit_style(app: &mut AnyVectorApp, i: usize) {
    app.dockers.show(super::DockerId::ObjectStyles);
    app.dockers.ui.os.sel = OsSel::Style(i);
}
