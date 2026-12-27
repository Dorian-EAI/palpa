# Windows 侧采集与实验清单

## hands-off（首选，两步）

1. 把 `palpa-win-kit.zip` 解压到 Windows，双击 `collect.cmd`
   → 自动找出天正/AutoCAD 的 `.arx`/`.dll`，写 `version.txt`，打成 `palpa-win-out.zip`
2. 把 `palpa-win-out.zip` 拷回 Mac，在仓库根目录跑：
   ```bash
   ./tools/analyze-arx.sh ~/Downloads/palpa-win-out.zip
   ```
   → 解包、`rea analyze`、挑出 `dwgInFields`/`dwgOutFields` 候选并反编译，
   产出 `out/arx/summary.tsv` 与 `out/arx/decompiled/`

下面的单变量实验只在 ARX 被加壳、反编译不出东西时才需要。

---

# 手工实验清单（备用）

目的：把「靠 DWG 猜」换成「有标准答案」。两件事最值钱：**拿 ARX 反编译**（得到 `dwgInFields` 的字段顺序与分支）和**做单变量差分**（改一个属性，看位变化）。

## 0. 带走什么

从本机 `~/Downloads/03-第四代住宅 CAD 户型-20套/` 拷到 Windows，只带这两个：

| 文件 | 用途 |
|---|---|
| `第四代住宅CAD户型 01-T1，315平，30.3X15米/【大平层，高层豪宅】T1，315平，30.3X15米.dwg` | 差分实验底图（AC1027，134 墙 / 40 洞口 / 30 文字，规模小） |
| 同目录 `…_t3.dwg` | oracle 对照（已有，不必再导） |

## 1. 实验 A：单变量差分（最重要）

用天正打开底图，**每次只改一个对象的一个属性**，另存为下表文件名。其余一律不动。

| 另存为 | 改什么 | 用来解决 |
|---|---|---|
| `exp-01-door-purpose.dwg` | 任选一个门，`门窗用途` 普通门 → 普通窗 | 数据地图里字符串值怎么编码 |
| `exp-02-door-width.dwg` | 同一个门，宽 1000 → 1200 | 洞口布局 A 的 `width` 字段确认 |
| `exp-03-window-sill.dwg` | 任选一个窗，`窗台高` 900 → 600 | 布局 B 的「有没有窗台」标志位 |
| `exp-04-wall-thickness.dwg` | 任选一段墙，厚 200 → 240 | 墙体厚度字段 |
| `exp-05-text-height.dwg` | 任选一个房间名文字，字高 ×2 | `TCH_TEXT` 的 `f06`（8.096 / 2070 那个未解值） |
| `exp-06-wall-move.dwg` | 任选一段墙，整体平移 1000mm | 墙体是否存世界坐标 |

要求：

- 保存格式优先 **AutoCAD 2013 (AC1027)**；如果天正只能存 2004，也照存，文件名后加 `-2004`。
- 每个文件只改一处；不确定改没改上就重开文件确认。
- 天正若提示「是否更新全部关联对象」，选**否**（避免一次改动扩散到多处）。

## 2. 实验 B：拷 ARX

在天正安装目录里找 `.arx`（常见位置 `C:\Tangent\…\sys\`、`…\TArch20\`），把下面这些拷出来（保留原目录结构）：

- 名字里带 `kernal` / `tarch` / `tch` 的 `*.arx`（CLASSES 里登记的应用名是 `TCH_KERNAL`，所以主模块大概率叫 `tch_kernal.arx` 或 `TArch*.arx`）
- 同目录的 `*.dll` 里带 `tch` 的（如果有）
- 一个 `version.txt`，写：天正版本号（帮助 → 关于）、AutoCAD 版本、安装路径

如果单个文件超过 200 MB，先只给 `kernal` 那一个。

在 Windows PowerShell 里跑这条，把输出一起发我（我可以据此挑文件）：

```powershell
Get-ChildItem -Recurse -Include *.arx,*.dll -Path "C:\Tangent","C:\Program Files\Autodesk" -ErrorAction SilentlyContinue |
  Where-Object { $_.Name -match 'tch|tarch|kernal|tangent' } |
  Select-Object FullName, Length, LastWriteTime |
  Sort-Object Length -Descending | Format-Table -AutoSize
```

## 3. 实验 C（可选，五分钟）

用天正把底图另存一份 **DXF**（`exp-07.dxf`）。天正对象在 DXF 里常带 XDATA/代理图形，可能直接暴露属性名与顺序，能省掉一轮猜测。

## 3.5 我这边已备好的分析工具

实验文件回来后，一条命令就能把「改了哪几个 bit」打出来：

```bash
palpa diff 01-T1.dwg exp-03-window-sill.dwg --class TCH_OPENING --json out/diff.json
```

输出每类的 `pairs / identical / differing`，以及每条差异记录的 `first_diff_bit` 与差异位数。单变量实验下，差异位区间基本就是该属性所在的字段。

## 4. 回传

打成一个 zip（不要包含无关图纸）：

```
palpa-win/
  exp-01-door-purpose.dwg
  exp-02-door-width.dwg
  exp-03-window-sill.dwg
  exp-04-wall-thickness.dwg
  exp-05-text-height.dwg
  exp-06-wall-move.dwg
  exp-07.dxf            (可选)
  sys/…                 (ARX/DLL，保留目录结构)
  version.txt
```

## 5. 拿到之后我这边做什么

1. `palpa body` 把每个实验文件的对象类体切出来，与底图逐位 diff → 定位被改字段的位区间（这就是数据地图与墙体的答案）。
2. `rea analyze` + `rea decompile` 跑 `tch_kernal.arx`，对 `dwgInFields`/`dwgOutFields` 反编译 → 直接读出字段顺序、类型、条件分支，写进 schema 并把 `status` 晋级。
3. 用 `palpa verify` + `palpa oracle` 双门回归，把结论写回 REA 报告。
