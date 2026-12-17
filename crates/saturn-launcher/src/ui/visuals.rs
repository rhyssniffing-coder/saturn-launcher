use super::motion;
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, Vec2};

pub(super) const BACKGROUND: Color32 = Color32::from_rgb(16, 17, 20);
pub(super) const RAIL: Color32 = Color32::from_rgb(12, 13, 16);
pub(super) const SURFACE: Color32 = Color32::from_rgb(24, 26, 30);
pub(super) const RAISED: Color32 = Color32::from_rgb(33, 36, 41);
pub(super) const BORDER: Color32 = Color32::from_rgb(45, 48, 53);
pub(super) const SILVER: Color32 = Color32::from_rgb(232, 235, 238);
pub(super) const MUTED: Color32 = Color32::from_rgb(152, 158, 166);
pub(super) const FAINT: Color32 = Color32::from_rgb(106, 113, 122);
pub(super) const ACCENT: Color32 = Color32::from_rgb(160, 190, 202);
pub(super) const GOOD: Color32 = Color32::from_rgb(150, 194, 164);
pub(super) const WARN: Color32 = Color32::from_rgb(206, 179, 132);
pub(super) const BAD: Color32 = Color32::from_rgb(220, 145, 143);

/// Selected row / tab fill: one step above RAISED.
pub(super) const SELECTED: Color32 = Color32::from_rgb(41, 45, 51);
/// Recessed fill for disabled controls and wells.
pub(super) const SUNKEN: Color32 = Color32::from_rgb(19, 21, 25);

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Play,
    Versions,
    Mods,
    Moon,
    Settings,
    Discord,
    Folder,
    Log,
    Check,
    Search,
    Server,
}

