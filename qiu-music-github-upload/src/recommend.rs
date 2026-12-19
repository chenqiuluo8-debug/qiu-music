//! 推荐引擎：由我设计的混合推荐策略。
//!
//! 思路（五条腿走路）：
//! 1. 冷启动：按一批风格关键词拉取候选池，保证任何流派都有货。
//! 2. 内容打分：从歌手/歌名/专辑提取"口味标签"（语种/情绪/流派/艺人），建用户画像。
//! 3. 反馈学习：like / skip / dislike 实时更新标签权重（喜欢加权、划走轻罚、不喜欢重罚）。
//! 4. 行为时长学习：记录每首歌 / 每位歌手的**实际收听时长、完成度与划过次数** ——
//!    听完（≥80% 或 ≥150 秒）强正向加权；听了一部分正向小幅加权；几秒内划走累计划走次数，
//!    达到阈值后对相应歌手 / 流派降权；这些行为统计持久化到 `taste.json`，越用越懂你。
//! 5. 多样性 + 探索：逐首 MMR 去同质化，并以小概率从高分候选中探索新歌。
//!
//! 结果是"越刷越懂你"的无限流，而不是固定歌单循环。

use crate::music::{search, Track};
use rand::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

/// 持久化行为文件里最多保留的条目数（防止长期使用后无限增长）
const MAX_BEHAVIOR_ENTRIES: usize = 400;

const SEED_KEYWORDS: &[&str] = &[
    // 先加载免费曲目占比高的风格，保证推荐流里有充足的可直接播放曲目
    "轻音乐",
    "钢琴",
    "古风",
    "治愈",
    "纯音乐",
    "ACG",
    "电子",
    "爵士",
    "民谣",
    "流行",
    "说唱",
    "摇滚",
    "英文歌",
    "周深",
    "毛不易",
    "周杰伦",
    "林俊杰",
    "陈奕迅",
    "薛之谦",
    "Taylor Swift",
    "Coldplay",
    "Ed Sheeran",
    "Billie Eilish",
];

#[derive(Debug, Clone, Serialize)]
pub struct ScoredTrack {
    pub track: Track,
    pub reason: String,
    pub score: f32,
}

#[derive(Debug, Default, Deserialize)]
pub struct Feedback {
    pub track_id: String,
    #[serde(default)]
    pub artists: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// like | skip | dislike | listen
    pub action: String,
    /// 本次实际收听秒数（skip / listen 时由前端上报）
    #[serde(default)]
    pub played: f32,
    /// 收听完成比例（已听时长 / 歌曲总时长，0~1）
    #[serde(default)]
    pub ratio: f32,
}

/// 持久化到 `taste.json` 的用户行为画像
#[derive(Debug, Default, Serialize, Deserialize)]
struct BehaviorFile {
    #[serde(default)]
    taste: HashMap<String, f32>,
    #[serde(default)]
    disliked_artists: Vec<String>,
    #[serde(default)]
    track_skips: HashMap<String, u32>,
    #[serde(default)]
    track_listens: HashMap<String, f32>,
    #[serde(default)]
    track_plays: HashMap<String, u32>,
    #[serde(default)]
    track_full: HashMap<String, u32>,
    #[serde(default)]
    artist_skips: HashMap<String, u32>,
    #[serde(default)]
    artist_plays: HashMap<String, u32>,
    #[serde(default)]
    artist_full: HashMap<String, u32>,
}

fn taste_file() -> std::path::PathBuf {
    crate::favorites::data_dir().join("taste.json")
}

pub struct Recommender {
    pool: Vec<Track>,
    /// 用户画像：标签 -> 权重
    taste: HashMap<String, f32>,
    disliked_artists: HashSet<String>,
    history: HashSet<String>,
    last_artists: Vec<String>,
    loaded_keywords: HashSet<String>,
    rng: rand::rngs::StdRng,
    // ---- 收听行为统计（时长 / 完成度 / 划过次数）----
    track_skips: HashMap<String, u32>,
    track_listens: HashMap<String, f32>,
    track_plays: HashMap<String, u32>,
    track_full: HashMap<String, u32>,
    artist_skips: HashMap<String, u32>,
    artist_plays: HashMap<String, u32>,
    artist_full: HashMap<String, u32>,
    persistent: bool,
}

