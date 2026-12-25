//! Options ▸ Document ▸ Guidelines (#176, #190): the five tabs of the reference. The page works on
//! a copy of the guidelines of the page and of the master page and of their selection, which it
//! shares with the drawing window and the Guidelines docker; OK puts them in the drawing.

use super::{combo, label_right, rgb_edit, separator, spin, tab_body, tabs, unit_spin, DocEdit};
use crate::app::AnyVectorApp;
use crate::docview::DocView;
use crate::guides::GuideRef;
use crate::theme;
use egui::{pos2, vec2, Align2, FontId, Sense, Stroke, Ui};
use kurbo::{Point, Rect};
use vector_core::guide::GuidePreset;
use vector_core::{Color, Guide, GuideKind};

/// The last tab, which the property bar's Preset Guidelines button opens.
pub const PRESETS_TAB: usize = 4;

const PRESET_NAMES: [&str; 7] = ["One inch margins", "Bleed area", "Page borders", "Printable area", "Three column newsletter", "Basic grid", "Upper left grid"];

/// A guideline as the page edits it.
#[derive(Clone)]
pub struct GuideEdit {
    pub guide: Guide,
    /// It belongs to the master page.
    pub master: bool,
    pub selected: bool,
}

/// What the tabs' fields hold.
#[derive(Default)]
pub struct GuideFields {
    /// The point, and the second one of an angled guideline through two points.
    pub at: [[f64; 2]; 2],
    pub angle: f64,
    pub two_points: bool,
    /// The selected guideline the fields were filled from.
    shown: Option<Guide>,
}

pub(super) fn from_doc(d: &DocView) -> Vec<GuideEdit> {
    crate::guides::all(d).map(|(r, g)| GuideEdit { guide: g.clone(), master: r.page.is_none(), selected: crate::guides::is_selected(d, r) }).collect()
}

/// The guidelines of the page, those of the master page and the places of the selected ones.
pub(super) fn to_doc(edit: &[GuideEdit], page: u64) -> (Vec<Guide>, Vec<Guide>, Vec<GuideRef>) {
    let (mut own, mut master, mut selected) = (vec![], vec![], vec![]);
    for e in edit {
        let (list, page) = if e.master { (&mut master, None) } else { (&mut own, Some(page)) };
        if e.selected {
            selected.push(GuideRef { page, index: list.len() });
        }
        list.push(e.guide.clone());
    }
    (own, master, selected)
}

pub(super) fn page(app: &mut AnyVectorApp, ui: &mut Ui, e: &mut DocEdit) {
    let mut tab = app.dialogs.options.tab.min(PRESETS_TAB);
    tabs(ui, &mut tab, &["Display", "Horizontal", "Vertical", "Guides", "Presets"]);
    app.dialogs.options.tab = tab;
    tab_body(ui, |ui| match tab {
        0 => display(app, ui, e),
        PRESETS_TAB => presets(app, ui, e),
        _ => lines(app, ui, e, tab - 1),
    });
}

fn display(app: &mut AnyVectorApp, ui: &mut Ui, e: &mut DocEdit) {
    ui.checkbox(&mut e.settings.show_guides, "Show guidelines");
    ui.checkbox(&mut e.settings.snap_to_guides, "Snap to guidelines");
    separator(ui);
    let s = &mut app.settings;
    for (text, color) in [("Guideline color:", &mut s.guide_color), ("Preset guideline color:", &mut s.guide_preset_color)] {
        ui.horizontal(|ui| {
            label_right(ui, text, 160.0);
            rgb_edit(ui, color);
        });
    }
}

fn kind_of(g: &Guide) -> usize {
    match g.kind {
        GuideKind::Horizontal => 0,
        GuideKind::Vertical => 1,
        GuideKind::Angled(_) => 2,
    }
}

