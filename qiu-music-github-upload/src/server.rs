//! HTTP 服务：路由、API 处理与后台启动入口。
//! CLI 模式（`melody`）与桌面端（Tauri）共用这一层。

use crate::audio_out;
use crate::favorites;
use crate::playlists;
use crate::recommend::{Feedback, SharedRecommender};
use crate::{lx_engine, music, recommend, web_assets};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        DefaultBodyLimit, Query, State,
    },
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

/// 内置的洛雪标准音源脚本（可在设置里替换为自己的脚本）
const DEFAULT_SCRIPT: &str = include_str!("../sources/melody-source.js");
/// 自定义音源脚本大小上限
const MAX_SCRIPT_LEN: usize = 2 * 1024 * 1024;

#[derive(Clone)]
pub struct AppState {
    recommender: Arc<SharedRecommender>,
    script: Arc<Mutex<String>>,
    declared: Arc<Mutex<Vec<String>>>,
    custom_script: Arc<AtomicBool>,
    started_at: SystemTime,
}

fn source_file() -> std::path::PathBuf {
    favorites::data_dir().join("source.js")
}

fn builtin_declared() -> Vec<String> {
    static BUILTIN: OnceLock<Vec<String>> = OnceLock::new();
    BUILTIN
        .get_or_init(|| lx_engine::declared_sources(DEFAULT_SCRIPT))
        .clone()
}

/// 启动时载入音源脚本：优先使用数据目录里保存的自定义脚本，无效则回退内置脚本
fn load_script() -> (String, Vec<String>, bool) {
    if let Ok(s) = std::fs::read_to_string(source_file()) {
        let d = lx_engine::declared_sources(&s);
        if !d.is_empty() {
            return (s, d, true);
        }
    }
    (DEFAULT_SCRIPT.to_string(), builtin_declared(), false)
}

impl AppState {
    /// 创建状态并在后台预热推荐池（不阻塞调用方）
    pub fn new() -> Self {
        // v1.8：收藏并入「我喜欢的音乐」普通歌单，歌单页不再有特殊文件夹
        playlists::migrate_favorites();
        let (script, declared, custom) = load_script();
        tracing::info!(
            "洛雪音源脚本已加载（自定义={custom}），声明的源: {:?}",
            declared
        );

        let recommender = Arc::new(SharedRecommender::new(
            recommend::Recommender::with_persistence(),
        ));
        {
            let bg = Arc::clone(&recommender);
            std::thread::spawn(move || match bg.lock() {
                Ok(mut r) => {
                    r.warmup(5);
                    tracing::info!("推荐候选池已建立: {} 首曲目", r.pool_size());
                }
                Err(e) => tracing::warn!("推荐池预热失败: {}", e),
            });
        }

        Self {
            recommender,
            script: Arc::new(Mutex::new(script)),
            declared: Arc::new(Mutex::new(declared)),
            custom_script: Arc::new(AtomicBool::new(custom)),
            started_at: SystemTime::now(),
        }
    }

    fn script(&self) -> String {
        self.script
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| DEFAULT_SCRIPT.to_string())
    }

    fn declared(&self) -> Vec<String> {
        self.declared.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

// ---------- 桌面歌词：跨窗口状态与桌面端回调 ----------

/// 桌面端注册的歌词窗口控制动作
#[derive(Clone, Copy, Debug)]
pub enum LyricsAction {
    Show,
    Hide,
    SetLocked(bool),
}

type LyricsHandler = Arc<dyn Fn(LyricsAction) + Send + Sync>;

static LYRICS_HANDLER: OnceLock<Mutex<Option<LyricsHandler>>> = OnceLock::new();
static LYRICS_OPEN: AtomicBool = AtomicBool::new(false);
static LYRICS_LOCKED: AtomicBool = AtomicBool::new(false);
static LYRICS_STATE: OnceLock<Mutex<Value>> = OnceLock::new();
/// 前端是否已经真正加载并运行（桌面端看门狗用它判断窗口是否白屏）
static CLIENT_READY: AtomicBool = AtomicBool::new(false);

/// 桌面端看门狗查询：主窗口里的前端是否已经成功加载并向后端报到
pub fn client_ready() -> bool {
    CLIENT_READY.load(Ordering::Relaxed)
}

fn lyrics_state_store() -> &'static Mutex<Value> {
    LYRICS_STATE.get_or_init(|| Mutex::new(json!({})))
}

/// 桌面端启动时注册：收到开关/锁定请求后在主线程创建或关闭歌词悬浮窗
pub fn set_lyrics_handler(handler: LyricsHandler) {
    if let Ok(mut g) = LYRICS_HANDLER.get_or_init(|| Mutex::new(None)).lock() {
        *g = Some(handler);
    }
}

