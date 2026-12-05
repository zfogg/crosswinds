use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicUsize, Ordering},
};

use bevy::prelude::*;
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::VK_SNAPSHOT,
        WindowsAndMessaging::{
            CallNextHookEx, GetForegroundWindow, GetWindowThreadProcessId, HC_ACTION, HHOOK,
            KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, LLKHF_UP, SetWindowsHookExW, UnhookWindowsHookEx,
            WH_KEYBOARD_LL,
        },
    },
};

static REQUESTS: AtomicUsize = AtomicUsize::new(0);

struct PrintScreenHook(HHOOK);

impl Drop for PrintScreenHook {
    fn drop(&mut self) {
        // SAFETY: This handle is the installed hook, owned by the app's main thread.
        unsafe { UnhookWindowsHookEx(self.0) };
    }
}

pub(super) fn install(app: &mut App) {
    // SAFETY: The callback has the Windows hook ABI and lives in the executable.
    let hook =
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), GetModuleHandleW(null()), 0) };
    if hook.is_null() {
        warn!(
            "Could not register Crosswinds PrintScreen: {}",
            std::io::Error::last_os_error()
        );
    } else {
        app.insert_non_send(PrintScreenHook(hook));
    }
}

pub(super) fn take_requests() -> usize {
    REQUESTS.swap(0, Ordering::Relaxed)
}

unsafe extern "system" fn on_key(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: For HC_ACTION, Windows passes a valid KBDLLHOOKSTRUCT during this callback.
        let key = unsafe { &*(data as *const KBDLLHOOKSTRUCT) };
        if key.vkCode == u32::from(VK_SNAPSHOT) && key.flags & LLKHF_ALTDOWN == 0 {
            let mut process = 0;
            // SAFETY: The output pointer is valid. A missing foreground window leaves process zero.
            unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
            if process == std::process::id() {
                // Windows can report PrintScreen as release-only. Consume both edges
                // and queue once on release to keep the OS from writing to the clipboard too.
                if key.flags & LLKHF_UP != 0 {
                    REQUESTS.fetch_add(1, Ordering::Relaxed);
                }
                return 1;
            }
        }
    }
    // SAFETY: Pass unhandled notifications through the original hook chain.
    unsafe { CallNextHookEx(null_mut(), code, message, data) }
}
