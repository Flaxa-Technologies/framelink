use std::io::{Read, Write};
use std::net::TcpStream;

pub const INDEX_HTML: &str = include_str!("../../frontend/dist/index.html");
pub const APP_JS: &[u8] = include_bytes!("../../frontend/dist/assets/app.js");
pub const APP_CSS: &[u8] = include_bytes!("../../frontend/dist/assets/app.css");
pub const APP_ICON_PNG: &[u8] = include_bytes!("../assets/app.png");

pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub body: Vec<u8>,
}

pub fn read_http_request(stream: &mut TcpStream) -> Option<HttpRequest> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let mut header_end = None;

    while header_end.is_none() {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = Some(pos + 4);
        }
        if buf.len() > 1024 * 1024 {
            return None;
        }
    }

    let hdr_end = header_end?;
    let header_str = String::from_utf8_lossy(&buf[..hdr_end]);
    let mut lines = header_str.lines();
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_uppercase();
    let raw_target = parts.next()?;
    let path = raw_target.split('?').next().unwrap_or("/").to_string();

    let mut content_len: usize = 0;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            }
        }
    }

    let mut body = buf[hdr_end..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
        if body.len() > 8 * 1024 * 1024 {
            break;
        }
    }
    body.truncate(content_len);

    Some(HttpRequest { method, path, body })
}

pub fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
    cache_control: &str,
) {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "OK",
    };
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, PUT, DELETE, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nConnection: close\r\n\r\n",
        status,
        reason,
        content_type,
        body.len(),
        cache_control
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

pub fn write_json(stream: &mut TcpStream, status: u16, val: &serde_json::Value) {
    let bytes = serde_json::to_vec(val).unwrap_or_else(|_| b"{}".to_vec());
    write_http_response(stream, status, "application/json; charset=utf-8", &bytes, "no-store");
}

pub fn serve_static_asset(stream: &mut TcpStream, path: &str) -> bool {
    match path {
        "/assets/app.js" => {
            write_http_response(
                stream,
                200,
                "application/javascript; charset=utf-8",
                APP_JS,
                "public, max-age=3600",
            );
            true
        }
        "/assets/app.css" => {
            write_http_response(
                stream,
                200,
                "text/css; charset=utf-8",
                APP_CSS,
                "public, max-age=3600",
            );
            true
        }
        "/favicon.ico" | "/assets/app.png" => {
            write_http_response(stream, 200, "image/png", APP_ICON_PNG, "public, max-age=3600");
            true
        }
        "/" | "/index.html" => {
            let html = INDEX_HTML.replace(
                "</head>",
                "<script>window.__FRAMELINK_DESKTOP__=true;</script></head>",
            );
            write_http_response(
                stream,
                200,
                "text/html; charset=utf-8",
                html.as_bytes(),
                "no-cache",
            );
            true
        }
        _ => false,
    }
}

pub fn decode_window_icon() -> Option<tao::window::Icon> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    tao::window::Icon::from_rgba(img.into_raw(), w, h).ok()
}

pub fn low_ram_webview_args() -> &'static str {
    "--renderer-process-limit=1 --js-flags=--max-old-space-size=80 --disable-extensions --disable-background-networking --disable-sync --disable-default-apps --disable-component-update --disable-features=Translate,OptimizationHints,MediaRouter"
}

pub fn webview_data_dir(subdir: &str) -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let dir = base.join("FrameLink").join(subdir);
    let _ = std::fs::create_dir_all(&dir);
    dir
}
