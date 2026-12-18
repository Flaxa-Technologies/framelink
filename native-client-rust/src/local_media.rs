use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::client::SharedNetState;

#[derive(Clone)]
pub struct DownloadJobState {
    pub active: bool,
    pub filename: String,
    pub dest_path: String,
    pub bytes_done: u64,
    pub total_bytes: u64,
    pub speed_mbps: f64,
    pub retries: u32,
    pub status_msg: String,
    pub error: Option<String>,
    pub last_completed_path: Option<String>,
}

impl Default for DownloadJobState {
    fn default() -> Self {
        Self {
            active: false,
            filename: String::new(),
            dest_path: String::new(),
            bytes_done: 0,
            total_bytes: 0,
            speed_mbps: 0.0,
            retries: 0,
            status_msg: String::new(),
            error: None,
            last_completed_path: None,
        }
    }
}

#[derive(Clone)]
pub struct CompressJobState {
    pub active: bool,
    pub source_path: String,
    pub output_path: String,
    pub encoder: String,
    pub progress_pct: f64,
    pub speed: String,
    pub status_msg: String,
    pub error: Option<String>,
    pub source_size_bytes: u64,
    pub output_size_bytes: u64,
    pub last_completed_source: Option<String>,
    pub last_completed_output: Option<String>,
    pub last_saved_pct: f64,
}

impl Default for CompressJobState {
    fn default() -> Self {
        Self {
            active: false,
            source_path: String::new(),
            output_path: String::new(),
            encoder: "auto".into(),
            progress_pct: 0.0,
            speed: String::new(),
            status_msg: String::new(),
            error: None,
            source_size_bytes: 0,
            output_size_bytes: 0,
            last_completed_source: None,
            last_completed_output: None,
            last_saved_pct: 0.0,
        }
    }
}

pub struct LocalMediaState {
    pub download_dir: Mutex<String>,
    pub ffmpeg_path: Mutex<Option<String>>,
    pub available_encoders: Mutex<Vec<String>>,
    pub installing_ffmpeg: AtomicBool,
    pub ffmpeg_install_msg: Mutex<String>,
    pub download: Mutex<DownloadJobState>,
    pub download_cancel: Arc<AtomicBool>,
    pub compress: Mutex<CompressJobState>,
    pub compress_cancel: Arc<AtomicBool>,
}

fn default_download_dir() -> String {
    let base = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let dir = base.join("Videos").join("FrameLink");
    let _ = std::fs::create_dir_all(&dir);
    dir.to_string_lossy().to_string()
}

fn local_ffmpeg_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("FrameLink").join("ffmpeg")
}

fn hide_win_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

pub fn locate_ffmpeg() -> Option<String> {
    let local_bin = local_ffmpeg_dir().join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" });
    if local_bin.exists() {
        return Some(local_bin.to_string_lossy().to_string());
    }
    let bin = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let mut cmd = Command::new(bin);
    cmd.arg("-version").stdout(Stdio::null()).stderr(Stdio::null());
    hide_win_console(&mut cmd);
    if cmd.status().map(|s| s.success()).unwrap_or(false) {
        return Some(bin.to_string());
    }
    None
}

fn probe_encoders(ffmpeg: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-encoders"]);
    hide_win_console(&mut cmd);
    if let Ok(out) = cmd.output() {
        let txt = String::from_utf8_lossy(&out.stdout);
        for cand in ["h264_nvenc", "h264_amf", "h264_qsv", "libx264"] {
            if txt.contains(cand) {
                if cand == "libx264" {
                    found.push(cand.to_string());
                } else {
                    // Quick 1-frame hardware smoke test so we only offer GPUs actually present!
                    let mut test = Command::new(ffmpeg);
                    test.args([
                        "-hide_banner",
                        "-loglevel",
                        "error",
                        "-f",
                        "lavfi",
                        "-i",
                        "color=black:s=256x256:r=30:d=0.1",
                        "-frames:v",
                        "1",
                        "-c:v",
                        cand,
                        "-f",
                        "null",
                        "-",
                    ])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                    hide_win_console(&mut test);
                    if test.status().map(|s| s.success()).unwrap_or(false) {
                        found.push(cand.to_string());
                    }
                }
            }
        }
    }
    if found.is_empty() {
        found.push("libx264".into());
    }
    found
}

