use std::collections::HashSet;

const KNOWN_BROWSER_TOKENS: &[&str] = &[
    "chrome",
    "msedge",
    "edge",
    "firefox",
    "brave",
    "opera",
    "vivaldi",
    "arc",
    "waterfox",
    "librewolf",
];

/// Known `(aumid_substring, app_key_stem_substring)` pairs for desktop music players.
const KNOWN_PLAYER_ALIASES: &[(&str, &str)] = &[
    ("spotify", "spotify"),
    ("cloudmusic", "cloudmusic"),
    ("netease", "cloudmusic"),
    ("qqmusic", "qqmusic"),
    ("kugou", "kugou"),
    ("kwmusic", "kwmusic"),
    ("kuwo", "kwmusic"),
    ("applemusic", "applemusic"),
    ("itunes", "itunes"),
    ("foobar2000", "foobar2000"),
    ("musicbee", "musicbee"),
    ("aimp", "aimp"),
    ("lxmusic", "lxmusic"),
    ("yesplaymusic", "yesplaymusic"),
    ("splayer", "splayer"),
    ("cider", "cider"),
    ("tidal", "tidal"),
    ("qobuz", "qobuz"),
    ("listen1", "listen1"),
    ("dopamine", "dopamine"),
    ("hyplayer", "hyplayer"),
    ("zyplayer", "zyplayer"),
    ("vlc", "vlc"),
    ("potplayer", "potplayer"),
];

#[derive(Debug, Clone)]
pub struct SmtcPollResult {
    pub source_app_id: String,
    pub matched_app_key: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    pub thumbnail_bytes: Option<Vec<u8>>,
}

fn normalize_alnum(input: &str) -> String {
    input
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn key_stem_alnum(app_key: &str) -> String {
    let stripped = app_key.strip_prefix("uwp:").unwrap_or(app_key);
    let stripped = stripped.strip_suffix(".exe").unwrap_or(stripped);
    normalize_alnum(stripped)
}

fn is_browser_source(source_lower: &str) -> bool {
    let norm = normalize_alnum(source_lower);
    KNOWN_BROWSER_TOKENS.iter().any(|tok| {
        if *tok == "arc" {
            // Avoid matching "search" / "archive"
            source_lower == "arc"
                || source_lower == "arc.exe"
                || source_lower.contains("thebrowser.arc")
                || source_lower.contains("\\arc.exe")
                || source_lower.contains("/arc.exe")
        } else if *tok == "edge" {
            source_lower.contains("msedge") || source_lower.contains("microsoftedge")
        } else {
            norm.contains(tok)
        }
    })
}

/// Match an SMTC `SourceAppUserModelId` against the user's configured music-pool allowlist.
/// Returns `Some(matched_app_key)` strictly if allowed; otherwise `None`.
pub fn match_smtc_source_to_allowed(
    source_app_id: &str,
    allowed_app_keys: &HashSet<String>,
    active_audio_app_keys: &[String],
) -> Option<String> {
    if allowed_app_keys.is_empty() {
        return None;
    }
    let trimmed = source_app_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    let source_lower = trimmed.to_lowercase();

    // 1. Exact UWP package family match (before '!')
    if let Some((family, _)) = source_lower.split_once('!') {
        let uwp_key = format!("uwp:{}", family.trim());
        if let Some(matched) = allowed_app_keys.iter().find(|k| k.to_lowercase() == uwp_key) {
            return Some(matched.clone());
        }
    }

    // 2. Direct exe filename match (when AUMID is a full path or ends with .exe)
    let file_part = source_lower
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(&source_lower);
    if file_part.ends_with(".exe") {
        if let Some(matched) = allowed_app_keys
            .iter()
            .find(|k| k.to_lowercase() == file_part)
        {
            return Some(matched.clone());
        }
    }

    let source_norm = normalize_alnum(&source_lower);
    let source_file_stem = normalize_alnum(file_part.strip_suffix(".exe").unwrap_or(file_part));

    // 3. Normalized alphanumeric match against allowed app keys
    for key in allowed_app_keys {
        let key_lower = key.to_lowercase();
        if key_lower == source_lower {
            return Some(key.clone());
        }
        let stem = key_stem_alnum(&key_lower);
        if stem.len() >= 3 && (source_file_stem == stem || source_norm.contains(&stem)) {
            return Some(key.clone());
        }
    }

    // 4. Known music player AUMID alias match
    for &(aumid_token, key_token) in KNOWN_PLAYER_ALIASES {
        if source_norm.contains(aumid_token) {
            if let Some(matched) = allowed_app_keys.iter().find(|k| {
                let stem = key_stem_alnum(&k.to_lowercase());
                stem.contains(key_token)
            }) {
                return Some(matched.clone());
            }
        }
    }

    // 5. Single active allowed audio app fallback (never used for known browsers)
    if !is_browser_source(&source_lower) {
        let mut unique_allowed_audio: Vec<String> = Vec::new();
        for ak in active_audio_app_keys {
            let ak_lower = ak.to_lowercase();
            if allowed_app_keys.iter().any(|k| k.to_lowercase() == ak_lower)
                && !unique_allowed_audio
                    .iter()
                    .any(|x| x.to_lowercase() == ak_lower)
            {
                unique_allowed_audio.push(ak.clone());
            }
        }
        if unique_allowed_audio.len() == 1 {
            return unique_allowed_audio.into_iter().next();
        }
    }

    None
}

pub fn build_track_signature(app_key: &str, title: &str, artist: &str, album: &str) -> String {
    format!(
        "{}|{}|{}|{}",
        app_key.to_lowercase(),
        title.trim(),
        artist.trim(),
        album.trim()
    )
}

/// Poll Windows SMTC for an actively playing session belonging strictly to `allowed_app_keys`.
/// Must be called on an MTA thread (the tracker worker thread).
#[cfg(windows)]
pub fn poll_smtc_playing_session(
    allowed_app_keys: &HashSet<String>,
    active_audio_app_keys: &[String],
    prev_track_signature: Option<&str>,
    prev_has_cover: bool,
) -> Option<SmtcPollResult> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
    };
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    if allowed_app_keys.is_empty() {
        return None;
    }

    let (session, source_app_id, matched_app_key) = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()?
            .get()
            .ok()?;

        // Check current session first, then scan all sessions.
        let mut chosen: Option<(GlobalSystemMediaTransportControlsSession, String, String)> =
            None;

        if let Ok(cur) = manager.GetCurrentSession() {
            if let Some((src, matched)) =
                match_playing_session(&cur, allowed_app_keys, active_audio_app_keys)
            {
                chosen = Some((cur, src, matched));
            }
        }

        if chosen.is_none() {
            if let Ok(sessions) = manager.GetSessions() {
                let count = sessions.Size().unwrap_or(0);
                for i in 0..count {
                    let Ok(sess) = sessions.GetAt(i) else {
                        continue;
                    };
                    if let Some((src, matched)) =
                        match_playing_session(&sess, allowed_app_keys, active_audio_app_keys)
                    {
                        chosen = Some((sess, src, matched));
                        break;
                    }
                }
            }
        }

        chosen?
    };

    // Only read media properties AFTER verifying the session belongs to allowed_app_keys
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = props
        .Title()
        .ok()
        .map(|h| h.to_string_lossy().trim().to_string())
        .unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let artist = props
        .Artist()
        .ok()
        .map(|h| h.to_string_lossy().trim().to_string())
        .unwrap_or_default();
    let album = props
        .AlbumTitle()
        .ok()
        .map(|h| h.to_string_lossy().trim().to_string())
        .unwrap_or_default();

    let signature = build_track_signature(&matched_app_key, &title, &artist, &album);
    let need_cover = prev_track_signature != Some(signature.as_str()) || !prev_has_cover;
    let thumbnail_bytes = if need_cover {
        read_thumbnail_bytes(&props)
    } else {
        None
    };

    Some(SmtcPollResult {
        source_app_id,
        matched_app_key,
        title,
        artist,
        album,
        is_playing: true,
        thumbnail_bytes,
    })
}

