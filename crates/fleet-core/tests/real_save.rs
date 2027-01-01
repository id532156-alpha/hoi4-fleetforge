// SPDX-License-Identifier: AGPL-3.0-only
//! 真实存档回归测试（若本机缺少存档或游戏数据则自动跳过）。
//! 可通过环境变量 `HOI4_TEST_SAVE`、`HOI4_GAME_ROOT`、`HOI4_USER_DIR` 覆盖路径。

use fleet_core::{
    assign_ids, collect_player_pool, execute_write, simulate, simulate_with_options, DesignInfo,
};
use fleet_format::{DesignQuota, FleetDef, FleetPack, Squad};
use hoi4_data::{evaluate_designs, load_game_data, LoadOptions};
use hoi4_save::{index_save, MappedSave};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

fn default_save() -> PathBuf {
    PathBuf::from(
        r"C:\Users\ID532156\Documents\Paradox Interactive\Hearts of Iron IV\save games\GER_1938_09_07_05.hoi4",
    )
}

fn game_paths() -> LoadOptions {
    LoadOptions {
        game_root: PathBuf::from(
            std::env::var("HOI4_GAME_ROOT")
                .unwrap_or_else(|_| r"D:\Games\Hearts of Iron IV (2016)\Hearts of Iron IV".into()),
        ),
        user_dir: PathBuf::from(std::env::var("HOI4_USER_DIR").unwrap_or_else(|_| {
            r"C:\Users\ID532156\Documents\Paradox Interactive\Hearts of Iron IV".into()
        })),
    }
}

fn q(name: &str, hull: &str, count: u32) -> DesignQuota {
    DesignQuota {
        name: name.into(),
        hull: hull.into(),
        version: 0,
        count,
    }
}

/// 测试模板：每个小队 = 1 支特遣队（不自动重复）。侦察舰队显式定义 5 个小队，
/// 用于验证版本合并开关对可用舰船数量与编成结果的影响。
fn test_pack() -> FleetPack {
    let mut strike = FleetDef::battle("打击舰队", 10);
    strike.squads = vec![Squad::from_designs(vec![
        q("现代航空母舰", "ship_hull_carrier_modern", 2),
        q("现代战列舰", "ship_hull_heavy_modern", 2),
        q("防空巡洋舰", "ship_hull_cruiser_4", 4),
        q("轻炮巡洋舰", "ship_hull_cruiser_4", 4),
        q("侦察巡洋舰", "ship_hull_cruiser_4", 2),
        q("鱼雷驱逐舰", "ship_hull_light_4", 8),
        q("反潜驱逐舰", "ship_hull_light_4", 8),
    ])];
    let mut raid = FleetDef::battle("破交舰队", 20);
    raid.squads = vec![Squad::from_designs(vec![
        q("先进2型潜艇", "ship_hull_submarine_4", 3),
        q("先进1型潜艇", "ship_hull_submarine_4", 6),
        q("鱼雷驱逐舰", "ship_hull_light_4", 3),
    ])];
    let mut scout = FleetDef::battle("侦察巡逻舰队", 30);
    scout.mission = 1;
    scout.engagement_rule = 0;
    scout.tf_name_pattern = "{fleet}第{n}巡逻队".into();
    scout.squads =
        vec![Squad::from_designs(vec![q("侦察巡洋舰", "ship_hull_cruiser_4", 10)]); 5];
    let reserve = FleetDef::reserve("预备役舰队", 1000);
    FleetPack {
        format_version: fleet_format::FORMAT_VERSION,
        name: "测试模板".into(),
        fleets: vec![strike, raid, scout, reserve],
        ..Default::default()
    }
}

