//! `.cdr` drawings: the default document format of AnyVector.
//!
//! Following the container design in the reverse-engineering notes
//! (`docs/03-dll-core-document.md`, "O que reimplementar"), a drawing is a ZIP container with
//! typed parts and XMP metadata:
//!
//! ```text
//! drawing.cdr (zip)
//!   mimetype                    application/vnd.vector.cdr (stored, first entry)
//!   META-INF/manifest.xml       every part with its media type, plus the format version
//!   document.xml                document schema: pages, layers, sizes, color settings
//!   content/document.json       the object graph (pages, layers, objects, styles...)
//!   metadata.xmp                XMP/RDF: title, subject, rating, creator tool, dates
//!   resources/images/<id>.png   bitmaps
//!   resources/fonts/<file>      embedded fonts (optional)
//!   resources/profiles/<file>   embedded ICC color profiles (optional)
//!   previews/thumbnail.png      preview of the first page (optional)
//! ```
//!
//! This is AnyVector's own container. Drawings saved by CorelDRAW have the same extension and a different,
//! undocumented internal format (a `content/riffData.cdr` RIFF stream, or `content/root.dat`): [`detect`]
//! tells the two apart, and `corel` reads CorelDRAW's.
//!
//! With [`SaveOptions::coreldraw`] the file holds the drawing twice: as CorelDRAW X5 saves it (`corel_export`), for
//! CorelDRAW X5 and later to open, and as above but in `metadata/anyvector/`. AnyVector reads its own part. When
//! CorelDRAW saves the drawing, its newer versions drop what they don't know in `metadata/`, and others may keep it as
//! it was. So the file also says which CorelDRAW part AnyVector's belongs to (`content/coreldraw.json`): next to any
//! other one it counts for nothing, and the file is CorelDRAW's.

use crate::{image_io, IoError, Result};
use std::io::{Read, Seek, Write};
use std::path::Path;
use std::sync::Arc;
use vector_core::document::Document;
use zip::write::SimpleFileOptions;

pub const MIMETYPE: &str = "application/vnd.vector.cdr";
/// The size and the CRC-32 of the CorelDRAW part that was saved with AnyVector's own (0 when it could not be made), and
/// what is different in it.
const CORELDRAW_PART: &str = "content/coreldraw.json";
/// Where AnyVector's part is in a file with one for CorelDRAW.
const BESIDE_CORELDRAW: &str = "metadata/anyvector/";
/// Said when a drawing was saved without the part for CorelDRAW that it should have had.
pub const NOTE_NO_CORELDRAW: &str = "The part for CorelDRAW could not be made: CorelDRAW will not open this file.";
/// Said when a drawing that AnyVector saved for CorelDRAW is opened after CorelDRAW saved it.
pub const NOTE_SAVED_SINCE: &str = "CorelDRAW has saved this drawing since AnyVector did. What was converted for CorelDRAW (text to curves, effects to bitmaps) stays that way, and what was left out for it (hidden objects, links, comments, object data, page names) is gone.";
/// Current container format version (Save Drawing ▸ Version).
pub const FORMAT_VERSION: &str = "0.1 (2026.0)";

/// A file stored inside the container (font or color profile).
#[derive(Clone, Debug)]
pub struct EmbeddedFile {
    pub name: String,
    pub data: Arc<Vec<u8>>,
}

/// Options chosen in Save Drawing (and its Advanced... dialog).
#[derive(Clone, Debug)]
pub struct SaveOptions {
    pub version: String,
    pub fonts: Vec<EmbeddedFile>,
    pub color_profiles: Vec<EmbeddedFile>,
    /// Compress the object data (content/document.json, document.xml).
    pub object_compression: bool,
    /// Compress bitmaps (PNG/JPEG are already compressed; this deflates them further).
    pub bitmap_compression: bool,
    /// Optimize for size (maximum compression) instead of speed.
    pub optimize_for_size: bool,
    pub thumbnail: bool,
    /// Keep saved views and other presentation attributes.
    pub presentation_attributes: bool,
    /// Put the drawing in a second time, as CorelDRAW X5 saves it, so that CorelDRAW opens the file too.
    pub coreldraw: bool,
}

impl Default for SaveOptions {
    fn default() -> Self {
        SaveOptions { version: FORMAT_VERSION.into(), fonts: vec![], color_profiles: vec![], object_compression: true, bitmap_compression: true, optimize_for_size: false, thumbnail: true, presentation_attributes: true, coreldraw: false }
    }
}

fn zerr(e: zip::result::ZipError) -> IoError {
    IoError::Format(e.to_string())
}

pub fn save(doc: &Document, path: &Path, opts: &SaveOptions) -> Result<()> {
    save_with_notes(doc, path, opts).map(|_| ())
}

