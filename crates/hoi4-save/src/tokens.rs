// SPDX-License-Identifier: AGPL-3.0-only
//! HOI4bin 二进制 token 常量与底层读取。

pub const TOKEN_EQUALS: u16 = 1;
pub const TOKEN_OPEN: u16 = 3;
pub const TOKEN_CLOSE: u16 = 4;
pub const TOKEN_INT: u16 = 12;
pub const TOKEN_FLOAT: u16 = 13;
pub const TOKEN_BOOL_OR_TEXT: u16 = 14;
pub const TOKEN_STRING: u16 = 15;
pub const TOKEN_UINT: u16 = 20;
pub const TOKEN_TEXT: u16 = 23;
pub const TOKEN_LONG: u16 = 359;
pub const TOKEN_ULONG: u16 = 668;

pub const KEY_ID: u16 = 11;
pub const KEY_NAME: u16 = 27;
pub const KEY_TYPE: u16 = 225;
pub const KEY_VERSION: u16 = 238;
pub const KEY_SHIP: u16 = 10400;
pub const KEY_MISSION: u16 = 11450;
pub const KEY_EQUIPMENT: u16 = 12110;
pub const KEY_DEFINITION: u16 = 12259;
pub const KEY_LOGICAL_COUNTRY: u16 = 13328;
pub const KEY_ENGAGEMENT_RULE: u16 = 13358;
pub const KEY_NAVY_ID: u16 = 13477;
pub const KEY_NAME_OVERRIDE: u16 = 14561;
pub const KEY_FLEET: u16 = 15156;
pub const KEY_TASK_FORCE: u16 = 15157;
pub const KEY_SHIP_NAME: u16 = 15500;
pub const KEY_NAVY_THEATER: u16 = 15159;
pub const KEY_EQUIPMENTS: u16 = 12122;
pub const KEY_MODULES: u16 = 15211;
pub const KEY_UPGRADES: u16 = 12393;
pub const KEY_OBSOLETE: u16 = 12396;
pub const KEY_PARENT_ID: u16 = 14293;
pub const KEY_MANPOWER: u16 = 10300;
pub const KEY_IS_ARCHETYPE: u16 = 12104;

pub const KEY_DEF_SUBMARINE: u16 = 12173;
pub const KEY_DEF_CARRIER: u16 = 12175;

pub const TOKEN_OPEN_BYTES: [u8; 2] = TOKEN_OPEN.to_le_bytes();
pub const TOKEN_CLOSE_BYTES: [u8; 2] = TOKEN_CLOSE.to_le_bytes();

/// `fleet = {` 的字节模式，用于定位舰队块与战区引用。
pub const FLEET_OPEN_PATTERN: [u8; 6] = [
    0x34, 0x3b, // 15156 fleet
    0x01, 0x00, // =
    0x03, 0x00, // {
];

/// type-61 扫描前缀: id = { id = uint32
pub const TYPE61_SCAN_PREFIX: [u8; 12] = [
    0x0b, 0x00, 0x01, 0x00, 0x03, 0x00, 0x0b, 0x00, 0x01, 0x00, 0x14, 0x00,
];
/// type-61 扫描中段: type = uint32
pub const TYPE61_SCAN_MIDDLE: [u8; 6] = [0xe1, 0x00, 0x01, 0x00, 0x14, 0x00];

/// 存档内以 token 编号表示的舰船定义（没有字符串值的 token）。
pub fn definition_name_from_token(number: u16) -> Option<&'static str> {
    match number {
        KEY_DEF_SUBMARINE => Some("submarine"),
        KEY_DEF_CARRIER => Some("carrier"),
        12174 => Some("destroyer"),
        12176 => Some("light_cruiser"),
        12177 => Some("heavy_cruiser"),
        12178 => Some("battle_cruiser"),
        12179 => Some("battleship"),
        _ => None,
    }
}
