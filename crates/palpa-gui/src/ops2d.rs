//! Selection-driven standard-CAD edits: align / distribute, text utilities and
//! line tweaks. Every operation is mirrored to the native `CadDocument` by
//! handle (the bridge keeps IR, `Drawing` and `CadDocument` handles identical);
//! entities created here take the SAME fresh handle in both documents so later
//! operations still find them.
//!
//! These are honest basic-CAD operations on ordinary entities, not Tianzheng
//! parametric object algorithms (see docs/CATALOG-321-INVENTORY.md, bucket G).

use acadrust::Handle as AHandle;
use palpa_cad::doc::{self, Drawing, EntityKind, Handle, Space};
use palpa_cad::geom::Vec3;
use palpa_dwg::writeback;

// ── Align / distribute ─────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignMode {
    Left,
    Right,
    HCenter,
    Top,
    Bottom,
    VCenter,
    DistributeH,
    DistributeV,
}

impl AlignMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "水平齐左",
            Self::Right => "水平齐右",
            Self::HCenter => "水平齐中",
            Self::Top => "垂直齐顶",
            Self::Bottom => "垂直齐底",
            Self::VCenter => "垂直齐中",
            Self::DistributeH => "水平间距",
            Self::DistributeV => "垂直间距",
        }
    }
}

/// `(handle, dx, dy)` translations that align / distribute the selected
/// entities by their bounding boxes. At least 2 entities for align, 3 for
/// distribute. Entities that share a handle are counted once.
pub fn plan_align(
    drawing: &Drawing,
    handles: &[u64],
    mode: AlignMode,
) -> Result<Vec<(u64, f64, f64)>, String> {
    let Some(store) = drawing.space(&Space::Model) else {
        return Err("模型空间不可用".into());
    };
    let mut seen = std::collections::HashSet::new();
    let mut items: Vec<(u64, doc::geom::Bounds2)> = Vec::new();
    for &h in handles {
        if !seen.insert(h) {
            continue;
        }
        let Some(e) = store.get(Handle(h)) else {
            continue;
        };
        let b = doc::entity_bounds(drawing, e, 0);
        if !b.is_empty() {
            items.push((h, b));
        }
    }
    let need = match mode {
        AlignMode::DistributeH | AlignMode::DistributeV => 3,
        _ => 2,
    };
    if items.len() < need {
        return Err(format!(
            "请先选择至少 {need} 个对象（当前选中 {} 个可移动图元）",
            items.len()
        ));
    }
    let mut group = doc::geom::Bounds2::EMPTY;
    for (_, b) in &items {
        group = group.union(b);
    }
    let mut moves = Vec::new();
    match mode {
        AlignMode::Left => {
            for (h, b) in &items {
                moves.push((*h, group.min.x - b.min.x, 0.0));
            }
        }
        AlignMode::Right => {
            for (h, b) in &items {
                moves.push((*h, group.max.x - b.max.x, 0.0));
            }
        }
        AlignMode::HCenter => {
            let c = group.center().x;
            for (h, b) in &items {
                moves.push((*h, c - b.center().x, 0.0));
            }
        }
        AlignMode::Top => {
            for (h, b) in &items {
                moves.push((*h, 0.0, group.max.y - b.max.y));
            }
        }
        AlignMode::Bottom => {
            for (h, b) in &items {
                moves.push((*h, 0.0, group.min.y - b.min.y));
            }
        }
        AlignMode::VCenter => {
            let c = group.center().y;
            for (h, b) in &items {
                moves.push((*h, 0.0, c - b.center().y));
            }
        }
        AlignMode::DistributeH => {
            // Sort by centre x; keep the two extremes and leave equal gaps
            // between neighbouring bounding boxes.
            items.sort_by(|a, b| a.1.center().x.total_cmp(&b.1.center().x));
            let total_w: f64 = items.iter().map(|(_, b)| b.width()).sum();
            let span = group.width();
            let gap = (span - total_w) / (items.len() - 1) as f64;
            let mut cursor = group.min.x;
            for (h, b) in &items {
                moves.push((*h, cursor - b.min.x, 0.0));
                cursor += b.width() + gap;
            }
        }
        AlignMode::DistributeV => {
            items.sort_by(|a, b| a.1.center().y.total_cmp(&b.1.center().y));
            let total_h: f64 = items.iter().map(|(_, b)| b.height()).sum();
            let span = group.height();
            let gap = (span - total_h) / (items.len() - 1) as f64;
            let mut cursor = group.min.y;
            for (h, b) in &items {
                moves.push((*h, 0.0, cursor - b.min.y));
                cursor += b.height() + gap;
            }
        }
    }
    moves.retain(|(_, dx, dy)| dx.abs() > 1e-9 || dy.abs() > 1e-9);
    if moves.is_empty() {
        return Err("所选对象已经对齐/等距，无需移动".into());
    }
    Ok(moves)
}

fn shift_v(v: &mut Vec3, dx: f64, dy: f64) {
    v.x += dx;
    v.y += dy;
}

fn shift_v2(v: &mut palpa_cad::geom::Vec2, dx: f64, dy: f64) {
    v.x += dx;
    v.y += dy;
}

fn translate_kind(kind: &mut EntityKind, dx: f64, dy: f64) -> bool {
    match kind {
        EntityKind::Line(l) => {
            shift_v(&mut l.a, dx, dy);
            shift_v(&mut l.b, dx, dy);
        }
        EntityKind::Point(p) => shift_v(&mut p.p, dx, dy),
        EntityKind::Circle(c) => shift_v(&mut c.center, dx, dy),
        EntityKind::Arc(a) => shift_v(&mut a.center, dx, dy),
        EntityKind::Ellipse(e) => shift_v(&mut e.center, dx, dy),
        EntityKind::LwPolyline(pl) => {
            for v in &mut pl.vertices {
                shift_v2(&mut v.p, dx, dy);
            }
        }
        EntityKind::Polyline3d(pl) => {
            for p in &mut pl.points {
                shift_v(p, dx, dy);
            }
        }
        EntityKind::Text(t) => {
            shift_v(&mut t.insert, dx, dy);
            if let Some(a) = &mut t.align_pt {
                shift_v(a, dx, dy);
            }
        }
        EntityKind::MText(t) => shift_v(&mut t.insert, dx, dy),
        EntityKind::Insert(i) => {
            shift_v(&mut i.insert, dx, dy);
            for a in &mut i.attribs {
                shift_v(&mut a.text.insert, dx, dy);
                if let Some(ap) = &mut a.text.align_pt {
                    shift_v(ap, dx, dy);
                }
            }
        }
        EntityKind::Hatch(h) => {
            for lp in &mut h.loops {
                for v in &mut lp.vertices {
                    shift_v2(&mut v.p, dx, dy);
                }
            }
        }
        EntityKind::Solid(s) => {
            for c in &mut s.corners {
                shift_v(c, dx, dy);
            }
        }
        EntityKind::Face3d(f) => {
            for c in &mut f.corners {
                shift_v(c, dx, dy);
            }
        }
        _ => return false,
    }
    true
}

/// Translate entities in the canvas `Drawing` by their planned moves.
pub fn translate_drawing(drawing: &mut Drawing, moves: &[(u64, f64, f64)]) -> usize {
    let Some(store) = drawing.space_mut(&Space::Model) else {
        return 0;
    };
    let mut n = 0;
    for &(h, dx, dy) in moves {
        let mut ok = false;
        store.modify(Handle(h), |e| {
            ok = translate_kind(&mut e.kind, dx, dy);
        });
        if ok {
            n += 1;
        }
    }
    n
}

/// Translate native `CadDocument` entities by their planned moves (same handles).
pub fn translate_native(doc: &mut acadrust::CadDocument, moves: &[(u64, f64, f64)]) -> usize {
    let mut n = 0;
    for &(h, dx, dy) in moves {
        n += writeback::transform_native_geometry(doc, &[h], &|x, y| Some((x + dx, y + dy)));
    }
    n
}

pub fn apply_moves(
    drawing: &mut Drawing,
    cad_doc: Option<&mut acadrust::CadDocument>,
    moves: &[(u64, f64, f64)],
) -> (usize, usize) {
    let canvas = translate_drawing(drawing, moves);
    let native = cad_doc.map_or(0, |d| translate_native(d, moves));
    (canvas, native)
}

