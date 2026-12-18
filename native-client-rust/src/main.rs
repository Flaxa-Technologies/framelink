#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod client;
mod diag;
mod hotkeys;
mod models;
mod panels;
mod ubuntu_setup;
mod updater;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Color32, ColorImage, Pos2, Rect, RichText, Rounding, Sense, Stroke, TextureHandle,
    TextureOptions, Vec2,
};
use egui_phosphor::regular as ic;
use serde_json::{json, Value};

use crate::audio::{spawn_audio_routing_supervisor, SharedAudioState};
use crate::client::{
    fetch_recordings, json_deep_merge, spawn_action_post, spawn_config_patch_worker,
    spawn_mjpeg_thread, spawn_refresh_capture, spawn_reload_all, spawn_stream_marker,
    spawn_stream_tools_put, spawn_telemetry_thread, DownloadTaskState, NetUiEvent, PlayerShared,
    SharedNetState,
};
use crate::hotkeys::{
    load_client_prefs, spawn_global_hotkey_thread, HotkeyBindings, HotkeyTarget, HotkeyTrigger,
    ShortcutAction,
};
use crate::models::{
    parse_hex_color, AssetItem, DevicesInfo, RecordingItem, Scene, SceneSource,
};
use crate::panels::{draw_level_bar, style_pill_button};
use crate::ubuntu_setup::{render_ubuntu_wizard_ui, UbuntuSetupState};
use crate::updater::{
    spawn_apply_self_update, spawn_check_for_updates, UpdateState, APP_VERSION,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StudioMode {
    Landscape,
    Portrait,
    Dual,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Stream,
    Output,
    AudioVideo,
    Shortcuts,
    Hardware,
}

pub struct DockVis {
    pub scenes: bool,
    pub sources: bool,
    pub mixer: bool,
    pub vertical: bool,
    pub transitions: bool,
    pub controls: bool,
}

impl Default for DockVis {
    fn default() -> Self {
        Self {
            scenes: true,
            sources: true,
            mixer: true,
            vertical: true,
            transitions: true,
            controls: true,
        }
    }
}

pub struct StreamStudioApp {
    pub(crate) net: Arc<SharedNetState>,
    pub(crate) net_tx: mpsc::Sender<NetUiEvent>,
    pub(crate) net_rx: mpsc::Receiver<NetUiEvent>,
    pub(crate) patch_tx: mpsc::Sender<Value>,
    pub(crate) audio: Arc<SharedAudioState>,
    pub(crate) dl_state: Arc<Mutex<DownloadTaskState>>,
    pub(crate) player: Arc<PlayerShared>,

    pub(crate) server_input: String,
    pub(crate) config_json: Option<Value>,
    pub(crate) devices: Option<DevicesInfo>,
    pub(crate) recordings: Vec<RecordingItem>,
    pub(crate) assets: Vec<AssetItem>,
    pub(crate) studio_mode: StudioMode,
    pub(crate) selected_source_id: Option<String>,
    pub(crate) zoom_mode: Option<f32>,
    pub(crate) show_guides: bool,
    pub(crate) always_on_top: bool,
    pub(crate) dock_height: f32,
    pub(crate) dock_vis: DockVis,

    pub(crate) preview_tex: Option<TextureHandle>,
    pub(crate) last_preview_seq: u64,
    pub(crate) player_tex: Option<TextureHandle>,
    pub(crate) last_player_seq: u64,
    pub(crate) overlay_tex_cache: HashMap<String, TextureHandle>,
    pub(crate) overlay_pending: Arc<Mutex<HashSet<String>>>,
    pub(crate) overlay_fetched: Arc<Mutex<HashMap<String, ColorImage>>>,
    pub(crate) last_live_overlay_tick: Instant,

    // Modals / floating windows
    pub(crate) show_props_win: bool,
    pub(crate) show_settings_win: bool,
    pub(crate) settings_tab: SettingsTab,
    pub(crate) show_recordings_win: bool,
    pub(crate) show_player_win: bool,
    pub(crate) show_audio_router_win: bool,
    pub(crate) show_stream_tools_win: bool,
    pub(crate) show_setup_wizard_win: bool,
    pub(crate) show_update_win: bool,
    pub(crate) updater: Arc<Mutex<UpdateState>>,
    pub(crate) ubuntu_setup: Arc<Mutex<UbuntuSetupState>>,
    pub(crate) show_game_chat_hud: bool,
    pub(crate) chat_hud_locked: bool,
    pub(crate) chat_hud_opacity: f32,
    pub(crate) chat_hud_font_size: f32,
    pub(crate) chat_hud_show_stats: bool,
    pub(crate) chat_platform_input: String,
    pub(crate) chat_target_input: String,
    pub(crate) banner_text_buf: String,
    pub(crate) brb_text_buf: String,
    pub(crate) privacy_text_buf: String,
    pub(crate) countdown_label_buf: String,
    pub(crate) countdown_mins_buf: i32,
    pub(crate) marker_label_buf: String,
    pub(crate) probe_text: Option<String>,
    pub(crate) status_toast: Option<(String, Instant)>,
    pub(crate) last_download_toast: Option<Instant>,

    // Shortcuts
    pub(crate) shortcuts: Arc<Mutex<HotkeyBindings>>,
    pub(crate) listening_shortcut: Option<HotkeyTarget>,
    pub(crate) hotkey_capture_paused: Arc<AtomicBool>,
    pub(crate) hotkey_rx: mpsc::Receiver<HotkeyTrigger>,

    // Inputs
    pub(crate) renaming_scene_id: Option<String>,
    pub(crate) rename_buf: String,
    pub(crate) land_key_buf: String,
    pub(crate) port_key_buf: String,
    pub(crate) drag_source: Option<(String, bool, Pos2, i32, i32, i32, i32)>,
    pub(crate) preview_fps_edit: u32,
    pub(crate) last_config_sync: Instant,
    pub(crate) ini_path: PathBuf,

    // Offline compression & storage alerts
    pub(crate) comp_crf: i32,
    pub(crate) comp_preset: String,
    pub(crate) comp_container: String,
    pub(crate) was_comp_active: bool,
    pub(crate) last_storage_warn_at: Option<Instant>,
}

fn configure_studio_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(7.0, 6.0);
    style.spacing.button_padding = Vec2::new(9.0, 5.0);
    style.spacing.window_margin = egui::Margin::same(10.0);

    let mut v = egui::Visuals::dark();
    v.window_fill = Color32::from_rgb(16, 21, 32);
    v.panel_fill = Color32::from_rgb(13, 17, 26);
    v.extreme_bg_color = Color32::from_rgb(9, 12, 19);
    v.window_rounding = Rounding::same(8.0);
    v.menu_rounding = Rounding::same(6.0);
    v.window_stroke = Stroke::new(1.0_f32, Color32::from_rgb(38, 49, 70));

    v.widgets.noninteractive.bg_fill = Color32::from_rgb(20, 26, 39);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(32, 42, 60));
    v.widgets.noninteractive.rounding = Rounding::same(6.0);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(203, 213, 225));

    v.widgets.inactive.bg_fill = Color32::from_rgb(27, 35, 51);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(44, 57, 82));
    v.widgets.inactive.rounding = Rounding::same(5.0);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(226, 232, 240));

    v.widgets.hovered.bg_fill = Color32::from_rgb(37, 49, 71);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248));
    v.widgets.hovered.rounding = Rounding::same(5.0);

    v.widgets.active.bg_fill = Color32::from_rgb(37, 99, 235);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(96, 165, 250));
    v.widgets.active.rounding = Rounding::same(5.0);

    v.selection.bg_fill = Color32::from_rgb(30, 64, 175);
    v.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248));

    style.visuals = v;
    ctx.set_style(style);
}