fn lyrics_handler() -> Option<LyricsHandler> {
    LYRICS_HANDLER
        .get()
        .and_then(|m| m.lock().ok())
        .and_then(|g| g.clone())
}

fn call_lyrics_handler(action: LyricsAction) {
    if let Some(h) = lyrics_handler() {
        h(action);
    }
}

/// 桌面歌词窗口当前是否处于鼠标穿透（锁定）状态
pub fn lyrics_locked() -> bool {
    LYRICS_LOCKED.load(Ordering::Relaxed)
}

/// 歌词悬浮窗内点击锁定时更新共享状态，并持久化（重启后仍保持锁定）
pub fn set_lyrics_locked(locked: bool) {
    LYRICS_LOCKED.store(locked, Ordering::Relaxed);
    save_lyrics_win();
}

/// 悬浮窗被关闭（用户点关闭或系统关闭）时同步状态。
/// 注意：应用退出时系统也会销毁歌词窗，这里不写盘，保留上次用户设置，下次启动自动恢复。
pub fn notify_lyrics_closed() {
    LYRICS_OPEN.store(false, Ordering::Relaxed);
    LYRICS_LOCKED.store(false, Ordering::Relaxed);
}

/// 悬浮窗内点「关闭歌词」只隐藏窗口（保留位置与已加载的页面），同步开放状态并持久化
pub fn set_lyrics_open(open: bool) {
    LYRICS_OPEN.store(open, Ordering::Relaxed);
    if !open {
        LYRICS_LOCKED.store(false, Ordering::Relaxed);
    }
    save_lyrics_win();
}

/// 桌面歌词窗口开关/锁定状态保存文件（跨重启保留）
fn lyrics_win_file() -> std::path::PathBuf {
    favorites::data_dir().join("lyrics_win.json")
}

fn save_lyrics_win() {
    let v = json!({
        "open": LYRICS_OPEN.load(Ordering::Relaxed),
        "locked": LYRICS_LOCKED.load(Ordering::Relaxed)
    });
    let _ = write_json_file(&lyrics_win_file(), &v);
}

/// 启动时从磁盘恢复上次的桌面歌词显示/锁定状态
fn init_lyrics_window_state() {
    if let Some(v) = read_json_file(&lyrics_win_file()) {
        let open = v.get("open").and_then(Value::as_bool).unwrap_or(false);
        let locked = v.get("locked").and_then(Value::as_bool).unwrap_or(false);
        LYRICS_OPEN.store(open, Ordering::Relaxed);
        LYRICS_LOCKED.store(open && locked, Ordering::Relaxed);
    }
}

/// 桌面端注册歌词窗口控制器后调用：上次退出时桌面歌词是打开的则自动恢复显示与锁定
pub fn auto_show_lyrics() {
    if LYRICS_OPEN.load(Ordering::Relaxed) {
        call_lyrics_handler(LyricsAction::Show);
    }
}

/// 供歌词悬浮窗轮询的完整快照：窗口状态 + 当前歌词行 + 桌面歌词样式
pub fn lyrics_snapshot() -> Value {
    let state = lyrics_state_store()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| json!({}));
    json!({
        "open": LYRICS_OPEN.load(Ordering::Relaxed),
        "locked": LYRICS_LOCKED.load(Ordering::Relaxed),
        "state": state,
        "style": lyrics_style()
    })
}

// ---------- 通用数据文件 / 设置 / 歌词样式 / 字体持久化 ----------

fn read_json_file(path: &std::path::Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<Value>(&text).ok()
}

fn write_json_file(path: &std::path::Path, value: &Value) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec(value).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, data)?;
    if std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(path);
        std::fs::rename(&tmp, path)?;
    }
    Ok(())
}

pub(crate) fn b64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            T[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub(crate) fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    let mut vals = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for ch in s.bytes() {
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return Err("字体数据不是合法的 base64".into()),
        };
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            vals.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Ok(vals)
}

fn settings_file() -> std::path::PathBuf {
    favorites::data_dir().join("settings.json")
}

fn read_settings() -> Value {
    read_json_file(&settings_file())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}))
}

fn write_settings(v: &Value) -> Result<(), String> {
    if !v.is_object() {
        return Err("设置数据格式无效".into());
    }
    if v.to_string().len() > 64 * 1024 {
        return Err("设置数据过大".into());
    }
    write_json_file(&settings_file(), v).map_err(|e| format!("保存设置失败：{e}"))
}

// 桌面歌词样式（颜色 / 透明度 / 字体 / 材质）由主界面写入，歌词悬浮窗轮询快照读取
static LYRICS_STYLE: OnceLock<Mutex<Value>> = OnceLock::new();

fn lyrics_style_file() -> std::path::PathBuf {
    favorites::data_dir().join("lyrics_style.json")
}

