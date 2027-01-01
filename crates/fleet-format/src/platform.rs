// SPDX-License-Identifier: AGPL-3.0-only
//! 舰种平台（仅用于基础分类、预备役水面/潜艇分组与界面展示）。
//! 本工具不再使用“角色”概念，编队完全按具体舰艇设计进行。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Carrier,
    Battleship,
    Cruiser,
    Destroyer,
    Submarine,
    NuclearSubmarine,
}

impl Platform {
    pub fn label_zh(&self) -> &'static str {
        match self {
            Platform::Carrier => "航空母舰",
            Platform::Battleship => "战列舰",
            Platform::Cruiser => "巡洋舰",
            Platform::Destroyer => "驱逐舰",
            Platform::Submarine => "常规潜艇",
            Platform::NuclearSubmarine => "核潜艇",
        }
    }
    /// 预备役分组：水面舰艇 / 潜艇
    pub fn is_submarine(&self) -> bool {
        matches!(self, Platform::Submarine | Platform::NuclearSubmarine)
    }
    pub fn all() -> &'static [Platform] {
        &[
            Platform::Carrier,
            Platform::Battleship,
            Platform::Cruiser,
            Platform::Destroyer,
            Platform::Submarine,
            Platform::NuclearSubmarine,
        ]
    }
}
