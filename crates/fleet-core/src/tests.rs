// SPDX-License-Identifier: AGPL-3.0-only
use super::*;
use fleet_format::platform::Platform;
use fleet_format::{DesignQuota, FleetDef, FleetKind, FleetPack, Squad};
use hoi4_data::{DesignEvaluation, ShipStats};
use std::collections::HashMap;

fn eval(id: i64, platform: Platform, year: f64, version: i64) -> DesignEvaluation {
    DesignEvaluation {
        design_id: id,
        platform: Some(platform),
        stats: ShipStats::default(),
        year,
        version,
        warnings: Vec::new(),
        resolved: true,
    }
}

fn ship(game_id: i64, design_id: i64) -> PlayerShip {
    PlayerShip {
        game_id,
        design_id,
        name: None,
        definition: "destroyer".into(),
        source_fleet_id: 1,
        source_tf_id: 2,
        order: 0,
    }
}

fn info(entries: &[(i64, &str, &str, i64)]) -> HashMap<i64, DesignInfo> {
    entries
        .iter()
        .map(|(id, name, hull, version)| {
            (
                *id,
                DesignInfo {
                    name: (*name).to_string(),
                    hull: (*hull).to_string(),
                    version: *version,
                },
            )
        })
        .collect()
}

fn quota(name: &str, hull: &str, version: i64, count: u32) -> DesignQuota {
    DesignQuota {
        name: name.to_string(),
        hull: hull.to_string(),
        version,
        count,
    }
}

fn pack_with_squads(squads: Vec<Vec<DesignQuota>>) -> FleetPack {
    let mut battle = FleetDef::battle("测试战斗舰队", 10);
    battle.squads = squads.into_iter().map(Squad::from_designs).collect();
    let reserve = FleetDef::reserve("预备役舰队", 1000);
    FleetPack {
        name: "测试模板".into(),
        fleets: vec![battle, reserve],
        ..Default::default()
    }
}

#[test]
fn each_squad_creates_exactly_one_task_force_without_auto_repeat() {
    let evals = vec![eval(1, Platform::Destroyer, 1940.0, 1)];
    let dinfo = info(&[(1, "驱逐舰", "hull_d", 1)]);
    let mut pool = Vec::new();
    for id in 1..=5 {
        pool.push(ship(id, 1));
    }
    // 仅 1 个小队（2 艘）：即使库存有 5 艘，也只生成 1 支特遣队，不自动重复
    let pack = pack_with_squads(vec![vec![quota("驱逐舰", "hull_d", 0, 2)]]);
    let sim = simulate(&pack, &pool, &evals, &dinfo);
    assert!(sim.is_ok(), "errors={:?}", sim.errors);
    assert_eq!(sim.battle_ships, 2);
    assert_eq!(sim.reserve_ships, 3);
    let battle = sim
        .fleets
        .iter()
        .find(|f| f.kind == FleetKind::Battle)
        .unwrap();
    assert_eq!(battle.tfs.len(), 1);
    let got: Vec<i64> = battle.tfs[0].ships.iter().map(|s| s.game_id).collect();
    assert_eq!(got, vec![1, 2], "同一设计按舰船 ID 升序精锐优先");
    let summary = &sim.fleet_summaries[0];
    assert_eq!(summary.requested_squads, 1);
    assert_eq!(summary.task_forces, 1);
    assert_eq!(summary.ships, 2);
    assert!(summary.gaps.is_empty());

    // 2 个小队 → 恰好 2 支特遣队
    let pack2 = pack_with_squads(vec![
        vec![quota("驱逐舰", "hull_d", 0, 2)],
        vec![quota("驱逐舰", "hull_d", 0, 1)],
    ]);
    let sim2 = simulate(&pack2, &pool, &evals, &dinfo);
    assert_eq!(sim2.battle_ships, 3);
    assert_eq!(sim2.reserve_ships, 2);
    let battle2 = sim2
        .fleets
        .iter()
        .find(|f| f.kind == FleetKind::Battle)
        .unwrap();
    let sizes: Vec<usize> = battle2.tfs.iter().map(|t| t.ships.len()).collect();
    assert_eq!(sizes, vec![2, 1]);
    assert_eq!(sim2.fleet_summaries[0].requested_squads, 2);
    assert_eq!(sim2.fleet_summaries[0].task_forces, 2);
}

