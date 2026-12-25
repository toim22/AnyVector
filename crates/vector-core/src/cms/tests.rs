use super::*;

fn settings(rgb: &str, cmyk: &str, gray: &str) -> ColorSettings {
    ColorSettings { rgb_profile: rgb.into(), cmyk_profile: cmyk.into(), gray_profile: gray.into(), ..ColorSettings::default() }
}

fn close(a: Color, b: [u8; 3], tol: u8) -> bool {
    a.r.abs_diff(b[0]) <= tol && a.g.abs_diff(b[1]) <= tol && a.b.abs_diff(b[2]) <= tol
}

/// sRGB (0..255) to Adobe RGB (1998) the long way: linearize, sRGB→XYZ (D65), XYZ→Adobe RGB,
/// gamma 563/256.
fn srgb_to_adobe(c: [u8; 3]) -> [u8; 3] {
    let lin = c.map(|v| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    let x = 0.4124564 * lin[0] + 0.3575761 * lin[1] + 0.1804375 * lin[2];
    let y = 0.2126729 * lin[0] + 0.7151522 * lin[1] + 0.0721750 * lin[2];
    let z = 0.0193339 * lin[0] + 0.1191920 * lin[1] + 0.9503041 * lin[2];
    let r = 2.0413690 * x - 0.5649464 * y - 0.3446944 * z;
    let g = -0.9692660 * x + 1.8760108 * y + 0.0415560 * z;
    let b = 0.0134474 * x - 0.1183897 * y + 1.0154096 * z;
    [r, g, b].map(|v| (v.clamp(0.0, 1.0).powf(256.0 / 563.0) * 255.0).round() as u8)
}

#[test]
fn color_management_off_uses_the_numbers() {
    let e = Engine::new(&ColorSettings::default(), &CmsOptions { engine: ColorEngine::None, ..CmsOptions::default() });
    assert_eq!(e.cmyk_to_rgb([100.0, 0.0, 0.0, 0.0]), Color::rgb(0, 255, 255));
    assert_eq!(e.cmyk_to_display([0.0, 100.0, 100.0, 0.0]), Color::rgb(255, 0, 0));
    assert_eq!(e.cmyk_to_display([0.0, 0.0, 0.0, 50.0]), Color::rgb(128, 128, 128));
    assert_eq!(e.rgb_to_cmyk(Color::rgb(255, 0, 0)), [0.0, 100.0, 100.0, 0.0]);
    assert_eq!(e.gray_to_rgb(128.0), Color::rgb(128, 128, 128));
}

#[test]
fn srgb_documents_show_rgb_as_it_is() {
    let e = Engine::new(&ColorSettings::default(), &CmsOptions::default());
    assert!(!e.rgb_needs_display_conversion());
    let c = Color::rgba(12, 200, 99, 40);
    assert_eq!(e.rgb_to_display(c), c);
}

#[test]
fn adobe_rgb_matches_the_matrix_math() {
    without_installed_profiles(|| {
        let s = settings("Adobe RGB (1998)", DEFAULT_SAMPLED, "Dot Gain 20%");
        let e = Engine::new(&s, &CmsOptions { engine: ColorEngine::Builtin, ..CmsOptions::default() });
        assert!(e.rgb_needs_display_conversion());
        for c in [[0u8, 255, 0], [255, 0, 0], [30, 120, 200], [128, 128, 128]] {
            let want = srgb_to_adobe(c);
            let got = e.display_to_rgb(Color::rgb(c[0], c[1], c[2]));
            assert!(close(got, want, 2), "sRGB {c:?} -> Adobe RGB {got:?}, expected {want:?}");
            // and back to the screen
            let back = e.rgb_to_display(got);
            assert!(close(back, c, 3), "{c:?} -> {got:?} -> {back:?}");
        }
        // the well-known value: sRGB green is about (144, 255, 60) in Adobe RGB
        assert!(close(e.display_to_rgb(Color::rgb(0, 255, 0)), [144, 255, 60], 3));
    })
}

/// A CMYK profile CorelDRAW samples (tests run without the installed profile files).
const DEFAULT_SAMPLED: &str = "U.S. Web Coated (SWOP) v2";

#[test]
fn cmyk_without_a_profile_file_looks_as_in_coreldraw() {
    without_installed_profiles(|| {
        let s = settings("sRGB IEC61966-2.1", DEFAULT_SAMPLED, "Dot Gain 20%");
        let e = Engine::new(&s, &CmsOptions::default());
        assert_eq!(e.sources()[1], ProfileSource::Sampled);
        let g = grid::profile_grid(DEFAULT_SAMPLED).unwrap();
        for ink in [[0.0, 100.0, 100.0, 0.0], [100.0, 0.0, 0.0, 0.0], [20.0, 40.0, 60.0, 10.0]] {
            let want = grid::sample(g, ink.map(|v| v / 100.0)).map(|v| v.round() as u8);
            assert!(close(e.cmyk_to_display(ink), want, 1));
            assert!(close(e.cmyk_to_rgb(ink), want, 1));
        }
        // RGB to CMYK and back keeps the look
        for ink in [[0.1, 0.8, 0.9, 0.1], [0.8, 0.4, 0.1, 0.0], [0.1, 0.15, 0.6, 0.0], [0.5, 0.45, 0.45, 0.2]] {
            let c = grid::sample(g, ink).map(|v| v.round() as u8);
            let c = Color::rgb(c[0], c[1], c[2]);
            let ink = e.rgb_to_cmyk(c);
            let back = e.cmyk_to_display(ink);
            assert!(close(back, [c.r, c.g, c.b], 6), "{c:?} -> {ink:?} -> {back:?}");
        }
        // an unknown profile name falls back to the default SWOP look
        let e = Engine::new(&settings("sRGB IEC61966-2.1", "No Such Press", "Dot Gain 20%"), &CmsOptions::default());
        assert_eq!(e.sources()[1], ProfileSource::Substituted);
        assert!(close(e.cmyk_to_display([0.0, 100.0, 100.0, 0.0]), [237, 50, 55], 1));
    })
}

#[test]
fn swop_icc_profile_when_installed() {
    // U.S. Web Coated (SWOP) v2 is installed with CorelDRAW and Adobe software; skip elsewhere
    let s = ColorSettings::default();
    let e = Engine::new(&s, &CmsOptions::default());
    let ProfileSource::File(path) = &e.sources()[1] else {
        eprintln!("U.S. Web Coated (SWOP) v2 is not installed: skipped");
        return;
    };
    eprintln!("SWOP profile: {}", path.display());
    // the ICC profile converts the inks as CorelDRAW 2026 does (its RGB values, sampled)
    let seen: [([f64; 4], [u8; 3]); 8] = [
        ([0.0, 100.0, 100.0, 0.0], [237, 50, 55]),
        ([100.0, 0.0, 0.0, 0.0], [0, 175, 239]),
        ([0.0, 0.0, 0.0, 100.0], [55, 52, 53]),
        ([50.0, 50.0, 50.0, 50.0], [91, 84, 82]),
        ([6.0, 9.0, 68.0, 12.0], [216, 198, 108]),
        ([53.0, 8.0, 30.0, 11.0], [114, 173, 169]),
        ([39.0, 71.0, 87.0, 23.0], [140, 89, 65]),
        ([0.0, 0.0, 0.0, 0.0], [255, 255, 255]),
    ];
    for (ink, want) in seen {
        let got = e.cmyk_to_display(ink);
        assert!(close(got, want, 4), "{ink:?}: {got:?} against {want:?}");
    }
    // and shows them as CorelDRAW paints its swatches, black point compensated
    for (ink, want) in [([0.0, 0.0, 0.0, 100.0], [34, 31, 32]), ([0.0, 100.0, 100.0, 0.0], [237, 27, 35]), ([100.0, 100.0, 100.0, 100.0], [0, 0, 0]), ([0.0; 4], [255; 3])] {
        let got = e.cmyk_to_screen(ink);
        assert!(close(got, want, 4), "{ink:?}: {got:?} on screen against {want:?}");
    }
    // the CMYK of RGB red prints close to it
    let ink = e.rgb_to_cmyk(Color::rgb(237, 50, 55));
    assert!(ink[1] > 85.0 && ink[2] > 80.0 && ink[0] < 15.0, "{ink:?}");
    assert!(e.cmyk_icc().is_some_and(|b| &b[36..40] == b"acsp" && &b[16..20] == b"CMYK"));
}

/// The swatches of the default palette as CorelDRAW 2026 paints them (its Palette Editor, read off
/// a screen capture), in the order of the palette.
const COREL_SWATCHES: &str = "221f20 3f3f41 57585a 6c6d70 808184 929497 a6a9ab bbbdbf d0d2d4 e5e6e7 fefefe 2e3092 \
    00adef 00a550 fff100 ed1b23 ec008b a54686 f5811e f7abad 7f6b64 c7c4e2 9a95c8 6b8bc7 \
    756fb3 817da8 475e88 4f4b69 647b98 0094d9 8dd7f7 a4c2d1 849ca9 647883 42515a 486e6d \
    3a8476 628f8e 4da391 53a175 53c5cf 45a5ae a8c0b1 cbe7d3 9ad2ad 869b8f 889975 acbc71 \
    abbe91 a5ce37 d1e287 58574a 81806e a9a790 aaa575 d6cb6f fff584 fff8ad fffbd5 a78b6a \
    cd8b5d d1ab66 f58244 f9a649 f9a86f ffca01 fdd09e 806950 a15641 ca6c38 f48365 f8a98f \
    fcd2c1 a47275 c96d6a c96e81 ed1450 f48480 f05a71 cc8e91 7e566a a1577b f6adcc cb8fab \
    a58e9b ceb1bf a66897 c656a0 c67db4 a686aa c7a0ca 66516a 866b8a 9e76b4 a2228e 874486 \
    7c51a1 6b4d7a 684287 000000";

#[test]
fn the_default_palette_shows_as_in_coreldraw() {
    // #181: the first swatch looked dark gray, (55, 52, 53), and even all four inks were not black
    without_installed_profiles(|| {
        with_settings(&settings("sRGB IEC61966-2.1", DEFAULT_SAMPLED, "Dot Gain 20%"), || {
            let pal = crate::color::Palette::default_palette();
            let want: Vec<Color> = COREL_SWATCHES.split_whitespace().map(|h| Color::from_hex(&format!("#{h}")).unwrap()).collect();
            assert_eq!(want.len(), pal.colors.len());
            let _screen = on_screen();
            for (nc, w) in pal.colors.iter().zip(&want) {
                let got = display(nc.color);
                assert!(close(got, [w.r, w.g, w.b], 3), "{}: {got:?} against {w:?}", nc.name);
            }
            // black first, then the grays from dark to light
            let light: Vec<f64> = pal.colors[..11].iter().map(|c| display(c.color).luminance()).collect();
            assert!(light[0] < 36.0 && light[10] > 254.5, "{light:?}");
            assert!(light.windows(2).all(|p| p[1] > p[0] + 10.0), "{light:?}");
        });
    })
}

#[test]
fn only_the_screen_compensates_the_black_point() {
    without_installed_profiles(|| {
        let s = settings("sRGB IEC61966-2.1", DEFAULT_SAMPLED, "Dot Gain 20%");
        with_settings(&s, || {
            // the color itself and what is exported keep the RGB CorelDRAW converts to
            let black = Color::from_cmyk(0.0, 0.0, 0.0, 100.0);
            assert_eq!([black.r, black.g, black.b], [55, 52, 53]);
            assert!(close(display(black), [55, 52, 53], 0));
            assert!(!is_on_screen());
            {
                let _screen = on_screen();
                assert!(is_on_screen());
                assert!(close(display(black), [34, 31, 32], 2), "{:?}", display(black));
                {
                    let _again = on_screen();
                }
                // (ended by the outer one only)
                assert!(is_on_screen());
                assert_eq!(display(black.with_alpha(40)).a, 40);
                // RGB is shown as it is
                assert_eq!(display(Color::rgb(55, 52, 53)), Color::rgb(55, 52, 53));
            }
            assert!(!is_on_screen());
            assert!(close(display(black), [55, 52, 53], 0));
        });
        // by the numbers with color management off, and the ink on its paper with the absolute intent
        let off = Engine::new(&s, &CmsOptions { engine: ColorEngine::None, ..CmsOptions::default() });
        assert_eq!(off.cmyk_to_screen([0.0, 0.0, 0.0, 100.0]), Color::BLACK);
        let absolute = Engine::new(&ColorSettings { intent: RenderingIntent::AbsoluteColorimetric, ..s }, &CmsOptions::default());
        assert!(close(absolute.cmyk_to_screen([0.0, 0.0, 0.0, 100.0]), [55, 52, 53], 0));
    })
}

#[test]
fn the_black_of_other_press_profiles_on_screen() {
    // what K100 is known to look like with these profiles and black point compensation
    without_installed_profiles(|| {
        for (profile, want) in [("Coated FOGRA39 (ISO 12647-2:2004)", [29, 29, 27]), ("Coated FOGRA27 (ISO 12647-2:2004)", [26, 23, 27]), ("Japan Color 2001 Coated", [35, 24, 21]), ("No Such Press", [35, 31, 32])] {
            let e = Engine::new(&settings("sRGB IEC61966-2.1", profile, "Dot Gain 20%"), &CmsOptions::default());
            let k = e.cmyk_to_screen([0.0, 0.0, 0.0, 100.0]);
            assert!(close(k, want, 3), "{profile}: {k:?} against {want:?}");
        }
        for name in grid::profile_names() {
            let e = Engine::new(&settings("sRGB IEC61966-2.1", &name, "Dot Gain 20%"), &CmsOptions::default());
            assert_eq!(e.cmyk_to_screen([0.0; 4]), Color::WHITE, "{name}");
            let all = e.cmyk_to_screen([100.0; 4]);
            assert!(all.luminance() < 6.0, "{name}: all four inks show {all:?}");
        }
    })
}

#[test]
fn installed_press_profiles_show_a_black_too() {
    // whatever CMYK profiles this computer has; their own tables give the black point
    for p in installed_profiles().iter().filter(|p| p.space == "CMYK") {
        let e = Engine::new(&settings("sRGB IEC61966-2.1", &p.description, "Dot Gain 20%"), &CmsOptions::default());
        if !matches!(e.sources()[1], ProfileSource::File(_)) {
            continue;
        }
        let (print, screen) = (e.cmyk_to_display([0.0, 0.0, 0.0, 100.0]), e.cmyk_to_screen([0.0, 0.0, 0.0, 100.0]));
        assert!(screen.luminance() <= print.luminance(), "{}: {print:?} {screen:?}", p.description);
        assert!(close(e.cmyk_to_screen([0.0; 4]), { let w = e.cmyk_to_display([0.0; 4]); [w.r, w.g, w.b] }, 1), "{}", p.description);
        // the inks its perceptual table prints black with are the darkest neutral: shown as black
        let ink = e.from_srgb(CMYK, [0.0; 3], RenderingIntent::Perceptual);
        let black = e.cmyk_to_screen([ink[0], ink[1], ink[2], ink[3]].map(|v| v * 100.0));
        assert!(black.luminance() < 14.0, "{}: {ink:?} shows {black:?}", p.description);
    }
}

#[test]
fn pure_black_and_grays() {
    without_installed_profiles(|| {
        let s = settings("sRGB IEC61966-2.1", DEFAULT_SAMPLED, "Dot Gain 20%");
        let keep = Engine::new(&s, &CmsOptions { preserve_pure_black: true, map_gray_to_black: true, ..CmsOptions::default() });
        assert_eq!(keep.rgb_to_cmyk(Color::BLACK), [0.0, 0.0, 0.0, 100.0]);
        let gray = keep.rgb_to_cmyk(Color::rgb(128, 128, 128));
        assert_eq!(&gray[..3], &[0.0, 0.0, 0.0]);
        assert!(gray[3] > 30.0 && gray[3] < 80.0, "{gray:?}");
        // the K alone looks like the gray
        assert!(close(keep.cmyk_to_display(gray), [128, 128, 128], 6));
        let rich = Engine::new(&s, &CmsOptions { preserve_pure_black: false, map_gray_to_black: false, ..CmsOptions::default() });
        let black = rich.rgb_to_cmyk(Color::BLACK);
        assert!(black[0] > 30.0 && black[3] > 50.0, "rich black {black:?}");
        assert!(rich.rgb_to_cmyk(Color::rgb(128, 128, 128))[0] > 5.0);
        assert_eq!(rich.rgb_to_cmyk(Color::WHITE), [0.0; 4]);
    })
}

#[test]
fn gray_profiles() {
    without_installed_profiles(|| {
        let e = Engine::new(&settings("sRGB IEC61966-2.1", DEFAULT_SAMPLED, "Dot Gain 20%"), &CmsOptions::default());
        assert_eq!(e.gray_to_rgb(255.0), Color::WHITE);
        let mid = e.gray_to_rgb(128.0);
        // 50% ink with 20% dot gain prints as 70%: L* 62
        assert!(mid.r.abs_diff(149) <= 2 && mid.r == mid.g && mid.g == mid.b, "{mid:?}");
        assert!((e.rgb_to_gray(mid) - 128.0).abs() < 1.5);
        for g in [0.0, 0.25, 0.5, 0.9] {
            assert!((dot_gain_from_l(0.2, dot_gain_to_l(0.2, g)) - g).abs() < 1e-6);
        }
        let gamma = Engine::new(&settings("sRGB IEC61966-2.1", DEFAULT_SAMPLED, "Gray Gamma 2.2"), &CmsOptions::default());
        let g = gamma.gray_to_rgb(128.0);
        assert!(g.r.abs_diff(128) <= 4, "{g:?}");
    })
}

#[test]
fn cmyk_colors_keep_their_inks() {
    without_installed_profiles(|| {
        with_settings(&settings("sRGB IEC61966-2.1", DEFAULT_SAMPLED, "Dot Gain 20%"), || {
            let c = Color::from_cmyk(0.0, 60.0, 100.0, 5.0);
            assert_eq!(c.cmyk, Some([0, 60, 100, 5]));
            assert_eq!(c.to_cmyk(), [0.0, 60.0, 100.0, 5.0]);
            // the RGB is what the profile shows
            let g = grid::profile_grid(DEFAULT_SAMPLED).unwrap();
            let want = grid::sample(g, [0.0, 0.6, 1.0, 0.05]).map(|v| v.round() as u8);
            assert!(close(c, want, 1));
            // alpha changes keep the inks; blends of two CMYK colors blend the inks
            assert_eq!(c.with_alpha(10).cmyk, c.cmyk);
            let mid = Color::lerp(c, Color::from_cmyk(100.0, 0.0, 0.0, 0.0), 0.5);
            assert_eq!(mid.cmyk, Some([50, 30, 50, 3]));
            assert_eq!(Color::lerp(c, Color::rgb(0, 0, 0), 0.5).cmyk, None);
        });
    })
}

#[test]
fn colors_save_and_load_with_their_inks() {
    let c = Color::rgb(10, 20, 30).with_cmyk([1.0, 2.0, 3.0, 4.0]);
    let j = serde_json::to_string(&c).unwrap();
    assert_eq!(serde_json::from_str::<Color>(&j).unwrap(), c);
    // RGB colors are written as before, and old files load
    assert_eq!(serde_json::to_string(&Color::rgb(1, 2, 3)).unwrap(), r#"{"r":1,"g":2,"b":3,"a":255}"#);
    assert_eq!(serde_json::from_str::<Color>(r#"{"r":1,"g":2,"b":3,"a":255}"#).unwrap(), Color::rgb(1, 2, 3));
}

#[test]
fn display_without_an_active_engine_is_the_stored_rgb() {
    without_installed_profiles(|| {
        let c = Color::rgb(1, 2, 3).with_cmyk([0.0, 0.0, 0.0, 100.0]);
        if !SHOWING.load(Ordering::Relaxed) {
            assert_eq!(display(c), c);
        }
        // an export thread shows through its document's settings
        let off = with_settings(&settings("sRGB IEC61966-2.1", DEFAULT_SAMPLED, "Dot Gain 20%"), || display(c));
        assert!(close(off, [55, 52, 53], 30), "{off:?}");
    })
}

#[test]
fn soft_proof_flags_colors_the_press_cannot_print() {
    without_installed_profiles(|| {
        let e = Engine::new(&ColorSettings::default(), &CmsOptions::default());
        let lut = e.proof(DEFAULT_SAMPLED, RenderingIntent::RelativeColorimetric);
        let (green, d) = lut.apply([0.0, 255.0, 0.0]);
        assert!(d > 5.0, "pure green is out of gamut ({d})");
        assert!(green[1] < 250.0 || green[0] > 5.0, "{green:?}");
        let (gray, d) = lut.apply([150.0, 150.0, 150.0]);
        assert!(d < 4.0, "gray prints ({d})");
        assert!(gray.iter().all(|v| (v - 150.0).abs() < 8.0), "{gray:?}");
        // color management off: no change
        let off = Engine::new(&ColorSettings::default(), &CmsOptions { engine: ColorEngine::None, ..CmsOptions::default() });
        assert_eq!(off.proof(DEFAULT_SAMPLED, RenderingIntent::Perceptual).apply([0.0, 255.0, 0.0]), ([0.0, 255.0, 0.0], 0.0));
    })
}

#[test]
fn converting_cmyk_between_profiles_keeps_the_look() {
    without_installed_profiles(|| {
        let a = Engine::new(&settings("sRGB IEC61966-2.1", DEFAULT_SAMPLED, "Dot Gain 20%"), &CmsOptions::default());
        let b = Engine::new(&settings("sRGB IEC61966-2.1", "Japan Color 2001 Coated", "Dot Gain 20%"), &CmsOptions::default());
        let ink = [10.0, 70.0, 40.0, 5.0];
        let moved = a.cmyk_to_other(ink, &b);
        assert_ne!(moved, ink);
        assert!(close(b.cmyk_to_display(moved), { let d = a.cmyk_to_display(ink); [d.r, d.g, d.b] }, 8));
        assert_eq!(a.cmyk_to_other(ink, &a), ink);
    })
}

#[test]
fn registered_output_conditions() {
    assert_eq!(output_condition("U.S. Web Coated (SWOP) v2").map(|c| c.0), Some("CGATS TR 001"));
    assert_eq!(output_condition("Coated FOGRA39 (ISO 12647-2:2004)").map(|c| c.0), Some("FOGRA39"));
    assert_eq!(output_condition("My Press"), None);
}

#[test]
fn linux_profile_folders_come_user_first_and_once() {
    if cfg!(target_os = "macos") {
        return;
    }
    let p = PathBuf::from;
    let home = Path::new("/home/ana");
    let dirs = |data_home: Option<&str>, data_dirs: Option<&[&str]>| {
        let list = data_dirs.map(|d| std::env::join_paths(d).unwrap());
        unix_profile_dirs(Some(home), data_home.map(std::ffi::OsStr::new), list.as_deref())
    };
    // nothing set: the XDG defaults
    assert_eq!(dirs(None, None), [p("/home/ana/.local/share/icc"), p("/home/ana/.color/icc"), p("/usr/local/share/color/icc"), p("/usr/share/color/icc"), p("/var/lib/colord/icc")]);
    // the folders of the variables, in their order, each once; a relative path does not count
    assert_eq!(
        dirs(Some("/data/ana"), Some(&["/usr/share/ubuntu", "relative/share", "/usr/share", "/usr/local/share/"])),
        [p("/data/ana/icc"), p("/home/ana/.color/icc"), p("/usr/share/ubuntu/color/icc"), p("/usr/share/color/icc"), p("/usr/local/share/color/icc"), p("/var/lib/colord/icc")]
    );
    // an empty or relative XDG_DATA_HOME means the default one
    assert_eq!(dirs(Some(""), Some(&[]))[0], p("/home/ana/.local/share/icc"));
    assert_eq!(dirs(Some("data"), None)[0], p("/home/ana/.local/share/icc"));
    // without a home folder: the system's folders
    assert_eq!(unix_profile_dirs(None, None, None), [p("/usr/local/share/color/icc"), p("/usr/share/color/icc"), p("/var/lib/colord/icc")]);
}

#[test]
fn profile_files_are_found_in_subfolders_off_windows() {
    let dir = std::env::temp_dir().join(format!("anyvector-icc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("colord/a/b/c")).unwrap();
    for f in ["b.icc", "a.ICM", "notes.txt", "colord/sRGB.icc", "colord/a/b/three.icc", "colord/a/b/c/four.icc"] {
        std::fs::write(dir.join(f), b"x").unwrap();
    }
    let mut found: Vec<String> = profile_files_in(&dir).iter().map(|f| f.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/")).collect();
    std::fs::remove_dir_all(&dir).unwrap();
    if cfg!(windows) {
        // the Windows color folder is flat: only its own files, as before
        found.sort();
        assert_eq!(found, ["a.ICM", "b.icc"]);
    } else {
        // Linux packages install into folders of their own (colord, ghostscript), up to three levels down
        assert_eq!(found, ["a.ICM", "b.icc", "colord/sRGB.icc", "colord/a/b/three.icc"]);
    }
}

#[test]
fn finds_the_profiles_linux_packages_install() {
    // colord-data puts sRGB.icc and its other profiles in color/icc/colord of /usr/share (or of
    // another XDG data folder); the test needs it installed
    if cfg!(windows) {
        return;
    }
    let Some(colord) = profile_dirs().into_iter().map(|d| d.join("colord")).find(|d| d.join("sRGB.icc").is_file()) else { return };
    let all = installed_profiles();
    let found: Vec<&InstalledProfile> = all.iter().filter(|p| p.path.starts_with(&colord)).collect();
    assert!(found.iter().any(|p| p.space == "RGB" && p.description.contains("sRGB")), "sRGB not found in {}: {found:?}", colord.display());
    assert!(found.iter().any(|p| p.space == "CMYK"), "no CMYK profile found in {}", colord.display());
}

#[test]
fn profiles_stored_as_paths_of_another_system_are_found_by_file_name() {
    assert_eq!(stored_file_name(r"C:\Windows\System32\spool\drivers\color\sRGB Color Space Profile.icm"), "sRGB Color Space Profile.icm");
    assert_eq!(stored_file_name("/usr/share/color/icc/colord/sRGB.icc"), "sRGB.icc");
    assert_eq!(stored_file_name("sRGB.icc"), "sRGB.icc");
    // whatever profile this computer has, named by a path it never had
    let all = installed_profiles();
    let Some(p) = all.first() else { return };
    let file = p.path.file_name().unwrap().to_string_lossy().to_string();
    for stored in [format!(r"Z:\Nowhere\color\{file}"), format!("/nowhere/icc/{}", file.to_uppercase())] {
        let found = find_profile(&stored).unwrap_or_else(|| panic!("{stored} not found"));
        assert!(found.file_name().unwrap().to_string_lossy().eq_ignore_ascii_case(&file), "{stored} -> {}", found.display());
    }
}
