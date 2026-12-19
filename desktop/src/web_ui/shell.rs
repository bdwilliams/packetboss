use super::{live_api, WebAction};
use crate::monitor::Timestamp;
use crate::Dashboard;
use raw_window_handle::HasWindowHandle;
use std::cell::Cell;
use std::sync::{mpsc, Arc, RwLock};
use std::time::{Duration, Instant};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{Response, StatusCode};
use wry::{Rect, WebView, WebViewBuilder};

const SYNC_INTERVAL: Duration = Duration::from_millis(500);
const INDEX_HTML: &str = include_str!("../../ui/index.html");
const STYLES_CSS: &str = include_str!("../../ui/styles.css");
const APP_JS: &str = include_str!("../../ui/app.js");
const PAGES_JS: &str = include_str!("../../ui/pages.js");
const WORLD_LAND: &str = include_str!("../world-land.txt");
const BARLOW_MEDIUM: &[u8] = include_bytes!("../../assets/BarlowSemiCondensed-Medium.ttf");

pub struct LiveWebHost {
    view: Option<WebView>,
    live_json: Arc<RwLock<Vec<u8>>>,
    action_rx: mpsc::Receiver<WebAction>,
    last_sync: Cell<Option<Instant>>,
}

impl LiveWebHost {
    pub fn new() -> Self {
        Self {
            view: None,
            live_json: Arc::new(RwLock::new(
                br#"{"page":"live","phase":"waiting"}"#.to_vec(),
            )),
            action_rx: mpsc::channel().1,
            last_sync: Cell::new(None),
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
            let repaint = ctx.clone();
            let mut builder = WebViewBuilder::new().with_url(entry_url());
            #[cfg(windows)]
            {
                use wry::WebViewBuilderExtWindows as _;
                builder = builder.with_https_scheme(true);
            }
            builder = builder
                .with_background_color((9, 11, 15, 255))
                .with_navigation_handler(|url| allow_custom_origin_navigation(url.as_str()))
                .with_custom_protocol("packetboss".into(), move |_id, request| {
                    serve_packetboss(request, &json_reader)
                })
                .with_ipc_handler(move |request| {
                    if request.body().len() <= 4096 {
                        if let Ok(action) = serde_json::from_str(request.body()) {
                            let _ = action_tx.send(action);
                            repaint.request_repaint();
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

    /// Rebuilds the polled JSON at most every `SYNC_INTERVAL` unless `force` (a web action
    /// just ran), since egui frames can outpace the UI's 1 Hz poll.
    pub fn sync(&self, ctx: &eframe::egui::Context, app: &Dashboard, now: Timestamp, force: bool) {
        let since = self.last_sync.get().map(|last| last.elapsed());
        if let Some(since) = since.filter(|since| !force && *since < SYNC_INTERVAL) {
            ctx.request_repaint_after(SYNC_INTERVAL - since);
            return;
        }
        self.last_sync.set(Some(Instant::now()));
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

fn entry_url() -> &'static str {
    #[cfg(windows)]
    {
        "https://packetboss.localhost/"
    }
    #[cfg(not(windows))]
    {
        "packetboss://localhost/"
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
    let path = resolve_asset_path(request.uri());
    if let Some(response) = serve_replay_media(path.as_ref()) {
        return response;
    }
    match path.as_ref() {
        "index.html" => html_response(INDEX_HTML),
        "styles.css" => bytes_response(STYLES_CSS.as_bytes(), "text/css; charset=utf-8"),
        "app.js" => bytes_response(APP_JS.as_bytes(), "text/javascript; charset=utf-8"),
        "pages.js" => bytes_response(PAGES_JS.as_bytes(), "text/javascript; charset=utf-8"),
        "assets/BarlowSemiCondensed-Medium.ttf" => bytes_response(BARLOW_MEDIUM, "font/ttf"),
        "world-land.txt" => bytes_response(WORLD_LAND.as_bytes(), "text/plain; charset=utf-8"),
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

/// `/api/replay/{clip_id}/gameplay.mp4` and `/api/replay/{clip_id}/telemetry.json`
fn serve_replay_media(path: &str) -> Option<Response<std::borrow::Cow<'static, [u8]>>> {
    let rest = path.strip_prefix("api/replay/")?;
    let (clip_id, file) = rest.split_once('/')?;
    if clip_id.is_empty()
        || clip_id.contains("..")
        || clip_id.contains('/')
        || clip_id.contains('\\')
    {
        return Some(empty_404());
    }
    let asset = match file {
        "gameplay.mp4" => "gameplay.mp4",
        "telemetry.json" => "telemetry.json",
        "metadata.json" => "metadata.json",
        "incident.json" => "incident.json",
        _ => return Some(empty_404()),
    };
    let root = crate::archive::workspace().ok()?;
    let clip_dir = resolve_replay_clip_dir(&root, clip_id)?;
    let file_path = clip_dir.join(asset);
    if !file_path.is_file() {
        return Some(empty_404());
    }
    let bytes = std::fs::read(&file_path).ok()?;
    let content_type = match asset {
        "gameplay.mp4" => "video/mp4",
        _ => "application/json; charset=utf-8",
    };
    Some(
        Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", content_type)
            .header("Cache-Control", "private, max-age=60")
            .body(std::borrow::Cow::Owned(bytes))
            .unwrap_or_else(|_| empty_404()),
    )
}

fn resolve_replay_clip_dir(
    workspace: &std::path::Path,
    clip_id: &str,
) -> Option<std::path::PathBuf> {
    use crate::intelligence::replay::ReplayClipMeta;
    let index: Vec<ReplayClipMeta> =
        crate::intelligence::replay::ReplayController::load_index(workspace);
    if let Some(meta) = index.iter().find(|c| c.id == clip_id) {
        let dir = std::path::PathBuf::from(&meta.path);
        if dir.is_dir() && dir.starts_with(workspace.join("replays")) {
            return Some(dir);
        }
        // Fallback: trust path if it lives under workspace.
        if dir.is_dir() && dir.starts_with(workspace) {
            return Some(dir);
        }
    }
    // Scan session folders when index is stale.
    let replays = workspace.join("replays");
    let entries = std::fs::read_dir(&replays).ok()?;
    for session in entries.flatten() {
        let candidate = session.path().join(clip_id);
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

/// Resolve path-based custom-scheme URLs plus legacy host-only forms like `packetboss://styles.css`.
fn resolve_asset_path(uri: &wry::http::Uri) -> std::borrow::Cow<'_, str> {
    let path = uri.path();
    if !path.is_empty() && path != "/" {
        return std::borrow::Cow::Borrowed(path.trim_start_matches('/'));
    }
    if let Some(host) = uri.authority().map(|authority| authority.host()) {
        if host == "localhost" || host == "packetboss.localhost" {
            return std::borrow::Cow::Borrowed("index.html");
        }
        if !host.is_empty() {
            return std::borrow::Cow::Owned(host.to_owned());
        }
    }
    std::borrow::Cow::Borrowed("index.html")
}

fn html_response(body: &'static str) -> Response<std::borrow::Cow<'static, [u8]>> {
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", "text/html; charset=utf-8")
        .header("Cache-Control", "no-store")
        .header(
            "Content-Security-Policy",
            "default-src 'self'; script-src 'self'; style-src 'self'; font-src 'self'; connect-src 'self'; media-src 'self'; img-src 'self' data:; object-src 'none'; base-uri 'self'",
        )
        .body(std::borrow::Cow::Borrowed(body.as_bytes()))
        .unwrap_or_else(|_| empty_404())
}

fn bytes_response(
    body: &'static [u8],
    content_type: &'static str,
) -> Response<std::borrow::Cow<'static, [u8]>> {
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", content_type)
        .header("Cache-Control", "no-store")
        .body(std::borrow::Cow::Borrowed(body))
        .unwrap_or_else(|_| empty_404())
}

#[cfg(test)]
mod origin_tests {
    use super::*;

    #[test]
    fn resolve_asset_paths_for_windows_and_legacy_hosts() {
        fn path_for(uri: &str) -> String {
            let parsed: wry::http::Uri = uri.parse().expect("uri");
            resolve_asset_path(&parsed).into_owned()
        }
        assert_eq!(
            path_for("https://packetboss.localhost/styles.css"),
            "styles.css"
        );
        assert_eq!(path_for("packetboss://localhost/app.js"), "app.js");
        assert_eq!(path_for("packetboss://pages.js"), "pages.js");
        assert_eq!(path_for("packetboss://localhost/"), "index.html");
        assert_eq!(path_for("https://packetboss.localhost/"), "index.html");
    }

    #[test]
    fn navigation_allows_windows_and_native_custom_origins() {
        assert!(allow_custom_origin_navigation("about:blank"));
        assert!(allow_custom_origin_navigation("packetboss://localhost/"));
        assert!(allow_custom_origin_navigation(
            "packetboss://localhost/styles.css"
        ));
        assert!(allow_custom_origin_navigation(
            "https://packetboss.localhost/"
        ));
        assert!(allow_custom_origin_navigation(
            "https://packetboss.localhost/app.js"
        ));
        assert!(allow_custom_origin_navigation(
            "http://packetboss.localhost/api/live"
        ));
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
            "/assets/BarlowSemiCondensed-Medium.ttf",
            "/world-land.txt",
            "/api/live",
        ] {
            let request = wry::http::Request::builder()
                .uri(format!("{origin}{path}"))
                .body(Vec::new())
                .unwrap();
            let response = serve_packetboss(request, &cache);
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            if path == "/" {
                assert!(response.headers().contains_key("content-security-policy"));
            } else if path == "/styles.css" {
                assert!(!response.headers().contains_key("content-security-policy"));
            } else if path == "/api/live" {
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
