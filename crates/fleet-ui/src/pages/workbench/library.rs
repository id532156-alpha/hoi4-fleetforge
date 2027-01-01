// SPDX-License-Identifier: AGPL-3.0-only
//! 编成工作台左侧：舰船库（舰船设计 / 现役编成）。

use super::shared::*;
use crate::app::{App, ShipRow};
use crate::widgets::*;
use eframe::egui::{self, RichText};
use egui_material3::{ColorRole, MaterialButton, MaterialIcon, MaterialTabs};
use fleet_core::{base_design_name, design_group_key};
use fleet_format::platform::Platform;
use std::collections::BTreeMap;

pub fn library_panel(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        ui.add(
            MaterialIcon::new("directions_boat")
                .size(20.0)
                .color(col(&ctx, ColorRole::Primary)),
        );
        section_title(ui, "舰船库");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(l) = &app.loaded {
                dim_label(ui, format!("{} 艘现役", l.pool.len()));
            }
        });
    });
    ui.add_space(6.0);
    let designs_n = app.displayed_design_count();
    let (designs_n, pool_n) = match &app.loaded {
        Some(l) => (designs_n, l.pool.len()),
        None => {
            placeholder(
                app,
                ui,
                &ctx,
                "尚未读取存档",
                "请先读取存档，随后这里会显示玩家拥有的舰船设计与现役舰船。",
            );
            return;
        }
    };
    ui.add(
        MaterialTabs::secondary(&mut app.library_tab)
            .tab(format!("舰船设计 {designs_n}"))
            .tab(format!("现役编成 {pool_n}")),
    );
    ui.add_space(8.0);
    if app.library_tab == 0 {
        design_list(app, ui, &ctx);
    } else {
        active_ships_list(app, ui, &ctx);
    }
}

