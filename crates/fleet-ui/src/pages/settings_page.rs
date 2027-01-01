// SPDX-License-Identifier: AGPL-3.0-only
//! 页面 4：设置 —— 外观、舰船设计版本归并、数据目录。

use crate::app::{App, ToastKind};
use crate::dynamic_color::{self, palette_preview, DEFAULT_SEED};
use crate::theme;
use crate::widgets::*;
use eframe::egui::{self, RichText};
use egui_material3::{ColorRole, MaterialButton, MaterialSwitch};
use fleet_core::{base_design_name, design_group_key};
use std::collections::BTreeMap;

struct VersionEntry {
    id: i64,
    name: String,
    version: i64,
    count: usize,
}

struct GroupPreview {
    base_name: String,
    hull: String,
    versions: Vec<VersionEntry>,
    total: usize,
}

struct DesignGroupPreview {
    total_designs: usize,
    total_groups: usize,
    merged: Vec<GroupPreview>,
}

fn group_preview(app: &App) -> Option<DesignGroupPreview> {
    let loaded = app.loaded.as_ref()?;
    let mut map: BTreeMap<String, GroupPreview> = BTreeMap::new();
    let mut total_designs = 0usize;
    for d in &loaded.index.designs {
        let count = app.design_counts.get(&d.id).copied().unwrap_or(0);
        if count == 0 {
            continue;
        }
        total_designs += 1;
        let key = design_group_key(&d.name, &d.hull);
        let entry = map.entry(key).or_insert_with(|| GroupPreview {
            base_name: base_design_name(&d.name),
            hull: d.hull.clone(),
            versions: Vec::new(),
            total: 0,
        });
        entry.total += count;
        entry.versions.push(VersionEntry {
            id: d.id,
            name: d.name.clone(),
            version: d.version.unwrap_or(0),
            count,
        });
    }
    let total_groups = map.len();
    let mut merged: Vec<GroupPreview> =
        map.into_values().filter(|g| g.versions.len() > 1).collect();
    for g in &mut merged {
        g.versions
            .sort_by(|a, b| b.version.cmp(&a.version).then_with(|| a.id.cmp(&b.id)));
    }
    merged.sort_by(|a, b| {
        b.total
            .cmp(&a.total)
            .then_with(|| a.base_name.cmp(&b.base_name))
    });
    Some(DesignGroupPreview {
        total_designs,
        total_groups,
        merged,
    })
}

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
                        "设置",
                        "外观、舰船设计归并选项与数据目录；所有设置立即生效并保存到 userdata/config.json。",
                    );
                    appearance_card(app, ui, &ctx);
                    ui.add_space(12.0);
                    dynamic_color_card(app, ui, &ctx, now);
                    ui.add_space(12.0);
                    design_merge_card(app, ui, &ctx, now);
                    ui.add_space(12.0);
                    paths_card(app, ui, &ctx);
                    ui.add_space(24.0);
                });
            });
        });
}

fn appearance_card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    card(ui, |ui| {
        section_title(ui, "外观");
        ui.add_space(6.0);
        let mut dark = app.config.dark_mode;
        let resp = ui
            .add(MaterialSwitch::new(&mut dark).text("暗色主题（Material Design 3）"))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.changed() {
            app.config.dark_mode = dark;
            app.config.save(&app.paths.config_file);
            let seed = app.current_seed();
            theme::apply_mode(ctx, dark, seed);
        }
        collapsible_note(
            ui,
            "note_appearance",
            "选项说明",
            "配色采用高对比度组件层次（卡片、输入框、按钮、描边和悬停态区别明显）；按钮点击使用 Material Ripple 动画。",
        );
    });
}

fn collapsible_note(ui: &mut egui::Ui, id: &str, title: &str, text: &str) {
    egui::CollapsingHeader::new(title)
        .id_salt(id)
        .default_open(false)
        .show(ui, |ui| {
            body(ui, text);
        });
}

