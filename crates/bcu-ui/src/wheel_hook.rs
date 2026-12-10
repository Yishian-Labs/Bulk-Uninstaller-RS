//! Per-thread `WH_GETMESSAGE` Win32 hook that translates `Shift + MouseWheel` and `Ctrl + MouseWheel`
//! over the application table into horizontal scroll events (`Message::HorizontalScrollWheel`).

use crate::state::Message;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_reactor::LocalSender;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, HC_ACTION, HHOOK, MSG, WH_GETMESSAGE, WM_MOUSEWHEEL, WM_NULL,
};

const MK_SHIFT_FLAG: usize = 0x0004;
const MK_CONTROL_FLAG: usize = 0x0008;
const PM_REMOVE_FLAG: usize = 0x0001;

pub static TABLE_HOVERED: AtomicBool = AtomicBool::new(false);

struct HookState {
    _hhook: HHOOK,
    sender: LocalSender<Message>,
}

thread_local! {
    static THREAD_HOOK: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

pub fn install_ctrl_wheel_hook(sender: LocalSender<Message>) {
    THREAD_HOOK.with(|slot| {
        let mut guard = slot.borrow_mut();
        if guard.is_some() {
            return;
        }
        let tid = unsafe { GetCurrentThreadId() };
        let hhook = unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(get_msg_proc), std::ptr::null_mut(), tid) };
        if !hhook.is_null() {
            *guard = Some(HookState {
                _hhook: hhook,
                sender,
            });
        }
    });
}

unsafe extern "system" fn get_msg_proc(code: i32, w_param: WPARAM, l_param: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && w_param == PM_REMOVE_FLAG && l_param != 0 {
        let msg = unsafe { &mut *(l_param as *mut MSG) };
        if msg.message == WM_MOUSEWHEEL
            && TABLE_HOVERED.load(Ordering::Relaxed)
            && (msg.wParam & (MK_CONTROL_FLAG | MK_SHIFT_FLAG)) != 0
        {
            let delta = ((msg.wParam >> 16) as u16) as i16;
            if delta != 0 {
                THREAD_HOOK.with(|slot| {
                    if let Some(state) = slot.borrow().as_ref() {
                        let _ = state.sender.send(Message::HorizontalScrollWheel(delta));
                    }
                });
                // Prevent WinUI from also zooming or vertically scrolling on this Ctrl+Wheel notch.
                msg.message = WM_NULL;
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, w_param, l_param) }
}
