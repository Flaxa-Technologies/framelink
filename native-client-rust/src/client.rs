use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use egui::ColorImage;
use serde_json::Value;

use crate::audio::PlayerAudioSink;
use crate::models::{AssetItem, DevicesInfo, RecordingItem, StudioStatus};

pub struct PreviewFrame {
    pub image: ColorImage,
    pub seq: u64,
}

pub struct SharedNetState {
    pub server_addr: Mutex<String>,
    pub status: Mutex<StudioStatus>,
    pub ws_connected: AtomicBool,
    pub preview_enabled: AtomicBool,
    pub preview_minimized: AtomicBool,
    pub preview_full_res: AtomicBool,
    pub preview_fps: AtomicU32,
    pub preview_frame: Mutex<Option<PreviewFrame>>,
    pub stop_flag: AtomicBool,
}

impl SharedNetState {
    pub fn new(addr: String) -> Self {
        Self {
            server_addr: Mutex::new(addr),
            status: Mutex::new(StudioStatus::default()),
            ws_connected: AtomicBool::new(false),
            preview_enabled: AtomicBool::new(true),
            preview_minimized: AtomicBool::new(false),
            preview_full_res: AtomicBool::new(false),
            preview_fps: AtomicU32::new(20),
            preview_frame: Mutex::new(None),
            stop_flag: AtomicBool::new(false),
        }
    }

    pub fn base_url(&self) -> String {
        let addr = self.server_addr.lock().unwrap().clone();
        let trimmed = addr.trim().trim_end_matches('/');
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            trimmed.to_string()
        } else {
            format!("http://{}", trimmed)
        }
    }

    pub fn ws_url(&self) -> String {
        let base = self.base_url();
        if let Some(rest) = base.strip_prefix("http://") {
            format!("ws://{}/ws/telemetry", rest)
        } else if let Some(rest) = base.strip_prefix("https://") {
            format!("wss://{}/ws/telemetry", rest)
        } else {
            format!("ws://{}/ws/telemetry", base)
        }
    }
}

