//! Reading the installed fonts (see `text::system_fonts`).
//!
//! On Windows this is fontdb's own scan of the fonts folders, then:
//! - the files in those folders it passes over: extensions in mixed capitals (`.Otf`), and faces
//!   that lack one of the names it asks for (see [`face_info`]);
//! - the files the registry lists as installed, for everyone and for the user (see
//!   `registered_files`): font managers, and "install as a shortcut", leave a font where it is.
//!
//! On Linux and the other free systems fontdb takes the folders and the generic families (serif,
//! sans-serif, monospace...) from fontconfig's configuration. These are added there:
//! - the standard folders are read as well, so fonts are found even where the configuration leaves
//!   a folder out or is missing (containers, minimal systems): the user's `~/.local/share/fonts`
//!   (`$XDG_DATA_HOME/fonts`) and `~/.fonts`, and `fonts` in each of `$XDG_DATA_DIRS` (by default
//!   `/usr/local/share/fonts` and `/usr/share/fonts`);
//! - the files fontconfig itself lists (`fc-list`), wherever they are;
//! - the generic families are given installed faces. fontconfig may name a family that isn't
//!   installed (Ubuntu's configuration names FreeSans), and text whose font is missing then showed
//!   in whatever face happened to come first. The Windows family comes first (Arial for
//!   sans-serif, as fontdb has it on Windows), then the open fonts made to its metrics
//!   (`fontsub::EQUIVALENTS`: Liberation Sans), then fontconfig's choice, then fonts most
//!   systems have, so a drawing measures the same as on Windows wherever it can.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Read the installed fonts into `db`.
pub fn load(db: &mut fontdb::Database) {
    db.load_system_fonts();
    #[cfg(windows)]
    {
        load_missing(db, &windows_dirs(|k| std::env::var(k).ok()));
        load_files(db, &registered_files());
    }
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android"))))]
    {
        load_missing(db, &standard_dirs(|k| std::env::var(k).ok()));
        load_files(db, &fontconfig_files());
        settle_generic_families(db);
    }
}

/// The folders Windows keeps fonts in: everyone's, then the user's own (the local folder since
/// Windows 10 1809; the roaming one holds some programs' fonts). `env` reads an environment
/// variable.
#[cfg(any(windows, test))]
fn windows_dirs(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let dir = |k: &str| env(k).filter(|v| !v.trim().is_empty()).map(PathBuf::from);
    let data = |k: &str, in_profile: &str| dir(k).or_else(|| dir("USERPROFILE").map(|p| p.join("AppData").join(in_profile))).map(|p| p.join("Microsoft").join("Windows").join("Fonts"));
    let mut out = vec![dir("SYSTEMROOT").unwrap_or_else(|| PathBuf::from("C:\\Windows")).join("Fonts")];
    out.extend(data("LOCALAPPDATA", "Local"));
    out.extend(data("APPDATA", "Roaming"));
    out
}

/// The font files the registry lists as installed, for everyone and for the user.
#[cfg(windows)]
fn registered_files() -> Vec<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let env = |k: &str| std::env::var(k).ok();
    let fonts = windows_dirs(env).remove(0);
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
        .into_iter()
        .flat_map(|root| registry_texts(root, "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts"))
        .filter_map(|v| registered_path(&v, &fonts, env))
        .collect()
}

/// The file a value of the registry's font list names: a file name alone is in the fonts folder
/// (`fonts`), anything else is a full path, which may start with a variable (`%ProgramFiles%`).
#[cfg(any(windows, test))]
fn registered_path(value: &str, fonts: &Path, env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let mut v = value.trim_matches(|c: char| c == '\0' || c == '"' || c.is_whitespace()).to_string();
    if let Some((name, rest)) = v.strip_prefix('%').and_then(|r| r.split_once('%')) {
        v = format!("{}{rest}", env(name)?);
    }
    if v.is_empty() {
        return None;
    }
    Some(if v.contains(['\\', '/', ':']) { PathBuf::from(v) } else { fonts.join(v) })
}