pub(super) fn icon(painter: &egui::Painter, rect: Rect, kind: Icon, color: Color32) {
    let rect = Rect::from_center_size(rect.center(), Vec2::splat(rect.width().min(rect.height())));
    let at = |x: f32, y: f32| -> Pos2 { rect.min + Vec2::new(x * rect.width(), y * rect.height()) };
    let stroke = Stroke::new(1.45, color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([at(a.0, a.1), at(b.0, b.1)], stroke);
    };
    match kind {
        Icon::Play => {
            painter.add(Shape::closed_line(
                vec![at(0.29, 0.15), at(0.81, 0.5), at(0.29, 0.85)],
                stroke,
            ));
        }
        Icon::Versions => {
            for y in [0.18, 0.42, 0.66] {
                painter.rect_stroke(
                    Rect::from_min_max(at(0.15, y), at(0.85, y + 0.15)),
                    2.0,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
        Icon::Mods => {
            for (x, y) in [(0.13, 0.13), (0.57, 0.13), (0.13, 0.57), (0.57, 0.57)] {
                painter.rect_stroke(
                    Rect::from_min_max(at(x, y), at(x + 0.3, y + 0.3)),
                    2.0,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
        Icon::Moon => {
            let outer = [
                (0.62, 0.08),
                (0.39, 0.12),
                (0.2, 0.28),
                (0.13, 0.5),
                (0.21, 0.72),
                (0.4, 0.87),
                (0.63, 0.89),
                (0.84, 0.75),
                (0.65, 0.77),
                (0.45, 0.67),
                (0.34, 0.48),
                (0.36, 0.28),
            ];
            painter.add(Shape::closed_line(
                outer.into_iter().map(|p| at(p.0, p.1)).collect(),
                stroke,
            ));
        }
        Icon::Settings => {
            line((0.13, 0.25), (0.87, 0.25));
            line((0.13, 0.5), (0.87, 0.5));
            line((0.13, 0.75), (0.87, 0.75));
            for (x, y) in [(0.35, 0.25), (0.67, 0.5), (0.43, 0.75)] {
                painter.rect_filled(
                    Rect::from_center_size(at(x, y), Vec2::new(4.0, 6.0)),
                    1.0,
                    color,
                );
            }
        }
        Icon::Discord => {
            painter.add(Shape::closed_line(
                vec![
                    at(0.25, 0.22),
                    at(0.4, 0.17),
                    at(0.6, 0.17),
                    at(0.75, 0.22),
                    at(0.91, 0.72),
                    at(0.73, 0.81),
                    at(0.66, 0.73),
                    at(0.34, 0.73),
                    at(0.27, 0.81),
                    at(0.09, 0.72),
                ],
                stroke,
            ));
            painter.circle_filled(at(0.36, 0.5), 1.8, color);
            painter.circle_filled(at(0.64, 0.5), 1.8, color);
        }
        Icon::Folder => {
            painter.add(Shape::closed_line(
                vec![
                    at(0.12, 0.24),
                    at(0.4, 0.24),
                    at(0.49, 0.36),
                    at(0.88, 0.36),
                    at(0.88, 0.8),
                    at(0.12, 0.8),
                ],
                stroke,
            ));
        }
        Icon::Log => {
            line((0.18, 0.25), (0.38, 0.43));
            line((0.38, 0.43), (0.18, 0.61));
            line((0.48, 0.69), (0.82, 0.69));
        }
        Icon::Check => {
            line((0.15, 0.5), (0.39, 0.74));
            line((0.39, 0.74), (0.85, 0.24));
        }
        Icon::Search => {
            painter.circle_stroke(at(0.41, 0.41), rect.width() * 0.25, stroke);
            line((0.61, 0.61), (0.86, 0.86));
        }
        Icon::Server => {
            // Two rack units with a status light each.
            for y in [0.18, 0.54] {
                painter.rect_stroke(
                    Rect::from_min_max(at(0.14, y), at(0.86, y + 0.28)),
                    2.0,
                    stroke,
                    egui::StrokeKind::Inside,
                );
                painter.circle_filled(at(0.25, y + 0.14), 1.7, color);
                line((0.4, y + 0.14), (0.76, y + 0.14));
            }
        }
    }
}

pub(super) fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_premultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

/// Navigation icons use their own small colour vocabulary; the rest of the UI
/// keeps the neutral line set.
fn nav_icon(
    painter: &egui::Painter,
    rect: Rect,
    kind: Icon,
    base: Color32,
    moon: Option<&egui::TextureHandle>,
) {
    let rect = Rect::from_center_size(rect.center(), Vec2::splat(rect.width().min(rect.height())));
    let at = |x: f32, y: f32| -> Pos2 { rect.min + Vec2::new(x * rect.width(), y * rect.height()) };
    const BLUE: Color32 = Color32::from_rgb(105, 158, 255);
    const CYAN: Color32 = Color32::from_rgb(115, 214, 240);
    const PURPLE: Color32 = Color32::from_rgb(178, 132, 255);
    const AMBER: Color32 = Color32::from_rgb(240, 180, 102);
    const GREEN: Color32 = Color32::from_rgb(126, 211, 154);
    match kind {
        Icon::Play => {
            painter.add(Shape::convex_polygon(
                vec![at(0.28, 0.14), at(0.83, 0.5), at(0.28, 0.86)],
                GREEN.gamma_multiply(0.95),
                Stroke::NONE,
            ));
        }
        Icon::Versions => {
            for (index, (y, tone)) in [(0.16, BLUE), (0.40, CYAN), (0.64, BLUE)]
                .into_iter()
                .enumerate()
            {
                let card = Rect::from_min_max(at(0.13, y), at(0.87, y + 0.18));
                painter.add(eframe::egui::epaint::RectShape::filled(
                    card,
                    2.0,
                    tone.gamma_multiply(if index == 1 { 0.26 } else { 0.16 }),
                ));
                painter.add(eframe::egui::epaint::RectShape::stroke(
                    card,
                    2.0,
                    Stroke::new(1.2, tone.gamma_multiply(0.9)),
                    egui::StrokeKind::Inside,
                ));
            }
        }
        Icon::Mods => {
            for (i, (x, y, tone)) in [
                (0.13, 0.13, PURPLE),
                (0.57, 0.13, CYAN),
                (0.13, 0.57, AMBER),
                (0.57, 0.57, PURPLE),
            ]
            .into_iter()
            .enumerate()
            {
                let tile = Rect::from_min_max(at(x, y), at(x + 0.30, y + 0.30));
                painter.add(eframe::egui::epaint::RectShape::filled(
                    tile,
                    2.5,
                    tone.gamma_multiply(if i == 0 { 0.42 } else { 0.18 }),
                ));
                painter.add(eframe::egui::epaint::RectShape::stroke(
                    tile,
                    2.5,
                    Stroke::new(1.1, tone.gamma_multiply(0.85)),
                    egui::StrokeKind::Inside,
                ));
            }
        }
        Icon::Server => {
            for (y, led) in [(0.18, GREEN), (0.54, AMBER)] {
                let rack = Rect::from_min_max(at(0.14, y), at(0.86, y + 0.28));
                painter.add(eframe::egui::epaint::RectShape::filled(
                    rack,
                    2.0,
                    led.gamma_multiply(0.10),
                ));
                painter.add(eframe::egui::epaint::RectShape::stroke(
                    rack,
                    2.0,
                    Stroke::new(1.2, AMBER.gamma_multiply(0.65)),
                    egui::StrokeKind::Inside,
                ));
                painter.circle_filled(at(0.25, y + 0.14), 1.7, led);
                painter.line_segment(
                    [at(0.4, y + 0.14), at(0.76, y + 0.14)],
                    Stroke::new(1.2, AMBER.gamma_multiply(0.55)),
                );
            }
        }
        Icon::Moon => {
            if let Some(texture) = moon {
                painter.image(
                    texture.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::from_rgb(174, 214, 255),
                );
            } else {
                icon(painter, rect, kind, CYAN);
            }
        }
        Icon::Discord => {
            icon(
                painter,
                rect,
                kind,
                Color32::from_rgb(128, 146, 255).gamma_multiply(0.95),
            );
        }
        _ => icon(painter, rect, kind, base),
    }
}

pub(super) fn nav(
    ui: &mut egui::Ui,
    label: &str,
    kind: Icon,
    selected: bool,
    moon: Option<&egui::TextureHandle>,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered(), 0.16);
    let on = motion::spring(&ctx, response.id.with("s"), selected, 0.22);
    let flash = motion::click_flash(&ctx, response.id.with("f"), response.clicked());
    let painter = ui.painter();

    if hover > 0.01 || on > 0.01 {
        motion::surface(painter, rect, 9.0, hover * (1.0 - on), on);
    }
    motion::flash(painter, rect, 9.0, flash);

    // The selected pill is marked by a crisp accent bar at its left edge.
    if on > 0.01 {
        let bar = Rect::from_center_size(
            Pos2::new(rect.left() + 2.0, rect.center().y),
            Vec2::new(2.5, (rect.height() - 16.0) * on),
        );
        painter.add(eframe::egui::epaint::RectShape::filled(bar, 1.25, ACCENT));
    }

    let color = lerp_color(MUTED, SILVER, hover.max(on));
    let icon_rect =
        Rect::from_center_size(rect.left_center() + Vec2::new(24.0, 0.0), Vec2::splat(17.0));
    nav_icon(
        painter,
        icon_rect,
        kind,
        if on > 0.5 { lerp_color(color, ACCENT, on) } else { color },
        moon,
    );
    painter.text(
        rect.left_center() + Vec2::new(45.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        color,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Tab, ui.is_enabled(), selected, label)
    });
    response
}

/// Spring-lit solid background for list rows, clipped so nothing bleeds into
/// the neighbouring row. Returns (hover, on) for lighting text to match.
pub(super) fn row_surface(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    hovered: bool,
    selected: bool,
) -> (f32, f32) {
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, id.with("h"), hovered, 0.16);
    let on = motion::spring(&ctx, id.with("s"), selected, 0.24);
    let painter = ui.painter().with_clip_rect(rect);
    let row = rect.shrink2(Vec2::new(0.0, 1.5));
    if hover > 0.01 || on > 0.01 {
        motion::surface(&painter, row, 9.0, hover * (1.0 - on), on);
    }
    if on > 0.01 {
        let bar = Rect::from_center_size(
            Pos2::new(row.left() + 2.0, row.center().y),
            Vec2::new(2.5, (row.height() - 18.0) * on),
        );
        painter.add(eframe::egui::epaint::RectShape::filled(bar, 1.25, ACCENT));
    }
    (hover, on)
}

/// The backdrop: a quiet vertical wash and slow-rising pixel dust, a nod to
/// the blocky world this launcher launches. With motion off the dust holds
/// still instead of vanishing, so the theme stays put.
pub(super) fn ambient(ctx: &egui::Context, painter: &egui::Painter, rect: Rect, motion_on: bool) {
    motion::gradient(
        painter,
        rect,
        Color32::from_rgb(20, 22, 26),
        Color32::from_rgb(13, 14, 17),
    );
    let t = if motion_on {
        ctx.input(|i| i.time) as f32
    } else {
        0.0
    };
    for d in dust() {
        let sway = (t * 0.25 + d.phase).sin() * 9.0;
        let travel = d.travel_frac * rect.height() + t * d.speed;
        let y = rect.bottom() - travel.rem_euclid(rect.height());
        let x = rect.left() + d.x_frac * rect.width() + sway;
        let alpha = if motion_on { d.alpha } else { d.alpha / 2 };
        let color = if d.accent {
            Color32::from_rgba_unmultiplied(160, 190, 202, alpha.saturating_add(6))
        } else {
            Color32::from_rgba_unmultiplied(152, 158, 166, alpha)
        };
        painter.rect_filled(Rect::from_center_size(Pos2::new(x, y), Vec2::splat(d.size)), 0.0, color);
    }
}

struct Dust {
    speed: f32,
    size: f32,
    x_frac: f32,
    phase: f32,
    travel_frac: f32,
    alpha: u8,
    accent: bool,
}

/// Particle traits are fixed at birth; only position depends on the frame.
fn dust() -> &'static [Dust; 36] {
    static DUST: std::sync::OnceLock<[Dust; 36]> = std::sync::OnceLock::new();
    DUST.get_or_init(|| {
        let hash = |seed: f32| (seed.sin() * 43_758.547).fract().abs();
        std::array::from_fn(|i| {
            let s = i as f32;
            Dust {
                speed: 5.0 + hash(s + 2.0) * 11.0,
                size: 1.5 + hash(s + 3.0) * 2.5,
                x_frac: hash(s + 1.0),
                phase: hash(s + 4.0) * std::f32::consts::TAU,
                travel_frac: hash(s + 5.0),
                alpha: (8.0 + hash(s + 6.0) * 16.0) as u8,
                accent: hash(s + 7.0) > 0.82,
            }
        })
    })
}

pub(super) fn search_box(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    width: f32,
) -> egui::Response {
    let (rect, outer) = ui.allocate_exact_size(Vec2::new(width.max(150.0), 34.0), egui::Sense::hover());
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, outer.id.with("search-hover"), outer.hovered(), 0.12);
    let painter = ui.painter().clone();
    painter.add(eframe::egui::epaint::RectShape::filled(
        rect,
        9.0,
        lerp_color(SUNKEN, RAISED, hover * 0.55),
    ));
    painter.add(eframe::egui::epaint::RectShape::stroke(
        rect,
        9.0,
        Stroke::new(1.0, lerp_color(BORDER, FAINT, hover)),
        egui::StrokeKind::Inside,
    ));
    icon(
        &painter,
        Rect::from_center_size(
            Pos2::new(rect.left() + 17.0, rect.center().y),
            Vec2::splat(14.0),
        ),
        Icon::Search,
        lerp_color(FAINT, MUTED, hover),
    );
    let clear_w = if value.is_empty() { 0.0 } else { 24.0 };
    let text_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 31.0, rect.top() + 7.0),
        Pos2::new(rect.right() - 9.0 - clear_w, rect.bottom() - 7.0),
    );
    let response = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(text_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.add(
                    egui::TextEdit::singleline(value)
                        .frame(egui::Frame::NONE)
                        .hint_text(hint)
                        .desired_width(text_rect.width()),
                )
            },
        )
        .inner;
    let mut response = response;
    if !value.is_empty() {
        let clear = Rect::from_center_size(
            Pos2::new(rect.right() - 17.0, rect.center().y),
            Vec2::splat(18.0),
        );
        let hit = ui.interact(clear, outer.id.with("search-clear"), egui::Sense::click());
        let ink = if hit.hovered() { SILVER } else { FAINT };
        let stroke = Stroke::new(1.2, ink);
        ui.painter().line_segment(
            [
                clear.center() + Vec2::new(-3.5, -3.5),
                clear.center() + Vec2::new(3.5, 3.5),
            ],
            stroke,
        );
        ui.painter().line_segment(
            [
                clear.center() + Vec2::new(3.5, -3.5),
                clear.center() + Vec2::new(-3.5, 3.5),
            ],
            stroke,
        );
        if hit.clicked() {
            value.clear();
            response.mark_changed();
        }
    }
    if response.has_focus() {
        ui.painter().add(eframe::egui::epaint::RectShape::stroke(
            rect,
            9.0,
            Stroke::new(1.3, ACCENT),
            egui::StrokeKind::Inside,
        ));
    }
    response
}

