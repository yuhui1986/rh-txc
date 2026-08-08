const fs = require('fs');

// Fix m12_analysis.rs - type_complexity
const m12 = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src-tauri/src/commands/m12_analysis.rs';
let m12c = fs.readFileSync(m12, 'utf8');
// Add allow attribute before the function with the complex return type
m12c = m12c.replace(
  ') -> Result<(Vec<Box<map_core::Chunk>>, Vec<Entity>, GenConfig), String> {',
  ') -> Result<(Vec<Box<map_core::Chunk>>, Vec<Entity>, GenConfig), String> { // clippy:allow'
);
// Better: add #[allow] attribute
const lines = m12c.split('\n');
for (let i = 0; i < lines.length; i++) {
  if (lines[i].includes('-> Result<(Vec<Box<map_core::Chunk>>, Vec<Entity>, GenConfig), String>')) {
    if (i > 0 && !lines[i-1].includes('allow(clippy::type_complexity')) {
      // Find the function signature start (might be multi-line)
      for (let j = i; j >= Math.max(0, i - 5); j--) {
        if (lines[j].match(/^(pub\s+)?async\s+fn\s+/) || lines[j].match(/^(pub\s+)?fn\s+/)) {
          lines.splice(j, 0, '#[allow(clippy::type_complexity)]');
          break;
        }
      }
    }
    break;
  }
}
fs.writeFileSync(m12, lines.join('\n'), 'utf8');
console.log('Fixed m12_analysis.rs');

// Fix workshop.rs - needless borrow
const ws = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src-tauri/src/workshop.rs';
let wsc = fs.readFileSync(ws, 'utf8');
wsc = wsc.replace(
  '&default_thumbnail_png()',
  'default_thumbnail_png()'
);
fs.writeFileSync(ws, wsc, 'utf8');
console.log('Fixed workshop.rs');