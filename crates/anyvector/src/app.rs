//! Main application: window layout and global state.

use crate::commands::Cmd;
use crate::dialogs::Dialogs;
use crate::dockers::DockerState;
use crate::docview::DocView;
use crate::icons::Icons;
use crate::menus::BarSpot;
use crate::settings::Settings;
use crate::theme;
use crate::tools::{ToolId, ToolState};
use egui::{Frame, Margin};
use vector_core::{Color, Object};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize, serde::Deserialize)]
pub enum Toolbar {
    MenuBar,
    StatusBar,
    Standard,
    PropertyBar,
    Toolbox,
    Zoom,
    Text,
    Layout,
    Transform,
    Macros,
    Internet,
    ProjectTimer,
    ParallelDrawing,
}

impl Toolbar {
    pub const EXTRA: [Toolbar; 8] = [Toolbar::Zoom, Toolbar::Text, Toolbar::Layout, Toolbar::Transform, Toolbar::Macros, Toolbar::Internet, Toolbar::ProjectTimer, Toolbar::ParallelDrawing];
    pub fn name(self) -> &'static str {
        match self {
            Toolbar::MenuBar => "Menu bar",
            Toolbar::StatusBar => "Status bar",
            Toolbar::Standard => "Standard",
            Toolbar::PropertyBar => "Property bar",
            Toolbar::Toolbox => "Toolbox",
            Toolbar::Zoom => "Zoom",
            Toolbar::Text => "Text",
            Toolbar::Layout => "Layout",
            Toolbar::Transform => "Transform",
            Toolbar::Macros => "Macros",
            Toolbar::Internet => "Internet",
            Toolbar::ProjectTimer => "Project timer",
            Toolbar::ParallelDrawing => "Parallel Drawing",
        }
    }
}

/// Clipboard contents (internal; also mirrored to the system clipboard as SVG/PNG when possible).
#[derive(Clone, Default)]
pub struct Clip {
    pub objects: Vec<Object>,
    pub images: std::collections::BTreeMap<u64, vector_core::document::ImageData>,
    pub symbols: Vec<vector_core::document::SymbolDef>,
    /// The rotation center moved for the copied objects: their bounds then, and where it was.
    pub pivot: Option<(kurbo::Rect, kurbo::Point)>,
}

pub struct Message {
    pub text: String,
    pub until: f64,
}

pub struct AnyVectorApp {
    pub docs: Vec<DocView>,
    /// Index into `docs`; `None` = the Home (Welcome screen) tab.
    pub active: Option<usize>,
    /// The page the Welcome Screen shows.
    pub welcome_page: crate::welcome::Page,
    /// The Welcome Screen tab is open (its X closes it; Help ▸ Welcome Screen opens it again).
    pub home_open: bool,
    pub settings: Settings,
    pub icons: Icons,
    pub tool: ToolId,
    /// What each toolbox slot shows and which kind each tool was last used as.
    pub toolbox: crate::toolbox::ToolboxState,
    pub ts: ToolState,
    pub dockers: DockerState,
    pub dialogs: Dialogs,
    pub clip: Clip,
    pub pending: Vec<Cmd>,
    pub message: Option<Message>,
    pub untitled_counter: usize,
    pub fullscreen_preview: bool,
    /// View ▸ Preview Selected Only: the full-screen preview shows the selection only.
    pub preview_selected: bool,
    /// View ▸ Page ▸ Printable Area: the default printer's paper (landscape, paper).
    pub printable_paper: Option<(bool, crate::printing::Paper)>,
    pub quit_requested: bool,
    /// The window closes without asking (any more).
    pub allow_close: bool,
    /// The window was to be closed and stays: what there is to ask comes at the end of the next frame.
    closing: bool,
    pub last_cmd: Option<Cmd>,
    /// Object ▸ Rollover ▸ Rollover Live Preview.
    pub rollover_live: bool,
    /// Window ▸ Cascade / Tile Horizontally / Tile Vertically: 0 tabs (Combine Windows, Dock
    /// Window), 1 tiled one above another, 2 tiled side by side, 3 cascaded.
    pub doc_layout: u8,
    /// The rollover under the pointer during the live preview, and the state it shows.
    pub rollover_hot: Option<(vector_core::ObjId, u8)>,
    pub recording: Option<crate::scripting::Recorder>,
    pub temp_script: String,
    pub default_fill: Color,
    pub start_time: std::time::Instant,
    /// The graphics adapter the window renders with (Help > About > System Info).
    pub gpu: String,
    /// The window can also be drawn without the graphics card (see `renderer.rs`).
    pub has_software_gpu: bool,
    pub splash: Option<crate::splash::Splash>,
    /// Linux (X11): the main window is maximized again if the desktop undid it.
    pub maximize_again: Option<crate::splash::MaximizeAgain>,
    pub palettes: crate::palette::PaletteState,
    pub status_hover: String,
    pub cursor_doc: Option<kurbo::Point>,
    pub ai: crate::ai::AiState,
    /// Product updates (Help ▸ Updates).
    pub update: crate::updater::UpdateState,
    pub frame_count: u64,
    /// The state the last frame left (see `shown_state`).
    shown: u64,
    /// Work running on other threads (printing, uploads): each sends one result, shown as a
    /// status message (Ok) or a message box (Err).
    pub background: Vec<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// Bitmaps and inserted objects open in other programs.
    pub outside: crate::outside::Outside,
}

