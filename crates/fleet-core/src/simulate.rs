// SPDX-License-Identifier: AGPL-3.0-only
//! 编队模拟：模板中的每个小队对应且只对应 1 支特遣队（不再自动重复生成）；
//! 按舰队优先级依次编成，舰队内按小队顺序分配，每个小队必须凑满完整配额，否则整队跳过并记录缺口。
//! 未使用的舰船进入预备役（水面 / 潜艇分开并按上限平均拆分）。

use crate::model::{
    DesignInfo, FleetPlanSummary, PlannedFleet, PlannedShip, PlannedTaskForce, PlayerShip,
    SimulationResult, SquadGap,
};
use crate::resolver::{design_group_key, resolve_design_quota_mode};
use fleet_format::platform::Platform;
use fleet_format::{FleetDef, FleetKind, FleetPack, Squad};
use hoi4_data::DesignEvaluation;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

struct ShipCtx<'a> {
    ship: &'a PlayerShip,
    platform: Option<Platform>,
}

#[derive(Clone)]
struct DemandSlot {
    label: String,
    count: i64,
    /// 参与该配额的设计 ID 集合（版本合并时包含同组多个设计；缺失设计为空）
    design_ids: Vec<i64>,
}

fn demand_for_squad(
    squad: &Squad,
    design_info: &HashMap<i64, DesignInfo>,
    merge_versions: bool,
    warnings: &mut Vec<String>,
    fleet_name: &str,
    squad_no: usize,
) -> Vec<DemandSlot> {
    let mut merged: BTreeMap<String, DemandSlot> = BTreeMap::new();
    let mut push = |key: String, slot: DemandSlot| {
        if let Some(existing) = merged.get_mut(&key) {
            existing.count += slot.count;
        } else {
            merged.insert(key, slot);
        }
    };
    for d in &squad.designs {
        match resolve_design_quota_mode(d, design_info, merge_versions) {
            Some(resolved) => {
                let id = resolved.representative;
                let info = design_info.get(&id);
                let name = info
                    .map(|i| i.name.clone())
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| {
                        if d.name.trim().is_empty() {
                            format!("设计 #{id}")
                        } else {
                            d.name.clone()
                        }
                    });
                let label = if resolved.merged {
                    format!("{}（{} 版合并）", name, resolved.design_ids.len())
                } else {
                    name.clone()
                };
                let key = if merge_versions {
                    let gk = info
                        .map(|i| design_group_key(&i.name, &i.hull))
                        .unwrap_or_else(|| design_group_key(&name, &d.hull));
                    format!("group:{gk}")
                } else {
                    format!("design:{id}")
                };
                push(
                    key,
                    DemandSlot {
                        label,
                        count: d.count as i64,
                        design_ids: resolved.design_ids,
                    },
                );
            }
            None => {
                let dname = if !d.name.trim().is_empty() {
                    d.name.clone()
                } else if !d.hull.trim().is_empty() {
                    format!("船体 {}", d.hull)
                } else {
                    "未命名设计".to_string()
                };
                warnings.push(format!(
                    "舰队「{}」第 {} 个小队中的设计「{}」未在当前玩家拥有的设计中找到，该小队无法编成",
                    fleet_name, squad_no, dname
                ));
                let label = format!("未找到：{}", dname);
                push(
                    format!("missing:{dname}"),
                    DemandSlot {
                        label,
                        count: d.count as i64,
                        design_ids: Vec::new(),
                    },
                );
            }
        }
    }
    merged.into_values().collect()
}

fn tf_name(pattern: &str, fleet_name: &str, n: usize) -> String {
    pattern
        .replace("{fleet}", fleet_name)
        .replace("{n}", &n.to_string())
}

fn design_display_name(design_id: i64, design_info: &HashMap<i64, DesignInfo>) -> String {
    design_info
        .get(&design_id)
        .map(|d| d.name.clone())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| format!("设计 #{}", design_id))
}

fn design_counts(ships: &[PlannedShip]) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for s in ships {
        *counts.entry(s.design_name.clone()).or_insert(0) += 1;
    }
    counts.into_iter().collect()
}

/// 精锐优先比较：设计年份降序 → 设计版本降序 → 舰船 ID 升序。
fn cmp_elite(
    a: &ShipCtx<'_>,
    b: &ShipCtx<'_>,
    eval_map: &HashMap<i64, DesignEvaluation>,
) -> Ordering {
    let ea = eval_map.get(&a.ship.design_id);
    let eb = eval_map.get(&b.ship.design_id);
    let ya = ea.map(|e| e.year).unwrap_or(0.0);
    let yb = eb.map(|e| e.year).unwrap_or(0.0);
    let va = ea.map(|e| e.version).unwrap_or(0);
    let vb = eb.map(|e| e.version).unwrap_or(0);
    yb.partial_cmp(&ya)
        .unwrap_or(Ordering::Equal)
        .then_with(|| vb.cmp(&va))
        .then_with(|| a.ship.game_id.cmp(&b.ship.game_id))
}

