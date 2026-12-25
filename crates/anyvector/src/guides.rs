//! Guidelines on the canvas (#176, #190): the one selection that the canvas, the property bar, the
//! Guidelines docker and the Options page share, and what can be done with it. The guidelines of
//! the page and of the master page count the same; a locked one can be selected and unlocked,
//! nothing more.
//!
//! With the Pick tool a click selects a guideline (Shift adds it), a second click shows its
//! rotation handles and the center it turns around, and a drag moves or turns the selected ones.
//! The document changes when the drag ends, in one undo step; until then [`shown`] tells how the
//! guidelines look. The geometry is in `vector_core::guide`.

use crate::app::AnyVectorApp;
use crate::commands::OptionsPage;
use crate::docview::DocView;
use crate::settings::Settings;
use crate::tools::{Drag, ToolState};
use egui::{CursorIcon, Painter, Pos2, Shape, Stroke};
use kurbo::{Point, Vec2};
use std::hash::{Hash, Hasher};
use vector_core::{Color, Document, Guide, GuideKind};

/// How near (pixels) the pointer has to be to a line, a rotation handle and the center.
const LINE_REACH: f32 = 3.0;
const HANDLE_REACH: f32 = 8.0;
const CENTER_REACH: f32 = 7.0;
/// How far the rotation handles are from the ends of the part of the line in view.
const HANDLE_INSET: f32 = 24.0;

/// A guideline: its place in the list of the page with this id, or of the master page (`None`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct GuideRef {
    pub page: Option<u64>,
    pub index: usize,
}

/// The guidelines selected in a view of a document.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct GuideSel {
    pub items: Vec<GuideRef>,
    /// A second click showed the rotation handles.
    pub rotate: bool,
    /// The center of rotation, once it was moved (see [`center`]).
    pub center: Option<Point>,
    /// How many guidelines the document had: with more or fewer, `items` may be other ones.
    of: usize,
}

/// What a drag of a guideline does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grab {
    /// A new guideline comes out of a ruler.
    New { vertical: bool },
    /// The selected ones move as far as the pointer went from `from`.
    Move { from: Point },
    /// The selected ones turn around `center`; `guide` is the one whose handle is dragged.
    Turn { guide: GuideRef, center: Point, from: Point },
    /// Their center of rotation goes to the pointer.
    Center,
}

/// What the pointer is over.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Over {
    /// A rotation handle of this selected guideline.
    Handle(GuideRef),
    /// The center of rotation of the selected ones.
    Center,
    Line(GuideRef),
}

// ------------------------------------------------------------------------------ the guidelines

fn list(doc: &Document, page: Option<u64>) -> Option<&Vec<Guide>> {
    match page {
        Some(id) => doc.pages.iter().find(|p| p.id == id).map(|p| &p.guides),
        None => Some(&doc.master_guides),
    }
}

fn list_mut(doc: &mut Document, page: Option<u64>) -> Option<&mut Vec<Guide>> {
    match page {
        Some(id) => doc.pages.iter_mut().find(|p| p.id == id).map(|p| &mut p.guides),
        None => Some(&mut doc.master_guides),
    }
}

pub fn get(doc: &Document, r: GuideRef) -> Option<&Guide> {
    list(doc, r.page)?.get(r.index)
}

/// The guidelines shown with the current page: its own, then those of the master page.
pub fn all(d: &DocView) -> impl Iterator<Item = (GuideRef, &Guide)> + '_ {
    let page = d.page_ref();
    let own = page.guides.iter().enumerate().map(|(index, g)| (GuideRef { page: Some(page.id), index }, g));
    own.chain(d.doc.master_guides.iter().enumerate().map(|(index, g)| (GuideRef { page: None, index }, g)))
}

fn count(doc: &Document) -> usize {
    doc.pages.iter().map(|p| p.guides.len()).sum::<usize>() + doc.master_guides.len()
}

// -------------------------------------------------------------------------------- the selection

/// The places of the selected guidelines. None while objects are selected: the one selection
/// takes the place of the other.
fn places(d: &DocView) -> impl Iterator<Item = GuideRef> + '_ {
    let page = d.page_ref().id;
    let there = d.selection.is_empty() && d.guide_sel.of == count(&d.doc);
    d.guide_sel.items.iter().copied().filter(move |r| there && r.page.is_none_or(|p| p == page))
}

/// The guidelines selected.
pub fn selected(d: &DocView) -> Vec<(GuideRef, Guide)> {
    places(d).filter_map(|r| Some((r, get(&d.doc, r)?.clone()))).collect()
}

pub fn is_selected(d: &DocView, r: GuideRef) -> bool {
    places(d).any(|x| x == r)
}

/// Whether guidelines are selected, and one of them can be changed.
pub fn unlocked(d: &DocView) -> bool {
    selected(d).iter().any(|(_, g)| !g.locked)
}

/// Select a guideline. `add` (Shift) adds it, or takes it off when it is selected already.
pub fn select(d: &mut DocView, r: GuideRef, add: bool) {
    let mut items: Vec<GuideRef> = if add { places(d).collect() } else { vec![] };
    if items.contains(&r) {
        items.retain(|x| *x != r);
    } else {
        items.push(r);
    }
    select_these(d, items);
}

/// Make these the selected guidelines (picked in the Options page).
pub fn set_selection(d: &mut DocView, items: Vec<GuideRef>) {
    if items.is_empty() {
        clear(d);
    } else if !places(d).eq(items.iter().copied()) {
        select_these(d, items);
    }
}

