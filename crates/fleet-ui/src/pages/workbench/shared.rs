// SPDX-License-Identifier: AGPL-3.0-only
//! 编成工作台共享辅助：设计查找、设计预览、版本归并后的设计选项与描述符解析。

use crate::app::App;
use crate::widgets::*;
use eframe::egui;
use egui_material3::MaterialButton;
use fleet_core::{base_design_name, design_group_key};
use fleet_format::platform::Platform;
use fleet_format::{DesignQuota, FleetKind};
use hoi4_data::ShipStats;
use hoi4_save::SaveDesign;
use std::collections::{BTreeMap, HashMap};

pub(super) const DESIGN_ROW_H: f32 = 88.0;
pub(super) const SHIP_ROW_H: f32 = 28.0;

pub fn find_design(app: &App, id: i64) -> Option<&SaveDesign> {
    app.loaded
        .as_ref()
        .and_then(|l| l.index.designs.iter().find(|d| d.id == id))
}

pub fn stats_line(s: &ShipStats) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (label, v) in [
        ("防空", s.anti_air_attack()),
        ("轻炮", s.lg_attack()),
        ("重炮", s.hg_attack()),
        ("鱼雷", s.torpedo_attack()),
        ("反潜", s.sub_attack()),
    ] {
        if v.abs() >= 0.05 {
            parts.push(format!("{label} {}", fmt_num(v)));
        }
    }
    parts.push(format!("航速 {}", fmt_num(s.naval_speed())));
    parts.push(format!("造价 {}", fmt_num(s.build_cost_ic())));
    parts.join(" · ")
}

pub fn mission_label(m: i32) -> &'static str {
    match m {
        0 => "0 · 打击 / 破交",
        1 => "1 · 巡逻 / 侦察",
        8 => "8 · 预备役",
        _ => "自定义",
    }
}

pub(super) fn placeholder(
    app: &mut App,
    ui: &mut egui::Ui,
    _ctx: &egui::Context,
    title: &str,
    text: &str,
) {
    card(ui, |ui| {
        section_title(ui, title);
        ui.add_space(4.0);
        body(ui, text);
        ui.add_space(8.0);
        if ui.add(MaterialButton::filled("前往“存档”页")).clicked() {
            app.page_idx = 0;
        }
    });
}

#[derive(Clone)]
pub(super) struct PreviewDesign {
    pub(super) design_id: i64,
    pub(super) name: String,
    pub(super) version: Option<i64>,
    pub(super) hull: String,
    pub(super) obsolete: bool,
    pub(super) stats: ShipStats,
    pub(super) platform: Option<Platform>,
    pub(super) active_count: usize,
    pub(super) assigned_count: usize,
    pub(super) merged_versions: usize,
}

#[derive(Clone, Default)]
pub(super) struct SquadPreview {
    pub(super) designs: Vec<PreviewDesign>,
    pub(super) total: usize,
    pub(super) has_tf: bool,
    pub(super) tf_name: String,
    pub(super) tf_count: usize,
}

