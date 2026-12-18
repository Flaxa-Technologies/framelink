use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct RemoteVideoDevice {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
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

impl SetupWizardStep {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AskExisting => "ask",
            Self::ExistingServer => "existing",
            Self::SshCredentials => "ssh",
            Self::PickCaptureCard => "pick",
            Self::Installing => "installing",
            Self::Done => "done",
        }
    }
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

impl UbuntuSetupState {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "step": self.step.as_str(),
            "busy": self.busy,
            "status_line": self.status_line,
            "error": self.error,
            "logs": self.logs,
            "detected_lan_ip": self.detected_lan_ip,
            "video_devices": self.video_devices,
            "audio_devices": self.audio_devices,
            "selected_video": self.selected_video,
            "selected_audio": self.selected_audio,
            "final_server_addr": self.final_server_addr,
        })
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

pub fn spawn_test_existing_server(state: Arc<Mutex<UbuntuSetupState>>, raw_addr: String) {
    {
        let mut g = state.lock().unwrap();
        if g.busy {
            return;
        }
        g.existing_addr = raw_addr.clone();
        g.busy = true;
        g.error = None;
        g.status_line = "Testing connection to FrameLink server...".into();
    }

    thread::spawn(move || {
        let cleaned = raw_addr
            .trim()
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
                g.error = Some(format!(
                    "Could not reach {} ({}). Check IP/port or run Ubuntu Auto-Setup.",
                    url, e
                ));
            }
        }
    });
}

pub fn spawn_ssh_scan_devices(
    state: Arc<Mutex<UbuntuSetupState>>,
    host: String,
    port: String,
    user: String,
    pass: String,
    server_port: String,
) {
    {
        let mut g = state.lock().unwrap();
        if g.busy {
            return;
        }
        g.ssh_host = host.clone();
        g.ssh_port = if port.trim().is_empty() { "22".into() } else { port.clone() };
        g.ssh_user = user.clone();
        g.ssh_pass = pass.clone();
        g.server_port = if server_port.trim().is_empty() { "8090".into() } else { server_port };
        g.busy = true;
        g.error = None;
        g.status_line = "Connecting via SSH & scanning capture devices...".into();
    }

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
                if let Some(first_a) = g
                    .audio_devices
                    .iter()
                    .find(|a| {
                        let l = a.label.to_lowercase();
                        l.contains("hdmi") || l.contains("capture") || l.contains("usb")
                    })
                    .or_else(|| g.audio_devices.first())
                {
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
    });
}

pub fn spawn_ssh_install_server(
    state: Arc<Mutex<UbuntuSetupState>>,
    host: String,
    port: String,
    user: String,
    pass: String,
    srv_port: String,
    vdev: String,
    adev: String,
) {
    {
        let mut g = state.lock().unwrap();
        if g.busy {
            return;
        }
        g.ssh_host = host.clone();
        g.ssh_port = port.clone();
        g.ssh_user = user.clone();
        g.ssh_pass = pass.clone();
        g.server_port = srv_port.clone();
        g.selected_video = vdev.clone();
        g.selected_audio = adev.clone();
        g.busy = true;
        g.error = None;
        g.logs.clear();
        g.step = SetupWizardStep::Installing;
        g.status_line = "Installing FrameLink Server on Ubuntu PC...".into();
    }

    let push_log = |st: &Arc<Mutex<UbuntuSetupState>>, msg: String| {
        if let Ok(mut g) = st.lock() {
            g.status_line = msg.clone();
            g.logs.push(msg);
        }
    };

    thread::spawn(move || {
        let p_q = sh_single_quote(&pass);
        let v_q = sh_single_quote(if vdev.is_empty() { "/dev/video0" } else { &vdev });
        let a_q = sh_single_quote(&adev);
        let port_num: u16 = srv_port.trim().parse().unwrap_or(8090);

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
            push_log(&state, title.to_string());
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
                }
                Err(e) => {
                    let mut g = state.lock().unwrap();
                    g.busy = false;
                    g.error = Some(format!("Failed at {}: {}", title, e));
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
    });
}
