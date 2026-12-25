//! The fields of the property bars, drawn as in the reference: a dark field with the value,
//! small up/down arrows on spin boxes, a chevron on lists, two rows on the stacked fields (X over
//! Y, width over height) and, on slider fields, a slider strip under the value and a slider
//! button next to it.

use crate::app::AnyVectorApp;
use crate::icons::Tone;
use crate::theme;
use crate::widgets::{chevron, chevron_up, paint_well};
use egui::{pos2, vec2, Color32, FontId, Id, Popup, PopupCloseBehavior, Rect, Response, Sense, Stroke, StrokeKind, Ui};
use vector_core::units::Measure;
use vector_core::Unit;

/// Height of a one-row field.
pub const ROW: f32 = 22.0;
/// Height of each row of a stacked field.
const SROW: f32 = 18.0;
fn border() -> Color32 {
    theme::gray(0x50)
}

pub fn font() -> FontId {
    FontId::proportional(12.5)
}

fn ink(enabled: bool) -> Color32 {
    if enabled {
        theme::TEXT()
    } else {
        theme::DISABLED()
    }
}

/// How a numeric field shows and reads its value.
#[derive(Clone, Copy)]
pub enum Fmt {
    /// A length in points, shown in the document unit (`3.5 "`).
    Len(Unit, Measure),
    /// A plain number with these decimals and this suffix (`90.0 °`).
    Num(usize, &'static str),
    /// A text size in points, shown in the text unit without trailing zeros (`12 pt`,
    /// `0.167 "`); a size typed with another unit is converted (see `crate::lengths`).
    Size(Unit, f64),
}

impl Fmt {
    pub fn show(self, v: f64) -> String {
        match self {
            Fmt::Len(u, dpi) => u.format(v, dpi),
            Fmt::Num(d, suffix) => {
                let s = format!("{v:.d$}");
                let s = if s == "-0" || s.starts_with("-0.") && s.trim_start_matches("-0.").chars().all(|c| c == '0') { s.trim_start_matches('-').to_string() } else { s };
                format!("{s}{suffix}")
            }
            Fmt::Size(u, dpi) => crate::lengths::size_text(v, u, dpi),
        }
    }

    fn parse(self, s: &str) -> Option<f64> {
        match self {
            Fmt::Len(u, dpi) => Unit::parse_value(s, u, dpi),
            Fmt::Size(u, dpi) => crate::lengths::parse_size(s, u, dpi),
            Fmt::Num(_, suffix) => Unit::parse_number(s.trim().trim_end_matches(suffix.trim()).trim().trim_end_matches(['°', '%'])),
        }
    }

    /// `v` to the precision the field shows (a dragged slider gives whole numbers for `Num(0)`).
    pub fn round(self, v: f64) -> f64 {
        match self {
            Fmt::Num(d, _) => {
                let k = 10f64.powi(d.min(6) as i32);
                (v * k).round() / k
            }
            Fmt::Len(..) | Fmt::Size(..) => v,
        }
    }