/// The texts among the values of a registry key (none when there is no such key).
#[cfg(windows)]
fn registry_texts(root: windows_sys::Win32::System::Registry::HKEY, key: &str) -> Vec<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegEnumValueW, RegOpenKeyExW, RegQueryInfoKeyW, KEY_READ, REG_EXPAND_SZ, REG_SZ};
    let key: Vec<u16> = key.encode_utf16().chain([0]).collect();
    let mut out = vec![];
    let mut h = null_mut();
    // SAFETY: the key's name ends in a zero, every pointer is to a live local of the size given,
    // and the key is closed once
    unsafe {
        if RegOpenKeyExW(root, key.as_ptr(), 0, KEY_READ, &mut h) != ERROR_SUCCESS {
            return out;
        }
        let (mut count, mut longest_name, mut longest_value) = (0u32, 0u32, 0u32);
        let known = RegQueryInfoKeyW(h, null_mut(), null_mut(), null(), null_mut(), null_mut(), null_mut(), &mut count, &mut longest_name, &mut longest_value, null_mut(), null_mut()) == ERROR_SUCCESS;
        let mut name = vec![0u16; longest_name as usize + 1];
        let mut value = vec![0u16; longest_value as usize / 2 + 1];
        for i in 0..if known { count } else { 0 } {
            let (mut name_len, mut bytes, mut kind) = (name.len() as u32, (value.len() * 2) as u32, 0u32);
            if RegEnumValueW(h, i, name.as_mut_ptr(), &mut name_len, null(), &mut kind, value.as_mut_ptr().cast(), &mut bytes) != ERROR_SUCCESS {
                continue;
            }
            if kind == REG_SZ || kind == REG_EXPAND_SZ {
                out.push(String::from_utf16_lossy(&value[..(bytes as usize / 2).min(value.len())]));
            }
        }
        RegCloseKey(h);
    }
    out
}

/// The font files fontconfig lists, through its own program. None when it isn't there, or takes
/// too long (it may be building its cache; the folders are read anyway).
#[cfg(all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android"))))]
fn fontconfig_files() -> Vec<PathBuf> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let Ok(mut child) = Command::new("fc-list").args(["--format", "%{file}\\n"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return vec![] };
    let Some(mut out) = child.stdout.take() else { return vec![] };
    let reader = std::thread::spawn(move || {
        let mut b = vec![];
        let _ = out.read_to_end(&mut b);
        b
    });
    let until = Instant::now() + Duration::from_secs(3);
    let done = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let list = reader.join().unwrap_or_default();
    if done { listed_files(&list) } else { vec![] }
}

/// The files of `fc-list`'s output, one per line, each once (it lists every face).
#[cfg(any(all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android"))), test))]
fn listed_files(list: &[u8]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = String::from_utf8_lossy(list).lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from).collect();
    files.sort();
    files.dedup();
    files
}