fn probe_duration_secs(ffmpeg: &str, input: &Path) -> f64 {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-i"]).arg(input);
    hide_win_console(&mut cmd);
    if let Ok(out) = cmd.output() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        for line in stderr.lines() {
            if let Some(pos) = line.find("Duration:") {
                let rest = line[pos + 9..].trim();
                if let Some(ts) = rest.split(',').next() {
                    let parts: Vec<&str> = ts.trim().split(':').collect();
                    if parts.len() == 3 {
                        let h: f64 = parts[0].parse().unwrap_or(0.0);
                        let m: f64 = parts[1].parse().unwrap_or(0.0);
                        let s: f64 = parts[2].parse().unwrap_or(0.0);
                        let total = h * 3600.0 + m * 60.0 + s;
                        if total > 0.1 {
                            return total;
                        }
                    }
                }
            }
        }
    }
    0.0
}

impl LocalMediaState {
    pub fn new() -> Arc<Self> {
        let st = Arc::new(Self {
            download_dir: Mutex::new(default_download_dir()),
            ffmpeg_path: Mutex::new(None),
            available_encoders: Mutex::new(Vec::new()),
            installing_ffmpeg: AtomicBool::new(false),
            ffmpeg_install_msg: Mutex::new(String::new()),
            download: Mutex::new(DownloadJobState::default()),
            download_cancel: Arc::new(AtomicBool::new(false)),
            compress: Mutex::new(CompressJobState::default()),
            compress_cancel: Arc::new(AtomicBool::new(false)),
        });
        let st_bg = st.clone();
        thread::spawn(move || {
            st_bg.refresh_ffmpeg();
        });
        st
    }

    pub fn refresh_ffmpeg(&self) {
        let ff = locate_ffmpeg();
        let encs = ff.as_deref().map(probe_encoders).unwrap_or_default();
        *self.ffmpeg_path.lock().unwrap() = ff;
        *self.available_encoders.lock().unwrap() = encs;
    }

    pub fn to_json(&self) -> Value {
        let dl = self.download.lock().unwrap().clone();
        let cp = self.compress.lock().unwrap().clone();
        json!({
            "download_dir": self.download_dir.lock().unwrap().clone(),
            "ffmpeg_available": self.ffmpeg_path.lock().unwrap().is_some(),
            "available_encoders": self.available_encoders.lock().unwrap().clone(),
            "installing_ffmpeg": self.installing_ffmpeg.load(Ordering::Relaxed),
            "ffmpeg_install_msg": self.ffmpeg_install_msg.lock().unwrap().clone(),
            "download": {
                "active": dl.active,
                "filename": dl.filename,
                "dest_path": dl.dest_path,
                "bytes_done": dl.bytes_done,
                "total_bytes": dl.total_bytes,
                "speed_mbps": dl.speed_mbps,
                "retries": dl.retries,
                "status_msg": dl.status_msg,
                "error": dl.error,
                "last_completed_path": dl.last_completed_path,
            },
            "compress": {
                "active": cp.active,
                "source_path": cp.source_path,
                "output_path": cp.output_path,
                "encoder": cp.encoder,
                "progress_pct": cp.progress_pct,
                "speed": cp.speed,
                "status_msg": cp.status_msg,
                "error": cp.error,
                "source_size_bytes": cp.source_size_bytes,
                "output_size_bytes": cp.output_size_bytes,
                "last_completed_source": cp.last_completed_source,
                "last_completed_output": cp.last_completed_output,
                "last_saved_pct": cp.last_saved_pct,
            }
        })
    }
}

