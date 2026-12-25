//! Command bars that don't fit (#182): the items that fit stay on the bar, and a "»" at its end
//! opens a flyout with the others, which work there as they do on the bar.
//!
//! How much room an item takes is known once it was drawn. A bar seen for the first time is drawn
//! whole and measured; when it doesn't fit it is drawn again in the same frame, so a cut bar is
//! never seen.

use crate::app::AnyVectorApp;
use crate::customize::Recorder;
use crate::theme;
use crate::ui::{Item, Kind};
use crate::widgets::chevron_right;
use egui::{vec2, Align, Align2, Context, Id, Key, LayerId, Layout, Margin, Modifiers, Order, Popup, Rect, Sense, Ui, Vec2};
use std::collections::HashMap;
use std::ops::Range;

/// The room of the "»" along its bar.
pub const MORE: f32 = 18.0;
/// The widest row of a flyout.
const ROW: f32 = 420.0;

/// The room an item of a bar takes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    /// Along the bar, with the gap after it.
    pub len: f32,
    /// Across the bar.
    pub across: f32,
    /// A separator, or an item that draws nothing.
    pub blank: bool,
}

impl Cell {
    /// The same but for rounding, which changes with the place on the screen.
    pub fn near(&self, o: &Cell) -> bool {
        self.blank == o.blank && (self.len - o.len).abs() < 0.1 && (self.across - o.across).abs() < 0.1
    }
}

/// How many of a bar's items show in `room`: all of them when they fit, else the ones that leave
/// `more` for the "»". A bar never ends with a separator before its "»".
pub fn fit(cells: &[Cell], room: f32, more: f32) -> usize {
    let len = |c: &[Cell]| c.iter().map(|c| c.len).sum::<f32>();
    let room = room + 0.1;
    if len(cells) <= room {
        return cells.len();
    }
    let used = cells.iter().rposition(|c| !c.blank).map_or(0, |i| i + 1);
    if len(&cells[..used]) <= room {
        return used;
    }
    let mut n = (0..used).take_while(|i| len(&cells[..=*i]) <= room - more).count();
    while n > 0 && cells[n - 1].blank {
        n -= 1;
    }
    n
}

/// The items `from` on, in rows of a flyout no wider than `width`. No row starts or ends with a
/// separator; an item wider than a row has one to itself.
pub fn rows(cells: &[Cell], from: usize, width: f32) -> Vec<Range<usize>> {
    let mut rows = vec![];
    let mut at = from;
    while let Some(k) = cells.get(at..).and_then(|c| c.iter().position(|c| !c.blank)) {
        let start = at + k;
        let mut x = cells[start].len;
        at = start + 1;
        while at < cells.len() && x + cells[at].len <= width {
            x += cells[at].len;
            at += 1;
        }
        let end = start + cells[start..at].iter().rposition(|c| !c.blank).map_or(0, |i| i + 1);
        rows.push(start..end);
    }
    rows
}

/// A flyout that is open.
#[derive(Clone, Copy)]
struct Open {
    place: &'static str,
    /// The [`Strip::look`] of its bar.
    look: u64,
    /// The last pass it was drawn in.
    seen: u64,
    /// The keyboard is in one of its fields.
    typing: bool,
    /// There was a click elsewhere: it closes as soon as that field has kept what was typed.
    leaving: bool,
}

#[derive(Clone, Default)]
struct State {
    /// The items of every bar seen, by [`Strip::look`].
    cells: HashMap<u64, Vec<Cell>>,
    /// The bar at each place (its look) and how many of its items show.
    shown: HashMap<&'static str, (u64, usize)>,
    /// The items up to the one with the keyboard on the bar at each place, in the last two passes.
    typing: HashMap<&'static str, [(u64, usize); 2]>,
    open: Option<Open>,
    /// Where each "»" was drawn.
    #[cfg(test)]
    more: HashMap<&'static str, (u64, Rect)>,
}

fn state<R>(ctx: &Context, f: impl FnOnce(&mut State) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<State>(Id::unique("bar_overflow"))))
}

fn layer(place: &str) -> LayerId {
    LayerId::new(Order::Foreground, Id::unique(("bar_flyout", place)))
}