fn lyrics_style() -> Value {
    let cell = LYRICS_STYLE.get_or_init(|| Mutex::new(Value::Null));
    if let Ok(g) = cell.lock() {
        if !g.is_null() {
            return g.clone();
        }
    }
    let v = read_json_file(&lyrics_style_file())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}));
    if let Ok(mut g) = cell.lock() {
        *g = v.clone();
    }
    v
}

fn write_lyrics_style(v: &Value) -> Result<(), String> {
    if !v.is_object() {
        return Err("歌词样式数据格式无效".into());
    }
    if v.to_string().len() > 8 * 1024 {
        return Err("歌词样式数据过大".into());
    }
    if let Ok(mut g) = LYRICS_STYLE.get_or_init(|| Mutex::new(Value::Null)).lock() {
        *g = v.clone();
    }
    write_json_file(&lyrics_style_file(), v).map_err(|e| format!("保存歌词样式失败：{e}"))
}

// ---------- 桌面歌词自定义字体（保存在 %APPDATA%\\Melody\\fonts） ----------

#[derive(Clone, Serialize, Deserialize)]
struct FontMeta {
    id: String,
    name: String,
    ext: String,
}

const MAX_FONT_BYTES: usize = 24 * 1024 * 1024;

fn fonts_dir() -> std::path::PathBuf {
    favorites::data_dir().join("fonts")
}

fn fonts_index_file() -> std::path::PathBuf {
    fonts_dir().join("fonts.json")
}

fn font_ext_allowed(ext: &str) -> bool {
    matches!(ext, "ttf" | "otf" | "woff" | "woff2")
}

fn valid_font_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn load_fonts() -> Vec<FontMeta> {
    let list: Vec<FontMeta> = read_json_file(&fonts_index_file())
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    list.into_iter()
        .filter(|f| {
            valid_font_id(&f.id)
                && font_ext_allowed(&f.ext)
                && fonts_dir().join(format!("{}.{}", f.id, f.ext)).is_file()
        })
        .collect()
}

fn save_fonts(list: &[FontMeta]) {
    if let Ok(v) = serde_json::to_value(list) {
        let _ = write_json_file(&fonts_index_file(), &v);
    }
}

fn add_font(name: &str, data: &str) -> Result<FontMeta, String> {
    let path = std::path::Path::new(name);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !font_ext_allowed(&ext) {
        return Err("仅支持 .ttf / .otf / .woff / .woff2 字体文件".into());
    }
    let mut label: String = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(40)
        .collect();
    if label.is_empty() {
        label = "自定义字体".into();
    }
    let bytes = b64_decode(data)?;
    if bytes.len() < 1024 {
        return Err("字体文件无效或内容过小".into());
    }
    if bytes.len() > MAX_FONT_BYTES {
        return Err("字体文件超过 24MB 上限".into());
    }
    let dir = fonts_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建字体目录失败：{e}"))?;
    let mut list = load_fonts();
    let ts = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut id = format!("f{ts}");
    let mut n = 0u32;
    while list.iter().any(|f| f.id == id) {
        n += 1;
        id = format!("f{ts}_{n}");
    }
    std::fs::write(dir.join(format!("{id}.{ext}")), &bytes)
        .map_err(|e| format!("写入字体文件失败：{e}"))?;
    let meta = FontMeta {
        id,
        name: label,
        ext,
    };
    list.push(meta.clone());
    save_fonts(&list);
    Ok(meta)
}

fn delete_font(id: &str) -> Result<(), String> {
    if !valid_font_id(id) {
        return Err("字体标识无效".into());
    }
    let mut list = load_fonts();
    let Some(pos) = list.iter().position(|f| f.id == id) else {
        return Err("字体不存在".into());
    };
    let meta = list.remove(pos);
    let _ = std::fs::remove_file(fonts_dir().join(format!("{}.{}", meta.id, meta.ext)));
    save_fonts(&list);
    Ok(())
}

