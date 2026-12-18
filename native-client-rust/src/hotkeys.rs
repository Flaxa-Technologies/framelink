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
    ShowSource(String),
    HideSource(String),
}

#[derive(Clone, Default)]
pub struct HotkeyBindings {
    pub actions: HashMap<ShortcutAction, Option<KeyCombo>>,
    pub scenes: HashMap<String, KeyCombo>,
    pub sources: HashMap<String, KeyCombo>,
    pub sources_show: HashMap<String, KeyCombo>,
    pub sources_hide: HashMap<String, KeyCombo>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ShortcutAction {
    RecToggle,
    RecPause,
    StreamLandToggle,
    StreamPortToggle,
    MuteMaster,
    MuteMic,
    MuteDiscordMic,
    MuteDiscordListen,
    NextScene,
    ToggleChatHud,
    ToggleChatHudLock,
    ToggleBrb,
    TogglePrivacyShield,
    ToggleWindowCapture,
    DropMarker,
}

impl ShortcutAction {
    pub const ALL: [ShortcutAction; 15] = [
        Self::RecToggle,
        Self::RecPause,
        Self::StreamLandToggle,
        Self::StreamPortToggle,
        Self::MuteMaster,
        Self::MuteMic,
        Self::MuteDiscordMic,
        Self::MuteDiscordListen,
        Self::NextScene,
        Self::ToggleChatHud,
        Self::ToggleChatHudLock,
        Self::ToggleBrb,
        Self::TogglePrivacyShield,
        Self::ToggleWindowCapture,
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
            Self::MuteDiscordMic => "hotkey_mute_discord_mic",
            Self::MuteDiscordListen => "hotkey_mute_discord_listen",
            Self::NextScene => "hotkey_next_scene",
            Self::ToggleChatHud => "hotkey_toggle_chat_hud",
            Self::ToggleChatHudLock => "hotkey_toggle_chat_lock",
            Self::ToggleBrb => "hotkey_toggle_brb",
            Self::TogglePrivacyShield => "hotkey_toggle_privacy",
            Self::ToggleWindowCapture => "hotkey_toggle_wincap",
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
            Self::MuteDiscordMic => "Mute / Unmute Mic to Discord",
            Self::MuteDiscordListen => "Deafen / Mute Discord Friends",
            Self::NextScene => "Next Scene",
            Self::ToggleChatHud => "Show / Hide On-Game Chat HUD",
            Self::ToggleChatHudLock => "Lock / Unlock Game Chat Click-Through",
            Self::ToggleBrb => "Toggle BRB Screen (Live Safe)",
            Self::TogglePrivacyShield => "Toggle Privacy Shield (Hide Screen)",
            Self::ToggleWindowCapture => "Toggle Game / Window Capture Mode",
            Self::DropMarker => "Drop Stream Highlight Marker",
        }
    }

    pub fn from_key_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key_id() == id)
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
    m.insert(ShortcutAction::MuteDiscordMic, None);
    m.insert(ShortcutAction::MuteDiscordListen, None);
    m.insert(ShortcutAction::NextScene, None);
    m.insert(ShortcutAction::ToggleChatHud, Some(KeyCombo { ctrl: true, alt: false, shift: true, vk: b'C' as i32 }));
    m.insert(ShortcutAction::ToggleChatHudLock, Some(KeyCombo { ctrl: true, alt: false, shift: true, vk: b'L' as i32 }));
    m.insert(ShortcutAction::ToggleBrb, Some(KeyCombo { ctrl: true, alt: false, shift: true, vk: b'B' as i32 }));
    m.insert(ShortcutAction::TogglePrivacyShield, Some(KeyCombo { ctrl: true, alt: false, shift: true, vk: b'H' as i32 }));
    m.insert(ShortcutAction::ToggleWindowCapture, None);
    m.insert(ShortcutAction::DropMarker, Some(KeyCombo { ctrl: true, alt: false, shift: true, vk: b'K' as i32 }));
    m
}

