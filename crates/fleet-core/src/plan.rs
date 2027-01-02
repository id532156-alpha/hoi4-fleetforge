// SPDX-License-Identifier: AGPL-3.0-only
//! ID 分配（仅复用本次被替换的同名旧舰队/特遣队 ID，新 ID 从全存档 max(type-61)+1 起）与安全写盘。

use crate::SimulationResult;
use hoi4_save::write::{
    build_segments, sha256_hex, validate_output, write_save_file, BuildReport, ReorgSpec,
    TargetFleet, TargetTaskForce, ValidationReport,
};
use hoi4_save::{Fleet, SaveIndex};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct IdAssignment {
    pub spec: ReorgSpec,
    pub reused_fleet_ids: Vec<(String, i64)>,
    pub reused_tf_ids: Vec<(String, i64)>,
    pub new_ids: Vec<i64>,
    pub navy_id_before: i64,
    pub navy_id_after_preview: i64,
}

/// 选择模板舰队/特遣队：优先来源舰队中第一支含船的 type-61 特遣队。
fn choose_templates<'a>(
    index: &'a SaveIndex,
    source_fleets: &[&'a Fleet],
) -> Result<(&'a Fleet, &'a hoi4_save::TaskForce), String> {
    for fleet in source_fleets {
        if fleet.task_force_spans.is_empty() {
            continue;
        }
        if let Some(tf) = fleet
            .task_forces
            .iter()
            .find(|tf| tf.id_type == 61 && !tf.ships.is_empty())
        {
            return Ok((fleet, tf));
        }
    }
    // 退化：任意 type-61 舰队/特遣队
    for fleet in index.fleets.iter().filter(|f| f.id_type == 61) {
        if let Some(tf) = fleet
            .task_forces
            .iter()
            .find(|tf| tf.id_type == 61 && !tf.ships.is_empty())
        {
            return Ok((fleet, tf));
        }
    }
    Err("存档中没有可作为模板的 type-61 舰队/特遣队".into())
}

