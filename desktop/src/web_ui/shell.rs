use super::{live_api, WebAction};
use crate::monitor::Timestamp;
use crate::Dashboard;
use raw_window_handle::HasWindowHandle;
use std::sync::{mpsc, Arc, RwLock};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{Response, StatusCode};
use wry::{Rect, WebView, WebViewBuilder};

const INDEX_HTML: &str = include_str!("../../ui/index.html");
const STYLES_CSS: &str = include_str!("../../ui/styles.css");
const APP_JS: &str = include_str!("../../ui/app.js");
const PAGES_JS: &str = include_str!("../../ui/pages.js");
const WORLD_LAND: &str = include_str!("../world-land.txt");

pub struct LiveWebHost {
    view: Option<WebView>,
    live_json: Arc<RwLock<Vec<u8>>>,
    action_rx: mpsc::Receiver<WebAction>,
}

impl LiveWebHost {
    pub fn new() -> Self {
        Self {
            view: None,
            live_json: Arc::new(RwLock::new(br#"{"phase":"waiting"}"#.to_vec())),
            action_rx: mpsc::channel().1,
        }
    }

    pub fn ensure(
        &mut self,
        parent: &impl HasWindowHandle,
        ctx: &eframe::egui::Context,
    ) -> Result<(), String> {
        if self.view.is_none() {
            let live_json = Arc::clone(&self.live_json);
            let (action_tx, action_rx) = mpsc::channel();
            let json_reader = Arc::clone(&live_json);
            let mut builder = WebViewBuilder::new().with_url("packetboss://localhost/");
            #[cfg(windows)]
            {
                use wry::WebViewBuilderExtWindows as _;
                builder = builder.with_https_scheme(true);
            }
            builder = builder
                .with_background_color((9, 11, 15, 255))
                .with_navigation_handler(|url| {
                    allow_custom_origin_navigation(url.as_str())
                })
                .with_custom_protocol("packetboss".into(), move |_id, request| {
                    serve_packetboss(request, &json_reader)
                })
                .with_ipc_handler(move |request| {
                    if request.body().len() <= 4096 {
                        if let Ok(action) = serde_json::from_str(request.body()) {
                            let _ = action_tx.send(action);
                        }
                    }
                });
            let view = builder
                .build_as_child(parent)
                .map_err(|error| error.to_string())?;
            self.action_rx = action_rx;
            self.view = Some(view);
        }
        self.layout(ctx);
        if let Some(view) = &self.view {
            let _ = view.set_visible(true);
        }
        Ok(())
    }

    pub fn sync(&self, app: &Dashboard, now: Timestamp) {
        let payload = live_api::snapshot(app, now);
        if let Ok(bytes) = serde_json::to_vec(&payload) {
            if let Ok(mut guard) = self.live_json.write() {
                *guard = bytes;
            }
        }
    }

    pub fn layout(&self, ctx: &eframe::egui::Context) {
        let Some(view) = &self.view else {
            return;
        };
        let (width, height) = ctx.input(|input| {
            let rect = input
                .viewport()
                .inner_rect
                .unwrap_or_else(|| input.screen_rect());
            (rect.width().max(1.0), rect.height().max(1.0))
        });
        let bounds = Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(width, height).into(),
        };
        let _ = view.set_bounds(bounds);
    }

    pub fn next_action(&mut self) -> Option<WebAction> {
        self.action_rx.try_recv().ok()
    }
}

impl Default for LiveWebHost {
    fn default() -> Self {
        Self::new()
    }
}

/// WebView2 on Windows serves the custom protocol as `https://packetboss.localhost/`.
fn allow_custom_origin_navigation(url: &str) -> bool {
    if url == "about:blank" {
        return true;
    }
    const ALLOWED: &[&str] = &[
        "packetboss://localhost",
        "http://packetboss.localhost",
        "https://packetboss.localhost",
    ];
    ALLOWED.iter().any(|prefix| {
        url == *prefix
            || url.starts_with(&format!("{prefix}/"))
            || url.starts_with(&format!("{prefix}:"))
    })
}

fn serve_packetboss(
    request: wry::http::Request<Vec<u8>>,
    live_json: &Arc<RwLock<Vec<u8>>>,
) -> Response<std::borrow::Cow<'static, [u8]>> {
    let path = asset_path(request.uri());
    match path {
        "index.html" => text_response(INDEX_HTML, "text/html; charset=utf-8"),
        "styles.css" => text_response(STYLES_CSS, "text/css; charset=utf-8"),
        "app.js" => text_response(APP_JS, "text/javascript; charset=utf-8"),
        "pages.js" => text_response(PAGES_JS, "text/javascript; charset=utf-8"),
        "world-land.txt" => text_response(WORLD_LAND, "text/plain; charset=utf-8"),
        "api/live" => {
            let body = live_json
                .read()
                .map(|guard| guard.clone())
                .unwrap_or_default();
            Response::builder()
                .status(StatusCode::OK)
                .header("Content-Type", "application/json")
                .header("Cache-Control", "no-store")
                .body(std::borrow::Cow::Owned(body))
                .unwrap_or_else(|_| empty_404())
        }
        _ => empty_404(),
    }
}

