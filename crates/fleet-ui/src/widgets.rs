// SPDX-License-Identifier: AGPL-3.0-only
//! 基于 MD3 token 的小组件：卡片、胶囊标签、平台徽标、进度条等。

use eframe::egui::{self, Color32, CornerRadius, FontId, RichText, Stroke, Ui, Vec2};
use egui_material3::{ColorRole, MaterialTheme};
use fleet_format::platform::Platform;

pub fn col(ctx: &egui::Context, role: ColorRole) -> Color32 {
    MaterialTheme::of(ctx).color(role)
}

/// MD3 描边卡片（填充 surfaceContainerLow，描边 outlineVariant，圆角 12）。
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let inner_w = (ui.available_width() - 28.0).max(0.0);
    egui::Frame::new()
        .fill(col(&ctx, ColorRole::SurfaceContainerLow))
        .stroke(Stroke::new(1.0, col(&ctx, ColorRole::OutlineVariant)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(14.0)
        .show(ui, |ui| {
            ui.set_min_width(inner_w);
            add(ui)
        })
        .inner
}

/// MD3 填充卡片（略微提升的容器背景）。
pub fn tonal_card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let inner_w = (ui.available_width() - 28.0).max(0.0);
    egui::Frame::new()
        .fill(col(&ctx, ColorRole::SurfaceContainer))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(14.0)
        .show(ui, |ui| {
            ui.set_min_width(inner_w);
            add(ui)
        })
        .inner
}

pub fn section_title(ui: &mut Ui, text: &str) {
    let ctx = ui.ctx().clone();
    ui.label(
        RichText::new(text)
            .size(16.0)
            .strong()
            .color(col(&ctx, ColorRole::OnSurface)),
    );
}

pub fn body(ui: &mut Ui, text: impl Into<String>) {
    let ctx = ui.ctx().clone();
    ui.label(
        RichText::new(text.into())
            .size(13.0)
            .color(col(&ctx, ColorRole::OnSurfaceVariant)),
    );
}

pub fn dim_label(ui: &mut Ui, text: impl Into<String>) {
    let ctx = ui.ctx().clone();
    ui.label(
        RichText::new(text.into())
            .size(11.5)
            .color(col(&ctx, ColorRole::OnSurfaceVariant)),
    );
}

pub fn fmt_num(v: f64) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let a = v.abs();
    if (v - v.round()).abs() < 0.05 || a >= 100.0 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    }
}

pub fn fmt_bytes(n: u64) -> String {
    if n >= 1024 * 1024 {
        format!("{:.2} MB（{} 字节）", n as f64 / (1024.0 * 1024.0), n)
    } else if n >= 1024 {
        format!("{:.1} KB（{} 字节）", n as f64 / 1024.0, n)
    } else {
        format!("{n} 字节")
    }
}

fn text_color_for(bg: Color32) -> Color32 {
    let l = 0.2126 * bg.r() as f32 + 0.7152 * bg.g() as f32 + 0.0722 * bg.b() as f32;
    if l > 150.0 {
        Color32::from_rgb(20, 24, 30)
    } else {
        Color32::from_rgb(245, 247, 250)
    }
}

/// 绘制一枚胶囊标签（自动宽度）。
pub fn pill(ui: &mut Ui, text: &str, bg: Color32, fg: Option<Color32>) {
    let fg = fg.unwrap_or_else(|| text_color_for(bg));
    let font = FontId::proportional(11.0);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, fg);
    let pad = Vec2::new(8.0, 3.0);
    let (rect, _) = ui.allocate_exact_size(galley.size() + pad * 2.0, egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(99), bg);
    ui.painter().galley(rect.min + pad, galley, fg);
}

pub fn platform_colors(ctx: &egui::Context, platform: Option<Platform>) -> (Color32, Color32) {
    match platform {
        Some(Platform::Carrier) => (
            col(ctx, ColorRole::TertiaryContainer),
            col(ctx, ColorRole::OnTertiaryContainer),
        ),
        Some(Platform::Battleship) => (
            col(ctx, ColorRole::PrimaryContainer),
            col(ctx, ColorRole::OnPrimaryContainer),
        ),
        Some(Platform::Cruiser) => (
            col(ctx, ColorRole::SecondaryContainer),
            col(ctx, ColorRole::OnSecondaryContainer),
        ),
        Some(Platform::Destroyer) => (
            col(ctx, ColorRole::SurfaceContainerHighest),
            col(ctx, ColorRole::OnSurface),
        ),
        Some(Platform::Submarine) => (
            col(ctx, ColorRole::PrimaryFixed),
            col(ctx, ColorRole::OnPrimaryFixed),
        ),
        Some(Platform::NuclearSubmarine) => (
            col(ctx, ColorRole::TertiaryFixed),
            col(ctx, ColorRole::OnTertiaryFixed),
        ),
        None => (
            col(ctx, ColorRole::SurfaceVariant),
            col(ctx, ColorRole::OnSurfaceVariant),
        ),
    }
}

pub fn platform_pill(ui: &mut Ui, platform: Option<Platform>) {
    let ctx = ui.ctx().clone();
    let (bg, fg) = platform_colors(&ctx, platform);
    let label = platform.map(|p| p.label_zh()).unwrap_or("未知舰种");
    pill(ui, label, bg, Some(fg));
}

