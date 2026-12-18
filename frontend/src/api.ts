import type { AssetItem, DevicesInfo, RecordingItem, StudioConfig, StudioStatus } from "./types";

let remoteBase = "";

export function isDesktopApp(): boolean {
  const w = window as unknown as { __FRAMELINK_DESKTOP__?: boolean };
  return Boolean(w.__FRAMELINK_DESKTOP__) || new URLSearchParams(window.location.search).has("desktop");
}

export function setServerBase(addr: string): void {
  const t = addr.trim().replace(/\/+$/, "");
  if (!t) {
    remoteBase = "";
    return;
  }
  remoteBase = t.startsWith("http://") || t.startsWith("https://") ? t : `http://${t}`;
}

export function getServerBase(): string {
  return remoteBase;
}

export function serverUrl(path: string): string {
  return `${remoteBase}${path}`;
}

export function wsTelemetryUrl(): string {
  if (remoteBase) {
    const ws = remoteBase.replace(/^http:\/\//, "ws://").replace(/^https:\/\//, "wss://");
    return `${ws}/ws/telemetry`;
  }
  const proto = window.location.protocol === "https:" ? "wss" : "ws";
  return `${proto}://${window.location.host}/ws/telemetry`;
}

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, init);
  if (!resp.ok) {
    let msg = `HTTP ${resp.status}`;
    try {
      const data = await resp.json();
      msg = data.detail || data.error || JSON.stringify(data);
    } catch {
      msg = (await resp.text()) || msg;
    }
    throw new Error(msg);
  }
  return resp.json() as Promise<T>;
}

const jsonHeaders = { "Content-Type": "application/json" };

export const api = {
  getConfig: () => req<StudioConfig>(serverUrl("/api/config")),
  putConfig: (patch: Record<string, unknown>) =>
    req<StudioConfig>(serverUrl("/api/config"), { method: "PUT", headers: jsonHeaders, body: JSON.stringify(patch) }),
  getStatus: () => req<StudioStatus>(serverUrl("/api/status")),
  getDevices: () => req<DevicesInfo>(serverUrl("/api/devices")),
  getRecordings: () => req<RecordingItem[]>(serverUrl("/api/recordings")),
  getAssets: () => req<AssetItem[]>(serverUrl("/api/assets")),

  refreshCapture: () => req<{ status: string; config: StudioConfig }>(serverUrl("/api/capture/refresh"), { method: "POST" }),
  startCapture: () => req(serverUrl("/api/capture/start"), { method: "POST" }),
  stopCapture: () => req(serverUrl("/api/capture/stop"), { method: "POST" }),

  startRecording: (params?: { mode?: string; scene_id?: string; orientation?: string }) => {
    const q = new URLSearchParams();
    if (params?.mode) q.set("mode", params.mode);
    if (params?.scene_id) q.set("scene_id", params.scene_id);
    if (params?.orientation) q.set("orientation", params.orientation);
    return req(serverUrl(`/api/recording/start?${q.toString()}`), { method: "POST" });
  },
  pauseRecording: () => req(serverUrl("/api/recording/pause"), { method: "POST" }),
  resumeRecording: () => req(serverUrl("/api/recording/resume"), { method: "POST" }),
  stopRecording: () => req(serverUrl("/api/recording/stop"), { method: "POST" }),
  deleteRecording: (fn: string) => req(serverUrl(`/api/recordings/${encodeURIComponent(fn)}`), { method: "DELETE" }),
  probeRecording: (fn: string) => req<Record<string, unknown>>(serverUrl(`/api/recordings/${encodeURIComponent(fn)}/probe`)),
  compressRecording: (fn: string, body: { crf: number; preset: string; container: string }) =>
    req(serverUrl(`/api/recordings/${encodeURIComponent(fn)}/compress`), {
      method: "POST",
      headers: jsonHeaders,
      body: JSON.stringify(body),
    }),
  cancelCompression: () => req(serverUrl("/api/recordings/compress/cancel"), { method: "POST" }),

  startStream: (target: "landscape" | "portrait", sceneId?: string) => {
    const q = sceneId ? `?scene_id=${encodeURIComponent(sceneId)}` : "";
    return req(serverUrl(`/api/stream/${target}/start${q}`), { method: "POST" });
  },
  stopStream: (target: "landscape" | "portrait") => req(serverUrl(`/api/stream/${target}/stop`), { method: "POST" }),

  putStreamTools: (patch: Record<string, unknown>) =>
    req(serverUrl("/api/stream-tools"), { method: "PUT", headers: jsonHeaders, body: JSON.stringify(patch) }),
  addMarker: (label: string) =>
    req(serverUrl("/api/stream-tools/marker"), { method: "POST", headers: jsonHeaders, body: JSON.stringify({ label }) }),
  clearMarkers: () => req(serverUrl("/api/stream-tools/markers"), { method: "DELETE" }),

  connectChat: (platform: string, target: string) =>
    req(serverUrl("/api/chat/connect"), { method: "POST", headers: jsonHeaders, body: JSON.stringify({ platform, target }) }),
  disconnectChat: () => req(serverUrl("/api/chat/disconnect"), { method: "POST" }),
  clearChat: () => req(serverUrl("/api/chat/clear"), { method: "POST" }),
  testChat: () =>
    req(serverUrl("/api/chat/test"), {
      method: "POST",
      headers: jsonHeaders,
      body: JSON.stringify({ author: "ViewerGG", message: "FrameLink stream looks ultra crisp!", badge: "MOD", color: "#38bdf8" }),
    }),

  uploadAsset: async (file: File): Promise<AssetItem> => {
    const fd = new FormData();
    fd.append("file", file);
    return req<AssetItem>(serverUrl("/api/assets/upload"), { method: "POST", body: fd });
  },
  renderBrowser: (sourceId: string, payload: Record<string, unknown>) =>
    req<{ rendered: string; url: string }>(serverUrl(`/api/browser-overlay/${encodeURIComponent(sourceId)}/render`), {
      method: "POST",
      headers: jsonHeaders,
      body: JSON.stringify(payload),
    }),

  getServerUpdateStatus: () => req<ServerUpdateState>(serverUrl("/api/system/update/status")),
  checkServerUpdate: () => req<ServerUpdateState>(serverUrl("/api/system/update/check"), { method: "POST" }),
  applyServerUpdate: (force = false) =>
    req<ServerUpdateState>(serverUrl(`/api/system/update/apply?force=${force ? "true" : "false"}`), { method: "POST" }),

  discordStatus: (port = 8095) =>
    req<{ running: boolean; port: number }>(serverUrl(`/api/discord/status?port=${port}`)),
  discordRestart: () => req<{ ok: boolean }>(serverUrl("/api/discord/restart"), { method: "POST" }),
};

