//! A drawing can come from anyone: what it brings along or points to is opened with care.

use super::*;
use crate::platform::OPENED;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vector_core::codes::Special;
use vector_core::document::ImageData;
use vector_core::ObjId;

type H<'a> = Harness<'a, AnyVectorApp>;

/// An inserted object with this name and these contents in the drawing in front, or one linked to a file.
fn object(h: &mut H, name: &str, contents: &str, link: Option<&str>) -> ObjId {
    // (a folder for each test: they run at the same time)
    let source = temp_file(&format!("from_others_{:?}", std::thread::current().id()), "source.txt");
    std::fs::write(&source, contents).unwrap();
    crate::dialogs::symmetry::insert_ole(h.state_mut(), &source, link.is_some(), true, false).unwrap();
    let d = h.state_mut().doc_mut().unwrap();
    let id = d.selection[0];
    let Some(Special::Ole { path, .. }) = &mut d.doc.find_mut(id).unwrap().special else { panic!("no inserted object") };
    *path = link.unwrap_or_default().into();
    rename(h, id, name);
    id
}

fn rename(h: &mut H, id: ObjId, name: &str) {
    let Some(Special::Ole { name: n, .. }) = &mut h.state_mut().doc_mut().unwrap().doc.find_mut(id).unwrap().special else { panic!("no inserted object") };
    *n = name.into();
}

/// A double click on the object: the files that are opened at once.
fn open(h: &mut H, id: ObjId) -> Vec<PathBuf> {
    crate::dialogs::symmetry::open_ole(h.state_mut(), id);
    settle(h);
    OPENED.take()
}

fn asks_about(h: &H, name: &str) -> bool {
    let asks = has_label(h, &format!("{name} can contain a program. Open it only if you trust the person who made this drawing.\nDo you want to open it?"));
    assert_eq!(asks, h.state().dialogs.open_file.is_some());
    asks
}

#[test]
fn an_inserted_object_is_written_to_its_own_folder_whatever_its_name() {
    let mut h = dialog_harness();
    let mine = temp_file("from_others_names", "mine.txt");
    let drawing = mine.with_file_name("drawing.cdr");
    std::fs::write(&mine, "mine").unwrap();
    let full = mine.display().to_string();
    let from_the_root = full.split_once(['/', '\\']).unwrap().1;
    let up = format!("{}{from_the_root}", "../".repeat(30));
    for name in [full.clone(), up.replace('\\', "/"), up.replace('/', "\\"), "mine.txt".into()] {
        object(&mut h, &name, "theirs", None);
        // as it comes in a file
        vector_io::cdr::save(&h.state().doc().unwrap().doc, &drawing, &Default::default()).unwrap();
        while !h.state().docs.is_empty() {
            h.state_mut().close_doc_now(0);
        }
        assert!(h.state_mut().open_path(&drawing));
        let d = h.state().doc().unwrap();
        let id = d.page_ref().all_objects().find(|o| matches!(&o.special, Some(Special::Ole { name: n, .. }) if *n == name)).unwrap().id;
        let own = crate::platform::temp_dir().join("AnyVector OLE").join(crate::outside::own_name(d, id));
        assert_eq!(open(&mut h, id), [own.join("mine.txt")], "{name}");
        assert_eq!(std::fs::read_to_string(own.join("mine.txt")).unwrap(), "theirs");
        assert_eq!(std::fs::read_to_string(&mine).unwrap(), "mine", "{name}");
        std::fs::remove_dir_all(own).unwrap();
        run_cmd(&mut h, Cmd::SelectAll);
        run_cmd(&mut h, Cmd::Delete);
    }
}

