//! System Restore Point (`srclient.dll`), shutdown prevention, and sleep helpers.

use crate::win32::to_wide;
use std::ffi::c_void;
use windows_sys::Win32::Foundation::{FreeLibrary, GetLastError, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_SET_VALUE,
    REG_DWORD,
};
use windows_sys::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};

const BEGIN_SYSTEM_CHANGE: u32 = 100;
const END_SYSTEM_CHANGE: u32 = 101;
const APPLICATION_UNINSTALL: u32 = 1;
const CANCELLED_OPERATION: u32 = 13;

#[repr(C, packed(1))]
struct RestorePointInfoW {
    dw_event_type: u32,
    dw_restore_pt_type: u32,
    ll_sequence_number: i64,
    sz_description: [u16; 256],
}

#[repr(C, packed(1))]
struct StateMgrStatus {
    n_status: u32,
    ll_sequence_number: i64,
}

type SrSetRestorePointWFn =
    unsafe extern "system" fn(*const RestorePointInfoW, *mut StateMgrStatus) -> i32;

pub struct RestorePointGuard {
    module: HMODULE,
    func: SrSetRestorePointWFn,
    sequence_number: i64,
    ended: bool,
}

unsafe impl Send for RestorePointGuard {}

/// Mirrors `SysRestore.StartRestore` frequency override so consecutive uninstall tasks
/// can create restore points within 24 hours when running elevated.
fn set_restore_point_creation_frequency(minutes: u32) {
    let subkey = to_wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore");
    let val_name = to_wide("SystemRestorePointCreationFrequency");
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, subkey.as_ptr(), 0, KEY_SET_VALUE, &raw mut hkey) };
    if status == 0 && !hkey.is_null() {
        let bytes = minutes.to_le_bytes();
        unsafe {
            RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_DWORD,
                bytes.as_ptr(),
                bytes.len() as u32,
            );
            RegCloseKey(hkey);
        }
    }
}

impl RestorePointGuard {
    pub fn begin(description: &str) -> Result<Self, String> {
        set_restore_point_creation_frequency(3);

        let dll_w = to_wide("srclient.dll");
        let module = unsafe { LoadLibraryW(dll_w.as_ptr()) };
        if module.is_null() {
            return Err("Could not load srclient.dll".to_string());
        }
        let proc = unsafe { GetProcAddress(module, c"SRSetRestorePointW".as_ptr().cast()) };
        let Some(raw_fn) = proc else {
            unsafe { FreeLibrary(module) };
            return Err("SRSetRestorePointW export not found".to_string());
        };
        let func: SrSetRestorePointWFn = unsafe { std::mem::transmute(raw_fn) };

        let mut desc_buf = [0u16; 256];
        for (dst, src) in desc_buf.iter_mut().take(255).zip(description.encode_utf16()) {
            *dst = src;
        }
        let info = RestorePointInfoW {
            dw_event_type: BEGIN_SYSTEM_CHANGE,
            dw_restore_pt_type: APPLICATION_UNINSTALL,
            ll_sequence_number: 0,
            sz_description: desc_buf,
        };
        let mut status = StateMgrStatus {
            n_status: 0,
            ll_sequence_number: 0,
        };
        let ok = unsafe { func(&raw const info, &raw mut status) };
        let err = status.n_status;
        let win32_err = unsafe { GetLastError() };
        if ok == 0 {
            unsafe { FreeLibrary(module) };
            let code = if err != 0 { err } else { win32_err };
            let detail = match code {
                5 => format!("Access denied (status={code}) — Administrator privileges required"),
                1058 | 1062 | 1279 => format!(
                    "System Protection / Volume Shadow Copy is disabled (status={code})"
                ),
                _ => format!("SRSetRestorePointW begin failed (status={err}, win32={win32_err})"),
            };
            return Err(detail);
        }
        Ok(Self {
            module,
            func,
            sequence_number: status.ll_sequence_number,
            ended: false,
        })
    }

    pub fn commit(mut self) -> Result<(), String> {
        self.finish(END_SYSTEM_CHANGE)
    }

    pub fn cancel(mut self) -> Result<(), String> {
        self.finish(CANCELLED_OPERATION)
    }

    fn finish(&mut self, event_type: u32) -> Result<(), String> {
        if self.ended {
            return Ok(());
        }
        self.ended = true;
        let info = RestorePointInfoW {
            dw_event_type: event_type,
            dw_restore_pt_type: APPLICATION_UNINSTALL,
            ll_sequence_number: self.sequence_number,
            sz_description: [0u16; 256],
        };
        let mut status = StateMgrStatus {
            n_status: 0,
            ll_sequence_number: self.sequence_number,
        };
        let ok = unsafe { (self.func)(&raw const info, &raw mut status) };
        let err = status.n_status;
        if ok == 0 {
            return Err(format!("SRSetRestorePointW end failed (status={err})"));
        }
        Ok(())
    }
}

impl Drop for RestorePointGuard {
    fn drop(&mut self) {
        if !self.ended {
            let _ = self.finish(END_SYSTEM_CHANGE);
        }
        if !self.module.is_null() {
            unsafe {
                FreeLibrary(self.module);
            }
        }
    }
}

pub struct ShutdownPreventer {
    hwnd: *mut c_void,
}

unsafe impl Send for ShutdownPreventer {}

impl ShutdownPreventer {
    pub fn acquire(reason: &str) -> Self {
        unsafe {
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
        }
        // HWND of current console/foreground window if owned by this process is optional;
        // ShutdownBlockReasonCreate is skipped when no HWND is passed.
        let _ = reason;
        Self {
            hwnd: std::ptr::null_mut(),
        }
    }

    pub fn acquire_for_hwnd(hwnd: *mut c_void, reason: &str) -> Self {
        unsafe {
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
        }
        if !hwnd.is_null() {
            let reason_w = to_wide(reason);
            unsafe {
                ShutdownBlockReasonCreate(hwnd, reason_w.as_ptr());
            }
        }
        Self { hwnd }
    }
}

impl Drop for ShutdownPreventer {
    fn drop(&mut self) {
        unsafe {
            SetThreadExecutionState(ES_CONTINUOUS);
            if !self.hwnd.is_null() {
                ShutdownBlockReasonDestroy(self.hwnd);
            }
        }
    }
}

/// Suspends Windows (`SetSuspendState(FALSE, FALSE, FALSE)` from `PowrProf.dll`).
pub fn sleep_computer() -> Result<(), String> {
    let dll_w = to_wide("PowrProf.dll");
    let module = unsafe { LoadLibraryW(dll_w.as_ptr()) };
    if module.is_null() {
        return Err("Failed to load PowrProf.dll".to_string());
    }
    let proc = unsafe { GetProcAddress(module, c"SetSuspendState".as_ptr().cast()) };
    let res = if let Some(raw) = proc {
        type SetSuspendStateFn = unsafe extern "system" fn(u8, u8, u8) -> u8;
        let f: SetSuspendStateFn = unsafe { std::mem::transmute(raw) };
        let ok = unsafe { f(0, 0, 0) };
        if ok != 0 {
            Ok(())
        } else {
            Err("SetSuspendState returned FALSE".to_string())
        }
    } else {
        Err("SetSuspendState not found".to_string())
    };
    unsafe {
        FreeLibrary(module);
    }
    res
}
