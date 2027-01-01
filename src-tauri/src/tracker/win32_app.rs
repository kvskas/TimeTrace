use base64::Engine;
use image::{ImageBuffer, Rgba};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::Cursor;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;

#[cfg(windows)]
use windows::core::{PCWSTR, PWSTR};
#[cfg(windows)]
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, RECT};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetMonitorInfoW, GetObjectW,
    MonitorFromWindow, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
#[cfg(windows)]
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
#[cfg(windows)]
use windows::Win32::Storage::Packaging::Appx::GetPackageFamilyName;
#[cfg(windows)]
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
#[cfg(windows)]
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, EnumChildWindows, EnumWindows, GetClassNameW, GetForegroundWindow, GetIconInfo,
    GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, GWL_EXSTYLE, HICON, ICONINFO,
    IsIconic, IsWindowVisible, WS_EX_TOOLWINDOW,
};

/// Default system shell executables that should never be tracked.
const SYSTEM_SHELL_EXES: &[&str] = &[
    "lockapp.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "searchapp.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "logonui.exe",
    "idle",
    "system",
    "applicationframehost.exe",
    "pickerhost.exe",
    "credentialuibroker.exe",
    "consent.exe",
];

/// Background system processes that should never be logged as audio apps.
const AUDIO_IGNORED_EXES: &[&str] = &[
    "audiodg.exe",
    "svchost.exe",
    "explorer.exe",
    "runtimebroker.exe",
    "sihost.exe",
    "dwm.exe",
    "csrss.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
];

#[derive(Debug, Clone)]
pub struct ProcessAppInfo {
    pub pid: u32,
    pub app_key: String,
    pub exe_name: String,
    pub display_name: String,
    pub exe_path: Option<String>,
    pub icon_base64: Option<String>,
}

/// Desktop / taskbar window classes that indicate idle desktop shell focus.
const DESKTOP_WINDOW_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "DV2ControlHost",
    "TaskListThumbnailWnd",
];

#[derive(Debug, Clone)]
pub struct ForegroundAppInfo {
    pub pid: u32,
    pub app_key: String,
    pub exe_name: String,
    pub display_name: String,
    pub exe_path: Option<String>,
    pub icon_base64: Option<String>,
    pub is_monitor_filling: bool,
}

#[derive(Debug, Clone)]
pub enum ForegroundResolution {
    App(ForegroundAppInfo),
    DesktopOrShell,
    HiddenOrInvalid,
}

/// Returns whether a foreground window's visibility, minimized state, and bounding rectangle
/// represent a real, user-visible window rather than a hidden/tray/degenerate ghost window.
pub fn is_trackable_foreground_state(
    is_visible: bool,
    is_iconic: bool,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) -> bool {
    if !is_visible || is_iconic {
        return false;
    }
    let width = (right as i64) - (left as i64);
    let height = (bottom as i64) - (top as i64);
    width > 1 && height > 1
}

#[cfg(windows)]
unsafe fn is_trackable_foreground_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let is_visible = IsWindowVisible(hwnd).as_bool();
    let is_iconic = IsIconic(hwnd).as_bool();
    if !is_visible || is_iconic {
        return false;
    }
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return false;
    }
    is_trackable_foreground_state(
        is_visible,
        is_iconic,
        rect.left,
        rect.top,
        rect.right,
        rect.bottom,
    )
}

const MAX_APP_CACHE_ENTRIES: usize = 512;
const CACHE_MISS_RETRY_TTL: std::time::Duration = std::time::Duration::from_secs(60);

struct IconCacheEntry {
    value: Option<String>,
    last_used: std::time::Instant,
    is_miss: bool,
}

struct NameCacheEntry {
    value: String,
    last_used: std::time::Instant,
    is_fallback: bool,
}

