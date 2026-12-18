import React, { useState } from "react";
import { Check, Power, RotateCcw, Save, Sliders, Trash2, X } from "lucide-react";
import type { VideoColorConfig, VideoColorPreset } from "../types";

interface Props {
  color: VideoColorConfig;
  presets: VideoColorPreset[];
  activePresetId: string;
  isLiveOrRec: boolean;
  onChangeColor: (next: VideoColorConfig, nextPresetId?: string) => void;
  onChangePresets: (nextPresets: VideoColorPreset[], nextActiveId?: string) => void;
  onToast: (msg: string) => void;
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

export function videoColorToCssFilter(c?: VideoColorConfig): string | undefined {
  if (!c || !c.enabled) return undefined;
  const b = Math.max(0.2, 1 + (c.brightness || 0));
  const ct = Math.max(0.2, c.contrast ?? 1);
  const s = Math.max(0, c.saturation ?? 1);
  const h = c.hue || 0;
  return `brightness(${b.toFixed(2)}) contrast(${ct.toFixed(2)}) saturate(${s.toFixed(2)}) hue-rotate(${h.toFixed(0)}deg)`;
}

export const ColorGradeModal: React.FC<Props> = ({
  color,
  presets,
  activePresetId,
  isLiveOrRec,
  onChangeColor,
  onChangePresets,
  onToast,
  onClose,
}) => {
  const c = { ...DEFAULT_VIDEO_COLOR, ...color };
  const [newName, setNewName] = useState("");

  const patchSlider = (p: Partial<VideoColorConfig>) => {
    onChangeColor({ ...c, enabled: true, ...p });
  };

  const toggleEnabled = () => {
    onChangeColor({ ...c, enabled: !c.enabled });
  };

  const resetSliders = () => {
    onChangeColor({ ...DEFAULT_VIDEO_COLOR, enabled: c.enabled }, "");
  };

  const saveNewPreset = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = newName.trim();
    if (!trimmed) return;
    const id = `cpre-${Date.now()}`;
    const preset: VideoColorPreset = {
      id,
      name: trimmed,
      brightness: c.brightness,
      contrast: c.contrast,
      saturation: c.saturation,
      gamma: c.gamma,
      hue: c.hue,
      sharpness: c.sharpness,
    };
    onChangePresets([...presets, preset], id);
    setNewName("");
    onToast(`Saved color preset "${trimmed}"`);
  };

  const applyPreset = (pr: VideoColorPreset) => {
    onChangeColor(
      {
        enabled: true,
        brightness: pr.brightness,
        contrast: pr.contrast,
        saturation: pr.saturation,
        gamma: pr.gamma,
        hue: pr.hue,
        sharpness: pr.sharpness,
      },
      pr.id
    );
  };

  const overwritePreset = (pr: VideoColorPreset) => {
    const updated = presets.map((item) =>
      item.id === pr.id
        ? {
            ...item,
            brightness: c.brightness,
            contrast: c.contrast,
            saturation: c.saturation,
            gamma: c.gamma,
            hue: c.hue,
            sharpness: c.sharpness,
          }
        : item
    );
    onChangePresets(updated, pr.id);
    onToast(`Updated preset "${pr.name}"`);
  };

