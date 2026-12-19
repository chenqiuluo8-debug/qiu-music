//! 音乐数据层：搜索、封面、歌词、播放地址。
//! 搜索/封面/歌词走第三方公开接口，播放地址交给洛雪脚本引擎解析。

use crate::lx_engine::{self, MusicInfo};
use serde::{Deserialize, Serialize};

const API: &str = "https://music-api.gdstudio.xyz/api.php";
const QUALITIES: [&str; 4] = ["128k", "320k", "flac", "flac24bit"];

// 全局请求节流：GD Studio 免费接口限制约 5 分钟 50 次，这里限速到 ~8 次/秒并缓存结果
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static LAST_REQ: OnceLock<Mutex<Instant>> = OnceLock::new();
type UrlCache = std::collections::HashMap<String, (String, String, Instant)>;
static URL_CACHE: OnceLock<Mutex<UrlCache>> = OnceLock::new();
/// 取链失败短缓存：一段时间内不再重复尝试同一首不可播歌曲，避免拖慢下一刷
type UrlFailCache = std::collections::HashMap<String, Instant>;
static URL_FAILS: OnceLock<Mutex<UrlFailCache>> = OnceLock::new();
const URL_FAIL_TTL: Duration = Duration::from_secs(180);
/// GD Studio 限流冷却：收到 429 后的一段时间内直接跳过该接口，避免继续浪费请求
static GD_COOLDOWN_UNTIL: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
const GD_COOLDOWN: Duration = Duration::from_secs(45);

pub(crate) fn is_gd(url: &str) -> bool {
    url.contains("music-api.gdstudio.xyz")
}

pub(crate) fn gd_cooling(url: &str) -> bool {
    if !is_gd(url) {
        return false;
    }
    let slot = GD_COOLDOWN_UNTIL.get_or_init(|| Mutex::new(None));
    slot.lock()
        .unwrap()
        .map(|until| Instant::now() < until)
        .unwrap_or(false)
}

pub(crate) fn note_gd_response(url: &str, status: u16) {
    if is_gd(url) && status == 429 {
        let slot = GD_COOLDOWN_UNTIL.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap() = Some(Instant::now() + GD_COOLDOWN);
    }
}

/// 全局共享的 HTTP 客户端：复用 TLS/连接池，避免每次请求重新建连
static HTTP_CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();

pub(crate) fn client() -> Result<&'static reqwest::blocking::Client, String> {
    if let Some(c) = HTTP_CLIENT.get() {
        return Ok(c);
    }
    let c = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(12))
        .pool_max_idle_per_host(8)
        .build()
        .map_err(|e| e.to_string())?;
    let _ = HTTP_CLIENT.set(c);
    HTTP_CLIENT
        .get()
        .ok_or_else(|| "HTTP 客户端初始化失败".to_string())
}

/// 封面地址缓存与封面图片字节缓存（避免重复请求与重复下载）
type PicUrlMap = std::collections::HashMap<String, String>;
type PicBytesMap = std::collections::HashMap<String, (Vec<u8>, String)>;
static PIC_URLS: OnceLock<Mutex<PicUrlMap>> = OnceLock::new();
static PIC_BYTES: OnceLock<Mutex<PicBytesMap>> = OnceLock::new();

const PIC_CACHE_LIMIT: usize = 400;
const PIC_DEFAULT_SIZE: u32 = 300;

