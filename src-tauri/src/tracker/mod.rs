pub mod audio;
pub mod input;
pub mod power;
pub mod win32_app;

use crate::db::Database;
use crate::models::TrackingStatus;
use chrono::Utc;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Duration;

const WAL_FLUSH_INTERVAL_SECS: i64 = 30;

#[derive(Clone)]
pub struct TrackerController {
    inner: Arc<TrackerShared>,
}

struct TrackerShared {
    db: Arc<Database>,
    state: Mutex<TrackerState>,
    idle_threshold_minutes: AtomicU32,
    migration_paused: AtomicBool,
    stop_flag: AtomicBool,
    on_pause_changed: Mutex<Option<Box<dyn Fn(bool) + Send + Sync>>>,
}

struct TrackerState {
    is_paused: bool,
    resume_at_ts: Option<i64>,
    is_locked: bool,
    is_display_off: bool,
    is_suspended: bool,
    is_idle: bool,
    active: Option<ActiveSegment>,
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
                active: None,
            }),
            idle_threshold_minutes: AtomicU32::new(initial_idle_minutes.clamp(1, 60)),
            migration_paused: AtomicBool::new(false),
            stop_flag: AtomicBool::new(false),
            on_pause_changed: Mutex::new(None),
        });

        let (tx, rx) = mpsc::channel();
        power::spawn_win32_event_thread(tx);

        let worker_shared = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("timetrace-tracker".to_string())
            .spawn(move || {
                tracker_loop(worker_shared, rx);
            })
            .expect("Failed to spawn tracker thread");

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

    pub fn is_paused(&self) -> bool {
        self.inner.state.lock().is_paused
    }

    pub fn set_paused(&self, paused: bool, auto_resume_minutes: Option<u32>) {
        let now = Utc::now().timestamp();
        {
            let mut st = self.inner.state.lock();
            if paused {
                finalize_active_segment(&self.inner.db, &mut st.active, now, true);
                st.is_paused = true;
                st.resume_at_ts = auto_resume_minutes
                    .filter(|&m| m > 0)
                    .map(|m| now + (m as i64) * 60);
            } else {
                st.is_paused = false;
                st.resume_at_ts = None;
                st.is_idle = false;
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

    /// Flush current active segment end timestamp to DB so UI queries show up-to-the-second totals.
    pub fn flush_now(&self) {
        if self.inner.migration_paused.load(Ordering::Acquire) {
            return;
        }
        let now = Utc::now().timestamp();
        let mut st = self.inner.state.lock();
        if let Some(ref mut seg) = st.active {
            if now - seg.start_ts >= 1 {
                persist_or_update_segment(&self.inner.db, seg, now);
            }
        }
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

    /// Pause all DB writes and finalize current segment before data directory migration.
    pub fn begin_migration_pause(&self) {
        self.inner.migration_paused.store(true, Ordering::Release);
        let now = Utc::now().timestamp();
        let mut st = self.inner.state.lock();
        finalize_active_segment(&self.inner.db, &mut st.active, now, true);
        let _ = self.inner.db.checkpoint_truncate();
    }

    pub fn end_migration_pause(&self) {
        self.inner.migration_paused.store(false, Ordering::Release);
    }

    /// Gracefully stop tracker and flush active segment before exiting app.
    pub fn shutdown(&self) {
        self.inner.stop_flag.store(true, Ordering::Release);
        let now = Utc::now().timestamp();
        let mut st = self.inner.state.lock();
        finalize_active_segment(&self.inner.db, &mut st.active, now, true);
        let _ = self.inner.db.checkpoint_truncate();
    }

    fn notify_pause_changed(&self, paused: bool) {
        if let Some(ref cb) = *self.inner.on_pause_changed.lock() {
            cb(paused);
        }
    }
}

fn tracker_loop(shared: Arc<TrackerShared>, rx: Receiver<power::WinEvent>) {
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
            finalize_active_segment(&shared.db, &mut st.active, now, true);
        }
        power::WinEvent::SessionUnlocked => {
            st.is_locked = false;
            st.is_idle = false;
        }
        power::WinEvent::DisplayOff => {
            st.is_display_off = true;
            finalize_active_segment(&shared.db, &mut st.active, now, true);
        }
        power::WinEvent::DisplayOn => {
            st.is_display_off = false;
            st.is_idle = false;
        }
        power::WinEvent::SystemSuspend => {
            st.is_suspended = true;
            finalize_active_segment(&shared.db, &mut st.active, now, true);
        }
        power::WinEvent::SystemResume => {
            st.is_suspended = false;
            st.is_idle = false;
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

    {
        let mut st = shared.state.lock();

        // Check scheduled auto-resume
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

        if st.is_paused || st.is_locked || st.is_display_off || st.is_suspended {
            finalize_active_segment(&shared.db, &mut st.active, now, true);
            return;
        }

        // Compute idle duration from keyboard, mouse, and XInput gamepad
        let activity = input_monitor.activity();
        let raw_idle_secs = activity.effective_idle_secs();
        let threshold_secs = (shared.idle_threshold_minutes.load(Ordering::Relaxed) as u64) * 60;
        let mut audio_snap: Option<audio::ActiveAudioSnapshot> = None;

        // Check foreground-only audio keepalive when idle is growing
        let fg_playing_audio = if raw_idle_secs >= 2 {
            if let Some(ref seg) = st.active {
                audio_snap
                    .get_or_insert_with(audio::snapshot_active_audio)
                    .matches_process(seg.pid, seg.exe_path.as_deref())
            } else {
                false
            }
        } else {
            false
        };

        let effective_idle_secs = if fg_playing_audio { 0 } else { raw_idle_secs };

        if effective_idle_secs >= threshold_secs {
            if !st.is_idle {
                st.is_idle = true;
                // Roll back active segment end timestamp to last valid input moment
                let rollback_end = now - (effective_idle_secs as i64);
                finalize_active_segment(&shared.db, &mut st.active, rollback_end, true);
            }
            return;
        }

        if st.is_idle {
            st.is_idle = false;
        }

        // Inspect current foreground window and apply fullscreen fallback when needed
        let fg_res = win32_app::inspect_foreground_window();
        let prev_override = st
            .active
            .as_ref()
            .map(|a| a.override_kind)
            .unwrap_or(OverrideKind::None);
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

        let (effective_app, used_override) = match decide_fullscreen_fallback(
            fg_kind,
            prev_override,
            gamepad_only_active,
            activity.kb_mouse_idle_secs,
        ) {
            Some(decision) => {
                let prev_pid = if decision.use_any_prev_active_pid {
                    st.active.as_ref().map(|a| a.pid)
                } else {
                    st.active
                        .as_ref()
                        .filter(|a| a.override_kind == OverrideKind::Gamepad)
                        .map(|a| a.pid)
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

        match effective_app {
            None => {
                // Desktop, filtered system shell, or hidden/invalid foreground with no fullscreen fallback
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