impl StreamStudioApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_studio_theme(&cc.egui_ctx);

        let mut fonts = egui::FontDefinitions::default();
        egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
        cc.egui_ctx.set_fonts(fonts);

        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        let ini_path = exe_dir.join("framelink_client.ini");
        let legacy_ini = exe_dir.join("stream_studio_client.ini");
        let prefs = if ini_path.exists() {
            load_client_prefs(&ini_path)
        } else if legacy_ini.exists() {
            load_client_prefs(&legacy_ini)
        } else {
            load_client_prefs(&ini_path)
        };
        let first_run = prefs.server_addr.trim().is_empty();
        let effective_addr = if first_run {
            "127.0.0.1:8090".to_string()
        } else {
            prefs.server_addr.clone()
        };
        let net = Arc::new(SharedNetState::new(effective_addr.clone()));
        net.preview_fps.store(prefs.preview_fps, Ordering::Relaxed);
        let audio = SharedAudioState::new();
        audio.update_cfg(|c| {
            c.mic_device = prefs.mic_device.clone();
            c.loopback_device = prefs.loopback_device.clone();
            c.hdmi_target_device = prefs.hdmi_target_device.clone();
            c.send_desktop_to_ubuntu = prefs.send_desktop_to_ubuntu;
            c.mic_noise_gate_db = prefs.mic_noise_gate_db;
        });

        let (net_tx, net_rx) = mpsc::channel();
        let (patch_tx, patch_rx) = mpsc::channel();

        spawn_telemetry_thread(net.clone(), cc.egui_ctx.clone());
        spawn_mjpeg_thread(net.clone(), cc.egui_ctx.clone());
        spawn_audio_routing_supervisor(audio.clone(), net.clone());
        spawn_config_patch_worker(net.clone(), patch_rx, net_tx.clone(), cc.egui_ctx.clone());

        let shortcuts = Arc::new(Mutex::new(HotkeyBindings {
            actions: prefs.shortcuts,
            scenes: prefs.scene_hotkeys,
            sources: prefs.source_hotkeys,
        }));
        let hotkey_capture_paused = Arc::new(AtomicBool::new(false));
        let (hotkey_tx, hotkey_rx) = mpsc::channel();
        spawn_global_hotkey_thread(
            shortcuts.clone(),
            hotkey_capture_paused.clone(),
            net.clone(),
            hotkey_tx,
            cc.egui_ctx.clone(),
        );

        let updater = Arc::new(Mutex::new(UpdateState::default()));
        spawn_check_for_updates(updater.clone(), cc.egui_ctx.clone(), true);
        let ubuntu_setup = Arc::new(Mutex::new(UbuntuSetupState::default()));

        let mut app = Self {
            net,
            net_tx,
            net_rx,
            patch_tx,
            audio,
            dl_state: Arc::new(Mutex::new(DownloadTaskState::default())),
            player: PlayerShared::new(),
            server_input: effective_addr,
            config_json: None,
            devices: None,
            recordings: Vec::new(),
            assets: Vec::new(),
            studio_mode: StudioMode::Landscape,
            selected_source_id: None,
            zoom_mode: None,
            show_guides: false,
            always_on_top: false,
            dock_height: prefs.dock_height,
            dock_vis: DockVis::default(),
            preview_tex: None,
            last_preview_seq: 0,
            player_tex: None,
            last_player_seq: 0,
            overlay_tex_cache: HashMap::new(),
            overlay_pending: Arc::new(Mutex::new(HashSet::new())),
            overlay_fetched: Arc::new(Mutex::new(HashMap::new())),
            last_live_overlay_tick: Instant::now(),
            show_props_win: false,
            show_settings_win: false,
            settings_tab: SettingsTab::Stream,
            show_recordings_win: false,
            show_player_win: false,
            show_audio_router_win: false,
            show_stream_tools_win: false,
            show_setup_wizard_win: first_run,
            show_update_win: false,
            updater,
            ubuntu_setup,
            show_game_chat_hud: false,
            chat_hud_locked: false,
            chat_hud_opacity: prefs.chat_hud_opacity,
            chat_hud_font_size: prefs.chat_hud_font_size,
            chat_hud_show_stats: prefs.chat_hud_show_stats,
            chat_platform_input: prefs.chat_platform,
            chat_target_input: prefs.chat_target,
            banner_text_buf: String::new(),
            brb_text_buf: "BE RIGHT BACK".to_string(),
            privacy_text_buf: "SCREEN HIDDEN".to_string(),
            countdown_label_buf: "STREAM STARTING SOON".to_string(),
            countdown_mins_buf: 5,
            marker_label_buf: String::new(),
            probe_text: None,
            status_toast: None,
            last_download_toast: None,
            shortcuts,
            listening_shortcut: None,
            hotkey_capture_paused,
            hotkey_rx,
            renaming_scene_id: None,
            rename_buf: String::new(),
            land_key_buf: String::new(),
            port_key_buf: String::new(),
            drag_source: None,
            preview_fps_edit: prefs.preview_fps,
            last_config_sync: Instant::now() - Duration::from_secs(10),
            ini_path,
            comp_crf: 20,
            comp_preset: "veryfast".to_string(),
            comp_container: "mkv".to_string(),
            was_comp_active: false,
            last_storage_warn_at: None,
        };
        app.reload_all(&cc.egui_ctx);
        app
    }

    pub(crate) fn toast(&mut self, msg: impl Into<String>) {
        self.status_toast = Some((msg.into(), Instant::now()));
    }

    pub(crate) fn refresh_capture_card(&mut self, ctx: &egui::Context) {
        self.toast("Scanning & reconnecting capture card...");
        spawn_refresh_capture(self.net.clone(), self.net_tx.clone(), ctx.clone());
    }

    pub(crate) fn reload_all(&mut self, ctx: &egui::Context) {
        spawn_reload_all(self.net.clone(), self.net_tx.clone(), ctx.clone());
        self.last_config_sync = Instant::now();
    }

    pub(crate) fn push_config_patch(&mut self, patch: Value) {
        if let Some(cfg) = &mut self.config_json {
            json_deep_merge(cfg, &patch);
        }
        let _ = self.patch_tx.send(patch);
    }

    fn process_net_events(&mut self) {
        while let Ok(ev) = self.net_rx.try_recv() {
            match ev {
                NetUiEvent::ConfigLoaded(v) => self.config_json = Some(v),
                NetUiEvent::DevicesLoaded(d) => self.devices = Some(d),
                NetUiEvent::RecordingsLoaded(r) => self.recordings = r,
                NetUiEvent::AssetsLoaded(a) => self.assets = a,
                NetUiEvent::ProbeLoaded(p) => self.probe_text = Some(p),
                NetUiEvent::DeletedRecording(fnm) => self.recordings.retain(|r| r.filename != fnm),
                NetUiEvent::AssetUploaded { src_id, filename } => {
                    self.overlay_tex_cache.remove(&filename);
                    self.update_source_in_active(&src_id, |s| s.asset_path = Some(filename));
                }
                NetUiEvent::BrowserRendered { src_id, rendered } => {
                    self.overlay_tex_cache.remove(&rendered);
                    self.update_source_in_active(&src_id, |s| s.asset_path = Some(rendered));
                }
                NetUiEvent::Toast(m) => self.toast(m),
            }
        }
    }

    pub(crate) fn edit_orientation(&self) -> &'static str {
        if self.studio_mode == StudioMode::Portrait {
            "portrait"
        } else {
            "landscape"
        }
    }

    pub(crate) fn get_scenes_list(&self, orient: &str) -> Vec<Scene> {
        let key = if orient == "portrait" { "portrait_scenes" } else { "scenes" };
        self.config_json
            .as_ref()
            .and_then(|c| c.get(key))
            .and_then(|v| serde_json::from_value::<Vec<Scene>>(v.clone()).ok())
            .unwrap_or_default()
    }

    pub(crate) fn get_active_scene_id(&self, orient: &str) -> String {
        let key = if orient == "portrait" {
            "active_portrait_scene_id"
        } else {
            "active_landscape_scene_id"
        };
        self.config_json
            .as_ref()
            .and_then(|c| c.get(key))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    }

    pub(crate) fn get_active_scene(&self, orient: &str) -> Option<Scene> {
        let list = self.get_scenes_list(orient);
        let id = self.get_active_scene_id(orient);
        list.iter().find(|s| s.id == id).cloned().or_else(|| list.into_iter().next())
    }

    pub(crate) fn save_scenes_list(&mut self, orient: &str, scenes: &[Scene], new_active_id: Option<&str>) {
        let list_key = if orient == "portrait" { "portrait_scenes" } else { "scenes" };
        let active_key = if orient == "portrait" {
            "active_portrait_scene_id"
        } else {
            "active_landscape_scene_id"
        };
        let mut patch = serde_json::Map::new();
        patch.insert(list_key.to_string(), serde_json::to_value(scenes).unwrap_or(Value::Null));
        if let Some(aid) = new_active_id {
            patch.insert(active_key.to_string(), Value::String(aid.to_string()));
        }
        self.push_config_patch(Value::Object(patch));
    }

    pub(crate) fn update_source_in_active(&mut self, src_id: &str, f: impl FnOnce(&mut SceneSource)) {
        let orient = self.edit_orientation().to_string();
        let mut scenes = self.get_scenes_list(&orient);
        let active_id = self.get_active_scene_id(&orient);
        if let Some(sc) = scenes.iter_mut().find(|s| s.id == active_id) {
            if let Some(src) = sc.sources.iter_mut().find(|s| s.id == src_id) {
                f(src);
            }
        }
        self.save_scenes_list(&orient, &scenes, None);
    }

    fn add_source_to_active(&mut self, stype: &str) {
        let orient = self.edit_orientation().to_string();
        let mut scenes = self.get_scenes_list(&orient);
        let active_id = self.get_active_scene_id(&orient);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(1);
        let id = format!("src-{}-{}", stype, ts);

        if let Some(sc) = scenes.iter_mut().find(|s| s.id == active_id) {
            let max_z = sc.sources.iter().map(|s| s.z_index).max().unwrap_or(0);
            let is_port = orient == "portrait";
            let src = match stype {
                "hdmi" => SceneSource {
                    id: id.clone(),
                    source_type: "hdmi".into(),
                    name: "HDMI Capture".into(),
                    enabled: true,
                    device: Some("/dev/video0".into()),
                    x: 0,
                    y: if is_port { 420 } else { 0 },
                    width: if is_port { 1080 } else { 1920 },
                    height: 1080,
                    crop_x: Some(if is_port { 420 } else { 0 }),
                    crop_y: Some(0),
                    crop_w: Some(if is_port { 1080 } else { 1920 }),
                    crop_h: Some(1080),
                    z_index: max_z + 1,
                    ..Default::default()
                },
                "text" => SceneSource {
                    id: id.clone(),
                    source_type: "text".into(),
                    name: "Text Overlay".into(),
                    enabled: true,
                    text: Some("STREAM LIVE".into()),
                    font_size: Some(40),
                    font_family: Some("sans-bold".into()),
                    color: Some("#f8fafc".into()),
                    bg_color: Some("#0f172acc".into()),
                    box_enabled: Some(true),
                    box_padding: Some(12),
                    x: 64,
                    y: 64,
                    width: 400,
                    height: 80,
                    z_index: max_z + 1,
                    ..Default::default()
                },
                "browser" => SceneSource {
                    id: id.clone(),
                    source_type: "browser".into(),
                    name: "Browser Overlay".into(),
                    enabled: true,
                    text: Some("STREAM HUD".into()),
                    subtitle: Some("Add a live URL or HTML in Properties".into()),
                    html_content: Some("<div style='padding:12px 18px;background:rgba(15,23,42,0.85);color:#e2e8f0;border:2px solid #38bdf8;border-radius:10px;font-family:sans-serif'><b style='color:#38bdf8'>LIVE HUD</b><br><small>Edit URL or HTML in Properties</small></div>".into()),
                    color: Some("#f8fafc".into()),
                    bg_color: Some("#0f172ad9".into()),
                    live: Some(false),
                    refresh_fps: Some(1.0),
                    x: 48,
                    y: if is_port { 1640 } else { 900 },
                    width: 480,
                    height: 110,
                    z_index: max_z + 1,
                    ..Default::default()
                },
                "video" => SceneSource {
                    id: id.clone(),
                    source_type: "video".into(),
                    name: "Video Overlay".into(),
                    enabled: true,
                    loop_video: Some(true),
                    opacity: Some(1.0),
                    x: 64,
                    y: 64,
                    width: 480,
                    height: 270,
                    z_index: max_z + 1,
                    ..Default::default()
                },
                _ => SceneSource {
                    id: id.clone(),
                    source_type: stype.into(),
                    name: if stype == "background" {
                        "Background".into()
                    } else if stype == "webcam" {
                        "Webcam".into()
                    } else {
                        "Image Overlay".into()
                    },
                    enabled: true,
                    device: if stype == "webcam" { Some("/dev/video2".into()) } else { None },
                    x: 0,
                    y: 0,
                    width: if stype == "background" { sc.canvas_width } else { 360 },
                    height: if stype == "background" { sc.canvas_height } else { 240 },
                    bg_color: Some("#111827".into()),
                    opacity: Some(1.0),
                    z_index: if stype == "background" { -1 } else { max_z + 1 },
                    ..Default::default()
                },
            };
            sc.sources.push(src);
        }
        self.save_scenes_list(&orient, &scenes, None);
        self.selected_source_id = Some(id);
        self.show_props_win = true;
    }

    fn delete_source(&mut self, src_id: &str) {
        let orient = self.edit_orientation().to_string();
        let mut scenes = self.get_scenes_list(&orient);
        let active_id = self.get_active_scene_id(&orient);
        if let Some(sc) = scenes.iter_mut().find(|s| s.id == active_id) {
            sc.sources.retain(|s| s.id != src_id);
        }
        self.save_scenes_list(&orient, &scenes, None);
        if self.selected_source_id.as_deref() == Some(src_id) {
            self.selected_source_id = None;
        }
    }

    fn transform_selected(&mut self, action: &str) {
        let Some(sid) = self.selected_source_id.clone() else { return };
        let orient = self.edit_orientation().to_string();
        let Some(sc) = self.get_active_scene(&orient) else { return };
        let cw = sc.canvas_width;
        let ch = sc.canvas_height;
        self.update_source_in_active(&sid, |src| match action {
            "fit" => {
                let sw = if src.source_type == "hdmi" { src.crop_w.unwrap_or(1920) } else { src.width } as f32;
                let sh = if src.source_type == "hdmi" { src.crop_h.unwrap_or(1080) } else { src.height } as f32;
                let ratio = sw / sh.max(1.0);
                let mut w = cw;
                let mut h = (cw as f32 / ratio).round() as i32;
                if h > ch {
                    h = ch;
                    w = (ch as f32 * ratio).round() as i32;
                }
                src.width = w;
                src.height = h;
                src.x = (cw - w) / 2;
                src.y = (ch - h) / 2;
            }
            "stretch" => {
                src.x = 0;
                src.y = 0;
                src.width = cw;
                src.height = ch;
            }
            "center" => {
                src.x = (cw - src.width) / 2;
                src.y = (ch - src.height) / 2;
            }
            "center_h" => src.x = (cw - src.width) / 2,
            "center_v" => src.y = (ch - src.height) / 2,
            "pip_br" => {
                src.width = (cw as f32 * 0.25).round() as i32;
                src.height = (src.width as f32 * 9.0 / 16.0).round() as i32;
                src.x = cw - src.width - 36;
                src.y = ch - src.height - 36;
            }
            "pip_bl" => {
                src.width = (cw as f32 * 0.25).round() as i32;
                src.height = (src.width as f32 * 9.0 / 16.0).round() as i32;
                src.x = 36;
                src.y = ch - src.height - 36;
            }
            "pip_tr" => {
                src.width = (cw as f32 * 0.25).round() as i32;
                src.height = (src.width as f32 * 9.0 / 16.0).round() as i32;
                src.x = cw - src.width - 36;
                src.y = 36;
            }
            "reset" => {
                if src.source_type == "hdmi" {
                    if cw < ch {
                        src.crop_x = Some(420);
                        src.crop_y = Some(0);
                        src.crop_w = Some(1080);
                        src.crop_h = Some(1080);
                        src.x = 0;
                        src.y = 420;
                        src.width = 1080;
                        src.height = 1080;
                    } else {
                        src.crop_x = Some(0);
                        src.crop_y = Some(0);
                        src.crop_w = Some(1920);
                        src.crop_h = Some(1080);
                        src.x = 0;
                        src.y = 0;
                        src.width = 1920;
                        src.height = 1080;
                    }
                }
            }
            _ => {}
        });
    }

    fn duplicate_selected_source(&mut self) {
        let Some(sid) = self.selected_source_id.clone() else { return };
        let orient = self.edit_orientation().to_string();
        let mut scenes = self.get_scenes_list(&orient);
        let active_id = self.get_active_scene_id(&orient);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(1);
        let mut new_id = None;
        if let Some(sc) = scenes.iter_mut().find(|s| s.id == active_id) {
            if let Some(src) = sc.sources.iter().find(|s| s.id == sid).cloned() {
                let mut copy = src;
                let nid = format!("src-copy-{}", ts);
                copy.id = nid.clone();
                copy.name = format!("{} (Copy)", copy.name);
                copy.x += 32;
                copy.y += 32;
                copy.z_index = sc.sources.iter().map(|s| s.z_index).max().unwrap_or(0) + 1;
                sc.sources.push(copy);
                new_id = Some(nid);
            }
        }
        if let Some(nid) = new_id {
            self.save_scenes_list(&orient, &scenes, None);
            self.selected_source_id = Some(nid);
        }
    }

    fn toggle_recording(&mut self, ctx: &egui::Context) {
        let base = self.net.base_url();
        let rec_active = self.net.status.lock().unwrap().recording.active;
        if rec_active {
            spawn_action_post(
                format!("{}/api/recording/stop", base),
                Some("Recording saved".into()),
                "Stop recording failed".into(),
                Some(base),
                self.net_tx.clone(),
                ctx.clone(),
            );
        } else {
            let orient = self.edit_orientation();
            let sid = self.get_active_scene_id(orient);
            let mode = self
                .config_json
                .as_ref()
                .and_then(|c| c.get("recording"))
                .and_then(|r| r.get("mode"))
                .and_then(|m| m.as_str())
                .unwrap_or("passthrough");
            let url = format!(
                "{}/api/recording/start?mode={}&orientation={}&scene_id={}",
                base, mode, orient, sid
            );
            spawn_action_post(
                url,
                Some("Recording started".into()),
                "Start recording failed".into(),
                None,
                self.net_tx.clone(),
                ctx.clone(),
            );
        }
    }

    fn toggle_pause_recording(&mut self, ctx: &egui::Context) {
        let base = self.net.base_url();
        let st = self.net.status.lock().unwrap().recording.clone();
        if !st.active {
            return;
        }
        let endpoint = if st.paused { "resume" } else { "pause" };
        let msg = if st.paused { "Recording resumed" } else { "Recording paused" };
        spawn_action_post(
            format!("{}/api/recording/{}", base, endpoint),
            Some(msg.into()),
            "Pause/Resume failed".into(),
            None,
            self.net_tx.clone(),
            ctx.clone(),
        );
    }

    fn toggle_stream(&mut self, target: &str, ctx: &egui::Context) {
        let base = self.net.base_url();
        let st = self.net.status.lock().unwrap().clone();
        let active = if target == "portrait" { st.streaming.portrait.active } else { st.streaming.landscape.active };
        if active {
            spawn_action_post(
                format!("{}/api/stream/{}/stop", base, target),
                Some(format!("Stopped {} stream", target)),
                "Stop stream failed".into(),
                None,
                self.net_tx.clone(),
                ctx.clone(),
            );
        } else {
            let sid = self.get_active_scene_id(target);
            spawn_action_post(
                format!("{}/api/stream/{}/start?scene_id={}", base, target, sid),
                Some(format!("Started {} stream", target)),
                "Start stream failed".into(),
                None,
                self.net_tx.clone(),
                ctx.clone(),
            );
        }
    }

    fn process_shortcuts(&mut self, ctx: &egui::Context) {
        while let Ok(trig) = self.hotkey_rx.try_recv() {
            match trig {
                HotkeyTrigger::Action(act) => match act {
                    ShortcutAction::RecToggle => self.toggle_recording(ctx),
                    ShortcutAction::RecPause => self.toggle_pause_recording(ctx),
                    ShortcutAction::StreamLandToggle => self.toggle_stream("landscape", ctx),
                    ShortcutAction::StreamPortToggle => self.toggle_stream("portrait", ctx),
                    ShortcutAction::MuteMaster => {
                        let muted = self
                            .config_json
                            .as_ref()
                            .and_then(|c| c["audio"]["master_muted"].as_bool())
                            .unwrap_or(false);
                        self.push_config_patch(json!({ "audio": { "master_muted": !muted } }));
                        self.toast(if !muted { "HDMI Audio Muted" } else { "HDMI Audio Unmuted" });
                    }
                    ShortcutAction::MuteMic => {
                        let mut now_muted = false;
                        self.audio.update_cfg(|c| {
                            c.mic_muted = !c.mic_muted;
                            now_muted = c.mic_muted;
                        });
                        self.toast(if now_muted { "Windows Mic Muted" } else { "Windows Mic Unmuted" });
                    }
                    ShortcutAction::NextScene => {
                        let orient = self.edit_orientation();
                        let list = self.get_scenes_list(orient);
                        if list.len() > 1 {
                            let cur = self.get_active_scene_id(orient);
                            let idx = list.iter().position(|s| s.id == cur).unwrap_or(0);
                            let next_sc = &list[(idx + 1) % list.len()];
                            let key = if orient == "portrait" { "active_portrait_scene_id" } else { "active_landscape_scene_id" };
                            self.push_config_patch(json!({ key: next_sc.id }));
                            self.toast(format!("Scene: {}", next_sc.name));
                        }
                    }
                    ShortcutAction::ToggleChatHud => {
                        self.show_game_chat_hud = !self.show_game_chat_hud;
                        self.toast(if self.show_game_chat_hud {
                            "Game Chat HUD Shown"
                        } else {
                            "Game Chat HUD Hidden"
                        });
                    }
                    ShortcutAction::ToggleChatHudLock => {
                        self.chat_hud_locked = !self.chat_hud_locked;
                        self.toast(if self.chat_hud_locked {
                            "Game Chat HUD Locked (Click-Through ON)"
                        } else {
                            "Game Chat HUD Unlocked (Drag/Resize Mode)"
                        });
                    }
                    ShortcutAction::ToggleBrb => {
                        let cur = self.net.status.lock().unwrap().stream_tools.brb_active;
                        let next = !cur;
                        spawn_stream_tools_put(
                            self.net.base_url(),
                            json!({ "brb_active": next }),
                            Some(if next { "BRB Screen ON (Stream stays LIVE)".into() } else { "BRB Screen OFF — Back Live!".into() }),
                            self.net_tx.clone(),
                            ctx.clone(),
                        );
                    }
                    ShortcutAction::TogglePrivacyShield => {
                        let cur = self.net.status.lock().unwrap().stream_tools.privacy_shield;
                        let next = !cur;
                        spawn_stream_tools_put(
                            self.net.base_url(),
                            json!({ "privacy_shield": next }),
                            Some(if next { "Privacy Shield ON — Screen Hidden!".into() } else { "Privacy Shield OFF".into() }),
                            self.net_tx.clone(),
                            ctx.clone(),
                        );
                    }
                    ShortcutAction::DropMarker => {
                        spawn_stream_marker(
                            self.net.base_url(),
                            "Hotkey Highlight".to_string(),
                            self.net_tx.clone(),
                            ctx.clone(),
                        );
                    }
                },
                HotkeyTrigger::SwitchScene(scene_id) => {
                    for orient in ["landscape", "portrait"] {
                        let list = self.get_scenes_list(orient);
                        if let Some(sc) = list.iter().find(|s| s.id == scene_id) {
                            let key = if orient == "portrait" { "active_portrait_scene_id" } else { "active_landscape_scene_id" };
                            self.selected_source_id = None;
                            self.push_config_patch(json!({ key: sc.id }));
                            self.toast(format!("Scene: {}", sc.name));
                            break;
                        }
                    }
                }
                HotkeyTrigger::ToggleSource(src_id) => {
                    for orient in ["landscape", "portrait"] {
                        let mut list = self.get_scenes_list(orient);
                        let mut toggled_info: Option<(String, bool)> = None;
                        for sc in &mut list {
                            if let Some(src) = sc.sources.iter_mut().find(|s| s.id == src_id) {
                                src.enabled = !src.enabled;
                                toggled_info = Some((src.name.clone(), src.enabled));
                                break;
                            }
                        }
                        if let Some((name, now_on)) = toggled_info {
                            self.save_scenes_list(orient, &list, None);
                            self.toast(format!("{}: {}", if now_on { "Shown" } else { "Hidden" }, name));
                            break;
                        }
                    }
                }
            }
        }
    }

    fn ensure_overlay_texture(&mut self, ctx: &egui::Context, asset_name: &str, force_refresh: bool) -> Option<&TextureHandle> {
        {
            let mut fetched = self.overlay_fetched.lock().unwrap();
            if let Some(img) = fetched.remove(asset_name) {
                let tex = ctx.load_texture(format!("ov_{}", asset_name), img, TextureOptions::LINEAR);
                self.overlay_tex_cache.insert(asset_name.to_string(), tex);
            }
        }

        if force_refresh || !self.overlay_tex_cache.contains_key(asset_name) {
            let mut pend = self.overlay_pending.lock().unwrap();
            if pend.insert(asset_name.to_string()) {
                let name_s = asset_name.to_string();
                let url = format!("{}/media/{}", self.net.base_url(), name_s);
                let pend_ref = self.overlay_pending.clone();
                let fetched_ref = self.overlay_fetched.clone();
                let ctx_c = ctx.clone();
                thread::spawn(move || {
                    if let Ok(resp) = ureq::get(&url).timeout(Duration::from_secs(5)).call() {
                        let mut bytes = Vec::new();
                        if std::io::Read::read_to_end(&mut resp.into_reader(), &mut bytes).is_ok() {
                            if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                                let rgba = dyn_img.to_rgba8();
                                let sz = [rgba.width() as usize, rgba.height() as usize];
                                let ci = ColorImage::from_rgba_unmultiplied(sz, rgba.as_raw());
                                fetched_ref.lock().unwrap().insert(name_s.clone(), ci);
                                ctx_c.request_repaint();
                            }
                        }
                    }
                    pend_ref.lock().unwrap().remove(&name_s);
                });
            }
        }

        self.overlay_tex_cache.get(asset_name)
    }

    fn draw_preview_canvas(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, orient: &str, interactive: bool) {
        let Some(scene) = self.get_active_scene(orient) else {
            ui.centered_and_justified(|ui| ui.label("No scene loaded"));
            return;
        };

        let avail = ui.available_size();
        let cw = scene.canvas_width.max(1) as f32;
        let ch = scene.canvas_height.max(1) as f32;
        let fit_scale = ((avail.x - 20.0) / cw).min((avail.y - 20.0) / ch).max(0.05);
        let scale = self.zoom_mode.unwrap_or(fit_scale);
        let disp_size = Vec2::new(cw * scale, ch * scale);

        let (outer_rect, _) = ui.allocate_exact_size(avail, Sense::hover());
        let bg_rgba = parse_hex_color(&scene.background_color, [9, 11, 15, 255]);
        let canvas_pos = Pos2::new(
            outer_rect.center().x - disp_size.x * 0.5,
            outer_rect.center().y - disp_size.y * 0.5,
        );
        let canvas_rect = Rect::from_min_size(canvas_pos, disp_size);

        let painter = ui.painter_at(outer_rect);
        painter.rect_filled(outer_rect, 0.0, Color32::from_rgb(9, 12, 18));
        painter.rect_filled(
            canvas_rect,
            0.0,
            Color32::from_rgba_unmultiplied(bg_rgba[0], bg_rgba[1], bg_rgba[2], 255),
        );

        let mut sources = scene.sources.clone();
        sources.sort_by_key(|s| s.z_index);

        let cap_st = self.net.status.lock().unwrap().capture.clone();
        let cap_running = cap_st.running;
        let prev_on = self.net.preview_enabled.load(Ordering::Relaxed);
        let live_tick = self.last_live_overlay_tick.elapsed() >= Duration::from_secs(2);
        if live_tick {
            self.last_live_overlay_tick = Instant::now();
        }

        for src in &sources {
            if !src.enabled {
                continue;
            }
            let srect = Rect::from_min_size(
                Pos2::new(canvas_rect.min.x + src.x as f32 * scale, canvas_rect.min.y + src.y as f32 * scale),
                Vec2::new(src.width as f32 * scale, src.height as f32 * scale),
            );

            if src.source_type == "hdmi" {
                if cap_running && prev_on {
                    if let Some(tex) = &self.preview_tex {
                        let cx = src.crop_x.unwrap_or(0) as f32 / 1920.0;
                        let cy = src.crop_y.unwrap_or(0) as f32 / 1080.0;
                        let cw_u = src.crop_w.unwrap_or(1920) as f32 / 1920.0;
                        let ch_v = src.crop_h.unwrap_or(1080) as f32 / 1080.0;
                        let uv = Rect::from_min_max(Pos2::new(cx, cy), Pos2::new(cx + cw_u, cy + ch_v));
                        painter.image(tex.id(), srect, uv, Color32::WHITE);
                    } else {
                        painter.rect_filled(srect, 0.0, Color32::from_rgb(15, 19, 28));
                    }
                } else {
                    painter.rect_filled(srect, 0.0, Color32::from_rgb(14, 17, 24));
                    let msg = if cap_running {
                        "Preview Paused".to_string()
                    } else if !cap_st.last_error.is_empty() {
                        format!("Capture Disconnected\n{}\nClick 'Refresh Capture' after checking USB cable (auto-retrying every 3s)", cap_st.last_error)
                    } else {
                        "Capture Idle — Click 'Refresh Capture' to scan USB capture card".to_string()
                    };
                    painter.text(
                        srect.center(),
                        egui::Align2::CENTER_CENTER,
                        msg,
                        egui::FontId::proportional(13.0),
                        if cap_running { Color32::GRAY } else { Color32::from_rgb(251, 191, 36) },
                    );
                }
            } else if src.source_type == "text" {
                if src.box_enabled.unwrap_or(src.bg_color.is_some()) {
                    let bc = parse_hex_color(src.bg_color.as_deref().unwrap_or("#0f172acc"), [15, 23, 42, 200]);
                    painter.rect_filled(
                        srect,
                        3.0,
                        Color32::from_rgba_unmultiplied(bc[0], bc[1], bc[2], bc[3]),
                    );
                }
                let tc = parse_hex_color(src.color.as_deref().unwrap_or("#f8fafc"), [248, 250, 252, 255]);
                let fsize = (src.font_size.unwrap_or(32) as f32 * scale).max(9.0);
                painter.text(
                    srect.min + Vec2::new(6.0, 4.0),
                    egui::Align2::LEFT_TOP,
                    src.text.as_deref().unwrap_or("Text"),
                    egui::FontId::proportional(fsize),
                    Color32::from_rgba_unmultiplied(tc[0], tc[1], tc[2], tc[3]),
                );
            } else if src.source_type == "image" || src.source_type == "browser" {
                let default_asset = if src.source_type == "browser" {
                    format!("browser_{}.png", src.id)
                } else {
                    String::new()
                };
                let asset = src.asset_path.as_deref().unwrap_or(&default_asset);
                let is_live_browser = src.source_type == "browser" && src.live.unwrap_or(false) && live_tick;
                if !asset.is_empty() {
                    if let Some(tex) = self.ensure_overlay_texture(ctx, asset, is_live_browser) {
                        let alpha = (src.opacity.unwrap_or(1.0).clamp(0.05, 1.0) * 255.0) as u8;
                        painter.image(
                            tex.id(),
                            srect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::from_rgba_unmultiplied(255, 255, 255, alpha),
                        );
                    } else {
                        painter.rect_filled(srect, 4.0, Color32::from_rgba_unmultiplied(15, 23, 42, 190));
                        painter.rect_stroke(srect, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)));
                        painter.text(srect.center(), egui::Align2::CENTER_CENTER, &src.name, egui::FontId::proportional(12.0), Color32::WHITE);
                    }
                } else {
                    painter.rect_filled(srect, 4.0, Color32::from_rgba_unmultiplied(15, 23, 42, 180));
                    painter.rect_stroke(srect, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)));
                    painter.text(srect.center(), egui::Align2::CENTER_CENTER, format!("{} (Click Properties)", src.name), egui::FontId::proportional(12.0), Color32::LIGHT_GRAY);
                }
            } else if src.source_type == "video" {
                painter.rect_filled(srect, 4.0, Color32::from_rgba_unmultiplied(30, 27, 75, 175));
                painter.rect_stroke(srect, 4.0, Stroke::new(1.5_f32, Color32::from_rgb(167, 139, 250)));
                let label = src.asset_path.as_deref().filter(|s| !s.is_empty()).unwrap_or("Pick Video in Properties");
                painter.text(
                    srect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{} {}", ic::FILM_SLATE, label),
                    egui::FontId::proportional(12.0),
                    Color32::WHITE,
                );
            } else {
                let bc = parse_hex_color(src.bg_color.as_deref().unwrap_or("#1e293b"), [30, 41, 59, 200]);
                painter.rect_filled(srect, 3.0, Color32::from_rgba_unmultiplied(bc[0], bc[1], bc[2], 190));
                painter.rect_stroke(srect, 3.0, Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)));
                painter.text(srect.center(), egui::Align2::CENTER_CENTER, &src.name, egui::FontId::proportional(12.0), Color32::WHITE);
            }

            if interactive && self.selected_source_id.as_deref() == Some(src.id.as_str()) {
                painter.rect_stroke(srect, 0.0, Stroke::new(2.0_f32, Color32::from_rgb(56, 189, 248)));
                let handle = Rect::from_min_size(srect.max - Vec2::splat(11.0), Vec2::splat(11.0));
                painter.rect_filled(handle, 1.0, Color32::from_rgb(56, 189, 248));
            }
        }

        if self.show_guides {
            let gcol = Color32::from_rgba_unmultiplied(255, 255, 255, 35);
            painter.line_segment([Pos2::new(canvas_rect.min.x + disp_size.x / 3.0, canvas_rect.min.y), Pos2::new(canvas_rect.min.x + disp_size.x / 3.0, canvas_rect.max.y)], Stroke::new(1.0_f32, gcol));
            painter.line_segment([Pos2::new(canvas_rect.min.x + disp_size.x * 2.0 / 3.0, canvas_rect.min.y), Pos2::new(canvas_rect.min.x + disp_size.x * 2.0 / 3.0, canvas_rect.max.y)], Stroke::new(1.0_f32, gcol));
            painter.line_segment([Pos2::new(canvas_rect.min.x, canvas_rect.min.y + disp_size.y / 3.0), Pos2::new(canvas_rect.max.x, canvas_rect.min.y + disp_size.y / 3.0)], Stroke::new(1.0_f32, gcol));
            painter.line_segment([Pos2::new(canvas_rect.min.x, canvas_rect.min.y + disp_size.y * 2.0 / 3.0), Pos2::new(canvas_rect.max.x, canvas_rect.min.y + disp_size.y * 2.0 / 3.0)], Stroke::new(1.0_f32, gcol));
        }

        // Mirror active live Stream Tools (Privacy Shield / BRB / Countdown / Banner) on studio canvas
        let st_tools = self.net.status.lock().unwrap().stream_tools.clone();
        if st_tools.privacy_shield {
            painter.rect_filled(canvas_rect, 0.0, Color32::from_rgba_unmultiplied(8, 10, 16, 240));
            painter.text(
                canvas_rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("{} PRIVACY SHIELD ACTIVE\n{}", ic::EYE_SLASH, st_tools.privacy_text),
                egui::FontId::proportional((24.0 * scale).clamp(14.0, 32.0)),
                Color32::from_rgb(248, 113, 113),
            );
        } else if st_tools.brb_active {
            painter.rect_filled(canvas_rect, 0.0, Color32::from_rgba_unmultiplied(11, 16, 28, 240));
            painter.text(
                canvas_rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("{} {}\n(Stream stays LIVE)", ic::PAUSE, st_tools.brb_text),
                egui::FontId::proportional((26.0 * scale).clamp(14.0, 34.0)),
                Color32::from_rgb(251, 191, 36),
            );
        } else if st_tools.countdown_active && st_tools.countdown_remaining_sec > 0 {
            let mins = st_tools.countdown_remaining_sec / 60;
            let secs = st_tools.countdown_remaining_sec % 60;
            if st_tools.countdown_fullscreen {
                painter.rect_filled(canvas_rect, 0.0, Color32::from_rgba_unmultiplied(10, 14, 24, 232));
                painter.text(
                    canvas_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{}\n{:02}:{:02}", st_tools.countdown_label, mins, secs),
                    egui::FontId::proportional((30.0 * scale).clamp(16.0, 42.0)),
                    Color32::from_rgb(56, 189, 248),
                );
            } else {
                let badge = Rect::from_min_size(canvas_rect.min + Vec2::new(12.0, 12.0), Vec2::new(190.0, 30.0));
                painter.rect_filled(badge, 6.0, Color32::from_rgba_unmultiplied(15, 23, 42, 220));
                painter.rect_stroke(badge, 6.0, Stroke::new(1.0, Color32::from_rgb(56, 189, 248)));
                painter.text(
                    badge.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{} {:02}:{:02}", ic::CLOCK_COUNTDOWN, mins, secs),
                    egui::FontId::monospace(13.0),
                    Color32::WHITE,
                );
            }
        }
        if st_tools.banner_active && !st_tools.banner_text.trim().is_empty() && !st_tools.privacy_shield && !st_tools.brb_active {
            let bh = (32.0 * scale).clamp(18.0, 36.0);
            let brect = Rect::from_min_max(
                Pos2::new(canvas_rect.min.x + 12.0, canvas_rect.max.y - bh - 10.0),
                Pos2::new(canvas_rect.max.x - 12.0, canvas_rect.max.y - 10.0),
            );
            painter.rect_filled(brect, 5.0, Color32::from_rgba_unmultiplied(11, 17, 30, 215));
            painter.text(
                brect.left_center() + Vec2::new(10.0, 0.0),
                egui::Align2::LEFT_CENTER,
                &st_tools.banner_text,
                egui::FontId::proportional((18.0 * scale).clamp(11.0, 20.0)),
                Color32::from_rgb(241, 245, 249),
            );
        }
        painter.rect_stroke(canvas_rect, 0.0, Stroke::new(1.0_f32, Color32::from_rgb(45, 55, 74)));

        if interactive {
            let resp = ui.interact(outer_rect, ui.id().with("canvas_interact"), Sense::click_and_drag());
            if resp.clicked() || resp.secondary_clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let mut hit: Option<String> = None;
                    for src in sources.iter().rev() {
                        if !src.enabled { continue; }
                        let srect = Rect::from_min_size(
                            Pos2::new(canvas_rect.min.x + src.x as f32 * scale, canvas_rect.min.y + src.y as f32 * scale),
                            Vec2::new(src.width as f32 * scale, src.height as f32 * scale),
                        );
                        if srect.contains(pos) {
                            hit = Some(src.id.clone());
                            break;
                        }
                    }
                    self.selected_source_id = hit;
                }
            }
            if resp.drag_started() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    for src in sources.iter().rev() {
                        if !src.enabled || src.locked { continue; }
                        let srect = Rect::from_min_size(
                            Pos2::new(canvas_rect.min.x + src.x as f32 * scale, canvas_rect.min.y + src.y as f32 * scale),
                            Vec2::new(src.width as f32 * scale, src.height as f32 * scale),
                        );
                        if srect.contains(pos) {
                            let handle = Rect::from_min_size(srect.max - Vec2::splat(16.0), Vec2::splat(16.0));
                            let is_resize = handle.contains(pos);
                            self.selected_source_id = Some(src.id.clone());
                            self.drag_source = Some((src.id.clone(), is_resize, pos, src.x, src.y, src.width, src.height));
                            break;
                        }
                    }
                }
            }
            if resp.dragged() {
                if let (Some((sid, is_resize, start_pos, ox, oy, ow, oh)), Some(cur)) = (&self.drag_source.clone(), resp.interact_pointer_pos()) {
                    let dx = ((cur.x - start_pos.x) / scale).round() as i32;
                    let dy = ((cur.y - start_pos.y) / scale).round() as i32;
                    self.update_source_in_active(sid, |s| {
                        if *is_resize {
                            s.width = (*ow + dx).max(40);
                            s.height = (*oh + dy).max(24);
                        } else {
                            s.x = *ox + dx;
                            s.y = *oy + dy;
                        }
                    });
                }
            }
            if resp.drag_stopped() {
                self.drag_source = None;
            }

            resp.context_menu(|ui| {
                if self.selected_source_id.is_some() {
                    if ui.button("Fit to Screen").clicked() { self.transform_selected("fit"); ui.close_menu(); }
                    if ui.button("Stretch to Screen").clicked() { self.transform_selected("stretch"); ui.close_menu(); }
                    if ui.button("Center to Screen").clicked() { self.transform_selected("center"); ui.close_menu(); }
                    if ui.button("Center Horizontally").clicked() { self.transform_selected("center_h"); ui.close_menu(); }
                    if ui.button("Center Vertically").clicked() { self.transform_selected("center_v"); ui.close_menu(); }
                    if ui.button("PiP Bottom-Right").clicked() { self.transform_selected("pip_br"); ui.close_menu(); }
                    if ui.button("PiP Bottom-Left").clicked() { self.transform_selected("pip_bl"); ui.close_menu(); }
                    if ui.button("PiP Top-Right").clicked() { self.transform_selected("pip_tr"); ui.close_menu(); }
                    if ui.button("Reset Transform").clicked() { self.transform_selected("reset"); ui.close_menu(); }
                    ui.separator();
                    if ui.button("Duplicate Source").clicked() { self.duplicate_selected_source(); ui.close_menu(); }
                    if ui.button("Properties...").clicked() { self.show_props_win = true; ui.close_menu(); }
                    if ui.button("Remove Source").clicked() {
                        if let Some(id) = self.selected_source_id.clone() { self.delete_source(&id); }
                        ui.close_menu();
                    }
                } else {
                    ui.label("Right-click a source to transform");
                }
            });
        }
    }
}

