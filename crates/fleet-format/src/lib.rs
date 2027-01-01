// SPDX-License-Identifier: AGPL-3.0-only
//! `.fleet`（UTF-8 JSON 单舰队模板）与 `.fleetp`（标准 ZIP 分享包）的导出/导入。
//! 模板按“具体舰艇设计”描述小队配比：保存设计名称 / 船体 /（可选）版本与数量，不写死设计 ID。

pub mod platform;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::{Cursor, Read, Write};
use thiserror::Error;

pub const FORMAT_VERSION: u32 = 1;
pub const FLEET_EXT: &str = "fleet";
pub const PACK_EXT: &str = "fleetp";

#[derive(Debug, Error)]
pub enum FormatError {
    #[error("JSON 错误：{0}")]
    Json(#[from] serde_json::Error),
    #[error("ZIP 错误：{0}")]
    Zip(String),
    #[error("IO 错误：{0}")]
    Io(#[from] std::io::Error),
    #[error("模板无效：{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, FormatError>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum FleetKind {
    #[default]
    Battle,
    Reserve,
}

fn default_tf_pattern() -> String {
    "{fleet}第{n}特遣队".to_string()
}

fn default_format_version() -> u32 {
    FORMAT_VERSION
}

fn default_priority() -> u32 {
    100
}
fn default_engagement() -> i32 {
    2
}

/// 一个满编小队（对应一支特遣队）的具体舰艇设计配额。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Squad {
    /// 具体舰艇设计配额（名称 + 船体 + 可选版本 + 数量）
    #[serde(default)]
    pub designs: Vec<DesignQuota>,
}

impl Squad {
    pub fn from_designs(designs: Vec<DesignQuota>) -> Self {
        Self { designs }
    }
    pub fn is_empty(&self) -> bool {
        self.designs.is_empty()
    }
    pub fn total_count(&self) -> u32 {
        self.designs.iter().map(|d| d.count).sum()
    }
}

/// 具体舰艇设计配额（模板中以可移植描述符保存，不绑定某个存档的设计 ID）。
/// 模拟时按当前存档中玩家拥有的设计匹配：名称 + 船体 +（可选）版本；
/// 开启“合并设计版本”时，同一基础名称（去掉末尾 V1/V2 等后缀）+ 船体的不同版本视为同一设计。
/// 若找不到匹配设计则保留为未满足配额（缺口）并给出警告。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DesignQuota {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub hull: String,
    /// 0 = 不限定版本（匹配同名称+船体的最高版本）
    #[serde(default)]
    pub version: i64,
    pub count: u32,
}

/// 单舰队模板（`.fleet` 文件主体）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FleetDef {
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub kind: FleetKind,
    /// 优先级，越小越先分配
    #[serde(default = "default_priority")]
    pub priority: u32,
    /// 任务（HOI4 mission 枚举：0 打击/破交、1 巡逻/侦察、8 预备役 …）
    #[serde(default)]
    pub mission: i32,
    /// 交战规则（2 低风险、0 中等 …）
    #[serde(default = "default_engagement")]
    pub engagement_rule: i32,
    /// 满编小队列表；每个小队对应一支特遣队，循环使用。
    #[serde(default)]
    pub squads: Vec<Squad>,
    /// 特遣队名称模板：`{fleet}` 舰队名，`{n}` 从 1 开始的序号
    #[serde(default = "default_tf_pattern")]
    pub tf_name_pattern: String,
    /// 预备役舰队：每支特遣队最多舰船数（默认 100，超出平均拆分）
    #[serde(default)]
    pub reserve_max_ships: Option<u32>,
}

