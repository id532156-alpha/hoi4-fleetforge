// SPDX-License-Identifier: AGPL-3.0-only
//! 页面 2：分享与导入 —— 导出单舰队 `.fleet` / 分享包 `.fleetp`，导入与模板库管理。

use crate::app::{App, PendingImport, ToastKind};
use crate::widgets::*;
use eframe::egui::{self, RichText};
use egui_material3::{ColorRole, MaterialButton};
use fleet_format::{
    export_fleet_file, export_pack_file, import_fleet_file, import_pack_file, sanitize_filename,
    FleetDef, FLEET_EXT, PACK_EXT,
};

fn fleet_summary(f: &FleetDef) -> String {
    if f.is_reserve() {
        format!(
            "预备役 · 每队最多 {} 艘 · 任务 {} / 交战 {}",
            f.reserve_max_ships.unwrap_or(100),
            f.mission,
            f.engagement_rule
        )
    } else {
        let mut total = 0u32;
        let squads = f.squads.len();
        for sq in &f.squads {
            total += sq.total_count();
        }
        format!("战斗 · {squads} 个小队（= {squads} 支特遣队） · 共 {total} 艘")
    }
}

fn squad_designs_text(f: &FleetDef) -> String {
    let mut seen: Vec<String> = Vec::new();
    for sq in &f.squads {
        for d in &sq.designs {
            let name = if d.name.trim().is_empty() {
                d.hull.as_str()
            } else {
                d.name.as_str()
            };
            let s = format!("{}×{}", name, d.count);
            if !seen.contains(&s) {
                seen.push(s);
            }
        }
    }
    if seen.is_empty() {
        "无配比".into()
    } else {
        seen.join("  ")
    }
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
                        "分享与导入",
                        "单舰队保存为 .fleet（UTF-8 JSON），打包为 .fleetp（标准 ZIP，含 manifest.json 与 SHA-256）。模板以可移植描述符保存舰艇设计，不写死设计 ID。",
                    );
                    meta_card(app, ui, &ctx, now);
                    ui.add_space(12.0);
                    export_card(app, ui, &ctx, now);
                    ui.add_space(12.0);
                    import_card(app, ui, &ctx, now);
                    ui.add_space(12.0);
                    library_card(app, ui, &ctx, now);
                    ui.add_space(24.0);
                });
            });
        });
}

fn meta_card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, now: f64) {
    let mut changed = false;
    card(ui, |ui| {
        section_title(ui, "1 · 当前模板信息");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(
                RichText::new("模板名称")
                    .size(12.0)
                    .color(col(ctx, ColorRole::OnSurfaceVariant)),
            );
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut app.pack.name)
                        .desired_width(220.0)
                        .hint_text("例如：德国标准"),
                )
                .changed();
            ui.add_space(10.0);
            ui.label(
                RichText::new("版本")
                    .size(12.0)
                    .color(col(ctx, ColorRole::OnSurfaceVariant)),
            );
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut app.pack.version)
                        .desired_width(90.0)
                        .hint_text("1.0"),
                )
                .changed();
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("作者")
                    .size(12.0)
                    .color(col(ctx, ColorRole::OnSurfaceVariant)),
            );
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut app.pack.author)
                        .desired_width(220.0)
                        .hint_text("作者署名"),
                )
                .changed();
            ui.add_space(10.0);
            ui.label(
                RichText::new("舰队数量")
                    .size(12.0)
                    .color(col(ctx, ColorRole::OnSurfaceVariant)),
            );
            dim_label(ui, format!("{} 支（含预备役）", app.pack.fleets.len()));
        });
        ui.label(
            RichText::new("描述")
                .size(12.0)
                .color(col(ctx, ColorRole::OnSurfaceVariant)),
        );
        let desc_w = (ui.available_width() - 4.0).max(240.0);
        ui.add(
            egui::TextEdit::multiline(&mut app.pack.description)
                .desired_width(desc_w)
                .desired_rows(2)
                .hint_text("模板说明（可选）"),
        );
        ui.add_space(8.0);
        divider(ui);
        ui.add_space(6.0);
        for (i, f) in app.pack.fleets.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                pill(
                    ui,
                    &format!("{}", i + 1),
                    col(ctx, ColorRole::Primary),
                    Some(col(ctx, ColorRole::OnPrimary)),
                );
                ui.label(
                    RichText::new(&f.name)
                        .size(12.5)
                        .strong()
                        .color(col(ctx, ColorRole::OnSurface)),
                );
                pill(
                    ui,
                    if f.is_reserve() {
                        "预备役"
                    } else {
                        "战斗"
                    },
                    col(ctx, ColorRole::SurfaceContainerHighest),
                    None,
                );
                dim_label(ui, fleet_summary(f));
                if !f.is_reserve() {
                    dim_label(ui, format!("配比：{}", squad_designs_text(f)));
                }
            });
        }
        let errs = app.pack.validate();
        if !errs.is_empty() {
            ui.add_space(6.0);
            for e in &errs {
                error_banner(ui, &format!("模板校验：{e}"));
            }
        }
    });
    if changed {
        app.mark_edited(ctx, now);
    }
}

