//! Chunk 数据模型(见 M0 详细设计 §4)。

/// chunk 边长(tile 数)。
pub const CHUNK_SIZE: u16 = 64;

/// 每 chunk tile 数 = 64 * 64。
pub const TILES_PER_CHUNK: usize = 4096;

/// chunk 坐标。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChunkCoord {
    pub cx: u16,
    pub cy: u16,
}

/// 单 chunk 数据,SoA 布局,7 个字段对应 7 个数组。
/// 结构体约 40KB,构造与返回一律走 Box,防止栈溢出。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub coord: ChunkCoord,
    pub terrain: [u8; TILES_PER_CHUNK],
    pub feature: [u8; TILES_PER_CHUNK],
    pub level: [u8; TILES_PER_CHUNK],
    pub resource: [u8; TILES_PER_CHUNK],
    pub region: [u16; TILES_PER_CHUNK],
    pub elevation: [u8; TILES_PER_CHUNK],
    pub flags: [u8; TILES_PER_CHUNK],
}

impl Chunk {
    /// 全字段零值初始化。
    pub fn new(coord: ChunkCoord) -> Box<Chunk> {
        Box::new(Chunk {
            coord,
            terrain: [0; TILES_PER_CHUNK],
            feature: [0; TILES_PER_CHUNK],
            level: [0; TILES_PER_CHUNK],
            resource: [0; TILES_PER_CHUNK],
            region: [0; TILES_PER_CHUNK],
            elevation: [0; TILES_PER_CHUNK],
            flags: [0; TILES_PER_CHUNK],
        })
    }

    /// chunk 内 tile 索引:idx = ly * 64 + lx,值域 0..4096。
    /// lx/ly >= 64 时 panic(仅供内部已保证边界的调用方使用)。
    pub fn tile_index(lx: u16, ly: u16) -> usize {
        assert!(
            lx < CHUNK_SIZE && ly < CHUNK_SIZE,
            "tile index out of range: lx={lx}, ly={ly}"
        );
        usize::from(ly) * usize::from(CHUNK_SIZE) + usize::from(lx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_is_zeroed() {
        let chunk = Chunk::new(ChunkCoord { cx: 32, cy: 17 });
        assert!(chunk.terrain.iter().all(|&v| v == 0));
        assert!(chunk.feature.iter().all(|&v| v == 0));
        assert!(chunk.level.iter().all(|&v| v == 0));
        assert!(chunk.resource.iter().all(|&v| v == 0));
        assert!(chunk.region.iter().all(|&v| v == 0));
        assert!(chunk.elevation.iter().all(|&v| v == 0));
        assert!(chunk.flags.iter().all(|&v| v == 0));
    }

    #[test]
    fn tile_index_order() {
        assert_eq!(Chunk::tile_index(0, 0), 0);
        assert_eq!(Chunk::tile_index(63, 0), 63);
        assert_eq!(Chunk::tile_index(0, 1), 64);
        assert_eq!(Chunk::tile_index(63, 63), 4095);
    }
}
