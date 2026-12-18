export type StudioMode = "landscape" | "portrait" | "dual";

export interface SceneSource {
  id: string;
  type: "hdmi" | "webcam" | "image" | "video" | "text" | "browser" | "background";
  name: string;
  enabled: boolean;
  locked?: boolean;
  device?: string;
  x: number;
  y: number;
  width: number;
  height: number;
  crop_x?: number;
  crop_y?: number;
  crop_w?: number;
  crop_h?: number;
  opacity?: number;
  z_index: number;
  text?: string;
  font_size?: number;
  font_family?: string;
  color?: string;
  bg_color?: string;
  box_enabled?: boolean;
  box_padding?: number;
  asset_path?: string;
  loop?: boolean;
  url?: string;
  html_content?: string;
  refresh_fps?: number;
  live?: boolean;
}

export interface Scene {
  id: string;
  name: string;
  preset?: string;
  canvas_width: number;
  canvas_height: number;
  background_color: string;
  sources: SceneSource[];
}

export interface StreamTargetConfig {
  platform: string;
  rtmp_url: string;
  has_stream_key?: boolean;
  stream_key_masked?: string;
  width: number;
  height: number;
  fps: number;
  video_bitrate_kbps: number;
  audio_bitrate_kbps: number;
  encoder: string;
}

export interface VideoColorConfig {
  enabled: boolean;
  brightness: number;
  contrast: number;
  saturation: number;
  gamma: number;
  hue: number;
  sharpness: number;
}

export interface VideoColorPreset {
  id: string;
  name: string;
  brightness: number;
  contrast: number;
  saturation: number;
  gamma: number;
  hue: number;
  sharpness: number;
}

export interface StudioConfig {
  capture: {
    video_device: string;
    audio_device: string;
    input_format: string;
    width: number;
    height: number;
    fps: number;
    audio_sample_rate: number;
    audio_channels: number;
    auto_start: boolean;
  };
  video_color?: VideoColorConfig;
  video_color_presets?: VideoColorPreset[];
  active_color_preset_id?: string;
  audio: {
    master_volume: number;
    master_muted: boolean;
    mic_enabled: boolean;
    mic_volume: number;
    mic_muted: boolean;
    desktop_bridge_enabled: boolean;
    desktop_volume: number;
    desktop_muted: boolean;
    discord_enabled?: boolean;
    discord_volume?: number;
    discord_muted?: boolean;
    sync_offset_ms: number;
  };
  recording: {
    mode: "x264" | "vaapi" | "passthrough";
    container: "mkv" | "mp4";
    x264_preset?: string;
    x264_crf?: number;
    x264_fps?: number;
    vaapi_rc_mode?: "VBR" | "CBR" | "CQP";
    vaapi_qp?: number;
    vaapi_fps?: number;
    vaapi_bitrate_kbps?: number;
    audio_bitrate_kbps: number;
    storage_warn_gb?: number;
    storage_crit_gb?: number;
    filename_prefix: string;
    directory: string;
  };
  streaming: {
    landscape: StreamTargetConfig;
    portrait: StreamTargetConfig;
  };
  active_landscape_scene_id: string;
  active_portrait_scene_id: string;
  scenes: Scene[];
  portrait_scenes: Scene[];
}

export interface ChatMessage {
  seq: number;
  author: string;
  message: string;
  badge: string;
  color: string;
  superchat: string;
  ts: string;
}

export interface ChatStatus {
  connected: boolean;
  connecting: boolean;
  platform: string;
  target: string;
  title: string;
  viewer_count: number;
  latest_seq: number;
  error: string;
  messages: ChatMessage[];
}

export interface StreamMarker {
  id: string;
  time_str: string;
  elapsed_sec: number;
  source: string;
  label: string;
  created_at: string;
}

export interface StreamToolsStatus {
  brb_active: boolean;
  brb_text: string;
  brb_mute_audio: boolean;
  privacy_shield: boolean;
  privacy_text: string;
  countdown_active: boolean;
  countdown_remaining_sec: number;
  countdown_label: string;
  countdown_fullscreen: boolean;
  countdown_auto_hide: boolean;
  banner_active: boolean;
  banner_text: string;
  chat_on_stream: boolean;
  markers: StreamMarker[];
}

export interface CompressionStatus {
  active: boolean;
  source_filename: string;
  output_filename: string;
  preset: string;
  crf: number;
  progress_pct: number;
  speed: string;
  eta_sec: number;
  source_size_bytes: number;
  output_size_bytes: number;
  error: string;
  last_completed?: {
    source_filename: string;
    output_filename: string;
    source_size_bytes: number;
    output_size_bytes: number;
    saved_percent: number;
  } | null;
}

export interface StudioStatus {
  capture: {
    running: boolean;
    pid: number | null;
    device: string;
    audio_device: string;
    resolution: string;
    target_fps: number;
    actual_fps: number;
    video_frames: number;
    audio_packets: number;
    uptime_sec: number;
    restarts: number;
    last_error: string;
  };
  audio: {
    muted: boolean;
    volume: number;
    sync_offset_ms: number;
    av_sync_diff_ms: number;
    rms_l_db: number;
    rms_r_db: number;
    peak_l_db: number;
    peak_r_db: number;
    mic_connected: boolean;
    mic_rms_l_db: number;
    mic_rms_r_db: number;
    desktop_connected: boolean;
    desktop_rms_l_db: number;
    desktop_rms_r_db: number;
    discord_connected?: boolean;
    discord_rms_l_db?: number;
    discord_rms_r_db?: number;
    discord_mic_connected?: boolean;
  };
  recording: {
    active: boolean;
    paused: boolean;
    mode: string;
    filename: string;
    path: string;
    duration_sec: number;
    size_bytes: number;
    fps: number;
    speed: number;
    bitrate_kbps: number;
    dropped_frames: number;
    error: string;
  };
  streaming: {
    landscape: {
      active: boolean;
      duration_sec: number;
      fps: number;
      bitrate_kbps: number;
      speed: number;
      dropped_frames: number;
      scene_id: string;
      error: string;
    };
    portrait: {
      active: boolean;
      duration_sec: number;
      fps: number;
      bitrate_kbps: number;
      speed: number;
      dropped_frames: number;
      scene_id: string;
      error: string;
    };
  };
  compression: CompressionStatus;
  stream_tools: StreamToolsStatus;
  chat: ChatStatus;
  system: {
    cpu_percent: number;
    ram_used_mb: number;
    ram_total_mb: number;
    ram_percent: number;
    gpu: {
      device: string;
      driver: string;
      freq_mhz: number | null;
      max_freq_mhz: number | null;
    };
    storage: {
      free_gb: number;
      total_gb: number;
      used_percent: number;
      recordings_gb: number;
      warn_gb: number;
      crit_gb: number;
      warning_level: "ok" | "low" | "critical";
    };
  };
}

export interface RecordingItem {
  filename: string;
  path: string;
  size_bytes: number;
  modified_at: string;
  recording_active: boolean;
  codec?: string;
  duration_sec?: number;
}

export interface AssetItem {
  filename: string;
  url: string;
  size_bytes: number;
  kind: "image" | "video";
}

export interface DevicesInfo {
  video: Array<{ name: string; device: string }>;
  audio: Array<{ id: string; label: string }>;
  vaapi: Record<string, unknown>;
}