#[test]
fn an_inserted_object_that_can_hold_a_program_opens_after_a_yes() {
    let mut h = dialog_harness();
    let long = "x".repeat(150);
    let shown_long = format!("{}…{}.exe", &long[..40], &long[..35]);
    let long = format!("{long}.exe");
    for (name, shown) in [
        ("setup.exe", "setup.exe"),
        ("run.BAT", "run.BAT"),
        ("page.html", "page.html"),
        ("logo.svg", "logo.svg"),
        ("letter.docm", "letter.docm"),
        ("README", "README"),
        ("invoice.pdf.js", "invoice.pdf.js"),
        ("photo.jpg.lnk", "photo.jpg.lnk"),
        ("tool.exe. ", "tool.exe"),
        (&long, &shown_long),
    ] {
        let id = object(&mut h, name, "x", None);
        for answer in ["Enter", "No", "Yes"] {
            assert_eq!(open(&mut h, id), [PathBuf::new(); 0], "{name}");
            assert!(asks_about(&h, shown), "{name}");
            if answer == "Enter" {
                key(&mut h, egui::Key::Enter, true);
                key(&mut h, egui::Key::Enter, false);
                settle(&mut h);
            } else {
                click_label(&mut h, answer);
            }
            assert!(!asks_about(&h, shown));
            assert_eq!(OPENED.take().len(), (answer == "Yes") as usize, "{name}: {answer}");
        }
        assert_eq!(open(&mut h, id).len(), 1, "{name}: asked again");
        assert!(!asks_about(&h, shown));
        // that yes was for this file, not for any that the object has later
        rename(&mut h, id, "other.exe");
        assert_eq!(open(&mut h, id), [PathBuf::new(); 0]);
        assert!(asks_about(&h, "other.exe"), "{name}");
        click_label(&mut h, "No");
    }
    // behind a letter that is written from right to left, all else would be too: `exe.photo of fish.jpg`
    for letter in ['\u{5d0}', '\u{627}', '\u{fb1d}', '\u{fe8d}', '\u{10840}', '\u{1e900}'] {
        let id = object(&mut h, &format!("{letter}gpj.hsif fo otohp.exe"), "x", None);
        assert_eq!(open(&mut h, id), [PathBuf::new(); 0]);
        assert!(asks_about(&h, "_gpj.hsif fo otohp.exe"), "{letter:?}");
        click_label(&mut h, "No");
    }
    for name in ["letter.docx", "Photo.JPG", "plan.pdf", "old.cdr", "notes.txt"] {
        let id = object(&mut h, name, "x", None);
        assert_eq!(open(&mut h, id).len(), 1, "{name}");
        // another object of the drawing with the same number, as only a file can have it
        rename(&mut h, id, "setup.exe");
        assert_eq!(open(&mut h, id), [PathBuf::new(); 0]);
        assert!(asks_about(&h, "setup.exe"));
        click_label(&mut h, "No");
    }
    // Linux goes by what is in the file, too
    for contents in ["MZ\u{1}", "\u{7f}ELF", "#!/bin/sh", "L\0\0\0"] {
        let id = object(&mut h, "photo.png", contents, None);
        assert_eq!(open(&mut h, id), [PathBuf::new(); 0]);
        assert!(asks_about(&h, "photo.png"), "{contents:?}");
        click_label(&mut h, "No");
    }
    // one that the user makes (Create New)
    let page = temp_file("from_others_new", "New page.html");
    std::fs::write(&page, "<html></html>").unwrap();
    crate::dialogs::symmetry::insert_ole(h.state_mut(), &page, false, true, true).unwrap();
    settle(&mut h);
    assert_eq!(OPENED.take().len(), 1);
    assert!(!asks_about(&h, "New page.html"));
    let d = h.state().doc().unwrap();
    for o in d.page_ref().all_objects() {
        let _ = std::fs::remove_dir_all(crate::platform::temp_dir().join("AnyVector OLE").join(crate::outside::own_name(d, o.id)));
    }
}

