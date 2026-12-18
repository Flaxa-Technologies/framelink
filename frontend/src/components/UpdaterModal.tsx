import React, { useEffect, useRef, useState } from "react";
import { CheckCircle2, Download, Loader2, Monitor, RefreshCw, Server, X } from "lucide-react";
import { api, fmtBytes, localApi, type LocalUpdaterState, type ServerUpdateState } from "../api";

interface Props {
  desktop: boolean;
  serverConnected: boolean;
  updater: LocalUpdaterState | null;
  onClose: () => void;
}

export const UpdaterModal: React.FC<Props> = ({ desktop, serverConnected, updater, onClose }) => {
  const [srv, setSrv] = useState<ServerUpdateState | null>(null);
  const [srvReqErr, setSrvReqErr] = useState<string | null>(null);
  const [reconnecting, setReconnecting] = useState(false);
  const reconnectingRef = useRef(false);

  useEffect(() => {
    reconnectingRef.current = reconnecting;
  }, [reconnecting]);

  useEffect(() => {
    let alive = true;
    if (serverConnected) {
      api.checkServerUpdate()
        .then((st) => alive && setSrv(st))
        .catch((e) => alive && setSrvReqErr((e as Error).message));
    }
    const id = window.setInterval(async () => {
      if (!alive || (!serverConnected && !reconnectingRef.current)) return;
      try {
        const st = await api.getServerUpdateStatus();
        if (!alive) return;
        setSrv(st);
        setSrvReqErr(null);
        if (reconnectingRef.current && !st.restarting && !st.updating) {
          setReconnecting(false);
        }
      } catch {
        if (alive && reconnectingRef.current) {
          setReconnecting(true);
        }
      }
    }, 900);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, [serverConnected]);

  const pct =
    updater && updater.total_bytes > 0
      ? Math.min(100, Math.round((updater.bytes_done / updater.total_bytes) * 100))
      : 0;

  const checkBoth = () => {
    if (desktop) localApi.checkUpdate().catch(() => {});
    if (serverConnected) {
      setSrvReqErr(null);
      api.checkServerUpdate().then(setSrv).catch((e) => setSrvReqErr((e as Error).message));
    }
  };

  const triggerUbuntuUpdate = async () => {
    setSrvReqErr(null);
    try {
      const st = await api.applyServerUpdate(false);
      setSrv(st);
      setReconnecting(true);
    } catch (e) {
      setSrvReqErr((e as Error).message);
    }
  };

  return (
    <div
      onContextMenu={(e) => e.preventDefault()}
      className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-4"
    >
      <div className="w-full max-w-2xl max-h-[85vh] studio-panel border rounded-[4px] shadow-2xl flex flex-col overflow-hidden text-[12px]">
        {/* Crisp Native Titlebar */}
        <div className="h-9 px-3 bg-[#2a2e36] border-b border-[#14161a] flex items-center justify-between shrink-0">
          <div className="flex items-center gap-2 font-semibold text-[#e2e5eb]">
            <Download className="w-4 h-4 text-[#60a5fa]" />
            <span>FrameLink Software Updates</span>
          </div>
          <div className="flex items-center gap-1.5">
            <button onClick={checkBoth} className="px-2.5 py-0.5 text-[11px] app-btn flex items-center gap-1">
              <RefreshCw className="w-3 h-3" /> Check All
            </button>
            <button onClick={onClose} className="p-1 rounded-[2px] hover:bg-[#383e4b] text-[#9aa1ae]">
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* Clean Two-Section Body */}
        <div className="flex-1 overflow-y-auto p-4 space-y-3.5">
          {/* Section 1: Windows Client */}
          {desktop && updater && (
            <div className="p-3.5 rounded-[3px] studio-card space-y-3">
              <div className="flex items-center justify-between border-b border-[#2b303b] pb-2">
                <div className="flex items-center gap-2 font-semibold text-[#e2e5eb]">
                  <Monitor className="w-4 h-4 text-[#60a5fa]" />
                  <span>Windows Desktop Client</span>
                </div>
                <span className="font-mono text-[11px] px-2 py-0.5 rounded-[2px] bg-[#14161b] border border-[#323742] text-[#cbd2de]">
                  v{updater.version}
                </span>
              </div>

              {updater.checking && (
                <div className="flex items-center gap-2 text-[#93c5fd] text-[11px]">
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  <span>Checking GitHub Releases...</span>
                </div>
              )}

              {updater.downloading && (
                <div className="space-y-1.5">
                  <div className="flex items-center justify-between text-[11px] text-[#93c5fd]">
                    <span>Downloading FrameLinkSetup.exe...</span>
                    <span className="font-mono">
                      {fmtBytes(updater.bytes_done)} / {fmtBytes(updater.total_bytes)} ({pct}%)
                    </span>
                  </div>
                  <div className="h-2 bg-[#111317] border border-[#2d323d] overflow-hidden">
                    <div className="h-full bg-[#3b82f6] transition-all" style={{ width: `${pct}%` }} />
                  </div>
                </div>
              )}

              {!updater.checking && !updater.downloading && updater.available && (
                <div className="space-y-2.5">
                  <div className="flex items-center justify-between">
                    <span className="font-semibold text-[#86efac]">
                      Update v{updater.available.version} Ready ({fmtBytes(updater.available.exe_size_bytes)})
                    </span>
                    <button
                      onClick={() => localApi.applyUpdate()}
                      className="px-3.5 py-1.5 rounded-[3px] bg-[#16a34a] hover:bg-[#15803d] border border-[#22c55e] text-white font-semibold flex items-center gap-1.5 text-[11px]"
                    >
                      <Download className="w-3.5 h-3.5" /> Update Windows App Now
                    </button>
                  </div>
                  {updater.available.notes && (
                    <div className="max-h-28 overflow-y-auto p-2.5 rounded-[2px] bg-[#14161b] border border-[#2d323d] text-[11px] text-[#cbd2de] whitespace-pre-wrap leading-relaxed">
                      {updater.available.notes}
                    </div>
                  )}
                </div>
              )}

              {!updater.checking && !updater.downloading && !updater.available && (
                <div className="space-y-2">
                  {updater.error && (
                    <div className="p-2.5 rounded-[2px] bg-[#7f1d1d]/35 border border-[#dc2626]/60 text-rose-200 text-[11px] break-words">
                      {updater.error}
                    </div>
                  )}
                  <div className="flex items-center justify-between">
                    <span className="flex items-center gap-1.5 text-[11px] text-[#4ade80]">
                      {updater.up_to_date ? (
                        <>
                          <CheckCircle2 className="w-3.5 h-3.5" /> Windows client is up to date
                        </>
                      ) : (
                        <span className="text-[#9aa1ae]">Click Check to look for new releases</span>
                      )}
                    </span>
                    <button
                      onClick={() => localApi.checkUpdate()}
                      className="px-2.5 py-1 app-btn text-[11px] flex items-center gap-1"
                    >
                      <RefreshCw className="w-3 h-3" /> Check Windows
                    </button>
                  </div>
                </div>
              )}
            </div>
          )}

          {/* Section 2: Ubuntu / Linux Capture Server */}
          <div className="p-3.5 rounded-[3px] studio-card space-y-3">
            <div className="flex items-center justify-between border-b border-[#2b303b] pb-2">
              <div className="flex items-center gap-2 font-semibold text-[#e2e5eb]">
                <Server className="w-4 h-4 text-[#4ade80]" />
                <span>Ubuntu / Linux Capture Server</span>
              </div>
              <span className="font-mono text-[11px] px-2 py-0.5 rounded-[2px] bg-[#14161b] border border-[#323742] text-[#cbd2de]">
                {srv?.current_version ? `v${srv.current_version}` : serverConnected ? "Connected" : "Offline"}
              </span>
            </div>

            {!serverConnected && !reconnecting ? (
              <div className="text-[11px] text-[#9aa1ae]">
                Connect to your Ubuntu server to check or install Linux updates remotely.
              </div>
            ) : (
              <div className="space-y-2.5">
                {reconnecting && (
                  <div className="p-2.5 rounded-[2px] bg-[#1e3a8a]/30 border border-[#3b82f6]/50 text-[#bfdbfe] text-[11px] flex items-center gap-2">
                    <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" />
                    <span>Ubuntu server is restarting with the new update — auto-reconnecting...</span>
                  </div>
                )}

                {srv?.checking && (
                  <div className="flex items-center gap-2 text-[#93c5fd] text-[11px]">
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    <span>Checking latest Ubuntu server release...</span>
                  </div>
                )}

                {srv?.updating && (
                  <div className="flex items-center gap-2 text-[#93c5fd] text-[11px]">
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    <span>{srv.status_msg || "Updating Ubuntu server..."}</span>
                  </div>
                )}

                {srv?.logs && srv.logs.length > 0 && (
                  <div className="max-h-28 overflow-y-auto p-2 rounded-[2px] bg-[#111317] border border-[#2d323d] font-mono text-[10px] text-[#cbd2de] space-y-0.5">
                    {srv.logs.map((line, i) => (
                      <div key={i}>{line}</div>
                    ))}
                  </div>
                )}

                {(srvReqErr || srv?.error) && (
                  <div className="p-2.5 rounded-[2px] bg-[#7f1d1d]/35 border border-[#dc2626]/60 text-rose-200 text-[11px] break-words">
                    {srvReqErr || srv?.error}
                  </div>
                )}

                {srv && !srv.checking && !srv.updating && !reconnecting && (
                  srv.update_available ? (
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="text-[11px] text-[#86efac] font-semibold">
                        Ubuntu Server v{srv.latest_version} Available (keeps recordings &amp; settings)
                      </div>
                      <button
                        onClick={triggerUbuntuUpdate}
                        className="px-3.5 py-1.5 rounded-[3px] bg-[#16a34a] hover:bg-[#15803d] border border-[#22c55e] text-white font-semibold flex items-center gap-1.5 text-[11px]"
                      >
                        <Download className="w-3.5 h-3.5" /> Update Ubuntu Server
                      </button>
                    </div>
                  ) : (
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="flex items-center gap-1.5 text-[11px] text-[#4ade80]">
                        <CheckCircle2 className="w-3.5 h-3.5" /> Ubuntu server v{srv.current_version} is up to date
                      </span>
                      <div className="flex items-center gap-1.5">
                        <button
                          onClick={() => api.checkServerUpdate().then(setSrv).catch((e) => setSrvReqErr((e as Error).message))}
                          className="px-2.5 py-1 app-btn text-[11px] flex items-center gap-1"
                        >
                          <RefreshCw className="w-3 h-3" /> Check Ubuntu
                        </button>
                        <button
                          onClick={triggerUbuntuUpdate}
                          className="px-2.5 py-1 app-btn text-[11px]"
                        >
                          Force Pull &amp; Restart
                        </button>
                      </div>
                    </div>
                  )
                )}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