/// The widget with the keyboard: its layer and place.
fn focus(ctx: &Context) -> Option<(LayerId, Rect)> {
    let id = ctx.memory(|m| m.focused())?;
    // (`read_response` takes the keyboard from a field on a click elsewhere, before the field has kept what was typed)
    ctx.viewport(|v| v.this_pass.widgets.get(id).or_else(|| v.prev_pass.widgets.get(id)).map(|w| (w.layer_id, w.rect)))
}

/// Whether the flyout of the bar at `place` is open; one left open by another bar there closes.
pub fn is_open(ctx: &Context, place: &'static str, look: u64) -> bool {
    let now = ctx.cumulative_pass_nr();
    state(ctx, |s| {
        if s.open.is_some_and(|o| o.place == place && (o.look != look || o.seen + 3 < now)) {
            s.open = None;
        }
        s.open.is_some_and(|o| o.place == place)
    })
}

/// Closes the flyout of the bar at `place`: nothing is hidden there any more.
pub fn close(ctx: &Context, place: &'static str) {
    state(ctx, |s| {
        if s.open.is_some_and(|o| o.place == place) {
            s.open = None;
        }
    });
}

/// Escape leaves the field of an open flyout, then closes the flyout, and does nothing else.
pub fn escape(ctx: &Context) {
    let now = ctx.cumulative_pass_nr();
    let Some(o) = state(ctx, |s| s.open).filter(|o| o.seen + 3 >= now) else { return };
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) && !o.typing {
        state(ctx, |s| s.open = None);
    }
}

/// The "»" at the end of the bar at `place`; a click opens and closes its flyout. `mark`: what is
/// in use is in there.
pub fn more_button(ui: &mut Ui, place: &'static str, look: u64, size: Vec2, mark: bool) -> (Rect, bool) {
    let mut open = is_open(ui.ctx(), place, look);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, "More items"));
    if r.clicked() {
        let (seen, mouse) = (ui.ctx().cumulative_pass_nr(), ui.input(|i| i.pointer.any_click()));
        open = state(ui.ctx(), |s| {
            match &mut s.open {
                // (also the flyout of a bar that is drawn after this one)
                Some(o) if o.typing && mouse => o.leaving = true,
                o => *o = (!open).then_some(Open { place, look, seen, typing: false, leaving: false }),
            }
            s.open.is_some_and(|o| o.place == place)
        });
    }
    let p = ui.painter();
    if open || mark {
        p.rect_filled(rect.shrink(1.0), 2.0, theme::PRESSED());
    } else if r.hovered() {
        p.rect_filled(rect.shrink(1.0), 2.0, theme::HOVER());
    }
    for x in [-2.0, 2.0] {
        chevron_right(p, rect.center() + vec2(x, 0.0), 3.0, theme::TEXT());
    }
    #[cfg(test)]
    {
        let now = ui.ctx().cumulative_pass_nr();
        state(ui.ctx(), |s| s.more.insert(place, (now, rect)));
    }
    if !open {
        r.on_hover_text("More items");
    }
    (rect, open)
}

/// What a flyout shows below its items, and how high it is.
pub type Foot = (f32, fn(&mut AnyVectorApp, &mut Ui));