/// A file that was still being opened comes to the front while the question shows.
#[test]
fn an_inserted_object_belongs_to_the_drawing_that_was_asked_about() {
    let mut h = dialog_harness();
    let id = object(&mut h, "page.html", "old", None);
    assert_eq!(open(&mut h, id), [PathBuf::new(); 0]);
    h.state_mut().new_default_document();
    h.state_mut().dialogs.new_doc = None;
    settle(&mut h);
    click_label(&mut h, "Yes");
    let file = OPENED.take().pop().unwrap();
    super::unsaved_work::save_there(&file, b"new");
    for _ in 0..6 {
        h.step();
    }
    let Some(Special::Ole { data, .. }) = &h.state().docs[0].doc.find(id).unwrap().special else { panic!("no inserted object") };
    assert_eq!(data, "bmV3", "new");
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

/// Inserted objects, and linked bitmaps in the Sources docker.
#[test]
fn a_file_that_a_drawing_points_to_opens_when_it_is_there_and_a_program_after_a_yes() {
    use crate::dockers::DockerId;
    let mut h = dock_harness(&[DockerId::Sources]);
    // (a name in Linux can have two lines)
    let program = temp_file("from_others_links", if cfg!(windows) { "tool.bat" } else { "to\nol.bat" });
    let picture = program.with_file_name("picture.png");
    for f in [&program, &picture] {
        std::fs::write(f, "").unwrap();
    }
    let gone = program.with_file_name("gone.png");
    for bitmap in [false, true] {
        for (path, opens, asks) in [(program.to_str().unwrap(), false, true), (picture.to_str().unwrap(), true, false), (gone.to_str().unwrap(), false, false), ("https://example.com/tool.exe", false, false)] {
            let name = Path::new(path).file_name().unwrap().to_str().unwrap();
            if bitmap {
                let d = h.state_mut().doc_mut().unwrap();
                let image = d.doc.add_image(ImageData { width: 1, height: 1, rgba: Arc::new(vec![0; 4]), encoded: Arc::new(vec![]), format: "png".into(), name: name.into() });
                d.doc.links = [(image, path.to_string())].into();
                h.step();
                let mut texts = vec![];
                texts_drawn(&h, &mut texts);
                let at = texts.iter().find(|t| t.0 == name).expect("a row of the docker").1.center();
                right_click(&mut h, at);
                h.step();
                // (in the menu: a button of the docker has the same name)
                {
                    use egui_kittest::kittest::Queryable;
                    h.get_by_role_and_label(egui::accesskit::Role::Button, "Open source file").click_accesskit();
                }
                settle(&mut h);
            } else {
                let id = object(&mut h, "picture.png", "", Some(path));
                crate::dialogs::symmetry::open_ole(h.state_mut(), id);
                settle(&mut h);
            }
            assert_eq!(OPENED.take(), if opens { vec![PathBuf::from(path)] } else { vec![] }, "{path}, {bitmap}");
            assert_eq!(asks_about(&h, &name.replace('\n', "_")), asks, "{path}, {bitmap}");
            let not_found = h.state_mut().dialogs.message_box.take();
            assert_eq!(not_found.is_some_and(|m| m.1.starts_with("The linked file was not found:") && m.1.contains(path)), !opens && !asks, "{path}, {bitmap}");
            if asks {
                click_label(&mut h, "Yes");
                assert_eq!(OPENED.take(), [PathBuf::from(path)]);
            }
        }
    }
    // one that was a picture when it was opened
    let id = object(&mut h, "picture.png", "", picture.to_str());
    assert_eq!(open(&mut h, id).len(), 1);
    std::fs::write(&picture, "#!/bin/sh").unwrap();
    assert_eq!(open(&mut h, id), [PathBuf::new(); 0]);
    assert!(asks_about(&h, "picture.png"));
}

/// The Assets docker lists them, too (Linked assets), and pictures of the user's own.
#[test]
fn a_picture_opens_from_the_assets_docker_with_the_same_care() {
    let mut h = dialog_harness();
    let picture = temp_file("from_others_assets", "photo.png");
    for (contents, asks) in [("#!/bin/sh", true), ("x", false)] {
        std::fs::write(&picture, contents).unwrap();
        h.state_mut().dockers.ui.assets.sel = Some(picture.clone());
        crate::dockers::assets::act(h.state_mut(), "edit");
        settle(&mut h);
        assert_eq!(OPENED.take().len(), !asks as usize, "{contents}");
        assert_eq!(asks_about(&h, "photo.png"), asks, "{contents}");
        if asks {
            click_label(&mut h, "No");
        }
        // the second time without a drawing
        while !h.state().docs.is_empty() {
            h.state_mut().close_doc_now(0);
        }
    }
}

/// Where a link leads to counts, not its name. (On Windows not everyone may make one; there every link asks.)
#[test]
fn a_link_that_leads_to_a_program_opens_after_a_yes() {
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_file as symlink;
    let mut h = dialog_harness();
    let link = temp_file("from_others_symlink", "photo.png");
    for (to, asks) in [("tool.py", true), ("picture.jpg", cfg!(windows))] {
        let file = link.with_file_name(to);
        std::fs::write(&file, "x").unwrap();
        let _ = std::fs::remove_file(&link);
        if let Err(e) = symlink(&file, &link) {
            assert!(cfg!(windows), "{e}");
            return;
        }
        let id = object(&mut h, "photo.png", "", link.to_str());
        assert_eq!(open(&mut h, id).len(), !asks as usize, "{to}");
        assert_eq!(asks_about(&h, "photo.png"), asks, "{to}");
        if asks {
            click_label(&mut h, "No");
        }
    }
}

/// Explorer reads only the beginning of such a path: that can be another file.
#[cfg(windows)]
#[test]
fn a_file_with_too_long_a_path_for_windows_is_told_and_not_opened() {
    let mut h = dialog_harness();
    let file = temp_file("from_others_long", "x").with_file_name("a".repeat(200)).join("b".repeat(100)).join("photo.png");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "x").unwrap();
    let path = file.display().to_string();
    let id = object(&mut h, "photo.png", "", Some(&path));
    assert_eq!(open(&mut h, id), [PathBuf::new(); 0]);
    let told = h.state_mut().dialogs.message_box.take().unwrap().1;
    assert!(told.starts_with(&format!("Could not open {path}:\n")) && told.contains("206"), "{told}");
}

