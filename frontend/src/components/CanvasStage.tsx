import React, { useEffect, useRef, useState } from "react";
import {
  AlignHorizontalJustifyCenter,
  AlignVerticalJustifyCenter,
  ArrowDown,
  ArrowDownToLine,
  ArrowUp,
  ArrowUpToLine,
  Copy,
  Crosshair,
  Eye,
  EyeOff,
  Grid2x2,
  Lock,
  Maximize2,
  Plus,
  RefreshCw,
  RotateCcw,
  Sliders,
  StretchHorizontal,
  Trash2,
  Unlock,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { serverUrl } from "../api";
import type { Scene, SceneSource, StreamToolsStatus, VideoColorConfig } from "../types";
import { videoColorToCssFilter } from "./ColorGradeModal";
import { ContextMenu, type ContextMenuItem } from "./ContextMenu";

interface Props {
  scene: Scene;
  orientation: "landscape" | "portrait";
  interactive: boolean;
  captureRunning: boolean;
  previewEnabled: boolean;
  previewFps: number;
  selectedSourceId: string | null;
  streamTools?: StreamToolsStatus;
  videoColor?: VideoColorConfig;
  colorDrawerOpen?: boolean;
  onToggleColorDrawer?: () => void;
  onSelectSource: (id: string | null) => void;
  onUpdateSource: (id: string, patch: Partial<SceneSource>) => void;
  onAddSource: (type: SceneSource["type"]) => void;
  onDuplicateSource: (id: string) => void;
  onDeleteSource: (id: string) => void;
  onMoveSourceZ: (id: string, dir: 1 | -1 | "top" | "bottom") => void;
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
  videoColor,
  colorDrawerOpen,
  onToggleColorDrawer,
  onSelectSource,
  onUpdateSource,
  onAddSource,
  onDuplicateSource,
  onDeleteSource,
  onMoveSourceZ,
  onOpenInspector,
  onRefreshCapture,
  onTogglePreview,
  onChangePreviewFps,
}) => {
  const containerRef = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ w: 800, h: 450 });
  const [zoom, setZoom] = useState<number | null>(null);
  const [guides, setGuides] = useState(false);
  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number; items: ContextMenuItem[] } | null>(null);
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

  const fitScale = Math.max(0.08, Math.min((box.w - 28) / cw, (box.h - 28) / ch));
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

  const transformSource = (
    target: SceneSource | null,
    kind: "fit" | "stretch" | "center" | "center-h" | "center-v" | "reset"
  ) => {
    if (!target) return;
    if (kind === "stretch") {
      onUpdateSource(target.id, { x: 0, y: 0, width: cw, height: ch });
    } else if (kind === "center") {
      onUpdateSource(target.id, {
        x: Math.round((cw - target.width) / 2),
        y: Math.round((ch - target.height) / 2),
      });
    } else if (kind === "center-h") {
      onUpdateSource(target.id, { x: Math.round((cw - target.width) / 2) });
    } else if (kind === "center-v") {
      onUpdateSource(target.id, { y: Math.round((ch - target.height) / 2) });
    } else if (kind === "reset") {
      const w = target.type === "hdmi" || target.type === "background" ? cw : target.type === "text" ? 420 : 640;
      const h = target.type === "hdmi" || target.type === "background" ? ch : target.type === "text" ? 90 : 360;
      onUpdateSource(target.id, { x: 0, y: 0, width: w, height: h, opacity: 1 });
    } else {
      const ar = target.width > 0 && target.height > 0 ? target.width / target.height : 16 / 9;
      let nw = cw;
      let nh = Math.round(cw / ar);
      if (nh > ch) {
        nh = ch;
        nw = Math.round(ch * ar);
      }
      onUpdateSource(target.id, {
        x: Math.round((cw - nw) / 2),
        y: Math.round((ch - nh) / 2),
        width: nw,
        height: nh,
      });
    }
  };

  const openSourceContextMenu = (e: React.MouseEvent, src: SceneSource) => {
    if (!interactive) return;
    e.preventDefault();
    e.stopPropagation();
    onSelectSource(src.id);
    setCtxMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: `Properties — ${src.name}`, icon: <Sliders className="w-3.5 h-3.5" />, onClick: onOpenInspector },
        { divider: true },
        { label: "Fit to Screen", shortcut: "Ctrl+F", icon: <Maximize2 className="w-3.5 h-3.5" />, onClick: () => transformSource(src, "fit") },
        { label: "Stretch to Screen", shortcut: "Ctrl+S", icon: <StretchHorizontal className="w-3.5 h-3.5" />, onClick: () => transformSource(src, "stretch") },
        { label: "Center to Screen", shortcut: "Ctrl+D", icon: <Crosshair className="w-3.5 h-3.5" />, onClick: () => transformSource(src, "center") },
        { label: "Center Horizontally", icon: <AlignHorizontalJustifyCenter className="w-3.5 h-3.5" />, onClick: () => transformSource(src, "center-h") },
        { label: "Center Vertically", icon: <AlignVerticalJustifyCenter className="w-3.5 h-3.5" />, onClick: () => transformSource(src, "center-v") },
        { label: "Reset Transform", icon: <RotateCcw className="w-3.5 h-3.5" />, onClick: () => transformSource(src, "reset") },
        { divider: true },
        { label: "Bring to Front", icon: <ArrowUpToLine className="w-3.5 h-3.5" />, onClick: () => onMoveSourceZ(src.id, "top") },
        { label: "Move Up", icon: <ArrowUp className="w-3.5 h-3.5" />, onClick: () => onMoveSourceZ(src.id, 1) },
        { label: "Move Down", icon: <ArrowDown className="w-3.5 h-3.5" />, onClick: () => onMoveSourceZ(src.id, -1) },
        { label: "Send to Back", icon: <ArrowDownToLine className="w-3.5 h-3.5" />, onClick: () => onMoveSourceZ(src.id, "bottom") },
        { divider: true },
        {
          label: src.enabled ? "Hide Source" : "Show Source",
          icon: src.enabled ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />,
          onClick: () => onUpdateSource(src.id, { enabled: !src.enabled }),
        },
        {
          label: src.locked ? "Unlock Transform" : "Lock Transform",
          icon: src.locked ? <Unlock className="w-3.5 h-3.5" /> : <Lock className="w-3.5 h-3.5" />,
          onClick: () => onUpdateSource(src.id, { locked: !src.locked }),
        },
        { label: "Duplicate Source", icon: <Copy className="w-3.5 h-3.5" />, onClick: () => onDuplicateSource(src.id) },
        { divider: true },
        { label: "Remove Source", danger: true, icon: <Trash2 className="w-3.5 h-3.5" />, onClick: () => onDeleteSource(src.id) },
      ],
    });
  };

  const openCanvasContextMenu = (e: React.MouseEvent) => {
    if (!interactive) return;
    e.preventDefault();
    e.stopPropagation();
    setCtxMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: "Add Image Overlay", icon: <Plus className="w-3.5 h-3.5" />, onClick: () => onAddSource("image") },
        { label: "Add Text Overlay", icon: <Plus className="w-3.5 h-3.5" />, onClick: () => onAddSource("text") },
        { label: "Add Browser Source", icon: <Plus className="w-3.5 h-3.5" />, onClick: () => onAddSource("browser") },
        { label: "Add Video Overlay", icon: <Plus className="w-3.5 h-3.5" />, onClick: () => onAddSource("video") },
        { divider: true },
        { label: "Zoom: Fit to Window", icon: <Maximize2 className="w-3.5 h-3.5" />, onClick: () => setZoom(null) },
        { label: "Zoom: 50%", icon: <ZoomOut className="w-3.5 h-3.5" />, onClick: () => setZoom(0.5) },
        { label: "Zoom: 100%", icon: <ZoomIn className="w-3.5 h-3.5" />, onClick: () => setZoom(1.0) },
        { divider: true },
        { label: guides ? "Hide Safe Guides" : "Show Safe Guides", icon: <Grid2x2 className="w-3.5 h-3.5" />, onClick: () => setGuides((g) => !g) },
        { label: previewEnabled ? "Pause Live Preview" : "Enable Live Preview", icon: previewEnabled ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />, onClick: onTogglePreview },
        { label: "Refresh Capture Card (Stream-Safe)", icon: <RefreshCw className="w-3.5 h-3.5" />, onClick: onRefreshCapture },
      ],
    });
  };

  return (
    <div className="flex flex-col flex-1 min-w-0 min-h-0 bg-[#14161a]">
      {/* Viewport Stage */}
      <div
        ref={containerRef}
        onClick={() => interactive && onSelectSource(null)}
        onContextMenu={openCanvasContextMenu}
        onWheel={(e) => {
          if (!interactive || !e.ctrlKey) return;
          e.preventDefault();
          const cur = zoom ?? fitScale;
          setZoom(Math.max(0.15, Math.min(2.0, cur + (e.deltaY < 0 ? 0.08 : -0.08))));
        }}
        className="relative flex-1 min-h-0 flex items-center justify-center overflow-auto select-none bg-[#121418]"
      >
        <div
          className="relative shadow-[0_0_0_1px_#2f3540,0_12px_32px_rgba(0,0,0,0.65)] overflow-hidden shrink-0"
          style={{
            width: dispW,
            height: dispH,
            backgroundColor: scene.background_color || "#0b0c10",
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
                onContextMenu={(e) => openSourceContextMenu(e, src)}
                onPointerDown={(e) => {
                  if (!interactive || src.locked || e.button !== 0) return;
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
                className={isSel ? "outline outline-2 outline-[#ef4444]" : ""}
              >
                {src.type === "hdmi" ? (
                  captureRunning && previewEnabled ? (
                    <img
                      src={serverUrl(`/api/preview/mjpeg?fps=${previewFps}`)}
                      alt="Live HDMI"
                      draggable={false}
                      style={{ filter: videoColorToCssFilter(videoColor) }}
                      className="w-full h-full object-cover pointer-events-none"
                    />
                  ) : (
                    <div className="w-full h-full flex flex-col items-center justify-center bg-[#0f1115] text-[#6d7686] text-xs gap-1.5">
                      <span>{captureRunning ? "Preview Paused" : "No Capture Signal"}</span>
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
                    <div className="w-full h-full flex items-center justify-center bg-[#181b22]/80 border border-dashed border-[#4b83d6]/60 text-[11px] text-[#93c5fd]">
                      {src.name} (double-click or right-click → Properties)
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
                      borderRadius: 4,
                      whiteSpace: "pre-wrap",
                      lineHeight: 1.2,
                    }}
                  >
                    {src.text || "LIVE"}
                  </div>
                ) : (
                  <div className="w-full h-full flex items-center justify-center bg-[#1e2230]/85 border border-[#4b5563] text-xs text-[#cbd5e1]">
                    {src.name} ({src.type})
                  </div>
                )}

                {isSel && !src.locked && (
                  <div
                    onPointerDown={(e) => {
                      if (e.button !== 0) return;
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
                    className="absolute right-0 bottom-0 w-3 h-3 bg-[#ef4444] border border-white cursor-nwse-resize"
                  />
                )}
              </div>
            );
          })}

          {guides && (
            <div className="absolute inset-0 pointer-events-none">
              <div className="absolute top-0 bottom-0 left-1/3 w-px bg-white/15" />
              <div className="absolute top-0 bottom-0 left-2/3 w-px bg-white/15" />
              <div className="absolute left-0 right-0 top-1/3 h-px bg-white/15" />
              <div className="absolute left-0 right-0 top-2/3 h-px bg-white/15" />
              <div className="absolute inset-[5%] border border-dashed border-white/15" />
            </div>
          )}

          {streamTools?.privacy_shield && (
            <div className="absolute inset-0 bg-[#0c0e12]/95 flex flex-col items-center justify-center pointer-events-none">
              <div className="text-[#ef4444] font-bold tracking-wider text-xl">{streamTools.privacy_text || "SCREEN HIDDEN"}</div>
              <div className="text-[#9aa1ae] text-xs mt-1">Privacy Shield Active on Broadcast</div>
            </div>
          )}
          {!streamTools?.privacy_shield && streamTools?.brb_active && (
            <div className="absolute inset-0 bg-[#11151d]/95 flex flex-col items-center justify-center pointer-events-none">
              <div className="text-[#f59e0b] font-bold tracking-wider text-2xl">{streamTools.brb_text || "BE RIGHT BACK"}</div>
              <div className="text-[#9aa1ae] text-xs mt-1">Broadcast Stays Live</div>
            </div>
          )}
          {!streamTools?.privacy_shield && !streamTools?.brb_active && streamTools?.countdown_active && streamTools.countdown_remaining_sec > 0 && (
            streamTools.countdown_fullscreen ? (
              <div className="absolute inset-0 bg-[#101319]/92 flex flex-col items-center justify-center pointer-events-none">
                <div className="text-[#60a5fa] font-semibold tracking-widest text-sm uppercase">{streamTools.countdown_label}</div>
                <div className="font-mono font-bold text-5xl text-white mt-2">
                  {String(Math.floor(streamTools.countdown_remaining_sec / 60)).padStart(2, "0")}:
                  {String(streamTools.countdown_remaining_sec % 60).padStart(2, "0")}
                </div>
              </div>
            ) : (
              <div className="absolute top-2.5 left-2.5 px-2.5 py-1 rounded-[3px] bg-[#161920]/90 border border-[#3b82f6]/60 font-mono text-xs text-white pointer-events-none">
                {streamTools.countdown_label} · {String(Math.floor(streamTools.countdown_remaining_sec / 60)).padStart(2, "0")}:
                {String(streamTools.countdown_remaining_sec % 60).padStart(2, "0")}
              </div>
            )
          )}
          {!streamTools?.privacy_shield && !streamTools?.brb_active && streamTools?.banner_active && streamTools.banner_text && (
            <div className="absolute left-2.5 bottom-2.5 max-w-[85%] px-2.5 py-1 rounded-[3px] bg-[#14171d]/90 border-l-4 border-[#3b82f6] text-xs font-semibold text-white truncate pointer-events-none">
              {streamTools.banner_text}
            </div>
          )}

          <div className="absolute top-1.5 right-1.5 px-1.5 py-0.5 rounded-[2px] bg-black/65 text-[10px] font-mono text-[#cbd2de] border border-white/10 pointer-events-none">
            {orientation === "portrait" ? "9:16" : "16:9"} · {cw}×{ch}
          </div>
        </div>
      </div>

      {/* Compact OBS-Style Viewport Action Bar */}
      {interactive && (
        <div className="h-7 px-2 bg-[#22252b] border-t border-[#14161a] flex items-center justify-between gap-2 text-[11px] shrink-0">
          <div className="flex items-center gap-1">
            <button
              onClick={() => setZoom(Math.max(0.15, (zoom ?? fitScale) - 0.1))}
              className="p-1 rounded-[2px] hover:bg-[#323742] text-[#cbd2de]"
              title="Zoom Out"
            >
              <ZoomOut className="w-3.5 h-3.5" />
            </button>
            <select
              value={zoom === null ? "fit" : String(Math.round(zoom * 100))}
              onChange={(e) => setZoom(e.target.value === "fit" ? null : Number(e.target.value) / 100)}
              className="studio-input px-1.5 py-0.5 text-[11px]"
            >
              <option value="fit">Scale to Window</option>
              <option value="25">25%</option>
              <option value="50">50%</option>
              <option value="75">75%</option>
              <option value="100">100%</option>
              <option value="150">150%</option>
            </select>
            <button
              onClick={() => setZoom(Math.min(2.0, (zoom ?? fitScale) + 0.1))}
              className="p-1 rounded-[2px] hover:bg-[#323742] text-[#cbd2de]"
              title="Zoom In"
            >
              <ZoomIn className="w-3.5 h-3.5" />
            </button>

            <div className="w-px h-3.5 bg-[#343944] mx-1" />

            <select
              value={previewFps}
              onChange={(e) => onChangePreviewFps(Number(e.target.value))}
              className="studio-input px-1.5 py-0.5 text-[11px]"
              title="Preview framerate"
            >
              {[5, 10, 15, 20, 30, 60].map((f) => (
                <option key={f} value={f}>{f} fps</option>
              ))}
            </select>

            <button
              onClick={onTogglePreview}
              className={`flex items-center gap-1 px-2 py-0.5 text-[11px] app-btn ${
                !previewEnabled ? "!border-[#d97706] !text-[#fbbf24]" : ""
              }`}
            >
              {previewEnabled ? <Eye className="w-3 h-3" /> : <EyeOff className="w-3 h-3" />}
              Preview
            </button>

            <button
              onClick={() => setGuides((g) => !g)}
              className={`flex items-center gap-1 px-2 py-0.5 text-[11px] app-btn ${
                guides ? "!bg-[#2b5ea8] !border-[#4b83d6] !text-white" : ""
              }`}
            >
              <Grid2x2 className="w-3 h-3" />
              Guides
            </button>

            {onToggleColorDrawer && (
              <button
                onClick={onToggleColorDrawer}
                className={`flex items-center gap-1 px-2 py-0.5 text-[11px] app-btn ${
                  colorDrawerOpen || videoColor?.enabled ? "!bg-[#2b5ea8] !border-[#4b83d6] !text-white" : ""
                }`}
                title="Live Video Color Grading & Game Environment Presets"
              >
                <Sliders className="w-3 h-3" />
                Color{videoColor?.enabled ? " ●" : ""}
              </button>
            )}

            {!captureRunning && (
              <button
                onClick={onRefreshCapture}
                className="flex items-center gap-1 px-2 py-0.5 rounded-[3px] bg-[#92400e]/60 border border-[#f59e0b]/60 text-[#fde68a] hover:bg-[#92400e]"
              >
                <RefreshCw className="w-3 h-3" /> Reconnect Capture
              </button>
            )}
          </div>

          <div className="flex items-center gap-1">
            {sel ? (
              <>
                <span className="text-[11px] text-[#93c5fd] font-medium mr-1 truncate max-w-[140px]">{sel.name}</span>
                <button onClick={() => transformSource(sel, "fit")} className="flex items-center gap-1 px-1.5 py-0.5 app-btn text-[11px]" title="Fit to Screen">
                  <Maximize2 className="w-3 h-3" /> Fit
                </button>
                <button onClick={() => transformSource(sel, "center")} className="flex items-center gap-1 px-1.5 py-0.5 app-btn text-[11px]" title="Center">
                  <Crosshair className="w-3 h-3" /> Center
                </button>
                <button onClick={() => transformSource(sel, "stretch")} className="flex items-center gap-1 px-1.5 py-0.5 app-btn text-[11px]" title="Stretch">
                  <StretchHorizontal className="w-3 h-3" /> Stretch
                </button>
                <button onClick={onOpenInspector} className="flex items-center gap-1 px-2 py-0.5 app-btn-primary text-[11px]">
                  <Sliders className="w-3 h-3" /> Properties
                </button>
              </>
            ) : (
              <span className="text-[11px] text-[#7a8291]">Right-click canvas or source for OBS transform options</span>
            )}
          </div>
        </div>
      )}

      {ctxMenu && <ContextMenu x={ctxMenu.x} y={ctxMenu.y} items={ctxMenu.items} onClose={() => setCtxMenu(null)} />}
    </div>
  );
};
