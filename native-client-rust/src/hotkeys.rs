use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyTarget {
    Action(ShortcutAction),
    Scene(String),
    Source(String),
}

#[derive(Clone, Debug)]
pub enum HotkeyTrigger {
    Action(ShortcutAction),
    SwitchScene(String),
    ToggleSource(String),
}

#[derive(Clone, Default)]
pub struct HotkeyBindings {
    pub actions: HashMap<ShortcutAction, Option<KeyCombo>>,
    pub scenes: HashMap<String, KeyCombo>,
    pub sources: HashMap<String, KeyCombo>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ShortcutAction {
    RecToggle,
    RecPause,
    StreamLandToggle,
    StreamPortToggle,
    MuteMaster,
    MuteMic,
    NextScene,
    ToggleChatHud,
    ToggleChatHudLock,
    ToggleBrb,
    TogglePrivacyShield,
    DropMarker,
}

impl ShortcutAction {
    pub const ALL: [ShortcutAction; 12] = [
        Self::RecToggle,
        Self::RecPause,
        Self::StreamLandToggle,
        Self::StreamPortToggle,
        Self::MuteMaster,
        Self::MuteMic,
        Self::NextScene,
        Self::ToggleChatHud,
        Self::ToggleChatHudLock,
        Self::ToggleBrb,
        Self::TogglePrivacyShield,
        Self::DropMarker,
    ];

    pub fn key_id(self) -> &'static str {
        match self {
            Self::RecToggle => "hotkey_rec_toggle",
            Self::RecPause => "hotkey_rec_pause",
            Self::StreamLandToggle => "hotkey_stream_land",
            Self::StreamPortToggle => "hotkey_stream_port",
            Self::MuteMaster => "hotkey_mute_master",
            Self::MuteMic => "hotkey_mute_mic",
            Self::NextScene => "hotkey_next_scene",
            Self::ToggleChatHud => "hotkey_toggle_chat_hud",
            Self::ToggleChatHudLock => "hotkey_toggle_chat_lock",
            Self::ToggleBrb => "hotkey_toggle_brb",
            Self::TogglePrivacyShield => "hotkey_toggle_privacy",
            Self::DropMarker => "hotkey_drop_marker",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::RecToggle => "Start / Stop Recording",
            Self::RecPause => "Pause / Resume Recording",
            Self::StreamLandToggle => "Start / Stop Streaming (16:9)",
            Self::StreamPortToggle => "Start / Stop Vertical Stream (9:16)",
            Self::MuteMaster => "Mute / Unmute HDMI Audio",
            Self::MuteMic => "Mute / Unmute Windows Mic",
            Self::NextScene => "Next Scene",
            Self::ToggleChatHud => "Show / Hide On-Game Chat HUD",
            Self::ToggleChatHudLock => "Lock / Unlock Game Chat Click-Through",
            Self::ToggleBrb => "Toggle BRB Screen (Live Safe)",
            Self::TogglePrivacyShield => "Toggle Privacy Shield (Hide Screen)",
            Self::DropMarker => "Drop Stream Highlight Marker",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyCombo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub vk: i32,
}

impl KeyCombo {
    pub fn format_label(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        parts.push(vk_to_name(self.vk));
        parts.join("+")
    }

    pub fn serialize(&self) -> String {
        format!(
            "{}{}{}{}",
            if self.ctrl { "C+" } else { "" },
            if self.alt { "A+" } else { "" },
            if self.shift { "S+" } else { "" },
            self.vk
        )
    }

