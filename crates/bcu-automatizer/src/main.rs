//! Native UI Automation 3 (`IUIAutomation`) NSIS uninstaller automatizer.
//! 1:1 port of BCUninstaller's `UninstallerAutomatizer` (`Nsis [/K] <Command>` and `/d` daemon).

use bcu_core::metadata::extract_command_executable;
use bcu_core::win32::{from_wide_nul, to_wide};
use std::collections::HashSet;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
    IUIAutomationSelectionItemPattern, TreeScope_Descendants, UIA_ButtonControlTypeId,
    UIA_CONTROLTYPE_ID, UIA_InvokePatternId, UIA_RadioButtonControlTypeId,
    UIA_SelectionItemPatternId,
};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, ReadFile, PIPE_ACCESS_INBOUND};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetSystemMetrics, GetWindowThreadProcessId, IsWindowVisible, SendMessageW,
    SetWindowPos, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
};

const BM_CLICK: u32 = 0x00F5;
const PIPE_NAME: &str = r"\\.\pipe\UninstallAutomatizerDaemon";
const SYNCHRONIZE: u32 = 0x0010_0000;

const GOOD_BUTTON_IDS: &[&str] = &["1", "6"];
const BAD_BUTTON_IDS: &[&str] = &["7"];
const CANCEL_BUTTON_IDS: &[&str] = &["2"];
const CONTROL_BOX_IDS: &[&str] = &["Minimize", "Maximize", "Close"];
const GOOD_RADIO_IDS: &[&str] = &["1204"]; // NSIS "I want to manually reboot later"
const BAD_RADIO_IDS: &[&str] = &["1203"]; // NSIS "Reboot now"

const GOOD_BUTTON_NAMES: &[&str] = &[
    "accept", "accepteer", "accepter", "acceptera", "accetta", "aceitar", "aceptar", "akceptuj",
    "akzeptieren", "alkalmaz", "aplicar", "applica", "appliquer", "apply", "avinstallera",
    "bestätigen", "bezárás", "borrar", "cancella", "cerrar", "chiudi", "chấp nhận", "clean",
    "close", "có", "da", "de-installeer", "delete", "desinstalar", "dezinstaluj", "disinstalla",
    "désinstaller", "dọn dẹp", "elfogad", "eliminar", "eltávolítás", "enlever", "entfernen",
    "evet", "excluir", "fechar", "fermer", "gỡ bỏ", "gỡ cài đặt", "igen", "izbriši", "ja",
    "kaldır", "kaldırma", "limpar", "limpiar", "löschen", "nettoyer", "odinstaluj", "odstrani",
    "ok", "onayla", "opschonen", "oui", "potwierdź", "počisti", "pulisci", "radera", "remove",
    "remover", "rensa", "rimuovi", "schliessen", "sil", "sim", "sluiten", "sprejmi", "stäng",
    "supprimer", "säubern", "sì", "sí", "ta bort", "tak", "tamam", "temizle", "tillämpa",
    "tisztítás", "toepassen", "törlés", "uninstall", "uporabi", "usuń", "uygula", "verwijderen",
    "vredu", "wyczyść", "xóa", "yes", "zaakceptuj", "zamknij", "zapri", "zatwierdź",
    "áp dụng", "đóng", "đồng ý", "απεγκατάσταση", "αποδοχή", "αφαίρεση", "διαγραφή", "εντάξει",
    "καθαρισμός", "κλείσιμο", "ναι", "видалити", "вилучити", "да", "деинсталлировать", "закрити",
    "закрыть", "застосувати", "ок", "очистити", "очистить", "прийняти", "применить", "принять",
    "так", "удалить", "アンインストール", "关闭", "删除", "刪除", "卸载", "套用", "应用", "接受",
    "是", "清理", "确定", "確定", "移除", "關閉", "닫기", "동의", "삭제", "예", "적용", "정리",
    "제거", "지우기", "확인", "next >", "next", "siguiente", "siguiente >",
];

