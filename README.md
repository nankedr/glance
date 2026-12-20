# Glance

在 macOS 菜单栏查看 YouTube 频道的新视频，以及 GitHub 公开仓库的正式发布、提交和已合并的 PR。

## 快速开始

需要 macOS 12+、Xcode Command Line Tools、Rust stable、Node.js 22.12+ 和 npm。

在项目根目录运行 `./run.command`，或在 Finder 中双击 `run.command`。脚本会构建并启动 Glance。代码未变时会复用上次构建，使用 `./run.command --force` 可强制重新构建。

点击菜单栏的眼睛图标 → **＋**，粘贴频道或仓库链接（每行一个），确认关注。首次同步只记录当前位置，之后才会收到更新。两个平台默认每小时同步一次，可在**设置 → 同步间隔**中分别调整。

## 开发与测试

首次开发先运行 `npm ci`。以下命令均在项目根目录执行。

| 用途 | 命令 |
| --- | --- |
| 开发模式（前端热更新） | `npm run tauri -- dev` |
| 前端类型检查与构建 | `npm run build` |
| Rust 测试 | `cargo test --manifest-path src-tauri/Cargo.toml` |
| 仅打包 | `npm run tauri -- build --bundles app` |

应用生成在 `src-tauri/target/release/bundle/macos/Glance.app`，未做 Developer ID 签名和公证。

## 数据与限制

- 本地数据库位于 `~/Library/Application Support/local.glance.inbox/inbox.sqlite`。退订保留历史，JSON 导出仅包含订阅、事件类型和偏好设置。
- YouTube 订阅源无法可靠区分 Shorts 和直播，已移出订阅源的视频无法补收。
- GitHub 匿名请求共享同一出口 IP 的额度，限流可能延迟同步。较晚关联到提交的 PR 可能漏收。
