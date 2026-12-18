import React from "react";
import { Eye, Lock, LockOpen, Palette, Sparkles, X } from "lucide-react";
import { api, localApi, type HudConfig } from "../api";

interface Props {
  hud: HudConfig;
  onToast: (msg: string) => void;
  onClose: () => void;
}

export function hexToRgba(hex: string, alpha: number): string {
  const clean = (hex || "#0d1016").replace("#", "").trim();
  const full = clean.length === 3 ? clean.split("").map((c) => c + c).join("") : clean;
  const n = parseInt(full.slice(0, 6), 16);
  if (Number.isNaN(n)) return `rgba(13, 16, 22, ${alpha})`;
  const r = (n >> 16) & 255;
  const g = (n >> 8) & 255;
  const b = n & 255;
  return `rgba(${r}, ${g}, ${b}, ${Math.max(0, Math.min(1, alpha))})`;
}

const PRESETS: Array<{ name: string; patch: Partial<HudConfig> }> = [
  {
    name: "100% Transparent",
    patch: {
      bg_color: "#000000",
      opacity: 0,
      msg_bg_color: "#000000",
      msg_bg_opacity: 0,
      text_color: "#ffffff",
      use_custom_author_color: false,
      text_shadow: true,
      show_border: false,
      font_bold: true,
    },
  },
  {
    name: "Floating Pills",
    patch: {
      bg_color: "#000000",
      opacity: 0,
      msg_bg_color: "#0d1016",
      msg_bg_opacity: 0.72,
      text_color: "#f8fafc",
      use_custom_author_color: false,
      text_shadow: false,
      show_border: false,
      corner_radius: 6,
      font_bold: false,
    },
  },
  {
    name: "Stealth Glass",
    patch: {
      bg_color: "#0c0f15",
      opacity: 0.48,
      msg_bg_color: "#000000",
      msg_bg_opacity: 0.2,
      text_color: "#f1f5f9",
      use_custom_author_color: false,
      text_shadow: true,
      show_border: false,
      corner_radius: 6,
    },
  },
  {
    name: "OBS Carbon",
    patch: {
      bg_color: "#181a1f",
      opacity: 0.9,
      msg_bg_color: "#22252b",
      msg_bg_opacity: 0.75,
      text_color: "#e2e5eb",
      border_color: "#3b82f6",
      show_border: true,
      text_shadow: false,
      corner_radius: 4,
    },
  },
  {
    name: "Minimal Amber",
    patch: {
      bg_color: "#12100d",
      opacity: 0.65,
      msg_bg_color: "#000000",
      msg_bg_opacity: 0,
      text_color: "#fef3c7",
      author_color: "#fbbf24",
      use_custom_author_color: true,
      border_color: "#f59e0b",
      show_border: true,
      text_shadow: true,
      corner_radius: 4,
    },
  },
];

const SAMPLE_MSGS = [
  { author: "AlexGG", badge: "MOD", color: "#38bdf8", text: "That clutch round was insane!!" },
  { author: "PixelNova", badge: "", color: "#4ade80", text: "Audio & 60fps looking super clean today" },
  { author: "Kairo", badge: "VIP", color: "#f472b6", text: "Can you check the map next game?" },
];

