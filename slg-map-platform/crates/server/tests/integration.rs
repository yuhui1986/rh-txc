//! 端到端集成测试(M5 详细设计 §13)。

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::sync::{broadcast, RwLock};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use map_core::{Entity, EntityKind};
use server::config::ServerConfig;
use server::network::connection::ConnectionRegistry;
use server::network::protocol::{
    encode_client_message, encode_frame, parse_frames, ClientMessage, MSG_CHUNK_DATA,
    MSG_CHUNK_UPDATE, MSG_ENTITY_DATA, MSG_MAP_INFO, MSG_MOVE_RESULT,
};
use server::network::ws_server::start_ws_server;
use server::state::chunk_cache::ChunkCache;
use server::state::game_state::{GameCommand, GameState};
use server::testutil::{build_runtime, build_runtime_with_entities};
use server::tick::tick_loop::run_tick_loop;

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

// ================================================================ T2 用例

/// §13 用例:tick 计数递增,shutdown 信号可停止循环。
#[tokio::test]
async fn tick_loop_runs() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache = Arc::new(build_runtime(tmp.path(), 1, 1, &[]));
    let state = Arc::new(RwLock::new(GameState::new(1, 1)));
    let config = ServerConfig {
        tick_rate_hz: 100, // 测试用高频 tick
        ..ServerConfig::default()
    };
    let (shutdown, _rx) = broadcast::channel::<()>(1);

    let loop_state = state.clone();
    let loop_cache = cache.clone();
    let loop_shutdown = shutdown.clone();
    let handle = tokio::spawn(async move {
        run_tick_loop(loop_state, loop_cache, &config, None, None, loop_shutdown).await;
    });

    // 等待 tick 计数增长(上限 2s,100Hz 下绰绰有余)。
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        if state.read().await.tick >= 5 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "tick loop 未在时限内心跳"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let _ = shutdown.send(());
    tokio::time::timeout(Duration::from_secs(2), handle)
        .await
        .expect("tick loop 未在时限内退出")
        .expect("tick loop 任务 panic");
    assert!(state.read().await.tick >= 5);
}

/// 命令经 tick 处理:占地在下一 tick 生效(DoD:占地命令在 tick 中处理)。
#[tokio::test]
async fn tick_loop_processes_occupy_command() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache = Arc::new(build_runtime(tmp.path(), 1, 1, &[]));
    let state = Arc::new(RwLock::new(GameState::new(1, 1)));
    let config = ServerConfig {
        tick_rate_hz: 100,
        ..ServerConfig::default()
    };
    let (shutdown, _rx) = broadcast::channel::<()>(1);

    state
        .write()
        .await
        .pending_commands
        .push(GameCommand::Occupy {
            player_id: 1,
            x: 7,
            y: 7,
        });

    let loop_state = state.clone();
    let loop_cache = cache.clone();
    let loop_shutdown = shutdown.clone();
    let handle = tokio::spawn(async move {
        run_tick_loop(loop_state, loop_cache, &config, None, None, loop_shutdown).await;
    });

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        if state.read().await.occupations.get_owner(7, 7) == 1 {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "占地未在时限内生效");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let _ = shutdown.send(());
    tokio::time::timeout(Duration::from_secs(2), handle)
        .await
        .expect("shutdown")
        .expect("join");
}

/// 行军每 tick 一步(DoD):Move 命令后玩家逐格移动至目标。
#[tokio::test]
async fn tick_loop_moves_player_step_by_step() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache = Arc::new(build_runtime(tmp.path(), 2, 1, &[]));
    let state = Arc::new(RwLock::new(GameState::new(2, 1)));
    state
        .write()
        .await
        .players
        .insert(1, server::state::player::Player::new(1, "p1", 0, 0));
    state
        .write()
        .await
        .pending_commands
        .push(GameCommand::Move {
            player_id: 1,
            target_x: 10,
            target_y: 0,
        });
    let config = ServerConfig {
        tick_rate_hz: 100,
        ..ServerConfig::default()
    };
    let (shutdown, _rx) = broadcast::channel::<()>(1);

    let loop_state = state.clone();
    let loop_cache = cache.clone();
    let loop_shutdown = shutdown.clone();
    let handle = tokio::spawn(async move {
        run_tick_loop(loop_state, loop_cache, &config, None, None, loop_shutdown).await;
    });

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    let mut saw_intermediate = false;
    loop {
        let s = state.read().await;
        let x = s.players[&1].x;
        if x > 0 && x < 10 {
            saw_intermediate = true;
        }
        if x == 10 {
            break;
        }
        drop(s);
        assert!(tokio::time::Instant::now() < deadline, "行军未在时限内到达");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    let _ = shutdown.send(());
    tokio::time::timeout(Duration::from_secs(2), handle)
        .await
        .expect("shutdown")
        .expect("join");
    assert!(saw_intermediate, "应观察到逐格移动的中间位置");
    let s = state.read().await;
    assert_eq!((s.players[&1].x, s.players[&1].y), (10, 0));
    assert!(!s.players[&1].is_moving());
}