const BAD_BUTTON_NAMES: &[&str] = &[
    "ablehnen", "afwijzen", "avböj", "decline", "décliner", "elutasítás", "hayır", "không",
    "ne", "nee", "nein", "nej", "nem", "nie", "no", "non", "não", "odmawiam", "odmów",
    "rechazar", "recusar", "reddet", "rifiuta", "từ chối", "zavrni", "απόρριψη", "όχι",
    "відхилити", "нет", "ні", "отклонить", "否", "拒否", "拒絕", "拒绝", "거절", "아니오",
];

const CANCEL_BUTTON_NAMES: &[&str] = &[
    "abandonner", "abbandona", "abbruch", "abort", "abortar", "afbreken", "annuler", "annuleren",
    "annulla", "anuluj", "arrière", "avbryt", "back", "< back", "cancel", "cancelar", "geri",
    "huỷ", "huỷ bỏ", "indietro", "i̇ptal", "megszakítás", "mégse", "nazaj", "prekini",
    "prekliči", "quay lại", "retroceder", "terug", "tillbaka", "vazgeç", "vissza", "voltar",
    "wiederrufen", "wróć", "wstecz", "zurück", "ångra", "άκυρο", "διακοπή", "πίσω", "выход",
    "назад", "отмена", "перервати", "скасувати", "キャンセル", "中断", "中斷", "取消", "返回",
    "뒤로", "중단", "취소",
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("Usage: bcu-automatizer (/d | Nsis [/K] <UninstallerCommand>)");
        std::process::exit(87);
    }

    if args.len() == 1 && args[0].eq_ignore_ascii_case("/d") {
        run_daemon();
        return;
    }

    let kind = &args[0];
    if !kind.eq_ignore_ascii_case("nsis") {
        eprintln!("Unsupported uninstaller type for UI automation: {kind}");
        std::process::exit(87);
    }

    let mut idx = 1usize;
    let mut kill_on_fail = false;
    if args.get(idx).is_some_and(|a| a.eq_ignore_ascii_case("/k")) {
        kill_on_fail = true;
        idx += 1;
    }

    if idx >= args.len() {
        eprintln!("Missing uninstaller command");
        std::process::exit(87);
    }

    let cmd_raw = args[idx..].join(" ");
    let Some((exe, _)) = extract_command_executable(&cmd_raw) else {
        eprintln!("Could not extract executable from command: {cmd_raw}");
        std::process::exit(87);
    };
    if !exe.is_file() {
        eprintln!("Uninstaller executable does not exist: {}", exe.display());
        std::process::exit(2);
    }

    match run_nsis_command(&cmd_raw, kill_on_fail) {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("bcu-automatizer failed: {err}");
            std::process::exit(1);
        }
    }
}

