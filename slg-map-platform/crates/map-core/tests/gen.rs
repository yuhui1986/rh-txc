//! 程序化生成测试(M3 §8.1)。
//! T0:gen_deterministic / gen_dimensions / gen_has_sea / gen_has_mountain;
//! T1:gen_has_river / gen_regions_count(+ DoD 补充 gen_roads_exist)。
//! T2:gen_entities_valid / entity_json_round_trip(default_generated 共享全图生成)。

use std::collections::BTreeMap;
use std::sync::OnceLock;

use map_core::entity::{Entity, EntityKind};
use map_core::gen::terrain::{
    is_walkable_terrain, TERRAIN_LAKE, TERRAIN_MOUNTAIN, TERRAIN_PLAIN, TERRAIN_RIVER,
    TERRAIN_ROAD, TERRAIN_SEA,
};
use map_core::gen::{
    generate_map, generate_regions, generate_rivers, generate_roads, generate_terrain, heightmap,
    GenConfig, GeneratedMap,
};
use map_core::{Chunk, CHUNK_SIZE};

/// 缺省 2048×1536 全尺寸底图,多个用例共享,避免重复生成。
fn default_map() -> &'static [Box<Chunk>] {
    static ONCE: OnceLock<Vec<Box<Chunk>>> = OnceLock::new();
    ONCE.get_or_init(|| generate_terrain(&GenConfig::default()))
}

/// 缺省配置 heightmap,与 default_map 同源。
fn default_heightmap() -> &'static [f64] {
    static ONCE: OnceLock<Vec<f64>> = OnceLock::new();
    ONCE.get_or_init(|| heightmap(&GenConfig::default()))
}

/// 按全局坐标读取 chunk terrain(行主序 chunk 网格)。
fn terrain_at(chunks: &[Box<Chunk>], config: &GenConfig, x: u16, y: u16) -> u8 {
    let chunks_x = config.width / CHUNK_SIZE;
    let idx = usize::from(y / CHUNK_SIZE) * usize::from(chunks_x) + usize::from(x / CHUNK_SIZE);
    chunks[idx].terrain[Chunk::tile_index(x % CHUNK_SIZE, y % CHUNK_SIZE)]
}

#[test]
fn gen_deterministic() {
    let config = GenConfig {
        seed: 42,
        width: 256,
        height: 192,
        ..GenConfig::default()
    };
    let first = generate_terrain(&config);
    let second = generate_terrain(&config);
    assert_eq!(first, second);
}

#[test]
fn gen_dimensions() {
    let config = GenConfig::default();
    assert_eq!(config.width, 2048);
    assert_eq!(config.height, 1536);
    let chunks_x = usize::from(config.width / CHUNK_SIZE);
    let chunks_y = usize::from(config.height / CHUNK_SIZE);
    let chunks = default_map();
    assert_eq!(chunks.len(), chunks_x * chunks_y); // 32×24 = 768
    for (i, chunk) in chunks.iter().enumerate() {
        assert_eq!(chunk.coord.cx, (i % chunks_x) as u16);
        assert_eq!(chunk.coord.cy, (i / chunks_x) as u16);
    }
}

#[test]
fn gen_has_sea() {
    assert!(default_map()
        .iter()
        .flat_map(|chunk| chunk.terrain.iter())
        .any(|&t| t == TERRAIN_SEA));
}

#[test]
fn gen_has_mountain() {
    assert!(default_map()
        .iter()
        .flat_map(|chunk| chunk.terrain.iter())
        .any(|&t| t == TERRAIN_MOUNTAIN));
}

#[test]
fn gen_has_river() {
    let config = GenConfig::default();
    let mut chunks: Vec<Box<Chunk>> = default_map().to_vec();
    let rivers = generate_rivers(&mut chunks, &config, default_heightmap());
    assert!(!rivers.is_empty());
    assert!(chunks
        .iter()
        .flat_map(|chunk| chunk.terrain.iter())
        .any(|&t| t == TERRAIN_RIVER));
    // DoD"河流连通到海":每条路径末端为海/湖(保留原值未刻)。
    for river in &rivers {
        if let Some(&(x, y)) = river.last() {
            let t = terrain_at(&chunks, &config, x, y);
            assert!(t == TERRAIN_SEA || t == TERRAIN_LAKE);
        }
    }
}

#[test]
fn gen_regions_count() {
    let config = GenConfig::default();
    let mut chunks: Vec<Box<Chunk>> = default_map().to_vec();
    generate_regions(&mut chunks, &config, default_heightmap()).expect("region placement");
    let mut ids: Vec<u16> = chunks
        .iter()
        .flat_map(|chunk| chunk.region.iter())
        .copied()
        .filter(|&r| r != 0)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), usize::from(config.region_count));
}

