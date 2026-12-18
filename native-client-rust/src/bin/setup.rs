#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../ubuntu_setup.rs"]
mod ubuntu_setup;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui;
use egui::{Color32, RichText, Rounding, Stroke, Vec2};

use ubuntu_setup::{render_ubuntu_wizard_ui, UbuntuSetupState};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const EMBEDDED_APP_EXE: &[u8] =
    include_bytes!("../../target/x86_64-pc-windows-gnu/release/FrameLink.exe");

#[derive(Clone, Copy, PartialEq, Eq)]
enum InstallerPhase {
    InstallOptions,
    UbuntuWizard,
    Complete,
}

struct FrameLinkInstallerApp {
    phase: InstallerPhase,
    install_dir: String,
    desktop_shortcut: bool,
    start_menu_shortcut: bool,
    register_uninstall: bool,
    install_error: Option<String>,
    installed_exe_path: Option<PathBuf>,
    configured_server: Option<String>,
    ubuntu_state: Arc<Mutex<UbuntuSetupState>>,
}

impl FrameLinkInstallerApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = Vec2::new(8.0, 7.0);
        style.spacing.button_padding = Vec2::new(12.0, 7.0);
        let mut v = egui::Visuals::dark();
        v.window_fill = Color32::from_rgb(13, 17, 26);
        v.panel_fill = Color32::from_rgb(11, 15, 23);
        v.extreme_bg_color = Color32::from_rgb(8, 10, 16);
        v.widgets.inactive.bg_fill = Color32::from_rgb(22, 30, 46);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(44, 58, 86));
        v.widgets.inactive.rounding = Rounding::same(6.0);
        v.widgets.hovered.bg_fill = Color32::from_rgb(30, 44, 68);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248));
        style.visuals = v;
        cc.egui_ctx.set_style(style);

        let default_dir = std::env::var("LOCALAPPDATA")
            .map(|p| PathBuf::from(p).join("Programs").join("FrameLink"))
            .unwrap_or_else(|_| PathBuf::from("FrameLink"));

        Self {
            phase: InstallerPhase::InstallOptions,
            install_dir: default_dir.to_string_lossy().to_string(),
            desktop_shortcut: true,
            start_menu_shortcut: true,
            register_uninstall: true,
            install_error: None,
            installed_exe_path: None,
            configured_server: None,
            ubuntu_state: Arc::new(Mutex::new(UbuntuSetupState::default())),
        }
    }

    fn perform_install(&mut self) -> Result<PathBuf, String> {
        let dir = PathBuf::from(self.install_dir.trim());
        if dir.as_os_str().is_empty() {
            return Err("Install directory cannot be empty".into());
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create folder: {}", e))?;
        let exe_path = dir.join("FrameLink.exe");
        std::fs::write(&exe_path, EMBEDDED_APP_EXE)
            .map_err(|e| format!("Failed to write FrameLink.exe (close it if running): {}", e))?;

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
            if self.desktop_shortcut {
                ps.push_str(&format!(
                    "$s = $ws.CreateShortcut(\"$env:USERPROFILE\\Desktop\\FrameLink.lnk\"); \
                     $s.TargetPath = '{exe_ps}'; $s.WorkingDirectory = '{dir_ps}'; \
                     $s.Description = 'FrameLink'; $s.Save();\n"
                ));
            }
            if self.start_menu_shortcut {
                ps.push_str(&format!(
                    "$s2 = $ws.CreateShortcut(\"$env:APPDATA\\Microsoft\\Windows\\Start Menu\\Programs\\FrameLink.lnk\"); \
                     $s2.TargetPath = '{exe_ps}'; $s2.WorkingDirectory = '{dir_ps}'; \
                     $s2.Description = 'FrameLink'; $s2.Save();\n"
                ));
            }
            if self.register_uninstall {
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

    fn write_initial_server_config(&self, server_addr: &str) {
        if let Some(ref exe) = self.installed_exe_path {
            if let Some(dir) = exe.parent() {
                let ini = dir.join("framelink_client.ini");
                let _ = std::fs::write(ini, format!("server={}\n", server_addr.trim()));
            }
        }
    }
}

impl eframe::App for FrameLinkInstallerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("setup_header").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("FrameLink")
                        .size(22.0)
                        .strong()
                        .color(Color32::from_rgb(56, 189, 248)),
                );
                ui.label(
                    RichText::new(format!("v{}", APP_VERSION))
                        .size(13.0)
                        .color(Color32::from_rgb(148, 163, 184)),
                );
            });
            ui.add_space(4.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(6.0);
            match self.phase {
                InstallerPhase::InstallOptions => {
                    ui.heading("Install FrameLink on Windows");
                    ui.label(
                        RichText::new(
                            "Lightweight dual-PC streaming & capture studio with click-through game chat HUD and GitHub auto-updates.",
                        )
                        .color(Color32::from_rgb(148, 163, 184)),
                    );
                    ui.add_space(12.0);
                    ui.strong("Installation Folder:");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.install_dir).desired_width(430.0),
                        );
                        if ui.button("Browse...").clicked() {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                self.install_dir = folder.to_string_lossy().to_string();
                            }
                        }
                    });
                    ui.add_space(10.0);
                    ui.checkbox(&mut self.desktop_shortcut, "Create Desktop Shortcut");
                    ui.checkbox(&mut self.start_menu_shortcut, "Create Start Menu Shortcut");
                    ui.checkbox(
                        &mut self.register_uninstall,
                        "Register in Windows Apps & Features (Uninstall support)",
                    );
                    if let Some(ref err) = self.install_error {
                        ui.add_space(8.0);
                        ui.colored_label(Color32::from_rgb(248, 113, 113), err);
                    }
                    ui.add_space(18.0);
                    if ui
                        .add_sized(
                            [220.0, 38.0],
                            egui::Button::new(
                                RichText::new("Install FrameLink ->")
                                    .strong()
                                    .color(Color32::from_rgb(56, 189, 248)),
                            ),
                        )
                        .clicked()
                    {
                        match self.perform_install() {
                            Ok(p) => {
                                self.installed_exe_path = Some(p);
                                self.install_error = None;
                                self.phase = InstallerPhase::UbuntuWizard;
                            }
                            Err(e) => self.install_error = Some(e),
                        }
                    }
                }
                InstallerPhase::UbuntuWizard => {
                    if let Some(addr) = render_ubuntu_wizard_ui(ui, ctx, &self.ubuntu_state) {
                        self.write_initial_server_config(&addr);
                        self.configured_server = Some(addr);
                        self.phase = InstallerPhase::Complete;
                    }
                    ui.separator();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Skip Ubuntu Setup for Now ->").clicked() {
                            self.phase = InstallerPhase::Complete;
                        }
                    });
                }
                InstallerPhase::Complete => {
                    ui.colored_label(
                        Color32::from_rgb(74, 222, 128),
                        RichText::new("FrameLink Installed Successfully!").heading(),
                    );
                    ui.add_space(8.0);
                    if let Some(ref p) = self.installed_exe_path {
                        ui.label(format!("Installed to: {}", p.display()));
                    }
                    if let Some(ref srv) = self.configured_server {
                        ui.label(format!("Ubuntu Server Ready: {}", srv));
                    } else {
                        ui.label("You can run File -> Setup Ubuntu Server anytime inside FrameLink.");
                    }
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [200.0, 38.0],
                                egui::Button::new(
                                    RichText::new("Launch FrameLink Now")
                                        .strong()
                                        .color(Color32::from_rgb(74, 222, 128)),
                                ),
                            )
                            .clicked()
                        {
                            if let Some(ref p) = self.installed_exe_path {
                                let _ = std::process::Command::new(p).spawn();
                            }
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if ui.button("Close").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                }
            }
        });
    }
}

fn run_silent_in_place_update(target_dir: &str) {
    let dir = PathBuf::from(target_dir);
    let exe_path = dir.join("FrameLink.exe");
    let _ = std::fs::create_dir_all(&dir);
    // Wait up to 8 seconds for the previous FrameLink.exe process to exit and release file lock
    for _ in 0..32 {
        if std::fs::write(&exe_path, EMBEDDED_APP_EXE).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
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

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--update") {
        if let Some(dir) = args.get(pos + 1) {
            run_silent_in_place_update(dir);
            return Ok(());
        }
    }

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/app.png")).ok();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([640.0, 500.0])
        .with_min_inner_size([560.0, 440.0])
        .with_title("FrameLink Setup");
    if let Some(ic_data) = icon {
        viewport = viewport.with_icon(Arc::new(ic_data));
    }
    let opts = eframe::NativeOptions {
        viewport,
        multisampling: 0,
        ..Default::default()
    };
    eframe::run_native(
        "FrameLink Setup",
        opts,
        Box::new(|cc| Ok(Box::new(FrameLinkInstallerApp::new(cc)))),
    )
}
