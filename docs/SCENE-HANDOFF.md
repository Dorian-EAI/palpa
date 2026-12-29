# Palpa 场景、墙厚预演与 Antara 接入交接单

**交付范围**　基于 700a44c 的本地工作区。完成二维墙体、洞口、重建房间的只读场景投影，MCP 查询与一次墙厚变更的影响预演，以及 Antara 可独立校验的文件包。源数据仍由 DWG 和可选 SpacePatch 提供。尚无通用项目库、跨图纸版本的永久 ID、持久编辑事务或 Antara App 实机验收。本轮不改变已有 Site 输入和 plan_export 包。

## 1. 复现

从项目根运行，目标目录必须尚不存在。真实样图在本机 out/exp_space，未随源码分发的环境可使用具有已识别宿主及房间的同类样图。需要 Rust、Node 和 Python 3。

```sh
cargo test --workspace --locked --offline
cargo build --release --locked --offline -p palpa-cli
target/release/palpa space out/exp_space/t1-src.dwg --scene-out out/scene-review-01
node tools/check-scene.mjs out/scene-review-01
python3 tools/check-scene-mcp.py target/release/palpa out/exp_space/t1-src.dwg
```

最后一条使用临时目录并启动独立 stdio 进程。核对完整场景相等、旧版本拒绝、变更仅预演、原图摘要不变、篡改 SVG 被拒绝。脚本选取第一个同时关联墙和房间的洞口，宿主加厚 100 mm。禁止用关闭 Python 断言的模式执行。

## 2. Agent 接口

通过 `palpa mcp` 调用新增只读工具 `cad_scene`。先查摘要，再按需获取 `walls`、`openings`、`rooms`、`issues`、`skipped` 或 `full`。下列为 tools/call 的 params，替换第二条的引用值。

```json
{"name":"cad_scene","arguments":{"path":"out/exp_space/t1-src.dwg","view":"walls"}}
```

```json
{"name":"cad_scene","arguments":{"path":"out/exp_space/t1-src.dwg","resize":{"base_revision":"上次响应的 revision","wall_id":"items 中的 id","thickness_mm":300}}}
```

结果同时包含 text 与 structuredContent。预演以原轴线为中心，将左右面宽各设为目标厚度的一半。偏心墙会被重新居中。只接受大于 0 且不超过 10000 mm 的厚度。未实现锁边、移动轴线或修改 DWG。每次重读并校验源文件，缺失或过期基准返回 REVISION_CONFLICT。当前 MCP 固定使用未打补丁的源图和 2 mm 容差，其他容差或修正后的 CLI 版本不能直接用来提交预演。

- 顶层 revision 指向输入。after.revision 只描述假设结果，不能作为下次预演的基准。无提交动作。
- removed_rooms、added_rooms 表示边界集合差。不得直接解释成拆除或新建。changed_openings 同时包含宿主及相邻房间引用变化，不能直接解释成洞口移动。
- issues_added、issues_removed 按完整诊断记录比较，房号重排可能产生差异。requires_review 始终为 true。room_count_changed 仅反映数量，不能证明拓扑正确。以原图和人工标注核对。
- 当前整图重算，按类返回的 items 未分页。大图先取 summary。未增加远程服务，Antara 本地调用方应按既有契约限制项目根和敏感日志。cad_scene 延用 CAD 文件路径接口，未实现独立项目隔离。

## 3. 数据约定

|产物|消费规则|
|---|---|
|manifest.json|识别 palpa.scene.bundle/1，最后发布。只读取其列出的相对文件，核对大小和 SHA256。目录独占创建，目标已存在则失败。|
|scene.json|palpa.scene/1，DWG 模型坐标、长度 mm、面积 m²、Y 向上、旋转弧度。仅投影已识别的墙与洞口及推导房间。查看 issues 和 skipped 后才可判断数据覆盖。|
|floor.svg|二维示意图，墙面多边形、洞口线、房间多边形。SVG id 对应 JSON id。模型到 SVG 用户坐标为 (x,−y)，屏幕点击还要逆变换视图缩放和平移。|

