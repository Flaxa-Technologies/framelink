//! Self-contained WebView2Loader shim for single-file Windows x64 binaries.
//! Embeds the official 165 KB WebView2Loader.dll, extracts it once to
//! %LocalAppData%\FrameLink\WebView2Loader.dll, and dynamically resolves the 5
//! loader functions via Win32 LoadLibraryW + GetProcAddress — eliminating any
//! external DLL requirement beside FrameLink.exe or FrameLinkSetup.exe.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::sync::OnceLock;

    const EMBEDDED_DLL: &[u8] = include_bytes!("../assets/WebView2Loader.dll");
    const E_FAIL: i32 = 0x80004005u32 as i32;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(lpLibFileName: *const u16) -> *mut c_void;
        fn GetProcAddress(hModule: *mut c_void, lpProcName: *const u8) -> *const c_void;
    }

    static HMOD: OnceLock<usize> = OnceLock::new();

    fn dll_handle() -> *mut c_void {
        let addr = *HMOD.get_or_init(|| {
            let base = std::env::var("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|_| std::env::temp_dir());
            let dir = base.join("FrameLink");
            let _ = std::fs::create_dir_all(&dir);
            let dll_path = dir.join("WebView2Loader.dll");
            let need_write = std::fs::metadata(&dll_path)
                .map(|m| m.len() as usize != EMBEDDED_DLL.len())
                .unwrap_or(true);
            if need_write {
                let _ = std::fs::write(&dll_path, EMBEDDED_DLL);
            }
            let wide: Vec<u16> = dll_path.as_os_str().encode_wide().chain(Some(0)).collect();
            let h = unsafe { LoadLibraryW(wide.as_ptr()) };
            if !h.is_null() {
                return h as usize;
            }
            // Fallback: write unique copy in temp dir
            let tmp_dll = std::env::temp_dir().join("FrameLink_WebView2Loader.dll");
            let _ = std::fs::write(&tmp_dll, EMBEDDED_DLL);
            let wide2: Vec<u16> = tmp_dll.as_os_str().encode_wide().chain(Some(0)).collect();
            unsafe { LoadLibraryW(wide2.as_ptr()) as usize }
        });
        addr as *mut c_void
    }

    fn resolve(name_nul: &[u8]) -> *const c_void {
        let h = dll_handle();
        if h.is_null() {
            return std::ptr::null();
        }
        unsafe { GetProcAddress(h, name_nul.as_ptr()) }
    }

    #[no_mangle]
    pub unsafe extern "system" fn CompareBrowserVersions(
        v1: *const u16,
        v2: *const u16,
        res: *mut i32,
    ) -> i32 {
        let p = resolve(b"CompareBrowserVersions\0");
        if p.is_null() {
            return E_FAIL;
        }
        let f: unsafe extern "system" fn(*const u16, *const u16, *mut i32) -> i32 =
            std::mem::transmute(p);
        f(v1, v2, res)
    }

    #[no_mangle]
    pub unsafe extern "system" fn CreateCoreWebView2Environment(handler: *mut c_void) -> i32 {
        let p = resolve(b"CreateCoreWebView2Environment\0");
        if p.is_null() {
            return E_FAIL;
        }
        let f: unsafe extern "system" fn(*mut c_void) -> i32 = std::mem::transmute(p);
        f(handler)
    }

    #[no_mangle]
    pub unsafe extern "system" fn CreateCoreWebView2EnvironmentWithOptions(
        browser_dir: *const u16,
        user_data_dir: *const u16,
        opts: *mut c_void,
        handler: *mut c_void,
    ) -> i32 {
        let p = resolve(b"CreateCoreWebView2EnvironmentWithOptions\0");
        if p.is_null() {
            return E_FAIL;
        }
        let f: unsafe extern "system" fn(*const u16, *const u16, *mut c_void, *mut c_void) -> i32 =
            std::mem::transmute(p);
        f(browser_dir, user_data_dir, opts, handler)
    }

    #[no_mangle]
    pub unsafe extern "system" fn GetAvailableCoreWebView2BrowserVersionString(
        browser_dir: *const u16,
        version_info: *mut *mut u16,
    ) -> i32 {
        let p = resolve(b"GetAvailableCoreWebView2BrowserVersionString\0");
        if p.is_null() {
            return E_FAIL;
        }
        let f: unsafe extern "system" fn(*const u16, *mut *mut u16) -> i32 = std::mem::transmute(p);
        f(browser_dir, version_info)
    }

    #[no_mangle]
    pub unsafe extern "system" fn GetAvailableCoreWebView2BrowserVersionStringWithOptions(
        browser_dir: *const u16,
        opts: *mut c_void,
        version_info: *mut *mut u16,
    ) -> i32 {
        let p = resolve(b"GetAvailableCoreWebView2BrowserVersionStringWithOptions\0");
        if p.is_null() {
            return E_FAIL;
        }
        let f: unsafe extern "system" fn(*const u16, *mut c_void, *mut *mut u16) -> i32 =
            std::mem::transmute(p);
        f(browser_dir, opts, version_info)
    }

    // Provide __imp_* pointers in case rustc emits dllimport calls for link(name = "WebView2Loader.dll")
    #[export_name = "__imp_CompareBrowserVersions"]
    pub static IMP_COMPARE: unsafe extern "system" fn(*const u16, *const u16, *mut i32) -> i32 =
        CompareBrowserVersions;
    #[export_name = "__imp_CreateCoreWebView2Environment"]
    pub static IMP_CREATE: unsafe extern "system" fn(*mut c_void) -> i32 =
        CreateCoreWebView2Environment;
    #[export_name = "__imp_CreateCoreWebView2EnvironmentWithOptions"]
    pub static IMP_CREATE_OPTS: unsafe extern "system" fn(
        *const u16,
        *const u16,
        *mut c_void,
        *mut c_void,
    ) -> i32 = CreateCoreWebView2EnvironmentWithOptions;
    #[export_name = "__imp_GetAvailableCoreWebView2BrowserVersionString"]
    pub static IMP_GET_VER: unsafe extern "system" fn(*const u16, *mut *mut u16) -> i32 =
        GetAvailableCoreWebView2BrowserVersionString;
    #[export_name = "__imp_GetAvailableCoreWebView2BrowserVersionStringWithOptions"]
    pub static IMP_GET_VER_OPTS: unsafe extern "system" fn(
        *const u16,
        *mut c_void,
        *mut *mut u16,
    ) -> i32 = GetAvailableCoreWebView2BrowserVersionStringWithOptions;

    pub fn init() {
        let _ = dll_handle();
        let _keep = [
            IMP_COMPARE as usize,
            IMP_CREATE as usize,
            IMP_CREATE_OPTS as usize,
            IMP_GET_VER as usize,
            IMP_GET_VER_OPTS as usize,
        ];
        std::hint::black_box(_keep);
    }
}

pub fn init() {
    #[cfg(windows)]
    imp::init();
}