/// 为模拟结果分配 type-61 ID，生成完整重建规格。
pub fn assign_ids(
    index: &SaveIndex,
    sim: &SimulationResult,
    source_fleet_ids: &[i64],
) -> Result<IdAssignment, String> {
    if !sim.is_ok() {
        return Err(format!("模拟未通过：{}", sim.errors.join("；")));
    }
    crate::validate_planned_names(&sim.fleets)?;
    if sim.fleets.is_empty() {
        return Err("没有可写入的舰队".into());
    }
    let source_set: HashSet<i64> = source_fleet_ids.iter().copied().collect();
    let source_fleets: Vec<&Fleet> = index
        .fleets
        .iter()
        .filter(|f| f.id_type == 61 && source_set.contains(&f.fleet_id))
        .collect();
    if source_fleets.len() != source_set.len() {
        return Err("来源舰队列表包含不存在或非 type-61 的舰队".into());
    }
    let (template_fleet, template_tf) = choose_templates(index, &source_fleets)?;

    let mut removed: BTreeSet<i64> = BTreeSet::new();
    for f in &source_fleets {
        removed.insert(f.fleet_id);
        for tf in &f.task_forces {
            removed.insert(tf.task_force_id);
        }
    }
    for id in &removed {
        if !index.type61_ids.contains(id) {
            return Err(format!("来源舰队/特遣队 ID {id} 不在 type-61 扫描结果中"));
        }
    }
    let occupied_after: BTreeSet<i64> = index.type61_ids.difference(&removed).copied().collect();

    // 只按名称记录“本次将被替换掉的来源舰队/特遣队”的旧 ID，供目标舰队同名时复用。
    // 绝不能复用保留对象（不在来源池中、不会被移除的 type-61 舰队/特遣队）的 ID，
    // 否则目标 ID 会与存档中仍然存在的对象冲突，导致写盘校验失败。
    let mut fleet_name_to_id: HashMap<&str, i64> = HashMap::new();
    let mut tf_name_to_id: HashMap<&str, i64> = HashMap::new();
    let mut sources: Vec<&Fleet> = source_fleets.clone();
    sources.sort_by_key(|f| f.fleet_id);
    for f in sources {
        fleet_name_to_id
            .entry(f.name.as_str())
            .or_insert(f.fleet_id);
        for tf in &f.task_forces {
            if tf.id_type == 61 {
                tf_name_to_id
                    .entry(tf.name.as_str())
                    .or_insert(tf.task_force_id);
            }
        }
    }

    let next_start = index
        .type61_ids
        .iter()
        .next_back()
        .copied()
        .unwrap_or(0)
        .max(0)
        + 1;
    let mut next_id = next_start.max(1);
    let mut allocated: HashSet<i64> = HashSet::new();
    let mut new_ids: Vec<i64> = Vec::new();
    let mut reused_fleet_ids = Vec::new();
    let mut reused_tf_ids = Vec::new();

    let mut alloc = |preferred: Option<i64>, name: &str, is_fleet: bool| -> Result<i64, String> {
        if let Some(id) = preferred {
            // preferred 只能来自本次被移除的来源舰队/特遣队；复用它不会与保留对象冲突。
            if removed.contains(&id) && !allocated.contains(&id) {
                allocated.insert(id);
                if is_fleet {
                    reused_fleet_ids.push((name.to_string(), id));
                } else {
                    reused_tf_ids.push((name.to_string(), id));
                }
                return Ok(id);
            }
        }
        while occupied_after.contains(&next_id) || allocated.contains(&next_id) {
            if next_id == i64::MAX {
                return Err("type-61 ID 空间耗尽".into());
            }
            next_id += 1;
        }
        let id = next_id;
        allocated.insert(id);
        new_ids.push(id);
        next_id += 1;
        Ok(id)
    };

    let mut target_fleets = Vec::new();
    for pf in &sim.fleets {
        let preferred = fleet_name_to_id.get(pf.name.as_str()).copied();
        let fleet_id = alloc(preferred, &pf.name, true)?;
        let mut tfs = Vec::new();
        for tf in &pf.tfs {
            let preferred_tf = tf_name_to_id.get(tf.name.as_str()).copied();
            let tf_id = alloc(preferred_tf, &tf.name, false)?;
            tfs.push(TargetTaskForce {
                id: tf_id,
                name: tf.name.clone(),
                ship_ids: tf.ships.iter().map(|s| s.game_id).collect(),
                mission: Some(tf.mission as i64),
                engagement_rule: Some(tf.engagement_rule as i64),
            });
        }
        target_fleets.push(TargetFleet {
            id: fleet_id,
            name: pf.name.clone(),
            task_forces: tfs,
        });
    }

    let after_ids: BTreeSet<i64> = occupied_after
        .iter()
        .copied()
        .chain(allocated.iter().copied())
        .collect();
    let navy_id_after_preview = index
        .navy_id
        .value
        .max(after_ids.iter().next_back().copied().unwrap_or(0));

    Ok(IdAssignment {
        spec: ReorgSpec {
            source_fleet_ids: {
                let mut v = source_fleet_ids.to_vec();
                v.sort_unstable();
                v
            },
            template_fleet_id: template_fleet.fleet_id,
            template_tf_id: template_tf.task_force_id,
            target_fleets,
        },
        reused_fleet_ids,
        reused_tf_ids,
        new_ids,
        navy_id_before: index.navy_id.value,
        navy_id_after_preview,
    })
}

/// 与界面解耦的写入入口（供后台线程/测试调用）。
pub fn finalize_spec(
    index: &SaveIndex,
    sim: &SimulationResult,
    source_fleet_ids: &[i64],
) -> Result<IdAssignment, String> {
    assign_ids(index, sim, source_fleet_ids)
}

#[derive(Debug, Clone)]
pub struct WriteRequest {
    pub source_path: PathBuf,
    pub destination_path: PathBuf,
    pub spec: ReorgSpec,
}

#[derive(Debug, Clone)]
pub struct WriteOutcome {
    pub report: BuildReport,
    pub validation: ValidationReport,
    pub path: PathBuf,
    pub bytes: u64,
    pub sha256: String,
    pub source_sha256_before: String,
    pub source_sha256_after: String,
}

