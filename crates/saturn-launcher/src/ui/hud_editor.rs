use super::*;

/// The panels the in-game HUD can show.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HudPart {
    Stats,
    Keys,
    Armor,
    Effects,
    Minimap,
}

impl HudPart {
    fn label(self) -> &'static str {
        match self {
            Self::Stats => "Stats",
            Self::Keys => "Keys",
            Self::Armor => "Armor",
            Self::Effects => "Effects",
            Self::Minimap => "Minimap",
        }
    }
}

struct HudPanel {
    part: HudPart,
    position: addon_config::Position,
    size: Vec2,
    lines: Vec<(String, Color32)>,
}

// The colours the client's HUD panels use.
const HUD_WHITE: Color32 = Color32::WHITE;
const HUD_GREEN: Color32 = Color32::from_rgb(85, 255, 85);
const HUD_YELLOW: Color32 = Color32::from_rgb(255, 170, 0);
const HUD_GOLD: Color32 = Color32::from_rgb(255, 224, 112);
const HUD_SPEED: Color32 = Color32::from_rgb(124, 175, 198);
const HUD_STRENGTH: Color32 = Color32::from_rgb(255, 199, 0);
const HUD_FIRE: Color32 = Color32::from_rgb(255, 153, 0);

impl Launcher {
    /// A draggable preview drawn like the client's HUD: the same black text
    /// panels, key boxes and map colours, at the saved positions and scale.
    pub(super) fn ui_hud_editor(&mut self, ctx: &egui::Context) {
        let enter = ctx.animate_bool_with_time(
            egui::Id::unique("hud-editor-enter"),
            self.saturn.hud_editor_open,
            0.16,
        );
        if !self.saturn.hud_editor_open {
            return;
        }
        // `SATURN_PREVIEW_HUD` shows every panel, after the profile's add-ons
        // have loaded, so the editor can be screenshotted with content.
        if std::env::var_os("SATURN_PREVIEW_HUD").is_some() {
            let hud = &mut self.saturn.addons.hud;
            hud.fps = true;
            hud.cps = true;
            hud.coordinates = true;
            hud.ping = true;
            hud.totems = true;
            hud.armor = true;
            hud.effects = true;
            hud.keystrokes = true;
            self.saturn.addons.minimap.enabled = true;
        }
        let mut close = false;
        let mut save = false;
        let mut reset = false;
        let modal = egui::Modal::new(egui::Id::unique("hud-editor"))
            .frame(card().inner_margin(22))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 60.0).min(1000.0).max(640.0));
                ui.multiply_opacity(enter);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("HUD Editor").size(22.0).strong().color(SILVER));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, "Close").clicked() {
                            close = true;
                        }
                        let can_save = self.saturn_controls_enabled(self.cfg.engine == Engine::Native);
                        if primary(ui, "Apply", can_save).clicked() && can_save {
                            save = true;
                        }
                        if button(ui, "Reset").clicked() {
                            reset = true;
                        }
                        let panels = button(ui, "Elements");
                        egui::Popup::from_toggle_button_response(&panels)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .frame(card().inner_margin(14))
                            .width(292.0)
                            .show(|ui| self.hud_elements_menu(ui));
                    });
                });
                ui.add_space(10.0);
                let mut changed = false;
                let selection_key = egui::Id::unique("hud-editor-selection");
                let mut selected = ctx
                    .data(|data| data.get_temp::<Option<HudPart>>(selection_key))
                    .flatten();
                if selected.is_none() && std::env::var_os("SATURN_PREVIEW_HUD").is_some() {
                    selected = Some(HudPart::Stats);
                }
                let mut deselect = false;
                let full = ui.available_width();
                let sidebar_w = 268.0;
                let preview_w = if selected.is_some() {
                    (full - sidebar_w - 12.0).max(520.0)
                } else {
                    full
                };
                let height = (preview_w * 9.0 / 16.0).clamp(300.0, 520.0);
                let (preview, _) =
                    ui.allocate_exact_size(Vec2::new(preview_w, height), egui::Sense::hover());
                let painter = ui.painter().clone();
                if let Some(hero) = &self.hero {
                    painter.image(
                        hero.id(),
                        preview,
                        cover_uv(hero.size_vec2(), preview.size()),
                        Color32::WHITE.gamma_multiply(0.78),
                    );
                    painter.add(eframe::egui::epaint::RectShape::filled(
                        preview,
                        10.0,
                        Color32::from_black_alpha(46),
                    ));
                } else {
                    painter.add(eframe::egui::epaint::RectShape::filled(
                        preview,
                        10.0,
                        Color32::from_rgb(37, 48, 40),
                    ));
                }
                painter.add(eframe::egui::epaint::RectShape::stroke(
                    preview,
                    10.0,
                    Stroke::new(1.0, BORDER),
                    egui::StrokeKind::Inside,
                ));
                let clip = painter.with_clip_rect(preview.shrink(1.0));
                // The game draws its HUD in GUI pixels, which the window's GUI
                // scale enlarges. Mirror that here so the preview's proportions
                // match the game instead of looking like a shrunk HUD.
                let gui_scale = self.hud_gui_scale();
                let gui_width = (self.cfg.width as f32 / gui_scale).max(1.0);
                let preview_factor = preview_w / gui_width;
                let scale = self.saturn.addons.hud.scale * preview_factor;
                let opacity = self.saturn.addons.hud.opacity;
                let font = egui::FontId::monospace(7.5 * scale);

                let mut panels: Vec<HudPanel> = Vec::new();
                let mut stats = Vec::new();
                let hud = &self.saturn.addons.hud;
                if hud.fps {
                    stats.push(("144 FPS".to_owned(), HUD_WHITE));
                }
                if hud.cps {
                    stats.push(("7 | 12 CPS".to_owned(), HUD_WHITE));
                }
                if hud.coordinates {
                    stats.push(("XYZ: 128.0 / 72.0 / -340.0".to_owned(), HUD_WHITE));
                }
                if hud.ping {
                    stats.push(("Ping: 24 ms".to_owned(), HUD_WHITE));
                }
                if hud.totems {
                    stats.push(("Totems: 2".to_owned(), HUD_GOLD));
                }
                if !stats.is_empty() {
                    let size = panel_size(&clip, &font, &stats, scale);
                    panels.push(HudPanel {
                        part: HudPart::Stats,
                        position: hud.stats_position,
                        size,
                        lines: stats,
                    });
                }
                if hud.armor {
                    let lines = vec![
                        ("Netherite Helmet 92%".to_owned(), HUD_GREEN),
                        ("Netherite Chestplate 78%".to_owned(), HUD_GREEN),
                        ("Netherite Leggings 85%".to_owned(), HUD_GREEN),
                        ("Netherite Boots 64%".to_owned(), HUD_YELLOW),
                    ];
                    let size = panel_size(&clip, &font, &lines, scale);
                    panels.push(HudPanel {
                        part: HudPart::Armor,
                        position: hud.armor_position,
                        size,
                        lines,
                    });
                }
                if hud.effects {
                    let lines = vec![
                        ("Speed II 1:30".to_owned(), HUD_SPEED),
                        ("Strength 2:12".to_owned(), HUD_STRENGTH),
                        ("Fire Resistance 0:45".to_owned(), HUD_FIRE),
                    ];
                    let size = panel_size(&clip, &font, &lines, scale);
                    panels.push(HudPanel {
                        part: HudPart::Effects,
                        position: hud.effects_position,
                        size,
                        lines,
                    });
                }
                if hud.keystrokes {
                    let keys = hud.input_display != addon_config::InputDisplay::Mouse;
                    let mouse = hud.input_display != addon_config::InputDisplay::Keyboard;
                    let cols = if keys { 3.0 } else { 2.0 };
                    let rows = if keys {
                        3.0 + f32::from(mouse)
                    } else {
                        1.0
                    };
                    let size = Vec2::new(
                        (cols * 22.0 + (cols - 1.0) * 2.0) * scale,
                        (rows * 16.0 + (rows - 1.0) * 2.0) * scale,
                    );
                    panels.push(HudPanel {
                        part: HudPart::Keys,
                        position: hud.keys_position,
                        size,
                        lines: Vec::new(),
                    });
                }
                if self.saturn.addons.minimap.enabled {
                    let side = f32::from(self.saturn.addons.minimap.size) * preview_factor;
                    panels.push(HudPanel {
                        part: HudPart::Minimap,
                        position: self.saturn.addons.minimap.position,
                        size: Vec2::splat(side),
                        lines: Vec::new(),
                    });
                }

                for panel in panels {
                    let pixels = panel
                        .position
                        .pixels([preview.width(), preview.height()], [panel.size.x, panel.size.y]);
                    let mut rect = Rect::from_min_size(
                        preview.min + Vec2::new(pixels[0], pixels[1]),
                        panel.size,
                    );
                    let response = ui.interact(
                        rect,
                        ui.scope_id().with(("hud-panel", panel.part.label())),
                        egui::Sense::click_and_drag(),
                    );
                    if response.dragged() {
                        let delta = ui.input(|input| input.pointer.delta());
                        let span_x = (preview.width() - panel.size.x).max(1.0);
                        let span_y = (preview.height() - panel.size.y).max(1.0);
                        let x = (panel.position.x + delta.x / span_x).clamp(0.0, 1.0);
                        let y = (panel.position.y + delta.y / span_y).clamp(0.0, 1.0);
                        match panel.part {
                            HudPart::Stats => {
                                self.saturn.addons.hud.stats_position = addon_config::Position { x, y };
                            }
                            HudPart::Keys => {
                                self.saturn.addons.hud.keys_position = addon_config::Position { x, y };
                            }
                            HudPart::Armor => {
                                self.saturn.addons.hud.armor_position = addon_config::Position { x, y };
                            }
                            HudPart::Effects => {
                                self.saturn.addons.hud.effects_position = addon_config::Position { x, y };
                            }
                            HudPart::Minimap => {
                                self.saturn.addons.minimap.position = addon_config::Position { x, y };
                            }
                        }
                        changed = true;
                        rect = rect.translate(delta);
                    }
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    let draw = clip.with_clip_rect(rect.intersect(preview));
                    match panel.part {
                        HudPart::Keys => draw_keys(
                            &draw,
                            rect,
                            scale,
                            opacity,
                            self.saturn.addons.hud.input_display,
                        ),
                        HudPart::Minimap => draw_map(
                            &draw,
                            rect,
                            self.saturn.addons.minimap.round,
                            self.saturn.addons.minimap.rotate,
                        ),
                        _ => draw_panel(&draw, rect, &font, &panel.lines, scale, opacity),
                    }
                    if response.hovered() || response.dragged() {
                        draw.with_clip_rect(preview).add(
                            eframe::egui::epaint::RectShape::stroke(
                                rect,
                                2.0,
                                Stroke::new(1.0, ACCENT),
                                egui::StrokeKind::Inside,
                            ),
                        );
                        let galley = draw.layout_no_wrap(
                            panel.part.label().to_owned(),
                            egui::FontId::proportional(9.0),
                            egui::Color32::PLACEHOLDER,
                        );
                        let chip = Rect::from_min_size(
                            Pos2::new(rect.left(), (rect.top() - 15.0).max(preview.top() + 2.0)),
                            galley.size() + Vec2::new(8.0, 4.0),
                        );
                        draw.with_clip_rect(preview).rect_filled(chip, 4.0, ACCENT);
                        draw.with_clip_rect(preview).galley(
                            chip.min + Vec2::new(4.0, 2.0),
                            galley,
                            BACKGROUND,
                        );
                    }
                    if response.clicked() {
                        selected = Some(panel.part);
                    }
                }
                ui.add_space(8.0);
                if changed {
                    self.saturn.dirty = true;
                }
                if reset {
                    let hud = addon_config::HudConfig::default();
                    let map = addon_config::MinimapConfig::default();
                    self.saturn.addons.hud.scale = hud.scale;
                    self.saturn.addons.hud.opacity = hud.opacity;
                    self.saturn.addons.hud.stats_position = hud.stats_position;
                    self.saturn.addons.hud.keys_position = hud.keys_position;
                    self.saturn.addons.hud.armor_position = hud.armor_position;
                    self.saturn.addons.hud.effects_position = hud.effects_position;
                    self.saturn.addons.minimap.position = map.position;
                    self.saturn.addons.minimap.size = map.size;
                    self.saturn.addons.minimap.blocks_per_pixel = map.blocks_per_pixel;
                    self.saturn.addons.minimap.rotate = map.rotate;
                    self.saturn.addons.minimap.round = map.round;
                    self.saturn.dirty = true;
                }
                if let Some(part) = selected {
                    let side = Rect::from_min_size(
                        Pos2::new(preview.right() + 12.0, preview.top()),
                        Vec2::new(sidebar_w, height),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(side), |ui| {
                        card().inner_margin(14).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            egui::ScrollArea::vertical()
                                .id_salt("hud-panel-options")
                                .max_height(height - 28.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if self.hud_panel_settings(ui, part) {
                                        deselect = true;
                                    }
                                });
                        });
                    });
                }
                if deselect {
                    selected = None;
                }
                ctx.data_mut(|data| data.insert_temp(selection_key, selected));
            });
        if close || modal.should_close() {
            self.saturn.hud_editor_open = false;
            ctx.data_mut(|data| {
                data.insert_temp(
                    egui::Id::unique("hud-editor-selection"),
                    None::<HudPart>,
                );
            });
            if self.saturn.dirty
                && self.saturn_controls_enabled(self.cfg.engine == Engine::Native)
            {
                save = true;
            }
        }
        if save {
            self.saturn.hud_editor_open = false;
            self.save_addons();
        }
    }

    /// The scale the game will use: its saved `guiScale`, or vanilla's auto
    /// scale for the configured window.
    fn hud_gui_scale(&self) -> f32 {
        let configured = std::fs::read_to_string(self.profile_dir().join("options.txt"))
            .ok()
            .and_then(|text| {
                text.lines().find_map(|line| {
                    line.strip_prefix("guiScale:")
                        .and_then(|value| value.trim().parse::<u32>().ok())
                })
            })
            .unwrap_or(0);
        if configured > 0 {
            return configured as f32;
        }
        let (width, height) = (self.cfg.width, self.cfg.height);
        let mut scale = 1u32;
        while width / (scale + 1) >= 320 && height / (scale + 1) >= 240 && scale < 8 {
            scale += 1;
        }
        scale as f32
    }

    fn hud_panel_settings(&mut self, ui: &mut egui::Ui, part: HudPart) -> bool {
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(part.label())
                    .size(14.0)
                    .strong()
                    .color(SILVER),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, "X").clicked() {
                    close = true;
                }
            });
        });
        ui.add_space(5.0);
        let mut changed = false;
        match part {
            HudPart::Stats => {
                let hud = &mut self.saturn.addons.hud;
                for (label, value) in [
                    ("FPS", &mut hud.fps),
                    ("CPS", &mut hud.cps),
                    ("Coordinates", &mut hud.coordinates),
                    ("Ping", &mut hud.ping),
                    ("Totems", &mut hud.totems),
                ] {
                    changed |= hud_toggle_row(ui, label, value);
                }
            }
            HudPart::Keys => {
                changed |= hud_toggle_row(
                    ui,
                    "Visible",
                    &mut self.saturn.addons.hud.keystrokes,
                );
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    for (label, display) in [
                        ("Both", addon_config::InputDisplay::Both),
                        ("Keyboard", addon_config::InputDisplay::Keyboard),
                        ("Mouse", addon_config::InputDisplay::Mouse),
                    ] {
                        if segmented_chip(
                            ui,
                            label,
                            self.saturn.addons.hud.input_display == display,
                            None,
                        )
                        .clicked()
                        {
                            self.saturn.addons.hud.input_display = display;
                            changed = true;
                        }
                    }
                });
            }
            HudPart::Armor => {
                changed |= hud_toggle_row(ui, "Visible", &mut self.saturn.addons.hud.armor);
            }
            HudPart::Effects => {
                changed |= hud_toggle_row(ui, "Visible", &mut self.saturn.addons.hud.effects);
            }
            HudPart::Minimap => {
                let map = &mut self.saturn.addons.minimap;
                changed |= hud_toggle_row(ui, "Visible", &mut map.enabled);
                let mut size = map.size as f32;
                if hud_slider_row(ui, "Size", &mut size, 64.0..=160.0, " px") {
                    map.size = size.round() as u16;
                    changed = true;
                }
                changed |= hud_slider_row(ui, "Zoom", &mut map.blocks_per_pixel, 0.5..=4.0, "x");
                changed |= hud_toggle_row(ui, "Rotate", &mut map.rotate);
                changed |= hud_toggle_row(ui, "Round", &mut map.round);
            }
        }
        ui.add_space(5.0);
        ui.separator();
        ui.label(
            egui::RichText::new("ALL PANELS")
                .size(9.0)
                .strong()
                .color(FAINT),
        );
        ui.add_space(3.0);
        changed |= hud_slider_row(ui, "Scale", &mut self.saturn.addons.hud.scale, 0.5..=2.0, "x");
        changed |= hud_slider_row(ui, "Opacity", &mut self.saturn.addons.hud.opacity, 0.0..=1.0, "");
        if changed {
            self.saturn.dirty = true;
        }
        close
    }

    fn hud_elements_menu(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new("Elements")
                .size(14.0)
                .strong()
                .color(SILVER),
        );
        ui.add_space(5.0);
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            let hud = &mut self.saturn.addons.hud;
            for (label, value) in [
                ("FPS", &mut hud.fps),
                ("CPS", &mut hud.cps),
                ("Coords", &mut hud.coordinates),
                ("Ping", &mut hud.ping),
                ("Totems", &mut hud.totems),
                ("Armor", &mut hud.armor),
                ("Effects", &mut hud.effects),
                ("Keys", &mut hud.keystrokes),
            ] {
                if segmented_chip(ui, label, *value, None).clicked() {
                    *value = !*value;
                    changed = true;
                }
            }
            if segmented_chip(ui, "Minimap", self.saturn.addons.minimap.enabled, None).clicked() {
                self.saturn.addons.minimap.enabled = !self.saturn.addons.minimap.enabled;
                changed = true;
            }
        });
        ui.add_space(5.0);
        ui.separator();
        changed |= hud_slider_row(ui, "Scale", &mut self.saturn.addons.hud.scale, 0.5..=2.0, "x");
        changed |= hud_slider_row(ui, "Opacity", &mut self.saturn.addons.hud.opacity, 0.0..=1.0, "");
        if changed {
            self.saturn.dirty = true;
        }
    }
}

