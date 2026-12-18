import React, { useState } from "react";
import { CheckCircle2, Download, Film, HardDrive, Minimize2, Play, RefreshCw, Trash2, X } from "lucide-react";
import { api, fmtBytes, fmtDuration, serverUrl } from "../api";
import type { CompressionStatus, RecordingItem, StudioStatus } from "../types";

interface Props {
  recordings: RecordingItem[];
  compression?: CompressionStatus;
  storage?: StudioStatus["system"]["storage"];
  onRefresh: () => void;
  onToast: (msg: string) => void;
  onClose: () => void;
}

export const RecordingsModal: React.FC<Props> = ({
  recordings,
  compression,
  storage,
  onRefresh,
  onToast,
  onClose,
}) => {
  const [playing, setPlaying] = useState<string | null>(null);
  const [crf, setCrf] = useState(20);
  const [preset, setPreset] = useState("veryfast");
  const [container, setContainer] = useState<"mkv" | "mp4">("mkv");

  const startCompress = async (fn: string) => {
    try {
      await api.compressRecording(fn, { crf, preset, container });
      onToast(`Compressing ${fn} (x264 CRF ${crf})...`);
    } catch (err) {
      onToast(`Compress error: ${(err as Error).message}`);
    }
  };

  const del = async (fn: string) => {
    try {
      await api.deleteRecording(fn);
      if (playing === fn) setPlaying(null);
      onRefresh();
      onToast(`Deleted ${fn}`);
    } catch (err) {
      onToast(`Delete failed: ${(err as Error).message}`);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-xs flex items-center justify-center p-4">
      <div className="w-full max-w-5xl max-h-[88vh] bg-[#0e121b] border border-[#243047] rounded-xl shadow-2xl flex flex-col overflow-hidden">
        <div className="h-12 px-4 border-b border-[#1d2638] flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <Film className="w-4 h-4 text-sky-400" />
            <h2 className="text-sm font-semibold">Recordings Library & Offline x264 Compressor</h2>
          </div>
          <div className="flex items-center gap-3">
            {storage && (
              <div className={`flex items-center gap-1.5 text-xs ${storage.warning_level === "ok" ? "text-emerald-400" : "text-amber-400"}`}>
                <HardDrive className="w-3.5 h-3.5" />
                <span>{storage.free_gb.toFixed(1)} / {storage.total_gb.toFixed(1)} GB Free</span>
              </div>
            )}
            <button onClick={onRefresh} className="p-1.5 rounded hover:bg-[#1b2336] text-slate-300">
              <RefreshCw className="w-4 h-4" />
            </button>
            <button onClick={onClose} className="p-1.5 rounded hover:bg-[#1b2336] text-slate-400">
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-4 space-y-4">
          {playing && (
            <div className="bg-black rounded-lg border border-[#253149] overflow-hidden">
              <div className="px-3 py-1.5 bg-[#121724] flex items-center justify-between text-xs">
                <span className="font-mono text-sky-300">{playing}</span>
                <button onClick={() => setPlaying(null)} className="text-slate-400 hover:text-white">Close Player</button>
              </div>
              <video
                key={playing}
                src={serverUrl(`/api/recordings/${encodeURIComponent(playing)}/play`)}
                controls
                autoPlay
                className="w-full max-h-[340px] bg-black"
              />
            </div>
          )}

          {/* Offline Compressor Controls */}
          <div className="p-3 rounded-lg bg-[#121724] border border-[#1f293d] flex flex-wrap items-center justify-between gap-3 text-xs">
            <div className="flex flex-wrap items-center gap-2">
              <span className="font-semibold text-slate-200">x264 Preset:</span>
              {[
                ["Sharp (CRF 19)", 19, "veryfast"],
                ["Balanced (CRF 22)", 22, "veryfast"],
                ["Compact (CRF 25)", 25, "faster"],
                ["HQ Archive (CRF 20 med)", 20, "medium"],
              ].map(([lbl, c, p]) => {
                const active = crf === c && preset === p;
                return (
                  <button
                    key={String(lbl)}
                    onClick={() => { setCrf(Number(c)); setPreset(String(p)); }}
                    className={`px-2.5 py-1 rounded border ${
                      active ? "bg-sky-500/20 border-sky-400 text-sky-200" : "bg-[#161d2d] border-[#26324a] text-slate-400"
                    }`}
                  >
                    {lbl}
                  </button>
                );
              })}
            </div>
            <div className="flex items-center gap-1.5">
              {(["mkv", "mp4"] as const).map((ext) => (
                <button
                  key={ext}
                  onClick={() => setContainer(ext)}
                  className={`px-2 py-1 rounded border uppercase ${
                    container === ext ? "bg-sky-500/20 border-sky-400 text-sky-200" : "bg-[#161d2d] border-[#26324a] text-slate-400"
                  }`}
                >
                  {ext}
                </button>
              ))}
            </div>
          </div>

          {compression?.active && (
            <div className="p-3 rounded-lg bg-sky-950/40 border border-sky-500/40 space-y-2 text-xs">
              <div className="flex items-center justify-between">
                <span className="font-mono text-sky-200">
                  Compressing {compression.source_filename} → {compression.output_filename} ({compression.progress_pct.toFixed(1)}% · {compression.speed} · ETA {Math.round(compression.eta_sec)}s)
                </span>
                <button
                  onClick={() => api.cancelCompression()}
                  className="px-2.5 py-1 rounded bg-red-500/20 border border-red-400/50 text-red-300"
                >
                  Cancel
                </button>
              </div>
              <div className="h-2 rounded-full bg-[#0a0e17] overflow-hidden">
                <div className="h-full bg-sky-400 transition-all" style={{ width: `${compression.progress_pct}%` }} />
              </div>
            </div>
          )}

          {!compression?.active && compression?.last_completed && (
            <div className="p-3 rounded-lg bg-emerald-950/30 border border-emerald-500/40 flex flex-wrap items-center justify-between gap-2 text-xs">
              <div className="flex items-center gap-2 text-emerald-300">
                <CheckCircle2 className="w-4 h-4" />
                <span>
                  Compressed <b>{compression.last_completed.output_filename}</b> ({fmtBytes(compression.last_completed.output_size_bytes)} vs {fmtBytes(compression.last_completed.source_size_bytes)} — {compression.last_completed.saved_percent}% smaller)
                </span>
              </div>
              <div className="flex items-center gap-2">
                <button
                  onClick={() => setPlaying(compression.last_completed!.output_filename)}
                  className="px-2.5 py-1 rounded bg-sky-500/20 border border-sky-400/50 text-sky-200"
                >
                  Check Compressed
                </button>
                {recordings.some((r) => r.filename === compression.last_completed!.source_filename) && (
                  <button
                    onClick={() => del(compression.last_completed!.source_filename)}
                    className="px-2.5 py-1 rounded bg-red-500/20 border border-red-400/50 text-red-300"
                  >
                    Delete Original
                  </button>
                )}
              </div>
            </div>
          )}

          {/* Recordings List */}
          <div className="space-y-2">
            {recordings.length === 0 ? (
              <div className="text-center py-10 text-slate-500 text-xs">No recordings yet.</div>
            ) : (
              recordings.map((r) => (
                <div
                  key={r.filename}
                  className="px-3 py-2.5 rounded-lg bg-[#121724] border border-[#1f293d] flex flex-wrap items-center justify-between gap-2 text-xs"
                >
                  <div className="flex items-center gap-2.5 min-w-0">
                    <span className="font-mono text-slate-100 truncate">{r.filename}</span>
                    {r.codec && (
                      <span
                        className={`px-1.5 py-0.5 rounded text-[10px] font-semibold uppercase ${
                          r.codec === "mjpeg" ? "bg-amber-500/20 text-amber-300" : "bg-emerald-500/20 text-emerald-300"
                        }`}
                      >
                        {r.codec === "mjpeg" ? "RAW" : "H264"}
                      </span>
                    )}
                    <span className="text-slate-400 font-mono">
                      {r.duration_sec ? `${fmtDuration(r.duration_sec)} · ` : ""}
                      {fmtBytes(r.size_bytes)}
                    </span>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <button
                      onClick={() => setPlaying(r.filename)}
                      className="flex items-center gap-1 px-2.5 py-1 rounded bg-sky-500/20 border border-sky-400/40 text-sky-200 hover:bg-sky-500/30"
                    >
                      <Play className="w-3 h-3" /> Play
                    </button>
                    {!r.recording_active && !compression?.active && (
                      <button
                        onClick={() => startCompress(r.filename)}
                        className="flex items-center gap-1 px-2.5 py-1 rounded bg-indigo-500/20 border border-indigo-400/40 text-indigo-200 hover:bg-indigo-500/30"
                      >
                        <Minimize2 className="w-3 h-3" /> Compress
                      </button>
                    )}
                    <a
                      href={serverUrl(`/api/recordings/${encodeURIComponent(r.filename)}/download`)}
                      download={r.filename}
                      className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#182032] border border-[#2a3752] text-slate-200 hover:border-slate-400"
                    >
                      <Download className="w-3 h-3" /> Download
                    </a>
                    {!r.recording_active && (
                      <button
                        onClick={() => del(r.filename)}
                        className="p-1.5 rounded bg-red-950/50 border border-red-500/40 text-red-300 hover:bg-red-900/50"
                        title="Delete recording"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    )}
                  </div>
                </div>
              ))
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
