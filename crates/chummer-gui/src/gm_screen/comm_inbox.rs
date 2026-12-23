//! The campaign's Commlink page: the messenger with the GM's tools.

use eframe::egui;

use super::GmScreen;
use crate::workspace::commlink::Seat;
use crate::workspace::{icons, widgets};

impl GmScreen {
    /// Unread commlink messages.
    pub(crate) fn comm_unread(&self) -> u32 {
        self.online.as_ref().map_or(0, |o| self.inbox.unread(&o.session, None))
    }

    /// A commlink message that just came, in a line.
    pub(crate) fn comm_news(&mut self, lang: &chummer_core::lang::Language) -> Option<String> {
        let session = self.online.as_ref().map(|o| o.session.clone())?;
        self.inbox.news(&session, None, lang)
    }

    /// The Commlink page (an online campaign's GM).
    pub(crate) fn ws_commlink(&mut self, ui: &mut egui::Ui, env: &mut crate::gm_screen::workspace::Env) {
        let Some(session) = self.online.as_ref().map(|o| o.session.clone()) else {
            widgets::empty_state(ui, icons::DEVICE_MOBILE, &env.lang.tr("The commlinks are not here yet"), &env.lang.tr("They work once the campaign's server is running."));
            return;
        };
        self.inbox.ui(ui, env.lang, &Seat { session: &session, me: None, gm: true }, env.status);
    }
}
