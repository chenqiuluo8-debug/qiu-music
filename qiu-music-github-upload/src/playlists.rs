//! 歌单：持久化存储 + 文本/网易云/洛雪 .lxmc 导入。
//!
//! 数据保存在用户数据目录的 `playlists.json`（与收藏同目录）。
//! 收藏（♥）不再单独占一个「我的收藏」文件夹，而是直接写入「我喜欢的音乐」
//! 这个普通歌单；歌单页里没有任何特殊文件夹，全部是平等的可删可改歌单。
//! 导入方式：
//! 1. 粘贴网易云歌单链接 / 歌单 ID，直接读取整单曲目；
//! 2. 粘贴纯文本 / m3u 播放列表 / JSON 数组（每行「歌名」或「歌名 - 歌手」），逐首搜索匹配；
//! 3. 洛雪音乐导出的 .lxmc 歌单文件（gzip 压缩 JSON，含平台、id、hash 与封面直链）。

use crate::music::{self, Track};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// 单次最多导入的曲目数
pub const MAX_TRACKS: usize = 1000;
/// 文本列表方式单次最多搜索的行数
pub const MAX_IMPORT_LINES: usize = 80;
/// 最多保留的歌单数量
const MAX_PLAYLISTS: usize = 50;
/// 收藏（♥）写入的歌单名与来源标记
pub const LIKED_NAME: &str = "我喜欢的音乐";
pub const LIKED_SOURCE: &str = "liked";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    /// 来源标记：`netease:<歌单id>` 或 `text`
    pub source: String,
    /// 歌单封面（可选）
    #[serde(default)]
    pub cover: String,
    pub created_at: u64,
    pub tracks: Vec<Track>,
}

static PLAYLISTS: OnceLock<Mutex<Vec<Playlist>>> = OnceLock::new();
static SEQ: AtomicU64 = AtomicU64::new(0);

fn store_path() -> PathBuf {
    crate::favorites::data_dir().join("playlists.json")
}

fn load_from_disk() -> Vec<Playlist> {
    fs::read_to_string(store_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn persist(items: &[Playlist]) {
    let path = store_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(items) {
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, json).is_ok() && fs::rename(&tmp, &path).is_err() {
            let _ = fs::remove_file(&path);
            let _ = fs::rename(&tmp, &path);
        }
    }
}

fn store() -> &'static Mutex<Vec<Playlist>> {
    PLAYLISTS.get_or_init(|| Mutex::new(load_from_disk()))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn new_id() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("pl{ms:x}{n:x}")
}

/// 全部歌单（最新导入的在前）
pub fn all() -> Vec<Playlist> {
    store().lock().map(|g| g.clone()).unwrap_or_default()
}

/// 按 id 取歌单
pub fn get(id: &str) -> Option<Playlist> {
    store()
        .lock()
        .ok()
        .and_then(|g| g.iter().find(|p| p.id == id).cloned())
}

/// 删除歌单，返回是否真的删除了
pub fn remove(id: &str) -> bool {
    let mut g = match store().lock() {
        Ok(g) => g,
        Err(_) => return false,
    };
    let before = g.len();
    g.retain(|p| p.id != id);
    if g.len() != before {
        persist(&g);
        true
    } else {
        false
    }
}

/// 按来源标记找歌单（如 liked）
pub fn find_by_source(src: &str) -> Option<Playlist> {
    store()
        .lock()
        .ok()
        .and_then(|g| g.iter().find(|p| p.source == src).cloned())
}

/// 「我喜欢的音乐」歌单 id：不存在则自动创建一个空歌单
pub fn ensure_liked() -> Result<String, String> {
    if let Some(p) = find_by_source(LIKED_SOURCE) {
        return Ok(p.id);
    }
    let id = new_id();
    save(Playlist {
        id: id.clone(),
        name: LIKED_NAME.to_string(),
        source: LIKED_SOURCE.to_string(),
        cover: String::new(),
        created_at: now_secs(),
        tracks: Vec::new(),
    });
    Ok(id)
}

