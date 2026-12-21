//! Bundled UI assets, compiled into the binary. No CDN, no remote fonts.

use axum::http::header;
use axum::response::IntoResponse;

const INDEX: &str = include_str!("assets/index.html");
const JS: &str = include_str!("assets/app.js");
const SHELL_JS: &str = include_str!("assets/shell.js");
const CSS: &str = include_str!("assets/app.css");
const MONITOR_JS: &str = include_str!("assets/monitor.js");

pub async fn index() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], INDEX)
}

pub async fn js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        JS,
    )
}

pub async fn shell_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        SHELL_JS,
    )
}

pub async fn monitor_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        MONITOR_JS,
    )
}

pub async fn css() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], CSS)
}

/// Small original "IVM" mark so browsers do not log a 404 for the favicon.
const FAVICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#141e2b"/><text x="32" y="41" font-family="system-ui,sans-serif" font-size="22" font-weight="800" text-anchor="middle" fill="#3fb6c9">IVM</text></svg>"##;

pub async fn favicon() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "image/svg+xml")], FAVICON)
}
