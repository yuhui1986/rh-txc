//! 生成确定性 demo chunk(docs/M0-详细设计.md §9-T4)。
//!
//! 确定性规则:cx=32, cy=17;terrain = (lx+ly) % 8;terrain ∈ {山,河,湖,海}
//! 时 flags bit0=1(架构文档 §4.7 通行性派生);其余字段 xorshift128+(种子
//! 0x5EED)填充。写到 target/demo/c_0032_0017.bin 并打印路径。

use map_core::{Chunk, ChunkCoord};

/// 手写 xorshift128+(与 tests/codec.rs 同一算法,种子 0x5EED)。
struct Xorshift128Plus {
    s0: u64,
    s1: u64,
}

impl Xorshift128Plus {
    fn new(seed: u64) -> Self {
        fn splitmix64(x: &mut u64) -> u64 {
            *x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = *x;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        let mut x = seed;
        let s0 = splitmix64(&mut x);
        let s1 = splitmix64(&mut x);
        Self { s0, s1 }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.s0;
        let y = self.s1;
        self.s0 = y;
        x ^= x << 23;
        x ^= x >> 17;
        x ^= y ^ (y >> 26);
        self.s1 = x;
        x.wrapping_add(y)
    }

    fn next_u8(&mut self) -> u8 {
        (self.next_u64() & 0xFF) as u8
    }

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() & 0xFFFF) as u16
    }
}

fn main() {
    let mut rng = Xorshift128Plus::new(0x5EED);
    let mut chunk = Chunk::new(ChunkCoord { cx: 32, cy: 17 });

    for ly in 0..map_core::CHUNK_SIZE {
        for lx in 0..map_core::CHUNK_SIZE {
            let idx = Chunk::tile_index(lx, ly);
            let terrain = ((lx + ly) % 8) as u8;
            chunk.terrain[idx] = terrain;
            // terrain ∈ {2 山, 3 河, 4 湖, 5 海} -> 阻挡 bit0=1
            if (2..=5).contains(&terrain) {
                chunk.flags[idx] |= 0b1;
            }
            chunk.feature[idx] = rng.next_u8();
            chunk.level[idx] = rng.next_u8();
            chunk.resource[idx] = rng.next_u8();
            chunk.region[idx] = rng.next_u16();
            chunk.elevation[idx] = rng.next_u8();
        }
    }

    let dir = std::path::PathBuf::from("target/demo");
    std::fs::create_dir_all(&dir).expect("create target/demo failed");
    let path = dir.join(map_core::chunk_file_name(chunk.coord));
    map_core::write_chunk(&path, &chunk).expect("write_chunk failed");
    println!("wrote {}", path.display());
}
