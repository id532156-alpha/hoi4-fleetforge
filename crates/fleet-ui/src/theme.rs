// SPDX-License-Identifier: AGPL-3.0-only
//! MD3 主题、字体（思源黑体中文字体）初始化、动态取色与高对比度配色应用。

use crate::dynamic_color::{build_scheme, DEFAULT_SEED};
use crate::paths::AppPaths;
use eframe::egui::{
    self, Color32, Context, FontData, FontFamily, FontInsert, FontPriority, InsertFontFamily,
};
use egui_material3::theme::{
    apply_theme, get_global_theme, load_fonts, load_themes, setup_local_fonts_from_bytes,
    setup_local_theme, update_window_background, ContrastLevel, ThemeMode,
};

pub fn parse_hex_color(hex: &str) -> Option<Color32> {
    let s = hex.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

pub fn color_to_hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

/// 根据配置计算动态取色种子：仅当开关打开且存在有效种子时返回 Some。
pub fn config_seed(dynamic_color: bool, seed_hex: Option<&str>) -> Option<Color32> {
    if dynamic_color {
        seed_hex.and_then(parse_hex_color)
    } else {
        None
    }
}

pub fn init(ctx: &Context, paths: &AppPaths, dark: bool, dynamic_seed: Option<Color32>) {
    // 主题资源（作为可替换的主题文件保留；实际颜色由高对比度动态 / 默认种子配色生成）
    let theme_path = paths.theme_file.to_string_lossy().into_owned();
    setup_local_theme(Some(&theme_path));

    // 中文字体
    let mut font_bytes: Option<Vec<u8>> = None;
    if let Ok(bytes) = std::fs::read(&paths.font_file) {
        setup_local_fonts_from_bytes("SourceHanSansCN", &bytes);
        font_bytes = Some(bytes);
    } else {
        eprintln!(
            "警告：未找到中文字体 {}，界面中文可能无法显示",
            paths.font_file.display()
        );
    }

    load_fonts(ctx);
    load_themes();

    // 为 medium / bold 字重家族补上中文回退字体（拉丁字符仍用 Roboto）
    if let Some(bytes) = font_bytes {
        let families = vec![
            InsertFontFamily {
                family: FontFamily::Name("plain-500".into()),
                priority: FontPriority::Lowest,
            },
            InsertFontFamily {
                family: FontFamily::Name("plain-700".into()),
                priority: FontPriority::Lowest,
            },
            InsertFontFamily {
                family: FontFamily::Monospace,
                priority: FontPriority::Lowest,
            },
        ];
        ctx.add_font(FontInsert::new(
            "SourceHanSansCN-Fallback",
            FontData::from_owned(bytes),
            families,
        ));
    }

    apply_mode(ctx, dark, dynamic_seed);
}

/// 应用亮/暗主题与配色（`dynamic_seed = None` 使用默认蓝色种子），并强化各组件对比度。
pub fn apply_mode(ctx: &Context, dark: bool, dynamic_seed: Option<Color32>) {
    let seed = dynamic_seed.unwrap_or(DEFAULT_SEED);
    let scheme = build_scheme(seed, dark);

    if let Ok(mut g) = get_global_theme().lock() {
        g.theme_mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        g.contrast_level = ContrastLevel::Normal;
        g.selected_colors = scheme.clone();
    }
    apply_theme(ctx, None::<fn() -> ThemeMode>);
    update_window_background(ctx);

    let get =
        |name: &str| -> Color32 { scheme.get(name).copied().unwrap_or(Color32::from_gray(128)) };

    // 让原生 egui 控件与 MD3 组件都使用清晰区分的表面层级 / 描边 / 悬停态颜色
    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        v.override_text_color = None;
        v.panel_fill = get("surface");
        v.window_fill = get("surface");
        v.extreme_bg_color = get("surfaceContainerLowest");
        v.faint_bg_color = get("surfaceContainerLow");
        v.code_bg_color = get("surfaceContainerHighest");
        v.selection.bg_fill = get("primaryContainer");
        v.selection.stroke.color = get("onPrimaryContainer");
        v.hyperlink_color = get("primary");
        v.error_fg_color = get("error");
        v.warn_fg_color = get("tertiary");

        v.widgets.noninteractive.bg_fill = get("surfaceContainerLow");
        v.widgets.noninteractive.weak_bg_fill = get("surfaceContainerLow");
        v.widgets.noninteractive.bg_stroke.color = get("outlineVariant");
        v.widgets.noninteractive.bg_stroke.width = 1.0;
        v.widgets.noninteractive.fg_stroke.color = get("onSurfaceVariant");

        v.widgets.inactive.bg_fill = get("surfaceContainerHighest");
        v.widgets.inactive.weak_bg_fill = get("surfaceContainerHighest");
        v.widgets.inactive.bg_stroke.color = get("outline");
        v.widgets.inactive.bg_stroke.width = 1.0;
        v.widgets.inactive.fg_stroke.color = get("onSurface");

        v.widgets.hovered.bg_fill = get("primaryContainer");
        v.widgets.hovered.weak_bg_fill = get("primaryContainer");
        v.widgets.hovered.bg_stroke.color = get("primary");
        v.widgets.hovered.bg_stroke.width = 1.2;
        v.widgets.hovered.fg_stroke.color = get("onPrimaryContainer");

        v.widgets.active.bg_fill = get("primary");
        v.widgets.active.weak_bg_fill = get("primary");
        v.widgets.active.bg_stroke.color = get("primary");
        v.widgets.active.fg_stroke.color = get("onPrimary");

        v.widgets.open.bg_fill = get("surfaceContainerHigh");
        v.widgets.open.weak_bg_fill = get("surfaceContainerHigh");
        v.widgets.open.bg_stroke.color = get("outline");
        v.widgets.open.fg_stroke.color = get("onSurface");

        v.window_fill = get("surfaceContainerLow");
        v.window_stroke.color = get("outline");
        v.window_stroke.width = 1.0;
        v.window_shadow.color = get("shadow");
        v.popup_shadow.color = get("shadow");

        // 更宽松的间距与更大的点击热区
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 10.0);
        style.spacing.interact_size = egui::vec2(46.0, 38.0);
        style.spacing.indent = 20.0;
        style.spacing.menu_margin = egui::Margin::same(8);
        style.spacing.window_margin = egui::Margin::same(10);
    });
    update_window_background(ctx);
}

pub fn refresh_background(ctx: &Context) {
    update_window_background(ctx);
}
