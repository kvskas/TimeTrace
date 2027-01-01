use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;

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

pub struct Win32EventHandle {
    #[cfg(windows)]
    hwnd: Arc<AtomicIsize>,
    join: Option<JoinHandle<()>>,
}

impl Win32EventHandle {
    pub fn shutdown(&mut self) {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
            let raw = self.hwnd.load(Ordering::Acquire);
            if raw != 0 {
                unsafe {
                    let _ = PostMessageW(HWND(raw as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
        if let Some(h) = self.join.take() {
            let _ = h.join();
        }
    }
}

#[cfg(windows)]
pub fn spawn_win32_event_thread(tx: Sender<WinEvent>) -> Win32EventHandle {
    let _ = EVENT_TX.set(tx);
    let hwnd_slot = Arc::new(AtomicIsize::new(0));
    let hwnd_for_thread = Arc::clone(&hwnd_slot);
    let join = std::thread::Builder::new()
        .name("timetrace-win32-hooks".to_string())
        .spawn(move || {
            run_message_loop(hwnd_for_thread);
        })
        .expect("Failed to spawn Win32 event thread");
    Win32EventHandle {
        hwnd: hwnd_slot,
        join: Some(join),
    }
}

#[cfg(not(windows))]
pub fn spawn_win32_event_thread(_tx: Sender<WinEvent>) -> Win32EventHandle {
    Win32EventHandle { join: None }
}

#[cfg(windows)]
fn run_message_loop(hwnd_slot: Arc<AtomicIsize>) {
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
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        PostQuitMessage, RegisterClassW, TranslateMessage, DEVICE_NOTIFY_WINDOW_HANDLE,
        EVENT_SYSTEM_FOREGROUND, MSG, PBT_APMSUSPEND, PBT_APMRESUMEAUTOMATIC,
        PBT_POWERSETTINGCHANGE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CLOSE,
        WM_DESTROY, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_EX_NOACTIVATE,
        WS_OVERLAPPED, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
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

        if msg == WM_CLOSE {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        if msg == WM_DESTROY {
            PostQuitMessage(0);
            return LRESULT(0);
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
            hwnd_slot.store(hwnd.0 as isize, Ordering::Release);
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

        hwnd_slot.store(0, Ordering::Release);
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
