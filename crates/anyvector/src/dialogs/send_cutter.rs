//! File ▸ Send to Cutter: what is cut, how the knife goes and where the cutter is, beside a picture of the job. The cutters
//! are kept in the settings under their names. [`crate::plotter`] hands the job over, also when the dialog is closed.

use super::cutter::{knife_rows, optional, CutterSettings, Target, KNIFE_NOTE};
use super::{button, combo, note, ok_button, row, tabs, window};
use crate::app::AnyVectorApp;
use crate::lengths;
use crate::plotter::{self, serial, End, Link, Machine, Sending};
use crate::theme;
use crate::widgets::verbatim;
use egui::{pos2, vec2, Color32, Rect, Sense, Shape, Stroke, Ui, Vec2};
use std::path::PathBuf;
use vector_core::units::{Measure, Unit};
use vector_core::ObjId;
use vector_io::cutter::FillHandling;
use vector_io::hpgl::{self, HpglOptions, HpglOrigin, Job};

const TITLE: &str = "Send to Cutter";
/// The labels of the rows, and the fields after them.
const LABEL: f32 = 144.0;
const FIELD: f32 = 170.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Page,
    Selection,
    /// The lines of Create Cut Contour around what was printed before.
    Contour,
}

pub struct SendState {
    pub what: What,
    pub copies: u32,
    pub tab: usize,
    selection: Vec<ObjId>,
    has_contours: bool,
    /// The job, with the options it was made with.
    job: Option<(HpglOptions, Job)>,
    printers: Option<Vec<String>>,
    /// Asking whether to delete the cutter.
    delete: bool,
    /// Asking whether to replace this plotter file.
    replace: Option<PathBuf>,
    /// The job on its way comes from here: the dialog closes with it.
    sent: bool,
}

/// Opens the dialog, which also shows the job on its way.
pub fn open(app: &mut AnyVectorApp) {
    if app.doc().is_none() && app.dialogs.cutter.sending.is_none() {
        return;
    }
    let has_contours = app.doc().zip(app.finished_doc()).is_some_and(|(d, (doc, _))| vector_io::cutter::page_polylines(&doc, d.page, None, FillHandling::OutlinesOnly, 1.0).iter().any(|l| l.is_cut_contour()));
    let selection = Target::new(app, PathBuf::new(), vec![], true).only.unwrap_or_default();
    let what = if has_contours {
        What::Contour
    } else if selection.is_empty() {
        What::Page
    } else {
        What::Selection
    };
    let s = &mut app.settings.cutter;
    if s.machines.is_empty() {
        s.machines.push(Machine { name: crate::i18n::t("Cutter"), ..Default::default() });
    }
    s.machine = s.machine.min(s.machines.len() - 1);
    let tab = if s.machines[s.machine].is_connected() { 0 } else { 2 };
    app.dialogs.cutter.send = Some(SendState { what, copies: 1, tab, selection, has_contours, job: None, printers: None, delete: false, replace: None, sent: false });
}

impl SendState {
    fn options(&self, s: &CutterSettings, page: usize) -> HpglOptions {
        let m = &s.machines[s.machine];
        HpglOptions {
            page,
            only: (self.what == What::Selection).then(|| self.selection.clone()),
            cut_contour_only: self.what == What::Contour,
            units_per_inch: m.units_per_inch.max(1.0),
            tolerance: m.tolerance.max(0.001),
            scale: 1.0,
            origin: HpglOrigin::ObjectsBottomLeft,
            fills: if self.what == What::Contour { FillHandling::OutlinesOnly } else { s.send_fills },
            pens: vec![],
            one_pen: true,
            velocity: m.velocity,
            force: m.force,
            knife: m.knife,
            copies: self.copies,
            gap: s.send_gap,
        }
    }
}

