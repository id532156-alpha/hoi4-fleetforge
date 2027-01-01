// SPDX-License-Identifier: AGPL-3.0-only
//! 动态取色：从图片或 Windows 桌面壁纸提取主色，生成高对比度的 Material Design 3 配色。

use eframe::egui::Color32;
use std::collections::HashMap;
use std::path::Path;

pub const DEFAULT_SEED: Color32 = Color32::from_rgb(0x41, 0x5F, 0x91);

/// RGB(0..1) -> HSL (h 0..360, s 0..1, l 0..1)
pub fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d.abs() < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < 1e-6 {
        60.0 * (((g - b) / d) % 6.0)
    } else if (max - g).abs() < 1e-6 {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    ((h + 360.0) % 360.0, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

/// HSL -> Color32（HSL 直接作用于 sRGB 0..1）
pub fn hsl_color(h: f32, s: f32, l: f32) -> Color32 {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c * 0.5;
    let (r1, g1, b1) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let to_u8 = |v: f32| -> u8 { ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8 };
    Color32::from_rgb(to_u8(r1), to_u8(g1), to_u8(b1))
}

/// 从图片估计一个适合作为 M3 主色的种子色（按色相聚类加权，偏好饱和度较高的区域）。
pub fn extract_seed_from_image(path: &Path) -> Result<Color32, String> {
    let img = image::open(path).map_err(|e| format!("无法读取图片：{e}"))?;
    let small = img.thumbnail(96, 96).to_rgb8();
    const BINS: usize = 24;
    let mut weights = [0.0f64; BINS];
    let mut sums = [(0.0f64, 0.0f64, 0.0f64); BINS];
    let mut all_sum = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for px in small.pixels() {
        let r = px[0] as f32 / 255.0;
        let g = px[1] as f32 / 255.0;
        let b = px[2] as f32 / 255.0;
        all_sum.0 += r as f64;
        all_sum.1 += g as f64;
        all_sum.2 += b as f64;
        all_sum.3 += 1.0;
        let (h, s, l) = rgb_to_hsl(r, g, b);
        if s < 0.12 || l < 0.06 || l > 0.94 {
            continue;
        }
        let mid_weight = (1.0 - (l - 0.5).abs() * 1.5).max(0.15);
        let w = (s as f64).powi(2) * mid_weight as f64 + 0.01;
        let bin = ((h / 360.0 * BINS as f32) as usize).min(BINS - 1);
        weights[bin] += w;
        sums[bin].0 += r as f64 * w;
        sums[bin].1 += g as f64 * w;
        sums[bin].2 += b as f64 * w;
    }
    let best = weights
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(i, _)| i);
    let (r, g, b) = match best {
        Some(i) if weights[i] > 0.0 => {
            let w = weights[i];
            (
                (sums[i].0 / w) as f32,
                (sums[i].1 / w) as f32,
                (sums[i].2 / w) as f32,
            )
        }
        _ => {
            if all_sum.3 <= 0.0 {
                return Err("图片为空".into());
            }
            (
                (all_sum.0 / all_sum.3) as f32,
                (all_sum.1 / all_sum.3) as f32,
                (all_sum.2 / all_sum.3) as f32,
            )
        }
    };
    let (h, s, l) = rgb_to_hsl(r, g, b);
    let s_n = s.clamp(0.42, 0.82);
    let l_n = l.clamp(0.42, 0.58);
    Ok(hsl_color(h, s_n, l_n))
}

/// 读取 Windows 桌面壁纸图片路径并取色。
pub fn seed_from_wallpaper() -> Result<(Color32, String), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("cmd")
            .args([
                "/C",
                "chcp 65001>nul & reg query \"HKCU\\Control Panel\\Desktop\" /v WallPaper",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("无法查询桌面壁纸：{e}"))?;
        let text = String::from_utf8_lossy(&output.stdout);
        let mut wallpaper: Option<String> = None;
        for line in text.lines() {
            if let Some(pos) = line.find("REG_SZ") {
                let value = line[pos + "REG_SZ".len()..].trim().trim_matches('"');
                if !value.is_empty() {
                    wallpaper = Some(value.to_string());
                }
            }
        }
        let Some(path) = wallpaper else {
            return Err("没有找到桌面壁纸图片（可能使用纯色或幻灯片壁纸）".into());
        };
        let p = Path::new(&path);
        if !p.is_file() {
            return Err(format!("桌面壁纸文件不存在：{}", path));
        }
        let seed = extract_seed_from_image(p)?;
        Ok((seed, path))
    }
    #[cfg(not(windows))]
    {
        Err("当前系统不支持自动读取桌面壁纸，请手动选择图片取色".into())
    }
}