  const deletePreset = (id: string) => {
    const rest = presets.filter((p) => p.id !== id);
    onChangePresets(rest, activePresetId === id ? "" : activePresetId);
  };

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
    { key: "sharpness", label: "Sharpness (next Rec/Stream)", min: 0.0, max: 2.0, step: 0.05, fmt: (v) => v.toFixed(2) },
  ];

  return (
    <aside
      onContextMenu={(e) => e.preventDefault()}
      className="w-80 shrink-0 dock-panel border-l border-[#14161a] text-[11px]"
    >
      <div className="dock-header">
        <span className="flex items-center gap-1.5">
          <Sliders className="w-3 h-3 text-[#60a5fa]" /> Live Color Grading
        </span>
        <div className="flex items-center gap-1">
          <button
            onClick={resetSliders}
            className="px-1.5 py-0.25 rounded-[2px] hover:bg-[#383e4b] text-[#9aa1ae] hover:text-white flex items-center gap-0.5 text-[10px]"
            title="Reset sliders to neutral"
          >
            <RotateCcw className="w-2.5 h-2.5" /> Reset
          </button>
          <button onClick={onClose} className="p-0.5 rounded-[2px] hover:bg-[#383e4b] text-[#9aa1ae]">
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      <div className="flex-1 overflow-y-auto p-2.5 space-y-3 bg-[#1d2026]">
        {/* Master Live ON / OFF Switch */}
        <button
          onClick={toggleEnabled}
          className={`w-full py-2 px-3 rounded-[3px] border font-semibold flex items-center justify-between transition ${
            c.enabled
              ? "bg-[#15803d]/35 border-[#22c55e] text-[#86efac]"
              : "bg-[#242830] border-[#383e4b] text-[#9aa1ae] hover:text-white"
          }`}
        >
          <span className="flex items-center gap-2">
            <Power className="w-3.5 h-3.5" />
            <span>Color Grading</span>
          </span>
          <span className="font-mono text-[10px] px-1.5 py-0.5 rounded-[2px] bg-black/30">
            {c.enabled ? (isLiveOrRec ? "LIVE ON" : "ON") : "OFF"}
          </span>
        </button>

        {/* Custom Saved Presets Manager */}
        <div className="p-2.5 rounded-[2px] studio-card space-y-2">
          <div className="flex items-center justify-between">
            <span className="text-[10px] font-semibold uppercase tracking-wider text-[#9aa1ae]">
              My Color Presets ({presets.length})
            </span>
            {c.enabled && (
              <button
                onClick={() => onChangeColor({ ...c, enabled: false }, "")}
                className="text-[10px] text-[#9aa1ae] hover:text-white"
              >
                Turn Off
              </button>
            )}
          </div>

          <form onSubmit={saveNewPreset} className="flex gap-1">
            <input
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
              placeholder="New preset name..."
              className="flex-1 min-w-0 studio-input px-2 py-1 text-[11px]"
            />
            <button
              type="submit"
              disabled={!newName.trim()}
              className="px-2 py-1 app-btn-primary flex items-center gap-1 text-[10px] font-semibold disabled:opacity-40"
              title="Save current sliders as a custom preset"
            >
              <Save className="w-3 h-3" /> Save
            </button>
          </form>

          {presets.length === 0 ? (
            <div className="text-[10px] text-[#7a8291] py-2 text-center">
              Adjust sliders below, enter a name, and click <b>Save</b> to create your own switchable color presets.
            </div>
          ) : (
            <div className="space-y-1 max-h-40 overflow-y-auto">
              {presets.map((pr) => {
                const isActive = c.enabled && activePresetId === pr.id;
                return (
                  <div
                    key={pr.id}
                    className={`flex items-center justify-between gap-1 px-2 py-1 rounded-[2px] border transition ${
                      isActive
                        ? "bg-[#2b5ea8] border-[#4b83d6] text-white"
                        : "bg-[#181b21] border-[#2e333e] text-[#d6dce6] hover:border-[#4b5365]"
                    }`}
                  >
                    <button
                      onClick={() => applyPreset(pr)}
                      className="flex-1 text-left truncate font-medium flex items-center gap-1.5"
                      title="Switch to this color preset live"
                    >
                      {isActive && <Check className="w-3 h-3 shrink-0" />}
                      <span className="truncate">{pr.name}</span>
                    </button>
                    <div className="flex items-center gap-0.5 shrink-0">
                      <button
                        onClick={() => overwritePreset(pr)}
                        className="p-0.5 rounded-[2px] hover:bg-black/25 text-[10px]"
                        title="Save current sliders to this preset"
                      >
                        <Save className="w-3 h-3" />
                      </button>
                      <button
                        onClick={() => deletePreset(pr.id)}
                        className="p-0.5 rounded-[2px] hover:bg-[#991b1b]"
                        title="Delete preset"
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {/* Live Sliders */}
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
                  onChange={(e) => patchSlider({ [s.key]: Number(e.target.value) })}
                  className="w-full"
                />
              </label>
            );
          })}
        </div>

        <div className="text-[10px] text-[#8d96a6] leading-relaxed">
          Changes apply <b>live in real time</b> while streaming (16:9 / 9:16) and recording (x264) without interrupting your broadcast.
        </div>
      </div>
    </aside>
  );
};