/// 预约一个请求时间片并返回需要等待的时长。
/// 先算好时间片再释放锁，这样多个线程可以并发等待、重叠网络延迟，
/// 但请求发出的节奏仍保持至少 180ms 间隔，避免触发接口限流。
pub(crate) fn throttle() {
    let last = LAST_REQ.get_or_init(|| Mutex::new(Instant::now() - Duration::from_millis(200)));
    let wait = {
        let mut g = last.lock().unwrap();
        let now = Instant::now();
        let min_gap = Duration::from_millis(180);
        let next = *g + min_gap;
        if next > now {
            *g = next;
            next - now
        } else {
            *g = now;
            Duration::ZERO
        }
    };
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub name: String,
    pub artists: Vec<String>,
    pub album: String,
    pub source: String,
    pub pic_url: String,
    pub lyric_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FeedItem {
    pub track: Track,
    pub url: String,
    pub quality: String,
}

pub(crate) const UA_BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

fn http_get(url: &str) -> Result<String, String> {
    if gd_cooling(url) {
        return Err("GD Studio 接口限流冷却中".to_string());
    }
    throttle();
    let is_netease = url.contains("music.163.com");
    let mut req = client()?.get(url).header(
        "User-Agent",
        if is_netease {
            UA_BROWSER
        } else {
            "Mozilla/5.0 (Melody/1.0)"
        },
    );
    if is_netease {
        req = req.header("Referer", "https://music.163.com/");
    }
    let resp = req.send().map_err(|e| e.to_string())?;
    let status = resp.status();
    note_gd_response(url, status.as_u16());
    let body = resp.text().map_err(|e| e.to_string())?;
    if !status.is_success() {
        let brief: String = body.chars().take(80).collect();
        return Err(format!("HTTP {status}: {brief}"));
    }
    Ok(body)
}

fn map_source(lx: &str) -> &'static str {
    match lx {
        "wy" | "netease" => "netease",
        "kw" | "kuwo" => "kuwo",
        "tx" | "tencent" => "tencent",
        "kg" | "kugou" => "kugou",
        "mg" | "migu" => "migu",
        _ => "netease",
    }
}

/// 聚合搜索覆盖的平台（GD Studio 源名）
pub const AGGREGATE_SOURCES: [&str; 3] = ["netease", "tencent", "kuwo"];

/// 搜索相关性打分：分越高越靠前。
/// 歌名精确 / 前缀 / 包含逐级加分，歌手匹配加分；
/// Live、钢琴版、翻唱等版本词与括号标注降权，保证搜「周杰伦 稻香」时原版排第一。
pub(crate) fn relevance(keyword: &str, t: &Track) -> i64 {
    let norm = |s: &str| -> String {
        s.to_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect()
    };
    let tokens: Vec<String> = keyword
        .split_whitespace()
        .map(norm)
        .filter(|s| !s.is_empty())
        .collect();
    let full = norm(keyword);
    if tokens.is_empty() {
        return 0;
    }
    let name = norm(&t.name);
    let artist_line = norm(&t.artists.join(" "));
    let mut score: i64 = 0;
    for tok in &tokens {
        if name.is_empty() {
            break;
        }
        if name == *tok {
            score += 130;
        } else if name.starts_with(tok.as_str()) {
            score += 55;
        } else if name.contains(tok.as_str()) {
            score += 30;
        }
        if !tok.is_empty() && artist_line.contains(tok.as_str()) {
            score += 40;
        }
    }
    if tokens.len() > 1 {
        if name == full {
            score += 60;
        } else if name.contains(full.as_str()) {
            score += 20;
        }
    }
    if !full.is_empty() && artist_line.contains(full.as_str()) {
        score += 25;
    }
    // 版本词降权：查询里没提这些词、结果名字里却带着，多半是翻唱 / Live / 伴奏
    const VERSION_WORDS: [&str; 18] = [
        "live",
        "remix",
        "cover",
        "dj版",
        "翻唱",
        "翻自",
        "钢琴",
        "吉他",
        "伴奏",
        "纯音乐",
        "合唱",
        "remaster",
        "acoustic",
        "铃声",
        "剪辑",
        "轻音乐",
        "治愈",
        "typebeat",
    ];
    for w in VERSION_WORDS.iter() {
        if name.contains(w) && !full.contains(w) {
            score -= 50;
            break;
        }
    }
    if (t.name.contains('(') || t.name.contains('（') || t.name.contains('['))
        && !(keyword.contains('(') || keyword.contains('（') || keyword.contains('['))
    {
        score -= 20;
    }
    score
}

