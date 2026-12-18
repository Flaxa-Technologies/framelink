use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use tao::event_loop::EventLoopProxy;

use crate::audio::SharedAudioState;
use crate::client::SharedNetState;
use crate::hotkeys::{
    default_shortcuts, save_client_prefs, ClientPrefs, HotkeyBindings, KeyCombo, ShortcutAction,
};
use crate::local_media::{
    spawn_install_windows_ffmpeg, spawn_local_compress, spawn_resumable_download, LocalMediaState,
};
use crate::ubuntu_setup::{
    spawn_ssh_install_server, spawn_ssh_scan_devices, spawn_test_existing_server, UbuntuSetupState,
};
use crate::ui_assets::{read_http_request, serve_static_asset, write_http_response, write_json};
use crate::updater::{spawn_apply_self_update, spawn_check_for_updates, UpdateState, APP_VERSION};
use crate::window_capture::{switch_display_mode, SharedWindowCapture};

#[derive(Clone, Debug)]
pub enum AppEvent {
    SyncHud,
    HudDrag,
    HudResize,
    OpenDiscordWindow(String),
    CloseDiscordWindow,
}

#[derive(Clone)]
pub struct HudState {
    pub visible: bool,
    pub locked: bool,
    pub opacity: f32,
    pub bg_color: String,
    pub msg_bg_color: String,
    pub msg_bg_opacity: f32,
    pub text_color: String,
    pub author_color: String,
    pub use_custom_author_color: bool,
    pub border_color: String,
    pub show_border: bool,
    pub text_shadow: bool,
    pub font_size: f32,
    pub font_bold: bool,
    pub compact: bool,
    pub show_badges: bool,
    pub show_stats: bool,
    pub align: String,
    pub corner_radius: f32,
}

pub struct AppRuntime {
    pub prefs_path: PathBuf,
    pub prefs: Mutex<ClientPrefs>,
    pub first_run: AtomicBool,
    pub net: Arc<SharedNetState>,
    pub audio: Arc<SharedAudioState>,
    pub hotkeys: Arc<Mutex<HotkeyBindings>>,
    pub hotkeys_paused: Arc<AtomicBool>,
    pub updater: Arc<Mutex<UpdateState>>,
    pub ubuntu: Arc<Mutex<UbuntuSetupState>>,
    pub media: Arc<LocalMediaState>,
    pub win_cap: Arc<SharedWindowCapture>,
    pub hud: Mutex<HudState>,
    pub discord_popout_open: AtomicBool,
    pub toast: Mutex<(u64, String)>,
    pub proxy: EventLoopProxy<AppEvent>,
}

impl AppRuntime {
    pub fn push_toast(&self, msg: impl Into<String>) {
        let mut g = self.toast.lock().unwrap();
        g.0 = g.0.saturating_add(1);
        g.1 = msg.into();
    }