/// The open flyout of the bar at `place`, below its "»" or (`right`) to its right. `content`
/// draws its items, which scroll in a low window, and says whether to close it; `foot` always
/// shows.
pub fn flyout(app: &mut AnyVectorApp, ctx: &Context, place: &'static str, more: Rect, right: bool, foot: Option<Foot>, content: impl FnOnce(&mut AnyVectorApp, &mut Ui) -> bool) {
    let layer = layer(place);
    // a press outside closes it, but not one on a list that one of its fields opened, nor one that
    // drags an item of the bar (Alt+drag), which can be dropped in here
    let lists = Popup::is_any_open(ctx);
    let press = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }).filter(|_| !crate::customize::dragging(ctx));
    let outside = press.is_some_and(|p| !more.contains(p) && !ctx.layer_id_at(p).is_some_and(|l| l == layer || lists && l.order >= Order::Foreground));
    let window = ctx.content_rect();
    let (pivot, at, room) = if right {
        (Align2::LEFT_BOTTOM, more.right_bottom() + vec2(5.0, 0.0), window.height() - 24.0)
    } else {
        (Align2::RIGHT_TOP, more.right_bottom() + vec2(0.0, 5.0), window.bottom() - more.bottom() - 24.0)
    };
    let size = || ctx.memory(|m| m.area_rect(layer.id)).map_or(Vec2::ZERO, |r| r.size());
    let before = size();
    let done = egui::Area::new(layer.id)
        .order(layer.order)
        .pivot(pivot)
        .fixed_pos(at)
        .show(ctx, |ui| {
            // an area gives its content the size it had last time
            ui.set_max_size(window.size());
            let frame = egui::Frame::popup(ui.style()).fill(theme::BAR()).inner_margin(Margin::same(4));
            frame.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let room = room - foot.map_or(0.0, |(h, _)| h + 2.0);
                let done = egui::ScrollArea::vertical().max_height(room.max(60.0)).show(ui, |ui| content(app, ui)).inner;
                if let Some((_, foot)) = foot {
                    foot(app, ui);
                }
                done
            })
            .inner
        })
        .inner;
    if (size() - before).length() > 0.5 {
        // it was placed by the size it had before: draw it again where it belongs
        ctx.request_discard("command bar flyout of another size");
    }
    // a field keeps what was typed when a click elsewhere ends, not when it begins, and after a dialog opened
    let typing = focus(ctx).is_some_and(|(l, _)| l == layer);
    let leaving = outside || state(ctx, |s| s.open.is_some_and(|o| o.leaving));
    let close = done || !typing && (leaving || app.dialogs.any_modal_open());
    let leaving = leaving && ctx.input(|i| i.pointer.any_down());
    let seen = ctx.cumulative_pass_nr();
    state(ctx, |s| {
        s.open = match s.open {
            Some(o) if o.place == place && !close => Some(Open { seen, typing, leaving, ..o }),
            Some(o) if o.place == place => None,
            other => other,
        }
    });
}

/// Draws an item of this kind, and measures the room it takes.
pub fn measured(ui: &mut Ui, kind: Kind, draw: impl FnOnce(&mut Ui)) -> (Rect, Cell) {
    let x = ui.cursor().left();
    let r = ui.scope(draw).response.rect;
    (r, Cell { len: ui.cursor().left() - x, across: r.height(), blank: kind == Kind::Separator || r.width() < 1.0 })
}

/// Draws the items `from` on in the rows of a flyout, `width` wide where the window has the room.
pub fn draw_rows(ui: &mut Ui, cells: &[Cell], from: usize, gap: f32, width: f32, mut draw: impl FnMut(&mut Ui, usize)) {
    ui.spacing_mut().item_spacing = vec2(gap, 2.0);
    let width = width.min(ui.ctx().content_rect().width() - 24.0);
    for row in rows(cells, from, width) {
        let len = cells[row.clone()].iter().map(|c| c.len).sum();
        // a separator is as high as its row
        let across = cells[row.clone()].iter().filter(|c| !c.blank).fold(0.0, |a: f32, c| a.max(c.across));
        ui.allocate_ui_with_layout(vec2(len, across), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_height(across);
            row.for_each(|i| draw(ui, i));
        });
    }
}

/// A docked bar.
pub struct Strip<'a> {
    /// Where the bar is docked.
    pub place: &'static str,
    /// The bar's key (`crate::customize`).
    pub key: &'a str,
    /// What the bar draws.
    pub items: &'a [&'static Item],
    /// How many of the items are the bar's own, which the user can move; the rest follow them.
    pub own: usize,
    /// Another number when the items take other room: another bar, style, language, font or scale.
    pub look: u64,
    /// The room needed after the bar, 0 when nothing follows it.
    pub tail: f32,
    /// How much of that room is blank at its end: it may be cut when every item shows then.
    pub spare: f32,
}

