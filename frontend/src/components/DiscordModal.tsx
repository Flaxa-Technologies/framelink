import React, { useCallback, useEffect, useMemo, useState } from "react";
import { Copy, Maximize2, MessageCircle, Minimize2, Power, RefreshCw, Smartphone, X } from "lucide-react";
import { api, getServerBase } from "../api";

interface Props {
  onToast: (msg: string) => void;
  onClose: () => void;
}

function resolveServerHost(): string {
  const base = getServerBase();
  if (base) {
    try {
      return new URL(base).hostname;
    } catch {
      const stripped = base.replace(/^https?:\/\//, "").split("/")[0];
      return stripped.split(":")[0] || window.location.hostname;
    }
  }
  return window.location.hostname || "127.0.0.1";
}

export const DiscordModal: React.FC<Props> = ({ onToast, onClose }) => {
  const [portInput, setPortInput] = useState<string>(() => {
    try {
      return localStorage.getItem("fl_discord_port") || "8095";
    } catch {
      return "8095";
    }
  });
  const port = Math.max(1024, Math.min(65535, Number(portInput) || 8095));
  const [maximized, setMaximized] = useState(false);
  const [reloadNonce, setReloadNonce] = useState(0);
  const [checking, setChecking] = useState(true);
  const [running, setRunning] = useState(false);
  const [restarting, setRestarting] = useState(false);

  const host = useMemo(() => resolveServerHost(), []);
  const phoneUrl = `http://${host}:${port}/`;
  const iframeUrl = `http://${host}:${port}/vnc.html?autoconnect=true&resize=scale&reconnect=true&reconnect_delay=1500&show_dot=true&path=websockify&r=${reloadNonce}`;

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

  const copyPhoneUrl = () => {
    navigator.clipboard?.writeText(phoneUrl).then(
      () => onToast(`Copied ${phoneUrl}`),
      () => onToast(phoneUrl)
    );
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-xs flex items-center justify-center p-3">
      <div
        className={`bg-[#14171d] border border-[#303746] rounded-xl shadow-2xl flex flex-col overflow-hidden transition-all ${
          maximized ? "w-[98vw] h-[95vh]" : "w-[1120px] max-w-[95vw] h-[720px] max-h-[90vh]"
        }`}
      >
        {/* Top Header */}
        <div className="h-11 px-3.5 border-b border-[#252933] bg-[#1c2028] flex items-center justify-between gap-2 shrink-0 text-xs">
          <div className="flex items-center gap-2 min-w-0">
            <MessageCircle className="w-4 h-4 text-[#818cf8] shrink-0" />
            <span className="font-semibold text-[#e6eaf0] truncate">Remote Discord (Server Hosted)</span>
            <span
              className={`px-1.5 py-0.5 rounded text-[10px] font-mono ${
                checking
                  ? "bg-[#252a35] text-[#9aa1ae]"
                  : running
                  ? "bg-emerald-500/20 text-emerald-300 border border-emerald-500/40"
                  : "bg-rose-500/20 text-rose-300 border border-rose-500/40"
              }`}
            >
              {checking ? "Checking..." : running ? "RUNNING" : "OFFLINE"}
            </span>
          </div>

          <div className="flex items-center gap-1.5 shrink-0">
            <div className="hidden sm:flex items-center gap-1 px-2 py-1 rounded bg-[#12151b] border border-[#2a303d] text-[10px] text-[#9aa1ae]">
              <Smartphone className="w-3 h-3 text-sky-400" />
              <span className="font-mono text-[#cfd5e0]">{phoneUrl}</span>
              <button
                type="button"
                onClick={copyPhoneUrl}
                className="ml-1 p-0.5 rounded hover:bg-[#252b38] text-[#9aa1ae] hover:text-white"
                title="Copy URL to open on your phone as a 2nd screen"
              >
                <Copy className="w-3 h-3" />
              </button>
            </div>

            <div className="flex items-center gap-1 px-1.5 py-0.5 rounded bg-[#12151b] border border-[#2a303d] text-[10px]">
              <span className="text-[#7c8494]">Port:</span>
              <input
                value={portInput}
                onChange={(e) => handleSavePort(e.target.value)}
                className="w-12 bg-transparent font-mono text-[#e2e5eb] outline-none text-center"
                title="Remote Discord HTTP port on capture server"
              />
            </div>

            <button
              type="button"
              onClick={() => {
                checkStatus();
                setReloadNonce((n) => n + 1);
              }}
              className="p-1.5 rounded hover:bg-[#2a303d] text-[#9aa1ae] hover:text-white"
              title="Reload Discord View"
            >
              <RefreshCw className="w-3.5 h-3.5" />
            </button>

            <button
              type="button"
              disabled={restarting}
              onClick={handleRestartContainer}
              className="p-1.5 rounded hover:bg-[#2a303d] text-[#9aa1ae] hover:text-amber-300 disabled:opacity-40"
              title="Restart Remote Discord on Server"
            >
              <Power className="w-3.5 h-3.5" />
            </button>

            <button
              type="button"
              onClick={() => setMaximized((v) => !v)}
              className="p-1.5 rounded hover:bg-[#2a303d] text-[#9aa1ae] hover:text-white"
              title={maximized ? "Restore Window Size" : "Maximize"}
            >
              {maximized ? <Minimize2 className="w-3.5 h-3.5" /> : <Maximize2 className="w-3.5 h-3.5" />}
            </button>

            <button
              type="button"
              onClick={onClose}
              className="p-1.5 rounded hover:bg-rose-500/20 text-[#9aa1ae] hover:text-rose-300"
              title="Close Viewer (Discord stays running on server with 0% gaming PC load)"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* Live Remote Discord Canvas */}
        <div className="flex-1 min-h-0 bg-[#1e1f22] relative flex items-center justify-center">
          {running ? (
            <iframe
              key={iframeUrl}
              src={iframeUrl}
              title="FrameLink Remote Discord"
              allow="clipboard-read; clipboard-write"
              className="w-full h-full border-0 block"
            />
          ) : (
            <div className="max-w-md text-center p-6 space-y-3 text-xs">
              <MessageCircle className="w-10 h-10 text-[#64748b] mx-auto" />
              <div className="text-sm font-semibold text-[#e6eaf0]">
                {checking ? "Connecting to Remote Discord..." : "Remote Discord Service Not Reachable"}
              </div>
              <p className="text-[#9aa1ae] leading-relaxed">
                Could not reach <span className="font-mono text-sky-300">{phoneUrl}</span> on your capture server.
                Make sure the <span className="font-mono text-slate-200">framelink-discord</span> container is running.
              </p>
              <div className="flex items-center justify-center gap-2 pt-1">
                <button
                  type="button"
                  onClick={checkStatus}
                  className="px-3 py-1.5 rounded bg-[#252a36] hover:bg-[#313847] text-slate-200 border border-[#3a4254]"
                >
                  Retry Connection
                </button>
                <button
                  type="button"
                  disabled={restarting}
                  onClick={handleRestartContainer}
                  className="px-3 py-1.5 rounded bg-[#2b5ea8] hover:bg-[#2563eb] text-white font-medium disabled:opacity-50"
                >
                  {restarting ? "Restarting..." : "Start / Restart on Server"}
                </button>
              </div>
            </div>
          )}
        </div>

        {/* Bottom Info Strip */}
        <div className="h-7 px-3.5 bg-[#181b21] border-t border-[#252933] flex items-center justify-between text-[10px] text-[#8d96a6] shrink-0">
          <span>
            Closing this window stops the viewer completely — Discord stays signed in &amp; running on your capture server with <b>0% gaming PC load</b>.
          </span>
          <span className="text-[#818cf8] font-medium">Tip: Scan QR code with your phone to log in quickly</span>
        </div>
      </div>
    </div>
  );
};