pub(super) fn squad_previews(app: &App) -> Vec<SquadPreview> {
    let Some(fleet) = app.pack.fleets.get(app.selected_fleet) else {
        return Vec::new();
    };
    let n_squads = fleet.squads.len();
    let mut previews = vec![SquadPreview::default(); n_squads];
    if fleet.is_reserve() || n_squads == 0 {
        return previews;
    }
    let Some(sim) = app.sim.as_ref() else {
        return previews;
    };
    let Some(pf) = sim
        .fleets
        .iter()
        .find(|pf| pf.kind == FleetKind::Battle && pf.name == fleet.name)
    else {
        return previews;
    };
    let merge = app.config.merge_design_versions;
    let design_lookup: HashMap<i64, &SaveDesign> = app
        .loaded
        .as_ref()
        .map(|l| l.index.designs.iter().map(|d| (d.id, d)).collect())
        .unwrap_or_default();
    let tf_total = pf.tfs.len();
    for (si, preview) in previews.iter_mut().enumerate() {
        preview.tf_count = tf_total;
        let Some(tf) = pf.tfs.iter().find(|tf| tf.squad == si + 1) else {
            continue;
        };
        // key -> (代表设计 ID, 设计 ID 列表, 数量)
        let mut groups: BTreeMap<String, (i64, Vec<i64>, usize)> = BTreeMap::new();
        for s in &tf.ships {
            let key = if merge {
                design_lookup
                    .get(&s.design_id)
                    .map(|d| design_group_key(&d.name, &d.hull))
                    .unwrap_or_else(|| format!("id:{}", s.design_id))
            } else {
                format!("id:{}", s.design_id)
            };
            let entry = groups
                .entry(key)
                .or_insert_with(|| (s.design_id, Vec::new(), 0));
            let cur_ver = design_lookup
                .get(&entry.0)
                .and_then(|d| d.version)
                .unwrap_or(0);
            let new_ver = design_lookup
                .get(&s.design_id)
                .and_then(|d| d.version)
                .unwrap_or(0);
            if !entry.1.contains(&s.design_id) {
                entry.1.push(s.design_id);
            }
            if new_ver > cur_ver || (new_ver == cur_ver && s.design_id > entry.0) {
                entry.0 = s.design_id;
            }
            entry.2 += 1;
        }
        let mut designs = Vec::new();
        for (rep, ids, count) in groups.into_values() {
            let Some(d) = design_lookup.get(&rep) else {
                continue;
            };
            let eval = app.eval_map.get(&rep);
            let merged_versions = if merge { ids.len() } else { 1 };
            let name = if merged_versions > 1 {
                base_design_name(&d.name)
            } else {
                d.name.clone()
            };
            let active_count = if merge {
                ids.iter()
                    .map(|id| app.design_counts.get(id).copied().unwrap_or(0))
                    .sum()
            } else {
                app.design_counts.get(&rep).copied().unwrap_or(0)
            };
            designs.push(PreviewDesign {
                design_id: rep,
                name,
                version: d.version,
                hull: d.hull.clone(),
                obsolete: d.obsolete,
                stats: eval.map(|e| e.stats.clone()).unwrap_or_default(),
                platform: eval.and_then(|e| e.platform),
                active_count,
                assigned_count: count,
                merged_versions,
            });
        }
        designs.sort_by(|a, b| {
            b.assigned_count
                .cmp(&a.assigned_count)
                .then_with(|| a.design_id.cmp(&b.design_id))
        });
        preview.designs = designs;
        preview.total = tf.ships.len();
        preview.has_tf = true;
        preview.tf_name = tf.name.clone();
    }
    previews
}

#[derive(Clone)]
pub(super) struct OwnedDesignOption {
    pub(super) id: i64,
    pub(super) design_ids: Vec<i64>,
    pub(super) merged_versions: usize,
    pub(super) name: String,
    pub(super) hull: String,
    pub(super) version: i64,
    pub(super) count: usize,
    pub(super) label: String,
    pub(super) stats: ShipStats,
    pub(super) platform: Option<Platform>,
    pub(super) obsolete: bool,
}