pub fn spawn_telemetry_thread(state: Arc<SharedNetState>, ctx: egui::Context) {
    thread::spawn(move || {
        while !state.stop_flag.load(Ordering::Relaxed) {
            let ws_url = state.ws_url();
            crate::diag::log("WS", &format!("connecting {}", ws_url));
            match tungstenite::connect(&ws_url) {
                Ok((mut socket, _)) => {
                    crate::diag::log("WS", "connected telemetry");
                    if let tungstenite::stream::MaybeTlsStream::Plain(tcp) = socket.get_ref() {
                        let _ = tcp.set_read_timeout(Some(Duration::from_secs(2)));
                    }
                    state.ws_connected.store(true, Ordering::Relaxed);
                    ctx.request_repaint();
                    let mut last_repaint = Instant::now();
                    while !state.stop_flag.load(Ordering::Relaxed) {
                        if state.ws_url() != ws_url {
                            crate::diag::log("WS", "server_addr changed, reconnecting telemetry");
                            break;
                        }
                        match socket.read() {
                            Ok(tungstenite::Message::Text(txt)) => {
                                if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                                    if v.get("type").and_then(|t| t.as_str()) == Some("status") {
                                        if let Some(data) = v.get("data") {
                                            if let Ok(st) = serde_json::from_value::<StudioStatus>(data.clone()) {
                                                *state.status.lock().unwrap() = st;
                                                if last_repaint.elapsed() >= Duration::from_millis(180) {
                                                    last_repaint = Instant::now();
                                                    ctx.request_repaint();
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            Ok(tungstenite::Message::Close(_)) => break,
                            Err(tungstenite::Error::Io(e))
                                if e.kind() == std::io::ErrorKind::WouldBlock
                                    || e.kind() == std::io::ErrorKind::TimedOut =>
                            {
                                continue;
                            }
                            Err(e) => {
                                crate::diag::log("WS", &format!("telemetry read error: {}", e));
                                break;
                            }
                            _ => {}
                        }
                    }
                }
                Err(e) => {
                    crate::diag::log("WS", &format!("telemetry connect failed: {}", e));
                }
            }
            state.ws_connected.store(false, Ordering::Relaxed);
            ctx.request_repaint();
            thread::sleep(Duration::from_millis(1200));
        }
    });
}

fn fast_box_half_rgba(src: &[u8], w: usize, h: usize) -> (usize, usize, Vec<u8>) {
    let nw = (w / 2).max(1);
    let nh = (h / 2).max(1);
    let mut dst = vec![0u8; nw * nh * 4];
    let stride = w * 4;
    for y in 0..nh {
        let row0 = &src[(y * 2) * stride..(y * 2) * stride + nw * 8];
        let row1 = &src[(y * 2 + 1) * stride..(y * 2 + 1) * stride + nw * 8];
        let out_row = &mut dst[y * nw * 4..(y + 1) * nw * 4];
        for x in 0..nw {
            let i = x * 8;
            let o = x * 4;
            for c in 0..4 {
                let sum = row0[i + c] as u16
                    + row0[i + 4 + c] as u16
                    + row1[i + c] as u16
                    + row1[i + 4 + c] as u16;
                out_row[o + c] = (sum >> 2) as u8;
            }
        }
    }
    (nw, nh, dst)
}

pub fn spawn_mjpeg_thread(state: Arc<SharedNetState>, ctx: egui::Context) {
    // Decoupled raw JPEG slot so TCP reader NEVER blocks behind decode -> zero latency buildup
    let raw_slot = Arc::new((Mutex::new(None::<Vec<u8>>), Condvar::new()));

    // Decoder worker thread
    {
        let state_d = state.clone();
        let slot_d = raw_slot.clone();
        let ctx_d = ctx.clone();
        thread::spawn(move || {
            let mut seq: u64 = 0;
            let (lock, cvar) = &*slot_d;
            while !state_d.stop_flag.load(Ordering::Relaxed) {
                let jpeg_bytes = {
                    let mut g = lock.lock().unwrap();
                    while g.is_none() && !state_d.stop_flag.load(Ordering::Relaxed) {
                        let (ng, _) = cvar.wait_timeout(g, Duration::from_millis(250)).unwrap();
                        g = ng;
                    }
                    g.take()
                };
                let Some(bytes) = jpeg_bytes else { continue };
                if !state_d.preview_enabled.load(Ordering::Relaxed)
                    || state_d.preview_minimized.load(Ordering::Relaxed)
                {
                    continue;
                }
                if let Ok(dyn_img) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg) {
                    let rgba = dyn_img.to_rgba8();
                    let w = rgba.width() as usize;
                    let h = rgba.height() as usize;
                    let color_img = if w > 1280 && !state_d.preview_full_res.load(Ordering::Relaxed) {
                        let (nw, nh, half_bytes) = fast_box_half_rgba(rgba.as_raw(), w, h);
                        ColorImage::from_rgba_unmultiplied([nw, nh], &half_bytes)
                    } else {
                        ColorImage::from_rgba_unmultiplied([w, h], rgba.as_raw())
                    };
                    seq += 1;
                    *state_d.preview_frame.lock().unwrap() = Some(PreviewFrame {
                        image: color_img,
                        seq,
                    });
                    ctx_d.request_repaint();
                }
            }
        });
    }

    // Fast TCP reader thread: drains socket continuously, keeping ONLY the newest frame
    thread::spawn(move || {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(2))
            .timeout_read(Duration::from_secs(4))
            .build();
        let (lock, cvar) = &*raw_slot;

        while !state.stop_flag.load(Ordering::Relaxed) {
            if !state.preview_enabled.load(Ordering::Relaxed)
                || state.preview_minimized.load(Ordering::Relaxed)
            {
                thread::sleep(Duration::from_millis(120));
                continue;
            }
            let fps = state.preview_fps.load(Ordering::Relaxed).clamp(1, 120);
            let cur_base = state.base_url();
            let url = format!("{}/api/preview/mjpeg?fps={}", cur_base, fps);
            crate::diag::log("MJPEG", &format!("connecting {}", url));

            match agent.get(&url).call() {
                Ok(resp) => {
                    crate::diag::log("MJPEG", "stream open");
                    let mut reader = resp.into_reader();
                    let mut buf: Vec<u8> = Vec::with_capacity(256 * 1024);
                    let mut tmp = [0u8; 65536];

                    while !state.stop_flag.load(Ordering::Relaxed)
                        && state.preview_enabled.load(Ordering::Relaxed)
                        && !state.preview_minimized.load(Ordering::Relaxed)
                        && state.preview_fps.load(Ordering::Relaxed) == fps
                        && state.base_url() == cur_base
                    {
                        match reader.read(&mut tmp) {
                            Ok(0) => break,
                            Err(e) => {
                                crate::diag::log("MJPEG", &format!("read error: {}", e));
                                break;
                            }
                            Ok(n) => {
                                buf.extend_from_slice(&tmp[..n]);
                                let mut newest: Option<Vec<u8>> = None;
                                loop {
                                    let soi = buf.windows(2).position(|w| w == [0xFF, 0xD8]);
                                    let Some(start) = soi else {
                                        if buf.len() > 2 * 1024 * 1024 {
                                            buf.clear();
                                        }
                                        break;
                                    };
                                    if start > 0 {
                                        buf.drain(..start);
                                    }
                                    let eoi = buf[2..].windows(2).position(|w| w == [0xFF, 0xD9]);
                                    let Some(end_rel) = eoi else {
                                        break;
                                    };
                                    let end = 2 + end_rel + 2;
                                    newest = Some(buf[..end].to_vec());
                                    buf.drain(..end);
                                }
                                if let Some(jpeg) = newest {
                                    *lock.lock().unwrap() = Some(jpeg);
                                    cvar.notify_one();
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    crate::diag::log("MJPEG", &format!("connect failed: {}", e));
                    thread::sleep(Duration::from_millis(800));
                }
            }
        }
    });
}

fn shared_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(2))
            .timeout(Duration::from_secs(6))
            .build()
    })
}

pub fn api_get_json(url: &str) -> Result<Value, String> {
    let resp = shared_agent().get(url).call().map_err(|e| e.to_string())?;
    resp.into_json::<Value>().map_err(|e| e.to_string())
}

pub fn api_put_json(url: &str, body: &Value) -> Result<Value, String> {
    let resp = shared_agent()
        .put(url)
        .set("Content-Type", "application/json")
        .send_string(&body.to_string())
        .map_err(|e| e.to_string())?;
    resp.into_json::<Value>().map_err(|e| e.to_string())
}

pub fn api_post_empty(url: &str) -> Result<Value, String> {
    let resp = shared_agent().post(url).call().map_err(|e| e.to_string())?;
    resp.into_json::<Value>().map_err(|e| e.to_string())
}

pub fn api_post_json(url: &str, body: &Value) -> Result<Value, String> {
    let resp = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(3))
        .timeout(Duration::from_secs(30))
        .build()
        .post(url)
        .set("Content-Type", "application/json")
        .send_string(&body.to_string())
        .map_err(|e| e.to_string())?;
    resp.into_json::<Value>().map_err(|e| e.to_string())
}

pub fn api_delete(url: &str) -> Result<(), String> {
    shared_agent().delete(url).call().map_err(|e| e.to_string())?;
    Ok(())
}

pub enum NetUiEvent {
    ConfigLoaded(Value),
    DevicesLoaded(DevicesInfo),
    RecordingsLoaded(Vec<RecordingItem>),
    AssetsLoaded(Vec<AssetItem>),
    ProbeLoaded(String),
    DeletedRecording(String),
    AssetUploaded { src_id: String, filename: String },
    BrowserRendered { src_id: String, rendered: String },
    Toast(String),
}

pub fn spawn_refresh_capture(
    net: Arc<SharedNetState>,
    ui_tx: mpsc::Sender<NetUiEvent>,
    ctx: egui::Context,
) {
    let base = net.base_url();
    crate::diag::log("NET", &format!("POST {}/api/capture/refresh", base));
    thread::spawn(move || {
        let res = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(2))
            .timeout(Duration::from_secs(12))
            .build()
            .post(&format!("{}/api/capture/refresh", base))
            .call();
        match res {
            Ok(resp) => match resp.into_json::<Value>() {
                Ok(v) => {
                    if let Some(cfg) = v.get("config").cloned() {
                        let _ = ui_tx.send(NetUiEvent::ConfigLoaded(cfg));
                    }
                    if let Some(devs_v) = v.get("devices").cloned() {
                        if let Ok(devs) = serde_json::from_value::<DevicesInfo>(devs_v) {
                            let _ = ui_tx.send(NetUiEvent::DevicesLoaded(devs));
                        }
                    }
                    let vdev = v
                        .get("capture")
                        .and_then(|c| c.get("device"))
                        .and_then(|d| d.as_str())
                        .unwrap_or("/dev/video0");
                    crate::diag::log("NET", &format!("capture refreshed OK -> {}", vdev));
                    let _ = ui_tx.send(NetUiEvent::Toast(format!("Capture reconnected ({})", vdev)));
                }
                Err(e) => {
                    let _ = ui_tx.send(NetUiEvent::Toast(format!("Refresh parse error: {}", e)));
                }
            },
            Err(ureq::Error::Status(_, resp)) => {
                let txt = resp.into_string().unwrap_or_default();
                crate::diag::log("NET", &format!("capture refresh HTTP err: {}", txt));
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Capture refresh failed: {}", txt)));
            }
            Err(e) => {
                crate::diag::log("NET", &format!("capture refresh err: {}", e));
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Capture refresh failed: {}", e)));
            }
        }
        ctx.request_repaint();
    });
}

pub fn json_deep_merge(target: &mut Value, patch: &Value) {
    if let (Some(tmap), Some(pmap)) = (target.as_object_mut(), patch.as_object()) {
        for (k, pv) in pmap {
            if (k == "scenes" || k == "portrait_scenes") && pv.is_array() {
                tmap.insert(k.clone(), pv.clone());
            } else if let Some(tv) = tmap.get_mut(k) {
                if tv.is_object() && pv.is_object() {
                    json_deep_merge(tv, pv);
                } else {
                    *tv = pv.clone();
                }
            } else {
                tmap.insert(k.clone(), pv.clone());
            }
        }
    }
}

pub fn spawn_config_patch_worker(
    net: Arc<SharedNetState>,
    patch_rx: mpsc::Receiver<Value>,
    ui_tx: mpsc::Sender<NetUiEvent>,
    ctx: egui::Context,
) {
    thread::spawn(move || {
        while !net.stop_flag.load(Ordering::Relaxed) {
            let Ok(mut merged) = patch_rx.recv() else { break };
            // Coalesce rapid drag/slider updates (~35ms window) so network stays crisp
            thread::sleep(Duration::from_millis(35));
            while let Ok(more) = patch_rx.try_recv() {
                json_deep_merge(&mut merged, &more);
            }
            let base = net.base_url();
            match api_put_json(&format!("{}/api/config", base), &merged) {
                Ok(cfg) => {
                    // Only overwrite UI state if user didn't enqueue newer edits while PUT ran
                    if patch_rx.try_recv().is_err() {
                        let _ = ui_tx.send(NetUiEvent::ConfigLoaded(cfg));
                        ctx.request_repaint();
                    }
                }
                Err(e) => {
                    let _ = ui_tx.send(NetUiEvent::Toast(format!("Save failed: {}", e)));
                    ctx.request_repaint();
                }
            }
        }
    });
}

pub fn spawn_reload_all(
    net: Arc<SharedNetState>,
    ui_tx: mpsc::Sender<NetUiEvent>,
    ctx: egui::Context,
) {
    let base = net.base_url();
    crate::diag::log("NET", &format!("spawn_reload_all -> {}", base));
    {
        let base_c = base.clone();
        let tx = ui_tx.clone();
        let ctx_c = ctx.clone();
        thread::spawn(move || {
            let t0 = Instant::now();
            match api_get_json(&format!("{}/api/config", base_c)) {
                Ok(v) => {
                    crate::diag::log("NET", &format!("GET /api/config OK ({}ms)", t0.elapsed().as_millis()));
                    let _ = tx.send(NetUiEvent::ConfigLoaded(v));
                    let _ = tx.send(NetUiEvent::Toast("Connected to Studio server".into()));
                }
                Err(e) => {
                    crate::diag::log("NET", &format!("GET /api/config ERR: {}", e));
                    let _ = tx.send(NetUiEvent::Toast(format!("Server connect failed: {}", e)));
                }
            }
            ctx_c.request_repaint();
        });
    }
    {
        let base_c = base.clone();
        let tx = ui_tx.clone();
        let ctx_c = ctx.clone();
        thread::spawn(move || {
            let t0 = Instant::now();
            match fetch_devices(&base_c) {
                Ok(devs) => {
                    crate::diag::log("NET", &format!("GET /api/devices OK ({}ms)", t0.elapsed().as_millis()));
                    let _ = tx.send(NetUiEvent::DevicesLoaded(devs));
                    ctx_c.request_repaint();
                }
                Err(e) => crate::diag::log("NET", &format!("GET /api/devices ERR: {}", e)),
            }
        });
    }
    {
        let base_c = base.clone();
        let tx = ui_tx.clone();
        let ctx_c = ctx.clone();
        thread::spawn(move || {
            match fetch_recordings(&base_c) {
                Ok(recs) => {
                    crate::diag::log("NET", &format!("GET /api/recordings OK ({} items)", recs.len()));
                    let _ = tx.send(NetUiEvent::RecordingsLoaded(recs));
                    ctx_c.request_repaint();
                }
                Err(e) => crate::diag::log("NET", &format!("GET /api/recordings ERR: {}", e)),
            }
        });
    }
    {
        let tx = ui_tx;
        let ctx_c = ctx;
        thread::spawn(move || {
            match fetch_assets(&base) {
                Ok(assets) => {
                    crate::diag::log("NET", &format!("GET /api/assets OK ({} items)", assets.len()));
                    let _ = tx.send(NetUiEvent::AssetsLoaded(assets));
                    ctx_c.request_repaint();
                }
                Err(e) => crate::diag::log("NET", &format!("GET /api/assets ERR: {}", e)),
            }
        });
    }
}

pub fn spawn_action_post(
    url: String,
    ok_toast: Option<String>,
    fail_prefix: String,
    refresh_recs_base: Option<String>,
    ui_tx: mpsc::Sender<NetUiEvent>,
    ctx: egui::Context,
) {
    crate::diag::log("NET", &format!("POST {}", url));
    thread::spawn(move || {
        match api_post_empty(&url) {
            Ok(_) => {
                crate::diag::log("NET", &format!("POST {} OK", url));
                if let Some(t) = ok_toast {
                    let _ = ui_tx.send(NetUiEvent::Toast(t));
                }
                if let Some(base) = refresh_recs_base {
                    if let Ok(recs) = fetch_recordings(&base) {
                        let _ = ui_tx.send(NetUiEvent::RecordingsLoaded(recs));
                    }
                }
            }
            Err(e) => {
                crate::diag::log("NET", &format!("POST {} ERR: {}", url, e));
                let _ = ui_tx.send(NetUiEvent::Toast(format!("{}: {}", fail_prefix, e)));
            }
        }
        ctx.request_repaint();
    });
}

pub fn spawn_delete_recording(base: String, filename: String, ui_tx: mpsc::Sender<NetUiEvent>, ctx: egui::Context) {
    thread::spawn(move || {
        match api_delete(&format!("{}/api/recordings/{}", base, filename)) {
            Ok(()) => {
                let _ = ui_tx.send(NetUiEvent::DeletedRecording(filename.clone()));
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Deleted {}", filename)));
            }
            Err(e) => {
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Delete failed: {}", e)));
            }
        }
        ctx.request_repaint();
    });
}

pub fn spawn_probe_recording(base: String, filename: String, ui_tx: mpsc::Sender<NetUiEvent>, ctx: egui::Context) {
    thread::spawn(move || {
        match api_get_json(&format!("{}/api/recordings/{}/probe", base, filename)) {
            Ok(v) => {
                let _ = ui_tx.send(NetUiEvent::ProbeLoaded(serde_json::to_string_pretty(&v).unwrap_or_default()));
            }
            Err(e) => {
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Probe failed: {}", e)));
            }
        }
        ctx.request_repaint();
    });
}

pub fn spawn_compress_recording(
    base: String,
    filename: String,
    crf: i32,
    preset: String,
    container: String,
    ui_tx: mpsc::Sender<NetUiEvent>,
    ctx: egui::Context,
) {
    thread::spawn(move || {
        let body = serde_json::json!({ "crf": crf, "preset": preset, "container": container });
        match api_post_json(&format!("{}/api/recordings/{}/compress", base, filename), &body) {
            Ok(_) => {
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Compressing {} (x264 CRF {})...", filename, crf)));
            }
            Err(e) => {
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Compress failed: {}", e)));
            }
        }
        ctx.request_repaint();
    });
}

pub fn spawn_cancel_compression(base: String, ui_tx: mpsc::Sender<NetUiEvent>, ctx: egui::Context) {
    thread::spawn(move || {
        match api_post_empty(&format!("{}/api/recordings/compress/cancel", base)) {
            Ok(_) => {
                let _ = ui_tx.send(NetUiEvent::Toast("Compression cancelled".into()));
            }
            Err(e) => {
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Cancel failed: {}", e)));
            }
        }
        ctx.request_repaint();
    });
}

pub fn spawn_stream_tools_put(
    base: String,
    payload: Value,
    ok_toast: Option<String>,
    ui_tx: mpsc::Sender<NetUiEvent>,
    ctx: egui::Context,
) {
    thread::spawn(move || {
        match api_put_json(&format!("{}/api/stream-tools", base), &payload) {
            Ok(_) => {
                if let Some(t) = ok_toast {
                    let _ = ui_tx.send(NetUiEvent::Toast(t));
                }
            }
            Err(e) => {
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Stream tool error: {}", e)));
            }
        }
        ctx.request_repaint();
    });
}

pub fn spawn_stream_marker(base: String, label: String, ui_tx: mpsc::Sender<NetUiEvent>, ctx: egui::Context) {
    thread::spawn(move || {
        let body = serde_json::json!({ "label": label });
        match api_post_json(&format!("{}/api/stream-tools/marker", base), &body) {
            Ok(_) => {
                let _ = ui_tx.send(NetUiEvent::Toast("Highlight marker saved!".into()));
            }
            Err(e) => {
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Marker failed: {}", e)));
            }
        }
        ctx.request_repaint();
    });
}

pub fn spawn_clear_markers(base: String, ui_tx: mpsc::Sender<NetUiEvent>, ctx: egui::Context) {
    thread::spawn(move || {
        match api_delete(&format!("{}/api/stream-tools/markers", base)) {
            Ok(()) => {
                let _ = ui_tx.send(NetUiEvent::Toast("Markers cleared".into()));
            }
            Err(e) => {
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Clear failed: {}", e)));
            }
        }
        ctx.request_repaint();
    });
}

pub fn spawn_chat_connect(
    base: String,
    platform: String,
    target: String,
    ui_tx: mpsc::Sender<NetUiEvent>,
    ctx: egui::Context,
) {
    thread::spawn(move || {
        let body = serde_json::json!({ "platform": platform, "target": target });
        match api_post_json(&format!("{}/api/chat/connect", base), &body) {
            Ok(_) => {
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Connecting {} live chat...", platform)));
            }
            Err(e) => {
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Chat connect error: {}", e)));
            }
        }
        ctx.request_repaint();
    });
}

pub fn spawn_chat_action(
    url: String,
    body: Option<Value>,
    ok_toast: Option<String>,
    ui_tx: mpsc::Sender<NetUiEvent>,
    ctx: egui::Context,
) {
    thread::spawn(move || {
        let res = match body {
            Some(v) => api_post_json(&url, &v),
            None => api_post_empty(&url),
        };
        match res {
            Ok(_) => {
                if let Some(t) = ok_toast {
                    let _ = ui_tx.send(NetUiEvent::Toast(t));
                }
            }
            Err(e) => {
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Chat error: {}", e)));
            }
        }
        ctx.request_repaint();
    });
}

pub fn spawn_upload_asset(
    base: String,
    src_id: String,
    path: PathBuf,
    ui_tx: mpsc::Sender<NetUiEvent>,
    ctx: egui::Context,
) {
    let _ = ui_tx.send(NetUiEvent::Toast("Uploading overlay...".into()));
    thread::spawn(move || {
        match upload_asset_file(&base, &path) {
            Ok(item) => {
                let _ = ui_tx.send(NetUiEvent::AssetUploaded { src_id, filename: item.filename.clone() });
                if let Ok(assets) = fetch_assets(&base) {
                    let _ = ui_tx.send(NetUiEvent::AssetsLoaded(assets));
                }
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Uploaded {}", item.filename)));
            }
            Err(e) => {
                let _ = ui_tx.send(NetUiEvent::Toast(e));
            }
        }
        ctx.request_repaint();
    });
}

pub fn spawn_render_browser(
    base: String,
    src_id: String,
    payload: Value,
    ui_tx: mpsc::Sender<NetUiEvent>,
    ctx: egui::Context,
) {
    let _ = ui_tx.send(NetUiEvent::Toast("Rendering browser overlay...".into()));
    thread::spawn(move || {
        match api_post_json(&format!("{}/api/browser-overlay/{}/render", base, src_id), &payload) {
            Ok(res) => {
                if let Some(rendered) = res.get("rendered").and_then(|v| v.as_str()) {
                    let _ = ui_tx.send(NetUiEvent::BrowserRendered {
                        src_id,
                        rendered: rendered.to_string(),
                    });
                    let _ = ui_tx.send(NetUiEvent::Toast("Browser overlay rendered!".into()));
                }
            }
            Err(e) => {
                let _ = ui_tx.send(NetUiEvent::Toast(format!("Browser render error: {}", e)));
            }
        }
        ctx.request_repaint();
    });
}

pub fn fetch_devices(base: &str) -> Result<DevicesInfo, String> {
    let v = api_get_json(&format!("{}/api/devices", base))?;
    serde_json::from_value(v).map_err(|e| e.to_string())
}

pub fn fetch_recordings(base: &str) -> Result<Vec<RecordingItem>, String> {
    let v = api_get_json(&format!("{}/api/recordings", base))?;
    serde_json::from_value(v).map_err(|e| e.to_string())
}

pub fn fetch_assets(base: &str) -> Result<Vec<AssetItem>, String> {
    let v = api_get_json(&format!("{}/api/assets", base))?;
    serde_json::from_value(v).map_err(|e| e.to_string())
}

pub fn upload_asset_file(base: &str, path: &std::path::Path) -> Result<AssetItem, String> {
    let file_bytes = std::fs::read(path).map_err(|e| format!("Read file failed: {}", e))?;
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("asset.bin");
    let boundary = format!(
        "----StreamStudioBoundary{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(12345)
    );
    let mut body = Vec::with_capacity(file_bytes.len() + 256);
    body.extend_from_slice(
        format!(
            "--{}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n",
            boundary, fname
        )
        .as_bytes(),
    );
    body.extend_from_slice(&file_bytes);
    body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());

    let up_agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout(Duration::from_secs(120))
        .build();
    let resp = up_agent
        .post(&format!("{}/api/assets/upload", base))
        .set("Content-Type", &format!("multipart/form-data; boundary={}", boundary))
        .send_bytes(&body)
        .map_err(|e| format!("Upload failed: {}", e))?;
    let v: Value = resp.into_json().map_err(|e| e.to_string())?;
    serde_json::from_value(v).map_err(|e| e.to_string())
}

