//! Small custom widgets used by bars, dockers and dialogs.

use crate::icons::{Icons, Tone};
use crate::theme;
use egui::text::{CCursor, CCursorRange};
use egui::{pos2, vec2, Color32, Rect, Response, Sense, Stroke, Ui};
use vector_core::Unit;

/// A text field that got the keyboard focus from Tab or Shift+Tab (or a command) gets its whole
/// text selected, so typing replaces the value, as in CorelDRAW and Windows; a click places the
/// caret as usual (#121). `r` is the field's response this frame, `text` the text it shows.
pub fn select_all_on_key_focus(ui: &Ui, r: &Response, text: &str) {
    if !r.gained_focus() || ui.input(|i| i.pointer.any_pressed() || i.pointer.any_released()) {
        return;
    }
    let mut st = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
    st.cursor.set_char_range(Some(all_of(text)));
    st.store(ui.ctx(), r.id);
}

fn all_of(text: &str) -> CCursorRange {
    CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()))
}

/// What is typed in a field, the text its value had, and what the value is of ([`set_owner`]).
type KeptText = (String, String, u64);

fn owner_id() -> egui::Id {
    egui::Id::unique("field_owner")
}

/// Says what the fields of the bars are about, once a frame: the drawing and what is selected in it. What was typed
/// for one object never goes to another.
pub fn set_owner(ctx: &egui::Context, owner: impl std::hash::Hash) {
    use std::hash::{DefaultHasher, Hasher};
    let mut h = DefaultHasher::new();
    owner.hash(&mut h);
    ctx.data_mut(|d| d.insert_temp(owner_id(), h.finish()));
}

fn owner(ctx: &egui::Context) -> u64 {
    ctx.data(|d| d.get_temp(owner_id())).unwrap_or(0)
}

/// Takes the keyboard from a field when the mouse is pressed outside it, before anything is drawn: the field then
/// takes what was typed before the press does something else, like selecting another object. A field in the flyout of
/// a bar goes on until the click ends, unless the press is on the `drawing`. Returns whether it did; [`left`] ends it.
pub fn leave_field(ctx: &egui::Context, drawing: Option<egui::Rect>) -> bool {
    let Some(p) = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten()) else { return false };
    let Some(f) = ctx.memory(|m| m.focused()) else { return false };
    let on_drawing = drawing.is_some_and(|d| d.contains(p)) && ctx.layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background);
    let outside = ctx.read_response(f).is_some_and(|r| !r.rect.contains(p) && (r.layer_id.order < egui::Order::Foreground || on_drawing));
    if outside {
        // (without the keyboard anywhere, what was typed counts as dropped)
        ctx.memory_mut(|m| m.request_focus(egui::Id::unique(NOWHERE)));
    }
    outside
}

const NOWHERE: &str = "no_field";

/// The fields have been drawn since [`leave_field`].
pub fn left(ctx: &egui::Context) {
    ctx.memory_mut(|m| m.surrender_focus(egui::Id::unique(NOWHERE)));
}

/// The text of the field `id` whose value shows as `shown`: what is typed in it, else that. What was typed is still
/// there when the keyboard went straight to another field, which takes it before this one is drawn; Escape drops it,
/// and so does a press on the drawing, which leaves the keyboard to no field.
pub fn field_text(ui: &Ui, id: egui::Id, shown: &str) -> String {
    let escape = |e: &egui::Event| matches!(e, egui::Event::Key { key: egui::Key::Escape, pressed: true, .. });
    let kept = ui.data_mut(|d| d.remove_temp::<KeptText>(id)).filter(|k| k.2 == owner(ui.ctx())).filter(|_| ui.memory(|m| m.focused().is_some()) && !ui.input(|i| i.raw.events.iter().any(escape)));
    let Some((text, was, _)) = kept else { return shown.into() };
    if text != was {
        return text;
    }
    // nothing typed: it goes with its value, still selected when all of it was
    if was != shown {
        if let Some(mut st) = egui::text_edit::TextEditState::load(ui.ctx(), id).filter(|s| s.cursor.char_range().is_some_and(|r| r.contains(all_of(&was)))) {
            st.cursor.set_char_range(Some(all_of(shown)));
            st.store(ui.ctx(), id);
        }
    }
    shown.into()
}