/// 往歌单末尾追加一首（按 source+id 去重），返回是否真的加入
pub fn add_track(pl_id: &str, track: Track) -> Result<bool, String> {
    let mut g = store().lock().map_err(|_| "内部错误".to_string())?;
    let Some(pl) = g.iter_mut().find(|p| p.id == pl_id) else {
        return Err("歌单不存在".to_string());
    };
    if pl
        .tracks
        .iter()
        .any(|t| t.id == track.id && t.source == track.source)
    {
        return Ok(false);
    }
    if pl.tracks.len() >= MAX_TRACKS {
        return Err("歌单曲目已达上限（1000 首）".to_string());
    }
    pl.tracks.push(track);
    persist(&g);
    Ok(true)
}

/// 从歌单移除一首（track_source 为空时按任意来源匹配 id）
pub fn remove_track(pl_id: &str, track_id: &str, track_source: &str) -> bool {
    let Ok(mut g) = store().lock() else {
        return false;
    };
    let Some(pl) = g.iter_mut().find(|p| p.id == pl_id) else {
        return false;
    };
    let before = pl.tracks.len();
    pl.tracks
        .retain(|t| t.id != track_id || (!track_source.is_empty() && t.source != track_source));
    if pl.tracks.len() != before {
        persist(&g);
        true
    } else {
        false
    }
}

/// 新建空歌单
pub fn create_named(name: &str) -> Result<Playlist, String> {
    let name = name.trim().chars().take(40).collect::<String>();
    if name.is_empty() {
        return Err("歌单名称不能为空".to_string());
    }
    Ok(save(Playlist {
        id: new_id(),
        name,
        source: "local".to_string(),
        cover: String::new(),
        created_at: now_secs(),
        tracks: Vec::new(),
    }))
}

/// 收藏数据迁移：旧版独立 favorites.json 并入「我喜欢的音乐」歌单后清空，
/// 之后收藏全部写入歌单，歌单页不再有任何特殊文件夹。
pub fn migrate_favorites() {
    let favs = crate::favorites::all();
    if favs.is_empty() {
        return;
    }
    if let Ok(liked) = ensure_liked() {
        for f in favs {
            let _ = add_track(&liked, f.track);
        }
    }
    crate::favorites::clear();
    tracing::info!("旧收藏已迁移到「{LIKED_NAME}」歌单");
}

fn save(pl: Playlist) -> Playlist {
    if let Ok(mut g) = store().lock() {
        g.insert(0, pl.clone());
        if g.len() > MAX_PLAYLISTS {
            g.truncate(MAX_PLAYLISTS);
        }
        persist(&g);
    }
    pl
}

fn digits_after(s: &str, pat: &str) -> Option<String> {
    let i = s.find(pat)?;
    let rest = &s[i + pat.len()..];
    let d: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if (5..=12).contains(&d.len()) {
        Some(d)
    } else {
        None
    }
}

/// 从粘贴内容中识别网易云歌单 ID：纯数字 ID、歌单链接、带 `id=` 的分享文案均可
pub fn parse_netease_ref(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if t.chars().all(|c| c.is_ascii_digit()) && (5..=12).contains(&t.len()) {
        return Some(t.to_string());
    }
    let linky = t.contains("music.163.com") || t.contains("163cn.tv") || t.contains("playlist");
    if linky {
        return digits_after(t, "id=").or_else(|| digits_after(t, "playlist/"));
    }
    None
}