impl FleetDef {
    pub fn battle(name: &str, priority: u32) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            name: name.to_string(),
            author: String::new(),
            version: "1.0".into(),
            description: String::new(),
            kind: FleetKind::Battle,
            priority,
            mission: 0,
            engagement_rule: 2,
            squads: vec![Squad::default()],
            tf_name_pattern: default_tf_pattern(),
            reserve_max_ships: None,
        }
    }
    pub fn reserve(name: &str, priority: u32) -> Self {
        let mut f = Self::battle(name, priority);
        f.kind = FleetKind::Reserve;
        f.mission = 8;
        f.engagement_rule = 2;
        f.squads.clear();
        f.reserve_max_ships = Some(100);
        f
    }
    pub fn is_reserve(&self) -> bool {
        matches!(self.kind, FleetKind::Reserve)
    }
    /// 校验模板内容，返回全部错误信息。
    pub fn validate(&self) -> Vec<String> {
        let mut errs = Vec::new();
        if self.format_version != FORMAT_VERSION {
            errs.push(format!(
                "不支持的模板格式版本 {}（当前支持 {}）",
                self.format_version, FORMAT_VERSION
            ));
        }
        if self.name.trim().is_empty() {
            errs.push("舰队名称不能为空".into());
        }
        if !(-1..=20).contains(&self.mission) {
            errs.push(format!("任务编号 {} 超出范围", self.mission));
        }
        if self.engagement_rule < 0 || self.engagement_rule > 3 {
            errs.push(format!("交战规则 {} 超出范围", self.engagement_rule));
        }
        if self.tf_name_pattern.trim().is_empty() {
            errs.push("特遣队名称模板不能为空".into());
        }
        if !self.is_reserve() {
            if self.squads.is_empty() {
                errs.push("战斗舰队至少需要一个满编小队".into());
            }
            for (i, sq) in self.squads.iter().enumerate() {
                if sq.designs.is_empty() {
                    errs.push(format!("第 {} 个小队没有配置任何舰艇设计", i + 1));
                }
                let mut total = 0u32;
                for d in &sq.designs {
                    if d.name.trim().is_empty() && d.hull.trim().is_empty() {
                        errs.push(format!("第 {} 个小队存在未指定名称 / 船体的设计", i + 1));
                    }
                    if d.count == 0 {
                        errs.push(format!("设计「{}」的数量必须大于 0", d.name));
                    }
                    total += d.count;
                }
                if total > 200 {
                    errs.push(format!("第 {} 个小队超过 200 艘", i + 1));
                }
            }
        }
        errs
    }
    /// 返回非阻断性提示（不阻止保存/导出）：例如战斗舰队的小队（= 特遣队）数量超过建议上限。
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.is_reserve() && self.squads.len() > MAX_RECOMMENDED_SQUADS {
            out.push(format!(
                "舰队「{}」包含 {} 个小队（= {} 支特遣队），超过建议上限 {}；请确认是否确实需要这么多特遣队",
                self.name,
                self.squads.len(),
                self.squads.len(),
                MAX_RECOMMENDED_SQUADS
            ));
        }
        out
    }
}

/// 单个战斗舰队建议最多包含的小队（= 特遣队）数量；超过时在界面提示用户。
pub const MAX_RECOMMENDED_SQUADS: usize = 10;

fn default_save_name() -> String {
    "我的舰队模板".to_string()
}

/// 全量模板（用户模板库中的一项 / 分享包内容）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FleetPack {
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    #[serde(default = "default_save_name")]
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub fleets: Vec<FleetDef>,
}

impl Default for FleetPack {
    fn default() -> Self {
        Self {
            format_version: FORMAT_VERSION,
            name: default_save_name(),
            author: String::new(),
            version: "1.0".into(),
            description: String::new(),
            fleets: Vec::new(),
        }
    }
}

impl FleetPack {
    pub fn validate(&self) -> Vec<String> {
        let mut errs = Vec::new();
        if self.format_version != FORMAT_VERSION {
            errs.push(format!(
                "不支持的分享包格式版本 {}（当前支持 {}）",
                self.format_version, FORMAT_VERSION
            ));
        }
        if self.name.trim().is_empty() {
            errs.push("模板名称不能为空".into());
        }
        if self.fleets.is_empty() {
            errs.push("模板至少需要一个舰队".into());
        }
        let mut names = HashSet::new();
        let mut has_reserve = false;
        for f in &self.fleets {
            for e in f.validate() {
                errs.push(format!("[{}] {}", f.name, e));
            }
            if !names.insert(f.name.clone()) {
                errs.push(format!("舰队名称重复：{}", f.name));
            }
            if f.is_reserve() {
                if has_reserve {
                    errs.push("模板只能包含一个预备役舰队".into());
                }
                has_reserve = true;
            }
        }
        errs
    }
}