/// The files named on the command line that exist, in order. Names are taken as the system gives
/// them: a Linux file name need not be valid UTF-8 (`std::env::args` would panic on it at start-up
/// when the file manager opens such a file with AnyVector).
fn command_line_files(args: impl Iterator<Item = std::ffi::OsString>) -> Vec<std::path::PathBuf> {
    args.map(std::path::PathBuf::from).filter(|p| p.exists()).collect()
}

/// "NVIDIA GeForce RTX 3080 (Vulkan, NVIDIA 566.36)": the adapter, its API and driver.
fn gpu_name(i: &eframe::egui_wgpu::wgpu::AdapterInfo) -> String {
    let driver = [i.driver.trim(), i.driver_info.trim()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    if driver.is_empty() {
        format!("{} ({:?})", i.name, i.backend)
    } else {
        format!("{} ({:?}, {driver})", i.name, i.backend)
    }
}

impl AnyVectorApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> AnyVectorApp {
        theme::apply(&cc.egui_ctx);
        egui_extras_install(&cc.egui_ctx);
        cc.egui_ctx.add_plugin(crate::pointer::Pointers::default());
        let mut settings = Settings::load();
        // the language chosen in the setup, once per setup
        if let Some((lang, stamp)) = crate::i18n::installer_choice().filter(|_| !cfg!(test)) {
            if settings.installer_lang_stamp != stamp {
                settings.language = lang.code().into();
                settings.installer_lang_stamp = stamp;
                settings.save();
            }
        }
        crate::locations::sync(&settings);
        crate::i18n::init(&settings.language);
        cc.egui_ctx.set_zoom_factor((settings.ui_scale / 100.0) as f32);
        theme::select(&cc.egui_ctx, &settings.theme_name);
        theme::follow_desktop(&mut settings.desktop_color, &theme::DARK);
        theme::remember_window(cc);
        // warm the font database in the background (first text layout is otherwise slow)
        std::thread::spawn(vector_core::text::preload_fonts);
        let mut app = AnyVectorApp {
            docs: vec![],
            active: None,
            welcome_page: Default::default(),
            home_open: true,
            dockers: DockerState::from_settings(&settings),
            palettes: crate::palette::PaletteState::new(&settings),
            settings,
            icons: Icons::default(),
            tool: ToolId::Pick,
            toolbox: Default::default(),
            ts: ToolState::default(),
            dialogs: Dialogs::default(),
            clip: Clip::default(),
            pending: vec![],
            message: None,
            untitled_counter: 0,
            fullscreen_preview: false,
            preview_selected: false,
            printable_paper: None,
            quit_requested: false,
            allow_close: false,
            closing: false,
            last_cmd: None,
            rollover_live: false,
            doc_layout: 0,
            rollover_hot: None,
            recording: None,
            temp_script: String::new(),
            default_fill: Color::BLACK,
            start_time: std::time::Instant::now(),
            splash: Some(crate::splash::Splash::new(crate::splash::transparent(cc.gl.is_some()))),
            maximize_again: None,
            status_hover: String::new(),
            cursor_doc: None,
            ai: Default::default(),
            update: Default::default(),
            frame_count: 0,
            shown: 0,
            background: vec![],
            outside: Default::default(),
            gpu: cc.wgpu_render_state.as_ref().map(|rs| gpu_name(&rs.adapter.get_info())).unwrap_or_else(|| crate::renderer::opengl_name(cc)),
            has_software_gpu: crate::renderer::has_software(cc),
        };
        // the outline of new objects, as the user left it (Outline Pen with nothing selected)
        app.ts.default_outline = app.settings.default_outline.clone();
        // command line: open files
        for p in command_line_files(std::env::args_os().skip(1)) {
            app.open_later(&p);
        }
        if app.settings.startup == crate::settings::StartupAction::Nothing {
            app.home_open = false;
        }
        if !app.dialogs.opening.busy() {
            match app.settings.startup {
                crate::settings::StartupAction::NewDocument => app.pending.push(Cmd::New),
                crate::settings::StartupAction::OpenDocument => app.pending.push(Cmd::Open),
                crate::settings::StartupAction::OpenLastEdited => {
                    if let Some(p) = app.settings.recent_files.first().cloned() {
                        app.open_later(&p);
                    }
                }
                _ => {}
            }
        }
        crate::updater::startup(&mut app);
        if app.settings.ui_language_ask && !cfg!(test) {
            app.dialogs.ask_language = true;
        }
        app
    }

    pub fn doc(&self) -> Option<&DocView> {
        self.active.and_then(|i| self.docs.get(i))
    }

    pub fn doc_mut(&mut self) -> Option<&mut DocView> {
        self.active.and_then(move |i| self.docs.get_mut(i))
    }

    pub fn has_doc(&self) -> bool {
        self.doc().is_some()
    }

    pub fn has_selection(&self) -> bool {
        self.doc().map(|d| !d.selection.is_empty()).unwrap_or(false)
    }

    pub fn time(&self) -> f64 {
        self.start_time.elapsed().as_secs_f64()
    }

    pub fn flash(&mut self, text: impl Into<String>) {
        let until = self.time() + 4.0;
        self.message = Some(Message { text: text.into(), until });
    }

    pub fn run(&mut self, cmd: Cmd) {
        self.pending.push(cmd);
    }

    /// Sets the outline of new objects (kept between sessions).
    pub fn set_default_outline(&mut self, ol: vector_core::style::Outline) {
        self.settings.default_outline = ol.clone();
        self.ts.default_outline = ol;
    }

    pub fn set_tool(&mut self, t: ToolId) {
        let changed = self.tool != t;
        // the Extrude tool starts with the vanishing point, not with the handles that turn
        let extrude = changed && (t == ToolId::Extrude || self.tool == ToolId::Extrude);
        if changed {
            self.finish_tool();
        }
        self.tool = t;
        self.toolbox.remember(t);
        if let Some(d) = self.doc_mut() {
            if changed {
                d.shadow_sel = None;
            }
            d.rotate_mode &= !extrude;
            if t != ToolId::Shape {
                d.node_sel.clear();
                d.seg_sel = None;
            }
            if t != ToolId::Text {
                d.text_edit = None;
            }
        }
    }

    /// Finish any in-progress tool operation (e.g. a Bézier curve being drawn). The other windows of the drawing have it
    /// then, and all else that was just done here: one of them may come to the front next.
    pub fn finish_tool(&mut self) {
        let ts = std::mem::take(&mut self.ts);
        let mut ts = ts;
        if let Some(i) = self.active {
            if let Some(d) = self.docs.get_mut(i) {
                crate::tools::finish(&mut ts, d, &self.settings);
            }
        }
        self.ts = ts;
        self.sync_windows();
    }

    fn ui_impl(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.frame_count += 1;
        crate::locations::sync(&self.settings);
        if crate::i18n::sync(&self.settings.language) {
            crate::theme::install_fonts(&ctx);
        }
        if let Some(old) = theme::sync(&ctx, &self.settings.theme_name) {
            theme::follow_desktop(&mut self.settings.desktop_color, old);
            for d in self.docs.iter_mut() {
                d.cache.key = 0;
            }
        }
        // Options ▸ Display ▸ Show tooltips
        let delay = if self.settings.show_tooltips { egui::style::Interaction::default().tooltip_delay } else { 1e6 };
        if ctx.global_style().interaction.tooltip_delay != delay {
            ctx.global_style_mut(|s| s.interaction.tooltip_delay = delay);
        }
        theme::sync_window_icons();
        if self.splash.is_none() && theme::sync_window_border(self.settings.window_border) {
            ctx.request_repaint();
        }
        crate::opening::poll(self, &ctx);
        if self.splash.is_some() {
            if crate::splash::show(self, ui) {
                return;
            }
        }
        crate::splash::maximize_again(self, &ctx);
        // Paste looks at the system clipboard once a second (`exec::system_clipboard_has_content`):
        // back from another program, what was copied there counts
        if ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        self.handle_dropped_files(&ctx);
        crate::tools::ime::begin_frame(self);
        crate::shortcuts::handle(self, &ctx);
        self.process_pending(&ctx);
        // a shadow clicked (#106) stays chosen only while its object is the selection
        for d in self.docs.iter_mut() {
            d.prune_shadow_sel();
        }
        let left = !self.dialogs.any_modal_open() && crate::widgets::leave_field(&ctx, self.doc().map(|d| d.canvas_rect));
        crate::widgets::set_owner(&ctx, self.doc().map(|d| (d.uid, &d.selection)));
        crate::dockers::coled::publish(self, &ctx);
        crate::ai::poll(self, &ctx);
        self.poll_background(&ctx);

        if self.fullscreen_preview {
            crate::canvas::fullscreen_preview(self, ui);
            self.close_or_ask(&ctx);
            return;
        }

        let bar = Frame::new().fill(theme::BAR()).inner_margin(Margin::symmetric(2, 0));
        if self.settings.show_menu_bar {
            let r = egui::Panel::top("menubar").frame(Frame::new().fill(theme::BAR_DARK()).inner_margin(Margin::symmetric(4, 0))).exact_size(crate::menus::MENU_BAR_HEIGHT).show(ui, |ui| {
                crate::menus::menu_bar(self, ui);
            });
            crate::menus::command_bar_context(self, &r.response, BarSpot::MenuBar);
        }
        if self.settings.show_standard {
            let r = egui::Panel::top("standard").frame(bar.stroke(egui::Stroke::NONE)).exact_size(34.0).show(ui, |ui| {
                crate::toolbar::standard(self, ui);
            });
            crate::menus::command_bar_context(self, &r.response, BarSpot::Toolbar("Standard"));
        }
        // the Project Timer docks under the standard toolbar; the other optional toolbars float
        if self.settings.extra_toolbars.iter().any(|s| s == Toolbar::ProjectTimer.name()) {
            let r = egui::Panel::top("tb_project_timer").frame(bar).exact_size(32.0).show(ui, |ui| {
                crate::toolbar::docked(self, ui, Toolbar::ProjectTimer);
            });
            crate::menus::command_bar_context(self, &r.response, BarSpot::Toolbar("Project timer"));
        }
        self.floating_toolbars(ui.ctx());
        if self.settings.show_property_bar {
            let r = egui::Panel::top("propbar").frame(bar).exact_size(44.0).show(ui, |ui| {
                crate::propbar::property_bar(self, ui);
            });
            crate::menus::command_bar_context(self, &r.response, BarSpot::Toolbar("Property Bar"));
        }
        if self.settings.show_status_bar {
            let r = egui::Panel::bottom("status").frame(Frame::new().fill(theme::BAR()).inner_margin(Margin::symmetric(4, 0))).exact_size(30.0).show(ui, |ui| {
                crate::statusbar::status_bar(self, ui);
            });
            crate::menus::command_bar_context(self, &r.response, BarSpot::StatusBar);
        }
        if self.settings.show_toolbox {
            let r = egui::Panel::left("toolbox").frame(Frame::new().fill(theme::BAR()).inner_margin(Margin { left: 2, right: 0, top: 4, bottom: 4 })).exact_size(33.0).show(ui, |ui| {
                crate::toolbox::toolbox(self, ui);
            });
            crate::menus::command_bar_context(self, &r.response, BarSpot::Toolbar("Toolbox"));
        }
        // the dockers docked on the left, inside the toolbox
        crate::dockers::side_panel(self, ui, crate::dockers::DockerSide::Left);
        // the open palettes: the default one at the edge, the others docked to its left
        for i in 0..self.palettes.palettes.len() {
            if i == 0 && !self.settings.default_palette_visible {
                continue;
            }
            let id = if i == 0 { "palette".to_string() } else { format!("palette{i}") };
            egui::Panel::right(id.as_str()).frame(Frame::new().fill(theme::BAR()).inner_margin(Margin::symmetric(1, 2))).exact_size(crate::palette::column_width(&self.settings)).show(ui, |ui| {
                crate::palette::palette_column(self, ui, i);
            });
        }
        // the dockers docked on the right, inside the palettes
        crate::dockers::side_panel(self, ui, crate::dockers::DockerSide::Right);
        if self.settings.doc_palette_visible {
            egui::Panel::bottom("docpalette").frame(Frame::new().fill(theme::BG()).inner_margin(Margin::symmetric(2, 0))).exact_size(24.0).show(ui, |ui| {
                crate::palette::document_palette(self, ui);
            });
        }
        if left {
            // what was typed is in before the drawing takes the press
            crate::dockers::floats(self, &ctx);
            crate::widgets::left(&ctx);
            self.process_pending(&ctx);
        }
        let central = egui::CentralPanel::default().frame(Frame::new().fill(theme::BG())).show(ui, |ui| {
            if self.doc_layout != 0 && self.docs.len() > 1 && self.active.is_some() {
                crate::canvas::arranged_windows(self, ui);
            } else {
                crate::tabs::tab_strip(self, ui);
                if self.active.is_some() {
                    crate::canvas::drawing_window(self, ui);
                } else if self.home_open {
                    crate::welcome::welcome(self, ui);
                }
            }
        });
        // the floating dockers, over the drawing window
        if !left {
            crate::dockers::floats(self, &ctx);
        }
        crate::dialogs::show(self, &ctx);
        // an item dragged onto, along or off a command bar
        crate::customize::end_frame(self, &ctx);
        // a docker tab or group dragged to another place
        crate::dockers::end_frame(self, &ctx, central.response.rect);
        self.show_message(&ctx);
        self.process_pending(&ctx);
        self.sync_windows();
        self.report_unsaved_settings();
        // window title
        let title = match self.doc() {
            Some(d) => format!("{} - [{}]", vector_core::APP_NAME, d.display_name()),
            None => vector_core::APP_NAME.to_string(),
        };
        theme::sync_window_title(&ctx, title);
        self.close_or_ask(&ctx);
        if crate::settings::save_error_waits() && self.dialogs.message_box.is_none() {
            ctx.request_repaint();
        }
        // the bars and dockers drawn before a change show it in the next frame; when nothing
        // changed, no more frames are drawn until something happens (#174)
        let shown = self.shown_state();
        if std::mem::replace(&mut self.shown, shown) != shown {
            ctx.request_repaint();
        }
    }

    /// Settings that could not be written are said once, with the reason (see `settings::SaveReport`).
    fn report_unsaved_settings(&mut self) {
        if self.dialogs.message_box.is_none() {
            if let Some(text) = crate::settings::take_save_error() {
                self.dialogs.message_box = Some((vector_core::APP_NAME.to_string(), text));
            }
        }
    }

    /// A stamp of what the window shows of the document, the tool and the messages.
    fn shown_state(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.active, self.docs.len(), self.tool, self.home_open, self.pending.len()).hash(&mut h);
        (self.message.as_ref().map(|m| m.until.to_bits()), self.dialogs.any_modal_open()).hash(&mut h);
        if let Some(d) = self.doc() {
            (d.uid, d.history.revision, d.history.is_modified(), d.cache.key).hash(&mut h);
            (d.zoom.to_bits(), d.origin.x.to_bits(), d.origin.y.to_bits()).hash(&mut h);
            (d.page, d.layer, d.on_master, d.rotate_mode, d.text_edit.as_ref().map(|t| (t.obj, t.caret, t.anchor))).hash(&mut h);
            (&d.selection, &d.node_sel, &d.focus, self.ts.fill_node).hash(&mut h);
            let g = &d.guide_sel;
            (&g.items, g.rotate, g.center.map(|c| (c.x.to_bits(), c.y.to_bits()))).hash(&mut h);
        }
        h.finish()
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        if self.background.is_empty() {
            return;
        }
        let mut done = vec![];
        self.background.retain(|rx| match rx.try_recv() {
            Ok(r) => {
                done.push(r);
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        for r in done {
            match r {
                // File ▸ Acquire Image: the scanned image to import, or the chosen WIA device
                Ok(m) if m.starts_with("\u{1}import:") => {
                    let p = std::path::PathBuf::from(&m["\u{1}import:".len()..]);
                    self.import_path(&p, None);
                    let _ = std::fs::remove_file(&p);
                }
                Ok(m) if m.starts_with("\u{1}wia:") => {
                    self.settings.wia_device = Some(m["\u{1}wia:".len()..].to_string());
                    self.flash("Scanner selected.");
                }
                Ok(m) if m.is_empty() => {}
                Ok(m) => self.flash(m),
                Err(e) => self.dialogs.message_box = Some((vector_core::APP_NAME.to_string(), e)),
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }

    fn show_message(&mut self, ctx: &egui::Context) {
        let now = self.time();
        if let Some(m) = &self.message {
            if now > m.until {
                self.message = None;
                return;
            }
            let text = m.text.clone();
            egui::Area::new(egui::Id::unique("flash")).anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -70.0)).order(egui::Order::Tooltip).interactable(false).show(ctx, |ui| {
                Frame::new().fill(theme::BUTTON()).stroke(egui::Stroke::new(1.0, theme::SEP())).corner_radius(3.0).inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(text).color(theme::TEXT())).extend());
                });
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        for f in files {
            let p = f.path().to_path_buf();
            if !p.as_os_str().is_empty() {
                self.open_or_import(&p, None);
            }
        }
    }

    pub fn process_pending(&mut self, ctx: &egui::Context) {
        let mut guard = 0;
        // what comes after an Open, in a script, is for the drawing it opens: it waits until that is there
        while !self.pending.is_empty() && guard < 64 && !self.dialogs.opening.busy() {
            guard += 1;
            let mut cmds = std::mem::take(&mut self.pending).into_iter();
            while let Some(c) = cmds.next() {
                self.execute(ctx, c);
                if self.dialogs.opening.busy() {
                    self.pending.splice(0..0, cmds);
                    break;
                }
            }
        }
        if guard > 0 {
            // what a command did shows in the next frame, also when no input asks for one
            ctx.request_repaint();
        }
    }

    /// Whether the window that is to be closed stays, as there is something to ask or to finish first.
    /// With `ask` that is shown.
    fn stays_open(&mut self, ask: bool) -> bool {
        crate::outside::look(self);
        // (nothing has looked after the job while no frame was drawn)
        crate::dialogs::send_cutter::follow(self);
        if self.dialogs.save_options.is_some() || self.dialogs.replace_original.is_some() {
            // a save is being asked about (Linux): answer it first, as Windows' save dialog
            // blocks the main window
        } else if self.dialogs.cutter.sending.as_ref().is_some_and(|(job, _)| !job.is_stopping()) {
            // the knife would stay down in the material: the job is to end, or to be stopped, first
            if ask {
                crate::dialogs::send_cutter::open(self);
            }
        } else if self.dialogs.script_editor.as_ref().is_some_and(|s| s.dirty) {
            if let Some(s) = self.dialogs.script_editor.as_mut().filter(|_| ask) {
                s.then = Some(crate::dialogs::forms::AfterScript::Quit);
            }
        } else if self.docs.iter().any(|d| d.history.is_modified()) {
            self.dialogs.confirm_quit |= ask;
        } else {
            return false;
        }
        true
    }

    /// At the end of a frame: a window that is to be closed asks first, or closes.
    fn close_or_ask(&mut self, ctx: &egui::Context) {
        let closing = std::mem::take(&mut self.closing) || ctx.input(|i| i.viewport().close_requested());
        // what was said about the drawings saved on the way out is read first
        let read = self.dialogs.cdr_note.is_none() && self.dialogs.message_box.is_none();
        if !closing && !(self.quit_requested && read) {
            return;
        }
        self.quit_requested = false;
        let mut stays = !self.allow_close && self.stays_open(true);
        if !stays {
            self.dockers.save(&mut self.settings);
            self.settings.save();
            // the window stays to say that this failed; closing it again closes it
            stays = crate::settings::save_error_waits();
        }
        self.allow_close = !stays;
        if stays && self.fullscreen_preview {
            crate::canvas::leave_fullscreen_preview(self, ctx);
        }
        ctx.send_viewport_cmd(if stays { egui::ViewportCommand::CancelClose } else { egui::ViewportCommand::Close });
    }

    /// The file name of the automatic backup of document `i`. Other open drawings can have the same name: the first one
    /// opened has it alone, the others with a number.
    fn backup_name(&self, i: usize) -> String {
        let stem = self.docs[i].stem();
        let (lower, group) = (stem.to_lowercase(), self.docs[i].group);
        let before: std::collections::BTreeSet<u64> = self.docs.iter().filter(|d| d.group < group && d.stem().to_lowercase() == lower).map(|d| d.group).collect();
        match before.len() {
            0 => format!("AutoBackup_of_{stem}.cdr"),
            n => format!("AutoBackup_of_{stem} ({}).cdr", n + 1),
        }
    }

    fn autosave_tick(&mut self, ctx: &egui::Context) {
        if !self.settings.auto_backup {
            return;
        }
        let now = self.time();
        let interval = self.settings.auto_backup_minutes.max(1) as f64 * 60.0;
        let dir = self.settings.auto_backup_dir.clone().unwrap_or_else(crate::platform::backups_dir);
        // the window draws no frames while nothing happens: one is due when the next backup is
        if let Some(due) = self.docs.iter().filter(|d| d.history.is_modified()).map(|d| d.last_saved_backup + interval - now).reduce(f64::min) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(due.max(1.0)));
        }
        for i in 0..self.docs.len() {
            let name = self.backup_name(i);
            let d = &mut self.docs[i];
            if d.history.is_modified() && now - d.last_saved_backup > interval {
                d.last_saved_backup = now;
                let _ = std::fs::create_dir_all(&dir);
                // CorelDRAW gives its own backups the same names
                let path = crate::file_copy::own_name(&dir.join(name));
                let _ = vector_io::cdr::save(&self.doc_to_save(i), &path, &Default::default());
            }
        }
    }
}