fn design_list(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.add(
        egui::TextEdit::singleline(&mut app.design_search)
            .hint_text("搜索设计名称 / 船体 / 舰种 / 设计 ID")
            .desired_width(f32::INFINITY),
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("舰种筛选")
                .size(12.0)
                .color(col(ctx, ColorRole::OnSurfaceVariant)),
        );
        let platforms = Platform::all();
        let cur = if app.design_platform_filter == 0 {
            "全部舰种".to_string()
        } else {
            platforms
                .get(app.design_platform_filter - 1)
                .map(|p| p.label_zh().to_string())
                .unwrap_or_else(|| "全部舰种".into())
        };
        egui::ComboBox::from_id_salt("design_platform_filter")
            .selected_text(cur)
            .width(160.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.design_platform_filter, 0, "全部舰种");
                for (i, p) in platforms.iter().enumerate() {
                    ui.selectable_value(&mut app.design_platform_filter, i + 1, p.label_zh());
                }
            });
        if (!app.design_search.is_empty() || app.design_platform_filter != 0)
            && ui.add(MaterialButton::text("清除筛选")).clicked()
        {
            app.design_search.clear();
            app.design_platform_filter = 0;
        }
    });
    ui.add_space(6.0);

    let search = app.design_search.trim().to_lowercase();
    let filter_platform = if app.design_platform_filter == 0 {
        None
    } else {
        Platform::all().get(app.design_platform_filter - 1).copied()
    };
    let merge_versions = app.config.merge_design_versions;
    let mut ids: Vec<i64> = Vec::new();
    if let Some(loaded) = &app.loaded {
        for d in &loaded.index.designs {
            // 只显示当前玩家拥有的现役舰船所引用的设计（不含生产线 / 其他国家）
            if app.design_counts.get(&d.id).copied().unwrap_or(0) == 0 {
                continue;
            }
            let ev = app.eval_map.get(&d.id);
            if let Some(p) = filter_platform {
                if ev.and_then(|e| e.platform) != Some(p) {
                    continue;
                }
            }
            if !search.is_empty() {
                let mut hay = format!("{} {} {}", d.id, d.name, d.hull).to_lowercase();
                if let Some(e) = ev {
                    if let Some(p) = e.platform {
                        hay.push(' ');
                        hay.push_str(p.label_zh());
                    }
                }
                if !hay.contains(&search) {
                    continue;
                }
            }
            ids.push(d.id);
        }
    }
    // 行：(代表设计 ID, 合计现役数量, 版本数, 显示名称)
    let mut rows: Vec<(i64, usize, usize, String)> = Vec::new();
    if merge_versions {
        let mut groups: BTreeMap<String, Vec<i64>> = BTreeMap::new();
        for id in &ids {
            if let Some(d) = find_design(app, *id) {
                groups
                    .entry(design_group_key(&d.name, &d.hull))
                    .or_default()
                    .push(*id);
            }
        }
        for (_, list) in groups {
            let rep = *list
                .iter()
                .max_by(|a, b| {
                    let va = find_design(app, **a).and_then(|d| d.version).unwrap_or(0);
                    let vb = find_design(app, **b).and_then(|d| d.version).unwrap_or(0);
                    va.cmp(&vb).then_with(|| (**a).cmp(&**b))
                })
                .unwrap();
            let total: usize = list
                .iter()
                .map(|id| app.design_counts.get(id).copied().unwrap_or(0))
                .sum();
            let rep_design = find_design(app, rep).unwrap();
            let display = if list.len() > 1 {
                base_design_name(&rep_design.name)
            } else {
                rep_design.name.clone()
            };
            rows.push((rep, total, list.len(), display));
        }
        rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    } else {
        for id in &ids {
            if let Some(d) = find_design(app, *id) {
                rows.push((
                    *id,
                    app.design_counts.get(id).copied().unwrap_or(0),
                    1,
                    d.name.clone(),
                ));
            }
        }
        rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    }
    let active_n = rows.iter().filter(|r| r.1 > 0).count();
    dim_label(
        ui,
        format!(
            "共 {} 个设计（{}），其中 {} 个当前服役。点击查看数值详情。",
            rows.len(),
            if merge_versions {
                "已合并同名同船体的不同版本"
            } else {
                "按版本独立显示"
            },
            active_n
        ),
    );
    ui.add_space(4.0);
    if rows.is_empty() {
        body(ui, "没有符合筛选条件的设计。");
        return;
    }

    let mut clicked: Option<i64> = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, DESIGN_ROW_H, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for idx in range {
                let (id, count, row_merged_versions, display_name) = &rows[idx];
                let id = *id;
                let count = *count;
                let row_merged_versions = *row_merged_versions;
                let display_name = display_name.clone();
                let Some(design) = find_design(app, id) else {
                    continue;
                };
                let ev = app.eval_map.get(&id);
                let selected = app.selected_design == Some(id);
                let (alloc_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), DESIGN_ROW_H),
                    egui::Sense::hover(),
                );
                let row_hovered = ui.rect_contains_pointer(alloc_rect);
                let rect = alloc_rect.shrink2(egui::vec2(0.0, 3.0));
                let bg = if selected {
                    col(ctx, ColorRole::SecondaryContainer)
                } else if row_hovered {
                    col(ctx, ColorRole::SurfaceContainerHigh)
                } else {
                    col(ctx, ColorRole::SurfaceContainer)
                };
                ui.painter()
                    .rect_filled(rect, egui::CornerRadius::same(10), bg);
                if selected {
                    ui.painter().rect_stroke(
                        rect,
                        egui::CornerRadius::same(10),
                        egui::Stroke::new(1.2, col(ctx, ColorRole::Primary)),
                        egui::StrokeKind::Inside,
                    );
                }
                let text_col = if selected {
                    col(ctx, ColorRole::OnSecondaryContainer)
                } else {
                    col(ctx, ColorRole::OnSurface)
                };
                let sub_col = if selected {
                    col(ctx, ColorRole::OnSecondaryContainer)
                } else {
                    col(ctx, ColorRole::OnSurfaceVariant)
                };
                let inner = rect.shrink2(egui::vec2(10.0, 5.0));
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(inner)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&display_name)
                                    .size(13.5)
                                    .strong()
                                    .color(text_col),
                            );
                            if row_merged_versions > 1 {
                                pill(
                                    ui,
                                    &format!("合并 {row_merged_versions} 版"),
                                    col(ctx, ColorRole::TertiaryContainer),
                                    None,
                                );
                            }
                            if let Some(v) = design.version {
                                if v > 0 {
                                    pill(
                                        ui,
                                        &format!("v{v}"),
                                        col(ctx, ColorRole::SurfaceContainerHighest),
                                        None,
                                    );
                                }
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if count > 0 {
                                        pill(
                                            ui,
                                            &format!("现役 {count}"),
                                            col(ctx, ColorRole::Primary),
                                            Some(col(ctx, ColorRole::OnPrimary)),
                                        );
                                    }
                                },
                            );
                        });
                        ui.label(
                            RichText::new(format!(
                                "#{} · 船体 {} · {}",
                                design.id,
                                design.hull,
                                if design.obsolete {
                                    "已过时"
                                } else {
                                    "现役设计"
                                }
                            ))
                            .size(10.5)
                            .color(sub_col),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            if let Some(e) = ev {
                                if let Some(p) = e.platform {
                                    platform_pill(ui, Some(p));
                                }
                                if !e.resolved {
                                    pill(
                                        ui,
                                        "数值未完整解析",
                                        col(ctx, ColorRole::ErrorContainer),
                                        Some(col(ctx, ColorRole::OnErrorContainer)),
                                    );
                                }
                            }
                        });
                        if let Some(e) = ev {
                            ui.label(
                                RichText::new(stats_line(&e.stats))
                                    .size(10.5)
                                    .color(sub_col),
                            );
                        }
                    },
                );
                let click_resp = ui
                    .interact(
                        alloc_rect,
                        ui.scope_id().with(("design_click", id)),
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if click_resp.clicked() {
                    clicked = Some(id);
                }
            }
        });
    if let Some(id) = clicked {
        app.selected_design = Some(id);
    }
}

