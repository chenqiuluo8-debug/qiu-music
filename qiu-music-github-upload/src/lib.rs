//! Melody - 沉浸式音乐播放器的核心库。
//!
//! 模块：
//! - `lx_engine`：洛雪音乐自定义源脚本引擎（QuickJS 沙箱）
//! - `music`：搜索 / 封面 / 歌词 / 取链数据层
//! - `recommend`：混合推荐引擎（内容画像 + 反馈学习 + MMR 打散 + 探索）
//! - `audio_out`：系统输出设备枚举与定向播放（cpal）
//! - `favorites`：个人收藏持久化
//! - `playlists`：导入歌单存储与解析
//! - `server`：HTTP 服务与 API（CLI 与桌面端共用）
//! - `web_assets`：编译期嵌入的前端资源

pub mod audio_out;
pub mod favorites;
pub mod lx_engine;
pub mod music;
pub mod playlists;
pub mod recommend;
pub mod server;
pub mod web_assets;
