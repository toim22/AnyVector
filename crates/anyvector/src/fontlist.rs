//! The font list of the property bar, the dockers and the dialogs (#187, #194): a box to type a
//! font's name in and, under it, the installed fonts, each name in its own letters. Typing finds
//! fonts by any part of their names. The font pointed at, with the pointer or the arrow keys, is
//! given back too, so that the drawing can show the text in it (`tools::font_preview`).
//!
//! Font names are never translated: they are drawn as pictures or with `widgets::verbatim`.

use crate::propbar::fields;
use crate::theme;
use crate::widgets::chevron;
use egui::emath::GuiRounding;
use egui::{pos2, vec2, Align, Color32, Context, FontId, Id, Key, Modifiers, Popup, PopupCloseBehavior, Pos2, Rect, ScrollArea, Sense, Stroke, TextureHandle, Ui, WidgetInfo};
use kurbo::{Affine, BezPath, Shape};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use vector_core::fontsub::squeeze;
use vector_core::text::ListedFont;

/// The height of a font in the list.
const ROW: f32 = 24.0;
/// The room of the line between the recent fonts and all of them.
const LINE: f32 = 7.0;
/// The size the names are drawn in.
const SIZE: f32 = 15.0;
/// Where the names stand, from the top of the row.
const BASELINE: f32 = 17.0;
/// The room a name has: a longer one is drawn smaller.
const NAME: f32 = 270.0;
/// The list is at least this wide.
const WIDTH: f32 = 300.0;
const HEIGHT: f32 = 420.0;
/// The fonts Page Up and Page Down go over.
const PAGE: isize = 16;

/// What was done with a font list this frame.
#[derive(Debug, Default)]
pub struct Picked {
    /// The font chosen, with a click or Enter.
    pub chosen: Option<String>,
    /// The font pointed at, while the list is open.
    pub pointed: Option<String>,
}

/// How an open list ends.
#[derive(Clone, Copy, PartialEq)]
enum End {
    /// With the font pointed at.
    Take,
    /// As it was.
    Leave,
}

/// An open list.
#[derive(Clone)]
struct Open {
    fonts: Arc<Vec<ListedFont>>,
    /// The fonts it shows (indices of `fonts`): the first `recent` are those used last.
    rows: Arc<Vec<usize>>,
    recent: usize,
    /// What the box says.
    text: String,
    /// The row pointed at: the one Enter takes.
    at: Option<usize>,
    /// `at` was reached with the keyboard.
    by_key: bool,
    /// The row the arrow keys start from when no row is pointed at.
    from: Option<usize>,
    /// Bring a row into view, at this place.
    reveal: Option<(usize, Option<Align>)>,
    /// The pointer was over the rows.
    over: bool,
    pointer: Option<Pos2>,
}

impl Open {
    fn new(shown: &str, recent: &[String]) -> Open {
        let fonts = vector_core::text::fonts().lock().font_list();
        let mut o = Open { fonts, rows: Default::default(), recent: 0, text: shown.to_string(), at: None, by_key: false, from: None, reveal: None, over: false, pointer: None };
        o.show_all(recent);
        // it opens at the font in use, among all the fonts
        o.from = (o.recent..o.rows.len()).find(|i| o.name(*i).eq_ignore_ascii_case(shown));
        o.reveal = o.from.map(|i| (i, Some(Align::Center)));
        o
    }

    fn name(&self, row: usize) -> &str {
        &self.fonts[self.rows[row]].name
    }

    fn show_all(&mut self, recent: &[String]) {
        let mut rows: Vec<usize> = recent.iter().filter_map(|r| self.fonts.iter().position(|f| f.name == *r)).collect();
        self.recent = rows.len();
        rows.extend(0..self.fonts.len());
        self.rows = Arc::new(rows);
        (self.at, self.from) = (None, None);
    }

    /// The box's text was typed: show the fonts with it, the first one pointed at.
    fn typed(&mut self, text: String, recent: &[String]) {
        self.text = text;
        if self.text.trim().is_empty() {
            self.show_all(recent);
        } else {
            self.recent = 0;
            self.rows = Arc::new(find(&self.fonts, &self.text));
            self.at = (!self.rows.is_empty()).then_some(0);
        }
        self.by_key = self.at.is_some();
        self.reveal = (!self.rows.is_empty()).then_some((0, None));
    }

