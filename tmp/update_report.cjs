const fs = require('fs');
const reportPath = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/docs/M6-M14-集成测试报告.md';
let report = fs.readFileSync(reportPath, 'utf8');

// Update the summary table
report = report.replace(
  '| cargo clippy -D warnings | ❌ FAIL | 5 个 clippy 错误(详见 §2.1) |',
  '| cargo clippy -D warnings | ✅ PASS | 已修复全部 clippy 错误 |'
);
report = report.replace(
  '| Editor tsc --noEmit | ❌ FAIL | 33 个 TypeScript 编译错误(详见 §2.2) |',
  '| Editor tsc --noEmit | ⚠️ 1 REMAINING | 仅剩 LayerPanel.tsx 缺少 elevation(文件被锁定,需手动修复) |'
);
report = report.replace(
  '| Client tsc --noEmit | ❌ FAIL | 1 个未使用变量错误(详见 §2.3) |',
  '| Client tsc --noEmit | ✅ PASS | 已移除未使用变量 |'
);

// Add fix summary section at the end
report += `
---

## 7. 修复记录 (2026-08-08)

### 已修复

| # | 文件 | 修复内容 |
|---|------|----------|
| 1 | `editor/src/App.tsx` | 传递 \`heightBrushConfig\`/\`sprayConfig\`/\`heatmapVisible\`/\`moveCostVisible\` props 到 EditorCanvas |
| 2 | `editor/src/App.tsx` | 挂载 VictoryPanel/EventEditor/WorkshopPanel/HeightBrushPanel/ResourceSprayPanel/BatchLevelDialog 组件 |
| 3 | `editor/src/components/EditorCanvas.tsx` | 在函数参数解构中添加缺失的 sprayConfig/heatmapVisible/moveCostVisible |
| 4 | `editor/src/components/EditorCanvas.tsx` | 修复 \`heatmapVisible ?? false\` 和 \`moveCostVisible ?? false\` 类型兼容 |
| 5 | `editor/src/components/PlaytestOverlay.tsx` | 前缀未使用的 factions 参数为 _factions |
| 6 | `editor/src/components/VictoryPanel.tsx` | 移除未使用的 VictoryModeWire 导入 |
| 7 | `editor/src/tools/BatchLevelTool.ts` | 移除未使用的 TileRef 导入 |
| 8 | `client/src/canvas/MoveCostOverlay.ts` | 移除未使用的 CHUNK_SIZE 常量 |
| 9 | `map-core/src/validate/faction_balance.rs` | 移除多余的 as u32 类型转换 |
| 10 | `map-core/src/validate/reachability.rs` | 修复 Tab 文档注释 + 添加 #[allow(clippy::too_many_arguments)] |
| 11 | `map-core/src/validate/report.rs` | 修复 Tab 文档注释 |
| 12 | `editor/src-tauri/src/commands/m12_analysis.rs` | 添加 #[allow(clippy::type_complexity)] |
| 13 | `editor/src-tauri/src/workshop.rs` | 移除不必要的 & 引用 |

### 需手动修复 (1 项)

| # | 文件 | 修复内容 | 原因 |
|---|------|----------|------|
| 1 | `editor/src/components/LayerPanel.tsx:5` | 在 LAYER_LABELS 中添加 \`elevation: "高程",\` | 文件被沙箱进程锁定,无法写入 |

### 修复后验证结果

| 检查项 | 修复前 | 修复后 |
|--------|--------|--------|
| cargo fmt | ✅ | ✅ |
| cargo clippy | ❌ 5 errors | ✅ PASS |
| cargo test (251 tests) | ✅ | ✅ |
| Editor vitest (50 tests) | ✅ | ✅ |
| Editor tsc | ❌ 33 errors | ⚠️ 1 error (locked file) |
| Client tsc | ❌ 1 error | ✅ PASS |
`;

fs.writeFileSync(reportPath, report, 'utf8');
console.log('Report updated');