// ================================================================ T3 用例

/// 测试服务器:ephemeral 端口 WS + 100Hz tick 循环(带连接注册表)。
struct TestServer {
    addr: std::net::SocketAddr,
    state: Arc<RwLock<GameState>>,
    cache: Arc<ChunkCache>,
}

async fn spawn_test_server(
    chunks_x: u16,
    chunks_y: u16,
    entities: Vec<Entity>,
) -> (tempfile::TempDir, TestServer) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache = Arc::new(build_runtime_with_entities(
        tmp.path(),
        chunks_x,
        chunks_y,
        &[],
        entities,
    ));
    let state = Arc::new(RwLock::new(GameState::new(chunks_x, chunks_y)));
    let registry = Arc::new(ConnectionRegistry::new());
    let config = ServerConfig {
        listen_addr: "127.0.0.1:0".into(),
        tick_rate_hz: 100, // 测试用高频 tick,命令尽快生效
        ..ServerConfig::default()
    };
    let (shutdown, _rx) = broadcast::channel::<()>(1);
    let addr = start_ws_server(
        &config,
        state.clone(),
        cache.clone(),
        registry.clone(),
        shutdown.clone(),
    )
    .await
    .expect("start ws server");

    let (s, c, cfg, sd) = (
        state.clone(),
        cache.clone(),
        config.clone(),
        shutdown.clone(),
    );
    tokio::spawn(async move { run_tick_loop(s, c, &cfg, Some(registry), None, sd).await });

    (tmp, TestServer { addr, state, cache })
}

async fn ws_connect(addr: std::net::SocketAddr) -> WsStream {
    let url = format!("ws://{addr}");
    let (ws, _resp) = tokio_tungstenite::connect_async(&url)
        .await
        .expect("ws connect");
    ws
}

async fn send_msg(ws: &mut WsStream, msg: &ClientMessage) {
    let bytes = encode_client_message(msg).expect("encode client message");
    ws.send(Message::Binary(bytes)).await.expect("send frame");
}

/// 读取帧直到出现指定类型;未命中的完整帧保留在 buf 中(保持顺序语义)。
async fn read_frame_of_type(ws: &mut WsStream, buf: &mut Vec<u8>, wanted: u8) -> Vec<u8> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let mut found: Option<Vec<u8>> = None;
        let mut kept: Vec<u8> = Vec::new();
        let (frames, consumed) = parse_frames(buf);
        for (t, payload) in frames {
            if t == wanted && found.is_none() {
                found = Some(payload.to_vec());
            } else {
                kept.extend_from_slice(&encode_frame(t, payload).expect("re-encode"));
            }
        }
        kept.extend_from_slice(&buf[consumed..]);
        *buf = kept;
        if let Some(p) = found {
            return p;
        }
        let now = tokio::time::Instant::now();
        assert!(now < deadline, "等待帧 {wanted:#04x} 超时");
        let msg = tokio::time::timeout(deadline - now, ws.next())
            .await
            .expect("ws 消息超时")
            .expect("ws 流已结束")
            .expect("ws 错误");
        match msg {
            Message::Binary(b) => buf.extend_from_slice(&b),
            Message::Close(_) => panic!("服务端关闭了连接"),
            _ => {}
        }
    }
}

