// SPDX-License-Identifier: AGPL-3.0-only
//! 页面 3：模拟与写入 —— 展示完整编队模拟结果、ID 分配预览与安全写盘。

use crate::app::{App, ToastKind};
use crate::pages::workbench::mission_label;
use crate::widgets::*;
use eframe::egui::{self, RichText};
use egui_material3::{ColorRole, MaterialButton, MaterialIcon};
use fleet_core::plan::same_path;
use fleet_format::FleetKind;

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let now = App::now_of(ui);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail = ui.available_width();
            let width = avail.min(1120.0);
            let margin = ((avail - width) * 0.5).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(margin);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    page_header(
                        ui,
                        "模拟与写入",
                        "确认模拟结果后另存为新存档：复用同名舰队/特遣队 ID，新 ID 从全存档 max(type-61 ID)+1 起分配，并提升 navy_id 计数器；原存档永不覆盖。",
                    );
                    if app.loaded.is_none() {
                        card(ui, |ui| {
                            section_title(ui, "尚未读取存档");
                            ui.add_space(4.0);
                            body(ui, "请先在“存档”页读取存档并等待模拟完成。");
                            ui.add_space(8.0);
                            if ui.add(MaterialButton::filled("前往“存档”页")).clicked() {
                                app.page_idx = 0;
                            }
                        });
                        return;
                    }
                    if app.sim.is_none() {
                        card(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new("正在等待模拟结果…（若刚修改模板，会自动重新计算）")
                                        .size(13.0)
                                        .color(col(&ctx, ColorRole::OnSurface)),
                                );
                            });
                        });
                        return;
                    }
                    if !app.sim_is_current() {
                        warn_banner(
                            ui,
                            "模板已修改，模拟正在更新：当前显示的是上一版结果，写入按钮会在最新结果就绪后自动启用。",
                        );
                        ui.add_space(8.0);
                    }
                    sim_results_ui(app, ui, &ctx);
                    ui.add_space(12.0);
                    write_card(app, ui, &ctx, now);
                    ui.add_space(24.0);
                });
            });
        });
}

