use crate::db::Database;
use crate::models::{
    LanSyncStatus, NowPlayingInfo, RemoteNowPlayingPush, SyncImportResult, SyncPayload,
};
use base64::Engine;
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const DEFAULT_SYNC_PORT: u16 = 47832;
pub const DISCOVERY_UDP_PORT: u16 = 47833;
pub const DISCOVERY_PROBE_MAGIC: &str = "TIMETRACE_DISCOVER_V1";
pub const DISCOVERY_REPLY_MAGIC: &str = "TIMETRACE_HERE_V1";
pub const SYNC_PROTOCOL_VERSION: u32 = 1;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
const INITIAL_BODY_CAP: usize = 64 * 1024;
const MAX_CONCURRENT_CONNECTIONS: usize = 12;
const REQUEST_DEADLINE: Duration = Duration::from_secs(15);

struct ConnectionGuard {
    counter: Arc<AtomicUsize>,
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::AcqRel);
    }
}

fn try_acquire_connection(counter: &Arc<AtomicUsize>) -> Option<ConnectionGuard> {
    let mut cur = counter.load(Ordering::Acquire);
    while cur < MAX_CONCURRENT_CONNECTIONS {
        match counter.compare_exchange_weak(
            cur,
            cur + 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => {
                return Some(ConnectionGuard {
                    counter: Arc::clone(counter),
                });
            }
            Err(actual) => cur = actual,
        }
    }
    None
}

pub fn is_allowed_sync_peer_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                v4.is_loopback() || v4.is_private() || v4.is_link_local()
            } else {
                let first = v6.segments()[0];
                v6.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
            }
        }
    }
}

type SyncCallback = Arc<dyn Fn(&SyncImportResult) + Send + Sync + 'static>;
type NowPlayingCallback = Arc<dyn Fn(Option<NowPlayingInfo>) + Send + Sync + 'static>;

const REMOTE_NOW_PLAYING_TTL_SECS: i64 = 45;

type RemoteNowPlayingMap = HashMap<String, (NowPlayingInfo, i64)>;

fn prune_and_pick_latest(
    map: &mut RemoteNowPlayingMap,
    now: i64,
    device_filter: Option<&str>,
) -> Option<NowPlayingInfo> {
    map.retain(|_, (_, updated_at)| now - *updated_at <= REMOTE_NOW_PLAYING_TTL_SECS);
    let filter = device_filter
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");
    if let Some(target_id) = filter {
        return map.get(target_id).map(|(info, _)| info.clone());
    }
    map.iter()
        .max_by(|(id_a, (_, ts_a)), (id_b, (_, ts_b))| ts_a.cmp(ts_b).then_with(|| id_a.cmp(id_b)))
        .map(|(_, (info, _))| info.clone())
}

struct RunningServer {
    port: u16,
    selected_ip: Option<String>,
    stop_flag: Arc<AtomicBool>,
    active_conns: Arc<AtomicUsize>,
    handle: Option<JoinHandle<()>>,
    discovery_handle: Option<JoinHandle<()>>,
}

struct LastSyncMeta {
    ts: Option<i64>,
    device_name: Option<String>,
}

