const fs = require('fs');

// Fix App.tsx - restore VictoryPanel mapDir prop
const app = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/App.tsx';
let appc = fs.readFileSync(app, 'utf8');
if (appc.includes('<VictoryPanel />')) {
  appc = appc.replace('<VictoryPanel />', '<VictoryPanel mapDir={mapDir} />');
  fs.writeFileSync(app, appc, 'utf8');
  console.log('Fixed App.tsx: restored VictoryPanel mapDir prop');
} else {
  console.log('App.tsx: VictoryPanel already has mapDir');
}

// Fix WorkshopPanel - it expects workshopDir not mapDir
if (appc.includes('<WorkshopPanel mapDir={mapDir}')) {
  appc = appc.replace('<WorkshopPanel mapDir={mapDir}', '<WorkshopPanel');
  fs.writeFileSync(app, appc, 'utf8');
  console.log('Fixed App.tsx: WorkshopPanel uses default workshopDir');
}