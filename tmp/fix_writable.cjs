const fs = require('fs');

// Fix PlaytestOverlay.tsx - prefix unused factions with _
const po = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/PlaytestOverlay.tsx';
let pc = fs.readFileSync(po, 'utf8');
pc = pc.replace(
  '{ snapshot, factions }: PlaytestOverlayProps',
  '{ snapshot, factions: _factions }: PlaytestOverlayProps'
);
fs.writeFileSync(po, pc, 'utf8');
console.log('Fixed PlaytestOverlay.tsx');

// Fix VictoryPanel.tsx - remove unused VictoryModeWire
const vp = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/VictoryPanel.tsx';
let vc = fs.readFileSync(vp, 'utf8');
vc = vc.replace(
  'import type { VictoryConditionWire, VictoryConfigWire, VictoryModeWire } from "../ipc/types";',
  'import type { VictoryConditionWire, VictoryConfigWire } from "../ipc/types";'
);
fs.writeFileSync(vp, vc, 'utf8');
console.log('Fixed VictoryPanel.tsx');

// Fix BatchLevelTool.ts - remove unused TileRef import
const bl = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/tools/BatchLevelTool.ts';
let bc = fs.readFileSync(bl, 'utf8');
bc = bc.replace(/\uFEFF/g, '');
bc = bc.replace('import type { TileRef } from "../document/MagicWandCommand";\r\n', '');
bc = bc.replace('import type { TileRef } from "../document/MagicWandCommand";\n', '');
fs.writeFileSync(bl, '\uFEFF' + bc, 'utf8');
console.log('Fixed BatchLevelTool.ts');

// Fix Client MoveCostOverlay.ts - remove unused CHUNK_SIZE
const mc = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/client/src/canvas/MoveCostOverlay.ts';
let mcc = fs.readFileSync(mc, 'utf8');
mcc = mcc.replace(/const _CHUNK_SIZE = 64;[^\n]*\n?/, '');
fs.writeFileSync(mc, mcc, 'utf8');
console.log('Fixed MoveCostOverlay.ts');

// Fix Clippy: faction_balance.rs - remove unnecessary cast
const fb = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/crates/map-core/src/validate/faction_balance.rs';
let fbc = fs.readFileSync(fb, 'utf8');
fbc = fbc.replace(
  '((a.0 as i32 - b.0 as i32).unsigned_abs() + (a.1 as i32 - b.1 as i32).unsigned_abs()) as u32',
  '((a.0 as i32 - b.0 as i32).unsigned_abs() + (a.1 as i32 - b.1 as i32).unsigned_abs())'
);
fs.writeFileSync(fb, fbc, 'utf8');
console.log('Fixed faction_balance.rs');

// Fix Clippy: report.rs - tabs in doc comments
const rp = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/crates/map-core/src/validate/report.rs';
let rpc = fs.readFileSync(rp, 'utf8');
const rplines = rpc.split('\n');
for (let i = 0; i < rplines.length; i++) {
  if (rplines[i].includes('///') && rplines[i].includes('\t')) {
    rplines[i] = rplines[i].replace(/\t/g, '    ');
  }
}
fs.writeFileSync(rp, rplines.join('\n'), 'utf8');
console.log('Fixed report.rs');

// Fix Clippy: reachability.rs - tabs in doc comments + too many arguments
const rc = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/crates/map-core/src/validate/reachability.rs';
let rcc = fs.readFileSync(rc, 'utf8');
const rclines = rcc.split('\n');
for (let i = 0; i < rclines.length; i++) {
  if (rclines[i].includes('///') && rclines[i].includes('\t')) {
    rclines[i] = rclines[i].replace(/\t/g, '    ');
  }
}
// Add #[allow(clippy::too_many_arguments)] before has_path and compute_path_distance
for (let i = 0; i < rclines.length; i++) {
  if (rclines[i].match(/^fn has_path\(/)) {
    if (!rclines[i-1]?.includes('allow(clippy::too_many_arguments')) {
      rclines.splice(i, 0, '#[allow(clippy::too_many_arguments)]');
    }
  }
  if (rclines[i].match(/^fn compute_path_distance\(/)) {
    if (!rclines[i-1]?.includes('allow(clippy::too_many_arguments')) {
      rclines.splice(i, 0, '#[allow(clippy::too_many_arguments)]');
    }
  }
}
fs.writeFileSync(rc, rclines.join('\n'), 'utf8');
console.log('Fixed reachability.rs');

// Fix App.tsx - add missing props to EditorCanvas
const app = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/App.tsx';
let appc = fs.readFileSync(app, 'utf8');
// Check if the props are already added
if (!appc.includes('heightBrushConfig={heightBrushConfig}')) {
  appc = appc.replace(
    'onTileInspect={setTileInfo}\n            />',
    'onTileInspect={setTileInfo}\n              heightBrushConfig={heightBrushConfig}\n              sprayConfig={sprayConfig}\n              heatmapVisible={heatmapVisible}\n              moveCostVisible={moveCostVisible}\n            />'
  );
  fs.writeFileSync(app, appc, 'utf8');
  console.log('Fixed App.tsx: added missing props');
} else {
  console.log('App.tsx: props already present');
}