/// 搜索歌曲（供手动搜索与推荐冷启动使用）。
/// `source` 可传洛雪源名（wy/tx/kw/kg/mg）、GD 源名或 `all`（聚合多平台，相关性重排）。
/// 默认走 GD Studio 接口（中文曲库匹配更好）；遇到限流/失败时，网易云源自动降级到网易云官方搜索接口。
pub fn search(keyword: &str, source: &str, limit: usize) -> Result<Vec<Track>, String> {
    if source == "all" {
        return search_all(keyword, limit);
    }
    let src = map_source(source);
    let primary = search_gd(keyword, src, limit);
    if let Ok(list) = &primary {
        if !list.is_empty() {
            return Ok(sort_by_relevance(keyword, list.clone()));
        }
    }
    if src == "netease" {
        if let Ok(list) = search_netease(keyword, limit) {
            if !list.is_empty() {
                return Ok(sort_by_relevance(keyword, list));
            }
        }
    }
    primary.map(|list| sort_by_relevance(keyword, list))
}

/// 相关性排序（稳定：同分保持接口原始顺序）
fn sort_by_relevance(keyword: &str, list: Vec<Track>) -> Vec<Track> {
    let mut scored: Vec<(usize, i64)> = list
        .iter()
        .enumerate()
        .map(|(i, t)| (i, relevance(keyword, t)))
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut slots: Vec<Option<Track>> = list.into_iter().map(Some).collect();
    scored
        .into_iter()
        .map(|(i, _)| slots[i].take().expect("每个槽位只会被取一次"))
        .collect()
}

/// 聚合搜索：并行查全部平台，按 name+首歌手去重后按相关性重排
pub fn search_all(keyword: &str, limit: usize) -> Result<Vec<Track>, String> {
    let per = 20usize;
    let mut handles = Vec::new();
    for src in AGGREGATE_SOURCES {
        let kw = keyword.to_string();
        handles.push(std::thread::spawn(move || search_gd(&kw, src, per)));
    }
    let mut merged: Vec<Track> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut any_err = String::new();
    for h in handles {
        match h.join() {
            Ok(Ok(list)) => {
                for t in list {
                    let key = format!(
                        "{}|{}",
                        t.name.to_lowercase().replace(char::is_whitespace, ""),
                        t.artists
                            .first()
                            .map(|s| s.to_lowercase())
                            .unwrap_or_default()
                    );
                    if seen.insert(key) {
                        merged.push(t);
                    }
                }
            }
            Ok(Err(e)) => any_err = e,
            Err(_) => {}
        }
    }
    if merged.is_empty() {
        // 全平台都失败（GD 接口波动 / 限流）：降级网易云官方接口（不依赖第三方额度）
        if let Ok(list) = search_netease(keyword, limit) {
            if !list.is_empty() {
                return Ok(sort_by_relevance(keyword, list));
            }
        }
        let err = if any_err.is_empty() {
            "没有找到相关歌曲".to_string()
        } else {
            any_err
        };
        return Err(err);
    }
    Ok(sort_by_relevance(keyword, merged)
        .into_iter()
        .take(limit)
        .collect())
}

