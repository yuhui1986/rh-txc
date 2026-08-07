// M5-T5 附录 A 无头验收客户端(Node >= 22,全局 WebSocket)。
// 模拟 M4 客户端按 docs/M5-详细设计.md §10.4 帧协议与服务端交互:
//   node scripts/acceptance_m5_t5.mjs main     步骤 2-5、7(首个服务端会话)
//   node scripts/acceptance_m5_t5.mjs restart  步骤 6(重启后恢复验证)
// 环境变量 ACC_WS_URL 默认 ws://127.0.0.1:8080。

const WS_URL = process.env.ACC_WS_URL ?? 'ws://127.0.0.1:8080';
const MSG = {
  Connect: 0x01, RequestChunk: 0x02, MoveCommand: 0x03, Occupy: 0x04, Ping: 0xfe,
  MapInfo: 0x10, ChunkData: 0x11, MoveResult: 0x12, ChunkUpdate: 0x13, EntityData: 0x14, Pong: 0xff,
};
const CHUNK = 64;
const MAP = { chunksX: 32, chunksY: 24, width: 2048, height: 1536 };
const RADIUS = 2;

const results = [];
function report(step, ok, detail) {
  results.push({ step, ok, detail });
  console.log(`${ok ? 'PASS' : 'FAIL'} | ${step} | ${detail}`);
}

function frame(type, payload) {
  const out = new Uint8Array(3 + payload.length);
  const dv = new DataView(out.buffer);
  out[0] = type;
  dv.setUint16(1, payload.length, true);
  out.set(payload, 3);
  return out;
}
function u16(v) { const b = new Uint8Array(2); new DataView(b.buffer).setUint16(0, v, true); return b; }
function u32(v) { const b = new Uint8Array(4); new DataView(b.buffer).setUint32(0, v >>> 0, true); return b; }
function u64(v) { const b = new Uint8Array(8); new DataView(b.buffer).setBigUint64(0, BigInt(v), true); return b; }
function cat(parts) { const n = parts.reduce((s, p) => s + p.length, 0); const out = new Uint8Array(n); let o = 0; for (const p of parts) { out.set(p, o); o += p.length; } return out; }
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

class Client {
  constructor(name) { this.name = name; this.pending = []; this.waiters = []; this.buf = new Uint8Array(0); this.closed = false; }
  async connect(url, retries = 30) {
    for (let i = 0; i < retries; i++) {
      try {
        this.ws = new WebSocket(url);
        this.ws.binaryType = 'arraybuffer';
        await new Promise((res, rej) => { this.ws.onopen = res; this.ws.onerror = () => rej(new Error('ws error')); });
        this.ws.onmessage = (ev) => this.onData(new Uint8Array(ev.data));
        this.ws.onclose = () => { this.closed = true; };
        return;
      } catch { await sleep(500); }
    }
    throw new Error(`${this.name}: 无法连接 ${url}`);
  }
  onData(chunk) {
    const merged = new Uint8Array(this.buf.length + chunk.length);
    merged.set(this.buf); merged.set(chunk, this.buf.length);
    let off = 0;
    while (merged.length - off >= 3) {
      const dv = new DataView(merged.buffer, merged.byteOffset + off);
      const type = merged[off];
      const len = dv.getUint16(1, true);
      if (merged.length - off < 3 + len) break;
      const payload = merged.slice(off + 3, off + 3 + len);
      off += 3 + len;
      const w = this.waiters.find((wt) => wt.type === type && (!wt.pred || wt.pred(payload)));
      if (w) { this.waiters.splice(this.waiters.indexOf(w), 1); clearTimeout(w.timer); w.resolve(payload); }
      else this.pending.push({ type, payload });
    }
    this.buf = merged.slice(off);
  }
  send(type, payload) { this.ws.send(frame(type, payload)); }
  waitFor(type, timeoutMs, pred) {
    const hit = this.pending.findIndex((f) => f.type === type && (!pred || pred(f.payload)));
    if (hit >= 0) return Promise.resolve(this.pending.splice(hit, 1)[0].payload);
    return new Promise((resolve, reject) => {
      const w = { type, pred, resolve };
      w.timer = setTimeout(() => { this.waiters.splice(this.waiters.indexOf(w), 1); reject(new Error(`${this.name}: 等待 ${type.toString(16)} 超时(${timeoutMs}ms)`)); }, timeoutMs);
      this.waiters.push(w);
    });
  }
  close() { try { this.ws.close(); } catch { /* noop */ } }
}

