// SPDX-License-Identifier: AGPL-3.0-only
//! HOI4 FleetForge —— 基于 egui + egui-material3 的 HOI4 海军编队外部 GUI 修改器。

#![windows_subsystem = "windows"]

mod app;
mod dynamic_color;
mod pages;
mod paths;
mod ripple;
mod theme;
mod widgets;
mod worker;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("HOI4 FleetForge")
            .with_app_id("hoi4-fleetforge")
            .with_inner_size([1360.0, 820.0])
            .with_min_inner_size([1040.0, 660.0]),
        ..Default::default()
    };
    eframe::run_native(
        "HOI4 FleetForge",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
