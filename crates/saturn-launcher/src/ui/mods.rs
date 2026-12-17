use super::*;

impl Launcher {
    pub(super) fn mod_filters(&self) -> Option<SearchQuery> {
        let (loader, game_version) = match self.selected_family() {
            Family::Fabric => ("fabric".to_owned(), self.game_version()),
            Family::Quilt => ("quilt".to_owned(), self.game_version()),
            Family::Forge => ("forge".to_owned(), self.game_version()),
            Family::NeoForge => ("neoforge".to_owned(), self.game_version()),
            // Nothing modded is selected: browse against the newest installed
            // loader so the page is never a dead end. Installation asks which
            // installed version to use.
            _ => self
                .versions
                .iter()
                .find(|row| matches!(row.source, Source::Store) && loader_for(row) != "vanilla")
                .map(|row| (loader_for(row), row.version.game_version.clone()))
                .unwrap_or_else(|| ("fabric".to_owned(), "1.21.1".to_owned())),
        };
        Some(SearchQuery {
            provider: self.mod_provider,
            query: self.mod_query.clone(),
            game_version,
            loader: loader.into(),
            category: self.mod_category.clone(),
            offset: self.mod_offset,
        })
    }

    pub(super) fn search_mods(&mut self) {
        if self.mod_search.is_some() {
            return;
        }
        let Some(query) = self.mod_filters() else {
            self.fail("Select a mod-loader profile first.");
            return;
        };
        self.mod_search = Some(Job::spawn(self.wake.clone(), "Searching mods", move |_| {
            let result = mod_browser::search(&query)?;
            Ok((query, result))
        }));
    }

    pub(super) fn refresh_java_mods(&mut self) {
        self.java_mods.clear();
        if self.cfg.version.is_empty() {
            return;
        }
        let profile = self.profile_dir();
        self.mod_local_job = Some(Job::spawn(
            self.wake.clone(),
            "Reading profile mods",
            move |_| {
                let mods = mod_browser::local_mods(&profile);
                Ok((profile, mods))
            },
        ));
    }

    pub(super) fn drain_mods(&mut self) {
        if let Some(result) = self.mod_search.as_ref().and_then(Job::poll) {
            self.mod_search = None;
            match result {
                Ok((query, result)) => {
                    self.mod_result_query = Some(query);
                    self.mod_results = result;
                    if self.mods_preview_versions && self.page == Page::Mods {
                        self.mods_preview_versions = false;
                        if let (Some(project), Some(query)) = (
                            self.mod_results.projects.first().cloned(),
                            self.mod_result_query.clone(),
                        ) {
                            self.open_versions(project, query);
                        }
                    }
                }
                Err(error) => self.fail(error),
            }
        }
        if let Some(result) = self.mod_local_job.as_ref().and_then(Job::poll) {
            self.mod_local_job = None;
            match result {
                Ok((profile, mods)) if same_path(&profile, &self.profile_dir()) => {
                    self.java_mods = mods
                }
                Ok(_) => self.refresh_java_mods(),
                Err(error) => self.fail(error),
            }
        }
        if let Some(result) = self.mod_icon_job.as_ref().and_then(Job::poll) {
            self.mod_icon_job = None;
            let loading: Vec<String> = self.mod_icon_loading.drain().collect();
            match result {
                Ok(icons) => {
                    for (url, image) in icons {
                        match image {
                            Some(image) => {
                                let texture = self.ctx.load_texture(
                                    format!("mod-icon:{url}"),
                                    image,
                                    egui::TextureOptions::LINEAR,
                                );
                                self.mod_icons.insert(url, texture);
                            }
                            None => {
                                self.mod_icon_failed.insert(url);
                            }
                        }
                    }
                }
                Err(_) => {
                    self.mod_icon_failed.extend(loading);
                }
            }
        }
    }

    /// Fetch remote project icons in one worker, a page at a time.
    fn ensure_mod_icons(&mut self, urls: Vec<String>) {
        if self.mod_icon_job.is_some() {
            return;
        }
        let mut wanted: Vec<String> = urls
            .into_iter()
            .filter(|url| {
                url.starts_with("https://")
                    && url.len() <= 1024
                    && !self.mod_icons.contains_key(url)
                    && !self.mod_icon_loading.contains(url)
                    && !self.mod_icon_failed.contains(url)
            })
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .take(24)
            .collect();
        if wanted.is_empty() {
            return;
        }
        wanted.sort();
        self.mod_icon_loading.extend(wanted.iter().cloned());
        self.mod_icon_job = Some(Job::spawn(
            self.wake.clone(),
            "Loading mod icons",
            move |_| Ok(fetch_mod_icons(wanted)),
        ));
    }