pub fn show(app: &mut AnyVectorApp, ctx: &egui::Context) {
    follow(app);
    let Some(mut st) = app.dialogs.cutter.send.take() else { return };
    let paper = lengths::paper(app);
    let page = app.doc().map(|d| d.page).unwrap_or(0);
    let opts = st.options(&app.settings.cutter, page);
    if st.job.as_ref().is_none_or(|(o, _)| *o != opts) {
        let job = app.finished_doc().map(|(doc, _)| hpgl::job(&doc, &opts)).unwrap_or_default();
        st.job = Some((opts.clone(), job));
    }
    let (mut send, mut close) = (false, false);
    let s = &mut app.settings.cutter;
    let sending = app.dialogs.cutter.sending.as_ref().map(|(job, _)| job);
    let ((), dismissed) = window(ctx, "send_to_cutter", TITLE, vec2(864.0, 520.0), |ui| {
        ui.add_space(6.0);
        machines(ui, s, &mut st);
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(LABEL + FIELD + 78.0);
                tabs(ui, &mut st.tab, &["Job".to_string(), "Knife".to_string(), "Connection".to_string()]);
                match st.tab {
                    0 => what(ui, s, &mut st, paper),
                    1 => knife(ui, &mut s.machines[s.machine], paper),
                    _ => connection(ui, &mut s.machines[s.machine], &mut st.printers),
                }
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                let job = st.job.as_ref().map(|(_, j)| j);
                picture(ui, job, vec2(ui.available_width(), 318.0));
                ui.add_space(4.0);
                figures(ui, job, paper);
            });
        });
        (send, close) = bottom(ui, s, &st, sending);
    });
    // what was changed shows in the next frame
    if st.options(&app.settings.cutter, page) != opts {
        ctx.request_repaint();
    }
    if st.delete {
        let s = &mut app.settings.cutter;
        let text = format!("Delete the settings of \"{}\"?", s.machines[s.machine].name);
        if let Some(yes) = super::question(ctx, "delete_cutter", TITLE, &text, 150.0) {
            st.delete = false;
            if yes {
                s.machines.remove(s.machine);
                s.machine = s.machine.min(s.machines.len() - 1);
            }
        }
        close = false;
    } else if let Some(file) = st.replace.clone() {
        let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if let Some(yes) = super::question(ctx, "replace_plotter_file", TITLE, &format!("{name} already exists.\nDo you want to replace it?"), 150.0) {
            st.replace = None;
            if yes {
                begin(app, &mut st, file, ctx);
            }
        }
        (send, close) = (false, false);
    } else {
        close |= dismissed;
    }
    if send {
        start(app, &mut st, ctx);
    }
    if send || close {
        for m in &mut app.settings.cutter.machines {
            if m.name.trim().is_empty() {
                m.name = crate::i18n::t("Cutter");
            }
        }
        app.settings.save();
    }
    if !close {
        app.dialogs.cutter.send = Some(st);
    }
}

/// The list of the cutters.
fn machines(ui: &mut Ui, s: &mut CutterSettings, st: &mut SendState) {
    row(ui, "Cutter:", LABEL, |ui| {
        egui::ComboBox::from_id_salt("send_machine").selected_text(verbatim(&s.machines[s.machine].name, theme::TEXT(), 12.5)).width(FIELD).truncate().show_ui(ui, |ui| {
            for (i, m) in s.machines.iter().enumerate() {
                ui.selectable_value(&mut s.machine, i, verbatim(&m.name, theme::TEXT(), 12.5));
            }
        });
        if button(ui, "New", true) {
            let base = crate::i18n::t("Cutter");
            let name = (2..).map(|i| format!("{base} {i}")).find(|n| s.machines.iter().all(|m| m.name != *n)).unwrap_or(base);
            s.machines.push(Machine { name, ..Default::default() });
            s.machine = s.machines.len() - 1;
            st.tab = 2;
        }
        st.delete |= button(ui, "Delete", s.machines.len() > 1);
    });
}