impl eframe::App for StreamStudioApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.player.stop();
        self.net.stop_flag.store(true, Ordering::Relaxed);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        diag::ui_frame_begin();
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        self.net.preview_minimized.store(minimized, Ordering::Relaxed);
        self.net.preview_full_res.store(self.zoom_mode.unwrap_or(0.0) >= 0.99, Ordering::Relaxed);
        diag::set_ui_phase("process_net_events");
        self.process_net_events();
        diag::set_ui_phase("process_shortcuts");
        self.process_shortcuts(ctx);
        diag::set_ui_phase("check_downloads");
        self.check_background_downloads();

        // Take latest live MJPEG frame cleanly without 8MB clone inside lock
        diag::set_ui_phase("preview_tex_upload");
        let maybe_frame = self.net.preview_frame.lock().unwrap().take();
        if let Some(frame) = maybe_frame {
            if frame.seq != self.last_preview_seq {
                self.last_preview_seq = frame.seq;
                match &mut self.preview_tex {
                    Some(tex) => tex.set(frame.image, TextureOptions::LINEAR),
                    None => {
                        self.preview_tex = Some(ctx.load_texture(
                            "live_preview",
                            frame.image,
                            TextureOptions::LINEAR,
                        ));
                    }
                }
            }
        }

        diag::set_ui_phase("read_status");
        let status = self.net.status.lock().unwrap().clone();
        let ws_ok = self.net.ws_connected.load(Ordering::Relaxed);

        if self.was_comp_active && !status.compression.active {
            let base = self.net.base_url();
            let tx = self.net_tx.clone();
            let ctx_c = ctx.clone();
            thread::spawn(move || {
                if let Ok(recs) = fetch_recordings(&base) {
                    let _ = tx.send(NetUiEvent::RecordingsLoaded(recs));
                    ctx_c.request_repaint();
                }
            });
            if !status.compression.error.is_empty() {
                self.toast(format!("Compress failed: {}", status.compression.error));
            } else if let Some(ref lc) = status.compression.last_completed {
                self.toast(format!("Compressed {} ({:.1}% smaller)", lc.output_filename, lc.saved_percent));
            }
        }
        self.was_comp_active = status.compression.active;

        let stg = &status.system.storage;
        if stg.total_gb > 0.0 && (stg.warning_level == "low" || stg.warning_level == "critical") {
            let due = self
                .last_storage_warn_at
                .map(|t| t.elapsed() >= Duration::from_secs(if status.recording.active { 30 } else { 120 }))
                .unwrap_or(true);
            if due {
                self.last_storage_warn_at = Some(Instant::now());
                self.toast(format!(
                    "Low Ubuntu Disk ({:.1} GB free) — stop recording & compress/delete old raw clips!",
                    stg.free_gb
                ));
            }
        } else {
            self.last_storage_warn_at = None;
        }

        // 1. Top Menu & Server Connection Bar
        diag::set_ui_phase("top_menu_bar");
        egui::TopBottomPanel::top("top_menu_bar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.menu_button("File", |ui| {
                    if ui.button(format!("{} Stream Tools & Live Chat", ic::CHAT_CIRCLE_TEXT)).clicked() {
                        self.show_stream_tools_win = true;
                        ui.close_menu();
                    }
                    if ui.button(format!("{} Toggle On-Game Chat HUD", ic::BROADCAST)).clicked() {
                        self.show_game_chat_hud = !self.show_game_chat_hud;
                        ui.close_menu();
                    }
                    if ui.button(format!("{} Recordings & In-App Player", ic::FILM_STRIP)).clicked() {
                        self.reload_all(ctx);
                        self.show_recordings_win = true;
                        ui.close_menu();
                    }
                    if ui.button(format!("{} Audio Router (Mic + Y-Splitter)", ic::MICROPHONE)).clicked() {
                        self.show_audio_router_win = true;
                        ui.close_menu();
                    }
                    if ui.button(format!("{} Settings & Shortcuts", ic::GEAR)).clicked() {
                        self.show_settings_win = true;
                        ui.close_menu();
                    }
                    if ui.button(format!("{} Setup Ubuntu Server (SSH Wizard)", ic::HARD_DRIVES)).clicked() {
                        self.show_setup_wizard_win = true;
                        ui.close_menu();
                    }
                    if ui.button(format!("{} Check for Updates (v{})", ic::DOWNLOAD_SIMPLE, APP_VERSION)).clicked() {
                        spawn_check_for_updates(self.updater.clone(), ctx.clone(), false);
                        self.show_update_win = true;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button(format!("{} Refresh / Reconnect Capture Card", ic::ARROWS_CLOCKWISE)).clicked() {
                        self.refresh_capture_card(ctx);
                        ui.close_menu();
                    }
                    if ui.button("Exit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Edit", |ui| {
                    let has = self.selected_source_id.is_some();
                    if ui.add_enabled(has, egui::Button::new("Fit to Screen")).clicked() { self.transform_selected("fit"); ui.close_menu(); }
                    if ui.add_enabled(has, egui::Button::new("Stretch to Screen")).clicked() { self.transform_selected("stretch"); ui.close_menu(); }
                    if ui.add_enabled(has, egui::Button::new("Center to Screen")).clicked() { self.transform_selected("center"); ui.close_menu(); }
                    if ui.add_enabled(has, egui::Button::new("Center Horizontally")).clicked() { self.transform_selected("center_h"); ui.close_menu(); }
                    if ui.add_enabled(has, egui::Button::new("Center Vertically")).clicked() { self.transform_selected("center_v"); ui.close_menu(); }
                    ui.separator();
                    if ui.add_enabled(has, egui::Button::new("PiP Bottom-Right")).clicked() { self.transform_selected("pip_br"); ui.close_menu(); }
                    if ui.add_enabled(has, egui::Button::new("PiP Bottom-Left")).clicked() { self.transform_selected("pip_bl"); ui.close_menu(); }
                    if ui.add_enabled(has, egui::Button::new("PiP Top-Right")).clicked() { self.transform_selected("pip_tr"); ui.close_menu(); }
                    if ui.add_enabled(has, egui::Button::new("Duplicate Source")).clicked() { self.duplicate_selected_source(); ui.close_menu(); }
                    ui.separator();
                    if ui.add_enabled(has, egui::Button::new("Reset Transform")).clicked() { self.transform_selected("reset"); ui.close_menu(); }
                });
                ui.menu_button("View", |ui| {
                    if ui.selectable_label(self.studio_mode == StudioMode::Landscape, "16:9 Landscape").clicked() { self.studio_mode = StudioMode::Landscape; ui.close_menu(); }
                    if ui.selectable_label(self.studio_mode == StudioMode::Portrait, "9:16 Vertical").clicked() { self.studio_mode = StudioMode::Portrait; ui.close_menu(); }
                    if ui.selectable_label(self.studio_mode == StudioMode::Dual, "Dual View (16:9 + 9:16)").clicked() { self.studio_mode = StudioMode::Dual; ui.close_menu(); }
                    ui.separator();
                    let mut p = self.net.preview_enabled.load(Ordering::Relaxed);
                    if ui.checkbox(&mut p, "Live Preview").changed() {
                        self.net.preview_enabled.store(p, Ordering::Relaxed);
                    }
                    ui.checkbox(&mut self.show_guides, "Safe Guides");
                    if ui.checkbox(&mut self.always_on_top, "Always on Top").changed() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.always_on_top {
                            egui::WindowLevel::AlwaysOnTop
                        } else {
                            egui::WindowLevel::Normal
                        }));
                    }
                });
                ui.menu_button("Docks", |ui| {
                    ui.checkbox(&mut self.dock_vis.scenes, "Scenes");
                    ui.checkbox(&mut self.dock_vis.sources, "Sources");
                    ui.checkbox(&mut self.dock_vis.mixer, "Audio Mixer");
                    ui.checkbox(&mut self.dock_vis.vertical, "Vertical Scenes");
                    ui.checkbox(&mut self.dock_vis.transitions, "Scene Transitions");
                    ui.checkbox(&mut self.dock_vis.controls, "Controls");
                    ui.separator();
                    if ui.button("Reset Docks").clicked() {
                        self.dock_vis = DockVis::default();
                        self.dock_height = 248.0;
                        ui.close_menu();
                    }
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if style_pill_button(
                        ui,
                        format!("{} Connect", ic::PLUGS_CONNECTED),
                        Color32::from_rgb(24, 38, 60),
                        Color32::from_rgb(56, 189, 248),
                        None,
                    ).clicked() {
                        diag::set_ui_phase("connect_btn:log");
                        diag::log("UI", &format!("Connect clicked -> {}", self.server_input));
                        diag::set_ui_phase("connect_btn:set_addr");
                        *self.net.server_addr.lock().unwrap() = self.server_input.clone();
                        diag::set_ui_phase("connect_btn:save_prefs");
                        self.save_prefs();
                        diag::set_ui_phase("connect_btn:reload_all");
                        self.reload_all(ctx);
                        diag::set_ui_phase("connect_btn:toast");
                        self.toast("Connecting...");
                    }
                    ui.add(egui::TextEdit::singleline(&mut self.server_input).desired_width(135.0));
                    ui.label("Server:");
                    {
                        let upd_avail = self.updater.lock().unwrap().available.clone();
                        if let Some(rel) = upd_avail {
                            if style_pill_button(
                                ui,
                                format!("{} Update v{} Available!", ic::DOWNLOAD_SIMPLE, rel.version),
                                Color32::from_rgb(20, 83, 45),
                                Color32::from_rgb(74, 222, 128),
                                None,
                            )
                            .on_hover_text("Click to download & install the latest FrameLink release from GitHub")
                            .clicked()
                            {
                                self.show_update_win = true;
                            }
                        }
                    }
                    if let Some((msg, t0)) = &self.status_toast {
                        if t0.elapsed() < Duration::from_secs(4) {
                            ui.colored_label(Color32::from_rgb(56, 189, 248), msg);
                        }
                    }
                });
            });
        });

        // 2. Bottom Status Bar
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                let dot = if status.capture.running { Color32::from_rgb(52, 211, 153) } else { Color32::from_rgb(248, 113, 113) };
                let cap_txt = if status.capture.running {
                    format!("● Capture Active ({})", status.capture.device.as_deref().unwrap_or("/dev/video0"))
                } else {
                    "● Capture Disconnected".to_string()
                };
                ui.colored_label(dot, cap_txt);
                if ui.small_button(format!("{} Refresh", ic::ARROWS_CLOCKWISE)).on_hover_text("Re-scan USB capture card & reconnect").clicked() {
                    self.refresh_capture_card(ctx);
                }
                ui.separator();
                ui.label(format!("Drop: {}", status.recording.dropped_frames));
                ui.label(format!("Bitrate: {:.0} kb/s", status.streaming.landscape.bitrate_kbps.max(status.recording.bitrate_kbps)));
                ui.label(if ws_ok { "WS OK" } else { "WS Reconnecting..." });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("{:.1} / {} FPS", status.capture.actual_fps, status.capture.target_fps));
                    ui.separator();
                    let stg = &status.system.storage;
                    if stg.total_gb > 0.0 {
                        let (dcol, dtxt) = match stg.warning_level.as_str() {
                            "critical" => (Color32::from_rgb(248, 113, 113), format!("{} LOW DISK {:.1}GB!", ic::WARNING, stg.free_gb)),
                            "low" => (Color32::from_rgb(251, 191, 36), format!("{} Disk {:.1}GB free", ic::WARNING, stg.free_gb)),
                            _ => (Color32::from_rgb(148, 163, 184), format!("Disk {:.1}GB", stg.free_gb)),
                        };
                        if ui.add(egui::Button::new(RichText::new(dtxt).color(dcol)).frame(false))
                            .on_hover_text("Click to open Recordings & Compress tool")
                            .clicked()
                        {
                            self.reload_all(ctx);
                            self.show_recordings_win = true;
                        }
                        ui.separator();
                    }
                    ui.label(format!("CPU: {:.1}% | RAM: {:.0}MB", status.system.cpu_percent, status.system.ram_used_mb));
                    ui.separator();
                    let rsec = status.recording.duration_sec as u64;
                    let (rec_col, rec_tag) = if status.recording.paused {
                        (Color32::from_rgb(251, 191, 36), "PAUSED")
                    } else if status.recording.active {
                        (Color32::from_rgb(248, 113, 113), "REC")
                    } else {
                        (Color32::LIGHT_GRAY, "REC")
                    };
                    ui.colored_label(rec_col, format!("{} {:02}:{:02}:{:02}", rec_tag, rsec / 3600, (rsec % 3600) / 60, rsec % 60));
                    let lsec = status.streaming.landscape.duration_sec.max(status.streaming.portrait.duration_sec) as u64;
                    let live = status.streaming.landscape.active || status.streaming.portrait.active;
                    ui.colored_label(
                        if live { Color32::from_rgb(52, 211, 153) } else { Color32::LIGHT_GRAY },
                        format!("LIVE {:02}:{:02}:{:02}", lsec / 3600, (lsec % 3600) / 60, lsec % 60),
                    );
                });
            });
        });

        // 3. Responsive Proportional Bottom Dock Row (explicit drag splitter prevents snap-back)
        diag::set_ui_phase("bottom_docks");
        egui::TopBottomPanel::bottom("bottom_docks")
            .resizable(false)
            .exact_height(self.dock_height)
            .show(ctx, |ui| {
                // Dedicated top drag-bar to resize dock height smoothly without PanelState snap-back
                let (grip_rect, grip_resp) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 7.0),
                    Sense::click_and_drag(),
                );
                let grip_active = grip_resp.hovered() || grip_resp.dragged();
                if grip_active {
                    ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
                }
                let line_col = if grip_active {
                    Color32::from_rgb(56, 189, 248)
                } else {
                    Color32::from_rgb(38, 49, 70)
                };
                ui.painter().hline(grip_rect.x_range(), grip_rect.center().y, Stroke::new(if grip_active { 2.0_f32 } else { 1.0_f32 }, line_col));
                if grip_resp.dragged() {
                    let max_h = (ctx.screen_rect().height() - 220.0).max(200.0);
                    self.dock_height = (self.dock_height - grip_resp.drag_delta().y).clamp(155.0, max_h);
                }
                if grip_resp.drag_stopped() {
                    self.save_prefs();
                }

                let orient = self.edit_orientation().to_string();
                let scenes = self.get_scenes_list(&orient);
                let active_id = self.get_active_scene_id(&orient);
                let active_scene = self.get_active_scene(&orient);

                let enabled_docks: Vec<(&str, f32)> = [
                    ("scenes", self.dock_vis.scenes, 1.0_f32),
                    ("sources", self.dock_vis.sources, 1.25_f32),
                    ("mixer", self.dock_vis.mixer, 1.45_f32),
                    ("vertical", self.dock_vis.vertical, 0.9_f32),
                    ("transitions", self.dock_vis.transitions, 0.85_f32),
                    ("controls", self.dock_vis.controls, 1.25_f32),
                ]
                .into_iter()
                .filter(|x| x.1)
                .map(|x| (x.0, x.2))
                .collect();

                let total_weight: f32 = enabled_docks.iter().map(|x| x.1).sum::<f32>().max(1.0);
                let avail_w = ui.available_width();
                let gap = 6.0_f32;
                let usable_w = (avail_w - gap * (enabled_docks.len().saturating_sub(1) as f32)).max(120.0);
                let dock_h = (self.dock_height - 22.0).max(120.0);

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (dock_name, wgt) in &enabled_docks {
                        let col_w = (usable_w * (*wgt / total_weight)).max(100.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(col_w, dock_h),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                egui::Frame::group(ui.style())
                                    .fill(Color32::from_rgb(16, 21, 32))
                                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(33, 44, 64)))
                                    .rounding(6.0)
                                    .inner_margin(egui::Margin::same(8.0))
                                    .show(ui, |ui| {
                                        ui.set_min_size(Vec2::new(col_w - 18.0, dock_h - 18.0));
                                        ui.set_max_size(Vec2::new(col_w - 18.0, dock_h - 18.0));
                                        match *dock_name {
                                            "scenes" => {
                                                ui.strong(if orient == "portrait" { "Scenes (9:16)" } else { "Scenes" });
                                                ui.separator();
                                                let list_h = (ui.available_height() - 32.0).max(40.0);
                                                egui::ScrollArea::vertical().id_salt("scenes_list").max_height(list_h).show(ui, |ui| {
                                                    for s in &scenes {
                                                        let sel = s.id == active_id;
                                                        if self.renaming_scene_id.as_deref() == Some(&s.id) {
                                                            let r = ui.text_edit_singleline(&mut self.rename_buf);
                                                            if r.lost_focus() {
                                                                let mut next = scenes.clone();
                                                                if let Some(sc) = next.iter_mut().find(|x| x.id == s.id) {
                                                                    if !self.rename_buf.trim().is_empty() {
                                                                        sc.name = self.rename_buf.trim().to_string();
                                                                    }
                                                                }
                                                                self.renaming_scene_id = None;
                                                                self.save_scenes_list(&orient, &next, None);
                                                            }
                                                        } else if ui.selectable_label(sel, &s.name).clicked() {
                                                            self.selected_source_id = None;
                                                            let key = if orient == "portrait" { "active_portrait_scene_id" } else { "active_landscape_scene_id" };
                                                            self.push_config_patch(json!({ key: s.id }));
                                                        }
                                                    }
                                                });
                                                ui.horizontal(|ui| {
                                                    if ui.button(ic::PLUS).on_hover_text("Add Scene").clicked() {
                                                        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(1);
                                                        let nid = format!("scene-{}", ts);
                                                        let mut next = scenes.clone();
                                                        next.push(Scene {
                                                            id: nid.clone(),
                                                            name: format!("Scene {}", next.len() + 1),
                                                            canvas_width: if orient == "portrait" { 1080 } else { 1920 },
                                                            canvas_height: if orient == "portrait" { 1920 } else { 1080 },
                                                            background_color: "#090b0f".into(),
                                                            sources: vec![],
                                                            ..Default::default()
                                                        });
                                                        self.save_scenes_list(&orient, &next, Some(&nid));
                                                    }
                                                    if ui.button(ic::TRASH).on_hover_text("Delete Scene").clicked() && scenes.len() > 1 {
                                                        let next: Vec<_> = scenes.iter().filter(|s| s.id != active_id).cloned().collect();
                                                        let first = next[0].id.clone();
                                                        self.save_scenes_list(&orient, &next, Some(&first));
                                                    }
                                                    if ui.button(ic::COPY).on_hover_text("Duplicate Scene").clicked() {
                                                        if let Some(sc) = &active_scene {
                                                            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(1);
                                                            let nid = format!("scene-{}", ts);
                                                            let mut copy = sc.clone();
                                                            copy.id = nid.clone();
                                                            copy.name = format!("{} (Copy)", sc.name);
                                                            let mut next = scenes.clone();
                                                            next.push(copy);
                                                            self.save_scenes_list(&orient, &next, Some(&nid));
                                                        }
                                                    }
                                                    if ui.button(ic::PENCIL_SIMPLE).on_hover_text("Rename Scene").clicked() {
                                                        if let Some(sc) = &active_scene {
                                                            self.renaming_scene_id = Some(sc.id.clone());
                                                            self.rename_buf = sc.name.clone();
                                                        }
                                                    }
                                                });
                                            }
                                            "sources" => {
                                                ui.strong("Sources");
                                                ui.separator();
                                                let mut srcs = active_scene.as_ref().map(|s| s.sources.clone()).unwrap_or_default();
                                                srcs.sort_by(|a, b| b.z_index.cmp(&a.z_index));
                                                let list_h = (ui.available_height() - 32.0).max(40.0);
                                                egui::ScrollArea::vertical().id_salt("sources_list").max_height(list_h).show(ui, |ui| {
                                                    for src in &srcs {
                                                        ui.horizontal(|ui| {
                                                            let (type_ic, ic_col) = match src.source_type.as_str() {
                                                                "hdmi" => (ic::MONITOR, Color32::from_rgb(56, 189, 248)),
                                                                "webcam" => (ic::VIDEO_CAMERA, Color32::from_rgb(52, 211, 153)),
                                                                "text" => (ic::TEXT_T, Color32::from_rgb(251, 191, 36)),
                                                                "image" => (ic::IMAGE, Color32::from_rgb(34, 211, 238)),
                                                                "video" => (ic::FILM_SLATE, Color32::from_rgb(167, 139, 250)),
                                                                "browser" => (ic::GLOBE, Color32::from_rgb(129, 140, 248)),
                                                                _ => (ic::SQUARES_FOUR, Color32::LIGHT_GRAY),
                                                            };
                                                            ui.colored_label(ic_col, type_ic);
                                                            let sel = self.selected_source_id.as_deref() == Some(&src.id);
                                                            if ui.selectable_label(sel, &src.name).clicked() {
                                                                self.selected_source_id = Some(src.id.clone());
                                                            }
                                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                                let lock_txt = if src.locked {
                                                                    RichText::new(ic::LOCK).color(Color32::from_rgb(251, 191, 36))
                                                                } else {
                                                                    RichText::new(ic::LOCK_OPEN).color(Color32::GRAY)
                                                                };
                                                                if ui.small_button(lock_txt).clicked() {
                                                                    self.update_source_in_active(&src.id, |s| s.locked = !s.locked);
                                                                }
                                                                let eye_txt = if src.enabled {
                                                                    RichText::new(ic::EYE).color(Color32::from_rgb(226, 232, 240))
                                                                } else {
                                                                    RichText::new(ic::EYE_SLASH).color(Color32::DARK_GRAY)
                                                                };
                                                                if ui.small_button(eye_txt).clicked() {
                                                                    self.update_source_in_active(&src.id, |s| s.enabled = !s.enabled);
                                                                }
                                                            });
                                                        });
                                                    }
                                                });
                                                ui.horizontal(|ui| {
                                                    ui.menu_button(ic::PLUS, |ui| {
                                                        if ui.button(format!("{} HDMI Capture", ic::MONITOR)).clicked() { self.add_source_to_active("hdmi"); ui.close_menu(); }
                                                        if ui.button(format!("{} Text Overlay", ic::TEXT_T)).clicked() { self.add_source_to_active("text"); ui.close_menu(); }
                                                        if ui.button(format!("{} Image Overlay", ic::IMAGE)).clicked() { self.add_source_to_active("image"); ui.close_menu(); }
                                                        if ui.button(format!("{} Video Overlay", ic::FILM_SLATE)).clicked() { self.add_source_to_active("video"); ui.close_menu(); }
                                                        if ui.button(format!("{} Browser URL/HTML", ic::GLOBE)).clicked() { self.add_source_to_active("browser"); ui.close_menu(); }
                                                        if ui.button(format!("{} Webcam", ic::VIDEO_CAMERA)).clicked() { self.add_source_to_active("webcam"); ui.close_menu(); }
                                                        if ui.button(format!("{} Background", ic::SQUARES_FOUR)).clicked() { self.add_source_to_active("background"); ui.close_menu(); }
                                                    });
                                                    if ui.button(ic::TRASH).on_hover_text("Remove Source").clicked() {
                                                        if let Some(id) = self.selected_source_id.clone() { self.delete_source(&id); }
                                                    }
                                                    if ui.button(ic::GEAR).on_hover_text("Source Properties").clicked() && self.selected_source_id.is_some() {
                                                        self.show_props_win = true;
                                                    }
                                                    if ui.button(ic::ARROW_UP).on_hover_text("Move Layer Up").clicked() {
                                                        if let Some(id) = self.selected_source_id.clone() {
                                                            self.update_source_in_active(&id, |s| s.z_index += 1);
                                                        }
                                                    }
                                                    if ui.button(ic::ARROW_DOWN).on_hover_text("Move Layer Down").clicked() {
                                                        if let Some(id) = self.selected_source_id.clone() {
                                                            self.update_source_in_active(&id, |s| s.z_index -= 1);
                                                        }
                                                    }
                                                });
                                            }
                                            "mixer" => {
                                                ui.horizontal(|ui| {
                                                    ui.strong("Audio Mixer");
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        if ui.small_button(format!("{} Win Mic/Y-Split", ic::FADERS)).clicked() {
                                                            self.show_audio_router_win = true;
                                                        }
                                                    });
                                                });
                                                ui.separator();
                                                let scroll_h = ui.available_height().max(50.0);
                                                egui::ScrollArea::vertical().id_salt("mixer_scroll").max_height(scroll_h).show(ui, |ui| {
                                                    let mut vol = self.config_json.as_ref().and_then(|c| c["audio"]["master_volume"].as_f64()).unwrap_or(1.0) as f32;
                                                    let muted = self.config_json.as_ref().and_then(|c| c["audio"]["master_muted"].as_bool()).unwrap_or(false);
                                                    ui.horizontal(|ui| {
                                                        ui.label("HDMI Capture");
                                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                            ui.label(if muted { "MUTED".into() } else { format!("{:.0}%", vol * 100.0) });
                                                        });
                                                    });
                                                    ui.horizontal(|ui| {
                                                        let sp_ic = if muted { RichText::new(ic::SPEAKER_SLASH).color(Color32::from_rgb(248, 113, 113)) } else { RichText::new(ic::SPEAKER_HIGH).color(Color32::from_rgb(226, 232, 240)) };
                                                        if ui.button(sp_ic).clicked() { self.push_config_patch(json!({ "audio": { "master_muted": !muted } })); }
                                                        if ui.add(egui::Slider::new(&mut vol, 0.0..=2.0).show_value(false)).changed() {
                                                            self.push_config_patch(json!({ "audio": { "master_volume": vol } }));
                                                        }
                                                    });
                                                    draw_level_bar(ui, "L", status.audio.rms_l_db, muted);
                                                    draw_level_bar(ui, "R", status.audio.rms_r_db, muted);

                                                    if status.audio.mic_connected || self.audio.mic_active.load(Ordering::Relaxed) {
                                                        ui.separator();
                                                        let mut mvol = self.config_json.as_ref().and_then(|c| c["audio"]["mic_volume"].as_f64()).unwrap_or(1.0) as f32;
                                                        let mmut = self.config_json.as_ref().and_then(|c| c["audio"]["mic_muted"].as_bool()).unwrap_or(false);
                                                        ui.horizontal(|ui| {
                                                            ui.label("Win Mic (Ubuntu)");
                                                            if ui.small_button(if mmut { ic::MICROPHONE_SLASH } else { ic::MICROPHONE }).clicked() {
                                                                self.push_config_patch(json!({ "audio": { "mic_muted": !mmut } }));
                                                            }
                                                            if ui.add(egui::Slider::new(&mut mvol, 0.0..=2.0).show_value(false)).changed() {
                                                                self.push_config_patch(json!({ "audio": { "mic_volume": mvol } }));
                                                            }
                                                        });
                                                        draw_level_bar(ui, "M", status.audio.mic_rms_l_db, mmut);
                                                    }

                                                    if status.audio.desktop_connected || self.audio.splitter_active.load(Ordering::Relaxed) {
                                                        ui.separator();
                                                        let mut dvol = self.config_json.as_ref().and_then(|c| c["audio"]["desktop_volume"].as_f64()).unwrap_or(1.0) as f32;
                                                        let dmut = self.config_json.as_ref().and_then(|c| c["audio"]["desktop_muted"].as_bool()).unwrap_or(false);
                                                        ui.horizontal(|ui| {
                                                            ui.label("Win Desktop Bridge");
                                                            if ui.small_button(if dmut { ic::SPEAKER_SLASH } else { ic::SPEAKER_HIGH }).clicked() {
                                                                self.push_config_patch(json!({ "audio": { "desktop_muted": !dmut } }));
                                                            }
                                                            if ui.add(egui::Slider::new(&mut dvol, 0.0..=2.0).show_value(false)).changed() {
                                                                self.push_config_patch(json!({ "audio": { "desktop_volume": dvol } }));
                                                            }
                                                        });
                                                        draw_level_bar(ui, "D", status.audio.desktop_rms_l_db, dmut);
                                                    }

                                                    ui.label(RichText::new(format!("A/V Sync: {:.1} ms", status.audio.av_sync_diff_ms)).small().color(Color32::GRAY));
                                                });
                                            }
                                            "vertical" => {
                                                ui.strong("Vertical Studio");
                                                ui.separator();
                                                let vscenes = self.get_scenes_list("portrait");
                                                let v_id = self.get_active_scene_id("portrait");
                                                let cur_name = vscenes.iter().find(|s| s.id == v_id).map(|s| s.name.clone()).unwrap_or_else(|| "Vertical".into());
                                                egui::ComboBox::from_id_salt("v_scene_combo")
                                                    .selected_text(cur_name)
                                                    .width(ui.available_width() - 4.0)
                                                    .show_ui(ui, |ui| {
                                                        for vs in &vscenes {
                                                            if ui.selectable_label(vs.id == v_id, &vs.name).clicked() {
                                                                self.push_config_patch(json!({ "active_portrait_scene_id": vs.id }));
                                                            }
                                                        }
                                                    });
                                                ui.add_space(6.0);
                                                let is_p = self.studio_mode == StudioMode::Portrait;
                                                let v_btn = if is_p { format!("{} Editing 9:16", ic::DEVICE_MOBILE) } else { format!("{} Edit 9:16 Canvas", ic::DEVICE_MOBILE) };
                                                let (bg, bd) = if is_p { (Color32::from_rgb(30, 64, 175), Color32::from_rgb(56, 189, 248)) } else { (Color32::from_rgb(27, 35, 51), Color32::from_rgb(44, 57, 82)) };
                                                if style_pill_button(ui, v_btn, bg, bd, Some(Vec2::new(ui.available_width(), 26.0))).clicked() {
                                                    self.studio_mode = if is_p { StudioMode::Landscape } else { StudioMode::Portrait };
                                                }
                                            }
                                            "transitions" => {
                                                ui.strong("Transitions");
                                                ui.separator();
                                                let ttype = self.config_json.as_ref().and_then(|c| c["transition"]["type"].as_str()).unwrap_or("fade").to_string();
                                                let mut tdur = self.config_json.as_ref().and_then(|c| c["transition"]["duration_ms"].as_i64()).unwrap_or(300) as i32;
                                                egui::ComboBox::from_id_salt("trans_type")
                                                    .selected_text(&ttype)
                                                    .width(ui.available_width() - 4.0)
                                                    .show_ui(ui, |ui| {
                                                        if ui.selectable_label(ttype == "fade", "fade").clicked() { self.push_config_patch(json!({ "transition": { "type": "fade" } })); }
                                                        if ui.selectable_label(ttype == "cut", "cut").clicked() { self.push_config_patch(json!({ "transition": { "type": "cut" } })); }
                                                    });
                                                ui.horizontal(|ui| {
                                                    ui.label("Dur:");
                                                    if ui.add(egui::DragValue::new(&mut tdur).range(0..=2000).suffix(" ms")).changed() {
                                                        self.push_config_patch(json!({ "transition": { "duration_ms": tdur } }));
                                                    }
                                                });
                                            }
                                            "controls" => {
                                                ui.strong("Controls");
                                                ui.separator();
                                                let scroll_h = ui.available_height().max(50.0);
                                                egui::ScrollArea::vertical().id_salt("controls_scroll").max_height(scroll_h).show(ui, |ui| {
                                                    let w = ui.available_width();
                                                    let st_l = status.streaming.landscape.active;
                                                    let st_p = status.streaming.portrait.active;

                                                    let (s_bg, s_bd, s_lbl) = if st_l {
                                                        (Color32::from_rgb(127, 29, 29), Color32::from_rgb(239, 68, 68), format!("{} Stop Streaming", ic::SQUARE))
                                                    } else {
                                                        (Color32::from_rgb(22, 78, 99), Color32::from_rgb(56, 189, 248), format!("{} Start Streaming", ic::BROADCAST))
                                                    };
                                                    if style_pill_button(ui, s_lbl, s_bg, s_bd, Some(Vec2::new(w, 25.0))).clicked() {
                                                        self.toggle_stream("landscape", ctx);
                                                    }

                                                    // Record + Pause/Resume side-by-side when active
                                                    if status.recording.active {
                                                        ui.horizontal(|ui| {
                                                            let bw = (w - 6.0) * 0.62;
                                                            let pw = (w - 6.0) * 0.38;
                                                            if style_pill_button(
                                                                ui,
                                                                RichText::new(format!("{} Stop Rec", ic::SQUARE)).color(Color32::WHITE),
                                                                Color32::from_rgb(153, 27, 27),
                                                                Color32::from_rgb(248, 113, 113),
                                                                Some(Vec2::new(bw, 25.0)),
                                                            ).clicked() {
                                                                self.toggle_recording(ctx);
                                                            }
                                                            let (p_bg, p_bd, p_lbl) = if status.recording.paused {
                                                                (Color32::from_rgb(21, 128, 61), Color32::from_rgb(74, 222, 128), format!("{} Res", ic::PLAY))
                                                            } else {
                                                                (Color32::from_rgb(146, 64, 14), Color32::from_rgb(251, 191, 36), format!("{} Pause", ic::PAUSE))
                                                            };
                                                            if style_pill_button(ui, p_lbl, p_bg, p_bd, Some(Vec2::new(pw, 25.0))).clicked() {
                                                                self.toggle_pause_recording(ctx);
                                                            }
                                                        });
                                                    } else if style_pill_button(
                                                        ui,
                                                        format!("{} Start Recording", ic::RECORD),
                                                        Color32::from_rgb(30, 41, 59),
                                                        Color32::from_rgb(71, 85, 105),
                                                        Some(Vec2::new(w, 25.0)),
                                                    ).clicked() {
                                                        self.toggle_recording(ctx);
                                                    }

                                                    let (v_bg, v_bd, v_lbl) = if st_p {
                                                        (Color32::from_rgb(127, 29, 29), Color32::from_rgb(239, 68, 68), format!("{} Stop 9:16 Stream", ic::SQUARE))
                                                    } else {
                                                        (Color32::from_rgb(27, 35, 51), Color32::from_rgb(44, 57, 82), format!("{} Vertical Stream", ic::DEVICE_MOBILE))
                                                    };
                                                    if style_pill_button(ui, v_lbl, v_bg, v_bd, Some(Vec2::new(w, 25.0))).clicked() {
                                                        self.toggle_stream("portrait", ctx);
                                                    }

                                                    // Quick live-safe BRB + Privacy Shield row
                                                    ui.horizontal(|ui| {
                                                        let bw = (w - 6.0) * 0.5;
                                                        let brb_on = status.stream_tools.brb_active;
                                                        let (b_bg, b_bd, b_lbl) = if brb_on {
                                                            (Color32::from_rgb(146, 64, 14), Color32::from_rgb(251, 191, 36), format!("{} BRB ON", ic::PAUSE))
                                                        } else {
                                                            (Color32::from_rgb(27, 35, 51), Color32::from_rgb(71, 85, 105), format!("{} BRB", ic::PAUSE))
                                                        };
                                                        if style_pill_button(ui, b_lbl, b_bg, b_bd, Some(Vec2::new(bw, 24.0))).on_hover_text("Live-safe BRB screen + auto-mute (Ctrl+Shift+B)").clicked() {
                                                            spawn_stream_tools_put(
                                                                self.net.base_url(),
                                                                json!({ "brb_active": !brb_on }),
                                                                Some(if !brb_on { "BRB Screen ON".into() } else { "BRB Screen OFF".into() }),
                                                                self.net_tx.clone(),
                                                                ctx.clone(),
                                                            );
                                                        }
                                                        let priv_on = status.stream_tools.privacy_shield;
                                                        let (p_bg, p_bd, p_lbl) = if priv_on {
                                                            (Color32::from_rgb(153, 27, 27), Color32::from_rgb(248, 113, 113), format!("{} HIDDEN", ic::EYE_SLASH))
                                                        } else {
                                                            (Color32::from_rgb(27, 35, 51), Color32::from_rgb(71, 85, 105), format!("{} Privacy", ic::EYE_SLASH))
                                                        };
                                                        if style_pill_button(ui, p_lbl, p_bg, p_bd, Some(Vec2::new(bw, 24.0))).on_hover_text("Instantly hide game screen on stream (Ctrl+Shift+H)").clicked() {
                                                            spawn_stream_tools_put(
                                                                self.net.base_url(),
                                                                json!({ "privacy_shield": !priv_on }),
                                                                Some(if !priv_on { "Privacy Shield ON".into() } else { "Privacy Shield OFF".into() }),
                                                                self.net_tx.clone(),
                                                                ctx.clone(),
                                                            );
                                                        }
                                                    });

                                                    let (t_bg, t_bd) = if self.show_game_chat_hud {
                                                        (Color32::from_rgb(20, 83, 45), Color32::from_rgb(74, 222, 128))
                                                    } else {
                                                        (Color32::from_rgb(27, 35, 51), Color32::from_rgb(56, 189, 248))
                                                    };
                                                    if style_pill_button(
                                                        ui,
                                                        format!("{} Stream Tools & Game Chat", ic::CHAT_CIRCLE_TEXT),
                                                        t_bg,
                                                        t_bd,
                                                        Some(Vec2::new(w, 25.0)),
                                                    ).clicked() {
                                                        self.show_stream_tools_win = true;
                                                    }

                                                    if style_pill_button(
                                                        ui,
                                                        format!("{} Recordings & Player", ic::FILM_STRIP),
                                                        Color32::from_rgb(27, 35, 51),
                                                        Color32::from_rgb(44, 57, 82),
                                                        Some(Vec2::new(w, 25.0)),
                                                    ).clicked() {
                                                        self.reload_all(ctx);
                                                        self.show_recordings_win = true;
                                                    }

                                                    if style_pill_button(
                                                        ui,
                                                        format!("{} Mic & Audio Y-Split", ic::MICROPHONE),
                                                        Color32::from_rgb(27, 35, 51),
                                                        Color32::from_rgb(56, 189, 248),
                                                        Some(Vec2::new(w, 25.0)),
                                                    ).clicked() {
                                                        self.show_audio_router_win = true;
                                                    }

                                                    if style_pill_button(
                                                        ui,
                                                        format!("{} Settings & Keys", ic::GEAR),
                                                        Color32::from_rgb(27, 35, 51),
                                                        Color32::from_rgb(44, 57, 82),
                                                        Some(Vec2::new(w, 25.0)),
                                                    ).clicked() {
                                                        self.show_settings_win = true;
                                                    }
                                                });
                                            }
                                            _ => {}
                                        }
                                    });
                            },
                        );
                    }
                });
            });

        // 4. Preview Toolbar Strip
        egui::TopBottomPanel::bottom("preview_toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button(ic::MAGNIFYING_GLASS_MINUS).on_hover_text("Zoom Out").clicked() {
                    let cur = self.zoom_mode.unwrap_or(0.6);
                    self.zoom_mode = Some((cur - 0.1).clamp(0.15, 2.0));
                }
                let zoom_lbl = match self.zoom_mode {
                    None => "Scale to Window".to_string(),
                    Some(z) => format!("{:.0}%", z * 100.0),
                };
                egui::ComboBox::from_id_salt("zoom_combo").selected_text(zoom_lbl).show_ui(ui, |ui| {
                    if ui.selectable_label(self.zoom_mode.is_none(), "Scale to Window").clicked() { self.zoom_mode = None; }
                    for pct in [25, 50, 75, 100, 150] {
                        let f = pct as f32 / 100.0;
                        if ui.selectable_label(self.zoom_mode == Some(f), format!("{}%", pct)).clicked() { self.zoom_mode = Some(f); }
                    }
                });
                if ui.button(ic::MAGNIFYING_GLASS_PLUS).on_hover_text("Zoom In").clicked() {
                    let cur = self.zoom_mode.unwrap_or(0.6);
                    self.zoom_mode = Some((cur + 0.1).clamp(0.15, 2.0));
                }

                ui.separator();
                let fps_drag = ui.add(egui::DragValue::new(&mut self.preview_fps_edit).range(1..=120).suffix(" fps prev"));
                if fps_drag.drag_stopped() || fps_drag.lost_focus() {
                    let clamped = self.preview_fps_edit.clamp(1, 120);
                    self.preview_fps_edit = clamped;
                    self.net.preview_fps.store(clamped, Ordering::Relaxed);
                    self.save_prefs();
                }
                let cur_fps = self.net.preview_fps.load(Ordering::Relaxed);
                egui::ComboBox::from_id_salt("prev_fps").selected_text("Presets").width(64.0).show_ui(ui, |ui| {
                    for f in [5u32, 10, 15, 20, 24, 30, 48, 60] {
                        if ui.selectable_label(cur_fps == f, format!("{} fps", f)).clicked() {
                            self.preview_fps_edit = f;
                            self.net.preview_fps.store(f, Ordering::Relaxed);
                            self.save_prefs();
                        }
                    }
                });
                let mut prev = self.net.preview_enabled.load(Ordering::Relaxed);
                if ui.checkbox(&mut prev, format!("{} Preview", ic::EYE)).changed() {
                    self.net.preview_enabled.store(prev, Ordering::Relaxed);
                }
                ui.checkbox(&mut self.show_guides, format!("{} Guides", ic::GRID_FOUR));

                ui.separator();
                if !status.capture.running {
                    if style_pill_button(
                        ui,
                        format!("{} Refresh & Reconnect Capture", ic::ARROWS_CLOCKWISE),
                        Color32::from_rgb(120, 53, 15),
                        Color32::from_rgb(251, 191, 36),
                        None,
                    ).clicked() {
                        self.refresh_capture_card(ctx);
                    }
                    ui.separator();
                }
                if self.selected_source_id.is_some() {
                    if ui.button(format!("{} Properties", ic::SLIDERS)).clicked() { self.show_props_win = true; }
                    if ui.button(format!("{} Center", ic::CROSSHAIR)).clicked() { self.transform_selected("center"); }
                    if ui.button(format!("{} Fit", ic::CORNERS_OUT)).clicked() { self.transform_selected("fit"); }
                } else {
                    ui.label(RichText::new("Select a source or right-click canvas").small().color(Color32::GRAY));
                }
            });
        });

        // 5. Center Preview Viewport
        diag::set_ui_phase("central_preview");
        egui::CentralPanel::default().frame(egui::Frame::none().fill(Color32::from_rgb(9, 12, 18))).show(ctx, |ui| {
            match self.studio_mode {
                StudioMode::Landscape => self.draw_preview_canvas(ui, ctx, "landscape", true),
                StudioMode::Portrait => self.draw_preview_canvas(ui, ctx, "portrait", true),
                StudioMode::Dual => {
                    ui.columns(2, |cols| {
                        self.draw_preview_canvas(&mut cols[0], ctx, "landscape", true);
                        self.draw_preview_canvas(&mut cols[1], ctx, "portrait", false);
                    });
                }
            }
        });

        // 6. Floating Tool Windows + Independent On-Game Chat HUD Viewport
        diag::set_ui_phase("floating_windows");
        self.render_props_window(ctx);
        self.render_settings_window(ctx);
        self.render_audio_router_window(ctx);
        self.render_stream_tools_window(ctx);
        self.render_recordings_window(ctx);
        self.render_player_window(ctx);
        self.render_setup_wizard_window(ctx);
        self.render_updater_window(ctx);
        self.render_game_chat_hud_viewport(ctx);
        diag::ui_frame_end();
    }
}

