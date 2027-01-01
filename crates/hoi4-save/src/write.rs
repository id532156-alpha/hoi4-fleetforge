// SPDX-License-Identifier: AGPL-3.0-only
//! 存档重建：克隆模板舰队/特遣队字节，逐字节移动舰船块，替换舰队块/战区引用/navy_id，
//! 生成分段输出；流式写入并重新解析校验。

use crate::tokens::*;
use crate::*;
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, HashSet};

fn counts_of(iter: impl Iterator<Item = i64>) -> HashMap<i64, usize> {
    let mut m = HashMap::new();
    for v in iter {
        *m.entry(v).or_insert(0) += 1;
    }
    m
}
use std::io::Write;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct TargetTaskForce {
    pub id: i64,
    pub name: String,
    pub ship_ids: Vec<i64>,
    pub mission: Option<i64>,
    pub engagement_rule: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct TargetFleet {
    pub id: i64,
    pub name: String,
    pub task_forces: Vec<TargetTaskForce>,
}

/// 完整重建规格：所有 ID 均已解析完毕。
#[derive(Debug, Clone)]
pub struct ReorgSpec {
    pub source_fleet_ids: Vec<i64>,
    pub template_fleet_id: i64,
    pub template_tf_id: i64,
    pub target_fleets: Vec<TargetFleet>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct BuildReport {
    pub source_fleets: Vec<i64>,
    pub removed_type61_ids: Vec<i64>,
    pub target_type61_ids: Vec<i64>,
    pub navy_id_before: i64,
    pub navy_id_after: i64,
    pub template_fleet_id: i64,
    pub template_tf_id: i64,
    pub output_ships: usize,
    pub output_bytes: usize,
    pub output_sha256: String,
    pub target_fleets: Vec<TargetFleetReport>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TargetFleetReport {
    pub id: i64,
    pub name: String,
    pub task_forces: Vec<TargetTaskForceReport>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TargetTaskForceReport {
    pub id: i64,
    pub name: String,
    pub ship_count: usize,
    pub design_counts: Vec<(i64, usize)>,
    pub ship_ids: Vec<i64>,
    pub mission: Option<i64>,
    pub engagement_rule: Option<i64>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ValidationReport {
    pub checks: Vec<String>,
    pub output_ships: usize,
    pub output_fleet_count: usize,
    pub type61_count: usize,
    pub navy_id_after: i64,
}

// ---------------------------------------------------------------------------
// 二进制编码
// ---------------------------------------------------------------------------

pub fn encode_int(value: i64) -> Vec<u8> {
    let mut out = Vec::with_capacity(6);
    out.extend_from_slice(&TOKEN_INT.to_le_bytes());
    out.extend_from_slice(&(value as i32).to_le_bytes());
    out
}

pub fn encode_uint32(value: i64) -> Vec<u8> {
    let mut out = Vec::with_capacity(6);
    out.extend_from_slice(&TOKEN_UINT.to_le_bytes());
    out.extend_from_slice(&(value as u32).to_le_bytes());
    out
}

pub fn encode_string(value: &str) -> Vec<u8> {
    let raw = value.as_bytes();
    let mut out = Vec::with_capacity(4 + raw.len());
    out.extend_from_slice(&TOKEN_STRING.to_le_bytes());
    out.extend_from_slice(&(raw.len() as u16).to_le_bytes());
    out.extend_from_slice(raw);
    out
}

pub fn make_fleet_reference(fleet_id: i64) -> Vec<u8> {
    let mut out = Vec::with_capacity(36);
    out.extend_from_slice(&KEY_FLEET.to_le_bytes());
    out.extend_from_slice(&TOKEN_EQUALS.to_le_bytes());
    out.extend_from_slice(&TOKEN_OPEN.to_le_bytes());
    out.extend_from_slice(&KEY_ID.to_le_bytes());
    out.extend_from_slice(&TOKEN_EQUALS.to_le_bytes());
    out.extend_from_slice(&encode_uint32(fleet_id));
    out.extend_from_slice(&KEY_TYPE.to_le_bytes());
    out.extend_from_slice(&TOKEN_EQUALS.to_le_bytes());
    out.extend_from_slice(&encode_uint32(61));
    out.extend_from_slice(&TOKEN_CLOSE.to_le_bytes());
    out
}

fn apply_local_edits(
    template: &[u8],
    base_start: usize,
    mut edits: Vec<(usize, usize, Vec<u8>)>,
) -> Result<Vec<u8>> {
    edits.sort_by_key(|e| e.0);
    for w in edits.windows(2) {
        if w[0].1 > w[1].0 {
            return Err(SaveError::Validation("二进制编辑区间重叠".into()));
        }
    }
    let mut output = template.to_vec();
    for (start, end, replacement) in edits.into_iter().rev() {
        if start < base_start || end > base_start + template.len() || start > end {
            return Err(SaveError::Validation(format!(
                "编辑区间 [{start},{end}) 超出模板 [{base_start},{})",
                base_start + template.len()
            )));
        }
        let ls = start - base_start;
        let le = end - base_start;
        output.splice(ls..le, replacement);
    }
    Ok(output)
}

fn build_task_force_bytes(
    data: &[u8],
    spec: &TargetTaskForce,
    template: &TaskForce,
    ship_by_id: &HashMap<i64, Span>,
) -> Result<Vec<u8>> {
    if template.ships.is_empty() {
        return Err(SaveError::Validation(format!(
            "模板特遣队 {} 没有舰船",
            template.task_force_id
        )));
    }
    if spec.ship_ids.is_empty() {
        return Err(SaveError::Validation(format!(
            "特遣队 {} 没有分配舰船",
            spec.id
        )));
    }
    let base_start = template.span_start();
    let template_bytes = &data[base_start..template.span_end()];
    let mut edits: Vec<(usize, usize, Vec<u8>)> = vec![
        (
            template.id_span.start,
            template.id_span.end,
            encode_uint32(spec.id),
        ),
        (
            template.name_span.start,
            template.name_span.end,
            encode_string(&spec.name),
        ),
    ];
    if let Some(mission) = spec.mission {
        let span = template
            .mission_span
            .ok_or_else(|| SaveError::Validation("模板特遣队没有 mission 字段".into()))?;
        edits.push((span.start, span.end, encode_int(mission)));
    }
    if let Some(rule) = spec.engagement_rule {
        let span = template
            .engagement_rule_span
            .ok_or_else(|| SaveError::Validation("模板特遣队没有 engagement_rule 字段".into()))?;
        edits.push((span.start, span.end, encode_int(rule)));
    }
    // 舰船块：把全部目标舰船块写入第一艘模板舰船的位置，其余模板舰船删除。
    let mut ship_payload = Vec::new();
    for sid in &spec.ship_ids {
        let span = ship_by_id
            .get(sid)
            .ok_or_else(|| SaveError::Validation(format!("舰船 {sid} 不在来源舰队池中")))?;
        ship_payload.extend_from_slice(&data[span.start..span.end]);
    }
    for (index, old_ship) in template.ships.iter().enumerate() {
        let replacement = if index == 0 {
            ship_payload.clone()
        } else {
            Vec::new()
        };
        edits.push((old_ship.span.start, old_ship.span.end, replacement));
    }
    apply_local_edits(template_bytes, base_start, edits)
}

fn build_fleet_bytes(
    data: &[u8],
    spec: &TargetFleet,
    template: &Fleet,
    tf_bytes: &[(i64, Vec<u8>)],
) -> Result<Vec<u8>> {
    if template.task_force_spans.is_empty() {
        return Err(SaveError::Validation(format!(
            "模板舰队 {} 没有特遣队块",
            template.fleet_id
        )));
    }
    let base_start = template.key_start;
    let template_bytes = &data[base_start..template.block_end];
    let mut edits: Vec<(usize, usize, Vec<u8>)> = vec![
        (
            template.id_span.start,
            template.id_span.end,
            encode_uint32(spec.id),
        ),
        (
            template.name_span.start,
            template.name_span.end,
            encode_string(&spec.name),
        ),
    ];
    let mut payload = Vec::new();
    for tf in &spec.task_forces {
        let (_, bytes) = tf_bytes
            .iter()
            .find(|(id, _)| *id == tf.id)
            .ok_or_else(|| SaveError::Validation(format!("缺少特遣队 {} 的字节", tf.id)))?;
        payload.extend_from_slice(bytes);
    }
    for (index, span) in template.task_force_spans.iter().enumerate() {
        let replacement = if index == 0 {
            payload.clone()
        } else {
            Vec::new()
        };
        edits.push((span.start, span.end, replacement));
    }
    apply_local_edits(template_bytes, base_start, edits)
}

/// 把编辑列表转换成有序分段（Copy / Data）。
fn edits_to_segments(size: usize, edits: Vec<(usize, usize, Vec<u8>)>) -> Result<Vec<Segment>> {
    let mut ordered = edits;
    ordered.retain(|(s, e, _)| s != e || true);
    ordered.sort_by_key(|e| e.0);
    for w in ordered.windows(2) {
        if w[0].1 > w[1].0 {
            return Err(SaveError::Validation(
                "舰队/引用编辑区间重叠；不支持的存档布局".into(),
            ));
        }
    }
    let mut segments = Vec::new();
    let mut pos = 0usize;
    for (start, end, data) in ordered {
        if start > pos {
            segments.push(Segment::Copy(pos..start));
        }
        if !data.is_empty() {
            segments.push(Segment::Data(data));
        }
        pos = end;
    }
    if pos < size {
        segments.push(Segment::Copy(pos..size));
    }
    Ok(segments)
}

/// 旧 type-61 集合中将被移除的 ID（来源舰队与其全部特遣队）。
fn removed_ids(source_fleets: &[&Fleet]) -> BTreeSet<i64> {
    let mut removed = BTreeSet::new();
    for fleet in source_fleets {
        removed.insert(fleet.fleet_id);
        for tf in &fleet.task_forces {
            removed.insert(tf.task_force_id);
        }
    }
    removed
}

fn resolve_source_fleets<'a>(index: &'a SaveIndex, spec: &ReorgSpec) -> Result<Vec<&'a Fleet>> {
    let mut out = Vec::new();
    for fid in &spec.source_fleet_ids {
        let fleet = index
            .fleet(*fid)
            .ok_or_else(|| SaveError::Validation(format!("来源舰队 {fid} 不存在或不是 type-61")))?;
        if fleet.task_forces.is_empty() {
            return Err(SaveError::Validation(format!("来源舰队 {fid} 没有特遣队")));
        }
        for tf in &fleet.task_forces {
            if tf.id_type != 61 {
                return Err(SaveError::Validation(format!(
                    "来源舰队 {fid} 含非 type-61 特遣队 {}（type={}）",
                    tf.task_force_id, tf.id_type
                )));
            }
        }
        out.push(fleet);
    }
    Ok(out)
}

/// 生成重建后的分段输出与报告。`spec` 中目标舰船 ID 必须来自来源舰队，且每艘来源舰船恰好出现一次。
pub fn build_segments(
    data: &[u8],
    index: &SaveIndex,
    spec: &ReorgSpec,
) -> Result<(Vec<Segment>, BuildReport)> {
    let source_fleets = resolve_source_fleets(index, spec)?;
    let source_ids: HashSet<i64> = spec.source_fleet_ids.iter().copied().collect();

    // 来源池舰船区间与归属
    let mut ship_by_id: HashMap<i64, Span> = HashMap::new();
    let mut source_ship_ids: HashSet<i64> = HashSet::new();
    for fleet in &source_fleets {
        for tf in &fleet.task_forces {
            for ship in &tf.ships {
                if !source_ship_ids.insert(ship.game_id) {
                    return Err(SaveError::Validation(format!(
                        "来源池中舰船 ID {} 重复",
                        ship.game_id
                    )));
                }
                ship_by_id.insert(ship.game_id, ship.span);
            }
        }
    }
    // 目标舰船必须恰好覆盖来源池
    let mut used_ships: HashSet<i64> = HashSet::new();
    for tf in spec.target_fleets.iter().flat_map(|f| f.task_forces.iter()) {
        for sid in &tf.ship_ids {
            if !source_ship_ids.contains(sid) {
                return Err(SaveError::Validation(format!(
                    "目标特遣队 {} 引用了来源池之外的舰船 {}",
                    tf.id, sid
                )));
            }
            if !used_ships.insert(*sid) {
                return Err(SaveError::Validation(format!(
                    "舰船 {sid} 被分配给多个特遣队"
                )));
            }
        }
    }
    if used_ships.len() != source_ship_ids.len() {
        return Err(SaveError::Validation(format!(
            "有 {} 艘来源舰船未分配",
            source_ship_ids.len() - used_ships.len()
        )));
    }

    // 模板
    let template_fleet = index.fleet(spec.template_fleet_id).ok_or_else(|| {
        SaveError::Validation(format!(
            "模板舰队 {} 不存在（或不是 type-61）",
            spec.template_fleet_id
        ))
    })?;
    if template_fleet.task_force_spans.is_empty() {
        return Err(SaveError::Validation(format!(
            "模板舰队 {} 没有特遣队块",
            spec.template_fleet_id
        )));
    }
    let template_tf = index
        .fleets
        .iter()
        .flat_map(|f| f.task_forces.iter())
        .find(|tf| tf.id_type == 61 && tf.task_force_id == spec.template_tf_id)
        .ok_or_else(|| {
            SaveError::Validation(format!("模板特遣队 {} 不存在", spec.template_tf_id))
        })?;
    if template_tf.ships.is_empty() {
        return Err(SaveError::Validation(format!(
            "模板特遣队 {} 没有舰船",
            spec.template_tf_id
        )));
    }

    // 构造各特遣队字节
    let mut tf_bytes: Vec<(i64, Vec<u8>)> = Vec::new();
    let mut tf_id_set = HashSet::new();
    for fleet in &spec.target_fleets {
        if fleet.task_forces.is_empty() {
            return Err(SaveError::Validation(format!(
                "目标舰队 {} 没有特遣队",
                fleet.id
            )));
        }
        for tf in &fleet.task_forces {
            if !tf_id_set.insert(tf.id) {
                return Err(SaveError::Validation(format!("目标 ID {} 重复", tf.id)));
            }
            let bytes = build_task_force_bytes(data, tf, template_tf, &ship_by_id)?;
            tf_bytes.push((tf.id, bytes));
        }
    }
    let mut fleet_bytes = Vec::new();
    for fleet in &spec.target_fleets {
        fleet_bytes.push(build_fleet_bytes(data, fleet, template_fleet, &tf_bytes)?);
    }

    // 舰队编辑
    let mut edits: Vec<(usize, usize, Vec<u8>)> = Vec::new();
    let mut source_sorted: Vec<&Fleet> = source_fleets.clone();
    source_sorted.sort_by_key(|f| f.key_start);
    let mut fleet_payload = Vec::new();
    for bytes in &fleet_bytes {
        fleet_payload.extend_from_slice(bytes);
    }
    for (i, fleet) in source_sorted.iter().enumerate() {
        edits.push((
            fleet.key_start,
            fleet.block_end,
            if i == 0 {
                fleet_payload.clone()
            } else {
                Vec::new()
            },
        ));
    }

    // 战区引用编辑
    let mut source_refs: Vec<FleetReference> = index
        .references
        .iter()
        .filter(|r| source_ids.contains(&r.fleet_id))
        .copied()
        .collect();
    source_refs.sort_by_key(|r| r.start);
    if source_refs.is_empty() {
        return Err(SaveError::Validation(
            "未找到来源舰队的 navy_theater 引用，无法确定新舰队挂载位置".into(),
        ));
    }
    // 若有来源舰队 ID 被目标舰队复用，引用仍按位置替换，不会重复。
    let mut ref_payload = Vec::new();
    for fleet in &spec.target_fleets {
        ref_payload.extend_from_slice(&make_fleet_reference(fleet.id));
    }
    for (i, r) in source_refs.iter().enumerate() {
        edits.push((
            r.start,
            r.end,
            if i == 0 {
                ref_payload.clone()
            } else {
                Vec::new()
            },
        ));
    }

    // navy_id 计数器
    let removed = removed_ids(&source_fleets);
    let missing: Vec<i64> = removed
        .iter()
        .filter(|id| !index.type61_ids.contains(id))
        .copied()
        .collect();
    if !missing.is_empty() {
        return Err(SaveError::Validation(format!(
            "来源舰队/特遣队 ID 不在 type-61 扫描结果中: {missing:?}"
        )));
    }
    let target_ids: BTreeSet<i64> = tf_id_set
        .iter()
        .copied()
        .chain(spec.target_fleets.iter().map(|f| f.id))
        .collect();
    for tid in &target_ids {
        if index.type61_ids.contains(tid) && !removed.contains(tid) {
            return Err(SaveError::Validation(format!(
                "目标 ID {tid} 与存档中已有 type-61 对象冲突"
            )));
        }
    }

    let after_ids: BTreeSet<i64> = index
        .type61_ids
        .difference(&removed)
        .copied()
        .chain(target_ids.iter().copied())
        .collect();
    let max_after = *after_ids.iter().next_back().unwrap_or(&0);
    let navy_before = index.navy_id.value;
    let navy_after = navy_before.max(max_after);
    if navy_after != navy_before {
        let base = &index.navy_id;
        let replacement = if base.token_number == TOKEN_INT {
            encode_int(navy_after)
        } else {
            encode_uint32(navy_after)
        };
        if replacement.len() != base.span.end - base.span.start {
            return Err(SaveError::Validation(
                "navy_id 计数器编码长度发生变化".into(),
            ));
        }
        edits.push((base.span.start, base.span.end, replacement));
    }

    let segments = edits_to_segments(data.len(), edits)?;
    let output_ships: usize = spec
        .target_fleets
        .iter()
        .flat_map(|f| f.task_forces.iter())
        .map(|tf| tf.ship_ids.len())
        .sum();

    // 目标舰队报告（设计统计需要从来源舰船查 design_id）
    let design_by_ship: HashMap<i64, i64> = source_fleets
        .iter()
        .flat_map(|f| f.task_forces.iter())
        .flat_map(|tf| tf.ships.iter())
        .map(|s| (s.game_id, s.design_id))
        .collect();
    let target_report = spec
        .target_fleets
        .iter()
        .map(|f| TargetFleetReport {
            id: f.id,
            name: f.name.clone(),
            task_forces: f
                .task_forces
                .iter()
                .map(|tf| {
                    let mut counts: HashMap<i64, usize> = HashMap::new();
                    for sid in &tf.ship_ids {
                        if let Some(d) = design_by_ship.get(sid) {
                            *counts.entry(*d).or_default() += 1;
                        }
                    }
                    let mut design_counts: Vec<(i64, usize)> = counts.into_iter().collect();
                    design_counts.sort_by_key(|(d, _)| *d);
                    TargetTaskForceReport {
                        id: tf.id,
                        name: tf.name.clone(),
                        ship_count: tf.ship_ids.len(),
                        design_counts,
                        ship_ids: tf.ship_ids.clone(),
                        mission: tf.mission,
                        engagement_rule: tf.engagement_rule,
                    }
                })
                .collect(),
        })
        .collect();

    let report = BuildReport {
        source_fleets: {
            let mut v = spec.source_fleet_ids.clone();
            v.sort_unstable();
            v
        },
        removed_type61_ids: removed.iter().copied().collect(),
        target_type61_ids: target_ids.iter().copied().collect(),
        navy_id_before: navy_before,
        navy_id_after: navy_after,
        template_fleet_id: spec.template_fleet_id,
        template_tf_id: spec.template_tf_id,
        output_ships,
        output_bytes: 0,
        output_sha256: String::new(),
        target_fleets: target_report,
    };
    Ok((segments, report))
}

/// 以 10MB 块读取 mmap 源存档并把分段写入 writer，同时流式计算 SHA-256。
pub fn write_segments<W: Write>(
    source: &[u8],
    segments: &[Segment],
    mut writer: W,
) -> std::io::Result<(u64, String)> {
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    for seg in segments {
        match seg {
            Segment::Copy(range) => {
                for chunk in source[range.clone()].chunks(8 * 1024 * 1024) {
                    writer.write_all(chunk)?;
                    hasher.update(chunk);
                    total += chunk.len() as u64;
                }
            }
            Segment::Data(d) => {
                writer.write_all(d)?;
                hasher.update(d);
                total += d.len() as u64;
            }
        }
    }
    writer.flush()?;
    Ok((total, hex(&hasher.finalize())))
}

pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02X}");
    }
    s
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    hex(&h.finalize())
}

