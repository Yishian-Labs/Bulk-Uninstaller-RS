//! Thread-local Win32 `WH_GETMESSAGE` hook enabling `Ctrl + Mouse Wheel` horizontal
//! scrolling inside the WinUI 3 application table (`NavSection::Applications`).

use crate::state::Message;
use std::cell::{Cell, RefCell};
use windows_reactor::LocalSender;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, HHOOK, MSG, PM_REMOVE, WH_GETMESSAGE, WM_MOUSEWHEEL,
    WM_NULL,
};

const MK_CONTROL_FLAG: usize = 0x0008;

thread_local! {
    static HOOK_HANDLE: Cell<HHOOK> = const { Cell::new(std::ptr::null_mut()) };
    static UI_SENDER: RefCell<Option<LocalSender<Message>>> = const { RefCell::new(None) };
    static TABLE_POINTER_OVER: Cell<bool> = const { Cell::new(false) };
    static HHOOK_INSTALLED: Cell<bool> = const { Cell::new(false) };
}

pub fn set_table_pointer_over(over: bool) {
    TABLE_POINTER_OVER.with(|c| c.set(over));
}

pub fn install_ctrl_wheel_hook(sender: LocalSender<Message>) {
    UI_SENDER.with(|slot| *slot.borrow_mut() = Some(sender));
    let already = HHOOK_INSTALLED.with(|c| {
        if c.get() {
            true
        } else {
            c.set(true);
            false
        }
    });
    if already {
        return;
    }

    let tid = unsafe { GetCurrentThreadId() };
    let hhook = unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(get_message_hook_proc), std::ptr::null_mut(), tid) };
    HOOK_HANDLE.with(|h| h.set(hhook));
}

unsafe extern "system" fn get_message_hook_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let hhook = HOOK_HANDLE.with(|h| h.get());
    if code >= 0 && (wparam as u32) == PM_REMOVE && !lparam.eq(&0) {
        let msg = unsafe { &mut *(lparam as *mut MSG) };
        if msg.message == WM_MOUSEWHEEL
            && (msg.wParam & MK_CONTROL_FLAG) != 0
            && TABLE_POINTER_OVER.with(|c| c.get())
        {
            let delta = ((msg.wParam >> 16) as u16 as i16) as f64;
            if delta.abs() > f64::EPSILON {
                let consumed = UI_SENDER.with(|slot| {
                    slot.borrow()
                        .as_ref()
                        .is_some_and(|tx| tx.send(Message::HorizontalWheelScroll(delta)))
                });
                if consumed {
                    // Prevent inner vertical ScrollView / XAML zoom from simultaneously consuming Ctrl+Wheel
                    msg.message = WM_NULL;
                }
            }
        }
    }
    unsafe { CallNextHookEx(hhook, code, wparam, lparam) }
}