#[test]
fn real_1938_save_full_pipeline() {
    let save_path = std::env::var("HOI4_TEST_SAVE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| default_save());
    if !save_path.is_file() {
        eprintln!("跳过：未找到测试存档 {}", save_path.display());
        return;
    }
    let opts = game_paths();
    if !opts.game_root.join("common/units/equipment").exists() {
        eprintln!("跳过：未找到游戏数据目录 {}", opts.game_root.display());
        return;
    }
    let is_1938 = save_path
        .file_name()
        .map(|n| {
            n.to_string_lossy()
                .eq_ignore_ascii_case("GER_1938_09_07_05.hoi4")
        })
        .unwrap_or(false);

    let mapped = MappedSave::open(&save_path).expect("open save");
    let bytes = mapped.as_slice();
    let source_sha = fleet_format::sha256_hex(bytes).to_lowercase();
    let index = index_save(bytes).expect("index save");
    if is_1938 {
        assert_eq!(index.fleets.len(), 91);
        assert_eq!(index.references.len(), 91);
        assert_eq!(index.type61_ids.len(), 271);
        assert_eq!(index.designs.len(), 2551);
        assert_eq!(index.navy_id.value, 61475);
    }
    let (pool, fleet_ids, warnings) = collect_player_pool(&index, "GER");
    assert!(warnings.is_empty(), "warnings={warnings:?}");
    if is_1938 {
        assert_eq!(fleet_ids, vec![2078, 60000, 60236, 60241, 61474, 61475]);
        assert_eq!(pool.len(), 1014);
    }

    let gd = load_game_data(&opts, None);
    let owned_ids: HashSet<i64> = pool.iter().map(|s| s.design_id).collect();
    let owned_designs: Vec<_> = index
        .designs
        .iter()
        .filter(|d| owned_ids.contains(&d.id))
        .cloned()
        .collect();
    if is_1938 {
        assert_eq!(owned_designs.len(), 17, "只评估玩家拥有的现役舰船设计");
    }
    let evals = evaluate_designs(&owned_designs, &gd);
    let eval_map: HashMap<i64, _> = evals.iter().map(|e| (e.design_id, e)).collect();
    if is_1938 {
        let aa = &eval_map.get(&4625).unwrap().stats;
        assert!(
            (aa.anti_air_attack() - 49.4).abs() < 0.2,
            "aa={}",
            aa.anti_air_attack()
        );
        let dd = &eval_map.get(&4629).unwrap().stats;
        assert!(
            (dd.torpedo_attack() - 108.0).abs() < 0.2,
            "torp={}",
            dd.torpedo_attack()
        );
        let cv = &eval_map.get(&4620).unwrap().stats;
        assert!(
            (cv.build_cost_ic() - 18860.0).abs() < 5.0,
            "cost={}",
            cv.build_cost_ic()
        );
    }
    let design_info: HashMap<i64, DesignInfo> = owned_designs
        .iter()
        .map(|d| {
            (
                d.id,
                DesignInfo {
                    name: d.name.clone(),
                    hull: d.hull.clone(),
                    version: d.version.unwrap_or(0),
                },
            )
        })
        .collect();

    let pack = test_pack();
    assert!(pack.validate().is_empty());
    let sim = simulate(&pack, &pool, &evals, &design_info);
    assert!(sim.is_ok(), "errors={:?}", sim.errors);
    assert_eq!(sim.battle_ships + sim.reserve_ships, pool.len());
    assert!(
        !sim.warnings
            .iter()
            .any(|w| w.contains("未在当前玩家拥有的设计中找到")),
        "模板的设计描述符应全部匹配：{:?}",
        sim.warnings
    );
    if is_1938 {
        // 不合并版本：侦察巡洋舰只匹配最高版本设计 4752（36 艘）；打击舰队用掉 2 艘后剩 34 艘 →
        // 5 个侦察小队中 3 个编成（30 艘），第 4、5 个小队缺口
        assert_eq!(sim.battle_ships, 72);
        assert_eq!(sim.reserve_ships, 942);
        assert_eq!(sim.fleet_summaries.len(), 3);
        let strike = &sim.fleet_summaries[0];
        assert_eq!(strike.name, "打击舰队");
        assert_eq!(strike.requested_squads, 1);
        assert_eq!(strike.task_forces, 1);
        assert!(strike.gaps.is_empty());
        let raid = &sim.fleet_summaries[1];
        assert_eq!(raid.task_forces, 1);
        let scout = &sim.fleet_summaries[2];
        assert_eq!(scout.requested_squads, 5);
        assert_eq!(scout.task_forces, 3);
        assert_eq!(scout.gaps.len(), 2);
        assert_eq!(scout.gaps[0].squad, 4);
        assert_eq!(scout.gaps[0].available, 4);
        assert_eq!(scout.gaps[1].squad, 5);
        let strike_planned = sim
            .fleets
            .iter()
            .find(|f| f.kind == fleet_format::FleetKind::Battle && f.name == "打击舰队")
            .unwrap();
        assert_eq!(strike_planned.tfs.len(), 1, "不再自动重复生成特遣队");
        assert!(strike_planned.tfs[0]
            .ships
            .iter()
            .any(|s| s.design_id == 4752));
        assert!(!strike_planned.tfs[0]
            .ships
            .iter()
            .any(|s| s.design_id == 4624));
    }
    let sim2 = simulate(&pack, &pool, &evals, &design_info);
    assert_eq!(sim.battle_ships, sim2.battle_ships);
    assert_eq!(sim.reserve_ships, sim2.reserve_ships);
    assert_eq!(
        sim.fleets.iter().map(|f| f.tfs.len()).collect::<Vec<_>>(),
        sim2.fleets.iter().map(|f| f.tfs.len()).collect::<Vec<_>>()
    );

    // 开启“合并设计版本”后：同名同船体的不同版本视为同一设计
    let sim_merge = simulate_with_options(&pack, &pool, &evals, &design_info, true);
    assert!(sim_merge.is_ok(), "errors={:?}", sim_merge.errors);
    assert_eq!(sim_merge.battle_ships + sim_merge.reserve_ships, pool.len());
    if is_1938 {
        // 合并后侦察巡洋共 52 艘（4624 + 4752）；打击用 2 → 剩 50，5 个侦察小队全部编成
        assert_eq!(sim_merge.battle_ships, 92);
        assert_eq!(sim_merge.reserve_ships, 922);
        let scout = &sim_merge.fleet_summaries[2];
        assert_eq!(scout.requested_squads, 5);
        assert_eq!(scout.task_forces, 5);
        assert!(scout.gaps.is_empty());
        let scout_planned = sim_merge
            .fleets
            .iter()
            .find(|f| f.kind == fleet_format::FleetKind::Battle && f.name == "侦察巡逻舰队")
            .unwrap();
        let scout_designs: HashSet<i64> = scout_planned
            .tfs
            .iter()
            .flat_map(|tf| tf.ships.iter().map(|s| s.design_id))
            .collect();
        assert!(
            scout_designs.contains(&4624) && scout_designs.contains(&4752),
            "合并后应同时使用 4624 与 4752 两个版本：{scout_designs:?}"
        );
    }

    let assign = assign_ids(&index, &sim, &fleet_ids).expect("assign ids");
    assert!(assign.navy_id_after_preview >= index.navy_id.value);
    assert!(!assign.spec.target_fleets.is_empty());
    let max_new = assign.new_ids.iter().copied().max();
    if let Some(mx) = max_new {
        assert!(mx > *index.type61_ids.iter().next_back().unwrap());
        assert!(mx <= assign.navy_id_after_preview);
    }

    // 写盘到临时目录并用内置校验 + 重新索引核对；绝不覆盖原存档。
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let out_path = std::env::temp_dir().join(format!("fleetforge_test_{stamp}.hoi4"));
    let outcome =
        execute_write(bytes, &index, &assign.spec, &save_path, &out_path).expect("execute write");
    assert_eq!(outcome.source_sha256_before.to_lowercase(), source_sha);
    assert_eq!(outcome.source_sha256_after.to_lowercase(), source_sha);
    assert!(out_path.is_file());
    assert!(outcome.bytes > 0);
    assert_eq!(
        outcome.sha256.to_lowercase(),
        fleet_format::sha256_hex(&std::fs::read(&out_path).unwrap()).to_lowercase()
    );
    assert!(!outcome.validation.checks.is_empty());
    let out_bytes = std::fs::read(&out_path).unwrap();
    let out_index = index_save(&out_bytes).expect("reindex output");
    assert!(!out_index.duplicate_ship_ids);
    assert_eq!(
        out_index.navy_id.value,
        out_index
            .type61_ids
            .iter()
            .next_back()
            .copied()
            .unwrap()
            .max(index.navy_id.value)
    );
    for tf in &assign.spec.target_fleets {
        assert!(out_index.fleet(tf.id).is_some(), "缺少目标舰队 {}", tf.id);
        let f = out_index.fleet(tf.id).unwrap();
        let out_tf_ids: Vec<i64> = f.task_forces.iter().map(|t| t.task_force_id).collect();
        let want_tf_ids: Vec<i64> = tf.task_forces.iter().map(|t| t.id).collect();
        assert_eq!(out_tf_ids, want_tf_ids);
    }
    assert!(!fleet_core::plan::same_path(&save_path, &out_path));
    assert_eq!(
        fleet_format::sha256_hex(&std::fs::read(&save_path).unwrap()).to_lowercase(),
        source_sha
    );
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn rejects_writing_over_source() {
    let dir = std::env::temp_dir();
    let a = dir.join("ff_same_path_test.hoi4");
    let b = dir.join("ff_same_path_test.hoi4");
    assert!(fleet_core::plan::same_path(&a, &b));
}
