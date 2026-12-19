<div align="center">

# qiu music

**像刷视频一样听歌 —— 可安装的桌面音乐播放器，兼容洛雪音乐自定义音源协议**（原名 Melody，v1.5.0 起更名为 qiu music）

[![CI](https://github.com/yourname/melody/actions/workflows/ci.yml/badge.svg)](https://github.com/yourname/melody/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.75%2B-orange.svg)](https://www.rust-lang.org)
[![Tauri 2](https://img.shields.io/badge/Tauri-2-blue.svg)](https://tauri.app)

[English](#english) · [中文](#中文)

</div>

---

<a name="中文"></a>

## 中文

qiu music（原名 Melody）是一个用 **Rust** 写的桌面音乐播放器。它把「刷短视频」的交互搬到了听歌上：全屏卡片上下滑动，滑到哪首就播哪首，点 ❤ 收藏，不喜欢就划走，推荐会随之调整。

- **桌面应用**：Tauri 2 原生窗口（Windows 下用系统自带 WebView2），安装后从开始菜单启动，**不再打开浏览器**
- **洛雪音源协议**：内置 QuickJS 沙箱，真正加载并执行洛雪格式的 `.js` 音源脚本（`globalThis.lx`、`on / send / request`、`inited`、`musicUrl`）

### 特性

- 🖥️ **可安装桌面程序**：Tauri 2 + NSIS 安装包（`qiu music_x.y.z_x64-setup.exe`），当前用户安装，带蓝色音符图标；软件名、窗口标题与快捷方式均为 **qiu music**
- 🍎 **iOS 27 Liquid Glass 液态玻璃界面**：参考 iOS 27 对液态玻璃的精调（更均匀的折射、更高对比度、复杂背景下更清晰的透显、更立体的层次）打造 —— 清透底色 + 左上柔光折射 + 底部主色反光 + 高饱和提亮 + 均匀双层高光边；默认苹果蓝主色，叠加流动氛围光斑，动态背景可关闭
- 🎨 **界面颜色 + 四种玻璃材质 + 通透度**：设置 → 外观可自定义界面主色（7 个预设 + 取色器，品牌图标 / 进度条 / 开关 / 收藏高亮 / 主按钮统一跟随）；玻璃材质可选「模糊 / 亚克力 / 透光 / 液态玻璃」，并有 **玻璃通透度** 滑杆（30%–100%）实时控制底色浓淡与高光强度；模糊强度可调（8–48px）
- 🚀 **流畅度优化 + 120fps + 设置面板秒开**：桌面端解除垂直同步帧率上限，前端用 120Hz 动画泵驱动歌词、唱片旋转与光斑；离屏卡片跳过渲染；全站仅顶栏 / 迷你播放器 / 桌面歌词条保留 `backdrop-filter`，其余玻璃质感用渐变 + 内高光 + 描边实现，设置面板去掉整屏背景模糊与上移动画并启用 `content-visibility: auto`，打开设置不再卡顿；单实例运行，白屏环境自动切到「关沙箱 + ANGLE D3D11 独显硬件加速」兼容模式（并有软件渲染兜底）
- 🎤 **软件内歌词页**：逐行卡拉 OK 渐变高亮、当前句自动居中、点击任意行跳转到对应进度，带上一首 / 播放暂停 / 下一首 / 收藏；设置 → 歌词的「歌词页材质」（模糊 / 亚克力 / 透光 / 液态玻璃）统一控制**软件内所有文字**（主界面 / 卡片 / 歌词页）的质感
- 📝 **卡片实时歌词（放大）**：歌曲名称下方以更大字号显示当前歌词，跟随播放进度逐句刷新；卡片封面为圆形唱片样式，播放时旋转
- 🪟 **桌面歌词（无框纯文字）**：独立**完全透明、没有任何背景框 / 黑框 / 胶囊**的置顶悬浮窗，所有材质效果只作用在歌词文字本身；默认停靠屏幕底部居中、可拖动；**位置、尺寸、开关与锁定状态全部自动保存，关闭软件重启后仍停在原位并保持锁定**；当前句带卡拉 OK 进度 + 下一句预告；文字支持自定义**颜色、字号（18–52px）、透明度（30%–100%）与导入本地字体（ttf / otf / woff / woff2）**；材质可选 **透明 / 模糊 / 亚克力 / 透光 / 液态玻璃**；鼠标悬停可「锁定穿透 / 关闭歌词」，锁定后鼠标穿透操作桌面
- 📋 **歌单 = 收藏 + 导入 + 新建**：顶部只剩「推荐 / 搜索 / 歌单」三个标签；歌单页没有任何特殊文件夹，♥ 收藏直接写入普通歌单「我喜欢的音乐」（心形封面），与其它歌单完全平级；支持导入网易云歌单链接 / ID、纯文本歌单、m3u / m3u8 / JSON、**洛雪音乐导出的 .lxmc 歌单文件**（保留平台、曲目与封面）；可「＋ 新建歌单」，所有歌单都支持增删单曲；播放方式支持**顺序 / 随机 / 单曲循环**三态
- ⚙️ **设置面板**：所有设置修改都会写入后端文件 `%APPDATA%\Melody\settings.json` 并持久化；包含输出设备选择器（定向输出到指定声卡/耳机）、音量、音质（128k / 320k / FLAC / FLAC 24bit）、桌面歌词（开关 / 锁定 / 字号 / 文字颜色 / 透明度 / 导入字体 / 5 种文字材质）、歌词页材质（控制软件内全部文字）、歌词偏移、界面颜色与玻璃材质、通透度与模糊强度、动态氛围、**音源导入**、恢复内置
- 📱 **刷歌式交互**：全屏卡片竖向 scroll-snap，滑到即播，无限流
- 🔎 **多平台搜索 + 相关性排序**：搜索页支持洛雪式音源平台标签（聚合 / 小芸 / 小秋 / 小蜗），聚合模式并行查全部平台去重合并，并按相关性重排（搜「周杰伦 稻香」原版第一，翻唱 / Live / 钢琴版靠后）；结果行显示平台小标记
- ❤️ **个人收藏**：点卡片右侧 ❤ 收藏，直接写入歌单「我喜欢的音乐」；数据落盘持久化，重启不丢
- ✨ **无边框窗口 + 流体动效**：顶栏不显示软件名、颜色与内容融为一体，可整体拖动，右上角最小化 / 关闭；切换页面时按钮矩形沿高阻尼贝塞尔曲线向面板流体变形，标签栏液态指示器弹性滑动
- 🔁 **横竖屏切换**：卡片右侧按钮一键在竖屏 520×900 与横屏 900×560 间切换；方向写入 `settings.json`，正常退出后下次启动直接按上次方向创建窗口，只有再次点击才改变
- ⚡ **清晰封面背景 + 莫奈取色**：卡片与歌词页改用 1000px 高分辨率封面作背景（不再是 96px 小图放大糊背景），并从封面提取 Monet 风格三色调色板用于氛围着色 / 无封面回退；共享 HTTP 连接池 + 封面地址/图片两级服务端缓存 + 浏览器一周缓存 + 懒加载与预加载
- 🧠 **会学习的推荐**：内容标签画像 + **收听时长 / 完播率 / 划过次数按歌曲与艺人加权**（`taste.json` 持久化）+ 点赞/划走反馈学习 + MMR 多样性打散 + 探索因子（[算法细节](#推荐算法)）
- 🔌 **洛雪音源协议**：QuickJS 沙箱执行 `.js` 音源脚本，可直接替换成你自己的洛雪脚本
- 📦 **单文件 CLI**：同一份代码也能以单文件后台程序运行（前端与脚本编译期嵌入，任意目录可跑）
- 🧪 **有测试**：24 个单元测试覆盖引擎、推荐（含行为加权与画像持久化）、收藏、歌单（含洛雪 .lxmc 解析与 liked 歌单生命周期）、搜索相关性排序、音频输出、数据层、设置落盘和静态资源

### 快速开始

**方式一：桌面安装版（推荐）**

1. 到 [Releases](https://github.com/yourname/melody/releases) 下载 `qiu music_*_x64-setup.exe`（Windows）
2. 双击安装（安装到当前用户 `%LOCALAPPDATA%\qiu music`，无需管理员权限）
3. 从开始菜单 / 桌面启动 **qiu music**，原生窗口直接进入刷歌

**方式二：从源码构建桌面版**

需要 Rust 1.75+、Node.js 18+；Windows 10/11 自带 WebView2：

```bash
git clone https://github.com/yourname/melody.git
cd melody/desktop
npm install
npm run build          # 生成安装包到 src-tauri/target/release/bundle/nsis/
```

**方式三：命令行 / 浏览器版**

下载对应平台 CLI 压缩包运行 `start.bat` / `start.sh`，或：

```bash
cargo build --release
./target/release/melody        # 打开 http://127.0.0.1:7788
```

首次启动会在后台预热推荐池（需要联网），几秒后即可刷歌。

### 操作说明

| 操作 | 效果 |
| --- | --- |
| 上下滑动 / 滚轮 | 切换歌曲，滑到即播 |
| 右侧 ❤ | 收藏 / 取消收藏（同时作为「喜欢」参与推荐学习） |
| 右侧 ✕ | 不喜欢，拉黑该歌手并降权 |
| 右侧「词」/ 迷你播放器歌词按钮 | 打开软件内歌词页（逐行卡拉 OK、点击任意行跳转进度） |
| 右上角 ⚙️ 齿轮 | 打开设置：输出设备、音量、音质、桌面歌词（样式 / 字体 / 材质 / 锁定）、歌词页材质、歌词偏移、外观（界面颜色 / 玻璃材质 / 通透度 / 模糊强度 / 氛围）、音源、关于 |
| 卡片右侧 ⟳ | 横竖屏切换（竖屏 520×900 / 横屏 900×560），方向持久化，下次启动保持 |
| 歌词页 | 点击任意一行跳转到该句进度；上一首 / 播放暂停 / 下一首 / 收藏 |
| 桌面歌词悬浮窗 | 按住拖动（位置自动记忆，重启软件仍固定在上次位置）；鼠标悬停「锁定穿透 / 关闭歌词」（锁定状态重启保持）；材质与文字样式在 设置 → 桌面歌词 调整，锁定后也在那里解锁 |
| 顶部「歌单」 | 全部是平级歌单：♥ 收藏写入「我喜欢的音乐」，「＋ 新建歌单」随时创建，「＋ 导入歌单」支持网易云歌单链接 / ID、文本列表、**洛雪 .lxmc 文件**；进入歌单可播放、逐首移除、删除整单，支持**顺序 / 随机 / 单曲循环**三态切换 |
| 底部进度条 | 点击跳转；按住左右拖动预览位置、松手跳转；聚焦后支持 `←` / `→`（±5 秒）与 `Home` / `End` |
| 顶部「搜索」 | 搜索歌曲并直接播放（搜索结果同样连续播放） |
| 空格 | 播放 / 暂停 |

### 我的收藏存在哪

- Windows：`%APPDATA%\Melody\favorites.json`
- macOS / Linux：`~/.local/share/melody/favorites.json`
- 可用 `MELODY_DATA_DIR` 环境变量覆盖目录

点过 ❤ 的歌会立即写入该文件；在「歌单 → 我的收藏」里点歌曲即可重新取链播放。

导入的歌单保存在同目录的 `playlists.json`（最多保留 50 个歌单）；**所有界面设置（外观、桌面歌词、歌词页材质、音量、音质、输出设备、歌词偏移、播放模式等）保存在 `settings.json`，关闭软件或清缓存都不会丢**；桌面歌词位置在 `lyrics_pos.json`，窗口开关与锁定状态在 `lyrics_win.json`，歌词文字样式在 `lyrics_style.json`，导入的字体在 `fonts/` 目录（`fonts.json` 索引），推荐行为画像（收听时长 / 完播 / 划过次数）在 `taste.json`。

### 常见问题

- **打开后白屏 / 一直没有内容？** 看门狗以前端页面真正加载后向后端报到（`/api/client-ready`）为准，并三级递进自愈：普通模式 5 秒未报到 → 记兼容标记 `1`，以「关闭沙箱、保留 ANGLE D3D11 独显硬件加速（`--no-sandbox`）」的兼容模式重启（部分环境 Chromium 沙箱进程无法启动，窗口发白且页面不加载）→ 若 10 秒仍未报到再记标记 `2` 改用 `--no-sandbox --disable-gpu` 软件渲染兜底；之后启动直接走标记对应级别，不再经历白屏等待。桌面端同一时间只允许一个实例，重复启动会把已有主窗口带到前台并退出，避免多开争抢端口与 WebView2 数据目录。也可手动 `--compat` / `--normal`，或 `MELODY_COMPAT=0/1` 强制普通 / 兼容。注：WebView2（Chromium）在 Windows 的界面合成固定走 Direct3D 11，`--use-angle=gl` 等 OpenGL 参数会退回 WARP 软件渲染（更慢），所以硬件加速走的是 ANGLE D3D11（WebGL 也是 OpenGL ES 3.0 语义）
- **首次进入推荐流要等多久？** 后台预热推荐池约 3~4 秒；取链并发执行，一般 1~3 秒出第一首。
- **提示「暂时没有可播放的歌曲」？** 第三方接口限流（429）时会自动冷却 45 秒并切到网易云直连备用通道（免费曲目不受影响），稍等或继续上滑即可。
- **点了播放没声音？** 网页 / WebView2 的自动播放策略要求先有一次用户手势：轻触界面任意位置即可开始播放（之后都正常）。也可以检查系统音量与 设置 → 播放 → 输出设备。
- **想换音源脚本？** 打开右上角设置 → 音源，把洛雪自定义源脚本（`.js`）粘贴进去点「保存并启用」即可，立即生效并持久化到 `%APPDATA%\Melody\source.js`；随时可以点「恢复内置」。
- **桌面歌词找不到？** 设置 → 桌面歌词 → 打开「显示桌面歌词」，悬浮窗会出现在屏幕底部居中；若被其他置顶窗口挡住可拖动位置，锁定后鼠标穿透不会挡操作。

### 配置

通过环境变量配置（均可选）：

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `MELODY_PORT` | `7788` | CLI 监听端口（桌面端被占用时自动换端口） |
| `MELODY_HOST` | `127.0.0.1` | CLI 监听地址 |
| `MELODY_DATA_DIR` | 用户数据目录 | 收藏数据存放目录 |
| `MELODY_COMPAT` | 未设置 | 桌面端设为 `1` 等同于 `--compat`（兼容模式启动：1 级为关闭沙箱 + 保留 ANGLE D3D11 独显硬件加速，标记为 `2` 时用软件渲染兜底），设为 `0` 等同于 `--normal`（强制普通模式） |
| `MELODY_WV2_ARGS` | 内置参数 | 完全覆盖桌面端 WebView2 启动参数（不再附加内置参数；设为该变量时按兼容模式处理且不自动重启） |

例如换端口：

```bash
MELODY_PORT=9000 melody
# Windows PowerShell: $env:MELODY_PORT=9000; .\melody.exe
```

### 项目结构

```
melody/
├── src/                    # 核心库 + CLI
│   ├── main.rs             # Rust CLI 入口
│   ├── lib.rs              # 库入口
│   ├── server.rs           # HTTP 路由与 API（桌面端复用）
│   ├── lx_engine.rs        # 洛雪 JS 音源引擎（QuickJS 沙箱）
│   ├── music.rs            # 搜索 / 封面缓存 / 歌词 / 取链
│   ├── audio_out.rs        # cpal 输出设备枚举与 PCM 直出（重采样）
│   ├── recommend.rs        # 混合推荐引擎
│   ├── favorites.rs        # 收藏持久化
│   ├── playlists.rs        # 导入歌单解析与持久化（网易云链接 / 文本 / m3u / JSON）
│   └── web_assets.rs       # 编译期嵌入的前端资源
├── web/                    # 前端源码（原生 HTML/CSS/JS，无构建步骤；lyrics.html 为桌面歌词悬浮窗）
├── desktop/                # Tauri 2 桌面端
│   ├── package.json
│   └── src-tauri/          # tauri.conf.json、Rust 入口、图标、能力配置
├── sources/                # 洛雪标准音源脚本（默认内置）
├── scripts/                # CLI 跨平台启动脚本
├── .github/workflows/      # CI / 自动发布
├── Cargo.toml
└── README.md
```

### 架构

```mermaid
flowchart LR
    DESK[桌面窗口 Tauri/WebView2] --> UI[前端卡片流]
    CLI[CLI 模式] --> UI
    UI -->|HTTP 127.0.0.1| API[axum API]
    API --> REC[推荐引擎]
    API --> FAV[收藏存储 favorites.json]
    API --> MUSIC[数据层]
    REC -->|候选曲目| MUSIC
    MUSIC -->|搜索/封面/歌词| EXT[第三方公开接口]
    MUSIC -->|musicUrl| LX[QuickJS 洛雪脚本引擎]
    LX -->|音频直链| API
    API -->|播放| UI
```

桌面端在进程内后台启动同一个 axum 服务，窗口直接加载本地页面；CLI 给浏览器用。核心链路不变：**洛雪协议负责把歌名翻译成音频直链，第三方接口提供翻译能力，qiu music 加上推荐、收藏与桌面体验**。

### 封面为什么快了

之前每次显示封面都要：调接口换真实图片地址 → 下载 500px 大图 → 下次再重来一遍。现在：

1. **共享 HTTP 客户端**（连接池 + TLS 复用），不再每请求新建连接
2. **两级服务端缓存**：`封面地址` 与 `图片字节` 分别缓存，命中后 0 网络耗时、响应约 0ms
3. **按需尺寸**：卡片唱片 / 列表用 160~300px 小图，卡片与歌词页的**背景改用 1000px 高清封面**（解决小图放大模糊），同尺寸命中缓存零网络耗时
4. **浏览器强缓存**：`Cache-Control: max-age=604800, immutable`
5. **前端懒加载**：背景模糊图只给当前及相邻卡片加载；后面两首封面提前预载，滑到即显示

### 换成你自己的洛雪音源

两种方式任选：

- **界面里换（推荐，无需重启）**：设置 → 音源 → 粘贴洛雪自定义源脚本 → 「保存并启用」。脚本保存到数据目录 `source.js` 并立即对全部取链生效；「恢复内置」一键还原。
- **改默认内置源**：编辑 `sources/melody-source.js`（需符合洛雪自定义源规范）后重新构建。程序启动时会打印脚本 `inited` 事件声明的源列表；若引擎无法从脚本中解析出 `musicUrl` handler，会保留内置脚本行为并回退到第三方接口直连。

### API

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/status` | 服务状态、版本、源列表、是否自定义源、收藏数、歌单数、候选池大小 |
| GET | `/api/client-ready` | 前端页面加载完成后报到（桌面端白屏看门狗依据） |
| GET | `/api/feed?n=8&quality=320k` | 刷歌流（自动过滤不可播曲目） |
| GET | `/api/search?q=周杰伦 稻香&source=all` | 搜索（`source` 支持 `all` 聚合多平台 / `wy` 网易云 / `tx` QQ / `kw` 酷我；聚合结果去重后按相关性重排，全平台失败时自动降级网易云官方接口） |
| GET | `/api/url?id=&source=&quality=` | 单独取链 |
| GET | `/api/pic?source=&id=&size=300` | 封面图片代理（带缓存） |
| GET | `/api/lyric?source=&id=` | 歌词 `{lyric, tlyric}`（网易云官方优先，带翻译） |
| POST | `/api/feedback` | 反馈学习 `{track_id, artists, tags, action}`，可带 `listen_ms / duration_ms / played_ms` 等收听行为字段（写入 `taste.json`） |
| GET | `/api/favorites` | 收藏列表（=「我喜欢的音乐」歌单内容） |
| POST | `/api/favorites` | 收藏一首歌（写入「我喜欢的音乐」歌单，请求体为 Track JSON） |
| DELETE | `/api/favorites?id=&source=` | 取消收藏（按来源+id 精确移除） |
| GET | `/api/playlists` | 歌单列表（id / 名称 / 来源 / 封面 / 曲目数） |
| GET | `/api/playlist?id=` | 歌单详情（含完整曲目列表） |
| POST | `/api/playlist` | 新建空歌单 `{name}` |
| DELETE | `/api/playlist?id=` | 删除歌单 |
| POST | `/api/playlist/track` | 往歌单追加一首 `{id, track}`（按来源+id 去重） |
| DELETE | `/api/playlist/track?id=&track_id=&source=` | 从歌单移除一首 |
| POST | `/api/playlist/import` | 导入歌单 `{text, name?}` 或 `{file_b64, name?}`：网易云链接 / ID、文本列表、m3u、JSON、**洛雪 .lxmc 文件（gzip JSON）** |
| GET / POST | `/api/source` | 读取当前音源 / 保存自定义脚本（`{script}`）或恢复内置（`{reset:true}`） |
| GET | `/api/audio-devices` | 输出设备列表（cpal 枚举）与默认设备 |
| WS | `/api/audio-stream` | 定向输出音频流：先发 `{device, sampleRate}`，回 `ok:<rate>`，随后收发 f32 LE 交错 PCM |
| GET / POST | `/api/settings` | 读取 / 保存全部界面设置（落盘 `settings.json`） |
| GET / POST | `/api/lyrics-window` | 桌面歌词窗口状态 / `{open, locked}` 开关与锁定（落盘 `lyrics_win.json`） |
| GET / POST | `/api/lyrics-style` | 桌面歌词文字样式 `{color, opacity, size, fontId, fontName, glass}`（落盘 `lyrics_style.json`） |
| GET / POST | `/api/lyrics-state` | 桌面歌词当前行 / 进度快照（主窗口节流推送） |
| GET | `/api/lyrics-fonts` | 已导入的歌词字体列表 |
| POST / DELETE | `/api/lyrics-font` | 上传字体（`{name, data}` base64，ttf/otf/woff/woff2，≤24MB）/ 删除字体 `?id=` |
| GET | `/lyrics.html` | 桌面歌词悬浮窗页面 |

### 推荐算法

五条腿走路，目标是「越刷越懂你」而不是固定歌单循环：

1. **冷启动**：按 20+ 风格关键词（周杰伦 / 民谣 / 爵士 / 电子 / 轻音乐…）分批拉取候选池，保证任何流派都有货
2. **内容画像**：从歌名、歌手、专辑提取标签（`artist:*` / `genre:*` / `mood:*` / `lang:*`）
3. **反馈学习**：`like` 给相关标签 +2，`skip` 轻罚，`dislike` 重罚并拉黑歌手；权重裁剪在 [-8, 12]
4. **收听行为加权（v1.7.0 新增）**：记录每首歌 / 每位艺人的收听时长、播放次数、完整听完次数与划过次数（`taste.json` 落盘，重启不丢）。听完且停留久 → 该歌曲、歌手与对应类型标签加权；反复划走 / 秒切 → 按划过比例降权，并把偏好迁移到同类型其他曲目。类型偏好由「某歌手/某首歌的收听时长 + 划过次数」共同决定
5. **多样性 + 探索**：MMR 式打散避免连续同歌手，叠加 ε-greedy 随机噪声保留新鲜感

打过分后按分数降序取前 `n*3` 首，逐个尝试取链，过滤掉拿不到链接的，凑满一刷。点 ❤ 收藏时会同时发送 `like` 反馈；划走 / 切歌时前端把收听时长与歌曲时长一起提交 `/api/feedback`，听得越久、划得越少，越容易再刷到同类型的歌。

### 运行测试

```bash
cargo test
```

21 个测试覆盖（后端）：音源引擎的 `inited` 解析、标签提取、反馈学习、收听行为加权与画像持久化、打分排序、去重、feed 限量、音质归一化与降级顺序、源映射、收藏增删与落盘、歌单链接 / 文本 / m3u / JSON 解析与持久化、音频输出流的直通 / 重采样 / 队列上限、base64 编解码（字体导入/导出）、嵌入式资源与响应头。

### 免责声明

- 本项目仅供**个人学习研究**使用，非商业用途。
- 音频版权归原权利人所有，本项目**不存储、不分发音乐文件**，仅提供播放地址解析。
- **不包含任何破解 VIP / 绕过付费内容的代码**。
- 搜索 / 封面 / 歌词依赖第三方公开接口，其可用性与稳定性不由本项目保证；接口可能随时变更或限流。
- 请遵守你所在地区的法律法规与服务条款。

### License

[MIT](LICENSE) © qiu music contributors

---

<a name="english"></a>

## English

qiu music (formerly Melody) is a desktop music player written in Rust with a "short-video-style" browsing experience: full-screen cards, swipe to play, tap ❤ to save to your collection, swipe away to skip — and recommendations adapt to your taste.

It is also a reference implementation of the **LX Music custom source protocol** — a QuickJS sandbox loads real LX-format `.js` source scripts (`globalThis.lx`, `on/send/request`, `inited`, `musicUrl`).

**Desktop app (recommended):** download the `qiu music_*_x64-setup.exe` installer from [Releases](https://github.com/yourname/melody/releases) and launch from the Start menu. No browser required.

**Build from source:**

```bash
cd desktop && npm install && npm run build   # Tauri 2 + NSIS installer
# or the single-file CLI / web mode:
cargo build --release && ./target/release/melody
```

**Features:** installable Tauri 2 desktop app named qiu music with a blue music-note icon, iOS 27 Liquid Glass UI (4 glass materials: blur / acrylic / translucent / liquid + transparency slider), ambient blobs, swipe-to-play feed, persistent favorites, fast covers, adaptive recommendation, in-app karaoke lyrics page, floating desktop lyrics window (draggable with remembered position across restarts, click-through lock), fast-opening settings panel with output-device selector, volume, audio quality, lyrics offset, accent color, LX custom source import, LX source protocol, unit tests.

**Config:** `MELODY_PORT` (default `7788`), `MELODY_HOST`, `MELODY_DATA_DIR` (favorites storage).

See the [Chinese section](#中文) for architecture, API reference and algorithm details.

> For educational and personal use only. No music is stored or redistributed. No VIP circumvention. Audio copyright belongs to the respective rights holders.
