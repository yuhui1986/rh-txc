const fs = require('fs');

// Fix LayerPanel.tsx
const lp = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/LayerPanel.tsx';
let c = fs.readFileSync(lp, 'utf8');
if (!c.includes('elevation')) {
  const passLine = c.split('\n').find(l => l.includes('passability'));
  c = c.replace(passLine, passLine + '\n  elevation: "\u9ad8\u7a0b",');
  fs.writeFileSync(lp, c, 'utf8');
  console.log('Fixed LayerPanel.tsx');
}

// Fix PlaytestOverlay.tsx
const po = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/PlaytestOverlay.tsx';
let pc = fs.readFileSync(po, 'utf8');
pc = pc.replace(
  '{ snapshot, factions }: PlaytestOverlayProps',
  '{ snapshot, factions: _factions }: PlaytestOverlayProps'
);
fs.writeFileSync(po, pc, 'utf8');
console.log('Fixed PlaytestOverlay.tsx');

// Fix VictoryPanel.tsx
const vp = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/VictoryPanel.tsx';
let vc = fs.readFileSync(vp, 'utf8');
vc = vc.replace(
  'import type { VictoryConditionWire, VictoryConfigWire, VictoryModeWire } from "../ipc/types";',
  'import type { VictoryConditionWire, VictoryConfigWire } from "../ipc/types";'
);
fs.writeFileSync(vp, vc, 'utf8');
console.log('Fixed VictoryPanel.tsx');

// Fix BatchLevelTool.ts
const bl = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/tools/BatchLevelTool.ts';
let bc = fs.readFileSync(bl, 'utf8');
bc = bc.replace('import type { TileRef } from "../document/MagicWandCommand";\n', '');
bc = bc.replace('\uFEFF', ''); // Remove BOM if present
fs.writeFileSync(bl, '\uFEFF' + bc.replace(/^\uFEFF/, ''), 'utf8');
console.log('Fixed BatchLevelTool.ts');

// Fix Client MoveCostOverlay.ts
const mc = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/client/src/canvas/MoveCostOverlay.ts';
let mcc = fs.readFileSync(mc, 'utf8');
if (mcc.includes('_CHUNK_SIZE')) {
  mcc = mcc.replace(/const _CHUNK_SIZE = 64;[^\n]*\n?/, '');
  fs.writeFileSync(mc, mcc, 'utf8');
  console.log('Fixed MoveCostOverlay.ts');
} else {
  console.log('MoveCostOverlay.ts: no _CHUNK_SIZE found');
}