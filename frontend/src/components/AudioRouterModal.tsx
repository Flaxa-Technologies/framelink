import React from "react";
import { Headphones, Mic, RefreshCw, Volume2, X } from "lucide-react";
import { api, localApi, type LocalAudioState } from "../api";

interface Props {
  audio: LocalAudioState;
  onToast: (msg: string) => void;
  onClose: () => void;
}

function dbPct(db: number): number {
  return Math.max(0, Math.min(100, ((db + 65) / 65) * 100));
}

export const AudioRouterModal: React.FC<Props> = ({ audio, onToast, onClose }) => {
  const { cfg } = audio;

  const patch = async (p: Record<string, unknown>) => {
    try {
      await localApi.setAudio(p);
      if ("mic_enabled" in p) {
        await api.putConfig({ audio: { mic_enabled: Boolean(p.mic_enabled) } }).catch(() => {});
      }
      if ("splitter_enabled" in p || "send_desktop_to_ubuntu" in p) {
        const split = "splitter_enabled" in p ? Boolean(p.splitter_enabled) : cfg.splitter_enabled;
        const lan = "send_desktop_to_ubuntu" in p ? Boolean(p.send_desktop_to_ubuntu) : cfg.send_desktop_to_ubuntu;
        await api.putConfig({ audio: { desktop_bridge_enabled: split && lan } }).catch(() => {});
      }
    } catch (err) {
      onToast(`Audio error: ${(err as Error).message}`);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-2xl studio-panel border rounded-2xl shadow-2xl overflow-hidden flex flex-col max-h-[88vh]">
        <div className="h-12 px-5 border-b border-white/[0.07] flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <Headphones className="w-4 h-4 text-sky-400" />
            <h2 className="text-sm font-semibold">Windows Audio Router — Mic &amp; Desktop Y-Splitter</h2>
          </div>
          <div className="flex items-center gap-2">
            <button
              onClick={() => localApi.refreshAudio().then(() => onToast("Windows audio devices refreshed"))}
              className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-xs text-slate-200"
            >
              <RefreshCw className="w-3.5 h-3.5" /> Refresh Devices
            </button>
            <button onClick={onClose} className="p-1.5 rounded-lg hover:bg-white/[0.08] text-slate-400">
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        <div className="p-5 space-y-4 overflow-y-auto text-xs">
          {/* Section 1: Windows Mic -> Ubuntu */}
          <div className="p-4 rounded-xl studio-card space-y-3">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Mic className="w-4 h-4 text-sky-400" />
                <span className="font-semibold text-sm text-white">Windows Microphone → Ubuntu Server</span>
              </div>
              <span
                className={`px-2 py-0.5 rounded-full text-[10px] font-semibold ${
                  audio.mic_active && audio.mic_ws_connected
                    ? "bg-emerald-500/20 text-emerald-300 border border-emerald-400/40"
                    : "bg-white/[0.06] text-slate-400"
                }`}
              >
                {audio.mic_active && audio.mic_ws_connected ? "STREAMING" : "OFF"}
              </span>
            </div>

            <div className="flex items-center gap-5">
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={cfg.mic_enabled}
                  onChange={(e) => patch({ mic_enabled: e.target.checked })}
                  className="w-4 h-4 accent-sky-400 rounded"
                />
                <span className="font-medium text-slate-200">Enable Mic Forwarding</span>
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={cfg.mic_muted}
                  onChange={(e) => patch({ mic_muted: e.target.checked })}
                  className="w-4 h-4 accent-rose-400 rounded"
                />
                <span className="text-slate-300">Mute Mic</span>
              </label>
            </div>

            <div>
              <label className="block text-[11px] text-slate-400 mb-1">Microphone Device</label>
              <select
                value={cfg.mic_device}
                onChange={(e) => patch({ mic_device: e.target.value })}
                className="w-full studio-input px-3 py-2 text-xs"
              >
                <option value="">Default Windows Microphone</option>
                {audio.input_devices.map((d) => (
                  <option key={d} value={d}>{d}</option>
                ))}
              </select>
            </div>

            <div className="grid grid-cols-2 gap-4">
              <div>
                <div className="flex justify-between text-[11px] text-slate-400 mb-1">
                  <span>Mic Gain</span>
                  <span className="font-mono text-sky-300">{cfg.mic_gain.toFixed(2)}×</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={2.5}
                  step={0.05}
                  value={cfg.mic_gain}
                  onChange={(e) => patch({ mic_gain: Number(e.target.value) })}
                  className="w-full"
                />
              </div>
              <div>
                <div className="flex justify-between text-[11px] text-slate-400 mb-1">
                  <span>Noise Gate</span>
                  <span className="font-mono text-sky-300">
                    {cfg.mic_noise_gate_db <= -88 ? "OFF" : `${cfg.mic_noise_gate_db.toFixed(0)} dB`}
                  </span>
                </div>
                <input
                  type="range"
                  min={-90}
                  max={-20}
                  step={1}
                  value={cfg.mic_noise_gate_db}
                  onChange={(e) => patch({ mic_noise_gate_db: Number(e.target.value) })}
                  className="w-full"
                />
              </div>
            </div>

            <div className="space-y-1">
              <div className="flex justify-between text-[10px] font-mono text-slate-400">
                <span>MIC LEVEL</span>
                <span>{audio.mic_rms_db.toFixed(1)} dB</span>
              </div>
              <div className="h-2 rounded-full bg-black/50 overflow-hidden">
                <div
                  className="h-full bg-gradient-to-r from-emerald-500 via-sky-400 to-amber-400 transition-all duration-75"
                  style={{ width: `${cfg.mic_muted ? 0 : dbPct(audio.mic_rms_db)}%` }}
                />
              </div>
            </div>
            {audio.mic_error && <div className="text-rose-400 text-[11px]">{audio.mic_error}</div>}
          </div>

          {/* Section 2: Desktop Audio Y-Splitter */}
          <div className="p-4 rounded-xl studio-card space-y-3">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Volume2 className="w-4 h-4 text-emerald-400" />
                <span className="font-semibold text-sm text-white">Desktop Audio Y-Splitter (Headphones + Capture)</span>
              </div>
              <span
                className={`px-2 py-0.5 rounded-full text-[10px] font-semibold ${
                  audio.splitter_active
                    ? "bg-emerald-500/20 text-emerald-300 border border-emerald-400/40"
                    : "bg-white/[0.06] text-slate-400"
                }`}
              >
                {audio.splitter_active ? "ACTIVE" : "OFF"}
              </span>
            </div>

            <p className="text-[11px] text-slate-400 leading-relaxed">
              Keep your headphones/speakers as your default Windows output while cloning desktop audio via WASAPI Loopback to your HDMI capture audio device and/or directly over LAN to Ubuntu.
            </p>

            <div className="flex flex-wrap items-center gap-5">
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={cfg.splitter_enabled}
                  onChange={(e) => patch({ splitter_enabled: e.target.checked })}
                  className="w-4 h-4 accent-emerald-400 rounded"
                />
                <span className="font-medium text-slate-200">Enable Desktop Y-Splitter</span>
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={cfg.send_desktop_to_ubuntu}
                  onChange={(e) => patch({ send_desktop_to_ubuntu: e.target.checked })}
                  className="w-4 h-4 accent-sky-400 rounded"
                />
                <span className="text-slate-300">Also Send Direct LAN Copy to Ubuntu</span>
              </label>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label className="block text-[11px] text-slate-400 mb-1">Listen Device (Your Headphones)</label>
                <select
                  value={cfg.loopback_device}
                  onChange={(e) => patch({ loopback_device: e.target.value })}
                  className="w-full studio-input px-3 py-2 text-xs"
                >
                  <option value="">Default Windows Playback</option>
                  {audio.output_devices.map((d) => (
                    <option key={d} value={d}>{d}</option>
                  ))}
                </select>
              </div>
              <div>
                <label className="block text-[11px] text-slate-400 mb-1">Route Copy → HDMI Capture Device</label>
                <select
                  value={cfg.hdmi_target_device}
                  onChange={(e) => patch({ hdmi_target_device: e.target.value })}
                  className="w-full studio-input px-3 py-2 text-xs"
                >
                  <option value="">None (LAN Bridge Only)</option>
                  {audio.output_devices.map((d) => (
                    <option key={d} value={d}>{d}</option>
                  ))}
                </select>
              </div>
            </div>

            <div>
              <div className="flex justify-between text-[11px] text-slate-400 mb-1">
                <span>Desktop Copy Gain</span>
                <span className="font-mono text-emerald-300">{cfg.splitter_gain.toFixed(2)}×</span>
              </div>
              <input
                type="range"
                min={0}
                max={2}
                step={0.05}
                value={cfg.splitter_gain}
                onChange={(e) => patch({ splitter_gain: Number(e.target.value) })}
                className="w-full"
              />
            </div>

            <div className="space-y-1">
              <div className="flex justify-between text-[10px] font-mono text-slate-400">
                <span>DESKTOP AUDIO LEVEL</span>
                <span>{audio.desktop_rms_db.toFixed(1)} dB</span>
              </div>
              <div className="h-2 rounded-full bg-black/50 overflow-hidden">
                <div
                  className="h-full bg-gradient-to-r from-emerald-500 via-sky-400 to-amber-400 transition-all duration-75"
                  style={{ width: `${dbPct(audio.desktop_rms_db)}%` }}
                />
              </div>
            </div>
            {audio.splitter_error && <div className="text-rose-400 text-[11px]">{audio.splitter_error}</div>}
          </div>
        </div>
      </div>
    </div>
  );
};
