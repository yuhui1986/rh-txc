const { execSync } = require('child_process');
const fs = require('fs');

const patchContent = [
  '*** Begin Patch',
  '*** Update File: D:\\AI\\apps\\workspace\\rh-txc\\rh-txc\\slg-map-platform\\apps\\editor\\src\\components\\LayerPanel.tsx',
  '@@ const LAYER_LABELS',
  '   passability: "\u901a\u884c",',
  '+  elevation: "\u9ad8\u7a0b",',
  ' };',
  '*** End Patch',
  ''
].join('\n');

fs.writeFileSync('D:/AI/apps/workspace/rh-txc/rh-txc/tmp/patch_layer.txt', patchContent, 'utf8');

try {
  const result = execSync('apply_patch', {
    input: patchContent,
    encoding: 'utf8',
    shell: true,
    cwd: 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform'
  });
  console.log('SUCCESS:', result);
} catch (e) {
  console.log('ERROR:', (e.stderr || e.message || '').toString().substring(0, 500));
}