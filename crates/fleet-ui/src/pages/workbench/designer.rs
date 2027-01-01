// SPDX-License-Identifier: AGPL-3.0-only
//! 编成工作台中间：舰队设计器。

use super::shared::*;
use crate::app::App;
use crate::widgets::*;
use eframe::egui::{self, RichText};
use egui_material3::{ColorRole, MaterialButton};
use fleet_format::{DesignQuota, FleetDef, Squad};
use hoi4_data::DISPLAY_STATS;

pub fn designer_panel(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let now = App::now_of(ui);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width((width - 16.0).max(320.0));
                    template_bar(app, ui, &ctx, now);
                    ui.add_space(10.0);
                    fleet_switcher(app, ui, &ctx, now);
                    ui.add_space(10.0);
                    fleet_editor(app, ui, &ctx, now);
                    ui.add_space(12.0);
                    design_detail(app, ui, &ctx, now);
                    ui.add_space(16.0);
                });
            });
        });
}

fn template_bar(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, now: f64) {
    let mut changed = false;
    let mut load_pick = false;
    let mut save_lib = false;
    let mut new_blank = false;
    card(ui, |ui| {
        ui.horizontal(|ui| {
            section_title(ui, "舰队设计器");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(MaterialButton::outlined("新建空白"))
                    .on_hover_text("新建一个包含空白战斗舰队与预备役舰队的模板")
                    .clicked()
                {
                    new_blank = true;
                }
                if ui
                    .add(MaterialButton::filled_tonal("保存到我的模板库"))
                    .on_hover_text("把当前模板保存为 userdata/templates/<名称>.fleetp")
                    .clicked()
                {
                    save_lib = true;
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("模板库")
                    .size(12.0)
                    .color(col(ctx, ColorRole::OnSurfaceVariant)),
            );
            let cur_text = app
                .template_pick
                .and_then(|i| app.templates.get(i))
                .map(|t| format!("[{}] {}", if t.error.is_some() { "✕" } else { "✓" }, t.name))
                .unwrap_or_else(|| "选择我的模板…".into());
            egui::ComboBox::from_id_salt("template_pick")
                .selected_text(cur_text)
                .width(200.0)
                .show_ui(ui, |ui| {
                    if app.templates.is_empty() {
                        ui.label("我的模板库为空");
                    }
                    for (i, t) in app.templates.iter().enumerate() {
                        ui.selectable_value(&mut app.template_pick, Some(i), &t.name);
                    }
                });
            if ui
                .add_enabled(
                    app.template_pick.is_some(),
                    MaterialButton::filled("载入所选模板"),
                )
                .clicked()
            {
                load_pick = true;
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("模板名称")
                    .size(12.0)
                    .color(col(ctx, ColorRole::OnSurfaceVariant)),
            );
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut app.pack.name)
                        .desired_width(200.0)
                        .hint_text("模板 / 分享包名称"),
                )
                .changed();
            dim_label(
                ui,
                "模板以可移植描述符保存舰艇设计（名称/船体/版本），不写死设计 ID。",
            );
        });
        if !app.pack.validate().is_empty() {
            ui.add_space(4.0);
            for e in app.pack.validate() {
                ui.label(
                    RichText::new(format!("• {e}"))
                        .size(11.5)
                        .color(col(ctx, ColorRole::Error)),
                );
            }
        }
    });
    if changed {
        app.mark_edited(ctx, now);
    }
    if load_pick {
        if let Some(i) = app.template_pick {
            app.load_template_entry(i, ctx, now);
        }
    }
    if save_lib {
        app.save_current_to_library(ctx, now);
    }
    if new_blank {
        app.new_blank_template(ctx, now);
    }
}

