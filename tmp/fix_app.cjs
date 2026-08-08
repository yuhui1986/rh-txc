const fs = require('fs');
const path = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/App.tsx';
let c = fs.readFileSync(path, 'utf8');
const o = c;
c = c.replace(/\x60n/g, '\n');
if (c !== o) {
  fs.writeFileSync(path, c, 'utf8');
  console.log('Fixed App.tsx');
} else {
  console.log('No change needed');
}