/// 供桌面歌词悬浮窗（Tauri invoke）读取指定字体的 base64 数据
pub fn lyrics_font_base64(id: &str) -> Result<String, String> {
    if !valid_font_id(id) {
        return Err("字体标识无效".into());
    }
    let meta = load_fonts()
        .into_iter()
        .find(|f| f.id == id)
        .ok_or_else(|| "字体不存在".to_string())?;
    let bytes = std::fs::read(fonts_dir().join(format!("{}.{}", meta.id, meta.ext)))
        .map_err(|e| format!("读取字体失败：{e}"))?;
    Ok(b64_encode(&bytes))
}

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/status", get(status))
        .route("/client-ready", get(client_ready_h))
        .route("/feed", get(feed))
        .route("/search", get(search))
        .route("/url", get(url))
        .route("/pic", get(pic))
        .route("/lyric", get(lyric))
        .route("/feedback", post(feedback))
        .route(
            "/favorites",
            get(favorites_list)
                .post(favorite_add)
                .delete(favorite_remove),
        )
        .route("/playlists", get(playlists_list))
        .route(
            "/playlist",
            get(playlist_get)
                .post(playlist_create)
                .delete(playlist_delete),
        )
        .route("/playlist/import", post(playlist_import))
        .route(
            "/playlist/track",
            post(playlist_track_add).delete(playlist_track_remove),
        )
        .route("/source", get(source_info).post(source_update))
        .route("/audio-devices", get(audio_devices))
        .route("/audio-stream", get(audio_stream))
        .route("/settings", get(settings_get).post(settings_set))
        .route(
            "/lyrics-window",
            get(lyrics_window_info).post(lyrics_window_set),
        )
        .route(
            "/lyrics-style",
            get(lyrics_style_get).post(lyrics_style_set),
        )
        .route(
            "/lyrics-state",
            get(lyrics_state_get).post(lyrics_state_set),
        )
        .route("/lyrics-fonts", get(fonts_list))
        .route("/lyrics-font", post(font_upload).delete(font_delete))
        .layer(DefaultBodyLimit::max(MAX_FONT_BYTES * 2))
        .with_state(state);

    Router::new()
        .route("/", get(web_assets::index))
        .route("/style.css", get(web_assets::style))
        .route("/app.js", get(web_assets::app_js))
        .route("/lyrics.html", get(web_assets::lyrics))
        .route("/favicon.ico", get(web_assets::favicon))
        .nest("/api", api)
}

/// 在后台线程启动服务（供桌面端使用）。
/// 优先绑定 `preferred_port`，被占用时回退到系统分配的随机端口；返回实际端口。
pub fn spawn_in_background(preferred_port: u16) -> std::io::Result<u16> {
    init_lyrics_window_state();
    let listener = std::net::TcpListener::bind(("127.0.0.1", preferred_port))
        .or_else(|_| std::net::TcpListener::bind(("127.0.0.1", 0)))?;
    let port = listener.local_addr()?.port();
    listener.set_nonblocking(true)?;

    let state = AppState::new();
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Runtime::new() {
            Ok(rt) => rt,
            Err(e) => {
                eprintln!("Melody 运行时创建失败: {e}");
                return;
            }
        };
        rt.block_on(async move {
            let listener = match tokio::net::TcpListener::from_std(listener) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("Melody 监听器初始化失败: {e}");
                    return;
                }
            };
            if let Err(e) = axum::serve(listener, router(state)).await {
                eprintln!("Melody 服务异常退出: {e}");
            }
        });
    });
    Ok(port)
}

async fn status(State(st): State<AppState>) -> Json<Value> {
    let uptime = st.started_at.elapsed().map(|d| d.as_secs()).unwrap_or(0);
    let pool = st.recommender.lock().map(|r| r.pool_size()).unwrap_or(0);
    Json(json!({
        "name": "qiu music",
        "version": env!("CARGO_PKG_VERSION"),
        "protocol": "lx-music-custom-source",
        "sources": st.declared(),
        "script_custom": st.custom_script.load(Ordering::Relaxed),
        "pool_size": pool,
        "favorites": playlists::find_by_source(playlists::LIKED_SOURCE)
            .map(|p| p.tracks.len())
            .unwrap_or(0),
        "playlists": playlists::all().len(),
        "uptime_secs": uptime,
        "ok": true
    }))
}

/// 前端启动后第一时间调用：标记页面已真正加载（桌面端看门狗据此判断白屏）
async fn client_ready_h() -> Json<Value> {
    CLIENT_READY.store(true, Ordering::Relaxed);
    Json(json!({ "ok": true }))
}

#[derive(Deserialize)]
struct FeedQ {
    #[serde(default = "default_n")]
    n: usize,
    #[serde(default = "default_quality")]
    quality: String,
}
fn default_n() -> usize {
    8
}

