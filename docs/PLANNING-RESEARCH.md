# Palpa 平面规划调研与取舍

对应 [PRD v1](PRD.md)。依据为本地代码、样本复验、厂商公开文档与论文。未实测商业软件，未访谈 Antara 用户。下表右栏均为产品判断，不能据此推断竞争产品缺少某项功能。

## 1. 从真实工作流选能力

| 公开证据 | 对 Palpa 的含义与取舍 |
|---|---|
| Hypar 允许从空间需求表出发，每类空间独立一行。[Hypar FAQ](https://docs.hypar.io/faq) | 需要支持逐行校验数量、面积和来源。先定义 JSON 需求表，后做表格映射，避免 Agent 重复解读自然语言。 |
| TestFit 将生成式设计用于场地可行性研究。[产品概览](https://support.testfit.io/hubfs/MKT-One-Pagers/TestFit-One-Pager-Overview.pdf) | 从决策问题出发。首版回答指定房间能否装下、哪个方案代价更小。地块退界、停车和财务模型需要另一套输入。 |
| Revit 提供办公桌布置的生成式设计研究示例。[Workspace Layout](https://help.autodesk.com/cloudhelp/2022/ENU/Revit-Model/files/GUID-FE9FB46D-08D9-4668-94C8-32EAF96B0E7C.htm) | 工位适合验证重复单元，但桌子数量不能验证房间边界和门的语义。先做房间，再把家具作为房间内部的第二层问题。 |
| 酷家乐支持从户型生成多个布局，再由人选择。[帮助中心](https://www.kujiale.com/hc/article/3FO4K4WPBJ1S) | 选案要能看到差异。排除同类房间换编号造成的重复，提供同尺度叠图、差值和锁定再排。 |
| Forma 的日照条件工作流展示了分析后迭代设计的过程。[Autodesk 社区教程](https://forums.autodesk.com/t5/community-blog-aec-english/step-by-step-workflow-how-to-improve-daylight-conditions-in/ba-p/13117256) | 量化每轮变更的影响。二维窗段长度只能表示临窗资源，缺朝向、遮挡和三维模型时禁止输出采光达标结论。 |
| Revit 路径工具在平面视图中计算指定点间行程。[Path of Travel](https://help.autodesk.com/cloudhelp/2025/ENU/Revit-Analyze/files/GUID-84C3AD28-8F10-4468-AD06-D740F81D7FC3.htm) | 记录起终点、障碍集合和通行假设。中心点距离不能替代可走路线，路径必须可视化。 |

## 2. 模型、算法与接口

- IFC 对空间和物理或虚拟边界分别建模。[IfcRelSpaceBoundary](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelSpaceBoundary.htm) 因此保存边界片段、两侧空间、来源构件和虚拟封口，允许一个长墙段服务多个空间。首版无需引入完整 IFC 技术栈。
- Graph2Plan 用建筑边界和布局图约束住宅平面生成。[论文](https://arxiv.org/abs/2004.13204) Tell2Design 研究语言指令到平面生成。[论文](https://arxiv.org/abs/2311.15941) 两者支持将需求和几何分层。论文任务不能证明对天正底图、局部锁定或工程尺寸的可靠性。未来学习模型可提议拓扑，仍须通过相同检查器。
- CP-SAT 使用整数约束，并区分找到解、证明无解与未知。[OR-Tools 文档](https://developers.google.com/optimization/cp/cp_solver/) 首版可预枚举沿走廊的合法房间和门组合，用冲突图选取组合。先做小规模穷举对照，再评估 CP-SAT 与 Rust 原生搜索的延迟、部署体积和重放稳定性。求解器不进入对外契约。
- MCP 定义工具输入、结构化结果及错误处理。[工具规范](https://modelcontextprotocol.io/specification/2025-06-18/server/tools) 对 Antara 返回短摘要和带版本的资源引用，避免让模型从大段坐标或图片反算面积。长任务状态由 Palpa 管理，避免绑定某个宿主的任务扩展。

## 3. 项目证据及反例

在仓库根目录用现有 debug 二进制复跑，输入是已提取的 body，未重新打开原始 DWG。

| 命令（前缀为 target/debug/palpa） | 本次观察 |
|---|---|
| `verify out/s01/body --version 1027` | 8 类 259/259 equal，墙 134、洞口 40 |
| `verify out/v9_body_t1 --version 1027v9` | 8 类 259/259 equal，报告含 text 覆盖 |
| `verify out/sample09_1018_body --version 1018` | 墙 132/132，洞口 40 条分别试 a、b，命中 7、33。不可将两行分母相加，逐对象唯一匹配另验。 |

[旧 PRD §七](PRD-v0.2.md) 记录过 2600 条回环成功但插入点为常量的反例。[ARX 报告 §9](ARX-REPORT.md) 区分了房间标注开关与仍待差分的数值字段。由此得出两项发布条件：关键几何需独立参照，标注文本和候选面积字段只能交叉核对。

[当前 MCP](../crates/palpa-cli/src/mcp.rs) 的 load_doc 用扫描版本号筛选并对 main 做 roundtrip。[交接记录](MAC-HANDOFF.md) 的 1027v9 双流成绩不可外推至该路径。[CAD 桥](../crates/palpa-cad/src/bridge.rs) 有跳过实体统计。即使 DXF 读回数量一致，也只能证明已映射子集的相应统计一致。

## 4. 立项前验证

请 3 位平面设计人员各带 2 个获授权的近期改图任务，覆盖办公、住宅或其他实际高频业态。逐次记录原图清理、面积表、出案、改案用时及返工原因。观察他们会锁什么、何时拒绝一个“放得下”的方案、交付拿去做什么。保留匿名任务单及签认的对照图，不把图纸送到第三方服务。

若不足 4/6 个任务可抽象为固定交通区旁的分区，保留通用分析层，按实际频率重选首个排布模板。若主要工作量在整理底图，优先交付纠错和面积复核。六个任务只用于选择试点，不能估算市场份额。
