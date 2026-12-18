use std::collections::VecDeque;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, Stream, StreamConfig};

use crate::client::SharedNetState;

#[derive(Clone, Debug, PartialEq)]
pub struct AudioRoutingConfig {
    pub mic_enabled: bool,
    pub mic_device: String, // "" = default input
    pub mic_gain: f32,
    pub mic_muted: bool,
    pub mic_noise_gate_db: f32, // -90 = disabled, -60..-20 = active threshold
    pub mic_compressor: bool,   // Soft-knee broadcast voice booster + limiter
    pub route_mic_to_hdmi: bool,
    pub send_mic_to_ubuntu: bool,

    pub splitter_enabled: bool,
    pub loopback_device: String,    // "" = default output
    pub hdmi_target_device: String, // "" = none (Ubuntu LAN only)
    pub send_desktop_to_ubuntu: bool,
    pub splitter_gain: f32,

    pub send_mic_to_discord: bool,
    pub discord_mic_muted: bool,
    pub discord_listen_enabled: bool,
    pub discord_listen_device: String, // "" = default output (headphones)
    pub discord_listen_gain: f32,
    pub discord_listen_muted: bool,
}

impl Default for AudioRoutingConfig {
    fn default() -> Self {
        Self {
            mic_enabled: false,
            mic_device: String::new(),
            mic_gain: 1.5,
            mic_muted: false,
            mic_noise_gate_db: -90.0,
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
        }
    }
}

pub struct SharedAudioState {
    pub cfg: Mutex<AudioRoutingConfig>,
    pub cfg_gen: AtomicU64,
    pub refresh_requested: AtomicBool,
    pub mic_gain_x1000: AtomicU32,
    pub mic_muted_atomic: AtomicBool,
    pub mic_gate_db_i32: std::sync::atomic::AtomicI32,
    pub mic_compressor_atomic: AtomicBool,
    pub splitter_gain_x1000: AtomicU32,
    pub discord_mic_muted_atomic: Arc<AtomicBool>,
    pub discord_listen_gain_x1000: AtomicU32,
    pub discord_listen_muted_atomic: AtomicBool,
    pub input_devices: Mutex<Vec<String>>,
    pub output_devices: Mutex<Vec<String>>,

    pub mic_rms_db: Mutex<f32>,
    pub mic_ws_connected: AtomicBool,
    pub mic_hdmi_active: AtomicBool,
    pub mic_active: AtomicBool,
    pub mic_error: Mutex<String>,

    pub desktop_rms_db: Mutex<f32>,
    pub desktop_ws_connected: AtomicBool,
    pub splitter_active: AtomicBool,
    pub splitter_error: Mutex<String>,

    pub discord_mic_ws_connected: AtomicBool,
    pub discord_listen_active: AtomicBool,
    pub discord_listen_ws_connected: AtomicBool,
    pub discord_listen_rms_db: Mutex<f32>,
    pub discord_listen_error: Mutex<String>,
}

impl SharedAudioState {
    pub fn new() -> Arc<Self> {
        // NEVER invoke cpal/WASAPI COM on winit's STA UI thread; background supervisor refreshes on MTA thread.
        Arc::new(Self {
            cfg: Mutex::new(AudioRoutingConfig::default()),
            cfg_gen: AtomicU64::new(1),
            refresh_requested: AtomicBool::new(true),
            mic_gain_x1000: AtomicU32::new(1500),
            mic_muted_atomic: AtomicBool::new(false),
            mic_gate_db_i32: std::sync::atomic::AtomicI32::new(-90),
            mic_compressor_atomic: AtomicBool::new(true),
            splitter_gain_x1000: AtomicU32::new(1000),
            discord_mic_muted_atomic: Arc::new(AtomicBool::new(false)),
            discord_listen_gain_x1000: AtomicU32::new(1000),
            discord_listen_muted_atomic: AtomicBool::new(false),
            input_devices: Mutex::new(Vec::new()),
            output_devices: Mutex::new(Vec::new()),
            mic_rms_db: Mutex::new(-90.0),
            mic_ws_connected: AtomicBool::new(false),
            mic_hdmi_active: AtomicBool::new(false),
            mic_active: AtomicBool::new(false),
            mic_error: Mutex::new(String::new()),
            desktop_rms_db: Mutex::new(-90.0),
            desktop_ws_connected: AtomicBool::new(false),
            splitter_active: AtomicBool::new(false),
            splitter_error: Mutex::new(String::new()),
            discord_mic_ws_connected: AtomicBool::new(false),
            discord_listen_active: AtomicBool::new(false),
            discord_listen_ws_connected: AtomicBool::new(false),
            discord_listen_rms_db: Mutex::new(-90.0),
            discord_listen_error: Mutex::new(String::new()),
        })
    }

    pub fn request_refresh_devices(&self) {
        self.refresh_requested.store(true, Ordering::Relaxed);
    }

    fn refresh_devices_on_worker(&self) {
        crate::diag::log("AUDIO", "refresh_devices_on_worker starting cpal enumeration");
        let host = cpal::default_host();
        let mut ins = Vec::new();
        if let Ok(devs) = host.input_devices() {
            for d in devs {
                if let Ok(name) = d.name() {
                    ins.push(name);
                }
            }
        }
        let mut outs = Vec::new();
        if let Ok(devs) = host.output_devices() {
            for d in devs {
                if let Ok(name) = d.name() {
                    outs.push(name);
                }
            }
        }
        crate::diag::log("AUDIO", &format!("cpal enumerated {} inputs, {} outputs", ins.len(), outs.len()));
        *self.input_devices.lock().unwrap() = ins;
        *self.output_devices.lock().unwrap() = outs;
    }

    pub fn update_cfg(&self, f: impl FnOnce(&mut AudioRoutingConfig)) {
        {
            let mut g = self.cfg.lock().unwrap();
            f(&mut g);
            self.mic_gain_x1000
                .store((g.mic_gain.clamp(0.0, 10.0) * 1000.0) as u32, Ordering::Relaxed);
            self.mic_muted_atomic.store(g.mic_muted, Ordering::Relaxed);
            self.mic_gate_db_i32
                .store(g.mic_noise_gate_db.round() as i32, Ordering::Relaxed);
            self.mic_compressor_atomic
                .store(g.mic_compressor, Ordering::Relaxed);
            self.splitter_gain_x1000
                .store((g.splitter_gain.clamp(0.0, 2.0) * 1000.0) as u32, Ordering::Relaxed);
            self.discord_mic_muted_atomic
                .store(g.discord_mic_muted, Ordering::Relaxed);
            self.discord_listen_gain_x1000
                .store((g.discord_listen_gain.clamp(0.0, 2.0) * 1000.0) as u32, Ordering::Relaxed);
            self.discord_listen_muted_atomic
                .store(g.discord_listen_muted, Ordering::Relaxed);
        }
        self.cfg_gen.fetch_add(1, Ordering::Relaxed);
    }
}

struct LinearResampler {
    in_rate: u32,
    out_rate: u32,
    phase: f64,
    prev: [f32; 2],
}

