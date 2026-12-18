use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SceneSource {
    pub id: String,
    #[serde(rename = "type")]
    pub source_type: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub device: Option<String>,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    #[serde(default = "default_w")]
    pub width: i32,
    #[serde(default = "default_h")]
    pub height: i32,
    #[serde(default)]
    pub crop_x: Option<i32>,
    #[serde(default)]
    pub crop_y: Option<i32>,
    #[serde(default)]
    pub crop_w: Option<i32>,
    #[serde(default)]
    pub crop_h: Option<i32>,
    #[serde(default)]
    pub opacity: Option<f32>,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub font_size: Option<i32>,
    #[serde(default)]
    pub font_family: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub bg_color: Option<String>,
    #[serde(default)]
    pub box_enabled: Option<bool>,
    #[serde(default)]
    pub box_padding: Option<i32>,
    #[serde(default)]
    pub asset_path: Option<String>,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(rename = "loop", default)]
    pub loop_video: Option<bool>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub html_content: Option<String>,
    #[serde(default)]
    pub refresh_fps: Option<f32>,
    #[serde(default)]
    pub live: Option<bool>,
}

fn default_true() -> bool {
    true
}
fn default_w() -> i32 {
    1920
}
fn default_h() -> i32 {
    1080
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Scene {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default = "default_w")]
    pub canvas_width: i32,
    #[serde(default = "default_h")]
    pub canvas_height: i32,
    #[serde(default = "default_bg")]
    pub background_color: String,
    #[serde(default)]
    pub sources: Vec<SceneSource>,
}

fn default_bg() -> String {
    "#090b0f".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CaptureStatus {
    pub running: bool,
    pub pid: Option<i64>,
    pub device: Option<String>,
    pub audio_device: Option<String>,
    pub resolution: Option<String>,
    pub target_fps: i32,
    pub actual_fps: f32,
    pub video_frames: u64,
    pub audio_packets: u64,
    pub uptime_sec: f32,
    pub restarts: u32,
    pub last_error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AudioStatus {
    pub muted: bool,
    pub volume: f32,
    pub sync_offset_ms: i32,
    pub av_sync_diff_ms: f32,
    pub rms_l_db: f32,
    pub rms_r_db: f32,
    pub peak_l_db: f32,
    pub peak_r_db: f32,
    #[serde(default)]
    pub mic_connected: bool,
    #[serde(default)]
    pub mic_rms_l_db: f32,
    #[serde(default)]
    pub mic_rms_r_db: f32,
    #[serde(default)]
    pub desktop_connected: bool,
    #[serde(default)]
    pub desktop_rms_l_db: f32,
    #[serde(default)]
    pub desktop_rms_r_db: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RecordingStatus {
    pub active: bool,
    #[serde(default)]
    pub paused: bool,
    pub mode: String,
    pub filename: String,
    pub path: String,
    pub duration_sec: f32,
    pub size_bytes: u64,
    pub fps: f32,
    pub speed: f32,
    pub bitrate_kbps: f32,
    pub dropped_frames: u64,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StreamHealth {
    pub active: bool,
    pub duration_sec: f32,
    pub fps: f32,
    pub bitrate_kbps: f32,
    pub speed: f32,
    pub dropped_frames: u64,
    pub scene_id: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StreamsStatus {
    pub landscape: StreamHealth,
    pub portrait: StreamHealth,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GpuInfo {
    pub device: String,
    pub driver: String,
    pub freq_mhz: Option<i32>,
    pub max_freq_mhz: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StorageStatus {
    #[serde(default)]
    pub free_gb: f32,
    #[serde(default)]
    pub total_gb: f32,
    #[serde(default)]
    pub used_percent: f32,
    #[serde(default)]
    pub recordings_gb: f32,
    #[serde(default)]
    pub warn_gb: f32,
    #[serde(default)]
    pub crit_gb: f32,
    #[serde(default)]
    pub warning_level: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CompressionCompleted {
    #[serde(default)]
    pub source_filename: String,
    #[serde(default)]
    pub output_filename: String,
    #[serde(default)]
    pub source_size_bytes: u64,
    #[serde(default)]
    pub output_size_bytes: u64,
    #[serde(default)]
    pub saved_percent: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CompressionStatus {
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub source_filename: String,
    #[serde(default)]
    pub output_filename: String,
    #[serde(default)]
    pub preset: String,
    #[serde(default)]
    pub crf: i32,
    #[serde(default)]
    pub progress_pct: f32,
    #[serde(default)]
    pub speed: String,
    #[serde(default)]
    pub eta_sec: f32,
    #[serde(default)]
    pub source_size_bytes: u64,
    #[serde(default)]
    pub output_size_bytes: u64,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub last_completed: Option<CompressionCompleted>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SystemStatus {
    pub cpu_percent: f32,
    pub ram_used_mb: f32,
    pub ram_total_mb: f32,
    pub ram_percent: f32,
    pub gpu: GpuInfo,
    #[serde(default)]
    pub storage: StorageStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ChatMessage {
    #[serde(default)]
    pub seq: u64,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub badge: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub superchat: String,
    #[serde(default)]
    pub ts: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ChatStatus {
    #[serde(default)]
    pub connected: bool,
    #[serde(default)]
    pub connecting: bool,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub viewer_count: u64,
    #[serde(default)]
    pub latest_seq: u64,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StreamMarker {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub time_str: String,
    #[serde(default)]
    pub elapsed_sec: f32,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StreamToolsStatus {
    #[serde(default)]
    pub brb_active: bool,
    #[serde(default)]
    pub brb_text: String,
    #[serde(default)]
    pub brb_mute_audio: bool,
    #[serde(default)]
    pub privacy_shield: bool,
    #[serde(default)]
    pub privacy_text: String,
    #[serde(default)]
    pub countdown_active: bool,
    #[serde(default)]
    pub countdown_remaining_sec: i32,
    #[serde(default)]
    pub countdown_label: String,
    #[serde(default)]
    pub countdown_fullscreen: bool,
    #[serde(default)]
    pub countdown_auto_hide: bool,
    #[serde(default)]
    pub banner_active: bool,
    #[serde(default)]
    pub banner_text: String,
    #[serde(default)]
    pub chat_on_stream: bool,
    #[serde(default)]
    pub markers: Vec<StreamMarker>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StudioStatus {
    pub capture: CaptureStatus,
    pub audio: AudioStatus,
    pub recording: RecordingStatus,
    pub streaming: StreamsStatus,
    #[serde(default)]
    pub compression: CompressionStatus,
    #[serde(default)]
    pub stream_tools: StreamToolsStatus,
    #[serde(default)]
    pub chat: ChatStatus,
    pub system: SystemStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RecordingItem {
    pub filename: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_at: String,
    pub recording_active: bool,
    #[serde(default)]
    pub codec: String,
    #[serde(default)]
    pub duration_sec: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AssetItem {
    pub filename: String,
    pub url: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AudioDevice {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VideoDevice {
    pub name: String,
    pub device: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DevicesInfo {
    pub video: Vec<VideoDevice>,
    pub audio: Vec<AudioDevice>,
    pub vaapi: Value,
}

pub fn parse_hex_color(hex: &str, default: [u8; 4]) -> [u8; 4] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        ) {
            return [r, g, b, 255];
        }
    } else if s.len() == 8 {
        if let (Ok(r), Ok(g), Ok(b), Ok(a)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
            u8::from_str_radix(&s[6..8], 16),
        ) {
            return [r, g, b, a];
        }
    }
    default
}

pub fn format_hex_rgba(rgba: [u8; 4]) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", rgba[0], rgba[1], rgba[2], rgba[3])
}