impl StreamStudioApp {
    fn render_setup_wizard_window(&mut self, ctx: &egui::Context) {
        if !self.show_setup_wizard_win {
            return;
        }
        let mut open = self.show_setup_wizard_win;
        let mut finished: Option<String> = None;
        egui::Window::new("FrameLink — Ubuntu Server Setup")
            .open(&mut open)
            .resizable(true)
            .default_width(580.0)
            .show(ctx, |ui| {
                finished = render_ubuntu_wizard_ui(ui, ctx, &self.ubuntu_setup);
            });
        self.show_setup_wizard_win = open;
        if let Some(addr) = finished {
            self.server_input = addr.clone();
            *self.net.server_addr.lock().unwrap() = addr.clone();
            self.save_prefs();
            self.reload_all(ctx);
            self.show_setup_wizard_win = false;
            self.toast(format!("Connected to FrameLink Server at {}", addr));
        }
    }

    fn render_updater_window(&mut self, ctx: &egui::Context) {
        if !self.show_update_win {
            return;
        }
        let mut open = self.show_update_win;
        let snap = self.updater.lock().unwrap().clone();
        egui::Window::new("FrameLink Updates")
            .open(&mut open)
            .resizable(false)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.label(format!("Installed Version: v{}", APP_VERSION));
                ui.label(RichText::new("Update Source: GitHub Releases (Flaxa-Technologies/framelink)").small().color(Color32::GRAY));
                ui.separator();

                if snap.checking {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Checking GitHub for the latest release...");
                    });
                } else if snap.downloading {
                    let frac = if snap.total_bytes > 0 {
                        snap.bytes_done as f32 / snap.total_bytes as f32
                    } else {
                        0.0
                    };
                    ui.add(egui::ProgressBar::new(frac).text(format!(
                        "Downloading update: {:.1} / {:.1} MB",
                        snap.bytes_done as f64 / 1048576.0,
                        snap.total_bytes as f64 / 1048576.0
                    )));
                } else if let Some(ref rel) = snap.available {
                    ui.colored_label(
                        Color32::from_rgb(74, 222, 128),
                        RichText::new(format!("New Version Available: v{}", rel.version)).strong(),
                    );
                    if !rel.notes.trim().is_empty() {
                        egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                            ui.label(&rel.notes);
                        });
                    }
                    ui.add_space(6.0);
                    if style_pill_button(
                        ui,
                        format!("{} Download & Update Now", ic::DOWNLOAD_SIMPLE),
                        Color32::from_rgb(20, 83, 45),
                        Color32::from_rgb(74, 222, 128),
                        None,
                    )
                    .clicked()
                    {
                        spawn_apply_self_update(self.updater.clone(), rel.clone(), ctx.clone());
                    }
                } else {
                    if !snap.status_msg.is_empty() {
                        ui.colored_label(Color32::from_rgb(56, 189, 248), &snap.status_msg);
                    }
                    if let Some(ref err) = snap.error {
                        ui.colored_label(Color32::from_rgb(248, 113, 113), err);
                    }
                    ui.add_space(6.0);
                    if ui.button("Check Again").clicked() {
                        spawn_check_for_updates(self.updater.clone(), ctx.clone(), false);
                    }
                }
            });
        self.show_update_win = open;
    }
}

fn main() -> eframe::Result<()> {
    diag::init_diag();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/app.png")).ok();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1380.0, 840.0])
        .with_min_inner_size([920.0, 580.0])
        .with_title("FrameLink");
    if let Some(ic_data) = icon {
        viewport = viewport.with_icon(Arc::new(ic_data));
    }
    let opts = eframe::NativeOptions {
        viewport,
        multisampling: 0,
        vsync: true,
        ..Default::default()
    };
    eframe::run_native(
        "Stream Studio",
        opts,
        Box::new(|cc| Ok(Box::new(StreamStudioApp::new(cc)))),
    )
}