    fn step(self) -> f64 {
        match self {
            Fmt::Len(u, dpi) => u.points_per_unit(dpi) * if u == Unit::Inches { 0.1 } else { 1.0 },
            Fmt::Num(..) | Fmt::Size(..) => 1.0,
        }
    }
}

/// What stands left of a value: a caption ("X:") or an icon.
#[derive(Clone, Copy)]
pub enum Lead {
    None,
    Text(&'static str),
    Icon(&'static str),
}

impl Lead {
    pub(super) fn width(self, ui: &Ui) -> f32 {
        match self {
            Lead::None => 0.0,
            Lead::Text(t) => (label_width(ui, t) + 5.0).max(16.0),
            Lead::Icon(_) => 18.0,
        }
    }

    pub(super) fn paint(self, app: &mut AnyVectorApp, ui: &Ui, at: egui::Pos2, enabled: bool) {
        match self {
            Lead::None => {}
            Lead::Text(t) => {
                ui.painter().text(at + vec2(2.0, 0.0), egui::Align2::LEFT_CENTER, t, font(), ink(enabled));
            }
            Lead::Icon(name) => {
                let tone = if enabled { Tone::Normal } else { Tone::Disabled };
                if let Some(t) = app.icons.get(ui.ctx(), name, 14.0, tone) {
                    ui.painter().image(t.id, Rect::from_center_size(at + vec2(8.0, 0.0), vec2(14.0, 14.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
            }
        }
    }
}

/// The width of a list field: at least this, and enough for the widest of these labels in the
/// interface language.
pub struct Width<'a>(f32, &'a [&'a str]);

impl From<f32> for Width<'_> {
    fn from(w: f32) -> Self {
        Width(w, &[])
    }
}

impl<'a> From<(f32, &'a [&'a str])> for Width<'a> {
    fn from((w, labels): (f32, &'a [&'a str])) -> Self {
        Width(w, labels)
    }
}

impl<'a, const N: usize> From<(f32, &'a [&'a str; N])> for Width<'a> {
    fn from((w, labels): (f32, &'a [&'a str; N])) -> Self {
        Width(w, labels)
    }
}

impl Width<'_> {
    fn points(self, ui: &Ui) -> f32 {
        self.1.iter().filter(|l| !l.is_empty()).fold(self.0, |w, l| w.max(label_width(ui, l) + LIST_PAD))
    }
}

/// What a list field needs besides its text: the margin before it and the chevron after it.
pub const LIST_PAD: f32 = 22.0;

/// The width of a text of the bars, in the interface language.
fn label_width(ui: &Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), font(), Color32::WHITE).size().x.ceil()
}

/// The text of the list field `fr`. One longer than the field (a font or preset with a long name)
/// ends in "…"; returns whether it does.
fn list_text(ui: &Ui, fr: Rect, text: &str, enabled: bool) -> bool {
    let room = fr.width() - LIST_PAD;
    let mut g = ui.painter().layout_no_wrap(text.to_string(), font(), ink(enabled));
    let cut = g.size().x > room + 0.5;
    if cut {
        let mut job = egui::text::LayoutJob::simple_singleline(crate::i18n::t(text), font(), ink(enabled));
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
        g = ui.painter().layout_job(job);
    }
    ui.painter().galley(pos2(fr.left() + 6.0, fr.center().y - g.size().y / 2.0), g, ink(enabled));
    cut
}

#[cfg(test)]
thread_local! {
    /// The list fields drawn: where, their text, and whether it was cut short.
    pub static LISTS: std::cell::RefCell<Vec<(Rect, String, bool)>> = const { std::cell::RefCell::new(vec![]) };
}

/// The dark field background with its border.
pub fn frame(ui: &Ui, rect: Rect, enabled: bool) {
    ui.painter().rect_filled(rect, 2.0, theme::FIELD());
    ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0, if enabled { border() } else { theme::SEP() }), StrokeKind::Inside);
}

/// The editable text of a field in `rect`; the text when the user commits it (Enter or leaving
/// the field).
fn text_in(ui: &mut Ui, id: Id, rect: Rect, shown: &str, enabled: bool) -> Option<String> {
    let mut text = crate::widgets::field_text(ui, id, shown);
    let r = ui.place(rect, egui::TextEdit::singleline(&mut text).id(id).frame(egui::Frame::NONE).font(font()).text_color(ink(enabled)).interactive(enabled).margin(vec2(0.0, 0.0)));
    // Tab into the field selects the value (#121)
    crate::widgets::select_all_on_key_focus(ui, &r, &text);
    crate::widgets::keep_field_text(ui, &r, &text, shown);
    r.lost_focus().then_some(text)
}

/// Up/down arrows in `rect`: +1, -1 or 0.
fn arrows(ui: &mut Ui, id: Id, rect: Rect, enabled: bool) -> i32 {
    let up = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.center().y));
    let down = Rect::from_min_max(pos2(rect.min.x, rect.center().y), rect.max);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let ru = ui.interact(up, id.with("up"), sense);
    let rd = ui.interact(down, id.with("down"), sense);
    let col = |r: &Response| if !enabled { theme::DISABLED() } else if r.hovered() { theme::STRONG() } else { theme::TEXT_DIM() };
    chevron_up(ui.painter(), up.center() + vec2(0.0, 1.0), 3.0, col(&ru));
    chevron(ui.painter(), down.center() - vec2(0.0, 1.0), 3.0, col(&rd));
    if ru.clicked() {
        1
    } else if rd.clicked() {
        -1
    } else {
        0
    }
}

/// The value typed in a field in `rect`, when it is another one than `v`. With None the field is
/// empty and any value counts.
fn typed_in(ui: &mut Ui, id: Id, rect: Rect, v: Option<f64>, fmt: Fmt, enabled: bool) -> Option<f64> {
    let shown = v.map(|v| fmt.show(v)).unwrap_or_default();
    // a field left with the text it showed keeps its value (the text is rounded: 24 pt shows
    // as 0.333" and would come back as 23.976 pt)
    let text = text_in(ui, id, rect, &shown, enabled).filter(|t| t.trim() != shown.trim())?;
    fmt.parse(&text).filter(|n| v.is_none_or(|v| (n - v).abs() > 1e-9))
}

/// The value and (with `spin`) the arrows of a field in `rect`; the new value when it changed.
fn value_in(ui: &mut Ui, id: Id, rect: Rect, v: Option<f64>, fmt: Fmt, enabled: bool, spin: bool) -> Option<f64> {
    let aw = if spin { 14.0 } else { 0.0 };
    let tr = Rect::from_min_max(rect.min + vec2(4.0, 0.0), pos2(rect.max.x - aw - 1.0, rect.max.y));
    // (a field whose value is gone, with another drawing in front, gives up the keyboard while it is drawn)
    let mut out = typed_in(ui, id, tr, v, fmt, enabled && v.is_some()).filter(|_| v.is_some());
    if spin {
        let ar = Rect::from_min_max(pos2(rect.max.x - aw - 1.0, rect.min.y + 1.0), pos2(rect.max.x - 1.0, rect.max.y - 1.0));
        let d = arrows(ui, id, ar, enabled && v.is_some());
        if d != 0 {
            out = v.map(|v| v + d as f64 * fmt.step());
        }
    }
    out
}

