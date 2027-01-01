// SPDX-License-Identifier: AGPL-3.0-only
//! 页面 0：存档选择、读取结果、游戏数据目录与界面设置。

use crate::app::App;
use crate::widgets::*;
use eframe::egui::{self, RichText};
use egui_material3::{ColorRole, MaterialButton};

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
                        "存档",
                        "选择 HOI4 二进制存档并读取现役舰船；原存档只读，工具只会另存新文件，绝不覆盖原存档。",
                    );
                    save_select_card(app, ui, &ctx, now);
                    ui.add_space(12.0);
                    if app.loaded.is_some() {
                        load_result_card(app, ui, &ctx, now);
                        ui.add_space(12.0);
                    }
                    game_data_card(app, ui, &ctx, now);
                    ui.add_space(24.0);
                });
            });
        });
}

fn save_select_card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, _now: f64) {
    card(ui, |ui| {
        section_title(ui, "1 · 选择存档文件");
        ui.add_space(6.0);
        let mut browse = false;
        let mut start = false;
        let mut apply_tag = false;
        ui.add_enabled_ui(!app.loading, |ui| {
            ui.horizontal(|ui| {
                let btn_w = 210.0;
                let edit_w = (ui.available_width() - btn_w).max(200.0);
                ui.add(
                    egui::TextEdit::singleline(&mut app.save_path_input)
                        .hint_text(r"C:\Users\...\Documents\Paradox Interactive\Hearts of Iron IV\save games\xxx.hoi4")
                        .desired_width(edit_w),
                );
                if ui.add(MaterialButton::outlined("浏览…")).clicked() {
                    browse = true;
                }
                if ui.add(MaterialButton::filled("读取存档")).clicked() {
                    start = true;
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("玩家标签")
                        .size(12.5)
                        .color(col(ctx, ColorRole::OnSurfaceVariant)),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut app.player_tag_input)
                        .desired_width(72.0)
                        .char_limit(3),
                );
                let can_apply = app.loaded.is_some()
                    && app.loaded.as_ref().map(|l| l.player.as_str())
                        != Some(app.player_tag_input.trim().to_uppercase().as_str());
                if ui
                    .add_enabled(can_apply, MaterialButton::filled_tonal("应用标签"))
                    .clicked()
                {
                    apply_tag = true;
                }
                body(
                    ui,
                    "读取后可在下方点击标签快速切换；只整编属于该标签的 type-61 舰队。",
                );
            });
        });
        if apply_tag {
            let tag = app.player_tag_input.trim().to_uppercase();
            app.apply_player_tag(tag, ctx);
        }
        if browse {
            let mut dlg = rfd::FileDialog::new().add_filter("HOI4 存档", &["hoi4"]);
            if let Some(p) = std::path::Path::new(app.save_path_input.trim()).parent() {
                if p.is_dir() {
                    dlg = dlg.set_directory(p);
                }
            }
            if let Some(p) = dlg.pick_file() {
                app.save_path_input = p.to_string_lossy().into_owned();
                start = true;
            }
        }
        if start {
            app.start_load(ctx);
        }

        if app.loading {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(&app.load_progress)
                        .size(12.5)
                        .color(col(ctx, ColorRole::Primary)),
                );
            });
        }
        if let Some(err) = &app.load_err {
            ui.add_space(8.0);
            error_banner(ui, err);
        }
        if let Some(loaded) = &app.loaded {
            ui.add_space(10.0);
            divider(ui);
            ui.add_space(8.0);
            let mut switch: Option<String> = None;
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("可用标签：")
                        .size(12.0)
                        .color(col(ctx, ColorRole::OnSurfaceVariant)),
                );
                for (tag, count) in &loaded.available_tags {
                    let selected = loaded.player == *tag;
                    let label = format!("{tag} · {count} 艘");
                    if clickable_chip(ui, &label, selected) && !selected {
                        switch = Some(tag.clone());
                    }
                }
            });
            if let Some(tag) = switch {
                app.apply_player_tag(tag, ctx);
            }
        }
    });
}