/// 去掉路径、序号前缀（"1. " / "1、" / "01 - "）与常见音频扩展名
fn clean_line(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    // m3u 里常见完整路径：只取最后一段文件名
    if let Some(pos) = s.rfind(['/', '\\']) {
        s = s[pos + 1..].to_string();
    }
    let digits = s.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits <= 3 {
        let rest = s[digits..].trim_start();
        if let Some(r) = rest
            .strip_prefix('.')
            .or_else(|| rest.strip_prefix('、'))
            .or_else(|| rest.strip_prefix(')'))
            .or_else(|| rest.strip_prefix('-'))
        {
            s = r.trim_start().to_string();
        }
    }
    let lower = s.to_ascii_lowercase();
    for ext in [".mp3", ".flac", ".m4a", ".wav", ".ape", ".ogg", ".aac"] {
        if lower.ends_with(ext) && s.len() > ext.len() {
            s.truncate(s.len() - ext.len());
            break;
        }
    }
    s.trim().to_string()
}

fn clean_lines(lines: Vec<String>) -> Vec<String> {
    lines
        .into_iter()
        .map(|l| clean_line(&l))
        .filter(|l| !l.is_empty())
        .collect()
}

/// 把粘贴文本解析成待搜索的歌曲关键词列表。
/// 兼容：纯文本（每行「歌名」或「歌名 - 歌手」）、m3u/m3u8 播放列表（忽略 # 指令与扩展名）、JSON 数组。
pub fn parse_song_lines(text: &str) -> Vec<String> {
    let t = text.trim();
    if t.is_empty() {
        return Vec::new();
    }
    if t.starts_with('[') {
        if let Ok(serde_json::Value::Array(arr)) = serde_json::from_str::<serde_json::Value>(t) {
            let mut out = Vec::new();
            for it in arr {
                match it {
                    serde_json::Value::String(s) => out.push(s),
                    serde_json::Value::Object(o) => {
                        let name = o
                            .get("name")
                            .or_else(|| o.get("title"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        if name.is_empty() {
                            continue;
                        }
                        let artists: Vec<String> =
                            match o.get("artists").or_else(|| o.get("artist")) {
                                Some(serde_json::Value::String(s)) => vec![s.clone()],
                                Some(serde_json::Value::Array(a)) => a
                                    .iter()
                                    .filter_map(|x| x.as_str().map(String::from))
                                    .collect(),
                                _ => Vec::new(),
                            };
                        if artists.is_empty() {
                            out.push(name.to_string());
                        } else {
                            out.push(format!("{name} - {}", artists.join(" ")));
                        }
                    }
                    _ => {}
                }
            }
            let cleaned = clean_lines(out);
            if !cleaned.is_empty() {
                return cleaned;
            }
        }
    }
    clean_lines(
        t.lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(String::from)
            .collect(),
    )
}

/// 导入歌单：自动判断是网易云歌单引用还是歌曲列表文本。
pub fn import(text: &str, name_hint: Option<&str>) -> Result<Playlist, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("请粘贴歌单链接、歌单 ID 或歌曲列表".to_string());
    }
    let hint = name_hint
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let (name, source, cover, tracks) = if let Some(pid) = parse_netease_ref(text) {
        let (pl_name, cover, tracks) = music::netease_playlist(&pid)?;
        (
            hint.unwrap_or(pl_name),
            format!("netease:{pid}"),
            cover,
            tracks,
        )
    } else {
        let lines = parse_song_lines(text);
        if lines.is_empty() {
            return Err(
                "没有识别到歌曲：请粘贴网易云歌单链接/ID，或每行输入一首「歌名 - 歌手」"
                    .to_string(),
            );
        }
        let mut tracks: Vec<Track> = Vec::new();
        for line in lines.iter().take(MAX_IMPORT_LINES) {
            if let Ok(list) = music::search_netease(line, 1) {
                if let Some(t) = list.into_iter().next() {
                    tracks.push(t);
                }
            }
        }
        if tracks.is_empty() {
            return Err("没有搜索到匹配的歌曲，请检查歌名，或改用网易云歌单链接导入".to_string());
        }
        let name = hint.unwrap_or_else(|| format!("导入歌单（{} 首）", tracks.len()));
        (name, "text".to_string(), String::new(), tracks)
    };

    if tracks.is_empty() {
        return Err("歌单里没有歌曲".to_string());
    }
    let mut tracks = tracks;
    if tracks.len() > MAX_TRACKS {
        tracks.truncate(MAX_TRACKS);
    }
    Ok(save(Playlist {
        id: new_id(),
        name,
        source,
        cover,
        created_at: now_secs(),
        tracks,
    }))
}