#[inline]
fn soft_limit(x: f32) -> f32 {
    // Transparent linear region up to +-0.65, smooth tanh ceiling up to +-0.97 so boosted voices never harsh-clip
    let ax = x.abs();
    if ax <= 0.65 {
        x
    } else {
        let sign = x.signum();
        sign * (0.65 + 0.32 * ((ax - 0.65) / 0.35).tanh())
    }
}

impl LinearResampler {
    fn new(in_rate: u32, out_rate: u32) -> Self {
        Self {
            in_rate: in_rate.max(8000),
            out_rate: out_rate.max(8000),
            phase: 0.0,
            prev: [0.0, 0.0],
        }
    }

    fn process_stereo_f32(&mut self, frames: &[[f32; 2]], gain: f32, out_i16: &mut Vec<i16>) -> f32 {
        out_i16.clear();
        if frames.is_empty() {
            return -90.0;
        }
        let mut sum_sq: f64 = 0.0;
        let mut count: usize = 0;

        if self.in_rate == self.out_rate {
            out_i16.reserve(frames.len() * 2);
            for &[l, r] in frames {
                let lg = soft_limit(l * gain);
                let rg = soft_limit(r * gain);
                sum_sq += (lg * lg + rg * rg) as f64 * 0.5;
                count += 1;
                out_i16.push((lg * 32767.0) as i16);
                out_i16.push((rg * 32767.0) as i16);
            }
            self.prev = *frames.last().unwrap();
        } else {
            let step = self.in_rate as f64 / self.out_rate as f64;
            let total = frames.len() as f64;
            while self.phase < total {
                let idx = self.phase.floor() as isize;
                let frac = (self.phase - idx as f64) as f32;
                let a = if idx <= 0 {
                    self.prev
                } else {
                    frames[(idx - 1) as usize]
                };
                let b = frames[(idx as usize).min(frames.len() - 1)];
                let l = soft_limit((a[0] + (b[0] - a[0]) * frac) * gain);
                let r = soft_limit((a[1] + (b[1] - a[1]) * frac) * gain);
                sum_sq += (l * l + r * r) as f64 * 0.5;
                count += 1;
                out_i16.push((l * 32767.0) as i16);
                out_i16.push((r * 32767.0) as i16);
                self.phase += step;
            }
            self.phase -= total;
            self.prev = *frames.last().unwrap();
        }

        if count == 0 {
            return -90.0;
        }
        let rms = (sum_sq / count as f64).sqrt();
        if rms <= 1e-6 {
            -90.0
        } else {
            (20.0 * rms.log10() as f32).clamp(-90.0, 0.0)
        }
    }
}

fn decode_to_stereo_f32<T: cpal::Sample>(
    data: &[T],
    channels: usize,
    to_f32: fn(T) -> f32,
    scratch: &mut Vec<[f32; 2]>,
) {
    scratch.clear();
    if channels == 0 {
        return;
    }
    scratch.reserve(data.len() / channels);
    for frame in data.chunks_exact(channels) {
        let l = to_f32(frame[0]);
        let r = if channels >= 2 { to_f32(frame[1]) } else { l };
        scratch.push([l, r]);
    }
}

#[inline]
fn f32_id(v: f32) -> f32 {
    v
}
#[inline]
fn i16_to_f32(v: i16) -> f32 {
    v as f32 / 32768.0
}
#[inline]
fn u16_to_f32(v: u16) -> f32 {
    (v as f32 - 32768.0) / 32768.0
}
#[inline]
fn i32_to_f32(v: i32) -> f32 {
    v as f32 / 2147483648.0
}

fn spawn_ws_audio_sender(
    net: Arc<SharedNetState>,
    channel_name: &'static str,
    ws_flag: Arc<AtomicBool>,
    rx: mpsc::Receiver<Vec<u8>>,
    stop_flag: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        while !stop_flag.load(Ordering::Relaxed) && !net.stop_flag.load(Ordering::Relaxed) {
            let ws_base = net.ws_url();
            if ws_base.is_empty() {
                thread::sleep(Duration::from_millis(800));
                continue;
            }
            let ws_root = ws_base
                .trim_end_matches("/ws/telemetry")
                .trim_end_matches('/');
            let ws_url = if channel_name.starts_with('/') {
                format!("{}{}", ws_root, channel_name)
            } else {
                format!("{}/ws/audio-in/{}", ws_root, channel_name)
            };
            crate::diag::log("AUDIO_WS", &format!("connecting {}", ws_url));
            match tungstenite::connect(&ws_url) {
                Ok((mut socket, _)) => {
                    crate::diag::log("AUDIO_WS", &format!("connected {}", channel_name));
                    if let tungstenite::stream::MaybeTlsStream::Plain(tcp) = socket.get_ref() {
                        let _ = tcp.set_read_timeout(Some(Duration::from_millis(2)));
                    }
                    ws_flag.store(true, Ordering::Relaxed);
                    while rx.try_recv().is_ok() {}
                    let mut batch = Vec::<u8>::with_capacity(7680);
                    let mut last_ping_poll = std::time::Instant::now();
                    let mut last_ws_keepalive = std::time::Instant::now();

                    'conn: while !stop_flag.load(Ordering::Relaxed) && !net.stop_flag.load(Ordering::Relaxed) {
                        // Drain incoming WebSocket control frames (Ping -> Pong) so uvicorn keepalive never times out
                        if last_ping_poll.elapsed() >= Duration::from_millis(400) {
                            last_ping_poll = std::time::Instant::now();
                            loop {
                                match socket.read() {
                                    Ok(tungstenite::Message::Ping(p)) => {
                                        if socket.send(tungstenite::Message::Pong(p)).is_err() {
                                            break 'conn;
                                        }
                                    }
                                    Ok(tungstenite::Message::Close(_)) => break 'conn,
                                    Ok(_) => {}
                                    Err(tungstenite::Error::Io(e))
                                        if e.kind() == std::io::ErrorKind::WouldBlock
                                            || e.kind() == std::io::ErrorKind::TimedOut =>
                                    {
                                        break;
                                    }
                                    Err(e) => {
                                        crate::diag::log("AUDIO_WS", &format!("{} read err: {}", channel_name, e));
                                        break 'conn;
                                    }
                                }
                            }
                        }

                        // Send periodic client Ping when idle (e.g. silent desktop loopback)
                        if last_ws_keepalive.elapsed() >= Duration::from_secs(10) {
                            last_ws_keepalive = std::time::Instant::now();
                            if socket.send(tungstenite::Message::Ping(vec![])).is_err() {
                                break 'conn;
                            }
                        }

                        match rx.recv_timeout(Duration::from_millis(80)) {
                            Ok(chunk) => {
                                batch.extend_from_slice(&chunk);
                                while let Ok(more) = rx.try_recv() {
                                    batch.extend_from_slice(&more);
                                    if batch.len() >= 15360 {
                                        break;
                                    }
                                }
                                let mut pos = 0usize;
                                let mut send_err = false;
                                while pos + 3840 <= batch.len() {
                                    let blk = batch[pos..pos + 3840].to_vec();
                                    pos += 3840;
                                    if socket.send(tungstenite::Message::Binary(blk)).is_err() {
                                        send_err = true;
                                        break;
                                    }
                                }
                                if send_err {
                                    batch.clear();
                                    break 'conn;
                                }
                                if pos > 0 && pos <= batch.len() {
                                    batch.drain(..pos);
                                } else if batch.len() > 7680 {
                                    batch.clear();
                                }
                            }
                            Err(mpsc::RecvTimeoutError::Timeout) => continue,
                            Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        }
                    }
                    let _ = socket.close(None);
                }
                Err(e) => {
                    crate::diag::log("AUDIO_WS", &format!("{} connect failed: {}", channel_name, e));
                    ws_flag.store(false, Ordering::Relaxed);
                    thread::sleep(Duration::from_millis(900));
                }
            }
            ws_flag.store(false, Ordering::Relaxed);
        }
    });
}