fn dynamic_color_card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, _now: f64) {
    let mut pick_image = false;
    let mut pick_wallpaper = false;
    let mut reset = false;
    card(ui, |ui| {
        section_title(ui, "动态取色");
        collapsible_note(
            ui,
            "note_dynamic",
            "选项说明",
            "从图片或 Windows 桌面壁纸提取主色，自动生成高对比度的 Material Design 3 配色（主色、容器色、表面层级与描边）。关闭时使用默认海军蓝。",
        );
        ui.add_space(4.0);
        let mut enabled = app.config.dynamic_color;
        let resp = ui
            .add(MaterialSwitch::new(&mut enabled).text("启用动态取色"))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.changed() {
            app.config.dynamic_color = enabled;
            app.config.save(&app.paths.config_file);
            let seed = app.current_seed();
            theme::apply_mode(ctx, app.config.dark_mode, seed);
            app.toast(
                if enabled {
                    "已启用动态取色（请选择图片或从壁纸取色）"
                } else {
                    "已关闭动态取色，恢复默认配色"
                },
                ToastKind::Info,
                App::now_of(ui),
            );
            ctx.request_repaint();
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if ui
                .add(MaterialButton::filled("选择图片并取色…"))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                pick_image = true;
            }
            if ui
                .add(MaterialButton::filled_tonal("从 Windows 桌面壁纸取色"))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                pick_wallpaper = true;
            }
            if ui
                .add(MaterialButton::text("清除动态取色"))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                reset = true;
            }
        });
        ui.add_space(8.0);
        let effective_seed = app.current_seed().unwrap_or(DEFAULT_SEED);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                RichText::new(format!(
                    "当前主色种子：{}",
                    theme::color_to_hex(effective_seed)
                ))
                .size(12.5)
                .strong()
                .color(col(ctx, ColorRole::OnSurface)),
            );
            let (rect, _) = ui.allocate_exact_size(egui::vec2(44.0, 22.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(6), effective_seed);
            ui.painter().rect_stroke(
                rect,
                egui::CornerRadius::same(6),
                egui::Stroke::new(1.0, col(ctx, ColorRole::Outline)),
                egui::StrokeKind::Inside,
            );
            if let Some(src) = &app.config.dynamic_source {
                if app.config.dynamic_color {
                    dim_label(ui, format!("来源：{}", src));
                }
            }
            if !app.config.dynamic_color {
                pill(
                    ui,
                    "使用默认海军蓝（未启用动态取色）",
                    col(ctx, ColorRole::SurfaceContainerHighest),
                    None,
                );
            } else if app.current_seed().is_none() {
                pill(
                    ui,
                    "已启用但尚未取色，当前使用默认海军蓝",
                    col(ctx, ColorRole::TertiaryContainer),
                    Some(col(ctx, ColorRole::OnTertiaryContainer)),
                );
            }
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new("配色预览")
                .size(12.0)
                .strong()
                .color(col(ctx, ColorRole::OnSurface)),
        );
        ui.add_space(2.0);
        let swatches = palette_preview(effective_seed, app.config.dark_mode);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (label, color) in swatches {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(86.0, 26.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(rect, egui::CornerRadius::same(6), color);
                    ui.painter().rect_stroke(
                        rect,
                        egui::CornerRadius::same(6),
                        egui::Stroke::new(1.0, col(ctx, ColorRole::Outline)),
                        egui::StrokeKind::Inside,
                    );
                    ui.label(
                        RichText::new(label)
                            .size(10.5)
                            .color(col(ctx, ColorRole::OnSurfaceVariant)),
                    );
                });
            }
        });
    });

    if pick_image {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("选择图片取色")
            .add_filter("图片", &["png", "jpg", "jpeg", "bmp", "webp"])
            .pick_file()
        {
            match dynamic_color::extract_seed_from_image(&path) {
                Ok(seed) => {
                    app.config.dynamic_color = true;
                    app.config.dynamic_seed = Some(theme::color_to_hex(seed));
                    app.config.dynamic_source = Some(path.to_string_lossy().into_owned());
                    app.config.save(&app.paths.config_file);
                    theme::apply_mode(ctx, app.config.dark_mode, Some(seed));
                    app.toast(
                        format!("已从图片取色：{}", theme::color_to_hex(seed)),
                        ToastKind::Success,
                        App::now_of(ui),
                    );
                    ctx.request_repaint();
                }
                Err(e) => app.toast(format!("取色失败：{e}"), ToastKind::Error, App::now_of(ui)),
            }
        }
    }
    if pick_wallpaper {
        match dynamic_color::seed_from_wallpaper() {
            Ok((seed, path)) => {
                app.config.dynamic_color = true;
                app.config.dynamic_seed = Some(theme::color_to_hex(seed));
                app.config.dynamic_source = Some(format!("桌面壁纸：{path}"));
                app.config.save(&app.paths.config_file);
                theme::apply_mode(ctx, app.config.dark_mode, Some(seed));
                app.toast(
                    format!("已从桌面壁纸取色：{}", theme::color_to_hex(seed)),
                    ToastKind::Success,
                    App::now_of(ui),
                );
                ctx.request_repaint();
            }
            Err(e) => app.toast(
                format!("桌面壁纸取色失败：{e}"),
                ToastKind::Error,
                App::now_of(ui),
            ),
        }
    }
    if reset {
        app.config.dynamic_color = false;
        app.config.dynamic_seed = None;
        app.config.dynamic_source = None;
        app.config.save(&app.paths.config_file);
        theme::apply_mode(ctx, app.config.dark_mode, None);
        app.toast(
            "已清除动态取色，恢复默认海军蓝配色",
            ToastKind::Info,
            App::now_of(ui),
        );
        ctx.request_repaint();
    }
}