fn load_result_card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, _now: f64) {
    card(ui, |ui| {
        section_title(ui, "2 · 读取结果");
        ui.add_space(6.0);
        let owned_design_count = app.design_counts.len();
        let Some(loaded) = &app.loaded else { return };
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} 支 type-61 舰队 · {} 支战区引用 · {} 个 type-61 ID · {} 个玩家设计（仅现役舰船，不含生产线）",
                    loaded.index.fleets.len(),
                    loaded.index.references.len(),
                    loaded.index.type61_ids.len(),
                    owned_design_count
                ))
                .size(13.0)
                .strong()
                .color(col(ctx, ColorRole::OnSurface)),
            );
        });
        ui.add_space(4.0);
        kv_row(ui, "存档文件", &loaded.path.to_string_lossy());
        kv_row(
            ui,
            "大小 / SHA-256",
            &format!("{} · {}", fmt_bytes(loaded.size), loaded.sha256),
        );
        kv_row(
            ui,
            "索引耗时",
            &format!(
                "{:.0} ms（已使用 mmap 只读映射，未复制整份存档）",
                loaded.index_ms
            ),
        );
        kv_row(
            ui,
            "navy_id 计数器",
            &format!("{}", loaded.index.navy_id.value),
        );
        kv_row(
            ui,
            "玩家舰船池",
            &format!(
                "{} 艘已拥有现役舰船（不含生产线），来自 {} 支舰队：{:?}",
                loaded.pool.len(),
                loaded.pool_fleet_ids.len(),
                loaded.pool_fleet_ids
            ),
        );
        if loaded.pool.is_empty() {
            ui.add_space(8.0);
            warn_banner(
                ui,
                "该标签下没有可整编的现役舰船（仅处理 type-61 舰队，且特遣队需全部为 type-61）。请在上方切换到其他标签，例如德国通常为 GER。",
            );
        }
        if !loaded.pool_warnings.is_empty() {
            ui.add_space(8.0);
            for w in &loaded.pool_warnings {
                warn_banner(ui, w);
            }
        }
        ui.add_space(8.0);
        body(
            ui,
            "按需求说明：不读取、不显示每艘舰船的耐久（strength）与所在位置（location）；这些字段只作为不透明字节随舰船块原样搬运。",
        );
        let _ = ctx;
    });
}

fn game_data_card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, now: f64) {
    card(ui, |ui| {
        section_title(ui, "3 · 游戏数据（船体、模块与已启用 mod）");
        ui.add_space(4.0);
        body(
            ui,
            "数值引擎按游戏目录与 dlc_load.json 的加载顺序、replace_path 读取白名单目录（common/units/equipment 下的船体与模块），并按船体原型 + parent 继承 + 模块效果计算最终数值。",
        );
        ui.add_space(8.0);
        let mut pick_game = false;
        let mut pick_user = false;
        egui::Grid::new("gd_paths")
            .num_columns(3)
            .spacing([8.0, 8.0])
            .show(ui, |ui| {
                ui.label(
                    RichText::new("游戏根目录")
                        .size(12.5)
                        .color(col(ctx, ColorRole::OnSurfaceVariant)),
                );
                ui.add(egui::TextEdit::singleline(&mut app.config.game_root).desired_width(620.0));
                if ui.add(MaterialButton::outlined("浏览…")).clicked() {
                    pick_game = true;
                }
                ui.end_row();
                ui.label(
                    RichText::new("用户目录")
                        .size(12.5)
                        .color(col(ctx, ColorRole::OnSurfaceVariant)),
                );
                ui.add(egui::TextEdit::singleline(&mut app.config.user_dir).desired_width(620.0));
                if ui.add(MaterialButton::outlined("浏览…")).clicked() {
                    pick_user = true;
                }
                ui.end_row();
            });
        if pick_game {
            if let Some(p) = rfd::FileDialog::new()
                .set_title("选择 HOI4 游戏根目录")
                .pick_folder()
            {
                app.config.game_root = p.to_string_lossy().into_owned();
            }
        }
        if pick_user {
            if let Some(p) = rfd::FileDialog::new()
                .set_title("选择 HOI4 用户目录（含 dlc_load.json 与 mod/）")
                .pick_folder()
            {
                app.config.user_dir = p.to_string_lossy().into_owned();
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let can_reload = app.loaded.is_some() && !app.data_loading;
            if ui
                .add_enabled(can_reload, MaterialButton::filled("保存设置并重新加载数据"))
                .clicked()
            {
                app.start_reload_data(ctx, false);
            }
            if ui
                .add_enabled(can_reload, MaterialButton::filled_tonal("清除缓存并重载"))
                .clicked()
            {
                app.start_reload_data(ctx, true);
            }
            if app.loaded.is_none() {
                body(ui, "读取存档后可用");
            } else if app.data_loading {
                ui.spinner();
                ui.label(
                    RichText::new(&app.data_progress)
                        .size(12.0)
                        .color(col(ctx, ColorRole::Primary)),
                );
            }
        });
        if let Some(data) = &app.data {
            ui.add_space(10.0);
            divider(ui);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "船体 {} 个 · 模块 {} 个 · 扫描文件 {} 个 · 数据源 {} · 加载 {:.0} ms · 评估 {:.0} ms",
                        data.hulls.len(),
                        data.modules.len(),
                        data.files.len(),
                        &data.source_key[..12.min(data.source_key.len())],
                        app.data_times.0,
                        app.data_times.1
                    ))
                    .size(12.5)
                    .color(col(ctx, ColorRole::OnSurface)),
                );
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("已启用 mod（{}）：", data.enabled_mods.len()))
                        .size(12.0)
                        .color(col(ctx, ColorRole::OnSurfaceVariant)),
                );
                for m in &data.enabled_mods {
                    pill(ui, m, col(ctx, ColorRole::SurfaceContainerHighest), None);
                }
            });
            if !data.warnings.is_empty() {
                ui.add_space(6.0);
                for w in &data.warnings {
                    warn_banner(ui, w);
                }
            }
            egui::CollapsingHeader::new(format!("已解析的数据文件（{}）", data.files.len()))
                .id_salt("gd_files")
                .show(ui, |ui| {
                    for f in &data.files {
                        dim_label(ui, f);
                    }
                });
        }
        let _ = now;
    });
}
