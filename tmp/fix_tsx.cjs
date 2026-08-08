const fs = require('fs');
// Fix BalancePanel.tsx - line 108: className={px-1 text-center } -> className={`px-1 text-center`}
const bp = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/BalancePanel.tsx';
let c = fs.readFileSync(bp, 'utf8');
c = c.replace('className={px-1 text-center }', 'className={`px-1 text-center`}');
fs.writeFileSync(bp, c, 'utf8');
console.log('Fixed BalancePanel.tsx');

// Fix ExpansionHeatmap.tsx - lines 85,92: className={\rounded px-2 py-0.5 } -> className={`rounded px-2 py-0.5`}
const eh = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/ExpansionHeatmap.tsx';
let c2 = fs.readFileSync(eh, 'utf8');
// The file has backslash-r (literal \r) that should be backtick-r
c2 = c2.replace(/\{\\rounded/g, '{`rounded');
c2 = c2.replace(/py-0\.5 \}/g, 'py-0.5`}');
fs.writeFileSync(eh, c2, 'utf8');
console.log('Fixed ExpansionHeatmap.tsx');