fn select_these(d: &mut DocView, items: Vec<GuideRef>) {
    d.guide_sel = GuideSel { items, of: count(&d.doc), ..Default::default() };
    d.selection.clear();
    d.node_sel.clear();
    d.seg_sel = None;
    d.shadow_sel = None;
    d.rotate_mode = false;
}

/// Edit ▸ Select All ▸ Guidelines.
pub fn select_all(d: &mut DocView) {
    let items = all(d).map(|(r, _)| r).collect();
    select_these(d, items);
}

/// Forget the guidelines that are gone or on another page, and all of them once an object is
/// selected.
pub fn tidy(d: &mut DocView) {
    if d.guide_sel != GuideSel::default() && selected(d).is_empty() {
        clear(d);
    }
}

pub fn clear(d: &mut DocView) {
    d.guide_sel = Default::default();
}

/// The one the property bar and the docker show: the first selected one that can be changed, or
/// the first.
pub fn lead(sel: &[(GuideRef, Guide)]) -> Option<&(GuideRef, Guide)> {
    sel.iter().find(|(_, g)| !g.locked).or(sel.first())
}

/// The point the selected guidelines turn around: where it was moved to, or the middle of the page
/// (for one guideline the point of the line nearest to it), as CorelDRAW has it.
pub fn center(d: &DocView) -> Option<Point> {
    center_of(d, &selected(d))
}

/// [`center`] for the selected guidelines as the drag in progress shows them (`sel`): a turn goes
/// around the center it started with.
pub fn center_now(d: &DocView, ts: &ToolState, sel: &[(GuideRef, Guide)]) -> Option<Point> {
    match &ts.drag {
        Drag::Guide(Grab::Turn { center, .. }) => Some(*center),
        _ => center_of(d, sel),
    }
}

fn center_of(d: &DocView, sel: &[(GuideRef, Guide)]) -> Option<Point> {
    let mid = d.page_ref().rect().center();
    match sel {
        [] => None,
        _ if d.guide_sel.center.is_some() => d.guide_sel.center,
        [(_, g)] => Some(g.nearest(mid)),
        _ => Some(mid),
    }
}

// ---------------------------------------------------------------------------------- the pointer

/// The guideline under the pointer, at any angle and any zoom: the nearest one within three
/// pixels.
pub fn at(d: &DocView, pos: Pos2) -> Option<GuideRef> {
    if !d.doc.settings.show_guides {
        return None;
    }
    let (p, reach) = (d.to_doc(pos), d.doc_len(LINE_REACH));
    all(d).map(|(r, g)| (g.distance(p), r)).filter(|(e, _)| *e <= reach).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, r)| r)
}

/// Where a point at `p` snaps to the guidelines within `r` of it: the crossing of two of them, or
/// the nearest one. Also which of its coordinates that settles: a horizontal guideline settles y
/// only, a vertical one x only.
pub fn snap(d: &DocView, p: Point, r: f64) -> Option<(Point, [bool; 2])> {
    let mut near: Vec<(f64, &Guide)> = all(d).map(|(_, g)| (g.distance(p), g)).filter(|(e, _)| *e <= r).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (_, first) = near.first()?;
    // two at right angles, each `r` away, cross at 1.42 times that
    if let Some(q) = near.iter().skip(1).filter_map(|(_, g)| first.crossing(g)).find(|q| (*q - p).hypot() <= r * 1.42) {
        return Some((q, [true; 2]));
    }
    let settled = match first.kind {
        GuideKind::Horizontal => [false, true],
        GuideKind::Vertical => [true, false],
        GuideKind::Angled(_) => [true; 2],
    };
    Some((first.nearest(p), settled))
}

/// Whether the pointer is on a handle of the selected objects or on their center of rotation.
fn on_object_handle(d: &DocView, pos: Pos2) -> bool {
    let Some(bb) = d.selection_bounds() else { return false };
    let e = d.doc_len(6.0);
    let near = |p: Point, reach: f32| (d.to_screen(p) - pos).length() <= reach;
    (0..8).any(|i| near(crate::tools::handle_point(bb.inflate(e, e), i), 6.0)) || d.rotate_mode && d.rotation_center().is_some_and(|c| near(c, 7.0))
}

/// What of the guidelines is under the pointer. The handles of the selected objects go first: a
/// guideline often runs right through them.
pub fn over(d: &DocView, pos: Pos2) -> Option<Over> {
    if d.guide_sel.rotate && d.doc.settings.show_guides {
        let sel = selected(d);
        for (r, g) in sel.iter().filter(|(_, g)| !g.locked) {
            if handles(d, g).iter().flatten().any(|h| (*h - pos).length() <= HANDLE_REACH) {
                return Some(Over::Handle(*r));
            }
        }
        if center_of(d, &sel).is_some_and(|c| (d.to_screen(c) - pos).length() <= CENTER_REACH) {
            return Some(Over::Center);
        }
    }
    at(d, pos).filter(|_| !on_object_handle(d, pos)).map(Over::Line)
}

