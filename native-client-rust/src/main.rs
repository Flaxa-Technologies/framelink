#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod client;
mod diag;
mod hotkeys;
mod local_media;
mod local_server;
mod ubuntu_setup;
mod ui_assets;
mod updater;
mod window_capture;
mod wv2_loader;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{ResizeDirection, Window, WindowBuilder};
#[cfg(windows)]
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use wry::{WebContext, WebView, WebViewBuilder};
#[cfg(windows)]
use wry::WebViewBuilderExtWindows;

use audio::{spawn_audio_routing_supervisor, SharedAudioState};
use client::SharedNetState;
use hotkeys::{
    load_client_prefs, spawn_global_hotkey_thread, HotkeyBindings, HotkeyTrigger, ShortcutAction,
};
use local_media::LocalMediaState;
use local_server::{start_local_ipc_server, AppEvent, AppRuntime, HudState};
use ubuntu_setup::UbuntuSetupState;
use ui_assets::{decode_window_icon, low_ram_webview_args, webview_data_dir};
use updater::{spawn_check_for_updates, UpdateState};
use window_capture::{spawn_window_capture_supervisor, SharedWindowCapture};

fn resolve_prefs_path() -> PathBuf {
    // Always store settings in %AppData%\FrameLink\settings.ini (never inside Downloads or exe folder!)
    let appdata = std::env::var("APPDATA")
        .or_else(|_| std::env::var("LOCALAPPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let cfg_dir = appdata.join("FrameLink");
    let _ = std::fs::create_dir_all(&cfg_dir);
    let primary = cfg_dir.join("settings.ini");
    if primary.exists() {
        return primary;
    }
    // One-time migration from legacy ini beside exe (if any)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for legacy_name in ["framelink_client.ini", "stream_studio_client.ini"] {
                let legacy = dir.join(legacy_name);
                if legacy.exists() {
                    if let Ok(data) = std::fs::read(&legacy) {
                        let _ = std::fs::write(&primary, data);
                        break;
                    }
                }
            }
        }
    }
    primary
}

