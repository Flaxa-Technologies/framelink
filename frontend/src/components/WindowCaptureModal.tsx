import React, { useEffect, useState } from "react";
import { AppWindow, Check, EyeOff, Monitor, Power, RefreshCw, Search, ShieldCheck, X } from "lucide-react";
import { localApi, type LocalWindowCaptureState } from "../api";

interface Props {
  wincap: LocalWindowCaptureState;
  onToast: (msg: string) => void;
  onClose: () => void;
}

export const WindowCaptureModal: React.FC<Props> = ({ wincap, onToast, onClose }) => {
  const [query, setQuery] = useState("");
  const { cfg, status, monitors, windows } = wincap;

  useEffect(() => {
    localApi.wincapRefresh().catch(() => {});
  }, []);

  const setCfg = (patch: Record<string, unknown>) => {
    localApi.wincapConfig(patch).catch(() => {});
  };

  const filtered = windows.filter((w) => {
    const q = query.trim().toLowerCase();
    if (!q) return true;
    return w.title.toLowerCase().includes(q) || w.process_name.toLowerCase().includes(q);
  });

  const selectWindow = (hwnd: number, title: string) => {
    setCfg({ enabled: true, target_hwnd: hwnd, target_title: title });
    onToast(`Window Capture → "${title}"`);
  };

  return (
    <div
      onContextMenu={(e) => e.preventDefault()}
      className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-4"
    >
      <div className="w-full max-w-2xl max-h-[88vh] studio-panel border rounded-[4px] shadow-2xl flex flex-col overflow-hidden text-[12px]">
        {/* Header */}
        <div className="h-9 px-3 bg-[#2a2e36] border-b border-[#14161a] flex items-center justify-between shrink-0">
          <div className="flex items-center gap-2 font-semibold text-[#e2e5eb]">
            <AppWindow className="w-4 h-4 text-[#60a5fa]" />
            <span>Game / Window Capture → Capture Card (Single-Monitor Privacy Mode)</span>
          </div>
          <div className="flex items-center gap-1.5">
            <button
              onClick={() => localApi.wincapRefresh().then(() => onToast("Refreshed open windows & displays"))}
              className="px-2 py-0.5 app-btn text-[11px] flex items-center gap-1"
            >
              <RefreshCw className="w-3 h-3" /> Refresh
            </button>
            <button onClick={onClose} className="p-1 rounded-[2px] hover:bg-[#383e4b] text-[#9aa1ae]">
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-4 space-y-3.5 text-xs">
          {/* Master Toggle + Live Status */}
          <div className="p-3 rounded-[3px] studio-card space-y-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <button
                onClick={() => setCfg({ enabled: !cfg.enabled })}
                className={`px-3.5 py-2 rounded-[3px] border font-semibold flex items-center gap-2 transition ${
                  cfg.enabled
                    ? "bg-[#15803d]/40 border-[#22c55e] text-[#86efac]"
                    : "bg-[#252932] border-[#3c4250] text-[#cbd2de] hover:text-white"
                }`}
              >
                <Power className="w-4 h-4" />
                <span>{cfg.enabled ? "Window / Game Capture: ON" : "Window / Game Capture: OFF (Entire Display)"}</span>
              </button>

              {cfg.enabled && (
                <button
                  onClick={() => {
                    setCfg({ target_hwnd: 0, target_title: "" });
                    onToast("Capture Card holding black privacy screen");
                  }}
                  className="px-2.5 py-1.5 app-btn flex items-center gap-1.5 text-[11px]"
                  title="Send pure black to Capture Card without turning off Window Capture"
                >
                  <EyeOff className="w-3.5 h-3.5 text-amber-300" /> Black Privacy Screen
                </button>
              )}
            </div>

            <div className="flex items-center gap-2 text-[11px] text-[#93c5fd]">
              <ShieldCheck className="w-3.5 h-3.5 text-[#4ade80] shrink-0" />
              <span>{status.status_msg || (cfg.enabled ? "Active" : "Disabled — Capture Card mirrors entire display")}</span>
            </div>

            {status.error && (
              <div className="p-2 rounded-[2px] bg-[#7f1d1d]/35 border border-[#dc2626]/60 text-rose-200 text-[11px] flex flex-wrap items-center justify-between gap-2">
                <span>{status.error}</span>
                {status.needs_extend && (
                  <button
                    onClick={() => localApi.wincapDisplayMode("extend").then(() => onToast("Switching HDMI to Extended Display..."))}
                    className="px-2.5 py-1 app-btn-primary text-[11px] shrink-0"
                  >
                    Extend to Capture Display Now
                  </button>
                )}
              </div>
            )}
          </div>

          {/* Open Games & Windows Picker */}
          <div className="p-3 rounded-[3px] studio-card space-y-2">
            <div className="flex items-center justify-between gap-2">
              <span className="font-semibold text-[#e2e5eb]">Select Game or Window to Send to Capture Card</span>
              <div className="relative w-52">
                <Search className="w-3 h-3 text-[#7c8494] absolute left-2 top-1/2 -translate-y-1/2" />
                <input
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder="Filter windows..."
                  className="w-full studio-input pl-6 pr-2 py-1 text-[11px]"
                />
              </div>
            </div>

            <div className="max-h-52 overflow-y-auto space-y-1 bg-[#14161b] border border-[#2d323d] p-1.5 rounded-[2px]">
              {filtered.length === 0 ? (
                <div className="text-center py-6 text-[#7a8291] text-[11px]">
                  No matching windows found. Open your game (Borderless Windowed or Windowed) and click Refresh.
                </div>
              ) : (
                filtered.map((w) => {
                  const selected = cfg.enabled && cfg.target_hwnd === w.hwnd;
                  return (
                    <button
                      key={w.hwnd}
                      onClick={() => selectWindow(w.hwnd, w.title)}
                      className={`w-full px-2.5 py-1.5 rounded-[2px] text-left flex items-center justify-between gap-2 transition ${
                        selected
                          ? "bg-[#2b5ea8] text-white"
                          : "hover:bg-[#232730] text-[#dfe3ea]"
                      }`}
                    >
                      <div className="min-w-0 flex items-center gap-2">
                        {selected && <Check className="w-3.5 h-3.5 shrink-0" />}
                        <div className="min-w-0">
                          <div className="font-medium truncate">{w.title}</div>
                          <div className={`text-[10px] font-mono ${selected ? "text-blue-100" : "text-[#8d96a6]"}`}>
                            {w.process_name || "app"} · {w.width}×{w.height}
                          </div>
                        </div>
                      </div>
                      <span className="text-[10px] font-mono shrink-0 opacity-80">
                        {selected ? "CAPTURING" : "Select"}
                      </span>
                    </button>
                  );
                })
              )}
            </div>
          </div>

          {/* Capture Display & Options */}
          <div className="p-3 rounded-[3px] studio-card space-y-2.5 text-[11px]">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 font-semibold text-[#e2e5eb]">
                <Monitor className="w-3.5 h-3.5 text-[#60a5fa]" />
                <span>Capture Card Output Display ({monitors.length} detected)</span>
              </div>
              <div className="flex items-center gap-1.5">
                <button
                  onClick={() => localApi.wincapDisplayMode("extend").then(() => onToast("Switched to Extended Display"))}
                  className="px-2 py-0.5 app-btn text-[10px]"
                  title="Switch Windows Display to Extend (Win+P -> Extend)"
                >
                  Extend Display
                </button>
                <button
                  onClick={() => {
                    setCfg({ enabled: false });
                    localApi.wincapDisplayMode("clone").then(() => onToast("Restored Full Display Mirror"));
                  }}
                  className="px-2 py-0.5 app-btn text-[10px]"
                  title="Switch Windows Display back to Duplicate / Mirror Entire Display"
                >
                  Mirror Entire Display
                </button>
              </div>
            </div>

            <select
              value={cfg.target_monitor}
              onChange={(e) => setCfg({ target_monitor: e.target.value })}
              className="w-full studio-input px-2 py-1.5 text-[11px]"
            >
              <option value="">Auto-Select External / Capture Card Display (Recommended)</option>
              {monitors.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.name} ({m.id})
                </option>
              ))}
            </select>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-2 pt-1 text-[#cbd2de]">
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={cfg.auto_switch_display}
                  onChange={(e) => setCfg({ auto_switch_display: e.target.checked })}
                  className="accent-[#3b82f6]"
                />
                <span>Auto-Extend on ON &amp; Mirror Full Display on OFF</span>
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={cfg.client_area_only}
                  onChange={(e) => setCfg({ client_area_only: e.target.checked })}
                  className="accent-[#3b82f6]"
                />
                <span>Crop Titlebar &amp; Window Borders (Game Area Only)</span>
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={cfg.stretch_fill}
                  onChange={(e) => setCfg({ stretch_fill: e.target.checked })}
                  className="accent-[#3b82f6]"
                />
                <span>Stretch Window to Fill 16:9 (instead of Keep Aspect)</span>
              </label>
            </div>
          </div>

          <div className="text-[11px] text-[#8d96a6] leading-relaxed">
            <b>Tip for 1-monitor laptops:</b> Run your game in <b>Borderless Windowed</b> or <b>Windowed</b> mode (do not minimize it). You can freely Alt+Tab to FrameLink, Discord, or Chrome — your Capture Card keeps receiving <b>ONLY your game at 60 FPS (0% CPU)</b>, and you can watch it live inside FrameLink&apos;s preview!
          </div>
        </div>
      </div>
    </div>
  );
};
