import React, { useEffect, useRef, useState } from "react";
import {
  CheckCircle2,
  Cpu,
  Download,
  Film,
  FolderOpen,
  HardDrive,
  Loader2,
  Maximize,
  Minimize2,
  Pause,
  Play,
  RefreshCw,
  RotateCcw,
  RotateCw,
  Trash2,
  Volume2,
  VolumeX,
  X,
  Zap,
} from "lucide-react";
import { api, fmtBytes, fmtDuration, localApi, serverUrl, type LocalMediaState } from "../api";
import type { CompressionStatus, RecordingItem, StudioStatus } from "../types";

interface Props {
  desktop: boolean;
  recordings: RecordingItem[];
  compression?: CompressionStatus;
  media?: LocalMediaState;
  storage?: StudioStatus["system"]["storage"];
  onRefresh: () => void;
  onToast: (msg: string) => void;
  onClose: () => void;
}

export const RecordingsModal: React.FC<Props> = ({
  desktop,
  recordings,
  compression,
  media,
  storage,
  onRefresh,
  onToast,
  onClose,
}) => {
  // YouTube-style seekable streaming player state
  const videoRef = useRef<HTMLVideoElement>(null);
  const [playing, setPlaying] = useState<string | null>(null);
  const [totalDur, setTotalDur] = useState(0);
  const [seekOffset, setSeekOffset] = useState(0);
  const [vidTime, setVidTime] = useState(0);
  const [isPaused, setIsPaused] = useState(false);
  const [buffering, setBuffering] = useState(false);
  const [volume, setVolume] = useState(1);
  const [muted, setMuted] = useState(false);
  const [rate, setRate] = useState(1);
  const [hoverTime, setHoverTime] = useState<number | null>(null);

  // Compression settings (shared by Windows GPU/CPU compressor + Ubuntu fallback)
  const [crf, setCrf] = useState(21);
  const [preset, setPreset] = useState("veryfast");
  const [container, setContainer] = useState<"mp4" | "mkv">("mp4");
  const [winEncoder, setWinEncoder] = useState("auto");
  const [deleteRawAfter, setDeleteRawAfter] = useState(false);

  const openPlayer = (rec: RecordingItem) => {
    setPlaying(rec.filename);
    setSeekOffset(0);
    setVidTime(0);
    setIsPaused(false);
    setBuffering(true);
    setTotalDur(rec.duration_sec || 0);
    api.probeRecording(rec.filename)
      .then((p) => {
        const d = Number(p.duration_sec || 0);
        if (d > 0) setTotalDur(d);
      })
      .catch(() => {});
  };

  const seekTo = (targetSec: number) => {
    const clamped = Math.max(0, totalDur > 0 ? Math.min(totalDur - 0.5, targetSec) : targetSec);
    setSeekOffset(clamped);
    setVidTime(0);
    setBuffering(true);
    setIsPaused(false);
  };

  useEffect(() => {
    const v = videoRef.current;
    if (!v) return;
    v.volume = volume;
    v.muted = muted;
    v.playbackRate = rate;
  }, [volume, muted, rate, playing, seekOffset]);

  const currentTotalSec = seekOffset + vidTime;
  const effectiveDuration = Math.max(totalDur, currentTotalSec, 1);
  const progressPct = Math.min(100, (currentTotalSec / effectiveDuration) * 100);

  const togglePlayPause = () => {
    const v = videoRef.current;
    if (!v) return;
    if (v.paused) {
      v.play().catch(() => {});
      setIsPaused(false);
    } else {
      v.pause();
      setIsPaused(true);
    }
  };

  const startUbuntuCompress = async (fn: string) => {
    try {
      await api.compressRecording(fn, { crf, preset, container });
      onToast(`Compressing ${fn} on Ubuntu (x264 CRF ${crf})...`);
    } catch (err) {
      onToast(`Compress error: ${(err as Error).message}`);
    }
  };

  const startWinDownload = async (fn: string, autoCompress: boolean) => {
    try {
      await localApi.mediaDownload({
        filename: fn,
        auto_compress: autoCompress,
        encoder: winEncoder,
        crf,
        container,
        delete_raw: deleteRawAfter,
      });
      onToast(
        autoCompress
          ? `Resumable download + Windows GPU/CPU compress started for ${fn}`
          : `Resumable download started for ${fn}`
      );
    } catch (err) {
      onToast(`Download error: ${(err as Error).message}`);
    }
  };

  const pickAndCompressLocalFile = async () => {
    try {
      const picked = await localApi.mediaPickFile();
      if (!picked.path) return;
      await localApi.mediaCompress({
        source_path: picked.path,
        encoder: winEncoder,
        crf,
        container,
        delete_raw: deleteRawAfter,
      });
      onToast("Started Windows local video compression");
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

  const dl = media?.download;
  const dlPct = dl && dl.total_bytes > 0 ? Math.min(100, (dl.bytes_done / dl.total_bytes) * 100) : 0;
  const winComp = media?.compress;

  return (
    <div
      onContextMenu={(e) => e.preventDefault()}
      className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-4"
    >
      <div className="w-full max-w-6xl max-h-[90vh] studio-panel border rounded-[4px] shadow-2xl flex flex-col overflow-hidden text-[12px]">
        {/* Header */}
        <div className="h-9 px-3 bg-[#2a2e36] border-b border-[#14161a] flex items-center justify-between shrink-0">
          <div className="flex items-center gap-2 font-semibold text-[#e2e5eb]">
            <Film className="w-4 h-4 text-[#60a5fa]" />
            <span>Recordings Library, Seekable Player &amp; Windows GPU Compressor</span>
          </div>
          <div className="flex items-center gap-2.5">
            {storage && (
              <div className={`flex items-center gap-1 text-[11px] font-mono ${storage.warning_level === "ok" ? "text-[#4ade80]" : "text-amber-400"}`}>
                <HardDrive className="w-3.5 h-3.5" />
                <span>Ubuntu: {storage.free_gb.toFixed(1)} / {storage.total_gb.toFixed(1)} GB Free</span>
              </div>
            )}
            <button onClick={onRefresh} className="p-1 app-btn" title="Refresh list">
              <RefreshCw className="w-3.5 h-3.5" />
            </button>
            <button onClick={onClose} className="p-1 rounded-[2px] hover:bg-[#383e4b] text-[#9aa1ae]">
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-3.5 space-y-3">
          {/* 1. YouTube-Style Seekable Video Player */}
          {playing && (
            <div className="bg-[#0b0c10] rounded-[3px] border border-[#343944] overflow-hidden">
              <div className="px-2.5 py-1 bg-[#22252b] border-b border-[#14161a] flex items-center justify-between text-[11px]">
                <span className="font-mono text-[#93c5fd] truncate">{playing}</span>
                <div className="flex items-center gap-2">
                  {buffering && (
                    <span className="flex items-center gap-1 text-amber-300">
                      <Loader2 className="w-3 h-3 animate-spin" /> Buffering...
                    </span>
                  )}
                  <button onClick={() => setPlaying(null)} className="px-2 py-0.5 app-btn text-[10px]">
                    Close Player
                  </button>
                </div>
              </div>

              <div className="relative bg-black flex items-center justify-center">
                <video
                  ref={videoRef}
                  key={`${playing}@${seekOffset.toFixed(2)}`}
                  src={serverUrl(`/api/recordings/${encodeURIComponent(playing)}/play?t=${seekOffset.toFixed(2)}`)}
                  autoPlay
                  playsInline
                  onClick={togglePlayPause}
                  onTimeUpdate={(e) => setVidTime(e.currentTarget.currentTime)}
                  onCanPlay={() => setBuffering(false)}
                  onWaiting={() => setBuffering(true)}
                  onPlaying={() => { setBuffering(false); setIsPaused(false); }}
                  onPause={() => setIsPaused(true)}
                  onLoadedMetadata={(e) => {
                    const d = e.currentTarget.duration;
                    if (Number.isFinite(d) && d > totalDur && seekOffset === 0) setTotalDur(d);
                  }}
                  className="w-full max-h-[340px] bg-black cursor-pointer"
                />
              </div>

              {/* Custom YouTube-style Full-Duration Seekbar & Transport */}
              <div className="px-3 py-2 bg-[#1c1f26] border-t border-[#14161a] space-y-1.5">
                <div
                  className="relative h-3 flex items-center cursor-pointer group"
                  onClick={(e) => {
                    const rect = e.currentTarget.getBoundingClientRect();
                    const frac = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
                    seekTo(frac * effectiveDuration);
                  }}
                  onMouseMove={(e) => {
                    const rect = e.currentTarget.getBoundingClientRect();
                    const frac = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
                    setHoverTime(frac * effectiveDuration);
                  }}
                  onMouseLeave={() => setHoverTime(null)}
                >
                  <div className="w-full h-1.5 bg-[#111317] rounded-[1px] overflow-hidden">
                    <div className="h-full bg-[#ef4444]" style={{ width: `${progressPct}%` }} />
                  </div>
                  <div
                    className="absolute w-3 h-3 rounded-full bg-[#ef4444] border border-white -ml-1.5 pointer-events-none"
                    style={{ left: `${progressPct}%` }}
                  />
                  {hoverTime !== null && (
                    <div className="absolute -top-5 right-0 px-1.5 py-0.5 rounded-[2px] bg-black/85 text-[10px] font-mono text-white pointer-events-none">
                      Jump to {fmtDuration(hoverTime)}
                    </div>
                  )}
                </div>

                <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
                  <div className="flex items-center gap-1">
                    <button onClick={togglePlayPause} className="px-2 py-1 app-btn flex items-center gap-1">
                      {isPaused ? <Play className="w-3.5 h-3.5" /> : <Pause className="w-3.5 h-3.5" />}
                      {isPaused ? "Play" : "Pause"}
                    </button>
                    <button onClick={() => seekTo(currentTotalSec - 30)} className="px-1.5 py-1 app-btn flex items-center gap-0.5" title="Back 30s">
                      <RotateCcw className="w-3 h-3" /> 30s
                    </button>
                    <button onClick={() => seekTo(currentTotalSec - 10)} className="px-1.5 py-1 app-btn" title="Back 10s">
                      -10s
                    </button>
                    <button onClick={() => seekTo(currentTotalSec + 10)} className="px-1.5 py-1 app-btn" title="Forward 10s">
                      +10s
                    </button>
                    <button onClick={() => seekTo(currentTotalSec + 30)} className="px-1.5 py-1 app-btn flex items-center gap-0.5" title="Forward 30s">
                      30s <RotateCw className="w-3 h-3" />
                    </button>
                    <span className="ml-2 font-mono text-[#e2e5eb]">
                      {fmtDuration(currentTotalSec)} <span className="text-[#7c8494]">/</span> {fmtDuration(effectiveDuration)}
                    </span>
                  </div>

                  <div className="flex items-center gap-2">
                    <button onClick={() => setMuted((m) => !m)} className="p-1 app-btn">
                      {muted || volume === 0 ? <VolumeX className="w-3.5 h-3.5 text-rose-400" /> : <Volume2 className="w-3.5 h-3.5" />}
                    </button>
                    <input
                      type="range"
                      min={0}
                      max={1}
                      step={0.05}
                      value={muted ? 0 : volume}
                      onChange={(e) => { setMuted(false); setVolume(Number(e.target.value)); }}
                      className="w-20"
                    />
                    <select
                      value={rate}
                      onChange={(e) => setRate(Number(e.target.value))}
                      className="studio-input px-1.5 py-0.5 text-[11px]"
                    >
                      {[0.5, 1, 1.25, 1.5, 2].map((r) => (
                        <option key={r} value={r}>{r}x</option>
                      ))}
                    </select>
                    <button
                      onClick={() => videoRef.current?.requestFullscreen?.().catch(() => {})}
                      className="p-1 app-btn"
                      title="Fullscreen"
                    >
                      <Maximize className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              </div>
            </div>
          )}

          {/* 2. Windows Resumable Downloader & Fast Local GPU/CPU Compressor Bar */}
          {desktop && media && (
            <div className="p-3 rounded-[3px] studio-card space-y-2.5 text-[11px]">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2 min-w-0">
                  <Zap className="w-4 h-4 text-amber-400 shrink-0" />
                  <span className="font-semibold text-[#e2e5eb]">Windows Fast Downloader &amp; Local GPU/CPU Compressor</span>
                  <span className="text-[#8d96a6] font-mono truncate max-w-[260px]" title={media.download_dir}>
                    → {media.download_dir}
                  </span>
                </div>
                <div className="flex items-center gap-1.5">
                  <button
                    onClick={() => localApi.mediaPickDir().then((r) => r.dir && onToast(`Download folder: ${r.dir}`))}
                    className="px-2 py-1 app-btn flex items-center gap-1"
                  >
                    <FolderOpen className="w-3 h-3" /> Change Folder
                  </button>
                  <button onClick={() => localApi.mediaOpenFolder()} className="px-2 py-1 app-btn">
                    Open Folder
                  </button>
                  {media.ffmpeg_available ? (
                    <button
                      disabled={winComp?.active}
                      onClick={pickAndCompressLocalFile}
                      className="px-2.5 py-1 app-btn-primary font-semibold flex items-center gap-1"
                    >
                      <Cpu className="w-3 h-3" /> Compress Any Local Video...
                    </button>
                  ) : (
                    <button
                      disabled={media.installing_ffmpeg}
                      onClick={() => localApi.mediaInstallFfmpeg()}
                      className="px-2.5 py-1 app-btn-primary font-semibold flex items-center gap-1"
                    >
                      {media.installing_ffmpeg ? <Loader2 className="w-3 h-3 animate-spin" /> : <Download className="w-3 h-3" />}
                      {media.installing_ffmpeg ? "Installing FFmpeg..." : "Auto-Install Windows FFmpeg"}
                    </button>
                  )}
                </div>
              </div>

              {media.ffmpeg_install_msg && (
                <div className="text-[11px] text-[#93c5fd] font-mono">{media.ffmpeg_install_msg}</div>
              )}

              <div className="flex flex-wrap items-center justify-between gap-2 pt-1 border-t border-[#2d323d]">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-[#9aa1ae]">Windows Encoder:</span>
                  <select
                    value={winEncoder}
                    onChange={(e) => setWinEncoder(e.target.value)}
                    className="studio-input px-2 py-0.5 text-[11px]"
                  >
                    <option value="auto">Auto Fastest GPU ({media.available_encoders[0] || "libx264"})</option>
                    {media.available_encoders.map((enc) => (
                      <option key={enc} value={enc}>
                        {enc === "h264_nvenc"
                          ? "NVIDIA NVENC GPU (h264_nvenc)"
                          : enc === "h264_amf"
                          ? "AMD AMF GPU (h264_amf)"
                          : enc === "h264_qsv"
                          ? "Intel QuickSync GPU (h264_qsv)"
                          : "CPU x264 (libx264)"}
                      </option>
                    ))}
                  </select>

                  <span className="text-[#9aa1ae]">Quality:</span>
                  {[
                    ["Ultra (18)", 18, "veryfast"],
                    ["Sharp (21)", 21, "veryfast"],
                    ["Balanced (24)", 24, "faster"],
                    ["Small (27)", 27, "faster"],
                  ].map(([lbl, c, p]) => (
                    <button
                      key={String(lbl)}
                      onClick={() => { setCrf(Number(c)); setPreset(String(p)); }}
                      className={`px-2 py-0.5 app-btn ${crf === c ? "!bg-[#2b5ea8] !border-[#4b83d6] !text-white" : ""}`}
                    >
                      {lbl}
                    </button>
                  ))}

                  <div className="flex items-center gap-1">
                    {(["mp4", "mkv"] as const).map((ext) => (
                      <button
                        key={ext}
                        onClick={() => setContainer(ext)}
                        className={`px-2 py-0.5 uppercase app-btn ${container === ext ? "!bg-[#2b5ea8] !border-[#4b83d6] !text-white" : ""}`}
                      >
                        {ext}
                      </button>
                    ))}
                  </div>
                </div>

                <label className="flex items-center gap-1.5 text-[#cbd2de] cursor-pointer">
                  <input
                    type="checkbox"
                    checked={deleteRawAfter}
                    onChange={(e) => setDeleteRawAfter(e.target.checked)}
                    className="accent-[#3b82f6]"
                  />
                  <span>Auto-delete local raw file after compress</span>
                </label>
              </div>

              {/* Active Resumable Download Progress */}
              {dl?.active && (
                <div className="p-2.5 rounded-[2px] bg-[#141926] border border-[#3b82f6]/50 space-y-1.5">
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-mono text-[#bfdbfe] truncate">
                      {dl.status_msg} — {fmtBytes(dl.bytes_done)} / {fmtBytes(dl.total_bytes)} ({dlPct.toFixed(1)}%) · {dl.speed_mbps.toFixed(1)} MB/s
                      {dl.retries > 0 ? ` · resumed ${dl.retries}x` : ""}
                    </span>
                    <button onClick={() => localApi.mediaCancelDownload()} className="px-2 py-0.5 app-btn-danger text-[10px]">
                      Cancel
                    </button>
                  </div>
                  <div className="h-1.5 bg-[#0f1116] overflow-hidden">
                    <div className="h-full bg-[#3b82f6] transition-all" style={{ width: `${dlPct}%` }} />
                  </div>
                </div>
              )}
              {dl?.error && !dl.active && (
                <div className="p-2 rounded-[2px] bg-[#7f1d1d]/35 border border-[#dc2626]/60 text-rose-200">{dl.error}</div>
              )}

              {/* Active Windows Local Compression Progress */}
              {winComp?.active && (
                <div className="p-2.5 rounded-[2px] bg-[#14231d] border border-[#22c55e]/50 space-y-1.5">
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-mono text-[#86efac] truncate">
                      Windows Compress ({winComp.encoder}): {winComp.progress_pct.toFixed(1)}% · Speed {winComp.speed || "..."}
                    </span>
                    <button onClick={() => localApi.mediaCancelCompress()} className="px-2 py-0.5 app-btn-danger text-[10px]">
                      Cancel
                    </button>
                  </div>
                  <div className="h-1.5 bg-[#0f1116] overflow-hidden">
                    <div className="h-full bg-[#22c55e] transition-all" style={{ width: `${winComp.progress_pct}%` }} />
                  </div>
                </div>
              )}
              {winComp?.error && !winComp.active && (
                <div className="p-2 rounded-[2px] bg-[#7f1d1d]/35 border border-[#dc2626]/60 text-rose-200">{winComp.error}</div>
              )}
              {!winComp?.active && winComp?.last_completed_output && (
                <div className="p-2 rounded-[2px] bg-[#14532d]/25 border border-[#22c55e]/50 flex flex-wrap items-center justify-between gap-2 text-[#86efac]">
                  <span className="flex items-center gap-1.5 truncate">
                    <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
                    <span className="truncate">
                      Windows Compressed ({winComp.last_saved_pct.toFixed(1)}% smaller · {fmtBytes(winComp.output_size_bytes)}): {winComp.last_completed_output}
                    </span>
                  </span>
                  <div className="flex items-center gap-1.5 shrink-0">
                    <button onClick={() => localApi.mediaOpenFolder(winComp.last_completed_output!)} className="px-2 py-0.5 app-btn text-[10px]">
                      Show in Folder
                    </button>
                    {winComp.last_completed_source && (
                      <button
                        onClick={() => localApi.mediaDeleteFile(winComp.last_completed_source!).then(() => onToast("Deleted raw Windows copy"))}
                        className="px-2 py-0.5 app-btn-danger text-[10px]"
                      >
                        Delete Raw Copy
                      </button>
                    )}
                  </div>
                </div>
              )}
            </div>
          )}

          {/* Ubuntu Server Compression Progress */}
          {compression?.active && (
            <div className="p-2.5 rounded-[3px] bg-[#182032] border border-[#3b82f6]/50 space-y-1.5 text-[11px]">
              <div className="flex items-center justify-between">
                <span className="font-mono text-[#bfdbfe]">
                  Ubuntu Compress: {compression.source_filename} → {compression.output_filename} ({compression.progress_pct.toFixed(1)}% · {compression.speed} · ETA {Math.round(compression.eta_sec)}s)
                </span>
                <button onClick={() => api.cancelCompression()} className="px-2 py-0.5 app-btn-danger text-[10px]">
                  Cancel
                </button>
              </div>
              <div className="h-1.5 bg-[#0f1116] overflow-hidden">
                <div className="h-full bg-[#3b82f6] transition-all" style={{ width: `${compression.progress_pct}%` }} />
              </div>
            </div>
          )}

          {/* Recordings List */}
          <div className="space-y-1.5">
            {recordings.length === 0 ? (
              <div className="text-center py-8 text-[#7a8291]">No recordings on Ubuntu server yet.</div>
            ) : (
              recordings.map((r) => (
                <div
                  key={r.filename}
                  className="px-3 py-2 rounded-[3px] studio-card flex flex-wrap items-center justify-between gap-2 text-[11px]"
                >
                  <div className="flex items-center gap-2 min-w-0">
                    <span className="font-mono text-[#e2e5eb] truncate">{r.filename}</span>
                    {r.codec && (
                      <span
                        className={`px-1.5 py-0.5 rounded-[2px] text-[10px] font-semibold uppercase ${
                          r.codec === "mjpeg" ? "bg-amber-500/20 text-amber-300" : "bg-emerald-500/20 text-emerald-300"
                        }`}
                      >
                        {r.codec === "mjpeg" ? "RAW" : "H264"}
                      </span>
                    )}
                    <span className="text-[#9aa1ae] font-mono">
                      {r.duration_sec ? `${fmtDuration(r.duration_sec)} · ` : ""}
                      {fmtBytes(r.size_bytes)}
                    </span>
                  </div>
                  <div className="flex flex-wrap items-center gap-1">
                    <button onClick={() => openPlayer(r)} className="flex items-center gap-1 px-2 py-1 app-btn-primary">
                      <Play className="w-3 h-3" /> Play
                    </button>

                    {desktop ? (
                      <>
                        <button
                          disabled={dl?.active}
                          onClick={() => startWinDownload(r.filename, false)}
                          className="flex items-center gap-1 px-2 py-1 app-btn"
                          title="Resumable multi-GB download to Windows PC (auto-retries on LAN hiccups)"
                        >
                          <Download className="w-3 h-3" /> Save to PC
                        </button>
                        {!r.recording_active && (
                          <button
                            disabled={dl?.active || winComp?.active}
                            onClick={() => startWinDownload(r.filename, true)}
                            className="flex items-center gap-1 px-2 py-1 app-btn !border-[#22c55e]/50 !text-[#86efac]"
                            title="Download to Windows PC and compress with your fast Windows GPU/CPU"
                          >
                            <Zap className="w-3 h-3" /> Save + Win Compress
                          </button>
                        )}
                      </>
                    ) : (
                      <a
                        href={serverUrl(`/api/recordings/${encodeURIComponent(r.filename)}/download`)}
                        download={r.filename}
                        className="flex items-center gap-1 px-2 py-1 app-btn"
                      >
                        <Download className="w-3 h-3" /> Download
                      </a>
                    )}

                    {!r.recording_active && !compression?.active && (
                      <button
                        onClick={() => startUbuntuCompress(r.filename)}
                        className="flex items-center gap-1 px-2 py-1 app-btn"
                        title="Compress directly on Ubuntu server"
                      >
                        <Minimize2 className="w-3 h-3" /> Server Compress
                      </button>
                    )}

                    {!r.recording_active && (
                      <button onClick={() => del(r.filename)} className="p-1 app-btn-danger" title="Delete from Ubuntu">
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