fn find_input_device(name: &str) -> Option<Device> {
    let host = cpal::default_host();
    if name.trim().is_empty() {
        return host.default_input_device();
    }
    host.input_devices()
        .ok()?
        .find(|d| d.name().map(|n| n == name).unwrap_or(false))
        .or_else(|| host.default_input_device())
}

fn find_output_device(name: &str) -> Option<Device> {
    let host = cpal::default_host();
    if name.trim().is_empty() {
        return host.default_output_device();
    }
    host.output_devices()
        .ok()?
        .find(|d| d.name().map(|n| n == name).unwrap_or(false))
        .or_else(|| host.default_output_device())
}

fn build_pcm_capture_stream(
    dev: &Device,
    cfg: &StreamConfig,
    fmt: SampleFormat,
    gain_fn: Arc<dyn Fn(f32) -> f32 + Send + Sync>,
    rms_target: Arc<Mutex<f32>>,
    ws_tx: Option<mpsc::SyncSender<Vec<u8>>>,
    ws_tx2: Option<(mpsc::SyncSender<Vec<u8>>, Arc<AtomicBool>)>,
    local_ring: Option<Arc<Mutex<VecDeque<i16>>>>,
    err_target: Arc<Mutex<String>>,
) -> Result<Stream, String> {
    let in_rate = cfg.sample_rate.0;
    let channels = cfg.channels as usize;
    let resampler = Arc::new(Mutex::new(LinearResampler::new(in_rate, 48000)));
    let err_cb = move |err: cpal::StreamError| {
        *err_target.lock().unwrap() = err.to_string();
    };

    let push_output = move |stereo_frames: &[[f32; 2]]| {
        let raw_db = if stereo_frames.is_empty() {
            -90.0
        } else {
            let mut sum_sq = 0.0_f64;
            for &[l, r] in stereo_frames {
                sum_sq += (l * l + r * r) as f64 * 0.5;
            }
            let rms = (sum_sq / stereo_frames.len() as f64).sqrt();
            if rms <= 1e-6 { -90.0 } else { (20.0 * rms.log10() as f32).clamp(-90.0, 0.0) }
        };
        let gain = gain_fn(raw_db);
        let mut i16_buf = Vec::new();
        let db = resampler
            .lock()
            .unwrap()
            .process_stereo_f32(stereo_frames, gain, &mut i16_buf);
        *rms_target.lock().unwrap() = db;

        if i16_buf.is_empty() {
            return;
        }
        if let Some(ring) = &local_ring {
            let mut q = ring.lock().unwrap();
            for s in &i16_buf {
                q.push_back(*s);
            }
            // Keep max ~60ms (5760 i16 samples) to prevent latency accumulation
            while q.len() > 5760 {
                q.pop_front();
            }
        }
        if ws_tx.is_some() || ws_tx2.is_some() {
            let mut bytes = Vec::with_capacity(i16_buf.len() * 2);
            for s in &i16_buf {
                bytes.extend_from_slice(&s.to_le_bytes());
            }
            if let Some(tx) = &ws_tx {
                let _ = tx.try_send(bytes.clone());
            }
            if let Some((tx2, muted2)) = &ws_tx2 {
                if muted2.load(Ordering::Relaxed) {
                    let _ = tx2.try_send(vec![0u8; bytes.len()]);
                } else {
                    let _ = tx2.try_send(bytes);
                }
            }
        }
    };

    let stream = match fmt {
        SampleFormat::F32 => dev.build_input_stream(
            cfg,
            move |data: &[f32], _| {
                let mut scratch = Vec::new();
                decode_to_stereo_f32(data, channels, f32_id, &mut scratch);
                push_output(&scratch);
            },
            err_cb,
            None,
        ),
        SampleFormat::I16 => dev.build_input_stream(
            cfg,
            move |data: &[i16], _| {
                let mut scratch = Vec::new();
                decode_to_stereo_f32(data, channels, i16_to_f32, &mut scratch);
                push_output(&scratch);
            },
            err_cb,
            None,
        ),
        SampleFormat::U16 => dev.build_input_stream(
            cfg,
            move |data: &[u16], _| {
                let mut scratch = Vec::new();
                decode_to_stereo_f32(data, channels, u16_to_f32, &mut scratch);
                push_output(&scratch);
            },
            err_cb,
            None,
        ),
        SampleFormat::I32 => dev.build_input_stream(
            cfg,
            move |data: &[i32], _| {
                let mut scratch = Vec::new();
                decode_to_stereo_f32(data, channels, i32_to_f32, &mut scratch);
                push_output(&scratch);
            },
            err_cb,
            None,
        ),
        other => return Err(format!("Unsupported input sample format: {:?}", other)),
    }
    .map_err(|e| format!("Failed opening capture stream: {}", e))?;

    stream.play().map_err(|e| format!("Stream play error: {}", e))?;
    Ok(stream)
}

