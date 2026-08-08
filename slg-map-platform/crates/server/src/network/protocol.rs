//! 消息协议编解码与消息处理(M5 详细设计 §10.3/§10.4)。
//!
//! 帧格式与 M4 §5.1 一字不差:`[ message_type: u8 ][ payload_length: u16 LE ][ payload ]`。
//! 消息类型表见 §10.4(与 M4 Protocol.ts 的 MSG 常量一致)。
//!
//! 服务端定义的 payload 布局(M4 客户端对 ChunkUpdate 忽略未知类型、
//! MoveResult 透传原始 payload,布局以本文件为准):
//! - MapInfo:    width u16 LE, height u16 LE, chunks_x u16 LE, chunks_y u16 LE
//! - ChunkData:  完整 map-core chunk 二进制(16B header + zstd payload),直接转发
//! - MoveResult: [ success: u8 ][ count: u16 LE ][ (x u16 LE, y u16 LE) * count ]
//! - ChunkUpdate:[ cx: u16 LE ][ cy: u16 LE ][ tile_data ],
//!   tile_data = [ (local_x: u8, local_y: u8, owner: u32 LE) * n ]
//! - EntityData: JSON 序列化 Entity[](UTF-8,与 entities.json 同 schema)
//! - AttackCity: x u16 LE, y u16 LE, attack_power u32 LE(M7 城池攻击)
//! - CityCaptureResult: entity_id u32 LE, result u8, hp u32 LE, garrison u32 LE,
//!   owner u16 LE(M7;result: 0=Captured, 1=Defended, 2=AlreadyOwned,
//!   3=DestroyedAndCapped, 4=NotCity)
//! - Pong:       timestamp u64 LE

use std::sync::Arc;

use tokio::sync::RwLock;

use crate::error::ServerError;
use crate::state::chunk_cache::ChunkCache;
use crate::state::game_state::{GameCommand, GameState};
use crate::state::player::Player;
use map_core::gen::terrain::{is_walkable_terrain, TERRAIN_RIVER, TERRAIN_SEA};
use map_core::CHUNK_SIZE;

/// 消息类型(§10.4 协议表)。
pub const MSG_CONNECT: u8 = 0x01;
pub const MSG_REQUEST_CHUNK: u8 = 0x02;
pub const MSG_MOVE_COMMAND: u8 = 0x03;
pub const MSG_OCCUPY: u8 = 0x04;
pub const MSG_ATTACK_CITY: u8 = 0x05;
pub const MSG_MAP_INFO: u8 = 0x10;
pub const MSG_CHUNK_DATA: u8 = 0x11;
pub const MSG_MOVE_RESULT: u8 = 0x12;
pub const MSG_CHUNK_UPDATE: u8 = 0x13;
pub const MSG_ENTITY_DATA: u8 = 0x14;
pub const MSG_CITY_CAPTURE_RESULT: u8 = 0x15;
pub const MSG_PING: u8 = 0xFE;
pub const MSG_PONG: u8 = 0xFF;

/// 单帧最大 payload(u16 LE 上限)。
pub const MAX_PAYLOAD: usize = u16::MAX as usize;

/// 帧头长度(type u8 + 长度 u16)。
pub const FRAME_HEADER_LEN: usize = 3;

/// MoveResult 路径最大步数(受单帧 payload 上限约束)。
pub const MAX_PATH_STEPS: usize = (MAX_PAYLOAD - 3) / 4;

/// 客户端上行消息(§10.4)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientMessage {
    Connect { player_id: u32 },
    RequestChunk { cx: u16, cy: u16 },
    MoveCommand { target_x: u16, target_y: u16 },
    Occupy { x: u16, y: u16 },
    AttackCity { x: u16, y: u16, attack_power: u32 },
    Ping { timestamp: u64 },
}