export interface ServerUpdateState {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  up_to_date: boolean;
  checking: boolean;
  updating: boolean;
  restarting: boolean;
  status_msg: string;
  release_notes: string;
  error: string | null;
  logs: string[];
}

// Local Rust Desktop Runtime IPC (available when running inside FrameLink.exe / FrameLinkSetup.exe)
export interface LocalAudioState {
  input_devices: string[];
  output_devices: string[];
  cfg: {
    mic_enabled: boolean;
    mic_device: string;
    mic_gain: number;
    mic_muted: boolean;
    mic_noise_gate_db: number;
    mic_compressor: boolean;
    route_mic_to_hdmi: boolean;
    send_mic_to_ubuntu: boolean;
    splitter_enabled: boolean;
    loopback_device: string;
    hdmi_target_device: string;
    send_desktop_to_ubuntu: boolean;
    splitter_gain: number;
    send_mic_to_discord?: boolean;
    discord_mic_muted?: boolean;
    discord_listen_enabled?: boolean;
    discord_listen_device?: string;
    discord_listen_gain?: number;
    discord_listen_muted?: boolean;
  };
  mic_active: boolean;
  mic_hdmi_active: boolean;
  mic_ws_connected: boolean;
  mic_rms_db: number;
  mic_error: string;
  splitter_active: boolean;
  desktop_ws_connected: boolean;
  desktop_rms_db: number;
  splitter_error: string;
  discord_mic_ws_connected?: boolean;
  discord_listen_active?: boolean;
  discord_listen_ws_connected?: boolean;
  discord_listen_rms_db?: number;
  discord_listen_error?: string;
}

export interface LocalMediaState {
  download_dir: string;
  ffmpeg_available: boolean;
  available_encoders: string[];
  installing_ffmpeg: boolean;
  ffmpeg_install_msg: string;
  download: {
    active: boolean;
    filename: string;
    dest_path: string;
    bytes_done: number;
    total_bytes: number;
    speed_mbps: number;
    retries: number;
    status_msg: string;
    error: string | null;
    last_completed_path: string | null;
  };
  compress: {
    active: boolean;
    source_path: string;
    output_path: string;
    encoder: string;
    progress_pct: number;
    speed: string;
    status_msg: string;
    error: string | null;
    source_size_bytes: number;
    output_size_bytes: number;
    last_completed_source: string | null;
    last_completed_output: string | null;
    last_saved_pct: number;
  };
}

