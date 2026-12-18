import React, { useState } from "react";
import { Keyboard, Radio, RefreshCw, Save, Settings, Sliders, Video, X } from "lucide-react";
import { api, type LocalState } from "../api";
import type { DevicesInfo, StudioConfig } from "../types";
import { HotkeysEditor } from "./ShortcutsModal";

interface Props {
  config: StudioConfig;
  devices: DevicesInfo | null;
  desktop?: boolean;
  hotkeys?: LocalState["hotkeys"];
  onHotkeysUpdated?: (hk: LocalState["hotkeys"]) => void;
  onConfigUpdated: (cfg: StudioConfig) => void;
  onToast: (msg: string) => void;
  onClose: () => void;
}

export const SettingsModal: React.FC<Props> = ({
  config,
  devices,
  desktop,
  hotkeys,
  onHotkeysUpdated,
  onConfigUpdated,
  onToast,
  onClose,
}) => {
  const [tab, setTab] = useState<"stream" | "output" | "capture" | "hotkeys">("stream");
  const [landKey, setLandKey] = useState("");
  const [portKey, setPortKey] = useState("");

  const patch = async (p: Record<string, unknown>, msg?: string) => {
    try {
      const updated = await api.putConfig(p);
      onConfigUpdated(updated);
      if (msg) onToast(msg);
    } catch (err) {
      onToast(`Save failed: ${(err as Error).message}`);
    }
  };

  const applyCapturePreset = async (w: number, h: number, fps: number) => {
    await patch({ capture: { width: w, height: h, fps } });
    try {
      const res = await api.refreshCapture();
      onConfigUpdated(res.config);
      onToast(`Capture switched to ${w}×${h} @ ${fps} fps`);
    } catch (err) {
      onToast(`Capture restart failed: ${(err as Error).message}`);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-xs flex items-center justify-center p-4">
      <div className="w-full max-w-3xl max-h-[85vh] bg-[#0e121b] border border-[#243047] rounded-xl shadow-2xl flex flex-col overflow-hidden">
        <div className="h-12 px-4 border-b border-[#1d2638] flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Settings className="w-4 h-4 text-sky-400" />
            <h2 className="text-sm font-semibold">FrameLink Studio Settings</h2>
          </div>
          <button onClick={onClose} className="p-1.5 rounded hover:bg-[#1b2336] text-slate-400">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex flex-1 min-h-0">
          <nav className="w-44 bg-[#0b0e15] border-r border-[#1d2638] p-2 space-y-1 text-xs">
            {(
              [
                ["stream", "Stream RTMP", Radio],
                ["output", "Recording Output", Sliders],
                ["capture", "Capture & Audio", Video],
                ["hotkeys", "Hotkeys", Keyboard],
              ] as const
            ).map(([id, label, Icon]) => (
              <button
                key={id}
                onClick={() => setTab(id)}
                className={`w-full flex items-center gap-2 px-3 py-2 rounded-md text-left ${
                  tab === id ? "bg-sky-500/20 text-sky-300 border border-sky-500/40" : "text-slate-400 hover:bg-[#141a27]"
                }`}
              >
                <Icon className="w-3.5 h-3.5" />
                {label}
              </button>
            ))}
          </nav>

          <div className={`flex-1 min-h-0 flex flex-col ${tab === "hotkeys" ? "overflow-hidden" : "overflow-y-auto p-4 space-y-5 text-xs"}`}>
            {tab === "stream" &&
              (["landscape", "portrait"] as const).map((tgt) => {
                const s = config.streaming[tgt];
                const keyVal = tgt === "landscape" ? landKey : portKey;
                const setKeyVal = tgt === "landscape" ? setLandKey : setPortKey;
                return (
                  <div key={tgt} className="p-3.5 rounded-lg bg-[#121724] border border-[#1f293d] space-y-3">
                    <div className="font-semibold text-sky-300 uppercase tracking-wide text-[11px]">
                      {tgt === "landscape" ? "16:9 Landscape Broadcast" : "9:16 Vertical Broadcast"}
                    </div>
                    <div>
                      <label className="block text-[11px] text-slate-400 mb-1">RTMP Server URL</label>
                      <input
                        defaultValue={s.rtmp_url}
                        onBlur={(e) => patch({ streaming: { [tgt]: { rtmp_url: e.target.value } } })}
                        className="w-full bg-[#0c1019] border border-[#253149] rounded px-2.5 py-1.5 font-mono"
                      />
                    </div>
                    <div className="flex gap-2 items-end">
                      <div className="flex-1">
                        <label className="block text-[11px] text-slate-400 mb-1">
                          Stream Key {s.stream_key_masked ? `(Saved: ${s.stream_key_masked})` : "(Not set)"}
                        </label>
                        <input
                          type="password"
                          value={keyVal}
                          onChange={(e) => setKeyVal(e.target.value)}
                          placeholder="Paste new encrypted stream key..."
                          className="w-full bg-[#0c1019] border border-[#253149] rounded px-2.5 py-1.5 font-mono"
                        />
                      </div>
                      <button
                        onClick={() => {
                          if (!keyVal.trim()) return;
                          patch({ streaming: { [tgt]: { stream_key: keyVal.trim() } } }, "Stream key encrypted & saved");
                          setKeyVal("");
                        }}
                        className="flex items-center gap-1 px-3 py-1.5 rounded bg-sky-500/20 border border-sky-400/50 text-sky-200"
                      >
                        <Save className="w-3.5 h-3.5" /> Save Key
                      </button>
                    </div>
                    <div className="grid grid-cols-3 gap-2">
                      <div>
                        <label className="block text-[10px] text-slate-400 mb-0.5">Video Bitrate (kbps)</label>
                        <input
                          type="number"
                          defaultValue={s.video_bitrate_kbps}
                          onBlur={(e) => patch({ streaming: { [tgt]: { video_bitrate_kbps: Number(e.target.value) || 4500 } } })}
                          className="w-full bg-[#0c1019] border border-[#253149] rounded px-2 py-1 font-mono"
                        />
                      </div>
                      <div>
                        <label className="block text-[10px] text-slate-400 mb-0.5">Stream FPS (max 30 live overlay)</label>
                        <input
                          type="number"
                          defaultValue={s.fps}
                          onBlur={(e) => patch({ streaming: { [tgt]: { fps: Number(e.target.value) || 30 } } })}
                          className="w-full bg-[#0c1019] border border-[#253149] rounded px-2 py-1 font-mono"
                        />
                      </div>
                      <div>
                        <label className="block text-[10px] text-slate-400 mb-0.5">Audio Bitrate (kbps)</label>
                        <select
                          value={s.audio_bitrate_kbps}
                          onChange={(e) => patch({ streaming: { [tgt]: { audio_bitrate_kbps: Number(e.target.value) } } })}
                          className="w-full bg-[#0c1019] border border-[#253149] rounded px-2 py-1"
                        >
                          {[128, 160, 192].map((a) => (
                            <option key={a} value={a}>{a} kbps</option>
                          ))}
                        </select>
                      </div>
                    </div>
                  </div>
                );
              })}

            {tab === "output" && (
              <div className="space-y-4">
                <div className="space-y-2">
                  <div className="font-semibold text-slate-200">Recording Encoder</div>
                  <div className="grid grid-cols-3 gap-2">
                    {(
                      [
                        ["x264", "x264 Sharp", "Real-time B-frame H.264 — crisp motion, small files"],
                        ["vaapi", "VAAPI GPU", "Hardware encode — lowest CPU"],
                        ["passthrough", "Raw MJPEG", "Zero encode — compress offline later"],
                      ] as const
                    ).map(([m, title, desc]) => (
                      <button
                        key={m}
                        onClick={() => patch({ recording: { mode: m } }, `Recording mode: ${title}`)}
                        className={`p-3 rounded-lg border text-left ${
                          config.recording.mode === m
                            ? "bg-sky-500/15 border-sky-400 text-sky-100"
                            : "bg-[#121724] border-[#1f293d] text-slate-300"
                        }`}
                      >
                        <div className="font-semibold">{title}</div>
                        <div className="text-[11px] text-slate-400 mt-0.5">{desc}</div>
                      </button>
                    ))}
                  </div>
                </div>

                {config.recording.mode === "x264" && (
                  <div className="p-3 rounded-lg bg-[#121724] border border-[#1f293d] space-y-3">
                    <div className="flex items-center gap-2">
                      <span className="text-slate-400">Preset:</span>
                      {["ultrafast", "superfast", "veryfast", "faster"].map((p) => (
                        <button
                          key={p}
                          onClick={() => patch({ recording: { x264_preset: p } })}
                          className={`px-2.5 py-1 rounded border ${
                            (config.recording.x264_preset || "superfast") === p
                              ? "bg-sky-500/20 border-sky-400 text-sky-200"
                              : "bg-[#0c1019] border-[#253149] text-slate-400"
                          }`}
                        >
                          {p}
                        </button>
                      ))}
                    </div>
                    <div>
                      <div className="flex justify-between text-slate-400 mb-1">
                        <span>CRF Quality (lower = sharper)</span>
                        <span className="font-mono text-sky-300">CRF {config.recording.x264_crf ?? 21}</span>
                      </div>
                      <input
                        type="range"
                        min={16}
                        max={28}
                        value={config.recording.x264_crf ?? 21}
                        onChange={(e) => patch({ recording: { x264_crf: Number(e.target.value) } })}
                        className="w-full"
                      />
                    </div>
                  </div>
                )}

                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label className="block text-slate-400 mb-1">Container Format</label>
                    <select
                      value={config.recording.container}
                      onChange={(e) => patch({ recording: { container: e.target.value } })}
                      className="w-full bg-[#121724] border border-[#253149] rounded px-2.5 py-1.5"
                    >
                      <option value="mkv">MKV (Crash-Safe)</option>
                      <option value="mp4">MP4</option>
                    </select>
                  </div>
                  <div>
                    <label className="block text-slate-400 mb-1">Low-Disk Warning (GB Free)</label>
                    <input
                      type="number"
                      min={1}
                      max={30}
                      defaultValue={config.recording.storage_warn_gb ?? 5}
                      onBlur={(e) => patch({ recording: { storage_warn_gb: Number(e.target.value) || 5 } })}
                      className="w-full bg-[#121724] border border-[#253149] rounded px-2.5 py-1.5 font-mono"
                    />
                  </div>
                </div>
              </div>
            )}

            {tab === "capture" && (
              <div className="space-y-4">
                <div>
                  <div className="font-semibold text-slate-200 mb-2">Capture Resolution & Frame Rate</div>
                  <div className="flex flex-wrap gap-2">
                    {[
                      ["1080p60", 1920, 1080, 60],
                      ["1080p50", 1920, 1080, 50],
                      ["1080p30", 1920, 1080, 30],
                      ["720p60", 1280, 720, 60],
                    ].map(([lbl, w, h, f]) => (
                      <button
                        key={String(lbl)}
                        onClick={() => applyCapturePreset(Number(w), Number(h), Number(f))}
                        className={`px-3 py-1.5 rounded border ${
                          config.capture.width === w && config.capture.height === h && config.capture.fps === f
                            ? "bg-sky-500/20 border-sky-400 text-sky-200"
                            : "bg-[#121724] border-[#253149] text-slate-300"
                        }`}
                      >
                        {lbl}
                      </button>
                    ))}
                    <button
                      onClick={() => api.refreshCapture().then((r) => { onConfigUpdated(r.config); onToast("Capture card refreshed (stream-safe)"); })}
                      className="flex items-center gap-1.5 px-3 py-1.5 rounded bg-amber-500/15 border border-amber-500/40 text-amber-300"
                    >
                      <RefreshCw className="w-3.5 h-3.5" /> Refresh USB Capture Card
                    </button>
                  </div>
                </div>

                {devices && (
                  <div className="grid grid-cols-1 gap-3">
                    <div>
                      <label className="block text-slate-400 mb-1">Video Capture Device</label>
                      <select
                        value={config.capture.video_device}
                        onChange={(e) => patch({ capture: { video_device: e.target.value } })}
                        className="w-full bg-[#121724] border border-[#253149] rounded px-2.5 py-1.5"
                      >
                        {devices.video.map((v) => (
                          <option key={v.device} value={v.device}>{v.device} — {v.name}</option>
                        ))}
                      </select>
                    </div>
                    <div>
                      <label className="block text-slate-400 mb-1">ALSA Capture Audio Device</label>
                      <select
                        value={config.capture.audio_device}
                        onChange={(e) => patch({ capture: { audio_device: e.target.value } })}
                        className="w-full bg-[#121724] border border-[#253149] rounded px-2.5 py-1.5"
                      >
                        {devices.audio.map((a) => (
                          <option key={a.id} value={a.id}>{a.label}</option>
                        ))}
                      </select>
                    </div>
                  </div>
                )}
              </div>
            )}

            {tab === "hotkeys" &&
              (desktop && hotkeys ? (
                <HotkeysEditor
                  hotkeys={hotkeys}
                  scenes={config.scenes || []}
                  portraitScenes={config.portrait_scenes || []}
                  initialTab="sources"
                  onHotkeysUpdated={onHotkeysUpdated}
                  onToast={onToast}
                />
              ) : (
                <div className="p-6 text-center text-slate-400 text-xs">
                  Global in-game hotkeys (Source Hide/Show, Scene Switching, Recording) are managed natively in the{" "}
                  <b className="text-slate-200">FrameLink Windows App</b>.
                </div>
              ))}
          </div>
        </div>
      </div>
    </div>
  );
};
