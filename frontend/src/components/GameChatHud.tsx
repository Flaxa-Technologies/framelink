import React, { useEffect, useRef, useState } from "react";
import { Lock, LockOpen, Move, X } from "lucide-react";
import { fmtDuration, localApi, setServerBase, wsTelemetryUrl, type LocalState } from "../api";
import type { StudioStatus } from "../types";

export const GameChatHud: React.FC = () => {
  const [local, setLocal] = useState<LocalState | null>(null);
  const [status, setStatus] = useState<StudioStatus | null>(null);
  const endRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    document.body.classList.add("hud-transparent");
    let alive = true;
    const poll = async () => {
      try {
        const st = await localApi.getState();
        if (!alive) return;
        setLocal(st);
        if (st.server_addr) setServerBase(st.server_addr);
      } catch {
        /* ignore */
      }
    };
    poll();
    const id = window.setInterval(poll, 700);
    return () => {
      alive = false;
      window.clearInterval(id);
      document.body.classList.remove("hud-transparent");
    };
  }, []);

  const serverAddr = local?.server_addr || "";
  useEffect(() => {
    if (!serverAddr) return;
    setServerBase(serverAddr);
    let alive = true;
    let ws: WebSocket | null = null;
    const connect = () => {
      if (!alive) return;
      ws = new WebSocket(wsTelemetryUrl());
      ws.onmessage = (ev) => {
        try {
          const msg = JSON.parse(ev.data);
          if (msg.type === "status") setStatus(msg.data);
        } catch {
          /* ignore */
        }
      };
      ws.onclose = () => {
        if (alive) window.setTimeout(connect, 1500);
      };
    };
    connect();
    return () => {
      alive = false;
      ws?.close();
    };
  }, [serverAddr]);

  const msgs = status?.chat?.messages || [];
  useEffect(() => {
    endRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [msgs.length]);

  const locked = Boolean(local?.hud.locked);
  const opacity = local?.hud.opacity ?? 0.72;
  const fontSize = local?.hud.font_size ?? 14;
  const showStats = local?.hud.show_stats ?? true;

  const live = Boolean(status?.streaming.landscape.active || status?.streaming.portrait.active);
  const dur = Math.max(status?.streaming.landscape.duration_sec || 0, status?.streaming.portrait.duration_sec || 0);
  const br = Math.max(status?.streaming.landscape.bitrate_kbps || 0, status?.streaming.portrait.bitrate_kbps || 0);
  const drops = (status?.streaming.landscape.dropped_frames || 0) + (status?.streaming.portrait.dropped_frames || 0);

  return (
    <div
      className="h-screen w-screen flex flex-col rounded-xl overflow-hidden transition-colors"
      style={{
        backgroundColor: `rgba(8, 11, 18, ${opacity})`,
        border: locked ? "1px solid rgba(56, 189, 248, 0.28)" : "1.5px solid rgba(251, 191, 36, 0.85)",
      }}
    >
      {/* Top Drag Header (only shown when unlocked so user can drag/position over game) */}
      {!locked && (
        <div
          onMouseDown={() => localApi.hudDrag()}
          className="h-8 px-2.5 bg-amber-500/15 border-b border-amber-400/30 flex items-center justify-between cursor-move shrink-0 text-[11px]"
        >
          <span className="flex items-center gap-1.5 text-amber-300 font-semibold">
            <Move className="w-3.5 h-3.5" /> Drag Chat Overlay
          </span>
          <div className="flex items-center gap-1" onMouseDown={(e) => e.stopPropagation()}>
            <button
              onClick={() => localApi.setHud({ locked: true })}
              className="flex items-center gap-1 px-2 py-0.5 rounded bg-emerald-500/25 border border-emerald-400/50 text-emerald-200 font-medium"
            >
              <Lock className="w-3 h-3" /> Lock
            </button>
            <button
              onClick={() => localApi.setHud({ visible: false })}
              className="p-0.5 rounded hover:bg-white/10 text-slate-300"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      )}

      {/* Compact Live Mini-Stats Strip */}
      {showStats && (
        <div className="px-2.5 py-1.5 border-b border-white/[0.08] flex flex-wrap items-center gap-2 text-[11px] font-mono shrink-0">
          {live ? (
            <span className="text-rose-400 font-bold">● LIVE {fmtDuration(dur)}</span>
          ) : (
            <span className="text-slate-400">● OFFLINE</span>
          )}
          {Boolean(status?.chat?.viewer_count) && (
            <span className="text-sky-300">{status?.chat.viewer_count} watching</span>
          )}
          {live && <span className="text-slate-300">{Math.round(br)}k · D:{drops}</span>}
          {status?.stream_tools?.privacy_shield && <span className="text-rose-400 font-bold">PRIVACY</span>}
          {!status?.stream_tools?.privacy_shield && status?.stream_tools?.brb_active && (
            <span className="text-amber-300 font-bold">BRB</span>
          )}
          {status?.audio?.muted && <span className="text-rose-400">MUTED</span>}
        </div>
      )}

      {/* Messages */}
      <div className="flex-1 overflow-y-auto px-2.5 py-2 space-y-1.5" style={{ fontSize }}>
        {msgs.length === 0 ? (
          <div className="text-slate-400 text-xs py-4">
            {status?.chat?.connected
              ? "Connected — waiting for live chat..."
              : "Connect YouTube or Twitch chat in FrameLink to see messages here."}
          </div>
        ) : (
          msgs.map((m) => (
            <div
              key={m.seq}
              className={`px-2 py-1 rounded-md leading-snug ${
                m.superchat ? "bg-amber-600/35 border border-amber-400/50" : "bg-black/25"
              }`}
            >
              {m.superchat && <span className="text-amber-300 font-bold mr-1">[{m.superchat}]</span>}
              {!m.superchat && m.badge && <span className="text-emerald-400 font-semibold mr-1 text-[0.85em]">[{m.badge}]</span>}
              <span className="font-bold mr-1" style={{ color: m.color || "#38bdf8" }}>{m.author}:</span>
              <span className="text-slate-100 break-words">{m.message}</span>
            </div>
          ))
        )}
        <div ref={endRef} />
      </div>

      {/* Footer Hint / Resize Grip */}
      <div className="px-2.5 py-1 border-t border-white/[0.06] flex items-center justify-between text-[10px] text-slate-400 shrink-0">
        {locked ? (
          <span className="flex items-center gap-1">
            <Lock className="w-2.5 h-2.5 text-sky-400" /> Click-Through ON · Ctrl+Shift+L unlock · Ctrl+Shift+C hide
          </span>
        ) : (
          <>
            <span className="flex items-center gap-1 text-amber-300">
              <LockOpen className="w-2.5 h-2.5" /> Drag top bar to move
            </span>
            <span
              onMouseDown={() => localApi.hudResize()}
              className="cursor-nwse-resize text-amber-300 font-semibold px-1"
            >
              ◢ Resize
            </span>
          </>
        )}
      </div>
    </div>
  );
};
