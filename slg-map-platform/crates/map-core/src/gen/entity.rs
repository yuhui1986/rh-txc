//! 实体散布(M3 §4.7)。
//!
//! 规则(均以 chunk 网格全图坐标确定性计算,seed 唯一决定,禁令 1):
//! 1. NPC 城:前 min(city_count, region_count) 个区划质心附近,2×2 占地全部可通行;
//! 2. 关卡:每个相邻区划对的第一个边界 tile 各放一个;
//! 3. 渡口:河流与道路交叉处,锚点取河流旁的道路 tile(实体不落在河上,§8.1);
//! 4. 出生点:每个区划内远离海岸(8 邻域无海/沙/湖)的可通行 tile,退化取质心附近可通行点;
//! 5. 贼寇:region_count 个,PRNG 拒绝采样散布在可通行区域;
//! 6. 资源地:city_count 个,PRNG 拒绝采样,props 记录资源类型。
//!
//! 占地冲突的候选点直接跳过;返回的实体两两不重叠,id 按放置顺序从 1 递增。
//! 返回 Entity 规范类型列表(§4.6),JSON 序列化由导出管线负责。

use std::collections::{BTreeMap, HashSet};

use super::{covered_dims, region_snapshot, terrain_snapshot, SplitMix64};
use crate::chunk::Chunk;
use crate::entity::{Entity, EntityKind};
use crate::gen::config::GenConfig;
use crate::gen::terrain::{
    TERRAIN_LAKE, TERRAIN_MOUNTAIN, TERRAIN_RIVER, TERRAIN_ROAD, TERRAIN_SAND, TERRAIN_SEA,
};

/// 可放置实体的地形:非山、非河、非湖、非海(道路/沙地/森林/平原均可)。
fn placeable(t: u8) -> bool {
    !matches!(
        t,
        TERRAIN_MOUNTAIN | TERRAIN_RIVER | TERRAIN_LAKE | TERRAIN_SEA
    )
}

/// 各区划质心(下标 = region id - 1;无 tile 的区划为 None)。
fn region_centroids(region: &[u16], w: usize, h: usize, count: usize) -> Vec<Option<(u16, u16)>> {
    let _ = h;
    let mut sum_x = vec![0u64; count];
    let mut sum_y = vec![0u64; count];
    let mut cnt = vec![0u64; count];
    for (i, &r) in region.iter().enumerate() {
        if r == 0 {
            continue;
        }
        let ri = usize::from(r) - 1;
        if ri >= count {
            continue;
        }
        sum_x[ri] += (i % w) as u64;
        sum_y[ri] += (i / w) as u64;
        cnt[ri] += 1;
    }
    (0..count)
        .map(|ri| {
            let cx = sum_x[ri].checked_div(cnt[ri])?;
            let cy = sum_y[ri].checked_div(cnt[ri])?;
            Some((cx as u16, cy as u16))
        })
        .collect()
}

/// 从 (cx, cy) 逐环向外搜索第一个满足 pred 的 tile(环内按 dy→dx 固定顺序)。
fn ring_search<F: Fn(usize) -> bool>(
    w: usize,
    h: usize,
    cx: usize,
    cy: usize,
    max_r: usize,
    pred: F,
) -> Option<(u16, u16)> {
    for r in 0..=max_r {
        let ri = r as i32;
        for dy in -ri..=ri {
            for dx in -ri..=ri {
                if r > 0 && dx.abs() != ri && dy.abs() != ri {
                    continue; // 只扫环周长(r=0 时扫中心单点)
                }
                let x = cx as i32 + dx;
                let y = cy as i32 + dy;
                if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                    continue;
                }
                let i = y as usize * w + x as usize;
                if pred(i) {
                    return Some((x as u16, y as u16));
                }
            }
        }
    }
    None
}

/// 单个 NPC 城选址:2×2 占地全部可通行。
fn city_spot(terrain: &[u8], w: usize, h: usize, cx: usize, cy: usize) -> Option<(u16, u16)> {
    ring_search(w, h, cx, cy, 64, |i| {
        let x = i % w;
        let y = i / w;
        x + 1 < w
            && y + 1 < h
            && placeable(terrain[i])
            && placeable(terrain[i + 1])
            && placeable(terrain[i + w])
            && placeable(terrain[i + w + 1])
    })
}

