// SPDX-License-Identifier: AGPL-3.0-only
//! 编成工作台右侧：选中设计详情、实时规划与设计库存占用。

use super::detail::design_detail;
use super::shared::*;
use crate::app::App;
use crate::widgets::*;
use eframe::egui::{self, RichText};
use egui_material3::{ColorRole, MaterialButton, MaterialIcon};
use std::collections::HashMap;

pub fn planning_panel(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        ui.add(
            MaterialIcon::new("tune")
                .size(20.0)
                .color(col(&ctx, ColorRole::Primary)),
        );
        section_title(ui, "实时规划");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if app.sim_inflight.is_some() {
                ui.spinner();
            }
        });
    });
    ui.add_space(6.0);

    let mut go_write = false;

    // 固定的底部操作区：不随右栏内容滚动。
    egui::Panel::bottom("ff_planning_footer")
        .resizable(false)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(col(&ctx, ColorRole::SurfaceContainerLow))
                .inner_margin(egui::Margin::symmetric(0, 6)),
        )
        .show(ui, |ui| {
            if ui
                .add_sized(
                    [ui.available_width(), 38.0],
                    MaterialButton::filled("前往“模拟与写入” →"),
                )
                .clicked()
            {
                go_write = true;
            }
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::new().inner_margin(egui::Margin::same(0)))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if app.loaded.is_none() {
                        placeholder(
                            app,
                            ui,
                            &ctx,
                            "等待存档",
                            "读取存档并加载游戏数据后，这里会实时显示各舰队的可编队数、设计缺口与库存占用。",
                        );
                        return;
                    }

                    // 舰船设计展示：点击左侧舰船库或中间分配预览中的设计后在此显示完整数值。
                    design_detail(app, ui, &ctx, App::now_of(ui));
                    ui.add_space(10.0);

                    if app.data.is_none() || app.sim_ctx.is_none() {
                        card(ui, |ui| {
                            if app.loading {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    body(ui, &app.load_progress);
                                });
                            } else {
                                body(ui, "正在等待游戏数据与设计评估结果…");
                            }
                        });
                        return;
                    }
                    let Some(sim) = app.sim.as_ref() else {
                        card(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                body(ui, "正在计算规划结果…");
                            });
                        });
                        return;
                    };

                    tonal_card(ui, |ui| {
                        ui.horizontal(|ui| {
                            stat_block(
                                ui,
                                &ctx,
                                &format!("{}", sim.battle_ships),
                                "战斗舰船",
                                col(&ctx, ColorRole::Primary),
                            );
                            stat_block(
                                ui,
                                &ctx,
                                &format!("{}", sim.reserve_ships),
                                "预备役",
                                col(&ctx, ColorRole::Secondary),
                            );
                            stat_block(
                                ui,
                                &ctx,
                                &format!("{}", sim.total_ships()),
                                "合计",
                                col(&ctx, ColorRole::OnSurface),
                            );
                        });
                        ui.add_space(4.0);
                        dim_label(
                            ui,
                            format!(
                                "模板「{}」 · 模拟耗时 {:.1} ms · 共 {} 艘",
                                sim.template_name,
                                app.last_sim_ms,
                                sim.total_ships()
                            ),
                        );
                    });
                    ui.add_space(8.0);

                    if !sim.errors.is_empty() {
                        for e in &sim.errors {
                            error_banner(ui, &format!("错误：{e}"));
                            ui.add_space(4.0);
                        }
                    }
                    if !sim.warnings.is_empty() {
                        for w in &sim.warnings {
                            warn_banner(ui, w);
                            ui.add_space(4.0);
                        }
                    }

                    if !sim.fleet_summaries.is_empty() {
                        ui.label(
                            RichText::new("战斗舰队：小队编成与缺口")
                                .size(13.0)
                                .strong()
                                .color(col(&ctx, ColorRole::OnSurface)),
                        );
                        ui.add_space(4.0);
                        for fs in &sim.fleet_summaries {
                            card(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.label(
                                        RichText::new(&fs.name)
                                            .size(13.0)
                                            .strong()
                                            .color(col(&ctx, ColorRole::OnSurface)),
                                    );
                                    pill(
                                        ui,
                                        &format!("优先级 {}", fs.priority),
                                        col(&ctx, ColorRole::SurfaceContainerHighest),
                                        None,
                                    );
                                    if fs.requested_squads
                                        > fleet_format::MAX_RECOMMENDED_SQUADS
                                    {
                                        pill(
                                            ui,
                                            &format!(
                                                "{} 个小队（>{}）",
                                                fs.requested_squads,
                                                fleet_format::MAX_RECOMMENDED_SQUADS
                                            ),
                                            col(&ctx, ColorRole::TertiaryContainer),
                                            Some(col(&ctx, ColorRole::OnTertiaryContainer)),
                                        );
                                    }
                                });
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(format!(
                                        "已编成 {}/{} 支特遣队 · {} 艘（每个小队 = 1 支特遣队，不自动重复生成）",
                                        fs.task_forces, fs.requested_squads, fs.ships
                                    ))
                                    .size(12.0)
                                    .color(col(&ctx, ColorRole::OnSurfaceVariant)),
                                );
                                if fs.task_forces == 0 {
                                    ui.add_space(4.0);
                                    warn_banner(
                                        ui,
                                        "当前舰船池与更高优先级舰队 / 更前序小队占用后，没有任何小队能凑满完整配额（不编半队）。",
                                    );
                                }
                                for gap in &fs.gaps {
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "第 {} 小队缺口 · {}：需 {}，当前可用 {}（该小队跳过）",
                                            gap.squad, gap.design, gap.need, gap.available
                                        ))
                                        .size(12.0)
                                        .color(col(&ctx, ColorRole::Error)),
                                    );
                                }
                            });
                            ui.add_space(6.0);
                        }
                    }

                    if let Some(res) = sim
                        .fleets
                        .iter()
                        .find(|f| matches!(f.kind, fleet_format::FleetKind::Reserve))
                    {
                        card(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{}：{} 支特遣队 · {} 艘",
                                    res.name,
                                    res.tfs.len(),
                                    res.tfs.iter().map(|t| t.ships.len()).sum::<usize>()
                                ))
                                .size(12.5)
                                .strong()
                                .color(col(&ctx, ColorRole::OnSurface)),
                            );
                            dim_label(
                                ui,
                                "水面舰艇与潜艇分开编组，每队不超过模板上限并平均拆分。",
                            );
                        });
                        ui.add_space(8.0);
                    }

                    // 设计库存与占用：只统计已编入战斗舰队的舰船。
                    // 未编入战斗舰队的舰船都会自动进入预备役，因此不能把预备役算进“占用”，
                    // 否则占用永远等于库存、进度条不会随模板修改而变化。
                    let options = owned_design_options(app);
                    if !options.is_empty() {
                        let mut used: HashMap<i64, usize> = HashMap::new();
                        for f in sim
                            .fleets
                            .iter()
                            .filter(|f| !matches!(f.kind, fleet_format::FleetKind::Reserve))
                        {
                            for tf in &f.tfs {
                                for s in &tf.ships {
                                    *used.entry(s.design_id).or_insert(0) += 1;
                                }
                            }
                        }
                        ui.label(
                            RichText::new("设计库存与占用（占用 = 已编入战斗舰队；其余进入预备役）")
                                .size(13.0)
                                .strong()
                                .color(col(&ctx, ColorRole::OnSurface)),
                        );
                        ui.add_space(4.0);
                        tonal_card(ui, |ui| {
                            for opt in &options {
                                let used_n: usize = opt
                                    .design_ids
                                    .iter()
                                    .map(|id| used.get(id).copied().unwrap_or(0))
                                    .sum();
                                let frac = if opt.count > 0 {
                                    used_n as f32 / opt.count as f32
                                } else {
                                    0.0
                                };
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(if opt.merged_versions > 1 {
                                            format!(
                                                "{}（合并 {} 版）",
                                                opt.name, opt.merged_versions
                                            )
                                        } else {
                                            opt.name.clone()
                                        })
                                        .size(12.0)
                                        .color(col(&ctx, ColorRole::OnSurface)),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} / {}",
                                                    used_n, opt.count
                                                ))
                                                .size(12.0)
                                                .color(col(
                                                    &ctx,
                                                    ColorRole::OnSurfaceVariant,
                                                )),
                                            );
                                        },
                                    );
                                });
                                progress_bar(
                                    ui,
                                    frac,
                                    5.0,
                                    Some(if frac >= 0.85 {
                                        col(&ctx, ColorRole::Tertiary)
                                    } else {
                                        col(&ctx, ColorRole::Primary)
                                    }),
                                );
                                ui.add_space(4.0);
                            }
                        });
                        ui.add_space(8.0);
                    }

                    if app.sim_inflight.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            dim_label(ui, "正在根据最新修改更新规划…");
                        });
                        ui.add_space(6.0);
                    }
                });
        });

    if go_write {
        app.page_idx = 3;
    }
}

fn stat_block(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    value: &str,
    label: &str,
    color: egui::Color32,
) {
    ui.vertical(|ui| {
        ui.label(RichText::new(value).size(20.0).strong().color(color));
        ui.label(
            RichText::new(label)
                .size(11.0)
                .color(col(ctx, ColorRole::OnSurfaceVariant)),
        );
    });
    ui.add_space(14.0);
}