fn sim_results_ui(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    let Some(sim) = app.sim.as_ref() else { return };
    // ---- 总览 ----
    tonal_card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 26.0;
            stat_block(
                ui,
                ctx,
                &format!("{}", sim.battle_ships),
                "战斗舰船",
                col(ctx, ColorRole::Primary),
            );
            stat_block(
                ui,
                ctx,
                &format!("{}", sim.reserve_ships),
                "预备役舰船",
                col(ctx, ColorRole::Secondary),
            );
            stat_block(
                ui,
                ctx,
                &format!("{}", sim.total_ships()),
                "合计（池）",
                col(ctx, ColorRole::OnSurface),
            );
            stat_block(
                ui,
                ctx,
                &format!("{}", sim.fleets.len()),
                "计划舰队",
                col(ctx, ColorRole::OnSurface),
            );
            stat_block(
                ui,
                ctx,
                &format!("{}", sim.fleets.iter().map(|f| f.tfs.len()).sum::<usize>()),
                "计划特遣队",
                col(ctx, ColorRole::OnSurface),
            );
        });
        ui.add_space(4.0);
        dim_label(
            ui,
            format!(
                "模板「{}」 · 模拟耗时 {:.1} ms · 结果确定、可重复、幂等",
                sim.template_name, app.last_sim_ms
            ),
        );
    });
    if !sim.errors.is_empty() {
        ui.add_space(8.0);
        for e in &sim.errors {
            error_banner(ui, &format!("错误：{e}"));
        }
    }
    if !sim.warnings.is_empty() {
        ui.add_space(8.0);
        for w in &sim.warnings {
            if w.starts_with("常规潜艇") {
                info_banner(ui, w);
            } else {
                warn_banner(ui, w);
            }
        }
    }

    // ---- 各舰队摘要与缺口 ----
    if !sim.fleet_summaries.is_empty() {
        ui.add_space(12.0);
        section_title(ui, "编成摘要与缺口");
        ui.add_space(6.0);
        for fs in &sim.fleet_summaries {
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(&fs.name)
                            .size(13.5)
                            .strong()
                            .color(col(ctx, ColorRole::OnSurface)),
                    );
                    pill(
                        ui,
                        &format!("优先级 {}", fs.priority),
                        col(ctx, ColorRole::SurfaceContainerHighest),
                        None,
                    );
                    pill(
                        ui,
                        &format!("{}/{} 支特遣队", fs.task_forces, fs.requested_squads),
                        col(ctx, ColorRole::PrimaryContainer),
                        Some(col(ctx, ColorRole::OnPrimaryContainer)),
                    );
                    pill(
                        ui,
                        &format!("{} 艘", fs.ships),
                        col(ctx, ColorRole::SecondaryContainer),
                        Some(col(ctx, ColorRole::OnSecondaryContainer)),
                    );
                    if fs.requested_squads > fleet_format::MAX_RECOMMENDED_SQUADS {
                        pill(
                            ui,
                            &format!(
                                "{} 个小队（>{}）",
                                fs.requested_squads,
                                fleet_format::MAX_RECOMMENDED_SQUADS
                            ),
                            col(ctx, ColorRole::TertiaryContainer),
                            Some(col(ctx, ColorRole::OnTertiaryContainer)),
                        );
                    }
                    dim_label(ui, "每个小队 = 1 支特遣队，不自动重复生成");
                });
                for gap in &fs.gaps {
                    ui.add_space(4.0);
                    warn_banner(
                        ui,
                        &format!(
                            "第 {} 小队缺口 · {}：需 {} 艘，当前可用 {} 艘（该小队未编成）",
                            gap.squad, gap.design, gap.need, gap.available
                        ),
                    );
                }
            });
            ui.add_space(6.0);
        }
    }

    // ---- 计划舰队详情 ----
    ui.add_space(8.0);
    section_title(ui, "计划编成（按优先级与精锐优先排序）");
    ui.add_space(6.0);
    for (fi, fleet) in sim.fleets.iter().enumerate() {
        let total_ships: usize = fleet.tfs.iter().map(|t| t.ships.len()).sum();
        let is_reserve = fleet.kind == FleetKind::Reserve;
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&fleet.name)
                        .size(15.0)
                        .strong()
                        .color(col(ctx, ColorRole::OnSurface)),
                );
                pill(
                    ui,
                    if is_reserve {
                        "预备役"
                    } else {
                        "战斗舰队"
                    },
                    if is_reserve {
                        col(ctx, ColorRole::SecondaryContainer)
                    } else {
                        col(ctx, ColorRole::PrimaryContainer)
                    },
                    None,
                );
                pill(
                    ui,
                    &format!("优先级 {}", fleet.priority),
                    col(ctx, ColorRole::SurfaceContainerHighest),
                    None,
                );
                dim_label(
                    ui,
                    format!("{} 支特遣队 · {} 艘", fleet.tfs.len(), total_ships),
                );
            });
            ui.add_space(4.0);
            for (ti, tf) in fleet.tfs.iter().enumerate() {
                let title = format!(
                    "{} · {} 艘 · 任务 {} / 交战 {}",
                    tf.name,
                    tf.ships.len(),
                    tf.mission,
                    tf.engagement_rule
                );
                egui::CollapsingHeader::new(title)
                    .id_salt(("planned_tf", fi, ti))
                    .default_open(fi == 0 && ti == 0 && !is_reserve)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            dim_label(
                                ui,
                                format!(
                                    "{}（任务 {} · 交战规则 {}）",
                                    mission_label(tf.mission),
                                    tf.mission,
                                    tf.engagement_rule
                                ),
                            );
                            for (name, n) in &tf.design_counts {
                                pill(
                                    ui,
                                    name,
                                    col(ctx, ColorRole::SecondaryContainer),
                                    None,
                                );
                                ui.label(
                                    RichText::new(format!("×{n}"))
                                        .size(11.0)
                                        .color(col(ctx, ColorRole::OnSurfaceVariant)),
                                );
                            }
                        });
                        // 编队后的聚合效果（由设计数值逐舰累加/折算）
                        let mut aa = 0.0;
                        let mut lg = 0.0;
                        let mut hg = 0.0;
                        let mut torp = 0.0;
                        let mut sub_atk = 0.0;
                        let mut surf = 0.0;
                        let mut subd = 0.0;
                        let mut min_spd = f64::INFINITY;
                        let mut max_spd = 0.0f64;
                        let mut cost = 0.0;
                        for s in &tf.ships {
                            if let Some(e) = app.eval_map.get(&s.design_id) {
                                let st = &e.stats;
                                aa += st.anti_air_attack();
                                lg += st.lg_attack();
                                hg += st.hg_attack();
                                torp += st.torpedo_attack();
                                sub_atk += st.sub_attack();
                                surf += st.surface_detection();
                                subd += st.sub_detection();
                                let spd = st.naval_speed();
                                if spd > 0.0 {
                                    min_spd = min_spd.min(spd);
                                    max_spd = max_spd.max(spd);
                                }
                                cost += st.build_cost_ic();
                            }
                        }
                        if min_spd.is_finite() {
                            ui.add_space(4.0);
                            tonal_card(ui, |ui| {
                                ui.label(
                                    RichText::new("编队效果（整支特遣队设计数值聚合）")
                                        .size(11.5)
                                        .strong()
                                        .color(col(ctx, ColorRole::OnSurface)),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "防空 {:.0} · 轻炮 {:.0} · 重炮 {:.0} · 鱼雷 {:.0} · 反潜 {:.0}",
                                        aa, lg, hg, torp, sub_atk
                                    ))
                                    .size(11.5)
                                    .color(col(ctx, ColorRole::OnSurface)),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "水面探测 {:.0} · 对潜探测 {:.0} · 航速 {:.1}~{:.1} · 总造价 {:.0} IC",
                                        surf, subd, min_spd, max_spd, cost
                                    ))
                                    .size(11.5)
                                    .color(col(ctx, ColorRole::OnSurfaceVariant)),
                                );
                            });
                        }
                        ui.add_space(4.0);
                        egui::Grid::new(("tf_ships", fi, ti))
                            .num_columns(2)
                            .spacing([10.0, 2.0])
                            .striped(true)
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("舰船 ID")
                                        .size(11.0)
                                        .strong()
                                        .color(col(ctx, ColorRole::OnSurfaceVariant)),
                                );
                                ui.label(
                                    RichText::new("设计")
                                        .size(11.0)
                                        .strong()
                                        .color(col(ctx, ColorRole::OnSurfaceVariant)),
                                );
                                ui.end_row();
                                for s in &tf.ships {
                                    ui.label(RichText::new(format!("#{}", s.game_id)).size(11.0));
                                    ui.label(
                                        RichText::new(format!(
                                            "{} (#{})",
                                            s.design_name, s.design_id
                                        ))
                                        .size(11.0),
                                    );
                                    ui.end_row();
                                }
                            });
                    });
            }
        });
        ui.add_space(8.0);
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
        ui.label(RichText::new(value).size(22.0).strong().color(color));
        ui.label(
            RichText::new(label)
                .size(11.0)
                .color(col(ctx, ColorRole::OnSurfaceVariant)),
        );
    });
}