fn hud_toggle_row(ui: &mut egui::Ui, label: &str, value: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).size(11.0).color(MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed = toggle_switch(ui, value).changed();
        });
    });
    changed
}

fn hud_slider_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).size(11.0).color(MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().slider_width = 130.0;
            changed = ui
                .add(egui::Slider::new(value, range).suffix(suffix))
                .changed();
        });
    });
    changed
}

fn panel_size(
    painter: &egui::Painter,
    font: &egui::FontId,
    lines: &[(String, Color32)],
    scale: f32,
) -> Vec2 {
    let width = lines
        .iter()
        .map(|(text, _)| {
            painter
                .layout_no_wrap(text.clone(), font.clone(), egui::Color32::PLACEHOLDER)
                .size()
                .x
        })
        .fold(0.0, f32::max);
    Vec2::new(
        width + 4.0 * scale,
        10.0 * lines.len() as f32 * scale + 2.0 * scale,
    )
}

fn draw_panel(
    painter: &egui::Painter,
    rect: Rect,
    font: &egui::FontId,
    lines: &[(String, Color32)],
    scale: f32,
    opacity: f32,
) {
    let alpha = (opacity.clamp(0.0, 1.0) * 200.0).round() as u8;
    painter.rect_filled(rect, 0.0, Color32::from_black_alpha(alpha));
    let step = 10.0 * scale;
    for (index, (text, color)) in lines.iter().enumerate() {
        let galley = painter.layout_no_wrap(text.clone(), font.clone(), *color);
        painter.galley(
            rect.min + Vec2::new(2.0 * scale, 2.0 * scale + index as f32 * step),
            galley,
            *color,
        );
    }
}

