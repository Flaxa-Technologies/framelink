import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  AppWindow,
  ArrowDown,
  ArrowDownToLine,
  ArrowUp,
  ArrowUpToLine,
  Bookmark,
  Circle,
  Clock,
  Copy,
  Crosshair,
  Download,
  Edit3,
  ExternalLink,
  Eye,
  EyeOff,
  Film,
  Flag,
  HardDrive,
  Headphones,
  Keyboard,
  Layers,
  LayoutGrid,
  Lock,
  LockOpen,
  Maximize2,
  MessageCircle,
  MessageSquare,
  Mic,
  Monitor,
  Palette,
  Pause,
  Play,
  Plus,
  Radio,
  RefreshCw,
  Server,
  Settings,
  ShieldAlert,
  Sliders,
  Smartphone,
  Square,
  StretchHorizontal,
  Trash2,
  Unlock,
  Volume2,
  VolumeX,
} from "lucide-react";
import {
  api,
  fmtDuration,
  isDesktopApp,
  localApi,
  serverUrl,
  setServerBase,
  wsTelemetryUrl,
  type LocalState,
} from "./api";
import { AudioRouterModal } from "./components/AudioRouterModal";
import { CanvasStage } from "./components/CanvasStage";
import { ChatHudModal } from "./components/ChatHudModal";
import { ColorGradeModal, DEFAULT_VIDEO_COLOR } from "./components/ColorGradeModal";
import { ContextMenu, type ContextMenuItem } from "./components/ContextMenu";
import { DiscordPanel, resolveDiscordUrls } from "./components/DiscordPanel";
import { GameChatHud } from "./components/GameChatHud";
import { InspectorDrawer } from "./components/InspectorDrawer";
import { RecordingsModal } from "./components/RecordingsModal";
import { SettingsModal } from "./components/SettingsModal";
import { SetupInstallerView } from "./components/SetupInstallerView";
import { ShortcutsModal, type HotkeyTab } from "./components/ShortcutsModal";
import { UbuntuSetupWizard } from "./components/UbuntuSetupModal";
import { UpdaterModal } from "./components/UpdaterModal";
import { WindowCaptureModal } from "./components/WindowCaptureModal";
import { keyEventToRaw } from "./utils/hotkeyCapture";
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

const DEFAULT_DOCK_COLS = [15, 24, 25, 17, 19]; // Scenes, Sources, Audio, Tools, Controls (%)
const DEFAULT_DOCK_HEIGHT = 248;
const DEFAULT_CHAT_WIDTH = 310;

function dbToPct(db: number): number {
  return Math.max(0, Math.min(100, ((db + 65) / 65) * 100));
}

function loadSavedNum(key: string, fallback: number, min: number, max: number): number {
  try {
    const v = Number(localStorage.getItem(key));
    if (Number.isFinite(v) && v >= min && v <= max) return v;
  } catch {
    /* ignore */
  }
  return fallback;
}

function loadSavedCols(): number[] {
  try {
    const raw = localStorage.getItem("fl_dock_cols");
    if (raw) {
      const arr = JSON.parse(raw);
      if (Array.isArray(arr) && arr.length === 5 && arr.every((x) => typeof x === "number" && x >= 8)) {
        const sum = arr.reduce((a, b) => a + b, 0);
        if (sum > 90 && sum < 110) return arr;
      }
    }
  } catch {
    /* ignore */
  }
  return [...DEFAULT_DOCK_COLS];
}