#[derive(Clone, Default)]
pub struct DownloadTaskState {
    pub active: bool,
    pub filename: String,
    pub bytes_done: u64,
    pub total_bytes: u64,
    pub error: Option<String>,
    pub saved_path: Option<PathBuf>,
}

pub fn spawn_background_download(
    base: String,
    filename: String,
    dest_dir: PathBuf,
    total_bytes: u64,
    open_after: bool,
    dl_state: Arc<Mutex<DownloadTaskState>>,
    ctx: egui::Context,
) {
    {
        let mut g = dl_state.lock().unwrap();
        if g.active {
            return;
        }
        *g = DownloadTaskState {
            active: true,
            filename: filename.clone(),
            bytes_done: 0,
            total_bytes,
            error: None,
            saved_path: None,
        };
    }
    ctx.request_repaint();

    thread::spawn(move || {
        let url = format!("{}/api/recordings/{}/download", base, filename);
        let long_agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout(Duration::from_secs(600))
            .build();

        let res: Result<PathBuf, String> = (|| {
            let resp = long_agent.get(&url).call().map_err(|e| e.to_string())?;
            let content_len = resp
                .header("Content-Length")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(total_bytes);
            if content_len > 0 {
                dl_state.lock().unwrap().total_bytes = content_len;
            }
            let mut reader = resp.into_reader();
            std::fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
            let dest_path = dest_dir.join(&filename);
            let mut file = std::fs::File::create(&dest_path).map_err(|e| e.to_string())?;
            let mut buf = [0u8; 65536];
            let mut written: u64 = 0;
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                written += n as u64;
                if let Ok(mut g) = dl_state.lock() {
                    g.bytes_done = written;
                }
                ctx.request_repaint();
            }
            Ok(dest_path)
        })();

        let mut g = dl_state.lock().unwrap();
        g.active = false;
        match res {
            Ok(p) => {
                if open_after {
                    #[cfg(windows)]
                    {
                        let _ = std::process::Command::new("cmd")
                            .args(["/C", "start", "", &p.to_string_lossy()])
                            .spawn();
                    }
                }
                g.saved_path = Some(p);
            }
            Err(e) => g.error = Some(e),
        }
        ctx.request_repaint();
    });
}