/// §13 用例:连接后收到 MapInfo。
#[tokio::test]
async fn ws_connect_and_map_info() {
    let (_tmp, srv) = spawn_test_server(1, 1, Vec::new()).await;
    let mut ws = ws_connect(srv.addr).await;
    let mut buf = Vec::new();

    send_msg(&mut ws, &ClientMessage::Connect { player_id: 1 }).await;
    let payload = read_frame_of_type(&mut ws, &mut buf, MSG_MAP_INFO).await;
    // M6: MapInfo payload = base(8B) + factions_count(u16 LE, 2B) + faction entries
    assert!(
        payload.len() >= 10,
        "MapInfo payload should be at least 10 bytes (8 base + 2 factions_count)"
    );
    let width = u16::from_le_bytes([payload[0], payload[1]]);
    let height = u16::from_le_bytes([payload[2], payload[3]]);
    let chunks_x = u16::from_le_bytes([payload[4], payload[5]]);
    let chunks_y = u16::from_le_bytes([payload[6], payload[7]]);
    assert_eq!((width, height, chunks_x, chunks_y), (64, 64, 1, 1));
    let factions_count = u16::from_le_bytes([payload[8], payload[9]]);
    assert_eq!(factions_count, 0, "test runtime has no factions");

    // 玩家已注册且绑定连接。
    let s = srv.state.read().await;
    assert!(s.players.contains_key(&1));
    assert!(s.players[&1].connection_id.is_some());
}

/// §13 用例:RequestChunk 后收到 ChunkData(map-core 二进制直接转发)
/// 和 EntityData(JSON Entity[],§10.4)。
#[tokio::test]
async fn ws_chunk_and_entity_data() {
    let entity = Entity {
        id: 7,
        kind: EntityKind::Resource,
        x: 5,
        y: 5,
        footprint: vec![(0, 0)],
        owner: 0,
        props: std::collections::BTreeMap::new(),
    };
    let (_tmp, srv) = spawn_test_server(1, 1, vec![entity]).await;
    let mut ws = ws_connect(srv.addr).await;
    let mut buf = Vec::new();

    send_msg(&mut ws, &ClientMessage::Connect { player_id: 1 }).await;
    read_frame_of_type(&mut ws, &mut buf, MSG_MAP_INFO).await;

    send_msg(&mut ws, &ClientMessage::RequestChunk { cx: 0, cy: 0 }).await;

    // ChunkData:payload 与 ChunkCache 原始字节逐字节一致(直接转发,§10.4)。
    let chunk_payload = read_frame_of_type(&mut ws, &mut buf, MSG_CHUNK_DATA).await;
    let expected = srv.cache.get_chunk_bytes(0, 0).expect("chunk (0,0)");
    assert_eq!(
        chunk_payload, expected,
        "ChunkData 必须直接转发 chunk 二进制"
    );
    assert_eq!(&chunk_payload[0..4], b"MAPC", "map-core 魔数");

    // EntityData:JSON Entity[](与 entities.json 同 schema)。
    let entity_payload = read_frame_of_type(&mut ws, &mut buf, MSG_ENTITY_DATA).await;
    let parsed: Vec<Entity> = serde_json::from_slice(&entity_payload).expect("JSON Entity[]");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].id, 7);
    assert_eq!((parsed[0].x, parsed[0].y), (5, 5));
}