/// A pill track of mutually exclusive choices. Returns the clicked index.
pub(super) fn segmented_group(ui: &mut egui::Ui, entries: &[(&str, bool)]) -> Option<usize> {
    if entries.is_empty() {
        return None;
    }
    let font = egui::FontId::proportional(11.5);
    let widths: Vec<f32> = entries
        .iter()
        .map(|(label, _)| {
            ui.painter()
                .layout_no_wrap((*label).to_owned(), font.clone(), Color32::PLACEHOLDER)
                .size()
                .x
                + 22.0
        })
        .collect();
    let height = 28.0;
    let width: f32 = widths.iter().sum::<f32>() + 6.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered(), 0.12);
    let painter = ui.painter();
    painter.add(eframe::egui::epaint::RectShape::filled(
        rect,
        8.0,
        lerp_color(SURFACE, RAISED, hover * 0.5),
    ));
    painter.add(eframe::egui::epaint::RectShape::stroke(
        rect,
        8.0,
        Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    ));
    let pointer = response.interact_pointer_pos();
    let mut clicked = None;
    let mut x = rect.left() + 3.0;
    for (index, (label, selected)) in entries.iter().enumerate() {
        let seg = Rect::from_min_size(
            Pos2::new(x, rect.top() + 3.0),
            Vec2::new(widths[index], height - 6.0),
        );
        let hot = pointer.is_some_and(|p| seg.contains(p));
        if hot {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if *selected {
            painter.add(eframe::egui::epaint::RectShape::filled(
                seg,
                6.0,
                lerp_color(Color32::from_rgb(216, 226, 231), Color32::WHITE, hover * 0.35),
            ));
        } else if hot {
            painter.add(eframe::egui::epaint::RectShape::filled(
                seg,
                6.0,
                Color32::from_white_alpha(8),
            ));
        }
        painter.text(
            seg.center(),
            egui::Align2::CENTER_CENTER,
            *label,
            font.clone(),
            if *selected {
                BACKGROUND
            } else if hot {
                SILVER
            } else {
                MUTED
            },
        );
        if response.clicked() && hot {
            clicked = Some(index);
        }
        x += widths[index];
    }
    clicked
}