pub struct LanSyncController {
    db: Arc<Database>,
    lifecycle_lock: Mutex<()>,
    server: Mutex<Option<RunningServer>>,
    last_sync: Arc<Mutex<LastSyncMeta>>,
    remote_now_playing: Arc<Mutex<RemoteNowPlayingMap>>,
    on_sync_completed: Mutex<Option<SyncCallback>>,
    on_now_playing_updated: Mutex<Option<NowPlayingCallback>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CoverCheckRequest {
    hashes: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CoverCheckResponse {
    missing: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PingResponse {
    ok: bool,
    protocol_version: u32,
    app_version: &'static str,
    host_name: String,
    server_ts: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ErrorResponse {
    error: String,
}

impl LanSyncController {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            lifecycle_lock: Mutex::new(()),
            server: Mutex::new(None),
            last_sync: Arc::new(Mutex::new(LastSyncMeta {
                ts: None,
                device_name: None,
            })),
            remote_now_playing: Arc::new(Mutex::new(HashMap::new())),
            on_sync_completed: Mutex::new(None),
            on_now_playing_updated: Mutex::new(None),
        }
    }

    pub fn set_on_sync_completed<F>(&self, cb: F)
    where
        F: Fn(&SyncImportResult) + Send + Sync + 'static,
    {
        *self.on_sync_completed.lock() = Some(Arc::new(cb));
    }

    pub fn set_on_now_playing_updated<F>(&self, cb: F)
    where
        F: Fn(Option<NowPlayingInfo>) + Send + Sync + 'static,
    {
        *self.on_now_playing_updated.lock() = Some(Arc::new(cb));
    }

    pub fn running_config(&self) -> Option<(u16, Option<String>)> {
        self.server
            .lock()
            .as_ref()
            .map(|r| (r.port, r.selected_ip.clone()))
    }

    pub fn clear_remote_now_playing(&self) {
        self.remote_now_playing.lock().clear();
        let cb = self.on_now_playing_updated.lock().clone();
        if let Some(ref f) = cb {
            f(None);
        }
    }

    pub fn clear_remote_now_playing_for_device(&self, device_id: &str) {
        let trimmed = device_id.trim();
        if trimmed.is_empty() {
            return;
        }
        let next_opt = {
            let mut guard = self.remote_now_playing.lock();
            if guard.remove(trimmed).is_some() {
                Some(prune_and_pick_latest(&mut guard, Utc::now().timestamp(), None))
            } else {
                None
            }
        };
        if let Some(next) = next_opt {
            let cb = self.on_now_playing_updated.lock().clone();
            if let Some(ref f) = cb {
                f(next);
            }
        }
    }

    pub fn active_cover_hash(&self) -> Option<String> {
        self.current_remote_now_playing(None)
            .and_then(|np| np.cover_hash)
    }

    pub fn active_cover_hashes(&self) -> Vec<String> {
        let now = Utc::now().timestamp();
        let mut guard = self.remote_now_playing.lock();
        guard.retain(|_, (_, updated_at)| now - *updated_at <= REMOTE_NOW_PLAYING_TTL_SECS);
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (info, _) in guard.values() {
            if let Some(ref hash) = info.cover_hash {
                let clean = hash.trim().to_lowercase();
                if !clean.is_empty() && seen.insert(clean.clone()) {
                    out.push(clean);
                }
            }
        }
        out
    }

    pub fn current_remote_now_playing(&self, device_filter: Option<&str>) -> Option<NowPlayingInfo> {
        let mut guard = self.remote_now_playing.lock();
        prune_and_pick_latest(&mut guard, Utc::now().timestamp(), device_filter)
    }

    pub fn status(&self) -> Result<LanSyncStatus, String> {
        let token = self.db.get_or_create_sync_token()?;
        let auto_start = self.db.get_lan_sync_auto_start().unwrap_or(false);
        let lan_ips = detect_lan_ipv4s();
        let server_guard = self.server.lock();
        let last = self.last_sync.lock();

        if let Some(ref running) = *server_guard {
            let selected_ip = running
                .selected_ip
                .clone()
                .filter(|ip| !ip.trim().is_empty())
                .or_else(|| lan_ips.first().cloned());
            let pairing_uri = selected_ip
                .as_deref()
                .map(|ip| build_pairing_uri(ip, running.port, &token, &local_host_name()));
            Ok(LanSyncStatus {
                running: true,
                auto_start,
                port: Some(running.port),
                lan_ips,
                selected_ip,
                token,
                pairing_uri,
                last_sync_ts: last.ts,
                last_sync_device_name: last.device_name.clone(),
            })
        } else {
            let selected_ip = lan_ips.first().cloned();
            Ok(LanSyncStatus {
                running: false,
                auto_start,
                port: None,
                lan_ips,
                selected_ip,
                token,
                pairing_uri: None,
                last_sync_ts: last.ts,
                last_sync_device_name: last.device_name.clone(),
            })
        }
    }

    pub fn start(
        &self,
        preferred_port: Option<u16>,
        selected_ip: Option<String>,
    ) -> Result<LanSyncStatus, String> {
        let _life = self.lifecycle_lock.lock();
        let cleaned_ip = selected_ip
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        {
            let mut guard = self.server.lock();
            if let Some(ref mut running) = *guard {
                if let Some(ip) = cleaned_ip {
                    running.selected_ip = Some(ip);
                }
                drop(guard);
                return self.status();
            }
        }

        let start_port = preferred_port.unwrap_or(DEFAULT_SYNC_PORT);
        let mut bound: Option<(TcpListener, u16)> = None;
        for offset in 0..=20u16 {
            let candidate = start_port.saturating_add(offset);
            if let Ok(listener) = TcpListener::bind(("0.0.0.0", candidate)) {
                bound = Some((listener, candidate));
                break;
            }
        }
        let (listener, port) = bound.ok_or_else(|| {
            format!(
                "无法绑定局域网同步端口（已尝试 {} – {}）",
                start_port,
                start_port.saturating_add(20)
            )
        })?;

        self.spawn_listener(listener, port, cleaned_ip)?;
        self.status()
    }

    /// Bind on an explicit address (e.g. `127.0.0.1:0` in tests).
    pub fn start_bound_for_test(&self, bind_addr: &str) -> Result<u16, String> {
        let _life = self.lifecycle_lock.lock();
        self.stop_inner();
        let listener =
            TcpListener::bind(bind_addr).map_err(|e| format!("Bind failed: {}", e))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("local_addr failed: {}", e))?
            .port();
        self.spawn_listener(listener, port, Some("127.0.0.1".to_string()))?;
        Ok(port)
    }

    fn spawn_listener(
        &self,
        listener: TcpListener,
        port: u16,
        selected_ip: Option<String>,
    ) -> Result<(), String> {
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("设置非阻塞监听失败: {}", e))?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_for_thread = Arc::clone(&stop_flag);
        let active_conns = Arc::new(AtomicUsize::new(0));
        let active_conns_for_thread = Arc::clone(&active_conns);
        let db = Arc::clone(&self.db);
        let last_sync = Arc::clone(&self.last_sync);
        let remote_np = Arc::clone(&self.remote_now_playing);
        let callback = self.on_sync_completed.lock().clone();
        let np_callback = self.on_now_playing_updated.lock().clone();

        let handle = thread::Builder::new()
            .name(format!("timetrace-sync-{}", port))
            .spawn(move || {
                while !stop_for_thread.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, peer)) => {
                            if !is_allowed_sync_peer_ip(peer.ip()) {
                                continue;
                            }
                            let Some(guard) = try_acquire_connection(&active_conns_for_thread) else {
                                let _ = stream.set_nonblocking(false);
                                let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
                                write_json_error(&mut stream, 503, "同步连接数已达上限，请稍后重试");
                                continue;
                            };
                            let db_c = Arc::clone(&db);
                            let last_c = Arc::clone(&last_sync);
                            let np_c = Arc::clone(&remote_np);
                            let cb_c = callback.clone();
                            let np_cb_c = np_callback.clone();
                            let _ = thread::spawn(move || {
                                let _conn_guard = guard;
                                handle_connection(stream, db_c, last_c, np_c, cb_c, np_cb_c);
                            });
                        }
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(80));
                        }
                        Err(_) => {
                            thread::sleep(Duration::from_millis(120));
                        }
                    }
                }
            })
            .map_err(|e| format!("启动局域网同步线程失败: {}", e))?;

        let discovery_handle = match UdpSocket::bind(("0.0.0.0", DISCOVERY_UDP_PORT)) {
            Ok(sock) => match spawn_discovery_responder(sock, port, Arc::clone(&stop_flag)) {
                Ok(dh) => Some(dh),
                Err(err) => {
                    log::warn!("Failed to spawn UDP discovery responder: {}", err);
                    None
                }
            },
            Err(err) => {
                log::warn!(
                    "Failed to bind UDP discovery port {}: {}",
                    DISCOVERY_UDP_PORT,
                    err
                );
                None
            }
        };

        let mut guard = self.server.lock();
        *guard = Some(RunningServer {
            port,
            selected_ip,
            stop_flag,
            active_conns,
            handle: Some(handle),
            discovery_handle,
        });
        Ok(())
    }

    fn stop_inner(&self) {
        let running = self.server.lock().take();
        if let Some(mut r) = running {
            r.stop_flag.store(true, Ordering::Relaxed);
            if let Some(h) = r.handle.take() {
                let _ = h.join();
            }
            if let Some(dh) = r.discovery_handle.take() {
                let _ = dh.join();
            }
            let wait_deadline = Instant::now() + Duration::from_millis(500);
            while r.active_conns.load(Ordering::Acquire) > 0 && Instant::now() < wait_deadline {
                thread::sleep(Duration::from_millis(20));
            }
        }
        self.clear_remote_now_playing();
    }

    pub fn stop(&self) {
        let _life = self.lifecycle_lock.lock();
        self.stop_inner();
    }

    pub fn shutdown(&self) {
        self.stop();
    }

    pub fn record_sync_result(&self, res: &SyncImportResult) {
        let mut last = self.last_sync.lock();
        last.ts = Some(res.synced_at_ts);
        last.device_name = Some(res.device_name.clone());
    }
}