    fn installed_for(&self, project: &Project) -> Option<InstalledMod> {
        self.java_mods
            .iter()
            .find(|entry| entry.project.as_deref() == Some(project.id.as_str()))
            .or_else(|| {
                self.java_mods.iter().find(|entry| {
                    entry.name.eq_ignore_ascii_case(&project.title)
                        || (!project.id.is_empty() && entry.filename.contains(&project.id))
                })
            })
            .cloned()
    }

    fn open_versions(&mut self, project: Project, query: SearchQuery) {
        let id = project.id.clone();
        let job_query = query.clone();
        self.mod_version_picker = Some(VersionPicker {
            project,
            query,
            versions: Vec::new(),
            selected: None,
            error: None,
            job: Some(Job::spawn(
                self.wake.clone(),
                "Loading mod versions",
                move |_| mod_browser::list_versions(&job_query, &id),
            )),
        });
    }

    fn versions_for_installed(&mut self, entry: &InstalledMod) {
        let Some(id) = entry.project.clone() else {
            self.fail("This mod was added outside the launcher, so it has no provider versions.");
            return;
        };
        let Some(provider) = entry.provider else {
            self.fail("This mod was added outside the launcher, so it has no provider versions.");
            return;
        };
        let Some(mut query) = self.mod_filters() else {
            self.fail("Select a mod-loader profile first.");
            return;
        };
        query.provider = provider;
        let web_url = match provider {
            Provider::Modrinth => format!("https://modrinth.com/mod/{id}"),
            Provider::CurseForge => String::new(),
        };
        self.open_versions(
            Project {
                id,
                title: entry.name.clone(),
                description: String::new(),
                author: String::new(),
                downloads: 0,
                icon_url: entry.icon_url.clone().unwrap_or_default(),
                web_url,
            },
            query,
        );
    }