fn what(ui: &mut Ui, s: &mut CutterSettings, st: &mut SendState, (unit, m): (Unit, Measure)) {
    row(ui, "Cut:", LABEL, |ui| ui.radio_value(&mut st.what, What::Page, "Current page"));
    row(ui, "", LABEL, |ui| ui.add_enabled_ui(!st.selection.is_empty(), |ui| ui.radio_value(&mut st.what, What::Selection, "Selection")));
    row(ui, "", LABEL, |ui| ui.add_enabled_ui(st.has_contours, |ui| ui.radio_value(&mut st.what, What::Contour, "Cut contour lines")));
    row(ui, "Fill type:", LABEL, |ui| {
        ui.add_enabled_ui(st.what != What::Contour, |ui| {
            let mut f = (st.what != What::Contour && s.send_fills == FillHandling::FilledAsOutline) as usize;
            if combo(ui, "send_fills", &mut f, &["Outlines only", "Filled objects as outlines"], FIELD) {
                s.send_fills = if f == 1 { FillHandling::FilledAsOutline } else { FillHandling::OutlinesOnly };
            }
        });
    });
    row(ui, "Copies:", LABEL, |ui| ui.add(egui::DragValue::new(&mut st.copies).range(1..=999)));
    row(ui, "Gap:", LABEL, |ui| ui.add_enabled_ui(st.copies > 1, |ui| lengths::drag(ui, &mut s.send_gap, unit, m.dpi, 0.0..=72000.0, unit.decimals())));
    note(ui, "Text is cut as curves. Bitmaps are left out.");
}

fn knife(ui: &mut Ui, m: &mut Machine, paper: (Unit, Measure)) {
    let (unit, measure) = paper;
    knife_rows(ui, &mut m.knife, paper, LABEL);
    row(ui, "Speed:", LABEL, |ui| optional(ui, &mut m.velocity, 20, 1..=200, " cm/s"));
    row(ui, "Force:", LABEL, |ui| optional(ui, &mut m.force, 80, 1..=1000, " g"));
    row(ui, "Curve resolution:", LABEL, |ui| lengths::drag(ui, &mut m.tolerance, unit, measure.dpi, 0.005..=7.2, lengths::width_decimals(unit)));
    row(ui, "Plotter units:", LABEL, |ui| ui.add(egui::DragValue::new(&mut m.units_per_inch).range(1.0..=10000.0).speed(1.0).suffix(" per inch")));
    note(ui, KNIFE_NOTE);
}

fn connection(ui: &mut Ui, m: &mut Machine, printers: &mut Option<Vec<String>>) {
    let field = |ui: &mut Ui, v: &mut String, hint: &str| ui.add(egui::TextEdit::singleline(v).hint_text(hint).desired_width(FIELD - 8.0));
    row(ui, "Name:", LABEL, |ui| field(ui, &mut m.name, ""));
    row(ui, "Connection:", LABEL, |ui| choice(ui, "send_link", &mut m.link, Link::ALL, Link::name));
    match m.link {
        Link::Printer => {
            let printers = printers.get_or_insert_with(crate::printing::printers);
            row(ui, "Printer:", LABEL, |ui| {
                ui.add_enabled_ui(!printers.is_empty(), |ui| {
                    let shown: egui::WidgetText = if printers.is_empty() { "(no printer)".into() } else { verbatim(&m.printer, theme::TEXT(), 12.5).into() };
                    egui::ComboBox::from_id_salt("send_printer").selected_text(shown).width(FIELD).truncate().show_ui(ui, |ui| {
                        for p in printers.iter() {
                            ui.selectable_value(&mut m.printer, p.clone(), verbatim(p, theme::TEXT(), 12.5));
                        }
                    });
                });
            });
            note(ui, "The cutter gets the job as it is, not through its printer driver.");
        }
        Link::Serial => {
            row(ui, "Port:", LABEL, |ui| found(ui, &mut m.port, if cfg!(windows) { "COM3" } else { "/dev/ttyUSB0" }, serial::ports));
            row(ui, "Baud rate:", LABEL, |ui| choice(ui, "send_baud", &mut m.line.baud, &serial::BAUD_RATES, |b| b.to_string()));
            row(ui, "Parity:", LABEL, |ui| choice(ui, "send_parity", &mut m.line.parity, &serial::Parity::ALL, serial::Parity::name));
            row(ui, "Handshake:", LABEL, |ui| choice(ui, "send_handshake", &mut m.line.handshake, &serial::Handshake::ALL, serial::Handshake::name));
            note(ui, "8 data bits, 1 stop bit. The cutter must be set to the same values.");
        }
        Link::Network => {
            row(ui, "Address:", LABEL, |ui| field(ui, &mut m.host, "192.168.0.20"));
            row(ui, "Port:", LABEL, |ui| ui.add(egui::DragValue::new(&mut m.tcp_port).range(1..=65535)));
        }
        Link::Device => row(ui, "Device file:", LABEL, |ui| found(ui, &mut m.device, "/dev/usb/lp0", plotter::devices)),
        Link::File => note(ui, "You choose the file each time you send."),
    }
}