fn run_daemon() {
    let pipe_w = to_wide(PIPE_NAME);
    loop {
        let pipe = unsafe {
            CreateNamedPipeW(
                pipe_w.as_ptr(),
                PIPE_ACCESS_INBOUND,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                4,
                0,
                4096,
                0,
                std::ptr::null(),
            )
        };
        if pipe == INVALID_HANDLE_VALUE || pipe.is_null() {
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        let connected = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) };
        if connected != 0 {
            let mut buf = [0u8; 256];
            let mut read = 0u32;
            let ok = unsafe {
                ReadFile(
                    pipe,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &raw mut read,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 && read > 0 {
                let text = String::from_utf8_lossy(&buf[..read as usize]);
                for line in text.lines() {
                    if let Ok(pid) = line.trim().parse::<u32>() {
                        if pid > 4 {
                            std::thread::spawn(move || {
                                let _ = automatize_pid(pid, true, true);
                            });
                        }
                    }
                }
            }
            unsafe {
                FlushFileBuffers(pipe);
                DisconnectNamedPipe(pipe);
            }
        }
        unsafe {
            CloseHandle(pipe);
        }
    }
}

fn snapshot_processes() -> Vec<(u32, u32, String)> {
    let mut out = Vec::new();
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE || snap.is_null() {
        return out;
    }
    let mut pe: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    if unsafe { Process32FirstW(snap, &raw mut pe) } != 0 {
        loop {
            out.push((
                pe.th32ProcessID,
                pe.th32ParentProcessID,
                from_wide_nul(&pe.szExeFile),
            ));
            if unsafe { Process32NextW(snap, &raw mut pe) } == 0 {
                break;
            }
        }
    }
    unsafe {
        CloseHandle(snap);
    }
    out
}

fn is_nsis_extracted_name(name: &str) -> bool {
    let stem = name
        .strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
        .unwrap_or(name);
    stem.len() == 3 && stem.ends_with("u_")
}

fn run_nsis_command(cmd_raw: &str, kill_on_fail: bool) -> Result<i32, String> {
    let pre_snap: HashSet<u32> = snapshot_processes().into_iter().map(|(p, _, _)| p).collect();

    let mut child = Command::new("cmd.exe")
        .args(["/C", cmd_raw])
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed spawning NSIS uninstaller: {e}"))?;

    let launcher_pid = child.id();
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut target_pid: Option<u32> = None;

    while Instant::now() < deadline {
        let procs = snapshot_processes();
        if let Some((pid, _, _)) = procs
            .iter()
            .find(|(pid, ppid, _)| *ppid == launcher_pid && *pid != launcher_pid)
        {
            target_pid = Some(*pid);
            break;
        }
        if let Some((pid, _, _)) = procs
            .iter()
            .find(|(pid, _, name)| !pre_snap.contains(pid) && is_nsis_extracted_name(name))
        {
            target_pid = Some(*pid);
            break;
        }
        if let Ok(Some(status)) = child.try_wait() {
            let procs2 = snapshot_processes();
            if let Some((pid, _, _)) = procs2.iter().find(|(pid, ppid, name)| {
                *ppid == launcher_pid || (!pre_snap.contains(pid) && is_nsis_extracted_name(name))
            }) {
                target_pid = Some(*pid);
                break;
            }
            return Ok(status.code().unwrap_or(0));
        }
        std::thread::sleep(Duration::from_millis(120));
    }

    let pid = target_pid.unwrap_or(launcher_pid);
    automatize_pid(pid, kill_on_fail, true)?;
    if let Ok(Some(status)) = child.try_wait() {
        Ok(status.code().unwrap_or(0))
    } else {
        let _ = child.wait();
        Ok(0)
    }
}

fn is_pid_alive(pid: u32) -> bool {
    let h = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
    if h.is_null() {
        return false;
    }
    let wait = unsafe { WaitForSingleObject(h, 0) };
    unsafe {
        CloseHandle(h);
    }
    wait != 0
}

fn kill_pid(pid: u32) {
    let h = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if !h.is_null() {
        unsafe {
            TerminateProcess(h, 1);
            CloseHandle(h);
        }
    }
}

unsafe extern "system" fn collect_hwnd_cb(
    hwnd: windows_sys::Win32::Foundation::HWND,
    lparam: isize,
) -> i32 {
    unsafe {
        let state = &mut *(lparam as *mut (u32, Vec<windows_sys::Win32::Foundation::HWND>));
        if IsWindowVisible(hwnd) != 0 {
            let mut wpid = 0u32;
            GetWindowThreadProcessId(hwnd, &raw mut wpid);
            if wpid == state.0 {
                state.1.push(hwnd);
            }
        }
    }
    1
}

fn find_visible_windows_for_pid(pid: u32) -> Vec<windows_sys::Win32::Foundation::HWND> {
    let mut state = (pid, Vec::new());
    unsafe {
        EnumWindows(Some(collect_hwnd_cb), (&raw mut state) as isize);
    }
    state.1
}

fn hide_window_offscreen(hwnd: windows_sys::Win32::Foundation::HWND) {
    unsafe {
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        if sw > 1 && sh > 1 {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                sw - 1,
                sh - 1,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

fn automatize_pid(pid: u32, kill_on_fail: bool, hide_windows: bool) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let res = run_uia_loop(pid, hide_windows);
    unsafe {
        CoUninitialize();
    }
    if res.is_err() && kill_on_fail && is_pid_alive(pid) {
        kill_pid(pid);
    }
    res
}

fn run_uia_loop(pid: u32, hide_windows: bool) -> Result<(), String> {
    let automation: IUIAutomation = unsafe {
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("CoCreateInstance(CUIAutomation) failed: {e}"))?
    };

    let start = Instant::now();
    let max_total = Duration::from_secs(180);

    while is_pid_alive(pid) {
        if start.elapsed() > max_total {
            return Err("Automation timeout waiting for NSIS uninstaller".to_string());
        }
        let hwnds = find_visible_windows_for_pid(pid);
        if hwnds.is_empty() {
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        for raw_hwnd in hwnds {
            if hide_windows {
                hide_window_offscreen(raw_hwnd);
            }
            let hwnd = HWND(raw_hwnd);
            if let Ok(elem) = unsafe { automation.ElementFromHandle(hwnd) } {
                let _ = try_handle_window(&automation, &elem);
            }
        }
        std::thread::sleep(Duration::from_millis(220));
    }
    Ok(())
}

#[derive(Clone)]
struct UiControl {
    elem: IUIAutomationElement,
    ctrl_type: UIA_CONTROLTYPE_ID,
    id: String,
    name: String,
    enabled: bool,
    hwnd: isize,
}

fn collect_all_controls(
    automation: &IUIAutomation,
    window: &IUIAutomationElement,
) -> Vec<UiControl> {
    let mut out = Vec::new();
    let Ok(cond) = (unsafe { automation.CreateTrueCondition() }) else {
        return out;
    };
    let Ok(arr) = (unsafe { window.FindAll(TreeScope_Descendants, &cond) }) else {
        return out;
    };
    let count = unsafe { arr.Length().unwrap_or(0) };
    for i in 0..count {
        if let Ok(elem) = unsafe { arr.GetElement(i) } {
            let Ok(ctrl_type) = (unsafe { elem.CurrentControlType() }) else {
                continue;
            };
            if ctrl_type != UIA_ButtonControlTypeId && ctrl_type != UIA_RadioButtonControlTypeId {
                continue;
            }
            let id = unsafe {
                elem.CurrentAutomationId()
                    .map(|b| b.to_string())
                    .unwrap_or_default()
            };
            let name = unsafe { elem.CurrentName().map(|b| b.to_string()).unwrap_or_default() };
            let enabled = unsafe {
                elem.CurrentIsEnabled()
                    .map(|b| b.as_bool())
                    .unwrap_or(false)
            };
            let hwnd = unsafe {
                elem.CurrentNativeWindowHandle()
                    .map(|h| h.0 as isize)
                    .unwrap_or(0)
            };
            out.push(UiControl {
                elem,
                ctrl_type,
                id,
                name,
                enabled,
                hwnd,
            });
        }
    }
    out
}

fn normalize_btn_text(s: &str) -> String {
    s.replace('&', "").trim().to_ascii_lowercase()
}

fn process_radio_buttons(controls: &[UiControl]) {
    let radios: Vec<&UiControl> = controls
        .iter()
        .filter(|c| c.ctrl_type == UIA_RadioButtonControlTypeId)
        .collect();
    if radios.is_empty() {
        return;
    }
    for r in &radios {
        if r.enabled && GOOD_RADIO_IDS.iter().any(|g| r.id.eq_ignore_ascii_case(g)) {
            if let Ok(pat) = unsafe {
                r.elem
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )
            } {
                let _ = unsafe { pat.Select() };
            }
        }
    }
    let bad_checked = radios.iter().any(|r| {
        if !r.enabled || !BAD_RADIO_IDS.iter().any(|b| r.id.eq_ignore_ascii_case(b)) {
            return false;
        }
        unsafe {
            r.elem
                .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                )
                .ok()
                .and_then(|p| p.CurrentIsSelected().ok())
                .is_some_and(|b| b.as_bool())
        }
    });
    if bad_checked {
        for r in &radios {
            if r.enabled && !BAD_RADIO_IDS.iter().any(|b| r.id.eq_ignore_ascii_case(b)) {
                if let Ok(pat) = unsafe {
                    r.elem
                        .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                            UIA_SelectionItemPatternId,
                        )
                } {
                    let _ = unsafe { pat.Select() };
                    break;
                }
            }
        }
    }
}