fn fleet_switcher(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, now: f64) {
    let mut select: Option<usize> = None;
    let mut add_battle = false;
    let mut add_reserve = false;
    let has_reserve = app.pack.fleets.iter().any(|f| f.is_reserve());
    ui.horizontal_wrapped(|ui| {
        for (i, f) in app.pack.fleets.iter().enumerate() {
            let total_ships: u32 = f.squads.iter().map(|s| s.total_count()).sum();
            let squad_count = f.squads.len();
            let kind = if f.is_reserve() {
                "预备役"
            } else {
                "战斗"
            };
            let label = if f.is_reserve() {
                format!(
                    "{} · {} · 上限 {}/队",
                    f.name,
                    kind,
                    f.reserve_max_ships.unwrap_or(100)
                )
            } else if squad_count > fleet_format::MAX_RECOMMENDED_SQUADS {
                format!(
                    "{} · {} · {} 小队（>{}）/ {} 艘",
                    f.name,
                    kind,
                    squad_count,
                    fleet_format::MAX_RECOMMENDED_SQUADS,
                    total_ships
                )
            } else {
                format!(
                    "{} · {} · {} 小队 / {} 艘",
                    f.name, kind, squad_count, total_ships
                )
            };
            let selected = app.selected_fleet == i;
            let resp = if selected {
                ui.add(MaterialButton::filled_tonal(label))
            } else {
                ui.add(MaterialButton::outlined(label))
            };
            if resp.clicked() {
                select = Some(i);
            }
        }
        if ui
            .add(MaterialButton::text("＋ 战斗舰队"))
            .on_hover_text("添加一支新的战斗舰队（优先级默认 100）")
            .clicked()
        {
            add_battle = true;
        }
        if !has_reserve
            && ui
                .add(MaterialButton::text("＋ 预备役舰队"))
                .on_hover_text("添加预备役舰队（每队 ≤100 艘，平均拆分）")
                .clicked()
        {
            add_reserve = true;
        }
    });
    let mut changed = false;
    if let Some(i) = select {
        app.selected_fleet = i;
    }
    if add_battle {
        let mut f = FleetDef::battle("新战斗舰队", 100);
        f.squads = vec![Squad::default()];
        app.pack.fleets.push(f);
        app.selected_fleet = app.pack.fleets.len() - 1;
        changed = true;
    }
    if add_reserve {
        app.pack.fleets.push(FleetDef::reserve("预备役舰队", 1000));
        app.selected_fleet = app.pack.fleets.len() - 1;
        changed = true;
    }
    if changed {
        app.mark_edited(ctx, now);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FleetAction {
    None,
    MoveUp,
    MoveDown,
    Duplicate,
    Delete,
}

fn fleet_editor(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, now: f64) {
    if app.pack.fleets.is_empty() {
        card(ui, |ui| {
            body(
                ui,
                "当前模板没有任何舰队。请在上方添加战斗舰队或预备役舰队。",
            );
        });
        return;
    }
    if app.selected_fleet >= app.pack.fleets.len() {
        app.selected_fleet = app.pack.fleets.len() - 1;
    }
    let idx = app.selected_fleet;
    let fleet_count = app.pack.fleets.len();
    let mut changed = false;
    let mut action = FleetAction::None;
    let mut remove_squad: Option<usize> = None;
    let mut add_squad = false;
    let mut add_design: Vec<usize> = Vec::new();
    let mut remove_design: Option<(usize, usize)> = None;
    let merge_versions = app.config.merge_design_versions;
    let previews = squad_previews(app);
    let owned_options = owned_design_options(app);
    let mut clicked_design: Option<i64> = None;

    card(ui, |ui| {
        let fleet = &mut app.pack.fleets[idx];
        let is_reserve = fleet.is_reserve();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            section_title(
                ui,
                &format!(
                    "{} {}",
                    if is_reserve {
                        "预备役舰队"
                    } else {
                        "战斗舰队"
                    },
                    if fleet.name.trim().is_empty() {
                        "（未命名）"
                    } else {
                        fleet.name.as_str()
                    }
                ),
            );
            let (bg, fg) = platform_colors(ctx, None);
            pill(ui, if is_reserve { "预备役" } else { "战斗" }, bg, Some(fg));
            if ui
                .add_enabled(idx > 0, MaterialButton::text("上移"))
                .clicked()
            {
                action = FleetAction::MoveUp;
            }
            if ui
                .add_enabled(idx + 1 < fleet_count, MaterialButton::text("下移"))
                .clicked()
            {
                action = FleetAction::MoveDown;
            }
            if ui
                .add_enabled(!is_reserve, MaterialButton::text("复制舰队"))
                .clicked()
            {
                action = FleetAction::Duplicate;
            }
            if ui
                .add_enabled(fleet_count > 1, MaterialButton::text("删除舰队"))
                .clicked()
            {
                action = FleetAction::Delete;
            }
        });
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("舰队名称")
                    .size(12.0)
                    .color(col(ctx, ColorRole::OnSurfaceVariant)),
            );
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut fleet.name)
                        .desired_width(190.0)
                        .hint_text("例如：打击舰队"),
                )
                .changed();
            ui.add_space(8.0);
            ui.label(
                RichText::new("优先级（越小越先选船）")
                    .size(12.0)
                    .color(col(ctx, ColorRole::OnSurfaceVariant)),
            );
            changed |= ui
                .add(
                    egui::DragValue::new(&mut fleet.priority)
                        .range(0..=9999)
                        .speed(1),
                )
                .changed();
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("任务 mission")
                    .size(12.0)
                    .color(col(ctx, ColorRole::OnSurfaceVariant)),
            );
            changed |= ui
                .add(
                    egui::DragValue::new(&mut fleet.mission)
                        .range(-1..=20)
                        .speed(1),
                )
                .changed();
            dim_label(ui, mission_label(fleet.mission));
            ui.add_space(8.0);
            ui.label(
                RichText::new("交战规则")
                    .size(12.0)
                    .color(col(ctx, ColorRole::OnSurfaceVariant)),
            );
            changed |= ui
                .add(
                    egui::DragValue::new(&mut fleet.engagement_rule)
                        .range(0..=3)
                        .speed(1),
                )
                .changed();
            dim_label(ui, "打击/破交默认 2，侦察巡逻默认 0");
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("特遣队命名模板")
                    .size(12.0)
                    .color(col(ctx, ColorRole::OnSurfaceVariant)),
            );
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut fleet.tf_name_pattern)
                        .desired_width(200.0)
                        .hint_text("{fleet}第{n}特遣队"),
                )
                .changed();
        });
        if is_reserve {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("每队最多舰船数")
                        .size(12.0)
                        .color(col(ctx, ColorRole::OnSurfaceVariant)),
                );
                let mut per = fleet.reserve_max_ships.unwrap_or(100);
                if ui
                    .add(egui::DragValue::new(&mut per).range(1..=200).speed(1))
                    .changed()
                {
                    fleet.reserve_max_ships = Some(per);
                    changed = true;
                }
                dim_label(ui, "剩余舰船按水面 / 潜艇分开，超过上限时平均拆分");
            });
        }
        ui.add_space(8.0);
        if is_reserve {
            info_banner(
                ui,
                "预备役舰队不设小队配比：所有没有被战斗舰队选中的舰船都会进入预备役，水面与潜艇分开、每队不超过上限并平均拆分。",
            );
        } else {
            body(
                ui,
                "小队按“具体舰艇设计”配置：从当前玩家拥有的舰船设计中选择设计并填写数量。每个小队对应且只对应 1 支特遣队——模板中有几个小队就编成几支，不会自动重复生成；每个小队必须凑满，不编半队。",
            );
            ui.add_space(6.0);
            if fleet.squads.len() > fleet_format::MAX_RECOMMENDED_SQUADS {
                warn_banner(
                    ui,
                    &format!(
                        "提示：该舰队当前包含 {} 个小队（= {} 支特遣队），超过建议上限 {}；请确认是否确实需要这么多特遣队。",
                        fleet.squads.len(),
                        fleet.squads.len(),
                        fleet_format::MAX_RECOMMENDED_SQUADS
                    ),
                );
                ui.add_space(6.0);
            }
            let squad_len = fleet.squads.len();
            for (si, sq) in fleet.squads.iter_mut().enumerate() {
                let total = sq.total_count();
                let preview = previews.get(si).cloned().unwrap_or_default();
                tonal_card(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        ui.label(
                            RichText::new(format!(
                                "第 {} 个小队 · 共 {} 艘（= 1 支特遣队）",
                                si + 1,
                                total
                            ))
                            .size(13.5)
                            .strong()
                            .color(col(ctx, ColorRole::OnSurface)),
                        );
                        if ui
                            .add_enabled(squad_len > 1, MaterialButton::text("删除小队"))
                            .clicked()
                        {
                            remove_squad = Some(si);
                        }
                    });
                    ui.add_space(8.0);

                    if sq.is_empty() {
                        warn_banner(ui, "该小队尚未配置任何舰艇设计，请点击下方“添加舰艇设计”。");
                        ui.add_space(6.0);
                    }

                    for (di, dq) in sq.designs.iter_mut().enumerate() {
                        let resolved = resolve_quota_in_options(dq, &owned_options, merge_versions);
                        egui::Frame::new()
                            .fill(col(ctx, ColorRole::SurfaceContainerHighest))
                            .corner_radius(egui::CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.label(
                                        RichText::new("设计")
                                            .size(12.0)
                                            .color(col(ctx, ColorRole::OnSurfaceVariant)),
                                    );
                                    let sel_text = resolved
                                        .map(|o| o.label.clone())
                                        .unwrap_or_else(|| {
                                            format!(
                                                "未找到：{}（{}）",
                                                if dq.name.trim().is_empty() {
                                                    dq.hull.as_str()
                                                } else {
                                                    dq.name.as_str()
                                                },
                                                dq.hull
                                            )
                                        });
                                    let mut picked: Option<usize> = None;
                                    egui::ComboBox::from_id_salt(("squad_design", si, di))
                                        .selected_text(sel_text)
                                        .width(270.0)
                                        .show_ui(ui, |ui| {
                                            if owned_options.is_empty() {
                                                ui.label("当前存档没有可选择的玩家设计");
                                            }
                                            for (oi, opt) in owned_options.iter().enumerate() {
                                                let is_sel = resolved
                                                    .map(|r| r.id == opt.id)
                                                    .unwrap_or(false);
                                                if ui.selectable_label(is_sel, &opt.label).clicked()
                                                {
                                                    picked = Some(oi);
                                                }
                                            }
                                        });
                                    if let Some(oi) = picked {
                                        let opt = &owned_options[oi];
                                        if dq.name != opt.name
                                            || dq.hull != opt.hull
                                            || dq.version != opt.version
                                        {
                                            dq.name = opt.name.clone();
                                            dq.hull = opt.hull.clone();
                                            dq.version = opt.version;
                                            changed = true;
                                        }
                                    }
                                    ui.label(
                                        RichText::new("数量")
                                            .size(12.0)
                                            .color(col(ctx, ColorRole::OnSurfaceVariant)),
                                    );
                                    changed |= ui
                                        .add(
                                            egui::DragValue::new(&mut dq.count)
                                                .range(1..=200)
                                                .speed(1),
                                        )
                                        .changed();
                                    if ui.add(MaterialButton::outlined("移除")).clicked() {
                                        remove_design = Some((si, di));
                                    }
                                });
                                if let Some(opt) = resolved {
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        platform_pill(ui, opt.platform);
                                        if opt.merged_versions > 1 {
                                            pill(
                                                ui,
                                                &format!("合并 {} 版", opt.merged_versions),
                                                col(ctx, ColorRole::TertiaryContainer),
                                                Some(col(ctx, ColorRole::OnTertiaryContainer)),
                                            );
                                        }
                                        pill(
                                            ui,
                                            &format!("现役 {}", opt.count),
                                            col(ctx, ColorRole::SecondaryContainer),
                                            Some(col(ctx, ColorRole::OnSecondaryContainer)),
                                        );
                                        dim_label(
                                            ui,
                                            format!(
                                                "#{} · 船体 {} · {}",
                                                opt.id,
                                                opt.hull,
                                                if opt.obsolete { "已过时" } else { "现役设计" }
                                            ),
                                        );
                                    });
                                    ui.label(
                                        RichText::new(stats_line(&opt.stats))
                                            .size(10.8)
                                            .color(col(ctx, ColorRole::OnSurfaceVariant)),
                                    );
                                } else {
                                    ui.add_space(4.0);
                                    warn_banner(
                                        ui,
                                        "当前存档未拥有该设计：该配额无法编成，将显示为缺口（用于分享模板跨存档/跨语言时提示）。",
                                    );
                                }
                            });
                        ui.add_space(8.0);
                    }
                    if ui
                        .add(MaterialButton::outlined("＋ 添加舰艇设计"))
                        .clicked()
                    {
                        add_design.push(si);
                    }
                    if owned_options.is_empty() {
                        ui.add_space(4.0);
                        dim_label(
                            ui,
                            "提示：读取存档后，这里只能选择当前玩家拥有的舰船设计（不含生产线）。",
                        );
                    }

                    // ---- 具体舰船设计分配预览 ----
                    ui.add_space(10.0);
                    divider(ui);
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(
                            RichText::new("具体舰船设计分配预览")
                                .size(13.0)
                                .strong()
                                .color(col(ctx, ColorRole::OnSurface)),
                        );
                        if preview.has_tf {
                            pill(
                                ui,
                                &format!("{} · {} 艘", preview.tf_name, preview.total),
                                col(ctx, ColorRole::Primary),
                                Some(col(ctx, ColorRole::OnPrimary)),
                            );
                        } else {
                            pill(
                                ui,
                                "暂时凑不满 1 支特遣队",
                                col(ctx, ColorRole::TertiaryContainer),
                                Some(col(ctx, ColorRole::OnTertiaryContainer)),
                            );
                        }
                    });
                    ui.add_space(2.0);
                    dim_label(
                        ui,
                        "模板只保存设计描述符与数量（不写死设计 ID）；下方为按当前存档与游戏/mod 数值模拟出的该小队编成结果。",
                    );
                    ui.add_space(6.0);
                    if !preview.has_tf {
                        info_banner(
                            ui,
                            "按当前模拟（含更高优先级舰队与更前序小队占用后）还凑不满这支小队，该小队不会被编成（不编半队）。调整设计数量、小队顺序或舰队优先级后可使其编成。",
                        );
                    } else {
                        for pd in &preview.designs {
                            let frame_resp = egui::Frame::new()
                                .fill(col(ctx, ColorRole::SurfaceContainer))
                                .stroke(egui::Stroke::new(1.0, col(ctx, ColorRole::OutlineVariant)))
                                .corner_radius(egui::CornerRadius::same(10))
                                .inner_margin(egui::Margin::same(10))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        ui.label(
                                            RichText::new(&pd.name)
                                                .size(13.5)
                                                .strong()
                                                .color(col(ctx, ColorRole::OnSurface)),
                                        );
                                        if let Some(v) = pd.version {
                                            if v > 0 {
                                                pill(
                                                    ui,
                                                    &format!("v{v}"),
                                                    col(ctx, ColorRole::SurfaceContainerHighest),
                                                    None,
                                                );
                                            }
                                        }
                                        if pd.merged_versions > 1 {
                                            pill(
                                                ui,
                                                &format!("合并 {} 版", pd.merged_versions),
                                                col(ctx, ColorRole::TertiaryContainer),
                                                Some(col(ctx, ColorRole::OnTertiaryContainer)),
                                            );
                                        }
                                        pill(
                                            ui,
                                            &format!("本队 ×{}", pd.assigned_count),
                                            col(ctx, ColorRole::Primary),
                                            Some(col(ctx, ColorRole::OnPrimary)),
                                        );
                                        pill(
                                            ui,
                                            &format!("现役 {}", pd.active_count),
                                            col(ctx, ColorRole::SecondaryContainer),
                                            Some(col(ctx, ColorRole::OnSecondaryContainer)),
                                        );
                                    });
                                    ui.label(
                                        RichText::new(format!(
                                            "#{} · 船体 {} · {}",
                                            pd.design_id,
                                            pd.hull,
                                            if pd.obsolete {
                                                "已过时设计"
                                            } else {
                                                "现役设计"
                                            }
                                        ))
                                        .size(10.8)
                                        .color(col(ctx, ColorRole::OnSurfaceVariant)),
                                    );
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        platform_pill(ui, pd.platform);
                                    });
                                    ui.label(
                                        RichText::new(stats_line(&pd.stats))
                                            .size(10.8)
                                            .color(col(ctx, ColorRole::OnSurfaceVariant)),
                                    );
                                });
                            let click = ui
                                .interact(
                                    frame_resp.response.rect,
                                    ui.scope_id().with(("preview_design", si, pd.design_id)),
                                    egui::Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if click.clicked() {
                                clicked_design = Some(pd.design_id);
                            }
                            ui.add_space(8.0);
                        }
                    }
                });
                ui.add_space(10.0);
            }
            if ui.add(MaterialButton::outlined("＋ 添加小队")).clicked() {
                add_squad = true;
            }
        }

        // 应用小队编辑（仍在 fleet 的可变借用内）
        if add_squad {
            // 默认复制前一小队的设计
            let new_squad = fleet.squads.last().cloned().unwrap_or_default();
            fleet.squads.push(new_squad);
            changed = true;
        }
        if let Some(si) = remove_squad {
            if fleet.squads.len() > 1 && si < fleet.squads.len() {
                fleet.squads.remove(si);
                changed = true;
            }
        }
        for si in add_design {
            if let Some(sq) = fleet.squads.get_mut(si) {
                let chosen = owned_options
                    .iter()
                    .find(|opt| {
                        !sq.designs.iter().any(|d| {
                            resolve_quota_in_options(d, &owned_options, merge_versions)
                                .map(|r| r.design_ids.iter().any(|id| opt.design_ids.contains(id)))
                                .unwrap_or(false)
                        })
                    })
                    .or_else(|| owned_options.first());
                if let Some(opt) = chosen {
                    sq.designs.push(DesignQuota {
                        name: opt.name.clone(),
                        hull: opt.hull.clone(),
                        version: opt.version,
                        count: 4,
                    });
                    changed = true;
                }
            }
        }
        if let Some((si, di)) = remove_design {
            if let Some(sq) = fleet.squads.get_mut(si) {
                if di < sq.designs.len() {
                    sq.designs.remove(di);
                    changed = true;
                }
            }
        }
    });

    if let Some(id) = clicked_design {
        app.selected_design = Some(id);
    }

    match action {
        FleetAction::None => {}
        FleetAction::MoveUp => {
            if idx > 0 {
                app.pack.fleets.swap(idx, idx - 1);
                app.selected_fleet = idx - 1;
                changed = true;
            }
        }
        FleetAction::MoveDown => {
            if idx + 1 < app.pack.fleets.len() {
                app.pack.fleets.swap(idx, idx + 1);
                app.selected_fleet = idx + 1;
                changed = true;
            }
        }
        FleetAction::Duplicate => {
            let copy = app.pack.fleets[idx].clone();
            if !copy.is_reserve() {
                app.pack.fleets.insert(idx + 1, copy);
                app.selected_fleet = idx + 1;
                changed = true;
            }
        }
        FleetAction::Delete => {
            if app.pack.fleets.len() > 1 {
                app.pack.fleets.remove(idx);
                app.selected_fleet = idx.min(app.pack.fleets.len() - 1);
                changed = true;
            }
        }
    }
    if changed {
        app.mark_edited(ctx, now);
    }
}

fn design_detail(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, _now: f64) {
    let Some(id) = app.selected_design else {
        card(ui, |ui| {
            body(
                ui,
                "在上方“舰船库”中选择一个设计，即可在这里查看由游戏数据计算出的完整数值、模块清单与升级。",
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
        ui.horizontal(|ui| {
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
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(MaterialButton::text("取消选中")).clicked() {
                    deselect = true;
                }
            });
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