/// 清理为安全的文件名（去掉路径分隔符与非法字符）。
pub fn sanitize_filename(name: &str, fallback: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    let d = h.finalize();
    let mut s = String::with_capacity(64);
    for b in d {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02X}");
    }
    s
}

// ---------------------------------------------------------------------------
// .fleet
// ---------------------------------------------------------------------------

pub fn export_fleet_json(def: &FleetDef) -> Result<String> {
    let errs = def.validate();
    if !errs.is_empty() {
        return Err(FormatError::Invalid(errs.join("；")));
    }
    let mut s = serde_json::to_string_pretty(def)?;
    s.push('\n');
    Ok(s)
}

pub fn export_fleet_file(def: &FleetDef, path: &std::path::Path) -> Result<()> {
    let json = export_fleet_json(def)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, json)?;
    Ok(())
}

pub fn import_fleet_json(json: &str) -> Result<FleetDef> {
    let def: FleetDef = serde_json::from_str(json.trim_start_matches('\u{feff}'))?;
    let errs = def.validate();
    if !errs.is_empty() {
        return Err(FormatError::Invalid(errs.join("；")));
    }
    Ok(def)
}

pub fn import_fleet_file(path: &std::path::Path) -> Result<FleetDef> {
    let data = std::fs::read_to_string(path)?;
    import_fleet_json(&data)
}

// ---------------------------------------------------------------------------
// .fleetp (ZIP)
// ---------------------------------------------------------------------------

const MAX_ENTRIES: usize = 256;
const MAX_ENTRY_SIZE: u64 = 512 * 1024; // 单个 .fleet 最大 512KB
const MAX_TOTAL_SIZE: u64 = 8 * 1024 * 1024; // 整包解压上限 8MB

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub format_version: u32,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    pub files: Vec<ManifestFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestFile {
    /// 包内相对路径，如 `fleets/打击舰队.fleet`
    pub path: String,
    pub name: String,
    /// 小写十六进制 SHA-256
    pub sha256: String,
}

fn zip_err(e: zip::result::ZipError) -> FormatError {
    FormatError::Zip(e.to_string())
}

/// 导出分享包（`.fleetp`，标准 ZIP）。
pub fn export_pack(pack: &FleetPack) -> Result<Vec<u8>> {
    let errs = pack.validate();
    if !errs.is_empty() {
        return Err(FormatError::Invalid(errs.join("；")));
    }
    let mut files: Vec<ManifestFile> = Vec::new();
    let mut payloads: Vec<(String, Vec<u8>)> = Vec::new();
    let mut used_names = HashSet::new();
    for (i, def) in pack.fleets.iter().enumerate() {
        let mut json = serde_json::to_string_pretty(def)?;
        json.push('\n');
        let base = sanitize_filename(&def.name, &format!("fleet_{}", i + 1));
        let mut candidate = base.clone();
        let mut k = 2;
        while !used_names.insert(candidate.clone()) {
            candidate = format!("{base}_{k}");
            k += 1;
        }
        let path = format!("fleets/{candidate}.{FLEET_EXT}");
        let bytes = json.into_bytes();
        files.push(ManifestFile {
            path: path.clone(),
            name: def.name.clone(),
            sha256: sha256_hex(&bytes).to_lowercase(),
        });
        payloads.push((path, bytes));
    }
    let manifest = Manifest {
        format_version: FORMAT_VERSION,
        name: pack.name.clone(),
        author: pack.author.clone(),
        version: pack.version.clone(),
        description: pack.description.clone(),
        files,
    };
    let manifest_bytes = {
        let mut s = serde_json::to_string_pretty(&manifest)?;
        s.push('\n');
        s.into_bytes()
    };

    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(
            zip::DateTime::from_date_and_time(2025, 1, 1, 0, 0, 0).unwrap_or_default(),
        );
    zw.start_file("manifest.json", opts).map_err(zip_err)?;
    zw.write_all(&manifest_bytes)?;
    for (path, bytes) in &payloads {
        zw.start_file(path.as_str(), opts).map_err(zip_err)?;
        zw.write_all(bytes)?;
    }
    let cursor = zw.finish().map_err(zip_err)?;
    Ok(cursor.into_inner())
}