pub fn spawn_resumable_download(
    media: Arc<LocalMediaState>,
    net: Arc<SharedNetState>,
    filename: String,
    auto_compress: bool,
    encoder: String,
    crf: u32,
    container: String,
    delete_raw_after: bool,
) {
    {
        let mut g = media.download.lock().unwrap();
        if g.active {
            return;
        }
        let dir = PathBuf::from(media.download_dir.lock().unwrap().clone());
        let _ = std::fs::create_dir_all(&dir);
        let dest = dir.join(&filename);
        media.download_cancel.store(false, Ordering::Relaxed);
        *g = DownloadJobState {
            active: true,
            filename: filename.clone(),
            dest_path: dest.to_string_lossy().to_string(),
            bytes_done: 0,
            total_bytes: 0,
            speed_mbps: 0.0,
            retries: 0,
            status_msg: format!("Starting resumable download of {}...", filename),
            error: None,
            last_completed_path: g.last_completed_path.clone(),
        };
    }

    thread::spawn(move || {
        let base = net.base_url();
        let dest = PathBuf::from(media.download.lock().unwrap().dest_path.clone());
        let part = PathBuf::from(format!("{}.part", dest.to_string_lossy()));
        let url = format!("{}/api/recordings/{}/download", base, url_encode_segment(&filename));

        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(45))
            .build();

        let mut offset = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        let mut total_bytes: u64 = 0;
        let mut retries: u32 = 0;
        let max_retries: u32 = 25;

        let res: Result<PathBuf, String> = loop {
            if media.download_cancel.load(Ordering::Relaxed) {
                break Err("Download cancelled".into());
            }

            let mut req = agent.get(&url);
            if offset > 0 {
                req = req.set("Range", &format!("bytes={}-", offset));
            }

            match req.call() {
                Ok(resp) => {
                    let status = resp.status();
                    if status == 206 {
                        if let Some(cr) = resp.header("Content-Range") {
                            if let Some(tot_s) = cr.rsplit('/').next() {
                                if let Ok(t) = tot_s.parse::<u64>() {
                                    total_bytes = t;
                                }
                            }
                        }
                    } else if status == 200 {
                        // Server sent full file from byte 0
                        offset = 0;
                        if let Some(cl) = resp.header("Content-Length") {
                            if let Ok(t) = cl.parse::<u64>() {
                                total_bytes = t;
                            }
                        }
                    } else if status == 416 && total_bytes > 0 && offset >= total_bytes {
                        let _ = std::fs::rename(&part, &dest);
                        break Ok(dest.clone());
                    }

                    {
                        let mut g = media.download.lock().unwrap();
                        g.total_bytes = total_bytes;
                        g.bytes_done = offset;
                        g.status_msg = format!("Downloading {}...", filename);
                    }

                    let mut file = match OpenOptions::new().create(true).write(true).open(&part) {
                        Ok(f) => f,
                        Err(e) => break Err(format!("Cannot open file {}: {}", part.display(), e)),
                    };
                    if offset == 0 {
                        let _ = file.set_len(0);
                    } else {
                        use std::io::Seek;
                        let _ = file.seek(std::io::SeekFrom::Start(offset));
                    }

                    let mut reader = resp.into_reader();
                    let mut buf = vec![0u8; 256 * 1024];
                    let mut win_bytes: u64 = 0;
                    let mut win_t = Instant::now();
                    let mut io_err: Option<String> = None;

                    loop {
                        if media.download_cancel.load(Ordering::Relaxed) {
                            io_err = Some("Download cancelled".into());
                            break;
                        }
                        match reader.read(&mut buf) {
                            Ok(0) => break,
                            Ok(n) => {
                                if let Err(e) = file.write_all(&buf[..n]) {
                                    io_err = Some(format!("Disk write error: {}", e));
                                    break;
                                }
                                offset += n as u64;
                                win_bytes += n as u64;
                                let elapsed = win_t.elapsed().as_secs_f64();
                                if elapsed >= 0.35 {
                                    let mbps = (win_bytes as f64 / (1024.0 * 1024.0)) / elapsed;
                                    if let Ok(mut g) = media.download.lock() {
                                        g.bytes_done = offset;
                                        g.speed_mbps = mbps;
                                    }
                                    win_bytes = 0;
                                    win_t = Instant::now();
                                }
                            }
                            Err(e) => {
                                io_err = Some(format!("Network stream interrupted: {}", e));
                                break;
                            }
                        }
                    }
                    let _ = file.flush();
                    drop(file);

                    if media.download_cancel.load(Ordering::Relaxed) {
                        break Err("Download cancelled".into());
                    }

                    if io_err.is_none() && (total_bytes == 0 || offset >= total_bytes) {
                        if dest.exists() {
                            let _ = std::fs::remove_file(&dest);
                        }
                        match std::fs::rename(&part, &dest) {
                            Ok(_) => break Ok(dest.clone()),
                            Err(e) => break Err(format!("Failed finalizing file: {}", e)),
                        }
                    }

                    retries += 1;
                    if retries > max_retries {
                        break Err(io_err.unwrap_or_else(|| "Download interrupted after max retries".into()));
                    }
                    {
                        let mut g = media.download.lock().unwrap();
                        g.retries = retries;
                        g.bytes_done = offset;
                        g.status_msg = format!(
                            "Resuming {} from {:.1} MB (attempt {}/{})...",
                            filename,
                            offset as f64 / (1024.0 * 1024.0),
                            retries,
                            max_retries
                        );
                    }
                    thread::sleep(Duration::from_secs(2));
                }
                Err(e) => {
                    retries += 1;
                    if retries > max_retries {
                        break Err(format!("Download failed: {}", e));
                    }
                    {
                        let mut g = media.download.lock().unwrap();
                        g.retries = retries;
                        g.status_msg = format!("Reconnecting to Ubuntu ({}/{})...", retries, max_retries);
                    }
                    thread::sleep(Duration::from_secs(2));
                }
            }
        };

        match res {
            Ok(saved) => {
                let saved_s = saved.to_string_lossy().to_string();
                {
                    let mut g = media.download.lock().unwrap();
                    g.active = false;
                    g.bytes_done = offset;
                    if g.total_bytes == 0 {
                        g.total_bytes = offset;
                    }
                    g.status_msg = format!("Downloaded to {}", saved_s);
                    g.last_completed_path = Some(saved_s.clone());
                }
                if auto_compress {
                    spawn_local_compress(media.clone(), saved_s, encoder, crf, container, delete_raw_after);
                }
            }
            Err(err) => {
                let mut g = media.download.lock().unwrap();
                g.active = false;
                g.error = Some(err);
            }
        }
    });
}

