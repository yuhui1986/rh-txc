//! T2 组用例(docs/M0-详细设计.md §8.1)。
//!
//! 随机数据一律手写 xorshift128+(种子 0x5EED),不引入 rand。

use map_core::{Chunk, ChunkCoord, TILES_PER_CHUNK};

/// 手写 xorshift128+ PRNG(确定性,种子固定)。
struct Xorshift128Plus {
    s0: u64,
    s1: u64,
}

impl Xorshift128Plus {
    fn new(seed: u64) -> Self {
        // 用 splitmix64 从单种子扩散出两个非零状态字。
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

/// 用 xorshift128+(种子 0x5EED)填满 7 个字段的随机 Chunk。
fn random_chunk(cx: u16, cy: u16) -> Box<Chunk> {
    let mut rng = Xorshift128Plus::new(0x5EED);
    let mut chunk = Chunk::new(ChunkCoord { cx, cy });
    for i in 0..TILES_PER_CHUNK {
        chunk.terrain[i] = rng.next_u8();
        chunk.feature[i] = rng.next_u8();
        chunk.level[i] = rng.next_u8();
        chunk.resource[i] = rng.next_u8();
        chunk.region[i] = rng.next_u16();
        chunk.elevation[i] = rng.next_u8();
        chunk.flags[i] = rng.next_u8();
    }
    chunk
}

#[test]
fn golden_header_bytes() {
    let chunk = Chunk::new(ChunkCoord { cx: 32, cy: 17 });
    let bytes = map_core::encode(&chunk).expect("encode failed");

    assert_eq!(&bytes[0..4], b"MAPC");
    assert_eq!(&bytes[4..6], &1u16.to_le_bytes());
    assert_eq!(&bytes[6..8], &32u16.to_le_bytes());
    assert_eq!(&bytes[8..10], &17u16.to_le_bytes());
    assert_eq!(&bytes[14..16], &0u16.to_le_bytes());

    // crc32 独立计算(32768 个 0 字节),不硬编码魔数。
    let zero_payload = vec![0u8; map_core::format::PAYLOAD_SIZE];
    let crc = crc32fast::hash(&zero_payload);
    assert_eq!(&bytes[10..14], &crc.to_le_bytes());
}

#[test]
fn round_trip_zero() {
    let chunk = Chunk::new(ChunkCoord { cx: 3, cy: 5 });
    let decoded =
        map_core::decode(&map_core::encode(&chunk).expect("encode failed")).expect("decode failed");
    assert_eq!(*decoded, *chunk);
}

#[test]
fn round_trip_random() {
    let chunk = random_chunk(1234, 5678);
    let decoded =
        map_core::decode(&map_core::encode(&chunk).expect("encode failed")).expect("decode failed");
    assert_eq!(*decoded, *chunk);
}

#[test]
fn encode_deterministic() {
    let chunk = random_chunk(7, 9);
    let a = map_core::encode(&chunk).expect("encode failed");
    let b = map_core::encode(&chunk).expect("encode failed");
    assert_eq!(a, b);
}

#[test]
fn decode_bad_magic() {
    let chunk = random_chunk(1, 2);
    let mut bytes = map_core::encode(&chunk).expect("encode failed");
    bytes[0..4].copy_from_slice(b"XXXX");
    assert!(matches!(
        map_core::decode(&bytes),
        Err(map_core::FormatError::BadMagic { .. })
    ));
}

#[test]
fn decode_unsupported_version() {
    let chunk = random_chunk(1, 2);
    for bad_version in [0u16, 2u16] {
        let mut bytes = map_core::encode(&chunk).expect("encode failed");
        bytes[4..6].copy_from_slice(&bad_version.to_le_bytes());
        assert!(matches!(
            map_core::decode(&bytes),
            Err(map_core::FormatError::UnsupportedVersion { .. })
        ));
    }
}

#[test]
fn decode_crc_mismatch() {
    let chunk = random_chunk(10, 20);
    let mut bytes = map_core::encode(&chunk).expect("encode failed");
    bytes[10] ^= 0xFF; // 翻转 crc 字段一个字节
    assert!(matches!(
        map_core::decode(&bytes),
        Err(map_core::FormatError::CrcMismatch { .. })
    ));
}

#[test]
fn decode_truncated_header() {
    let chunk = random_chunk(1, 2);
    let bytes = map_core::encode(&chunk).expect("encode failed");
    for len in [0usize, 1, 15] {
        assert!(matches!(
            map_core::decode(&bytes[..len]),
            Err(map_core::FormatError::TooShort { .. })
        ));
    }
}

#[test]
fn decode_truncated_body() {
    let chunk = random_chunk(1, 2);
    let bytes = map_core::encode(&chunk).expect("encode failed");
    let truncated = &bytes[..bytes.len() - 1];
    assert!(matches!(
        map_core::decode(truncated),
        Err(map_core::FormatError::Decompress { .. })
    ));
}

#[test]
fn decode_empty_input() {
    assert!(matches!(
        map_core::decode(&[]),
        Err(map_core::FormatError::TooShort { .. })
    ));
}

#[test]
fn coord_max_round_trip() {
    let chunk = random_chunk(u16::MAX, u16::MAX);
    let decoded =
        map_core::decode(&map_core::encode(&chunk).expect("encode failed")).expect("decode failed");
    assert_eq!(decoded.coord.cx, u16::MAX);
    assert_eq!(decoded.coord.cy, u16::MAX);
    assert_eq!(*decoded, *chunk);
}
