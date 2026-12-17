use super::*;

impl Launcher {
    pub(super) fn ui_settings(&mut self, ui: &mut egui::Ui) {
        if self.settings_dirty {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary(
                        ui,
                        "Save",
                        self.mutation.is_none() && !self.target_busy(&self.profile_dir()),
                    )
                    .clicked()
                    {
                        self.save_settings();
                    }
                    if button(ui, "Discard").clicked() {
                        self.cfg = self
                            .cfg
                            .instance
                            .as_ref()
                            .map(|path| Config::for_instance(path))
                            .unwrap_or_else(Config::load);
                        self.apply_fields();
                        self.settings_dirty = false;
                    }
                });
            });
            ui.add_space(4.0);
        }
        let before = self.cfg.clone();
        let paths_before = (
            self.fields.game_dir.clone(),
            self.fields.client.clone(),
            self.fields.resources.clone(),
            self.fields.java.clone(),
            self.fields.jvm_args.clone(),
            self.fields.engine_args.clone(),
        );
        let locked = self.target_busy(&self.profile_dir()) || self.mutation.is_some();
        ui.horizontal(|ui| {
            for (category, label) in [
                (SettingsCategory::General, "Game"),
                (SettingsCategory::Launcher, "Launcher"),
                (SettingsCategory::Advanced, "Advanced"),
            ] {
                if segmented_chip(ui, label, self.settings_category == category, None).clicked() {
                    self.settings_category = category;
                }
                ui.add_space(4.0);
            }
        });
        ui.add_space(8.0);
        egui::ScrollArea::vertical()
            .id_salt("settings-content")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_enabled_ui(!locked, |ui| {
                    if self.settings_category == SettingsCategory::General {
                    section(ui, "PLAYER", |ui| {
                        setting(ui, "Username", "", |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.cfg.username)
                                    .desired_width(ui.available_width().min(230.0)),
                            );
                        });
                        setting(ui, "Runtime", "", |ui| {
                            egui::ComboBox::from_id_salt("runtime-engine")
                                .width(165.0)
                                .selected_text(match self.cfg.engine {
                                    Engine::Auto => "Automatic",
                                    Engine::Java => "Java",
                                    Engine::Native => "Saturn native",
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.cfg.engine, Engine::Auto, "Automatic");
                                    ui.selectable_value(&mut self.cfg.engine, Engine::Java, "Java");
                                    ui.selectable_value(&mut self.cfg.engine, Engine::Native, "Saturn native");
                                });
                        });
                        setting(ui, "Memory", "", |ui| {
                            ui.spacing_mut().slider_width = (ui.available_width() - 96.0).max(150.0);
                            ui.add(
                                egui::Slider::new(&mut self.cfg.memory_mb, 1024..=16384)
                                    .step_by(256.0)
                                    .suffix(" MB"),
                            );
                        });
                    });
                    }
                    if self.settings_category == SettingsCategory::Launcher {
                    section(ui, "LAUNCHER", |ui| {
                        setting(ui, "Interface scale", "", |ui| {
                            ui.add(
                                egui::Slider::new(&mut self.cfg.interface_scale, 85..=125)
                                    .step_by(5.0)
                                    .suffix("%"),
                            );
                        });
                        setting(ui, "Reduced motion", "", |ui| {
                            toggle_switch(ui, &mut self.cfg.reduced_motion);
                        });
                        setting(ui, "Ambient motion", "", |ui| {
                            ui.add_enabled_ui(!self.cfg.reduced_motion, |ui| {
                                toggle_switch(ui, &mut self.cfg.ambient_motion);
                            });
                        });
                        setting(ui, "Hide while playing", "", |ui| {
                            toggle_switch(ui, &mut self.cfg.hide_while_playing);
                        });
                        setting(ui, "Download workers", "", |ui| {
                            ui.add(egui::Slider::new(&mut self.cfg.download_workers, 1..=8));
                        });
                        #[cfg(windows)]
                        setting(ui, "Desktop icon", "", |ui| {
                            if button(ui, "Add to desktop").clicked() {
                                self.create_desktop_shortcut();
                            }
                        });
                    });
                    section(ui, "DISCORD", |ui| {
                        setting(ui, "Rich Presence", "", |ui| {
                            toggle_switch(ui, &mut self.cfg.discord_presence);
                        });
                    });
                    }
                    if self.settings_category == SettingsCategory::Advanced {
                    section(ui, "ADVANCED", |ui| {
                        setting(ui, "Java runtime", "", |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.fields.java)
                                    .hint_text("Auto-detect")
                                    .desired_width(ui.available_width().min(280.0)),
                            );
                        });
                        setting(ui, "Game folder", "", |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.fields.game_dir)
                                    .hint_text("Auto-detect")
                                    .desired_width(ui.available_width().min(280.0)),
                            );
                        });
                        setting(ui, "Saturn client", "", |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.fields.client)
                                    .hint_text("Automatic")
                                    .desired_width(ui.available_width().min(280.0)),
                            );
                        });
                        setting(ui, "Resources", "", |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.fields.resources)
                                    .hint_text("Automatic")
                                    .desired_width(ui.available_width().min(280.0)),
                            );
                        });
                        setting(ui, "Renderer", "", |ui| {
                            egui::ComboBox::from_id_salt("native-renderer")
                                .width(160.0)
                                .selected_text(match self.cfg.renderer.as_str() {
                                    "vulkan" => "Vulkan",
                                    "gl" => "OpenGL",
                                    "dx12" => "DirectX 12",
                                    _ => "Automatic",
                                })
                                .show_ui(ui, |ui| {
                                    for (value, label) in [
                                        ("auto", "Automatic"),
                                        ("vulkan", "Vulkan"),
                                        ("gl", "OpenGL"),
                                        ("dx12", "DirectX 12"),
                                    ] {
                                        ui.selectable_value(&mut self.cfg.renderer, value.into(), label);
                                    }
                                });
                        });
                        setting(ui, "JVM arguments", "", |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.fields.jvm_args)
                                    .hint_text("Comma-separated")
                                    .desired_width(ui.available_width().min(360.0)),
                            );
                        });
                        setting(ui, "Saturn arguments", "", |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.fields.engine_args)
                                    .hint_text("Comma-separated")
                                    .desired_width(ui.available_width().min(360.0)),
                            );
                        });
                        if self.native_needs_setup() {
                            ui.add_space(8.0);
                            self.ui_native_setup(ui);
                        }
                        if let Some(problem) = &self.native_problem {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(problem).size(11.0).color(WARN),
                                )
                                .wrap(),
                            );
                        }
                    });
                    }
                    ui.add_space(12.0);
                });
                if locked {
                    subtitle(ui, "Settings are locked while this profile is in use.");
                }
            });
        let paths_after = (
            self.fields.game_dir.clone(),
            self.fields.client.clone(),
            self.fields.resources.clone(),
            self.fields.java.clone(),
            self.fields.jvm_args.clone(),
            self.fields.engine_args.clone(),
        );
        self.settings_dirty |= before != self.cfg || paths_before != paths_after;
    }

    fn save_settings(&mut self) {
        if self.target_busy(&self.profile_dir()) || self.mutation.is_some() {
            return;
        }
        if let Err(error) = auth::validate_username(self.cfg.username.trim()) {
            self.fail(error);
            return;
        }
        let old_root = self.cfg.game_dir.clone();
        self.cfg.username = self.cfg.username.trim().to_string();
        self.cfg.game_dir = optional_path(&self.fields.game_dir);
        self.cfg.java_path = optional_path(&self.fields.java);
        self.cfg.client = optional_path(&self.fields.client);
        self.cfg.resources = optional_path(&self.fields.resources);
        self.cfg.jvm_args = split_args(&self.fields.jvm_args);
        self.cfg.engine_args = split_args(&self.fields.engine_args);
        self.cfg.discord_invite = self.cfg.discord_invite.trim().to_string();
        let result = if let Some(path) = &self.cfg.instance {
            self.cfg
                .save_launcher_preferences()
                .and_then(|_| self.cfg.save_profile_for(path))
        } else {
            self.cfg.save()
        };
        match result {
            Ok(_) => {
                self.apply_fields();
                self.probe_native(false);
                self.load_art();
                if old_root != self.cfg.game_dir {
                    self.refresh_inventory();
                }
                self.note("Settings saved.");
            }
            Err(error) => self.fail(format!("Could not save settings: {error}")),
        }
    }
}

fn split_args(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}