/// A filter pill that toggles a state instead of opening a menu.
pub(super) fn filter_toggle_pill(
    ui: &mut egui::Ui,
    label: &str,
    on: bool,
) -> egui::Response {
    let font = egui::FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let width = galley.size().x + 40.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 28.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered(), 0.12);
    let painter = ui.painter();
    painter.add(eframe::egui::epaint::RectShape::filled(
        rect,
        8.0,
        if on {
            lerp_color(RAISED, SELECTED, hover)
        } else {
            lerp_color(SURFACE, RAISED, hover)
        },
    ));
    painter.add(eframe::egui::epaint::RectShape::stroke(
        rect,
        8.0,
        Stroke::new(
            1.0,
            if on {
                lerp_color(ACCENT.gamma_multiply(0.5), ACCENT, hover)
            } else {
                lerp_color(BORDER, FAINT, hover)
            },
        ),
        egui::StrokeKind::Inside,
    ));
    painter.circle_filled(
        Pos2::new(rect.left() + 13.0, rect.center().y),
        2.6,
        if on { GOOD } else { FAINT },
    );
    painter.galley(
        Pos2::new(rect.left() + 22.0, rect.center().y - galley.size().y / 2.0),
        galley,
        if on {
            SILVER
        } else {
            lerp_color(MUTED, SILVER, hover)
        },
    );
    response
}

/// A compact dropdown pill with a chevron. Pair it with `Popup::menu`.
pub(super) fn filter_pill(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let font = egui::FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let width = galley.size().x + 36.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 28.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered(), 0.12);
    let painter = ui.painter();
    painter.add(eframe::egui::epaint::RectShape::filled(
        rect,
        8.0,
        lerp_color(SURFACE, RAISED, hover),
    ));
    painter.add(eframe::egui::epaint::RectShape::stroke(
        rect,
        8.0,
        Stroke::new(1.0, lerp_color(BORDER, FAINT, hover)),
        egui::StrokeKind::Inside,
    ));
    painter.galley(
        Pos2::new(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0),
        galley,
        lerp_color(MUTED, SILVER, hover),
    );
    let cx = rect.right() - 15.0;
    let cy = rect.center().y;
    let ink = lerp_color(FAINT, SILVER, hover);
    painter.line_segment(
        [Pos2::new(cx - 3.5, cy - 1.5), Pos2::new(cx, cy + 2.0)],
        Stroke::new(1.2, ink),
    );
    painter.line_segment(
        [Pos2::new(cx, cy + 2.0), Pos2::new(cx + 3.5, cy - 1.5)],
        Stroke::new(1.2, ink),
    );
    response
}

/// A round icon control for toolbars (search, filters).
pub(super) fn round_icon_button(ui: &mut egui::Ui, kind: Icon, enabled: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), egui::Sense::click());
    let response = response.on_hover_cursor(if enabled {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::Default
    });
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered() && enabled, 0.12);
    let press = motion::spring(&ctx, response.id.with("p"), response.is_pointer_button_down_on() && enabled, 0.09);
    let rect = rect.shrink(press * 1.5);
    if hover > 0.01 {
        motion::control_face(ui.painter(), rect, 8.0, hover, press);
    }
    icon(
        ui.painter(),
        rect.shrink(9.0),
        kind,
        if enabled {
            lerp_color(MUTED, SILVER, hover)
        } else {
            FAINT
        },
    );
    response
}

