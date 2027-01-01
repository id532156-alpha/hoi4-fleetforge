// SPDX-License-Identifier: AGPL-3.0-only
//! HOI4 游戏数据（船体/模块数值）读取与缓存、舰船设计数值计算与基础平台分类。
//!
//! 数值规则（与游戏船体设计器一致的精简实现）：
//!   final[stat] = (hull_base + Σ add_stats + mean(add_average_stats)) × (1 + Σ multiply_stats)
//! 只读取白名单文件：`common/units/equipment/ship_hull_*.txt`、`modules/*.txt`；
//! 按 dlc_load.json 的启用顺序叠加 mod，并尊重 `replace_path`。

pub mod parser;

use fleet_format::platform::Platform;
use hoi4_save::SaveDesign;
use parser::{block_get, block_get_f64, block_get_str, parse_script, CVal};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

// ---------------------------------------------------------------------------
// 数据模型
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StatEffects {
    pub add: BTreeMap<String, f64>,
    pub mult: BTreeMap<String, f64>,
    pub avg: BTreeMap<String, f64>,
}

impl StatEffects {
    fn from_block(block: &[(String, CVal)]) -> Self {
        let mut fx = StatEffects::default();
        for (key, target) in [
            ("add_stats", &mut fx.add),
            ("multiply_stats", &mut fx.mult),
            ("add_average_stats", &mut fx.avg),
        ] {
            if let Some(CVal::Block(items)) = block_get(block, key) {
                for (k, v) in items {
                    if let Some(n) = v.as_f64() {
                        *target.entry(k.clone()).or_insert(0.0) += n;
                    }
                }
            }
        }
        fx
    }
    fn is_empty(&self) -> bool {
        self.add.is_empty() && self.mult.is_empty() && self.avg.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleDef {
    pub name: String,
    pub category: Option<String>,
    pub effects: StatEffects,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HullDef {
    pub name: String,
    pub archetype: Option<String>,
    pub parent: Option<String>,
    pub year: Option<f64>,
    pub stats: BTreeMap<String, f64>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GameData {
    pub hulls: HashMap<String, HullDef>,
    pub modules: HashMap<String, ModuleDef>,
    /// 已加载的文件清单（用于缓存签名与界面展示）
    pub files: Vec<String>,
    pub source_key: String,
    pub warnings: Vec<String>,
    pub game_root: String,
    pub enabled_mods: Vec<String>,
    pub mod_roots: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct LoadOptions {
    pub game_root: PathBuf,
    pub user_dir: PathBuf,
}

/// 读取 dlc_load.json 中启用的 mod 列表。
pub fn read_enabled_mods(user_dir: &Path) -> Vec<String> {
    let path = user_dir.join("dlc_load.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
    else {
        return Vec::new();
    };
    v.get("enabled_mods")
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Debug, Clone)]
struct ModInfo {
    entry: String,
    root: PathBuf,
    replace_paths: Vec<String>,
}

fn resolve_mods(opts: &LoadOptions, enabled: &[String]) -> (Vec<ModInfo>, Vec<String>) {
    let mut mods = Vec::new();
    let mut warnings = Vec::new();
    for entry in enabled {
        let mod_file = if Path::new(entry).is_absolute() {
            PathBuf::from(entry)
        } else {
            opts.user_dir.join(entry)
        };
        let Ok(text) = std::fs::read_to_string(&mod_file) else {
            warnings.push(format!("找不到 mod 描述文件：{}", mod_file.display()));
            continue;
        };
        let tree = parse_script(&text);
        let mut root: Option<PathBuf> = None;
        let mut replaces = Vec::new();
        for (k, v) in &tree {
            if k == "path" {
                if let Some(p) = v.as_scalar() {
                    let raw = p.trim();
                    let p = PathBuf::from(raw);
                    if p.is_absolute() {
                        root = Some(p);
                    } else {
                        let candidate = opts.user_dir.join(&p);
                        if candidate.exists() {
                            root = Some(candidate);
                        } else {
                            let candidate2 = opts.game_root.join(&p);
                            if candidate2.exists() {
                                root = Some(candidate2);
                            } else {
                                root = Some(candidate);
                            }
                        }
                    }
                }
            } else if k == "replace_path" {
                if let Some(p) = v.as_scalar() {
                    let norm = p.trim().replace('\\', "/").to_lowercase();
                    replaces.push(norm.trim_end_matches('/').to_string());
                }
            }
        }
        match root {
            Some(root) if root.exists() => mods.push(ModInfo {
                entry: entry.clone(),
                root,
                replace_paths: replaces,
            }),
            Some(root) => warnings.push(format!("mod 目录不存在：{}（{}）", root.display(), entry)),
            None => warnings.push(format!("mod 描述文件缺少 path：{entry}")),
        }
    }
    (mods, warnings)
}

#[derive(Debug, Clone)]
struct FileEntry {
    path: PathBuf,
    /// 相对来源根目录的路径（小写、正斜杠）
    rel: String,
    label: String,
}

fn list_dir_files(root: &Path, rel_dir: &str, filter: &dyn Fn(&str) -> bool) -> Vec<FileEntry> {
    let dir = root.join(rel_dir);
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return out;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !path.is_file() || !filter(name) {
            continue;
        }
        let rel = format!("{}/{}", rel_dir.to_lowercase(), name.to_lowercase());
        let label = format!(
            "{} [{}]",
            name,
            root.file_name().and_then(|n| n.to_str()).unwrap_or("?")
        );
        out.push(FileEntry { path, rel, label });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn collect_source_files(root: &Path) -> Vec<FileEntry> {
    let mut files = Vec::new();
    // 白名单：`ship_hull_*.txt` 与 mod 用来补全兼容船体的 `zz_*.txt`（如终极科技树）。
    let hulls = list_dir_files(root, "common/units/equipment", &|name| {
        name.ends_with(".txt") && (name.starts_with("ship_hull_") || name.starts_with("zz_"))
    });
    let modules = list_dir_files(root, "common/units/equipment/modules", &|name| {
        name.ends_with(".txt")
    });
    files.extend(hulls);
    files.extend(modules);
    files
}

/// 顶层包裹块（`equipments = { ... }`、`equipment_modules = { ... }`）的键名。
fn is_wrapper_key(key: &str) -> bool {
    matches!(
        key,
        "equipments" | "equipment_modules" | "ship_modules" | "modules"
    )
}

/// 展开顶层包裹块，得到实际的条目列表。
fn flatten_entries(tree: Vec<(String, CVal)>) -> Vec<(String, CVal)> {
    let mut out = Vec::new();
    for (key, val) in tree {
        if is_wrapper_key(&key) {
            if let CVal::Block(children) = val {
                for (k, v) in children {
                    if is_wrapper_key(&k) {
                        out.extend(flatten_entries(vec![(k, v)]));
                    } else {
                        out.push((k, v));
                    }
                }
            }
        } else {
            out.push((key, val));
        }
    }
    out
}

fn looks_like_hull(key: &str, block: &[(String, CVal)]) -> bool {
    key.starts_with("ship_hull_")
        || block_get(block, "module_slots").is_some()
        || block_get_str(block, "archetype")
            .map(|a| a.starts_with("ship_hull"))
            .unwrap_or(false)
}

fn is_hull_file(rel: &str) -> bool {
    !rel.contains("/modules/")
        && (rel.contains("/equipment/ship_hull_") || rel.contains("/equipment/zz_"))
}

fn is_replaced(rel: &str, prefixes: &[String]) -> bool {
    prefixes
        .iter()
        .any(|p| rel == p || rel.starts_with(&format!("{p}/")))
}

fn compute_source_key(game_root: &Path, mods: &[ModInfo], files: &[FileEntry]) -> String {
    let mut h = Sha256::new();
    h.update(game_root.to_string_lossy().as_bytes());
    for m in mods {
        h.update(b"|mod:");
        h.update(m.entry.as_bytes());
        h.update(m.root.to_string_lossy().as_bytes());
        for r in &m.replace_paths {
            h.update(b"|rp:");
            h.update(r.as_bytes());
        }
    }
    for f in files {
        h.update(b"|file:");
        h.update(f.rel.as_bytes());
        h.update(f.path.to_string_lossy().as_bytes());
        if let Ok(md) = std::fs::metadata(&f.path) {
            h.update(md.len().to_le_bytes());
            let mtime = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            h.update(mtime.to_le_bytes());
        }
    }
    let d = h.finalize();
    let mut s = String::new();
    for b in d {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

const MAX_FILE_BYTES: u64 = 24 * 1024 * 1024;

/// 加载游戏数值数据。若提供 `cache_path` 且签名一致则直接使用磁盘缓存。
pub fn load_game_data(opts: &LoadOptions, cache_path: Option<&Path>) -> GameData {
    let enabled = read_enabled_mods(&opts.user_dir);
    let (mods, mut warnings) = resolve_mods(opts, &enabled);

    let mut files = collect_source_files(&opts.game_root);
    for m in &mods {
        // replace_path：移除早期来源中位于被替换目录下的全部文件
        files.retain(|f| !is_replaced(&f.rel, &m.replace_paths));
        files.extend(collect_source_files(&m.root));
    }
    let source_key = compute_source_key(&opts.game_root, &mods, &files);

    if let Some(cp) = cache_path {
        if let Ok(text) = std::fs::read_to_string(cp) {
            if let Ok(cached) = serde_json::from_str::<GameData>(&text) {
                if cached.source_key == source_key && !source_key.is_empty() {
                    return cached;
                }
            }
        }
    }

    let mut data = GameData {
        game_root: opts.game_root.to_string_lossy().into_owned(),
        enabled_mods: enabled,
        mod_roots: mods
            .iter()
            .map(|m| m.root.to_string_lossy().into_owned())
            .collect(),
        source_key,
        ..Default::default()
    };
    data.warnings.append(&mut warnings);
    if !opts.game_root.join("common/units/equipment").exists() {
        data.warnings.push(format!(
            "未找到游戏数据目录：{}（可在“存档”页设置游戏根目录）",
            opts.game_root.display()
        ));
    }

    for f in &files {
        let md = match std::fs::metadata(&f.path) {
            Ok(md) => md,
            Err(e) => {
                data.warnings
                    .push(format!("无法读取 {}：{e}", f.path.display()));
                continue;
            }
        };
        if md.len() > MAX_FILE_BYTES {
            data.warnings
                .push(format!("跳过过大的文件：{}", f.path.display()));
            continue;
        }
        let text = match std::fs::read(&f.path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) => {
                data.warnings
                    .push(format!("无法读取 {}：{e}", f.path.display()));
                continue;
            }
        };
        let module_file = f.rel.contains("/modules/");
        let hull_file = is_hull_file(&f.rel);
        if !module_file && !hull_file {
            data.files.push(f.label.clone());
            continue;
        }
        let tree = flatten_entries(parse_script(&text));
        for (key, val) in tree {
            let CVal::Block(block) = val else {
                continue;
            };
            if hull_file && looks_like_hull(&key, &block) {
                let mut stats = BTreeMap::new();
                for (k, v) in &block {
                    if matches!(k.as_str(), "year" | "priority" | "visual_level") {
                        continue;
                    }
                    if let Some(n) = v.as_f64() {
                        stats.insert(k.clone(), n);
                    }
                }
                data.hulls.insert(
                    key.clone(),
                    HullDef {
                        name: key.clone(),
                        archetype: block_get_str(&block, "archetype").map(str::to_string),
                        parent: block_get_str(&block, "parent").map(str::to_string),
                        year: block_get_f64(&block, "year"),
                        stats,
                        source: f.label.clone(),
                    },
                );
            } else if module_file {
                let fx = StatEffects::from_block(&block);
                if fx.is_empty() {
                    continue;
                }
                data.modules.insert(
                    key.clone(),
                    ModuleDef {
                        name: key.clone(),
                        category: block_get_str(&block, "category").map(str::to_string),
                        effects: fx,
                        source: f.label.clone(),
                    },
                );
            }
        }
        data.files.push(f.label.clone());
    }

    if let Some(cp) = cache_path {
        if let Some(parent) = cp.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(&data) {
            let tmp = cp.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, cp);
            }
        }
    }
    data
}

// ---------------------------------------------------------------------------
// 数值计算
// ---------------------------------------------------------------------------

/// 单个设计的最终舰船数值。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ShipStats {
    pub values: BTreeMap<String, f64>,
    pub missing_modules: Vec<String>,
    pub missing_hull: bool,
}

impl ShipStats {
    pub fn get(&self, key: &str) -> f64 {
        self.values.get(key).copied().unwrap_or(0.0)
    }
    pub fn anti_air_attack(&self) -> f64 {
        self.get("anti_air_attack")
    }
    pub fn lg_attack(&self) -> f64 {
        self.get("lg_attack")
    }
    pub fn hg_attack(&self) -> f64 {
        self.get("hg_attack")
    }
    pub fn torpedo_attack(&self) -> f64 {
        self.get("torpedo_attack")
    }
    pub fn sub_attack(&self) -> f64 {
        self.get("sub_attack")
    }
    pub fn surface_detection(&self) -> f64 {
        self.get("surface_detection")
    }
    pub fn sub_detection(&self) -> f64 {
        self.get("sub_detection")
    }
    pub fn max_strength(&self) -> f64 {
        self.get("max_strength")
    }
    pub fn armor_value(&self) -> f64 {
        self.get("armor_value")
    }
    pub fn naval_speed(&self) -> f64 {
        self.get("naval_speed")
    }
    pub fn reliability(&self) -> f64 {
        self.get("reliability")
    }
    pub fn build_cost_ic(&self) -> f64 {
        self.get("build_cost_ic")
    }
    pub fn naval_range(&self) -> f64 {
        self.get("naval_range")
    }
    pub fn carrier_size(&self) -> f64 {
        self.get("carrier_size")
    }
    pub fn manpower(&self) -> f64 {
        self.get("manpower")
    }
}

pub const DISPLAY_STATS: &[(&str, &str)] = &[
    ("anti_air_attack", "防空"),
    ("lg_attack", "轻炮"),
    ("hg_attack", "重炮"),
    ("torpedo_attack", "鱼雷"),
    ("sub_attack", "反潜"),
    ("surface_detection", "水面探测"),
    ("sub_detection", "对潜探测"),
    ("armor_value", "装甲"),
    ("max_strength", "最大耐久"),
    ("naval_speed", "航速"),
    ("reliability", "可靠性"),
    ("build_cost_ic", "造价 IC"),
    ("naval_range", "航程"),
    ("carrier_size", "舰载机容量"),
];

/// 船体的有效基础数值：原型（archetype）提供默认值，随后按 `parent` 链从根到自身逐层覆盖。
/// （HOI4 的驱逐舰等舰体不在每个型号上重复写 `naval_speed`，该值来自原型块。）
pub fn effective_hull_stats(data: &GameData, hull_name: &str) -> Option<BTreeMap<String, f64>> {
    let hull = data.hulls.get(hull_name)?;
    let mut chain: Vec<&HullDef> = Vec::new();
    let mut cur = hull;
    let mut guard = 0;
    loop {
        chain.push(cur);
        guard += 1;
        if guard > 64 {
            break;
        }
        match cur.parent.as_deref().and_then(|p| data.hulls.get(p)) {
            Some(p) => cur = p,
            None => break,
        }
    }
    chain.reverse();
    let mut base = BTreeMap::new();
    if let Some(arch) = hull.archetype.as_deref().and_then(|a| data.hulls.get(a)) {
        if arch.name != hull.name {
            base.extend(arch.stats.iter().map(|(k, v)| (k.clone(), *v)));
        }
    }
    for h in chain {
        for (k, v) in &h.stats {
            base.insert(k.clone(), *v);
        }
    }
    Some(base)
}

/// 计算一个存档设计的最终数值。
pub fn compute_stats(data: &GameData, design: &SaveDesign) -> ShipStats {
    let mut stats = ShipStats::default();
    let mut base: BTreeMap<String, f64> = BTreeMap::new();
    match effective_hull_stats(data, &design.hull) {
        Some(b) => base = b,
        None => stats.missing_hull = true,
    }
    let mut add: BTreeMap<String, f64> = BTreeMap::new();
    let mut mult: BTreeMap<String, f64> = BTreeMap::new();
    let mut avg_sum: BTreeMap<String, f64> = BTreeMap::new();
    let mut avg_count: BTreeMap<String, f64> = BTreeMap::new();
    for module_name in &design.modules {
        match data.modules.get(module_name) {
            Some(m) => {
                for (k, v) in &m.effects.add {
                    *add.entry(k.clone()).or_insert(0.0) += v;
                }
                for (k, v) in &m.effects.mult {
                    *mult.entry(k.clone()).or_insert(0.0) += v;
                }
                let mut seen_here: BTreeSet<&str> = BTreeSet::new();
                for (k, v) in &m.effects.avg {
                    *avg_sum.entry(k.clone()).or_insert(0.0) += v;
                    if seen_here.insert(k.as_str()) {
                        *avg_count.entry(k.clone()).or_insert(0.0) += 1.0;
                    }
                }
            }
            None => stats.missing_modules.push(module_name.clone()),
        }
    }
    let mut keys: BTreeSet<String> = BTreeSet::new();
    keys.extend(base.keys().cloned());
    keys.extend(add.keys().cloned());
    keys.extend(mult.keys().cloned());
    keys.extend(avg_sum.keys().cloned());
    for key in keys {
        let b = base.get(&key).copied().unwrap_or(0.0);
        let a = add.get(&key).copied().unwrap_or(0.0);
        let avg = match (avg_sum.get(&key), avg_count.get(&key)) {
            (Some(s), Some(c)) if *c > 0.0 => s / c,
            _ => 0.0,
        };
        let m = mult.get(&key).copied().unwrap_or(0.0);
        let v = (b + a + avg) * (1.0 + m);
        stats.values.insert(key, v);
    }
    // 未在基础数据中但模板 manpower 字段可能覆盖
    if let Some(mp) = design.manpower {
        stats.values.entry("manpower".to_string()).or_insert(mp);
    }
    stats
}

/// 是否为核动力模块（反应堆/核推进；不含 `ship_torpedo_sub_nuclear` 这类核鱼雷）。
pub fn is_nuclear_module(name: &str) -> bool {
    let m = name.to_lowercase();
    m.contains("nuclear_engine")
        || m.contains("nuclear_propulsion")
        || m.contains("nuclear_reactor")
}

/// 从船体名与模块推断平台。无法判断返回 None。
pub fn infer_platform(hull: &str, modules: &[String]) -> Option<Platform> {
    let h = hull.to_lowercase();
    if h.contains("submarine") {
        let nuclear = h.contains("nuclear") || modules.iter().any(|m| is_nuclear_module(m));
        return Some(if nuclear {
            Platform::NuclearSubmarine
        } else {
            Platform::Submarine
        });
    }
    if h.contains("carrier") {
        return Some(Platform::Carrier);
    }
    if h.contains("battleship") || h.contains("battle_cruiser") || h.contains("_heavy") {
        return Some(Platform::Battleship);
    }
    if h.contains("cruiser") {
        return Some(Platform::Cruiser);
    }
    if h.contains("destroyer") || h.contains("_light") || h.contains("_escort") {
        return Some(Platform::Destroyer);
    }
    None
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesignEvaluation {
    pub design_id: i64,
    /// 基础舰种平台（仅用于分类展示与预备役水面/潜艇分组，不参与配队逻辑）
    pub platform: Option<Platform>,
    pub stats: ShipStats,
    pub year: f64,
    pub version: i64,
    pub warnings: Vec<String>,
    /// 是否成功解析了船体与全部模块的数值
    pub resolved: bool,
}

/// 评估设计：计算数值与基础平台分类（本工具不使用“角色”概念）。
pub fn evaluate_designs(designs: &[SaveDesign], data: &GameData) -> Vec<DesignEvaluation> {
    let mut out = Vec::with_capacity(designs.len());
    for d in designs {
        let stats = compute_stats(data, d);
        let platform = infer_platform(&d.hull, &d.modules);
        let mut warnings = Vec::new();
        if stats.missing_hull {
            warnings.push(format!("未知船体 {}", d.hull));
        }
        if !stats.missing_modules.is_empty() {
            warnings.push(format!("未知模块：{}", stats.missing_modules.join("、")));
        }
        let resolved = !stats.missing_hull && stats.missing_modules.is_empty();
        let year = data.hulls.get(&d.hull).and_then(|h| h.year).unwrap_or(0.0);
        out.push(DesignEvaluation {
            design_id: d.id,
            platform,
            stats,
            year,
            version: d.version.unwrap_or(0),
            warnings,
            resolved,
        });
    }
    out
}