/// Windows and its programs are careful with files that have this mark.
#[cfg(windows)]
#[test]
fn an_inserted_object_from_the_internet_is_marked_like_its_drawing() {
    let mark = |p: &Path| PathBuf::from(format!("{}:Zone.Identifier", p.display()));
    let mut h = dialog_harness();
    let drawing = temp_file("from_others_mark", "drawing.cdr");
    object(&mut h, "letter.docx", "x", None);
    vector_io::cdr::save(&h.state().doc().unwrap().doc, &drawing, &Default::default()).unwrap();
    for marked in [false, true] {
        if marked {
            std::fs::write(mark(&drawing), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        }
        h.state_mut().close_doc_now(0);
        assert!(h.state_mut().open_path(&drawing));
        let id = h.state().doc().unwrap().page_ref().all_objects().next().unwrap().id;
        let file = open(&mut h, id).pop().unwrap();
        assert_eq!(std::fs::read_to_string(mark(&file)).ok().as_deref(), marked.then_some("[ZoneTransfer]\r\nZoneId=3\r\n"));
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }
}

/// What a drawing, its pages and its objects are called leads to no other folder: the drawing can be a pattern that
/// came with a drawing from someone else.
#[test]
fn a_name_in_a_drawing_never_leads_to_another_folder() {
    use crate::dialogs::export::{ExportState, PdfState};
    let mut h = dialog_harness();
    set_cdr_notice(&mut h, false);
    add_selected_rect(&mut h);
    let mine = temp_file("from_others_paths", "mine");
    let dir = mine.with_file_name("a").join("b");
    let files = ["cdr", "pdf", "png"].map(|e| mine.with_extension(e));
    for f in &files {
        std::fs::write(f, "mine").unwrap();
    }
    let full = mine.display().to_string();
    for name in ["..\\..\\mine", "../../mine", "x\\..\\..\\..\\mine", "x/../../../mine", full.as_str(), "C:mine", "Flyer 5/6", "CON", ""] {
        std::fs::create_dir_all(&dir).unwrap();
        let a = h.state_mut();
        let d = &mut a.docs[0];
        (d.path, d.title, d.last_saved_backup) = (None, format!("{name}.cdr"), -100.0);
        d.history.touch();
        (a.settings.auto_backup, a.settings.auto_backup_minutes, a.settings.auto_backup_dir) = (true, 1, Some(dir.clone()));
        h.step();
        let a = h.state_mut();
        a.settings.auto_backup = false;
        a.save_copy_to(dir.clone(), "a folder");
        a.settings.last_export_dir = Some(dir.clone());
        let proposed = [PdfState::new(a, true).path, ExportState::new(a).path].map(PathBuf::from);
        let page = Some(a.docs[0].page_ref().id);
        let object = Some(a.docs[0].page_ref().all_objects().next().unwrap().id);
        let item = |page, object, format| crate::dockers::ExportItem { doc: a.docs[0].group, page, object, name: name.into(), suffix: String::new(), format, folder: dir.clone(), selected: false, dpi: 72.0 };
        let exported = [item(page, None, 0), item(None, object, 2)].map(|it| {
            let file = crate::exec::export_item_file(&it);
            crate::exec::export_item_to(a, &it, &file).unwrap();
            file
        });
        for p in proposed.iter().chain(&exported) {
            assert_eq!(p.parent(), Some(dir.as_path()), "{name}: {}", p.display());
            assert!(!p.file_name().unwrap().to_string_lossy().contains(std::path::is_separator), "{name}");
        }
        // the backup, the copy and the two exported files
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4, "{name}");
        for f in &files {
            assert_eq!(std::fs::read_to_string(f).unwrap(), "mine", "{name}: {}", f.display());
        }
        assert_eq!(std::fs::read_dir(mine.parent().unwrap()).unwrap().count(), 4, "{name}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