/// Save a drawing and say what is different in its CorelDRAW part, one line each, in English (keys of the
/// app's translation file). AnyVector's own part has everything.
pub fn save_with_notes(doc: &Document, path: &Path, opts: &SaveOptions) -> Result<Vec<String>> {
    let (bytes, notes) = to_bytes_with_notes(doc, opts)?;
    let tmp = path.with_extension("cdr.tmp");
    std::fs::write(&tmp, &bytes)?;
    if std::fs::rename(&tmp, path).is_err() {
        // it can't be replaced: write into it, unless another program (CorelDRAW) keeps it from that, too
        if let Err(e) = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
        if let Err(e) = std::fs::copy(&tmp, path) {
            // half a drawing may be left there: all of it is here
            return Err(std::io::Error::new(e.kind(), format!("{e} ({})", tmp.display())).into());
        }
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(notes)
}

pub fn save_to_bytes(doc: &Document, opts: &SaveOptions) -> Result<Vec<u8>> {
    to_bytes_with_notes(doc, opts).map(|(bytes, _)| bytes)
}

fn to_bytes_with_notes(doc: &Document, opts: &SaveOptions) -> Result<(Vec<u8>, Vec<String>)> {
    let mut buf = std::io::Cursor::new(Vec::new());
    let notes = write_zip(doc, opts, &mut buf)?;
    Ok((buf.into_inner(), notes))
}

/// Characters that must be escaped in XML text and attributes.
pub fn xml_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\n' && c != '\t' && c != '\r' => {}
            c => o.push(c),
        }
    }
    o
}

/// ISO 8601 UTC timestamp ("2026-11-08T14:05:00Z").
pub fn iso_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, (rem % 3600) / 60, rem % 60)
}

/// The XMP packet with the document's descriptive metadata.
pub fn xmp(doc: &Document, opts: &SaveOptions) -> String {
    let i = &doc.info;
    let now = iso_now();
    let alt = |tag: &str, v: &str| {
        if v.is_empty() {
            String::new()
        } else {
            format!("   <{tag}><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></{tag}>\n", xml_escape(v))
        }
    };
    let mut s = String::new();
    s.push_str("<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n");
    s.push_str("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n");
    s.push_str("  <rdf:Description rdf:about=\"\"\n    xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n    xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n    xmlns:vct=\"https://github.com/toim22/Vector/ns/cdr/1.0/\">\n");
    s.push_str(&alt("dc:title", &i.title));
    s.push_str(&alt("dc:description", &i.subject));
    if !i.subject.is_empty() {
        s.push_str(&format!("   <dc:subject><rdf:Bag><rdf:li>{}</rdf:li></rdf:Bag></dc:subject>\n", xml_escape(&i.subject)));
    }
    if !i.author.is_empty() {
        s.push_str(&format!("   <dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>\n", xml_escape(&i.author)));
    }
    s.push_str(&alt("dc:rights", &i.copyright));
    s.push_str(&format!("   <xmp:Rating>{}</xmp:Rating>\n", i.rating.min(5)));
    s.push_str(&format!("   <xmp:CreatorTool>{} {}</xmp:CreatorTool>\n", vector_core::APP_NAME, vector_core::APP_VERSION));
    s.push_str(&format!("   <xmp:ModifyDate>{now}</xmp:ModifyDate>\n   <xmp:MetadataDate>{now}</xmp:MetadataDate>\n"));
    s.push_str(&format!("   <vct:FormatVersion>{}</vct:FormatVersion>\n", xml_escape(&opts.version)));
    s.push_str(&format!("   <vct:ColorProfiles>{}</vct:ColorProfiles>\n", xml_escape(&doc.settings.color.summary())));
    s.push_str("  </rdf:Description>\n </rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>\n");
    s
}

/// Human-readable document schema (pages, layers, settings).
fn document_xml(doc: &Document, opts: &SaveOptions) -> String {
    let c = &doc.settings.color;
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<document xmlns=\"https://github.com/toim22/Vector/ns/cdr/1.0/\" version=\"{}\" unit=\"{}\" resolution=\"{}\" pageView=\"{}\">\n",
        xml_escape(&opts.version),
        doc.settings.unit.name(),
        doc.settings.dpi,
        if doc.settings.multipage_view { "multipage" } else { "single" }
    );
    s.push_str(&format!(
        " <colors primary=\"{}\" rgbProfile=\"{}\" cmykProfile=\"{}\" grayProfile=\"{}\" intent=\"{}\"/>\n",
        if c.cmyk { "CMYK" } else { "RGB" },
        xml_escape(&c.rgb_profile),
        xml_escape(&c.cmyk_profile),
        xml_escape(&c.gray_profile),
        c.intent.name()
    ));
    if doc.settings.bleed > 0.0 {
        s.push_str(&format!(" <bleed size=\"{}\" show=\"{}\"/>\n", doc.settings.bleed, doc.settings.show_bleed));
    }
    s.push_str(" <pages>\n");
    for (i, p) in doc.pages.iter().enumerate() {
        s.push_str(&format!("  <page index=\"{}\" name=\"{}\" width=\"{}\" height=\"{}\">\n", i + 1, xml_escape(&p.name), p.width, p.height));
        for l in &p.layers {
            s.push_str(&format!("   <layer name=\"{}\" objects=\"{}\"/>\n", xml_escape(&l.name), l.objects.len()));
        }
        s.push_str("  </page>\n");
    }
    s.push_str(" </pages>\n</document>\n");
    s
}