/// Keeps the text of the field `r` for [`field_text`] while it has the keyboard.
pub fn keep_field_text(ui: &Ui, r: &Response, text: &str, shown: &str) {
    if r.has_focus() {
        let owner = owner(ui.ctx());
        ui.data_mut(|d| d.insert_temp::<KeptText>(r.id, (text.to_string(), shown.to_string(), owner)));
    }
}

/// Keep the keyboard focus on a field that must have it while it is shown (a rename box). Only
/// asks for the focus when the field lacks it: asking again every frame interrupts an input
/// method's composition in the field, so IME typing there never got past the first key (#147).
pub fn keep_focus(r: &Response) {
    if !r.has_focus() {
        r.request_focus();
    }
}

/// Escape was pressed: a rename box left with it changes nothing.
pub fn escaped(ui: &Ui) -> bool {
    ui.input(|i| i.key_pressed(egui::Key::Escape))
}

/// Flat icon button as in the toolbars (hover box, pressed/checked blue).
pub fn icon_button(icons: &mut Icons, ui: &mut Ui, icon: &str, tip: &str, enabled: bool, checked: bool) -> Response {
    icon_button_sized(icons, ui, icon, tip, enabled, checked, 26.0, 18.0)
}

#[allow(clippy::too_many_arguments)]
pub fn icon_button_sized(icons: &mut Icons, ui: &mut Ui, icon: &str, tip: &str, enabled: bool, checked: bool, box_size: f32, icon_size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(box_size, box_size.max(icon_size + 4.0)), if enabled { Sense::click() } else { Sense::hover() });
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if checked {
            p.rect_filled(rect.shrink(1.0), 2.0, theme::PRESSED());
        } else if enabled && resp.is_pointer_button_down_on() {
            p.rect_filled(rect.shrink(1.0), 2.0, theme::PRESSED());
        } else if enabled && resp.hovered() {
            p.rect_filled(rect.shrink(1.0), 2.0, theme::HOVER());
        }
        let tone = if !enabled {
            Tone::Disabled
        } else if checked {
            Tone::Bright
        } else {
            Tone::Normal
        };
        if let Some(t) = icons.get(ui.ctx(), icon, icon_size, tone) {
            let r = Rect::from_center_size(rect.center(), vec2(icon_size, icon_size));
            p.image(t.id, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }
    if !tip.is_empty() {
        resp.on_hover_text(tip)
    } else {
        resp
    }
}

/// Small dropdown arrow button (e.g. next to Open, Undo, Redo).
pub fn arrow_button(ui: &mut Ui, enabled: bool, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(14.0, 26.0), if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(vec2(0.0, 1.0)), 2.0, theme::HOVER());
    }
    let c = if enabled { theme::TEXT() } else { theme::DISABLED() };
    chevron(ui.painter(), rect.center(), 3.0, c);
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

pub fn chevron(p: &egui::Painter, c: egui::Pos2, s: f32, color: Color32) {
    p.line_segment([pos2(c.x - s, c.y - s * 0.5), pos2(c.x, c.y + s * 0.5)], Stroke::new(1.0, color));
    p.line_segment([pos2(c.x, c.y + s * 0.5), pos2(c.x + s, c.y - s * 0.5)], Stroke::new(1.0, color));
}

pub fn chevron_up(p: &egui::Painter, c: egui::Pos2, s: f32, color: Color32) {
    p.line_segment([pos2(c.x - s, c.y + s * 0.5), pos2(c.x, c.y - s * 0.5)], Stroke::new(1.0, color));
    p.line_segment([pos2(c.x, c.y - s * 0.5), pos2(c.x + s, c.y + s * 0.5)], Stroke::new(1.0, color));
}

pub fn chevron_right(p: &egui::Painter, c: egui::Pos2, s: f32, color: Color32) {
    p.line_segment([pos2(c.x - s * 0.5, c.y - s), pos2(c.x + s * 0.5, c.y)], Stroke::new(1.0, color));
    p.line_segment([pos2(c.x + s * 0.5, c.y), pos2(c.x - s * 0.5, c.y + s)], Stroke::new(1.0, color));
}