/// The mouse pointer over a guideline, or while one is dragged.
pub fn cursor(d: &DocView, ts: &ToolState, pos: Pos2) -> Option<CursorIcon> {
    if let Drag::Guide(grab) = &ts.drag {
        return Some(match grab {
            // the drop leaves a copy
            _ if ts.copy_on_drop => CursorIcon::Copy,
            Grab::Turn { .. } => CursorIcon::Alias,
            Grab::Center => CursorIcon::Crosshair,
            Grab::New { .. } | Grab::Move { .. } => CursorIcon::Grabbing,
        });
    }
    Some(match over(d, pos)? {
        Over::Handle(_) => CursorIcon::Alias,
        Over::Center => CursorIcon::Crosshair,
        Over::Line(r) if get(&d.doc, r).is_some_and(|g| g.locked) => CursorIcon::Default,
        Over::Line(_) => CursorIcon::Grab,
    })
}

/// A press of the Pick tool, when it takes a guideline: the drag it starts, and whether it was on
/// a guideline selected before. An object under the pointer (`covered`) goes first, except for a
/// guideline that is selected already.
pub fn press(d: &mut DocView, pos: Pos2, shift: bool, covered: bool) -> Option<(Drag, bool)> {
    let from = d.to_doc(pos);
    let r = match over(d, pos)? {
        Over::Handle(guide) => return Some((Drag::Guide(Grab::Turn { guide, center: center(d)?, from }), false)),
        Over::Center => return Some((Drag::Guide(Grab::Center), false)),
        Over::Line(r) => r,
    };
    let was = is_selected(d, r);
    // Shift+click just off an object, with objects selected, doesn't trade them for a guideline
    if !was && (covered || shift && !d.selection.is_empty()) {
        return None;
    }
    if shift || !was {
        select(d, r, shift);
    }
    // the one Shift just took off doesn't pull the others along
    let drag = if is_selected(d, r) { Drag::Guide(Grab::Move { from }) } else { Drag::None };
    Some((drag, was))
}

/// A second click on a selected guideline shows the rotation handles, the next one hides them.
pub fn toggle_rotate(d: &mut DocView) {
    d.guide_sel.rotate = !d.guide_sel.rotate && unlocked(d);
}

enum Change {
    Move(Vec2),
    Turn { center: Point, by: f64 },
}

/// What a drag that is at `cur` now does to each selected guideline.
fn change(d: &DocView, ts: &ToolState, s: &Settings, grab: Grab, cur: Point) -> Option<Change> {
    match grab {
        Grab::Move { from } => {
            let mut by = cur - from;
            // Ctrl holds the drag to the longer way; horizontal and vertical ones have one way only
            if ts.mods.ctrl && selected(d).iter().any(|(_, g)| matches!(g.kind, GuideKind::Angled(_))) {
                if by.x.abs() > by.y.abs() {
                    by.y = 0.0;
                } else {
                    by.x = 0.0;
                }
            }
            Some(Change::Move(by))
        }
        Grab::Turn { guide, center, from } => {
            // counter-clockwise, y down
            let at = |p: Point| (center.y - p.y).atan2(p.x - center.x).to_degrees();
            let mut by = at(cur) - at(from);
            // Ctrl holds the angle of the guideline dragged to the constrain steps
            if ts.mods.ctrl && s.constrain_angle > 0.0 {
                let own = get(&d.doc, guide)?.angle();
                by = ((own + by) / s.constrain_angle).round() * s.constrain_angle - own;
            }
            Some(Change::Turn { center, by })
        }
        Grab::New { .. } | Grab::Center => None,
    }
}

fn changed(g: &Guide, c: &Change) -> Guide {
    match c {
        _ if g.locked => g.clone(),
        Change::Move(by) => g.moved(*by),
        Change::Turn { by, .. } if *by == 0.0 => g.clone(),
        Change::Turn { center, by } => g.turned(*center, (g.angle() + by).rem_euclid(180.0)),
    }
}

/// The selected guidelines as they are now: moved or turned by the drag in progress.
pub fn shown(d: &DocView, ts: &ToolState, s: &Settings) -> Vec<(GuideRef, Guide)> {
    let mut sel = selected(d);
    if let (Drag::Guide(grab), true) = (&ts.drag, ts.moved) {
        if let Some(c) = change(d, ts, s, *grab, ts.cur) {
            for (_, g) in &mut sel {
                *g = changed(g, &c);
            }
        }
    }
    sel
}

/// The end of a drag at `cur`: one undo step, or none when nothing changed. A guideline let go
/// outside the drawing window (`inside` false) goes away. `select` selects a new one.
pub fn drop(d: &mut DocView, ts: &ToolState, s: &Settings, grab: Grab, cur: Point, inside: bool, select: bool) {
    match grab {
        Grab::New { vertical } => {
            if inside {
                let kind = if vertical { GuideKind::Vertical } else { GuideKind::Horizontal };
                let pos = if vertical { Point::new(cur.x, 0.0) } else { Point::new(0.0, cur.y) };
                add(d, Guide::new(kind, pos, Color::rgb(s.guide_color[0], s.guide_color[1], s.guide_color[2])), select);
            }
        }
        Grab::Center => {}
        Grab::Move { .. } if !inside => {
            delete(d);
        }
        Grab::Move { .. } | Grab::Turn { .. } => {
            let Some(c) = change(d, ts, s, grab, cur) else { return };
            // a right-click during the drag leaves a copy, as it does with objects
            if ts.copy_on_drop {
                copy(d, |g| changed(g, &c));
                return;
            }
            let way = way(&selected(d), if let Change::Move(by) = c { by } else { Vec2::ZERO });
            if edit(d, if matches!(c, Change::Move(_)) { "Move Guideline" } else { "Rotate Guideline" }, |g| changed(g, &c)) {
                match c {
                    Change::Move(_) => shift_center(d, way),
                    // the next turn goes around the same point
                    Change::Turn { center, .. } => d.guide_sel.center = Some(center),
                }
            }
        }
    }
}