    pub(super) fn ui_java_mods(&mut self, ui: &mut egui::Ui) {
        let modded_profile = matches!(
            self.selected_family(),
            Family::Fabric | Family::Quilt | Family::Forge | Family::NeoForge
        );
        if !modded_profile {
            self.mods_installed_only = false;
        }
        if self.mod_filters().is_none() {
            empty(
                ui,
                "Choose a modded profile",
                "Select Fabric, Forge, NeoForge or Quilt in Versions, then create a profile.",
                Icon::Mods,
            );
            if button(ui, "Choose version").clicked() {
                self.family = Family::Fabric;
                self.goto(Page::Versions);
            }
            return;
        }
        reveal(ui, false, |ui| {
            let frame = egui::Frame::NONE
                .fill(SURFACE)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(11.0)
                .inner_margin(egui::Margin::symmetric(10, 7));
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    let can_search = self.mod_search.is_none();
                    let search = search_box(
                        ui,
                        &mut self.mod_query,
                        "Search mods",
                        (ui.available_width() - 400.0).max(160.0),
                    );
                    let enter = search.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if enter && can_search {
                        self.mod_offset = 0;
                        self.search_mods();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if round_icon_button(ui, Icon::Search, can_search).clicked() && can_search {
                            self.mod_offset = 0;
                            self.search_mods();
                        }
                        if filter_toggle_pill(
                            ui,
                            "Compatible",
                            self.mods_compatible_only,
                        )
                        .clicked()
                        {
                            self.mods_compatible_only = !self.mods_compatible_only;
                        }
                        if self.mod_provider == Provider::Modrinth {
                            let label = match self.mod_category.as_str() {
                                "" => "All categories",
                                "optimization" => "Performance",
                                "utility" => "Utility",
                                "worldgen" => "Worldgen",
                                "adventure" => "Adventure",
                                "technology" => "Technology",
                                other => other,
                            }
                            .to_owned();
                            let response = filter_pill(ui, &label);
                            egui::Popup::menu(&response).width(180.0).show(|ui| {
                                for (id, label) in [
                                    ("", "All categories"),
                                    ("optimization", "Performance"),
                                    ("utility", "Utility"),
                                    ("worldgen", "World generation"),
                                    ("adventure", "Adventure"),
                                    ("technology", "Technology"),
                                ] {
                                    if ui
                                        .selectable_label(self.mod_category == id, label)
                                        .clicked()
                                    {
                                        self.mod_category = id.into();
                                        self.mod_offset = 0;
                                        self.mod_results = SearchResults::default();
                                        ui.close();
                                    }
                                }
                            });
                        }
                        let response = filter_pill(ui, self.mod_provider.label());
                        egui::Popup::menu(&response).width(150.0).show(|ui| {
                            for provider in [Provider::Modrinth, Provider::CurseForge] {
                                if ui
                                    .selectable_label(self.mod_provider == provider, provider.label())
                                    .clicked()
                                    && self.mod_provider != provider
                                {
                                    self.mod_provider = provider;
                                    self.mod_category.clear();
                                    self.mod_offset = 0;
                                    self.mod_results = SearchResults::default();
                                    ui.close();
                                }
                            }
                        });
                    });
                });
            });
        });
        ui.add_space(9.0);
        ui.horizontal(|ui| {
            if let Some(query) = self.mod_filters() {
                ui.label(
                    egui::RichText::new(format!(
                        "{} {}",
                        loader_label(&query.loader),
                        query.game_version
                    ))
                    .size(11.0)
                    .color(FAINT),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let installed_count = (!self.java_mods.is_empty()).then_some(self.java_mods.len());
                let installed_label = installed_count
                    .map(|count| format!("Installed ({count})"))
                    .unwrap_or_else(|| "Installed".to_owned());
                let entries = [
                    ("Browse Online", !self.mods_installed_only),
                    (installed_label.as_str(), self.mods_installed_only),
                ];
                if let Some(index) = segmented_group(ui, &entries) {
                    if index == 1 && modded_profile {
                        self.mods_installed_only = true;
                        self.refresh_java_mods();
                    } else if index == 0 {
                        self.mods_installed_only = false;
                    }
                }
            });
        });
        if self.mod_provider == Provider::CurseForge && !self.mods_installed_only {
            ui.add_space(5.0);
            subtitle(ui, "CurseForge needs an API key.");
        }
        ui.add_space(12.0);
        if self.mods_installed_only {
            self.ui_installed_mods(ui);
            return;
        }
        if self.mod_search.is_some() {
            subtitle(ui, "Searching...");
        }
        let compatible = self
            .mod_result_query
            .as_ref()
            .zip(self.mod_filters())
            .is_some_and(|(old, current)| {
                old.provider == current.provider
                    && old.game_version == current.game_version
                    && old.loader == current.loader
            });
        if self.mod_results.projects.is_empty() {
            empty(
                ui,
                if self.mod_search.is_some() {
                    "Searching mods"
                } else if self.mod_result_query.is_some() {
                    "No matching mods"
                } else {
                    "Find mods"
                },
                "",
                Icon::Search,
            );
            return;
        }
        if !compatible {
            if self.mods_compatible_only {
                card_show(ui, |ui| {
                    ui.horizontal(|ui| {
                        subtitle(ui, "This list is for another profile.");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if button(ui, "Search again").clicked() {
                                self.mod_offset = 0;
                                self.search_mods();
                            }
                        });
                    });
                });
                return;
            }
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("This list is for another profile.")
                    .size(11.0)
                    .color(WARN),
            );
        }
        let projects = self.mod_results.projects.clone();
        let icon_urls: Vec<String> = projects
            .iter()
            .map(|project| project.icon_url.clone())
            .chain(self.java_mods.iter().filter_map(|entry| entry.icon_url.clone()))
            .collect();
        self.ensure_mod_icons(icon_urls);
        ui.horizontal(|ui| {
            eyebrow(ui, &format!("{} RESULTS", self.mod_results.total));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let next_enabled = self.mod_search.is_none() && self.mod_offset as u64 + 20 < self.mod_results.total;
                if action_btn(ui, "Next", false, next_enabled).clicked() {
                    self.mod_offset += 20;
                    self.search_mods();
                }
                let prev_enabled = self.mod_search.is_none() && self.mod_offset > 0;
                if action_btn(ui, "Previous", false, prev_enabled).clicked() {
                    self.mod_offset = self.mod_offset.saturating_sub(20);
                    self.search_mods();
                }
            });
        });
        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .id_salt("mod-results")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (index, project) in projects.iter().enumerate() {
                    let installed = self.installed_for(project);
                    let query = self.mod_filters();
                    let author = if project.author.is_empty() {
                        self.mod_provider.label().to_owned()
                    } else {
                        project.author.clone()
                    };
                    let card = scroll_reveal(
                        ui,
                        (
                            "mod",
                            project.id.clone(),
                            self.mod_query.clone(),
                            self.mod_offset,
                        ),
                        index,
                        96.0,
                        |ui| {
                            card().show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (icon_rect, _) = ui.allocate_exact_size(
                                        Vec2::splat(52.0),
                                        egui::Sense::hover(),
                                    );
                                    mod_icon_tile(
                                        ui,
                                        &self.mod_icons,
                                        &project.icon_url,
                                        icon_rect,
                                        installed.is_some(),
                                    );
                                    ui.add_space(12.0);
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(&project.title)
                                                    .size(15.5)
                                                    .strong()
                                                    .color(SILVER),
                                            );
                                            if installed.is_some() {
                                                ui.label(
                                                    egui::RichText::new("Installed")
                                                        .size(10.5)
                                                        .color(GOOD),
                                                );
                                            }
                                        });
                                        ui.add_space(3.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new("by")
                                                    .size(10.5)
                                                    .color(FAINT),
                                            );
                                            ui.label(
                                                egui::RichText::new(&author)
                                                    .size(11.0)
                                                    .color(MUTED),
                                            );
                                            ui.label(
                                                egui::RichText::new("·")
                                                    .size(10.5)
                                                    .color(FAINT),
                                            );
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{} downloads",
                                                    compact_number(project.downloads)
                                                ))
                                                .size(11.0)
                                                .color(MUTED),
                                            );
                                        });
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::TOP),
                                        |ui| {
                                            let busy = self.mutation.is_some()
                                                || self.target_busy(&self.profile_dir());
                                            let can = !busy
                                                && (compatible || installed.is_some());
                                            let label = if installed.is_some() {
                                                "Versions"
                                            } else {
                                                "Install"
                                            };
                                            if primary(ui, label, can).clicked() && can {
                                                if let Some(query) = query {
                                                    self.open_versions(
                                                        project.clone(),
                                                        query,
                                                    );
                                                }
                                            }
                                        },
                                    );
                                });
                                ui.add_space(8.0);
                                let line = Rect::from_min_size(
                                    Pos2::new(ui.max_rect().left(), ui.cursor().top()),
                                    Vec2::new(ui.available_width(), 1.0),
                                );
                                ui.painter().rect_filled(
                                    line,
                                    0.0,
                                    BORDER.gamma_multiply(0.7),
                                );
                                ui.add_space(6.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&project.description)
                                            .size(11.5)
                                            .color(MUTED),
                                    )
                                    .truncate(),
                                );
                            })
                        },
                    );
                    let hovered = ui.rect_contains_pointer(card.response.rect);
                    let hover = motion::spring(
                        ui.ctx(),
                        card.response.id.with("mod-card-hover"),
                        hovered,
                        0.14,
                    );
                    if hover > 0.01 {
                        ui.painter().add(eframe::egui::epaint::RectShape::stroke(
                            card.response.rect,
                            12.0,
                            Stroke::new(1.0, ACCENT.gamma_multiply(0.45 * hover)),
                            egui::StrokeKind::Inside,
                        ));
                    }
                    ui.add_space(8.0);
                }
            });
    }

    fn route_mod_install(&mut self, project: Project, version: Option<String>, query: SearchQuery) {
        if self.mutation.is_some() {
            return;
        }
        let current_loader = match self.selected_family() {
            Family::Fabric => "fabric",
            Family::Quilt => "quilt",
            Family::Forge => "forge",
            Family::NeoForge => "neoforge",
            _ => "",
        };
        if current_loader == query.loader && self.game_version() == query.game_version {
            let profile = self.profile_dir();
            self.start_mod_install(project, version, query, profile);
            return;
        }
        let candidates: Vec<LocalVersion> = self
            .versions
            .iter()
            .filter(|row| {
                matches!(row.source, Source::Store)
                    && loader_for(row) == query.loader
                    && row.version.game_version == query.game_version
            })
            .cloned()
            .collect();
        self.mod_target_picker = Some(ModTargetPicker {
            project,
            version,
            query,
            candidates,
        });
    }

    fn start_mod_install(
        &mut self,
        project: Project,
        version: Option<String>,
        query: SearchQuery,
        profile: PathBuf,
    ) {
        if self.mutation.is_some() || self.target_busy(&profile) {
            return;
        }
        let target = profile.clone();
        let target_version = query.game_version.clone();
        let title = match &version {
            Some(_) => format!("Installing {} (selected version)", project.title),
            None => format!("Installing {}", project.title),
        };
        let job = Job::spawn(self.wake.clone(), title, move |reporter| {
            mod_browser::install_project_version(
                &query,
                &project,
                version.as_deref(),
                &profile,
                &mut |progress| {
                    let fraction =
                        (progress.total > 0).then(|| progress.done as f32 / progress.total as f32);
                    reporter.update(
                        &progress.label,
                        if progress.total == 0 {
                            String::new()
                        } else {
                            format!(
                                "{} / {}",
                                jobs::bytes(progress.done),
                                jobs::bytes(progress.total)
                            )
                        },
                        fraction,
                    );
                },
            )?;
            Ok(MutationResult::ModsChanged(format!(
                "{} installed for Minecraft {}.",
                project.title, target_version
            )))
        });
        self.mutation = Some(Mutation {
            job,
            targets: vec![target],
        });
    }

    fn ui_installed_mods(&mut self, ui: &mut egui::Ui) {
        if self.java_mods.is_empty() {
            empty(ui, "No Java mods installed", "", Icon::Mods);
            return;
        }
        let mods = self.java_mods.clone();
        let icon_urls: Vec<String> = mods.iter().filter_map(|entry| entry.icon_url.clone()).collect();
        self.ensure_mod_icons(icon_urls);
        let enabled = self.mutation.is_none() && !self.target_busy(&self.profile_dir());
        egui::ScrollArea::vertical()
            .id_salt("installed-mods")
            .show(ui, |ui| {
                for (index, entry) in mods.iter().enumerate() {
                    scroll_reveal(
                        ui,
                        ("installed-mod", entry.filename.clone()),
                        index,
                        72.0,
                        |ui| {
                    card().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), egui::Sense::hover());
                            mod_icon_tile(
                                ui,
                                &self.mod_icons,
                                entry.icon_url.as_deref().unwrap_or_default(),
                                icon_rect,
                                entry.enabled,
                            );
                            ui.add_space(9.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new(&entry.name)
                                        .size(14.0)
                                        .strong()
                                        .color(SILVER),
                                )
                                .on_hover_text(&entry.filename);
                                subtitle(
                                    ui,
                                    entry
                                        .version_name
                                        .clone()
                                        .unwrap_or_else(|| "Local file".to_owned()),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let mut on = entry.enabled;
                                let toggle_resp = ui.add_enabled_ui(enabled, |ui| {
                                    toggle_switch(ui, &mut on)
                                }).inner;
                                if toggle_resp.changed() {
                                    let profile = self.profile_dir();
                                    let target = profile.clone();
                                    let filename = entry.filename.clone();
                                    let name = entry.name.clone();
                                    let job = Job::spawn(self.wake.clone(), "Updating mod", move |_| {
                                        mod_browser::set_enabled(&profile, &filename, on)?;
                                        Ok(MutationResult::ModsChanged(format!(
                                            "{} {}.",
                                            name,
                                            if on { "enabled" } else { "disabled" }
                                        )))
                                    });
                                    self.mutation = Some(Mutation {
                                        job,
                                        targets: vec![target],
                                    });
                                }
                                if entry.project.is_some()
                                    && entry.provider.is_some()
                                    && action_btn(ui, "Versions", false, enabled).clicked()
                                {
                                    self.versions_for_installed(entry);
                                }
                            });
                        });
                    });
                        },
                    );
                    ui.add_space(6.0);
                }
            });
    }

    /// Installing from Browse while no modded profile is selected: the player
    /// picks the installed loader version the mod belongs to.
    pub(super) fn ui_mod_target_picker(&mut self, ctx: &egui::Context) {
        let Some(picker) = self.mod_target_picker.take() else {
            return;
        };
        let mut close = false;
        let mut chosen: Option<LocalVersion> = None;
        let mut explore = false;
        let modal = egui::Modal::new(egui::Id::unique("mod-install-target"))
            .frame(card().inner_margin(22))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 160.0).min(620.0).max(440.0));
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(format!("Install {}", picker.project.title))
                                .size(20.0)
                                .strong()
                                .color(SILVER),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, "Cancel").clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(12.0);
                if picker.candidates.is_empty() {
                    ui.label(
                        egui::RichText::new(format!(
                            "No {} {} version is installed yet.",
                            picker.query.loader, picker.query.game_version
                        ))
                        .size(12.0)
                        .color(MUTED),
                    );
                    ui.add_space(10.0);
                    if button(ui, "Explore versions").clicked() {
                        explore = true;
                    }
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("mod-install-targets")
                        .max_height(330.0)
                        .show(ui, |ui| {
                            for row in &picker.candidates {
                                card_show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (icon_rect, _) = ui.allocate_exact_size(
                                            Vec2::splat(28.0),
                                            egui::Sense::hover(),
                                        );
                                        self.paint_family(ui, icon_rect, Family::of(row.version.loader));
                                        ui.add_space(8.0);
                                        ui.vertical(|ui| {
                                            ui.label(
                                                egui::RichText::new(&row.version.id)
                                                    .size(13.0)
                                                    .strong()
                                                    .color(SILVER),
                                            );
                                            subtitle(
                                                ui,
                                                format!(
                                                    "{}  ·  {}",
                                                    row.version.game_version,
                                                    Family::of(row.version.loader).label()
                                                ),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if action_btn(ui, "Install here", true, true)
                                                    .clicked()
                                                {
                                                    chosen = Some(row.clone());
                                                }
                                            },
                                        );
                                    });
                                });
                                ui.add_space(5.0);
                            }
                        });
                }
            });
        if let Some(row) = chosen {
            let profile = self.store.instance(&row.version.id, "default");
            self.start_mod_install(
                picker.project.clone(),
                picker.version.clone(),
                picker.query.clone(),
                profile,
            );
        } else if explore {
            self.family = match picker.query.loader.as_str() {
                "quilt" => Family::Quilt,
                "forge" => Family::Forge,
                "neoforge" => Family::NeoForge,
                _ => Family::Fabric,
            };
            self.goto(Page::Versions);
        } else if !close && !modal.should_close() {
            self.mod_target_picker = Some(picker);
        }
    }

    /// The version picker: every build of one project that fits this profile.
    pub(super) fn ui_mod_versions(&mut self, ctx: &egui::Context) {
        let enter = ctx.animate_bool_with_time(
            egui::Id::unique("mod-versions-enter"),
            self.mod_version_picker.is_some(),
            0.16,
        );
        if let Some(picker) = &mut self.mod_version_picker {
            if let Some(done) = picker.job.as_ref().and_then(Job::poll) {
                picker.job = None;
                match done {
                    Ok(versions) => {
                        picker.selected = versions.first().map(|version| version.id.clone());
                        picker.versions = versions;
                    }
                    Err(error) => picker.error = Some(error),
                }
            }
        }
        let Some(picker) = self.mod_version_picker.take() else {
            return;
        };
        self.ensure_mod_icons(vec![picker.project.icon_url.clone()]);
        let can_install = self.mutation.is_none() && !self.target_busy(&self.profile_dir());
        let stale = self.mod_filters().is_none_or(|current| {
            current.game_version != picker.query.game_version
                || current.loader != picker.query.loader
        });
        let installed_version = self
            .java_mods
            .iter()
            .find(|entry| entry.project.as_deref() == Some(picker.project.id.as_str()))
            .and_then(|entry| entry.version.clone());
        let icon = self.mod_icons.get(&picker.project.icon_url).cloned();
        let mut close = false;
        let mut chosen: Option<String> = None;
        let modal = egui::Modal::new(egui::Id::unique("mod-versions"))
            .frame(card().inner_margin(22))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 160.0).min(620.0).max(500.0));
                ui.multiply_opacity(enter);
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), egui::Sense::hover());
                    if let Some(texture) = &icon {
                        ui.put(
                            icon_rect,
                            egui::Image::new(texture)
                                .fit_to_exact_size(icon_rect.size())
                                .corner_radius(9.0),
                        );
                        ui.painter().rect_stroke(
                            icon_rect,
                            9.0,
                            Stroke::new(1.0, BORDER),
                            egui::StrokeKind::Inside,
                        );
                    } else {
                        motion::icon_tile(ui.painter(), icon_rect, 9.0);
                        icon_ui(ui, icon_rect, ACCENT);
                    }
                    ui.add_space(9.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(&picker.project.title).size(21.0).strong().color(SILVER));
                        ui.label(
                            egui::RichText::new(format!(
                                "{}  ·  {} {}",
                                picker.query.provider.label(),
                                loader_label(&picker.query.loader),
                                picker.query.game_version
                            ))
                            .size(12.0)
                            .color(MUTED),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        if button(ui, "Close").clicked() {
                            close = true;
                        }
                        if !picker.project.web_url.is_empty()
                            && button(ui, "Project page").clicked()
                        {
                            if let Ok(url) = reqwest::Url::parse(&picker.project.web_url)
                                && url.scheme() == "https"
                            {
                                self.ctx.open_url(egui::OpenUrl::new_tab(url.to_string()));
                            }
                        }
                    });
                });
                ui.add_space(12.0);
                if stale {
                    ui.label(
                        egui::RichText::new("This list is for another profile.")
                            .size(11.0)
                            .color(WARN),
                    );
                    ui.add_space(6.0);
                }
                if picker.job.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        subtitle(ui, "Loading compatible versions...");
                    });
                    ui.add_space(10.0);
                } else if let Some(error) = &picker.error {
                    ui.label(egui::RichText::new(error).size(12.0).color(BAD));
                    ui.add_space(10.0);
                } else if picker.versions.is_empty() {
                    subtitle(
                        ui,
                        format!(
                            "No {} build supports Minecraft {} in this profile.",
                            picker.query.loader, picker.query.game_version
                        ),
                    );
                    ui.add_space(10.0);
                } else {
                    let mut versions = picker.versions.clone();
                    versions.sort_by(|a, b| b.published.cmp(&a.published));
                    egui::ScrollArea::vertical()
                        .id_salt("mod-version-list")
                        .max_height(400.0)
                        .show(ui, |ui| {
                            for (index, version) in versions.iter().enumerate() {
                                let recommended = index == 0 && !stale;
                                let installed =
                                    installed_version.as_deref() == Some(version.id.as_str());
                                let mut frame = egui::Frame::NONE
                                    .fill(if recommended {
                                        GOOD.gamma_multiply(0.17)
                                    } else if installed {
                                        RAISED
                                    } else {
                                        SURFACE
                                    })
                                    .corner_radius(9.0)
                                    .inner_margin(egui::Margin::symmetric(14, 12));
                                if recommended {
                                    frame = frame.stroke(Stroke::new(
                                        1.4,
                                        GOOD.gamma_multiply(0.9),
                                    ));
                                }
                                scroll_reveal(
                                    ui,
                                    ("mod-version", version.id.clone()),
                                    index,
                                    78.0,
                                    |ui| {
                                        frame.show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.vertical(|ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            egui::RichText::new(&version.name)
                                                                .size(15.0)
                                                                .strong()
                                                                .color(SILVER),
                                                        );
                                                        if installed {
                                                            ui.label(
                                                                egui::RichText::new("Installed")
                                                                    .size(11.0)
                                                                    .color(GOOD),
                                                            );
                                                        }
                                                    });
                                                    let mut meta = format!(
                                                        "{}  ·  {} downloads",
                                                        short_date(&version.published),
                                                        compact_number(version.downloads)
                                                    );
                                                    if version.size > 0 {
                                                        meta.push_str(&format!(
                                                            "  ·  {}",
                                                            jobs::bytes(version.size)
                                                        ));
                                                    }
                                                    ui.add_space(2.0);
                                                    ui.label(
                                                        egui::RichText::new(meta)
                                                            .size(11.5)
                                                            .color(MUTED),
                                                    );
                                                });
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        let enabled =
                                                            can_install && !stale;
                                                        let label = if installed {
                                                            "Reinstall"
                                                        } else {
                                                            "Install"
                                                        };
                                                        let clicked = if recommended {
                                                            primary(ui, label, enabled)
                                                                .clicked()
                                                        } else {
                                                            action_btn(
                                                                ui, label, false, enabled,
                                                            )
                                                            .clicked()
                                                        };
                                                        if clicked && enabled {
                                                            chosen =
                                                                Some(version.id.clone());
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
            });
        if let Some(version) = chosen {
            let project = picker.project.clone();
            let query = picker.query.clone();
            self.route_mod_install(project, Some(version), query);
        } else if !close && !modal.should_close() {
            self.mod_version_picker = Some(picker);
        }
    }
}

