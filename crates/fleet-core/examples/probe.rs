// SPDX-License-Identifier: AGPL-3.0-only
//! 开发探针：读取存档 + 游戏数据，输出玩家拥有的设计数值与舰队池模拟摘要。
use fleet_core::{collect_player_pool, simulate, DesignInfo};
use fleet_format::*;
use hoi4_data::*;
use hoi4_save::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let save = args
        .get(1)
        .cloned()
        .unwrap_or_else(|| r"C:\Users\ID532156\Documents\Paradox Interactive\Hearts of Iron IV\save games\GER_1938_09_07_05.hoi4".into());
    let game_root = PathBuf::from(
        std::env::var("HOI4_GAME_ROOT")
            .unwrap_or_else(|_| r"D:\Games\Hearts of Iron IV (2016)\Hearts of Iron IV".into()),
    );
    let user_dir = PathBuf::from(std::env::var("HOI4_USER_DIR").unwrap_or_else(|_| {
        r"C:\Users\ID532156\Documents\Paradox Interactive\Hearts of Iron IV".into()
    }));
    let t0 = std::time::Instant::now();
    let mapped = MappedSave::open(std::path::Path::new(&save)).expect("open save");
    let data = mapped.as_slice();
    let index = index_save(data).expect("index save");
    let t_idx = t0.elapsed();
    println!(
        "save {} bytes={} sha={} index={:?} fleets={} refs={} type61={} designs={} navy_id={}",
        save,
        data.len(),
        &fleet_format::sha256_hex(data)[..16],
        t_idx,
        index.fleets.len(),
        index.references.len(),
        index.type61_ids.len(),
        index.designs.len(),
        index.navy_id.value
    );
    let player = args.get(2).cloned().unwrap_or_else(|| "GER".into());
    let (pool, pool_fleets, warnings) = collect_player_pool(&index, &player);
    println!(
        "pool fleets={:?} ships={} warnings={:?}",
        pool_fleets,
        pool.len(),
        warnings
    );

    let gd = load_game_data(
        &LoadOptions {
            game_root,
            user_dir,
        },
        None,
    );
    println!(
        "game data: hulls={} modules={} files={} warnings={:?}",
        gd.hulls.len(),
        gd.modules.len(),
        gd.files.len(),
        gd.warnings
    );
    let owned_ids: HashSet<i64> = pool.iter().map(|s| s.design_id).collect();
    let owned_designs: Vec<_> = index
        .designs
        .iter()
        .filter(|d| owned_ids.contains(&d.id))
        .cloned()
        .collect();
    let evals = evaluate_designs(&owned_designs, &gd);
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
    let count_by_design: HashMap<i64, usize> = pool.iter().fold(HashMap::new(), |mut m, s| {
        *m.entry(s.design_id).or_insert(0) += 1;
        m
    });
    println!(
        "owned designs: {} (evaluated {})",
        owned_designs.len(),
        evals.len()
    );
    for e in &evals {
        let Some(cnt) = count_by_design.get(&e.design_id) else {
            continue;
        };
        let d = owned_designs.iter().find(|d| d.id == e.design_id).unwrap();
        let s = &e.stats;
        println!(
            "  #{} {} [{}] v{:?} n={} cost={:.0} aa={:.1} lg={:.1} hg={:.1} torp={:.1} sub={:.1} spd={:.1} armor={:.1} platform={:?} warn={:?}",
            e.design_id, d.name, d.hull, d.version, cnt,
            s.build_cost_ic(), s.anti_air_attack(), s.lg_attack(), s.hg_attack(),
            s.torpedo_attack(), s.sub_attack(), s.naval_speed(), s.armor_value(),
            e.platform.map(|p| p.label_zh()), e.warnings
        );
    }

    let pack = default_template();
    let sim = simulate(&pack, &pool, &evals, &design_info);
    println!(
        "simulate ok={} errors={:?} warnings={:?}",
        sim.is_ok(),
        sim.errors,
        sim.warnings
    );
    println!("battle={} reserve={}", sim.battle_ships, sim.reserve_ships);
    for fs in &sim.fleet_summaries {
        println!(
            "  summary {} requested={} tfs={} ships={} gaps={:?}",
            fs.name, fs.requested_squads, fs.task_forces, fs.ships, fs.gaps
        );
    }
    for f in &sim.fleets {
        println!("  planned {} {:?} tfs={}", f.name, f.kind, f.tfs.len());
        for tf in f.tfs.iter().take(3) {
            println!(
                "    TF {} ships={} designs={:?} mission={}/{}",
                tf.name,
                tf.ships.len(),
                tf.design_counts,
                tf.mission,
                tf.engagement_rule
            );
        }
    }
    let sim_merge = fleet_core::simulate_with_options(&pack, &pool, &evals, &design_info, true);
    println!(
        "merged versions: battle={} reserve={} summaries={:?}",
        sim_merge.battle_ships,
        sim_merge.reserve_ships,
        sim_merge
            .fleet_summaries
            .iter()
            .map(|s| (s.name.clone(), s.task_forces, s.ships, s.gaps.clone()))
            .collect::<Vec<_>>()
    );

    if let Some(out) = args.get(3) {
        let t3 = std::time::Instant::now();
        let assign = fleet_core::assign_ids(&index, &sim, &pool_fleets).expect("assign ids");
        println!(
            "ids new={:?} reused f={:?} tf={:?} navy {} -> {}",
            assign.new_ids,
            assign.reused_fleet_ids,
            assign.reused_tf_ids,
            assign.navy_id_before,
            assign.navy_id_after_preview
        );
        let outcome = fleet_core::execute_write(
            data,
            &index,
            &assign.spec,
            std::path::Path::new(&save),
            std::path::Path::new(out),
        )
        .expect("write");
        println!(
            "WROTE {} bytes={} sha={} time={:?} navy {} -> {} checks={:?}",
            outcome.path.display(),
            outcome.bytes,
            outcome.sha256,
            t3.elapsed(),
            outcome.report.navy_id_before,
            outcome.report.navy_id_after,
            outcome.validation.checks
        );
    }
}

