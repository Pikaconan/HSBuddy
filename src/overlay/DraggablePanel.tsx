import React, { useEffect, useRef, useState } from "react";
import { GripHorizontal } from "lucide-react";
import { type OverlayLayout, type PanelPosition } from "../types/tracker";
import { type OverlayTargets } from "./targets";

export interface PanelControls {
  layout: Required<OverlayLayout>;
  locked: boolean;
  positionLocked: boolean;
  scale: number;
  onMove: (key: keyof OverlayLayout, pos: PanelPosition) => void;
  onDragEnd?: () => void;
  onDragStateChange?: (dragging: boolean) => void;
  registerInteractiveTarget?: OverlayTargets["registerInteractiveTarget"];
}

interface DraggablePanelProps extends PanelControls {
  panelKey: keyof OverlayLayout;
  title: string;
  children: React.ReactNode;
}

export const DraggablePanel: React.FC<DraggablePanelProps> = ({
  panelKey,
  layout,
  locked,
  positionLocked,
  scale,
  title,
  onMove,
  onDragEnd,
  onDragStateChange,
  registerInteractiveTarget,
  children,
}) => {
  const pos = layout[panelKey];
  const [dragging, setDragging] = useState(false);
  const cleanupRef = useRef<(() => void) | null>(null);
  const dragRef = useRef<{ startX: number; startY: number; origX: number; origY: number } | null>(
    null
  );

  useEffect(() => {
    return () => {
      cleanupRef.current?.();
      cleanupRef.current = null;
    };
  }, []);

  useEffect(() => {
    if (positionLocked && locked) {
      cleanupRef.current?.();
    }
  }, [positionLocked, locked]);

  const startDrag = (e: React.MouseEvent, isLiveDrag: boolean) => {
    if (e.button !== 0) return;
    if (isLiveDrag) {
      if (!locked || positionLocked) return;
      if (e.detail >= 2) return;
      const target = e.target as HTMLElement | null;
      if (target?.closest("button, a, input, select, textarea, [data-no-drag='true']")) {
        return;
      }
      if (target && target.scrollHeight > target.clientHeight && target.offsetWidth > target.clientWidth) {
        const rect = target.getBoundingClientRect();
        if (e.clientX >= rect.left + (target.clientLeft + target.clientWidth) * scale) {
          return;
        }
      }
    } else if (locked) {
      return;
    }
    e.preventDefault();
    e.stopPropagation();

    cleanupRef.current?.();
    dragRef.current = {
      startX: e.clientX,
      startY: e.clientY,
      origX: pos.x,
      origY: pos.y,
    };
    let dragActivated = !isLiveDrag;
    if (dragActivated) {
      setDragging(true);
    }

    const onMouseMove = (ev: MouseEvent) => {
      if (!dragRef.current) return;
      const dx = ev.clientX - dragRef.current.startX;
      const dy = ev.clientY - dragRef.current.startY;
      if (!dragActivated) {
        if (Math.hypot(dx, dy) < 3) return;
        dragActivated = true;
        setDragging(true);
        document.body.style.cursor = "grabbing";
        onDragStateChange?.(true);
      }
      const maxX = Math.max(0, window.innerWidth - 40);
      const maxY = Math.max(0, window.innerHeight - 32);
      const nx = Math.min(maxX, Math.max(0, dragRef.current.origX + dx));
      const ny = Math.min(maxY, Math.max(0, dragRef.current.origY + dy));
      onMove(panelKey, { x: Math.round(nx), y: Math.round(ny) });
    };

    let ended = false;
    const finishDrag = () => {
      if (ended) return;
      ended = true;
      dragRef.current = null;
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", finishDrag);
      window.removeEventListener("blur", finishDrag);
      cleanupRef.current = null;
      if (dragActivated) {
        setDragging(false);
        document.body.style.cursor = "";
        if (isLiveDrag) {
          onDragStateChange?.(false);
          onDragEnd?.();
        }
      }
    };

    cleanupRef.current = finishDrag;
    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", finishDrag);
    window.addEventListener("blur", finishDrag);
  };

  const liveDragEnabled = locked && !positionLocked;

  return (
    <div
      ref={liveDragEnabled ? registerInteractiveTarget?.(`drag-${panelKey}`) : undefined}
      onMouseDown={liveDragEnabled ? (e) => startDrag(e, true) : undefined}
      style={{
        left: `${pos.x}px`,
        top: `${pos.y}px`,
        transform: `scale(${scale})`,
        transformOrigin: "top left",
      }}
      className={`fixed rounded-2xl glass-panel text-slate-100 transition-shadow ${
        !locked
          ? "ring-2 ring-[#2997ff]/70 cursor-move"
          : dragging
            ? "ring-2 ring-sky-400/80 shadow-2xl z-40 cursor-grabbing select-none"
            : liveDragEnabled
              ? "cursor-default select-none"
              : ""
      }`}
    >
      {!locked && (
        <div
          onMouseDown={(e) => startDrag(e, false)}
          className="flex items-center justify-between border-b border-[#2997ff]/35 bg-[#0071e3]/20 px-2.5 py-1 rounded-t-2xl text-[10px] font-semibold text-sky-200 select-none"
        >
          <span className="flex items-center gap-1">
            <GripHorizontal className="h-3 w-3" /> {title}
          </span>
          <span>拖拽移动</span>
        </div>
      )}
      {children}
    </div>
  );
};
