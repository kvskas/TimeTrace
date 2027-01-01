use timetrace_lib::tracker::win32_app::is_trackable_foreground_state;
use timetrace_lib::tracker::{
    compute_effective_idle_secs, decide_fullscreen_fallback, FallbackDecision, ForegroundKind,
    OverrideKind,
};

#[test]
fn test_trackable_foreground_window_states() {
    // Normal visible non-iconic window
    assert!(is_trackable_foreground_state(true, false, 100, 100, 1200, 800));
    // Multi-monitor negative coordinates (e.g. secondary display on the left)
    assert!(is_trackable_foreground_state(true, false, -1920, 0, 0, 1080));

    // Invisible window (e.g. hidden ConsoleWindowClass owned by OpenRGB)
    assert!(!is_trackable_foreground_state(false, false, 102, 102, 1093, 940));
    // Minimized window (iconic off-screen rect)
    assert!(!is_trackable_foreground_state(
        true,
        true,
        -25600,
        -25600,
        -25441,
        -25573
    ));
    // Invisible and minimized
    assert!(!is_trackable_foreground_state(
        false,
        true,
        -25600,
        -25600,
        -25441,
        -25573
    ));

    // Degenerate 0x0 and 1x1 helper windows
    assert!(!is_trackable_foreground_state(true, false, 0, 0, 0, 0));
    assert!(!is_trackable_foreground_state(true, false, 0, 0, 1, 1));
    assert!(!is_trackable_foreground_state(true, false, 10, 10, 11, 500));
    assert!(!is_trackable_foreground_state(true, false, 10, 10, 500, 11));

    // Reversed / invalid rect
    assert!(!is_trackable_foreground_state(true, false, 100, 100, 100, 200));
    assert!(!is_trackable_foreground_state(true, false, 200, 100, 100, 200));
}

#[test]
fn test_fullscreen_fallback_on_hidden_foreground() {
    // Hidden ghost foreground with kb/mouse active (kb_mouse_idle_secs = 0) and no gamepad:
    // still falls back to visible fullscreen app and preserves any previous active pid.
    assert_eq!(
        decide_fullscreen_fallback(
            ForegroundKind::HiddenOrInvalid,
            OverrideKind::None,
            false,
            0,
        ),
        Some(FallbackDecision {
            override_kind: OverrideKind::HiddenForeground,
            allow_silent_prev_override: true,
            use_any_prev_active_pid: true,
        })
    );

    // Hidden ghost foreground while gamepad is actively driving
    assert_eq!(
        decide_fullscreen_fallback(
            ForegroundKind::HiddenOrInvalid,
            OverrideKind::Gamepad,
            true,
            5,
        ),
        Some(FallbackDecision {
            override_kind: OverrideKind::Gamepad,
            allow_silent_prev_override: true,
            use_any_prev_active_pid: true,
        })
    );
}

#[test]
fn test_fullscreen_fallback_preserves_desktop_and_visible_apps() {
    // Intentional desktop/taskbar focus without gamepad should not be overridden
    assert_eq!(
        decide_fullscreen_fallback(
            ForegroundKind::DesktopOrShell,
            OverrideKind::None,
            false,
            0,
        ),
        None
    );

    // Desktop/taskbar focus with active gamepad overrides to fullscreen game
    assert_eq!(
        decide_fullscreen_fallback(
            ForegroundKind::DesktopOrShell,
            OverrideKind::None,
            true,
            4,
        ),
        Some(FallbackDecision {
            override_kind: OverrideKind::Gamepad,
            allow_silent_prev_override: true,
            use_any_prev_active_pid: false,
        })
    );

    // Previous HiddenForeground fallback must NOT hijack a real visible non-fullscreen window,
    // even when kb/mouse has been idle >= 3s and no gamepad is active.
    assert_eq!(
        decide_fullscreen_fallback(
            ForegroundKind::App {
                is_active_fullscreen: false,
            },
            OverrideKind::HiddenForeground,
            false,
            10,
        ),
        None
    );

    // Non-fullscreen visible app on secondary monitor with active gamepad overrides to game
    assert_eq!(
        decide_fullscreen_fallback(
            ForegroundKind::App {
                is_active_fullscreen: false,
            },
            OverrideKind::None,
            true,
            5,
        ),
        Some(FallbackDecision {
            override_kind: OverrideKind::Gamepad,
            allow_silent_prev_override: true,
            use_any_prev_active_pid: false,
        })
    );

    // Foreground app is already a monitor-filling active app: no override needed
    assert_eq!(
        decide_fullscreen_fallback(
            ForegroundKind::App {
                is_active_fullscreen: true,
            },
            OverrideKind::Gamepad,
            true,
            5,
        ),
        None
    );
}

#[test]
fn test_compute_effective_idle_secs_audio_keepalive() {
    // Active foreground audio keeps idle time at 0
    assert_eq!(compute_effective_idle_secs(1800, true, Some(2800), 2800), 0);

    // 1 second after audio stops following 1800s of passive playback:
    // effective idle should be 1s, NOT raw_idle_secs (1801s).
    assert_eq!(compute_effective_idle_secs(1801, false, Some(2800), 2801), 1);

    // Reaching 300s idle threshold after audio stopped at t=2800:
    // effective idle is clamped to 300s so rollback_end = 3100 - 300 = 2800.
    assert_eq!(compute_effective_idle_secs(2100, false, Some(2800), 3100), 300);

    // Normal input reset where raw_idle_secs < (now - last_audio_keepalive_ts) uses raw idle.
    assert_eq!(compute_effective_idle_secs(12, false, Some(2800), 2900), 12);

    // Without prior keepalive, raw_idle_secs is returned unchanged.
    assert_eq!(compute_effective_idle_secs(420, false, None, 2900), 420);
}