/// The files of the CorelDRAW part, if there is to be one. Whatever goes wrong with it, the drawing is saved.
fn coreldraw_files(doc: &Document, opts: &SaveOptions) -> (Vec<crate::corel_export::File>, Vec<String>) {
    if !opts.coreldraw {
        return (vec![], vec![]);
    }
    let how = crate::corel_export::CorelOptions { previews: opts.thumbnail, ..Default::default() };
    let make = std::panic::AssertUnwindSafe(|| crate::corel_export::files(doc, &how));
    let made = vector_core::cms::with_settings(&doc.settings.color, || std::panic::catch_unwind(make));
    match made {
        Ok(Ok(v)) => v,
        _ => (vec![], vec![NOTE_NO_CORELDRAW.into()]),
    }
}

fn write_zip<W: Write + Seek>(doc: &Document, opts: &SaveOptions, w: &mut W) -> Result<Vec<String>> {
    let mut z = zip::ZipWriter::new(w);
    let level = if opts.optimize_for_size { 9 } else { 3 };
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(level));
    let objects = if opts.object_compression { deflated } else { stored };
    let bitmaps = if opts.bitmap_compression { deflated } else { stored };

    // CorelDRAW's part comes first, with its own mimetype
    let (coreldraw, notes) = coreldraw_files(doc, opts);
    if coreldraw.is_empty() {
        z.start_file("mimetype", stored).map_err(zerr)?;
        z.write_all(MIMETYPE.as_bytes())?;
    }
    let mut made = CoreldrawPart { size: 0, crc32: 0, notes: notes.clone() };
    for f in &coreldraw {
        z.start_file(f.name.as_str(), if f.stored { stored } else { deflated }).map_err(zerr)?;
        z.write_all(&f.data)?;
        if f.name == crate::corel_export::STREAM {
            let mut crc = flate2::Crc::new();
            crc.update(&f.data);
            (made.size, made.crc32) = (f.data.len() as u64, crc.sum());
        }
    }
    if opts.coreldraw {
        z.start_file(CORELDRAW_PART, stored).map_err(zerr)?;
        z.write_all(&serde_json::to_vec(&made).map_err(|e| IoError::Format(e.to_string()))?)?;
    }

    // AnyVector's part, with a list of what is in it
    let place = if coreldraw.is_empty() { "" } else { BESIDE_CORELDRAW };
    let mut parts: Vec<(String, &str)> = vec![];
    let mut part = |z: &mut zip::ZipWriter<&mut W>, name: &str, kind: &'static str, how: SimpleFileOptions, data: &[u8]| -> Result<()> {
        let name = format!("{place}{name}");
        z.start_file(name.as_str(), how).map_err(zerr)?;
        z.write_all(data)?;
        parts.push((name, kind));
        Ok(())
    };

    let used = doc.referenced_images();
    let mut doc2 = doc.clone();
    doc2.images.retain(|id, _| used.contains(id));
    if !opts.presentation_attributes {
        doc2.views.clear();
    }
    let json = crate::json::write(&doc2)?;
    part(&mut z, "content/document.json", "application/json", objects, &json)?;
    part(&mut z, "document.xml", "application/xml", objects, document_xml(&doc2, opts).as_bytes())?;
    part(&mut z, "metadata.xmp", "application/rdf+xml", deflated, xmp(&doc2, opts).as_bytes())?;
    for (id, img) in doc2.images.iter() {
        let (bytes, ext) = image_io::encoded_bytes(img);
        part(&mut z, &format!("resources/images/{id}.{ext}"), if ext == "jpg" { "image/jpeg" } else { "image/png" }, bitmaps, &bytes)?;
    }
    for f in &opts.fonts {
        part(&mut z, &format!("resources/fonts/{}", f.name), "font/sfnt", deflated, &f.data)?;
    }
    for f in &opts.color_profiles {
        part(&mut z, &format!("resources/profiles/{}", f.name), "application/vnd.iccprofile", deflated, &f.data)?;
    }
    if opts.thumbnail {
        if let Some(thumb) = crate::native::thumbnail(doc, 256) {
            part(&mut z, "previews/thumbnail.png", "image/png", stored, &thumb)?;
        }
    }
    let mut m = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<manifest xmlns=\"https://github.com/toim22/Vector/ns/cdr/1.0/\" version=\"{}\" generator=\"{} {}\">\n", xml_escape(&opts.version), vector_core::APP_NAME, vector_core::APP_VERSION);
    for (p, t) in &parts {
        m.push_str(&format!(" <part path=\"{}\" type=\"{}\"/>\n", xml_escape(p), t));
    }
    m.push_str("</manifest>\n");
    z.start_file(format!("{place}META-INF/manifest.xml"), deflated).map_err(zerr)?;
    z.write_all(m.as_bytes())?;
    z.finish().map_err(zerr)?;
    Ok(notes)
}