    /// The keys of the open list, taken before the box sees them.
    fn keys(&mut self, ctx: &Context) -> Option<End> {
        let (by, take, leave, tab) = ctx.input_mut(|i| {
            let mut n = |k| i.count_and_consume_key(Modifiers::NONE, k) as isize;
            let by = n(Key::ArrowDown) - n(Key::ArrowUp) + PAGE * (n(Key::PageDown) - n(Key::PageUp));
            // Tab goes on to the next field, with the font chosen by the keyboard
            (by, n(Key::Enter) > 0, n(Key::Escape) > 0, i.key_pressed(Key::Tab))
        });
        if by != 0 {
            if let Some(i) = step(self.at.or(self.from), by, self.rows.len()) {
                self.text = self.name(i).to_string();
                (self.at, self.by_key, self.reveal) = (Some(i), true, Some((i, None)));
                select_all(ctx, self.text.chars().count());
            }
        }
        match (leave, take, tab) {
            (true, ..) => Some(End::Leave),
            (_, true, _) => Some(End::Take),
            (_, _, true) => Some(if self.by_key { End::Take } else { End::Leave }),
            _ => None,
        }
    }

    /// Where a row starts, from the top of the list.
    fn top(&self, row: usize) -> f32 {
        row as f32 * ROW + if self.recent > 0 && row >= self.recent { LINE } else { 0.0 }
    }

    /// The list under the box `field` (over it when there is more room there): where it is, and
    /// whether a font was clicked.
    fn list(&mut self, ui: &Ui, id: Id, field: Rect, shown: &str) -> (Rect, bool) {
        let ctx = ui.ctx();
        let screen = ctx.content_rect();
        let room = (screen.bottom() - field.bottom()).max(field.top() - screen.top()) - 12.0;
        let (w, h) = (field.width().max(WIDTH).min(screen.width() - 16.0), HEIGHT.min(room).max(ROW * 2.0));
        let popup = Popup::new(id, ctx.clone(), field, ui.layer_id()).open_memory(None).close_behavior(PopupCloseBehavior::IgnoreClicks).width(w);
        let r = popup.show(|ui| {
            crate::menus::menu_style(ui);
            ui.set_width(w);
            // it is as high as its fonts need, also when more of them come back
            ui.set_max_height(h);
            if self.rows.is_empty() {
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("No matching fonts").color(theme::TEXT_DIM()));
                });
                ui.add_space(5.0);
                return false;
            }
            ScrollArea::vertical().id_salt("fonts").max_height(h).auto_shrink([false, true]).animated(false).show_viewport(ui, |ui, view| self.rows_in(ui, id, view, shown)).inner
        });
        r.map_or((Rect::NOTHING, false), |r| (r.response.rect, r.inner))
    }

    /// The rows in `view`, the part of the list on screen; whether one was clicked.
    fn rows_in(&mut self, ui: &mut Ui, id: Id, view: Rect, shown: &str) -> bool {
        let n = self.rows.len();
        ui.set_height(self.top(n));
        let (x, y) = (ui.max_rect().x_range(), ui.max_rect().top());
        let row = |o: &Open, i: usize| Rect::from_x_y_ranges(x, y + o.top(i)..=y + o.top(i) + ROW);
        // the list is about to scroll: these rows may not be the ones that stay on screen
        let moving = self.reveal.is_some();
        if let Some((i, at)) = self.reveal.filter(|_| !ui.is_sizing_pass()) {
            ui.scroll_to_rect(row(self, i), at);
            self.reveal = None;
        }
        let first = (((view.top() - LINE) / ROW).floor().max(0.0) as usize).min(n);
        let on_screen: Vec<(usize, Rect)> = (first..n).map(|i| (i, row(self, i))).take_while(|(_, r)| r.top() < y + view.bottom()).collect();
        let hits: Vec<egui::Response> = on_screen.iter().map(|(i, r)| ui.interact(*r, id.with(*i), Sense::click())).collect();

        // a pointer at rest doesn't take the row back from the arrow keys, which scroll the list
        // under it
        let (pos, scrolled) = ui.input(|i| (i.pointer.latest_pos(), i.smooth_scroll_delta().y != 0.0));
        let under = on_screen.iter().zip(&hits).find(|(_, h)| h.contains_pointer()).map(|((i, _), _)| *i);
        if under.is_some() && (self.pointer != pos || scrolled) {
            (self.at, self.by_key) = (under, false);
        } else if under.is_none() && self.over && !self.by_key {
            self.at = None;
        }
        self.over = under.is_some();
        self.pointer = pos;
        if let Some(i) = self.at {
            self.from = Some(i);
        }

        let samples = Samples::of(ui.ctx());
        let mut s = lock(&samples);
        s.renew(ui.ctx());
        let pictures: Vec<Option<Picture>> = on_screen.iter().map(|(i, _)| s.made.get(self.name(*i)).cloned().flatten()).collect();
        s.wanted = on_screen.iter().map(|(i, _)| self.fonts[self.rows[*i]].clone()).collect();
        let work = !moving && !s.busy && s.next().is_some();
        s.busy |= work;
        drop(s);
        if moving {
            ui.ctx().request_repaint();
        }
        if work {
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || make_samples(ctx, samples));
        }

        let p = ui.painter();
        for (((i, r), hit), picture) in on_screen.iter().zip(&hits).zip(&pictures) {
            let name = self.name(*i);
            let current = name.eq_ignore_ascii_case(shown);
            hit.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, current, name));
            if current || self.at == Some(*i) {
                p.rect_filled(*r, 0.0, if self.at == Some(*i) { theme::HOVER() } else { theme::PRESSED() });
            }
            if self.at == Some(*i) {
                p.rect_stroke(*r, 0.0, Stroke::new(1.0, if current { theme::pal().focus } else { theme::pal().hover_stroke }), egui::StrokeKind::Inside);
            }
            draw_name(p, *r, name, picture.as_ref());
        }
        if self.recent > 0 {
            let at = y + self.top(self.recent) - LINE / 2.0;
            p.hline(x, at.round_to_pixel_center(ui.pixels_per_point()), Stroke::new(1.0, theme::SEP()));
        }
        // a click goes to the row under it, whatever was pointed at before
        match on_screen.iter().zip(&hits).find(|(_, h)| h.clicked()) {
            Some(((i, _), _)) => {
                self.at = Some(*i);
                true
            }
            None => false,
        }
    }
}

