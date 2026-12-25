//! Files for other programs (#132). AnyVector's `.cdr` is its own format, which CorelDRAW does
//! not open, so Save As also writes CMX (CorelDRAW-compatible), PDF, SVG and EMF. As with
//! CorelDRAW's Export, those are copies: the drawing keeps its own file, its modified state and
//! its place in the recent files. Also here: when the note after saving a `.cdr` shows (the note
//! is `dialogs::cdr_note`), how a drawing keeps clear of the CorelDRAW file it came from, and
//! what Open says about a `.cdr` that no one recognises.

use crate::app::AnyVectorApp;
use std::path::{Path, PathBuf};
use vector_core::Document;

/// Whether CorelDRAW wrote the file `p`.
pub fn is_corel_file(p: &Path) -> bool {
    vector_io::cdr::detect_file(p) == Some(vector_io::cdr::CdrKind::CorelDraw)
}

/// Whether saving a drawing as `p` puts AnyVector's own `.cdr`, which CorelDRAW does not open, in the place of a file
/// that CorelDRAW wrote (#197).
pub fn replaces_original(p: &Path) -> bool {
    !vector_io::saves_a_copy(&vector_io::extension(p)) && is_corel_file(p)
}

/// `p`, or a name beside it when a file that CorelDRAW wrote has that one: `Logo (AnyVector).cdr` for `Logo.cdr`.
pub fn own_name(p: &Path) -> PathBuf {
    if !is_corel_file(p) {
        return p.to_path_buf();
    }
    let text = |s: Option<&std::ffi::OsStr>| s.unwrap_or_default().to_string_lossy().to_string();
    let (stem, ext) = (text(p.file_stem()), text(p.extension()));
    let mut free = p.with_file_name(format!("{stem} (AnyVector).{ext}"));
    let mut n = 2;
    while is_corel_file(&free) {
        free = p.with_file_name(format!("{stem} (AnyVector {n}).{ext}"));
        n += 1;
    }
    free
}

/// Write a copy of `doc` as `path`, by its extension (`cmx`, `pdf`, `svg`, `emf`), with every
/// page: one CMX or PDF file, or an SVG/EMF file per page (numbered when there are several).
/// Returns what the copy could not hold (English lines, keys of the translation files).
pub fn write_copy(app: &AnyVectorApp, doc: &Document, path: &Path) -> vector_io::Result<Vec<String>> {
    let pages: Vec<usize> = (0..doc.pages.len()).collect();
    match vector_io::extension(path).as_str() {
        "cmx" => vector_io::cmx_export::export(doc, path, &vector_io::cmx_export::CmxOptions::default()),
        "pdf" => {
            let mut opts = crate::dialogs::export::pdf_options(app);
            opts.pages = pages;
            vector_io::pdf::export(doc, path, &opts).map(|_| vec![])
        }
        "svg" => {
            let units = ["pt", "in", "mm", "px"];
            let opts = vector_io::svg_export::SvgOptions { unit: units[app.settings.svg_unit.min(3)], text_as_text: app.settings.svg_text_as_text, ..Default::default() };
            for &p in &pages {
                vector_io::svg_export::export(doc, p, &page_file(path, p, pages.len()), &opts)?;
            }
            Ok(vec![])
        }
        "emf" => {
            let opts = vector_io::emf::EmfOptions::default();
            for &p in &pages {
                vector_io::emf::export(doc, p, &page_file(path, p, pages.len()), &opts)?;
            }
            Ok(vec![])
        }
        e => Err(vector_io::IoError::Unsupported(e.to_string())),
    }
}

/// The file of page `page` when a format holds one page per file: `name-2.svg` for the second
/// of several pages, the name itself for a one-page drawing (as Export names them).
pub fn page_file(path: &Path, page: usize, count: usize) -> PathBuf {
    crate::dialogs::export::numbered(path, page, count)
}

/// The message after a copy is written with differences from the drawing (CMX).
pub fn copy_notes_text(path: &Path, notes: &[String]) -> String {
    let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let head = crate::i18n::t(&format!("{} was saved with these differences from the drawing:", name));
    std::iter::once(head).chain(notes.iter().map(|n| format!("• {}", crate::i18n::t(n)))).collect::<Vec<_>>().join("\n")
}

/// The message after a `.cdr` is saved for CorelDRAW too, with what is different there: when that version was just
/// chosen (`asked`), and whenever CorelDRAW will not open the file after all.
pub fn coreldraw_notes_text(path: &Path, notes: &[String], asked: bool) -> Option<String> {
    let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    if notes.iter().any(|n| n == vector_io::cdr::NOTE_NO_CORELDRAW) {
        return Some(format!("{name}\n{}", crate::i18n::t(vector_io::cdr::NOTE_NO_CORELDRAW)));
    }
    let head = crate::i18n::t(&format!("CorelDRAW shows {} with these differences from the drawing:", name));
    (asked && !notes.is_empty()).then(|| std::iter::once(head).chain(notes.iter().map(|n| format!("• {}", crate::i18n::t(n)))).collect::<Vec<_>>().join("\n"))
}