/// A round refresh control. `spinning` rotates the arrow while a fetch runs.
pub(super) fn refresh_button(ui: &mut egui::Ui, spinning: bool, enabled: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), egui::Sense::click());
    let response = response.on_hover_cursor(if enabled {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::Default
    });
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered() && enabled, 0.12);
    let press = motion::spring(&ctx, response.id.with("p"), response.is_pointer_button_down_on() && enabled, 0.09);
    let rect = rect.shrink(press * 1.5);
    if hover > 0.01 {
        motion::control_face(ui.painter(), rect, 8.0, hover, press);
    }
    let ink = if !enabled {
        FAINT
    } else if spinning {
        ACCENT
    } else {
        lerp_color(MUTED, SILVER, hover)
    };
    let center = rect.center();
    let radius = 7.0;
    let angle = if spinning {
        ui.input(|input| input.time) as f32 * 3.2
    } else {
        0.0
    };
    let points: Vec<Pos2> = (0..=22)
        .map(|i| {
            let a = angle + 0.35 + i as f32 / 22.0 * std::f32::consts::TAU * 0.78;
            center + Vec2::new(a.cos(), a.sin()) * radius
        })
        .collect();
    ui.painter().add(Shape::line(points.clone(), Stroke::new(1.5, ink)));
    if let (Some(tip), Some(prev)) = (points.last(), points.get(points.len() - 2)) {
        let dir = (*tip - *prev).normalized();
        let normal = Vec2::new(-dir.y, dir.x);
        ui.painter().line_segment(
            [*tip, *tip - dir * 4.0 + normal * 3.2],
            Stroke::new(1.5, ink),
        );
        ui.painter().line_segment(
            [*tip, *tip - dir * 4.0 - normal * 3.2],
            Stroke::new(1.5, ink),
        );
    }
    if spinning {
        ui.ctx().request_repaint();
    }
    response
}

pub(super) fn button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let font = egui::FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::PLACEHOLDER);
    let size = Vec2::new(galley.size().x + 26.0, 30.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered(), 0.14);
    let press = motion::spring(&ctx, response.id.with("p"), response.is_pointer_button_down_on(), 0.09);
    let flash = motion::click_flash(&ctx, response.id.with("f"), response.clicked());
    let rect = rect.shrink(press * 1.5).translate(Vec2::new(0.0, press * 0.5));
    let painter = ui.painter();
    motion::control_face(painter, rect, 7.0, hover, press);
    motion::flash(painter, rect, 7.0, flash);
    painter.galley(
        Pos2::new(rect.center().x - galley.size().x / 2.0, rect.center().y - galley.size().y / 2.0),
        galley,
        lerp_color(MUTED, SILVER, hover),
    );
    response
}

pub(super) fn primary(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let font = egui::FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::PLACEHOLDER);
    let size = Vec2::new((galley.size().x + 34.0).max(84.0), 32.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response
        .on_hover_cursor(if enabled {
            egui::CursorIcon::PointingHand
        } else {
            egui::CursorIcon::Default
        });
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered() && enabled, 0.14);
    let press = motion::spring(
        &ctx,
        response.id.with("p"),
        response.is_pointer_button_down_on() && enabled,
        0.09,
    );
    let flash = motion::click_flash(&ctx, response.id.with("f"), response.clicked() && enabled);
    let rect = rect.shrink(press * 1.5).translate(Vec2::new(0.0, press * 0.5));
    let painter = ui.painter();
    if enabled {
        motion::drop_shadow(painter, rect, 7.0, 0.5 + hover * 0.7 - press * 0.35);
        painter.add(eframe::egui::epaint::RectShape::filled(
            rect,
            7.0,
            lerp_color(Color32::from_rgb(214, 226, 231), Color32::WHITE, hover * (1.0 - press * 0.6)),
        ));
        motion::flash(painter, rect, 7.0, flash);
    } else {
        painter.add(eframe::egui::epaint::RectShape::filled(rect, 7.0, SUNKEN));
        painter.add(eframe::egui::epaint::RectShape::stroke(
            rect,
            7.0,
            Stroke::new(1.0, BORDER),
            egui::StrokeKind::Inside,
        ));
    }
    painter.galley(
        Pos2::new(rect.center().x - galley.size().x / 2.0, rect.center().y - galley.size().y / 2.0),
        galley,
        if enabled { BACKGROUND } else { FAINT },
    );
    response
}

pub(super) fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = Vec2::new(40.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response = response.on_hover_cursor(egui::CursorIcon::PointingHand);

    let ctx = ui.ctx().clone();
    let how_on = motion::spring(&ctx, response.id.with("t"), *on, 0.18);
    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered(), 0.14);
    let painter = ui.painter();

    let track = lerp_color(
        Color32::from_rgb(30, 33, 38),
        Color32::from_rgb(52, 132, 88),
        how_on,
    );
    painter.add(eframe::egui::epaint::RectShape::filled(rect, 11.0, track));
    painter.add(eframe::egui::epaint::RectShape::stroke(
        rect,
        11.0,
        Stroke::new(1.0, lerp_color(BORDER, FAINT, hover)),
        egui::StrokeKind::Inside,
    ));

    let x_center = rect.min.x + 11.0 + how_on * (rect.width() - 22.0);
    let thumb = Pos2::new(x_center, rect.center().y);
    painter.circle_filled(thumb, 7.5, lerp_color(MUTED, SILVER, how_on));
    painter.circle_filled(thumb, 3.0, Color32::from_white_alpha(70));

    response
}