/// Select the whole text of the box that has the keyboard, so that typing replaces it.
fn select_all(ctx: &Context, chars: usize) {
    use egui::text::{CCursor, CCursorRange};
    let Some(id) = ctx.memory(|m| m.focused()) else { return };
    let mut st = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(chars))));
    st.store(ctx, id);
}

/// `by` rows on from `at`, within the `n` there are; the first or the last one from nowhere.
fn step(at: Option<usize>, by: isize, n: usize) -> Option<usize> {
    let last = n.checked_sub(1)?;
    Some(match at {
        Some(i) => (i as isize + by).clamp(0, last as isize) as usize,
        None if by > 0 => 0,
        None => last,
    })
}

/// The fonts with `typed`, or every word of it, somewhere in one of their names; the names it
/// starts first.
fn find(fonts: &[ListedFont], typed: &str) -> Vec<usize> {
    let whole = squeeze(typed);
    let words: Vec<String> = typed.split_whitespace().map(squeeze).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return vec![];
    }
    let rank = |name: &str| {
        let n = squeeze(name);
        if n == whole {
            Some(0)
        } else if n.starts_with(&whole) {
            Some(1)
        } else if name.split_whitespace().any(|w| squeeze(w).starts_with(&words[0])) && words.iter().all(|w| n.contains(w)) {
            Some(2)
        } else {
            (n.contains(&whole) || words.iter().all(|w| n.contains(w))).then_some(3)
        }
    };
    let mut found: Vec<(u8, usize)> = fonts.iter().enumerate().filter_map(|(i, f)| std::iter::once(&f.name).chain(&f.also).filter_map(|n| rank(n)).min().map(|r| (r, i))).collect();
    found.sort();
    found.into_iter().map(|(_, i)| i).collect()
}