fn evict_if_full<T>(
    map: &mut HashMap<String, T>,
    max_entries: usize,
    get_ts: impl Fn(&T) -> std::time::Instant,
) {
    if map.len() < max_entries {
        return;
    }
    let remove_count = (max_entries / 4).max(1);
    let mut entries: Vec<(String, std::time::Instant)> = map
        .iter()
        .map(|(k, v)| (k.clone(), get_ts(v)))
        .collect();
    entries.sort_by_key(|(_, ts)| *ts);
    for (k, _) in entries.into_iter().take(remove_count) {
        map.remove(&k);
    }
}

static ICON_CACHE: OnceLock<Mutex<HashMap<String, IconCacheEntry>>> = OnceLock::new();
static NAME_CACHE: OnceLock<Mutex<HashMap<String, NameCacheEntry>>> = OnceLock::new();

fn icon_cache() -> &'static Mutex<HashMap<String, IconCacheEntry>> {
    ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn name_cache() -> &'static Mutex<HashMap<String, NameCacheEntry>> {
    NAME_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Inspect the current Windows foreground window and classify it as a trackable app,
/// desktop/system shell, or hidden/minimized/degenerate ghost window.
#[cfg(windows)]
pub fn inspect_foreground_window() -> ForegroundResolution {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return ForegroundResolution::HiddenOrInvalid;
        }
        let class_name = get_window_class_name(hwnd);
        if DESKTOP_WINDOW_CLASSES.iter().any(|c| *c == class_name) {
            return ForegroundResolution::DesktopOrShell;
        }
        if !is_trackable_foreground_window(hwnd) {
            return ForegroundResolution::HiddenOrInvalid;
        }
        match resolve_window_app_info(hwnd, false) {
            Some((info, _)) => ForegroundResolution::App(info),
            None => ForegroundResolution::DesktopOrShell,
        }
    }
}

/// Inspect a specific top-level window handle and resolve its normalized app identity.
/// Returns `(info, is_primary_monitor_when_filling)`.
#[cfg(windows)]
unsafe fn resolve_window_app_info(
    hwnd: HWND,
    exclude_explorer: bool,
) -> Option<(ForegroundAppInfo, bool)> {
    if hwnd.0.is_null() {
        return None;
    }

    // Filter out pure desktop / taskbar shell windows
    let class_name = get_window_class_name(hwnd);
    if DESKTOP_WINDOW_CLASSES.iter().any(|c| *c == class_name) {
        return None;
    }

    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 {
        return None;
    }

    let mut exe_path = get_process_exe_path(pid)?;
    let mut exe_name = Path::new(&exe_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let mut exe_lower = exe_name.to_lowercase();

    // Penetrate ApplicationFrameHost.exe to find the real UWP / Store app child process
    let mut resolved_pid = pid;
    if exe_lower == "applicationframehost.exe" {
        if let Some(child_pid) = find_uwp_child_pid(hwnd, pid) {
            resolved_pid = child_pid;
            if let Some(child_path) = get_process_exe_path(child_pid) {
                exe_path = child_path;
                exe_name = Path::new(&exe_path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                exe_lower = exe_name.to_lowercase();
            }
        } else {
            // Unresolved empty frame host
            return None;
        }
    }

    if exe_lower.is_empty()
        || SYSTEM_SHELL_EXES.contains(&exe_lower.as_str())
        || (exclude_explorer && exe_lower == "explorer.exe")
    {
        return None;
    }

    // Check for UWP PackageFamilyName for stable cross-version key
    let uwp_family = get_uwp_package_family_name(resolved_pid);
    let app_key = if let Some(ref family) = uwp_family {
        format!("uwp:{}", family.to_lowercase())
    } else {
        exe_lower.clone()
    };

    let display_name = get_cached_display_name(&app_key, &exe_path, &exe_name);
    let icon_base64 = get_cached_icon_base64(&app_key, &exe_path);
    let monitor_filling = is_window_monitor_filling(hwnd);

    Some((
        ForegroundAppInfo {
            pid: resolved_pid,
            app_key,
            exe_name,
            display_name,
            exe_path: Some(exe_path),
            icon_base64,
            is_monitor_filling: monitor_filling.is_some(),
        },
        monitor_filling.unwrap_or(false),
    ))
}

/// Check whether `hwnd` is a visible, non-minimized, non-tool window that fills its monitor.
/// Returns `Some(is_primary_monitor)` if it fills the monitor, `None` otherwise.
#[cfg(windows)]
unsafe fn is_window_monitor_filling(hwnd: HWND) -> Option<bool> {
    if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return None;
    }
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return None;
    }

    let mut win_rect = RECT::default();
    if GetWindowRect(hwnd, &mut win_rect).is_err() {
        return None;
    }

    let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if hmon.0.is_null() {
        return None;
    }
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
        return None;
    }

    let mon = mi.rcMonitor;
    if mon.right <= mon.left || mon.bottom <= mon.top {
        return None;
    }

    const TOLERANCE: i32 = 4;
    if win_rect.left <= mon.left + TOLERANCE
        && win_rect.top <= mon.top + TOLERANCE
        && win_rect.right >= mon.right - TOLERANCE
        && win_rect.bottom >= mon.bottom - TOLERANCE
    {
        const MONITORINFOF_PRIMARY: u32 = 1;
        Some((mi.dwFlags & MONITORINFOF_PRIMARY) != 0)
    } else {
        None
    }
}