pub fn spawn_local_compress(
    media: Arc<LocalMediaState>,
    source_path: String,
    encoder: String,
    crf: u32,
    container: String,
    delete_raw_after: bool,
) {
    let ffmpeg = match media.ffmpeg_path.lock().unwrap().clone() {
        Some(f) => f,
        None => {
            let mut g = media.compress.lock().unwrap();
            g.error = Some("FFmpeg not found on Windows yet. Click 'Auto-Install FFmpeg' first.".into());
            return;
        }
    };

    let src = PathBuf::from(&source_path);
    if !src.exists() {
        let mut g = media.compress.lock().unwrap();
        g.error = Some(format!("File not found: {}", source_path));
        return;
    }

    let chosen_enc = if encoder == "auto" {
        media
            .available_encoders
            .lock()
            .unwrap()
            .first()
            .cloned()
            .unwrap_or_else(|| "libx264".into())
    } else {
        encoder
    };

    let ext = if container.eq_ignore_ascii_case("mkv") { "mkv" } else { "mp4" };
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let parent = src.parent().unwrap_or_else(|| Path::new("."));
    let out_path = parent.join(format!("{}_compressed.{}", stem, ext));
    let src_sz = std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0);

    {
        let mut g = media.compress.lock().unwrap();
        if g.active {
            return;
        }
        media.compress_cancel.store(false, Ordering::Relaxed);
        *g = CompressJobState {
            active: true,
            source_path: source_path.clone(),
            output_path: out_path.to_string_lossy().to_string(),
            encoder: chosen_enc.clone(),
            progress_pct: 0.0,
            speed: String::new(),
            status_msg: format!("Compressing on Windows ({})...", chosen_enc),
            error: None,
            source_size_bytes: src_sz,
            output_size_bytes: 0,
            last_completed_source: g.last_completed_source.clone(),
            last_completed_output: g.last_completed_output.clone(),
            last_saved_pct: g.last_saved_pct,
        };
    }

    thread::spawn(move || {
        let duration = probe_duration_secs(&ffmpeg, &src);
        let cq = crf.clamp(14, 34).to_string();

        let mut args: Vec<String> = vec![
            "-y".into(),
            "-hide_banner".into(),
            "-loglevel".into(),
            "error".into(),
            "-i".into(),
            source_path.clone(),
            "-map".into(),
            "0:v:0".into(),
            "-map".into(),
            "0:a:0?".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
        ];

        match chosen_enc.as_str() {
            "h264_nvenc" => {
                args.extend([
                    "-c:v".into(), "h264_nvenc".into(),
                    "-preset".into(), "p4".into(),
                    "-rc".into(), "vbr".into(),
                    "-cq".into(), cq,
                    "-b:v".into(), "0".into(),
                ]);
            }
            "h264_amf" => {
                args.extend([
                    "-c:v".into(), "h264_amf".into(),
                    "-quality".into(), "balanced".into(),
                    "-rc".into(), "cqp".into(),
                    "-qp_i".into(), cq.clone(),
                    "-qp_p".into(), cq,
                ]);
            }
            "h264_qsv" => {
                args.extend([
                    "-c:v".into(), "h264_qsv".into(),
                    "-preset".into(), "faster".into(),
                    "-global_quality".into(), cq,
                ]);
            }
            _ => {
                args.extend([
                    "-c:v".into(), "libx264".into(),
                    "-preset".into(), "veryfast".into(),
                    "-crf".into(), cq,
                ]);
            }
        }

        args.extend([
            "-c:a".into(), "aac".into(),
            "-b:a".into(), "192k".into(),
        ]);
        if ext == "mp4" {
            args.extend(["-movflags".into(), "+faststart".into()]);
        }
        args.extend(["-progress".into(), "pipe:1".into(), "-nostats".into(), out_path.to_string_lossy().to_string()]);

        let mut cmd = Command::new(&ffmpeg);
        cmd.args(&args).stdout(Stdio::piped()).stderr(Stdio::piped());
        hide_win_console(&mut cmd);

        match cmd.spawn() {
            Ok(mut child) => {
                let stdout = child.stdout.take();
                if let Some(so) = stdout {
                    let reader = BufReader::new(so);
                    for line in reader.lines().flatten() {
                        if media.compress_cancel.load(Ordering::Relaxed) {
                            let _ = child.kill();
                            break;
                        }
                        if let Some(us_s) = line.strip_prefix("out_time_us=") {
                            if let Ok(us) = us_s.trim().parse::<f64>() {
                                if duration > 0.1 {
                                    let pct = ((us / 1_000_000.0) / duration * 100.0).clamp(0.0, 99.9);
                                    if let Ok(mut g) = media.compress.lock() {
                                        g.progress_pct = pct;
                                    }
                                }
                            }
                        } else if let Some(sp) = line.strip_prefix("speed=") {
                            if let Ok(mut g) = media.compress.lock() {
                                g.speed = sp.trim().to_string();
                            }
                        }
                    }
                }
                let status = child.wait();
                if media.compress_cancel.load(Ordering::Relaxed) {
                    let _ = std::fs::remove_file(&out_path);
                    let mut g = media.compress.lock().unwrap();
                    g.active = false;
                    g.error = Some("Compression cancelled".into());
                    return;
                }
                match status {
                    Ok(s) if s.success() && out_path.exists() => {
                        let out_sz = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
                        let saved_pct = if src_sz > 0 {
                            ((1.0 - (out_sz as f64 / src_sz as f64)) * 100.0).max(0.0)
                        } else {
                            0.0
                        };
                        if delete_raw_after && out_sz > 100_000 {
                            let _ = std::fs::remove_file(&src);
                        }
                        let mut g = media.compress.lock().unwrap();
                        g.active = false;
                        g.progress_pct = 100.0;
                        g.output_size_bytes = out_sz;
                        g.last_completed_source = if delete_raw_after { None } else { Some(source_path) };
                        g.last_completed_output = Some(out_path.to_string_lossy().to_string());
                        g.last_saved_pct = saved_pct;
                        g.status_msg = format!(
                            "Compressed on Windows ({:.1}% smaller!)",
                            saved_pct
                        );
                    }
                    _ => {
                        let mut g = media.compress.lock().unwrap();
                        g.active = false;
                        g.error = Some(format!(
                            "FFmpeg compression failed with {}. Try switching encoder to libx264 (CPU).",
                            chosen_enc
                        ));
                    }
                }
            }
            Err(e) => {
                let mut g = media.compress.lock().unwrap();
                g.active = false;
                g.error = Some(format!("Failed to launch FFmpeg: {}", e));
            }
        }
    });
}

