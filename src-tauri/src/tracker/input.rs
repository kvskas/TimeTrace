use std::time::Instant;

#[cfg(windows)]
use windows::Win32::System::SystemInformation::GetTickCount;
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
#[cfg(windows)]
use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};

#[derive(Debug, Clone, Copy)]
pub struct InputActivity {
    pub kb_mouse_idle_secs: u64,
    pub gamepad_idle_secs: Option<u64>,
}

impl InputActivity {
    pub fn effective_idle_secs(self) -> u64 {
        match self.gamepad_idle_secs {
            Some(gp) => self.kb_mouse_idle_secs.min(gp),
            None => self.kb_mouse_idle_secs,
        }
    }

    pub fn is_gamepad_only_active(self) -> bool {
        matches!(self.gamepad_idle_secs, Some(gp) if gp <= 15) && self.kb_mouse_idle_secs >= 3
    }
}

pub struct InputMonitor {
    last_gamepad_packets: [u32; 4],
    gamepad_seen: [bool; 4],
    last_gamepad_activity: Option<Instant>,
}

impl InputMonitor {
    pub fn new() -> Self {
        Self {
            last_gamepad_packets: [0; 4],
            gamepad_seen: [false; 4],
            last_gamepad_activity: None,
        }
    }

    /// Returns separated keyboard/mouse and XInput gamepad idle durations.
    pub fn activity(&mut self) -> InputActivity {
        let kb_mouse_idle_secs = get_kb_mouse_idle_seconds();
        let gamepad_idle_secs = self.poll_gamepad_idle_seconds();
        InputActivity {
            kb_mouse_idle_secs,
            gamepad_idle_secs,
        }
    }

    /// Returns seconds elapsed since the most recent keyboard, mouse, or XInput gamepad activity.
    #[allow(dead_code)]
    pub fn idle_seconds(&mut self) -> u64 {
        self.activity().effective_idle_secs()
    }

    #[cfg(windows)]
    fn poll_gamepad_idle_seconds(&mut self) -> Option<u64> {
        let mut any_changed = false;
        for idx in 0..4u32 {
            let mut state = XINPUT_STATE::default();
            let res = unsafe { XInputGetState(idx, &mut state) };
            let i = idx as usize;
            if res == 0 {
                // ERROR_SUCCESS
                if self.gamepad_seen[i] && state.dwPacketNumber != self.last_gamepad_packets[i] {
                    any_changed = true;
                }
                self.last_gamepad_packets[i] = state.dwPacketNumber;
                self.gamepad_seen[i] = true;
            } else {
                self.last_gamepad_packets[i] = 0;
                self.gamepad_seen[i] = false;
            }
        }
        if any_changed {
            self.last_gamepad_activity = Some(Instant::now());
        }
        self.last_gamepad_activity.map(|t| t.elapsed().as_secs())
    }

    #[cfg(not(windows))]
    fn poll_gamepad_idle_seconds(&mut self) -> Option<u64> {
        None
    }
}

#[cfg(windows)]
fn get_kb_mouse_idle_seconds() -> u64 {
    unsafe {
        let mut lii = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if GetLastInputInfo(&mut lii).as_bool() {
            let now_tick = GetTickCount();
            let elapsed_ms = now_tick.wrapping_sub(lii.dwTime);
            (elapsed_ms / 1000) as u64
        } else {
            0
        }
    }
}

#[cfg(not(windows))]
fn get_kb_mouse_idle_seconds() -> u64 {
    0
}
