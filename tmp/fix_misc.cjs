const fs = require('fs');

// Fix LayerPanel.tsx - add elevation label
const lp = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/LayerPanel.tsx';
let c = fs.readFileSync(lp, 'utf8');
if (!c.includes('elevation:')) {
  c = c.replace(
    'passability: "通行",',
    'passability: "通行",\n  elevation: "高程",'
  );
  fs.writeFileSync(lp, c, 'utf8');
  console.log('Fixed LayerPanel.tsx: added elevation label');
} else {
  console.log('LayerPanel.tsx: elevation already present');
}

// Fix PlaytestOverlay.tsx - remove unused factions import
const po = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/PlaytestOverlay.tsx';
let pc = fs.readFileSync(po, 'utf8');
const poLines = pc.split('\n');
for (let i = 0; i < poLines.length; i++) {
  if (poLines[i].includes('factions') && poLines[i].includes('declare')) {
    // Check if factions is actually used elsewhere in the file
    const rest = poLines.filter((_, j) => j !== i).join('\n');
    if (!rest.includes('factions')) {
      poLines.splice(i, 1);
      console.log('Fixed PlaytestOverlay.tsx: removed unused factions declaration');
    }
    break;
  }
}
// Also check if factions is in the function signature but not used
for (let i = 0; i < poLines.length; i++) {
  if (poLines[i].match(/factions.*:/) && poLines[i].includes('FactionWire')) {
    // Check if factions is used in the function body
    const funcStart = i;
    let braceCount = 0;
    let funcEnd = poLines.length;
    for (let j = i; j < poLines.length; j++) {
      for (const ch of poLines[j]) {
        if (ch === '{') braceCount++;
        if (ch === '}') braceCount--;
      }
      if (braceCount === 0 && j > i) { funcEnd = j; break; }
    }
    const funcBody = poLines.slice(funcStart, funcEnd + 1).join('\n');
    const factionsUsage = funcBody.match(/factions/g);
    if (factionsUsage && factionsUsage.length <= 1) {
      // factions only appears in the parameter, not used in body
      console.log('PlaytestOverlay: factions param exists but check if used in JSX');
    }
    break;
  }
}
fs.writeFileSync(po, poLines.join('\n'), 'utf8');

// Fix VictoryPanel.tsx - remove unused VictoryModeWire import
const vp = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/VictoryPanel.tsx';
let vc = fs.readFileSync(vp, 'utf8');
if (vc.includes('VictoryModeWire') && !vc.replace(/import.*VictoryModeWire.*/, '').includes('VictoryModeWire')) {
  vc = vc.replace(/import type \{ VictoryModeWire \} from [^;]+;\n?/, '');
  fs.writeFileSync(vp, vc, 'utf8');
  console.log('Fixed VictoryPanel.tsx: removed unused VictoryModeWire import');
}

// Fix BatchLevelTool.ts - remove unused TileRef import
const bl = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/tools/BatchLevelTool.ts';
let bc = fs.readFileSync(bl, 'utf8');
if (bc.includes('TileRef') && !bc.replace(/import.*TileRef.*/, '').includes('TileRef')) {
  bc = bc.replace(/import type \{ TileRef \} from [^;]+;\n?/, '');
  fs.writeFileSync(bl, bc, 'utf8');
  console.log('Fixed BatchLevelTool.ts: removed unused TileRef import');
}

// Fix Client MoveCostOverlay.ts - remove unused CHUNK_SIZE
const mc = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/client/src/canvas/MoveCostOverlay.ts';
let mcc = fs.readFileSync(mc, 'utf8');
mcc = mcc.replace(/const _CHUNK_SIZE = 64;.*\n?/, '');
fs.writeFileSync(mc, mcc, 'utf8');
console.log('Fixed MoveCostOverlay.ts: removed unused CHUNK_SIZE');
