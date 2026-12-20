import React, { useRef } from "react";
import { GripHorizontal } from "lucide-react";
import { type OverlayLayout, type PanelPosition } from "../types/tracker";

export interface PanelControls {
  layout: Required<OverlayLayout>;
  locked: boolean;
  scale: number;
  onMove: (key: keyof OverlayLayout, pos: PanelPosition) => void;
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
  scale,
  title,
  onMove,
  children,
}) => {
  const pos = layout[panelKey];
  const dragRef = useRef<{ startX: number; startY: number; origX: number; origY: number } | null>(
    null
  );

  const handleMouseDown = (e: React.MouseEvent) => {
    if (locked) return;
    e.preventDefault();
    dragRef.current = {
      startX: e.clientX,
      startY: e.clientY,
      origX: pos.x,
      origY: pos.y,
    };
    const onMouseMove = (ev: MouseEvent) => {
      if (!dragRef.current) return;
      const nx = Math.max(0, dragRef.current.origX + (ev.clientX - dragRef.current.startX));
      const ny = Math.max(0, dragRef.current.origY + (ev.clientY - dragRef.current.startY));
      onMove(panelKey, { x: Math.round(nx), y: Math.round(ny) });
    };
    const onMouseUp = () => {
      dragRef.current = null;
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
    };
    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
  };

  return (
    <div
      style={{
        left: `${pos.x}px`,
        top: `${pos.y}px`,
        transform: `scale(${scale})`,
        transformOrigin: "top left",
      }}
      className={`fixed rounded-2xl glass-panel text-slate-100 transition-shadow ${
        !locked ? "ring-2 ring-[#2997ff]/70 cursor-move" : ""
      }`}
    >
      {!locked && (
        <div
          onMouseDown={handleMouseDown}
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
