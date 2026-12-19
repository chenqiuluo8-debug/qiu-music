//! 个人收藏（喜欢的歌曲）持久化存储。
//! 数据保存在用户数据目录下的 `favorites.json`，可在「收藏」页随时查看和播放。

use crate::music::Track;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Favorite {
    pub track: Track,
    pub saved_at: u64,
}

static FAVORITES: OnceLock<Mutex<Vec<Favorite>>> = OnceLock::new();

/// 用户数据目录（收藏、歌单、音源脚本、运行标记都放在这里），可用 `MELODY_DATA_DIR` 覆盖
pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("MELODY_DATA_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    if cfg!(target_os = "windows") {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.is_empty() {
                return PathBuf::from(appdata).join("Melody");
            }
        }
    } else {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("melody");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.is_empty() {
                return PathBuf::from(home).join(".local/share/melody");
            }
        }
    }
    PathBuf::from(".melody")
}

fn store_path() -> PathBuf {
    data_dir().join("favorites.json")
}

fn load_from_disk() -> Vec<Favorite> {
    fs::read_to_string(store_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn persist(items: &[Favorite]) {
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

fn store() -> &'static Mutex<Vec<Favorite>> {
    FAVORITES.get_or_init(|| Mutex::new(load_from_disk()))
}

/// 全部收藏，最近收藏的在前
pub fn all() -> Vec<Favorite> {
    store().lock().map(|g| g.clone()).unwrap_or_default()
}

/// 收藏一首歌。已存在时刷新信息并移到最前，返回 false 表示不是新增。
pub fn add(track: Track) -> bool {
    let mut g = match store().lock() {
        Ok(g) => g,
        Err(_) => return false,
    };
    if let Some(pos) = g
        .iter()
        .position(|f| f.track.id == track.id && f.track.source == track.source)
    {
        let mut old = g.remove(pos);
        old.track = track;
        g.insert(0, old);
        persist(&g);
        return false;
    }
    let saved_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    g.insert(0, Favorite { track, saved_at });
    if g.len() > 500 {
        g.truncate(500);
    }
    persist(&g);
    true
}

/// 按歌曲 id 移除收藏
pub fn remove(id: &str) -> bool {
    let mut g = match store().lock() {
        Ok(g) => g,
        Err(_) => return false,
    };
    let before = g.len();
    g.retain(|f| f.track.id != id);
    if g.len() != before {
        persist(&g);
        true
    } else {
        false
    }
}

pub fn contains(id: &str) -> bool {
    store()
        .lock()
        .map(|g| g.iter().any(|f| f.track.id == id))
        .unwrap_or(false)
}

pub fn len() -> usize {
    store().lock().map(|g| g.len()).unwrap_or(0)
}

/// 清空收藏（v1.8 起收藏并入「我喜欢的音乐」歌单，旧数据迁移完成后调用）
pub fn clear() {
    if let Ok(mut g) = store().lock() {
        if !g.is_empty() {
            g.clear();
            persist(&g);
        }
    }
}

#[cfg(test)]
pub(crate) static TEST_DATA_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, name: &str) -> Track {
        Track {
            id: id.to_string(),
            name: name.to_string(),
            artists: vec!["测试歌手".to_string()],
            album: String::new(),
            source: "netease".to_string(),
            pic_url: String::new(),
            lyric_id: String::new(),
        }
    }

    #[test]
    fn favorite_lifecycle_and_persistence() {
        let _guard = TEST_DATA_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("melody_fav_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        std::env::set_var("MELODY_DATA_DIR", &dir);

        assert!(add(track("a1", "晴天")));
        assert!(add(track("a2", "稻香")));
        assert!(!add(track("a1", "晴天"))); // 重复收藏不算新增
        assert_eq!(len(), 2);
        assert!(contains("a1"));

        // 已持久化到磁盘，最新收藏在最前
        let saved: Vec<Favorite> =
            serde_json::from_str(&fs::read_to_string(dir.join("favorites.json")).unwrap()).unwrap();
        assert_eq!(saved[0].track.id, "a1");
        assert_eq!(saved.len(), 2);

        assert!(remove("a1"));
        assert!(!remove("a1"));
        assert_eq!(len(), 1);
        assert!(!contains("a1"));

        let _ = fs::remove_dir_all(&dir);
    }
}
