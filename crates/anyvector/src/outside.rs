//! Objects whose file is open in another program: a bitmap (Bitmaps ▸ Edit Bitmap) or an inserted
//! object. When the file is saved there, the object takes the change, in the drawing it belongs to,
//! whichever is in front. A drawing can come from anyone: what it brings along or points to is opened with care.

use crate::app::AnyVectorApp;
use crate::docview::DocView;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use vector_core::{cms, ObjId};
use vector_io::IMPORT_TYPES;

/// Kinds of documents that open without a question, besides the drawings and pictures that AnyVector imports (except
/// SVG): their programs don't run a macro in one unasked. The others can be a program or a script.
const DOCUMENTS: &[&str] = &[
    "txt", "rtf", "csv", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "odg", "vsdx", "psd", "xcf", "kra", "wmf", "dwg", "heic", "avif", "jp2", "mp3", "wav", "ogg", "flac", "m4a",
    "mp4", "mov", "avi", "mkv", "webm", "wmv",
];

/// Puts a saved file in its object: the drawing, the object, the file and its contents. False when
/// the file isn't whole yet.
pub type Take = fn(&mut DocView, ObjId, &Path, &[u8]) -> bool;

struct Watched {
    /// The drawing ([`DocView::group`]): objects of other drawings have the same ids.
    doc: u64,
    /// The file of the drawing, as the drawing left it: closed and opened again, it is still the same one.
    home: Option<(PathBuf, State)>,
    obj: ObjId,
    file: PathBuf,
    /// It can hold a program, and was opened all the same: no more question.
    trusted: bool,
    /// The state of the file that the object has.
    taken: Option<State>,
    take: Take,
}

/// When a file was last changed, and its length: some disks count the time in steps of two seconds.
type State = (SystemTime, u64);

/// The files open in other programs, and when they were last looked at.
#[derive(Default)]
pub struct Outside {
    files: Vec<Watched>,
    pub checked: f64,
}

/// A name for the temporary file of an object that no other object has, whatever its drawing, nor
/// another AnyVector that runs at the same time.
pub fn own_name(d: &DocView, obj: ObjId) -> String {
    format!("{}-{}-{obj}", std::process::id(), d.group)
}

/// The folder for the files that other programs open. What nobody has saved there for a month goes.
pub fn folder(name: &str) -> PathBuf {
    let dir = crate::platform::temp_dir().join(name);
    let _ = std::fs::create_dir_all(&dir);
    tidy(&dir);
    dir
}