pub fn spawn_install_windows_ffmpeg(media: Arc<LocalMediaState>) {
    if media.installing_ffmpeg.swap(true, Ordering::SeqCst) {
        return;
    }
    *media.ffmpeg_install_msg.lock().unwrap() = "Downloading Windows FFmpeg essentials (~35 MB)...".into();

    thread::spawn(move || {
        let res: Result<(), String> = (|| {
            let tls = native_tls::TlsConnector::new().map_err(|e| format!("TLS error: {}", e))?;
            let agent = ureq::AgentBuilder::new()
                .tls_connector(Arc::new(tls))
                .timeout_connect(Duration::from_secs(15))
                .timeout(Duration::from_secs(300))
                .build();

            let url = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
            let resp = agent
                .get(url)
                .set("User-Agent", "FrameLink/1.3.0")
                .call()
                .map_err(|e| format!("Download failed: {}", e))?;

            let dir = local_ffmpeg_dir();
            std::fs::create_dir_all(&dir).map_err(|e| format!("Create dir failed: {}", e))?;
            let zip_path = dir.join("ffmpeg.zip");
            let mut f = File::create(&zip_path).map_err(|e| format!("Create zip: {}", e))?;
            let mut reader = resp.into_reader();
            let mut buf = [0u8; 65536];
            let mut done = 0u64;
            loop {
                let n = reader.read(&mut buf).map_err(|e| format!("Read stream: {}", e))?;
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n]).map_err(|e| format!("Write zip: {}", e))?;
                done += n as u64;
                if done % (2 * 1024 * 1024) < 65536 {
                    *media.ffmpeg_install_msg.lock().unwrap() =
                        format!("Downloading FFmpeg ({:.1} MB)...", done as f64 / (1024.0 * 1024.0));
                }
            }
            drop(f);

            *media.ffmpeg_install_msg.lock().unwrap() = "Extracting ffmpeg.exe...".into();
            #[cfg(windows)]
            {
                let z = zip_path.to_string_lossy().replace('\'', "''");
                let d = dir.to_string_lossy().replace('\'', "''");
                let ps = format!(
                    "Expand-Archive -Path '{z}' -DestinationPath '{d}\\tmp' -Force; \
                     $ff = Get-ChildItem -Path '{d}\\tmp' -Recurse -Filter 'ffmpeg.exe' | Select-Object -First 1; \
                     if ($ff) {{ Copy-Item $ff.FullName '{d}\\ffmpeg.exe' -Force }}; \
                     Remove-Item '{d}\\tmp' -Recurse -Force -ErrorAction SilentlyContinue; \
                     Remove-Item '{z}' -Force -ErrorAction SilentlyContinue;"
                );
                let mut cmd = Command::new("powershell");
                cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps]);
                hide_win_console(&mut cmd);
                cmd.status().map_err(|e| format!("Extract error: {}", e))?;
            }
            media.refresh_ffmpeg();
            if media.ffmpeg_path.lock().unwrap().is_none() {
                return Err("Could not extract ffmpeg.exe".into());
            }
            Ok(())
        })();

        match res {
            Ok(_) => {
                *media.ffmpeg_install_msg.lock().unwrap() = "FFmpeg installed & hardware GPU encoders detected!".into();
            }
            Err(e) => {
                *media.ffmpeg_install_msg.lock().unwrap() = format!("FFmpeg install failed: {}", e);
            }
        }
        media.installing_ffmpeg.store(false, Ordering::SeqCst);
    });
}

fn url_encode_segment(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}
