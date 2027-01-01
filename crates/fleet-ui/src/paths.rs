// SPDX-License-Identifier: AGPL-3.0-only
//! 便携目录解析、配置、手动覆盖与模板库读写。

use fleet_format::{import_pack_file, FleetPack};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[allow(dead_code)]
pub struct AppPaths {
    pub base: PathBuf,
    pub resources: PathBuf,
    pub fonts: PathBuf,
    pub themes: PathBuf,
    pub userdata: PathBuf,
    pub templates: PathBuf,
    pub config_file: PathBuf,
    pub cache_file: PathBuf,
    pub log_file: PathBuf,
    pub portable_userdata: bool,
    pub font_file: PathBuf,
    pub theme_file: PathBuf,
}

fn path_has_resources(dir: &Path) -> bool {
    dir.join("resources/fonts/SourceHanSansCN-Normal.ttf")
        .exists()
        || dir.join("resources/themes/fleetforge.json").exists()
        || dir.join("resources").is_dir()
}

fn dir_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".write_test");
    let ok = std::fs::write(&probe, b"ok").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

impl AppPaths {
    pub fn discover() -> Self {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            let mut cur = exe.parent().map(|p| p.to_path_buf());
            for _ in 0..7 {
                let Some(d) = cur else { break };
                candidates.push(d.clone());
                cur = d.parent().map(|p| p.to_path_buf());
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd);
        }
        let base = candidates
            .iter()
            .find(|d| path_has_resources(d))
            .cloned()
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|e| e.parent().map(|p| p.to_path_buf()))
            })
            .unwrap_or_else(|| PathBuf::from("."));

        let resources = base.join("resources");
        let preferred_userdata = base.join("userdata");
        let (userdata, portable_userdata) = if dir_writable(&preferred_userdata) {
            (preferred_userdata, true)
        } else {
            let fallback = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
                .unwrap_or_else(|| PathBuf::from("."))
                .join("HOI4 FleetForge");
            let _ = std::fs::create_dir_all(&fallback);
            (fallback, false)
        };
        let templates = userdata.join("templates");
        let _ = std::fs::create_dir_all(&templates);
        let _ = std::fs::create_dir_all(userdata.join("logs"));

        Self {
            font_file: resources.join("fonts/SourceHanSansCN-Normal.ttf"),
            theme_file: resources.join("themes/fleetforge.json"),
            config_file: userdata.join("config.json"),
            cache_file: userdata.join("game_data_cache.json"),
            log_file: userdata.join("logs/fleetforge.log"),
            resources,
            themes: base.join("resources/themes"),
            fonts: base.join("resources/fonts"),
            userdata: userdata.clone(),
            templates,
            base,
            portable_userdata,
        }
    }
}

fn default_game_root() -> String {
    if let Ok(v) = std::env::var("HOI4_GAME_ROOT") {
        if !v.trim().is_empty() {
            return v;
        }
    }
    let candidates = [
        r"D:\Games\Hearts of Iron IV (2016)\Hearts of Iron IV",
        r"C:\Program Files (x86)\Steam\steamapps\common\Hearts of Iron IV",
        r"D:\Program Files\Steam\steamapps\common\Hearts of Iron IV",
    ];
    for c in candidates {
        if Path::new(c).join("common/units/equipment").exists() {
            return c.to_string();
        }
    }
    candidates[0].to_string()
}

fn default_user_dir() -> String {
    if let Ok(v) = std::env::var("HOI4_USER_DIR") {
        if !v.trim().is_empty() {
            return v;
        }
    }
    let base = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    if base.is_empty() {
        ".".into()
    } else {
        Path::new(&base)
            .join("Documents/Paradox Interactive/Hearts of Iron IV")
            .to_string_lossy()
            .into_owned()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_game_root")]
    pub game_root: String,
    #[serde(default = "default_user_dir")]
    pub user_dir: String,
    #[serde(default = "default_player")]
    pub player_tag: String,
    #[serde(default)]
    pub dark_mode: bool,
    #[serde(default)]
    pub last_save: String,
    #[serde(default)]
    pub author: String,
    /// 将库存中同一设计的不同版本视为同一设计（名称去掉 V1/V2 等后缀后相同且船体相同）
    #[serde(default)]
    pub merge_design_versions: bool,
    /// 动态取色：从图片 / 桌面壁纸提取主色生成 MD3 配色
    #[serde(default)]
    pub dynamic_color: bool,
    /// 动态取色种子色（#RRGGBB）
    #[serde(default)]
    pub dynamic_seed: Option<String>,
    /// 动态取色来源（图片路径或“桌面壁纸”）
    #[serde(default)]
    pub dynamic_source: Option<String>,
}

fn default_player() -> String {
    "GER".into()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            game_root: default_game_root(),
            user_dir: default_user_dir(),
            player_tag: default_player(),
            dark_mode: true,
            last_save: String::new(),
            author: String::new(),
            merge_design_versions: false,
            dynamic_color: false,
            dynamic_seed: None,
            dynamic_source: None,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Config>(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, path: &Path) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, s);
        }
    }
}

#[derive(Debug, Clone)]
pub struct TemplateEntry {
    pub path: PathBuf,
    pub name: String,
    pub pack: Option<FleetPack>,
    pub error: Option<String>,
}

/// 扫描“我的模板库”（`userdata/templates/*.fleetp`），不包含任何预设模板。
pub fn load_templates(paths: &AppPaths) -> Vec<TemplateEntry> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(&paths.templates) else {
        return out;
    };
    let mut files: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("fleetp"))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    for path in files {
        match import_pack_file(&path) {
            Ok(pack) => out.push(TemplateEntry {
                path,
                name: pack.name.clone(),
                pack: Some(pack),
                error: None,
            }),
            Err(e) => {
                let name = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "未命名".into());
                out.push(TemplateEntry {
                    path,
                    name,
                    pack: None,
                    error: Some(e.to_string()),
                });
            }
        }
    }
    out
}