#[cfg(windows)]
struct GamepadOverrideSearchCtx<'a> {
    fg_pid: Option<u32>,
    prev_override_pid: Option<u32>,
    allow_silent_prev_override: bool,
    audio_snap: &'a mut crate::tracker::audio::ActiveAudioSnapshot,
    audio_match: Option<(ForegroundAppInfo, bool)>,
    silent_prev_match: Option<ForegroundAppInfo>,
}

#[cfg(windows)]
unsafe extern "system" fn enum_gamepad_override_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut GamepadOverrideSearchCtx<'_>);
    let Some(is_primary) = is_window_monitor_filling(hwnd) else {
        return BOOL(1);
    };
    let Some((info, _)) = resolve_window_app_info(hwnd, true) else {
        return BOOL(1);
    };
    if ctx.fg_pid == Some(info.pid) {
        return BOOL(1);
    }

    if ctx
        .audio_snap
        .matches_process(info.pid, info.exe_path.as_deref())
    {
        let replace = match &ctx.audio_match {
            None => true,
            Some((_, existing_primary)) => !*existing_primary && is_primary,
        };
        if replace {
            ctx.audio_match = Some((info, is_primary));
            if is_primary {
                return BOOL(0); // Primary monitor + active audio is best match
            }
        }
    } else if ctx.allow_silent_prev_override
        && ctx.prev_override_pid == Some(info.pid)
        && ctx.silent_prev_match.is_none()
    {
        ctx.silent_prev_match = Some(info);
    }

    BOOL(1)
}

/// Find a visible fullscreen/borderless game running on any monitor when the gamepad is active
/// in the background while Windows foreground focus remains on another window (e.g. secondary display).
#[cfg(windows)]
pub fn find_gamepad_override_app(
    fg_pid: Option<u32>,
    prev_override_pid: Option<u32>,
    allow_silent_prev_override: bool,
    audio_snap: &mut crate::tracker::audio::ActiveAudioSnapshot,
) -> Option<ForegroundAppInfo> {
    unsafe {
        let mut ctx = GamepadOverrideSearchCtx {
            fg_pid,
            prev_override_pid,
            allow_silent_prev_override,
            audio_snap,
            audio_match: None,
            silent_prev_match: None,
        };
        let _ = EnumWindows(
            Some(enum_gamepad_override_proc),
            LPARAM(&mut ctx as *mut GamepadOverrideSearchCtx<'_> as isize),
        );
        ctx.audio_match
            .map(|(info, _)| info)
            .or(ctx.silent_prev_match)
    }
}

#[cfg(not(windows))]
pub fn inspect_foreground_window() -> ForegroundResolution {
    ForegroundResolution::DesktopOrShell
}

#[cfg(not(windows))]
pub fn find_gamepad_override_app(
    _fg_pid: Option<u32>,
    _prev_override_pid: Option<u32>,
    _allow_silent_prev_override: bool,
    _audio_snap: &mut crate::tracker::audio::ActiveAudioSnapshot,
) -> Option<ForegroundAppInfo> {
    None
}

#[cfg(windows)]
pub fn get_process_exe_path(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if ok && len > 0 {
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        } else {
            None
        }
    }
}

