//! Explicit, audited forwarding table from Palpa catalog aliases to CADCraft's
//! built-in interactive command engine (`cadcraft_engine::cmd`).
//!
//! Rules:
//! - Exact alias match only; never guess.
//! - Every `target` (or `script`'s first token) must exist in CADCraft's registry
//!   (enforced by a single loop unit test).
//! - Forwarded commands run in CADCraft's real interactive state machine, so
//!   clicking on the canvas, typing coordinates in either command line, Enter and
//!   Esc all behave like native CAD commands.
//! - Semantics are basic CAD equivalents (e.g. `TFillet` → `FILLET` on lines),
//!   NOT parametric `TCH_*` object operations; UI labels and status messages say so.

/// `(target_command_id, explanation_shown_to_user, optional_script_override)`
pub struct ForwardSpec {
    pub target: &'static str,
    pub note: &'static str,
    pub script: Option<&'static str>,
}

/// `(alias, target, note, script)`
const TABLE: &[(&str, &str, &str, Option<&str>)] = &[
    // 工具 / 基础绘图与修改
    ("TRect", "rectang", "画矩形：转交基础 CAD 矩形 RECTANG", None),
    ("TMove", "move", "移位：转交移动 MOVE（选对象后在画布取基点/终点）", None),
    ("TDragMove", "move", "自由移动：转交移动 MOVE", None),
    ("TDragCopy", "copy", "自由复制：转交复制 COPY", None),
    ("TPasteClip", "pasteclip", "自由粘贴：转交粘贴 PASTECLIP", None),
    ("TJointLine", "join", "连接线段：转交合并 JOIN", None),
    ("TRemoveDup", "overkill", "消除重线：转交消重 OVERKILL", None),
    ("TRemoveDupObj", "overkill", "消除图元：转交消重 OVERKILL", None),
    ("DrawOrderF", "draworder", "前置：转交绘图次序 DRAWORDER（按命令行提示选 F/输入关键字）", None),
    ("DrawOrderB", "draworder", "后置：转交绘图次序 DRAWORDER", None),
    ("DrawOrderU", "draworder", "置对象上：转交绘图次序 DRAWORDER", None),
    ("DrawOrderA", "draworder", "置对象下：转交绘图次序 DRAWORDER", None),
    ("TExplode", "explode", "分解对象：转交分解 EXPLODE（对原生 TCH 自定义类需天正解释器，对普通块/多段线直接生效）", None),
    ("TLineToPoly", "pedit", "线变复线：转交多段线编辑 PEDIT（可将直线转为多段线）", None),
    ("TPolyGlobleWidth", "pedit", "加粗曲线：转交多段线编辑 PEDIT（选宽度 W）", None),
    ("TFullView", "zoom", "视图满屏：执行 ZOOM E（缩放至图形范围）", Some("ZOOM E")),
    // 墙体上的基础几何等价（明确非参数化墙算法）
    ("TFillet", "fillet", "倒墙角：转交基础圆角 FILLET（作用于普通线段，非参数化墙体连接）", None),
    ("TChamfer", "chamfer", "倒斜角：转交基础倒角 CHAMFER（作用于普通线段）", None),
    ("TOffset", "offset", "净距偏移：转交基础偏移 OFFSET（按普通图元偏移，不做墙净距识别）", None),
    // 尺寸标注
    ("TQuickDim", "qdim", "快速/自由标注：转交快速标注 QDIM", None),
    ("TDimRad", "dimradius", "半径标注：转交半径标注 DIMRADIUS", None),
    ("TDimDia", "dimdiameter", "直径标注：转交直径标注 DIMDIAMETER", None),
    ("TDimAng", "dimangular", "角度标注：转交角度标注 DIMANGULAR", None),
    ("TDimArc", "dimarc", "弧弦标注：转交弧长标注 DIMARC（基础弧标注）", None),
    ("TArrangeDim", "dimaligned", "对齐标注：转交对齐标注 DIMALIGNED", None),
    ("TParallelDim", "dimaligned", "平行标注：转交对齐标注 DIMALIGNED", None),
    ("TDim3", "dimlinear", "门窗标注：转交线性标注 DIMLINEAR（普通线性尺寸）", None),
    ("TDimWall", "dimlinear", "墙厚标注：转交线性标注 DIMLINEAR（普通线性尺寸）", None),
    ("TDimTP", "dimlinear", "两点标注：转交线性标注 DIMLINEAR", None),
    ("TDimInDoor", "dimlinear", "内门标注：转交线性标注 DIMLINEAR", None),
    ("TDIMSTAIR", "dimlinear", "楼梯标注：转交线性标注 DIMLINEAR", None),
    ("TDimMP", "dimcontinue", "逐点标注：转交连续标注 DIMCONTINUE", None),
    ("TBreakDim", "dimcontinue", "增补尺寸：转交连续标注 DIMCONTINUE", None),
    ("TChDimText", "dimedit", "更改文字：转交标注编辑 DIMEDIT", None),
    ("TResetDimP", "dimtedit", "文字复位：转交标注文字编辑 DIMTEDIT", None),
    ("TDimBreak", "dimbreak", "尺寸打断：转交标注打断 DIMBREAK", None),
    ("TDimISOmetry", "dimspace", "尺寸等距：转交标注间距 DIMSPACE", None),
    // 符号标注
    ("TCoord", "dimordinate", "坐标标注：转交坐标标注 DIMORDINATE", None),
    ("TLeader", "leader", "引出标注：转交引线 LEADER（普通引线，非天正注释对象）", None),
    ("TArrow", "leader", "箭头引注：转交引线 LEADER（普通引线）", None),
    // 文字表格
    ("TStyleEx", "style", "文字样式：转交文字样式 STYLE", None),
    ("TText", "text", "单行文字：转交单行文字 TEXT", None),
    ("TMText", "mtext", "多行文字：转交多行文字 MTEXT", None),
    ("TNewSheet", "table", "新建表格：转交表格 TABLE", None),
    ("TRepFind", "find", "查找替换：转交查找 FIND", None),
    ("TTextReplace", "find", "文字替换：转交查找/替换 FIND", None),
    ("TTextEditInBlock", "textedit", "改块内字：转交文字编辑 TEXTEDIT", None),
    // 图层控制
    ("TOffOtherLayer", "layiso", "关闭其它：转交图层隔离 LAYISO", None),
    ("TOnLayer", "layon", "打开图层：转交图层打开全部 LAYON", None),
    ("TLockLayer", "laylck", "锁定图层：转交图层锁定 LAYLCK", None),
    ("TUnLockLayer", "layulk", "解锁图层：转交图层解锁 LAYULK", None),
    ("TGChangeLayer", "laycur", "图元改层：转交改至当前图层 LAYCUR", None),
    ("TBlkLay", "laycur", "图块改层：转交改至当前图层 LAYCUR", None),
    ("TMergeLayer", "laymrg", "合并图层：转交图层合并 LAYMRG", None),
    // 查询 / 面积 / 测量
    ("TCountArea", "area", "面积统计：转交面积测量 AREA（基础测量，非自动汇总）", None),
    ("TGetExtend", "list", "测量边界：转交列表查询 LIST", None),
    ("TLengthSumm", "measuregeom", "长度统计：转交几何测量 MEASUREGEOM（基础测量）", None),
    // 图案填充 / 图块
    ("FillSect", "hatch", "剖面填充：转交图案填充 HATCH（基础填充命令）", None),
    ("FillColor", "hatch", "颜色填充：转交图案填充 HATCH（选 SOLID 图案填色）", None),
    ("MWTC", "hatch", "木纹填充：转交图案填充 HATCH（基础图案填充）", None),
    ("WIPEOUT", "wipeout", "任意屏蔽：转交区域覆盖 WIPEOUT", None),
    ("TBlkBuild", "block", "快速建块：转交创建块 BLOCK", None),
    ("TMVBlock", "block", "生二维块：转交创建块 BLOCK（普通静态块，非动态块）", None),
    ("TBlkname", "rename", "图块改名：转交重命名 RENAME", None),
    ("TExtractEntFromBlock", "ncopy", "块内提取：转交嵌套复制 NCOPY", None),
    // 单位
    ("TUnitSet", "units", "单位设置：转交图形单位 UNITS", None),
    // 显隐 / 对齐 / 统一标高 / 命名视图（基础 CAD 等价）
    ("TMkHide", "hideobjects", "局部隐藏：转交隐藏对象 HIDEOBJECTS（仅本次会话隐藏，不写入 DWG）", None),
    ("TLocVis", "isolateobjects", "局部可见：转交隔离对象 ISOLATEOBJECTS（仅显示所选对象，本次会话生效）", None),
    ("TUnHide", "unisolateobjects", "恢复可见：转交结束隔离 UNISOLATEOBJECTS（恢复被隐藏/隔离的对象）", None),
    ("ParallelEnt", "offset", "平行：转交偏移 OFFSET（选直线→输入 T/Through→指定通过点，画平行线）", None),
    ("TModElev", "flatten", "统一标高：转交展平 FLATTEN（Z 归零，三维多段线转二维多段线）", None),
    ("TSaveView", "view", "视图存盘：转交命名视图 VIEW（按提示选保存/恢复命名视图）", None),
    // 表格 / 文件布图
    ("TSplitSheet", "table.break", "拆分表格：转交 TABLE 分段（交互选表格后按最大段高拆分；仅对 CADCraft 原生 TABLE 生效，天正原生表格对象不适用）", None),
    ("TMakeVPNew", "mview", "定义视口：转交 MVIEW（在布局中点取角点创建矩形视口；天正多视口对象 TDbMultiViewInsert 不等价）", None),
    ("tzbd", "compare", "整图比对：转交 COMPARE（按提示输入另一打开图纸名或文件路径，做图元增/删/改差异比对）", None),
    ("TBindReference", "-xref", "批量绑定：转交 -XREF 的 Bind 选项（输入 B 绑定，名称 * 绑定全部外部参照）", None),
];

pub fn forward_for(alias: &str) -> Option<ForwardSpec> {
    let a = alias.trim();
    TABLE
        .iter()
        .find(|(k, _, _, _)| *k == a)
        .map(|(_, target, note, script)| ForwardSpec {
            target,
            note,
            script: *script,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_forward_target_exists_in_cadcraft_registry_and_has_no_duplicates() {
        let mut seen = HashSet::new();
        for (alias, target, _note, script) in TABLE {
            assert!(seen.insert(*alias), "duplicate forward alias {alias}");
            assert!(
                cadcraft_engine::find_command(target).is_some(),
                "forward target `{target}` for `{alias}` is NOT in CADCraft command registry"
            );
            if let Some(s) = script {
                let first = s.split_whitespace().next().unwrap().to_ascii_lowercase();
                assert!(
                    cadcraft_engine::find_command(&first).is_some(),
                    "script `{s}` first token `{first}` not a CADCraft command"
                );
            }
        }
        assert!(TABLE.len() >= 60, "expected >=60 real forwards, got {}", TABLE.len());
    }
}