fn build_ring_playback_stream(
    dev: &Device,
    desktop_ring: Arc<Mutex<VecDeque<i16>>>,
    mic_ring: Arc<Mutex<VecDeque<i16>>>,
    err_target: Arc<Mutex<String>>,
) -> Result<Stream, String> {
    let def = dev
        .default_output_config()
        .map_err(|e| format!("Output config error: {}", e))?;
    let fmt = def.sample_format();
    let cfg: StreamConfig = def.into();
    let out_rate = cfg.sample_rate.0.max(8000);
    let channels = cfg.channels as usize;

    // Resample 48kHz mixed (desktop + mic) ring samples -> target HDMI capture device rate
    let phase = Arc::new(Mutex::new((0.0_f64, [0.0_f32; 2], [0.0_f32; 2])));
    let step = 48000.0_f64 / out_rate as f64;

    let fill_stereo = move |out_frames: usize, emit: &mut dyn FnMut(usize, f32, f32)| {
        let mut dq = desktop_ring.lock().unwrap();
        let mut mq = mic_ring.lock().unwrap();
        // Prevent drift buildup if either ring grows slightly ahead
        while dq.len() > 12000 {
            dq.pop_front();
            dq.pop_front();
        }
        while mq.len() > 12000 {
            mq.pop_front();
            mq.pop_front();
        }
        let mut pop_mixed = || -> [f32; 2] {
            let dl = dq.pop_front().unwrap_or(0) as f32 / 32768.0;
            let dr = dq.pop_front().unwrap_or(0) as f32 / 32768.0;
            let ml = mq.pop_front().unwrap_or(0) as f32 / 32768.0;
            let mr = mq.pop_front().unwrap_or(0) as f32 / 32768.0;
            [(dl + ml).clamp(-1.0, 1.0), (dr + mr).clamp(-1.0, 1.0)]
        };

        let mut st = phase.lock().unwrap();
        if out_rate == 48000 {
            for f in 0..out_frames {
                let [l, r] = pop_mixed();
                emit(f, l, r);
            }
            return;
        }
        for f in 0..out_frames {
            while st.0 >= 1.0 {
                st.1 = st.2;
                st.2 = pop_mixed();
                st.0 -= 1.0;
            }
            let t = st.0 as f32;
            let l = st.1[0] + (st.2[0] - st.1[0]) * t;
            let r = st.1[1] + (st.2[1] - st.1[1]) * t;
            emit(f, l, r);
            st.0 += step;
        }
    };

    let err_cb = move |err: cpal::StreamError| {
        *err_target.lock().unwrap() = err.to_string();
    };

    let stream = match fmt {
        SampleFormat::F32 => dev.build_output_stream(
            &cfg,
            move |data: &mut [f32], _| {
                let frames = data.len() / channels.max(1);
                fill_stereo(frames, &mut |f, l, r| {
                    let base = f * channels;
                    if channels == 1 {
                        data[base] = (l + r) * 0.5;
                    } else if channels >= 2 {
                        data[base] = l;
                        data[base + 1] = r;
                        for c in 2..channels {
                            data[base + c] = 0.0;
                        }
                    }
                });
            },
            err_cb,
            None,
        ),
        SampleFormat::I16 => dev.build_output_stream(
            &cfg,
            move |data: &mut [i16], _| {
                let frames = data.len() / channels.max(1);
                fill_stereo(frames, &mut |f, l, r| {
                    let base = f * channels;
                    if channels == 1 {
                        data[base] = (((l + r) * 0.5).clamp(-1.0, 1.0) * 32767.0) as i16;
                    } else if channels >= 2 {
                        data[base] = (l.clamp(-1.0, 1.0) * 32767.0) as i16;
                        data[base + 1] = (r.clamp(-1.0, 1.0) * 32767.0) as i16;
                        for c in 2..channels {
                            data[base + c] = 0;
                        }
                    }
                });
            },
            err_cb,
            None,
        ),
        other => return Err(format!("Unsupported output sample format: {:?}", other)),
    }
    .map_err(|e| format!("Failed opening output stream: {}", e))?;

    stream.play().map_err(|e| format!("Output play error: {}", e))?;
    Ok(stream)
}

