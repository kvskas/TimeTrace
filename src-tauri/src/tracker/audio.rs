#[cfg(windows)]
use std::collections::{HashMap, HashSet};

#[cfg(windows)]
use windows::core::Interface;
#[cfg(windows)]
use windows::Win32::Foundation::CloseHandle;
#[cfg(windows)]
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
#[cfg(windows)]
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2,
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};
#[cfg(windows)]
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

#[cfg(windows)]
use crate::tracker::win32_app::get_process_exe_path;

/// Minimum peak level threshold to treat audio as actively playing (excludes muted/silent sessions).
const PEAK_THRESHOLD: f32 = 0.0005;

#[cfg(windows)]
#[derive(Default)]
pub struct ActiveAudioSnapshot {
    pids: Vec<u32>,
    exe_paths_lower: HashSet<String>,
    parent_map: Option<HashMap<u32, u32>>,
}

#[cfg(windows)]
impl ActiveAudioSnapshot {
    /// Returns all PIDs currently outputting non-silent audio in this snapshot.
    pub fn active_pids(&self) -> &[u32] {
        &self.pids
    }

    /// Returns true if the given process (same PID, same exe path, or same process tree)
    /// is actively outputting non-silent audio in this snapshot.
    pub fn matches_process(&mut self, fg_pid: u32, fg_exe_path: Option<&str>) -> bool {
        if fg_pid == 0 || self.pids.is_empty() {
            return false;
        }

        // 1. Direct PID match
        if self.pids.contains(&fg_pid) {
            return true;
        }

        // 2. Same normalized exe path match (covers multi-process audio subprocesses)
        if let Some(fg_path) = fg_exe_path {
            if self.exe_paths_lower.contains(&fg_path.to_lowercase()) {
                return true;
            }
        }

        // 3. Process-tree aggregation fallback (handles child/sibling helper processes)
        let parent_map = self.parent_map.get_or_insert_with(build_parent_pid_map);
        let fg_ancestors = collect_ancestors(fg_pid, parent_map);
        for &apid in &self.pids {
            if is_related_process(apid, fg_pid, &fg_ancestors, parent_map) {
                return true;
            }
        }

        false
    }
}

/// Snapshot all processes currently outputting non-silent audio via WASAPI
/// across all active render endpoints (speakers, headphones, USB DACs, etc.).
#[cfg(windows)]
pub fn snapshot_active_audio() -> ActiveAudioSnapshot {
    let mut snapshot = ActiveAudioSnapshot::default();

    unsafe {
        // Ensure COM is initialized on this thread (safe to call repeatedly; RPC_E_CHANGED_MODE is fine)
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        let enumerator: IMMDeviceEnumerator =
            match CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) {
                Ok(e) => e,
                Err(_) => return snapshot,
            };

        let mut devices: Vec<IMMDevice> = Vec::new();
        if let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
            if let Ok(dev_count) = collection.GetCount() {
                for idx in 0..dev_count {
                    if let Ok(dev) = collection.Item(idx) {
                        devices.push(dev);
                    }
                }
            }
        }
        if devices.is_empty() {
            if let Ok(default_dev) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
                devices.push(default_dev);
            }
        }

        for device in devices {
            let manager: IAudioSessionManager2 = match device.Activate(CLSCTX_ALL, None) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let session_enum = match manager.GetSessionEnumerator() {
                Ok(s) => s,
                Err(_) => continue,
            };
            let count = match session_enum.GetCount() {
                Ok(c) => c,
                Err(_) => continue,
            };

            for i in 0..count {
                let Ok(ctrl) = session_enum.GetSession(i) else {
                    continue;
                };
                let Ok(state) = ctrl.GetState() else {
                    continue;
                };
                if state != AudioSessionStateActive {
                    continue;
                }
                let Ok(meter) = ctrl.cast::<IAudioMeterInformation>() else {
                    continue;
                };
                let peak = meter.GetPeakValue().unwrap_or(0.0);
                if peak <= PEAK_THRESHOLD {
                    continue;
                }
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let pid = ctrl2.GetProcessId().unwrap_or(0);
                if pid == 0 {
                    continue;
                }

                if !snapshot.pids.contains(&pid) {
                    snapshot.pids.push(pid);
                    if let Some(audio_path) = get_process_exe_path(pid) {
                        snapshot.exe_paths_lower.insert(audio_path.to_lowercase());
                    }
                }
            }
        }
    }

    snapshot
}

/// Check whether the current foreground application itself (same PID, same exe path, or same process tree)
/// is actively outputting non-silent audio via WASAPI.
/// Background audio from other applications (e.g., music player while editor is foreground) returns false.
#[cfg(windows)]
#[allow(dead_code)]
pub fn is_foreground_app_playing_audio(fg_pid: u32, fg_exe_path: Option<&str>) -> bool {
    if fg_pid == 0 {
        return false;
    }
    snapshot_active_audio().matches_process(fg_pid, fg_exe_path)
}

#[cfg(windows)]
fn build_parent_pid_map() -> HashMap<u32, u32> {
    let mut map = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return map;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                map.insert(entry.th32ProcessID, entry.th32ParentProcessID);
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    map
}

#[cfg(windows)]
fn collect_ancestors(pid: u32, parent_map: &HashMap<u32, u32>) -> HashSet<u32> {
    let mut set = HashSet::new();
    let mut cur = pid;
    for _ in 0..6 {
        set.insert(cur);
        match parent_map.get(&cur).copied() {
            Some(p) if p > 4 && p != cur && !set.contains(&p) => cur = p,
            _ => break,
        }
    }
    set
}

#[cfg(windows)]
fn is_related_process(
    audio_pid: u32,
    fg_pid: u32,
    fg_ancestors: &HashSet<u32>,
    parent_map: &HashMap<u32, u32>,
) -> bool {
    let mut cur = audio_pid;
    let mut visited = HashSet::new();
    for _ in 0..6 {
        if cur == fg_pid {
            return true;
        }
        if cur != audio_pid && fg_ancestors.contains(&cur) {
            // Avoid matching generic system shells like explorer.exe as common ancestor
            if let Some(p) = get_process_exe_path(cur) {
                let lower = p.to_lowercase();
                if !lower.ends_with(r"\explorer.exe")
                    && !lower.ends_with(r"\svchost.exe")
                    && !lower.ends_with(r"\services.exe")
                {
                    return true;
                }
            }
        }
        visited.insert(cur);
        match parent_map.get(&cur).copied() {
            Some(p) if p > 4 && p != cur && !visited.contains(&p) => cur = p,
            _ => break,
        }
    }
    false
}

#[cfg(not(windows))]
#[derive(Default)]
pub struct ActiveAudioSnapshot;

#[cfg(not(windows))]
impl ActiveAudioSnapshot {
    pub fn active_pids(&self) -> &[u32] {
        &[]
    }

    pub fn matches_process(&mut self, _fg_pid: u32, _fg_exe_path: Option<&str>) -> bool {
        false
    }
}

#[cfg(not(windows))]
pub fn snapshot_active_audio() -> ActiveAudioSnapshot {
    ActiveAudioSnapshot
}

#[cfg(not(windows))]
#[allow(dead_code)]
pub fn is_foreground_app_playing_audio(_fg_pid: u32, _fg_exe_path: Option<&str>) -> bool {
    false
}
