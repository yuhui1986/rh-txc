/**
 * M2-T1: 实体类型注册表（设计文档 §5.2,逐条落地）。
 * 占位尺寸均为"最小可用"假设;后续任务可按需扩展。
 */
import { EntityKind } from "./EntityTypes";
import type { EntityTypeDef, Footprint } from "./EntityTypes";

const fp = (w: number, h: number, offsetX = 0, offsetY = 0): Footprint => ({
  w,
  h,
  offsetX,
  offsetY,
});

export const ENTITY_REGISTRY: Record<string, EntityTypeDef> = {
  // ── 建筑（building）─────────────────────────────────────
  house_small: { kind: EntityKind.Building, key: "house_small", label: "小型民居", footprint: fp(2, 2), color: 0xd97706, icon: "house" },
  house_medium: { kind: EntityKind.Building, key: "house_medium", label: "中型民居", footprint: fp(3, 3), color: 0xb45309, icon: "house" },
  house_large: { kind: EntityKind.Building, key: "house_large", label: "大型民居", footprint: fp(4, 4), color: 0x92400e, icon: "house" },
  market: { kind: EntityKind.Building, key: "market", label: "市场", footprint: fp(4, 3), color: 0x0891b2, icon: "market" },
  barracks: { kind: EntityKind.Building, key: "barracks", label: "兵营", footprint: fp(5, 4), color: 0xdc2626, icon: "barracks" },
  temple: { kind: EntityKind.Building, key: "temple", label: "神殿", footprint: fp(4, 5), color: 0x7c3aed, icon: "temple" },
  city_hall: { kind: EntityKind.Building, key: "city_hall", label: "市政厅", footprint: fp(6, 6), color: 0xfacc15, icon: "city_hall" },

  // ── 区划（district）─────────────────────────────────────
  residential_district: { kind: EntityKind.District, key: "residential_district", label: "住宅区", footprint: fp(12, 10), color: 0x22c55e, icon: "district" },
  commercial_district: { kind: EntityKind.District, key: "commercial_district", label: "商业区", footprint: fp(12, 10), color: 0x14b8a6, icon: "district" },
  industrial_district: { kind: EntityKind.District, key: "industrial_district", label: "工业区", footprint: fp(14, 12), color: 0x64748b, icon: "district" },
  mixed_use_district: { kind: EntityKind.District, key: "mixed_use_district", label: "混合区", footprint: fp(12, 12), color: 0x84cc16, icon: "district" },
  historic_district: { kind: EntityKind.District, key: "historic_district", label: "历史保护区", footprint: fp(16, 14), color: 0xa16207, icon: "district" },
  special_district: { kind: EntityKind.District, key: "special_district", label: "特殊区", footprint: fp(16, 16), color: 0xec4899, icon: "district" },

  // ── 资源节点（resource_node）───────────────────────────
  resource_node_wood: { kind: EntityKind.ResourceNode, key: "resource_node_wood", label: "木材", footprint: fp(2, 2), color: 0x16a34a, icon: "tree" },
  resource_node_ore: { kind: EntityKind.ResourceNode, key: "resource_node_ore", label: "矿石", footprint: fp(2, 2), color: 0x78716c, icon: "mountain" },
  resource_node_herb: { kind: EntityKind.ResourceNode, key: "resource_node_herb", label: "草药", footprint: fp(1, 1), color: 0x4ade80, icon: "leaf" },
  resource_node_crystal: { kind: EntityKind.ResourceNode, key: "resource_node_crystal", label: "水晶", footprint: fp(2, 2), color: 0x60a5fa, icon: "diamond" },

  // ── NPC 出生点（npc_spawn）─────────────────────────────
  npc_spawn_civilian: { kind: EntityKind.NpcSpawn, key: "npc_spawn_civilian", label: "平民", footprint: fp(1, 1), color: 0x38bdf8, icon: "user" },
  npc_spawn_merchant: { kind: EntityKind.NpcSpawn, key: "npc_spawn_merchant", label: "商人", footprint: fp(1, 1), color: 0xfbbf24, icon: "user" },
  npc_spawn_guard: { kind: EntityKind.NpcSpawn, key: "npc_spawn_guard", label: "守卫", footprint: fp(1, 1), color: 0x6366f1, icon: "shield" },

  // ── 敌人出生点（enemy_spawn）───────────────────────────
  enemy_spawn_wolf: { kind: EntityKind.EnemySpawn, key: "enemy_spawn_wolf", label: "狼", footprint: fp(2, 2), color: 0xef4444, icon: "paw" },
  enemy_spawn_bandit: { kind: EntityKind.EnemySpawn, key: "enemy_spawn_bandit", label: "盗匪", footprint: fp(2, 2), color: 0xb91c1c, icon: "skull" },
  enemy_spawn_boss: { kind: EntityKind.EnemySpawn, key: "enemy_spawn_boss", label: "Boss", footprint: fp(3, 3), color: 0x7f1d1d, icon: "crown" },

  // ── 出生传送门（spawn_portal）──────────────────────────
  spawn_portal_small: { kind: EntityKind.SpawnPortal, key: "spawn_portal_small", label: "小型传送门", footprint: fp(2, 2), color: 0x8b5cf6, icon: "portal" },
  spawn_portal_large: { kind: EntityKind.SpawnPortal, key: "spawn_portal_large", label: "大型传送门", footprint: fp(4, 4), color: 0x6d28d9, icon: "portal" },

  // ── 路径点（waypoint）──────────────────────────────────
  waypoint_small: { kind: EntityKind.Waypoint, key: "waypoint_small", label: "小型路径点", footprint: fp(1, 1), color: 0xf59e0b, icon: "flag" },
  waypoint_large: { kind: EntityKind.Waypoint, key: "waypoint_large", label: "大型路径点", footprint: fp(2, 2), color: 0xd97706, icon: "flag" },

  // ── 特殊对象（special）─────────────────────────────────
  special_event_zone: { kind: EntityKind.Special, key: "special_event_zone", label: "事件区域", footprint: fp(8, 8), color: 0xf43f5e, icon: "star" },
  special_quest_marker: { kind: EntityKind.Special, key: "special_quest_marker", label: "任务标记", footprint: fp(1, 1), color: 0xfde047, icon: "scroll" },
  special_landmark: { kind: EntityKind.Special, key: "special_landmark", label: "地标", footprint: fp(4, 4), color: 0x0ea5e9, icon: "monument" },
  // ── M6 原生实体(map-core EntityKind;entities.json 加载/保存用) ──
  main_city: { kind: EntityKind.MainCity, key: "main_city", label: "主城", footprint: fp(2, 2), color: 0xffd700, icon: "castle" },
  sub_city: { kind: EntityKind.SubCity, key: "sub_city", label: "副城", footprint: fp(2, 2), color: 0xffa500, icon: "castle" },
  npc_city: { kind: EntityKind.NpcCity, key: "npc_city", label: "NPC 城", footprint: fp(2, 2), color: 0xcd7f32, icon: "castle" },
  pass: { kind: EntityKind.Pass, key: "pass", label: "关隘", footprint: fp(1, 1), color: 0x8b4513, icon: "mountain" },
  ferry: { kind: EntityKind.Ferry, key: "ferry", label: "渡口", footprint: fp(1, 1), color: 0x00ced1, icon: "flag" },
  bandit: { kind: EntityKind.Bandit, key: "bandit", label: "匪帮", footprint: fp(1, 1), color: 0xdc143c, icon: "skull" },
  resource: { kind: EntityKind.Resource, key: "resource", label: "资源点", footprint: fp(1, 1), color: 0x32cd32, icon: "tree" },
  spawn: { kind: EntityKind.Spawn, key: "spawn", label: "出生点", footprint: fp(1, 1), color: 0xba55d3, icon: "portal" },
  // -- M7 City Levels --
  city_county: { kind: EntityKind.CityCounty, key: "city_county", label: "County", footprint: fp(1, 1), color: 0x888888, icon: "castle" },
  city_prefecture: { kind: EntityKind.CityPrefecture, key: "city_prefecture", label: "Prefecture", footprint: fp(2, 2), color: 0x4488cc, icon: "castle" },
  city_state_capital: { kind: EntityKind.CityStateCapital, key: "city_state_capital", label: "State Capital", footprint: fp(3, 3), color: 0xcc8844, icon: "castle" },
  city_luoyang: { kind: EntityKind.CityLuoyang, key: "city_luoyang", label: "Luoyang", footprint: fp(3, 3), color: 0xffd700, icon: "crown" },
};