/// Resolve custom-scheme URLs the way wry's examples do (path-based), plus host-only legacy URLs.
fn asset_path(uri: &wry::http::Uri) -> &str {
    match uri.path() {
        "" | "/" => "index.html",
        path => path.trim_start_matches('/'),
    }
}

fn text_response(
    body: &'static str,
    content_type: &'static str,
) -> Response<std::borrow::Cow<'static, [u8]>> {
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", content_type)
        .header(
            "Content-Security-Policy",
            "default-src 'self'; object-src 'none'; base-uri 'none'",
        )
        .body(std::borrow::Cow::Borrowed(body.as_bytes()))
        .unwrap_or_else(|_| empty_404())
}

#[cfg(test)]
mod origin_tests {
    use super::*;

    #[test]
    fn navigation_allows_windows_and_native_custom_origins() {
        assert!(allow_custom_origin_navigation("about:blank"));
        assert!(allow_custom_origin_navigation("packetboss://localhost/"));
        assert!(allow_custom_origin_navigation("packetboss://localhost/styles.css"));
        assert!(allow_custom_origin_navigation("https://packetboss.localhost/"));
        assert!(allow_custom_origin_navigation("https://packetboss.localhost/app.js"));
        assert!(allow_custom_origin_navigation("http://packetboss.localhost/api/live"));
        assert!(!allow_custom_origin_navigation("https://example.com/"));
    }
}

#[cfg(test)]
#[test]
fn serves_embedded_assets_and_live_json_for_both_webview_origins() {
    let cache = Arc::new(RwLock::new(br#"{"page":"sessions"}"#.to_vec()));
    for origin in ["packetboss://localhost", "https://packetboss.localhost"] {
        for path in [
            "/",
            "/styles.css",
            "/app.js",
            "/pages.js",
            "/world-land.txt",
            "/api/live",
        ] {
            let request = wry::http::Request::builder()
                .uri(format!("{origin}{path}"))
                .body(Vec::new())
                .unwrap();
            let response = serve_packetboss(request, &cache);
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            if path == "/api/live" {
                assert_eq!(response.body().as_ref(), br#"{"page":"sessions"}"#);
                assert_eq!(response.headers()["Cache-Control"], "no-store");
            }
        }
        let request = wry::http::Request::builder()
            .uri(format!("{origin}/unknown"))
            .body(Vec::new())
            .unwrap();
        assert_eq!(
            serve_packetboss(request, &cache).status(),
            StatusCode::NOT_FOUND
        );
    }
}

fn empty_404() -> Response<std::borrow::Cow<'static, [u8]>> {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .body(std::borrow::Cow::Borrowed(b"not found".as_slice()))
        .unwrap()
}