fn search_gd(keyword: &str, src: &str, limit: usize) -> Result<Vec<Track>, String> {
    let url = format!(
        "{}?types=search&source={}&name={}&count={}",
        API,
        src,
        urlencoding::encode(keyword),
        limit
    );
    let body = http_get(&url)?;
    let raw: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let arr = raw.as_array().ok_or("搜索结果格式错误")?;

    let mut tracks = Vec::new();
    for item in arr {
        let id = item
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if id.is_empty() {
            continue;
        }
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("未知歌曲")
            .to_string();
        let artists: Vec<String> = item
            .get("artist")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let album = item
            .get("album")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let pic_id = item.get("pic_id").and_then(|v| v.as_str()).unwrap_or(&id);
        let pic_url = format!(
            "{}?types=pic&source={}&id={}&size={}",
            API,
            src,
            urlencoding::encode(pic_id),
            PIC_DEFAULT_SIZE
        );
        tracks.push(Track {
            id,
            name,
            artists,
            album,
            source: src.to_string(),
            pic_url,
            lyric_id: item
                .get("lyric_id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        });
    }
    Ok(tracks)
}

/// 网易云官方搜索接口（无需密钥，直接返回封面地址，不受第三方接口限流影响）
pub fn search_netease(keyword: &str, limit: usize) -> Result<Vec<Track>, String> {
    let url = format!(
        "https://music.163.com/api/cloudsearch/pc?s={}&type=1&limit={}&offset=0",
        urlencoding::encode(keyword),
        limit.clamp(1, 50)
    );
    let body = http_get(&url)?;
    let raw: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let songs = raw
        .pointer("/result/songs")
        .and_then(|v| v.as_array())
        .ok_or("网易云搜索无结果")?;

    let mut tracks = Vec::new();
    for item in songs {
        if let Some(t) = track_from_netease_song(item) {
            tracks.push(t);
        }
    }
    Ok(tracks)
}

/// 把网易云歌曲条目（搜索 / 歌曲详情 / 歌单详情通用格式）转换为 Track
fn track_from_netease_song(item: &serde_json::Value) -> Option<Track> {
    let id = match item.get("id")? {
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => s.clone(),
        _ => return None,
    };
    let name = item
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("未知歌曲")
        .to_string();
    let artists: Vec<String> = item
        .get("ar")
        .or_else(|| item.get("artists"))
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.get("name").and_then(|n| n.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let album = item
        .pointer("/al/name")
        .or_else(|| item.pointer("/album/name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let pic = item
        .pointer("/al/picUrl")
        .or_else(|| item.pointer("/album/picUrl"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let pic_url = pic.replacen("http://", "https://", 1);
    Some(Track {
        id: id.clone(),
        name,
        artists,
        album,
        source: "netease".to_string(),
        pic_url,
        lyric_id: id,
    })
}

/// 读取网易云公开歌单：返回（歌单名, 封面地址, 曲目列表）。
/// 歌单详情内嵌曲目不足时按 trackIds 分批补全（每批 100 首），保证整张歌单导入完整。
pub fn netease_playlist(id: &str) -> Result<(String, String, Vec<Track>), String> {
    let url = format!(
        "https://music.163.com/api/v6/playlist/detail?id={}&n=1000",
        urlencoding::encode(id)
    );
    let body = http_get(&url)?;
    let raw: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let pl = raw
        .get("playlist")
        .or_else(|| raw.get("result"))
        .ok_or("歌单不存在或接口返回异常")?;
    let name = pl
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("导入歌单")
        .to_string();
    let cover = pl
        .get("coverImgUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .replacen("http://", "https://", 1);
    let mut tracks: Vec<Track> = pl
        .get("tracks")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(track_from_netease_song)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let ids: Vec<String> = pl
        .get("trackIds")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| {
                    x.get("id").and_then(|id| match id {
                        serde_json::Value::Number(n) => Some(n.to_string()),
                        serde_json::Value::String(s) => Some(s.clone()),
                        _ => None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    if !ids.is_empty() && tracks.len() < ids.len() {
        let have: std::collections::HashSet<String> = tracks.iter().map(|t| t.id.clone()).collect();
        let missing: Vec<&String> = ids.iter().filter(|i| !have.contains(*i)).collect();
        let mut map: std::collections::HashMap<String, Track> =
            tracks.into_iter().map(|t| (t.id.clone(), t)).collect();
        for chunk in missing.chunks(100) {
            let list = chunk
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(",");
            let ids_raw = format!("[{list}]");
            let u = format!(
                "https://music.163.com/api/song/detail?ids={}",
                urlencoding::encode(&ids_raw)
            );
            if let Ok(b) = http_get(&u) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&b) {
                    if let Some(songs) = v.get("songs").and_then(|s| s.as_array()) {
                        for s in songs {
                            if let Some(t) = track_from_netease_song(s) {
                                map.entry(t.id.clone()).or_insert(t);
                            }
                        }
                    }
                }
            }
        }
        tracks = ids.iter().filter_map(|i| map.remove(i)).collect();
    }
    tracks.truncate(1000);
    if tracks.is_empty() {
        return Err("歌单为空或无法读取（可能是私密歌单或链接有误）".to_string());
    }
    Ok((name, cover, tracks))
}

/// 网易云官方封面解析：由歌曲 id 取专辑封面（支持 ?param 生成指定尺寸缩略图）
fn netease_cover(song_id: &str, size: u32) -> Result<String, String> {
    let ids_raw = format!("[{song_id}]");
    let ids = urlencoding::encode(&ids_raw);
    let url = format!(
        "https://music.163.com/api/song/detail/?id={}&ids={}",
        urlencoding::encode(song_id),
        ids
    );
    let body = http_get(&url)?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let pic = v
        .pointer("/songs/0/album/picUrl")
        .and_then(|x| x.as_str())
        .ok_or("封面地址为空")?;
    let pic = pic.replacen("http://", "https://", 1);
    Ok(format!("{pic}?param={size}y{size}"))
}

/// 取封面真实图片地址。
/// 网易云曲目优先走官方接口（传入歌曲 id），失败或其它源再回退 GD Studio。
pub fn resolve_pic(source: &str, pic_id: &str, size: u32) -> Result<String, String> {
    let src = map_source(source);
    if src == "netease" {
        if let Ok(u) = netease_cover(pic_id, size) {
            return Ok(u);
        }
    }
    let url = format!(
        "{}?types=pic&source={}&id={}&size={}",
        API,
        src,
        urlencoding::encode(pic_id),
        size
    );
    let body = http_get(&url)?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    v.get("url")
        .and_then(|u| u.as_str())
        .map(String::from)
        .ok_or("封面地址为空".to_string())
}

fn resolve_pic_cached(source: &str, pic_id: &str, size: u32) -> Result<String, String> {
    let key = format!("{}|{}|{}", map_source(source), pic_id, size);
    let cache = PIC_URLS.get_or_init(|| Mutex::new(PicUrlMap::new()));
    if let Some(u) = cache.lock().unwrap().get(&key) {
        return Ok(u.clone());
    }
    let u = resolve_pic(source, pic_id, size)?;
    let mut g = cache.lock().unwrap();
    if g.len() >= PIC_CACHE_LIMIT {
        g.clear();
    }
    g.insert(key, u.clone());
    Ok(u)
}

/// 下载封面图片字节（带地址缓存、图片缓存与内容类型）。
/// `pic_id` 以 http(s) 开头时视为洛雪歌单内嵌的封面直链，直接下载。
pub fn fetch_pic(source: &str, pic_id: &str, size: u32) -> Result<(Vec<u8>, String), String> {
    if pic_id.starts_with("http://") || pic_id.starts_with("https://") {
        let key = format!("direct|{}", pic_id);
        let bytes_cache = PIC_BYTES.get_or_init(|| Mutex::new(PicBytesMap::new()));
        if let Some((bytes, ct)) = bytes_cache.lock().unwrap().get(&key) {
            return Ok((bytes.clone(), ct.clone()));
        }
        let resp = client()?
            .get(pic_id)
            .header("User-Agent", UA_BROWSER)
            .send()
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("封面服务器返回 {}", resp.status()));
        }
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("image/jpeg")
            .to_string();
        let bytes = resp.bytes().map_err(|e| e.to_string())?.to_vec();
        let mut g = bytes_cache.lock().unwrap();
        if g.len() >= PIC_CACHE_LIMIT {
            g.clear();
        }
        g.insert(key, (bytes.clone(), ct.clone()));
        return Ok((bytes, ct));
    }

    let size = size.clamp(96, 1000);
    let key = format!("{}|{}|{}", map_source(source), pic_id, size);

    let bytes_cache = PIC_BYTES.get_or_init(|| Mutex::new(PicBytesMap::new()));
    if let Some((bytes, ct)) = bytes_cache.lock().unwrap().get(&key) {
        return Ok((bytes.clone(), ct.clone()));
    }

    let url = resolve_pic_cached(source, pic_id, size)?;
    let resp = client()?
        .get(&url)
        .header("User-Agent", "Mozilla/5.0")
        .header("Referer", "https://music.163.com/")
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("封面服务器返回 {}", resp.status()));
    }
    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_string();
    let bytes = resp.bytes().map_err(|e| e.to_string())?.to_vec();

    let mut g = bytes_cache.lock().unwrap();
    if g.len() >= PIC_CACHE_LIMIT {
        g.clear();
    }
    g.insert(key, (bytes.clone(), ct.clone()));
    Ok((bytes, ct))
}

/// 网易云官方歌词接口（无需密钥，带翻译歌词，不占第三方额度）
fn lyric_netease(id: &str) -> Result<serde_json::Value, String> {
    let url = format!(
        "https://music.163.com/api/song/lyric?id={}&lv=1&kv=1&tv=-1",
        urlencoding::encode(id)
    );
    let body = http_get(&url)?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let lyric = v
        .pointer("/lrc/lyric")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    if lyric.trim().is_empty() {
        return Err("暂无歌词".to_string());
    }
    let tlyric = v
        .pointer("/tlyric/lyric")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    Ok(serde_json::json!({ "lyric": lyric, "tlyric": tlyric }))
}

/// 取歌词：返回 { lyric, tlyric }。
/// 网易云曲目优先官方接口（带翻译），失败或其它源回退 GD Studio；
/// 接口限流返回纯文本时原样透传给前端解析。
pub fn lyric(source: &str, id: &str) -> Result<serde_json::Value, String> {
    let src = map_source(source);
    if src == "netease" {
        if let Ok(v) = lyric_netease(id) {
            return Ok(v);
        }
    }
    let url = format!(
        "{}?types=lyric&source={}&id={}",
        API,
        src,
        urlencoding::encode(id)
    );
    let body = http_get(&url)?;
    match serde_json::from_str::<serde_json::Value>(&body) {
        Ok(v) => Ok(serde_json::json!({
            "lyric": v.get("lyric").and_then(|x| x.as_str()).unwrap_or(""),
            "tlyric": v.get("tlyric").and_then(|x| x.as_str()).unwrap_or("")
        })),
        Err(_) => Ok(serde_json::json!({ "lyric": body, "tlyric": "" })),
    }
}

/// 音质降级顺序：优先指定档位，之后只兜底 320k / 128k（减少接口请求次数）
fn quality_order(preferred: &str) -> Vec<&str> {
    let mut order: Vec<&str> = Vec::new();
    if QUALITIES.contains(&preferred) {
        order.push(preferred);
    }
    for q in ["320k", "128k"] {
        if !order.contains(&q) {
            order.push(q);
        }
    }
    order
}

/// 归一化音质参数（非法值回退 320k）
pub fn normalize_quality(q: &str) -> &'static str {
    match q {
        "128k" => "128k",
        "320k" => "320k",
        "flac" => "flac",
        "flac24bit" => "flac24bit",
        _ => "320k",
    }
}

/// 切换音源脚本后清空取链缓存（成功与失败缓存都清），让新脚本立刻生效
pub fn clear_url_cache() {
    if let Some(c) = URL_CACHE.get() {
        if let Ok(mut g) = c.lock() {
            g.clear();
        }
    }
    if let Some(f) = URL_FAILS.get() {
        if let Ok(mut g) = f.lock() {
            g.clear();
        }
    }
}

/// 用洛雪脚本解析播放地址，含音质降级
pub fn play_url(script: &str, track: &Track, preferred: &str) -> Result<(String, String), String> {
    let order = quality_order(preferred);

    let singer = track.artists.join("、");
    let cache_key = format!("{}|{}|{}", track.source, track.id, preferred);
    let cache = URL_CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    if let Some((u, q, t)) = cache.lock().unwrap().get(&cache_key) {
        if t.elapsed() < Duration::from_secs(1200) {
            return Ok((u.clone(), q.clone()));
        }
    }
    let fails = URL_FAILS.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    if let Some(t) = fails.lock().unwrap().get(&cache_key) {
        if t.elapsed() < URL_FAIL_TTL {
            return Err("该歌曲暂时无法播放".to_string());
        }
    }
    let mut last_err = String::new();
    for q in order {
        let info = MusicInfo {
            name: track.name.clone(),
            singer: singer.clone(),
            source: track.source.clone(),
            songmid: track.id.clone(),
            quality: q.to_string(),
        };
        match lx_engine::resolve_url(script, &info) {
            Ok(url) if url.starts_with("http") => {
                cache.lock().unwrap().insert(
                    cache_key.clone(),
                    (url.clone(), q.to_string(), Instant::now()),
                );
                return Ok((url, q.to_string()));
            }
            Ok(_) => {
                last_err = "返回的地址无效".to_string();
                eprintln!("[play_url] {} {} 地址无效", q, track.name);
            }
            Err(e) => {
                last_err = e.clone();
                eprintln!("[play_url] {} {} 失败: {}", q, track.name, e);
            }
        }
    }
    let rate_limited = is_gd(API) && gd_cooling(API)
        || last_err.contains("限流")
        || last_err.contains("冷却")
        || last_err.contains("429");
    if !rate_limited {
        fails.lock().unwrap().insert(cache_key, Instant::now());
    }
    Err(if last_err.is_empty() {
        "取链失败".to_string()
    } else {
        last_err
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_mapping() {
        assert_eq!(map_source("wy"), "netease");
        assert_eq!(map_source("kw"), "kuwo");
        assert_eq!(map_source("tx"), "tencent");
        assert_eq!(map_source("kg"), "kugou");
        assert_eq!(map_source("mg"), "migu");
        assert_eq!(map_source("unknown"), "netease");
    }

    #[test]
    fn relevance_puts_original_first() {
        let tr = |name: &str, artists: &[&str]| Track {
            id: "1".into(),
            name: name.into(),
            artists: artists.iter().map(|s| s.to_string()).collect(),
            album: String::new(),
            source: "netease".into(),
            pic_url: String::new(),
            lyric_id: String::new(),
        };
        let original = tr("稻香", &["周杰伦"]);
        let piano = tr("稻香 (钢琴版)", &["纯韵瀚"]);
        let live = tr("稻香 (Live)", &["小屿"]);
        let cover = tr("稻香 (治愈版)", &["周杰伦/翻唱者"]);
        // 搜「周杰伦 稻香」：原版第一，翻唱 / Live / 钢琴版全部靠后
        let scores = [
            relevance("周杰伦 稻香", &original),
            relevance("周杰伦 稻香", &piano),
            relevance("周杰伦 稻香", &live),
            relevance("周杰伦 稻香", &cover),
        ];
        assert!(scores[0] > scores[1], "{scores:?}");
        assert!(scores[0] > scores[2], "{scores:?}");
        assert!(scores[0] > scores[3], "{scores:?}");
        // 只搜歌名时原版同样第一
        let s0 = relevance("稻香", &original);
        let s1 = relevance("稻香", &piano);
        assert!(s0 > s1, "{s0} vs {s1}");
        // 排序函数：稳定且按分降序
        let list = vec![piano, original.clone(), live];
        let sorted = sort_by_relevance("周杰伦 稻香", list);
        assert_eq!(sorted[0].name, "稻香");
        assert_eq!(sorted[0].id, original.id);
    }

    #[test]
    fn quality_normalization() {
        assert_eq!(normalize_quality("flac"), "flac");
        assert_eq!(normalize_quality("flac24bit"), "flac24bit");
        assert_eq!(normalize_quality("128k"), "128k");
        assert_eq!(normalize_quality("bogus"), "320k");
        assert_eq!(normalize_quality(""), "320k");
    }

    #[test]
    fn quality_order_puts_preferred_first() {
        assert_eq!(quality_order("flac"), vec!["flac", "320k", "128k"]);
        assert_eq!(quality_order("320k"), vec!["320k", "128k"]);
        assert_eq!(quality_order("bogus"), vec!["320k", "128k"]);
    }
}
