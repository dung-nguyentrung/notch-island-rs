use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::HotkeyPreset;

/// Global flag set by the macOS Carbon HotKey handler when the user presses the Clipboard shortcut.
static CLIPBOARD_HOTKEY_TRIGGERED: AtomicBool = AtomicBool::new(false);

pub fn take_clipboard_hotkey_triggered() -> bool {
    CLIPBOARD_HOTKEY_TRIGGERED.swap(false, Ordering::AcqRel)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventHotKeyID {
    signature: u32,
    id: u32,
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        in_target: *mut c_void,
        in_handler: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32,
        in_num_types: u32,
        in_list: *const EventTypeSpec,
        in_user_data: *mut c_void,
        out_ref: *mut *mut c_void,
    ) -> i32;
    fn RegisterEventHotKey(
        in_hot_key_code: u32,
        in_hot_key_modifiers: u32,
        in_hot_key_id: EventHotKeyID,
        in_target: *mut c_void,
        in_options: u32,
        out_ref: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(in_hot_key: *mut c_void) -> i32;
}

const K_EVENT_CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const K_EVENT_HOT_KEY_PRESSED: u32 = 6;
const K_VK_ANSI_V: u32 = 9;
const CMD_KEY: u32 = 1 << 8;
const SHIFT_KEY: u32 = 1 << 9;
const OPTION_KEY: u32 = 1 << 11;
const CONTROL_KEY: u32 = 1 << 12;

extern "C" fn hotkey_callback(
    _next_handler: *mut c_void,
    _the_event: *mut c_void,
    _user_data: *mut c_void,
) -> i32 {
    CLIPBOARD_HOTKEY_TRIGGERED.store(true, Ordering::Release);
    0
}

pub struct GlobalHotkeyManager {
    handler_installed: bool,
    current_ref: *mut c_void,
}

impl GlobalHotkeyManager {
    pub fn new() -> Self {
        Self {
            handler_installed: false,
            current_ref: std::ptr::null_mut(),
        }
    }

    pub fn apply(&mut self, preset: HotkeyPreset) {
        unsafe {
            if !self.current_ref.is_null() {
                let _ = UnregisterEventHotKey(self.current_ref);
                self.current_ref = std::ptr::null_mut();
            }

            let modifiers = match preset {
                HotkeyPreset::OptCmdV => OPTION_KEY | CMD_KEY,
                HotkeyPreset::CtrlOptV => CONTROL_KEY | OPTION_KEY,
                HotkeyPreset::ShiftCmdV => SHIFT_KEY | CMD_KEY,
                HotkeyPreset::Disabled => return,
            };

            let target = GetApplicationEventTarget();
            if target.is_null() {
                return;
            }

            if !self.handler_installed {
                let spec = EventTypeSpec {
                    event_class: K_EVENT_CLASS_KEYBOARD,
                    event_kind: K_EVENT_HOT_KEY_PRESSED,
                };
                let mut handler_ref: *mut c_void = std::ptr::null_mut();
                if InstallEventHandler(
                    target,
                    hotkey_callback,
                    1,
                    &spec,
                    std::ptr::null_mut(),
                    &mut handler_ref,
                ) == 0
                {
                    self.handler_installed = true;
                }
            }

            let hk_id = EventHotKeyID {
                signature: u32::from_be_bytes(*b"RDIC"),
                id: 1,
            };
            let mut hk_ref: *mut c_void = std::ptr::null_mut();
            if RegisterEventHotKey(K_VK_ANSI_V, modifiers, hk_id, target, 0, &mut hk_ref) == 0 {
                self.current_ref = hk_ref;
            }
        }
    }
}
