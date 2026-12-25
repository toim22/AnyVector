//! The frame of every dialog: how large it shows, the area of its body and the row of buttons at the bottom.
//! No child that takes too much room can push that row out of sight, and a dialog larger than the program's
//! window shrinks to it, with a body that scrolls above the row (issue 196).

use crate::theme;
use egui::{pos2, vec2, Align, Id, Layout, Rect, Sense, Stroke, Ui, UiBuilder, UiStackInfo, Vec2};

/// Kept free around a dialog that shrinks to the program's window.
const MARGIN: f32 = 8.0;
/// Between a scrolled body and the row at the bottom; a line runs through the middle.
const GAP: f32 = 11.0;
const TAG: &str = "dialog_frame";

/// The body of the dialog a `Ui` is in. `ui.max_rect()` doesn't tell: it grows with a child that takes too much room.
#[derive(Clone, Copy)]
struct Body {
    id: Id,
    area: Rect,
}

/// The size a dialog made for `size` shows at.
pub fn shown_size(ctx: &egui::Context, size: Vec2) -> Vec2 {
    let room = ctx.content_rect().size() - vec2(MARGIN, MARGIN) * 2.0;
    let bar = ctx.global_style().spacing.scroll.allocated_width();
    let mut s = size.min(room);
    // the scroll bar beside or under the body, not over it
    if s.y < size.y {
        s.x = (size.x + bar).min(room.x);
    }
    if s.x < size.x {
        s.y = (size.y + GAP + bar).min(room.y);
    }
    s
}

/// Runs a dialog's body, made for `size`, in `area`. Its `Ui` reports nothing back, so the frame keeps its size.
pub fn body<R>(ui: &mut Ui, id: Id, area: Rect, size: Vec2, add: impl FnOnce(&mut Ui) -> R) -> R {
    let info = UiStackInfo::default().with_tag_value(TAG, Body { id, area });
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area).ui_stack_info(info));
    ui.set_clip_rect(area.expand(2.0));
    // the same id scrolled or not: a field being typed in goes on when the program's window changes size
    let made = |rect: Rect| UiBuilder::new().scope_id(id.with("body")).max_rect(rect);
    if area.width() > size.x - 1.0 && area.height() > size.y - 1.0 {
        return add(&mut ui.new_child(made(area)));
    }
    // the row at the bottom, as tall as in the last frame
    let row = ui.data_mut(|d| d.remove_temp::<f32>(row_id(id))).unwrap_or(24.0);
    let view = Rect::from_min_max(area.min, pos2(area.right(), area.bottom() - if row > 0.0 { row + GAP } else { 0.0 }));
    if row > 0.0 {
        ui.painter().hline(area.x_range(), view.bottom() + GAP / 2.0, Stroke::new(1.0, theme::SEP()));
    }
    let mut outer = ui.new_child(UiBuilder::new().max_rect(view));
    let out = egui::ScrollArea::both()
        .id_salt("dialog_body")
        .auto_shrink(false)
        .show(&mut outer, |ui| {
            let full = Rect::from_min_size(ui.max_rect().min, size);
            let mut inner = ui.new_child(made(full));
            let out = add(&mut inner);
            // the place the row has in a dialog that fits stays out of the scrolled part
            let used = full.with_max_y(full.bottom() - row).union(inner.min_rect());
            ui.allocate_rect(used, Sense::hover());
            out
        })
        .inner;
    let now = ui.data_mut(|d| *d.get_temp_mut_or(row_id(id), 0.0_f32));
    if now != row {
        ui.ctx().request_repaint();
    }
    out
}

fn row_id(id: Id) -> Id {
    id.with("bottom_row")
}

/// The lowest `height` points of the dialog, for its buttons: always inside the frame, and outside the part that scrolls.
pub fn footer<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    add(&mut footer_ui(ui, height))
}