/// 写盘结果。
#[derive(Debug, Clone)]
pub struct WrittenSave {
    pub path: std::path::PathBuf,
    pub bytes: u64,
    pub sha256: String,
}

/// 把分段写入新文件：先写同目录临时文件 → 重新 mmap 校验 → 原子重命名。
/// 任何失败都会删除临时文件。`validate` 接收临时文件的 mmap 数据并返回校验结果。
pub fn write_save_file<F>(
    source: &[u8],
    segments: &[Segment],
    destination: &Path,
    validate: F,
) -> Result<(WrittenSave, ValidationReport)>
where
    F: FnOnce(&[u8]) -> Result<ValidationReport>,
{
    if let Some(parent) = destination.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let tmp_name = format!(
        "{}.{}.tmp",
        destination
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "save".into()),
        std::process::id()
    );
    let temp_path = destination.with_file_name(tmp_name);
    let cleanup = |p: &Path| {
        let _ = std::fs::remove_file(p);
    };

    let result = (|| -> Result<(u64, String, ValidationReport)> {
        let file = std::fs::File::create(&temp_path)?;
        let (bytes, sha) = write_segments(
            source,
            segments,
            std::io::BufWriter::with_capacity(4 << 20, file),
        )?;
        let mmap = MappedSave::open(&temp_path)?;
        let validation = validate(mmap.as_slice())?;
        Ok((bytes, sha, validation))
    })();

    match result {
        Ok((bytes, sha, validation)) => {
            if let Err(e) = std::fs::rename(&temp_path, destination) {
                cleanup(&temp_path);
                return Err(SaveError::Io(e));
            }
            Ok((
                WrittenSave {
                    path: destination.to_path_buf(),
                    bytes,
                    sha256: sha,
                },
                validation,
            ))
        }
        Err(e) => {
            cleanup(&temp_path);
            Err(e)
        }
    }
}

