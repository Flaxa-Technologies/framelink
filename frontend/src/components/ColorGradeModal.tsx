import React from "react";
import { RotateCcw, Sliders, X } from "lucide-react";
import type { VideoColorConfig } from "../types";

interface Props {
  color: VideoColorConfig;
  onChange: (next: VideoColorConfig) => void;
  onClose: () => void;
}

export const DEFAULT_VIDEO_COLOR: VideoColorConfig = {
  enabled: false,
  brightness: 0,
  contrast: 1,
  saturation: 1,
  gamma: 1,
  hue: 0,
  sharpness: 0,
};

const PRESETS: Array<{ name: string; tag: string; cfg: VideoColorConfig }> = [
  {
    name: "Neutral (Off)",
    tag: "Raw capture",
    cfg: { ...DEFAULT_VIDEO_COLOR },
  },
  {
    name: "The Last of Us",
    tag: "Gritty overgrown · deep filmic",
    cfg: { enabled: true, brightness: -0.03, contrast: 1.16, saturation: 1.18, gamma: 0.96, hue: -4, sharpness: 0.45 },
  },
  {
    name: "Uncharted",
    tag: "Golden sunlit · lush tropical",
    cfg: { enabled: true, brightness: 0.03, contrast: 1.12, saturation: 1.28, gamma: 1.03, hue: 5, sharpness: 0.35 },
  },
  {
    name: "Dark Caves / Horror",
    tag: "Lifts dark shadows clearly",
    cfg: { enabled: true, brightness: 0.06, contrast: 1.08, saturation: 1.08, gamma: 1.18, hue: 0, sharpness: 0.3 },
  },
  {
    name: "Cyberpunk Neon",
    tag: "Deep blacks · vibrant neon",
    cfg: { enabled: true, brightness: -0.05, contrast: 1.24, saturation: 1.42, gamma: 0.93, hue: -6, sharpness: 0.5 },
  },
  {
    name: "God of War / Nordic",
    tag: "Crisp snow · dramatic contrast",
    cfg: { enabled: true, brightness: 0.01, contrast: 1.18, saturation: 1.14, gamma: 0.98, hue: -2, sharpness: 0.4 },
  },
  {
    name: "RDR2 / Sunset",
    tag: "Warm golden hour cinema",
    cfg: { enabled: true, brightness: 0.02, contrast: 1.14, saturation: 1.2, gamma: 1.01, hue: 7, sharpness: 0.25 },
  },
  {
    name: "Competitive FPS",
    tag: "High vibrance · sharp edges",
    cfg: { enabled: true, brightness: 0.04, contrast: 1.14, saturation: 1.35, gamma: 1.06, hue: 0, sharpness: 0.65 },
  },
];

export function videoColorToCssFilter(c?: VideoColorConfig): string | undefined {
  if (!c || !c.enabled) return undefined;
  const b = Math.max(0.2, 1 + (c.brightness || 0));
  const ct = Math.max(0.2, c.contrast ?? 1);
  const s = Math.max(0, c.saturation ?? 1);
  const h = c.hue || 0;
  return `brightness(${b.toFixed(2)}) contrast(${ct.toFixed(2)}) saturate(${s.toFixed(2)}) hue-rotate(${h.toFixed(0)}deg)`;
}