pub fn vk_to_name(vk: i32) -> String {
    match vk {
        0x70..=0x87 => format!("F{}", vk - 0x70 + 1),
        0x41..=0x5A => format!("{}", (vk as u8) as char),
        0x30..=0x39 => format!("{}", (vk as u8) as char),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x6A => "Num*".into(),
        0x6B => "Num+".into(),
        0x6D => "Num-".into(),
        0x6E => "Num.".into(),
        0x6F => "Num/".into(),
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x13 => "Pause".into(),
        0x20 => "Space".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x91 => "ScrollLock".into(),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        _ => format!("Key({})", vk),
    }
}

pub struct ClientPrefs {
    pub server_addr: String,
    pub shortcuts: HashMap<ShortcutAction, Option<KeyCombo>>,
    pub scene_hotkeys: HashMap<String, KeyCombo>,
    pub source_hotkeys: HashMap<String, KeyCombo>,
    pub source_show_hotkeys: HashMap<String, KeyCombo>,
    pub source_hide_hotkeys: HashMap<String, KeyCombo>,
    pub mic_enabled: bool,
    pub mic_device: String,
    pub mic_gain: f32,
    pub mic_muted: bool,
    pub mic_compressor: bool,
    pub route_mic_to_hdmi: bool,
    pub send_mic_to_ubuntu: bool,
    pub splitter_enabled: bool,
    pub loopback_device: String,
    pub hdmi_target_device: String,
    pub send_desktop_to_ubuntu: bool,
    pub splitter_gain: f32,
    pub send_mic_to_discord: bool,
    pub discord_mic_muted: bool,
    pub discord_listen_enabled: bool,
    pub discord_listen_device: String,
    pub discord_listen_gain: f32,
    pub discord_listen_muted: bool,
    pub mic_noise_gate_db: f32,
    pub download_dir: String,
    pub wc_target_monitor: String,
    pub wc_client_area_only: bool,
    pub wc_stretch_fill: bool,
    pub wc_auto_switch_display: bool,
    pub dock_height: f32,
    pub preview_fps: u32,
    pub chat_platform: String,
    pub chat_target: String,
    pub chat_hud_opacity: f32,
    pub chat_hud_bg_color: String,
    pub chat_hud_msg_bg_color: String,
    pub chat_hud_msg_bg_opacity: f32,
    pub chat_hud_text_color: String,
    pub chat_hud_author_color: String,
    pub chat_hud_use_custom_author_color: bool,
    pub chat_hud_border_color: String,
    pub chat_hud_show_border: bool,
    pub chat_hud_text_shadow: bool,
    pub chat_hud_font_size: f32,
    pub chat_hud_font_bold: bool,
    pub chat_hud_compact: bool,
    pub chat_hud_show_badges: bool,
    pub chat_hud_show_stats: bool,
    pub chat_hud_align: String,
    pub chat_hud_corner_radius: f32,
}

