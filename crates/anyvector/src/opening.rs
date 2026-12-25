//! File ▸ Open on threads: a large drawing takes a while to read and to draw for the first time, and the window stays
//! alive meanwhile (#168). Files come one after the other. The rest of the window waits for them, as for a dialog, and
//! so do the commands of a script (`AnyVectorApp::process_pending`). After a moment a note says which file is being
//! opened; its Cancel gives up that file and all that waits for it.

use crate::app::AnyVectorApp;
use crate::{dialogs, theme};
use egui::{pos2, vec2, Color32, Rect};
use kurbo::Point;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};
use vector_core::{cms, Document};
use vector_io::IoError;

type Read = vector_io::Result<(Document, Vec<String>)>;

#[derive(Default)]
pub struct Opening {
    waiting: VecDeque<Next>,
    job: Option<Job>,
    /// Tests: the threads wait before they read, while this is set.
    #[cfg(test)]
    pub hold: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// A file whose turn comes.
enum Next {
    /// Opens in a tab of its own.
    Open(PathBuf),
    /// Dropped on the window or pasted: goes into the drawing that is open by then, if there is one.
    Import(PathBuf, Option<Point>),
}

/// A file being opened.
struct Job {
    path: PathBuf,
    stage: Stage,
    /// When the window began to wait for it (not behind the splash).
    since: Option<Instant>,
}

enum Stage {
    /// A thread reads it.
    Reading(Receiver<Read>),
    /// It is open, and the first picture of the drawing with this `uid` is made (see `picture`).
    Drawing(u64),
}

impl Opening {
    pub fn busy(&self) -> bool {
        self.job.is_some() || !self.waiting.is_empty()
    }

    /// Imports a file once the files before it are open.
    pub fn then_import(&mut self, p: &Path, at: Option<Point>) {
        self.waiting.push_back(Next::Import(p.to_path_buf(), at));
    }

    /// Reads the file `path` with `read` on a thread; it opens when that is done.
    pub fn read(&mut self, ctx: &egui::Context, path: PathBuf, read: impl FnOnce() -> Read + Send + 'static) {
        let (tx, rx) = channel();
        let (repaint, engine) = (ctx.clone(), cms::current());
        #[cfg(test)]
        let hold = self.hold.clone();
        let work = move || {
            #[cfg(test)]
            while hold.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
            let _ = tx.send(cms::with_engine(engine, read));
            repaint.request_repaint();
        };
        // the stack of Linux' main thread: groups are read one call inside the other
        if let Err(e) = std::thread::Builder::new().name("open".into()).stack_size(8 << 20).spawn(work) {
            log::warn!("open: no thread: {e}");
        }
        self.job = Some(Job { path, stage: Stage::Reading(rx), since: None });
    }
}

impl AnyVectorApp {
    /// Opens a file as [`open_path`](Self::open_path) does, but reads it on a thread, after the files already waiting.
    pub fn open_later(&mut self, p: &Path) {
        self.dialogs.opening.waiting.push_back(Next::Open(p.to_path_buf()));
    }
}

/// Goes on with a file; returns what is left to do for it.
fn go_on(app: &mut AnyVectorApp, mut job: Job) -> Option<Job> {
    let read = match &job.stage {
        Stage::Drawing(uid) => return app.doc().is_some_and(|d| d.uid == *uid && d.cache.opened).then_some(job),
        Stage::Reading(rx) => match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return Some(job),
            // the thread failed on this file
            Err(TryRecvError::Disconnected) => Err(IoError::Format("the file is damaged".into())),
        },
    };
    if !app.finish_open(&job.path, read) {
        return None;
    }
    #[cfg(test)]
    let hold = app.dialogs.opening.hold.clone();
    let d = app.doc_mut()?;
    #[cfg(test)]
    {
        d.cache.hold = hold;
    }
    d.cache.opened = true;
    job.stage = Stage::Drawing(d.uid);
    // a message about this file and the next file don't wait for the picture
    (app.dialogs.message_box.is_none() && app.dialogs.opening.waiting.is_empty()).then_some(job)
}

/// Shows the file that has been read and starts with the next one, once a frame.
pub fn poll(app: &mut AnyVectorApp, ctx: &egui::Context) {
    if let Some(job) = app.dialogs.opening.job.take() {
        app.dialogs.opening.job = go_on(app, job);
    }
    // what is asked or said about a file comes before the next one
    while app.dialogs.opening.job.is_none() && app.dialogs.pdf_import.is_none() && app.dialogs.message_box.is_none() {
        let Some(next) = app.dialogs.opening.waiting.pop_front() else { return };
        let p = match next {
            Next::Import(p, at) if app.has_doc() => {
                app.import_path(&p, at);
                continue;
            }
            Next::Import(p, _) | Next::Open(p) => p,
        };
        if app.open_without_reading(&p).is_none() {
            app.dialogs.opening.read(ctx, p.clone(), move || vector_io::open_with_notes(&p));
        }
    }
}

/// The note about the file being opened.
pub fn show(app: &mut AnyVectorApp, ctx: &egui::Context) {
    let Some(job) = &mut app.dialogs.opening.job else { return };
    let time = job.since.get_or_insert_with(Instant::now).elapsed();
    // often enough to look alive, and little work for an old PC, which reads the file at the same time
    ctx.request_repaint_after(Duration::from_millis(100));
    if time < Duration::from_millis(300) {
        // most files are open by then, but the clicks wait
        egui::Modal::new(egui::Id::unique("opening_wait")).backdrop_color(Color32::TRANSPARENT).frame(egui::Frame::NONE).show(ctx, |_| {});
        return;
    }
    let name = job.path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let (cancel, dismissed) = dialogs::window(ctx, "opening", "Open", vec2(380.0, 128.0), |ui| {
        ui.add_space(10.0);
        ui.add(egui::Label::new(format!("Opening {name}...")).truncate());
        ui.add_space(8.0);
        // how far it is isn't known: a piece runs along the bar
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), egui::Sense::hover());
        ui.painter().rect_filled(bar, 3.0, theme::gray(0x2a));
        let piece = bar.width() * 0.3;
        let x = bar.left() - piece + (time.as_secs_f32() * 0.5).fract() * (bar.width() + piece);
        let piece = Rect::from_min_max(pos2(x, bar.top()), pos2(x + piece, bar.bottom())).intersect(bar);
        ui.painter().rect_filled(piece, 3.0, theme::ACCENT());
        dialogs::footer(ui, 24.0, |ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| dialogs::button(ui, "Cancel", true)).inner)
    });
    if cancel || dismissed {
        let o = &mut app.dialogs.opening;
        o.job = None;
        o.waiting.clear();
        // the rest of a script was for this drawing
        app.pending.clear();
    }
}
