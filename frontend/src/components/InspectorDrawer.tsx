import React, { useEffect, useState } from "react";
import { Globe, Keyboard, Trash2, Upload, X } from "lucide-react";
import { api, localApi, type LocalState } from "../api";
import type { AssetItem, SceneSource } from "../types";
import { keyEventToRaw } from "../utils/hotkeyCapture";

interface Props {
  source: SceneSource;
  assets: AssetItem[];
  desktop?: boolean;
  hotkeys?: LocalState["hotkeys"];
  onHotkeysUpdated?: (hk: LocalState["hotkeys"]) => void;
  onChange: (patch: Partial<SceneSource>) => void;
  onAssetsChanged: () => void;
  onToast: (msg: string) => void;
  onClose: () => void;
}

export const InspectorDrawer: React.FC<Props> = ({
  source,
  assets,
  desktop,
  hotkeys,
  onHotkeysUpdated,
  onChange,
  onAssetsChanged,
  onToast,
  onClose,
}) => {
  const [busy, setBusy] = useState(false);
  const [listeningKind, setListeningKind] = useState<"source" | "source_show" | "source_hide" | null>(null);

  useEffect(() => {
    setListeningKind(null);
  }, [source.id]);

  useEffect(() => {
    if (!desktop) return;
    localApi.pauseHotkeys(Boolean(listeningKind)).catch(() => {});
    if (!listeningKind) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setListeningKind(null);
        return;
      }
      const raw = keyEventToRaw(e);
      if (!raw) return;
      localApi
        .saveHotkey({ kind: listeningKind, id: source.id, raw })
        .then((res) => {
          if (res?.hotkeys && onHotkeysUpdated) onHotkeysUpdated(res.hotkeys);
          setListeningKind(null);
          onToast(`Keybind saved for ${source.name}`);
        })
        .catch(() => setListeningKind(null));
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      localApi.pauseHotkeys(false).catch(() => {});
    };
  }, [desktop, listeningKind, source.id, source.name, onHotkeysUpdated, onToast]);

  const clearBind = (kind: "source" | "source_show" | "source_hide") => {
    localApi.saveHotkey({ kind, id: source.id, raw: "none" }).then((res) => {
      if (res?.hotkeys && onHotkeysUpdated) onHotkeysUpdated(res.hotkeys);
      onToast("Source keybind cleared");
    });
  };

  const handleUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setBusy(true);
    try {
      const item = await api.uploadAsset(file);
      onChange({ asset_path: item.filename });
      onAssetsChanged();
      onToast(`Uploaded ${item.filename}`);
    } catch (err) {
      onToast(`Upload failed: ${(err as Error).message}`);
    } finally {
      setBusy(false);
    }
  };

  const handleRenderBrowser = async () => {
    setBusy(true);
    try {
      const res = await api.renderBrowser(source.id, {
        title: source.name,
        url: source.url || "",
        html_content: source.html_content || "",
        width: source.width || 640,
        height: source.height || 180,
        live: Boolean(source.live),
        refresh_fps: source.refresh_fps || 1,
      });
      onChange({ asset_path: res.rendered });
      onAssetsChanged();
      onToast("Browser overlay rendered live");
    } catch (err) {
      onToast(`Render error: ${(err as Error).message}`);
    } finally {
      setBusy(false);
    }
  };

  const matchingAssets = assets.filter((a) => (source.type === "video" ? a.kind === "video" : a.kind === "image"));

  return (
    <aside className="w-80 shrink-0 bg-[#0e121b] border-l border-[#1d2638] flex flex-col min-h-0">
      <div className="h-10 px-3 border-b border-[#1d2638] flex items-center justify-between">
        <div className="flex items-center gap-2 min-w-0">
          <span className="px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-400 text-[10px] font-semibold uppercase">
            {source.type}
          </span>
          <span className="text-xs font-semibold truncate">{source.name}</span>
        </div>
        <button onClick={onClose} className="p-1 rounded hover:bg-[#1b2336] text-slate-400">
          <X className="w-4 h-4" />
        </button>
      </div>

      <div className="flex-1 overflow-y-auto p-3 space-y-4 text-xs">
        <div>
          <label className="block text-[11px] text-slate-400 mb-1">Source Name</label>
          <input
            value={source.name}
            onChange={(e) => onChange({ name: e.target.value })}
            className="w-full bg-[#141a27] border border-[#253149] rounded px-2.5 py-1.5 text-slate-100"
          />
        </div>

        {desktop && hotkeys && (
          <div className="p-2.5 rounded-lg bg-[#121722] border border-[#232d42] space-y-2">
            <div className="flex items-center justify-between text-[11px] font-semibold text-sky-300">
              <span className="flex items-center gap-1.5">
                <Keyboard className="w-3.5 h-3.5" /> Hide / Show Keybinds
              </span>
              <span className="text-[9px] font-normal text-slate-400">In-Game Global</span>
            </div>
            {(
              [
                ["source", "Toggle Hide / Show", hotkeys.sources?.[source.id]?.combo || ""],
                ["source_show", "Show Only", hotkeys.sources_show?.[source.id]?.combo || ""],
                ["source_hide", "Hide Only", hotkeys.sources_hide?.[source.id]?.combo || ""],
              ] as const
            ).map(([kind, lbl, combo]) => {
              const isL = listeningKind === kind;
              return (
                <div key={kind} className="flex items-center justify-between gap-2">
                  <span className="text-[11px] text-slate-300">{lbl}</span>
                  <div className="flex items-center gap-1">
                    <button
                      type="button"
                      onClick={() => setListeningKind(isL ? null : kind)}
                      className={`min-w-[92px] px-2 py-1 rounded font-mono text-[10px] border transition ${
                        isL
                          ? "bg-sky-500/25 border-sky-400 text-sky-200 animate-pulse"
                          : combo
                          ? "bg-[#192335] border-sky-500/50 text-sky-300 hover:border-sky-400"
                          : "bg-[#0d1119] border-[#253149] text-slate-500 hover:text-slate-200"
                      }`}
                    >
                      {isL ? "Press key..." : combo || "Not set"}
                    </button>
                    {combo && (
                      <button
                        type="button"
                        onClick={() => clearBind(kind)}
                        className="p-1 rounded hover:bg-rose-500/20 text-slate-400 hover:text-rose-300"
                        title="Clear keybind"
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}

        <div className="grid grid-cols-2 gap-2">
          {(
            [
              ["X", "x", source.x],
              ["Y", "y", source.y],
              ["Width", "width", source.width],
              ["Height", "height", source.height],
            ] as const
          ).map(([lbl, key, val]) => (
            <div key={key}>
              <label className="block text-[10px] text-slate-400 mb-0.5">{lbl}</label>
              <input
                type="number"
                value={val}
                onChange={(e) => onChange({ [key]: Number(e.target.value) || 0 })}
                className="w-full bg-[#141a27] border border-[#253149] rounded px-2 py-1 font-mono text-slate-100"
              />
            </div>
          ))}
        </div>

        <div>
          <div className="flex justify-between text-[11px] text-slate-400 mb-1">
            <span>Opacity</span>
            <span className="font-mono">{Math.round((source.opacity ?? 1) * 100)}%</span>
          </div>
          <input
            type="range"
            min={0.05}
            max={1}
            step={0.05}
            value={source.opacity ?? 1}
            onChange={(e) => onChange({ opacity: Number(e.target.value) })}
            className="w-full"
          />
        </div>

        {source.type === "hdmi" && (
          <div className="space-y-2 pt-2 border-t border-[#1d2638]">
            <div className="text-[11px] font-semibold text-slate-300">HDMI Crop Region (1920×1080)</div>
            <div className="grid grid-cols-2 gap-2">
              {(
                [
                  ["Crop X", "crop_x", source.crop_x ?? 0],
                  ["Crop Y", "crop_y", source.crop_y ?? 0],
                  ["Crop W", "crop_w", source.crop_w ?? 1920],
                  ["Crop H", "crop_h", source.crop_h ?? 1080],
                ] as const
              ).map(([lbl, key, val]) => (
                <div key={key}>
                  <label className="block text-[10px] text-slate-400 mb-0.5">{lbl}</label>
                  <input
                    type="number"
                    value={val}
                    onChange={(e) => onChange({ [key]: Number(e.target.value) || 0 })}
                    className="w-full bg-[#141a27] border border-[#253149] rounded px-2 py-1 font-mono"
                  />
                </div>
              ))}
            </div>
          </div>
        )}

        {source.type === "text" && (
          <div className="space-y-2.5 pt-2 border-t border-[#1d2638]">
            <div>
              <label className="block text-[11px] text-slate-400 mb-1">Overlay Text</label>
              <textarea
                rows={3}
                value={source.text || ""}
                onChange={(e) => onChange({ text: e.target.value })}
                className="w-full bg-[#141a27] border border-[#253149] rounded px-2.5 py-1.5"
              />
            </div>
            <div className="grid grid-cols-2 gap-2">
              <div>
                <label className="block text-[10px] text-slate-400 mb-0.5">Font Size</label>
                <input
                  type="number"
                  min={12}
                  max={180}
                  value={source.font_size || 32}
                  onChange={(e) => onChange({ font_size: Number(e.target.value) || 32 })}
                  className="w-full bg-[#141a27] border border-[#253149] rounded px-2 py-1 font-mono"
                />
              </div>
              <div>
                <label className="block text-[10px] text-slate-400 mb-0.5">Text Color</label>
                <input
                  type="color"
                  value={(source.color || "#ffffff").slice(0, 7)}
                  onChange={(e) => onChange({ color: e.target.value })}
                  className="w-full h-7 bg-[#141a27] border border-[#253149] rounded"
                />
              </div>
            </div>
            <label className="flex items-center gap-2 text-slate-300">
              <input
                type="checkbox"
                checked={source.box_enabled !== false}
                onChange={(e) => onChange({ box_enabled: e.target.checked })}
              />
              Background Box
            </label>
            {source.box_enabled !== false && (
              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label className="block text-[10px] text-slate-400 mb-0.5">Box Color (Hex)</label>
                  <input
                    value={source.bg_color || "#0f172acc"}
                    onChange={(e) => onChange({ bg_color: e.target.value })}
                    className="w-full bg-[#141a27] border border-[#253149] rounded px-2 py-1 font-mono"
                  />
                </div>
                <div>
                  <label className="block text-[10px] text-slate-400 mb-0.5">Padding</label>
                  <input
                    type="number"
                    value={source.box_padding ?? 10}
                    onChange={(e) => onChange({ box_padding: Number(e.target.value) || 0 })}
                    className="w-full bg-[#141a27] border border-[#253149] rounded px-2 py-1 font-mono"
                  />
                </div>
              </div>
            )}
          </div>
        )}

        {(source.type === "image" || source.type === "background" || source.type === "video") && (
          <div className="space-y-2.5 pt-2 border-t border-[#1d2638]">
            <label className="flex items-center justify-center gap-2 py-2 px-3 rounded-md bg-sky-500/15 border border-sky-400/40 text-sky-300 hover:bg-sky-500/25 cursor-pointer">
              <Upload className="w-3.5 h-3.5" />
              <span>{busy ? "Uploading..." : `Upload ${source.type === "video" ? "Video" : "Image"}`}</span>
              <input
                type="file"
                accept={source.type === "video" ? "video/*" : "image/*"}
                onChange={handleUpload}
                className="hidden"
              />
            </label>
            {matchingAssets.length > 0 && (
              <div>
                <label className="block text-[11px] text-slate-400 mb-1">Uploaded Server Assets</label>
                <select
                  value={source.asset_path || ""}
                  onChange={(e) => onChange({ asset_path: e.target.value })}
                  className="w-full bg-[#141a27] border border-[#253149] rounded px-2 py-1.5 text-slate-100"
                >
                  <option value="">-- Select asset --</option>
                  {matchingAssets.map((a) => (
                    <option key={a.filename} value={a.filename}>{a.filename}</option>
                  ))}
                </select>
              </div>
            )}
          </div>
        )}

        {source.type === "browser" && (
          <div className="space-y-2.5 pt-2 border-t border-[#1d2638]">
            <div>
              <label className="block text-[11px] text-slate-400 mb-1">Overlay URL (StreamElements / Alerts / Widget)</label>
              <input
                value={source.url || ""}
                onChange={(e) => onChange({ url: e.target.value })}
                placeholder="https://..."
                className="w-full bg-[#141a27] border border-[#253149] rounded px-2.5 py-1.5"
              />
            </div>
            <div>
              <label className="block text-[11px] text-slate-400 mb-1">Or Custom Transparent HTML</label>
              <textarea
                rows={4}
                value={source.html_content || ""}
                onChange={(e) => onChange({ html_content: e.target.value })}
                placeholder="<div style='color:#38bdf8;font-size:32px'>LIVE</div>"
                className="w-full bg-[#141a27] border border-[#253149] rounded px-2.5 py-1.5 font-mono text-[11px]"
              />
            </div>
            <label className="flex items-center gap-2 text-slate-300">
              <input
                type="checkbox"
                checked={Boolean(source.live)}
                onChange={(e) => onChange({ live: e.target.checked })}
              />
              Auto-Refresh Live Widget
            </label>
            <button
              disabled={busy}
              onClick={handleRenderBrowser}
              className="w-full flex items-center justify-center gap-2 py-2 rounded bg-sky-500/20 border border-sky-400/50 text-sky-300 hover:bg-sky-500/30 disabled:opacity-50"
            >
              <Globe className="w-3.5 h-3.5" />
              {busy ? "Rendering..." : "Render Browser Overlay"}
            </button>
          </div>
        )}
      </div>
    </aside>
  );
};