/// A font list `w` points wide that shows the font `shown` (nothing for several), with the
/// `recent` ones first. `id` is its own in the whole interface.
pub fn show(ui: &mut Ui, id: Id, shown: &str, recent: &[String], w: f32, enabled: bool, tip: &str) -> Picked {
    let enabled = enabled && ui.is_enabled();
    let ctx = ui.ctx().clone();
    let list = id.with("list");
    let (rect, resp) = ui.allocate_exact_size(vec2(w, fields::ROW), Sense::hover());
    let mut open = ctx.data(|d| d.get_temp::<Open>(id)).filter(|_| enabled && Popup::is_id_open(&ctx, list));
    let was_open = open.is_some();
    let mut end = open.as_mut().and_then(|o| o.keys(&ctx));
    // the arrow keys open it from the box
    let arrow = !was_open && ctx.memory(|m| m.has_focus(id)) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown) || i.consume_key(Modifiers::NONE, Key::ArrowUp));

    fields::frame(ui, rect, enabled);
    let button = Rect::from_min_max(pos2(rect.right() - 16.0, rect.top()), rect.max);
    let field = Rect::from_min_max(rect.min + vec2(4.0, 0.0), pos2(button.left() - 1.0, rect.bottom()));
    let color = if enabled { theme::TEXT() } else { theme::DISABLED() };
    let mut text = open.as_ref().map_or(shown, |o| &o.text).to_string();
    // without the filter egui takes the focus away at Escape before the list can close
    let filter = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, escape: was_open, tab: false };
    let edit = egui::TextEdit::singleline(&mut text).id(id).event_filter(filter).frame(egui::Frame::NONE).font(FontId::proportional(12.5)).text_color(color).interactive(enabled).margin(vec2(0.0, 0.0)).align(egui::Align2::LEFT_CENTER);
    let r = ui.place(field, edit);
    let b = ui.interact(button, id.with("button"), if enabled { Sense::click() } else { Sense::hover() });
    if enabled && b.hovered() {
        ui.painter().rect_filled(button.shrink(1.0), 2.0, theme::HOVER());
    }
    chevron(ui.painter(), button.center(), 3.5, color);

    if let Some(o) = &mut open {
        if r.changed() {
            o.typed(text, recent);
        } else if b.clicked() {
            end = Some(End::Leave);
        }
    } else if enabled {
        crate::widgets::select_all_on_key_focus(ui, &r, &text);
        if r.changed() || r.clicked() || b.clicked() || arrow {
            let mut o = Open::new(shown, recent);
            r.request_focus();
            if r.changed() {
                o.typed(text, recent);
            } else {
                select_all(&ctx, shown.chars().count());
            }
            Popup::open_id(&ctx, list);
            open = Some(o);
        }
    }

    let mut picked = Picked::default();
    let Some(mut o) = open else {
        if !tip.is_empty() {
            resp.on_hover_text(tip);
        }
        return picked;
    };
    if end.is_none() {
        let (popup, clicked) = o.list(ui, list, rect, shown);
        let pressed = ctx.input(|i| i.pointer.interact_pos().filter(|_| i.pointer.any_pressed()));
        if clicked {
            end = Some(End::Take);
        } else if was_open && pressed.is_some_and(|p| !rect.contains(p) && !popup.contains(p)) {
            end = Some(End::Leave);
        }
    }
    let font = o.at.map(|i| o.name(i).to_string());
    match end {
        Some(e) => {
            if e == End::Take {
                picked.chosen = font;
            }
            Popup::close_id(&ctx, list);
            ctx.data_mut(|d| d.remove::<Open>(id));
            // the keyboard goes back to the drawing (Tab has moved it on already)
            ctx.memory_mut(|m| m.surrender_focus(id));
            ctx.request_repaint();
        }
        None => {
            picked.pointed = font;
            // a press on the list takes the keyboard from the box
            crate::widgets::keep_focus(&r);
            ctx.data_mut(|d| d.insert_temp(id, o));
        }
    }
    picked
}

/// A font's name in the row `r`: in its own letters, or in the interface's until they are made.
/// A font that can't write its name keeps the interface's, with a few of its characters after it.
fn draw_name(p: &egui::Painter, r: Rect, name: &str, picture: Option<&Picture>) {
    let p = p.with_clip_rect(p.clip_rect().intersect(r));
    let base = r.left_top() + vec2(8.0, BASELINE);
    let right = r.right() - 10.0;
    let mut end = base.x;
    if picture.is_none_or(|x| !x.own) {
        let g = p.layout_job(crate::widgets::verbatim(name, theme::TEXT(), 12.5));
        end += g.size().x;
        p.galley(pos2(base.x, r.center().y - g.size().y / 2.0), g, theme::TEXT());
    }
    let Some(x) = picture else { return };
    if x.own {
        end = x.sample.draw(&p, base, theme::TEXT());
    } else {
        x.sample.draw(&p, pos2(end + 12.0, base.y), theme::TEXT_DIM());
    }
    // the name in the font's own language, where there is room
    if let Some(also) = x.also.as_ref().filter(|a| end + 14.0 + a.at.right() <= right) {
        also.draw(&p, pos2(right - also.at.right(), base.y), theme::TEXT_DIM());
    }
}

/// Text drawn in a font, white, to be tinted.
#[derive(Clone)]
struct Ink {
    texture: TextureHandle,
    /// Where it goes, from the start of the text on its baseline.
    at: Rect,
}