fn handle_connection(
    mut stream: TcpStream,
    db: Arc<Database>,
    last_sync: Arc<Mutex<LastSyncMeta>>,
    remote_now_playing: Arc<Mutex<RemoteNowPlayingMap>>,
    on_sync_completed: Option<SyncCallback>,
    on_now_playing_updated: Option<NowPlayingCallback>,
) {
    let deadline = Instant::now() + REQUEST_DEADLINE;
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(REQUEST_DEADLINE));
    let _ = stream.set_write_timeout(Some(REQUEST_DEADLINE));

    let headers = match read_http_headers(&mut stream, deadline) {
        Ok(h) => h,
        Err((code, msg)) => {
            write_json_error(&mut stream, code, &msg);
            return;
        }
    };

    // Constant-time bearer token check BEFORE inspecting/allocating/reading request body
    let expected_token = match db.get_or_create_sync_token() {
        Ok(t) => t,
        Err(e) => {
            write_json_error(&mut stream, 500, &e);
            return;
        }
    };
    let provided = headers
        .authorization
        .as_deref()
        .and_then(|v| {
            let trimmed = v.trim();
            if trimmed.len() > 7 && trimmed[..7].eq_ignore_ascii_case("bearer ") {
                Some(trimmed[7..].trim())
            } else {
                None
            }
        })
        .unwrap_or("");

    if !constant_time_eq(provided.as_bytes(), expected_token.as_bytes()) {
        write_json_error(&mut stream, 401, "未授权：配对密钥无效或已重置");
        return;
    }

    let path = headers.path.split('?').next().unwrap_or(&headers.path);
    if headers.method == "POST" && path == "/api/v1/sync/categories/push" {
        write_json_error(&mut stream, 405, "分类仅支持在 PC 端编辑，已禁用移动端回写接口");
        return;
    }

    let body = match read_http_body(
        &mut stream,
        headers.content_length,
        headers.leftover_body,
        deadline,
    ) {
        Ok(b) => b,
        Err((code, msg)) => {
            write_json_error(&mut stream, code, &msg);
            return;
        }
    };

    let req = ParsedRequest {
        method: headers.method,
        path: headers.path,
        body,
    };

    let path = req.path.split('?').next().unwrap_or(&req.path);
    match (req.method.as_str(), path) {
        ("GET", "/api/v1/ping") => {
            let resp = PingResponse {
                ok: true,
                protocol_version: SYNC_PROTOCOL_VERSION,
                app_version: env!("CARGO_PKG_VERSION"),
                host_name: local_host_name(),
                server_ts: chrono::Utc::now().timestamp(),
            };
            write_json_ok(&mut stream, &resp);
        }
        ("POST", "/api/v1/sync/covers/check") => {
            let parsed: CoverCheckRequest = match serde_json::from_slice(&req.body) {
                Ok(v) => v,
                Err(e) => {
                    write_json_error(&mut stream, 400, &format!("请求 JSON 无效: {}", e));
                    return;
                }
            };
            let missing = db.check_missing_covers(&parsed.hashes);
            write_json_ok(&mut stream, &CoverCheckResponse { missing });
        }
        ("POST", "/api/v1/sync/push") => {
            let payload: SyncPayload = match serde_json::from_slice(&req.body) {
                Ok(v) => v,
                Err(e) => {
                    write_json_error(&mut stream, 400, &format!("同步包 JSON 无效: {}", e));
                    return;
                }
            };
            match db.import_device_sync_payload_deferred_dedup(&payload) {
                Ok((result, superseded_covers)) => {
                    {
                        let mut last = last_sync.lock();
                        last.ts = Some(result.synced_at_ts);
                        last.device_name = Some(result.device_name.clone());
                    }
                    if result.saved_covers > 0 || !superseded_covers.is_empty() {
                        let now = Utc::now().timestamp();
                        let protected: Vec<String> = {
                            let mut guard = remote_now_playing.lock();
                            guard.retain(|_, (_, ts)| now - *ts <= REMOTE_NOW_PLAYING_TTL_SECS);
                            guard
                                .values()
                                .filter_map(|(info, _)| info.cover_hash.clone())
                                .collect()
                        };
                        let db_bg = Arc::clone(&db);
                        let _ = thread::Builder::new()
                            .name("timetrace-cover-dedup".to_string())
                            .spawn(move || {
                                let _ = db_bg.deduplicate_media_covers_with_unlinked(
                                    &protected,
                                    &superseded_covers,
                                );
                            });
                    }
                    if let Some(ref cb) = on_sync_completed {
                        cb(&result);
                    }
                    write_json_ok(&mut stream, &result);
                }
                Err(e) => {
                    write_json_error(&mut stream, 400, &e);
                }
            }
        }
        ("POST", "/api/v1/now-playing") => {
            let push: RemoteNowPlayingPush = match serde_json::from_slice(&req.body) {
                Ok(v) => v,
                Err(e) => {
                    write_json_error(&mut stream, 400, &format!("正在播放 JSON 无效: {}", e));
                    return;
                }
            };
            let title = push.title.trim().to_string();
            let device_id = push.device_id.trim().to_string();
            if !push.is_playing || title.is_empty() || device_id.is_empty() {
                let next_opt = if !device_id.is_empty() {
                    let mut guard = remote_now_playing.lock();
                    if guard.remove(device_id.as_str()).is_some() {
                        Some(prune_and_pick_latest(&mut guard, Utc::now().timestamp(), None))
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(next) = next_opt {
                    if let Some(ref cb) = on_now_playing_updated {
                        cb(next);
                    }
                }
                write_json_ok(&mut stream, &serde_json::json!({ "ok": true }));
                return;
            }
            let data_dir = db.data_dir();
            let mut resolved_cover_hash = push
                .cover_hash
                .as_deref()
                .map(|s| s.trim().to_lowercase())
                .filter(|s| crate::media_covers::validate_cover_key(s));
            if let Some(ref b64_raw) = push.cover_base64 {
                let raw_b64 = b64_raw
                    .trim()
                    .split_once(";base64,")
                    .map(|(_, rest)| rest)
                    .unwrap_or(b64_raw.trim());
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(raw_b64) {
                    if let Ok(Some(saved_key)) =
                        crate::media_covers::save_cover_bytes(&data_dir, &bytes)
                    {
                        resolved_cover_hash = Some(saved_key);
                    }
                }
            }
            let cover_data_url = resolved_cover_hash
                .as_deref()
                .and_then(|k| crate::media_covers::load_cover_data_url(&data_dir, k));
            let pkg = push.package_name.trim().to_string();
            let app_key = if pkg.is_empty() {
                None
            } else {
                Some(if pkg.starts_with("android:") {
                    pkg.clone()
                } else {
                    format!("android:{}", pkg)
                })
            };
            let app_id = app_key
                .as_deref()
                .and_then(|k| db.find_app_id_by_key(k).ok().flatten());
            let device_name = if push.device_name.trim().is_empty() {
                device_id.clone()
            } else {
                push.device_name.trim().to_string()
            };
            let app_name = if push.app_name.trim().is_empty() {
                pkg.clone()
            } else {
                push.app_name.trim().to_string()
            };
            let info = NowPlayingInfo {
                app_id,
                app_key,
                app_name: if app_name.is_empty() {
                    None
                } else {
                    Some(app_name)
                },
                source_app_id: pkg,
                title,
                artist: push.artist.trim().to_string(),
                album: push.album.trim().to_string(),
                is_playing: true,
                cover_hash: resolved_cover_hash,
                cover_data_url,
                started_at_ts: push.started_at_ts,
                device_id: Some(device_id.clone()),
                device_name: Some(device_name),
            };
            {
                let now = Utc::now().timestamp();
                let mut guard = remote_now_playing.lock();
                guard.retain(|_, (_, updated_at)| now - *updated_at <= REMOTE_NOW_PLAYING_TTL_SECS);
                guard.insert(device_id, (info.clone(), now));
            }
            if let Some(ref cb) = on_now_playing_updated {
                cb(Some(info));
            }
            write_json_ok(&mut stream, &serde_json::json!({ "ok": true }));
        }
        ("GET", "/api/v1/sync/categories") => match db.get_sync_categories_snapshot() {
            Ok(snapshot) => write_json_ok(&mut stream, &snapshot),
            Err(e) => write_json_error(&mut stream, 500, &e),
        },
        _ => {
            write_json_error(&mut stream, 404, "接口不存在");
        }
    }
}

struct ParsedHeaders {
    method: String,
    path: String,
    authorization: Option<String>,
    content_length: usize,
    leftover_body: Vec<u8>,
}

struct ParsedRequest {
    method: String,
    path: String,
    body: Vec<u8>,
}

fn remaining_read_timeout(deadline: Instant) -> Result<Duration, (u16, String)> {
    let now = Instant::now();
    if now >= deadline {
        return Err((408, "请求超时".to_string()));
    }
    Ok(deadline.saturating_duration_since(now))
}

fn read_http_headers(stream: &mut TcpStream, deadline: Instant) -> Result<ParsedHeaders, (u16, String)> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end;

    loop {
        let remaining = remaining_read_timeout(deadline)?;
        let _ = stream.set_read_timeout(Some(remaining));
        let n = match stream.read(&mut chunk) {
            Ok(n) => n,
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(ref e)
                if e.kind() == std::io::ErrorKind::TimedOut
                    || e.kind() == std::io::ErrorKind::WouldBlock =>
            {
                return Err((408, "读取请求头超时".to_string()));
            }
            Err(_) => return Err((400, "读取请求失败或已超时".to_string())),
        };
        if n == 0 {
            return Err((400, "空请求".to_string()));
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = find_header_end(&buf) {
            header_end = pos;
            break;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err((431, "请求头过大".to_string()));
        }
    }

    let header_str = std::str::from_utf8(&buf[..header_end])
        .map_err(|_| (400, "请求头编码无效".to_string()))?;
    let mut lines = header_str.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| (400, "缺少请求行".to_string()))?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| (400, "缺少 HTTP 方法".to_string()))?
        .to_ascii_uppercase();
    let path = parts
        .next()
        .ok_or_else(|| (400, "缺少请求路径".to_string()))?
        .to_string();

    let mut authorization: Option<String> = None;
    let mut content_length: usize = 0;

    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("authorization") {
                authorization = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("content-length") {
                content_length = val
                    .parse::<usize>()
                    .map_err(|_| (400, "Content-Length 无效".to_string()))?;
            }
        }
    }

    let body_start = header_end + 4;
    let leftover_body = if body_start < buf.len() {
        buf[body_start..].to_vec()
    } else {
        Vec::new()
    };

    Ok(ParsedHeaders {
        method,
        path,
        authorization,
        content_length,
        leftover_body,
    })
}