impl Recommender {
    pub fn new() -> Self {
        Self {
            pool: Vec::new(),
            taste: HashMap::new(),
            disliked_artists: HashSet::new(),
            history: HashSet::new(),
            last_artists: Vec::new(),
            loaded_keywords: HashSet::new(),
            rng: StdRng::from_os_rng(),
            track_skips: HashMap::new(),
            track_listens: HashMap::new(),
            track_plays: HashMap::new(),
            track_full: HashMap::new(),
            artist_skips: HashMap::new(),
            artist_plays: HashMap::new(),
            artist_full: HashMap::new(),
            persistent: false,
        }
    }

    /// 带行为画像持久化的推荐器（服务启动时使用：读取 `taste.json`，每次反馈后写回）
    pub fn with_persistence() -> Self {
        let mut rec = Self::new();
        rec.persistent = true;
        let Ok(text) = std::fs::read_to_string(taste_file()) else {
            return rec;
        };
        let Ok(f) = serde_json::from_str::<BehaviorFile>(&text) else {
            return rec;
        };
        rec.taste = f.taste;
        rec.disliked_artists = f.disliked_artists.into_iter().collect();
        rec.track_skips = f.track_skips;
        rec.track_listens = f.track_listens;
        rec.track_plays = f.track_plays;
        rec.track_full = f.track_full;
        rec.artist_skips = f.artist_skips;
        rec.artist_plays = f.artist_plays;
        rec.artist_full = f.artist_full;
        rec
    }