impl Ink {
    /// `path` as `fontsample` gives it: for a size of 1, y down, the baseline at 0.
    fn new(ctx: &Context, path: &BezPath) -> Option<Ink> {
        let ppp = ctx.pixels_per_point();
        let b = path.bounding_box();
        // smaller when it is too long, or too tall for a row
        let size = SIZE.min(NAME / b.x1.max(0.1) as f32).min((ROW - 3.0) / b.height().max(0.1) as f32);
        let k = (size * ppp) as f64;
        // a tall letter may not leave the row, which moves the baseline
        let (above, below) = (BASELINE as f64 - 1.5, (ROW - BASELINE) as f64 - 1.5);
        let dy = (-b.y0 * size as f64 - above).max(0.0) - (b.y1 * size as f64 - below).max(0.0);
        let (x0, y0) = ((b.x0 * k).floor() - 1.0, (b.y0 * k).floor() - 1.0);
        let (w, h) = (((b.x1 * k).ceil() + 1.0 - x0) as u32, ((b.y1 * k).ceil() + 1.0 - y0) as u32);
        let mut pm = tiny_skia::Pixmap::new(w.clamp(1, 4096), h.clamp(1, 512))?;
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(tiny_skia::Color::WHITE);
        let path = vector_render::to_sk_path(path)?;
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, vector_render::to_sk(Affine::translate((-x0, -y0)) * Affine::scale(k)), None);
        let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
        let texture = ctx.load_texture("font sample", img, egui::TextureOptions::LINEAR);
        let at = Rect::from_min_size(pos2(x0 as f32, y0 as f32) / ppp, vec2(pm.width() as f32, pm.height() as f32) / ppp).translate(vec2(0.0, (dy as f32).round_to_pixels(ppp)));
        Some(Ink { texture, at })
    }

    /// Draw it from `base`; where it ends.
    fn draw(&self, p: &egui::Painter, base: Pos2, color: Color32) -> f32 {
        let at = self.at.translate(base.round_to_pixels(p.pixels_per_point()).to_vec2());
        p.image(self.texture.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), color);
        at.right()
    }
}

/// A font's sample (`vector_core::fontsample`), drawn.
#[derive(Clone)]
struct Picture {
    sample: Ink,
    /// `sample` is the font's name.
    own: bool,
    also: Option<Ink>,
}

/// The samples of the fonts lists have shown. They are made on a thread of their own, for the
/// rows on screen only: reading a thousand fonts takes seconds.
#[derive(Default)]
struct Samples {
    /// By name; None for a font with nothing to show, or not made yet.
    made: HashMap<String, Option<Picture>>,
    wanted: Vec<ListedFont>,
    /// The thread is at work.
    busy: bool,
    /// What they were made for: the fonts (`fonts_version`) and the pixels of a point.
    of: (u64, u32),
}

/// Enough for a long scroll through the list; past it the ones off the screen go.
const KEPT: usize = 600;

fn lock(s: &Mutex<Samples>) -> MutexGuard<'_, Samples> {
    s.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Samples {
    fn of(ctx: &Context) -> Arc<Mutex<Samples>> {
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Samples>>>(Id::unique("font samples")).clone())
    }

    fn renew(&mut self, ctx: &Context) {
        let of = (vector_core::text::fonts_version(), ctx.pixels_per_point().to_bits());
        if self.of != of {
            self.of = of;
            self.made.clear();
        }
        if self.made.len() > KEPT {
            let on_screen = &self.wanted;
            self.made.retain(|n, _| on_screen.iter().any(|f| f.name == *n));
        }
    }

    fn next(&self) -> Option<&ListedFont> {
        self.wanted.iter().find(|f| !self.made.contains_key(&f.name))
    }
}

/// Make the samples wanted, until there are none left.
fn make_samples(ctx: Context, samples: Arc<Mutex<Samples>>) {
    /// A font that can't be read doesn't keep the others from being drawn, nor do rows that came on
    /// screen as the last one was done: the next frame starts the work again.
    struct Done(Arc<Mutex<Samples>>, Context);
    impl Drop for Done {
        fn drop(&mut self) {
            lock(&self.0).busy = false;
            self.1.request_repaint();
        }
    }
    let samples = Done(samples, ctx.clone());
    loop {
        let (font, of) = {
            let mut s = lock(&samples.0);
            let Some(f) = s.next().cloned() else { return };
            s.made.insert(f.name.clone(), None);
            (f, s.of)
        };
        let face = vector_core::text::fonts().lock().face_info(&font.name);
        let sample = face.and_then(|f| vector_core::fontsample::sample(&f, &font.name, &font.also));
        let picture = sample.and_then(|s| Some(Picture { sample: Ink::new(&ctx, &s.path)?, own: s.own, also: s.also.and_then(|a| Ink::new(&ctx, &a)) }));
        if picture.is_some() {
            let mut s = lock(&samples.0);
            if s.of == of {
                s.made.insert(font.name, picture);
            }
            drop(s);
            ctx.request_repaint();
        }
    }
}