fn read_http_body(
    stream: &mut TcpStream,
    content_length: usize,
    leftover: Vec<u8>,
    deadline: Instant,
) -> Result<Vec<u8>, (u16, String)> {
    if content_length > MAX_BODY_BYTES {
        return Err((413, "同步请求体超过 16 MB 限制，请分批上传".to_string()));
    }
    if content_length == 0 {
        return Ok(Vec::new());
    }

    let mut body = Vec::with_capacity(content_length.min(INITIAL_BODY_CAP));
    if !leftover.is_empty() {
        let take = leftover.len().min(content_length);
        body.extend_from_slice(&leftover[..take]);
    }

    let mut chunk = [0u8; 8192];
    while body.len() < content_length {
        let remaining = remaining_read_timeout(deadline)?;
        let _ = stream.set_read_timeout(Some(remaining));
        let need = (content_length - body.len()).min(chunk.len());
        let n = match stream.read(&mut chunk[..need]) {
            Ok(n) => n,
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(ref e)
                if e.kind() == std::io::ErrorKind::TimedOut
                    || e.kind() == std::io::ErrorKind::WouldBlock =>
            {
                return Err((408, "读取请求体超时".to_string()));
            }
            Err(_) => return Err((400, "读取请求体中断或超时".to_string())),
        };
        if n == 0 {
            return Err((400, "请求体长度不足".to_string()));
        }
        body.extend_from_slice(&chunk[..n]);
    }

    Ok(body)
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn write_json_ok<T: Serialize>(stream: &mut TcpStream, body: &T) {
    let payload = serde_json::to_vec(body).unwrap_or_else(|_| b"{}".to_vec());
    write_http_response(stream, 200, "OK", &payload);
}

fn write_json_error(stream: &mut TcpStream, status: u16, message: &str) {
    let reason = match status {
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    };
    let payload = serde_json::to_vec(&ErrorResponse {
        error: message.to_string(),
    })
    .unwrap_or_else(|_| b"{\"error\":\"internal error\"}".to_vec());
    write_http_response(stream, status, reason, &payload);
}

fn write_http_response(stream: &mut TcpStream, status: u16, reason: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        status,
        reason,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

pub fn local_host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "TimeTrace-PC".to_string())
}