#[test]
fn insufficient_squad_is_skipped_without_partial_and_later_squads_continue() {
    let evals = vec![
        eval(1, Platform::Destroyer, 1940.0, 1),
        eval(2, Platform::Destroyer, 1930.0, 1),
    ];
    let dinfo = info(&[(1, "驱逐舰A", "hull_a", 1), (2, "驱逐舰B", "hull_b", 1)]);
    let pool = vec![ship(1, 1), ship(2, 1), ship(3, 1), ship(4, 2)];
    let pack = pack_with_squads(vec![
        vec![quota("驱逐舰A", "hull_a", 0, 2)],
        vec![quota("驱逐舰A", "hull_a", 0, 3)], // 剩 1 艘，无法凑满 3 艘 → 整队跳过
        vec![quota("驱逐舰B", "hull_b", 0, 1)],
    ]);
    let sim = simulate(&pack, &pool, &evals, &dinfo);
    assert!(sim.is_ok(), "errors={:?}", sim.errors);
    assert_eq!(sim.battle_ships, 3, "2 + 1，第二小队不编半队");
    assert_eq!(sim.reserve_ships, 1);
    let battle = sim
        .fleets
        .iter()
        .find(|f| f.kind == FleetKind::Battle)
        .unwrap();
    assert_eq!(battle.tfs.len(), 2);
    assert_eq!(battle.tfs[0].name, "测试战斗舰队第1特遣队");
    assert_eq!(battle.tfs[1].name, "测试战斗舰队第3特遣队");
    let summary = &sim.fleet_summaries[0];
    assert_eq!(summary.requested_squads, 3);
    assert_eq!(summary.task_forces, 2);
    assert_eq!(summary.gaps.len(), 1);
    assert_eq!(
        summary.gaps[0],
        SquadGap {
            squad: 2,
            design: "驱逐舰A".into(),
            need: 3,
            available: 1,
        }
    );
}

#[test]
fn elite_priority_sorts_by_year_version_and_ship_id() {
    let evals = vec![
        eval(1, Platform::Destroyer, 1940.0, 1),
        eval(2, Platform::Destroyer, 1940.0, 2),
        eval(3, Platform::Destroyer, 1941.0, 1),
        eval(4, Platform::Destroyer, 1950.0, 9),
    ];
    let dinfo_other = info(&[
        (1, "舰艇1", "hull_a", 1),
        (2, "舰艇2", "hull_b", 1),
        (3, "舰艇3", "hull_c", 1),
        (4, "舰艇4", "hull_d", 1),
    ]);
    let pool = vec![ship(100, 1), ship(50, 2), ship(70, 3), ship(10, 4)];
    let pack = pack_with_squads(vec![vec![quota("同名舰", "hull_x", 0, 2)]]);
    let sim_off = simulate(&pack, &pool, &evals, &dinfo_other);
    assert!(sim_off.is_ok());
    assert_eq!(sim_off.battle_ships, 0);
    assert!(sim_off
        .warnings
        .iter()
        .any(|w| w.contains("未在当前玩家拥有的设计中找到")));

    let dinfo_merged = info(&[
        (1, "基础型巡洋舰V1", "hull_c", 1),
        (2, "基础型巡洋舰V2", "hull_c", 2),
        (3, "基础型巡洋舰V3", "hull_c", 3),
        (4, "基础型巡洋舰V4", "hull_c", 4),
    ]);
    let pack2 = pack_with_squads(vec![vec![quota("基础型巡洋舰", "hull_c", 0, 2)]]);
    let sim = simulate_with_options(&pack2, &pool, &evals, &dinfo_merged, true);
    assert!(sim.is_ok(), "errors={:?}", sim.errors);
    assert_eq!(sim.battle_ships, 2);
    assert_eq!(sim.reserve_ships, 2);
    let battle = sim
        .fleets
        .iter()
        .find(|f| f.kind == FleetKind::Battle)
        .unwrap();
    let got: Vec<i64> = battle.tfs[0].ships.iter().map(|s| s.game_id).collect();
    assert_eq!(got, vec![10, 70], "年份最新 → 版本最高 → 舰船 ID 最小");
}