/// How many fonts have been drawn, once those on screen are (for the tests: it goes on meanwhile).
#[cfg(test)]
pub fn samples_made(ctx: &Context) -> Option<usize> {
    let s = Samples::of(ctx);
    let s = lock(&s);
    (!s.busy && s.next().is_none()).then_some(s.made.len())
}

/// Whether the font `name` has been drawn (or tried).
#[cfg(test)]
pub fn sample_made(ctx: &Context, name: &str) -> bool {
    let s = Samples::of(ctx);
    let s = lock(&s);
    s.made.contains_key(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fonts() -> Vec<ListedFont> {
        let f = |name: &str, also: &[&str]| ListedFont { name: name.into(), also: also.iter().map(|a| a.to_string()).collect() };
        vec![f("Arial", &[]), f("Arial Narrow", &[]), f("Comic Sans MS", &[]), f("MS Gothic", &["ＭＳ ゴシック"]), f("Noto Sans", &[]), f("SimSun", &["宋体"]), f("Times New Roman", &[]), f("Yu Gothic UI", &["游ゴシック"])]
    }

    #[test]
    fn typing_finds_fonts_by_any_part_of_their_names() {
        let fonts = fonts();
        let names = |typed: &str| find(&fonts, typed).into_iter().map(|i| fonts[i].name.as_str()).collect::<Vec<_>>();
        assert_eq!(names("arial"), ["Arial", "Arial Narrow"]);
        // the names that start with it come first, then the words that do
        assert_eq!(names("n"), ["Noto Sans", "Arial Narrow", "Times New Roman", "Comic Sans MS", "SimSun"]);
        assert_eq!(names("narrow"), ["Arial Narrow"]);
        assert_eq!(names("sans"), ["Comic Sans MS", "Noto Sans"]);
        // words in any order, and no need for the spaces
        assert_eq!(names("roman times"), ["Times New Roman"]);
        assert_eq!(names("timesnew"), ["Times New Roman"]);
        // names in another language, and full-width letters
        assert_eq!(names("宋"), ["SimSun"]);
        assert_eq!(names("ゴシック"), ["MS Gothic", "Yu Gothic UI"]);
        assert_eq!(names("ms ゴ"), ["MS Gothic"]);
        assert!(names("zzz").is_empty() && names("!").is_empty());
    }

    #[test]
    fn the_arrow_keys_stay_in_the_list() {
        assert_eq!(step(None, 1, 5), Some(0));
        assert_eq!(step(None, -1, 5), Some(4));
        assert_eq!(step(Some(2), 1, 5), Some(3));
        assert_eq!(step(Some(4), 1, 5), Some(4));
        assert_eq!(step(Some(1), -PAGE, 5), Some(0));
        assert_eq!(step(Some(1), 1, 0), None);
    }

    #[test]
    fn recent_fonts_come_first_until_something_is_typed() {
        let fonts = Arc::new(fonts());
        let mut o = Open { fonts, rows: Default::default(), recent: 0, text: String::new(), at: None, by_key: false, from: None, reveal: None, over: false, pointer: None };
        let recent = ["Noto Sans".to_string(), "Gone".to_string(), "Arial".to_string()];
        o.show_all(&recent);
        // one that is no longer installed is left out
        assert_eq!((o.recent, o.name(0), o.name(1), o.name(2)), (2, "Noto Sans", "Arial", "Arial"));
        assert_eq!(o.rows.len(), 10);
        assert_eq!(o.top(2), 2.0 * ROW + LINE);
        o.typed("comic".into(), &recent);
        assert_eq!((o.recent, o.rows.len(), o.at.map(|i| o.name(i))), (0, 1, Some("Comic Sans MS")));
        o.typed("comicx".into(), &recent);
        assert_eq!((o.rows.len(), o.at), (0, None));
        o.typed(String::new(), &recent);
        assert_eq!((o.recent, o.rows.len(), o.at), (2, 10, None));
    }
}