// ── Synced entity creation (same fresh handle in Drawing and CadDocument) ──

fn native_layer_handle(doc: &acadrust::CadDocument, layer: &str) -> Option<AHandle> {
    doc.layers
        .get(layer)
        .and_then(|l| if l.handle.is_null() { None } else { Some(l.handle) })
}

fn push_drawing(drawing: &mut Drawing, handle: u64, layer: &str, kind: EntityKind) {
    drawing.ensure_layer(layer);
    let common = doc::Common {
        layer: layer.to_string(),
        ..Default::default()
    };
    if let Some(store) = drawing.space_mut(&Space::Model) {
        store.push(doc::Entity {
            handle: Handle(handle),
            common,
            kind,
        });
    }
}

/// Add a LINE to the canvas and (when present) the native document under the
/// same handle. Returns that handle.
pub fn add_line_synced(
    drawing: &mut Drawing,
    cad_doc: Option<&mut acadrust::CadDocument>,
    layer: &str,
    a: (f64, f64),
    b: (f64, f64),
) -> u64 {
    let h = drawing.new_handle().0;
    push_drawing(
        drawing,
        h,
        layer,
        EntityKind::Line(doc::Line {
            a: Vec3::new(a.0, a.1, 0.0),
            b: Vec3::new(b.0, b.1, 0.0),
        }),
    );
    if let Some(doc) = cad_doc {
        writeback::ensure_layer(doc, layer, None);
        let lh = native_layer_handle(doc, layer);
        let mut l = acadrust::Line::from_coords(a.0, a.1, 0.0, b.0, b.1, 0.0);
        l.common.handle = AHandle::new(h);
        l.common.layer = layer.to_string();
        l.common.layer_handle = lh;
        let _ = doc.add_entity(acadrust::EntityType::Line(l));
    }
    h
}

/// Add a single-line TEXT (left/baseline) under one shared handle.
pub fn add_text_synced(
    drawing: &mut Drawing,
    cad_doc: Option<&mut acadrust::CadDocument>,
    layer: &str,
    insert: (f64, f64),
    height: f64,
    rotation: f64,
    value: &str,
) -> u64 {
    let h = drawing.new_handle().0;
    push_drawing(
        drawing,
        h,
        layer,
        EntityKind::Text(doc::Text {
            insert: Vec3::new(insert.0, insert.1, 0.0),
            align_pt: None,
            height,
            value: value.to_string(),
            rotation,
            width_factor: 1.0,
            oblique: 0.0,
            style: "Standard".to_string(),
            halign: Default::default(),
            valign: Default::default(),
        }),
    );
    if let Some(doc) = cad_doc {
        writeback::ensure_layer(doc, layer, None);
        let lh = native_layer_handle(doc, layer);
        let mut t = acadrust::Text::new();
        t.common.handle = AHandle::new(h);
        t.common.layer = layer.to_string();
        t.common.layer_handle = lh;
        t.value = value.to_string();
        t.insertion_point = acadrust::Vector3::new(insert.0, insert.1, 0.0);
        t.height = height;
        t.rotation = rotation;
        t.style = "Standard".to_string();
        let _ = doc.add_entity(acadrust::EntityType::Text(t));
    }
    h
}

/// Add an MTEXT (top-left attachment) under one shared handle.
pub fn add_mtext_synced(
    drawing: &mut Drawing,
    cad_doc: Option<&mut acadrust::CadDocument>,
    layer: &str,
    insert: (f64, f64),
    height: f64,
    rotation: f64,
    value: &str,
) -> u64 {
    let h = drawing.new_handle().0;
    push_drawing(
        drawing,
        h,
        layer,
        EntityKind::MText(doc::MText {
            insert: Vec3::new(insert.0, insert.1, 0.0),
            height,
            width: 0.0,
            attach: 1,
            rotation,
            style: "Standard".to_string(),
            contents: value.to_string(),
            line_spacing: 1.0,
            line_spacing_exact: false,
            columns: None,
        }),
    );
    if let Some(doc) = cad_doc {
        writeback::ensure_layer(doc, layer, None);
        let lh = native_layer_handle(doc, layer);
        let mut m = acadrust::MText::new();
        m.common.handle = AHandle::new(h);
        m.common.layer = layer.to_string();
        m.common.layer_handle = lh;
        m.value = value.to_string();
        m.insertion_point = acadrust::Vector3::new(insert.0, insert.1, 0.0);
        m.height = height;
        m.rotation = rotation;
        m.style = "Standard".to_string();
        let _ = doc.add_entity(acadrust::EntityType::MText(Box::new(m)));
    }
    h
}

// ── Text utilities ─────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    Text,
    MText,
}

#[derive(Clone, Debug)]
pub struct TextItem {
    pub handle: u64,
    pub kind: TextKind,
    pub layer: String,
    pub value: String,
    pub height: f64,
    pub rotation: f64,
    pub insert: (f64, f64),
    pub bounds: doc::geom::Bounds2,
}

/// Collect TEXT / MTEXT entities: only those in `handles`, or every model-space
/// text when `handles` is `None`. Keeps the order of `handles`.
pub fn collect_texts(drawing: &Drawing, handles: Option<&[u64]>) -> Vec<TextItem> {
    let Some(store) = drawing.space(&Space::Model) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut push = |e: &doc::Entity, b: doc::geom::Bounds2| match &e.kind {
        EntityKind::Text(t) => out.push(TextItem {
            handle: e.handle.0,
            kind: TextKind::Text,
            layer: e.common.layer.clone(),
            value: t.value.clone(),
            height: t.height,
            rotation: t.rotation,
            insert: (t.insert.x, t.insert.y),
            bounds: b,
        }),
        EntityKind::MText(t) => out.push(TextItem {
            handle: e.handle.0,
            kind: TextKind::MText,
            layer: e.common.layer.clone(),
            value: t.contents.clone(),
            height: t.height,
            rotation: t.rotation,
            insert: (t.insert.x, t.insert.y),
            bounds: b,
        }),
        _ => {}
    };
    match handles {
        Some(hs) => {
            for &h in hs {
                if let Some(e) = store.get(Handle(h)) {
                    let b = doc::entity_bounds(drawing, e, 0);
                    push(e, b);
                }
            }
        }
        None => {
            for e in store.iter() {
                if matches!(e.kind, EntityKind::Text(_) | EntityKind::MText(_)) && e.common.visible {
                    let b = doc::entity_bounds(drawing, e, 0);
                    push(e, b);
                }
            }
        }
    }
    out
}

fn modify_text(
    drawing: &mut Drawing,
    cad_doc: Option<&mut acadrust::CadDocument>,
    handle: u64,
    value: Option<&str>,
    height: Option<f64>,
    rotation: Option<f64>,
) -> bool {
    let mut ok = false;
    if let Some(store) = drawing.space_mut(&Space::Model) {
        store.modify(Handle(handle), |e| match &mut e.kind {
            EntityKind::Text(t) => {
                if let Some(v) = value {
                    t.value = v.to_string();
                }
                if let Some(h) = height {
                    t.height = h;
                }
                if let Some(r) = rotation {
                    t.rotation = r;
                }
                ok = true;
            }
            EntityKind::MText(t) => {
                if let Some(v) = value {
                    t.contents = v.to_string();
                }
                if let Some(h) = height {
                    t.height = h;
                }
                if let Some(r) = rotation {
                    t.rotation = r;
                }
                ok = true;
            }
            _ => {}
        });
    }
    if let Some(doc) = cad_doc {
        writeback::patch_native_text(doc, handle, value, height, rotation, None);
    }
    ok
}

