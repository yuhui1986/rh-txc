// 各图层颜色映射(M2 §4.3)。返回 null 表示该 tile 在此图层透明。

/** RGBA 中的 RGB 24 位值 + alpha(0–1)。 */
export interface LayerColor {
  color: number;
  alpha: number;
}

/** feature(u8):0 透明,1 密林,2 沼泽,3 礁石,4 滩涂。 */
const FEATURE_COLORS: (LayerColor | null)[] = [
  null,
  { color: 0x006400, alpha: 0.55 }, // 密林(深绿,半透明)
  { color: 0x556b2f, alpha: 0.6 }, // 沼泽(暗橄榄绿)
  { color: 0x696969, alpha: 0.6 }, // 礁石(暗灰)
  { color: 0xc2b280, alpha: 0.6 }, // 滩涂(沙色)
];

export function featureColor(value: number): LayerColor | null {
  return FEATURE_COLORS[value] ?? null;
}

/** resource(u8):0 透明,1 木,2 铁,3 石,4 粮。 */
const RESOURCE_COLORS: (LayerColor | null)[] = [
  null,
  { color: 0x8b4513, alpha: 0.7 }, // 木(棕色)
  { color: 0x708090, alpha: 0.7 }, // 铁(石板灰)
  { color: 0xa9a9a9, alpha: 0.7 }, // 石(暗灰)
  { color: 0xffd700, alpha: 0.7 }, // 粮(金色)
];

export function resourceColor(value: number): LayerColor | null {
  return RESOURCE_COLORS[value] ?? null;
}

/** level(u8):0 透明;1–10 蓝色渐变(1 浅 → 10 深)。 */
export function levelColor(value: number): LayerColor | null {
  if (value === 0) {
    return null;
  }
  const t = (Math.min(value, 10) - 1) / 9;
  const lerp = (a: number, b: number) => Math.round(a + (b - a) * t);
  // 0xadd8e6(浅蓝) → 0x00008b(深蓝)。
  const color =
    (lerp(0xad, 0x00) << 16) | (lerp(0xd8, 0x00) << 8) | lerp(0xe6, 0x8b);
  return { color, alpha: 0.5 };
}

/** resource 图层 = level + resource 合并显示(§4.1):resource 优先。 */
export function resourceLayerColor(
  resource: number,
  level: number,
): LayerColor | null {
  return resourceColor(resource) ?? levelColor(level);
}

/** region id → 哈希到 HSL 色环;0 = 透明。 */
export function regionColor(regionId: number): LayerColor | null {
  if (regionId === 0) {
    return null;
  }
  // Knuth 乘法散列取色相,保证相邻 ID 颜色差异明显。
  const hue = ((regionId * 2654435761) >>> 0) % 360;
  return { color: hslToRgb(hue, 0.65, 0.5), alpha: 0.45 };
}

/** passability(flags bit0):0 通行绿,1 阻挡红。 */
export function passabilityColor(flags: number): LayerColor {
  return flags & 1
    ? { color: 0xdc2626, alpha: 0.35 }
    : { color: 0x16a34a, alpha: 0.35 };
}

/** HSL(h: 0–360, s/l: 0–1) → RGB 24 位。 */
export function hslToRgb(h: number, s: number, l: number): number {
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const hp = (((h % 360) + 360) % 360) / 60;
  const x = c * (1 - Math.abs((hp % 2) - 1));
  let r = 0;
  let g = 0;
  let b = 0;
  if (hp < 1) {
    r = c;
    g = x;
  } else if (hp < 2) {
    r = x;
    g = c;
  } else if (hp < 3) {
    g = c;
    b = x;
  } else if (hp < 4) {
    g = x;
    b = c;
  } else if (hp < 5) {
    r = x;
    b = c;
  } else {
    r = c;
    b = x;
  }
  const m = l - c / 2;
  const to255 = (v: number) => Math.round((v + m) * 255);
  return (to255(r) << 16) | (to255(g) << 8) | to255(b);
}

/** feature 值名称(§4.3,T0b 填充值选择用)。 */
export const FEATURE_NAMES = ["无", "密林", "沼泽", "礁石", "滩涂"];

/** resource 值名称(§4.3,T0b 填充值选择用)。 */
export const RESOURCE_NAMES = ["无", "木", "铁", "石", "粮"];
/** elevation(u8):0=深蓝(低海拔),128=绿色(中),255=白色(高海拔)。M14 §4.3 */
export function elevationColor(value: number): number {
  const v = Math.max(0, Math.min(255, value));
  if (v <= 128) {
    // 0(深蓝 0x00008b) → 128(绿色 0x00aa00)
    const t = v / 128;
    const r = Math.round(0 + t * 0);
    const g = Math.round(0 + t * 170);
    const b = Math.round(139 + t * (0 - 139));
    return (r << 16) | (g << 8) | b;
  } else {
    // 128(绿色 0x00aa00) → 255(白色 0xffffff)
    const t = (v - 128) / 127;
    const r = Math.round(0 + t * 255);
    const g = Math.round(170 + t * (255 - 170));
    const b = Math.round(0 + t * 255);
    return (r << 16) | (g << 8) | b;
  }
}