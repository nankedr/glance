# Glance

macOS 菜单栏里的本地更新收件箱。点击眼睛图标，再点右上角的 ＋，粘贴 YouTube 频道或 GitHub 公开仓库链接，每行一个。识别并确认后，首次同步只建基线。设置中可以分别调整两个平台的同步间隔，默认各为 24 小时。

## 构建与运行

需要 macOS、Xcode Command Line Tools、Rust stable、Node.js 22.12+ 和 npm。本次在 Apple Silicon 上使用 Node.js 24 构建。应用声明最低系统版本为 macOS 12，尚未在该最低版本上实测。

```sh
npm ci
npm run tauri -- dev
```

使用以下命令单独打包，产物位于 `src-tauri/target/release/bundle/macos/Glance.app`，无需开发服务器。当前为本机开发构建，未做 Developer ID 签名和公证。

```sh
npm run tauri -- build --bundles app
```

SQLite 位于用户目录的 `Library/Application Support/local.glance.inbox/inbox.sqlite`。退订保留历史。设置中的 JSON 导出只含来源、事件和偏好。导入需要联网识别来源，逐条显示结果，网络失败的项目需重新导入。登录启动由本机管理。

## 验证

```sh
npm run build
cd src-tauri
cargo fmt --check
cargo clippy --tests -- -D warnings
cargo test
# 可选，使用匿名网络访问公开频道、别名和仓库
cargo test --test live -- --ignored --nocapture
```

- 离线测试从应用命令检查增量、重启、异常回滚、间隔调整、睡眠补拉、订阅事件变更、分页中断、迟到 PR、多 PR、预发布转正式、打开失败、已读范围、保留期和配置导入。
- 10 仓库模拟在已有基线后同时新增两个提交页、每仓库 4 条待查 SHA 和一次正式发布。模拟额度为每小时 60 次，第一小时发出 60 次，第二小时 20 次，最晚一批在 1 小时后完成。模拟时钟不计网络耗时，实际耗时取决于共享额度和响应速度。
- 实测 Google for Developers 的频道 ID 链接与 @GoogleDevelopers 返回相同 ID，tauri-apps/tauri 仓库预览成功。打包进程在无开发服务器环境中启动并运行 5 秒，检查后终止测试进程。

## 已知限制与验收范围

- Atom 中能识别的 Shorts、直播路径和显式直播标记会被排除。普通 watch 链接仍可能是直播、回放、预告或 Shorts，统一标为「类型未确认」。没有逐类完成真实样本验证。窗口断裂时只提示可能漏收，无法恢复已离开 Feed 的视频。
- 匿名 GitHub 请求与同一出口 IP 共享额度。每轮每个流最多取 3 页、每仓库最多补查 5 次，续页和待查 SHA 保存到 SQLite。无精确匹配的 PR 在约 10 分钟及之后 24 小时各补查一次，更晚才可见的关联仍可能遗漏。历史改写且无法接续时，保留旧检查点并提示缺口。
- 同步和命令在 Tokio 阻塞线程池执行，SQLite 使用单连接互斥串行访问。弹窗使用 340 × 420 pt 固定尺寸，列表独立滚动。
- 多屏与全屏定位、VoiceOver、深浅色、托盘各计数档位、默认浏览器接收、登录启动切换和菜单退出仍待人工验收。未完成 100 来源的主进程与 WebView 性能测量。
