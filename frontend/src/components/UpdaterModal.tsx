import React from "react";
import { CheckCircle2, Download, Loader2, RefreshCw, X } from "lucide-react";
import { fmtBytes, localApi, type LocalUpdaterState } from "../api";

interface Props {
  updater: LocalUpdaterState;
  onClose: () => void;
}

export const UpdaterModal: React.FC<Props> = ({ updater, onClose }) => {
  const pct =
    updater.total_bytes > 0 ? Math.min(100, Math.round((updater.bytes_done / updater.total_bytes) * 100)) : 0;

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-md studio-panel border rounded-2xl shadow-2xl overflow-hidden">
        <div className="h-12 px-5 border-b border-white/[0.07] flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Download className="w-4 h-4 text-sky-400" />
            <h2 className="text-sm font-semibold">FrameLink Updates</h2>
          </div>
          <button onClick={onClose} className="p-1.5 rounded-lg hover:bg-white/[0.08] text-slate-400">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-4 text-xs">
          <div className="flex items-center justify-between text-slate-400">
            <span>Installed Version</span>
            <span className="font-mono text-white font-semibold">v{updater.version}</span>
          </div>

          {updater.checking && (
            <div className="flex items-center gap-2 text-sky-300">
              <Loader2 className="w-4 h-4 animate-spin" />
              <span>Checking GitHub Releases...</span>
            </div>
          )}

          {updater.downloading && (
            <div className="space-y-2">
              <div className="flex justify-between text-sky-300">
                <span>Downloading update...</span>
                <span className="font-mono">
                  {fmtBytes(updater.bytes_done)} / {fmtBytes(updater.total_bytes)} ({pct}%)
                </span>
              </div>
              <div className="h-2 rounded-full bg-black/50 overflow-hidden">
                <div className="h-full bg-sky-400 transition-all" style={{ width: `${pct}%` }} />
              </div>
            </div>
          )}

          {!updater.checking && !updater.downloading && updater.available && (
            <div className="p-4 rounded-xl bg-emerald-500/10 border border-emerald-400/40 space-y-3">
              <div className="font-semibold text-sm text-emerald-300">
                Update v{updater.available.version} Available
              </div>
              {updater.available.notes && (
                <div className="max-h-36 overflow-y-auto text-slate-300 whitespace-pre-wrap text-[11px] bg-black/30 p-2.5 rounded-lg">
                  {updater.available.notes}
                </div>
              )}
              <button
                onClick={() => localApi.applyUpdate()}
                className="w-full py-2.5 rounded-lg bg-emerald-500 hover:bg-emerald-400 text-slate-950 font-semibold flex items-center justify-center gap-2"
              >
                <Download className="w-4 h-4" /> Download &amp; Update Automatically
              </button>
            </div>
          )}

          {!updater.checking && !updater.downloading && !updater.available && (
            <div className="space-y-3">
              {updater.up_to_date && (
                <div className="flex items-center gap-2 text-emerald-400">
                  <CheckCircle2 className="w-4 h-4" />
                  <span>FrameLink v{updater.version} is up to date.</span>
                </div>
              )}
              {updater.error && (
                <div className="p-2.5 rounded-lg bg-rose-500/15 border border-rose-400/40 text-rose-200">
                  {updater.error}
                </div>
              )}
              <button
                onClick={() => localApi.checkUpdate()}
                className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-white/[0.06] hover:bg-white/[0.1] border border-white/[0.1] text-slate-200"
              >
                <RefreshCw className="w-3.5 h-3.5" /> Check for Updates
              </button>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
