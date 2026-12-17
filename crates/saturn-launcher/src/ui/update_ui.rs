//! The update surface: one modal with the release picture and changelog, and
//! a compact chip in the rail that keeps a background download visible while
//! the player keeps using the launcher.

use super::*;

impl Launcher {
    /// True while the chip has something to say.
    pub(super) fn update_active(&self) -> bool {
        self.update.is_some() || self.update_install.is_some() || self.update_ready.is_some()
    }

    /// The rail chip. It sits above Settings and grows a three-pixel download
    /// bar while the new build arrives.
    pub(super) fn ui_update_chip(&mut self, ui: &mut egui::Ui) {
        if !self.update_active() {
            return;
        }
        let ready = self.update_ready.is_some();
        let preview = preview_progress();
        let installing = self.update_install.is_some() || preview.is_some();
        let progress = self.update_install.as_ref().map(Job::snapshot).or_else(|| {
            preview.map(|fraction| Snapshot {
                title: "Updating Saturn".to_owned(),
                detail: format!("{:.0}% of the new build", fraction * 100.0),
                fraction: Some(fraction),
            })
        });
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 64.0), egui::Sense::click());
        let response = response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Update details");
        let ctx = ui.ctx().clone();
        let hover = motion::spring(&ctx, response.id.with("h"), response.hovered(), 0.15);
        let appear = motion::spring(&ctx, response.id.with("a"), true, 0.28);
        let flash = motion::click_flash(&ctx, response.id.with("f"), response.clicked());
        let rect = rect.translate(Vec2::new(0.0, (1.0 - appear) * 8.0));
        let painter = ui.painter().with_clip_rect(ui.max_rect().expand(12.0));

        painter.add(eframe::egui::epaint::RectShape::filled(
            rect,
            9.0,
            lerp_color(SURFACE, RAISED, hover),
        ));
        painter.add(eframe::egui::epaint::RectShape::stroke(
            rect,
            9.0,
            Stroke::new(
                1.0,
                if ready {
                    lerp_color(BORDER, GOOD, 0.55)
                } else {
                    lerp_color(BORDER, FAINT, hover * 0.6)
                },
            ),
            egui::StrokeKind::Inside,
        ));
        motion::flash(&painter, rect, 9.0, flash);
        // A quiet accent sweep makes the chip read as live while bytes arrive.
        if installing && !self.cfg.reduced_motion {
            let phase = motion::wave(&ctx, 1.1, 0.0);
            let sweep = Rect::from_min_size(
                rect.left_top(),
                Vec2::new(rect.width() * (0.25 + phase * 0.5), rect.height()),
            );
            painter.add(
                eframe::egui::epaint::RectShape::filled(
                    sweep.intersect(rect),
                    9.0,
                    ACCENT.gamma_multiply(0.05),
                )
                .with_blur_width(5.0),
            );
        }

        let moon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 25.0, rect.center().y),
            Vec2::splat(26.0),
        );
        if let Some(moon) = self.moon.as_ref().or(self.brand.as_ref()) {
            painter.image(
                moon.id(),
                moon_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        let title = if self.update_target.is_empty() {
            "Saturn update".to_owned()
        } else {
            format!("Saturn {}", self.update_target)
        };
        let state: String = if ready {
            "Ready to restart".to_owned()
        } else if let Some(snapshot) = &progress {
            match snapshot.fraction {
                Some(fraction) => format!("Downloading {:.0}%", fraction * 100.0),
                None => "Downloading".to_owned(),
            }
        } else {
            "Update available".to_owned()
        };
        painter.text(
            Pos2::new(rect.left() + 46.0, rect.center().y - 7.0),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(12.5),
            SILVER,
        );
        painter.text(
            Pos2::new(rect.left() + 46.0, rect.center().y + 10.0),
            egui::Align2::LEFT_CENTER,
            state,
            egui::FontId::proportional(10.0),
            if ready { GOOD } else { MUTED },
        );
        if let Some(snapshot) = &progress {
            let rail = Rect::from_min_size(
                Pos2::new(rect.left() + 10.0, rect.bottom() - 8.0),
                Vec2::new(rect.width() - 20.0, 3.0),
            );
            motion::progress_rail(
                &ctx,
                &painter,
                rail,
                snapshot.fraction,
                !self.cfg.reduced_motion && self.active,
            );
        }

        if response.clicked() {
            self.update_popup = true;
        }
        ui.add_space(6.0);
    }

    /// The modal: picture, version jump, the short changelog and one primary
    /// action. The footer turns into a progress row once the download starts.
    pub(super) fn ui_update_popup(&mut self, ctx: &egui::Context) {
        if !self.update_popup || !self.update_active() {
            self.update_popup = false;
            if !self.cfg.reduced_motion {
                ctx.animate_bool_with_time_and_easing(
                    egui::Id::unique("update-popup-in"),
                    false,
                    0.0,
                    motion::ease_out_cubic,
                );
            }
            return;
        }
        let ready = self.update_ready.clone();
        let preview = preview_progress();
        let busy = self.update_install.is_some() || preview.is_some();
        let snapshot = self.update_install.as_ref().map(Job::snapshot).or_else(|| {
            preview.map(|fraction| Snapshot {
                title: "Downloading update".to_owned(),
                detail: format!("{:.0}% of the new build", fraction * 100.0),
                fraction: Some(fraction),
            })
        });
        let notes = self.update_notes.clone();
        let target = if self.update_target.is_empty() {
            "the next release".to_owned()
        } else {
            self.update_target.clone()
        };
        let current = std::env::var("SATURN_PREVIEW_RUNNING")
            .unwrap_or_else(|_| saturn_launcher::update::current_version().to_owned());
        let game_running = self.session.is_some();
        let appear = motion::spring(ctx, egui::Id::unique("update-popup-in"), true, 0.30);
        let appear = if self.cfg.reduced_motion { 1.0 } else { appear };
        let time = ctx.input(|input| input.time) as f32;
        let mut close = false;
        let mut download = false;
        let mut restart = false;
        let response = egui::Modal::new(egui::Id::unique("saturn-update-popup"))
            .backdrop_color(Color32::from_black_alpha((150.0 * appear) as u8))
            .frame(
                egui::Frame::NONE
                    .fill(SURFACE)
                    .corner_radius(14.0)
                    .stroke(Stroke::new(1.0, BORDER))
                    .inner_margin(0),
            )
            .show(ctx, |ui| {
                ui.set_width(540.0);
                ui.scope(|ui| {
                    ui.multiply_opacity(appear);
                    let hero_h = 124.0;
                    let (hero, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), hero_h),
                        egui::Sense::hover(),
                    );
                    let painter = ui.painter();
                    let clip = painter.with_clip_rect(Rect::from_min_max(
                        Pos2::new(hero.left() + 16.0, hero.top() + 14.0),
                        Pos2::new(hero.right() - 16.0, hero.bottom()),
                    ));
                    // The banner is only the moon and a dark dust field; no
                    // plate, glow or headline sits behind or around it.
                    let hash = |seed: f32| (seed.sin() * 43_758.547).fract().abs();
                    for i in 0..26 {
                        let s = i as f32;
                        let y = hero.top() + 18.0 + hash(s + 1.0) * (hero.height() - 36.0);
                        let x = hero.left()
                            + 16.0
                            + (hash(s + 2.0) * (hero.width() - 32.0)
                                + time * (1.6 + hash(s + 3.0) * 4.0))
                                .rem_euclid(hero.width() - 32.0);
                        let twinkle = 0.4
                            + 0.6
                                * (time * (0.6 + hash(s + 4.0)) + hash(s + 5.0) * 6.0)
                                    .sin()
                                    .abs();
                        clip.rect_filled(
                            Rect::from_center_size(
                                Pos2::new(x, y),
                                Vec2::splat(0.7 + hash(s + 6.0) * 1.3),
                            ),
                            1.0,
                            if i % 5 == 0 {
                                ACCENT.gamma_multiply(0.14 * twinkle)
                            } else {
                                SILVER.gamma_multiply(0.08 * twinkle)
                            },
                        );
                    }
                    let moon_center = Pos2::new(
                        hero.left() + 70.0,
                        hero.top() + 62.0 + (time * 0.55).sin() * 2.0,
                    );
                    let pop = motion::ease_out_back(appear.min(1.0));
                    let moon = 88.0 * (0.94 + 0.06 * pop);
                    let moon_rect = Rect::from_center_size(moon_center, Vec2::splat(moon));
                    if let Some(texture) = self.moon.as_ref().or(self.brand.as_ref()) {
                        painter.image(
                            texture.id(),
                            moon_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("New Version Available")
                                .size(22.0)
                                .strong()
                                .color(SILVER),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(&target)
                                .size(34.0)
                                .strong()
                                .color(ACCENT),
                        );
                        ui.add_space(4.0);
                        let state = if busy {
                            "Downloading in the background"
                        } else if ready.is_some() {
                            "Ready on disk, restart to finish"
                        } else {
                            "A new build is ready to download"
                        };
                        ui.label(
                            egui::RichText::new(format!("Running {current}  ·  {state}"))
                                .size(11.5)
                                .color(MUTED),
                        );
                    });
                });
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("WHAT'S NEW")
                                .size(9.0)
                                .color(FAINT)
                                .strong(),
                        );
                        ui.add_space(8.0);
                        let fallback = [
                            "A faster, cleaner launcher.",
                            "Fixes and polish across the client.",
                        ];
                        let lines: Vec<&str> = if notes.is_empty() {
                            fallback.to_vec()
                        } else {
                            notes.iter().map(String::as_str).collect()
                        };
                        for line in lines {
                            changelog_row(ui, line);
                        }
                    });
                });
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    let line = Rect::from_min_size(
                        Pos2::new(ui.cursor().left(), ui.cursor().top()),
                        Vec2::new(540.0 - 48.0, 1.0),
                    );
                    ui.painter().rect_filled(line, 0.0, BORDER);
                    ui.allocate_exact_size(Vec2::new(1.0, 1.0), egui::Sense::hover());
                });
                ui.add_space(12.0);
                if let Some(snapshot) = &snapshot {
                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(&snapshot.title)
                                    .size(11.5)
                                    .color(ACCENT),
                            );
                            let (bar, _) =
                                ui.allocate_exact_size(Vec2::new(492.0, 4.0), egui::Sense::hover());
                            motion::progress_rail(
                                ui.ctx(),
                                ui.painter(),
                                bar,
                                snapshot.fraction,
                                !self.cfg.reduced_motion && self.active,
                            );
                            ui.label(
                                egui::RichText::new(&snapshot.detail)
                                    .size(10.0)
                                    .color(FAINT),
                            );
                        });
                    });
                    ui.add_space(14.0);
                }
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    if button(ui, "Later").clicked() {
                        close = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(24.0);
                        if ready.is_some() {
                            let enabled = !game_running;
                            if primary(ui, "Restart to update", enabled).clicked() && enabled {
                                restart = true;
                            }
                            if game_running {
                                ui.label(
                                    egui::RichText::new("Close the game first")
                                        .size(10.0)
                                        .color(FAINT),
                                );
                            }
                        } else if busy {
                            if button(ui, "Hide").clicked() {
                                close = true;
                            }
                        } else if primary(ui, "Download update", true).clicked() {
                            download = true;
                        }
                    });
                });
                ui.add_space(18.0);
                ui.painter().rect_stroke(
                    ui.min_rect(),
                    14.0,
                    Stroke::new(1.0, ACCENT.gamma_multiply(0.10)),
                    egui::StrokeKind::Inside,
                );
            });
        if response.should_close() {
            close = true;
        }
        if close {
            self.update_popup = false;
        }
        if download {
            if let Some(update) = self.update.clone() {
                self.start_update(update);
            }
        }
        if restart {
            if let Some(exe) = ready {
                match saturn_launcher::update::restart(&exe) {
                    Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(error) => self.fail(error),
                }
            }
        }
        if self.update_popup && !self.cfg.reduced_motion && self.active {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
    }
}

fn preview_progress() -> Option<f32> {
    std::env::var("SATURN_PREVIEW_PROGRESS")
        .ok()?
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(0.0, 1.0))
}

fn changelog_row(ui: &mut egui::Ui, text: &str) {
    let galley = ui.painter().layout(
        text.to_owned(),
        egui::FontId::proportional(12.0),
        MUTED,
        476.0,
    );
    let height = galley.size().y + 6.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(492.0, height), egui::Sense::hover());
    let painter = ui.painter();
    painter.circle_filled(
        Pos2::new(rect.left() + 3.0, rect.top() + 6.0),
        2.2,
        ACCENT.gamma_multiply(0.85),
    );
    painter.galley(
        Pos2::new(rect.left() + 14.0, rect.top()),
        galley,
        MUTED,
    );
}
