// 地形占位颜色映射(M1 §6.3,枚举对照架构 §4.7 草案 v0)。

/** terrain 值 → 占位颜色。 */
export const TERRAIN_COLORS: Record<number, number> = {
  0: 0x90ee90, // 平原 — 浅绿
  1: 0x228b22, // 森林 — 深绿
  2: 0x808080, // 山 — 灰色
  3: 0x4169e1, // 河 — 蓝色
  4: 0x1e90ff, // 湖 — 亮蓝
  5: 0x000080, // 海 — 深蓝
  6: 0xd2b48c, // 路 — 棕色
  7: 0xf4e04d, // 沙地 — 黄色
  255: 0x333333, // 未分配 — 深灰
};

/** terrain 值 → 名称(§6.3 注释列,TerrainPicker 显示用)。 */
export const TERRAIN_NAMES: Record<number, string> = {
  0: "平原",
  1: "森林",
  2: "山",
  3: "河",
  4: "湖",
  5: "海",
  6: "路",
  7: "沙地",
  255: "未分配",
};

/** 枚举外的值用品红醒目色,提示数据异常。 */
const FALLBACK_COLOR = 0xff00ff;

export function terrainColor(terrain: number): number {
  return TERRAIN_COLORS[terrain] ?? FALLBACK_COLOR;
}