    pub fn deserialize(s: &str) -> Option<Self> {
        let trimmed = s.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
            return None;
        }
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut vk: Option<i32> = None;
        for tok in trimmed.split('+') {
            match tok.trim().to_uppercase().as_str() {
                "C" | "CTRL" => ctrl = true,
                "A" | "ALT" => alt = true,
                "S" | "SHIFT" => shift = true,
                other => {
                    if let Ok(code) = other.parse::<i32>() {
                        vk = Some(code);
                    }
                }
            }
        }
        vk.map(|code| Self { ctrl, alt, shift, vk: code })
    }
}

pub fn default_shortcuts() -> HashMap<ShortcutAction, Option<KeyCombo>> {
    let mut m = HashMap::new();
    m.insert(ShortcutAction::RecToggle, Some(KeyCombo { ctrl: false, alt: false, shift: false, vk: 0x78 })); // F9
    m.insert(ShortcutAction::RecPause, Some(KeyCombo { ctrl: false, alt: false, shift: false, vk: 0x79 })); // F10
    m.insert(ShortcutAction::StreamLandToggle, Some(KeyCombo { ctrl: false, alt: false, shift: false, vk: 0x7A })); // F11
    m.insert(ShortcutAction::StreamPortToggle, None);
    m.insert(ShortcutAction::MuteMaster, Some(KeyCombo { ctrl: true, alt: false, shift: true, vk: b'M' as i32 }));
    m.insert(ShortcutAction::MuteMic, None);
    m.insert(ShortcutAction::NextScene, None);
    m.insert(ShortcutAction::ToggleChatHud, Some(KeyCombo { ctrl: true, alt: false, shift: true, vk: b'C' as i32 }));
    m.insert(ShortcutAction::ToggleChatHudLock, Some(KeyCombo { ctrl: true, alt: false, shift: true, vk: b'L' as i32 }));
    m.insert(ShortcutAction::ToggleBrb, Some(KeyCombo { ctrl: true, alt: false, shift: true, vk: b'B' as i32 }));
    m.insert(ShortcutAction::TogglePrivacyShield, Some(KeyCombo { ctrl: true, alt: false, shift: true, vk: b'H' as i32 }));
    m.insert(ShortcutAction::DropMarker, Some(KeyCombo { ctrl: true, alt: false, shift: true, vk: b'K' as i32 }));
    m
}

pub fn egui_key_to_vk(key: egui::Key) -> Option<i32> {
    use egui::Key;
    Some(match key {
        Key::F1 => 0x70,
        Key::F2 => 0x71,
        Key::F3 => 0x72,
        Key::F4 => 0x73,
        Key::F5 => 0x74,
        Key::F6 => 0x75,
        Key::F7 => 0x76,
        Key::F8 => 0x77,
        Key::F9 => 0x78,
        Key::F10 => 0x79,
        Key::F11 => 0x7A,
        Key::F12 => 0x7B,
        Key::A => b'A' as i32,
        Key::B => b'B' as i32,
        Key::C => b'C' as i32,
        Key::D => b'D' as i32,
        Key::E => b'E' as i32,
        Key::F => b'F' as i32,
        Key::G => b'G' as i32,
        Key::H => b'H' as i32,
        Key::I => b'I' as i32,
        Key::J => b'J' as i32,
        Key::K => b'K' as i32,
        Key::L => b'L' as i32,
        Key::M => b'M' as i32,
        Key::N => b'N' as i32,
        Key::O => b'O' as i32,
        Key::P => b'P' as i32,
        Key::Q => b'Q' as i32,
        Key::R => b'R' as i32,
        Key::S => b'S' as i32,
        Key::T => b'T' as i32,
        Key::U => b'U' as i32,
        Key::V => b'V' as i32,
        Key::W => b'W' as i32,
        Key::X => b'X' as i32,
        Key::Y => b'Y' as i32,
        Key::Z => b'Z' as i32,
        Key::Num0 => b'0' as i32,
        Key::Num1 => b'1' as i32,
        Key::Num2 => b'2' as i32,
        Key::Num3 => b'3' as i32,
        Key::Num4 => b'4' as i32,
        Key::Num5 => b'5' as i32,
        Key::Num6 => b'6' as i32,
        Key::Num7 => b'7' as i32,
        Key::Num8 => b'8' as i32,
        Key::Num9 => b'9' as i32,
        Key::Space => 0x20,
        Key::Insert => 0x2D,
        Key::Delete => 0x2E,
        Key::Home => 0x24,
        Key::End => 0x23,
        Key::PageUp => 0x21,
        Key::PageDown => 0x22,
        _ => return None,
    })
}

pub fn vk_to_name(vk: i32) -> String {
    match vk {
        0x70..=0x7B => format!("F{}", vk - 0x70 + 1),
        0x41..=0x5A => format!("{}", (vk as u8) as char),
        0x30..=0x39 => format!("{}", (vk as u8) as char),
        0x20 => "Space".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        _ => format!("Key({})", vk),
    }
}

pub struct ClientPrefs {
    pub server_addr: String,
    pub shortcuts: HashMap<ShortcutAction, Option<KeyCombo>>,
    pub scene_hotkeys: HashMap<String, KeyCombo>,
    pub source_hotkeys: HashMap<String, KeyCombo>,
    pub mic_device: String,
    pub loopback_device: String,
    pub hdmi_target_device: String,
    pub send_desktop_to_ubuntu: bool,
    pub mic_noise_gate_db: f32,
    pub dock_height: f32,
    pub preview_fps: u32,
    pub chat_platform: String,
    pub chat_target: String,
    pub chat_hud_opacity: f32,
    pub chat_hud_font_size: f32,
    pub chat_hud_show_stats: bool,
}

pub fn load_client_prefs(path: &Path) -> ClientPrefs {
    let mut prefs = ClientPrefs {
        server_addr: String::new(),
        shortcuts: default_shortcuts(),
        scene_hotkeys: HashMap::new(),
        source_hotkeys: HashMap::new(),
        mic_device: String::new(),
        loopback_device: String::new(),
        hdmi_target_device: String::new(),
        send_desktop_to_ubuntu: true,
        mic_noise_gate_db: -90.0,
        dock_height: 248.0,
        preview_fps: 20,
        chat_platform: "youtube".into(),
        chat_target: String::new(),
        chat_hud_opacity: 0.72,
        chat_hud_font_size: 14.0,
        chat_hud_show_stats: true,
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return prefs;
    };
    let lines: Vec<&str> = raw.lines().collect();
    if lines.len() == 1 && !lines[0].contains('=') && !lines[0].trim().is_empty() {
        // Legacy single-line server address INI compatibility
        prefs.server_addr = lines[0].trim().to_string();
        return prefs;
    }
    for line in lines {
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "server" if !val.is_empty() => prefs.server_addr = val.to_string(),
                "mic_device" => prefs.mic_device = val.to_string(),
                "loopback_device" => prefs.loopback_device = val.to_string(),
                "hdmi_target_device" => prefs.hdmi_target_device = val.to_string(),
                "send_desktop_to_ubuntu" => prefs.send_desktop_to_ubuntu = val != "false",
                "mic_noise_gate_db" => {
                    if let Ok(g) = val.parse::<f32>() {
                        prefs.mic_noise_gate_db = g.clamp(-90.0, -15.0);
                    }
                }
                "dock_height" => {
                    if let Ok(h) = val.parse::<f32>() {
                        prefs.dock_height = h.clamp(155.0, 560.0);
                    }
                }
                "preview_fps" => {
                    if let Ok(f) = val.parse::<u32>() {
                        prefs.preview_fps = f.clamp(1, 120);
                    }
                }
                "chat_platform" if !val.is_empty() => prefs.chat_platform = val.to_string(),
                "chat_target" => prefs.chat_target = val.to_string(),
                "chat_hud_opacity" => {
                    if let Ok(o) = val.parse::<f32>() {
                        prefs.chat_hud_opacity = o.clamp(0.15, 0.98);
                    }
                }
                "chat_hud_font_size" => {
                    if let Ok(s) = val.parse::<f32>() {
                        prefs.chat_hud_font_size = s.clamp(10.0, 26.0);
                    }
                }
                "chat_hud_show_stats" => prefs.chat_hud_show_stats = val != "false",
                other => {
                    if let Some(scene_id) = other.strip_prefix("scene_key_") {
                        if let Some(c) = KeyCombo::deserialize(val) {
                            prefs.scene_hotkeys.insert(scene_id.to_string(), c);
                        }
                    } else if let Some(source_id) = other.strip_prefix("source_key_") {
                        if let Some(c) = KeyCombo::deserialize(val) {
                            prefs.source_hotkeys.insert(source_id.to_string(), c);
                        }
                    } else {
                        for act in ShortcutAction::ALL {
                            if act.key_id() == other {
                                prefs.shortcuts.insert(act, KeyCombo::deserialize(val));
                            }
                        }
                    }
                }
            }
        }
    }
    prefs
}