fn draw_keys(
    painter: &egui::Painter,
    rect: Rect,
    scale: f32,
    opacity: f32,
    display: addon_config::InputDisplay,
) {
    let keys = display != addon_config::InputDisplay::Mouse;
    let mouse = display != addon_config::InputDisplay::Keyboard;
    let alpha = (opacity.clamp(0.0, 1.0) * 200.0).round() as u8;
    let bw = 22.0 * scale;
    let bh = 16.0 * scale;
    let step_x = bw + 2.0 * scale;
    let step_y = bh + 2.0 * scale;
    let font = egui::FontId::monospace(6.8 * scale);
    let draw = |col: f32, row: f32, label: &str, held: bool| {
        let key = Rect::from_min_size(
            rect.min + Vec2::new(col * step_x, row * step_y),
            Vec2::new(bw, bh),
        );
        painter.rect_filled(
            key,
            0.0,
            if held {
                Color32::from_white_alpha(alpha)
            } else {
                Color32::from_black_alpha(alpha)
            },
        );
        let color = if held { Color32::BLACK } else { Color32::WHITE };
        let galley = painter.layout_no_wrap(label.to_owned(), font.clone(), color);
        painter.galley(
            Pos2::new(
                key.center().x - galley.size().x / 2.0,
                key.center().y - galley.size().y / 2.0,
            ),
            galley,
            color,
        );
    };
    if keys {
        draw(1.0, 0.0, "W", true);
        draw(0.0, 1.0, "A", false);
        draw(1.0, 1.0, "S", false);
        draw(2.0, 1.0, "D", false);
        draw(0.0, 2.0, "SHF", false);
        draw(1.0, 2.0, "SPC", false);
        draw(2.0, 2.0, "CTL", false);
    }
    if mouse {
        let row = if keys { 3.0 } else { 0.0 };
        draw(0.0, row, "LMB", true);
        draw(1.0, row, "RMB", false);
    }
}

