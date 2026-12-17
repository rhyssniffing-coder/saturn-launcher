use super::*;

impl Launcher {
    pub(super) fn ui_navigation(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let (mark, _) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
            if let Some(texture) = self.moon.as_ref().or(self.brand.as_ref()) {
                ui.painter().image(
                    texture.id(),
                    mark,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            ui.vertical(|ui| {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("SATURN")
                        .size(18.0)
                        .strong()
                        .color(SILVER),
                );
                ui.label(egui::RichText::new("LAUNCHER").size(9.0).color(FAINT));
            });
        });
        ui.add_space(34.0);
        for page in [Page::Play, Page::Versions, Page::Mods, Page::Servers, Page::SaturnMods] {
            if nav(ui, page.label(), page.icon(), self.page == page, self.moon.as_ref()).clicked() {
                self.goto(page);
            }
            ui.add_space(3.0);
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.label(
                egui::RichText::new(format!("Saturn {}", saturn_launcher::update::RELEASE_VERSION))
                    .size(10.0)
                    .color(FAINT),
            );
            ui.add_space(10.0);
            if nav(ui, "Discord", Icon::Discord, false, self.moon.as_ref()).clicked() {
                self.open_discord();
            }
            if nav(ui, "Settings", Icon::Settings, self.page == Page::Settings, self.moon.as_ref()).clicked() {
                self.goto(Page::Settings);
            }
            ui.add_space(8.0);
            // A background download lives above Settings, out of the way of
            // whatever page the player is on.
            self.ui_update_chip(ui);
            ui.add_space(9.0);
            ui.separator();
        });
        // A hairline down the rail's inner edge.
        let rect = ui.max_rect();
        ui.painter().line_segment(
            [
                Pos2::new(rect.right() + 13.5, rect.top() - 20.0),
                Pos2::new(rect.right() + 13.5, rect.bottom() + 20.0),
            ],
            egui::Stroke::new(1.0, BORDER),
        );
    }

    /// The boot screen: the mark pops in over a solid field, then the whole
    /// launcher fades in behind it. Painted on a fresh painter so the root's
    /// reveal opacity never dims the intro itself.
    pub(super) fn paint_intro(&self, root: &mut egui::Ui, elapsed: f32, alpha: f32) {
        let rect = root.max_rect();
        let painter = egui::Painter::new(root.ctx().clone(), root.layer_id(), rect);
        painter.rect_filled(rect, 0.0, BACKGROUND.gamma_multiply(alpha));
        let pop = motion::ease_out_back((elapsed / 0.40).min(1.0));
        let size = 88.0 * (0.82 + 0.18 * pop);
        let center = Pos2::new(rect.center().x, rect.center().y - 30.0);
        if let Some(brand) = &self.brand {
            painter.image(
                brand.id(),
                Rect::from_center_size(center, Vec2::splat(size)),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE.gamma_multiply(alpha),
            );
        }
        let wordmark = center + Vec2::new(0.0, size * 0.5 + 26.0);
        painter.text(
            wordmark,
            egui::Align2::CENTER_CENTER,
            "SATURN",
            egui::FontId::proportional(24.0),
            SILVER.gamma_multiply(alpha),
        );
        painter.text(
            wordmark + Vec2::new(0.0, 22.0),
            egui::Align2::CENTER_CENTER,
            "L A U N C H E R",
            egui::FontId::proportional(10.0),
            FAINT.gamma_multiply(alpha),
        );
        let rule_w = 120.0 * motion::ease_out_cubic((elapsed / 0.50).min(1.0));
        let rule = Rect::from_center_size(wordmark + Vec2::new(0.0, 40.0), Vec2::new(rule_w, 2.0));
        painter.rect_filled(rule, 1.0, ACCENT.gamma_multiply(alpha * 0.8));
    }

    pub(super) fn ui_header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if self.page == Page::Profiles {
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::click());
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                let ctx = ui.ctx().clone();
                let hover = motion::spring(&ctx, response.id.with("back"), response.hovered(), 0.14);
                if hover > 0.01 {
                    motion::control_face(ui.painter(), rect, 7.0, hover, 0.0);
                }
                let center = rect.center();
                let stroke = Stroke::new(1.5, lerp_color(MUTED, SILVER, hover));
                ui.painter().line_segment(
                    [
                        Pos2::new(center.x + 3.0, center.y - 5.0),
                        Pos2::new(center.x - 3.0, center.y),
                    ],
                    stroke,
                );
                ui.painter().line_segment(
                    [
                        Pos2::new(center.x - 3.0, center.y),
                        Pos2::new(center.x + 3.0, center.y + 5.0),
                    ],
                    stroke,
                );
                if response.clicked() {
                    self.goto(Page::Play);
                }
                ui.add_space(5.0);
            } else {
                ui.add_space(1.0);
            }
            let title = if self.page == Page::Profiles {
                format!("{} profiles", self.profile_family.label())
            } else {
                self.page.label().to_string()
            };
            ui.label(egui::RichText::new(title).size(26.0).strong().color(SILVER));
        });
    }

    pub(super) fn ui_dock(&mut self, ui: &mut egui::Ui) {
        let top = ui.max_rect().top() - 16.0;
        // Hairline across the dock's top edge.
        ui.painter().line_segment(
            [
                Pos2::new(ui.max_rect().left() - 28.0, top),
                Pos2::new(ui.max_rect().right() + 28.0, top),
            ],
            egui::Stroke::new(1.0, BORDER),
        );
        if let Some(progress) = self.global_progress() {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(&progress.title)
                        .size(11.0)
                        .color(ACCENT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(fraction) = progress.fraction {
                        ui.label(
                            egui::RichText::new(format!("{:.0}%", fraction * 100.0))
                                .size(10.0)
                                .color(MUTED),
                        );
                    }
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&progress.detail)
                                .size(10.0)
                                .color(FAINT),
                        )
                        .truncate(),
                    );
                });
            });
            let (bar, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 3.0), egui::Sense::hover());
            motion::progress_rail(
                ui.ctx(),
                ui.painter(),
                bar,
                progress.fraction,
                !self.cfg.reduced_motion && self.active,
            );
            ui.add_space(10.0);
        }
        ui.horizontal(|ui| {
            self.ui_dock_profile_button(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let launching = self.launching();
                let running = self.running();
                let native_setup = self.cfg.engine == Engine::Native && self.native_needs_setup();
                let can_launch = !running && !launching && self.mutation.is_none()
                    && !self.settings_dirty && !(native_setup && self.native_job.is_some());
                let text = if self.native_setting_up {
                    "Setting up"
                } else if native_setup && self.native_job.is_some() {
                    "Checking Saturn"
                } else if native_setup {
                    "Set up Saturn"
                } else if launching {
                    "Starting"
                } else if running {
                    "Playing"
                } else if self.cfg.version.is_empty() {
                    "Choose version"
                } else {
                    "Play"
                };

                let (rect, response) = ui.allocate_exact_size(Vec2::new(166.0, 48.0), egui::Sense::click());
                let response = response.on_hover_cursor(if can_launch {
                    egui::CursorIcon::PointingHand
                } else {
                    egui::CursorIcon::Default
                });
                let ctx = ui.ctx().clone();
                let hover = motion::spring(&ctx, response.id.with("h"), response.hovered() && can_launch, 0.16);
                let press = motion::spring(&ctx, response.id.with("p"), response.is_pointer_button_down_on() && can_launch, 0.09);
                let busy = motion::spring(&ctx, response.id.with("b"), launching || running, 0.25);
                let flash = motion::click_flash(&ctx, response.id.with("f"), response.clicked() && can_launch);
                let rect = rect.shrink(press * 3.0).translate(Vec2::new(0.0, press));
                let painter = ui.painter().clone();

                if can_launch || busy > 0.01 {
                    motion::drop_shadow(&painter, rect, 10.0, 0.55 + hover * 0.8 - press * 0.4);
                    painter.add(eframe::egui::epaint::RectShape::filled(
                        rect,
                        10.0,
                        lerp_color(
                            lerp_color(
                                lerp_color(Color32::from_rgb(212, 225, 231), Color32::WHITE, hover * (1.0 - press * 0.6)),
                                Color32::from_rgb(176, 190, 198),
                                press * 0.55,
                            ),
                            Color32::from_rgb(150, 194, 164),
                            busy,
                        ),
                    ));
                    motion::flash(&painter, rect, 10.0, flash);
                } else {
                    painter.add(eframe::egui::epaint::RectShape::filled(rect, 10.0, SUNKEN));
                    painter.add(eframe::egui::epaint::RectShape::stroke(
                        rect,
                        10.0,
                        egui::Stroke::new(1.0, BORDER),
                        egui::StrokeKind::Inside,
                    ));
                }
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(16.0),
                    if can_launch || busy > 0.01 { BACKGROUND } else { FAINT },
                );
                if response.clicked() && can_launch {
                    if native_setup {
                        self.setup_native();
                    } else if self.cfg.version.is_empty() {
                        self.goto(Page::Versions);
                    } else {
                        self.play();
                    }
                }
                if self.settings_dirty {
                    response.on_hover_text("Save or discard your settings before launching.");
                }

                let (log_rect, log_response) =
                    ui.allocate_exact_size(Vec2::splat(34.0), egui::Sense::click());
                let log_hover = motion::spring(
                    &ctx,
                    log_response.id.with("h"),
                    log_response.hovered(),
                    0.14,
                );
                if log_hover > 0.01 {
                    motion::surface(&painter, log_rect, 8.0, log_hover, 0.0);
                }
                icon(
                    &painter,
                    log_rect.shrink(9.0),
                    Icon::Log,
                    lerp_color(MUTED, SILVER, log_hover),
                );
                if log_response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Open game console")
                    .clicked()
                {
                    self.log_open = true;
                }
            });
        });
    }

    pub(super) fn ui_play(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().id_salt("play-content").auto_shrink([false, false]).show(ui, |ui| {
            let width = ui.available_width();
            let height = (width * 0.315).clamp(225.0, 290.0);
            reveal(ui, true, |ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
                ui.painter().rect_filled(rect, 12.0, SURFACE);
                if let Some(hero) = &self.hero {
                    let mut uv = cover_uv(hero.size_vec2(), rect.size());
                    if self.cfg.ambient_motion && !self.cfg.reduced_motion && self.active {
                        let t = ui.input(|i| i.time) as f32;
                        let pan = Vec2::new((t * 0.05).sin() * 0.012, (t * 0.041 + 1.3).sin() * 0.008);
                        uv = Rect::from_center_size(uv.center() + pan, uv.size() / 1.06);
                    }
                    egui::Image::new(hero)
                        .uv(uv)
                        .fit_to_exact_size(rect.size())
                        .maintain_aspect_ratio(false)
                        .corner_radius(12.0)
                        .paint_at(ui, rect);
                } else if let Some(moon) = self.moon.as_ref().or(self.brand.as_ref()) {
                    let mark = Rect::from_center_size(rect.center(), Vec2::splat(height * 0.42));
                    ui.painter().image(
                        moon.id(),
                        mark,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                ui.painter().rect_stroke(rect, 12.0, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
            });
            ui.add_space(16.0);
            let gap = 12.0;
            let card_w = ((ui.available_width() - gap * 2.0) / 3.0).max(150.0);
            ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
            ui.horizontal_wrapped(|ui| {
                for family in Family::ALL {
                    let installed = if family == Family::Saturn {
                        usize::from(self.native_api.is_some() && self.native_resources_ready)
                    } else {
                        self.versions
                            .iter()
                            .filter(|row| Family::of(row.version.loader) == family)
                            .count()
                    };
                    let selected = self.family == family;
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(card_w, 92.0), egui::Sense::click());
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let ctx = ui.ctx().clone();
                    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered(), 0.14);
                    let on = motion::spring(&ctx, response.id.with("s"), selected, 0.2);
                    let flash = motion::click_flash(&ctx, response.id.with("f"), response.clicked());
                    ui.painter().add(eframe::egui::epaint::RectShape::filled(
                        rect,
                        10.0,
                        lerp_color(lerp_color(SURFACE, RAISED, hover), SELECTED, on * 0.7),
                    ));
                    ui.painter().add(eframe::egui::epaint::RectShape::stroke(
                        rect,
                        10.0,
                        Stroke::new(1.0, lerp_color(BORDER, ACCENT, on * 0.55)),
                        egui::StrokeKind::Inside,
                    ));
                    motion::flash(ui.painter(), rect, 10.0, flash);
                    let icon_rect = Rect::from_center_size(
                        Pos2::new(rect.left() + 32.0, rect.top() + 32.0),
                        Vec2::splat(28.0),
                    );
                    self.paint_family(ui, icon_rect, family);
                    let ink = lerp_color(MUTED, SILVER, hover.max(on));
                    ui.painter().text(
                        Pos2::new(rect.left() + 58.0, rect.top() + 16.0),
                        egui::Align2::LEFT_TOP,
                        family.label(),
                        egui::FontId::proportional(14.0),
                        ink,
                    );
                    ui.painter().text(
                        Pos2::new(rect.left() + 58.0, rect.top() + 40.0),
                        egui::Align2::LEFT_TOP,
                        if installed == 0 {
                            "Not installed".to_owned()
                        } else {
                            format!("{installed} installed")
                        },
                        egui::FontId::proportional(10.5),
                        if installed == 0 { FAINT } else { GOOD },
                    );
                    ui.painter().text(
                        Pos2::new(rect.right() - 16.0, rect.center().y),
                        egui::Align2::RIGHT_CENTER,
                        "Explore",
                        egui::FontId::proportional(10.5),
                        lerp_color(FAINT, ACCENT, hover),
                    );
                    if response.clicked() {
                        self.family = family;
                        self.offer_filter_dirty = true;
                        self.versions_installed_only = true;
                        self.goto(Page::Versions);
                    }
                }
            });
            ui.add_space(16.0);
            if self.native_needs_setup() && (self.cfg.engine == Engine::Native || self.cfg.version.is_empty()) {
                self.ui_native_setup(ui);
            }
        });
    }

    pub(super) fn ui_versions(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for family in Family::ALL {
                reveal(ui, false, |ui| {
                    let chosen = self.family == family;
                    let font = egui::FontId::proportional(12.0);
                    let galley = ui.painter().layout_no_wrap(
                        family.label().to_owned(),
                        font.clone(),
                        Color32::PLACEHOLDER,
                    );
                    let width = 12.0 + 18.0 + 8.0 + galley.size().x + 14.0;
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(width, 36.0), egui::Sense::click());
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let ctx = ui.ctx().clone();
                    let hover = motion::spring(&ctx, response.id.with("h"), response.hovered(), 0.14);
                    let on = motion::spring(&ctx, response.id.with("s"), chosen, 0.2);
                    let flash = motion::click_flash(&ctx, response.id.with("f"), response.clicked());
                    let fill = if on > 0.01 {
                        lerp_color(SURFACE, SILVER, on)
                    } else {
                        lerp_color(Color32::TRANSPARENT, SURFACE, hover)
                    };
                    ui.painter().add(eframe::egui::epaint::RectShape::filled(rect, 9.0, fill));
                    if on < 0.99 {
                        ui.painter().add(eframe::egui::epaint::RectShape::stroke(
                            rect,
                            9.0,
                            Stroke::new(1.0, lerp_color(BORDER, FAINT, hover * 0.5)),
                            egui::StrokeKind::Inside,
                        ));
                    }
                    motion::flash(ui.painter(), rect, 9.0, flash);
                    self.paint_family(
                        ui,
                        Rect::from_center_size(
                            Pos2::new(rect.left() + 21.0, rect.center().y),
                            Vec2::splat(18.0),
                        ),
                        family,
                    );
                    ui.painter().text(
                        Pos2::new(rect.left() + 38.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        family.label(),
                        font,
                        lerp_color(lerp_color(MUTED, SILVER, hover), BACKGROUND, on),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Tab, true, chosen, family.label())
                    });
                    if response.clicked() {
                        self.family = family;
                        self.offer_filter_dirty = true;
                    }
                });
            }
        });
        ui.add_space(14.0);
        reveal(ui, false, |ui| {
            let frame = egui::Frame::NONE
                .fill(SURFACE)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(11.0)
                .inner_margin(egui::Margin::symmetric(10, 7));
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    let refreshing = if self.family == Family::Saturn {
                        self.native_job.is_some() || self.native_setting_up
                    } else {
                        self.catalog_job.is_some()
                    };
                    self.offer_filter_dirty |= search_box(
                        ui,
                        &mut self.version_query,
                        "Search versions",
                        (ui.available_width() - 300.0).max(160.0),
                    )
                    .changed();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if refresh_button(ui, refreshing, !refreshing).clicked() && !refreshing {
                            self.refresh_inventory();
                            if self.family == Family::Saturn {
                                self.probe_native(false);
                            } else {
                                self.load_catalog(true);
                            }
                        }
                        let previous = self.channel;
                        let response = filter_pill(ui, self.channel.label());
                        egui::Popup::menu(&response).width(146.0).show(|ui| {
                            for channel in [
                                ChannelFilter::All,
                                ChannelFilter::Release,
                                ChannelFilter::Snapshot,
                                ChannelFilter::Historical,
                            ] {
                                if ui
                                    .selectable_label(self.channel == channel, channel.label())
                                    .clicked()
                                {
                                    self.channel = channel;
                                    ui.close();
                                }
                            }
                        });
                        self.offer_filter_dirty |= previous != self.channel;
                        let installed = if self.versions.is_empty() {
                            "Installed".to_owned()
                        } else {
                            format!("Installed ({})", self.versions.len())
                        };
                        let entries = [
                            ("All", !self.versions_installed_only),
                            (installed.as_str(), self.versions_installed_only),
                        ];
                        if let Some(index) = segmented_group(ui, &entries) {
                            self.versions_installed_only = index == 1;
                        }
                    });
                });
            });
        });
        ui.add_space(11.0);
        if self.family == Family::Saturn {
            self.ui_saturn_version(ui);
            return;
        }
        if self.versions_installed_only {
            let query = self.version_query.trim().to_ascii_lowercase();
            let listed: Vec<_> = self
                .versions
                .iter()
                .filter(|row| {
                    Family::of(row.version.loader) == self.family
                        && (query.is_empty()
                            || row.version.id.to_ascii_lowercase().contains(&query))
                })
                .cloned()
                .collect();
            if !listed.is_empty() {
                reveal(ui, false, |ui| {
                    ui.horizontal(|ui| {
                        eyebrow(ui, &format!("{} INSTALLED", listed.len()));
                    });
                });
                ui.add_space(6.0);
            } else {
                empty(ui, "No installed versions", "", Icon::Versions);
            }
            egui::ScrollArea::vertical()
                .id_salt("installed-library")
                .auto_shrink([false, false])
                .show_rows(ui, 64.0, listed.len(), |ui, range| {
                    for index in range {
                        scroll_reveal(
                            ui,
                            ("installed-version", listed[index].version.id.clone()),
                            index,
                            64.0,
                            |ui| self.local_version_row(ui, &listed[index], true),
                        );
                    }
                });
            return;
        }
        if self.offer_filter_dirty {
            self.offer_indices = library::filtered_offers(
                &self.catalog,
                self.family,
                self.channel,
                &self.version_query,
            );
            self.offer_filter_dirty = false;
        }
        reveal(ui, false, |ui| {
            ui.horizontal(|ui| {
                let count = self.offer_indices.len();
                eyebrow(ui, &if count == 0 { "VERSIONS".to_owned() } else { format!("{count} VERSIONS") });
                if self.catalog_job.is_some() {
                    subtitle(ui, "Refreshing catalog...");
                }
                if !self.catalog.errors.is_empty() {
                    ui.label(
                        egui::RichText::new("Some sources unavailable")
                            .size(11.0)
                            .color(WARN),
                    )
                    .on_hover_text(self.catalog.errors.join("\n"));
                }
            });
        });
        ui.add_space(6.0);
        if self.offer_indices.is_empty() {
            empty(
                ui,
                if self.catalog_job.is_some() {
                    "Loading versions"
                } else {
                    "No matching versions"
                },
                if self.catalog_job.is_some() {
                    "Still loading…"
                } else {
                    ""
                },
                Icon::Versions,
            );
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("catalog-library")
            .auto_shrink([false, false])
            .show_rows(ui, 64.0, self.offer_indices.len(), |ui, range| {
                for index in range {
                    let offer = self.catalog.offers[self.offer_indices[index]].clone();
                    scroll_reveal(
                        ui,
                        ("offer", offer.id.clone()),
                        index,
                        64.0,
                        |ui| self.offer_row(ui, offer),
                    );
                }
            });
    }

    fn offer_row(&mut self, ui: &mut egui::Ui, offer: Offer) {
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.0), egui::Sense::hover());
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, BORDER.gamma_multiply(0.65)),
        );
        let selected =
            self.cfg.version == offer.id && self.cfg.engine != Engine::Native;
        row_surface(ui, rect, response.id, response.hovered(), selected);
        self.paint_family(
            ui,
            Rect::from_min_size(rect.min + Vec2::new(7.0, 18.0), Vec2::splat(27.0)),
            self.family,
        );
        let info = Rect::from_min_max(
            rect.min + Vec2::new(48.0, 11.0),
            rect.max - Vec2::new(120.0, 9.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(info), |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&offer.game_version)
                        .size(14.0)
                        .color(SILVER),
                )
                .truncate(),
            );
            let detail = if offer.is_loader() {
                format!("{}  ·  {}", self.family.label(), offer.loader_version)
            } else {
                offer.subtitle()
            };
            ui.add(
                egui::Label::new(egui::RichText::new(detail).size(11.0).color(MUTED)).truncate(),
            );
        });
        let installed = self
            .versions
            .iter()
            .find(|row| row.version.id == offer.id)
            .cloned();
        let manual = matches!(self.family, Family::Forge | Family::NeoForge);
        let busy = self.mutation.is_some() || self.running();
        let (text, enabled) = match &installed {
            Some(row) if row.version.readiness.java_ready => (
                if self.cfg.version == row.version.id && self.cfg.engine != Engine::Native {
                    "Selected"
                } else {
                    "Select"
                },
                !busy,
            ),
            Some(_) if manual => ("Setup", !busy),
            None if manual => ("Setup", !busy),
            Some(_) => ("Repair", !busy),
            None => ("Install", !busy),
        };
        let target = Rect::from_center_size(
            rect.right_center() - Vec2::new(46.0, 0.0),
            Vec2::new(91.0, 30.0),
        );
        let clicked = ui
            .scope_builder(egui::UiBuilder::new().max_rect(target), |ui| {
                ui.add_enabled(
                    enabled && text != "Selected",
                    egui::Button::new(egui::RichText::new(text).size(12.0)).min_size(target.size()),
                )
                .clicked()
            })
            .inner;
        if clicked {
            if let Some(row) = installed.filter(|row| row.version.readiness.java_ready) {
                self.select_version(&row.version.id, Engine::Java);
            } else if manual {
                self.note("Forge and NeoForge require their official client installer. Install into your Minecraft folder, then refresh this library. Existing prepared versions can be selected here.");
                self.ctx
                    .open_url(egui::OpenUrl::new_tab(if self.family == Family::Forge {
                        "https://files.minecraftforge.net/"
                    } else {
                        "https://neoforged.net/"
                    }));
            } else {
                self.install_offer(offer);
            }
        }
    }

    fn local_version_row(&mut self, ui: &mut egui::Ui, row: &LocalVersion, detailed: bool) {
        let selected = self.cfg.version == row.version.id && self.cfg.engine != Engine::Native;
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.0), egui::Sense::hover());
        row_surface(ui, rect, response.id, response.hovered(), selected);
        self.paint_family(
            ui,
            Rect::from_min_size(rect.min + Vec2::new(11.0, 18.0), Vec2::splat(27.0)),
            Family::of(row.version.loader),
        );
        let info = Rect::from_min_max(
            rect.min + Vec2::new(52.0, 11.0),
            rect.max - Vec2::new(112.0, 8.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(info), |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&row.version.id)
                        .size(13.0)
                        .color(SILVER),
                )
                .truncate(),
            );
            let detail = if detailed {
                format!(
                    "{}  ·  {}  ·  {}",
                    row.version.loader.label(),
                    row.source.label(),
                    row.version.state().label()
                )
            } else {
                format!(
                    "{}  ·  {}",
                    row.version.loader.label(),
                    row.version.state().label()
                )
            };
            ui.add(
                egui::Label::new(egui::RichText::new(detail).size(11.0).color(MUTED)).truncate(),
            );
        });
        let target = Rect::from_center_size(
            rect.right_center() - Vec2::new(48.0, 0.0),
            Vec2::new(87.0, 29.0),
        );
        let can_select = self.mutation.is_none()
            && !self.settings_dirty
            && !self.target_busy(&self.profile_dir());
        if selected {
            icon(
                ui.painter(),
                Rect::from_center_size(target.center() - Vec2::new(29.0, 0.0), Vec2::splat(14.0)),
                Icon::Check,
                ACCENT,
            );
            ui.painter().text(
                target.center() + Vec2::new(11.0, 0.0),
                egui::Align2::CENTER_CENTER,
                "Selected",
                egui::FontId::proportional(11.0),
                MUTED,
            );
        } else {
            let clicked = ui
                .scope_builder(egui::UiBuilder::new().max_rect(target), |ui| {
                    ui.add_enabled(
                        can_select,
                        egui::Button::new("Select").min_size(target.size()),
                    )
                    .clicked()
                })
                .inner;
            if clicked {
                self.select_version(&row.version.id, Engine::Java);
            }
        }
        if let Some(problem) = &row.version.problem {
            response.on_hover_text(problem);
        }
    }

    fn ui_saturn_version(&mut self, ui: &mut egui::Ui) {
        let runtime = self.native_api.clone().filter(|api| {
            library::native_matches_filter(&api.minecraft_version, &api.saturn_version,
                self.channel, &self.version_query)
        });
        // The Saturn tab uses the same header, row gauge and list framing as
        // Vanilla/Fabric/Forge — no card, no secondary control row above it.
        reveal(ui, false, |ui| {
            ui.horizontal(|ui| {
                eyebrow(ui, &if runtime.is_some() { "1 VERSION".to_owned() } else { "VERSIONS".to_owned() });
                if self.native_job.is_some() {
                    subtitle(ui, "Refreshing catalog...");
                }
                if self.catalog.errors.is_empty() {
                    if let Some(problem) = &self.native_problem {
                        ui.label(
                            egui::RichText::new("Runtime needs attention")
                                .size(11.0)
                                .color(WARN),
                        )
                        .on_hover_text(problem);
                    }
                }
            });
        });
        ui.add_space(6.0);
        let Some(api) = runtime else {
            if self.native_api.is_some() {
                empty(ui, "No matching versions", "", Icon::Moon);
            } else {
                self.ui_native_setup(ui);
            }
            return;
        };
        if !self.native_resources_ready {
            self.ui_native_setup(ui);
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("catalog-saturn")
            .auto_shrink([false, false])
            .show_rows(ui, 64.0, 1, |ui, range| {
                for _ in range {
                    reveal(ui, false, |ui| self.saturn_offer_row(ui, &api));
                }
            });
    }

    pub(super) fn ui_native_setup(&mut self, ui: &mut egui::Ui) {
        let checking = self.native_job.is_some();
        let busy = self.native_setting_up;
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let (mark, _) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
            self.paint_family(ui, mark.shrink(4.0), Family::Saturn);
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(if busy { "Setting up Saturn" } else if checking {
                    "Checking for an installed Saturn runtime"
                } else { "Get Saturn ready to play" }).size(15.0).strong().color(SILVER));
                subtitle(ui, format!("Native client for Minecraft {}", native_setup::BUNDLED_MINECRAFT));
            });
        });
        ui.add_space(9.0);
        subtitle(ui, "Prepares the native client and the Minecraft files it needs.");
        subtitle(ui, "Minecraft Java Edition is required.");
        if busy {
            if let Some(progress) = self.mutation.as_ref().map(|mutation| mutation.job.snapshot()) {
                ui.add_space(8.0);
                subtitle(ui, &progress.title);
                subtitle(ui, &progress.detail);
                if let Some(fraction) = progress.fraction {
                    ui.add(egui::ProgressBar::new(fraction).desired_width(ui.available_width().min(400.0)));
                }
            }
        }
        if let Some(error) = &self.native_setup_error {
            ui.add_space(6.0);
            ui.add(egui::Label::new(egui::RichText::new(error).size(11.0).color(WARN)).wrap());
        }
        ui.add_space(10.0);
        let label = if busy { "Setting up..." } else if checking { "Checking..." }
            else if self.native_setup_error.is_some() { "Retry setup" } else { "Set up Saturn" };
        if primary(ui, label, !busy && !checking && self.mutation.is_none()
            && !self.running() && !self.settings_dirty).clicked() {
            self.setup_native();
        }
        if self.settings_dirty { subtitle(ui, "Save or discard your open settings draft first."); }
    }

    /// Same 64 pt gauge as `offer_row`: separator, 27 pt edition mark, 14 pt
    /// title, 11 pt detail, 91x30 button 46 pt in from the right edge.
    fn saturn_offer_row(&mut self, ui: &mut egui::Ui, api: &LaunchApi) {
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.0), egui::Sense::hover());
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, BORDER.gamma_multiply(0.65)),
        );
        let selected = self.cfg.engine == Engine::Native
            && self.cfg.version == api.minecraft_version;
        row_surface(ui, rect, response.id, response.hovered(), selected);
        self.paint_family(
            ui,
            Rect::from_min_size(rect.min + Vec2::new(7.0, 18.0), Vec2::splat(27.0)),
            Family::Saturn,
        );
        let detail = format!(
            "Saturn {}  ·  {}",
            api.saturn_version,
            if self.native_resources_ready { "Installed" } else { "Resources needed" }
        );
        let info = Rect::from_min_max(
            rect.min + Vec2::new(48.0, 11.0),
            rect.max - Vec2::new(120.0, 9.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(info), |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&api.minecraft_version)
                        .size(14.0)
                        .color(SILVER),
                )
                .truncate(),
            );
            ui.add(
                egui::Label::new(egui::RichText::new(detail).size(11.0).color(MUTED))
                    .truncate(),
            );
        });
        let ready = self.native_resources_ready;
        let text = if !ready { "Setup" } else if selected { "Selected" } else { "Select" };
        let busy = self.mutation.is_some() || self.running() || self.settings_dirty;
        let target = Rect::from_center_size(
            rect.right_center() - Vec2::new(46.0, 0.0),
            Vec2::new(91.0, 30.0),
        );
        let clicked = ui
            .scope_builder(egui::UiBuilder::new().max_rect(target), |ui| {
                ui.add_enabled(
                    !busy && text != "Selected",
                    egui::Button::new(egui::RichText::new(text).size(12.0))
                        .min_size(target.size()),
                )
                .clicked()
            })
            .inner;
        if clicked {
            if ready {
                self.select_version(&api.minecraft_version, Engine::Native);
            } else {
                self.setup_native();
            }
        }
    }

    pub(super) fn paint_family(&self, ui: &egui::Ui, rect: Rect, family: Family) {
        let image = if family == Family::Saturn {
            self.moon.as_ref().or(self.brand.as_ref())
        } else {
            self.edition_icons
                .iter()
                .find(|(kind, _)| *kind == family)
                .map(|(_, image)| image)
        };
        if let Some(image) = image {
            ui.painter().image(
                image.id(),
                rect,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            return;
        }
        match family {
            Family::Saturn => icon(ui.painter(), rect, Icon::Moon, ACCENT),
            Family::Vanilla => {
                let p = |x: f32, y: f32| rect.min + Vec2::new(rect.width() * x, rect.height() * y);
                for (points, color) in [
                    (
                        vec![p(0.08, 0.29), p(0.5, 0.06), p(0.92, 0.29), p(0.5, 0.54)],
                        Color32::from_rgb(118, 155, 87),
                    ),
                    (
                        vec![p(0.08, 0.29), p(0.5, 0.54), p(0.5, 0.94), p(0.08, 0.69)],
                        Color32::from_rgb(111, 80, 52),
                    ),
                    (
                        vec![p(0.5, 0.54), p(0.92, 0.29), p(0.92, 0.69), p(0.5, 0.94)],
                        Color32::from_rgb(83, 65, 48),
                    ),
                ] {
                    ui.painter()
                        .add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
                }
            }
            _ => {
                ui.painter().rect_stroke(
                    rect.shrink(1.0),
                    5.0,
                    Stroke::new(1.0, FAINT),
                    egui::StrokeKind::Inside,
                );
                let mark = match family {
                    Family::Fabric => "F",
                    Family::Quilt => "Q",
                    Family::Forge => "F",
                    Family::NeoForge => "N",
                    _ => "",
                };
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    mark,
                    egui::FontId::proportional(rect.height() * 0.58),
                    MUTED,
                );
            }
        }
    }

    pub(super) fn ui_native_mods(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().id_salt("saturn-mods").auto_shrink([false, false]).show(ui, |ui| {
            let native = self.cfg.engine == Engine::Native;
            if !native {
                card_show(ui, |ui| {
                    ui.horizontal(|ui| {
                        subtitle(ui, "Saturn packs need the Saturn runtime.");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if button(ui, "Choose Saturn").clicked() {
                                self.family = Family::Saturn;
                                self.goto(Page::Versions);
                            }
                        });
                    });
                });
                ui.add_space(12.0);
            }
            if let Some(error) = self.saturn.error.clone() {
                card_show(ui, |ui| {
                    ui.label(egui::RichText::new(error).size(12.0).color(BAD));
                });
                ui.add_space(8.0);
            }
            if self.saturn.job.is_some() {
                subtitle(ui, "Reading Saturn add-ons and packs...");
                ui.add_space(8.0);
            }
            ui.horizontal(|ui| {
                for tab in SaturnTab::ALL {
                    reveal(ui, false, |ui| {
                        if pill_tab(ui, tab.label(), self.saturn.tab == tab).clicked() {
                            self.saturn.tab = tab;
                        }
                    });
                    ui.add_space(6.0);
                }
            });
            ui.add_space(12.0);
            match self.saturn.tab {
                SaturnTab::Packs => self.ui_saturn_packs(ui, native),
                SaturnTab::Resources => self.ui_saturn_resources(ui, native),
                SaturnTab::Shaders => self.ui_saturn_shaders(ui, native),
                SaturnTab::Addons => self.ui_saturn_addons(ui, native),
            }
        });
    }

    pub(super) fn saturn_controls_enabled(&self, native: bool) -> bool {
        native
            && self.mutation.is_none()
            && self.saturn.job.is_none()
            && !self.settings_dirty
            && !self.cfg.version.is_empty()
            && !self.target_busy(&self.profile_dir())
            && self
                .saturn
                .dir
                .as_deref()
                .map_or(false, |path| same_path(path, &self.profile_dir()))
    }

    fn ui_saturn_packs(&mut self, ui: &mut egui::Ui, native: bool) {
        let enabled = native
            && self.mutation.is_none()
            && !self.target_busy(&self.profile_dir())
            && !self.cfg.version.is_empty();
        ui.horizontal(|ui| {
            eyebrow(ui, "SATURN CLIENT");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_btn(ui, "Refresh", false, enabled).clicked() {
                    self.refresh_native_mods();
                    self.refresh_saturn_page();
                }
                if button(ui, "Module Manager").clicked() {
                    self.saturn.client_modal_open = true;
                }
            });
        });
        ui.add_space(6.0);
        let client: Vec<_> = self
            .native_mods
            .clone()
            .into_iter()
            .filter(|entry| entry.id == saturn_addons::SATURN_CLIENT_ID)
            .collect();
        if client.is_empty() {
            empty(
                ui,
                "Saturn Client is not installed",
                "Set up Saturn from the Play page.",
                Icon::Moon,
            );
        }
        for (index, entry) in client.into_iter().enumerate() {
            scroll_reveal(
                ui,
                ("saturn-client-card", entry.id.clone()),
                index,
                76.0,
                |ui| {
            card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), egui::Sense::hover());
                    motion::icon_tile(ui.painter(), icon_rect, 8.0);
                    if let Some(moon) = self.moon.as_ref() {
                        ui.painter().image(
                            moon.id(),
                            icon_rect.shrink(5.0),
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        icon(ui.painter(), icon_rect.shrink(6.0), Icon::Moon, ACCENT);
                    }
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(&entry.title).size(13.5).strong().color(SILVER));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut on = entry.enabled;
                        if toggle_switch(ui, &mut on).changed() {
                            let dir = self.profile_dir();
                            let target = dir.clone();
                            let id = entry.id.clone();
                            let job = Job::spawn(self.wake.clone(), "Updating native pack", move |_| {
                                mods::set_enabled(&dir, &id, on)?;
                                Ok(MutationResult::ModsChanged(format!(
                                    "{id} {}.",
                                    if on { "enabled" } else { "disabled" }
                                )))
                            });
                            self.mutation = Some(Mutation {
                                job,
                                targets: vec![target],
                            });
                        }
                    });
                });
            });
                },
            );
            ui.add_space(6.0);
        }
    }

    pub(super) fn ui_saturn_client_module_manager(&mut self, ctx: &egui::Context) {
        if !self.saturn.client_modal_open {
            return;
        }

        let mut open = self.saturn.client_modal_open;
        let mut save_requested = false;
        let mut reset_requested = false;
        let mut close_requested = false;

        egui::Window::new("Saturn Client · Module Manager")
            .open(&mut open)
            .default_size([760.0, 580.0])
            .min_width(620.0)
            .min_height(460.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Saturn Client")
                                    .size(17.0)
                                    .strong()
                                    .color(SILVER),
                            );
                        });
                        subtitle(ui, "Right Shift opens the in-game overlay.");
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut master_on = self.saturn.addons.saturn_client.enabled;
                        if toggle_switch(ui, &mut master_on).changed() {
                            self.saturn.addons.saturn_client.enabled = master_on;
                            self.saturn.dirty = true;
                        }
                        status_badge(
                            ui,
                            master_on,
                            if master_on { "ACTIVE" } else { "DISABLED" },
                        );
                        ui.label(egui::RichText::new("Master Client:").size(12.0).color(MUTED));
                    });
                });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    let mut strict = self.saturn.addons.saturn_client.legit_mode;
                    if ui
                        .checkbox(
                            &mut strict,
                            egui::RichText::new(
                                "Strict preset — disable blatant modules, clamp the rest",
                            )
                            .size(12.0)
                            .color(MUTED),
                        )
                        .changed()
                    {
                        self.saturn.addons.saturn_client.legit_mode = strict;
                        self.saturn.dirty = true;
                    }
                });
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    for cat in SaturnClientCategory::ALL {
                        reveal(ui, false, |ui| {
                            if pill_tab(ui, cat.label(), self.saturn.client_category == cat).clicked() {
                                self.saturn.client_category = cat;
                            }
                        });
                        ui.add_space(6.0);
                    }
                });

                ui.add_space(10.0);

                egui::ScrollArea::vertical()
                    .max_height(380.0)
                    .show(ui, |ui| {
                        let dirty = &mut self.saturn.dirty;
                        match self.saturn.client_category {
                            SaturnClientCategory::Combat => {
                                ui_module_card(ui, "KillAura", &mut self.saturn.addons.saturn_client.killaura, dirty);
                                ui_module_card(ui, "TriggerBot", &mut self.saturn.addons.saturn_client.triggerbot, dirty);
                                ui_module_card(ui, "Criticals", &mut self.saturn.addons.saturn_client.criticals, dirty);
                                ui_module_card(ui, "AutoArmor", &mut self.saturn.addons.saturn_client.auto_armor, dirty);
                                ui_module_card(ui, "AutoTotem", &mut self.saturn.addons.saturn_client.auto_totem, dirty);
                                ui_module_card(ui, "FastBow", &mut self.saturn.addons.saturn_client.fast_bow, dirty);
                                ui_module_card(ui, "BowAimbot", &mut self.saturn.addons.saturn_client.bow_aimbot, dirty);
                                ui_module_card(ui, "AutoWeapon", &mut self.saturn.addons.saturn_client.auto_weapon, dirty);
                                ui_module_card(ui, "Hitbox ESP", &mut self.saturn.addons.saturn_client.hitbox_display, dirty);
                                card_show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Reach Distance").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut reach = self.saturn.addons.saturn_client.reach_distance;
                                            if ui.add(egui::Slider::new(&mut reach, 3.0..=6.0).suffix(" blocks").step_by(0.1)).changed() {
                                                self.saturn.addons.saturn_client.reach_distance = reach;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                });
                            }
                            SaturnClientCategory::Movement => {
                                ui_module_card(ui, "Flight", &mut self.saturn.addons.saturn_client.flight, dirty);
                                card_show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Flight Speed").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut speed = self.saturn.addons.saturn_client.flight_speed;
                                            if ui.add(egui::Slider::new(&mut speed, 0.5..=5.0).suffix("x").step_by(0.25)).changed() {
                                                self.saturn.addons.saturn_client.flight_speed = speed;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Vertical Speed").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut vertical = self.saturn.addons.saturn_client.flight_vertical;
                                            if ui.add(egui::Slider::new(&mut vertical, 0.25..=3.0).suffix("x").step_by(0.25)).changed() {
                                                self.saturn.addons.saturn_client.flight_vertical = vertical;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Mode").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut mode = self.saturn.addons.saturn_client.flight_mode;
                                            let before = mode;
                                            egui::ComboBox::from_id_salt("flight_mode")
                                                .selected_text(match mode {
                                                    addon_config::FlightMode::Vanilla => "Vanilla (needs flight)",
                                                    addon_config::FlightMode::Velocity => "Velocity (anywhere)",
                                                })
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(&mut mode, addon_config::FlightMode::Vanilla, "Vanilla (needs flight)");
                                                    ui.selectable_value(&mut mode, addon_config::FlightMode::Velocity, "Velocity (anywhere)");
                                                });
                                            if mode != before {
                                                self.saturn.addons.saturn_client.flight_mode = mode;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                });
                                ui_module_card(ui, "Speed", &mut self.saturn.addons.saturn_client.speed, dirty);
                                card_show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Speed Multiplier").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut mult = self.saturn.addons.saturn_client.speed_multiplier;
                                            if ui.add(egui::Slider::new(&mut mult, 1.0..=4.0).suffix("x").step_by(0.25)).changed() {
                                                self.saturn.addons.saturn_client.speed_multiplier = mult;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                    ui.horizontal(|ui| {
                                        let mut ground = self.saturn.addons.saturn_client.speed_ground_only;
                                        if ui.checkbox(&mut ground, egui::RichText::new("Only while standing on a block").size(12.0).color(MUTED)).changed() {
                                            self.saturn.addons.saturn_client.speed_ground_only = ground;
                                            *dirty = true;
                                        }
                                    });
                                });
                                ui_module_card(ui, "AutoSprint", &mut self.saturn.addons.saturn_client.auto_sprint, dirty);
                                ui_module_card(ui, "NoFall", &mut self.saturn.addons.saturn_client.no_fall, dirty);
                                card_show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("NoFall Mode").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut mode = self.saturn.addons.saturn_client.nofall_mode;
                                            let before = mode;
                                            egui::ComboBox::from_id_salt("nofall_mode")
                                                .selected_text(match mode {
                                                    addon_config::NoFallMode::Client => "Client only",
                                                    addon_config::NoFallMode::Packet => "Packet (remote)",
                                                })
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(&mut mode, addon_config::NoFallMode::Client, "Client only");
                                                    ui.selectable_value(&mut mode, addon_config::NoFallMode::Packet, "Packet (remote)");
                                                });
                                            if mode != before {
                                                self.saturn.addons.saturn_client.nofall_mode = mode;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                });
                                ui_module_card(ui, "Jesus (Liquid Walk)", &mut self.saturn.addons.saturn_client.jesus, dirty);
                                ui_module_card(ui, "Step", &mut self.saturn.addons.saturn_client.step, dirty);
                                card_show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Step Height").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut height = self.saturn.addons.saturn_client.step_height;
                                            if ui.add(egui::Slider::new(&mut height, 1.0..=3.0).suffix(" blocks").step_by(0.5)).changed() {
                                                self.saturn.addons.saturn_client.step_height = height;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                });
                                ui_module_card(ui, "SafeWalk", &mut self.saturn.addons.saturn_client.safe_walk, dirty);
                                ui_module_card(ui, "FastClimb", &mut self.saturn.addons.saturn_client.fast_climb, dirty);
                                ui_module_card(ui, "AirJump", &mut self.saturn.addons.saturn_client.air_jump, dirty);
                                ui_module_card(ui, "NoSlow", &mut self.saturn.addons.saturn_client.no_slow, dirty);
                                ui_module_card(ui, "Parkour", &mut self.saturn.addons.saturn_client.parkour, dirty);
                                ui_module_card(ui, "AutoWalk", &mut self.saturn.addons.saturn_client.auto_walk, dirty);
                                ui_module_card(ui, "Spider", &mut self.saturn.addons.saturn_client.spider, dirty);
                            }
                            SaturnClientCategory::Render => {
                                ui_module_card(ui, "Fullbright", &mut self.saturn.addons.saturn_client.fullbright, dirty);
                                ui_module_card(ui, "X-Ray", &mut self.saturn.addons.saturn_client.xray, dirty);
                                ui_module_card(ui, "Freecam", &mut self.saturn.addons.saturn_client.freecam, dirty);
                                card_show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Freecam Speed").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut speed = self.saturn.addons.saturn_client.freecam_speed;
                                            if ui.add(egui::Slider::new(&mut speed, 0.25..=8.0).suffix("x").step_by(0.25)).changed() {
                                                self.saturn.addons.saturn_client.freecam_speed = speed;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                });
                                ui_module_card(ui, "Entity ESP", &mut self.saturn.addons.saturn_client.entity_esp, dirty);
                                ui_module_card(ui, "Chest ESP", &mut self.saturn.addons.saturn_client.chest_esp, dirty);
                                ui_module_card(ui, "Storage ESP", &mut self.saturn.addons.saturn_client.storage_esp, dirty);
                                ui_module_card(ui, "Tracers", &mut self.saturn.addons.saturn_client.tracers, dirty);
                                ui_module_card(ui, "Item ESP", &mut self.saturn.addons.saturn_client.item_esp, dirty);
                                ui_module_card(ui, "NoWeather", &mut self.saturn.addons.saturn_client.no_weather, dirty);
                                ui_module_card(ui, "Breadcrumbs", &mut self.saturn.addons.saturn_client.breadcrumbs, dirty);
                            }
                            SaturnClientCategory::Player => {
                                ui_module_card(ui, "FastBreak", &mut self.saturn.addons.saturn_client.fast_break, dirty);
                                card_show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Fast Break Speed").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut mult = self.saturn.addons.saturn_client.fast_break_multiplier;
                                            if ui.add(egui::Slider::new(&mut mult, 1.0..=10.0).suffix("x").step_by(0.5)).changed() {
                                                self.saturn.addons.saturn_client.fast_break_multiplier = mult;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                });
                                ui_module_card(ui, "FastPlace", &mut self.saturn.addons.saturn_client.fast_place, dirty);
                                ui_module_card(ui, "AutoEat", &mut self.saturn.addons.saturn_client.auto_eat, dirty);
                                card_show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Eat At Food Level").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut threshold = self.saturn.addons.saturn_client.auto_eat_threshold;
                                            if ui.add(egui::Slider::new(&mut threshold, 0.0..=19.0).step_by(1.0)).changed() {
                                                self.saturn.addons.saturn_client.auto_eat_threshold = threshold;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                });
                                ui_module_card(ui, "AutoFish", &mut self.saturn.addons.saturn_client.auto_fish, dirty);
                                ui_module_card(ui, "AntiHunger", &mut self.saturn.addons.saturn_client.anti_hunger, dirty);
                                ui_module_card(ui, "AutoTool", &mut self.saturn.addons.saturn_client.auto_tool, dirty);
                                ui_module_card(ui, "AutoRespawn", &mut self.saturn.addons.saturn_client.auto_respawn, dirty);
                                ui_module_card(ui, "AutoDrop", &mut self.saturn.addons.saturn_client.auto_drop, dirty);
                                card_show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Auto Drop Interval").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut interval = self.saturn.addons.saturn_client.auto_drop_interval;
                                            if ui.add(egui::Slider::new(&mut interval, 0.25..=10.0).suffix(" s").step_by(0.25)).changed() {
                                                self.saturn.addons.saturn_client.auto_drop_interval = interval;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                    ui.label(egui::RichText::new("Items: edit saturn-addons.json; empty = junk defaults").size(11.0).color(MUTED));
                                });
                            }
                            SaturnClientCategory::World => {
                                ui_module_card(ui, "Scaffold", &mut self.saturn.addons.saturn_client.scaffold, dirty);
                                card_show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Scaffold Mode").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut mode = self.saturn.addons.saturn_client.scaffold_mode;
                                            let before = mode;
                                            egui::ComboBox::from_id_salt("scaffold_mode")
                                                .selected_text(match mode {
                                                    addon_config::ScaffoldMode::Under => "Under the feet",
                                                    addon_config::ScaffoldMode::Bridge => "Bridge in front",
                                                })
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(&mut mode, addon_config::ScaffoldMode::Under, "Under the feet");
                                                    ui.selectable_value(&mut mode, addon_config::ScaffoldMode::Bridge, "Bridge in front");
                                                });
                                            if mode != before {
                                                self.saturn.addons.saturn_client.scaffold_mode = mode;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Place Delay").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut delay = self.saturn.addons.saturn_client.scaffold_delay;
                                            if ui.add(egui::Slider::new(&mut delay, 0.0..=10.0).suffix(" ticks").step_by(1.0)).changed() {
                                                self.saturn.addons.saturn_client.scaffold_delay = delay;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                    ui.horizontal(|ui| {
                                        let mut select = self.saturn.addons.saturn_client.scaffold_auto_select;
                                        if ui.checkbox(&mut select, egui::RichText::new("Auto-select a block from the hotbar").size(12.0).color(MUTED)).changed() {
                                            self.saturn.addons.saturn_client.scaffold_auto_select = select;
                                            *dirty = true;
                                        }
                                    });
                                });
                                ui_module_card(ui, "Timer", &mut self.saturn.addons.saturn_client.timer, dirty);
                                card_show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Timer Speed").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut timer = self.saturn.addons.saturn_client.timer_speed;
                                            if ui.add(egui::Slider::new(&mut timer, 0.2..=5.0).suffix("x").step_by(0.1)).changed() {
                                                self.saturn.addons.saturn_client.timer_speed = timer;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                });
                                ui_module_card(ui, "Nuker", &mut self.saturn.addons.saturn_client.nuker, dirty);
                                card_show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Nuker Radius").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut rad = self.saturn.addons.saturn_client.nuker_radius;
                                            if ui.add(egui::Slider::new(&mut rad, 1.0..=6.0).suffix(" blocks").step_by(0.5)).changed() {
                                                self.saturn.addons.saturn_client.nuker_radius = rad;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Layers").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut layers = self.saturn.addons.saturn_client.nuker_layers;
                                            if ui.add(egui::Slider::new(&mut layers, 0.0..=4.0).step_by(1.0)).changed() {
                                                self.saturn.addons.saturn_client.nuker_layers = layers;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("Filter").size(13.0).color(SILVER));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut filter = self.saturn.addons.saturn_client.nuker_filter;
                                            let before = filter;
                                            egui::ComboBox::from_id_salt("nuker_filter")
                                                .selected_text(match filter {
                                                    addon_config::NukerFilter::All => "All blocks",
                                                    addon_config::NukerFilter::Ores => "Ores only",
                                                })
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(&mut filter, addon_config::NukerFilter::All, "All blocks");
                                                    ui.selectable_value(&mut filter, addon_config::NukerFilter::Ores, "Ores only");
                                                });
                                            if filter != before {
                                                self.saturn.addons.saturn_client.nuker_filter = filter;
                                                *dirty = true;
                                            }
                                        });
                                    });
                                });
                                ui_module_card(ui, "SpeedMine", &mut self.saturn.addons.saturn_client.speed_mine, dirty);
                            }
                        }
                    });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    if action_btn(ui, "Apply & Save", true, true).clicked() {
                        save_requested = true;
                    }
                    if action_btn(ui, "Reset Defaults", false, true).clicked() {
                        reset_requested = true;
                    }
                    if self.saturn.dirty {
                        status_badge(ui, false, "UNSAVED CHANGES");
                    } else {
                        status_badge(ui, true, "SAVED");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if action_btn(ui, "Close", false, true).clicked() {
                            close_requested = true;
                        }
                    });
                });
            });

        self.saturn.client_modal_open = open && !close_requested;
        if reset_requested {
            self.saturn.addons.saturn_client = addon_config::SaturnClientModules::default();
            self.saturn.dirty = true;
        }
        if save_requested {
            self.saturn.addons.sync_client();
            self.save_addons();
        }
    }

    fn ui_saturn_resources(&mut self, ui: &mut egui::Ui, native: bool) {
        let enabled = self.saturn_controls_enabled(native);
        ui.horizontal(|ui| {
            eyebrow(ui, "RESOURCE PACKS");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_btn(ui, "Import", false, enabled).clicked() {
                    self.import_saturn_pack(PackKind::Resource);
                }
            });
        });
        ui.add_space(6.0);
        card_show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Saturn Resource Pack").size(13.5).strong().color(SILVER));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut on = self.saturn.addons.ui_theme;
                    let changed = ui.add_enabled_ui(enabled, |ui| toggle_switch(ui, &mut on)).inner.changed();
                    if changed {
                        self.saturn.addons.ui_theme = on;
                        self.saturn.dirty = true;
                        self.save_addons();
                    }
                });
            });
        });
        ui.add_space(12.0);
        if self.saturn.resources.is_empty() {
            empty(ui, "No resource packs", "", Icon::Folder);
        }
        for (index, pack) in self.saturn.resources.clone().into_iter().enumerate() {
            scroll_reveal(
                ui,
                ("resource-pack", pack.id.clone()),
                index,
                56.0,
                |ui| {
            card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&pack.title).size(13.0).color(SILVER));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut on = self.saturn.selected_resources.iter().any(|id| id == &pack.id);
                        if toggle_switch(ui, &mut on).changed() {
                            let id = pack.id.clone();
                            self.apply_saturn_mutation("Updating resource pack", move |dir| {
                                saturn_addons::set_resource_pack(dir, &id, on)?;
                                Ok(format!("{id} {}.", if on { "enabled" } else { "disabled" }))
                            });
                        }
                    });
                });
            });
                },
            );
            ui.add_space(5.0);
        }
    }

    fn ui_saturn_shaders(&mut self, ui: &mut egui::Ui, native: bool) {
        let enabled = self.saturn_controls_enabled(native);
        ui.horizontal(|ui| {
            eyebrow(ui, "SHADER PACKS");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_btn(ui, "Import", false, enabled).clicked() {
                    self.import_saturn_pack(PackKind::Shader);
                }
            });
        });
        ui.add_space(6.0);
        if self.saturn.shaders.is_empty() {
            empty(ui, "No shader packs", "", Icon::Folder);
        }
        for (index, pack) in self.saturn.shaders.clone().into_iter().enumerate() {
            scroll_reveal(
                ui,
                ("shader-pack", pack.id.clone()),
                index,
                56.0,
                |ui| {
            card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&pack.title).size(13.0).color(SILVER));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut on = self.saturn.selected_shader == pack.id;
                        let changed = ui.add_enabled_ui(enabled, |ui| toggle_switch(ui, &mut on)).inner.changed();
                        if changed {
                            let id = pack.id.clone();
                            let selected = on;
                            self.apply_saturn_mutation("Selecting shader pack", move |dir| {
                                saturn_addons::set_shader_pack(dir, selected.then_some(id.as_str()))?;
                                Ok(format!("Shader pack: {}", if selected { id } else { "none".into() }))
                            });
                        }
                    });
                });
            });
                },
            );
            ui.add_space(5.0);
        }
    }

    fn import_saturn_pack(&mut self, kind: PackKind) {
        if !self.saturn_controls_enabled(self.cfg.engine == Engine::Native) {
            return;
        }
        let Some(source) = pick_pack_file(kind) else {
            return;
        };
        let Some(name) = source.file_name().and_then(|name| name.to_str()) else {
            return;
        };
        if !name.to_ascii_lowercase().ends_with(".zip") {
            self.fail("Choose a .zip pack.");
            return;
        }
        let folder = match kind {
            PackKind::Resource => saturn_addons::RESOURCE_DIR,
            PackKind::Shader => saturn_addons::SHADER_DIR,
        };
        let dir = self.profile_dir().join(folder);
        let target = dir.join(name);
        if target.exists() {
            self.fail(format!("{name} is already installed."));
            return;
        }
        let display = name.to_owned();
        let job = Job::spawn(self.wake.clone(), "Importing pack", move |_| {
            std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
            std::fs::copy(&source, &target).map_err(|error| error.to_string())?;
            Ok(MutationResult::ModsChanged(format!("{display} imported.")))
        });
        self.mutation = Some(Mutation {
            job,
            targets: vec![self.profile_dir().join(folder)],
        });
    }

    fn ui_saturn_addons(&mut self, ui: &mut egui::Ui, native: bool) {
        let enabled = self.saturn_controls_enabled(native);
        let category = self.saturn.addons_category;
        ui.horizontal(|ui| {
            for (value, label) in [
                (AddonCategory::Visual, "Visual"),
                (AddonCategory::Hud, "HUD"),
                (AddonCategory::Chat, "Chat"),
            ] {
                if segmented_chip(ui, label, category == value, None).clicked() {
                    self.saturn.addons_category = value;
                }
                ui.add_space(4.0);
            }
        });
        ui.add_space(8.0);
        if category == AddonCategory::Visual {
        section(ui, "VISION & MOVEMENT", |ui| {
            self.addon_check(ui, enabled, "Zoom", "Narrow the field of view.", |c| c.zoom, |c, v| c.zoom = v);
            self.addon_text(ui, enabled, "Zoom key", "Key to hold for zoom.", "key.keyboard.c", |c| c.zoom_key.clone(), |c, v| c.zoom_key = v);
            self.addon_slider(ui, enabled, "Zoom factor", "Zoom strength.", 2.0..=10.0, |c| c.zoom_factor, |c, v| c.zoom_factor = v);
            self.addon_check(ui, enabled, "Smooth zoom", "Ease the zoom transition.", |c| c.zoom_smooth, |c, v| c.zoom_smooth = v);
            self.addon_check(ui, enabled, "Scroll zoom", "Adjust zoom with the mouse wheel.", |c| c.zoom_scroll, |c, v| c.zoom_scroll = v);
            self.addon_enum(ui, enabled, "Sprint mode", "How sprinting activates.", &[
                (addon_config::SprintMode::Hold, "Hold"),
                (addon_config::SprintMode::Always, "Always on"),
                (addon_config::SprintMode::Toggle, "Toggle"),
            ], |c| c.sprint, |c, v| c.sprint = v);
            self.addon_slider(ui, enabled, "Motion blur", "Blur while moving. 0 is off.", 0.0..=1.0, |c| c.motion_blur, |c, v| c.motion_blur = v);
            self.addon_check(ui, enabled, "Item physics", "Dropped items lie flat and spin.", |c| c.item_physics, |c, v| c.item_physics = v);
            self.addon_check(ui, enabled, "Shulker preview", "Peek inside shulker boxes.", |c| c.shulker_preview, |c, v| c.shulker_preview = v);
            self.addon_check(ui, enabled, "Short fire overlay", "Lower the fire overlay.", |c| c.short_fire, |c, v| c.short_fire = v);
            self.addon_check(ui, enabled, "Short shield overlay", "Lower the blocking shield.", |c| c.short_shield, |c, v| c.short_shield = v);
            self.addon_check(ui, enabled, "Food info", "Saturation and hunger details.", |c| c.food_info, |c, v| c.food_info = v);
            self.addon_check(ui, enabled, "Inventory sorting", "Sort the inventory.", |c| c.sort, |c, v| c.sort = v);
            self.addon_check(ui, enabled, "Mouse tweaks", "Inventory mouse gestures.", |c| c.mouse_tweaks, |c, v| c.mouse_tweaks = v);
        });
        }
        if category == AddonCategory::Hud {
        section(ui, "HUD & INPUT", |ui| {
            ui.horizontal(|ui| {
                subtitle(ui, "Drag the HUD where you want it.");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary(ui, "Edit layout", enabled).clicked() && enabled {
                        self.saturn.hud_editor_open = true;
                    }
                });
            });
            self.addon_check(ui, enabled, "FPS", "Frames-per-second readout.", |c| c.hud.fps, |c, v| c.hud.fps = v);
            self.addon_check(ui, enabled, "CPS", "Clicks-per-second readout.", |c| c.hud.cps, |c, v| c.hud.cps = v);
            self.addon_check(ui, enabled, "Coordinates", "XYZ readout.", |c| c.hud.coordinates, |c, v| c.hud.coordinates = v);
            self.addon_check(ui, enabled, "Ping", "Server latency readout.", |c| c.hud.ping, |c, v| c.hud.ping = v);
            self.addon_check(ui, enabled, "Armor status", "Armor durability panel.", |c| c.hud.armor, |c, v| c.hud.armor = v);
            self.addon_check(ui, enabled, "Potion status", "Status-effect timers.", |c| c.hud.effects, |c, v| c.hud.effects = v);
            self.addon_check(ui, enabled, "Totem counter", "Held totem count.", |c| c.hud.totems, |c, v| c.hud.totems = v);
            self.addon_check(ui, enabled, "Keystrokes", "Pressed-key and mouse-button display.", |c| c.hud.keystrokes, |c, v| c.hud.keystrokes = v);
            self.addon_enum(ui, enabled, "Input display", "Keyboard, mouse, or both.", &[
                (addon_config::InputDisplay::Both, "Keyboard + mouse"),
                (addon_config::InputDisplay::Keyboard, "Only keyboard"),
                (addon_config::InputDisplay::Mouse, "Only mouse"),
            ], |c| c.hud.input_display, |c, v| c.hud.input_display = v);
            self.addon_check(ui, enabled, "Minimap", "Round or square minimap.", |c| c.minimap.enabled, |c, v| c.minimap.enabled = v);
        });
        }
        if category == AddonCategory::Visual {
        section(ui, "CROSSHAIR", |ui| {
            self.addon_enum(ui, enabled, "Crosshair preset", "Vanilla draws Minecraft's exact crosshair.", &[
                (addon_config::CrosshairStyle::Vanilla, "Vanilla"),
                (addon_config::CrosshairStyle::Cross, "Cross"),
                (addon_config::CrosshairStyle::Dot, "Dot"),
                (addon_config::CrosshairStyle::Ring, "Ring"),
                (addon_config::CrosshairStyle::Image, "Custom image"),
            ], |c| c.crosshair.style, |c, v| c.crosshair.style = v);
            self.addon_slider(ui, enabled, "Crosshair size", "5 = vanilla. Lower shrinks the Vanilla preset too.", 1.0..=16.0, |c| c.crosshair.size, |c, v| c.crosshair.size = v);
            self.addon_slider(ui, enabled, "Crosshair gap", "Center gap; custom presets only.", 0.0..=12.0, |c| c.crosshair.gap, |c, v| c.crosshair.gap = v);
            self.addon_slider(ui, enabled, "Crosshair thickness", "Stroke width; custom presets only.", 0.5..=4.0, |c| c.crosshair.thickness, |c, v| c.crosshair.thickness = v);
            self.addon_color(ui, enabled, "Crosshair color", "Custom presets only.", |c| c.crosshair.color, |c, v| c.crosshair.color = v);
            self.addon_check(ui, enabled, "Crosshair outline", "Dark outline; custom presets only.", |c| c.crosshair.outline, |c, v| c.crosshair.outline = v);
            self.addon_text(ui, enabled, "Custom crosshair image", "Local PNG path for the Image preset.", "C:/path/to/crosshair.png", |c| c.crosshair.image.clone(), |c, v| c.crosshair.image = v);
            setting(ui, "Vanilla defaults", "Reset every crosshair setting to vanilla's look.", |ui| {
                if ui.add_enabled(enabled, egui::Button::new("Reset")).clicked() {
                    self.saturn.addons.crosshair = addon_config::Crosshair::default();
                    self.saturn.dirty = true;
                }
            });
        });
        }
        if category == AddonCategory::Chat {
        section(ui, "CHAT & SOUND", |ui| {
            self.addon_check(ui, enabled, "Enhanced chat", "Compact lines, copyable messages and history.", |c| c.chat.enhanced, |c, v| c.chat.enhanced = v);
            self.addon_check(ui, enabled, "Chat timestamps", "Prefix chat lines with the local time.", |c| c.chat.timestamps, |c, v| c.chat.timestamps = v);
            self.addon_check(ui, enabled, "Auto GG", "Send a short message after a matched completion phrase.", |c| c.chat.auto_gg, |c, v| c.chat.auto_gg = v);
            self.addon_text(ui, enabled, "GG message", "Message sent on Auto GG.", "gg", |c| c.chat.gg_message.clone(), |c, v| c.chat.gg_message = v);
            let mut phrases = self.saturn.addons.chat.completion_phrases.join(", ");
            let mut phrases_changed = false;
            setting(ui, "Completion phrases", "Comma-separated server phrases that trigger Auto GG.", |ui| {
                phrases_changed = ui
                    .add_enabled(enabled, egui::TextEdit::singleline(&mut phrases).hint_text("game ended, winner").desired_width(220.0))
                    .changed();
            });
            if phrases_changed {
                self.saturn.addons.chat.completion_phrases = phrases
                    .split(',')
                    .map(str::trim)
                    .filter(|phrase| !phrase.is_empty())
                    .take(12)
                    .map(String::from)
                    .collect();
                self.saturn.dirty = true;
            }
            self.addon_check(ui, enabled, "Custom kill sound", "Client-side sound on a player kill.", |c| c.kill_sound.enabled, |c, v| c.kill_sound.enabled = v);
            self.addon_choice_str(ui, enabled, "Built-in kill sound", "Short built-in sounds.", &[
                ("entity.firework_rocket.blast", "Firework"),
                ("entity.ender_dragon.growl", "Dragon"),
                ("item.totem.use", "Totem pop"),
                ("entity.player.levelup", "Level up"),
            ], |c| c.kill_sound.event.clone(), |c, v| c.kill_sound.event = v);
            self.addon_text(ui, enabled, "Local kill sound", "Optional short Ogg/Vorbis path from this PC.", "C:/path/to/sound.ogg", |c| c.kill_sound.file.clone(), |c, v| c.kill_sound.file = v);
            self.addon_slider(ui, enabled, "Kill sound volume", "Client-side gain.", 0.0..=1.0, |c| c.kill_sound.volume, |c, v| c.kill_sound.volume = v);
            self.addon_check(ui, enabled, "Kill effects", "Short client-side flourish alongside the sound.", |c| c.kill_sound.effects, |c, v| c.kill_sound.effects = v);
        });
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            let can_save = enabled && self.saturn.dirty;
            if primary(ui, "Apply changes", can_save).clicked() {
                self.save_addons();
            }
            if ui.add_enabled(native && self.mutation.is_none(), egui::Button::new("Reset defaults")).clicked() {
                self.saturn.addons = addon_config::AddonConfig::default();
                self.saturn.dirty = true;
            }
            if self.saturn.dirty {
                ui.label(egui::RichText::new("Unsaved changes").size(11.0).color(WARN));
            }
        });
    }


    fn addon_check(
        &mut self,
        ui: &mut egui::Ui,
        enabled: bool,
        name: &str,
        _help: &str,
        get: impl FnOnce(&addon_config::AddonConfig) -> bool,
        set: impl FnOnce(&mut addon_config::AddonConfig, bool),
    ) {
        let mut value = get(&self.saturn.addons);
        let mut changed = false;
        setting(ui, name, "", |ui| {
            changed = ui
                .add_enabled_ui(enabled, |ui| toggle_switch(ui, &mut value))
                .inner
                .changed();
        });
        if changed {
            set(&mut self.saturn.addons, value);
            self.saturn.dirty = true;
        }
    }

    fn addon_slider(
        &mut self,
        ui: &mut egui::Ui,
        enabled: bool,
        name: &str,
        _help: &str,
        range: std::ops::RangeInclusive<f32>,
        get: impl FnOnce(&addon_config::AddonConfig) -> f32,
        set: impl FnOnce(&mut addon_config::AddonConfig, f32),
    ) {
        let mut value = get(&self.saturn.addons);
        let mut changed = false;
        setting(ui, name, "", |ui| {
            changed = ui
                .add_enabled(enabled, egui::Slider::new(&mut value, range).step_by(0.05))
                .changed();
        });
        if changed {
            set(&mut self.saturn.addons, value);
            self.saturn.dirty = true;
        }
    }

    fn addon_text(
        &mut self,
        ui: &mut egui::Ui,
        enabled: bool,
        name: &str,
        _help: &str,
        hint: &str,
        get: impl FnOnce(&addon_config::AddonConfig) -> String,
        set: impl FnOnce(&mut addon_config::AddonConfig, String),
    ) {
        let mut value = get(&self.saturn.addons);
        let mut changed = false;
        setting(ui, name, "", |ui| {
            changed = ui
                .add_enabled(
                    enabled,
                    egui::TextEdit::singleline(&mut value)
                        .hint_text(hint)
                        .desired_width(220.0),
                )
                .changed();
        });
        if changed {
            set(&mut self.saturn.addons, value);
            self.saturn.dirty = true;
        }
    }

    fn addon_enum<T>(
        &mut self,
        ui: &mut egui::Ui,
        enabled: bool,
        name: &str,
        _help: &str,
        options: &[(T, &'static str)],
        get: impl FnOnce(&addon_config::AddonConfig) -> T,
        set: impl FnOnce(&mut addon_config::AddonConfig, T),
    ) where
        T: Copy + PartialEq,
    {
        let mut value = get(&self.saturn.addons);
        let selected = options
            .iter()
            .find(|(candidate, _)| *candidate == value)
            .map(|(_, label)| *label)
            .unwrap_or("Custom");
        let mut changed = false;
        setting(ui, name, "", |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                egui::ComboBox::from_id_salt(name)
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for (candidate, label) in options {
                            changed |= ui.selectable_value(&mut value, *candidate, *label).changed();
                        }
                    });
            });
        });
        if changed {
            set(&mut self.saturn.addons, value);
            self.saturn.dirty = true;
        }
    }

    fn addon_choice_str(
        &mut self,
        ui: &mut egui::Ui,
        enabled: bool,
        name: &str,
        _help: &str,
        options: &[(&'static str, &'static str)],
        get: impl FnOnce(&addon_config::AddonConfig) -> String,
        set: impl FnOnce(&mut addon_config::AddonConfig, String),
    ) {
        let mut value = get(&self.saturn.addons);
        let selected = options
            .iter()
            .find(|(id, _)| value.as_str() == *id)
            .map(|(_, label)| *label)
            .unwrap_or("Custom");
        let mut changed = false;
        setting(ui, name, "", |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                egui::ComboBox::from_id_salt(name)
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for (id, label) in options {
                            changed |= ui
                                .selectable_value(&mut value, (*id).to_string(), *label)
                                .changed();
                        }
                    });
            });
        });
        if changed {
            set(&mut self.saturn.addons, value);
            self.saturn.dirty = true;
        }
    }

    fn addon_color(
        &mut self,
        ui: &mut egui::Ui,
        enabled: bool,
        name: &str,
        _help: &str,
        get: impl FnOnce(&addon_config::AddonConfig) -> [u8; 4],
        set: impl FnOnce(&mut addon_config::AddonConfig, [u8; 4]),
    ) {
        let mut value = get(&self.saturn.addons);
        let mut changed = false;
        setting(ui, name, "", |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                changed = ui.color_edit_button_srgba_unmultiplied(&mut value).changed();
            });
        });
        if changed {
            set(&mut self.saturn.addons, value);
            self.saturn.dirty = true;
        }
    }

    pub(super) fn ui_log(&mut self, ctx: &egui::Context) {
        if !self.log_open {
            return;
        }
        let mut open = self.log_open;
        egui::Window::new("Game console")
            .title_bar(false)
            .frame(card().inner_margin(18))
            .default_size([820.0, 420.0])
            .min_width(480.0)
            .show(ctx, |ui| {
                let mut close = false;
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Game console").size(18.0).strong().color(SILVER));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, "Close").clicked() {
                            close = true;
                        }
                        if button(ui, "Clear").clicked() {
                            self.game_log.clear();
                        }
                        if button(ui, "Copy").clicked() {
                            ctx.copy_text(self.game_log.iter().cloned().collect::<Vec<_>>().join("\n"));
                        }
                        ui.label(egui::RichText::new("Follow").size(11.0).color(MUTED));
                        toggle_switch(ui, &mut self.log_follow);
                    });
                });
                ui.add_space(10.0);
                if self.game_log.is_empty() {
                    subtitle(ui, "Run the game to see its output here.");
                }
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .stick_to_bottom(self.log_follow)
                    .show_rows(ui, 16.0, self.game_log.len(), |ui, range| {
                        for index in range {
                            let line = &self.game_log[index];
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(line)
                                        .size(11.0)
                                        .monospace()
                                        .color(if is_error(line) { BAD } else { MUTED }),
                                )
                                .truncate(),
                            );
                        }
                    });
                if close {
                    open = false;
                }
            });
        self.log_open = open;
    }
}

fn is_error(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    line.contains("error") || line.contains("failed") || line.contains("exception")
}

fn ui_module_card(
    ui: &mut egui::Ui,
    name: &str,
    enabled: &mut bool,
    dirty: &mut bool,
) {
    card_show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(name).size(13.5).strong().color(SILVER));
                    status_badge(ui, *enabled, if *enabled { "ON" } else { "OFF" });
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if toggle_switch(ui, enabled).changed() {
                    *dirty = true;
                }
            });
        });
    });
    ui.add_space(4.0);
}

#[cfg(windows)]
fn pick_pack_file(_kind: PackKind) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Pack (.zip)", &["zip"])
        .pick_file()
}

#[cfg(not(windows))]
fn pick_pack_file(_kind: PackKind) -> Option<PathBuf> {
    None
}

