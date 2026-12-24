//! Updates: Vellarium Sheets never looks for them. It has no network code, so there is no update check
//! at start and Help › Check for Updates only says where new versions come from. The functions keep
//! the shape the rest of the app calls.

use crate::SheetApp;

/// Help › Check for Updates… says that Vellarium Sheets doesn't connect; the check at start does nothing.
pub(crate) fn start(app: &mut SheetApp, manual: bool) {
    if manual {
        app.message = Some((
            "Vellarium Sheets".into(),
            "Vellarium Sheets never connects to the internet, so it doesn't check for updates. New versions are on the Vellarium releases page on GitHub.".into(),
        ));
    }
}

pub(crate) fn tick(_app: &mut SheetApp, _ctx: &egui::Context) {}

pub(crate) fn start_pending_update(_app: &mut SheetApp) {}

pub(crate) fn show(_app: &mut SheetApp, _ctx: &egui::Context) {}