fn icon_ui(ui: &egui::Ui, rect: Rect, tone: Color32) {
    icon(ui.painter(), rect.shrink(rect.width() * 0.22), Icon::Mods, tone);
}

fn safe_icon_url(value: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(value) else {
        return false;
    };
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost") {
        return false;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => {
            !(ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified())
        }
        Ok(std::net::IpAddr::V6(ip)) => {
            !(ip.is_loopback() || ip.is_unspecified() || ip.is_unique_local())
        }
        Err(_) => true,
    }
}

fn fetch_mod_icons(urls: Vec<String>) -> Vec<(String, Option<egui::ColorImage>)> {
    use std::io::Read;
    let Ok(client) = reqwest::blocking::Client::builder()
        .user_agent("SaturnLauncher mod icons")
        .connect_timeout(std::time::Duration::from_secs(6))
        .timeout(std::time::Duration::from_secs(15))
        .https_only(true)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 3 || !safe_icon_url(attempt.url().as_str()) {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .build()
    else {
        return urls.into_iter().map(|url| (url, None)).collect();
    };
    urls.into_iter()
        .map(|url| {
            let image = (|| {
                if !safe_icon_url(&url) {
                    return None;
                }
                let response = client.get(&url).send().ok()?;
                if !response.status().is_success() {
                    return None;
                }
                let mut bytes = Vec::new();
                response.take(2 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
                let image = image::load_from_memory(&bytes).ok()?;
                if image.width() > 1024 || image.height() > 1024 {
                    return None;
                }
                let image = image.thumbnail(96, 96).to_rgba8();
                let size = [image.width() as usize, image.height() as usize];
                Some(egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
            })();
            (url, image)
        })
        .collect()
}

fn mod_icon_tile(
    ui: &mut egui::Ui,
    icons: &std::collections::HashMap<String, egui::TextureHandle>,
    url: &str,
    rect: Rect,
    active: bool,
) {
    if let Some(texture) = icons.get(url) {
        ui.put(
            rect,
            egui::Image::new(texture)
                .fit_to_exact_size(rect.size())
                .corner_radius(9.0),
        );
    } else {
        motion::icon_tile(ui.painter(), rect, 9.0);
        icon_ui(ui, rect, if active { ACCENT } else { FAINT });
    }
    ui.painter().rect_stroke(
        rect,
        9.0,
        Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    );
}


fn short_date(value: &str) -> String {
    let date: String = value.chars().take(10).collect();
    if date.is_empty() { "Unknown date".into() } else { date }
}

fn loader_for(row: &LocalVersion) -> String {
    match Family::of(row.version.loader) {
        Family::Fabric => "fabric".to_owned(),
        Family::Quilt => "quilt".to_owned(),
        Family::Forge => "forge".to_owned(),
        Family::NeoForge => "neoforge".to_owned(),
        _ => "vanilla".to_owned(),
    }
}

fn loader_label(loader: &str) -> &str {
    match loader {
        "fabric" => "Fabric",
        "quilt" => "Quilt",
        "forge" => "Forge",
        "neoforge" => "NeoForge",
        "vanilla" => "Vanilla",
        other => other,
    }
}

fn compact_number(value: u64) -> String {
    if value >= 1_000_000 {
        format!("{:.1}M", value as f64 / 1_000_000.0)
    } else if value >= 1000 {
        format!("{:.0}K", value as f64 / 1000.0)
    } else {
        value.to_string()
    }
}
