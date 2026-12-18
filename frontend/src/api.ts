import type { AssetItem, DevicesInfo, RecordingItem, StudioConfig, StudioStatus } from "./types";

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, init);
  if (!resp.ok) {
    let msg = `HTTP ${resp.status}`;
    try {
      const data = await resp.json();
      msg = data.detail || JSON.stringify(data);
    } catch {
      msg = (await resp.text()) || msg;
    }
    throw new Error(msg);
  }
  return resp.json() as Promise<T>;
}

const jsonHeaders = { "Content-Type": "application/json" };

export const api = {
  getConfig: () => req<StudioConfig>("/api/config"),
  putConfig: (patch: Record<string, unknown>) =>
    req<StudioConfig>("/api/config", { method: "PUT", headers: jsonHeaders, body: JSON.stringify(patch) }),
  getStatus: () => req<StudioStatus>("/api/status"),
  getDevices: () => req<DevicesInfo>("/api/devices"),
  getRecordings: () => req<RecordingItem[]>("/api/recordings"),
  getAssets: () => req<AssetItem[]>("/api/assets"),

  refreshCapture: () => req<{ status: string; config: StudioConfig }>("/api/capture/refresh", { method: "POST" }),
  startCapture: () => req("/api/capture/start", { method: "POST" }),
  stopCapture: () => req("/api/capture/stop", { method: "POST" }),

  startRecording: (params?: { mode?: string; scene_id?: string; orientation?: string }) => {
    const q = new URLSearchParams();
    if (params?.mode) q.set("mode", params.mode);
    if (params?.scene_id) q.set("scene_id", params.scene_id);
    if (params?.orientation) q.set("orientation", params.orientation);
    return req(`/api/recording/start?${q.toString()}`, { method: "POST" });
  },
  pauseRecording: () => req("/api/recording/pause", { method: "POST" }),
  resumeRecording: () => req("/api/recording/resume", { method: "POST" }),
  stopRecording: () => req("/api/recording/stop", { method: "POST" }),
  deleteRecording: (fn: string) => req(`/api/recordings/${encodeURIComponent(fn)}`, { method: "DELETE" }),
  probeRecording: (fn: string) => req<Record<string, unknown>>(`/api/recordings/${encodeURIComponent(fn)}/probe`),
  compressRecording: (fn: string, body: { crf: number; preset: string; container: string }) =>
    req(`/api/recordings/${encodeURIComponent(fn)}/compress`, {
      method: "POST",
      headers: jsonHeaders,
      body: JSON.stringify(body),
    }),
  cancelCompression: () => req("/api/recordings/compress/cancel", { method: "POST" }),

  startStream: (target: "landscape" | "portrait", sceneId?: string) => {
    const q = sceneId ? `?scene_id=${encodeURIComponent(sceneId)}` : "";
    return req(`/api/stream/${target}/start${q}`, { method: "POST" });
  },
  stopStream: (target: "landscape" | "portrait") => req(`/api/stream/${target}/stop`, { method: "POST" }),

  putStreamTools: (patch: Record<string, unknown>) =>
    req("/api/stream-tools", { method: "PUT", headers: jsonHeaders, body: JSON.stringify(patch) }),
  addMarker: (label: string) =>
    req("/api/stream-tools/marker", { method: "POST", headers: jsonHeaders, body: JSON.stringify({ label }) }),
  clearMarkers: () => req("/api/stream-tools/markers", { method: "DELETE" }),

  connectChat: (platform: string, target: string) =>
    req("/api/chat/connect", { method: "POST", headers: jsonHeaders, body: JSON.stringify({ platform, target }) }),
  disconnectChat: () => req("/api/chat/disconnect", { method: "POST" }),
  clearChat: () => req("/api/chat/clear", { method: "POST" }),
  testChat: () =>
    req("/api/chat/test", {
      method: "POST",
      headers: jsonHeaders,
      body: JSON.stringify({ author: "ViewerGG", message: "FrameLink stream looks ultra crisp!", badge: "MOD", color: "#38bdf8" }),
    }),

  uploadAsset: async (file: File): Promise<AssetItem> => {
    const fd = new FormData();
    fd.append("file", file);
    return req<AssetItem>("/api/assets/upload", { method: "POST", body: fd });
  },
  renderBrowser: (sourceId: string, payload: Record<string, unknown>) =>
    req<{ rendered: string; url: string }>(`/api/browser-overlay/${encodeURIComponent(sourceId)}/render`, {
      method: "POST",
      headers: jsonHeaders,
      body: JSON.stringify(payload),
    }),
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
