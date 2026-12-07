//! Macros: CorelDRAW GMS projects (VBA) run against the open document.
//!
//! A `.gms` is read with `vector-macro`; its modules are parsed and the macro runs in a small VBA
//! interpreter whose objects (`ActiveDocument`, `ActiveSelectionRange`…) are those of CorelDRAW,
//! backed by the document. A run is one undo step. The interpreter has no way out of the sandbox:
//! `Shell`, `Declare`, file access and `CreateObject` stop the macro with an error.

mod consts;
mod corel;
mod inputbox;

use std::path::{Path, PathBuf};

use vector_macro::vba::{interp::Interp, parse::parse_module};
use vector_macro::{ModuleKind, Project};

use crate::docview::DocView;

/// Folder the user's GMS projects are kept in (%APPDATA%\AnyVector\Macros).
pub fn macros_dir() -> PathBuf {
    let d = dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("AnyVector").join("Macros");
    d
}

/// A GMS project found in a folder: the macros it offers, as (module, procedure).
pub struct GmsProject {
    pub path: PathBuf,
    pub name: String,
    pub macros: Vec<(String, String)>,
    /// The project is locked for viewing: its macros may run, its source is not shown.
    pub locked: bool,
    /// Modules that could not be read (UserForms and the like), with the reason.
    pub notes: Vec<String>,
}

fn load(path: &Path) -> Result<(Project, Vec<vector_macro::vba::ast::ModuleAst>, Vec<String>), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let pr = vector_macro::read_project(&bytes)?;
    let mut mods = vec![];
    let mut notes = vec![];
    for m in &pr.modules {
        if m.kind == ModuleKind::Form {
            notes.push(format!("{}: UserForm not supported yet", m.name));
            continue;
        }
        match parse_module(&m.name, &m.source) {
            Ok(a) => mods.push(a),
            Err(e) => notes.push(format!("{}: {e}", m.name)),
        }
    }
    Ok((pr, mods, notes))
}