fn try_handle_window(automation: &IUIAutomation, window: &IUIAutomationElement) -> bool {
    let controls = collect_all_controls(automation, window);
    let all_buttons: Vec<&UiControl> = controls
        .iter()
        .filter(|c| c.ctrl_type == UIA_ButtonControlTypeId)
        .collect();
    if all_buttons.is_empty() {
        return false;
    }

    let enabled_buttons: Vec<&UiControl> = all_buttons
        .iter()
        .copied()
        .filter(|b| b.enabled && !CONTROL_BOX_IDS.iter().any(|c| b.id == *c))
        .collect();
    if enabled_buttons.is_empty() {
        return false;
    }

    let is_name_in = |b: &UiControl, list: &[&str]| -> bool {
        let norm = normalize_btn_text(&b.name);
        list.iter().any(|&x| norm == x)
    };
    let is_id_in = |b: &UiControl, list: &[&str]| -> bool {
        list.iter().any(|&x| b.id.eq_ignore_ascii_case(x))
    };

    let mut non_cancel: Vec<&UiControl> = enabled_buttons
        .iter()
        .copied()
        .filter(|b| {
            let cancel_by_name = is_name_in(b, CANCEL_BUTTON_NAMES);
            let cancel_by_id = is_id_in(b, CANCEL_BUTTON_IDS)
                && !is_name_in(b, GOOD_BUTTON_NAMES)
                && !is_name_in(b, BAD_BUTTON_NAMES);
            !(cancel_by_name || cancel_by_id)
        })
        .collect();
    let cancel_count = enabled_buttons.len() - non_cancel.len();

    if non_cancel.len() > 1 {
        let filtered: Vec<&UiControl> = non_cancel
            .iter()
            .copied()
            .filter(|b| !is_id_in(b, BAD_BUTTON_IDS) && !is_name_in(b, BAD_BUTTON_NAMES))
            .collect();
        if !filtered.is_empty() {
            non_cancel = filtered;
        }
    }

    let target = non_cancel
        .iter()
        .copied()
        .find(|b| is_name_in(b, GOOD_BUTTON_NAMES))
        .or_else(|| {
            non_cancel
                .iter()
                .copied()
                .find(|b| is_id_in(b, GOOD_BUTTON_IDS))
        })
        .or_else(|| {
            if non_cancel.len() == 1 && cancel_count > 0 && all_buttons.iter().all(|b| b.enabled) {
                non_cancel.first().copied()
            } else {
                None
            }
        });

    let Some(btn) = target else {
        return false;
    };

    process_radio_buttons(&controls);

    if let Ok(inv) =
        unsafe { btn.elem.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) }
    {
        if unsafe { inv.Invoke() }.is_ok() {
            return true;
        }
    }
    if btn.hwnd != 0 {
        unsafe {
            SendMessageW(
                btn.hwnd as windows_sys::Win32::Foundation::HWND,
                BM_CLICK,
                0,
                0,
            );
        }
        return true;
    }
    false
}