pub struct PlayerShared {
    pub active: AtomicBool,
    pub stop_flag: AtomicBool,
    pub paused: AtomicBool,
    pub filename: Mutex<String>,
    pub duration_sec: Mutex<f32>,
    pub current_pos_ms: AtomicU64,
    pub volume_pct: AtomicU32,
    pub current_frame: Mutex<Option<PreviewFrame>>,
    pub error: Mutex<String>,
    pub loading: AtomicBool,
    pub session_id: AtomicU64,
}

impl PlayerShared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            active: AtomicBool::new(false),
            stop_flag: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            filename: Mutex::new(String::new()),
            duration_sec: Mutex::new(0.0),
            current_pos_ms: AtomicU64::new(0),
            volume_pct: AtomicU32::new(100),
            current_frame: Mutex::new(None),
            error: Mutex::new(String::new()),
            loading: AtomicBool::new(false),
            session_id: AtomicU64::new(0),
        })
    }

    pub fn stop(&self) {
        self.session_id.fetch_add(1, Ordering::Relaxed);
        self.stop_flag.store(true, Ordering::Relaxed);
        self.active.store(false, Ordering::Relaxed);
    }
}

pub fn start_inapp_player(
    player: Arc<PlayerShared>,
    base: String,
    filename: String,
    start_sec: f32,
    known_duration_sec: f32,
    ctx: egui::Context,
) {
    let my_id = player.session_id.fetch_add(1, Ordering::Relaxed) + 1;
    player.stop_flag.store(false, Ordering::Relaxed);
    player.active.store(true, Ordering::Relaxed);
    player.paused.store(false, Ordering::Relaxed);
    player.loading.store(true, Ordering::Relaxed);
    *player.filename.lock().unwrap() = filename.clone();
    *player.duration_sec.lock().unwrap() = known_duration_sec;
    *player.error.lock().unwrap() = String::new();
    player.current_pos_ms.store((start_sec * 1000.0) as u64, Ordering::Relaxed);

    thread::spawn(move || {
        let is_stopped = || {
            player.stop_flag.load(Ordering::Relaxed) || player.session_id.load(Ordering::Relaxed) != my_id
        };
        // Probe duration if unknown
        if known_duration_sec <= 0.1 {
            if let Ok(v) = api_get_json(&format!("{}/api/recordings/{}/probe", base, filename)) {
                if let Some(d) = v.get("duration_sec").and_then(|x| x.as_f64()) {
                    *player.duration_sec.lock().unwrap() = d as f32;
                }
            }
        }

        let audio_sink = PlayerAudioSink::open().ok();
        let url = format!("{}/api/recordings/{}/play-av?t={:.2}", base, filename, start_sec.max(0.0));
        let stream_agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(15))
            .build();

        let resp = match stream_agent.get(&url).call() {
            Ok(r) => r,
            Err(e) => {
                *player.error.lock().unwrap() = format!("Stream open failed: {}", e);
                player.loading.store(false, Ordering::Relaxed);
                ctx.request_repaint();
                return;
            }
        };

        let mut reader = resp.into_reader();
        let mut hdr = [0u8; 9];
        let mut video_q: VecDeque<(u32, ColorImage)> = VecDeque::with_capacity(24);
        let mut seq: u64 = 0;
        let base_ms = (start_sec * 1000.0) as u64;
        let fallback_wall = Instant::now();
        let mut fallback_pause_accum_ms: u64 = 0;
        let mut pause_started: Option<Instant> = None;

        player.loading.store(false, Ordering::Relaxed);

        let sync_clock_ms = |sink: &Option<PlayerAudioSink>,
                             paused: bool,
                             pause_started: &mut Option<Instant>,
                             pause_accum: &mut u64| -> u64 {
            if let Some(s) = sink {
                let played = s.played_frames.load(Ordering::Relaxed);
                if played > 0 {
                    return base_ms + (played * 1000 / 48000);
                }
            }
            if paused {
                if pause_started.is_none() {
                    *pause_started = Some(Instant::now());
                }
            } else if let Some(ps) = pause_started.take() {
                *pause_accum += ps.elapsed().as_millis() as u64;
            }
            let elapsed = fallback_wall.elapsed().as_millis() as u64;
            base_ms + elapsed.saturating_sub(*pause_accum)
        };

        while !is_stopped() {
            let is_paused = player.paused.load(Ordering::Relaxed);
            if let Some(ref s) = audio_sink {
                s.paused.store(is_paused, Ordering::Relaxed);
                s.volume_pct.store(player.volume_pct.load(Ordering::Relaxed), Ordering::Relaxed);
            }

            if is_paused {
                let _ = sync_clock_ms(&audio_sink, true, &mut pause_started, &mut fallback_pause_accum_ms);
                thread::sleep(Duration::from_millis(25));
                continue;
            }

            // Pace network reading when audio ring already holds >350ms so memory stays tiny
            let audio_full = audio_sink
                .as_ref()
                .map(|s| s.buffered_frames() > 16800)
                .unwrap_or(false);
            if !audio_full && video_q.len() < 18 {
                if let Err(_) = read_exact_bytes(&mut reader, &mut hdr) {
                    // Stream EOF: flush remaining video frames cleanly then pause at end
                    while let Some((pts, img)) = video_q.pop_front() {
                        if is_stopped() {
                            break;
                        }
                        while !is_stopped() {
                            let clk = sync_clock_ms(&audio_sink, false, &mut pause_started, &mut fallback_pause_accum_ms);
                            player.current_pos_ms.store(clk, Ordering::Relaxed);
                            if (pts as u64) <= clk + 8 {
                                seq += 1;
                                *player.current_frame.lock().unwrap() = Some(PreviewFrame { image: img, seq });
                                ctx.request_repaint();
                                break;
                            }
                            thread::sleep(Duration::from_millis(10));
                        }
                    }
                    player.paused.store(true, Ordering::Relaxed);
                    ctx.request_repaint();
                    break;
                }
                let kind = hdr[0];
                let pts_ms = u32::from_le_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]);
                let plen = u32::from_le_bytes([hdr[5], hdr[6], hdr[7], hdr[8]]) as usize;
                if plen > 8 * 1024 * 1024 {
                    break;
                }
                let mut payload = vec![0u8; plen];
                if read_exact_bytes(&mut reader, &mut payload).is_err() {
                    break;
                }

                if kind == 1 {
                    if let Ok(dyn_img) = image::load_from_memory_with_format(&payload, image::ImageFormat::Jpeg) {
                        let rgba = dyn_img.to_rgba8();
                        let size = [rgba.width() as usize, rgba.height() as usize];
                        let img = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                        video_q.push_back((pts_ms, img));
                    }
                } else if kind == 2 {
                    if let Some(ref s) = audio_sink {
                        s.push_pcm_bytes(&payload);
                    }
                }
            } else {
                thread::sleep(Duration::from_millis(12));
            }

            let clk = sync_clock_ms(&audio_sink, false, &mut pause_started, &mut fallback_pause_accum_ms);
            player.current_pos_ms.store(clk, Ordering::Relaxed);
            let mut updated = false;
            while let Some((pts, _)) = video_q.front() {
                if (*pts as u64) <= clk + 10 {
                    let (_, img) = video_q.pop_front().unwrap();
                    seq += 1;
                    *player.current_frame.lock().unwrap() = Some(PreviewFrame { image: img, seq });
                    updated = true;
                } else {
                    break;
                }
            }
            if updated {
                ctx.request_repaint();
            }
        }
        if let Some(s) = audio_sink {
            s.clear();
        }
        player.loading.store(false, Ordering::Relaxed);
    });
}

fn read_exact_bytes<R: Read>(r: &mut R, mut buf: &mut [u8]) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = r.read(buf)?;
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "eof"));
        }
        buf = &mut buf[n..];
    }
    Ok(())
}
