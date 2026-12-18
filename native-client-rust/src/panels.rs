use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Color32, RichText, Sense, Stroke, TextureOptions, Vec2};
use egui_phosphor::regular as ic;
use serde_json::{json, Value};

use crate::client::{
    fetch_assets, spawn_background_download, spawn_cancel_compression, spawn_chat_action,
    spawn_chat_connect, spawn_clear_markers, spawn_compress_recording, spawn_delete_recording,
    spawn_probe_recording, spawn_render_browser, spawn_stream_marker, spawn_stream_tools_put,
    spawn_upload_asset, start_inapp_player, NetUiEvent,
};
use crate::hotkeys::{
    default_shortcuts, egui_key_to_vk, save_client_prefs, ClientPrefs, HotkeyTarget, KeyCombo,
    ShortcutAction,
};
use crate::models::{format_hex_rgba, parse_hex_color};
use crate::{SettingsTab, StreamStudioApp};

pub fn style_pill_button(
    ui: &mut egui::Ui,
    text: impl Into<egui::WidgetText>,
    bg: Color32,
    border: Color32,
    size: Option<Vec2>,
) -> egui::Response {
    let btn = egui::Button::new(text)
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(5.0);
    if let Some(sz) = size {
        ui.add_sized(sz, btn)
    } else {
        ui.add(btn)
    }
}

pub fn draw_level_bar(ui: &mut egui::Ui, lbl: &str, db: f32, muted: bool) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(lbl).small().color(Color32::from_rgb(148, 163, 184)));
        let pct = if muted { 0.0 } else { ((db + 60.0) / 60.0).clamp(0.0, 1.0) };
        let bar_w = (ui.available_width() - 42.0).max(36.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 8.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 3.0, Color32::from_rgb(10, 14, 22));
        if pct > 0.005 {
            let fill = egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * pct, rect.height()));
            let col = if pct > 0.86 {
                Color32::from_rgb(239, 68, 68)
            } else if pct > 0.68 {
                Color32::from_rgb(234, 179, 8)
            } else {
                Color32::from_rgb(34, 197, 94)
            };
            p.rect_filled(fill, 3.0, col);
        }
        ui.label(RichText::new(format!("{:.0}dB", db)).small().monospace());
    });
}

impl StreamStudioApp {
    pub(crate) fn save_prefs(&self) {
        let b = self.shortcuts.lock().unwrap().clone();
        let ac = self.audio.cfg.lock().unwrap().clone();
        let prefs = ClientPrefs {
            server_addr: self.server_input.clone(),
            shortcuts: b.actions,
            scene_hotkeys: b.scenes,
            source_hotkeys: b.sources,
            mic_device: ac.mic_device,
            loopback_device: ac.loopback_device,
            hdmi_target_device: ac.hdmi_target_device,
            send_desktop_to_ubuntu: ac.send_desktop_to_ubuntu,
            mic_noise_gate_db: ac.mic_noise_gate_db,
            dock_height: self.dock_height,
            preview_fps: self.net.preview_fps.load(std::sync::atomic::Ordering::Relaxed),
            chat_platform: self.chat_platform_input.clone(),
            chat_target: self.chat_target_input.clone(),
            chat_hud_opacity: self.chat_hud_opacity,
            chat_hud_font_size: self.chat_hud_font_size,
            chat_hud_show_stats: self.chat_hud_show_stats,
        };
        save_client_prefs(&self.ini_path, &prefs);
    }

    fn poll_shortcut_capture(&mut self, ctx: &egui::Context) {
        let Some(target) = self.listening_shortcut.clone() else {
            self.hotkey_capture_paused.store(false, Ordering::Relaxed);
            return;
        };
        self.hotkey_capture_paused.store(true, Ordering::Relaxed);
        let mut captured: Option<Option<KeyCombo>> = None;
        ctx.input(|inp| {
            if inp.key_pressed(egui::Key::Escape) {
                captured = Some(None);
                return;
            }
            for ev in &inp.events {
                if let egui::Event::Key { key, pressed: true, modifiers, .. } = ev {
                    if let Some(vk) = egui_key_to_vk(*key) {
                        captured = Some(Some(KeyCombo {
                            ctrl: modifiers.ctrl,
                            alt: modifiers.alt,
                            shift: modifiers.shift,
                            vk,
                        }));
                        break;
                    }
                }
            }
        });
        if let Some(result) = captured {
            if let Some(combo) = result {
                {
                    let mut g = self.shortcuts.lock().unwrap();
                    match &target {
                        HotkeyTarget::Action(act) => {
                            g.actions.insert(*act, Some(combo));
                        }
                        HotkeyTarget::Scene(sid) => {
                            g.scenes.insert(sid.clone(), combo);
                        }
                        HotkeyTarget::Source(oid) => {
                            g.sources.insert(oid.clone(), combo);
                        }
                    }
                }
                self.save_prefs();
            }
            self.listening_shortcut = None;
            self.hotkey_capture_paused.store(false, Ordering::Relaxed);
        }
    }

    fn draw_hotkey_row(&mut self, ui: &mut egui::Ui, label: &str, target: HotkeyTarget, combo: Option<&KeyCombo>) {
        ui.horizontal(|ui| {
            ui.set_min_height(25.0);
            ui.add_sized([235.0, 22.0], egui::Label::new(label).truncate());
            let is_listening = self.listening_shortcut.as_ref() == Some(&target);
            let binding_txt = if is_listening {
                "Press key combo... (Esc cancel)".to_string()
            } else {
                combo
                    .map(|c| c.format_label())
                    .unwrap_or_else(|| "Disabled (None)".into())
            };
            let pill_col = if is_listening {
                Color32::from_rgb(30, 64, 175)
            } else if combo.is_some() {
                Color32::from_rgb(24, 34, 52)
            } else {
                Color32::from_rgb(20, 24, 32)
            };
            if style_pill_button(
                ui,
                binding_txt,
                pill_col,
                Color32::from_rgb(51, 65, 85),
                Some(Vec2::new(190.0, 23.0)),
            )
            .clicked()
            {
                self.listening_shortcut = Some(target.clone());
            }
            if ui
                .button(format!("{} Clear", ic::X_CIRCLE))
                .on_hover_text("Completely disable this shortcut")
                .clicked()
            {
                {
                    let mut g = self.shortcuts.lock().unwrap();
                    match &target {
                        HotkeyTarget::Action(act) => {
                            g.actions.insert(*act, None);
                        }
                        HotkeyTarget::Scene(sid) => {
                            g.scenes.remove(sid);
                        }
                        HotkeyTarget::Source(oid) => {
                            g.sources.remove(oid);
                        }
                    }
                }
                self.save_prefs();
            }
        });
    }

    pub(crate) fn refresh_assets_list(&self, ctx: &egui::Context) {
        let base = self.net.base_url();
        let tx = self.net_tx.clone();
        let ctx_c = ctx.clone();
        std::thread::spawn(move || {
            if let Ok(list) = fetch_assets(&base) {
                let _ = tx.send(NetUiEvent::AssetsLoaded(list));
                ctx_c.request_repaint();
            }
        });
    }