/// Room for a unit after a field ("°", "%"): the text and a gap on each side.
fn trail_width(ui: &Ui, trail: &str) -> f32 {
    if trail.is_empty() {
        0.0
    } else {
        ui.painter().layout_no_wrap(trail.to_string(), font(), Color32::WHITE).size().x + 8.0
    }
}

/// A spin box with an optional caption or icon before it and a unit after it ("°", "%").
#[allow(clippy::too_many_arguments)]
pub fn spin(app: &mut AnyVectorApp, ui: &mut Ui, id: Id, lead: Lead, v: Option<f64>, fmt: Fmt, w: f32, trail: &str, enabled: bool, tip: &str) -> Option<f64> {
    let lw = lead.width(ui);
    let tw = trail_width(ui, trail);
    let (rect, resp) = ui.allocate_exact_size(vec2(lw + w + tw, ROW), Sense::hover());
    lead.paint(app, ui, rect.left_center(), enabled);
    let fr = Rect::from_min_size(rect.min + vec2(lw, 0.0), vec2(w, ROW));
    frame(ui, fr, enabled);
    let out = value_in(ui, id, fr, v, fmt, enabled, true);
    if !trail.is_empty() {
        ui.painter().text(pos2(fr.right() + 4.0, rect.center().y), egui::Align2::LEFT_CENTER, trail, font(), ink(enabled));
    }
    if !tip.is_empty() {
        resp.on_hover_text(tip);
    }
    out
}

/// Two values one above the other. `boxed` draws one frame around both rows and their leads
/// (the reference X/Y and size fields); otherwise each value has its own frame.
#[allow(clippy::too_many_arguments)]
pub fn stacked(app: &mut AnyVectorApp, ui: &mut Ui, id: Id, leads: [Lead; 2], vals: [Option<f64>; 2], fmt: Fmt, w: f32, trail: &str, boxed: bool, spin: bool, enabled: bool, tip: &str) -> [Option<f64>; 2] {
    stacked_each(app, ui, id, leads, vals, fmt, w, trail, boxed, spin, [enabled; 2], tip)
}

/// [`stacked`] with each value enabled on its own.
#[allow(clippy::too_many_arguments)]
pub fn stacked_each(app: &mut AnyVectorApp, ui: &mut Ui, id: Id, leads: [Lead; 2], vals: [Option<f64>; 2], fmt: Fmt, w: f32, trail: &str, boxed: bool, spin: bool, enabled: [bool; 2], tip: &str) -> [Option<f64>; 2] {
    let lw = leads[0].width(ui).max(leads[1].width(ui));
    let tw = trail_width(ui, trail);
    let h = SROW * 2.0 + 4.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(lw + w + tw, h), Sense::hover());
    if boxed {
        frame(ui, Rect::from_min_size(rect.min, vec2(lw + w, h)), enabled != [false; 2]);
    }
    let mut out = [None, None];
    for i in 0..2 {
        let enabled = enabled[i];
        let y = rect.top() + 2.0 + i as f32 * SROW;
        let row = Rect::from_min_size(pos2(rect.left(), y), vec2(lw + w, SROW));
        leads[i].paint(app, ui, row.left_center() + vec2(2.0, 0.0), enabled);
        let fr = Rect::from_min_max(pos2(row.left() + lw, row.top()), row.max);
        if !boxed {
            frame(ui, fr.expand2(vec2(0.0, 1.0)), enabled);
        }
        out[i] = value_in(ui, id.with(i), fr, vals[i], fmt, enabled, spin);
        if !trail.is_empty() {
            ui.painter().text(pos2(fr.right() + 4.0, row.center().y), egui::Align2::LEFT_CENTER, trail, font(), ink(enabled));
        }
    }
    if !tip.is_empty() {
        resp.on_hover_text(tip);
    }
    out
}

/// Two icons one above the other, beside a `stacked` field (the corner radius markers).
pub fn lead_column(app: &mut AnyVectorApp, ui: &mut Ui, leads: [Lead; 2], enabled: bool) {
    let lw = leads[0].width(ui).max(leads[1].width(ui));
    let (rect, _) = ui.allocate_exact_size(vec2(lw, SROW * 2.0 + 4.0), Sense::hover());
    for (i, lead) in leads.into_iter().enumerate() {
        let y = rect.top() + 2.0 + (i as f32 + 0.5) * SROW;
        lead.paint(app, ui, pos2(rect.left(), y), enabled);
    }
}

