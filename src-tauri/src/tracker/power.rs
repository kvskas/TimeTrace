use std::sync::mpsc::Sender;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy)]
pub enum WinEvent {
    ForegroundChanged,
    SessionLocked,
    SessionUnlocked,
    DisplayOff,
    DisplayOn,
    SystemSuspend,
    SystemResume,
}

static EVENT_TX: OnceLock<Sender<WinEvent>> = OnceLock::new();

#[cfg(windows)]
pub fn spawn_win32_event_thread(tx: Sender<WinEvent>) {
    let _ = EVENT_TX.set(tx);
    std::thread::Builder::new()
        .name("timetrace-win32-hooks".to_string())
        .spawn(|| {
            run_message_loop();
        })
        .expect("Failed to spawn Win32 event thread");
}

#[cfg(not(windows))]
pub fn spawn_win32_event_thread(_tx: Sender<WinEvent>) {}

#[cfg(windows)]
fn run_message_loop() {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{GUID, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Power::{
        RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
        POWERBROADCAST_SETTING,
    };
    const GUID_CONSOLE_DISPLAY_STATE: GUID = GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);
    use windows::Win32::System::RemoteDesktop::{
        WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
    };
    use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
        TranslateMessage, DEVICE_NOTIFY_WINDOW_HANDLE, EVENT_SYSTEM_FOREGROUND, MSG,
        PBT_APMSUSPEND, PBT_APMRESUMEAUTOMATIC, PBT_POWERSETTINGCHANGE, WINEVENT_OUTOFCONTEXT,
        WINEVENT_SKIPOWNPROCESS, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSW,
        WS_EX_NOACTIVATE, WS_OVERLAPPED, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
    };

    unsafe extern "system" fn win_event_proc(
        _hook: HWINEVENTHOOK,
        event: u32,
        _hwnd: HWND,
        _id_object: i32,
        _id_child: i32,
        _id_event_thread: u32,
        _dwms_event_time: u32,
    ) {
        if event == EVENT_SYSTEM_FOREGROUND {
            if let Some(tx) = EVENT_TX.get() {
                let _ = tx.send(WinEvent::ForegroundChanged);
            }
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_WTSSESSION_CHANGE {
            if let Some(tx) = EVENT_TX.get() {
                match wparam.0 as u32 {
                    WTS_SESSION_LOCK => {
                        let _ = tx.send(WinEvent::SessionLocked);
                    }
                    WTS_SESSION_UNLOCK => {
                        let _ = tx.send(WinEvent::SessionUnlocked);
                    }
                    _ => {}
                }
            }
            return LRESULT(0);
        }

        if msg == WM_POWERBROADCAST {
            if let Some(tx) = EVENT_TX.get() {
                match wparam.0 as u32 {
                    PBT_APMSUSPEND => {
                        let _ = tx.send(WinEvent::SystemSuspend);
                    }
                    PBT_APMRESUMEAUTOMATIC => {
                        let _ = tx.send(WinEvent::SystemResume);
                    }
                    PBT_POWERSETTINGCHANGE => {
                        if lparam.0 != 0 {
                            let setting = &*(lparam.0 as *const POWERBROADCAST_SETTING);
                            if setting.PowerSetting == GUID_CONSOLE_DISPLAY_STATE
                                && setting.DataLength >= 4
                            {
                                let state = *(setting.Data.as_ptr() as *const u32);
                                // 0 = Display Off, 1 = Display On, 2 = Dimmed
                                if state == 0 {
                                    let _ = tx.send(WinEvent::DisplayOff);
                                } else if state == 1 {
                                    let _ = tx.send(WinEvent::DisplayOn);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            return LRESULT(1);
        }

        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_name: Vec<u16> = OsStr::new("TimeTraceHiddenEventWindow")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(class_name.as_ptr()),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        )
        .unwrap_or_default();

        if !hwnd.0.is_null() {
            let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        }
        let power_handle = if !hwnd.0.is_null() {
            RegisterPowerSettingNotification(
                windows::Win32::Foundation::HANDLE(hwnd.0),
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            )
            .ok()
        } else {
            None
        };

        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !hook.is_invalid() {
            let _ = UnhookWinEvent(hook);
        }
        if let Some(ph) = power_handle {
            let _ = UnregisterPowerSettingNotification(ph);
        }
        if !hwnd.0.is_null() {
            let _ = WTSUnRegisterSessionNotification(hwnd);
        }
    }
}
