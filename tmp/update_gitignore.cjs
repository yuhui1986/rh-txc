const fs = require('fs');
const giPath = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/.gitignore';
let gi = fs.readFileSync(giPath, 'utf8');

// Add missing entries
const additions = [
  '',
  '# Build targets (per-module)',
  'target_m*/',
  'target-review/',
  'target2/',
  'slg-map-platform/',
  '',
  '# Debug/review artifacts',
  '_dbg.cjs',
  '_w.cjs',
  'clippy_review.txt',
  'test_review.txt',
  'patch.tmp',
  '',
  '# Local database',
  'data/game.db',
  '',
  '# Staging/temp files',
  '*.new',
  '*.tmp',
  'apps/editor/src-tauri/src/commands/*.new',
  'apps/editor/src/components/*.new',
  'apps/data/',
  'crates/server/src/state/_test.tmp',
];

// Only add if not already present
for (const line of additions) {
  if (line && !gi.includes(line.trim())) {
    gi += '\n' + line;
  }
}

fs.writeFileSync(giPath, gi.trimEnd() + '\n', 'utf8');
console.log('.gitignore updated');