/// A list field: the text, a chevron, and the list `popup` draws below it.
pub fn combo<'a>(app: &mut AnyVectorApp, ui: &mut Ui, lead: Lead, text: &str, w: impl Into<Width<'a>>, enabled: bool, tip: &str, popup: impl FnOnce(&mut AnyVectorApp, &mut Ui)) -> Response {
    let (lw, w) = (lead.width(ui), w.into().points(ui));
    let r = list_field(app, ui, lead, text, lw, w, enabled, tip);
    Popup::menu(&r).show(|ui| {
        crate::menus::menu_style(ui);
        ui.set_min_width(w.max(120.0));
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| popup(app, ui));
    });
    r
}

/// The field of [`combo`] and [`panel`]: the text and a chevron.
#[allow(clippy::too_many_arguments)]
fn list_field(app: &mut AnyVectorApp, ui: &mut Ui, lead: Lead, text: &str, lw: f32, w: f32, enabled: bool, tip: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(lw + w, ROW), if enabled { Sense::click() } else { Sense::hover() });
    lead.paint(app, ui, rect.left_center(), enabled);
    let fr = Rect::from_min_max(rect.min + vec2(lw, 0.0), rect.max);
    ui.painter().rect_filled(fr, 2.0, if enabled && r.hovered() { theme::HOVER() } else { theme::BUTTON() });
    let cut = !text.is_empty() && list_text(ui, fr, text, enabled);
    #[cfg(test)]
    LISTS.with(|l| l.borrow_mut().push((fr, text.to_string(), cut)));
    chevron(ui.painter(), pos2(fr.right() - 9.0, fr.center().y), 3.5, ink(enabled));
    // a text that is cut can be read whole in the tooltip
    let r = if cut { r.on_hover_text(text) } else { r };
    if tip.is_empty() {
        r
    } else {
        r.on_hover_text(tip)
    }
}

/// The arrowhead in a list field `r` (`start`: at the start of the line); a plain line for none.
/// The shapes are the ones `vector_render` draws on the page.
pub fn arrow(ui: &Ui, r: Rect, head: Option<vector_core::style::ArrowHead>, custom: &[vector_core::style::CustomArrow], start: bool, enabled: bool) {
    use vector_core::style::ArrowHead as A;
    let p = ui.painter();
    let c = ink(enabled);
    let st = Stroke::new(1.5, c);
    let y = r.center().y;
    let (x0, x1) = (r.left() + 6.0, r.right() - 18.0);
    let Some(head) = head else {
        p.line_segment([pos2(x0 + 4.0, y), pos2(x1 - 4.0, y)], st);
        return;
    };
    // the tip, the way it points and the length of the head
    let (tip, d, s) = if start { (pos2(x0 + 3.0, y), -1.0, 9.0) } else { (pos2(x1 - 3.0, y), 1.0, 9.0) };
    let at = |along: f32, across: f32| tip + vec2(d * along * s, across * s);
    p.line_segment([at(-0.3, 0.0), pos2(if start { x1 } else { x0 }, y)], st);
    let filled = |pts: Vec<egui::Pos2>| p.add(egui::Shape::convex_polygon(pts, c, Stroke::NONE));
    match head {
        A::Triangle => {
            filled(vec![at(0.3, 0.0), at(-1.0, 0.45), at(-1.0, -0.45)]);
        }
        A::OpenTriangle => {
            p.add(egui::Shape::line(vec![at(-0.7, 0.45), at(0.3, 0.0), at(-0.7, -0.45)], st));
            p.line_segment([at(0.3, 0.0), at(-0.4, 0.0)], st);
        }
        A::Circle => {
            p.circle_filled(tip, s * 0.35, c);
        }
        A::Square => {
            filled(vec![at(0.3, 0.3), at(-0.3, 0.3), at(-0.3, -0.3), at(0.3, -0.3)]);
        }
        A::Diamond => {
            filled(vec![at(0.45, 0.0), at(0.0, 0.4), at(-0.45, 0.0), at(0.0, -0.4)]);
        }
        A::Bar => {
            p.line_segment([at(0.0, 0.5), at(0.0, -0.5)], st);
            p.line_segment([at(0.0, 0.0), at(-0.4, 0.0)], st);
        }
        A::Custom(id) => {
            let Some(ca) = custom.iter().find(|a| a.id == id) else { return };
            // `placed` makes a head four outline widths long
            let k = (s as f64 / 4.0).min(1.6 / ca.width.max(1e-6));
            let path = ca.placed(kurbo::Point::new(at(0.3, 0.0).x as f64, y as f64), kurbo::Vec2::new(d as f64, 0.0), k.max(1.0));
            let mut line: Vec<egui::Pos2> = vec![];
            let end = |line: &mut Vec<egui::Pos2>| {
                if line.len() > 1 {
                    p.add(egui::Shape::line(std::mem::take(line), Stroke::new(1.0, c)));
                }
            };
            kurbo::flatten(path.elements().iter().copied(), 0.2, |el| match el {
                kurbo::PathEl::MoveTo(q) => {
                    end(&mut line);
                    line = vec![pos2(q.x as f32, q.y as f32)];
                }
                kurbo::PathEl::LineTo(q) => line.push(pos2(q.x as f32, q.y as f32)),
                _ => {
                    if let Some(first) = line.first().copied() {
                        line.push(first);
                    }
                }
            });
            end(&mut line);
        }
    }
}

