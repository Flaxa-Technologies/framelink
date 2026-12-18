import React, { useEffect, useRef, useState } from "react";
import {
  Crosshair,
  Eye,
  EyeOff,
  Grid2x2,
  Maximize2,
  RefreshCw,
  Sliders,
  StretchHorizontal,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { serverUrl } from "../api";
import type { Scene, SceneSource, StreamToolsStatus } from "../types";

interface Props {
  scene: Scene;
  orientation: "landscape" | "portrait";
  interactive: boolean;
  captureRunning: boolean;
  previewEnabled: boolean;
  previewFps: number;
  selectedSourceId: string | null;
  streamTools?: StreamToolsStatus;
  onSelectSource: (id: string | null) => void;
  onUpdateSource: (id: string, patch: Partial<SceneSource>) => void;
  onOpenInspector: () => void;
  onRefreshCapture: () => void;
  onTogglePreview: () => void;
  onChangePreviewFps: (fps: number) => void;
}

export const CanvasStage: React.FC<Props> = ({
  scene,
  orientation,
  interactive,
  captureRunning,
  previewEnabled,
  previewFps,
  selectedSourceId,
  streamTools,
  onSelectSource,
  onUpdateSource,
  onOpenInspector,
  onRefreshCapture,
  onTogglePreview,
  onChangePreviewFps,
}) => {
  const containerRef = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ w: 800, h: 450 });
  const [zoom, setZoom] = useState<number | null>(null);
  const [guides, setGuides] = useState(false);
  const [drag, setDrag] = useState<{
    id: string;
    mode: "move" | "resize";
    startX: number;
    startY: number;
    origX: number;
    origY: number;
    origW: number;
    origH: number;
  } | null>(null);

  const cw = scene.canvas_width || (orientation === "portrait" ? 1080 : 1920);
  const ch = scene.canvas_height || (orientation === "portrait" ? 1920 : 1080);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      const r = entries[0]?.contentRect;
      if (r) setBox({ w: r.width, h: r.height });
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const fitScale = Math.max(0.08, Math.min((box.w - 32) / cw, (box.h - 32) / ch));
  const scale = zoom ?? fitScale;
  const dispW = Math.round(cw * scale);
  const dispH = Math.round(ch * scale);

  useEffect(() => {
    if (!drag) return;
    const onMove = (e: PointerEvent) => {
      const dx = Math.round((e.clientX - drag.startX) / scale);
      const dy = Math.round((e.clientY - drag.startY) / scale);
      if (drag.mode === "move") {
        onUpdateSource(drag.id, { x: drag.origX + dx, y: drag.origY + dy });
      } else {
        onUpdateSource(drag.id, {
          width: Math.max(32, drag.origW + dx),
          height: Math.max(24, drag.origH + dy),
        });
      }
    };
    const onUp = () => setDrag(null);
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [drag, scale, onUpdateSource]);

  const sortedSources = [...(scene.sources || [])].sort((a, b) => (a.z_index || 0) - (b.z_index || 0));
  const sel = sortedSources.find((s) => s.id === selectedSourceId) || null;

  const transformSelected = (kind: "fit" | "stretch" | "center") => {
    if (!sel) return;
    if (kind === "stretch") {
      onUpdateSource(sel.id, { x: 0, y: 0, width: cw, height: ch });
    } else if (kind === "center") {
      onUpdateSource(sel.id, {
        x: Math.round((cw - sel.width) / 2),
        y: Math.round((ch - sel.height) / 2),
      });
    } else {
      const ar = sel.width > 0 && sel.height > 0 ? sel.width / sel.height : 16 / 9;
      let nw = cw;
      let nh = Math.round(cw / ar);
      if (nh > ch) {
        nh = ch;
        nw = Math.round(ch * ar);
      }
      onUpdateSource(sel.id, {
        x: Math.round((cw - nw) / 2),
        y: Math.round((ch - nh) / 2),
        width: nw,
        height: nh,
      });
    }
  };

  return (
    <div className="flex flex-col flex-1 min-w-0 min-h-0 bg-[#080a0f]">
      {/* Viewport Stage */}
      <div
        ref={containerRef}
        onClick={() => interactive && onSelectSource(null)}
        className="relative flex-1 min-h-0 flex items-center justify-center overflow-auto select-none"
        style={{
          backgroundImage:
            "radial-gradient(circle at 1px 1px, rgba(148,163,184,0.08) 1px, transparent 0)",
          backgroundSize: "20px 20px",
        }}
      >
        <div
          className="relative shadow-2xl border border-[#243047] overflow-hidden shrink-0"
          style={{
            width: dispW,
            height: dispH,
            backgroundColor: scene.background_color || "#090b0f",
          }}
        >
          {sortedSources.map((src) => {
            if (!src.enabled) return null;
            const left = src.x * scale;
            const top = src.y * scale;
            const width = src.width * scale;
            const height = src.height * scale;
            const isSel = interactive && selectedSourceId === src.id;

            return (
              <div
                key={src.id}
                onClick={(e) => {
                  if (!interactive) return;
                  e.stopPropagation();
                  onSelectSource(src.id);
                }}
                onPointerDown={(e) => {
                  if (!interactive || src.locked) return;
                  e.stopPropagation();
                  onSelectSource(src.id);
                  setDrag({
                    id: src.id,
                    mode: "move",
                    startX: e.clientX,
                    startY: e.clientY,
                    origX: src.x,
                    origY: src.y,
                    origW: src.width,
                    origH: src.height,
                  });
                }}
                style={{
                  position: "absolute",
                  left,
                  top,
                  width,
                  height,
                  opacity: src.opacity ?? 1,
                  cursor: interactive && !src.locked ? "move" : "default",
                }}
                className={isSel ? "ring-2 ring-sky-400" : ""}
              >
                {src.type === "hdmi" ? (
                  captureRunning && previewEnabled ? (
                    <img
                      src={serverUrl(`/api/preview/mjpeg?fps=${previewFps}`)}
                      alt="Live HDMI"
                      draggable={false}
                      className="w-full h-full object-cover pointer-events-none"
                    />
                  ) : (
                    <div className="w-full h-full flex flex-col items-center justify-center bg-[#0c1018] text-slate-500 text-xs gap-2">
                      <span>{captureRunning ? "Preview Paused" : "Capture Signal Offline"}</span>
                    </div>
                  )
                ) : src.type === "image" || src.type === "background" || src.type === "browser" ? (
                  src.asset_path ? (
                    <img
                      src={serverUrl(`/media/${src.asset_path}`)}
                      alt={src.name}
                      draggable={false}
                      className="w-full h-full object-fill pointer-events-none"
                    />
                  ) : (
                    <div className="w-full h-full flex items-center justify-center bg-slate-900/70 border border-dashed border-sky-500/40 text-[11px] text-sky-300">
                      {src.name} (configure in Inspector)
                    </div>
                  )
                ) : src.type === "text" ? (
                  <div
                    className="w-full h-full flex items-center pointer-events-none overflow-hidden"
                    style={{
                      color: src.color || "#ffffff",
                      fontSize: Math.max(10, Math.round((src.font_size || 32) * scale)),
                      fontWeight: 700,
                      backgroundColor: src.box_enabled !== false && src.bg_color ? src.bg_color : "transparent",
                      padding: Math.max(2, Math.round((src.box_padding ?? 10) * scale)),
                      borderRadius: 6,
                      whiteSpace: "pre-wrap",
                      lineHeight: 1.2,
                    }}
                  >
                    {src.text || "LIVE"}
                  </div>
                ) : (
                  <div className="w-full h-full flex items-center justify-center bg-indigo-950/75 border border-indigo-400/40 text-xs text-indigo-200">
                    {src.name} ({src.type})
                  </div>
                )}

                {isSel && !src.locked && (
                  <div
                    onPointerDown={(e) => {
                      e.stopPropagation();
                      setDrag({
                        id: src.id,
                        mode: "resize",
                        startX: e.clientX,
                        startY: e.clientY,
                        origX: src.x,
                        origY: src.y,
                        origW: src.width,
                        origH: src.height,
                      });
                    }}
                    className="absolute right-0 bottom-0 w-3.5 h-3.5 bg-sky-400 border border-[#090b10] cursor-nwse-resize"
                  />
                )}
              </div>
            );
          })}

          {/* Safe Rule-of-Thirds Guides */}
          {guides && (
            <div className="absolute inset-0 pointer-events-none">
              <div className="absolute top-0 bottom-0 left-1/3 w-px bg-white/15" />
              <div className="absolute top-0 bottom-0 left-2/3 w-px bg-white/15" />
              <div className="absolute left-0 right-0 top-1/3 h-px bg-white/15" />
              <div className="absolute left-0 right-0 top-2/3 h-px bg-white/15" />
            </div>
          )}

          {/* Live Stream Tools Visual Mirror */}
          {streamTools?.privacy_shield && (
            <div className="absolute inset-0 bg-[#080a10]/95 flex flex-col items-center justify-center pointer-events-none">
              <div className="text-red-400 font-bold tracking-wider text-xl">{streamTools.privacy_text || "SCREEN HIDDEN"}</div>
              <div className="text-slate-400 text-xs mt-1">Privacy Shield Active on Broadcast</div>
            </div>
          )}
          {!streamTools?.privacy_shield && streamTools?.brb_active && (
            <div className="absolute inset-0 bg-[#0b101c]/95 flex flex-col items-center justify-center pointer-events-none">
              <div className="text-amber-400 font-bold tracking-wider text-2xl">{streamTools.brb_text || "BE RIGHT BACK"}</div>
              <div className="text-slate-400 text-xs mt-1">Stream Stays Live</div>
            </div>
          )}
          {!streamTools?.privacy_shield && !streamTools?.brb_active && streamTools?.countdown_active && streamTools.countdown_remaining_sec > 0 && (
            streamTools.countdown_fullscreen ? (
              <div className="absolute inset-0 bg-[#0a0e18]/92 flex flex-col items-center justify-center pointer-events-none">
                <div className="text-sky-400 font-semibold tracking-widest text-sm uppercase">{streamTools.countdown_label}</div>
                <div className="font-mono font-bold text-5xl text-white mt-2">
                  {String(Math.floor(streamTools.countdown_remaining_sec / 60)).padStart(2, "0")}:
                  {String(streamTools.countdown_remaining_sec % 60).padStart(2, "0")}
                </div>
              </div>
            ) : (
              <div className="absolute top-3 left-3 px-3 py-1.5 rounded-lg bg-[#0f172a]/90 border border-sky-400/60 font-mono text-xs text-white pointer-events-none">
                {streamTools.countdown_label} · {String(Math.floor(streamTools.countdown_remaining_sec / 60)).padStart(2, "0")}:
                {String(streamTools.countdown_remaining_sec % 60).padStart(2, "0")}
              </div>
            )
          )}
          {!streamTools?.privacy_shield && !streamTools?.brb_active && streamTools?.banner_active && streamTools.banner_text && (
            <div className="absolute left-3 bottom-3 max-w-[85%] px-3 py-1.5 rounded-md bg-[#0b111e]/90 border-l-4 border-sky-400 text-xs font-semibold text-slate-100 truncate pointer-events-none">
              {streamTools.banner_text}
            </div>
          )}

          {/* Orientation badge */}
          <div className="absolute top-2 right-2 px-2 py-0.5 rounded bg-black/60 text-[10px] font-mono text-slate-300 border border-white/10 pointer-events-none">
            {orientation === "portrait" ? "9:16" : "16:9"} · {cw}×{ch}
          </div>
        </div>
      </div>

      {/* Stage Control Strip */}
      {interactive && (
        <div className="h-9 px-3 bg-[#0e121b] border-t border-[#1d2638] flex items-center justify-between gap-2 text-xs">
          <div className="flex items-center gap-1.5">
            <button
              onClick={() => setZoom(Math.max(0.15, (zoom ?? fitScale) - 0.1))}
              className="p-1 rounded hover:bg-[#1a2233] text-slate-300"
              title="Zoom Out"
            >
              <ZoomOut className="w-3.5 h-3.5" />
            </button>
            <select
              value={zoom === null ? "fit" : String(Math.round(zoom * 100))}
              onChange={(e) => setZoom(e.target.value === "fit" ? null : Number(e.target.value) / 100)}
              className="bg-[#141a27] border border-[#253149] rounded px-1.5 py-0.5 text-[11px] text-slate-200"
            >
              <option value="fit">Fit Window</option>
              <option value="25">25%</option>
              <option value="50">50%</option>
              <option value="75">75%</option>
              <option value="100">100%</option>
            </select>
            <button
              onClick={() => setZoom(Math.min(1.5, (zoom ?? fitScale) + 0.1))}
              className="p-1 rounded hover:bg-[#1a2233] text-slate-300"
              title="Zoom In"
            >
              <ZoomIn className="w-3.5 h-3.5" />
            </button>

            <div className="w-px h-4 bg-[#1f293d] mx-1" />

            <select
              value={previewFps}
              onChange={(e) => onChangePreviewFps(Number(e.target.value))}
              className="bg-[#141a27] border border-[#253149] rounded px-1.5 py-0.5 text-[11px] text-slate-200"
              title="Browser preview FPS"
            >
              {[5, 10, 15, 20, 30, 60].map((f) => (
                <option key={f} value={f}>{f} fps prev</option>
              ))}
            </select>

            <button
              onClick={onTogglePreview}
              className={`flex items-center gap-1 px-2 py-0.5 rounded border text-[11px] ${
                previewEnabled
                  ? "bg-[#141d2e] border-[#263550] text-slate-200"
                  : "bg-amber-950/50 border-amber-500/40 text-amber-300"
              }`}
            >
              {previewEnabled ? <Eye className="w-3 h-3" /> : <EyeOff className="w-3 h-3" />}
              Preview
            </button>

            <button
              onClick={() => setGuides((g) => !g)}
              className={`flex items-center gap-1 px-2 py-0.5 rounded border text-[11px] ${
                guides
                  ? "bg-sky-950/60 border-sky-500/50 text-sky-300"
                  : "bg-[#141a27] border-[#253149] text-slate-400"
              }`}
            >
              <Grid2x2 className="w-3 h-3" />
              Guides
            </button>

            {!captureRunning && (
              <button
                onClick={onRefreshCapture}
                className="flex items-center gap-1 px-2.5 py-0.5 rounded bg-amber-600/20 border border-amber-500/50 text-amber-300 hover:bg-amber-600/30"
              >
                <RefreshCw className="w-3 h-3" /> Reconnect Capture
              </button>
            )}
          </div>

          <div className="flex items-center gap-1.5">
            {sel ? (
              <>
                <span className="text-[11px] text-sky-400 font-medium mr-1 truncate max-w-[140px]">{sel.name}</span>
                <button
                  onClick={() => transformSelected("fit")}
                  className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#141a27] border border-[#253149] hover:border-sky-500/50 text-[11px]"
                >
                  <Maximize2 className="w-3 h-3" /> Fit
                </button>
                <button
                  onClick={() => transformSelected("center")}
                  className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#141a27] border border-[#253149] hover:border-sky-500/50 text-[11px]"
                >
                  <Crosshair className="w-3 h-3" /> Center
                </button>
                <button
                  onClick={() => transformSelected("stretch")}
                  className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#141a27] border border-[#253149] hover:border-sky-500/50 text-[11px]"
                >
                  <StretchHorizontal className="w-3 h-3" /> Stretch
                </button>
                <button
                  onClick={onOpenInspector}
                  className="flex items-center gap-1 px-2 py-0.5 rounded bg-sky-500/20 border border-sky-400/50 text-sky-300 text-[11px]"
                >
                  <Sliders className="w-3 h-3" /> Inspector
                </button>
              </>
            ) : (
              <span className="text-[11px] text-slate-500">Click any source to move, resize, or inspect</span>
            )}
          </div>
        </div>
      )}
    </div>
  );
};