/// 根据种子色生成完整的 Material Design 3 角色色表（高对比度，组件层次分明）。
pub fn build_scheme(seed: Color32, dark: bool) -> HashMap<String, Color32> {
    let r = seed.r() as f32 / 255.0;
    let g = seed.g() as f32 / 255.0;
    let b = seed.b() as f32 / 255.0;
    let (h, s_raw, _) = rgb_to_hsl(r, g, b);
    let s = s_raw.clamp(0.42, 0.85);
    let c = hsl_color;

    let mut m: HashMap<String, Color32> = HashMap::new();
    let mut put = |name: &str, color: Color32| {
        m.insert(name.to_string(), color);
    };

    let sec_h = (h + 12.0) % 360.0;
    let sec_s = (s * 0.42).clamp(0.16, 0.40);
    let ter_h = (h + 58.0) % 360.0;
    let ter_s = (s * 0.82).clamp(0.30, 0.72);

    let (
        primary,
        on_primary,
        primary_container,
        on_primary_container,
        secondary,
        on_secondary,
        secondary_container,
        on_secondary_container,
        tertiary,
        on_tertiary,
        tertiary_container,
        on_tertiary_container,
        surface,
        on_surface,
        surface_variant,
        on_surface_variant,
        outline,
        outline_variant,
        surface_dim,
        surface_bright,
        s_lowest,
        s_low,
        s_container,
        s_high,
        s_highest,
        inverse_surface,
        inverse_on_surface,
        inverse_primary,
        error,
        on_error,
        error_container,
        on_error_container,
    ) = if dark {
        (
            c(h, s * 0.82, 0.80),
            c(h, s * 0.75, 0.12),
            c(h, s * 0.88, 0.30),
            c(h, s * 0.45, 0.94),
            c(sec_h, sec_s, 0.82),
            c(sec_h, sec_s, 0.13),
            c(sec_h, sec_s, 0.27),
            c(sec_h, sec_s * 0.7, 0.93),
            c(ter_h, ter_s, 0.80),
            c(ter_h, ter_s, 0.12),
            c(ter_h, ter_s, 0.29),
            c(ter_h, ter_s * 0.65, 0.93),
            c(h, 0.22, 0.095),
            c(h, 0.12, 0.96),
            c(h, 0.20, 0.26),
            c(h, 0.14, 0.82),
            c(h, 0.18, 0.66),
            c(h, 0.18, 0.37),
            c(h, 0.22, 0.070),
            c(h, 0.20, 0.34),
            c(h, 0.24, 0.055),
            c(h, 0.23, 0.115),
            c(h, 0.22, 0.155),
            c(h, 0.21, 0.205),
            c(h, 0.20, 0.265),
            c(h, 0.16, 0.91),
            c(h, 0.22, 0.16),
            c(h, s, 0.42),
            Color32::from_rgb(0xFF, 0xB4, 0xAB),
            Color32::from_rgb(0x69, 0x00, 0x05),
            Color32::from_rgb(0x93, 0x00, 0x0A),
            Color32::from_rgb(0xFF, 0xDA, 0xD6),
        )
    } else {
        (
            c(h, s, 0.40),
            Color32::WHITE,
            c(h, s * 0.85, 0.86),
            c(h, s * 0.9, 0.17),
            c(sec_h, sec_s, 0.44),
            Color32::WHITE,
            c(sec_h, sec_s * 0.9, 0.86),
            c(sec_h, sec_s, 0.18),
            c(ter_h, ter_s, 0.42),
            Color32::WHITE,
            c(ter_h, ter_s * 0.85, 0.86),
            c(ter_h, ter_s, 0.17),
            c(h, 0.30, 0.965),
            c(h, 0.28, 0.12),
            c(h, 0.24, 0.87),
            c(h, 0.20, 0.32),
            c(h, 0.18, 0.46),
            c(h, 0.20, 0.72),
            c(h, 0.24, 0.86),
            c(h, 0.28, 0.985),
            c(h, 0.30, 1.0),
            c(h, 0.28, 0.94),
            c(h, 0.26, 0.905),
            c(h, 0.24, 0.865),
            c(h, 0.23, 0.82),
            c(h, 0.20, 0.22),
            c(h, 0.16, 0.94),
            c(h, s * 0.82, 0.80),
            Color32::from_rgb(0xBA, 0x1A, 0x1A),
            Color32::WHITE,
            Color32::from_rgb(0xFF, 0xDA, 0xD6),
            Color32::from_rgb(0x93, 0x00, 0x0A),
        )
    };

    put("primary", primary);
    put("surfaceTint", primary);
    put("onPrimary", on_primary);
    put("primaryContainer", primary_container);
    put("onPrimaryContainer", on_primary_container);
    put("secondary", secondary);
    put("onSecondary", on_secondary);
    put("secondaryContainer", secondary_container);
    put("onSecondaryContainer", on_secondary_container);
    put("tertiary", tertiary);
    put("onTertiary", on_tertiary);
    put("tertiaryContainer", tertiary_container);
    put("onTertiaryContainer", on_tertiary_container);
    put("error", error);
    put("onError", on_error);
    put("errorContainer", error_container);
    put("onErrorContainer", on_error_container);
    put("background", surface);
    put("onBackground", on_surface);
    put("surface", surface);
    put("onSurface", on_surface);
    put("surfaceVariant", surface_variant);
    put("onSurfaceVariant", on_surface_variant);
    put("outline", outline);
    put("outlineVariant", outline_variant);
    put("shadow", Color32::BLACK);
    put("scrim", Color32::BLACK);
    put("inverseSurface", inverse_surface);
    put("inverseOnSurface", inverse_on_surface);
    put("inversePrimary", inverse_primary);
    put("surfaceDim", surface_dim);
    put("surfaceBright", surface_bright);
    put("surfaceContainerLowest", s_lowest);
    put("surfaceContainerLow", s_low);
    put("surfaceContainer", s_container);
    put("surfaceContainerHigh", s_high);
    put("surfaceContainerHighest", s_highest);

    // Fixed roles（固定亮色/深色内容，适合作为标签与强调色）
    put("primaryFixed", c(h, s * 0.8, 0.87));
    put("onPrimaryFixed", c(h, s, 0.14));
    put("primaryFixedDim", c(h, s * 0.8, 0.76));
    put("onPrimaryFixedVariant", c(h, s, 0.28));
    put("secondaryFixed", c(sec_h, sec_s * 0.9, 0.88));
    put("onSecondaryFixed", c(sec_h, sec_s, 0.15));
    put("secondaryFixedDim", c(sec_h, sec_s * 0.9, 0.77));
    put("onSecondaryFixedVariant", c(sec_h, sec_s, 0.28));
    put("tertiaryFixed", c(ter_h, ter_s * 0.85, 0.87));
    put("onTertiaryFixed", c(ter_h, ter_s, 0.14));
    put("tertiaryFixedDim", c(ter_h, ter_s * 0.85, 0.75));
    put("onTertiaryFixedVariant", c(ter_h, ter_s, 0.28));

    m
}