export const ChatHudModal: React.FC<Props> = ({ hud, onToast, onClose }) => {
  const patch = (p: Partial<HudConfig>) => localApi.setHud(p).catch(() => {});

  const textShadowStyle = hud.text_shadow
    ? "0 1px 2px rgba(0,0,0,0.95), 0 0 6px rgba(0,0,0,0.85)"
    : "none";

  return (
    <div
      onContextMenu={(e) => e.preventDefault()}
      className="fixed inset-0 z-50 bg-black/70 flex items-center justify-center p-4"
    >
      <div className="w-full max-w-4xl max-h-[88vh] studio-panel border rounded-[4px] shadow-2xl flex flex-col overflow-hidden text-[12px]">
        <div className="h-9 px-3 bg-[#2a2e36] border-b border-[#14161a] flex items-center justify-between shrink-0">
          <div className="flex items-center gap-2 font-semibold text-[#e2e5eb]">
            <Palette className="w-4 h-4 text-[#60a5fa]" />
            <span>On-Game Chat Overlay Customization</span>
          </div>
          <button onClick={onClose} className="p-1 rounded-[2px] hover:bg-[#383e4b] text-[#9aa1ae]">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex-1 min-h-0 grid grid-cols-12 overflow-hidden">
          {/* Left Settings Column */}
          <div className="col-span-7 overflow-y-auto p-4 space-y-4 border-r border-[#14161a]">
            {/* Theme Presets */}
            <div className="space-y-1.5">
              <div className="text-[11px] font-semibold uppercase tracking-wider text-[#9aa1ae]">Quick Presets</div>
              <div className="flex flex-wrap gap-1.5">
                {PRESETS.map((pr) => (
                  <button
                    key={pr.name}
                    onClick={() => {
                      patch(pr.patch);
                      onToast(`Applied "${pr.name}" HUD preset`);
                    }}
                    className="px-2.5 py-1 app-btn text-[11px] flex items-center gap-1"
                  >
                    <Sparkles className="w-3 h-3 text-[#60a5fa]" /> {pr.name}
                  </button>
                ))}
              </div>
            </div>

            {/* Background */}
            <div className="p-3 studio-card rounded-[3px] space-y-2.5">
              <div className="flex items-center justify-between">
                <span className="font-semibold text-[#e2e5eb]">Overlay Window Background</span>
                <button
                  onClick={() => patch({ opacity: 0, msg_bg_opacity: 0, show_border: false, text_shadow: true })}
                  className="px-2 py-0.5 text-[11px] app-btn-primary"
                >
                  Make 100% Transparent
                </button>
              </div>
              <div className="grid grid-cols-2 gap-3 items-center">
                <label className="flex items-center justify-between gap-2 text-[11px] text-[#cbd2de]">
                  <span>Background Color</span>
                  <div className="flex items-center gap-1.5">
                    <input
                      type="color"
                      value={hud.bg_color || "#0d1016"}
                      onChange={(e) => patch({ bg_color: e.target.value })}
                      className="w-7 h-6 bg-transparent border border-[#3c4250] rounded-[2px] cursor-pointer"
                    />
                    <span className="font-mono text-[10px] text-[#9aa1ae]">{hud.bg_color}</span>
                  </div>
                </label>
                <label className="space-y-1 text-[11px] text-[#cbd2de]">
                  <div className="flex justify-between">
                    <span>Background Opacity</span>
                    <span className="font-mono text-[#93c5fd]">{Math.round(hud.opacity * 100)}%</span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.05}
                    value={hud.opacity}
                    onChange={(e) => patch({ opacity: Number(e.target.value) })}
                    className="w-full"
                  />
                </label>
              </div>
            </div>

            {/* Message Bubbles */}
            <div className="p-3 studio-card rounded-[3px] space-y-2.5">
              <div className="font-semibold text-[#e2e5eb]">Message Row Background</div>
              <div className="grid grid-cols-2 gap-3 items-center">
                <label className="flex items-center justify-between gap-2 text-[11px] text-[#cbd2de]">
                  <span>Message Box Color</span>
                  <div className="flex items-center gap-1.5">
                    <input
                      type="color"
                      value={hud.msg_bg_color || "#000000"}
                      onChange={(e) => patch({ msg_bg_color: e.target.value })}
                      className="w-7 h-6 bg-transparent border border-[#3c4250] rounded-[2px] cursor-pointer"
                    />
                    <span className="font-mono text-[10px] text-[#9aa1ae]">{hud.msg_bg_color}</span>
                  </div>
                </label>
                <label className="space-y-1 text-[11px] text-[#cbd2de]">
                  <div className="flex justify-between">
                    <span>Message Box Opacity</span>
                    <span className="font-mono text-[#93c5fd]">{Math.round(hud.msg_bg_opacity * 100)}%</span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.05}
                    value={hud.msg_bg_opacity}
                    onChange={(e) => patch({ msg_bg_opacity: Number(e.target.value) })}
                    className="w-full"
                  />
                </label>
              </div>
            </div>

            {/* Typography & Colors */}
            <div className="p-3 studio-card rounded-[3px] space-y-2.5">
              <div className="font-semibold text-[#e2e5eb]">Text &amp; Author Colors</div>
              <div className="grid grid-cols-2 gap-3 items-center">
                <label className="flex items-center justify-between gap-2 text-[11px] text-[#cbd2de]">
                  <span>Message Text Color</span>
                  <div className="flex items-center gap-1.5">
                    <input
                      type="color"
                      value={hud.text_color || "#f3f4f6"}
                      onChange={(e) => patch({ text_color: e.target.value })}
                      className="w-7 h-6 bg-transparent border border-[#3c4250] rounded-[2px] cursor-pointer"
                    />
                    <span className="font-mono text-[10px] text-[#9aa1ae]">{hud.text_color}</span>
                  </div>
                </label>
                <label className="flex items-center justify-between gap-2 text-[11px] text-[#cbd2de]">
                  <span>Custom Author Color</span>
                  <div className="flex items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={hud.use_custom_author_color}
                      onChange={(e) => patch({ use_custom_author_color: e.target.checked })}
                      className="accent-[#3b82f6]"
                    />
                    <input
                      type="color"
                      disabled={!hud.use_custom_author_color}
                      value={hud.author_color || "#38bdf8"}
                      onChange={(e) => patch({ author_color: e.target.value })}
                      className="w-7 h-6 bg-transparent border border-[#3c4250] rounded-[2px] cursor-pointer disabled:opacity-40"
                    />
                  </div>
                </label>
                <label className="space-y-1 text-[11px] text-[#cbd2de]">
                  <div className="flex justify-between">
                    <span>Font Size</span>
                    <span className="font-mono text-[#93c5fd]">{Math.round(hud.font_size)}px</span>
                  </div>
                  <input
                    type="range"
                    min={10}
                    max={28}
                    step={1}
                    value={hud.font_size}
                    onChange={(e) => patch({ font_size: Number(e.target.value) })}
                    className="w-full"
                  />
                </label>
                <label className="space-y-1 text-[11px] text-[#cbd2de]">
                  <div className="flex justify-between">
                    <span>Corner Radius</span>
                    <span className="font-mono text-[#93c5fd]">{Math.round(hud.corner_radius)}px</span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={16}
                    step={1}
                    value={hud.corner_radius}
                    onChange={(e) => patch({ corner_radius: Number(e.target.value) })}
                    className="w-full"
                  />
                </label>
              </div>
              <div className="grid grid-cols-2 gap-2 pt-1 text-[11px] text-[#cbd2de]">
                <label className="flex items-center gap-2 cursor-pointer">
                  <input type="checkbox" checked={hud.text_shadow} onChange={(e) => patch({ text_shadow: e.target.checked })} className="accent-[#3b82f6]" />
                  <span>Text Outline / Shadow (Best for Transparent)</span>
                </label>
                <label className="flex items-center gap-2 cursor-pointer">
                  <input type="checkbox" checked={hud.font_bold} onChange={(e) => patch({ font_bold: e.target.checked })} className="accent-[#3b82f6]" />
                  <span>Bold Chat Text</span>
                </label>
                <label className="flex items-center gap-2 cursor-pointer">
                  <input type="checkbox" checked={hud.show_badges} onChange={(e) => patch({ show_badges: e.target.checked })} className="accent-[#3b82f6]" />
                  <span>Show MOD/VIP Badges</span>
                </label>
                <label className="flex items-center gap-2 cursor-pointer">
                  <input type="checkbox" checked={hud.compact} onChange={(e) => patch({ compact: e.target.checked })} className="accent-[#3b82f6]" />
                  <span>Compact Message Spacing</span>
                </label>
                <label className="flex items-center gap-2 cursor-pointer">
                  <input type="checkbox" checked={hud.show_stats} onChange={(e) => patch({ show_stats: e.target.checked })} className="accent-[#3b82f6]" />
                  <span>Show Live Mini-Stats Strip</span>
                </label>
                <div className="flex items-center gap-2">
                  <span>Align:</span>
                  {(["left", "right"] as const).map((a) => (
                    <button
                      key={a}
                      onClick={() => patch({ align: a })}
                      className={`px-2 py-0.5 text-[10px] uppercase app-btn ${
                        hud.align === a ? "!bg-[#2563eb] !border-[#3b82f6] !text-white" : ""
                      }`}
                    >
                      {a}
                    </button>
                  ))}
                </div>
              </div>
            </div>

            {/* Border */}
            <div className="p-3 studio-card rounded-[3px] flex items-center justify-between gap-3 text-[11px]">
              <label className="flex items-center gap-2 text-[#cbd2de] cursor-pointer">
                <input type="checkbox" checked={hud.show_border} onChange={(e) => patch({ show_border: e.target.checked })} className="accent-[#3b82f6]" />
                <span>Show Border When Click-Through Locked</span>
              </label>
              <div className="flex items-center gap-1.5">
                <span className="text-[#9aa1ae]">Border Color</span>
                <input
                  type="color"
                  value={hud.border_color || "#3b82f6"}
                  onChange={(e) => patch({ border_color: e.target.value })}
                  className="w-7 h-6 bg-transparent border border-[#3c4250] rounded-[2px] cursor-pointer"
                />
              </div>
            </div>
          </div>

          {/* Right Live Preview over Simulated Game Background */}
          <div className="col-span-5 bg-[#15171c] p-4 flex flex-col gap-3">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-[#9aa1ae]">Live Overlay Preview</div>
            <div
              className="flex-1 rounded-[4px] border border-[#323742] p-3 flex flex-col justify-end relative overflow-hidden"
              style={{
                background:
                  "linear-gradient(135deg, #2b3a4a 0%, #1d2d3a 35%, #3a2d28 70%, #1c242b 100%)",
              }}
            >
              <div className="absolute top-2 left-2 text-[10px] font-mono text-white/40 uppercase">
                Simulated Game Screen
              </div>
              <div
                className="w-full overflow-hidden flex flex-col"
                style={{
                  backgroundColor: hexToRgba(hud.bg_color, hud.opacity),
                  borderRadius: hud.corner_radius,
                  border: hud.show_border ? `1px solid ${hud.border_color}` : "1px solid transparent",
                }}
              >
                {hud.show_stats && (
                  <div
                    className="px-2.5 py-1 text-[10px] font-mono flex items-center gap-2 border-b border-white/10"
                    style={{ textShadow: textShadowStyle }}
                  >
                    <span className="text-rose-400 font-bold">● LIVE 01:12:44</span>
                    <span className="text-sky-300">248 watching</span>
                    <span className="text-slate-200">6000k</span>
                  </div>
                )}
                <div
                  className={`p-2 flex flex-col ${hud.compact ? "gap-0.5" : "gap-1.5"}`}
                  style={{
                    fontSize: hud.font_size,
                    fontWeight: hud.font_bold ? 600 : 400,
                    textAlign: hud.align,
                    textShadow: textShadowStyle,
                  }}
                >
                  {SAMPLE_MSGS.map((m, i) => (
                    <div
                      key={i}
                      className={hud.compact ? "px-1.5 py-0.5 leading-tight" : "px-2 py-1 leading-snug"}
                      style={{
                        backgroundColor: hexToRgba(hud.msg_bg_color, hud.msg_bg_opacity),
                        borderRadius: Math.max(0, hud.corner_radius - 2),
                      }}
                    >
                      {hud.show_badges && m.badge && (
                        <span className="text-emerald-400 font-bold mr-1 text-[0.8em]">[{m.badge}]</span>
                      )}
                      <span
                        className="font-bold mr-1"
                        style={{ color: hud.use_custom_author_color ? hud.author_color : m.color }}
                      >
                        {m.author}:
                      </span>
                      <span style={{ color: hud.text_color }}>{m.text}</span>
                    </div>
                  ))}
                </div>
              </div>
            </div>

            <div className="space-y-1.5">
              <div className="grid grid-cols-2 gap-1.5">
                <button
                  onClick={() => patch({ visible: !hud.visible })}
                  className={`py-1.5 text-[11px] font-semibold flex items-center justify-center gap-1.5 ${
                    hud.visible ? "app-btn-primary" : "app-btn"
                  }`}
                >
                  <Eye className="w-3.5 h-3.5" />
                  {hud.visible ? "HUD Visible (Hide)" : "Show On-Game HUD"}
                </button>
                <button
                  onClick={() => patch({ locked: !hud.locked })}
                  className="py-1.5 text-[11px] app-btn flex items-center justify-center gap-1.5"
                >
                  {hud.locked ? <Lock className="w-3.5 h-3.5 text-amber-400" /> : <LockOpen className="w-3.5 h-3.5" />}
                  {hud.locked ? "Click-Through ON" : "Unlocked (Move)"}
                </button>
              </div>
              <button
                onClick={() => api.testChat().then(() => onToast("Sent test message to Chat HUD"))}
                className="w-full py-1.5 text-[11px] app-btn"
              >
                Send Test Message to Overlay
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
