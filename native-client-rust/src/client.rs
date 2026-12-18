use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

pub struct SharedNetState {
    pub server_addr: Mutex<String>,
    pub stop_flag: AtomicBool,
}

impl SharedNetState {
    pub fn new(initial_addr: String) -> Arc<Self> {
        Arc::new(Self {
            server_addr: Mutex::new(normalize_server_addr(&initial_addr)),
            stop_flag: AtomicBool::new(false),
        })
    }

    pub fn set_server(&self, addr: &str) {
        *self.server_addr.lock().unwrap() = normalize_server_addr(addr);
    }

    pub fn raw_addr(&self) -> String {
        self.server_addr.lock().unwrap().clone()
    }

    pub fn base_url(&self) -> String {
        let a = self.server_addr.lock().unwrap().clone();
        if a.is_empty() {
            String::new()
        } else if a.starts_with("http://") || a.starts_with("https://") {
            a
        } else {
            format!("http://{}", a)
        }
    }

    pub fn ws_url(&self) -> String {
        let a = self.server_addr.lock().unwrap().clone();
        if a.is_empty() {
            return String::new();
        }
        let host = a
            .trim_start_matches("http://")
            .trim_start_matches("https://")
            .trim_end_matches('/');
        format!("ws://{}", host)
    }
}

pub fn normalize_server_addr(raw: &str) -> String {
    let cleaned = raw
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/')
        .to_string();
    if cleaned.is_empty() {
        String::new()
    } else if cleaned.contains(':') {
        cleaned
    } else {
        format!("{}:8090", cleaned)
    }
}
