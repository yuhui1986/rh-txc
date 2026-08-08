// 实体属性检查器(M2 §5.1/T3):选中实体后显示 id/kind/锚点/占地/props。
// 数据模型以 props 承载自定义属性(Record<string, unknown>);"归属(owner)"
// 作为 props.owner 存储并在此编辑(工程假设:实际模型无独立 owner 字段)。

import type { ChangeEvent } from "react";
import type { Entity } from "../document/EntityDocument";
import type { FactionWire } from "../ipc/types";
import { FactionPicker } from "./FactionPicker";
import { ENTITY_REGISTRY } from "../document/EntityRegistry";
import { CityPropertyPanel, editorIsCity } from "./CityPropertyPanel";

export function EntityInspector({
  entity,
  factions,
  onUpdateOwner,
  onUpdateProps,
}: {
  entity: Entity | null;
  factions?: FactionWire[];
  onUpdateOwner?: (id: string, owner: number) => void;
  /** M7 fix #10: city props edited as a full props object, routed through the command stack (undoable). */
  onUpdateProps?: (id: string, props: Record<string, string>) => void;
}) {
  if (!entity) {
    return (
      <div className="rounded border border-zinc-600 bg-zinc-900/95 p-3 text-sm shadow-lg">
        <div className="mb-1 font-semibold text-zinc-100">实体检查器</div>
        <div className="text-xs text-zinc-500">实体模式下点击实体可查看属性</div>
      </div>
    );
  }
  const def = ENTITY_REGISTRY[entity.typeKey];
  const owner =
    typeof entity.props.owner === "number" ? (entity.props.owner as number) : 0;
  const otherProps = Object.entries(entity.props).filter(([k]) => k !== "owner");
  const handleOwner = (e: ChangeEvent<HTMLInputElement>) => {
    const value = Number.parseInt(e.target.value, 10);
    if (Number.isFinite(value) && onUpdateOwner) {
      onUpdateOwner(entity.id, Math.max(0, Math.min(65535, value)));
    }
  };
  const row = (label: string, value: string) => (
    <div className="mb-1 flex items-center justify-between gap-2">
      <span className="text-xs text-zinc-400">{label}</span>
      <span className="text-xs text-zinc-200">{value}</span>
    </div>
  );
  return (
    <div className="rounded border border-zinc-600 bg-zinc-900/95 p-3 text-sm shadow-lg">
      <div className="mb-2 font-semibold text-zinc-100">实体检查器</div>
      {row("ID", entity.id)}
      {row("类型", def ? `${def.label} (${entity.typeKey})` : entity.typeKey)}
      {row("类别", entity.kind)}
      {row("锚点", `(${entity.tileX}, ${entity.tileY})`)}
      {row(
        "占地",
        def
          ? `${def.footprint.w}×${def.footprint.h}`
          : "?",
      )}
      <div className="mb-1 flex items-center justify-between gap-2">
        <span className="text-xs text-zinc-400">归属</span>
        {factions && factions.length > 0 ? (
          <FactionPicker
            factions={factions}
            value={owner}
            onChange={(factionId) => onUpdateOwner?.(entity.id, factionId)}
          />
        ) : (
          <input
            type="number"
            min={0}
            max={65535}
            value={owner}
            title="修改归属(0=无主),undo 可恢复"
            className="w-20 rounded border border-zinc-600 bg-zinc-800 px-1 py-0.5 text-right text-xs text-zinc-200"
            onChange={handleOwner}
          />
        )}
      </div>
      {row(
        "属性",
        otherProps.length === 0
          ? "—"
          : otherProps.map(([k, v]) => `${k}=${String(v)}`).join(", "),
      )}
      {editorIsCity(entity.typeKey) && (
        <CityPropertyPanel
          entityKind={entity.typeKey}
          props={entity.props as Record<string, string>}
          onPropsChange={(newProps) => onUpdateProps?.(entity.id, newProps)}
        />
      )}
    </div>
  );
}