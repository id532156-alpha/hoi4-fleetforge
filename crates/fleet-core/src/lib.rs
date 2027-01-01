// SPDX-License-Identifier: AGPL-3.0-only
//! 编队核心：按具体舰艇设计配额编成特遣队。
//!
//! 模块划分：
//! - [`model`]：数据模型与存档舰船池收集
//! - [`resolver`]：设计描述符解析（含版本归并）
//! - [`simulate`]：编队模拟（每个小队 = 1 支特遣队，不自动生成）与预备役拆分
//! - [`plan`]：type-61 ID 分配与安全写盘
//!
//! 本工具不使用“角色”概念，编队完全按玩家拥有的具体舰艇设计进行。

pub mod model;
pub mod plan;
pub mod resolver;
pub mod simulate;

pub use model::{
    collect_player_pool, stats_summary, validate_planned_names, DesignInfo, FleetPlanSummary,
    PlannedFleet, PlannedShip, PlannedTaskForce, PlayerShip, SimulationResult, SquadGap,
};
pub use plan::{assign_ids, execute_write, finalize_spec, WriteOutcome, WriteRequest};
pub use resolver::{
    base_design_name, design_group_key, resolve_design_quota, resolve_design_quota_mode,
    ResolvedDesignQuota,
};
pub use simulate::{simulate, simulate_with_options};

#[cfg(test)]
mod tests;
