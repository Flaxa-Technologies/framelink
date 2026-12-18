import React, { useEffect, useState } from "react";
import { Keyboard, RotateCcw, Trash2, X } from "lucide-react";
import { localApi, type LocalState } from "../api";
import type { Scene } from "../types";

interface Props {
  hotkeys: LocalState["hotkeys"];
  scenes: Scene[];
  portraitScenes: Scene[];
  onToast: (msg: string) => void;
  onClose: () => void;
}

function keyEventToRaw(e: KeyboardEvent): string | null {
  if (["Control", "Alt", "Shift", "Meta"].includes(e.key)) return null;
  let vk: number | null = null;
  const k = e.key;
  if (/^F([1-9]|1[0-2])$/i.test(k)) {
    vk = 0x70 + (parseInt(k.slice(1), 10) - 1);
  } else if (k.length === 1 && /[a-zA-Z0-9]/.test(k)) {
    vk = k.toUpperCase().charCodeAt(0);
  } else if (k === " ") vk = 0x20;
  else if (k === "Insert") vk = 0x2d;
  else if (k === "Delete") vk = 0x2e;
  else if (k === "Home") vk = 0x24;
  else if (k === "End") vk = 0x23;
  else if (k === "PageUp") vk = 0x21;
  else if (k === "PageDown") vk = 0x22;
  if (vk === null) return null;
  return `${e.ctrlKey ? "C+" : ""}${e.altKey ? "A+" : ""}${e.shiftKey ? "S+" : ""}${vk}`;
}

export const ShortcutsModal: React.FC<Props> = ({ hotkeys, scenes, portraitScenes, onToast, onClose }) => {
  const [listening, setListening] = useState<{ kind: "action" | "scene" | "source"; id: string } | null>(null);

  useEffect(() => {
    localApi.pauseHotkeys(Boolean(listening)).catch(() => {});
    if (!listening) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setListening(null);
        return;
      }
      const raw = keyEventToRaw(e);
      if (!raw) return;
      localApi.saveHotkey({ kind: listening.kind, id: listening.id, raw }).then(() => {
        setListening(null);
        onToast("Global shortcut saved");
      });
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      localApi.pauseHotkeys(false).catch(() => {});
    };
  }, [listening, onToast]);

  const allScenes = [...scenes, ...portraitScenes];

  const row = (kind: "action" | "scene" | "source", id: string, label: string, combo: string) => {
    const isL = listening?.kind === kind && listening?.id === id;
    return (
      <div
        key={`${kind}-${id}`}
        className="flex items-center justify-between gap-2 px-3 py-2 rounded-lg bg-white/[0.03] border border-white/[0.06]"
      >
        <span className="text-slate-200 truncate">{label}</span>
        <div className="flex items-center gap-1.5 shrink-0">
          <button
            onClick={() => setListening(isL ? null : { kind, id })}
            className={`min-w-[115px] px-3 py-1 rounded-md font-mono text-[11px] border transition ${
              isL
                ? "bg-sky-500/25 border-sky-400 text-sky-200 animate-pulse"
                : combo
                ? "bg-white/[0.06] border-white/[0.12] text-sky-300 hover:border-sky-400/50"
                : "bg-white/[0.03] border-white/[0.08] text-slate-500 hover:text-slate-300"
            }`}
          >
            {isL ? "Press key..." : combo || "Disabled"}
          </button>
          <button
            onClick={() => localApi.saveHotkey({ kind, id, raw: "none" })}
            className="p-1.5 rounded-md hover:bg-rose-500/20 text-slate-400 hover:text-rose-300"
            title="Clear / Disable shortcut"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>
    );
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-2xl max-h-[85vh] studio-panel border rounded-2xl shadow-2xl flex flex-col overflow-hidden">
        <div className="h-12 px-5 border-b border-white/[0.07] flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Keyboard className="w-4 h-4 text-sky-400" />
            <h2 className="text-sm font-semibold">Global Windows Shortcuts (Work In-Game)</h2>
          </div>
          <div className="flex items-center gap-2">
            <button
              onClick={() => localApi.resetHotkeys().then(() => onToast("Shortcuts reset to defaults"))}
              className="flex items-center gap-1 px-2.5 py-1 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] text-xs text-slate-300"
            >
              <RotateCcw className="w-3 h-3" /> Reset Defaults
            </button>
            <button onClick={onClose} className="p-1.5 rounded-lg hover:bg-white/[0.08] text-slate-400">
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-5 space-y-5 text-xs">
          <div className="space-y-1.5">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">Studio &amp; Stream Actions</div>
            {hotkeys.actions.map((a) => row("action", a.id, a.label, a.combo))}
          </div>

          <div className="space-y-1.5">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">Switch Scenes</div>
            {allScenes.map((sc) => row("scene", sc.id, `Scene: ${sc.name}`, hotkeys.scenes[sc.id]?.combo || ""))}
          </div>

          <div className="space-y-1.5">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">Hide / Unhide Sources Live</div>
            {allScenes.flatMap((sc) =>
              sc.sources.map((src) =>
                row("source", src.id, `${sc.name} → ${src.name}`, hotkeys.sources[src.id]?.combo || "")
              )
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
