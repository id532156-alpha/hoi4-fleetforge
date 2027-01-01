// SPDX-License-Identifier: AGPL-3.0-only
//! 编成工作台右栏：选中舰船设计的完整数值、模块清单与升级展示。

use super::shared::*;
use crate::app::App;
use crate::widgets::*;
use eframe::egui::{self, RichText};
use egui_material3::{ColorRole, MaterialButton};
use hoi4_data::DISPLAY_STATS;

pub(super) fn design_detail(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, _now: f64) {
    let Some(id) = app.selected_design else {
        card(ui, |ui| {
            body(
                ui,
                "在左侧“舰船库”或中间的舰船分配预览中点击一个设计，即可在这里查看由游戏数据计算出的完整数值、模块清单与升级。",
            );
        });
        return;
    };
    let Some(design) = find_design(app, id).cloned() else {
        app.selected_design = None;
        return;
    };
    let eval = app.eval_map.get(&id).cloned();
    let count = app.design_counts.get(&id).copied().unwrap_or(0);
    let mut deselect = false;

    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            section_title(ui, &format!("选中设计 · {}  #{}", design.name, design.id));
            if let Some(e) = &eval {
                platform_pill(ui, e.platform);
            }
            if count > 0 {
                pill(
                    ui,
                    &format!("现役 {count} 艘"),
                    col(ctx, ColorRole::Primary),
                    Some(col(ctx, ColorRole::OnPrimary)),
                );
            }
            if ui
                .add(MaterialButton::text("取消选中"))
                .on_hover_text("清除选中的设计，收起详情")
                .clicked()
            {
                deselect = true;
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            pill(
                ui,
                &format!("船体 {}", design.hull),
                col(ctx, ColorRole::SurfaceContainerHighest),
                None,
            );
            pill(
                ui,
                &format!("设计 ID {}", design.id),
                col(ctx, ColorRole::SurfaceContainerHighest),
                None,
            );
            if let Some(v) = design.version {
                pill(
                    ui,
                    &format!("版本 {v}"),
                    col(ctx, ColorRole::SurfaceContainerHighest),
                    None,
                );
            }
            if design.obsolete {
                pill(
                    ui,
                    "设计已过时",
                    col(ctx, ColorRole::TertiaryContainer),
                    Some(col(ctx, ColorRole::OnTertiaryContainer)),
                );
            }
            if let Some(nid) = design.parent_id {
                pill(
                    ui,
                    &format!("父设计 #{nid}"),
                    col(ctx, ColorRole::SurfaceContainerHighest),
                    None,
                );
            }
        });
        ui.add_space(8.0);

        if let Some(e) = &eval {
            ui.label(
                RichText::new("最终设计数值（由船体继承 + 模块效果计算）")
                    .size(12.5)
                    .strong()
                    .color(col(ctx, ColorRole::OnSurface)),
            );
            ui.add_space(4.0);
            egui::Grid::new(("design_stats", id))
                .num_columns(4)
                .spacing([10.0, 4.0])
                .show(ui, |ui| {
                    let entries: Vec<(&str, &str)> = DISPLAY_STATS
                        .iter()
                        .copied()
                        .filter(|(key, _)| *key != "max_strength")
                        .collect();
                    for chunk in entries.chunks(2) {
                        for (key, label) in chunk {
                            ui.label(
                                RichText::new(*label)
                                    .size(11.5)
                                    .color(col(ctx, ColorRole::OnSurfaceVariant)),
                            );
                            ui.label(
                                RichText::new(fmt_num(e.stats.get(key)))
                                    .size(12.0)
                                    .color(col(ctx, ColorRole::OnSurface)),
                            );
                        }
                        if chunk.len() == 1 {
                            ui.label("");
                            ui.label("");
                        }
                        ui.end_row();
                    }
                });
            if !e.warnings.is_empty() {
                ui.add_space(4.0);
                for w in &e.warnings {
                    warn_banner(ui, w);
                }
            }
        } else {
            warn_banner(ui, "该设计尚未完成数值评估。");
        }

        ui.add_space(8.0);
        divider(ui);
        ui.add_space(4.0);
        egui::CollapsingHeader::new(format!("模块清单（{}）与升级", design.modules.len()))
            .id_salt(("design_modules", id))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    if design.modules.is_empty() {
                        dim_label(ui, "无模块");
                    }
                    for m in &design.modules {
                        pill(
                            ui,
                            m,
                            col(ctx, ColorRole::SurfaceContainerHighest),
                            Some(col(ctx, ColorRole::OnSurface)),
                        );
                    }
                });
                if !design.upgrades.is_empty() {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("升级")
                            .size(12.0)
                            .strong()
                            .color(col(ctx, ColorRole::OnSurface)),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for (u, lvl) in &design.upgrades {
                            pill(
                                ui,
                                &format!("{u} Lv{lvl}"),
                                col(ctx, ColorRole::SurfaceContainerHighest),
                                None,
                            );
                        }
                    });
                }
            });
    });

    if deselect {
        app.selected_design = None;
    }
}