impl Strip<'_> {
    /// Draws the bar; `draw` draws one item by its place in [`Self::items`].
    pub fn show(&self, app: &mut AnyVectorApp, ui: &mut Ui, draw: &dyn Fn(&mut AnyVectorApp, &mut Ui, usize)) {
        let ctx = ui.ctx().clone();
        let n = self.items.len();
        let area = ui.max_rect().intersect(ui.clip_rect());
        let gap = ui.spacing().item_spacing.x;
        // the gap after the last item is of no use at the window's edge
        let room = area.right() - ui.cursor().left() - if self.tail > 0.0 { self.tail } else { -gap };
        let more = MORE + gap;
        let known = state(&ctx, |s| s.cells.get(&self.look).cloned()).filter(|c| c.len() == n);
        let new = known.is_none();
        let mut cells = known.unwrap_or_else(|| vec![Cell::default(); n]);
        let (start, layer) = (ui.cursor().left(), ui.layer_id());
        let count = |cells: &[Cell]| self.count(&ctx, cells, self.fit(cells, room, more), start, area, layer);
        let shown = if new { n } else { count(&cells) };
        state(&ctx, |s| s.shown.insert(self.place, (self.look, shown)));
        let mut rec = Recorder::new(app, ui, self.key, self.own, area, false, false);
        for (i, cell) in cells.iter_mut().enumerate().take(shown) {
            self.cell(app, ui, &mut rec, cell, i, draw);
        }
        rec.finish(&ctx);
        let now = count(&cells);
        if now < shown {
            // a new bar was measured, or an item grew: draw it again as it should be
            ctx.request_discard("command bar wider than the window");
        }
        if now != shown {
            ctx.request_repaint();
        }
        if cells[shown..].iter().all(|c| c.blank) {
            close(&ctx, self.place);
        } else {
            let x = area.right() - MORE - if self.tail > 0.0 { self.tail + gap } else { 0.0 };
            ui.add_space((x - ui.cursor().left()).max(0.0));
            let (rect, open) = more_button(ui, self.place, self.look, vec2(MORE, 26.0), false);
            if open {
                let known = cells.clone();
                flyout(app, &ctx, self.place, rect, false, None, |app, ui| {
                    let mut done = false;
                    let mut rec = Recorder::new(app, ui, self.key, self.own, ui.clip_rect(), false, false);
                    draw_rows(ui, &known, shown, gap, ROW, |ui, i| {
                        let before = app.pending.len();
                        self.cell(app, ui, &mut rec, &mut cells[i], i, draw);
                        // a command closes the flyout, as it closes a menu; a value, a list or an
                        // option that is switched leaves it open
                        done |= app.pending.len() > before && matches!(self.items[i].kind, Kind::Button | Kind::ButtonFlyout | Kind::Flyout | Kind::ToolFlyout);
                    });
                    rec.finish(ui.ctx());
                    done
                });
            }
        }
        state(&ctx, |s| s.cells.insert(self.look, cells));
    }

    fn fit(&self, cells: &[Cell], room: f32, more: f32) -> usize {
        let all = cells.len();
        if fit(cells, room + self.spare, more) == all {
            all
        } else {
            fit(cells, room, more)
        }
    }

    /// How many items show, when `best` is what fits. No item comes back from the flyout while a
    /// field or list of the bar or the flyout is in use, and the field with the keyboard keeps its
    /// place even in a window made narrower: what was typed in it would be lost. When another field
    /// took the keyboard, it hands that over as it is drawn the next time.
    fn count(&self, ctx: &Context, cells: &[Cell], best: usize, start: f32, area: Rect, bar: LayerId) -> usize {
        let Some((look, n)) = state(ctx, |s| s.shown.get(self.place).copied()) else { return best };
        if look != self.look {
            return best;
        }
        let focus = focus(ctx);
        // the items up to the one on the bar with the keyboard
        let typing = focus.filter(|(l, r)| *l == bar && area.y_range().contains(r.center().y) && r.center().x > start).map(|(_, r)| {
            let mut x = start;
            let at = cells.iter().take(n).position(|c| {
                x += c.len;
                r.center().x < x
            });
            at.map_or(0, |i| i + 1)
        });
        let (typing, now) = (typing.unwrap_or(0), ctx.cumulative_pass_nr());
        let keep = state(ctx, |s| {
            let [last, before] = s.typing.entry(self.place).or_default();
            if last.0 != now {
                *before = std::mem::replace(last, (now, 0));
            }
            last.1 = last.1.max(typing);
            last.1.max(if before.0 + 1 == now { before.1 } else { 0 })
        });
        if keep > typing {
            ctx.request_repaint();
        }
        let busy = keep > 0 || focus.is_some_and(|(l, _)| l == layer(self.place)) || Popup::is_any_open(ctx) || is_open(ctx, self.place, self.look) || ctx.input(|i| i.pointer.any_down());
        if busy {
            best.min(n).max(keep)
        } else {
            best
        }
    }

    fn cell(&self, app: &mut AnyVectorApp, ui: &mut Ui, rec: &mut Recorder, cell: &mut Cell, i: usize, draw: &dyn Fn(&mut AnyVectorApp, &mut Ui, usize)) {
        let (r, now) = measured(ui, self.items[i].kind, |ui| draw(app, ui, i));
        if i < self.own {
            rec.item(ui.ctx(), i, r, self.items[i].id);
        }
        if !ui.is_sizing_pass() {
            *cell = now;
        }
    }
}

