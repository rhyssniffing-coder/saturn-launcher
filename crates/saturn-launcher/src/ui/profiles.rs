use super::*;

impl Launcher {
    /// The dock's profile control: the active version and profile, opening a
    /// panel above the dock with every profile and its controls.
    pub(super) fn ui_dock_profile_button(&mut self, ui: &mut egui::Ui) {
        let width = (ui.available_width() - 230.0).clamp(240.0, 360.0);
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 48.0), egui::Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let ctx = ui.ctx().clone();
        let hover = motion::spring(&ctx, response.id.with("ph"), response.hovered(), 0.14);
        let open = motion::spring(&ctx, response.id.with("po"), self.profiles_expanded, 0.18);
        let plate = lerp_color(lerp_color(Color32::TRANSPARENT, RAISED, hover), SELECTED, open);
        ui.painter().add(eframe::egui::epaint::RectShape::filled(
            rect,
            10.0,
            plate,
        ));
        if hover > 0.01 || open > 0.01 {
            ui.painter().add(eframe::egui::epaint::RectShape::stroke(
                rect,
                10.0,
                Stroke::new(1.0, lerp_color(BORDER, FAINT, hover.max(open))),
                egui::StrokeKind::Inside,
            ));
        }
        let mark = Rect::from_center_size(
            Pos2::new(rect.left() + 22.0, rect.center().y),
            Vec2::splat(34.0),
        );
        motion::icon_tile(ui.painter(), mark, 8.0);
        self.paint_family(ui, mark.shrink(8.0), self.selected_family());
        let version = if self.cfg.version.is_empty() {
            "No version selected".to_owned()
        } else {
            self.cfg.version.clone()
        };
        let text = ui.painter().with_clip_rect(rect.shrink(2.0));
        text.text(
            Pos2::new(rect.left() + 44.0, rect.top() + 8.0),
            egui::Align2::LEFT_TOP,
            version,
            egui::FontId::proportional(13.0),
            SILVER,
        );
        text.text(
            Pos2::new(rect.left() + 44.0, rect.top() + 27.0),
            egui::Align2::LEFT_TOP,
            format!(
                "{}  ·  {}",
                self.profile_name(),
                self.selected_family().label()
            ),
            egui::FontId::proportional(11.0),
            MUTED,
        );
        let angle = (1.0 - open) * std::f32::consts::PI;
        let (sin, cos) = angle.sin_cos();
        let center = Pos2::new(rect.right() - 16.0, rect.center().y);
        let point = |x: f32, y: f32| {
            egui::pos2(
                center.x + x * cos - y * sin,
                center.y + x * sin + y * cos,
            )
        };
        let ink = lerp_color(FAINT, SILVER, hover.max(open));
        let stroke = Stroke::new(1.4, ink);
        ui.painter().line_segment([point(-4.0, -1.5), point(0.0, 2.0)], stroke);
        ui.painter().line_segment([point(0.0, 2.0), point(4.0, -1.5)], stroke);
        if response.clicked() {
            self.profiles_expanded = !self.profiles_expanded;
        }
        let target = if self.profiles_expanded { 1.0 } else { 0.0 };
        if self.cfg.reduced_motion {
            self.profiles_anim = target;
        } else {
            let dt = ctx.input(|input| input.stable_dt).min(0.05);
            let speed = if target > self.profiles_anim { 18.0 } else { 24.0 };
            self.profiles_anim +=
                (target - self.profiles_anim) * (1.0 - (-speed * dt).exp());
            if (target - self.profiles_anim).abs() < 0.005 {
                self.profiles_anim = target;
            }
            if self.profiles_anim > 0.001 {
                ctx.request_repaint();
            }
        }
        if self.profiles_anim > 0.005 {
            self.ui_dock_profile_popup(&ctx, rect, self.profiles_anim);
        }
    }

    fn ui_dock_profile_popup(&mut self, ctx: &egui::Context, anchor: Rect, anim: f32) {
        let screen = ctx.content_rect();
        let width = 560.0_f32.min(screen.width() - 28.0);
        let x = anchor.left().clamp(
            screen.left() + 14.0,
            (screen.right() - width - 14.0).max(screen.left() + 14.0),
        );
        let mut close = false;
        let area = egui::Area::new(egui::Id::unique("dock-profiles"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(Pos2::new(x, anchor.top() - 10.0 + (1.0 - anim) * 9.0))
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.multiply_opacity(anim);
                card()
                    .inner_margin(egui::Margin::symmetric(16, 14))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Profiles")
                                    .size(19.0)
                                    .strong()
                                    .color(SILVER),
                            );
                            ui.label(
                                egui::RichText::new(format!("{}", self.profiles.len()))
                                    .size(10.0)
                                    .color(FAINT),
                            );
                        });
                        ui.add_space(8.0);
                        let gap = 8.0;
                        ui.spacing_mut().item_spacing.x = gap;
                        let card_w = (ui.available_width() - gap) / 2.0;
                        for chunk in Family::ALL.chunks(2) {
                            ui.horizontal(|ui| {
                                for family in chunk {
                                    let family = *family;
                                    let profiles = self
                                        .profiles
                                        .iter()
                                        .filter(|profile| {
                                            self.family_of_version(&profile.version) == family
                                        })
                                        .count()
                                        + usize::from(
                                            self.cfg.instance.as_ref().is_some_and(|path| {
                                                self.selected_family() == family
                                                    && !self.profiles.iter().any(|profile| {
                                                        same_path(&profile.path, path)
                                                    })
                                            }),
                                        );
                                    let versions = self
                                        .versions
                                        .iter()
                                        .filter(|row| {
                                            Family::of(row.version.loader) == family
                                        })
                                        .count()
                                        + usize::from(
                                            family == Family::Saturn
                                                && self.native_api.is_some(),
                                        );
                                    let (rect, response) = ui.allocate_exact_size(
                                        Vec2::new(card_w, 58.0),
                                        egui::Sense::click(),
                                    );
                                    let response = response
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    let hover = motion::spring(
                                        &ctx,
                                        response.id.with("fh"),
                                        response.hovered(),
                                        0.14,
                                    );
                                    ui.painter().add(
                                        eframe::egui::epaint::RectShape::filled(
                                            rect,
                                            9.0,
                                            lerp_color(SURFACE, RAISED, hover),
                                        ),
                                    );
                                    ui.painter().add(
                                        eframe::egui::epaint::RectShape::stroke(
                                            rect,
                                            9.0,
                                            Stroke::new(
                                                1.0,
                                                lerp_color(BORDER, FAINT, hover),
                                            ),
                                            egui::StrokeKind::Inside,
                                        ),
                                    );
                                    self.paint_family(
                                        ui,
                                        Rect::from_center_size(
                                            Pos2::new(rect.left() + 23.0, rect.center().y),
                                            Vec2::splat(26.0),
                                        ),
                                        family,
                                    );
                                    ui.painter().text(
                                        Pos2::new(rect.left() + 46.0, rect.top() + 9.0),
                                        egui::Align2::LEFT_TOP,
                                        family.label(),
                                        egui::FontId::proportional(13.5),
                                        lerp_color(MUTED, SILVER, hover),
                                    );
                                    ui.painter().text(
                                        Pos2::new(rect.left() + 46.0, rect.top() + 31.0),
                                        egui::Align2::LEFT_TOP,
                                        format!("{profiles} profiles  ·  {versions} versions"),
                                        egui::FontId::proportional(10.0),
                                        FAINT,
                                    );
                                    let cx = rect.right() - 16.0;
                                    let cy = rect.center().y;
                                    let ink = lerp_color(FAINT, SILVER, hover);
                                    ui.painter().line_segment(
                                        [
                                            Pos2::new(cx - 1.5, cy - 4.0),
                                            Pos2::new(cx + 2.0, cy),
                                        ],
                                        Stroke::new(1.3, ink),
                                    );
                                    ui.painter().line_segment(
                                        [
                                            Pos2::new(cx + 2.0, cy),
                                            Pos2::new(cx - 1.5, cy + 4.0),
                                        ],
                                        Stroke::new(1.3, ink),
                                    );
                                    if response.clicked() {
                                        self.profile_family = family;
                                        self.profile_query.clear();
                                        self.profile_version_filter = None;
                                        self.profile_managed_only = false;
                                        self.profiles_expanded = false;
                                        self.goto(Page::Profiles);
                                        close = true;
                                    }
                                }
                            });
                            ui.add_space(8.0);
                        }
                    });
            });
        let rect = area.response.rect;
        let pointer = ctx.input(|i| i.pointer.interact_pos());
        if ctx.input(|i| i.pointer.any_pressed())
            && pointer.is_some_and(|p| !rect.contains(p) && !anchor.contains(p))
        {
            close = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if close {
            self.profiles_expanded = false;
        }
    }

    /// The full profiles tab for one game family. Reached only from the play
    /// dock: a search bar, a version filter and the family's profiles.
    pub(super) fn ui_profiles_page(&mut self, ui: &mut egui::Ui) {
        let family = self.profile_family;
        let busy = self.mutation.is_some() || self.settings_dirty;
        let mut versions: Vec<(String, String)> = Vec::new();
        for row in &self.versions {
            if Family::of(row.version.loader) != family {
                continue;
            }
            if !versions.iter().any(|(id, _)| id == &row.version.id) {
                versions.push((row.version.id.clone(), row.version.game_version.clone()));
            }
        }
        if family == Family::Saturn
            && let Some(api) = &self.native_api
            && !versions.iter().any(|(id, _)| id == &api.minecraft_version)
        {
            versions.push((api.minecraft_version.clone(), api.minecraft_version.clone()));
        }
        for profile in &self.profiles {
            if self.family_of_version(&profile.version) != family
                || versions.iter().any(|(id, _)| id == &profile.version)
            {
                continue;
            }
            let label = self
                .versions
                .iter()
                .find(|row| row.version.id == profile.version)
                .map(|row| row.version.game_version.clone())
                .unwrap_or_else(|| profile.version.clone());
            versions.push((profile.version.clone(), label));
        }
        if let Some(filter) = &self.profile_version_filter
            && !versions.iter().any(|(id, _)| id == filter)
        {
            self.profile_version_filter = None;
        }
        let default_version = versions
            .iter()
            .find(|(id, _)| id == &self.cfg.version)
            .cloned()
            .or_else(|| versions.first().cloned());
        let default_engine = if family == Family::Saturn {
            Engine::Native
        } else {
            Engine::Java
        };

        reveal(ui, false, |ui| {
            let frame = egui::Frame::NONE
                .fill(SURFACE)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(11.0)
                .inner_margin(egui::Margin::symmetric(10, 7));
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    search_box(
                        ui,
                        &mut self.profile_query,
                        "Search profiles",
                        (ui.available_width() - 380.0).max(160.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_create = default_version.is_some() && !busy;
                        if primary(ui, "New profile", can_create).clicked() && can_create {
                            let (version, _) = default_version.clone().expect("checked above");
                            self.profile_draft = Some(ProfileDraft {
                                action: ProfileAction::Create,
                                source: None,
                                name: String::new(),
                                version,
                                engine: default_engine,
                                confirmed: false,
                            });
                            self.profiles_open = true;
                        }
                        let entries = [
                            ("All", !self.profile_managed_only),
                            ("Managed", self.profile_managed_only),
                        ];
                        if let Some(index) = segmented_group(ui, &entries) {
                            self.profile_managed_only = index == 1;
                        }
                        let filter_label = self
                            .profile_version_filter
                            .as_ref()
                            .and_then(|id| {
                                versions
                                    .iter()
                                    .find(|(version, _)| version == id)
                                    .map(|(_, label)| label.clone())
                            })
                            .unwrap_or_else(|| "All versions".to_owned());
                        let response = filter_pill(ui, &filter_label);
                        egui::Popup::menu(&response).width(190.0).show(|ui| {
                            if ui
                                .selectable_label(
                                    self.profile_version_filter.is_none(),
                                    "All versions",
                                )
                                .clicked()
                            {
                                self.profile_version_filter = None;
                                ui.close();
                            }
                            for (id, label) in &versions {
                                if ui
                                    .selectable_label(
                                        self.profile_version_filter.as_deref()
                                            == Some(id.as_str()),
                                        label,
                                    )
                                    .clicked()
                                {
                                    self.profile_version_filter = Some(id.clone());
                                    ui.close();
                                }
                            }
                        });
                    });
                });
            });
        });
        ui.add_space(11.0);
        if versions.is_empty() {
            card_show(ui, |ui| {
                ui.horizontal(|ui| {
                    subtitle(ui, format!("No {} versions installed.", family.label()));
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if button(ui, "Browse versions").clicked() {
                                self.family = family;
                                self.goto(Page::Versions);
                            }
                        },
                    );
                });
            });
            ui.add_space(8.0);
        }
        let query = self.profile_query.trim().to_ascii_lowercase();
        let mut rows: Vec<_> = self
            .profiles
            .iter()
            .filter(|profile| self.family_of_version(&profile.version) == family)
            .filter(|profile| {
                self.profile_version_filter
                    .as_ref()
                    .is_none_or(|version| &profile.version == version)
            })
            .filter(|profile| {
                query.is_empty() || profile.name.to_ascii_lowercase().contains(&query)
            })
            .filter(|profile| {
                !self.profile_managed_only
                    || same_path(
                        &profile.path,
                        &self.store.instance(&profile.version, &profile.name),
                    )
            })
            .cloned()
            .collect();
        rows.sort_by(|a, b| a.version.cmp(&b.version).then(a.name.cmp(&b.name)));
        if rows.is_empty() {
            empty(
                ui,
                if query.is_empty() {
                    "No profiles"
                } else {
                    "No matching profiles"
                },
                "",
                Icon::Moon,
            );
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("family-profiles")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (index, profile) in rows.into_iter().enumerate() {
                    let row_busy = busy || self.target_busy(&profile.path);
                    let managed = same_path(
                        &profile.path,
                        &self.store.instance(&profile.version, &profile.name),
                    );
                    let selected = self
                        .cfg
                        .instance
                        .as_ref()
                        .is_some_and(|path| same_path(path, &profile.path));
                    let family = self.family_of_version(&profile.version);
                    scroll_reveal(
                        ui,
                        ("profile", profile.path.clone()),
                        index,
                        88.0,
                        |ui| {
                    card().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (mark, _) = ui.allocate_exact_size(
                                Vec2::splat(32.0),
                                egui::Sense::hover(),
                            );
                            self.paint_family(ui, mark.shrink(2.0), family);
                            ui.add_space(3.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new(&profile.name)
                                        .size(14.0)
                                        .strong()
                                        .color(SILVER),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{}  ·  {} mods  ·  {} worlds{}",
                                        profile.version,
                                        profile.mods(),
                                        profile.worlds(),
                                        if managed { "" } else { "  ·  external" }
                                    ))
                                    .size(10.5)
                                    .color(MUTED),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if selected {
                                        status_badge(ui, true, "ACTIVE");
                                    } else if action_btn(ui, "Select", false, !row_busy)
                                        .clicked()
                                    {
                                        self.select_profile(Some(profile.path.clone()));
                                    }
                                    if managed {
                                        if row_busy {
                                            ui.add_enabled(false, egui::Button::new("Edit"));
                                        } else {
                                            let edit = button(ui, "Edit");
                                            egui::Popup::menu(&edit).width(176.0).show(|ui| {
                                                let mut action = None;
                                                if ui.button("Rename").clicked() {
                                                    action = Some(ProfileAction::Rename);
                                                }
                                                if ui.button("Copy").clicked() {
                                                    action = Some(ProfileAction::Copy);
                                                }
                                                if ui.button("Change version").clicked() {
                                                    action = Some(ProfileAction::Version);
                                                }
                                                ui.separator();
                                                if ui.button("Remove").clicked() {
                                                    action = Some(ProfileAction::Archive);
                                                }
                                                if let Some(action) = action {
                                                    self.profile_draft = Some(ProfileDraft {
                                                        action,
                                                        source: Some(profile.clone()),
                                                        name: if action
                                                            == ProfileAction::Copy
                                                        {
                                                            format!("{} copy", profile.name)
                                                        } else {
                                                            profile.name.clone()
                                                        },
                                                        version: profile.version.clone(),
                                                        engine: Config::for_instance(
                                                            &profile.path,
                                                        )
                                                        .engine,
                                                        confirmed: false,
                                                    });
                                                    self.profiles_open = true;
                                                    ui.close();
                                                }
                                            });
                                        }
                                    }
                                },
                            );
                        });
                    });
                        },
                    );
                    ui.add_space(6.0);
                }
            });
    }

    fn family_of_version(&self, version: &str) -> Family {
        if let Some(api) = &self.native_api
            && api.minecraft_version == version
        {
            return Family::Saturn;
        }
        self.versions
            .iter()
            .find(|row| row.version.id == version)
            .map(|row| Family::of(row.version.loader))
            .unwrap_or(Family::Vanilla)
    }

    pub(super) fn select_profile(&mut self, path: Option<PathBuf>) {
        if self.mutation.is_some() {
            self.fail("Wait for the current file operation before changing profiles.");
            return;
        }
        if self.settings_dirty {
            self.fail("Save or discard your settings before changing profiles.");
            return;
        }
        let result = match &path {
            Some(path) => Config::set_current_instance(path),
            None => Config::clear_current_instance(),
        };
        if let Err(error) = result {
            self.fail(error);
            return;
        }
        self.cfg = match path {
            Some(path) => Config::for_instance(&path),
            None => {
                let mut cfg = Config::load();
                cfg.instance = None;
                cfg
            }
        };
        self.apply_fields();
        self.refresh_inventory();
        self.probe_native(false);
        self.refresh_native_mods();
        self.refresh_saturn_page();
        self.refresh_java_mods();
        self.load_art();
    }

    pub(super) fn select_version(&mut self, id: &str, engine: Engine) {
        if self.settings_dirty {
            self.fail("Save or discard your settings before changing versions.");
            return;
        }
        if self.mutation.is_some() || self.target_busy(&self.profile_dir()) {
            self.fail("This profile is in use. Wait for it to finish before changing its version.");
            return;
        }
        if let Some(path) = &self.cfg.instance {
            if self.cfg.version != id {
                if let Some(profile) = self
                    .profiles
                    .iter()
                    .find(|profile| same_path(&profile.path, path))
                    .cloned()
                {
                    self.profile_draft = Some(ProfileDraft {
                        action: ProfileAction::Version,
                        source: Some(profile),
                        name: String::new(),
                        version: id.into(),
                        engine,
                        confirmed: false,
                    });
                    self.profiles_open = true;
                    self.note("Confirm the profile's version change, or select Default profile to keep its worlds separate.");
                } else {
                    self.fail("This is an external profile. Select Default profile or create a managed profile for another version.");
                }
                return;
            }
        }
        self.cfg.version = id.into();
        self.cfg.engine = engine;
        if self.persist_selection() {
            self.refresh_native_mods();
            self.refresh_saturn_page();
            self.goto(Page::Play);
        }
    }

    fn persist_selection(&mut self) -> bool {
        let result = match &self.cfg.instance {
            Some(path) => self.cfg.save_profile_for(path),
            None => self.cfg.save(),
        };
        match result {
            Ok(_) => true,
            Err(error) => {
                self.fail(error);
                false
            }
        }
    }

    pub(super) fn ui_profiles(&mut self, ctx: &egui::Context) {
        if !self.profiles_open {
            return;
        }
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("profile-manager"))
            .frame(card().inner_margin(24)).show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 100.0).min(610.0).max(400.0));
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Profiles").size(23.0).strong().color(SILVER));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, "Close").clicked() { close = true; }
                    });
                });
                ui.add_space(6.0);
                if self.profile_draft.is_some() {
                    self.ui_profile_draft(ui);
                    return;
                }
                ui.horizontal(|ui| {
                    if primary(ui, "New profile", self.mutation.is_none() && !self.settings_dirty).clicked() {
                        self.profile_draft = Some(ProfileDraft { action: ProfileAction::Create, source: None, name: String::new(), version: self.cfg.version.clone(), engine: self.cfg.engine, confirmed: false });
                    }
                    if button(ui, "Refresh").clicked() { self.refresh_inventory(); }
                });
                ui.add_space(13.0);
                let rows = self.profiles.clone();
                egui::ScrollArea::vertical().id_salt("profile-manager-list").max_height(350.0).show(ui, |ui| {
                    card_show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(egui::RichText::new("Default profile").size(13.0).strong().color(SILVER));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add_enabled(self.cfg.instance.is_some() && self.mutation.is_none() && !self.settings_dirty, egui::Button::new("Select")).clicked() {
                                    self.select_profile(None);
                                }
                            });
                        });
                    });
                    ui.add_space(6.0);
                    for profile in &rows {
                        let busy = self.target_busy(&profile.path) || self.mutation.is_some() || self.settings_dirty;
                        let managed = same_path(&profile.path, &self.store.instance(&profile.version, &profile.name));
                        let selected = self.cfg.instance.as_ref().is_some_and(|path| same_path(path, &profile.path));
                        card_show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(egui::RichText::new(&profile.name).size(14.0).strong().color(SILVER));
                                    subtitle(ui, format!("{}  ·  {} mods  ·  {} worlds", profile.version, profile.mods(), profile.worlds()));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.add_enabled(!selected && self.mutation.is_none() && !self.settings_dirty, egui::Button::new("Select")).clicked() {
                                        self.select_profile(Some(profile.path.clone()));
                                    }
                                    if selected { ui.label(egui::RichText::new("Selected").size(10.0).color(ACCENT)); }
                                });
                            });
                            ui.horizontal(|ui| {
                                for (label, action) in [("Rename", ProfileAction::Rename), ("Copy", ProfileAction::Copy), ("Change version", ProfileAction::Version), ("Remove", ProfileAction::Archive)] {
                                    if ui.add_enabled(!busy && managed, egui::Button::new(label)).clicked() {
                                        self.profile_draft = Some(ProfileDraft {
                                            action, source: Some(profile.clone()),
                                            name: if action == ProfileAction::Copy { format!("{} copy", profile.name) } else { profile.name.clone() },
                                            version: profile.version.clone(), engine: Config::for_instance(&profile.path).engine, confirmed: false,
                                        });
                                    }
                                }
                            });
                            if busy { subtitle(ui, "Profile controls are locked while its files are in use."); }
                            if !managed { subtitle(ui, "External profile: select it here; manage its folder outside the launcher."); }
                            ui.add(egui::Label::new(egui::RichText::new(profile.path.display().to_string()).size(10.0).color(FAINT)).truncate());
                        });
                        ui.add_space(6.0);
                    }
                });
                if self.settings_dirty { subtitle(ui, "Save or discard the open settings draft before editing profiles."); }
            });
        if (close || modal.should_close()) && self.mutation.is_none() {
            self.profiles_open = false;
            self.profile_draft = None;
        }
    }

    fn ui_profile_draft(&mut self, ui: &mut egui::Ui) {
        let mut draft = self.profile_draft.take().unwrap();
        let title = match draft.action {
            ProfileAction::Create => "Create profile",
            ProfileAction::Rename => "Rename profile",
            ProfileAction::Copy => "Copy profile",
            ProfileAction::Version => "Change profile version",
            ProfileAction::Archive => "Remove profile",
        };
        ui.label(egui::RichText::new(title).size(16.0).strong().color(SILVER));
        if let Some(source) = &draft.source {
            subtitle(ui, format!("{}  ·  {}", source.name, source.version));
        }
        ui.add_space(10.0);
        if matches!(
            draft.action,
            ProfileAction::Create | ProfileAction::Rename | ProfileAction::Copy
        ) {
            path_field(ui, "Profile name", &mut draft.name, "My profile");
        }
        if matches!(draft.action, ProfileAction::Create | ProfileAction::Version) {
            ui.label(egui::RichText::new("Installed version").size(12.0));
            egui::ComboBox::from_id_salt("profile-version")
                .width(ui.available_width())
                .selected_text(if draft.version.is_empty() {
                    "Select a version".into()
                } else {
                    draft.version.clone()
                })
                .show_ui(ui, |ui| {
                    if let Some(api) = &self.native_api {
                        if ui
                            .selectable_label(
                                draft.version == api.minecraft_version
                                    && draft.engine == Engine::Native,
                                format!("{} · Saturn native", api.minecraft_version),
                            )
                            .clicked()
                        {
                            draft.version = api.minecraft_version.clone();
                            draft.engine = Engine::Native;
                        }
                    }
                    for row in &self.versions {
                        if ui
                            .selectable_label(
                                draft.version == row.version.id && draft.engine != Engine::Native,
                                format!("{} · {}", row.version.id, row.version.loader.label()),
                            )
                            .clicked()
                        {
                            draft.version = row.version.id.clone();
                            draft.engine = Engine::Java;
                        }
                    }
                });
            if self.versions.is_empty() && self.native_api.is_none() {
                subtitle(ui, "Install a version from Versions first.");
            }
            ui.add_space(10.0);
        }
        match draft.action {
            ProfileAction::Archive => {
                ui.label(egui::RichText::new("The profile is moved into the launcher's archive, not permanently deleted. Its saves, mods and settings stay together.").size(12.0).color(MUTED));
                ui.add_space(8.0);
                ui.checkbox(&mut draft.confirmed, "I want to archive this profile");
            }
            ProfileAction::Version => {
                ui.label(egui::RichText::new("Worlds and mods move with this profile. Older game versions can damage newer worlds; make a profile copy before changing versions.").size(12.0).color(WARN));
                ui.add_space(8.0);
                ui.checkbox(
                    &mut draft.confirmed,
                    "I have a backup and want to change this version",
                );
            }
            ProfileAction::Copy => subtitle(
                ui,
                "Copies saves, mods and settings. Shared game libraries are not duplicated.",
            ),
            _ => {}
        }
        let valid_name = !matches!(
            draft.action,
            ProfileAction::Create | ProfileAction::Rename | ProfileAction::Copy
        ) || instances::validate(&draft.name).is_ok();
        let valid_version = !matches!(draft.action, ProfileAction::Create | ProfileAction::Version)
            || !draft.version.is_empty();
        let confirmed = !matches!(
            draft.action,
            ProfileAction::Archive | ProfileAction::Version
        ) || draft.confirmed;
        let unchanged = draft
            .source
            .as_ref()
            .is_some_and(|source| match draft.action {
                ProfileAction::Version => source.version == draft.version,
                ProfileAction::Rename => source.name == draft.name.trim(),
                _ => false,
            });
        let mut submit = false;
        let mut cancel = false;
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            submit = primary(
                ui,
                if self.mutation.is_some() {
                    "Working..."
                } else {
                    title
                },
                valid_name && valid_version && confirmed && !unchanged && self.mutation.is_none(),
            )
            .clicked();
            cancel = ui
                .add_enabled(self.mutation.is_none(), egui::Button::new("Back"))
                .clicked();
        });
        if submit {
            self.start_profile_mutation(&draft);
        }
        if !cancel {
            self.profile_draft = Some(draft);
        }
    }

    fn start_profile_mutation(&mut self, draft: &ProfileDraft) {
        if self.mutation.is_some() {
            return;
        }
        let store = self.store.clone();
        let source = draft.source.clone();
        if let Some(source) = &source {
            if self.target_busy(&source.path) {
                self.fail("This profile is in use. Close the game before changing its files.");
                return;
            }
            if !same_path(&source.path, &store.instance(&source.version, &source.name)) {
                self.fail(
                    "This profile is outside the managed library. Its files were not changed.",
                );
                return;
            }
        }
        let action = draft.action;
        let name = draft.name.trim().to_string();
        let version = draft.version.clone();
        let engine = draft.engine;
        let selected = self.cfg.instance.clone();
        let mut targets: Vec<PathBuf> = source.iter().map(|source| source.path.clone()).collect();
        if action == ProfileAction::Create {
            targets.push(store.instance(&version, &name));
        }
        if action == ProfileAction::Copy || action == ProfileAction::Rename {
            if let Some(source) = &source {
                targets.push(store.instance(&source.version, &name));
            }
        }
        if action == ProfileAction::Version {
            if let Some(source) = &source {
                targets.push(store.instance(&version, &source.name));
            }
        }
        if targets.iter().any(|target| self.target_busy(target)) {
            self.fail("A target profile is already in use.");
            return;
        }
        let title = match action {
            ProfileAction::Create => "Creating profile",
            ProfileAction::Rename => "Renaming profile",
            ProfileAction::Copy => "Copying profile",
            ProfileAction::Version => "Moving profile",
            ProfileAction::Archive => "Archiving profile",
        };
        let job = Job::spawn(self.wake.clone(), title, move |reporter| {
            reporter.update(
                title,
                "Your other profiles and shared library are unchanged.",
                None,
            );
            if action == ProfileAction::Create {
                let path = instances::create(&store, &version, &name)?;
                let mut cfg = Config::for_instance(&path);
                cfg.engine = engine;
                cfg.version = version.clone();
                cfg.save_profile_for(&path)?;
                return Ok(MutationResult::Profile {
                    path,
                    select: true,
                    message: format!("Created profile {name}."),
                });
            }
            let source = source.ok_or("Choose a profile first.")?;
            let was_selected = selected
                .as_ref()
                .is_some_and(|selected| same_path(selected, &source.path));
            let path = match action {
                ProfileAction::Rename => {
                    instances::rename(&store, &source.version, &source.name, &name)?
                }
                ProfileAction::Copy => {
                    instances::copy(&store, &source.version, &source.name, &name)?
                }
                ProfileAction::Version => {
                    instances::set_version(&store, &source.version, &source.name, &version)?
                }
                ProfileAction::Archive => {
                    let path = instances::archive(&store, &source.version, &source.name)?;
                    return Ok(MutationResult::Archived {
                        previous: source.path,
                        path,
                    });
                }
                ProfileAction::Create => unreachable!(),
            };
            if action == ProfileAction::Version {
                let mut cfg = Config::for_instance(&path);
                cfg.engine = engine;
                cfg.version = version.clone();
                cfg.save_profile_for(&path)?;
            }
            Ok(MutationResult::Profile {
                path,
                select: was_selected && action != ProfileAction::Copy,
                message: match action {
                    ProfileAction::Rename => format!("Renamed profile to {name}."),
                    ProfileAction::Copy => format!("Created copy {name}."),
                    ProfileAction::Version => format!(
                        "{} now uses {version}. Check its mods before launching.",
                        source.name
                    ),
                    _ => String::new(),
                },
            })
        });
        self.mutation = Some(Mutation {
            job,
            targets,
        });
    }
}

