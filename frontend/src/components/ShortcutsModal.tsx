import React, { useEffect, useMemo, useRef, useState } from "react";
import { Eye, EyeOff, Keyboard, Layers, RotateCcw, Search, Trash2, X } from "lucide-react";
import { localApi, type LocalState } from "../api";
import type { Scene } from "../types";
import { keyEventToRaw } from "../utils/hotkeyCapture";

export type HotkeyKind = "action" | "scene" | "source" | "source_show" | "source_hide";
export type HotkeyTab = "sources" | "scenes" | "actions" | "all";

interface EditorProps {
  hotkeys: LocalState["hotkeys"];
  scenes: Scene[];
  portraitScenes: Scene[];
  initialTab?: HotkeyTab;
  focusSourceId?: string | null;
  focusSceneId?: string | null;
  onHotkeysUpdated?: (hk: LocalState["hotkeys"]) => void;
  onToast: (msg: string) => void;
}

export const HotkeysEditor: React.FC<EditorProps> = ({
  hotkeys,
  scenes,
  portraitScenes,
  initialTab = "sources",
  focusSourceId = null,
  focusSceneId = null,
  onHotkeysUpdated,
  onToast,
}) => {
  const [tab, setTab] = useState<HotkeyTab>(
    focusSourceId ? "sources" : focusSceneId ? "scenes" : initialTab
  );
  const [query, setQuery] = useState("");
  const [listening, setListening] = useState<{ kind: HotkeyKind; id: string } | null>(null);
  const focusRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (focusSourceId || focusSceneId) {
      window.setTimeout(() => {
        focusRef.current?.scrollIntoView({ behavior: "smooth", block: "center" });
      }, 60);
    }
  }, [focusSourceId, focusSceneId]);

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
      localApi
        .saveHotkey({ kind: listening.kind, id: listening.id, raw })
        .then((res) => {
          if (res?.hotkeys && onHotkeysUpdated) onHotkeysUpdated(res.hotkeys);
          setListening(null);
          onToast("Global shortcut saved");
        })
        .catch(() => setListening(null));
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      localApi.pauseHotkeys(false).catch(() => {});
    };
  }, [listening, onHotkeysUpdated, onToast]);

  const clearKey = (kind: HotkeyKind, id: string) => {
    localApi.saveHotkey({ kind, id, raw: "none" }).then((res) => {
      if (res?.hotkeys && onHotkeysUpdated) onHotkeysUpdated(res.hotkeys);
      onToast("Shortcut cleared");
    });
  };

  const resetAll = () => {
    localApi.resetHotkeys().then((res) => {
      if (res?.hotkeys && onHotkeysUpdated) onHotkeysUpdated(res.hotkeys);
      onToast("Shortcuts reset to defaults");
    });
  };

  const allSceneEntries = useMemo(
    () => [
      ...scenes.map((sc) => ({ sc, orient: "16:9" as const })),
      ...portraitScenes.map((sc) => ({ sc, orient: "9:16" as const })),
    ],
    [scenes, portraitScenes]
  );

  const allSourceEntries = useMemo(
    () =>
      allSceneEntries.flatMap(({ sc, orient }) =>
        sc.sources.map((src) => ({ sc, orient, src }))
      ),
    [allSceneEntries]
  );

  const q = query.trim().toLowerCase();
  const filteredSources = q
    ? allSourceEntries.filter(
        ({ sc, src }) =>
          src.name.toLowerCase().includes(q) ||
          sc.name.toLowerCase().includes(q) ||
          src.type.toLowerCase().includes(q)
      )
    : allSourceEntries;

  const filteredScenes = q
    ? allSceneEntries.filter(({ sc }) => sc.name.toLowerCase().includes(q))
    : allSceneEntries;

  const filteredActions = q
    ? hotkeys.actions.filter((a) => a.label.toLowerCase().includes(q))
    : hotkeys.actions;

  const keyButton = (kind: HotkeyKind, id: string, combo: string, placeholder = "Click to bind") => {
    const isL = listening?.kind === kind && listening?.id === id;
    return (
      <div className="flex items-center gap-1 shrink-0">
        <button
          type="button"
          onClick={() => setListening(isL ? null : { kind, id })}
          className={`min-w-[104px] px-2.5 py-1 rounded-[3px] font-mono text-[11px] border transition ${
            isL
              ? "bg-sky-500/25 border-sky-400 text-sky-200 animate-pulse"
              : combo
              ? "bg-[#1a2232] border-sky-500/45 text-sky-300 hover:border-sky-400"
              : "bg-[#161920] border-[#2e3442] text-[#7c8494] hover:text-[#cfd5e0] hover:border-[#4b5568]"
          }`}
        >
          {isL ? "Press key..." : combo || placeholder}
        </button>
        {combo && (
          <button
            type="button"
            onClick={() => clearKey(kind, id)}
            className="p-1 rounded-[3px] hover:bg-rose-500/20 text-[#7c8494] hover:text-rose-300"
            title="Clear / Disable shortcut"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </button>
        )}
      </div>
    );
  };

  return (
    <div className="flex flex-col flex-1 min-h-0">
      {/* Tabs + Search + Reset */}
      <div className="px-4 py-2.5 border-b border-[#252933] bg-[#181b21] flex flex-wrap items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-1">
          {(
            [
              ["sources", `Sources (${allSourceEntries.length})`],
              ["scenes", `Scenes (${allSceneEntries.length})`],
              ["actions", `Studio Actions (${hotkeys.actions.length})`],
              ["all", "All"],
            ] as const
          ).map(([id, lbl]) => (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id)}
              className={`px-2.5 py-1 rounded-[3px] text-[11px] font-medium transition ${
                tab === id
                  ? "bg-[#2b5ea8] text-white"
                  : "bg-[#21252e] text-[#9aa1ae] hover:text-white hover:bg-[#2a2f3b]"
              }`}
            >
              {lbl}
            </button>
          ))}
        </div>

        <div className="flex items-center gap-2">
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-[#7c8494] absolute left-2 top-1/2 -translate-y-1/2" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Filter sources, scenes..."
              className="w-44 pl-7 pr-2 py-1 rounded-[3px] bg-[#12141a] border border-[#2d323e] text-[11px] text-[#e2e5eb] outline-none focus:border-sky-500/60"
            />
          </div>
          <button
            type="button"
            onClick={resetAll}
            className="flex items-center gap-1 px-2.5 py-1 rounded-[3px] bg-[#252932] hover:bg-[#313642] border border-[#353b48] text-[11px] text-[#cfd5e0]"
            title="Reset all hotkeys to defaults"
          >
            <RotateCcw className="w-3 h-3" /> Reset
          </button>
        </div>
      </div>

      {/* Tip bar */}
      <div className="px-4 py-1.5 bg-[#14171d] border-b border-[#222630] text-[10px] text-[#8d96a6] flex items-center justify-between shrink-0">
        <span>
          Click any slot and press any key (Letters, Numbers, <b>Numpad 0–9</b>, <b>F1–F24</b>, Arrows, Punctuation, or <b>Ctrl/Alt/Shift + Key</b>). Press <b>Esc</b> to cancel.
        </span>
        <span className="text-sky-400/90 font-medium">Works In-Game Globally</span>
      </div>

      {/* Scrollable Bindings List */}
      <div className="flex-1 overflow-y-auto p-4 space-y-5 text-xs">
        {(tab === "sources" || tab === "all") && (
          <div className="space-y-2">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-[#8d96a6] flex items-center gap-1.5">
              <Eye className="w-3.5 h-3.5 text-sky-400" />
              Hide / Show Sources Live
            </div>
            {filteredSources.length === 0 ? (
              <div className="px-3 py-4 rounded bg-[#181b22] border border-[#262b36] text-[#7c8494] text-center">
                No matching sources found. Add sources in the Sources dock first.
              </div>
            ) : (
              filteredSources.map(({ sc, orient, src }) => {
                const isFocused = focusSourceId === src.id;
                const toggleCombo = hotkeys.sources?.[src.id]?.combo || "";
                const showCombo = hotkeys.sources_show?.[src.id]?.combo || "";
                const hideCombo = hotkeys.sources_hide?.[src.id]?.combo || "";
                return (
                  <div
                    key={`src-card-${sc.id}-${src.id}`}
                    ref={isFocused ? focusRef : undefined}
                    className={`p-3 rounded-lg border space-y-2 transition ${
                      isFocused
                        ? "bg-[#1a2436] border-sky-400/70 ring-1 ring-sky-400/40"
                        : "bg-[#191c23] border-[#292e3a]"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-2 min-w-0">
                        {src.enabled ? (
                          <Eye className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                        ) : (
                          <EyeOff className="w-3.5 h-3.5 text-[#7c8494] shrink-0" />
                        )}
                        <span className="font-semibold text-[#e6eaf0] truncate">{src.name}</span>
                        <span className="px-1.5 py-0.5 rounded bg-[#252a35] text-[#9aa1ae] text-[10px] uppercase shrink-0">
                          {src.type}
                        </span>
                      </div>
                      <span className="text-[10px] text-[#7c8494] shrink-0">
                        {sc.name} ({orient})
                      </span>
                    </div>

                    <div className="grid grid-cols-1 sm:grid-cols-3 gap-2 pt-1 border-t border-[#242834]">
                      <div className="flex items-center justify-between gap-1.5 bg-[#13161c] px-2 py-1.5 rounded border border-[#232833]">
                        <span className="text-[10px] text-[#aeb6c4] font-medium">Toggle</span>
                        {keyButton("source", src.id, toggleCombo, "Bind Toggle")}
                      </div>
                      <div className="flex items-center justify-between gap-1.5 bg-[#13161c] px-2 py-1.5 rounded border border-[#232833]">
                        <span className="text-[10px] text-emerald-400/90 font-medium">Show</span>
                        {keyButton("source_show", src.id, showCombo, "Optional")}
                      </div>
                      <div className="flex items-center justify-between gap-1.5 bg-[#13161c] px-2 py-1.5 rounded border border-[#232833]">
                        <span className="text-[10px] text-amber-300/90 font-medium">Hide</span>
                        {keyButton("source_hide", src.id, hideCombo, "Optional")}
                      </div>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        )}

        {(tab === "scenes" || tab === "all") && (
          <div className="space-y-1.5">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-[#8d96a6] flex items-center gap-1.5">
              <Layers className="w-3.5 h-3.5 text-sky-400" />
              Switch Scenes
            </div>
            {filteredScenes.map(({ sc, orient }) => {
              const isFocused = focusSceneId === sc.id;
              return (
                <div
                  key={`scene-${sc.id}`}
                  ref={isFocused ? focusRef : undefined}
                  className={`flex items-center justify-between gap-2 px-3 py-2 rounded-lg border ${
                    isFocused
                      ? "bg-[#1a2436] border-sky-400/70"
                      : "bg-[#191c23] border-[#292e3a]"
                  }`}
                >
                  <div className="flex items-center gap-2 min-w-0">
                    <span className="text-[#e2e5eb] font-medium truncate">{sc.name}</span>
                    <span className="px-1.5 py-0.5 rounded bg-[#252a35] text-[#8d96a6] text-[10px] font-mono">
                      {orient}
                    </span>
                  </div>
                  {keyButton("scene", sc.id, hotkeys.scenes?.[sc.id]?.combo || "", "Disabled")}
                </div>
              );
            })}
          </div>
        )}

        {(tab === "actions" || tab === "all") && (
          <div className="space-y-1.5">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-[#8d96a6] flex items-center gap-1.5">
              <Keyboard className="w-3.5 h-3.5 text-sky-400" />
              Studio &amp; Stream Actions
            </div>
            {filteredActions.map((a) => (
              <div
                key={`action-${a.id}`}
                className="flex items-center justify-between gap-2 px-3 py-2 rounded-lg bg-[#191c23] border border-[#292e3a]"
              >
                <span className="text-[#e2e5eb] truncate">{a.label}</span>
                {keyButton("action", a.id, a.combo, "Disabled")}
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
};

interface ModalProps extends EditorProps {
  onClose: () => void;
}

export const ShortcutsModal: React.FC<ModalProps> = ({ onClose, ...editorProps }) => {
  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-xs flex items-center justify-center p-4">
      <div className="w-full max-w-3xl max-h-[86vh] bg-[#14171d] border border-[#303746] rounded-xl shadow-2xl flex flex-col overflow-hidden">
        <div className="h-11 px-4 border-b border-[#252933] bg-[#1c2028] flex items-center justify-between shrink-0">
          <div className="flex items-center gap-2">
            <Keyboard className="w-4 h-4 text-sky-400" />
            <h2 className="text-sm font-semibold text-[#e6eaf0]">Global Hotkeys — Sources, Scenes &amp; Studio</h2>
          </div>
          <button
            onClick={onClose}
            className="p-1.5 rounded hover:bg-[#2a303d] text-[#9aa1ae] hover:text-white"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <HotkeysEditor {...editorProps} />
      </div>
    </div>
  );
};