/// 返回配色方案中若干关键颜色用于设置页预览。
pub fn palette_preview(seed: Color32, dark: bool) -> Vec<(&'static str, Color32)> {
    let m = build_scheme(seed, dark);
    let keys = [
        ("主色", "primary"),
        ("主色容器", "primaryContainer"),
        ("次色容器", "secondaryContainer"),
        ("第三色容器", "tertiaryContainer"),
        ("表面", "surface"),
        ("卡片", "surfaceContainerLow"),
        ("高容器", "surfaceContainerHighest"),
        ("描边", "outline"),
    ];
    keys.iter()
        .map(|(label, key)| (*label, m.get(*key).copied().unwrap_or(Color32::GRAY)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_contains_every_required_role() {
        for dark in [false, true] {
            let scheme = build_scheme(DEFAULT_SEED, dark);
            for role in egui_material3::ColorRole::ALL {
                assert!(
                    scheme.contains_key(role.name()),
                    "配色缺少角色 {} (dark={dark})",
                    role.name()
                );
            }
            // 表面容器层级必须存在明显亮度差，避免组件颜色过于接近
            let l_of = |key: &str| {
                let c = scheme.get(key).copied().unwrap();
                rgb_to_hsl(
                    c.r() as f32 / 255.0,
                    c.g() as f32 / 255.0,
                    c.b() as f32 / 255.0,
                )
                .2
            };
            let lowest = l_of("surfaceContainerLowest");
            let highest = l_of("surfaceContainerHighest");
            assert!(
                (highest - lowest).abs() > 0.12,
                "表面容器层级对比不足：lowest={lowest} highest={highest} dark={dark}"
            );
        }
    }

    #[test]
    fn extracts_warm_seed_from_image() {
        let path = std::env::temp_dir().join("fleetforge_dynamic_color_test.png");
        let mut img = image::RgbImage::new(32, 32);
        for p in img.pixels_mut() {
            *p = image::Rgb([215, 85, 35]);
        }
        img.save(&path).unwrap();
        let seed = extract_seed_from_image(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let (h, s, l) = rgb_to_hsl(
            seed.r() as f32 / 255.0,
            seed.g() as f32 / 255.0,
            seed.b() as f32 / 255.0,
        );
        assert!(h < 40.0 || h > 340.0, "应提取到暖色相，实际 h={h}");
        assert!(
            s > 0.35 && l > 0.35 && l < 0.65,
            "种子应归一化为适中饱和度/亮度: s={s} l={l}"
        );
    }
}