#[cfg(windows)]
fn get_window_class_name(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let len = GetClassNameW(hwnd, &mut buf);
        if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }
}

#[cfg(windows)]
struct UwpSearchCtx {
    host_pid: u32,
    found_pid: Option<u32>,
}

#[cfg(windows)]
unsafe extern "system" fn enum_uwp_child_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut UwpSearchCtx);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != 0 && pid != ctx.host_pid {
        ctx.found_pid = Some(pid);
        return BOOL(0); // stop enumeration
    }
    BOOL(1)
}

#[cfg(windows)]
fn find_uwp_child_pid(hwnd: HWND, host_pid: u32) -> Option<u32> {
    unsafe {
        let mut ctx = UwpSearchCtx {
            host_pid,
            found_pid: None,
        };
        let _ = EnumChildWindows(
            hwnd,
            Some(enum_uwp_child_proc),
            LPARAM(&mut ctx as *mut UwpSearchCtx as isize),
        );
        ctx.found_pid
    }
}

#[cfg(windows)]
fn get_uwp_package_family_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut len = 0u32;
        let _ = GetPackageFamilyName(handle, &mut len, PWSTR::null());
        if len == 0 {
            let _ = CloseHandle(handle);
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        let res = GetPackageFamilyName(handle, &mut len, PWSTR(buf.as_mut_ptr()));
        let _ = CloseHandle(handle);
        if res.0 == 0 && len > 0 {
            let trimmed = buf
                .iter()
                .take_while(|&&c| c != 0)
                .copied()
                .collect::<Vec<u16>>();
            let s = String::from_utf16_lossy(&trimmed);
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }
}

