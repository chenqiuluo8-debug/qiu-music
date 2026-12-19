# 贡献指南

感谢你考虑为 Melody 做贡献。

## 开发环境

- Rust 1.75+（推荐 stable）
- Node.js 18+（构建桌面端需要）
- Windows 10/11 自带 WebView2；macOS / Linux 需要系统 WebView 依赖
- 无前端构建步骤，`web/` 里的 HTML/CSS/JS 直接生效

## 提交前检查

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo build --release
```

CI 在 Linux / Windows / macOS 三个平台跑同样的检查。桌面端构建：

```bash
cd desktop
npm install
npm run build
```

## 改动建议

- **前端**：编辑 `web/` 下的文件。它们在编译期嵌入二进制（`src/web_assets.rs`），改完需重新 `cargo build`（桌面端同样重新构建）。
- **桌面端**：`desktop/src-tauri/`，窗口加载逻辑在 `src/main.rs`，应用图标在 `icons/`，打包配置在 `tauri.conf.json`。
- **音源脚本**：编辑 `sources/melody-source.js`，需符合洛雪自定义源规范（`inited` 声明源、`request` 处理 `musicUrl`）。
- **推荐算法**：`src/recommend.rs`，改动时请补单元测试。
- **数据层**：`src/music.rs`，注意第三方接口限流，不要去掉节流和缓存。
- **收藏**：`src/favorites.rs` 与 `src/server.rs` 的 `/api/favorites` 路由。

## 提交规范

用简洁的中文或英文描述改动，例如：

- `feat: 增加歌词滚动显示`
- `fix: 修复搜索结果去重`
- `docs: 补充 API 说明`

## 发布到 GitHub

第一次把项目推上 GitHub：

```bash
# 1. 在 GitHub 网页上创建一个空仓库（不要勾选 README / LICENSE，本地已有）

# 2. 把仓库地址告诉本地并推送
git remote add origin https://github.com/你的用户名/melody.git
git branch -M main
git push -u origin main

# 3. 发布版本
git tag v1.2.0
git push origin v1.2.0
```

推送后 CI 会自动在 Linux / Windows / macOS 跑测试与构建。**打 tag**（如 `v1.2.0`）会触发 Release 工作流：自动编译三平台 CLI 可执行文件和 Windows 桌面安装包，并上传到一个新 Release，无需手动上传。

### 发布前要改的地方

1. `Cargo.toml` 里的 `repository` 把 `yourname` 换成你的用户名
2. `README.md` 和 `CHANGELOG.md` 里的 `yourname` 同理（ badge 链接、Releases 链接）
3. 确认仓库 **Settings → Actions → General → Workflow permissions** 为 `Read and write permissions`（`release.yml` 已声明 `contents: write`，一般无需改）

### 关于二进制

源码仓库通过 `.gitignore` 排除了 `*.exe` 等产物，保持干净。用户从自动生成的 Release 下载对应平台文件即可：

- Windows 桌面安装包 → `Melody_*_x64-setup.exe`（Tauri NSIS）
- Windows 命令行版 → `melody-windows-x64.exe`
- Linux → `melody-linux-x64`
- macOS (Apple Silicon) → `melody-macos-arm64`

需要其他平台（如 Linux ARM / macOS Intel）可在 `.github/workflows/release.yml` 的 matrix 里加一行。

## 重要提示

请勿提交任何破解 VIP、绕过付费或侵犯版权的代码。本项目仅用于个人学习研究。
