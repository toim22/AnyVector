//! The program's icon is one drawing wherever it is shown (#172): Explorer, the shortcuts, the file types, the setup, the
//! window and the taskbar on Windows, and the icon theme on Linux. `cargo run -p xtask -- brand` draws every file.

use image::{imageops, RgbaImage};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().expect("xtask lives in the repository").to_path_buf()
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}")).replace("\r\n", "\n")
}

/// The pictures of `anyvector.ico`, as PNG files, by size.
fn ico() -> Vec<(u32, Vec<u8>)> {
    let ico = std::fs::read(root().join("crates/anyvector/assets/anyvector.ico")).unwrap();
    let number = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
    let mut frames = vec![];
    for entry in (0..ico[4] as usize).map(|i| 6 + 16 * i) {
        let (len, at) = (number(entry + 8), number(entry + 12));
        let png = ico[at..at + len].to_vec();
        let img = image::load_from_memory(&png).unwrap();
        // 0 is how the file says 256
        assert_eq!((ico[entry], ico[entry + 1]), (img.width() as u8, img.height() as u8), "the size Windows looks for");
        assert_eq!(img.width(), img.height());
        frames.push((img.width(), png));
    }
    frames
}

/// How far two pictures of the same size are from each other on a gray ground: 0 the same, 255 black and white.
fn difference(a: &RgbaImage, b: &RgbaImage) -> f64 {
    assert_eq!(a.dimensions(), b.dimensions());
    let on_gray = |p: &image::Rgba<u8>, c: usize| (p[c] as f64 * p[3] as f64 + 128.0 * (255 - p[3]) as f64) / 255.0;
    let sum: f64 = a.pixels().zip(b.pixels()).flat_map(|(a, b)| (0..3).map(move |c| (on_gray(a, c) - on_gray(b, c)).abs())).sum();
    sum / (a.width() * a.height() * 3) as f64
}

#[test]
fn every_size_is_the_same_drawing() {
    let frames = ico();
    let sizes: Vec<u32> = frames.iter().map(|f| f.0).collect();
    // what Windows asks for: small icons, taskbar buttons and large icons, on displays of these scales
    for scale in [100, 125, 150, 175, 200, 225, 250, 300] {
        for base in [16, 24, 32] {
            assert!(sizes.contains(&(base * scale / 100)), "no {} px for {scale} %", base * scale / 100);
        }
    }
    assert!(sizes.contains(&256), "Explorer's extra large icons");
    let large = image::load_from_memory(&frames.iter().find(|f| f.0 == 256).unwrap().1).unwrap().to_rgba8();
    let same = |name: &str, png: &[u8]| {
        let img = image::load_from_memory(png).unwrap().to_rgba8();
        let n = img.width();
        // the larger of the two is made as small as the other
        let n = n.min(256);
        let small = |i: &RgbaImage| imageops::resize(i, n, n, imageops::FilterType::Triangle);
        let far = difference(&small(&img), &small(&large));
        assert!(far < 8.0, "{name}: another drawing ({far:.1})");
    };
    for (n, png) in &frames {
        same(&format!("anyvector.ico, {n} px"), png);
    }
    let window = std::fs::read(root().join("crates/anyvector/assets/icon-256.png")).unwrap();
    assert!(window == frames.iter().find(|f| f.0 == 256).unwrap().1, "icon-256.png is the icon's largest picture");
    let mut linux = 0;
    for dir in std::fs::read_dir(root().join("packaging/linux/icons/hicolor")).unwrap() {
        let path = dir.unwrap().path().join("apps/io.github.toim22.AnyVector.png");
        let png = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        same(&path.display().to_string(), &png);
        let n = image::load_from_memory(&png).unwrap().width();
        // the very same file where Windows has the size too
        assert!(frames.iter().all(|f| f.0 != n || f.1 == png), "{}", path.display());
        linux += 1;
    }
    assert_eq!(linux, 9);
    // the measure does tell drawings apart: a mirrored icon is another one
    let mirrored = imageops::flip_horizontal(&large);
    assert!(difference(&mirrored, &large) > 16.0);
}

/// The taskbar puts the program's window on the button of its shortcut only when both have the same id, and lists the
/// files opened from Explorer there when their type has it too.
#[test]
fn the_setup_gives_the_programs_id() {
    let program = read("crates/anyvector/src/taskbar.rs");
    let id = program.split("pub const MODEL_ID: &str = \"").nth(1).expect("MODEL_ID in taskbar.rs").split('"').next().unwrap();
    let setup = read("installer/AnyVector.iss").trim_start_matches('\u{feff}').to_string();
    let define = setup.lines().find_map(|l| l.strip_prefix("#define AppModelId ")).expect("AppModelId in AnyVector.iss");
    assert_eq!(define.trim().trim_matches('"'), id);
    let section = |name: &str| {
        let text = setup.split(&format!("\n[{name}]\n")).nth(1).unwrap_or_else(|| panic!("[{name}]"));
        text.lines().take_while(|l| !l.starts_with('[')).filter(|l| !l.starts_with(';') && !l.is_empty()).map(str::to_string).collect::<Vec<_>>()
    };
    let shortcuts = section("Icons");
    assert!(shortcuts.len() >= 2);
    for l in &shortcuts {
        assert!(l.contains("Filename: \"{app}\\{#AppExe}\"") && l.contains("AppUserModelID: \"{#AppModelId}\""), "{l}");
        assert!(!l.contains("IconFilename"), "a shortcut shows the program's own icon: {l}");
    }
    let registry = section("Registry");
    let mut types = 0;
    for l in registry.iter().filter(|l| l.contains("Software\\Classes\\AnyVector.") && l.contains("\\shell\\open\\command\"")) {
        let kind = l.split("Software\\Classes\\").nth(1).unwrap().split('\\').next().unwrap();
        let tasks = l.split("Tasks:").nth(1).map(str::trim);
        let named = registry.iter().find(|r| r.contains(&format!("Subkey: \"Software\\Classes\\{kind}\"; ")) && r.contains("ValueName: \"AppUserModelID\"; ValueData: \"{#AppModelId}\"")).unwrap_or_else(|| panic!("{kind} has no AppUserModelID"));
        assert_eq!(named.split("Tasks:").nth(1).map(str::trim), tasks, "{kind}");
        types += 1;
    }
    assert_eq!(types, 3, "drawings, older drawings and SVG");
}