    fn persist_behavior(&self) {
        if !self.persistent {
            return;
        }
        let mut f = BehaviorFile {
            taste: self.taste.clone(),
            disliked_artists: self.disliked_artists.iter().cloned().collect(),
            track_skips: self.track_skips.clone(),
            track_listens: self.track_listens.clone(),
            track_plays: self.track_plays.clone(),
            track_full: self.track_full.clone(),
            artist_skips: self.artist_skips.clone(),
            artist_plays: self.artist_plays.clone(),
            artist_full: self.artist_full.clone(),
        };
        trim_map(&mut f.taste, MAX_BEHAVIOR_ENTRIES, |v| v.abs());
        trim_map(&mut f.track_skips, MAX_BEHAVIOR_ENTRIES, |v| *v as f32);
        trim_map(&mut f.track_listens, MAX_BEHAVIOR_ENTRIES, |v| *v);
        trim_map(&mut f.track_plays, MAX_BEHAVIOR_ENTRIES, |v| *v as f32);
        trim_map(&mut f.track_full, MAX_BEHAVIOR_ENTRIES, |v| *v as f32);
        trim_map(&mut f.artist_skips, MAX_BEHAVIOR_ENTRIES, |v| *v as f32);
        trim_map(&mut f.artist_plays, MAX_BEHAVIOR_ENTRIES, |v| *v as f32);
        trim_map(&mut f.artist_full, MAX_BEHAVIOR_ENTRIES, |v| *v as f32);
        let path = taste_file();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(&f) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() && std::fs::rename(&tmp, &path).is_err() {
                let _ = std::fs::remove_file(&path);
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    /// 从种子关键词构建候选池（惰性：每次调用补一批，避免首屏太慢）
    pub fn warmup(&mut self, rounds: usize) {
        for _ in 0..rounds {
            let next = SEED_KEYWORDS
                .iter()
                .find(|k| !self.loaded_keywords.contains(**k))
                .copied();
            match next {
                Some(kw) => {
                    if let Ok(mut tracks) = search(kw, "wy", 20) {
                        self.pool.append(&mut tracks);
                    }
                    self.loaded_keywords.insert(kw.to_string());
                }
                None => {
                    // 全部加载完则随机挑一个刷新池子
                    if let Some(kw) = SEED_KEYWORDS.choose(&mut self.rng) {
                        if let Ok(mut tracks) = search(kw, "wy", 15) {
                            self.pool.append(&mut tracks);
                        }
                    }
                }
            }
        }
        self.dedup_pool();
    }

    fn dedup_pool(&mut self) {
        let mut seen = HashSet::new();
        self.pool.retain(|t| {
            let key = format!(
                "{}|{}",
                normalize(&t.name),
                t.artists.first().cloned().unwrap_or_default()
            );
            seen.insert(key)
        });
    }

    /// 提取内容标签
    fn tags_of(track: &Track) -> Vec<String> {
        let mut tags = Vec::new();
        for a in &track.artists {
            tags.push(format!("artist:{}", normalize(a)));
        }
        let text = format!("{} {}", track.name, track.album);
        let low = text.to_lowercase();
        let dict: &[(&str, &str)] = &[
            ("古风", "genre:古风"),
            ("国风", "genre:古风"),
            ("中国风", "genre:古风"),
            ("摇滚", "genre:摇滚"),
            ("rock", "genre:摇滚"),
            ("metal", "genre:摇滚"),
            ("民谣", "genre:民谣"),
            ("folk", "genre:民谣"),
            ("电子", "genre:电子"),
            ("edm", "genre:电子"),
            ("dj", "genre:电子"),
            ("爵士", "genre:爵士"),
            ("jazz", "genre:爵士"),
            ("说唱", "genre:说唱"),
            ("rap", "genre:说唱"),
            ("hip", "genre:说唱"),
            ("钢琴", "genre:钢琴"),
            ("piano", "genre:钢琴"),
            ("轻音乐", "genre:轻音乐"),
            ("治愈", "mood:治愈"),
            ("古典", "genre:古典"),
            ("classical", "genre:古典"),
            ("live", "mood:现场"),
            ("remix", "mood:混音"),
            ("英语", "lang:英文"),
            ("英文", "lang:英文"),
            ("日语", "lang:日文"),
            ("韩语", "lang:韩文"),
            ("韩文", "lang:韩文"),
        ];
        for (kw, tag) in dict {
            if low.contains(kw) {
                tags.push(tag.to_string());
            }
        }
        let mut seen = HashSet::new();
        tags.retain(|tag| seen.insert(tag.clone()));
        tags
    }

    /// 单曲打分 = 画像匹配 + 平滑后的行为偏好 + 轻量条目信息先验
    fn score(&self, track: &Track) -> (f32, String) {
        let tags = Self::tags_of(track);
        let mut s: f32 = 0.0;
        let mut matched: Vec<&str> = Vec::new();
        for tag in &tags {
            if let Some(w) = self.taste.get(tag) {
                s += *w;
                if *w > 0.0 {
                    matched.push(tag);
                }
            }
        }

        let first_artist = track.artists.first().map(|s| s.as_str()).unwrap_or("");
        let disliked = self.disliked_artists.contains(first_artist);
        if disliked {
            s -= 10.0;
        }

        // ---- 行为时长 / 划过次数加权 ----
        // 歌手维度：划过次数越多惩罚越重（按划走占播放尝试的比例加权），完整听完越多越加分
        let a_skips = *self.artist_skips.get(first_artist).unwrap_or(&0) as f32;
        let a_plays = *self.artist_plays.get(first_artist).unwrap_or(&0) as f32;
        let a_full = *self.artist_full.get(first_artist).unwrap_or(&0) as f32;
        let artist_attempts = a_skips + a_plays;
        let artist_confidence = artist_attempts / (artist_attempts + 1.5);
        let artist_skip_rate = (a_skips + 1.0) / (artist_attempts + 2.0);
        let artist_skip_signal = (artist_skip_rate - 0.5).max(0.0) * artist_confidence;
        s -= artist_skip_signal * 6.0;
        s += (a_full / (a_plays + 1.0)).clamp(0.0, 1.0) * artist_confidence * 2.5;

        // 单曲维度使用相同的平滑方式，避免一次划走就大幅改变排序
        let t_skips = *self.track_skips.get(&track.id).unwrap_or(&0) as f32;
        let t_listens = *self.track_listens.get(&track.id).unwrap_or(&0.0);
        let t_plays = *self.track_plays.get(&track.id).unwrap_or(&0) as f32;
        let t_full = *self.track_full.get(&track.id).unwrap_or(&0) as f32;
        let track_attempts = t_skips + t_plays;
        let track_confidence = track_attempts / (track_attempts + 1.5);
        let track_skip_rate = (t_skips + 1.0) / (track_attempts + 2.0);
        s -= (track_skip_rate - 0.5).max(0.0) * track_confidence * 4.0;
        s += (t_full / (t_plays + 1.0)).clamp(0.0, 1.0) * track_confidence * 2.0;
        if t_listens >= 40.0 && t_full == 0.0 {
            s += 0.4;
        }

        // 避免刚刚出现过的歌手连播
        if self.last_artists.iter().any(|a| a == first_artist) {
            s -= 3.5;
        }
        // 简介热度先验：有封面/专辑信息更可能是完整条目
        if !track.album.is_empty() {
            s += 0.2;
        }
        let reason = if disliked {
            "减少推荐该歌手".to_string()
        } else if artist_skip_signal > 0.25 && a_skips >= 2.0 && a_skips > a_full {
            format!("你最近常划走 {}，先少推一些", first_artist)
        } else if a_full > 0.0 && matched.iter().any(|t| t.starts_with("artist:")) {
            format!("你常听完 {}", first_artist)
        } else if let Some(t) = matched.first() {
            format!("因为你喜欢 {}", pretty_tag(t))
        } else if self.taste.is_empty() {
            "热门推荐".to_string()
        } else {
            "为你探索新歌".to_string()
        };
        (s, reason)
    }

    /// 生成一刷（默认 8 首），每选一首后重新计算 MMR 多样性分
    pub fn next_feed(&mut self, n: usize) -> Vec<ScoredTrack> {
        if n == 0 {
            return Vec::new();
        }
        if self.pool.len() < 30 {
            self.warmup(4);
        }
        if self.pool.is_empty() {
            return Vec::new();
        }

        let mut candidates: Vec<(f32, String, Track)> = self
            .pool
            .iter()
            .filter(|t| !self.history.contains(&t.id))
            .map(|t| {
                let (s, r) = self.score(t);
                (s, r, t.clone())
            })
            .collect();

        if candidates.is_empty() {
            self.history.clear();
            candidates = self
                .pool
                .iter()
                .map(|t| {
                    let (s, r) = self.score(t);
                    (s, r, t.clone())
                })
                .collect();
        }

        let mut picked: Vec<ScoredTrack> = Vec::new();
        let mut selected_tracks: Vec<Track> = Vec::new();
        while !candidates.is_empty() && picked.len() < n {
            let explore = picked.is_empty() && self.rng.random::<f32>() < 0.12;
            let index = if explore {
                candidates
                    .sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                self.rng.random_range(0..candidates.len().min(8))
            } else {
                candidates
                    .iter()
                    .enumerate()
                    .map(|(index, (score, _, track))| {
                        let redundancy = selected_tracks
                            .iter()
                            .map(|selected| track_similarity(track, selected))
                            .fold(0.0_f32, f32::max);
                        let recent_artist = track.artists.first().map(String::as_str).unwrap_or("");
                        let recent_penalty = if self.last_artists.iter().any(|a| a == recent_artist)
                        {
                            3.5
                        } else {
                            0.0
                        };
                        (index, *score - redundancy * 4.0 - recent_penalty)
                    })
                    .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
                    .map(|(index, _)| index)
                    .unwrap_or(0)
            };
            let (score, reason, track) = candidates.remove(index);
            let first = track.artists.first().cloned().unwrap_or_default();
            self.history.insert(track.id.clone());
            self.last_artists.push(first);
            if self.last_artists.len() > 5 {
                self.last_artists.remove(0);
            }
            selected_tracks.push(track.clone());
            picked.push(ScoredTrack {
                track,
                reason,
                score,
            });
        }
        picked
    }

    /// 学习用户反馈：
    /// - like / dislike：直接调整标签权重（不喜欢还会拉黑歌手）
    /// - listen：按**实际收听时长与完成度**加权 —— 听完（≥80% 或 ≥150 秒）强正向，
    ///   听了一部分（≥45% 或 ≥40 秒）小幅正向，并记入单曲/歌手完整收听次数
    /// - skip：很快划走（<8 秒或 <12%）累计划过次数并降权，连续划走同一歌手会被明显降权；
    ///   听了较久（≥25 秒或 ≥40%）才切走的不算划走，给少量正向兴趣
    pub fn apply_feedback(&mut self, fb: Feedback) {
        let track_id = fb.track_id.clone();
        let first_artist = fb.artists.first().cloned().unwrap_or_default();
        let mut tags = if fb.tags.is_empty() {
            self.pool
                .iter()
                .find(|x| x.id == fb.track_id)
                .map(Self::tags_of)
                .unwrap_or_default()
        } else {
            fb.tags.clone()
        };
        if tags.is_empty() && !first_artist.is_empty() {
            tags.push(format!("artist:{}", normalize(&first_artist)));
        }
        let played = if fb.played.is_finite() {
            fb.played.clamp(0.0, 3600.0)
        } else {
            0.0
        };
        let ratio = if fb.ratio.is_finite() {
            fb.ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };

        match fb.action.as_str() {
            "listen" => {
                if played >= 3.0 || ratio > 0.0 {
                    *self.track_plays.entry(track_id.clone()).or_insert(0) += 1;
                    *self.track_listens.entry(track_id.clone()).or_insert(0.0) += played;
                    if !first_artist.is_empty() {
                        *self.artist_plays.entry(first_artist.clone()).or_insert(0) += 1;
                    }
                }
                let full = ratio >= 0.8 || played >= 150.0;
                let good = full || ratio >= 0.45 || played >= 40.0;
                if full {
                    *self.track_full.entry(track_id.clone()).or_insert(0) += 1;
                    if !first_artist.is_empty() {
                        *self.artist_full.entry(first_artist.clone()).or_insert(0) += 1;
                    }
                }
                let delta = if full {
                    1.6
                } else if good {
                    0.55
                } else if played >= 10.0 {
                    0.15
                } else {
                    0.0
                };
                if delta > 0.0 {
                    for tag in tags {
                        add_taste(&mut self.taste, tag, delta);
                    }
                }
            }
            "skip" => {
                let quick = played < 8.0 || ratio < 0.12;
                if quick {
                    *self.track_skips.entry(track_id.clone()).or_insert(0) += 1;
                    if !first_artist.is_empty() {
                        *self.artist_skips.entry(first_artist.clone()).or_insert(0) += 1;
                    }
                    // 带时长上报的快速划走罚得更明确；旧客户端无时长信息时保持轻罚
                    let delta = if played > 0.0 { -0.85 } else { -0.45 };
                    for tag in tags {
                        add_taste(&mut self.taste, tag, delta);
                    }
                } else if played >= 25.0 || ratio >= 0.4 {
                    for tag in tags {
                        add_taste(&mut self.taste, tag, 0.2);
                    }
                }
            }
            "like" => {
                for tag in tags {
                    add_taste(&mut self.taste, tag, 2.0);
                }
            }
            "dislike" => {
                if !first_artist.is_empty() {
                    self.disliked_artists.insert(first_artist.clone());
                }
                for tag in tags {
                    add_taste(&mut self.taste, tag, -4.0);
                }
            }
            _ => {}
        }
        self.persist_behavior();
    }

    pub fn pool_size(&self) -> usize {
        self.pool.len()
    }
}

impl Default for Recommender {
    fn default() -> Self {
        Self::new()
    }
}

fn normalize(s: &str) -> String {
    s.to_lowercase().replace(' ', "")
}

fn track_similarity(a: &Track, b: &Track) -> f32 {
    let artists_a: HashSet<String> = a.artists.iter().map(|artist| normalize(artist)).collect();
    let artists_b: HashSet<String> = b.artists.iter().map(|artist| normalize(artist)).collect();
    if artists_a.iter().any(|artist| artists_b.contains(artist)) {
        return 1.0;
    }

    let tags_a: HashSet<String> = Recommender::tags_of(a).into_iter().collect();
    let tags_b: HashSet<String> = Recommender::tags_of(b).into_iter().collect();
    let union = tags_a.union(&tags_b).count();
    if union == 0 {
        return 0.0;
    }
    0.35 * tags_a.intersection(&tags_b).count() as f32 / union as f32
}

fn pretty_tag(tag: &str) -> &str {
    tag.split(':').nth(1).unwrap_or(tag)
}

/// 写入标签权重并限制在 [-8, 12]
fn add_taste(taste: &mut HashMap<String, f32>, tag: String, delta: f32) {
    let e = taste.entry(tag).or_insert(0.0);
    *e = (*e + delta).clamp(-8.0, 12.0);
}

/// 持久化前裁剪：只保留权重绝对值最大的 max 条
fn trim_map<K, V>(map: &mut HashMap<K, V>, max: usize, weight: impl Fn(&V) -> f32)
where
    K: Clone + std::hash::Hash + Eq,
    V: Clone,
{
    if map.len() <= max {
        return;
    }
    let mut items: Vec<(K, V)> = map.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    items.sort_by(|a, b| {
        weight(&b.1)
            .partial_cmp(&weight(&a.1))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    items.truncate(max);
    *map = items.into_iter().collect();
}

/// 全局推荐器（axum 状态里用 Mutex 包裹）
pub type SharedRecommender = Mutex<Recommender>;

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, name: &str, artist: &str, album: &str) -> Track {
        Track {
            id: id.to_string(),
            name: name.to_string(),
            artists: vec![artist.to_string()],
            album: album.to_string(),
            source: "netease".to_string(),
            pic_url: String::new(),
            lyric_id: String::new(),
        }
    }

    #[test]
    fn tags_extract_artist_and_genre() {
        let t = track("1", "青花瓷 古风版", "周杰伦", "我很喜欢");
        let tags = Recommender::tags_of(&t);
        assert!(tags.contains(&"artist:周杰伦".to_string()));
        assert!(tags.contains(&"genre:古风".to_string()));
    }

    #[test]
    fn feedback_updates_taste_and_blacklists_artist() {
        let mut rec = Recommender::new();
        rec.apply_feedback(Feedback {
            track_id: "1".into(),
            artists: vec!["周杰伦".into()],
            tags: vec!["genre:古风".into()],
            action: "like".into(),
            ..Default::default()
        });
        assert_eq!(rec.taste.get("genre:古风"), Some(&2.0));

        rec.apply_feedback(Feedback {
            track_id: "2".into(),
            artists: vec!["某歌手".into()],
            tags: vec!["genre:说唱".into()],
            action: "dislike".into(),
            ..Default::default()
        });
        assert!(rec.disliked_artists.contains("某歌手"));
        assert_eq!(rec.taste.get("genre:说唱"), Some(&-4.0));
    }

    #[test]
    fn listen_duration_and_completion_update_taste() {
        let mut rec = Recommender::new();
        // 完整听完：强正向 + 记录完整收听
        rec.apply_feedback(Feedback {
            track_id: "s1".into(),
            artists: vec!["周杰伦".into()],
            tags: vec!["artist:周杰伦".into(), "genre:古风".into()],
            action: "listen".into(),
            played: 210.0,
            ratio: 0.92,
        });
        assert_eq!(rec.taste.get("genre:古风"), Some(&1.6));
        assert_eq!(rec.track_full.get("s1"), Some(&1));
        assert_eq!(rec.artist_full.get("周杰伦"), Some(&1));
        // 只听了一小段（15 秒）：轻微正向
        rec.apply_feedback(Feedback {
            track_id: "s2".into(),
            artists: vec!["某新人".into()],
            tags: vec!["genre:民谣".into()],
            action: "listen".into(),
            played: 15.0,
            ratio: 0.05,
        });
        assert_eq!(rec.taste.get("genre:民谣"), Some(&0.15));
    }

    #[test]
    fn quick_skips_penalize_song_artist_and_genre() {
        let mut rec = Recommender::new();
        for id in ["a", "b", "c"] {
            rec.apply_feedback(Feedback {
                track_id: id.into(),
                artists: vec!["划走歌手".into()],
                tags: vec!["artist:划走歌手".into(), "genre:说唱".into()],
                action: "skip".into(),
                played: 2.0,
                ratio: 0.04,
            });
        }
        assert_eq!(rec.track_skips.get("c"), Some(&1));
        assert_eq!(rec.artist_skips.get("划走歌手"), Some(&3));
        assert!((rec.taste.get("genre:说唱").copied().unwrap_or(0.0) + 2.55).abs() < 1e-3);

        // 同一歌手的候选歌曲得分应明显低于未被划走的对照组（多次取样取平均抵消探索噪声）
        let skipped = track("x1", "歌X", "划走歌手", "");
        let control = track("x2", "歌Y", "正常歌手", "");
        let avg = |t: &Track| -> f32 {
            let sum: f32 = (0..40).map(|_| rec.score(t).0).sum();
            sum / 40.0
        };
        assert!(avg(&skipped) + 1.5 < avg(&control));
    }

    #[test]
    fn skip_penalty_grows_with_evidence_instead_of_one_skip_overreacting() {
        let candidate = track("x", "歌曲", "歌手", "");
        let baseline = Recommender::new().score(&candidate).0;

        let mut one_skip = Recommender::new();
        one_skip.artist_skips.insert("歌手".into(), 1);
        let one_skip_penalty = baseline - one_skip.score(&candidate).0;

        let mut repeated_skips = Recommender::new();
        repeated_skips.artist_skips.insert("歌手".into(), 3);
        let repeated_skip_penalty = baseline - repeated_skips.score(&candidate).0;

        assert!(one_skip_penalty > 0.0);
        assert!(one_skip_penalty < 1.0);
        assert!(repeated_skip_penalty > one_skip_penalty);
    }

    #[test]
    fn behavior_stats_persist_and_reload() {
        let _guard = crate::favorites::TEST_DATA_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("melody_taste_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::env::set_var("MELODY_DATA_DIR", &dir);

        let mut rec = Recommender::with_persistence();
        rec.apply_feedback(Feedback {
            track_id: "p1".into(),
            artists: vec!["林俊杰".into()],
            tags: vec!["artist:林俊杰".into()],
            action: "listen".into(),
            played: 180.0,
            ratio: 0.9,
        });
        rec.apply_feedback(Feedback {
            track_id: "p2".into(),
            artists: vec!["某Rapper".into()],
            tags: vec!["genre:说唱".into()],
            action: "skip".into(),
            played: 1.5,
            ratio: 0.03,
        });
        assert!(dir.join("taste.json").exists());

        let reloaded = Recommender::with_persistence();
        assert_eq!(reloaded.artist_full.get("林俊杰"), Some(&1));
        assert_eq!(reloaded.artist_skips.get("某Rapper"), Some(&1));
        assert_eq!(reloaded.taste.get("genre:说唱"), Some(&-0.85));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn score_prefers_liked_artist_over_disliked() {
        let mut rec = Recommender::new();
        rec.taste.insert("artist:周杰伦".into(), 8.0);
        rec.taste.insert("artist:林俊杰".into(), -8.0);
        let liked = track("1", "歌A", "周杰伦", "");
        let disliked = track("2", "歌B", "林俊杰", "");
        assert!(
            rec.score(&liked).0 > rec.score(&disliked).0,
            "喜欢的歌手得分应高于不喜欢的歌手"
        );
    }

    #[test]
    fn dedup_pool_removes_duplicate_tracks() {
        let mut rec = Recommender::new();
        rec.pool = vec![
            track("1", "晴天", "周杰伦", ""),
            track("1", "晴天", "周杰伦", ""),
            track("2", "稻香", "周杰伦", ""),
        ];
        rec.dedup_pool();
        assert_eq!(rec.pool.len(), 2);
    }

    #[test]
    fn next_feed_respects_limit_and_records_history() {
        let mut rec = Recommender::new();
        // 放满池子，避免触发需要联网的 warmup
        rec.pool = (0..30)
            .map(|i| {
                track(
                    &i.to_string(),
                    &format!("歌{}", i),
                    &format!("歌手{}", i),
                    "",
                )
            })
            .collect();
        let picked = rec.next_feed(5);
        assert_eq!(picked.len(), 5);
        assert_eq!(rec.history.len(), 5);
    }

    #[test]
    fn next_feed_diversifies_artists_with_mmr() {
        let mut rec = Recommender::new();
        rec.pool = (0..30)
            .map(|i| {
                track(
                    &i.to_string(),
                    &format!("歌曲{}", i),
                    &format!("歌手{}", i / 3),
                    "",
                )
            })
            .collect();

        let picked = rec.next_feed(5);
        let artists: HashSet<&str> = picked
            .iter()
            .filter_map(|item| item.track.artists.first().map(String::as_str))
            .collect();
        assert_eq!(picked.len(), 5);
        assert_eq!(artists.len(), 5);
    }

    #[test]
    fn next_feed_with_zero_limit_does_not_fetch_or_select() {
        let mut rec = Recommender::new();
        assert!(rec.next_feed(0).is_empty());
        assert!(rec.pool.is_empty());
    }
}