fn is_usable_lan_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    if ip.is_loopback() || ip.is_unspecified() || ip.is_link_local() || ip.is_multicast() {
        return false;
    }
    // Exclude Clash/Mihomo fake-IP benchmark range (198.18.0.0/15)
    if o[0] == 198 && (o[1] == 18 || o[1] == 19) {
        return false;
    }
    ip.is_private()
}

fn lan_ip_rank(ip: Ipv4Addr) -> u8 {
    let o = ip.octets();
    if o[0] == 192 && o[1] == 168 {
        0
    } else if o[0] == 10 {
        1
    } else if o[0] == 172 && (16..=31).contains(&o[1]) {
        2
    } else {
        3
    }
}

pub fn detect_lan_ipv4s() -> Vec<String> {
    let mut seen: HashSet<Ipv4Addr> = HashSet::new();

    // Probe local routing table via unconnected/zero-packet UDP connect
    for target in [
        "192.168.31.1:80",
        "192.168.1.1:80",
        "192.168.0.1:80",
        "10.0.0.1:80",
        "172.16.0.1:80",
        "8.8.8.8:80",
    ] {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(target).is_ok() {
                if let Ok(local) = sock.local_addr() {
                    if let std::net::IpAddr::V4(v4) = local.ip() {
                        if is_usable_lan_ipv4(v4) {
                            seen.insert(v4);
                        }
                    }
                }
            }
        }
    }

    // Also resolve local hostname to pick up secondary NICs (e.g. Ethernet + Wi-Fi)
    let host = local_host_name();
    if let Ok(addrs) = format!("{}:0", host).to_socket_addrs() {
        for addr in addrs {
            if let std::net::IpAddr::V4(v4) = addr.ip() {
                if is_usable_lan_ipv4(v4) {
                    seen.insert(v4);
                }
            }
        }
    }

    let mut list: Vec<Ipv4Addr> = seen.into_iter().collect();
    list.sort_by_key(|ip| (lan_ip_rank(*ip), *ip));
    list.into_iter().map(|ip| ip.to_string()).collect()
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DiscoveryReply {
    magic: &'static str,
    protocol_version: u32,
    port: u16,
    host_name: String,
    lan_ips: Vec<String>,
}

