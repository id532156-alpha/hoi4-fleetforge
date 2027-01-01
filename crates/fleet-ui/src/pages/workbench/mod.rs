// SPDX-License-Identifier: AGPL-3.0-only
//! 页面 1：编成工作台。
//!
//! 子模块：
//! - [`library`]：左侧舰船库（舰船设计 / 现役编成）
//! - [`designer`]：中间舰队设计器（小队按具体舰艇设计编辑）
//! - [`detail`]：右栏选中舰船设计的数值与模块详情
//! - [`planning`]：右侧实时规划
//! - [`shared`]：共享数据预览与设计解析辅助

mod designer;
mod detail;
mod library;
mod planning;
mod shared;

pub use designer::designer_panel;
pub use library::library_panel;
pub use planning::planning_panel;
pub use shared::mission_label;
