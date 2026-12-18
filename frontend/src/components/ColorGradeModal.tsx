import React from "react";
import { RotateCcw, Sliders, Sparkles, X } from "lucide-react";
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

const PRESETS: Array<{ name: string; cfg: VideoColorConfig }> = [
  {
    name: "Neutral (Off)",
    cfg: { ...DEFAULT_VIDEO_COLOR },
  },
  {
    name: "Vibrant Gaming",
    cfg: { enabled: true, brightness: 0.02, contrast: 1.1, saturation: 1.32, gamma: 1.02, hue: 0, sharpness: 0.35 },
  },
  {
    name: "Esports Crisp",
    cfg: { enabled: true, brightness: 0.04, contrast: 1.16, saturation: 1.22, gamma: 1.08, hue: 0, sharpness: 0.6 },
  },
  {
    name: "Cinema Dark",
    cfg: { enabled: true, brightness: -0.04, contrast: 1.2, saturation: 1.1, gamma: 0.94, hue: -3, sharpness: 0.2 },
  },
  {
    name: "Bright & Warm",
    cfg: { enabled: true, brightness: 0.07, contrast: 1.06, saturation: 1.15, gamma: 1.06, hue: 5, sharpness: 0.15 },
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
    { key: "saturation", label: "Saturation / Digital Vibrance", min: 0.0, max: 2.5, step: 0.02, fmt: (v) => `${Math.round(v * 100)}%` },
    { key: "gamma", label: "Gamma (Midtones)", min: 0.5, max: 2.0, step: 0.02, fmt: (v) => v.toFixed(2) },
    { key: "hue", label: "Hue Shift", min: -180, max: 180, step: 1, fmt: (v) => `${Math.round(v)}°` },
    { key: "sharpness", label: "Sharpness (x264 & Stream)", min: 0.0, max: 2.0, step: 0.05, fmt: (v) => v.toFixed(2) },
  ];

  return (
    <div
      onContextMenu={(e) => e.preventDefault()}
      className="fixed inset-0 z-50 bg-black/55 flex items-center justify-end p-5 pointer-events-auto"
    >
      <div className="w-full max-w-md studio-panel border rounded-[4px] shadow-2xl flex flex-col overflow-hidden text-[12px]">
        <div className="h-9 px-3 bg-[#2a2e36] border-b border-[#14161a] flex items-center justify-between">
          <div className="flex items-center gap-2 font-semibold text-[#e2e5eb]">
            <Sliders className="w-4 h-4 text-[#60a5fa]" />
            <span>Recording &amp; Streaming Color Grading</span>
          </div>
          <div className="flex items-center gap-1.5">
            <button
              onClick={() => onChange({ ...DEFAULT_VIDEO_COLOR })}
              className="px-2 py-0.5 app-btn text-[11px] flex items-center gap-1"
            >
              <RotateCcw className="w-3 h-3" /> Reset
            </button>
            <button onClick={onClose} className="p-1 rounded-[2px] hover:bg-[#383e4b] text-[#9aa1ae]">
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        <div className="p-4 space-y-4">
          <div className="flex items-center justify-between p-2.5 rounded-[3px] studio-card">
            <label className="flex items-center gap-2 cursor-pointer font-semibold text-[#e2e5eb]">
              <input
                type="checkbox"
                checked={c.enabled}
                onChange={(e) => onChange({ ...c, enabled: e.target.checked })}
                className="w-3.5 h-3.5 accent-[#3b82f6]"
              />
              <span>Enable Color Grading on Recording &amp; Stream</span>
            </label>
            <span className={`text-[10px] font-mono px-1.5 py-0.5 rounded-[2px] ${c.enabled ? "bg-[#14532d]/40 text-[#86efac]" : "bg-[#14161b] text-[#8d96a6]"}`}>
              {c.enabled ? "ACTIVE" : "OFF"}
            </span>
          </div>

          <div className="space-y-1.5">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-[#9aa1ae]">Presets</div>
            <div className="flex flex-wrap gap-1.5">
              {PRESETS.map((pr) => (
                <button
                  key={pr.name}
                  onClick={() => onChange({ ...pr.cfg })}
                  className="px-2 py-1 app-btn text-[11px] flex items-center gap-1"
                >
                  <Sparkles className="w-3 h-3 text-[#60a5fa]" /> {pr.name}
                </button>
              ))}
            </div>
          </div>

          <div className="p-3 rounded-[3px] studio-card space-y-3">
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

          <p className="text-[11px] text-[#8d96a6]">
            Preview updates live on the left while you drag sliders. Changes apply automatically to every new Recording (x264 / VAAPI GPU) and 16:9 / 9:16 Stream (note: Raw MJPEG passthrough does not modify pixels).
          </p>
        </div>
      </div>
    </div>
  );
};
