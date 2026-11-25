use std::time::Instant;

#[cfg(windows)]
use windows::Win32::System::SystemInformation::GetTickCount;
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
#[cfg(windows)]
use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};

pub struct InputMonitor {
    last_gamepad_packets: [u32; 4],
    last_gamepad_activity: Option<Instant>,
}

impl InputMonitor {
    pub fn new() -> Self {
        Self {
            last_gamepad_packets: [0; 4],
            last_gamepad_activity: None,
        }
    }

    /// Returns seconds elapsed since the most recent keyboard, mouse, or XInput gamepad activity.
    pub fn idle_seconds(&mut self) -> u64 {
        let kb_mouse_secs = get_kb_mouse_idle_seconds();
        let gamepad_secs = self.poll_gamepad_idle_seconds();
        match gamepad_secs {
            Some(gp) => kb_mouse_secs.min(gp),
            None => kb_mouse_secs,
        }
    }

    #[cfg(windows)]
    fn poll_gamepad_idle_seconds(&mut self) -> Option<u64> {
        let mut any_changed = false;
        for idx in 0..4u32 {
            let mut state = XINPUT_STATE::default();
            let res = unsafe { XInputGetState(idx, &mut state) };
            if res == 0 {
                // ERROR_SUCCESS
                let prev = self.last_gamepad_packets[idx as usize];
                if prev != 0 && state.dwPacketNumber != prev {
                    any_changed = true;
                }
                self.last_gamepad_packets[idx as usize] = state.dwPacketNumber;
            } else {
                self.last_gamepad_packets[idx as usize] = 0;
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