fn export_card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, now: f64) {
    card(ui, |ui| {
        section_title(ui, "2 · 导出分享");
        ui.add_space(4.0);
        info_banner(ui, "导出内容只包含舰艇设计配比与模板设定。");
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            // 单舰队 .fleet
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() * 0.48);
                ui.label(
                    RichText::new("单舰队模板（.fleet）")
                        .size(13.0)
                        .strong()
                        .color(col(ctx, ColorRole::OnSurface)),
                );
                ui.add_space(4.0);
                if app.pack.fleets.is_empty() {
                    body(ui, "当前模板没有舰队可导出。");
                } else {
                    if app.share_fleet_idx >= app.pack.fleets.len() {
                        app.share_fleet_idx = 0;
                    }
                    let sel_name = app
                        .pack
                        .fleets
                        .get(app.share_fleet_idx)
                        .map(|f| format!("{} · {}", f.name, if f.is_reserve() { "预备役" } else { "战斗" }))
                        .unwrap_or_else(|| "选择舰队".into());
                    egui::ComboBox::from_id_salt("share_fleet_pick")
                        .selected_text(sel_name)
                        .width(260.0)
                        .show_ui(ui, |ui| {
                            for (i, f) in app.pack.fleets.iter().enumerate() {
                                ui.selectable_value(
                                    &mut app.share_fleet_idx,
                                    i,
                                    format!(
                                        "{} · {}",
                                        f.name,
                                        if f.is_reserve() { "预备役" } else { "战斗" }
                                    ),
                                );
                            }
                        });
                    if let Some(f) = app.pack.fleets.get(app.share_fleet_idx) {
                        ui.add_space(4.0);
                        dim_label(ui, fleet_summary(f));
                        if !f.is_reserve() {
                            dim_label(ui, format!("配比：{}", squad_designs_text(f)));
                        }
                    }
                    ui.add_space(6.0);
                    if ui
                        .add_enabled(
                            app.pack.validate().is_empty(),
                            MaterialButton::filled("导出单舰队 .fleet"),
                        )
                        .clicked()
                    {
                        let Some(def) = app.pack.fleets.get(app.share_fleet_idx).cloned() else {
                            return;
                        };
                        let default_name = format!(
                            "{}.{}",
                            sanitize_filename(&def.name, "fleet"),
                            FLEET_EXT
                        );
                        if let Some(path) = rfd::FileDialog::new()
                            .set_title("导出单舰队模板")
                            .add_filter("HOI4 FleetForge 单舰队模板", &[FLEET_EXT])
                            .set_file_name(&default_name)
                            .save_file()
                        {
                            let mut path = path;
                            if path.extension().is_none() {
                                path.set_extension(FLEET_EXT);
                            }
                            match export_fleet_file(&def, &path) {
                                Ok(()) => app.toast(
                                    format!("已导出单舰队模板：{}", path.display()),
                                    ToastKind::Success,
                                    now,
                                ),
                                Err(e) => app.toast(
                                    format!("导出失败：{e}"),
                                    ToastKind::Error,
                                    now,
                                ),
                            }
                        }
                    }
                }
            });
            ui.add_space(16.0);
            ui.separator();
            ui.add_space(16.0);
            // 分享包 .fleetp
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("分享包（.fleetp）")
                        .size(13.0)
                        .strong()
                        .color(col(ctx, ColorRole::OnSurface)),
                );
                ui.add_space(4.0);
                body(
                    ui,
                    "标准 ZIP 文件：manifest.json（名称、作者、版本、模板清单、SHA-256 校验和）+ fleets/*.fleet。",
                );
                ui.add_space(4.0);
                dim_label(
                    ui,
                    format!(
                        "将导出 {} 支舰队：{}",
                        app.pack.fleets.len(),
                        app.pack
                            .fleets
                            .iter()
                            .map(|f| f.name.as_str())
                            .collect::<Vec<_>>()
                            .join("、")
                    ),
                );
                ui.add_space(6.0);
                if ui
                    .add_enabled(
                        app.pack.validate().is_empty(),
                        MaterialButton::filled("导出分享包 .fleetp"),
                    )
                    .clicked()
                {
                    let default_name = format!(
                        "{}.{}",
                        sanitize_filename(&app.pack.name, "template"),
                        PACK_EXT
                    );
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title("导出分享包")
                        .add_filter("HOI4 FleetForge 分享包", &[PACK_EXT])
                        .set_file_name(&default_name)
                        .save_file()
                    {
                        let mut path = path;
                        if path.extension().is_none() {
                            path.set_extension(PACK_EXT);
                        }
                        match export_pack_file(&app.pack, &path) {
                            Ok(()) => app.toast(
                                format!("已导出分享包：{}", path.display()),
                                ToastKind::Success,
                                now,
                            ),
                            Err(e) => app.toast(
                                format!("导出失败：{e}"),
                                ToastKind::Error,
                                now,
                            ),
                        }
                    }
                }
                ui.add_space(6.0);
                if ui
                    .add_enabled(
                        app.pack.validate().is_empty(),
                        MaterialButton::filled_tonal("保存到我的模板库"),
                    )
                    .clicked()
                {
                    app.save_current_to_library(ctx, now);
                }
            });
        });
    });
}