export interface LocalUpdaterState {
  version: string;
  checking: boolean;
  up_to_date: boolean;
  downloading: boolean;
  bytes_done: number;
  total_bytes: number;
  status_msg: string;
  error: string | null;
  available: {
    version: string;
    notes: string;
    exe_size_bytes: number;
  } | null;
}

export interface LocalUbuntuSetupState {
  step: string;
  busy: boolean;
  status_line: string;
  error: string | null;
  logs: string[];
  detected_lan_ip: string;
  video_devices: Array<{ path: string; name: string }>;
  audio_devices: Array<{ id: string; label: string }>;
  selected_video: string;
  selected_audio: string;
  final_server_addr: string | null;
}

export interface LocalHotkeyAction {
  id: string;
  label: string;
  combo: string;
  raw: string;
}

export interface HudConfig {
  visible: boolean;
  locked: boolean;
  opacity: number;
  bg_color: string;
  msg_bg_color: string;
  msg_bg_opacity: number;
  text_color: string;
  author_color: string;
  use_custom_author_color: boolean;
  border_color: string;
  show_border: boolean;
  text_shadow: boolean;
  font_size: number;
  font_bold: boolean;
  compact: boolean;
  show_badges: boolean;
  show_stats: boolean;
  align: "left" | "right";
  corner_radius: number;
}

export interface LocalWindowCaptureState {
  cfg: {
    enabled: boolean;
    target_hwnd: number;
    target_title: string;
    target_monitor: string;
    client_area_only: boolean;
    stretch_fill: boolean;
    auto_switch_display: boolean;
  };
  status: {
    active: boolean;
    projecting_title: string;
    monitor_name: string;
    needs_extend: boolean;
    status_msg: string;
    error: string | null;
  };
  monitors: Array<{
    id: string;
    name: string;
    x: number;
    y: number;
    width: number;
    height: number;
    is_primary: boolean;
  }>;
  windows: Array<{
    hwnd: number;
    title: string;
    process_name: string;
    width: number;
    height: number;
  }>;
}

export interface LocalState {
  app_version: string;
  server_addr: string;
  first_run: boolean;
  hud: HudConfig;
  audio: LocalAudioState;
  updater: LocalUpdaterState;
  ubuntu_setup: LocalUbuntuSetupState;
  media?: LocalMediaState;
  window_capture?: LocalWindowCaptureState;
  discord_popout_open?: boolean;
  hotkeys: {
    actions: LocalHotkeyAction[];
    scenes: Record<string, { combo: string; raw: string }>;
    sources: Record<string, { combo: string; raw: string }>;
    sources_show?: Record<string, { combo: string; raw: string }>;
    sources_hide?: Record<string, { combo: string; raw: string }>;
  };
  last_toast?: { seq: number; msg: string } | null;
}

