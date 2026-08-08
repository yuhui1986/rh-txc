const fs = require('fs');
const ec = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/components/EditorCanvas.tsx';
let c = fs.readFileSync(ec, 'utf8');

// Fix: heatmapVisible and moveCostVisible are optional boolean, need to handle undefined
c = c.replace(
  'viewRef.current?.heatmapRenderer.setEnabled(heatmapVisible);',
  'viewRef.current?.heatmapRenderer.setEnabled(heatmapVisible ?? false);'
);
c = c.replace(
  'viewRef.current?.moveCostOverlay.setEnabled(moveCostVisible);',
  'viewRef.current?.moveCostOverlay.setEnabled(moveCostVisible ?? false);'
);

fs.writeFileSync(ec, c, 'utf8');
console.log('Fixed EditorCanvas.tsx: added ?? false for optional booleans');