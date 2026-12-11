//! Embedded WebView live dashboard (`packetboss://` assets + JSON API).

mod live_api;

#[cfg(feature = "web-ui")]
mod shell;

#[cfg(feature = "web-ui")]
pub use shell::LiveWebHost;

#[cfg(feature = "web-ui")]
pub fn apply_web_action(app: &mut crate::Dashboard, action: shell::WebAction) {
    use shell::WebAction;
    use crate::View;
    match action {
        WebAction::FinishSession => {
            if app.capture.is_some() {
                app.suppress_current_endpoint();
                app.finish();
            }
        }
        WebAction::ToggleDetails => {
            app.live_session_details = !app.live_session_details;
        }
        WebAction::NavSessions => app.view = View::History,
        WebAction::NavSettings => app.view = View::Settings,
    }
}

#[cfg(feature = "web-ui")]
pub fn preference_enabled(workspace: Option<&std::path::Path>) -> bool {
    crate::preference_enabled(workspace, "web-ui")
}

#[cfg(not(feature = "web-ui"))]
pub fn preference_enabled(_workspace: Option<&std::path::Path>) -> bool {
    false
}