fn quota(name: &str, hull: &str, count: u32) -> DesignQuota {
    DesignQuota {
        name: name.into(),
        hull: hull.into(),
        version: 0,
        count,
    }
}

pub fn default_template() -> FleetPack {
    let mut strike = FleetDef::battle("打击舰队", 10);
    strike.squads = vec![Squad::from_designs(vec![
        quota("现代航空母舰", "ship_hull_carrier_modern", 2),
        quota("现代战列舰", "ship_hull_heavy_modern", 2),
        quota("防空巡洋舰", "ship_hull_cruiser_4", 4),
        quota("轻炮巡洋舰", "ship_hull_cruiser_4", 4),
        quota("侦察巡洋舰", "ship_hull_cruiser_4", 2),
        quota("鱼雷驱逐舰", "ship_hull_light_4", 8),
        quota("反潜驱逐舰", "ship_hull_light_4", 8),
    ])];
    let mut raid = FleetDef::battle("破交舰队", 20);
    raid.squads = vec![Squad::from_designs(vec![
        quota("先进2型潜艇", "ship_hull_submarine_4", 3),
        quota("先进1型潜艇", "ship_hull_submarine_4", 6),
        quota("鱼雷驱逐舰", "ship_hull_light_4", 3),
    ])];
    let mut scout = FleetDef::battle("侦察巡逻舰队", 30);
    scout.mission = 1;
    scout.engagement_rule = 0;
    scout.tf_name_pattern = "{fleet}第{n}巡逻队".into();
    scout.squads =
        vec![Squad::from_designs(vec![quota("侦察巡洋舰", "ship_hull_cruiser_4", 10)]); 2];
    FleetPack {
        format_version: fleet_format::FORMAT_VERSION,
        name: "探针模板".into(),
        fleets: vec![strike, raid, scout, FleetDef::reserve("预备役舰队", 1000)],
        ..Default::default()
    }
}
