use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

struct LoggerInner {
    file: Mutex<File>,
    started_at: Instant,
    path: PathBuf,
}

static LOGGER: OnceLock<LoggerInner> = OnceLock::new();
static UI_IN_FRAME: AtomicBool = AtomicBool::new(false);
static UI_FRAME_START_MS: AtomicU64 = AtomicU64::new(0);
static UI_FRAME_SEQ: AtomicU64 = AtomicU64::new(0);
static UI_PHASE: Mutex<&'static str> = Mutex::new("init");
static LAST_WATCHDOG_SEQ: AtomicU64 = AtomicU64::new(u64::MAX);

pub fn log_path_default() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let dir = base.join("FrameLink");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("framelink_client.log")
}

pub fn init_diag() {
    let primary = log_path_default();
    let fallback = std::env::temp_dir().join("framelink_client.log");

    let open_log = |p: &PathBuf| -> Option<(File, PathBuf)> {
        // Keep log concise (<2MB) across launches
        if let Ok(meta) = std::fs::metadata(p) {
            if meta.len() > 2 * 1024 * 1024 {
                let _ = File::create(p);
            }
        }
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
            .ok()
            .map(|f| (f, p.clone()))
    };

    if let Some((file, chosen_path)) = open_log(&primary).or_else(|| open_log(&fallback)) {
        let _ = LOGGER.set(LoggerInner {
            file: Mutex::new(file),
            started_at: Instant::now(),
            path: chosen_path,
        });
    }

    log("BOOT", "=== StreamStudio.exe started ===");

    std::panic::set_hook(Box::new(|info| {
        let thr = thread::current().name().unwrap_or("unnamed").to_string();
        let phase = UI_PHASE.try_lock().map(|g| *g).unwrap_or("?");
        log("PANIC", &format!("thread={} ui_phase={} info={}", thr, phase, info));
    }));

    // Watchdog detects UI stalls (>1500ms inside update() or between frames while active)
    thread::Builder::new()
        .name("ui-watchdog".into())
        .spawn(|| loop {
            thread::sleep(Duration::from_millis(500));
            let Some(inner) = LOGGER.get() else { continue };
            if UI_IN_FRAME.load(Ordering::Relaxed) {
                let now_ms = inner.started_at.elapsed().as_millis() as u64;
                let start_ms = UI_FRAME_START_MS.load(Ordering::Relaxed);
                let seq = UI_FRAME_SEQ.load(Ordering::Relaxed);
                if now_ms.saturating_sub(start_ms) > 1500
                    && LAST_WATCHDOG_SEQ.load(Ordering::Relaxed) != seq
                {
                    LAST_WATCHDOG_SEQ.store(seq, Ordering::Relaxed);
                    let phase = UI_PHASE.try_lock().map(|g| *g).unwrap_or("<locked>");
                    log(
                        "WATCHDOG",
                        &format!(
                            "UI thread stuck inside update() for {}ms! seq={} phase={}",
                            now_ms.saturating_sub(start_ms),
                            seq,
                            phase
                        ),
                    );
                }
            }
        })
        .ok();
}

pub fn get_log_path_display() -> String {
    LOGGER
        .get()
        .map(|l| l.path.display().to_string())
        .unwrap_or_else(|| log_path_default().display().to_string())
}

pub fn log(tag: &str, msg: &str) {
    let Some(inner) = LOGGER.get() else { return };
    let sec = inner.started_at.elapsed().as_secs_f64();
    if let Ok(mut f) = inner.file.lock() {
        let _ = writeln!(f, "[+{:8.3}s] [{}] {}", sec, tag, msg);
        let _ = f.flush();
    }
}

pub fn set_ui_phase(phase: &'static str) {
    if let Ok(mut g) = UI_PHASE.try_lock() {
        *g = phase;
    }
}

pub fn ui_frame_begin() {
    if let Some(inner) = LOGGER.get() {
        let now_ms = inner.started_at.elapsed().as_millis() as u64;
        UI_FRAME_START_MS.store(now_ms, Ordering::Relaxed);
    }
    UI_FRAME_SEQ.fetch_add(1, Ordering::Relaxed);
    UI_IN_FRAME.store(true, Ordering::Relaxed);
    set_ui_phase("frame_begin");
}

pub fn ui_frame_end() {
    set_ui_phase("idle_outside_update");
    UI_IN_FRAME.store(false, Ordering::Relaxed);
}