/// 细进度条（使用 MD3 primary / surfaceContainerHighest）。
pub fn progress_bar(ui: &mut Ui, fraction: f32, height: f32, color: Option<Color32>) {
    let ctx = ui.ctx().clone();
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, height), egui::Sense::hover());
    let r = CornerRadius::same((height * 0.5).min(99.0) as u8);
    ui.painter()
        .rect_filled(rect, r, col(&ctx, ColorRole::SurfaceContainerHighest));
    let f = fraction.clamp(0.0, 1.0);
    if f > 0.0 {
        let mut fill = rect;
        fill.set_width((w * f).max(height.min(w)));
        ui.painter().rect_filled(
            fill,
            r,
            color.unwrap_or_else(|| col(&ctx, ColorRole::Primary)),
        );
    }
}

pub fn error_banner(ui: &mut Ui, text: &str) {
    let ctx = ui.ctx().clone();
    egui::Frame::new()
        .fill(col(&ctx, ColorRole::ErrorContainer))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .size(12.5)
                    .color(col(&ctx, ColorRole::OnErrorContainer)),
            );
        });
}

pub fn warn_banner(ui: &mut Ui, text: &str) {
    let ctx = ui.ctx().clone();
    egui::Frame::new()
        .fill(col(&ctx, ColorRole::TertiaryContainer))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .size(12.5)
                    .color(col(&ctx, ColorRole::OnTertiaryContainer)),
            );
        });
}

pub fn info_banner(ui: &mut Ui, text: &str) {
    let ctx = ui.ctx().clone();
    egui::Frame::new()
        .fill(col(&ctx, ColorRole::SecondaryContainer))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .size(12.5)
                    .color(col(&ctx, ColorRole::OnSecondaryContainer)),
            );
        });
}

/// 带标题和副标题的页头。
pub fn page_header(ui: &mut Ui, title: &str, subtitle: &str) {
    let ctx = ui.ctx().clone();
    ui.label(
        RichText::new(title)
            .size(24.0)
            .strong()
            .color(col(&ctx, ColorRole::OnSurface)),
    );
    ui.add_space(2.0);
    ui.label(
        RichText::new(subtitle)
            .size(13.0)
            .color(col(&ctx, ColorRole::OnSurfaceVariant)),
    );
    ui.add_space(12.0);
}

/// 键值信息行。
pub fn kv_row(ui: &mut Ui, key: &str, value: &str) {
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("{key}："))
                .size(12.5)
                .color(col(&ctx, ColorRole::OnSurfaceVariant)),
        );
        ui.label(
            RichText::new(value)
                .size(12.5)
                .color(col(&ctx, ColorRole::OnSurface)),
        );
    });
}

/// 小标题 + 可折叠详情。
pub fn divider(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), egui::Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::ZERO,
        col(&ctx, ColorRole::OutlineVariant),
    );
}

/// 大号可点击胶囊（筛选标签 / 可选标签），高度 34、整块可点、悬停显示手型。
pub fn clickable_chip(ui: &mut Ui, text: &str, selected: bool) -> bool {
    let ctx = ui.ctx().clone();
    let fg = if selected {
        col(&ctx, ColorRole::OnSecondaryContainer)
    } else {
        col(&ctx, ColorRole::OnSurface)
    };
    let font = FontId::proportional(12.5);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, fg);
    let size = Vec2::new(galley.size().x + 26.0, 34.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let bg = if selected {
        col(&ctx, ColorRole::SecondaryContainer)
    } else if resp.hovered() {
        col(&ctx, ColorRole::SurfaceContainerHigh)
    } else {
        col(&ctx, ColorRole::SurfaceContainerHighest)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(99), bg);
    if selected {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(99),
            Stroke::new(1.2, col(&ctx, ColorRole::Primary)),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().galley(
        rect.min + Vec2::new(13.0, ((34.0 - galley.size().y) * 0.5).max(0.0)),
        galley,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// 自定义紧凑导航项（MD3 胶囊风格，选中用 secondaryContainer）。
pub fn nav_item(ui: &mut Ui, selected: bool, icon: &str, label: &str) -> bool {
    let ctx = ui.ctx().clone();
    let fg = if selected {
        col(&ctx, ColorRole::OnSecondaryContainer)
    } else {
        col(&ctx, ColorRole::OnSurfaceVariant)
    };
    let font = FontId::proportional(14.5);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, fg);
    let w = galley.size().x + 20.0 + 8.0 + 34.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 46.0), egui::Sense::hover());
    let hovered = ui.rect_contains_pointer(rect);
    let bg = if selected {
        col(&ctx, ColorRole::SecondaryContainer)
    } else if hovered {
        col(&ctx, ColorRole::SurfaceContainerHigh)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(99), bg);
    let inner = rect.shrink2(Vec2::new(16.0, 0.0));
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add(egui_material3::MaterialIcon::new(icon).size(20.0).color(fg));
            ui.label(
                RichText::new(label)
                    .font(FontId::proportional(14.5))
                    .color(fg),
            );
        },
    );
    // 在内容绘制完成后注册整块点击热区（位于最上层），确保点在文字/图标上也能触发
    ui.interact(
        rect,
        ui.scope_id().with(("nav_item", label)),
        egui::Sense::click(),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}