pub(super) fn status_badge(ui: &mut egui::Ui, active: bool, text: &str) {
    let font = egui::FontId::proportional(10.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER);
    let size = Vec2::new(galley.size().x + 22.0, 19.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter();
    let tone = if active { GOOD } else { FAINT };
    painter.add(eframe::egui::epaint::RectShape::filled(
        rect,
        5.0,
        lerp_color(SURFACE, tone, if active { 0.16 } else { 0.08 }),
    ));
    painter.add(eframe::egui::epaint::RectShape::stroke(
        rect,
        5.0,
        Stroke::new(1.0, lerp_color(BORDER, tone, if active { 0.4 } else { 0.15 })),
        egui::StrokeKind::Inside,
    ));
    painter.circle_filled(Pos2::new(rect.left() + 9.0, rect.center().y), 2.6, tone);
    painter.galley(
        Pos2::new(rect.left() + 15.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tone,
    );
}


pub(super) fn pill_tab(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    let font = egui::FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::PLACEHOLDER);
    let size = Vec2::new(galley.size().x + 26.0, 30.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered(), 0.14);
    let on = motion::spring(&ctx, response.id.with("s"), selected, 0.2);
    let flash = motion::click_flash(&ctx, response.id.with("f"), response.clicked());
    let painter = ui.painter();
    motion::surface(painter, rect, 8.0, hover * (1.0 - on), on);
    motion::flash(painter, rect, 8.0, flash);
    painter.galley(
        Pos2::new(rect.center().x - galley.size().x / 2.0, rect.center().y - galley.size().y / 2.0),
        galley,
        lerp_color(MUTED, SILVER, hover.max(on)),
    );
    response
}

pub(super) fn segmented_chip(ui: &mut egui::Ui, label: &str, selected: bool, count: Option<usize>) -> egui::Response {
    let display = match count {
        Some(n) => format!("{label} ({n})"),
        None => label.to_owned(),
    };
    let font = egui::FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(display, font.clone(), Color32::PLACEHOLDER);
    let size = Vec2::new(galley.size().x + 24.0, 27.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered(), 0.14);
    let on = motion::spring(&ctx, response.id.with("s"), selected, 0.2);
    let flash = motion::click_flash(&ctx, response.id.with("f"), response.clicked());
    let painter = ui.painter();
    motion::surface(painter, rect, 6.0, hover * (1.0 - on), on);
    motion::flash(painter, rect, 6.0, flash);
    painter.galley(
        Pos2::new(rect.center().x - galley.size().x / 2.0, rect.center().y - galley.size().y / 2.0),
        galley,
        lerp_color(MUTED, SILVER, hover.max(on)),
    );
    response
}

pub(super) fn action_btn(ui: &mut egui::Ui, label: &str, is_primary: bool, enabled: bool) -> egui::Response {
    let font = egui::FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::PLACEHOLDER);
    let size = Vec2::new((galley.size().x + 28.0).max(78.0), 28.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.on_hover_cursor(if enabled {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::Default
    });
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered() && enabled, 0.14);
    let press = motion::spring(
        &ctx,
        response.id.with("p"),
        response.is_pointer_button_down_on() && enabled,
        0.09,
    );
    let flash = motion::click_flash(&ctx, response.id.with("f"), response.clicked() && enabled);
    let rect = rect.shrink(press * 1.5).translate(Vec2::new(0.0, press * 0.5));
    let painter = ui.painter();
    let text_color = if !enabled {
        FAINT
    } else if is_primary {
        BACKGROUND
    } else {
        lerp_color(MUTED, SILVER, hover)
    };
    if !enabled {
        painter.add(eframe::egui::epaint::RectShape::filled(rect, 6.0, SUNKEN));
        painter.add(eframe::egui::epaint::RectShape::stroke(
            rect,
            6.0,
            Stroke::new(1.0, BORDER),
            egui::StrokeKind::Inside,
        ));
    } else if is_primary {
        motion::drop_shadow(painter, rect, 6.0, 0.4 + hover * 0.6 - press * 0.3);
        painter.add(eframe::egui::epaint::RectShape::filled(
            rect,
            6.0,
            lerp_color(ACCENT, Color32::from_rgb(198, 218, 226), hover * (1.0 - press * 0.6)),
        ));
        motion::flash(painter, rect, 6.0, flash);
    } else {
        motion::control_face(painter, rect, 6.0, hover, press);
        motion::flash(painter, rect, 6.0, flash);
    }
    painter.galley(
        Pos2::new(rect.center().x - galley.size().x / 2.0, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );
    response
}

pub(super) fn card() -> egui::Frame {
    egui::Frame::NONE
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::same(18))
        .shadow(eframe::egui::epaint::Shadow {
            offset: [0, 5],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(52),
        })
}

const PAGE_CARD_INDEX: &str = "saturn-page-card-index";
const PAGE_ENTER_ELAPSED: &str = "saturn-page-enter-elapsed";

/// Reset the page entrance cursor before painting a page. `elapsed` is the
/// time since the tab was opened while the entrance runs; `None` settles every
/// later card (and keeps modals, which paint after the page, out of it).
pub(super) fn begin_page_entrance(ctx: &egui::Context, elapsed: Option<f32>) {
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::unique(PAGE_CARD_INDEX), 0usize);
        // Store a plain f32, not the Option: `get_temp` matches on the exact
        // type, so an Option would never be read back as f32 and every
        // entrance would settle instantly. `None` becomes infinity, which
        // clamps every element to its settled state.
        data.insert_temp(
            egui::Id::unique(PAGE_ENTER_ELAPSED),
            elapsed.unwrap_or(f32::INFINITY),
        );
    });
}

/// How long one card takes to pop in, and the beat between neighbouring
/// cards. Kept in one place so the repaint window in `gui.rs` can outlast it.
pub(super) const CARD_ENTER_TIME: f32 = 0.32;
const CARD_STAGGER: f32 = 0.065;
const CARD_STAGGER_CAP: usize = 16;
/// How long a whole page entrance can run: the last card's delay plus its
/// own motion. `gui.rs` keeps repainting until this has passed.
pub(super) const PAGE_ENTER_TIME: f32 = CARD_STAGGER_CAP as f32 * CARD_STAGGER + CARD_ENTER_TIME;