fn egui_extras_install(_ctx: &egui::Context) {}

impl eframe::App for AnyVectorApp {
    /// Runs before each frame, and alone while none is drawn: the window is minimized, or hidden in
    /// another way.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (closing, visible) = ctx.input(|i| (i.viewport().close_requested(), i.viewport().visible()));
        crate::outside::poll(self, ctx, visible == Some(false));
        if closing && !self.allow_close && self.stays_open(false) {
            // the keys and clicks that came with the click on X count before it asks
            self.closing = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if visible == Some(false) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        self.autosave_tick(ctx);
        #[cfg(windows)]
        crate::session_end::prepare(self);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        #[cfg(windows)]
        crate::session_end::begin_frame();
        // colors show and convert through the active document's color profiles
        crate::dialogs::colormgmt::sync(self);
        self.ui_impl(ui);
        #[cfg(windows)]
        crate::session_end::prepare(self);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if let Some(splash) = &self.splash {
            return splash.clear_color();
        }
        [0.149, 0.149, 0.149, 1.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.dockers.save(&mut self.settings);
        self.settings.save();
        // the knife of a cutter that was just stopped is still to be lifted
        if let Some((job, _)) = &self.dialogs.cutter.sending {
            job.wait_stopped();
        }
        // Linux (X11): the clipboard manager keeps what was copied once the program is gone
        crate::dialogs::clipboard::persist_on_exit();
        crate::updater::run_pending_install(self);
    }

    /// Linux: no SVG source pasted as text (see `filter_paste_events`).
    #[cfg(target_os = "linux")]
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        crate::dialogs::clipboard::filter_paste_events(&mut raw_input.events);
    }
}

