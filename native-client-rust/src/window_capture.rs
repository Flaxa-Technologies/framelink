//! Native Windows GPU Window / Game Capture Projector for single-monitor dual-PC setups.
//! Uses Windows DWM Thumbnail API (`DwmRegisterThumbnail`) to project ONLY the selected
//! Game or Application Window onto the HDMI Capture Card display at 60 FPS with 0% CPU,
//! keeping your laptop monitor 100% private when Alt+Tabbing to FrameLink, Discord, or Chrome.
//! When disabled, automatically closes the projector and optionally restores full-display mirroring.

use std::sync::{Arc, Mutex};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct DisplayInfo {
    pub id: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub is_primary: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct WindowItem {
    pub hwnd: u64,
    pub title: String,
    pub process_name: String,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct WindowCaptureConfig {
    pub enabled: bool,
    pub target_hwnd: u64,
    pub target_title: String,
    pub target_monitor: String, // "" = auto-select non-primary (Capture Card) monitor
    pub client_area_only: bool, // crop window titlebar/borders
    pub stretch_fill: bool,     // false = fit aspect ratio on black; true = stretch full screen
    pub auto_switch_display: bool, // auto Extend on enable, auto Clone (entire display) on disable
}

impl Default for WindowCaptureConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            target_hwnd: 0,
            target_title: String::new(),
            target_monitor: String::new(),
            client_area_only: true,
            stretch_fill: false,
            auto_switch_display: true,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct WindowCaptureStatus {
    pub active: bool,
    pub projecting_title: String,
    pub monitor_name: String,
    pub needs_extend: bool,
    pub status_msg: String,
    pub error: Option<String>,
}

pub struct SharedWindowCapture {
    pub cfg: Mutex<WindowCaptureConfig>,
    pub status: Mutex<WindowCaptureStatus>,
    pub monitors: Mutex<Vec<DisplayInfo>>,
    pub windows: Mutex<Vec<WindowItem>>,
    pub generation: std::sync::atomic::AtomicU64,
}

impl SharedWindowCapture {
    pub fn new() -> Arc<Self> {
        let s = Arc::new(Self {
            cfg: Mutex::new(WindowCaptureConfig::default()),
            status: Mutex::new(WindowCaptureStatus::default()),
            monitors: Mutex::new(Vec::new()),
            windows: Mutex::new(Vec::new()),
            generation: std::sync::atomic::AtomicU64::new(1),
        });
        s.refresh_lists();
        s
    }

    pub fn refresh_lists(&self) {
        let mons = enumerate_monitors();
        let wins = enumerate_windows();
        let needs_ext = mons.len() < 2;
        *self.monitors.lock().unwrap() = mons;
        *self.windows.lock().unwrap() = wins;
        self.status.lock().unwrap().needs_extend = needs_ext;
    }

    pub fn update_cfg(&self, f: impl FnOnce(&mut WindowCaptureConfig)) {
        {
            let mut g = self.cfg.lock().unwrap();
            f(&mut g);
        }
        self.generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "cfg": self.cfg.lock().unwrap().clone(),
            "status": self.status.lock().unwrap().clone(),
            "monitors": self.monitors.lock().unwrap().clone(),
            "windows": self.windows.lock().unwrap().clone(),
        })
    }
}

pub fn switch_display_mode(mode: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let arg = match mode {
            "extend" => "/extend",
            "clone" => "/clone",
            _ => return,
        };
        let _ = std::process::Command::new("DisplaySwitch.exe")
            .arg(arg)
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = mode;
    }
}