// --------------------------------------------------------------------------------- the changes

/// Change the selected guidelines that aren't locked, in one undo step. False (and no step) when
/// that changes nothing.
fn edit(d: &mut DocView, label: &str, f: impl Fn(&Guide) -> Guide) -> bool {
    let after: Vec<(GuideRef, Guide)> = selected(d).into_iter().filter(|(_, g)| !g.locked).map(|(r, g)| (r, f(&g), g)).filter(|(_, a, b)| a != b).map(|(r, a, _)| (r, a)).collect();
    if after.is_empty() {
        return false;
    }
    d.modify(label, |doc, _| {
        for (r, g) in after {
            if let Some(old) = list_mut(doc, r.page).and_then(|l| l.get_mut(r.index)) {
                *old = g;
            }
        }
    });
    true
}

/// Add copies of the selected guidelines that aren't locked, changed by `f`, and select them.
fn copy(d: &mut DocView, f: impl Fn(&Guide) -> Guide) {
    let new: Vec<(Option<u64>, Guide)> = selected(d).iter().filter(|(_, g)| !g.locked).map(|(r, g)| (r.page, f(g))).collect();
    if new.is_empty() {
        return;
    }
    let mut items = vec![];
    d.modify("Add Guideline", |doc, _| {
        for (page, g) in new {
            if let Some(l) = list_mut(doc, page) {
                items.push(GuideRef { page, index: l.len() });
                l.push(g);
            }
        }
    });
    select_these(d, items);
}

/// How far a move by `by` really takes the selected guidelines: a horizontal one only goes up or
/// down, a vertical one only sideways.
fn way(sel: &[(GuideRef, Guide)], by: Vec2) -> Vec2 {
    if sel.iter().all(|(_, g)| g.kind == GuideKind::Horizontal) {
        Vec2::new(0.0, by.y)
    } else if sel.iter().all(|(_, g)| g.kind == GuideKind::Vertical) {
        Vec2::new(by.x, 0.0)
    } else {
        by
    }
}

/// A center of rotation that was moved goes along with its guidelines.
fn shift_center(d: &mut DocView, by: Vec2) {
    if let Some(c) = &mut d.guide_sel.center {
        *c += by;
    }
}

fn move_by(d: &mut DocView, by: Vec2) {
    let w = way(&selected(d), by);
    if edit(d, "Move Guideline", |g| g.moved(by)) {
        shift_center(d, w);
    }
}

/// The arrow keys.
pub fn nudge(d: &mut DocView, by: Vec2) {
    move_by(d, by);
}

/// A position typed on the property bar: the guideline it shows goes there, the other selected
/// ones as far.
pub fn set_position(d: &mut DocView, x: Option<f64>, y: Option<f64>) {
    let Some((_, g)) = lead(&selected(d)).cloned() else { return };
    move_by(d, Vec2::new(x.map_or(0.0, |x| x - g.pos.x), y.map_or(0.0, |y| y - g.pos.y)));
}

/// An angle typed on the property bar: the guideline it shows turns to it around the center of
/// rotation, the other selected ones as far.
pub fn set_angle(d: &mut DocView, deg: f64) {
    let sel = selected(d);
    let (Some((_, g)), Some(c)) = (lead(&sel).cloned(), center(d)) else { return };
    let by = deg - g.angle();
    // the center stays where it is, also the one worked out from the line
    if edit(d, "Rotate Guideline", |x| if x == &g { x.turned(c, deg) } else { x.turned(c, x.angle() + by) }) {
        d.guide_sel.center = Some(c);
    }
}

/// The center of rotation typed on the property bar. It is part of the view, not of the drawing.
pub fn set_center(d: &mut DocView, x: Option<f64>, y: Option<f64>) {
    if let Some(c) = center(d) {
        d.guide_sel.center = Some(Point::new(x.unwrap_or(c.x), y.unwrap_or(c.y)));
    }
}

pub fn set_locked(d: &mut DocView, lock: bool) {
    let these: Vec<GuideRef> = selected(d).into_iter().filter(|(_, g)| g.locked != lock).map(|(r, _)| r).collect();
    if these.is_empty() {
        return;
    }
    d.modify(if lock { "Lock Guideline" } else { "Unlock Guideline" }, |doc, _| {
        for r in these {
            if let Some(g) = list_mut(doc, r.page).and_then(|l| l.get_mut(r.index)) {
                g.locked = lock;
            }
        }
    });
    d.guide_sel.rotate &= unlocked(d);
}

/// Delete the selected guidelines that aren't locked.
pub fn delete(d: &mut DocView) {
    let mut gone: Vec<GuideRef> = selected(d).into_iter().filter(|(_, g)| !g.locked).map(|(r, _)| r).collect();
    if gone.is_empty() {
        return;
    }
    // the last ones first: the others keep their place meanwhile
    gone.sort_by_key(|r| std::cmp::Reverse(r.index));
    d.modify("Delete Guideline", |doc, _| {
        for r in gone {
            if let Some(l) = list_mut(doc, r.page).filter(|l| r.index < l.len()) {
                l.remove(r.index);
            }
        }
    });
    clear(d);
}