export const localApi = {
  getState: () => req<LocalState>("/local/state"),
  setServer: (server_addr: string) =>
    req("/local/server", { method: "POST", headers: jsonHeaders, body: JSON.stringify({ server_addr }) }),
  setAudio: (patch: Record<string, unknown>) =>
    req("/local/audio/config", { method: "POST", headers: jsonHeaders, body: JSON.stringify(patch) }),
  refreshAudio: () => req("/local/audio/refresh", { method: "POST" }),
  setHud: (patch: Record<string, unknown>) =>
    req("/local/hud/config", { method: "POST", headers: jsonHeaders, body: JSON.stringify(patch) }),
  hudDrag: () => req("/local/hud/drag", { method: "POST" }),
  hudResize: () => req("/local/hud/resize", { method: "POST" }),
  checkUpdate: () => req("/local/update/check", { method: "POST" }),
  applyUpdate: () => req("/local/update/apply", { method: "POST" }),
  saveHotkey: (body: {
    kind: "action" | "scene" | "source" | "source_show" | "source_hide";
    id: string;
    raw: string;
  }) =>
    req<{ ok: boolean; hotkeys?: LocalState["hotkeys"] }>("/local/hotkeys/set", {
      method: "POST",
      headers: jsonHeaders,
      body: JSON.stringify(body),
    }),
  resetHotkeys: () => req<{ ok: boolean; hotkeys?: LocalState["hotkeys"] }>("/local/hotkeys/reset", { method: "POST" }),
  pauseHotkeys: (paused: boolean) =>
    req("/local/hotkeys/pause", { method: "POST", headers: jsonHeaders, body: JSON.stringify({ paused }) }),
  ubuntuReset: () => req("/local/ubuntu/reset", { method: "POST" }),
  ubuntuTest: (addr: string) =>
    req("/local/ubuntu/test", { method: "POST", headers: jsonHeaders, body: JSON.stringify({ addr }) }),
  ubuntuScan: (body: { host: string; port: string; user: string; pass: string; server_port: string }) =>
    req("/local/ubuntu/scan", { method: "POST", headers: jsonHeaders, body: JSON.stringify(body) }),
  ubuntuInstall: (body: {
    host: string;
    port: string;
    user: string;
    pass: string;
    server_port: string;
    video: string;
    audio: string;
  }) => req("/local/ubuntu/install", { method: "POST", headers: jsonHeaders, body: JSON.stringify(body) }),

  // FrameLinkSetup.exe endpoints
  setupInfo: () => req<{ default_dir: string; version: string }>("/local/setup/info"),
  setupPickFolder: () => req<{ dir: string | null }>("/local/setup/pick-folder", { method: "POST" }),
  setupInstall: (body: {
    install_dir: string;
    desktop_shortcut: boolean;
    start_menu_shortcut: boolean;
    register_uninstall: boolean;
  }) => req<{ ok: boolean; exe_path: string }>("/local/setup/install", { method: "POST", headers: jsonHeaders, body: JSON.stringify(body) }),
  setupSaveServer: (server_addr: string) =>
    req("/local/setup/save-server", { method: "POST", headers: jsonHeaders, body: JSON.stringify({ server_addr }) }),
  setupLaunch: () => req("/local/setup/launch", { method: "POST" }),
  setupClose: () => req("/local/setup/close", { method: "POST" }),

  // Native resumable multi-GB downloader + Windows GPU/CPU local video compressor
  mediaPickDir: () => req<{ dir: string | null }>("/local/media/pick-dir", { method: "POST" }),
  mediaPickFile: () => req<{ path: string | null }>("/local/media/pick-file", { method: "POST" }),
  mediaDownload: (body: {
    filename: string;
    auto_compress?: boolean;
    encoder?: string;
    crf?: number;
    container?: string;
    delete_raw?: boolean;
  }) => req("/local/media/download", { method: "POST", headers: jsonHeaders, body: JSON.stringify(body) }),
  mediaCancelDownload: () => req("/local/media/download/cancel", { method: "POST" }),
  mediaCompress: (body: {
    source_path: string;
    encoder: string;
    crf: number;
    container: string;
    delete_raw: boolean;
  }) => req("/local/media/compress", { method: "POST", headers: jsonHeaders, body: JSON.stringify(body) }),
  mediaCancelCompress: () => req("/local/media/compress/cancel", { method: "POST" }),
  mediaInstallFfmpeg: () => req("/local/media/install-ffmpeg", { method: "POST" }),
  mediaDeleteFile: (path: string) =>
    req("/local/media/delete-file", { method: "POST", headers: jsonHeaders, body: JSON.stringify({ path }) }),
  mediaOpenFolder: (path?: string) =>
    req("/local/media/open-folder", { method: "POST", headers: jsonHeaders, body: JSON.stringify({ path: path || "" }) }),

  // Native Win32 DWM GPU Window / Game Capture Projector
  wincapRefresh: () => req<LocalWindowCaptureState>("/local/wincap/refresh", { method: "POST" }),
  wincapConfig: (patch: Record<string, unknown>) =>
    req("/local/wincap/config", { method: "POST", headers: jsonHeaders, body: JSON.stringify(patch) }),
  wincapDisplayMode: (mode: "extend" | "clone") =>
    req("/local/wincap/display-mode", { method: "POST", headers: jsonHeaders, body: JSON.stringify({ mode }) }),

  // Native Separate Pop-Out Remote Discord Window
  discordPopout: (url: string) =>
    req("/local/discord/popout", { method: "POST", headers: jsonHeaders, body: JSON.stringify({ url }) }),
  discordClosePopout: () => req("/local/discord/close-popout", { method: "POST" }),
};

export function fmtDuration(sec: number): string {
  const s = Math.max(0, Math.floor(sec || 0));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
}

export function fmtBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 MB";
  const mb = bytes / (1024 * 1024);
  if (mb >= 1024) return `${(mb / 1024).toFixed(2)} GB`;
  return `${mb.toFixed(1)} MB`;
}