fn import_card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, now: f64) {
    let mut import_fleet = false;
    let mut import_pack = false;
    card(ui, |ui| {
        section_title(ui, "3 · 导入与校验");
        ui.add_space(4.0);
        body(
            ui,
            "导入会校验格式版本、字段合法性、ZIP 路径穿越与解压大小上限，并核对 manifest 中每个文件的 SHA-256。",
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .add(MaterialButton::filled("导入单舰队 (.fleet)"))
                .clicked()
            {
                import_fleet = true;
            }
            if ui
                .add(MaterialButton::filled("导入分享包 (.fleetp)"))
                .clicked()
            {
                import_pack = true;
            }
            if ui.add(MaterialButton::text("添加到我的模板库")).clicked() {
                app.save_current_to_library(ctx, now);
            }
        });

        let mut apply_import: Option<bool> = None; // Some(true)=替换当前, Some(false)=仅加入模板库
        let mut cancel_import = false;
        if let Some(pending) = &app.pending_import {
            ui.add_space(10.0);
            tonal_card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("待导入分享包：{}", pending.pack.name))
                            .size(13.5)
                            .strong()
                            .color(col(ctx, ColorRole::OnSurface)),
                    );
                    pill(
                        ui,
                        &format!("v{}", pending.pack.version),
                        col(ctx, ColorRole::SurfaceContainerHighest),
                        None,
                    );
                });
                dim_label(
                    ui,
                    format!(
                        "作者：{} · {} 支舰队{}",
                        if pending.pack.author.trim().is_empty() {
                            "未署名"
                        } else {
                            pending.pack.author.as_str()
                        },
                        pending.pack.fleets.len(),
                        pending
                            .source_path
                            .as_ref()
                            .map(|p| format!(" · 来源 {}", p.display()))
                            .unwrap_or_default()
                    ),
                );
                if !pending.pack.description.trim().is_empty() {
                    ui.add_space(2.0);
                    body(ui, &pending.pack.description);
                }
                ui.add_space(6.0);
                for f in &pending.pack.fleets {
                    ui.horizontal_wrapped(|ui| {
                        pill(
                            ui,
                            if f.is_reserve() {
                                "预备役"
                            } else {
                                "战斗"
                            },
                            col(ctx, ColorRole::SurfaceContainerHighest),
                            None,
                        );
                        ui.label(
                            RichText::new(&f.name)
                                .size(12.0)
                                .strong()
                                .color(col(ctx, ColorRole::OnSurface)),
                        );
                        dim_label(ui, fleet_summary(f));
                        if !f.is_reserve() {
                            dim_label(ui, format!("配比：{}", squad_designs_text(f)));
                        }
                    });
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(MaterialButton::filled("载入此模板（替换当前）"))
                        .clicked()
                    {
                        apply_import = Some(true);
                    }
                    if ui
                        .add(MaterialButton::filled_tonal("加入我的模板库"))
                        .clicked()
                    {
                        apply_import = Some(false);
                    }
                    if ui.add(MaterialButton::text("取消")).clicked() {
                        cancel_import = true;
                    }
                });
            });
        }
        if cancel_import {
            app.pending_import = None;
        }
        if let Some(replace) = apply_import {
            if let Some(pending) = app.pending_import.take() {
                if replace {
                    let mut pack = pending.pack;
                    if pack.author.trim().is_empty() {
                        pack.author = app.config.author.clone();
                    }
                    app.pack = pack;
                    app.selected_fleet = 0;
                    app.share_fleet_idx = 0;
                    app.mark_edited(ctx, now);
                    app.toast(
                        format!("已载入分享包模板：{}", app.pack.name),
                        ToastKind::Success,
                        now,
                    );
                } else {
                    let file = format!(
                        "{}.{}",
                        sanitize_filename(&pending.pack.name, "导入模板"),
                        PACK_EXT
                    );
                    let path = app.paths.templates.join(file);
                    match export_pack_file(&pending.pack, &path) {
                        Ok(()) => {
                            app.refresh_templates();
                            app.pending_import = None;
                            app.toast(
                                format!("已加入我的模板库：{}", path.display()),
                                ToastKind::Success,
                                now,
                            );
                        }
                        Err(e) => app.toast(format!("写入模板库失败：{e}"), ToastKind::Error, now),
                    }
                }
            }
        }
        let _ = (ctx, now);
    });
    if import_fleet {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("导入单舰队模板")
            .add_filter("HOI4 FleetForge 单舰队模板", &[FLEET_EXT])
            .pick_file()
        {
            match import_fleet_file(&path) {
                Ok(mut def) => {
                    // 避免与现有舰队重名；可自动查找空闲名称
                    if app.pack.fleets.iter().any(|f| f.name == def.name) {
                        if def.is_reserve() && app.pack.fleets.iter().any(|f| f.is_reserve()) {
                            app.toast(
                                "当前模板已有预备役舰队，不能再导入第二个预备役舰队",
                                ToastKind::Error,
                                now,
                            );
                            return;
                        }
                        let base = def.name.clone();
                        let mut k = 2;
                        while app.pack.fleets.iter().any(|f| f.name == def.name) {
                            def.name = format!("{base}（导入 {k}）");
                            k += 1;
                        }
                    }
                    app.pack.fleets.push(def);
                    let last = app.pack.fleets.len() - 1;
                    app.selected_fleet = last;
                    app.share_fleet_idx = last;
                    app.mark_edited(ctx, now);
                    app.toast(
                        format!("已导入单舰队模板：{}", app.pack.fleets[last].name),
                        ToastKind::Success,
                        now,
                    );
                }
                Err(e) => app.toast(format!("导入失败：{e}"), ToastKind::Error, now),
            }
        }
    }
    if import_pack {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("导入分享包")
            .add_filter("HOI4 FleetForge 分享包", &[PACK_EXT])
            .pick_file()
        {
            match import_pack_file(&path) {
                Ok(pack) => {
                    app.pending_import = Some(PendingImport {
                        pack,
                        source_path: Some(path),
                    });
                    app.toast("分享包校验通过，请确认载入方式", ToastKind::Info, now);
                }
                Err(e) => app.toast(format!("分享包校验失败：{e}"), ToastKind::Error, now),
            }
        }
    }
}