/// A new guideline on the current page. The guidelines show if they were hidden.
pub fn add(d: &mut DocView, g: Guide, select_it: bool) {
    let (page, id) = (d.page, d.page_ref().id);
    d.modify("Add Guideline", |doc, _| {
        doc.pages[page].guides.push(g);
        doc.settings.show_guides = true;
    });
    if select_it {
        let index = d.page_ref().guides.len() - 1;
        select(d, GuideRef { page: Some(id), index }, false);
    }
}

/// The Guidelines docker's Modify: the one selected guideline becomes `f` of itself.
pub fn modify(d: &mut DocView, f: impl Fn(&Guide) -> Guide) {
    if edit(d, "Modify Guideline", f) {
        d.guide_sel.center = None;
    }
}

/// The docker's color for the selected guidelines that aren't locked. One pick is one undo step,
/// however long the color is dragged around.
pub fn set_color(d: &mut DocView, color: Color) {
    let these: Vec<GuideRef> = selected(d).into_iter().filter(|(_, g)| !g.locked && g.color != color).map(|(r, _)| r).collect();
    if these.is_empty() {
        return;
    }
    // the picks for other guidelines are other steps
    let mut h = std::hash::DefaultHasher::new();
    ("guide color", these.iter().map(|r| (r.page, r.index)).collect::<Vec<_>>()).hash(&mut h);
    d.modify_live(h.finish(), "Modify Guideline", |doc, _| {
        for r in these {
            if let Some(g) = list_mut(doc, r.page).and_then(|l| l.get_mut(r.index)) {
                g.color = color;
            }
        }
    });
}

// ------------------------------------------------------------------- property bar and status bar

/// The Guideline bar's buttons: Lock guideline and Preset Guidelines.
const LOCK: &str = "803f3628";
const PRESETS: &str = "173c8845";

pub fn handles_key(key: &str) -> bool {
    matches!(key, LOCK | PRESETS)
}

/// Enabled and checked, for the button `key`.
pub fn option_state(app: &AnyVectorApp, key: &str) -> Option<(bool, bool)> {
    let sel = app.doc().map(selected).unwrap_or_default();
    match key {
        LOCK => Some((!sel.is_empty(), !sel.is_empty() && sel.iter().all(|(_, g)| g.locked))),
        PRESETS => Some((app.has_doc(), false)),
        _ => None,
    }
}

pub fn press_option(app: &mut AnyVectorApp, key: &str) {
    match key {
        LOCK => {
            if let Some(d) = app.doc_mut() {
                let lock = selected(d).iter().any(|(_, g)| !g.locked);
                set_locked(d, lock);
            }
        }
        PRESETS => {
            app.open_options(OptionsPage::Document, Some("Guidelines"));
            app.dialogs.options.first_tab = crate::dialogs::options::guidelines::PRESETS_TAB;
        }
        _ => {}
    }
}

/// The selected guidelines, for the status bar.
pub fn info(d: &DocView) -> String {
    match selected(d).len() {
        0 => String::new(),
        1 => "Guideline".into(),
        n => format!("{n} guidelines selected"),
    }
}

// ------------------------------------------------------------------------------------- drawing

/// The part of the line in view, on the screen. It is cut to the window before the numbers become
/// `f32`: at a high zoom the ends of a long line would be too far away to draw it in its place.
pub fn in_view(d: &DocView, g: &Guide) -> Option<[Pos2; 2]> {
    let (p, u) = (d.view() * g.pos, g.dir());
    let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
    for (p, u, size) in [(p.x, u.x, d.canvas_rect.width() as f64), (p.y, u.y, d.canvas_rect.height() as f64)] {
        if u.abs() < 1e-12 {
            if p < 0.0 || p > size {
                return None;
            }
        } else {
            let (a, b) = (-p / u, (size - p) / u);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
        }
    }
    let at = |t: f64| d.canvas_rect.min + egui::vec2((p.x + u.x * t) as f32, (p.y + u.y * t) as f32);
    (t0 < t1).then(|| [at(t0), at(t1)])
}

/// The rotation handles: on the line, near both ends of the part in view.
pub fn handles(d: &DocView, g: &Guide) -> Option<[Pos2; 2]> {
    let [a, b] = in_view(d, g)?;
    let v = b - a;
    let k = (HANDLE_INSET / v.length().max(1.0)).min(0.25);
    Some([a + v * k, b - v * k])
}

