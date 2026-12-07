//! Reads the .gms files of a folder given in VECTOR_MACRO_GMS_DIR (not run by default: the files are the
//! user's own and are not part of the repository).

#[test]
#[ignore]
fn reads_the_gms_files_of_a_folder() {
    let dir = std::env::var("VECTOR_MACRO_GMS_DIR").expect("set VECTOR_MACRO_GMS_DIR");
    let mut n = 0;
    let mut stack = vec![std::path::PathBuf::from(dir)];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("gms")) {
                match vector_macro::read_project(&std::fs::read(&p).unwrap()) {
                    Ok(pr) => {
                        println!("{}: protection {:?}", p.display(), pr.protection);
                        for m in &pr.modules {
                            let subs = m.source.lines().filter(|l| { let t = l.trim_start(); t.starts_with("Sub ") || t.starts_with("Public Sub ") || t.starts_with("Function ") || t.starts_with("Public Function ") }).count();
                            println!("    {:?} {} ({} bytes, {} procedures)", m.kind, m.name, m.source.len(), subs);
                            if m.kind != vector_macro::ModuleKind::Form {
                                match vector_macro::vba::parse::parse_module(&m.name, &m.source) {
                                    Ok(a) => println!("      parsed: {} procedures", a.procs.len()),
                                    Err(e) => { println!("      PARSE ERROR {e}"); if std::env::var("VECTOR_MACRO_ERRLINE").is_ok() { for k in e.line.saturating_sub(1)..=e.line { println!("      > {}", m.source.lines().nth(k.saturating_sub(1)).unwrap_or("")); } } }
                                }
                            }
                            if std::env::var("VECTOR_MACRO_PRINT").is_ok_and(|f| p.to_string_lossy().contains(&f)) && !pr.protection.user && !pr.protection.editor {
                                println!("{}", m.source);
                            }
                        }
                        n += 1;
                    }
                    Err(e) => println!("{}: ERROR {e}", p.display()),
                }
            }
        }
    }
    assert!(n > 0);
}
