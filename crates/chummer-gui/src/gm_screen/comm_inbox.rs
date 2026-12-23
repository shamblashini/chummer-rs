//! The campaign's Commlink page: the messenger with the GM's tools.

use eframe::egui;

use super::GmScreen;

/// The page's state.
#[derive(Default)]
pub struct Inbox {}

impl GmScreen {
    /// The Commlink page (an online campaign's GM).
    pub(crate) fn ws_commlink(&mut self, _ui: &mut egui::Ui, _env: &mut crate::gm_screen::workspace::Env) {
        let _ = &self.inbox;
    }
}
