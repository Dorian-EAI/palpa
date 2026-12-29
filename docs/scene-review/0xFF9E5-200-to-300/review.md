# 墙厚变更几何复核 — 0xFF9E5

墙厚 200 → 300 mm（左 100 → 150 / 右 100 → 150），叠图见 `overlay.svg`，机器数据见 `review.json`。

不变 28 · 移除 5 · 新增 5 · 边界变化 10 · 分裂 0（子房 0）· 合并 0 · 消失 0 · 未匹配 0 · 待确认 2 · 异常 0

## 旧边界（移除的房间）

| 旧房间 | 面积 m² | 距墙 mm | 分类 | 待确认 | 匹配新房间 |
|---|---|---|---|---|---|
| room#2 | 19.90 | 101 | boundary_change | 否 | room#2 (IoU 1.00) |
| room#7 | 6.21 | 99 | boundary_change | 是 | room#7 (IoU 0.99) |
| room#8 | 6.16 | 141 | boundary_change | 否 | room#8 (IoU 1.00) |
| room#31 | 0.55 | 142 | boundary_change | 否 | room#31 (IoU 1.00) |
| room#32 | 0.54 | 99 | boundary_change | 否 | room#33 (IoU 0.98) |

## 新边界（新增的房间）

| 新房间 | 面积 m² | 距墙 mm | 分类 | 待确认 | 匹配旧房间 |
|---|---|---|---|---|---|
| room#2 | 19.84 | 151 | boundary_change | 否 | room#2 (IoU 1.00) |
| room#7 | 6.18 | 99 | boundary_change | 是 | room#7 (IoU 0.99) |
| room#8 | 6.16 | 141 | boundary_change | 否 | room#8 (IoU 1.00) |
| room#31 | 0.55 | 142 | boundary_change | 否 | room#31 (IoU 1.00) |
| room#33 | 0.53 | 149 | boundary_change | 否 | room#32 (IoU 0.98) |

## 异常

无：距墙轴线 > 1500 mm 的房间没有任何变化。

> 自动分类仅按多边形重叠估计（栅格采样）给出，歧义项保持「待确认」；以原图与人工标注为准。