fn normalize_path(p: &Path) -> String {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|d| d.join(p))
            .unwrap_or_else(|_| p.to_path_buf())
    };
    // 尽量解析已存在部分的规范路径
    let resolved = if abs.exists() {
        abs.canonicalize().unwrap_or(abs.clone())
    } else {
        let parent = abs.parent().map(|x| {
            if x.as_os_str().is_empty() {
                PathBuf::from(".")
            } else {
                x.to_path_buf()
            }
        });
        match parent {
            Some(par) => {
                let cpar = par.canonicalize().unwrap_or(par);
                match abs.file_name() {
                    Some(name) => cpar.join(name),
                    None => cpar,
                }
            }
            None => abs.clone(),
        }
    };
    resolved
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

/// 输出路径是否等于源存档路径（忽略大小写与分隔符差异）。
pub fn same_path(a: &Path, b: &Path) -> bool {
    normalize_path(a) == normalize_path(b)
}

/// 完整写入流程：校验输出路径、生成分段、写临时文件、重新 mmap 校验、原子重命名、
/// 校验源存档 SHA-256 前后一致。绝不覆盖原存档。
pub fn execute_write(
    source: &[u8],
    index: &SaveIndex,
    spec: &ReorgSpec,
    source_path: &Path,
    destination: &Path,
) -> Result<WriteOutcome, String> {
    if same_path(source_path, destination) {
        return Err("输出路径不能与原存档相同（原存档永不覆盖）".into());
    }
    if destination.is_dir() {
        return Err("输出路径是一个目录，请指定文件路径".into());
    }
    let source_sha_before = sha256_hex(source);
    let (segments, mut report) =
        build_segments(source, index, spec).map_err(|e| format!("重建存档失败：{e}"))?;

    let src = source.to_vec();
    let idx = index;
    let sp = spec;
    let validate = move |out: &[u8]| validate_output(&src, idx, out, sp);
    let (written, validation) = write_save_file(source, &segments, destination, validate)
        .map_err(|e| format!("写入/校验失败（临时文件已清理）：{e}"))?;

    // 写后再次读取源存档确认未被修改
    let source_sha_after = match std::fs::read(source_path) {
        Ok(bytes) => sha256_hex(&bytes),
        Err(e) => return Err(format!("无法在写入后复核原存档：{e}")),
    };
    if source_sha_after != source_sha_before {
        return Err(format!(
            "警告：写入期间原存档发生变化！原 SHA-256 {}，当前 {}。新存档已生成于 {}，请以新存档为准重新核对。",
            source_sha_before,
            source_sha_after,
            destination.display()
        ));
    }
    report.output_bytes = written.bytes as usize;
    report.output_sha256 = written.sha256.clone();
    Ok(WriteOutcome {
        report,
        validation,
        path: written.path,
        bytes: written.bytes,
        sha256: written.sha256,
        source_sha256_before: source_sha_before,
        source_sha256_after: source_sha_after,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PlannedFleet, PlannedShip, PlannedTaskForce, SimulationResult};
    use fleet_format::{FleetKind, FleetPack};
    use hoi4_save::{Ship, Span, TaskForce, TopInt};

    fn span() -> Span {
        Span { start: 0, end: 1 }
    }

    fn make_ship(game_id: i64) -> Ship {
        Ship {
            game_id,
            definition: "destroyer".into(),
            design_id: 1,
            name: None,
            span: span(),
        }
    }

    fn make_tf(id: i64, name: &str, ships: Vec<i64>) -> TaskForce {
        TaskForce {
            task_force_id: id,
            id_type: 61,
            name: name.into(),
            logical_country: Some("GER".into()),
            mission: Some(0),
            engagement_rule: Some(2),
            block_start: 0,
            block_end: 0,
            id_span: span(),
            name_span: span(),
            mission_span: None,
            engagement_rule_span: None,
            ships: ships.into_iter().map(make_ship).collect(),
        }
    }

    fn make_fleet(id: i64, name: &str, tfs: Vec<TaskForce>) -> Fleet {
        Fleet {
            fleet_id: id,
            id_type: 61,
            name: name.into(),
            key_start: 0,
            block_start: 0,
            block_end: 0,
            id_span: span(),
            name_span: span(),
            task_force_spans: tfs.iter().map(|_| span()).collect(),
            task_forces: tfs,
        }
    }

    fn make_index(fleets: Vec<Fleet>, ids: &[i64], navy_id: i64) -> SaveIndex {
        SaveIndex {
            fleets,
            references: Vec::new(),
            type61_ids: ids.iter().copied().collect(),
            navy_id: TopInt {
                span: span(),
                value: navy_id,
                token_number: 0,
            },
            designs: Vec::new(),
            duplicate_ship_ids: false,
            size: 0,
        }
    }

    fn planned_ship(game_id: i64) -> PlannedShip {
        PlannedShip {
            game_id,
            design_id: 1,
            design_name: "测试设计".into(),
        }
    }

    fn planned_fleet(
        name: &str,
        kind: FleetKind,
        priority: u32,
        tf_names: &[&str],
        ship_ids: &[i64],
    ) -> PlannedFleet {
        let is_reserve = kind == FleetKind::Reserve;
        PlannedFleet {
            name: name.into(),
            kind: kind.clone(),
            priority,
            tfs: tf_names
                .iter()
                .enumerate()
                .map(|(i, tf_name)| PlannedTaskForce {
                    squad: i + 1,
                    name: (*tf_name).to_string(),
                    ships: ship_ids
                        .iter()
                        .skip(i)
                        .take(1)
                        .map(|id| planned_ship(*id))
                        .collect(),
                    design_counts: vec![("测试设计".into(), 1)],
                    mission: if is_reserve { 8 } else { 0 },
                    engagement_rule: 2,
                    reserve: is_reserve,
                })
                .collect(),
        }
    }

    #[test]
    fn never_reuses_ids_of_kept_fleets_or_task_forces() {
        let index = make_index(
            vec![
                make_fleet(
                    10,
                    "旧打击舰队",
                    vec![make_tf(11, "旧打击舰队第1特遣队", vec![1])],
                ),
                make_fleet(
                    20,
                    "预备役舰队",
                    vec![make_tf(21, "预备役舰队第1特遣队", vec![2])],
                ),
            ],
            &[10, 11, 20, 21],
            21,
        );
        let sim = SimulationResult {
            fleets: vec![
                planned_fleet(
                    "打击舰队",
                    FleetKind::Battle,
                    10,
                    &["打击舰队第1特遣队"],
                    &[1],
                ),
                // 与保留舰队完全同名：不得复用保留舰队的 20 / 21，否则会与存档中已有对象冲突
                planned_fleet(
                    "预备役舰队",
                    FleetKind::Reserve,
                    1000,
                    &["预备役舰队第1特遣队"],
                    &[2],
                ),
            ],
            ..Default::default()
        };
        let a = assign_ids(&index, &sim, &[10]).expect("assign ids");
        assert!(
            a.reused_fleet_ids.is_empty(),
            "不应复用未移除的保留舰队 ID：{:?}",
            a.reused_fleet_ids
        );
        assert!(
            a.reused_tf_ids.is_empty(),
            "不应复用未移除的保留特遣队 ID：{:?}",
            a.reused_tf_ids
        );
        assert_eq!(a.new_ids, vec![22, 23, 24, 25]);
        assert_eq!(a.navy_id_before, 21);
        assert_eq!(a.navy_id_after_preview, 25);
        assert_eq!(a.spec.source_fleet_ids, vec![10]);
        assert_eq!(a.spec.template_fleet_id, 10);
        assert_eq!(a.spec.template_tf_id, 11);
        let ids: Vec<i64> = a.spec.target_fleets.iter().map(|f| f.id).collect();
        assert_eq!(ids, vec![22, 24]);
        let tf_ids: Vec<i64> = a
            .spec
            .target_fleets
            .iter()
            .flat_map(|f| f.task_forces.iter().map(|t| t.id))
            .collect();
        assert_eq!(tf_ids, vec![23, 25]);
        for id in ids.iter().chain(tf_ids.iter()) {
            assert!(![20, 21].contains(id), "目标 ID {id} 与保留对象冲突");
        }
    }

    #[test]
    fn reuses_removed_source_ids_by_name_and_allocates_new_ids_from_max_plus_one() {
        let index = make_index(
            vec![
                make_fleet(
                    10,
                    "打击舰队",
                    vec![make_tf(11, "打击舰队第1特遣队", vec![1])],
                ),
                make_fleet(
                    20,
                    "预备役舰队",
                    vec![make_tf(21, "预备役舰队第1特遣队", vec![2])],
                ),
            ],
            &[10, 11, 20, 21],
            21,
        );
        let sim = SimulationResult {
            fleets: vec![
                planned_fleet(
                    "打击舰队",
                    FleetKind::Battle,
                    10,
                    &["打击舰队第1特遣队"],
                    &[1],
                ),
                planned_fleet(
                    "预备役舰队",
                    FleetKind::Reserve,
                    1000,
                    &["预备役舰队第1特遣队"],
                    &[2],
                ),
            ],
            ..Default::default()
        };
        let a = assign_ids(&index, &sim, &[10]).expect("assign ids");
        assert_eq!(a.reused_fleet_ids, vec![("打击舰队".to_string(), 10)]);
        assert_eq!(a.reused_tf_ids, vec![("打击舰队第1特遣队".to_string(), 11)]);
        assert_eq!(a.new_ids, vec![22, 23]);
        assert_eq!(a.navy_id_before, 21);
        assert_eq!(a.navy_id_after_preview, 23);
        let ids: Vec<i64> = a.spec.target_fleets.iter().map(|f| f.id).collect();
        assert_eq!(ids, vec![10, 22]);
        let tf_ids: Vec<i64> = a
            .spec
            .target_fleets
            .iter()
            .flat_map(|f| f.task_forces.iter().map(|t| t.id))
            .collect();
        assert_eq!(tf_ids, vec![11, 23]);
        for id in ids.iter().chain(tf_ids.iter()) {
            assert!(![20, 21].contains(id), "目标 ID {id} 与保留对象冲突");
        }
    }

    #[test]
    fn applies_mission_and_engagement_rules() {
        let index = make_index(
            vec![make_fleet(1, "旧", vec![make_tf(2, "旧TF", vec![1])])],
            &[1, 2],
            2,
        );
        let mut sim = SimulationResult::default();
        let mut pf = planned_fleet(
            "打击舰队",
            FleetKind::Battle,
            10,
            &["打击舰队第1特遣队"],
            &[1],
        );
        pf.tfs[0].mission = 1;
        pf.tfs[0].engagement_rule = 0;
        sim.fleets = vec![pf];
        let a = assign_ids(&index, &sim, &[1]).unwrap();
        let tf = &a.spec.target_fleets[0].task_forces[0];
        assert_eq!(tf.mission, Some(1));
        assert_eq!(tf.engagement_rule, Some(0));
        assert_eq!(tf.ship_ids, vec![1]);
    }

    #[test]
    fn rejects_duplicate_names() {
        let index = make_index(
            vec![make_fleet(1, "旧", vec![make_tf(2, "旧TF", vec![1])])],
            &[1, 2],
            2,
        );
        let sim = SimulationResult {
            fleets: vec![
                planned_fleet("同名", FleetKind::Battle, 10, &["特效队"], &[1]),
                planned_fleet("同名", FleetKind::Battle, 20, &["特效队2"], &[]),
            ],
            ..Default::default()
        };
        assert!(assign_ids(&index, &sim, &[1]).is_err());
    }

    #[test]
    fn same_path_ignores_case_and_separators() {
        let dir = std::env::temp_dir();
        let a = dir.join("FleetForge_SamePath_Test.hoi4");
        let upper = dir.to_string_lossy().to_uppercase();
        let b = PathBuf::from(format!("{}\\{}", upper, "fleetforge_samepath_test.HOI4"));
        assert!(same_path(&a, &b));
        assert!(same_path(&a, &a));
        let c = dir.join("other.hoi4");
        assert!(!same_path(&a, &c));
    }

    #[test]
    fn rejects_empty_or_invalid_sim() {
        let index = make_index(Vec::new(), &[], 0);
        let mut sim = SimulationResult::default();
        sim.errors.push("bad".into());
        assert!(assign_ids(&index, &sim, &[]).is_err());
        let empty = SimulationResult::default();
        assert!(assign_ids(&index, &empty, &[]).is_err());
        let _ = FleetPack::default();
    }
}