async fn feed(Query(q): Query<FeedQ>, State(st): State<AppState>) -> Json<Value> {
    let script = Arc::new(st.script());
    let recommender = Arc::clone(&st.recommender);
    let n = q.n.clamp(1, 20);
    let quality = music::normalize_quality(&q.quality);

    let items = tokio::task::spawn_blocking(move || {
        // 多取候选，过滤掉取链失败的，保证每刷尽量给满 n 首可播曲目
        let picked = match recommender.lock() {
            Ok(mut rec) => rec.next_feed((n * 3).min(24)),
            Err(_) => return Vec::new(),
        };
        if picked.is_empty() {
            return Vec::new();
        }
        let picked = Arc::new(picked);
        let cursor = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel::<(usize, Value)>();

        // 并行取链：多个线程同时解析，一旦攒够 n 首立即返回
        let workers = picked.len().min(8);
        for _ in 0..workers {
            let picked = Arc::clone(&picked);
            let cursor = Arc::clone(&cursor);
            let stop = Arc::clone(&stop);
            let tx = tx.clone();
            let script = Arc::clone(&script);
            std::thread::spawn(move || loop {
                if stop.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                let i = cursor.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(p) = picked.get(i) else { break };
                if let Ok((url, quality)) = music::play_url(&script, &p.track, quality) {
                    if url.starts_with("http") {
                        let item = json!({
                            "track": p.track,
                            "url": url,
                            "quality": quality,
                            "reason": p.reason,
                            "score": p.score
                        });
                        if tx.send((i, item)).is_err() {
                            break;
                        }
                    }
                }
            });
        }
        drop(tx);

        let mut got: Vec<(usize, Value)> = Vec::new();
        while got.len() < n {
            match rx.recv() {
                Ok(x) => got.push(x),
                Err(_) => break,
            }
        }
        // 通知仍在运行的线程收工；剩余曲目会在后台自然解析并写入缓存
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        got.sort_by_key(|(i, _)| *i);
        got.into_iter().map(|(_, v)| v).collect()
    })
    .await
    .unwrap_or_default();

    // 候选池不足时后台补充，不阻塞本次响应
    if st
        .recommender
        .lock()
        .map(|r| r.pool_size() < 40)
        .unwrap_or(false)
    {
        let bg = Arc::clone(&st.recommender);
        std::thread::spawn(move || {
            if let Ok(mut rec) = bg.lock() {
                if rec.pool_size() < 40 {
                    rec.warmup(1);
                }
            }
        });
    }

    Json(json!({ "items": items }))
}

#[derive(Deserialize)]
struct SearchQ {
    q: String,
    #[serde(default = "default_source")]
    source: String,
}
fn default_source() -> String {
    "wy".to_string()
}

async fn search(Query(q): Query<SearchQ>) -> Json<Value> {
    let result = tokio::task::spawn_blocking(move || music::search(&q.q, &q.source, 30))
        .await
        .unwrap_or_else(|_| Err("内部错误".to_string()));
    match result {
        Ok(tracks) => Json(json!({ "ok": true, "tracks": tracks })),
        Err(e) => Json(json!({ "ok": false, "error": e })),
    }
}

#[derive(Deserialize)]
struct UrlQ {
    id: String,
    #[serde(default = "default_source")]
    source: String,
    #[serde(default = "default_empty")]
    name: String,
    #[serde(default = "default_empty")]
    singer: String,
    #[serde(default = "default_quality")]
    quality: String,
}
fn default_empty() -> String {
    String::new()
}
fn default_quality() -> String {
    "320k".to_string()
}

async fn url(Query(q): Query<UrlQ>, State(st): State<AppState>) -> Json<Value> {
    let script = st.script();
    let quality = music::normalize_quality(&q.quality).to_string();
    let result = tokio::task::spawn_blocking(move || {
        let track = music::Track {
            id: q.id,
            name: q.name,
            artists: if q.singer.is_empty() {
                vec![]
            } else {
                vec![q.singer]
            },
            album: String::new(),
            source: q.source,
            pic_url: String::new(),
            lyric_id: String::new(),
        };
        music::play_url(&script, &track, &quality)
    })
    .await
    .unwrap_or_else(|_| Err("内部错误".to_string()));

    match result {
        Ok((u, quality)) => Json(json!({ "ok": true, "url": u, "quality": quality })),
        Err(e) => Json(json!({ "ok": false, "error": e })),
    }
}

#[derive(Deserialize)]
struct PicQ {
    source: String,
    id: String,
    #[serde(default = "default_pic_size")]
    size: u32,
}
fn default_pic_size() -> u32 {
    300
}