#[cfg(not(windows))]
pub fn enumerate_monitors() -> Vec<DisplayInfo> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn enumerate_windows() -> Vec<WindowItem> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn spawn_window_capture_supervisor(
    _wc: Arc<SharedWindowCapture>,
    _stop: Arc<std::sync::atomic::AtomicBool>,
) {
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;

    type HWND = *mut c_void;
    type HDC = *mut c_void;
    type HMONITOR = *mut c_void;
    type HINSTANCE = *mut c_void;
    type HBRUSH = *mut c_void;
    type HTHUMBNAIL = *mut c_void;
    type HANDLE = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct RECT {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct SIZE {
        cx: i32,
        cy: i32,
    }

    #[repr(C)]
    struct MONITORINFOEXW {
        cb_size: u32,
        rc_monitor: RECT,
        rc_work: RECT,
        dw_flags: u32,
        sz_device: [u16; 32],
    }

    // CRITICAL: dwmapi.h wraps DWM_THUMBNAIL_PROPERTIES in #include <pshpack1.h> (45 bytes total!)
    #[repr(C, packed(1))]
    struct DWM_THUMBNAIL_PROPERTIES {
        dw_flags: u32,
        rc_destination: RECT,
        rc_source: RECT,
        opacity: u8,
        f_visible: i32,
        f_source_client_area_only: i32,
    }

    #[repr(C)]
    struct WNDCLASSW {
        style: u32,
        lpfn_wnd_proc: unsafe extern "system" fn(HWND, u32, usize, isize) -> isize,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: HINSTANCE,
        h_icon: *mut c_void,
        h_cursor: *mut c_void,
        hbr_background: HBRUSH,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[repr(C)]
    #[derive(Default)]
    struct MSG {
        hwnd: HWND,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt_x: i32,
        pt_y: i32,
    }

    const DWM_TNP_RECTDESTINATION: u32 = 0x00000001;
    const DWM_TNP_OPACITY: u32 = 0x00000004;
    const DWM_TNP_VISIBLE: u32 = 0x00000008;
    const DWM_TNP_SOURCECLIENTAREAONLY: u32 = 0x00000010;
    const DWMWA_CLOAKED: u32 = 14;

    const WS_POPUP: u32 = 0x80000000;
    const WS_VISIBLE: u32 = 0x10000000;
    const WS_EX_TOPMOST: u32 = 0x00000008;
    const WS_EX_TOOLWINDOW: u32 = 0x00000080;
    const WS_EX_NOACTIVATE: u32 = 0x08000000;
    const PM_REMOVE: u32 = 0x0001;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_SHOWWINDOW: u32 = 0x0040;
    const BLACK_BRUSH: i32 = 4;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplayMonitors(
            hdc: HDC,
            lprc_clip: *const RECT,
            lpfn_enum: unsafe extern "system" fn(HMONITOR, HDC, *mut RECT, isize) -> i32,
            dw_data: isize,
        ) -> i32;
        fn GetMonitorInfoW(h_monitor: HMONITOR, lpmi: *mut MONITORINFOEXW) -> i32;
        fn EnumWindows(
            lp_enum_func: unsafe extern "system" fn(HWND, isize) -> i32,
            l_param: isize,
        ) -> i32;
        fn IsWindow(hwnd: HWND) -> i32;
        fn IsWindowVisible(hwnd: HWND) -> i32;
        fn IsIconic(hwnd: HWND) -> i32;
        fn GetWindowTextLengthW(hwnd: HWND) -> i32;
        fn GetWindowTextW(hwnd: HWND, lp_string: *mut u16, n_max_count: i32) -> i32;
        fn GetWindowRect(hwnd: HWND, lp_rect: *mut RECT) -> i32;
        fn GetWindowThreadProcessId(hwnd: HWND, lpdw_process_id: *mut u32) -> u32;
        fn GetWindowLongW(hwnd: HWND, n_index: i32) -> i32;
        fn RegisterClassW(lp_wnd_class: *const WNDCLASSW) -> u16;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            hwnd_parent: HWND,
            h_menu: *mut c_void,
            h_instance: HINSTANCE,
            lp_param: *mut c_void,
        ) -> HWND;
        fn DestroyWindow(hwnd: HWND) -> i32;
        fn SetWindowPos(
            hwnd: HWND,
            hwnd_insert_after: HWND,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
        fn PeekMessageW(
            lp_msg: *mut MSG,
            hwnd: HWND,
            w_msg_filter_min: u32,
            w_msg_filter_max: u32,
            w_remove_msg: u32,
        ) -> i32;
        fn TranslateMessage(lp_msg: *const MSG) -> i32;
        fn DispatchMessageW(lp_msg: *const MSG) -> isize;
        fn DefWindowProcW(hwnd: HWND, msg: u32, w_param: usize, l_param: isize) -> isize;
        fn InvalidateRect(hwnd: HWND, lp_rect: *const RECT, b_erase: i32) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn GetStockObject(i: i32) -> HBRUSH;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> HINSTANCE;
        fn GetCurrentProcessId() -> u32;
        fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> HANDLE;
        fn QueryFullProcessImageNameW(
            h_process: HANDLE,
            dw_flags: u32,
            lp_exe_name: *mut u16,
            lpdw_size: *mut u32,
        ) -> i32;
        fn CloseHandle(h_object: HANDLE) -> i32;
    }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmGetWindowAttribute(
            hwnd: HWND,
            dw_attribute: u32,
            pv_attribute: *mut c_void,
            cb_attribute: u32,
        ) -> i32;
        fn DwmRegisterThumbnail(
            hwnd_destination: HWND,
            hwnd_source: HWND,
            ph_thumbnail_id: *mut HTHUMBNAIL,
        ) -> i32;
        fn DwmUnregisterThumbnail(h_thumbnail_id: HTHUMBNAIL) -> i32;
        fn DwmQueryThumbnailSourceSize(h_thumbnail_id: HTHUMBNAIL, p_size: *mut SIZE) -> i32;
        fn DwmUpdateThumbnailProperties(
            h_thumbnail_id: HTHUMBNAIL,
            ptn_properties: *const DWM_THUMBNAIL_PROPERTIES,
        ) -> i32;
    }

    unsafe extern "system" fn mon_enum_cb(
        hmon: HMONITOR,
        _hdc: HDC,
        _rc: *mut RECT,
        lparam: isize,
    ) -> i32 {
        let list = &mut *(lparam as *mut Vec<DisplayInfo>);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.cb_size = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info) != 0 {
            let nul = info.sz_device.iter().position(|&c| c == 0).unwrap_or(32);
            let dev = String::from_utf16_lossy(&info.sz_device[..nul]);
            let is_primary = (info.dw_flags & 1) != 0;
            let w = info.rc_monitor.right - info.rc_monitor.left;
            let h = info.rc_monitor.bottom - info.rc_monitor.top;
            let idx = list.len() + 1;
            let label = if is_primary {
                format!("Display {} — Primary ({}x{})", idx, w, h)
            } else {
                format!("Display {} — Capture Card / External ({}x{})", idx, w, h)
            };
            list.push(DisplayInfo {
                id: dev,
                name: label,
                x: info.rc_monitor.left,
                y: info.rc_monitor.top,
                width: w,
                height: h,
                is_primary,
            });
        }
        1
    }

    pub fn enumerate_monitors() -> Vec<DisplayInfo> {
        let mut list: Vec<DisplayInfo> = Vec::new();
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                mon_enum_cb,
                (&mut list as *mut Vec<DisplayInfo>) as isize,
            );
        }
        list
    }

    fn process_name_for_pid(pid: u32) -> String {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return String::new();
            }
            let mut buf = [0u16; 512];
            let mut sz = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut sz);
            CloseHandle(h);
            if ok != 0 && sz > 0 {
                let full = String::from_utf16_lossy(&buf[..sz as usize]);
                return full
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or(&full)
                    .to_string();
            }
        }
        String::new()
    }

    unsafe extern "system" fn win_enum_cb(hwnd: HWND, lparam: isize) -> i32 {
        let (my_pid, list) = &mut *(lparam as *mut (u32, Vec<WindowItem>));
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        // Skip tool windows
        let ex = GetWindowLongW(hwnd, -20) as u32;
        if (ex & WS_EX_TOOLWINDOW) != 0 {
            return 1;
        }
        // Skip DWM-cloaked UWP background windows
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return 1;
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 || len > 512 {
            return 1;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == *my_pid {
            return 1;
        }
        let mut title_buf = vec![0u16; (len + 1) as usize];
        let got = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), len + 1);
        if got <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&title_buf[..got as usize]).trim().to_string();
        if title.is_empty()
            || title == "Program Manager"
            || title == "Windows Input Experience"
            || title == "FrameLink"
            || title == "FrameLink Capture Projector"
        {
            return 1;
        }
        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc) == 0 {
            return 1;
        }
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        if w < 100 || h < 80 {
            return 1;
        }
        let proc_name = process_name_for_pid(pid);
        list.push(WindowItem {
            hwnd: hwnd as usize as u64,
            title,
            process_name: proc_name,
            width: w,
            height: h,
        });
        1
    }

    pub fn enumerate_windows() -> Vec<WindowItem> {
        let mut state = (unsafe { GetCurrentProcessId() }, Vec::<WindowItem>::new());
        unsafe {
            EnumWindows(win_enum_cb, (&mut state as *mut (u32, Vec<WindowItem>)) as isize);
        }
        state.1
    }

    unsafe extern "system" fn projector_wnd_proc(
        hwnd: HWND,
        msg: u32,
        w_param: usize,
        l_param: isize,
    ) -> isize {
        DefWindowProcW(hwnd, msg, w_param, l_param)
    }

    fn utf16_nul(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    pub fn spawn_window_capture_supervisor(
        wc: Arc<SharedWindowCapture>,
        stop: Arc<AtomicBool>,
    ) {
        thread::spawn(move || {
            let class_name = utf16_nul("FrameLinkCaptureProjectorClass");
            let win_title = utf16_nul("FrameLink Capture Projector");
            let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
            let wc_struct = WNDCLASSW {
                style: 0,
                lpfn_wnd_proc: projector_wnd_proc,
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: hinst,
                h_icon: std::ptr::null_mut(),
                h_cursor: std::ptr::null_mut(),
                hbr_background: unsafe { GetStockObject(BLACK_BRUSH) },
                lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
            };
            unsafe {
                RegisterClassW(&wc_struct);
            }

            let mut proj_hwnd: HWND = std::ptr::null_mut();
            let mut thumb: HTHUMBNAIL = std::ptr::null_mut();
            let mut cur_target_hwnd: u64 = 0;
            let mut cur_mon_rect = RECT::default();
            let mut last_gen: u64 = 0;
            let mut was_enabled = false;
            let mut auto_extended = false;

            while !stop.load(Ordering::Relaxed) {
                // Pump Win32 messages for projector window if alive
                if !proj_hwnd.is_null() {
                    let mut msg = MSG::default();
                    unsafe {
                        while PeekMessageW(&mut msg, proj_hwnd, 0, 0, PM_REMOVE) != 0 {
                            TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }

                let cur_gen = wc.generation.load(Ordering::SeqCst);
                let cfg = wc.cfg.lock().unwrap().clone();

                if cur_gen != last_gen {
                    last_gen = cur_gen;

                    if !cfg.enabled {
                        // Disable: tear down thumbnail + projector, optionally restore full display mirror
                        unsafe {
                            if !thumb.is_null() {
                                DwmUnregisterThumbnail(thumb);
                                thumb = std::ptr::null_mut();
                            }
                            if !proj_hwnd.is_null() {
                                DestroyWindow(proj_hwnd);
                                proj_hwnd = std::ptr::null_mut();
                            }
                        }
                        cur_target_hwnd = 0;
                        if was_enabled && cfg.auto_switch_display && auto_extended {
                            switch_display_mode("clone");
                            auto_extended = false;
                            thread::sleep(Duration::from_millis(700));
                            wc.refresh_lists();
                        }
                        was_enabled = false;
                        *wc.status.lock().unwrap() = WindowCaptureStatus {
                            active: false,
                            projecting_title: String::new(),
                            monitor_name: String::new(),
                            needs_extend: wc.monitors.lock().unwrap().len() < 2,
                            status_msg: "Disabled — Capture Card shows entire display".into(),
                            error: None,
                        };
                    } else {
                        was_enabled = true;
                        let mut mons = enumerate_monitors();
                        if mons.len() < 2 && cfg.auto_switch_display {
                            {
                                let mut st = wc.status.lock().unwrap();
                                st.status_msg = "Switching HDMI Capture Card to Extended Display...".into();
                                st.error = None;
                            }
                            switch_display_mode("extend");
                            auto_extended = true;
                            // Wait up to 3.5s for Windows to bring up Monitor 2
                            for _ in 0..14 {
                                thread::sleep(Duration::from_millis(250));
                                mons = enumerate_monitors();
                                if mons.len() >= 2 {
                                    break;
                                }
                            }
                        }
                        *wc.monitors.lock().unwrap() = mons.clone();

                        let chosen_mon = if !cfg.target_monitor.is_empty() {
                            mons.iter().find(|m| m.id == cfg.target_monitor).cloned()
                        } else {
                            mons.iter().find(|m| !m.is_primary).cloned()
                        };

                        match chosen_mon {
                            None => {
                                unsafe {
                                    if !thumb.is_null() {
                                        DwmUnregisterThumbnail(thumb);
                                        thumb = std::ptr::null_mut();
                                    }
                                    if !proj_hwnd.is_null() {
                                        DestroyWindow(proj_hwnd);
                                        proj_hwnd = std::ptr::null_mut();
                                    }
                                }
                                *wc.status.lock().unwrap() = WindowCaptureStatus {
                                    active: false,
                                    projecting_title: String::new(),
                                    monitor_name: String::new(),
                                    needs_extend: true,
                                    status_msg: "Only 1 monitor detected (Duplicate mode).".into(),
                                    error: Some(
                                        "Click 'Extend to Capture Display' (or press Win+P -> Extend) so FrameLink can send ONLY the selected Game/Window to the Capture Card.".into(),
                                    ),
                                };
                            }
                            Some(mon) => {
                                cur_mon_rect = RECT {
                                    left: mon.x,
                                    top: mon.y,
                                    right: mon.x + mon.width,
                                    bottom: mon.y + mon.height,
                                };
                                unsafe {
                                    if proj_hwnd.is_null() {
                                        proj_hwnd = CreateWindowExW(
                                            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                                            class_name.as_ptr(),
                                            win_title.as_ptr(),
                                            WS_POPUP | WS_VISIBLE,
                                            mon.x,
                                            mon.y,
                                            mon.width,
                                            mon.height,
                                            std::ptr::null_mut(),
                                            std::ptr::null_mut(),
                                            hinst,
                                            std::ptr::null_mut(),
                                        );
                                    } else {
                                        SetWindowPos(
                                            proj_hwnd,
                                            (-1isize) as HWND, // HWND_TOPMOST
                                            mon.x,
                                            mon.y,
                                            mon.width,
                                            mon.height,
                                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                                        );
                                    }
                                }

                                // Rebind DWM thumbnail if target window changed
                                if cfg.target_hwnd != cur_target_hwnd || thumb.is_null() {
                                    unsafe {
                                        if !thumb.is_null() {
                                            DwmUnregisterThumbnail(thumb);
                                            thumb = std::ptr::null_mut();
                                        }
                                        cur_target_hwnd = cfg.target_hwnd;
                                        if cfg.target_hwnd != 0 && !proj_hwnd.is_null() {
                                            let src = cfg.target_hwnd as usize as HWND;
                                            if IsWindow(src) != 0 {
                                                let hr = DwmRegisterThumbnail(proj_hwnd, src, &mut thumb);
                                                if hr != 0 {
                                                    thumb = std::ptr::null_mut();
                                                    *wc.status.lock().unwrap() = WindowCaptureStatus {
                                                        active: true,
                                                        projecting_title: cfg.target_title.clone(),
                                                        monitor_name: mon.name.clone(),
                                                        needs_extend: false,
                                                        status_msg: "Holding black privacy screen".into(),
                                                        error: Some(format!("DwmRegisterThumbnail failed (0x{:08X})", hr as u32)),
                                                    };
                                                }
                                            }
                                        }
                                        if !proj_hwnd.is_null() {
                                            InvalidateRect(proj_hwnd, std::ptr::null(), 1);
                                        }
                                    }
                                }

                                if cfg.target_hwnd == 0 {
                                    *wc.status.lock().unwrap() = WindowCaptureStatus {
                                        active: true,
                                        projecting_title: String::new(),
                                        monitor_name: mon.name.clone(),
                                        needs_extend: false,
                                        status_msg: "Privacy Black Screen active on Capture Card — pick a Game/Window below".into(),
                                        error: None,
                                    };
                                } else if !thumb.is_null() {
                                    *wc.status.lock().unwrap() = WindowCaptureStatus {
                                        active: true,
                                        projecting_title: cfg.target_title.clone(),
                                        monitor_name: mon.name.clone(),
                                        needs_extend: false,
                                        status_msg: format!("Capturing ONLY \"{}\" → {} (60 FPS GPU)", cfg.target_title, mon.name),
                                        error: None,
                                    };
                                }
                            }
                        }
                    }
                }

                // Periodically update thumbnail destination rect (handles game resolution changes or minimize)
                if !proj_hwnd.is_null() && !thumb.is_null() {
                    let src = cur_target_hwnd as usize as HWND;
                    unsafe {
                        if IsWindow(src) == 0 {
                            DwmUnregisterThumbnail(thumb);
                            thumb = std::ptr::null_mut();
                            InvalidateRect(proj_hwnd, std::ptr::null(), 1);
                            let mut st = wc.status.lock().unwrap();
                            st.status_msg = "Selected game/window closed — holding black privacy screen".into();
                        } else {
                            let minimized = IsIconic(src) != 0;
                            let mon_w = (cur_mon_rect.right - cur_mon_rect.left).max(1);
                            let mon_h = (cur_mon_rect.bottom - cur_mon_rect.top).max(1);
                            let mut src_sz = SIZE::default();
                            let _ = DwmQueryThumbnailSourceSize(thumb, &mut src_sz);
                            let dest = if cfg.stretch_fill || src_sz.cx <= 0 || src_sz.cy <= 0 {
                                RECT { left: 0, top: 0, right: mon_w, bottom: mon_h }
                            } else {
                                let sx = mon_w as f64 / src_sz.cx as f64;
                                let sy = mon_h as f64 / src_sz.cy as f64;
                                let sc = sx.min(sy);
                                let dw = ((src_sz.cx as f64) * sc).round() as i32;
                                let dh = ((src_sz.cy as f64) * sc).round() as i32;
                                let dx = (mon_w - dw) / 2;
                                let dy = (mon_h - dh) / 2;
                                RECT { left: dx, top: dy, right: dx + dw, bottom: dy + dh }
                            };
                            let props = DWM_THUMBNAIL_PROPERTIES {
                                dw_flags: DWM_TNP_RECTDESTINATION
                                    | DWM_TNP_OPACITY
                                    | DWM_TNP_VISIBLE
                                    | DWM_TNP_SOURCECLIENTAREAONLY,
                                rc_destination: dest,
                                rc_source: RECT::default(),
                                opacity: 255,
                                f_visible: if minimized { 0 } else { 1 },
                                f_source_client_area_only: if cfg.client_area_only { 1 } else { 0 },
                            };
                            let _ = DwmUpdateThumbnailProperties(thumb, &props);
                        }
                    }
                }

                thread::sleep(Duration::from_millis(80));
            }

            // Graceful cleanup on app exit
            unsafe {
                if !thumb.is_null() {
                    DwmUnregisterThumbnail(thumb);
                }
                if !proj_hwnd.is_null() {
                    DestroyWindow(proj_hwnd);
                }
            }
            if was_enabled && auto_extended {
                switch_display_mode("clone");
            }
        });
    }
}

#[cfg(windows)]
pub use win_impl::{enumerate_monitors, enumerate_windows, spawn_window_capture_supervisor};
