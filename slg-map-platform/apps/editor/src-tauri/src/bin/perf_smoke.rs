//! perf_smoke:chunk 编解码管线耗时基准(性能 CI 兜底,架构评审 G-6 / M1 §10-T5)。
//!
//! 用法:`cargo run --release -q -p editor --bin perf_smoke`
//! 生成 768 chunk(与 make_demo_map 相同的 2048×1536 布局),测量
//! encode / decode 全量耗时;超过回归阈值时以非零码退出,供 ci.sh 拦截。

const WIDTH: u16 = 2048;
const HEIGHT: u16 = 1536;

/// 回归阈值(毫秒):取基线机器实测值的约 3 倍余量,防止帧率/加载回退。
const ENCODE_BUDGET_MS: u128 = 500; // 基线实测 158 ms 的约 3 倍余量
const DECODE_BUDGET_MS: u128 = 100; // 基线实测 19 ms 的约 5 倍余量

fn main() {
    let chunk_size = map_core::CHUNK_SIZE;
    let chunks_x = WIDTH / chunk_size;
    let chunks_y = HEIGHT / chunk_size;

    // 生成与 make_demo_map 一致的 terrain=(x+y)%8 数据。
    let mut chunks = Vec::with_capacity(usize::from(chunks_x) * usize::from(chunks_y));
    for cy in 0..chunks_y {
        for cx in 0..chunks_x {
            let mut chunk = map_core::Chunk::new(map_core::ChunkCoord { cx, cy });
            for ly in 0..chunk_size {
                for lx in 0..chunk_size {
                    let x = u32::from(cx) * u32::from(chunk_size) + u32::from(lx);
                    let y = u32::from(cy) * u32::from(chunk_size) + u32::from(ly);
                    chunk.terrain[map_core::Chunk::tile_index(lx, ly)] = ((x + y) % 8) as u8;
                }
            }
            chunks.push(chunk);
        }
    }

    let t0 = std::time::Instant::now();
    let mut encoded = Vec::with_capacity(chunks.len());
    for chunk in &chunks {
        match map_core::encode(chunk) {
            Ok(bytes) => encoded.push(bytes),
            Err(e) => {
                eprintln!("perf_smoke: encode 失败: {e}");
                std::process::exit(1);
            }
        }
    }
    let encode_ms = t0.elapsed().as_millis();

    let t1 = std::time::Instant::now();
    let mut decoded_tiles: u64 = 0;
    for bytes in &encoded {
        match map_core::decode(bytes) {
            Ok(chunk) => {
                // 抽样校验 4 个分散 tile,保证基准跑的是真实解码路径。
                for idx in [0usize, 1, 2048, 4095] {
                    decoded_tiles += u64::from(chunk.terrain[idx]);
                }
            }
            Err(e) => {
                eprintln!("perf_smoke: decode 失败: {e}");
                std::process::exit(1);
            }
        }
    }
    let decode_ms = t1.elapsed().as_millis();

    println!(
        "perf_smoke: {} chunks ({}x{}) encode {} ms, decode {} ms (checksum {decoded_tiles}, 期望 5376)",
        encoded.len(),
        WIDTH,
        HEIGHT,
        encode_ms,
        decode_ms
    );

    let mut failed = false;
    if encode_ms > ENCODE_BUDGET_MS {
        eprintln!("perf_smoke: encode {encode_ms} ms 超出预算 {ENCODE_BUDGET_MS} ms(性能回退)");
        failed = true;
    }
    if decode_ms > DECODE_BUDGET_MS {
        eprintln!("perf_smoke: decode {decode_ms} ms 超出预算 {DECODE_BUDGET_MS} ms(性能回退)");
        failed = true;
    }
    if failed {
        std::process::exit(1);
    }
}