struct ShipLine {
    icon: Option<&'static str>,
    text: String,
    color: egui::Color32,
    size: f32,
    strong: bool,
}

fn active_ships_list(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.add(
        egui::TextEdit::singleline(&mut app.ship_search)
            .hint_text("搜索舰名 / 设计 / 舰种 / 舰船 ID")
            .desired_width(f32::INFINITY),
    );
    ui.add_space(4.0);
    let search = app.ship_search.trim().to_lowercase();
    let matching: Vec<usize> = app
        .ship_rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| match row {
            ShipRow::Ship {
                game_id,
                name,
                design_id,
                design_name,
                definition,
            } => {
                if search.is_empty() {
                    Some(i)
                } else {
                    let hay = format!(
                        "{} {} {} {} {}",
                        game_id, name, design_id, design_name, definition
                    )
                    .to_lowercase();
                    if hay.contains(&search) {
                        Some(i)
                    } else {
                        None
                    }
                }
            }
            _ => {
                if search.is_empty() {
                    Some(i)
                } else {
                    None
                }
            }
        })
        .collect();
    dim_label(
        ui,
        format!(
            "现役编成（当前玩家 {}）：{} 行；不显示或读取舰船耐久与位置。搜索时只列出匹配的舰船。",
            app.loaded
                .as_ref()
                .map(|l| l.player.as_str())
                .unwrap_or("-"),
            matching.len()
        ),
    );
    ui.add_space(4.0);
    let mut clicked: Option<i64> = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, SHIP_ROW_H, matching.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for pos in range {
                let ri = matching[pos];
                let row = &app.ship_rows[ri];
                let selected = matches!(
                    row,
                    ShipRow::Ship { design_id, .. } if app.selected_design == Some(*design_id)
                );
                let (alloc_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), SHIP_ROW_H),
                    egui::Sense::hover(),
                );
                let row_hovered = ui.rect_contains_pointer(alloc_rect);
                let rect = alloc_rect.shrink2(egui::vec2(0.0, 1.0));
                if selected {
                    ui.painter().rect_filled(
                        rect,
                        egui::CornerRadius::same(6),
                        col(ctx, ColorRole::SecondaryContainer),
                    );
                } else if row_hovered {
                    ui.painter().rect_filled(
                        rect,
                        egui::CornerRadius::same(6),
                        col(ctx, ColorRole::SurfaceContainerHigh),
                    );
                }
                let (indent, job) = match row {
                    ShipRow::Fleet {
                        fleet_id,
                        name,
                        tf_count,
                    } => (
                        2.0,
                        ShipLine {
                            icon: Some("folder_open"),
                            text: format!("{name}  ·  #{fleet_id} · {tf_count} 支特遣队"),
                            color: col(ctx, ColorRole::Primary),
                            size: 12.5,
                            strong: true,
                        },
                    ),
                    ShipRow::TaskForce {
                        tf_id,
                        name,
                        mission,
                        ships,
                    } => (
                        16.0,
                        ShipLine {
                            icon: None,
                            text: format!("{name} · #{tf_id} · 任务 {mission} · {ships} 艘"),
                            color: col(ctx, ColorRole::OnSurfaceVariant),
                            size: 11.5,
                            strong: false,
                        },
                    ),
                    ShipRow::Ship {
                        game_id,
                        name,
                        design_id,
                        design_name,
                        ..
                    } => (
                        30.0,
                        ShipLine {
                            icon: None,
                            text: format!(
                                "{name}  ·  {design_name}  #{design_id}  ·  舰船 #{game_id}"
                            ),
                            color: if selected {
                                col(ctx, ColorRole::OnSecondaryContainer)
                            } else {
                                col(ctx, ColorRole::OnSurface)
                            },
                            size: 11.5,
                            strong: false,
                        },
                    ),
                };
                let inner = rect.shrink2(egui::vec2(indent, 0.0));
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(inner)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if let Some(icon) = job.icon {
                            ui.add(MaterialIcon::new(icon).size(14.0).color(job.color));
                        }
                        let mut text = RichText::new(&job.text).size(job.size).color(job.color);
                        if job.strong {
                            text = text.strong();
                        }
                        ui.label(text);
                    },
                );
                let click_resp = ui
                    .interact(
                        alloc_rect,
                        ui.scope_id().with(("ship_click", ri)),
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if click_resp.clicked() {
                    if let ShipRow::Ship { design_id, .. } = row {
                        clicked = Some(*design_id);
                    }
                }
            }
        });
    if let Some(id) = clicked {
        app.selected_design = Some(id);
    }
}
