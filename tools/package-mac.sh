#!/usr/bin/env bash
# Build the Palpa desktop GUI + CLI in release mode and package a self-contained
# macOS bundle into dist/Palpa-macOS-<arch>/ (plus a .zip for external backup).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"

ARCH="$(uname -m)"
STAGE="$ROOT/dist/Palpa-macOS-$ARCH"
APP="$STAGE/Palpa.app"

cargo build --release -p palpa-gui -p palpa-cli

rm -rf "$STAGE"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$STAGE/bin"

cp "$ROOT/target/release/palpa-gui" "$APP/Contents/MacOS/Palpa"
chmod +x "$APP/Contents/MacOS/Palpa"
cp "$ROOT/target/release/palpa" "$STAGE/bin/palpa"
chmod +x "$STAGE/bin/palpa"

# Schema TOMLs: inside .app Resources for the GUI, and next to bin/ for the CLI.
cp -R "$ROOT/schema" "$APP/Contents/Resources/schema"
cp -R "$ROOT/schema" "$STAGE/schema"

# Bundled sample so double-clicking Palpa.app works without the workspace.
mkdir -p "$APP/Contents/Resources/samples" "$STAGE/samples"
if [ -f "$ROOT/out/exp_space/t1-src.dwg" ]; then
  cp "$ROOT/out/exp_space/t1-src.dwg" "$APP/Contents/Resources/samples/t1-src.dwg"
  cp "$ROOT/out/exp_space/t1-src.dwg" "$STAGE/samples/t1-src.dwg"
fi

# App icon (.icns from the 512² PNG).
ICONSET="$ROOT/target/palpa-icon.iconset"
rm -rf "$ICONSET"
mkdir -p "$ICONSET"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$ROOT/crates/palpa-gui/assets/palpa-icon.png" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z "$double" "$double" "$ROOT/crates/palpa-gui/assets/palpa-icon.png" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/Palpa.icns"
rm -rf "$ICONSET"

cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>zh_CN</string>
  <key>CFBundleExecutable</key><string>Palpa</string>
  <key>CFBundleIdentifier</key><string>ai.palpa.desktop</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>Palpa</string>
  <key>CFBundleDisplayName</key><string>Palpa</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>CFBundleIconFile</key><string>Palpa</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>AutoCAD DWG</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>CFBundleTypeExtensions</key><array><string>dwg</string></array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>AutoCAD DXF</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>CFBundleTypeExtensions</key><array><string>dxf</string></array>
    </dict>
  </array>
</dict>
</plist>
PLIST

codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true
codesign --force --sign - "$STAGE/bin/palpa" >/dev/null 2>&1 || true

cat > "$STAGE/README-运行说明.txt" <<'README'
Palpa 0.1.0 · macOS 本地包（无需 Rust、无需 Windows/AutoCAD）

1. 桌面软件：双击 Palpa.app（默认打开内置示例图纸）。
   - 打开自己的 DWG：在终端执行  open Palpa.app --args /路径/图纸.dwg
     （或命令行 ./Palpa.app/Contents/MacOS/Palpa /路径/图纸.dwg）
   - 左侧「天正建筑」面板：21 分类、428 条命令（▌ 金色为已接入的 9 条）。
   - 画布点选对象（或右侧列表选择）→ 右侧「特性」显示天正字段名。
   - 参数框「确定（应用到内存）」只改本会话对象（标 ● 已改）；DWG 二进制写回未实现。
   - 底部「命令:」输入天正中文名/别名（如 TgWall、绘制墙体、TOpening），其余转给底层 CAD 命令；F2 看命令历史。

2. 命令行：bin/palpa（schema 目录自动找本包内的 schema/）。
   示例：
     ./bin/palpa --help
     ./bin/palpa preview samples/t1-src.dwg --out preview.png
     ./bin/palpa plan all
   （schema 也可通过 PALPA_SCHEMA_DIR 或全局 --schema-dir 指定。）
README

ZIP="$ROOT/dist/Palpa-macOS-$ARCH.zip"
rm -f "$ZIP"
ditto -c -k --sequesterRsrc --keepParent "$STAGE" "$ZIP"

echo "Packaged:"
du -sh "$APP" "$STAGE" "$ZIP"
