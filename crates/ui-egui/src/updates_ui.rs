//! This build never checks for updates: the updater and its HTTP client are not compiled in.

use crate::WordApp;

/// Help ▸ Check for Updates: says that this build stays offline.
pub(crate) fn check(app: &mut WordApp) {
    let alert = craft::ui::dialog::Alert::new(
        tl!("Check for Updates").to_string(),
        "This build never connects to the network. To update it, build a newer version yourself.".to_string(),
    );
    app.dialog_host.open(craft::ui::dialog::HostedAlert::new(alert));
}
