//! make_demo_map:生成测试 map.pkg(chunk 组 + manifest.json)。
//!
//! 用法:`cargo run -p editor --bin make_demo_map -- [--size <tile数>] <输出目录>`
//! 默认 2048×1536(M1 §10-T1);`--size N` 生成 N×N
//! (N 必须为 CHUNK_SIZE 的倍数,M2-T7)。
//! terrain 采用 `(x+y) % 8` 对角条纹模式。

use std::path::Path;

const DEFAULT_WIDTH: u16 = 2048;
const DEFAULT_HEIGHT: u16 = 1536;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut size: Option<u16> = None;
    let mut out_dir: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--size" {
            i += 1;
            let parsed = args.get(i).and_then(|s| s.parse::<u16>().ok());
            match parsed {
                Some(v) if v > 0 => size = Some(v),
                _ => {
                    eprintln!("--size 需要正整数(tile 数)");
                    std::process::exit(2);
                }
            }
        } else if out_dir.is_none() {
            out_dir = Some(args[i].clone());
        } else {
            eprintln!("用法: make_demo_map [--size <tile数>] <输出目录>");
            std::process::exit(2);
        }
        i += 1;
    }
    let out_dir = match out_dir {
        Some(dir) => dir,
        None => {
            eprintln!("用法: make_demo_map [--size <tile数>] <输出目录>");
            std::process::exit(2);
        }
    };
    let chunk_size = map_core::CHUNK_SIZE;
    let (width, height) = match size {
        Some(s) => {
            if s % chunk_size != 0 {
                eprintln!("--size 必须为 CHUNK_SIZE({chunk_size}) 的倍数");
                std::process::exit(2);
            }
            (s, s)
        }
        None => (DEFAULT_WIDTH, DEFAULT_HEIGHT),
    };
    if let Err(e) = run(&out_dir, width, height) {
        eprintln!("make_demo_map 失败: {e}");
        std::process::exit(1);
    }
}

fn run(out_dir: &str, width: u16, height: u16) -> Result<(), Box<dyn std::error::Error>> {
    let chunk_size = map_core::CHUNK_SIZE;
    let dir = Path::new(out_dir);
    std::fs::create_dir_all(dir)?;
    let chunks_x = width / chunk_size;
    let chunks_y = height / chunk_size;
    let mut entries = Vec::with_capacity(usize::from(chunks_x) * usize::from(chunks_y));
    for cy in 0..chunks_y {
        for cx in 0..chunks_x {
            let coord = map_core::ChunkCoord { cx, cy };
            let mut chunk = map_core::Chunk::new(coord);
            for ly in 0..chunk_size {
                for lx in 0..chunk_size {
                    let x = u32::from(cx) * u32::from(chunk_size) + u32::from(lx);
                    let y = u32::from(cy) * u32::from(chunk_size) + u32::from(ly);
                    let idx = map_core::Chunk::tile_index(lx, ly);
                    chunk.terrain[idx] = ((x + y) % 8) as u8;
                }
            }
            let file = map_core::chunk_file_name(coord);
            map_core::write_chunk(&dir.join(&file), &chunk)?;
            entries.push(serde_json::json!({ "cx": cx, "cy": cy, "file": file }));
        }
    }
    let manifest = serde_json::json!({
        "format_version": 1,
        "width": width,
        "height": height,
        "chunk_size": chunk_size,
        "chunks": entries,
    });
    std::fs::write(
        dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;
    println!(
        "wrote {} chunks + manifest.json to {out_dir} ({width}x{height})",
        entries.len()
    );
    Ok(())
}
