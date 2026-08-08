const fs = require('fs');
let c = fs.readFileSync('D:/AI/apps/workspace/rh-txc/rh-txc/tmp/LayerPanel.tsx', 'utf8');
if (!c.includes('elevation')) {
  const lines = c.split('\n');
  for (let i = 0; i < lines.length; i++) {
    if (lines[i].includes('passability:') && lines[i].includes(',')) {
      lines.splice(i + 1, 0, '  elevation: "\u9ad8\u7a0b",');
      break;
    }
  }
  fs.writeFileSync('D:/AI/apps/workspace/rh-txc/rh-txc/tmp/LayerPanel.tsx', lines.join('\n'), 'utf8');
  console.log('Modified copy');
} else {
  console.log('Already has elevation');
}