#[test]
fn design_quota_selects_exact_design_and_version() {
    let evals = vec![
        eval(10, Platform::Destroyer, 1940.0, 1),
        eval(11, Platform::Destroyer, 1941.0, 2),
        eval(20, Platform::Destroyer, 1930.0, 1),
    ];
    let dinfo = info(&[
        (10, "同名舰", "hull_d", 1),
        (11, "同名舰", "hull_d", 2),
        (20, "旧式驱逐舰", "hull_old", 1),
    ]);
    let pool = vec![ship(1, 10), ship(2, 10), ship(3, 11), ship(4, 11)];
    let pack = pack_with_squads(vec![vec![quota("同名舰", "hull_d", 1, 2)]]);
    let sim = simulate(&pack, &pool, &evals, &dinfo);
    assert!(sim.is_ok());
    assert_eq!(sim.battle_ships, 2);
    let battle = sim
        .fleets
        .iter()
        .find(|f| f.kind == FleetKind::Battle)
        .unwrap();
    let ids: Vec<i64> = battle.tfs[0].ships.iter().map(|s| s.game_id).collect();
    assert_eq!(ids, vec![1, 2]);
    assert!(battle.tfs[0].ships.iter().all(|s| s.design_id == 10));
    assert_eq!(sim.reserve_ships, 2);

    let pack2 = pack_with_squads(vec![vec![quota("同名舰", "hull_d", 0, 2)]]);
    let sim2 = simulate(&pack2, &pool, &evals, &dinfo);
    let battle2 = sim2
        .fleets
        .iter()
        .find(|f| f.kind == FleetKind::Battle)
        .unwrap();
    assert!(battle2.tfs[0].ships.iter().all(|s| s.design_id == 11));
}

#[test]
fn reserve_splits_surface_and_submarines_evenly() {
    let evals = vec![
        eval(1, Platform::Destroyer, 1940.0, 1),
        eval(2, Platform::Submarine, 1940.0, 1),
    ];
    let dinfo = info(&[(1, "驱逐舰", "hull_d", 1), (2, "潜艇", "hull_s", 1)]);
    let mut pool = Vec::new();
    for id in 1..=5 {
        pool.push(ship(id, 1));
    }
    for id in 6..=7 {
        pool.push(ship(id, 2));
    }
    let res = FleetDef::reserve("预备役舰队", 1000);
    let mut pack = FleetPack {
        name: "仅预备役".into(),
        fleets: vec![res],
        ..Default::default()
    };
    pack.fleets[0].reserve_max_ships = Some(2);
    let sim = simulate(&pack, &pool, &evals, &dinfo);
    assert!(sim.is_ok(), "errors={:?}", sim.errors);
    assert_eq!(sim.battle_ships, 0);
    assert_eq!(sim.reserve_ships, 7);
    let rf = &sim.fleets[0];
    assert_eq!(rf.kind, FleetKind::Reserve);
    let sizes: Vec<usize> = rf.tfs.iter().map(|t| t.ships.len()).collect();
    assert_eq!(sizes, vec![2, 2, 1, 2]);
    for tf in &rf.tfs {
        assert_eq!(tf.mission, 8);
        assert_eq!(tf.engagement_rule, 2);
    }
}

#[test]
fn missing_design_stays_as_gap() {
    let evals = vec![eval(1, Platform::Destroyer, 1940.0, 1)];
    let dinfo = info(&[(1, "驱逐舰", "hull_d", 1)]);
    let pool = vec![ship(1, 1)];
    let pack = pack_with_squads(vec![vec![quota("不存在的设计", "missing_hull", 0, 1)]]);
    let sim = simulate(&pack, &pool, &evals, &dinfo);
    assert!(sim.is_ok());
    assert_eq!(sim.battle_ships, 0);
    assert_eq!(sim.reserve_ships, 1);
    assert!(sim
        .warnings
        .iter()
        .any(|w| w.contains("未在当前玩家拥有的设计中找到")));
    let summary = &sim.fleet_summaries[0];
    assert_eq!(summary.task_forces, 0);
    assert_eq!(summary.gaps.len(), 1);
    assert_eq!(summary.gaps[0].squad, 1);
    assert!(summary.gaps[0].design.contains("不存在的设计"));
    assert_eq!(summary.gaps[0].available, 0);
}

