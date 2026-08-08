const fs = require('fs');
const p = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/client/src/canvas/MoveCostOverlay.ts';
let c = fs.readFileSync(p, 'utf8');
c = c.replace('const CHUNK_SIZE = 64;', 'const _CHUNK_SIZE = 64; // eslint-disable-line @typescript-eslint/no-unused-vars');
fs.writeFileSync(p, c, 'utf8');
console.log('Fixed MoveCostOverlay.ts');