/// 服务端下行消息(§10.4)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerMessage {
    /// 连接后首条消息:地图元数据。
    /// M6: factions 摘要(id/name/color)附加在 MapInfo 末尾。
    /// 格式:factions_count(u16 LE) + [id(u16 LE), name_len(u16 LE), name(bytes), r(u8), g(u8), b(u8)] * N
    MapInfo {
        width: u16,
        height: u16,
        chunks_x: u16,
        chunks_y: u16,
        factions: Vec<FactionSummary>,
    },
    /// 完整 map-core chunk 二进制(服务端从 ChunkCache 直接转发,不重新编码)。
    ChunkData(Vec<u8>),
    /// 行军路径结果:success + 步进序列(不含起点)。
    MoveResult {
        success: bool,
        path: Vec<(u16, u16)>,
    },
    /// 占地等引起的 tile 增量(布局见模块头)。
    ChunkUpdate {
        cx: u16,
        cy: u16,
        tile_data: Vec<u8>,
    },
    /// JSON 序列化 Entity[] 的 UTF-8 字节(§10.4)。
    EntityData(Vec<u8>),
    /// M7 城池攻击结果:result 码见模块头(0=Captured, 1=Defended, 2=AlreadyOwned,
    /// 3=DestroyedAndCapped, 4=NotCity);hp/garrison/owner 为结算后的城池状态。
    CityCaptureResult {
        entity_id: u32,
        result: u8,
        hp: u32,
        garrison: u32,
        owner: u16,
    },
    /// 心跳响应:回显客户端时间戳。
    Pong { timestamp: u64 },
}

/// 势力摘要(M6 MapInfo 附加数据)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactionSummary {
    pub id: u16,
    pub name: String,
    pub color: [u8; 3],
}

// ---------------------------------------------------------------- 编码

