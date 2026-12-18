use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct RemoteVideoDevice {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct RemoteAudioDevice {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SetupWizardStep {
    AskExisting,
    ExistingServer,
    SshCredentials,
    PickCaptureCard,
    Installing,
    Done,
}

#[derive(Clone)]
pub struct UbuntuSetupState {
    pub step: SetupWizardStep,
    pub existing_addr: String,
    pub ssh_host: String,
    pub ssh_port: String,
    pub ssh_user: String,
    pub ssh_pass: String,
    pub server_port: String,
    pub busy: bool,
    pub status_line: String,
    pub error: Option<String>,
    pub logs: Vec<String>,
    pub detected_lan_ip: String,
    pub video_devices: Vec<RemoteVideoDevice>,
    pub audio_devices: Vec<RemoteAudioDevice>,
    pub selected_video: String,
    pub selected_audio: String,
    pub final_server_addr: Option<String>,
}

impl Default for UbuntuSetupState {
    fn default() -> Self {
        Self {
            step: SetupWizardStep::AskExisting,
            existing_addr: String::new(),
            ssh_host: String::new(),
            ssh_port: "22".to_string(),
            ssh_user: "ubuntu".to_string(),
            ssh_pass: String::new(),
            server_port: "8090".to_string(),
            busy: false,
            status_line: String::new(),
            error: None,
            logs: Vec::new(),
            detected_lan_ip: String::new(),
            video_devices: Vec::new(),
            audio_devices: Vec::new(),
            selected_video: "/dev/video0".to_string(),
            selected_audio: String::new(),
            final_server_addr: None,
        }
    }
}

fn sh_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

fn run_ssh_cmd(host: &str, port: &str, user: &str, pass: &str, cmd: &str) -> Result<String, String> {
    let addr = format!("{}:{}", host.trim(), port.trim());
    let mut session = ssh::create_session()
        .username(user.trim())
        .password(pass)
        .timeout(Some(Duration::from_secs(180)))
        .connect(&addr)
        .map_err(|e| format!("SSH connect to {} failed: {}", addr, e))?
        .run_local();

    let exec = session
        .open_exec()
        .map_err(|e| format!("SSH exec channel error: {}", e))?;
    let out = exec
        .send_command(cmd)
        .map_err(|e| format!("SSH command error: {}", e))?;
    session.close();
    Ok(String::from_utf8_lossy(&out).to_string())
}

pub fn spawn_test_existing_server(state: Arc<Mutex<UbuntuSetupState>>, ctx: egui::Context) {
    let raw_addr = {
        let mut g = state.lock().unwrap();
        if g.busy {
            return;
        }
        g.busy = true;
        g.error = None;
        g.status_line = "Testing connection to FrameLink server...".into();
        g.existing_addr.trim().to_string()
    };
    ctx.request_repaint();

    thread::spawn(move || {
        let cleaned = raw_addr
            .trim_start_matches("http://")
            .trim_start_matches("https://")
            .trim_end_matches('/')
            .to_string();
        let addr_with_port = if cleaned.contains(':') {
            cleaned
        } else {
            format!("{}:8090", cleaned)
        };
        let url = format!("http://{}/api/health", addr_with_port);
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout(Duration::from_secs(6))
            .build();
        match agent.get(&url).call() {
            Ok(_) => {
                let mut g = state.lock().unwrap();
                g.busy = false;
                g.error = None;
                g.final_server_addr = Some(addr_with_port.clone());
                g.status_line = format!("Connected to FrameLink Server at {}!", addr_with_port);
                g.step = SetupWizardStep::Done;
            }
            Err(e) => {
                let mut g = state.lock().unwrap();
                g.busy = false;
                g.error = Some(format!("Could not reach {} ({}). Check IP/port or run Ubuntu Auto-Setup.", url, e));
            }
        }
        ctx.request_repaint();
    });
}

pub fn spawn_ssh_scan_devices(state: Arc<Mutex<UbuntuSetupState>>, ctx: egui::Context) {
    let (host, port, user, pass) = {
        let mut g = state.lock().unwrap();
        if g.busy {
            return;
        }
        g.busy = true;
        g.error = None;
        g.status_line = "Connecting via SSH & scanning capture devices...".into();
        (g.ssh_host.clone(), g.ssh_port.clone(), g.ssh_user.clone(), g.ssh_pass.clone())
    };
    ctx.request_repaint();

    thread::spawn(move || {
        let scan_script = r#"
echo "===IP==="
hostname -I 2>/dev/null | awk '{print $1}'
echo "===VIDEO==="
for d in /sys/class/video4linux/video*; do
  [ -e "$d" ] || continue
  dev="/dev/$(basename "$d")"
  name="$(cat "$d/name" 2>/dev/null | tr '\n' ' ')"
  idx="$(cat "$d/index" 2>/dev/null || echo 0)"
  if [ "$idx" = "0" ]; then
    echo "${dev}|${name}"
  fi
done
echo "===AUDIO==="
if command -v arecord >/dev/null 2>&1; then
  arecord -l 2>/dev/null | awk '/^card /{match($0, /card ([0-9]+): [^,]+ \[([^\]]+)\], device ([0-9]+): [^\[]*\[([^\]]+)\]/, m); if (m[1] != "") print "hw:" m[1] "," m[3] "|" m[2] " - " m[4]}'
else
  cat /proc/asound/cards 2>/dev/null | awk '/^[[:space:]]*[0-9]+ /{c=$1; sub(/^[[:space:]]*[0-9]+[[:space:]]+\[[^]]*\]:[[:space:]]*/,""); print "hw:" c ",0|" $0}'
fi
"#;
        match run_ssh_cmd(&host, &port, &user, &pass, scan_script) {
            Ok(out) => {
                let mut section = "";
                let mut lan_ip = host.trim().to_string();
                let mut vdevs = Vec::new();
                let mut adevs = Vec::new();
                for line in out.lines() {
                    let t = line.trim();
                    if t == "===IP===" { section = "ip"; continue; }
                    if t == "===VIDEO===" { section = "v"; continue; }
                    if t == "===AUDIO===" { section = "a"; continue; }
                    if t.is_empty() { continue; }
                    match section {
                        "ip" => {
                            if !t.is_empty() && t.contains('.') {
                                lan_ip = t.to_string();
                            }
                        }
                        "v" => {
                            if let Some((dev, name)) = t.split_once('|') {
                                vdevs.push(RemoteVideoDevice {
                                    path: dev.trim().to_string(),
                                    name: name.trim().to_string(),
                                });
                            }
                        }
                        "a" => {
                            if let Some((id, lbl)) = t.split_once('|') {
                                adevs.push(RemoteAudioDevice {
                                    id: id.trim().to_string(),
                                    label: lbl.trim().to_string(),
                                });
                            }
                        }
                        _ => {}
                    }
                }

                let mut g = state.lock().unwrap();
                g.busy = false;
                g.detected_lan_ip = lan_ip;
                g.video_devices = vdevs;
                g.audio_devices = adevs;
                if let Some(first_v) = g.video_devices.first() {
                    if g.selected_video.is_empty() || !g.video_devices.iter().any(|d| d.path == g.selected_video) {
                        g.selected_video = first_v.path.clone();
                    }
                }
                if let Some(first_a) = g.audio_devices.iter().find(|a| {
                    let l = a.label.to_lowercase();
                    l.contains("hdmi") || l.contains("capture") || l.contains("usb")
                }).or_else(|| g.audio_devices.first()) {
                    if g.selected_audio.is_empty() || !g.audio_devices.iter().any(|d| d.id == g.selected_audio) {
                        g.selected_audio = first_a.id.clone();
                    }
                }
                g.step = SetupWizardStep::PickCaptureCard;
                g.status_line = format!(
                    "Connected to {} — found {} video and {} audio device(s).",
                    g.detected_lan_ip,
                    g.video_devices.len(),
                    g.audio_devices.len()
                );
            }
            Err(e) => {
                let mut g = state.lock().unwrap();
                g.busy = false;
                g.error = Some(e);
            }
        }
        ctx.request_repaint();
    });
}

pub fn spawn_ssh_install_server(state: Arc<Mutex<UbuntuSetupState>>, ctx: egui::Context) {
    let (host, port, user, pass, vdev, adev, srv_port) = {
        let mut g = state.lock().unwrap();
        if g.busy {
            return;
        }
        g.busy = true;
        g.error = None;
        g.logs.clear();
        g.step = SetupWizardStep::Installing;
        g.status_line = "Installing FrameLink Server on Ubuntu PC...".into();
        (
            g.ssh_host.clone(),
            g.ssh_port.clone(),
            g.ssh_user.clone(),
            g.ssh_pass.clone(),
            g.selected_video.clone(),
            g.selected_audio.clone(),
            g.server_port.trim().to_string(),
        )
    };
    ctx.request_repaint();

    let push_log = |st: &Arc<Mutex<UbuntuSetupState>>, c: &egui::Context, msg: String| {
        if let Ok(mut g) = st.lock() {
            g.status_line = msg.clone();
            g.logs.push(msg);
        }
        c.request_repaint();
    };

    thread::spawn(move || {
        let p_q = sh_single_quote(&pass);
        let v_q = sh_single_quote(if vdev.is_empty() { "/dev/video0" } else { &vdev });
        let a_q = sh_single_quote(&adev);
        let port_num: u16 = srv_port.parse().unwrap_or(8090);

        let steps: Vec<(&str, String)> = vec![
            (
                "[1/5] Installing FFmpeg, V4L2, ALSA, Python & Intel VAAPI drivers...",
                format!(
                    "printf '%s\\n' {p_q} | sudo -S -p '' env DEBIAN_FRONTEND=noninteractive apt-get update -qq 2>&1 && \
                     printf '%s\\n' {p_q} | sudo -S -p '' env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq ffmpeg v4l-utils alsa-utils python3 python3-venv python3-pip git vainfo 2>&1 && \
                     (printf '%s\\n' {p_q} | sudo -S -p '' env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq i965-va-driver intel-media-va-driver 2>&1 || true) && \
                     printf '%s\\n' {p_q} | sudo -S -p '' usermod -aG video,audio,render \"$USER\" 2>&1 || true"
                ),
            ),
            (
                "[2/5] Downloading FrameLink Server from GitHub...",
                "if [ -d \"$HOME/framelink/.git\" ]; then git -C \"$HOME/framelink\" fetch --depth=1 origin main && git -C \"$HOME/framelink\" reset --hard origin/main; else git clone --depth=1 https://github.com/Flaxa-Technologies/framelink.git \"$HOME/framelink\"; fi 2>&1".to_string(),
            ),
            (
                "[3/5] Setting up Python virtual environment & dependencies...",
                "python3 -m venv \"$HOME/framelink/.venv\" && \"$HOME/framelink/.venv/bin/pip\" install -q --upgrade pip && \"$HOME/framelink/.venv/bin/pip\" install -q -r \"$HOME/framelink/requirements.txt\" 2>&1".to_string(),
            ),
            (
                "[4/5] Configuring selected capture card & audio input...",
                format!(
                    "mkdir -p \"$HOME/framelink/config\" \"$HOME/framelink/recordings\" \"$HOME/framelink/assets\" \"$HOME/framelink/logs\" && \
                     \"$HOME/framelink/.venv/bin/python\" -c \"import sys; sys.path.insert(0, '$HOME/framelink'); from backend.config import load_config, save_config; c=load_config(); c['capture']['video_device']={v_q}; c['capture']['audio_device']={a_q} if {a_q} else c['capture'].get('audio_device',''); save_config(c); print('Configured:', c['capture']['video_device'], c['capture']['audio_device'])\" 2>&1"
                ),
            ),
            (
                "[5/5] Installing systemd auto-start service & starting FrameLink Server...",
                format!(
                    "UNIT=\"[Unit]\nDescription=FrameLink Server\nAfter=network-online.target sound.target\nWants=network-online.target\nStartLimitIntervalSec=0\n\n[Service]\nType=simple\nUser=$USER\nGroup=$USER\nSupplementaryGroups=video audio render\nWorkingDirectory=$HOME/framelink\nEnvironment=LIBVA_DRIVER_NAME=i965\nEnvironment=STREAM_STUDIO_HOST=0.0.0.0\nEnvironment=STREAM_STUDIO_PORT={port_num}\nEnvironment=PYTHONUNBUFFERED=1\nExecStart=$HOME/framelink/.venv/bin/uvicorn backend.app:app --host 0.0.0.0 --port {port_num} --log-level info\nRestart=always\nRestartSec=3\nTimeoutStopSec=15\nKillSignal=SIGTERM\n\n[Install]\nWantedBy=multi-user.target\n\" && \
                     printf '%s\\n' {p_q} | sudo -S -p '' tee /etc/systemd/system/framelink.service >/dev/null <<< \"$UNIT\" && \
                     printf '%s\\n' {p_q} | sudo -S -p '' systemctl daemon-reload && \
                     printf '%s\\n' {p_q} | sudo -S -p '' systemctl enable --now framelink.service && \
                     sleep 2 && \
                     echo \"FRAMELINK_IP=$(hostname -I | awk '{{print $1}}')\" && \
                     curl -fsS http://127.0.0.1:{port_num}/api/health 2>&1"
                ),
            ),
        ];

        let mut detected_ip = host.trim().to_string();
        for (title, cmd) in steps {
            push_log(&state, &ctx, title.to_string());
            match run_ssh_cmd(&host, &port, &user, &pass, &cmd) {
                Ok(out) => {
                    for line in out.lines() {
                        let t = line.trim();
                        if let Some(ip) = t.strip_prefix("FRAMELINK_IP=") {
                            if !ip.trim().is_empty() {
                                detected_ip = ip.trim().to_string();
                            }
                        }
                        if !t.is_empty() && !t.starts_with("[sudo]") {
                            if let Ok(mut g) = state.lock() {
                                if g.logs.len() > 200 {
                                    g.logs.remove(0);
                                }
                                g.logs.push(format!("  {}", t));
                            }
                        }
                    }
                    ctx.request_repaint();
                }
                Err(e) => {
                    let mut g = state.lock().unwrap();
                    g.busy = false;
                    g.error = Some(format!("Failed at {}: {}", title, e));
                    ctx.request_repaint();
                    return;
                }
            }
        }

        let final_addr = format!("{}:{}", detected_ip, port_num);
        {
            let mut g = state.lock().unwrap();
            g.busy = false;
            g.detected_lan_ip = detected_ip;
            g.final_server_addr = Some(final_addr.clone());
            g.step = SetupWizardStep::Done;
            g.status_line = format!("FrameLink Server is LIVE at {}!", final_addr);
        }
        ctx.request_repaint();
    });
}

/// Reusable egui wizard panel embedded inside both FrameLinkSetup.exe and FrameLink.exe!
pub fn render_ubuntu_wizard_ui(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    st_arc: &Arc<Mutex<UbuntuSetupState>>,
) -> Option<String> {
    let mut snap = st_arc.lock().unwrap().clone();
    let mut finished_addr: Option<String> = None;
    let mut started_bg = false;

    match snap.step {
        SetupWizardStep::AskExisting => {
            ui.heading("Connect or Set Up Your Ubuntu Server");
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "FrameLink runs its capture & streaming engine on a headless Ubuntu PC while you control everything smoothly from Windows.",
                )
                .color(egui::Color32::from_rgb(148, 163, 184)),
            );
            ui.add_space(12.0);
            ui.strong("Do you already have FrameLink Server running on your Ubuntu PC?");
            ui.add_space(10.0);

            if ui
                .add_sized(
                    [ui.available_width(), 42.0],
                    egui::Button::new("Yes — I already have FrameLink Server running (Enter IP)"),
                )
                .clicked()
            {
                snap.step = SetupWizardStep::ExistingServer;
                snap.error = None;
            }
            ui.add_space(6.0);
            if ui
                .add_sized(
                    [ui.available_width(), 42.0],
                    egui::Button::new(
                        egui::RichText::new("No — Auto-Setup My Ubuntu PC Now over SSH (Recommended)")
                            .strong()
                            .color(egui::Color32::from_rgb(56, 189, 248)),
                    ),
                )
                .clicked()
            {
                snap.step = SetupWizardStep::SshCredentials;
                snap.error = None;
            }
        }
        SetupWizardStep::ExistingServer => {
            ui.heading("Connect to Existing FrameLink Server");
            ui.add_space(6.0);
            ui.label("Enter your Ubuntu server's IP address and port (default port 8090):");
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut snap.existing_addr)
                        .desired_width(240.0)
                        .hint_text("e.g. 192.168.1.50:8090"),
                );
                if ui.add_enabled(!snap.busy, egui::Button::new("Test & Save")).clicked() {
                    *st_arc.lock().unwrap() = snap.clone();
                    spawn_test_existing_server(st_arc.clone(), ctx.clone());
                    started_bg = true;
                }
            });
            if ui.button("<- Back").clicked() {
                snap.step = SetupWizardStep::AskExisting;
                snap.error = None;
            }
        }
        SetupWizardStep::SshCredentials => {
            ui.heading("Step 1: Connect to Ubuntu PC via SSH");
            ui.label(
                egui::RichText::new(
                    "Plug your HDMI/USB capture card into your Ubuntu PC, then enter SSH credentials below to scan capture hardware & install FrameLink automatically.",
                )
                .small()
                .color(egui::Color32::from_rgb(148, 163, 184)),
            );
            ui.add_space(8.0);
            egui::Grid::new("ssh_creds_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                ui.label("Ubuntu IP / Hostname:");
                ui.add(egui::TextEdit::singleline(&mut snap.ssh_host).desired_width(240.0).hint_text("192.168.1.50"));
                ui.end_row();
                ui.label("SSH Port:");
                ui.add(egui::TextEdit::singleline(&mut snap.ssh_port).desired_width(80.0));
                ui.end_row();
                ui.label("Ubuntu Username:");
                ui.add(egui::TextEdit::singleline(&mut snap.ssh_user).desired_width(180.0));
                ui.end_row();
                ui.label("SSH / Sudo Password:");
                ui.add(egui::TextEdit::singleline(&mut snap.ssh_pass).password(true).desired_width(240.0));
                ui.end_row();
                ui.label("FrameLink Server Port:");
                ui.add(egui::TextEdit::singleline(&mut snap.server_port).desired_width(80.0));
                ui.end_row();
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("<- Back").clicked() {
                    snap.step = SetupWizardStep::AskExisting;
                    snap.error = None;
                }
                let ready = !snap.busy && !snap.ssh_host.trim().is_empty() && !snap.ssh_user.trim().is_empty();
                if ui.add_enabled(ready, egui::Button::new("Connect & Scan Capture Cards ->")).clicked() {
                    *st_arc.lock().unwrap() = snap.clone();
                    spawn_ssh_scan_devices(st_arc.clone(), ctx.clone());
                    started_bg = true;
                }
            });
        }
        SetupWizardStep::PickCaptureCard => {
            ui.heading("Step 2: Select Your Capture Card");
            ui.label(
                egui::RichText::new(
                    "Connect your HDMI/USB capture card to the Ubuntu PC if you haven't yet, click Re-Scan, then select the Video & Audio devices to capture your gaming PC.",
                )
                .small()
                .color(egui::Color32::from_rgb(148, 163, 184)),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(format!("Ubuntu LAN IP: {}", snap.detected_lan_ip));
                if ui.add_enabled(!snap.busy, egui::Button::new("Re-Scan Devices")).clicked() {
                    *st_arc.lock().unwrap() = snap.clone();
                    spawn_ssh_scan_devices(st_arc.clone(), ctx.clone());
                    started_bg = true;
                }
            });
            ui.separator();
            ui.strong("Available Video Capture Devices:");
            if snap.video_devices.is_empty() {
                ui.colored_label(
                    egui::Color32::from_rgb(251, 191, 36),
                    "No /dev/video* devices detected yet. Plug in your capture card and click Re-Scan Devices.",
                );
            } else {
                for vd in &snap.video_devices {
                    let sel = snap.selected_video == vd.path;
                    if ui.selectable_label(sel, format!("{}  —  {}", vd.path, vd.name)).clicked() {
                        snap.selected_video = vd.path.clone();
                    }
                }
            }
            ui.add_space(6.0);
            ui.strong("Available Audio Capture Devices (ALSA):");
            if snap.audio_devices.is_empty() {
                ui.label(egui::RichText::new("No ALSA capture devices detected (video-only capture will still work).").small().color(egui::Color32::GRAY));
            } else {
                for ad in &snap.audio_devices {
                    let sel = snap.selected_audio == ad.id;
                    if ui.selectable_label(sel, format!("{}  —  {}", ad.id, ad.label)).clicked() {
                        snap.selected_audio = ad.id.clone();
                    }
                }
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("<- Back").clicked() {
                    snap.step = SetupWizardStep::SshCredentials;
                }
                if ui.add_enabled(!snap.busy, egui::Button::new("Install & Start FrameLink Server ->")).clicked() {
                    *st_arc.lock().unwrap() = snap.clone();
                    spawn_ssh_install_server(st_arc.clone(), ctx.clone());
                    started_bg = true;
                }
            });
        }
        SetupWizardStep::Installing => {
            ui.heading("Installing FrameLink Server on Ubuntu...");
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(&snap.status_line);
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(210.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in &snap.logs {
                        ui.monospace(egui::RichText::new(line).size(11.0));
                    }
                });
            if snap.error.is_some() && !snap.busy {
                if ui.button("<- Back to Retry").clicked() {
                    snap.step = SetupWizardStep::PickCaptureCard;
                }
            }
        }
        SetupWizardStep::Done => {
            ui.colored_label(
                egui::Color32::from_rgb(74, 222, 128),
                egui::RichText::new("FrameLink Server Ready!").heading(),
            );
            if let Some(ref addr) = snap.final_server_addr {
                ui.label(format!("Auto-configured Server Address: {}", addr));
                ui.add_space(8.0);
                if ui
                    .add_sized([220.0, 34.0], egui::Button::new("Use This Server & Continue ->"))
                    .clicked()
                {
                    finished_addr = Some(addr.clone());
                }
            }
        }
    }

    if snap.busy && snap.step != SetupWizardStep::Installing {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(&snap.status_line);
        });
    }
    if let Some(ref err) = snap.error {
        ui.add_space(6.0);
        ui.colored_label(egui::Color32::from_rgb(248, 113, 113), err);
    }

    // Write back user input edits (without overwriting busy/results changed by background thread)
    if !started_bg {
        let mut g = st_arc.lock().unwrap();
        if !g.busy {
            g.step = snap.step;
            g.existing_addr = snap.existing_addr;
            g.ssh_host = snap.ssh_host;
            g.ssh_port = snap.ssh_port;
            g.ssh_user = snap.ssh_user;
            g.ssh_pass = snap.ssh_pass;
            g.server_port = snap.server_port;
            g.selected_video = snap.selected_video;
            g.selected_audio = snap.selected_audio;
        }
    }
    finished_addr
}