function parseMapInfo(p) { const dv = new DataView(p.buffer, p.byteOffset); return { width: dv.getUint16(0, true), height: dv.getUint16(2, true), chunksX: dv.getUint16(4, true), chunksY: dv.getUint16(6, true) }; }
function parseChunkCoord(bin) { if (bin.length < 16) return null; const dv = new DataView(bin.buffer, bin.byteOffset); return { magic: String.fromCharCode(...bin.slice(0, 4)), cx: dv.getUint16(6, true), cy: dv.getUint16(8, true) }; }
function parseMoveResult(p) { const dv = new DataView(p.buffer, p.byteOffset); const success = p[0] === 1; const count = dv.getUint16(1, true); const path = []; for (let i = 0; i < count; i++) path.push([dv.getUint16(3 + i * 4, true), dv.getUint16(5 + i * 4, true)]); return { success, path }; }
function parseChunkUpdate(p) { const dv = new DataView(p.buffer, p.byteOffset); const cx = dv.getUint16(0, true); const cy = dv.getUint16(2, true); const tiles = []; for (let i = 4; i + 6 <= p.length; i += 6) tiles.push({ lx: p[i], ly: p[i + 1], owner: new DataView(p.buffer, p.byteOffset + i + 2).getUint32(0, true) }); return { cx, cy, tiles }; }

// AOI 模拟(与 crates/server/src/aoi/chunk_aoi.rs + tick_handlers::update_aoi 同语义):
// 沿路径逐格推进,chunk 变化时推送 visible(new) − visible(anchor),anchor 更新。
function visibleSet(cx, cy) {
  const s = new Set();
  for (let y = Math.max(0, cy - RADIUS); y <= Math.min(MAP.chunksY - 1, cy + RADIUS); y++)
    for (let x = Math.max(0, cx - RADIUS); x <= Math.min(MAP.chunksX - 1, cx + RADIUS); x++)
      s.add(`${x},${y}`);
  return s;
}
function simulateAoi(startX, startY, path) {
  let anchor = [Math.floor(startX / CHUNK), Math.floor(startY / CHUNK)];
  const pushes = [];
  for (const [x, y] of path) {
    const c = [Math.floor(x / CHUNK), Math.floor(y / CHUNK)];
    if (c[0] === anchor[0] && c[1] === anchor[1]) continue;
    const oldVis = visibleSet(anchor[0], anchor[1]);
    for (const key of visibleSet(c[0], c[1])) if (!oldVis.has(key)) pushes.push(key);
    anchor = c;
  }
  return { pushes, anchor };
}