/// A value the user can type, with a chevron that lists common values (`(caption, value)`). None:
/// several values, of which the field shows none.
#[allow(clippy::too_many_arguments)]
pub fn edit_list(app: &mut AnyVectorApp, ui: &mut Ui, id: Id, lead: Lead, v: Option<f64>, fmt: Fmt, w: f32, enabled: bool, tip: &str, list: &[(String, f64)]) -> Option<f64> {
    let lw = lead.width(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(lw + w, ROW), Sense::hover());
    lead.paint(app, ui, rect.left_center(), enabled);
    let fr = Rect::from_min_max(rect.min + vec2(lw, 0.0), rect.max);
    frame(ui, fr, enabled);
    let vr = Rect::from_min_max(fr.min + vec2(4.0, 0.0), pos2(fr.right() - 17.0, fr.bottom()));
    let mut out = typed_in(ui, id, vr, v, fmt, enabled);
    let ar = Rect::from_min_max(pos2(fr.right() - 16.0, fr.top()), fr.max);
    let a = ui.interact(ar, id.with("list"), if enabled { Sense::click() } else { Sense::hover() });
    if enabled && a.hovered() {
        ui.painter().rect_filled(ar.shrink(1.0), 2.0, theme::HOVER());
    }
    chevron(ui.painter(), ar.center(), 3.5, ink(enabled));
    Popup::menu(&a).show(|ui| {
        crate::menus::menu_style(ui);
        ui.set_min_width(w.max(90.0));
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            for (name, x) in list {
                if ui.selectable_label(v.is_some_and(|v| (v - x).abs() < 1e-6), name).clicked() {
                    out = Some(*x);
                }
            }
        });
    });
    if !tip.is_empty() {
        resp.on_hover_text(tip);
    }
    out
}

/// A text the user can type, with a chevron that lists common ones: the text typed or picked,
/// for the caller to read. Esc leaves the one shown.
#[allow(clippy::too_many_arguments)]
pub fn text_list(app: &mut AnyVectorApp, ui: &mut Ui, id: Id, lead: Lead, shown: &str, w: f32, enabled: bool, tip: &str, list: &[String]) -> Option<String> {
    let lw = lead.width(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(lw + w, ROW), Sense::hover());
    lead.paint(app, ui, rect.left_center(), enabled);
    let fr = Rect::from_min_max(rect.min + vec2(lw, 0.0), rect.max);
    frame(ui, fr, enabled);
    let vr = Rect::from_min_max(fr.min + vec2(4.0, 0.0), pos2(fr.right() - 17.0, fr.bottom()));
    let mut out = text_in(ui, id, vr, shown, enabled).filter(|t| t.trim() != shown.trim());
    let ar = Rect::from_min_max(pos2(fr.right() - 16.0, fr.top()), fr.max);
    let a = ui.interact(ar, id.with("list"), if enabled { Sense::click() } else { Sense::hover() });
    if enabled && a.hovered() {
        ui.painter().rect_filled(ar.shrink(1.0), 2.0, theme::HOVER());
    }
    chevron(ui.painter(), ar.center(), 3.5, ink(enabled));
    Popup::menu(&a).show(|ui| {
        crate::menus::menu_style(ui);
        ui.set_min_width(w.max(90.0));
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            for name in list {
                if ui.selectable_label(name == shown, name).clicked() {
                    out = Some(name.clone());
                }
            }
        });
    });
    if !tip.is_empty() {
        resp.on_hover_text(tip);
    }
    out
}

/// A color list: the swatch and a chevron; the new color when one is picked (`Some(None)` for
/// no color).
pub fn color_combo(ui: &mut Ui, id: Id, color: Option<vector_core::Color>, w: f32, enabled: bool, tip: &str) -> Option<Option<vector_core::Color>> {
    let r = color_field(ui, color, w, enabled, tip);
    let mut out = None;
    Popup::menu(&r).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let mut c = theme::to_c32(color.unwrap_or(vector_core::Color::BLACK));
        if egui::color_picker::color_picker_color32(ui, &mut c, egui::color_picker::Alpha::Opaque) {
            out = Some(Some(theme::from_c32(c)));
        }
        if ui.button("None").clicked() {
            out = Some(None);
            ui.close();
        }
    });
    let _ = id;
    out
}