    pub fn persist_prefs(&self) {
        let mut p = self.prefs.lock().unwrap();
        p.server_addr = self.net.raw_addr();
        {
            let acfg = self.audio.cfg.lock().unwrap();
            p.mic_enabled = acfg.mic_enabled;
            p.mic_device = acfg.mic_device.clone();
            p.mic_gain = acfg.mic_gain;
            p.mic_muted = acfg.mic_muted;
            p.mic_noise_gate_db = acfg.mic_noise_gate_db;
            p.mic_compressor = acfg.mic_compressor;
            p.route_mic_to_hdmi = acfg.route_mic_to_hdmi;
            p.send_mic_to_ubuntu = acfg.send_mic_to_ubuntu;
            p.splitter_enabled = acfg.splitter_enabled;
            p.loopback_device = acfg.loopback_device.clone();
            p.hdmi_target_device = acfg.hdmi_target_device.clone();
            p.send_desktop_to_ubuntu = acfg.send_desktop_to_ubuntu;
            p.splitter_gain = acfg.splitter_gain;
            p.send_mic_to_discord = acfg.send_mic_to_discord;
            p.discord_mic_muted = acfg.discord_mic_muted;
            p.discord_listen_enabled = acfg.discord_listen_enabled;
            p.discord_listen_device = acfg.discord_listen_device.clone();
            p.discord_listen_gain = acfg.discord_listen_gain;
            p.discord_listen_muted = acfg.discord_listen_muted;
        }
        p.download_dir = self.media.download_dir.lock().unwrap().clone();
        {
            let wc = self.win_cap.cfg.lock().unwrap();
            p.wc_target_monitor = wc.target_monitor.clone();
            p.wc_client_area_only = wc.client_area_only;
            p.wc_stretch_fill = wc.stretch_fill;
            p.wc_auto_switch_display = wc.auto_switch_display;
        }
        {
            let hk = self.hotkeys.lock().unwrap();
            p.shortcuts = hk.actions.clone();
            p.scene_hotkeys = hk.scenes.clone();
            p.source_hotkeys = hk.sources.clone();
            p.source_show_hotkeys = hk.sources_show.clone();
            p.source_hide_hotkeys = hk.sources_hide.clone();
        }
        {
            let h = self.hud.lock().unwrap();
            p.chat_hud_opacity = h.opacity;
            p.chat_hud_bg_color = h.bg_color.clone();
            p.chat_hud_msg_bg_color = h.msg_bg_color.clone();
            p.chat_hud_msg_bg_opacity = h.msg_bg_opacity;
            p.chat_hud_text_color = h.text_color.clone();
            p.chat_hud_author_color = h.author_color.clone();
            p.chat_hud_use_custom_author_color = h.use_custom_author_color;
            p.chat_hud_border_color = h.border_color.clone();
            p.chat_hud_show_border = h.show_border;
            p.chat_hud_text_shadow = h.text_shadow;
            p.chat_hud_font_size = h.font_size;
            p.chat_hud_font_bold = h.font_bold;
            p.chat_hud_compact = h.compact;
            p.chat_hud_show_badges = h.show_badges;
            p.chat_hud_show_stats = h.show_stats;
            p.chat_hud_align = h.align.clone();
            p.chat_hud_corner_radius = h.corner_radius;
        }
        save_client_prefs(&self.prefs_path, &p);
    }