/// The guidelines over the page, with the rotation handles and center of the selected ones.
pub fn draw(painter: &Painter, d: &DocView, ts: &ToolState, s: &Settings) {
    if let Drag::Guide(Grab::New { vertical }) = &ts.drag {
        let g = Guide::new(if *vertical { GuideKind::Vertical } else { GuideKind::Horizontal }, ts.hover_doc.unwrap_or(ts.cur), Color::BLACK);
        if let Some([a, b]) = in_view(d, &g) {
            painter.line_segment([a, b], Stroke::new(1.0, crate::theme::GUIDE));
        }
    }
    if !d.doc.settings.show_guides {
        return;
    }
    let sel = shown(d, ts, s);
    let line = |g: &Guide, stroke: Stroke| {
        let Some([a, b]) = in_view(d, g) else { return };
        if g.locked {
            painter.extend(Shape::dashed_line(&[a, b], stroke, 6.0, 3.0));
        } else {
            crate::dockers::styled_line(painter, a, b, stroke, s.guide_line_style);
        }
    };
    let own = |g: &Guide| Stroke::new(1.0, egui::Color32::from_rgb(g.color.r, g.color.g, g.color.b));
    // a copy in the making leaves the guideline where it is
    let copying = ts.copy_on_drop && matches!(ts.drag, Drag::Guide(_));
    for (r, g) in all(d) {
        if copying || !sel.iter().any(|(x, _)| *x == r) {
            line(g, own(g));
        }
    }
    // the selected ones are red, as in CorelDRAW
    let red = egui::Color32::from_rgb(0xff, 0x00, 0x00);
    for (_, g) in &sel {
        line(g, Stroke::new(1.5, red));
    }
    if d.guide_sel.rotate {
        for (_, g) in sel.iter().filter(|(_, g)| !g.locked) {
            if let Some([a, b]) = handles(d, g) {
                turn_arrow(painter, a, a - b);
                turn_arrow(painter, b, b - a);
            }
        }
        if let Some(c) = center_now(d, ts, &sel).filter(|_| sel.iter().any(|(_, g)| !g.locked)) {
            let c = d.to_screen(c);
            painter.circle_stroke(c, 4.0, Stroke::new(3.0, egui::Color32::WHITE));
            painter.circle_stroke(c, 4.0, Stroke::new(1.5, egui::Color32::BLACK));
            painter.circle_filled(c, 1.5, egui::Color32::BLACK);
        }
    }
}