/// A combo box over the values of an option.
fn choice<T: Copy + PartialEq, N: Into<egui::WidgetText>>(ui: &mut Ui, id: &str, v: &mut T, all: &[T], name: impl Fn(T) -> N) {
    egui::ComboBox::from_id_salt(id).selected_text(name(*v)).width(FIELD).show_ui(ui, |ui| {
        for x in all {
            ui.selectable_value(v, *x, name(*x));
        }
    });
}

/// A name that can be typed, or picked from the ones found on this computer.
fn found(ui: &mut Ui, v: &mut String, hint: &str, find: fn() -> Vec<String>) {
    ui.spacing_mut().item_spacing.x = 0.0;
    ui.add_sized(vec2(FIELD - 18.0, 22.0), egui::TextEdit::singleline(v).hint_text(hint));
    let b = ui.add_sized(vec2(18.0, 22.0), egui::Button::new(""));
    crate::widgets::chevron(ui.painter(), b.rect.center(), 3.0, theme::TEXT());
    egui::Popup::menu(&b).show(|ui| {
        ui.set_min_width(FIELD);
        let names = find();
        if names.is_empty() {
            ui.label("(none found)");
        }
        for n in names {
            if ui.selectable_label(*v == n, verbatim(&n, theme::TEXT(), 12.5)).clicked() {
                *v = n;
            }
        }
    });
}

const CUT: Color32 = Color32::BLACK;
const TRAVEL: Color32 = Color32::from_rgb(0x3d, 0x9b, 0xe9);

/// The job on the material: the lines of the knife, and its way between them. The origin is at the bottom left.
fn picture(ui: &mut Ui, job: Option<&Job>, size: Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 2.0, theme::FIELD());
    let lines = || job.into_iter().flat_map(|j| &j.pens).flat_map(|(_, lines)| lines);
    if lines().next().is_none() {
        p.text(rect.center(), egui::Align2::CENTER_CENTER, "There is nothing to cut.", egui::FontId::proportional(12.5), theme::TEXT_DIM());
        return;
    }
    let (w, h) = lines().flatten().fold((1, 1), |(w, h), q| (q.0.max(w), q.1.max(h)));
    let room = rect.shrink(12.0).size();
    let k = (room.x / w as f32).min(room.y / h as f32);
    let sheet = Rect::from_center_size(rect.center(), vec2(w as f32, h as f32) * k);
    p.rect_filled(sheet.expand(6.0), 0.0, Color32::WHITE);
    let to = |q: &(i64, i64)| pos2(sheet.left() + q.0 as f32 * k, sheet.bottom() - q.1 as f32 * k);
    let mut at = to(&(0, 0));
    for l in lines() {
        p.line_segment([at, to(&l[0])], Stroke::new(1.0, TRAVEL));
        at = to(&l[l.len() - 1]);
    }
    for l in lines() {
        // points closer than a pixel add nothing
        let mut pts = vec![to(&l[0])];
        for q in l[1..].iter().map(to) {
            if (q - pts[pts.len() - 1]).length_sq() > 0.5 {
                pts.push(q);
            }
        }
        pts.push(to(&l[l.len() - 1]));
        p.add(Shape::line(pts, Stroke::new(1.0, CUT)));
    }
}

/// The size of the job and the ways of the knife, which also say what the lines of the picture are.
fn figures(ui: &mut Ui, job: Option<&Job>, (unit, m): (Unit, Measure)) {
    let Some(j) = job else { return };
    let text = |pt: f64| unit.format_trim(pt, m, unit.decimals());
    let mark = |ui: &mut Ui, c: Option<Color32>| {
        let (r, _) = ui.allocate_exact_size(vec2(22.0, 18.0), Sense::hover());
        if let Some(c) = c {
            ui.painter().rect_filled(Rect::from_center_size(r.center(), vec2(22.0, 8.0)), 0.0, Color32::WHITE);
            ui.painter().hline(r.x_range().shrink(3.0), r.center().y, Stroke::new(1.5, c));
        }
    };
    for (color, label, value) in [(None, "Size:", format!("{} x {}", text(j.size.0), text(j.size.1))), (Some(CUT), "Cut length:", text(j.drawn)), (Some(TRAVEL), "Without cutting:", text(j.travel))] {
        ui.horizontal(|ui| {
            mark(ui, color);
            ui.add_sized(vec2(132.0, 18.0), egui::Label::new(label).halign(egui::Align::Min));
            ui.label(value);
        });
    }
}

