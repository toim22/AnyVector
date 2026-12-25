#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! AnyVector — vector graphics editor for Windows.

mod about;
mod ai;
mod ai_provider;
mod app;
mod blendpath;
mod bugreport;
mod canvas;
#[cfg(target_os = "linux")]
mod carried;
mod cmdbar;
mod color_profiles;
mod comfyui;
mod commands;
mod contour;
mod customize;
mod dialogs;
mod dockers;
mod docview;
mod bitmaps;
mod exec;
mod file_copy;
mod fontlist;
mod fountain;
mod fx;
mod fxdata;
mod guides;
mod help;
mod i18n;
mod icons;
mod lengths;
mod locations;
mod measures;
mod menus;
mod opening;
mod outside;
mod overflow;
mod palette;
mod picture;
mod platform;
mod plotter;
mod pointer;
mod powerclip;
mod printing;
mod propbar;
mod renderer;
mod save_dialog;
mod scripting;
#[cfg(windows)]
mod session_end;
#[cfg(any(target_os = "linux", test))]
mod screen_pick;
mod settings;
mod shortcuts;
mod spell;
mod splash;
mod statusbar;
mod sysinfo;
mod tabs;
#[cfg(windows)]
mod taskbar;
mod templates;
mod theme;
mod toolbar;
mod toolbox;
mod tools;
mod trace;
mod updater;
mod ui;
// the interface's fonts off Windows (its tests run everywhere)
#[cfg(any(test, not(windows)))]
mod ui_fonts;
mod welcome;
mod widgets;
mod workspaces;

pub const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");
/// The logo (the airship alone), drawn from `assets/brand/anyvector-logo.svg` by `cargo run -p xtask -- brand`.
pub const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");

/// The application id of the window: its Wayland app_id and X11 WM_CLASS. On Linux the desktop
/// file must be named after it (`io.github.toim22.AnyVector.desktop`, or say so with
/// `StartupWMClass`): that is how GNOME and KDE find the window's icon and name and group it
/// with its launcher. Wayland has no window icon of its own, only the desktop file's.
#[cfg(target_os = "linux")]
pub const APP_ID: &str = "io.github.toim22.AnyVector";
#[cfg(not(target_os = "linux"))]
pub const APP_ID: &str = "AnyVector";

fn window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(ICON_PNG).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(egui::IconData { rgba: img.into_raw(), width: w, height: h })
}

/// The start window. `transparent` is [`splash::transparent`]'s answer.
fn native_options(transparent: bool) -> eframe::NativeOptions {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(vector_core::APP_NAME)
        .with_app_id(APP_ID)
        // the window starts as an undecorated splash and becomes the main window once loaded
        .with_inner_size(splash::SPLASH_SIZE)
        .with_decorations(false)
        .with_resizable(false)
        .with_transparent(transparent)
        .with_min_inner_size(splash::MIN_WINDOW_SIZE);
    // on Windows the window gets the program's own icon in the sizes it needs (`taskbar.rs`), so none comes from here
    #[cfg(windows)]
    let icon = if taskbar::has_own_icon() { Some(egui::IconData::default()) } else { window_icon() };
    #[cfg(not(windows))]
    let icon = window_icon();
    if let Some(icon) = icon {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    eframe::NativeOptions {
        viewport,
        centered: true,
        renderer: eframe::Renderer::Wgpu,
        persist_window: false,
        ..Default::default()
    }
}

/// Opens the window the first way that works on this computer (see `renderer.rs`).
fn main() -> eframe::Result<()> {
    #[cfg(target_os = "linux")]
    carried::open_libraries();
    #[cfg(windows)]
    taskbar::name_process();
    let settings = settings::Settings::load();
    let ways = renderer::ways(std::env::var(renderer::ENV).ok().as_deref(), settings.hardware_accel);
    renderer::run_first(&ways, run).unwrap_or_else(|failed| {
        i18n::init(&settings.language);
        renderer::say_no_window(&failed);
        std::process::exit(1)
    })
}

/// Opens the window drawn in this `way` and runs AnyVector until it closes. `failed` says why the ways before it didn't
/// work; `started` is set once the renderer works and the app is being created.
fn run(way: renderer::Way, failed: &[String], started: std::sync::Arc<std::sync::atomic::AtomicBool>) -> eframe::Result<()> {
    let opengl = way == renderer::Way::OpenGl;
    #[cfg(target_os = "linux")]
    if opengl && !failed.is_empty() {
        eprintln!("AnyVector: wgpu can't draw the window ({}); starting again with OpenGL", failed.join("; "));
        let err = renderer::restart_with_opengl();
        eprintln!("AnyVector: can't start again ({err}); trying OpenGL in this process");
    }
    #[cfg(not(target_os = "linux"))]
    let _ = failed;
    let mut options = native_options(splash::transparent(opengl));
    way.set_up(&mut options);
    eframe::run_native(
        vector_core::APP_NAME,
        options,
        Box::new(move |cc| {
            started.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(Box::new(app::AnyVectorApp::new(cc)))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_id_names_the_desktop_file_on_linux() {
        if cfg!(target_os = "linux") {
            assert_eq!(APP_ID, "io.github.toim22.AnyVector");
        } else {
            assert_eq!(APP_ID, "AnyVector");
        }
        // a valid desktop file id (and D-Bus name): dot-separated elements of ASCII letters,
        // digits, `_` and `-`, none empty or starting with a digit
        let parts: Vec<&str> = APP_ID.split('.').collect();
        assert!(parts.len() >= 3 || !cfg!(target_os = "linux"), "{APP_ID}");
        for p in parts {
            assert!(!p.is_empty() && !p.starts_with(|c: char| c.is_ascii_digit()), "{APP_ID}");
            assert!(p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'), "{APP_ID}");
        }
    }

    #[test]
    fn window_opens_as_the_splash() {
        let o = native_options(true);
        assert_eq!(o.viewport.app_id.as_deref(), Some(APP_ID));
        assert_eq!(o.viewport.title.as_deref(), Some(vector_core::APP_NAME));
        assert_eq!(o.viewport.inner_size, Some(egui::vec2(620.0, 380.0)));
        assert_eq!(o.viewport.min_inner_size, Some(egui::vec2(480.0, 320.0)));
        assert_eq!((o.viewport.decorations, o.viewport.resizable, o.viewport.transparent), (Some(false), Some(false), Some(true)));
        assert_eq!(native_options(false).viewport.transparent, Some(false));
        // Windows and Wayland have a see-through start window, X11 and OpenGL on Windows an opaque one
        #[cfg(not(target_os = "linux"))]
        assert!(splash::transparent(false) && !splash::transparent(true));
        #[cfg(target_os = "linux")]
        assert_eq!([splash::transparent(false), splash::transparent(true)], [platform::on_wayland(); 2]);
        assert!(o.viewport.icon.is_some(), "the window icon (X11 and Windows)");
        // wgpu unless the way to draw the window says OpenGL (see `renderer.rs`)
        assert_eq!(o.renderer, eframe::Renderer::Wgpu);
    }
}

#[cfg(test)]
mod visual_tests;