/// One element arriving with the page. It pops from 92% around its measured
/// centre, rises into place with a small overshoot, and fades in early so the
/// motion reads for most of the entrance. Elements enter in reading order, a
/// beat apart. The visual transform only moves painted shapes, so layout never
/// reflows mid-animation.
///
/// `accent` draws a bright line across the top edge plus a brief border pulse,
/// reserved for surfaces that already read as a card. Outside a page entrance
/// this is a plain scope.
pub(super) fn reveal<R>(
    ui: &mut egui::Ui,
    accent: bool,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let ctx = ui.ctx().clone();
    let state = ctx.data(|data| {
        (
            data.get_temp::<usize>(egui::Id::unique(PAGE_CARD_INDEX)),
            data.get_temp::<f32>(egui::Id::unique(PAGE_ENTER_ELAPSED)),
        )
    });
    let (Some(index), Some(elapsed)) = state else {
        return ui.scope(content);
    };
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(PAGE_CARD_INDEX), index + 1));
    let delay = (index.min(CARD_STAGGER_CAP) as f32) * CARD_STAGGER;
    let t = ((elapsed - delay) / CARD_ENTER_TIME).clamp(0.0, 1.0);
    if t >= 1.0 {
        return ui.scope(content);
    }

    // Opacity lands early so the pop is visible for most of the motion; the
    // scale and rise keep settling after the element is already solid.
    let appear = motion::ease_out_cubic((t / 0.45).min(1.0));
    let pop = motion::ease_out_back(t);
    let scale = 0.92 + 0.08 * pop;
    let rise = (1.0 - pop) * 22.0;
    let draw = motion::ease_out_cubic((t / 0.55).min(1.0));
    let fade = (1.0 - t).powi(2);

    // Record where this element's shapes start, paint it, then transform that
    // exact range around the rect it actually occupies. Measuring after the
    // fact means the first frame is already centred correctly.
    let layer = ui.layer_id();
    let start = ctx.graphics(|g| {
        g.get(layer)
            .map_or(egui::layers::ShapeIdx(0), |list| list.next_idx())
    });
    let response = ui.scope(|ui| {
        ui.multiply_opacity(appear);
        let inner = content(ui);
        if accent && fade > 0.01 {
            let rect = ui.min_rect();
            // The top edge draws itself in as the element settles, then fades
            // with the border pulse.
            ui.painter().add(egui::epaint::RectShape::filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width() * draw, 2.0)),
                1.0,
                ACCENT.gamma_multiply(0.9 * fade),
            ));
            ui.painter().add(egui::epaint::RectShape::stroke(
                rect,
                12.0,
                Stroke::new(1.0, ACCENT.gamma_multiply(0.45 * fade)),
                egui::StrokeKind::Inside,
            ));
        }
        inner
    });

    let rect = response.response.rect;
    if rect.width() > 0.0 && rect.height() > 0.0 {
        let centre = rect.center();
        let transform = egui::emath::TSTransform {
            scaling: scale,
            translation: centre.to_vec2() * (1.0 - scale) + Vec2::new(0.0, rise),
        };
        ctx.graphics_mut(|g| {
            if let Some(list) = g.get_mut(layer) {
                let end = list.next_idx();
                list.transform_range(start, end, transform);
            }
        });
    }
    response
}

/// An element that pops in when it first scrolls into view. Once seen it
/// settles; the start time is kept per id so scrolling back does not replay.
pub(super) fn scroll_reveal<R>(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    index: usize,
    height_hint: f32,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let ctx = ui.ctx().clone();
    let top = ui.cursor().top();
    let clip = ui.clip_rect();
    let visible = top + height_hint >= clip.top() && top <= clip.bottom();
    let now = ui.input(|input| input.time) as f64;
    // A row enters again whenever it was not drawn for at least one frame,
    // whether that was above or below the viewport. Virtualised lists only
    // call this for visible rows, so a scroll back in animates again.
    let frame = ctx.cumulative_frame_nr();
    let start_key = egui::Id::unique(("saturn-scroll", &id));
    let frame_key = egui::Id::unique(("saturn-scroll-frame", &id));
    let mut start = ctx.data(|data| data.get_temp::<f64>(start_key));
    if visible {
        let last_frame = ctx.data(|data| data.get_temp::<u64>(frame_key));
        let entering_again = last_frame.is_none_or(|last| frame > last.saturating_add(1));
        if entering_again {
            let entering = ctx.data(|data| {
                data.get_temp::<f32>(egui::Id::unique(PAGE_ENTER_ELAPSED))
                    .unwrap_or(f32::INFINITY)
                    < PAGE_ENTER_TIME
            });
            let delay = if entering {
                (index.min(6) as f64) * 0.03
            } else {
                0.0
            };
            start = Some(now + delay);
            ctx.data_mut(|data| data.insert_temp(start_key, now + delay));
        }
        ctx.data_mut(|data| data.insert_temp(frame_key, frame));
    }
    let t = start.map_or(1.0, |at| ((now - at) / 0.22).clamp(0.0, 1.0) as f32);
    if t >= 1.0 {
        return ui.scope(content);
    }
    let appear = motion::ease_out_cubic((t / 0.5).min(1.0));
    let pop = motion::ease_out_back(t);
    let scale = 0.98 + 0.02 * pop;
    let rise = (1.0 - pop) * 10.0;
    let layer = ui.layer_id();
    let shape_start = ctx.graphics(|graphics| {
        graphics
            .get(layer)
            .map_or(egui::layers::ShapeIdx(0), |list| list.next_idx())
    });
    let response = ui.scope(|ui| {
        ui.multiply_opacity(appear);
        content(ui)
    });
    let rect = response.response.rect;
    if rect.width() > 0.0 && rect.height() > 0.0 {
        let centre = rect.center();
        let transform = egui::emath::TSTransform {
            scaling: scale,
            translation: centre.to_vec2() * (1.0 - scale) + Vec2::new(0.0, rise),
        };
        ctx.graphics_mut(|graphics| {
            if let Some(list) = graphics.get_mut(layer) {
                let end = list.next_idx();
                list.transform_range(shape_start, end, transform);
            }
        });
    }
    ctx.request_repaint();
    response
}

