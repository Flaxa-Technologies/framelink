import React, { useEffect, useLayoutEffect, useRef, useState } from "react";

export interface ContextMenuItem {
  label?: string;
  shortcut?: string;
  icon?: React.ReactNode;
  danger?: boolean;
  disabled?: boolean;
  divider?: boolean;
  onClick?: () => void;
}

interface Props {
  x: number;
  y: number;
  items: ContextMenuItem[];
  onClose: () => void;
}

export const ContextMenu: React.FC<Props> = ({ x, y, items, onClose }) => {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: x, top: y });

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const maxX = window.innerWidth - rect.width - 8;
    const maxY = window.innerHeight - rect.height - 8;
    setPos({
      left: Math.max(6, Math.min(x, maxX)),
      top: Math.max(6, Math.min(y, maxY)),
    });
  }, [x, y]);

  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("mousedown", onDown, true);
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("blur", onClose);
    return () => {
      window.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("blur", onClose);
    };
  }, [onClose]);

  return (
    <div
      ref={ref}
      onContextMenu={(e) => e.preventDefault()}
      style={{ left: pos.left, top: pos.top }}
      className="fixed z-[100] min-w-[205px] py-1 bg-[#232730] border border-[#3d4452] rounded-[4px] shadow-[0_10px_30px_rgba(0,0,0,0.65)] text-[11px] text-[#e2e5eb]"
    >
      {items.map((it, i) =>
        it.divider ? (
          <div key={`div-${i}`} className="my-1 border-t border-[#343a47]" />
        ) : (
          <button
            key={`${it.label}-${i}`}
            disabled={it.disabled}
            onClick={() => {
              if (!it.disabled) {
                it.onClick?.();
                onClose();
              }
            }}
            className={`w-full px-2.5 py-1.5 flex items-center justify-between gap-4 text-left transition-colors ${
              it.disabled
                ? "text-[#636b78] cursor-default"
                : it.danger
                ? "text-[#f87171] hover:bg-[#7f1d1d]/60 hover:text-white"
                : "text-[#dfe3ea] hover:bg-[#2b5ea8] hover:text-white"
            }`}
          >
            <span className="flex items-center gap-2 truncate">
              <span className="w-3.5 h-3.5 flex items-center justify-center shrink-0 opacity-85">
                {it.icon}
              </span>
              <span>{it.label}</span>
            </span>
            {it.shortcut && <span className="text-[10px] text-[#8d96a6] font-mono">{it.shortcut}</span>}
          </button>
        )
      )}
    </div>
  );
};