export const ColorGradeModal: React.FC<Props> = ({ color, onChange, onClose }) => {
  const c = { ...DEFAULT_VIDEO_COLOR, ...color };
  const patch = (p: Partial<VideoColorConfig>) => onChange({ ...c, enabled: true, ...p });

  const sliders: Array<{
    key: keyof VideoColorConfig;
    label: string;
    min: number;
    max: number;
    step: number;
    fmt: (v: number) => string;
  }> = [
    { key: "brightness", label: "Brightness", min: -0.5, max: 0.5, step: 0.01, fmt: (v) => `${v >= 0 ? "+" : ""}${Math.round(v * 100)}%` },
    { key: "contrast", label: "Contrast", min: 0.5, max: 2.0, step: 0.02, fmt: (v) => `${Math.round(v * 100)}%` },
    { key: "saturation", label: "Saturation / Vibrance", min: 0.0, max: 2.5, step: 0.02, fmt: (v) => `${Math.round(v * 100)}%` },
    { key: "gamma", label: "Gamma (Shadow Lift)", min: 0.5, max: 2.0, step: 0.02, fmt: (v) => v.toFixed(2) },
    { key: "hue", label: "Hue / Warmth Shift", min: -180, max: 180, step: 1, fmt: (v) => `${Math.round(v)}°` },
    { key: "sharpness", label: "Sharpness", min: 0.0, max: 2.0, step: 0.05, fmt: (v) => v.toFixed(2) },
  ];

  return (
    <aside
      onContextMenu={(e) => e.preventDefault()}
      className="w-80 shrink-0 dock-panel border-l border-[#14161a] text-[11px]"
    >
      <div className="dock-header">
        <span className="flex items-center gap-1.5">
          <Sliders className="w-3 h-3 text-[#60a5fa]" /> Color Grading (Live)
        </span>
        <div className="flex items-center gap-1">
          <button
            onClick={() => onChange({ ...DEFAULT_VIDEO_COLOR })}
            className="px-1.5 py-0.25 rounded-[2px] hover:bg-[#383e4b] text-[#9aa1ae] hover:text-white flex items-center gap-0.5 text-[10px]"
            title="Reset all color sliders"
          >
            <RotateCcw className="w-2.5 h-2.5" /> Reset
          </button>
          <button onClick={onClose} className="p-0.5 rounded-[2px] hover:bg-[#383e4b] text-[#9aa1ae]">
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      <div className="flex-1 overflow-y-auto p-2.5 space-y-3 bg-[#1d2026]">
        <div className="flex items-center justify-between p-2 rounded-[2px] studio-card">
          <label className="flex items-center gap-2 cursor-pointer font-semibold text-[#e2e5eb]">
            <input
              type="checkbox"
              checked={c.enabled}
              onChange={(e) => onChange({ ...c, enabled: e.target.checked })}
              className="w-3.5 h-3.5 accent-[#3b82f6]"
            />
            <span>Apply to Rec &amp; Stream</span>
          </label>
          <span
            className={`text-[10px] font-mono px-1.5 py-0.5 rounded-[2px] ${
              c.enabled ? "bg-[#14532d]/40 text-[#86efac]" : "bg-[#14161b] text-[#8d96a6]"
            }`}
          >
            {c.enabled ? "ON" : "OFF"}
          </span>
        </div>

        {/* Game Environment Presets */}
        <div className="space-y-1.5">
          <div className="text-[10px] font-semibold uppercase tracking-wider text-[#9aa1ae]">
            Game Environment Presets
          </div>
          <div className="grid grid-cols-2 gap-1.5">
            {PRESETS.map((pr) => (
              <button
                key={pr.name}
                onClick={() => onChange({ ...pr.cfg })}
                className="p-1.5 text-left app-btn flex flex-col gap-0.5"
              >
                <span className="font-semibold text-[#e2e5eb] truncate">{pr.name}</span>
                <span className="text-[9px] text-[#8d96a6] truncate">{pr.tag}</span>
              </button>
            ))}
          </div>
        </div>

        {/* Fine Sliders */}
        <div className="p-2.5 rounded-[2px] studio-card space-y-2.5">
          {sliders.map((s) => {
            const val = Number(c[s.key] ?? 0);
            return (
              <label key={s.key} className="block space-y-1">
                <div className="flex justify-between text-[11px]">
                  <span className="text-[#cbd2de]">{s.label}</span>
                  <span className="font-mono text-[#93c5fd]">{s.fmt(val)}</span>
                </div>
                <input
                  type="range"
                  min={s.min}
                  max={s.max}
                  step={s.step}
                  value={val}
                  onChange={(e) => patch({ [s.key]: Number(e.target.value) })}
                  className="w-full"
                />
              </label>
            );
          })}
        </div>

        <div className="text-[10px] text-[#8d96a6] leading-relaxed">
          Preview updates live at full brightness while you adjust. Saved automatically to Ubuntu for x264, VAAPI GPU recordings, and 16:9 / 9:16 streams.
        </div>
      </div>
    </aside>
  );
};