/// The closed color list: the swatch and a chevron.
fn color_field(ui: &mut Ui, color: Option<vector_core::Color>, w: f32, enabled: bool, tip: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(w, ROW), if enabled { Sense::click() } else { Sense::hover() });
    ui.painter().rect_filled(rect, 2.0, if enabled && r.hovered() { theme::HOVER() } else { theme::BUTTON() });
    let well = Rect::from_min_max(rect.min + vec2(4.0, 4.0), pos2(rect.right() - 18.0, rect.bottom() - 4.0));
    if enabled {
        paint_well(ui.painter(), well, color);
    } else {
        ui.painter().rect_filled(well, 0.0, theme::FIELD());
    }
    ui.painter().rect_stroke(well, 0.0, Stroke::new(1.0, border()), StrokeKind::Outside);
    chevron(ui.painter(), pos2(rect.right() - 9.0, rect.center().y), 3.5, ink(enabled));
    if tip.is_empty() {
        r
    } else {
        r.on_hover_text(tip)
    }
}

/// A color list that opens the color editor of the dockers, for a color that is always there;
/// `None` shows it empty and disabled. True when the color changed.
pub fn color_picker(ui: &mut Ui, id: &str, c: &mut Option<vector_core::Color>, w: f32, tip: &str) -> bool {
    let r = color_field(ui, *c, w, c.is_some(), tip);
    // where the field is, for the tests to click it (found by its tip)
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(Id::unique(("color_field", tip.to_string())), r.rect));
    let mut changed = false;
    let open = Popup::menu(&r).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| changed = crate::dockers::coled::picker(ui, id, c, false));
    if open.is_none() {
        changed = crate::dockers::coled::picker_closed(ui.ctx(), id, c);
    }
    changed
}

/// A value with a slider (issue 107): the field takes a typed value; the strip along its foot is
/// a slider (click or drag it); the slider button next to it scrubs the value when dragged
/// sideways and opens a longer slider when clicked. The new value every frame it changes, so the
/// caller applies it live; while one of the sliders is dragged, `app.ts.live_slider` holds the
/// drag's key so `edit_sel` makes the whole drag one undo step.
#[allow(clippy::too_many_arguments)]
pub fn slider(app: &mut AnyVectorApp, ui: &mut Ui, id: Id, lead: Lead, v: Option<f64>, range: std::ops::RangeInclusive<f64>, fmt: Fmt, w: f32, enabled: bool, tip: &str) -> Option<f64> {
    app.ts.live_slider = None;
    let lw = lead.width(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(lw + w + 18.0, ROW), Sense::hover());
    lead.paint(app, ui, rect.left_center(), enabled);
    let fr = Rect::from_min_size(rect.min + vec2(lw, 0.0), vec2(w, ROW));
    frame(ui, fr, enabled);
    // where the field is, for the tests to drag it (found by its tip)
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(Id::unique(("slider_field", tip.to_string())), fr));
    let on = enabled && v.is_some();
    let (lo, hi) = (*range.start(), *range.end());
    // how far along the range the value is: a bar along the foot of the field
    let track = slider_track(fr);
    if let Some(x) = v {
        let t = slider_fraction(x, lo, hi) as f32;
        ui.painter().rect_filled(track, 0.0, theme::SEP());
        let fill = Rect::from_min_max(track.min, pos2(track.left() + t * track.width(), track.bottom()));
        ui.painter().rect_filled(fill, 0.0, if on { theme::ACCENT() } else { theme::DISABLED() });
    }
    let mut out = value_in(ui, id, fr, v, fmt, enabled, false);
    let sense = if on { Sense::click_and_drag() } else { Sense::hover() };
    // Some(this frame starts the drag) while one of the sliders is dragged
    let mut dragging = None;
    // the strip: a click or a drag puts the value where the pointer is
    let sr = ui.interact(slider_strip(fr), id.with("strip"), sense);
    if on && (sr.hovered() || sr.dragged()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if on && (sr.clicked() || sr.dragged()) {
        if let Some(p) = sr.interact_pointer_pos() {
            let t = ((p.x - track.left()) / track.width().max(1.0)) as f64;
            out = Some(lo + t.clamp(0.0, 1.0) * (hi - lo));
        }
        if sr.dragged() {
            dragging = Some(sr.drag_started());
        }
    }
    // the slider button: a vertical bar crossed by a short line
    let br = Rect::from_min_max(pos2(fr.right() + 1.0, rect.top()), rect.max);
    let b = ui.interact(br, id.with("slider"), sense);
    if on && (b.hovered() || b.dragged()) {
        ui.painter().rect_filled(br, 2.0, theme::HOVER());
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    let c = br.center();
    let st = Stroke::new(1.0, ink(on));
    ui.painter().line_segment([c - vec2(0.0, 6.0), c + vec2(0.0, 6.0)], st);
    ui.painter().line_segment([c - vec2(3.0, 0.0), c + vec2(3.0, 0.0)], st);
    if on && b.drag_started() {
        ui.data_mut(|d| d.insert_temp(id.with("scrub_from"), v.unwrap_or(lo)));
    }
    if on && b.dragged() {
        let from = ui.data(|d| d.get_temp::<f64>(id.with("scrub_from"))).unwrap_or(v.unwrap_or(lo));
        let dx = match (b.interact_pointer_pos(), ui.input(|i| i.pointer.press_origin())) {
            (Some(p), Some(o)) => p.x - o.x,
            _ => 0.0,
        };
        out = Some(scrub_value(from, dx as f64, lo, hi));
        dragging = Some(b.drag_started());
    }
    // a click on the button: the longer slider below
    Popup::menu(&b).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let mut x = v.unwrap_or(lo);
        let r = ui.add(egui::Slider::new(&mut x, range).show_value(false));
        if r.changed() {
            out = Some(x);
        }
        if r.dragged() {
            dragging = Some(r.drag_started());
        }
    });
    let out = out.map(|x| fmt.round(x.clamp(lo.min(hi), hi.max(lo)))).filter(|x| v.is_none_or(|v| (x - v).abs() > 1e-9));
    // one key per drag: made when the drag starts, kept while it goes on
    if let Some(started) = dragging {
        let kid = id.with("drag_key");
        let key = match ui.data(|d| d.get_temp::<u64>(kid)) {
            Some(k) if !started => k,
            _ => {
                let k = id.with(ui.input(|i| i.time).to_bits()).value();
                ui.data_mut(|d| d.insert_temp(kid, k));
                k
            }
        };
        if out.is_some() {
            app.ts.live_slider = Some(key);
        }
    }
    if !tip.is_empty() {
        resp.on_hover_text(tip);
    }
    out
}