/// What [`CORELDRAW_PART`] says.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CoreldrawPart {
    size: u64,
    crc32: u32,
    #[serde(default)]
    notes: Vec<String>,
}

/// Where AnyVector's part of a ZIP file is, if it is there and is the drawing as it was last saved: CorelDRAW changes
/// only its own part, or puts one of its newer format in.
fn own_part<R: Read + Seek>(z: &mut zip::ZipArchive<R>) -> Option<&'static str> {
    let has = |name: &str| z.index_for_name(name).is_some();
    let place = ["", BESIDE_CORELDRAW].into_iter().find(|p| has(&format!("{p}content/document.json"))).filter(|_| !has("content/root.dat"))?;
    let now = match z.by_name(crate::corel_export::STREAM) {
        Ok(f) => (f.size(), f.crc32()),
        Err(_) => return Some(place),
    };
    coreldraw_part(z).filter(|p| (p.size, p.crc32) == now).map(|_| place)
}

/// What [`CORELDRAW_PART`] says in a ZIP file that has it.
fn coreldraw_part<R: Read + Seek>(z: &mut zip::ZipArchive<R>) -> Option<CoreldrawPart> {
    z.by_name(CORELDRAW_PART).ok().map(|f| serde_json::from_reader(f).unwrap_or_default())
}

fn zip_of(path: &Path) -> Option<zip::ZipArchive<std::io::BufReader<std::fs::File>>> {
    zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(path).ok()?)).ok()
}

/// What [`save_with_notes`] said about the drawing `path`, if it was for CorelDRAW too (see
/// [`SaveOptions::coreldraw`]). CorelDRAW may have saved it since; and the part for it may be missing, when it could not
/// be made.
pub fn for_coreldraw(path: &Path) -> Option<Vec<String>> {
    coreldraw_part(&mut zip_of(path)?).map(|p| p.notes)
}

/// Whether the drawing `path`, which AnyVector saved, is one that CorelDRAW opens.
pub fn has_coreldraw_part(path: &Path) -> bool {
    zip_of(path).is_some_and(|z| [crate::corel_export::STREAM, "content/root.dat"].iter().any(|n| z.index_for_name(n).is_some()))
}

/// What kind of `.cdr` a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CdrKind {
    /// AnyVector's container.
    AnyVector,
    /// A `.vct`-style archive that was renamed to `.cdr`.
    LegacyVector,
    /// Written by CorelDRAW (RIFF stream, bare or zipped), or a Corel metafile (CMX).
    CorelDraw,
    Unknown,
}

/// Why a `.cdr` that is neither AnyVector's nor CorelDRAW's does not open.
pub const NOT_A_DRAWING: &str = "not a .cdr drawing";

/// Whether `e` says the file was not a drawing AnyVector or CorelDRAW wrote (or is damaged
/// past recognition), rather than a drawing that failed part way.
pub fn is_unrecognised(e: &IoError) -> bool {
    matches!(e, IoError::Format(why) if why == NOT_A_DRAWING)
}

pub fn detect(bytes: &[u8]) -> CdrKind {
    detect_in(bytes, std::io::Cursor::new(bytes))
}

/// What the file `path` is, reading only its start and its table of contents; `None` when it can't be read.
pub fn detect_file(path: &Path) -> Option<CdrKind> {
    let f = std::fs::File::open(path).ok()?;
    let mut head = vec![];
    (&f).take(12).read_to_end(&mut head).ok()?;
    Some(detect_in(&head, std::io::BufReader::new(f)))
}

