use super::*;

impl Launcher {
    /// Floating toasts, newest at the top of the stack. They slide in from the
    /// right, report how long they will stay, and never move the page.
    pub(super) fn ui_notices(&mut self, ctx: &egui::Context) {
        if self.notices.is_empty() {
            return;
        }
        let now = Instant::now();
        let reduced = self.cfg.reduced_motion || !self.active;
        let screen = ctx.content_rect();
        let width = 376.0;
        let x = (screen.right() - width - 24.0).max(screen.left() + 232.0);
        let mut dismissed = Vec::new();
        let mut expired = Vec::new();

        egui::Area::new(egui::Id::unique("saturn-notices"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::Pos2::new(x, 78.0))
            .interactable(true)
            .show(ctx, |ui| {
                ui.set_width(width);
                for notice in &self.notices {
                    let life = if notice.bad { 9.0 } else { 6.0 };
                    let age = now.saturating_duration_since(notice.at).as_secs_f32();
                    if age > life + 0.30 {
                        expired.push(notice.id);
                        continue;
                    }
                    let leaving = ((age - life) / 0.30).clamp(0.0, 1.0);
                    let enter = if reduced {
                        1.0
                    } else {
                        motion::spring(ctx, ui.scope_id().with(("toast-in", notice.id)), true, 0.24)
                    };
                    let alpha = enter * (1.0 - leaving);
                    let tone = if notice.bad { BAD } else { GOOD };
                    let title = notice_title(&notice.text, notice.bad);
                    let body = ui.painter().layout(
                        notice.text.clone(),
                        egui::FontId::proportional(12.0),
                        MUTED,
                        width - 92.0,
                    );
                    let height = (25.0 + body.size().y + 17.0).max(64.0);
                    let (base, _) = ui.allocate_exact_size(
                        Vec2::new(width, height),
                        egui::Sense::hover(),
                    );
                    let slide = (1.0 - enter) * 28.0 + leaving * 24.0;
                    let rect = base.translate(Vec2::new(slide, 0.0));
                    let painter = ui.painter();

                    motion::drop_shadow(painter, rect, 12.0, 0.45 + enter * 0.25);
                    painter.add(eframe::egui::epaint::RectShape::filled(
                        rect,
                        12.0,
                        SURFACE.gamma_multiply(0.97 * alpha),
                    ));
                    painter.add(eframe::egui::epaint::RectShape::stroke(
                        rect,
                        12.0,
                        Stroke::new(1.0, lerp_color(BORDER, tone, 0.22).gamma_multiply(alpha)),
                        egui::StrokeKind::Inside,
                    ));
                    // A tone bar and a soft light make the state readable at
                    // a glance without colouring the whole card.
                    painter.add(eframe::egui::epaint::RectShape::filled(
                        Rect::from_min_size(
                            Pos2::new(rect.left() + 1.0, rect.top() + 10.0),
                            Vec2::new(2.5, rect.height() - 20.0),
                        ),
                        1.25,
                        tone.gamma_multiply(alpha),
                    ));
                    motion::bloom(
                        painter,
                        Pos2::new(rect.left() + 28.0, rect.top() + 23.0),
                        30.0,
                        tone.gamma_multiply(0.10 * alpha),
                    );
                    let icon_center = Pos2::new(rect.left() + 28.0, rect.top() + 23.0);
                    painter.circle_filled(icon_center, 11.0, tone.gamma_multiply(0.18 * alpha));
                    if notice.bad {
                        notice_bang(painter, icon_center, tone.gamma_multiply(alpha));
                    } else {
                        notice_check(painter, icon_center, tone.gamma_multiply(alpha));
                    }
                    painter.text(
                        Pos2::new(rect.left() + 48.0, rect.top() + 9.0),
                        egui::Align2::LEFT_TOP,
                        title,
                        egui::FontId::proportional(12.5),
                        SILVER.gamma_multiply(alpha),
                    );
                    painter.galley(
                        Pos2::new(rect.left() + 48.0, rect.top() + 25.0),
                        body,
                        MUTED.gamma_multiply(alpha),
                    );

                    let close_rect = Rect::from_center_size(
                        Pos2::new(rect.right() - 22.0, rect.top() + 19.0),
                        Vec2::splat(22.0),
                    );
                    let close = ui
                        .interact(
                            close_rect,
                            ui.scope_id().with(("toast-close", notice.id)),
                            egui::Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let close_hover = motion::spring(
                        ctx,
                        ui.scope_id().with(("toast-close-hover", notice.id)),
                        close.hovered(),
                        0.12,
                    );
                    if close_hover > 0.01 {
                        painter.circle_filled(
                            close_rect.center(),
                            9.0,
                            RAISED.gamma_multiply(close_hover * alpha),
                        );
                    }
                    let ink = lerp_color(MUTED, SILVER, close_hover).gamma_multiply(alpha);
                    painter.line_segment(
                        [
                            Pos2::new(close_rect.center().x - 3.5, close_rect.center().y - 3.5),
                            Pos2::new(close_rect.center().x + 3.5, close_rect.center().y + 3.5),
                        ],
                        Stroke::new(1.2, ink),
                    );
                    painter.line_segment(
                        [
                            Pos2::new(close_rect.center().x + 3.5, close_rect.center().y - 3.5),
                            Pos2::new(close_rect.center().x - 3.5, close_rect.center().y + 3.5),
                        ],
                        Stroke::new(1.2, ink),
                    );
                    if close.clicked() {
                        dismissed.push(notice.id);
                    }

                    let remaining = (1.0 - age / life).clamp(0.0, 1.0);
                    let rail = Rect::from_min_size(
                        Pos2::new(rect.left() + 16.0, rect.bottom() - 6.0),
                        Vec2::new(rect.width() - 32.0, 2.0),
                    );
                    painter.rect_filled(rail, 1.0, BORDER.gamma_multiply(alpha));
                    painter.rect_filled(
                        Rect::from_min_size(
                            rail.min,
                            Vec2::new(rail.width() * remaining, rail.height()),
                        ),
                        1.0,
                        tone.gamma_multiply(0.55 * alpha),
                    );
                    ui.add_space(9.0);
                }
            });

        if !expired.is_empty() {
            self.notices.retain(|notice| !expired.contains(&notice.id));
        }
        if !dismissed.is_empty() {
            self.notices.retain(|notice| !dismissed.contains(&notice.id));
        }
        if !self.notices.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(if reduced {
                250
            } else {
                16
            }));
        }
    }
}

fn notice_title(text: &str, bad: bool) -> &'static str {
    if bad {
        return "Something went wrong";
    }
    let lower = text.to_ascii_lowercase();
    if lower.contains("saved") {
        "Saved"
    } else if lower.contains("installed") {
        "Installed"
    } else if lower.contains("updated") || lower.contains("enabled") || lower.contains("disabled") {
        "Updated"
    } else {
        "Done"
    }
}

fn notice_check(painter: &egui::Painter, center: Pos2, color: Color32) {
    painter.line_segment(
        [
            Pos2::new(center.x - 4.0, center.y + 0.5),
            Pos2::new(center.x - 1.0, center.y + 3.5),
        ],
        Stroke::new(1.5, color),
    );
    painter.line_segment(
        [
            Pos2::new(center.x - 1.0, center.y + 3.5),
            Pos2::new(center.x + 4.5, center.y - 3.0),
        ],
        Stroke::new(1.5, color),
    );
}

fn notice_bang(painter: &egui::Painter, center: Pos2, color: Color32) {
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - 5.0),
            Pos2::new(center.x, center.y + 1.5),
        ],
        Stroke::new(1.6, color),
    );
    painter.circle_filled(Pos2::new(center.x, center.y + 4.5), 1.1, color);
}