/// The bar of a slider field `fr` that shows how far along the range its value is.
pub fn slider_track(fr: Rect) -> Rect {
    Rect::from_min_max(pos2(fr.left() + 3.0, fr.bottom() - 4.0), pos2(fr.right() - 3.0, fr.bottom() - 2.0))
}

/// The part of a slider field `fr` that drags like a slider: the strip along its foot.
pub fn slider_strip(fr: Rect) -> Rect {
    Rect::from_min_max(pos2(fr.left(), fr.bottom() - 6.0), fr.max)
}

/// Where `x` is along `lo..=hi`, 0 to 1.
pub fn slider_fraction(x: f64, lo: f64, hi: f64) -> f64 {
    if (hi - lo).abs() < 1e-12 {
        0.0
    } else {
        ((x - lo) / (hi - lo)).clamp(0.0, 1.0)
    }
}

/// How far the slider button is dragged sideways to scrub through the whole range.
pub const SCRUB_PX: f64 = 150.0;

/// The value the slider button scrubs to: `from` moved by `dx` screen points (a whole range every
/// [`SCRUB_PX`]), within `lo..=hi`.
pub fn scrub_value(from: f64, dx: f64, lo: f64, hi: f64) -> f64 {
    (from + dx / SCRUB_PX * (hi - lo)).clamp(lo.min(hi), hi.max(lo))
}

/// A one-line text field ("Prefix:"); the text when committed.
pub fn text(ui: &mut Ui, id: Id, caption: &str, value: &str, w: f32, enabled: bool) -> Option<String> {
    let cw = if caption.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(caption.to_string(), font(), theme::TEXT()).size().x + 4.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(cw + w, ROW), Sense::hover());
    if cw > 0.0 {
        ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, caption, font(), ink(enabled));
    }
    let fr = Rect::from_min_max(rect.min + vec2(cw, 0.0), rect.max);
    frame(ui, fr, enabled);
    text_in(ui, id, fr.shrink2(vec2(4.0, 0.0)), value, enabled)
}

/// A caption.
pub fn caption(ui: &mut Ui, text: &str, enabled: bool) {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(), ink(enabled));
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 2.0, ROW), Sense::hover());
    ui.painter().galley(pos2(rect.left(), rect.center().y - g.size().y / 2.0), g, ink(enabled));
}

/// The object origin: a 3×3 grid with the reference point marked; a click lists the nine
/// points. `origin` is 0..9, row by row from the top left.
pub fn anchors(ui: &mut Ui, origin: Option<u8>, enabled: bool, tip: &str) -> Option<u8> {
    let (rect, r) = ui.allocate_exact_size(vec2(26.0, 26.0), if enabled { Sense::click() } else { Sense::hover() });
    if enabled && r.hovered() {
        ui.painter().rect_filled(rect, 2.0, theme::HOVER());
    }
    grid(ui.painter(), rect.shrink(4.0), origin, enabled);
    let r = if tip.is_empty() { r } else { r.on_hover_text(tip) };
    let mut out = None;
    Popup::menu(&r).show(|ui| {
        let (big, resp) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::click());
        grid(ui.painter(), big.shrink(8.0), origin, true);
        if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.clicked()) {
            let f = (p - big.min) / big.size();
            let col = (f.x * 3.0).floor().clamp(0.0, 2.0) as u8;
            let row = (f.y * 3.0).floor().clamp(0.0, 2.0) as u8;
            out = Some(row * 3 + col);
            ui.close();
        }
    });
    out
}