/// The "»" of the bar at `place`, when it was drawn in the last pass.
#[cfg(test)]
pub fn drawn_more(ctx: &Context, place: &str) -> Option<Rect> {
    let now = ctx.cumulative_pass_nr();
    state(ctx, |s| s.more.get(place).filter(|(n, _)| n + 1 >= now).map(|(_, r)| *r))
}

/// The open flyout of the bar at `place`.
#[cfg(test)]
pub fn drawn_flyout(ctx: &Context, place: &'static str) -> Option<Rect> {
    let open = state(ctx, |s| s.open.is_some_and(|o| o.place == place));
    open.then(|| ctx.memory(|m| m.area_rect(layer(place).id))).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(lens: &[f32]) -> Vec<Cell> {
        // a negative length is a separator
        lens.iter().map(|l| Cell { len: l.abs(), across: 30.0, blank: *l <= 0.0 }).collect()
    }

    #[test]
    fn items_that_fit() {
        let bar = cells(&[30.0, 30.0, -10.0, 50.0, -10.0, 20.0, 20.0]);
        // everything fits, up to the last point
        assert_eq!(fit(&bar, 500.0, 20.0), 7);
        assert_eq!(fit(&bar, 170.0, 20.0), 7);
        // one point less: the "»" needs room too, and no separator is left before it
        assert_eq!(fit(&bar, 169.0, 20.0), 4);
        assert_eq!(fit(&bar, 140.0, 20.0), 4);
        assert_eq!(fit(&bar, 139.0, 20.0), 2);
        assert_eq!(fit(&bar, 60.0, 20.0), 1);
        // not even the first
        assert_eq!(fit(&bar, 49.0, 20.0), 0);
        assert_eq!(fit(&bar, -30.0, 20.0), 0);
        assert_eq!(fit(&[], 0.0, 20.0), 0);
    }

    /// Separators and empty items at the end of a bar need no "»".
    #[test]
    fn separators_at_the_end_need_no_room() {
        let bar = cells(&[30.0, 30.0, -10.0, 0.0, -10.0]);
        assert_eq!(fit(&bar, 80.0, 20.0), 5);
        assert_eq!(fit(&bar, 60.0, 20.0), 2);
        assert!(bar[2..].iter().all(|c| c.blank), "nothing to show in a flyout");
        assert_eq!(fit(&cells(&[-10.0, -10.0]), 5.0, 20.0), 0);
    }

    /// A wider window never shows fewer items.
    #[test]
    fn more_room_shows_more() {
        let bar = cells(&[30.0, -10.0, 84.0, 14.0, -10.0, 0.0, 120.0, 30.0, 30.0, -10.0, 96.0]);
        let mut last = 0;
        for w in 0..600 {
            let n = fit(&bar, w as f32, 20.0);
            assert!(n >= last, "{w}");
            let len: f32 = bar[..n].iter().map(|c| c.len).sum();
            assert!(n == 0 || len <= w as f32 + 0.2, "{w}: {len}");
            last = n;
        }
        assert_eq!(last, bar.len());
    }

    #[test]
    fn rows_of_a_flyout() {
        let bar = cells(&[30.0, -10.0, 30.0, 30.0, -10.0, 30.0, 30.0, 200.0, -10.0]);
        // from a separator on: it doesn't start the row; the last one doesn't end it
        assert_eq!(rows(&bar, 1, 1000.0), vec![2..8]);
        // two rows cut at the separator, then an item wider than a row
        assert_eq!(rows(&bar, 1, 70.0), vec![2..4, 5..7, 7..8]);
        assert_eq!(rows(&bar, 1, 5.0), vec![2..3, 3..4, 5..6, 6..7, 7..8]);
        assert_eq!(rows(&bar, 8, 100.0), Vec::<Range<usize>>::new());
        assert_eq!(rows(&bar, 9, 100.0), Vec::<Range<usize>>::new());
        // every item is in exactly one row
        for w in [0.0, 31.0, 65.0, 100.0, 250.0] {
            let seen: Vec<usize> = rows(&bar, 0, w).into_iter().flatten().filter(|i| !bar[*i].blank).collect();
            assert_eq!(seen, vec![0, 2, 3, 5, 6, 7], "{w}");
        }
    }
}
