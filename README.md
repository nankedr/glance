<p align="center"><img src="src-tauri/icons/icon.png" width="88" alt=""></p>

# Glance

[![CI](https://github.com/nankedr/glance/actions/workflows/ci.yml/badge.svg)](https://github.com/nankedr/glance/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/nankedr/glance)](https://github.com/nankedr/glance/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

在 macOS 菜单栏查看 YouTube 新视频，以及 GitHub 公开仓库的正式发布、提交和已合并的 PR。无需登录，数据保存在本机。

<p align="center"><img src="docs/images/inbox.png" width="404" alt="Glance 收件箱预览，使用示例订阅数据"></p>

## 安装与使用

[下载最新版](https://github.com/nankedr/glance/releases/latest) · macOS 12+ · Apple Silicon 和 Intel

打开 Universal DMG，将 Glance 拖入「应用程序」。应用未经 Developer ID 签名和公证，macOS 可能阻止打开。可在下载目录运行 `shasum -a 256 -c SHA256SUMS` 校验同一版本的安装包，或从源码构建。

点击菜单栏的眼睛图标 → **＋**，粘贴频道或仓库链接（每行一个），确认关注。首次同步只记录当前位置，之后才会收到更新。YouTube 默认每 20 分钟同步一次，GitHub 默认每小时同步一次，可在**设置 → 同步间隔**中分别调整。

在**设置 → YouTube API** 中粘贴已启用 YouTube Data API v3 的密钥，点击「测试并保存」。应用会用 Google for Developers 公开频道测试连接，成功后将密钥存入 macOS 钥匙串并安排同步。JSON 导出不包含密钥。移除密钥后恢复使用 RSS。

配置密钥后优先查询频道上传列表，API 请求失败时自动尝试 RSS。在**订阅管理**中可查看每个频道上次成功同步使用的来源。首次同步建立基线，之后每轮最多查询 5 页（250 条），按视频 ID 去重。

### 补拉历史更新

打开**设置 → 补拉历史更新**，选择最近 1、3、7 或 14 天（默认 3 天）以及要补拉的 YouTube 频道，点击「开始补拉」。按每个频道开始补拉时往前计算，每天为 24 小时。可以补入关注前发布的视频。已有记录的已读和未读状态保持不变，重复补拉不会产生副本，也不会重置定时同步。

每个频道最多查询 250 条视频。未配置 API 或 API 请求失败时，仅能补拉 RSS 中仍然可见的内容。完成后可查看新增数量、失败频道及可能遗漏的频道。

## 从源码构建

需要 Xcode Command Line Tools、Rust stable、Node.js 22.12+ 和 npm。在项目根目录执行 `./run.command` 即可构建并启动，代码未变时会复用已有应用。用 `./run.command --force` 强制重新构建。

首次开发先运行 `npm ci`。以下命令均在项目根目录执行。

| 用途 | 命令 |
| --- | --- |
| 开发模式（前端热更新） | `npm run tauri -- dev` |
| 前端类型检查与构建 | `npm run build` |
| Rust 测试 | `cargo test --manifest-path src-tauri/Cargo.toml` |
| 仅打包 | `npm run tauri -- build --bundles app` |

应用生成在 `src-tauri/target/release/bundle/macos/Glance.app`，未做 Developer ID 签名和公证。

## 数据与限制

- 本地数据库位于 `~/Library/Application Support/local.glance.inbox/inbox.sqlite`。退订不会立即删除历史。应用会清理发布时间超过 30 天的已读条目，未读条目不自动清理。
- 同步时直接访问 YouTube 和 GitHub。JSON 导出仅包含订阅、事件类型和偏好设置，不包含历史记录。
- YouTube 订阅源无法可靠区分 Shorts 和直播，仅使用 RSS 时已移出订阅源的视频无法补收。
- GitHub 匿名请求共享同一出口 IP 的额度，限流可能延迟同步。较晚关联到提交的 PR 可能漏收。