pub fn load_client_prefs(path: &Path) -> ClientPrefs {
    let mut prefs = ClientPrefs {
        server_addr: String::new(),
        shortcuts: default_shortcuts(),
        scene_hotkeys: HashMap::new(),
        source_hotkeys: HashMap::new(),
        source_show_hotkeys: HashMap::new(),
        source_hide_hotkeys: HashMap::new(),
        mic_enabled: false,
        mic_device: String::new(),
        mic_gain: 1.5,
        mic_muted: false,
        mic_compressor: true,
        route_mic_to_hdmi: true,
        send_mic_to_ubuntu: false,
        splitter_enabled: false,
        loopback_device: String::new(),
        hdmi_target_device: String::new(),
        send_desktop_to_ubuntu: false,
        splitter_gain: 1.0,
        send_mic_to_discord: false,
        discord_mic_muted: false,
        discord_listen_enabled: true,
        discord_listen_device: String::new(),
        discord_listen_gain: 1.0,
        discord_listen_muted: false,
        mic_noise_gate_db: -90.0,
        download_dir: String::new(),
        wc_target_monitor: String::new(),
        wc_client_area_only: true,
        wc_stretch_fill: false,
        wc_auto_switch_display: true,
        dock_height: 248.0,
        preview_fps: 20,
        chat_platform: "youtube".into(),
        chat_target: String::new(),
        chat_hud_opacity: 0.0,
        chat_hud_bg_color: "#000000".into(),
        chat_hud_msg_bg_color: "#000000".into(),
        chat_hud_msg_bg_opacity: 0.0,
        chat_hud_text_color: "#ffffff".into(),
        chat_hud_author_color: "#38bdf8".into(),
        chat_hud_use_custom_author_color: false,
        chat_hud_border_color: "#3b82f6".into(),
        chat_hud_show_border: false,
        chat_hud_text_shadow: true,
        chat_hud_font_size: 14.0,
        chat_hud_font_bold: true,
        chat_hud_compact: false,
        chat_hud_show_badges: true,
        chat_hud_show_stats: true,
        chat_hud_align: "left".into(),
        chat_hud_corner_radius: 0.0,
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
                "mic_enabled" => prefs.mic_enabled = val == "true",
                "mic_device" => prefs.mic_device = val.to_string(),
                "mic_gain" => {
                    if let Ok(g) = val.parse::<f32>() {
                        prefs.mic_gain = g.clamp(0.0, 10.0);
                    }
                }
                "mic_muted" => prefs.mic_muted = val == "true",
                "mic_compressor" => prefs.mic_compressor = val != "false",
                "route_mic_to_hdmi" => prefs.route_mic_to_hdmi = val != "false",
                "send_mic_to_ubuntu" => prefs.send_mic_to_ubuntu = val == "true",
                "splitter_enabled" => prefs.splitter_enabled = val == "true",
                "loopback_device" => prefs.loopback_device = val.to_string(),
                "hdmi_target_device" => prefs.hdmi_target_device = val.to_string(),
                "send_desktop_to_ubuntu" => prefs.send_desktop_to_ubuntu = val == "true",
                "splitter_gain" => {
                    if let Ok(g) = val.parse::<f32>() {
                        prefs.splitter_gain = g.clamp(0.0, 2.0);
                    }
                }
                "send_mic_to_discord" => prefs.send_mic_to_discord = val == "true",
                "discord_mic_muted" => prefs.discord_mic_muted = val == "true",
                "discord_listen_enabled" => prefs.discord_listen_enabled = val != "false",
                "discord_listen_device" => prefs.discord_listen_device = val.to_string(),
                "discord_listen_gain" => {
                    if let Ok(g) = val.parse::<f32>() {
                        prefs.discord_listen_gain = g.clamp(0.0, 2.0);
                    }
                }
                "discord_listen_muted" => prefs.discord_listen_muted = val == "true",
                "download_dir" if !val.is_empty() => prefs.download_dir = val.to_string(),
                "wc_target_monitor" => prefs.wc_target_monitor = val.to_string(),
                "wc_client_area_only" => prefs.wc_client_area_only = val != "false",
                "wc_stretch_fill" => prefs.wc_stretch_fill = val == "true",
                "wc_auto_switch_display" => prefs.wc_auto_switch_display = val != "false",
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
                        prefs.chat_hud_opacity = o.clamp(0.0, 1.0);
                    }
                }
                "chat_hud_bg_color" if !val.is_empty() => prefs.chat_hud_bg_color = val.to_string(),
                "chat_hud_msg_bg_color" if !val.is_empty() => prefs.chat_hud_msg_bg_color = val.to_string(),
                "chat_hud_msg_bg_opacity" => {
                    if let Ok(o) = val.parse::<f32>() {
                        prefs.chat_hud_msg_bg_opacity = o.clamp(0.0, 1.0);
                    }
                }
                "chat_hud_text_color" if !val.is_empty() => prefs.chat_hud_text_color = val.to_string(),
                "chat_hud_author_color" if !val.is_empty() => prefs.chat_hud_author_color = val.to_string(),
                "chat_hud_use_custom_author_color" => prefs.chat_hud_use_custom_author_color = val == "true",
                "chat_hud_border_color" if !val.is_empty() => prefs.chat_hud_border_color = val.to_string(),
                "chat_hud_show_border" => prefs.chat_hud_show_border = val == "true",
                "chat_hud_text_shadow" => prefs.chat_hud_text_shadow = val != "false",
                "chat_hud_font_size" => {
                    if let Ok(s) = val.parse::<f32>() {
                        prefs.chat_hud_font_size = s.clamp(10.0, 28.0);
                    }
                }
                "chat_hud_font_bold" => prefs.chat_hud_font_bold = val == "true",
                "chat_hud_compact" => prefs.chat_hud_compact = val == "true",
                "chat_hud_show_badges" => prefs.chat_hud_show_badges = val != "false",
                "chat_hud_show_stats" => prefs.chat_hud_show_stats = val != "false",
                "chat_hud_align" if val == "left" || val == "right" => prefs.chat_hud_align = val.to_string(),
                "chat_hud_corner_radius" => {
                    if let Ok(r) = val.parse::<f32>() {
                        prefs.chat_hud_corner_radius = r.clamp(0.0, 16.0);
                    }
                }
                other => {
                    if let Some(scene_id) = other.strip_prefix("scene_key_") {
                        if let Some(c) = KeyCombo::deserialize(val) {
                            prefs.scene_hotkeys.insert(scene_id.to_string(), c);
                        }
                    } else if let Some(source_id) = other.strip_prefix("source_key_") {
                        if let Some(c) = KeyCombo::deserialize(val) {
                            prefs.source_hotkeys.insert(source_id.to_string(), c);
                        }
                    } else if let Some(source_id) = other.strip_prefix("source_show_") {
                        if let Some(c) = KeyCombo::deserialize(val) {
                            prefs.source_show_hotkeys.insert(source_id.to_string(), c);
                        }
                    } else if let Some(source_id) = other.strip_prefix("source_hide_") {
                        if let Some(c) = KeyCombo::deserialize(val) {
                            prefs.source_hide_hotkeys.insert(source_id.to_string(), c);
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
        "server={}\nmic_enabled={}\nmic_device={}\nmic_gain={:.2}\nmic_muted={}\nmic_compressor={}\nroute_mic_to_hdmi={}\nsend_mic_to_ubuntu={}\nsplitter_enabled={}\nloopback_device={}\nhdmi_target_device={}\nsend_desktop_to_ubuntu={}\nsplitter_gain={:.2}\nsend_mic_to_discord={}\ndiscord_mic_muted={}\ndiscord_listen_enabled={}\ndiscord_listen_device={}\ndiscord_listen_gain={:.2}\ndiscord_listen_muted={}\nmic_noise_gate_db={:.0}\ndownload_dir={}\nwc_target_monitor={}\nwc_client_area_only={}\nwc_stretch_fill={}\nwc_auto_switch_display={}\ndock_height={:.0}\npreview_fps={}\nchat_platform={}\nchat_target={}\nchat_hud_opacity={:.2}\nchat_hud_bg_color={}\nchat_hud_msg_bg_color={}\nchat_hud_msg_bg_opacity={:.2}\nchat_hud_text_color={}\nchat_hud_author_color={}\nchat_hud_use_custom_author_color={}\nchat_hud_border_color={}\nchat_hud_show_border={}\nchat_hud_text_shadow={}\nchat_hud_font_size={:.0}\nchat_hud_font_bold={}\nchat_hud_compact={}\nchat_hud_show_badges={}\nchat_hud_show_stats={}\nchat_hud_align={}\nchat_hud_corner_radius={:.0}\n",
        prefs.server_addr.trim(),
        prefs.mic_enabled,
        prefs.mic_device,
        prefs.mic_gain,
        prefs.mic_muted,
        prefs.mic_compressor,
        prefs.route_mic_to_hdmi,
        prefs.send_mic_to_ubuntu,
        prefs.splitter_enabled,
        prefs.loopback_device,
        prefs.hdmi_target_device,
        prefs.send_desktop_to_ubuntu,
        prefs.splitter_gain,
        prefs.send_mic_to_discord,
        prefs.discord_mic_muted,
        prefs.discord_listen_enabled,
        prefs.discord_listen_device,
        prefs.discord_listen_gain,
        prefs.discord_listen_muted,
        prefs.mic_noise_gate_db,
        prefs.download_dir,
        prefs.wc_target_monitor,
        prefs.wc_client_area_only,
        prefs.wc_stretch_fill,
        prefs.wc_auto_switch_display,
        prefs.dock_height,
        prefs.preview_fps,
        prefs.chat_platform,
        prefs.chat_target,
        prefs.chat_hud_opacity,
        prefs.chat_hud_bg_color,
        prefs.chat_hud_msg_bg_color,
        prefs.chat_hud_msg_bg_opacity,
        prefs.chat_hud_text_color,
        prefs.chat_hud_author_color,
        prefs.chat_hud_use_custom_author_color,
        prefs.chat_hud_border_color,
        prefs.chat_hud_show_border,
        prefs.chat_hud_text_shadow,
        prefs.chat_hud_font_size,
        prefs.chat_hud_font_bold,
        prefs.chat_hud_compact,
        prefs.chat_hud_show_badges,
        prefs.chat_hud_show_stats,
        prefs.chat_hud_align,
        prefs.chat_hud_corner_radius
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
    for (oid, combo) in &prefs.source_show_hotkeys {
        out.push_str(&format!("source_show_{}={}\n", oid, combo.serialize()));
    }
    for (oid, combo) in &prefs.source_hide_hotkeys {
        out.push_str(&format!("source_hide_{}={}\n", oid, combo.serialize()));
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("ini.tmp");
    if std::fs::write(&tmp, &out).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    } else {
        let _ = std::fs::write(path, &out);
    }
}

pub fn spawn_global_hotkey_thread(
    bindings: Arc<Mutex<HotkeyBindings>>,
    paused_for_capture: Arc<AtomicBool>,
    net: Arc<crate::client::SharedNetState>,
    tx: mpsc::Sender<HotkeyTrigger>,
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
                            }
                            next_down.insert(k);
                        }
                    }

                    for (oid, combo) in &snap.sources {
                        if combo_active(combo) {
                            let k = format!("o:{}", oid);
                            if !prev_down.contains(&k) {
                                let _ = tx.send(HotkeyTrigger::ToggleSource(oid.clone()));
                            }
                            next_down.insert(k);
                        }
                    }

                    for (oid, combo) in &snap.sources_show {
                        if combo_active(combo) {
                            let k = format!("os:{}", oid);
                            if !prev_down.contains(&k) {
                                let _ = tx.send(HotkeyTrigger::ShowSource(oid.clone()));
                            }
                            next_down.insert(k);
                        }
                    }

                    for (oid, combo) in &snap.sources_hide {
                        if combo_active(combo) {
                            let k = format!("oh:{}", oid);
                            if !prev_down.contains(&k) {
                                let _ = tx.send(HotkeyTrigger::HideSource(oid.clone()));
                            }
                            next_down.insert(k);
                        }
                    }

                    prev_down = next_down;
                }
                thread::sleep(Duration::from_millis(35));
            }
        });
    }
    #[cfg(not(windows))]
    {
        let _ = (bindings, paused_for_capture, net, tx);
    }
}