/// Whether a docker id is currently open.
impl AnyVectorApp {
    /// The optional toolbars that float (Window ▸ Toolbars) and the command bars the user made
    /// (Options ▸ Customization ▸ Command Bars ▸ New): a small window each, with its name and a
    /// close button (unless Show title when toolbar is floating is off). Toolbars opened together
    /// start stacked one under the other.
    fn floating_toolbars(&mut self, ctx: &egui::Context) {
        let mut next = egui::pos2(300.0, 170.0);
        let mut bars: Vec<(String, String, Option<Toolbar>)> = Toolbar::EXTRA
            .into_iter()
            .filter(|t| *t != Toolbar::ProjectTimer && self.settings.extra_toolbars.iter().any(|s| s == t.name()))
            .map(|t| (t.name().to_string(), t.name().to_string(), Some(t)))
            .collect();
        bars.extend(crate::customize::custom_bars(&self.settings).filter(|l| l.shown).map(|l| (l.bar.clone(), l.name.clone(), None)));
        let title_row = self.settings.show_floating_title;
        for (key, name, tb) in bars {
            let mut open = true;
            let r = egui::Window::new(name.as_str())
                .id(egui::Id::unique(("floating_toolbar", key.as_str())))
                .title_bar(false)
                .resizable(false)
                .default_pos(next)
                .frame(Frame::window(&ctx.global_style()).fill(theme::BAR()).inner_margin(Margin::symmetric(6, 3)).corner_radius(2))
                .show(ctx, |ui| {
                    // in several rows when the window is narrower than the toolbar
                    ui.set_max_width((ctx.content_rect().width() - 24.0).min(880.0));
                    // a small title row: the name, and × at the right end once the width is known
                    let title = title_row.then(|| ui.allocate_exact_size(egui::vec2(60.0, 18.0), egui::Sense::hover()).0);
                    match tb {
                        Some(tb) => crate::toolbar::extra(self, ui, tb),
                        None => {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(1.0, 2.0);
                                crate::cmdbar::custom_strip(self, ui, &key);
                            });
                        }
                    }
                    let Some(title) = title else { return };
                    let right = ui.min_rect().right();
                    ui.painter().text(title.left_center(), egui::Align2::LEFT_CENTER, name.as_str(), egui::FontId::proportional(12.0), theme::TEXT());
                    let x = egui::Rect::from_center_size(egui::pos2(right - 7.0, title.center().y), egui::vec2(16.0, 16.0));
                    let xr = ui.interact(x, ui.scope_id().with("close"), egui::Sense::click());
                    if xr.hovered() {
                        ui.painter().rect_filled(x, 2.0, theme::HOVER());
                    }
                    let c = x.center();
                    for d in [egui::vec2(4.0, 4.0), egui::vec2(4.0, -4.0)] {
                        ui.painter().line_segment([c - d, c + d], egui::Stroke::new(1.2, theme::TEXT()));
                    }
                    if xr.clicked() {
                        open = false;
                    }
                });
            if let Some(r) = r {
                next = egui::pos2(next.x, r.response.rect.bottom() + 6.0);
                crate::menus::command_bar_context(self, &r.response, BarSpot::Toolbar(crate::customize::intern(&name)));
            }
            if !open {
                match tb {
                    Some(tb) => self.run(Cmd::ToggleToolbar(tb)),
                    None => {
                        if let Some(l) = self.settings.bar_layouts.iter_mut().find(|l| l.bar == key) {
                            l.shown = false;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// Files given on the command line open whatever their name, including (on Linux) a name
    /// that is not UTF-8; names of files that are not there are skipped.
    #[test]
    fn command_line_files_with_any_name() {
        let dir = std::env::temp_dir().join(format!("anyvector-args-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(unix)]
        let latin1: Option<std::ffi::OsString> = Some(std::os::unix::ffi::OsStringExt::from_vec(b"caf\xe9 latin-1.svg".to_vec()));
        #[cfg(not(unix))]
        let latin1: Option<std::ffi::OsString> = None;
        let names: Vec<std::ffi::OsString> = ["Logo.CDR".into(), "Caf\u{e9}.svg".into()].into_iter().chain(latin1).collect();
        for n in &names {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        let mut args: Vec<std::ffi::OsString> = names.iter().map(|n| dir.join(n).into_os_string()).collect();
        args.insert(1, dir.join("missing.cdr").into_os_string());
        let files = super::command_line_files(args.into_iter());
        assert_eq!(files, names.iter().map(|n| dir.join(n)).collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
