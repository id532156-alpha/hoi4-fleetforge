// SPDX-License-Identifier: AGPL-3.0-only
//! HOI4 二进制存档（HOI4bin）读取、舰队/特遣队/舰船索引、设计清单扫描，
//! 以及"只移动现有舰船块"的存档重建、流式写盘与写后校验。
//!
//! 设计要点：
//! * 只解析需要的结构（顶层块、`fleet`、`task_force`、`ship`、`equipments` 的船体设计），
//!   其余块通过 `find_matching_block` 整块跳过；不构建全量 AST。
//! * 舰船不保存字节副本，只保存相对源存档的字节区间，写盘时从源存档复制。
//! * 写盘采用"分段流式"方式：源存档区间 + 新构造的舰队/引用字节，边写边算 SHA-256。

pub mod tokens;
pub mod write;

use memchr::memmem;
use std::collections::BTreeSet;
use std::ops::Range;
use thiserror::Error;
use tokens::*;

pub use write::{
    build_segments, sha256_hex, validate_output, write_save_file, BuildReport, TargetFleet,
    TargetTaskForce, ValidationReport,
};

#[derive(Debug, Error)]
pub enum SaveError {
    #[error("不是二进制 HOI4 存档（缺少 HOI4bin 头）")]
    NotBinary,
    #[error("存档在偏移 {0} 处意外结束")]
    UnexpectedEof(usize),
    #[error("偏移 {offset} 处不是期望的 token：{msg}")]
    Parse { offset: usize, msg: String },
    #[error("偏移 {0} 处的块没有闭合")]
    UnclosedBlock(usize),
    #[error("type-61 ID 重复：{0}")]
    DuplicateType61(i64),
    #[error("未找到顶层字段 {0}")]
    MissingTopLevel(&'static str),
    #[error("校验失败：{0}")]
    Validation(String),
    #[error("IO 错误：{0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, SaveError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    /// 开括号 `{` 的字节偏移
    pub start: usize,
    /// 闭括号 `}` 的字节偏移
    pub end: usize,
}

impl Block {
    pub fn end_exclusive(&self) -> usize {
        self.end + 2
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    /// 没有标量值的 token（由编号表达语义）
    None,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub number: u16,
    pub value: Value,
    pub start: usize,
    pub end: usize,
}

impl Token {
    pub fn as_i64(&self) -> Option<i64> {
        match self.value {
            Value::Int(v) => Some(v),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self.value {
            Value::Int(v) => Some(v as f64),
            Value::Float(v) => Some(v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match &self.value {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
    /// 标量的字符串/数字表示；无值 token 返回其编号。
    pub fn scalar_text(&self) -> String {
        match &self.value {
            Value::Str(s) => s.clone(),
            Value::Int(v) => v.to_string(),
            Value::Float(v) => v.to_string(),
            Value::Bool(b) => b.to_string(),
            Value::None => self.number.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Item {
    Token(Span),
    Block(Block),
}

/// 顶层键值对列表中的值（忽略 token 内容，仅保留区间与块）。
#[derive(Debug, Clone, Copy)]
pub struct Pair {
    pub key: u16,
    pub item: Item,
}

fn read_u16(data: &[u8], off: usize) -> Result<u16> {
    if off + 2 > data.len() {
        return Err(SaveError::UnexpectedEof(off));
    }
    Ok(u16::from_le_bytes([data[off], data[off + 1]]))
}

fn read_i32(data: &[u8], off: usize) -> Result<i32> {
    if off + 4 > data.len() {
        return Err(SaveError::UnexpectedEof(off));
    }
    Ok(i32::from_le_bytes([
        data[off],
        data[off + 1],
        data[off + 2],
        data[off + 3],
    ]))
}

fn read_u32(data: &[u8], off: usize) -> Result<u32> {
    if off + 4 > data.len() {
        return Err(SaveError::UnexpectedEof(off));
    }
    Ok(u32::from_le_bytes([
        data[off],
        data[off + 1],
        data[off + 2],
        data[off + 3],
    ]))
}

fn read_i64(data: &[u8], off: usize) -> Result<i64> {
    if off + 8 > data.len() {
        return Err(SaveError::UnexpectedEof(off));
    }
    let mut b = [0u8; 8];
    b.copy_from_slice(&data[off..off + 8]);
    Ok(i64::from_le_bytes(b))
}

fn read_u64(data: &[u8], off: usize) -> Result<u64> {
    if off + 8 > data.len() {
        return Err(SaveError::UnexpectedEof(off));
    }
    let mut b = [0u8; 8];
    b.copy_from_slice(&data[off..off + 8]);
    Ok(u64::from_le_bytes(b))
}

/// 跳过一个 token，不分配内存。返回新偏移。
pub fn skip_token(data: &[u8], offset: usize) -> Result<usize> {
    let number = read_u16(data, offset)?;
    let mut off = offset + 2;
    match number {
        TOKEN_INT | TOKEN_FLOAT | TOKEN_UINT => off += 4,
        TOKEN_BOOL_OR_TEXT => {
            if off >= data.len() {
                return Err(SaveError::UnexpectedEof(off));
            }
            let marker = data[off];
            off += 1;
            if marker > 1 {
                let len = read_u16(data, off)? as usize;
                off += 2 + len;
            }
        }
        TOKEN_STRING | TOKEN_TEXT => {
            let len = read_u16(data, off)? as usize;
            off += 2 + len;
        }
        TOKEN_LONG | TOKEN_ULONG => off += 8,
        _ => {}
    }
    if off > data.len() {
        return Err(SaveError::UnexpectedEof(offset));
    }
    Ok(off)
}

/// 读取一个 token。返回 (token, 新偏移)。
pub fn read_token(data: &[u8], offset: usize) -> Result<(Token, usize)> {
    let number = read_u16(data, offset)?;
    let mut off = offset + 2;
    let value = match number {
        TOKEN_INT => {
            let v = read_i32(data, off)? as i64;
            off += 4;
            Value::Int(v)
        }
        TOKEN_FLOAT => {
            let scaled = read_i32(data, off)?;
            // 1.19 存档 float 占 8 字节：4 字节缩放值 + 4 字节填充
            off += 8;
            Value::Float(scaled as f64 / 1000.0)
        }
        TOKEN_BOOL_OR_TEXT => {
            if off >= data.len() {
                return Err(SaveError::UnexpectedEof(off));
            }
            let marker = data[off];
            off += 1;
            if marker <= 1 {
                Value::Bool(marker == 1)
            } else {
                let len = read_u16(data, off)? as usize;
                off += 2;
                if off + len > data.len() {
                    return Err(SaveError::UnexpectedEof(off));
                }
                let s = String::from_utf8_lossy(&data[off..off + len]).into_owned();
                off += len;
                Value::Str(s)
            }
        }
        TOKEN_STRING | TOKEN_TEXT => {
            let len = read_u16(data, off)? as usize;
            off += 2;
            if off + len > data.len() {
                return Err(SaveError::UnexpectedEof(off));
            }
            let s = String::from_utf8_lossy(&data[off..off + len]).into_owned();
            off += len;
            Value::Str(s)
        }
        TOKEN_UINT => {
            let v = read_u32(data, off)? as i64;
            off += 4;
            Value::Int(v)
        }
        TOKEN_LONG => {
            let v = read_i64(data, off)?;
            off += 8;
            Value::Int(v)
        }
        TOKEN_ULONG => {
            let v = read_u64(data, off)? as i64;
            off += 8;
            Value::Int(v)
        }
        _ => Value::None,
    };
    Ok((
        Token {
            number,
            value,
            start: offset,
            end: off,
        },
        off,
    ))
}

/// 给定开括号 `{` 的偏移，返回匹配的闭括号 `}` 的偏移。
pub fn find_matching_block(data: &[u8], opening: usize) -> Result<usize> {
    let mut depth = 0i32;
    let mut off = opening;
    while off < data.len() {
        let number = read_u16(data, off)?;
        if number == TOKEN_OPEN {
            depth += 1;
            off += 2;
        } else if number == TOKEN_CLOSE {
            depth -= 1;
            if depth == 0 {
                return Ok(off);
            }
            off += 2;
        } else {
            off = skip_token(data, off)?;
        }
    }
    Err(SaveError::UnclosedBlock(opening))
}

/// 解析块内顶层 key = value 对（嵌套块整体跳过，不展开）。
/// 对列表中出现的独立 `{`（位置数据）安全跳过。
pub fn parse_pairs(data: &[u8], block: Block) -> Result<Vec<Pair>> {
    let mut pairs = Vec::new();
    let mut off = block.start + 2;
    let closing = block.end;
    while off < closing {
        let (key, next) = read_token(data, off)?;
        off = next;
        if key.number == TOKEN_CLOSE {
            break;
        }
        if key.number == TOKEN_OPEN {
            let nested_close = find_matching_block(data, key.start)?;
            off = nested_close + 2;
            continue;
        }
        let (equals, next) = read_token(data, off)?;
        if equals.number != TOKEN_EQUALS {
            return Err(SaveError::Parse {
                offset: key.start,
                msg: format!("token {} 后应为 '='", key.number),
            });
        }
        off = next;
        let (value, next) = read_token(data, off)?;
        off = next;
        if value.number == TOKEN_OPEN {
            let nested_close = find_matching_block(data, value.start)?;
            off = nested_close + 2;
            pairs.push(Pair {
                key: key.number,
                item: Item::Block(Block {
                    start: value.start,
                    end: nested_close,
                }),
            });
        } else {
            pairs.push(Pair {
                key: key.number,
                item: Item::Token(Span {
                    start: value.start,
                    end: value.end,
                }),
            });
        }
    }
    Ok(pairs)
}

/// 解析块并同时保留顶层标量 token 的完整值（用于设计等需要标量值的场景）。
pub fn parse_pairs_with_tokens(data: &[u8], block: Block) -> Result<Vec<(u16, ParsedItem)>> {
    let mut pairs = Vec::new();
    let mut off = block.start + 2;
    let closing = block.end;
    while off < closing {
        let (key, next) = read_token(data, off)?;
        off = next;
        if key.number == TOKEN_CLOSE {
            break;
        }
        if key.number == TOKEN_OPEN {
            let nested_close = find_matching_block(data, key.start)?;
            off = nested_close + 2;
            continue;
        }
        let (equals, next) = read_token(data, off)?;
        if equals.number != TOKEN_EQUALS {
            return Err(SaveError::Parse {
                offset: key.start,
                msg: format!("token {} 后应为 '='", key.number),
            });
        }
        off = next;
        let (value, next) = read_token(data, off)?;
        off = next;
        if value.number == TOKEN_OPEN {
            let nested_close = find_matching_block(data, value.start)?;
            off = nested_close + 2;
            pairs.push((
                key.number,
                ParsedItem::Block(Block {
                    start: value.start,
                    end: nested_close,
                }),
            ));
        } else {
            pairs.push((key.number, ParsedItem::Token(value)));
        }
    }
    Ok(pairs)
}

#[derive(Debug, Clone)]
pub enum ParsedItem {
    Token(Token),
    Block(Block),
}

pub fn first_pair(pairs: &[Pair], key: u16) -> Option<Pair> {
    pairs.iter().find(|p| p.key == key).copied()
}

/// 解析 `id = { id = X type = Y }` 块，返回 (id, type, id 的 span)。
pub fn parse_id_block(data: &[u8], block: Block) -> Result<(i64, i64, Option<Span>)> {
    let pairs = parse_pairs(data, block)?;
    let id_item = first_pair(&pairs, KEY_ID);
    let type_item = first_pair(&pairs, KEY_TYPE);
    let id = match id_item.map(|p| p.item) {
        Some(Item::Token(span)) => {
            let (t, _) = read_token(data, span.start)?;
            t.as_i64().ok_or(SaveError::Parse {
                offset: span.start,
                msg: "id 不是整数".into(),
            })?
        }
        _ => {
            return Err(SaveError::Parse {
                offset: block.start,
                msg: "无效的 id 块（缺少 id）".into(),
            })
        }
    };
    let id_type = match type_item.map(|p| p.item) {
        Some(Item::Token(span)) => {
            let (t, _) = read_token(data, span.start)?;
            t.as_i64().unwrap_or(-1)
        }
        _ => -1,
    };
    let id_span = match id_item.map(|p| p.item) {
        Some(Item::Token(span)) => Some(span),
        _ => None,
    };
    Ok((id, id_type, id_span))
}

#[derive(Debug, Clone)]
pub struct Ship {
    pub game_id: i64,
    pub definition: String,
    pub design_id: i64,
    pub name: Option<String>,
    /// 舰船块在源存档中的字节区间（含 `ship = { ... }` 整体）
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct TaskForce {
    pub task_force_id: i64,
    pub id_type: i64,
    pub name: String,
    pub logical_country: Option<String>,
    pub mission: Option<i64>,
    pub engagement_rule: Option<i64>,
    /// 开括号偏移
    pub block_start: usize,
    /// 闭括号之后
    pub block_end: usize,
    pub id_span: Span,
    pub name_span: Span,
    pub mission_span: Option<Span>,
    pub engagement_rule_span: Option<Span>,
    pub ships: Vec<Ship>,
}

impl TaskForce {
    pub fn span_start(&self) -> usize {
        self.block_start - 4
    }
    pub fn span_end(&self) -> usize {
        self.block_end
    }
}

#[derive(Debug, Clone)]
pub struct Fleet {
    pub fleet_id: i64,
    pub id_type: i64,
    pub name: String,
    /// `fleet` 键 token 的起始偏移
    pub key_start: usize,
    pub block_start: usize,
    pub block_end: usize,
    pub id_span: Span,
    pub name_span: Span,
    pub task_force_spans: Vec<Span>,
    pub task_forces: Vec<TaskForce>,
}

#[derive(Debug, Clone, Copy)]
pub struct FleetReference {
    pub fleet_id: i64,
    pub start: usize,
    pub end: usize,
}

fn token_at(data: &[u8], span: Span) -> Result<Token> {
    read_token(data, span.start).map(|(t, _)| t)
}

fn parse_ship(data: &[u8], block: Block) -> Result<Option<Ship>> {
    let pairs = parse_pairs(data, block)?;
    let id_block = match first_pair(&pairs, KEY_ID).map(|p| p.item) {
        Some(Item::Block(b)) => b,
        _ => return Ok(None),
    };
    let (game_id, _t, _) = parse_id_block(data, id_block)?;
    let definition = match first_pair(&pairs, KEY_DEFINITION).map(|p| p.item) {
        Some(Item::Token(span)) => {
            let tok = token_at(data, span)?;
            match &tok.value {
                Value::Str(s) => s.clone(),
                _ => definition_name_from_token(tok.number)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("token_{}", tok.number)),
            }
        }
        _ => return Ok(None),
    };
    let equipment = match first_pair(&pairs, KEY_EQUIPMENT).map(|p| p.item) {
        Some(Item::Block(b)) => b,
        _ => return Ok(None),
    };
    let equip_pairs = parse_pairs(data, equipment)?;
    let item_block = match first_pair(&equip_pairs, KEY_EQUIPMENT).map(|p| p.item) {
        Some(Item::Block(b)) => b,
        _ => return Ok(None),
    };
    let item_pairs = parse_pairs(data, item_block)?;
    let equip_id_block = match first_pair(&item_pairs, KEY_ID).map(|p| p.item) {
        Some(Item::Block(b)) => b,
        _ => return Ok(None),
    };
    let (design_id, _et, _) = parse_id_block(data, equip_id_block)?;

    let mut name = None;
    if let Some(Item::Block(nb)) = first_pair(&pairs, KEY_SHIP_NAME).map(|p| p.item) {
        if let Ok(name_pairs) = parse_pairs(data, nb) {
            if let Some(Item::Token(span)) =
                first_pair(&name_pairs, KEY_NAME_OVERRIDE).map(|p| p.item)
            {
                if let Ok(tok) = token_at(data, span) {
                    if let Value::Str(s) = tok.value {
                        name = Some(s);
                    }
                }
            }
        }
    }

    Ok(Some(Ship {
        game_id,
        definition,
        design_id,
        name,
        span: Span {
            start: block.start - 4,
            end: block.end + 2,
        },
    }))
}

fn parse_task_force(data: &[u8], block: Block) -> Result<Option<TaskForce>> {
    let pairs = parse_pairs(data, block)?;
    let id_block = match first_pair(&pairs, KEY_ID).map(|p| p.item) {
        Some(Item::Block(b)) => b,
        _ => return Ok(None),
    };
    let (task_force_id, id_type, id_span) = parse_id_block(data, id_block)?;
    let Some(id_span) = id_span else {
        return Ok(None);
    };
    let name_pair = match first_pair(&pairs, KEY_NAME).map(|p| p.item) {
        Some(Item::Token(span)) => span,
        _ => return Ok(None),
    };
    let name_tok = token_at(data, name_pair)?;
    let Some(name) = name_tok.as_str().map(str::to_string) else {
        return Ok(None);
    };

    let logical_country = match first_pair(&pairs, KEY_LOGICAL_COUNTRY).map(|p| p.item) {
        Some(Item::Token(span)) => token_at(data, span)?.as_str().map(str::to_string),
        _ => None,
    };

    let mut mission = None;
    let mut engagement_rule = None;
    let mut mission_span = None;
    let mut engagement_rule_span = None;
    if let Some(Item::Block(mb)) = first_pair(&pairs, KEY_MISSION).map(|p| p.item) {
        let mpairs = parse_pairs(data, mb)?;
        if let Some(Item::Token(span)) = first_pair(&mpairs, KEY_MISSION).map(|p| p.item) {
            mission_span = Some(span);
            mission = token_at(data, span)?.as_i64();
        }
        if let Some(Item::Token(span)) = first_pair(&mpairs, KEY_ENGAGEMENT_RULE).map(|p| p.item) {
            engagement_rule_span = Some(span);
            engagement_rule = token_at(data, span)?.as_i64();
        }
    }

    let mut ships = Vec::new();
    for p in &pairs {
        if p.key == KEY_SHIP {
            if let Item::Block(sb) = p.item {
                if let Some(ship) = parse_ship(data, sb)? {
                    ships.push(ship);
                }
            }
        }
    }

    Ok(Some(TaskForce {
        task_force_id,
        id_type,
        name,
        logical_country,
        mission,
        engagement_rule,
        block_start: block.start,
        block_end: block.end + 2,
        id_span,
        name_span: Span {
            start: name_tok.start,
            end: name_tok.end,
        },
        mission_span,
        engagement_rule_span,
        ships,
    }))
}

/// 扫描存档中的全部 `fleet = { ... }` 定义与战区引用。
pub fn scan_fleet_sections(data: &[u8]) -> Result<(Vec<Fleet>, Vec<FleetReference>)> {
    let finder = memmem::Finder::new(&FLEET_OPEN_PATTERN);
    let mut fleets = Vec::new();
    let mut references = Vec::new();
    let mut position = 0usize;
    while let Some(found) = finder.find(&data[position..]) {
        let key_start = position + found;
        let opening = key_start + 4;
        let Ok(closing) = find_matching_block(data, opening) else {
            position = key_start + 1;
            continue;
        };
        let block = Block {
            start: opening,
            end: closing,
        };
        let Ok(pairs) = parse_pairs(data, block) else {
            position = closing + 2;
            continue;
        };
        let id_value = first_pair(&pairs, KEY_ID).map(|p| p.item);
        let type_value = first_pair(&pairs, KEY_TYPE).map(|p| p.item);

        match id_value {
            Some(Item::Block(id_block)) => {
                let parsed = (|| -> Result<Option<Fleet>> {
                    let (fleet_id, id_type, id_span) = parse_id_block(data, id_block)?;
                    let Some(id_span) = id_span else {
                        return Ok(None);
                    };
                    let name_pair = match first_pair(&pairs, KEY_NAME).map(|p| p.item) {
                        Some(Item::Token(span)) => span,
                        _ => return Ok(None),
                    };
                    let name_tok = token_at(data, name_pair)?;
                    let Some(name) = name_tok.as_str().map(str::to_string) else {
                        return Ok(None);
                    };
                    let mut tf_spans = Vec::new();
                    let mut task_forces = Vec::new();
                    for p in &pairs {
                        if p.key == KEY_TASK_FORCE {
                            if let Item::Block(tb) = p.item {
                                tf_spans.push(Span {
                                    start: tb.start - 4,
                                    end: tb.end + 2,
                                });
                                if let Some(tf) = parse_task_force(data, tb)? {
                                    task_forces.push(tf);
                                }
                            }
                        }
                    }
                    Ok(Some(Fleet {
                        fleet_id,
                        id_type,
                        name,
                        key_start,
                        block_start: opening,
                        block_end: closing + 2,
                        id_span,
                        name_span: Span {
                            start: name_tok.start,
                            end: name_tok.end,
                        },
                        task_force_spans: tf_spans,
                        task_forces,
                    }))
                })();
                if let Ok(Some(fleet)) = parsed {
                    fleets.push(fleet);
                }
            }
            Some(Item::Token(span)) => {
                let id_tok = token_at(data, span)?;
                let is_ref = match type_value {
                    Some(Item::Token(ts)) => token_at(data, ts)?.as_i64() == Some(61),
                    _ => false,
                };
                if is_ref {
                    if let Some(fleet_id) = id_tok.as_i64() {
                        references.push(FleetReference {
                            fleet_id,
                            start: key_start,
                            end: closing + 2,
                        });
                    }
                }
            }
            None => {}
        }
        position = closing + 2;
    }
    Ok((fleets, references))
}

/// 扫描存档中全部 type-61 对象 ID（舰队与特遣队）。重复则报错。
pub fn scan_type61_ids(data: &[u8]) -> Result<BTreeSet<i64>> {
    let prefix = memmem::Finder::new(&TYPE61_SCAN_PREFIX);
    let mut used = BTreeSet::new();
    let mut offset = 0usize;
    while let Some(found) = prefix.find(&data[offset..]) {
        let pos = offset + found;
        let payload = pos + TYPE61_SCAN_PREFIX.len();
        if payload + 14 > data.len() {
            break;
        }
        if data[payload + 4..payload + 10] == TYPE61_SCAN_MIDDLE {
            let value = u32::from_le_bytes([
                data[payload],
                data[payload + 1],
                data[payload + 2],
                data[payload + 3],
            ]) as i64;
            let kind = u32::from_le_bytes([
                data[payload + 10],
                data[payload + 11],
                data[payload + 12],
                data[payload + 13],
            ]);
            if kind == 61 && !used.insert(value) {
                return Err(SaveError::DuplicateType61(value));
            }
        }
        offset = pos + 1;
    }
    Ok(used)
}

/// 顶层 `key = int` 的位置与值。
#[derive(Debug, Clone, Copy)]
pub struct TopInt {
    pub span: Span,
    pub value: i64,
    pub token_number: u16,
}

/// 遍历顶层键（不展开块），找到指定键的整数标量。
pub fn locate_top_level_int(data: &[u8], key_number: u16) -> Result<TopInt> {
    let mut off = if data.starts_with(b"HOI4bin") { 7 } else { 0 };
    while off < data.len() {
        let (key, next) = read_token(data, off)?;
        off = next;
        if key.number == TOKEN_CLOSE {
            break;
        }
        let (equals, next) = read_token(data, off)?;
        if equals.number != TOKEN_EQUALS {
            return Err(SaveError::Parse {
                offset: key.start,
                msg: format!("token {} 后应为 '='", key.number),
            });
        }
        off = next;
        let (value, next) = read_token(data, off)?;
        off = next;
        if value.number == TOKEN_OPEN {
            let closing = find_matching_block(data, value.start)?;
            off = closing + 2;
            continue;
        }
        if key.number == key_number {
            let int = value.as_i64().ok_or(SaveError::Parse {
                offset: value.start,
                msg: "值不是整数".into(),
            })?;
            return Ok(TopInt {
                span: Span {
                    start: value.start,
                    end: value.end,
                },
                value: int,
                token_number: value.number,
            });
        }
    }
    Err(SaveError::MissingTopLevel("int key"))
}

/// 找到顶层块（如 `equipments = { ... }`）。
pub fn locate_top_level_block(data: &[u8], key_number: u16) -> Result<Option<Block>> {
    let mut off = if data.starts_with(b"HOI4bin") { 7 } else { 0 };
    while off < data.len() {
        let (key, next) = read_token(data, off)?;
        off = next;
        if key.number == TOKEN_CLOSE {
            break;
        }
        if key.number == TOKEN_OPEN {
            continue;
        }
        let (equals, next) = read_token(data, off)?;
        if equals.number != TOKEN_EQUALS {
            return Err(SaveError::Parse {
                offset: key.start,
                msg: format!("token {} 后应为 '='", key.number),
            });
        }
        off = next;
        let (value, next) = read_token(data, off)?;
        off = next;
        if value.number == TOKEN_OPEN {
            let closing = find_matching_block(data, value.start)?;
            off = closing + 2;
            if key.number == key_number {
                return Ok(Some(Block {
                    start: value.start,
                    end: closing,
                }));
            }
        }
        if off == 0 {
            break;
        }
    }
    Ok(None)
}

/// 存档中的舰船设计（来自 `equipments` 块中包含 `modules` 的条目）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SaveDesign {
    pub id: i64,
    pub hull: String,
    pub name: String,
    pub version: Option<i64>,
    pub parent_id: Option<i64>,
    pub modules: Vec<String>,
    /// 升级项（名字 -> 等级），通常为空
    pub upgrades: Vec<(String, i64)>,
    pub obsolete: bool,
    pub manpower: Option<f64>,
}

fn token_string_at(data: &[u8], span: Span) -> Option<String> {
    read_token(data, span.start)
        .ok()
        .and_then(|(t, _)| match t.value {
            Value::Str(s) => Some(s),
            _ => None,
        })
}

/// 解析 `equipments` 顶层块，返回所有含 `modules` 的舰船设计。
pub fn scan_designs(data: &[u8]) -> Result<Vec<SaveDesign>> {
    let Some(block) = locate_top_level_block(data, KEY_EQUIPMENTS)? else {
        return Ok(Vec::new());
    };
    let mut designs = Vec::new();
    let mut off = block.start + 2;
    while off < block.end {
        let (key, next) = read_token(data, off)?;
        off = next;
        if key.number == TOKEN_CLOSE {
            break;
        }
        if key.number == TOKEN_OPEN {
            let cl = find_matching_block(data, key.start)?;
            off = cl + 2;
            continue;
        }
        let (equals, next) = read_token(data, off)?;
        if equals.number != TOKEN_EQUALS {
            return Err(SaveError::Parse {
                offset: key.start,
                msg: "equipments 条目缺少 '='".into(),
            });
        }
        off = next;
        let (value, next) = read_token(data, off)?;
        off = next;
        if value.number != TOKEN_OPEN {
            continue;
        }
        let value_closing = find_matching_block(data, value.start)?;
        off = value_closing + 2;
        let entry_block = Block {
            start: value.start,
            end: value_closing,
        };
        let Ok(pairs) = parse_pairs_with_tokens(data, entry_block) else {
            continue;
        };
        // 快速过滤：必须含 modules 与 id 块
        let has_modules = pairs
            .iter()
            .any(|(k, v)| *k == KEY_MODULES && matches!(v, ParsedItem::Block(_)));
        if !has_modules {
            continue;
        }
        let mut id = None;
        let mut parent_id = None;
        let mut modules = Vec::new();
        let mut upgrades = Vec::new();
        for (k, v) in &pairs {
            match (*k, v) {
                (KEY_ID, ParsedItem::Block(b)) => {
                    if let Ok((v, _, _)) = parse_id_block(data, *b) {
                        id = Some(v);
                    }
                }
                (KEY_PARENT_ID, ParsedItem::Block(b)) => {
                    if let Ok((v, _, _)) = parse_id_block(data, *b) {
                        parent_id = Some(v);
                    }
                }
                (KEY_MODULES, ParsedItem::Block(b)) => {
                    if let Ok(mod_pairs) = parse_pairs(data, *b) {
                        for mp in mod_pairs {
                            if let Item::Token(span) = mp.item {
                                if let Some(s) = token_string_at(data, span) {
                                    modules.push(s);
                                }
                            }
                        }
                    }
                }
                (KEY_UPGRADES, ParsedItem::Block(b)) => {
                    if let Ok(up_pairs) = parse_pairs_with_tokens(data, *b) {
                        for (uk, uv) in up_pairs {
                            if let ParsedItem::Token(tok) = uv {
                                if let Some(level) = tok.as_i64() {
                                    let name = format!("upgrade_{uk}");
                                    upgrades.push((name, level));
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        let Some(id) = id else { continue };
        let hull = match &key.value {
            Value::Str(s) => s.clone(),
            _ => format!("token_{}", key.number),
        };
        let name = pairs
            .iter()
            .find_map(|(k, v)| match (k, v) {
                (k, ParsedItem::Token(t)) if *k == KEY_NAME && t.start == 0 => None,
                _ => None,
            })
            .unwrap_or_default();
        // 上面的 name 通过 Token 直接读取更可靠
        let name = pairs
            .iter()
            .find_map(|(k, v)| {
                if *k != KEY_NAME {
                    return None;
                }
                match v {
                    ParsedItem::Token(t) => match &t.value {
                        Value::Str(s) => Some(s.clone()),
                        _ => None,
                    },
                    _ => None,
                }
            })
            .unwrap_or(name);
        let version = pairs.iter().find_map(|(k, v)| match (k, v) {
            (k, ParsedItem::Token(t)) if *k == KEY_VERSION => t.as_i64(),
            _ => None,
        });
        let obsolete = pairs.iter().any(|(k, v)| {
            *k == KEY_OBSOLETE
                && matches!(v, ParsedItem::Token(t) if matches!(t.value, Value::Bool(true)))
        });
        let manpower = pairs.iter().find_map(|(k, v)| match (k, v) {
            (k, ParsedItem::Token(t)) if *k == KEY_MANPOWER => t.as_f64(),
            _ => None,
        });
        if upgrades.is_empty() {
            upgrades = Vec::new();
        }
        designs.push(SaveDesign {
            id,
            hull,
            name,
            version,
            parent_id,
            modules,
            upgrades,
            obsolete,
            manpower,
        });
    }
    Ok(designs)
}

/// 完整存档索引。
#[derive(Debug)]
pub struct SaveIndex {
    pub fleets: Vec<Fleet>,
    pub references: Vec<FleetReference>,
    pub type61_ids: BTreeSet<i64>,
    pub navy_id: TopInt,
    pub designs: Vec<SaveDesign>,
    pub duplicate_ship_ids: bool,
    pub size: usize,
}

impl SaveIndex {
    pub fn fleet(&self, id: i64) -> Option<&Fleet> {
        self.fleets
            .iter()
            .find(|f| f.fleet_id == id && f.id_type == 61)
    }
    pub fn type61_fleets(&self) -> impl Iterator<Item = &Fleet> {
        self.fleets.iter().filter(|f| f.id_type == 61)
    }
    pub fn all_ships(&self) -> impl Iterator<Item = (&Fleet, &TaskForce, &Ship)> {
        self.fleets.iter().flat_map(|f| {
            f.task_forces
                .iter()
                .flat_map(move |tf| tf.ships.iter().map(move |s| (f, tf, s)))
        })
    }
}

/// 解析整个存档，生成索引（轻量，不复制舰船字节）。
pub fn index_save(data: &[u8]) -> Result<SaveIndex> {
    if !data.starts_with(b"HOI4bin") {
        return Err(SaveError::NotBinary);
    }
    let (fleets, references) = scan_fleet_sections(data)?;
    let type61_ids = scan_type61_ids(data)?;
    let navy_id = locate_top_level_int(data, KEY_NAVY_ID)?;
    let designs = scan_designs(data)?;
    let mut seen = std::collections::HashSet::new();
    let mut duplicate_ship_ids = false;
    for (_, _, s) in fleets.iter().flat_map(|f| {
        f.task_forces
            .iter()
            .flat_map(move |tf| tf.ships.iter().map(move |s| (f, tf, s)))
    }) {
        if !seen.insert(s.game_id) {
            duplicate_ship_ids = true;
        }
    }
    Ok(SaveIndex {
        fleets,
        references,
        type61_ids,
        navy_id,
        designs,
        duplicate_ship_ids,
        size: data.len(),
    })
}

/// 把设计 ID -> 设计的映射构建为 HashMap。
pub fn design_map(designs: &[SaveDesign]) -> std::collections::HashMap<i64, &SaveDesign> {
    designs.iter().map(|d| (d.id, d)).collect()
}

/// 舰船块的字节区间。
pub fn ship_bytes<'a>(data: &'a [u8], ship: &Ship) -> &'a [u8] {
    &data[ship.span.start..ship.span.end]
}

/// 只读 mmap 打开的存档。
pub struct MappedSave {
    mmap: memmap2::Mmap,
}

impl MappedSave {
    pub fn open(path: &std::path::Path) -> Result<Self> {
        let file = std::fs::File::open(path)?;
        // SAFETY: 存档文件在工具运行期间由我们只读使用；若外部进程同时改写文件属于未定义行为，
        // 我们会在写入前后校验 SHA-256 并在不匹配时中止。
        let mmap = unsafe { memmap2::Mmap::map(&file)? };
        Ok(Self { mmap })
    }
    pub fn as_slice(&self) -> &[u8] {
        &self.mmap
    }
}

impl std::ops::Deref for MappedSave {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.mmap
    }
}

/// 将任意字节区间拼成 `Segment` 辅助类型（供 write 模块使用）。
#[derive(Debug, Clone)]
pub enum Segment {
    Copy(Range<usize>),
    Data(Vec<u8>),
}

impl Segment {
    pub fn len(&self) -> usize {
        match self {
            Segment::Copy(r) => r.end - r.start,
            Segment::Data(d) => d.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_roundtrip_helpers() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&TOKEN_INT.to_le_bytes());
        buf.extend_from_slice(&42i32.to_le_bytes());
        let (tok, next) = read_token(&buf, 0).unwrap();
        assert_eq!(tok.as_i64(), Some(42));
        assert_eq!(next, 6);
        assert_eq!(skip_token(&buf, 0).unwrap(), 6);
    }
}
