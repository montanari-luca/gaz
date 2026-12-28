use ardia_ui::host_data::HostTopics;

use super::AppCoordinator;

impl AppCoordinator {
    fn refreshes_settings(&self) -> impl FnOnce() + Send + 'static {
        let coordinator = self.weak();
        move || {
            if let Some(coordinator) = coordinator.upgrade() {
                coordinator.post(|coordinator| coordinator.signal.emit(HostTopics::SYNC));
            }
        }
    }

    pub(super) fn default_browser_in_settings(&self) -> Option<bool> {
        crate::system_probe::cached_default_browser(self.refreshes_settings())
    }

    pub(super) fn pdf_app_in_settings(&self) -> Option<bool> {
        crate::system_probe::cached_pdf_app(self.refreshes_settings())
    }

    pub(super) fn make_default_browser_from_settings(&self) {
        let consent = ardia_telemetry::counts::consent_in_scope();
        if !self.config.background {
            let coordinator = self.weak();
            crate::system_probe::make_default_browser(move |accepted| {
                if accepted {
                    ardia_telemetry::counts::add_for(
                        consent.as_ref(),
                        "default_browser_prompts_accepted",
                        1,
                    );
                }
                let asks_about_pdfs = asks_about_pdfs_next(
                    accepted,
                    crate::system_probe::ASKS_ABOUT_PDFS_AFTER_THE_BROWSER,
                    crate::system_probe::reprobe_pdf_app_status,
                );
                if let Some(coordinator) = coordinator.upgrade() {
                    coordinator.post(move |coordinator| {
                        coordinator.signal.emit(HostTopics::SYNC);
                        if asks_about_pdfs {
                            coordinator.make_pdf_app_from_settings();
                        }
                    });
                }
            });
        }
        self.signal.emit(HostTopics::SYNC);
    }

    pub(super) fn make_pdf_app_from_settings(&self) {
        if !self.config.background && !self.config.scratch {
            let refresh = self.refreshes_settings();
            crate::system_probe::make_pdf_app(move |_| refresh());
        }
        self.signal.emit(HostTopics::SYNC);
    }
}

fn asks_about_pdfs_next(
    browser_accepted: bool,
    system_asks: bool,
    opens_pdfs: impl FnOnce() -> Option<bool>,
) -> bool {
    browser_accepted && system_asks && opens_pdfs() == Some(false)
}

#[cfg(test)]
mod tests {
    use super::asks_about_pdfs_next;

    #[test]
    fn pdfs_are_asked_about_only_after_a_yes_and_only_when_another_app_has_them() {
        for accepted in [false, true] {
            for system_asks in [false, true] {
                for pdfs in [None, Some(false), Some(true)] {
                    assert_eq!(
                        asks_about_pdfs_next(accepted, system_asks, || pdfs),
                        accepted && system_asks && pdfs == Some(false)
                    );
                }
            }
        }
    }
}