/// What Open says when `p` does not open. A `.cdr` that neither AnyVector nor CorelDRAW wrote
/// (or one damaged past recognition) gets an explanation instead of "Invalid file".
pub fn open_error_text(p: &Path, e: &vector_io::IoError) -> String {
    if vector_io::extension(p) == "cdr" && vector_io::cdr::is_unrecognised(e) {
        let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        return format!(
            "{}\n{}",
            crate::i18n::t(&format!("{} was not written by AnyVector or CorelDRAW, or it is damaged.", name)),
            crate::i18n::t("If it came from another program, open a PDF, SVG or EPS copy of it instead.")
        );
    }
    format!("Could not open {}:\n{e}", p.display())
}

/// File ▸ Export to CMX: the pages (or the selection) as one CorelDRAW-compatible file.
pub fn export_cmx(app: &mut AnyVectorApp, path: &Path, pages: &[usize], selection: bool) {
    let Some((d, selected)) = app.finished_doc() else { return };
    let (doc, pages) = if selection {
        match crate::exec::selection_document(&d, &selected) {
            Some(sd) => (sd, vec![0]),
            None => return,
        }
    } else {
        (d, pages.to_vec())
    };
    match vector_io::cmx_export::export(&doc, path, &vector_io::cmx_export::CmxOptions { pages }) {
        Ok(notes) => {
            app.flash(format!("Exported {}", path.display()));
            if !notes.is_empty() {
                app.dialogs.message_box = Some(("Export".into(), copy_notes_text(path, &notes)));
            }
        }
        Err(e) => app.dialogs.message_box = Some(("Export".into(), format!("Export failed:\n{e}"))),
    }
}

impl AnyVectorApp {
    /// Whether the note that CorelDRAW does not open AnyVector's `.cdr` shows: until "Don't show this again" is ticked
    /// in it (a Warnings entry; Options ▸ Save has the same switch).
    pub(crate) fn cdr_note_on(&self) -> bool {
        self.settings.warnings.iter().any(|(t, on)| *on && t == crate::settings::CDR_NOTICE_WARNING)
    }

    pub(crate) fn set_cdr_note(&mut self, on: bool) {
        if let Some(w) = self.settings.warnings.iter_mut().find(|(t, _)| t == crate::settings::CDR_NOTICE_WARNING) {
            w.1 = on;
        }
        self.settings.save();
    }

    /// Document `i` was written to `path` as AnyVector's `.cdr` (or a template) because the user asked for it: the
    /// note about it, which can write a CMX copy. There is none for a file that CorelDRAW opens too.
    pub(crate) fn cdr_saved(&mut self, i: usize, path: &Path) {
        if !self.cdr_note_on() || vector_io::cdr::has_coreldraw_part(path) {
            return;
        }
        let doc = self.doc_to_save(i).into_owned();
        let note = self.dialogs.cdr_note.get_or_insert_with(Default::default);
        note.saved.retain(|(p, _)| p != path);
        note.saved.push((path.to_path_buf(), doc));
    }

    /// Save As to CMX, PDF, SVG or EMF: write the copy and say so. The document keeps its
    /// path and modified state; false, so a close or quit that asked to save does not go on.
    pub(crate) fn save_copy(&mut self, i: usize, path: &Path) -> bool {
        let r = write_copy(self, &self.doc_to_save(i), path);
        match r {
            Ok(notes) => {
                self.settings.last_dir = path.parent().map(|x| x.to_path_buf());
                self.flash(format!("Saved a copy as {}", path.display()));
                if !notes.is_empty() {
                    self.save_message(copy_notes_text(path, &notes));
                }
            }
            Err(e) => self.save_message(format!("Could not save {}:\n{e}", path.display())),
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_keeps_clear_of_the_files_coreldraw_wrote() {
        let dir = std::env::temp_dir().join(format!("anyvector-test-{}-own-name", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("Logo v1.2.cdr");
        assert_eq!(own_name(&p), p, "no such file");
        vector_io::cdr::save(&Document::default(), &p, &Default::default()).unwrap();
        assert!(own_name(&p) == p && !replaces_original(&p), "a drawing of AnyVector's");
        let corel = b"RIFF    CDRFvrsn";
        std::fs::write(&p, corel).unwrap();
        assert!(replaces_original(&p));
        assert_eq!(own_name(&p), dir.join("Logo v1.2 (AnyVector).cdr"));
        std::fs::write(dir.join("Logo v1.2 (AnyVector).cdr"), corel).unwrap();
        assert_eq!(own_name(&p), dir.join("Logo v1.2 (AnyVector 2).cdr"));
        // a CMX copy in the place of a CMX file is one CorelDRAW opens
        std::fs::write(dir.join("Logo.cmx"), b"RIFF    CMX1cont").unwrap();
        assert!(!replaces_original(&dir.join("Logo.cmx")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