function StudioApp() {
  const desktop = isDesktopApp();
  const [local, setLocal] = useState<LocalState | null>(null);
  const [serverInput, setServerInput] = useState("");
  const [activeServer, setActiveServer] = useState("");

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
  const [showChatHudModal, setShowChatHudModal] = useState(false);
  const [showColorModal, setShowColorModal] = useState(false);
  const [showRecordings, setShowRecordings] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [showAudioRouter, setShowAudioRouter] = useState(false);
  const [showShortcuts, setShowShortcuts] = useState(false);
  const [shortcutFocus, setShortcutFocus] = useState<{
    tab: HotkeyTab;
    sourceId?: string | null;
    sceneId?: string | null;
  } | null>(null);
  const [quickBind, setQuickBind] = useState<{ kind: "source" | "scene"; id: string; name: string } | null>(null);
  const [showUbuntuSetup, setShowUbuntuSetup] = useState(false);
  const [showUpdater, setShowUpdater] = useState(false);
  const [showWindowCapture, setShowWindowCapture] = useState(false);
  const [showDiscord, setShowDiscord] = useState(false);
  const [openMenu, setOpenMenu] = useState<string | null>(null);
  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number; items: ContextMenuItem[] } | null>(null);

  const [previewEnabled, setPreviewEnabled] = useState(true);
  const [tabVisible, setTabVisible] = useState(true);
  const [previewFps, setPreviewFps] = useState(20);

  // Fully adjustable panel dimensions (persisted!)
  const [dockHeight, setDockHeight] = useState(() => loadSavedNum("fl_dock_h", DEFAULT_DOCK_HEIGHT, 145, 620));
  const [chatWidth, setChatWidth] = useState(() => loadSavedNum("fl_chat_w", DEFAULT_CHAT_WIDTH, 220, 560));
  const [discordWidth, setDiscordWidth] = useState(() => loadSavedNum("fl_discord_w", 520, 320, 960));
  const [dockCols, setDockCols] = useState<number[]>(loadSavedCols);
  const [draggingSplit, setDraggingSplit] = useState<string | null>(null);
  const dockRef = useRef<HTMLElement>(null);

  const [chatPlatform, setChatPlatform] = useState<"youtube" | "twitch">("youtube");
  const [chatTarget, setChatTarget] = useState("");
  const [bannerText, setBannerText] = useState("");
  const [markerLabel, setMarkerLabel] = useState("");
  const [toast, setToast] = useState<string | null>(null);
  const toastTimer = useRef<number | null>(null);
  const lastLocalToastSeq = useRef<number>(0);
  const firstRunTriggered = useRef(false);
  const colorSaveTimer = useRef<number | null>(null);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimer.current) window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 3200);
  }, []);

  // Globally suppress Chromium browser right-click menu (allow inside text inputs only)
  useEffect(() => {
    const blockBrowserContextMenu = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA")) return;
      e.preventDefault();
    };
    const closeMenuOnOutside = () => setOpenMenu(null);
    window.addEventListener("contextmenu", blockBrowserContextMenu);
    window.addEventListener("click", closeMenuOnOutside);
    return () => {
      window.removeEventListener("contextmenu", blockBrowserContextMenu);
      window.removeEventListener("click", closeMenuOnOutside);
    };
  }, []);

  // Auto-pause MJPEG preview when minimized/hidden so RAM & GPU stay low while gaming
  useEffect(() => {
    const onVis = () => setTabVisible(document.visibilityState === "visible");
    document.addEventListener("visibilitychange", onVis);
    return () => document.removeEventListener("visibilitychange", onVis);
  }, []);

  // Persist layout sizes cleanly
  useEffect(() => {
    try {
      localStorage.setItem("fl_dock_h", String(Math.round(dockHeight)));
      localStorage.setItem("fl_chat_w", String(Math.round(chatWidth)));
      localStorage.setItem("fl_dock_cols", JSON.stringify(dockCols));
    } catch {
      /* ignore */
    }
  }, [dockHeight, chatWidth, dockCols]);

  const resetPanelLayout = () => {
    setDockHeight(DEFAULT_DOCK_HEIGHT);
    setChatWidth(DEFAULT_CHAT_WIDTH);
    setDockCols([...DEFAULT_DOCK_COLS]);
    setShowChatPane(true);
    showToast("Panel layout reset to defaults");
  };

  // Poll local Rust desktop bridge state when running inside FrameLink.exe
  useEffect(() => {
    if (!desktop) return;
    let alive = true;
    const poll = async () => {
      try {
        const st = await localApi.getState();
        if (!alive) return;
        setLocal(st);
        if (!firstRunTriggered.current) {
          firstRunTriggered.current = true;
          if (st.server_addr) {
            setServerBase(st.server_addr);
            setServerInput(st.server_addr);
            setActiveServer(st.server_addr);
          }
          if (st.first_run) {
            setShowUbuntuSetup(true);
          }
        }
        if (st.last_toast && st.last_toast.seq > lastLocalToastSeq.current) {
          lastLocalToastSeq.current = st.last_toast.seq;
          showToast(st.last_toast.msg);
        }
      } catch {
        /* ignore */
      }
    };
    poll();
    const id = window.setInterval(poll, 350);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, [desktop, showToast]);

  const reloadAll = useCallback(async () => {
    if (desktop && !activeServer) return;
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
      showToast(`Server error: ${(err as Error).message}`);
    }
  }, [desktop, activeServer, showToast]);

  useEffect(() => {
    if (desktop && !activeServer) return;
    reloadAll();
    let ws: WebSocket | null = null;
    let alive = true;
    const connect = () => {
      if (!alive) return;
      ws = new WebSocket(wsTelemetryUrl());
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
  }, [desktop, activeServer, reloadAll]);

  const applyNewServer = async (addr: string) => {
    const clean = addr.trim();
    if (!clean) return;
    setServerBase(clean);
    setServerInput(clean);
    setActiveServer(clean);
    if (desktop) {
      await localApi.setServer(clean).catch(() => {});
    }
    showToast(`Connecting to ${clean}...`);
  };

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
      background_color: "#0b0c10",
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

  const duplicateSource = (srcId: string) => {
    const orig = activeScene.sources.find((s) => s.id === srcId);
    if (!orig) return;
    const id = `src-${Date.now()}`;
    const copy: SceneSource = {
      ...JSON.parse(JSON.stringify(orig)),
      id,
      name: `${orig.name} Copy`,
      x: orig.x + 24,
      y: orig.y + 24,
      z_index: activeScene.sources.length,
    };
    const next = scenesList.map((sc) => (sc.id === activeScene.id ? { ...sc, sources: [...sc.sources, copy] } : sc));
    saveScenes(editOrient, next);
    setSelectedSourceId(id);
  };

  const deleteSource = (srcId: string) => {
    const next = scenesList.map((sc) =>
      sc.id === activeScene.id ? { ...sc, sources: sc.sources.filter((s) => s.id !== srcId) } : sc
    );
    saveScenes(editOrient, next);
    if (selectedSourceId === srcId) setSelectedSourceId(null);
  };

  const moveSourceZ = (srcId: string, dir: 1 | -1 | "top" | "bottom") => {
    const ordered = [...activeScene.sources].sort((a, b) => a.z_index - b.z_index);
    const idx = ordered.findIndex((s) => s.id === srcId);
    if (idx < 0) return;
    if (dir === "top") {
      const [item] = ordered.splice(idx, 1);
      ordered.push(item);
    } else if (dir === "bottom") {
      const [item] = ordered.splice(idx, 1);
      ordered.unshift(item);
    } else {
      const sw = idx + dir;
      if (sw < 0 || sw >= ordered.length) return;
      [ordered[idx], ordered[sw]] = [ordered[sw], ordered[idx]];
    }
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
      background_color: "#0b0c10",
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

  const renameScene = (sc: Scene) => {
    const nextName = window.prompt("Rename Scene:", sc.name);
    if (!nextName || !nextName.trim()) return;
    const next = scenesList.map((s) => (s.id === sc.id ? { ...s, name: nextName.trim() } : s));
    saveScenes(editOrient, next);
  };

  const duplicateScene = (target?: Scene) => {
    const srcSc = target || activeScene;
    const id = `scene-${Date.now()}`;
    const copy: Scene = { ...JSON.parse(JSON.stringify(srcSc)), id, name: `${srcSc.name} Copy` };
    saveScenes(editOrient, [...scenesList, copy], id);
  };

  const deleteScene = (targetId?: string) => {
    if (scenesList.length <= 1) return;
    const delId = targetId || activeScene.id;
    const rest = scenesList.filter((s) => s.id !== delId);
    saveScenes(editOrient, rest, delId === activeScene.id ? rest[0].id : undefined);
  };

  const updateAudio = async (patch: Record<string, unknown>) => {
    if (!config) return;
    setConfig({ ...config, audio: { ...config.audio, ...patch } as StudioConfig["audio"] });
    await api.putConfig({ audio: patch }).catch(() => {});
  };

  // Smooth mouse-drag panel splitters (Vertical dock, Right chat pane, and 4 Horizontal dock dividers!)
  const startVerticalDockDrag = (e: React.MouseEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const startH = dockHeight;
    setDraggingSplit("dock-v");
    const onMove = (ev: MouseEvent) => {
      const maxH = Math.max(260, Math.floor(window.innerHeight * 0.72));
      setDockHeight(Math.max(145, Math.min(maxH, startH + (startY - ev.clientY))));
    };
    const onUp = () => {
      setDraggingSplit(null);
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const startChatWidthDrag = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = chatWidth;
    setDraggingSplit("chat-h");
    const onMove = (ev: MouseEvent) => {
      setChatWidth(Math.max(220, Math.min(580, startW + (startX - ev.clientX))));
    };
    const onUp = () => {
      setDraggingSplit(null);
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const startDiscordWidthDrag = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = discordWidth;
    setDraggingSplit("discord-h");
    const onMove = (ev: MouseEvent) => {
      const maxW = Math.max(420, Math.floor(window.innerWidth * 0.68));
      const next = Math.max(320, Math.min(maxW, startW + (startX - ev.clientX)));
      setDiscordWidth(next);
      try {
        localStorage.setItem("fl_discord_w", String(Math.round(next)));
      } catch {
        /* ignore */
      }
    };
    const onUp = () => {
      setDraggingSplit(null);
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const popOutDiscordWindow = () => {
    const port = Number(localStorage.getItem("fl_discord_port") || "8095") || 8095;
    const { vncUrl } = resolveDiscordUrls(port);
    if (desktop) {
      localApi
        .discordPopout(vncUrl)
        .then(() => {
          setShowDiscord(false);
          showToast("Opened Discord in separate low-RAM window");
        })
        .catch((e) => showToast(`Pop-out error: ${(e as Error).message}`));
    } else {
      window.open(vncUrl, "FrameLinkDiscord", "width=1080,height=680,menubar=no,toolbar=no");
      setShowDiscord(false);
    }
  };

  const startDockColDrag = (idx: number, e: React.MouseEvent) => {
    e.preventDefault();
    const totalW = dockRef.current?.getBoundingClientRect().width || window.innerWidth;
    const startX = e.clientX;
    const origCols = [...dockCols];
    const pairSum = origCols[idx] + origCols[idx + 1];
    setDraggingSplit(`col-${idx}`);
    const onMove = (ev: MouseEvent) => {
      const deltaPct = ((ev.clientX - startX) / totalW) * 100;
      const nextA = Math.max(9, Math.min(pairSum - 9, origCols[idx] + deltaPct));
      const nextB = pairSum - nextA;
      const updated = [...origCols];
      updated[idx] = nextA;
      updated[idx + 1] = nextB;
      setDockCols(updated);
    };
    const onUp = () => {
      setDraggingSplit(null);
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const applyHotkeysState = useCallback((hk: LocalState["hotkeys"]) => {
    setLocal((prev) => (prev ? { ...prev, hotkeys: hk } : prev));
  }, []);

  useEffect(() => {
    if (!desktop) return;
    if (!quickBind) return;
    localApi.pauseHotkeys(true).catch(() => {});
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setQuickBind(null);
        return;
      }
      const raw = keyEventToRaw(e);
      if (!raw) return;
      localApi
        .saveHotkey({ kind: quickBind.kind, id: quickBind.id, raw })
        .then((res) => {
          if (res?.hotkeys) applyHotkeysState(res.hotkeys);
          setQuickBind(null);
          showToast(`Keybind set for ${quickBind.name}`);
        })
        .catch(() => setQuickBind(null));
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      localApi.pauseHotkeys(false).catch(() => {});
    };
  }, [desktop, quickBind, applyHotkeysState, showToast]);

  const openSceneContextMenu = (e: React.MouseEvent, sc: Scene) => {
    e.preventDefault();
    e.stopPropagation();
    const scBind = local?.hotkeys.scenes?.[sc.id]?.combo || "";
    setCtxMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        {
          label: "Switch to Scene",
          icon: <Monitor className="w-3.5 h-3.5" />,
          onClick: () => {
            const key = editOrient === "portrait" ? "active_portrait_scene_id" : "active_landscape_scene_id";
            api.putConfig({ [key]: sc.id }).then(setConfig);
            setSelectedSourceId(null);
          },
        },
        ...(desktop
          ? [
              {
                label: scBind ? `Edit Scene Keybind (${scBind})...` : "Set Scene Switch Keybind...",
                icon: <Keyboard className="w-3.5 h-3.5" />,
                onClick: () => {
                  setShortcutFocus({ tab: "scenes", sceneId: sc.id });
                  setShowShortcuts(true);
                },
              },
            ]
          : []),
        { label: "Rename Scene...", icon: <Edit3 className="w-3.5 h-3.5" />, onClick: () => renameScene(sc) },
        { label: "Duplicate Scene", icon: <Copy className="w-3.5 h-3.5" />, onClick: () => duplicateScene(sc) },
        { divider: true },
        {
          label: "Delete Scene",
          danger: true,
          disabled: scenesList.length <= 1,
          icon: <Trash2 className="w-3.5 h-3.5" />,
          onClick: () => deleteScene(sc.id),
        },
      ],
    });
  };

  const openSourceListContextMenu = (e: React.MouseEvent, src: SceneSource) => {
    e.preventDefault();
    e.stopPropagation();
    setSelectedSourceId(src.id);
    const cw = activeScene.canvas_width;
    const ch = activeScene.canvas_height;
    const srcBind = local?.hotkeys.sources?.[src.id]?.combo || "";
    setCtxMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: "Properties", icon: <Sliders className="w-3.5 h-3.5" />, onClick: () => setShowInspector(true) },
        ...(desktop
          ? [
              {
                label: srcBind ? `Edit Hide / Show Keybind (${srcBind})...` : "Set Hide / Show Keybind...",
                icon: <Keyboard className="w-3.5 h-3.5" />,
                onClick: () => {
                  setShortcutFocus({ tab: "sources", sourceId: src.id });
                  setShowShortcuts(true);
                },
              },
              ...(srcBind
                ? [
                    {
                      label: "Clear Hide / Show Keybind",
                      icon: <Trash2 className="w-3.5 h-3.5" />,
                      onClick: () => {
                        localApi.saveHotkey({ kind: "source", id: src.id, raw: "none" }).then((res) => {
                          if (res?.hotkeys) applyHotkeysState(res.hotkeys);
                          showToast(`Cleared keybind for ${src.name}`);
                        });
                      },
                    },
                  ]
                : []),
            ]
          : []),
        { divider: true },
        { label: "Fit to Screen", icon: <Maximize2 className="w-3.5 h-3.5" />, onClick: () => updateSource(src.id, { x: 0, y: 0, width: cw, height: ch }) },
        {
          label: "Center to Screen",
          icon: <Crosshair className="w-3.5 h-3.5" />,
          onClick: () => updateSource(src.id, { x: Math.round((cw - src.width) / 2), y: Math.round((ch - src.height) / 2) }),
        },
        { label: "Stretch to Screen", icon: <StretchHorizontal className="w-3.5 h-3.5" />, onClick: () => updateSource(src.id, { x: 0, y: 0, width: cw, height: ch }) },
        { divider: true },
        { label: "Bring to Front", icon: <ArrowUpToLine className="w-3.5 h-3.5" />, onClick: () => moveSourceZ(src.id, "top") },
        { label: "Move Up", icon: <ArrowUp className="w-3.5 h-3.5" />, onClick: () => moveSourceZ(src.id, 1) },
        { label: "Move Down", icon: <ArrowDown className="w-3.5 h-3.5" />, onClick: () => moveSourceZ(src.id, -1) },
        { label: "Send to Back", icon: <ArrowDownToLine className="w-3.5 h-3.5" />, onClick: () => moveSourceZ(src.id, "bottom") },
        { divider: true },
        { label: src.enabled ? "Hide Source" : "Show Source", icon: src.enabled ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />, onClick: () => updateSource(src.id, { enabled: !src.enabled }) },
        { label: src.locked ? "Unlock" : "Lock", icon: src.locked ? <Unlock className="w-3.5 h-3.5" /> : <Lock className="w-3.5 h-3.5" />, onClick: () => updateSource(src.id, { locked: !src.locked }) },
        { label: "Duplicate", icon: <Copy className="w-3.5 h-3.5" />, onClick: () => duplicateSource(src.id) },
        { divider: true },
        { label: "Remove", danger: true, icon: <Trash2 className="w-3.5 h-3.5" />, onClick: () => deleteSource(src.id) },
      ],
    });
  };

  const selectedSource = activeScene.sources.find((s) => s.id === selectedSourceId) || null;
  const stLiveL = Boolean(status?.streaming.landscape.active);
  const stLiveP = Boolean(status?.streaming.portrait.active);
  const recOn = Boolean(status?.recording.active);
  const recPaused = Boolean(status?.recording.paused);
  const tools = status?.stream_tools;
  const chat = status?.chat;
  const storage = status?.system.storage;
  const effectivePreview = previewEnabled && tabVisible;

  const menuDefs: Record<string, ContextMenuItem[]> = {
    File: [
      { label: "Recordings & Offline Compressor...", icon: <Film className="w-3.5 h-3.5" />, onClick: () => { reloadAll(); setShowRecordings(true); } },
      { label: "Studio Settings...", icon: <Settings className="w-3.5 h-3.5" />, onClick: () => setShowSettings(true) },
      { divider: true },
      ...(desktop
        ? [{ label: "Setup Ubuntu Server (SSH Wizard)...", icon: <Server className="w-3.5 h-3.5" />, onClick: () => setShowUbuntuSetup(true) }]
        : []),
      {
        label: "Check for Updates (Windows & Ubuntu)...",
        icon: <Download className="w-3.5 h-3.5" />,
        onClick: () => {
          if (desktop) localApi.checkUpdate().catch(() => {});
          setShowUpdater(true);
        },
      },
    ],
    Edit: [
      { label: "Add Image Source", icon: <Plus className="w-3.5 h-3.5" />, onClick: () => addSource("image") },
      { label: "Add Text Source", icon: <Plus className="w-3.5 h-3.5" />, onClick: () => addSource("text") },
      { label: "Add Browser Source", icon: <Plus className="w-3.5 h-3.5" />, onClick: () => addSource("browser") },
      { label: "Add Video Source", icon: <Plus className="w-3.5 h-3.5" />, onClick: () => addSource("video") },
      { divider: true },
      { label: "New Scene", icon: <Plus className="w-3.5 h-3.5" />, onClick: addScene },
      { label: "Duplicate Active Scene", icon: <Copy className="w-3.5 h-3.5" />, onClick: () => duplicateScene() },
    ],
    View: [
      { label: "Landscape Studio (16:9)", icon: <Monitor className="w-3.5 h-3.5" />, onClick: () => setMode("landscape") },
      { label: "Vertical Studio (9:16)", icon: <Smartphone className="w-3.5 h-3.5" />, onClick: () => setMode("portrait") },
      { label: "Dual Preview (16:9 + 9:16)", icon: <Layers className="w-3.5 h-3.5" />, onClick: () => setMode("dual") },
      { divider: true },
      { label: showChatPane ? "Hide Live Chat Sidebar" : "Show Live Chat Sidebar", icon: <MessageSquare className="w-3.5 h-3.5" />, onClick: () => setShowChatPane((v) => !v) },
      { label: previewEnabled ? "Pause Live Preview" : "Resume Live Preview", icon: previewEnabled ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />, onClick: () => setPreviewEnabled((v) => !v) },
      { divider: true },
      { label: "Reset Panel Layout", icon: <LayoutGrid className="w-3.5 h-3.5" />, onClick: resetPanelLayout },
    ],
    Tools: [
      ...(desktop
        ? [
            { label: "Game / Window Capture → Capture Card...", icon: <AppWindow className="w-3.5 h-3.5" />, onClick: () => setShowWindowCapture(true) },
            { label: "Windows Audio Router (Mic + Y-Splitter)...", icon: <Headphones className="w-3.5 h-3.5" />, onClick: () => setShowAudioRouter(true) },
            { label: "Customize On-Game Chat HUD...", icon: <Palette className="w-3.5 h-3.5" />, onClick: () => setShowChatHudModal(true) },
            { label: "Global Windows Shortcuts...", icon: <Keyboard className="w-3.5 h-3.5" />, onClick: () => setShowShortcuts(true) },
            { divider: true },
          ]
        : []),
      {
        label: showDiscord ? "Close Discord Dock Panel" : "Open Discord Dock Panel",
        icon: <MessageCircle className="w-3.5 h-3.5" />,
        onClick: () => setShowDiscord((v) => !v),
      },
      {
        label: "Pop Out Discord in Separate Window",
        icon: <ExternalLink className="w-3.5 h-3.5" />,
        onClick: popOutDiscordWindow,
      },
      {
        label: "Video Color Grading (Brightness / Contrast / Vibrance)...",
        icon: <Sliders className="w-3.5 h-3.5" />,
        onClick: () => setShowColorModal(true),
      },
      {
        label: "Refresh Capture Card (Stream-Safe)",
        icon: <RefreshCw className="w-3.5 h-3.5" />,
        onClick: () => api.refreshCapture().then(() => showToast("Capture card refreshed (stream-safe)")),
      },
      {
        label: tools?.brb_active ? "Turn OFF BRB Screen" : "Activate BRB Screen",
        icon: <Pause className="w-3.5 h-3.5" />,
        onClick: () => api.putStreamTools({ brb_active: !tools?.brb_active }),
      },
      {
        label: tools?.privacy_shield ? "Turn OFF Privacy Shield" : "Activate Privacy Shield",
        icon: <ShieldAlert className="w-3.5 h-3.5" />,
        onClick: () => api.putStreamTools({ privacy_shield: !tools?.privacy_shield }),
      },
    ],
  };

  return (
    <div className="h-screen w-screen flex flex-col bg-[#181a1f] text-[#e2e5eb] overflow-hidden">
      {/* 1. Native Desktop Menu Bar (24px) */}
      <nav className="h-6 px-1.5 bg-[#1f2228] border-b border-[#111317] flex items-center justify-between text-[11px] shrink-0 relative z-40">
        <div className="flex items-center gap-0.5">
          <img src="/assets/app.png" alt="FrameLink" draggable={false} className="w-4 h-4 rounded-[2px] mr-1.5 ml-0.5" />
          {Object.keys(menuDefs).map((name) => (
            <div key={name} className="relative">
              <button
                onClick={(e) => {
                  e.stopPropagation();
                  setOpenMenu(openMenu === name ? null : name);
                }}
                onMouseEnter={() => openMenu && setOpenMenu(name)}
                className={`px-2 py-0.5 rounded-[2px] transition-colors ${
                  openMenu === name ? "bg-[#2b5ea8] text-white" : "text-[#cfd5e0] hover:bg-[#2d323c]"
                }`}
              >
                {name}
              </button>
              {openMenu === name && (
                <div
                  onClick={(e) => e.stopPropagation()}
                  className="absolute left-0 top-full mt-0.5 min-w-[230px] py-1 bg-[#232730] border border-[#3d4452] rounded-[3px] shadow-[0_8px_24px_rgba(0,0,0,0.65)]"
                >
                  {menuDefs[name].map((it, idx) =>
                    it.divider ? (
                      <div key={`mdiv-${idx}`} className="my-1 border-t border-[#343a47]" />
                    ) : (
                      <button
                        key={it.label}
                        onClick={() => {
                          it.onClick?.();
                          setOpenMenu(null);
                        }}
                        className="w-full px-2.5 py-1.5 flex items-center gap-2 text-left text-[#dfe3ea] hover:bg-[#2b5ea8] hover:text-white"
                      >
                        <span className="w-3.5 h-3.5 flex items-center justify-center opacity-85">{it.icon}</span>
                        <span>{it.label}</span>
                      </button>
                    )
                  )}
                </div>
              )}
            </div>
          ))}
        </div>

        <div className="flex items-center gap-2 text-[10px] text-[#8d96a6] pr-1">
          {toast && (
            <span className="px-2 py-0.5 rounded-[2px] bg-[#2563eb]/25 border border-[#3b82f6]/50 text-[#bfdbfe] max-w-xs truncate">
              {toast}
            </span>
          )}
          <span className="font-semibold text-[#cbd2de]">FrameLink</span>
          <span className="font-mono">v{local?.app_version || "1.9.1"}</span>
        </div>
      </nav>

      {/* 2. Compact Native Studio Toolbar (34px) */}
      <header className="h-[34px] px-2 bg-[#252931] border-b border-[#121418] flex items-center justify-between gap-2 shrink-0 text-[11px]">
        <div className="flex items-center gap-1.5 min-w-0">
          {/* Mode Segmented Control */}
          <div className="flex items-center bg-[#181a1f] border border-[#343944] rounded-[3px] p-0.5">
            {(
              [
                ["landscape", "16:9", Monitor],
                ["portrait", "9:16", Smartphone],
                ["dual", "Dual", Layers],
              ] as const
            ).map(([m, lbl, Icon]) => (
              <button
                key={m}
                onClick={() => { setMode(m); setSelectedSourceId(null); }}
                className={`flex items-center gap-1 px-2 py-0.5 rounded-[2px] transition-colors ${
                  mode === m ? "bg-[#2b5ea8] text-white font-semibold" : "text-[#9aa1ae] hover:text-white"
                }`}
              >
                <Icon className="w-3 h-3" />
                {lbl}
              </button>
            ))}
          </div>

          {/* Capture Status + Stream-Safe Refresh */}
          <div className="flex items-center gap-1.5 px-2 py-0.5 rounded-[3px] bg-[#181a1f] border border-[#323742]">
            <span className={`w-2 h-2 rounded-full ${status?.capture.running ? "bg-[#22c55e]" : "bg-[#ef4444]"}`} />
            <span className="font-mono text-[#dfe3ea]">
              {status?.capture.running ? `${status.capture.actual_fps.toFixed(0)}/${status.capture.target_fps} FPS` : "No Signal"}
            </span>
            <button
              onClick={() => api.refreshCapture().then(() => showToast("Capture card refreshed (stream-safe)")).catch((e) => showToast(e.message))}
              className="p-0.5 rounded-[2px] hover:bg-[#323742] text-[#9aa1ae] hover:text-white"
              title="Stream-safe USB capture card refresh"
            >
              <RefreshCw className="w-3 h-3" />
            </button>
          </div>

          {/* Desktop Server IP Switcher */}
          {desktop && (
            <form
              onSubmit={(e) => { e.preventDefault(); applyNewServer(serverInput); }}
              className="flex items-center gap-1 bg-[#181a1f] border border-[#323742] rounded-[3px] px-1.5 py-0.5"
            >
              <span className="text-[10px] text-[#7c8494]">Server:</span>
              <input
                value={serverInput}
                onChange={(e) => setServerInput(e.target.value)}
                placeholder="192.168.1.x:8090"
                className="w-28 bg-transparent text-[11px] font-mono text-[#e2e5eb] outline-none"
              />
              <button type="submit" className="px-1.5 py-0.5 rounded-[2px] bg-[#2b5ea8] hover:bg-[#2563eb] text-white text-[10px] font-medium">
                Connect
              </button>
            </form>
          )}
        </div>

        {/* Right Quick Tool Buttons */}
        <div className="flex items-center gap-1">
          {desktop && local?.updater.available && (
            <button
              onClick={() => setShowUpdater(true)}
              className="flex items-center gap-1 px-2 py-1 rounded-[3px] bg-[#15803d] hover:bg-[#16a34a] border border-[#22c55e] text-white font-semibold"
            >
              <Download className="w-3 h-3" /> Update v{local.updater.available.version}
            </button>
          )}

          {desktop ? (
            <>
              <button
                onClick={() => setShowDiscord((v) => !v)}
                className={`flex items-center gap-1 px-2 py-1 app-btn ${
                  showDiscord || local?.discord_popout_open
                    ? "!bg-[#4f46e5] !border-[#818cf8] !text-white"
                    : ""
                }`}
                title="Toggle Docked Discord Panel (0% load when closed; click Pop Out inside for a separate window)"
              >
                <MessageCircle className="w-3.5 h-3.5 text-[#a5b4fc]" />
                {local?.audio.discord_listen_ws_connected || local?.audio.discord_mic_ws_connected
                  ? "Discord ●"
                  : "Discord"}
              </button>
              <button
                onClick={() => setShowWindowCapture(true)}
                className={`flex items-center gap-1 px-2 py-1 app-btn ${
                  local?.window_capture?.cfg.enabled ? "!bg-[#15803d]/40 !border-[#22c55e] !text-[#86efac]" : ""
                }`}
                title="Capture ONLY a specific Game or Window to your Capture Card (Single-Monitor Privacy Mode)"
              >
                <AppWindow className="w-3.5 h-3.5" />
                {local?.window_capture?.cfg.enabled ? "Game Capture ●" : "Game Capture"}
              </button>
              <button
                onClick={() => setShowAudioRouter(true)}
                className={`flex items-center gap-1 px-2 py-1 app-btn ${
                  local?.audio.mic_active || local?.audio.splitter_active ? "!border-[#22c55e]/70 !text-[#86efac]" : ""
                }`}
                title="Windows Mic & Desktop Audio Y-Splitter"
              >
                <Headphones className="w-3.5 h-3.5" /> Audio Router
              </button>
              <button
                onClick={() => setShowChatHudModal(true)}
                className={`flex items-center gap-1 px-2 py-1 app-btn ${
                  local?.hud.visible ? "!bg-[#2b5ea8] !border-[#4b83d6] !text-white" : ""
                }`}
                title="Customize & Toggle On-Game Chat Overlay"
              >
                <Palette className="w-3.5 h-3.5" /> Chat HUD
              </button>
              <button
                onClick={() => {
                  setShortcutFocus({ tab: "sources" });
                  setShowShortcuts(true);
                }}
                className="p-1 app-btn"
                title="Global Hotkeys (Sources, Scenes & Studio)"
              >
                <Keyboard className="w-3.5 h-3.5" />
              </button>
              <button onClick={() => setShowUbuntuSetup(true)} className="p-1 app-btn" title="Ubuntu SSH Setup Wizard">
                <Server className="w-3.5 h-3.5" />
              </button>
              <button
                onClick={() => { localApi.checkUpdate(); setShowUpdater(true); }}
                className="p-1 app-btn"
                title="Check for Updates"
              >
                <Download className="w-3.5 h-3.5" />
              </button>
            </>
          ) : (
            <a href={serverUrl("/download/FrameLinkSetup.exe")} className="flex items-center gap-1 px-2 py-1 app-btn-primary">
              <Download className="w-3 h-3" /> Windows App
            </a>
          )}

          <button
            onClick={() => setShowChatPane((v) => !v)}
            className={`p-1 app-btn ${showChatPane ? "!bg-[#2b5ea8] !border-[#4b83d6] !text-white" : ""}`}
            title="Toggle Live Chat & Stream Tools Panel"
          >
            <MessageSquare className="w-3.5 h-3.5" />
          </button>

          <button onClick={() => setShowSettings(true)} className="p-1 app-btn" title="Studio Settings">
            <Settings className="w-3.5 h-3.5" />
          </button>
        </div>
      </header>

      {/* 3. Main Broadcast Viewport + Resizable Right Sidebar */}
      <div className="flex-1 min-h-0 flex overflow-hidden">
        {mode === "dual" ? (
          <div className="flex-1 min-w-0 min-h-0 grid grid-cols-2 divide-x divide-[#14161a]">
            <CanvasStage
              scene={landScene}
              orientation="landscape"
              interactive
              captureRunning={Boolean(status?.capture.running)}
              previewEnabled={effectivePreview}
              previewFps={previewFps}
              selectedSourceId={selectedSourceId}
              streamTools={tools}
              videoColor={config?.video_color}
              colorDrawerOpen={showColorModal}
              onToggleColorDrawer={() => setShowColorModal((v) => !v)}
              onSelectSource={setSelectedSourceId}
              onUpdateSource={updateSource}
              onAddSource={addSource}
              onDuplicateSource={duplicateSource}
              onDeleteSource={deleteSource}
              onMoveSourceZ={moveSourceZ}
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
              previewEnabled={effectivePreview}
              previewFps={previewFps}
              selectedSourceId={null}
              streamTools={tools}
              videoColor={config?.video_color}
              onSelectSource={() => {}}
              onUpdateSource={() => {}}
              onAddSource={() => {}}
              onDuplicateSource={() => {}}
              onDeleteSource={() => {}}
              onMoveSourceZ={() => {}}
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
            previewEnabled={effectivePreview}
            previewFps={previewFps}
            selectedSourceId={selectedSourceId}
            streamTools={tools}
            videoColor={config?.video_color}
            colorDrawerOpen={showColorModal}
            onToggleColorDrawer={() => setShowColorModal((v) => !v)}
            onSelectSource={setSelectedSourceId}
            onUpdateSource={updateSource}
            onAddSource={addSource}
            onDuplicateSource={duplicateSource}
            onDeleteSource={deleteSource}
            onMoveSourceZ={moveSourceZ}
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
            desktop={desktop}
            hotkeys={local?.hotkeys}
            onHotkeysUpdated={applyHotkeysState}
            onChange={(p) => updateSource(selectedSource.id, p)}
            onAssetsChanged={reloadAll}
            onToast={showToast}
            onClose={() => setShowInspector(false)}
          />
        )}

        {showColorModal && config && (
          <ColorGradeModal
            color={config.video_color || DEFAULT_VIDEO_COLOR}
            presets={config.video_color_presets || []}
            activePresetId={config.active_color_preset_id || ""}
            isLiveOrRec={stLiveL || stLiveP || recOn}
            onChangeColor={(nextColor, nextPresetId) => {
              const nextActive = nextPresetId !== undefined ? nextPresetId : (config.active_color_preset_id || "");
              setConfig({ ...config, video_color: nextColor, active_color_preset_id: nextActive });
              if (colorSaveTimer.current) window.clearTimeout(colorSaveTimer.current);
              colorSaveTimer.current = window.setTimeout(() => {
                api.putConfig({ video_color: nextColor, active_color_preset_id: nextActive }).catch(() => {});
              }, 55);
            }}
            onChangePresets={(nextPresets, nextActiveId) => {
              const activeId = nextActiveId !== undefined ? nextActiveId : (config.active_color_preset_id || "");
              setConfig({ ...config, video_color_presets: nextPresets, active_color_preset_id: activeId });
              api.putConfig({ video_color_presets: nextPresets, active_color_preset_id: activeId }).catch(() => {});
            }}
            onToast={showToast}
            onClose={() => setShowColorModal(false)}
          />
        )}

        {/* Resizable Horizontal Splitter + Docked Remote Discord Panel (Unmounts when closed -> 0% RAM!) */}
        {showDiscord && (
          <>
            <div
              onMouseDown={startDiscordWidthDrag}
              className={`splitter-h ${draggingSplit === "discord-h" ? "dragging" : ""}`}
              title="Drag to resize Discord panel"
            />
            <DiscordPanel
              width={discordWidth}
              desktop={desktop}
              localAudio={local?.audio}
              configAudio={config?.audio}
              statusAudio={status?.audio}
              onUpdateServerAudio={updateAudio}
              onToast={showToast}
              onClose={() => setShowDiscord(false)}
            />
          </>
        )}

        {/* Resizable Horizontal Splitter for Chat Sidebar */}
        {showChatPane && (
          <>
            <div
              onMouseDown={startChatWidthDrag}
              className={`splitter-h ${draggingSplit === "chat-h" ? "dragging" : ""}`}
              title="Drag to resize Live Chat sidebar"
            />
            <aside style={{ width: chatWidth }} className="shrink-0 dock-panel text-[11px]">
              <div className="dock-header">
                <span className="flex items-center gap-1.5">
                  <MessageSquare className="w-3 h-3 text-[#60a5fa]" /> Live Chat
                </span>
                <span className={`text-[10px] font-mono ${chat?.connected ? "text-[#4ade80]" : "text-[#7a8291]"}`}>
                  {chat?.connected
                    ? `LIVE${chat.viewer_count ? ` · ${chat.viewer_count}` : ""}`
                    : chat?.connecting
                    ? "CONNECTING"
                    : "OFFLINE"}
                </span>
              </div>

              <div className="p-2 border-b border-[#14161a] space-y-1.5 bg-[#1e2127]">
                <div className="flex gap-1">
                  {(["youtube", "twitch"] as const).map((p) => (
                    <button
                      key={p}
                      onClick={() => setChatPlatform(p)}
                      className={`flex-1 py-0.5 text-[10px] uppercase app-btn ${
                        chatPlatform === p ? "!bg-[#2b5ea8] !border-[#4b83d6] !text-white font-semibold" : ""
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
                    className="flex-1 min-w-0 studio-input px-2 py-1 text-[11px]"
                  />
                  <button
                    onClick={() => api.connectChat(chatPlatform, chatTarget).then(() => showToast("Connecting chat...")).catch((e) => showToast(e.message))}
                    className="px-2 py-1 app-btn-primary font-semibold"
                  >
                    Go
                  </button>
                  <button onClick={() => api.testChat()} className="px-2 py-1 app-btn" title="Send Test Chat Message">
                    Test
                  </button>
                </div>

                {desktop && local && (
                  <div className="pt-1 border-t border-[#2c313b] flex gap-1">
                    <button
                      onClick={() => localApi.setHud({ visible: !local.hud.visible })}
                      className={`flex-1 py-1 font-semibold flex items-center justify-center gap-1 ${
                        local.hud.visible ? "app-btn-primary" : "app-btn"
                      }`}
                    >
                      <Eye className="w-3 h-3" />
                      {local.hud.visible ? "HUD: ON" : "Game HUD"}
                    </button>
                    {local.hud.visible && (
                      <button
                        onClick={() => localApi.setHud({ locked: !local.hud.locked })}
                        className={`px-2 py-1 app-btn flex items-center gap-1 ${
                          local.hud.locked ? "!border-amber-500/70 !text-amber-300" : ""
                        }`}
                        title="Toggle Click-Through Lock (Ctrl+Shift+L)"
                      >
                        {local.hud.locked ? <Lock className="w-3 h-3" /> : <LockOpen className="w-3 h-3" />}
                        {local.hud.locked ? "Locked" : "Move"}
                      </button>
                    )}
                    <button
                      onClick={() => setShowChatHudModal(true)}
                      className="px-2 py-1 app-btn flex items-center gap-1"
                      title="Customize Background, Transparency, Text Colors & Font"
                    >
                      <Palette className="w-3 h-3 text-[#60a5fa]" /> Style
                    </button>
                  </div>
                )}

                {chat?.error && <div className="text-[10px] text-[#f87171] truncate">{chat.error}</div>}
              </div>

              <div className="flex-1 overflow-y-auto p-2 space-y-1 bg-[#16181d]">
                {!chat?.messages?.length ? (
                  <div className="text-center text-[#6e7787] text-[11px] py-6">
                    Connect YouTube Live or Twitch chat above, or click <b>Test</b>.
                  </div>
                ) : (
                  chat.messages.map((m) => (
                    <div
                      key={m.seq}
                      className={`px-2 py-1 rounded-[2px] ${
                        m.superchat ? "bg-[#78350f]/50 border border-amber-500/50" : "bg-[#1f2229]"
                      }`}
                    >
                      {m.superchat && <span className="text-amber-300 font-bold mr-1">[{m.superchat}]</span>}
                      {m.badge && !m.superchat && <span className="text-emerald-400 font-semibold mr-1">[{m.badge}]</span>}
                      <span className="font-semibold mr-1" style={{ color: m.color || "#60a5fa" }}>{m.author}:</span>
                      <span className="text-[#e2e5eb] break-words">{m.message}</span>
                    </div>
                  ))
                )}
              </div>

              <div className="p-2 border-t border-[#14161a] space-y-1.5 bg-[#1e2127]">
                <div className="flex gap-1">
                  <input
                    value={bannerText}
                    onChange={(e) => setBannerText(e.target.value)}
                    placeholder="Lower-third stream ticker..."
                    className="flex-1 min-w-0 studio-input px-2 py-1 text-[11px]"
                  />
                  <button
                    onClick={() => api.putStreamTools({ banner_active: !tools?.banner_active, banner_text: bannerText })}
                    className={`px-2 py-1 flex items-center gap-1 ${tools?.banner_active ? "app-btn-primary" : "app-btn"}`}
                  >
                    <Flag className="w-3 h-3" /> {tools?.banner_active ? "ON" : "Show"}
                  </button>
                </div>
                <div className="flex gap-1">
                  <input
                    value={markerLabel}
                    onChange={(e) => setMarkerLabel(e.target.value)}
                    placeholder="Highlight marker note..."
                    className="flex-1 min-w-0 studio-input px-2 py-1 text-[11px]"
                  />
                  <button
                    onClick={() => api.addMarker(markerLabel).then(() => { setMarkerLabel(""); showToast("Highlight marker saved"); })}
                    className="px-2 py-1 app-btn flex items-center gap-1"
                  >
                    <Bookmark className="w-3 h-3 text-[#60a5fa]" /> Mark
                  </button>
                </div>
              </div>
            </aside>
          </>
        )}
      </div>

      {/* 4. Smooth Vertical Splitter (Drag up/down to resize entire bottom dock!) */}
      <div
        onMouseDown={startVerticalDockDrag}
        className={`splitter-v ${draggingSplit === "dock-v" ? "dragging" : ""}`}
        title="Drag up or down to resize dock height"
      />

      {/* 5. Bottom Multi-Pane Resizable Dock (Scenes | Sources | Audio Mixer | Live Tools | Controls) */}
      <section
        ref={dockRef}
        style={{ height: dockHeight }}
        className="shrink-0 bg-[#181a1f] flex overflow-hidden text-[11px]"
      >
        {/* Pane 1: Scenes */}
        <div style={{ width: `${dockCols[0]}%` }} className="dock-panel">
          <div className="dock-header">
            <span>Scenes</span>
            <div className="flex items-center gap-0.5">
              <button onClick={addScene} className="p-0.5 rounded-[2px] hover:bg-[#3a404d] text-[#93c5fd]" title="Add Scene">
                <Plus className="w-3.5 h-3.5" />
              </button>
              <button onClick={() => duplicateScene()} className="p-0.5 rounded-[2px] hover:bg-[#3a404d] text-[#aeb6c4]" title="Duplicate Scene">
                <Copy className="w-3 h-3" />
              </button>
              <button onClick={() => deleteScene()} className="p-0.5 rounded-[2px] hover:bg-[#3a404d] text-[#f87171]" title="Delete Scene">
                <Trash2 className="w-3 h-3" />
              </button>
            </div>
          </div>
          <div className="flex-1 overflow-y-auto p-1 space-y-0.5 bg-[#16181d]">
            {scenesList.map((sc) => {
              const scKey = local?.hotkeys.scenes?.[sc.id]?.combo || "";
              return (
                <button
                  key={sc.id}
                  onClick={() => {
                    const key = editOrient === "portrait" ? "active_portrait_scene_id" : "active_landscape_scene_id";
                    api.putConfig({ [key]: sc.id }).then(setConfig);
                    setSelectedSourceId(null);
                  }}
                  onContextMenu={(e) => openSceneContextMenu(e, sc)}
                  className={`w-full flex items-center justify-between gap-1 text-left px-2 py-1 rounded-[2px] ${
                    sc.id === activeScene.id
                      ? "bg-[#2b5ea8] text-white font-semibold"
                      : "text-[#cfd5e0] hover:bg-[#252932]"
                  }`}
                >
                  <span className="truncate">{sc.name}</span>
                  {desktop && scKey && (
                    <span className="px-1 py-0.25 rounded bg-black/30 font-mono text-[9px] text-sky-200 shrink-0">
                      {scKey}
                    </span>
                  )}
                </button>
              );
            })}
          </div>
        </div>

        <div onMouseDown={(e) => startDockColDrag(0, e)} className={`splitter-h ${draggingSplit === "col-0" ? "dragging" : ""}`} title="Drag to resize panel" />

        {/* Pane 2: Sources */}
        <div style={{ width: `${dockCols[1]}%` }} className="dock-panel">
          <div className="dock-header">
            <span>Sources</span>
            <div className="flex items-center gap-0.5">
              {desktop && (
                <button
                  onClick={() => setShowWindowCapture(true)}
                  className={`px-1.5 py-0.25 rounded-[2px] border text-[10px] ${
                    local?.window_capture?.cfg.enabled
                      ? "bg-[#15803d]/50 border-[#22c55e] text-[#86efac]"
                      : "bg-[#1b1e24] hover:bg-[#383e4b] border-[#3a404d] text-[#93c5fd]"
                  }`}
                  title="Select a specific Game or Window to send to your Capture Card"
                >
                  +Game
                </button>
              )}
              {(["image", "text", "browser", "video"] as const).map((t) => (
                <button
                  key={t}
                  onClick={() => addSource(t)}
                  className="px-1.5 py-0.25 rounded-[2px] bg-[#1b1e24] hover:bg-[#383e4b] border border-[#3a404d] text-[10px] text-[#cfd5e0] capitalize"
                >
                  +{t}
                </button>
              ))}
            </div>
          </div>
          <div className="flex-1 overflow-y-auto p-1 space-y-0.5 bg-[#16181d]">
            {[...activeScene.sources]
              .sort((a, b) => b.z_index - a.z_index)
              .map((src) => {
                const toggleKey = local?.hotkeys.sources?.[src.id]?.combo || "";
                const showKey = local?.hotkeys.sources_show?.[src.id]?.combo || "";
                const hideKey = local?.hotkeys.sources_hide?.[src.id]?.combo || "";
                const anyBind = toggleKey || showKey || hideKey;
                const isBindingThis = quickBind?.kind === "source" && quickBind.id === src.id;
                return (
                  <div
                    key={src.id}
                    onClick={() => setSelectedSourceId(src.id)}
                    onDoubleClick={() => { setSelectedSourceId(src.id); setShowInspector(true); }}
                    onContextMenu={(e) => openSourceListContextMenu(e, src)}
                    className={`flex items-center justify-between gap-1 px-2 py-1 rounded-[2px] cursor-pointer ${
                      selectedSourceId === src.id ? "bg-[#2b5ea8] text-white" : "hover:bg-[#252932] text-[#d6dce6]"
                    }`}
                  >
                    <span className={`truncate ${src.enabled ? "" : "opacity-45 line-through"}`}>{src.name}</span>
                    <div className="flex items-center gap-0.5 shrink-0">
                      {desktop && (
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            setQuickBind(isBindingThis ? null : { kind: "source", id: src.id, name: src.name });
                          }}
                          className={`px-1 py-0.5 rounded-[2px] font-mono text-[9px] flex items-center gap-0.5 transition ${
                            isBindingThis
                              ? "bg-sky-400 text-[#0c1220] font-bold animate-pulse"
                              : anyBind
                              ? "bg-black/35 border border-sky-400/50 text-sky-200 hover:bg-black/50"
                              : "hover:bg-black/25 text-[#8d96a6] hover:text-sky-300"
                          }`}
                          title={
                            isBindingThis
                              ? "Press any key to bind Toggle Hide/Show (Esc to cancel)"
                              : anyBind
                              ? `Toggle keybind: ${toggleKey || "(Show/Hide set)"} — Click to rebind or right-click for Show/Hide options`
                              : "Click to set Toggle Hide / Show keybind"
                          }
                        >
                          {isBindingThis ? (
                            "Press key..."
                          ) : toggleKey ? (
                            toggleKey
                          ) : anyBind ? (
                            <Keyboard className="w-3 h-3 text-sky-300" />
                          ) : (
                            <Keyboard className="w-3 h-3 opacity-65" />
                          )}
                        </button>
                      )}
                      <button
                        onClick={(e) => { e.stopPropagation(); updateSource(src.id, { enabled: !src.enabled }); }}
                        className="p-0.5 rounded-[2px] hover:bg-black/25"
                        title={src.enabled ? "Hide" : "Show"}
                      >
                        {src.enabled ? <Eye className="w-3 h-3" /> : <EyeOff className="w-3 h-3 opacity-60" />}
                      </button>
                      <button
                        onClick={(e) => { e.stopPropagation(); updateSource(src.id, { locked: !src.locked }); }}
                        className="p-0.5 rounded-[2px] hover:bg-black/25"
                        title={src.locked ? "Unlock" : "Lock"}
                      >
                        {src.locked ? <Lock className="w-3 h-3 text-amber-300" /> : <Unlock className="w-3 h-3 opacity-70" />}
                      </button>
                      <button
                        onClick={(e) => { e.stopPropagation(); moveSourceZ(src.id, 1); }}
                        className="p-0.5 rounded-[2px] hover:bg-black/25"
                        title="Move Up"
                      >
                        <ArrowUp className="w-3 h-3" />
                      </button>
                      <button
                        onClick={(e) => { e.stopPropagation(); moveSourceZ(src.id, -1); }}
                        className="p-0.5 rounded-[2px] hover:bg-black/25"
                        title="Move Down"
                      >
                        <ArrowDown className="w-3 h-3" />
                      </button>
                      <button
                        onClick={(e) => { e.stopPropagation(); deleteSource(src.id); }}
                        className="p-0.5 rounded-[2px] hover:bg-[#991b1b]"
                        title="Remove"
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </div>
                  </div>
                );
              })}
          </div>
        </div>

        <div onMouseDown={(e) => startDockColDrag(1, e)} className={`splitter-h ${draggingSplit === "col-1" ? "dragging" : ""}`} title="Drag to resize panel" />

        {/* Pane 3: Audio Mixer */}
        <div style={{ width: `${dockCols[2]}%` }} className="dock-panel">
          <div className="dock-header">
            <span>Audio Mixer</span>
            <span className="text-[10px] font-mono text-[#8d96a6]">Sync {status?.audio.av_sync_diff_ms.toFixed(0) ?? 0}ms</span>
          </div>
          <div className="flex-1 overflow-y-auto p-1.5 space-y-1.5 bg-[#1a1d23]">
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
                label:
                  desktop && local?.audio.cfg.route_mic_to_hdmi && !local?.audio.cfg.send_mic_to_ubuntu
                    ? `Windows Mic → Capture${local.audio.mic_hdmi_active ? " ●" : ""}`
                    : desktop && local?.audio.cfg.send_mic_to_ubuntu && !local?.audio.cfg.route_mic_to_hdmi
                    ? `Windows Mic → LAN${local.audio.mic_ws_connected ? " ●" : ""}`
                    : `Windows Mic${local?.audio.mic_active || status?.audio.mic_connected ? " ●" : ""}`,
                muted: desktop && local ? Boolean(local.audio.cfg.mic_muted) : Boolean(config?.audio.mic_muted),
                vol: desktop && local ? local.audio.cfg.mic_gain : config?.audio.mic_volume ?? 1,
                maxVol: desktop ? 10 : 2,
                dbL: desktop && local ? local.audio.mic_rms_db : status?.audio.mic_rms_l_db ?? -90,
                dbR: desktop && local ? local.audio.mic_rms_db : status?.audio.mic_rms_r_db ?? -90,
                onMute: () => {
                  if (desktop && local) {
                    localApi.setAudio({ mic_muted: !local.audio.cfg.mic_muted }).catch(() => {});
                  } else {
                    updateAudio({ mic_muted: !config?.audio.mic_muted });
                  }
                },
                onVol: (v: number) => {
                  if (desktop && local) {
                    localApi.setAudio({ mic_gain: v }).catch(() => {});
                  } else {
                    updateAudio({ mic_volume: v });
                  }
                },
              },
              {
                label: `Discord Voice (Rec/Stream)${status?.audio.discord_connected ? " ●" : ""}`,
                muted: Boolean(config?.audio.discord_muted) || config?.audio.discord_enabled === false,
                vol: config?.audio.discord_volume ?? 1,
                dbL: status?.audio.discord_rms_l_db ?? -90,
                dbR: status?.audio.discord_rms_r_db ?? -90,
                onMute: () =>
                  updateAudio(
                    config?.audio.discord_enabled === false
                      ? { discord_enabled: true, discord_muted: false }
                      : { discord_muted: !config?.audio.discord_muted }
                  ),
                onVol: (v: number) => updateAudio({ discord_enabled: true, discord_volume: v }),
              },
              {
                label: `Desktop Bridge${status?.audio.desktop_connected ? " ●" : ""}`,
                muted: Boolean(config?.audio.desktop_muted),
                vol: config?.audio.desktop_volume ?? 1,
                dbL: status?.audio.desktop_rms_l_db ?? -90,
                dbR: status?.audio.desktop_rms_r_db ?? -90,
                onMute: () => updateAudio({ desktop_muted: !config?.audio.desktop_muted }),
                onVol: (v: number) => updateAudio({ desktop_volume: v }),
              },
            ].map((ch) => (
              <div key={ch.label} className="px-2 py-1.5 rounded-[2px] bg-[#21242b] border border-[#2d323d] space-y-1">
                <div className="flex items-center justify-between text-[11px]">
                  <span className="font-medium text-[#dfe3ea] flex items-center gap-1 truncate">
                    {ch.label.includes("Mic") ? <Mic className="w-3 h-3 text-[#60a5fa] shrink-0" /> : <Volume2 className="w-3 h-3 text-[#60a5fa] shrink-0" />}
                    <span className="truncate">{ch.label}</span>
                  </span>
                  <div className="flex items-center gap-1.5 shrink-0">
                    <span className="font-mono text-[10px] text-[#9aa1ae]">{Math.round(ch.vol * 100)}%</span>
                    <button
                      onClick={ch.onMute}
                      className={`p-0.5 rounded-[2px] ${ch.muted ? "bg-[#991b1b] text-white" : "text-[#9aa1ae] hover:text-white"}`}
                    >
                      {ch.muted ? <VolumeX className="w-3 h-3" /> : <Volume2 className="w-3 h-3" />}
                    </button>
                  </div>
                </div>
                <input type="range" min={0} max={(ch as { maxVol?: number }).maxVol ?? 2} step={0.05} value={ch.vol} onChange={(e) => ch.onVol(Number(e.target.value))} className="w-full" />
                <div className="space-y-0.5">
                  {[ch.dbL, ch.dbR].map((db, idx) => (
                    <div key={idx} className="h-1 bg-[#111317] overflow-hidden">
                      <div
                        className="h-full bg-gradient-to-r from-[#16a34a] via-[#eab308] to-[#dc2626] transition-all duration-75"
                        style={{ width: `${ch.muted ? 0 : dbToPct(db)}%` }}
                      />
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </div>
        </div>

        <div onMouseDown={(e) => startDockColDrag(2, e)} className={`splitter-h ${draggingSplit === "col-2" ? "dragging" : ""}`} title="Drag to resize panel" />

        {/* Pane 4: Live Stream Tools */}
        <div style={{ width: `${dockCols[3]}%` }} className="dock-panel">
          <div className="dock-header">
            <span>Stream Tools</span>
          </div>
          <div className="flex-1 overflow-y-auto p-1.5 space-y-1.5 bg-[#1a1d23]">
            <button
              onClick={() => api.putStreamTools({ brb_active: !tools?.brb_active })}
              className={`w-full py-1.5 font-medium flex items-center justify-center gap-1.5 ${
                tools?.brb_active ? "bg-[#b45309] border border-[#f59e0b] text-white rounded-[3px]" : "app-btn"
              }`}
            >
              <Pause className="w-3.5 h-3.5" /> {tools?.brb_active ? "BRB ACTIVE" : "BRB Screen"}
            </button>
            <button
              onClick={() => api.putStreamTools({ privacy_shield: !tools?.privacy_shield })}
              className={`w-full py-1.5 font-medium flex items-center justify-center gap-1.5 ${
                tools?.privacy_shield ? "app-btn-danger" : "app-btn"
              }`}
            >
              <ShieldAlert className="w-3.5 h-3.5" /> {tools?.privacy_shield ? "SCREEN HIDDEN" : "Privacy Shield"}
            </button>
            <div className="p-1.5 rounded-[2px] bg-[#21242b] border border-[#2d323d] space-y-1">
              <div className="flex items-center justify-between text-[10px] text-[#9aa1ae]">
                <span className="flex items-center gap-1"><Clock className="w-3 h-3" /> Countdown</span>
                {tools?.countdown_active && (
                  <button onClick={() => api.putStreamTools({ countdown_active: false })} className="text-[#f87171] hover:underline">
                    Stop
                  </button>
                )}
              </div>
              <div className="grid grid-cols-3 gap-1">
                {[1, 3, 5].map((m) => (
                  <button
                    key={m}
                    onClick={() => api.putStreamTools({ countdown_seconds: m * 60, countdown_label: "STARTING SOON" })}
                    className="py-0.5 app-btn text-[10px]"
                  >
                    {m}m
                  </button>
                ))}
              </div>
            </div>
            <label className="flex items-center gap-1.5 px-1 text-[11px] text-[#cbd2de] cursor-pointer">
              <input
                type="checkbox"
                checked={Boolean(tools?.chat_on_stream)}
                onChange={(e) => api.putStreamTools({ chat_on_stream: e.target.checked })}
                className="accent-[#3b82f6]"
              />
              <span className="truncate">Burn Chat on Stream</span>
            </label>
          </div>
        </div>

        <div onMouseDown={(e) => startDockColDrag(3, e)} className={`splitter-h ${draggingSplit === "col-3" ? "dragging" : ""}`} title="Drag to resize panel" />

        {/* Pane 5: Controls */}
        <div style={{ width: `${dockCols[4]}%` }} className="dock-panel">
          <div className="dock-header">
            <span>Controls</span>
          </div>
          <div className="flex-1 overflow-y-auto p-1.5 space-y-1.5 bg-[#1a1d23]">
            <button
              onClick={() =>
                (stLiveL ? api.stopStream("landscape") : api.startStream("landscape", landScene.id))
                  .then(() => showToast(stLiveL ? "16:9 Stream Stopped" : "16:9 Stream LIVE"))
                  .catch((e) => showToast(e.message))
              }
              className={`w-full py-1.5 font-semibold flex items-center justify-center gap-1.5 ${
                stLiveL ? "app-btn-danger" : "app-btn-primary"
              }`}
            >
              {stLiveL ? <Square className="w-3.5 h-3.5" /> : <Radio className="w-3.5 h-3.5" />}
              {stLiveL ? "Stop Streaming" : "Start Streaming"}
            </button>

            {recOn ? (
              <div className="grid grid-cols-5 gap-1">
                <button
                  onClick={() => api.stopRecording().then(() => { reloadAll(); showToast("Recording saved"); })}
                  className="col-span-3 py-1.5 app-btn-danger font-semibold flex items-center justify-center gap-1"
                >
                  <Square className="w-3 h-3" /> Stop Rec
                </button>
                <button
                  onClick={() => (recPaused ? api.resumeRecording() : api.pauseRecording())}
                  className="col-span-2 py-1.5 app-btn flex items-center justify-center gap-1"
                >
                  {recPaused ? <Play className="w-3 h-3" /> : <Pause className="w-3 h-3" />}
                  {recPaused ? "Res" : "Pause"}
                </button>
              </div>
            ) : (
              <button
                onClick={() => api.startRecording({ orientation: editOrient, scene_id: activeScene.id }).then(() => showToast("Recording started")).catch((e) => showToast(e.message))}
                className="w-full py-1.5 app-btn font-medium flex items-center justify-center gap-1.5"
              >
                <Circle className="w-3 h-3 text-[#ef4444] fill-[#ef4444]" /> Start Recording
              </button>
            )}

            <button
              onClick={() =>
                (stLiveP ? api.stopStream("portrait") : api.startStream("portrait", portScene.id))
                  .then(() => showToast(stLiveP ? "9:16 Stream Stopped" : "9:16 Vertical LIVE"))
                  .catch((e) => showToast(e.message))
              }
              className={`w-full py-1.5 flex items-center justify-center gap-1.5 ${stLiveP ? "app-btn-danger" : "app-btn"}`}
            >
              <Smartphone className="w-3.5 h-3.5" /> {stLiveP ? "Stop Vertical" : "Vertical Stream"}
            </button>

            <button
              onClick={() => { reloadAll(); setShowRecordings(true); }}
              className="w-full py-1.5 app-btn flex items-center justify-center gap-1.5"
            >
              <Film className="w-3.5 h-3.5 text-[#60a5fa]" /> Recordings
            </button>

            <button onClick={() => setShowSettings(true)} className="w-full py-1.5 app-btn flex items-center justify-center gap-1.5">
              <Settings className="w-3.5 h-3.5" /> Settings
            </button>
          </div>
        </div>
      </section>

      {/* 6. Native OBS-Style Bottom Status Bar (22px) */}
      <footer className="h-[22px] px-2.5 bg-[#1b1e24] border-t border-[#111317] flex items-center justify-between text-[10px] font-mono text-[#9aa1ae] shrink-0">
        <div className="flex items-center gap-3">
          <span className={wsOk ? "text-[#4ade80]" : "text-[#f87171]"}>
            {wsOk ? "● Connected" : "○ Disconnected"}
          </span>
          <span>
            LIVE:{" "}
            <strong className={stLiveL || stLiveP ? "text-[#f87171]" : "text-[#cfd5e0]"}>
              {fmtDuration(Math.max(status?.streaming.landscape.duration_sec || 0, status?.streaming.portrait.duration_sec || 0))}
            </strong>
          </span>
          <span>
            REC:{" "}
            <strong className={recOn ? "text-[#f87171]" : "text-[#cfd5e0]"}>
              {fmtDuration(status?.recording.duration_sec || 0)}
            </strong>
          </span>
          <span>
            Drops: {(status?.streaming.landscape.dropped_frames || 0) + (status?.streaming.portrait.dropped_frames || 0)}
          </span>
          <span>
            Bitrate: {Math.round(Math.max(status?.streaming.landscape.bitrate_kbps || 0, status?.streaming.portrait.bitrate_kbps || 0))} kb/s
          </span>
        </div>

        <div className="flex items-center gap-3">
          <span>CPU: {status?.system.cpu_percent.toFixed(1) ?? "0.0"}%</span>
          <span>RAM: {Math.round(status?.system.ram_used_mb ?? 0)} MB</span>
          {storage && (
            <span className={storage.warning_level === "ok" ? "" : "text-amber-400"}>
              <HardDrive className="w-2.5 h-2.5 inline mr-1" />
              {storage.free_gb.toFixed(1)} GB free
            </span>
          )}
          <span className="text-[#cfd5e0]">
            {status?.capture.actual_fps.toFixed(1) ?? "0.0"} / {status?.capture.target_fps ?? 60} FPS
          </span>
        </div>
      </footer>

      {ctxMenu && <ContextMenu x={ctxMenu.x} y={ctxMenu.y} items={ctxMenu.items} onClose={() => setCtxMenu(null)} />}

      {showRecordings && (
        <RecordingsModal
          desktop={desktop}
          recordings={recordings}
          compression={status?.compression}
          media={local?.media}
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
          desktop={desktop}
          hotkeys={local?.hotkeys}
          onHotkeysUpdated={applyHotkeysState}
          onConfigUpdated={setConfig}
          onToast={showToast}
          onClose={() => setShowSettings(false)}
        />
      )}

      {desktop && showAudioRouter && local && (
        <AudioRouterModal audio={local.audio} onToast={showToast} onClose={() => setShowAudioRouter(false)} />
      )}

      {desktop && showWindowCapture && local?.window_capture && (
        <WindowCaptureModal
          wincap={local.window_capture}
          onToast={showToast}
          onClose={() => setShowWindowCapture(false)}
        />
      )}

      {desktop && showChatHudModal && local && (
        <ChatHudModal hud={local.hud} onToast={showToast} onClose={() => setShowChatHudModal(false)} />
      )}

      {desktop && showShortcuts && local && (
        <ShortcutsModal
          hotkeys={local.hotkeys}
          scenes={config?.scenes || []}
          portraitScenes={config?.portrait_scenes || []}
          initialTab={shortcutFocus?.tab || "sources"}
          focusSourceId={shortcutFocus?.sourceId || null}
          focusSceneId={shortcutFocus?.sceneId || null}
          onHotkeysUpdated={applyHotkeysState}
          onToast={showToast}
          onClose={() => {
            setShowShortcuts(false);
            setShortcutFocus(null);
          }}
        />
      )}

      {desktop && showUbuntuSetup && local && (
        <UbuntuSetupWizard
          setup={local.ubuntu_setup}
          onComplete={(addr) => {
            applyNewServer(addr);
            setShowUbuntuSetup(false);
          }}
          onClose={() => setShowUbuntuSetup(false)}
        />
      )}

      {showUpdater && (
        <UpdaterModal
          desktop={desktop}
          serverConnected={wsOk || Boolean(config)}
          updater={local?.updater || null}
          onClose={() => setShowUpdater(false)}
        />
      )}
    </div>
  );
}

export function App() {
  const mode = new URLSearchParams(window.location.search).get("mode");
  if (mode === "hud") return <GameChatHud />;
  if (mode === "setup") return <SetupInstallerView />;
  return <StudioApp />;
}

export default App;