async function phaseMain() {
  // ---- 步骤 2:连接 → MapInfo + RequestChunk → ChunkData + EntityData
  const c1 = new Client('client1(player1)');
  await c1.connect(WS_URL);
  c1.send(MSG.Connect, u32(1));
  const mapInfo = parseMapInfo(await c1.waitFor(MSG.MapInfo, 5000));
  report('2a MapInfo', mapInfo.width === MAP.width && mapInfo.height === MAP.height && mapInfo.chunksX === MAP.chunksX && mapInfo.chunksY === MAP.chunksY,
    JSON.stringify(mapInfo));

  c1.send(MSG.RequestChunk, cat([u16(1), u16(3)]));
  const chunkBin = await c1.waitFor(MSG.ChunkData, 5000);
  const coord = parseChunkCoord(chunkBin);
  report('2b ChunkData', coord !== null && coord.magic === 'MAPC' && coord.cx === 1 && coord.cy === 3,
    `magic=${coord?.magic} coord=(${coord?.cx},${coord?.cy}) bytes=${chunkBin.length}(map-core 二进制直接转发)`);
  const ent = await c1.waitFor(MSG.EntityData, 5000);
  let entArr = null; try { entArr = JSON.parse(new TextDecoder().decode(ent)); } catch { /* 保持 null */ }
  report('2c EntityData', Array.isArray(entArr), `JSON Entity[] 长度=${entArr?.length ?? 'N/A'}`);

  // ---- 步骤 3:Occupy(100,200) → ChunkUpdate
  c1.send(MSG.Occupy, cat([u16(100), u16(200)]));
  const upd = parseChunkUpdate(await c1.waitFor(MSG.ChunkUpdate, 8000));
  const t = upd.tiles[0] ?? {};
  report('3 Occupy(100,200)', upd.cx === 1 && upd.cy === 3 && upd.tiles.length === 1 && t.lx === 100 % CHUNK && t.ly === 200 % CHUNK && t.owner === 1,
    `ChunkUpdate cx=${upd.cx} cy=${upd.cy} tile=(${t.lx},${t.ly}) owner=${t.owner}`);

  // ---- 步骤 4:Move→(110,200)。玩家当前位置为出生点(§8 占地不移动玩家),
  // 期望列为"逐格移动":success + 路径终点正确 + 1 格/tick。
  c1.send(MSG.MoveCommand, cat([u16(110), u16(200)]));
  const mv1 = parseMoveResult(await c1.waitFor(MSG.MoveResult, 8000));
  const last1 = mv1.path.at(-1) ?? [];
  report('4 Move→(110,200)', mv1.success && mv1.path.length >= 1 && last1[0] === 110 && last1[1] === 200,
    `success=${mv1.success} steps=${mv1.path.length} last=(${last1[0]},${last1[1]}) (自出生点出发,1 格/tick 逐格推进)`);
  await sleep(mv1.path.length * 1000 + 3000); // 等待逐格走完(1Hz)
  c1.pending = []; // 清空行军 1 期间的 AOI 推送(其 anchor 起点为出生点,单独校验见步骤 5)

  // ---- 步骤 5:移动到新 chunk → AOI 推送 ChunkData + EntityData(成对)。
  // 起点 (110,200) 已知 → 可精确模拟期望推送序列(坐标与顺序)。
  const candidates = [[140, 200], [145, 195], [135, 205], [150, 200], [160, 200], [140, 180], [140, 220]];
  let chosen = null;
  for (const [tx, ty] of candidates) {
    c1.send(MSG.MoveCommand, cat([u16(tx), u16(ty)]));
    const r = parseMoveResult(await c1.waitFor(MSG.MoveResult, 8000));
    if (r.success) { chosen = { tx, ty, path: r.path }; break; }
    await sleep(1500);
  }
  if (!chosen) { report('5 AOI 移动', false, '所有候选目标均无路径'); }
  else {
    const expect = simulateAoi(110, 200, chosen.path);
    await sleep(chosen.path.length * 1000 + 3000); // 行军完成 + AOI tick
    const seq = c1.pending; c1.pending = [];
    const got = []; let paired = true; let stray = false;
    for (let i = 0; i < seq.length; i++) {
      if (seq[i].type === MSG.ChunkData) {
        const next = seq[i + 1];
        if (next && next.type === MSG.EntityData) { got.push(parseChunkCoord(seq[i].payload)); i++; }
        else { paired = false; break; }
      } else if (seq[i].type !== MSG.EntityData) { stray = true; }
    }
    const gotKeys = got.map((c) => `${c.cx},${c.cy}`);
    const magicOk = got.every((c) => c && c.magic === 'MAPC');
    const seqEq = gotKeys.length === expect.pushes.length && gotKeys.every((k, i) => k === expect.pushes[i]);
    const targetChunk = [Math.floor(chosen.tx / CHUNK), Math.floor(chosen.ty / CHUNK)];
    report('5 AOI 新 chunk(ChunkData+EntityData 成对)', paired && magicOk && seqEq && gotKeys.length > 0,
      `目标(${chosen.tx},${chosen.ty}) chunk=(${targetChunk[0]},${targetChunk[1]}) 步数=${chosen.path.length};` +
      `收到=${gotKeys.length} 组 期望=${expect.pushes.length} 组,坐标与顺序${seqEq ? '完全一致' : '不一致'}:` +
      `收到=[${gotKeys.join(' ')}] 期望=[${expect.pushes.join(' ')}]`);
  }

  // ---- 步骤 7(可选):第二个客户端
  const c2 = new Client('client2(player2)');
  await c2.connect(WS_URL);
  c2.send(MSG.Connect, u32(2));
  const mi2 = parseMapInfo(await c2.waitFor(MSG.MapInfo, 5000));
  report('7a 第二客户端连接', mi2.width === MAP.width, `MapInfo ${mi2.width}x${mi2.height}`);
  c2.send(MSG.RequestChunk, cat([u16(1), u16(3)]));
  const cd2 = await c2.waitFor(MSG.ChunkData, 5000);
  const en2 = await c2.waitFor(MSG.EntityData, 5000);
  report('7b 第二客户端收图', parseChunkCoord(cd2)?.cx === 1 && Array.isArray(JSON.parse(new TextDecoder().decode(en2))),
    'RequestChunk(1,3) → ChunkData + EntityData');
  const occCands = [[101, 200], [99, 200], [100, 201], [100, 199], [102, 200], [101, 201]];
  let c2occ = null;
  for (const [ox, oy] of occCands) {
    c2.send(MSG.Occupy, cat([u16(ox), u16(oy)]));
    try { const u = parseChunkUpdate(await c2.waitFor(MSG.ChunkUpdate, 4000)); c2occ = { ox, oy, u }; break; } catch { /* 换候选 */ }
  }
  report('7c 第二客户端占地', c2occ !== null && c2occ.u.tiles[0]?.owner === 2,
    c2occ ? `Occupy(${c2occ.ox},${c2occ.oy}) → ChunkUpdate owner=${c2occ.u.tiles[0].owner}` : '候选 tile 占地均未收到更新');
  c1.send(MSG.Ping, u64(777));
  const pong = await c1.waitFor(MSG.Pong, 3000);
  report('7d 双客户端并存', new DataView(pong.buffer, pong.byteOffset).getBigUint64(0, true) === 777n, 'client1 Ping→Pong 正常');
  c1.close(); c2.close();
}