fn draw_map(painter: &egui::Painter, rect: Rect, round: bool, rotate: bool) {
    let radius = rect.width() / 2.0;
    let center = rect.center();
    let inside = |p: Pos2| !round || (p - center).length() <= radius;
    if round {
        painter.circle_filled(center, radius, Color32::from_rgb(92, 146, 74));
    } else {
        painter.rect_filled(rect, 1.0, Color32::from_rgb(92, 146, 74));
    }
    let cells = 10;
    let cell_w = rect.width() / cells as f32;
    let cell_h = rect.height() / cells as f32;
    let colors = [
        Color32::from_rgb(104, 160, 84),
        Color32::from_rgb(84, 138, 68),
        Color32::from_rgb(72, 118, 60),
        Color32::from_rgb(67, 103, 55),
        Color32::from_rgb(82, 126, 77),
    ];
    for row in 0..cells {
        for col in 0..cells {
            let p = Pos2::new(
                rect.left() + (col as f32 + 0.5) * cell_w,
                rect.top() + (row as f32 + 0.5) * cell_h,
            );
            let river = (col as i32 - row as i32 - 2).abs() <= 0;
            let lake = (col as i32 - 7).abs() <= 1 && (row as i32 - 7).abs() <= 1;
            if (river || lake) && inside(p) {
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(p.x - cell_w / 2.0, p.y - cell_h / 2.0),
                        Vec2::new(cell_w + 0.5, cell_h + 0.5),
                    ),
                    0.0,
                    Color32::from_rgb(64, 111, 168),
                );
            } else if inside(p) && (col * 7 + row * 13) % 11 == 0 {
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(p.x - cell_w / 2.0, p.y - cell_h / 2.0),
                        Vec2::new(cell_w + 0.5, cell_h + 0.5),
                    ),
                    0.0,
                    colors[(col + row) % colors.len()],
                );
            }
        }
    }
    let arrow = 5.0;
    painter.add(egui::Shape::convex_polygon(
        vec![
            center + Vec2::new(0.0, -arrow),
            center + Vec2::new(arrow * 0.7, arrow * 0.8),
            center + Vec2::new(0.0, arrow * 0.3),
            center + Vec2::new(-arrow * 0.7, arrow * 0.8),
        ],
        Color32::WHITE,
        Stroke::NONE,
    ));
    if rotate {
        painter.text(
            Pos2::new(center.x, rect.top() + 2.0),
            egui::Align2::CENTER_TOP,
            "N",
            egui::FontId::monospace(8.0),
            Color32::WHITE,
        );
    }
}