fn grid(p: &egui::Painter, rect: Rect, mark: Option<u8>, enabled: bool) {
    let c = ink(enabled);
    let step = rect.width() / 2.0;
    for i in 0..9u8 {
        let at = rect.min + vec2((i % 3) as f32 * step, (i / 3) as f32 * step);
        let s = Rect::from_center_size(at, vec2(4.5, 4.5));
        if mark == Some(i) {
            p.rect_filled(s, 0.0, c);
        } else {
            p.rect_stroke(s, 0.0, Stroke::new(1.0, c), StrokeKind::Inside);
        }
    }
}

/// A field AnyVector does not have yet, drawn empty and disabled at the reference size.
pub fn empty(app: &mut AnyVectorApp, ui: &mut Ui, it: &crate::ui::Item) {
    use crate::ui::Kind;
    let tip = if it.tip.is_empty() { crate::ui::plain(it.text) } else { it.tip.to_string() };
    let id = ui.make_persistent_id(("empty", it.id));
    let lead = if it.icon.is_empty() { Lead::None } else { Lead::Icon(it.icon) };
    match it.kind {
        Kind::Spin => {
            spin(app, ui, id, lead, None, Fmt::Num(0, ""), 56.0, "", false, &tip);
        }
        Kind::StackedSpin => {
            stacked(app, ui, id, [lead, lead], [None, None], Fmt::Num(0, ""), 72.0, "", false, true, false, &tip);
        }
        Kind::Combo | Kind::CellCombo => {
            combo(app, ui, Lead::None, "", if it.kind == Kind::Combo { 96.0 } else { 70.0 }, false, &tip, |_, _| {});
        }
        Kind::DropDown => {
            let text = if it.icon.is_empty() { crate::ui::plain(it.text) } else { String::new() };
            combo(app, ui, lead, &text, (if it.icon.is_empty() { 90.0 } else { 16.0 }, &[text.as_str()]), false, &tip, |_, _| {});
        }
        Kind::Slider => {
            slider(app, ui, id, lead, None, 0.0..=100.0, Fmt::Num(0, ""), 40.0, false, &tip);
        }
        Kind::Edit => {
            text(ui, id, &crate::ui::plain(it.text), "", 40.0, false);
        }
        Kind::Anchors => {
            anchors(ui, None, false, &tip);
        }
        Kind::Label => caption(ui, &crate::ui::plain(crate::ui::label(it)), false),
        _ => {}
    }
}

/// A drop-down whose panel stays open while it is used (check boxes, sliders, values); a click
/// outside closes it.
pub fn panel<'a>(app: &mut AnyVectorApp, ui: &mut Ui, lead: Lead, text: &str, w: impl Into<Width<'a>>, enabled: bool, tip: &str, body: impl FnOnce(&mut AnyVectorApp, &mut Ui)) -> Response {
    let (lw, w) = (lead.width(ui), w.into().points(ui));
    let r = list_field(app, ui, lead, text, lw, w, enabled, tip);
    Popup::menu(&r).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        crate::menus::menu_style(ui);
        ui.set_min_width(w.max(160.0));
        body(app, ui);
    });
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    // issue 107: the slider strip, the scrubbing button and the rounding of dragged values
    #[test]
    fn slider_values() {
        assert_eq!(slider_fraction(50.0, 0.0, 100.0), 0.5);
        assert_eq!(slider_fraction(-5.0, 0.0, 100.0), 0.0);
        assert_eq!(slider_fraction(400.0, -360.0, 360.0), 1.0);
        assert_eq!(slider_fraction(3.0, 3.0, 3.0), 0.0);
        // a whole range every SCRUB_PX points, kept within the range
        assert!((scrub_value(50.0, SCRUB_PX * 0.3, 0.0, 100.0) - 80.0).abs() < 1e-9);
        assert_eq!(scrub_value(50.0, -SCRUB_PX, 0.0, 100.0), 0.0);
        assert_eq!(scrub_value(4000.0, SCRUB_PX * 0.1, 0.0, 5000.0), 4500.0);
        assert_eq!(Fmt::Num(0, "").round(79.6), 80.0);
        assert_eq!(Fmt::Num(1, "").round(12.34), 12.3);
        // the strip lies inside the foot of the field, the bar inside the strip
        let fr = Rect::from_min_size(pos2(10.0, 10.0), vec2(36.0, ROW));
        assert!(fr.contains_rect(slider_strip(fr)) && slider_strip(fr).contains_rect(slider_track(fr)));
    }
}