    pub(crate) fn render_props_window(&mut self, ctx: &egui::Context) {
        if !self.show_props_win {
            return;
        }
        let mut open = self.show_props_win;
        let orient = self.edit_orientation().to_string();
        let sid_opt = self.selected_source_id.clone();
        let src_opt = sid_opt.as_ref().and_then(|sid| {
            self.get_active_scene(&orient)
                .and_then(|sc| sc.sources.into_iter().find(|s| &s.id == sid))
        });

        let mut need_asset_refresh = false;

        egui::Window::new(format!("{} Source Properties", ic::SLIDERS))
            .open(&mut open)
            .resizable(true)
            .default_width(430.0)
            .show(ctx, |ui| {
                let Some(mut src) = src_opt else {
                    ui.label("Select a source on the canvas or in Sources.");
                    return;
                };
                let mut changed = false;

                egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Name:");
                        if ui.text_edit_singleline(&mut src.name).changed() {
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("X");
                        changed |= ui.add(egui::DragValue::new(&mut src.x)).changed();
                        ui.label("Y");
                        changed |= ui.add(egui::DragValue::new(&mut src.y)).changed();
                        ui.label("W");
                        changed |= ui.add(egui::DragValue::new(&mut src.width).range(16..=3840)).changed();
                        ui.label("H");
                        changed |= ui.add(egui::DragValue::new(&mut src.height).range(16..=3840)).changed();
                    });

                    if src.source_type == "image" || src.source_type == "video" {
                        ui.separator();
                        let is_vid = src.source_type == "video";
                        ui.strong(if is_vid { "Video Overlay File" } else { "Image Overlay File" });

                        let kind_filter = if is_vid { "video" } else { "image" };
                        let matching: Vec<_> = self
                            .assets
                            .iter()
                            .filter(|a| a.kind.is_empty() || a.kind == kind_filter)
                            .cloned()
                            .collect();
                        let cur_asset = src.asset_path.clone().unwrap_or_default();

                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt("asset_select_combo")
                                .selected_text(if cur_asset.is_empty() { "Select uploaded asset..." } else { &cur_asset })
                                .width(230.0)
                                .show_ui(ui, |ui| {
                                    for a in &matching {
                                        if ui.selectable_label(cur_asset == a.filename, &a.filename).clicked() {
                                            src.asset_path = Some(a.filename.clone());
                                            changed = true;
                                        }
                                    }
                                });
                            if ui.button(format!("{} Refresh", ic::ARROWS_CLOCKWISE)).clicked() {
                                need_asset_refresh = true;
                            }
                        });

                        if ui.button(format!("{} Upload {} from PC...", ic::UPLOAD_SIMPLE, if is_vid { "Video" } else { "Image" })).clicked() {
                            let dlg = if is_vid {
                                rfd::FileDialog::new().add_filter("Video", &["mp4", "mkv", "webm", "mov"])
                            } else {
                                rfd::FileDialog::new().add_filter("Image", &["png", "jpg", "jpeg", "webp", "gif"])
                            };
                            if let Some(path) = dlg.pick_file() {
                                spawn_upload_asset(
                                    self.net.base_url(),
                                    src.id.clone(),
                                    path,
                                    self.net_tx.clone(),
                                    ctx.clone(),
                                );
                            }
                        }

                        let mut op = src.opacity.unwrap_or(1.0);
                        if ui.add(egui::Slider::new(&mut op, 0.05..=1.0).text("Opacity")).changed() {
                            src.opacity = Some(op);
                            changed = true;
                        }
                        if is_vid {
                            let mut lp = src.loop_video.unwrap_or(true);
                            if ui.checkbox(&mut lp, "Loop Video Continuously").changed() {
                                src.loop_video = Some(lp);
                                changed = true;
                            }
                        }
                    } else if src.source_type == "browser" {
                        ui.separator();
                        ui.strong("Real Headless Browser Source (Playwright)");
                        ui.label(RichText::new("Enter a live URL OR custom HTML/CSS to render transparently on Ubuntu.").small().color(Color32::GRAY));

                        let mut url = src.url.clone().unwrap_or_default();
                        ui.horizontal(|ui| {
                            ui.label("Live URL:");
                            if ui.add(egui::TextEdit::singleline(&mut url).hint_text("https://... (optional)").desired_width(290.0)).changed() {
                                src.url = Some(url);
                                changed = true;
                            }
                        });

                        let mut html = src.html_content.clone().unwrap_or_default();
                        ui.label("Or Custom HTML/CSS Overlay:");
                        if ui.add(
                            egui::TextEdit::multiline(&mut html)
                                .desired_rows(4)
                                .desired_width(380.0)
                                .hint_text("<div style='padding:14px;background:rgba(15,23,42,0.85);color:#38bdf8;border-radius:10px;border:2px solid #38bdf8;font-family:sans-serif'>LIVE HUD</div>"),
                        ).changed() {
                            src.html_content = Some(html);
                            changed = true;
                        }

                        let mut live = src.live.unwrap_or(false);
                        let mut rfps = src.refresh_fps.unwrap_or(1.0);
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut live, "Live Auto-Refresh").changed() {
                                src.live = Some(live);
                                changed = true;
                            }
                            if ui.add(egui::DragValue::new(&mut rfps).range(0.2..=4.0).speed(0.1).suffix(" fps")).changed() {
                                src.refresh_fps = Some(rfps);
                                changed = true;
                            }
                        });

                        ui.collapsing("Fallback Badge Style (when URL & HTML are empty)", |ui| {
                            let mut ttl = src.text.clone().unwrap_or_default();
                            let mut sub = src.subtitle.clone().unwrap_or_default();
                            if ui.text_edit_singleline(&mut ttl).changed() {
                                src.text = Some(ttl);
                                changed = true;
                            }
                            if ui.text_edit_singleline(&mut sub).changed() {
                                src.subtitle = Some(sub);
                                changed = true;
                            }
                        });

                        if style_pill_button(
                            ui,
                            format!("{} Render / Apply Browser Overlay", ic::GLOBE),
                            Color32::from_rgb(30, 64, 175),
                            Color32::from_rgb(59, 130, 246),
                            None,
                        ).clicked() {
                            let base = self.net.base_url();
                            let payload = json!({
                                "width": src.width,
                                "height": src.height,
                                "url": src.url.clone().unwrap_or_default(),
                                "html_content": src.html_content.clone().unwrap_or_default(),
                                "title": src.text.clone().unwrap_or_else(|| src.name.clone()),
                                "subtitle": src.subtitle.clone().unwrap_or_default(),
                                "bg_color": src.bg_color.clone().unwrap_or_else(|| "#0f172ad9".into()),
                                "text_color": src.color.clone().unwrap_or_else(|| "#f8fafc".into()),
                                "live": src.live.unwrap_or(false),
                                "refresh_fps": src.refresh_fps.unwrap_or(1.0),
                            });
                            spawn_render_browser(base, src.id.clone(), payload, self.net_tx.clone(), ctx.clone());
                        }
                    } else if src.source_type == "text" {
                        ui.separator();
                        let mut txt = src.text.clone().unwrap_or_default();
                        ui.label("Text:");
                        if ui.text_edit_multiline(&mut txt).changed() {
                            src.text = Some(txt);
                            changed = true;
                        }
                        let mut fsz = src.font_size.unwrap_or(36);
                        if ui.add(egui::Slider::new(&mut fsz, 12..=120).text("Font Size")).changed() {
                            src.font_size = Some(fsz);
                            changed = true;
                        }
                        let mut tcol = parse_hex_color(src.color.as_deref().unwrap_or("#f8fafc"), [248, 250, 252, 255]);
                        ui.horizontal(|ui| {
                            ui.label("Text Color:");
                            if ui.color_edit_button_srgba_unmultiplied(&mut tcol).changed() {
                                src.color = Some(format_hex_rgba(tcol));
                                changed = true;
                            }
                        });
                        let mut box_on = src.box_enabled.unwrap_or(src.bg_color.is_some());
                        if ui.checkbox(&mut box_on, "Background Box").changed() {
                            src.box_enabled = Some(box_on);
                            changed = true;
                        }
                        if box_on {
                            let mut bcol = parse_hex_color(src.bg_color.as_deref().unwrap_or("#0f172acc"), [15, 23, 42, 200]);
                            ui.horizontal(|ui| {
                                ui.label("Box Color & Alpha:");
                                if ui.color_edit_button_srgba_unmultiplied(&mut bcol).changed() {
                                    src.bg_color = Some(format_hex_rgba(bcol));
                                    changed = true;
                                }
                            });
                        }
                    } else if src.source_type == "hdmi" {
                        ui.separator();
                        ui.label("Crop (1920x1080):");
                        let mut cx = src.crop_x.unwrap_or(0);
                        let mut cy = src.crop_y.unwrap_or(0);
                        let mut cw_c = src.crop_w.unwrap_or(1920);
                        let mut ch_c = src.crop_h.unwrap_or(1080);
                        ui.horizontal(|ui| {
                            ui.label("CX");
                            changed |= ui.add(egui::DragValue::new(&mut cx).range(0..=1900)).changed();
                            ui.label("CY");
                            changed |= ui.add(egui::DragValue::new(&mut cy).range(0..=1060)).changed();
                            ui.label("CW");
                            changed |= ui.add(egui::DragValue::new(&mut cw_c).range(64..=1920)).changed();
                            ui.label("CH");
                            changed |= ui.add(egui::DragValue::new(&mut ch_c).range(64..=1080)).changed();
                        });
                        if changed {
                            src.crop_x = Some(cx);
                            src.crop_y = Some(cy);
                            src.crop_w = Some(cw_c);
                            src.crop_h = Some(ch_c);
                        }
                    } else if src.source_type == "webcam" {
                        ui.separator();
                        let mut dev = src.device.clone().unwrap_or_else(|| "/dev/video2".into());
                        ui.horizontal(|ui| {
                            ui.label("V4L2 Device:");
                            if ui.text_edit_singleline(&mut dev).changed() {
                                src.device = Some(dev);
                                changed = true;
                            }
                        });
                    }
                    ui.separator();
                    let hk_cur = self.shortcuts.lock().unwrap().sources.get(&src.id).cloned();
                    self.draw_hotkey_row(
                        ui,
                        "Show/Hide Keybind:",
                        HotkeyTarget::Source(src.id.clone()),
                        hk_cur.as_ref(),
                    );
                });

                if changed {
                    let updated = src.clone();
                    let uid = updated.id.clone();
                    self.update_source_in_active(&uid, |s| *s = updated);
                }
            });

        self.show_props_win = open;
        if self.show_props_win && !self.show_settings_win {
            self.poll_shortcut_capture(ctx);
        }
        if need_asset_refresh {
            self.refresh_assets_list(ctx);
        }
    }

    pub(crate) fn render_settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings_win {
            if !self.show_props_win {
                self.listening_shortcut = None;
                self.hotkey_capture_paused.store(false, Ordering::Relaxed);
            }
            return;
        }

        self.poll_shortcut_capture(ctx);

        let mut open = self.show_settings_win;
        let mut toast_msg: Option<String> = None;

        egui::Window::new(format!("{} Studio Settings", ic::GEAR))
            .open(&mut open)
            .resizable(true)
            .default_width(580.0)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::Stream, format!("{} Stream", ic::BROADCAST));
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::Output, format!("{} Output", ic::HARD_DRIVES));
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::AudioVideo, format!("{} Audio/Video", ic::SLIDERS));
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::Shortcuts, format!("{} Shortcuts", ic::KEYBOARD));
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::Hardware, format!("{} Hardware", ic::CPU));
                });
                ui.separator();

                match self.settings_tab {
                    SettingsTab::Shortcuts => {
                        ui.label(RichText::new("Global Windows Shortcuts (work inside games). Set keybinds for controls, switching any scene, or hiding/unhiding any source. Click 'Clear' to disable.").small().color(Color32::GRAY));
                        ui.add_space(4.0);
                        let snap = self.shortcuts.lock().unwrap().clone();
                        let l_scenes = self.get_scenes_list("landscape");
                        let p_scenes = self.get_scenes_list("portrait");

                        egui::ScrollArea::vertical().id_salt("shortcuts_scroll").max_height(410.0).show(ui, |ui| {
                            ui.strong("Studio Controls");
                            for act in ShortcutAction::ALL {
                                let combo = snap.actions.get(&act).and_then(|o| o.as_ref());
                                self.draw_hotkey_row(ui, act.label(), HotkeyTarget::Action(act), combo);
                            }

                            ui.add_space(6.0);
                            ui.separator();
                            ui.strong("Switch Scene Hotkeys");
                            for (tag, list) in [("16:9", &l_scenes), ("9:16", &p_scenes)] {
                                for sc in list {
                                    let combo = snap.scenes.get(&sc.id);
                                    self.draw_hotkey_row(
                                        ui,
                                        &format!("[{}] {}", tag, sc.name),
                                        HotkeyTarget::Scene(sc.id.clone()),
                                        combo,
                                    );
                                }
                            }

                            ui.add_space(6.0);
                            ui.separator();
                            ui.strong("Hide / Unhide Source Hotkeys");
                            for (tag, list) in [("16:9", &l_scenes), ("9:16", &p_scenes)] {
                                for sc in list {
                                    for src in &sc.sources {
                                        let vis = if src.enabled { "Shown" } else { "Hidden" };
                                        let combo = snap.sources.get(&src.id);
                                        self.draw_hotkey_row(
                                            ui,
                                            &format!("[{} {}] {} ({})", tag, sc.name, src.name, vis),
                                            HotkeyTarget::Source(src.id.clone()),
                                            combo,
                                        );
                                    }
                                }
                            }

                            ui.add_space(8.0);
                            if ui.button("Reset Control Shortcuts (Keep Scene/Source Keys)").clicked() {
                                self.shortcuts.lock().unwrap().actions = default_shortcuts();
                                self.save_prefs();
                                toast_msg = Some("Control shortcuts reset".into());
                            }
                        });
                    }
                    _ => {
                        if let Some(cfg) = self.config_json.clone() {
                            match self.settings_tab {
                                SettingsTab::Stream => {
                                    for (target, label, buf_is_land) in [
                                        ("landscape", "16:9 Landscape RTMP", true),
                                        ("portrait", "9:16 Vertical RTMP", false),
                                    ] {
                                        ui.strong(label);
                                        let mut url = cfg["streaming"][target]["rtmp_url"].as_str().unwrap_or("").to_string();
                                        let masked = cfg["streaming"][target]["stream_key_masked"].as_str().unwrap_or("");
                                        let mut br = cfg["streaming"][target]["video_bitrate_kbps"].as_i64().unwrap_or(6000) as i32;
                                        let mut sfps = cfg["streaming"][target]["fps"].as_i64().unwrap_or(30) as i32;
                                        let sabr = cfg["streaming"][target]["audio_bitrate_kbps"].as_i64().unwrap_or(160) as i32;

                                        ui.horizontal_wrapped(|ui| {
                                            ui.label("Preset:");
                                            for (pname, purl) in [
                                                ("YouTube", "rtmp://a.rtmp.youtube.com/live2"),
                                                ("YouTube RTMPS", "rtmps://a.rtmps.youtube.com/live2"),
                                                ("Twitch", "rtmp://live.twitch.tv/app"),
                                                ("Kick", "rtmps://fa723fc1b171.global-contribute.live-video.net/app"),
                                            ] {
                                                if ui.small_button(pname).clicked() {
                                                    self.push_config_patch(json!({ "streaming": { target: { "rtmp_url": purl } } }));
                                                }
                                            }
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label("URL:");
                                            if ui.text_edit_singleline(&mut url).lost_focus() {
                                                self.push_config_patch(json!({ "streaming": { target: { "rtmp_url": url } } }));
                                            }
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label(format!("Key ({}):", if masked.is_empty() { "none" } else { masked }));
                                            let buf = if buf_is_land { &mut self.land_key_buf } else { &mut self.port_key_buf };
                                            ui.add(egui::TextEdit::singleline(buf).password(true));
                                            if ui.button("Save Key").clicked() && !buf.trim().is_empty() {
                                                let k = buf.trim().to_string();
                                                buf.clear();
                                                self.push_config_patch(json!({ "streaming": { target: { "stream_key": k } } }));
                                                toast_msg = Some("Stream key encrypted & saved".into());
                                            }
                                        });
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label("Bitrate:");
                                            if ui.add(egui::DragValue::new(&mut br).range(500..=25000).suffix(" kbps")).lost_focus() {
                                                self.push_config_patch(json!({ "streaming": { target: { "video_bitrate_kbps": br } } }));
                                            }
                                            ui.label("FPS:");
                                            if ui.add(egui::DragValue::new(&mut sfps).range(10..=120).suffix(" fps")).changed() {
                                                self.push_config_patch(json!({ "streaming": { target: { "fps": sfps } } }));
                                            }
                                            for f in [30, 60] {
                                                if ui.selectable_label(sfps == f, format!("{}", f)).clicked() {
                                                    self.push_config_patch(json!({ "streaming": { target: { "fps": f } } }));
                                                }
                                            }
                                            ui.label("Audio:");
                                            for ab in [128, 160, 192] {
                                                if ui.selectable_label(sabr == ab, format!("{}k", ab)).clicked() {
                                                    self.push_config_patch(json!({ "streaming": { target: { "audio_bitrate_kbps": ab } } }));
                                                }
                                            }
                                        });
                                        ui.separator();
                                    }
                                }
                                SettingsTab::Output => {
                                    let mode = cfg["recording"]["mode"].as_str().unwrap_or("x264");
                                    let xpreset = cfg["recording"]["x264_preset"].as_str().unwrap_or("superfast");
                                    let mut xcrf = cfg["recording"]["x264_crf"].as_i64().unwrap_or(21) as i32;
                                    let mut xfps = cfg["recording"]["x264_fps"].as_i64().unwrap_or(0) as i32;
                                    let rc = cfg["recording"]["vaapi_rc_mode"].as_str().unwrap_or("VBR");
                                    let mut vbr = cfg["recording"]["vaapi_bitrate_kbps"].as_i64().unwrap_or(8000) as i32;
                                    let mut qp = cfg["recording"]["vaapi_qp"].as_i64().unwrap_or(22) as i32;
                                    let abr = cfg["recording"]["audio_bitrate_kbps"].as_i64().unwrap_or(160) as i32;

                                    ui.strong("Quick Presets:");
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.selectable_label(mode == "x264" && xpreset == "superfast" && xfps == 0, "x264 1080p60 Sharp (Recommended)").clicked() {
                                            self.push_config_patch(json!({ "recording": { "mode": "x264", "x264_preset": "superfast", "x264_crf": 21, "x264_fps": 0, "audio_bitrate_kbps": 160 } }));
                                            toast_msg = Some("Recording set to x264 1080p60 Sharp (~35-70 MB/min, zero scroll blur)".into());
                                        }
                                        if ui.selectable_label(mode == "x264" && xpreset == "veryfast" && xcrf >= 22, "x264 Compact (~25-45 MB/min)").clicked() {
                                            self.push_config_patch(json!({ "recording": { "mode": "x264", "x264_preset": "veryfast", "x264_crf": 23, "x264_fps": 0, "audio_bitrate_kbps": 160 } }));
                                            toast_msg = Some("Recording set to x264 Compact (CRF 23)".into());
                                        }
                                        if ui.selectable_label(mode == "vaapi", "VAAPI Hardware (Low CPU)").clicked() {
                                            self.push_config_patch(json!({ "recording": { "mode": "vaapi", "vaapi_rc_mode": "VBR", "vaapi_bitrate_kbps": 8000 } }));
                                            toast_msg = Some("Recording set to VAAPI Hardware (8000 kbps)".into());
                                        }
                                        if ui.selectable_label(mode == "passthrough", "Raw MJPEG (~1 GB/min, compress later)").clicked() {
                                            self.push_config_patch(json!({ "recording": { "mode": "passthrough" } }));
                                            toast_msg = Some("Recording set to Raw MJPEG Passthrough".into());
                                        }
                                    });
                                    ui.separator();

                                    ui.strong("Recording Encoder Mode:");
                                    if ui.selectable_label(mode == "x264", "x264 Real-Time Sharp (B-frames + CRF — crisp rapid scrolling, small files)").clicked() {
                                        self.push_config_patch(json!({ "recording": { "mode": "x264" } }));
                                    }
                                    if ui.selectable_label(mode == "vaapi", "VAAPI H.264 Hardware (HD 4600 GPU — lowest CPU, softer on fast scroll)").clicked() {
                                        self.push_config_patch(json!({ "recording": { "mode": "vaapi" } }));
                                    }
                                    if ui.selectable_label(mode == "passthrough", "MJPEG Passthrough (Raw 140+ Mbps frames — compress afterward)").clicked() {
                                        self.push_config_patch(json!({ "recording": { "mode": "passthrough" } }));
                                    }
                                    ui.separator();

                                    let cont = cfg["recording"]["container"].as_str().unwrap_or("mkv");
                                    ui.horizontal(|ui| {
                                        ui.label("Container:");
                                        if ui.selectable_label(cont == "mkv", "MKV (Crash-safe, all modes)").clicked() {
                                            self.push_config_patch(json!({ "recording": { "container": "mkv" } }));
                                        }
                                        if ui.selectable_label(cont == "mp4", "MP4 (x264 + VAAPI)").clicked() {
                                            self.push_config_patch(json!({ "recording": { "container": "mp4" } }));
                                        }
                                    });

                                    if mode == "x264" {
                                        ui.horizontal(|ui| {
                                            ui.label("x264 Preset:");
                                            for p in ["ultrafast", "superfast", "veryfast", "faster"] {
                                                if ui.selectable_label(xpreset == p, p).clicked() {
                                                    self.push_config_patch(json!({ "recording": { "x264_preset": p } }));
                                                }
                                            }
                                        });
                                        if ui.add(egui::Slider::new(&mut xcrf, 15..=28).text("x264 CRF (18-21 sharp, 23+ smaller)")).changed() {
                                            self.push_config_patch(json!({ "recording": { "x264_crf": xcrf } }));
                                        }
                                        let xfps_sfx = if xfps == 0 { " (Auto)" } else { " fps" };
                                        ui.horizontal(|ui| {
                                            ui.label("x264 Recording FPS:");
                                            if ui.add(egui::DragValue::new(&mut xfps).range(0..=120).suffix(xfps_sfx)).changed() {
                                                self.push_config_patch(json!({ "recording": { "x264_fps": xfps } }));
                                            }
                                            for f in [0, 30, 60] {
                                                if ui.selectable_label(xfps == f, if f == 0 { "Auto".into() } else { format!("{}", f) }).clicked() {
                                                    self.push_config_patch(json!({ "recording": { "x264_fps": f } }));
                                                }
                                            }
                                        });
                                    } else if mode == "vaapi" {
                                        ui.horizontal(|ui| {
                                            ui.label("VAAPI Rate Control:");
                                            if ui.selectable_label(rc == "VBR", "VBR (Recommended)").clicked() {
                                                self.push_config_patch(json!({ "recording": { "vaapi_rc_mode": "VBR" } }));
                                            }
                                            if ui.selectable_label(rc == "CBR", "CBR (Fixed Bitrate)").clicked() {
                                                self.push_config_patch(json!({ "recording": { "vaapi_rc_mode": "CBR" } }));
                                            }
                                            if ui.selectable_label(rc == "CQP", "CQP (Large Files)").clicked() {
                                                self.push_config_patch(json!({ "recording": { "vaapi_rc_mode": "CQP" } }));
                                            }
                                        });
                                        if rc == "CQP" {
                                            if ui.add(egui::Slider::new(&mut qp, 16..=34).text("VAAPI QP (higher = smaller files)")).changed() {
                                                self.push_config_patch(json!({ "recording": { "vaapi_qp": qp } }));
                                            }
                                        } else {
                                            let est_mb_min = ((vbr + abr) as f32 * 60.0) / 8192.0;
                                            if ui.add(egui::Slider::new(&mut vbr, 1000..=25000).text("VAAPI Target Bitrate (kbps)")).changed() {
                                                self.push_config_patch(json!({ "recording": { "vaapi_bitrate_kbps": vbr } }));
                                            }
                                            ui.label(RichText::new(format!("Estimated file size: ~{:.1} MB/min ({} kbps video + {} kbps audio)", est_mb_min, vbr, abr)).small().color(Color32::from_rgb(120, 210, 160)));
                                        }
                                        let mut vfps = cfg["recording"]["vaapi_fps"].as_i64().unwrap_or(0) as i32;
                                        let vfps_sfx = if vfps == 0 { " (Auto)" } else { " fps" };
                                        ui.horizontal(|ui| {
                                            ui.label("VAAPI Recording FPS (0 = Auto/Capture):");
                                            if ui.add(egui::DragValue::new(&mut vfps).range(0..=120).suffix(vfps_sfx)).changed() {
                                                self.push_config_patch(json!({ "recording": { "vaapi_fps": vfps } }));
                                            }
                                            for f in [0, 30, 60] {
                                                if ui.selectable_label(vfps == f, if f == 0 { "Auto".into() } else { format!("{}", f) }).clicked() {
                                                    self.push_config_patch(json!({ "recording": { "vaapi_fps": f } }));
                                                }
                                            }
                                        });
                                    }

                                    ui.horizontal(|ui| {
                                        ui.label("Recording Audio Bitrate:");
                                        for k in [128, 160, 192, 256, 320] {
                                            if ui.selectable_label(abr == k, format!("{}k", k)).clicked() {
                                                self.push_config_patch(json!({ "recording": { "audio_bitrate_kbps": k } }));
                                            }
                                        }
                                    });

                                    let mut pref = cfg["recording"]["filename_prefix"].as_str().unwrap_or("capture").to_string();
                                    ui.horizontal(|ui| {
                                        ui.label("Filename Prefix:");
                                        if ui.text_edit_singleline(&mut pref).lost_focus() {
                                            self.push_config_patch(json!({ "recording": { "filename_prefix": pref } }));
                                        }
                                    });

                                    let mut warn_gb = cfg["recording"]["storage_warn_gb"].as_f64().unwrap_or(5.0) as f32;
                                    ui.horizontal(|ui| {
                                        ui.label("Low Disk Warning Threshold:");
                                        let wd = ui.add(egui::DragValue::new(&mut warn_gb).range(1.0..=30.0).speed(0.5).suffix(" GB free"));
                                        if wd.drag_stopped() || wd.lost_focus() {
                                            self.push_config_patch(json!({ "recording": { "storage_warn_gb": warn_gb } }));
                                        }
                                    });
                                }
                                SettingsTab::AudioVideo => {
                                    let mut cw = cfg["capture"]["width"].as_i64().unwrap_or(1920) as i32;
                                    let mut ch = cfg["capture"]["height"].as_i64().unwrap_or(1080) as i32;
                                    let mut cfps = cfg["capture"]["fps"].as_i64().unwrap_or(60) as i32;
                                    let mut trigger_cap_restart = false;
                                    ui.strong("Capture Card Resolution & Custom FPS:");
                                    ui.horizontal_wrapped(|ui| {
                                        for (lbl, w, h, f) in [
                                            ("1080p60", 1920, 1080, 60),
                                            ("1080p50", 1920, 1080, 50),
                                            ("1080p30", 1920, 1080, 30),
                                            ("720p60", 1280, 720, 60),
                                        ] {
                                            if ui.selectable_label(cw == w && ch == h && cfps == f, lbl).clicked() {
                                                self.push_config_patch(json!({ "capture": { "width": w, "height": h, "fps": f } }));
                                                trigger_cap_restart = true;
                                            }
                                        }
                                        ui.label("W:");
                                        let r_w = ui.add(egui::DragValue::new(&mut cw).range(320..=3840));
                                        if r_w.drag_stopped() || r_w.lost_focus() {
                                            self.push_config_patch(json!({ "capture": { "width": cw } }));
                                        }
                                        ui.label("H:");
                                        let r_h = ui.add(egui::DragValue::new(&mut ch).range(240..=2160));
                                        if r_h.drag_stopped() || r_h.lost_focus() {
                                            self.push_config_patch(json!({ "capture": { "height": ch } }));
                                        }
                                        ui.label("FPS:");
                                        let r_f = ui.add(egui::DragValue::new(&mut cfps).range(1..=120).suffix(" fps"));
                                        if r_f.drag_stopped() || r_f.lost_focus() {
                                            self.push_config_patch(json!({ "capture": { "fps": cfps } }));
                                        }
                                        if ui.button(format!("{} Apply & Restart Capture", ic::ARROWS_CLOCKWISE)).clicked() {
                                            trigger_cap_restart = true;
                                        }
                                    });
                                    ui.label(RichText::new("Note: USB capture cards use discrete hardware rates (typically 60, 50, 30, 20, or 10 fps); other values round to the nearest supported rate.").small().color(Color32::GRAY));
                                    if trigger_cap_restart {
                                        let base = self.net.base_url();
                                        let tx = self.net_tx.clone();
                                        let ctx_c = ctx.clone();
                                        std::thread::spawn(move || {
                                            std::thread::sleep(Duration::from_millis(80));
                                            let _ = crate::client::api_post_empty(&format!("{}/api/capture/stop", base));
                                            let res = crate::client::api_post_empty(&format!("{}/api/capture/start", base));
                                            let _ = tx.send(NetUiEvent::Toast(match res {
                                                Ok(_) => "Capture restarted with new format".into(),
                                                Err(e) => format!("Capture restart failed: {}", e),
                                            }));
                                            ctx_c.request_repaint();
                                        });
                                    }
                                    ui.separator();

                                    let mut offset = cfg["audio"]["sync_offset_ms"].as_i64().unwrap_or(0) as i32;
                                    ui.horizontal(|ui| {
                                        ui.label("HDMI Audio Sync Offset (ms):");
                                        if ui.add(egui::DragValue::new(&mut offset).range(0..=2000)).lost_focus() {
                                            self.push_config_patch(json!({ "audio": { "sync_offset_ms": offset } }));
                                        }
                                    });
                                    if let Some(devs) = self.devices.clone() {
                                        let cur_aud = cfg["capture"]["audio_device"].as_str().unwrap_or("hw:1,0");
                                        ui.label("Ubuntu Capture Audio Device:");
                                        for a in &devs.audio {
                                            if ui.selectable_label(a.id == cur_aud, &a.label).clicked() {
                                                self.push_config_patch(json!({ "capture": { "audio_device": a.id } }));
                                            }
                                        }
                                    }
                                }
                                SettingsTab::Hardware => {
                                    let log_p = crate::diag::get_log_path_display();
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(format!("Log file: {}", log_p)).small());
                                        if ui.button(format!("{} Open Log", ic::FILE_TEXT)).clicked() {
                                            #[cfg(windows)]
                                            {
                                                let _ = std::process::Command::new("notepad").arg(&log_p).spawn();
                                            }
                                        }
                                    });
                                    ui.separator();
                                    if let Some(devs) = &self.devices {
                                        let txt = serde_json::to_string_pretty(devs).unwrap_or_default();
                                        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                                            ui.monospace(txt);
                                        });
                                    }
                                }
                                SettingsTab::Shortcuts => {}
                            }
                        }
                    }
                }
            });

        self.show_settings_win = open;
        if let Some(m) = toast_msg {
            self.toast(m);
        }
    }

    pub(crate) fn render_audio_router_window(&mut self, ctx: &egui::Context) {
        if !self.show_audio_router_win {
            return;
        }
        let mut open = self.show_audio_router_win;
        let in_devs = self.audio.input_devices.lock().unwrap().clone();
        let out_devs = self.audio.output_devices.lock().unwrap().clone();
        let mut cfg = self.audio.cfg.lock().unwrap().clone();
        let mut cfg_changed = false;

        let mic_active = self.audio.mic_active.load(Ordering::Relaxed);
        let mic_ws = self.audio.mic_ws_connected.load(Ordering::Relaxed);
        let mic_db = *self.audio.mic_rms_db.lock().unwrap();
        let mic_err = self.audio.mic_error.lock().unwrap().clone();

        let split_active = self.audio.splitter_active.load(Ordering::Relaxed);
        let desktop_ws = self.audio.desktop_ws_connected.load(Ordering::Relaxed);
        let desktop_db = *self.audio.desktop_rms_db.lock().unwrap();
        let split_err = self.audio.splitter_error.lock().unwrap().clone();

        let srv_mic_on = self
            .config_json
            .as_ref()
            .and_then(|c| c["audio"]["mic_enabled"].as_bool())
            .unwrap_or(true);
        let srv_desk_on = self
            .config_json
            .as_ref()
            .and_then(|c| c["audio"]["desktop_bridge_enabled"].as_bool())
            .unwrap_or(true);

        let mut server_patch: Option<Value> = None;

        egui::Window::new(format!("{} Windows Audio Router (Mic + Y-Splitter)", ic::MICROPHONE))
            .open(&mut open)
            .resizable(true)
            .default_width(540.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(format!("{} Refresh Windows Audio Devices", ic::ARROWS_CLOCKWISE)).clicked() {
                        self.audio.request_refresh_devices();
                        self.toast("Refreshing Windows audio devices...");
                    }
                    ui.label(RichText::new("Zero-lag WASAPI routing").small().color(Color32::GRAY));
                });
                ui.separator();

                // Section 1: Windows Microphone -> Ubuntu Recording/Stream
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.strong(format!("{} Windows Microphone -> Ubuntu Studio", ic::MICROPHONE));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let badge = if mic_active && mic_ws {
                                RichText::new("● STREAMING TO UBUNTU").color(Color32::from_rgb(52, 211, 153))
                            } else if cfg.mic_enabled {
                                RichText::new("● CONNECTING...").color(Color32::from_rgb(251, 191, 36))
                            } else {
                                RichText::new("● OFF").color(Color32::GRAY)
                            };
                            ui.label(badge);
                        });
                    });

                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut cfg.mic_enabled, "Enable Mic Forwarding").changed() {
                            cfg_changed = true;
                            if cfg.mic_enabled && !srv_mic_on {
                                server_patch = Some(json!({ "audio": { "mic_enabled": true } }));
                            }
                        }
                        if ui.checkbox(&mut cfg.mic_muted, "Mute Mic").changed() {
                            cfg_changed = true;
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.label("Mic Device:");
                        let cur_lbl = if cfg.mic_device.is_empty() { "Default Windows Microphone" } else { &cfg.mic_device };
                        egui::ComboBox::from_id_salt("win_mic_combo")
                            .selected_text(cur_lbl)
                            .width(340.0)
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(cfg.mic_device.is_empty(), "Default Windows Microphone").clicked() {
                                    cfg.mic_device.clear();
                                    cfg_changed = true;
                                }
                                for d in &in_devs {
                                    if ui.selectable_label(cfg.mic_device == *d, d).clicked() {
                                        cfg.mic_device = d.clone();
                                        cfg_changed = true;
                                    }
                                }
                            });
                    });

                    ui.horizontal(|ui| {
                        ui.label("Mic Gain:");
                        if ui.add(egui::Slider::new(&mut cfg.mic_gain, 0.0..=2.0).suffix("x")).changed() {
                            cfg_changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Noise Gate:");
                        let gate_txt = if cfg.mic_noise_gate_db <= -85.0 { "Off".into() } else { format!("{:.0} dB", cfg.mic_noise_gate_db) };
                        if ui.add(egui::Slider::new(&mut cfg.mic_noise_gate_db, -90.0..=-20.0).show_value(false)).changed() {
                            cfg_changed = true;
                        }
                        ui.label(gate_txt);
                    });
                    draw_level_bar(ui, "MIC", mic_db, cfg.mic_muted || !cfg.mic_enabled);
                    if !mic_err.is_empty() {
                        ui.colored_label(Color32::from_rgb(248, 113, 113), mic_err);
                    }
                });

                ui.add_space(6.0);

                // Section 2: Desktop Audio Y-Splitter
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.strong(format!("{} Desktop Audio Y-Splitter (Keep Headphones + Feed Capture)", ic::SPEAKER_HIGH));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let badge = if split_active {
                                RichText::new("● SPLITTER ACTIVE").color(Color32::from_rgb(52, 211, 153))
                            } else {
                                RichText::new("● OFF").color(Color32::GRAY)
                            };
                            ui.label(badge);
                        });
                    });
                    ui.label(RichText::new("Keep your headphones/speakers as default Windows output while cloning desktop audio via WASAPI Loopback to your HDMI capture audio device and/or directly over LAN to Ubuntu!").small().color(Color32::from_rgb(148, 163, 184)));

                    if ui.checkbox(&mut cfg.splitter_enabled, "Enable Desktop Audio Y-Splitter").changed() {
                        cfg_changed = true;
                    }

                    ui.horizontal(|ui| {
                        ui.label("Listen Device (Source):");
                        let l_lbl = if cfg.loopback_device.is_empty() { "Default Windows Playback" } else { &cfg.loopback_device };
                        egui::ComboBox::from_id_salt("loopback_src_combo")
                            .selected_text(l_lbl)
                            .width(310.0)
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(cfg.loopback_device.is_empty(), "Default Windows Playback").clicked() {
                                    cfg.loopback_device.clear();
                                    cfg_changed = true;
                                }
                                for d in &out_devs {
                                    if ui.selectable_label(cfg.loopback_device == *d, d).clicked() {
                                        cfg.loopback_device = d.clone();
                                        cfg_changed = true;
                                    }
                                }
                            });
                    });

                    ui.horizontal(|ui| {
                        ui.label("Route Copy -> Windows Device (HDMI Capture):");
                        let h_lbl = if cfg.hdmi_target_device.is_empty() { "None (LAN Bridge Only)" } else { &cfg.hdmi_target_device };
                        egui::ComboBox::from_id_salt("hdmi_tgt_combo")
                            .selected_text(h_lbl)
                            .width(230.0)
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(cfg.hdmi_target_device.is_empty(), "None (LAN Bridge Only)").clicked() {
                                    cfg.hdmi_target_device.clear();
                                    cfg_changed = true;
                                }
                                for d in &out_devs {
                                    if ui.selectable_label(cfg.hdmi_target_device == *d, d).clicked() {
                                        cfg.hdmi_target_device = d.clone();
                                        cfg_changed = true;
                                    }
                                }
                            });
                    });

                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut cfg.send_desktop_to_ubuntu, "Also Send Direct LAN Copy to Ubuntu").changed() {
                            cfg_changed = true;
                            if cfg.send_desktop_to_ubuntu && !srv_desk_on {
                                server_patch = Some(json!({ "audio": { "desktop_bridge_enabled": true } }));
                            }
                        }
                        if desktop_ws {
                            ui.colored_label(Color32::from_rgb(52, 211, 153), "● LAN Link OK");
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.label("Copy Gain:");
                        if ui.add(egui::Slider::new(&mut cfg.splitter_gain, 0.0..=2.0).suffix("x")).changed() {
                            cfg_changed = true;
                        }
                    });
                    draw_level_bar(ui, "DESK", desktop_db, !cfg.splitter_enabled);
                    if !split_err.is_empty() {
                        ui.colored_label(Color32::from_rgb(248, 113, 113), split_err);
                    }
                });
            });

        self.show_audio_router_win = open;
        if cfg_changed {
            self.audio.update_cfg(|c| *c = cfg);
            self.save_prefs();
        }
        if let Some(p) = server_patch {
            self.push_config_patch(p);
        }
    }

    pub(crate) fn render_recordings_window(&mut self, ctx: &egui::Context) {
        if !self.show_recordings_win {
            return;
        }
        let mut open = self.show_recordings_win;
        let dl = self.dl_state.lock().unwrap().clone();
        let st = self.net.status.lock().unwrap().clone();
        let stg = &st.system.storage;
        let comp = &st.compression;
        let mut trigger_dl: Option<(String, u64, bool)> = None;
        let mut trigger_play: Option<String> = None;
        let mut trigger_probe: Option<String> = None;
        let mut trigger_delete: Option<String> = None;
        let mut trigger_compress: Option<String> = None;
        let mut trigger_cancel_comp = false;
        let mut refresh_clicked = false;

        egui::Window::new(format!("{} Recordings Library & Offline Compressor", ic::FILM_STRIP))
            .open(&mut open)
            .resizable(true)
            .default_width(760.0)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(format!("{} Refresh", ic::ARROWS_CLOCKWISE)).clicked() {
                        refresh_clicked = true;
                    }
                    if stg.total_gb > 0.0 {
                        let (scol, icon) = match stg.warning_level.as_str() {
                            "critical" => (Color32::from_rgb(248, 113, 113), ic::WARNING),
                            "low" => (Color32::from_rgb(251, 191, 36), ic::WARNING),
                            _ => (Color32::from_rgb(120, 210, 160), ic::HARD_DRIVES),
                        };
                        ui.colored_label(
                            scol,
                            format!(
                                "{} Disk Free: {:.1} / {:.1} GB  |  Recordings: {:.2} GB (warn < {:.0} GB)",
                                icon, stg.free_gb, stg.total_gb, stg.recordings_gb, stg.warn_gb
                            ),
                        );
                    }
                });
                if stg.warning_level == "low" || stg.warning_level == "critical" {
                    ui.colored_label(
                        Color32::from_rgb(251, 191, 36),
                        "Storage running low — stop recording when ready, compress raw MJPEG clips with x264 below, inspect them, then delete originals.",
                    );
                }

                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.strong("Post-Recording x264 Compressor:");
                    for (lbl, crf, preset) in [
                        ("Sharp (CRF 19)", 19, "veryfast"),
                        ("Balanced (CRF 22)", 22, "veryfast"),
                        ("Small (CRF 25)", 25, "faster"),
                        ("HQ Archive (CRF 20 med)", 20, "medium"),
                    ] {
                        let sel = self.comp_crf == crf && self.comp_preset == preset;
                        if ui.selectable_label(sel, lbl).clicked() {
                            self.comp_crf = crf;
                            self.comp_preset = preset.to_string();
                        }
                    }
                    ui.separator();
                    for ext in ["mkv", "mp4"] {
                        if ui.selectable_label(self.comp_container == ext, ext.to_uppercase()).clicked() {
                            self.comp_container = ext.to_string();
                        }
                    }
                });

                if comp.active {
                    let frac = (comp.progress_pct / 100.0).clamp(0.0, 1.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::ProgressBar::new(frac)
                                .desired_width((ui.available_width() - 90.0).max(180.0))
                                .text(format!(
                                    "Compressing {} -> {} ({:.1}% | {} | ETA {:.0}s | {:.1} MB)",
                                    comp.source_filename,
                                    comp.output_filename,
                                    comp.progress_pct,
                                    comp.speed,
                                    comp.eta_sec,
                                    comp.output_size_bytes as f64 / (1024.0 * 1024.0)
                                )),
                        );
                        if style_pill_button(
                            ui,
                            "Cancel",
                            Color32::from_rgb(127, 29, 29),
                            Color32::from_rgb(248, 113, 113),
                            None,
                        ).clicked() {
                            trigger_cancel_comp = true;
                        }
                    });
                } else if !comp.error.is_empty() {
                    ui.colored_label(Color32::from_rgb(248, 113, 113), format!("Compression status: {}", comp.error));
                }

                let recs = self.recordings.clone();
                if let Some(ref lc) = comp.last_completed {
                    if !comp.active {
                        let orig_exists = recs.iter().any(|r| r.filename == lc.source_filename && !r.recording_active);
                        let out_exists = recs.iter().any(|r| r.filename == lc.output_filename);
                        if out_exists {
                            ui.group(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.colored_label(
                                        Color32::from_rgb(74, 222, 128),
                                        format!(
                                            "{} Ready: {} ({:.1} MB vs {:.1} MB — {:.1}% smaller)",
                                            ic::CHECK_CIRCLE,
                                            lc.output_filename,
                                            lc.output_size_bytes as f64 / (1024.0 * 1024.0),
                                            lc.source_size_bytes as f64 / (1024.0 * 1024.0),
                                            lc.saved_percent
                                        ),
                                    );
                                    if ui.button(format!("{} Check Compressed", ic::PLAY)).clicked() {
                                        trigger_play = Some(lc.output_filename.clone());
                                    }
                                    if orig_exists {
                                        if ui.button(format!("{} Play Original", ic::PLAY)).clicked() {
                                            trigger_play = Some(lc.source_filename.clone());
                                        }
                                        if style_pill_button(
                                            ui,
                                            format!("{} Delete Original", ic::TRASH),
                                            Color32::from_rgb(127, 29, 29),
                                            Color32::from_rgb(248, 113, 113),
                                            None,
                                        ).clicked() {
                                            trigger_delete = Some(lc.source_filename.clone());
                                        }
                                    }
                                });
                            });
                        }
                    }
                }

                if dl.active {
                    let frac = if dl.total_bytes > 0 { dl.bytes_done as f32 / dl.total_bytes as f32 } else { 0.0 };
                    ui.add(egui::ProgressBar::new(frac).text(format!(
                        "Downloading {}: {:.1} / {:.1} MB",
                        dl.filename,
                        dl.bytes_done as f64 / (1024.0 * 1024.0),
                        dl.total_bytes as f64 / (1024.0 * 1024.0)
                    )));
                } else if let Some(err) = &dl.error {
                    ui.colored_label(Color32::from_rgb(248, 113, 113), format!("Download error: {}", err));
                }

                ui.separator();
                egui::ScrollArea::vertical().max_height(310.0).show(ui, |ui| {
                    for item in &recs {
                        ui.group(|ui| {
                            ui.horizontal(|ui| {
                                ui.colored_label(Color32::from_rgb(56, 189, 248), ic::FILM_STRIP);
                                ui.monospace(&item.filename);
                                if !item.codec.is_empty() {
                                    let (bcol, blbl) = if item.codec == "mjpeg" {
                                        (Color32::from_rgb(251, 191, 36), "RAW")
                                    } else {
                                        (Color32::from_rgb(74, 222, 128), "H264")
                                    };
                                    ui.colored_label(bcol, format!("[{}]", blbl));
                                }
                                let dur_s = item.duration_sec as u64;
                                let dur_txt = if dur_s > 0 { format!(" {:02}:{:02} |", dur_s / 60, dur_s % 60) } else { String::new() };
                                ui.label(RichText::new(format!("{} {:.1} MB", dur_txt, item.size_bytes as f64 / (1024.0 * 1024.0))).small().color(Color32::GRAY));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if !item.recording_active
                                        && style_pill_button(
                                            ui,
                                            RichText::new(ic::TRASH).color(Color32::from_rgb(252, 165, 165)),
                                            Color32::from_rgb(69, 26, 26),
                                            Color32::from_rgb(153, 27, 27),
                                            None,
                                        )
                                        .on_hover_text("Delete Recording")
                                        .clicked()
                                    {
                                        trigger_delete = Some(item.filename.clone());
                                    }
                                    if ui.button(format!("{} Probe", ic::INFO)).clicked() {
                                        trigger_probe = Some(item.filename.clone());
                                    }
                                    if ui.button(format!("{} Save PC", ic::DOWNLOAD_SIMPLE)).on_hover_text("Background download to Downloads\\FrameLink").clicked() {
                                        trigger_dl = Some((item.filename.clone(), item.size_bytes, false));
                                    }
                                    if !item.recording_active && !comp.active && item.codec != "h264" {
                                        if style_pill_button(
                                            ui,
                                            format!("{} Compress", ic::ARROWS_IN_SIMPLE),
                                            Color32::from_rgb(30, 58, 138),
                                            Color32::from_rgb(96, 165, 250),
                                            None,
                                        )
                                        .on_hover_text("Compress with offline x264 on Ubuntu (keeps original until you delete it)")
                                        .clicked()
                                        {
                                            trigger_compress = Some(item.filename.clone());
                                        }
                                    } else if !item.recording_active && !comp.active {
                                        if ui.button(format!("{} Re-Compress", ic::ARROWS_IN_SIMPLE)).clicked() {
                                            trigger_compress = Some(item.filename.clone());
                                        }
                                    }
                                    if style_pill_button(
                                        ui,
                                        format!("{} Play", ic::PLAY),
                                        Color32::from_rgb(22, 78, 99),
                                        Color32::from_rgb(14, 116, 144),
                                        None,
                                    ).clicked() {
                                        trigger_play = Some(item.filename.clone());
                                    }
                                });
                            });
                        });
                    }
                });

                if let Some(pt) = &self.probe_text {
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(130.0).show(ui, |ui| {
                        ui.monospace(pt);
                    });
                }
            });

        self.show_recordings_win = open;
        if refresh_clicked {
            self.reload_all(ctx);
        }
        let base = self.net.base_url();
        if trigger_cancel_comp {
            spawn_cancel_compression(base.clone(), self.net_tx.clone(), ctx.clone());
        }
        if let Some(fnm) = trigger_compress {
            spawn_compress_recording(
                base.clone(),
                fnm,
                self.comp_crf,
                self.comp_preset.clone(),
                self.comp_container.clone(),
                self.net_tx.clone(),
                ctx.clone(),
            );
        }
        if let Some(fnm) = trigger_delete {
            spawn_delete_recording(base.clone(), fnm, self.net_tx.clone(), ctx.clone());
        }
        if let Some(fnm) = trigger_probe {
            spawn_probe_recording(base.clone(), fnm, self.net_tx.clone(), ctx.clone());
        }
        if let Some((fnm, sz, open_ext)) = trigger_dl {
            let dl_dir = std::env::var("USERPROFILE")
                .map(|p| PathBuf::from(p).join("Downloads").join("FrameLink"))
                .unwrap_or_else(|_| PathBuf::from("."));
            spawn_background_download(base.clone(), fnm, dl_dir, sz, open_ext, self.dl_state.clone(), ctx.clone());
        }
        if let Some(fnm) = trigger_play {
            self.show_player_win = true;
            self.last_player_seq = 0;
            start_inapp_player(self.player.clone(), base, fnm, 0.0, 0.0, ctx.clone());
        }
    }

    pub(crate) fn render_player_window(&mut self, ctx: &egui::Context) {
        if !self.show_player_win {
            if self.player.active.load(Ordering::Relaxed) {
                self.player.stop();
            }
            return;
        }

        // Move latest decoded frame to player GPU texture without cloning inside lock
        let maybe_frame = self.player.current_frame.lock().unwrap().take();
        if let Some(fr) = maybe_frame {
            if fr.seq != self.last_player_seq {
                self.last_player_seq = fr.seq;
                match &mut self.player_tex {
                    Some(tex) => tex.set(fr.image, TextureOptions::LINEAR),
                    None => {
                        self.player_tex = Some(ctx.load_texture("rec_player", fr.image, TextureOptions::LINEAR));
                    }
                }
            }
        }

        let mut open = self.show_player_win;
        let fname = self.player.filename.lock().unwrap().clone();
        let dur = *self.player.duration_sec.lock().unwrap();
        let cur_sec = self.player.current_pos_ms.load(Ordering::Relaxed) as f32 / 1000.0;
        let paused = self.player.paused.load(Ordering::Relaxed);
        let loading = self.player.loading.load(Ordering::Relaxed);
        let err = self.player.error.lock().unwrap().clone();
        let mut seek_to: Option<f32> = None;

        egui::Window::new(format!("{} In-App Player — {}", ic::PLAY_CIRCLE, fname))
            .open(&mut open)
            .resizable(true)
            .default_size([760.0, 480.0])
            .show(ctx, |ui| {
                if !err.is_empty() {
                    ui.colored_label(Color32::from_rgb(248, 113, 113), err);
                }
                let avail_w = ui.available_width();
                let vid_h = (ui.available_height() - 62.0).max(160.0);
                let (vrect, _) = ui.allocate_exact_size(Vec2::new(avail_w, vid_h), Sense::hover());
                ui.painter().rect_filled(vrect, 4.0, Color32::from_rgb(6, 8, 12));
                if let Some(tex) = &self.player_tex {
                    let sz = tex.size_vec2();
                    let sc = (vrect.width() / sz.x.max(1.0)).min(vrect.height() / sz.y.max(1.0));
                    let dsz = sz * sc;
                    let drect = egui::Rect::from_center_size(vrect.center(), dsz);
                    ui.painter().image(
                        tex.id(),
                        drect,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else if loading {
                    ui.painter().text(
                        vrect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Buffering A/V Stream...",
                        egui::FontId::proportional(15.0),
                        Color32::LIGHT_GRAY,
                    );
                }

                ui.add_space(4.0);
                // Timeline seek bar
                let max_d = dur.max(cur_sec).max(1.0);
                let mut pos_val = cur_sec.min(max_d);
                let slider_r = ui.add(egui::Slider::new(&mut pos_val, 0.0..=max_d).show_value(false));
                if slider_r.drag_stopped() {
                    seek_to = Some(pos_val);
                }

                ui.horizontal(|ui| {
                    let p_lbl = if paused { format!("{} Play", ic::PLAY) } else { format!("{} Pause", ic::PAUSE) };
                    if style_pill_button(ui, p_lbl, Color32::from_rgb(30, 64, 175), Color32::from_rgb(59, 130, 246), None).clicked() {
                        self.player.paused.store(!paused, Ordering::Relaxed);
                    }
                    if ui.button("-5s").clicked() {
                        seek_to = Some((cur_sec - 5.0).max(0.0));
                    }
                    if ui.button("+5s").clicked() {
                        seek_to = Some((cur_sec + 5.0).min(max_d));
                    }
                    let cs = cur_sec as u64;
                    let ds = dur as u64;
                    ui.monospace(format!("{:02}:{:02} / {:02}:{:02}", cs / 60, cs % 60, ds / 60, ds % 60));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut vol = self.player.volume_pct.load(Ordering::Relaxed) as f32;
                        if ui.add(egui::Slider::new(&mut vol, 0.0..=150.0).suffix("%").show_value(true)).changed() {
                            self.player.volume_pct.store(vol as u32, Ordering::Relaxed);
                        }
                        ui.label(ic::SPEAKER_HIGH);
                    });
                });
            });

        self.show_player_win = open;
        if !open {
            self.player.stop();
        } else if let Some(t) = seek_to {
            let base = self.net.base_url();
            self.last_player_seq = 0;
            start_inapp_player(self.player.clone(), base, fname, t, dur, ctx.clone());
        }
    }

    pub(crate) fn check_background_downloads(&mut self) {
        let done_path = {
            let mut g = self.dl_state.lock().unwrap();
            if !g.active {
                g.saved_path.take()
            } else {
                None
            }
        };
        if let Some(p) = done_path {
            self.toast(format!("Downloaded: {}", p.display()));
            self.last_download_toast = Some(Instant::now());
        }
        // Keep preview overlays fresh from cached assets
        let _ = Duration::from_secs(0);
    }

    pub(crate) fn render_stream_tools_window(&mut self, ctx: &egui::Context) {
        if !self.show_stream_tools_win {
            return;
        }
        let mut open = self.show_stream_tools_win;
        let status = self.net.status.lock().unwrap().clone();
        let tools = &status.stream_tools;
        let chat = &status.chat;
        let base = self.net.base_url();

        let mut prefs_dirty = false;
        let mut toast_msg: Option<String> = None;

        egui::Window::new(format!("{} Streamer Tools & Live Game Chat", ic::CHAT_CIRCLE_TEXT))
            .open(&mut open)
            .resizable(true)
            .default_width(700.0)
            .default_height(610.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    // ── 1. LIVE STREAM CHAT + ON-GAME SCREEN HUD ──
                    ui.group(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!("{} Live Stream Chat & On-Game Screen Overlay", ic::CHAT_CIRCLE_TEXT));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if chat.connected {
                                    let vc = if chat.viewer_count > 0 {
                                        format!(" | {} watching", chat.viewer_count)
                                    } else {
                                        String::new()
                                    };
                                    ui.colored_label(
                                        Color32::from_rgb(74, 222, 128),
                                        format!("● CONNECTED ({}{})", chat.platform.to_uppercase(), vc),
                                    );
                                } else if chat.connecting {
                                    ui.colored_label(Color32::from_rgb(251, 191, 36), "● Connecting...");
                                } else {
                                    ui.colored_label(Color32::GRAY, "● Offline");
                                }
                            });
                        });
                        ui.label(
                            RichText::new("Zero API key needed! Paste your YouTube Live URL, Video ID, @channel/live, or Twitch channel name. Use Borderless Windowed in games to see chat directly on top of your game.")
                                .small()
                                .color(Color32::GRAY),
                        );

                        ui.horizontal_wrapped(|ui| {
                            if ui.selectable_label(self.chat_platform_input == "youtube", "YouTube Live").clicked() {
                                self.chat_platform_input = "youtube".into();
                                prefs_dirty = true;
                            }
                            if ui.selectable_label(self.chat_platform_input == "twitch", "Twitch").clicked() {
                                self.chat_platform_input = "twitch".into();
                                prefs_dirty = true;
                            }
                            let hint = if self.chat_platform_input == "twitch" {
                                "Channel name (e.g. ninja)"
                            } else {
                                "YouTube Live URL, Video ID, or @channel/live"
                            };
                            let te = ui.add(
                                egui::TextEdit::singleline(&mut self.chat_target_input)
                                    .desired_width(300.0)
                                    .hint_text(hint),
                            );
                            if te.lost_focus() {
                                prefs_dirty = true;
                            }
                            if style_pill_button(
                                ui,
                                format!("{} Connect Chat", ic::PLUGS_CONNECTED),
                                Color32::from_rgb(22, 78, 99),
                                Color32::from_rgb(56, 189, 248),
                                None,
                            )
                            .clicked()
                            {
                                prefs_dirty = true;
                                spawn_chat_connect(
                                    base.clone(),
                                    self.chat_platform_input.clone(),
                                    self.chat_target_input.clone(),
                                    self.net_tx.clone(),
                                    ctx.clone(),
                                );
                            }
                            if chat.connected || chat.connecting {
                                if ui.button("Disconnect").clicked() {
                                    spawn_chat_action(
                                        format!("{}/api/chat/disconnect", base),
                                        None,
                                        Some("Chat disconnected".into()),
                                        self.net_tx.clone(),
                                        ctx.clone(),
                                    );
                                }
                            }
                        });

                        if !chat.error.is_empty() {
                            ui.colored_label(Color32::from_rgb(248, 113, 113), format!("Chat notice: {}", chat.error));
                        }
                        if !chat.title.is_empty() {
                            ui.label(RichText::new(format!("Stream: {}", chat.title)).small().color(Color32::from_rgb(148, 163, 184)));
                        }

                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            let (h_bg, h_bd, h_lbl) = if self.show_game_chat_hud {
                                (Color32::from_rgb(20, 83, 45), Color32::from_rgb(74, 222, 128), format!("{} Game Chat HUD: ON", ic::EYE))
                            } else {
                                (Color32::from_rgb(30, 41, 59), Color32::from_rgb(56, 189, 248), format!("{} Show Chat on Game Screen", ic::EYE))
                            };
                            if style_pill_button(ui, h_lbl, h_bg, h_bd, None)
                                .on_hover_text("Opens an always-on-top transparent chat window over your game (Hotkey: Ctrl+Shift+C)")
                                .clicked()
                            {
                                self.show_game_chat_hud = !self.show_game_chat_hud;
                            }

                            let (l_bg, l_bd, l_lbl) = if self.chat_hud_locked {
                                (Color32::from_rgb(120, 53, 15), Color32::from_rgb(251, 191, 36), format!("{} Click-Through LOCKED", ic::LOCK))
                            } else {
                                (Color32::from_rgb(27, 35, 51), Color32::from_rgb(71, 85, 105), format!("{} Unlocked (Drag/Resize)", ic::LOCK_OPEN))
                            };
                            if style_pill_button(ui, l_lbl, l_bg, l_bd, None)
                                .on_hover_text("Lock to let game mouse clicks pass straight through the chat overlay (Hotkey: Ctrl+Shift+L)")
                                .clicked()
                            {
                                self.chat_hud_locked = !self.chat_hud_locked;
                            }

                            if ui.button("Send Test Msg").clicked() {
                                spawn_chat_action(
                                    format!("{}/api/chat/test", base),
                                    Some(json!({
                                        "author": "ViewerGG",
                                        "message": "Insane gameplay! Chat overlay works right on screen!",
                                        "badge": "MOD",
                                        "color": "#38bdf8"
                                    })),
                                    None,
                                    self.net_tx.clone(),
                                    ctx.clone(),
                                );
                            }
                            if ui.button("Clear Chat").clicked() {
                                spawn_chat_action(
                                    format!("{}/api/chat/clear", base),
                                    None,
                                    Some("Chat cleared".into()),
                                    self.net_tx.clone(),
                                    ctx.clone(),
                                );
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            if ui.add(egui::Slider::new(&mut self.chat_hud_opacity, 0.15..=0.95).text("HUD Opacity")).changed() {
                                prefs_dirty = true;
                            }
                            if ui.add(egui::Slider::new(&mut self.chat_hud_font_size, 11.0..=24.0).text("Font px")).changed() {
                                prefs_dirty = true;
                            }
                            if ui.checkbox(&mut self.chat_hud_show_stats, "Mini Live Stats on HUD").changed() {
                                prefs_dirty = true;
                            }
                            let mut cos = tools.chat_on_stream;
                            if ui.checkbox(&mut cos, "Also Burn Chat onto Broadcast Video").changed() {
                                spawn_stream_tools_put(
                                    base.clone(),
                                    json!({ "chat_on_stream": cos }),
                                    Some(if cos { "On-stream chat overlay ON".into() } else { "On-stream chat overlay OFF".into() }),
                                    self.net_tx.clone(),
                                    ctx.clone(),
                                );
                            }
                        });

                        // Embedded live chat preview box
                        egui::Frame::none()
                            .fill(Color32::from_rgb(9, 12, 19))
                            .rounding(6.0)
                            .inner_margin(6.0)
                            .show(ui, |ui| {
                                egui::ScrollArea::vertical()
                                    .id_salt("tools_chat_scroll")
                                    .max_height(130.0)
                                    .stick_to_bottom(true)
                                    .show(ui, |ui| {
                                        if chat.messages.is_empty() {
                                            ui.label(RichText::new("No chat messages yet. Connect YouTube/Twitch or click 'Send Test Msg'.").small().color(Color32::GRAY));
                                        } else {
                                            for m in &chat.messages {
                                                let col = parse_hex_color(&m.color, [56, 189, 248, 255]);
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.label(RichText::new(&m.ts).small().color(Color32::DARK_GRAY));
                                                    if !m.superchat.is_empty() {
                                                        ui.colored_label(Color32::from_rgb(251, 191, 36), format!("[{}]", m.superchat));
                                                    } else if !m.badge.is_empty() {
                                                        ui.colored_label(Color32::from_rgb(74, 222, 128), format!("[{}]", m.badge));
                                                    }
                                                    ui.colored_label(Color32::from_rgb(col[0], col[1], col[2]), format!("{}:", m.author));
                                                    ui.label(&m.message);
                                                });
                                            }
                                        }
                                    });
                            });
                    });

                    ui.add_space(4.0);

                    // ── 2. LIVE STREAM SAFETY & SCENES (ZERO-DROP REAL-TIME) ──
                    ui.group(|ui| {
                        ui.strong(format!("{} Instant Live Controls (Updates Mid-Stream — Never Drops Broadcast)", ic::BROADCAST));

                        // BRB + Privacy Shield
                        ui.horizontal_wrapped(|ui| {
                            let brb = tools.brb_active;
                            let (bg, bd, lbl) = if brb {
                                (Color32::from_rgb(146, 64, 14), Color32::from_rgb(251, 191, 36), format!("{} Stop BRB (Resume Game)", ic::PLAY))
                            } else {
                                (Color32::from_rgb(30, 41, 59), Color32::from_rgb(251, 191, 36), format!("{} Start BRB Screen", ic::PAUSE))
                            };
                            if style_pill_button(ui, lbl, bg, bd, None).clicked() {
                                spawn_stream_tools_put(
                                    base.clone(),
                                    json!({ "brb_active": !brb, "brb_text": self.brb_text_buf }),
                                    Some(if !brb { "BRB Screen ON".into() } else { "BRB Screen OFF".into() }),
                                    self.net_tx.clone(),
                                    ctx.clone(),
                                );
                            }
                            ui.add(egui::TextEdit::singleline(&mut self.brb_text_buf).desired_width(140.0));
                            let mut bm = tools.brb_mute_audio;
                            if ui.checkbox(&mut bm, "Auto-Mute on BRB").changed() {
                                spawn_stream_tools_put(base.clone(), json!({ "brb_mute_audio": bm }), None, self.net_tx.clone(), ctx.clone());
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            let priv_on = tools.privacy_shield;
                            let (bg, bd, lbl) = if priv_on {
                                (Color32::from_rgb(153, 27, 27), Color32::from_rgb(248, 113, 113), format!("{} Privacy Shield: ON (Click to Reveal)", ic::EYE))
                            } else {
                                (Color32::from_rgb(69, 26, 26), Color32::from_rgb(248, 113, 113), format!("{} Privacy Shield (Hide Screen)", ic::EYE_SLASH))
                            };
                            if style_pill_button(ui, lbl, bg, bd, None).clicked() {
                                spawn_stream_tools_put(
                                    base.clone(),
                                    json!({ "privacy_shield": !priv_on, "privacy_text": self.privacy_text_buf }),
                                    Some(if !priv_on { "Privacy Shield ON".into() } else { "Privacy Shield OFF".into() }),
                                    self.net_tx.clone(),
                                    ctx.clone(),
                                );
                            }
                            ui.add(egui::TextEdit::singleline(&mut self.privacy_text_buf).desired_width(150.0));
                        });

                        ui.separator();

                        // Starting Soon Countdown Timer
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!("{} Starting Soon Countdown:", ic::CLOCK_COUNTDOWN));
                            if tools.countdown_active && tools.countdown_remaining_sec > 0 {
                                let m = tools.countdown_remaining_sec / 60;
                                let s = tools.countdown_remaining_sec % 60;
                                ui.colored_label(Color32::from_rgb(56, 189, 248), format!("RUNNING {:02}:{:02}", m, s));
                                if style_pill_button(ui, "Stop Countdown", Color32::from_rgb(127, 29, 29), Color32::from_rgb(248, 113, 113), None).clicked() {
                                    spawn_stream_tools_put(
                                        base.clone(),
                                        json!({ "countdown_active": false }),
                                        Some("Countdown stopped".into()),
                                        self.net_tx.clone(),
                                        ctx.clone(),
                                    );
                                }
                            } else {
                                for mins in [1, 3, 5, 10] {
                                    if ui.button(format!("{}m", mins)).clicked() {
                                        self.countdown_mins_buf = mins;
                                        spawn_stream_tools_put(
                                            base.clone(),
                                            json!({
                                                "countdown_seconds": mins * 60,
                                                "countdown_label": self.countdown_label_buf,
                                            }),
                                            Some(format!("Countdown started ({} min)", mins)),
                                            self.net_tx.clone(),
                                            ctx.clone(),
                                        );
                                    }
                                }
                                ui.add(egui::DragValue::new(&mut self.countdown_mins_buf).range(1..=120).suffix(" min"));
                                if ui.button("Start").clicked() {
                                    let secs = self.countdown_mins_buf.max(1) * 60;
                                    spawn_stream_tools_put(
                                        base.clone(),
                                        json!({
                                            "countdown_seconds": secs,
                                            "countdown_label": self.countdown_label_buf,
                                        }),
                                        Some(format!("Countdown started ({} min)", self.countdown_mins_buf)),
                                        self.net_tx.clone(),
                                        ctx.clone(),
                                    );
                                }
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Title:");
                            ui.add(egui::TextEdit::singleline(&mut self.countdown_label_buf).desired_width(210.0));
                            let mut fs = tools.countdown_fullscreen;
                            if ui.checkbox(&mut fs, "Fullscreen Cover").changed() {
                                spawn_stream_tools_put(base.clone(), json!({ "countdown_fullscreen": fs }), None, self.net_tx.clone(), ctx.clone());
                            }
                            let mut ah = tools.countdown_auto_hide;
                            if ui.checkbox(&mut ah, "Auto-reveal at 00:00").changed() {
                                spawn_stream_tools_put(base.clone(), json!({ "countdown_auto_hide": ah }), None, self.net_tx.clone(), ctx.clone());
                            }
                        });

                        ui.separator();

                        // Live Lower-Third Announcement Banner
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!("{} Live Ticker Banner:", ic::FLAG_BANNER));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.banner_text_buf)
                                    .desired_width(280.0)
                                    .hint_text("e.g. Subscribe! | Playing Ranked | !discord"),
                            );
                            let bon = tools.banner_active;
                            let (bg, bd, lbl) = if bon {
                                (Color32::from_rgb(20, 83, 45), Color32::from_rgb(74, 222, 128), "Banner: ON")
                            } else {
                                (Color32::from_rgb(30, 41, 59), Color32::from_rgb(71, 85, 105), "Show Banner")
                            };
                            if style_pill_button(ui, lbl, bg, bd, None).clicked() {
                                spawn_stream_tools_put(
                                    base.clone(),
                                    json!({ "banner_active": !bon, "banner_text": self.banner_text_buf }),
                                    None,
                                    self.net_tx.clone(),
                                    ctx.clone(),
                                );
                            }
                            if bon && ui.button("Update Text").clicked() {
                                spawn_stream_tools_put(
                                    base.clone(),
                                    json!({ "banner_text": self.banner_text_buf }),
                                    Some("Banner text updated live!".into()),
                                    self.net_tx.clone(),
                                    ctx.clone(),
                                );
                            }
                        });
                    });

                    ui.add_space(4.0);

                    // ── 3. HIGHLIGHT MARKERS (CLIP TIMESTAMPS) ──
                    ui.group(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!("{} Stream Highlight Markers", ic::BOOKMARK_SIMPLE));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.marker_label_buf)
                                    .desired_width(210.0)
                                    .hint_text("Note (e.g. 1v4 Clutch, Funny fail)"),
                            );
                            if style_pill_button(
                                ui,
                                format!("{} Drop Marker (Ctrl+Shift+K)", ic::BOOKMARK_SIMPLE),
                                Color32::from_rgb(30, 58, 138),
                                Color32::from_rgb(96, 165, 250),
                                None,
                            )
                            .clicked()
                            {
                                let lbl = self.marker_label_buf.clone();
                                self.marker_label_buf.clear();
                                spawn_stream_marker(base.clone(), lbl, self.net_tx.clone(), ctx.clone());
                            }
                            if !tools.markers.is_empty() && ui.button(format!("{} Clear", ic::TRASH)).clicked() {
                                spawn_clear_markers(base.clone(), self.net_tx.clone(), ctx.clone());
                            }
                        });
                        if !tools.markers.is_empty() {
                            egui::ScrollArea::vertical().id_salt("markers_scroll").max_height(85.0).show(ui, |ui| {
                                for mk in tools.markers.iter().rev() {
                                    ui.horizontal(|ui| {
                                        ui.monospace(RichText::new(&mk.time_str).color(Color32::from_rgb(56, 189, 248)));
                                        ui.label(RichText::new(format!("[{}]", mk.source)).small().color(Color32::GRAY));
                                        ui.label(&mk.label);
                                        ui.label(RichText::new(format!("({})", mk.created_at)).small().color(Color32::DARK_GRAY));
                                    });
                                }
                            });
                        } else {
                            ui.label(RichText::new("Press Ctrl+Shift+K mid-game to bookmark timestamps for clips & Shorts.").small().color(Color32::GRAY));
                        }
                    });
                });
            });

        self.show_stream_tools_win = open;
        if prefs_dirty {
            self.save_prefs();
        }
        if let Some(t) = toast_msg {
            self.toast(t);
        }
    }

    pub(crate) fn render_game_chat_hud_viewport(&mut self, ctx: &egui::Context) {
        if !self.show_game_chat_hud {
            return;
        }
        let status = self.net.status.lock().unwrap().clone();
        let locked = self.chat_hud_locked;
        let opacity = self.chat_hud_opacity;
        let font_px = self.chat_hud_font_size;
        let show_stats = self.chat_hud_show_stats;

        let mut req_unlock = false;
        let mut req_lock = false;
        let mut req_close = false;

        let builder = egui::ViewportBuilder::default()
            .with_title("FrameLink — Game Chat HUD")
            .with_inner_size([360.0, 420.0])
            .with_position([24.0, 72.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_mouse_passthrough(locked)
            .with_taskbar(false);

        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("stream_studio_game_chat_hud"),
            builder,
            |vctx, _class| {
                vctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(locked));
                vctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));

                let alpha = (opacity.clamp(0.15, 0.96) * 255.0) as u8;
                let border = if locked {
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(56, 189, 248, 70))
                } else {
                    Stroke::new(1.5, Color32::from_rgb(251, 191, 36))
                };

                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::none()
                            .fill(Color32::from_rgba_unmultiplied(10, 14, 22, alpha))
                            .rounding(egui::Rounding::same(10.0))
                            .stroke(border)
                            .inner_margin(egui::Margin::same(8.0)),
                    )
                    .show(vctx, |ui| {
                        // Top drag bar (visible when unlocked so user can drag & position over game)
                        if !locked {
                            let drag_resp = ui
                                .horizontal(|ui| {
                                    ui.colored_label(Color32::from_rgb(251, 191, 36), format!("{} Drag HUD", ic::LOCK_OPEN));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.small_button("X").on_hover_text("Hide Game HUD").clicked() {
                                            req_close = true;
                                        }
                                        if style_pill_button(
                                            ui,
                                            format!("{} Lock", ic::LOCK),
                                            Color32::from_rgb(20, 83, 45),
                                            Color32::from_rgb(74, 222, 128),
                                            None,
                                        )
                                        .on_hover_text("Enable click-through for gaming (Ctrl+Shift+L)")
                                        .clicked()
                                        {
                                            req_lock = true;
                                        }
                                    });
                                })
                                .response;
                            if drag_resp.interact(Sense::drag()).dragged() {
                                vctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                            }
                            ui.separator();
                        }

                        // Optional compact Live Stream Mini-Stats strip
                        if show_stats {
                            ui.horizontal_wrapped(|ui| {
                                let live = status.streaming.landscape.active || status.streaming.portrait.active;
                                let dur = status.streaming.landscape.duration_sec.max(status.streaming.portrait.duration_sec) as u64;
                                if live {
                                    ui.colored_label(
                                        Color32::from_rgb(248, 113, 113),
                                        RichText::new(format!("● LIVE {:02}:{:02}:{:02}", dur / 3600, (dur % 3600) / 60, dur % 60)).strong().size(12.0),
                                    );
                                } else {
                                    ui.colored_label(Color32::GRAY, RichText::new("● OFFLINE").size(11.5));
                                }
                                if status.chat.viewer_count > 0 {
                                    ui.colored_label(Color32::from_rgb(56, 189, 248), RichText::new(format!("{} watching", status.chat.viewer_count)).size(11.5));
                                }
                                if live {
                                    let br = status.streaming.landscape.bitrate_kbps.max(status.streaming.portrait.bitrate_kbps);
                                    let dr = status.streaming.landscape.dropped_frames + status.streaming.portrait.dropped_frames;
                                    ui.label(RichText::new(format!("{:.0}k | D:{}", br, dr)).size(11.5).color(Color32::LIGHT_GRAY));
                                }
                                if status.stream_tools.privacy_shield {
                                    ui.colored_label(Color32::from_rgb(248, 113, 113), RichText::new("PRIVACY").strong().size(11.5));
                                } else if status.stream_tools.brb_active {
                                    ui.colored_label(Color32::from_rgb(251, 191, 36), RichText::new("BRB").strong().size(11.5));
                                }
                                if status.audio.muted {
                                    ui.colored_label(Color32::from_rgb(248, 113, 113), RichText::new("MUTED").size(11.0));
                                }
                            });
                            ui.separator();
                        }

                        // Live Chat Feed
                        let bottom_pad = if locked { 16.0 } else { 22.0 };
                        let chat_h = (ui.available_height() - bottom_pad).max(60.0);
                        egui::ScrollArea::vertical()
                            .id_salt("game_hud_chat_scroll")
                            .max_height(chat_h)
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                if status.chat.messages.is_empty() {
                                    ui.label(
                                        RichText::new(if status.chat.connected {
                                            "Connected — waiting for chat messages..."
                                        } else {
                                            "Open Stream Tools -> Connect YouTube/Twitch chat"
                                        })
                                        .size(font_px.min(13.0))
                                        .color(Color32::from_rgb(148, 163, 184)),
                                    );
                                } else {
                                    for m in &status.chat.messages {
                                        let col = parse_hex_color(&m.color, [56, 189, 248, 255]);
                                        let row_bg = if !m.superchat.is_empty() {
                                            Color32::from_rgba_unmultiplied(120, 53, 15, 200)
                                        } else {
                                            Color32::TRANSPARENT
                                        };
                                        egui::Frame::none()
                                            .fill(row_bg)
                                            .rounding(4.0)
                                            .inner_margin(egui::Margin::symmetric(4.0, 2.0))
                                            .show(ui, |ui| {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 4.0;
                                                    if !m.superchat.is_empty() {
                                                        ui.label(
                                                            RichText::new(format!("[{}]", m.superchat))
                                                                .size(font_px - 1.0)
                                                                .strong()
                                                                .color(Color32::from_rgb(251, 191, 36)),
                                                        );
                                                    } else if !m.badge.is_empty() {
                                                        ui.label(
                                                            RichText::new(format!("[{}]", m.badge))
                                                                .size((font_px - 2.0).max(9.0))
                                                                .strong()
                                                                .color(Color32::from_rgb(74, 222, 128)),
                                                        );
                                                    }
                                                    ui.label(
                                                        RichText::new(format!("{}:", m.author))
                                                            .size(font_px)
                                                            .strong()
                                                            .color(Color32::from_rgb(col[0], col[1], col[2])),
                                                    );
                                                    ui.label(
                                                        RichText::new(&m.message)
                                                            .size(font_px)
                                                            .color(Color32::from_rgb(241, 245, 249)),
                                                    );
                                                });
                                            });
                                    }
                                }
                            });

                        // Bottom resize corner (when unlocked) or tiny shortcut hint (when locked)
                        if locked {
                            ui.label(
                                RichText::new("Click-Through ON • Ctrl+Shift+L unlock • Ctrl+Shift+C hide")
                                    .size(10.0)
                                    .color(Color32::from_rgba_unmultiplied(148, 163, 184, 150)),
                            );
                        } else {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let rz = ui.add(egui::Label::new(RichText::new("◢ Resize").size(10.5).color(Color32::from_rgb(251, 191, 36))).sense(Sense::drag()));
                                if rz.drag_started() {
                                    vctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(egui::ResizeDirection::SouthEast));
                                }
                            });
                        }

                        if vctx.input(|i| i.viewport().close_requested()) {
                            req_close = true;
                        }
                    });
            },
        );

        if req_unlock {
            self.chat_hud_locked = false;
        }
        if req_lock {
            self.chat_hud_locked = true;
        }
        if req_close {
            self.show_game_chat_hud = false;
        }
    }
}
