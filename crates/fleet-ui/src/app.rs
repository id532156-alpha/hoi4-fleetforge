// SPDX-License-Identifier: AGPL-3.0-only
//! 应用状态、后台任务轮询、主题切换与顶部/底部栏。

use crate::pages;
use crate::paths::{load_templates, AppPaths, Config, TemplateEntry};
use crate::theme;
use crate::widgets::col;
use crate::worker::{
    spawn_load, spawn_reload_data, spawn_sim, spawn_write, DataMsg, DataOutcome, LoadMsg,
    LoadedBundle, LoadedSave, SimInput, SimOutcome,
};
use eframe::egui::{self, RichText};
use egui_material3::{ColorRole, MaterialIcon, MaterialIconButton};
use fleet_core::plan::IdAssignment;
use fleet_core::{collect_player_pool, DesignInfo, SimulationResult, WriteOutcome};
use fleet_format::{export_pack_file, sanitize_filename, FleetDef, FleetPack};
use hoi4_data::{evaluate_designs, DesignEvaluation, GameData, LoadOptions};
use hoi4_save::write::ReorgSpec;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub until: f64,
}

#[derive(Debug, Clone)]
pub struct PendingImport {
    pub pack: FleetPack,
    pub source_path: Option<PathBuf>,
}

/// 现役编成页签的扁平化行（不读取耐久与位置）。
#[derive(Clone)]
pub enum ShipRow {
    Fleet {
        fleet_id: i64,
        name: String,
        tf_count: usize,
    },
    TaskForce {
        tf_id: i64,
        name: String,
        mission: i32,
        ships: usize,
    },
    Ship {
        game_id: i64,
        name: String,
        design_id: i64,
        design_name: String,
        definition: String,
    },
}

pub struct App {
    pub paths: AppPaths,
    pub config: Config,
    pub page_idx: usize,
    pub now: f64,

    // ---- 存档与游戏数据 ----
    pub save_path_input: String,
    pub player_tag_input: String,
    pub load_rx: Option<Receiver<LoadMsg>>,
    pub loading: bool,
    pub load_progress: String,
    pub load_err: Option<String>,
    pub loaded: Option<LoadedSave>,
    pub data: Option<Arc<GameData>>,
    pub evals: Arc<Vec<DesignEvaluation>>,
    pub eval_map: HashMap<i64, DesignEvaluation>,
    pub design_names: Arc<HashMap<i64, String>>,
    pub design_info: Arc<HashMap<i64, DesignInfo>>,
    pub design_counts: HashMap<i64, usize>,
    pub ship_rows: Vec<ShipRow>,
    pub data_rx: Option<Receiver<DataMsg>>,
    pub data_loading: bool,
    pub data_progress: String,
    pub data_times: (f64, f64),
    pub index_ms: f64,
    pub pool_warnings: Vec<String>,

    // ---- 舰船库 ----
    pub library_tab: usize,
    pub design_search: String,
    pub design_platform_filter: usize,
    pub ship_search: String,
    pub selected_design: Option<i64>,

    // ---- 模板与模拟 ----
    pub pack: FleetPack,
    pub selected_fleet: usize,
    pub templates: Vec<TemplateEntry>,
    pub template_pick: Option<usize>,
    pub share_fleet_idx: usize,
    pub pending_import: Option<PendingImport>,
    pub sim: Option<SimulationResult>,
    pub id_preview: Option<Result<IdAssignment, String>>,
    pub sim_rx: Option<Receiver<SimOutcome>>,
    pub sim_ctx: Option<Arc<SimInput>>,
    pub sim_inflight: Option<(u64, u64)>,
    pub sim_generation: u64,
    pub sim_done_version: u64,
    pub edit_version: u64,
    pub last_edit_time: f64,
    pub last_sim_ms: f64,

    // ---- 写入 ----
    pub dest_input: String,
    pub dest_auto: bool,
    pub last_auto_dest: String,
    pub writing: bool,
    pub write_rx: Option<Receiver<Result<WriteOutcome, String>>>,
    pub write_result: Option<Result<WriteOutcome, String>>,

