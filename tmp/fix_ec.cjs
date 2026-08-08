const fs = require('fs');

// Fix EditorCanvas.tsx - add missing props to function destructuring
const ec = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/EditorCanvas.tsx';
let ecc = fs.readFileSync(ec, 'utf8');
if (!ecc.includes('sprayConfig,\n  heatmapVisible,')) {
  ecc = ecc.replace(
    '  heightBrushConfig,\n}: EditorCanvasProps) {',
    '  heightBrushConfig,\n  sprayConfig,\n  heatmapVisible,\n  moveCostVisible,\n}: EditorCanvasProps) {'
  );
  fs.writeFileSync(ec, ecc, 'utf8');
  console.log('Fixed EditorCanvas.tsx: added missing props to destructuring');
} else {
  console.log('EditorCanvas.tsx: props already present in destructuring');
}

// Fix App.tsx - VictoryPanel doesn't accept mapDir prop
const app = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/App.tsx';
let appc = fs.readFileSync(app, 'utf8');
// Check VictoryPanel usage
if (appc.includes('<VictoryPanel mapDir={mapDir}')) {
  appc = appc.replace('<VictoryPanel mapDir={mapDir} />', '<VictoryPanel />');
  fs.writeFileSync(app, appc, 'utf8');
  console.log('Fixed App.tsx: removed mapDir prop from VictoryPanel');
} else {
  console.log('App.tsx: VictoryPanel already correct');
}

// Also check EventEditor and WorkshopPanel props
const eventMatch = appc.match(/<EventEditor[^>]*>/);
const workshopMatch = appc.match(/<WorkshopPanel[^>]*>/);
console.log('EventEditor usage:', eventMatch?.[0] || 'not found');
console.log('WorkshopPanel usage:', workshopMatch?.[0] || 'not found');