/// 转角自纠: snap selected text rotations to the nearest multiple of 90° when
/// they are within `tol_deg` of it (default 5°). Returns `(changed, notes)`.
pub fn snap_text_rotations(
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
    tol_deg: f64,
) -> (usize, Vec<String>) {
    let items = collect_texts(drawing, Some(handles));
    let mut changed = 0;
    let mut notes = Vec::new();
    for it in items {
        let deg = it.rotation.to_degrees().rem_euclid(360.0);
        let target = (deg / 90.0).round() * 90.0;
        let diff = (deg - target + 180.0).rem_euclid(360.0) - 180.0;
        if diff.abs() > 1e-9 && diff.abs() <= tol_deg {
            let rad = target.to_radians();
            if modify_text(drawing, cad_doc.as_deref_mut(), it.handle, None, None, Some(rad)) {
                changed += 1;
                notes.push(format!("{}: {:.2}°→{:.0}°", short_value(&it.value), deg, target));
            }
        }
    }
    (changed, notes)
}

/// 统一字高: set every selected text to `height` (mm).
pub fn set_text_heights(
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
    height: f64,
) -> Result<usize, String> {
    if !(height.is_finite() && height > 0.0 && height <= 100_000.0) {
        return Err(format!("字高无效：{height}"));
    }
    let items = collect_texts(drawing, Some(handles));
    if items.is_empty() {
        return Err("选区里没有文字对象（TEXT / MTEXT）".into());
    }
    let mut n = 0;
    for it in items {
        if modify_text(drawing, cad_doc.as_deref_mut(), it.handle, None, Some(height), None) {
            n += 1;
        }
    }
    Ok(n)
}

/// 文字加框: draw a rectangle around every selected text (4 LINEs on its layer).
pub fn add_text_frames(
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
    pad_ratio: f64,
) -> Result<(usize, usize), String> {
    let items = collect_texts(drawing, Some(handles));
    if items.is_empty() {
        return Err("选区里没有文字对象（TEXT / MTEXT）".into());
    }
    let mut frames = 0;
    let mut lines = 0;
    for it in items {
        if it.bounds.is_empty() {
            continue;
        }
        let p = (it.height * pad_ratio).max(0.0);
        let (x0, y0) = (it.bounds.min.x - p, it.bounds.min.y - p);
        let (x1, y1) = (it.bounds.max.x + p, it.bounds.max.y + p);
        let layer = it.layer.clone();
        let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        for i in 0..4 {
            add_line_synced(
                drawing,
                cad_doc.as_deref_mut(),
                &layer,
                corners[i],
                corners[(i + 1) % 4],
            );
            lines += 1;
        }
        frames += 1;
    }
    if frames == 0 {
        return Err("文字外接框为空，未加框".into());
    }
    Ok((frames, lines))
}

/// 文字互换: swap the contents of exactly two selected texts.
pub fn swap_two_texts(
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
) -> Result<String, String> {
    let items = collect_texts(drawing, Some(handles));
    let two = match items.len() {
        0 | 1 => return Err(format!("文字互换需要恰好 2 个文字对象（当前 {} 个）", items.len())),
        _ => [items[0].clone(), items[1].clone()],
    };
    let (a, b) = (&two[0], &two[1]);
    let ok_a = modify_text(drawing, cad_doc.as_deref_mut(), a.handle, Some(&b.value), None, None);
    let ok_b = modify_text(drawing, cad_doc.as_deref_mut(), b.handle, Some(&a.value), None, None);
    if !(ok_a && ok_b) {
        return Err("文字互换失败（句柄未找到）".into());
    }
    Ok(format!(
        "文字互换：{} ↔ {}",
        short_value(&a.value),
        short_value(&b.value)
    ))
}

