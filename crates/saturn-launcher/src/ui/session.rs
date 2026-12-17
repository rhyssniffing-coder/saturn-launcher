use super::*;
use saturn_launcher::lifecycle::{GameEvent, GameSession};
use std::sync::atomic::Ordering;

impl Launcher {
    pub(super) fn running(&self) -> bool {
        // Keep the profile locked until the final event has been consumed.
        self.session.is_some()
    }

    pub(super) fn launching(&self) -> bool {
        self.running() && !self.session_started
    }

    pub(super) fn running_target(&self) -> Option<&Path> {
        self.running()
            .then(|| self.session_target.as_deref())
            .flatten()
    }

    pub(super) fn play(&mut self) {
        if self.running() || self.mutation.is_some() || self.settings_dirty {
            return;
        }
        if let Err(error) = auth::validate_username(&self.cfg.username) {
            self.fail(error);
            return;
        }
        if self.cfg.engine == Engine::Native && self.native_needs_setup() {
            self.setup_native();
            return;
        }
        if self.cfg.version.is_empty() {
            self.goto(Page::Versions);
            return;
        }
        let profile = self.profile_dir();
        let mut cfg = self.cfg.clone();
        cfg.instance = Some(profile.clone());
        if self.cfg.engine == Engine::Native {
            if let Err(error) = saturn_addons::ensure_defaults(&profile) {
                self.fail(error);
                return;
            }
        }
        let hide = cfg.hide_while_playing;
        let mc = self.selected_source().minecraft(&self.store);
        let api = self.native_api.clone();
        let start_ctx = self.ctx.clone();
        let finish_ctx = self.ctx.clone();
        let start_active = self.wake.active_flag();
        let hidden = self.window_hidden.clone();
        let was_hidden = hidden.clone();
        self.session_target = Some(self.profile_dir());
        self.session_started = false;
        self.game_log.clear();
        self.notices.clear();
        self.session = Some(GameSession::start_with_callbacks(
            cfg,
            mc,
            api,
            move || {
                if hide {
                    hidden.store(true, Ordering::Relaxed);
                    start_active.store(false, Ordering::Relaxed);
                    start_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                    start_ctx.request_repaint();
                } else if start_active.load(Ordering::Relaxed) {
                    start_ctx.request_repaint();
                }
            },
            move || {
                if was_hidden.swap(false, Ordering::Relaxed) {
                    finish_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    finish_ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    finish_ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    finish_ctx.request_repaint();
                } else {
                    // A failure must be consumed even if the user minimized
                    // during preparation; this wakes logic without animating.
                    finish_ctx.request_repaint();
                }
            },
        ));
    }

    pub(super) fn drain_session(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        let lines = session.take_logs();
        let mut events = Vec::new();
        while let Some(event) = session.try_event() {
            events.push(event);
        }
        for line in lines {
            self.record_game_line(line);
        }
        let mut finished = false;
        for event in events {
            match event {
                GameEvent::Started { pid } => {
                    self.session_started = true;
                    let _ = pid;
                }
                GameEvent::Exited { success, code } => {
                    finished = true;
                    if success {
                        self.note("Minecraft closed.");
                    } else {
                        self.fail(format!(
                            "Minecraft exited with {}. Open the launch log for details.",
                            code.map(|code| code.to_string())
                                .unwrap_or_else(|| "no exit code".into())
                        ));
                    }
                }
                GameEvent::Failed(error) => {
                    finished = true;
                    self.fail(error);
                }
            }
        }
        if finished {
            self.session = None;
            self.session_target = None;
            self.session_started = false;
            self.refresh_inventory();
            // The game can change add-on settings itself (waypoints, HUD), so
            // re-read the contract before the launcher can save over it.
            self.refresh_saturn_page();
            self.refresh_native_mods();
        }
    }
}