pub fn spawn_audio_routing_supervisor(audio: Arc<SharedAudioState>, net: Arc<SharedNetState>) {
    thread::spawn(move || {
        let mut applied_gen = 0u64;
        let mut applied_cfg = AudioRoutingConfig::default();

        let mut mic_stream: Option<Stream> = None;
        let mut mic_ws_stop: Option<Arc<AtomicBool>> = None;
        let mut dc_mic_ws_stop: Option<Arc<AtomicBool>> = None;
        let mut mic_meter_stop: Option<Arc<AtomicBool>> = None;

        let mut split_in_stream: Option<Stream> = None;
        let mut hdmi_out_stream: Option<Stream> = None;
        let mut hdmi_out_dev_name = String::new();
        let mut split_ws_stop: Option<Arc<AtomicBool>> = None;
        let mut split_meter_stop: Option<Arc<AtomicBool>> = None;

        let mut dc_listen_stop: Option<Arc<AtomicBool>> = None;

        let desktop_hdmi_ring = Arc::new(Mutex::new(VecDeque::<i16>::with_capacity(8192)));
        let mic_hdmi_ring = Arc::new(Mutex::new(VecDeque::<i16>::with_capacity(8192)));

        while !net.stop_flag.load(Ordering::Relaxed) {
            if audio.refresh_requested.swap(false, Ordering::Relaxed) {
                audio.refresh_devices_on_worker();
            }
            let cur_gen = audio.cfg_gen.load(Ordering::Relaxed);
            if cur_gen != applied_gen {
                applied_gen = cur_gen;
                let cfg = audio.cfg.lock().unwrap().clone();
                let tgt_name = cfg.hdmi_target_device.trim().to_string();

                // 0. Manage shared HDMI Capture Card Output Stream (feeds Desktop Y-Splitter + Mic mix together!)
                let need_hdmi_out = !tgt_name.is_empty()
                    && (cfg.splitter_enabled || (cfg.mic_enabled && cfg.route_mic_to_hdmi));
                let loopback_name = if cfg.splitter_enabled {
                    find_output_device(&cfg.loopback_device)
                        .and_then(|d| d.name().ok())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let feedback_conflict = cfg.splitter_enabled && !tgt_name.is_empty() && tgt_name == loopback_name;

                if !need_hdmi_out || feedback_conflict || hdmi_out_dev_name != tgt_name {
                    hdmi_out_stream.take();
                    hdmi_out_dev_name.clear();
                    desktop_hdmi_ring.lock().unwrap().clear();
                    mic_hdmi_ring.lock().unwrap().clear();
                }

                let mut hdmi_out_ready = hdmi_out_stream.is_some();
                if need_hdmi_out && !feedback_conflict && hdmi_out_stream.is_none() {
                    if let Some(tgt_dev) = find_output_device(&tgt_name) {
                        let err_tmp = Arc::new(Mutex::new(String::new()));
                        match build_ring_playback_stream(
                            &tgt_dev,
                            desktop_hdmi_ring.clone(),
                            mic_hdmi_ring.clone(),
                            err_tmp,
                        ) {
                            Ok(os) => {
                                hdmi_out_stream = Some(os);
                                hdmi_out_dev_name = tgt_name.clone();
                                hdmi_out_ready = true;
                            }
                            Err(e) => {
                                *audio.splitter_error.lock().unwrap() = e;
                            }
                        }
                    } else {
                        *audio.splitter_error.lock().unwrap() = format!("Capture audio output device not found: {}", tgt_name);
                    }
                }

                // 1. Rebuild Mic stream if toggled or routing/device changed
                let want_mic = cfg.mic_enabled || cfg.send_mic_to_discord;
                let prev_want_mic = applied_cfg.mic_enabled || applied_cfg.send_mic_to_discord;
                if want_mic != prev_want_mic
                    || cfg.mic_enabled != applied_cfg.mic_enabled
                    || cfg.mic_device != applied_cfg.mic_device
                    || cfg.route_mic_to_hdmi != applied_cfg.route_mic_to_hdmi
                    || cfg.send_mic_to_ubuntu != applied_cfg.send_mic_to_ubuntu
                    || cfg.send_mic_to_discord != applied_cfg.send_mic_to_discord
                    || cfg.hdmi_target_device != applied_cfg.hdmi_target_device
                {
                    crate::diag::log("AUDIO", &format!("mic transition enabled={} hdmi={} lan={} discord={} dev={}", cfg.mic_enabled, cfg.route_mic_to_hdmi, cfg.send_mic_to_ubuntu, cfg.send_mic_to_discord, cfg.mic_device));
                    mic_stream.take();
                    mic_hdmi_ring.lock().unwrap().clear();
                    if let Some(st) = mic_ws_stop.take() {
                        st.store(true, Ordering::Relaxed);
                    }
                    if let Some(st) = dc_mic_ws_stop.take() {
                        st.store(true, Ordering::Relaxed);
                    }
                    if let Some(st) = mic_meter_stop.take() {
                        st.store(true, Ordering::Relaxed);
                    }
                    audio.mic_active.store(false, Ordering::Relaxed);
                    audio.mic_hdmi_active.store(false, Ordering::Relaxed);
                    audio.mic_ws_connected.store(false, Ordering::Relaxed);
                    audio.discord_mic_ws_connected.store(false, Ordering::Relaxed);
                    *audio.mic_rms_db.lock().unwrap() = -90.0;
                    *audio.mic_error.lock().unwrap() = String::new();

                    if want_mic {
                        if let Some(dev) = find_input_device(&cfg.mic_device) {
                            match dev.default_input_config() {
                                Ok(def) => {
                                    let fmt = def.sample_format();
                                    let scfg: StreamConfig = def.into();
                                    let ws_conn = Arc::new(AtomicBool::new(false));
                                    let ws_tx = if cfg.mic_enabled && cfg.send_mic_to_ubuntu {
                                        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(64);
                                        let ws_stop = Arc::new(AtomicBool::new(false));
                                        spawn_ws_audio_sender(
                                            net.clone(),
                                            "mic",
                                            ws_conn.clone(),
                                            rx,
                                            ws_stop.clone(),
                                        );
                                        mic_ws_stop = Some(ws_stop);
                                        Some(tx)
                                    } else {
                                        None
                                    };

                                    let dc_ws_conn = Arc::new(AtomicBool::new(false));
                                    let dc_ws_tx = if cfg.send_mic_to_discord {
                                        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(32);
                                        let ws_stop = Arc::new(AtomicBool::new(false));
                                        spawn_udp_discord_mic_sender(
                                            net.clone(),
                                            dc_ws_conn.clone(),
                                            rx,
                                            ws_stop.clone(),
                                        );
                                        dc_mic_ws_stop = Some(ws_stop);
                                        Some((tx, audio.discord_mic_muted_atomic.clone()))
                                    } else {
                                        None
                                    };

                                    let to_hdmi = cfg.mic_enabled && cfg.route_mic_to_hdmi && hdmi_out_ready;
                                    if cfg.mic_enabled && cfg.route_mic_to_hdmi && tgt_name.is_empty() && !cfg.send_mic_to_ubuntu && !cfg.send_mic_to_discord {
                                        *audio.mic_error.lock().unwrap() =
                                            "Select your Capture Card HDMI Output device below (or enable LAN Mic forwarding).".into();
                                    }
                                    let mic_ring_opt = if to_hdmi { Some(mic_hdmi_ring.clone()) } else { None };
                                    let rms_tmp = Arc::new(Mutex::new(-90.0_f32));
                                    let err_tmp = Arc::new(Mutex::new(String::new()));

                                    let gain_audio = audio.clone();
                                    let gain_fn = Arc::new(move |raw_db: f32| {
                                        if gain_audio.mic_muted_atomic.load(Ordering::Relaxed) {
                                            return 0.0;
                                        }
                                        let gate_db = gain_audio.mic_gate_db_i32.load(Ordering::Relaxed) as f32;
                                        if gate_db > -85.0 && raw_db < gate_db {
                                            return 0.0;
                                        }
                                        let base_gain = gain_audio.mic_gain_x1000.load(Ordering::Relaxed) as f32 / 1000.0;
                                        if gain_audio.mic_compressor_atomic.load(Ordering::Relaxed) && raw_db > -58.0 {
                                            // Adaptive vocal boost: brings quiet -36dB..-20dB mics smoothly up to broadcast level
                                            let target_db = -14.0_f32;
                                            let needed_db = (target_db - raw_db).clamp(0.0, 14.0);
                                            let auto_mult = 10.0_f32.powf(needed_db / 20.0);
                                            (base_gain * auto_mult).min(16.0)
                                        } else {
                                            base_gain
                                        }
                                    });

                                    match build_pcm_capture_stream(
                                        &dev,
                                        &scfg,
                                        fmt,
                                        gain_fn,
                                        rms_tmp.clone(),
                                        ws_tx,
                                        dc_ws_tx,
                                        mic_ring_opt,
                                        err_tmp.clone(),
                                    ) {
                                        Ok(stream) => {
                                            mic_stream = Some(stream);
                                            audio.mic_active.store(true, Ordering::Relaxed);
                                            audio.mic_hdmi_active.store(to_hdmi, Ordering::Relaxed);
                                            let mstop = Arc::new(AtomicBool::new(false));
                                            mic_meter_stop = Some(mstop.clone());
                                            let audio_ref = audio.clone();
                                            thread::spawn(move || {
                                                while !mstop.load(Ordering::Relaxed) {
                                                    *audio_ref.mic_rms_db.lock().unwrap() = *rms_tmp.lock().unwrap();
                                                    audio_ref.mic_ws_connected.store(ws_conn.load(Ordering::Relaxed), Ordering::Relaxed);
                                                    audio_ref.discord_mic_ws_connected.store(dc_ws_conn.load(Ordering::Relaxed), Ordering::Relaxed);
                                                    let err = err_tmp.lock().unwrap().clone();
                                                    if !err.is_empty() {
                                                        *audio_ref.mic_error.lock().unwrap() = err;
                                                    }
                                                    thread::sleep(Duration::from_millis(60));
                                                }
                                            });
                                        }
                                        Err(e) => *audio.mic_error.lock().unwrap() = e,
                                    }
                                }
                                Err(e) => *audio.mic_error.lock().unwrap() = format!("Mic config error: {}", e),
                            }
                        } else {
                            *audio.mic_error.lock().unwrap() = "No Windows microphone device found".into();
                        }
                    }
                }

                // 2. Rebuild Desktop Audio Y-Splitter if toggled or devices changed
                if cfg.splitter_enabled != applied_cfg.splitter_enabled
                    || cfg.loopback_device != applied_cfg.loopback_device
                    || cfg.hdmi_target_device != applied_cfg.hdmi_target_device
                    || cfg.send_desktop_to_ubuntu != applied_cfg.send_desktop_to_ubuntu
                {
                    crate::diag::log("AUDIO", &format!("splitter transition enabled={} src={} tgt={}", cfg.splitter_enabled, cfg.loopback_device, cfg.hdmi_target_device));
                    split_in_stream.take();
                    desktop_hdmi_ring.lock().unwrap().clear();
                    if let Some(st) = split_ws_stop.take() {
                        st.store(true, Ordering::Relaxed);
                    }
                    if let Some(st) = split_meter_stop.take() {
                        st.store(true, Ordering::Relaxed);
                    }
                    audio.splitter_active.store(false, Ordering::Relaxed);
                    audio.desktop_ws_connected.store(false, Ordering::Relaxed);
                    *audio.desktop_rms_db.lock().unwrap() = -90.0;
                    if !feedback_conflict {
                        *audio.splitter_error.lock().unwrap() = String::new();
                    }

                    if cfg.splitter_enabled {
                        if let Some(src_dev) = find_output_device(&cfg.loopback_device) {
                            if feedback_conflict {
                                *audio.splitter_error.lock().unwrap() =
                                    "Capture Card output cannot be the same device you listen on (would feedback)".into();
                            } else {
                                let def_cfg = src_dev.default_output_config().or_else(|_| src_dev.default_input_config());
                                match def_cfg {
                                    Ok(def) => {
                                        let fmt = def.sample_format();
                                        let scfg: StreamConfig = def.into();
                                        let err_tmp = Arc::new(Mutex::new(String::new()));
                                        let local_ring = if !tgt_name.is_empty() && hdmi_out_ready {
                                            Some(desktop_hdmi_ring.clone())
                                        } else {
                                            None
                                        };
                                        let ws_tx = if cfg.send_desktop_to_ubuntu {
                                            let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(64);
                                            let ws_stop = Arc::new(AtomicBool::new(false));
                                            let ws_conn = Arc::new(AtomicBool::new(false));
                                            spawn_ws_audio_sender(net.clone(), "desktop", ws_conn.clone(), rx, ws_stop.clone());
                                            split_ws_stop = Some(ws_stop.clone());
                                            let a_ref = audio.clone();
                                            let c_ref = ws_conn;
                                            let s_ref = ws_stop;
                                            thread::spawn(move || {
                                                while !s_ref.load(Ordering::Relaxed) {
                                                    a_ref.desktop_ws_connected.store(c_ref.load(Ordering::Relaxed), Ordering::Relaxed);
                                                    thread::sleep(Duration::from_millis(100));
                                                }
                                            });
                                            Some(tx)
                                        } else {
                                            None
                                        };

                                        let gain_audio = audio.clone();
                                        let gain_fn = Arc::new(move |_raw_db: f32| {
                                            gain_audio.splitter_gain_x1000.load(Ordering::Relaxed) as f32 / 1000.0
                                        });
                                        let rms_tmp = Arc::new(Mutex::new(-90.0_f32));

                                        match build_pcm_capture_stream(
                                            &src_dev,
                                            &scfg,
                                            fmt,
                                            gain_fn,
                                            rms_tmp.clone(),
                                            ws_tx,
                                            None,
                                            local_ring,
                                            err_tmp.clone(),
                                        ) {
                                            Ok(is) => {
                                                split_in_stream = Some(is);
                                                audio.splitter_active.store(true, Ordering::Relaxed);
                                                let mstop = Arc::new(AtomicBool::new(false));
                                                split_meter_stop = Some(mstop.clone());
                                                let a_ref = audio.clone();
                                                thread::spawn(move || {
                                                    while !mstop.load(Ordering::Relaxed) {
                                                        *a_ref.desktop_rms_db.lock().unwrap() = *rms_tmp.lock().unwrap();
                                                        let err = err_tmp.lock().unwrap().clone();
                                                        if !err.is_empty() {
                                                            *a_ref.splitter_error.lock().unwrap() = err;
                                                        }
                                                        thread::sleep(Duration::from_millis(60));
                                                    }
                                                });
                                            }
                                            Err(e) => {
                                                *audio.splitter_error.lock().unwrap() = e;
                                            }
                                        }
                                    }
                                    Err(e) => *audio.splitter_error.lock().unwrap() = format!("Loopback config error: {}", e),
                                }
                            }
                        } else {
                            *audio.splitter_error.lock().unwrap() = "No Windows output device found for loopback".into();
                        }
                    }
                }

                // 3. Rebuild Discord -> Windows Headphones LAN Voice Player if toggled or output device changed
                if cfg.discord_listen_enabled != applied_cfg.discord_listen_enabled
                    || cfg.discord_listen_device != applied_cfg.discord_listen_device
                    || dc_listen_stop.is_none() && cfg.discord_listen_enabled
                {
                    if let Some(st) = dc_listen_stop.take() {
                        st.store(true, Ordering::Relaxed);
                    }
                    audio.discord_listen_active.store(false, Ordering::Relaxed);
                    audio.discord_listen_ws_connected.store(false, Ordering::Relaxed);
                    *audio.discord_listen_rms_db.lock().unwrap() = -90.0;
                    *audio.discord_listen_error.lock().unwrap() = String::new();

                    if cfg.discord_listen_enabled {
                        let stop_f = Arc::new(AtomicBool::new(false));
                        dc_listen_stop = Some(stop_f.clone());
                        spawn_udp_discord_receiver(
                            net.clone(),
                            audio.clone(),
                            cfg.discord_listen_device.clone(),
                            stop_f,
                        );
                    }
                }

                applied_cfg = cfg;
            }
            thread::sleep(Duration::from_millis(120));
        }
    });
}

fn extract_server_host(net: &SharedNetState) -> Option<String> {
    let raw = net.raw_addr();
    let trimmed = raw
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or("")
        .trim();
    if trimmed.is_empty() {
        return None;
    }
    // Strip :port (handles IPv4/hostnames)
    let host = trimmed.split(':').next().unwrap_or("").trim();
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

/// Direct 5 ms unfragmented UDP Mic sender (`Windows Mic -> Ubuntu Discord UDP :8099`).
/// Eliminates TCP/WebSocket/uvicorn buffering so Mic -> Discord latency stays ~30–45 ms.
fn spawn_udp_discord_mic_sender(
    net: Arc<SharedNetState>,
    connected_flag: Arc<AtomicBool>,
    rx: mpsc::Receiver<Vec<u8>>,
    stop_flag: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
            return;
        };
        let _ = sock.set_nonblocking(true);

        let mut seq: u32 = 0;
        let mut batch = Vec::<u8>::with_capacity(4096);
        let mut ack_buf = [0u8; 32];
        let mut last_ack = Instant::now() - Duration::from_secs(10);

        while !stop_flag.load(Ordering::Relaxed) && !net.stop_flag.load(Ordering::Relaxed) {
            let Some(host) = extract_server_host(&net) else {
                connected_flag.store(false, Ordering::Relaxed);
                thread::sleep(Duration::from_millis(250));
                continue;
            };
            let target = format!("{}:8099", host);

            match rx.recv_timeout(Duration::from_millis(15)) {
                Ok(chunk) => {
                    batch.extend_from_slice(&chunk);
                    // Drain any immediately queued chunks without ever exceeding 20ms backlog
                    while let Ok(more) = rx.try_recv() {
                        batch.extend_from_slice(&more);
                        if batch.len() > 3840 {
                            let drop_n = batch.len() - 1920;
                            let aligned = drop_n - (drop_n % 4);
                            batch.drain(..aligned);
                        }
                    }

                    // Send 5ms unfragmented frames (960 bytes PCM + 8-byte header = 968 bytes)
                    let mut pos = 0usize;
                    while pos + 960 <= batch.len() {
                        let mut pkt = [0u8; 968];
                        pkt[0..4].copy_from_slice(b"FLMC");
                        pkt[4..8].copy_from_slice(&seq.to_le_bytes());
                        pkt[8..968].copy_from_slice(&batch[pos..pos + 960]);
                        let _ = sock.send_to(&pkt, &target);
                        seq = seq.wrapping_add(1);
                        pos += 960;
                    }
                    if pos > 0 {
                        batch.drain(..pos);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }

            // Poll non-blocking ACKs from server to drive UI green dot
            while let Ok((n, _)) = sock.recv_from(&mut ack_buf) {
                if n >= 6 && &ack_buf[..6] == b"FLMACK" {
                    last_ack = Instant::now();
                }
            }
            connected_flag.store(last_ack.elapsed() < Duration::from_secs(3), Ordering::Relaxed);
        }
        connected_flag.store(false, Ordering::Relaxed);
    });
}

/// Direct 5 ms unfragmented UDP Discord Voice receiver (`Ubuntu Discord UDP :8098 -> Windows Headphones`)
/// feeding `PlayerAudioSink`'s adaptive VoIP jitter buffer (zero flicker, zero clicks, ~30–40 ms latency).
fn spawn_udp_discord_receiver(
    net: Arc<SharedNetState>,
    audio: Arc<SharedAudioState>,
    device_name: String,
    stop_flag: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        while !stop_flag.load(Ordering::Relaxed) && !net.stop_flag.load(Ordering::Relaxed) {
            let Some(host) = extract_server_host(&net) else {
                audio.discord_listen_ws_connected.store(false, Ordering::Relaxed);
                audio.discord_listen_active.store(false, Ordering::Relaxed);
                thread::sleep(Duration::from_millis(400));
                continue;
            };

            let sink = match PlayerAudioSink::open_named(&device_name) {
                Ok(s) => {
                    *audio.discord_listen_error.lock().unwrap() = String::new();
                    s
                }
                Err(e) => {
                    *audio.discord_listen_error.lock().unwrap() = e;
                    audio.discord_listen_active.store(false, Ordering::Relaxed);
                    thread::sleep(Duration::from_millis(1200));
                    continue;
                }
            };

            let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
                thread::sleep(Duration::from_millis(1000));
                continue;
            };
            let _ = sock.set_read_timeout(Some(Duration::from_millis(20)));

            let target = format!("{}:8098", host);
            let _ = sock.send_to(b"FLSUB", &target);
            let mut last_sub = Instant::now();
            let mut last_pkt = Instant::now() - Duration::from_secs(10);
            let mut buf = [0u8; 2048];
            let mut active_host = host;

            audio.discord_listen_active.store(true, Ordering::Relaxed);

            while !stop_flag.load(Ordering::Relaxed) && !net.stop_flag.load(Ordering::Relaxed) {
                // Reconnect if user changed server IP
                if let Some(cur_h) = extract_server_host(&net) {
                    if cur_h != active_host {
                        active_host = cur_h;
                        break;
                    }
                } else {
                    break;
                }

                let gain_pct = (audio.discord_listen_gain_x1000.load(Ordering::Relaxed) / 10).min(250);
                let muted = audio.discord_listen_muted_atomic.load(Ordering::Relaxed);
                sink.volume_pct.store(gain_pct, Ordering::Relaxed);
                sink.paused.store(muted, Ordering::Relaxed);

                if last_sub.elapsed() >= Duration::from_millis(1200) {
                    let _ = sock.send_to(b"FLSUB", &target);
                    last_sub = Instant::now();
                }

                match sock.recv_from(&mut buf) {
                    Ok((n, _)) => {
                        if n >= 5 && &buf[..5] == b"FLACK" {
                            last_pkt = Instant::now();
                            audio.discord_listen_ws_connected.store(true, Ordering::Relaxed);
                        } else if n > 8 && &buf[..4] == b"FLAU" {
                            last_pkt = Instant::now();
                            audio.discord_listen_ws_connected.store(true, Ordering::Relaxed);
                            let pcm = &buf[8..n];

                            // Compute RMS for UI meter
                            let mut sum_sq = 0.0_f64;
                            let mut cnt = 0usize;
                            for pair in pcm.chunks_exact(2) {
                                let s = i16::from_le_bytes([pair[0], pair[1]]) as f64 / 32768.0;
                                sum_sq += s * s;
                                cnt += 1;
                            }
                            let db = if muted || cnt == 0 {
                                -90.0
                            } else {
                                let rms = (sum_sq / cnt as f64).sqrt();
                                if rms <= 1e-6 { -90.0 } else { (20.0 * rms.log10() as f32).clamp(-90.0, 0.0) }
                            };
                            *audio.discord_listen_rms_db.lock().unwrap() = db;

                            if !muted {
                                sink.push_pcm_bytes(pcm);
                                // Safety cap at 120ms (11520 i16 samples); normal drift is handled smoothly by adaptive resampling!
                                let mut q = sink.ring.lock().unwrap();
                                if q.len() > 11520 {
                                    let drop_n = q.len() - 3840;
                                    let aligned = drop_n - (drop_n % 2);
                                    for _ in 0..aligned {
                                        q.pop_front();
                                    }
                                }
                            } else {
                                sink.clear();
                            }
                        }
                    }
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            || e.kind() == std::io::ErrorKind::TimedOut =>
                    {
                        if last_pkt.elapsed() > Duration::from_secs(3) {
                            audio.discord_listen_ws_connected.store(false, Ordering::Relaxed);
                            *audio.discord_listen_rms_db.lock().unwrap() = -90.0;
                        }
                    }
                    Err(_) => break,
                }
            }

            let _ = sock.send_to(b"FLBYE", &target);
            audio.discord_listen_ws_connected.store(false, Ordering::Relaxed);
            audio.discord_listen_active.store(false, Ordering::Relaxed);
            *audio.discord_listen_rms_db.lock().unwrap() = -90.0;
        }
    });
}