/// 按区划质心顺序取前 city_n 个城市锚点(跳过无 tile 区划与选址失败的区划)。
fn place_cities(
    terrain: &[u8],
    w: usize,
    h: usize,
    centroids: &[Option<(u16, u16)>],
    city_n: usize,
) -> Vec<(u16, u16)> {
    centroids
        .iter()
        .take(city_n)
        .filter_map(|c| {
            c.and_then(|(cx, cy)| city_spot(terrain, w, h, usize::from(cx), usize::from(cy)))
        })
        .collect()
}

/// 远离海岸的可通行点(8 邻域内无海/沙/湖)。
fn far_from_coast(terrain: &[u8], w: usize, h: usize, i: usize) -> bool {
    if !placeable(terrain[i]) {
        return false;
    }
    let x = i % w;
    let y = i / w;
    for dy in [-1i32, 0, 1] {
        for dx in [-1i32, 0, 1] {
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            let t = terrain[ny as usize * w + nx as usize];
            if t == TERRAIN_SEA || t == TERRAIN_SAND || t == TERRAIN_LAKE {
                return false;
            }
        }
    }
    true
}

/// NPC 城锚点列表:generate_map 在道路生成前调用以连接城市,
/// generate_entities 内部复用同一实现保证两处锚点一致。
pub fn city_positions(chunks: &[Box<Chunk>], config: &GenConfig) -> Vec<(u16, u16)> {
    let (w, h) = covered_dims(config);
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let terrain = terrain_snapshot(chunks, config);
    let region = region_snapshot(chunks, config);
    let centroids = region_centroids(&region, w, h, usize::from(config.region_count));
    place_cities(&terrain, w, h, &centroids, usize::from(config.city_count))
}