/// A card that arrives with the page: `reveal` plus the accent edge that
/// belongs to card-shaped surfaces. Outside an entrance it is exactly
/// `card().show`.
pub(super) fn card_show<R>(
    ui: &mut egui::Ui,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    reveal(ui, true, |ui| card().show(ui, content)).inner
}

pub(super) fn eyebrow(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(10.0).strong().color(FAINT));
}

pub(super) fn subtitle(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text.into()).size(12.0).color(MUTED));
}

pub(super) fn section(ui: &mut egui::Ui, name: &str, content: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(20.0);
    eyebrow(ui, name);
    ui.add_space(5.0);
    scroll_reveal(ui, ("section", name), 0, 320.0, |ui| {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui);
        });
    });
}

pub(super) fn setting(
    ui: &mut egui::Ui,
    name: &str,
    help: &str,
    control: impl FnOnce(&mut egui::Ui),
) {
    let width = ui.available_width();
    let label_width = (width * 0.46).clamp(210.0, 360.0);
    let (height, help_galley) = if help.trim().is_empty() {
        (48.0, None)
    } else {
        let galley = ui.painter().layout(
            help.to_owned(),
            egui::FontId::proportional(11.0),
            MUTED,
            label_width - 18.0,
        );
        ((30.0 + galley.size().y + 12.0).max(58.0), Some(galley))
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    ui.painter().text(
        rect.min,
        egui::Align2::LEFT_TOP,
        name,
        egui::FontId::proportional(13.0),
        SILVER,
    );
    if let Some(galley) = help_galley {
        ui.painter()
            .galley(rect.min + Vec2::new(0.0, 19.0), galley, MUTED);
    }
    let controls = Rect::from_min_max(
        rect.min + Vec2::new(label_width, 0.0),
        rect.max - Vec2::new(0.0, 8.0),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(controls)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        control,
    );
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, BORDER.gamma_multiply(0.6)),
    );
}

pub(super) fn path_field(ui: &mut egui::Ui, name: &str, value: &mut String, hint: &str) {
    ui.label(egui::RichText::new(name).size(12.0).color(SILVER));
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .font(egui::FontId::proportional(12.0)),
    );
    ui.add_space(6.0);
}

pub(super) fn empty(ui: &mut egui::Ui, title: &str, detail: &str, kind: Icon) {
    card_show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add_space(16.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), egui::Sense::hover());
        motion::icon_tile(ui.painter(), rect, 9.0);
        icon(ui.painter(), rect.shrink(8.0), kind, FAINT);
        ui.add_space(8.0);
        ui.label(egui::RichText::new(title).size(17.0).color(SILVER));
        if !detail.is_empty() {
            subtitle(ui, detail);
        }
        ui.add_space(14.0);
    });
}

/// Center-crop UVs so the texture covers the destination without stretching.
pub(super) fn cover_uv(source: Vec2, target: Vec2) -> Rect {
    if !source.x.is_finite() || !source.y.is_finite() || !target.x.is_finite()
        || !target.y.is_finite() || source.min_elem() <= 0.0 || target.min_elem() <= 0.0
    {
        return Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0));
    }
    let scale = (target.x / source.x).max(target.y / source.y);
    let visible = target / (source * scale);
    Rect::from_center_size(egui::pos2(0.5, 0.5), visible)
}

pub(super) fn texture(
    ctx: &egui::Context,
    name: &str,
    bytes: &[u8],
) -> Option<egui::TextureHandle> {
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
        egui::TextureOptions::LINEAR,
    ))
}

pub(super) fn style(ctx: &egui::Context) {
    let mut style = egui::Style::default();
    style.spacing.item_spacing = Vec2::new(9.0, 7.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.interact_size = Vec2::new(40.0, 30.0);
    style.spacing.combo_width = 150.0;
    style.animation_time = 0.12;
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(12.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(11.0));
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = SURFACE;
    visuals.faint_bg_color = SURFACE;
    visuals.extreme_bg_color = RAIL;
    visuals.override_text_color = Some(SILVER);
    visuals.hyperlink_color = ACCENT;
    visuals.selection.bg_fill = Color32::from_rgb(51, 65, 72);
    visuals.selection.stroke = Stroke::new(1.0, SILVER);
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
    ] {
        widget.bg_fill = RAISED;
        widget.weak_bg_fill = SURFACE;
        widget.bg_stroke = Stroke::new(1.0, BORDER);
        widget.fg_stroke = Stroke::new(1.0, SILVER);
        widget.corner_radius = 6.0.into();
    }
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, FAINT);
    visuals.widgets.hovered.weak_bg_fill = RAISED;
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(43, 50, 55);
    style.visuals = visuals;
    ctx.set_style_of(egui::Theme::Dark, style);
    ctx.set_theme(egui::Theme::Dark);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_crop_fills_wide_and_tall_cards_without_distortion() {
        for (source, target) in [
            (Vec2::new(1024.0, 450.0), Vec2::new(1080.0, 280.0)),
            (Vec2::new(1024.0, 450.0), Vec2::new(200.0, 500.0)),
        ] {
            let uv = cover_uv(source, target);
            assert!(uv.width() <= 1.0 && uv.height() <= 1.0);
            assert!((uv.width() - 1.0).abs() < 1e-5 || (uv.height() - 1.0).abs() < 1e-5);
            let cropped = source * uv.size();
            assert!((cropped.x / cropped.y - target.x / target.y).abs() < 1e-5);
            assert_eq!(uv.center(), egui::pos2(0.5, 0.5));
        }
    }

    #[test]
    fn cover_crop_handles_zero_or_invalid_sizes() {
        for source in [Vec2::ZERO, Vec2::new(f32::NAN, 32.0)] {
            assert_eq!(cover_uv(source, Vec2::splat(20.0)),
                Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)));
        }
    }
}
