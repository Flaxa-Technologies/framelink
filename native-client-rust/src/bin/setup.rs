#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../ubuntu_setup.rs"]
mod ubuntu_setup;
#[path = "../ui_assets.rs"]
mod ui_assets;
#[path = "../wv2_loader.rs"]
mod wv2_loader;

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::WindowBuilder;
use wry::{WebContext, WebViewBuilder};
#[cfg(windows)]
use wry::WebViewBuilderExtWindows;

use ubuntu_setup::{
    spawn_ssh_install_server, spawn_ssh_scan_devices, spawn_test_existing_server, UbuntuSetupState,
};
use ui_assets::{
    decode_window_icon, low_ram_webview_args, read_http_request, serve_static_asset,
    webview_data_dir, write_http_response, write_json,
};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const EMBEDDED_APP_EXE: &[u8] =
    include_bytes!("../../target/x86_64-pc-windows-gnu/release/FrameLink.exe");

#[derive(Clone, Debug)]
enum SetupEvent {
    Close,
}

struct InstallerRuntime {
    default_dir: String,
    installed_exe: Mutex<Option<PathBuf>>,
    ubuntu: Arc<Mutex<UbuntuSetupState>>,
    proxy: EventLoopProxy<SetupEvent>,
}

fn perform_install(
    install_dir: &str,
    desktop_shortcut: bool,
    start_menu_shortcut: bool,
    register_uninstall: bool,
) -> Result<PathBuf, String> {
    let dir = PathBuf::from(install_dir.trim());
    if dir.as_os_str().is_empty() {
        return Err("Install directory cannot be empty".into());
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create folder: {}", e))?;
    let exe_path = dir.join("FrameLink.exe");
    std::fs::write(&exe_path, EMBEDDED_APP_EXE)
        .map_err(|e| format!("Failed to write FrameLink.exe (close FrameLink if running): {}", e))?;

    let uninst_path = dir.join("Uninstall.bat");
    let dir_str = dir.to_string_lossy().to_string();
    let uninst_bat = format!(
        "@echo off\r\n\
         echo Uninstalling FrameLink...\r\n\
         taskkill /F /IM FrameLink.exe >nul 2>&1\r\n\
         del /q \"%USERPROFILE%\\Desktop\\FrameLink.lnk\" >nul 2>&1\r\n\
         del /q \"%APPDATA%\\Microsoft\\Windows\\Start Menu\\Programs\\FrameLink.lnk\" >nul 2>&1\r\n\
         reg delete \"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FrameLink\" /f >nul 2>&1\r\n\
         start \"\" /b cmd /c \"timeout /t 2 /nobreak >nul & rmdir /s /q \\\"{dir_str}\\\"\"\r\n"
    );
    let _ = std::fs::write(&uninst_path, uninst_bat);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        let exe_ps = exe_path.to_string_lossy().replace('\'', "''");
        let dir_ps = dir.to_string_lossy().replace('\'', "''");
        let uninst_ps = uninst_path.to_string_lossy().replace('\'', "''");
        let mut ps = String::from("$ws = New-Object -ComObject WScript.Shell;\n");
        if desktop_shortcut {
            ps.push_str(&format!(
                "$s = $ws.CreateShortcut(\"$env:USERPROFILE\\Desktop\\FrameLink.lnk\"); \
                 $s.TargetPath = '{exe_ps}'; $s.WorkingDirectory = '{dir_ps}'; \
                 $s.Description = 'FrameLink'; $s.Save();\n"
            ));
        }
        if start_menu_shortcut {
            ps.push_str(&format!(
                "$s2 = $ws.CreateShortcut(\"$env:APPDATA\\Microsoft\\Windows\\Start Menu\\Programs\\FrameLink.lnk\"); \
                 $s2.TargetPath = '{exe_ps}'; $s2.WorkingDirectory = '{dir_ps}'; \
                 $s2.Description = 'FrameLink'; $s2.Save();\n"
            ));
        }
        if register_uninstall {
            let sz_kb = (EMBEDDED_APP_EXE.len() / 1024).max(1);
            ps.push_str(&format!(
                "$reg = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FrameLink'; \
                 New-Item -Path $reg -Force | Out-Null; \
                 Set-ItemProperty -Path $reg -Name DisplayName -Value 'FrameLink'; \
                 Set-ItemProperty -Path $reg -Name Publisher -Value 'Flaxa Studios'; \
                 Set-ItemProperty -Path $reg -Name DisplayVersion -Value '{APP_VERSION}'; \
                 Set-ItemProperty -Path $reg -Name DisplayIcon -Value '{exe_ps}'; \
                 Set-ItemProperty -Path $reg -Name InstallLocation -Value '{dir_ps}'; \
                 Set-ItemProperty -Path $reg -Name UninstallString -Value 'cmd /c \"{uninst_ps}\"'; \
                 Set-ItemProperty -Path $reg -Name EstimatedSize -Value {sz_kb} -Type DWord;\n"
            ));
        }
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }

    Ok(exe_path)
}

