//! map-core WASM 绑定(M4-T0)。
//!
//! 边界约定(M4 禁令):WASM 只暴露计算函数(chunk 编解码、寻路),
//! 不做任何渲染;大块数据经 Uint8Array 视图传递。

mod chunk_wasm;
mod path_wasm;

pub use chunk_wasm::{chunk_from_js, chunk_to_js, wasm_decode_chunk, wasm_encode_chunk, ChunkJs};
pub use path_wasm::{find_path_region, wasm_find_path, PathError, NODE_EXPANSION_LIMIT};
