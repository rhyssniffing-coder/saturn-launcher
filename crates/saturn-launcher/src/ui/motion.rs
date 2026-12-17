//! Solid surfaces and the shared motion vocabulary.
//!
//! Surfaces are flat palette fills with a hairline border and a soft shadow:
//! no translucency, washes or specular rims. Motion lives here too — one
//! easing vocabulary shared by every animated surface, so hover, selection,
//! page entry, the boot intro and the close fade all move like one product.

use super::visuals::*;
use eframe::egui::epaint::{Mesh, RectShape};
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

// ---------------------------------------------------------------- easing ---

pub(super) fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

pub(super) fn ease_in_out_cubic(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Overshoots slightly before settling. Reserved for things that arrive.
pub(super) fn ease_out_back(t: f32) -> f32 {
    let c = 1.701_58;
    let p = t - 1.0;
    1.0 + (c + 1.0) * p.powi(3) + c * p.powi(2)
}

/// Eased 0..1 for a boolean, at a fixed duration.
pub(super) fn spring(ctx: &egui::Context, id: egui::Id, on: bool, time: f32) -> f32 {
    ctx.animate_bool_with_time_and_easing(id, on, time, ease_out_cubic)
}

/// Continuous 0..1 oscillator, for pulses and drifting light.
pub(super) fn wave(ctx: &egui::Context, speed: f32, phase: f32) -> f32 {
    let t = ctx.input(|i| i.time) as f32;
    ((t * speed + phase).sin() * 0.5 + 0.5).clamp(0.0, 1.0)
}

/// Decaying pulse after a click, so a press still reads once the finger lifts.
pub(super) fn click_flash(ctx: &egui::Context, id: egui::Id, clicked: bool) -> f32 {
    let now = ctx.input(|i| i.time);
    if clicked {
        ctx.data_mut(|data| data.insert_temp(id, now));
    }
    let start = ctx
        .data(|data| data.get_temp::<f64>(id))
        .unwrap_or(f64::NEG_INFINITY);
    let age = (now - start) as f32;
    if (0.0..0.30).contains(&age) {
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        1.0 - age / 0.30
    } else {
        0.0
    }
}

// ------------------------------------------------------------- primitives ---

/// Vertical two-stop gradient. Square corners: clip it yourself when the
/// surface is rounded.
pub(super) fn gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
}

/// A soft round light. Reserved for live status, never decoration.
pub(super) fn bloom(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    if radius <= 0.5 || color.a() == 0 {
        return;
    }
    let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
    painter.add(RectShape::filled(rect, radius, color).with_blur_width(radius * 0.85));
}

/// Shadow that reads as distance rather than as a smudge.
pub(super) fn drop_shadow(painter: &egui::Painter, rect: Rect, radius: f32, depth: f32) {
    if depth <= 0.0 {
        return;
    }
    let alpha = (52.0 * depth).clamp(0.0, 110.0) as u8;
    let shape = RectShape::filled(
        rect.translate(Vec2::new(0.0, 2.0 + depth * 3.0)),
        radius,
        Color32::from_black_alpha(alpha),
    )
    .with_blur_width(6.0 + depth * 9.0);
    painter.add(shape);
}

/// Flat surface that fades in with state. `hover` and `active` are eased 0..1.
/// Used where the resting state is bare: rows, nav items, tiles.
pub(super) fn surface(painter: &egui::Painter, rect: Rect, radius: f32, hover: f32, active: f32) {
    let lift = hover.max(active);
    if lift <= 0.01 || rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let fill = lerp_color(lerp_color(SURFACE, RAISED, hover), SELECTED, active).gamma_multiply(lift);
    painter.add(RectShape::filled(rect, radius, fill));
    let border = lerp_color(BORDER, FAINT, lift).gamma_multiply(lift);
    painter.add(RectShape::stroke(
        rect,
        radius,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    ));
}

/// Always-visible solid control face. Brightens on hover, settles on press.
pub(super) fn control_face(painter: &egui::Painter, rect: Rect, radius: f32, hover: f32, press: f32) {
    let fill = lerp_color(SURFACE, RAISED, hover * (1.0 - press * 0.5));
    painter.add(RectShape::filled(rect, radius, fill));
    painter.add(RectShape::stroke(
        rect,
        radius,
        Stroke::new(1.0, lerp_color(BORDER, FAINT, hover)),
        StrokeKind::Inside,
    ));
}

/// Brief bright pulse laid over a control right after it is clicked.
pub(super) fn flash(painter: &egui::Painter, rect: Rect, radius: f32, amount: f32) {
    if amount > 0.01 {
        painter.add(RectShape::filled(
            rect,
            radius,
            Color32::from_white_alpha((amount * 46.0) as u8),
        ));
    }
}

/// Status lamp. `running` adds a breathing halo.
pub(super) fn status_lamp(
    ctx: &egui::Context,
    painter: &egui::Painter,
    center: Pos2,
    color: Color32,
    running: bool,
) {
    if running {
        let phase = wave(ctx, 1.7, 0.0);
        bloom(
            painter,
            center,
            9.0 + phase * 5.0,
            color.gamma_multiply(0.10 + phase * 0.10),
        );
    }
    painter.circle_filled(center, 3.6, color);
    painter.circle_filled(center, 1.6, Color32::from_white_alpha(150));
}

/// Rounded tile that holds an icon.
pub(super) fn icon_tile(painter: &egui::Painter, rect: Rect, radius: f32) {
    painter.add(RectShape::filled(rect, radius, RAISED));
    painter.add(RectShape::stroke(
        rect,
        radius,
        Stroke::new(1.0, BORDER),
        StrokeKind::Inside,
    ));
}

/// Thin progress rail with a lit leading edge.
pub(super) fn progress_rail(
    ctx: &egui::Context,
    painter: &egui::Painter,
    rect: Rect,
    fraction: Option<f32>,
    animated: bool,
) {
    painter.add(RectShape::filled(rect, rect.height() / 2.0, BORDER));
    let Some(fraction) = fraction else {
        if animated {
            let phase = wave(ctx, 0.9, 0.0);
            let w = rect.width() * 0.28;
            let x = rect.left() - w + (rect.width() + w) * phase;
            let band = Rect::from_min_size(
                Pos2::new(x.max(rect.left()), rect.top()),
                Vec2::new(w.min(rect.right() - x.max(rect.left())), rect.height()),
            );
            if band.width() > 1.0 {
                painter.add(RectShape::filled(
                    band,
                    rect.height() / 2.0,
                    ACCENT.gamma_multiply(0.5),
                ));
            }
        }
        return;
    };
    let fraction = fraction.clamp(0.0, 1.0);
    let filled = Rect::from_min_size(
        rect.min,
        Vec2::new((rect.width() * fraction).max(rect.height()), rect.height()),
    );
    painter.add(RectShape::filled(
        filled,
        rect.height() / 2.0,
        ACCENT.gamma_multiply(0.85),
    ));
}