/// Lightweight real-time 48kHz stereo S16LE playback engine with adaptive VoIP jitter buffer
/// & click-free fade-in/out for crystal-clear Discord Voice on Windows headphones.
pub struct PlayerAudioSink {
    pub ring: Arc<Mutex<VecDeque<i16>>>,
    pub paused: Arc<AtomicBool>,
    pub volume_pct: Arc<AtomicU32>, // 100 = 1.0x
    pub played_frames: Arc<AtomicU64>,
    _stream: Option<Stream>,
}

struct JitterState {
    phase: f64,
    prev: [f32; 2],
    curr: [f32; 2],
    primed: bool,
    fade: f32, // 0.0 -> 1.0 smooth ramp on start/recovery to prevent clicks/flickers
    last_out: [f32; 2],
}

impl PlayerAudioSink {
    pub fn open_named(device_name: &str) -> Result<Self, String> {
        let dev = find_output_device(device_name)
            .ok_or_else(|| "No playback output device found".to_string())?;
        let def = dev
            .default_output_config()
            .map_err(|e| format!("Output config error: {}", e))?;
        let fmt = def.sample_format();
        let cfg: StreamConfig = def.into();
        let out_rate = cfg.sample_rate.0.max(8000);
        let channels = cfg.channels as usize;

        let ring = Arc::new(Mutex::new(VecDeque::<i16>::with_capacity(48000)));
        let paused = Arc::new(AtomicBool::new(false));
        let volume_pct = Arc::new(AtomicU32::new(100));
        let played_frames = Arc::new(AtomicU64::new(0));

        let ring_c = ring.clone();
        let paused_c = paused.clone();
        let vol_c = volume_pct.clone();
        let frames_c = played_frames.clone();
        let state = Arc::new(Mutex::new(JitterState {
            phase: 0.0,
            prev: [0.0, 0.0],
            curr: [0.0, 0.0],
            primed: false,
            fade: 0.0,
            last_out: [0.0, 0.0],
        }));
        let base_step = 48000.0_f64 / out_rate as f64;

        let fill = move |out_frames: usize, emit: &mut dyn FnMut(usize, f32, f32)| {
            if paused_c.load(Ordering::Relaxed) {
                let mut st = state.lock().unwrap();
                st.primed = false;
                st.fade = 0.0;
                st.last_out = [0.0, 0.0];
                for f in 0..out_frames {
                    emit(f, 0.0, 0.0);
                }
                return;
            }
            let gain = vol_c.load(Ordering::Relaxed) as f32 / 100.0;
            let mut q = ring_c.lock().unwrap();
            let mut st = state.lock().unwrap();
            let mut consumed_src_frames = 0u64;

            // Adaptive VoIP pre-buffer: cushion 30ms (2880 i16 samples = 1440 stereo frames) before starting
            if !st.primed {
                if q.len() >= 2880 {
                    st.primed = true;
                    st.fade = 0.0;
                    st.phase = 0.0;
                    if q.len() >= 2 {
                        let l = q.pop_front().unwrap() as f32 / 32768.0;
                        let r = q.pop_front().unwrap() as f32 / 32768.0;
                        st.prev = [l, r];
                        st.curr = [l, r];
                        consumed_src_frames += 1;
                    }
                } else {
                    for f in 0..out_frames {
                        st.last_out[0] *= 0.94;
                        st.last_out[1] *= 0.94;
                        emit(f, st.last_out[0], st.last_out[1]);
                    }
                    return;
                }
            }

            // Smooth adaptive clock-drift rate control (keeps buffer locked around 30ms with ZERO clicks!)
            let q_len = q.len();
            let rate_mult = if q_len > 5760 {
                1.022 // >60ms queued: gently catch up
            } else if q_len > 4320 {
                1.010 // >45ms queued: slightly catch up
            } else if q_len < 1440 {
                0.985 // <15ms queued: slightly slow down to absorb jitter without starving!
            } else {
                1.000
            };
            let step = base_step * rate_mult;

            for f in 0..out_frames {
                let mut underrun = false;
                while st.phase >= 1.0 {
                    st.prev = st.curr;
                    if q.len() >= 2 {
                        let nl = q.pop_front().unwrap() as f32 / 32768.0;
                        let nr = q.pop_front().unwrap() as f32 / 32768.0;
                        consumed_src_frames += 1;
                        st.curr = [nl, nr];
                    } else {
                        underrun = true;
                        break;
                    }
                    st.phase -= 1.0;
                }
                if underrun {
                    // Click-free smooth decay + re-cushion 25ms cleanly
                    st.primed = false;
                    st.fade = 0.0;
                    st.last_out[0] *= 0.94;
                    st.last_out[1] *= 0.94;
                    emit(f, st.last_out[0], st.last_out[1]);
                    continue;
                }

                let t = st.phase as f32;
                st.fade = (st.fade + (1.0 / 192.0)).min(1.0);
                let l = (st.prev[0] + (st.curr[0] - st.prev[0]) * t) * gain * st.fade;
                let r = (st.prev[1] + (st.curr[1] - st.prev[1]) * t) * gain * st.fade;
                st.last_out = [l, r];
                emit(f, l, r);
                st.phase += step;
            }
            if consumed_src_frames > 0 {
                frames_c.fetch_add(consumed_src_frames, Ordering::Relaxed);
            }
        };

        let err_cb = |e: cpal::StreamError| {
            let _ = e;
        };

        let stream = match fmt {
            SampleFormat::F32 => dev.build_output_stream(
                &cfg,
                move |data: &mut [f32], _| {
                    let frames = data.len() / channels.max(1);
                    fill(frames, &mut |f, l, r| {
                        let b = f * channels;
                        if channels == 1 {
                            data[b] = (l + r) * 0.5;
                        } else if channels >= 2 {
                            data[b] = l;
                            data[b + 1] = r;
                            for c in 2..channels {
                                data[b + c] = 0.0;
                            }
                        }
                    });
                },
                err_cb,
                None,
            ),
            SampleFormat::I16 => dev.build_output_stream(
                &cfg,
                move |data: &mut [i16], _| {
                    let frames = data.len() / channels.max(1);
                    fill(frames, &mut |f, l, r| {
                        let b = f * channels;
                        if channels == 1 {
                            data[b] = (((l + r) * 0.5).clamp(-1.0, 1.0) * 32767.0) as i16;
                        } else if channels >= 2 {
                            data[b] = (l.clamp(-1.0, 1.0) * 32767.0) as i16;
                            data[b + 1] = (r.clamp(-1.0, 1.0) * 32767.0) as i16;
                            for c in 2..channels {
                                data[b + c] = 0;
                            }
                        }
                    });
                },
                err_cb,
                None,
            ),
            other => return Err(format!("Unsupported playback format: {:?}", other)),
        }
        .map_err(|e| format!("Failed opening playback device: {}", e))?;

        stream.play().map_err(|e| format!("Player play failed: {}", e))?;

        Ok(Self {
            ring,
            paused,
            volume_pct,
            played_frames,
            _stream: Some(stream),
        })
    }

    pub fn push_pcm_bytes(&self, bytes: &[u8]) {
        let mut q = self.ring.lock().unwrap();
        for pair in bytes.chunks_exact(2) {
            q.push_back(i16::from_le_bytes([pair[0], pair[1]]));
        }
    }

    pub fn buffered_frames(&self) -> usize {
        self.ring.lock().unwrap().len() / 2
    }

    pub fn clear(&self) {
        self.ring.lock().unwrap().clear();
        self.played_frames.store(0, Ordering::Relaxed);
    }
}