/// How the job on its way is doing, or why there can be none, and the buttons: (send, close).
fn bottom(ui: &mut Ui, s: &CutterSettings, st: &SendState, sending: Option<&Sending>) -> (bool, bool) {
    let (mut send, mut close) = (false, false);
    let connected = s.machines[s.machine].is_connected();
    let empty = st.job.as_ref().is_none_or(|(_, j)| j.drawn == 0.0);
    super::footer(ui, 24.0, |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = button(ui, "Close", true);
                ui.add_space(4.0);
                send = ok_button(ui, "Send", connected && !empty && sending.is_none());
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if let Some(job) = sending {
                        if button(ui, "Stop", !job.is_stopping()) {
                            job.stop();
                        }
                        ui.add(egui::ProgressBar::new(job.done()).desired_width(150.0).desired_height(16.0).show_percentage());
                        ui.add(egui::Label::new(status(job)).truncate());
                    } else if !connected {
                        note(ui, "Set up the connection of the cutter first.");
                    }
                });
            });
        });
    });
    (send, close)
}

pub(crate) fn status(job: &Sending) -> String {
    if job.is_stopping() {
        "Stopping...".into()
    } else if job.is_waiting() {
        format!("Waiting for \"{}\"...", job.machine)
    } else {
        format!("Sending to \"{}\"...", job.machine)
    }
}

fn start(app: &mut AnyVectorApp, st: &mut SendState, ctx: &egui::Context) {
    let Some(d) = app.doc() else { return };
    let s = &app.settings.cutter;
    let mut file = PathBuf::new();
    if s.machines[s.machine].link == Link::File {
        let Some(p) = super::save_options::pick_file(TITLE, plotter::FILE_TYPE, "plt", &format!("{}.plt", d.stem())) else { return };
        file = p;
        if file.extension().is_none() {
            file.set_extension("plt");
            if file.exists() {
                // the system dialog asked about another name
                st.replace = Some(file);
                return;
            }
        }
    }
    begin(app, st, file, ctx);
}

/// Sends the job, to `file` when the cutter is one.
fn begin(app: &mut AnyVectorApp, st: &mut SendState, file: PathBuf, ctx: &egui::Context) {
    let (Some((opts, job)), Some(d)) = (&st.job, app.doc()) else { return };
    let s = &app.settings.cutter;
    let m = &s.machines[s.machine];
    let done = if m.link == Link::File { format!("Exported {}", file.display()) } else { format!("Sent to \"{}\".", m.name) };
    let job = Sending::start(m, file, d.stem(), job.hpgl(opts).into_bytes(), ctx);
    app.dialogs.cutter.sending = Some((job, done));
    st.sent = true;
}

/// Looks after the job on its way: says how it ended, and that there is one while the dialog is closed.
pub(crate) fn follow(app: &mut AnyVectorApp) {
    let cutter = &mut app.dialogs.cutter;
    let Some((job, done)) = &cutter.sending else { return };
    let Some(end) = job.poll() else {
        if cutter.send.is_none() && app.message.is_none() {
            let text = status(job);
            app.flash(text);
        }
        return;
    };
    let (done, stopped) = (done.clone(), format!("Stopped sending to \"{}\".", job.machine));
    cutter.sending = None;
    match end {
        Ok(End::Sent) => {
            if cutter.send.as_ref().is_some_and(|s| s.sent) {
                cutter.send = None;
            }
            app.flash(done);
        }
        Ok(End::Stopped) => app.flash(stopped),
        Err(e) => app.dialogs.message_box = Some((TITLE.into(), e)),
    }
}
