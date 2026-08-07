// M3-T5 交互修复:弹窗自动关闭钩子(用户反馈:生成/校验/导出弹窗需点击才能关闭)。

import { useEffect, useRef } from "react";

/** 防抖宽限(ms):容忍鼠标短暂移出面板造成误关。 */
const CLOSE_DELAY_MS = 250;

/**
 * 弹窗自动关闭:打开后鼠标首次移入弹窗即"激活",之后移出弹窗超过宽限期
 * 自动调用 onClose;宽限期内移回则取消关闭。两种情况不自动关闭:
 * ① 焦点仍在弹窗内(键盘输入进行中);② 弹窗打开后鼠标尚未移入过
 * (纯展示面板等待用户注意,如刚弹出的校验报告)。
 *
 * @param open 弹窗当前是否打开。
 * @param onClose 关闭回调(须稳定,用 useCallback 包裹)。
 * @returns 挂在弹窗本体(absolute 定位层)上的 ref。
 */
export function useMouseLeaveClose(open: boolean, onClose: () => void) {
  const popoverRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    if (!open) return;
    const el = popoverRef.current;
    if (!el) return;
    let entered = false;
    let timer: number | undefined;
    const schedule = () => {
      if (!entered || timer !== undefined) return;
      timer = window.setTimeout(() => {
        timer = undefined;
        const active = document.activeElement;
        if (active && el.contains(active)) return;
        onClose();
      }, CLOSE_DELAY_MS);
    };
    const onEnter = () => {
      entered = true;
      if (timer !== undefined) {
        window.clearTimeout(timer);
        timer = undefined;
      }
    };
    el.addEventListener("mouseenter", onEnter);
    el.addEventListener("mouseleave", schedule);
    return () => {
      if (timer !== undefined) window.clearTimeout(timer);
      el.removeEventListener("mouseenter", onEnter);
      el.removeEventListener("mouseleave", schedule);
    };
  }, [open, onClose]);
  return popoverRef;
}