async fn pic(Query(q): Query<PicQ>) -> Response {
    let result = tokio::task::spawn_blocking(move || music::fetch_pic(&q.source, &q.id, q.size))
        .await
        .unwrap_or_else(|_| Err("内部错误".to_string()));

    match result {
        Ok((bytes, ct)) => {
            let mut r = Response::new(axum::body::Body::from(bytes));
            r.headers_mut().insert(
                header::CONTENT_TYPE,
                ct.parse().unwrap_or("image/jpeg".parse().unwrap()),
            );
            r.headers_mut().insert(
                header::CACHE_CONTROL,
                "public, max-age=604800, immutable".parse().unwrap(),
            );
            r
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
struct LyricQ {
    source: String,
    id: String,
}

async fn lyric(Query(q): Query<LyricQ>) -> Json<Value> {
    let result = tokio::task::spawn_blocking(move || music::lyric(&q.source, &q.id))
        .await
        .unwrap_or_else(|_| Err("内部错误".to_string()));
    match result {
        Ok(v) => Json(json!({ "ok": true, "data": v })),
        Err(e) => Json(json!({ "ok": false, "error": e })),
    }
}

async fn feedback(State(st): State<AppState>, Json(fb): Json<Feedback>) -> Json<Value> {
    match st.recommender.lock() {
        Ok(mut rec) => {
            rec.apply_feedback(fb);
            Json(json!({ "ok": true }))
        }
        Err(_) => Json(json!({ "ok": false, "error": "内部错误" })),
    }
}

async fn favorites_list() -> Json<Value> {
    // v1.8：收藏即「我喜欢的音乐」歌单内容
    let items: Vec<Value> = playlists::find_by_source(playlists::LIKED_SOURCE)
        .map(|p| {
            p.tracks
                .iter()
                .map(|t| json!({ "track": t, "saved_at": p.created_at }))
                .collect()
        })
        .unwrap_or_default();
    Json(json!({ "ok": true, "items": items }))
}

async fn favorite_add(Json(track): Json<music::Track>) -> Json<Value> {
    let added = playlists::ensure_liked()
        .and_then(|id| playlists::add_track(&id, track))
        .unwrap_or(false);
    let total = playlists::find_by_source(playlists::LIKED_SOURCE)
        .map(|p| p.tracks.len())
        .unwrap_or(0);
    Json(json!({ "ok": true, "added": added, "total": total }))
}

#[derive(Deserialize)]
struct FavIdQ {
    id: String,
    #[serde(default)]
    source: String,
}

async fn favorite_remove(Query(q): Query<FavIdQ>) -> Json<Value> {
    let removed = playlists::ensure_liked()
        .map(|id| playlists::remove_track(&id, &q.id, &q.source))
        .unwrap_or(false);
    let total = playlists::find_by_source(playlists::LIKED_SOURCE)
        .map(|p| p.tracks.len())
        .unwrap_or(0);
    Json(json!({ "ok": true, "removed": removed, "total": total }))
}

// ---------- 导入歌单 ----------

async fn playlists_list() -> Json<Value> {
    let items: Vec<Value> = playlists::all()
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.name,
                "source": p.source,
                "cover": p.cover,
                "count": p.tracks.len(),
                "created_at": p.created_at
            })
        })
        .collect();
    Json(json!({ "ok": true, "items": items }))
}

async fn playlist_get(Query(q): Query<FavIdQ>) -> Json<Value> {
    match playlists::get(&q.id) {
        Some(p) => Json(json!({ "ok": true, "playlist": p })),
        None => Json(json!({ "ok": false, "error": "歌单不存在" })),
    }
}

async fn playlist_delete(Query(q): Query<FavIdQ>) -> Json<Value> {
    let removed = playlists::remove(&q.id);
    Json(json!({ "ok": true, "removed": removed }))
}

#[derive(Deserialize)]
struct PlaylistCreateReq {
    name: String,
}

async fn playlist_create(Json(req): Json<PlaylistCreateReq>) -> Json<Value> {
    match playlists::create_named(&req.name) {
        Ok(p) => Json(json!({ "ok": true, "playlist": p })),
        Err(e) => Json(json!({ "ok": false, "error": e })),
    }
}

#[derive(Deserialize)]
struct PlaylistTrackReq {
    id: String,
    track: music::Track,
}

async fn playlist_track_add(Json(req): Json<PlaylistTrackReq>) -> Json<Value> {
    match playlists::add_track(&req.id, req.track) {
        Ok(added) => Json(json!({ "ok": true, "added": added })),
        Err(e) => Json(json!({ "ok": false, "error": e })),
    }
}

async fn playlist_track_remove(Query(q): Query<PlaylistTrackRemoveQ>) -> Json<Value> {
    // id=歌单id, track_id=曲目id, source=曲目来源（可空，空则按 id 匹配任意来源）
    let removed = playlists::remove_track(&q.id, &q.track_id, &q.source);
    Json(json!({ "ok": true, "removed": removed }))
}

#[derive(Deserialize)]
struct PlaylistTrackRemoveQ {
    id: String,
    track_id: String,
    #[serde(default)]
    source: String,
}

#[derive(Deserialize)]
struct PlaylistImportReq {
    #[serde(default)]
    text: String,
    #[serde(default)]
    name: Option<String>,
    /// 洛雪 .lxmc 文件的原始字节（base64）
    #[serde(default)]
    file_b64: Option<String>,
}