pub fn save_client_prefs(path: &Path, prefs: &ClientPrefs) {
    let mut out = format!(
        "server={}\nmic_device={}\nloopback_device={}\nhdmi_target_device={}\nsend_desktop_to_ubuntu={}\nmic_noise_gate_db={:.0}\ndock_height={:.0}\npreview_fps={}\nchat_platform={}\nchat_target={}\nchat_hud_opacity={:.2}\nchat_hud_font_size={:.0}\nchat_hud_show_stats={}\n",
        prefs.server_addr.trim(),
        prefs.mic_device,
        prefs.loopback_device,
        prefs.hdmi_target_device,
        prefs.send_desktop_to_ubuntu,
        prefs.mic_noise_gate_db,
        prefs.dock_height,
        prefs.preview_fps,
        prefs.chat_platform,
        prefs.chat_target,
        prefs.chat_hud_opacity,
        prefs.chat_hud_font_size,
        prefs.chat_hud_show_stats
    );
    for act in ShortcutAction::ALL {
        let v = prefs
            .shortcuts
            .get(&act)
            .and_then(|o| o.as_ref())
            .map(|c| c.serialize())
            .unwrap_or_else(|| "none".into());
        out.push_str(&format!("{}={}\n", act.key_id(), v));
    }
    for (sid, combo) in &prefs.scene_hotkeys {
        out.push_str(&format!("scene_key_{}={}\n", sid, combo.serialize()));
    }
    for (oid, combo) in &prefs.source_hotkeys {
        out.push_str(&format!("source_key_{}={}\n", oid, combo.serialize()));
    }
    let path_owned = path.to_path_buf();
    thread::spawn(move || {
        let _ = std::fs::write(path_owned, out);
    });
}