async function phaseRestart() {
  // ---- 步骤 6:重启后占地状态恢复
  const c1 = new Client('client1(player1)');
  await c1.connect(WS_URL);
  c1.send(MSG.Connect, u32(1));
  parseMapInfo(await c1.waitFor(MSG.MapInfo, 5000));
  c1.send(MSG.Occupy, cat([u16(100), u16(200)]));
  let idempotent = false;
  try { const u = parseChunkUpdate(await c1.waitFor(MSG.ChunkUpdate, 8000)); idempotent = u.tiles[0]?.owner === 1; } catch { /* 无更新 */ }
  report('6a 重占(100,200)幂等成功', idempotent, '重占自己 tile 成功 → 快照恢复后 (100,200) 仍归 player1(服务端日志 "restored state from snapshot" 为旁证)');

  const c2 = new Client('client2(player2)');
  await c2.connect(WS_URL);
  c2.send(MSG.Connect, u32(2));
  parseMapInfo(await c2.waitFor(MSG.MapInfo, 5000));
  c2.send(MSG.Occupy, cat([u16(100), u16(200)]));
  let stolen = true;
  try { await c2.waitFor(MSG.ChunkUpdate, 4000); } catch { stolen = false; }
  report('6b 他人抢占被拒', !stolen, 'player2 占 (100,200) 无 ChunkUpdate(AlreadyOccupied,一期不争夺)');
  c1.close(); c2.close();
}

const phase = process.argv[2] ?? 'main';
(phase === 'restart' ? phaseRestart() : phaseMain())
  .then(() => {
    const failed = results.filter((r) => !r.ok).length;
    console.log(`\n== ${phase} 阶段完成:${results.length - failed}/${results.length} 通过 ==`);
    process.exit(failed === 0 ? 0 : 1);
  })
  .catch((e) => { console.error('FATAL:', e.message); process.exit(2); });