#[cfg(windows)]
fn match_playing_session(
    session: &windows::Media::Control::GlobalSystemMediaTransportControlsSession,
    allowed_app_keys: &HashSet<String>,
    active_audio_app_keys: &[String],
) -> Option<(String, String)> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus;

    let playback_info = session.GetPlaybackInfo().ok()?;
    let status = playback_info.PlaybackStatus().ok()?;
    if status != GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
        return None;
    }
    let source_app_id = session
        .SourceAppUserModelId()
        .ok()
        .map(|h| h.to_string_lossy().trim().to_string())
        .unwrap_or_default();
    let matched =
        match_smtc_source_to_allowed(&source_app_id, allowed_app_keys, active_audio_app_keys)?;
    Some((source_app_id, matched))
}

#[cfg(windows)]
fn read_thumbnail_bytes(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<Vec<u8>> {
    use windows::core::Interface;
    use windows::Storage::Streams::{DataReader, IInputStream};

    let thumb_ref = props.Thumbnail().ok()?;
    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }
    let input_stream: IInputStream = stream.cast().ok()?;
    let reader = DataReader::CreateDataReader(&input_stream).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()?;
    if loaded == 0 {
        let _ = reader.Close();
        return None;
    }
    let mut buf = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut buf).ok()?;
    let _ = reader.Close();
    Some(buf)
}

#[cfg(not(windows))]
pub fn poll_smtc_playing_session(
    _allowed_app_keys: &HashSet<String>,
    _active_audio_app_keys: &[String],
    _prev_track_signature: Option<&str>,
    _prev_has_cover: bool,
) -> Option<SmtcPollResult> {
    None
}
