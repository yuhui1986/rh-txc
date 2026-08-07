// Command 接口与命令栈(M1 §8.1)。

import type { AffectedChunk, MapDocument } from "./MapDocument";

export interface Command {
  /** 命令名称(用于 undo/redo 显示)。 */
  readonly name: string;

  /** 执行命令,返回受影响的 chunk 列表。 */
  apply(doc: MapDocument): AffectedChunk[];

  /** 撤销命令。 */
  revert(doc: MapDocument): void;

  /**
   * 合并两条命令(可选)。连续的小修改可以合并为一条大命令,
   * 减少 undo 栈深度。返回 null 表示不可合并。
   */
  merge?(other: Command): Command | null;
}

interface CommandEntry {
  cmd: Command;
  /** apply 时的受影响 chunk 记录(含 oldTerrain 快照,供 revert)。 */
  affected: AffectedChunk[];
}

export class CommandStack {
  private undoStack: CommandEntry[] = [];
  private redoStack: CommandEntry[] = [];

  /** 执行命令并压入 undo 栈,清空 redo 分支。 */
  execute(cmd: Command, doc: MapDocument): AffectedChunk[] {
    const affected = cmd.apply(doc);
    this.undoStack.push({ cmd, affected });
    this.redoStack = [];
    return affected;
  }

  /** 撤销;返回需要重绘纹理的 chunk(null 表示无可撤销命令)。 */
  undo(doc: MapDocument): AffectedChunk[] | null {
    const entry = this.undoStack.pop();
    if (!entry) {
      return null;
    }
    entry.cmd.revert(doc);
    this.redoStack.push(entry);
    return entry.affected;
  }

  /** 重做;重新 apply 并刷新 oldTerrain 快照。 */
  redo(doc: MapDocument): AffectedChunk[] | null {
    const entry = this.redoStack.pop();
    if (!entry) {
      return null;
    }
    const affected = entry.cmd.apply(doc);
    this.undoStack.push({ cmd: entry.cmd, affected });
    return affected;
  }

  canUndo(): boolean {
    return this.undoStack.length > 0;
  }

  canRedo(): boolean {
    return this.redoStack.length > 0;
  }
}