fn start_setup_ipc_server(rt: Arc<InstallerRuntime>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("Failed to bind setup IPC");
    let port = listener.local_addr().unwrap().port();

    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let rt_c = rt.clone();
            thread::spawn(move || {
                let mut s = stream;
                let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
                let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
                let Some(req) = read_http_request(&mut s) else {
                    return;
                };
                if req.method == "OPTIONS" {
                    write_http_response(&mut s, 204, "text/plain", b"", "no-store");
                    return;
                }
                if req.method == "GET" && serve_static_asset(&mut s, &req.path) {
                    return;
                }

                let body: Value = serde_json::from_slice(&req.body).unwrap_or(Value::Null);
                match (req.method.as_str(), req.path.as_str()) {
                    ("GET", "/local/setup/info") => {
                        write_json(
                            &mut s,
                            200,
                            &json!({ "default_dir": rt_c.default_dir, "version": APP_VERSION }),
                        );
                    }
                    ("GET", "/local/state") => {
                        let ubu = rt_c.ubuntu.lock().unwrap().to_json();
                        write_json(
                            &mut s,
                            200,
                            &json!({
                                "app_version": APP_VERSION,
                                "server_addr": "",
                                "first_run": false,
                                "hud": { "visible": false, "locked": false, "opacity": 0.72, "font_size": 14, "show_stats": true },
                                "ubuntu_setup": ubu,
                            }),
                        );
                    }
                    ("POST", "/local/setup/pick-folder") => {
                        let dir = rfd::FileDialog::new()
                            .pick_folder()
                            .map(|p| p.to_string_lossy().to_string());
                        write_json(&mut s, 200, &json!({ "dir": dir }));
                    }
                    ("POST", "/local/setup/install") => {
                        let dir = body["install_dir"].as_str().unwrap_or(&rt_c.default_dir);
                        let desk = body["desktop_shortcut"].as_bool().unwrap_or(true);
                        let start = body["start_menu_shortcut"].as_bool().unwrap_or(true);
                        let uninst = body["register_uninstall"].as_bool().unwrap_or(true);
                        match perform_install(dir, desk, start, uninst) {
                            Ok(p) => {
                                let p_str = p.to_string_lossy().to_string();
                                *rt_c.installed_exe.lock().unwrap() = Some(p);
                                write_json(&mut s, 200, &json!({ "ok": true, "exe_path": p_str }));
                            }
                            Err(e) => {
                                write_json(&mut s, 400, &json!({ "error": e }));
                            }
                        }
                    }
                    ("POST", "/local/setup/save-server") => {
                        let addr = body["server_addr"].as_str().unwrap_or("").trim();
                        if !addr.is_empty() {
                            let appdata = std::env::var("APPDATA")
                                .or_else(|_| std::env::var("LOCALAPPDATA"))
                                .map(PathBuf::from)
                                .unwrap_or_else(|_| std::env::temp_dir());
                            let cfg_dir = appdata.join("FrameLink");
                            let _ = std::fs::create_dir_all(&cfg_dir);
                            let ini = cfg_dir.join("settings.ini");
                            if let Ok(existing) = std::fs::read_to_string(&ini) {
                                let mut lines: Vec<String> = existing
                                    .lines()
                                    .filter(|l| !l.trim_start().starts_with("server="))
                                    .map(|l| l.to_string())
                                    .collect();
                                lines.insert(0, format!("server={}", addr));
                                let _ = std::fs::write(&ini, lines.join("\n") + "\n");
                            } else {
                                let _ = std::fs::write(&ini, format!("server={}\n", addr));
                            }
                        }
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/setup/launch") => {
                        if let Some(ref exe) = *rt_c.installed_exe.lock().unwrap() {
                            let _ = std::process::Command::new(exe).spawn();
                        }
                        let _ = rt_c.proxy.send_event(SetupEvent::Close);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/setup/close") => {
                        let _ = rt_c.proxy.send_event(SetupEvent::Close);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/ubuntu/reset") => {
                        *rt_c.ubuntu.lock().unwrap() = UbuntuSetupState::default();
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/ubuntu/test") => {
                        let addr = body["addr"].as_str().unwrap_or("").to_string();
                        spawn_test_existing_server(rt_c.ubuntu.clone(), addr);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/ubuntu/scan") => {
                        let host = body["host"].as_str().unwrap_or("").to_string();
                        let port = body["port"].as_str().unwrap_or("22").to_string();
                        let user = body["user"].as_str().unwrap_or("ubuntu").to_string();
                        let pass = body["pass"].as_str().unwrap_or("").to_string();
                        let srv_port = body["server_port"].as_str().unwrap_or("8090").to_string();
                        spawn_ssh_scan_devices(rt_c.ubuntu.clone(), host, port, user, pass, srv_port);
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    ("POST", "/local/ubuntu/install") => {
                        let host = body["host"].as_str().unwrap_or("").to_string();
                        let port = body["port"].as_str().unwrap_or("22").to_string();
                        let user = body["user"].as_str().unwrap_or("ubuntu").to_string();
                        let pass = body["pass"].as_str().unwrap_or("").to_string();
                        let srv_port = body["server_port"].as_str().unwrap_or("8090").to_string();
                        let video = body["video"].as_str().unwrap_or("/dev/video0").to_string();
                        let audio = body["audio"].as_str().unwrap_or("").to_string();
                        spawn_ssh_install_server(
                            rt_c.ubuntu.clone(),
                            host,
                            port,
                            user,
                            pass,
                            srv_port,
                            video,
                            audio,
                        );
                        write_json(&mut s, 200, &json!({ "ok": true }));
                    }
                    _ => write_json(&mut s, 404, &json!({ "error": "Not found" })),
                }
            });
        }
    });

    port
}