/// 实体散布(§4.7)。rivers 为 generate_rivers 返回的路径(全图 tile 坐标)。
pub fn generate_entities(
    chunks: &[Box<Chunk>],
    config: &GenConfig,
    rivers: &[Vec<(u16, u16)>],
) -> Vec<Entity> {
    let (w, h) = covered_dims(config);
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let terrain = terrain_snapshot(chunks, config);
    let region = region_snapshot(chunks, config);
    let count = usize::from(config.region_count);
    let centroids = region_centroids(&region, w, h, count);
    let mut occupied: HashSet<usize> = HashSet::new();
    let mut entities: Vec<Entity> = Vec::new();

    // 1. NPC 城:区划中心附近,2×2 占地,owner = 所在地区划 id。
    for (x, y) in place_cities(&terrain, w, h, &centroids, usize::from(config.city_count)) {
        let i = usize::from(y) * w + usize::from(x);
        let tiles = [i, i + 1, i + w, i + w + 1];
        if tiles.iter().any(|t| occupied.contains(t)) {
            continue;
        }
        for &t in &tiles {
            occupied.insert(t);
        }
        let id = entities.len() as u32 + 1;
        entities.push(Entity {
            id,
            kind: EntityKind::NpcCity,
            x,
            y,
            footprint: vec![(0, 0), (1, 0), (0, 1), (1, 1)],
            owner: region[i],
            props: BTreeMap::from([("name".to_string(), format!("npc_city_{id}"))]),
        });
    }

    // 2. 关卡:相邻区划对的第一个边界 tile(BTreeMap 按区划对排序,确定性)。
    let mut pair_tile: BTreeMap<(u16, u16), (u16, u16)> = BTreeMap::new();
    for y in 0..h {
        for x in 0..w {
            let r = region[y * w + x];
            if r == 0 {
                continue;
            }
            if x + 1 < w {
                let r2 = region[y * w + x + 1];
                if r2 != 0 && r2 != r {
                    pair_tile
                        .entry((r.min(r2), r.max(r2)))
                        .or_insert((x as u16, y as u16));
                }
            }
            if y + 1 < h {
                let r2 = region[(y + 1) * w + x];
                if r2 != 0 && r2 != r {
                    pair_tile
                        .entry((r.min(r2), r.max(r2)))
                        .or_insert((x as u16, y as u16));
                }
            }
        }
    }
    for &(x, y) in pair_tile.values() {
        let i = usize::from(y) * w + usize::from(x);
        if occupied.contains(&i) {
            continue;
        }
        occupied.insert(i);
        entities.push(Entity {
            id: entities.len() as u32 + 1,
            kind: EntityKind::Pass,
            x,
            y,
            footprint: vec![(0, 0)],
            owner: 0,
            props: BTreeMap::new(),
        });
    }

    // 3. 渡口:沿河流路径找第一个与道路相邻的 tile,锚点取道路侧(不入河)。
    for river in rivers {
        let mut ferry: Option<usize> = None;
        'outer: for &(rx, ry) in river {
            for dy in [-1i32, 0, 1] {
                for dx in [-1i32, 0, 1] {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = i32::from(rx) + dx;
                    let ny = i32::from(ry) + dy;
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let ni = ny as usize * w + nx as usize;
                    if terrain[ni] == TERRAIN_ROAD && !occupied.contains(&ni) {
                        ferry = Some(ni);
                        break 'outer;
                    }
                }
            }
        }
        if let Some(ni) = ferry {
            occupied.insert(ni);
            entities.push(Entity {
                id: entities.len() as u32 + 1,
                kind: EntityKind::Ferry,
                x: (ni % w) as u16,
                y: (ni / w) as u16,
                footprint: vec![(0, 0)],
                owner: 0,
                props: BTreeMap::new(),
            });
        }
    }

    // 4. 出生点:各区划内远离海岸的安全点,owner = 区划 id。
    for (ri, c) in centroids.iter().enumerate() {
        let &Some((cx, cy)) = c else { continue };
        let spot = ring_search(w, h, usize::from(cx), usize::from(cy), 64, |i| {
            far_from_coast(&terrain, w, h, i)
        })
        .or_else(|| {
            ring_search(w, h, usize::from(cx), usize::from(cy), 64, |i| {
                placeable(terrain[i])
            })
        });
        let Some((x, y)) = spot else { continue };
        let i = usize::from(y) * w + usize::from(x);
        if occupied.contains(&i) {
            continue;
        }
        occupied.insert(i);
        entities.push(Entity {
            id: entities.len() as u32 + 1,
            kind: EntityKind::Spawn,
            x,
            y,
            footprint: vec![(0, 0)],
            owner: (ri + 1) as u16,
            props: BTreeMap::new(),
        });
    }

    // 5. 贼寇:region_count 个,PRNG 拒绝采样。
    let mut rng = SplitMix64::new(config.seed ^ 0x4241_4E44);
    let mut placed = 0usize;
    let mut attempts = 0usize;
    while placed < count && attempts < count.saturating_mul(1000) {
        attempts += 1;
        let i = rng.next_usize(w * h);
        if region[i] == 0 || !placeable(terrain[i]) || occupied.contains(&i) {
            continue;
        }
        occupied.insert(i);
        entities.push(Entity {
            id: entities.len() as u32 + 1,
            kind: EntityKind::Bandit,
            x: (i % w) as u16,
            y: (i / w) as u16,
            footprint: vec![(0, 0)],
            owner: 0,
            props: BTreeMap::new(),
        });
        placed += 1;
    }

    // 6. 资源地:city_count 个,PRNG 拒绝采样,资源类型按序循环。
    const RESOURCE_TYPES: [&str; 4] = ["food", "wood", "stone", "iron"];
    let mut rng = SplitMix64::new(config.seed ^ 0x5245_5343);
    let res_n = usize::from(config.city_count);
    let mut placed = 0usize;
    let mut attempts = 0usize;
    while placed < res_n && attempts < res_n.saturating_mul(1000) {
        attempts += 1;
        let i = rng.next_usize(w * h);
        if region[i] == 0 || !placeable(terrain[i]) || occupied.contains(&i) {
            continue;
        }
        occupied.insert(i);
        entities.push(Entity {
            id: entities.len() as u32 + 1,
            kind: EntityKind::Resource,
            x: (i % w) as u16,
            y: (i / w) as u16,
            footprint: vec![(0, 0)],
            owner: 0,
            props: BTreeMap::from([(
                "resource".to_string(),
                RESOURCE_TYPES[placed % RESOURCE_TYPES.len()].to_string(),
            )]),
        });
        placed += 1;
    }

    entities
}