fn library_card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, now: f64) {
    let mut refresh = false;
    let mut load_idx: Option<usize> = None;
    let mut delete_idx: Option<usize> = None;
    card(ui, |ui| {
        ui.horizontal(|ui| {
            section_title(ui, "4 · 我的模板库（userdata/templates/）");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(MaterialButton::outlined("刷新")).clicked() {
                    refresh = true;
                }
            });
        });
        ui.add_space(6.0);
        if app.templates.is_empty() {
            body(
                ui,
                "模板库为空。可把当前模板“保存到我的模板库”，或导入 .fleetp 分享包。",
            );
        }
        for (i, t) in app.templates.iter().enumerate() {
            let is_current = app.pack.name == t.name
                && t.pack
                    .as_ref()
                    .map(|p| p.fleets == app.pack.fleets)
                    .unwrap_or(false);
            tonal_card(ui, |ui| {
                ui.horizontal(|ui| {
                    pill(
                        ui,
                        "我的模板",
                        col(ctx, ColorRole::SecondaryContainer),
                        None,
                    );
                    ui.label(
                        RichText::new(&t.name)
                            .size(13.0)
                            .strong()
                            .color(col(ctx, ColorRole::OnSurface)),
                    );
                    if let Some(p) = &t.pack {
                        dim_label(
                            ui,
                            format!(
                                "{} 支舰队 · 版本 {} · 作者 {}",
                                p.fleets.len(),
                                if p.version.is_empty() {
                                    "-"
                                } else {
                                    &p.version
                                },
                                if p.author.is_empty() { "-" } else { &p.author }
                            ),
                        );
                    }
                    if is_current {
                        pill(
                            ui,
                            "当前",
                            col(ctx, ColorRole::Primary),
                            Some(col(ctx, ColorRole::OnPrimary)),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(MaterialButton::text("删除")).clicked() {
                            delete_idx = Some(i);
                        }
                        if ui
                            .add_enabled(t.pack.is_some(), MaterialButton::filled_tonal("载入"))
                            .clicked()
                        {
                            load_idx = Some(i);
                        }
                    });
                });
                if let Some(e) = &t.error {
                    error_banner(ui, &format!("无法读取：{e}"));
                }
                dim_label(ui, t.path.to_string_lossy().to_string());
            });
            ui.add_space(4.0);
        }
    });
    if refresh {
        app.refresh_templates();
        app.toast("模板库已刷新", ToastKind::Info, now);
    }
    if let Some(i) = load_idx {
        app.load_template_entry(i, ctx, now);
    }
    if let Some(i) = delete_idx {
        app.delete_user_template(i, now);
    }
}
