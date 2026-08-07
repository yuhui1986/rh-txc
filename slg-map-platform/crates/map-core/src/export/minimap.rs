//! Minimap rendering for the runtime export (design doc 6.6).
//!
//! Colors mirror the editor placeholder palette in
//! apps/editor/src/utils/terrainColors.ts so the exported minimap matches
//! what designers see in the editor.

use image::{ImageBuffer, ImageEncoder, Rgb};

use crate::chunk::Chunk;
use crate::gen::terrain;
use crate::CHUNK_SIZE;

use super::ExportError;

/// Minimap width in pixels.
pub const MINIMAP_WIDTH: u32 = 200;
/// Minimap height in pixels.
pub const MINIMAP_HEIGHT: u32 = 150;

/// Color used for tiles whose terrain id is outside the known palette.
const UNKNOWN_COLOR: Rgb<u8> = Rgb([0xFF, 0x00, 0xFF]);

/// Generates a 200x150 PNG minimap sampled from the terrain layer.
///
/// The design sketch in 6.6 returns Vec<u8> directly; this implementation
/// returns a Result instead because library code must not unwrap (M3 0.2).
/// Sampling is nearest-neighbour: every output pixel reads the terrain id
/// of the map tile it covers.
pub fn generate_minimap(
    chunks: &[Box<Chunk>],
    width: u16,
    height: u16,
) -> Result<Vec<u8>, ExportError> {
    let mut buffer = ImageBuffer::from_pixel(MINIMAP_WIDTH, MINIMAP_HEIGHT, UNKNOWN_COLOR);
    for (px, py, pixel) in buffer.enumerate_pixels_mut() {
        let tx = px * u32::from(width) / MINIMAP_WIDTH;
        let ty = py * u32::from(height) / MINIMAP_HEIGHT;
        *pixel = terrain_color(terrain_at(chunks, tx, ty));
    }
    encode_png(&buffer)
}

fn terrain_at(chunks: &[Box<Chunk>], x: u32, y: u32) -> Option<u8> {
    let cx = (x / u32::from(CHUNK_SIZE)) as u16;
    let cy = (y / u32::from(CHUNK_SIZE)) as u16;
    let chunk = chunks
        .iter()
        .find(|chunk| chunk.coord.cx == cx && chunk.coord.cy == cy)?;
    let lx = (x % u32::from(CHUNK_SIZE)) as usize;
    let ly = (y % u32::from(CHUNK_SIZE)) as usize;
    Some(chunk.terrain[ly * usize::from(CHUNK_SIZE) + lx])
}

fn terrain_color(terrain_id: Option<u8>) -> Rgb<u8> {
    match terrain_id {
        Some(terrain::TERRAIN_PLAIN) => Rgb([0x90, 0xEE, 0x90]),
        Some(terrain::TERRAIN_FOREST) => Rgb([0x22, 0x8B, 0x22]),
        Some(terrain::TERRAIN_MOUNTAIN) => Rgb([0x80, 0x80, 0x80]),
        Some(terrain::TERRAIN_RIVER) => Rgb([0x41, 0x69, 0xE1]),
        Some(terrain::TERRAIN_LAKE) => Rgb([0x1E, 0x90, 0xFF]),
        Some(terrain::TERRAIN_SEA) => Rgb([0x00, 0x00, 0x80]),
        Some(terrain::TERRAIN_ROAD) => Rgb([0xD2, 0xB4, 0x8C]),
        Some(terrain::TERRAIN_SAND) => Rgb([0xF4, 0xE0, 0x4D]),
        _ => UNKNOWN_COLOR,
    }
}

fn encode_png(buffer: &ImageBuffer<Rgb<u8>, Vec<u8>>) -> Result<Vec<u8>, ExportError> {
    let mut bytes = Vec::new();
    {
        let mut cursor = std::io::Cursor::new(&mut bytes);
        let encoder = image::codecs::png::PngEncoder::new(&mut cursor);
        encoder
            .write_image(
                buffer.as_raw(),
                MINIMAP_WIDTH,
                MINIMAP_HEIGHT,
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|err| ExportError::SerializeError(format!("encode minimap.png: {err}")))?;
    }
    Ok(bytes)
}
