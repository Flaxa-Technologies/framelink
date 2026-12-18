import React from "react";
import { Headphones, Mic, MicOff, RefreshCw, Volume2, X } from "lucide-react";
import { localApi, type LocalAudioState } from "../api";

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
  const setCfg = (patch: Record<string, unknown>) => localApi.setAudio(patch).catch(() => {});

  return (
    <div
      onContextMenu={(e) => e.preventDefault()}
      className="fixed inset-0 z-50 bg-black/70 flex items-center justify-center p-4"
    >
      <div className="w-full max-w-2xl max-h-[88vh] studio-panel border rounded-[4px] shadow-2xl flex flex-col overflow-hidden text-[12px]">
        <div className="h-9 px-3 bg-[#2a2e36] border-b border-[#14161a] flex items-center justify-between shrink-0">
          <div className="flex items-center gap-2 font-semibold text-[#e2e5eb]">
            <Headphones className="w-4 h-4 text-[#60a5fa]" />
            <span>Windows Audio Router (Mic + Desktop Y-Splitter)</span>
          </div>
          <div className="flex items-center gap-1.5">
            <button
              onClick={() => localApi.refreshAudio().then(() => onToast("Refreshed Windows WASAPI devices"))}
              className="flex items-center gap-1 px-2 py-0.5 app-btn text-[11px]"
            >
              <RefreshCw className="w-3 h-3" /> Refresh Devices
            </button>
            <button onClick={onClose} className="p-1 rounded-[2px] hover:bg-[#383e4b] text-[#9aa1ae]">
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-4 space-y-3.5 text-xs">
          {/* 1. Shared Capture Card HDMI Output Target */}
          <div className="p-3.5 rounded-[3px] studio-card space-y-2.5">
            <div className="flex items-center justify-between">
              <div className="font-semibold text-[#e2e5eb] flex items-center gap-1.5">
                <Volume2 className="w-4 h-4 text-[#60a5fa]" />
                <span>Desktop Audio Y-Splitter (Keep Headphones + Feed Capture Card)</span>
              </div>
              <span
                className={`text-[10px] font-mono px-2 py-0.5 rounded-[2px] border ${
                  audio.splitter_active
                    ? "bg-[#14532d]/40 border-[#22c55e]/60 text-[#86efac]"
                    : "bg-[#14161b] border-[#323742] text-[#8d96a6]"
                }`}
              >
                {audio.splitter_active ? "SPLITTER ACTIVE" : "OFF"}
              </span>
            </div>

            <p className="text-[11px] text-[#9aa1ae]">
              Keep your headphones/speakers as Windows default output while cloning desktop audio (and optionally mixing your Windows Mic below!) directly into your Capture Card HDMI audio device with zero Ethernet jitter.
            </p>

            <label className="flex items-center gap-2 cursor-pointer text-[#e2e5eb] font-medium">
              <input
                type="checkbox"
                checked={cfg.splitter_enabled}
                onChange={(e) => setCfg({ splitter_enabled: e.target.checked })}
                className="w-3.5 h-3.5 accent-[#3b82f6]"
              />
              <span>Enable Desktop Audio Y-Splitter</span>
            </label>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5">
              <div>
                <label className="block text-[#9aa1ae] mb-1 text-[11px]">Listen Device (Your Headphones / Speakers)</label>
                <select
                  value={cfg.loopback_device}
                  onChange={(e) => setCfg({ loopback_device: e.target.value })}
                  className="w-full studio-input px-2 py-1.5 text-[11px]"
                >
                  <option value="">Default Windows Playback Device</option>
                  {audio.output_devices.map((d) => (
                    <option key={d} value={d}>{d}</option>
                  ))}
                </select>
              </div>

              <div>
                <label className="block text-[#9aa1ae] mb-1 text-[11px]">Capture Card HDMI Audio Target</label>
                <select
                  value={cfg.hdmi_target_device}
                  onChange={(e) => setCfg({ hdmi_target_device: e.target.value })}
                  className="w-full studio-input px-2 py-1.5 text-[11px]"
                >
                  <option value="">None (LAN Bridge Only)</option>
                  {audio.output_devices.map((d) => (
                    <option key={d} value={d}>{d}</option>
                  ))}
                </select>
              </div>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-2">
              <label className="flex items-center gap-2 cursor-pointer text-[11px] text-[#cbd2de]">
                <input
                  type="checkbox"
                  checked={cfg.send_desktop_to_ubuntu}
                  onChange={(e) => setCfg({ send_desktop_to_ubuntu: e.target.checked })}
                  className="w-3.5 h-3.5 accent-[#3b82f6]"
                />
                <span>Also Send Desktop Copy Over LAN to Ubuntu {audio.desktop_ws_connected ? "(LAN Connected)" : ""}</span>
              </label>

              <div className="flex items-center gap-2 w-48">
                <span className="text-[11px] text-[#9aa1ae] shrink-0">Desktop: {Math.round(cfg.splitter_gain * 100)}%</span>
                <input
                  type="range"
                  min={0}
                  max={2}
                  step={0.05}
                  value={cfg.splitter_gain}
                  onChange={(e) => setCfg({ splitter_gain: Number(e.target.value) })}
                  className="flex-1"
                />
              </div>
            </div>

            <div className="space-y-1">
              <div className="flex justify-between text-[10px] font-mono text-[#9aa1ae]">
                <span>DESKTOP LEVEL</span>
                <span>{audio.desktop_rms_db.toFixed(0)} dB</span>
              </div>
              <div className="h-1.5 bg-[#111317] overflow-hidden">
                <div
                  className="h-full bg-gradient-to-r from-[#16a34a] via-[#eab308] to-[#dc2626] transition-all duration-75"
                  style={{ width: `${dbPct(audio.desktop_rms_db)}%` }}
                />
              </div>
            </div>

            {audio.splitter_error && <div className="text-[11px] text-[#f87171]">{audio.splitter_error}</div>}
          </div>

          {/* 2. Windows Microphone -> Capture Card Y-Splitter &/or LAN */}
          <div className="p-3.5 rounded-[3px] studio-card space-y-2.5">
            <div className="flex items-center justify-between gap-2">
              <div className="font-semibold text-[#e2e5eb] flex items-center gap-1.5">
                <Mic className="w-4 h-4 text-[#60a5fa]" />
                <span>Windows Microphone (Mix Into Capture Card &amp;/or LAN)</span>
              </div>
              <div className="flex items-center gap-1">
                {audio.mic_hdmi_active && (
                  <span className="text-[10px] font-mono px-2 py-0.5 rounded-[2px] bg-[#14532d]/40 border border-[#22c55e]/60 text-[#86efac]">
                    MIXED → CAPTURE CARD
                  </span>
                )}
                {audio.mic_ws_connected && (
                  <span className="text-[10px] font-mono px-2 py-0.5 rounded-[2px] bg-[#1e3a8a]/40 border border-[#3b82f6]/60 text-[#93c5fd]">
                    LAN LIVE
                  </span>
                )}
                {!audio.mic_active && (
                  <span className="text-[10px] font-mono px-2 py-0.5 rounded-[2px] bg-[#14161b] border border-[#323742] text-[#8d96a6]">
                    OFF
                  </span>
                )}
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-4">
              <label className="flex items-center gap-2 cursor-pointer text-[#e2e5eb] font-medium">
                <input
                  type="checkbox"
                  checked={cfg.mic_enabled}
                  onChange={(e) => setCfg({ mic_enabled: e.target.checked })}
                  className="w-3.5 h-3.5 accent-[#3b82f6]"
                />
                <span>Enable Windows Microphone</span>
              </label>
              <button
                onClick={() => setCfg({ mic_muted: !cfg.mic_muted })}
                className={`flex items-center gap-1 px-2.5 py-1 text-[11px] ${
                  cfg.mic_muted ? "app-btn-danger" : "app-btn"
                }`}
              >
                {cfg.mic_muted ? <MicOff className="w-3.5 h-3.5" /> : <Mic className="w-3.5 h-3.5" />}
                {cfg.mic_muted ? "Mic Muted" : "Mute Mic"}
              </button>
            </div>

            <div>
              <label className="block text-[#9aa1ae] mb-1 text-[11px]">Microphone Input Device</label>
              <select
                value={cfg.mic_device}
                onChange={(e) => setCfg({ mic_device: e.target.value })}
                className="w-full studio-input px-2 py-1.5 text-[11px]"
              >
                <option value="">Default Windows Microphone</option>
                {audio.input_devices.map((d) => (
                  <option key={d} value={d}>{d}</option>
                ))}
              </select>
            </div>

            {/* Quick 3-Mode Mic Routing Selector + Independent Checkboxes */}
            <div className="p-2.5 rounded-[2px] bg-[#14161b] border border-[#2d323d] space-y-2 text-[11px]">
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="text-[#9aa1ae] mr-1">Mic Route:</span>
                <button
                  onClick={() => setCfg({ route_mic_to_hdmi: true, send_mic_to_ubuntu: false })}
                  className={`px-2 py-0.5 app-btn ${
                    cfg.route_mic_to_hdmi && !cfg.send_mic_to_ubuntu ? "!bg-[#16a34a] !border-[#22c55e] !text-white font-semibold" : ""
                  }`}
                >
                  Capture Card Y-Splitter Only
                </button>
                <button
                  onClick={() => setCfg({ route_mic_to_hdmi: false, send_mic_to_ubuntu: true })}
                  className={`px-2 py-0.5 app-btn ${
                    !cfg.route_mic_to_hdmi && cfg.send_mic_to_ubuntu ? "!bg-[#2563eb] !border-[#3b82f6] !text-white font-semibold" : ""
                  }`}
                >
                  Ethernet / LAN Only
                </button>
                <button
                  onClick={() => setCfg({ route_mic_to_hdmi: true, send_mic_to_ubuntu: true })}
                  className={`px-2 py-0.5 app-btn ${
                    cfg.route_mic_to_hdmi && cfg.send_mic_to_ubuntu ? "!bg-[#2b5ea8] !border-[#4b83d6] !text-white font-semibold" : ""
                  }`}
                >
                  Both (Capture + LAN)
                </button>
              </div>
              <label className="flex items-center gap-2 cursor-pointer text-[#e2e5eb]">
                <input
                  type="checkbox"
                  checked={cfg.mic_compressor}
                  onChange={(e) => setCfg({ mic_compressor: e.target.checked })}
                  className="w-3.5 h-3.5 accent-[#22c55e]"
                />
                <span>
                  <b>Auto Voice Boost + Soft Limiter</b>{" "}
                  <span className="text-[#86efac]">(Makes quiet mics loud &amp; broadcast-clear without clipping!)</span>
                </span>
              </label>
            </div>

            <div className="grid grid-cols-2 gap-4">
              <label className="space-y-1">
                <div className="flex justify-between text-[11px] text-[#cbd2de]">
                  <span>Mic Voice Level (Boost up to 1000%)</span>
                  <span className="font-mono text-[#93c5fd]">{Math.round(cfg.mic_gain * 100)}%</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={10}
                  step={0.1}
                  value={cfg.mic_gain}
                  onChange={(e) => setCfg({ mic_gain: Number(e.target.value) })}
                  className="w-full"
                />
              </label>

              <label className="space-y-1">
                <div className="flex justify-between text-[11px] text-[#cbd2de]">
                  <span>Noise Gate</span>
                  <span className="font-mono text-[#93c5fd]">
                    {cfg.mic_noise_gate_db <= -85 ? "OFF" : `${Math.round(cfg.mic_noise_gate_db)} dB`}
                  </span>
                </div>
                <input
                  type="range"
                  min={-90}
                  max={-20}
                  step={1}
                  value={cfg.mic_noise_gate_db}
                  onChange={(e) => setCfg({ mic_noise_gate_db: Number(e.target.value) })}
                  className="w-full"
                />
              </label>
            </div>

            <div className="space-y-1">
              <div className="flex justify-between text-[10px] font-mono text-[#9aa1ae]">
                <span>MIC VOICE LEVEL</span>
                <span>{audio.mic_rms_db.toFixed(0)} dB</span>
              </div>
              <div className="h-1.5 bg-[#111317] overflow-hidden">
                <div
                  className="h-full bg-gradient-to-r from-[#16a34a] via-[#eab308] to-[#dc2626] transition-all duration-75"
                  style={{ width: `${cfg.mic_muted ? 0 : dbPct(audio.mic_rms_db)}%` }}
                />
              </div>
            </div>

            {audio.mic_error && <div className="text-[11px] text-[#f87171]">{audio.mic_error}</div>}
          </div>

          {/* 3. Server-Hosted Discord 2-Way LAN Voice Bridge */}
          <div className="p-3.5 rounded-[3px] bg-[#21242b] border border-[#2f3542] space-y-3">
            <div className="flex items-center justify-between gap-2">
              <div>
                <div className="font-semibold text-[#e2e5eb] flex items-center gap-1.5">
                  <Headphones className="w-3.5 h-3.5 text-[#818cf8]" /> Remote Discord 2-Way Voice Bridge (Low-RAM Native WASAPI)
                </div>
                <p className="text-[11px] text-[#9aa1ae] mt-0.5">
                  Send your Windows Mic to server-hosted Discord and play your friends&apos; voice straight into your headphones with &lt;1% CPU.
                </p>
              </div>
              <span
                className={`px-2 py-0.5 rounded-[2px] text-[10px] font-mono shrink-0 ${
                  audio.discord_listen_ws_connected || audio.discord_mic_ws_connected
                    ? "bg-[#15803d]/35 text-[#86efac] border border-[#22c55e]/50"
                    : "bg-[#181a1f] text-[#7c8494] border border-[#2d323d]"
                }`}
              >
                {audio.discord_listen_ws_connected ? "VOICE LINKED" : "STANDBY"}
              </span>
            </div>

            <div className="flex flex-wrap items-center gap-4">
              <label className="flex items-center gap-2 cursor-pointer text-[#e2e5eb]">
                <input
                  type="checkbox"
                  checked={Boolean(cfg.send_mic_to_discord)}
                  onChange={(e) => setCfg({ send_mic_to_discord: e.target.checked })}
                  className="w-3.5 h-3.5 accent-[#22c55e]"
                />
                <span>
                  <b>Send Windows Mic → Discord</b>{" "}
                  <span className="text-[#86efac] text-[10px]">
                    {audio.discord_mic_ws_connected ? "(Connected ●)" : ""}
                  </span>
                </span>
              </label>

              <label className="flex items-center gap-2 cursor-pointer text-[#e2e5eb]">
                <input
                  type="checkbox"
                  checked={cfg.discord_listen_enabled !== false}
                  onChange={(e) => setCfg({ discord_listen_enabled: e.target.checked })}
                  className="w-3.5 h-3.5 accent-[#3b82f6]"
                />
                <span>
                  <b>Hear Discord Friends on Windows</b>{" "}
                  <span className="text-[#93c5fd] text-[10px]">
                    {audio.discord_listen_ws_connected ? "(Playing ●)" : ""}
                  </span>
                </span>
              </label>
            </div>

            <div className="grid grid-cols-2 gap-3">
              <label className="space-y-1">
                <span className="text-[11px] text-[#cbd2de]">Play Discord Voice On (Headphones)</span>
                <select
                  value={cfg.discord_listen_device || ""}
                  onChange={(e) => setCfg({ discord_listen_device: e.target.value })}
                  className="w-full studio-input px-2 py-1.5"
                >
                  <option value="">Default Windows Headphones / Speakers</option>
                  {audio.output_devices.map((d) => (
                    <option key={d} value={d}>{d}</option>
                  ))}
                </select>
              </label>

              <label className="space-y-1">
                <div className="flex justify-between text-[11px] text-[#cbd2de]">
                  <span>Discord Friends Volume (Your Ears)</span>
                  <span className="font-mono text-[#93c5fd]">{Math.round((cfg.discord_listen_gain ?? 1) * 100)}%</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={2}
                  step={0.05}
                  value={cfg.discord_listen_gain ?? 1}
                  onChange={(e) => setCfg({ discord_listen_gain: Number(e.target.value) })}
                  className="w-full"
                />
              </label>
            </div>

            <div className="space-y-1">
              <div className="flex justify-between text-[10px] font-mono text-[#9aa1ae]">
                <span>DISCORD VOICE INCOMING</span>
                <span>{(audio.discord_listen_rms_db ?? -90).toFixed(0)} dB</span>
              </div>
              <div className="h-1.5 bg-[#111317] overflow-hidden">
                <div
                  className="h-full bg-gradient-to-r from-[#16a34a] via-[#eab308] to-[#dc2626] transition-all duration-75"
                  style={{ width: `${cfg.discord_listen_muted ? 0 : dbPct(audio.discord_listen_rms_db ?? -90)}%` }}
                />
              </div>
            </div>

            {audio.discord_listen_error && (
              <div className="text-[11px] text-[#f87171]">{audio.discord_listen_error}</div>
            )}
          </div>

          <div className="text-[10px] text-[#8d96a6] px-1">
            All Audio Router toggles, Mic levels, Discord Voice I/O, Y-Splitter devices, and boost settings are saved automatically in %AppData%\FrameLink\settings.ini and restored on every launch.
          </div>
        </div>
      </div>
    </div>
  );
};