fn spawn_hotkey_executor(rt: Arc<AppRuntime>, rx: mpsc::Receiver<HotkeyTrigger>) {
    thread::spawn(move || {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(3))
            .timeout(Duration::from_secs(6))
            .build();

        while let Ok(trig) = rx.recv() {
            if rt.net.stop_flag.load(Ordering::Relaxed) {
                break;
            }
            let base = rt.net.base_url();

            match trig {
                HotkeyTrigger::Action(ShortcutAction::ToggleChatHud) => {
                    let vis = {
                        let mut h = rt.hud.lock().unwrap();
                        h.visible = !h.visible;
                        h.visible
                    };
                    let _ = rt.proxy.send_event(AppEvent::SyncHud);
                    rt.push_toast(if vis { "On-Game Chat HUD Shown" } else { "On-Game Chat HUD Hidden" });
                }
                HotkeyTrigger::Action(ShortcutAction::ToggleChatHudLock) => {
                    let locked = {
                        let mut h = rt.hud.lock().unwrap();
                        h.locked = !h.locked;
                        h.locked
                    };
                    let _ = rt.proxy.send_event(AppEvent::SyncHud);
                    rt.push_toast(if locked {
                        "Chat HUD Click-Through LOCKED"
                    } else {
                        "Chat HUD UNLOCKED (Drag to move)"
                    });
                }
                HotkeyTrigger::Action(ShortcutAction::MuteMic) => {
                    let mut muted_now = false;
                    rt.audio.update_cfg(|c| {
                        c.mic_muted = !c.mic_muted;
                        muted_now = c.mic_muted;
                    });
                    rt.persist_prefs();
                    rt.push_toast(if muted_now { "Windows Mic Muted" } else { "Windows Mic Unmuted" });
                }
                HotkeyTrigger::Action(ShortcutAction::MuteDiscordMic) => {
                    let mut muted_now = false;
                    rt.audio.update_cfg(|c| {
                        c.discord_mic_muted = !c.discord_mic_muted;
                        muted_now = c.discord_mic_muted;
                    });
                    rt.persist_prefs();
                    rt.push_toast(if muted_now { "Discord Mic Muted" } else { "Discord Mic Live" });
                }
                HotkeyTrigger::Action(ShortcutAction::MuteDiscordListen) => {
                    let mut muted_now = false;
                    rt.audio.update_cfg(|c| {
                        c.discord_listen_muted = !c.discord_listen_muted;
                        muted_now = c.discord_listen_muted;
                    });
                    rt.persist_prefs();
                    rt.push_toast(if muted_now { "Discord Deafened" } else { "Discord Audio Unmuted" });
                }
                HotkeyTrigger::Action(ShortcutAction::ToggleWindowCapture) => {
                    let mut enabled_now = false;
                    rt.win_cap.update_cfg(|c| {
                        c.enabled = !c.enabled;
                        enabled_now = c.enabled;
                    });
                    rt.persist_prefs();
                    rt.push_toast(if enabled_now {
                        "Game / Window Capture ON"
                    } else {
                        "Game Capture OFF (Entire Display)"
                    });
                }
                HotkeyTrigger::Action(act) => {
                    if base.is_empty() {
                        continue;
                    }
                    match act {
                        ShortcutAction::RecToggle => {
                            if let Ok(resp) = agent.get(&format!("{}/api/status", base)).call() {
                                if let Ok(st) = resp.into_json::<Value>() {
                                    let active = st["recording"]["active"].as_bool().unwrap_or(false);
                                    let ep = if active { "/api/recording/stop" } else { "/api/recording/start" };
                                    if agent.post(&format!("{}{}", base, ep)).call().is_ok() {
                                        rt.push_toast(if active { "Recording Stopped" } else { "Recording Started" });
                                    }
                                }
                            }
                        }
                        ShortcutAction::RecPause => {
                            if let Ok(resp) = agent.get(&format!("{}/api/status", base)).call() {
                                if let Ok(st) = resp.into_json::<Value>() {
                                    let paused = st["recording"]["paused"].as_bool().unwrap_or(false);
                                    let ep = if paused { "/api/recording/resume" } else { "/api/recording/pause" };
                                    if agent.post(&format!("{}{}", base, ep)).call().is_ok() {
                                        rt.push_toast(if paused { "Recording Resumed" } else { "Recording Paused" });
                                    }
                                }
                            }
                        }
                        ShortcutAction::StreamLandToggle => {
                            if let Ok(resp) = agent.get(&format!("{}/api/status", base)).call() {
                                if let Ok(st) = resp.into_json::<Value>() {
                                    let active = st["streaming"]["landscape"]["active"].as_bool().unwrap_or(false);
                                    let ep = if active {
                                        "/api/stream/landscape/stop"
                                    } else {
                                        "/api/stream/landscape/start"
                                    };
                                    if agent.post(&format!("{}{}", base, ep)).call().is_ok() {
                                        rt.push_toast(if active {
                                            "16:9 Stream Stopped"
                                        } else {
                                            "16:9 Stream Started"
                                        });
                                    }
                                }
                            }
                        }
                        ShortcutAction::StreamPortToggle => {
                            if let Ok(resp) = agent.get(&format!("{}/api/status", base)).call() {
                                if let Ok(st) = resp.into_json::<Value>() {
                                    let active = st["streaming"]["portrait"]["active"].as_bool().unwrap_or(false);
                                    let ep = if active {
                                        "/api/stream/portrait/stop"
                                    } else {
                                        "/api/stream/portrait/start"
                                    };
                                    if agent.post(&format!("{}{}", base, ep)).call().is_ok() {
                                        rt.push_toast(if active {
                                            "9:16 Stream Stopped"
                                        } else {
                                            "9:16 Stream Started"
                                        });
                                    }
                                }
                            }
                        }
                        ShortcutAction::MuteMaster => {
                            if let Ok(resp) = agent.get(&format!("{}/api/config", base)).call() {
                                if let Ok(cfg) = resp.into_json::<Value>() {
                                    let muted = !cfg["audio"]["master_muted"].as_bool().unwrap_or(false);
                                    let _ = agent
                                        .put(&format!("{}/api/config", base))
                                        .send_json(json!({ "audio": { "master_muted": muted } }));
                                    rt.push_toast(if muted { "HDMI Audio Muted" } else { "HDMI Audio Unmuted" });
                                }
                            }
                        }
                        ShortcutAction::NextScene => {
                            if let Ok(resp) = agent.get(&format!("{}/api/config", base)).call() {
                                if let Ok(cfg) = resp.into_json::<Value>() {
                                    if let Some(scenes) = cfg["scenes"].as_array() {
                                        if !scenes.is_empty() {
                                            let cur = cfg["active_landscape_scene_id"].as_str().unwrap_or("");
                                            let idx = scenes
                                                .iter()
                                                .position(|s| s["id"].as_str() == Some(cur))
                                                .unwrap_or(0);
                                            let next = &scenes[(idx + 1) % scenes.len()];
                                            if let Some(nid) = next["id"].as_str() {
                                                let _ = agent
                                                    .put(&format!("{}/api/config", base))
                                                    .send_json(json!({ "active_landscape_scene_id": nid }));
                                                rt.push_toast(format!(
                                                    "Scene: {}",
                                                    next["name"].as_str().unwrap_or(nid)
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        ShortcutAction::ToggleBrb => {
                            if let Ok(resp) = agent.get(&format!("{}/api/config", base)).call() {
                                if let Ok(cfg) = resp.into_json::<Value>() {
                                    let next = !cfg["stream_tools"]["brb_active"].as_bool().unwrap_or(false);
                                    let _ = agent
                                        .put(&format!("{}/api/stream-tools", base))
                                        .send_json(json!({ "brb_active": next }));
                                    rt.push_toast(if next { "BRB Screen ON" } else { "BRB Screen OFF" });
                                }
                            }
                        }
                        ShortcutAction::TogglePrivacyShield => {
                            if let Ok(resp) = agent.get(&format!("{}/api/config", base)).call() {
                                if let Ok(cfg) = resp.into_json::<Value>() {
                                    let next = !cfg["stream_tools"]["privacy_shield"].as_bool().unwrap_or(false);
                                    let _ = agent
                                        .put(&format!("{}/api/stream-tools", base))
                                        .send_json(json!({ "privacy_shield": next }));
                                    rt.push_toast(if next {
                                        "Privacy Shield ON"
                                    } else {
                                        "Privacy Shield OFF"
                                    });
                                }
                            }
                        }
                        ShortcutAction::DropMarker => {
                            if agent
                                .post(&format!("{}/api/stream-tools/marker", base))
                                .send_json(json!({ "label": "Highlight (Hotkey)" }))
                                .is_ok()
                            {
                                rt.push_toast("Stream Highlight Marker Dropped!");
                            }
                        }
                        _ => {}
                    }
                }
                HotkeyTrigger::SwitchScene(sid) => {
                    if base.is_empty() {
                        continue;
                    }
                    if let Ok(resp) = agent.get(&format!("{}/api/config", base)).call() {
                        if let Ok(cfg) = resp.into_json::<Value>() {
                            let is_port = cfg["portrait_scenes"]
                                .as_array()
                                .map(|a| a.iter().any(|s| s["id"].as_str() == Some(&sid)))
                                .unwrap_or(false);
                            let patch = if is_port {
                                json!({ "active_portrait_scene_id": sid })
                            } else {
                                json!({ "active_landscape_scene_id": sid })
                            };
                            let _ = agent.put(&format!("{}/api/config", base)).send_json(patch);
                            rt.push_toast("Switched Scene (Hotkey)");
                        }
                    }
                }
                HotkeyTrigger::ToggleSource(_)
                | HotkeyTrigger::ShowSource(_)
                | HotkeyTrigger::HideSource(_) => {
                    if base.is_empty() {
                        continue;
                    }
                    let (oid, force_mode): (String, Option<bool>) = match trig {
                        HotkeyTrigger::ShowSource(id) => (id, Some(true)),
                        HotkeyTrigger::HideSource(id) => (id, Some(false)),
                        HotkeyTrigger::ToggleSource(id) => (id, None),
                        _ => unreachable!(),
                    };
                    if let Ok(resp) = agent.get(&format!("{}/api/config", base)).call() {
                        if let Ok(mut cfg) = resp.into_json::<Value>() {
                            let mut found_name = String::new();
                            let mut now_on = false;
                            for list_key in ["scenes", "portrait_scenes"] {
                                if let Some(scenes) = cfg[list_key].as_array_mut() {
                                    for sc in scenes {
                                        if let Some(sources) = sc["sources"].as_array_mut() {
                                            for src in sources {
                                                if src["id"].as_str() == Some(&oid) {
                                                    let cur = src["enabled"].as_bool().unwrap_or(true);
                                                    let next = force_mode.unwrap_or(!cur);
                                                    src["enabled"] = json!(next);
                                                    now_on = next;
                                                    found_name =
                                                        src["name"].as_str().unwrap_or(&oid).to_string();
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if !found_name.is_empty() {
                                let _ = agent.put(&format!("{}/api/config", base)).send_json(json!({
                                    "scenes": cfg["scenes"],
                                    "portrait_scenes": cfg["portrait_scenes"],
                                }));
                                rt.push_toast(format!(
                                    "{}: {}",
                                    found_name,
                                    if now_on { "Shown" } else { "Hidden" }
                                ));
                            }
                        }
                    }
                }
            }
        }
    });
}

#[cfg(windows)]
fn apply_hud_win32_style(win: &Window, locked: bool) {
    use winapi::shared::windef::HWND;
    use winapi::um::winuser::{
        GetWindowLongPtrW, SetClassLongPtrW, SetWindowLongPtrW, SetWindowPos, GCLP_HBRBACKGROUND,
        GWL_EXSTYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: HWND,
            dwAttribute: u32,
            pvAttribute: *const std::ffi::c_void,
            cbAttribute: u32,
        ) -> i32;
    }

    let hwnd = win.hwnd() as HWND;
    unsafe {
        // Prevent Windows WM_ERASEBKGND from painting a solid white brush when switching apps
        SetClassLongPtrW(hwnd, GCLP_HBRBACKGROUND, 0);

        // Disable Win11 DWM rounded-corner white backdrop on transparent WebView2 HWNDs
        // DWMWA_WINDOW_CORNER_PREFERENCE = 33, DWMWCP_DONOTROUND = 1
        let dont_round: u32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            33,
            (&dont_round as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );

        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        ex |= WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED;
        if locked {
            ex |= WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        } else {
            ex &= !(WS_EX_NOACTIVATE | WS_EX_TRANSPARENT);
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

fn main() {
    diag::init_diag();
    wv2_loader::init();
    diag::log("BOOT", "FrameLink WebView2 client starting");

    let prefs_path = resolve_prefs_path();
    let prefs = load_client_prefs(&prefs_path);
    let first_run = prefs.server_addr.trim().is_empty();

    let net = SharedNetState::new(prefs.server_addr.clone());
    let audio = SharedAudioState::new();
    audio.update_cfg(|c| {
        c.mic_enabled = prefs.mic_enabled;
        c.mic_device = prefs.mic_device.clone();
        c.mic_gain = prefs.mic_gain;
        c.mic_muted = prefs.mic_muted;
        c.mic_noise_gate_db = prefs.mic_noise_gate_db;
        c.mic_compressor = prefs.mic_compressor;
        c.route_mic_to_hdmi = prefs.route_mic_to_hdmi;
        c.send_mic_to_ubuntu = prefs.send_mic_to_ubuntu;
        c.splitter_enabled = prefs.splitter_enabled;
        c.loopback_device = prefs.loopback_device.clone();
        c.hdmi_target_device = prefs.hdmi_target_device.clone();
        c.send_desktop_to_ubuntu = prefs.send_desktop_to_ubuntu;
        c.splitter_gain = prefs.splitter_gain;
        c.send_mic_to_discord = prefs.send_mic_to_discord;
        c.discord_mic_muted = prefs.discord_mic_muted;
        c.discord_listen_enabled = prefs.discord_listen_enabled;
        c.discord_listen_device = prefs.discord_listen_device.clone();
        c.discord_listen_gain = prefs.discord_listen_gain;
        c.discord_listen_muted = prefs.discord_listen_muted;
    });

    let hk_bindings = Arc::new(Mutex::new(HotkeyBindings {
        actions: prefs.shortcuts.clone(),
        scenes: prefs.scene_hotkeys.clone(),
        sources: prefs.source_hotkeys.clone(),
        sources_show: prefs.source_show_hotkeys.clone(),
        sources_hide: prefs.source_hide_hotkeys.clone(),
    }));
    let hk_paused = Arc::new(AtomicBool::new(false));
    let updater = Arc::new(Mutex::new(UpdateState::default()));
    let ubuntu = Arc::new(Mutex::new(UbuntuSetupState::default()));
    let media = LocalMediaState::new();
    if !prefs.download_dir.trim().is_empty() {
        *media.download_dir.lock().unwrap() = prefs.download_dir.clone();
    }
    let win_cap = SharedWindowCapture::new();
    win_cap.update_cfg(|c| {
        c.target_monitor = prefs.wc_target_monitor.clone();
        c.client_area_only = prefs.wc_client_area_only;
        c.stretch_fill = prefs.wc_stretch_fill;
        c.auto_switch_display = prefs.wc_auto_switch_display;
    });
    let wc_stop = Arc::new(AtomicBool::new(false));

    let hud_state = HudState {
        visible: false,
        locked: false,
        opacity: prefs.chat_hud_opacity,
        bg_color: prefs.chat_hud_bg_color.clone(),
        msg_bg_color: prefs.chat_hud_msg_bg_color.clone(),
        msg_bg_opacity: prefs.chat_hud_msg_bg_opacity,
        text_color: prefs.chat_hud_text_color.clone(),
        author_color: prefs.chat_hud_author_color.clone(),
        use_custom_author_color: prefs.chat_hud_use_custom_author_color,
        border_color: prefs.chat_hud_border_color.clone(),
        show_border: prefs.chat_hud_show_border,
        text_shadow: prefs.chat_hud_text_shadow,
        font_size: prefs.chat_hud_font_size,
        font_bold: prefs.chat_hud_font_bold,
        compact: prefs.chat_hud_compact,
        show_badges: prefs.chat_hud_show_badges,
        show_stats: prefs.chat_hud_show_stats,
        align: prefs.chat_hud_align.clone(),
        corner_radius: prefs.chat_hud_corner_radius,
    };

    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let rt = Arc::new(AppRuntime {
        prefs_path,
        prefs: Mutex::new(prefs),
        first_run: AtomicBool::new(first_run),
        net: net.clone(),
        audio: audio.clone(),
        hotkeys: hk_bindings.clone(),
        hotkeys_paused: hk_paused.clone(),
        updater: updater.clone(),
        ubuntu,
        media,
        win_cap: win_cap.clone(),
        hud: Mutex::new(hud_state),
        discord_popout_open: AtomicBool::new(false),
        toast: Mutex::new((0, String::new())),
        proxy,
    });

    // Background supervisors
    spawn_audio_routing_supervisor(audio.clone(), net.clone());
    spawn_window_capture_supervisor(win_cap.clone(), wc_stop.clone());
    let (hk_tx, hk_rx) = mpsc::channel();
    spawn_global_hotkey_thread(hk_bindings, hk_paused, net.clone(), hk_tx);
    spawn_hotkey_executor(rt.clone(), hk_rx);
    spawn_check_for_updates(updater, true);

    // Local ultra-lightweight HTTP IPC server serving embedded React UI
    let ipc_port = start_local_ipc_server(rt.clone());
    diag::log("BOOT", &format!("Local IPC server listening on 127.0.0.1:{}", ipc_port));

    // Shared WebView2 context (single browser process for Main + HUD -> low RAM!)
    let mut web_ctx = WebContext::new(Some(webview_data_dir("WebView2")));

    let mut win_builder = WindowBuilder::new()
        .with_title("FrameLink")
        .with_inner_size(LogicalSize::new(1360.0, 820.0))
        .with_min_inner_size(LogicalSize::new(960.0, 620.0));
    if let Some(icon) = decode_window_icon() {
        win_builder = win_builder.with_window_icon(Some(icon));
    }
    let main_window = win_builder.build(&event_loop).expect("Failed to create main window");

    let main_url = format!("http://127.0.0.1:{}/?desktop=1", ipc_port);
    let main_wb = WebViewBuilder::new_with_web_context(&mut web_ctx)
        .with_devtools(false)
        .with_background_color((24, 26, 31, 255))
        .with_url(&main_url);
    #[cfg(windows)]
    let main_wb = main_wb
        .with_additional_browser_args(low_ram_webview_args())
        .with_browser_accelerator_keys(false);
    let _main_webview = main_wb.build(&main_window).expect("Failed to initialize WebView2");

    let mut hud_slot: Option<(Window, WebView)> = None;
    let mut discord_slot: Option<(Window, WebView)> = None;
    let main_id = main_window.id();

    event_loop.run(move |event, elwt, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent { window_id, event, .. } => {
                if let WindowEvent::CloseRequested = event {
                    if window_id == main_id {
                        rt.persist_prefs();
                        wc_stop.store(true, Ordering::Relaxed);
                        rt.net.stop_flag.store(true, Ordering::Relaxed);
                        hud_slot = None;
                        discord_slot = None;
                        *control_flow = ControlFlow::Exit;
                    } else if let Some((ref hw, _)) = hud_slot {
                        if hw.id() == window_id {
                            rt.hud.lock().unwrap().visible = false;
                            hud_slot = None;
                        }
                    } else if let Some((ref dw, _)) = discord_slot {
                        if dw.id() == window_id {
                            rt.discord_popout_open.store(false, Ordering::Relaxed);
                            discord_slot = None;
                        }
                    }
                }
            }
            Event::UserEvent(AppEvent::SyncHud) => {
                let h = rt.hud.lock().unwrap().clone();
                if h.visible {
                    if hud_slot.is_none() {
                        let hb = WindowBuilder::new()
                            .with_title("FrameLink Chat HUD")
                            .with_inner_size(LogicalSize::new(360.0, 440.0))
                            .with_decorations(false)
                            .with_transparent(true)
                            .with_always_on_top(true);
                        #[cfg(windows)]
                        let hb = hb
                            .with_undecorated_shadow(false)
                            .with_skip_taskbar(true);
                        let hw = hb.build(elwt);
                        if let Ok(hw) = hw {
                            let _ = hw.set_ignore_cursor_events(h.locked);
                            #[cfg(windows)]
                            apply_hud_win32_style(&hw, h.locked);
                            let hud_url = format!("http://127.0.0.1:{}/?mode=hud&desktop=1", ipc_port);
                            let hwb = WebViewBuilder::new_with_web_context(&mut web_ctx)
                                .with_devtools(false)
                                .with_transparent(true)
                                .with_background_color((0, 0, 0, 0))
                                .with_url(&hud_url);
                            #[cfg(windows)]
                            let hwb = hwb
                                .with_additional_browser_args(low_ram_webview_args())
                                .with_browser_accelerator_keys(false);
                            if let Ok(hwv) = hwb.build(&hw) {
                                hud_slot = Some((hw, hwv));
                            }
                        }
                    } else if let Some((ref hw, _)) = hud_slot {
                        let _ = hw.set_ignore_cursor_events(h.locked);
                        #[cfg(windows)]
                        apply_hud_win32_style(hw, h.locked);
                        hw.set_always_on_top(true);
                    }
                } else {
                    // Drop HUD window & WebView to release 100% of HUD RAM when hidden
                    hud_slot = None;
                }
            }
            Event::UserEvent(AppEvent::HudDrag) => {
                if let Some((ref hw, _)) = hud_slot {
                    let _ = hw.drag_window();
                }
            }
            Event::UserEvent(AppEvent::HudResize) => {
                if let Some((ref hw, _)) = hud_slot {
                    let _ = hw.drag_resize_window(ResizeDirection::SouthEast);
                }
            }
            Event::UserEvent(AppEvent::OpenDiscordWindow(url)) => {
                if let Some((ref dw, _)) = discord_slot {
                    dw.set_minimized(false);
                    dw.set_focus();
                } else {
                    let mut db = WindowBuilder::new()
                        .with_title("FrameLink — Remote Discord")
                        .with_inner_size(LogicalSize::new(1080.0, 680.0))
                        .with_min_inner_size(LogicalSize::new(520.0, 420.0));
                    if let Some(icon) = decode_window_icon() {
                        db = db.with_window_icon(Some(icon));
                    }
                    if let Ok(dw) = db.build(elwt) {
                        let dwb = WebViewBuilder::new_with_web_context(&mut web_ctx)
                            .with_devtools(false)
                            .with_background_color((30, 31, 34, 255))
                            .with_url(&url);
                        #[cfg(windows)]
                        let dwb = dwb
                            .with_additional_browser_args(low_ram_webview_args())
                            .with_browser_accelerator_keys(false);
                        if let Ok(dwv) = dwb.build(&dw) {
                            discord_slot = Some((dw, dwv));
                            rt.discord_popout_open.store(true, Ordering::Relaxed);
                        }
                    }
                }
            }
            Event::UserEvent(AppEvent::CloseDiscordWindow) => {
                discord_slot = None;
                rt.discord_popout_open.store(false, Ordering::Relaxed);
            }
            _ => {}
        }
    });
}
