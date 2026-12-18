import React, { useEffect, useState } from "react";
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

  const pollServer = async () => {
    if (!serverConnected && !reconnecting) return;
    try {
      const st = await api.getServerUpdateStatus();
      setSrv(st);
      setSrvReqErr(null);
      if (reconnecting && !st.restarting && !st.updating) {
        setReconnecting(false);
      }
    } catch {
      if (srv?.restarting || srv?.updating || reconnecting) {
        setReconnecting(true);
      }
    }
  };

  useEffect(() => {
    if (serverConnected) {
      api.checkServerUpdate().then(setSrv).catch((e) => setSrvReqErr((e as Error).message));
    }
    const id = window.setInterval(pollServer, 800);
    return () => window.clearInterval(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [serverConnected]);

  const pct =
    updater && updater.total_bytes > 0
      ? Math.min(100, Math.round((updater.bytes_done / updater.total_bytes) * 100))
      : 0;

  const checkAll = () => {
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
      className="fixed inset-0 z-50 bg-black/70 flex items-center justify-center p-4"
    >
      <div className="w-full max-w-xl max-h-[86vh] studio-panel border rounded-[4px] shadow-2xl flex flex-col overflow-hidden text-[12px]">
        <div className="h-9 px-3 bg-[#2a2e36] border-b border-[#14161a] flex items-center justify-between shrink-0">
          <div className="flex items-center gap-2 font-semibold text-[#e2e5eb]">
            <Download className="w-4 h-4 text-[#60a5fa]" />
            <span>FrameLink Updates (Windows Client &amp; Ubuntu Server)</span>
          </div>
          <div className="flex items-center gap-1.5">
            <button onClick={checkAll} className="px-2 py-0.5 text-[11px] app-btn flex items-center gap-1">
              <RefreshCw className="w-3 h-3" /> Check Both
            </button>
            <button onClick={onClose} className="p-1 rounded-[2px] hover:bg-[#383e4b] text-[#9aa1ae]">
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-4 space-y-4">
          {/* 1. Windows Client Updater */}
          {desktop && updater && (
            <div className="p-3.5 rounded-[3px] studio-card space-y-3">
              <div className="flex items-center justify-between">
                <span className="font-semibold text-[#e2e5eb] flex items-center gap-1.5">
                  <Monitor className="w-4 h-4 text-[#60a5fa]" /> Windows Desktop App
                </span>
                <span className="font-mono text-[11px] px-2 py-0.5 rounded-[2px] bg-[#14161b] border border-[#323742] text-[#cbd2de]">
                  Installed: v{updater.version}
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
                  <div className="flex justify-between text-[#93c5fd] text-[11px]">
                    <span>Downloading FrameLinkSetup.exe...</span>
                    <span className="font-mono">
                      {fmtBytes(updater.bytes_done)} / {fmtBytes(updater.total_bytes)} ({pct}%)
                    </span>
                  </div>
                  <div className="h-2 rounded-[2px] bg-[#111317] overflow-hidden border border-[#2d323d]">
                    <div className="h-full bg-[#3b82f6] transition-all" style={{ width: `${pct}%` }} />
                  </div>
                </div>
              )}

              {!updater.checking && !updater.downloading && updater.available && (
                <div className="p-3 rounded-[3px] bg-[#14532d]/25 border border-[#22c55e]/50 space-y-2.5">
                  <div className="font-semibold text-[#86efac]">
                    Windows Update v{updater.available.version} Available
                  </div>
                  {updater.available.notes && (
                    <div className="max-h-28 overflow-y-auto text-[#cbd2de] whitespace-pre-wrap text-[11px] bg-[#14161b] border border-[#2d323d] p-2 rounded-[2px]">
                      {updater.available.notes}
                    </div>
                  )}
                  <button
                    onClick={() => localApi.applyUpdate()}
                    className="w-full py-2 rounded-[3px] bg-[#16a34a] hover:bg-[#15803d] border border-[#22c55e] text-white font-semibold flex items-center justify-center gap-1.5"
                  >
                    <Download className="w-3.5 h-3.5" /> Download &amp; Update Windows App
                  </button>
                </div>
              )}

              {!updater.checking && !updater.downloading && !updater.available && (
                <div className="space-y-2">
                  {updater.up_to_date && (
                    <div className="flex items-center gap-1.5 text-[#4ade80] text-[11px]">
                      <CheckCircle2 className="w-3.5 h-3.5" />
                      <span>Windows client v{updater.version} is up to date.</span>
                    </div>
                  )}
                  {updater.error && (
                    <div className="p-2 rounded-[2px] bg-[#7f1d1d]/35 border border-[#dc2626]/60 text-rose-200 text-[11px]">
                      {updater.error}
                    </div>
                  )}
                  <button
                    onClick={() => localApi.checkUpdate()}
                    className="px-3 py-1.5 app-btn text-[11px] flex items-center gap-1.5"
                  >
                    <RefreshCw className="w-3 h-3" /> Check Windows App
                  </button>
                </div>
              )}
            </div>
          )}

          {/* 2. Ubuntu / Linux Server Updater */}
          <div className="p-3.5 rounded-[3px] studio-card space-y-3">
            <div className="flex items-center justify-between">
              <span className="font-semibold text-[#e2e5eb] flex items-center gap-1.5">
                <Server className="w-4 h-4 text-[#4ade80]" /> Ubuntu / Linux Capture Server
              </span>
              <span className="font-mono text-[11px] px-2 py-0.5 rounded-[2px] bg-[#14161b] border border-[#323742] text-[#cbd2de]">
                {srv?.current_version ? `Running: v${srv.current_version}` : serverConnected ? "Connected" : "Not Connected"}
              </span>
            </div>

            {!serverConnected && !reconnecting ? (
              <div className="text-[11px] text-[#9aa1ae]">
                Connect to your Ubuntu FrameLink server first to check or install Linux server updates.
              </div>
            ) : (
              <>
                {reconnecting && (
                  <div className="p-2.5 rounded-[2px] bg-[#1e3a8a]/30 border border-[#3b82f6]/50 text-[#bfdbfe] text-[11px] flex items-center gap-2">
                    <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" />
                    <span>Ubuntu server is updating &amp; restarting via systemd (auto-reconnecting)...</span>
                  </div>
                )}

                {srv?.checking && (
                  <div className="flex items-center gap-2 text-[#93c5fd] text-[11px]">
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    <span>Checking latest FrameLink server release on GitHub...</span>
                  </div>
                )}

                {srv?.updating && (
                  <div className="space-y-1.5">
                    <div className="flex items-center gap-2 text-[#93c5fd] text-[11px]">
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      <span>{srv.status_msg || "Updating Ubuntu server..."}</span>
                    </div>
                  </div>
                )}

                {srv?.logs && srv.logs.length > 0 && (
                  <div className="max-h-32 overflow-y-auto p-2 rounded-[2px] bg-[#111317] border border-[#2d323d] font-mono text-[10px] text-[#cbd2de] space-y-0.5">
                    {srv.logs.map((line, i) => (
                      <div key={i}>{line}</div>
                    ))}
                  </div>
                )}

                {(srv?.error || srvReqErr) && (
                  <div className="p-2 rounded-[2px] bg-[#7f1d1d]/35 border border-[#dc2626]/60 text-rose-200 text-[11px]">
                    {srvReqErr || srv?.error}
                  </div>
                )}

                {srv && !srv.checking && !srv.updating && !reconnecting && (
                  <div className="space-y-2.5">
                    {srv.update_available ? (
                      <div className="p-3 rounded-[3px] bg-[#14532d]/25 border border-[#22c55e]/50 space-y-2">
                        <div className="font-semibold text-[#86efac]">
                          Ubuntu Server Update v{srv.latest_version} Available
                        </div>
                        <p className="text-[11px] text-[#cbd2de]">
                          Pulls latest FrameLink code from GitHub, syncs Python packages, and automatically restarts the Ubuntu systemd service (keeps all recordings &amp; settings).
                        </p>
                        <button
                          onClick={triggerUbuntuUpdate}
                          className="w-full py-2 rounded-[3px] bg-[#16a34a] hover:bg-[#15803d] border border-[#22c55e] text-white font-semibold flex items-center justify-center gap-1.5"
                        >
                          <Download className="w-3.5 h-3.5" /> Update Ubuntu Server to v{srv.latest_version}
                        </button>
                      </div>
                    ) : (
                      <div className="flex items-center justify-between gap-2 flex-wrap">
                        <div className="flex items-center gap-1.5 text-[#4ade80] text-[11px]">
                          <CheckCircle2 className="w-3.5 h-3.5" />
                          <span>Ubuntu Server v{srv.current_version} is up to date.</span>
                        </div>
                        <div className="flex items-center gap-1.5">
                          <button
                            onClick={() => api.checkServerUpdate().then(setSrv).catch((e) => setSrvReqErr((e as Error).message))}
                            className="px-2.5 py-1 app-btn text-[11px] flex items-center gap-1"
                          >
                            <RefreshCw className="w-3 h-3" /> Check
                          </button>
                          <button
                            onClick={triggerUbuntuUpdate}
                            className="px-2.5 py-1 app-btn text-[11px]"
                            title="Force pull latest main branch and restart Ubuntu server"
                          >
                            Force Pull &amp; Restart
                          </button>
                        </div>
                      </div>
                    )}
                  </div>
                )}
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