/// `head` is at least the first 12 bytes of `file` (all of a shorter one).
fn detect_in(bytes: &[u8], file: impl Read + Seek) -> CdrKind {
    // CorelDRAW drawings ("CDR") and templates ("CDT"); versions 1 and 2 start with "WL"
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && (&bytes[8..11] == b"CDR" || &bytes[8..11] == b"CDT" || &bytes[8..11] == b"cdr") {
        return CdrKind::CorelDraw;
    }
    if bytes.len() >= 2 && &bytes[0..2] == b"WL" {
        return CdrKind::CorelDraw;
    }
    // Corel metafiles: clipart CDs ship them named .cdr
    if crate::corel::cmx::is_cmx(bytes) {
        return CdrKind::CorelDraw;
    }
    let Ok(mut z) = zip::ZipArchive::new(file) else { return CdrKind::Unknown };
    if own_part(&mut z).is_some() {
        CdrKind::AnyVector
    } else if z.by_name("document.json").is_ok() {
        CdrKind::LegacyVector
    } else if z.by_name(crate::corel_export::STREAM).is_ok() || z.by_name("content/root.dat").is_ok() {
        CdrKind::CorelDraw
    } else {
        CdrKind::Unknown
    }
}

pub fn load(path: &Path) -> Result<Document> {
    let bytes = std::fs::read(path)?;
    load_from_bytes(&bytes)
}

/// Open a `.cdr` and say what could not be brought in exactly (CorelDRAW drawings only), one
/// line each, in English: the lines are keys of the app's translation file.
pub fn load_with_notes(bytes: &[u8]) -> Result<(Document, Vec<String>)> {
    if detect(bytes) == CdrKind::CorelDraw {
        let (doc, report) = crate::corel::load_with_report(bytes)?;
        let mut notes = report.lines();
        if zip::ZipArchive::new(std::io::Cursor::new(bytes)).is_ok_and(|z| z.index_for_name(CORELDRAW_PART).is_some()) {
            notes.insert(0, NOTE_SAVED_SINCE.into());
        }
        return Ok((doc, notes));
    }
    load_from_bytes(bytes).map(|d| (d, vec![]))
}

pub fn load_from_bytes(bytes: &[u8]) -> Result<Document> {
    match detect(bytes) {
        CdrKind::AnyVector => {}
        CdrKind::LegacyVector => return crate::native::load_from_bytes(bytes),
        CdrKind::CorelDraw => return crate::corel::load_from_bytes(bytes),
        CdrKind::Unknown => return Err(IoError::Format(NOT_A_DRAWING.into())),
    }
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(zerr)?;
    let place = own_part(&mut z).unwrap_or_default();
    let mut json = vec![];
    z.by_name(&format!("{place}content/document.json")).map_err(zerr)?.read_to_end(&mut json)?;
    let mut doc: Document = crate::json::read(&json)?;
    let ids: Vec<u64> = doc.images.keys().copied().collect();
    for id in ids {
        let mut data = None;
        for ext in ["png", "jpg"] {
            if let Ok(mut f) = z.by_name(&format!("{place}resources/images/{id}.{ext}")) {
                let mut b = vec![];
                f.read_to_end(&mut b)?;
                data = Some(b);
                break;
            }
        }
        if let Some(b) = data {
            if let Ok(dec) = image_io::decode(&b, "") {
                if let Some(img) = doc.images.get_mut(&id) {
                    img.width = dec.width;
                    img.height = dec.height;
                    img.rgba = dec.rgba;
                    img.encoded = if dec.encoded.is_empty() { Arc::new(b) } else { dec.encoded };
                }
            }
        }
    }
    // fonts embedded when the drawing was saved show its text (and are embedded again on save)
    let mut fonts = vec![];
    for name in fonts_in(&z, place) {
        let mut b = vec![];
        if z.by_name(&format!("{place}resources/fonts/{name}")).is_ok_and(|mut f| f.read_to_end(&mut b).is_ok()) && !b.is_empty() {
            fonts.push((name, Arc::new(b)));
        }
    }
    vector_core::text::register_embedded_fonts(fonts);
    doc.ensure_next_id();
    // vector patterns saved before pattern tiles existed keep their objects in a tile now
    doc.upgrade_pattern_tiles();
    Ok(doc)
}

/// Names of the fonts in AnyVector's part of a ZIP file, which is in `place`.
fn fonts_in<R: Read + Seek>(z: &zip::ZipArchive<R>, place: &str) -> Vec<String> {
    let folder = format!("{place}resources/fonts/");
    z.file_names().filter_map(|n| n.ok()).filter_map(|n| n.strip_prefix(folder.as_str()).map(|s| s.to_string())).collect()
}

/// Names of the fonts embedded in a `.cdr` drawing.
pub fn embedded_fonts<R: Read + Seek>(r: R) -> Vec<String> {
    let Ok(mut z) = zip::ZipArchive::new(r) else { return vec![] };
    own_part(&mut z).map(|place| fonts_in(&z, place)).unwrap_or_default()
}

