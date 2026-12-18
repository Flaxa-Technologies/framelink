import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  Bookmark,
  Circle,
  Clock,
  Copy,
  Download,
  Eye,
  EyeOff,
  Film,
  Flag,
  HardDrive,
  Layers,
  Lock,
  MessageSquare,
  Mic,
  Monitor,
  Pause,
  Play,
  Plus,
  Radio,
  RefreshCw,
  Settings,
  ShieldAlert,
  Smartphone,
  Square,
  Trash2,
  Unlock,
  Volume2,
  VolumeX,
} from "lucide-react";
import { api, fmtDuration } from "./api";
import { CanvasStage } from "./components/CanvasStage";
import { InspectorDrawer } from "./components/InspectorDrawer";
import { RecordingsModal } from "./components/RecordingsModal";
import { SettingsModal } from "./components/SettingsModal";
import type {
  AssetItem,
  DevicesInfo,
  RecordingItem,
  Scene,
  SceneSource,
  StudioConfig,
  StudioMode,
  StudioStatus,
} from "./types";

function dbToPct(db: number): number {
  return Math.max(0, Math.min(100, ((db + 65) / 65) * 100));
}

export function App() {
  const [config, setConfig] = useState<StudioConfig | null>(null);
  const [status, setStatus] = useState<StudioStatus | null>(null);
  const [devices, setDevices] = useState<DevicesInfo | null>(null);
  const [recordings, setRecordings] = useState<RecordingItem[]>([]);
  const [assets, setAssets] = useState<AssetItem[]>([]);
  const [wsOk, setWsOk] = useState(false);

  const [mode, setMode] = useState<StudioMode>("landscape");
  const [selectedSourceId, setSelectedSourceId] = useState<string | null>(null);
  const [showInspector, setShowInspector] = useState(false);
  const [showChatPane, setShowChatPane] = useState(true);
  const [showRecordings, setShowRecordings] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [previewEnabled, setPreviewEnabled] = useState(true);
  const [previewFps, setPreviewFps] = useState(20);
  const [dockHeight, setDockHeight] = useState(248);

  const [chatPlatform, setChatPlatform] = useState<"youtube" | "twitch">("youtube");
  const [chatTarget, setChatTarget] = useState("");
  const [bannerText, setBannerText] = useState("");
  const [markerLabel, setMarkerLabel] = useState("");
  const [toast, setToast] = useState<string | null>(null);
  const toastTimer = useRef<number | null>(null);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimer.current) window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 3500);
  }, []);

  const reloadAll = useCallback(async () => {
    try {
      const [cfg, devs, recs, asts] = await Promise.all([
        api.getConfig(),
        api.getDevices(),
        api.getRecordings(),
        api.getAssets(),
      ]);
      setConfig(cfg);
      setDevices(devs);
      setRecordings(recs);
      setAssets(asts);
    } catch (err) {
      showToast(`Load error: ${(err as Error).message}`);
    }
  }, [showToast]);

  useEffect(() => {
    reloadAll();
    let ws: WebSocket | null = null;
    let alive = true;
    const connect = () => {
      if (!alive) return;
      const proto = window.location.protocol === "https:" ? "wss" : "ws";
      ws = new WebSocket(`${proto}://${window.location.host}/ws/telemetry`);
      ws.onopen = () => setWsOk(true);
      ws.onmessage = (ev) => {
        try {
          const msg = JSON.parse(ev.data);
          if (msg.type === "status") setStatus(msg.data);
          if (msg.type === "config") setConfig(msg.data);
        } catch {
          /* ignore */
        }
      };
      ws.onclose = () => {
        setWsOk(false);
        if (alive) window.setTimeout(connect, 1500);
      };
    };
    connect();
    return () => {
      alive = false;
      ws?.close();
    };
  }, [reloadAll]);

  const editOrient: "landscape" | "portrait" = mode === "portrait" ? "portrait" : "landscape";
  const scenesList: Scene[] = config ? (editOrient === "portrait" ? config.portrait_scenes : config.scenes) : [];
  const activeSceneId = config
    ? editOrient === "portrait"
      ? config.active_portrait_scene_id
      : config.active_landscape_scene_id
    : "";
  const activeScene: Scene =
    scenesList.find((s) => s.id === activeSceneId) ||
    scenesList[0] || {
      id: "default",
      name: "Main Scene",
      canvas_width: editOrient === "portrait" ? 1080 : 1920,
      canvas_height: editOrient === "portrait" ? 1920 : 1080,
      background_color: "#090b0f",
      sources: [],
    };

  const landScene =
    config?.scenes.find((s) => s.id === config.active_landscape_scene_id) || config?.scenes[0] || activeScene;
  const portScene =
    config?.portrait_scenes.find((s) => s.id === config.active_portrait_scene_id) ||
    config?.portrait_scenes[0] ||
    activeScene;

  const saveScenes = useCallback(
    async (orient: "landscape" | "portrait", nextList: Scene[], nextActiveId?: string) => {
      if (!config) return;
      const listKey = orient === "portrait" ? "portrait_scenes" : "scenes";
      const actKey = orient === "portrait" ? "active_portrait_scene_id" : "active_landscape_scene_id";
      const patch: Record<string, unknown> = { [listKey]: nextList };
      if (nextActiveId) patch[actKey] = nextActiveId;
      setConfig({ ...config, [listKey]: nextList, ...(nextActiveId ? { [actKey]: nextActiveId } : {}) });
      try {
        await api.putConfig(patch);
      } catch (err) {
        showToast(`Save failed: ${(err as Error).message}`);
      }
    },
    [config, showToast]
  );

  const updateSource = useCallback(
    (srcId: string, patch: Partial<SceneSource>) => {
      const next = scenesList.map((sc) =>
        sc.id !== activeScene.id
          ? sc
          : { ...sc, sources: sc.sources.map((s) => (s.id === srcId ? { ...s, ...patch } : s)) }
      );
      saveScenes(editOrient, next);
    },
    [scenesList, activeScene.id, editOrient, saveScenes]
  );

  const addSource = (type: SceneSource["type"]) => {
    const id = `src-${Date.now()}`;
    const cw = activeScene.canvas_width;
    const ch = activeScene.canvas_height;
    const base: SceneSource = {
      id,
      type,
      name: `${type.toUpperCase()} Overlay`,
      enabled: true,
      x: type === "hdmi" || type === "background" ? 0 : 80,
      y: type === "hdmi" || type === "background" ? 0 : 80,
      width: type === "hdmi" || type === "background" ? cw : type === "text" ? 420 : 640,
      height: type === "hdmi" || type === "background" ? ch : type === "text" ? 90 : 360,
      opacity: 1,
      z_index: activeScene.sources.length,
      ...(type === "text"
        ? { text: "LIVE NOW", font_size: 36, color: "#ffffff", bg_color: "#0f172acc", box_enabled: true, box_padding: 12 }
        : {}),
      ...(type === "hdmi" ? { name: "HDMI Capture", device: config?.capture.video_device || "/dev/video0" } : {}),
    };
    const next = scenesList.map((sc) => (sc.id === activeScene.id ? { ...sc, sources: [...sc.sources, base] } : sc));
    saveScenes(editOrient, next);
    setSelectedSourceId(id);
    setShowInspector(true);
  };

  const deleteSource = (srcId: string) => {
    const next = scenesList.map((sc) =>
      sc.id === activeScene.id ? { ...sc, sources: sc.sources.filter((s) => s.id !== srcId) } : sc
    );
    saveScenes(editOrient, next);
    if (selectedSourceId === srcId) setSelectedSourceId(null);
  };

  const moveSourceZ = (srcId: string, dir: 1 | -1) => {
    const ordered = [...activeScene.sources].sort((a, b) => a.z_index - b.z_index);
    const idx = ordered.findIndex((s) => s.id === srcId);
    const sw = idx + dir;
    if (idx < 0 || sw < 0 || sw >= ordered.length) return;
    [ordered[idx], ordered[sw]] = [ordered[sw], ordered[idx]];
    const updated = ordered.map((s, i) => ({ ...s, z_index: i }));
    const next = scenesList.map((sc) => (sc.id === activeScene.id ? { ...sc, sources: updated } : sc));
    saveScenes(editOrient, next);
  };

  const addScene = () => {
    const id = `scene-${Date.now()}`;
    const cw = editOrient === "portrait" ? 1080 : 1920;
    const ch = editOrient === "portrait" ? 1920 : 1080;
    const sc: Scene = {
      id,
      name: `Scene ${scenesList.length + 1}`,
      canvas_width: cw,
      canvas_height: ch,
      background_color: "#090b0f",
      sources: [
        {
          id: `hdmi-${Date.now()}`,
          type: "hdmi",
          name: "HDMI Capture",
          enabled: true,
          device: config?.capture.video_device || "/dev/video0",
          x: 0,
          y: 0,
          width: cw,
          height: ch,
          opacity: 1,
          z_index: 0,
        },
      ],
    };
    saveScenes(editOrient, [...scenesList, sc], id);
  };

  const duplicateScene = () => {
    const id = `scene-${Date.now()}`;
    const copy: Scene = {
      ...JSON.parse(JSON.stringify(activeScene)),
      id,
      name: `${activeScene.name} Copy`,
    };
    saveScenes(editOrient, [...scenesList, copy], id);
  };

  const deleteScene = () => {
    if (scenesList.length <= 1) return;
    const rest = scenesList.filter((s) => s.id !== activeScene.id);
    saveScenes(editOrient, rest, rest[0].id);
  };

  const updateAudio = async (patch: Record<string, unknown>) => {
    if (!config) return;
    setConfig({ ...config, audio: { ...config.audio, ...patch } as StudioConfig["audio"] });
    await api.putConfig({ audio: patch }).catch(() => {});
  };

  const selectedSource = activeScene.sources.find((s) => s.id === selectedSourceId) || null;
  const stLiveL = Boolean(status?.streaming.landscape.active);
  const stLiveP = Boolean(status?.streaming.portrait.active);
  const recOn = Boolean(status?.recording.active);
  const recPaused = Boolean(status?.recording.paused);
  const tools = status?.stream_tools;
  const chat = status?.chat;
  const storage = status?.system.storage;

  const startResizeDock = (e: React.PointerEvent) => {
    const startY = e.clientY;
    const startH = dockHeight;
    const onMove = (ev: PointerEvent) => {
      setDockHeight(Math.max(180, Math.min(460, startH + (startY - ev.clientY))));
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  return (
    <div className="h-screen w-screen flex flex-col bg-[#090b10] text-slate-100 overflow-hidden">
      {/* Top Broadcast Console Bar */}
      <header className="h-12 px-3 bg-[#0d111a] border-b border-[#1d2638] flex items-center justify-between gap-3 shrink-0">
        <div className="flex items-center gap-3 min-w-0">
          <div className="flex items-center gap-2">
            <div className="w-7 h-7 rounded-lg bg-sky-500/15 border border-sky-400/50 flex items-center justify-center text-sky-400 font-black text-xs">
              FL
            </div>
            <div className="leading-tight">
              <div className="text-sm font-bold tracking-tight text-white">FrameLink</div>
              <div className="text-[10px] text-slate-400">Broadcast Console</div>
            </div>
          </div>

          <div className="h-5 w-px bg-[#1f293d]" />

          {/* Studio Mode Switcher */}
          <div className="flex items-center bg-[#121724] border border-[#222d42] rounded-lg p-0.5 text-[11px]">
            {(
              [
                ["landscape", "16:9 Studio", Monitor],
                ["portrait", "9:16 Vertical", Smartphone],
                ["dual", "Dual View", Layers],
              ] as const
            ).map(([m, lbl, Icon]) => (
              <button
                key={m}
                onClick={() => { setMode(m); setSelectedSourceId(null); }}
                className={`flex items-center gap-1.5 px-2.5 py-1 rounded-md transition ${
                  mode === m ? "bg-sky-500/20 text-sky-300 font-medium" : "text-slate-400 hover:text-slate-200"
                }`}
              >
                <Icon className="w-3.5 h-3.5" />
                {lbl}
              </button>
            ))}
          </div>

          {/* Capture Signal Status */}
          <div className="flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-[#121724] border border-[#222d42] text-[11px]">
            <span className={`w-2 h-2 rounded-full ${status?.capture.running ? "bg-emerald-400" : "bg-red-400"}`} />
            <span className="font-mono text-slate-200">
              {status?.capture.running
                ? `${status.capture.actual_fps.toFixed(0)}/${status.capture.target_fps} FPS`
                : "Capture Offline"}
            </span>
            <button
              onClick={() => api.refreshCapture().then(() => showToast("Capture card refreshed (stream-safe)")).catch((e) => showToast(e.message))}
              className="ml-1 p-0.5 rounded hover:bg-[#1d273b] text-slate-400 hover:text-sky-300"
              title="Stream-safe USB capture card refresh"
            >
              <RefreshCw className="w-3 h-3" />
            </button>
          </div>
        </div>

        {/* Center Toast */}
        {toast && (
          <div className="px-3 py-1 rounded-md bg-sky-500/20 border border-sky-400/50 text-sky-200 text-xs truncate max-w-md">
            {toast}
          </div>
        )}

        {/* Right Telemetry + Actions */}
        <div className="flex items-center gap-2 text-[11px]">
          {(stLiveL || stLiveP) && (
            <div className="flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-red-500/20 border border-red-400/50 text-red-200 font-mono font-semibold">
              <span className="w-2 h-2 rounded-full bg-red-400 animate-pulse" />
              LIVE {fmtDuration(Math.max(status?.streaming.landscape.duration_sec || 0, status?.streaming.portrait.duration_sec || 0))}
            </div>
          )}
          {recOn && (
            <div className="flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-amber-500/20 border border-amber-400/50 text-amber-200 font-mono font-semibold">
              {recPaused ? "PAUSED" : "REC"} {fmtDuration(status?.recording.duration_sec || 0)}
            </div>
          )}

          <div className="hidden lg:flex items-center gap-2 px-2.5 py-1 rounded-md bg-[#121724] border border-[#1f293d] font-mono text-slate-300">
            <span>CPU {status?.system.cpu_percent.toFixed(0) ?? 0}%</span>
            <span className="text-slate-600">|</span>
            <span>RAM {Math.round(status?.system.ram_used_mb ?? 0)}M</span>
            {storage && (
              <>
                <span className="text-slate-600">|</span>
                <span className={storage.warning_level === "ok" ? "text-slate-300" : "text-amber-300"}>
                  <HardDrive className="w-3 h-3 inline mr-1" />
                  {storage.free_gb.toFixed(1)}G
                </span>
              </>
            )}
          </div>

          <a
            href="/download/FrameLinkSetup.exe"
            className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-md bg-sky-500/15 border border-sky-400/40 text-sky-300 hover:bg-sky-500/25 font-medium"
            title="Download native Windows installer"
          >
            <Download className="w-3.5 h-3.5" /> Windows App
          </a>

          <button
            onClick={() => setShowChatPane((v) => !v)}
            className={`p-1.5 rounded-md border ${
              showChatPane ? "bg-sky-500/20 border-sky-400/50 text-sky-300" : "bg-[#121724] border-[#222d42] text-slate-400"
            }`}
            title="Toggle Live Chat & Tools Sidebar"
          >
            <MessageSquare className="w-4 h-4" />
          </button>

          <button
            onClick={() => setShowSettings(true)}
            className="p-1.5 rounded-md bg-[#121724] border border-[#222d42] text-slate-300 hover:border-sky-400/50"
            title="Studio Settings"
          >
            <Settings className="w-4 h-4" />
          </button>
        </div>
      </header>

      {/* Main Broadcast Stage + Optional Right Drawers */}
      <div className="flex-1 min-h-0 flex overflow-hidden">
        {mode === "dual" ? (
          <div className="flex-1 min-w-0 min-h-0 grid grid-cols-2 divide-x divide-[#1d2638]">
            <CanvasStage
              scene={landScene}
              orientation="landscape"
              interactive
              captureRunning={Boolean(status?.capture.running)}
              previewEnabled={previewEnabled}
              previewFps={previewFps}
              selectedSourceId={selectedSourceId}
              streamTools={tools}
              onSelectSource={setSelectedSourceId}
              onUpdateSource={updateSource}
              onOpenInspector={() => setShowInspector(true)}
              onRefreshCapture={() => api.refreshCapture()}
              onTogglePreview={() => setPreviewEnabled((v) => !v)}
              onChangePreviewFps={setPreviewFps}
            />
            <CanvasStage
              scene={portScene}
              orientation="portrait"
              interactive={false}
              captureRunning={Boolean(status?.capture.running)}
              previewEnabled={previewEnabled}
              previewFps={previewFps}
              selectedSourceId={null}
              streamTools={tools}
              onSelectSource={() => {}}
              onUpdateSource={() => {}}
              onOpenInspector={() => {}}
              onRefreshCapture={() => {}}
              onTogglePreview={() => {}}
              onChangePreviewFps={() => {}}
            />
          </div>
        ) : (
          <CanvasStage
            scene={activeScene}
            orientation={editOrient}
            interactive
            captureRunning={Boolean(status?.capture.running)}
            previewEnabled={previewEnabled}
            previewFps={previewFps}
            selectedSourceId={selectedSourceId}
            streamTools={tools}
            onSelectSource={setSelectedSourceId}
            onUpdateSource={updateSource}
            onOpenInspector={() => setShowInspector(true)}
            onRefreshCapture={() => api.refreshCapture()}
            onTogglePreview={() => setPreviewEnabled((v) => !v)}
            onChangePreviewFps={setPreviewFps}
          />
        )}

        {showInspector && selectedSource && (
          <InspectorDrawer
            source={selectedSource}
            assets={assets}
            onChange={(p) => updateSource(selectedSource.id, p)}
            onAssetsChanged={reloadAll}
            onToast={showToast}
            onClose={() => setShowInspector(false)}
          />
        )}

        {/* Right Live Chat & Streamer Tools Sidebar */}
        {showChatPane && (
          <aside className="w-80 shrink-0 bg-[#0d111a] border-l border-[#1d2638] flex flex-col min-h-0 text-xs">
            <div className="p-3 border-b border-[#1d2638] space-y-2">
              <div className="flex items-center justify-between">
                <span className="font-semibold flex items-center gap-1.5 text-slate-200">
                  <MessageSquare className="w-3.5 h-3.5 text-sky-400" /> Live Stream Chat
                </span>
                <span className={`text-[10px] font-mono ${chat?.connected ? "text-emerald-400" : "text-slate-500"}`}>
                  {chat?.connected
                    ? `LIVE${chat.viewer_count ? ` · ${chat.viewer_count} watching` : ""}`
                    : chat?.connecting
                    ? "CONNECTING..."
                    : "OFFLINE"}
                </span>
              </div>
              <div className="flex gap-1">
                {(["youtube", "twitch"] as const).map((p) => (
                  <button
                    key={p}
                    onClick={() => setChatPlatform(p)}
                    className={`flex-1 py-1 rounded text-[11px] border uppercase ${
                      chatPlatform === p ? "bg-sky-500/20 border-sky-400/50 text-sky-300" : "bg-[#121724] border-[#222d42] text-slate-400"
                    }`}
                  >
                    {p}
                  </button>
                ))}
              </div>
              <div className="flex gap-1">
                <input
                  value={chatTarget}
                  onChange={(e) => setChatTarget(e.target.value)}
                  placeholder={chatPlatform === "youtube" ? "YouTube Live URL / @handle" : "Twitch channel"}
                  className="flex-1 min-w-0 bg-[#121724] border border-[#253149] rounded px-2 py-1 text-[11px]"
                />
                <button
                  onClick={() => api.connectChat(chatPlatform, chatTarget).then(() => showToast("Connecting live chat...")).catch((e) => showToast(e.message))}
                  className="px-2.5 py-1 rounded bg-sky-500/20 border border-sky-400/50 text-sky-200 text-[11px]"
                >
                  Go
                </button>
                <button
                  onClick={() => api.testChat()}
                  className="px-2 py-1 rounded bg-[#151c2c] border border-[#253149] text-slate-300 text-[11px]"
                  title="Send test message"
                >
                  Test
                </button>
              </div>
              {chat?.error && <div className="text-[10px] text-red-400 truncate">{chat.error}</div>}
            </div>

            <div className="flex-1 overflow-y-auto p-2.5 space-y-1.5">
              {!chat?.messages?.length ? (
                <div className="text-center text-slate-500 text-[11px] py-8">
                  Connect YouTube Live or Twitch chat above.
                  <br />
                  Use <b>FrameLink.exe</b> on Windows for the click-through on-game HUD!
                </div>
              ) : (
                chat.messages.map((m) => (
                  <div
                    key={m.seq}
                    className={`px-2 py-1 rounded ${m.superchat ? "bg-amber-950/60 border border-amber-500/40" : "bg-[#121724]/80"}`}
                  >
                    {m.superchat && <span className="text-amber-300 font-bold mr-1">[{m.superchat}]</span>}
                    {m.badge && !m.superchat && <span className="text-emerald-400 font-semibold mr-1">[{m.badge}]</span>}
                    <span className="font-semibold mr-1" style={{ color: m.color || "#38bdf8" }}>{m.author}:</span>
                    <span className="text-slate-200 break-words">{m.message}</span>
                  </div>
                ))
              )}
            </div>

            {/* Quick Live Banner + Marker footer */}
            <div className="p-2.5 border-t border-[#1d2638] space-y-2 bg-[#0b0e16]">
              <div className="flex gap-1">
                <input
                  value={bannerText}
                  onChange={(e) => setBannerText(e.target.value)}
                  placeholder="Live lower-third banner..."
                  className="flex-1 min-w-0 bg-[#121724] border border-[#253149] rounded px-2 py-1 text-[11px]"
                />
                <button
                  onClick={() =>
                    api.putStreamTools({ banner_active: !tools?.banner_active, banner_text: bannerText })
                  }
                  className={`px-2 py-1 rounded border text-[11px] flex items-center gap-1 ${
                    tools?.banner_active ? "bg-emerald-500/20 border-emerald-400 text-emerald-300" : "bg-[#151c2c] border-[#253149] text-slate-300"
                  }`}
                >
                  <Flag className="w-3 h-3" /> {tools?.banner_active ? "ON" : "Show"}
                </button>
              </div>
              <div className="flex gap-1">
                <input
                  value={markerLabel}
                  onChange={(e) => setMarkerLabel(e.target.value)}
                  placeholder="Highlight marker note..."
                  className="flex-1 min-w-0 bg-[#121724] border border-[#253149] rounded px-2 py-1 text-[11px]"
                />
                <button
                  onClick={() => {
                    api.addMarker(markerLabel).then(() => { setMarkerLabel(""); showToast("Highlight marker saved"); });
                  }}
                  className="px-2 py-1 rounded bg-indigo-500/20 border border-indigo-400/50 text-indigo-200 text-[11px] flex items-center gap-1"
                >
                  <Bookmark className="w-3 h-3" /> Mark
                </button>
              </div>
            </div>
          </aside>
        )}
      </div>

      {/* Resizable Splitter */}
      <div
        onPointerDown={startResizeDock}
        className="h-1.5 bg-[#0d111a] border-t border-[#1d2638] hover:bg-sky-500/40 cursor-row-resize shrink-0 transition-colors"
      />

      {/* Bottom Broadcast Desk (5 Crisp Panels) */}
      <section
        style={{ height: dockHeight }}
        className="shrink-0 bg-[#0d111a] grid grid-cols-12 divide-x divide-[#1d2638] text-xs overflow-hidden"
      >
        {/* 1. Scenes */}
        <div className="col-span-2 flex flex-col min-h-0 p-2.5">
          <div className="flex items-center justify-between mb-2">
            <span className="font-semibold text-[11px] uppercase tracking-wider text-slate-400">Scenes</span>
            <div className="flex gap-1">
              <button onClick={addScene} className="p-1 rounded hover:bg-[#1a2234] text-sky-400" title="New Scene">
                <Plus className="w-3.5 h-3.5" />
              </button>
              <button onClick={duplicateScene} className="p-1 rounded hover:bg-[#1a2234] text-slate-400" title="Duplicate">
                <Copy className="w-3 h-3" />
              </button>
              <button onClick={deleteScene} className="p-1 rounded hover:bg-[#1a2234] text-red-400" title="Delete">
                <Trash2 className="w-3 h-3" />
              </button>
            </div>
          </div>
          <div className="flex-1 overflow-y-auto space-y-1">
            {scenesList.map((sc) => (
              <button
                key={sc.id}
                onClick={() => {
                  const key = editOrient === "portrait" ? "active_portrait_scene_id" : "active_landscape_scene_id";
                  api.putConfig({ [key]: sc.id }).then(setConfig);
                  setSelectedSourceId(null);
                }}
                className={`w-full text-left px-2.5 py-1.5 rounded-md truncate transition ${
                  sc.id === activeScene.id
                    ? "bg-sky-500/20 border border-sky-400/50 text-sky-200 font-medium"
                    : "bg-[#121724] border border-transparent text-slate-300 hover:border-[#253149]"
                }`}
              >
                {sc.name}
              </button>
            ))}
          </div>
        </div>

        {/* 2. Sources */}
        <div className="col-span-3 flex flex-col min-h-0 p-2.5">
          <div className="flex items-center justify-between mb-2">
            <span className="font-semibold text-[11px] uppercase tracking-wider text-slate-400">Sources (Live)</span>
            <div className="flex gap-1">
              {(["image", "text", "browser", "video"] as const).map((t) => (
                <button
                  key={t}
                  onClick={() => addSource(t)}
                  className="px-1.5 py-0.5 rounded bg-[#141b2a] border border-[#253149] hover:border-sky-400/50 text-[10px] text-slate-300 capitalize"
                >
                  +{t}
                </button>
              ))}
            </div>
          </div>
          <div className="flex-1 overflow-y-auto space-y-1">
            {[...activeScene.sources]
              .sort((a, b) => b.z_index - a.z_index)
              .map((src) => (
                <div
                  key={src.id}
                  onClick={() => setSelectedSourceId(src.id)}
                  onDoubleClick={() => { setSelectedSourceId(src.id); setShowInspector(true); }}
                  className={`flex items-center justify-between gap-1 px-2 py-1.5 rounded-md cursor-pointer ${
                    selectedSourceId === src.id
                      ? "bg-sky-500/20 border border-sky-400/50"
                      : "bg-[#121724] border border-transparent hover:border-[#253149]"
                  }`}
                >
                  <span className={`truncate ${src.enabled ? "text-slate-100" : "text-slate-500 line-through"}`}>
                    {src.name}
                  </span>
                  <div className="flex items-center gap-0.5 shrink-0">
                    <button
                      onClick={(e) => { e.stopPropagation(); updateSource(src.id, { enabled: !src.enabled }); }}
                      className={`p-1 rounded hover:bg-[#1c263b] ${src.enabled ? "text-sky-400" : "text-slate-500"}`}
                      title="Show / Hide live on stream"
                    >
                      {src.enabled ? <Eye className="w-3.5 h-3.5" /> : <EyeOff className="w-3.5 h-3.5" />}
                    </button>
                    <button
                      onClick={(e) => { e.stopPropagation(); updateSource(src.id, { locked: !src.locked }); }}
                      className="p-1 rounded hover:bg-[#1c263b] text-slate-400"
                    >
                      {src.locked ? <Lock className="w-3 h-3 text-amber-400" /> : <Unlock className="w-3 h-3" />}
                    </button>
                    <button
                      onClick={(e) => { e.stopPropagation(); moveSourceZ(src.id, 1); }}
                      className="p-1 rounded hover:bg-[#1c263b] text-slate-400"
                    >
                      <ArrowUp className="w-3 h-3" />
                    </button>
                    <button
                      onClick={(e) => { e.stopPropagation(); moveSourceZ(src.id, -1); }}
                      className="p-1 rounded hover:bg-[#1c263b] text-slate-400"
                    >
                      <ArrowDown className="w-3 h-3" />
                    </button>
                    <button
                      onClick={(e) => { e.stopPropagation(); deleteSource(src.id); }}
                      className="p-1 rounded hover:bg-red-950/60 text-red-400"
                    >
                      <Trash2 className="w-3 h-3" />
                    </button>
                  </div>
                </div>
              ))}
          </div>
        </div>

        {/* 3. Audio Mixer */}
        <div className="col-span-3 flex flex-col min-h-0 p-2.5">
          <div className="flex items-center justify-between mb-2">
            <span className="font-semibold text-[11px] uppercase tracking-wider text-slate-400">Audio Mixer</span>
            <span className="text-[10px] font-mono text-slate-500">
              Sync {status?.audio.av_sync_diff_ms.toFixed(0) ?? 0}ms
            </span>
          </div>
          <div className="flex-1 overflow-y-auto space-y-2.5">
            {[
              {
                label: "HDMI Capture",
                muted: Boolean(config?.audio.master_muted),
                vol: config?.audio.master_volume ?? 1,
                dbL: status?.audio.rms_l_db ?? -90,
                dbR: status?.audio.rms_r_db ?? -90,
                onMute: () => updateAudio({ master_muted: !config?.audio.master_muted }),
                onVol: (v: number) => updateAudio({ master_volume: v }),
              },
              {
                label: `Windows Mic ${status?.audio.mic_connected ? "●" : ""}`,
                muted: Boolean(config?.audio.mic_muted),
                vol: config?.audio.mic_volume ?? 1,
                dbL: status?.audio.mic_rms_l_db ?? -90,
                dbR: status?.audio.mic_rms_r_db ?? -90,
                onMute: () => updateAudio({ mic_muted: !config?.audio.mic_muted }),
                onVol: (v: number) => updateAudio({ mic_volume: v }),
              },
              {
                label: `Desktop Bridge ${status?.audio.desktop_connected ? "●" : ""}`,
                muted: Boolean(config?.audio.desktop_muted),
                vol: config?.audio.desktop_volume ?? 1,
                dbL: status?.audio.desktop_rms_l_db ?? -90,
                dbR: status?.audio.desktop_rms_r_db ?? -90,
                onMute: () => updateAudio({ desktop_muted: !config?.audio.desktop_muted }),
                onVol: (v: number) => updateAudio({ desktop_volume: v }),
              },
            ].map((ch) => (
              <div key={ch.label} className="p-2 rounded-md bg-[#121724] border border-[#1d2638] space-y-1">
                <div className="flex items-center justify-between text-[11px]">
                  <span className="font-medium text-slate-200 flex items-center gap-1">
                    {ch.label.includes("Mic") ? <Mic className="w-3 h-3 text-sky-400" /> : <Volume2 className="w-3 h-3 text-sky-400" />}
                    {ch.label}
                  </span>
                  <div className="flex items-center gap-1.5">
                    <span className="font-mono text-[10px] text-slate-400">{Math.round(ch.vol * 100)}%</span>
                    <button
                      onClick={ch.onMute}
                      className={`p-0.5 rounded ${ch.muted ? "bg-red-500/20 text-red-400" : "text-slate-400 hover:text-white"}`}
                    >
                      {ch.muted ? <VolumeX className="w-3.5 h-3.5" /> : <Volume2 className="w-3.5 h-3.5" />}
                    </button>
                  </div>
                </div>
                <input
                  type="range"
                  min={0}
                  max={2}
                  step={0.05}
                  value={ch.vol}
                  onChange={(e) => ch.onVol(Number(e.target.value))}
                  className="w-full h-1.5"
                />
                <div className="space-y-0.5">
                  {[ch.dbL, ch.dbR].map((db, idx) => (
                    <div key={idx} className="h-1.5 rounded-full bg-[#090c13] overflow-hidden">
                      <div
                        className="h-full bg-gradient-to-r from-emerald-500 via-amber-400 to-red-500 transition-all duration-75"
                        style={{ width: `${ch.muted ? 0 : dbToPct(db)}%` }}
                      />
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </div>
        </div>

        {/* 4. Instant Live Stream Tools */}
        <div className="col-span-2 flex flex-col min-h-0 p-2.5 gap-2">
          <span className="font-semibold text-[11px] uppercase tracking-wider text-slate-400">Live Tools</span>
          <div className="grid grid-cols-1 gap-1.5 flex-1 overflow-y-auto">
            <button
              onClick={() => api.putStreamTools({ brb_active: !tools?.brb_active })}
              className={`flex items-center justify-center gap-1.5 py-1.5 rounded-md border font-medium ${
                tools?.brb_active
                  ? "bg-amber-500/25 border-amber-400 text-amber-200"
                  : "bg-[#121724] border-[#253149] text-slate-200 hover:border-amber-400/50"
              }`}
            >
              <Pause className="w-3.5 h-3.5" /> {tools?.brb_active ? "BRB ACTIVE" : "BRB Screen"}
            </button>
            <button
              onClick={() => api.putStreamTools({ privacy_shield: !tools?.privacy_shield })}
              className={`flex items-center justify-center gap-1.5 py-1.5 rounded-md border font-medium ${
                tools?.privacy_shield
                  ? "bg-red-500/30 border-red-400 text-red-100"
                  : "bg-[#121724] border-[#253149] text-slate-200 hover:border-red-400/50"
              }`}
            >
              <ShieldAlert className="w-3.5 h-3.5" /> {tools?.privacy_shield ? "SCREEN HIDDEN" : "Privacy Shield"}
            </button>
            <div className="p-2 rounded-md bg-[#121724] border border-[#1d2638] space-y-1.5">
              <div className="flex items-center justify-between text-[10px] text-slate-400">
                <span className="flex items-center gap-1"><Clock className="w-3 h-3" /> Countdown</span>
                {tools?.countdown_active && (
                  <button
                    onClick={() => api.putStreamTools({ countdown_active: false })}
                    className="text-red-400 hover:underline"
                  >
                    Stop
                  </button>
                )}
              </div>
              <div className="grid grid-cols-3 gap-1">
                {[1, 3, 5].map((m) => (
                  <button
                    key={m}
                    onClick={() => api.putStreamTools({ countdown_seconds: m * 60, countdown_label: "STARTING SOON" })}
                    className="py-1 rounded bg-[#182133] hover:bg-sky-500/20 border border-[#273552] text-[11px]"
                  >
                    {m}m
                  </button>
                ))}
              </div>
            </div>
            <label className="flex items-center gap-1.5 px-1 text-[11px] text-slate-300">
              <input
                type="checkbox"
                checked={Boolean(tools?.chat_on_stream)}
                onChange={(e) => api.putStreamTools({ chat_on_stream: e.target.checked })}
              />
              Burn Chat on Stream
            </label>
          </div>
        </div>

        {/* 5. Master Broadcast Controls */}
        <div className="col-span-2 flex flex-col min-h-0 p-2.5 gap-1.5">
          <span className="font-semibold text-[11px] uppercase tracking-wider text-slate-400 mb-0.5">Broadcast</span>
          <button
            onClick={() =>
              (stLiveL ? api.stopStream("landscape") : api.startStream("landscape", landScene.id))
                .then(() => showToast(stLiveL ? "16:9 Stream Stopped" : "16:9 Stream LIVE"))
                .catch((e) => showToast(e.message))
            }
            className={`w-full py-2 rounded-md border font-semibold flex items-center justify-center gap-1.5 ${
              stLiveL
                ? "bg-red-600/30 border-red-400 text-red-100"
                : "bg-sky-500/20 border-sky-400/60 text-sky-200 hover:bg-sky-500/30"
            }`}
          >
            {stLiveL ? <Square className="w-3.5 h-3.5" /> : <Radio className="w-3.5 h-3.5" />}
            {stLiveL ? "Stop Stream" : "Go Live (16:9)"}
          </button>

          {recOn ? (
            <div className="grid grid-cols-5 gap-1">
              <button
                onClick={() => api.stopRecording().then(() => { reloadAll(); showToast("Recording saved"); })}
                className="col-span-3 py-1.5 rounded-md bg-red-600/30 border border-red-400 text-red-100 font-semibold flex items-center justify-center gap-1"
              >
                <Square className="w-3 h-3" /> Stop Rec
              </button>
              <button
                onClick={() => (recPaused ? api.resumeRecording() : api.pauseRecording())}
                className="col-span-2 py-1.5 rounded-md bg-amber-500/20 border border-amber-400/60 text-amber-200 flex items-center justify-center gap-1"
              >
                {recPaused ? <Play className="w-3 h-3" /> : <Pause className="w-3 h-3" />}
                {recPaused ? "Res" : "Pause"}
              </button>
            </div>
          ) : (
            <button
              onClick={() => api.startRecording({ orientation: editOrient, scene_id: activeScene.id }).then(() => showToast("Recording started")).catch((e) => showToast(e.message))}
              className="w-full py-1.5 rounded-md bg-[#161e2e] border border-[#2a3854] hover:border-red-400/60 text-slate-100 font-medium flex items-center justify-center gap-1.5"
            >
              <Circle className="w-3 h-3 text-red-400 fill-red-400" /> Start Recording
            </button>
          )}

          <button
            onClick={() =>
              (stLiveP ? api.stopStream("portrait") : api.startStream("portrait", portScene.id))
                .then(() => showToast(stLiveP ? "9:16 Stream Stopped" : "9:16 Vertical LIVE"))
                .catch((e) => showToast(e.message))
            }
            className={`w-full py-1.5 rounded-md border flex items-center justify-center gap-1.5 ${
              stLiveP
                ? "bg-red-600/25 border-red-400 text-red-100"
                : "bg-[#121724] border-[#253149] text-slate-300 hover:border-sky-400/50"
            }`}
          >
            <Smartphone className="w-3.5 h-3.5" /> {stLiveP ? "Stop 9:16" : "Vertical Stream"}
          </button>

          <button
            onClick={() => { reloadAll(); setShowRecordings(true); }}
            className="w-full py-1.5 rounded-md bg-[#121724] border border-[#253149] hover:border-sky-400/50 text-slate-200 flex items-center justify-center gap-1.5"
          >
            <Film className="w-3.5 h-3.5 text-sky-400" /> Recordings & Compress
          </button>

          <div className="mt-auto flex items-center justify-between text-[10px] text-slate-500 pt-1">
            <span>{wsOk ? "● Realtime WS" : "○ Reconnecting..."}</span>
            <span>FrameLink v1.0.0</span>
          </div>
        </div>
      </section>

      {showRecordings && (
        <RecordingsModal
          recordings={recordings}
          compression={status?.compression}
          storage={storage}
          onRefresh={reloadAll}
          onToast={showToast}
          onClose={() => setShowRecordings(false)}
        />
      )}

      {showSettings && config && (
        <SettingsModal
          config={config}
          devices={devices}
          onConfigUpdated={setConfig}
          onToast={showToast}
          onClose={() => setShowSettings(false)}
        />
      )}
    </div>
  );
}

export default App;
