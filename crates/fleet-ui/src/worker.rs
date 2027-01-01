// SPDX-License-Identifier: AGPL-3.0-only
//! 后台线程任务：存档加载、游戏数据重载、编队模拟、安全写盘。
//! 所有任务通过 mpsc 通道返回结果，并在完成时唤醒界面线程。

use fleet_core::plan::IdAssignment;
use fleet_core::{
    assign_ids, collect_player_pool, execute_write, simulate_with_options, DesignInfo, PlayerShip,
    SimulationResult, WriteOutcome,
};
use fleet_format::FleetPack;
use hoi4_data::{evaluate_designs, load_game_data, DesignEvaluation, GameData, LoadOptions};
use hoi4_save::write::ReorgSpec;
use hoi4_save::{index_save, MappedSave, SaveIndex};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Instant;

pub struct LoadedSave {
    pub path: PathBuf,
    pub mapped: Arc<MappedSave>,
    pub index: Arc<SaveIndex>,
    pub pool: Vec<PlayerShip>,
    pub pool_fleet_ids: Vec<i64>,
    pub pool_warnings: Vec<String>,
    pub player: String,
    pub available_tags: Vec<(String, usize)>,
    pub sha256: String,
    pub size: u64,
    pub index_ms: f64,
}

pub struct LoadedBundle {
    pub save: LoadedSave,
    pub data: Arc<GameData>,
    pub evals: Arc<Vec<DesignEvaluation>>,
    pub data_ms: f64,
    pub eval_ms: f64,
}

pub enum LoadMsg {
    Progress(String),
    Done(Box<Result<LoadedBundle, String>>),
}

pub fn spawn_load(
    save_path: PathBuf,
    player: String,
    opts: LoadOptions,
    cache_file: PathBuf,
    ctx: egui::Context,
) -> Receiver<LoadMsg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let send = |msg: LoadMsg| {
            let _ = tx.send(msg);
            ctx.request_repaint();
        };
        let result: Result<LoadedBundle, String> = (|| {
            send(LoadMsg::Progress("正在映射存档文件…".into()));
            let t0 = Instant::now();
            let mapped = MappedSave::open(&save_path).map_err(|e| format!("打开存档失败：{e}"))?;
            let data = mapped.as_slice();
            send(LoadMsg::Progress("正在索引舰队、设计与 type-61 ID…".into()));
            let index = index_save(data).map_err(|e| format!("解析存档索引失败：{e}"))?;
            let index_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let sha256 = fleet_format::sha256_hex(data).to_lowercase();
            let size = data.len() as u64;
            let (pool, pool_fleet_ids, pool_warnings) = collect_player_pool(&index, &player);
            // 执行流程：只评估当前玩家拥有的现役舰船所引用的设计（不含生产线 / 其他国家设计）
            let owned_design_ids: HashSet<i64> = pool.iter().map(|s| s.design_id).collect();
            let owned_designs: Vec<_> = index
                .designs
                .iter()
                .filter(|d| owned_design_ids.contains(&d.id))
                .cloned()
                .collect();
            let mut tag_counts: HashMap<String, usize> = HashMap::new();
            for f in &index.fleets {
                for tf in &f.task_forces {
                    if let Some(c) = &tf.logical_country {
                        *tag_counts.entry(c.clone()).or_insert(0) += tf.ships.len();
                    }
                }
            }
            let mut available_tags: Vec<(String, usize)> = tag_counts.into_iter().collect();
            available_tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

            send(LoadMsg::Progress(
                "正在读取游戏与已启用 mod 的船体/模块数据…".into(),
            ));
            let t1 = Instant::now();
            let game_data = load_game_data(&opts, Some(&cache_file));
            let data_ms = t1.elapsed().as_secs_f64() * 1000.0;

            send(LoadMsg::Progress(
                "正在计算玩家舰船设计的数值与平台分类…".into(),
            ));
            let t2 = Instant::now();
            let evals = evaluate_designs(&owned_designs, &game_data);
            let eval_ms = t2.elapsed().as_secs_f64() * 1000.0;

            Ok(LoadedBundle {
                save: LoadedSave {
                    path: save_path,
                    mapped: Arc::new(mapped),
                    index: Arc::new(index),
                    pool,
                    pool_fleet_ids,
                    pool_warnings,
                    player,
                    available_tags,
                    sha256,
                    size,
                    index_ms,
                },
                data: Arc::new(game_data),
                evals: Arc::new(evals),
                data_ms,
                eval_ms,
            })
        })();
        send(LoadMsg::Done(Box::new(result)));
    });
    rx
}

