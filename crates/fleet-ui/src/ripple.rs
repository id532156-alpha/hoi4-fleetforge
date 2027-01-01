// SPDX-License-Identifier: AGPL-3.0-only
//! Material Design Ripple 点击涟漪：在**被点击的控件矩形内**扩散圆形水波，
//! 从点击位置向外放大并淡出，裁剪在控件范围内（不再使用全屏墨点/多环特效）。
//! 仅在存在活动涟漪时请求重绘，动画结束后完全停止重绘。

use eframe::egui::{Color32, Context, Id, LayerId, Order, Pos2, Rect};
use egui_material3::ColorRole;
use std::time::Duration;

const DURATION: f64 = 0.48;
const MAX_RIPPLES: usize = 16;

struct Ripple {
    center: Pos2,
    rect: Rect,
    start: f64,
}

pub struct RippleFx {
    ripples: Vec<Ripple>,
}

impl Default for RippleFx {
    fn default() -> Self {
        Self::new()
    }
}

impl RippleFx {
    pub fn new() -> Self {
        Self {
            ripples: Vec::new(),
        }
    }

    pub fn update(&mut self, ctx: &Context, now: f64) {
        // 本帧被点击的控件（egui 命中测试结果）→ 获取其矩形，涟漪只在该控件内绘制
        let clicked = ctx.interaction_snapshot(|s| s.clicked);
        if let Some(id) = clicked {
            if let Some(resp) = ctx.read_response(id) {
                let rect = resp.rect.intersect(resp.interact_rect);
                let rect = if rect.is_positive() { rect } else { resp.rect };
                if rect.is_positive() {
                    let pointer =
                        ctx.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()));
                    let center = pointer
                        .map(|p| {
                            Pos2::new(
                                p.x.clamp(rect.left(), rect.right()),
                                p.y.clamp(rect.top(), rect.bottom()),
                            )
                        })
                        .unwrap_or_else(|| rect.center());
                    if self.ripples.len() >= MAX_RIPPLES {
                        self.ripples.remove(0);
                    }
                    self.ripples.push(Ripple {
                        center,
                        rect,
                        start: now,
                    });
                }
            }
        }

        self.ripples.retain(|r| now - r.start < DURATION);
        if !self.ripples.is_empty() {
            self.draw(ctx, now);
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn ripple_color(ctx: &Context, alpha: u8) -> Color32 {
        // 使用 onSurface 作为状态层颜色（亮色主题为深墨、暗色主题为浅白），
        // 与 Material 3 的 ripple / state layer 语义一致。
        let theme = egui_material3::MaterialTheme::of(ctx);
        let c = theme.color(ColorRole::OnSurface);
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
    }

    fn draw(&self, ctx: &Context, now: f64) {
        let base_painter =
            ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("ff_ripple")));
        for r in &self.ripples {
            let t = (((now - r.start) / DURATION).clamp(0.0, 1.0)) as f32;
            // 快速展开、缓慢淡出（Material ripple 的常见节奏）
            let ease = 1.0 - (1.0 - t).powi(2);
            let corners = [
                r.rect.left_top(),
                r.rect.right_top(),
                r.rect.left_bottom(),
                r.rect.right_bottom(),
            ];
            let max_r = corners
                .iter()
                .map(|p| p.distance(r.center))
                .fold(0.0f32, f32::max)
                + 2.0;
            let radius = (max_r * ease).max(1.0);
            let fade = (1.0 - t).powf(1.6);

            // 裁剪到控件矩形（略内缩，避免明显溢出圆角按钮的四个角）
            let corner_hint = (r.rect.height() * 0.5).min(16.0) * 0.28;
            let clip = r.rect.shrink(corner_hint.min(r.rect.width() * 0.1));
            let painter = base_painter.with_clip_rect(clip);

            // 用三层低透明度同心圆模拟中心稍实、边缘柔和的 Ripple 状态层
            let a_outer = (20.0 * fade).round().clamp(0.0, 255.0) as u8;
            let a_mid = (22.0 * fade).round().clamp(0.0, 255.0) as u8;
            let a_inner = (24.0 * fade).round().clamp(0.0, 255.0) as u8;
            painter.circle_filled(r.center, radius, Self::ripple_color(ctx, a_outer));
            if radius > 4.0 {
                painter.circle_filled(r.center, radius * 0.72, Self::ripple_color(ctx, a_mid));
                painter.circle_filled(r.center, radius * 0.42, Self::ripple_color(ctx, a_inner));
            }
        }
    }
}
