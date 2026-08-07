//! 程序化生成参数配置(M3 §4.1)。

/// 程序化生成参数。
///
/// `width`/`height` 为 tile 数,须为 CHUNK_SIZE(64)的整数倍;基准尺寸
/// 2048×1536。`seed` 为 u64,传入 noise 库(u32)时取低 32 位
/// (`seed as u32`,§10 禁令 4)。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GenConfig {
    pub seed: u64,
    /// tile 数(须为 64 倍数)。
    pub width: u16,
    /// tile 数(须为 64 倍数)。
    pub height: u16,
    /// 海平面阈值 0.0–1.0,默认 0.35。
    pub sea_level: f64,
    /// 山脉阈值 0.0–1.0,默认 0.70。
    pub mountain_level: f64,
    /// 森林密度 0.0–1.0,默认 0.30。
    pub forest_density: f64,
    /// 河流数量,默认 3。
    pub river_count: u8,
    /// 区划数量,默认 8。
    pub region_count: u8,
    /// NPC 城数量,默认 5。
    pub city_count: u8,
}

impl Default for GenConfig {
    fn default() -> Self {
        Self {
            seed: 0x5EED,
            width: 2048,
            height: 1536,
            sea_level: 0.35,
            mountain_level: 0.70,
            forest_density: 0.30,
            river_count: 3,
            region_count: 8,
            city_count: 5,
        }
    }
}
