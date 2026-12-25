//! AnyVector's picture and button in the Windows taskbar (#172). The window has the icon that Explorer shows for the
//! program, in the sizes Windows asks for at the display's scale. (eframe would shrink one 256 px picture, and only
//! once the window is the active one; until then Windows shrinks it, badly.)
//!
//! The taskbar puts a window on the button of a pinned shortcut, and shows one icon for both, when they have the same id.
//! So the program has an id of its own, and the setup gives it to its shortcuts (`installer/AnyVector.iss`).

use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, LoadImageW, SendMessageW, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXICON, SM_CXSMICON, WM_SETICON};

/// The id the taskbar knows the program by (its AppUserModelID). The setup's shortcuts and file types have the same.
pub const MODEL_ID: &str = "io.github.toim22.AnyVector";

/// Tells Windows the program's id. For `main`, before a window opens.
pub fn name_process() {
    // SAFETY: a plain call; Windows copies the text.
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(MODEL_ID)) };
}

/// The program's own icon in this size. `build.rs` puts it in the program as number 1.
fn own_icon(size: i32) -> Option<HICON> {
    // SAFETY: plain calls; a program without an icon gives an error.
    unsafe {
        let program = GetModuleHandleW(None).ok()?;
        LoadImageW(Some(program.into()), PCWSTR(1 as *const u16), IMAGE_ICON, size, size, LR_DEFAULTCOLOR).ok().map(|h| HICON(h.0))
    }
}

/// Whether the program has its icon inside (only a debug build can be without, see `build.rs`).
pub fn has_own_icon() -> bool {
    own_icon(16).map(|i| unsafe { DestroyIcon(i) }).is_some()
}

/// Gives the window the program's icon. Called every frame; the window is only told at the start and when it comes to a
/// display with another scale. 0 is no window (tests).
pub fn sync_icons(window: isize) {
    static SCALE: AtomicU32 = AtomicU32::new(0);
    let window = HWND(window as *mut core::ffi::c_void);
    // SAFETY: a plain call; 0 for a window that is not there.
    let dpi = unsafe { GetDpiForWindow(window) };
    if dpi == 0 || SCALE.swap(dpi, Ordering::Relaxed) == dpi {
        return;
    }
    for (kind, icon) in icons(dpi).into_iter().flatten() {
        // SAFETY: `window` is the app's own window, whose icons all come from here.
        unsafe {
            let old = SendMessageW(window, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(icon.0 as isize)));
            if old.0 != 0 {
                let _ = DestroyIcon(HICON(old.0 as *mut core::ffi::c_void));
            }
        }
    }
}

/// A window's icons on a display with this many dots per inch: the large one is the taskbar's, the small one the title
/// bar's.
fn icons(dpi: u32) -> Option<[(u32, HICON); 2]> {
    // SAFETY: a plain call.
    let icon = |kind, metric| Some((kind, own_icon(unsafe { GetSystemMetricsForDpi(metric, dpi) })?));
    Some([icon(ICON_BIG, SM_CXICON)?, icon(ICON_SMALL, SM_CXSMICON)?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS};
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::GetCurrentProcessExplicitAppUserModelID;
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};

    /// The drawings in `anyvector.ico`, by size.
    fn frames() -> std::collections::BTreeMap<u32, image::RgbaImage> {
        let ico = include_bytes!("../assets/anyvector.ico");
        let number = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
        (0..ico[4] as usize)
            .map(|i| {
                let (len, at) = (number(6 + 16 * i + 8), number(6 + 16 * i + 12));
                let img = image::load_from_memory(&ico[at..at + len]).unwrap().to_rgba8();
                (img.width(), img)
            })
            .collect()
    }

    /// What Windows draws for an icon.
    fn picture(icon: HICON) -> image::RgbaImage {
        unsafe {
            let mut info = ICONINFO::default();
            GetIconInfo(icon, &mut info).unwrap();
            let size = info.xHotspot * 2;
            let mut bits = vec![0u8; (size * size * 4) as usize];
            let mut head = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: size as i32, biHeight: -(size as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let dc = GetDC(None);
            assert_eq!(GetDIBits(dc, info.hbmColor, 0, size, Some(bits.as_mut_ptr().cast()), &mut head, DIB_RGB_COLORS), size as i32);
            ReleaseDC(None, dc);
            let _ = DeleteObject(info.hbmColor.into());
            let _ = DeleteObject(info.hbmMask.into());
            bits.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
            image::RgbaImage::from_raw(size, size, bits).unwrap()
        }
    }

    #[track_caller]
    fn assert_same(shown: &image::RgbaImage, drawn: &image::RgbaImage) {
        assert_eq!(shown.dimensions(), drawn.dimensions());
        // the color of a clear pixel doesn't matter
        let differ = shown.pixels().zip(drawn.pixels()).filter(|(a, b)| a != b && (a[3] != 0 || b[3] != 0)).count();
        assert_eq!(differ, 0, "{} px: pixels differ", shown.width());
    }

    /// Explorer takes its picture from the program's resources: every drawing of the icon file is there. A debug build that
    /// couldn't embed the icon only warns, and fails here.
    #[test]
    fn every_drawing_of_the_icon_is_in_the_program() {
        assert!(has_own_icon());
        for (size, drawn) in frames() {
            assert_same(&picture(own_icon(size as i32).unwrap()), &drawn);
        }
    }

    /// The window's icons are the drawings made for the sizes that Windows asks for, not a shrunken large one, on
    /// displays of every scale.
    #[test]
    fn the_window_has_the_programs_icon() {
        let frames = frames();
        for scale in [100, 125, 150, 175, 200, 225, 250, 300] {
            let [(big, taskbar), (small, title)] = icons(96 * scale / 100).unwrap();
            assert_eq!((big, small), (ICON_BIG, ICON_SMALL));
            for (icon, size) in [(taskbar, 32 * scale / 100), (title, 16 * scale / 100)] {
                assert_same(&picture(icon), frames.get(&size).unwrap_or_else(|| panic!("no drawing of {size} px, for {scale} %")));
            }
        }
        // and eframe leaves them alone: it has no picture to shrink
        assert!(crate::native_options(true).viewport.icon.is_some_and(|i| i.is_empty()));
    }

    #[test]
    fn the_process_has_the_id() {
        name_process();
        unsafe {
            let id = GetCurrentProcessExplicitAppUserModelID().unwrap();
            assert_eq!(id.to_string().unwrap(), MODEL_ID);
            CoTaskMemFree(Some(id.0.cast()));
        }
        assert!(MODEL_ID.len() <= 128 && !MODEL_ID.contains(' '), "what Windows takes");
    }
}