/// The Horizontal, Vertical and Guides (angled) tabs: `kind` 0, 1 and 2.
fn lines(app: &mut AnyVectorApp, ui: &mut Ui, e: &mut DocEdit, kind: usize) {
    let (unit, measure, o) = (e.settings.unit, e.settings.measure(), e.settings.ruler_origin);
    let color = Color::rgb(app.settings.guide_color[0], app.settings.guide_color[1], app.settings.guide_color[2]);
    let st = &mut app.dialogs.options.guides;
    let picked: Vec<usize> = e.guides.iter().enumerate().filter(|(_, g)| g.selected && kind_of(&g.guide) == kind).map(|(i, _)| i).collect();
    // the fields show the selected guideline
    let shown = picked.first().map(|i| e.guides[*i].guide.clone());
    if let Some(g) = shown.as_ref().filter(|g| st.shown.as_ref() != Some(g)) {
        let far = g.pos + g.dir() * 72.0;
        st.at = [g.pos, far].map(|p| [p.x - o.x, p.y - o.y]);
        st.angle = g.angle();
    }
    st.shown = shown;
    let (mut add, mut place, mut delete, mut clear) = (false, false, false, false);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        ui.vertical(|ui| {
            ui.set_width(250.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            let field = |ui: &mut Ui, text: &str, v: &mut f64| {
                ui.horizontal(|ui| {
                    label_right(ui, text, 60.0);
                    unit_spin(ui, &format!("guide_{kind}_{text}"), v, unit, measure);
                });
            };
            match kind {
                0 => field(ui, "Y:", &mut st.at[0][1]),
                1 => field(ui, "X:", &mut st.at[0][0]),
                _ => {
                    ui.horizontal(|ui| {
                        label_right(ui, "Type:", 60.0);
                        let mut by = usize::from(!st.two_points);
                        combo(ui, "guide_by", &mut by, &["2 Points", "Angle and 1 Point"], 150.0);
                        st.two_points = by == 0;
                    });
                    let [a, b] = &mut st.at;
                    if st.two_points {
                        field(ui, "X1:", &mut a[0]);
                        field(ui, "Y1:", &mut a[1]);
                        field(ui, "X2:", &mut b[0]);
                        field(ui, "Y2:", &mut b[1]);
                    } else {
                        field(ui, "X:", &mut a[0]);
                        field(ui, "Y:", &mut a[1]);
                        ui.horizontal(|ui| {
                            label_right(ui, "Angle:", 60.0);
                            spin(ui, &mut st.angle, -360.0..=360.0, "°", 1);
                        });
                    }
                }
            }
            separator(ui);
            ui.horizontal(|ui| {
                let size = vec2(88.0, 24.0);
                add = ui.add(egui::Button::new("Add").min_size(size)).clicked();
                let one = picked.len() == 1 && !e.guides[picked[0]].guide.locked;
                place = ui.add_enabled(one, egui::Button::new("Move").min_size(size)).clicked();
            });
        });
        ui.vertical(|ui| {
            egui::Frame::new().stroke(Stroke::new(1.0, theme::SEP())).show(ui, |ui| {
                ui.set_min_size(vec2(220.0, 300.0));
                egui::ScrollArea::vertical().id_salt(("guide_list", kind)).max_height(300.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let mut pick = None;
                    for (i, g) in e.guides.iter().enumerate().filter(|(_, g)| kind_of(&g.guide) == kind) {
                        let (r, resp) = ui.allocate_exact_size(vec2(218.0, 20.0), Sense::click());
                        if g.selected {
                            ui.painter().rect_filled(r, 0.0, theme::ACCENT());
                        }
                        ui.painter().text(pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, crate::dockers::guide_label(&g.guide, unit, measure, o), FontId::proportional(12.0), theme::TEXT());
                        crate::dockers::guide_notes(ui, r, &g.guide, g.master);
                        if resp.clicked() {
                            pick = Some(i);
                        }
                    }
                    if let Some(i) = pick {
                        let add = ui.input(|i| i.modifiers.command || i.modifiers.shift);
                        let on = !(add && e.guides[i].selected);
                        if !add {
                            e.guides.iter_mut().for_each(|g| g.selected = false);
                        }
                        e.guides[i].selected = on;
                    }
                });
            });
            ui.horizontal(|ui| {
                let size = vec2(88.0, 24.0);
                let any = |f: &dyn Fn(&GuideEdit) -> bool| e.guides.iter().any(|g| kind_of(&g.guide) == kind && !g.guide.locked && f(g));
                delete = ui.add_enabled(any(&|g| g.selected), egui::Button::new("Delete").min_size(size)).clicked();
                clear = ui.add_enabled(any(&|_| true), egui::Button::new("Clear All").min_size(size)).clicked();
            });
        });
    });
    if add || place {
        let [a, b] = st.at.map(|p| Point::new(p[0] + o.x, p[1] + o.y));
        let deg = match kind {
            0 => 0.0,
            1 => 90.0,
            _ if st.two_points => (a.y - b.y).atan2(b.x - a.x).to_degrees(),
            _ => st.angle,
        };
        if place {
            let g = &mut e.guides[picked[0]].guide;
            *g = g.through(a, deg);
        } else {
            e.guides.iter_mut().for_each(|g| g.selected = false);
            e.guides.push(GuideEdit { guide: Guide::new(GuideKind::Horizontal, a, color).through(a, deg), master: false, selected: true });
        }
    }
    if delete || clear {
        // (locked ones stay)
        e.guides.retain(|g| g.guide.locked || kind_of(&g.guide) != kind || !clear && !g.selected);
    }
}

fn presets(app: &mut AnyVectorApp, ui: &mut Ui, e: &mut DocEdit) {
    for (p, name) in GuidePreset::ALL.into_iter().zip(PRESET_NAMES) {
        let mine = |g: &GuideEdit| !g.master && g.guide.preset == p as u8;
        let mut on = e.guides.iter().any(mine);
        if ui.checkbox(&mut on, name).changed() {
            e.guides.retain(|g| !mine(g));
            if on {
                let page = Rect::new(0.0, 0.0, e.width, e.height);
                // (asking for the printer takes a moment)
                let printable = if p == GuidePreset::PrintableArea { crate::canvas::printable_rect(app, e.width, e.height) } else { page };
                let c = app.settings.guide_preset_color;
                let new = p.guides(page, e.settings.bleed, printable, Color::rgb(c[0], c[1], c[2]));
                e.guides.extend(new.into_iter().map(|guide| GuideEdit { guide, master: false, selected: false }));
            }
        }
    }
}
