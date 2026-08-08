/**
 * M2-T1: 实体类型定义（设计文档 §5.1）。
 * 独立成模块,避免 EntityDocument ↔ EntityRegistry 循环引用。
 */

export enum EntityKind {
  Building = "building",
  District = "district",
  ResourceNode = "resource_node",
  NpcSpawn = "npc_spawn",
  EnemySpawn = "enemy_spawn",
  SpawnPortal = "spawn_portal",
  Waypoint = "waypoint",
  Special = "special",
  // M6 原生种类(map-core EntityKind):entities.json 直接加载/保存
  MainCity = "main_city",
  SubCity = "sub_city",
  NpcCity = "npc_city",
  Pass = "pass",
  Ferry = "ferry",
  Bandit = "bandit",
  Resource = "resource",
  Spawn = "spawn",
  // M7 城池等级
  CityCounty = "city_county",
  CityPrefecture = "city_prefecture",
  CityStateCapital = "city_state_capital",
  CityLuoyang = "city_luoyang",
}

/** 占地尺寸（tile 数）;offset 为相对锚点 tile 的偏移。 */
export interface Footprint {
  w: number;
  h: number;
  offsetX: number;
  offsetY: number;
}

export interface Entity {
  /** 自增字符串 id（避免引入服务端依赖）。 */
  id: string;
  kind: EntityKind;
  /** ENTITY_REGISTRY 键。 */
  typeKey: string;
  tileX: number;
  tileY: number;
  props: Record<string, unknown>;
}

export interface EntityTypeDef {
  kind: EntityKind;
  key: string;
  label: string;
  footprint: Footprint;
  color: number;
  icon: string;
}

/** 地图边界（tile 数）,字段命名与 MapInfo.width/height 一致。 */
export interface MapBounds {
  width: number;
  height: number;
}