pub(crate) fn tidy(dir: &Path) {
    let month = Duration::from_secs(30 * 24 * 3600);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        if !m.modified().is_ok_and(|t| t.elapsed().is_ok_and(|t| t > month)) {
            continue;
        }
        if m.is_dir() {
            tidy(&e.path());
            // (it stays when there is something newer in it)
            let _ = std::fs::remove_dir(e.path());
        } else {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn state(file: &Path) -> Option<State> {
    let m = std::fs::metadata(file).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn home(d: &DocView) -> Option<(PathBuf, State)> {
    let path = d.path.clone()?;
    let state = state(&path)?;
    Some((path, state))
}

/// Opens the file of an inserted object (`obj`, in the drawing in front) or of a linked bitmap in its program. One that
/// can hold a program waits for an answer; an object's only once.
pub fn open(app: &mut AnyVectorApp, file: PathBuf, obj: Option<ObjId>) {
    let obj = obj.and_then(|o| Some((app.doc()?.group, o)));
    if !file.exists() {
        app.dialogs.message_box = Some(("Open File".into(), format!("The linked file was not found:\n{}", file.display())));
    } else if is_document(&file) || app.outside.files.iter().any(|w| w.trusted && Some((w.doc, w.obj)) == obj && w.file == file) {
        start(app, &file, obj);
    } else {
        app.dialogs.open_file = Some((file, obj));
    }
}

/// Whether the file is a document by its name, by the name of what a link leads to, and by what is in it.
fn is_document(file: &Path) -> bool {
    let named_so = |file: &Path| {
        let ext = vector_io::extension(file);
        // (a browser runs the scripts in an SVG file)
        let imported = !ext.starts_with("svg") && IMPORT_TYPES.iter().any(|t| t.extensions.contains(&ext.as_str()));
        imported || DOCUMENTS.contains(&ext.as_str())
    };
    // (Explorer can find another file behind a link than AnyVector)
    let sure = !(cfg!(windows) && file.is_symlink());
    sure && named_so(file) && std::fs::canonicalize(file).is_ok_and(|real| named_so(&real)) && !is_program(file)
}

/// Whether the file begins like a program, a script or a shortcut. Linux goes by that, not by the name, for some of the
/// kinds that count as documents here, and Wine would run it.
fn is_program(file: &Path) -> bool {
    let mut start = [0; 4];
    let _ = std::fs::File::open(file).and_then(|mut f| std::io::Read::read(&mut f, &mut start));
    [&b"MZ"[..], b"\x7fELF", b"#!", b"L\0\0\0"].iter().any(|s| start.starts_with(s))
}

/// The question about a file that can hold a program.
pub fn question(app: &mut AnyVectorApp, ctx: &egui::Context) {
    let Some((file, _)) = &app.dialogs.open_file else { return };
    // (a name in Hebrew or Arabic letters would be drawn from right to left with all else in its line, `exe.` in front)
    let from_right = |c: char| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}' | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}');
    let name = vector_io::paths::safe_file_name(&file.file_name().unwrap_or_default().to_string_lossy());
    let mut name: Vec<char> = name.chars().map(|c| if from_right(c) { '_' } else { c }).collect();
    if name.len() > 80 {
        // (its end says what it is)
        name.splice(40..name.len() - 39, ['…']);
    }
    let text = format!("{} can contain a program. Open it only if you trust the person who made this drawing.\nDo you want to open it?", String::from_iter(name));
    let Some(yes) = crate::dialogs::question(ctx, "open_file", "Open File", &text, 170.0) else { return };
    if let Some((file, obj)) = app.dialogs.open_file.take().filter(|_| yes) {
        start(app, &file, obj);
    }
}

/// Opens the file, without a question. The object, named with its drawing, takes what is saved there.
pub fn start(app: &mut AnyVectorApp, file: &Path, obj: Option<(u64, ObjId)>) {
    if let Some((doc, obj)) = obj {
        watch(app, doc, obj, file, crate::dialogs::symmetry::take_ole);
    }
    if let Err(e) = crate::platform::open_file(file) {
        app.dialogs.message_box = Some(("Open File".into(), format!("Could not open {}:\n{e}", file.display())));
    }
}

/// From now on the object of the drawing `doc` takes what other programs save in the file.
pub fn watch(app: &mut AnyVectorApp, doc: u64, obj: ObjId, file: &Path, take: Take) {
    let Some(d) = app.docs.iter().find(|d| d.group == doc) else { return };
    let w = Watched { doc, home: home(d), obj, file: file.to_path_buf(), trusted: !is_document(file), taken: state(file), take };
    app.outside.files.retain(|o| (o.doc, o.obj) != (w.doc, w.obj));
    app.outside.files.push(w);
}

/// The drawing in the window `i` was saved in its file.
pub fn saved(app: &mut AnyVectorApp, i: usize) {
    let d = &app.docs[i];
    app.outside.files.iter_mut().filter(|w| w.doc == d.group).for_each(|w| w.home = home(d));
}

/// A drawing is being opened. If objects of it are still open in other programs since it was closed, it gets
/// its number ([`DocView::group`]) back.
pub fn opened(app: &AnyVectorApp, d: &mut DocView) {
    let home = home(d);
    for w in app.outside.files.iter().filter(|w| home.is_some() && w.home == home && window_of(app, w.doc).is_none()) {
        d.group = w.doc;
        // an object that was never saved isn't there: no other one gets its number
        d.doc.reserve_ids_below(w.obj + 1);
    }
}

/// Looks at the files once a second. While the window is `hidden`, egui's clock stands still, and little else calls this.
pub fn poll(app: &mut AnyVectorApp, ctx: &egui::Context, hidden: bool) {
    if app.outside.files.iter().all(|w| window_of(app, w.doc).is_none()) {
        return;
    }
    ctx.request_repaint_after(Duration::from_secs(1));
    let now = ctx.input(|i| i.time);
    if hidden || now - app.outside.checked >= 1.0 {
        app.outside.checked = now;
        look(app);
    }
}

/// The files that were saved go into their objects. Also called before a drawing is saved, before it
/// or the window is closed, and before one of the files is written again.
pub fn look(app: &mut AnyVectorApp) {
    // (and all windows of a drawing have what was just changed in one of them)
    app.sync_windows();
    let mut files = std::mem::take(&mut app.outside.files);
    for w in &mut files {
        let Some(i) = window_of(app, w.doc) else { continue };
        let d = &mut app.docs[i];
        let saved = state(&w.file);
        // the file waits while the object is deleted: Undo can bring it back
        if saved.is_none() || saved == w.taken || d.doc.find(w.obj).is_none() {
            continue;
        }
        // (when Undo has just done so, Redo keeps what came after the deletion)
        let redo = d.history.redo.iter().all(|s| s.doc.find(w.obj).is_none()).then(|| std::mem::take(&mut d.history.redo));
        let read = std::fs::read(&w.file);
        let whole = read.as_ref().is_ok_and(|bytes| {
            let color = d.doc.settings.color.clone();
            cms::with_settings(&color, || (w.take)(d, w.obj, &w.file, bytes))
        });
        if let Some(redo) = redo {
            d.history.redo = redo;
        }
        // the other program is still writing: a drawing closed now asks, and has the file after the answer
        if !whole && w.taken.is_some() && !d.history.is_modified() {
            d.history.touch();
        }
        // a file that can't be read yet is looked at again
        w.taken = read.ok().and(saved);
        app.sync_windows_with(i);
    }
    app.outside.files = files;
}

/// The window to change a drawing in: the one in front if it shows it.
fn window_of(app: &AnyVectorApp, doc: u64) -> Option<usize> {
    let shows = |i: &usize| app.docs.get(*i).is_some_and(|d| d.group == doc);
    app.active.filter(shows).or_else(|| (0..app.docs.len()).find(shows))
}
