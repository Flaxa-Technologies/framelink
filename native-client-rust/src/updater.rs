use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::Value;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB_REPO: &str = "Flaxa-Technologies/framelink";
pub const RELEASES_API_URL: &str = "https://api.github.com/repos/Flaxa-Technologies/framelink/releases/latest";

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag_name: String,
    pub notes: String,
    pub exe_download_url: String,
    pub exe_size_bytes: u64,
    pub html_url: String,
}

#[derive(Clone, Default)]
pub struct UpdateState {
    pub checking: bool,
    pub available: Option<ReleaseInfo>,
    pub up_to_date: bool,
    pub downloading: bool,
    pub bytes_done: u64,
    pub total_bytes: u64,
    pub status_msg: String,
    pub error: Option<String>,
}

fn parse_semver(v: &str) -> (u32, u32, u32) {
    let clean = v.trim().trim_start_matches(['v', 'V']);
    let mut parts = clean.split('.').map(|s| {
        s.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u32>()
            .unwrap_or(0)
    });
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

pub fn is_newer_version(remote: &str, local: &str) -> bool {
    parse_semver(remote) > parse_semver(local)
}

fn build_https_agent(connect_secs: u64, total_secs: u64) -> Result<ureq::Agent, String> {
    let tls = native_tls::TlsConnector::new().map_err(|e| format!("TLS init error: {}", e))?;
    Ok(ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .timeout_connect(Duration::from_secs(connect_secs))
        .timeout(Duration::from_secs(total_secs))
        .build())
}

pub fn spawn_check_for_updates(state: Arc<Mutex<UpdateState>>, silent: bool) {
    {
        let mut g = state.lock().unwrap();
        if g.checking || g.downloading {
            return;
        }
        g.checking = true;
        g.error = None;
        if !silent {
            g.status_msg = "Checking GitHub Releases...".into();
        }
    }

    thread::spawn(move || {
        let agent = match build_https_agent(6, 15) {
            Ok(a) => a,
            Err(e) => {
                let mut g = state.lock().unwrap();
                g.checking = false;
                if !silent {
                    g.error = Some(e);
                }
                return;
            }
        };
        let res = agent
            .get(RELEASES_API_URL)
            .set("Accept", "application/vnd.github+json")
            .set("User-Agent", &format!("FrameLink/{}", APP_VERSION))
            .call();

        match res {
            Ok(resp) => match resp.into_json::<Value>() {
                Ok(v) => {
                    let tag = v["tag_name"].as_str().unwrap_or("").to_string();
                    let remote_ver = tag.trim_start_matches(['v', 'V']).to_string();
                    let html_url = v["html_url"].as_str().unwrap_or("").to_string();
                    let notes = v["body"].as_str().unwrap_or("").to_string();
                    let mut exe_url = String::new();
                    let mut exe_sz = 0u64;

                    if let Some(assets) = v["assets"].as_array() {
                        // Use FrameLinkSetup.exe (supports silent --update <dir> self-update!)
                        for preferred in ["FrameLinkSetup.exe", "FrameLink.exe"] {
                            if let Some(a) = assets.iter().find(|a| {
                                a["name"]
                                    .as_str()
                                    .map(|n| n.eq_ignore_ascii_case(preferred))
                                    .unwrap_or(false)
                            }) {
                                exe_url = a["browser_download_url"].as_str().unwrap_or("").to_string();
                                exe_sz = a["size"].as_u64().unwrap_or(0);
                                break;
                            }
                        }
                    }

                    let mut g = state.lock().unwrap();
                    g.checking = false;
                    if !remote_ver.is_empty() && is_newer_version(&remote_ver, APP_VERSION) && !exe_url.is_empty() {
                        g.available = Some(ReleaseInfo {
                            version: remote_ver.clone(),
                            tag_name: tag,
                            notes,
                            exe_download_url: exe_url,
                            exe_size_bytes: exe_sz,
                            html_url,
                        });
                        g.up_to_date = false;
                        g.status_msg = format!("Update v{} available!", remote_ver);
                    } else {
                        g.available = None;
                        g.up_to_date = true;
                        g.status_msg = if silent {
                            String::new()
                        } else {
                            format!("FrameLink v{} is up to date", APP_VERSION)
                        };
                    }
                }
                Err(e) => {
                    let mut g = state.lock().unwrap();
                    g.checking = false;
                    if !silent {
                        g.error = Some(format!("Invalid release data: {}", e));
                    }
                }
            },
            Err(e) => {
                let mut g = state.lock().unwrap();
                g.checking = false;
                if !silent {
                    g.error = Some(format!("Update check failed: {}", e));
                }
            }
        }
    });
}

pub fn spawn_apply_self_update(state: Arc<Mutex<UpdateState>>, rel: ReleaseInfo) {
    {
        let mut g = state.lock().unwrap();
        if g.downloading {
            return;
        }
        g.downloading = true;
        g.bytes_done = 0;
        g.total_bytes = rel.exe_size_bytes;
        g.error = None;
        g.status_msg = format!("Downloading FrameLink v{}...", rel.version);
    }

    thread::spawn(move || {
        let res: Result<PathBuf, String> = (|| {
            let cur_exe = std::env::current_exe().map_err(|e| format!("Cannot locate exe: {}", e))?;
            let dir = cur_exe
                .parent()
                .ok_or_else(|| "Invalid executable directory".to_string())?;
            let is_setup = rel.exe_download_url.to_lowercase().ends_with("setup.exe");
            let staged_path = if is_setup {
                std::env::temp_dir().join("FrameLinkSetup_update.exe")
            } else {
                dir.join("FrameLink.update.exe")
            };

            let agent = build_https_agent(10, 300)?;
            let resp = agent
                .get(&rel.exe_download_url)
                .set("User-Agent", &format!("FrameLink/{}", APP_VERSION))
                .call()
                .map_err(|e| format!("Download failed: {}", e))?;

            let total = resp
                .header("Content-Length")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(rel.exe_size_bytes);
            if total > 0 {
                state.lock().unwrap().total_bytes = total;
            }

            let mut reader = resp.into_reader();
            let mut f = std::fs::File::create(&staged_path).map_err(|e| format!("Create temp exe: {}", e))?;
            let mut buf = [0u8; 65536];
            let mut done = 0u64;
            loop {
                let n = reader.read(&mut buf).map_err(|e| format!("Read stream: {}", e))?;
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n]).map_err(|e| format!("Write file: {}", e))?;
                done += n as u64;
                if let Ok(mut g) = state.lock() {
                    g.bytes_done = done;
                }
            }
            f.flush().ok();
            drop(f);

            if done < 500_000 {
                let _ = std::fs::remove_file(&staged_path);
                return Err("Downloaded binary appears incomplete".into());
            }

            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x08000000;

                if is_setup {
                    std::process::Command::new(&staged_path)
                        .args(["--update", &dir.to_string_lossy()])
                        .spawn()
                        .map_err(|e| format!("Failed to launch updater: {}", e))?;
                } else {
                    // Self-replace helper script: waits for current FrameLink.exe to exit, swaps binary, relaunches
                    let bat_path = std::env::temp_dir().join("framelink_self_update.bat");
                    let cur_s = cur_exe.to_string_lossy();
                    let new_s = staged_path.to_string_lossy();
                    let script = format!(
                        "@echo off\r\n\
                         timeout /t 2 /nobreak >nul\r\n\
                         :retry\r\n\
                         move /y \"{new_s}\" \"{cur_s}\" >nul 2>&1\r\n\
                         if errorlevel 1 (\r\n\
                           timeout /t 1 /nobreak >nul\r\n\
                           goto retry\r\n\
                         )\r\n\
                         start \"\" \"{cur_s}\"\r\n\
                         del \"%~f0\"\r\n"
                    );
                    std::fs::write(&bat_path, script).map_err(|e| format!("Write updater script: {}", e))?;
                    std::process::Command::new("cmd")
                        .args(["/C", &bat_path.to_string_lossy()])
                        .creation_flags(CREATE_NO_WINDOW)
                        .spawn()
                        .map_err(|e| format!("Launch updater: {}", e))?;
                }
            }

            Ok(staged_path)
        })();

        match res {
            Ok(_) => {
                {
                    let mut g = state.lock().unwrap();
                    g.downloading = false;
                    g.status_msg = "Update downloaded! Restarting FrameLink...".into();
                }
                thread::sleep(Duration::from_millis(350));
                std::process::exit(0);
            }
            Err(e) => {
                let mut g = state.lock().unwrap();
                g.downloading = false;
                g.error = Some(e);
            }
        }
    });
}