// ---------- 洛雪音乐 .lxmc 歌单导入 ----------

/// 解析洛雪导出的 .lxmc 歌单文件：gzip 压缩的 JSON（type=playListPart_v2），
/// 兼容未压缩的 JSON。返回（歌单名, 曲目列表）。
pub fn parse_lxmc(bytes: &[u8]) -> Result<(String, Vec<Track>), String> {
    let json_bytes: Vec<u8> = if bytes.len() > 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(bytes)
            .read_to_end(&mut out)
            .map_err(|e| format!("歌单文件解压失败：{e}"))?;
        out
    } else {
        bytes.to_vec()
    };
    let v: Value =
        serde_json::from_slice(&json_bytes).map_err(|_| "不是有效的洛雪歌单文件".to_string())?;
    let data = v.get("data").unwrap_or(&v);
    let name = data
        .get("name")
        .and_then(Value::as_str)
        .map(|s| s.trim().chars().take(60).collect::<String>())
        .unwrap_or_else(|| "导入歌单".to_string());
    let list = data
        .get("list")
        .and_then(Value::as_array)
        .ok_or("歌单文件里没有曲目列表")?;
    let mut tracks: Vec<Track> = Vec::new();
    for item in list {
        if let Some(t) = track_from_lx(item) {
            tracks.push(t);
        }
    }
    if tracks.is_empty() {
        return Err("歌单里没有可识别的曲目".to_string());
    }
    tracks.truncate(MAX_TRACKS);
    Ok((name, tracks))
}

