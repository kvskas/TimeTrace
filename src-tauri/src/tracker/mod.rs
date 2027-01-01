pub mod audio;
pub mod input;
pub mod media;
pub mod power;
pub mod win32_app;

use crate::db::Database;
use crate::media_covers;
use crate::models::{NowPlayingInfo, TrackingStatus};
use chrono::Utc;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

#[cfg(windows)]
struct ComMtaGuard {
    should_uninit: bool,
}

#[cfg(windows)]
impl ComMtaGuard {
    fn new() -> Self {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

#[cfg(windows)]
impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

const WAL_FLUSH_INTERVAL_SECS: i64 = 30;
const AUDIO_POLL_INTERVAL_SECS: i64 = 2;
const AUDIO_MIN_DURATION_SECS: i64 = 3;
const AUDIO_SILENCE_GRACE_SECS: i64 = 3;
const MEDIA_MIN_PERSIST_SECS: i64 = 10;
const MEDIA_SILENCE_GRACE_SECS: i64 = 5;
const MEDIA_CLEANUP_CHECK_INTERVAL_SECS: i64 = 3600;

#[derive(Clone)]
pub struct TrackerController {
    inner: Arc<TrackerShared>,
}

struct TrackerShared {
    db: Arc<Database>,
    state: Mutex<TrackerState>,
    idle_threshold_minutes: AtomicU32,
    audio_tracking_enabled: AtomicBool,
    media_tracking_enabled: AtomicBool,
    media_tracked_app_keys: Mutex<HashSet<String>>,
    now_playing: Mutex<Option<NowPlayingInfo>>,
    migration_paused: AtomicBool,
    stop_flag: AtomicBool,
    on_pause_changed: Mutex<Option<Box<dyn Fn(bool) + Send + Sync>>>,
    tracker_thread: Mutex<Option<JoinHandle<()>>>,
    event_handle: Mutex<Option<power::Win32EventHandle>>,
}

struct TrackerState {
    is_paused: bool,
    resume_at_ts: Option<i64>,
    is_locked: bool,
    is_display_off: bool,
    is_suspended: bool,
    is_idle: bool,
    last_audio_keepalive_ts: Option<i64>,
    active: Option<ActiveSegment>,
    active_audio: HashMap<String, ActiveAudioSegment>,
    active_media: Option<ActiveMediaTrack>,
    last_audio_poll_ts: i64,
    last_cleanup_check_ts: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForegroundKind {
    App { is_active_fullscreen: bool },
    DesktopOrShell,
    HiddenOrInvalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverrideKind {
    None,
    Gamepad,
    HiddenForeground,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FallbackDecision {
    pub override_kind: OverrideKind,
    pub allow_silent_prev_override: bool,
    pub use_any_prev_active_pid: bool,
}

pub fn compute_effective_idle_secs(
    raw_idle_secs: u64,
    fg_playing_audio: bool,
    last_audio_keepalive_ts: Option<i64>,
    now: i64,
) -> u64 {
    if fg_playing_audio {
        return 0;
    }
    match last_audio_keepalive_ts {
        Some(ts) => raw_idle_secs.min(now.saturating_sub(ts).max(0) as u64),
        None => raw_idle_secs,
    }
}

/// Decides whether to fall back to a visible monitor-filling active app when the foreground
/// window is hidden/invalid or when a gamepad is actively driving a background game.
pub fn decide_fullscreen_fallback(
    fg_kind: ForegroundKind,
    prev_override: OverrideKind,
    gamepad_only_active: bool,
    kb_mouse_idle_secs: u64,
) -> Option<FallbackDecision> {
    let gamepad_driving =
        gamepad_only_active || (prev_override == OverrideKind::Gamepad && kb_mouse_idle_secs >= 3);

    match fg_kind {
        ForegroundKind::HiddenOrInvalid => Some(FallbackDecision {
            override_kind: if gamepad_driving {
                OverrideKind::Gamepad
            } else {
                OverrideKind::HiddenForeground
            },
            allow_silent_prev_override: true,
            use_any_prev_active_pid: true,
        }),
        ForegroundKind::App {
            is_active_fullscreen: true,
        } => None,
        ForegroundKind::DesktopOrShell
        | ForegroundKind::App {
            is_active_fullscreen: false,
        } => {
            if gamepad_driving {
                Some(FallbackDecision {
                    override_kind: OverrideKind::Gamepad,
                    allow_silent_prev_override: gamepad_only_active,
                    use_any_prev_active_pid: false,
                })
            } else {
                None
            }
        }
    }
}

struct ActiveSegment {
    segment_id: Option<i64>,
    app_id: i64,
    app_key: String,
    app_name: String,
    pid: u32,
    exe_path: Option<String>,
    override_kind: OverrideKind,
    start_ts: i64,
    last_db_write_ts: i64,
    last_checkpoint_ts: i64,
}

struct ActiveAudioSegment {
    segment_id: Option<i64>,
    app_id: i64,
    start_ts: i64,
    last_sound_ts: i64,
    last_db_write_ts: i64,
    last_checkpoint_ts: i64,
}

struct ActiveMediaTrack {
    play_id: Option<i64>,
    signature: String,
    app_id: Option<i64>,
    app_key: String,
    app_name: Option<String>,
    source_app_id: String,
    title: String,
    artist: String,
    album: String,
    cover_hash: Option<String>,
    raw_cover_bytes: Option<Vec<u8>>,
    start_ts: i64,
    last_seen_ts: i64,
    last_db_write_ts: i64,
}

impl TrackerController {
    pub fn start(db: Arc<Database>, initial_idle_minutes: u32) -> Self {
        let shared = Arc::new(TrackerShared {
            db,
            state: Mutex::new(TrackerState {
                is_paused: false,
                resume_at_ts: None,
                is_locked: false,
                is_display_off: false,
                is_suspended: false,
                is_idle: false,
                last_audio_keepalive_ts: None,
                active: None,
                active_audio: HashMap::new(),
                active_media: None,
                last_audio_poll_ts: 0,
                last_cleanup_check_ts: 0,
            }),
            idle_threshold_minutes: AtomicU32::new(initial_idle_minutes.clamp(1, 60)),
            audio_tracking_enabled: AtomicBool::new(false),
            media_tracking_enabled: AtomicBool::new(false),
            media_tracked_app_keys: Mutex::new(HashSet::new()),
            now_playing: Mutex::new(None),
            migration_paused: AtomicBool::new(false),
            stop_flag: AtomicBool::new(false),
            on_pause_changed: Mutex::new(None),
            tracker_thread: Mutex::new(None),
            event_handle: Mutex::new(None),
        });

        let (tx, rx) = mpsc::channel();
        let ev_handle = power::spawn_win32_event_thread(tx);
        *shared.event_handle.lock() = Some(ev_handle);

        let worker_shared = Arc::clone(&shared);
        let worker_handle = std::thread::Builder::new()
            .name("timetrace-tracker".to_string())
            .spawn(move || {
                tracker_loop(worker_shared, rx);
            })
            .expect("Failed to spawn tracker thread");
        *shared.tracker_thread.lock() = Some(worker_handle);

        Self { inner: shared }
    }

    pub fn set_on_pause_changed<F>(&self, callback: F)
    where
        F: Fn(bool) + Send + Sync + 'static,
    {
        *self.inner.on_pause_changed.lock() = Some(Box::new(callback));
    }

    pub fn set_idle_threshold_minutes(&self, minutes: u32) {
        self.inner
            .idle_threshold_minutes
            .store(minutes.clamp(1, 60), Ordering::Relaxed);
    }

    pub fn set_plugin_tracking_flags(&self, audio_enabled: bool, media_enabled: bool) {
        let prev_audio = self
            .inner
            .audio_tracking_enabled
            .swap(audio_enabled, Ordering::AcqRel);
        let prev_media = self
            .inner
            .media_tracking_enabled
            .swap(media_enabled, Ordering::AcqRel);

        if (prev_audio && !audio_enabled) || (prev_media && !media_enabled) {
            let mut st = self.inner.state.lock();
            if prev_audio && !audio_enabled {
                finalize_all_audio_segments(&self.inner.db, &mut st.active_audio);
            }
            if prev_media && !media_enabled {
                finalize_active_media(&self.inner.db, &mut st.active_media);
                *self.inner.now_playing.lock() = None;
            }
        }
        if audio_enabled || media_enabled {
            self.inner.state.lock().last_audio_poll_ts = 0;
        }
    }

    pub fn set_media_tracked_app_keys(&self, keys: HashSet<String>) {
        let normalized: HashSet<String> = keys
            .into_iter()
            .map(|k| k.trim().to_lowercase())
            .filter(|k| !k.is_empty())
            .collect();
        *self.inner.media_tracked_app_keys.lock() = normalized.clone();

        let mut st = self.inner.state.lock();
        let should_clear = st
            .active_media
            .as_ref()
            .map(|m| !normalized.contains(&m.app_key.to_lowercase()))
            .unwrap_or(false);
        if should_clear {
            finalize_active_media(&self.inner.db, &mut st.active_media);
            *self.inner.now_playing.lock() = None;
        }
        st.last_audio_poll_ts = 0;
    }

    pub fn now_playing(&self) -> Option<NowPlayingInfo> {
        if !self.inner.media_tracking_enabled.load(Ordering::Acquire) {
            return None;
        }
        self.inner.now_playing.lock().clone()
    }

    pub fn active_cover_hash(&self) -> Option<String> {
        let from_track = self
            .inner
            .state
            .lock()
            .active_media
            .as_ref()
            .and_then(|m| m.cover_hash.clone());
        from_track.or_else(|| {
            self.inner
                .now_playing
                .lock()
                .as_ref()
                .and_then(|np| np.cover_hash.clone())
        })
    }

    pub fn is_paused(&self) -> bool {
        self.inner.state.lock().is_paused
    }

    pub fn set_paused(&self, paused: bool, auto_resume_minutes: Option<u32>) {
        let now = Utc::now().timestamp();
        {
            let mut st = self.inner.state.lock();
            if paused {
                finalize_active_segment(&self.inner.db, &mut st.active, now, false);
                finalize_all_audio_segments(&self.inner.db, &mut st.active_audio);
                finalize_active_media(&self.inner.db, &mut st.active_media);
                *self.inner.now_playing.lock() = None;
                let _ = self.inner.db.checkpoint();
                st.is_paused = true;
                st.last_audio_keepalive_ts = None;
                st.resume_at_ts = auto_resume_minutes
                    .filter(|&m| m > 0)
                    .map(|m| now + (m as i64) * 60);
            } else {
                st.is_paused = false;
                st.resume_at_ts = None;
                st.is_idle = false;
                st.last_audio_poll_ts = 0;
            }
        }
        self.notify_pause_changed(paused);
    }

    pub fn toggle_paused(&self) -> bool {
        let next = !self.is_paused();
        self.set_paused(next, None);
        next
    }

    pub fn status(&self) -> TrackingStatus {
        let st = self.inner.state.lock();
        TrackingStatus {
            is_paused: st.is_paused,
            resume_at_ts: st.resume_at_ts,
            current_app_name: st.active.as_ref().map(|a| a.app_name.clone()),
            current_app_key: st.active.as_ref().map(|a| a.app_key.clone()),
            is_idle: st.is_idle,
            is_locked: st.is_locked || st.is_display_off || st.is_suspended,
        }
    }

    /// Flush current active segments (foreground, audio, media) to DB so UI queries show up-to-the-second totals.
    pub fn flush_now(&self) {
        if self.inner.migration_paused.load(Ordering::Acquire) {
            return;
        }
        let now = Utc::now().timestamp();
        flush_active_segments_locked(&self.inner, now);
    }

    /// Flush and detach the active segment before destructive or overlapping DB edits.
    pub fn flush_and_detach_active(&self) {
        if self.inner.migration_paused.load(Ordering::Acquire) {
            return;
        }
        let now = Utc::now().timestamp();
        let mut st = self.inner.state.lock();
        finalize_active_segment(&self.inner.db, &mut st.active, now, false);
    }

    /// Pause all DB writes and finalize current segments before data directory migration.
    pub fn begin_migration_pause(&self) {
        self.inner.migration_paused.store(true, Ordering::Release);
        let now = Utc::now().timestamp();
        let mut st = self.inner.state.lock();
        finalize_active_segment(&self.inner.db, &mut st.active, now, false);
        finalize_all_audio_segments(&self.inner.db, &mut st.active_audio);
        finalize_active_media(&self.inner.db, &mut st.active_media);
        *self.inner.now_playing.lock() = None;
        let _ = self.inner.db.checkpoint_truncate();
    }

    pub fn end_migration_pause(&self) {
        self.inner.state.lock().last_audio_poll_ts = 0;
        self.inner.migration_paused.store(false, Ordering::Release);
    }

    /// Gracefully stop tracker, join worker/hook threads, and flush active segments before exiting app.
    pub fn shutdown(&self) {
        self.inner.stop_flag.store(true, Ordering::Release);
        if let Some(mut ev) = self.inner.event_handle.lock().take() {
            ev.shutdown();
        }
        if let Some(h) = self.inner.tracker_thread.lock().take() {
            let _ = h.join();
        }
        let now = Utc::now().timestamp();
        let mut st = self.inner.state.lock();
        finalize_active_segment(&self.inner.db, &mut st.active, now, false);
        finalize_all_audio_segments(&self.inner.db, &mut st.active_audio);
        finalize_active_media(&self.inner.db, &mut st.active_media);
        *self.inner.now_playing.lock() = None;
        let _ = self.inner.db.checkpoint_truncate();
    }

    fn notify_pause_changed(&self, paused: bool) {
        if let Some(ref cb) = *self.inner.on_pause_changed.lock() {
            cb(paused);
        }
    }
}

fn tracker_loop(shared: Arc<TrackerShared>, rx: Receiver<power::WinEvent>) {
    #[cfg(windows)]
    let _com_guard = ComMtaGuard::new();
    let mut input_monitor = input::InputMonitor::new();

    while !shared.stop_flag.load(Ordering::Acquire) {
        // Wait up to 1 second for Win32 events (foreground switch / lock / display off / suspend)
        let mut got_event = false;
        if let Ok(ev) = rx.recv_timeout(Duration::from_secs(1)) {
            got_event = true;
            handle_win_event(&shared, ev);
            // Drain any burst of queued events
            while let Ok(more) = rx.try_recv() {
                handle_win_event(&shared, more);
            }
        }

        if shared.stop_flag.load(Ordering::Acquire) {
            break;
        }
        if shared.migration_paused.load(Ordering::Acquire) {
            continue;
        }

        tick_once(&shared, &mut input_monitor, got_event);

        // Hourly lightweight check for scheduled daily single-play media cleanup
        let now = Utc::now().timestamp();
        let active_cover_to_check = {
            let mut st = shared.state.lock();
            if now - st.last_cleanup_check_ts >= MEDIA_CLEANUP_CHECK_INTERVAL_SECS {
                st.last_cleanup_check_ts = now;
                let cover = st
                    .active_media
                    .as_ref()
                    .and_then(|m| m.cover_hash.clone());
                Some(cover)
            } else {
                None
            }
        };
        if let Some(cover_opt) = active_cover_to_check {
            let active_cover = cover_opt.or_else(|| {
                shared
                    .now_playing
                    .lock()
                    .as_ref()
                    .and_then(|np| np.cover_hash.clone())
            });
            let _ = shared
                .db
                .maybe_run_scheduled_media_cleanup(now, active_cover.as_deref());
            if shared.db.is_scheduled_backup_due(now).unwrap_or(false) {
                flush_active_segments_locked(&shared, now);
                let _ = shared.db.maybe_run_scheduled_backup(now);
            }
        }
    }
}

fn flush_active_segments_locked(shared: &Arc<TrackerShared>, now: i64) {
    let mut st = shared.state.lock();
    if let Some(ref mut seg) = st.active {
        if now - seg.start_ts >= 1 {
            persist_or_update_segment(&shared.db, seg, now);
        }
    }
    for seg in st.active_audio.values_mut() {
        let last_sound = seg.last_sound_ts;
        if last_sound - seg.start_ts >= AUDIO_MIN_DURATION_SECS {
            persist_or_update_audio_segment(&shared.db, seg, last_sound);
        }
    }
    if let Some(ref mut track) = st.active_media {
        let last_seen = track.last_seen_ts;
        if last_seen - track.start_ts >= MEDIA_MIN_PERSIST_SECS {
            persist_or_update_media_track(&shared.db, track, last_seen);
        }
    }
}

fn handle_win_event(shared: &Arc<TrackerShared>, ev: power::WinEvent) {
    let now = Utc::now().timestamp();
    let mut st = shared.state.lock();
    match ev {
        power::WinEvent::ForegroundChanged => {
            // Handled immediately on tick_once below
        }
        power::WinEvent::SessionLocked => {
            st.is_locked = true;
            st.last_audio_keepalive_ts = None;
            finalize_active_segment(&shared.db, &mut st.active, now, false);
            finalize_all_audio_segments(&shared.db, &mut st.active_audio);
            finalize_active_media(&shared.db, &mut st.active_media);
            *shared.now_playing.lock() = None;
            let _ = shared.db.checkpoint();
        }
        power::WinEvent::SessionUnlocked => {
            st.is_locked = false;
            st.is_idle = false;
            st.last_audio_poll_ts = 0;
        }
        power::WinEvent::DisplayOff => {
            // Stop foreground screen time when display turns off, but keep background audio/SMTC running.
            st.is_display_off = true;
            st.last_audio_keepalive_ts = None;
            finalize_active_segment(&shared.db, &mut st.active, now, true);
        }
        power::WinEvent::DisplayOn => {
            st.is_display_off = false;
            st.is_idle = false;
        }
        power::WinEvent::SystemSuspend => {
            st.is_suspended = true;
            st.last_audio_keepalive_ts = None;
            finalize_active_segment(&shared.db, &mut st.active, now, false);
            finalize_all_audio_segments(&shared.db, &mut st.active_audio);
            finalize_active_media(&shared.db, &mut st.active_media);
            *shared.now_playing.lock() = None;
            let _ = shared.db.checkpoint();
        }
        power::WinEvent::SystemResume => {
            st.is_suspended = false;
            st.is_idle = false;
            st.last_audio_poll_ts = 0;
        }
    }
}

fn tick_once(
    shared: &Arc<TrackerShared>,
    input_monitor: &mut input::InputMonitor,
    _event_driven: bool,
) {
    let now = Utc::now().timestamp();
    let mut auto_resumed = false;

    let audio_enabled = shared.audio_tracking_enabled.load(Ordering::Acquire);
    let media_enabled = shared.media_tracking_enabled.load(Ordering::Acquire);
    let threshold_secs = (shared.idle_threshold_minutes.load(Ordering::Relaxed) as u64) * 60;

    // Phase 1: short lock to snapshot flags and decide what I/O to sample unlocked
    let (
        should_poll_audio_media,
        is_display_off,
        prev_media_sig,
        prev_media_has_cover,
        prev_active_snap,
        prev_override,
        prev_last_keepalive,
    ) = {
        let mut st = shared.state.lock();

        if st.is_paused {
            if let Some(resume_at) = st.resume_at_ts {
                if now >= resume_at {
                    st.is_paused = false;
                    st.resume_at_ts = None;
                    st.is_idle = false;
                    auto_resumed = true;
                }
            }
        }

        if st.is_paused || st.is_locked || st.is_suspended {
            let had_active = st.active.is_some()
                || !st.active_audio.is_empty()
                || st.active_media.is_some()
                || st.last_audio_keepalive_ts.is_some();
            st.last_audio_keepalive_ts = None;
            if had_active {
                finalize_active_segment(&shared.db, &mut st.active, now, false);
                finalize_all_audio_segments(&shared.db, &mut st.active_audio);
                finalize_active_media(&shared.db, &mut st.active_media);
            }
            let had_now_playing = shared.now_playing.lock().take().is_some();
            if had_active || had_now_playing {
                let _ = shared.db.checkpoint();
            }
            return;
        }

        let poll_due = (audio_enabled || media_enabled)
            && now - st.last_audio_poll_ts >= AUDIO_POLL_INTERVAL_SECS;
        if poll_due {
            st.last_audio_poll_ts = now;
        }

        let prev_sig = st.active_media.as_ref().map(|m| m.signature.clone());
        let prev_has_cov = st
            .active_media
            .as_ref()
            .map(|m| m.cover_hash.is_some() || m.raw_cover_bytes.is_some())
            .unwrap_or(false);
        let active_snap = st
            .active
            .as_ref()
            .map(|a| (a.pid, a.exe_path.clone(), a.override_kind));
        let prev_ovr = active_snap
            .as_ref()
            .map(|(_, _, k)| *k)
            .unwrap_or(OverrideKind::None);
        (
            poll_due,
            st.is_display_off,
            prev_sig,
            prev_has_cov,
            active_snap,
            prev_ovr,
            st.last_audio_keepalive_ts,
        )
    };

    // Phase 2: unlocked OS / WASAPI / WinRT / Win32 sampling
    let mut audio_snap: Option<audio::ActiveAudioSnapshot> = None;
    let mut sampled_audio_apps: Option<Vec<win32_app::ProcessAppInfo>> = None;
    let mut sampled_smtc: Option<Option<media::SmtcPollResult>> = None;
    let mut allowed_media_keys: HashSet<String> = HashSet::new();

    if should_poll_audio_media {
        let snap = audio_snap.get_or_insert_with(audio::snapshot_active_audio);
        let mut seen_keys: HashSet<String> = HashSet::new();
        let mut app_infos: Vec<win32_app::ProcessAppInfo> = Vec::new();
        let mut active_audio_keys: Vec<String> = Vec::new();
        for &pid in snap.active_pids() {
            if let Some(info) = win32_app::resolve_process_app_info(pid) {
                if seen_keys.insert(info.app_key.clone()) {
                    active_audio_keys.push(info.app_key.clone());
                    app_infos.push(info);
                }
            }
        }
        sampled_audio_apps = Some(app_infos);

        if media_enabled {
            allowed_media_keys = shared.media_tracked_app_keys.lock().clone();
            let polled = if allowed_media_keys.is_empty() {
                None
            } else {
                media::poll_smtc_playing_session(
                    &allowed_media_keys,
                    &active_audio_keys,
                    prev_media_sig.as_deref(),
                    prev_media_has_cover,
                )
            };
            sampled_smtc = Some(polled);
        }
    }

    let activity = input_monitor.activity();
    let raw_idle_secs = activity.effective_idle_secs();

    let fg_playing_audio = if !is_display_off && raw_idle_secs >= 2 {
        if let Some((pid, ref exe_path, _)) = prev_active_snap {
            audio_snap
                .get_or_insert_with(audio::snapshot_active_audio)
                .matches_process(pid, exe_path.as_deref())
        } else {
            false
        }
    } else {
        false
    };

    let provisional_keepalive = if fg_playing_audio {
        Some(now)
    } else {
        prev_last_keepalive
    };
    let effective_idle_secs = compute_effective_idle_secs(
        raw_idle_secs,
        fg_playing_audio,
        provisional_keepalive,
        now,
    );

    let mut sampled_effective_app: Option<(Option<win32_app::ForegroundAppInfo>, OverrideKind)> =
        None;
    if !is_display_off && effective_idle_secs < threshold_secs {
        let fg_res = win32_app::inspect_foreground_window();
        let gamepad_only_active = activity.is_gamepad_only_active();
        let gamepad_driving_hint = gamepad_only_active
            || (prev_override == OverrideKind::Gamepad && activity.kb_mouse_idle_secs >= 3);

        let (fg_app, fg_kind) = match fg_res {
            win32_app::ForegroundResolution::App(info) => {
                let is_active_fullscreen = if info.is_monitor_filling && gamepad_driving_hint {
                    let snap = audio_snap.get_or_insert_with(audio::snapshot_active_audio);
                    snap.matches_process(info.pid, info.exe_path.as_deref())
                } else {
                    false
                };
                (Some(info), ForegroundKind::App { is_active_fullscreen })
            }
            win32_app::ForegroundResolution::DesktopOrShell => {
                (None, ForegroundKind::DesktopOrShell)
            }
            win32_app::ForegroundResolution::HiddenOrInvalid => {
                (None, ForegroundKind::HiddenOrInvalid)
            }
        };

        let resolved = match decide_fullscreen_fallback(
            fg_kind,
            prev_override,
            gamepad_only_active,
            activity.kb_mouse_idle_secs,
        ) {
            Some(decision) => {
                let prev_pid = if decision.use_any_prev_active_pid {
                    prev_active_snap.as_ref().map(|(pid, _, _)| *pid)
                } else {
                    prev_active_snap
                        .as_ref()
                        .filter(|(_, _, kind)| *kind == OverrideKind::Gamepad)
                        .map(|(pid, _, _)| *pid)
                };
                let snap = audio_snap.get_or_insert_with(audio::snapshot_active_audio);
                match win32_app::find_gamepad_override_app(
                    fg_app.as_ref().map(|a| a.pid),
                    prev_pid,
                    decision.allow_silent_prev_override,
                    snap,
                ) {
                    Some(overridden) => (Some(overridden), decision.override_kind),
                    None => (fg_app, OverrideKind::None),
                }
            }
            None => (fg_app, OverrideKind::None),
        };
        sampled_effective_app = Some(resolved);
    }

    // Phase 3: short lock to apply state transitions and persist to SQLite
    {
        let mut st = shared.state.lock();
        if shared.stop_flag.load(Ordering::Acquire)
            || shared.migration_paused.load(Ordering::Acquire)
            || st.is_paused
            || st.is_locked
            || st.is_suspended
        {
            return;
        }

        if let Some(app_infos) = sampled_audio_apps {
            apply_background_audio_infos(&shared.db, &mut st.active_audio, &app_infos, now, audio_enabled);
        }
        if let Some(polled) = sampled_smtc {
            let np = apply_background_media_poll(
                &shared.db,
                &mut st.active_media,
                &allowed_media_keys,
                polled,
                now,
            );
            *shared.now_playing.lock() = np;
        }

        if st.is_display_off {
            st.last_audio_keepalive_ts = None;
            finalize_active_segment(&shared.db, &mut st.active, now, true);
            return;
        }

        if fg_playing_audio {
            st.last_audio_keepalive_ts = Some(now);
        }
        let eff_idle = compute_effective_idle_secs(
            raw_idle_secs,
            fg_playing_audio,
            st.last_audio_keepalive_ts,
            now,
        );

        if eff_idle >= threshold_secs {
            if !st.is_idle {
                st.is_idle = true;
                let rollback_end = now - (eff_idle as i64);
                finalize_active_segment(&shared.db, &mut st.active, rollback_end, true);
                st.last_audio_keepalive_ts = None;
            }
            return;
        }

        if st.is_idle {
            st.is_idle = false;
        }

        let Some((effective_app, used_override)) = sampled_effective_app else {
            return;
        };

        match effective_app {
            None => {
                // Desktop, filtered system shell, or hidden/invalid foreground with no fullscreen fallback
                st.last_audio_keepalive_ts = None;
                finalize_active_segment(&shared.db, &mut st.active, now, false);
            }
            Some(app) => {
                let same_app = st
                    .active
                    .as_ref()
                    .map(|a| a.app_key == app.app_key)
                    .unwrap_or(false);

                if same_app {
                    if let Some(ref mut seg) = st.active {
                        // Refresh pid/path in case user switched to another window of the same app
                        seg.pid = app.pid;
                        seg.override_kind = used_override;
                        if app.exe_path.is_some() {
                            seg.exe_path = app.exe_path.clone();
                        }

                        // Check if user just added this app to ignore list
                        if shared.db.is_app_ignored(seg.app_id).unwrap_or(false) {
                            st.last_audio_keepalive_ts = None;
                            finalize_active_segment(&shared.db, &mut st.active, now, false);
                            return;
                        }

                        // First DB write once duration >= 1s (filters < 1s jitter)
                        if seg.segment_id.is_none() && now - seg.start_ts >= 1 {
                            persist_or_update_segment(&shared.db, seg, now);
                        } else if seg.segment_id.is_some()
                            && now - seg.last_db_write_ts >= WAL_FLUSH_INTERVAL_SECS
                        {
                            // Periodic 30s WAL flush to guard against power loss / BSOD
                            persist_or_update_segment(&shared.db, seg, now);
                            if now - seg.last_checkpoint_ts >= WAL_FLUSH_INTERVAL_SECS {
                                let _ = shared.db.checkpoint();
                                seg.last_checkpoint_ts = now;
                            }
                        }
                    }
                } else {
                    // Switched to a different app: close previous segment first
                    st.last_audio_keepalive_ts = None;
                    finalize_active_segment(&shared.db, &mut st.active, now, false);

                    // Upsert new app and start tracking if not ignored
                    if let Ok((app_id, is_ignored)) = shared.db.upsert_app(
                        &app.app_key,
                        &app.exe_name,
                        &app.display_name,
                        app.exe_path.as_deref(),
                        app.icon_base64.as_deref(),
                        now,
                    ) {
                        if !is_ignored {
                            st.active = Some(ActiveSegment {
                                segment_id: None,
                                app_id,
                                app_key: app.app_key,
                                app_name: app.display_name,
                                pid: app.pid,
                                exe_path: app.exe_path,
                                override_kind: used_override,
                                start_ts: now,
                                last_db_write_ts: now,
                                last_checkpoint_ts: now,
                            });
                        }
                    }
                }
            }
        }
    }

    if auto_resumed {
        if let Some(ref cb) = *shared.on_pause_changed.lock() {
            cb(false);
        }
    }
}

fn persist_or_update_segment(db: &Database, seg: &mut ActiveSegment, end_ts: i64) {
    match seg.segment_id {
        None => {
            if let Ok(id) = db.insert_segment(seg.app_id, seg.start_ts, end_ts) {
                seg.segment_id = Some(id);
                seg.last_db_write_ts = end_ts;
            }
        }
        Some(id) => {
            if db.update_segment_end(id, end_ts).is_ok() {
                seg.last_db_write_ts = end_ts;
            }
        }
    }
}

fn finalize_active_segment(
    db: &Database,
    active: &mut Option<ActiveSegment>,
    end_ts: i64,
    do_checkpoint: bool,
) {
    let Some(seg) = active.take() else {
        return;
    };
    let effective_duration = end_ts - seg.start_ts;
    if effective_duration < 1 {
        // Filter < 1s transient jitter or fully rolled-back idle segment
        if let Some(id) = seg.segment_id {
            let _ = db.delete_segment(id);
        }
    } else {
        match seg.segment_id {
            Some(id) => {
                let _ = db.update_segment_end(id, end_ts);
            }
            None => {
                let _ = db.insert_segment(seg.app_id, seg.start_ts, end_ts);
            }
        }
    }
    if do_checkpoint {
        let _ = db.checkpoint();
    }
}

fn apply_background_audio_infos(
    db: &Database,
    active_audio: &mut HashMap<String, ActiveAudioSegment>,
    app_infos: &[win32_app::ProcessAppInfo],
    now: i64,
    persist_audio: bool,
) {
    if !persist_audio {
        return;
    }
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut need_checkpoint = false;

    for info in app_infos {
        if !seen_keys.insert(info.app_key.clone()) {
            continue;
        }

        if let Some(seg) = active_audio.get_mut(&info.app_key) {
            if db.is_app_ignored(seg.app_id).unwrap_or(false) {
                let removed = active_audio.remove(&info.app_key);
                if let Some(r) = removed {
                    finalize_single_audio_segment(db, r);
                }
                continue;
            }
            seg.last_sound_ts = now;
            if seg.segment_id.is_none() && now - seg.start_ts >= AUDIO_MIN_DURATION_SECS {
                persist_or_update_audio_segment(db, seg, now);
            } else if seg.segment_id.is_some()
                && now - seg.last_db_write_ts >= WAL_FLUSH_INTERVAL_SECS
            {
                persist_or_update_audio_segment(db, seg, now);
                if now - seg.last_checkpoint_ts >= WAL_FLUSH_INTERVAL_SECS {
                    seg.last_checkpoint_ts = now;
                    need_checkpoint = true;
                }
            }
        } else if let Ok((app_id, is_ignored)) = db.upsert_app(
            &info.app_key,
            &info.exe_name,
            &info.display_name,
            info.exe_path.as_deref(),
            info.icon_base64.as_deref(),
            now,
        ) {
            if !is_ignored {
                active_audio.insert(
                    info.app_key.clone(),
                    ActiveAudioSegment {
                        segment_id: None,
                        app_id,
                        start_ts: now,
                        last_sound_ts: now,
                        last_db_write_ts: now,
                        last_checkpoint_ts: now,
                    },
                );
            }
        }
    }

    let expired_keys: Vec<String> = active_audio
        .iter()
        .filter(|(k, seg)| {
            !seen_keys.contains(*k) && now - seg.last_sound_ts > AUDIO_SILENCE_GRACE_SECS
        })
        .map(|(k, _)| k.clone())
        .collect();
    for key in expired_keys {
        if let Some(seg) = active_audio.remove(&key) {
            finalize_single_audio_segment(db, seg);
        }
    }

    if need_checkpoint {
        let _ = db.checkpoint();
    }
}

fn persist_or_update_audio_segment(db: &Database, seg: &mut ActiveAudioSegment, end_ts: i64) {
    match seg.segment_id {
        None => {
            if let Ok(id) = db.insert_audio_segment(seg.app_id, seg.start_ts, end_ts) {
                seg.segment_id = Some(id);
                seg.last_db_write_ts = end_ts;
            }
        }
        Some(id) => {
            if db.update_audio_segment_end(id, end_ts).is_ok() {
                seg.last_db_write_ts = end_ts;
            }
        }
    }
}

fn finalize_single_audio_segment(db: &Database, seg: ActiveAudioSegment) {
    let dur = seg.last_sound_ts - seg.start_ts;
    if dur < AUDIO_MIN_DURATION_SECS {
        if let Some(id) = seg.segment_id {
            let _ = db.delete_audio_segment(id);
        }
    } else {
        match seg.segment_id {
            Some(id) => {
                let _ = db.update_audio_segment_end(id, seg.last_sound_ts);
            }
            None => {
                let _ = db.insert_audio_segment(seg.app_id, seg.start_ts, seg.last_sound_ts);
            }
        }
    }
}

fn finalize_all_audio_segments(
    db: &Database,
    active_audio: &mut HashMap<String, ActiveAudioSegment>,
) {
    let entries: Vec<ActiveAudioSegment> = active_audio.drain().map(|(_, v)| v).collect();
    for seg in entries {
        finalize_single_audio_segment(db, seg);
    }
}

fn apply_background_media_poll(
    db: &Database,
    active_media: &mut Option<ActiveMediaTrack>,
    allowed_app_keys: &HashSet<String>,
    polled: Option<media::SmtcPollResult>,
    now: i64,
) -> Option<NowPlayingInfo> {
    if allowed_app_keys.is_empty() {
        finalize_active_media(db, active_media);
        return None;
    }

    let Some(res) = polled else {
        if let Some(ref track) = *active_media {
            if now - track.last_seen_ts > MEDIA_SILENCE_GRACE_SECS {
                finalize_active_media(db, active_media);
            }
        }
        return None;
    };

    let sig = media::build_track_signature(
        &res.matched_app_key,
        &res.title,
        &res.artist,
        &res.album,
    );

    let same_track = active_media
        .as_ref()
        .map(|m| m.signature == sig)
        .unwrap_or(false);

    if same_track {
        if let Some(ref mut track) = *active_media {
            track.last_seen_ts = now;
            if track.cover_hash.is_none() && track.raw_cover_bytes.is_none() {
                if let Some(bytes) = res.thumbnail_bytes {
                    track.raw_cover_bytes = Some(bytes);
                }
            }
            if track.app_id.is_none() {
                if let Ok(Some((id, name, is_ignored))) = db.find_app_by_key(&track.app_key) {
                    if is_ignored {
                        finalize_active_media(db, active_media);
                        return None;
                    }
                    track.app_id = Some(id);
                    track.app_name = Some(name);
                }
            } else if let Some(aid) = track.app_id {
                if db.is_app_ignored(aid).unwrap_or(false) {
                    finalize_active_media(db, active_media);
                    return None;
                }
            }

            if track.last_seen_ts - track.start_ts >= MEDIA_MIN_PERSIST_SECS {
                if track.play_id.is_none()
                    || track.cover_hash.is_none() && track.raw_cover_bytes.is_some()
                    || now - track.last_db_write_ts >= WAL_FLUSH_INTERVAL_SECS
                {
                    persist_or_update_media_track(db, track, now);
                }
            }
        }
    } else {
        finalize_active_media(db, active_media);

        let (app_id, app_name, is_ignored) = match db.find_app_by_key(&res.matched_app_key) {
            Ok(Some((id, name, ignored))) => (Some(id), Some(name), ignored),
            _ => (None, None, false),
        };
        if is_ignored {
            return None;
        }

        *active_media = Some(ActiveMediaTrack {
            play_id: None,
            signature: sig,
            app_id,
            app_key: res.matched_app_key,
            app_name,
            source_app_id: res.source_app_id,
            title: res.title,
            artist: res.artist,
            album: res.album,
            cover_hash: None,
            raw_cover_bytes: res.thumbnail_bytes,
            start_ts: now,
            last_seen_ts: now,
            last_db_write_ts: now,
        });
    }

    active_media.as_ref().map(|track| {
        let cover_data_url = track
            .raw_cover_bytes
            .as_deref()
            .and_then(media_covers::bytes_to_data_url)
            .or_else(|| {
                track
                    .cover_hash
                    .as_deref()
                    .and_then(|k| media_covers::load_cover_data_url(&db.data_dir(), k))
            });
        NowPlayingInfo {
            app_id: track.app_id,
            app_key: Some(track.app_key.clone()),
            app_name: track.app_name.clone(),
            source_app_id: track.source_app_id.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            is_playing: true,
            cover_hash: track.cover_hash.clone(),
            cover_data_url,
            started_at_ts: Some(track.start_ts),
            device_id: Some("local".to_string()),
            device_name: Some("本机电脑".to_string()),
        }
    })
}

fn ensure_media_cover_saved(db: &Database, track: &mut ActiveMediaTrack) {
    if track.cover_hash.is_some() {
        return;
    }
    if let Some(ref bytes) = track.raw_cover_bytes {
        if let Ok(Some(key)) = media_covers::save_cover_bytes(&db.data_dir(), bytes) {
            track.cover_hash = Some(key);
        }
    }
}

fn persist_or_update_media_track(db: &Database, track: &mut ActiveMediaTrack, end_ts: i64) {
    ensure_media_cover_saved(db, track);
    match track.play_id {
        None => {
            if let Ok(id) = db.insert_media_play(
                track.app_id,
                &track.source_app_id,
                &track.title,
                &track.artist,
                &track.album,
                track.cover_hash.as_deref(),
                track.start_ts,
                end_ts,
            ) {
                track.play_id = Some(id);
                track.last_db_write_ts = end_ts;
            }
        }
        Some(id) => {
            if db
                .update_media_play_end(id, end_ts, track.cover_hash.as_deref())
                .is_ok()
            {
                track.last_db_write_ts = end_ts;
            }
        }
    }
}

fn finalize_active_media(db: &Database, active_media: &mut Option<ActiveMediaTrack>) {
    let Some(mut track) = active_media.take() else {
        return;
    };
    let dur = track.last_seen_ts - track.start_ts;
    if dur < MEDIA_MIN_PERSIST_SECS {
        if let Some(id) = track.play_id {
            let _ = db.delete_media_play(id);
        }
    } else {
        let last_seen = track.last_seen_ts;
        persist_or_update_media_track(db, &mut track, last_seen);
    }
}