墙和洞口 ID 取源文件摘要、类型、句柄。房间 ID 取源摘要及规范化边界摘要，忽略环起点、绕向和重复闭合点。坐标使用精确浮点位，几何微扰、顶点增减或源文件重存都会影响身份。space_ref 只供当前版本定位。用 host_wall_id、left_room_id、right_room_id、room_ids 建关系。空引用表示没有识别到对应对象，不能自动推断为室外。门与窗通过 kind 区分，窗不得作为通行边。

source_sha256 标识输入文件，space_revision 保留旧空间修正链，revision 标识导出场景内容及有效容差。三者与 plan_* 的 Site revision 各有用途，不能互换。该包不含原图、完整 CAD 图层或材料，不能从 SVG 还原 DWG。

## 4. 实测与风险

全工作区 211 项测试通过。发布版和 dist 内签名版 CLI 均通过真实样图的独立 Node 校验及 MCP 预演脚本。

- 本机 t1-src.dwg 识别 146 墙、40 洞口、33 房间，219 个 SVG ID。101 条诊断包含 88 个开放端。skipped 为零仅表示进入本次空间筛选的候选没有被拒绝。
- 真实宿主墙 0xFF9E5 从 200 改到 300 mm。原来全图取最大面宽，闭合半径由 202 变 302 mm，房间数 33 → 39。已改为候选两段所属墙的最大面宽计算，保留 100 mm 下限。复测 33 → 33，5 个旧边界退出、5 个新边界进入、7 个洞口记录变化，诊断增加 4、移除 2。仍需在图上逐项复核。新规则对其他混合厚度图和手工补线也生效。
- 合成测试覆盖远处厚墙不得闭合本地缺口、环身份、过期版本、预演不改输入及 4 m × 3 m 轴线矩形单侧加厚后的 10.26 m²。真实图无人工金标准。
- Node 脚本为独立文件消费者，验证清单、对象引用和 SVG ID，未接入 Antara Node 引擎或 iOS 渲染器。遵循[既有本地契约](ANTARA-ACCEPTANCE-REPLY.md)，不将原始图纸、坐标、房名、令牌及绝对路径写入宿主日志。

## 5. 下一批 hands-off

|责任与顺序|范围与约束|交付与验收|
|---|---|---|
|P0 主工程负责人，几何复核|[space.rs](../crates/palpa-plan/src/space.rs)、[scene.rs](../crates/palpa-plan/src/scene.rs)。用同一厚墙案例标注实际受影响面，检查薄墙与手工补线。|提交新旧边界叠图与人工标注。远处分区保持不变，所有异常可定位。区分边界变化、分裂、合并，歧义时保留待确认。|
|P0 主工程负责人，编辑事务|抽取 GUI 原生写回与撤销逻辑，令 GUI 和 MCP 共用同一操作。先支持已验证的墙宽字段，保留偏心策略。|输入含基准版本、操作 ID 和确认后的预演摘要。旧版本拒绝、重复请求不重写、失败整体回滚，另存重开核对原生字段、墙线和宿主关系。通过前保持只读。|
|P0 Antara 负责人，可并行|以 [Node 校验器](../tools/check-scene.mjs) 为样例，在真实项目根内映射 Scene IR，明确坐标变换与单位。首期沿用本地 MCP、token、ACL，不更换 Site JSON。|iOS 点击房间回查同 ID，选中门能定位宿主及相邻房间。拒绝越界路径、摘要不符和旧版本，跨会话恢复同一选案。给出宿主录屏与脱敏断言。|
|P1 数据负责人|建立项目稳定 ID 与源版本映射，保留建筑对象谱系和修正补丁。先验证再引入 SQLite 或 .palpa 容器。|同文件重排、另存、拆分与合并分别测试，歧义不自动继承人工确认。|
|P1 Agent 与 GUI 负责人|在 [MCP 路由](../crates/palpa-cli/src/mcp.rs) 增加按对象和范围查询，GUI 显示预演叠图与问题定位。|同一版本下查询、点击和预演引用一致。记录大图耗时、响应字节数及回归样例。|

暂缓 IFC、GLB、USDZ 和完整三维构件。先完成空间真实性、可回退编辑与 Antara 双向验证，再决定三维交换范围。