/// Strip common MTEXT inline codes into plain single-line text.
pub fn clean_mtext(s: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() => {
                let c = chars[i + 1];
                match c {
                    'P' | 'p' => out.push(' '),
                    '~' => out.push(' '),
                    '\\' | '{' | '}' => out.push(c),
                    'f' | 'F' | 'H' | 'C' | 'c' | 'T' | 't' | 'Q' | 'A' | 'W' | 'w' | 'L' | 'l' | 'O' | 'o' | 'K' | 'k' => {
                        // skip parameter up to ';'
                        i += 2;
                        while i < chars.len() && chars[i] != ';' {
                            i += 1;
                        }
                        i = i.saturating_sub(1); // compensate loop increment
                    }
                    _ => out.push(c),
                }
                i += 2;
            }
            '{' | '}' => {
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out.trim().to_string()
}

fn short_value(s: &str) -> String {
    let one = s.replace('\n', " ");
    let chars: Vec<char> = one.chars().take(10).collect();
    let mut out: String = chars.into_iter().collect();
    if one.chars().count() > 10 {
        out.push('…');
    }
    out
}

/// 文字转化: toggle selected texts between single-line TEXT and MTEXT.
/// Returns `(text_to_mtext, mtext_to_text)`.
pub fn convert_text_kinds(
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
) -> Result<(usize, usize), String> {
    let items = collect_texts(drawing, Some(handles));
    if items.is_empty() {
        return Err("选区里没有文字对象（TEXT / MTEXT）".into());
    }
    let (mut a, mut b) = (0, 0);
    for it in items {
        let layer = it.layer.clone();
        match it.kind {
            TextKind::Text => {
                let top_left = (it.bounds.min.x, it.bounds.max.y);
                drawing.remove_entity(Handle(it.handle));
                if let Some(doc) = cad_doc.as_deref_mut() {
                    writeback::remove_entities(doc, &[it.handle]);
                }
                add_mtext_synced(
                    drawing,
                    cad_doc.as_deref_mut(),
                    &layer,
                    top_left,
                    it.height.max(1.0),
                    it.rotation,
                    &it.value,
                );
                a += 1;
            }
            TextKind::MText => {
                let plain = clean_mtext(&it.value);
                drawing.remove_entity(Handle(it.handle));
                if let Some(doc) = cad_doc.as_deref_mut() {
                    writeback::remove_entities(doc, &[it.handle]);
                }
                add_text_synced(
                    drawing,
                    cad_doc.as_deref_mut(),
                    &layer,
                    (it.bounds.min.x, it.bounds.min.y),
                    it.height.max(1.0),
                    it.rotation,
                    &plain,
                );
                b += 1;
            }
        }
    }
    Ok((a, b))
}

/// 文字合并: replace the selected texts by one MTEXT at their union's top-left;
/// every source becomes one paragraph (`\P`). Returns `(merged, new_handle)`.
pub fn merge_texts(
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
) -> Result<(usize, u64), String> {
    let items = collect_texts(drawing, Some(handles));
    if items.len() < 2 {
        return Err(format!("文字合并至少需要 2 个文字对象（当前 {} 个）", items.len()));
    }
    let mut union = doc::geom::Bounds2::EMPTY;
    for it in &items {
        union = union.union(&it.bounds);
    }
    let first = &items[0];
    let layer = first.layer.clone();
    let height = items.iter().map(|t| t.height).fold(0.0_f64, f64::max).max(1.0);
    let parts: Vec<String> = items
        .iter()
        .map(|t| match t.kind {
            TextKind::Text => t.value.replace("\\P", " ").replace('\n', " "),
            TextKind::MText => t.value.clone(),
        })
        .collect();
    let contents = parts.join("\\P");
    for it in &items {
        drawing.remove_entity(Handle(it.handle));
    }
    if let Some(doc) = cad_doc.as_deref_mut() {
        let hs: Vec<u64> = items.iter().map(|t| t.handle).collect();
        writeback::remove_entities(doc, &hs);
    }
    let top_left = (union.min.x, union.max.y);
    let new_h = add_mtext_synced(
        drawing,
        cad_doc.as_deref_mut(),
        &layer,
        top_left,
        height,
        first.rotation,
        &contents,
    );
    Ok((items.len(), new_h))
}

/// 文字打断: split each selected text in half by character count; the original
/// keeps the left half, a new TEXT/MTEXT at the split point holds the right half.
/// Returns `(split_count, new_entity_count)`.
pub fn split_texts_mid(
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
) -> Result<(usize, usize), String> {
    let items = collect_texts(drawing, Some(handles));
    if items.is_empty() {
        return Err("选区里没有文字对象（TEXT / MTEXT）".into());
    }
    let (mut split, mut added) = (0, 0);
    for it in items {
        let plain = match it.kind {
            TextKind::Text => it.value.clone(),
            TextKind::MText => it.value.clone(),
        };
        let chars: Vec<char> = plain.chars().collect();
        if chars.len() < 2 {
            continue;
        }
        let mid = chars.len() / 2;
        let left: String = chars[..mid].iter().collect();
        let right: String = chars[mid..].iter().collect();
        let (dx, dy) = (it.rotation.cos(), it.rotation.sin());
        let frac = mid as f64 / chars.len() as f64;
        let width = it.bounds.width().max(it.height * 0.9 * chars.len() as f64);
        let off = width * frac;
        let layer = it.layer.clone();
        modify_text(drawing, cad_doc.as_deref_mut(), it.handle, Some(&left), None, None);
        match it.kind {
            TextKind::Text => {
                let ins = (it.insert.0 + dx * off, it.insert.1 + dy * off);
                add_text_synced(
                    drawing,
                    cad_doc.as_deref_mut(),
                    &layer,
                    ins,
                    it.height.max(1.0),
                    it.rotation,
                    &right,
                );
            }
            TextKind::MText => {
                let ins = (it.insert.0 + dx * off, it.insert.1 + dy * off);
                add_mtext_synced(
                    drawing,
                    cad_doc.as_deref_mut(),
                    &layer,
                    ins,
                    it.height.max(1.0),
                    it.rotation,
                    &right,
                );
            }
        }
        split += 1;
        added += 1;
    }
    if split == 0 {
        return Err("所选文字均不足 2 个字符，未打断".into());
    }
    Ok((split, added))
}

/// Traditional → simplified pairs covering the common architectural characters.
const T2S_PAIRS: &str = "國国萬万與与專专業业東东車车馬马門门開开關关間间電电線线氣气機机體体樓楼層层牆墙磚砖鋼钢鐵铁橋桥樑梁溝沟\
電电燈灯廳厅廚厨廁厕臥卧書书畫画圖图紙纸筆笔寫写說说詞词語语調调設设計计劃划達达運运進进遠远邊边區区園园圓圆場场塊块基基\
礎础臺台階阶際际陽阳陰阴險险際际雜杂雙双單单對对開开閉闭鎖锁門门窗窗戶户簷檐頂顶項项順顺須须預预領领題题類类顯显風风飛飞食食\
館馆馬马駕驾驗验體体魚鱼鳥鸟鵝鹅鷹鹰鹽盐麥麦黃黄點点黨党齊齐齒齿龍龙龜龟見见觀观覺觉規规視视覽览親亲計计訂订認认討讨讓让議议\
記记講讲證证評评識识譯译試试誠诚話话語语誤误請请謝谢讀读變变貝贝負负財财貨货責责貴贵買买費费資资賓宾賣卖質质貿贸賞赏購购賽赛\
贈赠贊赞贏赢趙赵趕赶躍跃車车軌轨軍军軒轩軟软軸轴輕轻載载較较輔辅輛辆輸输轉转辦办辭辞邊边遼辽遷迁選选遺遗還还邁迈郵邮鄉乡醫医\
釋释裡里裏里長长門门閃闪閉闭問问閒闲間间閘闸閣阁閱阅闆板闊阔隊队陽阳陰阴陣阵階阶隨随險险隱隐難难電电霧雾靈灵靜静響响頁页頂顶項项\
順顺須须預预領领頭头頻频題题額额顏颜願愿類类顧顾顯显風风颳刮飄飘飯饭飲饮飾饰飽饱餅饼養养餘余館馆饑饥馬马駐驻駕驾駛驶駝驼騎骑騙骗\
騰腾驅驱驕骄驗验驚惊驟骤體体鬆松鬍胡鬥斗鬧闹魚鱼鮮鲜鳥鸟鳴鸣鴨鸭鴻鸿鵝鹅鶴鹤鷹鹰鹽盐麗丽麥麦麵面黃黄點点齊齐齒齿齡龄龍龙龜龟";

/// Replace traditional characters with simplified ones using the built-in table.
pub fn to_simplified(s: &str) -> String {
    let pairs: Vec<char> = T2S_PAIRS.chars().filter(|c| !c.is_whitespace()).collect();
    let mut map = std::collections::HashMap::new();
    for c in pairs.chunks(2) {
        if let [a, b] = c {
            map.insert(*a, *b);
        }
    }
    s.chars()
        .map(|c| map.get(&c).copied().unwrap_or(c))
        .collect()
}

/// 繁简转换 over the selected texts (returns changed count and chars converted).
pub fn traditional_to_simplified(
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
) -> Result<(usize, usize), String> {
    let items = collect_texts(drawing, Some(handles));
    if items.is_empty() {
        return Err("选区里没有文字对象（TEXT / MTEXT）".into());
    }
    let (mut texts, mut chars) = (0, 0);
    for it in items {
        let converted = to_simplified(&it.value);
        if converted != it.value {
            let delta = it.value.chars().zip(converted.chars()).filter(|(a, b)| a != b).count();
            if modify_text(drawing, cad_doc.as_deref_mut(), it.handle, Some(&converted), None, None) {
                texts += 1;
                chars += delta;
            }
        }
    }
    if texts == 0 {
        return Err("所选文字没有可转换的繁体字（内置常用繁简表）".into());
    }
    Ok((texts, chars))
}

/// 文字提取: gather `(value, x, y)` from the selected texts, or all model texts.
pub fn extract_text_rows(drawing: &Drawing, handles: Option<&[u64]>) -> Vec<(String, f64, f64)> {
    collect_texts(drawing, handles)
        .into_iter()
        .map(|t| (t.value, t.bounds.min.x, t.bounds.min.y))
        .collect()
}

// ── Line utilities (剖面加粗 / 连接扶手) ───────────────────────────────────

/// 居中加粗 / 向内加粗: give every selected entity an explicit lineweight.
pub fn set_lineweight(
    drawing: &mut Drawing,
    cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
    mm100: u16,
) -> Result<usize, String> {
    let mut n = 0;
    if let Some(store) = drawing.space_mut(&Space::Model) {
        for &h in handles {
            store.modify(Handle(h), |e| {
                e.common.lineweight = doc::Lineweight::Mm100(mm100.min(211));
                n += 1;
            });
        }
    }
    if n == 0 {
        return Err("选区没有可用图元".into());
    }
    if let Some(doc) = cad_doc {
        writeback::set_native_lineweight(doc, handles, mm100.min(211) as i16);
    }
    Ok(n)
}

/// 取消加粗: reset selected entities to BYLAYER lineweight.
pub fn clear_lineweight(
    drawing: &mut Drawing,
    cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
) -> Result<usize, String> {
    let mut n = 0;
    if let Some(store) = drawing.space_mut(&Space::Model) {
        for &h in handles {
            store.modify(Handle(h), |e| {
                e.common.lineweight = doc::Lineweight::ByLayer;
                n += 1;
            });
        }
    }
    if n == 0 {
        return Err("选区没有可用图元".into());
    }
    if let Some(doc) = cad_doc {
        let hs: std::collections::HashSet<AHandle> = handles.iter().map(|h| AHandle::new(*h)).collect();
        for e in doc.entities_mut() {
            if hs.contains(&e.common().handle) {
                e.common_mut().line_weight = acadrust::LineWeight::ByLayer;
            }
        }
    }
    Ok(n)
}

fn line_intersection(a1: (f64, f64), a2: (f64, f64), b1: (f64, f64), b2: (f64, f64)) -> Option<(f64, f64)> {
    let (x1, y1, x2, y2) = (a1.0, a1.1, a2.0, a2.1);
    let (x3, y3, x4, y4) = (b1.0, b1.1, b2.0, b2.1);
    let den = (x1 - x2) * (y3 - y4) - (y1 - y2) * (x3 - x4);
    if den.abs() < 1e-12 {
        return None;
    }
    let t = ((x1 - x3) * (y3 - y4) - (y1 - y3) * (x3 - x4)) / den;
    Some((x1 + t * (x2 - x1), y1 + t * (y2 - y1)))
}

/// 扶手接头: extend two selected LINEs to their intersection when the nearest
/// endpoints are within `max_extend` mm of it. Returns a status line.
pub fn connect_two_lines(
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
    max_extend: f64,
) -> Result<String, String> {
    let Some(store) = drawing.space(&Space::Model) else {
        return Err("模型空间不可用".into());
    };
    let mut lines: Vec<(u64, (f64, f64), (f64, f64))> = Vec::new();
    for &h in handles {
        if let Some(e) = store.get(Handle(h)) {
            if let EntityKind::Line(l) = &e.kind {
                lines.push((h, (l.a.x, l.a.y), (l.b.x, l.b.y)));
                if lines.len() == 2 {
                    break;
                }
            }
        }
    }
    if lines.len() < 2 {
        return Err(format!("需要恰好选择 2 条直线（当前 {} 条）", lines.len()));
    }
    let (h1, a1, a2) = lines[0];
    let (h2, b1, b2) = lines[1];
    let Some((ix, iy)) = line_intersection(a1, a2, b1, b2) else {
        return Err("两条直线平行，无交点".into());
    };
    let d = |p: (f64, f64)| (p.0 - ix).hypot(p.1 - iy);
    let pick = |p: (f64, f64), q: (f64, f64)| if d(p) <= d(q) { p } else { q };
    let near1 = pick(a1, a2);
    let near2 = pick(b1, b2);
    if d(near1) > max_extend || d(near2) > max_extend {
        return Err(format!(
            "交点距最近端 {} / {} mm，超过上限 {:.0} mm，未连接",
            d(near1).round(),
            d(near2).round(),
            max_extend
        ));
    }
    let na = if d(a1) <= d(a2) { ((ix, iy), a2) } else { (a1, (ix, iy)) };
    let nb = if d(b1) <= d(b2) { ((ix, iy), b2) } else { (b1, (ix, iy)) };
    if let Some(store) = drawing.space_mut(&Space::Model) {
        store.modify(Handle(h1), |e| {
            if let EntityKind::Line(l) = &mut e.kind {
                l.a = Vec3::new(na.0 .0, na.0 .1, l.a.z);
                l.b = Vec3::new(na.1 .0, na.1 .1, l.b.z);
            }
        });
        store.modify(Handle(h2), |e| {
            if let EntityKind::Line(l) = &mut e.kind {
                l.a = Vec3::new(nb.0 .0, nb.0 .1, l.a.z);
                l.b = Vec3::new(nb.1 .0, nb.1 .1, l.b.z);
            }
        });
    }
    if let Some(doc) = cad_doc.as_deref_mut() {
        writeback::set_native_line_points(doc, h1, na.0, na.1);
        writeback::set_native_line_points(doc, h2, nb.0, nb.1);
    }
    Ok(format!(
        "扶手接头：两条线延长/裁剪到交点 ({ix:.0}, {iy:.0})，伸出 {:.0} / {:.0} mm",
        d(near1),
        d(near2)
    ))
}

/// 调字基点 (TTextChangeAlign): re-anchor every selected TEXT to Left/Baseline
/// and every MTEXT to BottomLeft at its bounding-box lower-left corner, so
/// later edits share one base point. Returns changed count.
pub fn normalize_text_base(
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
) -> Result<usize, String> {
    let items = collect_texts(drawing, Some(handles));
    if items.is_empty() {
        return Err("选区里没有文字对象（TEXT / MTEXT）".into());
    }
    let mut n = 0;
    for it in items {
        let (x, y) = (it.bounds.min.x, it.bounds.min.y);
        let is_mtext = it.kind == TextKind::MText;
        let ok = if let Some(store) = drawing.space_mut(&Space::Model) {
            let mut hit = false;
            store.modify(Handle(it.handle), |e| match &mut e.kind {
                EntityKind::Text(t) => {
                    t.halign = doc::HAlign::Left;
                    t.valign = doc::VAlign::Baseline;
                    t.insert = Vec3::new(x, y, t.insert.z);
                    t.align_pt = None;
                    hit = true;
                }
                EntityKind::MText(t) => {
                    t.attach = 7; // bottom-left
                    t.insert = Vec3::new(x, y, t.insert.z);
                    hit = true;
                }
                _ => {}
            });
            hit
        } else {
            false
        };
        if ok {
            if let Some(doc) = cad_doc.as_deref_mut() {
                writeback::patch_native_text_align(doc, it.handle, x, y, is_mtext);
            }
            n += 1;
        }
    }
    if n == 0 {
        return Err("选区里没有可调整的文字".into());
    }
    Ok(n)
}

fn seg_intersection_params(
    a1: (f64, f64),
    a2: (f64, f64),
    b1: (f64, f64),
    b2: (f64, f64),
) -> Option<(f64, f64)> {
    let (rx, ry) = (a2.0 - a1.0, a2.1 - a1.1);
    let (sx, sy) = (b2.0 - b1.0, b2.1 - b1.1);
    let den = rx * sy - ry * sx;
    if den.abs() < 1e-12 {
        return None;
    }
    let qpx = b1.0 - a1.0;
    let qpy = b1.1 - a1.1;
    let t = (qpx * sy - qpy * sx) / den;
    let u = (qpx * ry - qpy * rx) / den;
    let eps = 1e-9;
    if t >= -eps && t <= 1.0 + eps && u >= -eps && u <= 1.0 + eps {
        Some((t.clamp(0.0, 1.0), u.clamp(0.0, 1.0)))
    } else {
        None
    }
}

/// 交点打断 (tlinebk): split every selected LINE at its interior intersections
/// with the other selected lines. Original handle keeps the first piece; the
/// rest are created with synced fresh handles in canvas and native document.
/// Returns `(lines_split, new_segments)`.
pub fn split_lines_at_intersections(
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
) -> Result<(usize, usize), String> {
    struct L {
        h: u64,
        a: (f64, f64),
        b: (f64, f64),
        layer: String,
    }
    let mut lines: Vec<L> = Vec::new();
    {
        let store = drawing.space(&Space::Model).ok_or("模型空间不可用")?;
        let mut seen = std::collections::HashSet::new();
        for &h in handles {
            if !seen.insert(h) {
                continue;
            }
            if let Some(e) = store.get(Handle(h)) {
                if let EntityKind::Line(l) = &e.kind {
                    lines.push(L { h, a: (l.a.x, l.a.y), b: (l.b.x, l.b.y), layer: e.common.layer.clone() });
                }
            }
        }
    }
    if lines.len() < 2 {
        return Err(format!("交点打断需要至少 2 条直线（当前 {} 条）", lines.len()));
    }
    let eps = 1e-6;
    let mut cuts: Vec<Vec<f64>> = vec![Vec::new(); lines.len()];
    for i in 0..lines.len() {
        for j in (i + 1)..lines.len() {
            if let Some((t, u)) = seg_intersection_params(lines[i].a, lines[i].b, lines[j].a, lines[j].b) {
                if t > eps && t < 1.0 - eps {
                    cuts[i].push(t);
                }
                if u > eps && u < 1.0 - eps {
                    cuts[j].push(u);
                }
            }
        }
    }
    let mut split_lines = 0usize;
    let mut new_segments = 0usize;
    for (i, l) in lines.iter().enumerate() {
        let mut ts = cuts[i].clone();
        ts.sort_by(f64::total_cmp);
        ts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        if ts.is_empty() {
            continue;
        }
        let at = |t: f64| (l.a.0 + (l.b.0 - l.a.0) * t, l.a.1 + (l.b.1 - l.a.1) * t);
        let mut pts = vec![l.a];
        pts.extend(ts.iter().map(|&t| at(t)));
        pts.push(l.b);
        if let Some(store) = drawing.space_mut(&Space::Model) {
            store.modify(Handle(l.h), |e| {
                if let EntityKind::Line(ln) = &mut e.kind {
                    ln.a = Vec3::new(pts[0].0, pts[0].1, ln.a.z);
                    ln.b = Vec3::new(pts[1].0, pts[1].1, ln.b.z);
                }
            });
        }
        if let Some(doc) = cad_doc.as_deref_mut() {
            writeback::set_native_line_points(doc, l.h, pts[0], pts[1]);
        }
        for k in 1..pts.len() - 1 {
            add_line_synced(drawing, cad_doc.as_deref_mut(), &l.layer, pts[k], pts[k + 1]);
            new_segments += 1;
        }
        split_lines += 1;
    }
    if split_lines == 0 {
        return Err("所选直线之间没有内部交点，无需打断".into());
    }
    Ok((split_lines, new_segments))
}

/// 柱齐墙边: translation `(dx, dy)` for a column outline so that its nearest
/// edge touches the wall face on the column's side of the wall axis.
pub fn column_align_delta(
    points: &[(f64, f64)],
    center: (f64, f64),
    wall_start: (f64, f64),
    wall_end: (f64, f64),
    faces: [f64; 2],
) -> Option<(f64, f64)> {
    if points.is_empty() {
        return None;
    }
    let (dx, dy) = (wall_end.0 - wall_start.0, wall_end.1 - wall_start.1);
    let len = dx.hypot(dy);
    if len < 1.0 {
        return None;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (nx, ny) = (-uy, ux);
    let signed = (center.0 - wall_start.0) * nx + (center.1 - wall_start.1) * ny;
    let rel: Vec<f64> = points
        .iter()
        .map(|p| (p.0 - center.0) * nx + (p.1 - center.1) * ny)
        .collect();
    let min_rel = rel.iter().cloned().fold(f64::INFINITY, f64::min);
    let max_rel = rel.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    // On the +n side the column's nearest edge is its min-rel edge and must sit
    // at +faces[0]; on the -n side the nearest edge is its max-rel edge at -faces[1].
    let want_signed = if signed >= 0.0 {
        faces[0].max(0.0) - min_rel
    } else {
        -faces[1].abs() - max_rel
    };
    let move_n = want_signed - signed;
    let _ = (ux, uy);
    Some((nx * move_n, ny * move_n))
}

/// 道路圆角 (filroad): fillet two selected LINEs with an arc of `radius`
/// tangent to both. Both lines are trimmed/extended to the tangent points and
/// the arc is emitted as short LINE segments on the first line's layer (canvas
/// and native document, same handles via `symbols::emit`).
pub fn fillet_two_lines(
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut acadrust::CadDocument>,
    handles: &[u64],
    radius: f64,
) -> Result<String, String> {
    if !(radius.is_finite() && radius > 0.0) {
        return Err("圆角半径无效".into());
    }
    let store = drawing.space(&Space::Model).ok_or("模型空间不可用")?;
    let mut picked: Vec<(u64, (f64, f64), (f64, f64), String)> = Vec::new();
    for &h in handles {
        if let Some(e) = store.get(Handle(h)) {
            if let EntityKind::Line(l) = &e.kind {
                picked.push((h, (l.a.x, l.a.y), (l.b.x, l.b.y), e.common.layer.clone()));
                if picked.len() == 2 {
                    break;
                }
            }
        }
    }
    if picked.len() < 2 {
        return Err(format!("道路圆角需要恰好选择 2 条直线（当前 {} 条）", picked.len()));
    }
    let (h1, a1, a2, layer) = picked[0].clone();
    let (h2, b1, b2, _) = picked[1].clone();
    let Some((px, py)) = line_intersection(a1, a2, b1, b2) else {
        return Err("两条直线平行，无法倒圆角".into());
    };
    let dist = |q: (f64, f64)| (q.0 - px).hypot(q.1 - py);
    // far endpoints define the kept direction away from the intersection
    let (far1, near1) = if dist(a1) >= dist(a2) { (a1, a2) } else { (a2, a1) };
    let (far2, near2) = if dist(b1) >= dist(b2) { (b1, b2) } else { (b2, b1) };
    let l1 = dist(far1);
    let l2 = dist(far2);
    if l1 < 1.0 || l2 < 1.0 {
        return Err("直线端点与交点重合，无法倒圆角".into());
    }
    let u1 = ((far1.0 - px) / l1, (far1.1 - py) / l1);
    let u2 = ((far2.0 - px) / l2, (far2.1 - py) / l2);
    let dot = (u1.0 * u2.0 + u1.1 * u2.1).clamp(-1.0, 1.0);
    let theta = dot.acos();
    if theta < 0.087 || theta > std::f64::consts::PI - 0.087 {
        return Err("两条直线夹角过小或近共线，无需倒圆角".into());
    }
    let t = radius / (theta / 2.0).tan();
    if t > l1 + 1e-6 || t > l2 + 1e-6 {
        let max_r = l1.min(l2) * (theta / 2.0).tan();
        return Err(format!(
            "圆角半径 {radius:.0} mm 过大：直线可用长度 {:.0}/{:.0} mm，最大半径约 {max_r:.0} mm",
            l1, l2
        ));
    }
    let t1 = (px + u1.0 * t, py + u1.1 * t);
    let t2 = (px + u2.0 * t, py + u2.1 * t);
    let bis = (u1.0 + u2.0, u1.1 + u2.1);
    let bl = bis.0.hypot(bis.1);
    if bl < 1e-9 {
        return Err("无法确定圆角方向".into());
    }
    let c = (px + bis.0 / bl * radius / (theta / 2.0).sin(), py + bis.1 / bl * radius / (theta / 2.0).sin());
    let ang = |q: (f64, f64)| (q.1 - c.1).atan2(q.0 - c.0);
    let ccw = |from: f64, to: f64| (to - from).rem_euclid(std::f64::consts::TAU);
    let (a1a, a2a) = (ang(t1), ang(t2));
    let sweep = if ccw(a1a, a2a) <= std::f64::consts::PI {
        ccw(a1a, a2a)
    } else {
        -ccw(a2a, a1a)
    };
    // trim both lines: near endpoint → tangent point
    if let Some(st) = drawing.space_mut(&Space::Model) {
        st.modify(Handle(h1), |e| {
            if let EntityKind::Line(l) = &mut e.kind {
                let (na, nb) = if dist(a1) <= dist(a2) { (t1, a2) } else { (a1, t1) };
                l.a = Vec3::new(na.0, na.1, l.a.z);
                l.b = Vec3::new(nb.0, nb.1, l.b.z);
            }
        });
        st.modify(Handle(h2), |e| {
            if let EntityKind::Line(l) = &mut e.kind {
                let (na, nb) = if dist(b1) <= dist(b2) { (t2, b2) } else { (b1, t2) };
                l.a = Vec3::new(na.0, na.1, l.a.z);
                l.b = Vec3::new(nb.0, nb.1, l.b.z);
            }
        });
    }
    if let Some(doc) = cad_doc.as_deref_mut() {
        let (na1, nb1) = if dist(a1) <= dist(a2) { (t1, a2) } else { (a1, t1) };
        let (na2, nb2) = if dist(b1) <= dist(b2) { (t2, b2) } else { (b1, t2) };
        writeback::set_native_line_points(doc, h1, na1, nb1);
        writeback::set_native_line_points(doc, h2, na2, nb2);
    }
    let n_seg = ((sweep.abs() / (6.0_f64).to_radians()).ceil() as usize).max(4).min(180);
    let mut prims: Vec<(String, crate::symbols::Prim)> = Vec::new();
    for i in 0..n_seg {
        let a = a1a + sweep * i as f64 / n_seg as f64;
        let b = a1a + sweep * (i as f64 + 1.0) / n_seg as f64;
        prims.push((
            layer.clone(),
            crate::symbols::Prim::Line(
                [c.0 + radius * a.cos(), c.1 + radius * a.sin()],
                [c.0 + radius * b.cos(), c.1 + radius * b.sin()],
            ),
        ));
    }
    let _ = crate::symbols::emit(drawing, cad_doc.as_deref_mut(), "道路圆角", (c.0, c.1), &prims);
    let _ = near1;
    let _ = near2;
    Ok(format!(
        "道路圆角：半径 {radius:.0} mm，切点 ({:.0},{:.0}) 与 ({:.0},{:.0})，圆心 ({:.0},{:.0})；两直线已裁到切点，圆弧 {} 段写入图层 {layer}（画布+DWG）",
        t1.0, t1.1, t2.0, t2.1, c.0, c.1, n_seg
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use palpa_cad::doc::Line as DLine;

    fn line(d: &mut Drawing, layer: &str, a: (f64, f64), b: (f64, f64)) -> u64 {
        palpa_cad::add_model_entity(
            d,
            layer,
            EntityKind::Line(DLine {
                a: Vec3::new(a.0, a.1, 0.0),
                b: Vec3::new(b.0, b.1, 0.0),
            }),
        )
        .unwrap()
        .0
    }

    fn text(d: &mut Drawing, layer: &str, x: f64, y: f64, h: f64, value: &str, rot_deg: f64) -> u64 {
        palpa_cad::add_model_entity(
            d,
            layer,
            EntityKind::Text(doc::Text {
                insert: Vec3::new(x, y, 0.0),
                align_pt: None,
                height: h,
                value: value.into(),
                rotation: rot_deg.to_radians(),
                width_factor: 1.0,
                oblique: 0.0,
                style: "Standard".into(),
                halign: Default::default(),
                valign: Default::default(),
            }),
        )
        .unwrap()
        .0
    }

    #[test]
    fn align_and_distribute_translate_both_documents_with_same_handles() {
        let mut d = palpa_cad::new_drawing();
        let mut doc = acadrust::CadDocument::default();
        // create three native lines with the same handles as the drawing
        let h1 = d.new_handle().0;
        push_drawing(&mut d, h1, "A", EntityKind::Line(doc::Line { a: Vec3::new(0.0, 0.0, 0.0), b: Vec3::new(10.0, 10.0, 0.0) }));
        let mut nl = acadrust::Line::from_coords(0.0, 0.0, 0.0, 10.0, 10.0, 0.0);
        nl.common.handle = AHandle::new(h1);
        doc.add_entity(acadrust::EntityType::Line(nl)).unwrap();
        let h2 = d.new_handle().0;
        push_drawing(&mut d, h2, "A", EntityKind::Line(doc::Line { a: Vec3::new(50.0, 20.0, 0.0), b: Vec3::new(60.0, 30.0, 0.0) }));
        let mut nl = acadrust::Line::from_coords(50.0, 20.0, 0.0, 60.0, 30.0, 0.0);
        nl.common.handle = AHandle::new(h2);
        doc.add_entity(acadrust::EntityType::Line(nl)).unwrap();
        let h3 = d.new_handle().0;
        push_drawing(&mut d, h3, "A", EntityKind::Line(doc::Line { a: Vec3::new(200.0, 40.0, 0.0), b: Vec3::new(220.0, 45.0, 0.0) }));
        let mut nl = acadrust::Line::from_coords(200.0, 40.0, 0.0, 220.0, 45.0, 0.0);
        nl.common.handle = AHandle::new(h3);
        doc.add_entity(acadrust::EntityType::Line(nl)).unwrap();

        // 水平间距: three widths 10,10,20; span 220 → gap = (220-40)/2 = 90 → h2 moves to x=100.
        let moves = plan_align(&d, &[h1, h2, h3], AlignMode::DistributeH).unwrap();
        let (c, n) = apply_moves(&mut d, Some(&mut doc), &moves);
        assert_eq!((c, n), (1, 1), "only the middle line moves");
        let x_of = |d: &Drawing, h: u64| match &d.space(&Space::Model).unwrap().get(Handle(h)).unwrap().kind {
            EntityKind::Line(l) => l.a.x,
            _ => unreachable!(),
        };
        assert!((x_of(&d, h1) - 0.0).abs() < 1e-9);
        assert!((x_of(&d, h2) - 100.0).abs() < 1e-9);
        assert!((x_of(&d, h3) - 200.0).abs() < 1e-9);

        // 水平齐左 → every min.x becomes 0 (h2 & h3 move), native follows by handle.
        let moves = plan_align(&d, &[h1, h2, h3], AlignMode::Left).unwrap();
        let (c, n) = apply_moves(&mut d, Some(&mut doc), &moves);
        assert_eq!((c, n), (2, 2));
        for h in [h1, h2, h3] {
            assert!(x_of(&d, h).abs() < 1e-9, "canvas x for {h}");
        }
        let mut native_x = None;
        for e in doc.entities_mut() {
            if let acadrust::EntityType::Line(l) = e {
                if l.common.handle.value() == h3 {
                    native_x = Some(l.start.x);
                }
            }
        }
        assert_eq!(native_x, Some(0.0));
    }

    #[test]
    fn fillet_two_lines_trims_both_and_emits_tangent_arc() {
        let mut d = palpa_cad::new_drawing();
        let mut doc = acadrust::CadDocument::default();
        // two perpendicular lines meeting at (0, 0): one along +x, one along +y
        let h1 = d.new_handle().0;
        push_drawing(&mut d, h1, "ROAD", EntityKind::Line(doc::Line { a: Vec3::new(-1000.0, 0.0, 0.0), b: Vec3::new(5000.0, 0.0, 0.0) }));
        let mut nl = acadrust::Line::from_coords(-1000.0, 0.0, 0.0, 5000.0, 0.0, 0.0);
        nl.common.handle = AHandle::new(h1);
        doc.add_entity(acadrust::EntityType::Line(nl)).unwrap();
        let h2 = d.new_handle().0;
        push_drawing(&mut d, h2, "ROAD", EntityKind::Line(doc::Line { a: Vec3::new(0.0, -1000.0, 0.0), b: Vec3::new(0.0, 5000.0, 0.0) }));
        let mut nl = acadrust::Line::from_coords(0.0, -1000.0, 0.0, 0.0, 5000.0, 0.0);
        nl.common.handle = AHandle::new(h2);
        doc.add_entity(acadrust::EntityType::Line(nl)).unwrap();
        let msg = fillet_two_lines(&mut d, Some(&mut doc), &[h1, h2], 1000.0).unwrap();
        assert!(msg.contains("道路圆角"));
        // right angle, r=1000 → tangent points at (1000,0) & (0,1000); centre (1000,1000) is wrong side? centre = P + bis* r/sin45 = (1000.. wait bis*1414*0.707? compute: r/sin(45°)=1414; bis=(0.707,0.707) → (1000,1000). yes.
        let e = d.space(&Space::Model).unwrap().get(Handle(h1)).unwrap();
        if let EntityKind::Line(l) = &e.kind {
            assert!((l.a.x - 1000.0).abs() < 1e-6 || (l.b.x - 1000.0).abs() < 1e-6, "line1 trimmed at tangent x=1000: {:?}", l);
        }
        // native line h1 followed
        let mut ok = false;
        for e in doc.entities_mut() {
            if let acadrust::EntityType::Line(l) = e {
                if l.common.handle.value() == h1 {
                    ok = (l.start.x - 1000.0).abs() < 1e-6 || (l.end.x - 1000.0).abs() < 1e-6;
                }
            }
        }
        assert!(ok, "native line h1 not trimmed");
        // arc segments exist on ROAD layer
        let segs = d.space(&Space::Model).unwrap().iter().filter(|e| matches!(e.kind, EntityKind::Line(_))).count();
        assert!(segs >= 2 + 4, "two lines + arc segments, got {segs}");
        // too-large radius is refused, geometry untouched
        let bad = fillet_two_lines(&mut d, None, &[h1, h2], 999999.0);
        assert!(bad.is_err());
    }

    #[test]
    fn text_base_tlinebk_and_column_align_helpers() {
        let mut d = palpa_cad::new_drawing();
        let h = text(&mut d, "T", 100.0, 100.0, 300.0, "BASE", 0.0);
        let n = normalize_text_base(&mut d, None, &[h]).unwrap();
        assert_eq!(n, 1);
        let it = &collect_texts(&d, Some(&[h]))[0];
        assert!((it.insert.0 - it.bounds.min.x).abs() < 1e-6);
        assert!((it.insert.1 - it.bounds.min.y).abs() < 1e-6);

        // two crossing lines: + and × → each split into 2 (1 new segment each)
        let a = line(&mut d, "L", (0.0, 0.0), (100.0, 100.0));
        let b = line(&mut d, "L", (0.0, 100.0), (100.0, 0.0));
        let (split, added) = split_lines_at_intersections(&mut d, None, &[a, b]).unwrap();
        assert_eq!((split, added), (2, 2));
        assert_eq!(d.space(&Space::Model).unwrap().len(), 5, "1 text + 2 lines → 1 text + 4 sub-segments");

        // column 400×400 centred at (1000, 500) right of a horizontal wall along y=0
        // (wall starts at x=0 → axis y=0), faces +120/-120 → nearest edge (y=300) moves to y=120.
        let pts = [(800.0, 300.0), (1200.0, 300.0), (1200.0, 700.0), (800.0, 700.0)];
        let (dx, dy) = column_align_delta(&pts, (1000.0, 500.0), (0.0, 0.0), (4000.0, 0.0), [120.0, 120.0]).unwrap();
        assert!(dx.abs() < 1e-6, "no x move: {dx}");
        assert!((dy + 180.0).abs() < 1e-6, "moves down 180 to touch y=120: {dy}");
    }

    #[test]
    fn text_ops_mutate_canvas_and_native_text_together() {
        let mut d = palpa_cad::new_drawing();
        let mut doc = acadrust::CadDocument::default();
        let h = d.new_handle().0;
        push_drawing(&mut d, h, "TXT", EntityKind::Text(doc::Text {
            insert: Vec3::new(0.0, 0.0, 0.0),
            align_pt: None,
            height: 300.0,
            value: "大厦門窗".into(),
            rotation: 3.0_f64.to_radians(),
            width_factor: 1.0,
            oblique: 0.0,
            style: "Standard".into(),
            halign: Default::default(),
            valign: Default::default(),
        }));
        writeback::ensure_layer(&mut doc, "TXT", None);
        let lh = native_layer_handle(&doc, "TXT");
        let mut nt = acadrust::Text::new();
        nt.common.handle = AHandle::new(h);
        nt.common.layer = "TXT".into();
        nt.common.layer_handle = lh;
        nt.value = "大厦門窗".into();
        nt.insertion_point = acadrust::Vector3::new(0.0, 0.0, 0.0);
        nt.height = 300.0;
        nt.rotation = 3.0_f64.to_radians();
        doc.add_entity(acadrust::EntityType::Text(nt)).unwrap();

        let (changed, notes) = snap_text_rotations(&mut d, Some(&mut doc), &[h], 5.0);
        assert_eq!(changed, 1, "{notes:?}");
        let it = &collect_texts(&d, Some(&[h]))[0];
        assert!(it.rotation.abs() < 1e-9);

        let n = set_text_heights(&mut d, Some(&mut doc), &[h], 420.0).unwrap();
        assert_eq!(n, 1);
        assert_eq!(collect_texts(&d, Some(&[h]))[0].height, 420.0);

        let (t, c) = traditional_to_simplified(&mut d, Some(&mut doc), &[h]).unwrap();
        assert_eq!((t, c), (1, 1)); // only 門→门
        assert_eq!(collect_texts(&d, Some(&[h]))[0].value, "大厦门窗");

        // native text followed both edits
        let mut native_value = String::new();
        let mut native_h = 0.0;
        for e in doc.entities_mut() {
            if let acadrust::EntityType::Text(t) = e {
                if t.common.handle.value() == h {
                    native_value = t.value.clone();
                    native_h = t.height;
                }
            }
        }
        assert_eq!(native_value, "大厦门窗");
        assert_eq!(native_h, 420.0);
    }

    #[test]
    fn frames_swap_merge_split_and_lineweight() {
        let mut d = palpa_cad::new_drawing();
        let h1 = text(&mut d, "T", 0.0, 0.0, 300.0, "ABC", 0.0);
        let h2 = text(&mut d, "T", 2000.0, 0.0, 300.0, "XYZ", 0.0);

        let msg = swap_two_texts(&mut d, None, &[h1, h2]).unwrap();
        assert!(msg.contains("ABC") && msg.contains("XYZ"));
        let items = collect_texts(&d, Some(&[h1, h2]));
        assert_eq!(items[0].value, "XYZ");
        assert_eq!(items[1].value, "ABC");

        let (frames, lines) = add_text_frames(&mut d, None, &[h1], 0.2).unwrap();
        assert_eq!((frames, lines), (1, 4));

        // split "XYZ" (3 chars) → "X" + "YZ"
        let (split, added) = split_texts_mid(&mut d, None, &[h1]).unwrap();
        assert_eq!((split, added), (1, 1));
        let texts = collect_texts(&d, None);
        assert!(texts.iter().any(|t| t.value == "X"));
        assert!(texts.iter().any(|t| t.value == "YZ"));

        // merge the two texts back into one MTEXT
        let all: Vec<u64> = collect_texts(&d, None).iter().map(|t| t.handle).collect();
        let (merged, new_h) = merge_texts(&mut d, None, &all).unwrap();
        assert_eq!(merged, all.len());
        let after = collect_texts(&d, None);
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].handle, new_h);
        assert!(after[0].value.contains("\\P"));

        // lineweight set + clear on a line
        let lh = line(&mut d, "G", (0.0, 0.0), (100.0, 0.0));
        assert_eq!(set_lineweight(&mut d, None, &[lh], 50).unwrap(), 1);
        let lw = match &d.space(&Space::Model).unwrap().get(Handle(lh)).unwrap().kind {
            EntityKind::Line(_) => d.space(&Space::Model).unwrap().get(Handle(lh)).unwrap().common.lineweight,
            _ => unreachable!(),
        };
        assert_eq!(lw, doc::Lineweight::Mm100(50));
        assert_eq!(clear_lineweight(&mut d, None, &[lh]).unwrap(), 1);
        assert_eq!(
            d.space(&Space::Model).unwrap().get(Handle(lh)).unwrap().common.lineweight,
            doc::Lineweight::ByLayer
        );
    }

    #[test]
    fn convert_text_kind_keeps_handle_sync_and_connect_lines_trims() {
        let mut d = palpa_cad::new_drawing();
        let mut doc = acadrust::CadDocument::default();
        let h1 = line(&mut d, "HR", (0.0, 0.0), (100.0, 0.0));
        let h2 = line(&mut d, "HR", (90.0, 50.0), (110.0, 20.0));
        // native copies with same handles
        writeback::ensure_layer(&mut doc, "HR", None);
        let lh_layer = native_layer_handle(&doc, "HR");
        for (h, a, b) in [(h1, (0.0, 0.0), (100.0, 0.0)), (h2, (90.0, 50.0), (110.0, 20.0))] {
            let mut l = acadrust::Line::from_coords(a.0, a.1, 0.0, b.0, b.1, 0.0);
            l.common.handle = AHandle::new(h);
            l.common.layer = "HR".into();
            l.common.layer_handle = lh_layer;
            doc.add_entity(acadrust::EntityType::Line(l)).unwrap();
        }
        let msg = connect_two_lines(&mut d, Some(&mut doc), &[h1, h2], 6000.0).unwrap();
        assert!(msg.contains("扶手接头"));
        // line 2 now ends on line 1's axis (y == 0)
        let e = d.space(&Space::Model).unwrap().get(Handle(h2)).unwrap();
        if let EntityKind::Line(l) = &e.kind {
            assert!((l.b.y - 0.0).abs() < 1e-9 || (l.a.y - 0.0).abs() < 1e-9);
        }
        // native h2 followed: one endpoint y == 0
        let mut ok = false;
        for e in doc.entities_mut() {
            if let acadrust::EntityType::Line(l) = e {
                if l.common.handle.value() == h2 && (l.start.y.abs() < 1e-9 || l.end.y.abs() < 1e-9) {
                    ok = true;
                }
            }
        }
        assert!(ok, "native line h2 not trimmed to intersection");

        // TEXT → MTEXT conversion creates the same fresh handle in both docs
        let t = text(&mut d, "T", 0.0, 0.0, 300.0, "HELLO", 0.0);
        let mut nt = acadrust::Text::new();
        nt.common.handle = AHandle::new(t);
        nt.value = "HELLO".into();
        nt.height = 300.0;
        doc.add_entity(acadrust::EntityType::Text(nt)).unwrap();
        let (to_m, to_t) = convert_text_kinds(&mut d, Some(&mut doc), &[t]).unwrap();
        assert_eq!((to_m, to_t), (1, 0));
        let texts = collect_texts(&d, None);
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0].kind, TextKind::MText);
        let new_h = texts[0].handle;
        assert_ne!(new_h, t);
        let has_native = doc.entities_mut().any(|e| matches!(e, acadrust::EntityType::MText(m) if m.common.handle.value() == new_h));
        assert!(has_native, "native MTEXT with the same handle missing");
    }
}
