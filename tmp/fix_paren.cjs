const fs = require('fs');
const fb = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/crates/map-core/src/validate/faction_balance.rs';
let c = fs.readFileSync(fb, 'utf8');
// The previous fix left unnecessary parentheses
c = c.replace(
  '((a.0 as i32 - b.0 as i32).unsigned_abs() + (a.1 as i32 - b.1 as i32).unsigned_abs())',
  '(a.0 as i32 - b.0 as i32).unsigned_abs() + (a.1 as i32 - b.1 as i32).unsigned_abs()'
);
fs.writeFileSync(fb, c, 'utf8');
console.log('Fixed faction_balance.rs: removed unnecessary parentheses');