    pub fn build_state_json(&self) -> Value {
        let acfg = self.audio.cfg.lock().unwrap().clone();
        let in_devs = self.audio.input_devices.lock().unwrap().clone();
        let out_devs = self.audio.output_devices.lock().unwrap().clone();
        let mic_rms = *self.audio.mic_rms_db.lock().unwrap();
        let mic_err = self.audio.mic_error.lock().unwrap().clone();
        let desk_rms = *self.audio.desktop_rms_db.lock().unwrap();
        let split_err = self.audio.splitter_error.lock().unwrap().clone();
        let dc_rms = *self.audio.discord_listen_rms_db.lock().unwrap();
        let dc_err = self.audio.discord_listen_error.lock().unwrap().clone();

        let upd = self.updater.lock().unwrap().clone();
        let ubu = self.ubuntu.lock().unwrap().to_json();
        let hud = self.hud.lock().unwrap().clone();
        let hk = self.hotkeys.lock().unwrap().clone();
        let toast = self.toast.lock().unwrap().clone();

        let actions_json: Vec<Value> = ShortcutAction::ALL
            .iter()
            .map(|act| {
                let c = hk.actions.get(act).and_then(|o| o.as_ref());
                json!({
                    "id": act.key_id(),
                    "label": act.label(),
                    "combo": c.map(|k| k.format_label()).unwrap_or_default(),
                    "raw": c.map(|k| k.serialize()).unwrap_or_else(|| "none".into()),
                })
            })
            .collect();

        let mut scenes_map = serde_json::Map::new();
        for (sid, c) in &hk.scenes {
            scenes_map.insert(
                sid.clone(),
                json!({ "combo": c.format_label(), "raw": c.serialize() }),
            );
        }
        let mut sources_map = serde_json::Map::new();
        for (oid, c) in &hk.sources {
            sources_map.insert(
                oid.clone(),
                json!({ "combo": c.format_label(), "raw": c.serialize() }),
            );
        }
        let mut sources_show_map = serde_json::Map::new();
        for (oid, c) in &hk.sources_show {
            sources_show_map.insert(
                oid.clone(),
                json!({ "combo": c.format_label(), "raw": c.serialize() }),
            );
        }
        let mut sources_hide_map = serde_json::Map::new();
        for (oid, c) in &hk.sources_hide {
            sources_hide_map.insert(
                oid.clone(),
                json!({ "combo": c.format_label(), "raw": c.serialize() }),
            );
        }

        let avail_json = upd.available.map(|r| {
            json!({
                "version": r.version,
                "notes": r.notes,
                "exe_size_bytes": r.exe_size_bytes,
            })
        });

        let toast_json = if toast.0 > 0 {
            json!({ "seq": toast.0, "msg": toast.1 })
        } else {
            Value::Null
        };

        json!({
            "app_version": APP_VERSION,
            "server_addr": self.net.raw_addr(),
            "first_run": self.first_run.load(Ordering::Relaxed),
            "hud": {
                "visible": hud.visible,
                "locked": hud.locked,
                "opacity": hud.opacity,
                "bg_color": hud.bg_color,
                "msg_bg_color": hud.msg_bg_color,
                "msg_bg_opacity": hud.msg_bg_opacity,
                "text_color": hud.text_color,
                "author_color": hud.author_color,
                "use_custom_author_color": hud.use_custom_author_color,
                "border_color": hud.border_color,
                "show_border": hud.show_border,
                "text_shadow": hud.text_shadow,
                "font_size": hud.font_size,
                "font_bold": hud.font_bold,
                "compact": hud.compact,
                "show_badges": hud.show_badges,
                "show_stats": hud.show_stats,
                "align": hud.align,
                "corner_radius": hud.corner_radius,
            },
            "audio": {
                "input_devices": in_devs,
                "output_devices": out_devs,
                "cfg": {
                    "mic_enabled": acfg.mic_enabled,
                    "mic_device": acfg.mic_device,
                    "mic_gain": acfg.mic_gain,
                    "mic_muted": acfg.mic_muted,
                    "mic_noise_gate_db": acfg.mic_noise_gate_db,
                    "mic_compressor": acfg.mic_compressor,
                    "route_mic_to_hdmi": acfg.route_mic_to_hdmi,
                    "send_mic_to_ubuntu": acfg.send_mic_to_ubuntu,
                    "splitter_enabled": acfg.splitter_enabled,
                    "loopback_device": acfg.loopback_device,
                    "hdmi_target_device": acfg.hdmi_target_device,
                    "send_desktop_to_ubuntu": acfg.send_desktop_to_ubuntu,
                    "splitter_gain": acfg.splitter_gain,
                    "send_mic_to_discord": acfg.send_mic_to_discord,
                    "discord_mic_muted": acfg.discord_mic_muted,
                    "discord_listen_enabled": acfg.discord_listen_enabled,
                    "discord_listen_device": acfg.discord_listen_device,
                    "discord_listen_gain": acfg.discord_listen_gain,
                    "discord_listen_muted": acfg.discord_listen_muted,
                },
                "mic_active": self.audio.mic_active.load(Ordering::Relaxed),
                "mic_hdmi_active": self.audio.mic_hdmi_active.load(Ordering::Relaxed),
                "mic_ws_connected": self.audio.mic_ws_connected.load(Ordering::Relaxed),
                "mic_rms_db": mic_rms,
                "mic_error": mic_err,
                "splitter_active": self.audio.splitter_active.load(Ordering::Relaxed),
                "desktop_ws_connected": self.audio.desktop_ws_connected.load(Ordering::Relaxed),
                "desktop_rms_db": desk_rms,
                "splitter_error": split_err,
                "discord_mic_ws_connected": self.audio.discord_mic_ws_connected.load(Ordering::Relaxed),
                "discord_listen_active": self.audio.discord_listen_active.load(Ordering::Relaxed),
                "discord_listen_ws_connected": self.audio.discord_listen_ws_connected.load(Ordering::Relaxed),
                "discord_listen_rms_db": dc_rms,
                "discord_listen_error": dc_err,
            },
            "discord_popout_open": self.discord_popout_open.load(Ordering::Relaxed),
            "updater": {
                "version": APP_VERSION,
                "checking": upd.checking,
                "up_to_date": upd.up_to_date,
                "downloading": upd.downloading,
                "bytes_done": upd.bytes_done,
                "total_bytes": upd.total_bytes,
                "status_msg": upd.status_msg,
                "error": upd.error,
                "available": avail_json,
            },
            "ubuntu_setup": ubu,
            "media": self.media.to_json(),
            "window_capture": self.win_cap.to_json(),
            "hotkeys": {
                "actions": actions_json,
                "scenes": scenes_map,
                "sources": sources_map,
                "sources_show": sources_show_map,
                "sources_hide": sources_hide_map,
            },
            "last_toast": toast_json,
        })
    }
}