/// 编码一帧:type + 长度(u16 LE) + payload。超长返回 ProtocolError。
pub fn encode_frame(msg_type: u8, payload: &[u8]) -> Result<Vec<u8>, ServerError> {
    if payload.len() > MAX_PAYLOAD {
        return Err(ServerError::ProtocolError(format!(
            "payload too large: {} > {MAX_PAYLOAD}",
            payload.len()
        )));
    }
    let mut out = Vec::with_capacity(FRAME_HEADER_LEN + payload.len());
    out.push(msg_type);
    out.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

/// 编码客户端上行消息。
///
/// 生产环境的客户端是 M4 TypeScript(apps/client);此编码供服务端
/// 集成测试与协议往返验证使用,布局与 M4 Protocol.ts encode* 一致。
pub fn encode_client_message(msg: &ClientMessage) -> Result<Vec<u8>, ServerError> {
    match msg {
        ClientMessage::Connect { player_id } => encode_frame(MSG_CONNECT, &player_id.to_le_bytes()),
        ClientMessage::RequestChunk { cx, cy } => {
            let mut p = Vec::with_capacity(4);
            p.extend_from_slice(&cx.to_le_bytes());
            p.extend_from_slice(&cy.to_le_bytes());
            encode_frame(MSG_REQUEST_CHUNK, &p)
        }
        ClientMessage::MoveCommand { target_x, target_y } => {
            let mut p = Vec::with_capacity(4);
            p.extend_from_slice(&target_x.to_le_bytes());
            p.extend_from_slice(&target_y.to_le_bytes());
            encode_frame(MSG_MOVE_COMMAND, &p)
        }
        ClientMessage::Occupy { x, y } => {
            let mut p = Vec::with_capacity(4);
            p.extend_from_slice(&x.to_le_bytes());
            p.extend_from_slice(&y.to_le_bytes());
            encode_frame(MSG_OCCUPY, &p)
        }
        ClientMessage::AttackCity { x, y, attack_power } => {
            let mut p = Vec::with_capacity(8);
            p.extend_from_slice(&x.to_le_bytes());
            p.extend_from_slice(&y.to_le_bytes());
            p.extend_from_slice(&attack_power.to_le_bytes());
            encode_frame(MSG_ATTACK_CITY, &p)
        }
        ClientMessage::Ping { timestamp } => encode_frame(MSG_PING, &timestamp.to_le_bytes()),
    }
}

/// 编码服务端下行消息为帧。
pub fn encode_server_message(msg: &ServerMessage) -> Result<Vec<u8>, ServerError> {
    match msg {
        ServerMessage::MapInfo {
            width,
            height,
            chunks_x,
            chunks_y,
            factions,
        } => {
            // 8 bytes base + 2 bytes count + per-faction: 2+2+name_len+3
            let factions_size: usize = factions.iter().map(|f| 7 + f.name.len()).sum();
            let mut p = Vec::with_capacity(10 + factions_size);
            for v in [width, height, chunks_x, chunks_y] {
                p.extend_from_slice(&v.to_le_bytes());
            }
            p.extend_from_slice(&(factions.len() as u16).to_le_bytes());
            for f in factions {
                p.extend_from_slice(&f.id.to_le_bytes());
                let name_bytes = f.name.as_bytes();
                p.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
                p.extend_from_slice(name_bytes);
                p.extend_from_slice(&f.color);
            }
            encode_frame(MSG_MAP_INFO, &p)
        }
        ServerMessage::ChunkData(bytes) => encode_frame(MSG_CHUNK_DATA, bytes),
        ServerMessage::MoveResult { success, path } => {
            if path.len() > MAX_PATH_STEPS {
                return Err(ServerError::ProtocolError(format!(
                    "MoveResult path too long: {} > {MAX_PATH_STEPS}",
                    path.len()
                )));
            }
            let mut p = Vec::with_capacity(3 + 4 * path.len());
            p.push(u8::from(*success));
            p.extend_from_slice(&(path.len() as u16).to_le_bytes());
            for (x, y) in path {
                p.extend_from_slice(&x.to_le_bytes());
                p.extend_from_slice(&y.to_le_bytes());
            }
            encode_frame(MSG_MOVE_RESULT, &p)
        }
        ServerMessage::ChunkUpdate { cx, cy, tile_data } => {
            let mut p = Vec::with_capacity(4 + tile_data.len());
            p.extend_from_slice(&cx.to_le_bytes());
            p.extend_from_slice(&cy.to_le_bytes());
            p.extend_from_slice(tile_data);
            encode_frame(MSG_CHUNK_UPDATE, &p)
        }
        ServerMessage::EntityData(json) => encode_frame(MSG_ENTITY_DATA, json),
        ServerMessage::CityCaptureResult {
            entity_id,
            result,
            hp,
            garrison,
            owner,
        } => {
            let mut p = Vec::with_capacity(15);
            p.extend_from_slice(&entity_id.to_le_bytes());
            p.push(*result);
            p.extend_from_slice(&hp.to_le_bytes());
            p.extend_from_slice(&garrison.to_le_bytes());
            p.extend_from_slice(&owner.to_le_bytes());
            encode_frame(MSG_CITY_CAPTURE_RESULT, &p)
        }
        ServerMessage::Pong { timestamp } => encode_frame(MSG_PONG, &timestamp.to_le_bytes()),
    }
}

// ---------------------------------------------------------------- 解码

/// 从字节流起点解析尽可能多的完整帧(§5.1,与 M4 parseFrames 同语义)。
/// 返回 (帧列表 (type, payload), 消耗字节数);剩余字节由调用方缓冲。
pub fn parse_frames(buf: &[u8]) -> (Vec<(u8, &[u8])>, usize) {
    let mut frames = Vec::new();
    let mut off = 0usize;
    while buf.len() - off >= FRAME_HEADER_LEN {
        let msg_type = buf[off];
        let len = usize::from(u16::from_le_bytes([buf[off + 1], buf[off + 2]]));
        if buf.len() - off < FRAME_HEADER_LEN + len {
            break;
        }
        frames.push((
            msg_type,
            &buf[off + FRAME_HEADER_LEN..off + FRAME_HEADER_LEN + len],
        ));
        off += FRAME_HEADER_LEN + len;
    }
    (frames, off)
}

/// 解码客户端上行帧;长度不足/未知类型返回 ProtocolError。
pub fn decode_client_message(msg_type: u8, payload: &[u8]) -> Result<ClientMessage, ServerError> {
    match msg_type {
        MSG_CONNECT => {
            require_len(payload, 4, "Connect")?;
            Ok(ClientMessage::Connect {
                player_id: u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]),
            })
        }
        MSG_REQUEST_CHUNK => {
            require_len(payload, 4, "RequestChunk")?;
            Ok(ClientMessage::RequestChunk {
                cx: u16::from_le_bytes([payload[0], payload[1]]),
                cy: u16::from_le_bytes([payload[2], payload[3]]),
            })
        }
        MSG_MOVE_COMMAND => {
            require_len(payload, 4, "MoveCommand")?;
            Ok(ClientMessage::MoveCommand {
                target_x: u16::from_le_bytes([payload[0], payload[1]]),
                target_y: u16::from_le_bytes([payload[2], payload[3]]),
            })
        }
        MSG_OCCUPY => {
            require_len(payload, 4, "Occupy")?;
            Ok(ClientMessage::Occupy {
                x: u16::from_le_bytes([payload[0], payload[1]]),
                y: u16::from_le_bytes([payload[2], payload[3]]),
            })
        }
        MSG_ATTACK_CITY => {
            require_len(payload, 8, "AttackCity")?;
            Ok(ClientMessage::AttackCity {
                x: u16::from_le_bytes([payload[0], payload[1]]),
                y: u16::from_le_bytes([payload[2], payload[3]]),
                attack_power: u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]),
            })
        }
        MSG_PING => {
            require_len(payload, 8, "Ping")?;
            Ok(ClientMessage::Ping {
                timestamp: u64::from_le_bytes(payload[0..8].try_into().unwrap_or_default()),
            })
        }
        other => Err(ServerError::ProtocolError(format!(
            "unknown message type {other:#04x}"
        ))),
    }
}