/// The folders fonts are installed in on Linux and the other free systems (the XDG base
/// directories, as fontconfig's own configuration lists them), the user's first: `fonts` in
/// `$XDG_DATA_HOME` (else `~/.local/share`), the older `~/.fonts`, then `fonts` in each of
/// `$XDG_DATA_DIRS` (else `/usr/local/share` and `/usr/share`), and always `/usr/share/fonts` and
/// `/usr/local/share/fonts`. `env` reads an environment variable; relative paths are ignored, as
/// the XDG specification says (a path is absolute when it starts at the root, so the rules can be
/// tested on Windows too).
pub fn standard_dirs(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let abs = |v: Option<String>| v.map(PathBuf::from).filter(|p| p.has_root());
    let home = abs(env("HOME"));
    let mut out: Vec<PathBuf> = vec![];
    match abs(env("XDG_DATA_HOME")) {
        Some(d) => out.push(d.join("fonts")),
        None => out.extend(home.iter().map(|h| h.join(".local/share/fonts"))),
    }
    out.extend(home.iter().map(|h| h.join(".fonts")));
    let data = env("XDG_DATA_DIRS").filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    out.extend(data.split(':').map(PathBuf::from).filter(|p| p.has_root()).map(|p| p.join("fonts")));
    out.extend(["/usr/share/fonts", "/usr/local/share/fonts"].map(PathBuf::from));
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

/// A font file fontdb reads: `.ttf`, `.otf` and their collections, in any capitals.
fn is_font_file(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["ttf", "otf", "ttc", "otc"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The real path of a file or folder.
fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Files already read, by their real paths, so one reached in two ways is read once.
struct Files {
    seen: HashSet<PathBuf>,
    /// The real paths of folders: Windows takes long to look one up, too long for each of a
    /// thousand files, so there a file goes by its folder's and its name in small letters.
    dirs: HashMap<PathBuf, PathBuf>,
}

impl Files {
    /// The files `db` has faces of.
    fn of(db: &fontdb::Database) -> Files {
        let mut out = Files { seen: HashSet::new(), dirs: HashMap::new() };
        let files: HashSet<&Path> = db
            .faces()
            .filter_map(|f| match &f.source {
                fontdb::Source::File(p) | fontdb::Source::SharedFile(p, _) => Some(p.as_path()),
                fontdb::Source::Binary(_) => None,
            })
            .collect();
        for p in files {
            out.add(p);
        }
        out
    }

    fn key(&mut self, p: &Path) -> PathBuf {
        match (p.parent(), p.file_name()) {
            (Some(dir), Some(name)) if cfg!(windows) => self.dirs.entry(dir.to_path_buf()).or_insert_with(|| real(dir)).join(name.to_string_lossy().to_lowercase()),
            _ => real(p),
        }
    }

    /// Note a file; false when it was there already.
    fn add(&mut self, p: &Path) -> bool {
        let key = self.key(p);
        self.seen.insert(key)
    }
}

/// Read those of `files` that `db` doesn't have yet and that hold a font, whatever their
/// extension: a system's own list of installed fonts, which also has fonts of other kinds
/// (`.fon`, Type 1) and files that are gone.
pub fn load_files(db: &mut fontdb::Database, files: &[PathBuf]) {
    let mut have = Files::of(db);
    for p in files {
        if have.add(p) && p.is_file() {
            load_file(db, p);
        }
    }
}

/// The number of fonts in a file, by how it starts: one in a TrueType or OpenType font, several
/// in a collection, none in anything else.
fn font_count(p: &Path) -> u32 {
    use std::io::Read;
    let mut start = [0u8; 12];
    if std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut start)).is_err() {
        return 0;
    }
    match &start[..4] {
        [0, 1, 0, 0] | b"OTTO" | b"true" => 1,
        b"ttcf" => ttf_parser::fonts_in_collection(&start).unwrap_or(0).min(1000),
        _ => 0,
    }
}

/// Read a font file into `db`: the faces fontdb takes, and those it turns down for want of a name
/// (see [`face_info`]). A file that can't be read is left out, as fontdb's own scan does.
fn load_file(db: &mut fontdb::Database, p: &Path) {
    let (count, before) = (font_count(p), db.len());
    if count == 0 || db.load_font_file(p).is_err() || db.len() - before >= count as usize {
        return;
    }
    let Ok(data) = std::fs::read(p) else { return };
    let is_file = |s: &fontdb::Source| matches!(s, fontdb::Source::File(f) if f == p);
    let have: HashSet<u32> = db.faces().filter(|f| is_file(&f.source)).map(|f| f.index).collect();
    for index in (0..count).filter(|i| !have.contains(i)) {
        if let Some(face) = face_info(&data, index, fontdb::Source::File(p.to_path_buf())) {
            db.push_face_info(face);
        }
    }
}

/// A face as fontdb describes it, for one fontdb turns down because it has no PostScript name, or
/// its family name only in an old code page (see `fontnames`), as some Chinese fonts do. None for
/// a file that isn't a font, or a font without any name.
fn face_info(data: &[u8], index: u32, source: fontdb::Source) -> Option<fontdb::FaceInfo> {
    use crate::fontnames::{face_names, Kind};
    use fontdb::{Language, Stretch};
    let face = ttf_parser::Face::parse(data, index).ok()?;
    let names = face_names(data, index);
    // English first, as fontdb has it; which other language it is isn't used
    let of = |kind: Kind| -> Vec<(String, Language)> {
        let (english, other): (Vec<_>, Vec<_>) = names.iter().filter(|n| n.kind == kind).partition(|n| n.english());
        english.into_iter().map(|n| (n.text.clone(), Language::English_UnitedStates)).chain(other.into_iter().map(|n| (n.text.clone(), Language::Unknown))).collect()
    };
    let families = [Kind::Typographic, Kind::Family, Kind::Full, Kind::PostScript].into_iter().map(of).find(|v| !v.is_empty())?;
    let post_script_name = of(Kind::PostScript).into_iter().map(|(n, _)| n).next().unwrap_or_else(|| families[0].0.replace(' ', ""));
    Some(fontdb::FaceInfo {
        id: fontdb::ID::dummy(),
        source,
        index,
        families,
        post_script_name,
        style: match face.style() {
            ttf_parser::Style::Normal => fontdb::Style::Normal,
            ttf_parser::Style::Italic => fontdb::Style::Italic,
            ttf_parser::Style::Oblique => fontdb::Style::Oblique,
        },
        weight: fontdb::Weight(face.weight().to_number()),
        stretch: match face.width().to_number() {
            1 => Stretch::UltraCondensed,
            2 => Stretch::ExtraCondensed,
            3 => Stretch::Condensed,
            4 => Stretch::SemiCondensed,
            6 => Stretch::SemiExpanded,
            7 => Stretch::Expanded,
            8 => Stretch::ExtraExpanded,
            9 => Stretch::UltraExpanded,
            _ => Stretch::Normal,
        },
        monospaced: face.is_monospaced(),
    })
}

/// Read the font files under `dirs` (and their subfolders) that `db` doesn't have yet, comparing
/// real paths, so a file reached through another folder or a link is read once.
pub fn load_missing(db: &mut fontdb::Database, dirs: &[PathBuf]) {
    let mut have = Files::of(db);
    let mut visited: HashSet<PathBuf> = HashSet::new();
    let mut stack: Vec<PathBuf> = dirs.iter().rev().cloned().collect();
    while let Some(dir) = stack.pop() {
        // a folder once, however it is reached (links can make loops)
        if !visited.insert(real(&dir)) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<(PathBuf, std::fs::FileType)> = entries.flatten().filter_map(|e| Some((e.path(), e.file_type().ok()?))).collect();
        // the same order on every run
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let mut subdirs = vec![];
        for (p, kind) in entries {
            // a link is what it leads to
            if kind.is_dir() || (kind.is_symlink() && p.is_dir()) {
                subdirs.push(p);
            } else if is_font_file(&p) && have.add(&p) && (kind.is_file() || p.is_file()) {
                load_file(db, &p);
            }
        }
        stack.extend(subdirs.into_iter().rev());
    }
}

/// The family `fontdb` names a generic family by on Windows, where it is always installed.
const WINDOWS_GENERIC: [(fontdb::Family<'static>, &str); 5] = [
    (fontdb::Family::Serif, "Times New Roman"),
    (fontdb::Family::SansSerif, "Arial"),
    (fontdb::Family::Monospace, "Courier New"),
    (fontdb::Family::Cursive, "Comic Sans MS"),
    (fontdb::Family::Fantasy, "Impact"),
];

/// Families most free systems have, by generic family, after the Windows one and its equivalents
/// and fontconfig's choice.
fn common(generic: fontdb::Family<'_>) -> &'static [&'static str] {
    match generic {
        fontdb::Family::Serif => &["DejaVu Serif", "Noto Serif", "FreeSerif"],
        fontdb::Family::Monospace => &["DejaVu Sans Mono", "Noto Sans Mono", "FreeMono", "Ubuntu Mono"],
        fontdb::Family::Cursive => &["URW Chancery L", "Z003"],
        _ => &["DejaVu Sans", "Noto Sans", "FreeSans", "Ubuntu", "Cantarell", "Open Sans", "Roboto"],
    }
}

/// The family to use for `generic`, best first: the Windows family, the open fonts made to its
/// metrics, `configured` (fontconfig's choice), then [`common`] ones. `installed` says whether a
/// family is installed. None when none of them is.
pub fn generic_family(generic: fontdb::Family<'_>, configured: &str, installed: impl Fn(&str) -> bool) -> Option<String> {
    let windows = WINDOWS_GENERIC.iter().find(|(g, _)| *g == generic).map(|(_, n)| *n)?;
    std::iter::once(windows)
        .chain(crate::fontsub::equivalents(windows).iter().copied())
        .chain(std::iter::once(configured))
        .chain(common(generic).iter().copied())
        .find(|f| !f.is_empty() && installed(f))
        .map(str::to_string)
}

/// Give each generic family an installed family (see the module notes); one with none of its
/// candidates installed gets sans-serif's, or the first installed family by name.
pub fn settle_generic_families(db: &mut fontdb::Database) {
    let installed: HashSet<String> = db.faces().flat_map(|f| f.families.iter().map(|(n, _)| n.clone())).collect();
    if installed.is_empty() {
        return;
    }
    let first = installed.iter().min_by_key(|n| (n.to_lowercase(), (*n).clone())).cloned().unwrap_or_default();
    let has = |f: &str| installed.contains(f);
    let pick = |db: &fontdb::Database, g: fontdb::Family<'_>| generic_family(g, db.family_name(&g), has);
    let sans = pick(db, fontdb::Family::SansSerif).unwrap_or(first);
    let serif = pick(db, fontdb::Family::Serif).unwrap_or_else(|| sans.clone());
    let mono = pick(db, fontdb::Family::Monospace).unwrap_or_else(|| sans.clone());
    let cursive = pick(db, fontdb::Family::Cursive).unwrap_or_else(|| sans.clone());
    let fantasy = pick(db, fontdb::Family::Fantasy).unwrap_or_else(|| sans.clone());
    db.set_sans_serif_family(sans);
    db.set_serif_family(serif);
    db.set_monospace_family(mono);
    db.set_cursive_family(cursive);
    db.set_fantasy_family(fantasy);
}

/// Give each Windows font that isn't installed the faces of its first installed open equivalent
/// (`fontsub::EQUIVALENTS`: Liberation Sans for Arial), under the Windows name. For programs that
/// find fonts by name only, as usvg, which sets an SVG's text in its first family that is
/// installed, else in the serif face: an SVG's Arial then measures as on Windows instead of
/// turning serif. Not for the drawings' fonts: `FontDb::resolve` knows the equivalents, and tells
/// the font is substituted.
pub fn alias_equivalents(db: &mut fontdb::Database) {
    let named = |f: &fontdb::FaceInfo, name: &str| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(name));
    for (windows, equivalents) in crate::fontsub::EQUIVALENTS {
        if db.faces().any(|f| named(f, windows)) {
            continue;
        }
        let Some(faces) = equivalents.iter().map(|e| db.faces().filter(|f| named(f, e)).cloned().collect::<Vec<_>>()).find(|v| !v.is_empty()) else {
            continue;
        };
        for mut f in faces {
            f.families = vec![(windows.to_string(), fontdb::Language::English_UnitedStates)];
            db.push_face_info(f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
    }

    #[test]
    fn standard_folders_follow_the_xdg_variables() {
        let p = |s: &str| PathBuf::from(s);
        // the defaults
        assert_eq!(
            standard_dirs(env(&[("HOME", "/home/ana")])),
            vec![p("/home/ana/.local/share/fonts"), p("/home/ana/.fonts"), p("/usr/local/share/fonts"), p("/usr/share/fonts")]
        );
        // the user's and the system's data folders moved; the standard ones are still read
        assert_eq!(
            standard_dirs(env(&[("HOME", "/home/ana"), ("XDG_DATA_HOME", "/data/ana"), ("XDG_DATA_DIRS", "/opt/share:/usr/share:relative/share")])),
            vec![p("/data/ana/fonts"), p("/home/ana/.fonts"), p("/opt/share/fonts"), p("/usr/share/fonts"), p("/usr/local/share/fonts")]
        );
        // no home folder, a relative XDG_DATA_HOME (ignored), an empty XDG_DATA_DIRS (the default)
        assert_eq!(standard_dirs(env(&[("XDG_DATA_HOME", "rel"), ("XDG_DATA_DIRS", "")])), vec![p("/usr/local/share/fonts"), p("/usr/share/fonts")]);
    }

    #[test]
    fn font_files_are_known_by_their_extension_in_any_capitals() {
        for f in ["a.ttf", "b.OTF", "c.Ttc", "d.otc"] {
            assert!(is_font_file(Path::new(f)), "{f}");
        }
        for f in ["a.pfb", "b.ttf.bak", "fonts.dir", "c"] {
            assert!(!is_font_file(Path::new(f)), "{f}");
        }
    }

    use crate::fontnames::made_up::{self, FONT};

    /// An empty folder of the test's own.
    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("anyvector-sysfonts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn families(db: &fontdb::Database) -> Vec<String> {
        let mut v: Vec<String> = db.faces().map(|f| f.families[0].0.clone()).collect();
        v.sort();
        v
    }

    /// #191: a system's own list of installed fonts names files in any folder, whatever their
    /// extension, next to fonts of other kinds and files that are gone.
    #[test]
    fn listed_font_files_are_read_wherever_they_are() {
        let root = folder("listed");
        let named = |family: &str| made_up::font(&[made_up::windows(0x409, 1, family), made_up::windows(0x409, 6, family)]);
        std::fs::create_dir_all(root.join("manager")).unwrap();
        std::fs::write(root.join("manager/a.Otf"), named("Mixed Capitals")).unwrap();
        std::fs::write(root.join("manager/b.dat"), named("Odd Extension")).unwrap();
        std::fs::write(root.join("manager/c.fon"), b"MZ, a bitmap font").unwrap();
        std::fs::write(root.join("manager/d.ttf"), b"no").unwrap();
        let files: Vec<PathBuf> = ["a.Otf", "b.dat", "c.fon", "d.ttf", "gone.ttf", "a.Otf"].iter().map(|f| root.join("manager").join(f)).collect();
        let mut db = fontdb::Database::new();
        load_files(&mut db, &files);
        assert_eq!(families(&db), ["Mixed Capitals", "Odd Extension"]);
        // read already: not again
        load_files(&mut db, &files);
        load_missing(&mut db, std::slice::from_ref(&root));
        assert_eq!(db.len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Fonts fontdb turns down: no PostScript name, or a family name only in a code page.
    #[test]
    fn faces_without_the_names_fontdb_wants_are_read() {
        let root = folder("names");
        let gbk = |s: &str| encoding_rs::GBK.encode(s).0.into_owned();
        let fonts = [
            ("a.ttf", made_up::font(&[made_up::windows(0x804, 1, "签名体"), made_up::windows(0x409, 1, "Signature")]), "Signature"),
            ("b.ttf", made_up::font(&[(3, 3, 0x804, 1, gbk("方正舒体"))]), "方正舒体"),
            ("c.ttf", made_up::font(&[made_up::windows(0x409, 6, "OnlyPostScript")]), "OnlyPostScript"),
        ];
        for (file, data, _) in &fonts {
            std::fs::write(root.join(file), data).unwrap();
        }
        // no name at all: not a font anyone can ask for
        std::fs::write(root.join("d.ttf"), made_up::font(&[])).unwrap();
        let mut plain = fontdb::Database::new();
        plain.load_fonts_dir(&root);
        assert_eq!(plain.len(), 0, "fontdb reads them itself; this isn't needed any more");
        let mut db = fontdb::Database::new();
        load_missing(&mut db, std::slice::from_ref(&root));
        let mut want: Vec<&str> = fonts.iter().map(|f| f.2).collect();
        want.sort();
        assert_eq!(families(&db), want);
        let face = db.faces().next().unwrap().clone();
        assert_eq!((face.weight, face.stretch, face.style), (fontdb::Weight::NORMAL, fontdb::Stretch::Normal, fontdb::Style::Normal));
        // the face can be used
        assert!(db.with_face_data(face.id, |d, i| ttf_parser::Face::parse(d, i).is_ok()).unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_registry_names_files_or_paths() {
        let vars = env(&[("ProgramFiles", "D:\\Programs")]);
        let fonts = PathBuf::from("C:\\Windows\\Fonts");
        let path = |v: &str| registered_path(v, &fonts, &vars);
        assert_eq!(path("SourceHanSerifCN-Regular.otf\0"), Some(fonts.join("SourceHanSerifCN-Regular.otf")));
        assert_eq!(path("E:\\Fonts\\思源宋体.ttc"), Some(PathBuf::from("E:\\Fonts\\思源宋体.ttc")));
        assert_eq!(path("\\\\server\\fonts\\a.ttf"), Some(PathBuf::from("\\\\server\\fonts\\a.ttf")));
        assert_eq!(path("\"%ProgramFiles%\\App\\b.ttf\""), Some(PathBuf::from("D:\\Programs\\App\\b.ttf")));
        assert_eq!(path("%NoSuchVariable%\\b.ttf"), None);
        assert_eq!(path(" \0"), None);
    }

    #[test]
    fn windows_keeps_fonts_in_three_folders() {
        let under = |root: &str, parts: &[&str]| parts.iter().fold(PathBuf::from(root), |p, x| p.join(x));
        let user = |root: &str| under(root, &["Microsoft", "Windows", "Fonts"]);
        let all = [("SYSTEMROOT", "D:\\Win"), ("LOCALAPPDATA", "E:\\Local"), ("APPDATA", "E:\\Roaming"), ("USERPROFILE", "E:\\Ana")];
        assert_eq!(windows_dirs(env(&all)), vec![under("D:\\Win", &["Fonts"]), user("E:\\Local"), user("E:\\Roaming")]);
        // from the profile when the folders have no variable of their own
        let profile = under("E:\\Ana", &["AppData"]);
        assert_eq!(windows_dirs(env(&all[3..])), vec![under("C:\\Windows", &["Fonts"]), user(profile.join("Local").to_str().unwrap()), user(profile.join("Roaming").to_str().unwrap())]);
    }

    #[test]
    fn fontconfig_lists_a_file_for_every_face() {
        let list = "/usr/share/fonts/b.ttc\n/usr/share/fonts/b.ttc\n\n/opt/fonts/思源宋体.otf\n";
        assert_eq!(listed_files(list.as_bytes()), ["/opt/fonts/思源宋体.otf", "/usr/share/fonts/b.ttc"].map(PathBuf::from));
        assert!(listed_files(b"").is_empty());
    }

    /// What this computer's registry lists is read: every font file it names that exists is among
    /// the installed fonts (bitmap and Type 1 fonts aren't font files the program reads).
    #[cfg(windows)]
    #[test]
    fn fonts_the_registry_lists_are_installed_fonts() {
        let files = registered_files();
        assert!(files.iter().any(|f| f.is_file()), "{} files", files.len());
        assert!(files.iter().all(|f| f.is_absolute()));
        let mut have = Files::of(crate::text::system_fonts());
        let missing: Vec<&PathBuf> = files.iter().filter(|f| f.is_file() && font_count(f) > 0 && have.add(f)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn fonts_in_the_standard_folders_are_read_once() {
        let root = std::env::temp_dir().join(format!("anyvector-sysfonts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let sub = root.join("user/truetype/selawik");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("Selawik.TTF"), FONT).unwrap();
        std::fs::write(sub.join("notes.txt"), b"not a font").unwrap();
        let mut db = fontdb::Database::new();
        // one folder given twice, and its parent: the file is read once
        let dirs = [root.join("user"), root.join("user/truetype"), root.join("user"), root.join("missing")];
        load_missing(&mut db, &dirs);
        assert_eq!(db.len(), 1);
        assert_eq!(db.faces().next().unwrap().families[0].0, "Selawik");
        // a database that has it already doesn't read it again
        load_missing(&mut db, &dirs);
        assert_eq!(db.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn generic_families_prefer_windows_metrics_then_fontconfig() {
        let installed = |list: &'static [&'static str]| move |f: &str| list.contains(&f);
        let pick = |g, configured, list| generic_family(g, configured, installed(list));
        // Windows' own family when installed
        assert_eq!(pick(fontdb::Family::SansSerif, "DejaVu Sans", &["Arial", "DejaVu Sans"]).as_deref(), Some("Arial"));
        // else the one made to its metrics, before fontconfig's choice
        assert_eq!(pick(fontdb::Family::SansSerif, "DejaVu Sans", &["Liberation Sans", "DejaVu Sans"]).as_deref(), Some("Liberation Sans"));
        assert_eq!(pick(fontdb::Family::Serif, "Noto Serif", &["Liberation Serif", "Noto Serif"]).as_deref(), Some("Liberation Serif"));
        assert_eq!(pick(fontdb::Family::Monospace, "Noto Sans Mono", &["Liberation Mono", "Noto Sans Mono"]).as_deref(), Some("Liberation Mono"));
        // fontconfig's choice when it is installed (FreeSans isn't, as on Ubuntu)
        assert_eq!(pick(fontdb::Family::SansSerif, "Noto Sans", &["Noto Sans", "DejaVu Sans"]).as_deref(), Some("Noto Sans"));
        assert_eq!(pick(fontdb::Family::SansSerif, "FreeSans", &["Noto Sans", "DejaVu Sans"]).as_deref(), Some("DejaVu Sans"));
        assert_eq!(pick(fontdb::Family::SansSerif, "FreeSans", &["Some Font"]), None);
    }

    #[test]
    fn every_generic_family_gets_an_installed_face() {
        let mut db = fontdb::Database::new();
        db.load_font_data(FONT.to_vec());
        // what fontconfig set on Ubuntu, none of it installed here
        db.set_sans_serif_family("FreeSans");
        db.set_serif_family("FreeSerif");
        settle_generic_families(&mut db);
        for g in [fontdb::Family::SansSerif, fontdb::Family::Serif, fontdb::Family::Monospace, fontdb::Family::Cursive, fontdb::Family::Fantasy] {
            assert_eq!(db.family_name(&g), "Selawik");
            assert!(db.query(&fontdb::Query { families: &[g], ..Default::default() }).is_some());
        }
    }

    #[test]
    fn windows_names_get_the_faces_of_their_installed_equivalents() {
        // Selawik under made-up names: a regular and a bold face of each family
        let mut db = fontdb::Database::new();
        for (family, file) in [("Liberation Sans", "selawk.ttf"), ("Liberation Sans", "selawkb.ttf"), ("Times New Roman", "selawk.ttf"), ("Carlito", "selawk.ttf")] {
            let data = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../anyvector/assets/fonts").join(file)).unwrap();
            let id = db.load_font_source(fontdb::Source::Binary(std::sync::Arc::new(data)))[0];
            let mut face = db.face(id).unwrap().clone();
            db.remove_face(id);
            face.families = vec![(family.into(), fontdb::Language::English_UnitedStates)];
            face.post_script_name = format!("{family} {file}");
            db.push_face_info(face);
        }
        alias_equivalents(&mut db);
        let faces = |name: &str| {
            let mut v: Vec<(String, u16)> = db.faces().filter(|f| f.families.iter().any(|(n, _)| n == name)).map(|f| (f.post_script_name.clone(), f.weight.0)).collect();
            v.sort();
            v
        };
        // Arial is Liberation Sans, both faces; Calibri Carlito
        assert_eq!(faces("Arial"), faces("Liberation Sans"));
        assert_eq!(faces("Arial").len(), 2);
        assert_eq!(faces("Calibri"), faces("Carlito"));
        let bold = db.query(&fontdb::Query { families: &[fontdb::Family::Name("Arial")], weight: fontdb::Weight::BOLD, ..Default::default() });
        assert_eq!(db.face(bold.unwrap()).unwrap().post_script_name, "Liberation Sans selawkb.ttf");
        // an installed Windows font is itself; one with no equivalent installed is left out
        assert_eq!(faces("Times New Roman").len(), 1);
        assert!(faces("Cambria").is_empty());
        assert!(faces("Courier New").is_empty());
        // once only
        let n = db.len();
        alias_equivalents(&mut db);
        assert_eq!(db.len(), n);
    }

    /// The installed fonts as the program reads them: on Linux every generic family is an
    /// installed one (fontconfig's choice may not be).
    #[test]
    fn the_system_fonts_have_installed_generic_families() {
        let db = crate::text::system_fonts();
        if db.is_empty() {
            eprintln!("no fonts installed; skipped");
            return;
        }
        if cfg!(all(unix, not(target_os = "macos"))) {
            for g in [fontdb::Family::SansSerif, fontdb::Family::Serif, fontdb::Family::Monospace] {
                assert!(db.query(&fontdb::Query { families: &[g], ..Default::default() }).is_some(), "{g:?} = {}", db.family_name(&g));
            }
        }
    }
}