fn get_cached_display_name(app_key: &str, exe_path: &str, exe_name: &str) -> String {
    {
        let mut cache = name_cache().lock();
        if let Some(entry) = cache.get_mut(app_key) {
            if !entry.is_fallback || entry.last_used.elapsed() < CACHE_MISS_RETRY_TTL {
                entry.last_used = std::time::Instant::now();
                return entry.value.clone();
            }
        }
    }
    let fallback = Path::new(exe_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(exe_name)
        .to_string();

    let desc = extract_file_description(exe_path).filter(|s| !s.trim().is_empty());
    let is_fallback = desc.is_none();
    let name = desc.unwrap_or(fallback);

    let mut cache = name_cache().lock();
    if !cache.contains_key(app_key) {
        evict_if_full(&mut cache, MAX_APP_CACHE_ENTRIES, |e| e.last_used);
    }
    cache.insert(
        app_key.to_string(),
        NameCacheEntry {
            value: name.clone(),
            last_used: std::time::Instant::now(),
            is_fallback,
        },
    );
    name
}

#[cfg(windows)]
fn extract_file_description(exe_path: &str) -> Option<String> {
    unsafe {
        let wide: Vec<u16> = OsStr::new(exe_path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), Some(&mut handle));
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(
            PCWSTR(wide.as_ptr()),
            handle,
            size,
            data.as_mut_ptr() as *mut _,
        )
        .is_err()
        {
            return None;
        }

        // Read language/codepage translation table
        let trans_query: Vec<u16> = OsStr::new(r"\VarFileInfo\Translation")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut trans_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut trans_len = 0u32;

        let mut candidates: Vec<(u16, u16)> = Vec::new();
        if VerQueryValueW(
            data.as_ptr() as *const _,
            PCWSTR(trans_query.as_ptr()),
            &mut trans_ptr,
            &mut trans_len,
        )
        .as_bool()
            && !trans_ptr.is_null()
            && trans_len >= 4
        {
            let pairs = std::slice::from_raw_parts(
                trans_ptr as *const (u16, u16),
                (trans_len as usize) / 4,
            );
            candidates.extend_from_slice(pairs);
        }
        // Fallback codepages (zh-CN, en-US)
        candidates.push((0x0804, 0x04B0));
        candidates.push((0x0409, 0x04B0));
        candidates.push((0x0409, 0x04E4));

        for (lang, cp) in candidates {
            for field in ["FileDescription", "ProductName"] {
                let sub = format!(r"\StringFileInfo\{:04x}{:04x}\{}", lang, cp, field);
                let sub_wide: Vec<u16> = OsStr::new(&sub)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let mut val_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
                let mut val_len = 0u32;
                if VerQueryValueW(
                    data.as_ptr() as *const _,
                    PCWSTR(sub_wide.as_ptr()),
                    &mut val_ptr,
                    &mut val_len,
                )
                .as_bool()
                    && !val_ptr.is_null()
                    && val_len > 1
                {
                    let slice = std::slice::from_raw_parts(val_ptr as *const u16, val_len as usize);
                    let trimmed: Vec<u16> = slice.iter().take_while(|&&c| c != 0).copied().collect();
                    let s = String::from_utf16_lossy(&trimmed).trim().to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
        }
        None
    }
}

fn get_cached_icon_base64(app_key: &str, exe_path: &str) -> Option<String> {
    {
        let mut cache = icon_cache().lock();
        if let Some(entry) = cache.get_mut(app_key) {
            if !entry.is_miss || entry.last_used.elapsed() < CACHE_MISS_RETRY_TTL {
                entry.last_used = std::time::Instant::now();
                return entry.value.clone();
            }
        }
    }
    let icon = extract_icon_png_data_url(exe_path);
    let mut cache = icon_cache().lock();
    if !cache.contains_key(app_key) {
        evict_if_full(&mut cache, MAX_APP_CACHE_ENTRIES, |e| e.last_used);
    }
    cache.insert(
        app_key.to_string(),
        IconCacheEntry {
            value: icon.clone(),
            last_used: std::time::Instant::now(),
            is_miss: icon.is_none(),
        },
    );
    icon
}

#[cfg(windows)]
fn extract_icon_png_data_url(exe_path: &str) -> Option<String> {
    unsafe {
        let wide: Vec<u16> = OsStr::new(exe_path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut shfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res == 0 || shfi.hIcon.0.is_null() {
            return None;
        }
        let encoded = hicon_to_png_data_url(shfi.hIcon);
        let _ = DestroyIcon(shfi.hIcon);
        encoded
    }
}

#[cfg(windows)]
unsafe fn hicon_to_png_data_url(hicon: HICON) -> Option<String> {
    let mut info = ICONINFO::default();
    if GetIconInfo(hicon, &mut info).is_err() {
        return None;
    }

    let result = (|| -> Option<String> {
        let color_bmp = info.hbmColor;
        if color_bmp.0.is_null() {
            return None;
        }
        let mut bmp = BITMAP::default();
        if GetObjectW(
            color_bmp,
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bmp as *mut _ as *mut _),
        ) == 0
        {
            return None;
        }

        let width = bmp.bmWidth.max(1) as u32;
        let height = bmp.bmHeight.max(1) as u32;
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let hdc = CreateCompatibleDC(None);
        if hdc.0.is_null() {
            return None;
        }

        let mut bgra = vec![0u8; (width * height * 4) as usize];
        let lines = GetDIBits(
            hdc,
            color_bmp,
            0,
            height,
            Some(bgra.as_mut_ptr() as *mut _),
            &mut bi,
            DIB_RGB_COLORS,
        );

        let mut has_alpha = false;
        for chunk in bgra.chunks_exact(4) {
            if chunk[3] != 0 {
                has_alpha = true;
                break;
            }
        }

        // If legacy 24-bit icon has all-zero alpha channel, derive alpha from hbmMask
        if !has_alpha && !info.hbmMask.0.is_null() {
            let mut mask_bgra = vec![0u8; (width * height * 4) as usize];
            let mask_lines = GetDIBits(
                hdc,
                info.hbmMask,
                0,
                height,
                Some(mask_bgra.as_mut_ptr() as *mut _),
                &mut bi,
                DIB_RGB_COLORS,
            );
            if mask_lines > 0 {
                for (px, mpx) in bgra.chunks_exact_mut(4).zip(mask_bgra.chunks_exact(4)) {
                    px[3] = if mpx[0] == 0 { 255 } else { 0 };
                }
            } else {
                for px in bgra.chunks_exact_mut(4) {
                    px[3] = 255;
                }
            }
        }

        let _ = DeleteDC(hdc);
        if lines == 0 {
            return None;
        }

        // Convert BGRA -> RGBA
        let mut rgba = Vec::with_capacity(bgra.len());
        for px in bgra.chunks_exact(4) {
            rgba.push(px[2]);
            rgba.push(px[1]);
            rgba.push(px[0]);
            rgba.push(px[3]);
        }

        let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_raw(width, height, rgba)?;
        let mut png_bytes = Cursor::new(Vec::new());
        img.write_to(&mut png_bytes, image::ImageFormat::Png).ok()?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes.into_inner());
        Some(format!("data:image/png;base64,{}", b64))
    })();

    if !info.hbmColor.0.is_null() {
        let _ = DeleteObject(info.hbmColor);
    }
    if !info.hbmMask.0.is_null() {
        let _ = DeleteObject(info.hbmMask);
    }
    result
}

/// Resolve a running PID into normalized app identity for background audio tracking.
/// Excludes system shell and core audio host processes (e.g., `audiodg.exe`, `svchost.exe`).
#[cfg(windows)]
pub fn resolve_process_app_info(pid: u32) -> Option<ProcessAppInfo> {
    if pid <= 4 {
        return None;
    }
    let exe_path = get_process_exe_path(pid)?;
    let exe_name = Path::new(&exe_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let exe_lower = exe_name.to_lowercase();
    if exe_lower.is_empty()
        || SYSTEM_SHELL_EXES.contains(&exe_lower.as_str())
        || AUDIO_IGNORED_EXES.contains(&exe_lower.as_str())
    {
        return None;
    }

    let uwp_family = get_uwp_package_family_name(pid);
    let app_key = if let Some(ref family) = uwp_family {
        format!("uwp:{}", family.to_lowercase())
    } else {
        exe_lower
    };

    let display_name = get_cached_display_name(&app_key, &exe_path, &exe_name);
    let icon_base64 = get_cached_icon_base64(&app_key, &exe_path);

    Some(ProcessAppInfo {
        pid,
        app_key,
        exe_name,
        display_name,
        exe_path: Some(exe_path),
        icon_base64,
    })
}

#[cfg(not(windows))]
pub fn resolve_process_app_info(_pid: u32) -> Option<ProcessAppInfo> {
    None
}

/// Inspect a local executable path and extract `(app_key, exe_name, display_name, icon_base64)`.
pub fn inspect_exe_path(exe_path: &str) -> Result<(String, String, String, Option<String>), String> {
    let trimmed = exe_path.trim();
    if trimmed.is_empty() {
        return Err("可执行文件路径不能为空".to_string());
    }
    let path = Path::new(trimmed);
    if !path.is_file() {
        return Err("所选可执行文件不存在或无法访问".to_string());
    }
    let exe_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "无法解析可执行文件名".to_string())?
        .to_string();
    let app_key = exe_name.to_lowercase();
    let fallback_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&exe_name)
        .to_string();

    #[cfg(windows)]
    {
        let display_name = extract_file_description(trimmed)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fallback_name);
        let icon_base64 = extract_icon_png_data_url(trimmed);
        Ok((app_key, exe_name, display_name, icon_base64))
    }

    #[cfg(not(windows))]
    {
        Ok((app_key, exe_name, fallback_name, None))
    }
}