#[test]
fn gen_roads_exist() {
    let config = GenConfig::default();
    let mut chunks: Vec<Box<Chunk>> = default_map().to_vec();
    let (w, h) = (usize::from(config.width), usize::from(config.height));
    // 确定性取点:中央 512×512 窗口内找两个相距 ≥64 的平原 tile。
    let mut cities: Vec<(u16, u16)> = Vec::new();
    'outer: for y in (h / 2 - 256)..(h / 2 + 256) {
        for x in (w / 2 - 256)..(w / 2 + 256) {
            if terrain_at(&chunks, &config, x as u16, y as u16) != TERRAIN_PLAIN {
                continue;
            }
            match cities.first() {
                None => cities.push((x as u16, y as u16)),
                Some(&(fx, fy)) => {
                    if x.abs_diff(usize::from(fx)) + y.abs_diff(usize::from(fy)) >= 64 {
                        cities.push((x as u16, y as u16));
                        break 'outer;
                    }
                }
            }
        }
    }
    assert_eq!(cities.len(), 2);
    generate_roads(&mut chunks, &cities, &config);
    assert!(chunks
        .iter()
        .flat_map(|chunk| chunk.terrain.iter())
        .any(|&t| t == TERRAIN_ROAD));
}
/// 默认配置完整生成结果(地形+河流+区划+道路+实体),多用例共享避免重复生成。
fn default_generated() -> &'static GeneratedMap {
    static ONCE: OnceLock<GeneratedMap> = OnceLock::new();
    ONCE.get_or_init(|| generate_map(&GenConfig::default()).expect("generate_map must succeed"))
}

#[test]
fn gen_entities_valid() {
    let gen = default_generated();
    let config = &gen.config;
    assert!(!gen.entities.is_empty());
    // id 唯一且非零。
    let mut ids: Vec<u32> = gen.entities.iter().map(|e| e.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), gen.entities.len());
    assert_ne!(ids.first().copied().unwrap_or(0), 0);
    // §8.1:所有实体不在河/海上——全部占地 tile 均为可放置地形。
    for e in &gen.entities {
        assert!(e.footprint.contains(&(0, 0)));
        for &(dx, dy) in &e.footprint {
            let x = i32::from(e.x) + i32::from(dx);
            let y = i32::from(e.y) + i32::from(dy);
            assert!(x >= 0 && y >= 0, "entity {} footprint out of bounds", e.id);
            let t = terrain_at(&gen.chunks, config, x as u16, y as u16);
            assert!(
                t != TERRAIN_SEA
                    && t != TERRAIN_RIVER
                    && t != TERRAIN_LAKE
                    && t != TERRAIN_MOUNTAIN,
                "entity {} (kind {:?}) at ({x},{y}) on terrain {t}",
                e.id,
                e.kind
            );
        }
    }
}

#[test]
fn entity_json_round_trip() {
    let mut props = BTreeMap::new();
    props.insert("name".to_string(), "demo".to_string());
    let entity = Entity {
        id: 1,
        kind: EntityKind::MainCity,
        x: 100,
        y: 200,
        footprint: vec![(0, 0), (1, 0), (0, 1), (1, 1)],
        owner: 0,
        props,
    };
    let json = serde_json::to_string(&entity).expect("serialize entity");
    assert!(
        json.contains("\"kind\":\"main_city\""),
        "snake_case rename: {json}"
    );
    let back: Entity = serde_json::from_str(&json).expect("deserialize entity");
    assert_eq!(back, entity);
    // EntityKind rename_all = snake_case 逐变体校验。
    let kinds = [
        (EntityKind::MainCity, "main_city"),
        (EntityKind::SubCity, "sub_city"),
        (EntityKind::NpcCity, "npc_city"),
        (EntityKind::Pass, "pass"),
        (EntityKind::Ferry, "ferry"),
        (EntityKind::Bandit, "bandit"),
        (EntityKind::Resource, "resource"),
        (EntityKind::Spawn, "spawn"),
    ];
    for (kind, name) in kinds {
        let j = serde_json::to_string(&kind).expect("serialize kind");
        assert_eq!(j, format!("\"{name}\""));
        let back: EntityKind = serde_json::from_str(&j).expect("deserialize kind");
        assert_eq!(back, kind);
    }
}

#[test]
fn gen_walk_flags_match_terrain() {
    let gen = default_generated();
    let mut walkable = 0usize;
    let mut total = 0usize;
    for chunk in &gen.chunks {
        for i in 0..chunk.terrain.len() {
            assert_eq!(
                chunk.flags[i] & 1,
                u8::from(is_walkable_terrain(chunk.terrain[i])),
                "chunk ({},{}) tile {i} terrain {}",
                chunk.coord.cx,
                chunk.coord.cy,
                chunk.terrain[i]
            );
            assert_eq!(chunk.flags[i] & !1, 0, "bit1-7 一期保持 0");
            walkable += usize::from(chunk.flags[i] & 1);
            total += 1;
        }
    }
    // M4 §4.2 契约:bit0=1 可通行;全图可通行率与校验器统计同源(seed 42 约 0.88)。
    let ratio = walkable as f64 / total as f64;
    assert!(ratio > 0.5, "walkable ratio {ratio} too low");
}