async fn playlist_import(Json(req): Json<PlaylistImportReq>) -> Json<Value> {
    // 洛雪 .lxmc 文件：后端解码 gzip 并解析
    if let Some(b64) = req.file_b64.as_deref().filter(|s| !s.is_empty()) {
        let bytes = match b64_decode(b64) {
            Ok(b) => b,
            Err(e) => return Json(json!({ "ok": false, "error": e })),
        };
        if bytes.len() > 8 * 1024 * 1024 {
            return Json(json!({ "ok": false, "error": "歌单文件过大（上限 8MB）" }));
        }
        let result = playlists::import_lxmc(&bytes, req.name.as_deref());
        return match result {
            Ok(p) => Json(json!({ "ok": true, "playlist": p })),
            Err(e) => Json(json!({ "ok": false, "error": e })),
        };
    }

    if req.text.len() > 256 * 1024 {
        return Json(json!({ "ok": false, "error": "内容过大（上限 256KB）" }));
    }
    let text = req.text.clone();
    let name = req.name.clone();
    let result = tokio::task::spawn_blocking(move || playlists::import(&text, name.as_deref()))
        .await
        .unwrap_or_else(|_| Err("导入失败".to_string()));
    match result {
        Ok(p) => Json(json!({ "ok": true, "playlist": p })),
        Err(e) => Json(json!({ "ok": false, "error": e })),
    }
}

// ---------- 音源脚本管理（设置 -> 音源） ----------

async fn source_info(State(st): State<AppState>) -> Json<Value> {
    Json(json!({
        "ok": true,
        "custom": st.custom_script.load(Ordering::Relaxed),
        "declared": st.declared(),
        "builtin_declared": builtin_declared(),
        "path": source_file().display().to_string(),
    }))
}

#[derive(Deserialize)]
struct SourceReq {
    script: Option<String>,
    reset: Option<bool>,
}

async fn source_update(State(st): State<AppState>, Json(req): Json<SourceReq>) -> Json<Value> {
    if req.reset == Some(true) {
        let _ = std::fs::remove_file(source_file());
        let declared = builtin_declared();
        if let Ok(mut g) = st.script.lock() {
            *g = DEFAULT_SCRIPT.to_string();
        }
        if let Ok(mut g) = st.declared.lock() {
            *g = declared.clone();
        }
        st.custom_script.store(false, Ordering::Relaxed);
        music::clear_url_cache();
        return Json(json!({
            "ok": true, "custom": false, "declared": declared, "message": "已恢复内置音源"
        }));
    }

    let Some(script) = req.script else {
        return Json(json!({ "ok": false, "error": "缺少脚本内容" }));
    };
    if script.trim().is_empty() {
        return Json(json!({ "ok": false, "error": "脚本内容为空" }));
    }
    if script.len() > MAX_SCRIPT_LEN {
        return Json(json!({ "ok": false, "error": "脚本过大（上限 2MB）" }));
    }

    let for_check = script.clone();
    let declared = tokio::task::spawn_blocking(move || lx_engine::declared_sources(&for_check))
        .await
        .unwrap_or_default();
    if declared.is_empty() {
        return Json(json!({
            "ok": false,
            "error": "脚本无效：未声明任何音源。请确认脚本调用了 send(EVENT_NAMES.inited, { sources: {...} }) 且语法正确"
        }));
    }

    let path = source_file();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("js.tmp");
    let write_res = std::fs::write(&tmp, &script).and_then(|_| std::fs::rename(&tmp, &path));
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Json(json!({ "ok": false, "error": format!("保存脚本失败: {e}") }));
    }

    if let Ok(mut g) = st.script.lock() {
        *g = script;
    }
    if let Ok(mut g) = st.declared.lock() {
        *g = declared.clone();
    }
    st.custom_script.store(true, Ordering::Relaxed);
    music::clear_url_cache();
    Json(json!({
        "ok": true, "custom": true, "declared": declared, "message": "自定义音源已启用"
    }))
}

// ---------- 输出设备与定向音频流 ----------

async fn audio_devices() -> Json<Value> {
    let mut v = tokio::task::spawn_blocking(audio_out::list_devices)
        .await
        .unwrap_or_else(|_| json!({ "ok": false, "devices": [] }));
    if let Some(obj) = v.as_object_mut() {
        obj.insert("stats".to_string(), audio_out::stats());
    }
    Json(v)
}

async fn audio_stream(ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(handle_audio_ws)
}

