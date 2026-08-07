//! chunk 二进制 <-> JS 对象的 WASM 接口(M4-T0,设计 §4.2)。
//!
//! 解码:完整 chunk 文件字节(16B header + zstd payload) -> JS 对象
//! `{ cx, cy, terrain: Uint8Array, ..., flags: Uint8Array }`;
//! 编码:同构 JS 对象 -> 完整 chunk 文件字节。

use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

use crate::chunk::{Chunk, ChunkCoord, TILES_PER_CHUNK};
use crate::codec;
use crate::error::FormatError;

/// serde 辅助:`Vec<u8>` 字段序列化为字节串(serde-wasm-bindgen 输出 `Uint8Array`),
/// 反序列化同时接受 `Uint8Array`(visit_byte_buf)与普通 number 数组(visit_seq)。
mod bytes_u8 {
    use serde::de::{Error, SeqAccess, Visitor};
    use serde::{Deserializer, Serializer};
    use std::fmt;

    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(v)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        d.deserialize_byte_buf(U8Buf)
    }

    struct U8Buf;

    impl<'de> Visitor<'de> for U8Buf {
        type Value = Vec<u8>;

        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("byte array (Uint8Array)")
        }

        fn visit_byte_buf<E: Error>(self, v: Vec<u8>) -> Result<Vec<u8>, E> {
            Ok(v)
        }

        fn visit_bytes<E: Error>(self, v: &[u8]) -> Result<Vec<u8>, E> {
            Ok(v.to_vec())
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<u8>, A::Error> {
            let mut out = Vec::with_capacity(seq.size_hint().unwrap_or(0));
            while let Some(b) = seq.next_element::<u8>()? {
                out.push(b);
            }
            Ok(out)
        }
    }
}

/// JS 侧 chunk 数据投影(与 `Chunk` 同构,定长数组字段扁平为 Vec)。
///
/// serde-wasm-bindgen 将 `Vec<u8>` 序列化为 `Uint8Array`,
/// `Vec<u16>` 序列化为 JS number 数组。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkJs {
    pub cx: u16,
    pub cy: u16,
    #[serde(with = "bytes_u8")]
    pub terrain: Vec<u8>,
    #[serde(with = "bytes_u8")]
    pub feature: Vec<u8>,
    #[serde(with = "bytes_u8")]
    pub level: Vec<u8>,
    #[serde(with = "bytes_u8")]
    pub resource: Vec<u8>,
    pub region: Vec<u16>,
    #[serde(with = "bytes_u8")]
    pub elevation: Vec<u8>,
    #[serde(with = "bytes_u8")]
    pub flags: Vec<u8>,
}

/// ChunkJs <-> Chunk 转换与入参校验错误。
#[derive(Debug, thiserror::Error)]
pub enum WasmChunkError {
    #[error("field {field} length mismatch: expected {expected}, got {actual}")]
    FieldLength {
        field: &'static str,
        expected: usize,
        actual: usize,
    },

    #[error(transparent)]
    Format(#[from] FormatError),

    #[error("serde error: {0}")]
    Serde(String),
}

/// `Chunk` -> JS 投影结构(零语义变换,仅容器形态变化)。
pub fn chunk_to_js(chunk: &Chunk) -> ChunkJs {
    ChunkJs {
        cx: chunk.coord.cx,
        cy: chunk.coord.cy,
        terrain: chunk.terrain.to_vec(),
        feature: chunk.feature.to_vec(),
        level: chunk.level.to_vec(),
        resource: chunk.resource.to_vec(),
        region: chunk.region.to_vec(),
        elevation: chunk.elevation.to_vec(),
        flags: chunk.flags.to_vec(),
    }
}

/// JS 投影结构 -> `Chunk`,逐字段校验长度必须恰为 `TILES_PER_CHUNK`。
pub fn chunk_from_js(data: ChunkJs) -> Result<Box<Chunk>, WasmChunkError> {
    fn check(field: &'static str, actual: usize) -> Result<(), WasmChunkError> {
        if actual != TILES_PER_CHUNK {
            return Err(WasmChunkError::FieldLength {
                field,
                expected: TILES_PER_CHUNK,
                actual,
            });
        }
        Ok(())
    }

    check("terrain", data.terrain.len())?;
    check("feature", data.feature.len())?;
    check("level", data.level.len())?;
    check("resource", data.resource.len())?;
    check("region", data.region.len())?;
    check("elevation", data.elevation.len())?;
    check("flags", data.flags.len())?;

    let to_arr_u8 =
        |v: Vec<u8>, field: &'static str| -> Result<[u8; TILES_PER_CHUNK], WasmChunkError> {
            v.try_into().map_err(|_| WasmChunkError::FieldLength {
                field,
                expected: TILES_PER_CHUNK,
                actual: TILES_PER_CHUNK + 1,
            })
        };
    let to_arr_u16 =
        |v: Vec<u16>, field: &'static str| -> Result<[u16; TILES_PER_CHUNK], WasmChunkError> {
            v.try_into().map_err(|_| WasmChunkError::FieldLength {
                field,
                expected: TILES_PER_CHUNK,
                actual: TILES_PER_CHUNK + 1,
            })
        };

    Ok(Box::new(Chunk {
        coord: ChunkCoord {
            cx: data.cx,
            cy: data.cy,
        },
        terrain: to_arr_u8(data.terrain, "terrain")?,
        feature: to_arr_u8(data.feature, "feature")?,
        level: to_arr_u8(data.level, "level")?,
        resource: to_arr_u8(data.resource, "resource")?,
        region: to_arr_u16(data.region, "region")?,
        elevation: to_arr_u8(data.elevation, "elevation")?,
        flags: to_arr_u8(data.flags, "flags")?,
    }))
}