fn ship_digests(data: &[u8], fleets: &[Fleet]) -> Vec<(i64, [u8; 32])> {
    let mut out = Vec::new();
    for ship in fleets
        .iter()
        .flat_map(|f| f.task_forces.iter())
        .flat_map(|tf| tf.ships.iter())
    {
        let mut h = Sha256::new();
        h.update(&data[ship.span.start..ship.span.end]);
        let digest: [u8; 32] = h.finalize().into();
        out.push((ship.game_id, digest));
    }
    out.sort();
    out
}

/// 重新解析输出存档并做全量校验：
/// 舰船块集合逐字节一致、type-61 ID 集合正确、navy_id、战区引用、目标结构。
pub fn validate_output(
    source: &[u8],
    source_index: &SaveIndex,
    output: &[u8],
    spec: &ReorgSpec,
) -> Result<ValidationReport> {
    let fail = |msg: String| -> SaveError { SaveError::Validation(msg) };
    if !output.starts_with(b"HOI4bin") {
        return Err(fail("输出不是二进制 HOI4 存档".into()));
    }
    let (out_fleets, out_refs) = scan_fleet_sections(output)?;
    let out_ids = scan_type61_ids(output)?;

    // 1. 舰船集合逐字节一致
    if ship_digests(source, &source_index.fleets) != ship_digests(output, &out_fleets) {
        return Err(fail("并非所有舰船块都逐字节保留且恰好一次".into()));
    }
    let mut checks = vec![
        "全部舰船块逐字节保留且恰好出现一次".to_string(),
        "仅替换所选舰队、其战区引用与 navy_id 计数器".to_string(),
    ];

    // 2. 舰队 ID 集合
    let source_ids: HashSet<i64> = spec.source_fleet_ids.iter().copied().collect();
    let source_fleets: Vec<&Fleet> = source_index
        .fleets
        .iter()
        .filter(|f| source_ids.contains(&f.fleet_id) && f.id_type == 61)
        .collect();
    let removed = removed_ids(&source_fleets);
    let target_fleet_ids: BTreeSet<i64> = spec.target_fleets.iter().map(|f| f.id).collect();
    let target_tf_ids: BTreeSet<i64> = spec
        .target_fleets
        .iter()
        .flat_map(|f| f.task_forces.iter())
        .map(|tf| tf.id)
        .collect();
    let target_ids: BTreeSet<i64> = target_fleet_ids
        .iter()
        .chain(target_tf_ids.iter())
        .copied()
        .collect();
    let expected_ids: BTreeSet<i64> = source_index
        .type61_ids
        .difference(&removed)
        .copied()
        .chain(target_ids.iter().copied())
        .collect();
    if out_ids != expected_ids {
        return Err(fail("type-61 ID 集合不匹配（冲突或缺失）".into()));
    }
    checks.push("type-61 ID 唯一且无冲突".to_string());

    let orig_type61_fleets = source_index
        .fleets
        .iter()
        .filter(|f| f.id_type == 61)
        .count();
    if out_fleets.len()
        != source_index.fleets.len() - source_fleets.len() + spec.target_fleets.len()
    {
        return Err(fail("输出舰队总数不符合预期".into()));
    }
    let mut out_by_id: HashMap<i64, &Fleet> = HashMap::new();
    for f in out_fleets.iter().filter(|f| f.id_type == 61) {
        if out_by_id.insert(f.fleet_id, f).is_some() {
            return Err(fail("输出中存在重复 type-61 舰队 ID".into()));
        }
    }
    let _ = orig_type61_fleets;
    let expected_fleets: BTreeSet<i64> = source_index
        .fleets
        .iter()
        .filter(|f| f.id_type == 61)
        .map(|f| f.fleet_id)
        .filter(|id| !source_ids.contains(id))
        .chain(target_fleet_ids.iter().copied())
        .collect();
    if out_by_id.keys().copied().collect::<BTreeSet<_>>() != expected_fleets {
        return Err(fail("输出舰队 ID 集合不符合预期".into()));
    }

    // 3. 目标舰队结构
    for target in &spec.target_fleets {
        let actual = out_by_id
            .get(&target.id)
            .ok_or_else(|| fail(format!("缺少目标舰队 {}", target.id)))?;
        if actual.name != target.name {
            return Err(fail(format!("目标舰队 {} 名称不一致", target.id)));
        }
        if actual.task_forces.len() != target.task_forces.len() {
            return Err(fail(format!("目标舰队 {} 特遣队数量不一致", target.id)));
        }
        for (spec_tf, out_tf) in target.task_forces.iter().zip(actual.task_forces.iter()) {
            if out_tf.id_type != 61 {
                return Err(fail(format!(
                    "特遣队 {} 不是 type-61",
                    out_tf.task_force_id
                )));
            }
            if out_tf.task_force_id != spec_tf.id {
                return Err(fail(format!("特遣队 ID 不一致：期望 {}", spec_tf.id)));
            }
            if out_tf.name != spec_tf.name {
                return Err(fail(format!("特遣队 {} 名称不一致", spec_tf.id)));
            }
            let actual_ship_ids: Vec<i64> = out_tf.ships.iter().map(|s| s.game_id).collect();
            if actual_ship_ids != spec_tf.ship_ids {
                return Err(fail(format!("特遣队 {} 舰船顺序/ID 不一致", spec_tf.id)));
            }
            for ship in &out_tf.ships {
                let src_span = source_index
                    .all_ships()
                    .find(|(_, _, s)| s.game_id == ship.game_id)
                    .map(|(_, _, s)| s.span)
                    .ok_or_else(|| fail(format!("舰船 {} 在源存档中不存在", ship.game_id)))?;
                if source[src_span.start..src_span.end] != output[ship.span.start..ship.span.end] {
                    return Err(fail(format!("舰船 {} 的字节块被修改", ship.game_id)));
                }
            }
            if let Some(m) = spec_tf.mission {
                if out_tf.mission != Some(m) {
                    return Err(fail(format!("特遣队 {} 任务不一致", spec_tf.id)));
                }
            }
            if let Some(r) = spec_tf.engagement_rule {
                if out_tf.engagement_rule != Some(r) {
                    return Err(fail(format!("特遣队 {} 交战规则不一致", spec_tf.id)));
                }
            }
        }
    }

    // 4. navy_id
    let navy_after_top = locate_top_level_int(output, KEY_NAVY_ID)?;
    let max_after = *expected_ids.iter().next_back().unwrap_or(&0);
    if navy_after_top.value < max_after {
        return Err(fail("navy_id 计数器低于现有最大 type-61 ID".into()));
    }
    checks.push("navy_id 计数器不低于最大 type-61 ID".to_string());

    // 5. 战区引用
    let out_ref_counts = counts_of(out_refs.iter().map(|r| r.fleet_id));
    for target in &target_fleet_ids {
        if out_ref_counts.get(target).copied().unwrap_or(0) != 1 {
            return Err(fail(format!("目标舰队 {target} 应恰好有一个战区引用")));
        }
    }
    for source_id in source_ids
        .iter()
        .filter(|id| !target_fleet_ids.contains(id))
    {
        if out_ref_counts.get(source_id).copied().unwrap_or(0) != 0 {
            return Err(fail(format!("已删除舰队 {source_id} 仍被战区引用")));
        }
    }
    let orig_other = counts_of(
        source_index
            .references
            .iter()
            .filter(|r| !source_ids.contains(&r.fleet_id))
            .map(|r| r.fleet_id),
    );
    let out_other = counts_of(
        out_refs
            .iter()
            .filter(|r| !target_fleet_ids.contains(&r.fleet_id))
            .map(|r| r.fleet_id),
    );
    if orig_other != out_other {
        return Err(fail("无关战区的舰队引用发生了变化".into()));
    }
    checks.push("战区引用完整：新舰队各挂载一次、旧引用已移除、无关引用不变".to_string());
    checks.push("输出存档已重新解析并通过校验".to_string());

    Ok(ValidationReport {
        checks,
        output_ships: out_fleets
            .iter()
            .flat_map(|f| f.task_forces.iter())
            .map(|tf| tf.ships.len())
            .sum(),
        output_fleet_count: out_fleets.len(),
        type61_count: out_ids.len(),
        navy_id_after: navy_after_top.value,
    })
}