/// 模拟编队结果（默认不合并设计版本）。模板无效时 `errors` 非空且 `fleets` 为空。
pub fn simulate(
    pack: &FleetPack,
    pool: &[PlayerShip],
    evals: &[DesignEvaluation],
    design_info: &HashMap<i64, DesignInfo>,
) -> SimulationResult {
    simulate_with_options(pack, pool, evals, design_info, false)
}

/// 带可选项的模拟入口：`merge_design_versions = true` 时，同一基础名称 + 船体的不同版本
/// 视为同一设计。
pub fn simulate_with_options(
    pack: &FleetPack,
    pool: &[PlayerShip],
    evals: &[DesignEvaluation],
    design_info: &HashMap<i64, DesignInfo>,
    merge_design_versions: bool,
) -> SimulationResult {
    let mut result = SimulationResult {
        template_name: pack.name.clone(),
        ..Default::default()
    };
    let mut errs = pack.validate();
    if !errs.is_empty() {
        result.errors = std::mem::take(&mut errs);
        return result;
    }
    if pool.is_empty() {
        result
            .errors
            .push("当前存档池中没有可整编的现役舰船".into());
        return result;
    }
    let eval_map: HashMap<i64, DesignEvaluation> =
        evals.iter().map(|e| (e.design_id, e.clone())).collect();
    let ships: Vec<ShipCtx<'_>> = pool
        .iter()
        .map(|ship| ShipCtx {
            ship,
            platform: eval_map.get(&ship.design_id).and_then(|e| e.platform),
        })
        .collect();
    let mut remaining = vec![true; ships.len()];

    // 战斗舰队按优先级排序（稳定排序，保持模板顺序）
    let mut order: Vec<usize> = (0..pack.fleets.len())
        .filter(|i| !pack.fleets[*i].is_reserve())
        .collect();
    order.sort_by_key(|i| pack.fleets[*i].priority);

    let mut planned_fleets: Vec<PlannedFleet> = Vec::new();
    for &fi in &order {
        let fleet = &pack.fleets[fi];
        if fleet.squads.is_empty() {
            result
                .warnings
                .push(format!("舰队「{}」没有配置任何小队，已跳过", fleet.name));
            continue;
        }
        let mut fleet_tfs: Vec<PlannedTaskForce> = Vec::new();
        let mut fleet_gaps: Vec<SquadGap> = Vec::new();
        let mut fleet_ships = 0usize;

        // 每个小队 = 1 支特遣队，按顺序独立编成；不自动复制/循环生成额外特遣队
        for (si, squad) in fleet.squads.iter().enumerate() {
            let squad_no = si + 1;
            let slots = demand_for_squad(
                squad,
                design_info,
                merge_design_versions,
                &mut result.warnings,
                &fleet.name,
                squad_no,
            );
            if slots.is_empty() {
                continue;
            }
            // 先检查该小队所有配额是否都能凑满（不编半队，不部分占用）
            let mut eligible_per_slot: Vec<Vec<usize>> = Vec::with_capacity(slots.len());
            let mut formable = true;
            for slot in &slots {
                let eligible: Vec<usize> = (0..ships.len())
                    .filter(|&i| remaining[i] && slot.design_ids.contains(&ships[i].ship.design_id))
                    .collect();
                let available = eligible.len();
                if available < slot.count as usize {
                    formable = false;
                    fleet_gaps.push(SquadGap {
                        squad: squad_no,
                        design: slot.label.clone(),
                        need: slot.count as u32,
                        available,
                    });
                }
                eligible_per_slot.push(eligible);
            }
            if !formable {
                continue;
            }
            // 按精锐优先选择每个设计配额的舰船并占用
            let mut tf_ships: Vec<PlannedShip> =
                Vec::with_capacity(slots.iter().map(|s| s.count as usize).sum());
            for (slot, mut eligible) in slots.iter().zip(eligible_per_slot) {
                eligible.sort_by(|a, b| cmp_elite(&ships[*a], &ships[*b], &eval_map));
                for idx in eligible.into_iter().take(slot.count as usize) {
                    remaining[idx] = false;
                    let ship = ships[idx].ship;
                    tf_ships.push(PlannedShip {
                        game_id: ship.game_id,
                        design_id: ship.design_id,
                        design_name: design_display_name(ship.design_id, design_info),
                    });
                }
            }
            fleet_ships += tf_ships.len();
            fleet_tfs.push(PlannedTaskForce {
                squad: squad_no,
                name: tf_name(&fleet.tf_name_pattern, &fleet.name, squad_no),
                design_counts: design_counts(&tf_ships),
                ships: tf_ships,
                mission: fleet.mission,
                engagement_rule: fleet.engagement_rule,
                reserve: false,
            });
        }

        result.fleet_summaries.push(FleetPlanSummary {
            name: fleet.name.clone(),
            priority: fleet.priority,
            requested_squads: fleet.squads.len(),
            task_forces: fleet_tfs.len(),
            ships: fleet_ships,
            gaps: fleet_gaps,
        });
        if !fleet_tfs.is_empty() {
            planned_fleets.push(PlannedFleet {
                name: fleet.name.clone(),
                kind: FleetKind::Battle,
                priority: fleet.priority,
                tfs: fleet_tfs,
            });
        }
    }

    // 预备役：所有剩余舰船，水面/潜艇分开，≤上限的平均拆分
    let reserve_def: FleetDef = pack
        .fleets
        .iter()
        .find(|f| f.is_reserve())
        .cloned()
        .unwrap_or_else(|| FleetDef::reserve("预备役舰队", 1000));
    let mut surface: Vec<usize> = Vec::new();
    let mut subs: Vec<usize> = Vec::new();
    for idx in 0..ships.len() {
        if !remaining[idx] {
            continue;
        }
        let is_sub = ships[idx]
            .platform
            .map(|p| p.is_submarine())
            .unwrap_or(false);
        if is_sub {
            subs.push(idx);
        } else {
            surface.push(idx);
        }
    }
    let sort_reserve = |list: &mut Vec<usize>, ships: &[ShipCtx<'_>]| {
        list.sort_by(|a, b| {
            let ca = &ships[*a];
            let cb = &ships[*b];
            ca.ship
                .design_id
                .cmp(&cb.ship.design_id)
                .then_with(|| ca.ship.game_id.cmp(&cb.ship.game_id))
        });
    };
    sort_reserve(&mut surface, &ships);
    sort_reserve(&mut subs, &ships);

    let max_per_tf = reserve_def.reserve_max_ships.unwrap_or(100).max(1) as usize;
    let mut reserve_tfs: Vec<PlannedTaskForce> = Vec::new();
    for group in [surface, subs] {
        let n = group.len();
        if n == 0 {
            continue;
        }
        let num_tfs = n.div_ceil(max_per_tf).max(1);
        let base = n / num_tfs;
        let extra = n % num_tfs;
        let mut cursor = 0usize;
        for t in 0..num_tfs {
            let size = base + if t < extra { 1 } else { 0 };
            let mut tf_ships = Vec::with_capacity(size);
            for &idx in &group[cursor..cursor + size] {
                let ship = ships[idx].ship;
                tf_ships.push(PlannedShip {
                    game_id: ship.game_id,
                    design_id: ship.design_id,
                    design_name: design_display_name(ship.design_id, design_info),
                });
            }
            cursor += size;
            let n_tf = reserve_tfs.len() + 1;
            reserve_tfs.push(PlannedTaskForce {
                squad: 0,
                name: tf_name(&reserve_def.tf_name_pattern, &reserve_def.name, n_tf),
                design_counts: design_counts(&tf_ships),
                ships: tf_ships,
                mission: reserve_def.mission,
                engagement_rule: reserve_def.engagement_rule,
                reserve: true,
            });
        }
    }
    if !reserve_tfs.is_empty() {
        planned_fleets.push(PlannedFleet {
            name: reserve_def.name.clone(),
            kind: FleetKind::Reserve,
            priority: reserve_def.priority,
            tfs: reserve_tfs,
        });
    }

    let reserve_total: usize = planned_fleets
        .iter()
        .filter(|f| f.kind == FleetKind::Reserve)
        .flat_map(|f| f.tfs.iter())
        .map(|tf| tf.ships.len())
        .sum();
    let battle_total: usize = planned_fleets
        .iter()
        .filter(|f| f.kind == FleetKind::Battle)
        .flat_map(|f| f.tfs.iter())
        .map(|tf| tf.ships.len())
        .sum();
    if battle_total + reserve_total != pool.len() {
        result.errors.push(format!(
            "内部错误：舰船总数不守恒（战斗 {} + 预备役 {} ≠ 池 {}）",
            battle_total,
            reserve_total,
            pool.len()
        ));
    }

    result.fleets = planned_fleets;
    result.battle_ships = battle_total;
    result.reserve_ships = reserve_total;
    result
}