/// The `Ui` of `footer`.
pub fn footer_ui(ui: &mut Ui, height: f32) -> Ui {
    let body = ui.stack().iter().find_map(|s| s.tags().get_downcast::<Body>(TAG).copied());
    let area = body.map_or(ui.max_rect(), |b| b.area);
    if let Some(b) = body {
        ui.data_mut(|d| {
            let h = d.get_temp_mut_or(row_id(b.id), 0.0_f32);
            *h = h.max(height);
        });
    }
    let rect = Rect::from_min_max(pos2(area.left(), area.bottom() - height), area.right_bottom());
    let mut row = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
    row.set_clip_rect(area.expand(2.0));
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::{ok_cancel_plain, window};
    use egui_kittest::{kittest::Queryable, Harness};

    /// What was clicked, and which of the body's settings were in sight in the last frame.
    #[derive(Default)]
    struct Seen {
        ok: bool,
        cancel: bool,
        settings: Vec<bool>,
    }

    /// A dialog made for `size` in a program window of `screen`: a child of `child` points that takes its room at once, ten
    /// settings of 30 points each, then OK and Cancel.
    fn dialog(screen: Vec2, size: Vec2, child: Vec2) -> Harness<'static, Seen> {
        let mut h = Harness::builder().with_accessibility_check(false).with_size(screen).build_ui_state(
            move |ui, seen: &mut Seen| {
                let ctx = ui.ctx().clone();
                let ((ok, cancel), _) = window(&ctx, "frame_test", "Frame", size, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.allocate_exact_size(child, Sense::hover());
                    seen.settings = (0..10).map(|_| ui.allocate_exact_size(vec2(100.0, 30.0), Sense::hover()).0.intersects(ui.clip_rect())).collect();
                    ok_cancel_plain(ui, true)
                });
                seen.ok |= ok;
                seen.cancel |= cancel;
            },
            Seen::default(),
        );
        h.run_steps(4);
        h
    }

    fn frame(h: &Harness<'_, Seen>) -> Rect {
        h.ctx.memory(|m| m.area_rect(Id::unique(("dlg", "frame_test")))).unwrap()
    }

    fn click(h: &mut Harness<'_, Seen>, label: &str) {
        let at = h.get_by_label(label).rect().center();
        for pressed in [true, false] {
            h.input_mut().events.push(egui::Event::PointerMoved(at));
            h.input_mut().events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
            h.step();
        }
    }

    /// Both buttons are inside the frame, the frame inside the window, and a click reaches each of them.
    fn buttons_work(h: &mut Harness<'_, Seen>, what: &str) {
        let (f, screen) = (frame(h), h.ctx.content_rect());
        assert!(screen.contains_rect(f), "{what}: {f:?} in {screen:?}");
        for label in ["OK", "Cancel"] {
            let r = h.get_by_label(label).rect();
            assert!(f.contains_rect(r), "{what}: {label} at {r:?} in {f:?}");
            click(h, label);
        }
        assert!(h.state().ok && h.state().cancel, "{what}: a click did not reach its button");
    }

    #[test]
    fn a_child_that_takes_too_much_room_leaves_the_buttons_in_sight() {
        let (screen, size) = (vec2(1600.0, 900.0), vec2(500.0, 460.0));
        for child in [vec2(100.0, 20.0), vec2(900.0, 20.0), vec2(100.0, 2000.0), vec2(3000.0, 3000.0)] {
            let mut h = dialog(screen, size, child);
            // it neither grows with the child nor moves
            let f = frame(&h);
            assert!((f.size() - size).length() < 3.0 && (f.center() - screen.to_pos2() / 2.0).length() < 2.0, "{child:?}: {f:?}");
            buttons_work(&mut h, &format!("a child of {child:?}"));
        }
    }

    /// A field being typed in goes on when the program's window becomes too small for the dialog, and large again.
    #[test]
    fn typing_goes_on_when_the_window_changes_size() {
        let mut h = Harness::builder().with_accessibility_check(false).with_size(vec2(800.0, 600.0)).build_ui_state(
            |ui, text: &mut String| {
                let ctx = ui.ctx().clone();
                window(&ctx, "frame_test", "Frame", vec2(500.0, 400.0), |ui| ui.horizontal(|ui| ui.text_edit_singleline(text)));
            },
            String::new(),
        );
        h.run_steps(3);
        h.get_by_role(egui::accesskit::Role::TextInput).focus();
        h.run_steps(2);
        for (height, typed) in [(600.0, "a"), (300.0, "b"), (600.0, "c")] {
            h.set_size(vec2(800.0, height));
            h.run_steps(3);
            h.input_mut().events.push(egui::Event::Text(typed.into()));
            h.run_steps(2);
        }
        assert_eq!(h.state(), "abc");
    }

    #[test]
    fn a_dialog_larger_than_the_window_shrinks_and_its_body_scrolls() {
        let size = vec2(500.0, 400.0);
        for screen in [vec2(800.0, 300.0), vec2(300.0, 800.0), vec2(320.0, 240.0)] {
            let mut h = dialog(screen, size, vec2(480.0, 20.0));
            let what = format!("a window of {screen:?}");
            let ends = |h: &Harness<'_, Seen>| (h.state().settings[0], h.state().settings[9]);
            if screen.y < size.y {
                assert_eq!(ends(&h), (true, false), "{what}");
                // the wheel over the body brings the last setting up; the buttons stay where they are
                let cancel = h.get_by_label("Cancel").rect();
                let middle = frame(&h).center();
                h.input_mut().events.push(egui::Event::PointerMoved(middle));
                h.step();
                h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -1000.0), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown });
                h.run_steps(20);
                assert_eq!(ends(&h), (false, true), "{what}, scrolled down");
                assert_eq!(h.get_by_label("Cancel").rect(), cancel, "{what}: the buttons scrolled with the body");
            } else {
                assert_eq!(ends(&h), (true, true), "{what}: only the width is short");
            }
            buttons_work(&mut h, &what);
        }
    }
}
