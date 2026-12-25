//! The folders AnyVector keeps its own content in (templates, palettes, symbols...) and where the
//! user moved them (Options ▸ Global ▸ File Locations).
//!
//! Everything that reads or writes one of these folders asks here, so the page and the program
//! always mean the same folder. A chosen folder that is gone or can't be read keeps its setting:
//! the default folder stands in for it until it is back, and the page says so.

use crate::settings::{config_dir, Settings};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A folder the user can move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Open from Cloud and Save to Cloud: the folder a cloud service keeps in sync. It has no
    /// default, AnyVector asks for it the first time.
    Cloud,
    /// Where Open, Import, Save and Export start until they were used.
    Documents,
    /// The user's PDF presets.
    ExportPresets,
    Palettes,
    PrintStyles,
    Symbols,
    Templates,
    /// The words the user added to the spelling dictionaries (Windows keeps them itself).
    #[cfg(not(windows))]
    WritingTools,
}

impl Place {
    pub const ALL: &'static [Place] = &[
        Place::Cloud,
        Place::Documents,
        Place::ExportPresets,
        Place::Palettes,
        Place::PrintStyles,
        Place::Symbols,
        Place::Templates,
        #[cfg(not(windows))]
        Place::WritingTools,
    ];

    /// Its row of the page, which is also the name the setting is kept under.
    pub fn row(self) -> &'static str {
        match self {
            Place::Cloud => "Cloud",
            Place::Documents => "Documents",
            Place::ExportPresets => "Export Presets",
            Place::Palettes => "Palettes",
            Place::PrintStyles => "Print Styles",
            Place::Symbols => "Symbols",
            Place::Templates => "Templates",
            #[cfg(not(windows))]
            Place::WritingTools => "Writing Tools",
        }
    }

    pub fn of_row(row: &str) -> Option<Place> {
        Place::ALL.iter().copied().find(|p| p.row() == row)
    }

    /// The folder used when the user chose none.
    pub fn default_dir(self) -> Option<PathBuf> {
        let name = match self {
            Place::Cloud => return None,
            Place::Documents => return Some(dirs::document_dir().unwrap_or_else(|| PathBuf::from("."))),
            Place::ExportPresets => "PDF Presets",
            Place::Palettes => "Palettes",
            Place::PrintStyles => "Print Styles",
            Place::Symbols => "Symbols",
            Place::Templates => "Templates",
            #[cfg(not(windows))]
            Place::WritingTools => "Spelling",
        };
        Some(config_dir().join(name))
    }
}

/// The folder the user chose for a place.
pub fn chosen(s: &Settings, place: Place) -> Option<PathBuf> {
    match place {
        Place::Cloud => s.sync_folder.clone(),
        _ => s.file_locations.iter().find(|(k, _)| k == place.row()).map(|(_, v)| PathBuf::from(v)),
    }
}

/// Choose the folder of a place, or go back to the default one. False when the settings can't
/// hold the folder's name (they are Unicode text, a Linux name need not be).
pub fn choose(s: &mut Settings, place: Place, dir: Option<&Path>) -> bool {
    let name = match dir.map(|d| d.to_str()) {
        Some(None) => return false,
        Some(Some(n)) => Some(n.to_string()),
        None => None,
    };
    if place == Place::Cloud {
        s.sync_folder = name.map(PathBuf::from);
    } else {
        s.file_locations.retain(|(k, _)| k != place.row());
        s.file_locations.extend(name.map(|n| (place.row().to_string(), n)));
    }
    true
}

/// After the Options dialog: when Documents was moved, the next Open, Save and Export start in the
/// new folder, not in the one used last.
pub fn start_in_documents(before: &Settings, s: &mut Settings) {
    if chosen(before, Place::Documents) != chosen(s, Place::Documents) {
        sync(s);
        s.last_dir = Some(dir(Place::Documents));
        s.last_export_dir = None;
    }
}

