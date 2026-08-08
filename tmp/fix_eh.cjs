const fs = require('fs');
const p = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/ExpansionHeatmap.tsx';
let c = fs.readFileSync(p, 'utf8');
// The issue: className={\r ounded ...} where \r is 0x0D (carriage return) instead of backtick
// Fix: replace the \r before "ounded" with backtick
c = c.replace(/\{\r\ound/g, '{`round');
fs.writeFileSync(p, c, 'utf8');
console.log('Fixed ExpansionHeatmap.tsx');
