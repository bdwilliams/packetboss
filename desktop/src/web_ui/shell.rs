use super::live_api;
use crate::Dashboard;
use crate::monitor::Timestamp;
use raw_window_handle::HasWindowHandle;
use std::sync::{mpsc, Arc, RwLock};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{Response, StatusCode};
use wry::{Rect, WebView, WebViewBuilder};

const INDEX_HTML: &str = include_str!("../../ui/index.html");
const STYLES_CSS: &str = include_str!("../../ui/styles.css");
const APP_JS: &str = include_str!("../../ui/app.js");

#[derive(Debug)]
pub(crate) enum WebAction {
    DragWindow,
    Minimize,
    Close,
    FinishSession,
    ToggleDetails,
    NavSessions,
    NavSettings,
}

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
                .with_custom_protocol("packetboss".into(), move |_id, request| {
                    serve_packetboss(request, &json_reader)
                })
                .with_ipc_handler(move |request| {
                    let action = match request.body().as_str() {
                        "drag-window" => Some(WebAction::DragWindow),
                        "minimize" => Some(WebAction::Minimize),
                        "close" => Some(WebAction::Close),
                        "finish-session" => Some(WebAction::FinishSession),
                        "toggle-details" => Some(WebAction::ToggleDetails),
                        "nav:sessions" => Some(WebAction::NavSessions),
                        "nav:settings" => Some(WebAction::NavSettings),
                        _ => None,
                    };
                    if let Some(action) = action {
                        let _ = action_tx.send(action);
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

    pub fn hide(&mut self) {
        if let Some(view) = &self.view {
            let _ = view.set_visible(false);
        }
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

fn serve_packetboss(
    request: wry::http::Request<Vec<u8>>,
    live_json: &Arc<RwLock<Vec<u8>>>,
) -> Response<std::borrow::Cow<'static, [u8]>> {
    let path = asset_path(request.uri());
    match path {
        "index.html" => text_response(INDEX_HTML, "text/html; charset=utf-8"),
        "styles.css" => text_response(STYLES_CSS, "text/css; charset=utf-8"),
        "app.js" => text_response(APP_JS, "text/javascript; charset=utf-8"),
        "api/live" => {
            let body = live_json
                .read()
                .map(|guard| guard.clone())
                .unwrap_or_default();
            Response::builder()
                .status(StatusCode::OK)
                .header("Content-Type", "application/json")
                .header("Access-Control-Allow-Origin", "*")
                .body(std::borrow::Cow::Owned(body))
                .unwrap_or_else(|_| empty_404())
        }
        _ => empty_404(),
    }
}

/// Resolve custom-scheme URLs the way wry's examples do (path-based), plus host-only legacy URLs.
fn asset_path(uri: &wry::http::Uri) -> &str {
    let path = uri.path().trim_start_matches('/');
    if path == "api/live" {
        return "api/live";
    }
    if matches!(path, "styles.css" | "app.js" | "index.html") {
        return path;
    }
    if let Some(host) = uri.host() {
        if host == "api" && path == "live" {
            return "api/live";
        }
        if matches!(host, "styles.css" | "app.js" | "index.html") {
            return host;
        }
    }
    "index.html"
}

fn text_response(
    body: &'static str,
    content_type: &'static str,
) -> Response<std::borrow::Cow<'static, [u8]>> {
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", content_type)
        .body(std::borrow::Cow::Borrowed(body.as_bytes()))
        .unwrap_or_else(|_| empty_404())
}

fn empty_404() -> Response<std::borrow::Cow<'static, [u8]>> {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .body(std::borrow::Cow::Borrowed(b"not found".as_slice()))
        .unwrap()
}