/// Read only the preview of a `.cdr` drawing.
pub fn read_thumbnail(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let mut z = zip_of(path)?;
    let own = own_part(&mut z);
    // CorelDRAW's newest format has the preview where AnyVector has it, the ones before elsewhere
    let before = "metadata/thumbnails/thumbnail.bmp";
    let name = if own.is_none() && z.index_for_name(before).is_some() { before.into() } else { format!("{}previews/thumbnail.png", own.unwrap_or_default()) };
    let mut b = vec![];
    z.by_name(&name).ok()?.read_to_end(&mut b).ok()?;
    let img = image::load_from_memory(&b).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some((w, h, img.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_with_metadata() {
        let mut doc = Document::new(612.0, 792.0);
        doc.info.title = "Logo <draft> & co".into();
        doc.info.subject = "Branding".into();
        doc.info.rating = 4;
        doc.settings.color.cmyk = false;
        let opts = SaveOptions { fonts: vec![EmbeddedFile { name: "x.ttf".into(), data: Arc::new(vec![1, 2, 3]) }], ..Default::default() };
        let bytes = save_to_bytes(&doc, &opts).unwrap();
        assert_eq!(detect(&bytes), CdrKind::AnyVector);
        let back = load_from_bytes(&bytes).unwrap();
        assert_eq!(back.info.title, doc.info.title);
        assert_eq!(back.info.rating, 4);
        assert!(!back.settings.color.cmyk);
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        // mimetype first and stored, like other container formats
        assert_eq!(z.by_index(0).unwrap().name().unwrap(), "mimetype");
        let mut x = String::new();
        z.by_name("metadata.xmp").unwrap().read_to_string(&mut x).unwrap();
        assert!(x.contains("Logo &lt;draft&gt; &amp; co"));
        assert!(x.contains("<xmp:Rating>4</xmp:Rating>"));
        let mut m = String::new();
        z.by_name("META-INF/manifest.xml").unwrap().read_to_string(&mut m).unwrap();
        assert!(m.contains("resources/fonts/x.ttf"));
        assert_eq!(embedded_fonts(std::io::Cursor::new(&bytes)), vec!["x.ttf".to_string()]);
    }

    /// The entries of a ZIP file, changed by `change`, as a new file.
    fn rewritten(bytes: &[u8], change: impl Fn(&mut Vec<(String, Vec<u8>)>)) -> Vec<u8> {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut v: Vec<(String, Vec<u8>)> = vec![];
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            let mut data = vec![];
            f.read_to_end(&mut data).unwrap();
            v.push((f.name().unwrap().to_string(), data));
        }
        change(&mut v);
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (name, data) in v {
            out.start_file(name, SimpleFileOptions::default()).unwrap();
            out.write_all(&data).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    fn two_part(w: f64, text: &str) -> (Document, Vec<u8>) {
        let mut doc = Document::new(w, 300.0);
        let id = doc.new_id();
        let kind = vector_core::object::ObjKind::Text(vector_core::text::TextObj::artistic(text, Default::default()));
        doc.pages[0].layers[0].objects.push(vector_core::object::Object::new(id, kind, kurbo::Affine::translate((50.0, 100.0)), Default::default()));
        let bytes = save_to_bytes(&doc, &SaveOptions { coreldraw: true, ..Default::default() }).unwrap();
        (doc, bytes)
    }

    fn is_text(doc: &Document) -> bool {
        matches!(doc.pages[0].layers.last().unwrap().objects[0].kind, vector_core::object::ObjKind::Text(_))
    }

    #[test]
    fn a_file_for_coreldraw_too_has_both_parts() {
        let (doc, bytes) = two_part(200.0, "Both");
        // AnyVector reads its own part, with everything in it
        assert_eq!(detect(&bytes), CdrKind::AnyVector);
        let back = load_from_bytes(&bytes).unwrap();
        assert_eq!(back.pages[0].layers[0].objects, doc.pages[0].layers[0].objects);
        // CorelDRAW finds what it needs, its mimetype first
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        let mut kind = String::new();
        z.by_index(0).unwrap().read_to_string(&mut kind).unwrap();
        assert_eq!(kind, "application/x-vnd.corel.draw.document+zip");
        for name in ["content/riffData.cdr", "metadata/metadata.xml", "color/color.xml", "links.xml", "metadata/thumbnails/thumbnail.bmp"] {
            assert!(z.by_name(name).is_ok(), "{name}");
        }
        // these would make it look for a newer format
        for name in ["META-INF/metadata.xml", "META-INF/links.xml", "content/root.dat"] {
            assert!(z.by_name(name).is_err(), "{name}");
        }
        let names: Vec<String> = z.file_names().map(|n| n.unwrap().to_string()).collect();
        assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), names.len(), "{names:?}");
        // all that is AnyVector's is where CorelDRAW drops it when it saves the drawing, but for what tells that it did
        let genuine = ["mimetype", "links.xml", "content/riffData.cdr"];
        let others: Vec<&String> = names.iter().filter(|n| !genuine.contains(&n.as_str()) && !["metadata/", "color/"].iter().any(|d| n.starts_with(d))).collect();
        assert_eq!(others, [CORELDRAW_PART]);
        assert!(names.iter().filter(|n| n.starts_with(BESIDE_CORELDRAW)).count() > 4, "{names:?}");
        let corel = crate::corel::load_from_bytes(&bytes).unwrap();
        assert!((corel.pages[0].width - 200.0).abs() < 0.01 && !is_text(&corel));
        // without the option there is no such part, and saving says what differs only with it
        let (plain, notes) = to_bytes_with_notes(&doc, &SaveOptions::default()).unwrap();
        assert!(crate::corel::load_from_bytes(&plain).is_err() && notes.is_empty());
        assert_eq!(to_bytes_with_notes(&doc, &SaveOptions { coreldraw: true, ..Default::default() }).unwrap().1, [crate::corel_export::NOTE_TEXT]);
    }

    #[test]
    fn what_coreldraw_saved_later_counts() {
        let (_, ours) = two_part(200.0, "Before");
        let (_, other) = two_part(400.0, "After");
        let stream = |bytes: &[u8]| {
            let mut v = vec![];
            zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap().by_name("content/riffData.cdr").unwrap().read_to_end(&mut v).unwrap();
            v
        };
        // packed again as it was, the drawing is still AnyVector's
        let same = rewritten(&ours, |_| {});
        assert!(detect(&same) == CdrKind::AnyVector && is_text(&load_from_bytes(&same).unwrap()));
        // CorelDRAW saved it as X5: its part changed, AnyVector's stayed as it was, or went
        for keep in [true, false] {
            let saved = rewritten(&ours, |v| {
                v.iter_mut().find(|(n, _)| n == "content/riffData.cdr").unwrap().1 = stream(&other);
                v.retain(|(n, _)| keep || !n.starts_with(BESIDE_CORELDRAW));
            });
            assert_eq!(detect(&saved), CdrKind::CorelDraw);
            let (doc, notes) = load_with_notes(&saved).unwrap();
            assert!((doc.pages[0].width - 400.0).abs() < 0.01 && !is_text(&doc));
            assert_eq!(notes, [NOTE_SAVED_SINCE]);
            assert!(embedded_fonts(std::io::Cursor::new(&saved)).is_empty());
        }
        assert!(load_with_notes(&ours).unwrap().1.is_empty());
        // or in its newer format, with whatever became of the old part
        let newer = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/corel/shapes-2026.cdr")).unwrap();
        for keep in [true, false] {
            let saved = rewritten(&ours, |v| {
                if !keep {
                    v.retain(|(n, _)| n != "content/riffData.cdr");
                }
                let mut z = zip::ZipArchive::new(std::io::Cursor::new(&newer)).unwrap();
                for i in 0..z.len() {
                    let mut f = z.by_index(i).unwrap();
                    let mut data = vec![];
                    f.read_to_end(&mut data).unwrap();
                    let name = f.name().unwrap().to_string();
                    v.retain(|(n, _)| *n != name);
                    v.push((name, data));
                }
            });
            assert_eq!(detect(&saved), CdrKind::CorelDraw);
            assert_eq!(load_from_bytes(&saved).unwrap().pages.len(), 2);
        }
    }

    #[test]
    fn the_preview_is_that_of_the_part_that_counts() {
        let dir = std::env::temp_dir().join(format!("anyvector-parts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (_, ours) = two_part(200.0, "Before");
        let (_, other) = two_part(1200.0, "After");
        let entry = |bytes: &[u8], name: &str| {
            let mut v = vec![];
            zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap().by_name(name).unwrap().read_to_end(&mut v).unwrap();
            v
        };
        let p = dir.join("a.cdr");
        std::fs::write(&p, &ours).unwrap();
        assert!(has_coreldraw_part(&p) && for_coreldraw(&p) == Some(vec![crate::corel_export::NOTE_TEXT.into()]));
        let (w, h, _) = read_thumbnail(&p).unwrap();
        assert!(w < h);
        // CorelDRAW saved it: its own preview
        let saved = rewritten(&ours, |v| {
            for (n, data) in v.iter_mut().filter(|(n, _)| n == "content/riffData.cdr" || n.starts_with("metadata/thumbnails/")) {
                *data = entry(&other, n);
            }
        });
        std::fs::write(&p, saved).unwrap();
        assert!(has_coreldraw_part(&p) && for_coreldraw(&p).is_some() && detect_file(&p) == Some(CdrKind::CorelDraw));
        let (w, h, _) = read_thumbnail(&p).unwrap();
        assert!(w > h);
        save(&Document::new(100.0, 100.0), &p, &SaveOptions::default()).unwrap();
        for p in [p, dir.join("none.cdr")] {
            assert!(!has_coreldraw_part(&p) && for_coreldraw(&p).is_none());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_drawing_coreldraw_cannot_have_is_saved_all_the_same() {
        let dir = std::env::temp_dir().join(format!("anyvector-no-part-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.cdr");
        let mut doc = Document::new(200.0, 300.0);
        // farther away than the numbers of a CorelDRAW file go
        let kind = vector_core::object::ObjKind::Text(vector_core::text::TextObj::artistic("Far", Default::default()));
        doc.pages[0].layers[0].objects.push(vector_core::object::Object::new(900, kind, kurbo::Affine::translate((1e9, 0.0)), Default::default()));
        let opts = SaveOptions { coreldraw: true, ..Default::default() };
        assert_eq!(save_with_notes(&doc, &p, &opts).unwrap(), [NOTE_NO_CORELDRAW]);
        // the file is AnyVector's own, and remembers what was wanted
        assert!(!has_coreldraw_part(&p) && for_coreldraw(&p).is_some() && detect_file(&p) == Some(CdrKind::AnyVector));
        assert!(is_text(&load(&p).unwrap()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// CorelDRAW has the file open: the drawing there stays whole, and nothing else is left beside it.
    #[cfg(windows)]
    #[test]
    fn a_file_another_program_keeps_is_not_damaged() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("anyvector-kept-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.cdr");
        std::fs::write(&p, b"as it was").unwrap();
        let read_only = 1;
        let kept = std::fs::OpenOptions::new().read(true).share_mode(read_only).open(&p).unwrap();
        assert!(matches!(save(&Document::new(100.0, 100.0), &p, &SaveOptions::default()), Err(IoError::Io(_))));
        assert_eq!(std::fs::read(&p).unwrap(), b"as it was");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        drop(kept);
        save(&Document::new(100.0, 100.0), &p, &SaveOptions::default()).unwrap();
        assert_eq!(detect_file(&p), Some(CdrKind::AnyVector));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn detects_coreldraw_files() {
        let mut riff = b"RIFF\0\0\0\0CDRvvers".to_vec();
        riff.extend_from_slice(&[0; 16]);
        assert_eq!(detect(&riff), CdrKind::CorelDraw);
        // a CorelDRAW file with nothing in it is reported as damaged, not as unsupported
        assert!(matches!(load_from_bytes(&riff), Err(IoError::Format(_))));
        // CorelDRAW 1 and 2 files open; a cut-off one is reported as damaged
        assert!(matches!(load_from_bytes(b"WL some old drawing"), Err(IoError::Format(_))));
        // a .vct archive renamed to .cdr still opens
        let v = crate::native::save_to_bytes(&Document::new(100.0, 100.0)).unwrap();
        assert_eq!(detect(&v), CdrKind::LegacyVector);
        assert!(load_from_bytes(&v).is_ok());
        // Corel metafiles (CMX), little- or big-endian: one that cannot be read says what it is
        for head in [&b"RIFF    CDRXcont"[..], b"RIFF    CMX1cont", b"RIFX    CMX1cont"] {
            assert_eq!(detect(head), CdrKind::CorelDraw);
            match load_from_bytes(head) {
                Err(IoError::Format(why)) => assert!(why.contains("Corel metafile (CMX)"), "{why}"),
                other => panic!("{:?}", other.map(|_| ())),
            }
        }
    }

    #[test]
    fn a_cdr_from_another_program_is_told_apart_from_a_damaged_drawing() {
        // random bytes, a text file, an empty file: not a drawing anyone recognises
        for bytes in [&b"\x89PNG\r\n\x1a\n not a drawing"[..], b"hello", b""] {
            assert_eq!(detect(bytes), CdrKind::Unknown);
            let e = load_from_bytes(bytes).unwrap_err();
            assert!(is_unrecognised(&e), "{e}");
        }
        // a ZIP that is not a drawing is not one either
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        zip.start_file("readme.txt", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"hi").unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        assert!(is_unrecognised(&load_from_bytes(&bytes).unwrap_err()));
        // a CorelDRAW file that is cut off is damaged, not unrecognised
        assert!(!is_unrecognised(&load_from_bytes(b"WL some old drawing").unwrap_err()));
        // AnyVector's own drawings and the CMX copies it writes are still told apart
        let d = Document::new(100.0, 100.0);
        assert_eq!(detect(&save_to_bytes(&d, &SaveOptions::default()).unwrap()), CdrKind::AnyVector);
        let (cmx, _) = crate::cmx_export::to_bytes(&d, &Default::default()).unwrap();
        assert_eq!(detect(&cmx), CdrKind::CorelDraw);
    }
}
