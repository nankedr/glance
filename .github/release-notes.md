在菜单栏追踪 YouTube 新视频，以及 GitHub 的正式发布、提交和已合并的 PR。无需登录，订阅和已读记录保存在本机。

下载 Universal DMG（macOS 12+，Apple Silicon 和 Intel），将 Glance 拖到 Applications。启动后点击菜单栏的眼睛图标，选择 **＋** 添加订阅。首次同步只建立基线，之后默认每小时检查更新。

此版本使用本地临时签名，未经 Apple Developer ID 签名和公证，macOS 可能阻止打开。可将 DMG 和 SHA256SUMS 下载到同一目录，执行 `shasum -a 256 -c SHA256SUMS` 校验文件。也可按 README 从源码构建。
