const fs = require('fs');
const m12 = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src-tauri/src/commands/m12_analysis.rs';
let c = fs.readFileSync(m12, 'utf8');
c = c.replace(
  ') -> Result<(Vec<Box<map_core::Chunk>>, Vec<Entity>, GenConfig), String> { // clippy:allow',
  ') -> Result<(Vec<Box<map_core::Chunk>>, Vec<Entity>, GenConfig), String> {'
);
fs.writeFileSync(m12, c, 'utf8');
console.log('Fixed m12_analysis.rs formatting');