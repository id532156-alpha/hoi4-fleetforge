// SPDX-License-Identifier: AGPL-3.0-only
//! 编队模拟的数据模型与存档舰船池收集。

use fleet_format::FleetKind;
use hoi4_data::ShipStats;
use hoi4_save::SaveIndex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerShip {
    pub game_id: i64,
    pub design_id: i64,
    pub name: Option<String>,
    pub definition: String,
    pub source_fleet_id: i64,
    pub source_tf_id: i64,
    pub order: usize,
}

/// 玩家可整编舰队池：type-61 舰队、全部特遣队均为 type-61、且至少一支特遣队属于玩家。
/// 旧式（type-51 等）舰队会被跳过并给出警告，避免误删其舰船。
pub fn collect_player_pool(
    index: &SaveIndex,
    player: &str,
) -> (Vec<PlayerShip>, Vec<i64>, Vec<String>) {
    let mut ships = Vec::new();
    let mut fleet_ids = Vec::new();
    let mut warnings = Vec::new();
    let mut order = 0usize;
    for fleet in &index.fleets {
        if fleet.id_type != 61 {
            continue;
        }
        let belongs = fleet
            .task_forces
            .iter()
            .any(|tf| tf.logical_country.as_deref() == Some(player));
        if !belongs {
            continue;
        }
        if fleet.task_forces.is_empty() {
            continue;
        }
        if fleet.task_forces.iter().any(|tf| tf.id_type != 61) {
            warnings.push(format!(
                "舰队 {}「{}」含旧式特遣队，已跳过（不自动拆解旧式舰队）",
                fleet.fleet_id, fleet.name
            ));
            continue;
        }
        fleet_ids.push(fleet.fleet_id);
        for tf in &fleet.task_forces {
            for ship in &tf.ships {
                ships.push(PlayerShip {
                    game_id: ship.game_id,
                    design_id: ship.design_id,
                    name: ship.name.clone(),
                    definition: ship.definition.clone(),
                    source_fleet_id: fleet.fleet_id,
                    source_tf_id: tf.task_force_id,
                    order,
                });
                order += 1;
            }
        }
    }
    (ships, fleet_ids, warnings)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedShip {
    pub game_id: i64,
    pub design_id: i64,
    pub design_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedTaskForce {
    /// 战斗舰队中对应的小队序号（从 1 开始）；预备役为 0
    pub squad: usize,
    pub name: String,
    pub ships: Vec<PlannedShip>,
    /// 该特遣队的舰艇设计数量：[(设计名, 数量)]（同名合并）
    pub design_counts: Vec<(String, usize)>,
    pub mission: i32,
    pub engagement_rule: i32,
    pub reserve: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedFleet {
    pub name: String,
    pub kind: FleetKind,
    pub priority: u32,
    pub tfs: Vec<PlannedTaskForce>,
}

/// 某个小队（对应一支计划特遣队）因舰船不足未能编成的缺口明细。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SquadGap {
    /// 小队序号（从 1 开始，对应设计器中的“第 N 个小队”）
    pub squad: usize,
    /// 设计描述标签（如 “现代战列舰” 或 “侦察巡洋舰（2 版合并）”）
    pub design: String,
    pub need: u32,
    pub available: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FleetPlanSummary {
    pub name: String,
    pub priority: u32,
    /// 模板中定义的小队数（每个小队对应 1 支特遣队，不再自动重复生成）
    pub requested_squads: usize,
    /// 实际编成的特遣队数
    pub task_forces: usize,
    pub ships: usize,
    /// 未能编成的小队的设计缺口
    pub gaps: Vec<SquadGap>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SimulationResult {
    pub template_name: String,
    pub fleets: Vec<PlannedFleet>,
    pub source_fleet_ids: Vec<i64>,
    pub battle_ships: usize,
    pub reserve_ships: usize,
    pub fleet_summaries: Vec<FleetPlanSummary>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

impl SimulationResult {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
    pub fn total_ships(&self) -> usize {
        self.battle_ships + self.reserve_ships
    }
}

/// 玩家拥有的舰船设计元信息（用于把模板中的设计描述符解析为当前存档的具体设计）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DesignInfo {
    pub name: String,
    pub hull: String,
    pub version: i64,
}

/// 便捷：汇总某设计的数值（供界面显示使用）。
pub fn stats_summary(stats: &ShipStats) -> String {
    format!(
        "防空 {:.1} · 轻炮 {:.1} · 重炮 {:.1} · 鱼雷 {:.1} · 反潜 {:.1}",
        stats.anti_air_attack(),
        stats.lg_attack(),
        stats.hg_attack(),
        stats.torpedo_attack(),
        stats.sub_attack()
    )
}

/// 校验一组计划舰队名称是否重复。
pub fn validate_planned_names(fleets: &[PlannedFleet]) -> Result<(), String> {
    let mut fleet_names = HashSet::new();
    let mut tf_names = HashSet::new();
    for f in fleets {
        if f.name.trim().is_empty() {
            return Err("存在空的舰队名称".into());
        }
        if !fleet_names.insert(f.name.as_str()) {
            return Err(format!("舰队名称重复：{}", f.name));
        }
        for tf in &f.tfs {
            if tf.ships.is_empty() {
                return Err(format!("特遣队「{}」没有舰船", tf.name));
            }
            if !tf_names.insert(tf.name.as_str()) {
                return Err(format!("特遣队名称重复：{}", tf.name));
            }
        }
    }
    Ok(())
}