thread_local! {
    /// The folders the user chose. Per thread: the interface runs on one thread, and tests
    /// running side by side each keep their own.
    static CHOSEN: RefCell<Vec<(Place, PathBuf)>> = const { RefCell::new(Vec::new()) };
    /// Until when an answer of [`opens`] holds, and the answer.
    static CHECKED: RefCell<HashMap<PathBuf, (Instant, bool)>> = RefCell::new(HashMap::new());
}

/// Follow the settings (on every frame).
pub fn sync(s: &Settings) {
    let now: Vec<(Place, PathBuf)> = Place::ALL.iter().filter_map(|p| Some((*p, chosen(s, *p)?))).collect();
    CHOSEN.with(|c| {
        if *c.borrow() != now {
            *c.borrow_mut() = now;
        }
    });
}

/// Whether a folder is there and can be read. Lists ask on every frame, and a folder on a network
/// drive that is gone answers only after seconds, so an answer holds for a while: the longer it
/// took, the longer.
pub fn opens(dir: &Path) -> bool {
    CHECKED.with(|c| {
        if let Some((until, ok)) = c.borrow().get(dir) {
            if Instant::now() < *until {
                return *ok;
            }
        }
        let start = Instant::now();
        let ok = std::fs::read_dir(dir).is_ok();
        let hold = (start.elapsed() * 50).clamp(Duration::from_secs(1), Duration::from_secs(300));
        c.borrow_mut().insert(dir.to_path_buf(), (Instant::now() + hold, ok));
        ok
    })
}

/// Ask the disk again (a folder made or removed by a test).
#[cfg(test)]
pub fn forget_checks() {
    CHECKED.with(|c| c.borrow_mut().clear());
}

/// The folder in use for a place: the one the user chose while it can be read, else the default
/// one, made when it is missing. `None` when there is neither (the cloud folder until it is chosen).
pub fn find(place: Place) -> Option<PathBuf> {
    let chosen = CHOSEN.with(|c| c.borrow().iter().find(|(p, _)| *p == place).map(|(_, d)| d.clone()));
    if let Some(d) = chosen.filter(|d| opens(d)) {
        return Some(d);
    }
    let d = place.default_dir()?;
    let _ = std::fs::create_dir_all(&d);
    Some(d)
}