/// A rotation handle: a curved arrow across the line, `out` being the way to its end.
fn turn_arrow(painter: &Painter, c: Pos2, out: egui::Vec2) {
    let mid = out.y.atan2(out.x);
    let at = |a: f32, r: f32| c - egui::vec2(mid.cos(), mid.sin()) * 6.0 + egui::vec2((mid + a).cos(), (mid + a).sin()) * r;
    let pts: Vec<Pos2> = (-8..=8).map(|k| at(k as f32 / 8.0, 11.0)).collect();
    painter.add(Shape::line(pts.clone(), Stroke::new(4.0, egui::Color32::WHITE)));
    let heads = [-1.0f32, 1.0].map(|k| [at(k * 1.45, 11.0), at(k * 0.95, 7.0), at(k * 0.95, 15.0)]);
    for h in &heads {
        painter.add(Shape::convex_polygon(h.to_vec(), egui::Color32::BLACK, Stroke::new(1.5, egui::Color32::WHITE)));
    }
    painter.add(Shape::line(pts, Stroke::new(1.5, egui::Color32::BLACK)));
    for h in heads {
        painter.add(Shape::convex_polygon(h.to_vec(), egui::Color32::BLACK, Stroke::NONE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page of 400 x 300 points at 1:1 with these guidelines (x, y, degrees).
    fn view(guides: &[(f64, f64, f64)]) -> DocView {
        let mut d = DocView::new(Document::new(400.0, 300.0), "t".into(), 50);
        d.canvas_rect = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0));
        d.doc.pages[0].guides = guides.iter().map(|(x, y, a)| guide(*x, *y, *a)).collect();
        d
    }

    fn guide(x: f64, y: f64, a: f64) -> Guide {
        Guide::new(GuideKind::Horizontal, Point::ZERO, Color::BLACK).through(Point::new(x, y), a)
    }

    fn undo_label(d: &DocView) -> Option<&str> {
        d.history.undo.last().map(|s| s.label.as_str())
    }

    fn own(d: &DocView, index: usize) -> GuideRef {
        GuideRef { page: Some(d.page_ref().id), index }
    }

    fn scr(d: &DocView, x: f64, y: f64) -> Pos2 {
        d.to_screen(Point::new(x, y))
    }

    /// Drag the guideline under `a` to `b`, as the Pick tool does.
    fn drag(d: &mut DocView, a: Point, b: Point, ctrl: bool, inside: bool) {
        let (mut ts, s) = (ToolState::default(), Settings::default());
        ts.mods.ctrl = ctrl;
        let pos = d.to_screen(a);
        let Some((Drag::Guide(grab), _)) = press(d, pos, false, false) else { panic!("no guideline under the pointer") };
        drop(d, &ts, &s, grab, b, inside, true);
    }

    /// #190: an angled guideline is under the pointer like a horizontal or vertical one, at any
    /// zoom, and so is one of the master page.
    #[test]
    fn a_guideline_at_any_angle_is_under_the_pointer() {
        let mut d = view(&[(0.0, 50.0, 0.0), (60.0, 0.0, 90.0), (200.0, 150.0, 45.0)]);
        assert_eq!(at(&d, scr(&d, 200.0, 150.0)), Some(own(&d, 2)));
        assert_eq!(at(&d, scr(&d, 250.0, 100.0)), Some(own(&d, 2)), "up to the right");
        assert_eq!(at(&d, scr(&d, 250.0, 200.0)), None);
        assert_eq!(at(&d, scr(&d, 120.0, 51.0)), Some(own(&d, 0)));
        assert_eq!(at(&d, scr(&d, 61.0, 200.0)), Some(own(&d, 1)));
        d.doc.master_guides.push(guide(100.0, 250.0, 150.0));
        assert_eq!(at(&d, scr(&d, 100.0, 250.0)), Some(GuideRef { page: None, index: 0 }));
        // three pixels at every zoom, also far from the point that places the line
        for zoom in [0.01, 1.0, 50.0, 2000.0] {
            d.zoom = zoom;
            let far = Point::new(200.0 + 1000.0, 150.0 - 1000.0);
            let v = far.to_vec2() * zoom;
            d.origin = egui::vec2(200.0 - v.x as f32, 150.0 - v.y as f32);
            let on = d.to_screen(far);
            assert_eq!(at(&d, on), Some(own(&d, 2)), "zoom {zoom}");
            assert_eq!(at(&d, on + egui::vec2(3.5, 3.5)), None, "zoom {zoom}");
        }
        d.doc.settings.show_guides = false;
        assert_eq!(at(&d, scr(&d, 200.0, 150.0)), None);
    }

    /// The line drawn is the line that is there, however far one is zoomed in.
    #[test]
    fn a_line_is_drawn_in_its_place_at_any_zoom() {
        let mut d = view(&[(200.0, 150.0, 30.0)]);
        d.zoom = 2000.0;
        let g = d.doc.pages[0].guides[0].clone();
        let on = g.pos + g.dir() * 700.0;
        d.origin = egui::vec2((200.0 - on.x * d.zoom) as f32, (150.0 - on.y * d.zoom) as f32);
        let p = d.to_screen(on);
        let [a, b] = in_view(&d, &g).unwrap();
        assert!(d.canvas_rect.expand(0.1).contains(a) && d.canvas_rect.expand(0.1).contains(b), "{a} {b}");
        let n = (b - a).normalized().rot90();
        assert!((p - a).dot(n).abs() < 1.0, "{a} {b} {p}");
        // out of sight
        d.origin.y += 5000.0;
        assert!(in_view(&d, &g).is_none());
    }

    #[test]
    fn drags_move_and_turn_in_one_step() {
        let mut d = view(&[(200.0, 150.0, 45.0), (0.0, 250.0, 0.0)]);
        drag(&mut d, Point::new(200.0, 150.0), Point::new(230.0, 160.0), false, true);
        assert_eq!(d.doc.pages[0].guides[0].pos, Point::new(230.0, 160.0));
        assert_eq!(undo_label(&d), Some("Move Guideline"));
        // Ctrl: the longer way only
        drag(&mut d, Point::new(230.0, 160.0), Point::new(260.0, 170.0), true, true);
        assert_eq!(d.doc.pages[0].guides[0].pos, Point::new(260.0, 160.0));
        d.undo();
        d.undo();
        assert!(!d.history.can_undo(), "one step each");
        assert_eq!(d.doc.pages[0].guides[0], guide(200.0, 150.0, 45.0));
        // a second click, then the handle: around the middle of the page
        let r = own(&d, 1);
        select(&mut d, r, false);
        toggle_rotate(&mut d);
        assert_eq!(center(&d), Some(Point::new(200.0, 250.0)));
        let h = handles(&d, &d.doc.pages[0].guides[1]).unwrap();
        assert_eq!(over(&d, h[1]), Some(Over::Handle(r)));
        assert_eq!(over(&d, scr(&d, 200.0, 250.0)), Some(Over::Center));
        let from = d.to_doc(h[1]);
        drag(&mut d, from, Point::new(300.0, 150.0), false, true);
        let g = d.doc.pages[0].guides[1].clone();
        assert!((g.angle() - 45.0).abs() < 0.01 && g.distance(Point::new(200.0, 250.0)) < 1e-6, "{g:?}");
        assert_eq!(undo_label(&d), Some("Rotate Guideline"));
        // Ctrl: steps of 15 degrees; upright it is a vertical guideline again
        assert!(d.guide_sel.rotate, "the handles stay");
        let h = handles(&d, &g).unwrap();
        let from = d.to_doc(h[1]);
        drag(&mut d, from, Point::new(204.0, 10.0), true, true);
        assert_eq!(d.doc.pages[0].guides[1].kind, GuideKind::Vertical);
        assert!((d.doc.pages[0].guides[1].pos.x - 200.0).abs() < 1e-6);
    }

    #[test]
    fn locked_guidelines_stay() {
        let mut d = view(&[(200.0, 150.0, 45.0), (0.0, 250.0, 0.0)]);
        d.doc.pages[0].guides[0].locked = true;
        let before = d.doc.pages[0].guides.clone();
        drag(&mut d, Point::new(200.0, 150.0), Point::new(260.0, 200.0), false, true);
        drag(&mut d, Point::new(200.0, 150.0), Point::new(260.0, -90.0), false, false);
        delete(&mut d);
        nudge(&mut d, Vec2::new(5.0, 5.0));
        set_angle(&mut d, 10.0);
        set_position(&mut d, Some(1.0), Some(1.0));
        toggle_rotate(&mut d);
        assert_eq!(d.doc.pages[0].guides, before);
        assert!(!d.history.can_undo() && !d.guide_sel.rotate);
        // it can be unlocked, and with another one selected that one goes
        let other = own(&d, 1);
        select(&mut d, other, true);
        assert_eq!(selected(&d).len(), 2);
        delete(&mut d);
        assert_eq!(d.doc.pages[0].guides, before[..1]);
        let r = own(&d, 0);
        select(&mut d, r, false);
        set_locked(&mut d, false);
        assert!(!d.doc.pages[0].guides[0].locked);
        // let go outside the window it goes away
        drag(&mut d, Point::new(200.0, 150.0), Point::new(260.0, -90.0), false, false);
        assert!(d.doc.pages[0].guides.is_empty());
        assert_eq!(undo_label(&d), Some("Delete Guideline"));
    }

    #[test]
    fn several_guidelines_of_page_and_master_go_together() {
        let mut d = view(&[(0.0, 50.0, 0.0), (200.0, 150.0, 45.0)]);
        d.doc.master_guides.push(guide(60.0, 0.0, 90.0));
        select_all(&mut d);
        assert_eq!(selected(&d).len(), 3);
        nudge(&mut d, Vec2::new(10.0, 20.0));
        assert_eq!(d.doc.pages[0].guides, vec![guide(0.0, 70.0, 0.0), guide(210.0, 170.0, 45.0)]);
        assert_eq!(d.doc.master_guides, vec![guide(70.0, 0.0, 90.0)]);
        // the bar shows the first; typing there takes the others as far
        set_position(&mut d, None, Some(100.0));
        assert_eq!(d.doc.pages[0].guides[1], guide(210.0, 200.0, 45.0));
        delete(&mut d);
        assert_eq!(count(&d.doc), 0);
        d.undo();
        assert_eq!(count(&d.doc), 3);
        assert!(selected(&d).is_empty());
        // Shift takes one off again
        let (a, b) = (own(&d, 0), own(&d, 1));
        select(&mut d, a, false);
        select(&mut d, b, true);
        select(&mut d, a, true);
        assert_eq!(d.guide_sel.items, vec![b]);
    }

    #[test]
    fn a_typed_angle_turns_around_the_center() {
        let mut d = view(&[(100.0, 0.0, 90.0)]);
        let r = own(&d, 0);
        select(&mut d, r, false);
        assert_eq!(center(&d), Some(Point::new(100.0, 150.0)));
        set_angle(&mut d, 30.0);
        assert_eq!(d.doc.pages[0].guides[0].kind, GuideKind::Angled(30.0));
        assert!(d.doc.pages[0].guides[0].distance(Point::new(100.0, 150.0)) < 1e-9);
        // back at 90 it is vertical, where it was
        set_angle(&mut d, 90.0);
        assert_eq!(d.doc.pages[0].guides[0].kind, GuideKind::Vertical);
        assert!((d.doc.pages[0].guides[0].pos.x - 100.0).abs() < 1e-9);
        // a center typed off the line
        set_center(&mut d, Some(0.0), None);
        assert_eq!(center(&d), Some(Point::new(0.0, 150.0)));
        set_angle(&mut d, 0.0);
        assert_eq!(d.doc.pages[0].guides[0].kind, GuideKind::Horizontal);
        assert!((d.doc.pages[0].guides[0].pos.y - 250.0).abs() < 1e-9 || (d.doc.pages[0].guides[0].pos.y - 50.0).abs() < 1e-9);
        // the center went along with a move, and the same angle again is no step
        nudge(&mut d, Vec2::new(3.0, 4.0));
        assert_eq!(center(&d), Some(Point::new(0.0, 154.0)));
        let rev = d.history.revision;
        set_angle(&mut d, 0.0);
        assert_eq!(d.history.revision, rev);
    }

    /// The selection of guidelines ends where another begins, and never points at another one.
    #[test]
    fn the_selection_keeps_to_what_is_there() {
        let mut d = view(&[(0.0, 50.0, 0.0), (0.0, 80.0, 0.0)]);
        let b = own(&d, 1);
        // a guideline added, then undone
        add(&mut d, guide(0.0, 90.0, 0.0), true);
        assert_eq!(selected(&d).len(), 1);
        d.undo();
        assert!(selected(&d).is_empty());
        // deleted before it: its place is another one's
        select(&mut d, b, false);
        d.modify("Test", |doc, _| {
            doc.pages[0].guides.remove(0);
        });
        assert!(selected(&d).is_empty());
        d.undo();
        // an object selected
        select(&mut d, b, false);
        d.selection = vec![7];
        assert!(selected(&d).is_empty() && !is_selected(&d, b));
        tidy(&mut d);
        d.selection.clear();
        assert!(selected(&d).is_empty());
    }

    /// An object under the pointer goes before a guideline, but not before a selected one; Shift
    /// near a guideline keeps the objects selected.
    #[test]
    fn objects_go_first() {
        let mut d = view(&[(200.0, 150.0, 45.0)]);
        let p = scr(&d, 200.0, 150.0);
        assert!(press(&mut d, p, false, true).is_none());
        d.selection = vec![7];
        assert!(press(&mut d, p, true, false).is_none());
        assert_eq!(d.selection, vec![7]);
        assert_eq!(press(&mut d, p, false, false).map(|x| x.1), Some(false));
        assert!(d.selection.is_empty());
        assert_eq!(press(&mut d, p, false, true).map(|x| x.1), Some(true));
        // the side handle of an object that is centered on a guideline
        let mut d = view(&[(0.0, 150.0, 0.0), (0.0, 0.0, 20.0)]);
        let square = vector_core::object::RectShape { w: 100.0, h: 100.0, radii: [0.0; 4], corner: Default::default() };
        d.add_objects("Test", vec![vector_core::Object::new(7, vector_core::ObjKind::Rect(square), kurbo::Affine::translate((100.0, 100.0)), Default::default())]);
        let (on, off) = (scr(&d, 200.0, 150.0) + egui::vec2(6.0, 0.0), scr(&d, 200.0, 150.0) + egui::vec2(30.0, 0.0));
        d.selection = vec![7];
        assert_eq!(over(&d, on), None);
        assert_eq!(over(&d, off), Some(Over::Line(own(&d, 0))));
        d.selection.clear();
        assert_eq!(over(&d, on), Some(Over::Line(own(&d, 0))));
    }
}
