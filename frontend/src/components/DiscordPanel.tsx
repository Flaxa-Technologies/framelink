import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  Copy,
  ExternalLink,
  Headphones,
  MessageCircle,
  Mic,
  MicOff,
  Power,
  Radio,
  RefreshCw,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { api, getServerBase, localApi, type LocalAudioState } from "../api";
import type { StudioConfig, StudioStatus } from "../types";

interface Props {
  width: number;
  desktop: boolean;
  localAudio?: LocalAudioState;
  configAudio?: StudioConfig["audio"];
  statusAudio?: StudioStatus["audio"];
  onUpdateServerAudio: (patch: Record<string, unknown>) => void;
  onToast: (msg: string) => void;
  onClose: () => void;
}

export function resolveDiscordUrls(port: number, reloadNonce = 0): { phoneUrl: string; vncUrl: string } {
  const base = getServerBase();
  let host = window.location.hostname || "127.0.0.1";
  if (base) {
    try {
      host = new URL(base).hostname;
    } catch {
      const stripped = base.replace(/^https?:\/\//, "").split("/")[0];
      host = stripped.split(":")[0] || host;
    }
  }
  const phoneUrl = `http://${host}:${port}/`;
  const vncUrl = `http://${host}:${port}/vnc.html?autoconnect=true&resize=scale&reconnect=true&reconnect_delay=1500&show_dot=true&path=websockify&r=${reloadNonce}`;
  return { phoneUrl, vncUrl };
}

function dbToPct(db: number): number {
  return Math.max(0, Math.min(100, ((db + 65) / 65) * 100));
}

export const DiscordPanel: React.FC<Props> = ({
  width,
  desktop,
  localAudio,
  configAudio,
  statusAudio,
  onUpdateServerAudio,
  onToast,
  onClose,
}) => {
  const [portInput, setPortInput] = useState<string>(() => {
    try {
      return localStorage.getItem("fl_discord_port") || "8095";
    } catch {
      return "8095";
    }
  });
  const port = Math.max(1024, Math.min(65535, Number(portInput) || 8095));
  const [reloadNonce, setReloadNonce] = useState(0);
  const [checking, setChecking] = useState(true);
  const [running, setRunning] = useState(false);
  const [restarting, setRestarting] = useState(false);

  const { phoneUrl, vncUrl } = useMemo(() => resolveDiscordUrls(port, reloadNonce), [port, reloadNonce]);

  const checkStatus = useCallback(async () => {
    setChecking(true);
    try {
      const res = await api.discordStatus(port);
      setRunning(Boolean(res.running));
    } catch {
      setRunning(false);
    } finally {
      setChecking(false);
    }
  }, [port]);

  useEffect(() => {
    checkStatus();
  }, [checkStatus]);

  const handleSavePort = (val: string) => {
    setPortInput(val);
    const n = Number(val);
    if (Number.isFinite(n) && n >= 1024 && n <= 65535) {
      try {
        localStorage.setItem("fl_discord_port", String(Math.floor(n)));
      } catch {
        /* ignore */
      }
    }
  };

  const handleRestartContainer = async () => {
    setRestarting(true);
    try {
      await api.discordRestart();
      onToast("Remote Discord restarting on server...");
      window.setTimeout(() => {
        checkStatus().then(() => setReloadNonce((n) => n + 1));
        setRestarting(false);
      }, 3500);
    } catch (err) {
      setRestarting(false);
      onToast(`Restart failed: ${(err as Error).message}`);
    }
  };

  const handlePopOut = () => {
    if (desktop) {
      localApi
        .discordPopout(vncUrl)
        .then(() => {
          onToast("Opened Discord in separate low-RAM window");
          onClose(); // Unmount docked iframe so Discord isn't rendered twice!
        })
        .catch((e) => onToast(`Pop-out error: ${(e as Error).message}`));
    } else {
      window.open(vncUrl, "FrameLinkDiscord", "width=1080,height=680,menubar=no,toolbar=no");
      onClose();
    }
  };

  const copyPhoneUrl = () => {
    navigator.clipboard?.writeText(phoneUrl).then(
      () => onToast(`Copied ${phoneUrl}`),
      () => onToast(phoneUrl)
    );
  };

  const acfg = localAudio?.cfg;
  const micToDc = Boolean(acfg?.send_mic_to_discord);
  const dcMicMuted = Boolean(acfg?.discord_mic_muted);
  const listenOn = acfg?.discord_listen_enabled !== false;
  const listenMuted = Boolean(acfg?.discord_listen_muted);
  const listenGain = acfg?.discord_listen_gain ?? 1.0;
  const listenDb = localAudio?.discord_listen_rms_db ?? -90;

  const recIncludeDc = configAudio?.discord_enabled !== false;
  const recDcMuted = Boolean(configAudio?.discord_muted);

  return (
    <aside style={{ width }} className="shrink-0 dock-panel text-[11px] flex flex-col min-h-0">
      {/* Compact Native Dock Header */}
      <div className="dock-header">
        <span className="flex items-center gap-1.5 min-w-0">
          <MessageCircle className="w-3.5 h-3.5 text-[#818cf8] shrink-0" />
          <span className="truncate font-semibold">Discord</span>
          <span
            className={`w-1.5 h-1.5 rounded-full shrink-0 ${
              checking ? "bg-slate-400" : running ? "bg-emerald-400" : "bg-rose-400"
            }`}
            title={checking ? "Checking..." : running ? "Server Discord Running" : "Server Discord Offline"}
          />
        </span>
        <div className="flex items-center gap-0.5 shrink-0">
          <button
            type="button"
            onClick={handlePopOut}
            className="px-1.5 py-0.5 rounded-[2px] hover:bg-[#3a404d] text-[#93c5fd] flex items-center gap-1 text-[10px]"
            title="Open Discord in a separate lightweight window (closes this docked panel)"
          >
            <ExternalLink className="w-3 h-3" /> Pop Out
          </button>
          <button
            type="button"
            onClick={copyPhoneUrl}
            className="p-0.5 rounded-[2px] hover:bg-[#3a404d] text-[#9aa1ae] hover:text-white"
            title={`Copy Phone URL (${phoneUrl})`}
          >
            <Copy className="w-3 h-3" />
          </button>
          <button
            type="button"
            onClick={() => {
              checkStatus();
              setReloadNonce((n) => n + 1);
            }}
            className="p-0.5 rounded-[2px] hover:bg-[#3a404d] text-[#9aa1ae] hover:text-white"
            title="Reload Discord View"
          >
            <RefreshCw className="w-3 h-3" />
          </button>
          <button
            type="button"
            disabled={restarting}
            onClick={handleRestartContainer}
            className="p-0.5 rounded-[2px] hover:bg-[#3a404d] text-[#9aa1ae] hover:text-amber-300 disabled:opacity-40"
            title="Restart Server Discord Container"
          >
            <Power className="w-3 h-3" />
          </button>
          <button
            type="button"
            onClick={onClose}
            className="p-0.5 rounded-[2px] hover:bg-rose-500/30 text-[#9aa1ae] hover:text-rose-200"
            title="Close Panel (0% gaming PC load — Discord keeps running on server)"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Compact 2-Way Voice I/O Control Bar (Low-RAM Native Rust Audio) */}
      <div className="p-2 border-b border-[#14161a] bg-[#1b1e24] space-y-1.5 shrink-0">
        {desktop && localAudio && (
          <div className="flex flex-wrap items-center gap-1">
            <button
              type="button"
              onClick={() => localApi.setAudio({ send_mic_to_discord: !micToDc })}
              className={`flex-1 min-w-[105px] px-2 py-1 rounded-[3px] border text-[10px] font-medium flex items-center justify-center gap-1 transition ${
                micToDc
                  ? "bg-[#15803d]/35 border-[#22c55e] text-[#86efac]"
                  : "bg-[#232730] border-[#363d4b] text-[#aeb6c4] hover:text-white"
              }`}
              title="Send your Windows Microphone to Ubuntu Discord over LAN"
            >
              <Mic className="w-3 h-3" />
              {micToDc ? `Mic → DC${localAudio.discord_mic_ws_connected ? " ●" : ""}` : "Mic → DC: OFF"}
            </button>

            {micToDc && (
              <button
                type="button"
                onClick={() => localApi.setAudio({ discord_mic_muted: !dcMicMuted })}
                className={`px-2 py-1 rounded-[3px] border text-[10px] flex items-center gap-1 ${
                  dcMicMuted
                    ? "bg-[#991b1b] border-[#ef4444] text-white font-semibold"
                    : "bg-[#232730] border-[#363d4b] text-[#cfd5e0] hover:text-white"
                }`}
                title="Mute / Unmute your mic going to Discord only"
              >
                {dcMicMuted ? <MicOff className="w-3 h-3" /> : <Mic className="w-3 h-3" />}
              </button>
            )}

            <button
              type="button"
              onClick={() => localApi.setAudio({ discord_listen_enabled: !listenOn })}
              className={`flex-1 min-w-[105px] px-2 py-1 rounded-[3px] border text-[10px] font-medium flex items-center justify-center gap-1 transition ${
                listenOn
                  ? "bg-[#1d4ed8]/35 border-[#3b82f6] text-[#93c5fd]"
                  : "bg-[#232730] border-[#363d4b] text-[#aeb6c4] hover:text-white"
              }`}
              title="Play Discord friends' voice into your Windows headphones (native WASAPI, <1% CPU)"
            >
              <Headphones className="w-3 h-3" />
              {listenOn ? `Hear DC${localAudio.discord_listen_ws_connected ? " ●" : ""}` : "Hear DC: OFF"}
            </button>

            {listenOn && (
              <button
                type="button"
                onClick={() => localApi.setAudio({ discord_listen_muted: !listenMuted })}
                className={`px-2 py-1 rounded-[3px] border text-[10px] flex items-center gap-1 ${
                  listenMuted
                    ? "bg-[#991b1b] border-[#ef4444] text-white font-semibold"
                    : "bg-[#232730] border-[#363d4b] text-[#cfd5e0] hover:text-white"
                }`}
                title="Deafen / Mute Discord voice in your headphones"
              >
                {listenMuted ? <VolumeX className="w-3 h-3" /> : <Volume2 className="w-3 h-3" />}
              </button>
            )}
          </div>
        )}

        {desktop && localAudio && listenOn && (
          <div className="flex items-center gap-2 text-[10px] text-[#9aa1ae]">
            <span className="shrink-0">Headphones</span>
            <input
              type="range"
              min={0}
              max={2}
              step={0.05}
              value={listenGain}
              onChange={(e) => localApi.setAudio({ discord_listen_gain: Number(e.target.value) })}
              className="flex-1"
            />
            <span className="font-mono w-8 text-right">{Math.round(listenGain * 100)}%</span>
            <div className="w-12 h-1.5 bg-[#111317] overflow-hidden rounded-[1px]">
              <div
                className="h-full bg-gradient-to-r from-[#16a34a] via-[#eab308] to-[#dc2626] transition-all duration-75"
                style={{ width: `${listenMuted ? 0 : dbToPct(listenDb)}%` }}
              />
            </div>
          </div>
        )}

        {/* Recording / Stream Mix Toggle + Port */}
        <div className="flex items-center justify-between gap-2 text-[10px] pt-0.5">
          <button
            type="button"
            onClick={() =>
              onUpdateServerAudio(
                recIncludeDc ? { discord_muted: !recDcMuted } : { discord_enabled: true, discord_muted: false }
              )
            }
            className={`px-2 py-0.5 rounded-[2px] border flex items-center gap-1 ${
              recIncludeDc && !recDcMuted
                ? "bg-[#15803d]/30 border-[#22c55e]/70 text-[#86efac]"
                : "bg-[#232730] border-[#363d4b] text-[#9aa1ae]"
            }`}
            title="Include or mute Discord voice in your Ubuntu recordings & livestreams"
          >
            <Radio className="w-2.5 h-2.5" />
            {recIncludeDc && !recDcMuted
              ? `In Rec/Stream: ON${statusAudio?.discord_connected ? " ●" : ""}`
              : "In Rec/Stream: MUTED"}
          </button>

          <div className="flex items-center gap-1 text-[#7c8494]">
            <span>Port:</span>
            <input
              value={portInput}
              onChange={(e) => handleSavePort(e.target.value)}
              className="w-11 px-1 py-0.5 rounded bg-[#12151b] border border-[#2a303d] font-mono text-[10px] text-[#cfd5e0] text-center outline-none"
            />
          </div>
        </div>
      </div>

      {/* Live Remote Discord Viewport */}
      <div className="flex-1 min-h-0 bg-[#1e1f22] relative flex items-center justify-center">
        {running ? (
          <iframe
            key={vncUrl}
            src={vncUrl}
            title="FrameLink Remote Discord"
            allow="clipboard-read; clipboard-write"
            className="w-full h-full border-0 block"
          />
        ) : (
          <div className="p-4 text-center space-y-2.5 text-[11px]">
            <MessageCircle className="w-8 h-8 text-[#64748b] mx-auto" />
            <div className="font-semibold text-[#e6eaf0]">
              {checking ? "Connecting to Remote Discord..." : "Remote Discord Offline"}
            </div>
            <p className="text-[#9aa1ae] text-[10px]">
              Server port <span className="font-mono text-sky-300">{port}</span> is not responding.
            </p>
            <div className="flex justify-center gap-1.5">
              <button type="button" onClick={checkStatus} className="px-2.5 py-1 app-btn">
                Retry
              </button>
              <button
                type="button"
                disabled={restarting}
                onClick={handleRestartContainer}
                className="px-2.5 py-1 app-btn-primary disabled:opacity-50"
              >
                {restarting ? "Starting..." : "Restart on Server"}
              </button>
            </div>
          </div>
        )}
      </div>
    </aside>
  );
};