/// Vertical separator line in a horizontal bar.
pub fn vsep(ui: &mut Ui) {
    let h = ui.available_height().min(30.0);
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, h), Sense::hover());
    let x = rect.center().x;
    ui.painter().line_segment([pos2(x, rect.top() + 4.0), pos2(x, rect.bottom() - 4.0)], Stroke::new(1.0, theme::SEP()));
}

/// Numeric field with unit suffix and stacked up/down chevrons (property bar style).
/// `value` is in points; displayed in `unit`. Returns true when changed (on Enter/focus loss or arrow click).
pub fn unit_field(ui: &mut Ui, id: egui::Id, value: &mut f64, unit: Unit, dpi: impl Into<vector_core::units::Measure>, width: f32, enabled: bool) -> bool {
    let dpi = dpi.into();
    let mut changed = false;
    let shown = unit.format(*value, dpi);
    let mut text = field_text(ui, id, &shown);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let te = egui::TextEdit::singleline(&mut text).id(id).desired_width(width).margin(vec2(4.0, 2.0)).text_color(if enabled { theme::TEXT() } else { theme::DISABLED() });
        let r = ui.add_enabled(enabled, te);
        select_all_on_key_focus(ui, &r, &text);
        keep_field_text(ui, &r, &text, &shown);
        // left with the text it showed, the field keeps its value, which the text rounds
        if r.lost_focus() && text.trim() != shown.trim() {
            if let Some(v) = Unit::parse_value(&text, unit, dpi).filter(|v| (v - *value).abs() > 1e-9) {
                *value = v;
                changed = true;
            }
        }
        let step = unit.points_per_unit(dpi) * if unit == Unit::Inches { 0.1 } else { 1.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(14.0, 20.0), Sense::hover());
        let up = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.center().y));
        let down = Rect::from_min_max(pos2(rect.min.x, rect.center().y), rect.max);
        let ru = ui.interact(up, id.with("up"), if enabled { Sense::click() } else { Sense::hover() });
        let rd = ui.interact(down, id.with("dn"), if enabled { Sense::click() } else { Sense::hover() });
        let col = |r: &Response| if !enabled { theme::DISABLED() } else if r.hovered() { theme::STRONG() } else { theme::TEXT_DIM() };
        chevron_up(ui.painter(), up.center(), 3.0, col(&ru));
        chevron(ui.painter(), down.center(), 3.0, col(&rd));
        if ru.clicked() {
            *value += step;
            changed = true;
        }
        if rd.clicked() {
            *value -= step;
            changed = true;
        }
    });
    changed
}

/// Frame-less style marker for TextEdit::frame (true = framed).
#[allow(non_upper_case_globals)]

/// Color well (swatch) button; None = no color (white with red diagonal).
pub fn color_well(ui: &mut Ui, color: Option<vector_core::Color>, size: egui::Vec2) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    paint_well(ui.painter(), rect, color);
    if resp.hovered() {
        ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Inside);
    }
    resp
}

/// A press held on `resp` for `delay` seconds without moving (CorelDRAW's press-and-hold on a
/// palette swatch). Gives the held button once per press, on the frame the delay is reached;
/// moving the pointer further than a click may before that makes the press a drag, and the hold
/// never fires for it. While the hold is pending a repaint is scheduled for when it is due, so it
/// fires with the pointer still. The click on release is not affected: the caller decides what a
/// fired hold means for it.
pub fn press_and_hold(ui: &Ui, resp: &Response, delay: f64) -> Option<egui::PointerButton> {
    #[derive(Clone, Copy)]
    struct Hold {
        start: f64,
        done: bool,
    }
    let id = resp.id.with("press_and_hold");
    if !resp.is_pointer_button_down_on() {
        ui.data_mut(|d| d.remove::<Hold>(id));
        return None;
    }
    let slop = ui.ctx().options(|o| o.input_options.max_click_dist);
    let (time, start, origin, pos, button) = ui.input(|i| {
        let p = &i.pointer;
        let button = [egui::PointerButton::Primary, egui::PointerButton::Secondary].into_iter().find(|b| p.button_down(*b));
        (i.time, p.press_start_time(), p.press_origin(), p.latest_pos(), button)
    });
    let (Some(start), Some(button)) = (start, button) else { return None };
    let mut hold = ui.data(|d| d.get_temp::<Hold>(id)).filter(|h| h.start == start).unwrap_or(Hold { start, done: false });
    let moved = matches!((origin, pos), (Some(o), Some(p)) if o.distance(p) > slop);
    let fired = if hold.done || moved {
        hold.done = true;
        None
    } else if time - start >= delay {
        hold.done = true;
        Some(button)
    } else {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(delay - (time - start)));
        None
    };
    ui.data_mut(|d| d.insert_temp(id, hold));
    fired
}