/// §13 用例:占地后收到 ChunkUpdate(经 tick 处理推送)。
#[tokio::test]
async fn ws_occupy_and_update() {
    let (_tmp, srv) = spawn_test_server(1, 1, Vec::new()).await;
    let mut ws = ws_connect(srv.addr).await;
    let mut buf = Vec::new();

    send_msg(&mut ws, &ClientMessage::Connect { player_id: 1 }).await;
    read_frame_of_type(&mut ws, &mut buf, MSG_MAP_INFO).await;

    send_msg(&mut ws, &ClientMessage::Occupy { x: 10, y: 12 }).await;
    let payload = read_frame_of_type(&mut ws, &mut buf, MSG_CHUNK_UPDATE).await;

    assert!(payload.len() >= 4 + 6, "cx+cy + 至少一条增量记录");
    let cx = u16::from_le_bytes([payload[0], payload[1]]);
    let cy = u16::from_le_bytes([payload[2], payload[3]]);
    assert_eq!((cx, cy), (0, 0));
    let tile = &payload[4..];
    assert_eq!(tile.len(), 6, "一期占地一次只改一个 tile");
    assert_eq!(tile[0], 10, "local_x");
    assert_eq!(tile[1], 12, "local_y");
    // M6 §7.2:ChunkUpdate 的 owner 字段即 faction_id;测试服未加载 factions,
    // 玩家 faction_id 保持 0,故 owner = 0。
    assert_eq!(
        u32::from_le_bytes([tile[2], tile[3], tile[4], tile[5]]),
        0,
        "owner = 占地玩家的 faction_id(无势力时为 0)"
    );

    // 状态已生效(ChunkUpdate 在 tick 处理成功后推送)。
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        if srv.state.read().await.occupations.get_owner(10, 12) == 1 {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "占地未在时限内生效");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// DoD:可发送行军命令——MoveResult(success + 路径)推送,玩家逐格到达。
#[tokio::test]
async fn ws_move_command_and_result() {
    let (_tmp, srv) = spawn_test_server(1, 1, Vec::new()).await;
    let mut ws = ws_connect(srv.addr).await;
    let mut buf = Vec::new();

    send_msg(&mut ws, &ClientMessage::Connect { player_id: 1 }).await;
    read_frame_of_type(&mut ws, &mut buf, MSG_MAP_INFO).await;

    send_msg(
        &mut ws,
        &ClientMessage::MoveCommand {
            target_x: 10,
            target_y: 0,
        },
    )
    .await;
    let payload = read_frame_of_type(&mut ws, &mut buf, MSG_MOVE_RESULT).await;

    assert_eq!(payload[0], 1, "success");
    let count = u16::from_le_bytes([payload[1], payload[2]]);
    assert_eq!(usize::from(count) * 4 + 3, payload.len());
    assert_eq!(count, 10, "(0,0)→(10,0) 直线 10 步");
    let last = &payload[payload.len() - 4..];
    assert_eq!(u16::from_le_bytes([last[0], last[1]]), 10);
    assert_eq!(u16::from_le_bytes([last[2], last[3]]), 0);

    // 玩家最终到达目标(每 tick 一步,100Hz)。
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        let s = srv.state.read().await;
        let pos = s.players.get(&1).map(|p| (p.x, p.y));
        drop(s);
        if pos == Some((10, 0)) {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "行军未在时限内到达");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// 心跳:Ping → Pong 原样回显。
#[tokio::test]
async fn ws_ping_pong() {
    let (_tmp, srv) = spawn_test_server(1, 1, Vec::new()).await;
    let mut ws = ws_connect(srv.addr).await;
    let mut buf = Vec::new();

    send_msg(&mut ws, &ClientMessage::Ping { timestamp: 12345 }).await;
    let payload = read_frame_of_type(&mut ws, &mut buf, 0xFF).await;
    assert_eq!(payload.len(), 8);
    let ts = u64::from_le_bytes(payload[0..8].try_into().expect("8 bytes"));
    assert_eq!(ts, 12345);
}

// ================================================================ T4 用例

/// DoD:快照定时触发 + 事件日志正确记录。
/// 100Hz tick + snapshot_interval_secs=1,等待周期快照落库;
/// 占地命令同时验证 event_log 的 occupy 记录。
#[tokio::test]
async fn tick_loop_periodic_snapshot_and_event_log() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache = Arc::new(build_runtime(tmp.path(), 1, 1, &[]));
    let state = Arc::new(RwLock::new(GameState::new(1, 1)));
    let db =
        server::persistence::sqlite::open_db(tmp.path().join("game.db").to_str().expect("utf8"))
            .expect("open db");

    state
        .write()
        .await
        .pending_commands
        .push(GameCommand::Occupy {
            player_id: 1,
            x: 7,
            y: 7,
        });

    let config = ServerConfig {
        tick_rate_hz: 100,
        snapshot_interval_secs: 1,
        ..ServerConfig::default()
    };
    let (shutdown, _rx) = broadcast::channel::<()>(1);
    let (s, c, cfg, sd, d) = (
        state.clone(),
        cache.clone(),
        config.clone(),
        shutdown.clone(),
        db.clone(),
    );
    let handle = tokio::spawn(async move { run_tick_loop(s, c, &cfg, None, Some(d), sd).await });

    // 等待周期快照落库(间隔 1s,上限 3s)。
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let count: i64 = {
            let conn = server::persistence::sqlite::lock_db(&db);
            conn.query_row("SELECT COUNT(*) FROM snapshots", [], |r| r.get(0))
                .expect("count snapshots")
        };
        if count >= 1 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "周期快照未在时限内触发"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // 快照内容含非零占领项;event_log 有 occupy 记录。
    let restored = {
        let conn = server::persistence::sqlite::lock_db(&db);
        server::persistence::snapshot::restore_snapshot(&conn).expect("restore")
    }
    .expect("snapshot present");
    assert_eq!(restored.occupations.get_owner(7, 7), 1);

    let events: i64 = {
        let conn = server::persistence::sqlite::lock_db(&db);
        conn.query_row(
            "SELECT COUNT(*) FROM event_log WHERE event_type = 'occupy'",
            [],
            |r| r.get(0),
        )
        .expect("count events")
    };
    assert!(events >= 1, "占地事件应写入 event_log");

    let _ = shutdown.send(());
    tokio::time::timeout(Duration::from_secs(2), handle)
        .await
        .expect("shutdown")
        .expect("join");
}

/// DoD:启动时自动恢复的数据通路——快照写入后重启恢复,占地状态保留
/// (附录 A 步骤 6 的服务端侧验证)。
#[tokio::test]
async fn snapshot_restore_roundtrip_on_file_db() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache = Arc::new(build_runtime(tmp.path(), 2, 2, &[]));
    let m = cache.manifest();
    let db =
        server::persistence::sqlite::open_db(tmp.path().join("game.db").to_str().expect("utf8"))
            .expect("open db");

    // 第一次运行:占地 + 玩家 → 写快照。
    {
        let mut state = GameState::new(m.chunks_x, m.chunks_y);
        state.tick = 500;
        state.occupations.occupy(100, 20, 1);
        let mut p = server::state::player::Player::new(1, "player_1", 100, 20);
        p.occupied_tiles = vec![(100, 20)];
        state.players.insert(1, p);
        let conn = server::persistence::sqlite::lock_db(&db);
        server::persistence::snapshot::create_snapshot(&conn, &state).expect("create snapshot");
    }

    // 第二次运行(模拟重启):恢复 → 占地状态保留。
    let restored = {
        let conn = server::persistence::sqlite::lock_db(&db);
        server::persistence::snapshot::restore_snapshot(&conn).expect("restore")
    }
    .expect("snapshot present");
    assert_eq!(restored.tick, 500);
    assert_eq!(
        restored.occupations.get_owner(100, 20),
        1,
        "附录 A 步骤 6:占地状态恢复"
    );
    assert_eq!(restored.occupations.chunks_x(), m.chunks_x);
    assert_eq!(restored.occupations.chunks_y(), m.chunks_y);
    let p = &restored.players[&1];
    assert_eq!((p.x, p.y), (100, 20));
    assert_eq!(p.occupied_tiles, vec![(100, 20)]);
    assert!(p.connection_id.is_none(), "恢复的玩家离线,等待重连");
}