pub fn start_local_ipc_server(rt: Arc<AppRuntime>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("Failed to bind local IPC server");
    let port = listener.local_addr().unwrap().port();

    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let rt_c = rt.clone();
            thread::spawn(move || {
                let mut s = stream;
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
                let Some(req) = read_http_request(&mut s) else {
                    return;
                };

                if req.method == "OPTIONS" {
                    write_http_response(&mut s, 204, "text/plain", b"", "no-store");
                    return;
                }

                if req.method == "GET" && serve_static_asset(&mut s, &req.path) {
                    return;
                }

                let body_json: Value = serde_json::from_slice(&req.body).unwrap_or(Value::Null);

                match (req.method.as_str(), req.path.as_str()) {
                    ("GET", "/local/state") => {
                        let st = rt_c.build_state_json();
                        write_json(&mut s, 200, &st);
                    }
                    ("POST", "/local/server") => {
                        let addr = body_json["server_addr"].as_str().unwrap_or("");
                        rt_c.net.set_server(addr);
                        rt_c.first_run.store(false, Ordering::Relaxed);
                        rt_c.persist_prefs();
                        write_json(&mut s, 200, &json!({ "ok": true, "server_addr": rt_c.net.raw_addr() }));
                    }
                    ("POST", "/local/audio/config") => {
                        rt_c.audio.update_cfg(|c| {
                            if let Some(v) = body_json["mic_enabled"].as_bool() { c.mic_enabled = v; }
                            if let Some(v) = body_json["mic_device"].as_str() { c.mic_device = v.to_string(); }
                            if let Some(v) = body_json["mic_gain"].as_f64() { c.mic_gain = (v as f32).clamp(0.0, 10.0); }
                            if let Some(v) = body_json["mic_muted"].as_bool() { c.mic_muted = v; }
                            if let Some(v) = body_json["mic_noise_gate_db"].as_f64() { c.mic_noise_gate_db = (v as f32).clamp(-90.0, -15.0); }
                            if let Some(v) = body_json["mic_compressor"].as_bool() { c.mic_compressor = v; }
                            if let Some(v) = body_json["route_mic_to_hdmi"].as_bool() { c.route_mic_to_hdmi = v; }
                            if let Some(v) = body_json["send_mic_to_ubuntu"].as_bool() { c.send_mic_to_ubuntu = v; }
                            if let Some(v) = body_json["splitter_enabled"].as_bool() { c.splitter_enabled = v; }
                            if let Some(v) = body_json["loopback_device"].as_str() { c.loopback_device = v.to_string(); }
                            if let Some(v) = body_json["hdmi_target_device"].as_str() { c.hdmi_target_device = v.to_string(); }
                            if let Some(v) = body_json["send_desktop_to_ubuntu"].as_bool() { c.send_desktop_to_ubuntu = v; }
                            if let Some(v) = body_json["splitter_gain"].as_f64() { c.splitter_gain = (v as f32).clamp(0.0, 2.0); }
                            if let Some(v) = body_json["send_mic_to_discord"].as_bool() { c.send_mic_to_discord = v; }
                            if let Some(v) = body_json["discord_mic_muted"].as_bool() { c.discord_mic_muted = v; }
                            if let Some(v) = body_json["discord_listen_enabled"].as_bool() { c.discord_listen_enabled = v; }
                            if let Some(v) = body_json["discord_listen_device"].as_str() { c.discord_listen_device = v.to_string(); }
                            if let Some(v) = body_json["discord_listen_gain"].as_f64() { c.discord_listen_gain = (v as f32).clamp(0.0, 2.0); }
                            if let Some(v) = body_json["discord_listen_muted"].as_bool() { c.discord_listen_muted = v; }
                        });
                        rt_c.persist_prefs();
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/audio/refresh") => {
                        rt_c.audio.request_refresh_devices();
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/hud/config") => {
                        {
                            let mut h = rt_c.hud.lock().unwrap();
                            if let Some(v) = body_json["visible"].as_bool() { h.visible = v; }
                            if let Some(v) = body_json["locked"].as_bool() { h.locked = v; }
                            if let Some(v) = body_json["opacity"].as_f64() { h.opacity = (v as f32).clamp(0.0, 1.0); }
                            if let Some(v) = body_json["bg_color"].as_str() { h.bg_color = v.to_string(); }
                            if let Some(v) = body_json["msg_bg_color"].as_str() { h.msg_bg_color = v.to_string(); }
                            if let Some(v) = body_json["msg_bg_opacity"].as_f64() { h.msg_bg_opacity = (v as f32).clamp(0.0, 1.0); }
                            if let Some(v) = body_json["text_color"].as_str() { h.text_color = v.to_string(); }
                            if let Some(v) = body_json["author_color"].as_str() { h.author_color = v.to_string(); }
                            if let Some(v) = body_json["use_custom_author_color"].as_bool() { h.use_custom_author_color = v; }
                            if let Some(v) = body_json["border_color"].as_str() { h.border_color = v.to_string(); }
                            if let Some(v) = body_json["show_border"].as_bool() { h.show_border = v; }
                            if let Some(v) = body_json["text_shadow"].as_bool() { h.text_shadow = v; }
                            if let Some(v) = body_json["font_size"].as_f64() { h.font_size = (v as f32).clamp(10.0, 28.0); }
                            if let Some(v) = body_json["font_bold"].as_bool() { h.font_bold = v; }
                            if let Some(v) = body_json["compact"].as_bool() { h.compact = v; }
                            if let Some(v) = body_json["show_badges"].as_bool() { h.show_badges = v; }
                            if let Some(v) = body_json["show_stats"].as_bool() { h.show_stats = v; }
                            if let Some(v) = body_json["align"].as_str() {
                                if v == "left" || v == "right" { h.align = v.to_string(); }
                            }
                            if let Some(v) = body_json["corner_radius"].as_f64() { h.corner_radius = (v as f32).clamp(0.0, 16.0); }
                        }
                        rt_c.persist_prefs();
                        let _ = rt_c.proxy.send_event(AppEvent::SyncHud);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/hud/drag") => {
                        let _ = rt_c.proxy.send_event(AppEvent::HudDrag);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/hud/resize") => {
                        let _ = rt_c.proxy.send_event(AppEvent::HudResize);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/update/check") => {
                        spawn_check_for_updates(rt_c.updater.clone(), false);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/update/apply") => {
                        let rel = rt_c.updater.lock().unwrap().available.clone();
                        if let Some(r) = rel {
                            spawn_apply_self_update(rt_c.updater.clone(), r);
                            write_json(&mut s, 200, &json!({ "ok": true }));
                        } else {
                            write_json(&mut s, 400, &json!({ "error": "No update available" }));
                        }
                    }
                    ("POST", "/local/hotkeys/set") => {
                        let kind = body_json["kind"].as_str().unwrap_or("");
                        let id = body_json["id"].as_str().unwrap_or("");
                        let raw = body_json["raw"].as_str().unwrap_or("none");
                        let combo = KeyCombo::deserialize(raw);
                        {
                            let mut hk = rt_c.hotkeys.lock().unwrap();
                            match kind {
                                "action" => {
                                    if let Some(act) = ShortcutAction::from_key_id(id) {
                                        hk.actions.insert(act, combo);
                                    }
                                }
                                "scene" => {
                                    if let Some(c) = combo {
                                        hk.scenes.insert(id.to_string(), c);
                                    } else {
                                        hk.scenes.remove(id);
                                    }
                                }
                                "source" => {
                                    if let Some(c) = combo {
                                        hk.sources.insert(id.to_string(), c);
                                    } else {
                                        hk.sources.remove(id);
                                    }
                                }
                                "source_show" => {
                                    if let Some(c) = combo {
                                        hk.sources_show.insert(id.to_string(), c);
                                    } else {
                                        hk.sources_show.remove(id);
                                    }
                                }
                                "source_hide" => {
                                    if let Some(c) = combo {
                                        hk.sources_hide.insert(id.to_string(), c);
                                    } else {
                                        hk.sources_hide.remove(id);
                                    }
                                }
                                _ => {}
                            }
                        }
                        rt_c.persist_prefs();
                        let st = rt_c.build_state_json();
                        write_json(&mut s, 200, &json!({ "ok": true, "hotkeys": st["hotkeys"] }));
                    }
                    ("POST", "/local/hotkeys/reset") => {
                        {
                            let mut hk = rt_c.hotkeys.lock().unwrap();
                            hk.actions = default_shortcuts();
                            hk.scenes.clear();
                            hk.sources.clear();
                            hk.sources_show.clear();
                            hk.sources_hide.clear();
                        }
                        rt_c.persist_prefs();
                        let st = rt_c.build_state_json();
                        write_json(&mut s, 200, &json!({ "ok": true, "hotkeys": st["hotkeys"] }));
                    }
                    ("POST", "/local/hotkeys/pause") => {
                        let paused = body_json["paused"].as_bool().unwrap_or(false);
                        rt_c.hotkeys_paused.store(paused, Ordering::Relaxed);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/ubuntu/reset") => {
                        *rt_c.ubuntu.lock().unwrap() = UbuntuSetupState::default();
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/ubuntu/test") => {
                        let addr = body_json["addr"].as_str().unwrap_or("").to_string();
                        spawn_test_existing_server(rt_c.ubuntu.clone(), addr);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/ubuntu/scan") => {
                        let host = body_json["host"].as_str().unwrap_or("").to_string();
                        let port = body_json["port"].as_str().unwrap_or("22").to_string();
                        let user = body_json["user"].as_str().unwrap_or("ubuntu").to_string();
                        let pass = body_json["pass"].as_str().unwrap_or("").to_string();
                        let srv_port = body_json["server_port"].as_str().unwrap_or("8090").to_string();
                        spawn_ssh_scan_devices(rt_c.ubuntu.clone(), host, port, user, pass, srv_port);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/ubuntu/install") => {
                        let host = body_json["host"].as_str().unwrap_or("").to_string();
                        let port = body_json["port"].as_str().unwrap_or("22").to_string();
                        let user = body_json["user"].as_str().unwrap_or("ubuntu").to_string();
                        let pass = body_json["pass"].as_str().unwrap_or("").to_string();
                        let srv_port = body_json["server_port"].as_str().unwrap_or("8090").to_string();
                        let video = body_json["video"].as_str().unwrap_or("/dev/video0").to_string();
                        let audio = body_json["audio"].as_str().unwrap_or("").to_string();
                        spawn_ssh_install_server(
                            rt_c.ubuntu.clone(),
                            host,
                            port,
                            user,
                            pass,
                            srv_port,
                            video,
                            audio,
                        );
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/media/pick-dir") => {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            let s_dir = dir.to_string_lossy().to_string();
                            *rt_c.media.download_dir.lock().unwrap() = s_dir.clone();
                            rt_c.persist_prefs();
                            write_json(&mut s, 200, &json!({ "dir": s_dir }));
                        } else {
                            write_json(&mut s, 200, &json!({ "dir": Value::Null }));
                        }
                    }
                    ("POST", "/local/media/pick-file") => {
                        let picked = rfd::FileDialog::new()
                            .add_filter("Video Files", &["mkv", "mp4", "mov", "avi", "ts", "webm"])
                            .pick_file()
                            .map(|p| p.to_string_lossy().to_string());
                        write_json(&mut s, 200, &json!({ "path": picked }));
                    }
                    ("POST", "/local/media/download") => {
                        let filename = body_json["filename"].as_str().unwrap_or("").to_string();
                        let auto_compress = body_json["auto_compress"].as_bool().unwrap_or(false);
                        let encoder = body_json["encoder"].as_str().unwrap_or("auto").to_string();
                        let crf = body_json["crf"].as_u64().unwrap_or(21) as u32;
                        let container = body_json["container"].as_str().unwrap_or("mp4").to_string();
                        let delete_raw = body_json["delete_raw"].as_bool().unwrap_or(false);
                        spawn_resumable_download(
                            rt_c.media.clone(),
                            rt_c.net.clone(),
                            filename,
                            auto_compress,
                            encoder,
                            crf,
                            container,
                            delete_raw,
                        );
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/media/download/cancel") => {
                        rt_c.media.download_cancel.store(true, Ordering::Relaxed);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/media/compress") => {
                        let source_path = body_json["source_path"].as_str().unwrap_or("").to_string();
                        let encoder = body_json["encoder"].as_str().unwrap_or("auto").to_string();
                        let crf = body_json["crf"].as_u64().unwrap_or(21) as u32;
                        let container = body_json["container"].as_str().unwrap_or("mp4").to_string();
                        let delete_raw = body_json["delete_raw"].as_bool().unwrap_or(false);
                        spawn_local_compress(
                            rt_c.media.clone(),
                            source_path,
                            encoder,
                            crf,
                            container,
                            delete_raw,
                        );
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/media/compress/cancel") => {
                        rt_c.media.compress_cancel.store(true, Ordering::Relaxed);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/media/install-ffmpeg") => {
                        spawn_install_windows_ffmpeg(rt_c.media.clone());
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/media/delete-file") => {
                        let p = body_json["path"].as_str().unwrap_or("");
                        if !p.is_empty() {
                            let _ = std::fs::remove_file(p);
                            let mut cp = rt_c.media.compress.lock().unwrap();
                            if cp.last_completed_source.as_deref() == Some(p) {
                                cp.last_completed_source = None;
                            }
                        }
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/media/open-folder") => {
                        let path = body_json["path"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| rt_c.media.download_dir.lock().unwrap().clone());
                        #[cfg(windows)]
                        {
                            let p = std::path::Path::new(&path);
                            if p.is_file() {
                                let _ = std::process::Command::new("explorer")
                                    .args(["/select,", &path])
                                    .spawn();
                            } else {
                                let _ = std::process::Command::new("explorer").arg(&path).spawn();
                            }
                        }
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/wincap/refresh") => {
                        rt_c.win_cap.refresh_lists();
                        write_json(&mut s, 200, &rt_c.win_cap.to_json());
                    }
                    ("POST", "/local/wincap/config") => {
                        rt_c.win_cap.update_cfg(|c| {
                            if let Some(v) = body_json["enabled"].as_bool() { c.enabled = v; }
                            if let Some(v) = body_json["target_hwnd"].as_u64() { c.target_hwnd = v; }
                            if let Some(v) = body_json["target_title"].as_str() { c.target_title = v.to_string(); }
                            if let Some(v) = body_json["target_monitor"].as_str() { c.target_monitor = v.to_string(); }
                            if let Some(v) = body_json["client_area_only"].as_bool() { c.client_area_only = v; }
                            if let Some(v) = body_json["stretch_fill"].as_bool() { c.stretch_fill = v; }
                            if let Some(v) = body_json["auto_switch_display"].as_bool() { c.auto_switch_display = v; }
                        });
                        rt_c.persist_prefs();
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/wincap/display-mode") => {
                        let mode = body_json["mode"].as_str().unwrap_or("").to_string();
                        let wc_c = rt_c.win_cap.clone();
                        thread::spawn(move || {
                            switch_display_mode(&mode);
                            thread::sleep(Duration::from_millis(1000));
                            wc_c.refresh_lists();
                            wc_c.generation.fetch_add(1, Ordering::SeqCst);
                        });
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/discord/popout") => {
                        let url = body_json["url"].as_str().unwrap_or("").to_string();
                        if !url.is_empty() {
                            let _ = rt_c.proxy.send_event(AppEvent::OpenDiscordWindow(url));
                            write_json(&mut s, 200, &json!({ "ok": true }));
                        } else {
                            write_json(&mut s, 400, &json!({ "error": "Missing url" }));
                        }
                    }
                    ("POST", "/local/discord/close-popout") => {
                        let _ = rt_c.proxy.send_event(AppEvent::CloseDiscordWindow);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    _ => {
                        write_json(&mut s, 404, &json!({ "error": "Not found" }));
                    }
                }
            });
        }
    });

    port
}