pub fn export_pack_file(pack: &FleetPack, path: &std::path::Path) -> Result<()> {
    let bytes = export_pack(pack)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

/// 导入分享包（`.fleetp`）。防路径穿越、限制条目数与解压大小、校验清单与 SHA-256。
pub fn import_pack(bytes: &[u8]) -> Result<FleetPack> {
    if bytes.len() as u64 > MAX_TOTAL_SIZE * 4 {
        return Err(FormatError::Invalid("分享包文件过大".into()));
    }
    let mut archive =
        zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| FormatError::Zip(e.to_string()))?;
    if archive.len() > MAX_ENTRIES {
        return Err(FormatError::Invalid(format!(
            "分享包条目过多（{} > {}）",
            archive.len(),
            MAX_ENTRIES
        )));
    }
    let mut contents: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total: u64 = 0;
    let mut seen = HashSet::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(zip_err)?;
        let raw_name = file.name().to_string();
        let name = raw_name.replace('\\', "/");
        if name.starts_with('/')
            || name.contains(':')
            || name
                .split('/')
                .any(|seg| seg == ".." || seg == "." || seg.is_empty())
        {
            return Err(FormatError::Invalid(format!(
                "分享包包含非法路径：{raw_name}"
            )));
        }
        if file.is_dir() || name.ends_with('/') {
            continue;
        }
        if !seen.insert(name.clone()) {
            return Err(FormatError::Invalid(format!("分享包条目重复：{name}")));
        }
        let declared = file.size();
        if declared > MAX_ENTRY_SIZE {
            return Err(FormatError::Invalid(format!(
                "分享包条目 {name} 超过大小限制"
            )));
        }
        let mut buf = Vec::with_capacity(declared.min(MAX_ENTRY_SIZE) as usize);
        file.by_ref()
            .take(MAX_ENTRY_SIZE + 1)
            .read_to_end(&mut buf)?;
        if buf.len() as u64 > MAX_ENTRY_SIZE {
            return Err(FormatError::Invalid(format!(
                "分享包条目 {name} 解压后超过大小限制"
            )));
        }
        total += buf.len() as u64;
        if total > MAX_TOTAL_SIZE {
            return Err(FormatError::Invalid("分享包解压总大小超过限制".into()));
        }
        contents.push((name, buf));
    }

    let manifest_bytes = contents
        .iter()
        .find(|(n, _)| n == "manifest.json")
        .map(|(_, b)| b.clone())
        .ok_or_else(|| FormatError::Invalid("分享包缺少 manifest.json".into()))?;
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)?;
    if manifest.format_version != FORMAT_VERSION {
        return Err(FormatError::Invalid(format!(
            "不支持的分享包格式版本 {}（当前支持 {}）",
            manifest.format_version, FORMAT_VERSION
        )));
    }
    if manifest.files.len() > 128 {
        return Err(FormatError::Invalid("分享包模板数量过多".into()));
    }
    let mut fleets = Vec::new();
    let mut listed = HashSet::new();
    for entry in &manifest.files {
        let path = entry.path.replace('\\', "/");
        if !listed.insert(path.clone()) {
            return Err(FormatError::Invalid(format!("manifest 重复列出 {path}")));
        }
        if !path.starts_with("fleets/") || !path.ends_with(&format!(".{FLEET_EXT}")) {
            return Err(FormatError::Invalid(format!(
                "manifest 条目路径不合法：{}",
                entry.path
            )));
        }
        let data = contents
            .iter()
            .find(|(n, _)| *n == path)
            .map(|(_, b)| b)
            .ok_or_else(|| FormatError::Invalid(format!("分享包缺少文件 {path}")))?;
        let actual = sha256_hex(data).to_lowercase();
        if actual != entry.sha256.to_lowercase() {
            return Err(FormatError::Invalid(format!("文件 {path} 校验和不匹配")));
        }
        let text = std::str::from_utf8(data)
            .map_err(|_| FormatError::Invalid(format!("文件 {path} 不是 UTF-8 文本")))?;
        let def: FleetDef = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
        let errs = def.validate();
        if !errs.is_empty() {
            return Err(FormatError::Invalid(format!(
                "文件 {path} 无效：{}",
                errs.join("；")
            )));
        }
        fleets.push(def);
    }
    for (name, _) in &contents {
        if name != "manifest.json" && !listed.contains(name) {
            return Err(FormatError::Invalid(format!(
                "分享包包含清单外文件：{name}"
            )));
        }
    }
    let pack = FleetPack {
        format_version: manifest.format_version,
        name: manifest.name,
        author: manifest.author,
        version: manifest.version,
        description: manifest.description,
        fleets,
    };
    let errs = pack.validate();
    if !errs.is_empty() {
        return Err(FormatError::Invalid(errs.join("；")));
    }
    Ok(pack)
}