/// 洛雪曲目条目 -> Track。
/// 各平台取链用的主键不同：酷狗用 hash，酷我去 songId（rid），其余用 songId；
/// 封面优先用洛雪文件里带的直链（meta.picUrl）。
fn track_from_lx(item: &Value) -> Option<Track> {
    let name = item.get("name")?.as_str()?.trim().to_string();
    if name.is_empty() {
        return None;
    }
    let singer = item
        .get("singer")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let artists: Vec<String> = singer
        .split(['、', ',', '/', '&', ';'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let source = item
        .get("source")
        .and_then(Value::as_str)
        .unwrap_or("wy")
        .trim()
        .to_string();
    let meta = item.get("meta");
    let meta_val = |key: &str| -> Option<String> {
        let m = meta?;
        match m.get(key)? {
            Value::Number(n) => Some(n.to_string()),
            Value::String(s) => Some(s.clone()),
            _ => None,
        }
    };
    let raw_id = item
        .get("id")
        .and_then(Value::as_str)
        .map(|s| s.to_string())
        .unwrap_or_default();
    // 酷狗条目 id 形如 "songId_HASH"，取链主键是 hash
    let id = match source.as_str() {
        "kg" => meta_val("hash")
            .or_else(|| raw_id.split('_').nth(1).map(|s| s.to_string()))
            .or_else(|| meta_val("songId"))?,
        "kw" => meta_val("songId").or_else(|| raw_id.strip_prefix("kw_").map(|s| s.to_string()))?,
        _ => meta_val("songId")
            .or_else(|| raw_id.split('_').next().map(|s| s.to_string()))
            .filter(|s| !s.is_empty())?,
    };
    if id.is_empty() {
        return None;
    }
    let album = meta_val("albumName").unwrap_or_default();
    let pic_url = meta_val("picUrl").unwrap_or_default();
    Some(Track {
        id: id.clone(),
        name,
        artists,
        album,
        source,
        pic_url,
        lyric_id: id,
    })
}

/// 导入洛雪 .lxmc 歌单（服务端已解出原始字节）
pub fn import_lxmc(bytes: &[u8], name_hint: Option<&str>) -> Result<Playlist, String> {
    let (name, tracks) = parse_lxmc(bytes)?;
    let hint = name_hint
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Ok(save(Playlist {
        id: new_id(),
        name: hint.unwrap_or(name),
        source: "lxmc".to_string(),
        cover: String::new(),
        created_at: now_secs(),
        tracks,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_refs_and_lines() {
        assert_eq!(parse_netease_ref("123456789").as_deref(), Some("123456789"));
        assert_eq!(
            parse_netease_ref("https://music.163.com/#/playlist?id=24381616").as_deref(),
            Some("24381616")
        );
        assert_eq!(
            parse_netease_ref("https://music.163.com/playlist/24381616/1").as_deref(),
            Some("24381616")
        );
        assert_eq!(
            parse_netease_ref(
                "分享歌单《夜晚》: https://y.music.163.com/m/playlist?id=77777&userid=1"
            )
            .as_deref(),
            Some("77777")
        );
        assert_eq!(parse_netease_ref("周杰伦 - 晴天"), None);
        assert_eq!(parse_netease_ref("123"), None);

        let m3u = "#EXTM3U\n#EXTINF:240,周杰伦 - 晴天\nD:\\Music\\01. 晴天.mp3\n02、稻香.flac\n3) 七里香\n";
        assert_eq!(parse_song_lines(m3u), vec!["晴天", "稻香", "七里香"]);

        let json = r#"[{"name":"晴天","artists":["周杰伦"]},"夜曲 - 周杰伦"]"#;
        assert_eq!(
            parse_song_lines(json),
            vec!["晴天 - 周杰伦", "夜曲 - 周杰伦"]
        );
    }

    fn test_track(id: &str, name: &str) -> Track {
        Track {
            id: id.to_string(),
            name: name.to_string(),
            artists: vec!["周杰伦".to_string()],
            album: String::new(),
            source: "netease".to_string(),
            pic_url: String::new(),
            lyric_id: id.to_string(),
        }
    }

    #[test]
    fn liked_playlist_lifecycle() {
        let _guard = crate::favorites::TEST_DATA_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("melody_pl_liked_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        std::env::set_var("MELODY_DATA_DIR", &dir);

        let liked = ensure_liked().unwrap();
        assert_eq!(ensure_liked().unwrap(), liked, "重复调用复用同一歌单");
        // 追加 + 去重
        assert!(add_track(&liked, test_track("1", "稻香")).unwrap());
        assert!(!add_track(&liked, test_track("1", "稻香")).unwrap());
        // 不同来源同 id 视为不同歌
        let mut kg = test_track("1", "稻香");
        kg.source = "kg".to_string();
        assert!(add_track(&liked, kg).unwrap());
        assert_eq!(get(&liked).map(|p| p.tracks.len()), Some(2));
        // 按来源精确移除
        assert!(remove_track(&liked, "1", "kg"));
        assert!(!remove_track(&liked, "1", "kg"));
        assert_eq!(get(&liked).map(|p| p.tracks.len()), Some(1));
        // 新建歌单
        let pl = create_named("  深夜循环  ").unwrap();
        assert_eq!(pl.name, "深夜循环");
        assert_eq!(pl.source, "local");
        assert!(create_named("   ").is_err());
        // 旧收藏迁移：写入 favorites.json 后迁移并入 liked 并清空
        assert!(crate::favorites::add(test_track("9", "晴天")));
        migrate_favorites();
        assert_eq!(crate::favorites::len(), 0);
        let liked_now = find_by_source(LIKED_SOURCE).unwrap();
        assert!(liked_now.tracks.iter().any(|t| t.id == "9"));

        // 清理全部歌单，避免影响其它测试
        for p in all() {
            remove(&p.id);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_lxmc_roundtrip() {
        // 构造洛雪 playListPart_v2 结构：gzip 压缩后解析
        let raw = serde_json::json!({
            "type": "playListPart_v2",
            "data": {
                "id": "userlist_1",
                "name": "特别",
                "list": [
                    {
                        "id": "12139533_4151D27454E08EE27C60B11C2AEA46C4",
                        "name": "我知道你不爱我",
                        "singer": "威仔、格子兮",
                        "source": "kg",
                        "interval": "03:47",
                        "meta": {
                            "songId": 12139533,
                            "albumName": "我知道你不爱我",
                            "picUrl": "http://imge.kugou.com/stdmusic/480/a.jpg",
                            "hash": "4151D27454E08EE27C60B11C2AEA46C4"
                        }
                    },
                    {
                        "id": "kw_22055897",
                        "name": "怎么办我爱你",
                        "singer": "本兮",
                        "source": "kw",
                        "meta": { "songId": "22055897", "albumName": "流行网络歌" }
                    },
                    { "id": "bad", "name": "", "source": "wy" }
                ]
            }
        })
        .to_string();
        let mut gz = Vec::new();
        {
            use std::io::Write as _;
            let mut enc = flate2::write::GzEncoder::new(&mut gz, flate2::Compression::default());
            enc.write_all(raw.as_bytes()).unwrap();
            enc.finish().unwrap();
        }
        // gzip 头字节
        assert_eq!(&gz[..2], &[0x1f, 0x8b]);
        let (name, tracks) = parse_lxmc(&gz).unwrap();
        assert_eq!(name, "特别");
        assert_eq!(tracks.len(), 2);
        // 酷狗取链主键是 hash
        assert_eq!(tracks[0].id, "4151D27454E08EE27C60B11C2AEA46C4");
        assert_eq!(tracks[0].source, "kg");
        assert_eq!(tracks[0].artists, vec!["威仔", "格子兮"]);
        assert_eq!(tracks[0].album, "我知道你不爱我");
        assert_eq!(
            tracks[0].pic_url,
            "http://imge.kugou.com/stdmusic/480/a.jpg"
        );
        // 酷我用 songId（rid）
        assert_eq!(tracks[1].id, "22055897");
        assert_eq!(tracks[1].source, "kw");
        // 未压缩 JSON 也能解析
        let (n2, t2) = parse_lxmc(raw.as_bytes()).unwrap();
        assert_eq!(n2, "特别");
        assert_eq!(t2.len(), 2);
        // 空列表报错
        assert!(
            parse_lxmc(br#"{"type":"playListPart_v2","data":{"name":"x","list":[]}}"#).is_err()
        );
        // 非法内容报错
        assert!(parse_lxmc(b"not-json").is_err());
    }

    #[test]
    fn playlist_storage_roundtrip() {
        let _guard = crate::favorites::TEST_DATA_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("melody_pl_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        std::env::set_var("MELODY_DATA_DIR", &dir);

        let pl = save(Playlist {
            id: new_id(),
            name: "测试歌单".to_string(),
            source: "text".to_string(),
            cover: String::new(),
            created_at: now_secs(),
            tracks: vec![Track {
                id: "s1".to_string(),
                name: "晴天".to_string(),
                artists: vec!["周杰伦".to_string()],
                album: String::new(),
                source: "netease".to_string(),
                pic_url: String::new(),
                lyric_id: "s1".to_string(),
            }],
        });
        assert_eq!(all().len(), 1);
        assert_eq!(get(&pl.id).map(|p| p.tracks.len()), Some(1));
        let saved: Vec<Playlist> =
            serde_json::from_str(&fs::read_to_string(dir.join("playlists.json")).unwrap()).unwrap();
        assert_eq!(saved[0].name, "测试歌单");
        assert!(remove(&pl.id));
        assert!(!remove(&pl.id));
        assert!(get(&pl.id).is_none());

        let _ = fs::remove_dir_all(&dir);
    }
}