pub enum DataMsg {
    Progress(String),
    Done(Box<Result<DataOutcome, String>>),
}

pub struct DataOutcome {
    pub data: Arc<GameData>,
    pub evals: Arc<Vec<DesignEvaluation>>,
    pub data_ms: f64,
    pub eval_ms: f64,
}

pub fn spawn_reload_data(
    index: Arc<SaveIndex>,
    owned_ids: HashSet<i64>,
    opts: LoadOptions,
    cache_file: PathBuf,
    ctx: egui::Context,
) -> Receiver<DataMsg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let send = |msg: DataMsg| {
            let _ = tx.send(msg);
            ctx.request_repaint();
        };
        let result: Result<DataOutcome, String> = {
            send(DataMsg::Progress("正在读取游戏数据…".into()));
            let t1 = Instant::now();
            let data = load_game_data(&opts, Some(&cache_file));
            let data_ms = t1.elapsed().as_secs_f64() * 1000.0;
            send(DataMsg::Progress(
                "正在重新计算玩家舰船设计的数值与平台分类…".into(),
            ));
            let t2 = Instant::now();
            let owned_designs: Vec<_> = index
                .designs
                .iter()
                .filter(|d| owned_ids.contains(&d.id))
                .cloned()
                .collect();
            let evals = evaluate_designs(&owned_designs, &data);
            let eval_ms = t2.elapsed().as_secs_f64() * 1000.0;
            Ok(DataOutcome {
                data: Arc::new(data),
                evals: Arc::new(evals),
                data_ms,
                eval_ms,
            })
        };
        send(DataMsg::Done(Box::new(result)));
    });
    rx
}

pub struct SimInput {
    pub pool: Vec<PlayerShip>,
    pub evals: Arc<Vec<DesignEvaluation>>,
    pub design_info: Arc<HashMap<i64, DesignInfo>>,
    pub index: Arc<SaveIndex>,
    pub source_fleet_ids: Vec<i64>,
    pub merge_design_versions: bool,
}

pub struct SimOutcome {
    pub generation: u64,
    pub sim: SimulationResult,
    pub id_preview: Result<IdAssignment, String>,
    pub elapsed_ms: f64,
}

pub fn spawn_sim(
    input: Arc<SimInput>,
    pack: FleetPack,
    generation: u64,
    ctx: egui::Context,
) -> Receiver<SimOutcome> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let t = Instant::now();
        let sim = simulate_with_options(
            &pack,
            &input.pool,
            input.evals.as_slice(),
            input.design_info.as_ref(),
            input.merge_design_versions,
        );
        let id_preview = assign_ids(&input.index, &sim, &input.source_fleet_ids);
        let _ = tx.send(SimOutcome {
            generation,
            sim,
            id_preview,
            elapsed_ms: t.elapsed().as_secs_f64() * 1000.0,
        });
        ctx.request_repaint();
    });
    rx
}

pub fn spawn_write(
    mapped: Arc<MappedSave>,
    index: Arc<SaveIndex>,
    spec: ReorgSpec,
    source_path: PathBuf,
    dest_path: PathBuf,
    ctx: egui::Context,
) -> Receiver<Result<WriteOutcome, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let source = mapped.as_slice();
        let res = execute_write(source, &index, &spec, &source_path, &dest_path);
        let _ = tx.send(res);
        ctx.request_repaint();
    });
    rx
}