async fn handle_audio_ws(mut socket: WebSocket) {
    // 首条消息：{"device": "设备名", "sampleRate": 48000}
    let first = tokio::time::timeout(Duration::from_secs(5), socket.recv()).await;
    let (device, rate) = match first {
        Ok(Some(Ok(Message::Text(t)))) => {
            let v: Value = serde_json::from_str(t.as_str()).unwrap_or(Value::Null);
            let device = v
                .get("device")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let rate = v
                .get("sampleRate")
                .and_then(|x| x.as_u64())
                .unwrap_or(48000) as u32;
            (device, rate.clamp(8000, 192000))
        }
        _ => return,
    };
    if device.is_empty() {
        let _ = socket
            .send(Message::Text("err:未指定输出设备".into()))
            .await;
        return;
    }

    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<f32>>(96);
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    audio_out::spawn_session(device, rate, rx, ready_tx);
    match ready_rx.await {
        Ok(Ok(dev_rate)) => {
            if socket
                .send(Message::Text(format!("ok:{dev_rate}").into()))
                .await
                .is_err()
            {
                return;
            }
        }
        Ok(Err(e)) => {
            let _ = socket.send(Message::Text(format!("err:{e}").into())).await;
            return;
        }
        Err(_) => return,
    }

    // 持续接收前端送来的 f32 小端交错立体声 PCM 块；连接断开即释放设备
    while let Some(Ok(msg)) = socket.recv().await {
        match msg {
            Message::Binary(bytes) => {
                if bytes.is_empty() || bytes.len() % 4 != 0 {
                    continue;
                }
                let samples: Vec<f32> = bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| f32::from_le_bytes(*c))
                    .collect();
                let _ = tx.try_send(samples);
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
}

// ---------- 桌面歌词窗口控制与状态同步 ----------

async fn lyrics_window_info() -> Json<Value> {
    Json(json!({
        "ok": true,
        "available": lyrics_handler().is_some(),
        "open": LYRICS_OPEN.load(Ordering::Relaxed),
        "locked": LYRICS_LOCKED.load(Ordering::Relaxed)
    }))
}

#[derive(Deserialize)]
struct LyricsWindowReq {
    open: Option<bool>,
    locked: Option<bool>,
}

async fn lyrics_window_set(Json(req): Json<LyricsWindowReq>) -> Json<Value> {
    if lyrics_handler().is_none() {
        return Json(json!({
            "ok": false, "available": false, "error": "桌面歌词仅在桌面版可用"
        }));
    }
    if let Some(open) = req.open {
        if open {
            set_lyrics_open(true);
            call_lyrics_handler(LyricsAction::Show);
        } else {
            set_lyrics_open(false);
            call_lyrics_handler(LyricsAction::Hide);
        }
    }
    if let Some(locked) = req.locked {
        set_lyrics_locked(locked);
        call_lyrics_handler(LyricsAction::SetLocked(locked));
    }
    Json(json!({
        "ok": true,
        "available": true,
        "open": LYRICS_OPEN.load(Ordering::Relaxed),
        "locked": LYRICS_LOCKED.load(Ordering::Relaxed)
    }))
}

async fn lyrics_state_get() -> Json<Value> {
    Json(lyrics_snapshot())
}

async fn lyrics_state_set(Json(v): Json<Value>) -> Json<Value> {
    if let Ok(mut g) = lyrics_state_store().lock() {
        *g = v;
    }
    Json(json!({ "ok": true }))
}

// ---------- 设置 / 歌词样式 / 字体 API ----------

async fn settings_get() -> Json<Value> {
    Json(json!({ "ok": true, "settings": read_settings() }))
}

async fn settings_set(Json(v): Json<Value>) -> Json<Value> {
    match write_settings(&v) {
        Ok(()) => Json(json!({ "ok": true })),
        Err(e) => Json(json!({ "ok": false, "error": e })),
    }
}

async fn lyrics_style_get() -> Json<Value> {
    Json(json!({ "ok": true, "style": lyrics_style() }))
}

async fn lyrics_style_set(Json(v): Json<Value>) -> Json<Value> {
    match write_lyrics_style(&v) {
        Ok(()) => Json(json!({ "ok": true })),
        Err(e) => Json(json!({ "ok": false, "error": e })),
    }
}

async fn fonts_list() -> Json<Value> {
    let fonts: Vec<Value> = load_fonts()
        .into_iter()
        .map(|f| json!({ "id": f.id, "name": f.name, "ext": f.ext }))
        .collect();
    Json(json!({ "ok": true, "fonts": fonts }))
}

#[derive(Deserialize)]
struct FontUploadReq {
    name: String,
    data: String,
}

async fn font_upload(Json(req): Json<FontUploadReq>) -> Json<Value> {
    match add_font(&req.name, &req.data) {
        Ok(f) => Json(json!({
            "ok": true,
            "font": { "id": f.id, "name": f.name, "ext": f.ext }
        })),
        Err(e) => Json(json!({ "ok": false, "error": e })),
    }
}

#[derive(Deserialize)]
struct FontIdQ {
    id: String,
}

async fn font_delete(Query(q): Query<FontIdQ>) -> Json<Value> {
    match delete_font(&q.id) {
        Ok(()) => Json(json!({ "ok": true })),
        Err(e) => Json(json!({ "ok": false, "error": e })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip() {
        for data in [b"".as_slice(), b"f", b"fo", b"foo", b"font-data-1234567890"] {
            let enc = b64_encode(data);
            assert_eq!(b64_decode(&enc).unwrap(), data);
        }
    }
}
