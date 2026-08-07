// 全局常量(M1 §3.1)。

/** chunk 边长(tile 数),与 map-core CHUNK_SIZE 一致。 */
export const CHUNK_SIZE = 64;

/** 每 chunk tile 数 = 64 × 64。 */
export const TILES_PER_CHUNK = CHUNK_SIZE * CHUNK_SIZE;

/** 每个 tile 占 8×8 像素(M1 §6.2)。 */
export const TILE_PX = 8;

/** 每 chunk 纹理边长(像素)= 64 × 8 = 512。 */
export const CHUNK_PX = CHUNK_SIZE * TILE_PX;
