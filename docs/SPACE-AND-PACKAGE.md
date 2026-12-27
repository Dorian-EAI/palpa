# macOS 打包与硬盘迁移说明（2026-12-27）

## 1. 留在 Mac 上的主体软件（自包含，不依赖工作区）

目录：`dist/Palpa-macOS-arm64/`（总计 **63 MB**）

| 项 | 大小 | 说明 |
|---|---|---|
| `Palpa.app` | 37 MB | 桌面软件，双击即开（内置示例 `t1-src.dwg` 与全部 `schema/classes/*.toml`）；`Contents/Resources/` 内含 schema 与 sample |
| `bin/palpa` | ~25 MB | 命令行 release 二进制，自动找上级 `schema/`；`--schema-dir` 或 `PALPA_SCHEMA_DIR` 可覆盖 |
| `schema/`、`samples/` | <1 MB | CLI 用的 schema 与示例 |
| `dist/Palpa-macOS-arm64.zip` | 25 MB | 同一套软件的压缩包，方便拷到硬盘备份或拷到别的 Mac |

验证过的内容（2026-12-27）：
- 双击/`open Palpa.app`：自动打开内置 `t1-src.dwg`，天正对象 **259 · 259 verified**（schema 从 App 包内读取）。
- 在 `/tmp` 下运行 `bin/palpa plan all`（case A 可行 3 案）与 `bin/palpa preview samples/t1-src.dwg --out preview.png`（315 模型实体、出图成功）均正常。
- 重新打包命令：`bash tools/package-mac.sh`。

把 `Palpa.app` 放到 `/Applications` 或桌面任意位置都可以独立运行。打开自己的 DWG：
`open "路径/Palpa.app" --args "/路径/图纸.dwg"`（macOS 文档打开参数不同宿主略有差异，命令行最稳）。

## 2. Mac 空间现状与真正占空间的东西

- 数据卷可用空间：约 **47 GiB**（460 GiB 总容量，已用 386 GiB，90%）。
- 本项目总占用约 **12.4 GB**，其中 **`target/` 12 GB 是 Rust 编译缓存**，`target/debug/build` 一个目录就占 **11 GB**（acadrust、palpa-cli 的构建脚本中间产物多份并存）。
- **除 `target/` 外的整个项目（源码、schema、docs、`out/` 证据、`tools/`、PALPA-WIN）只有约 416 MB**——拷到硬盘完全不成问题，而且不需要把 12 GB 编译缓存搬过去。

## 3. 拷到硬盘（我不替你删文件，下面命令由你确认后执行）

把 `<硬盘卷名>` 换成实际外置盘名称（如 `/Volumes/T7/palpa-backup`）：

```sh
SRC="/Users/dorian/Documents/troe_projects2/tianz/"
DST="/Volumes/<硬盘卷名>/palpa-workspace"

mkdir -p "$DST"
rsync -a --progress --exclude '/target/' --exclude '/dist/Palpa-macOS-arm64/' "$SRC" "$DST"
# 再单独把打包好的软件 zip 也拷一份到根目录方便找：
cp "$SRC/dist/Palpa-macOS-arm64.zip" "$DST/"
```

`--exclude '/dist/Palpa-macOS-arm64/'` 是因为 zip 里已经有它（也可去掉这条把解压好的包一起拷，63 MB 不多）。

### 核对拷过去的文件没问题后，再释放 Mac 空间（手动执行）

1. 先删纯编译缓存（释放 **约 12 GB**，不影响留在 Mac 的 `Palpa.app` 和 `dist/`）：

   ```sh
   rm -rf /Users/dorian/Documents/troe_projects2/tianz/target
   ```

   以后若要重新开发，在仓库根目录跑 `cargo build` 会自动重建（耗时数分钟）。

2. 如果还想把 Mac 上的其余资料也清掉（已用 `rsync` 拷到外置盘并确认可读）：

   ```sh
   cd /Users/dorian/Documents/troe_projects2/tianz
   rm -rf out tools/bin tools/rea-rust PALPA-WIN
   ```

   这样 Mac 上剩下：主体软件 `dist/`（63 MB）+ 源码/schema/docs（几 MB）。`Palpa.app` 内置了 schema 与示例，照样独立运行。

> 安全边界：以上 `rm -rf` 我没有替你执行。请在 `rsync` 完成并抽查外置盘文件后再运行。
