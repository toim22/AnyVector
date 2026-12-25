//! Signing out of Windows, or shutting it down. Windows asks every program first, and ends those that agree without
//! another word; winit agrees. With unsaved work AnyVector says no: then Windows shows what it waits for, to go on anyway
//! or to go back, and AnyVector asks about the changes as after a click on X.

use crate::app::AnyVectorApp;
use std::cell::{Cell, RefCell};
use windows::core::HSTRING;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows::Win32::UI::WindowsAndMessaging::{CallWindowProcW, GetWindowLongPtrW, PostMessageW, SetWindowLongPtrW, ENDSESSION_CLOSEAPP, GWLP_WNDPROC, WM_CLOSE, WM_QUERYENDSESSION, WNDPROC};

thread_local! {
    /// Why the session can't end now, in the user's language; None when nothing would be lost. It is kept ready because
    /// Windows wants the answer at once, and can ask in the middle of a frame.
    static REASON: RefCell<Option<HSTRING>> = const { RefCell::new(None) };
    /// The app's window (the tests have none), and the procedure that it had, which handles all else.
    static WINDOW: Cell<Option<HWND>> = const { Cell::new(None) };
    static NEXT: Cell<WNDPROC> = const { Cell::new(None) };
    /// Whether a frame is being made. In the middle of one Windows only asks while a dialog of its own is open, such as Open.
    static IN_FRAME: Cell<bool> = const { Cell::new(false) };
}

/// From now on the app's window (its handle) answers when Windows asks.
pub fn watch(window: isize) {
    let window = HWND(window as *mut core::ffi::c_void);
    WINDOW.set(Some(window));
    // SAFETY: the app's own window, in its thread; what is there is a window procedure.
    unsafe {
        NEXT.set(std::mem::transmute::<isize, WNDPROC>(GetWindowLongPtrW(window, GWLP_WNDPROC)));
        SetWindowLongPtrW(window, GWLP_WNDPROC, procedure as *const () as isize);
    }
}

pub fn begin_frame() {
    IN_FRAME.set(true);
}

/// Keeps the answer ready. Called at the end of a frame, and when something else may have changed.
pub fn prepare(app: &AnyVectorApp) {
    IN_FRAME.set(false);
    let mut unsaved: Vec<String> = app.docs.iter().filter(|d| d.history.is_modified()).map(|d| d.display_name().trim_end_matches('*').to_string()).collect();
    unsaved.extend(app.dialogs.script_editor.as_ref().filter(|s| s.dirty).map(|s| s.name()));
    let save = (!unsaved.is_empty()).then(|| format!("Save changes to {}?", unsaved.join(", ")));
    // (also a job that is being stopped: the knife is still to be lifted)
    let job = app.dialogs.cutter.sending.as_ref().filter(|(job, _)| !job.is_over()).map(|(job, _)| crate::dialogs::send_cutter::status(job));
    let texts: Vec<String> = save.into_iter().chain(job).map(|t| crate::i18n::t(&t)).collect();
    // (Windows takes no longer text)
    let text: Vec<u16> = texts.join(" ").encode_utf16().take(256).collect();
    let reason = (!text.is_empty()).then(|| HSTRING::from_wide(&text));
    if REASON.with_borrow(|r| *r == reason) {
        return;
    }
    // Windows has it before it asks: when another program says no first, it asks no more programs, but shows this too
    if let Some(window) = WINDOW.get() {
        // SAFETY: the app's own window, in its thread.
        let _ = unsafe {
            match &reason {
                Some(r) => ShutdownBlockReasonCreate(window, r),
                None => ShutdownBlockReasonDestroy(window),
            }
        };
    }
    REASON.set(reason);
}

/// Why the session can't end now, when this is Windows' question whether it can.
pub(crate) fn refusal(message: u32, lparam: LPARAM) -> Option<HSTRING> {
    // (the setup of a new version asks in the same way, but then it closes the window, and that asks about the changes)
    let ends = message == WM_QUERYENDSESSION && lparam.0 as u32 & ENDSESSION_CLOSEAPP == 0;
    ends.then(|| REASON.with_borrow(|r| r.clone())).flatten()
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if refusal(message, lparam).is_some() {
        // (behind a dialog the click would wait, and close AnyVector although the user has gone on with it)
        if !IN_FRAME.get() {
            let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        return LRESULT(0);
    }
    CallWindowProcW(NEXT.get(), window, message, wparam, lparam)
}