pub fn spawn_global_hotkey_thread(
    bindings: Arc<Mutex<HotkeyBindings>>,
    paused_for_capture: Arc<AtomicBool>,
    net: Arc<crate::client::SharedNetState>,
    tx: mpsc::Sender<HotkeyTrigger>,
    ctx: egui::Context,
) {
    #[cfg(windows)]
    {
        use winapi::um::winuser::{GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};

        thread::spawn(move || {
            let mut prev_down: HashSet<String> = HashSet::new();
            while !net.stop_flag.load(Ordering::Relaxed) {
                if !paused_for_capture.load(Ordering::Relaxed) {
                    let ctrl = unsafe { (GetAsyncKeyState(VK_CONTROL) as u16 & 0x8000) != 0 };
                    let alt = unsafe { (GetAsyncKeyState(VK_MENU) as u16 & 0x8000) != 0 };
                    let shift = unsafe { (GetAsyncKeyState(VK_SHIFT) as u16 & 0x8000) != 0 };
                    let snap = bindings.lock().unwrap().clone();
                    let mut next_down: HashSet<String> = HashSet::new();
                    let mut fired = false;

                    let combo_active = |combo: &KeyCombo| -> bool {
                        let key_down = unsafe { (GetAsyncKeyState(combo.vk) as u16 & 0x8000) != 0 };
                        key_down && combo.ctrl == ctrl && combo.alt == alt && combo.shift == shift
                    };

                    for act in ShortcutAction::ALL {
                        if let Some(Some(combo)) = snap.actions.get(&act) {
                            if combo_active(combo) {
                                let k = format!("a:{}", act.key_id());
                                if !prev_down.contains(&k) {
                                    let _ = tx.send(HotkeyTrigger::Action(act));
                                    fired = true;
                                }
                                next_down.insert(k);
                            }
                        }
                    }

                    for (sid, combo) in &snap.scenes {
                        if combo_active(combo) {
                            let k = format!("s:{}", sid);
                            if !prev_down.contains(&k) {
                                let _ = tx.send(HotkeyTrigger::SwitchScene(sid.clone()));
                                fired = true;
                            }
                            next_down.insert(k);
                        }
                    }

                    for (oid, combo) in &snap.sources {
                        if combo_active(combo) {
                            let k = format!("o:{}", oid);
                            if !prev_down.contains(&k) {
                                let _ = tx.send(HotkeyTrigger::ToggleSource(oid.clone()));
                                fired = true;
                            }
                            next_down.insert(k);
                        }
                    }

                    prev_down = next_down;
                    if fired {
                        ctx.request_repaint();
                    }
                }
                thread::sleep(Duration::from_millis(35));
            }
        });
    }
    #[cfg(not(windows))]
    {
        let _ = (bindings, paused_for_capture, net, tx, ctx);
    }
}
