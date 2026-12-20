#!/bin/zsh
set -euo pipefail
cd "${0:A:h}"

app="${CARGO_TARGET_DIR:-src-tauri/target}/release/bundle/macos/Glance.app"
stamp="$app.inputs"
inputs=$(shasum -a 256 run.command index.html package*.json tsconfig*.json vite.config.* \
  .env*(N.) src/**/*(.) public/**/*(N.) src-tauri/*(.) src-tauri/{icons,src}/**/*(.) \
  src-tauri/capabilities/**/*(N.) | shasum -a 256)

if [[ ${1:-} != --force && -x "$app/Contents/MacOS/glance" && "$stamp" -nt "$app/Contents/MacOS/glance" &&
      "$(<"$stamp")" == "$inputs" ]]; then
  echo "源码未变化，复用已构建的 Glance。"
else
  if [[ ! -x node_modules/.bin/tauri ]]; then
    npm ci
  fi

  # Use Cargo's configured cache and respect an explicit network preference.
  if [[ -z ${CARGO_NET_OFFLINE:-} ]] &&
     cargo tree --manifest-path src-tauri/Cargo.toml --locked --offline --depth 0 >/dev/null 2>&1; then
    export CARGO_NET_OFFLINE=true
    echo "使用本地 Rust 依赖离线构建。"
  fi

  # Keep the current app running until its replacement builds successfully.
  npm run tauri -- build --bundles app
  print -r -- "$inputs" > "$stamp"
fi
[[ -x "$app/Contents/MacOS/glance" ]] || {
  echo "找不到构建产物 $app" >&2
  exit 1
}

# Only restart the copy built in this workspace.
pids=$(osascript -l JavaScript - "${app:A}" <<'JXA'
ObjC.import('AppKit')
function run([path]) {
  const pids = []
  const apps = $.NSRunningApplication.runningApplicationsWithBundleIdentifier('local.glance.inbox')
  for (let i = 0; i < apps.count; i++) {
    const app = apps.objectAtIndex(i)
    if (ObjC.unwrap(app.bundleURL.path) !== path) continue
    pids.push(app.processIdentifier)
    if (!app.terminate) throw Error('无法退出旧版 Glance，请手动退出后重试')
  }
  return pids.join(' ')
}
JXA
)

for pid in ${=pids}; do
  for attempt in {1..50}; do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.1
  done
  if kill -0 "$pid" 2>/dev/null; then
    echo "等待 Glance 退出超时，请手动退出后重试" >&2
    exit 1
  fi
done

open "$app"
echo "已启动 Glance，点击菜单栏的眼睛图标查看效果。"