fn require_len(payload: &[u8], min: usize, what: &str) -> Result<(), ServerError> {
    if payload.len() < min {
        return Err(ServerError::ProtocolError(format!(
            "{what} payload too short: {} < {min}",
            payload.len()
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------- 消息处理(§10.3)

/// 处理客户端消息:
/// - Connect → 注册玩家(已有玩家则更新其连接绑定),回 MapInfo(§10.4 首条下行);
/// - RequestChunk → ChunkData(map-core 二进制直接转发)+ EntityData(JSON Entity[]);
/// - MoveCommand / Occupy / AttackCity → 加入 pending_commands,由 Tick 处理器消费(§7.2);
///   结果(MoveResult / ChunkUpdate)由 Tick 处理器经连接注册表推送;
/// - Ping → Pong(原样回显时间戳)。
///
/// Move/Occupy 要求先 Connect(M4 客户端流程保证);未注册连接的命令
/// 记警告并丢弃(无玩家身份可用)。
pub async fn handle_message(
    msg: ClientMessage,
    state: &Arc<RwLock<GameState>>,
    chunk_cache: &Arc<ChunkCache>,
    connection_id: u64,
) -> Vec<ServerMessage> {
    match msg {
        ClientMessage::Connect { player_id } => {
            let m = chunk_cache.manifest();
            let spawn = find_spawn_tile(chunk_cache);
            let mut s = state.write().await;
            let player = s.players.entry(player_id).or_insert_with(|| {
                Player::new(player_id, format!("player_{player_id}"), spawn.0, spawn.1)
            });
            player.connection_id = Some(connection_id);
            // AOI 初始锚点(§12,T5):初始视野由客户端自行 RequestChunk
            // (M4 流程),AOI 只在 chunk 变化时做增量推送。
            player.last_aoi_chunk = Some((player.x / CHUNK_SIZE, player.y / CHUNK_SIZE));
            let needs_faction = player.faction_id == 0;
            // M6 修复(审查报告问题 #6):无势力玩家连接时自动分配势力——
            // 取人数最少的势力(并列取 id 最小),并登记到 FactionState.players。
            if needs_faction && !s.factions.is_empty() {
                let target = s
                    .factions
                    .values()
                    .min_by(|a, b| a.players.len().cmp(&b.players.len()).then(a.id.cmp(&b.id)))
                    .map(|f| f.id);
                if let Some(fid) = target {
                    if let Some(p) = s.players.get_mut(&player_id) {
                        p.faction_id = fid;
                    }
                    if let Some(faction) = s.factions.get_mut(&fid) {
                        faction.players.push(player_id);
                    }
                    tracing::info!("player {player_id} assigned to faction {fid}");
                }
            }
            drop(s);
            tracing::info!("player {player_id} connected (conn {connection_id})");
            let factions: Vec<FactionSummary> = chunk_cache
                .factions()
                .iter()
                .map(|f| FactionSummary {
                    id: f.id,
                    name: f.name.clone(),
                    color: f.color,
                })
                .collect();
            vec![ServerMessage::MapInfo {
                width: m.width,
                height: m.height,
                chunks_x: m.chunks_x,
                chunks_y: m.chunks_y,
                factions,
            }]
        }
        ClientMessage::RequestChunk { cx, cy } => {
            let Some(bytes) = chunk_cache.get_chunk_bytes(cx, cy) else {
                tracing::warn!("RequestChunk for unknown chunk ({cx}, {cy})");
                return Vec::new();
            };
            let entities = chunk_cache.get_entities_in_chunk(cx, cy);
            match serde_json::to_vec(&entities) {
                Ok(json) => vec![
                    ServerMessage::ChunkData(bytes.to_vec()),
                    ServerMessage::EntityData(json),
                ],
                Err(e) => {
                    tracing::error!("serialize entities for chunk ({cx}, {cy}) failed: {e}");
                    Vec::new()
                }
            }
        }
        ClientMessage::MoveCommand { target_x, target_y } => {
            if let Some(player_id) = player_of_connection(state, connection_id).await {
                state
                    .write()
                    .await
                    .pending_commands
                    .push(GameCommand::Move {
                        player_id,
                        target_x,
                        target_y,
                    });
            } else {
                tracing::warn!("MoveCommand from unregistered connection {connection_id}");
            }
            Vec::new()
        }
        ClientMessage::Occupy { x, y } => {
            if let Some(player_id) = player_of_connection(state, connection_id).await {
                state
                    .write()
                    .await
                    .pending_commands
                    .push(GameCommand::Occupy { player_id, x, y });
            } else {
                tracing::warn!("Occupy from unregistered connection {connection_id}");
            }
            Vec::new()
        }
        ClientMessage::AttackCity { x, y, attack_power } => {
            if let Some(player_id) = player_of_connection(state, connection_id).await {
                state
                    .write()
                    .await
                    .pending_commands
                    .push(GameCommand::AttackCity {
                        player_id,
                        x,
                        y,
                        attack_power,
                    });
            } else {
                tracing::warn!("AttackCity from unregistered connection {connection_id}");
            }
            Vec::new()
        }
        ClientMessage::Ping { timestamp } => vec![ServerMessage::Pong { timestamp }],
    }
}

/// 按 connection_id 反查玩家 id(一个连接至多绑定一个玩家)。
async fn player_of_connection(state: &Arc<RwLock<GameState>>, connection_id: u64) -> Option<u32> {
    let s = state.read().await;
    s.players
        .values()
        .find(|p| p.connection_id == Some(connection_id))
        .map(|p| p.id)
}

/// 新玩家出生点:行优先扫描第一个可通行且非河/海的 tile。
/// 全图无合法 tile 时退回 (0, 0)(理论不可达,合法 runtime 必有平原)。
fn find_spawn_tile(chunk_cache: &ChunkCache) -> (u16, u16) {
    let m = chunk_cache.manifest();
    for y in 0..m.height {
        for x in 0..m.width {
            let walkable = chunk_cache.get_flags(x, y) & 0x01 != 0;
            let terrain = chunk_cache.get_terrain(x, y);
            if walkable
                && !matches!(terrain, TERRAIN_RIVER | TERRAIN_SEA)
                && is_walkable_terrain(terrain)
            {
                return (x, y);
            }
        }
    }
    (0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::game_state::GameState;
    use crate::testutil::{build_runtime, build_runtime_with_entities};
    use map_core::{Entity, EntityKind};
    use std::collections::BTreeMap;

    fn test_entity(id: u32, x: u16, y: u16) -> Entity {
        Entity {
            id,
            kind: EntityKind::Resource,
            x,
            y,
            footprint: vec![(0, 0)],
            owner: 0,
            props: BTreeMap::new(),
        }
    }

    /// 帧编码 → parse_frames 往返:类型与 payload 不变。
    #[test]
    fn frame_round_trip() {
        let msgs = vec![
            ServerMessage::MapInfo {
                width: 2048,
                height: 1536,
                chunks_x: 32,
                chunks_y: 24,
                factions: vec![],
            },
            ServerMessage::ChunkData(vec![1, 2, 3, 4]),
            ServerMessage::MoveResult {
                success: true,
                path: vec![(1, 2), (3, 4)],
            },
            ServerMessage::ChunkUpdate {
                cx: 1,
                cy: 2,
                tile_data: vec![9; 7],
            },
            ServerMessage::EntityData(b"[]".to_vec()),
            ServerMessage::CityCaptureResult {
                entity_id: 7,
                result: 0,
                hp: 800,
                garrison: 50,
                owner: 2,
            },
            ServerMessage::Pong {
                timestamp: 0xDEAD_BEEF,
            },
        ];
        for msg in &msgs {
            let bytes = encode_server_message(msg).expect("encode");
            let (frames, consumed) = parse_frames(&bytes);
            assert_eq!(frames.len(), 1);
            assert_eq!(consumed, bytes.len());
        }
    }

    /// 客户端消息编码 → 解码往返。
    #[test]
    fn client_message_round_trip() {
        let msgs = vec![
            ClientMessage::Connect { player_id: 42 },
            ClientMessage::RequestChunk { cx: 3, cy: 4 },
            ClientMessage::MoveCommand {
                target_x: 100,
                target_y: 200,
            },
            ClientMessage::Occupy { x: 5, y: 6 },
            ClientMessage::AttackCity {
                x: 100,
                y: 200,
                attack_power: 3000,
            },
            ClientMessage::Ping {
                timestamp: 123_456_789,
            },
        ];
        for msg in msgs {
            let bytes = encode_client_message(&msg).expect("encode");
            let (frames, consumed) = parse_frames(&bytes);
            assert_eq!(frames.len(), 1);
            assert_eq!(consumed, bytes.len());
            assert_eq!(
                decode_client_message(frames[0].0, frames[0].1).expect("decode"),
                msg
            );
        }
    }

    /// 多帧粘包 + 半帧残留:只消耗完整帧。
    #[test]
    fn parse_frames_multi_and_partial() {
        let mut buf = Vec::new();
        buf.extend_from_slice(
            &encode_client_message(&ClientMessage::Ping { timestamp: 1 }).unwrap(),
        );
        buf.extend_from_slice(
            &encode_client_message(&ClientMessage::Occupy { x: 2, y: 3 }).unwrap(),
        );
        buf.extend_from_slice(&[MSG_PING, 8, 0, 9, 9]); // 半帧(len=8 但只剩 2 字节)
        let (frames, consumed) = parse_frames(&buf);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].0, MSG_PING);
        assert_eq!(frames[1].0, MSG_OCCUPY);
        assert_eq!(consumed, buf.len() - 5);
    }

    /// payload 长度校验:过短/未知类型报错。
    #[test]
    fn decode_errors() {
        assert!(decode_client_message(MSG_CONNECT, &[1, 2]).is_err());
        assert!(decode_client_message(MSG_PING, &[0; 7]).is_err());
        assert!(decode_client_message(0x77, &[0; 4]).is_err());
    }

    /// payload 超 u16 上限拒绝编码。
    #[test]
    fn encode_oversized_rejected() {
        let big = vec![0u8; MAX_PAYLOAD + 1];
        assert!(encode_frame(MSG_CHUNK_DATA, &big).is_err());
        let long_path = vec![(0u16, 0u16); MAX_PATH_STEPS + 1];
        assert!(encode_server_message(&ServerMessage::MoveResult {
            success: true,
            path: long_path
        })
        .is_err());
    }

    /// MoveResult 布局:[success u8][count u16 LE][steps]。
    #[test]
    fn move_result_payload_layout() {
        let bytes = encode_server_message(&ServerMessage::MoveResult {
            success: true,
            path: vec![(1, 2), (3, 4)],
        })
        .expect("encode");
        let (frames, _) = parse_frames(&bytes);
        let p = frames[0].1;
        assert_eq!(p[0], 1);
        assert_eq!(u16::from_le_bytes([p[1], p[2]]), 2);
        assert_eq!(u16::from_le_bytes([p[3], p[4]]), 1);
        assert_eq!(u16::from_le_bytes([p[5], p[6]]), 2);
        assert_eq!(u16::from_le_bytes([p[7], p[8]]), 3);
    }

    /// M7: AttackCity payload 布局(x u16 LE, y u16 LE, attack_power u32 LE)。
    #[test]
    fn attack_city_payload_layout() {
        let bytes = encode_client_message(&ClientMessage::AttackCity {
            x: 100,
            y: 200,
            attack_power: 3000,
        })
        .expect("encode");
        let (frames, _) = parse_frames(&bytes);
        assert_eq!(frames[0].0, MSG_ATTACK_CITY);
        let p = frames[0].1;
        assert_eq!(p.len(), 8);
        assert_eq!(u16::from_le_bytes([p[0], p[1]]), 100);
        assert_eq!(u16::from_le_bytes([p[2], p[3]]), 200);
        assert_eq!(u32::from_le_bytes([p[4], p[5], p[6], p[7]]), 3000);
    }

    /// M7: CityCaptureResult payload 布局(entity_id u32, result u8, hp u32,
    /// garrison u32, owner u16,共 15 字节)。
    #[test]
    fn city_capture_result_payload_layout() {
        let bytes = encode_server_message(&ServerMessage::CityCaptureResult {
            entity_id: 7,
            result: 3,
            hp: 300,
            garrison: 0,
            owner: 2,
        })
        .expect("encode");
        let (frames, _) = parse_frames(&bytes);
        assert_eq!(frames[0].0, MSG_CITY_CAPTURE_RESULT);
        let p = frames[0].1;
        assert_eq!(p.len(), 15);
        assert_eq!(u32::from_le_bytes([p[0], p[1], p[2], p[3]]), 7);
        assert_eq!(p[4], 3);
        assert_eq!(u32::from_le_bytes([p[5], p[6], p[7], p[8]]), 300);
        assert_eq!(u32::from_le_bytes([p[9], p[10], p[11], p[12]]), 0);
        assert_eq!(u16::from_le_bytes([p[13], p[14]]), 2);
    }

    async fn setup() -> (tempfile::TempDir, Arc<RwLock<GameState>>, Arc<ChunkCache>) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cache = Arc::new(build_runtime(tmp.path(), 1, 1, &[]));
        let state = Arc::new(RwLock::new(GameState::new(1, 1)));
        (tmp, state, cache)
    }

    /// Connect 注册玩家并回 MapInfo;重复 Connect 更新连接绑定。
    #[tokio::test]
    async fn handle_connect_registers_and_map_info() {
        let (_tmp, state, cache) = setup().await;
        let resp =
            handle_message(ClientMessage::Connect { player_id: 7 }, &state, &cache, 100).await;
        assert_eq!(resp.len(), 1);
        assert_eq!(
            resp[0],
            ServerMessage::MapInfo {
                width: 64,
                height: 64,
                chunks_x: 1,
                chunks_y: 1,
                factions: vec![],
            }
        );
        assert_eq!(state.read().await.players[&7].connection_id, Some(100));
        // 重连:连接 id 更新。
        handle_message(ClientMessage::Connect { player_id: 7 }, &state, &cache, 200).await;
        assert_eq!(state.read().await.players[&7].connection_id, Some(200));
    }

    /// RequestChunk → ChunkData(与缓存字节一致)+ EntityData(JSON 数组)。
    #[tokio::test]
    async fn handle_request_chunk_returns_chunk_and_entities() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cache = Arc::new(build_runtime_with_entities(
            tmp.path(),
            1,
            1,
            &[],
            vec![test_entity(7, 5, 5)],
        ));
        let state = Arc::new(RwLock::new(GameState::new(1, 1)));
        let resp = handle_message(
            ClientMessage::RequestChunk { cx: 0, cy: 0 },
            &state,
            &cache,
            1,
        )
        .await;
        assert_eq!(resp.len(), 2);
        assert_eq!(
            resp[0],
            ServerMessage::ChunkData(cache.get_chunk_bytes(0, 0).expect("chunk").to_vec())
        );
        let ServerMessage::EntityData(json) = &resp[1] else {
            panic!("expected EntityData");
        };
        let parsed: Vec<Entity> = serde_json::from_slice(json).expect("JSON Entity[]");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, 7);
        // 未知 chunk:静默丢弃(仅告警)。
        let resp = handle_message(
            ClientMessage::RequestChunk { cx: 99, cy: 99 },
            &state,
            &cache,
            1,
        )
        .await;
        assert!(resp.is_empty());
    }

    /// Move/Occupy 命令入队(需先 Connect);未注册连接丢弃。
    #[tokio::test]
    async fn handle_commands_enqueue() {
        let (_tmp, state, cache) = setup().await;
        // 未注册:丢弃。
        handle_message(ClientMessage::Occupy { x: 1, y: 1 }, &state, &cache, 5).await;
        assert!(state.read().await.pending_commands.is_empty());
        // Connect 后入队。
        handle_message(ClientMessage::Connect { player_id: 3 }, &state, &cache, 5).await;
        handle_message(ClientMessage::Occupy { x: 1, y: 2 }, &state, &cache, 5).await;
        handle_message(
            ClientMessage::MoveCommand {
                target_x: 3,
                target_y: 4,
            },
            &state,
            &cache,
            5,
        )
        .await;
        let cmds = &state.read().await.pending_commands;
        assert_eq!(cmds.len(), 2);
        assert_eq!(
            cmds[0],
            GameCommand::Occupy {
                player_id: 3,
                x: 1,
                y: 2
            }
        );
        assert_eq!(
            cmds[1],
            GameCommand::Move {
                player_id: 3,
                target_x: 3,
                target_y: 4
            }
        );
    }

    /// Ping 原样回显时间戳。
    #[tokio::test]
    async fn handle_ping_returns_pong() {
        let (_tmp, state, cache) = setup().await;
        let resp = handle_message(
            ClientMessage::Ping {
                timestamp: 987_654_321,
            },
            &state,
            &cache,
            1,
        )
        .await;
        assert_eq!(
            resp,
            vec![ServerMessage::Pong {
                timestamp: 987_654_321
            }]
        );
    }
}
