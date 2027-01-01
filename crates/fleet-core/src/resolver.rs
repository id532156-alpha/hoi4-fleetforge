// SPDX-License-Identifier: AGPL-3.0-only
//! 设计描述符解析：把模板中的 `DesignQuota`（名称 / 船体 / 版本）解析为当前玩家拥有的设计 ID。

use crate::model::DesignInfo;
use fleet_format::DesignQuota;
use std::collections::HashMap;

/// 归一化设计基础名称：去掉末尾的版本后缀（如 “V1”“V2”“ v12”“_V3”“-V2”）。
/// 例：“基础型巡洋舰V1” 与 “基础型巡洋舰V2” 的基础名称均为 “基础型巡洋舰”。
pub fn base_design_name(name: &str) -> String {
    let trimmed = name.trim();
    for (idx, ch) in trimmed.char_indices().rev() {
        if ch.is_ascii_digit() {
            continue;
        }
        if ch == 'v' || ch == 'V' {
            let suffix = &trimmed[idx + ch.len_utf8()..];
            if !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()) {
                let prefix = trimmed[..idx].trim_end_matches([' ', '_', '-', '·', '\t']);
                if !prefix.is_empty() {
                    return prefix.to_string();
                }
            }
        }
        break;
    }
    trimmed.to_string()
}

/// 设计的版本归并键：基础名称（忽略大小写）+ 船体。
pub fn design_group_key(name: &str, hull: &str) -> String {
    format!(
        "{}|{}",
        base_design_name(name).to_lowercase(),
        hull.trim().to_lowercase()
    )
}

fn same_design_group(a: &DesignInfo, b_name: &str, b_hull: &str) -> bool {
    design_group_key(&a.name, &a.hull) == design_group_key(b_name, b_hull)
}

/// 解析结果：代表设计（用于展示名称/详情）、参与分配的全部设计 ID（版本归并时可能多个）。
#[derive(Debug, Clone)]
pub struct ResolvedDesignQuota {
    pub representative: i64,
    pub design_ids: Vec<i64>,
    pub merged: bool,
}

/// 在玩家拥有的设计集合中解析模板的设计描述符。
/// `merge_versions = true` 时，同一基础名称 + 船体的不同版本视为同一设计。
pub fn resolve_design_quota_mode(
    q: &DesignQuota,
    info: &HashMap<i64, DesignInfo>,
    merge_versions: bool,
) -> Option<ResolvedDesignQuota> {
    let version_of = |id: i64| info.get(&id).map(|d| d.version).unwrap_or(0);
    let sort_best = |c: &mut Vec<i64>| {
        c.sort_by(|a, b| version_of(*b).cmp(&version_of(*a)).then_with(|| a.cmp(b)));
    };

    if merge_versions {
        let group_of = |rep: i64| -> Vec<i64> {
            let Some(rinfo) = info.get(&rep) else {
                return vec![rep];
            };
            let mut ids: Vec<i64> = info
                .iter()
                .filter(|(_, d)| same_design_group(d, &rinfo.name, &rinfo.hull))
                .map(|(id, _)| *id)
                .collect();
            if ids.is_empty() {
                ids.push(rep);
            }
            ids.sort_unstable();
            ids
        };
        // 1) 基础名称 + 船体（忽略版本，同组所有版本参与分配）
        if !q.name.trim().is_empty() && !q.hull.trim().is_empty() {
            let mut cands: Vec<i64> = info
                .iter()
                .filter(|(_, d)| {
                    base_design_name(&d.name).eq_ignore_ascii_case(&base_design_name(&q.name))
                        && d.hull.eq_ignore_ascii_case(q.hull.trim())
                })
                .map(|(id, _)| *id)
                .collect();
            if !cands.is_empty() {
                sort_best(&mut cands);
                let rep = cands[0];
                let ids = group_of(rep);
                return Some(ResolvedDesignQuota {
                    representative: rep,
                    merged: ids.len() > 1,
                    design_ids: ids,
                });
            }
        }
        // 2) 船体，3) 基础名称
        for by_hull in [true, false] {
            let key = if by_hull { &q.hull } else { &q.name };
            if key.trim().is_empty() {
                continue;
            }
            let mut cands: Vec<i64> = info
                .iter()
                .filter(|(_, d)| {
                    if by_hull {
                        d.hull.eq_ignore_ascii_case(key.trim())
                    } else {
                        base_design_name(&d.name).eq_ignore_ascii_case(&base_design_name(key))
                    }
                })
                .map(|(id, _)| *id)
                .collect();
            if !cands.is_empty() {
                sort_best(&mut cands);
                let rep = cands[0];
                let ids = group_of(rep);
                return Some(ResolvedDesignQuota {
                    representative: rep,
                    merged: ids.len() > 1,
                    design_ids: ids,
                });
            }
        }
        return None;
    }

    // ---- 不合并版本：匹配单个具体设计 ----
    if !q.name.trim().is_empty() && !q.hull.trim().is_empty() {
        let base: Vec<i64> = info
            .iter()
            .filter(|(_, d)| d.name == q.name && d.hull == q.hull)
            .map(|(id, _)| *id)
            .collect();
        if !base.is_empty() {
            let exact: Vec<i64> = if q.version > 0 {
                base.iter()
                    .copied()
                    .filter(|id| {
                        info.get(id)
                            .map(|d| d.version == q.version)
                            .unwrap_or(false)
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let mut pool = if exact.is_empty() { base } else { exact };
            sort_best(&mut pool);
            return Some(ResolvedDesignQuota {
                representative: pool[0],
                design_ids: vec![pool[0]],
                merged: false,
            });
        }
    }
    for by_hull in [true, false] {
        let key = if by_hull { &q.hull } else { &q.name };
        if key.is_empty() {
            continue;
        }
        let mut cands: Vec<i64> = info
            .iter()
            .filter(|(_, d)| {
                if by_hull {
                    d.hull == *key
                } else {
                    d.name == *key
                }
            })
            .map(|(id, _)| *id)
            .collect();
        if !cands.is_empty() {
            sort_best(&mut cands);
            return Some(ResolvedDesignQuota {
                representative: cands[0],
                design_ids: vec![cands[0]],
                merged: false,
            });
        }
    }
    None
}

/// 兼容入口：不合并版本，返回代表设计 ID。
pub fn resolve_design_quota(q: &DesignQuota, info: &HashMap<i64, DesignInfo>) -> Option<i64> {
    resolve_design_quota_mode(q, info, false).map(|r| r.representative)
}