/// [`find`] for the places that have a default folder.
pub fn dir(place: Place) -> PathBuf {
    find(place).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("anyvector-locations-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Every folder of the program is the one of its row: the chosen one, and the default again
    /// after Reset.
    #[test]
    fn a_chosen_folder_is_the_one_used() {
        let root = temp("used");
        let mut s = Settings { file_locations: vec![], sync_folder: None, ..Settings::default() };
        sync(&s);
        let users: [(Place, fn() -> PathBuf); 6] = [
            (Place::Documents, crate::settings::documents_dir),
            (Place::ExportPresets, crate::dialogs::export::presets_dir),
            (Place::Palettes, crate::dockers::palettes::my_palettes_dir),
            (Place::PrintStyles, crate::printing::styles_dir),
            (Place::Symbols, crate::dialogs::object::symbols_dir),
            // New from Template, Open Templates Folder and Save as Template
            (Place::Templates, crate::dialogs::new_doc::templates_dir),
        ];
        for (place, used) in users {
            assert_eq!(used(), place.default_dir().unwrap(), "{place:?} without a choice");
            let folder = root.join(format!("{} é ß", place.row()));
            std::fs::create_dir_all(&folder).unwrap();
            assert!(choose(&mut s, place, Some(&folder)));
            sync(&s);
            assert_eq!(chosen(&s, place), Some(folder.clone()));
            assert_eq!(used(), folder, "{place:?}");
            assert!(choose(&mut s, place, None));
            sync(&s);
            assert_eq!(used(), place.default_dir().unwrap(), "{place:?} after Reset");
        }
        assert!(s.file_locations.is_empty());
        // the cloud folder is the one Open from Cloud asked for
        assert_eq!(find(Place::Cloud), None);
        choose(&mut s, Place::Cloud, Some(&root));
        sync(&s);
        assert_eq!((find(Place::Cloud), s.sync_folder.clone()), (Some(root.clone()), Some(root.clone())));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A folder that is gone, or a file in its place, keeps its setting while the default one is
    /// used, and works again once it is back.
    #[test]
    fn a_missing_folder_falls_back_and_comes_back() {
        let root = temp("missing");
        let mut s = Settings { file_locations: vec![], ..Settings::default() };
        let gone = root.join("Templates");
        choose(&mut s, Place::Templates, Some(&gone));
        sync(&s);
        assert!(!opens(&gone));
        assert_eq!(dir(Place::Templates), Place::Templates.default_dir().unwrap());
        assert!(!gone.exists(), "the missing folder is not made");
        assert_eq!(chosen(&s, Place::Templates), Some(gone.clone()), "the setting stays");
        std::fs::write(&gone, "a file, not a folder").unwrap();
        forget_checks();
        assert_eq!(dir(Place::Templates), Place::Templates.default_dir().unwrap());
        std::fs::remove_file(&gone).unwrap();
        std::fs::create_dir_all(&gone).unwrap();
        forget_checks();
        assert_eq!(dir(Place::Templates), gone);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_folders_come_back_with_the_settings() {
        let mut s = Settings { file_locations: vec![], ..Settings::default() };
        choose(&mut s, Place::Templates, Some(Path::new("D:/Corel Content/Templates")));
        let mut back: Settings = serde_json::from_slice(&s.to_json().unwrap()).unwrap();
        assert_eq!(chosen(&back, Place::Templates), Some(PathBuf::from("D:/Corel Content/Templates")));
        // settings without the field (older ones), and a second choice for the same row
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(chosen(&old, Place::Templates), None);
        choose(&mut back, Place::Templates, Some(Path::new("E:/T")));
        assert_eq!(back.file_locations, vec![("Templates".to_string(), "E:/T".to_string())]);
        // the Cloud row was kept, and used by nothing, before it meant the sync folder
        back.file_locations.push(("Cloud".into(), "E:/Dropbox".into()));
        back.sync_folder = None;
        back.migrate();
        assert_eq!(chosen(&back, Place::Cloud), Some(PathBuf::from("E:/Dropbox")));
        assert_eq!(back.file_locations.len(), 1);
        back.file_locations.push(("Cloud".into(), "E:/Other".into()));
        back.migrate();
        assert_eq!(back.sync_folder, Some(PathBuf::from("E:/Dropbox")), "the folder in use wins");
    }

    /// Moving Documents starts Open, Save and Export there; any other change leaves the last
    /// folders alone.
    #[test]
    fn moving_documents_starts_the_file_dialogs_there() {
        let root = temp("documents");
        let mut before = Settings { file_locations: vec![], ..Settings::default() };
        before.last_dir = Some(PathBuf::from("C:/old"));
        before.last_export_dir = Some(PathBuf::from("C:/exports"));
        let mut s = before.clone();
        choose(&mut s, Place::Templates, Some(&root));
        start_in_documents(&before, &mut s);
        assert_eq!((s.last_dir.clone(), s.last_export_dir.clone()), (before.last_dir.clone(), before.last_export_dir.clone()));
        choose(&mut s, Place::Documents, Some(&root));
        start_in_documents(&before, &mut s);
        assert_eq!((s.last_dir.clone(), s.last_export_dir.clone()), (Some(root.clone()), None));
        // Reset goes back to the system's Documents folder
        let moved = s.clone();
        choose(&mut s, Place::Documents, None);
        start_in_documents(&moved, &mut s);
        assert_eq!(s.last_dir, Place::Documents.default_dir());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_unicode_is_refused() {
        use std::os::unix::ffi::OsStrExt;
        let mut s = Settings { file_locations: vec![], ..Settings::default() };
        choose(&mut s, Place::Templates, Some(Path::new("/srv/templates")));
        let odd = PathBuf::from(std::ffi::OsStr::from_bytes(b"/srv/mod\xe8les"));
        assert!(!choose(&mut s, Place::Templates, Some(&odd)));
        assert_eq!(chosen(&s, Place::Templates), Some(PathBuf::from("/srv/templates")), "the choice before it stays");
    }
}