pub(super) fn owned_design_options(app: &App) -> Vec<OwnedDesignOption> {
    let Some(loaded) = &app.loaded else {
        return Vec::new();
    };
    let mut raw = Vec::new();
    for d in &loaded.index.designs {
        let count = app.design_counts.get(&d.id).copied().unwrap_or(0);
        if count == 0 {
            continue;
        }
        let eval = app.eval_map.get(&d.id);
        let version = d.version.unwrap_or(0);
        raw.push(OwnedDesignOption {
            id: d.id,
            design_ids: vec![d.id],
            merged_versions: 1,
            name: d.name.clone(),
            hull: d.hull.clone(),
            version,
            count,
            label: format!("{}  v{} · #{} · 现役 {}", d.name, version, d.id, count),
            stats: eval.map(|e| e.stats.clone()).unwrap_or_default(),
            platform: eval.and_then(|e| e.platform),
            obsolete: d.obsolete,
        });
    }

    let mut opts = if app.config.merge_design_versions {
        let mut grouped: BTreeMap<String, Vec<OwnedDesignOption>> = BTreeMap::new();
        for o in raw {
            grouped
                .entry(design_group_key(&o.name, &o.hull))
                .or_default()
                .push(o);
        }
        let mut out = Vec::new();
        for (_, mut members) in grouped {
            members.sort_by(|a, b| b.version.cmp(&a.version).then_with(|| a.id.cmp(&b.id)));
            if members.len() == 1 {
                out.push(members.remove(0));
            } else {
                let rep = members[0].clone();
                let n = members.len();
                let ids: Vec<i64> = members.iter().map(|m| m.id).collect();
                let total_count: usize = members.iter().map(|m| m.count).sum();
                let min_ver = members.iter().map(|m| m.version).min().unwrap_or(0);
                let max_ver = members.iter().map(|m| m.version).max().unwrap_or(0);
                let base = base_design_name(&rep.name);
                out.push(OwnedDesignOption {
                    id: rep.id,
                    design_ids: ids,
                    merged_versions: n,
                    name: base.clone(),
                    hull: rep.hull.clone(),
                    version: rep.version,
                    count: total_count,
                    label: format!(
                        "{} · 合并 {} 版（v{}~v{}）· 现役 {}",
                        base, n, min_ver, max_ver, total_count
                    ),
                    stats: rep.stats.clone(),
                    platform: rep.platform,
                    obsolete: rep.obsolete,
                });
            }
        }
        out
    } else {
        raw
    };

    opts.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| b.version.cmp(&a.version))
            .then_with(|| a.id.cmp(&b.id))
    });
    opts
}

pub(super) fn resolve_quota_in_options<'a>(
    q: &DesignQuota,
    opts: &'a [OwnedDesignOption],
    merge_versions: bool,
) -> Option<&'a OwnedDesignOption> {
    if merge_versions {
        if !q.name.trim().is_empty() && !q.hull.trim().is_empty() {
            let cands: Vec<&OwnedDesignOption> = opts
                .iter()
                .filter(|o| {
                    base_design_name(&o.name).eq_ignore_ascii_case(&base_design_name(&q.name))
                        && o.hull.eq_ignore_ascii_case(q.hull.trim())
                })
                .collect();
            if !cands.is_empty() {
                return cands
                    .into_iter()
                    .max_by(|a, b| a.version.cmp(&b.version).then_with(|| b.id.cmp(&a.id)));
            }
        }
        for by_hull in [true, false] {
            let key = if by_hull { &q.hull } else { &q.name };
            if key.trim().is_empty() {
                continue;
            }
            let cands: Vec<&OwnedDesignOption> = opts
                .iter()
                .filter(|o| {
                    if by_hull {
                        o.hull.eq_ignore_ascii_case(key.trim())
                    } else {
                        base_design_name(&o.name).eq_ignore_ascii_case(&base_design_name(key))
                    }
                })
                .collect();
            if !cands.is_empty() {
                return cands
                    .into_iter()
                    .max_by(|a, b| a.version.cmp(&b.version).then_with(|| b.id.cmp(&a.id)));
            }
        }
        return None;
    }
    if !q.name.trim().is_empty() && !q.hull.trim().is_empty() {
        let base: Vec<&OwnedDesignOption> = opts
            .iter()
            .filter(|o| o.name == q.name && o.hull == q.hull)
            .collect();
        if !base.is_empty() {
            let exact: Vec<&OwnedDesignOption> = if q.version > 0 {
                base.iter()
                    .copied()
                    .filter(|o| o.version == q.version)
                    .collect()
            } else {
                Vec::new()
            };
            let pool = if exact.is_empty() { base } else { exact };
            return pool
                .into_iter()
                .max_by(|a, b| a.version.cmp(&b.version).then_with(|| b.id.cmp(&a.id)));
        }
    }
    for by_hull in [true, false] {
        let key = if by_hull { &q.hull } else { &q.name };
        if key.is_empty() {
            continue;
        }
        let cands: Vec<&OwnedDesignOption> = opts
            .iter()
            .filter(|o| {
                if by_hull {
                    o.hull == *key
                } else {
                    o.name == *key
                }
            })
            .collect();
        if !cands.is_empty() {
            return cands
                .into_iter()
                .max_by(|a, b| a.version.cmp(&b.version).then_with(|| b.id.cmp(&a.id)));
        }
    }
    None
}