    // ---- 通知与动画 ----
    pub toast: Option<Toast>,
    pub ripples: crate::ripple::RippleFx,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let paths = AppPaths::discover();
        let config = Config::load(&paths.config_file);
        let seed = theme::config_seed(config.dynamic_color, config.dynamic_seed.as_deref());
        theme::init(&cc.egui_ctx, &paths, config.dark_mode, seed);
        // 不再内置任何预设模板：初始为一个空白模板（1 个空白战斗小队 + 预备役舰队）
        let pack = FleetPack {
            format_version: fleet_format::FORMAT_VERSION,
            name: "我的舰队模板".into(),
            author: config.author.clone(),
            version: "1.0".into(),
            description: String::new(),
            fleets: vec![
                FleetDef::battle("新舰队", 10),
                FleetDef::reserve("预备役舰队", 1000),
            ],
        };
        let mut app = Self {
            save_path_input: config.last_save.clone(),
            player_tag_input: config.player_tag.clone(),
            paths,
            config,
            page_idx: 0,
            now: 0.0,
            load_rx: None,
            loading: false,
            load_progress: String::new(),
            load_err: None,
            loaded: None,
            data: None,
            evals: Arc::new(Vec::new()),
            eval_map: HashMap::new(),
            design_names: Arc::new(HashMap::new()),
            design_info: Arc::new(HashMap::new()),
            design_counts: HashMap::new(),
            ship_rows: Vec::new(),
            data_rx: None,
            data_loading: false,
            data_progress: String::new(),
            data_times: (0.0, 0.0),
            index_ms: 0.0,
            pool_warnings: Vec::new(),
            library_tab: 0,
            design_search: String::new(),
            design_platform_filter: 0,
            ship_search: String::new(),
            selected_design: None,
            pack,
            selected_fleet: 0,
            templates: Vec::new(),
            template_pick: None,
            share_fleet_idx: 0,
            pending_import: None,
            sim: None,
            id_preview: None,
            sim_rx: None,
            sim_ctx: None,
            sim_inflight: None,
            sim_generation: 0,
            sim_done_version: u64::MAX,
            edit_version: 0,
            last_edit_time: f64::NEG_INFINITY,
            last_sim_ms: 0.0,
            dest_input: String::new(),
            dest_auto: true,
            last_auto_dest: String::new(),
            writing: false,
            write_rx: None,
            write_result: None,
            toast: None,
            ripples: crate::ripple::RippleFx::new(),
        };
        app.refresh_templates();
        if !app.save_path_input.trim().is_empty()
            && std::path::Path::new(app.save_path_input.trim()).is_file()
        {
            let ctx = cc.egui_ctx.clone();
            app.start_load(&ctx);
        }
        app
    }

    pub fn refresh_templates(&mut self) {
        self.templates = load_templates(&self.paths);
    }

    pub fn toast(&mut self, text: impl Into<String>, kind: ToastKind, now: f64) {
        self.toast = Some(Toast {
            text: text.into(),
            kind,
            until: now + 5.5,
        });
    }

    pub fn now_of(ui: &egui::Ui) -> f64 {
        ui.input(|i| i.time)
    }

    // ------------------------------------------------------------------
    // 后台任务
    // ------------------------------------------------------------------

    pub fn start_load(&mut self, ctx: &egui::Context) {
        let raw = self.save_path_input.trim().trim_matches('"').to_string();
        let path = PathBuf::from(&raw);
        if !path.is_file() {
            self.load_err = Some(format!("找不到存档文件：{}", path.display()));
            self.toast("找不到所选存档文件", ToastKind::Error, self.now);
            return;
        }
        let player = if self.player_tag_input.trim().is_empty() {
            self.config.player_tag.clone()
        } else {
            self.player_tag_input.trim().to_uppercase()
        };
        self.config.player_tag = player.clone();
        self.config.last_save = raw.clone();
        self.config.save(&self.paths.config_file);
        self.save_path_input = raw;
        self.player_tag_input = player.clone();
        self.loading = true;
        self.load_err = None;
        self.load_progress = "准备读取存档…".into();
        self.write_result = None;
        self.pending_import = None;
        let opts = LoadOptions {
            game_root: PathBuf::from(self.config.game_root.trim()),
            user_dir: PathBuf::from(self.config.user_dir.trim()),
        };
        self.load_rx = Some(spawn_load(
            path,
            player,
            opts,
            self.paths.cache_file.clone(),
            ctx.clone(),
        ));
    }

    pub fn start_reload_data(&mut self, ctx: &egui::Context, clear_cache: bool) {
        let Some(loaded) = &self.loaded else {
            self.toast("请先读取存档", ToastKind::Info, self.now);
            return;
        };
        if clear_cache {
            let _ = std::fs::remove_file(&self.paths.cache_file);
        }
        self.config.save(&self.paths.config_file);
        self.data_loading = true;
        self.data_progress = "准备重新读取游戏数据…".into();
        let owned_ids: HashSet<i64> = loaded.pool.iter().map(|s| s.design_id).collect();
        let opts = LoadOptions {
            game_root: PathBuf::from(self.config.game_root.trim()),
            user_dir: PathBuf::from(self.config.user_dir.trim()),
        };
        self.data_rx = Some(spawn_reload_data(
            loaded.index.clone(),
            owned_ids,
            opts,
            self.paths.cache_file.clone(),
            ctx.clone(),
        ));
    }

    fn update_design_counts(&mut self) {
        let mut counts: HashMap<i64, usize> = HashMap::new();
        if let Some(loaded) = &self.loaded {
            for s in &loaded.pool {
                *counts.entry(s.design_id).or_insert(0) += 1;
            }
        }
        self.design_counts = counts;
    }

    fn rebuild_ship_tree(&mut self) {
        let mut rows = Vec::new();
        if let Some(loaded) = &self.loaded {
            for fid in &loaded.pool_fleet_ids {
                let Some(f) = loaded.index.fleets.iter().find(|f| f.fleet_id == *fid) else {
                    continue;
                };
                rows.push(ShipRow::Fleet {
                    fleet_id: f.fleet_id,
                    name: f.name.clone(),
                    tf_count: f.task_forces.len(),
                });
                for tf in &f.task_forces {
                    rows.push(ShipRow::TaskForce {
                        tf_id: tf.task_force_id,
                        name: tf.name.clone(),
                        mission: tf.mission.unwrap_or(0) as i32,
                        ships: tf.ships.len(),
                    });
                    for s in &tf.ships {
                        rows.push(ShipRow::Ship {
                            game_id: s.game_id,
                            name: s.name.clone().unwrap_or_else(|| "未命名舰船".into()),
                            design_id: s.design_id,
                            design_name: self
                                .design_names
                                .get(&s.design_id)
                                .cloned()
                                .unwrap_or_else(|| format!("设计 #{}", s.design_id)),
                            definition: s.definition.clone(),
                        });
                    }
                }
            }
        }
        self.ship_rows = rows;
    }

    fn rebuild_sim_ctx(&mut self) {
        let design_info: Arc<HashMap<i64, DesignInfo>> = match &self.loaded {
            Some(loaded) => {
                let owned_ids: HashSet<i64> = loaded.pool.iter().map(|s| s.design_id).collect();
                Arc::new(
                    loaded
                        .index
                        .designs
                        .iter()
                        .filter(|d| owned_ids.contains(&d.id))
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
                        .collect(),
                )
            }
            None => Arc::new(HashMap::new()),
        };
        self.design_info = design_info.clone();
        self.sim_ctx = match (&self.loaded, self.data.as_ref()) {
            (Some(loaded), Some(_)) => Some(Arc::new(SimInput {
                pool: loaded.pool.clone(),
                evals: self.evals.clone(),
                design_info,
                index: loaded.index.clone(),
                source_fleet_ids: loaded.pool_fleet_ids.clone(),
                merge_design_versions: self.config.merge_design_versions,
            })),
            _ => None,
        };
        self.sim_generation += 1;
        self.sim = None;
        self.id_preview = None;
        self.edit_version += 1;
        self.last_edit_time = f64::NEG_INFINITY;
    }

    fn apply_load(&mut self, result: Result<LoadedBundle, String>, ctx: &egui::Context) {
        match result {
            Ok(bundle) => {
                let LoadedBundle {
                    save,
                    data,
                    evals,
                    data_ms,
                    eval_ms,
                } = bundle;
                self.design_names = Arc::new(
                    save.index
                        .designs
                        .iter()
                        .map(|d| (d.id, d.name.clone()))
                        .collect(),
                );
                self.eval_map = evals.iter().map(|e| (e.design_id, e.clone())).collect();
                self.index_ms = save.index_ms;
                self.data_times = (data_ms, eval_ms);
                self.data = Some(data);
                self.evals = evals;
                self.pool_warnings = save.pool_warnings.clone();
                self.save_path_input = save.path.to_string_lossy().into_owned();
                self.player_tag_input = save.player.clone();
                self.config.player_tag = save.player.clone();
                self.config.last_save = self.save_path_input.clone();
                self.config.save(&self.paths.config_file);
                self.loaded = Some(save);
                self.update_design_counts();
                self.rebuild_ship_tree();
                self.suggest_dest();
                self.rebuild_sim_ctx();
                self.selected_design = None;
                self.write_result = None;
                let text: String = if self
                    .loaded
                    .as_ref()
                    .map(|l| l.pool.is_empty())
                    .unwrap_or(false)
                {
                    "存档读取完成，但该国家/标签没有可整编的现役舰船；可在“存档”页切换玩家标签"
                        .into()
                } else {
                    "存档与游戏数据读取完成".into()
                };
                let kind = if self
                    .loaded
                    .as_ref()
                    .map(|l| l.pool.is_empty())
                    .unwrap_or(false)
                {
                    ToastKind::Info
                } else {
                    ToastKind::Success
                };
                self.toast(text, kind, self.now);
                ctx.request_repaint();
            }
            Err(e) => {
                self.load_err = Some(e.clone());
                self.toast(format!("读取失败：{e}"), ToastKind::Error, self.now);
            }
        }
    }

    pub fn apply_player_tag(&mut self, tag: String, ctx: &egui::Context) {
        let tag = tag.trim().to_uppercase();
        if tag.is_empty() {
            return;
        }
        self.config.player_tag = tag.clone();
        self.config.save(&self.paths.config_file);
        self.player_tag_input = tag.clone();
        if let Some(loaded) = self.loaded.as_mut() {
            let (pool, fids, warns) = collect_player_pool(&loaded.index, &tag);
            loaded.pool = pool;
            loaded.pool_fleet_ids = fids;
            loaded.pool_warnings = warns;
            loaded.player = tag.clone();
        }
        // 只评估新标签玩家拥有的现役舰船设计（设计库随标签切换）
        let (new_evals, new_eval_map) = {
            let owned_designs: Vec<_> = match (&self.loaded, self.data.as_ref()) {
                (Some(loaded), Some(_)) => {
                    let owned_ids: HashSet<i64> = loaded.pool.iter().map(|s| s.design_id).collect();
                    loaded
                        .index
                        .designs
                        .iter()
                        .filter(|d| owned_ids.contains(&d.id))
                        .cloned()
                        .collect()
                }
                _ => Vec::new(),
            };
            if let Some(data) = self.data.as_ref() {
                let evals = evaluate_designs(&owned_designs, data.as_ref());
                let map = evals.iter().map(|e| (e.design_id, e.clone())).collect();
                (evals, map)
            } else {
                (Vec::new(), HashMap::new())
            }
        };
        self.evals = Arc::new(new_evals);
        self.eval_map = new_eval_map;
        self.selected_design = None;
        self.pool_warnings = self
            .loaded
            .as_ref()
            .map(|l| l.pool_warnings.clone())
            .unwrap_or_default();
        self.update_design_counts();
        self.rebuild_ship_tree();
        self.rebuild_sim_ctx();
        self.toast(format!("已切换玩家标签：{tag}"), ToastKind::Info, self.now);
        ctx.request_repaint();
    }

    fn apply_data_outcome(&mut self, outcome: DataOutcome, ctx: &egui::Context) {
        self.data_times = (outcome.data_ms, outcome.eval_ms);
        self.eval_map = outcome
            .evals
            .iter()
            .map(|e| (e.design_id, e.clone()))
            .collect();
        self.data = Some(outcome.data);
        self.evals = outcome.evals;
        self.rebuild_sim_ctx();
        self.toast("游戏数据已重新加载并重新评分", ToastKind::Success, self.now);
        ctx.request_repaint();
    }

    fn start_sim(&mut self, ctx: &egui::Context) {
        let Some(input) = self.sim_ctx.clone() else {
            return;
        };
        self.sim_generation += 1;
        let generation = self.sim_generation;
        let pack = self.pack.clone();
        self.sim_inflight = Some((generation, self.edit_version));
        self.sim_rx = Some(spawn_sim(input, pack, generation, ctx.clone()));
    }

    fn trigger_sim_if_due(&mut self, ctx: &egui::Context, now: f64) {
        if self.sim_inflight.is_some() || self.sim_ctx.is_none() {
            return;
        }
        if self.sim_done_version == self.edit_version {
            return;
        }
        if now - self.last_edit_time < 0.10 {
            ctx.request_repaint_after(Duration::from_millis(120));
            return;
        }
        self.start_sim(ctx);
    }

    /// 模板/覆盖发生修改：标记需要重新模拟（100ms 去抖）。
    /// 当前模拟结果是否与最新模板/覆盖一致（无进行中的模拟且版本相同）。
    pub fn sim_is_current(&self) -> bool {
        self.sim_inflight.is_none()
            && self.sim_done_version == self.edit_version
            && self.sim_ctx.is_some()
    }

    /// 当前启用的动态取色种子（开关关闭或无效时返回 None → 使用默认蓝色）。
    pub fn current_seed(&self) -> Option<egui::Color32> {
        theme::config_seed(
            self.config.dynamic_color,
            self.config.dynamic_seed.as_deref(),
        )
    }

    /// 当前界面展示的“设计数量”：开启版本归并时按同名同船体分组计数。
    pub fn displayed_design_count(&self) -> usize {
        if self.config.merge_design_versions {
            let mut keys: HashSet<String> = HashSet::new();
            if let Some(loaded) = &self.loaded {
                for d in &loaded.index.designs {
                    if self.design_counts.get(&d.id).copied().unwrap_or(0) > 0 {
                        keys.insert(fleet_core::design_group_key(&d.name, &d.hull));
                    }
                }
            }
            keys.len()
        } else {
            self.design_counts.len()
        }
    }

    /// 设置页切换“合并设计版本”后调用：保存配置并让模拟上下文使用新开关重新模拟。
    pub fn on_merge_design_changed(&mut self, ctx: &egui::Context, now: f64) {
        self.config.save(&self.paths.config_file);
        self.rebuild_sim_ctx();
        let state = if self.config.merge_design_versions {
            "已开启：同一设计的不同版本视为同一设计"
        } else {
            "已关闭：不同版本按独立设计处理"
        };
        self.toast(state, ToastKind::Info, now);
        ctx.request_repaint();
    }

    pub fn mark_edited(&mut self, ctx: &egui::Context, now: f64) {
        self.edit_version = self.edit_version.wrapping_add(1);
        self.last_edit_time = now;
        ctx.request_repaint_after(Duration::from_millis(140));
    }

    pub fn poll_tasks(&mut self, ctx: &egui::Context, now: f64) {
        // 读取存档
        if let Some(rx) = self.load_rx.take() {
            let mut keep = true;
            let mut done: Option<Result<LoadedBundle, String>> = None;
            loop {
                match rx.try_recv() {
                    Ok(LoadMsg::Progress(p)) => self.load_progress = p,
                    Ok(LoadMsg::Done(res)) => {
                        keep = false;
                        done = Some(*res);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        keep = false;
                        self.loading = false;
                        self.load_err = Some("读取线程意外退出".into());
                        break;
                    }
                }
            }
            if keep {
                self.load_rx = Some(rx);
            } else {
                self.loading = false;
                if let Some(res) = done {
                    self.apply_load(res, ctx);
                }
            }
        }

        // 重载游戏数据
        if let Some(rx) = self.data_rx.take() {
            let mut keep = true;
            let mut done: Option<Result<DataOutcome, String>> = None;
            loop {
                match rx.try_recv() {
                    Ok(DataMsg::Progress(p)) => self.data_progress = p,
                    Ok(DataMsg::Done(res)) => {
                        keep = false;
                        done = Some(*res);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        keep = false;
                        self.data_loading = false;
                        self.data_progress = "游戏数据读取线程意外退出".into();
                        break;
                    }
                }
            }
            if keep {
                self.data_rx = Some(rx);
            } else {
                self.data_loading = false;
                match done {
                    Some(Ok(out)) => self.apply_data_outcome(out, ctx),
                    Some(Err(e)) => {
                        self.toast(format!("重载游戏数据失败：{e}"), ToastKind::Error, now)
                    }
                    None => {}
                }
            }
        }

        // 模拟
        if let Some(rx) = self.sim_rx.take() {
            match rx.try_recv() {
                Ok(out) => {
                    let inflight = self.sim_inflight.take();
                    if let Some((gen, ev)) = inflight {
                        if gen == out.generation
                            && gen == self.sim_generation
                            && ev == self.edit_version
                        {
                            self.sim = Some(out.sim);
                            self.id_preview = Some(out.id_preview);
                            self.last_sim_ms = out.elapsed_ms;
                            self.sim_done_version = ev;
                        }
                    }
                }
                Err(TryRecvError::Empty) => {
                    self.sim_rx = Some(rx);
                }
                Err(TryRecvError::Disconnected) => {
                    self.sim_inflight = None;
                }
            }
        }

        // 写盘
        if let Some(rx) = self.write_rx.take() {
            match rx.try_recv() {
                Ok(res) => {
                    self.writing = false;
                    match &res {
                        Ok(out) => {
                            let msg = format!("新存档已写入并通过全部校验：{}", out.path.display());
                            self.write_result = Some(res);
                            self.toast(msg, ToastKind::Success, now);
                        }
                        Err(e) => {
                            let msg = format!("写入失败：{e}");
                            self.write_result = Some(res);
                            self.toast(msg, ToastKind::Error, now);
                        }
                    }
                }
                Err(TryRecvError::Empty) => {
                    self.write_rx = Some(rx);
                }
                Err(TryRecvError::Disconnected) => {
                    self.writing = false;
                    self.write_result = Some(Err("写入线程意外退出".into()));
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // 输出路径与写入
    // ------------------------------------------------------------------

    pub fn suggest_dest(&mut self) {
        let Some(loaded) = &self.loaded else { return };
        let stem = loaded
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "save".into());
        let parent = loaded
            .path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        let mut candidate = parent.join(format!("{stem}_fleetforge.hoi4"));
        let mut n = 2;
        while candidate.exists() || candidate == loaded.path {
            candidate = parent.join(format!("{stem}_fleetforge_{n}.hoi4"));
            n += 1;
        }
        let s = candidate.to_string_lossy().into_owned();
        self.dest_input = s.clone();
        self.last_auto_dest = s;
        self.dest_auto = true;
    }

    pub fn start_write(&mut self, ctx: &egui::Context) {
        if self.writing {
            return;
        }
        let Some(loaded) = &self.loaded else {
            self.toast("请先读取存档", ToastKind::Info, self.now);
            return;
        };
        let Some(preview) = &self.id_preview else {
            self.toast("模拟结果尚未就绪", ToastKind::Info, self.now);
            return;
        };
        let spec: ReorgSpec = match preview {
            Ok(a) => a.spec.clone(),
            Err(e) => {
                self.toast(format!("无法分配 ID：{e}"), ToastKind::Error, self.now);
                return;
            }
        };
        let dest = PathBuf::from(self.dest_input.trim().trim_matches('"'));
        if dest.as_os_str().is_empty() {
            self.toast("请指定输出存档路径", ToastKind::Error, self.now);
            return;
        }
        if fleet_core::plan::same_path(&loaded.path, &dest) {
            self.toast(
                "输出路径不能与原存档相同（原存档永不覆盖）",
                ToastKind::Error,
                self.now,
            );
            return;
        }
        self.config.last_save = loaded.path.to_string_lossy().into_owned();
        self.config.save(&self.paths.config_file);
        self.writing = true;
        self.write_result = None;
        self.write_rx = Some(spawn_write(
            loaded.mapped.clone(),
            loaded.index.clone(),
            spec,
            loaded.path.clone(),
            dest,
            ctx.clone(),
        ));
    }

    // ------------------------------------------------------------------
    // 模板库
    // ------------------------------------------------------------------

    pub fn load_template_entry(&mut self, idx: usize, ctx: &egui::Context, now: f64) {
        let Some(entry) = self.templates.get(idx).cloned() else {
            return;
        };
        match entry.pack {
            Some(pack) => {
                self.pack = pack;
                self.selected_fleet = 0;
                self.share_fleet_idx = 0;
                self.pending_import = None;
                self.mark_edited(ctx, now);
                self.toast(
                    format!("已载入模板：{}", entry.name),
                    ToastKind::Success,
                    now,
                );
            }
            None => {
                self.toast(
                    format!(
                        "模板 {} 无法读取：{}",
                        entry.name,
                        entry.error.unwrap_or_else(|| "未知错误".into())
                    ),
                    ToastKind::Error,
                    now,
                );
            }
        }
    }

    pub fn save_current_to_library(&mut self, ctx: &egui::Context, now: f64) {
        let errs = self.pack.validate();
        if !errs.is_empty() {
            self.toast(
                format!("模板无效：{}", errs.join("；")),
                ToastKind::Error,
                now,
            );
            return;
        }
        let file = format!(
            "{}.{}",
            sanitize_filename(&self.pack.name, "我的模板"),
            fleet_format::PACK_EXT
        );
        let path = self.paths.templates.join(file);
        match export_pack_file(&self.pack, &path) {
            Ok(()) => {
                self.refresh_templates();
                self.toast(
                    format!("已保存到我的模板库：{}", path.display()),
                    ToastKind::Success,
                    now,
                );
                let _ = ctx;
            }
            Err(e) => self.toast(format!("保存模板失败：{e}"), ToastKind::Error, now),
        }
    }

    pub fn delete_user_template(&mut self, idx: usize, now: f64) {
        let Some(entry) = self.templates.get(idx).cloned() else {
            return;
        };
        match std::fs::remove_file(&entry.path) {
            Ok(()) => {
                self.refresh_templates();
                self.toast(format!("已删除模板：{}", entry.name), ToastKind::Info, now);
            }
            Err(e) => self.toast(format!("删除失败：{e}"), ToastKind::Error, now),
        }
    }

    pub fn new_blank_template(&mut self, ctx: &egui::Context, now: f64) {
        let mut strike = FleetDef::battle("新舰队", 10);
        // 若已读取存档，默认选中玩家拥有的第一个现役舰艇设计（按现役数量优先）
        let mut candidates: Vec<(usize, i64, String, String, i64)> = Vec::new();
        if let Some(loaded) = &self.loaded {
            for d in &loaded.index.designs {
                let count = self.design_counts.get(&d.id).copied().unwrap_or(0);
                if count > 0 {
                    candidates.push((
                        count,
                        d.id,
                        d.name.clone(),
                        d.hull.clone(),
                        d.version.unwrap_or(0),
                    ));
                }
            }
        }
        candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let squad = if let Some((_, _, name, hull, version)) = candidates.into_iter().next() {
            fleet_format::Squad::from_designs(vec![fleet_format::DesignQuota {
                name,
                hull,
                version,
                count: 4,
            }])
        } else {
            fleet_format::Squad::default()
        };
        strike.squads = vec![squad];
        let reserve = FleetDef::reserve("预备役舰队", 1000);
        self.pack = FleetPack {
            format_version: fleet_format::FORMAT_VERSION,
            name: "自定义模板".into(),
            author: self.config.author.clone(),
            version: "1.0".into(),
            description: String::new(),
            fleets: vec![strike, reserve],
        };
        self.selected_fleet = 0;
        self.share_fleet_idx = 0;
        self.mark_edited(ctx, now);
        self.toast("已新建空白模板", ToastKind::Info, now);
    }

    // ------------------------------------------------------------------
    // 渲染
    // ------------------------------------------------------------------

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("ff_topbar")
            .frame(
                egui::Frame::new()
                    .fill(col(&ctx, ColorRole::SurfaceContainer))
                    .inner_margin(egui::Margin::symmetric(16, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        MaterialIcon::new("anchor")
                            .size(26.0)
                            .color(col(&ctx, ColorRole::Primary)),
                    );
                    ui.label(
                        RichText::new("HOI4 FleetForge")
                            .size(17.0)
                            .strong()
                            .color(col(&ctx, ColorRole::OnSurface)),
                    );
                    ui.add_space(18.0);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (i, (icon, label)) in [
                        ("folder_open", "存档"),
                        ("dashboard", "编成工作台"),
                        ("ios_share", "分享与导入"),
                        ("save", "模拟与写入"),
                        ("settings", "设置"),
                    ]
                    .iter()
                    .enumerate()
                    {
                        if crate::widgets::nav_item(ui, self.page_idx == i, icon, label) {
                            self.page_idx = i;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let icon = if self.config.dark_mode {
                            "light_mode"
                        } else {
                            "dark_mode"
                        };
                        if ui
                            .add(MaterialIconButton::filled(icon))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("切换亮色 / 暗色主题")
                            .clicked()
                        {
                            self.config.dark_mode = !self.config.dark_mode;
                            self.config.save(&self.paths.config_file);
                            let seed = theme::config_seed(
                                self.config.dynamic_color,
                                self.config.dynamic_seed.as_deref(),
                            );
                            theme::apply_mode(&ctx, self.config.dark_mode, seed);
                        }
                        ui.add_space(6.0);
                        if self.loaded.is_some() {
                            egui::Frame::new()
                                .fill(col(&ctx, ColorRole::SecondaryContainer))
                                .corner_radius(egui::CornerRadius::same(99))
                                .inner_margin(egui::Margin::symmetric(10, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} 艘现役舰船",
                                            self.loaded.as_ref().map(|l| l.pool.len()).unwrap_or(0)
                                        ))
                                        .size(12.0)
                                        .color(col(&ctx, ColorRole::OnSecondaryContainer)),
                                    );
                                });
                        }
                    });
                });
            });
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::Panel::bottom("ff_statusbar")
            .frame(
                egui::Frame::new()
                    .fill(col(&ctx, ColorRole::SurfaceContainerLow))
                    .inner_margin(egui::Margin::symmetric(14, 5)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(l) = &self.loaded {
                        ui.label(
                            RichText::new(format!(
                                "存档：{} · 玩家 {} · 舰队 {} 支 · 玩家设计 {} 个",
                                l.path
                                    .file_name()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_default(),
                                l.player,
                                l.pool_fleet_ids.len(),
                                self.displayed_design_count()
                            ))
                            .size(11.5)
                            .color(col(&ctx, ColorRole::OnSurfaceVariant)),
                        );
                    } else {
                        ui.label(
                            RichText::new("尚未读取存档")
                                .size(11.5)
                                .color(col(&ctx, ColorRole::OnSurfaceVariant)),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(d) = &self.data {
                            ui.label(
                                RichText::new(format!(
                                    "游戏数据：船体 {} / 模块 {} · mod {} 个 · 设计评估 {:.0} ms · 模拟 {:.0} ms",
                                    d.hulls.len(),
                                    d.modules.len(),
                                    d.mod_roots.len(),
                                    self.data_times.1,
                                    self.last_sim_ms
                                ))
                                .size(11.5)
                                .color(col(&ctx, ColorRole::OnSurfaceVariant)),
                            );
                        }
                    });
                });
            });
    }

    fn toast_overlay(&mut self, ctx: &egui::Context, now: f64) {
        let Some(toast) = self.toast.clone() else {
            return;
        };
        if now >= toast.until {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(200));
        let (bg, fg, icon) = match toast.kind {
            ToastKind::Info => (
                col(ctx, ColorRole::InverseSurface),
                col(ctx, ColorRole::InverseOnSurface),
                "info",
            ),
            ToastKind::Success => (
                col(ctx, ColorRole::Primary),
                col(ctx, ColorRole::OnPrimary),
                "check_circle",
            ),
            ToastKind::Error => (
                col(ctx, ColorRole::Error),
                col(ctx, ColorRole::OnError),
                "error",
            ),
        };
        egui::Area::new(egui::Id::unique("ff_toast"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -46.0])
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(bg)
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(MaterialIcon::new(icon).size(18.0).color(fg));
                            ui.label(RichText::new(&toast.text).size(13.0).color(fg));
                        });
                    });
            });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ui.input(|i| i.time);
        self.now = now;
        self.poll_tasks(&ctx, now);
        self.trigger_sim_if_due(&ctx, now);
        theme::refresh_background(&ctx);
        self.top_bar(ui);
        self.bottom_bar(ui);

        match self.page_idx {
            0 => {
                egui::CentralPanel::default().show(ui, |ui| {
                    pages::save_page::ui(self, ui);
                });
            }
            1 => {
                egui::Panel::left("ff_library")
                    .resizable(true)
                    .default_size(360.0)
                    .size_range(egui::Rangef::new(280.0, 460.0))
                    .frame(
                        egui::Frame::new()
                            .fill(col(&ctx, ColorRole::SurfaceContainerLow))
                            .inner_margin(egui::Margin::same(12)),
                    )
                    .show(ui, |ui| {
                        pages::workbench::library_panel(self, ui);
                    });
                egui::Panel::right("ff_planning")
                    .resizable(true)
                    .default_size(370.0)
                    .size_range(egui::Rangef::new(300.0, 560.0))
                    .frame(
                        egui::Frame::new()
                            .fill(col(&ctx, ColorRole::SurfaceContainerLow))
                            .inner_margin(egui::Margin::same(12)),
                    )
                    .show(ui, |ui| {
                        pages::workbench::planning_panel(self, ui);
                    });
                egui::CentralPanel::default().show(ui, |ui| {
                    pages::workbench::designer_panel(self, ui);
                });
            }
            2 => {
                egui::CentralPanel::default().show(ui, |ui| {
                    pages::share_page::ui(self, ui);
                });
            }
            3 => {
                egui::CentralPanel::default().show(ui, |ui| {
                    pages::write_page::ui(self, ui);
                });
            }
            _ => {
                egui::CentralPanel::default().show(ui, |ui| {
                    pages::settings_page::ui(self, ui);
                });
            }
        }

        self.ripples.update(&ctx, now);
        self.toast_overlay(&ctx, now);
    }
}