/// 解码 chunk 二进制(完整文件字节) -> JS 对象。
#[wasm_bindgen]
pub fn wasm_decode_chunk(bytes: &[u8]) -> Result<JsValue, JsError> {
    let chunk = codec::decode(bytes).map_err(|e| JsError::new(&e.to_string()))?;
    let data = chunk_to_js(&chunk);
    serde_wasm_bindgen::to_value(&data).map_err(|e| WasmChunkError::Serde(e.to_string()).into())
}

/// 编码 JS 对象(与 wasm_decode_chunk 输出同构) -> chunk 二进制。
#[wasm_bindgen]
pub fn wasm_encode_chunk(data: &JsValue) -> Result<Vec<u8>, JsError> {
    let js: ChunkJs = serde_wasm_bindgen::from_value(data.clone())
        .map_err(|e| JsError::new(&WasmChunkError::Serde(e.to_string()).to_string()))?;
    let chunk = chunk_from_js(js)?;
    codec::encode(&chunk).map_err(|e| JsError::new(&e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造确定性伪随机填充的测试 chunk。
    fn make_test_chunk(cx: u16, cy: u16) -> Box<Chunk> {
        let mut chunk = Chunk::new(ChunkCoord { cx, cy });
        let mut state: u64 = 0x1234_5678_9ABC_DEF0;
        let next = |state: &mut u64| -> u8 {
            *state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((*state >> 33) & 0xFF) as u8
        };
        for i in 0..TILES_PER_CHUNK {
            chunk.terrain[i] = next(&mut state) % 8;
            chunk.feature[i] = next(&mut state);
            chunk.level[i] = next(&mut state);
            chunk.resource[i] = next(&mut state);
            chunk.region[i] = u16::from(next(&mut state)) * 7;
            chunk.elevation[i] = next(&mut state);
            chunk.flags[i] = next(&mut state) & 0x01;
        }
        chunk
    }

    #[test]
    fn wasm_decode_encode_round_trip() {
        let original = make_test_chunk(5, 9);
        let bytes = codec::encode(&original).expect("encode");

        // 解码路径:字节 -> Chunk -> JS 投影。
        let decoded = codec::decode(&bytes).expect("decode");
        let js = chunk_to_js(&decoded);
        assert_eq!(js.cx, 5);
        assert_eq!(js.cy, 9);
        assert_eq!(js.terrain.len(), TILES_PER_CHUNK);
        assert_eq!(js.region.len(), TILES_PER_CHUNK);

        // serde 投影层往返(验证 Serialize/Deserialize 实现本身)。
        let json = serde_json::to_string(&js).expect("serde serialize");
        let js2: ChunkJs = serde_json::from_str(&json).expect("serde deserialize");
        assert_eq!(js, js2);

        // 编码路径:JS 投影 -> Chunk -> 字节,与原始字节逐位一致。
        let rechunk = chunk_from_js(js2).expect("chunk_from_js");
        assert_eq!(*rechunk, *original);
        let rebytes = codec::encode(&rechunk).expect("re-encode");
        assert_eq!(rebytes, bytes);
    }

    #[test]
    fn chunk_from_js_rejects_bad_length() {
        let chunk = make_test_chunk(0, 0);
        let mut js = chunk_to_js(&chunk);
        js.terrain.pop();
        let err = chunk_from_js(js).unwrap_err();
        assert!(matches!(
            err,
            WasmChunkError::FieldLength {
                field: "terrain",
                expected: TILES_PER_CHUNK,
                ..
            }
        ));
    }
}