#[test]
fn merged_versions_are_treated_as_same_design() {
    assert_eq!(base_design_name("基础型巡洋舰V1"), "基础型巡洋舰");
    assert_eq!(base_design_name("基础型巡洋舰V2"), "基础型巡洋舰");
    assert_eq!(base_design_name("现代战列舰 v12"), "现代战列舰");
    assert_eq!(base_design_name("先进1型潜艇"), "先进1型潜艇");
    assert_eq!(base_design_name("V2"), "V2");
    assert_eq!(
        design_group_key("基础型巡洋舰V1", "ship_hull_cruiser_4"),
        design_group_key("基础型巡洋舰V2", "ship_hull_cruiser_4")
    );

    let evals = vec![
        eval(1, Platform::Destroyer, 1940.0, 1),
        eval(2, Platform::Destroyer, 1941.0, 2),
    ];
    let dinfo = info(&[
        (1, "基础型巡洋舰V1", "hull_c", 1),
        (2, "基础型巡洋舰V2", "hull_c", 2),
    ]);
    let pool = vec![ship(1, 1), ship(2, 1), ship(3, 2), ship(4, 2)];
    let pack = pack_with_squads(vec![vec![quota("基础型巡洋舰V1", "hull_c", 1, 3)]]);

    // 开关关闭：精确匹配 V1 设计（仅 2 艘），凑不满 3 艘的小队 → 0 支特遣队
    let sim_off = simulate_with_options(&pack, &pool, &evals, &dinfo, false);
    assert!(sim_off.is_ok(), "errors={:?}", sim_off.errors);
    assert_eq!(sim_off.battle_ships, 0);
    assert_eq!(sim_off.reserve_ships, 4);
    let summary = &sim_off.fleet_summaries[0];
    assert_eq!(summary.task_forces, 0);
    assert_eq!(summary.gaps.len(), 1);
    assert_eq!(summary.gaps[0].available, 2);

    // 开关打开：V1 + V2 视为同一设计 → 4 艘可用，编出 3 艘并精锐优先（V2 版本更高先选）
    let sim_on = simulate_with_options(&pack, &pool, &evals, &dinfo, true);
    assert!(sim_on.is_ok(), "errors={:?}", sim_on.errors);
    assert_eq!(sim_on.battle_ships, 3);
    assert_eq!(sim_on.reserve_ships, 1);
    let battle = sim_on
        .fleets
        .iter()
        .find(|f| f.kind == FleetKind::Battle)
        .unwrap();
    let ids: Vec<i64> = battle.tfs[0].ships.iter().map(|s| s.game_id).collect();
    assert_eq!(ids, vec![3, 4, 1]);
    assert_eq!(sim_on.fleet_summaries[0].task_forces, 1);
    assert!(sim_on.fleet_summaries[0].gaps.is_empty());
}

#[test]
fn resolve_design_quota_matches_versions_and_falls_back() {
    let dinfo = info(&[
        (1, "同名", "hull_x", 1),
        (2, "同名", "hull_x", 2),
        (10, "防空舰", "hull_c", 1),
    ]);
    let q_any = quota("同名", "hull_x", 0, 1);
    assert_eq!(resolve_design_quota(&q_any, &dinfo), Some(2));
    let q_v1 = quota("同名", "hull_x", 1, 1);
    assert_eq!(resolve_design_quota(&q_v1, &dinfo), Some(1));
    let q_hull = quota("", "hull_c", 0, 1);
    assert_eq!(resolve_design_quota(&q_hull, &dinfo), Some(10));
    let q_name = quota("防空舰", "", 0, 1);
    assert_eq!(resolve_design_quota(&q_name, &dinfo), Some(10));
    let q_none = quota("没有", "none", 0, 1);
    assert!(resolve_design_quota(&q_none, &dinfo).is_none());

    let mut dinfo2 = dinfo.clone();
    dinfo2.insert(
        3,
        DesignInfo {
            name: "同名V1".into(),
            hull: "hull_v".into(),
            version: 1,
        },
    );
    dinfo2.insert(
        4,
        DesignInfo {
            name: "同名V2".into(),
            hull: "hull_v".into(),
            version: 2,
        },
    );
    let q_merge = quota("同名", "hull_v", 1, 1);
    let r = resolve_design_quota_mode(&q_merge, &dinfo2, true).unwrap();
    assert_eq!(r.representative, 4);
    assert_eq!(r.design_ids, vec![3, 4]);
    assert!(r.merged);
}