/// Spawn a lightweight UDP discovery responder that replies to `TIMETRACE_DISCOVER_V1` probes.
/// Intentionally excludes the pairing token to avoid leaking credentials over LAN broadcast.
pub fn spawn_discovery_responder(
    socket: UdpSocket,
    http_port: u16,
    stop_flag: Arc<AtomicBool>,
) -> Result<JoinHandle<()>, String> {
    socket
        .set_nonblocking(true)
        .map_err(|e| format!("设置 UDP 非阻塞失败: {}", e))?;

    thread::Builder::new()
        .name(format!("timetrace-udp-{}", http_port))
        .spawn(move || {
            let mut buf = [0u8; 512];
            while !stop_flag.load(Ordering::Relaxed) {
                match socket.recv_from(&mut buf) {
                    Ok((len, peer)) => {
                        if !is_allowed_sync_peer_ip(peer.ip()) {
                            continue;
                        }
                        if let Ok(msg) = std::str::from_utf8(&buf[..len]) {
                            if msg.trim().starts_with(DISCOVERY_PROBE_MAGIC) {
                                let reply = DiscoveryReply {
                                    magic: DISCOVERY_REPLY_MAGIC,
                                    protocol_version: SYNC_PROTOCOL_VERSION,
                                    port: http_port,
                                    host_name: local_host_name(),
                                    lan_ips: detect_lan_ipv4s(),
                                };
                                if let Ok(bytes) = serde_json::to_vec(&reply) {
                                    let _ = socket.send_to(&bytes, peer);
                                }
                            }
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(100));
                    }
                    Err(_) => {
                        thread::sleep(Duration::from_millis(150));
                    }
                }
            }
        })
        .map_err(|e| format!("启动 UDP 自动发现线程失败: {}", e))
}

pub fn build_pairing_uri(host: &str, port: u16, token: &str, name: &str) -> String {
    format!(
        "timetrace://pair?v={}&host={}&port={}&token={}&name={}",
        SYNC_PROTOCOL_VERSION,
        percent_encode(host),
        port,
        percent_encode(token),
        percent_encode(name)
    )
}