pub fn paint_well(p: &egui::Painter, rect: Rect, color: Option<vector_core::Color>) {
    match color {
        Some(c) => {
            if c.a < 255 {
                checker(p, rect, 4.0);
            }
            p.rect_filled(rect, 0.0, theme::to_c32(c));
        }
        None => {
            p.rect_filled(rect, 0.0, Color32::WHITE);
            p.line_segment([rect.left_bottom(), rect.right_top()], Stroke::new(1.5, Color32::from_rgb(0xe0, 0x20, 0x20)));
        }
    }
}

pub fn checker(p: &egui::Painter, rect: Rect, s: f32) {
    p.rect_filled(rect, 0.0, Color32::WHITE);
    let mut y = rect.top();
    let mut row = 0;
    while y < rect.bottom() {
        let mut x = rect.left() + if row % 2 == 0 { 0.0 } else { s };
        while x < rect.right() {
            let r = Rect::from_min_max(pos2(x, y), pos2((x + s).min(rect.right()), (y + s).min(rect.bottom())));
            p.rect_filled(r, 0.0, Color32::from_gray(200));
            x += s * 2.0;
        }
        y += s;
        row += 1;
    }
}

/// Text for a label, shown as it is: a font's name, which the interface's translator would take
/// for a word of the interface ("Impact", an effect too).
pub fn verbatim(text: &str, color: Color32, size: f32) -> egui::text::LayoutJob {
    egui::text::LayoutJob::simple(text.to_string(), egui::FontId::proportional(size), color, f32::INFINITY)
}

/// Label with one underlined mnemonic character marked by '&'.
pub fn mnemonic(text: &str, color: Color32, size: f32) -> egui::text::LayoutJob {
    // a layout job is not translated by egui: the caption is translated here, with its access key
    let text = &crate::i18n::caption(text);
    let mut job = egui::text::LayoutJob::default();
    let font = egui::FontId::proportional(size);
    let mut chars = text.chars().peekable();
    let mut buf = String::new();
    while let Some(c) = chars.next() {
        if c == '&' {
            if let Some(&n) = chars.peek() {
                if !buf.is_empty() {
                    job.append(&buf, 0.0, egui::TextFormat { font_id: font.clone(), color, ..Default::default() });
                    buf.clear();
                }
                chars.next();
                job.append(&n.to_string(), 0.0, egui::TextFormat { font_id: font.clone(), color, underline: Stroke::new(1.0, color), ..Default::default() });
                continue;
            }
        }
        buf.push(c);
    }
    if !buf.is_empty() {
        job.append(&buf, 0.0, egui::TextFormat { font_id: font, color, ..Default::default() });
    }
    job
}

/// Strip '&' mnemonic markers.
pub fn plain(text: &str) -> String {
    text.replace('&', "")
}

/// A combo-like dropdown button showing `text`; returns the response (open a popup on click).
pub fn dropdown_button(ui: &mut Ui, text: &str, width: f32, enabled: bool) -> Response {
    let c = if enabled { theme::TEXT() } else { theme::DISABLED() };
    // a longer (translated) caption widens the button so the arrow stays clear of it
    let g = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(12.5), c);
    let width = width.max(g.size().x + 26.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 22.0), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    p.rect_filled(rect, 2.0, if resp.hovered() && enabled { theme::gray(0x2a) } else { theme::FIELD() });
    p.galley(pos2(rect.left() + 6.0, rect.center().y - g.size().y / 2.0), g, c);
    chevron(p, pos2(rect.right() - 10.0, rect.center().y), 3.5, c);
    resp
}