fn write_card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, now: f64) {
    let sim_ok = app.sim.as_ref().map(|s| s.is_ok()).unwrap_or(false);
    let Some(loaded) = &app.loaded else { return };
    let source_path = loaded.path.clone();
    let source_sha = loaded.sha256.clone();
    let id_preview = app.id_preview.clone();
    let write_result = app.write_result.clone();

    let mut pick_dest = false;
    let mut start = false;
    let mut reveal: Option<std::path::PathBuf> = None;
    card(ui, |ui| {
        section_title(ui, "ID 分配与写入新存档");
        ui.add_space(6.0);
        match &id_preview {
            Some(Ok(a)) => {
                ui.horizontal_wrapped(|ui| {
                    pill(
                        ui,
                        &format!("复用舰队 ID {}", a.reused_fleet_ids.len()),
                        col(ctx, ColorRole::SecondaryContainer),
                        None,
                    );
                    pill(
                        ui,
                        &format!("复用特遣队 ID {}", a.reused_tf_ids.len()),
                        col(ctx, ColorRole::SecondaryContainer),
                        None,
                    );
                    pill(
                        ui,
                        &format!("新分配 ID {}", a.new_ids.len()),
                        col(ctx, ColorRole::PrimaryContainer),
                        None,
                    );
                    pill(
                        ui,
                        &format!("navy_id {} → {}", a.navy_id_before, a.navy_id_after_preview),
                        col(ctx, ColorRole::TertiaryContainer),
                        None,
                    );
                });
                ui.add_space(4.0);
                if !a.new_ids.is_empty() {
                    dim_label(
                        ui,
                        format!(
                            "新 ID 区间：{} … {}（从全存档 max(type-61 ID)+1 起分配，写盘时会重新扫描验证）",
                            a.new_ids.first().copied().unwrap_or(0),
                            a.new_ids.last().copied().unwrap_or(0)
                        ),
                    );
                }
                if !a.reused_fleet_ids.is_empty() {
                    dim_label(
                        ui,
                        format!(
                            "复用旧来源舰队 ID（同名替换）：{}",
                            a.reused_fleet_ids
                                .iter()
                                .map(|(n, id)| format!("{n}=#{id}"))
                                .collect::<Vec<_>>()
                                .join("，")
                        ),
                    );
                }
                if !a.reused_tf_ids.is_empty() {
                    dim_label(
                        ui,
                        format!(
                            "复用旧来源特遣队 ID（同名替换）：{}",
                            a.reused_tf_ids
                                .iter()
                                .map(|(n, id)| format!("{n}=#{id}"))
                                .collect::<Vec<_>>()
                                .join("，")
                        ),
                    );
                }
            }
            Some(Err(e)) => {
                error_banner(ui, &format!("ID 分配预检失败：{e}"));
            }
            None => {
                dim_label(ui, "正在等待模拟与 ID 预检结果…");
            }
        }
        ui.add_space(8.0);
        divider(ui);
        ui.add_space(8.0);
        ui.label(
            RichText::new("输出存档路径（另存为新文件）")
                .size(12.5)
                .strong()
                .color(col(ctx, ColorRole::OnSurface)),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let edit_resp = ui.add(
                egui::TextEdit::singleline(&mut app.dest_input)
                    .desired_width((ui.available_width() - 110.0).max(240.0))
                    .hint_text("输出 .hoi4 文件路径"),
            );
            if edit_resp.changed() {
                app.dest_auto = false;
            }
            if ui.add(MaterialButton::outlined("浏览…")).clicked() {
                pick_dest = true;
            }
        });
        let dest_path = std::path::PathBuf::from(app.dest_input.trim().trim_matches('"'));
        let dest_empty = dest_path.as_os_str().is_empty();
        let dest_is_source = !dest_empty && same_path(&source_path, &dest_path);
        if dest_is_source {
            ui.add_space(6.0);
            error_banner(
                ui,
                "输出路径与原存档相同：已拒绝。工具绝不覆盖原存档，请选择另一个文件名。",
            );
        }
        if dest_empty {
            ui.add_space(6.0);
            warn_banner(ui, "尚未指定输出路径。");
        }
        ui.add_space(4.0);
        dim_label(
            ui,
            "写盘流程：只替换相关舰队块、战区引用与 navy_id；舰船块逐字节原样搬运且恰好一次；先写同目录临时文件 → 流式 SHA-256 → 重新 mmap 解析并全量校验 → 原子重命名；任何失败都会删除临时文件。",
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let can_write = sim_ok
                && app.sim_is_current()
                && matches!(id_preview, Some(Ok(_)))
                && !dest_empty
                && !dest_is_source
                && !app.writing;
            if ui
                .add_enabled(
                    can_write,
                    MaterialButton::filled("写入新存档（不覆盖原存档）"),
                )
                .clicked()
            {
                start = true;
            }
            if app.writing {
                ui.spinner();
                ui.label(
                    RichText::new("正在写入新存档并重新解析校验…（大存档约需数秒）")
                        .size(12.5)
                        .color(col(ctx, ColorRole::Primary)),
                );
            }
            if !sim_ok {
                warn_banner(ui, "模拟存在错误，无法写入。");
            }
        });
        let _ = (&source_sha, now);
    });

    if pick_dest {
        let mut dlg = rfd::FileDialog::new()
            .set_title("选择新存档输出路径（不要覆盖原存档）")
            .add_filter("HOI4 存档", &["hoi4"])
            .set_file_name(
                std::path::Path::new(app.dest_input.trim())
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "save_fleetforge.hoi4".into()),
            );
        if let Some(parent) = source_path.parent() {
            dlg = dlg.set_directory(parent);
        }
        if let Some(p) = dlg.save_file() {
            app.dest_input = p.to_string_lossy().into_owned();
            app.dest_auto = false;
        }
    }
    if start {
        app.start_write(ctx);
    }

    // ---- 写入结果 ----
    if let Some(res) = write_result {
        ui.add_space(12.0);
        match res {
            Ok(out) => {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            MaterialIcon::new("check_circle")
                                .size(22.0)
                                .color(col(ctx, ColorRole::Primary)),
                        );
                        section_title(ui, "写入完成并通过全量校验");
                    });
                    ui.add_space(6.0);
                    kv_row(ui, "输出存档", &out.path.to_string_lossy());
                    kv_row(ui, "大小", &fmt_bytes(out.bytes));
                    kv_row(ui, "输出 SHA-256", &out.sha256);
                    kv_row(
                        ui,
                        "原存档 SHA-256（写前 / 写后）",
                        &format!("{} / {}", out.source_sha256_before, out.source_sha256_after),
                    );
                    if out.source_sha256_before == out.source_sha256_after {
                        ui.add_space(4.0);
                        info_banner(ui, "原存档前后 SHA-256 完全一致：未被修改。");
                    }
                    ui.add_space(6.0);
                    kv_row(
                        ui,
                        "被替换的旧玩家舰队",
                        &format!("{:?}", out.report.source_fleets),
                    );
                    kv_row(
                        ui,
                        "navy_id",
                        &format!(
                            "{} → {}（不低于全部 type-61 ID 的最大值）",
                            out.report.navy_id_before, out.report.navy_id_after
                        ),
                    );
                    kv_row(
                        ui,
                        "复用模板块",
                        &format!(
                            "舰队块 #{} / 特遣队块 #{}",
                            out.report.template_fleet_id, out.report.template_tf_id
                        ),
                    );
                    kv_row(
                        ui,
                        "输出舰船数 / 舰队数",
                        &format!(
                            "{} 艘 / {} 支 type-61 舰队",
                            out.validation.output_ships, out.validation.output_fleet_count
                        ),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("写后校验结果")
                            .size(12.5)
                            .strong()
                            .color(col(ctx, ColorRole::OnSurface)),
                    );
                    for c in &out.validation.checks {
                        ui.horizontal(|ui| {
                            ui.add(
                                MaterialIcon::new("check_circle")
                                    .size(14.0)
                                    .color(col(ctx, ColorRole::Primary)),
                            );
                            ui.label(
                                RichText::new(c)
                                    .size(12.0)
                                    .color(col(ctx, ColorRole::OnSurface)),
                            );
                        });
                    }
                    ui.add_space(8.0);
                    let mut reveal_path = None;
                    egui::CollapsingHeader::new(format!(
                        "新存档中的目标舰队（{}）",
                        out.report.target_fleets.len()
                    ))
                    .id_salt("out_fleets")
                    .default_open(true)
                    .show(ui, |ui| {
                        for f in &out.report.target_fleets {
                            ui.horizontal_wrapped(|ui| {
                                pill(
                                    ui,
                                    &format!("#{}", f.id),
                                    col(ctx, ColorRole::PrimaryContainer),
                                    None,
                                );
                                ui.label(
                                    RichText::new(&f.name)
                                        .size(12.5)
                                        .strong()
                                        .color(col(ctx, ColorRole::OnSurface)),
                                );
                                dim_label(ui, format!("{} 支特遣队", f.task_forces.len()));
                            });
                            for tf in &f.task_forces {
                                ui.horizontal_wrapped(|ui| {
                                    ui.add_space(12.0);
                                    dim_label(
                                        ui,
                                        format!(
                                            "TF #{} {} · {} 艘 · 任务 {}/{}",
                                            tf.id,
                                            tf.name,
                                            tf.ship_count,
                                            tf.mission.unwrap_or(0),
                                            tf.engagement_rule.unwrap_or(0)
                                        ),
                                    );
                                    let designs = tf
                                        .design_counts
                                        .iter()
                                        .map(|(id, n)| {
                                            format!(
                                                "{}#{}×{}",
                                                app.design_names
                                                    .get(id)
                                                    .map(|s| s.as_str())
                                                    .unwrap_or("未知设计"),
                                                id,
                                                n
                                            )
                                        })
                                        .collect::<Vec<_>>()
                                        .join(" ");
                                    dim_label(ui, designs);
                                });
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(MaterialButton::filled("在资源管理器中显示"))
                            .clicked()
                        {
                            reveal_path = Some(out.path.clone());
                        }
                        if ui.add(MaterialButton::text("打开输出所在文件夹")).clicked() {
                            if let Some(p) = out.path.parent() {
                                let _ = std::process::Command::new("explorer").arg(p).spawn();
                            }
                        }
                    });
                    if let Some(p) = reveal_path {
                        reveal = Some(p);
                    }
                });
            }
            Err(e) => {
                card(ui, |ui| {
                    section_title(ui, "写入失败");
                    ui.add_space(6.0);
                    error_banner(ui, &e);
                    ui.add_space(6.0);
                    body(ui, "临时文件已清理，原存档未被修改。");
                });
            }
        }
    }
    if let Some(p) = reveal {
        let _ = std::process::Command::new("explorer")
            .arg("/select,")
            .arg(&p)
            .spawn();
        app.toast("已在资源管理器中定位输出存档", ToastKind::Info, now);
    }
}