fn design_merge_card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, now: f64) {
    let preview = group_preview(app);
    card(ui, |ui| {
        section_title(ui, "舰船设计归并");
        ui.add_space(6.0);
        let mut merge = app.config.merge_design_versions;
        let resp = ui
            .add(MaterialSwitch::new(&mut merge).text("将库存中同一设计的不同版本视为同一设计"))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.changed() {
            app.config.merge_design_versions = merge;
            app.on_merge_design_changed(ctx, now);
        }
        collapsible_note(
            ui,
            "note_merge",
            "选项说明与示例",
            "开启后，名称相同（忽略末尾 V1 / V2 等版本后缀）且船体相同的多个版本会被视为同一设计：库存舰船设计只显示一个合并项并累加现役数量；小队设计选择只列一个合并项；模拟时可以从该设计的全部版本中按“精锐优先”选船。关闭时不同版本按独立设计处理。\n示例：基础型巡洋舰V1 与 基础型巡洋舰V2，或同名同船体的 v2 / v16 防空巡洋舰，在开关打开后视为同一设计。",
        );
        ui.add_space(4.0);
        if let Some(p) = &preview {
            let title = format!(
                "当前存档预览（玩家现役设计 {} 个 → 合并后 {} 个；{} 组多版本设计）",
                p.total_designs,
                p.total_groups,
                p.merged.len()
            );
            egui::CollapsingHeader::new(title)
                .id_salt("merge_preview")
                .default_open(false)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        pill(
                            ui,
                            &format!("玩家现役设计 {} 个", p.total_designs),
                            col(ctx, ColorRole::SurfaceContainerHighest),
                            None,
                        );
                        pill(
                            ui,
                            &format!(
                                "{} 时显示 {} 个设计",
                                if app.config.merge_design_versions {
                                    "合并开启"
                                } else {
                                    "合并关闭"
                                },
                                if app.config.merge_design_versions {
                                    p.total_groups
                                } else {
                                    p.total_designs
                                }
                            ),
                            col(ctx, ColorRole::PrimaryContainer),
                            Some(col(ctx, ColorRole::OnPrimaryContainer)),
                        );
                    });
                    ui.add_space(6.0);
                    if p.merged.is_empty() {
                        dim_label(ui, "当前存档没有同名且同船体的多版本设计。");
                    } else {
                        ui.label(
                            RichText::new(format!(
                                "将视为同一设计的多版本组（{} 组）",
                                p.merged.len()
                            ))
                            .size(12.5)
                            .strong()
                            .color(col(ctx, ColorRole::OnSurface)),
                        );
                        ui.add_space(4.0);
                        for g in &p.merged {
                            tonal_card(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.label(
                                        RichText::new(&g.base_name)
                                            .size(13.0)
                                            .strong()
                                            .color(col(ctx, ColorRole::OnSurface)),
                                    );
                                    pill(
                                        ui,
                                        &g.hull,
                                        col(ctx, ColorRole::SurfaceContainerHighest),
                                        None,
                                    );
                                    pill(
                                        ui,
                                        &format!("{} 个版本 · 共 {} 艘", g.versions.len(), g.total),
                                        col(ctx, ColorRole::Primary),
                                        Some(col(ctx, ColorRole::OnPrimary)),
                                    );
                                });
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    for v in &g.versions {
                                        pill(
                                            ui,
                                            &format!(
                                                "{} v{} · #{} · 现役 {}",
                                                v.name, v.version, v.id, v.count
                                            ),
                                            col(ctx, ColorRole::SurfaceContainerHighest),
                                            None,
                                        );
                                    }
                                });
                            });
                            ui.add_space(6.0);
                        }
                    }
                });
        } else {
            dim_label(ui, "读取存档后可在此预览将合并的版本组。");
        }
    });
}

fn paths_card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    card(ui, |ui| {
        section_title(ui, "界面与数据目录");
        ui.add_space(6.0);
        kv_row(ui, "程序基准目录", &app.paths.base.to_string_lossy());
        kv_row(
            ui,
            "用户数据目录",
            &format!(
                "{}（{}）",
                app.paths.userdata.to_string_lossy(),
                if app.paths.portable_userdata {
                    "便携目录可写"
                } else {
                    "便携目录不可写，已回退到 LocalAppData"
                }
            ),
        );
        kv_row(ui, "我的模板库", &app.paths.templates.to_string_lossy());
        kv_row(ui, "中文字体", &app.paths.font_file.to_string_lossy());
        kv_row(ui, "主题文件", &app.paths.theme_file.to_string_lossy());
        kv_row(ui, "配置文件", &app.paths.config_file.to_string_lossy());
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if ui
                .add(MaterialButton::text("打开用户数据目录"))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                let dir = app.paths.userdata.clone();
                let _ = std::process::Command::new("explorer").arg(dir).spawn();
                app.toast(
                    "已在资源管理器中打开用户数据目录",
                    ToastKind::Info,
                    App::now_of(ui),
                );
            }
            if ui
                .add(MaterialButton::text("前往“存档”页修改游戏目录"))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                app.page_idx = 0;
            }
        });
        let _ = ctx;
    });
}
