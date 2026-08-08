const fs = require('fs');
for (const f of [
  'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/BalancePanel.tsx',
  'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/ExpansionHeatmap.tsx'
]) {
  let c = fs.readFileSync(f, 'utf8');
  // Remove trailing "undefined" lines
  c = c.replace(/(\r?\nundefined)*\s*$/, '\n');
  fs.writeFileSync(f, c, 'utf8');
  console.log('Cleaned trailing undefined from', f.split('/').pop());
}