/// T5 DoD:行军进入新 chunk 后,客户端自动收到新增可见 chunk 的
/// ChunkData(map-core 二进制)+ EntityData(JSON Entity[]),且成对下发。
#[tokio::test]
async fn ws_aoi_update_on_chunk_change() {
    let (_tmp, srv) = spawn_test_server(4, 1, Vec::new()).await;
    let mut ws = ws_connect(srv.addr).await;
    let mut buf = Vec::new();

    send_msg(&mut ws, &ClientMessage::Connect { player_id: 1 }).await;
    read_frame_of_type(&mut ws, &mut buf, MSG_MAP_INFO).await;

    // (0,0) → (70,0):从 chunk (0,0) 跨入 (1,0)。
    send_msg(
        &mut ws,
        &ClientMessage::MoveCommand {
            target_x: 70,
            target_y: 0,
        },
    )
    .await;
    let _ = read_frame_of_type(&mut ws, &mut buf, MSG_MOVE_RESULT).await;

    // 等待行军完成(70 步 @100Hz)。
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let pos = { srv.state.read().await.players.get(&1).map(|p| (p.x, p.y)) };
        if pos == Some((70, 0)) {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "行军未在时限内到达");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    // 半径 2:(0,0)→(1,0) 新增可见 chunk 仅 (3,0)。
    let payload = read_frame_of_type(&mut ws, &mut buf, MSG_CHUNK_DATA).await;
    let chunk = map_core::codec::decode(&payload).expect("decode ChunkData");
    assert_eq!((chunk.coord.cx, chunk.coord.cy), (3, 0));
    let entity_payload = read_frame_of_type(&mut ws, &mut buf, MSG_ENTITY_DATA).await;
    let entities: Vec<Entity> = serde_json::from_slice(&entity_payload).expect("EntityData JSON");
    assert!(entities.is_empty());
}