fn run_silent_in_place_update(target_dir: &str) {
    let dir = PathBuf::from(target_dir);
    let exe_path = dir.join("FrameLink.exe");
    let _ = std::fs::create_dir_all(&dir);
    for _ in 0..32 {
        if std::fs::write(&exe_path, EMBEDDED_APP_EXE).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(250));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let ps = format!(
            "$reg = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FrameLink'; \
             if (Test-Path $reg) {{ Set-ItemProperty -Path $reg -Name DisplayVersion -Value '{APP_VERSION}'; }}"
        );
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    let _ = std::process::Command::new(&exe_path).spawn();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--update") {
        if let Some(dir) = args.get(pos + 1) {
            run_silent_in_place_update(dir);
            return;
        }
    }

    wv2_loader::init();

    let default_dir = std::env::var("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join("Programs").join("FrameLink"))
        .unwrap_or_else(|_| PathBuf::from("FrameLink"))
        .to_string_lossy()
        .to_string();

    let event_loop = EventLoopBuilder::<SetupEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let rt = Arc::new(InstallerRuntime {
        default_dir,
        installed_exe: Mutex::new(None),
        ubuntu: Arc::new(Mutex::new(UbuntuSetupState::default())),
        proxy,
    });

    let port = start_setup_ipc_server(rt);
    let mut web_ctx = WebContext::new(Some(webview_data_dir("SetupWebView2")));

    let mut wb = WindowBuilder::new()
        .with_title("FrameLink Setup")
        .with_inner_size(LogicalSize::new(720.0, 580.0))
        .with_min_inner_size(LogicalSize::new(620.0, 500.0));
    if let Some(icon) = decode_window_icon() {
        wb = wb.with_window_icon(Some(icon));
    }
    let win = wb.build(&event_loop).expect("Failed to create setup window");

    let url = format!("http://127.0.0.1:{}/?mode=setup&desktop=1", port);
    let wvb = WebViewBuilder::new_with_web_context(&mut web_ctx)
        .with_devtools(false)
        .with_background_color((27, 29, 34, 255))
        .with_url(&url);
    #[cfg(windows)]
    let wvb = wvb
        .with_additional_browser_args(low_ram_webview_args())
        .with_browser_accelerator_keys(false);
    let _wv = wvb.build(&win).expect("Failed to initialize setup WebView2");

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            }
            | Event::UserEvent(SetupEvent::Close) => {
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}
