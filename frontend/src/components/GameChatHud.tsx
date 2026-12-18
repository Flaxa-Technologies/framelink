import React, { useEffect, useRef, useState } from "react";
import { Lock, LockOpen, Move, X } from "lucide-react";
import { fmtDuration, localApi, setServerBase, wsTelemetryUrl, type HudConfig, type LocalState } from "../api";
import type { StudioStatus } from "../types";
import { hexToRgba } from "./ChatHudModal";

const DEFAULT_HUD: HudConfig = {
  visible: true,
  locked: false,
  opacity: 0.0,
  bg_color: "#000000",
  msg_bg_color: "#000000",
  msg_bg_opacity: 0.0,
  text_color: "#ffffff",
  author_color: "#38bdf8",
  use_custom_author_color: false,
  border_color: "#3b82f6",
  show_border: false,
  text_shadow: true,
  font_size: 14,
  font_bold: true,
  compact: false,
  show_badges: true,
  show_stats: true,
  align: "left",
  corner_radius: 0,
};

export const GameChatHud: React.FC = () => {
  const [local, setLocal] = useState<LocalState | null>(null);
  const [status, setStatus] = useState<StudioStatus | null>(null);
  const endRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    document.documentElement.classList.add("hud-transparent");
    document.body.classList.add("hud-transparent");
    const preventMenu = (e: MouseEvent) => e.preventDefault();
    window.addEventListener("contextmenu", preventMenu);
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
    const id = window.setInterval(poll, 450);
    return () => {
      alive = false;
      window.clearInterval(id);
      window.removeEventListener("contextmenu", preventMenu);
      document.documentElement.classList.remove("hud-transparent");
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

  const hud: HudConfig = local?.hud ? { ...DEFAULT_HUD, ...local.hud } : DEFAULT_HUD;
  const locked = hud.locked;
  const pureTransparent = hud.opacity <= 0.01;
  const noMsgBox = hud.msg_bg_opacity <= 0.01 || pureTransparent;

  const textShadowStyle = hud.text_shadow
    ? "0 1px 2px rgba(0,0,0,0.98), 0 0 4px rgba(0,0,0,0.95), 1px 0 2px rgba(0,0,0,0.9), -1px 0 2px rgba(0,0,0,0.9)"
    : "none";

  const live = Boolean(status?.streaming.landscape.active || status?.streaming.portrait.active);
  const dur = Math.max(status?.streaming.landscape.duration_sec || 0, status?.streaming.portrait.duration_sec || 0);
  const br = Math.max(status?.streaming.landscape.bitrate_kbps || 0, status?.streaming.portrait.bitrate_kbps || 0);
  const drops = (status?.streaming.landscape.dropped_frames || 0) + (status?.streaming.portrait.dropped_frames || 0);

  return (
    <div
      className="h-screen w-screen flex flex-col overflow-hidden"
      style={{
        backgroundColor: pureTransparent ? "transparent" : hexToRgba(hud.bg_color, hud.opacity),
        borderRadius: pureTransparent ? 0 : hud.corner_radius,
        border: !locked
          ? "1.5px dashed rgba(251, 191, 36, 0.9)"
          : hud.show_border && !pureTransparent
          ? `1px solid ${hud.border_color}`
          : "none",
      }}
    >
      {/* Top Drag Header (only shown when unlocked so user can position over game) */}
      {!locked && (
        <div
          onMouseDown={() => localApi.hudDrag()}
          className="h-7 px-2 bg-[#1c1f26]/95 border-b border-amber-400/50 flex items-center justify-between cursor-move shrink-0 text-[11px]"
        >
          <span className="flex items-center gap-1.5 text-amber-300 font-semibold">
            <Move className="w-3.5 h-3.5" /> Drag Overlay
          </span>
          <div className="flex items-center gap-1" onMouseDown={(e) => e.stopPropagation()}>
            <button
              onClick={() => localApi.setHud({ locked: true })}
              className="flex items-center gap-1 px-2 py-0.5 rounded-[2px] bg-emerald-600/80 hover:bg-emerald-500 text-white font-medium"
            >
              <Lock className="w-3 h-3" /> Lock
            </button>
            <button
              onClick={() => localApi.setHud({ visible: false })}
              className="p-0.5 rounded-[2px] hover:bg-white/10 text-slate-300"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      )}

      {/* Compact Live Mini-Stats Strip */}
      {hud.show_stats && (
        <div
          className="px-2 py-1 flex flex-wrap items-center gap-2 text-[11px] font-mono shrink-0"
          style={{
            borderBottom: !pureTransparent ? "1px solid rgba(255,255,255,0.08)" : "none",
            textShadow: textShadowStyle,
          }}
        >
          {live ? (
            <span className="text-rose-400 font-bold">● LIVE {fmtDuration(dur)}</span>
          ) : (
            <span className="text-slate-200">● OFFLINE</span>
          )}
          {Boolean(status?.chat?.viewer_count) && (
            <span className="text-sky-300">{status?.chat.viewer_count} watching</span>
          )}
          {live && <span className="text-slate-200">{Math.round(br)}k · D:{drops}</span>}
          {status?.stream_tools?.privacy_shield && <span className="text-rose-400 font-bold">PRIVACY</span>}
          {!status?.stream_tools?.privacy_shield && status?.stream_tools?.brb_active && (
            <span className="text-amber-300 font-bold">BRB</span>
          )}
          {status?.audio?.muted && <span className="text-rose-400">MUTED</span>}
        </div>
      )}

      {/* Messages — pure floating text with ZERO box when 100% transparent! */}
      <div
        className={`flex-1 overflow-y-auto px-2 py-1 flex flex-col ${hud.compact ? "gap-0.5" : "gap-1"}`}
        style={{
          fontSize: hud.font_size,
          fontWeight: hud.font_bold ? 600 : 400,
          textAlign: hud.align,
          textShadow: textShadowStyle,
          scrollbarWidth: "none",
        }}
      >
        {msgs.length === 0 ? (
          !locked ? (
            <div className="text-slate-200/80 text-xs py-2">
              {status?.chat?.connected
                ? "Connected — waiting for live chat..."
                : "Connect YouTube or Twitch chat in FrameLink."}
            </div>
          ) : null
        ) : (
          msgs.map((m) => (
            <div
              key={m.seq}
              className={
                noMsgBox
                  ? hud.compact
                    ? "py-0 leading-tight"
                    : "py-0.5 leading-snug"
                  : hud.compact
                  ? "px-1.5 py-0.5 leading-tight"
                  : "px-2 py-1 leading-snug"
              }
              style={{
                backgroundColor: m.superchat
                  ? "rgba(180, 83, 9, 0.78)"
                  : noMsgBox
                  ? "transparent"
                  : hexToRgba(hud.msg_bg_color, hud.msg_bg_opacity),
                border: m.superchat ? "1px solid rgba(251, 191, 36, 0.75)" : "none",
                borderRadius: noMsgBox && !m.superchat ? 0 : Math.max(0, hud.corner_radius - 2),
              }}
            >
              {m.superchat && <span className="text-amber-300 font-bold mr-1">[{m.superchat}]</span>}
              {!m.superchat && hud.show_badges && m.badge && (
                <span className="text-emerald-400 font-bold mr-1 text-[0.82em]">[{m.badge}]</span>
              )}
              <span
                className="font-bold mr-1"
                style={{ color: hud.use_custom_author_color ? hud.author_color : m.color || "#38bdf8" }}
              >
                {m.author}:
              </span>
              <span className="break-words" style={{ color: hud.text_color }}>
                {m.message}
              </span>
            </div>
          ))
        )}
        <div ref={endRef} />
      </div>

      {/* Footer Resize Grip — ONLY visible when unlocked */}
      {!locked && (
        <div className="px-2 py-1 bg-[#1c1f26]/95 border-t border-amber-400/35 flex items-center justify-between text-[10px] text-amber-300 shrink-0">
          <span className="flex items-center gap-1">
            <LockOpen className="w-2.5 h-2.5" /> Ctrl+Shift+L lock · Ctrl+Shift+C hide
          </span>
          <span onMouseDown={() => localApi.hudResize()} className="cursor-nwse-resize font-semibold px-1">
            ◢ Resize
          </span>
        </div>
      )}
    </div>
  );
};