/// The GMS projects in a folder (and the folders below it), by name.
pub fn list(dir: &Path) -> Vec<GmsProject> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let ft = e.file_type();
            if ft.as_ref().is_ok_and(|t| t.is_symlink()) {
                continue;
            }
            if ft.is_ok_and(|t| t.is_dir()) {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("gms")) {
                let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                match std::panic::catch_unwind(|| load(&p)).unwrap_or_else(|_| Err("the file could not be read".into())) {
                    Ok((pr, mods, notes)) => {
                        struct Nop;
                        impl vector_macro::vba::Host for Nop {
                            fn global(&mut self, _: &str) -> vector_macro::vba::Res<Option<vector_macro::vba::Value>> {
                                Ok(None)
                            }
                            fn get(&mut self, _: u64, n: &str, _: &[vector_macro::vba::Value]) -> vector_macro::vba::Res<vector_macro::vba::Value> {
                                Err(vector_macro::vba::VbaError::unsupported(n))
                            }
                            fn set(&mut self, _: u64, n: &str, _: &[vector_macro::vba::Value], _: vector_macro::vba::Value) -> vector_macro::vba::Res<()> {
                                Err(vector_macro::vba::VbaError::unsupported(n))
                            }
                            fn items(&mut self, _: u64) -> vector_macro::vba::Res<Vec<vector_macro::vba::Value>> {
                                Ok(vec![])
                            }
                            fn msgbox(&mut self, _: &str, _: i64, _: &str) -> i64 {
                                1
                            }
                            fn input_box(&mut self, _: &str, _: &str, _: &str) -> Option<String> {
                                None
                            }
                        }
                        let mut nop = Nop;
                        let macros = Interp::new(&mut nop, mods).macros();
                        out.push(GmsProject { path: p, name, macros, locked: pr.protection.user || pr.protection.editor, notes });
                    }
                    Err(e) => out.push(GmsProject { path: p, name, macros: vec![], locked: false, notes: vec![e] }),
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Run one macro of a GMS file on the document. The whole run is one undo step; a macro that stops
/// with an error keeps what it did up to there (as in CorelDRAW) and the error is returned.
pub fn run(d: &mut DocView, path: &Path, module: &str, proc: &str) -> Result<(), String> {
    let (_, mods, _) = std::panic::catch_unwind(|| load(path)).map_err(|_| "the file could not be read".to_string())??;
    run_modules(d, mods, module, proc, true)
}

fn run_modules(d: &mut DocView, mods: Vec<vector_macro::vba::ast::ModuleAst>, module: &str, proc: &str, dialogs: bool) -> Result<(), String> {
    let mut host = corel::CorelHost::new(d);
    host.dialogs = dialogs;
    if dialogs {
        host.settings_file = Some(macros_dir().join("settings.json"));
    }
    let r = {
        let mut it = Interp::new(&mut host, mods);
        it.set_max_ops(20_000_000);
        it.run(Some(module), proc)
    };
    host.finish();
    r.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Affine;
    use vector_core::{Document, ObjKind, Object};

    const TWO_CIRCLES: &str = r#"
Sub Circles()
    Dim doc As Object, sr As Object, shp As Object, path As Object
    Set doc = Application.ActiveDocument
    Set sr = ActiveSelectionRange
    If sr Is Nothing Or sr.Count = 0 Then
        MsgBox "none"
        Exit Sub
    End If
    Set shp = sr.Shapes(1)
    Dim tmp As Object
    On Error Resume Next
    Set tmp = shp.ConvertToCurves
    On Error GoTo 0
    Set path = shp.Curve
    Dim r As Double
    r = 10# / 25.4
    Dim c1 As Object, c2 As Object
    Set c1 = doc.ActiveLayer.CreateEllipse2(path.Nodes(1).PositionX, path.Nodes(1).PositionY, r)
    Set c2 = doc.ActiveLayer.CreateEllipse2(path.Nodes(path.Nodes.Count).PositionX, path.Nodes(path.Nodes.Count).PositionY, r)
    If shp.Type = cdrCurveShape Then MsgBox "curve"
End Sub
"#;

    fn doc_with_line() -> (DocView, f64) {
        let mut d = DocView::new(Document::new(800.0, 600.0), "t".into(), 50);
        let id = d.doc.new_id();
        let np = vector_core::path::polyline(&[kurbo::Point::new(100.0, 100.0), kurbo::Point::new(300.0, 200.0)], false);
        let o = Object::new(id, ObjKind::Path(np), Affine::IDENTITY, Default::default());
        d.add_objects("add", vec![o]);
        let n = d.page_ref().layers.iter().map(|l| l.objects.len()).sum::<usize>() as f64;
        (d, n)
    }

    #[test]
    fn two_circles_on_the_ends_of_a_line_in_one_undo_step() {
        let (mut d, before) = doc_with_line();
        let mods = vec![parse_module("M", TWO_CIRCLES).unwrap()];
        run_modules(&mut d, mods, "M", "Circles", false).unwrap();
        let objs: Vec<&Object> = d.page_ref().layers.iter().flat_map(|l| l.objects.iter()).collect();
        assert_eq!(objs.len() as f64, before + 2.0);
        let e: Vec<_> = objs.iter().filter(|o| matches!(o.kind, ObjKind::Ellipse(_))).collect();
        assert_eq!(e.len(), 2);
        let mm20 = 20.0 / 25.4 * 72.0;
        for (o, c) in e.iter().zip([(100.0, 100.0), (300.0, 200.0)]) {
            let b = o.bounds();
            assert!((b.width() - mm20).abs() < 1e-6 && (b.height() - mm20).abs() < 1e-6, "{b:?}");
            assert!((b.center().x - c.0).abs() < 1e-6 && (b.center().y - c.1).abs() < 1e-6, "{b:?}");
        }
        d.undo();
        let after: usize = d.page_ref().layers.iter().map(|l| l.objects.len()).sum();
        assert_eq!(after as f64, before);
    }

    #[test]
    fn units_and_the_y_flip() {
        let mut d = DocView::new(Document::new(800.0, 600.0), "t".into(), 50);
        let src = "Sub R()\n  Dim s As Object\n  Set s = ActiveLayer.CreateRectangle(1, 3, 3, 1)\n  ActiveDocument.ReferencePoint = cdrBottomLeft\n  If Abs(s.PositionY - 1) > 0.000001 Then MsgBox \"bad\"\n  s.SetPosition 2, 2\nEnd Sub\n";
        let mods = vec![parse_module("M", src).unwrap()];
        run_modules(&mut d, mods, "M", "R", false).unwrap();
        let o = d.page_ref().layers.iter().flat_map(|l| l.objects.iter()).next().unwrap();
        let b = o.bounds();
        // 2 x 2 inches, its bottom-left corner moved to (2, 2) inches from the page's bottom-left
        assert!((b.x0 - 144.0).abs() < 1e-6 && (b.x1 - 288.0).abs() < 1e-6, "{b:?}");
        assert!((b.y1 - (600.0 - 144.0)).abs() < 1e-6 && (b.y0 - (600.0 - 288.0)).abs() < 1e-6, "{b:?}");
    }

    #[test]
    fn center_the_selection_and_remember_settings() {
        let (mut d, _) = doc_with_line();
        // a 200 x 100 pt box at (100, 100) on an 800 x 600 page: centred at (400, 300)
        let src = r#"
Sub Center()
    Dim dx As Double, dy As Double
    SaveSetting "T", "S", "K", "7"
    dx = ActiveDocument.ActivePage.SizeWidth / 2 - (ActiveSelection.LeftX + ActiveSelection.SizeWidth / 2)
    dy = ActiveDocument.ActivePage.SizeHeight / 2 - (ActiveSelection.BottomY + ActiveSelection.SizeHeight / 2)
    ActiveSelection.Move dx, dy
    If GetSetting("t", "s", "k", "0") <> "7" Then MsgBox "lost"
    ActiveDocument.ClearSelection
End Sub
"#;
        let mods = vec![parse_module("M", src).unwrap()];
        run_modules(&mut d, mods, "M", "Center", false).unwrap();
        let o = d.page_ref().layers.iter().flat_map(|l| l.objects.iter()).next().unwrap();
        let c = o.bounds().center();
        assert!((c.x - 400.0).abs() < 1e-6 && (c.y - 300.0).abs() < 1e-6, "{c:?}");
        assert!(d.selection.is_empty());
    }

    /// Runs every macro of the GMS files in AV_GMS_DIR (the user's own files, not in the repository) on a
    /// document with a selected two-node line, without dialogs, and prints what each did.
    #[test]
    #[ignore]
    fn real_gms_macros_run() {
        let dir = std::env::var("AV_GMS_DIR").expect("set AV_GMS_DIR");
        for pr in list(Path::new(&dir)) {
            if pr.name.starts_with("JQ") {
                continue;
            }
            for (m, p) in &pr.macros {
                if p.to_lowercase().starts_with("configure") {
                    continue;
                }
                let (mut d, before) = doc_with_line();
                let (_, mods, _) = load(&pr.path).unwrap();
                let r = run_modules(&mut d, mods, m, p, false);
                let after: usize = d.page_ref().layers.iter().map(|l| l.objects.len()).sum();
                println!("{} / {m}.{p}: {:?}; objects {} -> {after}; undo steps ok: {}", pr.name, r, before, d.history.can_undo());
            }
        }
    }

    #[test]
    fn a_macro_without_a_selection_changes_nothing() {
        let mut d = DocView::new(Document::new(800.0, 600.0), "t".into(), 50);
        let mods = vec![parse_module("M", TWO_CIRCLES).unwrap()];
        run_modules(&mut d, mods, "M", "Circles", false).unwrap();
        assert!(d.page_ref().layers.iter().all(|l| l.objects.is_empty()));
        assert!(!d.history.can_undo());
    }

    #[test]
    fn forbidden_things_stop_the_macro() {
        let mut d = DocView::new(Document::new(800.0, 600.0), "t".into(), 50);
        let src = "Sub X()
  Shell \"calc.exe\"
End Sub
";
        let mods = vec![parse_module("M", src).unwrap()];
        assert!(run_modules(&mut d, mods, "M", "X", false).is_err());
    }
}