pub fn import_pack_file(path: &std::path::Path) -> Result<FleetPack> {
    let bytes = std::fs::read(path)?;
    import_pack(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> FleetPack {
        let mut f = FleetDef::battle("打击舰队", 10);
        f.squads = vec![Squad::from_designs(vec![
            DesignQuota {
                name: "现代航空母舰".into(),
                hull: "ship_hull_carrier_modern".into(),
                version: 0,
                count: 2,
            },
            DesignQuota {
                name: "防空巡洋舰".into(),
                hull: "ship_hull_cruiser_4".into(),
                version: 0,
                count: 4,
            },
        ])];
        FleetPack {
            name: "测试包".into(),
            fleets: vec![f, FleetDef::reserve("预备役舰队", 999)],
            ..Default::default()
        }
    }

    #[test]
    fn pack_roundtrip() {
        let pack = sample();
        let bytes = export_pack(&pack).unwrap();
        let back = import_pack(&bytes).unwrap();
        assert_eq!(pack, back);
    }

    #[test]
    fn rejects_traversal() {
        let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("../evil.fleet", opts).unwrap();
        zw.write_all(b"{}").unwrap();
        let bytes = zw.finish().unwrap().into_inner();
        assert!(import_pack(&bytes).is_err());
    }

    #[test]
    fn empty_or_zero_design_rejected() {
        let mut f = FleetDef::battle("x", 1);
        assert!(!f.validate().is_empty(), "空小队应校验失败");
        f.squads = vec![Squad::from_designs(vec![DesignQuota {
            name: "现代航空母舰".into(),
            hull: "ship_hull_carrier_modern".into(),
            version: 0,
            count: 0,
        }])];
        assert!(!f.validate().is_empty(), "数量 0 应校验失败");
        f.squads[0].designs[0].count = 1;
        assert!(f.validate().is_empty());
    }

    #[test]
    fn warns_when_fleet_has_more_than_ten_squads() {
        let mut f = FleetDef::battle("大队", 10);
        let squad = Squad::from_designs(vec![DesignQuota {
            name: "驱逐舰".into(),
            hull: "ship_hull_light_4".into(),
            version: 0,
            count: 1,
        }]);
        f.squads = vec![squad; 10];
        assert!(f.warnings().is_empty());
        f.squads.push(Squad::from_designs(vec![DesignQuota {
            name: "驱逐舰".into(),
            hull: "ship_hull_light_4".into(),
            version: 0,
            count: 1,
        }]));
        assert_eq!(f.warnings().len(), 1);
        assert!(f.warnings()[0].contains("超过建议上限"));
        assert!(f.validate().is_empty(), "超过 10 个小队仅提示，不阻止保存");
    }

    fn raw_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(data).unwrap();
        }
        zw.finish().unwrap().into_inner()
    }

    #[test]
    fn rejects_checksum_mismatch_and_extra_files() {
        let mut fleet = FleetDef::battle("测试", 10);
        fleet.squads = vec![Squad::from_designs(vec![DesignQuota {
            name: "现代航空母舰".into(),
            hull: "ship_hull_carrier_modern".into(),
            version: 0,
            count: 1,
        }])];
        let fleet_json = serde_json::to_vec(&fleet).unwrap();
        let manifest = serde_json::json!({
            "format_version": 1,
            "name": "坏包",
            "files": [{
                "path": "fleets/测试.fleet",
                "name": "测试",
                "sha256": "0000000000000000000000000000000000000000000000000000000000000000"
            }]
        });
        let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
        let bytes = raw_zip(&[
            ("manifest.json", manifest_bytes.as_slice()),
            ("fleets/测试.fleet", fleet_json.as_slice()),
        ]);
        let err = import_pack(&bytes).unwrap_err().to_string();
        assert!(err.contains("校验和"), "{err}");

        let good_sha = sha256_hex(&fleet_json).to_lowercase();
        let manifest2 = serde_json::json!({
            "format_version": 1,
            "name": "夹带包",
            "files": [{
                "path": "fleets/测试.fleet",
                "name": "测试",
                "sha256": good_sha
            }]
        });
        let manifest2_bytes = serde_json::to_vec(&manifest2).unwrap();
        let bytes2 = raw_zip(&[
            ("manifest.json", manifest2_bytes.as_slice()),
            ("fleets/测试.fleet", fleet_json.as_slice()),
            ("evil.txt", b"extra"),
        ]);
        let err2 = import_pack(&bytes2).unwrap_err().to_string();
        assert!(err2.contains("清单外"), "{err2}");
    }

    #[test]
    fn rejects_missing_manifest_and_bad_version() {
        let bytes = raw_zip(&[("fleets/a.fleet", b"{}")]);
        assert!(import_pack(&bytes).is_err());

        let manifest = serde_json::json!({
            "format_version": 99,
            "name": "未来版本",
            "files": []
        });
        let mb = serde_json::to_vec(&manifest).unwrap();
        let bytes = raw_zip(&[("manifest.json", mb.as_slice())]);
        assert!(import_pack(&bytes).is_err());

        let mut f = FleetDef::battle("版本测试", 1);
        f.squads = vec![Squad::from_designs(vec![DesignQuota {
            name: "现代航空母舰".into(),
            hull: "ship_hull_carrier_modern".into(),
            version: 0,
            count: 1,
        }])];
        f.format_version = 2;
        assert!(!f.validate().is_empty());
        assert!(export_pack(&FleetPack {
            name: "x".into(),
            fleets: vec![f],
            ..Default::default()
        })
        .is_err());
    }

    #[test]
    fn design_quota_serialization_ignores_legacy_role_field() {
        let json = r#"{
            "format_version": 1,
            "name": "测试",
            "kind": "battle",
            "squads": [{
                "designs": [
                    {"role": "cruiser_aa", "name": "防空巡洋舰", "hull": "ship_hull_cruiser_4", "version": 0, "count": 4}
                ]
            }]
        }"#;
        let def: FleetDef = serde_json::from_str(json).unwrap();
        assert!(def.validate().is_empty(), "{:?}", def.validate());
        assert_eq!(def.squads[0].designs[0].count, 4);
        assert_eq!(def.squads[0].designs[0].name, "防空巡洋舰");
        let out = serde_json::to_string(&def).unwrap();
        assert!(!out.contains("role"));
        assert!(out.contains("\"designs\""));
        let backs = serde_json::to_string(&FleetDef::reserve("预备役", 1000)).unwrap();
        assert!(!backs.contains("designs"));
    }

    #[test]
    fn single_fleet_roundtrip_and_sanitize() {
        let mut f = FleetDef::battle("单舰队/测试", 10);
        f.squads = vec![Squad::from_designs(vec![
            DesignQuota {
                name: "现代航空母舰".into(),
                hull: "ship_hull_carrier_modern".into(),
                version: 0,
                count: 2,
            },
            DesignQuota {
                name: "反潜驱逐舰".into(),
                hull: "ship_hull_light_4".into(),
                version: 11,
                count: 8,
            },
        ])];
        let json = export_fleet_json(&f).unwrap();
        assert!(json.contains("\"designs\""));
        assert!(json.contains("\"name\": \"反潜驱逐舰\""));
        let back = import_fleet_json(&json).unwrap();
        assert_eq!(back, f);
        assert_eq!(sanitize_filename("a/b:c*?\"<>|", "x"), "a_b_c______");
        assert_eq!(sanitize_filename("  ..  ", "fallback"), "fallback");
    }
}
